//! Daemon state: surfaces (PTY sessions), health rules, process ledger.

use crate::events::EventBus;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use regex::Regex;
use serde_json::json;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
// ★(0.14.43 · RQFIX2 m-2) PTY master raw fd 캐시(`Surface::pty_master_fd`)는 unix 전용이다.
#[cfg(unix)]
use std::sync::atomic::AtomicI32;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tokio::sync::broadcast;

pub(crate) const PTY_ALLOCATOR_BUSY_MESSAGE: &str = "pty allocator busy";

pub(crate) fn map_pty_open_error(error: &(dyn std::error::Error + 'static)) -> String {
    #[cfg(unix)]
    if error.downcast_ref::<portable_pty::unix::PtyAllocatorBusy>().is_some() {
        return PTY_ALLOCATOR_BUSY_MESSAGE.to_string();
    }
    format!("openpty failed: {error}")
}

pub(crate) const SCROLLBACK_LINES: usize = 10_000;
pub const DEFAULT_ROWS: u16 = 35;
pub const DEFAULT_COLS: u16 = 120;

// ★D3(W5): Windows Job Object — PTY 자식 동반사망(KILL_ON_JOB_CLOSE). unix 는 setsid+killpg/SIGKILL 로 이미
//   동반사망이 성립하지만 Windows 는 자식이 데몬 사후 생존해 잔존/중복 노드가 됐다(P2-9). 데몬 소유 Job 에
//   자식을 편입하면 데몬 프로세스 종료 시 OS 가 Job 핸들을 닫아 편입된 전 자식·손자를 강제 종료한다.
#[cfg(windows)]
pub(crate) mod winjob {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject, TerminateJobObject,
        JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    use std::os::windows::io::{AsRawHandle, AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle};

    // Only a configured kill job is permanent. A failed attempt leaves the next
    // seat free to retry. A concurrent loser drops its own still-empty handle.
    static JOB: OnceLock<OwnedHandle> = OnceLock::new();

    pub(crate) fn parent() -> Option<BorrowedHandle<'static>> {
        crate::conpty_exit::once_ready(&JOB, || unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let owner = OwnedHandle::from_raw_handle(h);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            );
            (ok != 0).then_some(owner)
        }).map(AsHandle::as_handle)
    }

    /// Non-PTY hook children still use the existing explicit assignment.
    pub fn try_assign_child(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        unsafe {
            let Some(parent) = parent() else { return false };
            let j = parent.as_raw_handle();
            let proc = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if proc.is_null() {
                return false;
            }
            let ok = AssignProcessToJobObject(j, proc) != 0;
            CloseHandle(proc);
            ok
        }
    }

    /// ★(0.14.56 PHX · r2 §6-2 D2) 훅 하나의 Job — 제한 없이 만들어 훅을 넣는다. 훅이 이미 데몬 Job 안에 있으므로
    /// Windows 8 이후에는 데몬 Job 의 **중첩 자식**이 된다(실기 동작은 specimen D2 만 잰다 · 이 맥에서는 미측정).
    /// 상한이 끊을 때 `terminate` 가 훅과 그 뒤 생긴 자손을 함께 끝낸다. drop = 핸들 닫기(종료시키지 않는다 —
    /// 정상 종료 뒤의 잔존은 훅의 일이다).
    pub struct HookJob(usize);

    impl HookJob {
        /// 만들고 넣는다. 둘 중 하나라도 실패하면 None(호출자가 N9 `스크립트 Job` 으로 알리고 `Child::kill` 로 물러선다).
        pub fn create_and_assign(pid: u32) -> Option<HookJob> {
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return None;
                }
                let job = HookJob(h as usize);
                let proc = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if proc.is_null() {
                    return None;
                }
                let ok = AssignProcessToJobObject(h, proc) != 0;
                CloseHandle(proc);
                if ok { Some(job) } else { None }
            }
        }

        /// Job 안의 전부를 종료 코드 1 로 끝낸다(성공 여부를 돌려준다 — 실패면 호출자가 `Child::kill`).
        pub fn terminate(&self) -> bool {
            unsafe { TerminateJobObject(self.0 as HANDLE, 1) != 0 }
        }
    }

    impl Drop for HookJob {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0 as HANDLE);
            }
        }
    }
}

/// ★G1(W2-A): 인플라이트 큐 원소 — 텍스트만 담던 큐(String)를 안정 ID·단조 seq·시각으로 승격.
/// 텍스트만 저장하면 기아 측정·순서 검증·강제배달 지목이 전부 불가능하다(governance의
/// 'anchor 미보존' 주석이 자인한 한계). 병렬 메타맵이 아니라 원소 타입 치환인 이유:
/// 컴파일러가 전 접점 누락을 강제 검출한다. serde 파생은 WAL(queue-state.json) 직렬화 겸용.
///
/// id 조립 = `q{daemon.started_at as u64:x}.{seq}` — boot 식별자(started_at)로 재기동 간
/// 충돌을 차단하고 seq로 boot 내 단조를 보장한다(발급 단일 지점 = Daemon::next_queue_entry).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct QueueEntry {
    /// 안정 항목 ID — enqueue→WAL→rehome→이관→배달 원장·이벤트를 관통하는 조준점.
    pub id: String,
    /// boot 내 단조 시퀀스(Daemon.queue_seq 발급). WAL 복원 시 max(seq)+1로 재시드.
    pub seq: u64,
    /// 배달 본문(주입 바이트) — send-key Return 항목은 빈 문자열.
    pub text: String,
    /// enqueue 시각(epoch초). 레거시 WAL 항목은 **복원 시각**으로 합성(0.0 금지 —
    /// 부트 직후 wait≈수십억 초 오측정으로 stale 백로그가 즉시 최전선 배달되는 병리 차단).
    pub enqueued_at: f64,
    /// 발신자(있으면 surface_ref, 아니면 클라이언트 from 문자열) — 관측·폐기 통지용.
    #[serde(default)]
    pub from: Option<String>,
    /// enqueue 경로 태그: "send" | "send-key" | "governance-approval" (+ WAL 복원 합성값).
    #[serde(default)]
    pub origin: String,
    // ─── ★(0.14.31 · WP-5 M) TTL·만료 회계 — 전부 `serde(default)`(WAL 신→구→신 왕복 무손실) ───
    /// TTL(초). `None` = 데몬 기본(`CYS_QUEUE_TTL_SECS` · 기본 6h). `Some(0)` = 이 항목은 만료
    /// 없음(명시 opt-out). 구 데몬이 WAL 을 다시 쓰면 이 키가 사라지고 → 재기동 시 `None`(기본)
    /// 으로 되돌아와 만료가 **보존된 enqueued_at 기준으로 재계산**된다(정본 M: 무손실).
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    /// pause(kill-switch `daemon.paused` · 헬스 조치 `queue_paused_until`) 동안 이 항목이 기다린
    /// 누적 초 — TTL 나이에서 **제외**한다(정지 중 흐른 시간은 항목의 잘못이 아니다).
    #[serde(default)]
    pub paused_total_secs: f64,
    /// 만료 시각(epoch). `Some` 이면 이 항목은 `Surface::expired_queue` 소속이며 활성 큐
    /// (`pending_queue`)에 있어서는 안 된다(§8 "만료 항목을 활성 큐 머리에 두지 않는다").
    #[serde(default)]
    pub expired_at: Option<f64>,
    /// 마지막 `queue.revive` 시각(epoch) — TTL 시계의 기준점을 이 시각으로 옮긴다. 원
    /// `enqueued_at` 은 보존한다(원장 `enqueued_at`·`wait_secs` 는 발신 시각 기준 사실이다).
    #[serde(default)]
    pub revived_at: Option<f64>,
    /// 만료 통지(발신 surface 로 1줄)를 이미 했는가 — 재기동 후 WAL 복원분에 같은 통지가 다시
    /// 나가지 않게 하는 항목 id 단위 멱등 표식.
    #[serde(default)]
    pub expired_notified: bool,
    /// ★(0.14.31 · 리뷰 R1) `queue.expired` **이벤트**를 이미 발행했는가 — 통지 표식
    /// (`expired_notified`)과 **분리된** 래치다.
    ///
    /// 왜 갈랐나: 종전에는 이벤트와 통지가 한 표식을 공유해, 발신 surface 의 활성 큐가 상한(100)에
    /// 닿아 통지 enqueue 가 실패하면 표식이 서지 않았고 → 같은 항목의 `queue.expired` 가 **매 틱
    /// (5s) 재발행**됐다(만료 100건이면 20 events/s 가 버스·`_events` 로그로 유출 — 적체 상태에서
    /// 정확히 발화해 관측을 스스로 오염시킨다). 이벤트는 "이 항목이 만료됐다"는 **사실**이라 항목당
    /// 1회면 족하고, 재시도 대상은 통지뿐이다.
    #[serde(default)]
    pub expired_event_sent: bool,
    /// ★(0.14.56 · P1 D9 reinject order · impl/DESIGN-ADDENDUM-D9-reinject-order.md rev 1) A send D9 converted into this queue job whose
    /// request was `authoritative` AND whose caller passed the head-placement gate (`authoritative_caller_ok`, or the target's current
    /// cycle owner). The WAL row carries it only when true (ordinary rows stay byte-identical); an old daemon drops it (= ordinary).
    #[serde(default)]
    pub authoritative: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) claude_slot: Option<crate::claude_slot::delivery::QueueStamp>,
    /// Who sent it and the order it states, for its receipt (receipts::note); null = the daemon's own text or an older entry. On a wake line: `feed_item`, no sender.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub(crate) receipt: Value,
}

/// ★(0.14.31 · WP-5 M) 큐 항목 TTL 기본(초) = 6h. env `CYS_QUEUE_TTL_SECS` 가 덮는다
/// (`queue_ttl_default_secs`). 0 = 만료 비활성(롤백 스위치 · 기본 켬).
pub const QUEUE_TTL_DEFAULT_SECS: u64 = 6 * 3600;

/// 데몬 기본 TTL 노브(`CYS_QUEUE_TTL_SECS` · 기본 [`QUEUE_TTL_DEFAULT_SECS`]). 큐 틱마다 1회 읽는다.
pub fn queue_ttl_default_secs() -> u64 {
    std::env::var("CYS_QUEUE_TTL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(QUEUE_TTL_DEFAULT_SECS)
}

/// ★(0.14.31 · 리뷰 R1) `QueueEntry` → WAL 행(Value) — `persist_queue_state` 와
/// `governance::park_expired_to_restored`(묘비 실패분의 데몬 보존소 이관)가 **같은 산식**을 쓴다
/// (행 스키마가 두 벌이 되면 복원이 갈린다). `queue_entry_from_row` 의 역함수.
///
/// mid 병기는 구 데몬 롤백 호환(구 코드는 mid/surface_id/text/role 만 읽고 미지 키는 버린다).
/// TTL 회계 키는 전부 additive 라, 구 데몬이 이 파일을 다시 쓰면 사라졌다가 신 데몬 재기동 시
/// serde default 로 되살아난다(활성 항목의 만료는 보존된 `enqueued_at` 기준 재계산 = 무손실).
pub fn queue_entry_row(surface_id: u64, role: &Option<String>, e: &QueueEntry) -> Value {
    let mut row = json!({
        "mid": queue_mid(surface_id, &e.text), "id": e.id, "seq": e.seq,
        "surface_id": surface_id, "role": role, "text": e.text,
        "enqueued_at": e.enqueued_at, "from": e.from, "origin": e.origin,
        "ttl_secs": e.ttl_secs, "paused_total_secs": e.paused_total_secs,
        "expired_at": e.expired_at, "revived_at": e.revived_at,
        "expired_notified": e.expired_notified,
        // ★(0.14.31 · 리뷰 R1) 이벤트 래치 — 재기동이 만료 이벤트를 다시 쏘지 않게 관통한다.
        "expired_event_sent": e.expired_event_sent,
    });
    // ★(0.14.56 · P1 D9 reinject order) only when true - an ordinary row is byte-identical to the pin's.
    if e.authoritative {
        row["authoritative"] = json!(true);
    }
    if let Some(stamp) = &e.claude_slot {
        row["claude_slot"] = json!(stamp);
    }
    if !e.receipt.is_null() {
        row["receipt"] = e.receipt.clone();
    }
    row
}

/// ★(0.14.31 · WP-5 M) WAL 행(Value) → `QueueEntry` 되살림 — rehome 의 되살림 규칙과 같은 값
/// (id=mid 폴백 · origin 부재 "wal-legacy" · TTL 5키 serde default). `queue.revive`/`queue.drop` 이
/// 살아있는 surface 없는 복원분을 다룰 때 쓴다(원장 묘비·응답 재료).
pub fn queue_entry_from_row(it: &Value) -> QueueEntry {
    QueueEntry {
        claude_slot: it.get("claude_slot").map(|stamp| {
            serde_json::from_value(stamp.clone())
                .unwrap_or(crate::claude_slot::delivery::QueueStamp::Malformed)
        }),
        id: it
            .get("id")
            .and_then(|v| v.as_str())
            .or_else(|| it.get("mid").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string(),
        seq: it.get("seq").and_then(|v| v.as_u64()).unwrap_or(0),
        text: it.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        enqueued_at: it
            .get("enqueued_at")
            .and_then(|v| v.as_f64())
            .unwrap_or_else(now_epoch),
        from: it.get("from").and_then(|v| v.as_str()).map(str::to_string),
        origin: it
            .get("origin")
            .and_then(|v| v.as_str())
            .unwrap_or("wal-legacy")
            .to_string(),
        ttl_secs: it.get("ttl_secs").and_then(|v| v.as_u64()),
        paused_total_secs: it
            .get("paused_total_secs")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0),
        expired_at: it.get("expired_at").and_then(|v| v.as_f64()),
        revived_at: it.get("revived_at").and_then(|v| v.as_f64()),
        expired_notified: it
            .get("expired_notified")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        expired_event_sent: it
            .get("expired_event_sent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        authoritative: it.get("authoritative").and_then(|v| v.as_bool()).unwrap_or(false),
        receipt: it.get("receipt").cloned().unwrap_or_default(),
    }
}

impl QueueEntry {
    /// **순서 키** — 활성 큐 정렬 병합(`queue_merge_insert_pos` · rehome)의 시각 축. 재활성
    /// (`revived_at`)된 항목은 재활성 시각이 순서 키다: 원 `enqueued_at` 로 정렬하면 재기동 rehome 이
    /// 되살린 항목을 그 사이 들어온 신규 작업 **앞**으로 되돌린다(codex 설계 검토 Q6).
    pub fn order_at(&self) -> f64 {
        match self.revived_at {
            Some(r) if r > self.enqueued_at => r,
            _ => self.enqueued_at,
        }
    }
}

/// ★(0.14.31 · 성찰 Q3) WAL 행의 **마지막으로 영속된 생명주기 전이 시각** — `max(expired_at,
/// revived_at)`. 둘 다 없으면 `f64::NEG_INFINITY`(= 전이를 겪은 적이 없다).
///
/// 이 값 하나가 "이 사본이 더 최근의 사실인가" 를 판정한다. 두 WAL 파일에 같은 id 가 남는 창은
/// **목적지 먼저 쓰기**의 크래시 창뿐인데, 그 창에서 목적지 사본은 언제나 방금 찍은 전이 시각을
/// 갖고 원본 사본은 그 이전 값을 갖는다 — 그래서 이 비교 하나로 만료 이동·revive 두 방향이
/// 모두 옳게 갈린다(파일 우선순위 규칙이 필요 없다). NaN 은 비교에서 지므로 결과가 뒤집히지
/// 않는다(`f64::max` 는 NaN 을 무시한다).
pub fn queue_row_transition_at(it: &Value) -> f64 {
    let ex = it.get("expired_at").and_then(|v| v.as_f64());
    let rv = it.get("revived_at").and_then(|v| v.as_f64());
    match (ex, rv) {
        (None, None) => f64::NEG_INFINITY,
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (Some(a), Some(b)) => a.max(b),
    }
}

/// 항목의 실효 TTL(초) — 항목 명시값 우선, 없으면 데몬 기본. 0 = 만료 없음.
pub fn queue_entry_ttl_secs(e: &QueueEntry, default_ttl: u64) -> u64 {
    e.ttl_secs.unwrap_or(default_ttl)
}

/// 항목의 **TTL 나이**(초) — 기준점 `max(enqueued_at, revived_at)` 이후 경과에서 pause 누적을
/// 뺀 값. 역행(시계 스큐)은 0 클램프(측정 불능은 만료 방향으로 열리지 않는다 — fail-closed 는
/// 여기서 "만료시키지 않음"이다: 만료는 배달 기회를 빼앗는 쪽이므로).
pub fn queue_entry_ttl_age_secs(e: &QueueEntry, now: f64) -> f64 {
    let anchor = match e.revived_at {
        Some(r) if r > e.enqueued_at => r,
        _ => e.enqueued_at,
    };
    (now - anchor - e.paused_total_secs.max(0.0)).max(0.0)
}

/// 순수 만료 판정 — 이미 만료 표식이 있는 항목은 다시 만료되지 않고, TTL 0 은 영원히 살며,
/// 그 외는 TTL 나이가 TTL 이상일 때 만료다.
pub fn queue_entry_expired(e: &QueueEntry, now: f64, default_ttl: u64) -> bool {
    if e.expired_at.is_some() {
        return false;
    }
    if let Some(stamp) = &e.claude_slot {
        return stamp.expired_at(now);
    }
    let ttl = queue_entry_ttl_secs(e, default_ttl);
    ttl > 0 && queue_entry_ttl_age_secs(e, now) >= ttl as f64
}

// ─── ★G1(W2-B): 큐 이벤트 payload 단일 빌더 3종 ───────────────────────────────
// json! 페이로드는 컴파일러 강제 밖이다 — 발행처마다 손으로 쓰면 나중 수정이 한 곳만
// 고쳐 조용한 계약 파손이 난다(G1·G4 수렴 지적). 발행처는 반드시 이 빌더를 공유하고,
// 스키마는 아래 테스트 핀이 고정한다.
//
// ★명명 계약(성찰 BLOCKER): 큐 항목 id 필드는 단수 `queue_entry_id`·복수 `queue_entry_ids`.
// 기존 `entry_ids`는 **W-id 에코**(배달 원문 text 스캔 결과)로 javis_report_gate
// critical-tier disarm의 유일 조인 키(javis_report_gate.py:1658-1669)다 — 한 이벤트
// 패밀리에 두 id 체계가 같은 키명으로 공존하면 disarm 조인이 오염돼 TTL마다 재enqueue
// (= wakeup 홍수, governance 주석 명시 병리)되므로 `entry_ids` 키명 재사용 절대 금지.

/// queue.dropped payload — 폐기 3발행처(state 자력종료 drain·governance close_surface
/// drain·handlers queue.clear)가 공유한다. 기존 키(reason/count/bytes) 의미 불변,
/// `queue_entry_ids`는 additive(발신자가 자기 항목 유실을 결정론 확인하는 조준점).
/// reason 어휘(현행 3종): "process_exited" | "surface_closed" | "cleared".
///
/// ★G4(W4-C) additive 파라미터 `reclaim`: queue.clear의 **권위 role(master/cso) + 대상
/// exited 예외**(exited_reclaim — 죽은 좌석 회수의 큐 인멸을 명시 행위로 감사)를 경유할
/// 때만 Some((cleared_by_surface, via)) — {cleared_by, via} 두 키를 additive 로 얹는다.
/// 자기 큐 clear·자력종료·close drain 등 기존 경로는 전부 None(payload 바이트 동일 유지).
/// ★B3 #19 `surface.exited` payload — 자력 종료(셸 EOF) 통지의 스키마 단일 소유.
///
/// 왜 role·agent 를 싣는가: 종전 payload 는 `surface_ref` 하나뿐이라 **어느 역할 좌석이
/// 죽었는지**를 이 이벤트만으로 알 수 없었다. 그 사실은 60초 grace 뒤 reap 이 내는
/// `surface.reaped`(role 포함)에서야 처음 등장하고, `CYS_REAP_EXITED=0` 이면 영영 오지
/// 않는다 — 감시자가 "master 좌석이 죽었다"를 1분 늦게 알거나 못 알게 된다.
///
/// 이 빌더는 **역할 반납을 하지 않는다**(관측 층). 반납은 reap → `close_surface` 가 하며
/// 그 사이의 grace 는 크래시 포렌식·노드 복구 창으로 의도된 것이다(governance
/// `exited_surface_due` 주석). 주소 해석은 별도로 이미 안전하다 — `system.resolve_role`
/// 이 exited 보유자를 not_found 로 강등한다.
///
/// 계약: 기존 키 `surface_ref` 불변 · `role`/`agent` 는 additive 이며 **부재 시 null**
/// (역할 없는 스크래치 pane 과 역할 좌석을 소비부가 구분할 수 있어야 한다). `agent` 는
/// surface.list 와 같은 형태(이름 문자열)다 — 같은 사실을 두 표면이 다른 모양으로 내면
/// 소비부가 좌석마다 다른 것을 본다.
pub fn surface_exited_payload(sid: u64, role: Option<String>, agent: Option<String>) -> Value {
    json!({
        "surface_ref": cys::surface_ref(sid),
        "role": role,
        "agent": agent,
    })
}

pub fn queue_dropped_payload(
    reason: &str,
    dropped: &[QueueEntry],
    reclaim: Option<(u64, &str)>,
) -> Value {
    // ★(0.14.31 · 성찰 Q6) **W-id 에코 additive** — `queue.delivered`·`queue.expired` 와 같은 계약.
    //
    // 【무엇이 틀렸었나】 이 페이로드에는 `queue_entry_ids`(큐 항목 자신의 id)만 있었다. 소비자
    //   (`javis_report_gate.py`)가 조인에 쓰는 유일한 키는 배달 원문에서 되읽은 **W-id**(`entry_ids`)
    //   인데, 폐기 4사유 중 `expired_evicted` 만 M7 수리에서 덮였고 나머지 3종(`surface_closed` ·
    //   `process_exited` · `cleared`)은 종결이 소비자에게 **도달하지 않았다**. 귀결은 그 W-id 가
    //   영원히 `inflight` 로 남아 seen TTL 마다 낡은 wakeup_id 그대로 재enqueue 되는 것이다
    //   (= wakeup 홍수 · M7 이 없애려던 병리의 재개방).
    // 【명명 계약 준수】 `queue_entry_ids` 키명은 **그대로 둔다**(두 id 체계가 한 키명을 공유하면
    //   disarm 조인이 오염된다 — 위 명명 계약 주석). `entry_ids` 는 W-id 에코 전용이다.
    let entry_ids: Vec<String> = {
        let mut out: Vec<String> = Vec::new();
        for e in dropped {
            for w in crate::governance::wakeup_entry_ids(&e.text) {
                if !out.iter().any(|x| x == &w) {
                    out.push(w);
                }
            }
        }
        out
    };
    let mut p = json!({
        "reason": reason,
        "count": dropped.len(),
        "bytes": dropped.iter().map(|e| e.text.len()).sum::<usize>(),
        "queue_entry_ids": dropped.iter().map(|e| e.id.clone()).collect::<Vec<String>>(),
        "entry_ids": entry_ids,
    });
    if let Some((cleared_by, via)) = reclaim {
        p["cleared_by"] = json!(cleared_by);
        p["via"] = json!(via);
    }
    p
}

/// queue.enqueued payload — enqueue 3경로(handlers send/send-key·governance
/// enqueue_master_wakeup)가 공유한다. 기존 키(bytes/depth/from · send-key는 key) 의미
/// 불변, `queue_entry_id`/`seq`/`enqueued_at`은 additive — 수락 증거에 항목 조준점을
/// 동봉해 발신자가 이후 배달·폐기 통지를 결정론으로 조인한다.
pub fn queue_enqueued_payload(entry: &QueueEntry, depth: usize, from: Value, key: Option<&str>) -> Value {
    let mut p = json!({
        "bytes": entry.text.len(),
        "depth": depth,
        "from": from,
        "queue_entry_id": entry.id,
        "seq": entry.seq,
        "enqueued_at": entry.enqueued_at,
    });
    if let Some(k) = key {
        p["key"] = json!(k);
    }
    p
}

/// queue.delivered payload — 배달 영수증. 기존 키(bytes/remaining/entry_ids/surface_ref)
/// 의미 완전 불변: `entry_ids`는 W-id 에코(원문 text 기준)이며 큐 항목 자신의 id는 별도 키
/// `queue_entry_id`로만 실린다(위 명명 계약). additive: queue_entry_id/seq/enqueued_at/
/// delivered_at/wait_secs/overdue/forced. wait_secs는 음수 클램프 0 — 시계 스큐·NTP 점프의
/// 역행 방어이며 기아(결함 1) 실측 분포·단계형 임계(G1 2단 롤아웃)의 근거 필드다.
/// ★G1(W2-D): overdue=단계형 완화(제한 배달)로 나간 건, forced=운영자 강제(queue.deliver·
/// W2-E)로 나간 건 — 구분은 이벤트 층에서만 하고 배달 원장(delivery.rs) 스키마는 불변이다.
pub fn queue_delivered_payload(
    entry: &QueueEntry,
    remaining: usize,
    wakeup_ids: &[String],
    surface_ref: &str,
    delivered_at: f64,
    overdue: bool,
    forced: bool,
    merged: &[String],
) -> Value {
    json!({
        "bytes": entry.text.len(),
        // ★B1(0.14.30): 이 배달에 **함께 실린** 항목 id 전량(머리 포함 · 단건이면 1개).
        //   병합 배달(발신자별 다이제스트)에서 소비자가 "몇 건이 한 턴에 갔나" 를 알아야
        //   버스트 감축을 사후 측정할 수 있다(수용 기준 ③ 버스트 0).
        "merged_ids": merged,
        "merged": merged.len(),
        "remaining": remaining,
        "entry_ids": wakeup_ids,
        "surface_ref": surface_ref,
        "queue_entry_id": entry.id,
        "seq": entry.seq,
        "enqueued_at": entry.enqueued_at,
        "delivered_at": delivered_at,
        "wait_secs": (delivered_at - entry.enqueued_at).max(0.0) as u64,
        "overdue": overdue,
        "forced": forced,
    })
}

/// ★(0.14.43 · RQFIX I-1) 사유 파일(`queue-blocked.json`) 쓰기 실패의 억제 상태 — [`Daemon::queue_blocked_retry`].
/// `retry_after` = 다음 재시도 가능 시각(없으면 즉시 가능) · `last_err` = 마지막으로 **로그를 찍은** (오류 문구, 시각).
#[derive(Debug, Default)]
pub struct QueueBlockedRetry {
    pub retry_after: Option<Instant>,
    pub last_err: Option<(String, Instant)>,
}

/// queue.starved hint 문구 계약(성찰 BLOCKER) — 이 시스템의 이벤트 실소비자는 LLM
/// 에이전트다: hint 가 강제 배달 명령을 직접 지시하면 '경보 → 반사적 강제 드레인' 폭주
/// 회로가 열린다. 문구는 **운영자(사람) 판단 전제**를 명시하고 자동 반응을 금지해야 하며,
/// 이 상수의 문면은 아래 payload 핀 테스트가 고정한다(임의 수정 = 계약 변경).
///
/// ★(0.14.43 · C5 · RQFIX F7 · RQFIX2 n-2) 문면 정정 — 종전 문면("운영자 판단 하에 cys queue deliver 로 강제 배달 가능")은 틀린 안내였다: 강제 배달(`force_deliver_entry`)은
/// **quiet(출력 정적) 대기와 사이클 창(quiescing) 보류만** 건너뛴다(사이클 창 보류는 큐 **틱 전용** 게이트라 `force_deliver_entry` 에 그 판정이 없다 — 실제로 읽어 확인했다).
/// 일시정지·빈 좌석·사람 입력 직후·배달 최소 간격·초안·모달·승인·전체화면·작업 중 게이트는 면제하지 않는다(`prompt gate refused … 면제 불가` · 틱 배달과 같은 판정).
/// 의미(운영자(사람) 판단 전제 · LLM 자동 반응 금지)는 그대로 두고 **조치는 `remedy` 를 보라** 고 가리킨다.
/// 종전 문면은 [`QUEUE_STARVED_HINT_LEGACY`] 로 보존하고 env `CYS_QUEUE_STARVED_HINT_LEGACY=1` 이면 그것을 싣는다(롤백 노브 · [`starved_hint_for`]).
pub const QUEUE_STARVED_HINT: &str = "큐 머리가 장기 대기 중(게이트에 막힘) — 조치는 remedy 참조. \
     강제 배달(cys queue deliver)은 quiet 대기와 사이클 창 보류만 건너뛰고 일시정지·빈 좌석·사람 입력 직후·\
     배달 최소 간격·초안·모달·승인·전체화면·작업 중 게이트는 면제하지 않는다(운영자(사람) 판단 전제). \
     LLM 에이전트는 이 경보에 자동 반응(강제 배달·드레인) 금지";

/// ★(0.14.43 · C5) 종전(0.14.42 이하) hint 문면 — 바이트 보존. `CYS_QUEUE_STARVED_HINT_LEGACY=1` 로 되돌릴 때만 쓴다.
pub const QUEUE_STARVED_HINT_LEGACY: &str = "큐 머리가 장기 대기 중(게이트에 막힘) — 운영자(사람) \
     판단 하에 cys queue deliver 로 강제 배달 가능. LLM 에이전트는 이 경보에 자동 반응(강제 \
     배달·드레인) 금지";

/// hint 문면 선택(순수) — `legacy` 면 종전 문면, 아니면 정정 문면. env 를 읽지 않는다(검체는 이 함수로 두 갈래를 고정한다).
pub fn starved_hint_for(legacy: bool) -> &'static str {
    if legacy {
        QUEUE_STARVED_HINT_LEGACY
    } else {
        QUEUE_STARVED_HINT
    }
}

/// env `CYS_QUEUE_STARVED_HINT_LEGACY` 값 해석(순수) — 앞뒤 공백을 무시한 `1` 만 종전 문면이다(그 밖·부재 = 정정 문면).
pub fn starved_hint_legacy_from_env(v: Option<&str>) -> bool {
    v.map(str::trim) == Some("1")
}

/// queue.starved payload — 기아 경보(신규 이벤트·G1 W2-D). depth_high(적체 **양** 경보)와
/// 별도 축: depth 1이라도 머리가 오래 막혀 있으면 기아다. waited_secs 는 uptime 클램프
/// (governance::queue_head_wait_secs) 값 — 부트 전 대기는 세지 않는다. 발행 전용
/// 쿨다운(5분)은 governance 발행처가 관리한다.
///
/// ★(0.14.43 · C5) 가산 키 8개 — `pending_input_bytes`·`pending_input_human_bytes`·`draft_visible`·`ghost_after_cursor`·`parser_panics`·
/// `input_model`(좌석 진단 스냅샷 = [`crate::governance::QueueBlockDiag`])과 `remedy_code`·`remedy`(무엇을 하면 풀리는가 —
/// [`crate::governance::queue_remedy`]). 기존 키(`surface_ref`·`role`·`head_entry_id`·`waited_secs`·`depth`·`blocked_by`·`hint`)는
/// 이름·의미 불변이다. `draft_visible`·`ghost_after_cursor` 는 관측 불능이면 `null`(결측은 값이 아니다).
pub fn queue_starved_payload(
    surface_ref: &str,
    role: Option<String>,
    head: &QueueEntry,
    waited_secs: u64,
    depth: usize,
    blocked_by: &str,
    diag: &crate::governance::QueueBlockDiag,
) -> Value {
    let (remedy_code, remedy) = crate::governance::queue_remedy(blocked_by, diag);
    json!({
        "surface_ref": surface_ref,
        "role": role,
        "head_entry_id": head.id,
        "waited_secs": waited_secs,
        "depth": depth,
        "blocked_by": blocked_by,
        "hint": starved_hint_for(starved_hint_legacy_from_env(
            std::env::var("CYS_QUEUE_STARVED_HINT_LEGACY").ok().as_deref(),
        )),
        "pending_input_bytes": diag.pending_input_bytes,
        "pending_input_human_bytes": diag.pending_input_human_bytes,
        "draft_visible": diag.draft_visible,
        "ghost_after_cursor": diag.ghost_after_cursor,
        "parser_panics": diag.parser_panics,
        "input_model": diag.input_model,
        "remedy_code": remedy_code,
        "remedy": remedy,
        // ★(0.14.45 · F3) 화면 동기 진단(커서 행 · 마커 행 · 커서 행 선두 코드포인트 · 마지막 패닉 · 마지막 다시 그리기 요청).
        "screen_diag": crate::governance::screen_diag_json(diag),
    })
}

/// queue.rehomed payload — WAL 복원(restored_queue) 항목이 같은 role의 살아있는 surface
/// pending_queue로 (enqueued_at, seq) 정렬 병합될 때 발행(신규 이벤트·G1 W2-C).
/// `reordered=true`는 병합이 복원 항목을 대상 큐 기존 항목 **앞자리**에 넣어 기존 항목이
/// 뒤로 밀렸음을 뜻한다 — 재정렬 발생 지점의 무음 금지(결함 3 순서 역전 봉인).
/// `queue_entry_ids`는 병합 삽입 순서(= (enqueued_at, seq) 오름차순) 그대로다.
pub fn queue_rehomed_payload(role: &str, rehomed: &[QueueEntry], reordered: bool) -> Value {
    json!({
        "count": rehomed.len(),
        "queue_entry_ids": rehomed.iter().map(|e| e.id.clone()).collect::<Vec<String>>(),
        "role": role,
        "reordered": reordered,
        // ★(0.14.31 · 성찰 Q7 · codex 설계 검토 #9) W-id 에코(additive · `queue.delivered` 와 같은
        //   계약) — 소비자(report_gate)가 "아직 살아서 이동 중" 을 알고 inflight TTL 을 되감는다.
        //   그러지 않으면 park 가 seen TTL(30분)을 넘길 때 같은 사건이 다시 enqueue 된다(중복).
        "entry_ids": wakeup_entry_ids_union(rehomed),
    })
}

/// 항목 본문들에서 되읽은 W-id 합집합(등장순 · 중복 제거) — `queue.dropped`·`queue.parked`·
/// `queue.rehomed` 의 `entry_ids` 산식 하나.
pub fn wakeup_entry_ids_union(entries: &[QueueEntry]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in entries {
        for w in crate::governance::wakeup_entry_ids(&e.text) {
            if !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out
}

/// ★(0.14.31 · 성찰 Q7) `queue.parked` payload — 역할 좌석의 종료(reap · 자력 종료)가 미배달 활성
/// 항목을 **데몬 보존소(`restored_queue`)로 옮겼다**(폐기 아님). 같은 role 의 다음 좌석에 rehome 되어
/// 순서대로 배달된다. `entry_ids` 는 W-id 에코(소비자의 inflight 되감기 · 종결 아님).
pub fn queue_parked_payload(reason: &str, role: &str, surface_id: u64, parked: &[QueueEntry]) -> Value {
    json!({
        "reason": reason,
        "role": role,
        "surface_ref": cys::surface_ref(surface_id),
        "count": parked.len(),
        "queue_entry_ids": parked.iter().map(|e| e.id.clone()).collect::<Vec<String>>(),
        "entry_ids": wakeup_entry_ids_union(parked),
        "hint": "역할 좌석이 종료됐다 — 미배달 항목을 데몬 보존소로 옮겼다(폐기 아님). 같은 role 의 \
                 새 좌석에 rehome 되어 순서대로 배달되며 `cys queue list` 에 보인다 · TTL 은 계속 흐른다",
    })
}

/// queue.migrated payload — 좌석 승계 시 구 좌석 pending_queue가 신 좌석 큐 **뒤에**
/// append 이관될 때 발행(신규 이벤트·G1 W2-C). 병합 정책은 현행 append 유지 —
/// 대상 큐 기존 항목이 앞서는 재정렬 가능 지점을 이벤트로 명시할 뿐이다(무음 승계 금지).
/// `queue_entry_ids`는 구 좌석 큐 순서(= append 순서) 그대로다.
pub fn queue_migrated_payload(
    from_surface: u64,
    to_surface: u64,
    role: &str,
    migrated: &[QueueEntry],
) -> Value {
    json!({
        "from_surface": from_surface,
        "to_surface": to_surface,
        "queue_entry_ids": migrated.iter().map(|e| e.id.clone()).collect::<Vec<String>>(),
        "role": role,
    })
}

/// queue.reordered payload — 운영자 강제 배달(queue.deliver·G1 W2-E)이 비머리 항목을
/// `allow_reorder`로 머리에 끌어올릴 때 발행(신규 이벤트). 재정렬 발생 지점의 무음 금지
/// (결함 3 순서 역전 봉인)와 짝 — 배달 성패와 무관하게 재정렬 사실 자체를 기록한다.
/// cause 어휘(현행 1종): "force_deliver" (supersede 는 이번 릴리스 제외 — 브리프 확정).
/// 단수 큐 항목 id 키는 명명 계약대로 `queue_entry_id`(`entry_id` 키명 금지 — W-id 에코
/// 계열 `entry_ids`와 한 이벤트 패밀리에서 체계 혼동을 만들지 않는다).
pub fn queue_reordered_payload(
    surface_ref: &str,
    entry: &QueueEntry,
    from_index: usize,
    cause: &str,
) -> Value {
    json!({
        "surface_ref": surface_ref,
        "queue_entry_id": entry.id,
        "seq": entry.seq,
        "from_index": from_index,
        "to_index": 0,
        "cause": cause,
    })
}

/// ★(0.14.31 · WP-5 M) queue.expired hint 문구 계약 — `QUEUE_STARVED_HINT` 와 같은 이유로
/// **운영자(사람) 판단 전제 · LLM 자동 반응 금지**를 문면에 박는다: 이 이벤트·통지의 실소비자는
/// LLM 에이전트이고, "만료됐으니 revive 해라"로 읽히면 만료→반사적 revive→재만료 폭주 회로가
/// 열린다(부트 체인 ①폭주). 문면은 아래 payload 핀 테스트가 고정한다.
pub const QUEUE_EXPIRED_HINT: &str = "큐 항목이 TTL 을 넘겨 만료됐다(활성 큐에서 제외 · 보존 중). \
     운영자(사람) 판단 하에 cys queue revive <id> 로 재활성 또는 cys queue drop <id> 로 폐기. LLM \
     에이전트는 이 통지에 자동 반응(revive·drop·재전송) 금지";

/// queue.expired payload — 항목이 TTL 을 넘겨 활성 큐(`pending_queue`)에서 `expired_queue` 로
/// 이동한 사실(신규 이벤트 · WP-5 M). `queue_entry_id` 가 `cys queue revive|drop` 의 조준점이다.
/// `ttl_age_secs` 는 pause 누적을 뺀 TTL 나이(만료 판정에 실제로 쓰인 값), `wait_secs` 는 발신
/// 이후 벽시계 경과(원장 `wait_secs` 와 같은 정의).
pub fn queue_expired_payload(
    surface_ref: &str,
    role: Option<String>,
    e: &QueueEntry,
    now: f64,
    default_ttl: u64,
) -> Value {
    json!({
        "surface_ref": surface_ref,
        "role": role,
        "queue_entry_id": e.id,
        "seq": e.seq,
        "from": e.from,
        "origin": e.origin,
        "bytes": e.text.len(),
        "preview": e.text.chars().take(80).collect::<String>(),
        "enqueued_at": e.enqueued_at,
        "expired_at": e.expired_at.unwrap_or(now),
        "ttl_secs": queue_entry_ttl_secs(e, default_ttl),
        "ttl_age_secs": queue_entry_ttl_age_secs(e, now) as u64,
        "paused_total_secs": e.paused_total_secs as u64,
        "wait_secs": (now - e.enqueued_at).max(0.0) as u64,
        "hint": QUEUE_EXPIRED_HINT,
    })
}

/// ★(0.14.31 · WP-5 M) queue.revived payload — 운영자 `queue.revive` 로 만료 항목이 활성 큐 **꼬리**로
/// 되돌아간 사실(TTL 시계 재시작 · pause 크레딧 0). `already_active` 는 멱등 호출(이미 활성)이었음.
pub fn queue_revived_payload(
    surface_ref: Option<&str>,
    e: &QueueEntry,
    depth: usize,
    already_active: bool,
    by_surface: Option<u64>,
) -> Value {
    json!({
        "surface_ref": surface_ref,
        "queue_entry_id": e.id,
        "seq": e.seq,
        "revived_at": e.revived_at,
        "enqueued_at": e.enqueued_at,
        "depth": depth,
        "already_active": already_active,
        "by_surface": by_surface,
    })
}

/// ★(0.14.31 · WP-5 B-2②) queue.input_pending_reset payload — 데몬이 센 미제출 입력 바이트
/// (`pending_input_bytes`)가 화면 사실(커서행 빈 프롬프트 · 출력 정적 · 모달 없음)과 충분히
/// 오래 모순돼 **stale 로 판정되어 0 으로 리셋**된 사실. 리셋 자체는 배달이 아니며(같은 틱에
/// 배달하지 않는다), 이 이벤트는 그 리셋이 얼마나 자주 일어나는지 재는 관측 축이다.
pub fn queue_input_pending_reset_payload(
    surface_ref: &str,
    role: Option<String>,
    stale_bytes: u64,
    stale_secs: u64,
) -> Value {
    json!({
        "surface_ref": surface_ref,
        "role": role,
        "stale_bytes": stale_bytes,
        "stale_secs": stale_secs,
    })
}

/// (enqueued_at, seq) 기준 stable merge 삽입 위치 — 대상 큐에서 새 항목 `(at, seq)`보다
/// **뒤(더 신규)인 첫 인덱스**를 반환한다(순수 판정자·G1 W2-C).
/// - 동률은 기존/선삽입 항목 승(= stable — 같은 키의 복원 항목은 파일·seq 순서를 유지).
/// - enqueued_at 동률·역행(시계 스큐·NTP 점프)은 seq가 타이브레이커(boot 내 단조).
/// - NaN 비교 불능은 기존 항목 승(보수적 — 순서의 1차 진실은 deque 위치).
/// 반환값 == q.len()이면 순수 append(재정렬 없음), < q.len()이면 기존 항목이 뒤로 밀린다.
pub(crate) fn queue_merge_insert_pos(q: &VecDeque<QueueEntry>, at: f64, seq: u64) -> usize {
    for (i, e) in q.iter().enumerate() {
        // ★(0.14.31 · WP-5) 기존 항목의 시각 축은 순서 키(`order_at` = revived_at ∨ enqueued_at).
        let existing_is_newer = match e.order_at().partial_cmp(&at) {
            Some(std::cmp::Ordering::Greater) => true,
            Some(std::cmp::Ordering::Equal) => e.seq > seq,
            _ => false, // Less 또는 NaN — 기존 항목이 앞선다(보수적)
        };
        if existing_is_newer {
            return i;
        }
    }
    q.len()
}
/// Only emergency jobs obtain a ticket. The generation keeps an old completion
/// from revoking or settling a later writer on the same fire.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmergencyResolution { Zero, InFlight(u64), Effect }
#[derive(Debug, Default)]
pub(crate) struct FirstCall(AtomicU64);
impl FirstCall {
    const OPEN: u64 = 1;
    const ZERO: u64 = 2;
    const ENTERED: u64 = 3;
    const EFFECT: u64 = 4;
    /// A definitive zero after native entry (row 37 FIX2): never re-armed, unlike ZERO.
    const ZERO_ENTERED: u64 = 5;
    /// A new generation for a new emergency fire. Refused (false) while a first native
    /// call is ENTERED: no re-arm before that attempt's terminal.
    #[cfg_attr(test, track_caller)]
    pub(crate) fn reset(&self) -> bool {
        #[cfg(test)]
        if crate::handlers::why37::on() {
            return self.reset_why37(std::panic::Location::caller());
        }
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                ((n & 7) != Self::ENTERED).then(|| {
                    n.checked_add(8).expect("first-call generation exhausted") & !7
                })
            })
            .is_ok()
    }
    pub(crate) fn arm(&self) -> Option<u64> {
        let old = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                if matches!(n & 7, 0 | Self::ZERO) {
                    n.checked_add(8).map(|v| (v & !7) | Self::OPEN)
                } else {
                    None
                }
            })
            .ok()?;
        Some(((old + 8) & !7) | Self::OPEN)
    }
    #[cfg_attr(test, track_caller)]
    pub(crate) fn invalidate(&self) -> bool {
        matches!(self.resolution(), EmergencyResolution::Zero)
    }
    #[cfg_attr(test, track_caller)]
    pub(crate) fn resolution(&self) -> EmergencyResolution {
        #[cfg(test)]
        if crate::handlers::why37::on() {
            return self.resolution_why37(std::panic::Location::caller());
        }
        let mut word=self.0.load(Ordering::Acquire);
        loop {
            match word & 7 {
                Self::ENTERED=>return EmergencyResolution::InFlight(word & !7),
                Self::EFFECT=>return EmergencyResolution::Effect,
                Self::OPEN=>{},
                _=>return EmergencyResolution::Zero,
            }
            match self.0.compare_exchange_weak(word,(word & !7)|Self::ZERO,Ordering::AcqRel,Ordering::Acquire){
                Ok(_)=>return EmergencyResolution::Zero, Err(next)=>word=next,
            }
        }
    }
    pub(crate) fn completed_effect(&self, generation:u64)->Option<bool> {
        let word=self.0.load(Ordering::Acquire);
        if word & !7 != generation {return None;}
        match word & 7 {Self::EFFECT=>Some(true),Self::ENTERED=>Some(false),_=>None}
    }
    #[cfg_attr(test, track_caller)]
    pub(crate) fn revoke(&self, t: u64) {
        #[cfg(test)]
        if crate::handlers::why37::on() {
            return self.revoke_why37(std::panic::Location::caller(), t);
        }
        let _ = self.0.compare_exchange(
            t,
            (t & !7) | Self::ZERO,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
    pub(crate) fn still_open(&self, t: u64) -> bool {
        self.0.load(Ordering::Acquire) == t
    }
    fn enter(&self, t: u64) -> bool {
        self.0
            .compare_exchange(
                t,
                (t & !7) | Self::ENTERED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
    fn finish_effect(&self, t: u64) {
        let _ = self.0.compare_exchange(
            (t & !7) | Self::ENTERED,
            (t & !7) | Self::EFFECT,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
    /// The generation whose first native call is entered and has no terminal yet.
    pub(crate) fn in_flight(&self) -> Option<u64> {
        let word = self.0.load(Ordering::Acquire);
        (word & 7 == Self::ENTERED).then_some(word & !7)
    }
    /// Settles attempt `t` as a zero. `Some(entered)` when it ends zero: `false` before native
    /// entry (the open attempt is revoked), `true` for a definitive zero after native entry.
    pub(crate) fn settled_zero(&self, t: u64, native_zero: bool) -> Option<bool> {
        self.revoke(t);
        if native_zero {
            let _ = self.0.compare_exchange(
                (t & !7) | Self::ENTERED,
                (t & !7) | Self::ZERO_ENTERED,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
        let word = self.0.load(Ordering::Acquire);
        if word == (t & !7) | Self::ZERO {
            Some(false)
        } else {
            (word == (t & !7) | Self::ZERO_ENTERED).then_some(true)
        }
    }
}
/// Test-only twins: the same atomic steps in the same order; the word before and after comes out of the step itself.
/// First the step, then the look-up of the seat, then the text.
#[cfg(test)]
impl FirstCall {
    pub(crate) fn why37_word(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }
    fn reset_why37(&self, at: &std::panic::Location<'_>) -> bool {
        let step = |n: u64| {
            ((n & 7) != Self::ENTERED).then(|| {
                n.checked_add(8).expect("first-call generation exhausted") & !7
            })
        };
        let answer = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, step);
        let (before, after) = match answer {
            Ok(n) => (n, step(n).unwrap_or(n)),
            Err(n) => (n, n),
        };
        crate::handlers::why37::latch(self, "reset", at, before, after);
        answer.is_ok()
    }
    fn resolution_why37(&self, at: &std::panic::Location<'_>) -> EmergencyResolution {
        let mut word = self.0.load(Ordering::Acquire);
        loop {
            let settled = match word & 7 {
                Self::ENTERED => Some(EmergencyResolution::InFlight(word & !7)),
                Self::EFFECT => Some(EmergencyResolution::Effect),
                Self::OPEN => None,
                _ => Some(EmergencyResolution::Zero),
            };
            if let Some(answer) = settled {
                crate::handlers::why37::latch(self, "resolution", at, word, word);
                return answer;
            }
            let zero = (word & !7) | Self::ZERO;
            match self.0.compare_exchange_weak(word, zero, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    crate::handlers::why37::latch(self, "resolution", at, word, zero);
                    return EmergencyResolution::Zero;
                }
                Err(next) => word = next,
            }
        }
    }
    fn revoke_why37(&self, at: &std::panic::Location<'_>, t: u64) {
        let zero = (t & !7) | Self::ZERO;
        match self.0.compare_exchange(t, zero, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => crate::handlers::why37::latch(self, "revoke", at, t, zero),
            Err(now) => crate::handlers::why37::latch(self, "revoke", at, now, now),
        }
    }
}
pub(crate) struct EmergencyWrite {
    pub latch: Arc<FirstCall>,
    pub generation: u64,
    pub prepare: Box<dyn Fn() -> bool + Send + Sync>,
    /// The attempt's zero terminal; the argument says whether native entry was reached.
    pub zero: Box<dyn Fn(bool) + Send + Sync>,
}
/// On pre-handoff exits the handler, not the writer, still owns a proved zero.
pub(crate) struct EmergencyHandoff(Option<Arc<InjectGuard>>);
impl EmergencyHandoff {
    pub(crate) fn new(guard: Option<&Arc<InjectGuard>>) -> Self {
        Self(guard.filter(|g| g.cycle_spend.get().is_some()).cloned())
    }
    pub(crate) fn handed(&mut self) {
        self.0 = None;
    }
}
impl Drop for EmergencyHandoff {
    fn drop(&mut self) {
        if let Some(g) = &self.0 {
            g.emergency_zero(false);
        }
    }
}


/// ★(0.14.31 · 리뷰 R1 · codex blocking) 큐 배달의 **인계 가드** — "판정이 본 화면"과 "실제로
/// 바이트가 나가는 순간" 사이를 잇는 유일한 축.
///
/// 【무엇이 틀렸었나】 `deliver_head_locked` 는 판정 뒤 원장 선기록(파일 append · 회전 · 느릴 수
/// 있다)을 하고 나서 `try_send(Inject)` 했고, writer 는 세대를 보지 않았다. 그래서 원장 I/O 가
/// 막히는 동안 모달이 다 그려져도 그 승인으로 본문+CR 이 나갔다(codex 리뷰 blocking).
///
/// 【핸드셰이크】 상태는 세 값뿐이다: 0 pending · 1 claimed(writer 가 쓴다) · 2 aborted(아무도
/// 쓰지 않는다). 결판은 **CAS 로 단 한 번**만 나고, 진 쪽은 상대의 결정을 따른다.
///   · writer: 요청을 집자마자 `output_gen != expect_gen` 이면 CAS(0→2) 를 시도하고, 이기면 **한
///     바이트도 쓰지 않고** 버린다(Ctrl-U 선정리보다도 앞이라 화면 부작용 0). 세대가 같으면
///     CAS(0→1) 로 **소유권을 먼저 집고** 쓴다 — 그 CAS 에 지면(호출부가 이미 중단시켰다)
///     세대가 같아도 쓰지 않는다(codex 리뷰: "세대 load 와 CAS 는 한 원자 연산이 아니다").
///   · 호출부: 인계 성공 뒤 락을 놓고 유계 대기([`INJECT_GUARD_WAIT_MS`])로 결판을 본다. 아직
///     pending 이면 스스로 CAS(0→2)로 **중단**시킨다 — 종전 초안은 여기서 커밋(강제 주입)했으나
///     그것은 "writer 가 적체된 동안 모달이 떠도 결국 꽂는다" 는 정확한 반례를 남긴다(codex 리뷰).
///     오탐의 귀결은 **보류**여야 한다(§3-3). 항목은 큐로 되돌아가 다음 틱에 재시도된다.
///
/// 【한계 — 정직】 `claimed` 는 "writer 가 쓰기로 결정했다" 이지 "PTY 에 다 나갔다" 가 아니다.
/// 본문·flush·400ms·CR 중 실패하면 writer 는 루프를 끊는다(PTY 닫힘 = 좌석 사망). 이는 종전
/// (`try_send` 성공 = 배달)과 같은 계약이며 이 변경으로 나빠지지 않는다.
/// ★(0.14.31 · 성찰 Q1·Q2) writer 가 첫 바이트 앞에서 부르는 **안전 탐침** — 반환 true =
/// "지금 이 좌석에 큐 본문을 넣으면 안 된다".
///
/// 【종전 이름과 범위】 이 자리는 `ApprovalProbe` 였고 승인·관문 feed 만 다시 읽었다. 그런데
/// 비-alt(B1) 경로는 `expect_gen=None`(세대 불변 미요구 — 그 계약은 의도적이다)이라 **화면 축이
/// 통째로 없었고**, 남은 승인 feed 는 `check_approvals` 가 15초 주기로만 채운다. 즉 인계~쓰기
/// (≤800ms) 사이에 **새로 그려진 모달**을 원리상 볼 수 없었다 — 그 창에 본문+Return 이 나갔다.
/// 이제 탐침은 같은 자리에서 **현재 프레임의 화면**과 **pause** 까지 본다(생성자는
/// `governance::inject_safety_probe` 하나 — 판정 분리 금지).
///
/// `Weak<Daemon>`·`Weak<Surface>` 를 담아 만들므로 순환 참조가 없고(채널에 실린 요청이 좌석·데몬을
/// 살려 두지 않는다), 어느 쪽이든 이미 소멸했으면 **보수적으로 "막는다"** 를 답한다.
///
/// 왜 세대 카운터가 아니라 탐침인가: 승인·관문 pending 은 `feed_items` 여러 지점에서 바뀌고,
/// 단조 카운터를 심으려면 그 전 지점을 빠짐없이 계측해야 한다(하나라도 빠지면 가드가 조용히
/// 거짓 안심을 준다). 탐침은 **판정과 같은 함수**(`prompt_gate_verdict`·`no_marker_gate`·
/// `approval_or_gate_pending`)를 그대로 부르므로 판정 분리가 생기지 않는다.
///
/// 【호출 규약 — 락】 writer 는 어떤 큐 락도 쥐지 않은 채 이것을 부른다. 탐침이 잡는 락
/// (`queue_paused_until` · `feed_items` · `parser` · `last_output`)은 전부 리프이고 **차례로 잡았다
/// 놓는다** — `pending_queue`/`input_gate` 를 향하는 역간선이 없어야 한다(그 규약을 깨면 배달
/// 임계영역과 AB-BA 다 · codex 설계 검토 #1).
pub type SafetyProbe = Arc<dyn Fn() -> bool + Send + Sync>;

/// ★(0.14.31 · 리뷰 R1 · codex blocking) 큐 배달의 **인계 가드** — "판정이 본 화면"과 "실제로
/// 바이트가 나가는 순간" 사이를 잇는 유일한 축.
///
/// 【무엇이 틀렸었나】 `deliver_head_locked` 는 판정 뒤 원장 선기록(파일 append · 회전 · 느릴 수
/// 있다)을 하고 나서 `try_send(Inject)` 했고, writer 는 세대를 보지 않았다. 그래서 원장 I/O 가
/// 막히는 동안 모달이 다 그려져도 그 승인으로 본문+CR 이 나갔다(codex 리뷰 blocking).
///
/// 【두 축】 (0.14.31 · 리뷰 R2 · codex blocking B2)
///   · **출력 세대**(`expect_gen`) — 정적(quiet) 기반 판정 경로만 요구한다. 비-alt(B1) 경로는
///     `None` 이다: 그 계약이 스트리밍 중 배달을 허용하고, 불변을 요구하면 연속 출력 노드가
///     영구 기아다(기아 #1).
///   · **주입 안전**(`expect_approval` + [`SafetyProbe`]: pause · 승인·관문 · 현재 프레임의
///     화면) — **모든 경로**가 요구한다(★성찰 Q1·Q2).
///     §8("승인 대기 게이트는 어떤 경로에서도 면제되지 않는다"). 종전 가드에는 이 축이 없어서,
///     writer 가 적체된 800ms 사이에 승인 feed 가 늘어도(출력 세대는 그대로) 본문이 나갔다.
///
/// 【핸드셰이크】 상태는 다섯이다: 0 pending · **4 claiming(writer 가 소유권을 집고 재검사 중)** ·
/// 1 claimed(재검사까지 끝나 쓰기로 정했다) · 2 aborted(아무도 쓰지 않는다) · 3 acked(호출부가
/// claimed 를 **수확**했다 = 되돌릴 수 없다).
///   · writer: ⓐ 두 축을 읽어 하나라도 움직였으면 CAS(0→2)로 중단하고 **한 바이트도 쓰지 않는다**
///     ⓑ 같으면 CAS(0→**4**)로 소유권을 집고 ⓒ **집은 뒤 다시 한 번** 두 축을 읽는다 — 그 사이에
///     움직였으면 CAS(4→2)('늦은 중단'), 그대로면 CAS(4→1)로 확정한다.
///   ★(triage 2026-09-08 · codex blocking) ⓑ가 종전에 `CLAIMED` 를 **곧바로** 세웠던 것이 결함이다:
///     ⓒ의 재검사는 승인 탐침(데몬 락 + 스캔)이라 짧지 않은데, 그 창에서 호출부가 `CLAIMED` 를
///     수확(`ACKED`)하면 늦은 중단 CAS 가 실패해 **승인·모달이 뜬 화면에도 본문+CR 이 나갔다**.
///     `CLAIMING` 은 "안전 판정 완료 · 쓰기 권한 · 배달 보고" 를 분리한다 — 재검사가 끝나기
///     전에는 아무도 수확하지 못하므로 늦은 중단이 항상 성립한다. 남는 창은 ⓒ의 마지막 탐침과
///     첫 바이트 사이뿐이고(그 창은 어떤 설계로도 남는다 — 락을 쓰기까지 쥐지 않는 한),
///     그 창의 귀결은 종전과 같다(노트 잔여).
///   · 호출부: 인계 뒤 락을 놓고 유계 대기([`INJECT_GUARD_WAIT_MS`])로 결판을 본다. `CLAIMED` 를
///     보면 CAS(1→3)로 **수확**하고 그 뒤부터 늦은 중단은 성립하지 않는다(수확한 배달은 반드시
///     쓰인다 = 보고된 배달이 사라지지 않는다). 아직 pending **또는 claiming(재검사 중)** 이면
///     스스로 CAS(0→2)·CAS(4→2)로 중단시킨다 — 반환 계약은 두 값(`CLAIMED`·`ABORTED`)뿐이다
///     (`CLAIMING` 이 새면 호출부가 "ABORTED 가 아니다" 를 배달로 읽어 쓰이지도 않은 항목을 큐에서
///     뺀다 · codex 치명 반례) —
///     마감에서 커밋(강제 주입)하지 않는 이유는 "writer 가 적체된 동안 모달이 떠도 결국 꽂는다"
///     는 정확한 반례 때문이다(codex 리뷰). 오탐의 귀결은 **보류**여야 한다(§3-3).
///
/// 【한계 — 정직】 `claimed`(수확됨)는 "writer 가 쓰기로 결정했다" 이지 "PTY 에 다 나갔다" 가
/// 아니다. 본문·flush·400ms·CR 중 실패하면 writer 는 루프를 끊는다(PTY 닫힘 = 좌석 사망). 이는
/// 종전(`try_send` 성공 = 배달)과 같은 계약이며 이 변경으로 나빠지지 않는다.
pub struct InjectGuard {
    #[cfg(test)]
    pub(crate) win_diag: crate::agent_queue_tests::WinDiag,
    #[cfg(test)]
    win_diag_created: Instant,
    #[cfg(test)]
    pub(crate) why37: crate::handlers::why37::Attempt,
    /// 판정이 본 출력 세대(짝수 = 발행 완료). `None` = 이 경로는 출력 세대 불변을 요구하지 않는다.
    pub expect_gen: Option<u64>,
    /// 그 surface 의 `output_gen`(공유 카운터).
    pub output_gen: Arc<AtomicU64>,
    /// 판정이 본 승인·관문 pending 사실.
    pub expect_approval: bool,
    /// ★(성찰 Q1·Q2) 지금의 **주입 안전**(pause · 승인·관문 · 현재 프레임의 화면)을 다시 읽는
    /// 탐침(`None` = 검체 전용 · 축 없음).
    pub safety: Option<SafetyProbe>,
    /// 0 = pending · 1 = claimed · 2 = aborted · 3 = acked(호출부가 claimed 를 수확했다).
    pub state: AtomicU8,
    /// Bounded wake only: cancellation cannot execute a settlement callback inline.
    cancel_wake: std::sync::OnceLock<ControllerWake>,
    pub(crate) cycle_reading_deadline: std::sync::OnceLock<std::time::Instant>,
    pub(crate) cycle_spend: std::sync::OnceLock<EmergencyWrite>,

}

impl std::fmt::Debug for InjectGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InjectGuard")
            .field("expect_gen", &self.expect_gen)
            .field("expect_approval", &self.expect_approval)
            .field("state", &self.state.load(Ordering::Relaxed))
            .finish()
    }
}

/// 가드 상태 상수 — 숫자를 코드 여기저기에 흩지 않는다.
pub const INJECT_PENDING: u8 = 0;
pub const INJECT_CLAIMED: u8 = 1;
pub const INJECT_ABORTED: u8 = 2;
/// 호출부가 `CLAIMED` 를 수확했다 — 이 뒤로 writer 의 늦은 중단은 성립하지 않는다.
pub const INJECT_ACKED: u8 = 3;
/// ★(0.14.31 · triage 2026-09-08 · codex blocking) **재검사 중** — writer 가 소유권을 집었으나
/// 안전 재검사(승인 탐침)를 아직 끝내지 않았다. 이 상태는 **수확 대상이 아니다**(호출부는 계속
/// 기다린다) — 그래야 "ACK 가 늦은 중단을 무력화한다" 는 결함이 자리 자체를 잃는다.
/// 처분자·호출부는 이 상태를 `ABORTED` 로 되돌릴 수 있고, 그때 writer 의 확정 CAS 가 실패해
/// **한 바이트도 쓰이지 않는다**(§3-3 보류 방향).
pub const INJECT_CLAIMING: u8 = 4;

/// 호출부가 writer 의 결판을 기다리는 상한(ms). writer 는 큐 배달 좌석에서 사실상 항상 유휴
/// (배달 최소 간격 10s)라 평시 수십 µs 안에 결판난다. 값을 800 으로 둔 이유: writer 가 **직전
/// 주입**을 처리 중이면 그 arm 은 본문 → `cr_delay_ms`(400) → CR 로 최대 ~0.5s 를 쓴다. 그보다
/// 짧으면 정상적인 연속 쓰기마다 배달이 한 틱씩 미뤄진다(불필요한 지연). 그보다 길면 watchdog
/// 틱이 surface 하나에 그만큼 묶인다 — 그래서 **틱 전체의 결판 예산**을 따로 둔다
/// (`governance::QUEUE_TICK_SETTLE_BUDGET_MS` · 리뷰 R2 codex major).
pub const INJECT_GUARD_WAIT_MS: u64 = 800;

const INJECT_CONTROLLER_OWNED: u8 = 0x80;
pub const INJECT_PROOF_PENDING: u8 = INJECT_CONTROLLER_OWNED | INJECT_PENDING;
// Legacy numeric API only: production callers must match settle_handoff exhaustively.
pub const INJECT_INVALID: u8 = 0x7f;

/// Coalesced notification only, never authority to write or to declare cleanup complete.
/// The private sender guarantees a positive-capacity channel. Its consumer must scan ALL
/// registered guards after a wake; a full channel means that such a scan is already pending.
#[derive(Clone, Debug)]
pub(crate) struct ControllerWake {
    sender: std::sync::mpsc::SyncSender<()>,
}

pub(crate) fn controller_wake_channel() -> (ControllerWake, std::sync::mpsc::Receiver<()>) {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    (ControllerWake { sender }, receiver)
}

impl ControllerWake {
    pub(crate) fn notify(&self) {
        // Disconnection never proves cleanup. The persistent guard state remains authoritative.
        let _ = self.sender.try_send(());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectHandoff {
    CallerClaimed,
    CallerAborted,
    // This is an ownership result, including an abort whose cleanup belongs to the controller.
    // It is never proof that a byte was written or that native discovery is still running.
    ControllerOwned,
    InvalidState(u8), // neither accepted pending nor proven cancellation
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectCleanupOwner { Caller, Controller }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeferGuardError {
    MissingCancelWake,
    AlreadyConfigured,
    NotPending(u8),
    InvalidState(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuardRevalidationSnapshot {
    pub raw_state: u8,
    pub expected_output_gen: Option<u64>,
    pub observed_output_gen: u64,
    pub expected_approval: bool,
    pub has_safety_probe: bool,
}

impl GuardRevalidationSnapshot {
    pub fn output_is_stale(&self) -> bool {
        self.expected_output_gen.is_some_and(|g| g != self.observed_output_gen)
    }
}


impl InjectGuard {
    pub fn new(
        expect_gen: Option<u64>,
        output_gen: Arc<AtomicU64>,
        expect_approval: bool,
        safety: Option<SafetyProbe>,
    ) -> Self {
        Self {
            expect_gen,
            output_gen,
            expect_approval,
            safety,
            state: AtomicU8::new(INJECT_PENDING),
            cancel_wake: std::sync::OnceLock::new(),
            cycle_reading_deadline: std::sync::OnceLock::new(),
            cycle_spend: Default::default(),
            #[cfg(test)]
            win_diag: crate::agent_queue_tests::WinDiag::default(),
            #[cfg(test)]
            win_diag_created: Instant::now(),
            #[cfg(test)]
            why37: Default::default(),
        }
    }

    // The controller registers bounded capacity and the exact provisional job BEFORE deferral.
    // Successful ownership CAS activates that record; failed CAS leaves cleanup with the caller.
    // The installed wake only schedules a coalesced scan, never inline cleanup under queue locks.
    fn decode_state(raw: u8) -> Option<(u8, u8)> {
        let phase = raw & !INJECT_CONTROLLER_OWNED;
        matches!(phase, INJECT_PENDING | INJECT_CLAIMING | INJECT_CLAIMED | INJECT_ACKED | INJECT_ABORTED)
            .then_some((raw & INJECT_CONTROLLER_OWNED, phase))
    }

    pub fn defer_to_controller(
        &self,
        wake: ControllerWake,
    ) -> Result<(), DeferGuardError> {
        self.install_pending_wake(wake)?;
        self.commit_controller_ownership()
    }

    fn install_pending_wake(
        &self,
        wake: ControllerWake,
    ) -> Result<(), DeferGuardError> {
        let raw = self.state.load(Ordering::Acquire);
        Self::decode_state(raw).ok_or(DeferGuardError::InvalidState(raw))?;
        if self.cancel_wake.get().is_some() {
            return Err(DeferGuardError::AlreadyConfigured);
        }
        if raw != INJECT_PENDING {
            return Err(DeferGuardError::NotPending(raw));
        }
        self.cancel_wake.set(wake).map_err(|_| DeferGuardError::AlreadyConfigured)
    }

    fn commit_controller_ownership(&self) -> Result<(), DeferGuardError> {
        if self.cancel_wake.get().is_none() {
            return Err(DeferGuardError::MissingCancelWake);
        }
        match self.state.compare_exchange(
            INJECT_PENDING, INJECT_PROOF_PENDING, Ordering::AcqRel, Ordering::Acquire,
        ) {
            Ok(_) => Ok(()),
            Err(raw) if Self::decode_state(raw).is_none() => Err(DeferGuardError::InvalidState(raw)),
            Err(raw) => Err(DeferGuardError::NotPending(raw)),
        }
    }

    pub fn cleanup_owner(&self) -> Result<InjectCleanupOwner, u8> {
        let raw = self.state.load(Ordering::Acquire);
        match Self::decode_state(raw) {
            Some((0, _)) => Ok(InjectCleanupOwner::Caller),
            Some(_) => Ok(InjectCleanupOwner::Controller),
            None => Err(raw),
        }
    }

    pub fn revalidation_snapshot(&self) -> GuardRevalidationSnapshot {
        GuardRevalidationSnapshot {
            raw_state: self.state.load(Ordering::Acquire),
            expected_output_gen: self.expect_gen,
            observed_output_gen: self.output_gen.load(Ordering::Acquire),
            expected_approval: self.expect_approval,
            has_safety_probe: self.safety.is_some(),
        }
    }

    fn wake_controller_after_abort(&self, aborted: u8) {
        if aborted & INJECT_CONTROLLER_OWNED == 0 {
            return;
        }
        if let Some(wake) = self.cancel_wake.get() {
            // Full: a coalesced scan wake is already pending. The consumer MUST scan every
            // registered pending guard. Disconnected: bytes remain forbidden, cleanup is not proven.
            // Neither case may call cleanup inline or fall back to a blocking send.
            wake.notify();
        }
    }

    pub fn settle_handoff(&self, wait_ms: u64) -> InjectHandoff {
        let deadline = Instant::now() + std::time::Duration::from_millis(wait_ms);
        loop {
            let raw = self.state.load(Ordering::Acquire);
            let Some((owner, phase)) = Self::decode_state(raw) else {
                return InjectHandoff::InvalidState(raw);
            };
            if owner != 0 {
                return InjectHandoff::ControllerOwned;
            }
            match phase {
                INJECT_PENDING | INJECT_CLAIMING => {}
                INJECT_CLAIMED => {
                    if self.state.compare_exchange(INJECT_CLAIMED, INJECT_ACKED, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                        return InjectHandoff::CallerClaimed;
                    }
                    continue;
                }
                INJECT_ACKED => return InjectHandoff::CallerClaimed,
                INJECT_ABORTED => return InjectHandoff::CallerAborted,
                _ => return InjectHandoff::InvalidState(raw),
            }
            if self.output_moved() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        loop {
            let raw = self.state.load(Ordering::Acquire);
            let Some((owner, phase)) = Self::decode_state(raw) else {
                return InjectHandoff::InvalidState(raw);
            };
            if owner != 0 {
                return InjectHandoff::ControllerOwned;
            }
            match phase {
                INJECT_PENDING | INJECT_CLAIMING => {
                    if self.state.compare_exchange(raw, INJECT_ABORTED, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                        return InjectHandoff::CallerAborted;
                    }
                }
                INJECT_CLAIMED => {
                    if self.state.compare_exchange(INJECT_CLAIMED, INJECT_ACKED, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                        return InjectHandoff::CallerClaimed;
                    }
                }
                INJECT_ACKED => return InjectHandoff::CallerClaimed,
                INJECT_ABORTED => return InjectHandoff::CallerAborted,
                _ => return InjectHandoff::InvalidState(raw),
            }
        }
    }
    /// 출력 세대가 판정 시점과 달라졌는가(락 없는 원자 읽기 — 호출부 대기 루프가 쓴다).
    fn output_moved(&self) -> bool {
        #[cfg(test)]
        if self.win_diag.enabled() {
            return self.expect_gen.is_some_and(|expected| {
                let observed = self.output_gen.load(Ordering::Acquire);
                self.win_diag.record(|| format!("output_operand expected={expected} observed={observed}"));
                observed != expected
            });
        }
        #[cfg(test)]
        if let Some(t) = self.why37.asked() {
            return self.expect_gen.is_some_and(|g| {
                let observed = self.output_gen.load(Ordering::Acquire);
                t.generation(g, observed);
                observed != g
            });
        }
        self.expect_gen.is_some_and(|g| self.output_gen.load(Ordering::Acquire) != g)
    }
    /// ★(0.14.31 · 성찰 Q1·Q2) **무거운 축** — 안전 탐침을 실제로 돌린다(pause · 승인·관문 ·
    /// 현재 프레임의 화면). writer 스레드만 부르고, `claim_for_write` 에서 **정확히 한 번** 돈다
    /// (`CLAIMING` 을 집은 뒤 · 확정 CAS 앞). 종전에는 소유권을 집기 **전에도** 한 번 돌아 좌석당
    /// 2회였는데, `CLAIMING` 은 취소 가능한 상태라 앞의 무거운 검사는 안전에 기여하지 않으면서
    /// writer 를 두 배로 묶었다(codex 설계 검토 #2·#6).
    fn injection_blocked_now(&self) -> bool {
        match &self.safety {
            // 탐침을 **항상** 부른다(단락 평가로 관측을 건너뛰면 계측이 사라진다).
            Some(p) => {
                let now = p();
                #[cfg(test)]
                self.win_diag.record(|| format!("safety_probe result={now} expected_approval={}", self.expect_approval));
                #[cfg(test)]
                if let Some(t) = self.why37.asked() {
                    let text = format!("probe={now} expected_approval={}", self.expect_approval);
                    if now || self.expect_approval {
                        t.refuse("A4", "injection_blocked", &text);
                    } else {
                        t.note("injection_blocked", &text);
                    }
                }
                now || self.expect_approval
            }
            None => false,
        }
    }

    /// 두 축 중 하나라도 **주입을 막는가**(안전 탐침 포함 — writer 만 쓴다).
    ///
    /// ★(0.14.31 · triage 2026-09-08 · codex blocking) 승인 축은 종전에 **변화**만 봤다
    /// (`p() != expect_approval`). 그래서 판정 뒤 다시 읽은 "지금 승인 대기 중"(`expect_approval
    /// == true`)이 **정상 기대값**으로 채택되면, 승인이 계속 대기 중이어도 축이 움직이지 않아
    /// writer 가 본문+CR 을 그대로 썼다 — 승인 창에 Return 을 넣는 것이 정본 §8("승인 대기
    /// 게이트는 어떤 경로에서도 면제되지 않는다")이 금지한 바로 그 동작이다.
    ///
    /// 지금은 **절대 거부**다: `지금 승인 대기 = 거부` ∨ `판정이 승인을 봤다 = 거부`
    /// (= `now || expect_approval`). 두 번째 항이 남는 이유는 종전 핀 그대로다 — 판정이 본 재료가
    /// 사라지는 것도 변화이고, 그 판정은 이미 무효다. 탐침이 없으면(`None` = 검체 전용) 이 축은
    /// 없다(종전과 같다).
    pub(crate) fn emergency_prepare(&self, fresh_receiver: impl FnOnce() -> bool) -> bool {
        let Some(tx) = self.cycle_spend.get() else {
            return true;
        };
        #[cfg(test)]
        if let Some(t) = self.why37.asked() {
            // The same five questions in the same order, each asked once and only after a yes.
            let _scope = crate::handlers::why37::scope(Some(t.clone()));
            let open = tx.latch.still_open(tx.generation);
            return t.permit("prepare.permit", tx.generation, open, tx.latch.why37_word())
                && t.step("A9", "prepare.spend", (tx.prepare)())
                && t.step("A9", "prepare.axes", !self.axes_moved())
                && t.step("A9", "prepare.receiver", fresh_receiver())
                && t.step("A9", "prepare.output", !self.output_moved());
        }
        tx.latch.still_open(tx.generation)
            && (tx.prepare)()
            && !self.axes_moved()
            && fresh_receiver()
            && !self.output_moved()
    }
    pub(crate) fn emergency_enter(&self) -> bool {
        let Some(tx) = self.cycle_spend.get() else {
            return true;
        };
        #[cfg(test)]
        if let Some(t) = self.why37.asked() {
            let at = self.cycle_reading_deadline.get().copied();
            if !t.deadline("enter.deadline", Instant::now(), at) {
                return false;
            }
            let entered = tx.latch.enter(tx.generation);
            return t.permit("enter.permit", tx.generation, entered, tx.latch.why37_word());
        }
        self.cycle_reading_deadline
            .get()
            .is_some_and(|at| Instant::now() < *at)
            && tx.latch.enter(tx.generation)
    }
    pub(crate) fn emergency_effect(&self) {
        if let Some(tx) = self.cycle_spend.get() {
            tx.latch.finish_effect(tx.generation);
        }
        #[cfg(test)]
        if let Some(t) = self.why37.asked() {
            t.end("written");
        }
    }
    pub(crate) fn emergency_zero(&self, native_zero: bool) {
        if let Some(tx) = self.cycle_spend.get() {
            if let Some(entered) = tx.latch.settled_zero(tx.generation, native_zero) {
                (tx.zero)(entered);
            }
        }
        #[cfg(test)]
        if let Some(t) = self.why37.asked() {
            t.end("refused");
        }
    }

    fn axes_moved(&self) -> bool {
        self.output_moved() || self.injection_blocked_now()
    }
    /// writer 쪽 결판 — 반환 true = **내가 쓴다**.
    pub fn claim_for_write(&self) -> bool {
        #[cfg(test)]
        self.win_diag.record(|| format!("writer_claim enter age={:?} snapshot={:?}", self.win_diag_created.elapsed(), self.revalidation_snapshot()));
        loop {
            let raw = self.state.load(Ordering::Acquire);
            #[cfg(test)]
            self.win_diag.record(|| format!("writer_claim state_operand={raw}"));
            let Some((owner, phase)) = Self::decode_state(raw) else { return false };
            #[cfg(test)]
            if let Some(t) = self.why37.asked() {
                let text = format!("raw={raw} expect_gen={:?} output_gen={}", self.expect_gen, self.output_gen.load(Ordering::Acquire));
                if matches!(phase, INJECT_PENDING | INJECT_CLAIMED | INJECT_ACKED) {
                    t.note("claim.state", &text);
                } else {
                    t.refuse("A9", "claim.state", &text);
                }
            }
            match phase {
                INJECT_CLAIMED | INJECT_ACKED => return true,
                INJECT_PENDING => {}
                _ => return false,
            }
            if self.output_moved() {
                #[cfg(test)]
                self.win_diag.record(|| format!("writer_claim output_moved raw={raw} snapshot={:?}", self.revalidation_snapshot()));
                let aborted = owner | INJECT_ABORTED;
                if self.state.compare_exchange(raw, aborted, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    self.wake_controller_after_abort(aborted);
                    return false;
                }
                continue;
            }
            let claiming = owner | INJECT_CLAIMING;
            if self.state.compare_exchange(raw, claiming, Ordering::AcqRel, Ordering::Acquire).is_err() {
                continue;
            }
            // Cancellation may win while this predicate runs. A caller cannot acknowledge Claiming.
            if self.axes_moved() || self.cycle_reading_deadline.get().is_some_and(|at|std::time::Instant::now()>=*at) {
                #[cfg(test)]
                self.win_diag.record(|| format!("writer_claim axes_moved claiming={claiming} snapshot={:?}", self.revalidation_snapshot()));
                #[cfg(test)]
                if let Some(t) = self.why37.asked() {
                    // The line above asks the deadline only when the axes gave no refusal. Time only runs forward: a deadline
                    // that had passed there has passed here too.
                    if t.refused() {
                        t.note("claim.deadline", "not_asked");
                    } else if let Some(at) = self.cycle_reading_deadline.get().copied() {
                        t.deadline("claim.deadline", Instant::now(), Some(at));
                    }
                }
                let aborted = owner | INJECT_ABORTED;
                if self.state.compare_exchange(claiming, aborted, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    self.wake_controller_after_abort(aborted);
                }
                return false;
            }
            return self.state.compare_exchange(
                claiming, owner | INJECT_CLAIMED, Ordering::AcqRel, Ordering::Acquire,
            ).is_ok();
        }
    }
    /// ★(0.14.31 · 리뷰 R2 · codex blocking) **처분자의 취소** — 아직 아무도 결판내지 않았으면
    /// 중단으로 확정한다. 반환 true = "이 인계는 한 바이트도 쓰지 않는다"(그러므로 항목을 처분해도
    /// 된다). false = writer 가 이미 쓰기로 확정했다 → 그 항목은 **배달 중**이므로 처분하지 않는다
    /// (폐기 통지 뒤 실제 주입 = 승인·빈 좌석 사고로 이어지는 방향이라 그쪽을 택하지 않는다).
    #[cfg_attr(test, track_caller)]
    pub fn abort_if_pending(&self) -> bool {
        #[cfg(test)]
        if let Some(t) = self.why37.asked() {
            t.note("guard.abort", &format!("asked_by={}", crate::handlers::why37::place(std::panic::Location::caller())));
        }
        if let Some(tx)=self.cycle_spend.get(){tx.latch.revoke(tx.generation);}
        loop {
            let raw = self.state.load(Ordering::Acquire);
            let Some((owner, phase)) = Self::decode_state(raw) else { return false };
            match phase {
                INJECT_ABORTED => return true,
                INJECT_PENDING | INJECT_CLAIMING => {
                    let aborted = owner | INJECT_ABORTED;
                    if self.state.compare_exchange(raw, aborted, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                        self.wake_controller_after_abort(aborted);
                        return true;
                    }
                }
                _ => return false,
            }
        }
    }
    /// Legacy-only timing contract below; production callers use the exhaustive settle_handoff result.
    /// Managed/invalid states return explicit sentinels, never a legacy success inequality.
    /// 호출부의 결판 대기 — 반환값은 `INJECT_CLAIMED`(writer 가 쓴다) 또는 `INJECT_ABORTED`.
    ///
    /// 두 가지 방식으로 끝난다.
    ///   ① **빠른 중단**: 기다리는 동안 출력 세대가 움직이면 그 판정은 이미 무효다 — 더 기다리지
    ///      않고 중단시킨다(writer 가 아직 요청을 집지도 않았을 수 있다). 승인 축은 여기서 보지
    ///      않는다 — 그 축의 권위 판정은 **writer 가 첫 바이트 앞에서** 하고(락이 필요하다),
    ///      이 루프는 락 없는 원자 읽기만 한다.
    ///   ② **마감 중단**: writer 가 선행 요청(예: 다른 주입의 cr_delay 400ms)으로 늦으면 마감에서
    ///      중단시킨다. 커밋하지 **않는** 이유: 그때 쓰기는 수백 ms 뒤에 일어나고 그 사이 화면이
    ///      바뀌어도 아무도 다시 보지 않는다(codex 리뷰의 정확한 반례). 항목은 큐에 남아 다음 틱에
    ///      **다시 판정**되므로 유실이 아니라 지연이다(§3-3).
    pub fn settle(&self, wait_ms: u64) -> u8 {
        match self.settle_handoff(wait_ms) {
            InjectHandoff::CallerClaimed => INJECT_CLAIMED,
            InjectHandoff::CallerAborted => INJECT_ABORTED,
            InjectHandoff::ControllerOwned => INJECT_PROOF_PENDING,
            InjectHandoff::InvalidState(_) => INJECT_INVALID,
        }
    }
}

/// ★(0.14.31 · 리뷰 R2 · codex blocking) 결판 대기 중인 인계의 **공유 예약**. 항목은 아직 활성
/// 큐에 있고(persist·`queue.list` 가 그대로 본다), 이 레코드가 "그 항목들은 지금 인계 중" 을 알린다.
#[derive(Debug)]
pub struct InjectReservation {
    /// 이번 인계에 실린 항목 id 들(병합분 포함).
    pub ids: Vec<String>,
    /// 그 인계의 가드 — 처분자가 이것으로 인계를 취소한다.
    pub guard: Arc<InjectGuard>,
}

/// ★(0.14.52 · S-a) Why this seat's queue is held after an agent-write terminal (design 4.5/4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueHoldKind {
    /// Refused before any byte (receiver proof / journal): retried on backoff 1, 2, 4, 8, then 30 s.
    Refused,
    /// Stopped byte-exactly by a resumable loss: only the SAME request may continue (S4-1);
    /// nothing else is typed into this seat meanwhile. The hand-off reservation is kept.
    PartialExact,
    /// Stopped at an unknown point: never retyped; reconciliation owns it. Reservation kept.
    PartialUnknown,
    /// The Codex CLI handover owns the reserved IDs until settlement.
    Handover,
}

/// ★(0.14.52 · S-a) One hold episode of a seat's queue. Leaf lock; one coalesced notice per episode.
#[derive(Debug, Clone)]
pub struct QueueHold {
    pub kind: QueueHoldKind,
    pub reason: String,
    pub request_id: String,
    pub entry_ids: Vec<String>,
    /// Start of the episode (kept across same-kind retries).
    pub since: Instant,
    /// Refusals in this episode (Refused only).
    pub attempts: u32,
    /// Earliest tick retry (Refused only).
    pub next_retry: Option<Instant>,
    /// Where a partial request stopped.
    pub envelope: Option<crate::agent_write::Envelope>,
    /// The episode's single notice was published.
    pub notified: bool,
    /// ★(0.14.52 · S-a C7b) PartialExact only: what the SAME request needs to continue (S4-1). Taken by the resume
    /// hand-off; `None` after a restart (no resume across a restart) and for every other kind.
    pub resume: Option<Arc<crate::governance::QueueResume>>,
    /// ★(0.14.52 · S-a C7b) A resumed run of this request is in the writer: no second resume, no notice, no release.
    pub resuming: bool,
}

/// ★(0.14.52 · S-a C7a) A partial-write hold as persisted across a daemon restart (`queue-write-holds.json`, keyed by
/// every held queue entry id). Without it a restart restores the entries and hands them off again onto the composer that
/// already holds their prefix (retype - the double-delivery direction). Never carries body text.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedWriteHold {
    pub kind: String,
    pub reason: String,
    pub request_id: String,
    pub entry_ids: Vec<String>,
    pub body_offset: usize,
    /// Wall-clock epoch seconds when the hold was set (the age survives the restart).
    pub held_at: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handover: Option<crate::codex_channel::HandoverCheckpoint>,
}

impl PersistedWriteHold {
    fn visible_in_hold_file(&self) -> bool {
        self.handover.as_ref().is_none_or(|h| !h.is_preparing())
    }
}

pub const WRITE_HOLDS_FILE: &str = "queue-write-holds.json";

/// ★(0.14.52 · S-a C7e) An untokened body held untyped awaiting its caller's Return (`submit_assoc`), as persisted across a
/// daemon restart - ids, seat, age, length and digest only, never the text. The next daemon disposes each one explicitly
/// (undelivered, never typed): caller keys and agent epochs do not survive a restart, so no Return can bind it again.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedHeldBody {
    pub request_id: String,
    pub surface_id: u64,
    pub role: Option<String>,
    /// Wall-clock epoch seconds when the body was received.
    pub held_at: f64,
    pub chars: usize,
    pub text_sha256: String,
}

pub const HELD_BODIES_FILE: &str = "submit-held.json";
/// ★(0153 SEND-HELD) Durable record of held bodies that were not delivered (one JSON line each, listed by `queue.list
/// held:true`): every disposal keeps the body's text (owner-only file); a daemon-restart disposal names the body but has
/// no text (`submit-held.json` never stores it). Rotated to `.1` past [`HELD_RECORD_ROTATE_BYTES`], one generation kept.
pub const HELD_UNDELIVERED_LOG: &str = "submit-held-undelivered.jsonl";
pub const HELD_RECORD_ROTATE_BYTES: u64 = 4 << 20;
/// ★(0153 SEND-HELD FIX 1) Record lines that could not be written yet wait in memory, at most this many ...
pub const HELD_PENDING_MAX: usize = 64;
/// ... and at most this many bytes of them (one rotation size, so a later write of the whole set does not rotate its own
/// lines away). The newest line is always kept, whatever its size (one request line is at most 10 MiB).
pub const HELD_PENDING_MAX_BYTES: usize = HELD_RECORD_ROTATE_BYTES as usize;

/// Load `submit-held.json` (missing or unreadable -> nothing to dispose).
pub(crate) fn load_held_bodies(dir: &std::path::Path) -> Vec<PersistedHeldBody> {
    std::fs::read_to_string(dir.join(HELD_BODIES_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Load legacy holds with the existing restore policy until quarantine is decided at boot.
pub(crate) fn load_write_holds(dir: &std::path::Path) -> HashMap<String, PersistedWriteHold> {
    read_write_holds(dir).unwrap_or_default()
}

fn read_write_holds(dir: &std::path::Path) -> io::Result<HashMap<String, PersistedWriteHold>> {
    let path = dir.join(WRITE_HOLDS_FILE);
    let (file, len) = match open_feed(&path, false) {
        Ok(open) => open,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return match std::fs::symlink_metadata(&path) {
                Err(missing) if missing.kind() == io::ErrorKind::NotFound => Ok(HashMap::new()),
                _ => Err(error),
            };
        }
        Err(error) => return Err(error),
    };
    decode_write_holds(BufReader::new(file.take(len)))
}

pub(crate) fn decode_write_holds(reader: impl std::io::Read) -> io::Result<HashMap<String, PersistedWriteHold>> {
    let holds: Vec<PersistedWriteHold> = serde_json::from_reader(reader)?;
    let mut map = HashMap::new();
    for h in holds {
        for id in &h.entry_ids {
            map.insert(id.clone(), h.clone());
        }
    }
    Ok(map)
}

/// Refused-hold retry backoff (design 4.6): 1, 2, 4, 8, then 30 seconds.
pub const QUEUE_HOLD_BACKOFF_SECS: [u64; 5] = [1, 2, 4, 8, 30];

pub fn queue_hold_backoff(attempts: u32) -> std::time::Duration {
    let i = (attempts.max(1) as usize - 1).min(QUEUE_HOLD_BACKOFF_SECS.len() - 1);
    std::time::Duration::from_secs(QUEUE_HOLD_BACKOFF_SECS[i])
}

/// ★(0.14.52 · S-a) Writer request journal file in the state directory.
pub const WRITER_JOURNAL_FILE: &str = "writer-journal.jsonl";

/// ★(0.14.42 · A2) 짝 Return 흡수 표의 종류 — 발급 사유가 곧 흡수 응답의 `absorb_kind` 다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReturnTicketKind {
    /// 발신자의 `cys send` 본문이 큐로 **자동 전환**됐다(큐 Inject 가 CR 까지 제출한다) — 그 항목 id.
    Pair { entry_id: String },
    /// 남의 Return 이 이 발신자의 기계 본문을 **이미 제출했다**(가로채기 연쇄 차단용).
    Compensation,
}

/// ★(0.14.42 · B) 짝 Return 흡수 표의 **키** — 발신자 신원 등급(설계 B · A2 표 구조 재사용).
///
/// 검증 신원(커널 peer pid → 이 데몬의 좌석)이 있으면 **그것만** 쓴다(`Verified`). 없을 때만 CLI 가 싣는
/// 자기신고 `from`(CYS_SURFACE_ID)을 `Claimed` 로 쓴다 — 교차 소켓 발신자(HQ CEO → 부서장 등)는 이 데몬의
/// 좌석이 아니라 검증 신원이 없기 때문이다. 두 변형은 **서로 다른 키**다: `Verified(n)` 과 `Claimed(n)` 은
/// 서로의 표를 만들거나 쓰거나 지우지 않는다(로컬 좌석 n 과 원격 자기신고 n 의 우연한 번호 충돌 차단).
/// 결측은 값이 아니다 — 키가 `None` 인 호출자는 발급·흡수·소거를 모두 건너뛴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PairKey {
    /// 커널 peer pid 로 해석된 로컬 좌석 id.
    Verified(u64),
    /// 검증 신원이 없는 호출자의 자기신고 좌석 id(다른 데몬의 번호일 수 있다).
    Claimed(u64),
    /// ★(0.14.56 · P1 D9) Master/CEO targets only (`handlers::d9_pair_key`): no verified pane, so the kernel
    /// peer's parent process with its native birth (a reused pid is another caller). Never built from `from`.
    Process { parent_pid: u32, parent_birth_us: u64 },
}

impl PairKey {
    /// 좌석 번호(이벤트 `from` 표기용 — 등급은 [`PairKey::is_verified`] 로 따로 싣는다). `Process` has none.
    pub fn sid(self) -> Option<u64> {
        match self {
            PairKey::Verified(x) | PairKey::Claimed(x) => Some(x),
            PairKey::Process { .. } => None,
        }
    }

    pub fn is_verified(self) -> bool {
        matches!(self, PairKey::Verified(_))
    }
}

/// ★(0.14.42 · B) 좌석당 흡수 표 상한 — `Claimed` 키는 식별 불가 호출자의 자기신고라 번호 공간이
/// 열려 있다(검증 키는 좌석 수로 유계). 발급 때 만료 정리 뒤에도 넘치면 가장 오래된 표부터 퇴출한다.
/// 퇴출된 표의 결과는 '흡수 안 됨'(종전 0.14.41 쓰기)이라 안전 방향이다.
pub const RETURN_TICKETS_CAP: usize = 64;

/// ★(0.14.42 · A2) 대상 좌석·발신자당 1장 · 1회용 흡수 표(휘발 — 영속·관측 채널 비대상).
/// 흡수는 쓰기 1회를 **억제**만 한다(새 쓰기·적재 0). 표는 흡수 판정의 입력일 뿐이다.
#[derive(Debug, Clone)]
pub struct ReturnTicket {
    pub kind: ReturnTicketKind,
    /// 발급 시각(단조) — 나이 판정·CAS 소비의 식별자를 겸한다.
    pub issued: Instant,
}

/// ★(0.14.42 · 설계 H 리뷰 F2·F3) writer 의 **Inject arm 진행 표식** — 이 좌석 화면 composer 의 글자가 데몬 자신의
/// 붙여넣기일 수 있는 창(붙여넣기~CR 을 쓰는 중 ∨ 끝난 지 얼마 안 됨)을 판정자가 읽는다.
///
/// 【왜】 Inject 는 본문을 쓴 뒤 `cr_delay_ms`(400~500ms)가 지나야 CR 을 쓴다. 그 사이 다른 생산자가 H0 초안 축을
/// 보면 **우리 자신의 붙여넣기**를 초안으로 오인한다 — CEO 자동결재 둘째 건이 첫 건 붙여넣기에 걸려 사람에게
/// escalation 되던 결함(리뷰 F2 · 0.05~0.4s 간격 12/12). writer 는 단일 소비자라 뒤 Inject 가 앞 Inject 의 글자와
/// 한 제출로 섞이지 않는다(종전 HEAD 도 연속 주입했다). 그래서 이 창의 화면 초안은 보류 근거가 아니다.
///
/// 쓰기 = writer 스레드 단독([`run_writer_loop_tracked`] 의 Inject arm 이 begin/end) — 예외 `handed_at`(채널 생산자 ·
/// [`InjectTrack::note_handoff`]). 읽기 = H0 판정·채널 배달 간격.
/// 휘발(재기동·재생성 좌석은 빈 채로 출발 = 종전 동작). `handed_at` is leaf; `done_at` also spans nonblocking writer admission in `handoff_after_gap`.
#[derive(Debug, Default)]
pub struct InjectTrack {
    #[cfg(all(test, unix))]
    pub(crate) limit_gap_frame: Mutex<Option<std::sync::Weak<Surface>>>,
    #[cfg(test)]
    pub(crate) win_diag: crate::agent_queue_tests::WinDiag,
    /// Inject arm 이 (선정리)·붙여넣기·cr_delay·CR 을 쓰는 중이다.
    active: AtomicBool,
    /// 마지막 Inject arm 이 끝난 단조 시각(성공·실패 무관 — 끝난 뒤에는 화면만 남는다).
    done_at: Mutex<Option<Instant>>,
    /// Per-track deterministic pacing clock, frozen only by a regression specimen after a real terminal.
    #[cfg(test)]
    gap_test_now: Mutex<Option<Instant>>,
    /// ★(0.14.42 · H3 간격 경쟁) 채널 생산자가 Inject 를 writer 에 **넘긴**(try_send 직전) 단조 시각 —
    /// [`InjectTrack::handoff_pending`]. 채널 행 간격 전용이다(H0 자기 붙여넣기 귀속은 읽지 않는다 — 인계만 된 본문은 화면에 없다).
    /// ★(R2F-DM 2차 · B2) 표식은 시각과 함께 **순번**을 든다([`HandoffSlot`]) — '같은 표식인가' 는 순번으로, 경과·선후는 시각으로 가린다.
    handed_at: Mutex<HandoffSlot>,
    /// ★(R3SH-1) 마지막 **기계 본문**(데몬 Inject · CLI 기계 send) — 제출 CR 뒤에도 남는다. [`MachineBody`] doc.
    last_body: Mutex<Option<MachineBody>>,
    /// ★(R1-F4) 지금 Inject arm 이 시작된 단조 시각 — writer 가 쓰기에 막혀(stdin 을 읽지 않는 에이전트 · PTY 입력 버퍼 포화)
    /// `active` 가 내려오지 않는 것을 판정자가 가려낸다([`InjectTrack::stuck_over`]).
    began_at: Mutex<Option<Instant>>,
    /// ★(0.14.42 · S21-SETTLE) writer 에 넘겼으나 아직 소비하지 않은 **기계 제출 CR**(`WriteReq::SubmitAfterGap`) 수.
    /// 올림 = 핸들러 send_key(input_gate 안 · 인계 직전) · 내림 = writer(소비 뒤) 또는 핸들러(인계 실패).
    /// 원자 연산뿐이라 'input_gate 안에서는 pending_input leaf 만' 락 계약에 새 락을 더하지 않는다.
    submit_pending: AtomicU64,
    /// 마지막 제출 CR 을 writer 에 넘긴 정착 단조 ms([`settle_mono_ms`] · 0 = 없음) — 계수의 신선도 상한
    /// (writer 가 PTY 닫힘으로 끝나 계수가 남아도 상한 뒤에는 '진행 중' 으로 보지 않는다).
    submit_handed_ms: AtomicU64,
    /// 마지막 제출 CR(`SubmitAfterGap` · Inject arm 의 끝 CR)을 PTY 에 **실제로 쓴** 정착 단조 ms(0 = 없음).
    submit_written_ms: AtomicU64,
    /// 지금 Inject arm 이 시작된 정착 단조 ms(0 = 없음) — `began_at` 의 원자 사본(게이트 안 판독용 · 신선도 상한).
    inject_began_ms: AtomicU64,
    /// ★(0.14.42 · 수정 2회차 F1 · 재개) 보류한 제출 CR — [`WithheldSubmit`]. 쓰기 = writer 의 보류 탐침(적중 시) · 소비·폐기 =
    /// watchdog 틱의 재제출(`governance::resubmit_withheld_submits`). leaf 락(다른 락을 쥔 채 잡지 않는다).
    withheld: Mutex<Option<WithheldSubmit>>,
    /// Row 78: the withheld Return that is on its way to the pane again; the writer settles it ([`Self::submit_consumed`]).
    resubmitted: Mutex<Option<WithheldSubmit>>,
    /// ★(0.14.52 · S-a C7b) Writer requests that wrote at least one byte to this seat (any arm). A held partial write
    /// D9 retains this conservative total, including successful CPR and possibly partial failed attempts.
    wrote: AtomicU64,
    /// Ordinary writes and failed terminal replies; successful own replies do not taint resume.
    resume_write_epoch: AtomicU64,
}

/// ★(0.14.42 · 수정 2회차 F1 · 재개) 쓰지 않은(보류한) 제출 CR 의 기록 — 보류는 **버림이 아니라 미룸**이다. 창이 닫히고
/// 입력줄이 그대로 그 기계 본문이면 데몬이 그 CR 을 한 번 다시 쓴다(`governance::resubmit_withheld_submits`).
///
/// ★(수정 4회차 R3C-1) 기록은 시계 둘을 든다 — 재제출 틱(watchdog 5초)이 직전 틱 뒤 경과([`Self::advance`])를 나눠 더한다.
/// ⓐ `live_ms` = pause 가 아닌 대기 전부(외곽 상한 = 큐 TTL · 큐 항목의 pause 크레딧과 같은 규칙) · ⓑ `dialog_ms` = 지금
/// 열려 있는 창(질문·선택 창 ∨ 승인 대기)을 **연달아** 본 시간(창 대기 상한 `governance::WITHHELD_SUBMIT_WAIT_CAP_SECS` 은
/// 이것만 잰다 — 창이 닫힌 것을 보면 0). 종전(d59a1f5e)에는 상한이 보류 시각부터의 벽시계라 창이 곧 닫혀도 에이전트의 긴
/// 작업·pause 동안 기록을 버렸다(실 claude LT2 · 작업이 끝난 뒤 본문 미제출 · CLI 는 OK).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WithheldSubmit {
    /// 보류한 단조 시각(기록 식별 · 이벤트의 `withheld_ms_ago`).
    pub(crate) at: Instant,
    /// 보류 때 입력줄에 있던 마지막 기계 본문의 기록 시각([`MachineBody::at`]) — 그 뒤 새 기계 본문이 오면 기록은 낡았다.
    pub(crate) body_at: Instant,
    /// 보류한 Return 의 발신 좌석(이벤트 표기).
    pub(crate) from: Option<u64>,
    /// 재제출 틱이 이 기록을 마지막으로 잰 시각(생성 = `at`). pause 중 틱은 경과를 버리고 이 시각만 옮긴다(두 시계 정지).
    pub(crate) seen_at: Instant,
    /// pause 가 아닌 대기의 합(ms) — 외곽 상한(큐 TTL)이 재는 나이.
    pub(crate) live_ms: u64,
    /// 지금 열려 있는 창을 연달아 본 시간(ms) — 창이 닫힌 것을 본 틱에서 0(다음 창은 새 창).
    pub(crate) dialog_ms: u64,
    /// 직전 관측이 '창 열림'이었는가 — 보류 탐침 자체가 창 관측이라 생성 = true. 못 본 틱(사이클 창)은 false(사슬만 끊음).
    pub(crate) dialog_open: bool,
    /// ★(0.14.52 · S-a C7d · I10) The input count and input generation the withheld Return's own settlement left (design 4.5
    /// byte-exact: the body counted, the unwritten Return not) - the resubmission requires exactly these. `None` = a record
    /// whose Return was counted when it was handed off (the resubmission's own re-withhold): the count must then be 0.
    pub(crate) expect: Option<(u64, u64)>,
    /// Row 78: how many keys were let through as answers only by the look at the screen (`governance::beside_the_box`). One may
    /// have been a late one that edited the box, so with any of them the Return goes only over the whole body.
    pub(crate) unproven: u32,
    /// 2.9: no window held this Return back - it was written and the program did not take it (`governance::note_swallowed_returns`).
    pub(crate) swallowed: bool,
}

impl WithheldSubmit {
    /// 보류 탐침이 창을 본 순간의 기록 — 두 시계 0 · 창 열림.
    pub(crate) fn new(at: Instant, body_at: Instant, from: Option<u64>) -> Self {
        Self { at, body_at, from, seen_at: at, live_ms: 0, dialog_ms: 0, dialog_open: true, expect: None, unproven: 0, swallowed: false }
    }

    /// ★(R3C-1) 순수 — 틱 1회의 경과를 잰다: `seen_at` 을 `now` 로 옮기고, pause 가 아니면 `live_ms` 에 더한다.
    /// 반환 = 이번 틱이 창 시계에 넘길 경과(ms · pause 면 0 — pause 동안 두 시계는 멈춘다). `now` 가 `seen_at` 보다
    /// 이르면(시계 역행) 0.
    pub(crate) fn advance(&mut self, now: Instant, paused: bool) -> u64 {
        let d = u64::try_from(now.saturating_duration_since(self.seen_at).as_millis()).unwrap_or(u64::MAX);
        self.seen_at = self.seen_at.max(now);
        if paused {
            return 0;
        }
        self.live_ms = self.live_ms.saturating_add(d);
        d
    }

    /// ★(R3C-1) 순수 — 이번 틱의 창 관측을 창 시계에 반영한다. `Some(true)` 열림(직전 관측도 열림이면 경과를 더한다) ·
    /// `Some(false)` 닫힘(0 · 다음 창은 새 창) · `None` 못 봄(사슬만 끊는다 — 그 구간은 더하지도 0 으로 돌리지도 않는다).
    pub(crate) fn observe_dialog(&mut self, open: Option<bool>, elapsed_ms: u64) {
        match open {
            Some(true) => {
                if self.dialog_open {
                    self.dialog_ms = self.dialog_ms.saturating_add(elapsed_ms);
                }
                self.dialog_open = true;
            }
            Some(false) => {
                self.dialog_ms = 0;
                self.dialog_open = false;
            }
            None => self.dialog_open = false,
        }
    }
}

/// ★(0.14.42 · S21-SETTLE) 좌석 제출 정착 판정의 단조 시계(ms) — 프로세스 기준점 경과 + 1(0 은 '없음' 표지).
pub(crate) fn settle_mono_ms() -> u64 {
    static BASE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    BASE.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// ★(0.14.42 · S21-SETTLE) 한 좌석의 제출 정착 관측(원자 판독 1회분) — [`InjectTrack::submit_settle_obs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SubmitSettleObs {
    /// writer 에 넘긴 제출 CR 이 아직 안 쓰였거나(신선도 상한 안) Inject arm 이 붙여넣기~CR 을 쓰는 중(상한 안)이다.
    pub inflight: bool,
    /// writer 대기 제출 CR 수(신선도 상한 밖이면 0 으로 본다).
    pub pending: u64,
    /// 마지막 제출 CR 을 넘긴 뒤 경과 ms(없으면 None).
    pub handed_age_ms: Option<u64>,
    /// 마지막 제출 CR 을 PTY 에 쓴 뒤 경과 ms(없으면 None).
    pub since_written_ms: Option<u64>,
}

/// ★(0.14.42 · R3SH-1) 좌석 입력줄에 마지막으로 쓴 **기계 본문**의 기록 — H0 기계 잔여 입증의 둘째 근거.
///
/// 【왜】 owner 각인([`Surface::pending_input_owner`])은 입력 **세대**에 묶인다. 기계가 CR 까지 보냈는데 TUI 가 제출하지
/// 않으면(자동완성·슬래시 팝업이 Enter 를 먹음 · 부하 중 CR 유실 · 큐 Inject 의 CR 삼킴) CR 이 계수를 0 으로 되돌리며 세대를
/// 올려 각인이 결측이 된다 — 그 잔여는 "출처 불명 화면 초안"이 되어 H0 가 사람 초안(Draft)으로 봤고, H2 우회·큐
/// `input_pending` 이 heartbeat·wakeup·report_gate 를 무기한 멈췄다(③ · pre-H 는 첫 heartbeat 병합 제출로 스스로 풀렸다).
/// 이 기록은 세대와 무관하게 남아, 화면 입력줄이 **그 본문으로만** 설명되고 그 뒤 사람 손이 닿지 않았음을 입증한다.
///
/// 쓰기 = writer Inject arm(데몬 자신 · `owner` 없음)과 핸들러 CLI 기계 send(잔여 귀속 등급이 있을 때만 — GUI 삽입·사람
/// 자기신고는 기록하지 않는다). 휘발(재기동 = 빈 채 출발 = 종전 판정).
#[derive(Debug, Clone)]
pub struct MachineBody {
    /// 정규화 본문(제어문자 → 공백 · 공백 압축 · 양끝 정리 · 뒤쪽 [`MACHINE_BODY_KEEP_CHARS`] 자).
    pub norm: String,
    /// CLI 기계 send 의 발신자 등급(데몬 Inject 는 결측).
    pub owner: Option<crate::governance::InputOwner>,
    /// 기록 단조 시각 — 이보다 **뒤의** 사람 입력은 잔여 입증을 깬다.
    pub at: Instant,
    /// 2.9: when the first Return after this text was written, and the write count with it ([`InjectTrack::return_was_last`]).
    pub returned: Option<(Instant, u64)>,
}

/// 기계 본문 기록이 보존하는 뒤쪽 글자 수 — 화면 커서행은 본문의 꼬리만 보인다(긴 본문은 연속행이라 관측 불능).
pub const MACHINE_BODY_KEEP_CHARS: usize = 4096;

/// 화면·본문 대조용 정규화 — 괄호붙여넣기 표식 제거 · 제어문자 → 공백 · 공백 압축 · 양끝 정리.
pub fn normalize_input_text(s: &str) -> String {
    let s = s.replace("\x1b[200~", " ").replace("\x1b[201~", " ");
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        let c = if ch.is_control() { ' ' } else { ch };
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    let t = out.trim_end();
    let n = t.chars().count();
    if n > MACHINE_BODY_KEEP_CHARS {
        t.chars().skip(n - MACHINE_BODY_KEEP_CHARS).collect()
    } else {
        t.to_string()
    }
}

impl InjectTrack {
    /// writer 전용 — Inject arm 의 첫 바이트 앞.
    pub(crate) fn begin(&self) {
        *self.began_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        self.inject_began_ms.store(settle_mono_ms(), Ordering::Release);
        self.active.store(true, Ordering::Release);
    }

    /// ★(0.14.42 · S21-SETTLE) 핸들러 전용 — 기계 제출 CR(`SubmitAfterGap`)을 writer 에 넘기기 **직전**.
    /// input_gate 안에서 부른다(원자 연산뿐 — 락 계약 무변경). 인계에 실패하면 [`Self::submit_hand_failed`].
    pub(crate) fn submit_handed(&self) {
        self.submit_handed_ms.store(settle_mono_ms(), Ordering::Release);
        self.submit_pending.fetch_add(1, Ordering::AcqRel);
    }

    /// 핸들러 전용 — 넘기려던 제출 CR 이 채널 포화·writer 종료로 인계되지 않았다(계수 되돌림 · 0 아래로 안 내려감).
    pub(crate) fn submit_hand_failed(&self) {
        let _ = self
            .submit_pending
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| Some(n.saturating_sub(1)));
    }

    /// writer 전용 — 제출 CR arm 을 소비했다. `written` = PTY 쓰기 성공(그때만 '쓴 시각'을 찍는다 — 실패한 write 를
    /// 기준 삼으면 화면에 없는 CR 때문에 다음 본문이 늦춰진다 · B2′ 기준점 규율과 같다).
    pub(crate) fn submit_consumed(&self, written: bool) {
        if written {
            self.submit_written_ms.store(settle_mono_ms(), Ordering::Release);
            self.body_returned(1);
        } else if let Some(w) = self.resubmitted.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // Row 78: refused with zero bytes (a payment form, a closed slot, a window), a Return that was withheld is withheld
            //   still - unless its own probe has just made the newer record.
            self.withheld.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(w);
        }
        self.submit_hand_failed();
    }

    /// writer 전용 — Inject arm 이 끝 CR 까지 썼다(큐 배달·clear_first 등 원자 주입도 기계 제출이다).
    pub(crate) fn submit_written(&self) {
        self.submit_written_ms.store(settle_mono_ms(), Ordering::Release);
    }

    /// ★(0.14.42 · S21-SETTLE) 제출 정착 관측 — 원자 판독뿐(input_gate 안에서 불러도 새 락 0).
    /// `inflight_max_ms` = '진행 중' 신선도 상한(writer 가 PTY 닫힘으로 끝나 계수가 남거나 막힌 Inject 가 `active` 를
    /// 내리지 못해도 상한 뒤에는 진행 중으로 보지 않는다 — 실패 방향은 종전 판정).
    pub(crate) fn submit_settle_obs(&self, now_ms: u64, inflight_max_ms: u64) -> SubmitSettleObs {
        let age = |x: u64| (x != 0).then(|| now_ms.saturating_sub(x));
        let handed_age_ms = age(self.submit_handed_ms.load(Ordering::Acquire));
        let pending = match handed_age_ms {
            Some(a) if a <= inflight_max_ms => self.submit_pending.load(Ordering::Acquire),
            _ => 0,
        };
        let inject_live = self.active.load(Ordering::Acquire)
            && age(self.inject_began_ms.load(Ordering::Acquire)).is_some_and(|a| a <= inflight_max_ms);
        SubmitSettleObs {
            inflight: pending > 0 || inject_live,
            pending,
            handed_age_ms,
            since_written_ms: age(self.submit_written_ms.load(Ordering::Acquire)),
        }
    }

    /// ★(R1-F4) Inject arm 이 `over` 보다 오래 쓰는 중인가 — writer 가 막혔다(정상 arm 은 붙여넣기 + cr_delay ≤ 1s 안팎).
    pub(crate) fn stuck_over(&self, over: std::time::Duration) -> bool {
        self.active.load(Ordering::Acquire)
            && self
                .began_at
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some_and(|t| t.elapsed() > over)
    }

    /// 검체 전용 — Inject arm 시작 시각을 과거로 옮긴다(막힌 writer 재현). 소비 검체(h3_stuck_…)가 cfg(unix) 라 같은 게이트.
    #[cfg(all(test, unix))]
    pub(crate) fn backdate_begin(&self, by: std::time::Duration) {
        *self.began_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() - by);
    }

    /// writer 전용 — Inject arm 의 마지막 바이트(CR) 뒤. `done_at` 을 먼저 찍고 `active` 를 내린다
    /// (`active == false` 를 본 판정자는 새 `done_at` 을 본다).
    pub(crate) fn end(&self) {
        *self.done_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        self.active.store(false, Ordering::Release);
    }

    /// ★(R3SH-1) 기계 본문 기록 — writer Inject arm(첫 바이트 앞)과 핸들러 CLI 기계 send 가 부른다.
    pub(crate) fn note_body(&self, text: &str, owner: Option<crate::governance::InputOwner>) {
        let norm = normalize_input_text(text);
        *self.last_body.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(MachineBody { norm, owner, at: Instant::now(), returned: None });
    }

    /// 2.9, writer only: a Return was written. Only the first one after a text is its own; a later one answered something else.
    /// `uncounted` = 1 where the writer counts this same write ([`Self::note_wrote`]) after the call.
    pub(crate) fn body_returned(&self, uncounted: u64) {
        let epoch = self.resume_write_epoch() + uncounted;
        if let Some(b) = self.last_body.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            b.returned.get_or_insert((Instant::now(), epoch));
        }
    }

    /// 2.9: the box was seen without this text (noted `at`): it was taken, so its Return is never sent again.
    pub(crate) fn body_taken(&self, at: Instant) {
        if let Some(b) = self.last_body.lock().unwrap_or_else(|e| e.into_inner()).as_mut().filter(|b| b.at == at) {
            b.returned = Some((at, u64::MAX));
        }
    }

    /// 2.9: nothing was written to the seat after this text's own Return - no key, no text, no second Return.
    pub(crate) fn return_was_last(&self, body: &MachineBody) -> bool {
        body.returned.is_some_and(|(_, epoch)| epoch == self.resume_write_epoch())
    }

    /// Writer only: conservative ordinary write attempt, including possibly partial failures.
    pub(crate) fn note_wrote(&self) {
        self.wrote.fetch_add(1, Ordering::AcqRel);
        self.resume_write_epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Total counted transport attempts, including successful protocol replies; D9 uses this.
    pub(crate) fn wrote(&self) -> u64 {
        self.wrote.load(Ordering::Acquire)
    }

    /// Resume's own monotonic write instrument, never total-minus-reply-count.
    pub(crate) fn resume_write_epoch(&self) -> u64 {
        self.resume_write_epoch.load(Ordering::Acquire)
    }

    fn note_terminal_reply(&self, succeeded: bool) {
        self.wrote.fetch_add(1, Ordering::AcqRel);
        if !succeeded {
            self.resume_write_epoch.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// ★(R3SH-1) 마지막 기계 본문 기록(없으면 None).
    pub(crate) fn last_body(&self) -> Option<MachineBody> {
        self.last_body.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// ★(F1 · 재개) 보류 탐침 전용 — 보류 기록(덮어쓰기: 가장 최근 보류가 입력줄의 현재 사실이다).
    pub(crate) fn note_withheld(&self, w: WithheldSubmit) {
        // 2.9: a text whose Return was held back has its one more Return in this record; it is never taken for a swallowed one.
        if let Some(b) = self.last_body.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            b.returned.get_or_insert((w.at, u64::MAX));
        }
        *self.withheld.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
    }

    /// 2.9: the record of a swallowed Return. One that stands already is the newer fact and stays.
    pub(crate) fn note_swallowed(&self, w: WithheldSubmit) {
        self.withheld.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(w);
    }

    /// Row 78: `Some` = the resubmission, inside `input_gate`, just before its hand-off. `None` = that hand-off failed, or the
    /// writer is about to write the Return: from there on nothing gives it back, a failed write may have reached the pane.
    pub(crate) fn note_resubmitted(&self, w: Option<WithheldSubmit>) {
        *self.resubmitted.lock().unwrap_or_else(|e| e.into_inner()) = w;
    }

    /// ★(F1 · 재개) 보류 기록(없으면 None).
    pub(crate) fn withheld(&self) -> Option<WithheldSubmit> {
        *self.withheld.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ★(F1 · 재개) 그 기록(`at`)이 아직 남아 있을 때만 지운다 — 그 사이 새 보류가 섰으면 건드리지 않는다. 지웠으면 true.
    pub(crate) fn clear_withheld_if(&self, at: Instant) -> bool {
        self.take_withheld_if(at).is_some()
    }

    /// ★(R3C-1) [`Self::clear_withheld_if`] 와 같되 지운 기록(시계 포함)을 돌려준다(버림 이벤트의 표기용).
    pub(crate) fn take_withheld_if(&self, at: Instant) -> Option<WithheldSubmit> {
        let mut g = self.withheld.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some_and(|w| w.at == at) {
            g.take()
        } else {
            None
        }
    }

    /// ★(R3C-1) 그 기록(`at`)이 아직 남아 있을 때만 고친다(재제출 틱의 시계 갱신) — 고친 뒤 값. 새 보류가 섰거나 지워졌으면 None.
    pub(crate) fn update_withheld_if(&self, at: Instant, f: impl FnOnce(&mut WithheldSubmit)) -> Option<WithheldSubmit> {
        let mut g = self.withheld.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_mut() {
            Some(w) if w.at == at => {
                f(w);
                Some(*w)
            }
            _ => None,
        }
    }

    /// 지금 Inject arm 이 쓰는 중이거나, 마지막 arm 이 끝난 지 `within` 이 안 됐는가.
    pub(crate) fn busy_within(&self, within: std::time::Duration) -> bool {
        self.active.load(Ordering::Acquire)
            || self
                .done_at
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some_and(|t| t.elapsed() < within)
    }

    /// Recheck the actual completion gap and hand off without letting `end` replace that completion in between.
    /// The closure must ONLY perform nonblocking writer admission: no IO, parser, journal or settlement waits.
    /// Lock order is done_at -> WriterGate admission; writer releases done_at before settlement/operation release.
    /// This does not reserve the writer or reject human/DSR admissions. A later writer start is still covered by D9.
    pub(crate) fn handoff_after_gap<R>(&self, within: std::time::Duration, handoff: impl FnOnce() -> R) -> Option<R> {
        let done = self.done_at.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        #[cfg(test)]
        let now = self.gap_test_now.lock().unwrap().unwrap_or(now);
        if self.active.load(Ordering::Acquire) || done.is_some_and(|t| now.saturating_duration_since(t) < within) {
            return None;
        }
        let result = handoff();
        drop(done);
        Some(result)
    }

    /// Test control: pin the consumer clock to the actual completed writer timestamp, never manufacture a completion.
    #[cfg(test)]
    pub(crate) fn test_freeze_gap_at_done(&self) {
        assert_ne!(self.submit_written_ms.load(Ordering::Acquire), 0, "H3 premise: predecessor actually wrote its CR");
        let done = self.done_at.lock().unwrap().expect("real writer completion required");
        *self.gap_test_now.lock().unwrap() = Some(done);
    }

    #[cfg(test)]
    pub(crate) fn test_release_gap_clock(&self) {
        *self.gap_test_now.lock().unwrap() = None;
    }

    /// ★(0.14.42 · H3 간격 경쟁 — 발행 준비 발견) 생산자 전용 — Inject 를 writer 에 넘기기(`try_send`) **직전**에 부른다.
    ///
    /// 【왜】 [`Self::busy_within`] 은 writer 가 arm 을 **시작한**(`begin`) 뒤부터만 참이다. 생산자가 넘긴 뒤 writer 가 집기 전
    /// (선행 쓰기 적체 · 스레드 깨움 지연)에 다음 판정이 돌면 거짓이라, 채널 뒤 행이 앞 행 CR 에 간격 0 으로 붙고 그 판정은 앞
    /// 행을 쓰기도 전의 화면을 본 것이 된다(S41 HG1 계급 · 검체 `h3_flush_rejudges_…` 간헐 적색). 넘긴 시각을 남겨 그 창을 메운다.
    /// 【왜 넘기기 전인가】 넘긴 뒤에 찍으면 부하 중 writer 가 그 arm 을 먼저 끝낼 수 있다 — 끝난 arm 뒤의 표식은 영영 풀리지
    /// 않는 '대기'가 된다. 인계에 실패하면 [`Self::undo_handoff`] 로 되돌린다.
    pub(crate) fn note_handoff(&self) -> HandoffMark {
        self.note_handoff_at(Instant::now())
    }

    /// [`Self::note_handoff`] 의 본체 — 넘긴 시각을 인자로 받는다. 운영 경로는 언제나 `Instant::now()` 이고, 검체는 **같은 시각을 두 번** 넣어 윈도우의 100ns 눈금
    /// 겹침을 결정론으로 재현한다(운영 경로가 지나는 바로 이 함수를 잰다 — 검체용 사본이 아니다). 순번은 표식 락 안에서 매긴다(같은 락 = 표식이 덮인 순서 그대로).
    fn note_handoff_at(&self, at: Instant) -> HandoffMark {
        let mut g = self.handed_at.lock().unwrap_or_else(|e| e.into_inner());
        g.issued += 1;
        let mine = HandoffStamp { at, seq: g.issued };
        let prev = g.cur.replace(mine);
        HandoffMark { prev, mine }
    }

    /// 생산자 전용 — [`Self::note_handoff`] 뒤 인계(`try_send`)가 실패했다(채널 포화·writer 종료). 그 사이 다른 인계가 표식을
    /// 덮었으면 건드리지 않는다.
    /// ★(R2F-DM 2차 · B2) '내 표식이 아직 서 있는가' 는 **순번**으로 가린다 — 시각 값이 같은 다른 인계의 표식(윈도우 `Instant` 100ns 눈금)을 지우지 않는다.
    pub(crate) fn undo_handoff(&self, m: HandoffMark) {
        let mut g = self.handed_at.lock().unwrap_or_else(|e| e.into_inner());
        if g.cur.is_some_and(|c| c.seq == m.mine.seq) {
            g.cur = m.prev;
        }
    }

    /// 마지막 인계 뒤 **어떤 Inject arm 도 끝나지 않았으면** 그 인계의 경과 — 넘긴 Inject 가 대기열에 있거나 쓰는 중이다.
    /// 끝난 arm 이 인계보다 뒤면(`done_at ≥ handed_at`) None: 간격은 종전 [`Self::busy_within`] 이 `done_at` 으로 잰다.
    /// 판독 순서 = 인계 → 끝남(writer `end` 는 `done_at` 을 찍고 `active` 를 내린다) — 이 판정이 None 이면 호출부의
    /// `busy_within` 이 이어받는다(빈틈 0). 원자 스냅숏은 아니다(leaf 락 둘).
    ///
    /// 실패 방향 = 보류(지연): 표식이 풀리지 않는 경우는 writer 가 끝내 그 arm 을 쓰지 못한 때뿐이다(막힘 · 종료). 호출부는
    /// 경과가 막힘 문턱을 넘으면 막힌 writer 로 본다(채널 `CHANNEL_WRITER_STUCK_SECS` → `WriterBusy` · 15s sweep).
    pub(crate) fn handoff_pending(&self) -> Option<std::time::Duration> {
        let handed = self.handed_at.lock().unwrap_or_else(|e| e.into_inner()).cur?.at;
        let done = *self.done_at.lock().unwrap_or_else(|e| e.into_inner());
        done.map_or(true, |d| d < handed).then(|| handed.elapsed())
    }

    /// 검체 전용 — 인계 시각을 과거로 옮긴다(writer 가 오래 집지 못한 인계 재현). 소비 검체(h3_handoff_stuck_…)가 cfg(unix) 라 같은 게이트.
    #[cfg(all(test, unix))]
    pub(crate) fn backdate_handoff(&self, by: std::time::Duration) {
        if let Some(t) = self.handed_at.lock().unwrap_or_else(|e| e.into_inner()).cur.as_mut() {
            t.at -= by;
        }
    }
}

/// ★(R2F-DM 2차 · 성찰 2회차 B2) 인계 표식 한 건 — 넘긴 단조 시각(`at` · 경과·선후 판정 전용)과 **순번**(`seq` · '같은 표식인가' 판정 전용).
///
/// 【왜 순번인가】 종전에는 표식의 동일성을 `Instant` 값으로 가렸다([`InjectTrack::undo_handoff`] 의 "그 사이 다른 인계가 표식을 덮었으면 건드리지 않는다").
/// 윈도우 `Instant` 는 100ns 눈금이라 연달아 찍은 두 표식이 **같은 값**을 받을 수 있고(윈도우 러너 실측 — 검체 `inject_track_handoff_pending_until_an_arm_ends` 의 ④),
/// 그때 앞 인계의 되돌림이 뒤 인계의 표식을 지운다. 시각은 '언제' 이지 '무엇' 이 아니다 — 동일성은 표식 락 안에서 매기는 단조 증가 순번으로 가린다.
/// 시간 판정([`InjectTrack::handoff_pending`] 의 경과 · `done_at` 과의 선후)은 종전대로 `at` 만 읽는다(동작 불변).
#[derive(Debug, Clone, Copy)]
struct HandoffStamp {
    at: Instant,
    seq: u64,
}

/// [`InjectTrack`] 의 `handed_at` 락이 지키는 것 — 지금 서 있는 표식과, 이 좌석에서 지금까지 매긴 순번의 수(단조 증가 — 되돌려도 줄지 않는다 = 한 번 쓴 순번은 다시 쓰지 않는다).
#[derive(Debug, Default)]
struct HandoffSlot {
    cur: Option<HandoffStamp>,
    issued: u64,
}

/// [`InjectTrack::note_handoff`] 의 되돌림 증표(인계 실패 시 [`InjectTrack::undo_handoff`]) — 덮기 전의 표식과 내 표식(각각 시각 + 순번).
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandoffMark {
    prev: Option<HandoffStamp>,
    mine: HandoffStamp,
}

/// Only the state-module CPR generator can construct this protocol response.
/// No public byte constructor: identical bytes sent as Data remain ordinary input.
pub struct TerminalReply(Vec<u8>);

/// PTY 쓰기 요청 — surface별 전용 writer 스레드가 순서대로 소비한다.
pub enum WriteReq {
    /// 그대로 쓰기 (키 입력·텍스트; bytes never confer reply provenance)
    Data(Vec<u8>),
    /// Internally generated CPR, retaining normal writer admission and operation lease.
    TerminalReply(TerminalReply),
    /// 원자적 주입: (clear_first면 Ctrl-U 선정리 → settle) → bracketed paste → cr_delay_ms 대기 → CR.
    /// 전부 한 writer arm에서 처리 = 다른 WriteReq의 끼어듦 차단(동시 주입 병합·부분 전달 차단).
    /// clear_first=권위 전달: 잔존 미제출 텍스트를 지운 깨끗한 라인에 명령을 원자적으로 꽂고 제출한다.
    Inject {
        text: String,
        cr_delay_ms: u64,
        clear_first: bool,
        /// ★(0.14.31 · 리뷰 R1 · codex blocking) **인계 가드** — `None` 이면 종전 동작 그대로다.
        /// 정적(quiet) 기반 판정으로 열린 배달(alt-screen 양성 유휴 · 마커 없는 quiet 폴백)만
        /// 건다: 그 경로는 애초에 "판정이 본 출력 세대가 그대로일 것"을 요구하므로 writer 가
        /// 같은 조건을 **쓰기 직전에** 한 번 더 볼 수 있다. 비-alt 경로는 세대 불변을 요구하지
        /// 않는 계약(스트리밍 중 주입 허용 · 기아 #1 의 수리)이라 가드를 걸지 않는다.
        guard: Option<Arc<InjectGuard>>,
    },
    /// ★B2(0.14.24) delay_ms 만큼 **먼저 기다렸다가** 그대로 쓰기 — 프로그램이 본문을 꽂은
    /// 직후 곧바로 도착한 제출 CR 을 최소 간격 뒤로 밀어내는 전용 변형이다.
    ///
    /// 왜 필요한가: 직접 경로(`cys send`)는 원시 `Data` 로 본문을 쓰고 제출 Return 은 **별도
    /// RPC**(수십 ms 뒤)로 온다. 그런데 Claude Code 2.1.239 입력 훅은 800자 초과 키런을
    /// 붙여넣기로 처리하고(s_r=800), 붙여넣기 처리 중 도착한 Return 은 보류 후 재생하지만
    /// 이미지 경로 분기에서는 **폐기**한다. 저장소 e2e 실측도 같은 결론이다("raw `\r` 동봉은
    /// Claude CLI 가 paste 로 삼켜 미제출" — src-tauri/src/main.rs:489). Anthropic 자체 주입
    /// 코드는 bracketed paste 뒤 `\r` 을 10ms 지연 별도 전송하고, 이 저장소의 큐 경로
    /// (`Inject`)는 이미 cr_delay_ms(400)를 둔다 — 직접 경로에만 간격이 없었다.
    ///
    /// ★정정(0.14.42 · 설계 C D6 · 벤치 S49 = 실제 claude 2.1.281 TUI · 각 조건 10회): 위 2.1.239 의 s_r=800
    /// 서술은 현행과 맞지 않는다. 한 번 쓰기에 CR 을 동봉한 울타리 없는 키런은 48자 10/10 제출 · 64·799·801·
    /// 4000자 0/10 제출(삼킴)이라 **동봉 문턱은 49~63자**다. 분리 CR 은 τ=0 에서도 10/10(키런·울타리 둘 다),
    /// 울타리 + CR 은 동봉·τ 0/10/50/150/400ms 전부 10/10, 801·4000자 울타리도 10/10 이다. 조각 사이 인위 간격
    /// 300/400ms 조건의 울타리 없는 1200자는 조건마다 9/10 온전(2/20 앞 1022자 소실) · 울타리 20/20 온전이다.
    /// 실경로 S20 ko1200 은 울타리 없이 200/200 온전했다. 이 변형(DataAfter)의 계약은 무변경이다.
    ///
    /// 왜 writer 에서 자는가: writer 는 **단일 소비자**라 여기서 sleep 하면 뒤따르는 WriteReq
    /// 는 그동안 채널에 머문다 = 순서가 구조적으로 보존된다(Inject 의 cr_delay_ms 와 같은
    /// 규약). 호출자(핸들러) 쪽에서 자면 tokio 워커를 막고 순서 보장도 사라진다.
    ///
    /// ★B2′ 이후 이 변형은 **일반 지연 쓰기 원시연산**으로만 남는다(제출 CR 전용 경로는
    /// `SubmitAfterGap` 으로 옮겼다). 프로덕션 생산자는 없고 writer 테스트가 적체를
    /// 시뮬레이션할 때 쓴다 — 의도적으로 `last_program_write` 를 **찍지 않는다**(적체를
    /// 만드는 채움 바이트가 측정 기준점을 오염시키면 테스트가 거짓 통과한다).
    #[allow(dead_code)] // 테스트 전용 생산자 — 위 문단 참조(변형 자체는 계약의 일부다)
    DataAfter { bytes: Vec<u8>, delay_ms: u64 },
    /// ★B2′(codex 감사 R1) **프로그램이 꽂는 본문** 쓰기 — write+flush 뒤 writer 로컬
    /// `last_program_write` 를 찍는다. `Data` 와 바이트·flush 동작은 완전히 같고, 다른 점은
    /// '이 write 가 최소 간격의 기준점이 된다'는 것 하나뿐이다.
    ///
    /// 왜 `Data` 와 갈랐나: 사람이 친 키(GUI human 경로)까지 기준점을 갱신하면 사람 타이핑
    /// 뒤의 Enter 가 최소 간격에 걸려 대화가 굼떠진다. 기준점은 **프로그램 주입**에만 찍는다
    /// (handlers send_text 가 `human_verified` 로 가른다 — `last_injected` 갱신 조건과 동일).
    Program(Vec<u8>),
    /// ★B2′(codex 감사 R1) 제출 CR 쓰기 — **writer 가 실제로 본문을 쓴 시각**(`last_program_write`)
    /// 으로부터 `min_gap_ms` 가 지나도록 잔여만큼 자고 나서 쓴다.
    ///
    /// 왜 핸들러가 아니라 여기서 재나(이 변형의 존재 이유 전체): 종전 B2 는 핸들러가
    /// `surface.last_injected`(= **enqueue 한 시각**)와 Return 처리 시각의 차로 잔여를 계산해
    /// `DataAfter` 를 만들었다. 그런데 writer 큐에 선행 요청이 밀려 있으면
    /// `본문 enqueue → 150ms 경과 → Return enqueue(무지연 판정) → writer 가 뒤늦게 본문 write
    /// → 곧바로 CR write` 가 성립한다. 단일 writer 가 보존하는 것은 **순서**이지 두 실제 write
    /// 사이의 **시간**이 아니다. 그래서 적체 경로에서 최소 간격 보장이 통째로 붕괴했다.
    /// 기준을 enqueue 시각이 아니라 **writer 실기록 시각**으로 옮겨야 그 경로가 닫힌다.
    /// `last_program_write` 가 None(이 writer 가 아직 프로그램 본문을 쓴 적 없음)이면 즉시 쓴다.
    SubmitAfterGap {
        bytes: Vec<u8>,
        min_gap_ms: u64,
        /// ★(0.14.42 · 수정 2회차 F1) **제출 CR 보류 탐침** — writer 가 최소 간격을 잔 **뒤 · 쓰기 직전** 한 번 부른다.
        /// `true` = 이 CR 을 쓰지 않는다(인계 뒤 질문·선택 창이 전경이 됐다 — 쓰면 그 창의 기본 선택지를 누른다).
        /// `None` = 종전 동작(검체·윈도우·셸 좌석·권위 Return·킬 스위치·보이는 창에 대한 승인 Return). 생성자는
        /// `governance::submit_cr_withhold_probe` 하나다(규칙·귀결은 그 doc). 보류한 CR 은 표식상 '소비 · 미기록'이고
        /// 최소 간격 기준점(`last_program_write`)도 찍지 않는다 — 화면에 없는 바이트를 기준 삼지 않는다(B2′ 규율).
        withhold: Option<SafetyProbe>,
    },
    /// ★(0.14.52 · S-a) Checked agent write: one logical machine request to an agent receiver
    /// ([`crate::agent_write`]). Journal barrier, full admission proof, then every OS call capped at
    /// 4,096 bytes and re-proven; the typed terminal is journaled before the producer's settlement
    /// runs. Refused / cancelled / partial outcomes do not end the writer loop — only a broken
    /// transport does (an exit would drop the writer, and Unix writer Drop types newline + VEOF).
    Agent(Box<crate::agent_write::AgentJob>),
    /// 0.15.3 AUTOINSTALL-B FIX2 F2: the one write of `surface.send_text_to_idle_shell` ([`IdleShellWrite`]). The writer
    /// runs the job's proof immediately before the native write and answers the waiting caller with what it did.
    IdleShell(Box<IdleShellWrite>),
    #[cfg(test)]
    P1ReceiverBarrier(Vec<u8>),
}

/// 0.15.3 AUTOINSTALL-B FIX2 F2 - what the pane writer did with an idle-shell write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleShellOutcome {
    /// Every byte was written and flushed.
    Written,
    /// The proof failed immediately before the write: zero bytes.
    Refused(String),
    /// The native write failed: some bytes may be on the terminal.
    WriteFailed(String),
}

/// What the caller learns ([`IdleShellTicket::settle`]). Only `Written` may be reported as a start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleShellResult {
    Written,
    /// The writer's proof failed: zero bytes.
    Refused(String),
    /// The writer did not reach the job within the first bound; the caller withdrew it first: zero bytes.
    WriterBusy,
    /// The writer ended (the pane closed) before it took the job: zero bytes.
    PaneGone,
    /// The writer took the job but its answer is a failed write, or none came within the second bound.
    Unknown(String),
}

/// Runs on the writer thread immediately before the native write; `Err` = refuse with zero bytes.
pub type IdleShellProof = Box<dyn FnOnce() -> Result<(), String> + Send>;

const IDLE_CLAIM_OPEN: u8 = 0;
const IDLE_CLAIM_WRITER: u8 = 1;
const IDLE_CLAIM_WITHDRAWN: u8 = 2;
/// First bound: how long the caller waits for the writer to take the job (earlier writes go first).
pub const IDLE_SHELL_REACH_MS: u64 = 2_000;
/// Second bound: once the writer took the job, how long the caller waits for its answer (proof + one short write).
pub const IDLE_SHELL_WRITE_MS: u64 = 2_000;

/// 0.15.3 AUTOINSTALL-B FIX2 F2 - one idle-shell write. Exactly one side wins `claim`: the writer (it then proves and
/// writes) or the caller withdrawing after the first bound (the writer then skips it with zero bytes).
pub struct IdleShellWrite {
    bytes: Vec<u8>,
    proof: IdleShellProof,
    claim: Arc<AtomicU8>,
    outcome: std::sync::mpsc::SyncSender<IdleShellOutcome>,
    #[cfg(test)]
    before_proof: Option<IdleShellTestHook>,
}

/// The caller's half of an [`IdleShellWrite`].
pub struct IdleShellTicket {
    claim: Arc<AtomicU8>,
    rx: std::sync::mpsc::Receiver<IdleShellOutcome>,
}

/// A job for the writer and the ticket the caller settles after handing the job over.
pub fn idle_shell_write(bytes: Vec<u8>, proof: IdleShellProof) -> (IdleShellWrite, IdleShellTicket) {
    let claim = Arc::new(AtomicU8::new(IDLE_CLAIM_OPEN));
    // Capacity 1 and one answer per job: the writer's `try_send` never blocks.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let job = IdleShellWrite {
        bytes,
        proof,
        claim: claim.clone(),
        outcome: tx,
        #[cfg(test)]
        before_proof: None,
    };
    (job, IdleShellTicket { claim, rx })
}

impl IdleShellWrite {
    #[cfg(test)]
    pub fn with_test_hook(mut self, hook: Option<IdleShellTestHook>) -> Self {
        self.before_proof = hook;
        self
    }

    /// Writer side. `None` = nothing was written (withdrawn or refused); `Some` = the native write's result.
    fn run<W: Write>(self, writer: &mut W) -> Option<std::io::Result<()>> {
        if self
            .claim
            .compare_exchange(IDLE_CLAIM_OPEN, IDLE_CLAIM_WRITER, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None; // the caller withdrew after the first bound: zero bytes, nobody waits
        }
        #[cfg(test)]
        if let Some(hook) = self.before_proof {
            hook(writer);
        }
        if let Err(why) = (self.proof)() {
            let _ = self.outcome.try_send(IdleShellOutcome::Refused(why));
            return None;
        }
        let r = writer.write_all(&self.bytes).and_then(|_| writer.flush());
        let _ = self.outcome.try_send(match &r {
            Ok(()) => IdleShellOutcome::Written,
            Err(e) => IdleShellOutcome::WriteFailed(e.to_string()),
        });
        Some(r)
    }
}

#[cfg(test)]
thread_local! {
    /// B12f FIX1 test seam: every wait `IdleShellTicket::settle` asks of the outcome channel, in order (ms).
    pub(crate) static IDLE_SETTLE_WAITS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl IdleShellTicket {
    /// The one place `settle` waits for the writer's answer (B12f FIX1: tests record each wait).
    fn wait(&self, ms: u64) -> Result<IdleShellOutcome, std::sync::mpsc::RecvTimeoutError> {
        #[cfg(test)]
        IDLE_SETTLE_WAITS.with(|w| w.borrow_mut().push(ms));
        self.rx.recv_timeout(std::time::Duration::from_millis(ms))
    }

    /// Wait for the writer's answer, never longer than `reach_ms` + `write_ms` in total. A dropped job (the writer
    /// ended: pane closed) answers at once, so a dead pane cannot hang the caller.
    pub fn settle(self, reach_ms: u64, write_ms: u64) -> IdleShellResult {
        use std::sync::mpsc::RecvTimeoutError;
        let answer = |o: IdleShellOutcome| match o {
            IdleShellOutcome::Written => IdleShellResult::Written,
            IdleShellOutcome::Refused(why) => IdleShellResult::Refused(why),
            IdleShellOutcome::WriteFailed(e) => IdleShellResult::Unknown(format!("the write failed ({e})")),
        };
        // wallclock: bounded wait for the pane writer's answer; a timeout never counts as written.
        match self.wait(reach_ms) {
            Ok(o) => return answer(o),
            Err(RecvTimeoutError::Disconnected) => {
                return if self.claim.load(Ordering::Acquire) == IDLE_CLAIM_OPEN {
                    IdleShellResult::PaneGone
                } else {
                    IdleShellResult::Unknown("the writer ended while it held the line".into())
                };
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if self
            .claim
            .compare_exchange(IDLE_CLAIM_OPEN, IDLE_CLAIM_WITHDRAWN, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return IdleShellResult::WriterBusy;
        }
        // wallclock: the writer holds the job (proof + one short write); bounded second wait.
        match self.wait(write_ms) {
            Ok(o) => answer(o),
            Err(RecvTimeoutError::Disconnected) => IdleShellResult::Unknown("the writer ended while it held the line".into()),
            Err(RecvTimeoutError::Timeout) => IdleShellResult::Unknown(format!("no answer from the writer within {write_ms} ms")),
        }
    }
}

/// 청크 경계 상태: 미완성 ESC/UTF-8 꼬리·\r 덮어쓰기·진행 중 라인
struct IngestState {
    carry: Vec<u8>,
    pending_cr: bool,
    partial: String,
}

/// (B5 · §2-8) 좌석에 **arm 된 부트 논스**.
///
/// ★arm 경로는 이번 릴리스에서 **explicit 하나뿐**이다(A19-1 · master 판정): `boot.arm_nonce`
/// RPC + lease CAS. 명세가 적은 "Inject 성공 직후 자동 arm" 은 주입 주체가 §2-7 러너인데 그
/// 러너가 아직 없어서다 — **빠뜨린 것이 아니라 B4-R(러너 단위)로 미룬 것**이고, 그 사실을
/// 여기 남기는 이유가 그 구분을 다음 사람이 할 수 있게 하기 위해서다(A19 조건 1).
#[derive(Clone, Debug, PartialEq)]
pub struct BootNonce {
    pub intent: String,
    /// lease 세대 — **판정 축이 아니다**(T1-6: 판정은 intent 일치, 세대는 fencing 전용).
    pub generation: u32,
    pub hash: String,
    pub armed_at: f64,
}

/// (B5 · §2-8 · A19-2) ack **출처** — 허용목록이다. 판정 축이 아니라 표기다.
///
/// 네 상태를 **접지 않는다**: 목록 안 셋 · 목록 밖(기록은 하되 판정 무영향) · 결측.
/// 결측을 유효값과 같게 두면 "출처를 안 밝힌 ack" 와 "hook 이 보낸 ack" 가 화면에서 같아진다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AckSource {
    SetStatus,
    Echo,
    Hook,
    /// 허용목록 밖 — 기록은 남기되 판정에 쓰지 않는다.
    Unlisted(String),
    /// 아예 오지 않았다 — 유효값과 다른 사실이다.
    Missing,
}

impl AckSource {
    pub fn parse(v: Option<&str>) -> Self {
        match v {
            None => AckSource::Missing,
            Some("set-status") => AckSource::SetStatus,
            Some("echo") => AckSource::Echo,
            Some("hook") => AckSource::Hook,
            Some(other) => AckSource::Unlisted(other.to_string()),
        }
    }
    pub fn as_str(&self) -> &str {
        match self {
            AckSource::SetStatus => "set-status",
            AckSource::Echo => "echo",
            AckSource::Hook => "hook",
            AckSource::Unlisted(v) => v.as_str(),
            AckSource::Missing => "(missing)",
        }
    }
    /// 허용목록 안인가 — 표기 신뢰도이지 **판정 축이 아니다**.
    pub fn is_listed(&self) -> bool {
        matches!(self, AckSource::SetStatus | AckSource::Echo | AckSource::Hook)
    }
}

/// (B5 · §2-8) 좌석이 받은 ack 1건.
#[derive(Clone, Debug, PartialEq)]
pub struct BootAck {
    pub at: f64,
    pub source: AckSource,
    /// **arm 된 시점의 intent** — 판정은 이것으로 한다(T1-6).
    pub intent: String,
    /// 제출된 논스의 sha256.
    pub nonce_hash: String,
    pub generation: u32,
}

/// ★(0.14.56 · PKG1-M1 · design sec 3.2-3.3) [`Surface::auth_born`]: entry id -> `ctx_guard_now` at insertion (the daemon's monotonic
/// clock; an entry restored from the WAL has no row and is aged by its wall-clock `enqueued_at`), and the one entry whose lapse
/// event was already published (`queue.authoritative_hold_lapsed` fires once per entry). Pruned to the ids still queued.
#[derive(Debug, Default)]
pub struct AuthBook {
    pub born: std::collections::HashMap<String, f64>,
    pub lapsed_reported: Option<String>,
}

/// ★(0.14.42 · clear 가드 v3) 사이클 단일 비행 점유 — `surface.cycle_claim` 이 기록한다(`Surface::cycle_claim`).
#[derive(Debug, Clone)]
pub struct CycleClaim {
    /// 점유한 집행자(`cys cycle-agent`)의 peer pid — None = 미상(생존 판정 불가 → 상한만).
    pub pid: Option<u32>,
    /// 점유 시각(epoch 초) — **표시 전용**(좌석 행 `ctx_guard.claim.since` · busy 응답). 판정에 쓰지 않는다.
    pub since: f64,
    /// ★(게이트 수정 1회차 R1R3-1·R4W-1) 점유 시각 — 데몬 **단조** 초(`usage::ctx_guard_now` · 가드와 같은 시계). 상한 판정은 이것으로만.
    pub mono: f64,
    /// 집행 중인 통보(`context.threshold` 의 `fire_id`) — 없으면 수동 사이클.
    pub fire_id: Option<String>,
}

/// 사이클 점유 상한(초) — cycle-agent 한 사이클(단일 전체 시한 570초 · 약 9.5분)보다 넉넉하게. 넘긴 점유는 버린다(점유가 굳어 사이클이 영구히
/// 막히는 ② 방향 차단 · 산 집행자의 긴 사이클이면 중복 집행 1회로만 틀린다). **단조 초**다 — 집행자의 시한(`Instant`)과 가드 시계가
/// 절전 중 멈추므로 상한도 같은 시계로 재야 한다(종전 벽시계는 20분 넘는 절전 뒤 수집기 틱이 산 집행자의 점유를 버려 재배달 →
/// 같은 좌석 이중 사이클 · 게이트 수정 1회차 R1R3-1·R4W-1).
pub const CYCLE_CLAIM_MAX_SECS: f64 = 1200.0;

impl CycleClaim {
    /// 죽은 점유 — 점유자 pid 가 죽었거나 상한([`CYCLE_CLAIM_MAX_SECS`])을 넘겼다. `mono_now` = 데몬 **단조** 초(`usage::ctx_guard_now`)
    /// — 벽시계는 입력이 아니다(절전 뒤에도 산 집행자의 점유를 나이로 버리지 않는다). 게으르게 버린다.
    pub fn expired(&self, mono_now: f64) -> bool {
        self.pid.is_some_and(|p| !pid_alive(p)) || mono_now - self.mono > CYCLE_CLAIM_MAX_SECS
    }
}

/// D3-BOUND: one independent retry slot for each producer; its mutex is a leaf (no I/O).
#[derive(Debug)]
pub(crate) struct ClaimStreak {
    pub item: String,
    pub held_since: Option<Instant>,
    pub held_epoch: Option<f64>,
    pub refusals: u32,
    pub first_refusal_at: Option<Instant>,
    pub first_refusal_epoch: Option<f64>,
    pub last_foreign: Vec<&'static str>,
    pub foreign_counts: [u32; 3],
    pub escalated: bool,
    pub updated_at: Instant,
}

impl ClaimStreak {
    pub(crate) fn new(item: &str, now: Instant) -> Self {
        Self { item: item.to_owned(), held_since: None, held_epoch: None, refusals: 0,
            first_refusal_at: None, first_refusal_epoch: None, last_foreign: Vec::new(),
            foreign_counts: [0; 3], escalated: false, updated_at: now }
    }
}

/// The seat that created a surface ([`Surface::created_by`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedBy {
    pub surface: u64,
    pub role: Option<String>,
}

#[cfg(all(test, windows))]
#[path = "channel_eof_trace.rs"]
pub(crate) mod channel_eof_trace;

pub(crate) struct GovernedPty<'a> {
    pub prepare: Box<dyn FnOnce(&Arc<Surface>) -> Result<(), String> + 'a>,
    pub id: u64,
    pub command: CommandBuilder,
    pub slot: crate::claude_slot::delivery::SurfaceSlot,
}

pub struct Surface {
    create_notice: OnceLock<Arc<str>>,
    /// Installed by the governed launch before exposing its role to queue routing.
    pub(crate) claude_slot: OnceLock<crate::claude_slot::delivery::SurfaceSlot>,
    pub id: u64,
    /// WP16: server-resolved creator, set once on successful surface.create.
    /// Lifetime-bound to this incarnation; internal/restored surfaces remain unset.
    /// Independent of the expiring transfer proof in Daemon::create_owner.
    pub creator_surface: std::sync::OnceLock<u64>,
    /// ADD-SMALL3 K3: the same creator with the role it had at creation — `org.status` `created_by`.
    /// Set once beside `creator_surface`; unset when no seat created it and after a daemon restart.
    pub created_by: std::sync::OnceLock<CreatedBy>,
    /// (B5 · §2-8) 이 좌석에 arm 된 부트 논스 — arm 은 `boot.arm_nonce` RPC 로만 일어난다.
    pub boot_nonce: Mutex<Option<BootNonce>>,
    /// (B5 · §2-8) 이 좌석이 받은 ack — **arm 이전에 온 것은 기록하지 않는다**(사전 ACK 봉인).
    pub boot_ack: Mutex<Option<BootAck>>,
    pub title: Mutex<String>,
    pub role: Mutex<Option<String>>,
    pub cmd: String,
    pub cwd: String,
    pub pid: u32,
    // A-ID S2: write once before publication; never persisted or backfilled.
    root_registration: crate::root_registration::RootRegistration,
    pub created_at: f64,
    /// ★(0.14.31 · 독립 재유도 · codex major #10) 좌석 생성의 **단조 시각** — 경과는 이 값으로만
    /// 잰다(`created_at` 은 보고·영속 전용). `Daemon.started_instant` 가 이미 세운 규약과 같다.
    ///
    /// 왜 필요한가: 신생 좌석 유예(`reclaim::NEW_SEAT_GRACE_SECS`)는 `now_epoch() - created_at`
    /// 이라 **벽시계가 앞으로 뛰면 즉시 사라진다**. 실무 트리거는 NTP 스텝보다 **랩톱 절전/복귀**
    /// 다: macOS 의 `Instant`(mach_absolute_time)는 절전 중 멈추지만 벽시계는 그만큼 뛴다 →
    /// 방금 기동한 좌석이 "305초 된 빈 좌석"으로 보여 역할을 빼앗긴다(치명위험 ③).
    /// 반대로 시계가 **뒤로** 밀리면 벽시계 나이가 음수가 되는데, 그 방향은 유예가 길어지는
    /// 쪽(보류)이라 안전하다. 판정은 두 나이의 **작은 쪽**을 쓴다(§reclaim::is_candidate).
    pub created_instant: std::time::Instant,
    /// RC-3 잔여(T2.1): 이 surface가 create_surface_with_env로 **env 주입**되어 생성됐는가.
    /// Windows node-recover가 기존 pane 재사용 전, pane env에 CLAUDE_CONFIG_DIR 등이 실려있는지
    /// (=순수 cmd 재기동이 안전한지) 판정하는 근거. env 미주입 pane(수동·구세션) 재사용 시 fail-closed.
    pub env_injected: bool,
    /// A4578 M1-l: the CLAUDE_CONFIG_DIR the pane env carries (the last one injected), None = none injected.
    /// Windows in-seat reconnect accepts the pane only when this is the recorded folder (cys windows_reconnect_accepts).
    pub injected_config_dir: Option<String>,
    /// A4578 S1 1d (ruling 5 B2): set when the seat started fresh because its old conversation was not found
    /// (`surface.set_meta` resume_note); shown in `cys status`, never reported as resumed.
    pub resume_note: Mutex<Option<String>>,
    /// A4578 S1 1d: queued messages wait until the fresh seat's first answer (its first status report): the epoch
    /// second the wait began, 0 = not waiting (bounded by governance FIRST_ANSWER_WAIT_MAX_SECS).
    pub await_first_answer: AtomicU64,
    /// ★(P1) 좌석 토큰 — 데몬이 스폰 시 발급해 pane PTY env(`CYS_SEAT_TOKEN`)로**만** 배달하는
    /// 세대 각인 비밀(`"{started_at:x}-{pid:x}.{128bit hex}"` — §mint_seat_token·§seat_token_generation).
    /// claim_role·hook.decide
    /// 좌석 인가·해석의 1차 축이며, 조상 체인은 보조 인가가 아니라 **모순 거부권**이다.
    /// · **관측·영속 채널 등재 금지**: persist_topology(topology.json)·surface.list 응답·이벤트
    ///   payload·로그 어디에도 싣지 않는다 — 회귀 핀 `seat_token_never_persisted_or_listed`.
    ///   Surface 는 Debug 파생이 없어(트레이트 객체 필드) 파생 출력 노출도 구조적으로 없다
    ///   (파생 추가 금지). 영속 금지의 근거: pane 은 데몬을 넘겨 살지 못하고(PTY 종료·
    ///   KILL_ON_JOB_CLOSE) restore 는 재생성(새 토큰)이라 회복 가치가 0이며, 영속하면
    ///   same-UID 절취 표면만 커진다. stale(전세대) 토큰은 세대 접두 불일치로 결정론 기각(부재 취급).
    /// · None = 무토큰(mint 실패 강등·`CYS_BOOT_GATES=0` 롤백) — claim 은 토큰 param 부재와
    ///   동일한 종전 체인 경로라 종전과 동일 동작(fail-open 강등).
    /// · 정직 고지: 이 토큰은 operator_token 과 동일하게 same-UID **거버넌스 구분**이지 보안
    ///   경계가 아니다(동일 UID 는 ps -E·/proc/environ 으로 타 pane env 를 읽을 수 있다) —
    ///   귀속 신뢰성 격상이 목적이다. 신뢰 등급·회전 없는 수명의 서술 정본은
    ///   `docs/THREAT-MODEL-mission-gate.md` §4-11 이다(여기는 포인터만).
    pub seat_token: Option<String>,
    pub exited: AtomicBool,
    /// 자력종료(셸 EOF) 시각 — watchdog reap의 grace 측정 기준 (exited와 함께 stamp)
    pub exited_at: Mutex<Option<Instant>>,
    /// Serializes close preparation through removal for this incarnation only.
    /// Acquire before daemon/queue locks; EOF queue cleanup does not take this gate.
    pub close_operation: Mutex<()>,
    /// PTY 쓰기는 전용 writer 스레드만 수행 — async 경로는 유한 채널 try_send.
    /// 정체된 pane의 블로킹 write가 tokio 워커·watchdog을 멈추는 경로를 원천 차단한다.
    pub write_tx: crate::writer_gate::WriterSender,
    pub master: Mutex<Box<dyn MasterPty + Send>>,
    #[cfg(windows)]
    conpty: Option<crate::conpty_exit::native::Control>,
    pub child: Mutex<Box<dyn Child + Send + Sync>>,
    pub parser: Mutex<vt100::Parser>,
    pub scrollback: Mutex<VecDeque<String>>,
    ingest: Mutex<IngestState>,
    pub out_tx: broadcast::Sender<Vec<u8>>,
    pub last_output: Mutex<Instant>,
    /// ★(0.14.31 · WP-1 H-1 · 리뷰 R1) **출력 세대** — reader 가 청크 하나를 발행하는 동안 홀수, 발행이 끝나면
    /// 짝수(seqlock 부호). `surface.read_text` 의 `quiet_secs` 는 화면/스크롤백 스냅샷 앞뒤로 이 값을 읽어
    /// 세대가 홀수였거나 달라졌으면 관측을 **버린다**(`quiet_secs = 0.0` — 출력이 흐르는 중). 스탬프
    /// (`last_output`)·파서 반영·스크롤백 ingest 가 모두 홀수 창 안에서 일어나므로 "화면 X ∧ q초 정적" 이
    /// 한 관측이 된다 — 종전에는 스탬프를 파서 반영 **뒤**에 찍고 핸들러가 스탬프를 먼저 읽어, 그 사이에
    /// 도착한 청크가 '새 화면 + 오래된 quiet' 로 Boot Valve 를 열 수 있었다(codex BLOCK). 쓰기 주체는
    /// surface 당 reader 스레드 하나다(홀/짝 불변의 전제).
    /// ★(0.14.31 · 리뷰 R1 · codex blocking) `Arc` 인 이유: **writer 스레드**가 `WriteReq::Inject`
    /// 의 인계 가드([`InjectGuard`])에서 같은 카운터를 읽어야 한다(판정이 본 프레임이 아직 그
    /// 프레임인지 — 판정과 실제 PTY 쓰기 사이의 창). Surface 를 통째로 넘기면 writer 요청이
    /// Surface 를 살려 두는 참조 순환이 생기므로 카운터만 공유한다.
    pub output_gen: Arc<AtomicU64>,
    pub idle_notified: AtomicBool,
    /// recall 영속용 직전 라인 (연속 중복 스킵 — TUI 리드로우 노이즈 억제)
    last_recall_line: Mutex<String>,
    /// 인플라이트 큐: --queued 전송분 — 대상이 조용해질 때(followup) 순서대로 배달.
    /// ★G1(W2-A): 원소 = QueueEntry(id·seq·enqueued_at 관통) — String에서 승격.
    pub pending_queue: Mutex<std::collections::VecDeque<QueueEntry>>,
    pub(crate) codex_channel: Mutex<crate::codex_channel::Seat>,
    /// T1-1 자기보고 상태 (`status.set` RPC)
    pub agent_status: Mutex<Option<AgentStatus>>,
    /// ★(0.14.42 · R2NC-F3 · R3SH-4) quiescing 을 세운 호출자 `(peer pid, 그때의 updated_at, 그때의 데몬 단조 초)` — cycle-agent 가
    /// /clear~RESUME 창에서 죽으면(SIGTERM·Bash 도구 시한·SIGKILL) 해제 호출이 영영 오지 않는다. 데몬이 이 pid 의 사망을 보면 즉시 푼다
    /// (`governance::effective_quiescing_since`). 휘발 · pid 미상(peer pid 결측)이면 None = 종전 상한(600s)만.
    /// ★(게이트 수정 1회차 · R1R3-1 과 같은 부류) 셋째 값 = 표지를 세운 **단조** 시각 — 그 창의 나이(보류 상한 600s)를 단조 시계로 잰다
    /// (`governance::quiescing_since_and_age` · 절전으로 벽시계만 뛰어 산 사이클 창이 '고아'로 보여 창 안에 큐 항목이 나가던 것).
    pub quiesce_owner: Mutex<Option<(u32, f64, f64)>>,
    /// T2-5 에이전트 메타: launch-agent가 등록한 (agent 이름, 실행 바이너리)
    pub agent_meta: Mutex<Option<(String, String)>>,
    /// T2-5 사망 감지 상태머신: 자식 트리에서 agent 바이너리를 처음 본 뒤 사라지면 발화
    pub agent_seen: AtomicBool,
    pub agent_exit_notified: AtomicBool,
    /// T3-13 타이핑 가드: 사람(UI) 입력의 마지막 시각 — 원격 주입 충돌 보호
    pub last_human_input: Mutex<Option<Instant>>,
    /// ★B1(0.14.30): 이 pane 에 쓰였으나 **제출(CR)·선정리(Ctrl-U/Ctrl-C)를 아직 보지 못한**
    /// 입력 바이트 수. 큐 배달의 '입력줄 점유' 1차 축이다(화면 무의존 결정론 신호 —
    /// `governance::pending_input_step` 가 전이 규칙, `governance::input_line_state` 가 소비자).
    /// 휘발이므로 재기동 직후엔 0 이고, 그때는 화면 축(커서 앞 텍스트)이 2차로 판정한다.
    /// v2(0.14.39): 봉투 제외 · 봉투 안 개행 가산 · 봉투 밖 순수 자동응답 면제 · 표식 절단 이월 — 규칙은 governance::pending_input_step 하나.
    /// v3(0.14.43 · RQFIX · R1F-IN): 봉투 밖 단독 Esc·BS/DEL 비계수는 **좌석 표식 [`Surface::lone_key_exempt`] 가 참이고 전경이 에이전트 그룹인 좌석**(살아 있는 에이전트 TUI)에서만 —
    /// 표식이 거짓(맨 셸·죽은 에이전트·마커 없는 어댑터·표식 쓰기 전)이거나 전경이 에이전트 그룹이 아니면 v2 규칙으로 센다([`Surface::pending_input_model`]).
    pub pending_input_bytes: AtomicU64,
    /// 미제출 입력 상태기계의 surface 별 상태. count 의 SOT 는 미러 atomic `pending_input_bytes`
    /// (락 없는 읽기 소비자·테스트 픽스처 직접 store 호환) · 나머지 필드의 SOT 는 이 Mutex.
    pub pending_input: Mutex<crate::governance::PendingInputState>,
    /// ★(0.14.43 · RQFIX B-1 · RQFIX2 m-1·m-2 · R1F-IN ⓑ) **좌석 틱 표식** — "마지막 watchdog 틱이 이 좌석에 **엄격 증거로 살아 있는 마커 에이전트**가 있다고 판정했다"
    /// (`liveness == AliveStrict` ∧ 어댑터가 프롬프트 마커 선언 ∧ 전역 모델 V3). **이 표식만으로 V3 가 적용되지는 않는다** — 실제 적용은
    /// 이 표식 ∧ **계수 시점의 PTY 전경 프로세스 그룹이 틱이 적어 둔 에이전트 그룹**(`tcgetpgrp(master)` == [`Surface::agent_fg_pgid`] > 0 · unix)이다([`Surface::pending_input_model`]).
    /// [`Surface::apply_pending_input`] 이 그 판정으로 계수 모델을 고른다 — V3(봉투 밖 단독 Esc·BS/DEL 비계수) · 그 밖은 V2(종전 · 길이만큼 계수).
    ///
    /// **단일 writer = `governance::check_agent_death`**(watchdog 틱 · 좌석마다 에이전트 생존을 이미 판정하는 상태머신 — 사망 상태머신은 광의 일치도 생존으로 보는 `alive` 로 돌고,
    /// 표식은 **엄격 증거**만 받는다 · 쓰는 자리는 `governance::sync_lone_key_exempt` 하나이고 `agent_fg_pgid` 도 거기서 함께 쓴다). 맨 셸(`agent_meta` 없음)·종료 좌석·죽은 에이전트·광의 일치(미증명 포함)뿐인 좌석·마커 없는 어댑터는 거짓.
    /// 맨 셸 줄 편집기(zsh·readline 계열)는 단독 ESC 를 Meta 조합의 첫 바이트로 받아 **다음 키를 무기한 기다린다**(화면에는 아무것도 없다) —
    /// 그 좌석에서 v3 로 0 을 세면 큐 본문(`ESC[200~…`)이 그 접두와 합쳐져 붙여넣기 봉투가 깨진다(B-1 실측). 정규 모드 tty(`cat`·`read`·`sudo`)에서는
    /// `^[`·`^H` 가 글자로도 남는다.
    ///
    /// **왜 전경을 직접 보나**: 프로세스 표는 '에이전트 프로세스가 있다' 까지만 안다. 중지된 에이전트(Ctrl-Z · 중지 상태로 표에 남는다)·사망 직후 다음 틱까지의 창·에이전트는 배경이고 셸 프롬프트나
    /// 중첩 셸(`poetry shell`·손으로 친 `zsh`)이 전경인 좌석에서는 표식이 참인데 키를 받는 것은 줄 편집기다. 그 구분은 커널에 물으면 계수 시점에 즉시 안다 — ★R1F-IN: 판정은
    /// "전경 ≠ 뿌리 셸 그룹"(중첩 셸의 프롬프트도 '작업'으로 읽혔다)이 아니라 **"전경 == 틱이 적어 둔 엄격 일치 에이전트 프로세스의 그룹"** 이다.
    ///
    /// **실패 방향**: 표식이 거짓인 동안(좌석 등록 직후 첫 틱 전 · 어댑터 프로브 미도달)·에이전트 그룹을 모를 때(틱 전 · 0)·전경을 모를 때(시스템 콜 실패 · 자식 종료)는 V2 = 0.14.42 동작(보수 · fail-closed).
    /// 휘발(재기동 직후 false)이며 영속하지 않는다. 읽기는 원자 두 번과 시스템 콜 한 번(락 없음) — `input_gate` 안에서는 `pending_input` leaf 만 잡는다는 계약을 건드리지 않는다.
    ///
    /// **남는 한계(정직)**: ① 닫힘 — 전경이 '에이전트가 아닌 다른 프로그램'(중첩 셸 프롬프트·다른 작업)인 좌석은 V2 다(전경이 엄격 일치한 에이전트 프로세스의 그룹일 때만 V3).
    /// ② 엄격 매처가 에이전트로 오인하는 프로그램(`man claude` 등 — 토큰 basename 일치)이 전경 그룹에 있으면 에이전트로 읽는다(그대로).
    /// ③ 새 한계 — 에이전트가 키 읽기를 멈춘 때(종료 중·멈춤)부터 다음 틱(주기 5초 + 틱 소요)까지의 창: 그 사이 누른 사람 단독 Esc 는 0 으로 세어진다. 에이전트가 그 Esc 를 읽지 못한 채 전경에서
    /// 사라지면 틱이 `tcgetpgrp`(커널 사실)로 알아채 계수 1(사람 몫 1)로 되돌린다(`input.esc_recounted` · [`Surface::esc_exempt_pgid`]). 되돌리기 전에 셸이 그 Esc 를 읽고 비권위 주입이 끼어드는 것이 이 창의 위험이다.
    /// ④ 뿌리 프로세스가 셸이 아니라 에이전트 자신인 좌석·작업 제어가 없는 셸(에이전트가 뿌리 셸과 같은 그룹)은 전경 = 뿌리 그룹이라 V2(보수).
    /// ⑤ 윈도우: 전경 판정이 없다 — 틱 표식만(기본 V2 라 표식이 늘 거짓이고, 명시 `v3` 옵트인은 종전 뜻 그대로). 되돌리기도 없다(전경을 물을 수 없다 — 면제 표식이 서지 않는다).
    pub lone_key_exempt: AtomicBool,
    /// Ghost g2: the terminal queries this pane's program printed and the reporting modes it holds on (fed by the PTY reader);
    /// the input accounting exempts a reply-shaped input segment only if this record admits it. Leaf lock.
    pub(crate) terminal_queries: Mutex<TerminalQueryLedger>,
    /// Ghost g3: plain writes admitted to the writer and not yet written ([`InFlightCounters`]; read via [`Surface::pending_view`]).
    pub(crate) input_in_flight: Arc<InFlightCounters>,
    /// Ghost g5: the last human Return KEPT as line content on a turn-source seat - `(input generation after it, wall time in
    /// epoch seconds)`. The usage collector retires the line only for a user turn of the pinned session written at or after
    /// that time, and only while the generation is still this one ([`crate::governance::retire_human_input_by_turn`]).
    pub(crate) human_return: Mutex<Option<(u64, f64)>>,
    /// A5838: what the receipts need of this seat's input ([`crate::receipts::TypedMarks`]). Leaf lock.
    pub(crate) typed_marks: Mutex<crate::receipts::TypedMarks>,
    /// ★(0.14.43 · RQFIX2 m-2) PTY master 의 raw fd — **좌석 생성 때 원자로 캐시**한다(unix · 모르면 −1). 입력 경로(`apply_pending_input` → `pending_input_model`)가 전경 프로세스 그룹을
    /// `tcgetpgrp` 로 묻기 위한 것이다 — `master` Mutex 를 입력 경로에서 잡지 않는다(`input_gate` 안에서는 `pending_input` leaf 만 잡는다는 계약 유지).
    /// 좌석이 살아 있는 동안 `master` 도 이 구조체 안에서 살아 있으므로 fd 는 유효하다(자식이 죽어도 master 는 남는다 — 그때 `tcgetpgrp` 는 실패 → V2).
    #[cfg(unix)]
    pub pty_master_fd: AtomicI32,
    /// ★(0.14.43 · R1F-IN ⓑ) 이 좌석 PTY 의 전경 프로세스 그룹이 **"엄격 일치한 에이전트 프로세스(`cmdline_matches_agent_exec`)의 그룹"** 이면 그 그룹 id, 아니면 0(unix).
    /// 단일 writer = `governance::sync_lone_key_exempt`(watchdog 틱 · 좌석마다 매 틱 — 종료 좌석·맨 셸·엄격 증거 없음·시스템 콜 실패·전경이 뿌리 셸 그룹이면 0). 틱이 엄격 일치한 자손 pid 들의 `getpgid` 집합 P 와
    /// `tcgetpgrp(pty_master_fd)` 를 비교해 `fg ∈ P` 일 때만 `fg` 를 적는다. 읽는 곳: 계수 시점의 V3 판정([`Surface::pending_input_model`] — 지금의 `tcgetpgrp` 와 같을 때만 · "면제해도 되는가"의 판정).
    /// ★되돌리기(`esc_exempt_pgid`)는 이 값을 쓰지 않는다 — 프로세스 표 판독이 한 틱 비는 것만으로 살아 있는 에이전트 좌석에 헛 계수를 세우지 않으려고 커널 사실(전경 그룹)만 본다. 락 없음 · 휘발(0 = 틱 전).
    #[cfg(unix)]
    pub agent_fg_pgid: AtomicI32,
    /// ★(0.14.43 · R1F-IN ⓐ) **잠정 Esc 면제 표식의 원자 미러**(unix) — V3 로 면제한 **사람의 단독 Esc** 가 마지막 리셋 뒤에 있었다면 **면제 당시의 PTY 전경(에이전트) 그룹 번호**, 없으면 0.
    /// 진실은 leaf 상태 `PendingInputState::esc_exempt_pgid` 이고 이것은 틱이 락 없이 미리 보는 용도다 — 쓰는 곳은 모두 `pending_input` leaf 를 쥔 채다(`apply_pending_input` · `clear_pending_input` ·
    /// `take_esc_exempt` · `restore_esc_exempt` · `recount_exempted_esc` · 스케줄 push 정산 계상 `schedule::ScheduleSettle::reset_submitted_line` · S-a C6a). 틱은 이 값이 0 이 아닌 좌석에서만 지금의 전경 그룹을 커널에 물어(`tcgetpgrp`) 면제 당시의
    /// 그룹이 아니면 되돌린다(`governance::esc_recount_due`). 휘발.
    #[cfg(unix)]
    pub esc_exempt_pgid: AtomicI32,
    /// ★(0.14.31 · WP-5 B-2②) `pending_input_bytes` 의 **변이 세대** — 모든 쓰기(`set_pending_input`)
    /// 마다 +1. stale 리셋 판정이 "같은 바이트 수" 가 아니라 "같은 세대" 를 본다: 옛 초안을 제출하고
    /// 같은 길이의 새 초안을 친 ABA 를 바이트 수는 구분하지 못한다(codex 설계 검토 Q4).
    pub input_gen: AtomicU64,
    /// Ghost FIX2 B2 (head 659 ruling on W-GHOST-B2-ASK-GUARD-658.md): the `input_gen` steps taken by the writer chain only - a
    /// counted write's settlement ([`Surface::apply_written_input`]) and a deferred key at its turn (`handlers::key_at_turn`).
    /// A deferred key applies its count effect only if `input_gen` moved by exactly these steps since its hand-off
    /// ([`Surface::only_writer_chain_since`]); any other touch is a newer owner draft, which the older key never resets. Volatile.
    pub(crate) writer_chain_gen: AtomicU64,
    /// ★R1-blocking-2 입력줄 게이트 — **직접 write 경로와 큐 Inject 경로의 상호배제**.
    ///
    /// 왜 필요한가(codex 감사 실측): `surface.send_text` 는 writer 에 Program 을 넣은 **뒤**
    /// `pending_input_bytes` 를 기록한다. 그 창에서 watchdog 이 pending=0 을 보고 ready 로
    /// 판정해 Inject 를 넣으면 **두 본문이 한 제출로 합쳐진다**(오너 임무 게이트가
    /// `delivery_concatenated`·`delivery_substring` 이상징후를 실제로 발행한 축).
    ///
    /// 락 순서 계약: `pending_queue` → `input_gate`. 직접 write 경로(`send_text`·`send_key`)는 이 락을 잡은 채 **`pending_input`(leaf)과 원자·`try_send` 만** 쓰고
    /// 그 밖의 락(`pending_queue` 포함)을 이 락 안에서 새로 잡지 않는다 — 순서는 `input_gate` → `pending_input` 하나뿐이다(역순 금지 · 사이클 없음).
    /// ★(R2F-DM · 성찰 2회차 A1 n-12 ⓐ) 종전 문장 "이 락 **하나만** 잡고 그 안에서 다른 락을 잡지 않는다" 는 leaf 접점(`apply_pending_input`·`set_pending_input` — 이번 판이 더 늘렸다)이 생긴 뒤로 사실이 아니었다.
    pub input_gate: std::sync::Mutex<()>,
    /// ★(0.14.42 · A2) 짝 Return 흡수 표 — 발신자 키([`PairKey`] · B) → 표(대상·발신자당 1장 · 덮어쓰기 ·
    /// 상한 [`RETURN_TICKETS_CAP`]).
    ///
    /// 발급: `surface.send_text` queued 팔(`absorb_return` · 발신자 키 있음(검증 ∨ 자기신고 — B) · ttl>0 ·
    /// 끝 CR/LF 아님) 과 `surface.send_key` 쓰기 뒤 정산(남의 기계 본문을 제출했을 때 그 주인에게 보상 표 —
    /// 주인은 검증 신원만: `Surface::pending_owner`).
    /// 소거: 직접 send 성공(D2) · send_key 쓰기 뒤 정산(D4) · 흡수 소비(CAS) · 발급 때 만료 정리.
    /// **락 계약: 단독 leaf** — 다른 락을 쥔 채 잡지 않고(`input_gate`·`pending_queue` 안 금지),
    /// 이 락을 쥔 채 다른 락도 잡지 않는다. poison 은 `into_inner` 로 넘긴다(HashMap 연산뿐).
    pub return_tickets: Mutex<HashMap<PairKey, ReturnTicket>>,
    /// ★B1(0.14.30): 큐 배달이 **마지막으로 막힌 사유와 시각**(reason, epoch). 배달 성공 시
    /// 지운다. `queue.list` 가 이 값을 노출해 운영자가 "왜 안 가나" 를 화면 폴링 없이 안다
    /// (경보는 쿨다운·임계가 있어 매 틱 사유를 말해 주지 않는다 — 이 필드가 상시 사실이다).
    pub queue_blocked: Mutex<Option<(String, f64)>>,
    pub(crate) writer_holds: AtomicU64,
    pub(crate) claim_refusals_total: [AtomicU64; 3],
    pub(crate) claim_streaks: Mutex<[Option<ClaimStreak>; 3]>,
    /// T3-14 단조 라인 커서: scrollback FIFO와 무관하게 증가하는 누적 완성 라인 수
    pub line_count: AtomicU64,
    /// T4-17 헬스 조치: 이 시각까지 queued 배달 일시정지 (직접 send는 통과)
    pub queue_paused_until: Mutex<Option<Instant>>,
    /// ★(0.14.31 · WP-5 M) **만료 큐** — TTL 을 넘긴 항목의 보존소. 활성 큐(`pending_queue`)와
    /// 별개의 VecDeque 라 (a) 만료 항목이 활성 큐 머리를 막지 않고(§8) (b) enqueue 상한 100
    /// (`pending_queue.len()`) 회계에서 제외된다. 상한 `governance::QUEUE_EXPIRED_CAP` 초과분은
    /// 가장 오래된 것부터 원장 기록(`expired_evicted`) 후 폐기한다. 소비: `queue.list
    /// include_expired` · `queue.revive`(→ pending 꼬리) · `queue.drop` · 종료 drain(원장 `expired`).
    /// 락 순서: `pending_queue` → `expired_queue`(둘 다 잡을 때만 · leaf 취급).
    pub expired_queue: Mutex<std::collections::VecDeque<QueueEntry>>,
    /// ★(0.14.31 · 리뷰 R2 · codex blocking) **인계 예약** — 인계 가드(`InjectGuard`)가 붙은 배달은
    /// writer 의 결판(`settle`)이 날 때까지 항목을 큐에 **그대로 둔다**(종전에는 미리 pop 해서
    /// persist·close·`queue.list` 어디에도 없는 창이 생겼다 = 그 창의 크래시는 유실).
    ///
    /// 그래서 그 창 동안 **다른 처분자**(`queue.clear`·좌석 종료 drain·TTL 스윕·`queue.drop`)가 같은
    /// 항목을 가져갈 수 있다 — 그러면 "폐기 통지 후 실제 주입" 이 된다(codex 반례). 예약은 그 조정
    /// 지점이다: 처분자는 [`Surface::cancel_inject_reservation`] 으로 **먼저 인계를 취소**하고,
    /// 취소에 실패한(=writer 가 이미 쓰기로 확정한) 항목만 처분 대상에서 뺀다.
    /// 같은 좌석의 이중 인계도 이것이 막는다(`pending_queue` 락 안에서 검사·설정).
    /// 락 순서: `pending_queue` → (`input_gate`) → `inject_reservation`(leaf).
    pub inject_reservation: Mutex<Option<InjectReservation>>,
    /// ★(0.14.52 · S-a) Queue hold after an agent-write terminal ([`QueueHold`]). Leaf lock.
    pub queue_hold: Mutex<Option<QueueHold>>,
    /// ★(0.14.52 · S-a) Receiver proof for this seat's agent writes; `None` = pass-through until the
    /// receiver binding is wired. Leaf lock (cloned out before use).
    pub receiver_proof: Mutex<Option<Arc<dyn crate::agent_write::Proof>>>,
    /// ★(0.14.52 · S-a C5b) Untokened legacy bodies held untyped until their caller's Return binds
    /// them (S3-5 / S4-3, `submit_assoc`). Leaf lock; never held across a write or a bus publish.
    pub submit_assoc: Mutex<crate::submit_assoc::AssociationTable>,
    /// ★(0.14.52 · S-a C5b) Agent incarnation counter for that table's "same seat generation": bumped
    /// when an agent is registered/observed, recovers or exits, so a body held for one agent never
    /// binds to the next. C8 replaces it with the receiver binding epoch.
    pub agent_epoch: AtomicU64,
    /// A6644: the one process (pid, its start time) that `surface.recover_begin` has let through. It may register the agent of
    /// this seat once more; every accepted registration ends the permission. Leaf lock.
    pub recover_permit: Mutex<Option<(u32, Option<u64>)>>,
    /// ★(0.14.52 · S-a C7b) Conversation counter for S4-1 "same conversation epoch": bumped with every agent_epoch bump
    /// and when the seat's agent session is re-pinned after `/clear` (`usage.session_repinned`). Only a claude `/clear`
    /// re-pin is observed as a conversation change; C8's receiver binding replaces this proxy.
    pub conversation_epoch: AtomicU64,
    /// ★(0.14.31 · WP-5 폭주 완충) 이 surface 의 **마지막 큐 배달 시각** — 틱·overdue·강제·
    /// rehome 어느 경로든 `deliver_head_locked` 가 인계에 성공한 순간 찍는다(같은 시계). 호출부
    /// 게이트가 `governance::queue_min_interval_secs()`(기본 10s) 미만이면 배달을 보류한다.
    pub last_queue_delivery_at: Mutex<Option<Instant>>,
    /// Coalesced notification for the existing queue tick's starvation cooldown; never write authority.
    pub queue_completion_pending: AtomicBool,
    /// ★(0.14.31 · WP-5 B-2②) `pending_input_bytes` **stale 관측** — (그때 본 바이트 수, 그때의
    /// `input_gen`, 처음 모순을 본 시각). 화면은 커서행 빈 프롬프트·출력 정적·모달 없음인데 계수만
    /// >0 인 상태가 **같은 세대**로 임계 이상 지속되면 계수를 stale 로 보고 0 으로 리셋한다(dept-1
    /// cso 75분 `input_pending` 고착의 수리). 세대가 바뀌면 관측을 다시 시작한다(in-flight 입력 보호).
    pub pending_input_stale: Mutex<Option<(u64, u64, Instant)>>,
    /// T4-17 에코 제외: 마지막 원격 주입 시각 (주입 직후 에코 라인은 룰 매칭 제외)
    pub last_injected: Mutex<Option<Instant>>,
    /// ★(0.14.42 · 설계 H 리뷰 F2·F3) writer 의 Inject arm 진행 표식 — [`InjectTrack`] doc. writer 스레드와 공유한다.
    pub inject_track: Arc<InjectTrack>,
    /// ★좌석 점유 캐시(SEAT-1): watchdog 틱이 커널 사실(자손 프로세스 유무)로 갱신하는 단일 SOT.
    /// 0=Unknown(미판정·프로브 실패) 1=Occupied(자손 존재=쓰이는 중) 2=Empty(셸 단독=빈 좌석).
    /// **왜 캐시인가**: 판정 재료(전 프로세스 표)는 watchdog이 이미 매 틱 refresh 한다 — RPC 경로가
    /// 각자 재조회하면 같은 비용을 중복 지불한다. 쓰기 = `governance::refresh_seat_cache` 단독(단일
    /// writer), 읽기 = surface.list·status·deliver_queued. 승계 게이트만은 캐시를 믿지 않고 그 시점
    /// 프로브를 새로 뜬다(드문 경로·판정이 role 재바인딩을 좌우하므로 stale 금지).
    pub seat_cache: AtomicU8,
    /// ★(0.14.56 · P1 · head ruling W1 0048dfdf) D1's platform half for this seat - set once at creation from
    /// `governance::d1_platform_measured()` (false on Windows) and read by `governance::d1_governs`. Instance-owned so a specimen
    /// configures one seat's platform without a process-global switch.
    pub d1_platform: AtomicBool,
    /// ★G2(W3-A BLOCK 교정) 좌석 에이전트 엄격 관측 캐시: 이 틱의 신선한 자손 관측에서
    /// **기지(旣知) 에이전트 엄격 매칭**(governance::cmdline_matches_agent_exec — R2 확정
    /// strict 매처)이 잡혔는가. 쓰기 = `governance::refresh_seat_cache` 단독(seat_cache 와
    /// 동일한 단일 writer 규약) · 읽기 = check_role_deadman 의 meta 부재 보조축 arming.
    /// **무meta 좌석 한정 유지**(meta 좌석은 agent_seen 상태머신이 담당 — 판정 이원화 금지).
    /// 원시 Occupied(아무 자손)로 armed 하면 vim/less/빌드 좌석의 프롬프트 복귀가 사망 후보가
    /// 된다(결함 8 동형) — armed 경계는 반드시 이 엄격 관측이다.
    pub seat_agent_cache: AtomicBool,
    /// ★G5-③(W5-A) Windows claim_role 관측 등록의 **2-표본 확정 스테이징** — (agent, bin, 관측
    /// epoch초). 쓰기 = claim_role 핸들러 `#[cfg(windows)]` arm(1표본째) · 소거/확정 =
    /// `governance::check_agent_death` 선두의 confirm_pending_obs 훅(2표본째) 단독.
    /// 순간 스냅샷 1회로 meta 를 확정하면 래퍼(cmd/node) 계층·도구 호출로 잠깐 뜬 타 에이전트가
    /// 오식별→오살(2026-07-29 교훈)로 이어지므로, 시간차 재관측 일치까지 확정을 지연한다.
    /// **W3-A `seat_agent_cache` 와의 관계(판정 이원화 아님)**: seat_agent_cache 는 무meta 좌석의
    /// '기지 에이전트 관측 여부' bool 캐시(매 틱 refresh_seat_cache 단일 writer · 데드맨 보조축
    /// arming 소비)고, 이 필드는 **정체(identity)까지 담은 등록 대기열**(claim 시점에만 기록 ·
    /// 확정 시 agent_meta 로 승격 후 소멸)이다 — 수명·소비자·의미가 달라 통합하지 않는다.
    /// topology 영속(persist_topology) **비대상**: 재기동 시 자연 소멸 = 미확정 관측이 부활
    /// 재료가 되는 경로 원천 차단. unix 에서는 항상 None(현행 즉시 등록 경로 유지).
    pub pending_agent_obs: Mutex<Option<(String, String, f64)>>,
    /// T5 사용량 관측 스냅샷 (usage.rs 수집기가 갱신 — 자기보고 agent_status와 별개 층위)
    pub observed_usage: Mutex<Option<crate::usage::ObservedUsage>>,
    /// T5 세션 트랜스크립트 등록 (`usage.register` — SessionStart hook의 결정론 매핑)
    pub registered_transcript: Mutex<Option<String>>,
    /// A6065: the transcript registered since the agent in this seat was started (`surface.set_meta` empties it): its start hooks have begun.
    /// Codex registers nothing: the record it was seen holding open (0.15.6 S13).
    pub started_transcript: Mutex<Option<String>>,
    /// ★R3-1(0.14.42 · 리뷰 F3) /clear 재핀 연속성(ⓐ)의 기준 — 마지막 등록 중 **좌석 최상위 claude 의 훅이 아니라고
    /// 증명된 것**(조상 사슬에 에이전트 2개 이상 = 중첩 헬퍼, 또는 에이전트 1개인데 SessionStart 훅 밖 = 도구 셸의 직접
    /// 호출)을 건너뛴 등록 경로. `registered_transcript`(사용량 귀속 · 종전 그대로 매 등록 덮어씀)와 달리 좌석 안
    /// `claude -p` 헬퍼의 startup 등록이 이 값을 옮기지 못한다 — 종전엔 헬퍼가 한 번만 돌아도 좌석의 진짜 /clear 가
    /// `discontinuous` 로 거부돼 재기동 때까지 재핀이 꺼졌다. None 이면 판정은 직전 `registered_transcript` 로 읽는다
    /// (종전 의미). 판독 불가(윈도우 등)·비 claude 좌석·익명 발신·킬스위치 꺼짐은 종전처럼 매 등록이 옮긴다. 영속 비대상.
    pub repin_anchor: Mutex<Option<String>>,
    /// A5816 gap 2 + row j: where this seat's own top Claude really runs - `{folder, session_id, cwd?, observed_at}` from
    /// its last register proven from the seat's top process (governance::launch_witness_of). Persisted as the topology key
    /// `launch_witness`; never any transcript text.
    pub launch_witness: Mutex<Option<serde_json::Value>>,
    /// A5877: the conversation this seat's statusline reports while it is not the pin (usage::pin_differs_step). Memory only.
    pub pin_differs: Mutex<Option<crate::usage::PinDiffers>>,
    /// A7135 C: when the process of the newest agy status line report of this seat began (seconds, microseconds), and the conversation last
    /// refused with the time from which it is looked at again. Memory only.
    pub agy_report: Mutex<((u64, u64), Option<(String, f64)>)>,
    /// (4) resume 핀용 agent transcript session_id — analytics.rs의 회계 session_id와 무관(별개 개념).
    /// usage 수집기가 transcript 발견 시 1회 stash(is_none 가드)·topology에 영속해 정확한 세션 재개.
    pub agent_session_id: Mutex<Option<String>>,
    /// (W1) 이 pane의 claude 자식이 실제로 받는 CLAUDE_CONFIG_DIR — 생성 시 결정론 해소해 고정한다
    /// (데몬 env의 CYS_ACCOUNT_DIR 또는 $HOME/.cys/claude, cys::resolve_claude_config_dir). topology에
    /// 영속되고 restore가 이 값을 launch 문자열에 인라인 오버라이드해, 데몬 env가 바뀌어도 원 계정 dir로
    /// 정확히 재개한다. discover 스캔은 ~/.cys/claude를 못 보므로 config_dir 권위는 오직 이 결정론 기록이다.
    /// restore로 재생성될 땐 topology 원값을 그대로 주입(재해소 금지 — 데몬 env 변동 시 오염 방지).
    pub claude_config_dir: Mutex<Option<String>>,
    /// ★(0.14.31 · WP-4 R2 · codex blocking) 위 `claude_config_dir` 의 **출처가 데몬인가**.
    ///
    /// `true` = 이 좌석의 값은 데몬이 자기 env 로 결정론 해소한 것이고(`resolve_claude_config_dir`)
    /// 호출자 env 가 그 값을 덮지 않았다 → **실제 실행 환경과 같다고 말할 수 있다**.
    /// `false` = `surface.create` 가 `claude_config_dir` 을 지정했거나(restore 경로) 호출자 env 가
    /// `CLAUDE_CONFIG_DIR` 를 **다른 값으로** 실었다 → 기록과 실행이 갈릴 수 있다.
    ///
    /// **왜 필요한가**: `role.reclaim_auto` 는 "이 좌석의 계정 dir"을 인증 축으로 쓴다. 그런데
    /// 기록값을 호출자가 정할 수 있으면(`{claude_config_dir:A, env:{CLAUDE_CONFIG_DIR:B}}`)
    /// **A 로 기록되고 B 로 도는 좌석**을 만들어 A 의 역할·큐를 가져갈 수 있다 — 데몬 안에
    /// 있다는 것만으로는 인증 근거가 못 된다(codex 적대검증 R2). reclaim 은 이 표식이 `false` 인
    /// 좌석을 **호출자로 인정하지 않는다**(축 미확정 → 무결합). 후보 쪽에는 요구하지 않는다:
    /// restore 로 태어난 좌석(정당한 override)이 죽었을 때 그 역할을 영영 못 되찾게 되고,
    /// 그것이 바로 이 WP 가 고치려는 상태이기 때문이다.
    pub config_dir_trusted: bool,
    /// ⑪ pack-reinject 추적 마커 — 마지막 주입 pack_version·directive_hash. 단일 write path는
    /// `reinject.mark` RPC(주입 성공 직후 컨트롤러만 호출). topology 영속·restore 복원으로
    /// 재기동을 견딘다. None=미주입(첫 pack-update에서 1회 주입). agent_session_id와 동일 위치 init.
    pub pack_reinject: Mutex<Option<PackReinject>>,
    /// ★(0.14.42 · clear 가드 v3) context.threshold 판정 상태기계 — 자기보고(status.set)·관측(usage.rs)·statusline
    /// (usage.report) 세 경로가 **공유**하는 좌석당 하나(분리하면 같은 교차에 두 경로가 각각 발화해 master/CSO가 cycle-agent를
    /// 이중 집행한다). 입력은 게이트(`handlers::maybe_fire_context_threshold`)·사이클 표지(`surface.quiesce` ·
    /// `governance::release_quiescing`)·수집기 틱·단일 비행 질의(`surface.cycle_claim`)뿐이다. 말단 락(안에서 다른 락을 잡지
    /// 않는다 · 발행은 놓은 뒤) · 휘발(데몬 재기동 = 새 세대 — 첫 교차는 기본 임계에서 1회 발화).
    pub(crate) clear_floor: Arc<crate::usage::floor::State>,
    pub ctx_loop_guard: Mutex<crate::usage::clear_guard::ClearGuard>,
    /// ★(0.14.42 · clear 가드 v3) 사이클 단일 비행 점유(`surface.cycle_claim`) — `cys cycle-agent` 가 0단계에서 잡고 끝날 때
    /// 놓는다. 산 점유가 있으면 다른 집행은 busy(cycle-agent 가 --fire 면 점유자 종료를 기다렸다 다시 묻고 · 그래도 진행 중이면
    /// rc 88 — '이미 처리됨'(87 = stale)과 다르다). 죽은 pid·[`CYCLE_CLAIM_MAX_SECS`] 를 넘긴 점유는 게으르게 버린다. 휘발 ·
    /// 말단 락(가드 락보다 먼저 잡는다 · 가드 락을 쥔 채 잡지 않는다). ★(RR2-ROLE-2) 좌석 상태 JSON `ctx_guard.claim` 으로 보이고,
    /// 점유가 끝났는데(해제 · 죽음) 그 통보가 미해결이면 데몬이 같은 통보를 한 번 재배달한다(`usage::ctx_guard_claim_ended`).
    pub cycle_claim: Mutex<Option<CycleClaim>>,
    /// ★(0.14.56 · PKG1-M1 · design sec 3.2) Monotonic insertion times of this seat's queued authoritative entries (the cycle's
    /// converted [RESUME] / directive) - the age book of the `authoritative` hold axis ([`crate::governance::authoritative_hold_age`]).
    /// Leaf lock: taken after `pending_queue` is released, never while holding another lock.
    pub auth_born: Mutex<AuthBook>,
    /// (B2) OSC 9/99/777 알림 스캐너 carry — reader 스레드 전용(단일 스레드 접근이라 Mutex면 충분).
    /// strip 전 raw chunk를 누적해 완성 OSC 시퀀스만 추출한다(화면 렌더/strip 경로와 독립).
    pub osc_carry: Mutex<Vec<u8>>,
    /// T4-4/T6-P3 능력 가드: 이 surface의 정규화된 권한 집합(write⊇read·deny-by-default).
    /// 역할 변경(claim_role)과 동기 갱신 — cysd-매개 변형 경로(send/scoped run)의 게이트 키.
    /// role과 함께 도출하되 self-declared role을 신뢰하지 않고 cysd-인증 발신 surface를 키로 쓴다.
    pub caps: Mutex<crate::caps::Caps>,
    /// T5-2 무음 크래시 재진입 가드: "ack 후 후행 실패" 무음 크래시 발화의 1회성 swap 가드.
    /// agent_exit_notified 패턴 확장 — 회복 시 swap(false). 제2의 AtomicBool 신설 금지(이 1개만).
    pub crash_notified: AtomicBool,
    /// T5-2 직전 성공 ack 시각(epoch초) — 명령(send/key)이 성공 보고한 시점. surface_crashed
    /// 술어의 "성공 ack 후 N초 내 후행 실패" 윈도우 기준. None=아직 ack 없음.
    pub last_cmd_ack: Mutex<Option<f64>>,
    /// (W4) 이 surface의 reader 스레드가 vt100 파서 패닉을 격리·재초기화한 누적 횟수.
    /// process_chunk_isolated가 패닉을 잡을 때마다 증가 — status(org.status)에 노출한다.
    pub parser_panics: AtomicU64,
    /// F-01 (0.14.52) display-only identity invalidation: number of ACCEPTED identity writes in progress
    /// (`activity::IdentityWrite`). The observer and serializer require 0. No operational reader.
    pub activity_pending: AtomicU64,
    /// F-01 display-only identity revision — advanced by every accepted identity write (set_meta,
    /// confirmed re-observation, session capture/repin, accepted quiesce-on). No operational reader.
    pub activity_identity_rev: AtomicU64,
    /// F-01 display-only parser view revision — advanced under the parser lock by every resize
    /// (same-size included) and parser replacement. Ordinary output never touches it (output_gen
    /// keeps its single writer).
    pub activity_view_rev: AtomicU64,
    /// ★G5-④(W5-A) DSR(CPR) 응답이 write 채널 포화로 유계 대기(250ms) 후에도 송신되지 못하고
    /// 드롭된 누적 횟수 — 내부 관측 카운터(wire 비노출 · status 노출은 별도 결정). try_send
    /// 즉시 드롭은 '고부하에서만 ConPTY 스톨'이라는 최악 재현 조건을 만들므로 유계 블로킹으로
    /// 바꾸되, 그래도 실패하면 침묵하지 않고 여기 남긴다(발생률 관측 후 구조 격상 판단 재료).
    pub dsr_dropped: AtomicU64,
    /// (W4) 마지막 파서 패닉 발생 epoch초(없으면 None) — 상습 트리거 포렌식용 health 신호.
    pub last_parser_panic: Mutex<Option<f64>>,
    /// ★(0.14.45 · F2) 화면 사본 재동기(다시 그리기 요청) 상태 — leaf 락. 쓰는 곳은 `repaint::note_queue_screen` 하나다.
    pub repaint: Mutex<crate::repaint::RepaintState>,
    /// ★(0.14.45 · F2) 이 좌석에 크기 흔들기 스레드가 떠 있다(좌석당 동시 1건).
    pub repaint_in_flight: AtomicBool,
    /// ★(0.14.45 · F2-A1) 크기 변경 직렬화 — 값은 **바깥(GUI `surface.resize`) 크기 변경의 세대**다. PTY(master) 크기와
    /// 파서 크기는 두 단계라 원자적이지 않다: 재동기 스레드의 '줄이기'·'대조+되돌리기' 와 GUI 의 변경이 엇갈리면 최종
    /// PTY 크기가 파서·xterm 과 어긋나거나 GUI 크기가 사라진다. 그래서 **모든** 크기 변경은 이 락을 쥔 채 두 단계를
    /// 한 번에 한다([`crate::repaint::apply_resize`] · [`crate::repaint::nudge_resize`]). 바깥 변경은 세대를 올리고(PTY 가
    /// 실제로 바뀐 뒤에만), 재동기는 자기 세대를 기억해 그 사이 바깥 변경이 있었으면 되돌리지 않는다. 흔들기 중에는
    /// 정식 크기(`nudge_origin`)를 들고 있어 치수를 생략한 바깥 변경이 임시 높이를 굳히지 않는다. 락 순서: resize_gate →
    /// master → parser(master·parser 는 그 안에서 따로·잠깐씩). 잠든 사이(settle)에는 쥐지 않는다.
    pub resize_gate: Mutex<crate::repaint::ResizeGate>,
    /// ★(0.14.45 · F2-A2 · 성찰 2회차 M1) 다시 그리기 요청의 **반향 제외 창**([`crate::repaint::RepaintEcho`]) — 흔들기 시작부터 되돌린 뒤 최소
    /// [`crate::repaint::REPAINT_ECHO_GRACE_MS`] · 재방송이 이어지면 마지막 출력 + [`crate::repaint::REPAINT_ECHO_QUIET_MS`] 까지(상한 [`crate::repaint::REPAINT_ECHO_CAP_SECS`]) 이 좌석의 출력은
    /// 건강 룰(`run_health_rules`)·회상 색인(`persist_for_recall`)을 타지 않는다. 다시 그려진 화면은 **옛 줄의 재방송**이라(이미 처리한
    /// "rate limit"·"Error" 줄) 경보·조치 바인딩(큐 일시정지)을 다시 당기고 색인을 중복시킨다(치명위험 ①). `last_injected` 의 2초 에코
    /// 제외와 같은 꼴이다. 창 안에 줄 버퍼로 들어온 줄 번호 구간은 창이 닫힌 뒤에도 남아 `surface.wait_for`·델타 read 가 건너뛴다.
    /// 최선 노력이다 — 창 안에 시작돼 창이 닫힌 뒤 줄바꿈으로 완성되는 미완성 줄 하나는 룰을 탈 수 있고(기존 에코 제외와 같은 한계),
    /// 창은 유한해 영구 봉인은 없다. leaf 락.
    pub repaint_echo: Mutex<crate::repaint::RepaintEcho>,
    /// ★(T-0147-7 W2 · B6) **각성 래치** — 이 surface 가 처음 `status.set`(=cys set-status)을 보낸
    /// epoch초. 단일 write path = status.set 핸들러의 `get_or_insert`(1회성 래치 · 이후 불변).
    ///
    /// **왜 필요한가**: 종전에 부트 체인이 '각성'의 근거로 쓸 수 있는 신호는 `agent_alive`(프로세스
    /// 생존)와 `status.age_secs`(신선도)뿐이었다. 전자는 빈 CLI 도 참이라 **조용한 허위 성공**을
    /// 만들었고(재검증 B6 — self-test 가 그 오답을 박제 중이었다), 후자는 시간이 지나면 부패해
    /// "각성했는데 미기동" 오판으로 넘어갔다. 래치는 **부패하지 않는 사실**이다: "이 노드는 최소
    /// 한 번 디렉티브를 읽고 스스로 신고했다."
    ///
    /// **단방향 계약(금지 방향 ⑦ · 비평2 B-1)**: 값 존재 = awake **확정**. 값 부재는 NOT-awake 가
    /// **아니다** — 이 필드 배포 이전에 각성한 노드는 영원히 부재이므로, 소비자는 부재를 기존
    /// 균형 술어(`agent_alive OR fresh set-status`)로 **강등**만 하고 재주입·재스폰을 유도하지
    /// 못한다. 부재를 부정으로 읽으면 A1 라이브락의 역방향(건강한 전 팀 재스폰)이 신설된다.
    ///
    /// **영속(필수)**: topology.json 에 기록되고 restore 가 `surface.create`의 `awakened_at`
    /// 파라미터로 되돌려 넣는다 — 인메모리 단독이면 데몬 재시작마다 건강한 전 팀이 래치를 잃는다.
    pub awakened_at: Mutex<Option<f64>>,
    /// ★(T-0147-7 W2 · B14/CS-3⑤) 디렉티브 주입 검증 상태 — Some(true)=ack 확인 / Some(false)=창
    /// 만료까지 미확인 / None=미검증(아직 판정 안 함). 단일 write path = `surface.set_meta` 의
    /// 동명 파라미터(launch-agent 가 주입 후 ack 창을 닫고 기록).
    ///
    /// **왜 상태인가**: 종전 검증은 "화면에 지침 머리말이 보이나"였고 실패는 stderr 경고 1줄로
    /// 삼켜졌다(관측 채널 부재 — RC3). 신호의 질을 ack 로 올리되 **치명 격상은 금지**다
    /// (금지 방향 ③ — 위경고 모드 회귀). 그래서 실패를 '상태'로 남겨 부트는 계속시키고,
    /// 대시보드·진단이 그 사실을 읽는다.
    pub directive_verified: Mutex<Option<bool>>,
    /// ★(W4 · D5 관측) 이 pane 이 지금 vt100 **alternate screen**(전체화면 TUI 버퍼)에 있는가.
    /// 단일 write path = reader 스레드(parser 락 임계영역 안에서 `screen().alternate_screen()`
    /// 스냅샷 — 파서 패닉 재초기화 시 fresh 파서의 false 로 자연 정합). 소비 = surface.list ·
    /// org.status **양쪽 동일 키**(`alt_screen` — 동형성 핀 handlers.rs) + launch-agent 의
    /// mac claude fullscreen WARN(D5 env 방어층 우회 관측). additive bool — 구 소비자 무영향.
    pub alt_screen: AtomicBool,
    /// ★(0.14.42 · 설계 C D5′) 이 pane 의 앱이 지금 **괄호 붙여넣기 모드(DECSET 2004)** 를 켜 두었는가.
    /// 단일 write path = reader 스레드의 [`mirror_screen_modes`](파서 락 임계영역 안 · `alt_screen` 과 같은 자리).
    /// 소비 = 직접 경로 울타리 판정(handlers `direct_fence_mode` 의 마지막 클로저) — 핸들러가 파서 락을 새로
    /// 잡지 않게 하는 원자 미러다. 파서 패닉 재초기화 시 fresh 파서의 false 가 들어가 원문(종전)으로 폴백한다.
    pub bracketed_paste: AtomicBool,
    /// ★(U-10) **좌석 제4 등급** `gate_pending` — 프로세스는 살아 있으나 **첫기동 관문**
    /// (테마 → 로그인방식 → OAuth → 폴더신뢰 → 면책 → 새기능안내)에 갇혀 **입력을 받을 수
    /// 없는** 좌석. `None` = 이 축에 대해 말할 것이 없음(= 종전 판정) · `Some(_)` = 보류.
    ///
    /// **왜 필요한가**: 관문에 갇힌 좌석도 `agent_alive == true` 다. 그래서 종전 등급 체계에서
    /// 그 좌석은 `AlivePresumed` 가 되고 `cys boot` 이 **"이미 가동 중 — 건너뜀"**(already_alive)
    /// 으로 접었다. readiness 실패를 close 대신 **보류**로 바꾸는 U-11 을 그 위에 올리면
    /// 관문에 갇힌 팀 전체가 "정상 가동 중" 으로 집계된다 — 지금보다 나빠진다. 그 보류가
    /// 착지할 **자리**가 이 필드다.
    ///
    /// **이 단위(U-10)에는 writer 가 없다** — 값은 항상 `None` 이고 생산은 U-11/U-13 이 한다.
    /// 스키마 additive 라 구/신 데몬·CLI 혼재에서 거동이 오늘과 같다(미지 값은 종전 등급으로 접힘).
    /// 소비 = `surface.list` · `org.status` **양쪽 동일 키**(동형성 핀 handlers.rs) +
    /// `persist_topology` 관측 슬롯. 하이드레이션(restore 시 복원)은 **일부러 하지 않는다**:
    /// stale 보류가 재기동을 넘겨 영속되면 좌석이 영원히 미충족으로 남는 A1 라이브락이 된다 —
    /// 만료 규약과 함께 U-11 이 정해야 할 사안이다.
    ///
    /// ★파괴 경로 **무접촉**: `seat_death_confirmed` 3중 AND(seat=="empty" ∧
    /// agent_alive==Some(false) ∧ 나이>readiness 예산)는 이 필드를 보지 않는다. 관문 보류 좌석은
    /// 정의상 프로세스가 살아 있어 그 게이트를 통과할 수 없고(=파괴 대상이 될 수 없고),
    /// 반대로 여기에 새 hold 항을 더하면 stale 보류가 reclaim 을 영구 마비시킨다.
    pub gate_pending: Mutex<Option<GatePending>>,
    /// ★(0.14.41 · U18) 이 좌석이 생성될 때 작업 폴더 목록 읽기가 **EPERM**(macOS 폴더 접근 권한)
    /// 이었는가. `None` = 막힘 아님 **또는 관측 안 함**(비-mac · 역할 없는 pane · 시한 초과 · 롤백
    /// 스위치) — '모름'과 '안 막힘'을 가르지 않는다(소비자는 알림 여부만 정한다).
    /// 단일 write path = `create_surface_with_env` 의 관측 1회(생성 후 불변 · 영속·하이드레이션 없음 —
    /// 재기동하면 다시 잰다). 소비 = `surface.list`·`org.status` **양쪽 동일 키** `cwd_blocked`
    /// (동형성 핀) → GUI 폴더별 고정 토스트. **스폰 동작은 이 값과 무관하다**(cwd 대체 없음).
    /// 판정·상한·롤백 규약은 `cwd_probe.rs` 머리말이 정본이다.
    pub cwd_blocked: Option<crate::cwd_probe::CwdBlocked>,
    /// E0 fixture notification only; absent from non-test layouts.
    #[cfg(test)]
    p1_e0_reader_completion: Mutex<(bool, Vec<std::sync::mpsc::Sender<()>>)>,
    #[cfg(all(test, windows))]
    pub(crate) channel_eof: Option<Box<channel_eof_trace::Trace>>,
    #[cfg(all(test, windows))]
    pub(crate) push4: Option<Arc<crate::conpty_exit::measure::Trace>>,
}

/// ★(U-10) 관문 보류 좌석의 근거. `surface.list`·`org.status`·`topology.json` 에 **object**
/// 로 직렬화되고, 전 소비자의 술어는 **"object 인가"** 하나다(필드 해석은 진단·표시 전용).
///
/// 필드를 늘리는 것은 additive 이지만, **술어를 필드 값에 의존시키지는 말 것** — 그러면
/// python 미러·CLI·데몬 셋이 각자 해석하는 판정 이원화(A1·B3 클래스)가 재발한다.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GatePending {
    /// 어느 관문인가(진단 라벨 — 예: `theme` `login` `oauth` `trust` `disclaimer` `whatsnew`
    /// `unknown`). 값 집합은 U-12 의 관문 코퍼스가 정본이 된다.
    pub gate: String,
    /// 최초 관측 epoch(초). 보류 지속시간·재고지 주기의 근거(소비는 U-11).
    pub since: f64,
    /// 화면 꼬리 근거 발췌(사람이 읽는 진단 전용 — **판정에 쓰지 않는다**).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// ★(0.14.31 · 리뷰 R2) 채택 시 전문 디렉티브 뒤에 이어 보낼 **복원 연속 지시**([RESTORE]/[RECOVER]). 보류를
    /// 만든 발신자(restore·node-recover 경유 기동)가 첫 표식과 함께 싣고, `cys boot` 의 재관측 채택
    /// (`cys.rs::gate_pending_adopt`)이 해제 전에 읽는다. `followup` 없는 재표식(다음 관문)은 기존 값을 **보존**
    /// 한다. 판정에 쓰지 않는다(additive · wire 술어는 여전히 "object 인가").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followup: Option<String>,
}

/// ★(0.14.43 · R1F-IN ⓐ) [`Surface::recount_exempted_esc`](틱의 잠정 Esc 면제 되돌리기 · unix)의 결과.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscRecount {
    /// `input_gate` 가 바빠 이번 틱은 건너뛴다 — 아무것도 바꾸지 않았다(표식이 남으므로 다음 틱이 같은 판정으로 다시 한다).
    Busy,
    /// 되돌릴 이유가 없다 — 표식이 없거나(그 사이 리셋·인계가 내렸다) 지금 전경 그룹이 면제 당시 그룹 그대로다. 아무것도 바꾸지 않았다.
    NotDue,
    /// 표식만 내렸다 — 계수가 이미 0 이 아니라 그대로 둔다(이벤트 없음). `from` = 면제 당시의 그룹.
    Lowered { from: i32 },
    /// 계수 0 → 1(사람 몫 1)로 올리고 표식을 내렸다(이벤트 1건). `from` = 면제 당시의 그룹.
    Raised { from: i32 },
}

impl Surface {
    #[cfg(windows)]
    pub(crate) fn teardown_console(&self) {
        if let Some(console) = &self.conpty {
            console.teardown();
        }
    }

    /// Ordinary and governed creation each have at most one diagnostic.
    /// Keep it on the seat even if stderr stalls or the writer cannot start.
    pub(crate) fn record_create_notice(&self, message: String) {
        static WRITER: OnceLock<std::sync::mpsc::SyncSender<Arc<str>>> = OnceLock::new();
        let line = self.create_notice.get_or_init(|| Arc::from(message));
        if WRITER.get().is_none() {
            let (tx, rx) = std::sync::mpsc::sync_channel::<Arc<str>>(64);
            if std::thread::Builder::new().name("create-notices".into()).spawn(move || {
                for line in rx { eprintln!("{line}"); }
            }).is_ok() {
                // Concurrent initializers drop the unused sender; its empty worker exits.
                let _ = WRITER.set(tx);
            }
        }
        if let Some(writer) = WRITER.get() {
            let _ = writer.try_send(Arc::clone(line));
        }
    }

    /// Admission is registration with this already-spawned reader, not a sampled predicate.
    #[cfg(test)]
    pub(crate) fn p1_e0_subscribe_reader_completion(&self, sender: std::sync::mpsc::Sender<()>) -> Result<(), String> {
        let mut completion = self.p1_e0_reader_completion.lock().unwrap_or_else(|e| e.into_inner());
        if completion.0 {
            sender.send(()).map_err(|_| "E0 completion receiver disconnected".to_string())?;
        } else {
            completion.1.push(sender);
        }
        Ok(())
    }

    /// Creation observation only; strict callers must still prove current lifetime.
    #[allow(dead_code)] // Consumed by the later S3/S4 integration.
    pub(crate) fn registration_start(&self) -> Option<u64> {
        self.root_registration.start_for(self.pid)
    }

    /// ★(0.14.31 · 리뷰 R2 · codex blocking) 결판 대기 중인 인계를 **취소**한다(처분자 전용).
    ///
    /// 반환 = **취소하지 못한** 항목 id 들(= writer 가 이미 쓰기로 확정 = 지금 배달 중). 호출부는
    /// 그 id 를 처분 대상에서 빼고 나머지만 drain/폐기/이동한다. 취소에 성공하면 배달 경로가
    /// `ABORTED` 를 보고 스스로 롤백하며 예약을 해제한다(여기서 해제하지 않는 이유 — 그 사이 새
    /// 인계가 시작되면 롤백이 남의 상태를 되돌린다).
    ///
    /// 호출 규약: `pending_queue` 락을 쥔 채 부른다(예약 생성이 그 락 안이라 창이 없다).
    pub fn cancel_inject_reservation(&self) -> Vec<String> {
        let slot = self.inject_reservation.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            None => Vec::new(),
            Some(r) if r.guard.abort_if_pending() => Vec::new(),
            Some(r) => r.ids.clone(),
        }
    }

    /// ★(0.14.31 · 성찰 Q13) **조준 취소** — 예약이 `ids` 중 하나라도 겨누고 있을 때만 중단한다.
    ///
    /// 반환 = 지금 인계 중(= 처분 금지)인 항목 id 들. 교집합이 없으면 예약을 **건드리지 않고** 그
    /// id 들을 그대로 돌려준다(호출자는 그것을 처분 대상에서 뺀다 — 그 항목은 남의 인계다).
    /// 교집합이 있으면 [`Self::cancel_inject_reservation`] 과 같다. 종전에는 무관한 항목 Y 의
    /// drop·매 틱 만료 스윕이 진행 중인 X 의 인계를 통째로 끊어, 방향은 안전이었으나 영수증 없는
    /// 원장 선기록(§9 sha 대조 잡음)과 운영자의 `Raced` 재시도가 쌓였다.
    ///
    /// 호출 규약: `pending_queue` 락을 쥔 채 부른다(형제 함수와 같다).
    pub fn cancel_inject_reservation_targeting(&self, ids: &[String]) -> Vec<String> {
        let slot = self.inject_reservation.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            None => Vec::new(),
            Some(r) if !r.ids.iter().any(|k| ids.iter().any(|t| t == k)) => r.ids.clone(),
            Some(r) if r.guard.abort_if_pending() => Vec::new(),
            Some(r) => r.ids.clone(),
        }
    }

    /// ★(0.14.31 · 성찰 Q2) `pending_queue` 락을 **여기서 잡고** 취소한다(예약 생성이 그 락
    /// 안이라 창이 없다). 반환 = 취소하지 못한 항목 수(= writer 가 이미 쓰기로 확정 = 배달 중).
    /// 호출자는 다른 좌석 락을 쥐지 않은 채 불러야 한다(락 순서 규약).
    pub fn cancel_inject_reservation_locked(&self) -> usize {
        let _q = self.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
        self.cancel_inject_reservation().len()
    }

    /// 지금 인계 예약이 걸려 있는가(같은 좌석의 이중 인계 차단 · 배달 임계영역 전용).
    /// ★(0.14.56 · P1 D9 reinject order) The in-flight hand-off's entry ids (empty if none) - an authoritative job is never placed
    /// ahead of them. Lock order: callers hold `pending_queue` first, as `cancel_inject_reservation_locked` does.
    pub fn inject_reservation_ids(&self) -> Vec<String> {
        self.inject_reservation.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| r.ids.clone()).unwrap_or_default()
    }

    pub fn inject_reserved(&self) -> bool {
        self.inject_reservation.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// ★(0.14.52 · S-a C5b) A new agent incarnation on this seat (see [`Surface::agent_epoch`]).
    pub fn bump_agent_epoch(&self) {
        self.clear_floor.first_call.invalidate();
        self.agent_epoch.fetch_add(1, Ordering::AcqRel);
        self.bump_conversation_epoch(); // a new agent is a new conversation
    }

    /// ★(0.14.52 · S-a C7b) A new conversation on this seat (see [`Surface::conversation_epoch`]).
    pub fn bump_conversation_epoch(&self) {
        self.clear_floor.first_call.invalidate();
        self.conversation_epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// ★(0.14.52 · S-a) The proof an agent write to this seat uses now (pass-through until bound).
    pub fn agent_proof(&self) -> Arc<dyn crate::agent_write::Proof> {
        self.receiver_proof
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Arc::new(crate::agent_write::PassThrough))
    }
    /// ★(0.14.31 · WP-5 B-2②) `pending_input_bytes` 의 **유일한 쓰기 API** — 값을 쓰고 변이 세대
    /// (`input_gen`)를 올린다. 직접 `store` 하면 세대가 멈춰 stale 리셋이 ABA 를 놓친다(테스트 픽스처
    /// 조립은 예외). 호출자는 `input_gate` 안에서 부르는 것이 규약이다(handlers send_text/send_key ·
    /// governance 배달 임계영역 · stale 리셋).
    /// count 만 바꾸는 경로(큐 Inject·롤백)용 — 붙여넣기 상태는 건드리지 않는다.
    pub fn set_pending_input(&self, bytes: u64) {
        self.pending_input_bytes.store(bytes, Ordering::Relaxed);
        self.clear_floor.first_call.invalidate();
        self.input_gen.fetch_add(1, Ordering::AcqRel);
    }

    /// ★(0.14.43 · RQFIX B-1 · RQFIX2 m-2 · R1F-IN ⓑ) 이 좌석에 **지금 이 순간 적용되는** 미제출 입력 계수 모델 — V3 는 **[`Surface::lone_key_exempt`](엄격 증거로 살아 있는 마커 에이전트) ∧
    /// 지금 PTY 의 전경 프로세스 그룹 == 틱이 적어 둔 에이전트 그룹([`Surface::agent_fg_pgid`])** 일 때만, 그 밖은 V2. `apply_pending_input` 과 진단(`queue_block_diag` 의 `input_model`)이 이 한 곳을 읽는다.
    /// 틱 표식이 거짓이거나 에이전트 그룹이 0 이면 시스템 콜 없이 곧바로 V2 다(원자 읽기뿐). 둘 다 참일 때만 `tcgetpgrp` 한 번으로 묻는다(락 없음).
    pub fn pending_input_model(&self) -> crate::governance::PendingInputModel {
        self.pending_input_model_with_fg().0
    }

    /// [`Surface::pending_input_model`] 의 본체 — `(모델, 그 판정에 실제로 쓴 에이전트 전경 그룹)`. V3 면 그룹 번호(unix · `tcgetpgrp` 값 == `agent_fg_pgid` > 0 · 비-unix 는 모르므로 0), V2 면 0.
    /// ★전경은 **한 번만** 읽는다 — `apply_pending_input` 이 사람의 단독 Esc 를 면제할 때 적는 표식 값과 모델 판정에 쓴 값이 같아야 한다.
    fn pending_input_model_with_fg(&self) -> (crate::governance::PendingInputModel, i32) {
        use crate::governance::PendingInputModel::{V2, V3};
        if !self.lone_key_exempt.load(Ordering::Relaxed) {
            return (V2, 0);
        }
        self.v3_foreground_group_now().map_or((V2, 0), |fg| (V3, fg))
    }

    /// 지금 이 좌석 PTY 의 전경 프로세스 그룹(unix) — `tcgetpgrp(캐시한 master fd)`. fd 가 없거나(< 0)·시스템 콜이 실패하면(반환 ≤ 0) `None`. 락 없음 · `master` Mutex 를 잡지 않는다.
    /// raw fd 를 읽는 곳은 이 함수 하나다(계수 시점 판정과 틱의 에이전트 그룹 판정·되돌리기가 같은 읽기를 쓴다).
    #[cfg(unix)]
    pub fn foreground_pgid_now(&self) -> Option<i32> {
        let fd = self.pty_master_fd.load(Ordering::Relaxed);
        (fd >= 0).then(|| unsafe { libc::tcgetpgrp(fd) }).filter(|p| *p > 0)
    }

    /// 지금 이 좌석 PTY 의 전경 프로세스 그룹이 **틱이 적어 둔 에이전트 그룹**이면 그 그룹 번호(unix) — [`Surface::agent_fg_pgid`] 가 0 이면 시스템 콜 없이 `None`(V2).
    /// 아니면 `tcgetpgrp` 결과를 순수 판정 [`crate::governance::foreground_is_agent`] 에 넘긴다 — 시스템 콜이 실패하면(반환 ≤ 0) `None`(V2). 락 없음.
    #[cfg(unix)]
    fn v3_foreground_group_now(&self) -> Option<i32> {
        let agent = self.agent_fg_pgid.load(Ordering::Relaxed);
        if agent <= 0 {
            return None;
        }
        crate::governance::foreground_is_agent(self.foreground_pgid_now(), agent).then_some(agent)
    }

    /// 윈도우 등 비-unix: 전경 판정을 건너뛴다(틱 표식만 — 기본 V2 라 표식이 늘 거짓이고, 명시 `v3` 옵트인은 종전 뜻 그대로 · 그룹 번호는 모른다 = 0). 컴파일 분기는 `cfg` 다(런타임 `cfg!` 안에 unix API 금지).
    #[cfg(not(unix))]
    fn v3_foreground_group_now(&self) -> Option<i32> {
        Some(0)
    }

    /// 청크 1개를 상태기계에 적용하고 미러·세대를 갱신한다. 새 상태를 돌려준다.
    /// 호출자는 `input_gate` 안에서 부르는 것이 규약이다(handlers send_text/send_key ·
    /// governance 배달 임계영역 · stale 리셋).
    /// 계수 모델은 **좌석 표식 ∧ 계수 시점의 전경**으로 고른다([`Surface::pending_input_model`] — 전역 노브가 아니다). 시스템 콜은 `pending_input` leaf 를 잡기 **전**에 끝낸다.
    pub fn apply_pending_input(
        &self,
        chunk: &[u8],
        origin: crate::governance::InputOrigin,
    ) -> crate::governance::PendingInputState {
        // ★(R1F-IN ⓐ) 전경은 한 번만 읽는다 — 모델 판정에 쓴 값(`fg_used`)이 곧 아래 면제 표식에 적는 값이다. 시스템 콜은 `pending_input` leaf 를 잡기 **전**에 끝낸다.
        let (model, fg_used) = self.pending_input_model_with_fg();
        let proof = crate::governance::CodexNavigationProof::current(self);
        let navigation = origin == crate::governance::InputOrigin::Human
            && crate::governance::codex_navigation_key(chunk)
            && crate::governance::codex_navigation_anchor(self);
        // Ghost g5: read before the leaf (as the navigation anchor above reads `agent_meta`).
        let keep_human_return =
            origin == crate::governance::InputOrigin::Human && crate::governance::turn_source_seat(self);
        let mut st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
        st.count = self.pending_input_bytes.load(Ordering::Relaxed); // 미러가 count 의 SOT
        // count 만 바꾸는 경로(큐 Inject·롤백 `set_pending_input`)가 지나간 뒤 불변식 human ≤ count 를 복원 — 이 복원이 보호하는 쪽은
        // **raw `human` 을 그대로 읽는 소비자들**이다: `governance::draft_machine_owned` ·
        // `governance::resubmit_withheld_one` 의 `"human"` 사유 드롭(보류된 기계 제출을 **다시 쓰지 않는다** — 사람 바이트가 남아
        //   있거나 본문 기록 뒤 사람 입력이 있었으면 포기한다 · 그 자리가 `.min` 없이 raw 를 읽는다) ·
        // `schedule::draft_divert_step` · 그리고 `surface.list`·`org.status`·`queue.list` 가 **raw 로** 내보내는
        // `pending_input_human_bytes`(그 값을 사이클 판정 `cys::cycle_target_state` 와 GUI 재시작 계획 `restartplan` 이 읽는다 —
        //   후자가 읽는 좌석 행은 **`org.status` 의 것**이다. 열거에서 그 RPC 가 빠지면 이 문단이 자기 안에서 어긋난다).
        // ★짝 Return **흡수(absorb)는 이 목록이 아니다** — 그 자리는 `human.min(pending)` 으로 **접어서** 읽으므로(1차 판정과
        //   재검사 두 자리) 이 stale 을 애초에 보지 못한다. 종전 문면이 absorb 를 raw 소비자로 적은 것은 **틀렸다**(0.14.51 U2 MIN-1).
        // ★D-12 Return 게이트(`draft_gate`)와 큐 진단(`queue_block_diag_with`)은 **자기 안에서 `human.min` 을 하므로 이 stale 을 애초에 보지 못한다** —
        //   그 둘은 이 복원의 이유가 아니다(0.14.51 S1 재유도 · 게이트를 raw 로 바꾸는 변경은 B-080 에서 폐기됐다).
        // ★큐 쌍 3항(오너 절대규칙 · 이 변경은 **주석 전용**이다): ①막는 폭주 = 없음 — 실행 바이트를 바꾸지 않으므로 어떤 폭주도
        //   새로 막지 않는다(이 수리는 이름의 사실 정확성만 고친다). ②세울 수 있는 정상 배달 = **없음** — 이 복원식
        //   `st.human = st.human.min(st.count)` 과 그 호출자 `apply_pending_input` 의 바이트가 그대로이므로 배달·제출 판정의
        //   입력이 한 비트도 달라지지 않는다. ③세우지 않음의 확인 근거 = 이 커밋의 diff 가 `//` 로 시작하는 줄만 담는다(비주석
        //   줄 변경 0 — 커밋 뒤 기계 검사로 되찍었다 · U2-REPAIR 보고서의 '큐 3항' 절).
        st.human = st.human.min(st.count);
        // Ghost g2: a reply-shaped segment is exempt only if this pane's query record admits it (leaf lock inside the leaf).
        let now = std::time::Instant::now();
        let mut next =
            crate::governance::pending_input_step_correlated(&st, chunk, origin, now, model, keep_human_return, &mut |reply| {
                self.terminal_queries.lock().unwrap_or_else(|e| e.into_inner()).admit(reply, now)
            });
        // Ghost g5: the transient "kept a human Return" output is lowered before the state is stored; recorded below.
        let kept_human_return = std::mem::take(&mut next.kept_human_return);
        if std::mem::take(&mut next.person_return) {
            self.typed_marks.lock().unwrap_or_else(|e| e.into_inner()).person_return(now_epoch());
        }
        // ★(R1F-IN ⓐ) 스텝이 "이번 청크에서 사람의 단독 Esc 를 V3 로 면제했다"고 표지했다(순수 — 전경을 모른다) → 그 판정에 쓴 전경(에이전트 그룹)을 표식으로 적는다.
        //   비-unix 는 전경을 몰라 0(= 표식 없음 · 되돌리기 없음). 임시 표지 값은 저장 상태에 남지 않는다.
        if next.esc_exempt_pgid == crate::governance::ESC_EXEMPT_PGID_PENDING {
            next.esc_exempt_pgid = fg_used;
        }
        let previous_navigation = st.codex_navigation == Some(proof);
        // Wholly an excused answer of the terminal (a focus report, a mode answer): it typed nothing.
        let excused_reply = !st.in_paste && st.tail.is_empty() && next.count == st.count && next.human == st.human
            && std::str::from_utf8(chunk).is_ok_and(cys::mousereport::is_pure_terminal_autoreply);
        let terminal_reply = previous_navigation && excused_reply;
        let navigation_only = navigation && (st.count == 0 || previous_navigation) && st.human == st.count
            && next.count.checked_sub(st.count) == Some(chunk.len() as u64) && next.human == next.count;
        next.codex_navigation = (!st.in_paste && st.tail.is_empty()
            && (terminal_reply || navigation_only) && proof == crate::governance::CodexNavigationProof::current(self))
            .then_some(crate::governance::CodexNavigationProof {
                input_gen: proof.input_gen.wrapping_add(1),
                ..proof
            });
        *st = next.clone();
        // 원자 미러 — leaf 를 쥔 채 쓴다(진실 = leaf 상태).
        #[cfg(unix)]
        self.esc_exempt_pgid.store(next.esc_exempt_pgid, Ordering::Relaxed);
        drop(st);
        self.set_pending_input(next.count);
        if kept_human_return {
            *self.human_return.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((self.input_gen.load(Ordering::Acquire), now_epoch()));
        } else if excused_reply {
            // 0156-KEPTRETURN: the Return kept right before it still ends the line, so it goes on to the new generation.
            if let Some((at_gen, _)) = self.human_return.lock().unwrap_or_else(|e| e.into_inner()).as_mut().filter(|kept| kept.0 == proof.input_gen) {
                *at_gen = at_gen.wrapping_add(1);
            }
        }
        next
    }

    /// 줄이 비워지고 제출된 사실(clear_first 원자 주입 · stale 리셋)을 반영 — 상태 전부 초기화 + 미러 0 + 세대 +1.
    /// 호출자는 `input_gate` 안에서 부르는 것이 규약이다(handlers send_text/send_key ·
    /// governance 배달 임계영역 · stale 리셋).
    pub fn clear_pending_input(&self) {
        {
            let mut st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
            *st = Default::default(); // 잠정 Esc 면제 표식(esc_exempt_pgid)도 Default(0)로 내려간다 — 미러는 leaf 를 쥔 채 맞춘다.
            #[cfg(unix)]
            self.esc_exempt_pgid.store(0, Ordering::Relaxed);
        }
        self.set_pending_input(0);
    }

    /// Ghost g3: take this write's share of the in-flight counters. Call inside `input_gate`, BEFORE offering the request to
    /// the writer; the token travels with the request and is dropped by its settlement (or by whoever discards it).
    /// Ghost FIX2: `may_open_paste` = this write can leave a paste envelope open when it settles.
    pub(crate) fn begin_input_in_flight(&self, bytes: u64, human: bool, may_open_paste: bool) -> InFlightToken {
        let human = if human { bytes } else { 0 };
        let paste_open = u64::from(may_open_paste);
        self.input_in_flight.bytes.fetch_add(bytes, Ordering::AcqRel);
        self.input_in_flight.human.fetch_add(human, Ordering::AcqRel);
        self.input_in_flight.paste_open.fetch_add(paste_open, Ordering::AcqRel);
        self.input_in_flight.writes.fetch_add(1, Ordering::AcqRel);
        InFlightToken { counters: self.input_in_flight.clone(), bytes, human, paste_open, writes: 1 }
    }

    /// Ghost FIX2 B (head ruling ca46d032daab97a9): is a counted request in flight, whose charge lands at the writer's
    /// settlement? A key handed now must then wait for its turn too. Read inside `input_gate`.
    pub(crate) fn counted_writes_in_flight(&self) -> bool {
        self.input_in_flight.writes.load(Ordering::Acquire) != 0
    }

    /// Ghost FIX2 (head ruling 6bd32dfb127109e3): is a write in flight that can still leave a paste envelope open (an opening
    /// without its close, or a marker cut at its end) when it settles? Read inside `input_gate`.
    pub(crate) fn paste_may_open_in_flight(&self) -> bool {
        self.input_in_flight.paste_open.load(Ordering::Acquire) != 0
    }

    /// Ghost g3 (head ruling D1: every authoritative decider reads ONE helper): the line as a decider that may type onto,
    /// submit or erase it must see it - settled counters + plain writes admitted to the writer and not yet written. The
    /// settled counters alone read 0 between a write's admission and its native write.
    pub(crate) fn pending_view(&self) -> PendingView {
        let flight = self.input_in_flight.bytes.load(Ordering::Acquire);
        let flight_human = self.input_in_flight.human.load(Ordering::Acquire);
        let count = self.pending_input_bytes.load(Ordering::Relaxed);
        let human_raw = self.pending_input.lock().unwrap_or_else(|e| e.into_inner()).human;
        PendingView {
            count: count.saturating_add(flight),
            human: human_raw.min(count).saturating_add(flight_human),
            human_raw: human_raw.saturating_add(flight_human),
            in_flight: flight,
        }
    }

    /// Ghost g3: the settlement of a counted plain write - the accepted prefix is charged by the ordinary step (as if it had
    /// been charged at admission, but only what the pane received); zero accepted bytes charge nothing. Caller holds `input_gate`.
    pub(crate) fn apply_written_input(
        &self,
        accepted: &[u8],
        origin: crate::governance::InputOrigin,
    ) -> crate::governance::PendingInputState {
        if accepted.is_empty() {
            return self.pending_input.lock().unwrap_or_else(|e| e.into_inner()).clone();
        }
        self.charge_in_writer_chain(|| self.apply_pending_input(accepted, origin))
    }

    /// Ghost FIX2 B2: run a charge of the writer chain (a counted write's settlement, a deferred key at its turn) and add the
    /// `input_gen` steps it took to `writer_chain_gen`. Caller holds `input_gate`, so no other charge falls between the reads.
    pub(crate) fn charge_in_writer_chain<T>(&self, charge: impl FnOnce() -> T) -> T {
        let before = self.input_gen.load(Ordering::Acquire);
        let out = charge();
        let steps = self.input_gen.load(Ordering::Acquire).wrapping_sub(before);
        self.writer_chain_gen.fetch_add(steps, Ordering::AcqRel);
        out
    }

    /// Ghost FIX2 B2: `(input_gen, writer_chain_gen)` now - a deferred key's mark at its hand-off. Read inside `input_gate`.
    pub(crate) fn writer_chain_mark(&self) -> (u64, u64) {
        (self.input_gen.load(Ordering::Acquire), self.writer_chain_gen.load(Ordering::Acquire))
    }

    /// Ghost FIX2 B2: has only the writer chain touched the line since `mark` (`input_gen` moved by exactly its steps)? Read
    /// inside `input_gate`.
    pub(crate) fn only_writer_chain_since(&self, (input_gen, writer_chain_gen): (u64, u64)) -> bool {
        self.input_gen.load(Ordering::Acquire).wrapping_sub(input_gen)
            == self.writer_chain_gen.load(Ordering::Acquire).wrapping_sub(writer_chain_gen)
    }

    /// ★(0.14.43 · R1F-IN ⓐ) 줄이 **제출됐다고 계상**하는 큐 인계(`governance::deliver_head_locked`)가 잠정 Esc 면제 표식을 내리고 **직전 값**(면제 당시의 그룹 번호 · 없으면 0)을 돌려준다 —
    /// 롤백이 그 값을 복원한다. `clear_pending_input` 과 달리 나머지 leaf 상태(사람 몫·봉투·소유자)는 건드리지 않는다(큐 인계가 `set_pending_input(0)` 만 하던 종전 계상 그대로).
    /// 호출자는 `input_gate` 안에서 부른다(규약) — `pending_input` leaf 만 잡는다.
    pub fn take_esc_exempt(&self) -> i32 {
        let mut st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
        let was = std::mem::replace(&mut st.esc_exempt_pgid, 0);
        #[cfg(unix)]
        self.esc_exempt_pgid.store(0, Ordering::Relaxed);
        was
    }

    /// ★(0.14.43 · R1F-IN ⓐ) [`Surface::take_esc_exempt`] 의 역 — 인계 롤백(쓰이지 않은 배달)이 직전에 서 있던 표식(`pgid` > 0)을 되살린다. 0 이면 아무것도 하지 않는다. 호출자는 `input_gate` 안에서 부른다.
    pub fn restore_esc_exempt(&self, pgid: i32) {
        if pgid <= 0 {
            return;
        }
        let mut st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
        st.esc_exempt_pgid = pgid;
        #[cfg(unix)]
        self.esc_exempt_pgid.store(pgid, Ordering::Relaxed);
    }

    /// ★(0.14.43 · R1F-IN ⓐ) **틱의 되돌리기**(unix) — V3 로 면제한 사람의 단독 Esc(표식 `esc_exempt_pgid`)가 서 있는데 지금의 전경 그룹(`fg_now`)이 면제 당시의 그룹이 아니면 그 면제를 거둔다:
    /// 계수가 0 이면 `count = 1 · human = 1`(0.14.42 의 유령 계수 1 — 사람이 그 창에서 Ctrl-U 로 비운다), 이미 0 이 아니면 계수는 그대로 두고 표식만 내린다. 가산 정정뿐이다(감산 없음).
    /// 락: `input_gate` 는 **`try_lock` 으로만** 잡는다(바쁘면 [`EscRecount::Busy`] — 워치독이 직접 send·큐 배달의 게이트 보유를 기다리지 않는다 · 표식이 남으므로 다음 틱에 다시 한다) →
    /// `pending_input` leaf(기존 stale 리셋·배달 임계영역과 같은 순서). 되돌릴 이유는 **leaf 의 진실로 다시 판정**한다(틱이 미러를 본 뒤 리셋·인계가 내렸거나 새 Esc 가 지금 전경 그룹 밑에서 다시 면제됐을 수 있다).
    /// 미러·세대는 `set_pending_input` 으로 갱신한다(세대가 올라 소유자 각인은 자동 무효). 이벤트는 호출자가 락 밖에서 낸다.
    #[cfg(unix)]
    pub fn recount_exempted_esc(&self, fg_now: i32) -> EscRecount {
        let gate = match self.input_gate.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => return EscRecount::Busy,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        };
        let (from, raised) = {
            let mut st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
            let from = st.esc_exempt_pgid;
            if !crate::governance::esc_recount_due(from, Some(fg_now)) {
                // 되돌릴 이유가 없다(표식 없음 · 지금 전경 그룹 그대로) — 아무것도 바꾸지 않는다(낡은 미러만 맞춘다).
                self.esc_exempt_pgid.store(from, Ordering::Relaxed);
                return EscRecount::NotDue;
            }
            st.esc_exempt_pgid = 0;
            self.esc_exempt_pgid.store(0, Ordering::Relaxed);
            if self.pending_input_bytes.load(Ordering::Relaxed) > 0 {
                (from, false) // 이미 계수가 있다 — 그대로 둔다(표식만 내렸다).
            } else {
                st.count = 1;
                st.human = 1;
                (from, true)
            }
        };
        if raised {
            self.set_pending_input(1);
        }
        drop(gate);
        if raised {
            EscRecount::Raised { from }
        } else {
            EscRecount::Lowered { from }
        }
    }

    /// ★(0.14.42 · A2 D0) 방금 적용한 기계 본문의 **검증** 소유자를 지금 세대로 각인한다
    /// ([`Surface::mark_pending_input_owner`] 의 `Verified` 판).
    pub fn mark_pending_owner(&self, sender: u64) {
        self.mark_pending_input_owner(crate::governance::InputOwner::Verified(sender));
    }

    /// ★(0.14.42 · A2 D0 · 리뷰 RR1-F1-XSOCK · RV1-CS-F1-CLAIMED) 방금 적용한 기계 본문의 소유자(발신자 등급)를
    /// **지금 세대**로 각인한다. 호출 규약: `input_gate` 안, `apply_pending_input` 직후(그 사이 다른 변이가 없어야
    /// 세대가 맞다). pending_input leaf 만 잡는다 — 'input_gate 안에서는 pending_input leaf 만' 계약 그대로다.
    pub fn mark_pending_input_owner(&self, owner: crate::governance::InputOwner) {
        self.clear_floor.first_call.invalidate();
        let mut st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
        st.owner = Some((owner, self.input_gen.load(Ordering::Acquire)));
    }

    /// ★(0.14.42 · A2 D0) 입력줄 본문의 **유효한 검증** 소유자 — 각인 세대가 현재 세대와 같고 등급이 `Verified`
    /// 일 때만 Some. 소비자는 짝 Return 흡수의 보상 표 판정이다(보상 표의 주인은 검증 신원뿐 · 설계 B 무변경 —
    /// `Claimed`·`Unattributed` 각인은 여기서 결측이다). 그 뒤 어떤 변이(제출·사람 키·다른 키·큐 Inject·stale
    /// 리셋)든 세대를 올리므로 결측이 된다(결측은 값이 아니다 — 소유자 불명은 어떤 표도 만들거나 유지하지 않는다).
    pub fn pending_owner(&self) -> Option<u64> {
        match self.pending_input_owner()? {
            crate::governance::InputOwner::Verified(sid) => Some(sid),
            _ => None,
        }
    }

    /// ★(0.14.42 · 리뷰 RR1-F1-XSOCK · RV1-CS-F1-CLAIMED) 입력줄 본문의 **유효한** 소유자(전 등급) — 각인 세대가
    /// 현재 세대와 같을 때만 Some. 소비자는 H0 기계 잔여 귀속(`governance::draft_machine_owned`) 하나다.
    pub fn pending_input_owner(&self) -> Option<crate::governance::InputOwner> {
        let st = self.pending_input.lock().unwrap_or_else(|e| e.into_inner());
        st.owner
            .filter(|&(_, gen)| gen == self.input_gen.load(Ordering::Acquire))
            .map(|(owner, _)| owner)
    }

    /// ★(0.14.42 · A2) 흡수 표 발급(덮어쓰기) — 발급 때마다 만료분(나이 ≥ ttl)을 정리한다.
    /// ★(B) 정리 뒤에도 [`RETURN_TICKETS_CAP`] 을 넘으면 가장 오래된 표부터 퇴출한다(방금 넣은 표는 가장
    /// 새것이라 남는다). 단독 leaf 락(다른 락을 쥔 채 부르지 않는다).
    pub fn issue_return_ticket(&self, sender: PairKey, kind: ReturnTicketKind, ttl: std::time::Duration) {
        let now = Instant::now();
        let mut m = self.return_tickets.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, t| now.saturating_duration_since(t.issued) < ttl);
        m.insert(sender, ReturnTicket { kind, issued: now });
        while m.len() > RETURN_TICKETS_CAP {
            let Some(oldest) = m
                .iter()
                .filter(|(k, _)| **k != sender)
                .min_by_key(|(_, t)| t.issued)
                .map(|(k, _)| *k)
            else {
                break;
            };
            m.remove(&oldest);
        }
    }

    /// 발신자의 표 사본(판정 재료) — 없으면 None.
    pub fn peek_return_ticket(&self, sender: PairKey) -> Option<ReturnTicket> {
        self.return_tickets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&sender)
            .cloned()
    }

    /// 표 소비 CAS — 발급 시각이 `issued` 와 같을 때만 꺼낸다(그 사이 재발급·소비된 표는 건드리지 않는다).
    pub fn take_return_ticket(&self, sender: PairKey, issued: Instant) -> Option<ReturnTicket> {
        let mut m = self.return_tickets.lock().unwrap_or_else(|e| e.into_inner());
        if m.get(&sender).is_some_and(|t| t.issued == issued) {
            m.remove(&sender)
        } else {
            None
        }
    }

    /// 발신자의 표 소거(없으면 무동작).
    pub fn clear_return_ticket(&self, sender: PairKey) {
        self.return_tickets.lock().unwrap_or_else(|e| e.into_inner()).remove(&sender);
    }

    /// ★(U-10) `gate_pending` 축의 **유일한 직렬화 지점**. `surface.list`·`org.status`·
    /// `persist_topology` 셋이 이 함수만 부른다 — 세 곳이 각자 `json!` 하면 그 순간
    /// 키·형·킬스위치가 갈린다(이 저장소가 반복해서 맞은 사본 드리프트).
    ///
    /// 롤백 킬스위치(`CYS_GATE_PENDING=0`)가 **여기 한 곳에서** 축을 통째로 null 로 만든다.
    /// ★(U-11) **만료(TTL)도 여기 한 곳에서 집행한다** — U-10 이 이 함수 doc 에 남긴 인계
    /// 사항의 이행이다. 표식을 지우는 유일한 능동 경로는 "그 좌석에서 readiness 가 다시
    /// 확정될 때"인데, 보류 좌석은 `run_boot` 이 **관측만 하고 건너뛰므로**(U-10) 그 기회가
    /// 오지 않는다. 사람이 화면에서 관문을 통과시켜도 표식만 남으면 좌석은 영구 미충족이고
    /// 그것이 곧 부트 라이브락(A1)이다. 만료가 그 라이브락의 **상한**이다.
    ///
    /// 만료를 **여기서** 거는 이유: 이 함수가 축의 유일한 직렬화 지점이므로, Rust·python·
    /// topology 세 소비자가 판정을 각자 구현하지 않고도 **동시에** 같은 사실을 본다
    /// (소비 측에 나이 계산을 넣으면 그 순간 3벌 사본이고, 한 벌만 고쳐지면 축이 갈린다).
    /// 만료의 귀결은 "축이 없던 것처럼 = 정확히 오늘의 동작"이라 새 위험을 만들지 않는다.
    /// ★★(M2 · 2026-08-24) **만료는 침묵 복귀가 아니라 별도 사유**다.
    ///
    /// 종전 구현은 만료 표식을 `filter` 로 떨어뜨려 **null** 을 냈다(= 축이 없던 것처럼).
    /// 그 귀결이 실측으로 확인된 결함이다: 좌석 등급이 `alive_presumed` 로 떨어지고
    /// `javis_orchestra.py check` 가 그것을 **충족으로 세어 exit 0 = READY** 를 낸다 —
    /// 절대지침이 한 번도 주입되지 않은 좌석이 30분 뒤 초록으로 집계된다(R1 의 타이머 재발).
    ///
    /// 이제 만료는 `gate` 라벨만 [`cys::GATE_PENDING_STALE_GATE`] 로 바꾼다. wire 술어
    /// (`gate_pending_from_wire` = "object 인가")는 그대로 참이라 소비부는 계속 **미충족**으로
    /// 읽고, 진단은 "오래된 보류(사람 조치가 30분 넘게 없었다)" 를 구별할 수 있다.
    /// `since`·`evidence` 는 **원본을 보존**한다(언제부터 갇혔는지가 진단의 본체다).
    ///
    /// 라이브락 상한을 잃지 않는가? — 잃지 않는다. 해소의 **능동 경로**가 M2 에서 생겼다:
    /// `cys boot` 이 스폰 0 의 재관측(`cys.rs::gate_pending_reobserve`)으로 관문 통과를
    /// 확인하면 `clear_gate_pending` 이 표식을 지운다. TTL 이 침묵으로 풀어 줄 이유가 없다.
    ///
    /// 롤백 킬스위치(`CYS_GATE_PENDING=0`)는 종전대로 **여기 한 곳에서** 축을 통째로 null 로
    /// 만든다 — 만료 라벨링도 그 아래에 있다.
    pub fn gate_pending_wire(&self) -> serde_json::Value {
        if !cys::gate_pending_axis_enabled() {
            return serde_json::Value::Null;
        }
        let now = now_epoch();
        self.gate_pending
            .lock()
            .unwrap()
            .as_ref()
            .map(|g| {
                if cys::gate_pending_fresh(g.since, now, cys::GATE_PENDING_TTL_SECS) {
                    g.clone()
                } else {
                    GatePending {
                        gate: cys::GATE_PENDING_STALE_GATE.to_string(),
                        ..g.clone()
                    }
                }
            })
            .and_then(|g| serde_json::to_value(&g).ok())
            .unwrap_or(serde_json::Value::Null)
    }
}

pub struct HealthRule {
    pub name: String,
    pub regex: Regex,
    /// T4-17 조치 바인딩: None=alert만(기본) / Some("pause-queue")=queued 배달 일시정지
    pub action: Option<String>,
    /// 조치 발동에 필요한 60초 창 내 연속 매칭 횟수 (오탐의 사고화 방지 게이트)
    pub threshold: u32,
    /// pause-queue 지속 시간
    pub pause_secs: u64,
}

/// T5-6 strand-2 오염 격리 — 비정상 종료한 자식 프로세스의 재사용 가능성 2분 분류.
/// Exporter 교훈(penpot exporter/core.md:16 "on error the browser is destroyed instead of
/// reused")의 클린룸 등가 — 계약만 차용, Playwright/Redis 엔진 미차용. 1-byte enum
/// (severity.rs RECOVERABLE/CRITICAL 정신). 기본 Reusable, 비정상 종료 시 Poisoned로 마킹해
/// 재사용 후보 조회에서 영구 배제한다(획득시점 RAII 신설 안 함 — 기존 sweep 모델 존중).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")] // -> "reusable" / "poisoned"
pub enum ProcessHealth {
    #[default]
    Reusable,
    Poisoned,
}

#[derive(Clone, Debug)]
pub struct LedgerEntry {
    pub pid: u32,
    pub pgid: i32,
    pub cmd: String,
    pub surface_id: Option<u64>,
    pub scoped: bool,
    pub registered_at: f64,
    /// T4-4/T6-P3 능력 가드: 이 원장 항목(스코프 프로세스)에 부여된 권한 집합.
    /// launch-agent/claim-role 시점의 surface 역할에서 도출(deny-by-default·write⊇read 정규화).
    /// 기존 필드 불변 — 순수 additive. None=원장에 caps 미기록(레거시 등록·외부 RPC).
    pub caps: Option<crate::caps::Caps>,
    /// T5-6 strand-2 오염 격리: 기본 Reusable, 비정상 종료(크래시·재시작 소진·auth 차단) 감지
    /// 시 Poisoned로 마킹 → `is_reusable`이 false를 돌려 재사용 풀에서 배제. 순수 additive.
    pub health: ProcessHealth,
}

/// T5-6 strand-2 재사용 후보 판정 단일 술어(순수함수 — 테스트 핀 가능, 부작용0).
/// Poisoned 원장 항목은 어떤 재사용 풀에도 돌아가지 않는다. 현 코드베이스는 풀-재사용이
/// 아니라 sweep-회수 모델이라 비-테스트 호출자가 아직 없다(풀 도입 시 이 술어가 게이트).
/// poison-no-reuse 계약을 `is_reusable_excludes_poisoned` 테스트가 박제한다.
#[allow(dead_code)]
pub fn is_reusable(entry: &LedgerEntry) -> bool {
    matches!(entry.health, ProcessHealth::Reusable)
}

/// T1-1 에이전트 자기보고 상태 — 화면 파싱 없이 에이전트가 `cys set-status`로 직접 신고.
/// 신뢰 등급 '참고'(자기신고 — 검증은 attest·기계 게이트의 몫).
#[derive(Clone, Debug, serde::Serialize)]
pub struct AgentStatus {
    pub state: String, // working | waiting | blocked | done
    pub context_pct: Option<u8>,
    pub task: Option<String>,
    pub updated_at: f64,
}

/// ⑪ pack-reinject 추적 마커: 한 surface에 마지막으로 주입된 팩 버전·합성 디렉티브 해시.
/// pack-update/reinject 컨트롤러가 노드 주입 성공 직후 `reinject.mark` RPC로만 갱신한다
/// (단일 write path — status.set 자기보고 경로로는 갱신 불가). topology에 영속되어 cysd
/// 재기동·노드 복원 후에도 생존 → 같은 버전 일괄 재주입(토큰 폭증·컨텍스트 파괴)을 차단한다.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PackReinject {
    pub pack_version: String,
    pub directive_hash: String,
}

/// 승인 Feed 항목: 워커(에이전트)의 승인 요청을 한 곳에 모은다.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FeedItem {
    pub request_id: String,
    pub kind: String, // permission | question | notification
    pub title: String,
    pub body: String,
    pub surface_id: Option<u64>,
    pub status: String, // pending | resolved | timeout
    pub decision: Option<String>,
    pub created_at: f64,
    pub resolved_at: Option<f64>,
    /// 승인 tier(§2.4-3 S8): "a"|"b"|"c"|"d". None=무태그=D 취급(fail-closed) — 채널 미러는
    /// tier≤C(a|b|c)만 허용된다. serde default로 구(舊) 영속 라인(tier 미포함)과 하위호환.
    #[serde(default)]
    pub tier: Option<String>,
    /// 발행자 커널 peer pid(§3.2 표면정책). feed.reply의 caller_pid와 같으면 자기승인이라
    /// 거부한다(요청한 자가 스스로 승인 불가). None=발행 pid 미상(예: 구 영속 라인)이면
    /// 자기승인 판정을 적용하지 않는다(정보 없음 → 차단 근거 없음). serde default로 하위호환.
    #[serde(default)]
    pub publisher_pid: Option<u32>,
    /// 발행자 프로세스 그룹 id(M4 pgid 격상). feed.reply의 caller pgid와 같으면 자기승인으로 본다
    /// — push/reply가 별개 CLI 프로세스라도 같은 노드면 그룹이 같아 pid 단독보다 실효적이다.
    /// None=미상(구 영속 라인·windows·해소 실패)이면 이 경로로는 차단하지 않는다. serde default 하위호환.
    #[serde(default)]
    pub publisher_pgid: Option<u32>,
    /// 발행자 소속 surface(resolve_caller_surface·start-time 검증). feed.reply의 caller surface와
    /// 같으면 pgid가 달라도 자기승인이다(setsid/detached로 새 pid·pgid를 만들어도 surface 귀속은
    /// 유지되므로 pgid 탈출을 fail-closed로 막는다·MED-2 감사). None=미상(구 영속 라인·데몬 발행).
    /// 인메모리 Vec이라 마이그레이션 불요. serde default 하위호환.
    #[serde(default)]
    pub publisher_surface: Option<u64>,
    /// W3.1 서버측 위험 파생 태그("auto"|"high"|"human"). cysd가 title·body에서 파생한다
    /// (발행자 tier/kind 자기신고 무관). None=구 영속 라인·파생 전. serde default 하위호환.
    #[serde(default)]
    pub risk_class: Option<String>,
    /// W3.2 이 항목이 CEO 자동결재 경로로 배달됐는가(flag ON + risk=auto). UI가 CC 전환 유예
    /// 연장(90초) 판단에 쓴다. serde default 하위호환(구 라인·비대상=false).
    #[serde(default)]
    pub auto_route: bool,
    /// W4-A(결함7 무명 해소 봉인): 해소 주체 각인 — 결재(allow/deny)를 한 caller의 pane 귀속
    /// surface. None=미해소·구 영속 라인·데몬 내부 해소(stale-clear)·채널 미러·GUI operator
    /// token 해소(surface 비귀속 — resolver_pid만 남는다·사실 그대로). Some은 feed.reply 단일
    /// 해소 경로(resolve_feed_item_audited)에서만 각인된다. serde default 하위호환.
    /// ⚠하위호환의 정직한 한계: 구 바이너리로 롤백하면 기동 compaction(Daemon::new의 자기
    /// 구조체 기준 재직렬화 전면 재작성)이 이 두 필드를 feed.jsonl 전 라인에서 **물리 소거**한다
    /// (재업그레이드해도 복구 불가). 감사 이력은 approval_audit.jsonl append 라인에만 잔존 —
    /// 배포 노트 명기 사항(W4-A MAJOR).
    #[serde(default)]
    pub resolver_surface: Option<u64>,
    /// W4-A: 해소 caller의 커널 peer pid(자기신고 아님). None 의미는 resolver_surface와 동일하되
    /// GUI operator token 경유 해소는 pid만 Some(surface는 None)일 수 있다.
    #[serde(default)]
    pub resolver_pid: Option<u32>,
}

pub struct Config {
    /// PTY에 보장할 로케일 (GUI 기동 데몬은 LANG 미상속 → 한글 입력 깨짐 방지)
    pub lang: String,
    pub load_high_threshold: f64,
    pub proc_count_threshold: usize,
    /// 불투명 명령의 중복 임계 — **한 surface 안**에서 동일 cmdline 이 몇 개면 중복인가(기본 3).
    pub duplicate_threshold: usize,
    /// ★T3-G2 종단점(동일 포트·유닉스 소켓) 중복 임계 — 같은 종단점을 몇이 점유하면 진짜 충돌인가.
    /// 오너 계약 "동일 서버 2개+ 즉시 정리"에 맞춰 기본 2(`CYS_DUP_ENDPOINT_THRESHOLD`). 0=비활성.
    pub duplicate_endpoint_threshold: usize,
    pub auto_kill_duplicates: bool,
    pub idle_seconds: u64,
    /// (E-a) 동시 살아있는 worker-* 한도. 0=무제한(하위호환 escape hatch).
    pub max_active_workers: usize,
    /// W3 CEO 자동결재 라우팅 게이트. 기본 OFF(미설정) — 현행 동작 100% 보존(C-4 부트스트랩
    /// 안전). ON일 때만 risk=auto 항목을 CEO 좌석으로 즉시 배달한다. `CYS_APPROVE_AUTO_ROUTE=1`.
    pub approve_auto_route: bool,
}

impl Config {
    pub fn from_env() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as f64)
            .unwrap_or(8.0);
        Config {
            lang: detect_lang(),
            load_high_threshold: env_f64("CYS_LOAD_THRESHOLD", cores * 2.0),
            proc_count_threshold: env_f64("CYS_PROC_THRESHOLD", 50.0) as usize,
            duplicate_threshold: env_f64("CYS_DUP_THRESHOLD", 3.0) as usize,
            duplicate_endpoint_threshold: env_f64("CYS_DUP_ENDPOINT_THRESHOLD", 2.0) as usize,
            auto_kill_duplicates: cys::env_compat("CYS_AUTOKILL_DUP")
                .map(|v| v == "1")
                .unwrap_or(false),
            idle_seconds: env_f64("CYS_IDLE_SECONDS", 300.0) as u64,
            max_active_workers: env_f64("CYS_MAX_ACTIVE_WORKERS", 8.0) as usize,
            // 미설정=OFF(fail-safe). "1"만 ON — 그 외 값·부재는 현행 동작 보존.
            approve_auto_route: cys::env_compat("CYS_APPROVE_AUTO_ROUTE")
                .map(|v| v == "1")
                .unwrap_or(false),
        }
    }
}

/// 계정 dir 을 **실제로 정하는** 호출자 env 키 — 이 둘 중 하나라도 데몬 해소값과 다르면
/// "기록 = 실제 실행"이 아니다.
///   · `CLAUDE_CONFIG_DIR` — claude 가 직접 읽는 값.
///   · `CYS_ACCOUNT_DIR`  — [`cys::resolve_claude_config_dir`] 의 **1순위**이고, agents.json 의
///     `${CYS_ACCOUNT_DIR:-…}` 가 그 값으로 전개돼 `CLAUDE_CONFIG_DIR` 이 된다.
const ACCOUNT_DIR_ENV_KEYS: [&str; 2] = ["CLAUDE_CONFIG_DIR", "CYS_ACCOUNT_DIR"];

/// 기본 계정 dir 의 **뿌리**를 갈아끼우는 키 — `resolve_claude_config_dir()` 의 폴백은
/// `home_dir()/.cys/claude` 이고, agents.json 의 `${CYS_ACCOUNT_DIR:-$HOME/.cys/claude}` 도
/// 좌석 셸의 `$HOME` 으로 전개된다. 위 두 키가 없어도 이 키 하나로 계정이 갈릴 수 있다.
const HOME_ENV_KEYS: [&str; 2] = ["HOME", "USERPROFILE"];

/// 호출자 env 오버레이가 **계정 dir 을 갈아끼우지 않았는가** — `Surface.config_dir_trusted` 의 판정.
///
/// ★(0.14.31 · 독립 재유도 · codex blocking #2) 종전 판은 `k == "CLAUDE_CONFIG_DIR"` **정확
/// 일치** 하나만 보고, 없으면 신뢰했다. 그 판정은 두 방향으로 뚫린다:
///   ⓐ **다른 키** — `CYS_ACCOUNT_DIR` 은 검사 대상이 아닌데 계정 dir 해소의 1순위다.
///      `surface.create` 는 호출자 env 에서 `CYS_SEAT_TOKEN` 하나만 거르고, 이 함수의 호출부는
///      데몬이 넣은 `CYS_ACCOUNT_DIR` **뒤에** 호출자 env 를 덮어쓴다 → 기록은 데몬 계정 A,
///      실제 실행은 B 인 좌석이 `config_dir_trusted=true` 로 남는다. reclaim 은 그 좌석을 A 의
///      신뢰된 호출자로 인정한다(부서 계정 경계의 조용한 면제).
///   ⓑ **대소문자** — Windows 의 env 생성기가 키를 소문자로 접는다
///      (`vendor/portable-pty/src/cmdbuilder.rs` `EnvEntry::map_key`). 그 플랫폼에서
///      `claude_config_dir` 는 곧 `CLAUDE_CONFIG_DIR` 인데 정확 일치 검사에는 걸리지 않는다.
///
/// 그래서 ① 두 키를 **모두** 보고 ② 비교는 **모든 호스트에서 ASCII 대소문자 무시**하며
/// (unix 에서 비용 0 이고, 소문자 키를 정당하게 쓰는 호출 경로는 이 저장소에 없다)
/// ③ 같은 키가 여러 표기로 오면 **그 전부가** 데몬 해소값과 같아야 한다.
///
/// ★③ 을 "마지막 값 승"으로 두면 안 된다(codex 설계비평 #6): unix 의 builder 는 대소문자를
/// 접지 않으므로 `CLAUDE_CONFIG_DIR=/foreign` 뒤에 `claude_config_dir=/trusted` 를 얹으면
/// **검사만 통과하고 실행 환경에서는 `/foreign` 이 이긴다**. 어느 호스트의 접기 규칙을
/// 흉내내든 그 규칙과 어긋나는 순간 우회가 생기므로, 표기가 무엇이든 **하나라도 다르면
/// 거짓**으로 접는다(과잉 차단은 무결합 = 안전 방향이다).
/// 그리고 계정 dir 의 **뿌리**인 홈(`HOME`·`USERPROFILE`)도 같은 규율로 본다 — 두 키가 없어도
/// `$HOME/.cys/claude` 전개가 달라지면 실제 계정이 갈린다(codex 설계비평 #7).
/// 값이 데몬 값과 다르면 — 빈 문자열(=미설정 취급으로 기본값에 떨어지는 신고)이라도 —
/// 표식을 세우지 않는다. 모르면 서지 않는 것이 이 표식의 계약이다(fail-closed).
pub fn caller_env_keeps_config_dir(env: &[(String, String)], daemon_resolved: &str) -> bool {
    env.iter().all(|(k, v)| {
        if ACCOUNT_DIR_ENV_KEYS.iter().any(|key| k.eq_ignore_ascii_case(key)) {
            // 값이 데몬 해소값과 같을 때만 통과한다. 빈 문자열(=미설정 취급으로 기본값에
            // 떨어지는 신고)도 '같지 않으면 거짓'이다 — 그 신고가 정말 무해한지는 좌석의
            // 실행 환경 전체를 봐야 알 수 있고, 여기서 우리는 그것을 모른다(fail-closed).
            return v == daemon_resolved;
        }
        if let Some(key) = HOME_ENV_KEYS.iter().find(|key| k.eq_ignore_ascii_case(key)) {
            // 홈은 **데몬 자신의 값**과 대조한다(계정 dir 이 아니라 그 뿌리다).
            return std::env::var(key).ok().as_deref() == Some(v.as_str());
        }
        true
    })
}

/// LANG 결정: 데몬 env → (macOS) 시스템 사용자 로케일 → en_US.UTF-8.
/// UTF-8 로케일이기만 하면 한글 입출력이 정상 동작한다.
fn detect_lang() -> String {
    if let Ok(l) = std::env::var("LANG") {
        if !l.is_empty() && l.to_uppercase().contains("UTF") {
            return l;
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
        {
            let loc = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !loc.is_empty() {
                return macos_valid_utf8_locale(&loc);
            }
        }
    }
    "en_US.UTF-8".into()
}

/// macOS: `locale -a` 가 보고하는 설치된 로케일 목록(실패 시 빈 Vec → 폴백 경로).
#[cfg(target_os = "macos")]
fn installed_utf8_locales() -> Vec<String> {
    std::process::Command::new("locale")
        .arg("-a")
        .output()
        .ok()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// AppleLocale → 실제로 설치된 UTF-8 로케일. 설치 목록을 조회해 normalize_locale에 위임한다.
#[cfg(target_os = "macos")]
fn macos_valid_utf8_locale(apple_locale: &str) -> String {
    normalize_locale(apple_locale, &installed_utf8_locales())
}

/// AppleLocale(비표준 스크립트 서브태그·키워드 포함 가능)를 설치된 UTF-8 로케일로 정규화한다.
/// 예: ko_Kore_KR → ko_KR.UTF-8, zh_Hans_CN → zh_CN.UTF-8. 설치 목록을 인자로 받아 순수·테스트 가능.
/// 절대 "C"/"POSIX"/미설치 로케일을 반환하지 않는다 — 실패해도 항상 설치 보장된 en_US.UTF-8.
#[cfg(target_os = "macos")]
fn normalize_locale(apple_locale: &str, installed: &[String]) -> String {
    // '@' 이후 키워드(calendar=gregorian 등) 제거
    let base = apple_locale.split('@').next().unwrap_or("").trim();
    // 소문자화 + '-','_' 제거 → UTF-8==utf8==UTF8 동치 비교
    let norm = |s: &str| s.to_lowercase().replace(['-', '_'], "");
    let is_installed = |cand: &str| installed.iter().any(|i| norm(i) == norm(cand));

    // 1) 직접: ko_KR → ko_KR.UTF-8
    let direct = format!("{base}.UTF-8");
    if is_installed(&direct) {
        return direct;
    }

    // 2) 스크립트/변형 서브태그 제거: 첫 토큰=언어, 마지막=지역, 중간은 버림
    let parts: Vec<&str> = base.split('_').filter(|t| !t.is_empty()).collect();
    if parts.len() >= 3 {
        let cand = format!("{}_{}.UTF-8", parts[0], parts[parts.len() - 1]);
        if is_installed(&cand) {
            return cand;
        }
    }

    // 3) 언어만으로: "{lang}_"로 시작하고 UTF-8인 첫 설치 로케일
    if let Some(lang) = parts.first() {
        let prefix = format!("{lang}_");
        if let Some(hit) = installed
            .iter()
            .find(|i| i.starts_with(&prefix) && norm(i).contains("utf8"))
        {
            return hit.clone();
        }
    }

    // 4) 최종 폴백: macOS에 항상 설치된 en_US.UTF-8 (절대 C/POSIX 아님)
    "en_US.UTF-8".to_string()
}

#[cfg(all(test, target_os = "macos"))]
mod locale_tests {
    use super::normalize_locale;

    // 가짜 설치 목록: 폴백이 "C"/"POSIX"를 잘못 고르지 않음을 증명하려 일부러 포함한다.
    fn installed() -> Vec<String> {
        ["C", "POSIX", "ko_KR.UTF-8", "en_US.UTF-8", "zh_CN.UTF-8", "ja_JP.UTF-8"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn direct_match_ko_kr() {
        assert_eq!(normalize_locale("ko_KR", &installed()), "ko_KR.UTF-8");
    }

    #[test]
    fn strips_script_subtag_ko_kore_kr() {
        // 핵심 버그: 비표준 스크립트 서브태그 Kore 제거 → 설치된 ko_KR.UTF-8
        assert_eq!(normalize_locale("ko_Kore_KR", &installed()), "ko_KR.UTF-8");
    }

    #[test]
    fn strips_script_subtag_zh_hans_cn() {
        assert_eq!(normalize_locale("zh_Hans_CN", &installed()), "zh_CN.UTF-8");
    }

    #[test]
    fn strips_keyword_after_at() {
        assert_eq!(
            normalize_locale("ko_KR@calendar=gregorian", &installed()),
            "ko_KR.UTF-8"
        );
    }

    #[test]
    fn language_only_falls_to_region() {
        // ko(언어만) → "ko_"로 시작하는 첫 UTF-8 로케일
        assert_eq!(normalize_locale("ko", &installed()), "ko_KR.UTF-8");
    }

    #[test]
    fn unknown_locale_falls_back_to_en_us() {
        // 완전 미지 → en_US.UTF-8 (절대 C/POSIX 아님)
        assert_eq!(normalize_locale("xx_Yyyy_ZZ", &installed()), "en_US.UTF-8");
    }

    #[test]
    fn empty_installed_still_en_us_never_c() {
        // 설치 목록이 비어도(=locale -a 실패) 절대 C가 아니라 en_US.UTF-8
        assert_eq!(normalize_locale("ko_KR", &[]), "en_US.UTF-8");
    }

    #[test]
    fn script_subtag_region_missing_falls_to_language() {
        // 3-part인데 지역 재구성(zh_HK)이 미설치 → 분기2 미스 → 분기3 언어폴백(zh_ 첫 UTF-8)
        assert_eq!(normalize_locale("zh_Hant_HK", &installed()), "zh_CN.UTF-8");
    }

    #[test]
    fn two_part_unknown_region_falls_to_language() {
        // 2-part(분기2 SKIP)인데 direct(ko_KP.UTF-8) 미설치 → 분기3 언어폴백(ko_ 첫 UTF-8)
        assert_eq!(normalize_locale("ko_KP", &installed()), "ko_KR.UTF-8");
    }
}

/// CYS_* 우선, 구 JAVIS_*/AITERM_* 폴백 — README가 약속한 CYS_* 이름이 실제로 동작하게 한다
fn env_f64(key: &str, default: f64) -> f64 {
    cys::env_compat(key)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// T1-3 발신자 해석 캐시 항목. (P0-2에서 3-튜플 → 명명 구조체 전환 — QueueEntry 관례와 동형:
/// 필드가 늘 때 컴파일러가 전 접점의 누락을 강제 검출한다.)
/// · `sid`: 해석된 소속 surface — None = 음성(어느 pane에도 귀속 안 됨 → ACL상 external 계열).
/// · `ts`: 해석 시각(epoch초) — 60초 TTL의 기준(양성·음성 공통, 종전과 동일).
/// · `start_time`: peer start_time — pid 재사용 식별자. 같은 pid라도 incarnation이 다르면
///   재해석한다. None = 합성 주입(테스트)·조회 실패 — 캐시를 신뢰한다.
/// · `gen`: 각인 세대(P0-2 음성 세대 무효화) — resolve_caller_surface가 pid_to_sid 스냅샷
///   **이전**에 1회 캡처한 `daemon.caller_gen` 값(삽입 시점 재판독 금지 — TOCTOU 계약).
///   음성 항목은 각인 세대 ≠ 현재 세대이면 TTL 잔여와 무관하게 재해석된다 — surface 등록·
///   claim 성공이 세대를 올리므로 '등록 직후 음성 60s 고착' 레이스가 세대 단위로 끊긴다.
///   양성 항목은 세대를 보지 않는다(sid 매핑의 정합은 start_time 가드가 지킨다).
#[derive(Clone, Copy, Debug)]
pub struct CallerCacheEntry {
    pub sid: Option<u64>,
    pub ts: f64,
    pub start_time: Option<u64>,
    pub gen: u64,
}

impl CallerCacheEntry {
    /// 유일 생성자 — 필드 순서 = (sid, ts, start_time, gen). 구 3-튜플 리터럴의 기계 치환처.
    pub fn new(sid: Option<u64>, ts: f64, start_time: Option<u64>, gen: u64) -> Self {
        Self {
            sid,
            ts,
            start_time,
            gen,
        }
    }
}

/// ★(P1) 좌석 토큰의 **세대 접두** — 데몬 인스턴스 1개를 가리키는 판별자.
///
/// `{started_at:x}-{pid:x}`. ★pid 를 넣은 이유(R2 적대검증 note · 2026-08-26): 종전 접두는
/// **epoch 초 하나**였다. base 데몬과 부서 데몬은 앱 기동·`cys boot` 에서 **같은 초에** 뜨는
/// 일이 드물지 않고, 그때 A 가 발급한 토큰이 B 에게 '동세대'로 보인다 — 스큐 안전용으로
/// 설계한 ⓑ(전세대=조용한 부재 취급 폴백) 탈출구가 사라지고 ⓒ 의 시끄러운 rc6 이 나간다
/// (= 이 캠페인이 없애려던 바로 그 계급). pid 는 같은 순간 살아있는 두 프로세스를 반드시
/// 가르므로 '남의 데몬 토큰' 은 항상 전세대로 접히고, 동세대 기각은 **진짜 같은 데몬 안의
/// env 오염**에만 남는다. mint 와 판독이 같은 프로세스(데몬)에서만 일어나므로 pid 를 인자로
/// 나르지 않고 여기서 직접 읽는다(호출 계약 무변).
fn seat_token_generation(started_at: f64) -> String {
    format!("{:x}-{:x}", started_at as u64, std::process::id())
}

/// ★(P1) 좌석 토큰 mint — `"{세대 접두}.{128bit 난수 hex}"`(§seat_token_generation).
/// · 세대 각인: 큐 id `"q{started_at:x}.{seq}"` 선례(§QueueEntry)와 동형 — 전세대(데몬 재시작
///   이전) 토큰은 접두 불일치로 **결정론** 판별돼 claim 측이 부재 취급(체인 폴백)한다.
/// · 난수원: channels::random_token_hex(CSPRNG·실패 시 hard-fail — 예측가능 폴백 금지)를
///   재사용(중복 구현 금지)하고 앞 32 hex(=128bit)만 쓴다.
/// · 실패(Err)의 소비 계약: 호출자(create_surface_with_env)는 **무토큰 스폰 + 경고**로
///   강등한다(operator_token 선례) — 스폰 중단으로 설계하면 전 좌석 생성 사망 벡터(치명위험 ④).
pub fn mint_seat_token(started_at: f64) -> Result<String, String> {
    let tok = crate::channels::random_token_hex()?;
    Ok(format!("{}.{}", seat_token_generation(started_at), &tok[..32]))
}

/// ★(P1) 좌석 토큰 상수시간 비교 — 길이 불일치 즉시 false(길이는 비밀이 아님), 내용 비교는
/// XOR 누적으로 조기 종료 없이 수행한다. 평문 보관·평문 대조로 충분한 근거: 채널 토큰이
/// sha256 해시를 쓰는 이유는 SQLite **영속** 때문이고 이 토큰은 무영속(인메모리+env 한정)이다.
pub fn seat_token_ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// ★(P1) 토큰 세대 판독 — 접두(`.` 이전)가 현 데몬 인스턴스(§seat_token_generation)와 같은가.
/// claim 측 불일치 의미론(오너 결정 ⑭B + 절충)의 분기 재료: 불일치 + **동세대** = 시끄러운
/// 기각(token_mismatch — env 오염·타 surface 토큰 복사 의심), 불일치 + 전세대/형식 불명 =
/// 부재 취급(체인 폴백 — 구버전 훅·래퍼가 남긴 stale env 의 최빈 사례를 조용히 흡수).
/// 접두에 pid 가 들어간 근거는 §seat_token_generation(같은 초에 뜬 두 데몬의 오분류 봉인).
pub fn seat_token_same_generation(token: &str, started_at: f64) -> bool {
    token.split('.').next() == Some(seat_token_generation(started_at).as_str())
}

/// 워커 인스턴스 dedup: 복수 워커가 같은 역할명(→같은 todo 파일)을 공유하지 않도록,
/// "worker" 요청에 충돌 없는 고유 역할명(worker, worker-2, worker-3 …)을 배정한다.
/// 슬롯은 roles에 없거나 점유자가 죽은(없거나 exited) 경우 '빈' 것으로 본다 →
/// 단일 워커가 재시작하면 죽은 'worker' 슬롯을 재사용해 같은 todo 파일을 이어간다(이력 보존).
/// 비-worker 역할(master/cso/reviewer-*)은 그대로 반환 — 단일·latest-wins 유지.
/// 호출자는 surfaces·roles 락을 surfaces→roles 순서로 보유한 상태여야 한다(데드락 회피).
pub fn dedup_worker_role(
    requested: &str,
    roles: &HashMap<String, u64>,
    is_alive: impl Fn(u64) -> bool,
    my_id: u64,
) -> String {
    if requested != "worker" {
        return requested.to_string();
    }
    let mut n: u32 = 1;
    loop {
        let name = if n == 1 {
            "worker".to_string()
        } else {
            format!("worker-{n}")
        };
        match roles.get(&name) {
            None => return name,                        // 미점유 → 사용
            Some(&h) if h == my_id => return name,       // 이미 내 것(재진입)
            Some(&h) if !is_alive(h) => return name,     // 죽은 슬롯 재사용(재시작 연속성)
            Some(_) => {}                                // 살아있는 점유 → 다음 번호
        }
        n += 1;
    }
}

/// (E-b) 살아있는 worker-* 역할 개수. 호출자는 surfaces·roles 락을 surfaces→roles 순서로
/// 보유한 상태여야 한다(데드락 회피 — dedup_worker_role과 동일 계약). 순수 함수(락 비보유).
pub fn live_worker_count(roles: &HashMap<String, u64>, is_alive: impl Fn(u64) -> bool) -> usize {
    roles
        .iter()
        .filter(|(name, _)| *name == "worker" || name.starts_with("worker-"))
        .filter(|(_, &h)| is_alive(h))
        .count()
}

/// ★G5-④(W5-A) DSR 응답 송신 유계 대기 한도 — reader 스레드가 write 채널(128) 포화 시
/// 이만큼만 재시도 후 드롭한다(무한 블로킹 = 배수 정지 금지 계약 위반 · 즉시 드롭 = 고부하
/// ConPTY 스톨 재현 조건). 250ms 는 ConPTY 핸드셰이크 상시 경로가 아닌 드문 이벤트에만 지불.
pub const DSR_SEND_DEADLINE: std::time::Duration = std::time::Duration::from_millis(250);
/// 유계 대기 재시도 슬라이스 — deadline 안에서 이 간격으로 try_send 를 반복한다.
const DSR_SEND_RETRY_SLICE: std::time::Duration = std::time::Duration::from_millis(10);

/// ★G5-④(W5-A) 청크 내 DSR(CPR) 질의 수 + 다음 carry 꼬리 — 순수 함수(경계 분할·다중 질의
/// 핀 테스트 대상). `tail`(직전 청크 꼬리 최대 3바이트)과 `chunk` 를 이어붙인 창에서
/// `\x1b[6n` 매치 수를 세고, 다음 청크로 넘길 꼬리(마지막 3바이트)를 함께 반환한다.
///
/// 이중 계상 없음 증명: 완성 매치(4바이트)는 3바이트 꼬리 안에 온전히 들어갈 수 없으므로,
/// 직전 청크에서 이미 센 매치가 다음 창에서 다시 세어지는 경로는 구조적으로 없다.
/// 종전 bool(`needs_dsr`) 판정은 한 청크에 질의가 N개 와도 응답을 1건만 보내 나머지 N-1건을
/// 침묵 누락시켰다(ConPTY 가 미응답 질의를 기다리며 펌프 정지) — 질의 수만큼 응답한다.
pub fn count_dsr_queries(tail: &[u8], chunk: &[u8]) -> (usize, Vec<u8>) {
    let mut probe = tail.to_vec();
    probe.extend_from_slice(chunk);
    let count = probe.windows(4).filter(|w| *w == b"\x1b[6n").count();
    let new_tail = probe[probe.len().saturating_sub(3)..].to_vec();
    (count, new_tail)
}

/// Ghost g3 (frozen design: "count committed text/edit effects, not successful RPC scheduling"): the bytes of plain `send_text`
/// writes that are admitted to the pane writer but not yet written. They are NOT in `pending_input_bytes`/`human` (those change
/// only after the native write), so every decider that may type onto, submit or erase a line reads [`Surface::pending_view`] =
/// settled + in flight. Updated only through [`InFlightToken`].
#[derive(Debug, Default)]
pub(crate) struct InFlightCounters {
    bytes: AtomicU64,
    human: AtomicU64,
    /// Ghost FIX2: how many of these writes can still leave a paste envelope open, or a marker half-read, when they settle
    /// ([`crate::governance::write_can_leave_paste_open`]). Read by [`Surface::paste_may_open_in_flight`].
    paste_open: AtomicU64,
    /// Ghost FIX2 B: how many counted requests (plain writes and handed keys) are in flight, whatever their byte share. Read by
    /// [`Surface::counted_writes_in_flight`].
    writes: AtomicU64,
}

/// Ghost g3: [`Surface::pending_view`] - what a decider reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PendingView {
    /// Settled `pending_input_bytes` + in-flight bytes.
    pub count: u64,
    /// Settled human share clamped to the settled count (as the gates read it) + in-flight human bytes.
    pub human: u64,
    /// Settled human share as stored (unclamped, for the readers that read it raw) + in-flight human bytes.
    pub human_raw: u64,
    /// Bytes admitted to the writer and not yet written (0 = no plain write in flight).
    pub in_flight: u64,
}

/// One admitted write's share of [`InFlightCounters`]. Created BEFORE the request is offered to the writer (inside `input_gate`),
/// so no drop can precede the increment. Dropping it takes the share back with atomics only and no lock: a refused admission
/// drops it on a thread that holds `input_gate`; a written request drops it inside its settlement (after the charge, under the
/// gate); a request the writer discards unwritten (delivery closed, release frame, writer exit) drops it with nothing charged.
pub(crate) struct InFlightToken {
    counters: Arc<InFlightCounters>,
    bytes: u64,
    human: u64,
    paste_open: u64,
    writes: u64,
}

impl Drop for InFlightToken {
    fn drop(&mut self) {
        for (cell, n) in [
            (&self.counters.bytes, self.bytes),
            (&self.counters.human, self.human),
            (&self.counters.paste_open, self.paste_open),
            (&self.counters.writes, self.writes),
        ] {
            let _ = cell.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| Some(v.saturating_sub(n)));
        }
    }
}

/// What the pane writer did with a counted plain write (Ghost g3): the settlement charges exactly the accepted prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CountedReceipt {
    /// Every byte accepted and flushed.
    Written,
    /// The first write failed: no byte reached the pane.
    Refused,
    /// A known prefix was accepted, then the write failed.
    Partial { accepted: usize },
    /// A prefix was accepted and the outcome after it is unknown (the writer panicked, or the flush failed).
    Unknown { accepted: usize },
}

impl CountedReceipt {
    pub(crate) fn accepted(self, len: usize) -> usize {
        match self {
            Self::Written => len,
            Self::Refused => 0,
            Self::Partial { accepted } | Self::Unknown { accepted } => accepted.min(len),
        }
    }
}

/// Write `bytes` and report exactly what was accepted (Ghost g3). A panic inside the native writer is contained as `Unknown`
/// so the writer thread survives (the Agent arm's rule); the returned I/O result keeps the existing error exit of the loop.
fn counted_write<W: Write>(writer: &mut W, bytes: &[u8]) -> (CountedReceipt, std::io::Result<()>) {
    let mut accepted = 0usize;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> std::io::Result<()> {
        while accepted < bytes.len() {
            match writer.write(&bytes[accepted..]) {
                Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
                Ok(n) => accepted += n.min(bytes.len() - accepted),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        writer.flush()
    }));
    match outcome {
        Ok(Ok(())) => (CountedReceipt::Written, Ok(())),
        Ok(Err(e)) if accepted == 0 => (CountedReceipt::Refused, Err(e)),
        Ok(Err(e)) if accepted == bytes.len() => (CountedReceipt::Unknown { accepted }, Err(e)),
        Ok(Err(e)) => (CountedReceipt::Partial { accepted }, Err(e)),
        Err(_) => (CountedReceipt::Unknown { accepted }, Ok(())),
    }
}

/// Ghost g3: a counted plain write - the native write, then its settlement on this (writer) thread with the receipt and the
/// in-flight token. A panic in the settlement is contained so the writer survives (the Agent arm's rule for its settle).
fn write_counted<W: Write>(writer: &mut W, bytes: &[u8], c: crate::writer_gate::CountedWrite) -> std::io::Result<()> {
    let (receipt, result) = counted_write(writer, bytes);
    let crate::writer_gate::CountedWrite { token, settle, .. } = c;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || settle(receipt, token)));
    result
}

/// Ghost g2 (design rev1 prevention: "Terminal-generated control provenance must match the registered producer and current
/// parser state; an arbitrary human paste containing escape bytes cannot masquerade as a trusted reply"). The reply classes
/// that `cys::mousereport::is_pure_terminal_autoreply` recognises, keyed by what makes one of them a REAL reply of this pane's
/// terminal: a query the pane's program printed (one reply per query), or a reporting mode it switched on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TerminalReplyClass {
    Cpr,
    Decxcpr,
    Dsr,
    Da1,
    Da2,
    Da3,
    Xtversion,
    Decrqss,
    Decrpm { dec: bool, mode: u32 },
    Kitty,
    ColorScheme,
    Winops(u8),
    Osc(u8),
    Mouse,
    Focus,
}

/// Per-pane record of the terminal queries the pane's program printed and the reporting modes it holds on, fed by the PTY reader
/// from the program's OUTPUT (`note_output`). The input accounting asks it, per reply-shaped input segment, whether every reply in
/// it answers something this pane asked (`admit`): a query admits one reply (consumed, expires after [`QUERY_REPLY_TTL`]); focus
/// and mouse reports need their mode on; a colour-scheme report needs its query or mode 2031. A segment that is not admitted is
/// counted as input like any other text (the step's ordinary rule). Lock: a leaf - the reader and `apply_pending_input` (under
/// the `pending_input` leaf) take it alone and never take another lock inside it.
#[derive(Debug, Default)]
pub(crate) struct TerminalQueryLedger {
    carry: Vec<u8>,
    outstanding: Vec<(TerminalReplyClass, Instant)>,
    focus: bool,
    mouse_modes: Vec<u32>,
    color_notify: bool,
}

/// A query the pane printed admits its reply for this long (a terminal answers within milliseconds; the bound only stops an
/// unanswered query from admitting a typed look-alike much later).
pub(crate) const QUERY_REPLY_TTL: std::time::Duration = std::time::Duration::from_secs(15);
const QUERY_OUTSTANDING_CAP: usize = 64;
const QUERY_CARRY_CAP: usize = 256;

enum EscScan {
    Incomplete,
    Done(usize, Option<EscEvent>),
}
enum EscEvent {
    Query(TerminalReplyClass),
    Queries(Vec<TerminalReplyClass>),
    Modes(bool, Vec<u32>),
    Reset,
}

fn csi_first_number(params: &[u8]) -> Option<u32> {
    let digits: Vec<u8> = params.iter().copied().take_while(u8::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| std::str::from_utf8(&digits).ok()?.parse().ok()).flatten()
}

/// One output escape sequence starting at `b[0] == ESC`: its length and what it asks or switches, if anything this ledger reads.
fn scan_output_escape(b: &[u8]) -> EscScan {
    use TerminalReplyClass as C;
    let Some(&kind) = b.get(1) else { return EscScan::Incomplete };
    match kind {
        b'[' => {
            let mut i = 2;
            while i < b.len() && (0x30..=0x3f).contains(&b[i]) {
                i += 1;
            }
            let params_end = i;
            while i < b.len() && (0x20..=0x2f).contains(&b[i]) {
                i += 1;
            }
            let Some(&fin) = b.get(i) else {
                return if b.len() > QUERY_CARRY_CAP { EscScan::Done(2, None) } else { EscScan::Incomplete };
            };
            if !(0x40..=0x7e).contains(&fin) {
                return EscScan::Done(2, None);
            }
            let (params, inter) = (&b[2..params_end], &b[params_end..i]);
            let event = match (fin, inter, params) {
                (b'n', b"", b"6") => Some(EscEvent::Query(C::Cpr)),
                (b'n', b"", b"?6") => Some(EscEvent::Query(C::Decxcpr)),
                (b'n', b"", b"5") => Some(EscEvent::Query(C::Dsr)),
                (b'n', b"", b"?996") => Some(EscEvent::Query(C::ColorScheme)),
                (b'c', b"", b"" | b"0") => Some(EscEvent::Query(C::Da1)),
                (b'c', b"", b">" | b">0") => Some(EscEvent::Query(C::Da2)),
                (b'c', b"", b"=" | b"=0") => Some(EscEvent::Query(C::Da3)),
                (b'q', b"", b">" | b">0") => Some(EscEvent::Query(C::Xtversion)),
                (b'u', b"", b"?") => Some(EscEvent::Query(C::Kitty)),
                (b'p', b"$", p) => match p.strip_prefix(b"?") {
                    Some(dec) => csi_first_number(dec).map(|mode| EscEvent::Query(C::Decrpm { dec: true, mode })),
                    None => csi_first_number(p).map(|mode| EscEvent::Query(C::Decrpm { dec: false, mode })),
                },
                (b't', b"", p) => match csi_first_number(p) {
                    Some(14) => Some(EscEvent::Query(C::Winops(4))),
                    Some(16) => Some(EscEvent::Query(C::Winops(6))),
                    Some(18) => Some(EscEvent::Query(C::Winops(8))),
                    _ => None,
                },
                (b'h' | b'l', b"", p) => p.strip_prefix(b"?").map(|list| {
                    let modes = list.split(|&c| c == b';').filter_map(csi_first_number).collect();
                    EscEvent::Modes(fin == b'h', modes)
                }),
                _ => None,
            };
            EscScan::Done(i + 1, event)
        }
        b']' | b'P' => {
            let mut i = 2;
            let end = loop {
                match b.get(i) {
                    None => {
                        return if b.len() > QUERY_CARRY_CAP { EscScan::Done(2, None) } else { EscScan::Incomplete };
                    }
                    Some(0x07) if kind == b']' => break (i, i + 1),
                    Some(0x1b) => match b.get(i + 1) {
                        None => return EscScan::Incomplete,
                        Some(b'\\') => break (i, i + 2),
                        Some(_) => return EscScan::Done(2, None),
                    },
                    Some(_) => i += 1,
                }
            };
            let body = &b[2..end.0];
            let event = if kind == b'P' {
                body.starts_with(b"$q").then_some(EscEvent::Query(C::Decrqss))
            } else {
                let mut items = body.split(|&c| c == b';');
                match items.next().and_then(csi_first_number) {
                    Some(first @ 10..=12) => {
                        let asked: Vec<_> = items
                            .enumerate()
                            .filter(|(_, item)| *item == b"?")
                            .filter_map(|(k, _)| u8::try_from(first as usize + k).ok().filter(|n| *n <= 12))
                            .map(C::Osc)
                            .collect();
                        (!asked.is_empty()).then_some(EscEvent::Queries(asked))
                    }
                    _ => None,
                }
            };
            EscScan::Done(end.1, event)
        }
        b'c' => EscScan::Done(2, Some(EscEvent::Reset)),
        _ => EscScan::Done(1, None),
    }
}

/// The class of ONE reply unit (it starts with ESC; the caller already knows the whole segment is a concatenation of replies
/// `is_pure_terminal_autoreply` recognises). `None` = no class this ledger can admit (the segment then counts).
fn classify_reply_unit(u: &str) -> Option<TerminalReplyClass> {
    use TerminalReplyClass as C;
    if u.starts_with("\x1b[M") || u.starts_with("\x1b[<") {
        return Some(C::Mouse);
    }
    if u == "\x1b[I" || u == "\x1b[O" {
        return Some(C::Focus);
    }
    if let Some(osc) = u.strip_prefix("\x1b]") {
        return match csi_first_number(osc.as_bytes()) {
            Some(n @ 10..=12) => Some(C::Osc(n as u8)),
            _ => None,
        };
    }
    if u.starts_with("\x1bP!|") {
        return Some(C::Da3);
    }
    if u.starts_with("\x1bP>|") {
        return Some(C::Xtversion);
    }
    if u.starts_with("\x1bP0$r") || u.starts_with("\x1bP1$r") {
        return Some(C::Decrqss);
    }
    let csi = u.strip_prefix("\x1b[")?.as_bytes();
    let (&fin, body) = csi.split_last()?;
    let (dec, digits) = match body.strip_prefix(b"?") {
        Some(rest) => (true, rest),
        None => (false, body),
    };
    match fin {
        b'M' => Some(C::Mouse),
        b'R' => Some(if dec { C::Decxcpr } else { C::Cpr }),
        b'n' if dec => Some(C::ColorScheme),
        b'n' => Some(C::Dsr),
        b'c' if dec => Some(C::Da1),
        b'c' if body.starts_with(b">") => Some(C::Da2),
        b'y' => csi_first_number(digits).map(|mode| C::Decrpm { dec, mode }),
        b'u' if dec => Some(C::Kitty),
        b't' => match csi_first_number(body) {
            Some(n @ (4 | 6 | 8)) => Some(C::Winops(n as u8)),
            _ => None,
        },
        _ => None,
    }
}

/// Test fixture: the pane's program printed `out` (as the PTY reader would record it). Fixtures whose receiver really
/// negotiates focus reports or asks the terminal (Codex startup, Claude focus) state that here before feeding the replies.
#[cfg(test)]
pub(crate) fn test_pane_printed(s: &Surface, out: &[u8]) {
    s.terminal_queries.lock().unwrap().note_output(out, Instant::now());
}

/// Test fixture: one of every query and reporting mode whose reply `is_pure_terminal_autoreply` recognises.
#[cfg(test)]
pub(crate) const TEST_EVERY_QUERY: &[u8] = b"\x1b[?1004h\x1b[?1000h\x1b[6n\x1b[?6n\x1b[5n\x1b[?996n\x1b[c\x1b[>c\x1b[=c\x1b[>q\x1b[?2004$p\x1b[8$p\x1b[?u\x1b[14t\x1b[16t\x1b[18t\x1b]10;?\x07\x1b]11;?\x07\x1b]12;?\x07\x1bP$qm\x1b\\";

impl TerminalQueryLedger {
    /// Read the program's output chunk for queries and reporting modes (escape sequences split across chunks are carried).
    pub(crate) fn note_output(&mut self, chunk: &[u8], now: Instant) {
        if self.carry.is_empty() && !chunk.contains(&0x1b) {
            return;
        }
        let mut buf = std::mem::take(&mut self.carry);
        buf.extend_from_slice(chunk);
        let mut i = 0;
        while i < buf.len() {
            if buf[i] != 0x1b {
                i += 1;
                continue;
            }
            match scan_output_escape(&buf[i..]) {
                EscScan::Incomplete => {
                    self.carry = buf[i..].to_vec();
                    break;
                }
                EscScan::Done(len, event) => {
                    match event {
                        Some(EscEvent::Query(class)) => self.ask(class, now),
                        Some(EscEvent::Queries(classes)) => classes.into_iter().for_each(|c| self.ask(c, now)),
                        Some(EscEvent::Modes(on, modes)) => {
                            for mode in modes {
                                match mode {
                                    1004 => self.focus = on,
                                    2031 => self.color_notify = on,
                                    9 | 1000..=1003 => {
                                        self.mouse_modes.retain(|m| *m != mode);
                                        if on {
                                            self.mouse_modes.push(mode);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Some(EscEvent::Reset) => {
                            self.focus = false;
                            self.color_notify = false;
                            self.mouse_modes.clear();
                        }
                        None => {}
                    }
                    i += len;
                }
            }
        }
    }

    fn ask(&mut self, class: TerminalReplyClass, now: Instant) {
        if self.outstanding.len() >= QUERY_OUTSTANDING_CAP {
            self.outstanding.remove(0);
        }
        self.outstanding.push((class, now));
    }

    /// Whether EVERY reply in `segment` (a concatenation of recognised replies) answers this pane: all or nothing - queries are
    /// consumed only when the whole segment is admitted.
    pub(crate) fn admit(&mut self, segment: &str, now: Instant) -> bool {
        self.outstanding.retain(|(_, at)| now.duration_since(*at) < QUERY_REPLY_TTL);
        match self.admitted(self.outstanding.clone(), segment) {
            Some(outstanding) => {
                self.outstanding = outstanding;
                true
            }
            None => false,
        }
    }

    /// Ghost g3 + g2: [`Self::admit`]'s answer without consuming anything - the share a counted write puts in flight at
    /// admission is what its settlement (which admits for real) will charge.
    pub(crate) fn would_admit(&self, segment: &str, now: Instant) -> bool {
        let live = self.outstanding.iter().filter(|(_, at)| now.duration_since(*at) < QUERY_REPLY_TTL).copied().collect();
        self.admitted(live, segment).is_some()
    }

    /// The `outstanding` queries left after `segment` is admitted whole, or `None` if any reply in it is not held.
    fn admitted(
        &self,
        mut outstanding: Vec<(TerminalReplyClass, Instant)>,
        segment: &str,
    ) -> Option<Vec<(TerminalReplyClass, Instant)>> {
        let mut units: Vec<&str> = Vec::new();
        let mut start = 0;
        let bytes = segment.as_bytes();
        for (k, &b) in bytes.iter().enumerate() {
            if b == 0x1b && k > start && bytes.get(k + 1) != Some(&b'\\') {
                units.push(&segment[start..k]);
                start = k;
            }
        }
        units.push(&segment[start..]);
        for unit in units {
            let class = classify_reply_unit(unit)?;
            let held = match class {
                TerminalReplyClass::Mouse => !self.mouse_modes.is_empty(),
                TerminalReplyClass::Focus => self.focus,
                TerminalReplyClass::ColorScheme if self.color_notify => true,
                _ => match outstanding.iter().position(|(c, _)| *c == class) {
                    Some(k) => {
                        outstanding.remove(k);
                        true
                    }
                    None => false,
                },
            };
            if !held {
                return None;
            }
        }
        Some(outstanding)
    }
}

/// ★G5-④(W5-A) WriteReq 유계 블로킹 송신 — `std::sync::mpsc::SyncSender` 에는 send_timeout
/// 이 없으므로(타임아웃은 수신측 recv_timeout 뿐) try_send + 짧은 슬라이스 재시도로 등가
/// 의미를 구현한다. 반환 true=송신 성공 / false=deadline 소진 또는 수신자 소멸(드롭 — 호출자가
/// 카운터·로그로 가시화할 책임). **유계 보증**: 최악에도 deadline + 슬라이스 1회분 안에 반환
/// 한다 — reader 스레드의 '배수 절대 정지 금지' 계약을 깨지 않는다.
pub(crate) fn send_write_req_bounded(
    tx: &impl crate::writer_gate::WriteAdmission,
    req: WriteReq,
    deadline: std::time::Duration,
) -> bool {
    use std::sync::mpsc::TrySendError;
    let start = Instant::now();
    let mut req = req;
    loop {
        match tx.admit(req) {
            Ok(()) => return true,
            // 수신자 소멸(writer 스레드 종료) — 재시도 무의미, 즉시 드롭.
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(r)) => {
                if start.elapsed() >= deadline {
                    return false;
                }
                req = r;
                std::thread::sleep(DSR_SEND_RETRY_SLICE);
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// 시험 전용: true 면 다음 `process_chunk_isolated` 한 번이 파서 반영 전에 패닉한다(한 번 쓰고 꺼진다).
    static FORCE_PARSER_PANIC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 시험 전용: 의도적 WAL 디렉터리 실패 주입 검체가 현재 시험 스레드의 예상된 `영속 중단` stderr 만 억제한다(배경 스레드에는 상속되지 않는다).
    static QUIET_EXPECTED_PERSIST_FAIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 시험 전용: 이 스레드의 다음 청크 처리 한 번에 파서 패닉을 주입한다.
#[cfg(test)]
pub(crate) fn force_parser_panic_once() {
    FORCE_PARSER_PANIC.with(|f| f.set(true));
}

/// Test seam: runs on the writer thread after the writer took the job and before the proof (it may type through the
/// same writer, e.g. start a foreground command).
#[cfg(test)]
pub type IdleShellTestHook = Box<dyn FnOnce(&mut dyn Write) + Send>;

#[cfg(test)]
static IDLE_SHELL_TEST_HOOKS: Mutex<Vec<(u32, IdleShellTestHook)>> = Mutex::new(Vec::new());

/// Test seam: the next idle-shell write to the pane whose shell is `shell_pid` runs `hook` on the writer thread before
/// its proof (keyed by the OS pid, unique across the parallel test daemons; surface ids are not).
#[cfg(test)]
pub fn set_idle_shell_test_hook(shell_pid: u32, hook: IdleShellTestHook) {
    IDLE_SHELL_TEST_HOOKS.lock().unwrap_or_else(|e| e.into_inner()).push((shell_pid, hook));
}

#[cfg(test)]
pub fn take_idle_shell_test_hook(shell_pid: u32) -> Option<IdleShellTestHook> {
    let mut v = IDLE_SHELL_TEST_HOOKS.lock().unwrap_or_else(|e| e.into_inner());
    let i = v.iter().position(|(p, _)| *p == shell_pid)?;
    Some(v.remove(i).1)
}

/// FIX3 R-B test seam: runs on the RPC thread after the writer answered Written and before the settlement takes
/// `input_gate` - the window in which the owner may type (keyed by the pane's shell pid, like the writer seam).
#[cfg(test)]
pub type IdleShellAfterWritten = Box<dyn FnOnce() + Send>;

#[cfg(test)]
static IDLE_SHELL_AFTER_WRITTEN: Mutex<Vec<(u32, IdleShellAfterWritten)>> = Mutex::new(Vec::new());

#[cfg(test)]
pub fn set_idle_shell_after_written(shell_pid: u32, hook: IdleShellAfterWritten) {
    IDLE_SHELL_AFTER_WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).push((shell_pid, hook));
}

#[cfg(test)]
pub fn run_idle_shell_after_written(shell_pid: u32) {
    let hook = {
        let mut v = IDLE_SHELL_AFTER_WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
        v.iter().position(|(p, _)| *p == shell_pid).map(|i| v.remove(i).1)
    };
    if let Some(h) = hook {
        h();
    }
}

#[cfg(test)]
pub(crate) struct QuietExpectedPersistFailGuard;

#[cfg(test)]
impl Drop for QuietExpectedPersistFailGuard {
    fn drop(&mut self) {
        QUIET_EXPECTED_PERSIST_FAIL.with(|f| f.set(false));
    }
}

#[cfg(test)]
pub(crate) fn test_quiet_expected_persist_fail() -> QuietExpectedPersistFailGuard {
    QUIET_EXPECTED_PERSIST_FAIL.with(|f| f.set(true));
    QuietExpectedPersistFailGuard
}

#[cfg(test)]
fn should_quiet_expected_persist_fail() -> bool {
    QUIET_EXPECTED_PERSIST_FAIL.with(|f| f.get())
}

#[cfg(not(test))]
fn should_quiet_expected_persist_fail() -> bool {
    false
}

/// (W4) PTY 청크를 vt100 파서에 반영하되, 파서 내부 인덱스 패닉을 격리한다.
///
/// ★(0.14.45) 아래 row89 경로는 벤더 패치(vendor/vt100 — `Row::resize` 가 마지막 칸 넓은 글자 머리를
/// 지운다 · 짝 칸 접근은 get_mut)로 더는 패닉하지 않는다. 격리는 알려지지 않은 다른 패닉을 위한 마지막
/// 그물로 남긴다 — 패닉 뒤에는 화면 사본이 비므로 좌석이 다시 그리기 전까지 판독이 어긋난다(F2 재그리기 요청).
///
/// vt100 0.15.2는 와이드(CJK·이모지) 문자의 선두 셀이 마지막 열에 놓인 상태에서 그 셀을
/// 지우거나 덮어쓰면 `row.rs:89 clear_wide`가 `cells[col+1]`을 경계 밖 인덱싱해 패닉한다
/// (좁은 pane으로의 resize가 선두 와이드 셀을 마지막 열로 밀어내는 경로 — 한국어 CLI 출력에서
/// 실재, cysd.log 누적 29회). 이 패닉이 reader 스레드를 죽이면 해당 pane의 PTY 배수가 정지해
/// pane 속 CLI가 write 블록으로 동결된다("절대 불사"의 죽음의 경로).
///
/// 패닉 시: 그 청크의 파싱만 포기하고, 오염 가능성 있는 파서를 폐기해 rows/cols만 보존한
/// fresh `vt100::Parser`로 교체한 뒤 `panicked=true`를 반환한다. 호출부(reader 스레드)는
/// 원시 바이트 broadcast·ingest 경로를 계속 태워 PTY 배수를 절대 멈추지 않는다.
///
/// `AssertUnwindSafe` 근거: `parser`(&mut)는 catch_unwind 경계를 넘는 유일한 상태인데, 패닉
/// 발생 시 즉시 fresh Parser로 통째 교체해 불변식이 깨진 상태를 어떤 관찰 경로로도 노출하지
/// 않는다. rows/cols는 process 이전에 포착해 재초기화에 쓰므로(패닉 후 파서 재접근 없음),
/// 이중 패닉 위험도 없다. `set_size`(escape) 등으로 청크 내 크기 변경이 있었다 해도 패닉 시엔
/// 그 청크 전체를 폐기하므로 이전 크기 보존이 정합적이다(다음 resize RPC가 최종 정정).
fn process_chunk_isolated(
    parser: &mut vt100::Parser,
    chunk: &[u8],
    dsr_count: usize,
) -> (Option<String>, bool) {
    // rows/cols를 process '이전'에 포착 — 패닉 후 파서를 재접근하지 않고 fresh 재초기화에 쓴다.
    let (rows, cols) = parser.screen().size();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // 시험 전용 패닉 주입 — 0.14.45 벤더 패치로 row89 시퀀스가 더는 패닉하지 않으므로, 격리 장치 자체는
        //   이 훅으로 계속 시험한다(실제 빌드에는 없는 코드다).
        #[cfg(test)]
        if FORCE_PARSER_PANIC.with(|f| f.replace(false)) {
            panic!("시험 주입 파서 패닉");
        }
        parser.process(chunk);
        // ★G5-④: 질의 수만큼 CPR 응답 — 좌표는 청크 반영 '후' 커서 위치로 동일하다(실단말도
        // 미처리 큐를 소진한 시점에 응답하므로 등가 · ConPTY 목적은 '응답 수 일치'가 본질).
        (dsr_count > 0).then(|| {
            let (r, c) = parser.screen().cursor_position();
            format!("\x1b[{};{}R", r + 1, c + 1).repeat(dsr_count)
        })
    }));
    match res {
        Ok(resp) => (resp, false),
        Err(_) => {
            *parser = vt100::Parser::new(rows, cols, SCROLLBACK_LINES);
            (None, true)
        }
    }
}

/// The same generator used by the reader, exposed only to controlled resume specimens.
#[cfg(test)]
pub(crate) fn dsr_resume_generated_request() -> WriteReq {
    let mut parser = vt100::Parser::new(24, 80, 0);
    let query = b"\x1b[6n";
    let (count, _) = count_dsr_queries(&[], query);
    let (response, panicked) = process_chunk_isolated(&mut parser, query, count);
    assert!(!panicked);
    WriteReq::TerminalReply(TerminalReply(response.expect("generated CPR").into_bytes()))
}

#[cfg(test)]
mod dedup_tests {
    use super::{dedup_worker_role, live_worker_count};
    use std::collections::HashMap;

    fn roles(pairs: &[(&str, u64)]) -> HashMap<String, u64> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    /// ★B3 #19: `surface.exited` 는 **어느 역할 좌석이 죽었는지**를 그 자리에서 말한다.
    ///
    /// 종전엔 `surface_ref` 하나뿐이라 감시자가 역할 사실을 60초 뒤 `surface.reaped` 에서야
    /// 얻었고(`CYS_REAP_EXITED=0` 이면 영영), 그 1분이 곧 "master 가 죽은 줄 모르는 창" 이었다.
    #[test]
    fn b3_surface_exited_payload_carries_role_and_agent() {
        let p = super::surface_exited_payload(
            7,
            Some("master".to_string()),
            Some("claude".to_string()),
        );
        assert_eq!(p["surface_ref"], serde_json::json!("surface:7"), "기존 키 불변");
        assert_eq!(p["role"], serde_json::json!("master"), "역할 좌석 사실이 실려야 한다");
        assert_eq!(p["agent"], serde_json::json!("claude"), "agent 는 이름 문자열(surface.list 형태)");
    }

    /// 음성 대조: 역할 없는 스크래치 pane 은 role·agent 가 **null** 이어야 한다 —
    /// 키를 항상 채우거나(빈 문자열) 아예 빼면 소비부가 '역할 좌석 사망'과 '스크래치 종료'를
    /// 구분하지 못한다. 이 단언이 없으면 "무조건 master 를 싣는" 구현도 위 검체를 통과한다.
    #[test]
    fn b3_surface_exited_payload_distinguishes_roleless_pane() {
        let p = super::surface_exited_payload(9, None, None);
        assert_eq!(p["surface_ref"], serde_json::json!("surface:9"));
        assert!(p["role"].is_null(), "역할 부재는 null 이어야 한다: {}", p["role"]);
        assert!(p["agent"].is_null(), "agent 부재는 null 이어야 한다: {}", p["agent"]);
        // 키 자체는 존재해야 한다(부재와 null 은 다른 사실이다 — 소비부가 키로 스키마를 판별한다).
        assert!(p.get("role").is_some() && p.get("agent").is_some(), "키는 항상 존재");
    }

    #[test]
    fn non_worker_passthrough() {
        let r = roles(&[("master", 1)]);
        assert_eq!(dedup_worker_role("master", &r, |_| true, 9), "master");
        assert_eq!(dedup_worker_role("reviewer-gemini", &r, |_| true, 9), "reviewer-gemini");
    }

    #[test]
    fn first_worker_is_plain() {
        let r = roles(&[]);
        assert_eq!(dedup_worker_role("worker", &r, |_| true, 1), "worker");
    }

    #[test]
    fn second_and_third_live_workers_increment() {
        let r = roles(&[("worker", 1)]);
        assert_eq!(dedup_worker_role("worker", &r, |_| true, 2), "worker-2");
        let r2 = roles(&[("worker", 1), ("worker-2", 2)]);
        assert_eq!(dedup_worker_role("worker", &r2, |_| true, 3), "worker-3");
    }

    #[test]
    fn dead_slot_is_reclaimed() {
        // worker(id=1) 죽음, worker-2(id=2) 생존 → 새 워커는 'worker' 슬롯 재사용(이력 연속)
        let r = roles(&[("worker", 1), ("worker-2", 2)]);
        let alive = |h: u64| h == 2; // 1은 죽음
        assert_eq!(dedup_worker_role("worker", &r, alive, 3), "worker");
    }

    #[test]
    fn own_slot_reentry() {
        // 자기 자신이 이미 'worker'를 보유하면 같은 이름 반환(재진입 idempotent)
        let r = roles(&[("worker", 7)]);
        assert_eq!(dedup_worker_role("worker", &r, |_| true, 7), "worker");
    }

    // ---- (E-b) live_worker_count ----

    #[test]
    fn live_worker_count_empty_is_zero() {
        let r = roles(&[]);
        assert_eq!(live_worker_count(&r, |_| true), 0);
    }

    #[test]
    fn live_worker_count_counts_all_alive_workers() {
        // worker + worker-2 둘 다 alive = 2
        let r = roles(&[("worker", 1), ("worker-2", 2)]);
        assert_eq!(live_worker_count(&r, |_| true), 2);
    }

    #[test]
    fn live_worker_count_excludes_dead() {
        // worker(id=1) 죽음, worker-2(id=2) 생존 = 1
        let r = roles(&[("worker", 1), ("worker-2", 2)]);
        assert_eq!(live_worker_count(&r, |h| h == 2), 1);
    }

    #[test]
    fn live_worker_count_ignores_non_worker_roles() {
        // master/cso/reviewer-*는 worker 한도에서 제외
        let r = roles(&[("master", 1), ("cso", 2), ("reviewer-gemini", 3), ("worker", 4)]);
        assert_eq!(live_worker_count(&r, |_| true), 1);
    }
}

#[cfg(test)]
mod panic_isolation_tests {
    use super::{force_parser_panic_once, process_chunk_isolated, SCROLLBACK_LINES};

    /// row.rs:89 clear_wide OOB 재현 시퀀스(종전 프로덕션 "len 25 index 25"): 와이드(CJK) 문자의 선두 셀을
    /// 26열 그리드 끝에 놓고 25열로 축소하면 선두 와이드 셀이 마지막 열(index 24, len 25)로 밀린다.
    /// 그 셀을 덮어쓰면 원본 vt100 0.15.2 가 `cells[25]` 를 짚어 패닉했다. 반환 = 마지막 청크의 panicked.
    fn drive_row89(parser: &mut vt100::Parser) -> bool {
        process_chunk_isolated(parser, b"\x1b[1;25H", 0);
        process_chunk_isolated(parser, "\u{ac00}".as_bytes(), 0); // '가'(wide)
        parser.set_size(10, 25); // 축소 → 선두 와이드 셀이 마지막 열로
        let (_, panicked) = process_chunk_isolated(parser, b"\x1b[1;25Ha", 0);
        panicked
    }

    /// 격리 장치 시험용: row89 와 같은 상태를 만든 뒤 마지막 청크에 시험 훅으로 패닉을 주입한다.
    fn drive_forced_panic(parser: &mut vt100::Parser) -> bool {
        process_chunk_isolated(parser, b"\x1b[1;1Hkeep", 0);
        parser.set_size(10, 25);
        force_parser_panic_once();
        let (_, panicked) = process_chunk_isolated(parser, b"\x1b[1;25Ha", 0);
        panicked
    }

    #[test]
    fn normal_chunk_does_not_report_panic() {
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        let (_, panicked) = process_chunk_isolated(&mut p, b"hello world", 0);
        assert!(!panicked, "정상 입력은 패닉을 발동하지 않는다");
        assert!(p.screen().contents().contains("hello world"));
    }

    /// ★(0.14.45 · F1) 벤더 패치 적색→녹색: row89 시퀀스는 더는 패닉하지 않고 화면도 지워지지 않는다.
    ///   패치 전에는 panicked=true 이고 화면이 빈 fresh 파서로 갈렸다(같은 줄의 다른 글자까지 소실).
    #[test]
    fn row89_sequence_no_longer_panics_and_screen_is_preserved() {
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        process_chunk_isolated(&mut p, b"\x1b[3;1H\xe2\x9d\xaf ready", 0); // 3행 '❯ ready'
        let panicked = drive_row89(&mut p);
        assert!(!panicked, "row89 시퀀스가 여전히 패닉한다 — vendor/vt100 패치 소실?");
        let scr = p.screen();
        assert_eq!(scr.size(), (10, 25));
        assert_eq!(scr.cursor_position().0, 0, "커서는 같은 줄(0행)에 머문다");
        let row0 = scr.contents_between(0, 0, 0, 25);
        assert!(row0.ends_with('a'), "마지막 칸 머리를 지우고 'a' 를 썼다: {row0:?}");
        assert!(scr.contents().contains("\u{276f} ready"), "다른 줄(프롬프트)이 보존돼야 한다: {:?}", scr.contents());
        // 넓은 글자 머리만 남은 칸이 없어야 한다(짝 없는 머리 = 다음 쓰기에서 패닉하던 상태).
        let last = scr.cell(0, 24).expect("마지막 칸");
        assert!(!last.is_wide(), "마지막 칸에 짝 없는 넓은 글자 머리가 남았다");
    }

    /// 축소만으로도 짝 없는 머리가 남지 않는다(Row::resize 패치 직접 핀) · 1열까지 줄여도 패닉 없다.
    #[test]
    fn shrink_clears_orphan_wide_head_down_to_one_col() {
        for cols in (1u16..=25).rev() {
            let mut p = vt100::Parser::new(4, 26, SCROLLBACK_LINES);
            let line = "\u{ac00}".repeat(13); // 26칸 꽉 채움
            let (_, pan) = process_chunk_isolated(&mut p, line.as_bytes(), 0);
            assert!(!pan);
            p.set_size(4, cols);
            let last = p.screen().cell(0, cols - 1).expect("마지막 칸");
            assert!(!last.is_wide(), "cols={cols}: 마지막 칸에 짝 없는 머리");
            let (_, pan) = process_chunk_isolated(&mut p, b"\x1b[1;200Hxy\x1b[1;1H\xea\xb0\x80\xea\xb0\x80z", 0);
            assert!(!pan, "cols={cols}: 축소 뒤 쓰기가 패닉했다");
        }
    }

    /// 결정론 난수 스트레스: 넓은 글자·좁은 글자·커서 이동·삽입/삭제/지우기·크기 변경을 섞어도 패치된 파서는
    ///   패닉하지 않는다(격리 장치에 기대지 않는다). 씨앗 고정 — 실패하면 같은 순서로 재현된다.
    #[test]
    fn randomized_wide_char_resize_stress_never_panics() {
        let mut seed: u64 = 0x0145_0145_dead_beef;
        let mut next = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..400 {
            let mut p = vt100::Parser::new(6, 30, SCROLLBACK_LINES);
            for step in 0..120 {
                let tok: Vec<u8> = match next(17) {
                    11 => format!("\x1b[{};{}r", next(7) + 1, next(7) + 1).into_bytes(),
                    12 => if next(2) == 0 { b"\x1b[?1049h".to_vec() } else { b"\x1b[?1049l".to_vec() },
                    13 => format!("\x1b[{}L\x1b[{}M", next(3) + 1, next(3) + 1).into_bytes(),
                    14 => b"\x1bD\x1bM\x1b7\x1b8\x1b[?6h\t\x1b[?6l".to_vec(),
                    15 => format!("\x1b[{}S\x1b[{}T", next(3), next(3)).into_bytes(),
                    0 | 1 => "\u{ac00}\u{ac01}".as_bytes().to_vec(),
                    2 => "\u{1f600}".as_bytes().to_vec(),
                    3 => b"ab".to_vec(),
                    4 => format!("\x1b[{};{}H", next(8) + 1, next(40) + 1).into_bytes(),
                    5 => format!("\x1b[{}@", next(5) + 1).into_bytes(),
                    6 => format!("\x1b[{}P", next(5) + 1).into_bytes(),
                    7 => format!("\x1b[{}X", next(5) + 1).into_bytes(),
                    8 => format!("\x1b[{}K", next(3)).into_bytes(),
                    9 => b"\r\n\x08".to_vec(),
                    _ => {
                        p.set_size(next(6) as u16 + 1, next(32) as u16 + 1);
                        continue;
                    }
                };
                let (_, pan) = process_chunk_isolated(&mut p, &tok, 0);
                assert!(!pan, "round={round} step={step}: 패치된 파서가 패닉했다 tok={tok:?}");
                let _ = p.screen().contents();
                let _ = p.screen().contents_formatted();
            }
        }
    }

    #[test]
    fn forced_panic_is_contained_not_propagated() {
        // 격리가 없다면 패닉은 reader 스레드를 죽인다 — catch_unwind가 panicked=true로 흡수해야 한다.
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        let panicked = drive_forced_panic(&mut p);
        assert!(panicked, "시험 주입 패닉이 격리(패닉 흡수)를 발동해야 한다");
        // 훅은 한 번만 쏜다 — 다음 청크는 정상.
        let (_, again) = process_chunk_isolated(&mut p, b"x", 0);
        assert!(!again, "주입 훅은 한 번 쓰고 꺼져야 한다");
    }

    #[test]
    fn reinit_preserves_rows_cols() {
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        assert!(drive_forced_panic(&mut p));
        // 패닉 직전 크기(축소 후 10x25)를 fresh 파서가 그대로 보존해야 한다.
        assert_eq!(p.screen().size(), (10, 25), "재초기화가 rows/cols를 보존해야 한다");
        assert!(!p.screen().contents().contains("keep"), "재초기화 = 화면 사본 소실(재그리기 요청의 근거)");
    }

    #[test]
    fn parser_survives_and_processes_after_panic() {
        // 격리 후 파서는 계속 동작 — 후속 청크가 정상 반영돼야 한다(reader 배수 지속의 파서측 보증).
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        assert!(drive_forced_panic(&mut p));
        let (_, panicked) = process_chunk_isolated(&mut p, b"\x1b[2J\x1b[1;1Halive", 0);
        assert!(!panicked, "재초기화된 파서는 후속 청크를 패닉 없이 반영해야 한다");
        assert!(
            p.screen().contents().contains("alive"),
            "재초기화 후 새 출력이 화면에 반영돼야 한다"
        );
    }

    #[test]
    fn dsr_response_survives_isolation() {
        // dsr_count 경로도 격리 헬퍼를 통과 — 정상 시 커서 위치 응답을 반환한다(질의 1=응답 1).
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        let (resp, panicked) = process_chunk_isolated(&mut p, b"\x1b[3;5H", 1);
        assert!(!panicked);
        assert_eq!(resp.as_deref(), Some("\x1b[3;5R"));
    }
}

// ── ★G5-④(W5-A) DSR 다중 질의·경계 carry·유계 송신 회귀 핀 ──
#[cfg(test)]
mod dsr_tests {
    use super::{
        count_dsr_queries, process_chunk_isolated, send_write_req_bounded, WriteReq,
        DSR_SEND_DEADLINE, SCROLLBACK_LINES,
    };
    use std::time::{Duration, Instant};

    /// 한 청크에 질의 3건 → 응답 3건(좌표 동일 CPR 연쇄) — 종전 bool 판정은 1건만 응답해
    /// 나머지 2건을 침묵 누락시켰다(ConPTY 미응답 대기 스톨의 재료). 회귀 핀.
    #[test]
    fn multi_dsr_queries_get_one_response_each() {
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        let chunk = b"\x1b[4;7H\x1b[6n\x1b[6n\x1b[6n";
        let (count, _) = count_dsr_queries(&[], chunk);
        assert_eq!(count, 3, "질의 수 계상: \\x1b[6n x3");
        let (resp, panicked) = process_chunk_isolated(&mut p, chunk, count);
        assert!(!panicked);
        assert_eq!(
            resp.as_deref(),
            Some("\x1b[4;7R\x1b[4;7R\x1b[4;7R"),
            "질의 수만큼 CPR 응답(좌표 동일)"
        );
    }

    /// 청크 경계 분할(\x1b[6 + n) carry 매치 유지 — 기존 3바이트 꼬리 의미 봉인.
    #[test]
    fn split_query_across_chunks_is_carried() {
        let (c1, tail1) = count_dsr_queries(&[], b"hello\x1b[6");
        assert_eq!(c1, 0, "미완성 질의는 아직 계상하지 않는다");
        assert_eq!(tail1, b"\x1b[6".to_vec(), "꼬리 3바이트 carry");
        let (c2, _) = count_dsr_queries(&tail1, b"nworld");
        assert_eq!(c2, 1, "다음 청크에서 완성된 질의를 정확히 1건 계상");
    }

    /// 이중 계상 금지 — 직전 청크에서 이미 완성·계상된 질의가 다음 창에서 재계상되지 않는다
    /// (완성 4바이트 매치는 3바이트 꼬리에 온전히 들어갈 수 없다는 구조 보증의 기계 확인).
    #[test]
    fn completed_query_is_not_double_counted() {
        let (c1, tail1) = count_dsr_queries(&[], b"ab\x1b[6n");
        assert_eq!(c1, 1);
        let (c2, _) = count_dsr_queries(&tail1, b"plain output");
        assert_eq!(c2, 0, "직전 계상분이 꼬리를 타고 재계상되면 응답 과잉(프로토콜 오염)");
    }

    /// 질의 0 → 응답 None (기존 무질의 경로 의미 불변 핀).
    #[test]
    fn zero_queries_yield_no_response() {
        let mut p = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        let (count, _) = count_dsr_queries(&[], b"plain");
        assert_eq!(count, 0);
        let (resp, _) = process_chunk_isolated(&mut p, b"plain", count);
        assert_eq!(resp, None);
    }

    /// Ghost g2: a reply is admitted only for a query the pane printed (one reply per query, split queries carried, stale
    /// queries expire), or for a reporting mode the pane holds on; a mixed segment is all or nothing.
    #[test]
    fn ghost_g2_query_ledger_admits_only_replies_the_pane_asked_for() {
        use super::{TerminalQueryLedger, QUERY_REPLY_TTL};
        let t0 = Instant::now();
        let mut l = TerminalQueryLedger::default();
        assert!(!l.admit("\x1b[8;0$y", t0), "no query printed");
        assert!(!l.admit("\x1b[12;40R", t0));
        assert!(!l.admit("\x1b[I", t0), "focus mode off");
        l.note_output(b"text\x1b[8$", t0);
        l.note_output(b"p more \x1b[6n", t0);
        assert!(l.admit("\x1b[8;0$y", t0), "split DECRQM query carried across chunks");
        assert!(!l.admit("\x1b[8;0$y", t0), "one reply per query");
        assert!(!l.admit("\x1b[?2004;1$y", t0), "a DEC mode reply does not answer an ANSI mode query");
        assert!(!l.admit("\x1b[12;40R\x1b[?62;22c", t0), "mixed: DA1 was not asked");
        assert!(l.admit("\x1b[12;40R", t0), "the refused mixed segment consumed nothing");
        l.note_output(b"\x1b[?1004h\x1b[?1000;1006h\x1b]11;?\x07\x1b[c", t0);
        assert!(l.admit("\x1b[I\x1b[O\x1b[I", t0), "focus reports while 1004 is on");
        assert!(l.admit("\x1b[<0;3;4M\x1b[<0;3;4m", t0), "mouse reports while a mouse mode is on");
        assert!(l.admit("\x1b]11;rgb:0000/0000/0000\x1b\\\x1b[?62;22c", t0), "OSC 11 and DA1 both asked");
        l.note_output(b"\x1b[?1004l\x1b[?1000l", t0);
        assert!(!l.admit("\x1b[I", t0));
        assert!(!l.admit("\x1b[<0;3;4M", t0), "1006 alone is an encoding, not a tracking mode");
        l.note_output(b"\x1b[6n", t0);
        assert!(!l.admit("\x1b[3;1R", t0 + QUERY_REPLY_TTL), "an unanswered query expires");
    }

    /// 채널 포화 시 유계 실패 — 무한 블로킹(배수 정지)도, 즉시 침묵 드롭도 아니다.
    /// capacity-1 채널을 가득 채운 채 송신 → deadline 안팎의 유계 시간 내 false 반환.
    #[test]
    fn bounded_send_fails_bounded_on_full_channel() {
        let (tx, _rx) = std::sync::mpsc::sync_channel::<WriteReq>(1);
        tx.try_send(WriteReq::Data(b"occupy".to_vec())).unwrap();
        let deadline = Duration::from_millis(60);
        let start = Instant::now();
        let ok = send_write_req_bounded(&tx, WriteReq::Data(b"dsr".to_vec()), deadline);
        let elapsed = start.elapsed();
        assert!(!ok, "포화 지속 시 드롭(false) — 침묵이 아니라 호출자가 카운터로 가시화");
        assert!(elapsed >= deadline, "deadline 이전 조기 포기 금지: {elapsed:?}");
        assert!(
            elapsed < deadline + Duration::from_millis(500),
            "유계 보증 위반(배수 정지 위험): {elapsed:?}"
        );
    }

    /// 여유 채널 → 즉시 성공 · 수신자 소멸 → 즉시 false (재시도 낭비 금지).
    #[test]
    fn bounded_send_success_and_disconnect() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<WriteReq>(1);
        assert!(send_write_req_bounded(
            &tx,
            WriteReq::Data(b"a".to_vec()),
            DSR_SEND_DEADLINE
        ));
        drop(rx);
        let start = Instant::now();
        assert!(!send_write_req_bounded(
            &tx,
            WriteReq::Data(b"b".to_vec()),
            DSR_SEND_DEADLINE
        ));
        assert!(
            start.elapsed() < Duration::from_millis(100),
            "수신자 소멸은 deadline 대기 없이 즉시 실패해야 한다"
        );
    }

    /// 포화가 풀리면 deadline 내 재시도가 성공한다 — 드롭 방지의 본체(수리 목적 핀).
    #[test]
    fn bounded_send_succeeds_when_drained_within_deadline() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<WriteReq>(1);
        tx.try_send(WriteReq::Data(b"occupy".to_vec())).unwrap();
        let drainer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            let _ = rx.recv(); // 자리 1개 해방
            rx
        });
        let ok = send_write_req_bounded(
            &tx,
            WriteReq::Data(b"dsr".to_vec()),
            Duration::from_millis(250),
        );
        assert!(ok, "포화 해소 시 deadline 내 송신 성공(종전 try_send 는 즉시 드롭)");
        drop(drainer.join().unwrap());
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PauseInfo {
    pub since: f64,
    /// 빈 문자열은 사유가 아니다 — 결측은 None 으로 남긴다.
    /// 실패 방향: 결측 메타데이터는 JSON 키를 생략하며 kill-switch 동결은 유지한다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// 설정자 — dispatch 의 caller_pid 와 그 pid 가 속한 좌석(있으면).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_surface: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_role: Option<String>,
}

pub struct Daemon {
    pub(crate) receipt_registry: Arc<crate::rpc_receipt::ReceiptRegistry>,
    pub(crate) claude_slot_reservations: Mutex<crate::claude_slot::Reservations>,
    pub(crate) claude_slot_launches: Mutex<crate::claude_slot::Launches>,
    pub surfaces: Mutex<HashMap<u64, Arc<Surface>>>,
    /// ★(0.14.53 · U229 · 시험 전용) **이 데몬이 만든** 좌석의 약참조 대장 — 끝정리([`test_stop_daemon`])가
    /// `surfaces` 맵에서 이미 빠진 좌석에도 닿기 위한 것이다(단언의 범위는 맵이 아니라 `bus` 의
    /// `surface.created` 전량이므로, 맵만 보는 도달 범위로는 close 선행 소비처를 덮지 못한다).
    ///
    /// 【계약 C-1~C-5 · 이 다섯 조문 밖에서 이 필드를 읽거나 쓰지 않는다】
    /// 1. **소유자는 `Daemon` 인스턴스다** — ⛔전역 `static`·`thread_local` 로 옮기지 마라(한 검체가 데몬을 둘
    ///    만들어 각각 멈추는 곳이 있어: 그러면 한쪽 끝정리가 다른 데몬의 좌석까지 건드린다). 퇴행 차단은
    ///    소스 핀 검체 `u229_registry_contract_source_pin` 이 기계로 한다.
    /// 2. **등재는 생성으로 키잉된다** — `Arc::new(Surface { … })` 지점(저장소 유일) 바로 뒤, `surface.created`
    ///    발행 **앞**에서 1회 push 한다(O-1). 그래서 어느 순간에도 `등재부 ⊇ 이 데몬의 버스 created 집합`이다.
    /// 3. **`Weak` 만 담는다** — 강한 참조가 없으므로 등재는 좌석 수명을 연장하지 않는다. reader 스레드가 마지막
    ///    `Arc` 를 놓으면 좌석은 drop 되고 그 항목은 `upgrade` 실패로 바뀐다(= 정상 경로).
    /// 4. **비우는 주체는 하나다** — [`test_drain_created_and_release`] 의 `mem::take`(읽기와 비움이 한 동작).
    ///    `Surface` 쪽에서 등재부를 지우는 경로는 두지 않는다(지우는 주체가 둘이 되고 락 순서가 역전된다).
    /// 5. **같은 데몬에 끝정리가 두 번 와도 둘째는 무동작이다**(스냅샷이 비어 있다).
    #[cfg(test)]
    pub(crate) test_created: Mutex<Vec<std::sync::Weak<Surface>>>,

    /// ★r1 minor m2 (0.14.55 P8 · 시험 전용) `system.claim_role` 특권 게이트가 **이 호출에서 본**
    /// 좌석 프로브 하나. 소비처는 `handlers::tests` 의 H-07 가족이고 생산 지점은 그 arm 하나다.
    ///
    /// ⛔전역 `static` 으로 옮기지 마라 — 위 `test_created` 의 계약 C-1 과 **같은 이유이며, 여기서는
    /// 실측으로 확인됐다**: 처음에 전역 1칸으로 두었더니 병렬로 도는 다른 검체의 `claim_role` 이
    /// 그 칸을 덮어써 두 검체가 **남의 값**을 읽고 붉었다(2026-10-27 · `cargo test --bin cysd` 기본
    /// 병렬. 직렬 실행과 단일 필터 실행에서는 보이지 않는다 ⇒ 릴리스 레인의 거짓 적색 씨앗이었다).
    /// 데몬 인스턴스 = 검체이므로, 여기 두면 키잉이 필요 없다.
    #[cfg(test)]
    pub(crate) test_claim_probe: Mutex<Option<crate::handlers::ClaimRoleProbe>>,

    /// ★r1 minor m2 (0.14.55 P8 · 시험 전용) 좌석 프로브 **직후**·임계영역 진입 **전**에 1회 도는 훅.
    /// 「프로브와 결정 사이」의 사건(보유자 종료 등)을 스레드 없이 결정론으로 끼우는 자리다.
    /// ⛔전역 금지는 위와 같다(한 검체가 데몬을 둘 만드는 자리가 이미 있다).
    #[cfg(test)]
    pub(crate) test_after_probe_hook: Mutex<Option<Box<dyn Fn() + Send>>>,
    pub next_id: AtomicU64,
    pub bus: EventBus,
    pub health_rules: Mutex<Vec<HealthRule>>,
    pub health_debounce: Mutex<HashMap<(u64, String), Instant>>,
    /// T4-17 조치 게이트: (surface, rule) → 최근 매칭 시각들 (60초 창 내 threshold 충족 판정)
    pub health_hits: Mutex<HashMap<(u64, String), Vec<f64>>>,
    /// T1-2 status 보드용 최근 health alert 링 (최대 50)
    pub recent_health: Mutex<VecDeque<serde_json::Value>>,
    /// ★T2 자기증폭 차단 관측 카운터 — (rule, 억제사유) → 횟수. 침묵 금지: 억제가 **일어나고
    /// 있다는 사실**은 보이게 두되 트리거 원문은 담지 않는다. 키 공간이 (룰 수 × 사유 4)로
    /// 유계라 무한 성장이 없다(다른 맵과 달리 prune 불필요).
    pub health_suppressed: Mutex<HashMap<(String, &'static str), u64>>,
    /// T4-15 kill-switch: pause 중에는 큐 배달·스케줄 발화가 동결된다 (직접 send는 통과)
    pub paused: AtomicBool,
    pub pause_info: Mutex<Option<PauseInfo>>,
    /// ★(성찰 2회 · 2/3) `persist_pause` 직렬화 락(`queue_persist_lock` 관례 동형) — `write_json_atomic`
    ///   의 tmp 이름이 고정(`.autopilot.json.tmp`)이라 pause/resume 핸들러가 동시에 영속하면 tmp 를
    ///   서로 덮어 찢어진 파일이 rename 될 수 있다. 실패 방향: 락 아래 마지막 쓰기가 최신 상태다.
    pub pause_persist_lock: Mutex<()>,
    /// T3-9 todo 워치: path → (done, total, mtime)
    pub todo_progress: Mutex<HashMap<String, (u64, u64, f64)>>,
    /// C2 선언 판정 캐시(Declared State): path → (mtime, verdict 케밥 문자열, 선언 owner).
    ///
    /// **세 가지 일을 겸한다.** ①`org.status`/`todo.updated`가 실을 구분 플래그의 원천
    /// (`todo_progress` 값 튜플은 건드리지 않는다 — 설계 §5-2가 구조체 변경을 파급 확대로 기각).
    /// ②mtime 기반 재파싱 skip 캐시. ②가 없으면 **배제 판정(retired·foreign-scope) 파일은
    /// `todo_progress`에 등재되지 않으므로 매 워치독 틱마다 다시 읽히고 다시 파싱된다** =
    /// 전 파일 I/O 순증. 그래서 skip 판정의 기준을 진행률 맵이 아니라 이 캐시로 옮겼다.
    /// ③★W14 S16 — **선언 `owner`의 보관처**. `todo.updated` 이벤트에는 이미 실렸는데
    /// `org.status`에는 없어서, HUD 브리지가 스냅샷 경로에서는 여전히 **파일명 정규식**으로
    /// 라벨을 추론했다(D3가 C4에 그대로 생존). 이벤트와 스냅샷이 다른 진실을 말하면 HUD 라벨은
    /// 새로고침 한 번에 뒤집힌다. 센티널 `"?"`(ADR-4 C-3 · 주인 미상)는 `None`으로 저장한다 —
    /// 없는 정보를 있는 것처럼 흘리면 소비자가 `"?"`라는 이름의 노드를 그린다.
    pub todo_verdict: Mutex<HashMap<String, (f64, &'static str, Option<String>)>>,
    /// T1-3 발신자 해석 캐시: caller pid → 항목 — 60초 TTL (항목 정의는 CallerCacheEntry).
    pub caller_cache: Mutex<HashMap<u32, CallerCacheEntry>>,
    /// (P0-2) 발신자 캐시 '음성' 무효화 세대 카운터. surface 등록(create_surface_with_env)과
    /// claim 성공(handlers claim_role)이 각자의 임계영역 **종료 후 무락 지점**에서
    /// fetch_add(Relaxed)로 올리고, resolve_caller_surface가 load(Relaxed)로만 읽는다 —
    /// 락 개입 0. 독립 AtomicU64라 caller_cache Mutex·surfaces Mutex 어느 쪽과도 락쌍을
    /// 만들지 않는다(락 순서 규율 surfaces→roles→surface.role 무변경 — surfaces 맵 안에
    /// 두면 히트 경로가 caller_cache를 쥔 채 surfaces를 잡는 신설 락쌍이 생겨 기각됨).
    /// 재기동 간 혼동 없음(카운터·캐시 모두 데몬 인메모리 동수명). u64 오버플로 비실재.
    pub caller_gen: AtomicU64,
    /// ★(0.14.42 · clear 가드 수정 6회차 V42R-1) 데몬이 띄운 사이클 1콜(`cys cycle-agent --detach` 의 자식) pid → 요청 좌석.
    /// 발신자 해소(`handlers::walk_caller_ancestry`)가 조상 추적 0홉에서 이 표를 좌석 pid 와 같이 본다 — 그 자식의 모든 RPC(ACL ·
    /// 권위 주입의 타이핑 가드 면제 · 점유·표지 소유)가 요청 좌석(CSO)이 손으로 부른 1콜과 같은 신원이다. 등록은 자식이 첫 RPC 를
    /// 내기 전(stdin `go` 신호 전) · 해제는 자식을 거둔 직후(`cycle_jobs::monitor`). 말단 락.
    pub delegated_callers: Mutex<HashMap<u32, u64>>,
    /// ★(0.14.42 · clear 가드 수정 6회차 V42R-1) 비동기 사이클 작업표(`cycle_jobs`) — 진행·대기·최근 끝난 작업. 말단 락.
    pub cycle_jobs: Mutex<crate::cycle_jobs::CycleJobs>,
    /// ★(0.14.42 · clear 가드 수정 6회차 V42R-1) 좌석별 주입 잠금(`surface.inject_lock`) — 좌석 번호 → (점유자 peer pid · 시각 = 데몬 **단조**
    /// 초 · 게이트 수정 1회차 R1R3-1 — 15초 상한이 절전으로 뛴 벽시계에 풀리지 않게).
    /// cycle-agent 의 검증자 좌석 `[CYCLE-VERIFY]` 붙여넣기~Return 을 좌석당 하나씩(동시 비동기 사이클의 요청 합체 차단). 말단 락.
    pub inject_locks: Mutex<HashMap<u64, (Option<u32>, f64)>>,
    /// (E-c) idempotencyKey → (surface_id, epoch초). 클라이언트 재시도가 같은 key면 기존 surface
    /// 재반환(추가 spawn 0). TTL(CREATE_IDEM_TTL_SECS) 만료 엔트리는 조회 시 lazy 제거.
    pub create_idem: Mutex<HashMap<String, (u64, f64)>>,
    /// Short-lived creation proof for surface.list.created_by / GUI transfer.
    /// Kept separate from Surface::creator_surface, which authorizes close for
    /// the target incarnation's lifetime. This ledger retains its original TTL.
    pub create_owner: Mutex<HashMap<u64, (u64, f64)>>,
    /// ★(0.14.31 · WP-4 R2 · codex major) **재결합 시도 취소 원장** — `attempt_id` → 취소 epoch.
    ///
    /// 왜 필요한가: `role.reclaim_auto` 의 왕복이 클라이언트 예산 안에 끝나지 않으면 CLI 는
    /// 읽기 전용 `reconcile` 로 권위 답을 확인하고 **무결합으로 끝난다**. 그런데 디스패치는
    /// 취소되지 않으므로 그 뒤 원 요청이 재개해 커밋할 수 있다 — 벽시계가 뒤로 점프하면
    /// `deadline_epoch` 검사마저 통과한다(리뷰 R2). 그때 훅은 이미 "역할 없음"으로 진행했고
    /// 데몬만 역할·큐를 옮긴다(치명위험 ③ 그 자체).
    ///
    /// 그래서 CLI 는 요청마다 고유 `attempt_id` 를 붙이고, 포기할 때 `reconcile` 에
    /// `cancel_attempt` 로 그 id 를 실어 보낸다. `reclaim_commit` 은 **임계영역 안에서** 이
    /// 집합을 보고 취소된 시도면 아무것도 바꾸지 않는다(펜싱). 유계 유지는 insert 시 lazy GC
    /// (`CREATE_IDEM_TTL_SECS` 재사용 — 어떤 시도도 그보다 오래 살지 않는다).
    pub reclaim_cancelled: Mutex<HashMap<String, f64>>,
    /// ★결함8(2026-08-22 부트 실사고) **창작자 원장** — 새 surface_id →
    /// (`surface.create` 를 호출한 **프로세스** pid, 그 시점 pid 의 start_time, 기록 epoch초).
    ///
    /// **왜 필요한가**: 훅이 `setsid python3 javis_bootstrap.py --detach-session` 으로 부트를
    /// 백그라운드 발화하면(`cysjavis-pack/hooks/role-bootstrap.sh`) 훅 셸이 끝나는 순간 그
    /// python 과 그 자식 `cys launch-agent` 는 launchd(pid 1)로 **재부모화**된다 — 어느 pane 의
    /// 자손도 아니게 되므로 `resolve_caller_surface` 가 `None` 을 돌리고 ACL 등급이 `external`
    /// 이 된다. 부서 ACL 의 `{"from":"external","to":"worker*","allow":false}`(CEO·타 부서가
    /// 부서장을 건너뛰고 워커를 직접 조향하는 것을 막는 **의도된** 규칙)에 걸려, **부트 자신이
    /// 방금 만든 워커 좌석에 기동 명령을 주입하는 것**까지 거부됐다(실측: `acl denied:
    /// external → worker` → 생성한 surface 를 `close{cause:"reap"}` 로 롤백 → 워커 기동 실패).
    ///
    /// 이 원장이 여는 것은 딱 하나다 — **"자기가 방금 만든 좌석에 자기 지침을 넣는 것"**.
    /// 판정은 `handlers::creator_matches` 가 하고(같은 pid ∧ start_time 일치 ∧ TTL 이내),
    /// 등급 의미론은 `handlers::ACL_ROLE_CREATOR` 주석이 정본이다.
    ///
    /// **`create_owner` 와 별개다**(재사용하지 않는다): 저쪽은 **pane surface_id** 를 키로 한
    /// 롤백(close) 전용 원장이고 pane 안에서 도는 호출만 기록한다. 이번 결함의 발신자는
    /// 정의상 **pane 밖 고아 프로세스**라 저 원장에는 애초에 들어가지 않는다. 두 원장은 축이
    /// 다르다(pane 귀속 ↔ 프로세스 신원 · close ↔ send).
    ///
    /// **영속하지 않는다**: 데몬이 재시작되면 창작자 프로세스도 함께 죽으므로 되살릴 의미가
    /// 없고, topology 스키마를 넓히면 조작 표면만 늘어난다. TTL 은 `CREATE_CALLER_TTL_SECS`
    /// 이며 만료분은 insert 시 lazy GC 한다(`create_owner` 와 동형).
    ///
    /// ★U-24 **인용 결박**: 위 근거는 팩 쪽 문자열
    /// `cysjavis-pack/bin/javis_bootstrap.py` 의 `--detach-session` 을 인용한다. 그 인자가
    /// 팩에서 사라지면 이 주석은 **유령 인용**이 되고, 다음 사람이 "근거가 없어졌으니 원장도
    /// 지워도 된다"고 읽는 순간 워커 좌석 주입이 다시 `acl denied: external → worker` 로
    /// 막힌다(= 전 pane 글자 0). 그래서 **원장의 존재 이유는 인자 이름이 아니라 재부모화라는
    /// 사실 자체**임을 여기 명시한다 — `--detach-session` 은 그 사실을 만드는 **현재의 한
    /// 경로**일 뿐이고, 훅이 `nohup`·`&`·`setsid` 중 무엇으로 바꿔 발화해도 재부모화는
    /// 그대로 일어나므로 이 원장은 계속 필요하다.
    /// 두 파일의 인용 정합(플래그와 근거 주석의 동시 존재 ∨ 동시 부재)은 팩 검체
    /// `H-DOC-10`(`cysjavis-pack/bin/tests/run_bootstrap_health.py`)이 기계 대조한다.
    pub create_caller: Mutex<HashMap<u64, CreateCallerEntry>>,
    pub ledger: Mutex<HashMap<u32, LedgerEntry>>,
    /// 역할 레지스트리: role → surface_id (launch-agent가 등록, --to <role> 주소 해석에 사용)
    pub roles: Mutex<HashMap<String, u64>>,
    /// ★불사의 예외(W2a): 의도적으로 닫힌(surface.close 경유) 역할의 묘비 집합.
    /// close_surface가 role 보유 surface를 닫을 때 추가하고, 역할이 명시적으로 재기동
    /// (launch-agent/claim_role로 role 등록)되면 제거한다("살아있는 역할=묘비 아님" 불변식).
    /// topology.json에 영속돼 콜드부트를 넘어 생존하며, auto-restore·phoenix가 이 집합의
    /// 역할을 절대 재스폰하지 않는다(사고사만 부활, 의도삭제는 좀비 차단). 데몬 기동 시
    /// topology.json에서 로드한다(구 topology=필드 부재→빈 집합=기존 동작 하위호환).
    pub tombstones: Mutex<std::collections::HashSet<String>>,
    /// ★BOOTSTRAP_HARDENING WP-3: 부서(dept) 의도-삭제 묘비 — GUI 삭제 클릭 시점에 base 데몬이
    /// 선기록하는 견고 의도 기록(dept_tombstone.set RPC · 단일 writer=이 데몬). 취약한
    /// bash→python teardown 체인(reg_remove)이 무음 실패해도 리바이버(spawn_org_restore·프론트
    /// 복원)가 이 집합을 게이트로 읽어 삭제 부서를 부활시키지 않는다. 부서 재생성(dept_tombstone.set
    /// remove=true)이 유일 해소 경로. topology.json "dept_tombstones" 키로 영속(부재=빈 집합 하위호환).
    pub dept_tombstones: Mutex<std::collections::HashSet<String>>,
    /// ★W2/A-S1: 묘비 변경 단조 카운터(topology.json 의 tombstones_rev). persist_topology 가 묘비 집합이
    /// 직전 영속본과 달라질 때만 +1 한다. phoenix 는 "rev ≥ 마지막으로 본 rev"일 때만 topology 묘비를 desired 에
    /// 그대로 대입(조건부 replace)해, 부분절단·조작으로 묘비만 빈 파일(rev 부재/역행)을 걸러낸다. 기동 시
    /// disk topology 의 tombstones_rev 를 시드해 재시작을 넘어 단조성을 유지한다.
    pub tombstones_rev: std::sync::atomic::AtomicU64,
    /// persist_topology 가 rev 증가 판정에 쓰는 '직전 영속 묘비 집합'(정렬본). 시드=기동 시 disk 묘비.
    pub last_persisted_tombstones: Mutex<Vec<String>>,
    /// ★R3-1c(0.14.42): persist_topology 직렬화 락 — 스냅샷→rev→원자 쓰기를 한 줄로 세운다(같은 임시 파일
    /// 공유로 인한 찢김·순서 역전 차단). persist_topology 만 잡고, 그 안에서 surfaces·좌석 필드·묘비 락을
    /// 잡는다(락 순서: topology_write → surfaces → 좌석 필드). 다른 곳에서 잡지 않는다.
    /// static 이 아니라 데몬 필드인 이유: 운영 데몬은 하나라 전역과 같고, 검체의 격리 데몬끼리는 줄 세우지 않는다.
    pub topology_write: Mutex<()>,
    /// A4578 A5 P4: set by [`crate::governance::freeze_for_stop`]: nothing is saved, declared dead or answered any more.
    pub stopping: AtomicBool,
    /// A4578 S1-R1 R1/R2/H1: the seats held for this daemon life (login folder unknown); a leaf lock (nothing taken inside).
    pub b2_held: Mutex<crate::governance::B2Held>,
    /// 적대검증 벡터-9 방어심화: master role이 현재 보유 surface로 (재)claim된 epoch초.
    /// master surface가 죽는 윈도우에 다른 노드가 claim_role("master")로 합법 승계 → 즉시
    /// approval.sign으로 위험명령을 정당 서명할 수 있다. 이 값으로 갓 승계한 master의 서명을
    /// 쿨다운(SIGN_COOLDOWN_SECS) 동안 동결해 승계-윈도우 남용을 차단한다. master가 부재/해제되면
    /// None. ★단일UID·신뢰노드 모델에선 claim_role 자체가 권한 메커니즘이라 legit/usurper를
    /// 암호학적으로 완전 구분 불가 — 이건 윈도우 축소·탐지(방어심화)이지 암호보증이 아니다.
    pub master_claimed_at: Mutex<Option<f64>>,
    pub feed_items: Mutex<Vec<FeedItem>>,
    pub feed_waiters: Mutex<HashMap<String, tokio::sync::oneshot::Sender<String>>>,
    /// ★GUI 오퍼레이터 승인(오너 2026-07-15): 기동 시 재발급되는 오퍼레이터 토큰 —
    /// state_dir의 `operator.token`(unix 0600) 파일과 동일 값. feed.reply가 이 값과 일치하는
    /// `operator_token` 파라미터를 받으면 §3.2 자기승인 가드를 면제한다(GUI Allow가 pgid 각인·
    /// surface 미귀속 fail-closed에 오탐 차단되던 결함 수리). 첨부 주체는 GUI Tauri 백엔드
    /// 유일 — 공용 cys CLI 무첨부는 워커의 **우발적** 면제만 차단한다(의도적 동일사용자
    /// 프로세스는 토큰 파일을 읽어 raw RPC로 우회 가능 — M11 수준·사고 방지용, 암호학적 방어
    /// 아님). 발급·기록 실패 시 None(면제 경로 비활성=기존 동작) — 부트체인 비치명.
    pub operator_token: Option<String>,
    /// feed.jsonl append 직렬화 락 — write_all이 짧은 write로 쪼개져도 한 줄 전체가
    /// 한 임계영역에서 쓰이게 보장한다. O_APPEND의 원자성은 단일 write() 콜 단위라,
    /// 대용량 body가 분할 write되면 다른 동시 appender의 라인이 끼어들어 JSONL이
    /// 손상되고 복원(replay)에서 pending 항목이 무음 유실될 수 있다.
    pub feed_persist_lock: Mutex<()>,
    /// 큐 WAL(P7): 미배달 `--queued` 메시지의 데몬 재기동 생존분(queue-state.json replay).
    /// 라이브 큐는 surface.pending_queue(휘발)이고, 이건 재시작을 넘긴 스냅샷이다 —
    /// queue.list가 라이브 큐와 함께 노출한다. id 우선(레거시는 mid)으로 이중 replay를 dedup한다.
    ///
    /// ★G1(W2-C) 비타입 경로 수동 감사 4지점: 원소가 serde_json::Value라 QueueEntry 필드
    /// 추가·변경이 **컴파일러 강제 밖**이다 — QueueEntry 스키마를 만질 때 아래 4곳을 손으로
    /// 감사하라(한 곳이라도 빠지면 신 필드가 조용히 결손된다):
    ///   ① 초기화 — load_queue_state(레거시 합성: id/seq/enqueued_at 전 항목 보장)
    ///   ② persist 병합 — persist_queue_state의 restored 잔존분 append(Value 통짜 복제)
    ///   ③ rehome — rehome_restored_queue의 Value→QueueEntry 되살림(필드 관통)
    ///   ④ queue.list restored 노출 — handlers.rs "queue.list"의 restored 행(신규 열 결손 방지)
    pub restored_queue: Mutex<Vec<serde_json::Value>>,
    /// ★(0.14.52 · S-a C7a) Partial-write holds by queue entry id, mirrored to `queue-write-holds.json` (see
    /// [`PersistedWriteHold`]); loaded at start so a restored held entry is adopted as held, never handed off again.
    pub write_holds: Mutex<HashMap<String, PersistedWriteHold>>,
    write_holds_persist_lock: Mutex<()>,
    pub(crate) codex_handover_work: Mutex<std::collections::BTreeMap<String, crate::codex_channel::OwnedHandover>>,
    handover_wal_conflicts: std::collections::BTreeSet<String>,
    /// ★(0.14.56 · PKG1-M1 m1) Boot-supervisor pane notices refused at their master/CEO claim (a foreign write or input after the
    /// hand-off): the writer-thread settlement puts them here and the supervisor moves them into its deferred list at its next
    /// retry, within the existing bounds (16 notices, 600 s). Leaf lock.
    pub pane_notice_requeue: Mutex<Vec<crate::boot_supervisor::DeferredPaneNotice>>,
    /// ★(0.14.52 · S-a C7e) Held bodies an earlier daemon run left in `submit-held.json`, disposed once by the first
    /// `handlers::sync_held_bodies` of this run.
    pub held_bodies_restart: Mutex<Vec<PersistedHeldBody>>,
    /// ★(0.14.52 · S-a C7e) The held request ids last written to `submit-held.json` (`None` = not written this run).
    pub held_bodies_written: Mutex<Option<Vec<String>>>,
    /// ★(0153 SEND-HELD FIX 1) Undelivered held bodies whose record line is not on disk yet, oldest first, bounded
    /// ([`HELD_PENDING_MAX`], [`HELD_PENDING_MAX_BYTES`]); the tick retries them. Never typed. Only the record file's own
    /// lock is taken while this one is held.
    pub held_undelivered_pending: Mutex<VecDeque<Value>>,
    /// ★(0.14.31 · WP-5 M) **만료 복원분** — `queue-expired.json`(활성 WAL 과 **다른 파일**)에서
    /// 살아난 만료 항목(Value 통짜). 왜 파일을 가르는가: 만료 항목을 `queue-state.json` 에 함께
    /// 두면 **구 데몬(롤백)** 이 `expired_at` 을 모른 채 활성 큐로 rehome 해 배달한다(codex 설계
    /// 검토 #11 — 신 데몬이 만료시킨 항목을 구 데몬이 되살려 배달하는 경로). 구 데몬은 이 파일을
    /// 읽지 않으므로 만료 항목은 그에게 보이지 않는다. rehome 은 같은 role 의 살아있는 surface
    /// `expired_queue` 로 옮긴다(활성 큐 금지 · §8). `queue.revive`/`queue.drop` 은 여기 남은
    /// 항목도 id 로 조준할 수 있다(살아있는 surface 없이도 관리 가능).
    pub restored_expired: Mutex<Vec<serde_json::Value>>,
    /// ★G1(W2-A): QueueEntry.seq 발급 카운터 — boot 내 단조. 시드 = WAL(load_queue_state)
    /// 복원 항목들의 max(seq)+1(WAL 부재 시 1). 발급 단일 지점 = next_queue_entry.
    /// EventBus seq와 분리 — 이벤트 발행과 enqueue는 1:1이 아니고, '살아있는 항목 대비 단조'는
    /// WAL max 시드만으로 성립해 별도 영속 파일이 불필요(최소 침습).
    pub queue_seq: AtomicU64,
    pub(crate) queue_quarantine: Option<Arc<crate::queue_quarantine::Runtime>>,
    pub(crate) endpoint_lock_error: Option<String>,
    fallback_queue_held: AtomicBool,
    fallback_quarantine_fault: Option<String>,
    fallback_completed_intents: Option<std::collections::BTreeSet<(PathBuf, String)>>,
    /// ★G1(W2-A): persist_queue_state 직렬화 락(feed_persist_lock 관례 동형). watchdog 스레드와
    /// tokio 핸들러가 동시에 호출할 수 있는데 write_json_atomic의 tmp 이름이 고정이라 동시 쓰기가
    /// 파일을 파손할 수 있다 — G1 이후 WAL은 queue_seq 시드·entry id의 근거라 손상 대가가 크다.
    pub queue_persist_lock: Mutex<()>,
    /// ★(0.14.31 · 리뷰 R5 · codex major) **직전에 `queue-expired.json` 에 실제로 쓴 id 집합.**
    ///
    /// 두 파일을 각각 원자 치환하는 것만으로는 **두 치환 사이의 크래시**가 항목을 지운다 —
    /// 활성→만료 이동에서 활성 파일이 먼저 그것을 잃고 만료 파일이 아직 그것을 얻지 못한 창이다.
    /// 수리는 **목적지 먼저**다([`Daemon::persist_queue_state`]): 만료 파일을 먼저 쓰고 활성 파일을
    /// 나중에 쓴다. 그러면 반대 방향(만료→활성 `queue revive`)이 같은 이유로 깨지므로, 만료 파일을
    /// 쓸 때 **이번에 활성으로 돌아간 항목을 한 벌 남겨 둔다**(중복은 복구 가능 · 유실은 아니다).
    /// 그 "남길 대상" 을 알려면 **직전에 만료 파일에 무엇이 있었는지**를 알아야 하고, 이 집합이
    /// 그 기억이다(시작 시 디스크 만료 파일에서 시드).
    pub queue_expired_persisted: Mutex<std::collections::HashSet<String>>,
    /// ★(0.14.31 · WP-5 M) 직전 큐 틱(`governance::queue_expiry_pass`) 시각(epoch) — pause 누적
    /// (`QueueEntry::paused_total_secs`)의 델타 시계. `None` = 아직 틱 없음(첫 틱 델타 0). 틱 간
    /// 실제 경과로 재므로 틱 주기가 바뀌거나 늘어져도 누적이 틀어지지 않는다.
    pub queue_tick_at: Mutex<Option<f64>>,
    /// Row 22: how long (s) a role with waiting messages has had no seat, and whether that was told. Memory only: after a restart the
    /// seats get the same time to come back.
    pub(crate) role_vacancy: Mutex<HashMap<String, (f64, bool)>>,
    /// ★(0.14.31 · 리뷰 R1 · codex blocking) **큐 WAL 미영속 표식** — `persist_queue_state` 의
    /// 어느 단계든 실패하면 선다. watchdog 틱(`governance::deliver_queued` 머리)이 이 표식을 보고
    /// **큐 변경이 없어도** 재시도한다.
    ///
    /// 【무엇이 틀렸었나】 enqueue 는 `persist_queue_state()` 를 부른 뒤 곧바로 `queued:true` 를
    /// 돌려준다. 그런데 그 안에서 `queue-expired.json` 치환이 실패하면 활성 파일은 **쓰이지 않고**
    /// 조용히 돌아왔고, 그 뒤로 큐 변경이 없으면 재시도할 기회가 영영 오지 않았다 — 데몬이 죽으면
    /// 승인된 메시지가 사라진다(일시적 공유 위반·권한 오류만으로 유실). 표식 + 틱 재시도는
    /// 유실 창을 "실패 후 다음 틱(≤5s) 안의 크래시" 로 줄이고, 응답에는 `durable` 로 사실을 싣는다.
    pub queue_persist_dirty: AtomicBool,
    /// ★(0.14.43 · C5) `queue-blocked.json`(막힘 사유 영속 파일 — `queue-state.json` 과 같은 폴더) **마지막 기록의 서명**
    /// (좌석·사유·사유 시작 시각 — `governance::queue_blocked_sig`). `None` = 이 부트에서 아직 쓰지 않았다(첫 큐 틱이 1회 쓴다 —
    /// 막힌 좌석이 없으면 빈 목록: 낡은 파일이 '지금 막힘' 으로 읽히지 않게). 기록은 큐 틱(단일 watchdog 흐름)에서만 한다.
    pub queue_blocked_sig: Mutex<Option<String>>,
    /// ★(0.14.43 · C5) 사유 파일 **강제 기록 요청** — 기아 경보(`queue.starved`)를 낸 틱·쓰기 실패 뒤에 선다. 큐 틱 끝이 소비한다.
    pub queue_blocked_dirty: AtomicBool,
    /// ★(0.14.43 · RQFIX I-1) 사유 파일 **쓰기 실패 억제 상태** — 실패하면 다음 재시도를 60초 뒤로 미루고(그 사이 틱은 좌석 진단·기록·로그를 하지 않는다) 마지막 실패 로그의
    /// (오류 문구, 시각)을 기억해 같은 오류를 60초 안에 다시 찍지 않는다. 성공하면 비운다. **leaf 락**(잡은 채 다른 락을 잡지 않는다 · 큐 틱 단일 흐름에서만 쓴다).
    pub queue_blocked_retry: Mutex<QueueBlockedRetry>,
    /// ★(0.14.43 · RQFIX I-9) 이 부트에서 사유 파일의 **이전 세대 보존**(`queue-blocked.prev.json`)을 이미 시도했는가 — 부트당 한 번(첫 기록 직전).
    pub queue_blocked_prev_rotated: AtomicBool,
    /// ★(0.14.31 · 독립 판정 triage X4) **부팅이 큐 WAL 을 온전히 복원하지 못했다.**
    /// `queue_wal_durable`(=마지막 쓰기가 디스크에 닿았는가)과 **다른 사실**이다: 이 비트는
    /// "지금 메모리에 있는 큐가 재기동 이전의 전부인가" 를 말한다. false 로 시작하지 않고
    /// 부팅 판독에서 정해지며, 이후의 성공적인 쓰기가 지우지 않는다(그 쓰기는 복원하지 못한
    /// 내용을 되살리지 못한다). 소비자: `alert_route` 의 인계 조정 — 큐에 없다는 관측을
    /// "큐가 소비했다" 로 읽는 판단을 이 비트가 막는다.
    pub queue_restore_incomplete: AtomicBool,
    /// ★(0.14.31 · 수렴 R2 · triage X4 잔여) **판독하지 못했는데 옆으로 치우지도 못한 WAL 이름.**
    /// `queue_restore_incomplete` 는 살아남은 인계 사본을 지키지만 **읽지 못한 WAL 자체**는
    /// 지키지 못한다: 보존이 실패한 뒤에도 `persist_queue_state` 는 30초마다 그 이름 위에
    /// (비었거나 부분 복원된) 메모리 큐를 원자 치환했고, 그 순간 마지막 사본이 사라졌다.
    /// 이 집합이 비어야 그 이름에 대한 쓰기가 허용된다 — 매 영속이 보존을 다시 시도한다.
    pub queue_wal_unpreserved: Mutex<std::collections::BTreeSet<&'static str>>,
    pub config: Config,
    pub socket_path: PathBuf,
    /// ★(0.14.52 · S-a) Writer request journal ([`WRITER_JOURNAL_FILE`]), opened on first use.
    pub writer_journal: Mutex<Option<Arc<crate::agent_write::FileJournal>>>,
    /// Requests an earlier daemon run left `writing` without a terminal (restore as PartialUnknown).
    pub writer_inconclusive: Mutex<Vec<crate::agent_write::Inconclusive>>,
    pub incarnation: String,
    pub started_at: f64,
    /// ★(0.14.31 · 리뷰 R1 · codex major) **단조 기동 기준점**. `started_at`(epoch)은 벽시계라
    /// NTP 보정·수동 시각 변경에 앞뒤로 뛴다 — 경과시간 창(부트 유예·쿨다운·시간당 상한)을
    /// epoch 차로 재면 "두 시간 앞으로 보정" 한 번에 상한 창이 통째 비고, "하루 뒤로 보정" 은
    /// 300초 유예를 하루로 늘린다. 경과는 이 `Instant` 로만 잰다(epoch 는 보고·영속 전용).
    pub started_instant: std::time::Instant,
    /// 세션 트랜스크립트 FTS 영속 채널 (전용 writer 스레드)
    pub recall_tx: Mutex<std::sync::mpsc::Sender<crate::recall::LineRecord>>,
    /// Test only: the end receipt of this daemon's transcript writer thread.
    #[cfg(all(test))]
    pub(crate) test_recall_end: crate::recall::WriterEnd,
    /// T6 Control Center 소비 트래커 (claude 메시지 누적 — 오늘·최근창·12h 스파크라인).
    pub consumption: Mutex<Consumption>,
    /// T7 E1-3 영속 분석 저장소(analytics.db) — open 실패 시 None(graceful degrade).
    pub analytics: Mutex<Option<rusqlite::Connection>>,
    /// C0 채널 계층 저장소(channels.db) — desired-state·inbox·원장. 무결 필수라 open 실패 시
    /// None(채널 모듈 비활성) — 데몬은 계속 동작한다(순수 추가 계층).
    pub channels: Mutex<Option<rusqlite::Connection>>,
    /// (W4) 전 surface reader 스레드의 vt100 파서 패닉 격리 누적 횟수(데몬 health 신호).
    /// surface별 카운터(Surface::parser_panics)의 데몬 전체 합산 — status(org.status)에 노출한다.
    pub parser_panics_total: AtomicU64,
    /// F-01 (0.14.52) display-only activity cache (observer thread writes, surface.list reads).
    pub activity: crate::activity::ActivityStore,
    /// CC v2 WS-A: 계정 단위 rate limit 집계 상태(뷰·신원 캐시·영속 스로틀) — accounts.rs 전담.
    pub accounts: Mutex<crate::accounts::AccountsState>,
    /// ★0.14.43(B3 · R1F-US): 좌석 설정 폴더 **현재 신원**의 60초 하한 캐시(폴더 → (확인 시각, 신원 상태)) — 좌석 신원 표(`accounts::seat_identity_view`)가 쓴다.
    /// status 폴링·계정 조회(RPC 의 읽기-통과)가 같은 폴더를 초 단위로 다시 stat 하지 않게 한다. **경보 틱(워치독)은 이 캐시를 읽기만 한다** — 신원 파일을 열지도 stat 하지도
    /// 않는다(`accounts::seat_identity_view_cached`). 채우는 것은 상태줄 보고(`usage.report` 귀속 경로)와 RPC 의 읽기-통과 조회다. **말단 락** — 조회·기록 때만 순간 잡고 그 안에서 다른 락을
    /// 잡지 않는다(파일 IO 는 이 락을 쥐지 않은 채). `accounts` 와 겹쳐 쥐지 않는다.
    pub seat_ident_cache: Mutex<crate::accounts::SeatIdentCache>,
    /// ★0.14.43(B3): 경보 틱이 **직전 틱에 신선도 규칙으로 빠뜨려 `fired` 에 붙들어 둔** 경보 키 — `usage.alert_resolved{reason:"stale"}` 를 처음 빠질 때
    /// 한 번만 내기 위한 표식(`governance::check_alerts_with`). 단일 writer(워치독 틱) · 말단 락.
    pub alert_stale_held: Mutex<std::collections::HashSet<String>>,
    /// CC v2 WS-C: learn.status assets(기억·스킬·directives fs 스캔) 60s 캐시 — (계산 시각, 값).
    pub learn_assets_cache: Mutex<Option<(f64, serde_json::Value)>>,
    /// CC v2 WS-C: canonical 학습 상태(~/.cys/state/learn) 쓰기 직렬화 — 데몬 단일 writer 불변식.
    pub learn_write: Mutex<()>,
    /// ★T6: auto-restore가 스폰한 phoenix restore 프로세스의 (pid, start_time) 등록부.
    /// authoritative(타이핑 가드 면제) 게이트의 restore-root allowlist — 이 목록에 있는 pid의
    /// **살아있는 자손만, 복원이 도는 동안만** 면제받는다(RestoreRootGuard가 수명 관리). 콜드부트
    /// phoenix 복원이 launch-agent로 부서장을 fresh-fallback 주입할 때 typing_guard에 막혀 부활이
    /// 실패하던 dept-4 결함을 좁게 연다 — surface.create 임의-cmd 자식·HUD bridge는 이 목록에
    /// 오르지 않으므로 면제 대상이 아니다. (pid, start_time)로 pid 재사용을 fail-closed 구분한다.
    pub restore_roots: Mutex<Vec<(u32, u64)>>,
    /// W3.6 형해화 back-pressure: 발행자(surface)별 승인 (요청 수, 거부 수) 누적. 키=발행
    /// surface id(미상 발행자=0). org.status에 노출 + 임계 초과 시 이벤트·경고 플래그. 인메모리
    /// 세션 카운터(재시작 시 리셋 — 저볼륨·근사 신호라 영속 불요).
    pub approval_stats: Mutex<HashMap<u64, (u64, u64)>>,
    /// W3.2 CEO 자동배달 멱등: 의미 키(kind+title+publisher_surface+body sha256) → 마지막
    /// 배달 epoch. 재발행이 매번 새 request_id를 받아도(id 기준 억제 실패) 같은 의미 요청의
    /// CEO 이중 주입을 억제한다. 인메모리(세션 한정 — 저볼륨).
    pub auto_route_seen: Mutex<HashMap<String, f64>>,
    /// ★(P2 · R3-P2-4 blocker) 부트 감독자 **생존 플래그** — `boot_supervisor::spawn` 이
    /// 롤백 판정을 통과해 태스크를 실제로 기동하기 **직전**에만 set 한다(꺼짐이면 영영 미set).
    ///
    /// 왜 필요한가: 감독자 롤백 노브(`CYS_BOOT_GATES=0`·`CYS_BOOT_SUPERVISOR=0`)는 **데몬
    /// 프로세스의 env** 로 판정되는데, 훅/CLI 는 별개 프로세스라 그 사실을 관측할 수 없다.
    /// 그 상태에서 `boot.enqueue` 가 스풀에 쓰고 성공을 돌리면 훅은 폴백 spawn 을 건너뛰고,
    /// 인텐트는 수명 1800s 동안 아무도 집지 않고 썩는다 — **부트 0회**(재시도 주체 0 의 재생산).
    /// 그래서 enqueue arm 은 이 플래그 미set 이면 스풀에 쓰지 않고 typed 오류("supervisor_off")
    /// 를 돌려 훅이 종전 spawn 폴백(legacy)을 타게 한다.
    ///
    /// 정직한 한계(R3-P2-4 잔여 위험): 기동 **후** 매 틱 패닉 등으로 실질 무능해진 감독자는 이
    /// 플래그로 잡히지 않는다 — `boot_supervisor.tick_panic` 이벤트가 보조 관측이고, 인텐트
    /// 수명(1800s)이 피해 상한이다.
    pub supervisor_alive: AtomicBool,
    /// (B3 · 명세 §3-3) **진행 중인 부트 런** — 감독자가 스폰 직전에 등록하고, 러너가
    /// `hb`·`progress_step` 을 갱신하며, fence 판정과 side-effect RPC 의 CAS 근거가 된다.
    ///
    /// `Option` 하나인 이유는 계약이다: 레인당 실행은 **항상 ≤1**(G1). 여럿을 표현할 수 있게
    /// 두면 그 불변식이 자료구조에서 사라지고, 그때부터는 주석만 남는다.
    /// ★B4-1(A18 [2]) **레인별** 활성 런 표 — 키는 레인이다.
    ///
    /// 종전에는 `Option` 하나였고 등록이 무조건 덮어쓰기였다. 그러면 이미 활성인 런이 조용히
    /// 표에서 지워져 **관측 밖 고아**가 된다(fence 도 admission 도 세지 못한다). G1 은 "레인당
    /// 실행 ≤1" 이지 "전역 1" 이 아니므로, 레인을 키로 두면 그 불변식을 자료구조가 지고
    /// 서로 다른 레인의 동시 진행도 정직하게 표현된다.
    pub boot_run_active: Mutex<std::collections::HashMap<String, BootRunActive>>,
    /// ★(0.14.31 · WP-3 B) 데몬 alert → CSO inbox 라우터의 상태(쿨다운·시간당 상한·미해결 집합).
    ///
    /// **전용 락이다** — 큐 계열 락 순서 규약(restored_queue → surfaces → pending_queue) **밖**에
    /// 있고, 이 락을 쥔 채 다른 락을 잡지 않는다(그래서 어떤 락쌍도 만들지 않는다). 반대 방향도
    /// 금지: pending_queue·surfaces 가드를 쥔 채 이 락을 잡지 마라(`org.status` 는 surfaces 가드를
    /// 놓은 뒤에 잡는다). 자세한 계약은 [`crate::alert_route`] 모듈 주석.
    pub alert_route: Mutex<crate::alert_route::RouteState>,
    /// (B3-2R ⑥·④ⓓ) fence 된 런의 원장 — **회수하지 못한 고아**의 목록이다(무kill 계약).
    /// 길이가 곧 admission 상한의 분모다. 유계는 감독자가 [`crate::boot_supervisor`] 에서 건다.
    pub boot_fenced: Mutex<Vec<FencedRun>>,
    // 「스스로 해결」(0.15.0 · TRACKS §6.2) — 승인 표(T5b) · 좌석별 주인 입력 기록(T3/T4) · 준비 플래그와 그 시각(T6 · ms, 0 = 미준비)
    //   · 작업 틱 시각(T6 · ms, 0 = 없음)과 단일 비행 플래그 · 수리별 뮤텍스(G6 · 메모리 전용). 기본값은 생성자 하나에서만 정한다.
    //   (allow(dead_code): T0 골격에서는 아직 읽는 곳이 없다 — 채우는 트랙이 읽기 시작해도 이 줄은 그대로 둔다.)
    #[allow(dead_code)]
    pub repair_approvals: Mutex<crate::repair::ApprovalTable>,
    #[allow(dead_code)]
    pub repair_prompt_origin: Mutex<std::collections::HashMap<u64, crate::repair::PromptOrigin>>,
    #[allow(dead_code)]
    pub listener_ready: AtomicBool,
    #[allow(dead_code)]
    pub ready_since: AtomicU64,
    #[allow(dead_code)]
    pub repair_last_tick: AtomicU64,
    /// A7135 C: how many looks at all seats (`governance::refresh_seat_cache`) are finished. A reader of `seat` can tell a new look from an old one.
    pub seat_looks: AtomicU64,
    #[allow(dead_code)]
    pub repair_tick_running: AtomicBool,
    #[allow(dead_code)]
    pub repair_mutexes: Mutex<std::collections::HashMap<String, Arc<Mutex<()>>>>,
}

/// (B3 · §3-3) 진행 중인 부트 런의 관측 표. **데몬 인메모리**다 — 영속 소유권은 스풀 인텐트
/// 파일(`state`·`generation`)이 갖고, 이 표는 그 위에 얹히는 살아있는 관측이다.
#[derive(Clone, Debug, PartialEq)]
pub struct BootRunActive {
    /// 스풀 인텐트 id(=decl_id).
    pub intent: String,
    /// 이 런의 lease 세대. 러너의 side-effect RPC 는 이 값으로 CAS 된다.
    pub generation: u32,
    /// 이 런이 담당하는 역할들. **현재는 비어 있다** — 채우는 주체가 §2-7 러너(B4)다.
    pub roles: Vec<String>,
    /// 러너의 마지막 생존 신고(epoch 초).
    ///
    /// ★등록 시각으로 초기화하고, `started` 와 **같은 값이면 '한 번도 보고하지 않았다'** 는
    /// 뜻이다(그 구별이 fence 발효 조건이다 — [`crate::boot_supervisor::fence_verdict`]).
    pub hb: f64,
    /// 러너가 보고한 단계 이름. 이 값이 변하지 않는 동안이 진행 정체의 척도다(ⓑ · B3-3).
    ///
    /// ★[`BootRunActive::progress_at`] 과 **반드시 함께** 움직인다. 한쪽만 갱신하면 진행 중인
    /// 런이 등록 시각 기준으로 정체처럼 보여 **건강한 부트가 잘린다** — 이 저장소가 반복해서
    /// 맞은 계급이라 소스핀이 그 짝을 강제한다
    /// ([`crate::boot_supervisor`] 의 `progress_axis_is_wired_at_the_call_site_and_moves_in_pairs`).
    pub progress_step: String,
    /// (B3-3 · §2-6 ⓑ) [`BootRunActive::progress_step`] 이 **마지막으로 바뀐** 시각(epoch 초).
    ///
    /// 등록 시각(= `started`)으로 초기화한다. 정체 판정의 기준은 이 값이지만, 단계 이름이 비어
    /// 있는 동안 — 즉 **한 번도 보고하지 않은 동안** — 은 발효하지 않는다. `hb <= started` 가 ⓐ
    /// 에서 하는 역할과 **동형**이다: '멎었다'와 '보고 배선이 아직 없다'를 구별하지 못하는 신호로
    /// 파괴적 조치를 하면 안 된다. 보고 주체가 §2-7 러너(B4)라 지금은 항상 비어 있다.
    pub progress_at: f64,
    /// 이 세대가 시작된 시각(epoch 초) — 절대 마감의 기준(ⓒ · B3-3).
    pub started: f64,
    /// (B3-2R ④ⓑ) 낳은 프로세스의 pid. **관측용이지 종료용이 아니다** — 이 데몬은 아무것도
    /// 죽이지 않는다. 고아가 생겼을 때 사람이 `cys ps`·watchdog 으로 **찾아갈 수 있게** 싣는다.
    pub pid: Option<u32>,
    /// (R3 #2 · codex) **재시작마다 유일한 영속 epoch** — lease identity 의 한 축이다.
    ///
    /// generation 만으로는 ABA 를 막지 못한다: 데몬이 재시작하면 이 표가 비고 세대가 되감길 수
    /// 있어 옛 러너의 (intent, generation) 이 새 런의 그것과 **우연히 같아질** 수 있다. epoch 가
    /// 그 재사용을 끊는다. 디스크에 영속하므로 재시작을 건너뛰지 않는다.
    pub epoch: u64,
}

/// (B3-2R ⑥) **fence 된 런의 별도 원장**. terminal 과 섞지 않는다 — terminal 은 '이 인텐트가
/// 어떻게 끝났는가' 하나뿐인데, fence 된 시도는 끝난 것이 아니라 **소유권을 잃은 것**이라
/// 같은 칸에 쓰면 마지막 하나만 남고 앞의 이력이 사라진다(codex⑤).
///
/// 이 목록은 동시에 **전역 admission 상한의 분모**다(④ⓓ): 무kill 이라 fence 된 러너는 살아
/// 있을 수 있고, 그 미회수 고아 수가 새 스폰을 막는 근거가 된다.
#[derive(Clone, Debug, PartialEq)]
pub struct FencedRun {
    pub intent: String,
    /// (R3 #9) 유일 키의 한 축 — 재시작 전후를 가른다.
    pub epoch: u64,
    pub generation: u32,
    pub pid: Option<u32>,
    pub why: &'static str,
    pub at: f64,
}

impl FencedRun {
    /// (R3 #9) **중복 방지 키** — 같은 (intent, epoch, generation) 을 두 번 기록하지 않는다.
    /// 중복이 들어가면 admission 분모가 부풀어 부트가 이유 없이 멈춘다.
    pub fn key(&self) -> (&str, u64, u32) {
        (self.intent.as_str(), self.epoch, self.generation)
    }
}

/// ★T6 RAII: auto-restore가 스폰한 phoenix restore 프로세스를 restore_roots에 등록하고, Drop에서
/// **반드시** 제거한다. 이 수명이 authoritative 면제의 유일한 창 — 정상 종료·early return·panic
/// unwind 모든 경로에서 Drop이 등록 해제를 보장해 복원 종료 후 잔존 자손이 면제받는 것을 막는다.
/// Mutex poison에도 안전하게 제거한다(lock().unwrap_or_else(into_inner)).
pub(crate) struct RestoreRootGuard {
    daemon: Arc<Daemon>,
    pid: u32,
    start_time: u64,
}

impl RestoreRootGuard {
    /// 등록 즉시 push. 호출측은 **Some(start_time)을 얻은 뒤에만** 생성한다(None은 등록 금지).
    pub(crate) fn new(daemon: Arc<Daemon>, pid: u32, start_time: u64) -> Self {
        daemon
            .restore_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((pid, start_time));
        Self {
            daemon,
            pid,
            start_time,
        }
    }
}

impl Drop for RestoreRootGuard {
    fn drop(&mut self) {
        let mut roots = self
            .daemon
            .restore_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // 자신의 (pid, start_time) 항목 하나만 제거 — 같은 pid 다중 등록에도 정확히 한 개만.
        if let Some(i) = roots
            .iter()
            .position(|&(p, s)| p == self.pid && s == self.start_time)
        {
            roots.remove(i);
        }
    }
}

/// 단일 pid의 현재 start_time(초)만 조회 — pid 재사용 식별(캐시 히트·restore-root 재검증)용
/// 경량 lookup. (T6에서 handlers.rs→state.rs로 이동해 게이트·caller_cache가 단일 구현을 공유한다.)
///
/// ★(D-2 · 0.14.42) macOS 는 pid 단위 경량 판독(`peer_start_time_fast` — PROC_PIDTBSDINFO 1회),
/// 그 밖의 OS 와 노브 `CYS_PROC_PROBE_FAST=0` 은 종전 sysinfo 판독(`peer_start_time_legacy`).
/// 기록 쪽(워크·auto-restore restore_root 등록·record_create_caller)과 비교 쪽(캐시 히트 가드·
/// creator_matches·restore-root 게이트)이 한 데몬 수명 안에서 **같은 판독기**를 쓴다(노브는
/// 기동 때 고정). 두 판독기의 값은 같은 커널 필드(pbi_start_tvsec)다.
pub(crate) fn peer_start_time(pid: u32) -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        if proc_probe_fast_enabled() {
            return peer_start_time_fast(pid);
        }
    }
    peer_start_time_legacy(pid)
}

/// 종전 판독기(전 OS) — sysinfo `ProcessesToUpdate::Some` 단일 pid 새로고침.
pub(crate) fn peer_start_time_legacy(pid: u32) -> Option<u64> {
    let mut sys = sysinfo::System::new();
    let p = sysinfo::Pid::from_u32(pid);
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p]), true);
    sys.process(p).map(|proc| proc.start_time())
}

/// macOS 경량 판독기 — `proc_brief` 의 start_time(부재·좀비 = None, 타 사용자 = Some(0) · legacy 와 같다).
#[cfg(target_os = "macos")]
pub(crate) fn peer_start_time_fast(pid: u32) -> Option<u64> {
    proc_brief(pid).map(|b| b.start_time)
}

/// ★(D-1a · 0.14.42 WP-transport) 호출자 신원 워크용 **pid 단위 경량 판독** — macOS 전용.
///
/// 종전 워크는 새 pid 요청마다 `sysinfo::System::new() + refresh_processes(All)` 로 **전 프로세스
/// 표**를 읽었다(proc_listallpids 3회 + rayon 병렬 전 pid × 여러 syscall · 실측 CPU 41~58ms/회).
/// 워크가 실제로 쓰는 값은 ≤32개 pid 의 parent·start_time 뿐이고 둘 다 `PROC_PIDTBSDINFO` 한 번
/// (`pbi_ppid`·`pbi_start_tvsec`)에서 나온다. 그래서 조상 깊이만큼만 pid 단위 syscall 을 부른다.
///
/// 존재 판정식은 sysinfo 0.33.1 `create_new_process`(macos/process.rs:349-392)와 **같다**
/// (`decide_brief` · 8칸 진리표 검체가 박제). Windows·Linux 는 legacy(sysinfo) 경로 그대로다.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProcBrief {
    /// 부모 pid — `pbi_ppid == 0` 이면 None(sysinfo `get_parent` 와 같다). 타 사용자(bsd 판독
    /// 불가) 프로세스도 None.
    pub(crate) parent: Option<u32>,
    /// `pbi_start_tvsec`(epoch 초) — pid 재사용 식별자. 타 사용자 프로세스는 0(sysinfo 와 같다).
    pub(crate) start_time: u64,
    /// ★(0.15.0 「스스로 해결」 RULINGS M4 / O5 · T3) 제어 터미널 장치 번호 — **같은** `PROC_PIDTBSDINFO`
    /// 판독의 `e_tdev`(추가 시스템 콜 없음). 터미널 없음(`NODEV` = u32::MAX)·0·bsd 판독 불가 = None.
    /// 호출자 신원 워크의 터미널 폴백(`handlers::walk_caller_ancestry`)과 수리 모듈의 '사람' 판정이 읽는다.
    /// sysinfo 에는 대응 값이 없다(legacy 판독은 늘 None).
    pub(crate) tdev: Option<u32>,
}

/// 존재·필드 **순수 판정**(sysinfo `create_new_process` 와 같은 식).
/// · bsd=Some: pidpath 성공 ∨ KERN_PROCARGS2 성공이면 존재, 아니면 부재(좀비·권한 없음).
/// · bsd=None(타 사용자·권한 없음): pidpath 성공이면 존재(parent None · start 0), 아니면 부재.
///   이 분기에서는 KERN_PROCARGS2 를 부르지 않는다(sysinfo 도 부르지 않는다).
/// OR 의 평가 순서는 sysinfo(procargs2 먼저)와 다르다 — pidpath 가 더 싸서 먼저 본다. 값은
/// 교환법칙으로 같고, 차이는 µs 단위 판독 시각뿐이다(스냅샷 경주와 같은 부류).
#[cfg(target_os = "macos")]
pub(crate) fn decide_brief(
    bsd: Option<(u32, u64)>,
    pidpath_ok: bool,
    procargs2_ok: impl FnOnce() -> bool,
) -> Option<ProcBrief> {
    match bsd {
        Some((ppid, start_time)) => {
            if pidpath_ok || procargs2_ok() {
                Some(ProcBrief { parent: (ppid != 0).then_some(ppid), start_time, tdev: None })
            } else {
                None
            }
        }
        None => pidpath_ok.then_some(ProcBrief { parent: None, start_time: 0, tdev: None }),
    }
}

/// pid 하나의 (parent, start_time) — 부재·좀비·판독 불가는 None. syscall 은 최대 4회
/// (bsdinfo 1 · pidpath 1 · pidpath 실패 시에만 KERN_PROCARGS2 크기·본문 2).
/// unwrap·인덱싱·락·스레드 없음. 음수로 캐스트되는 pid 는 syscall 실패 → None.
#[cfg(target_os = "macos")]
pub(crate) fn proc_brief(pid: u32) -> Option<ProcBrief> {
    let cpid = pid as libc::c_int;
    // ① PROC_PIDTBSDINFO — 0 초기화한 proc_bsdinfo 에 **정확한 크기**를 넘기고, 반환값이 그 크기일
    //    때만 유효(sysinfo get_bsd_info 와 같다).
    // SAFETY: proc_bsdinfo 는 정수·c_char 배열뿐이라 0 비트 패턴이 유효하다. 커널은 buffersize
    // (= 구조체 크기) 이하만 쓴다. 포인터는 이 스택 지역 변수를 가리키고 호출 동안 살아 있다.
    let bsd = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let n = libc::proc_pidinfo(
            cpid,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut libc::proc_bsdinfo as *mut libc::c_void,
            size,
        );
        (n == size).then_some((info.pbi_ppid, info.pbi_start_tvsec, info.e_tdev))
    };
    // ★(0.15.0 M4) 제어 터미널 — 같은 bsdinfo 판독의 `e_tdev`(NODEV = (dev_t)-1 → u32::MAX).
    let tdev = bsd.and_then(|(_, _, t)| (t != u32::MAX && t != 0).then_some(t));
    let bsd = bsd.map(|(ppid, start, _)| (ppid, start));
    // ② proc_pidpath — 고정 스택 버퍼(PROC_PIDPATHINFO_MAXSIZE=4096), 반환 >0 이면 성공.
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: 버퍼 길이를 그대로 bufsize 로 넘긴다 — 커널은 그 이하만 쓴다. 내용은 읽지 않는다.
    let pidpath_ok = unsafe {
        libc::proc_pidpath(cpid, path.as_mut_ptr() as *mut libc::c_void, path.len() as u32) > 0
    };
    decide_brief(bsd, pidpath_ok, || procargs2_ok(cpid)).map(|b| ProcBrief { tdev, ..b })
}

/// ③ KERN_PROCARGS2 폴백(bsd=Some ∧ pidpath 실패일 때만 호출된다) — 크기 조회 뒤 **커널이 알려준
/// 크기**의 0 초기화 힙 버퍼(len=sz, set_len 없음)로 본문을 조회하고, 성공 ∧ sz>0 이면 true.
/// 버퍼 내용은 읽지 않는다(sysinfo get_process_infos 의 성공 조건과 같다).
#[cfg(target_os = "macos")]
fn procargs2_ok(cpid: libc::c_int) -> bool {
    let mut mib: [libc::c_int; 3] = [libc::CTL_KERN, libc::KERN_PROCARGS2, cpid];
    let mut size: libc::size_t = 0;
    // SAFETY: oldp=null 크기 조회 — 커널은 size 에만 쓴다. 이어 len==size 인 Vec 을 넘기고
    // oldlenp 에 같은 size 를 준다 — 커널은 그 이하만 쓰고 실제 길이를 size 에 돌려준다.
    unsafe {
        if libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        ) == -1
        {
            return false;
        }
        let mut buf = vec![0u8; size];
        if libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr() as *mut libc::c_void,
            &mut size,
            std::ptr::null_mut(),
            0,
        ) == -1
        {
            return false;
        }
    }
    size > 0
}

/// ★(perf R3-6 · 0.14.42) pid 하나의 **지금** 작업 디렉터리 — macOS 전용 pid 단위 경량 판독(`proc_brief` 와
/// 같은 계열 · 같은 노브). surface.list · org.status · 좌석 회수 호출자 축의 `live_cwd` 가 이것을 쓴다
/// (handlers.rs `live_cwds`).
///
/// sysinfo 0.33.1 의 cwd 조회(`get_cwd_root` → `convert_node_path_info` → `cstr_to_rust_with_size`,
/// macos/process.rs:430-465 · unix/utils.rs:10-35)와 **같은 syscall · 같은 변환**이다:
/// `PROC_PIDVNODEPATHINFO` 반환 < 1 이면 None · `pvi_cdir` 의 `vst_dev == 0` 이면 None ·
/// `vip_path`(MAXPATHLEN 바이트) 안에서 첫 NUL 까지 · UTF-8 이 아니면 None.
/// 다른 점은 전 프로세스 표(`proc_listallpids`)와 좌석 argv·env 전체(`KERN_PROCARGS2`)를 읽지 않는다는
/// 것이다. 그래서 두 번째 `proc_listallpids` 가 추정치 이상을 채우면 표 전체가 비던 sysinfo 경합
/// (get_proc_list None → 전 좌석 cwd 결측)도 없다.
/// 실패 방향: 부재 · 좀비 · 타 사용자 · 비 UTF-8 은 None('모름') — sysinfo 와 같은 방향이다.
/// unwrap·인덱싱·락·스레드 없음. i32 를 넘는 pid 는 `try_from` 실패 → None.
#[cfg(target_os = "macos")]
pub(crate) fn proc_cwd(pid: u32) -> Option<String> {
    let cpid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: proc_vnodepathinfo 는 정수·c_char 배열뿐이라 0 비트 패턴이 유효하다. 커널은 buffersize
    // (= 구조체 크기) 이하만 쓴다. 포인터는 이 스택 지역 변수를 가리키고 호출 동안 살아 있다.
    let vpi = unsafe {
        let mut vpi: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
        let n = libc::proc_pidinfo(
            cpid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            &mut vpi as *mut libc::proc_vnodepathinfo as *mut libc::c_void,
            size,
        );
        if n < 1 {
            return None;
        }
        vpi
    };
    let node = &vpi.pvi_cdir;
    if node.vip_vi.vi_stat.vst_dev == 0 {
        return None;
    }
    // libc 는 MAXPATHLEN(1024) 경로를 `[[c_char; 32]; 32]` 로 선언한다 — 평탄화해 첫 NUL 까지.
    let raw: Vec<u8> = node
        .vip_path
        .iter()
        .flatten()
        .map(|c| *c as u8)
        .take_while(|b| *b != 0)
        .collect();
    String::from_utf8(raw).ok()
}

/// 노브(순수) — `CYS_PROC_PROBE_FAST` 값이 정확히 "0" 일 때만 legacy(sysinfo) 판독으로 돌아간다.
/// ''·'false'·'off' 는 fast 를 유지한다(끄는 값은 하나뿐 — reap_exited_enabled 관례).
/// 범위(macOS 경량 판독 전부 · 한 손잡이): 호출자 신원 워크(`proc_brief`) · start_time 판독
/// (`peer_start_time`) · 좌석 셸 cwd(`proc_cwd` — perf R3-6). 끄면 셋 다 종전 sysinfo 경로로 돌아간다.
#[cfg(target_os = "macos")]
pub(crate) fn proc_probe_fast_enabled_from(v: Option<&str>) -> bool {
    v.map_or(true, |v| v != "0")
}

/// 노브 판독 — 호출할 때마다 env 를 읽는다(하우스 관례). 실행 중 데몬의 env 를 바꿀 수단은 없으므로
/// 운영 의미는 **기동 때 정해지는 선택**이다(적용 = cysd 재기동).
#[cfg(target_os = "macos")]
pub(crate) fn proc_probe_fast_enabled() -> bool {
    proc_probe_fast_enabled_from(std::env::var("CYS_PROC_PROBE_FAST").ok().as_deref())
}

/// ★(D-1a 검체) pid 단위 경량 판독 `proc_brief` 가 sysinfo(legacy) 와 **같은 존재·필드 판정**을
/// 내는지 잰다. macOS 전용(fast 판독기가 macOS 에만 있다) — 모듈 전체를 안쪽 cfg 로 가둔다.
#[cfg(test)]
mod proc_brief_tests {
    #![cfg(target_os = "macos")]
    use super::*;
    use std::cell::Cell;
    use std::collections::BTreeSet;

    /// sysinfo 0.33.1 `create_new_process`(macos/process.rs:349-392)의 존재·필드 식 **사본 오라클**.
    /// bsd=Some → procargs2 ∨ pidpath 면 존재(parent=ppid≠0, start=pbi_start_tvsec),
    /// bsd=None → pidpath 면 존재(parent None · start 0), 아니면 부재.
    fn sysinfo_model(bsd: Option<(u32, u64)>, pidpath: bool, procargs2: bool) -> Option<ProcBrief> {
        match bsd {
            None => {
                if pidpath {
                    Some(ProcBrief { parent: None, start_time: 0, tdev: None })
                } else {
                    None
                }
            }
            Some((ppid, st)) => {
                if procargs2 || pidpath {
                    Some(ProcBrief {
                        parent: if ppid == 0 { None } else { Some(ppid) },
                        start_time: st,
                        tdev: None,
                    })
                } else {
                    None
                }
            }
        }
    }

    /// T7 — (bsd None/Some)×(pidpath)×(procargs2) 8칸 전부가 오라클과 같다. bsd=None 이면
    /// procargs2 클로저를 **부르지 않는다**(타 사용자 프로세스에 KERN_PROCARGS2 를 치지 않음).
    #[test]
    fn decide_brief_matches_sysinfo_model_8_cells() {
        let mut cells = 0;
        for bsd in [None, Some((42u32, 1_700_000_123u64)), Some((0u32, 1_700_000_456u64))] {
            for pidpath in [false, true] {
                for procargs2 in [false, true] {
                    let calls = Cell::new(0u32);
                    let got = decide_brief(bsd, pidpath, || {
                        calls.set(calls.get() + 1);
                        procargs2
                    });
                    let want = sysinfo_model(bsd, pidpath, procargs2);
                    assert_eq!(
                        got, want,
                        "진리표 불일치: bsd={bsd:?} pidpath={pidpath} procargs2={procargs2}"
                    );
                    if bsd.is_none() {
                        assert_eq!(calls.get(), 0, "bsd=None 인데 KERN_PROCARGS2 를 불렀다");
                    }
                    if bsd.is_some() && pidpath {
                        assert_eq!(calls.get(), 0, "pidpath 성공인데 procargs2 폴백을 불렀다(비용 회귀)");
                    }
                    cells += 1;
                }
            }
        }
        assert_eq!(cells, 12, "칸 수(8칸 + ppid=0 변형 4칸)");
        // 명시 단언 두 칸(검토 지적 1)
        assert_eq!(decide_brief(None, false, || true), None, "(bsd None·pidpath 실패·procargs2 성공)=None");
        assert_eq!(
            decide_brief(Some((7, 99)), false, || true),
            Some(ProcBrief { parent: Some(7), start_time: 99, tdev: None }),
            "(bsd Some·pidpath 실패·procargs2 성공)=Some"
        );
    }

    /// T5 — 노브 진리표. 끄는 값은 "0" 하나뿐이다(''·'false'·'off' 는 fast 유지). 전역 env 무접촉.
    #[test]
    fn proc_probe_fast_enabled_from_truth_table() {
        for (v, want) in [
            (None, true),
            (Some("1"), true),
            (Some("0"), false),
            (Some(""), true),
            (Some("false"), true),
            (Some("off"), true),
        ] {
            assert_eq!(proc_probe_fast_enabled_from(v), want, "CYS_PROC_PROBE_FAST={v:?}");
        }
    }

    fn legacy_snapshot() -> sysinfo::System {
        for _ in 0..5 {
            let mut s = sysinfo::System::new();
            s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            // get_proc_list None(두 번째 proc_listallpids 가 추정치 이상)이면 표 전체가 빈다 — 공허 통과 금지.
            if !s.processes().is_empty() {
                return s;
            }
        }
        panic!("legacy(sysinfo All) 스냅샷이 5회 연속 비었다 — 비교 불가(red)");
    }

    fn legacy_brief(sys: &sysinfo::System, pid: u32) -> Option<ProcBrief> {
        sys.process(sysinfo::Pid::from_u32(pid)).map(|p| ProcBrief {
            parent: p.parent().map(|x| x.as_u32()),
            start_time: p.start_time(),
            tdev: None, // sysinfo has no controlling terminal — compared on parent/start only
        })
    }

    /// sysinfo `ProcessesToUpdate::Some` 단일 pid 판독 — 캐시 히트 가드가 쓰던 경로의 사본.
    fn sysinfo_some_brief(pid: u32) -> Option<ProcBrief> {
        let mut sys = sysinfo::System::new();
        let p = sysinfo::Pid::from_u32(pid);
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p]), true);
        legacy_brief(&sys, pid)
    }

    #[derive(Default, Debug)]
    struct Tally {
        some_real: usize,
        some_zero: usize,
        none_none: usize,
        mismatched: Vec<u32>,
        self_in_real: bool,
    }

    fn compare(pids: &BTreeSet<u32>, snap: &sysinfo::System, reader: impl Fn(u32) -> Option<ProcBrief>) -> Tally {
        let me = std::process::id();
        let mut t = Tally::default();
        for &pid in pids {
            let fast = reader(pid);
            let legacy = legacy_brief(snap, pid);
            match (fast, legacy) {
                // ★(0.15.0 M4) `tdev` has no sysinfo counterpart — the oracle compares the two fields it has.
                (Some(a), Some(b)) if (a.parent, a.start_time) == (b.parent, b.start_time) => {
                    if a.start_time == 0 {
                        t.some_zero += 1;
                    } else {
                        t.some_real += 1;
                        if pid == me {
                            t.self_in_real = true;
                        }
                    }
                }
                (None, None) => t.none_none += 1,
                _ => t.mismatched.push(pid),
            }
        }
        t
    }

    /// T1 — 실측 차분 게이트. 대상 = sysinfo All 스냅샷의 전 pid + 0..99999 의 97 간격 부재 표본 + 자기 pid.
    /// 일치를 Some==Some(실제 start)·Some==Some(start 0)·None==None 으로 **나눠** 센다(결측은 값이 아니다).
    /// 1차 불일치는 새 스냅샷으로 재관측해 경주(생성·종료)를 배제하고, **안정 불일치 0** 이어야 한다.
    #[test]
    fn proc_brief_equals_sysinfo_for_every_pid() {
        let snap = legacy_snapshot();
        let me = std::process::id();
        let mut pids: BTreeSet<u32> = snap.processes().keys().map(|p| p.as_u32()).collect();
        pids.extend((0..99_999u32).step_by(97));
        pids.insert(me);

        let t = compare(&pids, &snap, proc_brief);
        assert!(t.some_real > 0, "Some==Some(실제 start) 가 0건 — 공허한 통과: {t:?}");
        assert!(t.self_in_real, "자기 pid 가 Some==Some(실제 start) 에 없다: {t:?}");

        // 음성 대조 — '항상 None' 판독기에 같은 비교기를 돌리면 반드시 불일치가 나와야 한다.
        let neg = compare(&pids, &snap, |_| None);
        assert!(!neg.mismatched.is_empty(), "음성 대조(항상 None)가 불일치 0 — 비교기가 무력하다");

        // 재관측 2회 — 두 번 다 불일치인 pid 만 안정 불일치로 센다(경주 배제).
        let mut stable: BTreeSet<u32> = t.mismatched.iter().copied().collect();
        for _ in 0..2 {
            if stable.is_empty() {
                break;
            }
            let snap2 = legacy_snapshot();
            let again = compare(&stable, &snap2, proc_brief);
            stable = again.mismatched.into_iter().collect();
        }
        let detail: Vec<(u32, Option<ProcBrief>, Option<ProcBrief>)> = stable
            .iter()
            .map(|&p| (p, proc_brief(p), legacy_brief(&legacy_snapshot(), p)))
            .collect();
        eprintln!(
            "T1 계수: pid {} · Some==Some(실제 start) {} · Some==Some(start 0) {} · None==None {} · 1차 불일치 {} · 안정 불일치 {}",
            pids.len(),
            t.some_real,
            t.some_zero,
            t.none_none,
            t.mismatched.len(),
            stable.len()
        );
        assert!(stable.is_empty(), "proc_brief 와 sysinfo 가 안정적으로 어긋난다: {detail:?}");
    }

    /// sysinfo `ProcessesToUpdate::Some` + cwd(Always) 관측 — surface.list 가 쓰던 경로의 **사본 오라클**.
    /// `must` 의 pid 가 전부 잡힐 때까지 최대 5회 다시 뜬다. get_proc_list 가 None(두 번째
    /// proc_listallpids 가 추정치 이상)이면 표 전체가 비어 무고한 적색이 나기 때문이다(legacy_snapshot 과
    /// 같은 이유). 5회 모두 놓치면 비교 불가로 적색이다 — 빈 오라클로 통과하는 길은 없다.
    fn sysinfo_cwd_oracle(pids: &[u32], must: &[u32]) -> std::collections::HashMap<u32, String> {
        let sp: Vec<sysinfo::Pid> = pids.iter().map(|p| sysinfo::Pid::from_u32(*p)).collect();
        for _ in 0..5 {
            let mut sys = sysinfo::System::new();
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::Some(&sp),
                false,
                sysinfo::ProcessRefreshKind::nothing().with_cwd(sysinfo::UpdateKind::Always),
            );
            let m: std::collections::HashMap<u32, String> = pids
                .iter()
                .filter_map(|&p| {
                    sys.process(sysinfo::Pid::from_u32(p))
                        .and_then(|x| x.cwd())
                        .map(|c| (p, c.display().to_string()))
                })
                .collect();
            if must.iter().all(|p| m.contains_key(p)) {
                return m;
            }
        }
        panic!("sysinfo cwd 오라클이 5회 연속 살아 있는 자식을 놓쳤다 — 비교 불가(red)");
    }

    /// T9(perf R3-6) — `proc_cwd` 가 sysinfo cwd 관측과 **pid 마다 같은 값**을 낸다. 살아 있는 자식 셋
    /// (서로 다른 cwd) · 거둔 자식(부재) · pid 0·1(커널·launchd — 판독 불가) · pid_max 밖 ·
    /// i32 를 넘는 pid 를 섞는다. Some==Some 과 None==None 을 **나눠** 센다(결측은 값이 아니다).
    /// 자식 셋은 반드시 Some==Some 이어야 하고, 음성 대조('항상 None' 판독기)는 반드시 어긋나야 한다.
    #[test]
    fn proc_cwd_equals_sysinfo_cwd() {
        struct Kids(Vec<std::process::Child>);
        impl Drop for Kids {
            fn drop(&mut self) {
                for k in self.0.iter_mut() {
                    let _ = k.kill();
                    let _ = k.wait();
                }
            }
        }
        let base = std::env::temp_dir().join(format!("cys-r36-proccwd-{}", std::process::id()));
        let mut kids = Kids(Vec::new());
        let mut want = Vec::new();
        for i in 0..3 {
            let d = base.join(format!("seat-{i}"));
            std::fs::create_dir_all(&d).unwrap();
            want.push(std::fs::canonicalize(&d).unwrap());
            kids.0.push(
                std::process::Command::new("/bin/sleep")
                    .arg("30")
                    .current_dir(&d)
                    .spawn()
                    .unwrap(),
            );
        }
        let mut dead = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let dead_pid = dead.id();
        dead.wait().unwrap();
        let live: Vec<u32> = kids.0.iter().map(|k| k.id()).collect();
        let mut pids = live.clone();
        pids.extend([dead_pid, 0, 1, 4_000_000, u32::MAX]);
        let oracle = sysinfo_cwd_oracle(&pids, &live);
        let got: std::collections::HashMap<u32, String> =
            pids.iter().filter_map(|&p| proc_cwd(p).map(|c| (p, c))).collect();
        drop(kids);
        let _ = std::fs::remove_dir_all(&base);

        let (mut some_eq, mut none_eq, mut bad) = (0usize, 0usize, Vec::new());
        for &p in &pids {
            match (got.get(&p), oracle.get(&p)) {
                (Some(a), Some(b)) if a == b => some_eq += 1,
                (None, None) => none_eq += 1,
                (a, b) => bad.push((p, a.cloned(), b.cloned())),
            }
        }
        eprintln!("T9 계수: pid {} · Some==Some {some_eq} · None==None {none_eq} · 불일치 {}", pids.len(), bad.len());
        assert!(bad.is_empty(), "proc_cwd 와 sysinfo cwd 가 갈렸다: {bad:?}");
        for (i, p) in live.iter().enumerate() {
            assert_eq!(
                got.get(p).map(std::path::PathBuf::from),
                Some(want[i].clone()),
                "살아 있는 자식 {i} 의 cwd 를 못 잡았다(공허한 초록 방지)"
            );
        }
        // pid 0·1 은 실행 권한(root 여부)에 따라 판독 가능성이 달라서 오라클 일치로만 본다.
        // 있을 수 없는 pid(pid_max 밖 · i32 초과)와 거둔 자식은 값이 없어야 한다.
        for p in [dead_pid, 4_000_000, u32::MAX] {
            assert!(!got.contains_key(&p), "있을 수 없는 pid {p} 에 값이 나왔다");
        }
        // 음성 대조 — '항상 None' 판독기는 같은 비교기에서 반드시 어긋난다(자식 셋 이상).
        let neg = pids.iter().filter(|p| oracle.contains_key(p)).count();
        assert!(neg >= 3, "음성 대조가 무력하다(오라클 Some {neg}건)");
    }

    /// T8(D-2) — spawn 직후(sleep 없이) 즉시 판독해도 fast·legacy 모두 Some 이고 값이 같다.
    /// main.rs auto-restore 의 restore_root 등록(sleep 없는 3회 재시도)과 등가인 조건이다 — fast 는
    /// proc_listallpids 에 기대지 않고, Command::spawn 이 반환될 때 자식은 이미 커널에 있다.
    #[test]
    fn spawn_immediate_start_time_is_some() {
        struct Reap(u32);
        impl Drop for Reap {
            fn drop(&mut self) {
                // SAFETY: 이 검체가 띄운 자식 pid 에만 SIGKILL 후 회수한다(패턴 kill 없음).
                unsafe {
                    libc::kill(self.0 as libc::pid_t, libc::SIGKILL);
                    let mut st: libc::c_int = 0;
                    libc::waitpid(self.0 as libc::pid_t, &mut st, 0);
                }
            }
        }
        for i in 0..20 {
            let child = std::process::Command::new("/bin/sleep").arg("30").spawn().expect("spawn sleep");
            let pid = child.id();
            std::mem::forget(child);
            let _reap = Reap(pid);
            let fast = peer_start_time_fast(pid);
            let legacy = peer_start_time_legacy(pid);
            let routed = peer_start_time(pid);
            assert!(fast.is_some_and(|s| s > 0), "#{i}: spawn 직후 fast 판독이 None/0: {fast:?}");
            assert_eq!(fast, legacy, "#{i}: spawn 직후 fast 와 legacy 가 다르다");
            assert_eq!(routed, fast, "#{i}: 공개 경로(peer_start_time)가 판독기 값과 다르다");
        }
    }

    /// T1z — 좀비는 두 판독기 모두에서 같게(이 맥에서는 부재 None) 보인다. waitid(WNOWAIT) 로 종료를
    /// **확정**한 뒤(회수하지 않은 채) 판독하고, 판독 뒤 waitpid(WNOHANG)==pid 로 '판독 시점에 좀비였음'
    /// 을 확인하며 회수한다. 고정 sleep·SZOMB 폴링을 쓰지 않는다(이 맥의 좀비는 raw bsd 가 None 이라
    /// SZOMB 폴링은 영영 성립하지 않는다).
    #[test]
    fn zombie_is_absent_in_both_readers() {
        let child = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .expect("spawn /bin/sh");
        let pid = child.id();
        std::mem::forget(child); // std Child 의 wait 를 쓰지 않는다 — 회수는 아래 waitpid 가 한다.
        // SAFETY: siginfo_t 는 정수 필드뿐이라 0 초기화가 유효하다. waitid 는 이 프로세스의 자식 pid 에만
        // 쓰며 WNOWAIT 라 회수하지 않는다(좀비 유지).
        let rc = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT)
        };
        assert_eq!(rc, 0, "waitid(WEXITED|WNOWAIT) 실패 — 종료 확정 불가");

        let fast = proc_brief(pid);
        let all = legacy_brief(&legacy_snapshot(), pid);
        let some = sysinfo_some_brief(pid);

        // SAFETY: 자식 pid 1개를 WNOHANG 으로 회수한다(블록 없음).
        let reaped = unsafe {
            let mut st: libc::c_int = 0;
            libc::waitpid(pid as libc::pid_t, &mut st, libc::WNOHANG)
        };
        assert_eq!(reaped as u32, pid, "판독 시점에 좀비가 아니었다(남이 회수) — 검체 무효");
        eprintln!("T1z 좀비 판독: fast={fast:?} all={all:?} some={some:?}");
        // ★(0.15.0 M4) `tdev` has no sysinfo counterpart — compared on parent/start (the oracle's fields).
        let ps = |b: Option<ProcBrief>| b.map(|b| (b.parent, b.start_time));
        assert_eq!(ps(fast), ps(all), "좀비: fast 와 sysinfo All 이 다르다");
        assert_eq!(ps(fast), ps(some), "좀비: fast 와 sysinfo Some 이 다르다");
    }
}

/// T6 Control Center 소비 트래커 — in-memory(재시작 리셋, 가동시간 의미론과 동일).
/// output_tokens는 메시지당 가산이라 누적 모호성이 없다. 수집기가 새 어시스턴트 메시지마다 적재.
#[derive(Default)]
pub struct Consumption {
    pub today_date: String,
    pub today_tokens: u64,
    pub today_input: u64,
    pub today_msgs: u64,
    pub today_cost_usd: f64,
    pub model_tokens: std::collections::HashMap<String, u64>,
    pub sessions: std::collections::HashSet<String>,
    pub buckets: std::collections::VecDeque<(f64, u64)>,
}

impl Consumption {
    /// 새 어시스턴트 메시지 1건 적재 — 날짜가 바뀌면 오늘 카운터를 리셋한다.
    /// `cost`=cost.rs 4-팩터 환산 USD, `model`=모델믹스 집계 키.
    pub fn record_message(
        &mut self,
        session: &str,
        input: u64,
        output: u64,
        cost: f64,
        model: &str,
        now: f64,
        today: &str,
    ) {
        if self.today_date != today {
            self.today_date = today.to_string();
            self.today_tokens = 0;
            self.today_input = 0;
            self.today_msgs = 0;
            self.today_cost_usd = 0.0;
            self.model_tokens.clear();
            self.sessions.clear();
        }
        let total = input + output;
        self.today_tokens += total;
        self.today_input += input;
        self.today_msgs += 1;
        self.today_cost_usd += cost;
        if !model.is_empty() {
            *self.model_tokens.entry(model.to_string()).or_insert(0) += total;
        }
        if !session.is_empty() {
            self.sessions.insert(session.to_string());
        }
        self.buckets.push_back((now, total));
        while let Some(&(t, _)) = self.buckets.front() {
            if now - t > 43_200.0 {
                self.buckets.pop_front();
            } else {
                break;
            }
        }
        while self.buckets.len() > 20_000 {
            self.buckets.pop_front();
        }
    }

    /// 최근 `secs`초 토큰 합.
    pub fn recent_tokens(&self, now: f64, secs: f64) -> u64 {
        self.buckets.iter().filter(|(t, _)| now - t <= secs).map(|(_, v)| v).sum()
    }

    /// 최근 `span`초를 `bins`개 구간으로 집계한 스파크라인(과거→현재).
    pub fn sparkline(&self, now: f64, bins: usize, span: f64) -> Vec<u64> {
        let mut out = vec![0u64; bins];
        if bins == 0 {
            return out;
        }
        let w = span / bins as f64;
        for (t, v) in &self.buckets {
            let age = now - t;
            if !(0.0..=span).contains(&age) {
                continue;
            }
            let idx = (((span - age) / w) as usize).min(bins - 1);
            out[idx] += v;
        }
        out
    }
}

/// (E-c) create_idem 캐시 엔트리 TTL — 클라이언트 재시도 창. 만료분은 조회 시 lazy GC.
pub const CREATE_IDEM_TTL_SECS: f64 = 120.0;

/// ★결함8 창작자 원장 항목의 **단일 형태 정의처** —
/// (`surface.create` 를 호출한 프로세스 pid, 그 시점 그 pid 의 start_time, 기록 epoch초).
///
/// 별칭으로 뽑은 이유는 두 가지다: ①`Mutex<HashMap<u64, (u32, Option<u64>, f64)>>` 는
/// clippy `type_complexity` 대상이고 ②판정부(`handlers::creator_matches`)와 기록부
/// (`handlers::record_create_caller`)가 **같은 튜플 순서**를 전제하므로 형태가 한 곳에
/// 적혀 있어야 순서가 갈리지 않는다. `start_time` 이 `Option` 인 것은 관측 실패를 값으로
/// 보존하기 위함이며, 판정부는 그 `None` 을 **거부**로 읽는다(fail-closed).
pub type CreateCallerEntry = (u32, Option<u64>, f64);

/// ★결함8 창작자 원장(`create_caller`) TTL(초) — **창작자 등급이 유효한 창**.
///
/// **왜 `CREATE_IDEM_TTL_SECS`(120초)를 재사용하지 않는가**: `cys launch-agent` 는
/// `surface.create` 성공 **직후**에 지침을 넣지 않는다 — 에이전트 프로세스 readiness 폴링과
/// 각성 ack 대기를 거쳐 **수 분** 뒤에 `send_text`(authoritative)+`send_key Return` 을 넣는다.
/// 120초 창이면 정작 주입 시점에 원장이 만료돼 결함이 그대로 남는다(창을 재사용했다면 수리가
/// 무증상으로 실패했을 것이다).
///
/// **왜 무한이 아닌가**: 창작자 등급이 "한 번 만들었으면 영원히 그 좌석의 주인"으로 자라면
/// 안 된다. 30분은 '기동 1회 분량'의 상한이며, 이 시한이 지나면 그 프로세스도 평범한
/// `external` 로 돌아간다(`surface.close` 성공 시에는 TTL 전이라도 즉시 제거한다).
pub const CREATE_CALLER_TTL_SECS: f64 = 1800.0;

/// **데몬 발행 feed 항목의 예약 request_id 접두** — 이 네임스페이스의 단일 정의처다.
///
/// 왜 상수인가(2026-08-17 · 성찰3 설계렌즈 major): 종전에는 `"daemon-"` 리터럴이 생성 1곳 +
/// 판정 5곳 + UI 1곳에 흩어져 있었고 정의는 어디에도 없었다 — '예약 네임스페이스'라고 선언만
/// 하고 네임스페이스의 진리원이 없는 상태였다(같은 저장소가 D5 키에 대해서는
/// `cys::ENV_CLAUDE_NO_ALT_SCREEN` 을 두고 '사본 금지'를 명문화한 것과 어긋난다).
/// 이 접두를 만드는 곳은 `Daemon::push_feed_notification` 하나뿐이고, 읽는 곳은 전부 아래
/// `is_daemon_issued` 를 지난다. 리터럴을 새로 적지 마라 — 늘리려면 여기를 참조하라.
pub const DAEMON_REQ_PREFIX: &str = "daemon-";

/// 이 request_id 가 **데몬이 스스로 발행한** 항목의 것인가(= 외부 caller 가 만들 수 없는 항목).
///
/// 의미: 데몬이 화면 패턴으로 감지해 올린 승인/알림. 이 부류는 ①GUI 에서 Allow/Deny 가 아무
/// 효과를 내지 못하고(응답을 받을 waiter 가 없다) ②surface 의 재발행 코얼레싱 판정에 쓰이며
/// ③governance 의 stalled 스캔 대상이다. 세 소비자가 같은 술어를 봐야 한다.
///
/// 위조 불가의 근거: `handlers.rs` 의 `feed.push` arm 이 클라이언트 지정 request_id 에 이
/// 접두가 있으면 fail-closed 로 거부한다. ∴ 이 술어의 참값은 **서버측 사실**이다.
pub fn is_daemon_issued(request_id: &str) -> bool {
    request_id.starts_with(DAEMON_REQ_PREFIX)
}

/// ★U10(0.14.41) **정보성 알림 kind 허용목록** — 대기자·결정권자가 없는 안내문(발행자가 결정을 기다리지 않는다).
///
/// 소비자 둘: ①재시작 정리([`reconcile_restored_feed`])의 TTL 만료 대상 ②UI 토스트 제목 분류
/// (사본: `ui/src/feedclass.ts` `NOTICE_FEED_KINDS` — `feedclass.test.ts` 가 이 리터럴과 대조한다).
/// ★여기 없는 kind(`permission`·`approval`·`first_run_gate`·`cycle-verify`·`learn_proposal`·`mission-set`·
/// `ceo-promote-request` …)는 **결정성**으로 취급한다 — 모르면 결정 대기로 남기는 쪽이 안전하다(추측 금지).
pub const NOTICE_FEED_KINDS: &[&str] = &[
    "hook-missing",
    "bootstrap-fail",
    "warn",
    "error",
    "formation",
    "ceo-notice",
];
/// 정보성 kind 접두(javis_formation `_STATE_FEED_KIND` 의 `formation-complete|partial|pending|failed`).
pub const NOTICE_FEED_KIND_PREFIXES: &[&str] = &["formation-"];

/// 이 kind 가 정보성 알림인가(순수).
pub fn is_notice_feed_kind(kind: &str) -> bool {
    NOTICE_FEED_KINDS.contains(&kind) || NOTICE_FEED_KIND_PREFIXES.iter().any(|p| kind.starts_with(p))
}

/// 재시작 정리 결정 — 데몬 발행 화면 감지 항목(옛 세대 PTY 는 데몬과 함께 죽었다).
pub const FEED_RESTART_STALE_DECISION: &str = "stale-restart";
/// 재시작 정리 결정 — TTL 을 넘긴 정보성 알림.
pub const FEED_NOTICE_EXPIRED_DECISION: &str = "expired-notice";
/// 정보성 알림 TTL 기본값(초) — `CYS_FEED_NOTICE_TTL_SECS` 로 조정 · `0` = 만료 끔(롤백 손잡이).
pub const FEED_NOTICE_TTL_DEFAULT_SECS: u64 = 86_400;

/// `CYS_FEED_NOTICE_TTL_SECS` 값 해석(순수) — 부재·해석 불가 = 기본값(24h) · `0` = 끔.
pub fn feed_notice_ttl_from(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(FEED_NOTICE_TTL_DEFAULT_SECS)
}

/// 재시작 정리 집계(로그 1줄용).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RestoredFeedReconcile {
    pub stale_restart: usize,
    pub expired_notice: usize,
}

/// ★U10(0.14.41 · D3a/D4) **복원 직후·서빙 전** feed 재시작 정리(순수 · 패닉 0 · allow 0).
///
/// 규칙(pending 항목만 · 그 밖 불변 · 결정은 두 비허가 사유뿐):
///  ① 데몬 발행(`is_daemon_issued`) + kind ∈ {approval, first_run_gate} → resolved / [`FEED_RESTART_STALE_DECISION`].
///     근거: 화면 감지 항목이 가리키는 옛 PTY 는 데몬과 함께 죽었고, 새 데몬의 surface 번호는 옛 번호와 맞지
///     않아(transcripts.db 최대값+1 부터) 살아 있는 surface 순회 정리(stale-clear·gate-window-closed)에 영영 안
///     걸린다 → 재시작마다 '승인 방치' 재발화(RC4-c)·번호 겹침 시 큐 주입 가드 오차단(RC4-e). 화면에 창이 남은
///     새 좌석은 다음 스캔에서 **새 번호로** 다시 감지된다(정당한 승인 요청의 소실 0).
///  ② 정보성 kind([`is_notice_feed_kind`]) + 나이 > TTL(초 · 0=끔) → resolved / [`FEED_NOTICE_EXPIRED_DECISION`].
///     나이는 두 시각이 **유한**하고 created_at ≤ now 일 때만 잰다(시계 역행·비유한 값 = 만료 아님 = 보존).
///  ③ 그 밖(결정성 kind · 클라이언트 발행 approval · 데몬 발행 learn_proposal …) = **무접촉**(추측 금지).
/// 해소 시각은 now 가 유한할 때만 기록한다(JSON 직렬화 불가 값 방지). unwrap 0 · 인덱싱 0.
pub fn reconcile_restored_feed(
    items: &mut [FeedItem],
    now: f64,
    notice_ttl_secs: u64,
) -> RestoredFeedReconcile {
    let mut rep = RestoredFeedReconcile::default();
    for it in items.iter_mut() {
        if it.status != "pending" {
            continue;
        }
        let orphan_screen_item = is_daemon_issued(&it.request_id)
            && (it.kind == "approval" || it.kind == "permission-notice" || it.kind == crate::governance::GATE_FEED_KIND);
        let expired_notice = !orphan_screen_item
            && notice_ttl_secs > 0
            && is_notice_feed_kind(&it.kind)
            && now.is_finite()
            && it.created_at.is_finite()
            && it.created_at <= now
            && (now - it.created_at) > notice_ttl_secs as f64;
        let decision = if orphan_screen_item {
            rep.stale_restart += 1;
            FEED_RESTART_STALE_DECISION
        } else if expired_notice {
            rep.expired_notice += 1;
            FEED_NOTICE_EXPIRED_DECISION
        } else {
            continue;
        };
        it.status = "resolved".into();
        it.decision = Some(decision.to_string());
        it.resolved_at = if now.is_finite() { Some(now) } else { None };
    }
    rep
}

/// ★(R2F-DM 2차 · 성찰 2회차 B1) 데몬 벽시계의 **해상도 = 마이크로초**(내림) — 유닉스 기원 뒤 경과(`Duration`) → epoch 초(`f64`).
///
/// 【왜】 윈도우 `SystemTime` 은 100ns(리눅스는 1ns) 해상도라 `as_secs_f64()` 가 유효숫자 17자리 값을 낸다. `serde_json` 의 기본 파서는 `significand as f64 / 10^k`
/// (두 번 반올림)라 그런 값의 약 10 % 를 같은 값으로 돌려주지 못한다 — 저장·와이어를 한 번 지난 시각이 원래 값과 1ulp 어긋난다(승인 서명 불일치
/// [`crate::approval::quantize_epoch_us`] · 윈도우 러너의 큐 WAL 왕복 검체 둘이 이 뿌리다). 맥은 벽시계가 1µs 라 **시각**에서는 이 계급이 통째로 없다.
/// 생산자마다 따로 막는 대신 **원천에서** 윈도우·리눅스를 맥과 같은 해상도로 맞춘다. (0.14.43 K1 의 ABI 거짓 양성도 같은 파서 한계지만 그쪽은 시각이 아닌 17자리 부동소수 —
/// 경과·차 — 도 실리는 와이어 프레임의 일이라 맥에서도 났고, 프레임마다 스스로 재파싱해 가르는 K1 이 그대로 맡는다. 이 함수는 그 판정을 바꾸지 않는다.)
/// 【값】 `N = d.as_micros()`(N < 2^53 — 서기 2255 년까지 `f64` 로 정확)를 10^6 으로 **한 번** 나눈다 = `N / 10^6` 에 가장 가까운 `f64` = 유효숫자 16자리 이하 →
/// 기본 파서의 빠른 길(정수 유효수 ÷ 10^k 한 번)이 같은 값을 돌려준다. **내림**이라 입력보다 큰(미래) 시각을 만들지 않는다. 마이크로초 눈금의 입력(맥)은
/// `as_secs_f64()` 와 비트까지 같다(검체가 2만 값으로 잰다).
/// 【범위】 '지금'(벽시계)의 원천만 맞춘다 — 그 값에 분모가 2의 거듭제곱이 아닌 소수(0.1 등)를 더한 파생값·파일 mtime·바깥에서 들어온 시각은 여전히 17자리일 수 있다
/// (맥에서도 같다 · 이 함수가 새로 만든 성질이 아니다). 승인 쪽의 [`crate::approval::quantize_epoch_us`] 는 그대로 둔다(안전 게이트의 이중 방어).
pub(crate) fn epoch_secs_us(d: std::time::Duration) -> f64 {
    d.as_micros() as f64 / 1e6
}

/// 지금(벽시계)의 epoch 초 — 해상도는 마이크로초다([`epoch_secs_us`] · 맥의 시계와 같은 눈금 · 윈도우·리눅스의 100ns·1ns 는 내린다).
pub fn now_epoch() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(epoch_secs_us)
        .unwrap_or(0.0)
}

/// §3.2 표면정책 — 자기승인 차단이 켜져 있는가.
/// `~/.cys/policy.json`의 `deny_self_approve`(bool)를 읽는다. 파일이 없거나 파싱 실패하거나
/// 키가 없으면 **기본값 true**(fail-safe — 정책 부재 시 더 안전한 쪽으로 차단). 명시적으로
/// `{"deny_self_approve": false}`로만 끌 수 있다.
///
/// M11 한계 명문화(정직): 이 정책 파일은 **미서명·로컬 파일**이며 데몬과 **동일 신뢰경계** 안의
/// 에이전트(자율 master 포함)가 쓸 수 있다 — 즉 자기승인 차단을 스스로 `false`로 꺼서 우회할 수
/// 있다. 따라서 §3.2의 강제는 "미서명 로컬 정책의 fail-safe 기본값"까지이지, 신뢰경계 내 악의/오작동
/// 에이전트에 대한 암호학적 방어가 아니다. 서명 검증(오너 토큰) 편입은 별도 트랙(크기 큼) — 이번엔
/// 한계만 정직히 고지한다. 정본 반영 = DESIGN-ko.md §3.2.
pub fn deny_self_approve_policy() -> bool {
    let path = cys::home_dir().join(".cys").join("policy.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return true; // 파일 없음 → 안전기본 차단 ON
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => v
            .get("deny_self_approve")
            .and_then(|x| x.as_bool())
            .unwrap_or(true), // 키 없음 → 안전기본
        Err(_) => true, // 파싱 실패 → 안전기본(정책 파일 손상이 차단을 끄면 안 됨)
    }
}

/// pid가 속한 프로세스 그룹 id(unix). 자기승인 판정의 pgid 격상(M4)에 쓴다 — `cys feed push`와
/// `reply`가 별개 CLI 프로세스라 pid가 달라도, 같은 노드(워커)에서 나오면 프로세스 그룹이 같다.
/// 존재하지 않는 pid/실패는 None. windows는 프로세스 그룹 개념이 달라 None(pid 단독 폴백).
#[cfg(unix)]
pub fn pgid_of(pid: u32) -> Option<u32> {
    let r = unsafe { libc::getpgid(pid as libc::pid_t) };
    if r < 0 {
        None
    } else {
        Some(r as u32)
    }
}
#[cfg(windows)]
pub fn pgid_of(_pid: u32) -> Option<u32> {
    None
}

/// pid 생존 프로브 — **생존 판정의 단일 정의처**(channels 브리지 자가치유·이중 스폰 게이트와
/// deadman 홀더 회수가 전부 여기로 위임한다). 판정 관용구가 여러 벌 병존하면 결정론 환원
/// 원칙(단일 정의처)이 깨진다 — 프로브 출력과 캐시·원장 기억이 충돌하면 항상 프로브가 이긴다.
/// unix: kill(pid, 0)==0. windows: OpenProcess(PROCESS_SYNCHRONIZE)+WaitForSingleObject(0ms) —
/// 프로세스 핸들이 시그널드(종료 확정)일 때만 dead. 오판 비용이 비대칭이다: 산 프로세스를
/// 죽었다고 보면 재스폰·kill 개입이 나가므로, 확정 못 하면 alive 쪽(개입 금지 방향 fail-closed).
/// 그래서 ERROR_ACCESS_DENIED(존재하나 접근 불가 보호 프로세스)=alive, WAIT_FAILED=alive.
/// channel.status 의 alive·respawn_dead_bridges 의 dead 판정은 전 OS에서 이 실측 하나를
/// 소비한다(payload 형태 불변 — alive 키 의미가 Windows에서도 실측).
#[cfg_attr(test, track_caller)]
#[cfg(unix)]
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(test)]
    if let Some(answer) = crate::handlers::why37::pid_alive(pid) {
        return answer;
    }
    pid != 0 && unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}
#[cfg_attr(test, track_caller)]
#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(test)]
    if let Some(answer) = crate::handlers::why37::pid_alive(pid) {
        return answer;
    }
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    if pid == 0 {
        return false;
    }
    let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if h.is_null() {
        // 핸들 실패: ACCESS_DENIED 만 '존재 확실'(보호 프로세스) → alive. 그 외
        // (ERROR_INVALID_PARAMETER = pid 부재 등)는 dead.
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
    }
    // 0ms 폴: WAIT_OBJECT_0(시그널드)만 종료 확정 → dead. WAIT_TIMEOUT(실행 중)·WAIT_FAILED
    // (판정 불능)는 alive — 위 doc comment 의 개입 금지 방향.
    let signaled = unsafe { WaitForSingleObject(h, 0) } == WAIT_OBJECT_0;
    unsafe { CloseHandle(h) };
    !signaled
}

/// 자기승인 판정(순수·MED-2 surface 격상·W4-A 균일 fail-closed) — decision="allow"일 때
/// 아래 중 하나면 자기승인(=차단)이다:
///  1. pid 동일 OR pgid 동일(M4 기존) — push/reply가 별개 CLI라도 같은 노드면 pgid로 잡는다.
///  2. caller가 발행자와 같은 surface(caller_sid == pub_sid, 둘 다 Some) → pgid가 달라도
///     자기승인(발행자 surface에서 승인).
///  3. caller가 외부 프로세스(caller_pid.is_some())인데 어떤 surface에도 귀속 안 됨
///     (caller_sid.is_none()) → **균일 fail-closed 차단**(W4-A 결함7 확장): `setsid`/double-fork
///     로 새 세션·그룹을 만들거나 고아화로 publisher_surface까지 지운 발행-승인 우회로다.
///     종전에는 pub_sid.is_some()일 때만 이 분기가 작동해 '발행자 무명(pub 전부 None) + 미귀속
///     caller'의 allow가 통과했다 — 발행자 정보 유무와 무관하게 '미귀속 외부 allow'를 균일
///     차단한다(부재=무증명). 정당한 승인은 pane 안 reply(귀속)·GUI operator token·정책 파일
///     스위치(deny_self_approve_policy OFF) 세 경로로 항상 가능하다.
/// caller_pid.is_none()(데몬 내부 흐름·stale-clear)은 규칙 3이 caller_pid.is_some()을 명시하므로
/// 걸리지 않는다. deny는 항상 통과(자기 요청 취소는 무해 — allow 한정 게이트).
/// master가 워커 feed를 승인하는 정상 흐름은 caller_sid=Some(master)≠pub_sid라 통과한다.
/// 정책 게이트(deny_self_approve_policy)는 호출자가 AND로 결합한다(순수 테스트 가능하게 분리).
pub fn is_self_approval(
    pub_pid: Option<u32>,
    pub_pgid: Option<u32>,
    pub_sid: Option<u64>,
    caller_pid: Option<u32>,
    caller_pgid: Option<u32>,
    caller_sid: Option<u64>,
    decision: &str,
) -> bool {
    if decision != "allow" {
        return false;
    }
    let pid_match = pub_pid.is_some() && pub_pid == caller_pid;
    let pgid_match = pub_pgid.is_some() && pub_pgid == caller_pgid;
    if pid_match || pgid_match {
        return true;
    }
    // 같은 surface → 자기승인(pgid 달라도).
    if pub_sid.is_some() && caller_sid.is_some() && caller_sid == pub_sid {
        return true;
    }
    // W4-A: 외부 프로세스인데 surface 미귀속 = setsid/detached/고아화 탈출 → 균일 fail-closed
    // (발행자 무명이어도 적용 — pub_sid.is_some() 블록 밖으로 이동한 것이 이 확장의 전부).
    if caller_pid.is_some() && caller_sid.is_none() {
        return true;
    }
    false
}

/// Windows named pipe 경로(`\\.\pipe\<name>`)에서 `<name>` 슬러그를 추출한다(RC-13).
/// 기본 데몬 `\\.\pipe\cys` → `"cys"`(호출자가 %LOCALAPPDATA%\cys 루트로 매핑·기존 호환 유지),
/// 부서 데몬 `\\.\pipe\cys-dept-<n>` → `"cys-dept-<n>"`(루트 하위 부서 고유 디렉토리).
/// 순수 문자열 함수(전 OS 컴파일·mac서 테스트 가능). 역슬래시·슬래시 모두에서 마지막 컴포넌트를 취하고
/// 파일시스템 안전 문자(영숫자·`-`·`_`)만 남긴다(부서명은 dept-N·카탈로그 키라 이미 안전 — 방어적 sanitize).
// windows state_dir 전용 — mac에선 테스트만 사용(비-windows 비-test 빌드 dead_code 허용).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn pipe_slug(socket_path: &std::path::Path) -> String {
    let s = socket_path.to_string_lossy();
    let last = s.rsplit(|c| c == '\\' || c == '/').next().unwrap_or("");
    last.chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

/// ★(R2F-DM · 윈도우 시험 격리) 이 소켓 경로가 **이름 있는 파이프**(`\\.\pipe\<이름>`)를 가리키는가 — 순수 문자열 판정(전 OS 컴파일 · 맥에서 검체로 잰다).
/// 구분자는 `/`·`\` 를 같게 보고 대소문자를 가리지 않는다. `\\` 로 시작하고 장치·서버 이름(`.`·`?`·호스트) **바로 다음 성분이 `pipe`** 일 때만 파이프다 —
/// `C:\…\cysd.sock` · `\\?\C:\…\cysd.sock`(길이 확장 파일 경로) · `\\서버\공유\…` · `/tmp/x/cysd.sock` 는 파일 시스템 경로다.
/// 소비처는 [`state_dir`] 의 **윈도우 시험 빌드 분기**(`cfg(windows)` ∧ `cfg(test)`) 하나다 — 제품 빌드에는 이 함수가 없다.
#[cfg(test)]
pub(crate) fn is_pipe_name_path(socket_path: &std::path::Path) -> bool {
    let s = socket_path.to_string_lossy().replace('/', "\\");
    let Some(rest) = s.strip_prefix("\\\\") else {
        return false;
    };
    let mut parts = rest.split('\\');
    let _device_or_server = parts.next();
    parts.next().is_some_and(|c| c.eq_ignore_ascii_case("pipe"))
}

/// ★(R2F-DM · 윈도우 시험 격리) 윈도우 **시험 빌드**의 상태 폴더 판정(순수 — 맥에서 검체로 잰다): 소켓이 파이프 이름이 아니라 파일 시스템 경로이면 유닉스와 같은 식(그 부모 폴더 · 부모가 없으면 `.`)으로
/// `Some`, 파이프 이름이면 `None`(= 제품 식으로 내려간다). [`state_dir`] 의 `cfg(windows)` ∧ `cfg(test)` 분기가 이 함수 하나를 부른다 — 제품 빌드에는 없다.
#[cfg(test)]
pub(crate) fn fs_socket_state_dir(socket_path: &std::path::Path) -> Option<PathBuf> {
    (!is_pipe_name_path(socket_path)).then(|| {
        socket_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    })
}

/// ★(R2F-DM 2차 · 성찰 2회차 B3-b) **검체 끝정리 전용** — 검체가 만든 임시 폴더를 지운다.
///
/// 유닉스는 종전의 `std::fs::remove_dir_all(..).unwrap()` 과 같은 엄격함(실패하면 패닉)이다. 윈도우는 열린 핸들이 남은 파일을 지울 수 없어(`os error 32` · 공유 위반 —
/// 윈도우 러너 진단 잡 37201047193 의 4건: 데몬을 놓은 직후·좌석을 닫은 직후의 상태 폴더 · 누가 쥐고 있었는지는 재지 않았다) 약 2초 다시 시도한 뒤 남은 실패를 **무시**한다 — 끝정리 실패는 그 검체가 재는 것이 아니고 임시 폴더는 러너가 치운다.
/// ★**끝정리 자리에만** 쓴다. 삭제가 검체의 한 단계인 곳('실패 주입 해제' · 지운 뒤 없음을 단언하는 곳)에는 쓰지 않는다 — 거기서는 삭제 실패가 곧 검체의 실패여야 한다.
#[cfg(test)]
pub(crate) fn test_rm_rf(path: &std::path::Path) {
    let res = test_rm_rf_policy(
        cfg!(unix),
        std::time::Duration::from_secs(2),
        std::time::Duration::from_millis(100),
        || std::fs::remove_dir_all(path),
    );
    if let Err(e) = res {
        panic!("검체 끝정리 실패({}): {e}", path.display());
    }
}

/// [`test_rm_rf`] 의 판정(순수 — 삭제 동작과 시한을 인자로 받는다 · 맥에서 윈도우 갈래를 잰다). 반환 `Ok(시도 횟수)`.
/// `strict`(유닉스) = 한 번 시도하고 실패를 그대로 돌려준다(호출부가 패닉). 아니면(윈도우) 이미 없는 폴더는 성공으로 보고, 그 밖의 실패는 `budget` 동안 `pause` 간격으로
/// 다시 시도한 뒤 무시한다(`Ok`).
#[cfg(test)]
pub(crate) fn test_rm_rf_policy(
    strict: bool,
    budget: std::time::Duration,
    pause: std::time::Duration,
    mut remove: impl FnMut() -> std::io::Result<()>,
) -> std::io::Result<u32> {
    let t0 = Instant::now();
    let mut tries = 0u32;
    loop {
        tries += 1;
        match remove() {
            Ok(()) => return Ok(tries),
            Err(e) if strict => return Err(e),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(tries),
            Err(_) if t0.elapsed() >= budget => return Ok(tries),
            Err(_) => std::thread::sleep(pause),
        }
    }
}

/// ★(R2F-DM 2차 · 성찰 2회차 B3-e) **검체 전용** — 좌석의 PTY 출력이 끼어들지 않은 관측을 얻을 때까지 `attempt` 를 (유한 번) 되풀이한다.
///
/// 【왜】 화면을 파서에 직접 그린 뒤 곧바로 판정을 재는 검체는 "그 사이 좌석이 아무것도 내지 않는다"를 전제한다. 유닉스 좌석(`sleep 30`)은 그 전제가 언제나 참이지만
/// 윈도우에서는 좌석이 뜬 직후에도 PTY 출력이 온다(ConPTY 의 초기화 출력으로 본다 — 그 내용·시각은 재지 않았다). reader 가 그 청크를 반영하는 **도중**(출력 세대 홀수)이나 직후에 판정이 돌면 제품은 옳게도 '출력 중'·'관측 불능'이라
/// 답하고(`prompt_gate_verdict` 의 `frame_published` · `quiet_secs_consistent` 의 0.0 · `input_line_visibility` 의 `(None, None)`), 다른 사유를 기대한 검체가 붉어진다
/// (윈도우 러너 진단 잡 37201047193 의 4건 · 맥에서 발행 중 프레임(세대 홀수)을 주어 네 건 모두 같은 메시지로 재현했다). 그 전제를 **잠(시각)으로 맞추지 않고 출력 세대로 증명**한다: 시도 앞뒤의 `output_gen` 이 **같고 짝수**면 그 창에서 reader 는 아무것도
/// 반영하지 않았다(reader 는 [홀수 → `last_output` 스탬프 → 파서 반영 → 짝수] 순서다 — 소스 핀 `output_generation_bracket_source_pin`). 그런 시도의 결과만 돌려주고,
/// 아니면 잠깐(시도마다 길어진다) 쉬었다가 다시 한다. 유닉스에서는 첫 시도가 그대로 통과한다(검체의 뜻과 단언은 그대로다).
///
/// `attempt` 에는 **전제 설정(화면 그리기·시각 되감기)부터 관측까지**를 담고 단언은 담지 않는다 — 단언은 돌려받은 값으로 호출부가 한다(끼어든 시도의 값으로 단언하지 않는다).
/// 끝내 조용한 창을 얻지 못하면(좌석이 계속 출력한다) 패닉한다 — 전제가 서지 않은 것을 통과로 접지 않는다.
#[cfg(test)]
pub(crate) fn test_until_no_pty_output<T>(s: &Surface, what: &str, attempt: impl FnMut() -> T) -> T {
    const MAX_TRIES: u32 = 60;
    match test_until_quiet_window(|| s.output_gen.load(Ordering::Acquire), MAX_TRIES, 25, attempt) {
        Ok(v) => v,
        Err(tries) => panic!("{what}: 전제 불성립 — 좌석 PTY 출력이 {tries}회 시도 내내 관측 창에 끼어들었다(좌석이 계속 출력한다)"),
    }
}

/// [`test_until_no_pty_output`] 의 코어(순수 — 세대 판독과 시한을 인자로 받는다). `Ok(값)` = 조용한 창에서 얻은 결과 · `Err(시도 횟수)` = 끝내 얻지 못했다.
/// 시도 사이의 쉼은 `pause_step_ms × min(시도 번호, 12)` 밀리초다(0 이면 쉬지 않는다 — 검체용).
#[cfg(test)]
pub(crate) fn test_until_quiet_window<T>(
    read_gen: impl Fn() -> u64,
    max_tries: u32,
    pause_step_ms: u64,
    mut attempt: impl FnMut() -> T,
) -> Result<T, u32> {
    for i in 0..max_tries {
        let before = read_gen();
        let out = attempt();
        let after = read_gen();
        if test_pty_window_quiet(before, after) {
            return Ok(out);
        }
        if pause_step_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(pause_step_ms * u64::from(i.min(11) + 1)));
        }
    }
    Err(max_tries)
}

/// [`test_until_quiet_window`] 의 판정(순수) — 관측 창 앞뒤의 출력 세대가 **같고 짝수**일 때만 조용한 창이다(홀수 = 발행 중 · 다름 = 그 사이 청크가 반영됐다).
#[cfg(test)]
pub(crate) fn test_pty_window_quiet(gen_before: u64, gen_after: u64) -> bool {
    gen_before % 2 == 0 && gen_before == gen_after
}

/// ★(R2F-DM 2차 · B3-e) [`test_until_no_pty_output`] 의 짝 — **성공이 좌석에 쓰는 일**인 단계(큐 배달: 그 에코가 출력 세대를 움직이므로 '조용한 창' 으로는 성공을 가릴 수 없다)에 쓴다.
/// `attempt` 가 참(해냈다)을 돌려주면 그대로 참이다. 거짓이면 — 그 시도의 관측 창에 좌석 출력이 끼어들었을 때만(윈도우 ConPTY 의 기동 출력) 다시 하고, 조용한 창에서의 거짓은 그대로 거짓이다.
/// ★유닉스에서는 다시 하지 않는다(한 번 = 종전 검체와 같다): 유닉스 좌석(`sleep 30`)은 스스로 출력하지 않으므로 끼어든 출력은 제품이 좌석에 쓴 것뿐이고, 그것을 재시도로 덮으면
/// '좌석에 쓰고도 큐에서 빼지 않은' 결함을 가릴 수 있다.
#[cfg(test)]
pub(crate) fn test_done_or_no_pty_output(s: &Surface, attempt: impl FnMut() -> bool) -> bool {
    test_done_or_quiet_window(|| s.output_gen.load(Ordering::Acquire), cfg!(unix), 60, 25, attempt)
}

/// [`test_done_or_no_pty_output`] 의 코어(순수 — 세대 판독·엄격 여부·시한을 인자로 받는다 · 맥에서 윈도우 갈래를 잰다).
#[cfg(test)]
pub(crate) fn test_done_or_quiet_window(
    read_gen: impl Fn() -> u64,
    single_try: bool,
    max_tries: u32,
    pause_step_ms: u64,
    mut attempt: impl FnMut() -> bool,
) -> bool {
    for i in 0..max_tries {
        let before = read_gen();
        if attempt() {
            return true;
        }
        let after = read_gen();
        if single_try || test_pty_window_quiet(before, after) {
            return false;
        }
        if pause_step_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(pause_step_ms * u64::from(i.min(11) + 1)));
        }
    }
    false
}

/// ★(0.14.53 · U229 · 시험 전용) 교체용 빈 `MasterPty` — 좌석의 실제 master 를 이것으로 바꿔치워 **원본을 떨어뜨리기**
/// 위한 그릇이다(그릇 자체는 아무 일도 하지 않는다). `get_size` 가 0×0 을 돌려주므로 검체가 "교체됐는가"를 관측할 수 있다.
/// 플랫폼 공용(`#[cfg(test)]`)이라 맥에서도 트레이트 충족이 컴파일 시 검사된다 — Windows 전용 `cfg` 항목을 두지 않는다.
#[cfg(test)]
struct TestClosedPty;

#[cfg(test)]
impl MasterPty for TestClosedPty {
    fn resize(&self, _size: PtySize) -> Result<(), anyhow::Error> {
        Ok(())
    }
    fn get_size(&self) -> Result<PtySize, anyhow::Error> {
        Ok(PtySize { rows: 0, cols: 0, pixel_width: 0, pixel_height: 0 })
    }
    fn try_clone_reader(&self) -> Result<Box<dyn std::io::Read + Send>, anyhow::Error> {
        Ok(Box::new(std::io::empty()))
    }
    fn take_writer(&self) -> Result<Box<dyn std::io::Write + Send>, anyhow::Error> {
        Ok(Box::new(std::io::sink()))
    }
    // 아래 넷은 트레이트가 unix 에서만 요구한다(vendor/portable-pty/src/lib.rs:106·113·116·121).
    // `get_termios` 는 기본 구현이 있어 두지 않는다(nix 타입을 이름 짓지 않는다 = 새 의존 회피).
    #[cfg(unix)]
    fn process_group_leader(&self) -> Option<libc::pid_t> {
        None
    }
    #[cfg(unix)]
    fn as_raw_fd(&self) -> Option<std::os::unix::io::RawFd> {
        None
    }
    #[cfg(unix)]
    fn tty_name(&self) -> Option<PathBuf> {
        None
    }
}

/// ★(0.14.53 · U229 · 시험 전용) 좌석들의 PTY master 를 [`TestClosedPty`] 로 교체해 **원본을 떨어뜨린다**.
///
/// 【무엇을 증명하고 무엇을 증명하지 않는가 — 범위를 좁혀 적는다】
/// * **Windows (ConPTY)**: after unlocking, revoke the observer's close right
///   even for a removed seat. The reader still drains and publishes the exit.
/// * **unix**: ⛔**교체는 EOF 를 증명하지 않는다.** `try_clone_reader`·`take_writer` 가 master fd 를 각각
///   **dup** 하므로(`vendor/portable-pty/src/unix.rs:428`·`:437`) reader 는 독립 fd 를 들고 있고, master 원본을
///   떨어뜨려도 그 fd 는 닫히지 않는다. unix 의 EOF 는 **자식 종료로 slave 최종 참조가 사라질 때** 온다(종전과 같다).
///   그래서 unix 실행 경로에서는 이 함수가 **아무것도 하지 않는다** — 건드리면 `Surface::pty_master_fd` 캐시가
///   재사용 가능한 fd 번호가 되어 전경 판정이 엉킬 수 있다.
///
/// `windows` 를 **인자로** 받는다(저장소 관용구) — 맥에서 윈도우 갈래의 교체 동작을 검체로 재기 위해서다.
/// ★`master` 뮤텍스를 쥔 채 원본을 떨어뜨리지 않는다(`ClosePseudoConsole` 이 플러시로 막힐 수 있다).
#[cfg(test)]
pub(crate) fn test_release_conpty_on(seats: &[Arc<Surface>], windows: bool) -> usize {
    if !windows {
        return 0;
    }
    let mut released = 0usize;
    for s in seats {
        let mut guard = s.master.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::mem::replace(&mut *guard, Box::new(TestClosedPty) as Box<dyn MasterPty + Send>);
        drop(guard);
        #[cfg(windows)]
        s.teardown_console();
        drop(old);
        #[cfg(all(test, windows))]
        if let Some(t) = &s.push4 { t.mark(&t.e.drop_master); }
        released += 1;
    }
    released
}

/// ★(0.14.53 · U229 · 시험 전용) 계약 C-4 의 **비움**과 해제를 한 동작으로 묶은 공유 헬퍼 —
/// [`test_stop_daemon`] 과 계약 검체가 **같은 이 함수**를 쓴다(검체가 손으로 `take` 를 흉내내지 않는다).
/// `mem::take` 로 꺼내므로 호출 직후 등재부는 비고, 같은 데몬의 둘째 호출은 스냅샷이 비어 **무동작**이다.
/// `upgrade` 실패(= 좌석이 이미 drop 됐다 = reader 가 EOF 후처리를 끝냈다)는 **정상**이므로 건너뛴다.
/// 반환값은 (스냅샷 항목 수, 살아 있어 교체한 좌석 수)다.
#[cfg(test)]
pub(crate) fn test_drain_created_and_release(daemon: &Arc<Daemon>, windows: bool) -> (usize, usize) {
    let snapshot = std::mem::take(&mut *daemon.test_created.lock().unwrap_or_else(|e| e.into_inner()));
    let alive: Vec<Arc<Surface>> = snapshot.iter().filter_map(std::sync::Weak::upgrade).collect();
    let released = test_release_conpty_on(&alive, windows);
    (snapshot.len(), released)
}

/// A4578 INT2: every pane of `daemon` has finished starting, so it prints nothing more into its screen: the `zsh -lc "sleep 30"` of a test
/// pane has become its `sleep`. A condition in place of a fixed 700 ms pause, which a loaded machine could outlast. The 60 s bound only ends
/// a wait for a pane that never starts; it decides no result. Windows (`-Command "sleep 30"` stays inside PowerShell) keeps the pause.
#[cfg(test)]
pub(crate) fn test_panes_settled(daemon: &Daemon) {
    if cfg!(windows) {
        std::thread::sleep(std::time::Duration::from_millis(700));
        return;
    }
    let pids: Vec<u32> = daemon.surfaces.lock().unwrap().values().map(|s| s.pid).collect();
    assert!(!pids.is_empty(), "fixture: no pane to wait for"); // wallclock: guard no clock: the pause above is Windows only and returns there
    let until = Instant::now() + std::time::Duration::from_secs(60);
    for pid in pids {
        loop {
            // no child program: ps is setuid root, and the test slot's sandbox refuses to start such a program
            let (id, mut sys) = (sysinfo::Pid::from_u32(pid), sysinfo::System::new());
            let exe = sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::Always);
            sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&[id]), true, exe);
            if sys.process(id).and_then(|p| p.exe()).is_some_and(|e| e.ends_with("sleep")) {
                break;
            }
            assert!(Instant::now() < until, "fixture: pane process {pid} did not become its sleep"); // wallclock: guard the bound only ends a wait for a pane that never starts
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// Test only (A5860): a reader that leaves without its normal end, a panic for one, still sends its completion receipt. On the normal
/// path the receipt has gone out before (after the daemon Arc was dropped) and this finds nothing left to send.
#[cfg(test)]
struct ReaderReceiptOnExit<'a>(&'a Surface);
#[cfg(test)]
impl Drop for ReaderReceiptOnExit<'_> {
    fn drop(&mut self) {
        let mut completion = self.0.p1_e0_reader_completion.lock().unwrap_or_else(|e| e.into_inner());
        completion.0 = true;
        for sender in completion.1.drain(..) {
            let _ = sender.send(());
        }
    }
}

/// ★(0.14.53 · WP2 · B-433) **검체 끝정리 전용** — 상태 디렉터리를 지우기 전에 데몬의 좌석 PTY reader 배경 스레드를
/// 멈추고 그 EOF 후처리(`park_active_to_restored`/`park_expired_to_restored` → `persist_queue_state` 및
/// `surface.exited` 발행 · `Arc<Daemon>` 반납) 완료를 결정론적으로 증명하며, `recall_tx` 송신단을 교체해
/// `recall::spawn_writer` 수신 채널을 끊는다. 증명 범위: PTY reader EOF·WAL 영속 완결, 그리고 쓰기 스레드의 종료
/// (A5860: 둘 다 시계가 아니라 완료 영수증을 기다린다).
///
/// 【불변식】
/// 1. 모든 생성된 좌석(`surface.created`)의 자식을 종료·회수하고, 각 reader 스레드가 EOF 후처리(`persist_queue_state`)의
///    마지막 문장인 `surface.exited` 를 버스에 발행하고(`s.exited && s.exited_at.is_some()`) 클로저를 빠져나가
///    `Arc<Daemon>` 강한 참조를 놓을 때까지 기다린다.
/// 2. `recall_tx` 를 새 채널 송신단으로 교체해 `recall::spawn_writer` 의 수신 루프를 끝내고, 그 스레드의 종료 영수증(`test_recall_end`)을 기다린다(A5860).
/// 3. 비패닉 문맥에서는 ① 상태 디렉터리가 정리 전에 미리 삭제되지 않았음(`intact_at_entry && intact_at_exit`)
///    ② 모든 생성 좌석의 `surface.exited` 발행 및 `s.exited && s.exited_at.is_some()` 도달
///    ③ PTY reader 스레드의 `Arc<Daemon>` 반납(`strong_count == expected_strong`)
///    ④ (실패 주입 검체가 아닌 한) `queue.persist_failed` 0건 및 `queue_wal_durable()` 참을 단언한다.
#[cfg(test)]
pub(crate) fn test_stop_daemon(daemon: &Arc<Daemon>) {
    let sdir = state_dir(&daemon.socket_path);
    let intact_at_entry = sdir.exists() && sdir.join("operator.token").exists();
    let fault_injected = should_quiet_expected_persist_fail()
        || sdir.join("queue-expired.json").is_dir()
        || sdir.join("queue-state.json").is_dir()
        || crate::delivery::ledger_path(&daemon.socket_path).is_dir();
    let expected_strong = 1 + usize::from(daemon.activity.running.load(Ordering::Acquire));

    let surfaces: Vec<Arc<Surface>> = daemon
        .surfaces
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .cloned()
        .collect();
    let created: Vec<(u64, u32)> = daemon
        .bus
        .replay_after(0)
        .into_iter()
        .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("surface.created"))
        .filter_map(|e| {
            let sid = e.get("surface_id").and_then(|v| v.as_u64())?;
            let pid = e
                .get("payload")
                .and_then(|p| p.get("pid"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            Some((sid, pid))
        })
        .collect();

    // Completion receipts, taken before any child is killed (create_surface returned only after its reader was spawned).
    // A reader sends after it has published surface.exited and dropped its daemon Arc, so no clock is asked whether it is done.
    let readers: Vec<_> = daemon.test_created.lock().unwrap_or_else(|e| e.into_inner())
        .iter().filter_map(std::sync::Weak::upgrade).collect();
    let completions: Vec<_> = readers.iter().map(|surface| {
        crate::agent_queue_tests::p1_start_completion("stopped reader released daemon", |sender| {
            surface.p1_e0_subscribe_reader_completion(sender)
        })
    }).collect();

    for s in &surfaces {
        #[cfg(unix)]
        if s.pid > 1 && s.pid != std::process::id() {
            unsafe {
                let pgid = libc::getpgid(s.pid as libc::pid_t);
                if pgid == s.pid as libc::pid_t {
                    let _ = libc::kill(-pgid, libc::SIGKILL);
                }
            }
        }
        let mut child = s.child.lock().unwrap_or_else(|e| e.into_inner());
        let _kill = child.kill();
        #[cfg(all(test, windows))]
        if let Some(t) = &s.push4 {
            t.mark(if _kill.is_ok() { &t.e.kill_ok } else { &t.e.kill_err });
        }
        let _wait = child.wait();
        #[cfg(all(test, windows))]
        if let Some(t) = &s.push4 {
            if let Ok(status) = _wait {
                t.e.exit_code.store(status.exit_code() as u64, Ordering::Relaxed);
                t.mark(&t.e.waited);
            } else { t.mark(&t.e.wait_err); }
        }
    }
    #[cfg(unix)]
    for &(sid, pid) in &created {
        if !surfaces.iter().any(|s| s.id == sid) && pid > 1 && pid != std::process::id() {
            unsafe {
                let pgid = libc::getpgid(pid as libc::pid_t);
                if pgid == pid as libc::pid_t {
                    let _ = libc::kill(-pgid, libc::SIGKILL);
                } else {
                    let _ = libc::kill(pid as libc::pid_t, libc::SIGKILL);
                }
            }
        }
    }

    // ★(0.14.53 · U229 · 계약 C-4 의 O-2) `created` 수집(위) **뒤**, 대기 **앞**, `panicking` 가드 **앞**이 이 자리다.
    //   ⓐ 수집이 먼저이므로 "단언 대상인데 해제되지 않은 좌석"이 생길 수 없고(등재 ⊇ 버스),
    //   ⓑ 가드보다 앞이므로 패닉 중 `Drop` 에서도 해제만 하고 단언은 그대로 건너뛴다,
    //   ⓒ unix 에서는 `cfg!(windows)` 가 거짓이라 **무동작**이다(이 함수의 유닉스 결정론은 종전 그대로 자식 종료가 만든다).
    let _ = test_drain_created_and_release(daemon, cfg!(windows));

    #[cfg(all(test, windows))]
    let observed = surfaces.iter().find_map(|s| s.push4.as_ref().map(|t| (s.id, t)));
    #[cfg(all(test, windows))]
    if let Some((_, t)) = observed {
        t.e.deadline.store(t.time(Instant::now() + crate::agent_queue_tests::P1_GUARD), Ordering::Relaxed);
    }
    // The guard only ends a wait for a receipt that never comes; during a panic a missing receipt is not a second one.
    let panicking = std::thread::panicking();
    for completion in completions {
        let receipt = crate::agent_queue_tests::p1_wait_completion(completion, crate::agent_queue_tests::P1_GUARD);
        if !panicking {
            receipt.expect("test_stop_daemon: reader completion");
        }
    }
    #[cfg(all(test, windows))]
    if let Some((sid, t)) = observed {
        let exited = daemon.bus.replay_after(0).into_iter().any(|e| {
            e.get("name").and_then(|v| v.as_str()) == Some("surface.exited")
                && e.get("surface_id").and_then(|v| v.as_u64()) == Some(sid)
        });
        if exited && t.e.replay_seen.load(Ordering::Relaxed) == 0 {
            t.mark(&t.e.replay_seen);
        }
    }

    // Closing the channel ends the transcript writer; its receipt says that the thread is gone and its database is closed.
    *daemon.recall_tx.lock().unwrap_or_else(|e| e.into_inner()) = std::sync::mpsc::channel().0;
    let writer = crate::agent_queue_tests::p1_start_completion("stopped transcript writer ended", |sender| {
        daemon.test_recall_end.subscribe(sender);
        Ok(())
    });
    let receipt = crate::agent_queue_tests::p1_wait_completion(writer, crate::agent_queue_tests::P1_GUARD);
    if !panicking {
        receipt.expect("test_stop_daemon: transcript writer completion");
    }

    if std::thread::panicking() {
        return;
    }
    // The readers are gone, but a thread of a send or of a gentle stop may hold the daemon a little longer: wait until it lets go.
    let guard = Instant::now() + crate::agent_queue_tests::P1_GUARD;
    while Arc::strong_count(daemon) != expected_strong && Instant::now() < guard {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    let exited_ids: std::collections::HashSet<u64> = daemon
        .bus
        .replay_after(0)
        .into_iter()
        .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("surface.exited"))
        .filter_map(|e| e.get("surface_id").and_then(|v| v.as_u64()))
        .collect();
    for (sid, _) in &created {
        #[cfg(all(test, windows))]
        if let Some((id, t)) = observed {
            if id == *sid {
                t.mark(if exited_ids.contains(sid) { &t.e.final_seen } else { &t.e.final_missing });
            }
        }
        assert!(
            exited_ids.contains(sid),
            "test_stop_daemon: surface {sid} reader 스레드가 surface.exited 를 발행하기 전에 시한을 넘겼다"
        );
    }
    for s in &surfaces {
        assert!(
            s.exited.load(Ordering::Acquire)
                && s.exited_at.lock().unwrap_or_else(|e| e.into_inner()).is_some(),
            "test_stop_daemon: surface {} exited/exited_at 표식이 서지 않았다",
            s.id
        );
    }
    assert_eq!(
        Arc::strong_count(daemon),
        expected_strong,
        "test_stop_daemon: 데몬 Arc 강한 참조가 {expected_strong} 이 아니다 — 배경 스레드가 아직 살아 있다"
    );
    let persist_failures: Vec<Value> = daemon
        .bus
        .replay_after(0)
        .into_iter()
        .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("queue.persist_failed"))
        .collect();
    let intact_at_exit = sdir.exists() && sdir.join("operator.token").exists();
    assert!(
        intact_at_entry && intact_at_exit,
        "test_stop_daemon: 배경 스레드를 멈추기 전에 상태 디렉터리({})를 먼저 지웠다(intact_entry={}, intact_exit={}, persist_failed={})",
        sdir.display(),
        intact_at_entry,
        intact_at_exit,
        persist_failures.len()
    );
    if !fault_injected {
        assert!(
            persist_failures.is_empty() && daemon.queue_wal_durable(),
            "test_stop_daemon: 배경 스레드 정리 중 큐 영속 실패가 발생했다: {persist_failures:?}"
        );
    }
}

/// E0-only teardown: actual reader completion through the sole P1 event waiter.
#[cfg(test)]
pub(crate) fn p1_e0_stop_daemon(daemon: &Arc<Daemon>) {
    let sdir = state_dir(&daemon.socket_path);
    let intact_at_entry = sdir.exists() && sdir.join("operator.token").exists();
    let fault_injected = should_quiet_expected_persist_fail()
        || sdir.join("queue-expired.json").is_dir()
        || sdir.join("queue-state.json").is_dir()
        || crate::delivery::ledger_path(&daemon.socket_path).is_dir();
    let expected_strong = 1 + usize::from(daemon.activity.running.load(Ordering::Acquire));

    let surfaces: Vec<Arc<Surface>> = daemon
        .surfaces
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .cloned()
        .collect();
    let created: Vec<(u64, u32)> = daemon
        .bus
        .replay_after(0)
        .into_iter()
        .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("surface.created"))
        .filter_map(|e| {
            let sid = e.get("surface_id").and_then(|v| v.as_u64())?;
            let pid = e
                .get("payload")
                .and_then(|p| p.get("pid"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            Some((sid, pid))
        })
        .collect();

    // create_surface returned only after its reader was spawned; registration and completed ACK share one mutex.
    let readers: Vec<_> = daemon.test_created.lock().unwrap_or_else(|e| e.into_inner())
        .iter().filter_map(std::sync::Weak::upgrade).collect();
    let completions: Vec<_> = readers.iter().map(|surface| {
        crate::agent_queue_tests::p1_start_completion("E0 reader released daemon", |sender| {
            surface.p1_e0_subscribe_reader_completion(sender)
        })
    }).collect();

    for s in &surfaces {
        #[cfg(unix)]
        if s.pid > 1 && s.pid != std::process::id() {
            unsafe {
                let pgid = libc::getpgid(s.pid as libc::pid_t);
                if pgid == s.pid as libc::pid_t {
                    let _ = libc::kill(-pgid, libc::SIGKILL);
                }
            }
        }
        let mut child = s.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(unix)]
    for &(sid, pid) in &created {
        if !surfaces.iter().any(|s| s.id == sid) && pid > 1 && pid != std::process::id() {
            unsafe {
                let pgid = libc::getpgid(pid as libc::pid_t);
                if pgid == pid as libc::pid_t {
                    let _ = libc::kill(-pgid, libc::SIGKILL);
                } else {
                    let _ = libc::kill(pid as libc::pid_t, libc::SIGKILL);
                }
            }
        }
    }

    // ★(0.14.53 · U229 · 계약 C-4 의 O-2) `created` 수집(위) **뒤**, 대기 **앞**, `panicking` 가드 **앞**이 이 자리다.
    //   ⓐ 수집이 먼저이므로 "단언 대상인데 해제되지 않은 좌석"이 생길 수 없고(등재 ⊇ 버스),
    //   ⓑ 가드보다 앞이므로 패닉 중 `Drop` 에서도 해제만 하고 단언은 그대로 건너뛴다,
    //   ⓒ unix 에서는 `cfg!(windows)` 가 거짓이라 **무동작**이다(이 함수의 유닉스 결정론은 종전 그대로 자식 종료가 만든다).
    let _ = test_drain_created_and_release(daemon, cfg!(windows));

    for completion in completions {
        crate::agent_queue_tests::p1_wait_completion(completion, std::time::Duration::from_secs(120))
            .expect("E0 reader released daemon completion");
    }
    // No best-effort transcript-file sleep: closing recall_tx retains the original stop signal.
    *daemon.recall_tx.lock().unwrap_or_else(|e| e.into_inner()) = std::sync::mpsc::channel().0;

    if std::thread::panicking() {
        return;
    }

    let exited_ids: std::collections::HashSet<u64> = daemon
        .bus
        .replay_after(0)
        .into_iter()
        .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("surface.exited"))
        .filter_map(|e| e.get("surface_id").and_then(|v| v.as_u64()))
        .collect();
    for (sid, _) in &created {
        assert!(
            exited_ids.contains(sid),
            "test_stop_daemon: surface {sid} reader 스레드가 surface.exited 를 발행하기 전에 시한을 넘겼다"
        );
    }
    for s in &surfaces {
        assert!(
            s.exited.load(Ordering::Acquire)
                && s.exited_at.lock().unwrap_or_else(|e| e.into_inner()).is_some(),
            "test_stop_daemon: surface {} exited/exited_at 표식이 서지 않았다",
            s.id
        );
    }
    assert_eq!(
        Arc::strong_count(daemon),
        expected_strong,
        "test_stop_daemon: 데몬 Arc 강한 참조가 {expected_strong} 이 아니다 — 배경 스레드가 아직 살아 있다"
    );
    let persist_failures: Vec<Value> = daemon
        .bus
        .replay_after(0)
        .into_iter()
        .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("queue.persist_failed"))
        .collect();
    let intact_at_exit = sdir.exists() && sdir.join("operator.token").exists();
    assert!(
        intact_at_entry && intact_at_exit,
        "test_stop_daemon: 배경 스레드를 멈추기 전에 상태 디렉터리({})를 먼저 지웠다(intact_entry={}, intact_exit={}, persist_failed={})",
        sdir.display(),
        intact_at_entry,
        intact_at_exit,
        persist_failures.len()
    );
    if !fault_injected {
        assert!(
            persist_failures.is_empty() && daemon.queue_wal_durable(),
            "test_stop_daemon: 배경 스레드 정리 중 큐 영속 실패가 발생했다: {persist_failures:?}"
        );
    }
}

/// 영속 상태 디렉터리 — 소켓과 같은 곳 (unix). Windows는 LOCALAPPDATA 하위.
/// RC-13: Windows에서 부서 데몬마다 pipe명 슬러그로 **고유 디렉토리**를 파생해 transcripts.db·feed.jsonl
/// 격리를 보장한다(구: 모든 부서가 단일 %LOCALAPPDATA%\cys 공유 → SQLite 락 경합·부서간 오염).
/// 기본 데몬(`\\.\pipe\cys`)은 %LOCALAPPDATA%\cys 유지(호환 예외·마이그레이션 불요).
pub fn state_dir(socket_path: &std::path::Path) -> PathBuf {
    #[cfg(windows)]
    {
        // ★(R2F-DM · 시험 빌드 전용) 소켓이 이름 있는 파이프가 아니라 **파일 시스템 경로**이면 유닉스처럼 그 부모 폴더가 상태 폴더다 — 검체는 임시 폴더마다
        //   같은 파일 이름(`cysd.sock`)을 쓰는데, 아래 슬러그 식은 마지막 성분만 보므로 이 문장이 없으면 모든 검체가 `%LOCALAPPDATA%\cys\cysdsock` 한 곳을 나눠 쓴다
        //   (윈도우 데몬 검체 196 실패의 다수 · 실측). 제품 빌드(`not(test)`)에는 이 문장이 컴파일되지 않는다 — 아래 식은 한 글자도 바꾸지 않았다.
        #[cfg(test)]
        if let Some(dir) = fs_socket_state_dir(socket_path) {
            return dir;
        }
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        let root = PathBuf::from(base).join("cys");
        let slug = pipe_slug(socket_path);
        if slug.is_empty() || slug == "cys" {
            root // 기본 데몬 — 기존 경로 유지(호환)
        } else {
            root.join(slug) // 부서 데몬 — 슬러그별 격리 디렉토리
        }
    }
    #[cfg(not(windows))]
    {
        socket_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// ★GUI 오퍼레이터 승인(오너 2026-07-15): 오퍼레이터 토큰 파일 기록 — unix는 0600(소유자 전용)을
/// 생성·기존 파일 양쪽에 강제한다(mode()는 생성 시에만 적용되므로 set_permissions로 재강제 —
/// 이전 실행이 넓은 권한으로 남긴 파일도 조인다). Windows는 %LOCALAPPDATA%(사용자 프로필 경계)
/// 하위라 별도 ACL 없이 기록 — named pipe owner-only DACL과 동일한 단일-사용자 신뢰경계(M11 수준).
/// 이 토큰은 "데몬 state 디렉토리를 읽을 수 있는 오퍼레이터(사람) 세션" 증명이지 암호학적 방어가
/// 아니다 — 동일 사용자 프로세스는 누구나 읽을 수 있다(정직한 한계 = DESIGN-ko.md §3.2).
fn write_operator_token(path: &std::path::Path, token: &str) -> std::io::Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(token.as_bytes())?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(not(unix))]
    {
        let mut f = std::fs::File::create(path)?;
        f.write_all(token.as_bytes())
    }
}

/// 데몬과 같은 디렉터리에 놓인 형제 `cys` CLI 경로.
/// Windows에서는 실행파일명이 `cys.exe`이므로 플랫폼별 확장자를 붙인다
/// Windows: 데몬(cysd)이 스폰하는 콘솔 자식(CLI·셸·taskkill 등)이 콘솔 창을 띄우지 않게
/// CREATE_NO_WINDOW 를 건다(Win11 기본터미널=Windows Terminal 일 때 매 스폰마다 검은 창이
/// 순간 떠오르는 flash 차단). 타 OS 무동작. std·tokio Command 모두 지원.
///
/// ★(U-7 결손 수리 · 2026-08-24) **이 트레이트는 더 이상 flag 를 스스로 정하지 않는다.**
/// 종전엔 `CREATE_NO_WINDOW`(0x0800_0000) flag 를 직접 얹어 `cys::ChildLifetime` 과 나란한
/// **두 번째 정의처**였고, U-7 이 주장한 "단일 정의처"는 그래서 거짓이었다. 실패 시나리오는
/// 조용하다: `creation_flags` 는 누적이 아니라 **덮어쓰기**라
/// `.spawn_policy(ChildLifetime::GroupScoped).hide_console()` 로 쓰면 `CREATE_NEW_PROCESS_GROUP`
/// 이 **소리 없이 사라져** 프로세스 원장의 pgid 회수 계약이 무력화되고 부모 콘솔의 Ctrl-C 로
/// 자식이 동반 사망한다 — mac/Linux 는 무증상이라 CI 는 전부 초록이다.
///
/// 지금은 등급 `Attached`(= 분리 없음 + Windows 콘솔 창 은폐)의 **별칭**이다. flag word 는
/// `cys::ChildLifetime::win_creation_flags` 한 곳이 정한다. 값·행동은 종전과 동일하고
/// (`Attached` → `CREATE_NO_WINDOW` 단독 · unix 무동작), 바뀐 것은 정의처 수뿐이다.
/// ★남은 위험은 **병용**이다(등급을 선언한 자식에 이 별칭을 이어 붙이는 것) — 그 조합은
/// `spawn_policy_tests::lifetime_grade_and_hide_console_are_never_mixed` 가 기계로 막는다.
pub trait HideConsole {
    fn hide_console(&mut self) -> &mut Self;
}
impl HideConsole for std::process::Command {
    fn hide_console(&mut self) -> &mut Self {
        cys::SpawnPolicy::spawn_policy(self, cys::ChildLifetime::Attached)
    }
}
impl HideConsole for tokio::process::Command {
    fn hide_console(&mut self) -> &mut Self {
        cys::SpawnPolicy::spawn_policy(self, cys::ChildLifetime::Attached)
    }
}

/// (cys.rs `sibling_daemon_path`·main.rs `ensure_daemon`과 동일 패턴).
/// 형제 바이너리가 없으면 PATH 탐색용 파일명만 반환한다.
pub fn sibling_cli_path() -> PathBuf {
    let name = if cfg!(windows) { "cys.exe" } else { "cys" };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// 큐 WAL(P7)의 안정 메시지 id — FNV-1a 64로 (surface_id, text)에서 파생.
/// 재기동을 넘어 동일 논리 메시지가 같은 mid를 갖게 해, queue-state.json 이중 replay 시
/// dedup이 성립한다. (동일 surface의 동일 텍스트는 하나로 수렴 — MVP 멱등, Phase 4에서 enqueue-seq 태깅 승격.)
fn queue_mid(sid: u64, text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{sid}\u{0}{text}").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("q{h:016x}")
}

/// queue-state.json replay: 엔트리 배열을 **파일 등장순 보존**으로 dedup 복원한다.
///
/// ★G1(W2-A) 재작성: 종전 HashMap.into_values()는 해시-랜덤 순서라 '레거시 seq=파일 등장순
/// 재발급' 합성 규칙과 WAL 라운드트립이 성립 불가였다 — Vec(순서) + HashSet(dedup)으로 교체.
/// dedup 키 = id 우선·부재 시 mid(레거시). 둘 다 없으면 폐기(신원 불능 — fail-safe).
///
/// 레거시(구 WAL: {mid, surface_id, text, role}만) 항목의 신 필드 합성 규칙:
/// - id = mid 재사용 — 레거시 항목도 재기동 간 동일 ID를 갖는다(안정성 유지).
/// - seq = 파일 등장순 재발급(1-기반) — 병합·정렬의 타이브레이커 근거.
/// - enqueued_at = **복원 시각**(0.0 금지 · BLOCKER) — 0.0 합성 시 업그레이드 재기동 직후 전
///   레거시 항목이 wait≈수십억 초로 즉시 overdue 최전선 배달되고 typing 가드가 무방비인
///   부트체인 최취약 창에서 stale 백로그가 폭주한다.
/// from/origin은 합성하지 않는다(없는 정보를 지어내지 않는다 — 소비측 unwrap_or 폴백).
///
/// 파일 부재/파손이면 빈 벡터(fail-safe — 큐 없음이 기본).
///
/// ★비타입 감사 지점 ①(§Daemon::restored_queue) — QueueEntry 스키마 변경 시 여기의
/// 레거시 합성이 전 항목에 신 필드를 보장해야 하류(rehome·queue.list)가 결손 없이 읽는다.
/// Begins the reason of a daemon that runs without its endpoint lock. Every other reason in that field is a start that could not prove its queue.
pub(crate) const ENDPOINT_LOCK_UNAVAILABLE: &str = "endpoint lock unavailable: ";

fn legacy_queue_fault(dir: &std::path::Path) -> Option<String> {
    if read_write_holds(dir).is_err() {
        return Some(WRITE_HOLDS_FILE.to_owned());
    }
    ["queue-state.json", "queue-expired.json"].into_iter()
        .find(|name| load_queue_file(dir, name).incomplete)
        .map(str::to_owned)
}

fn load_queue_state(dir: &std::path::Path) -> QueueWalRead {
    load_queue_file(dir, "queue-state.json")
}

/// 큐 WAL 한 파일의 판독 결과 — **행 목록과 "끝까지 이해했는가" 를 함께** 돌려준다.
///
/// ★(0.14.31 · 독립 판정 triage X4) 종전에는 `Vec` 하나였고 읽기 실패·JSON 파손이
/// **빈 큐와 같은 모양**이었다. 그 모양을 하류(`alert_route::reconcile_restored_admissions`)가
/// "큐가 이미 소비했다" 로 읽어 보관된 경보를 지웠다 — 배달·만료·폐기 어느 것도 확인되지 않은
/// 채로. 결측은 값이 아니다: 부재(NotFound)와 판독 실패를 여기서 가른다.
#[derive(Default)]
pub(crate) struct QueueWalRead {
    pub(crate) rows: Vec<serde_json::Value>,
    /// 파일이 **있었는데** 그 내용을 온전히 복원하지 못했다(읽기 실패 · JSON 파손 ·
    /// 신원 불능 행 건너뜀). 부재는 `false` 다 — 없는 파일은 잃은 것이 없다.
    pub(crate) incomplete: bool,
    /// 파일을 **한 줄도 해석하지 못했다**(읽기 실패 · JSON 파손). 이때만 원본을 옆으로 보존한다 —
    /// 파싱에 성공한 파일은 해석 가능한 내용이 전부 메모리에 있으므로 다음 영속이 그것을 되쓴다.
    pub(crate) unreadable: bool,
}

/// ★(0.14.31 · WP-5 M) 큐 WAL 파일 판독 본체 — 활성(`queue-state.json`)·만료(`queue-expired.json`)
/// 두 파일이 같은 합성·dedup 규칙을 탄다(규칙 세목은 `load_queue_state` doc).
pub(crate) fn load_queue_file(dir: &std::path::Path, name: &str) -> QueueWalRead {
    // ★부재와 실패를 가른다(triage X4). NotFound 만 "잃은 것 없음" 이고, 권한·EISDIR·I/O
    //   오류와 JSON 파손은 **파일이 있는데 못 읽은 것**이라 하류가 빈 큐로 읽으면 안 된다.
    match std::fs::read_to_string(dir.join(name)) {
        Ok(content) => decode_queue_wal(&content, name),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => QueueWalRead::default(),
        Err(e) => {
            eprintln!("[cysd] 큐 WAL '{name}' 판독 실패({e}) — 빈 큐로 읽지 않는다(복원 불완전 표시)");
            QueueWalRead { rows: Vec::new(), incomplete: true, unreadable: true }
        }
    }
}

/// Parse both legacy and current rows with the same restore rules. The caller
/// proves the bytes are from a complete, stable read before using this at boot.
pub(crate) fn decode_queue_wal(content: &str, name: &str) -> QueueWalRead {
    let mut out = QueueWalRead::default();
    let mut seen = std::collections::HashSet::new();
    let restored_at = now_epoch();
    match serde_json::from_str::<Vec<serde_json::Value>>(content) {
        Ok(arr) => {
            for (pos, mut it) in arr.into_iter().enumerate() {
                let mid = it.get("mid").and_then(|v| v.as_str()).map(str::to_string);
                let key = it
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| mid.clone());
                let Some(key) = key else {
                    // 신원 불능 항목은 복원하지 않는다 — 그러나 **버렸다는 사실**은 남긴다.
                    out.incomplete = true;
                    continue;
                };
                if !seen.insert(key) {
                    continue; // 이중 replay dedup — 파일 첫 등장 항목 승
                }
                if let Some(obj) = it.as_object_mut() {
                    if !obj.contains_key("id") {
                        if let Some(m) = &mid {
                            obj.insert("id".into(), json!(m)); // 레거시: id=mid 재사용
                        }
                    }
                    if !obj.contains_key("seq") {
                        obj.insert("seq".into(), json!((pos as u64) + 1)); // 파일 등장순 재발급
                    }
                    if !obj.contains_key("enqueued_at") {
                        obj.insert("enqueued_at".into(), json!(restored_at)); // 복원 시각(0.0 금지)
                    }
                }
                out.rows.push(it);
            }
        }
        Err(error) => {
            eprintln!("[cysd] 큐 WAL '{name}' 파싱 실패({error}) — 빈 큐로 읽지 않는다(복원 불완전 표시)");
            out.incomplete = true;
            out.unreadable = true;
        }
    }
    out
}

/// 판독하지 못한 큐 WAL 을 **유일한 이름으로 옆에 치운다**(원본 보존).
///
/// ★자기치유 전소 차단: 판독 실패 뒤에도 `persist_queue_state` 는 30초마다 그 이름 위에
/// 메모리(=비어 있거나 부분 복원된) 큐를 원자 치환한다 — 그 순간 못 읽은 원본의 마지막 사본이
/// 사라진다. 치우기에 실패하면 아무것도 하지 않는다(원본을 건드리지 않는 쪽으로 틀린다).
/// 반환: **치웠는가**(치울 것이 없던 경우도 성공). `false` 는 "판독하지 못한 원본이 그 이름
/// 그대로 남아 있다" 는 뜻이고, 그 동안 그 이름에 대한 쓰기는 [`Daemon::wal_write_blocked`] 가
/// 거절한다 — 보존 실패를 로그 한 줄로 흘려보내면 뒤이은 성공적인 영속이 원본을 덮는다.
fn preserve_unreadable_queue_wal(dir: &std::path::Path, name: &str) -> bool {
    let src = dir.join(name);
    if !src.exists() {
        return true; // 치울 것이 없다 = 덮어쓸 원본도 없다
    }
    let base = format!("{name}.corrupt-{}-{}", now_epoch() as u64, std::process::id());
    let mut target = dir.join(&base);
    for n in 1..64u32 {
        if !target.exists() {
            break;
        }
        target = dir.join(format!("{base}.{n}"));
    }
    if target.exists() {
        eprintln!("[cysd] 큐 WAL '{name}' 보존 실패(격리 이름이 모두 선점됨) — 원본 무접촉");
        return false;
    }
    match std::fs::rename(&src, &target) {
        Ok(()) => {
            eprintln!(
                "[cysd] 큐 WAL '{name}' 을 판독하지 못해 '{}' 로 보존했다 — 다음 영속이 원본을 덮지 않는다",
                target.display()
            );
            true
        }
        Err(e) => {
            eprintln!("[cysd] 큐 WAL '{name}' 보존 실패({e}) — 원본 무접촉(그 이름에 대한 쓰기를 거절한다)");
            false
        }
    }
}

/// ★(0.14.31 · 수렴 R2 · triage X4 잔여) **보존하지 못한 WAL 위에는 쓰지 않는다.**
///
/// 판정: 그 이름이 아직 미보존 집합에 있으면 **먼저 보존을 다시 시도**하고(외부 핸들이 닫힌
/// 뒤라면 여기서 성공한다), 그래도 못 치우면 사유를 돌려준다 → 호출부가 그 치환을 거절한다.
/// 순수 판정으로 뽑아 두어 검체가 데몬 없이도 같은 자리를 잰다.
fn wal_write_verdict(
    unpreserved: &mut std::collections::BTreeSet<&'static str>,
    dir: &std::path::Path,
    name: &'static str,
) -> Option<String> {
    if !unpreserved.contains(name) {
        return None;
    }
    if preserve_unreadable_queue_wal(dir, name) {
        unpreserved.remove(name);
        return None;
    }
    Some(format!(
        "판독하지 못한 큐 WAL '{name}' 을 아직 옆으로 치우지 못했다 — 그 위에 (복원하지 못한) 메모리 큐를 쓰지 않는다"
    ))
}

// Feed RPC requests are capped at 10 MiB. Leave room for the original payload and its
// resolution in one snapshot, while bounding the allocation for a garbage journal line.
const FEED_MAX_RECORD_BYTES: usize = 64 * 1024 * 1024;

fn open_feed(path: &std::path::Path, append: bool) -> io::Result<(std::fs::File, u64)> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).append(append).create(append);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "feed journal is not a regular file"));
    }
    Ok((file, metadata.len()))
}

#[derive(Default)]
struct FeedReplay {
    items: Vec<FeedItem>,
    unparsed: VecDeque<Vec<u8>>,
    can_compact: bool,
}

fn restore_feed(path: &std::path::Path) -> FeedReplay {
    let open = open_feed(path, false).map(|(file, len)| file.take(len));
    let mut reader = match open {
        Ok(snapshot) => BufReader::new(snapshot),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return FeedReplay::default(),
        Err(error) => {
            eprintln!("[cysd] feed.jsonl replay open failed: {error}");
            return FeedReplay::default();
        }
    };
    let mut by_id = HashMap::<String, FeedItem>::new();
    let mut line = Vec::new();
    const FEED_UNPARSED_KEEP: usize = 200;
    let mut unparsed: VecDeque<Vec<u8>> = VecDeque::new();
    let mut unparsed_bytes = 0;
    let mut unparsed_over_budget = false;
    let (mut torn, mut malformed, mut oversized) = (0_u64, 0_u64, 0_u64);
    let read: io::Result<()> = (|| {
        loop {
            line.clear();
            if (&mut reader).take((FEED_MAX_RECORD_BYTES + 1) as u64).read_until(b'\n', &mut line)? == 0 {
                break;
            }
            let delimited = line.last() == Some(&b'\n');
            if delimited {
                line.pop();
            }
            if line.len() > FEED_MAX_RECORD_BYTES {
                oversized += 1;
                reader.skip_until(b'\n')?;
            } else if let Some(item) = std::str::from_utf8(&line)
                .ok().and_then(|text| serde_json::from_str::<FeedItem>(text).ok())
            {
                // Terminal snapshots win even when a racing pending snapshot was
                // appended later. A complete legacy object without a LF is readable.
                if !by_id.get(&item.request_id).is_some_and(|prev| {
                    prev.status != "pending" && item.status == "pending"
                }) {
                    by_id.insert(item.request_id.clone(), item);
                }
            } else if !line.iter().all(u8::is_ascii_whitespace) {
                if delimited {
                    malformed += 1;
                    if !unparsed_over_budget {
                        if unparsed.len() == FEED_UNPARSED_KEEP {
                            unparsed_bytes -= unparsed.pop_front().unwrap().len();
                        }
                        if unparsed_bytes + line.len() + 1 <= FEED_MAX_RECORD_BYTES {
                            line.push(b'\n');
                            unparsed_bytes += line.len();
                            unparsed.push_back(line.clone());
                        } else {
                            unparsed_over_budget = true;
                            unparsed.clear();
                        }
                    }
                } else {
                    torn += 1;
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = &read {
        eprintln!("[cysd] feed.jsonl replay read failed: {error}");
    }
    if torn + malformed + oversized != 0 {
        eprintln!(
            "[cysd] feed.jsonl replay skipped: torn tail={torn}, malformed delimited rows={malformed}, oversized rows={oversized}"
        );
    }
    FeedReplay {
        items: by_id.into_values().collect(),
        unparsed,
        // An unread or oversized row might be valid. Keep the original file if
        // replay did not cover it or its preserved corruption exceeds our budget.
        can_compact: read.is_ok() && oversized == 0 && !unparsed_over_budget,
    }
}

fn compact_feed(
    path: &std::path::Path,
    unparsed: VecDeque<Vec<u8>>,
    items: &[FeedItem],
) -> io::Result<()> {
    let mut replacement = Vec::new();
    for line in unparsed.into_iter().map(Ok).chain(items.iter().map(encode_feed_record)) {
        let line = line?;
        if replacement.len() + line.len() > FEED_MAX_RECORD_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "feed compaction exceeds memory budget"));
        }
        replacement.extend_from_slice(&line);
    }
    // This helper creates a unique same-directory file, writes and syncs it,
    // and renames it over the journal only after the sync succeeds.
    cys::pack::write_atomic_durable(path, &replacement)
}

fn encode_feed_record(item: &FeedItem) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(item).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if line.len() > FEED_MAX_RECORD_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "feed record exceeds journal line limit"));
    }
    line.push(b'\n');
    Ok(line)
}

// Called before startup publishes the daemon, or while the daemon holds feed_persist_lock.
fn append_feed_records(
    path: &std::path::Path,
    lines: impl IntoIterator<Item = io::Result<Vec<u8>>>,
) -> io::Result<()> {
    let (mut file, len) = open_feed(path, true)?;
    if len != 0 {
        let mut last = [0];
        file.seek(SeekFrom::Start(len - 1))?;
        file.read_exact(&mut last)?;
        if last[0] != b'\n' {
            // Seal the old fragment first. Killing this writer here still leaves the
            // next writer at a record boundary.
            file.write_all(b"\n")?;
        }
    }
    for line in lines {
        file.write_all(&line?)?;
    }
    file.sync_all()
}

impl Daemon {
    pub fn new(socket_path: PathBuf) -> Arc<Self> {
        Self::new_with_queue_quarantine(socket_path, None, None, None)
    }

    #[cfg(unix)]
    pub(crate) fn new_without_endpoint_lock(socket_path: PathBuf, error: String) -> Arc<Self> {
        Self::new_with_queue_held(socket_path, format!("{ENDPOINT_LOCK_UNAVAILABLE}{error}"))
    }

    /// The daemon runs, and the queue is held until a start can prove it. The queue files stay as they are.
    pub(crate) fn new_with_queue_held(socket_path: PathBuf, error: String) -> Arc<Self> {
        let dir = state_dir(&socket_path);
        match crate::queue_quarantine::prepare_lockless_history(&dir) {
            Ok(Some(crate::queue_quarantine::Startup::VerifiedHistory { runtime, restore })) => {
                Self::new_with_queue_quarantine(socket_path, Some(runtime), Some(error), Some(restore))
            }
            _ => Self::new_with_queue_quarantine(socket_path, None, Some(error), None),
        }
    }

    pub(crate) fn new_from_queue_startup(
        socket_path: PathBuf,
        startup: crate::queue_quarantine::Startup,
    ) -> Arc<Self> {
        match startup {
            crate::queue_quarantine::Startup::Ordinary(restore) => {
                Self::new_with_queue_quarantine(socket_path, None, None, Some(restore))
            }
            crate::queue_quarantine::Startup::VerifiedHistory { runtime, restore } => {
                Self::new_with_queue_quarantine(socket_path, Some(runtime), None, Some(restore))
            }
            crate::queue_quarantine::Startup::Quarantined { runtime, worker: _ } => {
                Self::new_with_queue_quarantine(socket_path, Some(runtime), None, None)
            }
        }
    }

    fn new_with_queue_quarantine(
        socket_path: PathBuf,
        quarantine: Option<Arc<crate::queue_quarantine::Runtime>>,
        endpoint_error: Option<String>,
        legacy_restore: Option<crate::queue_quarantine::LegacyRestore>,
    ) -> Arc<Self> {
        #[cfg(windows)]
        crate::conpty_exit::CLOSER.start();
        let dir = state_dir(&socket_path);
        let _ = std::fs::create_dir_all(&dir);
        let feed_path = dir.join("feed.jsonl");
        let FeedReplay { items: mut restored, unparsed, can_compact } = restore_feed(&feed_path);
        restored.sort_by(|a, b| {
            a.created_at
                .partial_cmp(&b.created_at)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let rec = reconcile_restored_feed(
            &mut restored,
            now_epoch(),
            feed_notice_ttl_from(std::env::var("CYS_FEED_NOTICE_TTL_SECS").ok().as_deref()),
        );
        if rec != RestoredFeedReconcile::default() {
            eprintln!(
                "[cysd] feed 재시작 정리: 고아 화면감지 {}건(stale-restart) · 만료 알림 {}건(expired-notice) — 서빙 전·allow 0",
                rec.stale_restart, rec.expired_notice
            );
        }
        const FEED_RETAIN: usize = 1000;
        let mut drop_n = restored.iter().filter(|i| i.status != "pending").count()
            .saturating_sub(FEED_RETAIN);
        restored.retain(|item| {
            if item.status != "pending" && drop_n > 0 {
                drop_n -= 1;
                return false;
            }
            true
        });
        if can_compact {
            if let Err(error) = compact_feed(&feed_path, unparsed, &restored) {
                eprintln!("[cysd] feed.jsonl compaction failed: {error}");
            }
        }
        // T4-15 kill-switch 상태 복원 — 재부팅 후에도 pause는 유지된다 (명시 resume까지)
        // ★(성찰 2회 · 2/3) **손상 = fail-closed.** 종전에는 읽기·파싱 실패가 `.ok()` 로 접혀
        //   paused=false 가 됐다 — 부분 쓰기(비원자 `fs::write` 시절)·빈 파일·손상이 kill-switch 를
        //   조용히 풀었다(fail-open). 이제 파일이 **존재하는데** 읽을 수 없거나 JSON 이 아니거나
        //   `paused` 불리언이 없으면 동결 유지(reason·설정자 None · since=now) + stderr 1줄.
        //   부재(NotFound)만 "동결 없음" 이고, 명시 `{"paused":false}` 도 동결 없음이다.
        //   실패 방향: 손상이면 **동결 쪽** — 운영자가 `cys resume` 으로 해제하면 `persist_pause` 가
        //   완본을 다시 써 손상이 지워진다. 영속은 `write_json_atomic` 이라 새 손상은 생기지 않는다.
        let corrupt_pause = |what: &str| -> Option<PauseInfo> {
            eprintln!("[cysd] autopilot.json 손상 — 동결 유지 · cys resume 로 해제 ({what})");
            Some(PauseInfo {
                since: now_epoch(),
                reason: None,
                actor_pid: None,
                actor_surface: None,
                actor_role: None,
            })
        };
        let pause_restored: Option<PauseInfo> =
            match std::fs::read_to_string(dir.join("autopilot.json")) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => corrupt_pause(&format!("읽기 실패: {e}")),
                Ok(s) => match serde_json::from_str::<serde_json::Value>(&s) {
                    Err(e) => corrupt_pause(&format!("JSON 파싱 실패: {e}")),
                    Ok(v) => match v["paused"].as_bool() {
                        None => corrupt_pause("paused 불리언 부재"),
                        Some(false) => None,
                        Some(true) => Some(PauseInfo {
                            since: v["since"].as_f64().unwrap_or_else(now_epoch),
                            // 실패 방향: 구 포맷의 빈 사유·읽을 수 없는 설정자는 결측으로 복원하고
                            // pause 는 유지한다.
                            reason: v["reason"]
                                .as_str()
                                .map(|r| r.trim().to_string())
                                .filter(|r| !r.is_empty()),
                            actor_pid: v["actor_pid"].as_u64().and_then(|p| u32::try_from(p).ok()),
                            actor_surface: v["actor_surface"].as_u64(),
                            actor_role: v["actor_role"].as_str().map(str::to_string),
                        }),
                    },
                },
            };
        // ★GUI 오퍼레이터 승인(오너 2026-07-15): 오퍼레이터 토큰 발급 — 소켓 listen 전(new 내부)에
        // 기동마다 재발급·덮어쓰기해 파일=메모리 정합을 데몬 재시작(churn)에도 유지한다. GUI(Tauri)가
        // 이 파일을 매 호출 신선 재독해 feed.reply에 첨부. 실패는 비치명(로그만) — 부트체인 차단 금지.
        cys::app_only::read_switch(&dir, &cys::pack::pack_dir());
        std::thread::spawn(crate::approval::started); // a keychain that does not answer holds up approvals, never the start
        let operator_token = match crate::channels::random_token_hex() {
            Ok(tok) => match write_operator_token(&dir.join("operator.token"), &tok) {
                Ok(()) => Some(tok),
                Err(e) => {
                    eprintln!("cysd: operator.token 기록 실패(GUI 오퍼레이터 승인 면제 비활성): {e}");
                    None
                }
            },
            Err(e) => {
                eprintln!("cysd: 오퍼레이터 토큰 발급 실패(GUI 오퍼레이터 승인 면제 비활성): {e}");
                None
            }
        };
        // 큐 WAL 복원: queue-state.json을 파일 등장순 보존·id(레거시=mid) dedup으로 replay
        // (미배달 큐 재기동 생존·P7). ★G1(W2-A): queue_seq 시드 계산이 이 복원분을 근거로
        // 하므로 struct init 전에 먼저 로드한다 — 시드 = max(seq)+1(WAL 부재 시 1)로
        // 재기동 후 발급 seq가 살아있는 복원 항목과 절대 겹치지 않는다.
        let fallback_completed_intents = endpoint_error.as_ref()
            .and_then(|_| crate::queue_quarantine::completed_intents(&dir).ok().flatten());
        let fallback_unresolved = endpoint_error.is_some()
            && !fallback_completed_intents.as_ref().is_some_and(|completed| match quarantine.as_ref() {
                Some(runtime) => completed.len() == 1
                    && completed.iter().any(|(_, id)| id == runtime.alert_generation()),
                None => completed.is_empty(),
            });
        let fallback_quarantine_fault = (endpoint_error.is_some() && legacy_restore.is_none())
            .then(|| legacy_queue_fault(&dir)).flatten();
        let skip_legacy_restore = quarantine.as_ref().is_some_and(|boot| boot.skip_legacy_restore)
            || fallback_unresolved || fallback_quarantine_fault.is_some();
        let (active_wal, expired_wal, write_holds) = match (skip_legacy_restore, legacy_restore) {
            (true, _) => {
                let empty = || QueueWalRead { incomplete: true, ..Default::default() };
                (empty(), empty(), HashMap::new())
            }
            (false, Some(restore)) => (restore.active, restore.expired, restore.holds),
            (false, None) => (
                load_queue_state(&dir),
                load_queue_file(&dir, "queue-expired.json"),
                load_write_holds(&dir),
            ),
        };
        // ★(triage X4) 판독 불완전은 **하나의 사실**로 모아 데몬 수명 내내 남긴다. "마지막 쓰기가
        //   성공했는가"(`queue_wal_durable`)와 다른 축이다 — 뒤이은 성공적인 쓰기가 "부팅이 전
        //   내용을 복원하지 못했다" 는 사실을 지우면 안 된다.
        let queue_restore_incomplete = active_wal.incomplete || expired_wal.incomplete;
        // 보존(옆으로 치우기)은 **한 줄도 해석하지 못한** 파일에만 한다 — 파싱에 성공한 파일은
        // 해석 가능한 내용이 전부 메모리에 있고 다음 영속이 그것을 되쓴다.
        let mut queue_wal_unpreserved: std::collections::BTreeSet<&'static str> =
            std::collections::BTreeSet::new();
        if active_wal.unreadable && !preserve_unreadable_queue_wal(&dir, "queue-state.json") {
            queue_wal_unpreserved.insert("queue-state.json");
        }
        if expired_wal.unreadable && !preserve_unreadable_queue_wal(&dir, "queue-expired.json") {
            queue_wal_unpreserved.insert("queue-expired.json");
        }
        let mut restored_qentries = active_wal.rows;
        let mut restored_expired = expired_wal.rows;
        let wal_sequence = restored_qentries.iter().chain(&restored_expired)
            .filter_map(|row| row["seq"].as_u64()).max();
        let handover_wal_conflicts = crate::codex_channel::boot_wal_conflicts(
            &write_holds, &restored_qentries, &restored_expired,
        );
        // ★(0.14.31 · 성찰 Q3) **파일 간 dedup 은 파일이 아니라 '영속된 전이 시각' 으로 푼다.**
        //
        // 【무엇이 틀렸었나】 종전 규칙은 "활성이 이긴다" 였고, 그 근거는 "활성→만료 창의 중복도
        //   `rehome_restored_queue` 가 TTL 을 재계산해 만료 큐로 되돌린다" 였다. 그 재계산은 **지금
        //   시각 기준**이라 두 경우에 확정된 만료를 취소한다: ⓐ 시계 역행(NTP 스텝백)으로 지금이
        //   만료 시각보다 앞서면 TTL 나이가 다시 짧아지고 ⓑ `CYS_QUEUE_TTL_SECS` 를 올리면 그
        //   항목은 더 이상 만료가 아니다. 두 경우 모두 만료가 **취소**되고, `revived_at` 이 없으니
        //   `order_at()` 은 원 `enqueued_at`(가장 오래됨)이라 `queue_merge_insert_pos` 가 그것을
        //   **활성 큐 머리**에 꽂는다 — §8("만료 항목을 활성 큐 머리에 두지 않는다") 정면 위반이고,
        //   하필 재기동 직후(부트체인 최취약 창)에 6시간+ 묵은 지시가 최우선으로 배달된다.
        //
        // 【지금】 같은 id 가 두 파일에 있으면 `max(expired_at, revived_at)` 이 **큰** 사본이 이긴다.
        //   두 크래시 창이 방향까지 정확히 갈린다: 만료 이동 창에서는 만료 사본의 `expired_at` 이
        //   최신이고(만료 승), revive 창에서는 활성 사본의 `revived_at` 이 최신이다(활성 승).
        //   후속 revive 증거가 없는 확정 만료는 그대로 보존된다. 동률·양쪽 다 부재는 종전대로
        //   활성 승(무회귀 방향 — 그런 사본은 애초에 만료 전이를 겪은 적이 없다).
        //   원장 `v=1` 유지 — 새 키를 만들지 않고 **이미 영속돼 있던** 두 시각만 읽는다.
        // 만료 파일의 **디스크 현재 내용**이 목적지-먼저 쓰기의 기억이다(dedup **전** 집합이어야
        // 다음 persist 가 "직전에 만료 파일에 무엇을 남겼는지" 를 정확히 안다).
        let expired_persisted_seed: std::collections::HashSet<String> = restored_expired
            .iter()
            .filter_map(|it| it.get("id").and_then(|v| v.as_str()).map(str::to_string))
            .collect();
        {
            let live: std::collections::HashMap<&str, f64> = restored_qentries
                .iter()
                .filter_map(|it| {
                    it.get("id")
                        .and_then(|v| v.as_str())
                        .map(|id| (id, queue_row_transition_at(it)))
                })
                .collect();
            // 만료 사본이 이긴 id — 그만큼 활성 사본에서 뺀다(두 파일 어디에도 없는 상태는 만들지
            // 않는다: 한쪽이 반드시 이긴다).
            let mut expired_wins: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            restored_expired.retain(|it| {
                let Some(id) = it.get("id").and_then(|v| v.as_str()) else {
                    return true; // id 없는 행은 dedup 대상이 아니다(그대로 둔다)
                };
                if handover_wal_conflicts.contains(id) {
                    return true;
                }
                let Some(&live_at) = live.get(id) else {
                    return true; // 활성 사본이 없다 — 충돌이 아니다
                };
                if queue_row_transition_at(it) > live_at {
                    expired_wins.insert(id.to_string());
                    true
                } else {
                    false // 동률 포함 활성 승(종전 동작)
                }
            });
            if !expired_wins.is_empty() {
                restored_qentries.retain(|it| {
                    !it.get("id")
                        .and_then(|v| v.as_str())
                        .is_some_and(|id| expired_wins.contains(id))
                });
            }
        }
        let queue_seq_seed = wal_sequence.into_iter()
            .chain(crate::codex_channel::protected_sequences(&write_holds))
            .max()
            .map(|m| m.saturating_add(1))
            .unwrap_or(1);
        // T7 E1-3: 영속 분석 DB는 socket_path가 struct로 move되기 전에 연다.
        let analytics_conn = crate::analytics::open(&socket_path);
        // C0: 채널 계층 DB(channels.db)도 move 전에 연다. 무결 필수 — open 실패 시 None(모듈 비활성).
        let channels_conn = crate::channels::open(&socket_path);
        let started_at = now_epoch();
        let incarnation = seat_token_generation(started_at);
        // A4578 S1 D3: the tombstone read sets a malformed topology.json aside; the boot step names that file in its notice.
        let (tombstones, b2_aside) = crate::governance::load_tombstones_noting_aside(&socket_path);
        let handover_work = crate::codex_channel::recover_work(
            &write_holds, &restored_qentries, &restored_expired, &handover_wal_conflicts, queue_seq_seed,
        );
        let daemon = Arc::new(Daemon {
            receipt_registry: Arc::new(crate::rpc_receipt::ReceiptRegistry::default()),
            claude_slot_reservations: Mutex::new(crate::claude_slot::Reservations::default()),
            claude_slot_launches: Mutex::new(crate::claude_slot::Launches::default()),
            surfaces: Mutex::new(HashMap::new()),
            // ★(U229 계약 C-1) 등재부는 이 인스턴스와 함께 태어나고 함께 사라진다(초기화 지점은 여기 하나다).
            #[cfg(test)]
            test_created: Mutex::new(Vec::new()),
            #[cfg(test)]
            test_claim_probe: Mutex::new(None),
            #[cfg(test)]
            test_after_probe_hook: Mutex::new(None),
            // 영속 트랜스크립트(transcripts.db)의 최대 id 이후부터 발급 — 재시작 시
            // 무관 세션이 같은 surface_id로 recall에 합쳐지는 것을 차단
            next_id: AtomicU64::new(crate::recall::max_surface_id(&socket_path) + 1),
            bus: EventBus::new(Some(dir.join("event.seq"))),
            health_rules: Mutex::new(default_health_rules()),
            health_debounce: Mutex::new(HashMap::new()),
            health_hits: Mutex::new(HashMap::new()),
            recent_health: Mutex::new(VecDeque::new()),
            health_suppressed: Mutex::new(HashMap::new()),
            paused: AtomicBool::new(pause_restored.is_some()),
            pause_info: Mutex::new(pause_restored),
            pause_persist_lock: Mutex::new(()),
            todo_progress: Mutex::new(HashMap::new()),
            todo_verdict: Mutex::new(HashMap::new()),
            caller_cache: Mutex::new(HashMap::new()),
            caller_gen: AtomicU64::new(0),
            delegated_callers: Mutex::new(HashMap::new()),
            cycle_jobs: Mutex::new(crate::cycle_jobs::CycleJobs::default()),
            inject_locks: Mutex::new(HashMap::new()),
            create_idem: Mutex::new(HashMap::new()),
            create_owner: Mutex::new(HashMap::new()),
            reclaim_cancelled: Mutex::new(HashMap::new()),
            create_caller: Mutex::new(HashMap::new()),
            ledger: Mutex::new(HashMap::new()),
            roles: Mutex::new(HashMap::new()),
            // ★W2a 콜드부트 생존: topology.json에 영속된 묘비를 기동 시 로드(구 topology=빈 집합).
            tombstones: Mutex::new(tombstones),
            dept_tombstones: Mutex::new(crate::governance::load_dept_tombstones_from_disk(
                &socket_path,
            )),
            // ★W2/A-S1: rev 를 disk topology 에서 시드(재시작 넘어 단조성 유지)·직전 영속본=시드 묘비.
            tombstones_rev: std::sync::atomic::AtomicU64::new(
                crate::governance::load_tombstones_rev_from_disk(&socket_path),
            ),
            last_persisted_tombstones: Mutex::new({
                let mut v: Vec<String> =
                    crate::governance::load_tombstones_from_disk(&socket_path).into_iter().collect();
                v.sort();
                v
            }),
            topology_write: Mutex::new(()),
            stopping: AtomicBool::new(false),
            b2_held: Mutex::new(crate::governance::B2Held { corrupt_aside: b2_aside, ..Default::default() }),
            // 벡터-9 방어심화: 기동 시 master 미승계 → None (첫 claim_role("master")에서 기록).
            master_claimed_at: Mutex::new(None),
            feed_items: Mutex::new(restored),
            feed_waiters: Mutex::new(HashMap::new()),
            operator_token,
            feed_persist_lock: Mutex::new(()),
            restored_queue: Mutex::new(restored_qentries),
            write_holds: Mutex::new(write_holds),
            write_holds_persist_lock: Mutex::new(()),
            codex_handover_work: Mutex::new(handover_work),
            handover_wal_conflicts,
            pane_notice_requeue: Mutex::new(Vec::new()),
            held_bodies_restart: Mutex::new(load_held_bodies(&dir)),
            held_bodies_written: Mutex::new(None),
            held_undelivered_pending: Mutex::new(VecDeque::new()),
            restored_expired: Mutex::new(restored_expired),
            queue_seq: AtomicU64::new(queue_seq_seed),
            queue_quarantine: quarantine,
            endpoint_lock_error: endpoint_error,
            fallback_queue_held: AtomicBool::new(fallback_unresolved),
            fallback_quarantine_fault,
            fallback_completed_intents,
            queue_persist_lock: Mutex::new(()),
            queue_expired_persisted: Mutex::new(expired_persisted_seed),
            queue_tick_at: Mutex::new(None),
            role_vacancy: Mutex::new(HashMap::new()),
            queue_persist_dirty: AtomicBool::new(false),
            queue_blocked_sig: Mutex::new(None),
            queue_blocked_dirty: AtomicBool::new(false),
            queue_blocked_retry: Mutex::new(QueueBlockedRetry::default()),
            queue_blocked_prev_rotated: AtomicBool::new(false),
            queue_restore_incomplete: AtomicBool::new(queue_restore_incomplete),
            queue_wal_unpreserved: Mutex::new(queue_wal_unpreserved),
            config: Config::from_env(),
            recall_tx: Mutex::new(crate::recall::spawn_writer(socket_path.clone())),
            #[cfg(all(test))]
            test_recall_end: crate::recall::WriterEnd::of_last_spawn(),
            socket_path,
            writer_journal: Mutex::new(None),
            writer_inconclusive: Mutex::new(Vec::new()),
            started_at,
            incarnation,
            started_instant: Instant::now(),
            consumption: Mutex::new(Consumption::default()),
            analytics: Mutex::new(analytics_conn),
            channels: Mutex::new(channels_conn),
            parser_panics_total: AtomicU64::new(0),
            activity: crate::activity::ActivityStore::new(),
            accounts: Mutex::new(Default::default()),
            seat_ident_cache: Mutex::new(Default::default()),
            alert_stale_held: Mutex::new(Default::default()),
            learn_assets_cache: Mutex::new(None),
            learn_write: Mutex::new(()),
            restore_roots: Mutex::new(Vec::new()),
            approval_stats: Mutex::new(HashMap::new()),
            auto_route_seen: Mutex::new(HashMap::new()),
            // (P2 · R3-P2-4) 기본 false — set 주체는 boot_supervisor::spawn 하나뿐이다.
            supervisor_alive: AtomicBool::new(false),
            boot_run_active: Mutex::new(std::collections::HashMap::new()),
            boot_fenced: Mutex::new(Vec::new()),
            // ★(0.14.31 · WP-3 B) enabled 는 alert_route::spawn 이 실제로 태스크를 열 때만 true.
            alert_route: Mutex::new(Default::default()),
            // 「스스로 해결」(TRACKS §6.2) — 전부 비었거나 거짓·0 으로 시작한다(listener_ready·ready_since 는 T6 이 post_listen_boot 에서 세운다).
            repair_approvals: Mutex::new(Default::default()),
            repair_prompt_origin: Mutex::new(std::collections::HashMap::new()),
            listener_ready: AtomicBool::new(false),
            ready_since: AtomicU64::new(0),
            repair_last_tick: AtomicU64::new(0),
            seat_looks: AtomicU64::new(0),
            repair_tick_running: AtomicBool::new(false),
            repair_mutexes: Mutex::new(std::collections::HashMap::new()),
        });
        // 재시작에도 오늘 소비/비용/모델믹스/스파크라인 보존 — 최근 12h usage_records 리플레이.
        crate::analytics::seed_consumption(&daemon);
        daemon
    }

    /// 데몬 내부용 non-wait feed 항목 생성 (T4-16 승인 격상 등) — push 경로의 축약판.
    pub fn push_feed_notification(
        &self,
        kind: &str,
        title: &str,
        body: &str,
        surface_id: Option<u64>,
    ) {
        self.push_feed_notice_id(kind, title, body, surface_id);
    }

    /// [`Daemon::push_feed_notification`] that returns the notice's id `daemon-<epoch>-<n>`.
    pub fn push_feed_notice_id(&self, kind: &str, title: &str, body: &str, surface_id: Option<u64>) -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        // 예약 네임스페이스의 **유일한 생성처**다(접두 정의 = DAEMON_REQ_PREFIX).
        let request_id = format!(
            "{}{}-{}",
            DAEMON_REQ_PREFIX,
            now_epoch() as u64,
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        self.insert_guard_notification(request_id.clone(), kind, title, body, surface_id, false);
        request_id
    }

    pub(crate) fn floor_notice(&self, key:&str, kind:&str, title:&str, body:&str, recipient:Option<u64>) {
        let id=format!("{DAEMON_REQ_PREFIX}floor-{key}");
        self.insert_guard_notification(id,kind,title,body,recipient,true);
    }

    fn insert_guard_notification(&self, request_id:String, kind:&str, title:&str, body:&str, surface_id:Option<u64>, keyed:bool) {
        let item = FeedItem {
            request_id: request_id.clone(),
            kind: kind.into(),
            title: title.into(),
            body: body.into(),
            surface_id,
            status: "pending".into(),
            decision: None,
            created_at: now_epoch(),
            resolved_at: None,
            tier: None, // 데몬 자동 알림은 무태그(=D·미러 제외) — 채널 스팸 차단.
            publisher_pid: None, // 데몬 발행 — 외부 caller 없음(자기승인 판정 비적용).
            publisher_pgid: None,
            publisher_surface: None,
            // 데몬 자동 알림은 자동결재 대상이 아니다(notification 축약 경로) — 무파생·무라우팅.
            risk_class: None,
            auto_route: false,
            resolver_surface: None, // W4-A: 미해소 — 각인은 feed.reply 단일 경로에서만.
            resolver_pid: None,
        };
        {
            let mut items=self.feed_items.lock().unwrap();
            if keyed && items.iter().any(|entry|entry.request_id==request_id) {return;}
            items.push(item.clone());
        }
        self.persist_feed_item(&item);
        self.bus.publish(
            "feed.item.created",
            "feed",
            surface_id,
            json!({"request_id": request_id, "kind": kind, "title": title,
                   // 데몬 자동 알림은 항상 무태그(=D·미러 제외) — tier 필드 계약 균일성(§2.4-3).
                   "body": body, "wait": false, "tier": "d", "auto_route": false}),
        );
    }

    /// 특정 feed 항목이 아직 pending인가(M8) — channels 모듈이 feed_items 내부를 직접 순회하지 않게
    /// 캡슐화한 헬퍼. verify_interaction(승인 nonce 검증)·register 재조정(승인버튼 복원)이 공유한다.
    pub fn feed_item_pending(&self, request_id: &str) -> bool {
        self.feed_items
            .lock()
            .unwrap()
            .iter()
            .any(|i| i.request_id == request_id && i.status == "pending")
    }

    /// The governed launch outbox retains the notice until this deterministic
    /// feed item has been persisted. The watchdog is the sole publisher and
    /// restart replay uses the same request ID.
    pub(crate) fn persist_claude_slot_notice(
        &self,
        launch: &str,
        head: u64,
        text: &str,
    ) -> std::io::Result<()> {
        let request_id = format!("{DAEMON_REQ_PREFIX}claude-slot-{launch}");
        if self.feed_items.lock().unwrap().iter().any(|item| item.request_id == request_id) {
            return Ok(());
        }
        let item = FeedItem {
            request_id: request_id.clone(),
            kind: "claude_slot_held".into(),
            title: "Claude slot held".into(),
            body: text.into(),
            surface_id: Some(head),
            status: "pending".into(),
            decision: None,
            created_at: now_epoch(),
            resolved_at: None,
            tier: None,
            publisher_pid: None,
            publisher_pgid: None,
            publisher_surface: None,
            risk_class: None,
            auto_route: false,
            resolver_surface: None,
            resolver_pid: None,
        };
        self.try_persist_feed_item(&item)?;
        self.feed_items.lock().unwrap().push(item);
        self.bus.publish("feed.item.created", "feed", Some(head), json!({
            "request_id": request_id, "kind": "claude_slot_held", "title": "Claude slot held",
            "body": text, "wait": false, "tier": "d", "auto_route": false,
        }));
        Ok(())
    }

    /// ★0.15.4 item 3 — pending `owner-need` records by ROLE: role → `{request_id, since, line}` of the OLDEST pending record of
    /// that role (daemon-issued items never count). Surface numbers are not used - they do not survive a daemon restart.
    pub fn owner_need_flags(&self) -> HashMap<String, Value> {
        let items = self.feed_items.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: HashMap<String, (f64, Value)> = HashMap::new();
        for i in items.iter() {
            if i.kind != cys::owner_need::KIND || i.status != "pending" || is_daemon_issued(&i.request_id) {
                continue;
            }
            let Ok(b) = cys::owner_need::parse_body(&i.body) else { continue };
            let flag = json!({"request_id": i.request_id, "since": i.created_at, "line": b.line});
            match out.get(&b.role) {
                Some((t, _)) if *t <= i.created_at => {}
                _ => {
                    out.insert(b.role, (i.created_at, flag));
                }
            }
        }
        out.into_iter().map(|(role, (_, flag))| (role, flag)).collect()
    }

    /// 특정 surface에 데몬 발행(daemon-*) approval 감지 항목이 pending으로 남아 있는가 —
    /// governance 승인 감지의 재발행 억제(코얼레싱) 판정. 같은 프롬프트 에피소드가 살아 있는
    /// 동안 분당 신규 항목이 무한 누적되는 것을 막는다(2026-07-07 feed 189 폭주 재발방지 L3).
    pub fn has_pending_daemon_approval(&self, surface_id: u64) -> bool {
        self.feed_items.lock().unwrap().iter().any(|i| {
            i.status == "pending"
                && i.kind == "approval"
                && i.surface_id == Some(surface_id)
                && is_daemon_issued(&i.request_id)
        })
    }

    /// 특정 surface의 pending 데몬 approval 감지 항목 id 스냅샷 — 화면에서 승인 패턴이
    /// 사라졌을 때 stale 일괄 종결용. 락 해제 후 resolve_feed_item을 개별 호출한다
    /// (데몬 재시작으로 in-memory 추적을 잃은 고아 pending도 이 경로로 청소된다).
    pub fn pending_daemon_approvals(&self, surface_id: u64) -> Vec<String> {
        // ★(0.14.31 · 리뷰 R2) poison 관용 — 인계 가드 탐침이 **writer 스레드**에서 부른다(위 doc
        //   `pending_gate_items` 와 같은 근거 · 읽기 전용 순회).
        self.feed_items
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|i| {
                i.status == "pending"
                    && i.kind == "approval"
                    && i.surface_id == Some(surface_id)
                    && is_daemon_issued(&i.request_id)
            })
            .map(|i| i.request_id.clone())
            .collect()
    }

    /// feed 항목을 결정으로 해소한다(pending→resolved) — feed.reply와 채널 승인 미러 interaction이
    /// 공유하는 단일 경로. 성공 시 스냅샷을 영속·대기 pusher wake·feed.item.resolved 발행하고 스냅샷
    /// 반환, pending이 아니거나 없으면 None(멱등 — 중복 해소는 None). ★락 순서: feed_items →
    /// feed_waiters(feed.push와 동일). channels 락을 잡은 채 호출돼도 안전하다(feed_items→channels
    /// 역순 경로 없음 — mirror는 feed_items 해제 후 호출).
    /// 얇은 래퍼(하위호환 — reason·caller 미상 경로: stale-clear·채널 미러). 감사에는
    /// decision만 남고 reason/caller는 null이 된다. resolver 각인도 None 유지(W4-A —
    /// 데몬 내부·미러 해소는 pane 귀속 주체가 없다는 사실 그대로).
    pub fn resolve_feed_item(&self, request_id: &str, decision: &str) -> Option<FeedItem> {
        self.resolve_feed_item_audited(request_id, decision, None, None, None)
    }

    /// 단일 해소 경로(M7) + W3.5 감사(producer≠auditor). 모든 결재는 이 코어를 지나며 cysd가
    /// approval_audit.jsonl에 자동 append한다(CEO 자기기록 아님). reason·caller는 feed.reply
    /// 경로에서만 Some. W4-A: caller_surface(=resolve_caller_surface의 pane 귀속)를 받아
    /// resolver_surface/resolver_pid로 임계영역 안에서 각인한다 — 스냅샷 clone에 포함되므로
    /// 영속(feed.jsonl last-wins)·이벤트(feed.item.resolved)·감사(approval_audit) 3면에
    /// 해소 주체가 남는다(무명 해소 봉인).
    pub fn resolve_feed_item_audited(
        &self,
        request_id: &str,
        decision: &str,
        reason: Option<&str>,
        caller_pid: Option<u32>,
        caller_surface: Option<u64>,
    ) -> Option<FeedItem> {
        let snapshot = {
            let mut items = self.feed_items.lock().unwrap();
            let item = items.iter_mut().find(|i| i.request_id == request_id)?;
            if item.status != "pending" {
                return None;
            }
            item.status = "resolved".into();
            item.decision = Some(decision.to_string());
            item.resolved_at = Some(now_epoch());
            // W4-A 해소 주체 각인 — allow/deny 무관 모든 결재의 주체를 남긴다. 래퍼 경유
            // (stale-clear·채널 미러)는 둘 다 None 그대로(위장 방지: 자기신고 없음 — 커널
            // peer pid와 그 조상 추적만이 입력이다).
            item.resolver_pid = caller_pid;
            item.resolver_surface = caller_surface;
            item.clone()
        };
        self.persist_feed_item(&snapshot);
        self.after_feed_resolved(&snapshot, request_id, decision, reason, caller_pid);
        Some(snapshot)
    }

    /// ★0.15.4 item 3 (cut R2): resolve an `owner-need` record ONLY AFTER the append of its resolved snapshot succeeded. The append runs
    /// under the item lock and BEFORE memory changes: on an I/O error nothing changed (the record is still pending, no event went out) and
    /// the caller refuses the RPC, so what was acknowledged is what a restart reloads. `Ok(None)` = unknown or not pending.
    pub fn resolve_owner_need(
        &self,
        request_id: &str,
        decision: &str,
        caller_pid: Option<u32>,
        caller_surface: Option<u64>,
    ) -> std::io::Result<Option<FeedItem>> {
        let snapshot = {
            let mut items = self.feed_items.lock().unwrap();
            let Some(item) = items.iter_mut().find(|i| i.request_id == request_id) else {
                return Ok(None);
            };
            if item.status != "pending" {
                return Ok(None);
            }
            let mut snap = item.clone();
            snap.status = "resolved".into();
            snap.decision = Some(decision.to_string());
            snap.resolved_at = Some(now_epoch());
            snap.resolver_pid = caller_pid;
            snap.resolver_surface = caller_surface;
            self.try_persist_feed_item(&snap)?;
            *item = snap.clone();
            snap
        };
        self.after_feed_resolved(&snapshot, request_id, decision, None, caller_pid);
        Ok(Some(snapshot))
    }

    /// What follows a stored resolution, for every way a feed item can end: the audit line (auto-route flag ON only), the waiter's wake,
    /// the `feed.item.resolved` event and, for an owner-need record, its dedicated `owner_need.closed` event.
    fn after_feed_resolved(&self, snapshot: &FeedItem, request_id: &str, decision: &str, reason: Option<&str>, caller_pid: Option<u32>) {
        // W3.5 감사 append는 자동결재 기능의 일부 — flag ON일 때만 기록한다(C-4: OFF=현행
        // 100% 동일, audit 파일도 미생성). OFF면 해소만 하고 감사는 건너뛴다.
        if self.config.approve_auto_route {
            self.append_approval_audit(snapshot, decision, reason, caller_pid);
        }
        if let Some(tx) = self.feed_waiters.lock().unwrap().remove(request_id) {
            let _ = tx.send(decision.to_string());
        }
        self.bus.publish(
            "feed.item.resolved",
            "feed",
            None,
            json!({"request_id": request_id, "decision": decision,
                   // 미러/브리지 tier 필터용(§2.4-3). None(무태그)=D 표기(fail-closed).
                   "tier": snapshot.tier.as_deref().unwrap_or("d"),
                   // W4-A additive: 해소 주체 surface(null=비-pane 해소). 기존 키 불변.
                   "resolver_surface": snapshot.resolver_surface}),
        );
        // ★0.15.4 item 3: the dedicated closed event of an owner-need record, from the ONE post-resolution step (so every way a record
        //   can end - the opener, any later sweep - publishes it).
        if snapshot.kind == cys::owner_need::KIND {
            self.bus.publish(
                "owner_need.closed",
                "feed",
                None,
                json!({"request_id": request_id, "decision": decision,
                       "role": cys::owner_need::parse_body(&snapshot.body).ok().map(|b| b.role)}),
            );
        }
    }

    /// ★(0.14.52 · S-a) The writer request journal, opened on first use. While it cannot be opened
    /// every agent write is refused before its first byte (design 4.4 step 2) and the next write
    /// tries again, so a transient state-directory error heals without a restart.
    /// ★(0.14.52 · S-a C7a) Mirror `write_holds` to `queue-write-holds.json` (atomic replace). A failure is an event; the
    /// in-memory hold still blocks this run (only a restart would lose it).
    pub fn persist_write_holds(&self) {
        let _serial = self.write_holds_persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        let holds: Vec<PersistedWriteHold> = {
            let g = self.write_holds.lock().unwrap_or_else(|e| e.into_inner());
            let mut seen = std::collections::BTreeSet::new();
            g.values().filter(|h| h.visible_in_hold_file() && seen.insert(h.request_id.clone())).cloned().collect()
        };
        let body = serde_json::to_string(&holds).unwrap_or_else(|_| "[]".into());
        if self.queue_quarantine_refusal().is_some() {
            return;
        }
        if let Err(e) = crate::governance::write_json_atomic(&state_dir(&self.socket_path), WRITE_HOLDS_FILE, &body) {
            self.bus.publish(
                "queue.write_holds_persist_failed",
                "queue",
                None,
                serde_json::json!({"error": e.to_string(), "holds": holds.len()}),
            );
        }
    }

    pub(crate) fn try_persist_write_holds_durable(&self) -> std::io::Result<()> {
        let _serial = self.write_holds_persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        let holds: Vec<PersistedWriteHold> = {
            let g = self.write_holds.lock().unwrap_or_else(|e| e.into_inner());
            let mut seen = std::collections::BTreeSet::new();
            g.values().filter(|h| h.visible_in_hold_file() && seen.insert(h.request_id.clone())).cloned().collect()
        };
        let dir = state_dir(&self.socket_path);
        let body = serde_json::to_vec(&holds)?;
        if let Some(why) = self.queue_quarantine_refusal() {
            return Err(io::Error::other(why));
        }
        #[cfg(all(test, windows))]
        if crate::codex_channel::mac_sync::enabled(self) {
            let path = dir.join(WRITE_HOLDS_FILE);
            let result = cys::pack::write_atomic_durable(&path, &body)
                .and_then(|()| crate::codex_channel::mac_sync::verify(&path, &body));
            drop(_serial);
            if let Err(error) = &result {
                self.bus.publish("queue.write_holds_persist_failed", "queue", None,
                    serde_json::json!({"error": error.to_string(), "holds": holds.len()}));
            }
            return result;
        }
        let result = cys::pack::write_atomic_durable(&dir.join(WRITE_HOLDS_FILE), &body)
            .and_then(|()| std::fs::File::open(&dir)?.sync_all());
        drop(_serial);
        if let Err(error) = &result {
            self.bus.publish("queue.write_holds_persist_failed", "queue", None,
                serde_json::json!({"error": error.to_string(), "holds": holds.len()}));
        }
        result
    }

    /// Publish a snapshot without this channel request before removing its
    /// in-memory protection. A failed sync leaves the entire map unchanged.
    pub(crate) fn try_clear_handover_intent_durable(&self, request_id: &str) -> std::io::Result<()> {
        let _serial = self.write_holds_persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        let belongs_to_request = |h: &PersistedWriteHold| h.kind == "handover" && h.request_id == request_id;
        let holds: Vec<_> = {
            let map = self.write_holds.lock().unwrap_or_else(|e| e.into_inner());
            let mut seen = std::collections::BTreeSet::new();
            map.values().filter(|h| h.visible_in_hold_file() && !belongs_to_request(h)
                && seen.insert(h.request_id.clone())).cloned().collect()
        };
        let dir = state_dir(&self.socket_path);
        let body = serde_json::to_vec(&holds)?;
        if let Some(why) = self.queue_quarantine_refusal() {
            return Err(io::Error::other(why));
        }
        cys::pack::write_atomic_durable(&dir.join(WRITE_HOLDS_FILE), &body)?;
        #[cfg(all(test, windows))]
        if crate::codex_channel::mac_sync::enabled(self) {
            crate::codex_channel::mac_sync::verify(&dir.join(WRITE_HOLDS_FILE), &body)?;
            self.write_holds.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, h| !belongs_to_request(h));
            return Ok(());
        }
        std::fs::File::open(dir)?.sync_all()?;
        self.write_holds.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, h| !belongs_to_request(h));
        Ok(())
    }

    pub fn agent_journal(&self) -> Arc<dyn crate::agent_write::Journal> {
        let mut slot = self.writer_journal.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            match crate::agent_write::FileJournal::open(state_dir(&self.socket_path).join(WRITER_JOURNAL_FILE)) {
                Ok((j, inconclusive)) => {
                    self.writer_inconclusive.lock().unwrap_or_else(|e| e.into_inner()).extend(inconclusive);
                    *slot = Some(Arc::new(j));
                }
                Err(e) => return Arc::new(crate::agent_write::UnavailableJournal(e.to_string())),
            }
        }
        slot.clone().expect("journal opened above")
    }

    /// Feed 항목 스냅샷 한 줄을 JSONL에 append (영속화 — 데몬 재시작 복원용).
    pub fn persist_feed_item(&self, item: &FeedItem) {
        let _ = self.try_persist_feed_item(item); // every other kind keeps its fire-and-forget append (unchanged)
    }

    /// The same append, but the caller learns whether the line is on disk (cut R2: an owner-need open or close is acknowledged only after
    /// this returned Ok). Serialization, open, write and fsync errors are all returned.
    pub fn try_persist_feed_item(&self, item: &FeedItem) -> std::io::Result<()> {
        let line = encode_feed_record(item)?;
        let _guard = self.feed_persist_lock.lock().unwrap();
        append_feed_records(&state_dir(&self.socket_path).join("feed.jsonl"), [Ok(line)])
    }

    /// W3.5 승인 감사 append(producer≠auditor): 해소된 항목 스냅샷 + decision·reason·caller를
    /// approval_audit.jsonl에 한 줄 기록한다. CEO가 자기 결재를 기록하는 게 아니라 cysd가 단일
    /// 해소 경로에서 자동 기록한다. ⚠v1 로테이션 부재 명시 수용(승인=사람 페이스 저볼륨) —
    /// size/age 캡은 후속 티켓(§5 리스크 대장). feed_persist_lock 재사용으로 append 직렬화.
    fn append_approval_audit(
        &self,
        item: &FeedItem,
        decision: &str,
        reason: Option<&str>,
        caller_pid: Option<u32>,
    ) {
        let record = json!({
            "ts": now_epoch(),
            "req_id": item.request_id,
            "kind": item.kind,
            "risk": item.risk_class,
            "publisher": item.publisher_surface,
            "caller": caller_pid,
            "decision": decision,
            "reason": reason,
            // W4-A additive: 해소 주체 pane 귀속(스냅샷은 각인 후라 여기 값이 사실).
            // null=비-pane 해소(stale-clear·채널·operator token). 기존 키 불변.
            "resolver_surface": item.resolver_surface,
        });
        let Ok(line) = serde_json::to_string(&record) else {
            return;
        };
        let dir = state_dir(&self.socket_path);
        let _guard = self.feed_persist_lock.lock().unwrap();
        // v1 의도적 무제한 append(승인은 사람 페이스 저볼륨) — size/age 캡은 별건 티켓(#7).
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("approval_audit.jsonl"))
        {
            let _ = std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes());
            let _ = f.sync_all();
        }
    }

    /// ★G1(W2-A): QueueEntry 발급 단일 지점 — seq는 boot 내 단조(fetch_add), id는
    /// boot 식별자(started_at)+seq 조합이라 재기동 간에도 충돌하지 않는다.
    pub(crate) fn queue_quarantine_refusal(&self) -> Option<String> {
        if let Some(why) = self.queue_quarantine.as_ref().and_then(|runtime| runtime.refusal()) {
            return Some(why);
        }
        if let Some(held) = &self.endpoint_lock_error {
            if let Some(file) = &self.fallback_quarantine_fault {
                return Some(format!(
                    "Queue quarantine incomplete: {file} needs quarantine ({held}). Nothing was queued."
                ));
            }
            let observed = crate::queue_quarantine::completed_intents(&state_dir(&self.socket_path));
            if !matches!(observed, Ok(Some(ref ids)) if Some(ids) == self.fallback_completed_intents.as_ref()) {
                self.fallback_queue_held.store(true, Ordering::Release);
            }
            // This process may have seen the pre-quarantine queue. Only a
            // fresh startup can restore after observing the resolved custody.
            if self.fallback_queue_held.load(Ordering::Acquire) {
                return Some(format!("Queue quarantine held: {held}. Restart re-checks custody. Nothing was queued."));
            }
        }
        None
    }

    pub(crate) fn try_next_queue_entry(&self, text: String, from: Option<String>, origin: &str) -> Option<QueueEntry> {
        if self.queue_quarantine_refusal().is_some() {
            return None;
        }
        let seq = self.queue_seq.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |seq| seq.checked_add(1)).ok()?;
        Some(QueueEntry {
            id: match &self.queue_quarantine {
                Some(runtime) => runtime.queue_id(seq),
                None => format!("q{:x}.{}", self.started_at as u64, seq),
            },
            seq,
            text,
            enqueued_at: now_epoch(),
            from,
            origin: origin.to_string(),
            // ★(0.14.31 · WP-5 M) 신규 항목은 데몬 기본 TTL·pause 0·미만료·미통지로 출발.
            ttl_secs: None,
            paused_total_secs: 0.0,
            expired_at: None,
            revived_at: None,
            expired_notified: false,
            claude_slot: None,
            receipt: Value::Null,
            expired_event_sent: false,
            authoritative: false,
        })
    }

    #[cfg(all(test))]
    pub fn next_queue_entry(&self, text: String, from: Option<String>, origin: &str) -> QueueEntry {
        self.try_next_queue_entry(text, from, origin).expect("fixture queue sequence")
    }

    /// Stamp fresh work at admission. WAL replay and queue moves preserve their original stamp.
    pub(crate) fn try_next_surface_queue_entry(
        &self,
        surface: &Surface,
        text: String,
        from: Option<String>,
        origin: &str,
        ttl_secs: Option<u64>,
    ) -> Option<QueueEntry> {
        let mut entry = self.try_next_queue_entry(text, from, origin)?;
        entry.ttl_secs = ttl_secs;
        if let Some(slot) = surface.claude_slot.get() {
            entry.claude_slot = Some(slot.stamp(
                entry.enqueued_at as u64,
                entry.ttl_secs,
                queue_ttl_default_secs(),
            ));
        }
        Some(entry)
    }

    /// 큐 WAL 스냅샷을 원자적으로 영속(P7·§9.1-1). enqueue/pop/clear 뒤 호출한다.
    /// 라이브 surface 큐 + 아직 미소비 restored_queue를 합쳐 id(레거시=mid)로 dedup해 쓴다 —
    /// 미배달 `--queued` 메시지가 데몬 재기동을 생존한다(HARNESS 4-a VOLATILE 수리).
    /// ★G1(W2-A) 스키마 확장: {mid(현행 산식 유지), id, seq, surface_id, role, text,
    /// enqueued_at, from, origin}. mid 병기는 구 데몬 롤백 시에도 파일이 읽히게 하는
    /// 하위호환(구 코드는 mid/surface_id/text/role만 읽고 미지 키 무시).
    /// ★락 순서 주의: 호출자는 어떤 pending_queue 락도 쥐지 않은 상태여야 한다(재진입 데드락 방지).
    ///
    /// ★(0.14.31 · 리뷰 R1(R6회차) · codex major) 스냅샷(좌석 큐 + 복원 두 컬렉션)은 **한 임계영역**
    /// 에서 뜬다 — 가드를 나눠 잡으면 그 사이의 `queue revive`·`rehome_restored_queue` 가 항목을 두
    /// 스냅샷 어디에도 남기지 않는다(그 파일 치환 + 크래시 = 영속된 메시지 유실).
    pub fn persist_queue_state(&self) {
        if self.queue_quarantine_refusal().is_some() {
            return;
        }
        // ★G1(W2-A): 전용 직렬화 락(feed_persist_lock 관례 동형) — watchdog 스레드·tokio
        // 핸들러 동시 호출 시 고정 tmp명(.queue-state.json.tmp) 공유로 인한 파손 차단.
        // 이 락은 여기서만 잡히므로 pending_queue·surfaces 락과의 역순 획득자가 없다(데드락 무관).
        let _guard = self.queue_persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopping.load(Ordering::SeqCst) {
            return;
        }
        let dir = state_dir(&self.socket_path);
        let mut entries: Vec<serde_json::Value> = Vec::new();
        // ★(0.14.31 · WP-5 M) 만료 항목은 **다른 파일**(queue-expired.json)로 — 구 데몬(롤백)이
        //   활성 WAL 만 읽고 만료분을 활성 큐로 되살려 배달하는 경로를 파일 경계로 차단한다.
        let mut expired_entries: Vec<serde_json::Value> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let row = |s: &Surface, role: &Option<String>, e: &QueueEntry| queue_entry_row(s.id, role, e);
        // ★(0.14.31 · 리뷰 R1(R6회차) · codex major) **스냅샷 전 구간이 한 임계영역이다.**
        //   ① 두 복원 컬렉션을 따로 잡으면 그 사이의 `queue revive`(만료→활성)가 항목을 두 스냅샷
        //      어디에도 남기지 않는다.
        //   ② 복원 가드를 surfaces **뒤**에 잡으면 `rehome_restored_queue`(복원→좌석 pending_queue)가
        //      그 사이에 끼어들어 같은 유실을 만든다(codex R6 반례: surfaces 순회에는 아직 없고,
        //      복원 순회에는 이미 없다). 그래서 **복원 → surfaces → pending → expired** 순서로 전부
        //      쥔 채 스냅샷을 끝낸다 — 전역 락 순서 계약(restored_queue → surfaces → pending_queue)과
        //      같은 방향이라 AB-BA 가 없다(rehome·queue.list 도 이 순서다). 파일 I/O 는 가드를 놓은
        //      뒤에 한다(락 밖 I/O 관례).
        {
            let restored = self.restored_queue.lock().unwrap();
            let restored_expired = self.restored_expired.lock().unwrap();
            let surfaces = self.surfaces.lock().unwrap();
            for s in surfaces.values() {
                // ★Phase 5 ①c: 재배달 재타겟 키로 role을 함께 기록한다. surface_id는 재기동 시
                // 소멸하므로(재사용 없음), WAL 생존 메시지를 재기동 후 같은 role의 새 surface로
                // 배달하려면 role 앵커가 필요하다.
                let role = s.role.lock().unwrap().clone();
                // 락 순서 pending → expired.
                let q = s.pending_queue.lock().unwrap();
                let x = s.expired_queue.lock().unwrap();
                for e in q.iter() {
                    if seen.insert(e.id.clone()) {
                        entries.push(row(s, &role, e));
                    }
                }
                for e in x.iter() {
                    if seen.insert(e.id.clone()) {
                        expired_entries.push(row(s, &role, e));
                    }
                }
            }
            drop(surfaces);
            Self::snapshot_restored(&restored, &restored_expired, &mut entries, &mut expired_entries, &mut seen,
                &self.handover_wal_conflicts);
            crate::codex_channel::append_outstanding_wal(self, &mut entries, &mut seen);
        }
        // (아래 주석은 위 `snapshot_restored` 호출의 근거다 — 함수 정의는 이 파일 하단.)
        // ★(0.14.31 · 리뷰 R1(R6회차) · codex major) 두 복원 컬렉션은 **한 스냅샷**이어야 한다.
        //   종전에는 `restored_queue` 락을 잡아 순회하고 **놓은 뒤** `restored_expired` 를 잡았다.
        //   그 사이에 `queue revive`(governance::revive_queue_entry — 같은 두 락을 같은 순서로 잡고
        //   항목을 만료→활성으로 옮긴다)가 끼어들면 항목 E 가 **두 스냅샷 어디에도 없다**: 활성은
        //   이동 전(비어 있음)에 떴고 만료는 이동 후(빠져 있음)에 떴기 때문이다. 그 스냅샷이 두 파일을
        //   치환하면 E 는 디스크에서 사라지고, 다음 크래시는 그것을 영구 유실로 만든다.
        //   두 락을 **같은 순서(restored_queue → restored_expired)로 동시 보유**하면 revive 는 스냅샷
        //   앞이나 뒤로 밀린다(어느 쪽이든 E 는 정확히 한 컬렉션에 있다). 락 순서 계약(전역:
        //   restored_queue → surfaces → pending_queue)은 지킨다 — 위 surfaces 블록은 이미 닫혔다.
        // ── ★(0.14.31 · 리뷰 R5 · codex major) **목적지 먼저 · 원본 나중** ─────────────────
        //
        // 【무엇이 틀렸었나】 두 파일을 각각 원자 치환하는 것은 **한 파일의** 원자성일 뿐 두 파일
        //   **사이**의 원자성이 아니다. 종전 순서(활성 → 만료)에서 활성→만료 이동은
        //   ① 활성 파일이 항목을 잃고 ② 만료 파일이 그것을 얻는다 — ①과 ② 사이에 데몬이 죽으면
        //   그 항목은 **어느 파일에도 없다**(만료 통지도 본문도 남기지 않으므로 revive·replay 로
        //   되살릴 수 없다 · codex R5 major).
        //
        // 【수리】 순서를 뒤집어 **목적지(만료 파일)를 먼저** 쓴다. 그러면 활성→만료 창의 크래시는
        //   항목을 **두 파일 모두**에 남긴다(중복은 복구 가능 · 유실이 아니다 — 부트체인 규율 §3-3).
        //   뒤집으면 반대 방향(만료→활성 `queue revive`)이 같은 이유로 깨지므로, 만료 파일을 쓸 때
        //   **이번에 활성으로 돌아간 항목**([`Daemon::queue_expired_persisted`] ∩ 지금 활성)을 한 벌
        //   더 실어 둔다(carry). 활성 파일이 그것을 얻은 뒤에야(③) 만료 파일에서 지운다.
        //   carry 가 비면 ③ 은 ① 과 같은 내용이므로 **쓰지 않는다**(정상 경로의 I/O 는 종전과 같은 2회).
        //
        // 【읽는 쪽의 계약】 두 파일에 같은 id 가 있으면 **활성이 이긴다**(`Daemon::new` 의 파일 간
        //   dedup). 활성→만료 창의 중복은 그때 활성으로 살아나지만 `rehome_restored_queue` 가 복원
        //   시점 TTL 재계산으로 만료 큐에 되돌린다(§8 준수). 만료→활성 창의 중복은 활성이 정답이다.
        //
        // 【쓰기 실패(리뷰 R1(R6회차) · codex major)】 종전에는 세 write 의 `Result` 를 전부 버려서
        //   ①이 실패해도 ②가 활성 파일을 치환했고(만료 이동분이 어느 파일에도 없다), ②가 실패해도
        //   ③이 만료 파일에서 carry 를 지웠다(revive 분이 어느 파일에도 없다). 지금은 **각 단계가 앞
        //   단계의 성공을 조건**으로 한다 — 실패하면 원본·carry 를 그대로 두고 중단한다(다음 persist 가
        //   같은 스냅샷을 다시 쓴다). 캐시(`queue_expired_persisted`)도 **성공한 치환에서만** 갱신한다.
        //   여전히 이 단위에서 바꾸지 않는 것: 실패의 호출부 전파·전원 단절 내구성·enqueue 응답 시점
        //   (내구성 계약 재설계 · 노트 §14-2 잔여 · 백로그 ⑪). 실패는 침묵하지 않는다 — 경고 이벤트.
        let carry: Vec<serde_json::Value> = {
            let persisted = self.queue_expired_persisted.lock().unwrap_or_else(|e| e.into_inner());
            if persisted.is_empty() {
                Vec::new()
            } else {
                entries
                    .iter()
                    .filter(|it| {
                        it.get("id")
                            .and_then(|v| v.as_str())
                            .is_some_and(|id| persisted.contains(id))
                    })
                    .cloned()
                    .collect()
            }
        };
        let write_file = |name: &'static str, rows: &Vec<serde_json::Value>| -> Result<(), String> {
            if let Some(why) = self.queue_quarantine_refusal() {
                return Err(why);
            }
            // ★(수렴 R2 · triage X4 잔여) 보존하지 못한 판독 불능 WAL 위에는 **쓰지 않는다**.
            //   보존을 먼저 다시 시도하고(핸들이 닫혔으면 여기서 성공한다), 그래도 못 치우면
            //   이 치환을 거절한다 — 그 파일이 그 사실들의 마지막 사본이다.
            {
                let mut set = self
                    .queue_wal_unpreserved
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if let Some(why) = wal_write_verdict(&mut set, &dir, name) {
                    return Err(why);
                }
            }
            let content = serde_json::to_string(rows).map_err(|e| format!("{name} 직렬화 실패: {e}"))?;
            // Serialization may take time. Recheck custody before replacing the WAL.
            if let Some(why) = self.queue_quarantine_refusal() {
                return Err(why);
            }
            crate::governance::write_json_atomic(&dir, name, &content)
                .map_err(|e| format!("{name} 원자 치환 실패: {e}"))
        };
        let warn = |stage: &'static str, why: String| {
            // ★(0.14.31 · 리뷰 R1) 재시도 표식 — 다음 틱이 큐 변경 없이도 다시 쓴다(위 필드 doc).
            self.queue_persist_dirty.store(true, Ordering::Release);
            // 침묵 금지 — 어느 단계에서 멈췄는지가 곧 "디스크에 무엇이 남아 있는가" 다.
            if !should_quiet_expected_persist_fail() {
                eprintln!("[queue] 영속 중단({stage}) — {why} · 원본 보존(다음 틱 재시도)");
            }
            self.bus.publish(
                "queue.persist_failed",
                "queue",
                None,
                json!({"stage": stage, "error": why,
                       "hint": "큐 WAL 치환 실패 — 항목은 직전 파일에 그대로 있다(유실 아님). \
                                디스크 여유·권한을 점검하라"}),
            );
        };
        // 캐시(`queue_expired_persisted`)는 **만료 파일에 마지막으로 성공적으로 쓴 id 집합**이다.
        // ★(리뷰 R1(R6회차) · codex major) "전 단계 성공에만 갱신" 은 틀렸다 — ③이 실패한 뒤 캐시가
        //   직전(더 작은) 집합으로 남으면, 그때 만료 파일에 실제로 있는 항목이 다음 회차의 carry 계산
        //   에서 빠져 "①만 성공 + ② 실패 + 크래시" 로 유실된다(codex 의 유실표). 각 성공한 치환 뒤에
        //   **그 파일의 내용**으로 갱신한다.
        let ids = |rows: &Vec<serde_json::Value>| -> std::collections::HashSet<String> {
            rows.iter()
                .filter_map(|it| it.get("id").and_then(|v| v.as_str()).map(str::to_string))
                .collect()
        };
        let remember = |rows: &Vec<serde_json::Value>| {
            *self
                .queue_expired_persisted
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = ids(rows);
        };
        // ① 목적지 먼저(+ revive carry).
        let mut first = expired_entries.clone();
        first.extend(carry.iter().cloned());
        if let Err(e) = write_file("queue-expired.json", &first) {
            // 활성 파일을 **건드리지 않는다** — 만료 이동분이 목적지에 없는 채 원본에서 지워지면
            // 그것이 곧 유실이다(순서를 뒤집은 이유 그 자체).
            warn("expired-first", e);
            return;
        }
        remember(&first); // 만료 파일이 지금 가진 것 = expired ∪ carry
        // ② 활성 파일.
        if let Err(e) = write_file("queue-state.json", &entries) {
            // carry 정리(③)를 하지 않는다 — 활성 파일이 아직 revive 분을 얻지 못했다.
            warn("active", e);
            return;
        }
        // ③ carry 정리(활성 파일이 이미 그것을 가졌다).
        if !carry.is_empty() {
            if let Err(e) = write_file("queue-expired.json", &expired_entries) {
                // 만료 파일에 중복이 남는다(활성에도 있는 항목) — 유실이 아니라 중복이고, 읽는 쪽
                // dedup 이 처리한다: carry 는 정의상 **되살린** 항목이라 활성 사본의 `revived_at` 이
                // 만료 사본의 `expired_at` 보다 최신이고, 전이 시각 규칙(★성찰 Q3)이 활성을 고른다.
                // 캐시를 갱신하지 않으므로 다음 persist 가 같은 carry 를
                // 다시 계산해 재시도하고, carry 가 비면 ①이 곧 정상 내용이라 자기치유된다.
                warn("carry-cleanup", e);
                return; // 캐시는 ①의 내용(expired ∪ carry) 그대로 — 다음 회차가 같은 carry 를 다시 쓴다
            }
        }
        remember(&expired_entries); // ③ 성공 = carry 가 빠진 내용이 파일에 남았다
        // 세 단계가 전부 성공했다 — 디스크가 메모리와 같다.
        self.queue_persist_dirty.store(false, Ordering::Release);
    }

    /// 큐 WAL 이 **디스크에 반영됐는가**(마지막 `persist_queue_state` 가 끝까지 성공했는가).
    /// enqueue 응답의 `durable` 과 watchdog 재시도 판정이 같은 사실을 읽는다.
    pub fn queue_wal_durable(&self) -> bool {
        self.queue_quarantine_refusal().is_none() && !self.queue_persist_dirty.load(Ordering::Acquire)
    }

    /// Confirm the on-disk WAL under the existing writer lock. The channel's
    /// reservation keeps these IDs stable while other seats may update theirs.
    pub(crate) fn try_persist_queue_state(&self, ids: &[String], present: bool) -> std::io::Result<()> {
        self.persist_queue_state();
        let _serial = self.queue_persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        if !self.queue_wal_durable() {
            return Err(std::io::Error::other("queue WAL write failed"));
        }
        let dir = state_dir(&self.socket_path);
        let mut union = std::collections::HashSet::new();
        let mut active = std::collections::HashSet::new();
        for name in ["queue-state.json", "queue-expired.json"] {
            let file = std::fs::File::open(dir.join(name))?;
            let rows: Vec<serde_json::Value> = serde_json::from_reader(&file)?;
            for row in rows {
                if let Some(id) = row.get("id").or_else(|| row.get("mid")).and_then(|v| v.as_str()) {
                    if name == "queue-state.json" {
                        active.insert(id.to_owned());
                    }
                    union.insert(id.to_owned());
                }
            }
            #[cfg(all(test, windows))]
            if crate::codex_channel::mac_sync::enabled(self) {
                // The real WAL was read and parsed under queue_persist_lock.
                continue;
            }
            file.sync_all()?;
        }
        if !ids.iter().all(|id| if present { active.contains(id) } else { !union.contains(id) }) {
            return Err(std::io::Error::other("queue WAL lacks the requested handover state"));
        }
        #[cfg(all(test, windows))]
        if crate::codex_channel::mac_sync::enabled(self) {
            return Ok(());
        }
        std::fs::File::open(dir)?.sync_all()
    }

    /// 복원 두 컬렉션의 스냅샷을 한 임계영역 안에서 뜬다(가드는 호출부가 쥐고 있다 — 이 함수는
    /// 순수 복사만 한다). ★비타입 감사 지점 ②(§restored_queue): 잔존 복원분은 Value **통짜 복제**라
    /// 신 필드가 자동 보존된다 — 필드별 재조립으로 바꾸면 결손 위험이 생기니 통짜 복제를 유지하라.
    /// dedup 키 = id 우선(load 가 전 항목에 합성)·방어적 mid 폴백.
    fn snapshot_restored(
        restored: &[serde_json::Value],
        restored_expired: &[serde_json::Value],
        entries: &mut Vec<serde_json::Value>,
        expired_entries: &mut Vec<serde_json::Value>,
        seen: &mut std::collections::HashSet<String>,
        handover_conflicts: &std::collections::BTreeSet<String>,
    ) {
        let key = |it: &serde_json::Value| -> Option<String> {
            it.get("id")
                .and_then(|v| v.as_str())
                .or_else(|| it.get("mid").and_then(|v| v.as_str()))
                .map(str::to_string)
        };
        for it in restored {
            if let Some(k) = key(it) {
                if seen.insert(k.clone()) || handover_conflicts.contains(&k) {
                    entries.push(it.clone());
                }
            }
        }
        for it in restored_expired {
            if let Some(k) = key(it) {
                if seen.insert(k.clone()) || handover_conflicts.contains(&k) {
                    expired_entries.push(it.clone());
                }
            }
        }
    }

    /// ★Phase 5 ①c: 큐 재배달 갭 수리. WAL로 살아난 restored_queue 항목을 **같은 role의 살아있는
    /// surface**의 pending_queue로 옮겨, deliver_queued가 그 surface가 idle일 때 배달하게 한다.
    /// restored_queue는 queue.list에 보이기만 하고 배달 경로(surface.pending_queue)에 없었다(Phase 3 갭).
    /// surface_id는 재기동 시 소멸하므로 role을 앵커로 재타겟한다. role 미기록/무매칭 항목은 보존(정직).
    ///
    /// ★G1(W2-C) 정렬 병합: 종전 무조건 push_back은 재기동 직후 몇 초 사이 enqueue된 신규
    /// 메시지가 재기동 전 구 메시지보다 먼저 배달되는 순서 역전(결함 3의 실경로)을 만들었다 —
    /// 복원 항목을 (enqueued_at, seq) 기준 stable merge로 삽입하고(queue_merge_insert_pos),
    /// 재정렬 발생 여부를 queue.rehomed {count, queue_entry_ids, role, reordered}로 명시 발행한다
    /// (재정렬 지점 무음 금지). 발행은 전 락 해제 후 — publish는 seq 영속 write를 겸한다.
    /// 반환: 재홈된 항목 수(>0이면 호출자가 persist_queue_state로 스냅샷 최신화).
    pub fn rehome_restored_queue(&self) -> usize {
        // (target_sid, role, 병합 삽입 순서의 항목들, reordered) — 락 밖 발행용 수집.
        let mut rehomed_events: Vec<(u64, String, Vec<QueueEntry>, bool)> = Vec::new();
        let mut rehomed = 0usize;
        // ★(0.14.31 · WP-5 M) 복원 시점 만료 분류의 재료 — 틱 노브 1회 읽기.
        let now = now_epoch();
        let default_ttl = queue_ttl_default_secs();
        {
            let mut restored = self.restored_queue.lock().unwrap();
            let mut restored_expired = self.restored_expired.lock().unwrap();
            if (restored.is_empty() && restored_expired.is_empty())
                || self.queue_quarantine_refusal().is_some()
            {
                return 0;
            }
            // role → 살아있는(미exit) surface 매핑
            let mut role_surface: HashMap<String, Arc<Surface>> = HashMap::new();
            for s in self.surfaces.lock().unwrap().values() {
                if s.exited.load(Ordering::Relaxed) {
                    continue;
                }
                if let Some(role) = s.role.lock().unwrap().clone() {
                    role_surface.entry(role).or_insert_with(|| s.clone());
                }
            }
            // 1단: 이관 대상 분리 — role 매칭 항목을 QueueEntry로 되살려 role별 배치로 모은다.
            // 되살림 규칙(id=mid 폴백 · origin 부재 "wal-legacy" · TTL 회계 5키 serde default)은
            // 공용 함수 [`queue_entry_from_row`] 하나가 소유한다(★성찰 Q15 — 비타입 감사 지점 ③
            // 소멸: 이 자리의 바이트 동일 복제를 그 함수 호출로 교체했다).
            let mut batches: Vec<(String, Vec<QueueEntry>)> = Vec::new();
            // ★(0.14.31 · WP-5 M) 만료 배치 — expired_queue 행선(활성 큐 금지 · §8). 세 출처:
            //   ⓐ queue-expired.json 복원분(expired_at 보유) ⓑ 활성 복원분 중 복원 시점에 이미
            //   TTL 을 넘긴 것(구 데몬이 다시 쓴 WAL 은 회계 키가 없어 enqueued_at 기준 재계산 —
            //   정본 M "재기동 시 보존 시각 기준 재계산") ⓒ 활성 복원분에 expired_at 이 남은 것
            //   (방어적 — 정상 경로에서는 나오지 않는다).
            let mut expired_batches: Vec<(String, Vec<QueueEntry>)> = Vec::new();
            let mut keep_or_take = |it: &serde_json::Value,
                                    batches: &mut Vec<(String, Vec<QueueEntry>)>,
                                    expired_batches: &mut Vec<(String, Vec<QueueEntry>)>,
                                    force_expired: bool|
             -> bool {
                let Some(role) = it.get("role").and_then(|v| v.as_str()) else {
                    return true; // role 미기록 — 보존(정직)
                };
                let Some(surface) = role_surface.get(role) else {
                    return true; // role 무매칭 — 보존(재기동 더 기다림)
                };
                // ★(0.14.31 · 성찰 Q15) 종전에는 여기에 `queue_entry_from_row` 의 **바이트 동일
                //   복제**가 인라인돼 있었고, 주석 세 개("★비타입 감사 지점 ①②③")가 그 결합을
                //   스스로 자백했다. `QueueEntry` 에 필드를 더하면 세 곳을 동시에 고쳐야 했고,
                //   하필 빠뜨리기 쉬운 이 세 번째가 **복원분이 배달 경로로 들어가는 유일한 통로**
                //   였다(값 산식의 갈림은 컴파일러가 잡지 못한다). 지금은 공용 함수 하나다 —
                //   감사 지점 ③은 소멸했다(현재 값 동일 → 동작 무변경).
                let mut entry = queue_entry_from_row(it);
                if crate::codex_channel::persisted_id(self, &entry.id) {
                    return true;
                }
                let expired_now = entry.expired_at.is_none()
                    && queue_entry_expired(&entry, now, default_ttl);
                if force_expired || entry.expired_at.is_some() || expired_now {
                    if entry.expired_at.is_none() {
                        entry.expired_at = Some(now); // 복원 시점 만료 — 활성 큐에 들어가지 않는다
                    }
                    match expired_batches.iter_mut().find(|(r, _)| r == role) {
                        Some((_, v)) => v.push(entry),
                        None => expired_batches.push((role.to_string(), vec![entry])),
                    }
                    rehomed += 1;
                    return false;
                }
                let target_scope = surface.claude_slot.get().map(|slot| slot.scope());
                if !entry.claude_slot.as_ref().map_or(target_scope.is_none(), |stamp| stamp.may_rehome(target_scope)) {
                    // A different incarnation cannot accept this work. Leave
                    // it parked for its original expiry instead of blocking the new queue.
                    return true;
                }
                match batches.iter_mut().find(|(r, _)| r == role) {
                    Some((_, v)) => v.push(entry),
                    None => batches.push((role.to_string(), vec![entry])),
                }
                rehomed += 1;
                false // restored_queue에서 제거(pending_queue로 이관)
            };
            restored.retain(|it| keep_or_take(it, &mut batches, &mut expired_batches, false));
            restored_expired
                .retain(|it| keep_or_take(it, &mut batches, &mut expired_batches, true));
            // 2단: 배치를 (order_at, seq) 오름차순 정렬 후 대상 큐에 stable merge 삽입.
            // 배치 내 정렬은 stable — 동률 키는 WAL 파일 등장순(=push 순서)을 유지한다.
            // ★(0.14.31 · WP-5) 시각 축은 순서 키(`order_at` = revived_at ∨ enqueued_at) — 재활성
            //   항목이 재기동 rehome 으로 그 사이 들어온 신규 작업 앞에 되돌아가지 않는다(codex Q6).
            for (role, mut batch) in batches {
                batch.sort_by(|a, b| {
                    a.order_at()
                        .partial_cmp(&b.order_at())
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.seq.cmp(&b.seq))
                });
                let surf = &role_surface[&role];
                let mut reordered = false;
                {
                    let mut q = surf.pending_queue.lock().unwrap();
                    for entry in &batch {
                        let pos = queue_merge_insert_pos(&q, entry.order_at(), entry.seq);
                        if pos < q.len() {
                            reordered = true; // 기존 항목이 복원 항목 뒤로 밀림
                        }
                        q.insert(pos, entry.clone());
                    }
                }
                rehomed_events.push((surf.id, role, batch, reordered));
            }
            // ★(0.14.31 · WP-5 M) 만료 복원분 → 대상 surface 의 expired_queue(등장순 · id 중복 배제).
            //   상한 초과 회계(묘비·폐기)는 governance::queue_expiry_pass 가 같은 틱에서 집행한다.
            // ★(0.14.31 · 성찰 Q12) 만료 큐도 **순서 키(`order_at`)로 정렬 병합**한다. 종전에는 파일
            //   등장순으로 push_back 해서 "앞 = 가장 오래된 것" 이라는 좌석 상한 집행의 전제가 rehome
            //   뒤에 거짓이 됐다(가장 최근 만료분을 먼저 버렸다 = M9 가 복원 경로에서 고친 정책
            //   역전의 부활). 축출 후보 선정 자체도 이제 `order_at` 키의 순수 함수 하나가 한다.
            for (role, mut batch) in expired_batches {
                batch.sort_by(|a, b| {
                    a.order_at()
                        .partial_cmp(&b.order_at())
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.seq.cmp(&b.seq))
                });
                let surf = &role_surface[&role];
                let mut x = surf.expired_queue.lock().unwrap();
                for entry in batch {
                    if !x.iter().any(|e| e.id == entry.id) {
                        let pos = queue_merge_insert_pos(&x, entry.order_at(), entry.seq);
                        x.insert(pos, entry);
                    }
                }
            }
        }
        // 발행은 restored_queue·pending_queue 락 전부 해제 후(락 밖 I/O 관례 — bus는 leaf지만
        // 256 seq 경계에서 event.seq 파일 write를 겸한다).
        for (sid, role, batch, reordered) in rehomed_events {
            self.bus.publish(
                "queue.rehomed",
                "queue",
                Some(sid),
                queue_rehomed_payload(&role, &batch, reordered),
            );
        }
        rehomed
    }

    /// Spawn a new PTY surface running the user's shell (or an explicit command).
    // RC-3(B′): env 없는 호환 래퍼(테스트 다수가 사용). 프로덕션 create 경로는 handlers가
    // create_surface_with_env를 직접 호출 → non-test 빌드에선 미사용이라 dead_code 허용.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn create_surface(
        self: &Arc<Self>,
        cwd: Option<String>,
        cmd: Option<String>,
        title: Option<String>,
        role: Option<String>,
        rows: u16,
        cols: u16,
    ) -> Result<Arc<Surface>, String> {
        self.create_surface_with_env(cwd, cmd, title, role, rows, cols, &[], None)
    }

    /// ★검체 전용 — 호출자 오버라이드 계정 dir 로 좌석을 만든다(`config_dir_trusted=false` · 복원 좌석·수동 CLAUDE_CONFIG_DIR 과 같은 꼴).
    /// 운영 스폰은 `handlers` 의 `surface.create` 한 곳뿐이다(H-AUTH-SELFLOOP 가 스폰 함수의 소비 파일을 센다 — 검체는 이 이음매를 쓴다).
    #[cfg(test)]
    pub fn create_surface_untrusted_config_dir(
        self: &Arc<Self>,
        cmd: Option<String>,
        role: Option<String>,
        config_dir: String,
    ) -> Result<Arc<Surface>, String> {
        self.create_surface_with_env(None, cmd, None, role, 24, 80, &[], Some(config_dir))
    }

    /// create_surface + PTY env 주입(RC-3 B′). `env`의 (k,v)를 builder.env로 실어 pane에 직접 전달한다
    /// (Windows launch-agent가 해소한 CLAUDE_CONFIG_DIR 등 — 순수 cmd send와 짝). unix는 빈 슬라이스라
    /// 무동작(셸 인라인 전개가 진실원). CYS_PACK_DIR·CYS_ACCOUNT_DIR 등 기존 주입과 동형.
    #[allow(clippy::too_many_arguments)]
    pub fn create_surface_with_env(
        self: &Arc<Self>,
        cwd: Option<String>,
        cmd: Option<String>,
        title: Option<String>,
        role: Option<String>,
        rows: u16,
        cols: u16,
        env: &[(String, String)],
        claude_config_dir_override: Option<String>,
    ) -> Result<Arc<Surface>, String> {
        self.create_surface_using(cwd, cmd, title, role, rows, cols, env, claude_config_dir_override, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_surface_using(
        self: &Arc<Self>,
        cwd: Option<String>,
        cmd: Option<String>,
        title: Option<String>,
        role: Option<String>,
        rows: u16,
        cols: u16,
        env: &[(String, String)],
        claude_config_dir_override: Option<String>,
        governed: Option<GovernedPty<'_>>,
    ) -> Result<Arc<Surface>, String> {
        let resolve_name = |r: &str, roles: &HashMap<String, u64>, surfaces: &HashMap<u64, Arc<Surface>>, id| {
            dedup_worker_role(r, roles, |h| surfaces.get(&h).is_some_and(|s| !s.exited.load(Ordering::Relaxed)), id)
        };
        let check = |fences: &std::collections::BTreeSet<String>, name: &str| {
            if fences.contains(name) { Err(format!("unreadable recovery journal, role {name:?}, governed status unknown")) }
            else { Ok(()) }
        };
        let watched_worker = if let (None, Some(r)) = (governed.as_ref(), role.as_deref()) {
            let fences = crate::claude_slot::ordinary_spawn_fences(self);
            if r == "worker" && fences.iter().any(|name| name == "worker" || name.starts_with("worker-")) {
                let surfaces = self.surfaces.lock().unwrap();
                let roles = self.roles.lock().unwrap();
                check(&fences, &resolve_name(r, &roles, &surfaces, self.next_id.load(Ordering::SeqCst)))?;
                Some(fences)
            } else {
                check(&fences, r)?;
                None
            }
        } else { None };
        let (id, command, governed_slot, prepare) = match governed {
            Some(pty) => (pty.id, Some(pty.command), Some(pty.slot), Some(pty.prepare)),
            None => (self.next_id.fetch_add(1, Ordering::SeqCst), None, None, None),
        };
        // ★(0.14.31 · WP-4 R2 · codex blocking) 계정 dir 의 **값과 그 출처**를 함께 확정한다.
        //   데몬이 스스로 해소했고(오버라이드 없음) 호출자 env 가 그 값을 다른 값으로 덮지
        //   않았을 때만 "기록 = 실제 실행"이라고 말할 수 있다. 그 표식이 없으면 reclaim 의
        //   인증 축이 **호출자가 정한 문자열**이 된다(§Surface.config_dir_trusted).
        let daemon_resolved = cys::resolve_claude_config_dir();
        let resolved_config_dir = claude_config_dir_override
            .clone()
            .unwrap_or_else(|| daemon_resolved.clone());
        let config_dir_trusted =
            claude_config_dir_override.is_none() && caller_env_keeps_config_dir(env, &daemon_resolved);
        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| map_pty_open_error(e.as_ref()))?;

        let shell = default_shell();
        let mut builder = command.unwrap_or_else(|| CommandBuilder::new(&shell));
        #[cfg(not(windows))]
        if governed_slot.is_none() {
            if let Some(c) = &cmd {
                builder = CommandBuilder::new(&shell);
                // D8(RC-19·mac): 로그인셸이 path_helper로 runtime 선두주입(아래 builder.env PATH)을 맨 뒤로
                // 강등한다(검증 완료) → /usr/bin/git·python3(CLT-shim)이 이겨 순정 맥서 개발도구 프롬프트.
                // 프로파일 실행 뒤 도는 -c 명령 앞에서 runtime bin dir를 재선두주입해 동봉본이 이기게 한다.
                // shebang(#!/usr/bin/env python3)도 이 PATH로 해소. runtime 부재(비동봉)면 no-op.
                #[cfg(target_os = "macos")]
                let c_eff = mac_runtime_lc_prefix().map(|pfx| format!("{pfx}{c}"));
                #[cfg(target_os = "macos")]
                builder.args(["-lc", c_eff.as_deref().unwrap_or(c.as_str())]);
                #[cfg(not(target_os = "macos"))]
                builder.args(["-lc", c]);
            } else {
                // 대화형 surface도 로그인 셸(-l)로 기동 — Finder(GUI) 기동 시 빈곤한 PATH를
                // 셸 로그인 프로파일이 복원(/opt/homebrew/bin·~/.local/bin·path_helper)해
                // pane 속 노드(claude·agy 등)가 도구를 찾는다. cmd 경로(-lc)와 동일한 가정.
                builder.args(["-l"]);
            }
        }
        #[cfg(windows)]
        if let Some(c) = cmd.as_ref().filter(|_| governed_slot.is_none()) {
            builder = CommandBuilder::new(&shell);
            // -Command는 PowerShell 전용 플래그다. CYS_SHELL로 cmd.exe를 지정하면
            // cmd.exe는 -Command를 못 알아듣고 명령이 깨진다 → 셸명으로 플래그를 선택.
            builder.args([windows_exec_flag(&shell), c.as_str()]);
        }
        let cwd_str = cwd.unwrap_or_else(|| {
            dirs::home_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| ".".into())
        });
        builder.cwd(&cwd_str);
        builder.env("TERM", "xterm-256color");
        builder.env("LANG", &self.config.lang);
        // macOS 방어심층: portable-pty는 데몬 env 전체를 자식에 상속한다. GUI/launchd env에
        // LC_ALL/LC_CTYPE(예: C)가 끼어 있으면 우선순위상 LANG을 이겨 한글 입력이 다시 깨진다.
        // 상속된 LC_ALL을 제거하고 LC_CTYPE를 검증된 UTF-8 로케일로 고정해 그 경로를 봉인한다.
        // (Windows 무영향 — cfg로 격리.)
        #[cfg(target_os = "macos")]
        {
            builder.env_remove("LC_ALL");
            builder.env("LC_CTYPE", &self.config.lang);
        }
        // RC-6(T3 발견): Windows 번들 embeddable Python은 open() 기본 인코딩이 cp1252라 UTF-8(한글)
        // 팩 파일 읽기가 UnicodeDecodeError로 크래시. pane에서 도는 python(hooks·javis_*.py)이 UTF-8을
        // 기본으로 쓰게 PYTHONUTF8=1 주입(unix 무영향·이미 UTF-8). cys-dept는 자체 export로 보강.
        builder.env("PYTHONUTF8", "1");
        // 온보딩①: 데몬 옆 동봉 cys CLI + (Windows)동봉 runtime을 pane PATH 선두 주입 —
        // 신규 머신(심링크 없음)에서도 pane 속 AI가 `cys identify`·python3·bash를 즉시 쓴다.
        // RC-5: GUI 직스폰과 공유하는 공용 fn 사용 — 중복 구현 금지.
        // ★T-0147-7 W1a(A17): PATH 단독 주입 → `cys::spawn_env_pairs` 소비로 교체. 종전엔
        //   **HOME backfill 이 schedule.rs 에만 있고 pane 스폰에는 없어서**, HOME 없는 Windows
        //   데몬 env 를 상속한 pane 에서 `${CYS_PACK_DIR:-$HOME/.cys/pack}` 이 `/.cys/pack` 으로
        //   붕괴했다 — 훅(role-bootstrap·session-start)이 팩을 못 찾아 발화가 무산되는 경로다.
        //   unix 는 HOME 이 항상 있어 PATH 쌍만 나오므로 **제로 회귀**(검체 H-WIN-8).
        if let Some(bin_dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        {
            for (k, v) in cys::spawn_env_pairs_from_process(&bin_dir) {
                builder.env(k, v);
            }
        }
        builder.env(cys::ENV_SOCKET, self.socket_path.to_string_lossy().as_ref());
        // 부서 격리: 데몬 자신의 pack_dir(=CYS_PACK_DIR env, 미설정 시 기본 ~/.cys/pack)을 자식 pane에
        // 전파한다. 이게 없으면 부서 데몬이 띄운 worker pane의 `cys todo-path`/skill/memory가
        // 글로벌 pack으로 폴백해 부서 격리가 도구 레벨에서 깨진다(멀티마스터 정식화 F1).
        // 기본 데몬은 기본값을 전파하므로 단일 사용자 동작은 무변경.
        builder.env(
            cys::pack::ENV_PACK_DIR,
            cys::pack::pack_dir().to_string_lossy().as_ref(),
        );
        // 부서 계정 격리(＋부서 자동화): 데몬 자신의 CYS_ACCOUNT_DIR(cys-dept create 가 주입)을 자식
        // pane 에 전파. agents.json claude.cmd 의 ${CYS_ACCOUNT_DIR:-...} 가 이 값으로 해석된다
        // (미설정=기본 계정 fail-safe). CYS_PACK_DIR 전파와 동형.
        if let Ok(acct) = std::env::var("CYS_ACCOUNT_DIR") {
            if !acct.is_empty() {
                builder.env("CYS_ACCOUNT_DIR", acct);
            }
        }
        builder.env(cys::ENV_SURFACE_ID, id.to_string());
        builder.env(cys::ENV_SURFACE_REF, cys::surface_ref(id));
        if let Some(r) = &role {
            builder.env(cys::ENV_ROLE, r);
        }
        // RC-3(B′): 호출자 지정 env(Windows launch-agent가 해소한 CLAUDE_CONFIG_DIR 등)를 마지막에
        // 주입 — 순수 cmd로 기동되는 claude가 pane env에서 직접 읽는다. unix는 빈 슬라이스(무동작).
        for (k, v) in env {
            builder.env(k, v);
        }
        if governed_slot.is_some() {
            builder.env("CLAUDE_CONFIG_DIR", &resolved_config_dir);
            builder.env("CYS_ACCOUNT_DIR", &resolved_config_dir);
        }
        // ★(0.14.41 · U18) 작업 폴더 읽기 관측 — **맥 한정 · 역할 좌석만 · 스폰 동작 불변**.
        // · 자리: 호출자 env 오버레이 **뒤**(호출자·상속 env 가 이 키를 위조·잔존시키지 못하게 먼저
        //   걷는다 — 부서 데몬이 막힌 좌석 안에서 떴다면 그 env 를 물려받았을 수 있다), 스폰 **앞**
        //   (env 는 스폰 전에만 실린다). 이 함수의 유일한 프로덕션 호출부(handlers surface.create)는
        //   락 미보유 구간이고 spawn_blocking 위다 — 최대 `CWD_PROBE_TIMEOUT` 기다려도 데몬은 멈추지 않는다.
        // · 결과는 사실 기록 + env 1쌍뿐이다. 시한 초과·패닉·스레드 실패는 None(= 종전과 동일).
        // · 비-mac 은 이 블록 전체가 상수 거짓 분기다(IO 0 · env 조작 0 — Windows 스폰 경로 무변경).
        let cwd_blocked = if cfg!(target_os = "macos") {
            builder.env_remove(crate::cwd_probe::ENV_CWD_BLOCKED);
            let observed = crate::cwd_probe::observe(role.as_deref(), &cwd_str);
            if let Some(b) = &observed {
                builder.env(crate::cwd_probe::ENV_CWD_BLOCKED, &b.path);
                eprintln!(
                    "cysd: 좌석 작업 폴더 읽기 막힘(role={} · {}) — EPERM(macOS 폴더 접근 권한) · \
                     스폰은 그대로 · 좌석 env {} 와 surface.list cwd_blocked 로 알린다",
                    role.as_deref().unwrap_or("-"),
                    b.path,
                    crate::cwd_probe::ENV_CWD_BLOCKED
                );
            }
            observed
        } else {
            None
        };
        // ★(P1) 좌석 토큰 주입 — 데몬 발급 비밀을 pane PTY env 로만 배달한다(§Surface.seat_token).
        // · 주입 위치 계약: **호출자 지정 env 오버레이 이후**(바로 위 루프 다음) — surface.create
        //   arm 이 호출자 env 의 CYS_SEAT_TOKEN 키를 제거하지만(이중 방어 1층 — handlers.rs),
        //   여기서도 마지막에 주입해 어떤 호출자 env 도 이 값을 덮지 못하게 한다(2층).
        // · 5경로(create RPC·launch-agent·boot·restore·schedule if_absent:launch) 전부 surface.create
        //   → 이 함수 단일 합류점(H-AUTH-SELFLOOP)이라 주입 누락 경로가 원리적으로 없다.
        // · 실패 = 무토큰 스폰 + 경고(operator_token 선례 — 스폰 중단 금지: 전 좌석 생성 사망
        //   벡터 차단, 치명위험 ④). 무토큰 pane 은 claim 시 체인 폴백으로 종전과 동일 동작.
        // · 롤백: CYS_BOOT_GATES=0(스폰 시 판독 — U-20 선례 lib.rs 와 동형) → 미주입 = 완전 레거시.
        let seat_token: Option<String> = if cys::boot_gates_master_off_from(
            std::env::var(cys::ENV_BOOT_GATES).ok().as_deref(),
        ) {
            None
        } else {
            match mint_seat_token(self.started_at) {
                Ok(tok) => {
                    builder.env(cys::ENV_SEAT_TOKEN, &tok);
                    Some(tok)
                }
                Err(e) => {
                    eprintln!(
                        "cysd: seat 토큰 발급 실패(무토큰 스폰 — claim 은 체인 폴백으로 강등): {e}"
                    );
                    None
                }
            }
        };

        #[cfg(windows)]
        let reader = match pair.master.conpty_control() {
            Some(control) => control.take_output(),
            None => pair.master.try_clone_reader(),
        }.map_err(|e| format!("take reader failed: {e}"))?;
        #[cfg(not(windows))]
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("clone reader failed: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("take writer failed: {e}"))?;

        // Cwd observation and PTY setup are lock-free. Only a generic worker
        // facing ambiguous authority must bind its checked name through publication.
        let (mut pinned_surfaces, mut pinned_roles, mut pinned_name) = (None, None, None);
        if let Some(fences) = watched_worker {
            let surfaces = self.surfaces.lock().unwrap();
            let roles = self.roles.lock().unwrap();
            let name = resolve_name("worker", &roles, &surfaces, id);
            check(&fences, &name)?;
            (pinned_surfaces, pinned_roles, pinned_name) = (Some(surfaces), Some(roles), Some(name));
        }
        #[cfg(windows)]
        let (mut child, pending_exit) = crate::conpty_exit::native::spawn(&pair, builder)?;
        #[cfg(not(windows))]
        let mut child = pair
            .slave
            .spawn_command(builder)
            .map_err(|e| format!("spawn failed: {e}"))?;
        let pid = child.process_id().unwrap_or(0);
        drop(pair.slave);

        // Observation failure only leaves R absent. The original child stays owned
        // here and is transferred unchanged into Surface.child below.
        let root_registration = crate::root_registration::observe(child.as_mut(), pid);

        let (out_tx, _) = broadcast::channel(256);

        // PTY writer 전용 스레드: 유한 채널 수신 루프가 단독으로 writer를 소유한다.
        // 모든 senders가 drop되거나(서피스 제거) write 실패 시 스스로 종료한다.
        // 자력 종료(셸 EOF) 경로는 close_surface를 거치지 않아 write_tx가 맵 속 Arc에
        // 영구 잔존 → recv()가 영영 반환 않고 writer 스레드·PTY writer fd가 누수된다.
        // writer_stop을 reader 스레드(EOF)가 세우면 recv_timeout 루프가 이를 보고 종료해
        // 좀비 writer 스레드와 그 fd를 즉시 회수한다.
        let (write_tx, write_rx) = crate::writer_gate::WriterSender::channel_for_slot(128, governed_slot.clone());
        let writer_stop = Arc::new(AtomicBool::new(false));
        let inject_track = Arc::new(InjectTrack::default());

        // ★(0.14.43 · RQFIX2 m-2) PTY master raw fd 캐시(unix) — master 를 Mutex 로 옮기기 전에 읽는다. 모르면 −1(= 전경 판정 불능 → V2).
        #[cfg(unix)]
        let pty_master_fd = pair.master.as_raw_fd().unwrap_or(-1);
        let surface = Arc::new(Surface {
            create_notice: OnceLock::new(),
            claude_slot: governed_slot.clone().map_or_else(OnceLock::new, OnceLock::from),
            id,
            #[cfg(all(test, windows))]
            push4: crate::conpty_exit::measure::attach(
                cmd.as_deref(), &shell, id, pid, &write_tx, child.as_ref(),
            ),
            creator_surface: std::sync::OnceLock::new(),
            created_by: std::sync::OnceLock::new(),
            title: Mutex::new(title.unwrap_or_else(|| format!("surface {id}"))),
            role: Mutex::new(role.clone()),
            cmd: cmd.unwrap_or_else(|| shell.clone()),
            cwd: cwd_str,
            pid,
            root_registration,
            created_at: now_epoch(),
            // 경과 측정 전용(§Surface.created_instant) — 벽시계 보정과 절전/복귀에 면역이다.
            created_instant: std::time::Instant::now(),
            // (B5 · §2-8) 부트 논스·ack — arm 전에는 둘 다 None 이고, arm 은 explicit RPC 로만
            // 일어난다(A19-1 · 자동 arm 은 B4-R 러너와 함께 온다).
            boot_nonce: Mutex::new(None),
            boot_ack: Mutex::new(None),
            // RC-3 잔여(T2.1): env 주입 여부 기록(node-recover·in-seat 재연결의 Windows 안전 판정).
            // ★의미 주의(v0.14 D5 확장 이후 · 적대검증 2R): 이 플래그는 '**무엇이든** env 가
            //   실렸나'이지 '계정격리 키(CLAUDE_CONFIG_DIR)가 실렸나'가 아니다. D5 게이트가
            //   mac 단독에서 넓어진 뒤로는 `cys launch-agent` 가 만드는 surface.create env 맵이
            //   **CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN 한 쌍만으로도 비지 않을 수 있다**
            //   (agent spec 의 env 가 비어 있는 커스텀 구성). 그러면 소비처의 fail-closed 가드
            //   (src/bin/cys.rs — grep `★계정격리 가드(E8)` 와 node-recover 의 `env_injected`
            //   검사)가 격리 키 없이도 열린다.
            // ★그 조합의 정확한 조건(2026-08-17 D5 강등 반영 — 무조건 확장이 아니다):
            //   이 플래그를 **실제로 소비하는 것은 Windows 뿐**이다(실측: in-seat 가드는
            //   `let safe = cfg!(unix) || env_injected;` 라 unix 에선 값과 무관하게 열리고,
            //   node-recover 의 검사는 `#[cfg(windows)]` 로 감싸여 있다).
            //   그리고 Windows 의 D5 는 강등 후 **옵트인**이다(`~/.cys/win-no-alt-screen` ·
            //   `CYS_WIN_NO_ALT_SCREEN=1` — 정본은 lib.rs `d5_gate_for_os` doc). ∴ 플립이
            //   일어나는 조합은 **Windows ∧ 옵트인 ∧ spec env 부재** 3중 조건이다. 기본값
            //   Windows 에서는 D5 가 주입되지 않으므로, spec env 가 비어 있으면 맵도 그대로
            //   비어(=env_injected 거짓) 가드가 닫힌 채다.
            //   (Windows 가 기본 on 으로 승격되면 '∧ 옵트인' 항이 사라져 조건이 넓어진다 —
            //    그 개정 의무는 `d5_gate_for_os` doc 의 승격 절차 **'동반 개정' ④항**에 있다.
            //    거기의 번호는 개정 목록의 번호이지 '앵커 ④' 와 무관하다.)
            // ★그럼에도 이번 라운드에 술어를 좁히지 않은 근거(실측):
            //   ① 동봉 pack 의 claude spec 은 CLAUDE_CONFIG_DIR 을 항상 갖는다(cysjavis-pack/
            //      agents.json) → 기본 구성에서는 D5 이전에도 이미 true 였고 변화가 0 이다.
            //   ② 플립이 일어나는 유일한 조합(spec env 부재)에서는 **애초에 실릴 격리 키가 없다**
            //      — 그 pane 을 순수 cmd 로 재기동하는 것은 새로 launch-agent 하는 것과 동일한
            //      격리 수준이라, 가드가 열려도 잃는 격리가 없다.
            //   ③ `cys new-surface` 로 만든 빈 셸은 env 를 아예 넘기지 않으므로 여전히 false 다
            //      (D5 는 launch-agent 경로에서만 주입된다) → in-seat 가드의 원 목적은 보존된다.
            //   ∴ 지금 고치면 얻는 안전은 0 이고 Windows 부트 경로의 판정만 흔든다. 정본 수리는
            //     '격리 키가 pane 에 실렸는가'를 별도 bool 로 기록하는 것이며, 그때 이 주석과
            //     아래 회귀 핀(create_surface_with_env_records_env_injected_flag)을 함께 고쳐라.
            env_injected: !env.is_empty(),
            injected_config_dir: env.iter().rev().find(|(k, _)| k == "CLAUDE_CONFIG_DIR").map(|(_, v)| v.clone()),
            resume_note: Mutex::new(None),
            await_first_answer: AtomicU64::new(0),
            // ★(P1) 인메모리 저장이 전부다 — persist_topology(governance.rs)는 필드를 손으로
            // 골라 조립하므로 이 값이 topology.json 으로 샐 구조적 경로가 없다(명시 제외 불요·
            // '조립 지점에 추가하지 않는 한' 영속 금지가 기본값). 회귀 핀 P5 가 봉인한다.
            seat_token,
            exited: AtomicBool::new(false),
            exited_at: Mutex::new(None),
            close_operation: Mutex::new(()),
            write_tx,
            master: Mutex::new(pair.master),
            #[cfg(windows)]
            conpty: pending_exit.as_ref().map(|p| Arc::clone(&p.control)),
            child: Mutex::new(child),
            parser: Mutex::new(vt100::Parser::new(rows, cols, SCROLLBACK_LINES)),
            scrollback: Mutex::new(VecDeque::with_capacity(1024)),
            ingest: Mutex::new(IngestState {
                carry: Vec::new(),
                pending_cr: false,
                partial: String::new(),
            }),
            out_tx,
            last_output: Mutex::new(Instant::now()),
            output_gen: Arc::new(AtomicU64::new(0)),
            idle_notified: AtomicBool::new(false),
            last_recall_line: Mutex::new(String::new()),
            pending_queue: Mutex::new(std::collections::VecDeque::new()),
            agent_status: Mutex::new(None),
            quiesce_owner: Mutex::new(None),
            // ★SEAT-1: 신생 좌석은 Unknown(0)에서 출발한다 — 첫 watchdog 틱이 커널 사실로 확정한다.
            // Unknown의 소비 규약은 "현행 동작 유지"다(§소비처: 큐=배달·승계=거부) — 판정 미도달이
            // 새로운 실패를 만들지 않는다.
            seat_cache: AtomicU8::new(0),
            d1_platform: AtomicBool::new(crate::governance::d1_platform_measured()),
            // 신생 좌석은 미관측(false) — 첫 watchdog 틱의 엄격 관측이 확정한다(fail-closed).
            seat_agent_cache: AtomicBool::new(false),
            // ★G5-③: 확정 대기 관측은 항상 빈 채로 출발 — claim_role(windows)만이 기록한다.
            pending_agent_obs: Mutex::new(None),
            agent_meta: Mutex::new(None),
            agent_seen: AtomicBool::new(false),
            agent_exit_notified: AtomicBool::new(false),
            crash_notified: AtomicBool::new(false),
            last_cmd_ack: Mutex::new(None),
            last_human_input: Mutex::new(None),
            pending_input_bytes: AtomicU64::new(0),
            pending_input: Mutex::new(Default::default()),
            // ★(0.14.43 · RQFIX B-1) 신생 좌석은 거짓(v2 = 종전 동작) — 첫 watchdog 틱의 생존·마커 판정이 확정한다.
            lone_key_exempt: AtomicBool::new(false),
            terminal_queries: Mutex::new(TerminalQueryLedger::default()),
            input_in_flight: Arc::new(InFlightCounters::default()),
            human_return: Mutex::new(None),
            typed_marks: Mutex::new(Default::default()),
            #[cfg(unix)]
            pty_master_fd: AtomicI32::new(pty_master_fd),
            // ★(R1F-IN) ⓑ 에이전트 전경 그룹은 틱 전이라 0(= V2) · ⓐ 신생 좌석은 면제한 Esc 가 없다(0).
            #[cfg(unix)]
            agent_fg_pgid: AtomicI32::new(0),
            #[cfg(unix)]
            esc_exempt_pgid: AtomicI32::new(0),
            input_gen: AtomicU64::new(0),
            writer_chain_gen: AtomicU64::new(0),
            input_gate: std::sync::Mutex::new(()),
            // ★(0.14.42 · A2) 흡수 표는 휘발 — 재기동·재생성 좌석은 빈 채로 출발(= 종전 동작).
            return_tickets: Mutex::new(HashMap::new()),
            queue_blocked: Mutex::new(None),
            writer_holds: AtomicU64::new(0),
            claim_refusals_total: std::array::from_fn(|_| AtomicU64::new(0)),
            claim_streaks: Mutex::new([None, None, None]),
            line_count: AtomicU64::new(0),
            queue_paused_until: Mutex::new(None),
            // ★(0.14.31 · WP-5) 만료 큐·배달 간격 시계·stale 입력 관측 — 전부 빈 채로 출발.
            expired_queue: Mutex::new(std::collections::VecDeque::new()),
            inject_reservation: Mutex::new(None),
            codex_channel: Mutex::new(crate::codex_channel::Seat::default()),
            queue_hold: Mutex::new(None),
            receiver_proof: Mutex::new(None),
            submit_assoc: Mutex::new(crate::submit_assoc::AssociationTable::default()),
            agent_epoch: AtomicU64::new(0),
            recover_permit: Mutex::new(None),
            conversation_epoch: AtomicU64::new(0),
            last_queue_delivery_at: Mutex::new(None),
            queue_completion_pending: AtomicBool::new(false),
            pending_input_stale: Mutex::new(None),
            last_injected: Mutex::new(None),
            inject_track,
            observed_usage: Mutex::new(None),
            registered_transcript: Mutex::new(None),
            started_transcript: Mutex::new(None),
            repin_anchor: Mutex::new(None),
            launch_witness: Mutex::new(None),
            pin_differs: Mutex::new(None),
            agy_report: Mutex::default(),
            agent_session_id: Mutex::new(None),
            // (W1) restore가 넘긴 원값이 있으면 그대로 고정(재해소 금지 — 데몬 env 변동 시 오염 방지),
            // 없으면(신규 기동) 이 데몬 프로세스 env로 결정론 해소(pane 셸이 실제 해소할 값과 일치).
            claude_config_dir: Mutex::new(Some(resolved_config_dir)),
            config_dir_trusted,
            pack_reinject: Mutex::new(None),
            clear_floor: Default::default(),
            ctx_loop_guard: Mutex::new(crate::usage::clear_guard::ClearGuard::default()),
            cycle_claim: Mutex::new(None),
            auth_born: Mutex::new(AuthBook::default()),
            // 능력 가드: 생성 시 역할에서 도출(reviewer-*=read/search, full=worker/master/cso,
            // 그 외 deny-by-default none). claim_role이 역할 전이 시 동기 재도출한다.
            caps: Mutex::new(crate::caps::Caps::for_role(role.as_deref())),
            osc_carry: Mutex::new(Vec::new()),
            parser_panics: AtomicU64::new(0),
            activity_pending: AtomicU64::new(0),
            activity_identity_rev: AtomicU64::new(0),
            activity_view_rev: AtomicU64::new(0),
            dsr_dropped: AtomicU64::new(0),
            last_parser_panic: Mutex::new(None),
            repaint: Mutex::new(crate::repaint::RepaintState::default()),
            repaint_in_flight: AtomicBool::new(false),
            resize_gate: Mutex::new(crate::repaint::ResizeGate::default()),
            repaint_echo: Mutex::new(crate::repaint::RepaintEcho::default()),
            // ★W2 B6: 래치는 항상 None 으로 시작한다 — 생성 시점엔 아직 어떤 각성 증거도 없다.
            // restore 경로의 하이드레이션은 surface.create 핸들러가 topology 값으로 명시 주입한다
            // (여기서 유추하지 않는다 — 유추는 곧 위양성 래치이고, 그건 재주입 스킵 오판이 된다).
            awakened_at: Mutex::new(None),
            directive_verified: Mutex::new(None),
            // (W4 · D5) 신생 pane 은 primary screen 에서 출발 — 첫 청크 반영 시 reader 가 갱신.
            alt_screen: AtomicBool::new(false),
            bracketed_paste: AtomicBool::new(false),
            // ★(U-10) 관문 보류는 항상 None 으로 시작한다 — 생성 시점엔 관문 관측 자체가 없다.
            //   restore 하이드레이션도 하지 않는다(필드 doc 의 A1 라이브락 사유).
            gate_pending: Mutex::new(None),
            // ★(0.14.41 · U18) 생성 시 관측 1회의 결과(불변) — 위 관측 블록 참조.
            cwd_blocked,
            #[cfg(test)]
            p1_e0_reader_completion: Mutex::new((false, Vec::new())),
            #[cfg(all(test, windows))]
            channel_eof: channel_eof_trace::take(),
        });

        {
            let writer = writer;
            // test-only U4-3 probe: every daemon → PTY write is reported to the bench sink (off by default).
            #[cfg(test)]
            let writer = crate::activity::bench::CountingWriter::new(writer, id);
            let stop = Arc::clone(&writer_stop);
            let track = Arc::clone(&surface.inject_track);
            let seat = Arc::downgrade(&surface);
            std::thread::spawn(move || run_writer_with_limit(writer, write_rx, stop, Some(track),
                &|| seat.upgrade().is_some_and(|s| crate::governance::seat_limit_form(&s))));
        }

        #[cfg(test)]
        crate::agent_queue_tests::win_diag_surface_created(&surface);
        #[cfg(test)]
        crate::handlers::why37::seat_made(&surface);

        // ★W2a: 이 create가 실제 등록한(dedup 후) 역할 — 아래에서 묘비 해제에 쓴다.
        let mut registered_role: Option<String> = None;
        let registered = (|| -> Result<(), String> {
            if let Some(check) = prepare { check(&surface)?; }
            let _topology = governed_slot.as_ref().map(|_| self.topology_write.lock().unwrap_or_else(|e| e.into_inner()));
            // surfaces 등록 '이후'에 역할 공개 — resolve_role 직후 get_surface가
            // 실패해 스케줄러가 역할 부재로 오판하는 창을 닫는다.
            // 락 순서는 surfaces→roles→surface.role (close_surface와 동일 — AB-BA 데드락 차단).
            let mut surfaces = pinned_surfaces.take().unwrap_or_else(|| self.surfaces.lock().unwrap());
            if let Some(r) = &role {
                let mut roles = pinned_roles.take().unwrap_or_else(|| self.roles.lock().unwrap());
                if governed_slot.is_some() && roles.contains_key(r) {
                    return Err("the governed role became occupied before publication".into());
                }
                if governed_slot.is_some() {
                    // The role lock is already held. Include the pending holder in the pre-publication snapshot.
                    if self.stopping.load(Ordering::SeqCst) {
                        return Err("cannot publish a governed seat during shutdown".into());
                    }
                    let mut holders = roles.clone();
                    holders.insert(r.clone(), id);
                    crate::governance::save_topology_snapshot(self, surfaces.values().chain(std::iter::once(&surface)), &holders)
                        .map_err(|error| format!("cannot save governed topology: {error}"))?;
                }
                surfaces.insert(id, surface.clone());
                // worker면 충돌 없는 고유 역할명 배정(worker-N) — 복수 워커 todo 충돌 방지.
                // 비-worker는 기존 latest-wins(같은 역할 재등록=최신 승리).
                let final_role = pinned_name.take().unwrap_or_else(|| resolve_name(r, &roles, &surfaces, id));
                *surface.role.lock().unwrap() = Some(final_role.clone());
                roles.insert(final_role.clone(), id);
                registered_role = Some(final_role);
            } else {
                surfaces.insert(id, surface.clone());
            }
            Ok(())
        })();
        if let Err(error) = registered {
            writer_stop.store(true, Ordering::Release);
            let mut child = surface.child.lock().unwrap_or_else(|e| e.into_inner());
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        // CEO A5982 a: a window that is opened for a reviewer is known as one until it closes (a claimed role is noted where it is claimed).
        if let Some(r) = registered_role.as_deref().filter(|r| cys::reviewer_fence::is_reviewer(r)) {
            crate::repair::note_role_claim(self, id, None, r);
        }
        // (P0-2 · 세대 증가 ⓐ) surface 등록이 pid→sid 매핑을 바꿨다 — 이 순간 이전에 각인된
        // 발신자 캐시의 '음성' 판정은 낡았을 수 있으므로 세대를 올려 다음 히트에서 재해석을
        // 강제한다. surfaces/roles 임계 블록 **종료 직후의 무락 지점**(아래 tombstones 리프
        // 락과 동일 위치 계열)에서 올린다 — 어떤 락도 쥐지 않아 락 순서 규율 무변경.
        self.caller_gen.fetch_add(1, Ordering::Relaxed);
        // ★W2a 해제 불변식: 역할이 명시적으로 (재)기동됐다 = 부활 의도. 묘비에서 제거해
        // 이후 이 역할의 비정상 종료는 다시 정상 부활 대상이 되게 한다("살아있는 역할=묘비 아님").
        // tombstones는 리프 락 — surfaces/roles 락 해제 후 획득(락 순서 무변경).
        if let Some(rr) = registered_role {
            self.tombstones.lock().unwrap().remove(&rr);
            // ★W2/P1-2: master 역할로 (재)기동되면 master_claimed_at 스탬프 — 부활 master 가 approval.sign
            //   동결(master_unstable 거부) 상태로 깨어나 자율주행 게이트가 마비되던 결함 해소. claim_role
            //   경로(handlers.rs)의 승계 스탬프와 동일 의미(새 보유자=쿨다운 시작). tombstones 와 동일 리프 락.
            if rr == "master" {
                *self.master_claimed_at.lock().unwrap() = Some(now_epoch());
            }
            if governed_slot.is_none() {
                if let Err(error) = crate::governance::try_persist_topology(self) {
                    surface.record_create_notice(format!("cysd: topology save failed for role {rr:?}: {error}"));
                }
            }
        }
        // ★(0.14.53 · U229 · 시험 전용 · 계약 C-1/C-2 의 O-1) 발행 **앞**에서 약참조로 등재한다 — 이 순서가
        //   `등재부 ⊇ 버스 created 집합`을 보장하고, 그래서 끝정리가 맵에서 이미 빠진 좌석에도 닿는다.
        //   `Weak` 이므로 좌석 수명에 영향이 없다. 비시험 빌드에는 이 블록이 **존재하지 않는다**.
        #[cfg(test)]
        {
            self.test_created
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Arc::downgrade(&surface));
        }
        self.bus.publish(
            "surface.created",
            "surface",
            Some(id),
            json!({"surface_ref": cys::surface_ref(id), "pid": pid, "cwd": surface.cwd,
                   "cmd": surface.cmd, "role": role}),
        );

        // Reader thread: PTY output → vt100 parser + scrollback + attach broadcast + health rules.
        let daemon = Arc::clone(self);
        let surf = Arc::clone(&surface);
        let reader_writer_stop = Arc::clone(&writer_stop);
        #[cfg(windows)]
        let (drain_tx, drain_rx) = std::sync::mpsc::channel();
        let debug = cys::env_compat("CYS_DEBUG")
            .map(|v| v == "1")
            .unwrap_or(false);
        std::thread::spawn(move || {
            #[cfg(test)]
            let _receipt = ReaderReceiptOnExit(&surf); // first local = last one dropped
            #[cfg(all(test, windows))]
            let _return_stamp = surf.push4.as_deref().map(crate::conpty_exit::measure::ReaderReturn);
            #[cfg(all(test, windows))]
            let _eof_reader = surf.channel_eof.as_deref().map(channel_eof_trace::Reader);
            let mut reader = reader;
            let mut buf = [0u8; 16 * 1024];
            // DSR 질의가 청크 경계에 걸려도 감지되도록 직전 꼬리 3바이트를 이어붙인다
            #[cfg(test)]
            let _reader_liveness = crate::agent_queue_tests::WinDiagReader::new(&surf.inject_track.win_diag);
            let mut dsr_tail: Vec<u8> = Vec::new();
            if debug {
                eprintln!(
                    "[debug] reader thread started for surface {} (pid {})",
                    surf.id, surf.pid
                );
            }
            loop {
                #[cfg(all(test, windows))]
                if let Some(t) = &surf.channel_eof { t.read_started(); }
                #[cfg(all(test, windows))]
                if let Some(t) = &surf.push4 { t.mark(&t.e.read); }
                match std::io::Read::read(&mut reader, &mut buf) {
                    Ok(0) => {
                        #[cfg(all(test, windows))]
                        if let Some(t) = &surf.push4 { t.mark(&t.e.eof); }
                        #[cfg(windows)]
                        let _ = drain_tx.send(());
                        #[cfg(all(test, windows))]
                        if let Some(t) = &surf.channel_eof { t.eof(); }
                        if debug {
                            eprintln!("[debug] surface {} reader EOF", surf.id);
                        }
                        break;
                    }
                    Err(e) => {
                        #[cfg(all(test, windows))]
                        if let Some(t) = &surf.push4 {
                            t.e.os_error.store(e.raw_os_error().unwrap_or(-1) as u64, Ordering::Relaxed);
                            t.mark(&t.e.error);
                        }
                        // This is the only output handle. Even a non-EOF failure
                        // must release it before a console flush can wait on us.
                        #[cfg(windows)]
                        drop(reader);
                        #[cfg(windows)]
                        if e.kind() == std::io::ErrorKind::BrokenPipe {
                            let _ = drain_tx.send(());
                        }
                        #[cfg(all(test, windows))]
                        if let Some(t) = &surf.channel_eof { t.read_error(&e); }
                        if debug {
                            eprintln!("[debug] surface {} reader error: {e}", surf.id);
                        }
                        break;
                    }
                    Ok(n) => {
                        #[cfg(all(test, windows))]
                        if let Some(t) = &surf.channel_eof { t.data_returned(); }
                        if debug {
                            eprintln!("[debug] surface {} read {n} bytes", surf.id);
                        }
                        let chunk = &buf[..n];
                        #[cfg(test)]
                        crate::handlers::why37::output(chunk, surf.output_gen.load(Ordering::Acquire));
                        surf.clear_floor.first_call.invalidate();
                        // ★(0.14.31 · H-1 · 리뷰 R1) 출력 세대 **홀수** = 발행 시작. 스탬프(`last_output`)는
                        //   파서 반영·스크롤백 ingest 보다 **앞**에 찍는다 — `surface.read_text` 는 스냅샷 뒤에
                        //   스탬프를 읽고 세대가 이 창과 겹치면 관측을 버리므로, 스냅샷에 보이는 바이트는
                        //   전부 그 스탬프 이전에 도착한 것이다(화면·quiet 한 관측). 발행 끝(짝수)은 아래
                        //   `ingest_output` 뒤에서 올린다. 사람 입력·주입 자체는 여기 오지 않지만 그 **PTY
                        //   에코**는 출력이라 스탬프를 움직인다(보수 방향 — 주입 직후 밸브가 더 기다린다).
                        surf.output_gen.fetch_add(1, Ordering::AcqRel);
                        *surf.last_output.lock().unwrap() = Instant::now();
                        // DSR cursor-position query: a real terminal must answer, or
                        // ConPTY(Windows)가 응답을 기다리며 입출력 펌프를 멈춘다.
                        // ★G5-④: 경계 분할 carry + 질의 '수' 계상은 순수 함수 단일 정의처
                        // (count_dsr_queries — 다중 질의 각각 응답·carry 의미 봉인 테스트 대상).
                        let (dsr_count, new_tail) = count_dsr_queries(&dsr_tail, chunk);
                        // Ghost g2: record the program's queries and reporting modes BEFORE the attach broadcast below, so a viewer's
                        //   reply can never arrive ahead of the record that admits it.
                        surf.terminal_queries
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .note_output(chunk, Instant::now());
                        // attach 브로드캐스트 페이로드는 락 '밖'에서 복사한다 — send 자체는 아래
                        // 불변식상 parser 락 안이어야 하지만, chunk 복사(최대 16KB)까지 락 안에서
                        // 하면 대량출력 시 락 보유 시간이 memcpy만큼 늘어 read-screen·status·attach의
                        // .screen() 접근을 불필요하게 블록한다. 복사를 앞당겨 락 임계영역은 send만 남긴다.
                        let attach_payload = chunk.to_vec();
                        // 파서 반영(process)과 attach 브로드캐스트(out_tx.send)를 같은 parser 락
                        // 임계영역에 묶는다 — run_attach가 parser 락 아래에서 구독+스냅샷을 뜨므로,
                        // 이 둘이 분리되면(과거 버그) process 이후·send 이전에 구독한 attach가
                        // 같은 청크를 스냅샷과 live로 중복 수신한다. 락이 process↔send를 직렬화해야
                        // run_attach 주석의 불변식(중복 배달 창 봉쇄)이 실제로 성립한다.
                        // DSR 커서 위치도 같은 락 아래에서 읽어(재진입 락 회피) 일관성을 유지한다.
                        // (test-only U4-3 timing: lock wait + critical section, recorded after the lock is released.)
                        #[cfg(test)]
                        let bench_t0 = std::time::Instant::now();
                        #[cfg(test)]
                        let mut bench_t = (bench_t0, bench_t0);
                        #[cfg(test)]
                        let mut bench_c: (Option<std::time::Duration>, Option<std::time::Duration>) = (None, None);
                        let dsr_resp = {
                            // poison된 락도 복구 — 단일 패닉이 데몬 전체를 마비시키지 않게 한다.
                            let mut parser = surf.parser.lock().unwrap_or_else(|e| e.into_inner());
                            #[cfg(test)]
                            {
                                bench_t.0 = std::time::Instant::now();
                                bench_c.0 = crate::activity::bench::thread_cpu_if_on();
                            }
                            // (W4) vt100 0.15.2(row.rs:89 clear_wide 등) 내부 인덱스 패닉을 격리한다:
                            // 패닉 시 그 청크 파싱만 포기하고 파서를 fresh로 재초기화(rows/cols 보존)한다.
                            // reader 스레드는 죽지 않고, 아래 out_tx.send(원시 바이트 broadcast)와
                            // 후속 ingest 경로는 계속 태워 PTY 배수를 절대 멈추지 않는다.
                            let (resp, panicked) =
                                process_chunk_isolated(&mut parser, chunk, dsr_count);
                            if panicked {
                                // F-01: a replaced parser is a new view even at the same size.
                                crate::activity::bump_view(&surf);
                                // 재발 관측: surface별·데몬 전체 카운터 + 마지막 발생 시각(status 노출).
                                surf.parser_panics.fetch_add(1, Ordering::Relaxed);
                                *surf.last_parser_panic.lock().unwrap() = Some(now_epoch());
                                daemon.parser_panics_total.fetch_add(1, Ordering::Relaxed);
                                eprintln!(
                                    "[cysd] surface {} vt100 파서 패닉 격리 — 청크 {} 바이트 파싱 포기, \
                                     파서 재초기화(화면 스냅샷 소실). PTY 배수는 계속.",
                                    surf.id,
                                    chunk.len()
                                );
                            }
                            // (W4 · D5) alt_screen 관측 — 파서 락 임계영역 안에서 스냅샷을 떠
                            // 청크 반영과 원자 정합. 패닉 재초기화 경로도 fresh 파서의 false 를
                            // 그대로 반영한다(별도 분기 불요 — 화면 스냅샷 소실과 동일 의미론).
                            // ★(0.14.42 · 설계 C D5′) 괄호 붙여넣기 모드(2004)도 같은 자리·같은 규칙.
                            mirror_screen_modes(&surf, parser.screen());
                            // 원시 바이트 broadcast는 파서 반영·패닉 여부와 무관하게 항상 수행한다.
                            // (파서 락 임계영역 내 send — run_attach 구독/스냅샷과의 직렬화 불변식 유지.)
                            let _ = surf.out_tx.send(attach_payload);
                            #[cfg(test)]
                            {
                                bench_c.1 = crate::activity::bench::thread_cpu_if_on();
                                bench_t.1 = std::time::Instant::now();
                            }
                            resp
                        };
                        #[cfg(test)]
                        crate::activity::bench::reader(
                            surf.id,
                            bench_t0,
                            bench_t.0,
                            bench_t.1,
                            bench_c.0.zip(bench_c.1).map(|(c0, c1)| c1.saturating_sub(c0)),
                        );
                        if let Some(resp) = dsr_resp {
                            #[cfg(test)]
                            surf.inject_track.win_diag.record(|| format!("DSR producer bytes={:?} input={} output={} wrote={}", resp.as_bytes(), surf.input_gen.load(Ordering::Acquire), surf.output_gen.load(Ordering::Acquire), surf.inject_track.wrote()));
                            // ★G5-④ 락 범위 검증 완료(W5-A 확정 결정의 선행 조건): 이 송신은
                            // 위 parser 락 블록이 닫힌 '뒤'다 — 유계 대기(250ms)가 블록하는 것은
                            // reader 스레드 자신뿐이며 read-screen/status/attach(parser 락
                            // 소비자)는 정지하지 않는다. 종전 try_send 는 채널(128) 포화 시
                            // 응답을 조용히 버려 '고부하에서만 ConPTY 스톨'을 만들었다.
                            if send_write_req_bounded(
                                &surf.write_tx,
                                WriteReq::TerminalReply(TerminalReply(resp.into_bytes())),
                                DSR_SEND_DEADLINE,
                            ) {
                                if debug {
                                    eprintln!(
                                        "[debug] surface {} answered DSR x{dsr_count}",
                                        surf.id
                                    );
                                }
                            } else {
                                // 드롭 침묵 금지 — 카운터 + loud 로그(발생률 관측 후 격상 판단 재료).
                                let dropped =
                                    surf.dsr_dropped.fetch_add(1, Ordering::Relaxed) + 1;
                                eprintln!(
                                    "[cysd] surface {} DSR 응답 드롭 — write 채널 포화 {}ms 지속 \
                                     (누적 {dropped}회). PTY 배수는 계속.",
                                    surf.id,
                                    DSR_SEND_DEADLINE.as_millis()
                                );
                            }
                        }
                        dsr_tail = new_tail;
                        // (스탬프는 청크 처리 **머리**로 이사했다 — 위 output_gen 주석 · 리뷰 R1.)
                        surf.idle_notified.store(false, Ordering::Relaxed);
                        // (B2-c) OSC 9/99/777 알림 스캔 — strip 전 raw chunk 사용. parser 락
                        // 임계영역(위 :876-902) 밖이라 attach 중복배달 불변식과 직교한다.
                        {
                            let mut carry = surf.osc_carry.lock().unwrap();
                            carry.extend_from_slice(chunk);
                            // 미완성 OSC가 무한 성장하는 경로 차단(128KiB 초과 폐기)
                            if carry.len() > 128 * 1024 {
                                carry.clear();
                            }
                            let extracted = drain_complete_osc(&mut carry);
                            drop(carry);
                            for (mut title, body) in extracted {
                                if title.is_empty() {
                                    title = surf.title.lock().unwrap().clone(); // cmux 폴백
                                }
                                // 억제 게이트: 직전 1.5s 내 주입(에코)이 있으면 폐기(cmux suppressesRaw 대응)
                                let recently_injected = surf
                                    .last_injected
                                    .lock()
                                    .unwrap()
                                    .map(|t| t.elapsed().as_millis() < 1500)
                                    .unwrap_or(false);
                                if recently_injected {
                                    continue;
                                }
                                daemon.bus.publish(
                                    "osc.notify",
                                    "notify",
                                    Some(surf.id),
                                    json!({"surface_ref": cys::surface_ref(surf.id), "title": title, "body": body}),
                                );
                            }
                        }
                        daemon.ingest_output(&surf, chunk);
                        // ★(리뷰 R1) 출력 세대 **짝수** = 이 청크의 발행(파서·스크롤백) 끝.
                        surf.output_gen.fetch_add(1, Ordering::AcqRel);
                    }
                }
            }
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.loop_end); }
            surf.exited.store(true, Ordering::Relaxed);
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.flag); }
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.channel_eof { t.published(); }
            // 종료 시각 stamp — watchdog reap_exited_surfaces가 grace 경과를 이 시점 기준으로 잰다.
            *surf.exited_at.lock().unwrap() = Some(Instant::now());
            // writer 스레드 종료 신호 — 자력 종료(셸 EOF)는 close_surface를 거치지 않아
            // write_tx가 맵 속 Arc에 영구 잔존하므로, 여기서 stop을 세워 recv_timeout 루프가
            // 좀비 writer 스레드와 PTY writer fd를 회수하게 한다 (24/365 데몬 fd 누수 차단).
            reader_writer_stop.store(true, Ordering::Relaxed);
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.stop_writer); }
            // 좀비 회수: 자력 종료(셸 exit)는 close_surface를 거치지 않으므로 여기서 reap.
            // EOF 시점엔 거의 항상 이미 종료 — 즉시 회수, 아니면 1초 후 한 번 더.
            {
                let mut child = surf.child.lock().unwrap();
                if child.try_wait().ok().flatten().is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(1000));
                    let _ = child.try_wait();
                }
            }
            // ★(0.14.31 · 성찰 Q7 · codex 설계 검토 #1) **역할 좌석의 자력 종료는 보존이다.** 이 역할은
            //   reap 뒤 phoenix 가 되살리고(묘비 없음), 데몬 재기동이었다면 같은 항목이 WAL → 복원 →
            //   rehome 으로 살아남았다. 종전에는 여기서 활성 큐를 폐기해 그 대칭이 깨졌다 — 그리고
            //   reap(close_surface) 만 고치면 이 EOF 경로가 먼저 비워 버려 보존할 것이 없다. 그래서
            //   여기서 `restored_queue` 로 park 한다(`queue.parked` · 폐기 아님). 역할 없는 좌석은
            //   돌아올 주소가 없으므로 종전대로 폐기한다(인계 중 항목은 남긴다 — 폐기 통지 뒤 주입 금지).
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.checked); t.mark(&t.e.settle); }
            match crate::governance::park_active_to_restored(&daemon, &surf, "process_exited") {
                Some(n) => {
                    if n > 0 {
                        daemon.persist_queue_state();
                    }
                }
                None => {
                    #[cfg(all(test, windows))]
                    if let Some(t) = &surf.push4 { t.mark(&t.e.queue_draining); }
                    let dropped: Vec<QueueEntry> =
                        crate::governance::drain_departing_active(&surf);
                    #[cfg(all(test, windows))]
                    if let Some(t) = &surf.push4 { t.mark(&t.e.queue_drained); }
                    if !dropped.is_empty() {
                        // ★(0.14.31 · 리뷰 R2 · claude minor) 원장 묘비 먼저(최선 노력 · 배치).
                        if crate::governance::record_active_drain(
                            &daemon,
                            surf.id,
                            &dropped,
                            "process_exited",
                        ) {
                            daemon.bus.publish(
                                "queue.dropped",
                                "queue",
                                Some(surf.id),
                                queue_dropped_payload("process_exited", &dropped, None),
                            );
                        } else {
                            crate::governance::keep_unsaved_drop(&daemon, surf.id, &dropped);
                        }
                    }
                }
            }
            // ★(0.14.31 · WP-5 M) 만료 큐 drain — "삭제 없음" 약속은 **원장 기록**으로 정의한다:
            //   항목마다 원장에 `expired` 사유 레코드를 남긴 뒤 폐기(queue.dropped reason "expired").
            crate::governance::discard_expired_queue(&daemon, &surf, "expired");
            // ★(0.14.31 · 리뷰 R1 · codex blocking) 묘비 실패분은 데몬 보존소로 — 이 좌석은 곧
            //   reap(close_surface)으로 맵에서 빠지고, 그때 이 큐는 어디에서도 도달할 수 없다.
            if crate::governance::park_expired_to_restored(&daemon, &surf) > 0 {
                daemon.persist_queue_state();
            }
            // ★B3 #19: 자력 종료(셸 EOF)한 좌석이 **역할을 쥐고 있었다는 사실**을 이 시점에
            //   싣는다(additive — 기존 키 불변). 종전 페이로드에는 role 이 없어 "어느 역할
            //   좌석이 죽었나" 를 여기서 알 수 없었고, 그 사실은 **60초 뒤** reap 의
            //   `surface.reaped`(role 포함)에서야 처음 등장했다 — `CYS_REAP_EXITED=0` 이면
            //   영영 오지 않는다. 역할 반납 자체는 reap→close_surface 가 이미 하므로(grace 는
            //   크래시 포렌식·노드복구 창) 여기서 roles 맵을 건드리지 않는다 — 이 수정은
            //   **경고(관측)** 층이다.
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.settled); }
            let exited_role = surf.role.lock().unwrap().clone();
            let exited_agent = surf
                .agent_meta
                .lock()
                .unwrap()
                .as_ref()
                .map(|(name, _)| name.clone());
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.publish); }
            daemon.bus.publish(
                "surface.exited",
                "surface",
                Some(surf.id),
                surface_exited_payload(surf.id, exited_role, exited_agent),
            );
            #[cfg(all(test, windows))]
            if let Some(t) = &surf.push4 { t.mark(&t.e.published); }
            #[cfg(test)]
            {
                // Notify only after this reader has relinquished its daemon ownership.
                drop(daemon);
                let mut completion = surf.p1_e0_reader_completion.lock().unwrap_or_else(|e| e.into_inner());
                completion.0 = true;
                for sender in completion.1.drain(..) {
                    let _ = sender.send(());
                }
            }
        });

        #[cfg(windows)]
        if let Some(pending) = pending_exit {
            pending.start(&surface, drain_rx);
        }
        Ok(surface)
    }

    /// Append stripped output to the scrollback line buffer and run health rules.
    /// 청크 경계 안전: 미완성 ESC 시퀀스·UTF-8 멀티바이트 꼬리는 다음 청크와 합쳐 처리한다
    /// (경계에서 한글 파괴·escape 잔재 혼입 차단).
    fn ingest_output(&self, surface: &Surface, chunk: &[u8]) {
        // ★(0.14.45 · 성찰 2회차 M1) 반향 제외 창 — 청크 도착마다 한 번 묻는다(창의 끝은 '되돌린 뒤 바닥 3초 · 그 뒤 재방송 + 1초' 라 도착 시각이 재료다).
        //   참이면 이 청크의 완성 줄은 재방송이다 — 아래에서 줄 번호 구간을 기억해 wait_for·델타 read 가 건너뛴다. leaf 락 · 다른 락 없이.
        let echo = crate::repaint::echo_note_output(surface, Instant::now());
        let mut st = surface.ingest.lock().unwrap();
        st.carry.extend_from_slice(chunk);
        let mut cut = st.carry.len();
        // 마지막 ESC가 미완성 시퀀스면 그 지점부터 보류 (128바이트 초과 보류는 포기 — 영구 정체 방지)
        if let Some(esc) = st.carry.iter().rposition(|&b| b == 0x1b) {
            let tail = &st.carry[esc..];
            if tail.len() < 128 && ansi_incomplete(tail) {
                cut = esc;
            }
        }
        // UTF-8 미완성 꼬리 보류 (진짜 손상 바이트는 lossy로 흘려보낸다 — 보류하면 영구 정체)
        cut = match std::str::from_utf8(&st.carry[..cut]) {
            Ok(_) => cut,
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => cut,
        };
        if cut == 0 {
            return;
        }
        // strip을 carry 슬라이스에서 직접 수행한 뒤 그 구간을 버린다 — 중간 `drained` Vec
        // 할당(청크당 최대 cut바이트)을 제거한다. drain(..cut)은 반환 이터레이터 drop 시
        // 해당 구간을 삭제하므로 collect 없이도 carry가 동일하게 전진한다(산출 불변).
        let stripped = strip_ansi_escapes::strip(&st.carry[..cut]);
        st.carry.drain(..cut);
        let text = String::from_utf8_lossy(&stripped);
        let mut completed: Vec<String> = Vec::new();
        for ch in text.chars() {
            if st.pending_cr {
                st.pending_cr = false;
                if ch == '\n' {
                    // CRLF — 일반 줄바꿈
                    completed.push(std::mem::take(&mut st.partial));
                    continue;
                }
                // 단독 \r = 캐리지 리턴 덮어쓰기 — 직전 내용을 대체 (concat·무한 성장 차단)
                st.partial.clear();
            }
            match ch {
                '\n' => completed.push(std::mem::take(&mut st.partial)),
                '\r' => st.pending_cr = true,
                _ => {
                    // \n 없는 스트림의 메모리 무한 성장 방지 상한
                    if st.partial.len() < 8192 {
                        st.partial.push(ch);
                    }
                }
            }
        }
        drop(st);
        if !completed.is_empty() {
            let mut sb = surface.scrollback.lock().unwrap_or_else(|e| e.into_inner());
            for line in &completed {
                if sb.len() >= SCROLLBACK_LINES {
                    sb.pop_front();
                }
                sb.push_back(line.clone());
            }
            // T3-14 단조 라인 커서 — scrollback FIFO 퇴출과 무관하게 누적.
            // ★레이스 차단: line_count 증가를 scrollback 락 임계영역 안에서 수행한다.
            // 델타 read/wait_for(handlers.rs·main.rs)는 scrollback 락을 잡은 채 line_count를
            // 읽으므로, push(N)과 fetch_add(N)이 분리되면 '증가 전 total + push 후 sb.len()'을
            // 관측하는 인터리빙으로 oldest가 N 작아져 skip이 N 과도해지고 최신 N라인을 건너뛴다.
            // 둘을 같은 락 아래로 묶어 reader가 (sb.len, line_count)를 항상 일관되게 본다.
            let before = surface
                .line_count
                .fetch_add(completed.len() as u64, Ordering::Relaxed);
            // ★(M1-a) 반향 창 안의 완성 줄은 번호 구간으로 기억한다 — 같은 scrollback 락 아래라 wait_for·델타 read(락 안에서 구간을 읽는다)가
            //   '줄은 보이는데 구간은 아직' 인 틈을 보지 않는다. 락 순서: scrollback → repaint_echo(leaf).
            if echo {
                let total = before + completed.len() as u64;
                crate::repaint::echo_record_lines(surface, before, total, total.saturating_sub(sb.len() as u64));
            }
            drop(sb);
            self.persist_for_recall(surface, &completed);
            self.run_health_rules(surface, &completed);
        }
    }

    /// ★(0.14.45 · F2-A2) 다시 그리기 요청의 반향 제외 창 안인가 — 창 안이면 건강 룰·회상 색인을 건너뛴다(사유는
    /// `Surface::repaint_echo` doc). 창이 지났으면 지워 둔다(이후 락 1회 비용 0).
    pub(crate) fn repaint_echo_active(surface: &Surface) -> bool {
        crate::repaint::echo_active(surface)
    }

    /// FTS 영속: 의미 있는 라인만 (3자 미만·연속 중복 스킵 — TUI 리드로우 노이즈 억제).
    /// ★(0.14.45 · F2-A2) 다시 그리기 요청의 반향 창 안이면 색인하지 않는다(재방송 줄의 중복 색인 차단).
    fn persist_for_recall(&self, surface: &Surface, lines: &[String]) {
        if Self::repaint_echo_active(surface) {
            return;
        }
        let role = surface.role.lock().unwrap().clone();
        let title = surface.title.lock().unwrap().clone();
        let mut last = surface.last_recall_line.lock().unwrap();
        let tx = self.recall_tx.lock().unwrap();
        for line in lines {
            let trimmed = line.trim();
            if trimmed.chars().count() < 3 || trimmed == last.as_str() {
                continue;
            }
            *last = trimmed.to_string();
            let _ = tx.send(crate::recall::LineRecord {
                ts: now_epoch(),
                surface_id: surface.id,
                role: role.clone(),
                title: title.clone(),
                line: trimmed.to_string(),
            });
        }
    }

    /// 오너 완화책 ①: scrollback 패턴 룰 — 매칭 시 health.alert를 push한다 (폴링 불필요).
    /// T4-17: 에코 제외(주입 직후 2초 라인은 매칭 제외 — 주입 문자열 에코로 인한
    /// 자기/타기 DoS 차단) + 조치 바인딩(60초 창 연속 매칭 게이트 통과 시에만 발동).
    fn run_health_rules(&self, surface: &Surface, lines: &[String]) {
        let surface_id = surface.id;
        // 에코 제외: 직전 원격 주입 후 2초 내 도착한 라인 배치는 룰 평가에서 제외
        if let Some(t) = *surface.last_injected.lock().unwrap() {
            if t.elapsed().as_secs() < 2 {
                return;
            }
        }
        // ★(0.14.45 · F2-A2) 다시 그리기 요청(크기 흔들기)의 반향 창 — 다시 그려진 화면은 옛 줄의 재방송이라 룰을 타지 않는다
        //   (옛 "rate limit"·"Error" 줄이 경보·조치 바인딩을 다시 당기는 폭주 ① 차단). 창 = 흔들기 시작 ~ 되돌린 뒤 최소 3초 · 재방송이 이어지면 마지막 출력 + 1초(상한 60초).
        if Self::repaint_echo_active(surface) {
            return;
        }
        let rules = self.health_rules.lock().unwrap();
        for line in lines {
            for rule in rules.iter() {
                // ★T2: is_match → find. 매칭 **구간**을 알아야 ⓐ 마스킹·ⓑ 인용/서술 판정이 가능하다.
                // (find는 is_match와 같은 1-pass — `for line × for rule` 핫패스 비용 동등.)
                if let Some(m) = rule.regex.find(line) {
                    // ⓑ 수신 격리 — "경보를 논하는 라인"은 경보가 아니다(자기증폭 차단).
                    // 룰 이름 표식은 `rules`를 직접 훑는다(핫패스 할당 0 — 매칭 시에만 실행).
                    let discourse = alert_discourse_reason(line, m.start(), m.end(), &rules);
                    if let Some(reason) = discourse {
                        // 관측 가능성 유지: 억제 사실만 남기고(원문·트리거 미포함) 발화는 하지 않는다.
                        let mut sup = self.health_suppressed.lock().unwrap();
                        *sup.entry((rule.name.clone(), reason)).or_insert(0) += 1;
                        drop(sup);
                        // ★T3-G2: 억제의 사정거리는 **발신(경보)** 까지다. 여기서 통째로 `continue`
                        // 하면 아래 `recent_health` 인터록 기록까지 함께 사라지는데, 그것은
                        // governance::check_agent_death 의 auth 무한 재기동 차단(auth_blocked)이
                        // 보는 **유일한** 근거다(governance.rs `auth_blocked` 참조). 한국어 문맥이
                        // 붙은 진짜 401 라인이 narration-prose 로 분류되는 순간 차단 장치가 통째로
                        // 죽는다 = 401 상대 무한 재기동. 그래서 클래스를 둘로 가른다:
                        //   · 기계 에코(alert-machinery-token) = **우리 경보의 반사**. 새 정보량 0이고
                        //     인터록 창만 갱신해 자기지속 상태를 만든다 → 완전 폐기(종전대로).
                        //   · 산문 계열(narration-prose·quoted-mention·rule-name-mention) = 진짜일
                        //     **수** 있다(현지화 CLI·구조화 로그·에러코드 문자열이 룰 이름과 동형).
                        //     → 경보는 계속 억제하되 인터록에는 남긴다.
                        // 비대칭의 근거: 놓치면 무한 재기동(시스템 사망), 헛치면 재기동 보류 1건
                        // (master 개입 1회). 안전한 쪽으로 기운다.
                        if is_alert_echo_reason(reason) {
                            continue;
                        }
                    }
                    // ⓐ 발신 봉인 — 이 문자열만 데몬 밖으로 나간다(원문 트리거 유출 0).
                    // review 1 F3: the known secret shapes (channels::redact) go first, before the rules' own masking and the cut
                    // at 200 characters; e-mail addresses are not among them
                    let safe_line = mask_health_line(&crate::channels::redact(line).0, &rules);
                    let key = (surface_id, rule.name.clone());
                    // status 보드용 최근 alert 링 + ★auth 인터록 원장 (디바운스와 무관하게 기록, cap 50)
                    {
                        let mut recent = self.recent_health.lock().unwrap();
                        if recent.len() >= HEALTH_RING_CAP {
                            // ★T3-G2: 자리가 없으면 **담화(억제) 항목을 먼저** 밀어낸다.
                            // 링이 인터록의 근거 원장이기도 하므로, 경보를 논하는 수다가 진짜 경보
                            // 기록을 창 밖으로 밀어내면 auth 무한 재기동 차단이 근거를 잃는다.
                            // (담화 항목을 남기는 것보다 진짜 항목을 남기는 쪽이 항상 안전하다.)
                            let victim = recent
                                .iter()
                                .position(|e| !e["discourse"].is_null())
                                .unwrap_or(0);
                            recent.remove(victim);
                        }
                        recent.push_back(json!({
                            "ts": now_epoch(), "surface_id": surface_id,
                            "rule": rule.name, "line": safe_line,
                            "evidence_kind": "terminal_pattern", "source": "pty_scrollback", "masked": true,
                            // 담화로 분류돼 **경보는 억제**된 항목임을 정직하게 표시한다.
                            // status 보드가 "경보"와 "인터록만"을 구분해 보일 수 있게 하는 유일한 필드.
                            "discourse": discourse,
                        }));
                    }
                    if discourse.is_some() {
                        // 발신 억제 유지 — 이벤트·조치 바인딩 없음(자기증폭 경로 원천 차단).
                        continue;
                    }
                    let mut debounce = self.health_debounce.lock().unwrap();
                    let fire = match debounce.get(&key) {
                        Some(t) => t.elapsed().as_secs() >= 30,
                        None => true,
                    };
                    if fire {
                        debounce.insert(key.clone(), Instant::now());
                        drop(debounce);
                        self.bus.publish(
                            "health.alert",
                            "health",
                            Some(surface_id),
                            json!({"rule": rule.name, "line": safe_line, "masked": true,
                                   "evidence_kind": "terminal_pattern", "source": "pty_scrollback",
                                   "surface_id": surface_id, "observed_at": now_epoch()}),
                        );
                    }
                    // T4-17 조치 바인딩 — 60초 창 내 threshold회 이상 매칭 시에만 발동
                    if let Some(action) = &rule.action {
                        let now = now_epoch();
                        let count = {
                            let mut hits = self.health_hits.lock().unwrap();
                            let v = hits.entry(key).or_default();
                            v.push(now);
                            v.retain(|t| now - t <= 60.0);
                            v.len() as u32
                        };
                        if count >= rule.threshold && action == "pause-queue" {
                            *surface.queue_paused_until.lock().unwrap() = Some(
                                Instant::now() + std::time::Duration::from_secs(rule.pause_secs),
                            );
                            // ★(0.14.31 · 성찰 Q2) 전이 순간의 **미확정 예약을 끊는다** — 그러지
                            //   않으면 헬스가 "이 좌석은 지금 위험하다" 고 판단한 바로 그 순간
                            //   결판을 기다리던 배달이 그대로 나간다(리더 스레드가 세운 pause 는
                            //   판정 **이후**라 그 배달을 못 막는다 · 성찰 Q2 사슬).
                            //   `queue_paused_until` 락은 위 줄에서 이미 놓았다(락 순서 규약).
                            let still = surface.cancel_inject_reservation_locked();
                            if still > 0 {
                                self.bus.publish(
                                    "queue.inject_uncancellable",
                                    "queue",
                                    Some(surface_id),
                                    json!({"reason": "health_pause_queue", "rule": rule.name,
                                           "entries": still,
                                           "hint": "pause 전이 시점에 writer 가 이미 쓰기로 확정한 \
                                                    배달이 있다 — 그 항목은 나간다(다음 배달부터 정지)"}),
                                );
                            }
                            self.bus.publish(
                                "health.action",
                                "health",
                                Some(surface_id),
                                json!({"rule": rule.name, "action": "pause-queue",
                                       "pause_secs": rule.pause_secs, "matches_in_window": count}),
                            );
                        }
                    }
                }
            }
        }
    }

    /// ★(0.14.31 · 성찰 Q2) **미확정 인계 일괄 취소** — pause 전이가 부른다. 반환 = 취소하지
    /// **못한**(= writer 가 이미 쓰기로 확정한) 좌석 수.
    ///
    /// pause 의 계약은 "응답을 손에 쥔 뒤 큐 주입 0" 이다. 그런데 pause 시점에 이미 인계돼
    /// 결판을 기다리는 예약이 있으면, 그 좌석은 pause 와 무관하게 쓴다(가드의 축은 writer 가
    /// **첫 바이트 앞에서** 보는 것이고, 그때 pause 를 보게 하는 것이 안전 탐침의 ⓐ축이지만
    /// writer 가 이미 `CLAIMED` 를 공개한 뒤라면 그 결정은 되돌릴 수 없다 — 수확된 배달은 반드시
    /// 쓰인다는 계약 때문이다). 그래서 전이 순간에 **아직 확정되지 않은** 예약을 능동으로 끊는다.
    ///
    /// 락 규약: `surfaces` → 좌석별 `pending_queue`(전역 순서 그대로). 호출자는 `queue_paused_until`
    /// 같은 리프 락을 **쥐지 않은 채** 불러야 한다(쥔 채 부르면 배달 임계영역과 AB-BA 다 ·
    /// codex 설계 검토 #1).
    ///
    /// 【남는 창 — 정직】 이미 `CLAIMED`/`ACKED` 인 쓰기는 끊지 못한다. 그 좌석 수를 돌려주므로
    /// 호출자는 "완전히 0 이 아니다" 를 말할 수 있다. 진짜 fence(본문+CR 완료 대기)는 writer 층의
    /// 별도 추적이 필요하다(백로그 · codex 설계 검토 #4).
    /// ★(0.14.31 · 성찰 Q2) kill-switch **전이의 유일한 진입점** — 플래그를 세우고, 켜는 방향이면
    /// 그 순간의 미확정 인계를 끊는다. 반환 = 끊지 못한(이미 쓰기로 확정된) 좌석 수(끄는 방향은 0).
    /// `handlers::system.pause` 가 `paused.store(true)` 대신 이것을 불러야 pause 응답을 손에 쥔
    /// 뒤의 주입 0 이 성립한다(store 만 하면 결판 대기 중인 배달이 그대로 나간다). 영속
    /// (`persist_pause`)은 종전대로 호출자 책임이다(이 함수는 I/O 를 하지 않는다).
    pub fn set_paused(&self, on: bool) -> usize {
        if !on && self.stopping.load(Ordering::SeqCst) { return 0; } // Z2: a late resume opens no queue during the stop
        self.paused.store(on, Ordering::SeqCst);
        if on {
            self.cancel_unsettled_injects()
        } else {
            0
        }
    }

    pub fn cancel_unsettled_injects(&self) -> usize {
        let surfaces: Vec<Arc<Surface>> = self
            .surfaces
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        let mut still_writing = 0usize;
        for s in &surfaces {
            s.clear_floor.first_call.invalidate();
            // 예약 생성이 `pending_queue` 안이므로 같은 락 아래에서 취소해야 창이 없다.
            let _q = s.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
            if !s.cancel_inject_reservation().is_empty() {
                still_writing += 1;
            }
        }
        still_writing + crate::codex_channel::detached_launches(self, &surfaces)
    }

    /// T4-15 pause 상태 영속 — 데몬 재시작 후에도 kill-switch가 유지된다.
    /// ★(성찰 2회 · 2/3) **원자 교체**(`governance::write_json_atomic`: tmp 쓰기 → fsync → rename →
    ///   dir fsync). 종전 `fs::write` 는 truncate 후 쓰기라 그 사이 크래시가 빈 파일·부분 파일을
    ///   남겼고, 복원이 그것을 paused=false 로 접었다(fail-open). 이제 디스크에는 옛 완본 아니면 새
    ///   완본만 있다. 실패 방향: 쓰기 실패면 옛 완본이 남는다(stderr 1줄) — 재시작은 직전 상태를
    ///   복원한다(새 상태 소실은 있어도 손상은 없다). 직렬화: `pause_persist_lock`(tmp 이름 고정).
    pub fn persist_pause(&self) {
        let _serial = self.pause_persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        let dir = state_dir(&self.socket_path);
        let info = self.pause_info.lock().unwrap().clone();
        let v = match (
            self.paused.load(Ordering::Relaxed),
            info,
        ) {
            (true, Some(p)) => {
                // PauseInfo 의 결측 키 생략은 org.status·system.gate_check 와 같은 포맷이다.
                let mut v = json!(p);
                v["paused"] = json!(true);
                v
            }
            _ => json!({"paused": false}),
        };
        if let Err(e) = crate::governance::write_json_atomic(&dir, "autopilot.json", &v.to_string()) {
            eprintln!("[cysd] autopilot.json 영속 실패({e}) — 디스크에는 직전 완본이 남는다");
        }
    }

    pub fn get_surface(&self, id: u64) -> Option<Arc<Surface>> {
        self.surfaces.lock().unwrap().get(&id).cloned()
    }
}

/// PTY writer 전용 스레드의 수신 루프. surface별 writer를 단독 소유하고 WriteReq를
/// 순서대로 PTY에 쓴다. 다음 셋 중 하나면 종료(= writer drop → PTY writer fd 회수):
///   ① 모든 sender drop(Disconnected) — close_surface로 Arc<Surface> 제거
///   ② write 실패 — PTY 닫힘
///   ③ stop 신호 — 자력 종료(셸 EOF). reader 스레드가 EOF에서 이를 세운다.
/// ③이 없으면 자력 종료 surface의 write_tx가 맵 속 Arc에 영구 잔존해 recv()가 영영
/// 반환되지 않고 writer 스레드·PTY writer fd가 단조 누수된다(24/365 데몬의 fd 고갈).
/// recv_timeout 폴링은 stop을 주기적으로 관측하기 위한 것 — 평시 동작·순서는 불변이다.
/// clear_first 주입의 Ctrl-U 후 settle(ms) — TUI가 라인 정리를 반영할 짬. 기본 150
/// (기존 cys.rs --clear-first의 클라측 sleep 값 계승). CYS_CLEAR_SETTLE_MS로 조정.
pub(crate) fn clear_settle_ms() -> u64 {
    std::env::var("CYS_CLEAR_SETTLE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(150)
}

/// ★B2′(codex 감사 R1) 제출 CR 을 얼마나 더 재워야 하는가(순수) — Some(잔여 ms) / None=즉시.
///
/// 인자 `since_last_program` 은 **writer 가 실제로 프로그램 본문을 쓴 뒤 흐른 시간**이다
/// (핸들러가 enqueue 한 뒤 흐른 시간이 아니다 — 그 착각이 B2 의 적체 결함이었다).
/// None = 이 writer 가 아직 프로그램 본문을 쓴 적 없음 → 늦출 근거가 없다(즉시).
/// min_gap_ms = 0 = 기능 끔. 이 값은 **하한**이라 이미 지난 뒤면 손대지 않는다.
pub(crate) fn cr_gap_delay_ms(
    since_last_program: Option<std::time::Duration>,
    min_gap_ms: u64,
) -> Option<u64> {
    if min_gap_ms == 0 {
        return None;
    }
    let elapsed_ms = since_last_program?.as_millis();
    let gap = u128::from(min_gap_ms);
    (elapsed_ms < gap).then(|| (gap - elapsed_ms) as u64)
}

/// ★(0.14.42 · 설계 C D5′) 화면 모드 미러 — reader 가 **파서 락 임계영역 안**에서 청크 반영 직후 부른다.
/// `alt_screen`(W4 · D5)과 `bracketed_paste`(2004 · 직접 경로 울타리 판정) 두 원자를 같은 스냅샷에서 쓴다.
/// 패닉 재초기화 뒤에는 fresh 파서의 false 가 들어간다(울타리 판정은 원문 = 종전 쪽으로 접힌다).
pub(crate) fn mirror_screen_modes(surf: &Surface, screen: &vt100::Screen) {
    surf.alt_screen.store(screen.alternate_screen(), Ordering::Relaxed);
    surf.bracketed_paste.store(screen.bracketed_paste(), Ordering::Relaxed);
}

/// `WriteReq::Inject` 의 바이트 시퀀스 — (선정리 Ctrl-U → settle) → bracketed paste → cr_delay →
/// CR. 종전 arm 본문 그대로이며, 인계 가드(`InjectGuard`)를 arm 머리에 넣기 위해 함수로만 뺐다
/// (한 arm = 원자 · 다른 WriteReq 끼어듦 없음이라는 계약은 호출부가 그대로 지킨다).
struct EmergencySink<'a, W, F> {
    inner: &'a mut W,
    guard: &'a InjectGuard,
    receiver: F,
    accepted: bool,
    refused: bool,
    track: Option<&'a InjectTrack>,
    text: &'a str,
}
impl<W: Write, F: Fn() -> bool> Write for EmergencySink<'_, W, F> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if !self.accepted
            && (!self.guard.emergency_prepare(&self.receiver) || !self.guard.emergency_enter())
        {
            self.refused = true;
            #[cfg(test)]
            if let Some(t) = self.guard.why37.asked() {
                t.note("sink.refused", t.native_reached());
            }
            return Err(std::io::Error::other("emergency first-byte refusal"));
        }
        let result = self.inner.write(b);
        #[cfg(test)]
        if let Some(t) = self.guard.why37.asked().filter(|_| !self.accepted) {
            let answer = result.as_ref().map(|n| *n).map_err(|e| e.kind());
            if matches!(answer, Ok(n) if n > 0) {
                t.note("native", &format!("native_reached=yes accepted=yes answer={answer:?}"));
            } else {
                t.refuse("N", "native", &format!("native_reached=yes accepted=no answer={answer:?}"));
            }
        }
        if !self.accepted && result.as_ref().is_ok_and(|n| *n > 0) {
            self.accepted = true;
            if let Some(t) = self.track {
                t.note_body(self.text, None);
                t.begin();
            }
        }
        result
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn inject_write<W: Write>(
    writer: &mut W,
    text: &str,
    cr_delay_ms: u64,
    clear_first: bool,
    allowed: impl Fn() -> bool,
) -> std::io::Result<bool> {
    if !allowed() {
        return Ok(false);
    }
    if clear_first {
        // Ctrl-U(0x15) 선정리 → settle: 잔존 미제출 텍스트를 지우고 TUI가 처리할 짬을 준다.
        // paste·CR과 같은 arm에 묶여 다른 주입이 끼어들 수 없다(원자). 키 의미 게이트는
        // 호출자(send_text)가 agent 등록 pane으로 제한한다(TUI별 Ctrl-U 의미 상이).
        writer.write_all(b"\x15")?;
        writer.flush()?;
        std::thread::sleep(std::time::Duration::from_millis(clear_settle_ms()));
        if !allowed() {
            return Ok(false);
        }
    }
    // ★(0.14.42 · 설계 C D2) 백스톱 — Inject 생산자 전부(큐 다이제스트·clear_first·CEO·스케줄·채널·부트 통보·
    //   승계 고지 등)를 한 곳에서 덮는다. 본문 안 표지(`ESC[201~`·C1 형)와 끝 미완성 이스케이프가 봉투를 조기에
    //   닫아 뒤 글자가 키 입력(줄바꿈=제출 · ESC=취소)이 되던 결함을 막는다. 표지가 없고 끝이 완결인 본문은
    //   종전 `format!("\x1b[200~{text}\x1b[201~")` 과 **바이트가 같다**(`/clear` 포함 — 무clear 무변경).
    writer.write_all(cys::paste_fence::wrap(text).as_bytes())?;
    writer.flush()?;
    std::thread::sleep(std::time::Duration::from_millis(cr_delay_ms));
    if !allowed() {
        return Ok(false);
    }
    writer.write_all(b"\r")?;
    writer.flush()?;
    Ok(true)
}

/// (테스트 가시성) `delivery` 모듈의 race 봉쇄 실증이 이 루프를 직접 구동한다 —
/// "원장 기록이 PTY write 보다 앞선다"는 불변식은 **실제 writer 루프**로만 증명된다.
///
/// ★B2′ writer 로컬 상태 `last_program_write`: 이 루프가 **실제로** 프로그램 본문을 PTY 에
/// 쓴 마지막 시각. 최소 간격의 기준점은 반드시 이 값이어야 한다(핸들러의 enqueue 시각이
/// 기준이면 writer 적체 구간에서 간격이 0 으로 붕괴한다 — codex 감사 R1).
// 프로덕션 좌석은 표식판([`run_writer_loop_tracked`])을 쓴다 — 이 판은 검체(delivery race 실증·writer 누수 가드) 전용이다.
// `#[cfg(test)]` 가 아니라 allow 인 이유: 이 파일의 '프로덕션 영역' 소스 핀 앵커(첫 `#[cfg(test)]`)를 앞당기지 않는다.
#[allow(dead_code)]
pub(crate) fn run_writer_loop<W: Write>(
    writer: W,
    write_rx: std::sync::mpsc::Receiver<WriteReq>,
    stop: Arc<AtomicBool>,
) {
    run_writer_loop_tracked(writer, write_rx, stop, None)
}

/// [`run_writer_loop`] 에 Inject arm 진행 표식([`InjectTrack`])을 붙인 판 — 프로덕션 좌석이 쓴다. 표식은 arm 의
/// 첫 바이트 앞에서 세우고 마지막 바이트(CR) 뒤에 내린다(인계 가드가 포기한 요청은 세우지 않는다 = 한 바이트도 안 씀).
/// 바이트·순서·지연은 [`run_writer_loop`] 와 같다(표식은 원자·leaf 락 쓰기뿐).
pub(crate) fn run_writer_loop_tracked<W: Write, R: Into<crate::writer_gate::QueuedWrite>>(
    writer: W, write_rx: std::sync::mpsc::Receiver<R>, stop: Arc<AtomicBool>, track: Option<Arc<InjectTrack>>,
) {
    run_writer_with_limit(writer, write_rx, stop, track, &|| false)
}

fn run_writer_with_limit<W: Write, R: Into<crate::writer_gate::QueuedWrite>>(
    mut writer: W,
    write_rx: std::sync::mpsc::Receiver<R>,
    stop: Arc<AtomicBool>,
    track: Option<Arc<InjectTrack>>,
    limit_open: &dyn Fn() -> bool,
) {
    use std::sync::mpsc::RecvTimeoutError;
    let mut last_program_write: Option<std::time::Instant> = None;
    loop {
        let req = match write_rx.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(req) => req,
            Err(RecvTimeoutError::Timeout) => {
                if stop.load(Ordering::Relaxed) {
                    break; // 자력 종료 — 좀비 writer 스레드·fd 회수
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break, // 모든 sender drop
        };
        // The lease spans every arm, flush and Agent terminal settlement, including early exits.
        // Ghost g3: `counted` is bound last so a request discarded unwritten drops its in-flight token before the lease.
        let (req, _operation, slot, release_guard, mut counted, source) = {
            let mut queued: crate::writer_gate::QueuedWrite = req.into();
            let source = queued.source;
            let counted = queued.take_counted();
            let (req, operation, slot, release_guard) = queued.into_scoped_parts();
            (req, operation, slot, release_guard, counted, source)
        };
        if let Some(guard) = release_guard {
            // No PTY diagnostics or user-input counters may expose a release frame.
            if let WriteReq::Data(bytes) = req {
                if guard.write(slot.as_ref().is_some_and(|slot| slot.allows_release()), &mut writer, &bytes).is_err()
                {
                    break;
                }
            }
            continue;
        }
        // The screen can change in the channel or during any of the delays below.
        // Agent jobs have a phase-aware check. Native replies and recorder barriers are not keys.
        let check_limit = source == crate::writer_gate::InputSource::Machine
            && matches!(&req, WriteReq::Data(_) | WriteReq::Program(_) | WriteReq::DataAfter { .. }
                | WriteReq::SubmitAfterGap { .. } | WriteReq::Inject { .. });
        let allows_delivery = || slot.as_ref().is_none_or(|slot| slot.allows_delivery())
            && !(check_limit && limit_open());
        if !matches!(&req, WriteReq::TerminalReply(_) | WriteReq::Agent(_)) && !allows_delivery() {
            #[cfg(test)]
            if let WriteReq::Inject { guard: Some(g), .. } = &req {
                if let Some(t) = g.why37.asked() {
                    t.refuse("A9", "loop.allows_delivery", "native_reached=no");
                }
            }
            // Row 78: a key refused at its turn was never written, so it is not charged; dropping it frees its in-flight share.
            if let Some(crate::writer_gate::CountedWrite { token, settle, .. }) = counted.take().filter(|c| !c.at_turn) {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || settle(CountedReceipt::Refused, token)));
            }
            if let (WriteReq::SubmitAfterGap { .. }, Some(track)) = (&req, &track) {
                track.submit_consumed(false);
            }
            continue;
        }
        // Ghost FIX2 B (head ruling ca46d032daab97a9): a handed key's count effect lands at its turn - after the earlier counted
        //   writes have settled, before its own bytes - whatever the arms below do with them, as it did at hand-off.
        if counted.as_ref().is_some_and(|c| c.at_turn) {
            if let Some(crate::writer_gate::CountedWrite { token, settle, .. }) = counted.take() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || settle(CountedReceipt::Refused, token)));
            }
        }
        #[cfg(test)]
        let win_diag_origin = track.as_ref().filter(|t| t.win_diag.enabled()).map(|_| match &req {
            WriteReq::Data(bytes) => format!("Data bytes={bytes:?}"),
            WriteReq::TerminalReply(reply) => format!("TerminalReply bytes={:?}", reply.0),
            WriteReq::DataAfter { bytes, .. } => format!("DataAfter bytes={bytes:?}"),
            WriteReq::Program(_) => "Program".into(),
            WriteReq::SubmitAfterGap { .. } => "SubmitAfterGap".into(),
            WriteReq::Inject { .. } => "Inject".into(),
            WriteReq::Agent(job) => format!("Agent origin={} request={}", job.request.origin, job.request.id),
            WriteReq::IdleShell(_) => "IdleShell".into(),
            WriteReq::P1ReceiverBarrier(_) => "P1ReceiverBarrier".into(),
        });
        let terminal_reply = matches!(&req, WriteReq::TerminalReply(_));
        let res = match req {
            #[cfg(test)]
            WriteReq::P1ReceiverBarrier(marker) => {
                if writer.write_all(&marker).and_then(|_| writer.flush()).is_err() {
                    break;
                }
                continue;
            }
            WriteReq::Data(bytes) => match counted.take() {
                Some(c) => write_counted(&mut writer, &bytes, c),
                None => writer.write_all(&bytes).and_then(|_| writer.flush()),
            },
            WriteReq::TerminalReply(reply) => writer.write_all(&reply.0).and_then(|_| writer.flush()),
            // ★B2: 최소 간격 확보용 지연 쓰기. 단일 소비자라 이 sleep 동안 뒤 요청은 채널에
            // 머물고, 따라서 '지연된 CR 뒤에 온 바이트'가 CR 을 추월하는 일이 없다(순서 보존).
            // delay_ms=0 이면 sleep 은 즉시 반환하므로 Data 와 동일 동작이다.
            WriteReq::DataAfter { bytes, delay_ms } => {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                if !allows_delivery() {
                    continue;
                }
                writer.write_all(&bytes).and_then(|_| writer.flush())
            }
            // ★B2′: 프로그램 본문 — 쓰기에 **성공했을 때만** 기준점을 찍는다(실패한 write 를
            // 기준으로 삼으면 실제로 화면에 없는 본문 때문에 다음 CR 이 늦춰진다).
            WriteReq::Program(bytes) => {
                let r = match counted.take() {
                    Some(c) => write_counted(&mut writer, &bytes, c),
                    None => writer.write_all(&bytes).and_then(|_| writer.flush()),
                };
                if r.is_ok() {
                    last_program_write = Some(std::time::Instant::now());
                }
                r
            }
            // 0.15.3 AUTOINSTALL-B FIX2 F2: the idle-shell line. The proof runs HERE, immediately before the native write;
            //   withdrawn or refused = zero bytes and not counted as a write. A written line is a program body (the same
            //   min-gap anchor as `Program`).
            WriteReq::IdleShell(job) => match job.run(&mut writer) {
                None => continue,
                Some(r) => {
                    if r.is_ok() {
                        last_program_write = Some(std::time::Instant::now());
                    }
                    r
                }
            },
            // ★B2′: 제출 CR — 잔여를 **여기서, 소비 시점에** 계산한다. 이 계산이 핸들러에
            // 있으면 적체 구간에서 간격이 붕괴한다(codex 감사 R1 · SubmitAfterGap doc 참조).
            WriteReq::SubmitAfterGap { bytes, min_gap_ms, withhold } => {
                if let Some(delay) =
                    cr_gap_delay_ms(last_program_write.map(|t| t.elapsed()), min_gap_ms)
                {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                    #[cfg(all(test, unix))]
                    if let Some(s) = track.as_ref().and_then(|t| t.limit_gap_frame.lock().unwrap().take()).and_then(|w| w.upgrade()) {
                        crate::d9_tests::limit_frame(&s, "❯ Adjust monthly spend limit: …");
                    }
                }
                // ★(0.14.42 · 수정 2회차 F1) 제출 CR 보류 — 간격을 잔 **뒤**(쓰기 직전) 화면을 다시 본다. 인계~쓰기 사이에
                //   뜬 질문·선택 창에 CR 을 쓰면 기본 선택지를 누른다(오승인). 보류면 한 바이트도 쓰지 않고 기준점·쓴 시각을
                //   찍지 않는다 — 대기 계수만 내린다(분리 보류가 영구화되지 않는다). writer 는 막지 않는다(사람 키가 창을 푼다).
                if !allows_delivery() || withhold.as_ref().is_some_and(|p| p()) {
                    if let Some(t) = &track {
                        t.submit_consumed(false);
                    }
                    continue;
                }
                if let Some(t) = &track {
                    t.note_resubmitted(None);
                }
                let r = writer.write_all(&bytes).and_then(|_| writer.flush());
                // ★B2″(agy 감사 R2-②): 쓴 CR **자신도** 기준점이 된다. 그러지 않으면 연속
                // 제출 Return 이 서로 0ms 간격으로 뭉쳐 나가 두 번째 이후가 붙여넣기 처리
                // 창에 다시 삼켜진다(CR→CR 간격도 min_gap 보장). 실패한 write 는 갱신하지
                // 않는다 — Program arm 과 같은 규율(화면에 없는 바이트를 기준 삼지 않는다).
                if r.is_ok() {
                    last_program_write = Some(std::time::Instant::now());
                }
                // ★(0.14.42 · S21-SETTLE) 제출 정착 표식 — 대기 계수 내림 + (성공 시) 쓴 시각. 핸들러가 이것으로
                //   '대기 CR 뒤에 다음 본문을 붙이지 않는다'(분리 보류)를 판정한다. 원자 쓰기뿐.
                if let Some(t) = &track {
                    t.submit_consumed(r.is_ok());
                }
                r
            }
            WriteReq::Inject {
                text,
                cr_delay_ms,
                clear_first,
                guard,
            } => {
                // ★(0.14.31 · 리뷰 R1 · codex blocking) 인계 가드 — **첫 바이트 앞**에서 결판.
                //   Ctrl-U 선정리보다도 앞이므로, 포기한 요청은 화면에 어떤 흔적도 남기지 않는다.
                //   가드가 없으면(None) 종전 동작 그대로다.
                // 소유권을 집지 못하면(세대가 흘렀거나 호출부가 이미 중단시켰다) **쓰지 않는다**.
                if guard.as_ref().is_some_and(|g| !g.claim_for_write()) {
                    if let Some(g)=&guard{g.emergency_zero(false);}
                    continue;
                }
                // ★(0.14.42 · 설계 H 리뷰 F2·F3) 붙여넣기~CR 창을 판정자에게 알린다(InjectTrack doc).
                // ★(R3SH-1) 본문도 기록한다 — CR 이 삼켜져 남은 잔여가 데몬 자신의 것임을 입증하는 근거(MachineBody doc).
                let emergency=guard.as_ref().filter(|g|g.cycle_spend.get().is_some());
                let mut began=emergency.is_none();
                let r = if let Some(g)=emergency {
                    let mut calls=EmergencySink{inner:&mut writer,guard:g,receiver:allows_delivery,accepted:false,
                        refused:false,track:track.as_deref(),text:&text};
                    let result=inject_write(&mut calls,&text,cr_delay_ms,clear_first,allows_delivery);
                    began=calls.accepted;
                    #[cfg(test)]
                    if let Some(t) = g.why37.asked().filter(|t| !calls.accepted && !calls.refused && !t.refused()) {
                        t.refuse("A9", "inject.not_allowed", t.native_reached());
                    }
                    if calls.accepted {g.emergency_effect();} else {g.emergency_zero(true);}
                    if calls.refused {Ok(false)} else {result}
                }else{
                    if let Some(t)=&track {t.note_body(&text,None);t.begin();}
                    inject_write(&mut writer,&text,cr_delay_ms,clear_first,allows_delivery)
                };
                #[cfg(test)]
                if let Some(t) = guard.as_ref().filter(|_| emergency.is_none()).and_then(|g| g.why37.asked()) {
                    // No permit was made for this guard: it goes the plain way, without `spend`.
                    t.note("inject.plain", &format!("wrote={} answer={:?}", r.as_ref().is_ok_and(|w| *w), r.as_ref().map_err(|e| e.kind())));
                    t.end(if matches!(&r, Ok(true)) { "written" } else { "refused" });
                }
                if let Some(t) = track.as_ref().filter(|_|began) {
                    // ★(0.14.42 · S21-SETTLE) 끝 CR 까지 썼으면 제출 CR 을 쓴 시각이다(분리 보류의 기준점).
                    if matches!(&r, Ok(true)) {
                        t.submit_written();
                        t.body_returned(1);
                    }
                    t.end();
                }
                if matches!(&r, Ok(false)) {
                    continue;
                }
                r.map(|_| ())
            }
            // ★B2″(agy 감사 R2-①): Inject 는 기준점을 **찍지 않는다**. 이 arm 은 자체
            // cr_delay_ms(기본 400)를 두고 본문→CR 까지 원자로 보내므로, 뒤따라 오는 제출
            // Return 은 이미 ≥400ms 떨어져 있다 = 최소 간격(150ms)이 보호할 것이 없다.
            // 그런데도 앵커를 찍으면 큐 배달 직후의 중복 Enter 만 최대 150ms 늦어진다 —
            // 종전에 없던 지연을 아무 이득 없이 새로 만드는 것이다(B2′ 에서 잘못 넣었다).
            // 기준점은 `Program` 본문과 `SubmitAfterGap` 이 쓴 CR 에만 찍힌다.
            // ★(0.14.52 · S-a) Checked agent write. The track marks follow the Inject arm, but only around
            //   bytes actually written: `begin` immediately before the first byte, `note_body` with the
            //   accepted prefix (never the planned full body), `submit_written` only for a written Return.
            //   A panic inside the job is contained as PartialUnknown so the writer thread survives.
            WriteReq::Agent(job) => {
                let mut job = *job;
                if let Some(slot) = &slot {
                    job.proof = slot.bind_receiver(job.proof);
                }
                let mut began = false;
                let mut body_noted = false;
                let ex = {
                    let mut on_first_byte = || {
                        if let Some(t) = &track {
                            t.begin();
                        }
                        began = true;
                    };
                    // The whole body is recorded the moment its last byte is accepted - before the
                    // Return phase, whose withhold probe reads this record (★(0.14.52 · S-a C5b)).
                    let (note, owner) = (job.note_body, job.body_owner);
                    let mut on_body_written = |body: &str| {
                        if let (Some(t), true) = (&track, note) {
                            t.note_body(body, owner);
                        }
                        body_noted = true;
                    };
                    let mut io = crate::agent_write::WriterIo {
                        sleep: &std::thread::sleep,
                        last_program_write: &mut last_program_write,
                        on_first_byte: &mut on_first_byte,
                        on_body_written: &mut on_body_written,
                    };
                    // execute catches a job panic with the identity of the run it actually began.
                    crate::agent_write::execute_with_limit(&mut writer, &job, &mut io, limit_open)
                };
                #[cfg(test)]
                if let Some(t) = job.guard.as_ref().and_then(|g| g.why37.asked()) {
                    t.note("agent.terminal", &format!("{:?}", ex.terminal));
                }
                if let (Some(t), true) = (&track, began) {
                    if job.request.origin == "modal-key" && matches!(ex.terminal, crate::agent_write::Terminal::WrittenBody { .. }) {
                        t.note_terminal_reply(true); // Row 78: proven to have gone to the window - no taint for a queue resume
                    } else {
                        t.note_wrote();
                    }
                    #[cfg(test)]
                    t.win_diag.record(|| format!("write_count={} origin={win_diag_origin:?}", t.wrote()));
                    if !body_noted && job.note_body {
                        if let Some(body) = ex.accepted_body(&job.plan) {
                            t.note_body(&body, job.body_owner);
                        }
                    }
                    if ex.envelope.submitted {
                        t.submit_written();
                        t.body_returned(0); // counted above
                    }
                    t.end();
                }
                let broken = ex.transport_broken;
                crate::agent_write::finish(job, &ex);
                if broken {
                    break; // PTY closed: the same exit as the existing I/O-error path below
                }
                continue;
            }
        };
        // ★(0.14.52 · S-a C7b) Every arm that reaches here attempted a write (a withheld Return and an unclaimed Inject
        //   `continue` above without a byte): counted even when it failed, since a failed write may have put bytes.
        if let Some(t) = &track {
            if terminal_reply {
                t.note_terminal_reply(res.is_ok());
            } else {
                t.note_wrote();
            }
            #[cfg(test)]
            t.win_diag.record(|| format!("write_count={} resume_write_epoch={} origin={win_diag_origin:?} result={res:?}", t.wrote(), t.resume_write_epoch()));
        }
        if res.is_err() {
            break; // PTY 닫힘 — 이후 send는 disconnected로 호출자에 드러난다
        }
    }
}

/// tail(ESC로 시작)이 미완성 ANSI 시퀀스인지 보수적으로 판정한다.
fn ansi_incomplete(tail: &[u8]) -> bool {
    if tail.len() == 1 {
        return true; // ESC 단독
    }
    match tail[1] {
        // CSI: 종결 바이트(0x40-0x7E)가 아직 없으면 미완성
        b'[' => !tail[2..].iter().any(|&b| (0x40..=0x7e).contains(&b)),
        // OSC: BEL 또는 ST(ESC \)가 아직 없으면 미완성
        b']' => !tail.contains(&0x07) && !tail.windows(2).any(|w| w == b"\x1b\\"),
        // 그 외 2바이트 ESC 시퀀스 — 완결로 간주
        _ => false,
    }
}

/// (B2-a) OSC 9/99/777 데스크톱 알림을 (title, body)로 추출한다. 시퀀스 경계는 BEL(0x07)
/// 또는 ST(ESC \)로, 호출처가 ESC]와 종결자를 포함한 완성 시퀀스를 넘긴다(여기서 벗긴다).
/// 추출 못 한 (미완성·진행률·기타) 시퀀스는 None. 1차 범위: 단일-청크 평문 payload
/// (멀티청크 OSC 99·base64는 미지원). 순수 함수 — 슬라이스 연산만(panic-free).
fn parse_osc_notification(seq: &[u8]) -> Option<(String, String)> {
    let s = std::str::from_utf8(seq).ok()?;
    let s = s.strip_prefix("\x1b]").unwrap_or(s);
    // 종결자 BEL/ST 제거 (ST = ESC \)
    let s = s
        .trim_end_matches('\x07')
        .trim_end_matches('\\')
        .trim_end_matches('\x1b');
    let mut it = s.splitn(2, ';');
    let code = it.next()?;
    let rest = it.next().unwrap_or("");
    match code {
        "9" => {
            // OSC 9;4;... = ConEmu 진행률 → 알림 아님
            if rest.starts_with("4;") || rest == "4" {
                return None;
            }
            (!rest.is_empty()).then(|| (String::new(), rest.to_string()))
        }
        "777" => {
            // 777;notify;<title>;<body>
            let mut p = rest.splitn(3, ';');
            if p.next()? != "notify" {
                return None;
            }
            let title = p.next().unwrap_or("").to_string();
            let body = p.next().unwrap_or("").to_string();
            (!title.is_empty() || !body.is_empty()).then(|| (title, body))
        }
        "99" => {
            // 99;<metadata>;<payload> — 1차 범위: metadata 무시, 평문 payload만
            let payload = rest.rsplitn(2, ';').next().unwrap_or(rest).to_string();
            (!payload.is_empty()).then(|| (String::new(), payload))
        }
        _ => None,
    }
}

/// (B2-a) carry에서 `ESC](=0x1b 0x5d)`로 시작해 BEL(0x07) 또는 ST(ESC \)로 끝나는 완성
/// OSC 시퀀스를 앞에서부터 추출해 parse_osc_notification에 넘기고 소비한다. ESC] 앞의
/// 비-OSC 바이트와 추출 실패 시퀀스는 버린다(추출 전용 — 화면 렌더/strip 경로와 독립).
/// 미완성 꼬리(ESC] 시작 후 종결자 미도착)는 carry에 남겨 다음 청크와 이어붙인다.
/// 종결 판정은 ansi_incomplete의 OSC 규칙(BEL 또는 ESC\)과 동일하다.
fn drain_complete_osc(carry: &mut Vec<u8>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // keep_from = carry에서 보존을 시작할 위치. 미완성 OSC 시작을 만나면 거기로 고정,
    // 아니면 스캔이 끝난 곳까지(앞쪽은 전부 버림 — 추출 전용).
    let mut keep_from = carry.len();
    let mut i = 0;
    while i < carry.len() {
        // 다음 OSC 시작(ESC])을 찾는다
        if i + 1 >= carry.len() {
            // ESC 단독 꼬리 — 다음 청크와 이어붙이게 보존
            if carry[i] == 0x1b {
                keep_from = i;
            } else {
                keep_from = carry.len();
            }
            break;
        }
        if carry[i] != 0x1b || carry[i + 1] != 0x5d {
            i += 1;
            continue;
        }
        // ESC] 이후에서 종결자(BEL 또는 ST=ESC\)를 찾는다
        let mut end: Option<usize> = None;
        let mut j = i + 2;
        while j < carry.len() {
            if carry[j] == 0x07 {
                end = Some(j + 1); // BEL 1바이트 포함
                break;
            }
            if carry[j] == 0x1b && j + 1 < carry.len() && carry[j + 1] == 0x5c {
                end = Some(j + 2); // ST 2바이트 포함
                break;
            }
            j += 1;
        }
        match end {
            Some(e) => {
                if let Some(pair) = parse_osc_notification(&carry[i..e]) {
                    out.push(pair);
                }
                i = e;
                keep_from = e; // 여기까지 확정 소비
            }
            None => {
                // 미완성 OSC — 이 ESC]부터 다음 청크와 이어붙이게 남긴다
                keep_from = i;
                break;
            }
        }
    }
    carry.drain(..keep_from);
    out
}

/// Windows에서 셸에 인라인 명령을 넘길 때 쓰는 플래그를 셸명으로 선택한다.
/// cmd.exe 계열은 `/C`, PowerShell(powershell.exe·pwsh) 계열은 `-Command`.
/// (default_shell이 CYS_SHELL로 셸을 바꿀 수 있으므로 플래그 하드코딩은 깨진다.)
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_exec_flag(shell: &str) -> &'static str {
    // 경로·확장자를 떼고 베이스 이름만 소문자로 비교 (C:\Windows\System32\cmd.exe → cmd)
    let base = shell
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(shell)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();
    if base == "cmd" {
        "/C"
    } else {
        "-Command"
    }
}

pub(crate) fn default_shell() -> String {
    #[cfg(windows)]
    {
        cys::env_compat("CYS_SHELL").unwrap_or_else(|| "powershell.exe".into())
    }
    #[cfg(not(windows))]
    {
        cys::env_compat("CYS_SHELL")
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_else(|| "/bin/zsh".into())
    }
}

/// POSIX 셸 single-quote 이스케이프(경로의 `$`·백틱·`$()`·공백·특수문자를 리터럴화).
/// 큰따옴표는 `$`·백틱·`$()`가 여전히 확장돼 취약(codex T6b.1) → 단일따옴표로 리터럴 고정하고
/// 내부 `'`만 `'\''`로 닫고-이스케이프-열기. cys 경로에 특수문자가 있어도 명령 주입 불가.
#[cfg(target_os = "macos")]
fn sh_squote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// D8(RC-19·mac): runtime bin dirs → `-lc` 명령 앞에 붙일 `export PATH='<dir>':…:"$PATH"; ` 프리픽스.
/// dir는 POSIX single-quote(확장 취약 제거)·`$PATH`만 큰따옴표로 확장. dirs 비면 None. 순수 fn(테스트용).
#[cfg(target_os = "macos")]
fn mac_lc_path_prefix(dirs: &[std::path::PathBuf]) -> Option<String> {
    if dirs.is_empty() {
        return None;
    }
    let joined = dirs
        .iter()
        .map(|d| sh_squote(&d.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(":");
    Some(format!("export PATH={joined}:\"$PATH\"; "))
}

/// 로그인 프로파일(path_helper)이 동봉 runtime을 PATH 뒤로 강등한 뒤 실행되는 -c 명령에서 재선두주입해
/// 동봉 git/python3/uv/node가 /usr/bin CLT-shim을 이기게 한다.
/// ★-lc 확장(2026-07-10): `zsh -lc`(비대화형 로그인)는 .zshrc를 읽지 않아(ZDOTDIR 실측 증명), claude가
/// .zshrc에만 PATH 등록된 소비자 맥에서 명령 pane이 claude를 못 찾는다 → runtime 뒤·"$PATH" 앞에
/// ~/.local/bin을 함께 재선두주입해 대화형 pane(-l·.zshrc 적용)과 우선순위를 일관화한다.
/// cysd 자기 exe_dir(Contents/MacOS) 기준 runtime_bin_dirs와 단일화. runtime 부재(개발)여도 .local/bin은 주입.
#[cfg(target_os = "macos")]
fn mac_runtime_lc_prefix() -> Option<String> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))?;
    let mut dirs = cys::runtime_bin_dirs(&exe_dir);
    dirs.push(cys::home_dir().join(".local").join("bin"));
    mac_lc_path_prefix(&dirs)
}

// ─────────────────────────────────────────────────────────────────────────────
// ★T2 자기증폭 루프 차단 (2026-08-01 윈도우 실사고 · 6분 만에 경보 4→10건, 발생원 0건)
//
// 사고의 구조: `run_health_rules`는 **화면 텍스트(PTY 라인)** 를 정규식으로 매칭한다.
// 그런데 그 매칭 결과(`payload.line` = 원문 그대로)가 다시 **화면에 렌더**된다:
//   ① `cys events --category health --reconnect`(CSO_DIRECTIVE.md:23 상시 구독)는 이벤트
//      JSON 라인을 그대로 `println!`(cys.rs stream_events) → 구독 pane 의 PTY 출력 → 그 pane 에서
//      run_health_rules 재매칭 → 새 health.alert → 모든 구독 pane 으로 다시… (LLM 서술 없이도
//      성립하는 **순수 기계 루프**, 이득 = 구독 pane 수).
//   ② `cys status`/control.dashboard/HUD 가 `recent_health[].line` 을 출력하는 경로.
//   ③ 노드가 경보를 **자연어로 논의**하며 트리거 문구를 화면에 다시 쓰는 경로.
// 발생원이 0건인데 경보만 증식한 이유가 이것이다.
//
// 차단은 두 겹이다(둘 다 필요 — 한쪽만으로는 다른 다리가 남는다):
//   ⓐ **발신 봉인(containment)**: cysd 는 매칭 원문을 다시 내보내지 않는다. 매칭 구간을
//      `‹health-rule:NAME›` 마스크로 치환한 문자열만 이벤트·원장에 싣는다 → ①② 기계 루프가
//      물리적으로 성립 불가(트리거 문자열이 데몬 밖으로 나가지 않는다).
//   ⓑ **수신 격리(quarantine)**: "경보인 라인"과 "경보를 **논하는** 라인"을 가르는 순수 술어로
//      후자를 매칭에서 제외 → ③ 서술 루프 차단.
// (ⓒ 축자인용 금지는 ⓐ에 포함, ⓓ 디바운스는 기존 30초 유지 — 단독으로는 근본이 아니라 완화다.)
// ─────────────────────────────────────────────────────────────────────────────

/// ⓐ 마스크 토큰. 매칭 구간은 전부 이것으로 치환된다.
///
/// ★**룰 이름을 담지 않는다**(이름은 `payload.rule` 필드에 따로 실린다). 담으면
/// `‹health-rule:rate_limited›` 가 `rate.?limit` 에 **스스로 다시 매칭**돼 마스킹이 수렴하지
/// 않는다 — 마스크가 새 트리거를 만드는 자기증폭의 축소판이다.
pub(crate) const HEALTH_MASK: &str = "\u{2039}health-rule\u{203a}";
/// ⓑ 격리 표식으로도 쓰는 마스크 접두(마스크가 찍힌 줄은 cysd 가 만든 경보 표현이다).
pub(crate) const HEALTH_MASK_OPEN: &str = "\u{2039}health-rule";
/// 마스킹 수렴 상한 — 사용자 정의 룰이 마스크 토큰 자체에 매칭하는 병리적 정규식을 등록해도
/// 유한 시간에 끝난다(그 경우 잔여 매칭은 ⓑ 격리가 받는다).
const MASK_PASS_CAP: usize = 8;

/// ⓑ Machinery identifiers: only our diagnostic names, never general limit prose.
/// Require zero added corpus suppression; mixed real-error/machinery lines remain a limitation.
const ALERT_MACHINERY_MARKERS: &[&str] = &[
    "alert.rate_limit",
    "alert.account_rate",
    "rate_limit:master:",
    HEALTH_MASK_OPEN,
    "health.alert",
    "health.action",
    "health.storm",
    "watchdog.",
    "add-health-rule",
    "health-rules",
    "health.add_rule",
    "health.list_rules",
    "recent_health",
    "run_health_rules",
    "rule=",
    "\"rule\":",
];

/// ⓑ 서술(narration) 판정 임계 — 매칭 구간 **밖**의 한글/CJK 글자 수가 이 값 이상이면 산문으로 본다.
/// 근거: 내장·운영 룰의 패턴은 전부 **영문 토큰**이다. 영문 에러 토큰을 담은 라인에 한글 문장이
/// 붙어 있으면 그것은 제3자 CLI 의 에러 출력이 아니라 **노드가 그 에러를 논한 문장**이다.
/// (한국어로 현지화된 CLI 가 영문 토큰을 함께 뱉는 희귀 사례만 위음성 — 임계를 넉넉히 두고
/// `CYS_HEALTH_NARRATION_CJK_MIN`으로 조정·비활성(0)할 수 있게 한다.)
fn narration_cjk_min() -> usize {
    static CACHE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CACHE.get_or_init(|| {
        std::env::var("CYS_HEALTH_NARRATION_CJK_MIN")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8)
    })
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0xAC00..=0xD7A3      // 한글 음절
        | 0x1100..=0x11FF    // 한글 자모
        | 0x3130..=0x318F    // 호환 자모
        | 0x3040..=0x30FF    // 가나
        | 0x4E00..=0x9FFF    // CJK 통합한자
    )
}

/// ⓑ 매칭 구간이 따옴표로 감싸였는가 — "인용 표기 인식"(경보 문구를 인용한 서술).
///
/// ★T3-G2 정밀화: **JSON 값 자리의 따옴표는 인용이 아니다.** `{"error":"401 Unauthorized"}`
/// 처럼 진짜 도구가 뱉는 구조화 에러 출력은 매칭 구간이 통째로 `"…"` 안에 들어가므로 구
/// 판정에서는 "인용된 서술"로 오분류돼 **경보가 통째로 사라졌다**(진짜 고장 은폐). 여는
/// 따옴표 바로 앞이 JSON 구조 문자(`:` `,` `{` `[` `=`)면 값 자리로 보고 인용에서 제외한다.
/// 산문 인용(`the "rate limit" alarm`)은 여는 따옴표 앞이 공백·문장부호라 판정이 그대로다.
fn match_is_quoted(line: &str, start: usize, end: usize) -> bool {
    let before = line[..start].chars().next_back();
    let after = line[end..].chars().next();
    if before == Some('"') {
        // 여는 따옴표 앞 글자(공백 제외)가 JSON 구조 문자면 값 자리 = 구조화 신호.
        let prev = line[..start - 1].chars().rev().find(|c| !c.is_whitespace());
        // Keep this structural set aligned with default_health_rules' numeric quoted-value arm.
        if matches!(prev, Some(':') | Some(',') | Some('{') | Some('[') | Some('=')) {
            return false;
        }
    }
    matches!(
        (before, after),
        (Some('"'), Some('"'))
            | (Some('\''), Some('\''))
            | (Some('`'), Some('`'))
            | (Some('\u{201c}'), Some('\u{201d}'))   // “ ”
            | (Some('\u{2018}'), Some('\u{2019}'))   // ‘ ’
            | (Some('\u{300c}'), Some('\u{300d}'))   // 「 」
            | (Some('\u{00ab}'), Some('\u{00bb}'))   // « »
    )
}

/// ⓑ 핵심 순수 술어 — 이 라인이 "경보를 논하는 담화"면 사유를, 진짜 신호면 None 을 반환한다.
///
/// `rules`: 현재 등록된 전 룰(런타임 추가분 포함). 룰 **이름**을 표식으로 쓰되 **식별자 꼴**
/// (`_`·`-`·`.` 포함)만 채택한다 — `relogin` 같은 짧은 일반어 룰 이름을 표식으로 삼으면
/// "please relogin" 같은 진짜 에러가 은폐되기 때문이다(위음성 차단).
pub(crate) fn alert_discourse_reason(
    line: &str,
    start: usize,
    end: usize,
    rules: &[HealthRule],
) -> Option<&'static str> {
    if ALERT_MACHINERY_MARKERS.iter().any(|m| line.contains(m)) {
        return Some("alert-machinery-token");
    }
    if rules
        .iter()
        .any(|r| r.name.contains(['_', '-', '.']) && line.contains(r.name.as_str()))
    {
        return Some("rule-name-mention");
    }
    if match_is_quoted(line, start, end) {
        return Some("quoted-mention");
    }
    let min = narration_cjk_min();
    if min > 0 {
        let outside = line[..start]
            .chars()
            .chain(line[end..].chars())
            .filter(|c| is_cjk(*c))
            .count();
        if outside >= min {
            return Some("narration-prose");
        }
    }
    None
}

/// ★T3-G2: does this discourse reason identify our reflected machinery?
/// Only this class is dropped completely; additions require the measured-corpus differential.
/// A genuine error concatenated onto a machinery line can still be suppressed.
///
/// 나머지 셋은 **진짜 신호일 수 있다**:
///   · `narration-prose` — 한국어로 실패를 보고하는 현지화 CLI·복구 스크립트 출력
///   · `quoted-mention` — 값이 따옴표에 담긴 구조화 로그
///   · `rule-name-mention` — 룰 이름이 곧 벤더 에러코드인 경우(`{"error":"token_expired"}`,
///     사용자가 `add-health-rule` 로 에러코드를 그대로 룰 이름에 쓰면 100% 겹친다)
/// 이 셋은 경보만 억제하고 인터록에는 남긴다(fail-safe).
pub(crate) fn is_alert_echo_reason(reason: &str) -> bool {
    reason == "alert-machinery-token"
}

/// governance 의 auth 무한 재기동 차단이 보는 룰 집합 — 단일 등재소.
/// (governance.rs `check_agent_death` 가 문자열 배열을 자기 안에 복제해 갖고 있으면
/// 한쪽만 고쳐질 때 차단이 조용히 새므로 여기 하나로 모은다.)
pub const AUTH_INTERLOCK_RULES: &[&str] =
    &["not_logged_in", "auth_401", "token_expired", "login_required"];

/// auth 인터록 창(초) — 이 시간 안에 auth 계열 신호가 있었으면 자동 재기동을 막는다.
pub const AUTH_INTERLOCK_WINDOW_SECS: f64 = 300.0;

/// `recent_health` 링 상한 — status 보드용이자 auth 인터록의 근거 원장(둘을 겸한다).
pub const HEALTH_RING_CAP: usize = 50;

/// ★T3-G2 — `recent_health` 항목이 **사람에게 보일 경보**인가(= 담화로 억제돼 인터록 전용으로만
/// 남긴 기록이 아닌가).
///
/// 링 하나가 두 소비자를 겸하기 때문에 필요한 술어다:
///   · 안전 인터록(`auth_blocked_by_recent_health`)은 담화 항목도 **센다**(놓치면 무한 재기동).
///   · 사람이 보는 경보 목록·노드 `state=error` 판정은 담화 항목을 **세면 안 된다** —
///     경보를 논한 노드가 화면에서 빨갛게 물들면 그것이 다시 수리 일감이 되어, 우리가 끊으려는
///     자기증폭 루프가 시각 층에서 되살아난다.
pub fn is_alert_record(entry: &serde_json::Value) -> bool {
    entry["discourse"].is_null()
}

/// ★T3-G2 순수 술어 — `recent_health` 원장에서 "이 surface 는 지금 auth 로 막혀 있다"를 읽는다.
/// governance::check_agent_death 가 인라인으로 갖고 있던 판정을 그대로 옮긴 것(동작 동일)으로,
/// 무한 재기동 차단의 **유일한 근거**라 테스트로 직접 핀을 박을 수 있어야 한다.
pub fn auth_blocked_by_recent_health(
    recent: &VecDeque<serde_json::Value>,
    surface_id: u64,
    now: f64,
) -> bool {
    recent.iter().any(|h| {
        h["surface_id"].as_u64() == Some(surface_id)
            && AUTH_INTERLOCK_RULES.contains(&h["rule"].as_str().unwrap_or(""))
            && now - h["ts"].as_f64().unwrap_or(0.0) < AUTH_INTERLOCK_WINDOW_SECS
    })
}

/// Replace matches of all rules and cap the output at 200 characters (UTF-8 safe).
/// A normal return has no remaining match against the supplied rules. If any match
/// remains after MASK_PASS_CAP passes, return HEALTH_MASK alone, dropping context.
/// Each pass replaces at most one match per rule: more than MASK_PASS_CAP matches
/// of one rule that survive truncation and other-rule replacements take this fallback.
/// A custom runtime rule may match HEALTH_MASK itself; the existing machinery-marker
/// quarantine blocks alert refiring in that case, rather than a universal no-match guarantee.
/// Masking only the firing rule can leak another rule's trigger on the same line
/// (for example, masking 401 while leaving "token expired"); re-printing that line
/// revives the alert loop. This is why every rule participates in masking.
/// Only the returned value leaves the daemon: the raw trigger is never placed on
/// any event, ledger or surface.
pub(crate) fn mask_health_line(line: &str, rules: &[HealthRule]) -> String {
    let mut out = line.to_string();
    for _ in 0..MASK_PASS_CAP {
        for r in rules {
            if let Some(m) = r.regex.find(&out) {
                out = format!("{}{}{}", &out[..m.start()], HEALTH_MASK, &out[m.end()..]);
            }
        }
        // Truncation can turn an excluded 429,524 or 4291 into a matching trailing 429.
        // Validate AFTER cutting on every pass, even when no replacement occurred.
        out = out.chars().take(200).collect();
        if rules.iter().all(|r| !r.regex.is_match(&out)) {
            return out;
        }
    }
    // Runtime rules may even match HEALTH_MASK; the machinery-marker quarantine handles those.
    HEALTH_MASK.to_string()
}

/// 오너 완화책 ① 기본 내장 룰: 로그인 만료·401·토큰 만료를 즉시 감지한다.
fn default_health_rules() -> Vec<HealthRule> {
    let defaults: &[(&str, &str)] = &[
        ("not_logged_in", r"(?i)not logged in"),
        (
            "auth_401",
            r"(?i)\b401\b.*(unauthorized|auth)|unauthorized.*\b401\b|authentication[_ ]?error",
        ),
        (
            "token_expired",
            r"(?i)(token|credential|session).{0,20}(expired|invalid)|expired.{0,20}(token|credential)",
        ),
        (
            "login_required",
            r"(?i)(please|run).{0,30}(/login|log ?in again)",
        ),
        // C-04 R2: preserve unanchored prose across stripped redraws; exclude numeric groups.
        // Structural quoted values mirror match_is_quoted's : , { [ = set (agreement test below).
        (
            "rate_limited",
            r#"(?i)rate.?limit(ed)?|too many requests|(?:^|[^\w,"'`“”‘’「」«»])429(?:$|[^\w,"'`“”‘’「」«»]|,(?:\D|$))|[:,{\[=]\s*"429"|you(?:'ve| have) hit your (?:weekly|usage|monthly spend) limit\b|you have exhausted your quota\b|RESOURCE_EXHAUSTED\b"#,
        ),
    ];
    defaults
        .iter()
        .filter_map(|(name, pat)| {
            Regex::new(pat).ok().map(|regex| HealthRule {
                name: name.to_string(),
                regex,
                action: None, // 내장 룰은 alert-only (조치 바인딩은 명시 opt-in)
                threshold: 3,
                pause_secs: 300,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★(독립 재유도 · codex blocking #2 · 설계비평 #6·#7) 계정 dir 인증 표식의 **진리표**.
    ///
    /// 이 표식이 서면 reclaim 은 그 좌석을 "계정 A 의 신뢰된 호출자"로 인정한다. 그러므로 표식은
    /// **호출자 env 로 뒤집을 수 없어야** 한다. 아래 음성 대조가 각각 닫는 우회:
    ///   ⓐ `CYS_ACCOUNT_DIR` — 계정 해소의 1순위(정확 키 검사가 못 보던 축).
    ///   ⓑ 대소문자만 다른 키 — Windows 의 env 생성기가 소문자로 접어 하나로 만든다.
    ///   ⓒ **순서 우회** — `CLAUDE_CONFIG_DIR=/foreign` 뒤에 `claude_config_dir=<정상>` 을 얹어
    ///      "마지막 값"만 보는 검사를 속이는 형상. unix builder 는 두 키를 **둘 다** 남기므로
    ///      실행 환경에서는 `/foreign` 이 이긴다 → 하나라도 다르면 거짓이어야 한다.
    ///   ⓓ 홈 치환 — 위 두 키가 없어도 `$HOME/.cys/claude` 전개가 달라지면 계정이 갈린다.
    #[test]
    fn caller_env_cannot_forge_the_config_dir_trust_flag() {
        const OK: &str = "/tmp/cys-trust-account";
        const OTHER: &str = "/tmp/cys-trust-other";
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        // 기준선: 오염 없는 오버레이·같은 값 신고는 신뢰된다(이 검사가 기능을 죽이지 않는다).
        assert!(caller_env_keeps_config_dir(&[], OK));
        assert!(caller_env_keeps_config_dir(&[pair("CLAUDE_CONFIG_DIR", OK)], OK));
        assert!(caller_env_keeps_config_dir(&[pair("CYS_ACCOUNT_DIR", OK)], OK));
        assert!(
            caller_env_keeps_config_dir(&[pair("CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN", "1")], OK),
            "무관한 env 키가 표식을 죽였다 — launch-agent 의 D5 벨트가 통째로 무결합이 된다"
        );
        // ⓐ·ⓑ·ⓒ·ⓓ 음성 대조.
        for (label, env) in [
            ("ⓐ CYS_ACCOUNT_DIR 갈아끼우기", vec![pair("CYS_ACCOUNT_DIR", OTHER)]),
            ("ⓑ 소문자 키", vec![pair("claude_config_dir", OTHER)]),
            ("ⓑ' 소문자 계정 키", vec![pair("cys_account_dir", OTHER)]),
            (
                "ⓒ 순서 우회(대문자 오염 + 소문자 정상)",
                vec![pair("CLAUDE_CONFIG_DIR", OTHER), pair("claude_config_dir", OK)],
            ),
            (
                "ⓒ' 순서 우회(역순)",
                vec![pair("claude_config_dir", OK), pair("CLAUDE_CONFIG_DIR", OTHER)],
            ),
            ("ⓓ 홈 치환", vec![pair("HOME", "/tmp/cys-trust-elsewhere")]),
            // 빈 문자열 = '미설정 취급' 신고. 실제로 무해한지는 좌석의 실행 환경 전체를 봐야
            // 알 수 있고 여기서는 모른다 → 표식을 세우지 않는다(fail-closed).
            ("빈 값 신고", vec![pair("CYS_ACCOUNT_DIR", "")]),
        ] {
            assert!(!caller_env_keeps_config_dir(&env, OK), "{label} 가 표식을 통과했다");
        }
    }

    // ── pid_alive: 생존 판정 단일 정의처(channels·deadman 위임 대상)의 unix 계약 핀 ──
    // windows arm(OpenProcess+WaitForSingleObject)은 이 호스트에서 컴파일 불가 — 정책 계약은
    // doc comment(ACCESS_DENIED=alive·WAIT_FAILED=alive 개입 금지 방향)이 정본.
    #[test]
    fn pid_alive_self_and_zero() {
        assert!(pid_alive(std::process::id()), "자기 프로세스는 alive");
        assert!(!pid_alive(0), "pid 0 은 프로브 대상이 아님 — 항상 dead");
    }

    /// ★(R2 note) 좌석 토큰 세대 접두는 **데몬 인스턴스**에 결박된다 — epoch 초 단독이 아니다.
    ///
    /// 같은 초에 뜬 두 데몬(base·부서 — 앱 기동·`cys boot` 에서 드물지 않다)의 토큰이 서로
    /// '동세대' 로 보이면, 스큐 안전용 ⓑ(전세대=조용한 부재 취급 폴백)가 사라지고 ⓒ 의
    /// 시끄러운 rc6 이 나간다(이 캠페인이 없애려던 계급). pid 가 그 오분류를 봉인한다.
    #[test]
    fn seat_token_generation_is_bound_to_the_daemon_instance_not_just_the_second() {
        let t0 = 1_700_000_000.0_f64;
        let mine = mint_seat_token(t0).expect("mint");
        assert!(seat_token_same_generation(&mine, t0), "자기 세대 판정 실패: {mine}");
        // ★같은 **초**에 뜬 남의 데몬 토큰 모사 — 접두가 epoch 초 단독이던 종전 형상이다.
        let rand_part = mine.split('.').nth(1).expect("세대접두.난수 2부 구성");
        let same_second_other_daemon = format!("{:x}.{rand_part}", t0 as u64);
        assert!(
            !seat_token_same_generation(&same_second_other_daemon, t0),
            "같은 초에 뜬 남의 데몬 토큰이 '동세대'로 읽혔다 — 조용한 폴백 탈출구가 막혀 \
             정당한 claim 이 rc6 로 죽는다: {same_second_other_daemon}"
        );
        // 전세대(데몬 재시작 이전)는 종전과 동일하게 전세대로 접힌다(회귀 없음).
        assert!(!seat_token_same_generation(&mine, t0 - 7.0), "전세대 판정이 깨졌다");
        assert!(!seat_token_same_generation("형식불명", t0), "형식 불명은 전세대 취급이다");
    }

    #[cfg(unix)]
    #[test]
    fn pid_alive_detects_reaped_child() {
        // kill 후 wait(회수)까지 해야 zombie 가 아니다 — zombie 는 kill(pid,0)==0 이라 alive 로 보인다.
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        assert!(pid_alive(pid), "스폰 직후 생존");
        let _ = child.kill();
        let _ = child.wait();
        assert!(!pid_alive(pid), "회수된 자식은 dead — false 면 자가치유·재스폰 게이트가 전부 침묵");
    }

    // ★SEAL-1 pane 층 회귀 핀(2026-08-01 실사고): pane 자식(훅·CLI 가 셸 경유로 부르는 python)의
    // 바이트코드 쓰기는 spawn_env_pairs 상속으로만 끈다(직스폰 팩토리 python_command 를 못 타는 경로).
    // ① 단위 핀 — pane 스폰과 같은 모양으로 pairs → CommandBuilder.env 적재 후 get_env 되읽기
    //    (portable-pty 에 env 조회 API 실재 — vendor/portable-pty/src/cmdbuilder.rs get_env).
    // ② 소스 핀 — create_surface_with_env 본문이 spawn_env_pairs_from_process 를 계속 소비한다
    //    (main.rs gui_boot_diagnosis_has_no_prose_matching 소스핀 관례 동형 · 로직 무변경 검증 전용).
    // 실패 시 새는 것: pane 에서 도는 훅/스크립트 python 이 번들 안에 __pycache__/*.pyc 를 써서
    // 코드서명 봉인이 깨진다(다음 실행이 Gatekeeper 에 차단).
    #[test]
    fn pane_children_inherit_no_bytecode_env() {
        let mut b = CommandBuilder::new("true");
        for (k, v) in
            cys::spawn_env_pairs_from_process(std::path::Path::new("/nonexistent-exe-dir-for-pin"))
        {
            b.env(k, v);
        }
        assert_eq!(
            b.get_env(cys::ENV_PY_NO_BYTECODE),
            Some(std::ffi::OsStr::new(cys::PY_NO_BYTECODE_ON)),
            "pane CommandBuilder 에 PYTHONDONTWRITEBYTECODE=1 미적재 — 훅 경유 python 이 번들을 오염시킨다"
        );
        let src = include_str!("state.rs");
        let start = src.find("fn create_surface_with_env").expect("pane 스폰 함수 소실");
        let end = start
            + src[start..]
                .find("\n    fn ingest_output")
                .expect("배선 변형 — 소스핀 앵커 갱신 필요");
        let seg = &src[start..end];
        assert!(
            seg.contains("spawn_env_pairs_from_process"),
            "pane 스폰이 spawn_env_pairs_from_process 소비를 잃었다 — PATH/HOME 과 함께 SEAL-1 상속도 끊긴다"
        );
    }

    // ── M4: 자기승인 pgid 격상 순수 판정 — 같은 pgid(별개 CLI 프로세스)면 차단, 다른 pgid는 허용 ──
    // (W4-A 균일 fail-closed 확장으로 '통과' 케이스는 caller가 pane 귀속(caller_sid=Some)이어야
    //  한다 — 종전 caller_sid=None 통과 케이스는 아래 확장 반전 핀 테스트에서 명시적으로 반전.)
    #[test]
    fn is_self_approval_pgid_promotion() {
        // 같은 pid → 차단(allow). (pub_sid·caller_sid None)
        assert!(is_self_approval(Some(100), None, None, Some(100), None, None, "allow"));
        // 다른 pid이지만 같은 pgid(push/reply가 별개 프로세스·같은 노드) → 차단.
        assert!(is_self_approval(Some(100), Some(50), None, Some(200), Some(50), None, "allow"));
        // 다른 pid·다른 pgid(master가 워커 feed 승인·pane 귀속 caller)·pub_sid None → 통과.
        assert!(!is_self_approval(Some(100), Some(50), None, Some(200), Some(60), Some(9), "allow"));
        // deny는 항상 통과(자기 요청 취소는 무해).
        assert!(!is_self_approval(Some(100), Some(50), None, Some(100), Some(50), None, "deny"));
        // pgid만 미상이고 pid 불일치·pub_sid None·pane 귀속 caller → 통과(pgid None은 매칭 안 함).
        assert!(!is_self_approval(Some(100), None, None, Some(200), Some(50), Some(9), "allow"));
    }

    // ── W4-A 확장 반전 핀(결함7): '미귀속 외부 allow'는 발행자 정보 유무와 무관하게 균일 차단 ──
    // 종전(pub_sid.is_some() 블록 안)에는 '발행자 미상(pub 전부 None) → 차단 근거 없음 → 통과'
    // 였다 — double-fork/setsid 고아화로 publisher_surface를 지운 뒤 자기 승인하는 우회로.
    // 이 핀은 그 케이스의 **의도적 반전**이다(약화 아님 — 차단 확장).
    #[test]
    fn is_self_approval_unattributed_caller_uniform_fail_closed() {
        // ① 발행자 전부 미상 + caller_pid=Some + caller_sid=None + allow → 차단(반전 핀).
        assert!(is_self_approval(None, None, None, Some(100), Some(50), None, "allow"));
        // ② 발행자 전부 미상 + caller가 pane 귀속(타 surface) + allow → 통과(정상 결재 유지).
        assert!(!is_self_approval(None, None, None, Some(100), Some(50), Some(9), "allow"));
        // ③ deny는 미귀속이라도 항상 통과(allow 한정 게이트).
        assert!(!is_self_approval(None, None, None, Some(100), Some(50), None, "deny"));
        // ④ caller_pid=None(데몬 내부 흐름·stale-clear) → 통과(fail-closed 미적용).
        assert!(!is_self_approval(None, None, None, None, None, None, "allow"));
        // ⑤ 기존 pub_sid=Some 미귀속 차단(MED-2)도 그대로(확장은 상위집합 — 약화 0).
        assert!(is_self_approval(Some(100), Some(50), Some(7), Some(200), Some(60), None, "allow"));
    }

    // ── MED-2: 자기승인 surface 격상 — 같은 surface·setsid 탈출 fail-closed·master 정상흐름 통과 ──
    #[test]
    fn is_self_approval_surface_promotion() {
        // ① 같은 surface(caller_sid==pub_sid), pgid는 달라도 → 차단.
        assert!(is_self_approval(
            Some(100), Some(50), Some(7), Some(200), Some(60), Some(7), "allow"
        ));
        // ② 다른 surface(master가 워커 feed 승인·caller_sid=master≠pub_sid) → 통과.
        assert!(!is_self_approval(
            Some(100), Some(50), Some(7), Some(200), Some(60), Some(9), "allow"
        ));
        // ③ pub_sid=Some, caller_pid=Some, caller_sid=None(setsid/detached 탈출) → 차단(fail-closed).
        assert!(is_self_approval(
            Some(100), Some(50), Some(7), Some(200), Some(60), None, "allow"
        ));
        // ④ caller_pid=None(데몬 내부 흐름) → 통과(fail-closed 미적용).
        assert!(!is_self_approval(
            Some(100), Some(50), Some(7), None, None, None, "allow"
        ));
        // ⑤ deny는 surface 일치라도 항상 통과.
        assert!(!is_self_approval(
            Some(100), Some(50), Some(7), Some(200), Some(60), Some(7), "deny"
        ));
        // ⑥ 기존 pid/pgid 매칭은 surface 무관하게 유지(pid 동일).
        assert!(is_self_approval(
            Some(100), None, Some(7), Some(100), None, Some(9), "allow"
        ));
    }

    // ── W4-A(결함7) resolver 필드 JSONL 하위호환: 구 라인(필드 부재) 역직렬화 → None 복원 +
    //    신 라인 round-trip 보존(기존 tier/publisher_* serde default 관례 확장) ──
    #[test]
    fn feed_item_resolver_fields_jsonl_compat() {
        // 구 영속 라인(resolver 2필드 부재 — Wave 4 이전 데몬이 쓴 feed.jsonl) → None 복원.
        let legacy = r#"{"request_id":"old1","kind":"permission","title":"t","body":"b","surface_id":7,"status":"resolved","decision":"allow","created_at":1.0,"resolved_at":2.0}"#;
        let item: FeedItem = serde_json::from_str(legacy)
            .expect("구 라인 역직렬화 실패 — serde default 하위호환 회귀");
        assert_eq!(item.resolver_surface, None, "구 라인은 해소 주체 미상 = None");
        assert_eq!(item.resolver_pid, None);
        // 신 라인 round-trip: Some 값이 직렬화→역직렬화에서 보존된다(last-wins 영속의 전제).
        let mut item2 = sample_feed_item("new1", "b".into());
        item2.resolver_surface = Some(42);
        item2.resolver_pid = Some(777);
        let line = serde_json::to_string(&item2).unwrap();
        assert!(line.contains("\"resolver_surface\":42"), "직렬화 누락: {line}");
        let back: FeedItem = serde_json::from_str(&line).unwrap();
        assert_eq!(back.resolver_surface, Some(42));
        assert_eq!(back.resolver_pid, Some(777));
    }

    // ── T6b.1 회귀 핀(codex): mac -lc PATH 프리픽스는 POSIX single-quote로 특수문자 리터럴화 ──
    // 버그: 큰따옴표 quoting은 경로의 $·백틱·$()가 셸 확장돼 명령 주입/오해석 취약.
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_lc_path_prefix_single_quotes_special_chars() {
        use std::path::PathBuf;
        let dirs = vec![
            PathBuf::from("/Apps/cys.app/Contents/Resources/runtime/python/bin"),
            PathBuf::from("/weird/$HOME `whoami` $(id)/git/bin"), // $·백틱·$()·공백
            PathBuf::from("/quote'd/uv"),                         // 내부 작은따옴표
        ];
        let p = mac_lc_path_prefix(&dirs).expect("dirs 비지 않음");
        assert!(p.starts_with("export PATH="), "형식: {p}");
        assert!(p.ends_with(":\"$PATH\"; "), "말미 $PATH 확장 보존: {p}");
        // 특수문자 경로 전체가 single-quote 리터럴 — 확장 토큰이 따옴표 밖에 노출되지 않는다.
        assert!(p.contains("'/weird/$HOME `whoami` $(id)/git/bin'"), "특수문자 단일따옴표 리터럴: {p}");
        // 내부 작은따옴표는 '\'' 로 닫고-이스케이프-열기.
        assert!(p.contains("'/quote'\\''d/uv'"), "내부 따옴표 이스케이프: {p}");
        // dirs 비면 None(no-op).
        assert_eq!(mac_lc_path_prefix(&[]), None, "빈 dirs → None");
    }

    // ★-lc 확장 회귀 핀(2026-07-10): -lc 재선두주입에 ~/.local/bin 포함 — zsh -lc가 .zshrc를 안 읽어
    // claude(.zshrc 등록) 미발견이던 소비자 맥 경계 해소. runtime 부재(테스트 바이너리 exe_dir)여도 주입.
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_runtime_lc_prefix_includes_user_local_bin() {
        let p = mac_runtime_lc_prefix().expect("~/.local/bin 추가로 dirs가 비지 않음");
        assert!(p.contains("/.local/bin"), "~/.local/bin 재선두주입: {p}");
        assert!(p.ends_with(":\"$PATH\"; "), "말미 $PATH 확장 보존: {p}");
    }

    // ── RC-13 회귀 핀(agy 요구): Windows 부서 상태 격리 슬러그 ──
    // 버그: state_dir Windows 분기가 socket_path를 폐기하고 %LOCALAPPDATA%\cys 고정 → 모든 부서가
    // 동일 transcripts.db·feed.jsonl 공유(SQLite 락 경합·부서간 오염). pipe_slug로 부서별 격리.
    #[test]
    fn pipe_slug_maps_base_and_dept_pipes() {
        // 기본 데몬 → "cys"(호출자가 루트로 매핑)
        assert_eq!(pipe_slug(std::path::Path::new(r"\\.\pipe\cys")), "cys");
        // 부서 데몬 → 고유 슬러그
        assert_eq!(
            pipe_slug(std::path::Path::new(r"\\.\pipe\cys-dept-3")),
            "cys-dept-3"
        );
        assert_eq!(
            pipe_slug(std::path::Path::new(r"\\.\pipe\cys-dept-future")),
            "cys-dept-future"
        );
        // 방어적 sanitize: 마지막 컴포넌트에서 안전문자(영숫자·-·_)만 — `.`는 제거됨
        // (슬래시/역슬래시 모두에서 마지막 성분 추출: `cys.sock` → `cyssock`)
        assert_eq!(pipe_slug(std::path::Path::new("/tmp/cys-dept-9/cys.sock")), "cyssock");
    }

    #[test]
    fn create_surface_with_env_records_env_injected_flag() {
        // RC-3 잔여(T2.1·codex CONFIRMED) 회귀 핀: env 주입 여부가 Surface.env_injected에 정확 기록돼야
        // Windows node-recover가 "순수 cmd 재기동 안전"을 판정할 수 있다. env 有→true·env 無→false.
        let daemon = Daemon::new(isolated_sock("env-injected"));
        let s1 = daemon
            .create_surface_with_env(
                None, Some("sleep 30".into()), None, Some("worker-1".into()), 24, 80,
                &[("CLAUDE_CONFIG_DIR".to_string(), "/x/.cys/claude".to_string())],
                None,
            )
            .unwrap();
        assert!(s1.env_injected, "env 주입 surface는 env_injected=true여야 node-recover 허용");
        let s2 = daemon
            .create_surface_with_env(
                None, Some("sleep 30".into()), None, Some("worker-2".into()), 24, 80, &[], None,
            )
            .unwrap();
        assert!(!s2.env_injected, "env 미주입 surface는 env_injected=false → Windows node-recover fail-closed");

        // ★D5 한 쌍만 실린 경우 = **의도된 현상**으로 못박는다(2026-08-17 · 성찰3 테스트렌즈 note).
        //  create_surface_with_env 의 주석이 경고하는 조합이다: agent spec 의 env 가 비어 있어도
        //  D5 한 쌍만으로 맵이 비지 않아 env_injected 가 **격리 키 없이 true** 가 된다.
        //  ★그 조합의 조건(강등 반영): 플래그를 소비하는 것은 Windows 뿐이고 Windows 의 D5 는
        //  **옵트인**이므로, 실제 성립 조건은 `Windows ∧ 옵트인 ∧ spec env 부재` 3중이다
        //  (기본값 Windows 는 D5 미주입 → 맵이 비어 가드가 닫힌 채다. 정본은 lib.rs
        //  `d5_gate_for_os` doc). 아래 단언 자체는 OS·옵트인과 **무관한 순수 술어 계약**이라
        //  강등·승격 어느 쪽으로도 흔들리지 않는다 — 흔들리는 것은 이 조건절뿐이다.
        //  지금은 좁히지 않는 것이 옳다고 판단했고(근거 ①②③은 그 주석에 있다), 나중에 술어를
        //  '격리 키가 실렸는가'로 좁히면 이 단언이 **정확히 그 변경 지점을 가리키며** 깨진다 —
        //  그때 주석과 함께 고쳐라.
        let s3 = daemon
            .create_surface_with_env(
                None, Some("sleep 30".into()), None, Some("worker-3".into()), 24, 80,
                &[(cys::ENV_CLAUDE_NO_ALT_SCREEN.to_string(), "1".to_string())],
                None,
            )
            .unwrap();
        assert!(
            s3.env_injected,
            "D5 한 쌍만 실려도 현재 술어(!env.is_empty())는 true 다 — 좁히려면 주석의 정본 수리를 따르라"
        );
    }

    /// ★동봉 pack 의 claude spec 이 계정격리 키를 갖는다 — env_injected 를 좁히지 않기로 한
    /// 판단의 **1번 근거**(create_surface_with_env 의 주석 ①)를 실제 감시선으로 만든다.
    ///
    /// 종전에는 그 근거를 고정하는 테스트가 0건이었다(성찰3 테스트렌즈 note): 이 데이터 파일에서
    /// CLAUDE_CONFIG_DIR 이 빠지면 "기본 구성에서는 D5 이전에도 이미 true 였고 변화가 0" 이라는
    /// 문장이 조용히 거짓이 되고, 그 순간 `env_injected` 는 격리 키 없이 열리는 플래그가 된다.
    /// 값 자체가 아니라 **키의 존재**만 본다(경로 표현은 사용자 환경에 따라 바뀔 수 있다).
    #[test]
    fn packaged_claude_spec_carries_account_isolation_key() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/agents.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("동봉 pack 의 agents.json 을 읽을 수 없다({}): {e}", path.display()));
        let v: serde_json::Value = serde_json::from_str(&raw).expect("agents.json 파싱");
        let env = &v["claude"]["env"];
        assert!(
            env.is_object(),
            "claude spec 에 env 맵이 있어야 한다(없으면 env_injected 근거 ①이 무너진다): {env}"
        );
        assert!(
            env.get("CLAUDE_CONFIG_DIR").is_some(),
            "claude spec env 에 CLAUDE_CONFIG_DIR 이 있어야 한다 — 이것이 사라지면 \
             surface.create 의 env 맵이 D5 한 쌍만 남아 env_injected 가 격리 키 없이 참이 된다: {env}"
        );
    }

    /// ★W2/P1-2: master 역할로 surface 를 (재)기동하면 master_claimed_at 이 스탬프돼 approval.sign 이 즉시
    /// 가능해야 한다(부활 master 동결 해제). 비-master 역할은 master_claimed_at 을 건드리지 않는다.
    #[test]
    fn create_surface_master_stamps_claimed_at() {
        let daemon = Daemon::new(isolated_sock("p1-2-master"));
        assert!(daemon.master_claimed_at.lock().unwrap().is_none(), "기동 직후 None");
        // 비-master → 스탬프 없음
        daemon
            .create_surface_with_env(None, Some("sleep 30".into()), None, Some("worker".into()), 24, 80, &[], None)
            .unwrap();
        assert!(daemon.master_claimed_at.lock().unwrap().is_none(), "worker 생성은 master_claimed_at 무영향");
        // master 부활 → 스탬프(approval.sign 동결 해제)
        daemon
            .create_surface_with_env(None, Some("sleep 30".into()), None, Some("master".into()), 24, 80, &[], None)
            .unwrap();
        assert!(daemon.master_claimed_at.lock().unwrap().is_some(),
                "master 부활 시 master_claimed_at 스탬프돼야 approval.sign 가능(P1-2)");
    }

    /// (W1-6 a·d) 계정 config_dir 영속 라운드트립 + 구 topology 하위호환.
    #[test]
    fn w1_topology_persists_config_dir_and_old_compat() {
        let sock = isolated_sock("w1-topo");
        let daemon = Daemon::new(sock.clone());
        let recorded = "/home/x/acct/.cys/claude";
        // restore 경로 모사: override를 넘기면 재해소 없이 그 원값을 그대로 고정한다.
        let s = daemon
            .create_surface_with_env(
                Some("/home/x/wf".into()),
                Some("sleep 30".into()),
                None,
                Some("worker-1".into()),
                24,
                80,
                &[],
                Some(recorded.to_string()),
            )
            .unwrap();
        assert_eq!(
            s.claude_config_dir.lock().unwrap().clone(),
            Some(recorded.to_string()),
            "restore override는 데몬 env 재해소 없이 원값 고정"
        );
        // 영속 → 재로드 라운드트립: 기록된 config_dir이 topology에 살아 있어야 restore가 인라인할 수 있다.
        crate::governance::persist_topology(&daemon);
        let entries = crate::governance::load_topology(&daemon);
        let found = entries
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["role"].as_str() == Some("worker-1"))
            .expect("worker-1 entry 영속");
        assert_eq!(
            found["claude_config_dir"].as_str(),
            Some(recorded),
            "config_dir 영속·재로드"
        );

        // (d) 구 topology 호환: claude_config_dir 필드 없는 topology.json 직접 기록 → 로드 시 엔트리는
        //     살아있고 config_dir=None(부재) → restore가 override None으로 템플릿 기본에 하위호환.
        let dir = state_dir(&sock);
        let old = r#"{"updated_at":1.0,"entries":[{"role":"worker-9","agent":"claude","cwd":"/x"}]}"#;
        std::fs::write(dir.join("topology.json"), old).unwrap();
        let loaded = crate::governance::load_topology(&daemon);
        let e9 = loaded
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["role"].as_str() == Some("worker-9"))
            .expect("구 topology 엔트리 로드");
        assert!(
            e9.get("claude_config_dir")
                .and_then(|v| v.as_str())
                .is_none(),
            "구 topology엔 필드 부재 → None(restore 템플릿 기본 하위호환)"
        );
    }

    #[test]
    fn rc15_dept_logdir_slug_matches_rc13_state_dir() {
        // D7 조건(정합 강제): cys-dept dept_logdir(RC-15)의 Windows 폴더명과 state_dir(RC-13) 슬러그가
        // **동일 규약**이어야 로그(cysd.log)+상태(transcripts.db·feed.jsonl)가 한 폴더로 모인다.
        // dept_logdir(Windows) = %LOCALAPPDATA%\cys\cys-dept-<name> (cys-dept bash·스모크 검증).
        // state_dir(Windows)   = %LOCALAPPDATA%\cys\<pipe_slug(\\.\pipe\cys-dept-<name>)>.
        // 일치 조건: pipe_slug(dept pipe) == "cys-dept-<name>". (2곳 slug 규약 갈라짐 방지 핀.)
        for name in ["dept-3", "dept-future", "dept-1"] {
            let pipe = format!(r"\\.\pipe\cys-dept-{name}");
            assert_eq!(
                pipe_slug(std::path::Path::new(&pipe)),
                format!("cys-dept-{name}"),
                "RC-15 dept_logdir 폴더명 ≠ RC-13 state_dir 슬러그 — 로그/state 폴더 분산 격리결함"
            );
        }
    }

    #[test]
    fn pipe_slug_dept_differs_from_base_for_isolation() {
        // 핵심 불변식: 부서 슬러그 ≠ 기본("cys") → state_dir가 서로 다른 디렉토리 파생(격리 보장).
        let base = pipe_slug(std::path::Path::new(r"\\.\pipe\cys"));
        let d1 = pipe_slug(std::path::Path::new(r"\\.\pipe\cys-dept-1"));
        let d2 = pipe_slug(std::path::Path::new(r"\\.\pipe\cys-dept-2"));
        assert_ne!(d1, base);
        assert_ne!(d2, base);
        assert_ne!(d1, d2, "부서끼리도 서로 다른 상태 디렉토리");
    }

    // ── writer 스레드 누수 회귀 가드 (state.rs run_writer_loop) ──
    // 버그: 자력 종료(셸 EOF) surface는 close_surface를 거치지 않아 write_tx가 surfaces
    // 맵 속 Arc<Surface>에 영구 잔존한다. 구버전 writer 루프는 `while let Ok(req)=recv()`라
    // sender가 살아있는 한 영영 블로킹 → writer 스레드와 그것이 단독 소유한 PTY writer fd가
    // 단조 누수(24/365 데몬의 fd 고갈). 이 테스트는 sender를 *살려둔 채로*(맵 잔존 재현)
    // stop 신호만으로 writer 루프가 종료(=writer drop→fd 회수)됨을 박제한다.
    #[test]
    fn writer_loop_terminates_on_stop_signal_even_with_live_sender() {
        use std::sync::mpsc::sync_channel;

        let (tx, rx) = sync_channel::<WriteReq>(8);
        let stop = Arc::new(AtomicBool::new(false));

        // writer = 메모리 버퍼 (PTY writer 대역). Arc<Mutex>로 스레드와 공유해 사후 검사.
        let sink = Arc::new(Mutex::new(Vec::<u8>::new()));
        struct SharedSink(Arc<Mutex<Vec<u8>>>);
        impl Write for SharedSink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let writer = SharedSink(Arc::clone(&sink));
        let stop_c = Arc::clone(&stop);
        let handle = std::thread::spawn(move || run_writer_loop(writer, rx, stop_c));

        // 평시 동작 불변: 정상 데이터는 그대로 PTY로 전달된다.
        tx.send(WriteReq::Data(b"hello".to_vec())).unwrap();
        // 전달 반영 대기 (recv_timeout 200ms 폴링이라 넉넉히)
        let mut delivered = false;
        for _ in 0..50 {
            if sink.lock().unwrap().as_slice() == b"hello" {
                delivered = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(delivered, "정상 write가 PTY로 전달돼야 한다(평시 동작 불변)");

        // ★핵심: sender(tx)를 *드롭하지 않는다* — 자력 종료 surface의 write_tx가 맵 속
        // Arc에 잔존하는 상황 그대로다. 구버전 recv() 루프라면 여기서 영영 블로킹한다.
        // stop만 세우면 새 루프는 recv_timeout 다음 틱에 이를 보고 종료해야 한다.
        stop.store(true, Ordering::Relaxed);

        // 별도 watcher 스레드로 join을 폴링해 '유한 시간 내 종료'를 단정 (블로킹 join 회피).
        let (done_tx, done_rx) = sync_channel::<()>(1);
        std::thread::spawn(move || {
            handle.join().ok();
            let _ = done_tx.send(());
        });
        let terminated = done_rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .is_ok();
        assert!(
            terminated,
            "stop 신호 후 writer 루프가 종료돼야 한다(sender 잔존에도 좀비 스레드·fd 회수)"
        );

        // sender는 여전히 살아있음(맵 잔존 재현) — 그래도 누수 회수가 성립함을 못 박는다.
        drop(tx);
    }

    // Disconnected(모든 sender drop = close_surface로 Arc 제거) 경로도 즉시 종료해야 한다.
    #[test]
    fn writer_loop_terminates_on_all_senders_dropped() {
        use std::sync::mpsc::sync_channel;
        let (tx, rx) = sync_channel::<WriteReq>(1);
        let stop = Arc::new(AtomicBool::new(false));
        let handle = std::thread::spawn(move || run_writer_loop(std::io::sink(), rx, stop));
        drop(tx); // 모든 sender drop → Disconnected
        let (done_tx, done_rx) = sync_channel::<()>(1);
        std::thread::spawn(move || {
            handle.join().ok();
            let _ = done_tx.send(());
        });
        assert!(
            done_rx
                .recv_timeout(std::time::Duration::from_secs(3))
                .is_ok(),
            "모든 sender drop 시 writer 루프가 종료돼야 한다"
        );
    }

    /// ★(0.14.53 · U229) **등재부 계약 C-1~C-5 를 집행으로 증명한다** — 산문이 아니라 검체다.
    /// 플랫폼을 인자로 받는 관용구(`same_dir_on(…, cfg!(windows))` 와 같은 꼴)로 **맥에서 윈도우 갈래의 교체**를
    /// 집행하고, 비움·멱등·교차 데몬 무접촉·O-1 순서를 모두 관측한다. 끝정리와 **같은 공유 헬퍼**
    /// (`test_drain_created_and_release`)를 쓴다 — 손으로 `take` 를 흉내내지 않는다.
    ///
    /// ⛔이 검체는 "교체했으니 EOF 가 온다"를 주장하지 않는다(unix 는 reader·writer 가 master fd 를 dup 해서
    /// 들고 있어 교체가 EOF 를 만들지 않는다 — `vendor/portable-pty/src/unix.rs:428`·`:437`). 여기서 재는 것은
    /// **등재부 계약**이고, ConPTY EOF 는 Windows 실기 1런의 몫이다.
    #[test]
    fn u229_registry_contract_is_per_daemon_and_drains_once() {
        let dir = std::env::temp_dir().join(format!("cys-u229-reg-{}-{}", std::process::id(), now_epoch() as u64));
        let _ = std::fs::create_dir_all(&dir);
        let a = Daemon::new(dir.join("a.sock"));
        let b = Daemon::new(dir.join("b.sock"));
        let sa = a
            .create_surface(None, Some("sleep 30".into()), None, None, 24, 80)
            .expect("A 좌석");
        let sb = b
            .create_surface(None, Some("sleep 30".into()), None, None, 24, 80)
            .expect("B 좌석");
        let size = |s: &Arc<Surface>| {
            let g = s.master.lock().unwrap_or_else(|e| e.into_inner());
            let p = g.get_size().expect("pty size");
            (p.rows, p.cols)
        };
        let registered = |d: &Arc<Daemon>| -> std::collections::BTreeSet<u64> {
            d.test_created
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter_map(std::sync::Weak::upgrade)
                .map(|s| s.id)
                .collect()
        };
        let created_on_bus = |d: &Arc<Daemon>| -> std::collections::BTreeSet<u64> {
            d.bus
                .replay_after(0)
                .into_iter()
                .filter(|e| e.get("name").and_then(|v| v.as_str()) == Some("surface.created"))
                .filter_map(|e| e.get("surface_id").and_then(|v| v.as_u64()))
                .collect()
        };

        // C-1: 생성이 등재한다 — 데몬마다 자기 좌석 하나씩.
        assert_eq!(registered(&a), [sa.id].into_iter().collect(), "C-1: A 등재부 = A 좌석");
        assert_eq!(registered(&b), [sb.id].into_iter().collect(), "C-1: B 등재부 = B 좌석");
        // C-2 의 O-1: 등재 → 발행 순서이므로 **버스 created ⊆ 등재부**다(유계 버스에서 집합 비교).
        assert!(
            created_on_bus(&a).is_subset(&registered(&a)),
            "O-1 위반: 버스에만 있고 등재부에 없는 좌석이 있다(A)"
        );
        assert!(
            created_on_bus(&b).is_subset(&registered(&b)),
            "O-1 위반: 버스에만 있고 등재부에 없는 좌석이 있다(B)"
        );
        assert_eq!((size(&sa), size(&sb)), ((24, 80), (24, 80)), "전제: 둘 다 실제 master");

        // C-4 + 윈도우 갈래: 끝정리와 같은 공유 헬퍼로 A 만 비우고 해제한다.
        assert_eq!(
            super::test_drain_created_and_release(&a, true),
            (1, 1),
            "C-4: 스냅샷 1건 · 교체 1건"
        );
        assert!(registered(&a).is_empty(), "C-4: take 가 등재부를 비운다(비우는 주체는 하나)");
        assert_eq!(size(&sa), (0, 0), "A 의 master 가 교체됐다(원본이 떨어졌다)");
        // ★C-5: 교차 데몬 무접촉 — 이 검체의 핵심.
        assert_eq!(size(&sb), (24, 80), "C-5: 남의 데몬 좌석 master 를 건드렸다");
        assert_eq!(registered(&b), [sb.id].into_iter().collect(), "C-5: 남의 데몬 등재부가 변했다");

        // C-5(멱등 · 같은 데몬 재호출만 주장한다): 둘째 호출은 스냅샷이 비어 무동작이고 상태를 바꾸지 않는다.
        assert_eq!(super::test_drain_created_and_release(&a, true), (0, 0), "C-5: 재호출은 무동작");
        assert_eq!(size(&sa), (0, 0), "C-5: 재호출이 상태를 바꾸지 않는다");
        assert_eq!(size(&sb), (24, 80), "C-5: 재호출도 남의 데몬을 건드리지 않는다");

        // 끝정리: B 는 손대지 않은 상태로 끝정리에 들어간다(끝정리 자신의 드레인이 플랫폼 값으로 처리한다).
        super::test_stop_daemon(&a);
        super::test_stop_daemon(&b);
        test_rm_rf(&dir);
    }

    /// ★(0.14.53 · U229 · 계약 C-0/C-1 의 기계 보장) 등재부가 **전역으로 옮겨지는 퇴행**과 **순서 조문 위반**을
    /// 소스로 못 박는다(실행 검체는 타이밍이 좋으면 지나갈 수 있으므로 구조는 구조로 증명한다 —
    /// `output_generation_bracket_source_pin` 과 같은 수단).
    #[test]
    fn u229_registry_contract_source_pin() {
        let src = include_str!("state.rs");
        // ① 선언은 `Daemon` 의 `#[cfg(test)]` 필드이고 담는 것은 `Weak` 다.
        assert!(
            src.contains("#[cfg(test)]\n    pub(crate) test_created: Mutex<Vec<std::sync::Weak<Surface>>>,"),
            "C-1: 등재부 선언이 Daemon 의 #[cfg(test)] Weak 필드가 아니다"
        );
        // ② ⛔전역·스레드로컬 금지 — 등재부를 언급하는 **코드** 줄은 static/thread_local 과 섞이지 않는다
        //    (주석·문서 줄은 건너뛴다 — 이 핀이 재는 것은 선언과 접근 코드이고, 산문에는 금지어 자체를 적는다).
        for line in src
            .lines()
            .filter(|l| l.contains("test_created") && !l.trim_start().starts_with("//"))
        {
            assert!(
                !line.contains("static ") && !line.contains("thread_local"),
                "C-1 위반(전역화 퇴행): {line}"
            );
        }
        // ③ 비우는 주체는 하나다 — 등재부에 대한 `mem::take` 는 한 번만 나타난다.
        //    ★바늘을 쪼개 만든다 — 이 줄 자체가 그 패턴을 담으면 핀이 자기를 세어 거짓 적색이 된다.
        let take_needle = format!("std::mem::take(&mut *daemon.{}", "test_created");
        assert_eq!(
            src.matches(take_needle.as_str()).count(),
            1,
            "C-4: 비우는 지점이 하나가 아니다"
        );
        // ④ O-1: 등재(push)가 `surface.created` 발행보다 **앞**이다.
        let push = src.find(".push(Arc::downgrade(&surface));").expect("등재 지점");
        let publish = src.find("            \"surface.created\",").expect("created 발행 지점");
        assert!(push < publish, "O-1: 등재가 발행보다 뒤에 있다(push={push} publish={publish})");
        // ⑤ O-2: 끝정리의 드레인이 `created` 수집보다 뒤, 완료 영수증 대기와 panicking 가드보다 앞이다.
        let collect = src.find("        .filter(|e| e.get(\"name\").and_then(|v| v.as_str()) == Some(\"surface.created\"))")
            .expect("created 수집 지점");
        let drain = src.find("let _ = test_drain_created_and_release(daemon, cfg!(windows));").expect("드레인 호출");
        let deadline = src.find("    for completion in completions {").expect("대기(완료 영수증)");
        let guard = src.find("if std::thread::panicking() {").expect("panicking 가드");
        assert!(
            collect < drain && drain < deadline && deadline < guard,
            "O-2: 자리 순서가 [created 수집 → 드레인 → 대기 → panicking 가드] 가 아니다 \
             (collect={collect} drain={drain} deadline={deadline} guard={guard})"
        );
        // ⑥ 해제는 뮤텍스를 놓은 뒤에 원본을 떨어뜨린다(mem::replace → drop(guard) → drop(old)).
        let rel = src.find("pub(crate) fn test_release_conpty_on").expect("해제 헬퍼");
        let body = &src[rel..];
        let replace = body.find("std::mem::replace(&mut *guard,").expect("replace");
        let dg = body.find("drop(guard);").expect("drop(guard)");
        let doo = body.find("drop(old);").expect("drop(old)");
        assert!(replace < dg && dg < doo, "조건 ④: drop 순서가 replace → drop(guard) → drop(old) 가 아니다");
    }

    /// ★(0.14.42 · 설계 C D5′ · T9) 화면 모드 미러 — ① 헬퍼: 2004h → true · 2004l → false · 1049 전환에도
    /// 유지 · alt_screen 동시 미러 ② 파서 패닉 재초기화 뒤 false ③ 실제 reader: 좌석이 `ESC[?2004h` 를 찍으면
    /// 2 초 안에 `surface.bracketed_paste` 가 true.
    #[test]
    #[cfg_attr(not(unix), ignore = "좌석 명령이 POSIX 셸 문법")]
    fn c_mirror_screen_modes_tracks_bracketed_paste() {
        let dir = std::env::temp_dir().join(format!("cys-c-mirror-{}-{}", std::process::id(), now_epoch() as u64));
        let _ = std::fs::create_dir_all(&dir);
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(None, Some("printf '\\033[?2004h'; sleep 30".into()), None, None, 24, 80)
            .expect("surface");
        // ③ 실제 reader(2 s 폴링).
        let dl = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < dl && !s.bracketed_paste.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(s.bracketed_paste.load(Ordering::Relaxed), "reader 가 2004h 를 미러해야 한다");
        let _ = s.child.lock().unwrap().kill();
        // ① 헬퍼 직접.
        let mut p = vt100::Parser::new(24, 80, SCROLLBACK_LINES);
        p.process(b"\x1b[?2004h");
        mirror_screen_modes(&s, p.screen());
        assert!(s.bracketed_paste.load(Ordering::Relaxed));
        assert!(!s.alt_screen.load(Ordering::Relaxed));
        p.process(b"\x1b[?1049h");
        mirror_screen_modes(&s, p.screen());
        assert!(s.bracketed_paste.load(Ordering::Relaxed), "1049 전환에도 2004 유지");
        assert!(s.alt_screen.load(Ordering::Relaxed), "alt_screen 동시 미러");
        p.process(b"\x1b[?2004l");
        mirror_screen_modes(&s, p.screen());
        assert!(!s.bracketed_paste.load(Ordering::Relaxed), "2004l → false");
        // ② 패닉 재초기화 뒤 false(fresh 파서).
        let mut q = vt100::Parser::new(10, 26, SCROLLBACK_LINES);
        process_chunk_isolated(&mut q, b"\x1b[?2004h", 0);
        mirror_screen_modes(&s, q.screen());
        assert!(s.bracketed_paste.load(Ordering::Relaxed));
        // (0.14.45) row89 시퀀스는 벤더 패치로 더는 패닉하지 않는다 — 시험 훅으로 패닉을 주입한다.
        super::force_parser_panic_once();
        let (_, panicked) = process_chunk_isolated(&mut q, b"\x1b[1;25Ha", 0);
        assert!(panicked, "전제: 파서 패닉 격리 발동");
        mirror_screen_modes(&s, q.screen());
        assert!(!s.bracketed_paste.load(Ordering::Relaxed), "재초기화 → false → 원문(종전) 폴백");
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★(0.14.42 · 설계 C D2 · T2/T3) Inject 백스톱 — 본문 안 CLOSE(`ESC[201~`)·C1 CLOSE·끝 미완성
    /// 이스케이프가 봉투를 조기에 닫지 않는다. 적색(수정 전): CLOSE 2개(본문 것이 봉투를 먼저 닫는다).
    /// 회귀 핀(전후 녹색): 표지 없는 본문은 종전 바이트 그대로(`/clear` 와 같은 꼴).
    #[test]
    fn c_inject_backstop_sanitizes_fence_markers_in_body() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let run = |text: &str| -> Vec<u8> {
            let buf = Arc::new(Mutex::new(Vec::new()));
            let (tx, rx) = sync_channel::<WriteReq>(2);
            let stop = Arc::new(AtomicBool::new(false));
            let w = SharedBuf(Arc::clone(&buf));
            let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
            tx.send(WriteReq::Inject { text: text.into(), cr_delay_ms: 0, clear_first: false, guard: None })
                .unwrap();
            drop(tx);
            handle.join().ok();
            let out = buf.lock().unwrap().clone();
            out
        };
        let count = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).filter(|w| *w == needle).count();
        // T3 회귀 핀: 표지 없는 본문 = 종전 바이트.
        assert_eq!(run("hi"), b"\x1b[200~hi\x1b[201~\r".to_vec());
        assert_eq!(run("/clear"), b"\x1b[200~/clear\x1b[201~\r".to_vec());
        // T2 적색→녹색: 본문 안 CLOSE · C1 CLOSE · 끝 미완성 이스케이프.
        for body in ["M1\x1b[201~M2\nM3", "X1\u{9b}201~X2\nX3", "tail\x1b[1"] {
            let out = run(body);
            assert_eq!(count(&out, b"\x1b[200~"), 1, "OPEN 1개: {body:?} → {:?}", String::from_utf8_lossy(&out));
            assert_eq!(count(&out, b"\x1b[201~"), 1, "CLOSE 1개(본문 것이 봉투를 먼저 닫으면 2개): {body:?}");
            assert_eq!(count(&out, "\u{9b}201~".as_bytes()), 0, "C1 CLOSE 0: {body:?}");
            assert!(out.ends_with(b"\x1b[201~\r"), "CLOSE 는 제출 CR 바로 앞 하나뿐: {body:?}");
        }
        assert_eq!(run("tail\x1b[1"), b"\x1b[200~tail\x1b[201~\r".to_vec(), "끝 미완성 이스케이프 절단");
    }

    /// 불변식 박제: clear_first Inject은 한 writer arm에서 Ctrl-U(선정리)→bracketed paste→CR을
    /// 순서대로 한 단위로 쓴다. 다른 WriteReq가 끼어들 수 없고(원자), 부분 전달(clear만/text만)이
    /// 구조적으로 불가능함을 바이트 순서로 검증한다.
    #[test]
    fn inject_clear_first_emits_ctrl_u_before_paste_then_cr() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(2);
        let stop = Arc::new(AtomicBool::new(false));
        let w = SharedBuf(Arc::clone(&buf));
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        tx.send(WriteReq::Inject {
            text: "hi".into(),
            cr_delay_ms: 0,
            clear_first: true,
            guard: None,
        })
        .unwrap();
        drop(tx); // Disconnected → 루프 종료
        handle.join().ok();

        let out = buf.lock().unwrap().clone();
        let s = String::from_utf8_lossy(&out);
        let cu = out
            .iter()
            .position(|&b| b == 0x15)
            .expect("Ctrl-U(0x15) 선정리가 있어야 한다");
        let paste = s.find("\x1b[200~").expect("bracketed paste 시작이 있어야 한다");
        assert!(cu < paste, "Ctrl-U는 paste보다 먼저여야 한다(클린 라인 보장)");
        assert!(
            s.contains("\x1b[200~hi\x1b[201~"),
            "텍스트가 bracketed paste로 감싸져야 한다 (출력: {s:?})"
        );
        assert!(out.ends_with(b"\r"), "CR로 제출돼야 한다 (출력: {s:?})");
    }

    /// 원자성(비끼어듦) 박제: 같은 채널에 경쟁 WriteReq(Data "X")를 함께 적재해도, clear_first
    /// Inject의 한 줄(Ctrl-U … 첫 CR)은 통째로 연속 — 단일 소비자 writer가 한 req를 끝까지
    /// 처리하므로 경쟁 바이트가 그 사이에 끼어들 수 없다(부분 전달·라인 오염 구조적 차단).
    #[test]
    fn inject_clear_first_is_not_interleaved_by_competing_writereq() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(2);
        let stop = Arc::new(AtomicBool::new(false));
        let w = SharedBuf(Arc::clone(&buf));
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        // 경쟁 적재: clear_first Inject 직후 Data("X")를 같은 채널에 넣는다.
        tx.send(WriteReq::Inject {
            text: "hi".into(),
            cr_delay_ms: 0,
            clear_first: true,
            guard: None,
        })
        .unwrap();
        tx.send(WriteReq::Data(b"X".to_vec())).unwrap();
        drop(tx);
        handle.join().ok();

        let out = buf.lock().unwrap().clone();
        let s = String::from_utf8_lossy(&out);
        let cu = out.iter().position(|&b| b == 0x15).expect("Ctrl-U");
        let cr = out.iter().position(|&b| b == b'\r').expect("CR");
        // Inject의 한 줄(\x15 … 첫 \r)에 경쟁 Data('X')가 끼면 안 된다.
        assert!(
            !out[cu..=cr].contains(&b'X'),
            "경쟁 Data가 clear_first Inject의 한 줄 사이에 끼어들었다 — 원자성 위반 (출력: {s:?})"
        );
        assert!(
            out.ends_with(b"X"),
            "경쟁 Data는 Inject 완료 후에 와야 한다 (출력: {s:?})"
        );
    }

    /// 대조: clear_first=false면 Ctrl-U를 절대 쓰지 않는다(현행 queued/스케줄 동작 보존).
    #[test]
    fn inject_without_clear_first_never_emits_ctrl_u() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(2);
        let stop = Arc::new(AtomicBool::new(false));
        let w = SharedBuf(Arc::clone(&buf));
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        tx.send(WriteReq::Inject {
            text: "hi".into(),
            cr_delay_ms: 0,
            clear_first: false,
            guard: None,
        })
        .unwrap();
        drop(tx);
        handle.join().ok();

        let out = buf.lock().unwrap().clone();
        assert!(
            !out.contains(&0x15),
            "clear_first=false인데 Ctrl-U가 새어나왔다 — 현행 동작 회귀"
        );
    }

    /// ★B2 계약 박제 ①(0.14.24): DataAfter 는 요청한 최소 간격을 **실제로** 기다린 뒤 쓴다.
    /// 이 지연이 사라지면 본문 직후 도착한 제출 CR 이 다시 붙여넣기 처리에 삼켜진다
    /// (Claude Code 2.1.239 입력 훅 · src-tauri e2e 실측 · Anthropic 자체 주입의 10ms 지연).
    /// 지연 0 은 Data 와 동일 동작이어야 한다(비활성 스위치가 살아 있음을 함께 고정).
    #[test]
    fn data_after_waits_the_requested_gap_before_writing() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        const GAP_MS: u64 = 150;
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(2);
        let stop = Arc::new(AtomicBool::new(false));
        let w = SharedBuf(Arc::clone(&buf));
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        let t0 = std::time::Instant::now();
        tx.send(WriteReq::DataAfter { bytes: b"\r".to_vec(), delay_ms: GAP_MS })
            .unwrap();
        drop(tx); // Disconnected → 지연 쓰기를 마친 뒤 루프 종료
        handle.join().ok();
        let elapsed = t0.elapsed();

        assert_eq!(
            buf.lock().unwrap().clone(),
            b"\r".to_vec(),
            "DataAfter 가 바이트를 그대로 쓰지 않았다 — 지연만 하고 내용은 Data 와 같아야 한다"
        );
        assert!(
            elapsed >= std::time::Duration::from_millis(GAP_MS),
            "DataAfter 가 지연 없이 즉시 썼다 ({elapsed:?} < {GAP_MS}ms) — 최소 간격 계약 붕괴"
        );

        // 대조: delay_ms=0 은 Data 동형(비활성 스위치 CYS_CR_MIN_GAP_MS=0 경로의 밑바닥).
        let buf0 = Arc::new(Mutex::new(Vec::new()));
        let (tx0, rx0) = sync_channel::<WriteReq>(2);
        let stop0 = Arc::new(AtomicBool::new(false));
        let w0 = SharedBuf(Arc::clone(&buf0));
        let h0 = std::thread::spawn(move || run_writer_loop(w0, rx0, stop0));
        tx0.send(WriteReq::DataAfter { bytes: b"\r".to_vec(), delay_ms: 0 })
            .unwrap();
        drop(tx0);
        h0.join().ok();
        assert_eq!(buf0.lock().unwrap().clone(), b"\r".to_vec());
    }

    type WriteLog = Arc<Mutex<Vec<(std::time::Instant, Vec<u8>)>>>;

    /// ★B2′ 테스트 보조 — 각 write 의 **시각과 바이트**를 함께 기록한다. 종전 SharedBuf 는
    /// 바이트만 모아서 '순서'는 볼 수 있어도 두 write 사이의 **시간**은 볼 수 없었다. codex
    /// 감사 R1 이 짚은 결함이 바로 그 시간 축에 있었으므로, 그 축을 관측 가능하게 만든다.
    ///
    /// ★B2″(agy 감사 R2-③): 여기에 **신호**를 얹었다. 특정 바이트열이 써지는 **순간** 테스트
    /// 스레드를 깨워, 종전처럼 `sleep(200)` 으로 "그쯤이면 써졌겠지" 를 추측하지 않게 한다.
    /// 추측한 대기는 부하가 걸린 CI 에서 그대로 flaky 가 된다 — 사건을 기다려야 한다.
    struct TimedBuf {
        log: WriteLog,
        /// (기다릴 바이트열, 그 write 시각을 흘려보낼 채널) — try_send 라 writer 는 막히지 않는다.
        notify: Option<(Vec<u8>, std::sync::mpsc::SyncSender<std::time::Instant>)>,
    }
    impl TimedBuf {
        fn new(log: &WriteLog) -> Self {
            Self { log: Arc::clone(log), notify: None }
        }
        fn notifying(
            log: &WriteLog,
            needle: &[u8],
            tx: std::sync::mpsc::SyncSender<std::time::Instant>,
        ) -> Self {
            Self { log: Arc::clone(log), notify: Some((needle.to_vec(), tx)) }
        }
    }
    impl std::io::Write for TimedBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let now = std::time::Instant::now();
            self.log.lock().unwrap().push((now, buf.to_vec()));
            if let Some((needle, tx)) = &self.notify {
                if needle.as_slice() == buf {
                    let _ = tx.try_send(now); // 수신자가 없거나 이미 찼으면 조용히 버린다
                }
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 기록에서 특정 바이트열이 **n 번째**로 써진 시각(0-기반). 없으면 패닉 — 테스트 전제 위반.
    fn nth_write_time(
        log: &[(std::time::Instant, Vec<u8>)],
        needle: &[u8],
        n: usize,
    ) -> std::time::Instant {
        log.iter()
            .filter(|(_, b)| b.as_slice() == needle)
            .nth(n)
            .unwrap_or_else(|| {
                panic!(
                    "기대한 write 가 없다: {:?} #{n} (기록: {:?})",
                    String::from_utf8_lossy(needle),
                    log.iter()
                        .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
                        .collect::<Vec<_>>()
                )
            })
            .0
    }

    /// 기록에서 특정 바이트열이 **처음** 써진 시각.
    fn write_time(
        log: &[(std::time::Instant, Vec<u8>)],
        needle: &[u8],
    ) -> std::time::Instant {
        nth_write_time(log, needle, 0)
    }

    /// ★(0.14.42 · 수정 2회차 F1) 제출 CR 보류 탐침 — 간격을 잔 **뒤** 부르고, `true` 면 CR 한 바이트도 쓰지 않는다
    /// (뒤 요청은 순서대로 계속 나간다 = writer 를 막지 않는다). 표식: 대기 계수는 내리고 쓴 시각은 찍지 않는다. `false`·
    /// `None` 은 종전 바이트. 탐침은 CR 1개당 정확히 한 번 불린다(이벤트 발행 1건의 전제).
    #[test]
    fn f1_submit_cr_withhold_probe_skips_only_the_cr() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::mpsc::sync_channel;
        let run = |withhold: Option<SafetyProbe>| {
            let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
            let (tx, rx) = sync_channel::<WriteReq>(8);
            let stop = Arc::new(AtomicBool::new(false));
            let track = Arc::new(InjectTrack::default());
            let w = TimedBuf::new(&log);
            let t2 = Arc::clone(&track);
            let handle = std::thread::spawn(move || run_writer_loop_tracked(w, rx, stop, Some(t2)));
            tx.send(WriteReq::Program(b"BODY".to_vec())).unwrap();
            track.submit_handed();
            tx.send(WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: 30, withhold }).unwrap();
            tx.send(WriteReq::Data(b"k".to_vec())).unwrap();
            drop(tx);
            handle.join().ok();
            let flat: Vec<u8> = log.lock().unwrap().iter().flat_map(|(_, b)| b.clone()).collect();
            (flat, track.submit_settle_obs(settle_mono_ms(), 2000))
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::clone(&calls);
        let (out, obs) = run(Some(Arc::new(move || {
            c2.fetch_add(1, Ordering::SeqCst);
            true
        })));
        assert_eq!(out, b"BODYk".to_vec(), "보류면 CR 만 빠지고 뒤 요청은 나간다: {:?}", String::from_utf8_lossy(&out));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "탐침은 CR 1개당 한 번");
        assert!(!obs.inflight && obs.pending == 0, "보류한 CR 도 소비로 센다(분리 보류 영구화 0): {obs:?}");
        assert_eq!(obs.since_written_ms, None, "쓰지 않은 CR 은 쓴 시각이 없다: {obs:?}");
        let (out, obs) = run(Some(Arc::new(|| false)));
        assert_eq!(out, b"BODY\rk".to_vec(), "탐침 false 는 종전 바이트");
        assert!(obs.since_written_ms.is_some(), "{obs:?}");
        let (out, _) = run(None);
        assert_eq!(out, b"BODY\rk".to_vec(), "탐침 없음은 종전 바이트");
    }

    /// 2.9: a text's own Return is known as the last write on both plain roads of the writer; anything after it ends that. (The third
    /// road, body and Return in one agent job, is driven in send_settle_tests.rs.)
    #[test]
    fn a7372_a_texts_own_return_is_known_as_the_last_write() {
        let inject = || WriteReq::Inject { text: "BODY".into(), cr_delay_ms: 0, clear_first: false, guard: None };
        let typed = || WriteReq::Program(b"BODY".to_vec());
        let ret = || WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: 0, withhold: None };
        let cases = [
            ("an injected text", vec![inject()], true),
            ("a key after it", vec![inject(), WriteReq::Data(b"\x1b".to_vec())], false),
            ("a second Return after it", vec![inject(), ret()], false),
            ("a typed text and its Return", vec![typed(), ret()], true),
            ("a typed text without a Return", vec![typed()], false),
        ];
        for (what, reqs, last) in cases {
            let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
            let (tx, rx) = std::sync::mpsc::sync_channel::<WriteReq>(8);
            let track = Arc::new(InjectTrack::default());
            track.note_body("BODY", None); // the handler does it for a typed text, the writer for an injected one
            let (w, t2) = (TimedBuf::new(&log), Arc::clone(&track));
            let handle = std::thread::spawn(move || run_writer_loop_tracked(w, rx, Arc::new(AtomicBool::new(false)), Some(t2)));
            reqs.into_iter().for_each(|r| tx.send(r).unwrap());
            drop(tx);
            handle.join().unwrap();
            assert_eq!(track.return_was_last(&track.last_body().unwrap()), last, "{what}");
        }
    }

    /// ★B2′ 핵심 회귀 핀(codex 감사 R1 — 적체 경로 붕괴).
    ///
    /// 종전 B2 는 핸들러가 `last_injected`(= **enqueue 한 시각**)로 잔여를 계산했다. writer 큐에
    /// 선행 요청이 밀려 있으면 이 순서가 성립한다:
    ///   본문 enqueue → (핸들러 시계로) 150ms 경과 → Return enqueue = **무지연 판정** →
    ///   writer 가 그제서야 본문 write → **곧바로** CR write.
    /// 단일 writer 가 보존하는 것은 순서이지 두 실제 write 사이의 시간이 아니다. 그래서
    /// 적체 구간에서 최소 간격이 통째로 0 이 됐다 — 정확히 우리가 막으려던 상황(붙여넣기
    /// 처리 창 안의 CR)이 적체일수록 더 잘 일어난다.
    ///
    /// 이 테스트는 그 상황을 재현한다: 300ms 짜리 선행 요청으로 writer 를 붙들어 두고, 본문을
    /// 큐에 넣은 뒤, **핸들러 기준으로는 이미 150ms 를 넘긴** 200ms 뒤에 제출 CR 을 넣는다.
    /// 계약이 살아 있으면 CR 은 여전히 본문 write 로부터 150ms 이상 떨어져야 한다.
    #[test]
    fn submit_after_gap_measures_from_actual_write_not_handler_enqueue() {
        use std::sync::mpsc::sync_channel;
        const GAP_MS: u64 = 150;

        // ── 신 구현: SubmitAfterGap(writer 실기록 시각 기준) ──────────────
        let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(8);
        let stop = Arc::new(AtomicBool::new(false));
        let w = TimedBuf::new(&log);
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        // ① 적체 — writer 가 300ms 동안 이 요청에 붙들린다(선행 큐 시뮬레이션).
        tx.send(WriteReq::DataAfter { bytes: b"X".to_vec(), delay_ms: 300 })
            .unwrap();
        // ② 본문 — 채널에서 대기하다가 t≈300ms 에야 **실제로** 써진다.
        tx.send(WriteReq::Program(b"BODY".to_vec())).unwrap();
        // ③ 200ms 뒤 제출 CR — 핸들러 시계로는 본문 enqueue 후 이미 150ms 초과다.
        std::thread::sleep(std::time::Duration::from_millis(200));
        tx.send(WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: GAP_MS, withhold: None })
            .unwrap();
        drop(tx);
        handle.join().ok();

        let log = log.lock().unwrap().clone();
        let flat: Vec<u8> = log.iter().flat_map(|(_, b)| b.clone()).collect();
        assert_eq!(
            flat,
            b"XBODY\r".to_vec(),
            "순서가 깨졌다 (출력: {:?})",
            String::from_utf8_lossy(&flat)
        );
        let gap = write_time(&log, b"\r").duration_since(write_time(&log, b"BODY"));
        assert!(
            gap >= std::time::Duration::from_millis(GAP_MS),
            "적체 경로에서 본문↔CR 간격이 붕괴했다: {gap:?} < {GAP_MS}ms — 기준이 writer 실기록 \
             시각이 아니라 핸들러 enqueue 시각으로 되돌아갔다(codex 감사 R1 재발)"
        );

        // ── 부정 대조: 구 구현이 같은 상황에서 만들어내던 산출물 ───────────
        //    종전 B2 의 핸들러는 '본문 enqueue 후 150ms 경과' 로 보고 **무지연 Data** 를 냈다.
        //    그 요청열을 그대로 흘려 보내면 간격이 실제로 무너짐을 남긴다 — 이 대조가 있어야
        //    위 단정이 '우연한 통과'가 아님이 드러난다.
        //
        //    ★B2″(agy 감사 R2-③) flaky 제거: 종전엔 `sleep(200)` 으로 "그쯤이면 BODY 가
        //    써졌겠지" 를 **추측**했다. 부하가 걸리면 그 추측이 틀어져 대조가 거짓 실패한다.
        //    이제 TimedBuf 가 BODY 를 쓰는 **순간** 신호를 보내고, 그 신호를 받자마자 투입한다.
        //    그리고 이 대조는 **CI 의 필수 게이트가 아니다** — 기계가 한가할 때의 재현이다.
        //    스케줄러 기아로 반응이 늦었으면(>100ms) 단정하지 않고 건너뛴다(양성 단정은
        //    sleep 하한이라 결정론이므로 그대로 게이트로 남는다).
        const REACT_BUDGET_MS: u64 = 100;
        let log_old: WriteLog = Arc::new(Mutex::new(Vec::new()));
        let (sig_tx, sig_rx) = sync_channel::<std::time::Instant>(1);
        let (tx2, rx2) = sync_channel::<WriteReq>(8);
        let stop2 = Arc::new(AtomicBool::new(false));
        let w2 = TimedBuf::notifying(&log_old, b"BODY", sig_tx);
        let h2 = std::thread::spawn(move || run_writer_loop(w2, rx2, stop2));
        tx2.send(WriteReq::DataAfter { bytes: b"X".to_vec(), delay_ms: 300 })
            .unwrap();
        tx2.send(WriteReq::Program(b"BODY".to_vec())).unwrap();
        // BODY 가 **실제로 써질 때까지** 블로킹 대기 — 추측 sleep 을 사건 대기로 바꾼다.
        let t_body_signal = sig_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("BODY write 신호가 오지 않았다 — 적체 시뮬레이션 전제 붕괴");
        tx2.send(WriteReq::Data(b"\r".to_vec())).unwrap(); // ← 구 구현의 산출물
        let t_inject = std::time::Instant::now();
        drop(tx2);
        h2.join().ok();

        let log_old = log_old.lock().unwrap().clone();
        let gap_old = write_time(&log_old, b"\r").duration_since(write_time(&log_old, b"BODY"));
        let react = t_inject.duration_since(t_body_signal);
        if react >= std::time::Duration::from_millis(REACT_BUDGET_MS)
            || gap_old >= std::time::Duration::from_millis(REACT_BUDGET_MS)
        {
            eprintln!(
                "[skip] 부정 대조 건너뜀 — 스케줄러 기아(신호→투입 {react:?}, 본문↔CR {gap_old:?} \
                 > {REACT_BUDGET_MS}ms). 대조는 한가할 때의 재현이지 게이트가 아니다."
            );
        } else {
            assert!(
                gap_old < std::time::Duration::from_millis(GAP_MS),
                "부정 대조가 성립하지 않는다 — 무지연 Data 인데 간격이 {gap_old:?} 나왔다. \
                 적체 시뮬레이션이 의도대로 동작하지 않았다는 뜻이므로 위 단정도 신뢰할 수 없다"
            );
        }
    }

    /// ★B2″(agy 감사 R2-①) `Inject` 는 기준점을 찍지 **않는다**.
    ///
    /// Inject 는 자체 cr_delay_ms 뒤 본문→CR 까지 원자로 보낸다. 뒤따르는 제출 Return 은
    /// 이미 그만큼(기본 400ms) 떨어져 있으므로 최소 간격이 보호할 것이 없다. 그런데도 앵커를
    /// 찍으면 큐 배달 직후의 **중복 Enter 만** 아무 이득 없이 늦어진다(B2′ 에서 잘못 넣었다).
    /// 상한 단정은 R2-③ 기준을 따른다 — 간격 2000ms 를 걸고 상한 1000ms 로 '수면 없음'만 본다.
    #[test]
    fn inject_does_not_become_a_submit_gap_anchor() {
        use std::sync::mpsc::sync_channel;
        const GAP_MS: u64 = 2000;
        const CEILING_MS: u64 = 1000;
        let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(4);
        let stop = Arc::new(AtomicBool::new(false));
        let w = TimedBuf::new(&log);
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        tx.send(WriteReq::Inject { text: "hi".into(), cr_delay_ms: 0, clear_first: false, guard: None })
            .unwrap();
        let t_enqueue = std::time::Instant::now();
        tx.send(WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: GAP_MS, withhold: None })
            .unwrap();
        drop(tx);
        handle.join().ok();

        let log = log.lock().unwrap().clone();
        // CR 이 둘이다: #0 = Inject 가 넣은 제출 CR, #1 = 뒤이은 SubmitAfterGap 의 CR.
        let took = nth_write_time(&log, b"\r", 1).duration_since(t_enqueue);
        assert!(
            took < std::time::Duration::from_millis(CEILING_MS),
            "Inject 뒤 제출 Return 이 {took:?} 늦춰졌다(≥{GAP_MS}ms 수면 발생) — Inject 가 \
             기준점을 찍고 있다. 큐 배달 직후 중복 Enter 만 이유 없이 느려진다"
        );
    }

    /// ★B2″(agy 감사 R2-④) 연속 제출 Return 간격 — CR 자신도 기준점이므로 두 번째 Return 이
    /// 첫 번째와 붙어 나가지 않는다. 붙어 나가면 두 번째가 붙여넣기 처리 창에 다시 삼켜진다.
    /// 하한 단정이라 결정론이다(sleep 은 "적어도" 를 보장한다).
    #[test]
    fn consecutive_submits_keep_the_gap_between_returns() {
        use std::sync::mpsc::sync_channel;
        const GAP_MS: u64 = 150;
        let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(8);
        let stop = Arc::new(AtomicBool::new(false));
        let w = TimedBuf::new(&log);
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        tx.send(WriteReq::Program(b"BODY".to_vec())).unwrap();
        for _ in 0..2 {
            tx.send(WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: GAP_MS, withhold: None })
                .unwrap();
        }
        drop(tx);
        handle.join().ok();

        let log = log.lock().unwrap().clone();
        let flat: Vec<u8> = log.iter().flat_map(|(_, b)| b.clone()).collect();
        assert_eq!(flat, b"BODY\r\r".to_vec(), "순서/개수가 어긋났다");
        let t_body = write_time(&log, b"BODY");
        let t_cr1 = nth_write_time(&log, b"\r", 0);
        let t_cr2 = nth_write_time(&log, b"\r", 1);
        let gap1 = t_cr1.duration_since(t_body);
        let gap2 = t_cr2.duration_since(t_cr1);
        assert!(
            gap1 >= std::time::Duration::from_millis(GAP_MS),
            "본문↔첫 CR 간격 {gap1:?} < {GAP_MS}ms"
        );
        assert!(
            gap2 >= std::time::Duration::from_millis(GAP_MS),
            "CR↔CR 간격 {gap2:?} < {GAP_MS}ms — 연속 제출 Return 이 뭉쳐 나간다(쓴 CR 이 \
             기준점을 갱신하지 않는다는 뜻)"
        );
    }

    /// ★B2′: 이 writer 가 프로그램 본문을 쓴 적이 없으면 늦출 근거가 없다 → 즉시 쓴다.
    /// (사람만 타이핑하던 pane 에 온 Return 이 공연히 늦어지면 대화가 굼떠진다.)
    ///
    /// ★B2″(agy 감사 R2-③) 상한 단정 robust 화: 종전은 `min_gap 150 · 상한 100ms` 라 여유가
    /// 50ms 뿐이었다 — 부하가 걸린 CI 에서 스케줄링 잡음만으로 거짓 실패한다. 이제 간격을
    /// **2000ms** 로 키우고 상한을 **1000ms** 로 둔다. 증명하려는 명제는 "빠르다"가 아니라
    /// **"2초 수면이 일어나지 않았다"** 이고, 그 명제에는 1초의 잡음 여유가 붙는다.
    #[test]
    fn submit_after_gap_is_immediate_without_a_preceding_program_write() {
        use std::sync::mpsc::sync_channel;
        const GAP_MS: u64 = 2000; // 수면이 일어났다면 반드시 이만큼 걸린다
        const CEILING_MS: u64 = 1000; // 수면이 없었음을 판정하는 상한(잡음 여유 1초)
        let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(4);
        let stop = Arc::new(AtomicBool::new(false));
        let w = TimedBuf::new(&log);
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        // 사람 키(Data)는 기준점을 찍지 않는다 — Program 이 아니므로 여전히 '본문 없음'이다.
        tx.send(WriteReq::Data(b"typed".to_vec())).unwrap();
        let t0 = std::time::Instant::now();
        tx.send(WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: GAP_MS, withhold: None })
            .unwrap();
        drop(tx);
        handle.join().ok();

        let log = log.lock().unwrap().clone();
        let took = write_time(&log, b"\r").duration_since(t0);
        assert!(
            took < std::time::Duration::from_millis(CEILING_MS),
            "프로그램 본문이 선행하지 않았는데 CR 이 {took:?} 늦춰졌다(≥{GAP_MS}ms 수면 발생) — \
             사람 키(Data)가 기준점을 찍고 있다는 뜻이다(Program 과 Data 의 분리 붕괴)"
        );
    }

    /// ★B2′: 기준점이 있을 때의 잔여 계산 — 갓 쓴 직후·부분 경과·이미 초과 세 경우.
    /// 계약은 언제나 하나다: **본문 write 와 CR write 사이가 min_gap 이상**. 이미 지난
    /// 뒤라면 더 자지 않는다(하한이지 상한이 아니다).
    #[test]
    fn submit_after_gap_enforces_gap_from_program_write_and_never_overwaits() {
        use std::sync::mpsc::sync_channel;
        const GAP_MS: u64 = 150;
        // (테스트 이름, 본문 write 뒤 CR 을 넣기까지 테스트 스레드가 기다릴 시간)
        for (why, wait_ms) in [("갓 쓴 직후", 0u64), ("부분 경과(50ms)", 50)] {
            let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
            let (tx, rx) = sync_channel::<WriteReq>(4);
            let stop = Arc::new(AtomicBool::new(false));
            let w = TimedBuf::new(&log);
            let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
            tx.send(WriteReq::Program(b"BODY".to_vec())).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(wait_ms));
            tx.send(WriteReq::SubmitAfterGap { bytes: b"\r".to_vec(), min_gap_ms: GAP_MS, withhold: None })
                .unwrap();
            drop(tx);
            handle.join().ok();

            let log = log.lock().unwrap().clone();
            let gap = write_time(&log, b"\r").duration_since(write_time(&log, b"BODY"));
            assert!(
                gap >= std::time::Duration::from_millis(GAP_MS),
                "{why}: 본문↔CR 간격 {gap:?} < {GAP_MS}ms"
            );
        }

        // 이미 min_gap 을 넘긴 뒤 → 추가 대기 없이 즉시(과잉 지연 금지).
        // ★B2″(agy 감사 R2-③) 상한 단정 robust 화: 상한이 min_gap 보다 **충분히 작아야**
        //   '수면 없음'이 증명된다. 종전 `min_gap 150 · sleep 200 · 상한 100ms` 는 여유가
        //   50ms 뿐이었다. 이제 `min_gap 400 · 선행 sleep 500 · 상한 300ms` — 잘못 잤다면
        //   최대 400ms 가 걸리므로 300ms 상한에 반드시 걸리고, 정상 경로에는 300ms 의
        //   스케줄링 잡음 여유가 생긴다.
        const OVERWAIT_GAP_MS: u64 = 400;
        const OVERWAIT_CEILING_MS: u64 = 300;
        let log: WriteLog = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(4);
        let stop = Arc::new(AtomicBool::new(false));
        let w = TimedBuf::new(&log);
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        tx.send(WriteReq::Program(b"BODY".to_vec())).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500)); // > OVERWAIT_GAP_MS
        let t_enqueue = std::time::Instant::now();
        tx.send(WriteReq::SubmitAfterGap {
            bytes: b"\r".to_vec(),
            min_gap_ms: OVERWAIT_GAP_MS,
            withhold: None,
        })
        .unwrap();
        drop(tx);
        handle.join().ok();

        let log = log.lock().unwrap().clone();
        let took = write_time(&log, b"\r").duration_since(t_enqueue);
        assert!(
            took < std::time::Duration::from_millis(OVERWAIT_CEILING_MS),
            "이미 {OVERWAIT_GAP_MS}ms 가 지났는데 CR 이 또 {took:?} 늦춰졌다 — 하한이어야 할 \
             간격이 상한처럼 동작한다(모든 제출이 매번 느려진다)"
        );
    }

    /// ★(0.14.42 · H3 간격 경쟁) 인계 표식의 생애 — 실제 표식판 writer 루프로 잰다. ① 넘긴 뒤 writer 가 집기 전(선행 쓰기
    /// 적체)에는 `busy_within` 이 거짓이어도(종전 빈틈) `handoff_pending` 이 참 ② arm 이 끝 CR 을 쓰면 풀리고 간격은
    /// 종전 `done_at` 이 잰다 ③ 인계 실패 되돌림 ④ 되돌림은 뒤에 덮은 표식을 건드리지 않는다 ⑤ 표식은 `active` 를
    /// 세우지 않는다(H0 자기 붙여넣기 귀속 무변경).
    /// ★(0.14.56 · R2 D-4) 전제는 시계가 아니라 구성으로 선다 — 선행 쓰기 적체는 검체가 쥔 문(`GateWriter`)이고, writer 가
    /// 그 arm 안에서 막힌 것을 확인한 뒤에만 Inject 를 넘긴다(FIFO 단일 소비자 ⇒ 문이 닫힌 동안 begin 불가). arm 의 끝은
    /// `join()` 이 증명한다. 종전 판(DataAfter 300ms · 수면 50+50ms · 대기 3s)은 러너가 검체 스레드를 200ms 넘게 재우면
    /// 전제 단언이 적색이었다(0.14.55 attempt 3 · R2-REPORT §4·§7).
    #[test]
    fn inject_track_handoff_pending_until_an_arm_ends() {
        use std::sync::mpsc::{channel, sync_channel, Sender};
        type Gate = Arc<(Mutex<bool>, std::sync::Condvar)>;
        /// 첫 write(선행 쓰기)에서 `entered` 를 알리고 문이 열릴 때까지 막히는 싱크 — 그 뒤의 쓰기는 그대로 흘린다.
        struct GateWriter {
            entered: Option<Sender<()>>,
            gate: Gate,
        }
        impl std::io::Write for GateWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if let Some(entered) = self.entered.take() {
                    entered.send(()).unwrap();
                    let (open, cv) = &*self.gate;
                    let mut g = open.lock().unwrap();
                    while !*g {
                        g = cv.wait(g).unwrap();
                    }
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        /// 문을 여는 유일한 자리 — 단언이 먼저 실패해 풀려도 writer 가 문에 갇힌 채 남지 않는다.
        struct OpenOnDrop(Gate);
        impl Drop for OpenOnDrop {
            fn drop(&mut self) {
                let (open, cv) = &*self.0;
                *open.lock().unwrap_or_else(|e| e.into_inner()) = true;
                cv.notify_all();
            }
        }
        let ms = std::time::Duration::from_millis;
        let track = Arc::new(InjectTrack::default());
        assert!(track.handoff_pending().is_none(), "빈 좌석");
        let (tx, rx) = sync_channel::<WriteReq>(8);
        let stop = Arc::new(AtomicBool::new(false));
        let t2 = Arc::clone(&track);
        let gate: Gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let (entered_tx, entered_rx) = channel();
        let sink = GateWriter { entered: Some(entered_tx), gate: Arc::clone(&gate) };
        let opener = OpenOnDrop(gate);
        let handle = std::thread::spawn(move || run_writer_loop_tracked(sink, rx, stop, Some(t2)));
        // ① 선행 쓰기를 넘기고 writer 가 그 arm 안에서 문에 막힌 것을 확인한다 — 이 뒤로 넘긴 Inject 는 문이 열리기 전에
        //    begin 할 수 없으므로 아래 세 전제는 검체 스레드가 얼마나 늦든 참이다(수면 0).
        tx.send(WriteReq::Data(b"x".to_vec())).unwrap();
        entered_rx.recv().unwrap();
        let _mark = track.note_handoff();
        tx.send(WriteReq::Inject { text: "행".into(), cr_delay_ms: 0, clear_first: false, guard: None }).unwrap();
        assert!(!track.busy_within(std::time::Duration::MAX), "전제: writer 가 아직 집지 않았다(begin 전 — 종전 판정의 빈틈)");
        assert!(track.handoff_pending().is_some(), "넘겼으나 writer 가 집기 전인 창을 비웠다");
        assert!(!track.stuck_over(ms(0)), "인계 표식이 active 를 세웠다(H0 자기 붙여넣기 귀속 오염)");
        // ② 문을 열고 채널을 닫은 뒤 join — writer 는 남은 요청을 FIFO 로 다 쓴 뒤에야 끝나므로 join 반환 = Inject arm 의 end() 뒤다.
        drop(opener);
        drop(tx);
        handle.join().unwrap();
        assert!(track.handoff_pending().is_none(), "arm 이 끝났는데 인계 대기가 풀리지 않았다");
        let handed = track.handed_at.lock().unwrap().cur.expect("인계 표식").at;
        let done = (*track.done_at.lock().unwrap()).expect("끝난 arm 의 done_at");
        assert!(done >= handed, "인계를 푼 것은 인계 뒤에 끝난 arm 의 done_at 이어야 한다");
        assert!(track.busy_within(std::time::Duration::MAX), "끝난 직후 간격은 done_at 이 잰다(빈틈 0)");
        // ③④ 는 writer·채널을 쓰지 않는 InjectTrack 표식 상태 점검이라 writer 가 끝난(join) 뒤에 돌아도 같다.
        // ③ 인계 실패 되돌림 — 종전 표식(이미 끝난 인계)으로 돌아간다.
        let m = track.note_handoff();
        assert!(track.handoff_pending().is_some());
        track.undo_handoff(m);
        assert!(track.handoff_pending().is_none(), "인계 실패인데 대기가 남았다(다음 행이 막힌다)");
        // ④ 되돌림 사이에 다른 인계가 덮었으면 그 표식을 지우지 않는다.
        let stale = track.note_handoff();
        let _newer = track.note_handoff();
        track.undo_handoff(stale);
        assert!(track.handoff_pending().is_some(), "뒤 인계의 표식을 앞 인계의 되돌림이 지웠다");
    }

    /// ★B2 계약 박제 ②(0.14.24): writer 는 **단일 소비자**라 DataAfter 가 자는 동안 뒤따라
    /// 적재된 쓰기가 앞지를 수 없다. 이 순서 보존이 B2 의 안전 근거 전체다 — 지연이 순서를
    /// 뒤집는다면 제출 CR 이 다음 명령 뒤에 떨어져 엉뚱한 것을 실행시킨다.
    #[test]
    fn data_after_preserves_order_against_following_write() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(4);
        let stop = Arc::new(AtomicBool::new(false));
        let w = SharedBuf(Arc::clone(&buf));
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        // 지연 CR 을 먼저 적재하고, 자는 동안 곧바로 후속 Data 를 적재한다.
        tx.send(WriteReq::DataAfter { bytes: b"\r".to_vec(), delay_ms: 120 })
            .unwrap();
        tx.send(WriteReq::Data(b"X".to_vec())).unwrap();
        drop(tx);
        handle.join().ok();

        let out = buf.lock().unwrap().clone();
        assert_eq!(
            out,
            b"\rX".to_vec(),
            "지연 CR 뒤에 적재한 바이트가 CR 을 추월했다 — 단일 소비자 순서 보존 위반 \
             (출력: {:?})",
            String::from_utf8_lossy(&out)
        );
    }

    #[test]
    fn sibling_cli_path_uses_platform_extension() {
        // 회귀 박제: 데몬이 형제 CLI를 spawn할 때 플랫폼별 실행파일명을 써야 한다.
        // (버그였던 무확장자 "cys" 하드코딩은 Windows에서 cys.exe를 못 찾아
        //  node-recover·launch-agent 자동 기동이 전부 실패했다 — cys.rs·main.rs와 동일 패턴이어야 함.)
        let p = sibling_cli_path();
        let want = if cfg!(windows) { "cys.exe" } else { "cys" };
        assert_eq!(
            p.file_name().and_then(|s| s.to_str()),
            Some(want),
            "sibling CLI 파일명이 플랫폼 규약과 어긋남: {}",
            p.display()
        );
    }

    #[test]
    fn windows_exec_flag_matches_shell_family() {
        // 회귀 박제: create_surface의 Windows 분기가 -Command를 하드코딩하면
        // CYS_SHELL=cmd.exe일 때 `cmd.exe -Command <c>`가 되어 명령이 깨졌다.
        // 셸 계열별로 올바른 인라인 명령 플래그를 선택해야 한다.
        // cmd.exe 계열 → /C
        assert_eq!(windows_exec_flag("cmd.exe"), "/C");
        assert_eq!(windows_exec_flag("cmd"), "/C");
        assert_eq!(windows_exec_flag("CMD.EXE"), "/C");
        assert_eq!(windows_exec_flag(r"C:\Windows\System32\cmd.exe"), "/C");
        // PowerShell 계열 → -Command (기본/하위호환)
        assert_eq!(windows_exec_flag("powershell.exe"), "-Command");
        assert_eq!(windows_exec_flag("pwsh.exe"), "-Command");
        assert_eq!(windows_exec_flag("pwsh"), "-Command");
        assert_eq!(
            windows_exec_flag(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            "-Command"
        );
        // 그 외(알 수 없는 셸)는 PowerShell 기본값으로 둔다 — 기존 동작 보존.
        assert_eq!(windows_exec_flag("something.exe"), "-Command");
    }

    #[test]
    fn ansi_incomplete_esc_alone() {
        // ESC 단독은 항상 미완성 (다음 청크와 합쳐야 함)
        assert!(ansi_incomplete(b"\x1b"));
    }

    #[test]
    fn ansi_incomplete_csi() {
        // CSI 종결바이트(0x40-0x7e) 없으면 미완성
        assert!(ansi_incomplete(b"\x1b[")); // 파라미터/종결 미도착
        assert!(ansi_incomplete(b"\x1b[0")); // 숫자만, 종결 미도착
        assert!(ansi_incomplete(b"\x1b[1;31")); // SGR 진행 중
        // 종결바이트 도착 → 완성
        assert!(!ansi_incomplete(b"\x1b[A")); // 커서 이동
        assert!(!ansi_incomplete(b"\x1b[0m")); // SGR reset (m=0x6d)
        assert!(!ansi_incomplete(b"\x1b[2J")); // 화면 클리어
    }

    #[test]
    fn ansi_incomplete_osc() {
        // OSC는 BEL(0x07) 또는 ST(ESC \)로 종료
        assert!(ansi_incomplete(b"\x1b]")); // 미종료
        assert!(ansi_incomplete(b"\x1b]0;title")); // 종료자 미도착
        // BEL 종료 → 완성
        assert!(!ansi_incomplete(b"\x1b]0;title\x07"));
        // ST(ESC \) 종료 → 완성
        assert!(!ansi_incomplete(b"\x1b]0;title\x1b\\"));
    }

    #[test]
    fn ansi_incomplete_two_byte_sequences() {
        // CSI/OSC가 아닌 2바이트 ESC 시퀀스는 완결로 간주
        assert!(!ansi_incomplete(b"\x1bM")); // RI (reverse index)
        assert!(!ansi_incomplete(b"\x1b=")); // keypad mode
        assert!(!ansi_incomplete(b"\x1bO")); // SS3 도입부도 여기선 완결 취급
    }

    #[test]
    fn ansi_incomplete_csi_boundary_terminators() {
        // CSI 종결 판정은 0x40-0x7e '범위'다 — 경계값을 정확히 박제.
        // 0x40('@')·0x7e('~')는 종결바이트 → 완성. 0x3f('?')는 범위 미만 → 미완성.
        assert!(!ansi_incomplete(b"\x1b[@")); // 0x40 = 하한 종결바이트
        assert!(!ansi_incomplete(b"\x1b[6~")); // 0x7e = 상한 종결바이트 (PageDown 등)
        assert!(ansi_incomplete(b"\x1b[?2004")); // '?'(0x3f)·숫자는 파라미터, 종결 아직
        assert!(!ansi_incomplete(b"\x1b[?2004h")); // 'h'(0x68) 종결 → 완성 (bracketed paste on)
        // 파라미터에 종결범위 바이트가 섞이면 그 지점에서 완성으로 본다 (any() 의미 박제)
        assert!(!ansi_incomplete(b"\x1b[1A")); // 'A'(0x41) 종결
    }

    #[test]
    fn ansi_incomplete_osc_st_requires_full_two_bytes() {
        // OSC ST는 정확히 ESC '\\' 2바이트 윈도여야 완성. ESC만(끝에) 오면 미완성 유지.
        assert!(ansi_incomplete(b"\x1b]0;t\x1b")); // ST의 ESC만 도착, '\\' 미도착 → 미완성
        assert!(!ansi_incomplete(b"\x1b]0;t\x1b\\")); // 완전한 ST → 완성
        // BEL(0x07)이 payload 어디든 있으면 완성 (contains 의미)
        assert!(!ansi_incomplete(b"\x1b]52;c;data\x07"));
        // ST도 BEL도 없는 긴 OSC는 미완성 (다음 청크 대기)
        assert!(ansi_incomplete(b"\x1b]8;;https://example.com"));
    }

    // ---- (B2) OSC 9/99/777 데스크톱 알림 파서 ----

    /// OSC 9 = 단순 알림. title 없음(빈 문자열), body=payload 전체.
    #[test]
    fn osc_9_notify() {
        assert_eq!(
            parse_osc_notification(b"\x1b]9;build done\x07"),
            Some((String::new(), "build done".to_string()))
        );
        // ST 종결도 동일
        assert_eq!(
            parse_osc_notification(b"\x1b]9;build done\x1b\\"),
            Some((String::new(), "build done".to_string()))
        );
    }

    /// OSC 9;4;... = ConEmu 진행률 → 알림 아님(None). 회귀 박제: 진행률을 알림으로 오발화 금지.
    #[test]
    fn osc_9_progress_ignored() {
        assert_eq!(parse_osc_notification(b"\x1b]9;4;50\x07"), None);
        assert_eq!(parse_osc_notification(b"\x1b]9;4\x07"), None);
        // 빈 payload도 None
        assert_eq!(parse_osc_notification(b"\x1b]9;\x07"), None);
    }

    /// OSC 777;notify;title;body — iTerm2/kitty 계열. notify가 아니면 None.
    #[test]
    fn osc_777() {
        assert_eq!(
            parse_osc_notification(b"\x1b]777;notify;\xed\x85\x8c\xec\x8a\xa4\xed\x8a\xb8;\xeb\xb3\xb8\xeb\xac\xb8\x07"),
            Some(("테스트".to_string(), "본문".to_string()))
        );
        // notify 아닌 서브커맨드는 알림 아님
        assert_eq!(parse_osc_notification(b"\x1b]777;precmd\x07"), None);
    }

    /// OSC 99 = kitty desktop notification. 1차 범위: metadata 무시, 평문 payload만.
    #[test]
    fn osc_99_plain() {
        // 99;<metadata>;<payload> — 마지막 ';' 뒤를 payload로
        assert_eq!(
            parse_osc_notification(b"\x1b]99;i=1;hello\x07"),
            Some((String::new(), "hello".to_string()))
        );
        // metadata 없는 단순형
        assert_eq!(
            parse_osc_notification(b"\x1b]99;hello\x07"),
            Some((String::new(), "hello".to_string()))
        );
    }

    /// drain_complete_osc: 완성 시퀀스만 추출·소비, 미완성 꼬리는 carry에 보존(청크 경계 박제).
    #[test]
    fn drain_osc_keeps_incomplete_tail() {
        // 완성 1개 + 미완성 1개 → 1개 추출, 미완성은 carry에 남음
        let mut carry: Vec<u8> = b"\x1b]9;done\x07\x1b]777;notify;t".to_vec();
        let out = drain_complete_osc(&mut carry);
        assert_eq!(out, vec![(String::new(), "done".to_string())]);
        assert_eq!(carry, b"\x1b]777;notify;t".to_vec()); // 미완성 꼬리 보존
        // 다음 청크로 종결자 도착 → 추출 완료, carry 비움
        carry.extend_from_slice(b";b\x07");
        let out2 = drain_complete_osc(&mut carry);
        assert_eq!(out2, vec![("t".to_string(), "b".to_string())]);
        assert!(carry.is_empty());
        // OSC 사이 비-OSC 노이즈는 버려진다(추출 전용)
        let mut noisy: Vec<u8> = b"plain\x1b]9;x\x07more".to_vec();
        let out3 = drain_complete_osc(&mut noisy);
        assert_eq!(out3, vec![(String::new(), "x".to_string())]);
        assert!(noisy.is_empty()); // 미완성 OSC 없음 → 전부 소비
    }

    // ---- ingest_output 라인분할 상태기계 (state.rs:627) ----
    // Surface/Daemon(PTY 인프라) 결합으로 실 함수 직접 구동이 비싸 fragile하므로,
    // 라인분할 핵심(IngestState의 carry·pending_cr·partial만 다루는 순수 변환)을
    // 프로덕션과 1:1로 미러링한 헬퍼로 경계 불변식을 박제한다.
    // 미러는 ingest_output 본문(carry hold → ESC cut → UTF-8 cut → char 루프)을
    // strip_ansi 직전까지 동일하게 재현 — 프로덕션 분기가 바뀌면 함께 갱신해야 한다.
    fn ingest_step(st: &mut IngestState, chunk: &[u8], out: &mut Vec<String>) {
        st.carry.extend_from_slice(chunk);
        let mut cut = st.carry.len();
        if let Some(esc) = st.carry.iter().rposition(|&b| b == 0x1b) {
            let tail = &st.carry[esc..];
            if tail.len() < 128 && ansi_incomplete(tail) {
                cut = esc;
            }
        }
        cut = match std::str::from_utf8(&st.carry[..cut]) {
            Ok(_) => cut,
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => cut,
        };
        if cut == 0 {
            return;
        }
        let stripped = strip_ansi_escapes::strip(&st.carry[..cut]);
        st.carry.drain(..cut);
        let text = String::from_utf8_lossy(&stripped);
        for ch in text.chars() {
            if st.pending_cr {
                st.pending_cr = false;
                if ch == '\n' {
                    out.push(std::mem::take(&mut st.partial));
                    continue;
                }
                st.partial.clear();
            }
            match ch {
                '\n' => out.push(std::mem::take(&mut st.partial)),
                '\r' => st.pending_cr = true,
                _ => {
                    if st.partial.len() < 8192 {
                        st.partial.push(ch);
                    }
                }
            }
        }
    }

    fn fresh() -> IngestState {
        IngestState {
            carry: Vec::new(),
            pending_cr: false,
            partial: String::new(),
        }
    }

    #[test]
    fn ingest_lf_splits_lines_and_holds_partial() {
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, b"hello\nworld", &mut out);
        assert_eq!(out, vec!["hello".to_string()]);
        // "world"는 개행 없으니 partial로 보류 (완성 라인 아님)
        assert_eq!(st.partial, "world");
        out.clear();
        ingest_step(&mut st, b"!\n", &mut out);
        assert_eq!(out, vec!["world!".to_string()]);
        assert_eq!(st.partial, "");
    }

    #[test]
    fn strip_removes_cr_and_tab_so_pending_cr_branch_is_dead() {
        // ★R3 발견: strip_ansi_escapes(v0.2.1, vte 기반)는 char 루프에 닿기 전에
        // CR(\r)·TAB(\t)을 모두 제거한다. 따라서 ingest_output의 pending_cr/CRLF/
        // 단독CR-덮어쓰기 분기(state.rs:652-664)는 사실상 '데드코드'다 — 진행바
        // 덮어쓰기 보호는 이 경로로는 동작하지 않고, strip이 프레임을 단순 연결한다.
        // (실제 터미널 렌더는 별도 vt100 parser.process가 정확히 처리 → 사용자 영향 없음)
        // 데드코드는 절대규칙상 '발견 시 보고하되 삭제하지 않는다' → 본 테스트로 '왜
        // pending_cr가 영영 true가 안 되는가'를 박제해, strip 동작이 바뀌면(=분기가
        // 되살아나면) 빨간불로 알린다.
        assert_eq!(strip("a\r\nb"), b"a\nb"); // CRLF → CR 제거, LF만 남음
        assert_eq!(strip("10%\r20%"), b"10%20%"); // 단독 CR 제거 (덮어쓰기 아님)
        assert_eq!(strip("abc\r"), b"abc"); // 꼬리 CR 제거
        assert_eq!(strip("a\tb"), b"ab"); // TAB도 제거됨
    }

    fn strip(s: &str) -> Vec<u8> {
        strip_ansi_escapes::strip(s.as_bytes())
    }

    #[test]
    fn ingest_crlf_yields_one_line_no_blank() {
        // strip이 CR을 제거하므로 CRLF는 LF 한 번 — 빈 줄 끼임 없이 단일 줄바꿈.
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, b"a\r\nb\r\n", &mut out);
        assert_eq!(out, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(st.partial, "");
        // CR이 청크 끝에 걸려도(strip 후 사라짐) pending_cr는 절대 set되지 않는다 —
        // \r은 char 루프에 도달하지 못하기 때문.
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, b"a\r", &mut out);
        assert!(out.is_empty());
        assert!(!st.pending_cr); // ★데드코드 확증: \r은 strip돼 분기 미진입
        assert_eq!(st.partial, "a");
        ingest_step(&mut st, b"\nb", &mut out);
        assert_eq!(out, vec!["a".to_string()]);
        assert_eq!(st.partial, "b");
    }

    #[test]
    fn ingest_lone_cr_is_stripped_frames_concatenate() {
        // ★R3 발견의 사용자 가시 결과: 진행바 프레임이 '덮어쓰기'가 아니라 '연결'된다.
        // (코드 주석은 덮어쓰기를 의도하나 strip이 CR을 먼저 지워 무력화됨 — 데드코드)
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, b"10%\r20%\r100%\n", &mut out);
        assert_eq!(out, vec!["10%20%100%".to_string()]); // 연결됨 (덮어쓰기 아님)
        assert_eq!(st.partial, "");
        // 청크 경계를 가로지르는 CR도 동일하게 연결
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, b"loading...", &mut out);
        assert_eq!(st.partial, "loading...");
        ingest_step(&mut st, b"\rdone\n", &mut out);
        assert_eq!(out, vec!["loading...done".to_string()]);
    }

    #[test]
    fn ingest_holds_utf8_multibyte_tail_across_chunks() {
        // 한글 '가' = E0 B0 80 (3바이트). 청크가 중간에서 잘려도 깨진 문자가 새지 않는다.
        let ga = "가".as_bytes(); // [0xea, 0xb0, 0x80]
        assert_eq!(ga.len(), 3);
        let mut st = fresh();
        let mut out = Vec::new();
        // 첫 2바이트만 도착 — 미완성 멀티바이트는 carry에 보류, 출력 없음
        ingest_step(&mut st, &ga[..2], &mut out);
        assert!(out.is_empty());
        assert_eq!(st.partial, ""); // 깨진 char가 partial에 들어가지 않음
        assert_eq!(st.carry.len(), 2); // 꼬리 보류
        // 나머지 바이트 + 개행 → 온전한 '가' 완성
        let mut rest = ga[2..].to_vec();
        rest.push(b'\n');
        ingest_step(&mut st, &rest, &mut out);
        assert_eq!(out, vec!["가".to_string()]);
        assert!(st.carry.is_empty());
    }

    #[test]
    fn ingest_holds_incomplete_esc_then_strips_when_complete() {
        // 미완성 CSI가 청크 끝에 걸리면 보류 → 다음 청크와 합쳐 strip
        let mut st = fresh();
        let mut out = Vec::new();
        // "X" + 미완성 SGR("\x1b[1;31") — 종결바이트 미도착이라 ESC부터 보류.
        // ESC 앞의 "X"는 strip 후 partial로 들어가고(개행 전이라 미완성 라인),
        // 미완성 ESC 잔재(\x1b[1;31)는 carry에 보류돼 partial로 새지 않는 것이 핵심.
        ingest_step(&mut st, b"X\x1b[1;31", &mut out);
        assert!(out.is_empty());
        assert_eq!(st.partial, "X"); // ESC 잔재는 carry에, 본문 X만 partial
        assert!(!st.carry.is_empty()); // 미완성 ESC가 carry에 보류됨
        // 종결바이트 'm' + 텍스트 + 개행 → 컬러코드는 strip, 본문만 남음
        ingest_step(&mut st, b"mRED\n", &mut out);
        assert_eq!(out, vec!["XRED".to_string()]);
    }

    #[test]
    fn ingest_partial_growth_is_capped_at_8192() {
        // \n 없는 스트림이 partial을 무한 성장시키지 못한다 (메모리 DoS 가드)
        let mut st = fresh();
        let mut out = Vec::new();
        let big = vec![b'a'; 20_000];
        ingest_step(&mut st, &big, &mut out);
        assert!(out.is_empty());
        assert_eq!(st.partial.len(), 8192); // 상한에서 절단
        // 상한 도달 후에도 개행은 여전히 라인을 확정 (상태기계가 멈추지 않음)
        ingest_step(&mut st, b"\n", &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].len(), 8192);
    }

    #[test]
    fn ingest_truly_invalid_utf8_is_flushed_not_stuck() {
        // 손상 바이트(error_len.is_some())는 lossy로 흘려보낸다 — 보류하면 영구 정체.
        // 0xFF는 어떤 UTF-8 시퀀스 시작도 아님(error_len=Some) → 보류 없이 통과.
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, b"ok\xff\n", &mut out);
        assert_eq!(out.len(), 1);
        // lossy 치환문자(U+FFFD)를 포함하되 carry에 영구 정체하지 않음
        assert!(out[0].starts_with("ok"));
        assert!(st.carry.is_empty());
    }

    #[test]
    fn ingest_esc_hold_gives_up_past_128_bytes_anti_stall() {
        // ★불변식 박제: 미완성 ESC 꼬리 보류는 무한이 아니다. tail.len() < 128 게이트가
        // 풀리면(꼬리 ≥128B) cut을 carry.len()으로 되돌려 '보류 포기' → drain한다.
        // 이 게이트가 없으면 종결바이트가 영영 안 오는 손상 CSI가 carry를 영구 점유해
        // 그 surface의 라인 분할이 데몬 수명 내내 멈춘다(silent stall). 경계를 박제한다.

        // 127바이트 미완성 CSI(ESC '[' + 125바이트 파라미터, 종결 없음): 아직 보류
        let mut held = b"\x1b[".to_vec();
        held.extend(std::iter::repeat_n(b'0', 125));
        assert_eq!(held.len(), 127);
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, &held, &mut out);
        assert!(out.is_empty(), "127B 미완성 ESC는 보류 — 라인 미확정");
        assert_eq!(st.carry.len(), 127, "꼬리 전체가 carry에 보류됨");

        // 128바이트 미완성 CSI: 보류 포기 → drain. carry가 비고 stall이 풀린다.
        // (strip이 미완성 CSI 전체를 escape로 소비하므로 partial/out에는 남지 않지만,
        //  핵심은 carry가 비워져 다음 청크 처리가 막히지 않는다는 것.)
        let mut giveup = b"\x1b[".to_vec();
        giveup.extend(std::iter::repeat_n(b'0', 126));
        assert_eq!(giveup.len(), 128);
        let mut st2 = fresh();
        let mut out2 = Vec::new();
        ingest_step(&mut st2, &giveup, &mut out2);
        assert!(st2.carry.is_empty(), "128B 도달 시 보류 포기 — carry drain(anti-stall)");

        // anti-stall 사후 검증: 보류 포기 후에도 후속 청크의 개행이 정상 라인을 만든다.
        ingest_step(&mut st2, b"after\n", &mut out2);
        assert_eq!(out2, vec!["after".to_string()], "포기 후 상태기계 정상 재개");
    }

    #[test]
    fn ingest_esc_then_utf8_double_cut_holds_only_clean_prefix() {
        // ESC-cut과 UTF-8-cut이 같은 청크에 동시 발생: 두 cut이 합리적으로 합성돼
        // (먼저 미완성 ESC 지점으로 자르고, 그 prefix 안에서 다시 UTF-8 valid_up_to로
        //  좁힌다) 깨진 ESC도 깨진 멀티바이트도 출력으로 새지 않아야 한다.
        let ga = "가".as_bytes(); // [0xea,0xb0,0x80] 3바이트
        let mut chunk = b"done\n".to_vec(); // 완성 라인
        chunk.extend_from_slice(&ga[..2]); // 미완성 멀티바이트 꼬리(ESC 뒤에 둘 수 없으니 앞)
        let mut st = fresh();
        let mut out = Vec::new();
        ingest_step(&mut st, &chunk, &mut out);
        // "done"은 확정, 미완성 '가' 꼬리는 carry 보류(깨진 char 미누출)
        assert_eq!(out, vec!["done".to_string()]);
        assert_eq!(st.carry.len(), 2, "미완성 UTF-8 2바이트만 보류");
        // 미완성 ESC가 UTF-8 꼬리보다 앞서면 ESC 지점에서 먼저 잘려 UTF-8 cut은 그 안에서만
        let mut st2 = fresh();
        let mut out2 = Vec::new();
        // "x\n" 확정 + 미완성 CSI("\x1b[31") — ESC부터 보류, '\n' 앞 'x'만 확정
        ingest_step(&mut st2, b"x\n\x1b[31", &mut out2);
        assert_eq!(out2, vec!["x".to_string()]);
        assert!(!st2.carry.is_empty(), "미완성 ESC가 carry에 보류");
        // 종결 'm' 도착 → 컬러코드 strip, 잔여 본문 없음(개행 전이라 partial도 비음)
        ingest_step(&mut st2, b"m\n", &mut out2);
        assert_eq!(out2, vec!["x".to_string(), "".to_string()]);
    }

    // D5 개선 전(pre-refactor) ingest 라인분할을 그대로 재현한 참조 구현 —
    // `drained` 중간 Vec를 collect한 뒤 strip한다. 개선 후 `ingest_step`(carry 슬라이스
    // 직접 strip + drain)과 산출이 바이트 단위로 동일함을 증명하는 데만 쓴다.
    fn ingest_step_pre_refactor(st: &mut IngestState, chunk: &[u8], out: &mut Vec<String>) {
        st.carry.extend_from_slice(chunk);
        let mut cut = st.carry.len();
        if let Some(esc) = st.carry.iter().rposition(|&b| b == 0x1b) {
            let tail = &st.carry[esc..];
            if tail.len() < 128 && ansi_incomplete(tail) {
                cut = esc;
            }
        }
        cut = match std::str::from_utf8(&st.carry[..cut]) {
            Ok(_) => cut,
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => cut,
        };
        if cut == 0 {
            return;
        }
        let drained: Vec<u8> = st.carry.drain(..cut).collect();
        let stripped = strip_ansi_escapes::strip(&drained);
        let text = String::from_utf8_lossy(&stripped);
        for ch in text.chars() {
            if st.pending_cr {
                st.pending_cr = false;
                if ch == '\n' {
                    out.push(std::mem::take(&mut st.partial));
                    continue;
                }
                st.partial.clear();
            }
            match ch {
                '\n' => out.push(std::mem::take(&mut st.partial)),
                '\r' => st.pending_cr = true,
                _ => {
                    if st.partial.len() < 8192 {
                        st.partial.push(ch);
                    }
                }
            }
        }
    }

    // D5 hard gate: strip 슬라이스 직접화 + drained 할당 제거가 산출을 1비트도 바꾸지
    // 않는다. ANSI 색·커서이동·CRLF·단독CR·TAB·한글 멀티바이트·미완성 ESC/UTF-8 꼬리를
    // 모두 섞은 표본을, 청크 경계를 어긋나게 쪼개 흘려도 개선 전후 라인 목록·carry·partial·
    // pending_cr 상태가 완전히 일치해야 한다.
    #[test]
    fn ingest_refactor_output_bit_identical_to_pre_refactor() {
        let mut sample: Vec<u8> = Vec::new();
        sample.extend_from_slice("\x1b[31mRED\x1b[0m\tTAB\r\n".as_bytes()); // 색+TAB+CRLF
        sample.extend_from_slice("progress 10%\rprogress 100%\n".as_bytes()); // 단독 CR 프레임 연결
        sample.extend_from_slice("\x1b[2J\x1b[H가나다 한글 라인\n".as_bytes()); // 화면소거 CSI + 한글
        sample.extend_from_slice("no-newline-partial".as_bytes()); // 개행 없는 꼬리(partial 보류)
        sample.extend_from_slice("\x1b[1;32m더".as_bytes()); // SGR + 한글
        sample.extend_from_slice(&"가".as_bytes()[..2]); // 미완성 멀티바이트 꼬리(0xea 0xb0)
        let sample: &[u8] = &sample;
        // 여러 청크 크기로 경계를 어긋나게 쪼개 상태기계 인터리빙을 커버
        for split in [1usize, 2, 3, 5, 7, 13, 16, 64, sample.len()] {
            let mut st_new = fresh();
            let mut out_new = Vec::new();
            let mut st_ref = fresh();
            let mut out_ref = Vec::new();
            for piece in sample.chunks(split.max(1)) {
                ingest_step(&mut st_new, piece, &mut out_new);
                ingest_step_pre_refactor(&mut st_ref, piece, &mut out_ref);
            }
            assert_eq!(out_new, out_ref, "split={split}: 완성 라인 목록 불일치");
            assert_eq!(st_new.partial, st_ref.partial, "split={split}: partial 불일치");
            assert_eq!(st_new.carry, st_ref.carry, "split={split}: carry 불일치");
            assert_eq!(
                st_new.pending_cr, st_ref.pending_cr,
                "split={split}: pending_cr 불일치"
            );
        }
    }

    // D5 드레인 처리량 마이크로벤치 — 실 PTY 없이 ingest 라인분할만 직접 구동해 개선 전후
    // 단일스레드 처리 시간을 비교한다(할당 제거 효과 측정). `cargo test -- --nocapture`로
    // 수치 확인. 정확한 비율은 hard gate가 아니므로 assert는 회귀 안전(개선판이 참조판보다
    // 크게 느리지 않음)만 건다.
    #[test]
    fn ingest_drain_throughput_bench() {
        // ~4MB ANSI 혼합 데이터 생성(색코드 + 한글 + 개행)
        let mut data: Vec<u8> = Vec::with_capacity(4 * 1024 * 1024);
        let unit = "\x1b[31m로그\x1b[0m line item with some text 가나다라\n".as_bytes();
        while data.len() < 4 * 1024 * 1024 {
            data.extend_from_slice(unit);
        }
        let run = |f: &dyn Fn(&mut IngestState, &[u8], &mut Vec<String>)| -> (std::time::Duration, usize) {
            let mut st = fresh();
            let mut out = Vec::new();
            let start = std::time::Instant::now();
            for piece in data.chunks(16 * 1024) {
                f(&mut st, piece, &mut out);
                out.clear(); // 다운스트림 소비 흉내(scrollback으로 빠짐) — 메모리 성장 방지
            }
            (start.elapsed(), st.carry.len())
        };
        let (t_ref, _) = run(&ingest_step_pre_refactor);
        let (t_new, _) = run(&ingest_step);
        eprintln!(
            "[D5 bench] {}MB ANSI-mixed | pre-refactor={:?} refactored={:?} (Δ={:.1}%)",
            data.len() / (1024 * 1024),
            t_ref,
            t_new,
            (t_new.as_secs_f64() - t_ref.as_secs_f64()) / t_ref.as_secs_f64() * 100.0
        );
        // 회귀 가드: 개선판이 참조판 대비 크게 느려지면(2배+) 실패 — 노이즈 허용 상한.
        assert!(
            t_new <= t_ref * 2,
            "refactored ingest가 pre-refactor보다 2배+ 느림 (회귀): {t_new:?} vs {t_ref:?}"
        );
    }

    #[test]
    fn default_health_rules_match_intended_triggers_not_benign() {
        // ★불변식 박제: 데몬 watchdog의 내장 health 룰(로그인 만료·401·토큰 만료·rate
        // limit)이 의도한 트리거 문자열을 잡고 정상 로그를 오탐하지 않는다. 이 정규식들은
        // run_health_rules가 매 라인에 돌리는 프로덕션 로직인데 테스트가 전무했다 —
        // 한 글자 오타가 들어가도 빌드/clippy는 통과하고 watchdog만 조용히 사문화된다.
        let rules = default_health_rules();
        let find = |name: &str| {
            rules
                .iter()
                .find(|r| r.name == name)
                .unwrap_or_else(|| panic!("rule {name} missing"))
        };
        // 5개 내장 룰이 모두 존재 (이름·개수 박제 — 룰 누락/개명 즉시 감지)
        assert_eq!(rules.len(), 5);
        let m = |name: &str, s: &str| find(name).regex.is_match(s);

        // not_logged_in — 대소문자 무관
        assert!(m("not_logged_in", "Error: not logged in"));
        assert!(m("not_logged_in", "NOT LOGGED IN"));
        assert!(!m("not_logged_in", "logged in successfully"));

        // auth_401 — '401 unauthorized' 양방향 + authentication_error/space
        assert!(m("auth_401", "401 Unauthorized"));
        assert!(m("auth_401", "unauthorized: 401"));
        assert!(m("auth_401", "authentication_error"));
        assert!(m("auth_401", "authentication error"));
        // \b401\b 워드경계 — '4012'·'1401' 같은 무관 숫자에 unauthorized가 붙어도
        // 401이 더 큰 수의 일부면 매치 안 함(오탐 차단)
        assert!(!m("auth_401", "request 4012 unauthorized device"));
        assert!(!m("auth_401", "200 OK"));

        // token_expired — token/credential/session × expired/invalid (근접 .{0,20})
        assert!(m("token_expired", "your token has expired"));
        assert!(m("token_expired", "credential expired"));
        assert!(m("token_expired", "session is invalid"));
        assert!(m("token_expired", "expired token here"));
        assert!(!m("token_expired", "token saved successfully"));

        // login_required — please/run + /login | log in again
        assert!(m("login_required", "Please run /login to continue"));
        assert!(m("login_required", "please log in again"));
        assert!(!m("login_required", "you are logged in"));

        // rate_limited — rate limit(ed)? | too many requests | 429
        assert!(m("rate_limited", "rate limited"));
        assert!(m("rate_limited", "ratelimit"));
        assert!(m("rate_limited", "rate-limited"));
        assert!(m("rate_limited", "too many requests"));
        assert!(m("rate_limited", "HTTP 429 Too Many Requests"));
        assert!(!m("rate_limited", "all good, build complete"));

        // 내장 룰은 alert-only(조치 미바인딩) + threshold/pause 기본값 박제
        for r in &rules {
            assert!(r.action.is_none(), "내장 룰은 명시 opt-in 없이는 조치 없음");
            assert_eq!(r.threshold, 3);
            assert_eq!(r.pause_secs, 300);
        }
    }

    #[test]
    fn rate_limit_rejects_numeric_groups() {
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        for line in ["12,429,524", "429,524", "12,429", "4291", "14290", "12,430,040",
                     "HTTP 4291", "HTTP 429,524", "x429", "429x", "_429_"] {
            assert!(!rule.regex.is_match(line), "false numeric limit signal: {line}");
        }
    }

    #[test]
    fn rate_limit_retains_http_and_original_prose() {
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        for line in ["429", "status: 429", "HTTP 429", "HTTP/1.1 429", "HTTP/2 429",
                     "request failed: HTTP 429: retry later", "HTTP 429 Too Many Requests",
                     "rate limit", "ratelimit", "rate-limited", "too many requests",
                     "Working...Error: rate limit", "We discuss rate limit handling",
                     r#"{"error":{"type":"rate_limit_error"}}"#,
                     r#"level=error msg="rate limit" svc=api"#] {
            assert!(rule.regex.is_match(line), "missed retained limit signal: {line}");
        }
    }

    // Sourced prefixes retained from R1; agy/API phrases are the head's R2 ruling.
    // These are recognition fixtures, not a claim of current quota or native vendor execution.
    const C04_LIMIT_PHRASES: &[&str] = &[
        "You've hit your weekly limit", "You have hit your weekly limit",
        "You've hit your usage limit", "You have hit your usage limit",
        "You've hit your monthly spend limit", "You have hit your monthly spend limit",
        "You have exhausted your quota", "RESOURCE_EXHAUSTED",
    ];

    #[test]
    fn rate_limit_retains_unanchored_quota_phrases() {
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        for phrase in C04_LIMIT_PHRASES {
            for prefix in ["", "Working...", "⎿ \u{00a0}", "⎿ \u{202f}", "\u{2003}"] {
                let line = format!("{prefix}{phrase}");
                assert!(rule.regex.is_match(&line), "missed quota phrase: {line}");
            }
        }
        assert!(rule.regex.is_match("You have exhausted your quota on this model."));
        assert!(rule.regex.is_match(r#"{"error":{"status":"RESOURCE_EXHAUSTED"}}"#));
    }

    #[test]
    fn rate_limit_ingest_cr_and_cursor_stripped_lines() {
        // Actual ingest_output -> strip_ansi_escapes -> health event path, not a regex-only model.
        let (daemon, s) = health_probe_daemon("c04-stream");
        let rules = default_health_rules();
        let mut phrases = C04_LIMIT_PHRASES.to_vec();
        phrases.extend(["Error: rate limit", "HTTP/1.1 429", "429"]);
        for phrase in phrases {
            for prefix in ["", "Working...\r\x1b[2K", "Working...\x1b[1G\x1b[2K"] {
                daemon.health_debounce.lock().unwrap().clear();
                let raw = format!("{prefix}{phrase}");
                let alerts = feed_lines_collect_alerts(&daemon, &s, &[&raw]);
                let expected = format!("{}{phrase}", if prefix.is_empty() { "" } else { "Working..." });
                assert_eq!(s.scrollback.lock().unwrap().back(), Some(&expected),
                           "real strip path did not produce the glued line: {raw:?}");
                assert_eq!(alerts.len(), 1, "missed stripped limit: {raw:?}; {alerts:?}");
                assert_eq!(alerts[0].0, "rate_limited");
                for rule in &rules {
                    assert!(!rule.regex.is_match(&alerts[0].1), "masked event rematches: {alerts:?}");
                }
                daemon.health_debounce.lock().unwrap().clear();
                assert!(feed_lines_collect_alerts(&daemon, &s, &[&alerts[0].1]).is_empty(),
                        "masked event self-loop: {alerts:?}");
            }
        }
    }

    #[test]
    fn rate_limit_quota_disclosure_and_mask_invariants() {
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        for phrase in C04_LIMIT_PHRASES {
            let quoted = format!("the \"{phrase}\" alarm was noisy");
            let m = rule.regex.find(&quoted).expect("quoted phrase must match before quarantine");
            assert_eq!(alert_discourse_reason(&quoted, m.start(), m.end(), &rules), Some("quoted-mention"));
            let masked = mask_health_line(&format!("Working...{phrase}"), &rules);
            assert!(masked.contains(HEALTH_MASK), "mask did not run: {masked}");
            assert!(rules.iter().all(|r| !r.regex.is_match(&masked)), "mask rematch: {masked}");
        }
        assert!(rules.iter().all(|r| !r.regex.is_match(HEALTH_MASK)));
        let (daemon, s) = health_probe_daemon("c04-prose");
        assert!(feed_lines_collect_alerts(&daemon, &s, INCIDENT_PROSE).is_empty());
        for phrase in C04_LIMIT_PHRASES {
            let quoted = format!("the \"{phrase}\" alarm was noisy");
            assert!(feed_lines_collect_alerts(&daemon, &s, &[&quoted]).is_empty(), "quoted limit refired");
        }
    }

    #[test]
    fn rate_limit_numeric_quote_and_structural_boundaries() {
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        let old = Regex::new(r"(?i)rate.?limit(ed)?|too many requests|\b429\b").unwrap();
        let pairs = [('"', '"'), ('\'', '\''), ('`', '`'), ('“', '”'), ('‘', '’'), ('「', '」'), ('«', '»')];
        for (open, close) in pairs {
            let line = format!("the {open}429{close} alarm");
            let m = old.find(&line).unwrap();
            assert_eq!(alert_discourse_reason(&line, m.start(), m.end(), &rules), Some("quoted-mention"),
                       "old quote control: {line}");
            assert!(!rule.regex.is_match(&line), "numeric quoted mention: {line}");
        }
        // These five structural chars mirror match_is_quoted's JSON/logfmt value exemption.
        for c in [':', ',', '{', '[', '='] {
            for gap in ["", " "] {
                let line = format!("k{c}{gap}\"429\"");
                let m = rule.regex.find(&line).unwrap_or_else(|| panic!("missed numeric structural value: {line}"));
                assert_eq!(alert_discourse_reason(&line, m.start(), m.end(), &rules), None, "{line}");
                let om = old.find(&line).unwrap();
                assert_eq!(alert_discourse_reason(&line, om.start(), om.end(), &rules), None, "old structural control: {line}");
            }
        }
        // Head-approved delta: one-sided quote adjacency no longer triggers the numeric arm.
        // Exercise BOTH sides independently: the opposite quote otherwise hides a missing guard.
        for q in ['"', '\'', '`', '“', '”', '‘', '’', '「', '」', '«', '»'] {
            for line in [format!("got {q}429 back"), format!("got 429{q} back")] {
                assert!(old.is_match(&line), "old one-sided control: {line}");
                assert!(!rule.regex.is_match(&line), "numeric one-sided quote: {line}");
            }
        }
    }

    #[test]
    fn rate_limit_numeric_json_and_comma_separators() {
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        for line in ["HTTP 429", "status 429", "429 Too Many", "  \"code\": 429,",
                     r#"{"error":{"code":429,"message":"x"}}"#, "429, retry after 30s",
                     r#"{"status":"429"}"#, r#""status": "429""#, r#"x = "429""#,
                     r#"["429"]"#, "Error 429:", "429", "(429)", "[429]"] {
            assert!(rule.regex.is_match(line), "missed numeric status: {line}");
        }
        for line in ["12,429,524", "429,524", "4291", "14290", "@@ -429,7 +429,8 @@"] {
            assert!(!rule.regex.is_match(line), "false numeric status: {line}");
        }
    }

    #[test]
    fn rate_limit_mask_truncation_does_not_create_numeric_match() {
        let rules = default_health_rules();
        for tail in ["429,524", "4291"] {
            let line = format!("not logged in{} {tail}", "x".repeat(183));
            let masked = mask_health_line(&line, &rules);
            assert!(masked.chars().count() <= 200);
            assert!(masked.contains(HEALTH_MASK));
            assert!(masked.contains("xxx"), "ordinary truncation lost useful context: {masked}");
            assert_ne!(masked, HEALTH_MASK, "ordinary case must not take pathological fallback");
            assert!(rules.iter().all(|r| !r.regex.is_match(&masked)), "truncated mask rematches: {masked}");
        }
    }

    #[test]
    fn rate_limit_mask_cap_returns_fail_safe_marker() {
        // A runtime rule matching the marker itself cannot satisfy no-rematch; quarantine owns it.
        let rules = vec![HealthRule { name: "pathological".into(), regex: Regex::new(".").unwrap(),
                                     action: None, threshold: 3, pause_secs: 300 }];
        assert_eq!(mask_health_line("loop", &rules), HEALTH_MASK);
        let masked = mask_health_line("loop", &rules);
        let m = rules[0].regex.find(&masked).unwrap();
        assert_eq!(alert_discourse_reason(&masked, m.start(), m.end(), &rules), Some("alert-machinery-token"));
    }

    #[test]
    fn rate_limit_known_delta_comma_consumes_one_cjk_at_narration_threshold() {
        // KNOWN DELTA accepted by the head: defer ingest-aware prose/CJK handling to P7/C-22.
        // The right-comma arm consumes one nondigit: only the exact CJK threshold changes.
        let rules = default_health_rules();
        let rule = rules.iter().find(|r| r.name == "rate_limited").unwrap();
        let old = Regex::new(r"(?i)rate.?limit(ed)?|too many requests|\b429\b").unwrap();
        let threshold = narration_cjk_min();
        assert!(threshold > 1, "this control requires enabled narration classification");
        for count in [threshold - 1, threshold, threshold + 1] {
            let line = format!("429,{}", "가".repeat(count));
            let before = old.find(&line).unwrap();
            let after = rule.regex.find(&line).unwrap();
            assert_eq!(before.as_str(), "429");
            assert_eq!(after.as_str(), "429,가");
            assert_eq!(alert_discourse_reason(&line, before.start(), before.end(), &rules),
                       if count >= threshold { Some("narration-prose") } else { None });
            assert_eq!(alert_discourse_reason(&line, after.start(), after.end(), &rules),
                       if count > threshold { Some("narration-prose") } else { None });
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // ★T2 자기증폭 루프 실증(2026-08-01 윈도우 실사고) — 임시 재현 테스트.
    // 노드가 "경보를 논의하는 산문"을 화면에 출력하면 그 산문이 다시 health.alert를
    // 발화시킨다. 발생원 0건인데 경보만 증식한 실사고의 기계 재현.
    // ─────────────────────────────────────────────────────────────────────────

    /// 실사고 표본 — 노드(master·CSO·리뷰어)가 경보를 **논의하며 화면에 실제로 출력한** 산문.
    const INCIDENT_PROSE: &[&str] = &[
        "[CSO] 경보 요약: rate_limited 룰이 6분 만에 4건 → 10건으로 늘었는데 실제 발생원은 0건입니다.",
        "health.alert rule=rate_limited line=\"api: rate limit reached\" surface=3 — 원인 조사 중",
        "리뷰어 진단: 이 경보를 논의하는 산문이 새 경보를 발화시키는 자기증폭 루프였다 (rate limit 언급 자체가 트리거).",
        "master: token expired 경보도 같은 경로다 — 실제 세션은 정상인데 문장에 'token expired'가 들어가서 걸렸다.",
        "CSO 보고: 노드가 not logged in 상태로 오인 판정됐습니다. 실제로는 로그인 유지 중.",
        "복구 안내를 화면에 남깁니다 — 필요하면 please run /login 을 실행하세요.",
        "watchdog.duplicate_procs 4~5건(powershell.exe·claude.exe) — 401 unauthorized 경보와는 무관합니다.",
    ];

    /// 진짜 고장 신호(양성 대조) — 실제 도구·API가 뱉는 실패 라인.
    const REAL_FAILURE_LINES: &[&str] = &[
        "Error: not logged in",
        "HTTP 429 Too Many Requests",
        "401 Unauthorized",
        "your token has expired",
        "Please run /login to continue",
    ];

    /// ★수리 전(pre-fix) `run_health_rules` 매칭 미러 — 게이트도 마스킹도 없이 `is_match` 만
    /// 하던 구 로직 그대로다(D5 `ingest_step_pre_refactor` 와 동일 관행: 비교 기준을 코드로 박제).
    /// 이 미러가 매칭하는데 프로덕션 경로가 매칭하지 않으면 = 자기증폭 차단이 실제로 작동한 것.
    fn health_matches_pre_fix(line: &str) -> Vec<String> {
        default_health_rules()
            .into_iter()
            .filter(|r| r.regex.is_match(line))
            .map(|r| r.name)
            .collect()
    }

    // P7: raw ingestion is exercised without binding a daemon socket.
    struct P7HealthFixture(Arc<Daemon>);
    impl Drop for P7HealthFixture {
        fn drop(&mut self) { test_stop_daemon(&self.0); }
    }

    fn p7_ingest_case(d: &Arc<Daemon>, s: &Arc<Surface>, text: &str) -> Value {
        d.recent_health.lock().unwrap().clear();
        d.health_debounce.lock().unwrap().clear();
        d.health_suppressed.lock().unwrap().clear();
        let seq = d.bus.tail(1).first().and_then(|e| e["seq"].as_u64()).unwrap_or(0);
        // Exercise CR and split CSI without adding an unrelated health trigger.
        d.ingest_output(s, b"progress\r\x1b[");
        d.ingest_output(s, b"2K\x1b[31m");
        d.ingest_output(s, text.as_bytes());
        d.ingest_output(s, b"\x1b[0m\r\n");
        let ring = d.recent_health.lock().unwrap().iter().map(|v| {
            let line = v["line"].as_str().unwrap();
            assert!(default_health_rules().iter().all(|r| !r.regex.is_match(line)), "masked ring rematched: {line}");
            json!([v["rule"],v["discourse"],v["line"]])
        }).collect::<Vec<_>>();
        let events = d.bus.replay_after(seq).into_iter().filter(|v| v["name"]=="health.alert").map(|v| {
            let p=&v["payload"];
            assert!(default_health_rules().iter().all(|r| !r.regex.is_match(p["line"].as_str().unwrap())));
            json!([p["rule"],p["line"]])
        }).collect::<Vec<_>>();
        json!({"ring":ring,"events":events})
    }

    #[test]
    fn p7_health_raw_corpus_pipeline() {
        let (d,s)=health_probe_daemon("p7-corpus");
        let fixture=P7HealthFixture(d);let d=&fixture.0;
        // CI has portable fixtures. The release worker supplies the exact measured corpus
        // through this explicit input; the log declares which population actually ran.
        let external=std::env::var("P7_CORPUS_FILE").ok();
        let text=external.as_ref().map(|p|std::fs::read_to_string(p).expect("P7 corpus read"))
            .unwrap_or_else(|| ["You've hit your monthly spend limit";12].join("\n")+"\nYou have exhausted your quota on this model.\n{\"error\":{\"type\":\"rate_limit_error\"}}\n{\"error\":{\"status\":\"RESOURCE_EXHAUSTED\"}}\n  \"code\": 429,\n{\"error\":{\"code\":429,\"message\":\"x\"}}");
        let rows=text.lines().collect::<Vec<_>>();assert_eq!(rows.len(),17);
        let expected = std::env::var("P7_CORPUS_EXPECT").ok().map(|path| {
            use sha2::Digest;
            assert!(external.is_some(), "expected corpus requires measured corpus input");
            let v: Value=serde_json::from_str(&std::fs::read_to_string(path).expect("P7 expectation read")).expect("P7 expectation JSON");
            assert_eq!(v["corpus_sha256"],format!("{:x}",sha2::Sha256::digest(text.as_bytes())));
            assert_eq!(v["baseline"],"363ff301");
            assert_eq!(v["rows"].as_array().unwrap().len(),17);
            v
        });
        println!("P7_CORPUS_POPULATION={}",if external.is_some(){"measured-11+truncated-1+agy-1+api-fixtures-4"}else{"portable-ci-fixtures"});
        for (i,line) in rows.iter().enumerate(){
            let outcome=p7_ingest_case(&d,&s,line);
            if let Some(expected)=&expected {assert_eq!(outcome,expected["rows"][i],"P7 corpus differential row {}",i+1);}
            println!("P7_CORPUS_ROW={} {}",i+1,outcome);
        }
        for (line,reason) in [("이것은 기록된 문장입니다 rate limit", "narration-prose"), ("rate_limited: truncated", "rule-name-mention")] {
            let outcome=p7_ingest_case(&d,&s,line);
            assert!(outcome["events"].as_array().unwrap().is_empty());
            assert_eq!(outcome["ring"][0][1],reason);
        }
        // Actual CR/CSI concatenation, structural JSON and truncation/remask controls.
        for line in ["Working...\x1b[2CHTTP 429 Too Many Requests", "the \"429\" alarm", "{\"status\":\"429\"}"] {
            let outcome=p7_ingest_case(&d,&s,line);
            if line.contains("the "){assert_eq!(outcome["events"].as_array().unwrap().len(),0);}
            else {assert!(!outcome["events"].as_array().unwrap().is_empty());}
        }
        let long=format!("rate limit {}4291","x".repeat(183));
        p7_ingest_case(&d,&s,&long);
        // Existing limitation: an internal marker glued to a real error drops the entire line.
        let mixed=p7_ingest_case(&d,&s,"health.alert HTTP 429 Too Many Requests");
        assert!(mixed["ring"].as_array().unwrap().is_empty());
        drop(s);
    }

    #[test]
    fn p7_health_machinery_controls_drop_before_ring() {
        let (d,s)=health_probe_daemon("p7-machinery");let fixture=P7HealthFixture(d);let d=&fixture.0;
        for line in ["alert.rate_limit rate limit","alert.account_rate rate limit","rate_limit:master:7d rate limit"] {
            assert!(default_health_rules().iter().any(|r|r.regex.is_match(line)));
            let outcome=p7_ingest_case(&d,&s,line);
            assert!(outcome["ring"].as_array().unwrap().is_empty(),"machinery entered ring: {outcome}");
            assert!(outcome["events"].as_array().unwrap().is_empty());
        }
        drop(s);
    }

    #[test]
    fn p7_health_provenance_and_debounce() {
        let (d,s)=health_probe_daemon("p7-provenance");let fixture=P7HealthFixture(d);let d=&fixture.0;
        let seq=d.bus.tail(1).first().and_then(|e|e["seq"].as_u64()).unwrap_or(0);
        for _ in 0..2 {d.ingest_output(&s,b"HTTP 429 Too Many Requests\n");}
        let recent=d.recent_health.lock().unwrap().clone();assert_eq!(recent.len(),2);
        for v in &recent {
            assert_eq!(v["evidence_kind"],"terminal_pattern");assert_eq!(v["source"],"pty_scrollback");
            assert_eq!(v["masked"],true);assert!(v["ts"].is_number());assert_eq!(v["surface_id"],s.id);
        }
        let events=d.bus.replay_after(seq).into_iter().filter(|e|e["name"]=="health.alert").collect::<Vec<_>>();
        assert_eq!(events.len(),1);
        let p=&events[0]["payload"];assert_eq!(p["evidence_kind"],"terminal_pattern");
        assert_eq!(p["source"],"pty_scrollback");assert_eq!(p["surface_id"],s.id);assert!(p["observed_at"].is_number());
        assert!(p.get("used_pct").is_none());assert_eq!(p["line"],recent[0]["line"]);assert_eq!(p["masked"],true);
        drop(s);
    }

    /// 격리 데몬 + 역할 surface 하나를 만들어 (daemon, surface) 반환. PTY는 `sleep 30`
    /// (기존 governance/handlers 테스트와 동일 관행 — 라이브 원장·라이브 소켓 무접촉).
    fn health_probe_daemon(tag: &str) -> (Arc<Daemon>, Arc<Surface>) {
        let daemon = Daemon::new(isolated_sock(tag));
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("create surface");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        (daemon, s)
    }

    /// 라인들을 실제 PTY 배수 경로(ingest_output)로 흘려 넣고 발화한 health.alert를 회수한다.
    fn feed_lines_collect_alerts(
        daemon: &Arc<Daemon>,
        surface: &Arc<Surface>,
        lines: &[&str],
    ) -> Vec<(String, String)> {
        let seq_before = daemon.bus.tail(1).first().and_then(|e| e["seq"].as_u64()).unwrap_or(0);
        for l in lines {
            daemon.ingest_output(surface, format!("{l}\n").as_bytes());
        }
        daemon
            .bus
            .replay_after(seq_before)
            .into_iter()
            .filter(|e| e["name"].as_str() == Some("health.alert"))
            .map(|e| {
                (
                    e["payload"]["rule"].as_str().unwrap_or_default().to_string(),
                    e["payload"]["line"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    /// ★(0.14.45 · F2-A2) 다시 그리기 요청의 반향 제외 창 — 창 안에 도착한 줄은 **진짜 고장 문면이라도** 건강 룰을 타지 않고
    /// (다시 그려진 화면은 옛 줄의 재방송 — 옛 "rate limit"·"Error" 가 경보·조치 바인딩을 다시 당기는 폭주 ① 차단) 회상 색인에도
    /// 들어가지 않는다. 창이 닫히면(과거 시각) 같은 줄이 다시 경보를 낸다 = 창이 영구 봉인이 아니라는 음성 대조. 창이 지나면 지워진다.
    #[test]
    fn repaint_echo_window_mutes_health_rules_and_recall_then_expires() {
        let (daemon, s) = health_probe_daemon("repaint-echo");
        let start = s.line_count.load(Ordering::Relaxed);
        // 창 열림(흔들기 중 — 되돌리기 전) — 경보 0 · 색인 0(마지막 색인 줄 불변).
        s.repaint_echo.lock().unwrap().cap_until = Some(Instant::now() + std::time::Duration::from_secs(3));
        let before = s.last_recall_line.lock().unwrap().clone();
        let fired = feed_lines_collect_alerts(&daemon, &s, REAL_FAILURE_LINES);
        assert!(fired.is_empty(), "반향 창 안의 재방송 줄은 경보가 아니다: {fired:?}");
        assert_eq!(*s.last_recall_line.lock().unwrap(), before, "반향 창 안의 줄은 회상 색인에 들어가지 않는다");
        assert!(s.repaint_echo.lock().unwrap().cap_until.is_some(), "창은 아직 열려 있다");
        // 줄 버퍼(scrollback)·줄 계수는 그대로 쌓인다 — 창은 룰·색인만 가린다(화면 판독은 계속된다).
        let after_echo = s.line_count.load(Ordering::Relaxed);
        assert!(after_echo >= start + REAL_FAILURE_LINES.len() as u64);
        // ★(성찰 2회차 M1-a) 창 안에 들어온 줄은 번호 구간으로 남는다 — wait_for·델타 read 가 건너뛴다.
        let ranges = crate::repaint::echo_ranges(&s);
        assert!((start..after_echo).all(|n| crate::repaint::line_in_echo(&ranges, n)), "창 안의 줄 {start}..{after_echo} 가 구간에 없다: {ranges:?}");
        // 창 닫힘(과거) — 같은 줄이 경보를 낸다 · 창 표식은 지워진다 · 새 줄은 구간 밖이다 · 옛 구간은 남는다.
        s.repaint_echo.lock().unwrap().cap_until = Some(Instant::now() - std::time::Duration::from_millis(1));
        let fired = feed_lines_collect_alerts(&daemon, &s, REAL_FAILURE_LINES);
        assert!(!fired.is_empty(), "창이 닫히면 진짜 고장은 경보를 낸다");
        assert!(s.repaint_echo.lock().unwrap().cap_until.is_none(), "지난 창은 지운다");
        assert_ne!(*s.last_recall_line.lock().unwrap(), before, "창 밖의 줄은 색인된다");
        let after_all = s.line_count.load(Ordering::Relaxed);
        let ranges = crate::repaint::echo_ranges(&s);
        assert!((after_echo..after_all).all(|n| !crate::repaint::line_in_echo(&ranges, n)), "창 밖의 줄이 구간에 들었다: {ranges:?}");
        assert!(crate::repaint::line_in_echo(&ranges, start), "닫힌 창의 구간은 남는다(재방송 줄은 계속 건너뛴다)");
        let _ = s.child.lock().unwrap().kill();
    }

    /// ★(성찰 2회차 M1-a) 되돌린 뒤의 재방송이 종전 고정 3초를 넘어도 창 안이다 — 실제 좌석에 '되돌린 뒤 4초' 시점의 줄을 흉내 내 넣으면(재방송이 0.1초 전까지
    /// 이어진 것으로) 룰을 타지 않고 구간에 남는다. 바닥 3초가 지나고 정적 1초 뒤의 줄은 룰을 탄다(창 닫힘).
    #[test]
    fn repaint_echo_window_follows_long_replay_then_closes_on_quiet() {
        let (daemon, s) = health_probe_daemon("repaint-echo-long");
        let t0 = Instant::now();
        {
            let mut e = s.repaint_echo.lock().unwrap();
            e.cap_until = Some(t0 + std::time::Duration::from_secs(crate::repaint::REPAINT_ECHO_CAP_SECS));
            e.restored_at = Some(t0 - std::time::Duration::from_secs(4)); // 4초 전에 되돌렸다
            e.last_output = Some(t0 - std::time::Duration::from_millis(100)); // 재방송이 0.1초 전까지 이어졌다
        }
        let fired = feed_lines_collect_alerts(&daemon, &s, REAL_FAILURE_LINES);
        assert!(fired.is_empty(), "되돌린 뒤 4초가 지났어도 재방송이 이어지는 동안은 창 안이다: {fired:?}");
        assert!(!crate::repaint::echo_ranges(&s).is_empty());
        // 정적 1초 — 다음 줄은 창 밖.
        s.repaint_echo.lock().unwrap().last_output = Some(Instant::now() - std::time::Duration::from_millis(crate::repaint::REPAINT_ECHO_QUIET_MS + 1));
        let fired = feed_lines_collect_alerts(&daemon, &s, REAL_FAILURE_LINES);
        assert!(!fired.is_empty(), "정적 1초 뒤의 줄은 재방송이 아니다");
        assert!(s.repaint_echo.lock().unwrap().cap_until.is_none());
        let _ = s.child.lock().unwrap().kill();
    }

    /// ★음성 대조(수용 기준) — 경보를 **논의하는 산문**은 신규 경보 0건이어야 한다.
    /// 델타 증명을 겸한다: 같은 표본을 수리 전 미러에 넣으면 매칭이 나온다(= 사고 재현).
    #[test]
    fn repro_alert_discussion_prose_must_not_fire_alerts() {
        // 수리 전 미러: 실사고 표본 전부가 매칭됐다(전 5룰 발화가 실측된 그 조건).
        let pre_fix: Vec<String> = INCIDENT_PROSE
            .iter()
            .flat_map(|l| health_matches_pre_fix(l))
            .collect();
        assert!(
            pre_fix.len() >= 5,
            "전제 실패: 수리 전 미러가 실사고 표본을 매칭하지 않음 ({pre_fix:?})"
        );

        let (daemon, s) = health_probe_daemon("health-amp-neg");
        let alerts = feed_lines_collect_alerts(&daemon, &s, INCIDENT_PROSE);
        assert!(
            alerts.is_empty(),
            "경보 논의 산문에서 신규 경보 {}건 발화(자기증폭): {:#?}",
            alerts.len(),
            alerts
        );
    }

    /// ★양성 대조: 진짜 고장 신호에는 여전히 경보가 떠야 한다(수리가 탐지를 죽이면 실패).
    #[test]
    fn repro_real_failure_lines_still_fire_alerts() {
        let (daemon, s) = health_probe_daemon("health-amp-pos");
        let alerts = feed_lines_collect_alerts(&daemon, &s, REAL_FAILURE_LINES);
        let rules: std::collections::HashSet<&str> =
            alerts.iter().map(|(r, _)| r.as_str()).collect();
        assert!(
            rules.contains("not_logged_in")
                && rules.contains("rate_limited")
                && rules.contains("auth_401")
                && rules.contains("token_expired")
                && rules.contains("login_required"),
            "진짜 고장 신호에서 경보 누락(탐지 사망): {:#?}",
            alerts
        );
    }

    /// ★기계 루프 차단(ⓐ 발신 봉인) — 사고의 주범 경로. CSO_DIRECTIVE.md:23 이 지시하는
    /// `cys events --category health --reconnect` 는 이벤트 JSON 라인을 그대로 `println!`
    /// (cys.rs stream_events)하므로, **경보 이벤트 자체가 구독 pane 의 화면 텍스트가 된다**.
    /// 그 라인을 다시 넣었을 때 새 경보가 나면 = LLM 서술 없이 성립하는 순수 자기증폭 루프.
    #[test]
    fn health_alert_event_echoed_into_a_pane_must_not_refire() {
        let (daemon, producer) = health_probe_daemon("health-echo-src");
        // ① 진짜 고장 라인 → 경보 발화(발생원 pane)
        let fired = feed_lines_collect_alerts(&daemon, &producer, REAL_FAILURE_LINES);
        assert!(!fired.is_empty(), "전제: 진짜 고장은 경보를 낸다");

        // ② ★봉인 불변식: 발화된 경보의 payload.line 은 마스킹돼 있고, **어떤 룰에도
        //    매칭되지 않는다**(= 그 문자열이 화면에 다시 찍혀도 재발화 불가).
        let all_rules = default_health_rules();
        for (rule, line) in &fired {
            assert!(
                line.contains(HEALTH_MASK_OPEN),
                "경보 payload.line 이 마스킹되지 않음 (rule={rule}): {line}"
            );
            for r in &all_rules {
                assert!(
                    !r.regex.is_match(line),
                    "경보 payload.line 이 룰 {}에 여전히 매칭(봉인 실패): {line}",
                    r.name
                );
            }
        }

        // ③ 그 경보 이벤트들을 `cys events` 가 출력하는 형태(JSON 한 줄)로 직렬화해
        //    구독자 pane(CSO 역할)의 화면 텍스트로 되먹인다.
        let echoed: Vec<String> = daemon
            .bus
            .replay_after(0)
            .into_iter()
            .filter(|e| e["name"].as_str() == Some("health.alert"))
            .map(|e| serde_json::to_string(&e).unwrap())
            .collect();
        assert!(!echoed.is_empty());

        // ④ ★수리 전 참조 미러(ingest_step_pre_refactor 와 같은 관행) — 구 `run_health_rules`는
        //    게이트·마스킹 없이 `is_match` 만 했다. **원문 payload 를 실은 구 이벤트 라인**을
        //    구 로직에 넣으면 새 경보가 나온다 = 루프가 실재했음을 기계로 보인다.
        let legacy_event_line = serde_json::to_string(&json!({
            "name": "health.alert", "category": "health", "surface_id": 3,
            "payload": {"rule": "rate_limited", "line": "api error: rate limit reached, retry later"},
        }))
        .unwrap();
        let pre_fix_hits = health_matches_pre_fix(&legacy_event_line);
        assert!(
            !pre_fix_hits.is_empty(),
            "전제 실패: 수리 전 로직이 경보 에코 라인에 재매칭하지 않음"
        );
        // 같은 라인을 **수리 후** 경로에 넣으면 0건이어야 한다.
        let post_fix = feed_lines_collect_alerts(&daemon, &producer, &[legacy_event_line.as_str()]);
        assert!(
            post_fix.is_empty(),
            "수리 후에도 구형 에코 라인이 재발화: {post_fix:#?}"
        );

        let subscriber = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("cso".into()), 24, 80)
            .expect("create subscriber surface");
        daemon.surfaces.lock().unwrap().insert(subscriber.id, subscriber.clone());
        let refs: Vec<&str> = echoed.iter().map(|s| s.as_str()).collect();
        let refired = feed_lines_collect_alerts(&daemon, &subscriber, &refs);
        assert!(
            refired.is_empty(),
            "경보 이벤트 에코가 신규 경보 {}건 재발화(기계 자기증폭 루프): {:#?}",
            refired.len(),
            refired
        );
    }

    /// ★`cys status`/control.dashboard 에코 경로 — recent_health 링의 line 도 마스킹되어
    /// 화면에 다시 렌더돼도 재발화하지 않아야 한다.
    #[test]
    fn recent_health_ring_is_masked_and_not_refirable() {
        let (daemon, s) = health_probe_daemon("health-ring-mask");
        feed_lines_collect_alerts(&daemon, &s, REAL_FAILURE_LINES);
        let ring: Vec<String> = daemon
            .recent_health
            .lock()
            .unwrap()
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect();
        assert_eq!(ring.len(), REAL_FAILURE_LINES.len(), "전제: 5건 기록");
        for raw in REAL_FAILURE_LINES {
            for entry in &ring {
                assert!(
                    !entry.contains(raw),
                    "recent_health 에 트리거 원문 유출: {entry}"
                );
            }
        }
        let refs: Vec<&str> = ring.iter().map(|s| s.as_str()).collect();
        let refired = feed_lines_collect_alerts(&daemon, &s, &refs);
        assert!(refired.is_empty(), "status 에코가 재발화: {refired:#?}");
    }

    /// ⓑ 격리 술어 단위 핀 — 사유별 판정과 **위음성 금지**(진짜 에러는 통과)를 박제한다.
    #[test]
    fn alert_discourse_reason_classifies_discourse_but_passes_real_errors() {
        // 매칭 구간을 직접 계산해 술어에 넘긴다(run_health_rules 와 동일 입력).
        let judge = |line: &str, rule: &str| -> Option<&'static str> {
            let rules = default_health_rules();
            let r = rules.iter().find(|r| r.name == rule).unwrap();
            let m = r.regex.find(line).unwrap_or_else(|| panic!("no match: {line}"));
            alert_discourse_reason(line, m.start(), m.end(), &rules)
        };
        // ① 기계장치 식별자
        assert_eq!(
            judge("health.alert rule=rate_limited line=\"rate limit\"", "rate_limited"),
            Some("alert-machinery-token")
        );
        // ② 룰 이름 언급(식별자 꼴)
        assert_eq!(
            judge("token_expired 룰 확인 요망 — token expired", "token_expired"),
            Some("rule-name-mention")
        );
        // ③ 인용 표기
        assert_eq!(judge("the \"rate limit\" alarm was noisy", "rate_limited"), Some("quoted-mention"));
        // ④ 한글 산문 서술
        assert_eq!(
            judge("이 경보를 논의하는 산문이 새 경보를 발화시킨다 (rate limit 언급 자체가 트리거)", "rate_limited"),
            Some("narration-prose")
        );
        // ⑤ ★위음성 금지 — 진짜 에러 라인은 전부 통과(None)
        for (line, rule) in [
            ("Error: not logged in", "not_logged_in"),
            ("HTTP 429 Too Many Requests", "rate_limited"),
            ("401 Unauthorized", "auth_401"),
            ("your token has expired", "token_expired"),
            ("Please run /login to continue", "login_required"),
            // 로그 프리픽스·후행 텍스트가 붙은 실제 로그 라인도 통과해야 한다
            ("2026-08-01T10:00:00Z [api] request failed: 401 Unauthorized, retrying", "auth_401"),
            // 짧은 한글이 섞인 현지화 라인은 임계(8) 미만이라 통과
            ("인증 실패: 401 Unauthorized", "auth_401"),
        ] {
            assert_eq!(judge(line, rule), None, "진짜 에러가 억제됨: {line}");
        }
    }

    /// ⓐ 마스킹 함수 핀 — 트리거 구간만 치환·나머지 보존·200자 상한(문자 경계 안전),
    /// 그리고 ★핵심 불변식: **산출물은 어떤 룰에도 매칭되지 않는다**(다중 트리거 한 줄 포함).
    #[test]
    fn mask_health_line_leaves_no_trigger_matchable() {
        let rules = default_health_rules();
        let masked = mask_health_line("Error: not logged in (session 3)", &rules);
        assert_eq!(masked, "Error: \u{2039}health-rule\u{203a} (session 3)");
        assert!(!masked.contains("not logged in"), "트리거 원문 잔존");

        // ★다중 트리거 한 줄 — 발화 룰 하나만 가리면 나머지가 새어 나간다(회귀 핀).
        let multi = "api: 401 Unauthorized and your token has expired, rate limit hit";
        let masked_multi = mask_health_line(multi, &rules);
        for r in &rules {
            assert!(
                !r.regex.is_match(&masked_multi),
                "마스킹 산출물이 룰 {}에 여전히 매칭: {masked_multi}",
                r.name
            );
        }
        // 마스크 토큰 자체가 룰을 재발화시키지 않는다(수렴 보장의 근거).
        for r in &rules {
            assert!(!r.regex.is_match(HEALTH_MASK), "마스크 토큰이 룰 {}에 매칭", r.name);
        }
        // 200자 상한 — 멀티바이트 경계에서 잘라도 패닉 없음
        let long = format!("{}not logged in", "가".repeat(300));
        assert_eq!(mask_health_line(&long, &rules).chars().count(), 200);
    }

    /// ⓑ 억제 관측 카운터 — 억제가 침묵하지 않고 사유별로 집계된다(원문은 담지 않는다).
    #[test]
    fn suppression_is_counted_by_reason_not_silent() {
        let (daemon, s) = health_probe_daemon("health-suppress-count");
        feed_lines_collect_alerts(&daemon, &s, INCIDENT_PROSE);
        let sup = daemon.health_suppressed.lock().unwrap();
        let total: u64 = sup.values().sum();
        assert!(total >= INCIDENT_PROSE.len() as u64 - 2, "억제 집계 누락: {sup:?}");
        assert!(
            sup.keys().any(|(_, reason)| *reason == "narration-prose"),
            "한글 서술 억제 사유 미기록: {sup:?}"
        );
    }

    // ─────────────────────────────────────────────────────────────────────────
    // ★T3-G2 동반 수리(적대 검증 FAIL 봉합) — 억제가 **안전 인터록까지** 삼키면 안 된다.
    //
    // T2 는 담화 판정이 서면 `continue` 로 룰 처리를 통째로 건너뛰었다. 그런데 그 건너뛴
    // 구간에는 경보 발신뿐 아니라 **`recent_health` 인터록 기록**이 함께 들어 있었다.
    // governance::check_agent_death 의 auth 무한 재기동 차단(`auth_blocked`)은 오직
    // `recent_health` 만 보므로, 한국어가 섞인 진짜 auth 실패 라인이 narration-prose 로
    // 분류되는 순간 차단 장치가 통째로 무력화된다(= 401 상대로 무한 재기동).
    // ─────────────────────────────────────────────────────────────────────────

    /// 진짜 auth 실패인데 한국어 문맥이 붙은 라인들(현장 실측형). narration-prose 로
    /// 분류되지만 **신호는 진짜**다 — 인터록에는 반드시 도달해야 한다.
    const KOREAN_REAL_AUTH_FAILURES: &[&str] = &[
        "node-recover: worker-1 재기동 중 401 unauthorized 가 반환되었습니다",
        "에이전트 기동 실패 — 응답 본문에 not logged in 이 담겨 돌아왔습니다 (자동 복구 중단)",
    ];

    #[test]
    fn korean_real_auth_failure_reaches_recent_health_interlock() {
        let (daemon, s) = health_probe_daemon("health-auth-interlock");
        // 전제 ①: 이 라인들은 (수리 전 로직 기준) 확실히 auth 계열 룰에 매칭된다.
        for line in KOREAN_REAL_AUTH_FAILURES {
            let hits = health_matches_pre_fix(line);
            assert!(
                hits.iter().any(|r| AUTH_INTERLOCK_RULES.contains(&r.as_str())),
                "전제 실패: 표본이 auth 룰에 매칭되지 않음 ({line} → {hits:?})"
            );
        }
        // 전제 ②: 이 라인들은 담화(narration-prose)로 분류된다 — 즉 억제 경로를 탄다.
        {
            let rules = default_health_rules();
            for line in KOREAN_REAL_AUTH_FAILURES {
                let r = rules.iter().find(|r| r.regex.is_match(line)).unwrap();
                let m = r.regex.find(line).unwrap();
                assert_eq!(
                    alert_discourse_reason(line, m.start(), m.end(), &rules),
                    Some("narration-prose"),
                    "전제 실패: 표본이 narration-prose 로 분류되지 않음 ({line})"
                );
            }
        }

        let alerts = feed_lines_collect_alerts(&daemon, &s, KOREAN_REAL_AUTH_FAILURES);
        // ★핵심: 인터록(recent_health)에는 도달해야 한다 — 이것이 auth_blocked 의 유일 근거.
        assert!(
            auth_blocked_by_recent_health(&daemon.recent_health.lock().unwrap(), s.id, now_epoch()),
            "진짜 auth 실패가 인터록에 도달하지 못함 → governance auth_blocked 무력화 \
             (recent_health={:?}, alerts={alerts:?})",
            daemon.recent_health.lock().unwrap()
        );
        // 인터록 기록도 마스킹 불변식을 지킨다(원문 유출 0 · 재매칭 0).
        let rules = default_health_rules();
        for e in daemon.recent_health.lock().unwrap().iter() {
            let line = e["line"].as_str().unwrap_or_default();
            for r in &rules {
                assert!(!r.regex.is_match(line), "인터록 기록이 룰 {}에 재매칭: {line}", r.name);
            }
        }
    }

    /// 반대 방향(음성 대조) — 경보를 **논의하는 산문**은 여전히 신규 경보 0건이어야 한다.
    /// (인터록 기록이 살아났다고 해서 발신 억제가 풀리면 자기증폭이 부활한다.)
    #[test]
    fn interlock_record_does_not_reopen_alert_amplification() {
        let (daemon, s) = health_probe_daemon("health-interlock-neg");
        let alerts = feed_lines_collect_alerts(&daemon, &s, INCIDENT_PROSE);
        assert!(alerts.is_empty(), "산문에서 신규 경보 발화(자기증폭 부활): {alerts:#?}");
        let alerts2 = feed_lines_collect_alerts(&daemon, &s, KOREAN_REAL_AUTH_FAILURES);
        assert!(
            alerts2.is_empty(),
            "담화 분류 라인은 인터록에만 남고 경보는 발신하지 않아야 한다: {alerts2:#?}"
        );
    }

    /// ★구조화 신호(JSON 값 자리)는 억제 대상이 아니다 — T2 의 `quoted-mention` 이 진짜 도구의
    /// 구조화 에러 출력을 "인용된 서술"로 오분류해 **경보를 통째로 지웠다**(진짜 고장 은폐).
    /// 산문 인용은 그대로 억제된다(양방향).
    #[test]
    fn structured_json_error_is_not_treated_as_quoted_mention() {
        let rules = default_health_rules();
        let judge = |line: &str| {
            let r = rules.iter().find(|r| r.regex.is_match(line)).unwrap();
            let m = r.regex.find(line).unwrap();
            alert_discourse_reason(line, m.start(), m.end(), &rules)
        };
        // ① 구조화 에러 출력(JSON 값 자리·logfmt 값 자리) = 진짜 신호 → 통과(None)
        assert_eq!(judge(r#"{"error":"rate limit"}"#), None);
        assert_eq!(judge(r#"level=error msg="rate limit" svc=api"#), None);
        // ② 산문 인용 = 여전히 담화(회귀 금지 — T2 판정 그대로 보존)
        assert_eq!(
            judge("the \"rate limit\" alarm was noisy"),
            Some("quoted-mention")
        );
        // ③ 실제 발신 경로에서도 구조화 라인은 경보를 낸다
        let (daemon, s) = health_probe_daemon("health-structured");
        let alerts = feed_lines_collect_alerts(&daemon, &s, &[r#"{"error":"rate limit"}"#]);
        assert!(!alerts.is_empty(), "구조화 실패 신호가 경보를 내지 못함");
    }

    /// ★인터록 원장 보호 — 경보를 논하는 수다(담화 항목)가 링을 채워도 진짜 auth 기록은
    /// 밀려나지 않아야 한다. 밀려나면 auth 무한 재기동 차단이 창 안에서 근거를 잃는다.
    #[test]
    fn discourse_entries_do_not_evict_real_alerts_from_interlock_ring() {
        let (daemon, s) = health_probe_daemon("health-ring-evict");
        // ① 진짜 실패 1건을 먼저 남긴다.
        feed_lines_collect_alerts(&daemon, &s, &["401 Unauthorized"]);
        assert!(auth_blocked_by_recent_health(
            &daemon.recent_health.lock().unwrap(),
            s.id,
            now_epoch()
        ));
        // ② 담화 라인을 링 용량의 두 배 넘게 쏟아붓는다(수다로 밀어내기 시도).
        let chatter: Vec<String> = (0..HEALTH_RING_CAP * 2)
            .map(|i| format!("[CSO] {i}번째 보고: rate limit 경보를 계속 논의하는 중입니다"))
            .collect();
        let refs: Vec<&str> = chatter.iter().map(|s| s.as_str()).collect();
        let alerts = feed_lines_collect_alerts(&daemon, &s, &refs);
        assert!(alerts.is_empty(), "담화가 경보를 발화(자기증폭): {alerts:#?}");
        // ③ 링은 상한을 지키면서도 진짜 항목은 살아남는다 → 인터록 유지.
        let recent = daemon.recent_health.lock().unwrap();
        assert!(recent.len() <= HEALTH_RING_CAP, "링 상한 위반: {}", recent.len());
        assert!(
            auth_blocked_by_recent_health(&recent, s.id, now_epoch()),
            "수다가 진짜 auth 기록을 밀어내 인터록이 무력화됨"
        );
    }

    /// ★두 소비자 분기 핀 — 같은 링을 인터록은 세고, 사람이 보는 경보 목록·`state=error` 판정은
    /// 세지 않는다. 이 비대칭이 깨지면 ①(인터록이 담화를 무시) 무한 재기동이 부활하거나
    /// ②(화면이 담화를 경보로 표시) 노드가 그 빨간불을 수리 일감으로 삼아 루프가 되살아난다.
    #[test]
    fn discourse_records_feed_interlock_but_not_the_human_alert_view() {
        let (daemon, s) = health_probe_daemon("health-two-consumers");
        feed_lines_collect_alerts(&daemon, &s, KOREAN_REAL_AUTH_FAILURES);
        let recent = daemon.recent_health.lock().unwrap();
        assert!(!recent.is_empty(), "전제: 인터록 기록이 남아야 한다");
        // ① 인터록은 센다
        assert!(auth_blocked_by_recent_health(&recent, s.id, now_epoch()));
        // ② 사람이 보는 경보 목록·error 판정에서는 전부 빠진다
        assert!(
            recent.iter().all(|e| !is_alert_record(e)),
            "담화 항목이 사람 경보 뷰에 노출됨: {recent:?}"
        );
        // 진짜 경보는 반대로 둘 다에 잡힌다
        drop(recent);
        feed_lines_collect_alerts(&daemon, &s, &["401 Unauthorized"]);
        let recent = daemon.recent_health.lock().unwrap();
        assert!(recent.iter().any(is_alert_record), "진짜 경보가 사람 뷰에서 누락");
    }

    /// 기계 에코(우리 경보의 반사)는 인터록에도 남기지 않는다 — 정보량 0인데 창만 갱신하면
    /// 인터록이 스스로 살아남는다(자기지속 상태).
    #[test]
    fn alert_machinery_echo_never_reaches_interlock() {
        let (daemon, s) = health_probe_daemon("health-echo-interlock");
        let echo = r#"{"name":"health.alert","payload":{"rule":"auth_401","line":"401 unauthorized"}}"#;
        feed_lines_collect_alerts(&daemon, &s, &[echo]);
        assert!(
            daemon.recent_health.lock().unwrap().is_empty(),
            "경보 기계 에코가 인터록에 기록됨: {:?}",
            daemon.recent_health.lock().unwrap()
        );
    }

    /// 테스트 전용 격리 소켓 경로 — 고유 하위 디렉터리를 만들어 그 안에 둔다. state_dir이
    /// 소켓의 '부모 디렉터리'라, 같은 temp_dir에 소켓을 두면 모든 테스트 데몬이 하나의
    /// feed.jsonl을 공유해 병렬 실행 시 서로 오염된다. 하위 디렉터리로 데몬마다 격리한다.
    fn isolated_sock(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cys-test-{tag}-{}-{}-{}",
            std::process::id(),
            now_epoch().to_bits(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("cysd.sock")
    }

    #[test]
    fn wp5_stale_pending_input_human_is_clamped_after_count_only_reset() {
        use crate::governance::InputOrigin;

        let sock = isolated_sock("wp5-stale-pending-human");
        let daemon = Daemon::new(sock.clone());
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, None, 24, 80)
            .expect("surface 생성");
        {
            let _gate = s.input_gate.lock().unwrap_or_else(|e| e.into_inner());
            let human = s.apply_pending_input(b"abc", InputOrigin::Human);
            assert_eq!((human.count, human.human), (3, 3));

            // 큐 Inject·롤백처럼 미러의 count 만 초기화한 뒤 Machine 입력을 적용한다.
            s.set_pending_input(0);
            let machine = s.apply_pending_input(b"x", InputOrigin::Machine);
            assert_eq!((machine.count, machine.human), (1, 0));
            assert_eq!(s.pending_input_bytes.load(Ordering::Relaxed), 1);
            let stored = s.pending_input.lock().unwrap_or_else(|e| e.into_inner());
            assert_eq!((stored.count, stored.human), (1, 0));
        }
        crate::governance::close_surface(&daemon, s.id, crate::governance::CloseCause::OwnerClose)
            .expect("surface 종료 및 자식 프로세스 회수");
        super::test_stop_daemon(&daemon);
        // ★(R2F-DM 2차 · B3-b) 끝정리 — 유닉스는 종전처럼 엄격(실패 = 패닉) · 윈도우는 공유 위반(os error 32)을 잠깐 다시 시도한 뒤 무시한다(이 검체는 데몬을 쥔 채 지운다).
        test_rm_rf(sock.parent().unwrap());
    }

    fn sample_feed_item(id: &str, body: String) -> FeedItem {
        FeedItem {
            request_id: id.into(),
            kind: "permission".into(),
            title: "approval".into(),
            body,
            surface_id: Some(7),
            status: "pending".into(),
            decision: None,
            created_at: now_epoch(),
            resolved_at: None,
            tier: None,
            publisher_pid: None,
            publisher_pgid: None,
            publisher_surface: None,
            risk_class: None,
            auto_route: false,
            resolver_surface: None,
            resolver_pid: None,
        }
    }

    /// O_APPEND 한 줄 쓰기. `split` 모드면 write_all을 부분 write로 강제 분할해(한 바이트씩
    /// 두 토막) "단일 write() 원자성 < write_all" 상황을 결정론적으로 재현한다. `lock`이
    /// 주어지면 open~분할쓰기 전 구간을 직렬화 — persist_feed_item이 feed_persist_lock으로
    /// 하는 것과 동형(同型)이다.
    fn append_line_for_test(
        path: &std::path::Path,
        line: &str,
        split: bool,
        lock: Option<&Mutex<()>>,
    ) {
        let _guard = lock.map(|m| m.lock().unwrap());
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        let bytes = format!("{line}\n").into_bytes();
        if split && bytes.len() >= 2 {
            // 첫 토막을 쓴 뒤 '의도적으로' 양보 — 락이 없으면 다른 스레드의 write()가
            // 이 두 토막 사이로 O_APPEND 원자단위로 끼어든다(인터리빙). write_all이 한 줄을
            // 여러 write()로 쪼갰을 때 정확히 일어나는 손상.
            let mid = bytes.len() / 2;
            f.write_all(&bytes[..mid]).unwrap();
            std::thread::yield_now();
            f.write_all(&bytes[mid..]).unwrap();
        } else {
            f.write_all(&bytes).unwrap();
        }
    }

    /// ★불변식 박제(결정론): write_all이 한 줄을 여러 write()로 분할하는 상황에서, 동시
    /// appender(feed.push·feed.reply·FeedWait 타임아웃의 서로 다른 커넥션 태스크)가 그 분할
    /// 사이로 끼어들면 JSONL이 손상되고, 손상 라인은 Daemon::new의 replay가 serde 실패로
    /// '조용히' 버려(state.rs:242) pending 승인이 영구 유실된다.
    ///
    /// 이 테스트는 분할 write를 강제(append_line_for_test의 split)해 인터리빙을 결정론적으로
    /// 만든다. 직렬화 락 없이는(아래 1단계) 손상 라인이 실제로 발생함을 먼저 입증하고,
    /// persist_feed_item이 쓰는 것과 동형인 락을 끼우면(2단계) 모든 라인이 온전히
    /// round-trip함을 박제한다. 이로써 회귀 테스트가 '이빨'을 갖는다(락 제거 시 1단계가 깨짐을
    /// 보장).
    #[test]
    fn jsonl_append_interleaving_corrupts_without_serialization_lock() {
        const THREADS: usize = 8;
        const PER_THREAD: usize = 60;
        let total = THREADS * PER_THREAD;
        let mk_line = |t: usize, i: usize| {
            // 각 라인은 유효 JSON 객체(FeedItem 직렬화 형태와 동급) — 분할 인터리빙이
            // 일어나면 깨진 JSON이 되어 from_str이 실패한다.
            serde_json::to_string(&sample_feed_item(
                &format!("req-{t}-{i}"),
                format!("body-{t}-{i}-{}", "x".repeat(64)),
            ))
            .unwrap()
        };
        let parse_ok = |path: &std::path::Path| -> (usize, usize) {
            let content = std::fs::read_to_string(path).unwrap_or_default();
            let mut lines = 0usize;
            let mut good = 0usize;
            for l in content.lines() {
                lines += 1;
                if serde_json::from_str::<FeedItem>(l).is_ok() {
                    good += 1;
                }
            }
            (lines, good)
        };

        // ── 1단계: 락 없음 + 분할 강제 → 인터리빙 손상이 실제로 발생함을 입증 ──
        // (이 단계가 손상을 못 만들면 테스트가 무의미하므로, 손상을 적극적으로 요구한다.)
        let unlocked = isolated_sock("jsonl-unlocked").with_file_name("feed.jsonl");
        let _ = std::fs::remove_file(&unlocked);
        let mut handles = Vec::new();
        for t in 0..THREADS {
            let p = unlocked.clone();
            handles.push(std::thread::spawn(move || {
                for i in 0..PER_THREAD {
                    append_line_for_test(&p, &mk_line(t, i), true, None);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let (u_lines, u_good) = parse_ok(&unlocked);
        let _ = std::fs::remove_file(&unlocked);
        // 분할 사이 인터리빙으로 라인 수가 늘거나(토막 단독 라인) 깨진 JSON이 생긴다.
        assert!(
            u_lines != total || u_good != total,
            "분할 write 동시 append가 직렬화 없이도 무손상이었다 — 재현 전제가 깨짐 \
             (lines={u_lines}, good={u_good}, expected={total}). 이 단계가 통과하면 \
             아래 락 박제가 '이빨'을 잃는다."
        );

        // ── 2단계: 동형 직렬화 락 + 동일 분할 강제 → 모든 라인 온전 ──
        // persist_feed_item이 feed_persist_lock으로 보장하는 것과 같은 불변식.
        let locked = isolated_sock("jsonl-locked").with_file_name("feed.jsonl");
        let _ = std::fs::remove_file(&locked);
        let lock = Arc::new(Mutex::new(()));
        let mut handles = Vec::new();
        for t in 0..THREADS {
            let p = locked.clone();
            let lk = Arc::clone(&lock);
            handles.push(std::thread::spawn(move || {
                for i in 0..PER_THREAD {
                    append_line_for_test(&p, &mk_line(t, i), true, Some(&lk));
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let (l_lines, l_good) = parse_ok(&locked);
        let _ = std::fs::remove_file(&locked);
        assert_eq!(l_lines, total, "직렬화 락이 있으면 라인 수가 정확히 보존돼야 한다");
        assert_eq!(
            l_good, total,
            "직렬화 락이 있으면 모든 라인이 유효 JSON으로 round-trip해야 한다 \
             (인터리빙 0건) — persist_feed_item의 feed_persist_lock 불변식"
        );
    }

    /// 실제 persist_feed_item을 동시 다발 호출해도(프로덕션 경로) feed.jsonl이 손상되지
    /// 않음을 확인하는 스모크. (플랫폼이 단일 write()를 분할하지 않으면 락 유무와 무관하게
    /// 통과할 수 있으므로 '이빨' 박제는 위 결정론 테스트가 담당한다. 여기선 프로덕션 경로가
    /// 락을 끼운 뒤에도 데드락·라인손상 없이 정상 동작하는지를 본다.)
    #[test]
    fn persist_feed_item_concurrent_smoke_no_corruption() {
        let tmp = isolated_sock("feed-persist");
        let daemon = Daemon::new(tmp.clone());
        let dir = state_dir(&daemon.socket_path);
        let feed_path = dir.join("feed.jsonl");
        let _ = std::fs::remove_file(&feed_path);

        const THREADS: usize = 8;
        const PER_THREAD: usize = 50;
        let mut handles = Vec::new();
        for t in 0..THREADS {
            let d = Arc::clone(&daemon);
            handles.push(std::thread::spawn(move || {
                for i in 0..PER_THREAD {
                    let rid = format!("req-{t}-{i}");
                    let body = format!("{rid}::{}", "한AB\"{}".repeat(2048));
                    d.persist_feed_item(&sample_feed_item(&rid, body));
                }
            }));
        }
        for h in handles {
            h.join().expect("persist thread");
        }

        let content = std::fs::read_to_string(&feed_path).expect("read feed.jsonl");
        let mut seen = std::collections::HashSet::new();
        for line in content.lines() {
            let item: FeedItem = serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("feed.jsonl 라인 손상: {e}; 길이={}B", line.len()));
            seen.insert(item.request_id);
        }
        let expected = THREADS * PER_THREAD;
        assert_eq!(seen.len(), expected, "고유 request_id 유실");

        let _ = std::fs::remove_file(&feed_path);
        let _ = std::fs::remove_file(&tmp);
    }

    /// ★프로덕션 경로 결합 회귀: persist_feed_item이 실제로 feed_persist_lock을 쥔 채
    /// 쓰는지 결정론적으로 박제한다. 락을 외부에서 잡고 있으면 persist_feed_item은 파일에
    /// 손도 못 대야 한다(차단). 누군가 guard 한 줄을 제거하면(수정 회귀) 이 테스트가
    /// 즉시 실패한다 — 플랫폼의 write() 분할 여부와 무관한 '이빨'.
    #[test]
    fn persist_feed_item_holds_feed_persist_lock_during_write() {
        let tmp = isolated_sock("feed-lockheld");
        let daemon = Daemon::new(tmp.clone());
        let dir = state_dir(&daemon.socket_path);
        let feed_path = dir.join("feed.jsonl");
        let _ = std::fs::remove_file(&feed_path);

        // 외부에서 락을 선점한 상태로 persist를 호출하는 스레드를 띄운다.
        let guard = daemon.feed_persist_lock.lock().unwrap();
        let d = Arc::clone(&daemon);
        let writer = std::thread::spawn(move || {
            d.persist_feed_item(&sample_feed_item("locked-req", "x".into()));
        });

        // 락을 쥔 동안에는 파일이 생성/기록되지 않아야 한다(persist가 락에서 대기 중).
        std::thread::sleep(std::time::Duration::from_millis(150));
        let blocked = std::fs::read_to_string(&feed_path)
            .map(|c| c.contains("locked-req"))
            .unwrap_or(false);
        assert!(
            !blocked,
            "feed_persist_lock을 외부가 쥐고 있는데 persist_feed_item이 기록을 진행했다 — \
             write가 feed_persist_lock 임계영역 밖이다(수정 회귀: guard 누락)"
        );

        // 락 해제 → persist가 진행돼 기록이 나타나야 한다.
        drop(guard);
        writer.join().expect("persist thread");
        let after = std::fs::read_to_string(&feed_path).unwrap_or_default();
        assert!(
            after.contains("locked-req"),
            "락 해제 후 persist_feed_item이 정상 기록해야 한다"
        );

        let _ = std::fs::remove_file(&feed_path);
        let _ = std::fs::remove_file(&tmp);
    }

    // ── 델타-read 커서/scrollback 일관성 (state.rs writer ↔ handlers.rs·main.rs reader) ──
    // ★레이스 박제: ingest_output의 scrollback push(N)와 line_count.fetch_add(N)이 분리되면
    // (두 임계영역), reader(read_text·wait_for)가 '증가 전 total + push 후 sb.len()'을 관측해
    // oldest = total - sb.len() 이 실제보다 N 작아지고 skip = start - oldest 가 N 과도해져
    // 최신 N라인을 건너뛴다. 수정은 둘을 같은 scrollback 락 아래로 묶어 reader가 락 보유 중
    // (line_count, sb.len)을 항상 일관되게 보게 한다. 이 테스트는 프로덕션 델타-math를 1:1
    // 미러링해, '레이스 관측' 입력에서 라인 누락이 일어남을 드러내고(버그 재현), '락-일관 관측'
    // 입력에서는 누락이 없음을 박제한다(수정 회귀 차단).

    /// read_text/wait_for의 델타 오프셋 계산을 프로덕션과 1:1로 미러링한 순수 함수.
    /// 반환: (반환 라인들, 시작 절대 라인번호 start). sb는 현재 scrollback 스냅샷,
    /// observed_total은 reader가 본 line_count, since는 요청 커서.
    fn delta_slice(sb: &VecDeque<String>, observed_total: u64, since: u64) -> (Vec<String>, u64) {
        let oldest = observed_total.saturating_sub(sb.len() as u64); // sb[0]의 라인 번호
        let start = since.max(oldest);
        let skip = (start - oldest) as usize;
        let lines: Vec<String> = sb.iter().skip(skip).cloned().collect();
        (lines, start)
    }

    #[test]
    fn delta_read_race_skips_latest_lines_when_count_lags_scrollback() {
        // scrollback이 가득 찬(SCROLLBACK_LINES) 상태에서 writer가 N라인을 push한 직후,
        // fetch_add가 아직 반영되지 않은 '레이스 관측'을 모델링한다.
        let cap = SCROLLBACK_LINES;
        let n: u64 = 3; // 이번 틱에 추가된 라인 수
        // 소비된 누적 라인 수(=line_count): push 반영 후의 진짜 값.
        let true_total: u64 = cap as u64 + 100; // 이미 100라인이 FIFO에서 퇴출된 상태
        // 현재 scrollback(가득 참): 절대 라인번호 [true_total-cap, true_total) 를 담는다.
        let mut sb: VecDeque<String> = VecDeque::with_capacity(cap);
        for ln in (true_total - cap as u64)..true_total {
            sb.push_back(format!("line-{ln}"));
        }
        assert_eq!(sb.len(), cap);

        // reader가 '직전에 읽은' 커서: 최신 N라인 직전(=true_total - n)부터 받기를 원한다.
        let since = true_total - n;

        // (A) 레이스 관측: writer가 push는 마쳤으나(sb는 최신) line_count는 아직 옛값(-n).
        let raced_total = true_total - n;
        let (raced_lines, _raced_start) = delta_slice(&sb, raced_total, since);
        // 버그 증상: 최신 N라인을 받아야 하는데, oldest가 n 작아져 skip이 n 과도 → 라인 누락.
        assert!(
            raced_lines.len() < n as usize,
            "레이스 관측에서 최신 {n}라인이 건너뛰어져야(버그 재현) 하는데 {}라인 반환됨",
            raced_lines.len()
        );
        // 구체 박제: 정확히 가장 최신 n라인이 통째로 누락된다(이 시나리오에선 0라인 반환).
        assert_eq!(
            raced_lines.len(),
            0,
            "가득 찬 scrollback·count -n 관측에선 요청한 최신 {n}라인이 전부 누락"
        );

        // (B) 락-일관 관측(수정 후): reader가 scrollback 락 보유 중 line_count를 읽으므로
        // (sb.len, total)이 항상 짝이 맞는다 → 옛 total은 옛 sb와만, 새 total은 새 sb와만 짝.
        // 새 total(=true_total)과 새 sb(현재 스냅샷)의 일관 관측에서는 누락이 없어야 한다.
        let (consistent_lines, consistent_start) = delta_slice(&sb, true_total, since);
        assert_eq!(consistent_start, since, "일관 관측에선 start가 요청 커서와 일치");
        assert_eq!(
            consistent_lines.len(),
            n as usize,
            "일관 관측에선 요청한 최신 {n}라인이 정확히 반환(누락 0)"
        );
        let expected: Vec<String> = ((true_total - n)..true_total)
            .map(|ln| format!("line-{ln}"))
            .collect();
        assert_eq!(consistent_lines, expected, "반환 라인 내용·순서가 정확");
    }

    #[test]
    fn delta_read_race_is_masked_until_scrollback_has_evicted() {
        // ★레이스 경계 박제: 퇴출이 한 번도 없었던(미가득) scrollback에서는 항상
        // line_count == sb.len() 이므로 oldest = total - sb.len() = 0 이고,
        // saturating_sub가 옛 total(-n)에서도 0으로 클램프해 레이스가 '가려진다'.
        // 즉 이 버그는 FIFO 퇴출(oldest>0)이 발생한 가득 찬 scrollback에서만 발현한다.
        let n: u64 = 5;
        let true_total: u64 = 40; // 누적 40라인, 퇴출 없이 전부 존재(미가득)
        let mut sb: VecDeque<String> = VecDeque::new();
        for ln in 0..true_total {
            sb.push_back(format!("L{ln}"));
        }
        assert!((sb.len() as u64) == true_total, "미가득: total == sb.len()");
        let since = true_total - n; // 최신 n라인 요청

        // 레이스 관측이어도(옛 total) oldest가 0으로 클램프돼 누락이 일어나지 않는다.
        let (raced_lines, raced_start) = delta_slice(&sb, true_total - n, since);
        assert_eq!(raced_start, since);
        assert_eq!(
            raced_lines.len(),
            n as usize,
            "미가득 scrollback에선 saturating_sub가 레이스를 흡수 — 누락 없음(경계 박제)"
        );
        // 일관 관측도 동일 결과 — 미가득 구간은 두 경로가 합치.
        let (consistent_lines, _) = delta_slice(&sb, true_total, since);
        assert_eq!(consistent_lines.len(), n as usize);
    }

    #[test]
    fn ingest_increments_line_count_under_scrollback_lock() {
        // ★수정 박제(구조 검증): writer가 scrollback 락을 보유하는 동안 line_count가
        // push 라인 수만큼 증가해야 한다. 락을 외부에서 쥔 채 ingest 경로의 (push+증가)
        // 임계영역을 모델링하고, 락 해제 전에 line_count가 이미 반영됐는지 확인한다.
        // (실 ingest_output은 Surface/PTY 결합으로 직접 구동이 비싸므로, 같은 락 아래
        //  push·fetch_add를 수행하는 임계영역만 동형으로 재현한다.)
        use std::sync::atomic::AtomicU64;
        let sb = Mutex::new(VecDeque::<String>::new());
        let line_count = AtomicU64::new(0);

        let completed = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        {
            // ingest_output의 임계영역과 동형: 락 보유 중 push 후 같은 락 아래 fetch_add.
            let mut g = sb.lock().unwrap();
            for line in &completed {
                if g.len() >= SCROLLBACK_LINES {
                    g.pop_front();
                }
                g.push_back(line.clone());
            }
            line_count.fetch_add(completed.len() as u64, Ordering::Relaxed);
            // ★핵심 불변식: 락을 아직 쥔 시점에 line_count가 이미 sb.len과 일관해야 한다.
            assert_eq!(
                line_count.load(Ordering::Relaxed),
                g.len() as u64,
                "락 보유 중 (line_count, sb.len)이 일관 — fetch_add가 락 임계영역 안에서 수행됨"
            );
        }
        assert_eq!(line_count.load(Ordering::Relaxed), 3);
    }

    // ─────────────────────────────────────────────────────────────────────────
    // ★G1(W2-A) — 큐 WAL: 파일 등장순 보존·레거시 합성·queue_seq 시드·라운드트립 핀
    // ─────────────────────────────────────────────────────────────────────────

    /// WAL 테스트 전용 격리 dir — 단조 카운터로 같은 초 병렬 실행 간 공유를 차단
    /// (handlers::isolated_daemon 관례 동형).
    fn queue_wal_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cys-qwal-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// 레거시(구 WAL: mid/surface_id/text/role만) 합성 핀 — id=mid 재사용·seq=파일 등장순
    /// 재발급·enqueued_at=**복원 시각**(0.0 금지 · BLOCKER: 0.0이면 업그레이드 재기동 직후
    /// 전 항목이 wait≈수십억 초로 즉시 overdue 최전선 배달되는 stale 백로그 폭주). dedup은
    /// 파일 첫 등장 승.
    #[test]
    fn load_queue_state_legacy_synthesizes_id_seq_and_restore_time() {
        let dir = queue_wal_dir("legacy");
        let before = now_epoch();
        std::fs::write(
            dir.join("queue-state.json"),
            r#"[{"mid":"qaaa","surface_id":3,"text":"첫 메시지","role":"master"},
                {"mid":"qbbb","surface_id":3,"text":"둘째","role":"master"},
                {"mid":"qaaa","surface_id":3,"text":"첫 메시지","role":"master"}]"#,
        )
        .unwrap();
        let out = load_queue_state(&dir).rows;
        assert_eq!(out.len(), 2, "mid dedup — 파일 첫 등장 승");
        assert_eq!(out[0]["id"], json!("qaaa"), "id=mid 재사용(재기동 간 안정)");
        assert_eq!(out[1]["id"], json!("qbbb"));
        assert_eq!(out[0]["seq"].as_u64(), Some(1), "seq=파일 등장순 재발급");
        assert_eq!(out[1]["seq"].as_u64(), Some(2));
        for it in &out {
            let ea = it["enqueued_at"].as_f64().expect("enqueued_at 합성 필수");
            assert!(
                ea >= before && ea <= now_epoch() + 1.0,
                "enqueued_at은 복원 시각이어야 한다(0.0 금지 · BLOCKER): {ea}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 순서 보존 회귀 핀 — 종전 HashMap.into_values()는 해시-랜덤 순서라 12건 규모에서
    /// 확률적으로 반드시 뒤섞였다(Vec+HashSet 재작성의 존재 이유). 신-포맷 필드
    /// (id/seq/enqueued_at/from/origin)는 재합성 없이 원값 보존.
    #[test]
    fn load_queue_state_preserves_file_order_and_new_fields() {
        let dir = queue_wal_dir("order");
        let arr: Vec<serde_json::Value> = (0..12)
            .map(|i| {
                json!({
                    "mid": format!("qm{i}"), "id": format!("qid.{i}"), "seq": i + 100,
                    "surface_id": 7, "role": "worker", "text": format!("m{i}"),
                    "enqueued_at": 1000.0 + i as f64, "from": "surface:9", "origin": "send",
                })
            })
            .collect();
        std::fs::write(dir.join("queue-state.json"), serde_json::to_string(&arr).unwrap())
            .unwrap();
        let out = load_queue_state(&dir).rows;
        assert_eq!(out.len(), 12);
        for (i, it) in out.iter().enumerate() {
            assert_eq!(
                it["id"],
                json!(format!("qid.{i}")),
                "파일 등장순 보존(해시-랜덤 순서 회귀 핀)"
            );
            assert_eq!(it["seq"].as_u64(), Some(i as u64 + 100), "seq 원값 보존(재발급 금지)");
            assert_eq!(it["enqueued_at"].as_f64(), Some(1000.0 + i as f64), "원값 보존(재합성 금지)");
            assert_eq!(it["from"], json!("surface:9"));
            assert_eq!(it["origin"], json!("send"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// id·mid 둘 다 없는 항목은 신원 불능 — 복원하지 않는다(fail-safe · 종전 mid-필수와 동일 방향).
    #[test]
    fn load_queue_state_drops_identityless_entries() {
        let dir = queue_wal_dir("noid");
        std::fs::write(
            dir.join("queue-state.json"),
            r#"[{"surface_id":3,"text":"신원 없음"},{"mid":"qok","surface_id":3,"text":"정상"}]"#,
        )
        .unwrap();
        let out = load_queue_state(&dir).rows;
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], json!("qok"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// [WAL 왕복 + queue_seq 시드] persist→load 라운드트립: id/seq/enqueued_at/from/origin·
    /// role·mid(구 데몬 롤백 하위호환 병기) 보존 + 시드 = 복원 항목 max(seq)+1(재기동 후 발급
    /// seq가 살아있는 복원 항목과 절대 불충돌) + id 조립 = boot 식별자(started_at) + seq.
    #[test]
    fn queue_seq_seeds_from_wal_max_and_persist_load_roundtrip() {
        let dir = queue_wal_dir("seed");
        std::fs::write(
            dir.join("queue-state.json"),
            r#"[{"mid":"qzz","id":"qzz","seq":7,"surface_id":3,"role":"ghost-role",
                 "text":"복원 대기","enqueued_at":1234.5,"from":"surface:3","origin":"send"}]"#,
        )
        .unwrap();
        let daemon = Daemon::new(dir.join("cysd.sock"));
        assert_eq!(daemon.queue_seq.load(Ordering::SeqCst), 8, "시드 = max(seq)+1");
        let e = daemon.next_queue_entry("본문".into(), Some("surface:1".into()), "send");
        assert_eq!(e.seq, 8);
        assert_eq!(
            e.id,
            format!("q{:x}.8", daemon.started_at as u64),
            "id = boot 식별자(started_at) + seq — 재기동 간 충돌 차단"
        );
        assert!(e.enqueued_at > 0.0);
        // 라이브 surface 큐 + 미소비 restored 병존 → persist → load 필드 보존
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("w2a-role".into()), 24, 80)
            .expect("create surface");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        s.pending_queue.lock().unwrap().push_back(e.clone());
        daemon.persist_queue_state();
        let out = load_queue_state(&dir).rows;
        assert_eq!(out.len(), 2, "라이브 1 + restored 1");
        let live = out
            .iter()
            .find(|it| it["id"] == json!(e.id))
            .expect("라이브 항목이 WAL에 있어야 한다");
        assert_eq!(live["seq"].as_u64(), Some(8));
        assert_eq!(live["text"], json!("본문"));
        assert_eq!(live["enqueued_at"].as_f64(), Some(e.enqueued_at), "f64 왕복 보존");
        assert_eq!(live["from"], json!("surface:1"));
        assert_eq!(live["origin"], json!("send"));
        assert_eq!(live["role"], json!("w2a-role"));
        assert_eq!(
            live["mid"],
            json!(queue_mid(s.id, "본문")),
            "mid 병기 = 구 데몬 롤백 하위호환(구 코드는 mid/surface_id/text/role만 읽음)"
        );
        let restored = out
            .iter()
            .find(|it| it["id"] == json!("qzz"))
            .expect("미소비 restored 항목 보존");
        assert_eq!(restored["seq"].as_u64(), Some(7));
        assert_eq!(restored["enqueued_at"].as_f64(), Some(1234.5));
        // 정리 — 스폰 자식 회수·배경 스레드 종료 후 임시 dir 제거
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// rehome(기계 이식분) 핀 — WAL 원값(id/seq/enqueued_at/from/origin)이 QueueEntry로
    /// 보존 승계되는지 확인(정렬 병합은 W2-C 별도 티켓 — 여기서는 필드 관통만 고정).
    #[test]
    fn rehome_restores_queue_entry_with_original_metadata() {
        let dir = queue_wal_dir("rehome");
        std::fs::write(
            dir.join("queue-state.json"),
            r#"[{"mid":"qrr","surface_id":3,"role":"w2a-rehome","text":"레거시 복원"}]"#,
        )
        .unwrap();
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("w2a-rehome".into()), 24, 80)
            .expect("create surface");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        assert_eq!(daemon.rehome_restored_queue(), 1);
        let q = s.pending_queue.lock().unwrap();
        let e = q.front().expect("rehome된 항목");
        assert_eq!(e.id, "qrr", "레거시 id=mid 승계(재기동 간 안정 ID)");
        assert_eq!(e.seq, 1, "load가 합성한 파일 등장순 seq 승계");
        assert!(e.enqueued_at > 0.0, "복원 시각 합성 승계(0.0 금지)");
        assert_eq!(e.text, "레거시 복원");
        assert_eq!(e.origin, "wal-legacy", "레거시 origin 표기");
        drop(q);
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ─── ★G1(W2-C): rehome 정렬 병합 + queue_merge_insert_pos 순수 핀 ─────────

    fn w2c_entry(id: &str, seq: u64, enqueued_at: f64) -> QueueEntry {
        QueueEntry {
            id: id.to_string(),
            seq,
            text: format!("본문 {id}"),
            enqueued_at,
            from: None,
            origin: "send".to_string(),
            ttl_secs: None,
            paused_total_secs: 0.0,
            expired_at: None,
            revived_at: None,
            expired_notified: false,
            claude_slot: None,
            receipt: Value::Null,
            expired_event_sent: false,
            authoritative: false,
        }
    }

    /// 순수 판정자 핀 — (enqueued_at, seq) 삽입 위치: 동률은 기존/선삽입 승(stable),
    /// enqueued_at 동률·역행은 seq 타이브레이커, NaN은 기존 승(보수적), 빈 큐는 0(=append).
    #[test]
    fn queue_merge_insert_pos_orders_by_enqueued_at_then_seq() {
        let empty: VecDeque<QueueEntry> = VecDeque::new();
        assert_eq!(queue_merge_insert_pos(&empty, 10.0, 1), 0, "빈 큐 = append 위치 0");
        let q: VecDeque<QueueEntry> =
            vec![w2c_entry("a", 1, 10.0), w2c_entry("b", 2, 20.0)].into();
        assert_eq!(queue_merge_insert_pos(&q, 5.0, 9), 0, "전원보다 과거 → 최전선");
        assert_eq!(queue_merge_insert_pos(&q, 15.0, 9), 1, "사이 시각 → 중간 삽입");
        assert_eq!(queue_merge_insert_pos(&q, 30.0, 9), 2, "전원보다 신규 → append");
        // 동률 enqueued_at: seq 타이브레이커(boot 내 단조 — 시계 스큐 방어).
        assert_eq!(queue_merge_insert_pos(&q, 10.0, 0), 0, "동시각·더 작은 seq → 앞");
        assert_eq!(queue_merge_insert_pos(&q, 10.0, 1), 1, "동시각·동일 seq → 기존 승(stable)");
        assert_eq!(queue_merge_insert_pos(&q, 10.0, 5), 1, "동시각·더 큰 seq → 뒤");
        // NaN(비교 불능): 기존 항목 승 — 순서의 1차 진실은 deque 위치.
        let nan_q: VecDeque<QueueEntry> = vec![w2c_entry("n", 3, f64::NAN)].into();
        assert_eq!(queue_merge_insert_pos(&nan_q, 10.0, 1), 1, "NaN 기존 항목 → append");
    }

    /// ★결함 3(순서 역전) 봉인 핀 — 재기동 전 구 항목(enqueued_at 과거)이 재기동 직후
    /// enqueue된 신규 라이브 항목보다 **앞**에 병합된다. 종전 무조건 push_back이면
    /// [라이브, (파일순) 구2, 구1]이 되어 이 테스트가 실패한다. WAL 파일은 일부러
    /// (enqueued_at, seq) 역순으로 적어 배치 정렬까지 함께 핀한다.
    /// + queue.rehomed 이벤트: queue_entry_ids 병합 순서·reordered=true·role·
    ///   `entry_ids` 키(W-id 에코 계약) 절대 부재.
    #[test]
    fn rehome_sorted_merge_places_restored_before_newer_live_entries() {
        let dir = queue_wal_dir("w2c-merge");
        std::fs::write(
            dir.join("queue-state.json"),
            // ★(0.14.31 · WP-5 M) 픽스처 보정: enqueued_at 100/200(1970년)은 기본 TTL 6h 로는 복원
            //   시점에 만료돼 만료 큐로 간다(정본 M "재기동 시 보존 시각 기준 재계산"). 이 핀은
            //   정렬 병합만 재므로 항목별 `ttl_secs:0`(만료 없음 · 명시 opt-out)으로 고정한다.
            r#"[{"id":"qold.2","seq":2,"surface_id":9,"role":"w2c-merge","text":"재기동 전 2","enqueued_at":200.0,"origin":"send","ttl_secs":0},
                {"id":"qold.1","seq":1,"surface_id":9,"role":"w2c-merge","text":"재기동 전 1","enqueued_at":100.0,"origin":"send","ttl_secs":0}]"#,
        )
        .unwrap();
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("w2c-merge".into()), 24, 80)
            .expect("create surface");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        // 재기동 직후 도착한 신규 라이브 메시지(enqueued_at=now ≫ 200.0).
        let live = daemon.next_queue_entry("재기동 후 신규".into(), None, "send");
        s.pending_queue.lock().unwrap().push_back(live.clone());
        assert_eq!(daemon.rehome_restored_queue(), 2);
        {
            let q = s.pending_queue.lock().unwrap();
            let order: Vec<&str> = q.iter().map(|e| e.id.as_str()).collect();
            assert_eq!(
                order,
                vec!["qold.1", "qold.2", live.id.as_str()],
                "구 항목이 (enqueued_at, seq) 순으로 신규 라이브 앞에 병합돼야 한다(결함 3 봉인)"
            );
        }
        let rehomed: Vec<serde_json::Value> = daemon
            .bus
            .replay_after(0)
            .into_iter()
            .filter(|e| e["name"] == json!("queue.rehomed"))
            .collect();
        assert_eq!(rehomed.len(), 1, "role 배치당 1회 발행");
        let ev = &rehomed[0];
        assert_eq!(ev["category"], json!("queue"));
        assert_eq!(ev["surface_id"], json!(s.id));
        assert_eq!(ev["payload"]["count"], json!(2));
        assert_eq!(
            ev["payload"]["queue_entry_ids"],
            json!(["qold.1", "qold.2"]),
            "queue_entry_ids = 병합 삽입 순서"
        );
        assert_eq!(ev["payload"]["role"], json!("w2c-merge"));
        assert_eq!(ev["payload"]["reordered"], json!(true), "기존 라이브 항목이 뒤로 밀림");
        // ★(0.14.31 · 성찰 Q7) `entry_ids` 는 additive **W-id 에코**다 — 소비자(report_gate)가
        //   "폐기가 아니라 아직 살아서 이동 중" 을 알고 inflight 의 TTL 창을 되감는 조인 키다
        //   (그러지 않으면 park·rehome 이 seen TTL 을 넘길 때 같은 사건이 다시 enqueue 된다).
        //   명명 계약(성찰 BLOCKER)이 금지하는 것은 **키명 재사용** — 큐 항목 id 를 이 키에 싣는
        //   것 — 이지 키의 존재가 아니다. 이 배치의 본문에는 W-id 가 없으므로 에코는 빈 배열이고,
        //   큐 항목 id 는 어느 것도 여기 들어오지 않는다.
        let echo = ev["payload"]["entry_ids"]
            .as_array()
            .cloned()
            .expect("W-id 에코 키가 없다 — 소비자가 inflight 를 되감지 못한다");
        assert!(echo.is_empty(), "W-id 없는 본문인데 에코가 비어 있지 않다: {echo:?}");
        assert!(
            !echo.iter().any(|v| v == "qold.1" || v == "qold.2"),
            "entry_ids 키명 재사용 금지(성찰 BLOCKER) — 큐 항목 id 가 W-id 에코 키에 실렸다"
        );
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 대조군 — 대상 큐가 비어 있으면 순수 append(기존 항목 밀림 없음) → reordered=false.
    /// 배치 정렬(파일 역순 → (enqueued_at, seq) 오름차순)은 여기서도 유지된다.
    #[test]
    fn rehome_into_empty_queue_reports_reordered_false() {
        let dir = queue_wal_dir("w2c-empty");
        std::fs::write(
            dir.join("queue-state.json"),
            // ★(0.14.31 · WP-5 M) 픽스처 보정: 1970년 enqueued_at 은 기본 TTL 로 복원 시점 만료 —
            //   정렬 핀이므로 `ttl_secs:0`(명시 opt-out)으로 만료 축을 끈다(위 merge 핀과 동일).
            r#"[{"id":"qe.2","seq":2,"surface_id":9,"role":"w2c-empty","text":"둘","enqueued_at":200.0,"origin":"send","ttl_secs":0},
                {"id":"qe.1","seq":1,"surface_id":9,"role":"w2c-empty","text":"하나","enqueued_at":100.0,"origin":"send","ttl_secs":0}]"#,
        )
        .unwrap();
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("w2c-empty".into()), 24, 80)
            .expect("create surface");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        assert_eq!(daemon.rehome_restored_queue(), 2);
        {
            let q = s.pending_queue.lock().unwrap();
            let order: Vec<&str> = q.iter().map(|e| e.id.as_str()).collect();
            assert_eq!(order, vec!["qe.1", "qe.2"], "빈 큐에도 배치 정렬 순서 유지");
        }
        let ev = daemon
            .bus
            .replay_after(0)
            .into_iter()
            .find(|e| e["name"] == json!("queue.rehomed"))
            .expect("queue.rehomed 발행");
        assert_eq!(ev["payload"]["reordered"], json!(false), "밀린 기존 항목 없음");
        assert_eq!(ev["payload"]["queue_entry_ids"], json!(["qe.1", "qe.2"]));
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W2-C 신규 이벤트 payload 빌더 스키마 핀 — queue.rehomed / queue.migrated.
    /// json! payload는 컴파일러 강제 밖 — 키 존재·순서 보존·`entry_ids` 부재를 고정한다.
    #[test]
    fn queue_rehomed_and_migrated_payloads_pin_schema() {
        let batch = vec![w2c_entry("qr.1", 1, 10.0), w2c_entry("qr.2", 2, 20.0)];
        let p = queue_rehomed_payload("worker", &batch, true);
        assert_eq!(p["count"], json!(2));
        assert_eq!(p["queue_entry_ids"], json!(["qr.1", "qr.2"]), "병합 삽입 순서 보존");
        assert_eq!(p["role"], json!("worker"));
        assert_eq!(p["reordered"], json!(true));
        // ★(0.14.31 · 성찰 Q7) `entry_ids` = additive **W-id 에코**(소비자의 inflight TTL 되감기).
        //   명명 계약(성찰 BLOCKER)은 **키명 재사용** 금지다 — 아래 두 단언이 그것을 집행한다:
        //   본문에 W-id 가 없으면 빈 배열이고, 있으면 그 W-id 만 담는다(큐 항목 id 는 절대 아니다).
        assert_eq!(p["entry_ids"], json!([]), "W-id 없는 본문의 에코가 빈 배열이 아니다");
        let mut wa = w2c_entry("qr.3", 3, 30.0);
        wa.text = "[wakeup W-0000abc123] 지시".into();
        let mut wb = w2c_entry("qr.4", 4, 40.0);
        wb.text = "[wakeup W-0000abc123] 중복 · [wakeup W-0000def456] 둘째".into();
        let pw = queue_rehomed_payload("worker", &[wa, wb], false);
        assert_eq!(
            pw["entry_ids"],
            json!(["W-0000abc123", "W-0000def456"]),
            "W-id 에코가 등장순·중복 제거가 아니다"
        );
        assert_eq!(
            pw["queue_entry_ids"],
            json!(["qr.3", "qr.4"]),
            "두 id 체계가 한 키에 섞였다(성찰 BLOCKER)"
        );

        let m = queue_migrated_payload(3, 7, "master", &batch);
        assert_eq!(m["from_surface"], json!(3));
        assert_eq!(m["to_surface"], json!(7));
        assert_eq!(m["queue_entry_ids"], json!(["qr.1", "qr.2"]), "append 순서 보존");
        assert_eq!(m["role"], json!("master"));
        assert!(m.get("entry_ids").is_none(), "entry_ids 키명 재사용 금지(성찰 BLOCKER)");
    }

    /// ★G1(W2-E) queue.reordered payload 스키마 핀 — 강제 배달의 비머리 끌어올림 기록.
    /// 단수 키는 명명 계약대로 `queue_entry_id`(`entry_id` 키명 절대 부재 — 성찰 BLOCKER),
    /// to_index 는 항상 0(머리), cause 어휘는 "force_deliver" 하나(supersede 릴리스 제외).
    #[test]
    fn queue_reordered_payload_pins_schema() {
        let e = w2c_entry("qx.4", 4, 40.0);
        let p = queue_reordered_payload("surface:9", &e, 2, "force_deliver");
        assert_eq!(p["surface_ref"], json!("surface:9"));
        assert_eq!(p["queue_entry_id"], json!("qx.4"), "단수 키 = queue_entry_id(명명 계약)");
        assert_eq!(p["seq"], json!(4));
        assert_eq!(p["from_index"], json!(2));
        assert_eq!(p["to_index"], json!(0), "끌어올림 목적지는 항상 머리(0)");
        assert_eq!(p["cause"], json!("force_deliver"));
        assert!(p.get("entry_id").is_none(), "entry_id 키명 금지(W-id 에코 체계와 혼동 차단)");
        assert!(p.get("entry_ids").is_none(), "entry_ids 키명 재사용 금지(성찰 BLOCKER)");
    }

    // ─── ★G1(W2-B): 큐 이벤트 payload 빌더 스키마 핀 ─────────────────────────
    // json! 페이로드는 컴파일러 강제 밖 — 기존 키(소비자 계약)와 additive 키를 여기서 고정.

    fn w2b_entry(id: &str, seq: u64, text: &str, enqueued_at: f64) -> QueueEntry {
        QueueEntry {
            id: id.to_string(),
            seq,
            text: text.to_string(),
            enqueued_at,
            from: Some("surface:1".to_string()),
            origin: "send".to_string(),
            ttl_secs: None,
            paused_total_secs: 0.0,
            expired_at: None,
            revived_at: None,
            expired_notified: false,
            claude_slot: None,
            receipt: Value::Null,
            expired_event_sent: false,
            authoritative: false,
        }
    }

    /// 폐기 3발행처 공용 스키마 핀 — reason 어휘 3종 전부에서 기존 키(reason/count/bytes)
    /// 값 불변 + queue_entry_ids 순서 보존. `entry_ids` 키(W-id 에코 계약)는 절대 부재.
    /// ★G4(W4-C): reclaim=None(기존 경로 전부)이면 cleared_by/via 키 자체가 없어야 하고
    /// (payload 바이트 동일 = 하위호환의 기계 증명), Some 이면 두 키만 additive 로 실린다.
    #[test]
    fn queue_dropped_payload_pins_existing_keys_and_adds_queue_entry_ids() {
        let dropped = vec![w2b_entry("qa.1", 1, "첫", 10.0), w2b_entry("qa.2", 2, "둘째", 20.0)];
        for reason in ["process_exited", "surface_closed", "cleared"] {
            let p = queue_dropped_payload(reason, &dropped, None);
            assert_eq!(p["reason"], json!(reason), "기존 키 reason 불변");
            assert_eq!(p["count"], json!(2), "기존 키 count 불변");
            assert_eq!(
                p["bytes"],
                json!("첫".len() + "둘째".len()),
                "기존 키 bytes = 본문 바이트 합 불변"
            );
            assert_eq!(
                p["queue_entry_ids"],
                json!(["qa.1", "qa.2"]),
                "additive queue_entry_ids — 큐 순서 보존"
            );
            // ★(0.14.31 · 성찰 Q6) `entry_ids` 는 **W-id 에코 전용**이다 — 두 id 체계가 한 키명을
            //   공유하면 disarm 조인이 오염된다. 이 검체의 본문에는 W-id 가 없으므로 **빈 배열**이고,
            //   무엇보다 `queue_entry_ids` 와 **같지 않아야** 한다(키명 재사용 금지의 실체).
            assert_eq!(
                p["entry_ids"],
                json!([] as [&str; 0]),
                "W-id 가 없는 본문인데 entry_ids 에 무언가 실렸다 — 조인 키 오염"
            );
            assert_ne!(
                p["entry_ids"], p["queue_entry_ids"],
                "entry_ids 에 큐 항목 id 가 실렸다 — javis_report_gate disarm 조인이 오염된다"
            );
            assert!(
                p.get("cleared_by").is_none() && p.get("via").is_none(),
                "reclaim=None(기존 3발행처)인데 cleared_by/via 키가 실렸다 — 하위호환 파손"
            );
        }
        // 빈 drain 은 발행처가 발행 자체를 생략하지만, 빌더 자체도 안전해야 한다.
        let empty = queue_dropped_payload("cleared", &[], None);
        assert_eq!(empty["count"], json!(0));
        assert_eq!(empty["queue_entry_ids"], json!([] as [&str; 0]));
        assert_eq!(empty["entry_ids"], json!([] as [&str; 0]));
        // ★(0.14.31 · 성찰 Q6) 본문에 W-id 가 실려 있으면 **등장 순서 보존 · 중복 제거**로 에코한다
        //   (`queue.delivered`·`queue.expired` 와 같은 산식 — `governance::wakeup_entry_ids`).
        let with_wid = vec![
            w2b_entry("qb.1", 1, "[wakeup W-a1b2c3] 보고 요망", 10.0),
            w2b_entry("qb.2", 2, "[wakeup W-a1b2c3] 중복 · [wakeup W-ff00] 둘째", 20.0),
        ];
        let echoed = queue_dropped_payload("surface_closed", &with_wid, None);
        assert_eq!(
            echoed["entry_ids"],
            json!(["W-a1b2c3", "W-ff00"]),
            "폐기 통지에 W-id 에코가 없다/틀렸다 — 소비자에게 종결이 도달하지 않아 TTL 마다 재enqueue 된다"
        );
        assert_eq!(
            echoed["queue_entry_ids"],
            json!(["qb.1", "qb.2"]),
            "queue_entry_ids 의미가 바뀌었다(두 체계 혼선)"
        );
        // ★G4(W4-C) exited_reclaim 예외 경유: cleared_by/via 두 키만 additive — 기존 키 불변.
        let reclaimed = queue_dropped_payload("cleared", &dropped, Some((7, "exited_reclaim")));
        assert_eq!(reclaimed["reason"], json!("cleared"), "reclaim 경유도 기존 키 reason 불변");
        assert_eq!(reclaimed["count"], json!(2), "reclaim 경유도 기존 키 count 불변");
        assert_eq!(reclaimed["cleared_by"], json!(7), "additive cleared_by = 발신 surface id");
        assert_eq!(reclaimed["via"], json!("exited_reclaim"), "additive via = 예외 경로 태그");
    }

    /// enqueue 3경로 공용 스키마 핀 — 기존 키(bytes/depth/from · send-key 만 key) 불변 +
    /// queue_entry_id/seq/enqueued_at additive. key 는 send-key 경로에서만 존재한다.
    #[test]
    fn queue_enqueued_payload_pins_existing_keys_and_additive_ids() {
        // send 경로꼴: from = 클라이언트 문자열 or null, key 없음.
        let e = w2b_entry("qb.5", 5, "안녕", 111.5);
        let p = queue_enqueued_payload(&e, 3, json!("w1"), None);
        assert_eq!(p["bytes"], json!("안녕".len()), "기존 키 bytes 불변(UTF-8 바이트)");
        assert_eq!(p["depth"], json!(3), "기존 키 depth 불변");
        assert_eq!(p["from"], json!("w1"), "기존 키 from 불변(호출자 전달값 그대로)");
        assert!(p.get("key").is_none(), "send 경로에 key 키 없음(무회귀)");
        assert_eq!(p["queue_entry_id"], json!("qb.5"), "additive 조준점");
        assert_eq!(p["seq"], json!(5));
        assert_eq!(p["enqueued_at"], json!(111.5));

        // send-key 경로꼴: text="" → bytes 0, key="Return" 유지.
        let ek = w2b_entry("qb.6", 6, "", 112.0);
        let pk = queue_enqueued_payload(&ek, 1, json!(null), Some("Return"));
        assert_eq!(pk["bytes"], json!(0), "send-key 는 bytes 0(무회귀)");
        assert_eq!(pk["key"], json!("Return"), "기존 키 key 불변");
        assert_eq!(pk["from"], json!(null), "from 부재 = null(무회귀)");
        assert_eq!(pk["queue_entry_id"], json!("qb.6"));

        // governance 경로꼴: from = "governance-approval" 고정 문자열.
        let pg = queue_enqueued_payload(&e, 2, json!("governance-approval"), None);
        assert_eq!(pg["from"], json!("governance-approval"));
    }

    /// 배달 영수증 스키마 핀 — 기존 4키(bytes/remaining/entry_ids/surface_ref) 의미 불변:
    /// entry_ids 는 전달된 W-id 에코 그대로(큐 항목 id 와 절대 별개 체계). additive 5키 +
    /// wait_secs 음수 클램프 0(시계 스큐 방어). ★G1(W2-D): overdue/forced additive 추가.
    #[test]
    fn queue_delivered_payload_pins_wid_echo_and_wait_clamp() {
        let e = w2b_entry("qc.9", 9, "[wakeup W-a1b2] 보고", 100.0);
        let wids = vec!["W-a1b2".to_string()];
        let p = queue_delivered_payload(&e, 4, &wids, "surface:12", 107.9, false, false, &[e.id.clone()]);
        assert_eq!(p["bytes"], json!(e.text.len()), "기존 키 bytes 불변");
        assert_eq!(p["remaining"], json!(4), "기존 키 remaining 불변");
        assert_eq!(
            p["entry_ids"],
            json!(["W-a1b2"]),
            "entry_ids = W-id 에코(원문 기준) 그대로 — critical disarm 조인 키 불변"
        );
        assert_eq!(p["surface_ref"], json!("surface:12"), "기존 키 surface_ref 불변");
        assert_eq!(p["queue_entry_id"], json!("qc.9"), "큐 항목 id 는 별도 키로만");
        assert_ne!(
            p["queue_entry_id"], p["entry_ids"][0],
            "두 id 체계는 같은 값·같은 키로 섞이지 않는다"
        );
        assert_eq!(p["seq"], json!(9));
        assert_eq!(p["enqueued_at"], json!(100.0));
        assert_eq!(p["delivered_at"], json!(107.9));
        assert_eq!(p["wait_secs"], json!(7), "wait = delivered - enqueued 내림(u64)");
        // ★G1(W2-D): 정상(watchdog·비완화) 배달의 additive 기본값 — 둘 다 false.
        assert_eq!(p["overdue"], json!(false), "additive overdue — 정상 배달은 false");
        assert_eq!(p["forced"], json!(false), "additive forced — watchdog 배달은 false");
        // W-id 봉입 없는 일반 배달 = 빈 배열(키는 항상 존재 — 에코 계약).
        let p0 = queue_delivered_payload(&e, 0, &[], "surface:12", 99.0, false, false, &[e.id.clone()]);
        assert_eq!(p0["entry_ids"], json!([] as [&str; 0]));
        assert_eq!(p0["wait_secs"], json!(0), "시계 역행(delivered < enqueued)은 0 클램프");
        // overdue(단계형 제한 배달)·forced(운영자 강제) 표기는 이벤트 층에서만 구분된다.
        let po = queue_delivered_payload(&e, 0, &[], "surface:12", 108.0, true, false, &[e.id.clone()]);
        assert_eq!(po["overdue"], json!(true));
        assert_eq!(po["forced"], json!(false));
        let pf = queue_delivered_payload(&e, 0, &[], "surface:12", 108.0, false, true, &[e.id.clone()]);
        assert_eq!(pf["forced"], json!(true));
        // W-id 에코·기존 키는 overdue/forced 와 무관하게 동일(계약 불변).
        assert_eq!(po["bytes"], p["bytes"]);
        assert_eq!(po["surface_ref"], p["surface_ref"]);
    }

    /// ★G1(W2-D) queue.starved payload 핀 — 스키마 7키 + hint 문구 계약(성찰 BLOCKER):
    /// hint 는 운영자(사람) 판단 전제를 명시하고 LLM 에이전트 자동 반응을 금지해야 한다.
    /// 이벤트 실소비자가 LLM 에이전트인 시스템에서 hint 가 강제 배달을 직접 지시하면
    /// '경보 → 반사적 강제 드레인' 폭주 회로가 열린다 — 문면 자체를 핀으로 고정.
    #[test]
    fn queue_starved_payload_pins_schema_and_operator_only_hint() {
        let head = w2b_entry("qs.3", 3, "오래 기다린 머리", 50.0);
        let diag = c5_diag(None);
        let p = queue_starved_payload(
            "surface:7",
            Some("worker".into()),
            &head,
            700,
            2,
            "busy(출력 중)",
            &diag,
        );
        assert_eq!(p["surface_ref"], json!("surface:7"));
        assert_eq!(p["role"], json!("worker"));
        assert_eq!(p["head_entry_id"], json!("qs.3"), "머리 항목 조준점 = 큐 entry id");
        assert_eq!(p["waited_secs"], json!(700));
        assert_eq!(p["depth"], json!(2));
        assert_eq!(p["blocked_by"], json!("busy(출력 중)"));
        assert_eq!(p["hint"], json!(expected_starved_hint_for_env()), "hint 문구 = env 가 고른 상수 계약 그대로(LEGACY env 에서도 같은 사슬)");
        // 문구 계약의 핵심 2요소: ①운영자(사람) 판단 명시 ②자동 반응 금지 명시.
        assert!(QUEUE_STARVED_HINT.contains("운영자(사람) 판단"), "사람 판단 전제 명시");
        assert!(QUEUE_STARVED_HINT.contains("자동 반응"), "자동 반응 금지 명시");
        assert!(QUEUE_STARVED_HINT.contains("금지"), "금지 문면 존재");
        // role 없는 맨 셸 = null (depth_high 의 role 직렬화 관례와 동형).
        let p2 = queue_starved_payload("surface:8", None, &head, 700, 1, "queue_paused(헬스 조치)", &diag);
        assert_eq!(p2["role"], json!(null));
    }

    // ─── ★(0.14.43 · C5) queue.starved 진단 필드·remedy·hint 정정 핀 ───────────────────────────────

    /// 진단 스냅샷 픽스처 — 계수 1(사람 1) · 커서 뒤 고스트 있음 · v3. 커서 뒤 판독을 바꾸려면 `c5_diag_ga`.
    fn c5_diag(draft_visible: Option<bool>) -> crate::governance::QueueBlockDiag {
        c5_diag_ga(draft_visible, Some(true))
    }

    fn c5_diag_ga(draft_visible: Option<bool>, ghost_after_cursor: Option<bool>) -> crate::governance::QueueBlockDiag {
        crate::governance::QueueBlockDiag {
            pending_input_bytes: 1,
            pending_input_human_bytes: 1,
            draft_visible,
            ghost_after_cursor,
            parser_panics: 0,
            paused: false,
            kill_switch: false,
            input_model: "v3",
            ..crate::governance::QueueBlockDiag::default()
        }
    }

    /// ★(RQFIX I-11) payload 의 `hint` 가 **이 프로세스의 env** 가 고르는 문면이다 — `CYS_QUEUE_STARVED_HINT_LEGACY=1` 로 돌려도 이 기대값이 따라간다(제품과 같은 순수 함수 사슬).
    /// 두 문면 자체의 바이트 고정은 `c5_starved_hint_corrected_text_and_legacy_branch` 가 env 없이 잰다.
    fn expected_starved_hint_for_env() -> &'static str {
        starved_hint_for(starved_hint_legacy_from_env(std::env::var("CYS_QUEUE_STARVED_HINT_LEGACY").ok().as_deref()))
    }

    /// 가산 키 8개가 payload 에 실리고(값 = 진단 스냅샷 · remedy = 순수 표) 기존 키 7개는 이름·의미가 그대로다.
    /// 관측 불능(`draft_visible = None`)은 `null` 이다 — 결측은 값이 아니다(false 로 접지 않는다).
    #[test]
    fn c5_starved_payload_adds_diag_and_remedy_keys_and_keeps_old_keys() {
        let head = w2b_entry("qs.9", 9, "머리", 50.0);
        let blocked = crate::governance::BLOCKED_INPUT_PENDING;
        let p = queue_starved_payload("surface:5", Some("cso".into()), &head, 4200, 3, blocked, &c5_diag_ga(Some(false), Some(false)));
        // 기존 키 7개 — 이름·값 불변.
        assert_eq!(p["surface_ref"], json!("surface:5"));
        assert_eq!(p["role"], json!("cso"));
        assert_eq!(p["head_entry_id"], json!("qs.9"));
        assert_eq!(p["waited_secs"], json!(4200));
        assert_eq!(p["depth"], json!(3));
        assert_eq!(p["blocked_by"], json!(blocked));
        assert_eq!(p["hint"], json!(expected_starved_hint_for_env()));
        // 가산 키 8개.
        assert_eq!(p["pending_input_bytes"], json!(1));
        assert_eq!(p["pending_input_human_bytes"], json!(1));
        assert_eq!(p["draft_visible"], json!(false));
        assert_eq!(p["ghost_after_cursor"], json!(false));
        assert_eq!(p["parser_panics"], json!(0));
        assert_eq!(p["input_model"], json!("v3"));
        assert_eq!(p["remedy_code"], json!("phantom_count"), "사람 계수 1 + 입력줄 빈 화면 + 커서 뒤 글자 없음 = 유령 계수(★RQFIX 개명)");
        let remedy = p["remedy"].as_str().expect("remedy 문장");
        assert!(remedy.contains("Ctrl-U"), "유령 계수 처방: {remedy}");
        assert!(remedy.ends_with(crate::governance::REMEDY_LLM_SUFFIX), "자동 조치 금지 접미: {remedy}");
        // ★(0.14.45 · F3) 가산 키 1개 더 — `screen_diag`(객체 · 관측 불능 필드는 null).
        assert_eq!(p.as_object().unwrap().len(), 16, "기존 7 + 가산 8 + screen_diag 1 — 그 밖의 키가 새면 계약 변경이다: {p}");
        assert_eq!(
            p["screen_diag"],
            json!({"cursor_row": null, "marker_row": null, "cursor_lead_cp": null, "last_parser_panic_at": null, "repaint_requested_at": null,
                   "cursor_col": null, "after_cursor_dim": null, "alt_screen": false, "human_idle_secs": null}),
            "결측은 null(값이 아니다) — ★(0.14.47 · 계측) 추가형 키 넷은 screen_diag 객체 안이다(최상위 키 수 16 은 그대로)"
        );
        // 커서 뒤에 글자가 있으면(회색 제안인지 직접 쓴 글인지 모른다) 유령 단정이 아니라 `after_cursor_text`(표 7행) — 사람이 화면을 보고 가린다.
        let p_after = queue_starved_payload("surface:5", Some("cso".into()), &head, 4200, 3, blocked, &c5_diag_ga(Some(false), Some(true)));
        assert_eq!(p_after["remedy_code"], json!("after_cursor_text"));
        assert_eq!(p_after["ghost_after_cursor"], json!(true));
        // 관측 불능 = null(false 로 접지 않는다) — 계수가 있고 화면을 못 읽었으니 표 9행(`input_pending_unknown`)이다.
        let p_none = queue_starved_payload("surface:5", None, &head, 4200, 3, blocked, &c5_diag(None));
        assert!(p_none["draft_visible"].is_null(), "관측 불능은 null: {p_none}");
        assert_eq!(p_none["remedy_code"], json!("input_pending_unknown"));
        let mut paused = c5_diag(Some(true));
        paused.paused = true;
        let p_paused = queue_starved_payload("surface:5", None, &head, 4200, 3, blocked, &paused);
        assert_eq!(p_paused["remedy_code"], json!("paused"), "동결은 어느 사유보다 앞선다");
    }

    /// hint 문면 정정 — 종전 문면의 "강제 배달 가능" 오류를 고치되 의미(운영자(사람) 판단 전제 · LLM 자동 반응 금지)는 유지하고,
    /// 종전 문면은 LEGACY 로 바이트 보존한다. env 를 건드리지 않는다(`starved_hint_for` · `starved_hint_legacy_from_env` 순수 함수).
    #[test]
    fn c5_starved_hint_corrected_text_and_legacy_branch() {
        assert_eq!(starved_hint_for(false), QUEUE_STARVED_HINT);
        assert_eq!(starved_hint_for(true), QUEUE_STARVED_HINT_LEGACY);
        assert_ne!(QUEUE_STARVED_HINT, QUEUE_STARVED_HINT_LEGACY);
        // 정정 문면: 조치는 remedy 를 가리키고, 강제 배달이 면제하지 않는 게이트를 말하며, 의미(사람 판단·자동 반응 금지)는 유지한다.
        // ★(RQFIX F7 · RQFIX2 n-2) 강제 배달이 건너뛰는 것은 **quiet 대기와 사이클 창(quiescing) 보류뿐**이다 — 일시정지·빈 좌석·사람 입력 직후·배달 최소 간격도 면제하지 않는다
        //   (종전 정정 문면은 '간격 대기' 를 건너뛴다고 잘못 말했고, 첫 정정 문면은 사이클 창 보류도 건너뛴다는 사실을 빼먹었다 — `force_deliver_entry` 에 그 판정이 없다).
        for must in [
            "조치는 remedy 참조",
            "quiet 대기와 사이클 창 보류만 건너뛰고",
            "일시정지·빈 좌석·사람 입력 직후·배달 최소 간격",
            "초안·모달·승인·전체화면·작업 중 게이트는 면제하지 않는다",
            "운영자(사람) 판단",
            "자동 반응",
            "금지",
        ] {
            assert!(QUEUE_STARVED_HINT.contains(must), "정정 문면에 {must:?} 가 있어야 한다: {QUEUE_STARVED_HINT}");
        }
        assert!(!QUEUE_STARVED_HINT.contains("강제 배달 가능"), "틀린 안내('강제 배달 가능')가 남았다");
        assert!(!QUEUE_STARVED_HINT.contains("quiet·간격"), "간격 대기를 건너뛴다는 틀린 주장이 남았다(F7)");
        assert!(!QUEUE_STARVED_HINT.contains("quiet 대기만"), "사이클 창 보류를 빼먹은 첫 정정 문면이 남았다(n-2)");
        assert_eq!(
            QUEUE_STARVED_HINT,
            "큐 머리가 장기 대기 중(게이트에 막힘) — 조치는 remedy 참조. 강제 배달(cys queue deliver)은 quiet 대기와 사이클 창 보류만 건너뛰고 \
             일시정지·빈 좌석·사람 입력 직후·배달 최소 간격·초안·모달·승인·전체화면·작업 중 게이트는 면제하지 않는다(운영자(사람) 판단 전제). \
             LLM 에이전트는 이 경보에 자동 반응(강제 배달·드레인) 금지",
            "정정 문면 바이트 고정"
        );
        // 종전 문면 바이트 보존(롤백 노브가 되돌리는 값).
        assert_eq!(
            QUEUE_STARVED_HINT_LEGACY,
            "큐 머리가 장기 대기 중(게이트에 막힘) — 운영자(사람) 판단 하에 cys queue deliver 로 강제 배달 가능. LLM 에이전트는 이 경보에 \
             자동 반응(강제 배달·드레인) 금지",
            "LEGACY 문면은 종전 바이트 그대로"
        );
        // env 해석 — 공백을 무시한 `1` 만 종전 문면이다.
        for (v, want) in [
            (Some("1"), true),
            (Some(" 1 "), true),
            (None, false),
            (Some("0"), false),
            (Some(""), false),
            (Some("true"), false),
            (Some("11"), false),
        ] {
            assert_eq!(starved_hint_legacy_from_env(v), want, "{v:?}");
        }
    }

    // ═══════════ ★(0.14.31 · WP-5) TTL 순수 규칙·WAL 왕복·만료 파일 분리·순서 키 검체(wp5_*) ═══════════

    /// ★WP-5: TTL 경계·pause·revive·시계 역행을 잘못 합치면 만료 면제 항목까지 폐기된다.
    #[test]
    fn wp5_queue_entry_expired_pure_rules() {
        assert_eq!(QUEUE_TTL_DEFAULT_SECS, 21600, "기본 TTL은 6시간");
        let mut e = w2c_entry("wp5-pure", 1, 100.0);
        assert_eq!(
            queue_entry_ttl_secs(&e, QUEUE_TTL_DEFAULT_SECS),
            21600,
            "None은 기본 TTL 승계"
        );
        assert!(
            !queue_entry_expired(&e, 21699.0, 21600),
            "TTL 직전에는 살아 있다"
        );
        assert!(queue_entry_expired(&e, 21700.0, 21600), "TTL 경계부터 만료");
        e.ttl_secs = Some(0);
        assert_eq!(
            queue_entry_ttl_secs(&e, 21600),
            0,
            "명시 0을 기본값으로 치환하지 않는다"
        );
        assert!(
            !queue_entry_expired(&e, 1_000_000.0, 21600),
            "명시 0은 만료 면제"
        );
        e.ttl_secs = Some(10);
        e.paused_total_secs = 5.0;
        assert_eq!(
            queue_entry_ttl_age_secs(&e, 114.0),
            9.0,
            "pause 5초는 TTL 나이에서 제외"
        );
        assert!(
            !queue_entry_expired(&e, 114.0, 21600),
            "실제 대기 14초여도 TTL 나이는 9초"
        );
        assert!(
            queue_entry_expired(&e, 115.0, 21600),
            "pause를 뺀 10초 경계는 만료"
        );
        e.paused_total_secs = 0.0;
        e.revived_at = Some(200.0);
        assert_eq!(e.enqueued_at, 100.0, "revive는 원 발신 시각을 보존");
        assert_eq!(
            queue_entry_ttl_age_secs(&e, 209.0),
            9.0,
            "revived_at으로 TTL 기준 이동"
        );
        assert!(
            !queue_entry_expired(&e, 209.0, 21600),
            "원 발신 시각으로 재만료시키지 않는다"
        );
        assert!(
            queue_entry_expired(&e, 210.0, 21600),
            "revive 이후에도 TTL 경계는 적용"
        );
        e.expired_at = Some(210.0);
        assert!(
            !queue_entry_expired(&e, 999.0, 21600),
            "이미 만료된 항목에 중복 만료 금지"
        );
        e.expired_at = None;
        e.revived_at = None;
        assert_eq!(
            queue_entry_ttl_age_secs(&e, 99.0),
            0.0,
            "시계 역행은 0으로 클램프"
        );
        assert!(
            !queue_entry_expired(&e, 99.0, 21600),
            "미래 발신 시각을 만료로 해석하지 않는다"
        );
    }

    #[test]
    fn a4094_queue_wal_preserves_original_governed_deadline_without_legacy_drift() {
        use crate::claude_slot::{delivery::QueueStamp, readiness::LaunchScope};

        let mut entry = w2b_entry("slot-expiry", 1, "fixture work", 1_000.0);
        entry.ttl_secs = Some(0);
        entry.paused_total_secs = 86_400.0;
        entry.revived_at = Some(20_000.0);
        let role = Some("worker-3".to_owned());
        let legacy = queue_entry_row(4, &role, &entry);
        assert!(legacy.get("claude_slot").is_none());
        assert!(!queue_entry_expired(&entry, 50_000.0, 0));

        let scope = LaunchScope {
            lane: "dept-5".into(), role: "worker-3".into(), slot: "fixture".into(),
            lease: 4, surface: 4, boot: 2, nonce_hash: "fixture-nonce".into(),
        };
        entry.claude_slot = Some(QueueStamp::new(scope, 1_000, entry.ttl_secs, 0));
        let row = queue_entry_row(4, &role, &entry);
        assert_eq!(row["claude_slot"]["deadline"], json!(22_600));
        let restored = queue_entry_from_row(&row);
        assert_eq!(restored.claude_slot, entry.claude_slot);
        assert!(!queue_entry_expired(&restored, 22_599.0, 0));
        assert!(queue_entry_expired(&restored, 22_600.0, 0));
        assert_eq!(queue_entry_row(4, &role, &queue_entry_from_row(&legacy)), legacy);

        let mut malformed = row;
        malformed["claude_slot"]["deadline"] = json!("not a deadline");
        let restored = queue_entry_from_row(&malformed);
        assert!(restored.claude_slot.is_some(), "malformed governed work must not become legacy work");
        assert!(queue_entry_expired(&restored, 1_005.0, 0));
    }

    /// ★WP-5: 구 데몬이 신규 5키를 지워도 보존된 발신 시각으로 7시간 항목을 만료시켜야 한다.
    #[test]
    fn wp5_wal_roundtrip_new_old_new_recomputes_expiry() {
        assert_eq!(
            queue_ttl_default_secs(),
            21600,
            "이 검체는 CYS_QUEUE_TTL_SECS 미설정/21600에서 실행"
        );
        let _ledger = crate::delivery::tests::isolate_state_dir("wp5-wal-roundtrip");
        let dir = queue_wal_dir("wp5-roundtrip");
        let daemon_a = Daemon::new(dir.join("cysd.sock"));
        let a = daemon_a
            .create_surface(
                None,
                Some("sleep 30".into()),
                None,
                Some("r".into()),
                24,
                80,
            )
            .expect("A surface 생성");
        daemon_a.surfaces.lock().unwrap().insert(a.id, a.clone());
        let now = now_epoch();
        let old = w2c_entry("wp5-old", 41, now - 7.0 * 3600.0);
        let fresh = w2c_entry("wp5-fresh", 42, now);
        a.pending_queue
            .lock()
            .unwrap()
            .extend([old.clone(), fresh.clone()]);
        daemon_a.persist_queue_state();
        let path = dir.join("queue-state.json");
        let mut rows: Value = serde_json::from_slice(&std::fs::read(&path).expect("신 WAL 읽기"))
            .expect("신 WAL 배열 파싱");
        assert_eq!(
            rows.as_array().expect("WAL 배열").len(),
            2,
            "활성 2건을 먼저 기록"
        );
        for row in rows.as_array_mut().expect("WAL 배열") {
            let obj = row.as_object_mut().expect("WAL 객체");
            for key in [
                "ttl_secs",
                "paused_total_secs",
                "expired_at",
                "revived_at",
                "expired_notified",
            ] {
                assert!(obj.contains_key(key), "신 WAL 필드 누락: {key}");
                obj.remove(key);
            }
        }
        std::fs::write(&path, serde_json::to_vec(&rows).expect("구 WAL 직렬화"))
            .expect("구 데몬 재기록 모사");
        let expired_path = dir.join("queue-expired.json");
        if expired_path.exists() {
            std::fs::remove_file(expired_path).expect("구 데몬은 만료 WAL을 보존하지 않음");
        }
        let daemon_b = Daemon::new(dir.join("cysd.sock"));
        assert!(
            daemon_b.queue_seq.load(Ordering::SeqCst) > old.seq.max(fresh.seq),
            "복원 시드가 두 seq보다 커야 한다"
        );
        let b = daemon_b
            .create_surface(
                None,
                Some("sleep 30".into()),
                None,
                Some("r".into()),
                24,
                80,
            )
            .expect("B surface 생성");
        daemon_b.surfaces.lock().unwrap().insert(b.id, b.clone());
        daemon_b.rehome_restored_queue();
        let active = b.pending_queue.lock().unwrap().clone();
        let expired = b.expired_queue.lock().unwrap().clone();
        super::test_stop_daemon(&daemon_a);
        super::test_stop_daemon(&daemon_b);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            active.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            vec![fresh.id.as_str()],
            "구 WAL 왕복 후 오래된 항목이 활성 큐에 유입되면 안 된다"
        );
        assert_eq!(expired.len(), 1, "7시간 항목만 만료 복원");
        assert_eq!(expired[0].id, old.id, "만료된 항목의 안정 ID 보존");
        assert!(
            expired[0].expired_at.is_some(),
            "신규 키가 사라졌어도 만료 시각 재계산"
        );
        assert_eq!(
            expired[0].enqueued_at, old.enqueued_at,
            "원 발신 시각을 복원 시각으로 덮지 않는다"
        );
        assert_eq!(
            expired[0].ttl_secs, None,
            "구 WAL의 TTL 키 부재는 기본값 승계"
        );
    }


    /// ★(0.14.31 · 리뷰 R1 · codex blocking) **실제 구 데몬 왕복** — 구 데몬은 `queue-expired.json`
    /// 을 *지우지 않는다*. 그 파일의 존재조차 모르므로 **손대지 않고 남긴다**.
    ///
    /// 종전 검체는 신 필드를 손으로 지우고 만료 사이드카를 **삭제**했다(구 데몬이 하지 않을 일).
    /// 그래서 "만료분이 사이드카에 그대로 남아 신 데몬으로 돌아온다" 는 실제 경로가 한 번도
    /// 검증되지 않았다. 여기서는 ⓐ 활성 파일만 구 형식으로 재기록하고 ⓑ 사이드카는 그대로 둔 뒤
    /// ⓒ 신 데몬으로 다시 열어, 비기본 TTL·revive·pause 회계와 **두 래치**가 어디까지 살아남는지
    /// 사실대로 고정한다.
    #[test]
    fn wp5_r1_old_daemon_roundtrip_leaves_the_expired_sidecar_intact() {
        let _ledger = crate::delivery::tests::isolate_state_dir("wp5-r1-sidecar");
        let dir = queue_wal_dir("wp5-r1-sidecar");
        let daemon_a = Daemon::new(dir.join("cysd.sock"));
        let a = daemon_a
            .create_surface(None, Some("sleep 30".into()), None, Some("r".into()), 24, 80)
            .expect("A surface");
        daemon_a.surfaces.lock().unwrap().insert(a.id, a.clone());
        let now = now_epoch();
        // 활성 — 비기본 회계(개별 TTL·pause 크레딧·revive 시각)를 전부 채운다.
        let mut active = w2c_entry("wp5-r1-active", 71, now - 600.0);
        active.ttl_secs = Some(9_000);
        active.paused_total_secs = 42.0;
        active.revived_at = Some(now - 300.0);
        // 만료 — 통지·이벤트 래치가 선 채로 사이드카에 있다(재기동이 그것을 다시 쏘면 안 된다).
        let mut expired = w2c_entry("wp5-r1-expired", 72, now - 9.0 * 3600.0);
        expired.expired_at = Some(now - 3600.0);
        expired.expired_notified = true;
        expired.expired_event_sent = true;
        expired.ttl_secs = Some(60);
        a.pending_queue.lock().unwrap().push_back(active.clone());
        a.expired_queue.lock().unwrap().push_back(expired.clone());
        daemon_a.persist_queue_state();
        let active_path = dir.join("queue-state.json");
        let sidecar_path = dir.join("queue-expired.json");
        let sidecar_before = std::fs::read_to_string(&sidecar_path).expect("사이드카 기록");
        // ── 구 데몬(0.14.30) 모사: 활성 WAL 만 자기 스키마로 다시 쓴다. 사이드카는 **무접촉**.
        let mut rows: Value = serde_json::from_str(
            &std::fs::read_to_string(&active_path).expect("활성 WAL"),
        )
        .expect("배열");
        for row in rows.as_array_mut().expect("배열") {
            let obj = row.as_object_mut().expect("객체");
            for key in [
                "ttl_secs",
                "paused_total_secs",
                "expired_at",
                "revived_at",
                "expired_notified",
                "expired_event_sent",
            ] {
                assert!(obj.contains_key(key), "신 WAL 필드 누락: {key}");
                obj.remove(key); // 구 데몬은 모르는 키를 버리고 다시 쓴다
            }
        }
        std::fs::write(&active_path, serde_json::to_vec(&rows).expect("직렬화")).expect("구 재기록");
        assert_eq!(
            std::fs::read_to_string(&sidecar_path).expect("사이드카"),
            sidecar_before,
            "구 데몬은 이 파일을 모른다 — 검체가 대신 지우면 실제 경로를 재지 못한다"
        );
        // ── 신 데몬으로 복귀.
        let daemon_b = Daemon::new(dir.join("cysd.sock"));
        let restored_expired = daemon_b.restored_expired.lock().unwrap().clone();
        let row = restored_expired
            .iter()
            .find(|it| it["id"].as_str() == Some(expired.id.as_str()))
            .expect("사이드카의 만료 항목이 복원되지 않았다");
        assert_eq!(row["expired_notified"], json!(true), "통지 표식이 왕복에서 사라졌다(중복 통지)");
        assert_eq!(
            row["expired_event_sent"],
            json!(true),
            "이벤트 래치가 왕복에서 사라졌다 — 재기동마다 같은 항목의 queue.expired 가 다시 나간다"
        );
        assert_eq!(row["ttl_secs"], json!(60), "사이드카는 개별 TTL 을 그대로 보존한다");
        assert_eq!(row["text"], json!(expired.text), "본문 보존");
        // 활성분: 구 데몬이 지운 키는 기본값으로 돌아오고(문서화된 손실) 발신 시각은 보존된다.
        let b = daemon_b
            .create_surface(None, Some("sleep 30".into()), None, Some("r".into()), 24, 80)
            .expect("B surface");
        daemon_b.surfaces.lock().unwrap().insert(b.id, b.clone());
        daemon_b.rehome_restored_queue();
        let q = b.pending_queue.lock().unwrap().clone();
        let x = b.expired_queue.lock().unwrap().clone();
        super::test_stop_daemon(&daemon_a);
        super::test_stop_daemon(&daemon_b);
        let got = q.iter().find(|e| e.id == active.id).expect("활성 항목이 사라졌다");
        assert_eq!(got.enqueued_at, active.enqueued_at, "원 발신 시각은 보존된다");
        assert_eq!(got.ttl_secs, None, "구 왕복에서 개별 TTL 은 기본으로 돌아온다(문서화된 잔여)");
        assert_eq!(got.paused_total_secs, 0.0, "pause 크레딧도 기본으로 돌아온다");
        assert!(got.revived_at.is_none(), "revive 시각도 기본으로 돌아온다");
        let xe = x.iter().find(|e| e.id == expired.id).expect("만료분이 재홈되지 않았다");
        assert!(xe.expired_notified && xe.expired_event_sent, "재홈이 래치를 잃었다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★(0.14.31 · 리뷰 R1 · codex blocking) **인계 가드의 결판 규칙** — writer 는 자기가 CAS 에
    /// 이겼을 때만 쓰고, 호출부가 이미 커밋했으면 세대가 흘렀어도 쓴다(보고된 배달은 반드시 나간다).
    #[test]
    fn wp5_r1_inject_guard_writer_skips_only_when_it_wins_the_race() {
        use std::sync::mpsc::sync_channel;
        struct SharedBuf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for SharedBuf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        // ⓐ 세대가 흘렀다 → writer 가 중단시키고 **한 바이트도** 쓰지 않는다.
        let gen = Arc::new(AtomicU64::new(4));
        let guard = Arc::new(InjectGuard::new(Some(4), gen.clone(), false, None));
        let buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = sync_channel::<WriteReq>(2);
        let stop = Arc::new(AtomicBool::new(false));
        let w = SharedBuf(Arc::clone(&buf));
        let handle = std::thread::spawn(move || run_writer_loop(w, rx, stop));
        gen.store(6, Ordering::Release); // 판정 이후 청크가 흘렀다(모달이 그려졌을 수 있다)
        tx.send(WriteReq::Inject {
            text: "큐 본문".into(),
            cr_delay_ms: 0,
            clear_first: true,
            guard: Some(guard.clone()),
        })
        .unwrap();
        drop(tx);
        handle.join().ok();
        assert!(
            buf.lock().unwrap().is_empty(),
            "세대가 흘렀는데 본문·Ctrl-U·CR 중 하나라도 나갔다: {:?}",
            String::from_utf8_lossy(&buf.lock().unwrap())
        );
        assert_eq!(guard.state.load(Ordering::Acquire), INJECT_ABORTED);
        assert_eq!(guard.settle(0), INJECT_ABORTED, "결판은 한 번이고 뒤집히지 않는다");

        // ⓑ 호출부가 먼저 커밋했다(그 배달은 이미 '배달됨' 으로 보고됐다) → 세대가 흘렀어도 쓴다.
        let gen2 = Arc::new(AtomicU64::new(10));
        let g2 = Arc::new(InjectGuard::new(Some(10), gen2.clone(), false, None));
        assert!(g2
            .state
            .compare_exchange(INJECT_PENDING, INJECT_CLAIMED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok());
        gen2.store(12, Ordering::Release);
        let buf2: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx2, rx2) = sync_channel::<WriteReq>(2);
        let stop2 = Arc::new(AtomicBool::new(false));
        let w2 = SharedBuf(Arc::clone(&buf2));
        let h2 = std::thread::spawn(move || run_writer_loop(w2, rx2, stop2));
        tx2.send(WriteReq::Inject {
            text: "확정된 본문".into(),
            cr_delay_ms: 0,
            clear_first: false,
            guard: Some(g2),
        })
        .unwrap();
        drop(tx2);
        h2.join().ok();
        let out = String::from_utf8_lossy(&buf2.lock().unwrap()).to_string();
        assert!(
            out.contains("확정된 본문") && out.ends_with('\r'),
            "호출부가 커밋한 배달이 나가지 않았다(보고된 배달의 유실): {out:?}"
        );

        // ⓒ 세대가 그대로면 종전과 똑같이 나간다(가드가 상시 닫히면 기아다).
        let gen3 = Arc::new(AtomicU64::new(2));
        let g3 = Arc::new(InjectGuard::new(Some(2), gen3.clone(), false, None));
        let buf3: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx3, rx3) = sync_channel::<WriteReq>(2);
        let stop3 = Arc::new(AtomicBool::new(false));
        let w3 = SharedBuf(Arc::clone(&buf3));
        let h3 = std::thread::spawn(move || run_writer_loop(w3, rx3, stop3));
        tx3.send(WriteReq::Inject {
            text: "정상 배달".into(),
            cr_delay_ms: 0,
            clear_first: false,
            guard: Some(g3.clone()),
        })
        .unwrap();
        drop(tx3);
        h3.join().ok();
        assert_eq!(g3.state.load(Ordering::Acquire), INJECT_CLAIMED);
        assert!(String::from_utf8_lossy(&buf3.lock().unwrap()).contains("정상 배달"));
    }

    // ─── ★(리뷰 R1) codex(gpt-6-astra) 위임 검체 — `InjectGuard` 상태기계(결판 1회·불가역·
    //     writer/호출부 승패·커밋 후 세대 변화·실스레드 경합 128회). 초안 검토 후 수정 0 으로 통합.

    #[test]
    fn wp5_r1_cx_inject_settlement_never_reverses() {
        use super::{InjectGuard, INJECT_ABORTED, INJECT_CLAIMED, INJECT_PENDING};
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };

        for terminal in [INJECT_CLAIMED, INJECT_ABORTED] {
            let generation = Arc::new(AtomicU64::new(4));
            let guard = InjectGuard::new(Some(4), Arc::clone(&generation), false, None);
            assert_eq!(
                guard.state.compare_exchange(
                    INJECT_PENDING,
                    terminal,
                    Ordering::AcqRel,
                    Ordering::Acquire
                ),
                Ok(INJECT_PENDING),
                "새 가드가 pending이 아니어서 단일 결판 검체를 구성할 수 없다"
            );
            // ★(0.14.31 · 리뷰 R2 · codex blocking B2) `CLAIMED` 를 호출부가 **수확**하면 저장 상태는
            //   `INJECT_ACKED` 가 된다(그 뒤 writer 의 늦은 중단은 성립하지 않는다 = 보고된 배달은
            //   반드시 쓰인다). 반환값 계약은 불변이다 — settle 은 계속 `CLAIMED`/`ABORTED` 만 준다.
            let stored = if terminal == INJECT_CLAIMED { super::INJECT_ACKED } else { INJECT_ABORTED };
            for next_generation in [4, 6, 8] {
                generation.store(next_generation, Ordering::Release);
                assert_eq!(
                    (guard.settle(0), guard.state.load(Ordering::Acquire)),
                    (terminal, stored),
                    "반복 settle 또는 세대 변경이 이미 확정된 결판을 뒤집었다"
                );
            }
        }
    }

    /// ★(0.14.31 · 리뷰 R2 · codex blocking B2) **가드는 승인·관문 대기도 지고, 그 축은 경로를
    /// 가리지 않는다.**
    ///
    /// 종전 가드 필드는 `expect_gen`/`output_gen`/`state` 뿐이었다 — writer 가 적체된 800ms 사이에
    /// 승인 feed 가 늘어도(출력 세대는 그대로) 본문이 그대로 나갔다. 게다가 가드는 **정적 경로에만**
    /// 붙어서 비-alt 요청은 애초에 아무 재확인도 없었다(codex 반례 ①③).
    /// 지금은 ⓐ 승인 축이 별도 세대 카운터가 아니라 **판정과 같은 술어를 다시 읽는 탐침**이고
    /// ⓑ 출력 세대는 `Option`(비-alt 는 `None`)이라 **모든 경로가 승인 축을 진다**.
    ///
    /// ★(0.14.31 · 성찰 Q1 · 핀 정정) 이 탐침은 이제 `SafetyProbe` 다 — 반환 true 의 뜻은 "승인
    /// 대기 중" 이 아니라 "**지금 이 좌석에 넣으면 안 된다**"(pause · 승인·관문 · 현재 프레임의
    /// 화면). 아래 ⓑ 가 "탐침 false → 쓴다" 를 핀하는 것은 그대로 옳지만, 종전 문면("승인이
    /// 없으면 쓴다")은 비-alt 경로에서 **화면을 보지 않아도 된다** 로 읽혔고 그것이 Q1 의 구멍
    /// (완성된 모달 위에 본문+Return)을 '성공해야 한다' 로 고정하고 있었다. 화면 축의 실검체는
    /// `governance::reflect_queue_tests::q1_writer_safety_probe_sees_a_modal_drawn_after_the_verdict`.
    #[test]
    fn wp5_r2_inject_guard_carries_the_approval_axis_on_every_path() {
        use super::{InjectGuard, INJECT_ABORTED, INJECT_CLAIMED};
        use std::sync::{
            atomic::{AtomicBool, AtomicU64, Ordering},
            Arc,
        };
        // 주입 차단 사실(승인·화면·pause 어느 것이든)을 흉내내는 안전 탐침 — 판정 시점 false,
        // 그 뒤 true 로 바뀐다.
        let flipped = Arc::new(AtomicBool::new(false));
        let probe = {
            let f = flipped.clone();
            Arc::new(move || f.load(Ordering::Acquire)) as super::SafetyProbe
        };
        // ⓐ 비-alt 경로(expect_gen=None · 출력 세대 불변을 요구하지 않는다)도 승인이 뜨면 중단한다.
        let gen = Arc::new(AtomicU64::new(7)); // 홀짝·값 무관 — 이 경로는 세대를 보지 않는다
        let g = InjectGuard::new(None, gen.clone(), false, Some(probe.clone()));
        flipped.store(true, Ordering::Release);
        assert!(!g.claim_for_write(), "비-alt 인계가 승인 대기를 통과했다(§8 면제 없음)");
        assert_eq!(g.state.load(Ordering::Acquire), INJECT_ABORTED);
        // ⓑ 같은 경로에서 승인이 그대로면 정상적으로 쓴다(축이 상시 닫히지 않는다).
        flipped.store(false, Ordering::Release);
        let g2 = InjectGuard::new(None, gen.clone(), false, Some(probe.clone()));
        assert!(g2.claim_for_write(), "승인이 없는데 비-alt 인계가 막혔다(기아)");
        assert_eq!(g2.settle(0), INJECT_CLAIMED);
        // ⓒ 판정이 '승인 있음' 을 본 상태에서 승인이 **사라지는** 것도 변화다 — 그 판정도 무효다.
        flipped.store(true, Ordering::Release);
        let g3 = InjectGuard::new(Some(4), Arc::new(AtomicU64::new(4)), true, Some(probe.clone()));
        flipped.store(false, Ordering::Release);
        assert!(!g3.claim_for_write(), "판정 재료가 바뀌었는데 그대로 썼다");
        // ⓓ 출력 세대 축은 종전대로 — alt 경로는 세대가 흐르면 중단한다.
        let gen4 = Arc::new(AtomicU64::new(4));
        let g4 = InjectGuard::new(Some(4), gen4.clone(), false, Some(probe.clone()));
        gen4.store(6, Ordering::Release);
        assert!(!g4.claim_for_write(), "정적 판정 경로가 흐른 세대로 썼다");
    }

    /// ★(0.14.31 · 리뷰 R2 · codex B6ⓒ) **신 데이터 → 구 판독기.** 종전 검체는 구 데이터를 손으로
    /// 만들어 신 판독기에 먹였다(방향이 반대다). 여기서는 **0.14.31 이 실제로 쓴 두 파일**을 두고
    /// 0.14.30 이 하던 일(활성 WAL 만 읽고 모르는 키는 버린다)을 그대로 흉내내, 만료 항목이 구
    /// 데몬의 활성 큐로 **되살아나지 않음**을 본다(파일 분리의 존재 이유).
    /// 구 바이너리 실행 자체는 이번 라운드 범위 밖이다(별 리비전 빌드 필요 · 노트 not-tested).
    #[test]
    fn wp5_r2_new_wal_is_safe_for_an_old_reader() {
        let td = std::env::temp_dir().join(format!(
            "cys-wp5r2-oldreader-{}-{}",
            std::process::id(),
            now_epoch() as u64
        ));
        std::fs::create_dir_all(&td).expect("temp");
        let sock = td.join("cys.sock");
        let daemon = Daemon::new(sock.clone());
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, None, 24, 80)
            .expect("좌석");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        let active = daemon.next_queue_entry("활성 본문".into(), None, "test");
        let active_id = active.id.clone();
        s.pending_queue.lock().unwrap().push_back(active);
        let mut expired = daemon.next_queue_entry("만료 본문".into(), None, "test");
        expired.expired_at = Some(now_epoch());
        let expired_id = expired.id.clone();
        s.expired_queue.lock().unwrap().push_back(expired);
        daemon.persist_queue_state();
        let dir = state_dir(&sock);
        // 구 판독기: `queue-state.json` 하나만 읽고, 모르는 키(ttl_secs·expired_at…)는 무시한다.
        let raw = std::fs::read_to_string(dir.join("queue-state.json")).expect("활성 WAL");
        let rows: Vec<serde_json::Value> = serde_json::from_str(&raw).expect("JSON 배열");
        let ids: Vec<String> = rows
            .iter()
            .filter_map(|r| r.get("id").and_then(|v| v.as_str()).map(str::to_string))
            .collect();
        assert!(ids.iter().any(|i| i == &active_id), "구 판독기가 활성 항목을 잃었다");
        assert!(
            !ids.iter().any(|i| i == &expired_id),
            "만료 항목이 활성 WAL 에 실렸다 — 구 데몬(롤백)이 그것을 되살려 배달한다"
        );
        assert!(
            dir.join("queue-expired.json").exists(),
            "만료 사이드카가 없다 — 만료 항목이 어디에도 남지 않았다(유실)"
        );
        // 구 판독기가 필수로 보던 키는 전부 그대로다(스키마 파괴 없음).
        for k in ["id", "text", "surface_id", "enqueued_at", "seq", "origin"] {
            assert!(rows[0].get(k).is_some(), "구 판독기 필수 키 {k} 가 사라졌다");
        }
    }

    #[test]
    fn wp5_r1_cx_inject_writer_abort_is_seen_by_caller() {
        use super::{InjectGuard, INJECT_ABORTED};
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };

        let generation = Arc::new(AtomicU64::new(4));
        let guard = InjectGuard::new(Some(4), Arc::clone(&generation), false, None);
        generation.store(6, Ordering::Release);
        let writes = guard.claim_for_write();
        assert_eq!(
            (writes, guard.settle(0)),
            (false, INJECT_ABORTED),
            "세대 불일치로 writer가 먼저 중단했는데 호출부와 쓰기 여부가 일치하지 않는다"
        );
    }

    #[test]
    fn wp5_r1_cx_inject_caller_abort_prevents_writer_claim() {
        use super::{InjectGuard, INJECT_ABORTED};
        use std::sync::{atomic::AtomicU64, Arc};

        let guard = InjectGuard::new(Some(4), Arc::new(AtomicU64::new(4)), false, None);
        // 0ms는 마감 분기를 즉시 선택한다. 경과 시간이나 스레드 스케줄링을 재지 않는다.
        let settled = guard.settle(0);
        let writes = guard.claim_for_write();
        assert_eq!(
            (settled, writes),
            (INJECT_ABORTED, false),
            "호출부가 먼저 마감 중단한 항목을 같은 세대의 writer가 다시 쓰기로 결정했다"
        );
    }

    #[test]
    fn wp5_r1_cx_inject_committed_claim_survives_generation_change() {
        use super::{InjectGuard, INJECT_CLAIMED, INJECT_PENDING};
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };

        let generation = Arc::new(AtomicU64::new(4));
        let guard = InjectGuard::new(Some(4), Arc::clone(&generation), false, None);
        // 현재 settle은 커밋하지 않는다. 이미 보고된 claimed 상태를 CAS로 구성한다.
        assert_eq!(
            guard.state.compare_exchange(
                INJECT_PENDING,
                INJECT_CLAIMED,
                Ordering::AcqRel,
                Ordering::Acquire
            ),
            Ok(INJECT_PENDING),
            "이미 보고된 배달을 나타내는 claimed 상태를 구성하지 못했다"
        );
        generation.store(6, Ordering::Release);
        assert!(
            guard.claim_for_write(),
            "이미 claimed로 보고한 배달을 세대 변경 때문에 writer가 누락시켰다"
        );
    }

    #[test]
    fn wp5_r1_cx_inject_settle_aborts_changed_generation() {
        use super::{InjectGuard, INJECT_ABORTED};
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };

        let generation = Arc::new(AtomicU64::new(4));
        let guard = InjectGuard::new(Some(4), Arc::clone(&generation), false, None);
        generation.store(6, Ordering::Release);
        // 긴 유한 마감을 주되 시간 단언은 하지 않는다. 진입 전에 세대 변경을 확정한다.
        assert_eq!(
            (guard.settle(1_000), guard.state.load(Ordering::Acquire)),
            (INJECT_ABORTED, INJECT_ABORTED),
            "세대가 바뀐 pending 가드를 settle이 aborted로 확정하지 않았다"
        );
    }

    /// ★[triage · codex blocking] **가드는 "지금 승인 대기 중" 을 정상 기대값으로 채택하면 안 된다.**
    ///
    /// `governance::deliver_head_locked` 는 마지막 게이트 **뒤에** `approval_or_gate_pending` 을 한 번 더
    /// 읽어 그 값을 `expect_approval` 로 심는다. 그 사이(게이트 통과 ↔ 가드 생성)에 승인 feed 가
    /// 생기면 기대값이 `true` 로 굳고, `axes_moved()` 는 `p() != expect_approval` 만 보므로 승인이
    /// **계속 대기 중이어도** writer 가 본문+CR 을 그대로 쓴다 — 승인 창에 Return 을 넣는 것이
    /// 정본 §8("승인 대기 게이트는 어떤 경로에서도 면제되지 않는다")이 금지한 바로 그 동작이다.
    #[test]
    fn triage_wp5_guard_must_not_adopt_a_pending_approval_as_its_expectation() {
        use super::{InjectGuard, SafetyProbe};
        use std::sync::{atomic::AtomicU64, Arc};

        let probe: SafetyProbe = Arc::new(|| true); // 승인은 계속 대기 중이다
        let guard = InjectGuard::new(None, Arc::new(AtomicU64::new(4)), true, Some(probe));
        assert!(
            !guard.claim_for_write(),
            "승인이 대기 중인데 writer 가 쓰기로 확정했다 — 기대값 true 가 승인 축을 통째로 면제한다"
        );
    }

    /// ★[triage · codex blocking] **호출부의 ACK 가 writer 의 안전 재검사를 무력화한다.**
    ///
    /// `claim_for_write` 는 `PENDING→CLAIMED` CAS 로 소유권을 **공개한 뒤** 승인·세대를 다시 본다.
    /// 그 두 번째 관측은 승인 탐침(데몬 락)을 부르므로 짧지 않고, 그 창에서 호출부의 `settle` 이
    /// CLAIMED 를 수확(`ACKED`)하면 늦은 중단 CAS 가 실패해 **바뀐 판정 재료를 보고도 쓴다**.
    /// 재검사가 끝나기 전에는 성공을 수확할 수 없어야 한다(쓰기 권한과 배달 보고의 분리).
    ///
    /// ★(0.14.31 · 성찰 Q1·Q2 · 의도적 재핀) 무거운 안전 탐침은 이제 **정확히 한 번**, `CLAIMING`
    /// 을 집은 뒤에만 돈다(종전 2회 — 소유권을 집기 전의 1회는 취소 가능한 상태라 안전에 기여하지
    /// 않으면서 writer 를 두 배로 묶었다). 그래서 이 검체의 핀은 "두 번 돌았다" → "**한 번**, 그리고
    /// 그 한 번은 `CLAIMING` 안에서" 로 바뀐다. 재는 성질은 그대로다: 탐침이 도는 동안 호출부의
    /// 수확(`CLAIMED→ACKED`)이 **성립할 수 없고**, 탐침이 막으면 writer 는 쓰지 않는다.
    #[test]
    fn triage_wp5_ack_must_not_defeat_the_writer_late_abort() {
        use super::{InjectGuard, SafetyProbe, INJECT_ACKED, INJECT_CLAIMED, INJECT_PENDING};
        use std::sync::{
            atomic::{AtomicU64, AtomicUsize, Ordering},
            Arc, OnceLock, Weak,
        };

        let slot: Arc<OnceLock<Weak<InjectGuard>>> = Arc::new(OnceLock::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let (s2, c2) = (Arc::clone(&slot), Arc::clone(&calls));
        // 탐침이 도는 **그 창**에서 호출부가 CLAIMED 를 수확하려 시도하고, 그 사이 승인·모달이
        // 떴다 — 를 재현한다(스레드 타이밍에 기대지 않는다). 탐침 안에서 상태가 `CLAIMING` 인지도
        // 함께 잰다: 그것이 "수확이 성립할 수 없다" 의 실체다.
        let probe: SafetyProbe = Arc::new(move || {
            let n = c2.fetch_add(1, Ordering::AcqRel);
            if let Some(g) = s2.get().and_then(Weak::upgrade) {
                assert_eq!(
                    g.state.load(Ordering::Acquire),
                    super::INJECT_CLAIMING,
                    "탐침 {n}회차가 CLAIMING 밖에서 돌았다 — 소유권을 집기 전의 무거운 검사가 되살아났다"
                );
                // 호출부(watchdog)의 수확 — settle 이 CLAIMED 를 보고 ACKED 로 굳히려 한다.
                let acked = g
                    .state
                    .compare_exchange(INJECT_CLAIMED, INJECT_ACKED, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok();
                assert!(!acked, "재검사 중에 호출부가 CLAIMED 를 수확했다");
            }
            true // 그 사이 승인·모달이 떴다
        });
        let guard =
            Arc::new(InjectGuard::new(None, Arc::new(AtomicU64::new(4)), false, Some(probe)));
        let _ = slot.set(Arc::downgrade(&guard));
        assert_eq!(guard.state.load(Ordering::Acquire), INJECT_PENDING, "전제: 미결판");
        let writes = guard.claim_for_write();
        assert_eq!(
            calls.load(Ordering::Acquire),
            1,
            "안전 탐침은 CLAIMING 안에서 정확히 한 번 돈다(성찰 Q1·Q2 재핀)"
        );
        assert!(
            !writes,
            "호출부가 CLAIMED 를 수확한 뒤에는 승인이 떠도 writer 가 그대로 쓴다 — 안전 재검사가 죽는다"
        );
        assert_eq!(
            guard.state.load(Ordering::Acquire),
            super::INJECT_ABORTED,
            "막힌 인계가 ABORTED 로 확정되지 않았다 — 호출부가 항목을 빼 버린다(유실)"
        );
    }

    #[test]
    fn wp5_r1_cx_inject_concurrent_write_and_queue_decisions_agree() {
        use super::{InjectGuard, INJECT_ABORTED, INJECT_CLAIMED};
        use std::sync::{atomic::AtomicU64, Arc, Barrier};

        // 반복마다 실제 두 스레드가 경쟁한다. 특정 승자나 양쪽 승자의 출현 횟수는 요구하지 않는다.
        // 버퍼와 큐는 호출 계약의 모형이며 실제 PTY 쓰기나 rollback 구현을 검증하지 않는다.
        for round in 0..128 {
            let guard = Arc::new(InjectGuard::new(Some(4), Arc::new(AtomicU64::new(4)), false, None));
            let start = Arc::new(Barrier::new(2));
            let writer_guard = Arc::clone(&guard);
            let writer_start = Arc::clone(&start);
            let writer = std::thread::spawn(move || {
                let mut output = Vec::new();
                writer_start.wait();
                if writer_guard.claim_for_write() {
                    output.push("본문");
                }
                output
            });
            let caller = std::thread::spawn(move || {
                let mut queue = vec!["항목"];
                start.wait();
                let settled = guard.settle(0);
                if settled == INJECT_CLAIMED {
                    queue.clear();
                }
                (settled, queue)
            });
            let output = writer.join().expect("writer 경쟁 스레드가 패닉했다");
            let (settled, queue) = caller.join().expect("호출부 경쟁 스레드가 패닉했다");
            assert!(
                matches!(
                    (settled, output.as_slice(), queue.as_slice()),
                    (INJECT_CLAIMED, ["본문"], []) | (INJECT_ABORTED, [], ["항목"])
                ),
                "경쟁 {round}회차에서 쓰기와 큐 처분이 섞이거나 결판이 pending으로 남았다: 상태={settled}, 출력={output:?}, 큐={queue:?}"
            );
        }
    }

    /// ★(0.14.31 · 리뷰 R5 · codex major) **두 파일 커밋 사이의 크래시가 항목을 지우지 않는다.**
    ///
    /// 【무엇을 재는가】 종전 순서(활성 → 만료)에서 활성→만료 이동은 ① 활성 파일이 항목을 잃고
    /// ② 만료 파일이 그것을 얻는다 — ①과 ② 사이의 크래시는 **어느 파일에도 없는** 상태를 남겼다.
    /// 지금은 **목적지 먼저**라 그 창의 디스크 상태가 "두 파일 모두" 이고, 읽는 쪽은 dedup 으로
    /// 그것을 정확히 한 벌로 되살린다(유실 0 · 중복 0).
    ///
    /// ★(0.14.31 · 성찰 Q3) dedup 의 **승자 규칙이 바뀌었다** — 종전 "활성이 이긴다" 에서
    /// "`max(expired_at, revived_at)` 이 큰 사본이 이긴다" 로. 종전 규칙의 안전 논거는 "활성으로
    /// 되살아나도 rehome 이 TTL 을 재계산해 만료로 되돌린다" 였는데, 그 재계산은 **지금 시각**
    /// 기준이라 시계 역행·TTL 상향에서 확정된 만료를 취소하고 그 항목을 활성 큐 **머리**에
    /// 꽂았다(§8 위반). 그래서 아래 ⓑ 의 기대값이 (활성 1 · 만료 0) → (활성 0 · 만료 1) 로
    /// 바뀐다 — 이 검체가 재는 불변식(유실 0 · 중복 0 · 한 벌)은 그대로다.
    #[test]
    fn wp5_r5_crash_between_queue_file_replacements_never_drops_an_entry() {
        // ── ⓐ 쓰기 순서: 만료 파일이 활성 파일보다 **먼저** 치환된다(소스 핀 · 이동 방향 무관).
        let src = include_str!("state.rs");
        let body = {
            let i = src.find("pub fn persist_queue_state(&self)").expect("persist 본체");
            let rest = &src[i..];
            let end = rest.find("\n    }\n").expect("persist 본체 끝");
            &rest[..end]
        };
        let first_expired = body
            .find("write_file(\"queue-expired.json\", &first)")
            .expect("만료 파일 선행 쓰기가 사라졌다");
        let then_active = body
            .find("write_file(\"queue-state.json\", &entries)")
            .expect("활성 파일 쓰기가 사라졌다");
        assert!(
            first_expired < then_active,
            "활성 파일이 만료 파일보다 먼저 치환된다 — 활성→만료 이동의 유실 창이 되돌아왔다"
        );
        // ★(0.14.31 · 리뷰 R1(R6회차) · codex major) **각 단계는 앞 단계의 성공에 조건**이다.
        //   `let _ =` 로 결과를 버리면 ①이 실패해도 ②가 활성 파일을 치환한다(그 항목은 어느 파일에도
        //   없다) — 순서를 뒤집은 이유 자체가 무효가 된다.
        assert!(
            !body.contains("let _ = crate::governance::write_json_atomic"),
            "쓰기 결과를 버리는 형태가 되돌아왔다(실패해도 다음 단계가 진행된다)"
        );
        let guard = body
            .find("if let Err(e) = write_file(\"queue-expired.json\", &first)")
            .expect("① 실패 분기가 없다");
        assert!(guard < then_active && body[guard..then_active].contains("return;"),
                "① 실패에도 활성 파일 치환으로 넘어간다(유실 창)");
        // ★(리뷰 R1(R6회차) · codex major 유실표) 캐시는 **트랜잭션 성공**이 아니라 **만료 파일의 현재
        //   내용**을 기억한다. ①이 성공했는데 캐시가 직전(더 작은) 집합으로 남으면, 그 파일에 실제로
        //   있는 항목이 다음 회차 carry 에서 빠지고 ①이 그것을 덮어써 유실이 된다. 그래서 성공한 치환
        //   **직후마다** 그 내용으로 갱신한다(①→first · ③→expired_entries). 이 성질은 "③ 실패" 를
        //   프로세스 안에서 주입할 수단이 없어(같은 경로를 ①도 쓴다) 소스로 핀한다 — 파일 시드 경로는
        //   위 ⓒ 시나리오가 재기동 회귀로 재고, 상태 불변식은 ⓑ 가 잰다.
        let remember_first = body.find("remember(&first);").expect("① 성공 뒤 캐시 갱신이 없다");
        let remember_final = body
            .find("remember(&expired_entries);")
            .expect("③ 성공 뒤 캐시 갱신이 없다");
        assert!(
            then_active > remember_first && remember_first > guard,
            "①의 캐시 갱신이 ① 성공 직후·② 앞이 아니다(파일과 기억이 어긋난다)"
        );
        assert!(remember_final > then_active, "③의 캐시 갱신이 ③ 뒤가 아니다");
        // ── ⓑ 크래시 잔상(두 파일 모두에 같은 id)에서 유실 0 · 중복 0.
        let _ledger = crate::delivery::tests::isolate_state_dir("wp5-r5-crash-wal");
        let dir = queue_wal_dir("wp5-r5-crash");
        let live = w2c_entry("wp5-r5-inflight", 91, now_epoch()); // 아직 TTL 안 지남
        let row = |e: &QueueEntry, expired_at: Option<f64>| {
            json!({"mid": queue_mid(1, &e.text), "id": e.id, "seq": e.seq, "surface_id": 1,
                   "role": "r", "text": e.text, "enqueued_at": e.enqueued_at,
                   "from": e.from, "origin": e.origin, "ttl_secs": e.ttl_secs,
                   "paused_total_secs": 0.0, "expired_at": expired_at,
                   "revived_at": null, "expired_notified": false})
        };
        std::fs::write(
            dir.join("queue-state.json"),
            serde_json::to_string(&json!([row(&live, None)])).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("queue-expired.json"),
            serde_json::to_string(&json!([row(&live, Some(live.enqueued_at + 1.0))])).unwrap(),
        )
        .unwrap();
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let act = daemon.restored_queue.lock().unwrap().len();
        let exp = daemon.restored_expired.lock().unwrap().len();
        assert_eq!(
            act + exp,
            1,
            "크래시 잔상이 한 벌로 정리되지 않았다(유실 또는 이중 배달) — dedup 결손"
        );
        // ★(성찰 Q3) 이 잔상은 **활성→만료 이동**의 크래시다: 목적지(만료 파일)가 `expired_at` 을
        //   방금 찍었고 원본(활성 파일)은 그 앞 사본이다. 그러므로 만료 사본이 최신 사실이다.
        assert_eq!(
            (act, exp),
            (0, 1),
            "확정된 만료가 활성으로 되살아났다 — 시계 역행·TTL 상향이면 그대로 활성 큐 머리 배달이다(§8)"
        );
        // ── ⓒ 계측 타당성: **종전 순서**의 크래시 잔상(두 파일 모두 비어 있음)은 그대로 유실이다.
        //     이 대조군이 없으면 위 단언은 '원래 안 나는 일' 을 확인하는 공허한 검사가 된다.
        let dir2 = queue_wal_dir("wp5-r5-crash-old");
        std::fs::write(dir2.join("queue-state.json"), "[]").unwrap();
        std::fs::write(dir2.join("queue-expired.json"), "[]").unwrap();
        let lost = Daemon::new(dir2.join("cysd.sock"));
        assert_eq!(
            (
                lost.restored_queue.lock().unwrap().len(),
                lost.restored_expired.lock().unwrap().len()
            ),
            (0, 0),
            "대조군 전제 붕괴"
        );
    }

    /// ★(0.14.31 · 리뷰 R5 · codex major) **revive(만료→활성) 방향도 목적지 먼저다.**
    ///
    /// 목적지-먼저 순서를 그냥 뒤집으면 반대 방향이 같은 이유로 깨진다 — 그래서 만료 파일을 쓸 때
    /// "직전에 만료 파일에 있었는데 지금은 활성인" 항목을 한 벌 남기고(carry), 활성 파일이 그것을
    /// 얻은 **뒤에** 만료 파일에서 지운다. 최종 상태에 중복이 남지 않는 것까지 잰다.
    #[test]
    fn wp5_r5_revive_keeps_a_copy_until_the_active_file_has_it() {
        let _ledger = crate::delivery::tests::isolate_state_dir("wp5-r5-revive-wal");
        let dir = queue_wal_dir("wp5-r5-revive");
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, Some("r".into()), 24, 80)
            .expect("surface 생성");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        // 직전 persist 가 만료 파일에 남긴 것으로 가정한다(= carry 대상 판정의 기억).
        let e = w2c_entry("wp5-r5-revived", 92, now_epoch());
        daemon
            .queue_expired_persisted
            .lock()
            .unwrap()
            .insert(e.id.clone());
        s.pending_queue.lock().unwrap().push_back(e.clone()); // revive 완료 상태(활성)
        daemon.persist_queue_state();
        let active: Value =
            serde_json::from_slice(&std::fs::read(dir.join("queue-state.json")).unwrap()).unwrap();
        let expired: Value =
            serde_json::from_slice(&std::fs::read(dir.join("queue-expired.json")).unwrap()).unwrap();
        assert_eq!(active.as_array().unwrap().len(), 1, "활성 파일이 재활성 항목을 못 받았다");
        assert_eq!(
            expired,
            json!([]),
            "carry 정리(③)가 안 돼 만료 파일에 사본이 영구히 남는다"
        );
        assert!(
            !daemon
                .queue_expired_persisted
                .lock()
                .unwrap()
                .contains(&e.id),
            "다음 persist 의 기억이 갱신되지 않았다(carry 가 매번 되살아난다)"
        );
    }

    /// ★(0.14.31 · 리뷰 R1(R6회차) · codex major) **목적지 쓰기가 실패하면 원본을 지우지 않는다.**
    ///
    /// 종전에는 세 write 의 `Result` 를 전부 버려서, ①(만료 파일)이 실패해도 ②(활성 파일)가 그 항목
    /// **없이** 치환됐고(만료 이동분이 어느 파일에도 없다) ②가 실패해도 ③이 만료 파일에서 carry 를
    /// 지웠다(revive 분이 어느 파일에도 없다). 실패 주입은 목적지 경로를 **디렉터리로 만들어** 원자
    /// 치환(rename)을 실패시킨다(POSIX·Windows 공통으로 실패한다).
    #[test]
    fn r6_failed_destination_write_never_deletes_the_source_copy() {
        let _quiet = super::test_quiet_expected_persist_fail();
        let _ledger = crate::delivery::tests::isolate_state_dir("r6-persist-fail-wal");
        let dir = queue_wal_dir("r6-persist-fail");
        let e = w2c_entry("r6-persist-fail-entry", 93, now_epoch());
        let row = |expired_at: Option<f64>| {
            json!({"mid": queue_mid(1, &e.text), "id": e.id, "seq": e.seq, "surface_id": 1,
                   "role": "r", "text": e.text, "enqueued_at": e.enqueued_at,
                   "from": e.from, "origin": e.origin, "ttl_secs": e.ttl_secs,
                   "paused_total_secs": 0.0, "expired_at": expired_at,
                   "revived_at": null, "expired_notified": false})
        };
        let read = |name: &str| -> Value {
            serde_json::from_slice(&std::fs::read(dir.join(name)).expect(name)).unwrap()
        };
        let has_entry = |v: &Value| -> bool {
            v.as_array()
                .is_some_and(|a| a.iter().any(|it| it["id"].as_str() == Some(e.id.as_str())))
        };
        let block_path = |name: &str| {
            let p = dir.join(name);
            let _ = std::fs::remove_file(&p);
            std::fs::create_dir_all(&p).expect("실패 주입용 디렉터리");
        };
        let unblock_path = |name: &str| {
            let _ = std::fs::remove_dir_all(dir.join(name));
        };

        // ── ⓐ ① 실패(만료 파일) — 활성 파일을 **건드리지 않는다**(활성→만료 이동의 유실 창).
        std::fs::write(dir.join("queue-state.json"), serde_json::to_string(&json!([row(None)])).unwrap())
            .unwrap();
        std::fs::write(dir.join("queue-expired.json"), "[]").unwrap();
        let daemon = Daemon::new(dir.join("cysd.sock"));
        assert_eq!(daemon.restored_queue.lock().unwrap().len(), 1, "전제: 활성 복원 1건");
        // 만료 이동을 흉내낸다(활성에서 빠지고 만료로 들어간다) — 성공했다면 활성 파일은 비게 된다.
        let moved = daemon.restored_queue.lock().unwrap().pop().expect("항목");
        daemon.restored_expired.lock().unwrap().push(moved);
        block_path("queue-expired.json");
        daemon.persist_queue_state();
        assert!(
            has_entry(&read("queue-state.json")),
            "목적지 쓰기가 실패했는데 활성 파일이 항목 없이 치환됐다 — 그 항목은 어느 파일에도 없다"
        );
        unblock_path("queue-expired.json");
        daemon.persist_queue_state(); // 회복 — 다음 틱이 같은 스냅샷을 그대로 다시 쓴다
        assert!(has_entry(&read("queue-expired.json")), "회복 뒤에도 만료 파일이 항목을 못 받았다");

        // ── ⓑ ② 실패(활성 파일) — carry 정리(③)를 하지 않고 캐시도 갱신하지 않는다(revive 유실 창).
        let dir2 = queue_wal_dir("r6-persist-fail-2");
        std::fs::write(dir2.join("queue-state.json"), "[]").unwrap();
        std::fs::write(
            dir2.join("queue-expired.json"),
            serde_json::to_string(&json!([row(Some(e.enqueued_at + 1.0))])).unwrap(),
        )
        .unwrap();
        let d2 = Daemon::new(dir2.join("cysd.sock"));
        assert!(
            d2.queue_expired_persisted.lock().unwrap().contains(&e.id),
            "전제: 직전 만료 파일 id 집합이 디스크에서 시드되지 않았다(carry 판정 불능)"
        );
        // revive — 만료 → 활성(복원분 경로).
        let revived = d2.restored_expired.lock().unwrap().pop().expect("항목");
        d2.restored_queue.lock().unwrap().push(revived);
        let p2 = dir2.join("queue-state.json");
        std::fs::remove_file(&p2).unwrap();
        std::fs::create_dir_all(&p2).unwrap();
        d2.persist_queue_state();
        let expired2: Value =
            serde_json::from_slice(&std::fs::read(dir2.join("queue-expired.json")).unwrap()).unwrap();
        assert!(
            has_entry(&expired2),
            "활성 파일 쓰기가 실패했는데 carry 사본이 만료 파일에서 지워졌다 — revive 유실"
        );
        assert!(
            d2.queue_expired_persisted.lock().unwrap().contains(&e.id),
            "실패한 치환으로 캐시가 갱신됐다 — 다음 persist 의 carry 계산이 끊긴다"
        );
        let _ = std::fs::remove_dir_all(&p2);
        d2.persist_queue_state();
        let active2: Value =
            serde_json::from_slice(&std::fs::read(dir2.join("queue-state.json")).unwrap()).unwrap();
        assert!(has_entry(&active2), "회복 뒤 활성 파일이 revive 항목을 못 받았다");
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(dir2.join("queue-expired.json")).unwrap())
                .unwrap(),
            json!([]),
            "회복 뒤에도 만료 파일에 carry 사본이 남았다(자기치유 실패)"
        );
        assert!(
            d2.queue_expired_persisted.lock().unwrap().is_empty(),
            "캐시가 만료 파일의 실제 내용과 어긋난다(③ 성공 뒤에는 carry 가 빠진 집합이어야 한다)"
        );

        // ── ⓒ codex R6 유실표 — **캐시는 트랜잭션이 아니라 파일 내용을 기억해야 한다.**
        //    "③ 실패로 만료 파일에 E 가 남았는데 캐시는 직전(작은) 집합" 이면, 다음 회차의 carry 가
        //    E 를 빠뜨리고 ①이 그 파일을 덮어써 E 가 어느 파일에도 없게 된다(② 실패·크래시로 확정).
        let dir3 = queue_wal_dir("r6-persist-fail-3");
        let other = w2c_entry("r6-persist-fail-other", 95, now_epoch());
        let row_of = |e: &QueueEntry, expired_at: Option<f64>| {
            json!({"mid": queue_mid(1, &e.text), "id": e.id, "seq": e.seq, "surface_id": 1,
                   "role": null, "text": e.text, "enqueued_at": e.enqueued_at,
                   "from": e.from, "origin": e.origin, "ttl_secs": e.ttl_secs,
                   "paused_total_secs": 0.0, "expired_at": expired_at,
                   "revived_at": null, "expired_notified": false})
        };
        // ③ 실패 직후의 디스크·메모리 상태를 그대로 세운다: 활성=[R] · 만료=[E, R] · 캐시=①이 쓴 것.
        std::fs::write(
            dir3.join("queue-state.json"),
            serde_json::to_string(&json!([row_of(&other, None)])).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir3.join("queue-expired.json"),
            serde_json::to_string(&json!([row_of(&e, Some(e.enqueued_at + 1.0)), row_of(&other, None)]))
                .unwrap(),
        )
        .unwrap();
        let d3 = Daemon::new(dir3.join("cysd.sock"));
        // 복원 dedup(전이 시각 우선 · ★성찰 Q3)으로 R 은 활성(두 사본 다 전이 없음 = 동률 → 활성),
        // E 는 만료(만료 사본만 expired_at 보유)에 있다. 여기서 E 를 revive 한다(메모리).
        let revived_e = {
            let mut rx = d3.restored_expired.lock().unwrap();
            let pos = rx
                .iter()
                .position(|it| it["id"].as_str() == Some(e.id.as_str()))
                .expect("만료 복원분에 E 가 없다");
            rx.remove(pos)
        };
        d3.restored_queue.lock().unwrap().push(revived_e);
        // ② 를 실패시킨다 — carry 가 만료 파일에 그대로 남아야 유실이 없다.
        let p3 = dir3.join("queue-state.json");
        std::fs::remove_file(&p3).unwrap();
        std::fs::create_dir_all(&p3).unwrap();
        d3.persist_queue_state();
        let expired3: Value =
            serde_json::from_slice(&std::fs::read(dir3.join("queue-expired.json")).unwrap()).unwrap();
        let ids3: Vec<&str> = expired3
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|it| it["id"].as_str())
            .collect();
        assert!(
            ids3.contains(&e.id.as_str()) && ids3.contains(&other.id.as_str()),
            "캐시가 만료 파일의 내용을 기억하지 못해 carry 가 항목을 빠뜨렸다 — 그 항목은 어느 파일에도 \
             없다(codex R6 유실표): {ids3:?}"
        );
        let _ = std::fs::remove_dir_all(&p3);
    }

    /// ★(0.14.31 · 리뷰 R1(R6회차) · codex major) **두 복원 컬렉션은 한 스냅샷이다** — 그 사이에
    /// 끼어든 `queue revive` 가 항목을 두 파일 어디에서도 지우지 못한다.
    #[test]
    fn r6_revive_between_the_two_restored_snapshots_never_disappears() {
        // ⓐ 소스 핀 — 두 락을 **같은 임계영역**에서 잡는다(순서는 전역 계약 restored_queue → expired).
        let src = include_str!("state.rs");
        let body = {
            let i = src.find("pub fn persist_queue_state(&self)").expect("persist 본체");
            let rest = &src[i..];
            let end = rest.find("\n    }\n").expect("persist 본체 끝");
            &rest[..end]
        };
        let ra = body
            .find("let restored = self.restored_queue.lock().unwrap();")
            .expect("복원 활성 가드가 사라졌다");
        let rx = body
            .find("let restored_expired = self.restored_expired.lock().unwrap();")
            .expect("복원 만료 가드가 사라졌다");
        let surfaces = body
            .find("let surfaces = self.surfaces.lock().unwrap();")
            .expect("좌석 가드가 사라졌다");
        let snap = body.find("Self::snapshot_restored(").expect("복원 스냅샷 호출");
        assert!(ra < rx, "락 순서가 뒤집혔다(전역 계약: restored_queue → restored_expired)");
        assert!(
            rx < surfaces && surfaces < snap,
            "복원 가드가 좌석 순회를 감싸지 않는다 — 그 사이 rehome(복원→좌석 큐)이 항목을 지운다"
        );
        assert_eq!(
            body.matches("self.restored_queue.lock()").count(),
            1,
            "복원 활성 가드를 두 번 잡는다(스냅샷이 한 임계영역이 아니다)"
        );
        assert_eq!(
            body.matches("self.restored_expired.lock()").count(),
            1,
            "복원 만료 가드를 두 번 잡는다(스냅샷이 한 임계영역이 아니다)"
        );
        // ⓑ 인터리빙 — revive(만료→활성)와 persist 를 겹쳐 돌린다. 매 스냅샷마다 두 파일의
        //    **합집합**에 항목이 있어야 한다(둘 다에 있어도 좋다 — 중복은 유실이 아니다).
        let _ledger = crate::delivery::tests::isolate_state_dir("r6-restored-race-wal");
        let dir = queue_wal_dir("r6-restored-race");
        let e = w2c_entry("r6-restored-race-entry", 94, now_epoch());
        let row = json!({"mid": queue_mid(1, &e.text), "id": e.id, "seq": e.seq, "surface_id": 1,
                         "role": null, "text": e.text, "enqueued_at": e.enqueued_at,
                         "from": e.from, "origin": e.origin, "ttl_secs": e.ttl_secs,
                         "paused_total_secs": 0.0, "expired_at": e.enqueued_at + 1.0,
                         "revived_at": null, "expired_notified": true});
        std::fs::write(dir.join("queue-state.json"), "[]").unwrap();
        std::fs::write(dir.join("queue-expired.json"), serde_json::to_string(&json!([row])).unwrap())
            .unwrap();
        let daemon = std::sync::Arc::new(Daemon::new(dir.join("cysd.sock")));
        assert_eq!(daemon.restored_expired.lock().unwrap().len(), 1, "전제: 만료 복원 1건");
        let id = e.id.clone();
        let mover = std::sync::Arc::clone(&daemon);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_t = std::sync::Arc::clone(&stop);
        let t = std::thread::spawn(move || {
            while !stop_t.load(std::sync::atomic::Ordering::Relaxed) {
                // 만료 → 활성: 실제 경로(`revive_queue_entry`)를 그대로 쓴다.
                let _ = crate::governance::revive_queue_entry(&mover, &id, None, now_epoch());
                // 활성 → 만료: 되돌린다(같은 락 순서 · 다음 회차 재료).
                let mut ra = mover.restored_queue.lock().unwrap();
                let mut rx = mover.restored_expired.lock().unwrap();
                if let Some(it) = ra.pop() {
                    rx.push(it);
                }
            }
        });
        for i in 0..60 {
            daemon.persist_queue_state();
            let active: Value =
                serde_json::from_slice(&std::fs::read(dir.join("queue-state.json")).unwrap()).unwrap();
            let expired: Value =
                serde_json::from_slice(&std::fs::read(dir.join("queue-expired.json")).unwrap()).unwrap();
            let seen = [&active, &expired].iter().any(|v| {
                v.as_array()
                    .is_some_and(|a| a.iter().any(|it| it["id"].as_str() == Some(e.id.as_str())))
            });
            assert!(seen, "{i}번째 스냅샷에서 항목이 두 파일 어디에도 없다(revive 인터리빙 유실)");
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        t.join().expect("이동 스레드");

        // ⓒ codex R6 반례 — **rehome(복원 → 좌석 pending_queue)** 도 같은 창이다. persist 가 좌석
        //    순회를 먼저 닫고 복원 가드를 나중에 잡으면, 그 사이의 rehome 은 항목을 좌석 순회에도
        //    (아직 없다) 복원 순회에도(이미 없다) 남기지 않는다.
        let dir2 = queue_wal_dir("r6-restored-race-rehome");
        let e2 = w2c_entry("r6-rehome-race-entry", 95, now_epoch());
        let row2 = json!({"mid": queue_mid(1, &e2.text), "id": e2.id, "seq": e2.seq, "surface_id": 1,
                          "role": "r", "text": e2.text, "enqueued_at": e2.enqueued_at,
                          "from": e2.from, "origin": e2.origin, "ttl_secs": e2.ttl_secs,
                          "paused_total_secs": 0.0, "expired_at": null,
                          "revived_at": null, "expired_notified": false});
        std::fs::write(dir2.join("queue-state.json"), serde_json::to_string(&json!([row2])).unwrap())
            .unwrap();
        std::fs::write(dir2.join("queue-expired.json"), "[]").unwrap();
        let d2 = std::sync::Arc::new(Daemon::new(dir2.join("cysd.sock")));
        let seat = d2
            .create_surface(None, Some("sleep 30".into()), None, Some("r".into()), 24, 80)
            .expect("surface 생성");
        d2.surfaces.lock().unwrap().insert(seat.id, seat.clone());
        assert_eq!(d2.restored_queue.lock().unwrap().len(), 1, "전제: 복원 활성 1건");
        let mover2 = std::sync::Arc::clone(&d2);
        let seat2 = seat.clone();
        let id2 = e2.id.clone();
        let stop2 = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop2_t = std::sync::Arc::clone(&stop2);
        let row_back = row2.clone();
        let t2 = std::thread::spawn(move || {
            while !stop2_t.load(std::sync::atomic::Ordering::Relaxed) {
                mover2.rehome_restored_queue(); // 복원 → 좌석 큐(실제 경로)
                // 되돌린다(락 순서 restored_queue → pending_queue · 전역 계약과 같은 방향).
                let mut ra = mover2.restored_queue.lock().unwrap();
                let mut q = seat2.pending_queue.lock().unwrap();
                if let Some(pos) = q.iter().position(|it| it.id == id2) {
                    q.remove(pos);
                    ra.push(row_back.clone());
                }
            }
        });
        for i in 0..60 {
            d2.persist_queue_state();
            let active: Value =
                serde_json::from_slice(&std::fs::read(dir2.join("queue-state.json")).unwrap()).unwrap();
            let expired: Value =
                serde_json::from_slice(&std::fs::read(dir2.join("queue-expired.json")).unwrap()).unwrap();
            let seen = [&active, &expired].iter().any(|v| {
                v.as_array()
                    .is_some_and(|a| a.iter().any(|it| it["id"].as_str() == Some(e2.id.as_str())))
            });
            assert!(seen, "{i}번째 스냅샷에서 항목이 두 파일 어디에도 없다(rehome 인터리빙 유실)");
        }
        stop2.store(true, std::sync::atomic::Ordering::Relaxed);
        t2.join().expect("rehome 스레드");
        super::test_stop_daemon(&daemon);
        super::test_stop_daemon(&d2);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// ★WP-5: 만료 행을 활성 WAL에 섞으면 롤백한 구 데몬이 폐기 대기 본문을 다시 배달한다.
    #[test]
    fn wp5_expired_rows_persist_in_separate_file_invisible_to_old_daemon() {
        let _ledger = crate::delivery::tests::isolate_state_dir("wp5-expired-wal");
        let dir = queue_wal_dir("wp5-expired");
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(
                None,
                Some("sleep 30".into()),
                None,
                Some("r".into()),
                24,
                80,
            )
            .expect("surface 생성");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        let mut e = w2c_entry("wp5-expired-only", 73, now_epoch());
        e.expired_at = Some(e.enqueued_at + 1.0);
        e.expired_notified = true;
        s.expired_queue.lock().unwrap().push_back(e.clone());
        daemon.persist_queue_state();
        let active: Value = serde_json::from_slice(
            &std::fs::read(dir.join("queue-state.json")).expect("활성 WAL 읽기"),
        )
        .expect("활성 JSON");
        let expired: Value = serde_json::from_slice(
            &std::fs::read(dir.join("queue-expired.json")).expect("만료 WAL 읽기"),
        )
        .expect("만료 JSON");
        assert_eq!(active, json!([]), "만료 항목은 활성 WAL에서 완전히 제외");
        assert_eq!(
            expired.as_array().expect("만료 배열").len(),
            1,
            "별도 WAL에 만료 1건"
        );
        assert_eq!(expired[0]["id"], json!(e.id), "만료 WAL에 원 ID 보존");
        assert_eq!(
            expired[0]["expired_at"],
            json!(e.expired_at),
            "만료 표식 영속화"
        );
        assert!(
            load_queue_state(&dir).rows.is_empty(),
            "구 데몬 reader는 만료 파일을 읽지 않는다"
        );
        let restored = Daemon::new(dir.join("cysd.sock"));
        assert_eq!(
            restored.restored_expired.lock().unwrap().len(),
            1,
            "신 데몬은 별도 만료 WAL 복원"
        );
        let target = restored
            .create_surface(
                None,
                Some("sleep 30".into()),
                None,
                Some("r".into()),
                24,
                80,
            )
            .expect("복원 surface 생성");
        restored
            .surfaces
            .lock()
            .unwrap()
            .insert(target.id, target.clone());
        restored.rehome_restored_queue();
        let q = target.pending_queue.lock().unwrap().clone();
        let x = target.expired_queue.lock().unwrap().clone();
        super::test_stop_daemon(&daemon);
        super::test_stop_daemon(&restored);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(q.is_empty(), "만료 복원분의 활성 큐 재진입 금지");
        assert_eq!(x.len(), 1, "만료 큐에 정확히 1건 이관");
        assert_eq!(x[0].id, e.id, "원 ID 이관");
        assert_eq!(x[0].expired_at, e.expired_at, "원 만료 시각 승계");
        assert!(
            x[0].expired_notified,
            "재기동 후 중복 통지를 막는 표식 승계"
        );
        assert!(
            restored.restored_expired.lock().unwrap().is_empty(),
            "이관한 행은 복원 대기에서 제거"
        );
    }

    /// ★WP-5: revive 시각을 무시한 rehome은 되살린 A를 신규 C 앞에 끼워 넣어 순서를 역전한다.
    #[test]
    fn wp5_rehome_orders_revived_entry_by_revived_at() {
        let _ledger = crate::delivery::tests::isolate_state_dir("wp5-rehome-order");
        let dir = queue_wal_dir("wp5-order");
        let now = now_epoch();
        // epoch 200인 B가 기본 TTL로 만료되지 않도록 순서 검체는 명시적 TTL 면제.
        let rows = json!([
            {"id":"A", "seq":1, "role":"r", "surface_id":999, "text":"A", "enqueued_at":100.0, "revived_at":now-1.0, "ttl_secs":0},
            {"id":"B", "seq":2, "role":"r", "surface_id":999, "text":"B", "enqueued_at":200.0, "ttl_secs":0}
        ]);
        std::fs::write(
            dir.join("queue-state.json"),
            serde_json::to_vec(&rows).expect("정렬 WAL 직렬화"),
        )
        .expect("정렬 WAL 기록");
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let s = daemon
            .create_surface(
                None,
                Some("sleep 30".into()),
                None,
                Some("r".into()),
                24,
                80,
            )
            .expect("surface 생성");
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        let mut c = w2c_entry("C", 3, now - 5.0);
        c.ttl_secs = Some(0);
        s.pending_queue.lock().unwrap().push_back(c);
        daemon.rehome_restored_queue();
        let q = s.pending_queue.lock().unwrap().clone();
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            q.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            vec!["B", "C", "A"],
            "order_at: B(200) < C(now-5) < A(now-1)"
        );
        assert_eq!(
            q[2].enqueued_at, 100.0,
            "순서 보정을 위해 원 발신 시각을 덮지 않는다"
        );
        assert_eq!(
            q[2].order_at(),
            now - 1.0,
            "A의 정렬 기준은 마지막 revive 시각"
        );
    }

    /// ★WP-5: 만료 이벤트의 사람 판단·자동 반응 금지 힌트나 회계 키 누락은 소비자의 오판을 부른다.
    #[test]
    fn wp5_expired_payload_pins_hint_and_keys() {
        let text = "가".repeat(81);
        let mut e = w2b_entry("wp5-payload", 9, &text, 100.0);
        e.from = Some("surface:2".into());
        e.origin = "send".into();
        e.ttl_secs = Some(10);
        e.paused_total_secs = 5.0;
        e.revived_at = Some(150.0);
        e.expired_at = Some(165.0);
        let p = queue_expired_payload("surface:7", Some("worker".into()), &e, 170.0, 21600);
        let expected = json!({
            "surface_ref":"surface:7", "role":"worker", "queue_entry_id":"wp5-payload", "seq":9,
            "from":"surface:2", "origin":"send", "bytes":243, "preview":"가".repeat(80),
            "enqueued_at":100.0, "expired_at":165.0, "ttl_secs":10, "ttl_age_secs":15,
            "paused_total_secs":5, "wait_secs":70, "hint":QUEUE_EXPIRED_HINT
        });
        for (key, value) in expected.as_object().expect("기대 payload 객체") {
            assert_eq!(p.get(key), Some(value), "만료 payload 키/값 계약: {key}");
        }
        for phrase in ["운영자(사람) 판단", "자동 반응", "금지"] {
            assert!(
                QUEUE_EXPIRED_HINT.contains(phrase),
                "운영자 전용 경고 필수 문구 누락: {phrase}"
            );
        }
        e.expired_at = None;
        e.ttl_secs = None;
        let fallback = queue_expired_payload("surface:7", None, &e, 170.0, 21600);
        assert_eq!(
            fallback["expired_at"],
            json!(170.0),
            "표식 부재 시 이벤트 시각 사용"
        );
        assert_eq!(
            fallback["ttl_secs"],
            json!(21600),
            "명시 TTL 부재 시 기본값 노출"
        );
        assert_eq!(
            fallback.get("role"),
            Some(&Value::Null),
            "역할 미상도 키는 보존"
        );
    }

    /// ★(수렴 R2 · triage X4 잔여) **보존에 실패한 WAL 위에는 다음 영속이 쓰지 못한다.**
    ///
    /// 종전 보존은 실패해도 로그 한 줄만 남기고 성공 여부를 돌려주지 않았다 — 그 뒤
    /// `persist_queue_state` 가 그 이름 위에 (복원하지 못한) 메모리 큐를 원자 치환하면
    /// 판독하지 못한 원본의 마지막 사본이 사라진다. 막는 방향: **치우기 전에는 쓰지 않는다**.
    #[cfg(unix)]
    #[test]
    fn converge_x4_unpreserved_wal_refuses_the_next_overwrite() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "cys-converge-walblock-{}-{}",
            std::process::id(),
            now_epoch() as u64
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("queue-state.json");
        std::fs::write(&src, "판독하지 못한 원본").unwrap();
        // 치우기(rename)를 실패시킨다 — 디렉터리 쓰기 권한을 뗀다.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(dir.join(".probe"), "x").is_ok() {
            // root 등으로 권한이 무의미한 환경 — 전제가 서지 않으면 재기 자체를 하지 않는다.
            let _ = std::fs::remove_file(dir.join(".probe"));
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let mut set: std::collections::BTreeSet<&'static str> =
            std::collections::BTreeSet::from(["queue-state.json"]);
        assert!(
            wal_write_verdict(&mut set, &dir, "queue-state.json").is_some(),
            "치우지 못한 WAL 위에 쓰기를 허용했다 — 그 치환이 마지막 사본을 지운다"
        );
        // 외부 핸들이 닫힌 뒤: 같은 자리가 보존을 **다시 시도**해 성공하고, 그때 쓰기가 열린다.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            wal_write_verdict(&mut set, &dir, "queue-state.json").is_none(),
            "치운 뒤에도 쓰기를 막는다(영구 정지)"
        );
        assert!(!src.exists(), "보존했다면서 원본이 그 이름 그대로 남아 있다");
        let kept = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| std::fs::read_to_string(e.path())
                .map(|c| c.contains("판독하지 못한 원본"))
                .unwrap_or(false));
        assert!(kept, "치웠다면서 바이트가 사라졌다");
        // 음성 대조: 미보존 집합에 없는 이름은 처음부터 막지 않는다(결측형을 값으로 읽지 않는다).
        assert!(wal_write_verdict(&mut set, &dir, "queue-expired.json").is_none());
        let _ = std::fs::remove_dir_all(&dir);

        // ── 소스 핀: **영속 경로가 그 판정을 실제로 거친다**(판정만 두고 배선을 잊으면 무효다).
        let src = include_str!("state.rs");
        let body = {
            let i = src.find("pub fn persist_queue_state(&self)").expect("persist 본체");
            let rest = &src[i..];
            let end = rest.find("\n    }\n").expect("persist 본체 끝");
            &rest[..end]
        };
        let gate = body.find("wal_write_verdict").expect("영속의 쓰기 경로가 보존 판정을 거치지 않는다");
        let serialize = body.find("serde_json::to_string(rows)").expect("직렬화 지점");
        assert!(
            gate < serialize,
            "보존 판정이 직렬화·치환 뒤에 온다 — 그 순서로는 원본이 이미 덮인다"
        );
    }
}

/// ★(0.14.31 · 성찰 반영 라운드 · daemon-queue) 이 라운드가 세운 큐 생명주기 계약의 검체.
/// 파일 **끝**에 모은 이유는 병합 충돌의 국소화 하나뿐이다(여러 영역이 같은 파일을 병렬로 고친다).
#[cfg(test)]
mod reflect_queue_tests {
    use super::*;

    /// 한 번 쓰고 버리는 상태 디렉터리 + 그 안의 소켓 경로(unix 에서 `state_dir` = 소켓의 부모).
    fn scratch_state_dir(tag: &str) -> std::path::PathBuf {
        let td = std::env::temp_dir().join(format!(
            "cys-reflectq-{tag}-{}-{}",
            std::process::id(),
            (now_epoch() * 1000.0) as u64
        ));
        std::fs::create_dir_all(&td).expect("스크래치 상태 디렉터리");
        td
    }

    fn write_rows(dir: &std::path::Path, name: &str, rows: &[serde_json::Value]) {
        std::fs::write(dir.join(name), serde_json::to_string(&rows).expect("직렬화"))
            .expect("WAL 기록");
    }

    /// ★(0.14.31 · 성찰 Q3) **WAL 이중 사본의 dedup 은 확정된 만료를 취소하지 않는다.**
    ///
    /// 목적지-먼저 쓰기의 크래시 창은 같은 id 를 두 파일에 남긴다(유실 대신 중복 — 의도된 안전
    /// 방향). 종전 규칙은 "활성이 이긴다" 였고, 그 안전 논거는 "rehome 이 복원 시점에 TTL 을
    /// 재계산해 만료로 되돌린다" 였다. 그 재계산은 **지금 시각** 기준이라, 시계가 역행했거나
    /// TTL 이 올라가면 만료가 **취소**된다. 그리고 `revived_at` 이 없으니 `order_at()` 은 원
    /// `enqueued_at`(가장 오래됨) → 병합 삽입이 그것을 **활성 큐 머리**에 꽂는다 = §8 위반이자
    /// 재기동 직후(부트체인 최취약 창)에 6시간+ 묵은 지시가 최우선 배달이다.
    ///
    /// ⓐ 시계 역행(만료 시각이 '지금' 보다 앞선다) ⓑ TTL 상향(항목 TTL 이 나이보다 크다) 두 축
    /// 모두에서 만료 사본이 이겨야 한다. ⓒ 반대 방향(revive 창)은 활성이 이겨야 한다 —
    /// 이 수정이 revive 를 뒤집지 않는다는 음성 대조다.
    #[test]
    fn q3_wal_duplicate_resolves_by_persisted_transition_time_not_by_file() {
        let now = now_epoch();
        // ⓐ+ⓑ 확정 만료 사본이 있고, 활성 사본은 '지금' 기준으로는 만료가 아니다.
        //     (enqueued_at = now-20900 · ttl 21600 → 나이 20900 < 21600 = 만료 아님.
        //      expired_at = now+700 = 그 항목이 실제로 만료된 시각이 '지금' 보다 미래다 = 시계 역행.
        //      TTL 상향 축도 같은 술어 상태로 수렴한다 — `queue_entry_expired` 가 거짓이 되는 것이
        //      두 축의 공통 귀결이기 때문이다. 그래서 한 검체가 둘을 함께 핀한다.)
        let active_row = json!({
            "mid": "m-q3", "id": "q3-rollback", "seq": 7, "surface_id": 3, "role": "worker",
            "text": "6시간 묵은 지시", "enqueued_at": now - 20_900.0, "from": "surface:9",
            "origin": "send", "ttl_secs": 21_600u64, "paused_total_secs": 0.0,
            "expired_at": serde_json::Value::Null, "revived_at": serde_json::Value::Null,
            "expired_notified": false, "expired_event_sent": false,
        });
        let mut expired_row = active_row.clone();
        expired_row["expired_at"] = json!(now + 700.0);
        // ⓒ revive 창의 중복 — 활성 사본이 `revived_at` 으로 더 최근이다.
        let revived_active = json!({
            "mid": "m-q3b", "id": "q3-revived", "seq": 8, "surface_id": 3, "role": "worker",
            "text": "운영자가 되살린 지시", "enqueued_at": now - 30_000.0, "from": "surface:9",
            "origin": "send", "ttl_secs": 0u64, "paused_total_secs": 0.0,
            "expired_at": serde_json::Value::Null, "revived_at": now - 5.0,
            "expired_notified": false, "expired_event_sent": false,
        });
        let mut revived_expired = revived_active.clone();
        revived_expired["revived_at"] = serde_json::Value::Null;
        revived_expired["expired_at"] = json!(now - 60.0);

        let dir = scratch_state_dir("q3");
        write_rows(&dir, "queue-state.json", &[active_row, revived_active]);
        write_rows(&dir, "queue-expired.json", &[expired_row, revived_expired]);
        let daemon = Daemon::new(dir.join("cys.sock"));

        let live_ids: Vec<String> = daemon
            .restored_queue
            .lock()
            .unwrap()
            .iter()
            .filter_map(|it| it.get("id").and_then(|v| v.as_str()).map(str::to_string))
            .collect();
        let exp_ids: Vec<String> = daemon
            .restored_expired
            .lock()
            .unwrap()
            .iter()
            .filter_map(|it| it.get("id").and_then(|v| v.as_str()).map(str::to_string))
            .collect();
        assert!(
            !live_ids.iter().any(|i| i == "q3-rollback"),
            "확정 만료가 활성 복원분으로 되살아났다 — 시계 역행/TTL 상향이 만료를 취소했다(§8 위반)"
        );
        assert!(
            exp_ids.iter().any(|i| i == "q3-rollback"),
            "확정 만료 사본이 어디에도 없다(유실) — dedup 은 한쪽을 반드시 남겨야 한다"
        );
        assert!(
            live_ids.iter().any(|i| i == "q3-revived"),
            "revive 창의 중복에서 활성 사본이 졌다 — 이 수정이 revive 방향을 뒤집었다"
        );
        assert!(
            !exp_ids.iter().any(|i| i == "q3-revived"),
            "되살린 항목이 만료 사본으로도 남았다 — 같은 id 가 양쪽에 있으면 중복 배달이다"
        );

        // 배달 경로까지: role 좌석이 살아 있어도 확정 만료는 활성 큐에 들어가지 않는다.
        let s = daemon
            .create_surface(None, Some("sleep 30".into()), None, None, 24, 80)
            .expect("좌석");
        *s.role.lock().unwrap() = Some("worker".into());
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        daemon.rehome_restored_queue();
        let active: Vec<String> = s
            .pending_queue
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.id.clone())
            .collect();
        let expired: Vec<String> = s
            .expired_queue
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.id.clone())
            .collect();
        assert!(
            !active.iter().any(|i| i == "q3-rollback"),
            "확정 만료가 rehome 을 거쳐 활성 큐에 들어갔다(머리 배달 = 부트체인 사고)"
        );
        assert!(
            expired.iter().any(|i| i == "q3-rollback"),
            "확정 만료가 좌석 만료 큐에도 없다 — 도달 불가(유실)"
        );
        assert!(
            active.iter().any(|i| i == "q3-revived"),
            "되살린 항목이 배달 경로에 오지 못했다"
        );
        let _ = crate::governance::close_surface(&daemon, s.id, crate::governance::CloseCause::OwnerClose);
        super::test_stop_daemon(&daemon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 전이 시각 판정자의 진리표 — 결측은 값이 아니다(전이를 겪은 적 없음 = 언제나 진다).
    #[test]
    fn q3_transition_at_truth_table() {
        assert_eq!(queue_row_transition_at(&json!({})), f64::NEG_INFINITY);
        assert_eq!(queue_row_transition_at(&json!({"expired_at": 10.0})), 10.0);
        assert_eq!(queue_row_transition_at(&json!({"revived_at": 20.0})), 20.0);
        assert_eq!(
            queue_row_transition_at(&json!({"expired_at": 10.0, "revived_at": 20.0})),
            20.0
        );
        assert_eq!(
            queue_row_transition_at(&json!({"expired_at": 30.0, "revived_at": 20.0})),
            30.0
        );
        // null 은 부재와 같다(구 데몬이 다시 쓴 WAL 은 이 키를 null 로 남긴다).
        assert_eq!(
            queue_row_transition_at(&json!({"expired_at": serde_json::Value::Null})),
            f64::NEG_INFINITY
        );
    }
}

/// ★U10(0.14.41) 켤 때마다 승인 알림 누적 — 재시작 정리 회귀 핀.
#[cfg(test)]
mod u10_feed_restart_tests {
    use super::*;

    /// 테스트 전용 고유 소켓 — unix 는 부모 dir, windows 는 슬러그(LOCALAPPDATA/cys/<slug>)가 고유해진다.
    fn scratch_sock(tag: &str) -> (PathBuf, PathBuf) {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let td = std::env::temp_dir().join(format!("cys-u10-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&td).unwrap();
        let sock = td.join(format!("u10{tag}{}x{n}.sock", std::process::id()));
        let _ = std::fs::create_dir_all(state_dir(&sock));
        (td, sock)
    }

    fn cleanup(td: &std::path::Path, sock: &std::path::Path) {
        let sd = state_dir(sock);
        if sd != td {
            let _ = std::fs::remove_dir_all(&sd);
        }
        let _ = std::fs::remove_dir_all(td);
    }

    fn item(rid: &str, kind: &str, status: &str, created_at: f64) -> FeedItem {
        // created_at 은 JSON 으로 표현할 수 없는 값(NaN·±inf)도 속성 검사에 넣으므로 필드에 직접 쓴다.
        let mut it: FeedItem = serde_json::from_value(json!({
            "request_id": rid, "kind": kind, "title": format!("t-{rid}"), "body": "b",
            "surface_id": 7, "status": status, "decision": null,
            "created_at": 0.0, "resolved_at": null
        }))
        .expect("FeedItem");
        it.created_at = created_at;
        it
    }

    fn find<'a>(items: &'a [FeedItem], rid: &str) -> &'a FeedItem {
        items.iter().find(|i| i.request_id == rid).unwrap_or_else(|| panic!("항목 소실: {rid}"))
    }

    /// RC4-a/c/e: 데몬 발행 화면 감지 항목(approval·first_run_gate)은 재시작 뒤 옛 surface 를 가리키는
    /// 고아다 → 서빙 전 stale-restart 로 닫힌다(재시작마다 '승인 방치' 재발화·겹친 번호 큐 차단 제거).
    /// 데몬 발행이어도 결정 대기(learn_proposal)는 그대로 둔다.
    #[test]
    fn u10_restart_closes_orphan_daemon_approval_and_gate() {
        let (td, sock) = scratch_sock("orphan");
        {
            let d1 = Daemon::new(sock.clone());
            d1.push_feed_notification("approval", "claude 승인 대기 감지 (surface:7)", "b", Some(7));
            d1.push_feed_notification("permission-notice", "tool menu", "b", Some(7));
            d1.push_feed_notification(crate::governance::GATE_FEED_KIND, "관문 감지 (surface:8)", "b", Some(8));
            d1.push_feed_notification("learn_proposal", "[RSI 학습 추천] 막힘", "b", Some(9));
        }
        let d2 = Daemon::new(sock.clone());
        let items = d2.feed_items.lock().unwrap().clone();
        let by_kind = |k: &str| items.iter().find(|i| i.kind == k).cloned().expect(k);
        for k in ["approval", "permission-notice", crate::governance::GATE_FEED_KIND] {
            let it = by_kind(k);
            assert_eq!(it.status, "resolved", "{k} 고아가 재시작 뒤에도 pending");
            assert_eq!(it.decision.as_deref(), Some(FEED_RESTART_STALE_DECISION), "{k}");
        }
        assert_eq!(by_kind("learn_proposal").status, "pending", "결정 대기(learn_proposal)를 닫았다");
        assert!(items.iter().all(|i| i.decision.as_deref() != Some("allow")), "자동 종결이 allow 를 만들었다");
        drop(d2);
        // 영속: 압축 재기록이 정리 결과를 디스크에 남긴다(3번째 기동도 같은 사실).
        let d3 = Daemon::new(sock.clone());
        let pend: Vec<String> = d3
            .feed_items
            .lock()
            .unwrap()
            .iter()
            .filter(|i| i.status == "pending")
            .map(|i| i.kind.clone())
            .collect();
        assert_eq!(pend, vec!["learn_proposal".to_string()]);
        drop(d3);
        cleanup(&td, &sock);
    }

    /// D4: 정보성 kind(허용목록)만 TTL(24h) 초과 시 expired-notice · 결정성 kind·신선 항목·종결 항목 불변.
    #[test]
    fn u10_restart_expires_only_allowlisted_old_notices() {
        let (td, sock) = scratch_sock("ttl");
        let now = now_epoch();
        let old = now - 2.0 * 86_400.0;
        let lines: Vec<FeedItem> = vec![
            item("r-hm-old", "hook-missing", "pending", old),
            item("r-bf-old", "bootstrap-fail", "pending", old),
            item("r-fp-old", "formation-partial", "pending", old),
            item("r-ceo-old", "ceo-notice", "pending", old),
            item("r-warn-old", "warn", "pending", old),
            item("r-perm-old", "permission", "pending", old),
            item("r-ms-old", "mission-set", "pending", old),
            item("r-cv-old", "cycle-verify", "pending", old),
            item("r-cpr-old", "ceo-promote-request", "pending", old),
            item("r-hm-fresh", "hook-missing", "pending", now - 60.0),
            item("r-hm-done", "hook-missing", "resolved", old),
        ];
        let feed = state_dir(&sock).join("feed.jsonl");
        let body: String = lines
            .iter()
            .map(|i| serde_json::to_string(i).unwrap() + "\n")
            .collect();
        std::fs::write(&feed, body).unwrap();
        let d = Daemon::new(sock.clone());
        let items = d.feed_items.lock().unwrap().clone();
        for rid in ["r-hm-old", "r-bf-old", "r-fp-old", "r-ceo-old", "r-warn-old"] {
            let it = find(&items, rid);
            assert_eq!(it.status, "resolved", "{rid} 가 만료되지 않았다");
            assert_eq!(it.decision.as_deref(), Some(FEED_NOTICE_EXPIRED_DECISION), "{rid}");
        }
        for rid in ["r-perm-old", "r-ms-old", "r-cv-old", "r-cpr-old", "r-hm-fresh"] {
            let it = find(&items, rid);
            assert_eq!(it.status, "pending", "{rid} 를 닫았다(결정성 kind 또는 신선 항목)");
            assert_eq!(it.decision, None, "{rid}");
        }
        let done = find(&items, "r-hm-done");
        assert_eq!((done.status.as_str(), done.decision.as_deref()), ("resolved", None), "종결 항목을 바꿨다");
        drop(d);
        cleanup(&td, &sock);
    }

    /// 손상 줄(찢긴 append·구조가 다른 레코드)이 섞인 feed.jsonl — 패닉 0 · 정상 항목은 정리 · 파싱 불가 줄은
    /// Malformed middle rows survive compaction, and the reconciled record is idempotent.
    #[test]
    fn u10_restart_with_corrupt_lines_preserves_them_and_still_reconciles() {
        let (td, sock) = scratch_sock("corrupt");
        let feed = state_dir(&sock).join("feed.jsonl");
        let good = serde_json::to_string(&item("daemon-5-0", "approval", "pending", now_epoch())).unwrap();
        let torn = r#"{"request_id":"daemon-5-1","kind":"approval","status":"pend"#;
        let alien = r#"{"hello":"world"}"#;
        let bin = "\u{1}garbage \u{FFFD}";
        let original = format!("{torn}\n{good}\n\n{alien}\n{bin}\n");
        std::fs::write(&feed, &original).unwrap();
        let mut first_replay = None;
        for round in 0..2 {
            let d = Daemon::new(sock.clone());
            let items = d.feed_items.lock().unwrap().clone();
            assert_eq!(items.len(), 1, "round {round}");
            assert_eq!(items[0].decision.as_deref(), Some(FEED_RESTART_STALE_DECISION), "round {round}");
            drop(d);
            let disk = std::fs::read_to_string(&feed).unwrap();
            for raw in [torn, alien, bin] {
                assert_eq!(disk.matches(raw).count(), 1, "round {round}: 파싱 불가 줄 보존 실패/중복: {raw:?}");
            }
            assert!(disk.contains("stale-restart"));
            if let Some(first) = &first_replay {
                assert_eq!(&disk, first, "compaction did not settle to the same journal");
            } else {
                first_replay = Some(disk);
            }
        }
        cleanup(&td, &sock);
    }


    #[test]
    fn feed_item_deserializes_python_value_table_corpus() {
        let corpus = include_str!("../../../cysjavis-pack/bin/tests/fixtures/p10-feed-values.jsonl");
        let mut mismatches = Vec::new();
        for fixture in corpus.lines() {
            let (name, wire, expected, expected_id, _): (String, String, bool, Option<String>, String) =
                serde_json::from_str(fixture).expect("value table fixture");
            let result = serde_json::from_str::<FeedItem>(&wire);
            let id = result.as_ref().ok().map(|item| item.request_id.as_str());
            println!(
                "P10_FEED_ITEM {}",
                serde_json::json!([name, result.is_ok(), id])
            );
            if (result.is_ok(), id) != (expected, expected_id.as_deref()) {
                mismatches.push((name, result.err()));
            }
        }
        assert!(mismatches.is_empty(), "{mismatches:?}");
    }

    #[test]
    fn feed_restart_keeps_acknowledged_rows_after_every_tail_cut() {
        let (td, sock) = scratch_sock("tail-cuts");
        let initial = Daemon::new(sock.clone());
        drop(initial);
        let feed = state_dir(&sock).join("feed.jsonl");
        let now = now_epoch();
        let mut answered = item("answered", "permission", "resolved", now);
        answered.decision = Some("allow".into());
        let pending = item("pending", "permission", "pending", now + 1.0);
        let next = item("next", "permission", "pending", now + 3.0);
        let prefix = format!(
            " {}\n{}\n",
            serde_json::to_string(&answered).unwrap(),
            serde_json::to_string(&pending).unwrap()
        );
        let mut counts = Vec::new();
        for body in ["ascii", "한글"] {
            let mut torn = item("torn", "permission", "pending", now + 2.0);
            torn.body = body.into();
            let row = serde_json::to_vec(&torn).unwrap();
            let (mut lost, mut prior_changed, mut fragment_became_row) = (0, 0, 0);
            for cut in 0..=row.len() {
                let daemon = Daemon::new(sock.clone());
                let mut before = prefix.as_bytes().to_vec();
                before.extend_from_slice(&row[..cut]);
                std::fs::write(&feed, &before).unwrap();
                daemon.try_persist_feed_item(&next).expect("append acknowledged");
                let prefix_preserved = std::fs::read(&feed).unwrap().starts_with(&before);
                drop(daemon);
                let restarted = Daemon::new(sock.clone());
                let items = restarted.feed_items.lock().unwrap();
                if !items.iter().any(|i| i.request_id == "next" && i.status == "pending") {
                    lost += 1;
                }
                if !items.iter().any(|i| i.request_id == "answered" && i.status == "resolved"
                    && i.decision.as_deref() == Some("allow"))
                    || !items.iter().any(|i| i.request_id == "pending" && i.status == "pending")
                    || !prefix_preserved
                {
                    prior_changed += 1;
                }
                if items.iter().any(|i| i.request_id == "torn") != (cut == row.len()) {
                    fragment_became_row += 1;
                }
            }
            eprintln!("feed tail {body}: cuts={} next_lost={lost} prior_changed={prior_changed} fragment_mismatch={fragment_became_row}", row.len() + 1);
            counts.push((lost, prior_changed, fragment_became_row));
        }
        cleanup(&td, &sock);
        assert_eq!(counts, [(0, 0, 0), (0, 0, 0)]);
    }

    #[test]
    fn feed_restart_reports_damage_and_preserves_record_bytes() {
        let (td, sock) = scratch_sock("damaged");
        let file = state_dir(&sock).join("feed.jsonl");
        let mut answered = item("answer", "permission", "resolved", 1.0);
        answered.decision = Some("allow".into());
        let pending = item("answer", "permission", "pending", 1.0);
        let next = item("next", "permission", "pending", 2.0);
        let mut original = encode_feed_record(&answered).unwrap();
        original.extend_from_slice(&encode_feed_record(&pending).unwrap());
        original.extend_from_slice(b"\x00garbage\n{\xFF}\n");
        original.extend_from_slice(&encode_feed_record(&next).unwrap());
        original.extend_from_slice(b"{\"incomplete\":\"\xED\x95");
        std::fs::write(&file, &original).unwrap();

        let daemon = Daemon::new(sock.clone());
        let feed = daemon.feed_items.lock().unwrap();
        assert_eq!(feed.len(), 2);
        assert_eq!(find(&feed, "answer").decision.as_deref(), Some("allow"));
        assert_eq!(find(&feed, "next").status, "pending");
        drop(feed);
        drop(daemon);
        let compacted = std::fs::read(&file).unwrap();
        assert!(compacted.starts_with(b"\x00garbage\n{\xFF}\n"));
        assert!(!compacted.windows(b"{\"incomplete\":".len()).any(|w| w == b"{\"incomplete\":"));

        for bytes in [b"".as_slice(), b"{\"incomplete\":".as_slice()] {
            std::fs::write(&file, bytes).unwrap();
            let daemon = Daemon::new(sock.clone());
            assert!(daemon.feed_items.lock().unwrap().is_empty());
            daemon.try_persist_feed_item(&next).unwrap();
            drop(daemon);
            let daemon = Daemon::new(sock.clone());
            assert_eq!(daemon.feed_items.lock().unwrap().len(), 1);
            drop(daemon);

        }
        cleanup(&td, &sock);
    }

    #[test]
    fn feed_restart_replays_rows_on_both_sides_of_100_mib_garbage_line() {
        let (td, sock) = scratch_sock("huge");
        let file = state_dir(&sock).join("feed.jsonl");
        let mut journal = std::fs::File::create(&file).unwrap();
        let old = encode_feed_record(&item("old", "permission", "pending", 1.0)).unwrap();
        journal.write_all(&old).unwrap();
        // Extend with 100 MiB of NUL bytes without allocating a giant fixture in the test.
        let delimiter = old.len() as u64 + 100 * 1024 * 1024;
        journal.set_len(delimiter).unwrap();
        journal.seek(SeekFrom::Start(delimiter)).unwrap();
        journal.write_all(b"\n").unwrap();
        let new = encode_feed_record(&item("new", "permission", "pending", 2.0)).unwrap();
        journal.write_all(&new).unwrap();
        drop(journal);
        let restarted = Daemon::new(sock.clone());
        let feed = restarted.feed_items.lock().unwrap();
        assert_eq!(feed.len(), 2);
        assert_eq!(find(&feed, "old").status, "pending");
        assert_eq!(find(&feed, "new").status, "pending");
        drop(feed);
        drop(restarted);
        assert_eq!(std::fs::metadata(&file).unwrap().len(), delimiter + 1 + new.len() as u64);
        cleanup(&td, &sock);
    }

    #[cfg(unix)]
    #[test]
    fn feed_restart_refuses_fifo() {
        use std::os::unix::ffi::OsStrExt;

        let (td, sock) = scratch_sock("fifo");
        let file = state_dir(&sock).join("feed.jsonl");
        let path = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let daemon = Daemon::new(sock.clone());
        assert!(daemon.feed_items.lock().unwrap().is_empty());
        assert!(daemon.try_persist_feed_item(&item("new", "permission", "pending", 1.0)).is_err());
        drop(daemon);
        cleanup(&td, &sock);
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "spawned by the isolated P10 kill witness"]
    fn feed_kill_witness_child() {
        let root = PathBuf::from(std::env::var_os("P10_FEED_WITNESS_DIR").unwrap());
        assert_eq!(root.parent(), Some(std::path::Path::new("/private/tmp")));
        assert!(root.file_name().unwrap().to_string_lossy().starts_with("p10-kill-"));
        let directory = root.canonicalize().unwrap();
        assert_eq!(root, directory);
        let sock = directory.join("cysd.sock");
        let file = directory.join("feed.jsonl");
        let operation = std::env::var("P10_FEED_WITNESS_OP").unwrap();
        let sample = |id: &str| item(id, "permission", "pending", 1000.0);
        let append = |item: &FeedItem| append_feed_records(&file, [encode_feed_record(item)]);
        if operation == "recover" {
            append(&sample("after-kill")).unwrap();
            let restarted = Daemon::new(sock);
            let feed = restarted.feed_items.lock().unwrap();
            assert_eq!(feed.len(), 2);
            for id in ["acknowledged", "after-kill"] {
                assert_eq!(find(&feed, id).status, "pending");
            }
            return;
        }

        let compaction = operation == "compact-before" || operation == "compact-after";
        append(&sample("acknowledged")).unwrap();
        if compaction {
            // Compaction collapses an earlier snapshot of the same ID.
            let mut terminal = sample("acknowledged");
            terminal.status = "resolved".into();
            append(&terminal).unwrap();
        }
        println!("P10 ACK acknowledged");
        std::io::stdout().flush().unwrap();
        if operation == "between" || operation == "compact-after" {
            if compaction {
                let replay = restore_feed(&file);
                compact_feed(&file, replay.unparsed, &replay.items).unwrap();
            }
            unsafe { libc::raise(libc::SIGSTOP) };
            panic!("controller resumed child without killing it");
        }

        let mut interrupted = sample("interrupted");
        interrupted.body = "한글".repeat(128);
        let original_len = std::fs::metadata(&file).unwrap().len();
        let cutoff = if compaction {
            5
        } else {
            let cut = operation.parse::<u64>().unwrap();
            assert!(cut > 0 && cut < encode_feed_record(&interrupted).unwrap().len() as u64);
            original_len + cut
        };

        extern "C" fn stop_on_file_limit(_: libc::c_int) {
            unsafe {
                // This signal arrives on write_all's retry after an actual partial
                // write hit RLIMIT_FSIZE. Stop inside append until the parent kills us.
                libc::kill(libc::getpid(), libc::SIGSTOP);
                libc::_exit(101);
            }
        }
        unsafe {
            let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
            assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut limit), 0);
            limit.rlim_cur = cutoff as libc::rlim_t;
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &limit), 0);
            let handler = stop_on_file_limit as *const () as libc::sighandler_t;
            assert_ne!(libc::signal(libc::SIGXFSZ, handler), libc::SIG_ERR);
        }
        let result = if compaction {
            let replay = restore_feed(&file);
            compact_feed(&file, replay.unparsed, &replay.items)
        } else {
            append(&interrupted)
        };
        panic!("write returned before SIGKILL: {result:?}");
    }

    /// 순수부 계약 — 결정 테이블 + 멱등 + TTL 0 = 끔.
    #[test]
    fn u10_reconcile_decision_table() {
        let now = 1_900_000_000.0;
        let old = now - 90_000.0;
        let mut v = vec![
            item("daemon-1-0", "approval", "pending", now),
            item("daemon-1-1", crate::governance::GATE_FEED_KIND, "pending", now),
            item("client-approval", "approval", "pending", old), // 클라이언트 발행 approval 은 대상 아님
            item("daemon-1-2", "learn_proposal", "pending", old),
            item("daemon-1-3", "warn", "pending", old),
            item("r-f", "formation", "pending", old),
            item("r-fx", "formationX", "pending", old), // 접두 규칙은 'formation-' 뿐
            item("r-future", "hook-missing", "pending", now + 99_999.0), // 시계 역행 = 만료 아님
        ];
        let rep = reconcile_restored_feed(&mut v, now, FEED_NOTICE_TTL_DEFAULT_SECS);
        let dec = |rid: &str| find(&v, rid).decision.clone();
        assert_eq!(dec("daemon-1-0").as_deref(), Some(FEED_RESTART_STALE_DECISION));
        assert_eq!(dec("daemon-1-1").as_deref(), Some(FEED_RESTART_STALE_DECISION));
        assert_eq!(dec("client-approval"), None);
        assert_eq!(dec("daemon-1-2"), None);
        assert_eq!(dec("daemon-1-3").as_deref(), Some(FEED_NOTICE_EXPIRED_DECISION));
        assert_eq!(dec("r-f").as_deref(), Some(FEED_NOTICE_EXPIRED_DECISION));
        assert_eq!(dec("r-fx"), None);
        assert_eq!(dec("r-future"), None);
        assert_eq!(rep, RestoredFeedReconcile { stale_restart: 2, expired_notice: 2 });
        assert!(v.iter().filter(|i| i.decision.is_some()).all(|i| i.status == "resolved" && i.resolved_at == Some(now)));
        // 멱등: 두 번째 적용은 아무것도 바꾸지 않는다.
        let snap = serde_json::to_string(&v).unwrap();
        assert_eq!(reconcile_restored_feed(&mut v, now, FEED_NOTICE_TTL_DEFAULT_SECS), RestoredFeedReconcile::default());
        assert_eq!(serde_json::to_string(&v).unwrap(), snap);
        // TTL 0 = 만료 끔(재시작 고아 정리는 유지).
        let mut w = vec![item("r-hm", "hook-missing", "pending", 0.0), item("daemon-9-9", "approval", "pending", 0.0)];
        let rep0 = reconcile_restored_feed(&mut w, now, 0);
        assert_eq!(rep0, RestoredFeedReconcile { stale_restart: 1, expired_notice: 0 });
        assert_eq!(w[0].status, "pending");
    }

    #[test]
    fn u10_notice_kind_allowlist_and_ttl_env() {
        for k in ["hook-missing", "bootstrap-fail", "warn", "error", "formation", "ceo-notice",
                  "formation-complete", "formation-partial", "formation-pending", "formation-failed"] {
            assert!(is_notice_feed_kind(k), "{k}");
        }
        for k in ["permission", "approval", "first_run_gate", "cycle-verify", "learn_proposal",
                  "mission-set", "ceo-promote-request", "question", "", "formationX", "Hook-Missing"] {
            assert!(!is_notice_feed_kind(k), "{k}");
        }
        assert_eq!(feed_notice_ttl_from(None), 86_400);
        assert_eq!(feed_notice_ttl_from(Some("0")), 0);
        assert_eq!(feed_notice_ttl_from(Some(" 3600 ")), 3600);
        assert_eq!(feed_notice_ttl_from(Some("abc")), 86_400);
        assert_eq!(feed_notice_ttl_from(Some("-5")), 86_400);
    }

    /// ★속성 검사(오너 지시: 어떤 입력에도 패닉 없음) — 결정론 의사난수(xorshift64*)로 20,000 벡터.
    /// 불변식: ①패닉 0 ②길이·순서 보존 ③pending 이 아니던 항목 불변 ④바뀐 항목은 resolved + 두 정리 결정 중
    /// 하나 ⑤allow 산출 0 ⑥집계 = 바뀐 수 ⑦멱등.
    #[test]
    fn u10_reconcile_property_never_panics_never_allows() {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                let mut x = self.0;
                x ^= x >> 12;
                x ^= x << 25;
                x ^= x >> 27;
                self.0 = x;
                x.wrapping_mul(0x2545_F491_4F6C_DD1D)
            }
            fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
                &xs[(self.next() % xs.len() as u64) as usize]
            }
        }
        let kinds = [
            "approval", "first_run_gate", "hook-missing", "bootstrap-fail", "warn", "error",
            "formation", "formation-", "formation-failed", "ceo-notice", "permission", "cycle-verify",
            "learn_proposal", "mission-set", "", "승인", "APPROVAL", "formation\u{0}", "hook-missing ",
        ];
        let statuses = ["pending", "resolved", "timeout", "", "PENDING", "pending ", "대기"];
        let rids = ["daemon-", "daemon-1-2", "daemon-\u{FFFF}", "d", "", "req-1", "DAEMON-1", "daemon"];
        let floats = [
            0.0, -0.0, 1.0, -1.0, 1.7e9, 1.9e9, 1e300, -1e300, f64::MAX, f64::MIN, f64::MIN_POSITIVE,
            f64::EPSILON, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 86_400.0, 86_401.0,
        ];
        let ttls = [0u64, 1, 60, 86_400, u64::MAX, u64::MAX / 2];
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..20_000 {
            let n = (rng.next() % 12) as usize;
            let mut v: Vec<FeedItem> = (0..n)
                .map(|i| {
                    let mut it = item(rng.pick(&rids), rng.pick(&kinds), rng.pick(&statuses), *rng.pick(&floats));
                    it.request_id = format!("{}{i}", it.request_id);
                    if rng.next() % 3 == 0 {
                        it.decision = Some((*rng.pick(&["allow", "deny", "x"])).to_string());
                    }
                    it
                })
                .collect();
            let now = *rng.pick(&floats);
            let ttl = *rng.pick(&ttls);
            let before: Vec<(String, String, Option<String>, String)> = v
                .iter()
                .map(|i| (i.request_id.clone(), i.status.clone(), i.decision.clone(), format!("{i:?}")))
                .collect();
            let rep = reconcile_restored_feed(&mut v, now, ttl);
            assert_eq!(v.len(), before.len(), "길이 변경");
            let mut changed = 0usize;
            for (it, (rid, st, dec, dbg)) in v.iter().zip(before.iter()) {
                assert_eq!(&it.request_id, rid, "순서·식별자 변경");
                if st != "pending" {
                    assert_eq!(&format!("{it:?}"), dbg, "pending 이 아닌 항목을 바꿨다");
                    continue;
                }
                if it.decision != *dec || it.status != *st {
                    changed += 1;
                    assert_eq!(it.status, "resolved");
                    let d = it.decision.as_deref().unwrap_or("");
                    assert!(
                        d == FEED_RESTART_STALE_DECISION || d == FEED_NOTICE_EXPIRED_DECISION,
                        "허용되지 않은 자동 결정: {d}"
                    );
                }
                assert!(
                    it.decision.as_deref() != Some("allow") || dec.as_deref() == Some("allow"),
                    "자동 정리가 allow 를 만들었다"
                );
            }
            assert_eq!(rep.stale_restart + rep.expired_notice, changed, "집계 불일치");
            let snap = format!("{v:?}");
            assert_eq!(reconcile_restored_feed(&mut v, now, ttl), RestoredFeedReconcile::default(), "멱등 위반");
            assert_eq!(format!("{v:?}"), snap, "멱등 위반(내용)");
        }
    }
}

/// ★(R2F-DM · 성찰 2회차 A4 M1 · A5 M1) 윈도우 데몬 검체 격리 — `state_dir` 의 **시험 빌드 전용** 윈도우 분기.
///
/// 배경: 윈도우의 `state_dir` 는 소켓 경로의 **마지막 성분**만 슬러그로 삼아 `%LOCALAPPDATA%\cys\<슬러그>` 를 만든다. 검체는 임시 폴더마다 같은 파일 이름(`cysd.sock` · `cys.sock`)을 쓰므로
/// 윈도우에서는 모든 검체가 `…\cys\cysdsock` 한 곳을 나눠 써서 서로를 오염시켰다(진단 잡 `37188821194` — 1680 통과 · 196 실패 가운데 다수). 제품 동작은 바꾸지 않는다: 시험 빌드에서
/// 소켓이 **파일 시스템 경로**일 때만 유닉스처럼 그 부모 폴더를 쓴다. 맥에서는 `cfg(windows)` 분기가 컴파일되지 않으므로 판정을 순수 함수 둘([`is_pipe_name_path`] · [`fs_socket_state_dir`])로 빼
/// 맥에서도 재고, 제품 갈래는 **원문 핀**으로 한 글자도 안 바뀌었음을 고정한다.
#[cfg(test)]
mod r2f_dm_state_dir_tests {
    use super::*;
    use std::path::Path;

    /// 윈도우 갈래의 **제품 식**(시험 분기를 뺀 나머지) — v0.14.43 성찰 1회차 수정판(`bd0a0ca3`)의 원문 그대로다.
    const WINDOWS_PRODUCT_BODY: &str = "        let base = std::env::var(\"LOCALAPPDATA\").unwrap_or_else(|_| \".\".into());\n        let root = PathBuf::from(base).join(\"cys\");\n        let slug = pipe_slug(socket_path);\n        if slug.is_empty() || slug == \"cys\" {\n            root // 기본 데몬 — 기존 경로 유지(호환)\n        } else {\n            root.join(slug) // 부서 데몬 — 슬러그별 격리 디렉토리\n        }\n    }\n";
    /// 윈도우 아닌 갈래의 식 — 원문 그대로.
    const UNIX_PRODUCT_BODY: &str = "        socket_path\n            .parent()\n            .map(|p| p.to_path_buf())\n            .unwrap_or_else(|| PathBuf::from(\".\"))\n    }";
    /// 시험 분기 한 덩이의 머리 주석 첫 줄과 끝 줄(원문에서 이 구간만 걷어 내면 제품 식이 남는다).
    const TEST_BRANCH_HEAD: &str = "        // ★(R2F-DM · 시험 빌드 전용)";
    const TEST_BRANCH_STMT: &str = "        #[cfg(test)]\n        if let Some(dir) = fs_socket_state_dir(socket_path) {\n            return dir;\n        }\n";

    /// `state_dir` 함수 원문(문서 주석 제외 · `pub fn state_dir(` 부터 첫 `\n}\n` 앞까지). 바늘은 조각으로 이어 이 파일의 이 줄이 자기 자신에 걸리지 않게 한다.
    fn state_dir_src() -> &'static str {
        let src = include_str!("state.rs");
        let head = concat!("pub fn state_", "dir(socket_path: &std::path::Path) -> PathBuf {");
        let i = src.find(head).expect("state_dir 본문 소실");
        let rest = &src[i..];
        &rest[..rest.find("\n}\n").expect("state_dir 끝")]
    }

    /// 두 갈래로 가른다 — (함수 머리 ~ `#[cfg(windows)]` 블록 안, `#[cfg(not(windows))]` 블록 안).
    fn split_branches(f: &str) -> (&str, &str) {
        let (win, unix) = f.split_once("    #[cfg(not(windows))]\n    {\n").expect("cfg(not(windows)) 갈래 소실");
        let win_body = win.split_once("    #[cfg(windows)]\n    {\n").expect("cfg(windows) 갈래 소실").1;
        (win_body, unix)
    }

    /// [순수] 파이프 이름 판정 진리표 — 파이프(구분자 `/`·`\` 무관 · 대소문자 무관 · 장치/서버 이름 무관)와 파일 시스템 경로를 가른다.
    /// 이 표는 어느 OS 에서든 같은 값이어야 한다(문자열만 본다) — 맥 레인이 윈도우 경로 모양의 판정을 잡는다.
    #[test]
    fn r2f_dm_is_pipe_name_path_truth_table() {
        for p in [
            r"\\.\pipe\cys",
            r"\\.\pipe\cys-dept-3",
            r"\\.\pipe\cys-dept-dept-3",
            r"\\.\PIPE\cys",
            r"//./pipe/cys",
            r"\\?\pipe\cys",
            r"\\server\pipe\cys",
            r"\\.\pipe\a\b",
            r"\\.\pipe",
        ] {
            assert!(is_pipe_name_path(Path::new(p)), "파이프 이름이어야 한다: {p}");
        }
        for p in [
            r"C:\Users\runner\AppData\Local\Temp\cys-x\cysd.sock",
            r"C:/Users/x/cysd.sock",
            r"\\?\C:\Users\x\cysd.sock",
            r"\\server\share\pipe\cysd.sock",
            r"\\.\pip\cys",
            r"\pipe\cys",
            "/tmp/x/cysd.sock",
            "/tmp/pipe/cysd.sock",
            "cysd.sock",
            r"\\",
            r"\\.",
            "",
        ] {
            assert!(!is_pipe_name_path(Path::new(p)), "파일 시스템 경로여야 한다: {p}");
        }
        // 제품이 실제로 만드는 이름(lib.rs `default_socket_path`·`dept_socket_path` 의 윈도우 갈래)은 모두 파이프다.
        for name in ["", "dept-3", "future"] {
            let p = if name.is_empty() { r"\\.\pipe\cys".to_string() } else { format!(r"\\.\pipe\cys-dept-{name}") };
            assert!(is_pipe_name_path(Path::new(&p)), "{p}");
        }
    }

    /// [순수] 윈도우 시험 분기가 내는 폴더 — 파일 시스템 경로는 **유닉스 `state_dir` 와 같은 폴더**(그 부모)이고, 같은 파일 이름이라도 부모가 다르면 서로 다른 폴더다(슬러그 식의 결함이 없다).
    /// 파이프 이름은 `None` — 제품 식으로 내려가 슬러그 폴더가 된다. 맥에서 `state_dir` 는 이 분기를 타지 않으므로 두 값이 같다는 것이 곧 "윈도우 시험 빌드도 유닉스와 같다"는 증거다.
    #[test]
    fn r2f_dm_fs_socket_state_dir_is_the_parent_and_pipes_fall_through() {
        let a = Path::new("/tmp/cys-r2f-a/cysd.sock");
        let b = Path::new("/tmp/cys-r2f-b/cysd.sock");
        assert_eq!(fs_socket_state_dir(a), Some(PathBuf::from("/tmp/cys-r2f-a")));
        assert_eq!(fs_socket_state_dir(b), Some(PathBuf::from("/tmp/cys-r2f-b")));
        assert_ne!(fs_socket_state_dir(a), fs_socket_state_dir(b), "같은 파일 이름 `cysd.sock` 이어도 부모가 다르면 상태 폴더가 달라야 한다(윈도우 슬러그 식은 둘을 같은 폴더로 접었다)");
        // 윈도우 시험 빌드의 판정 == 유닉스 제품 식(이 호스트의 `state_dir`) — 같은 입력에 같은 폴더.
        #[cfg(not(windows))]
        for p in [a, b, Path::new("cysd.sock"), Path::new("/cysd.sock"), Path::new("rel/dir/cys.sock")] {
            assert_eq!(fs_socket_state_dir(p), Some(state_dir(p)), "{}", p.display());
        }
        // 부모가 없는 경로(빈 경로)는 `.` — 유닉스 식의 `unwrap_or_else(|| ".")` 와 같다.
        assert!(Path::new("").parent().is_none(), "전제: 빈 경로는 부모가 없다");
        assert_eq!(fs_socket_state_dir(Path::new("")), Some(PathBuf::from(".")));
        // 파이프 이름은 내려간다 — 시험 빌드도 파이프에는 제품 식(`%LOCALAPPDATA%\cys[\<슬러그>]`)을 쓴다.
        for p in [r"\\.\pipe\cys", r"\\.\pipe\cys-dept-1", r"//./pipe/cys-dept-2"] {
            assert_eq!(fs_socket_state_dir(Path::new(p)), None, "{p}");
        }
        // 슬러그 결함의 재현: 마지막 성분만 보는 `pipe_slug` 는 두 FS 소켓에 같은 값을 낸다 — 그래서 시험 분기가 필요했다.
        assert_eq!(pipe_slug(a), pipe_slug(b));
        assert_eq!(pipe_slug(a), "cysdsock");
    }

    /// [소스 핀] **제품 동작 불변** — ① `cfg(windows)` 갈래의 제품 식(시험 분기를 걷은 나머지)이 성찰 1회차 수정판의 원문과 바이트 같다 ② `cfg(not(windows))` 갈래는 원문 그대로이고 시험 분기가 없다
    /// ③ `#[cfg(test)]` 는 이 함수 안에 **정확히 한 곳**이고 `cfg(windows)` 갈래 안에만 있다 ④ 그 분기는 순수 함수 하나를 부른다. 제품 식을 건드리거나 시험 분기를 유닉스 갈래·함수 밖으로 옮기면 적색이다.
    #[test]
    fn r2f_dm_state_dir_product_branches_are_byte_identical_and_test_branch_lives_only_in_windows() {
        let f = state_dir_src();
        let (win, unix) = split_branches(f);
        assert_eq!(f.matches("#[cfg(test)]").count(), 1, "state_dir 안의 `#[cfg(test)]` 는 정확히 한 곳(윈도우 갈래의 시험 분기)이어야 한다");
        assert!(win.contains(TEST_BRANCH_STMT), "윈도우 갈래에 시험 분기(순수 함수 호출)가 없다 — 있어야 윈도우 시험 검체가 한 상태 폴더를 나눠 쓰지 않는다");
        assert!(!unix.contains("cfg(test)") && !unix.contains("fs_socket_state_dir") && !unix.contains("is_pipe_name_path"), "시험 분기가 윈도우 아닌 갈래에 있다");
        let t0 = win.find(TEST_BRANCH_HEAD).expect("시험 분기 머리 주석");
        let t1 = win.find(TEST_BRANCH_STMT).expect("시험 분기 문장") + TEST_BRANCH_STMT.len();
        assert!(t0 < t1, "시험 분기: 머리 주석이 문장보다 앞이어야 한다");
        let product_windows = format!("{}{}", &win[..t0], &win[t1..]);
        assert_eq!(product_windows, WINDOWS_PRODUCT_BODY, "윈도우 갈래의 제품 식이 바뀌었다(시험 분기를 걷어도 원문과 달라야 안 된다)");
        assert_eq!(unix, UNIX_PRODUCT_BODY, "윈도우 아닌 갈래의 식이 바뀌었다");
        // 시험 분기가 소비하는 두 함수는 시험 빌드에서만 존재한다(제품 빌드에 새 코드가 없다).
        let src = include_str!("state.rs");
        for head in [concat!("pub(crate) fn is_pipe_name", "_path("), concat!("pub(crate) fn fs_socket_state", "_dir(")] {
            let i = src.find(head).unwrap_or_else(|| panic!("{head} 소실"));
            assert!(src[..i].trim_end().ends_with("#[cfg(test)]"), "{head} 는 `#[cfg(test)]` 여야 한다 — 제품 빌드에 새 함수가 생기면 안 된다");
        }
    }
}

/// ★(R2F-DM 2차 · 성찰 2회차) 윈도우 재측정 잔여 15건 — 제품 수정 둘(B1 벽시계 해상도 [`epoch_secs_us`] · B2 인계 표식의 동일성 [`InjectTrack::note_handoff`])과
/// 검체 도우미 둘(끝정리 [`test_rm_rf`] · 조용한 관측 창 [`test_until_no_pty_output`])의 검체. 윈도우 시계·눈금은 맥에서 결정론 격자·이음매로 모사한다.
#[cfg(test)]
mod r2f_dm2_tests {
    use super::*;
    use std::time::Duration;

    /// 결정론 시각 격자 — 고정 시작(2026-10-04 근방) · 고정 보폭(7,919,113 칸) · 칸 크기 `unit_ns`(100 = 윈도우 `SystemTime` · 1 = 리눅스 `clock_gettime` · 1000 = 맥).
    /// 승인 검체(`approval::tests::r2f_grid_epoch`)와 같은 격자를 `Duration` 으로 돌려준다(이쪽 함수의 입력이 `Duration` 이다).
    fn grid(unit_ns: u64, i: u64) -> Duration {
        let total_ns: u128 = 1_791_102_000u128 * 1_000_000_000 + (i as u128) * 7_919_113u128 * (unit_ns as u128);
        Duration::new((total_ns / 1_000_000_000) as u64, (total_ns % 1_000_000_000) as u32)
    }

    /// `x` 를 JSON 으로 쓰고 읽는다 — 데몬이 실제로 타는 두 판독 길(`from_str::<f64>` · `from_str::<Value>` → `as_f64`)과 쓴 문자열.
    fn json_roundtrip(x: f64) -> (f64, f64, String) {
        let text = serde_json::to_string(&x).expect("직렬화");
        let via_f64: f64 = serde_json::from_str(&text).expect("f64 판독");
        let via_value = serde_json::from_str::<Value>(&text).expect("Value 판독").as_f64().expect("수치");
        (via_f64, via_value, text)
    }

    /// 두 길 가운데 하나라도 `to_bits()` 까지 같지 않으면 참.
    fn lossy(x: f64) -> bool {
        let (a, b, _) = json_roundtrip(x);
        a.to_bits() != x.to_bits() || b.to_bits() != x.to_bits()
    }

    /// ① [순수 · 진리표] 100ns(윈도우)·1ns(리눅스) 입력은 마이크로초로 **내려가고**(소수 6자리 이하 · 입력보다 크지 않다), 마이크로초 눈금의 입력(맥)은 `as_secs_f64()` 와 비트까지 같다.
    /// 첫 두 값은 윈도우 러너 원문(진단 잡 37201047193)의 그 시각이다 — `queue_seq_seeds_…`(#14)의 `1791116826.7416139` · `wp5_r2_expired_notice_…`(#4)의 `1791116349.2647007`.
    #[test]
    fn r2f_dm2_epoch_secs_us_truth_table() {
        let us = |secs: u64, nanos: u32| epoch_secs_us(Duration::new(secs, nanos));
        assert_eq!(us(1_791_116_826, 741_613_900).to_bits(), 1791116826.741613_f64.to_bits(), "#14 의 원시 시각(100ns 눈금)");
        assert_eq!(us(1_791_116_349, 264_700_700).to_bits(), 1791116349.2647_f64.to_bits(), "#4 의 원시 시각(100ns 눈금)");
        // 1ns 입력 — **내림**이다(반올림이면 …614 가 되어 입력보다 큰 시각이 생긴다).
        assert_eq!(us(1_791_116_826, 741_613_999).to_bits(), 1791116826.741613_f64.to_bits());
        assert_eq!(us(1_791_116_826, 741_613_001).to_bits(), 1791116826.741613_f64.to_bits());
        // 마이크로초 아래만 다른 입력은 같은 값이고, 다음 마이크로초는 더 큰 값이다.
        assert_eq!(us(1_791_116_826, 741_613_000).to_bits(), us(1_791_116_826, 741_613_999).to_bits());
        assert!(us(1_791_116_826, 741_614_000) > us(1_791_116_826, 741_613_999));
        assert_eq!(us(0, 0).to_bits(), 0.0f64.to_bits());
        assert_eq!(us(0, 999).to_bits(), 0.0f64.to_bits());
        // 마이크로초 눈금의 입력(맥의 시계)은 그대로다 — 종전 식(`as_secs_f64()`)과 비트까지 같다.
        for (s, n) in [(1_791_116_826u64, 741_613_000u32), (1_791_116_826, 0), (1_791_116_826, 999_999_000), (1_791_116_826, 1_000), (1, 500_000_000), (0, 0)] {
            let d = Duration::new(s, n);
            assert_eq!(epoch_secs_us(d).to_bits(), d.as_secs_f64().to_bits(), "{s}.{n:09}: 마이크로초 눈금의 입력이 바뀌었다");
        }
        // 소수 6자리 이하 · 입력보다 크지 않다 · 값은 정확히 '마이크로초 내림'이다.
        for (s, n) in [
            (1_791_116_826u64, 741_613_900u32),
            (1_791_116_349, 264_700_700),
            (1_791_116_826, 741_613_999),
            (1_791_116_826, 999_999_999),
            (1_791_116_826, 1),
            (1_791_116_826, 99),
        ] {
            let d = Duration::new(s, n);
            let v = epoch_secs_us(d);
            let text = format!("{v}");
            let frac = text.split_once('.').map_or(0, |(_, f)| f.len());
            assert!(frac <= 6, "{s}.{n:09} → {text}: 소수 {frac}자리(기대 ≤ 6)");
            assert!(v <= d.as_secs_f64(), "{s}.{n:09} → {text}: 입력보다 크다(미래 시각)");
            assert_eq!((v * 1e6).round() as u128, d.as_micros(), "{s}.{n:09} → {text}: 마이크로초 내림값이 아니다");
        }
    }

    /// ② 100ns 격자·1ns 격자 각 20,000 값 — [`epoch_secs_us`] 의 값은 **두 판독 길 모두 비트까지 정확히** 돌아온다(불일치 0) · 유효숫자 16자리 이하 · 입력보다 크지 않다 · 정확히 마이크로초 내림.
    /// 그 값에 정수 초를 더하고 뺀 파생 시각(큐 항목의 `지금 − 60` · TTL 합)도 같다(#4 가 재는 값). 맥 격자(1µs) 20,000 값은 종전 식과 비트까지 같다(맥은 값 불변).
    /// 공허 방지: 같은 격자의 **원시** 값(`as_secs_f64()`)은 기본 파서에서 1,000건 이상 어긋난다 — 함수가 항등(원시 값 그대로)이면 아래 단언이 붉다.
    #[test]
    fn r2f_dm2_epoch_secs_us_survives_the_default_json_parser_on_the_100ns_and_1ns_grids() {
        for (label, unit) in [("100ns(윈도우 시계)", 100u64), ("1ns(리눅스 시계)", 1u64)] {
            let (mut raw_lossy, mut us_lossy, mut derived_lossy, mut future, mut not_floor) = (0u32, 0u32, 0u32, 0u32, 0u32);
            let (mut max_digits, mut max_shift) = (0usize, 0f64);
            let mut first_bad: Option<Duration> = None;
            for i in 0..20_000u64 {
                let d = grid(unit, i);
                let raw = d.as_secs_f64();
                if lossy(raw) {
                    raw_lossy += 1;
                }
                let v = epoch_secs_us(d);
                if lossy(v) {
                    us_lossy += 1;
                    first_bad.get_or_insert(d);
                }
                if v > raw {
                    future += 1;
                }
                if (v * 1e6).round() as u128 != d.as_micros() {
                    not_floor += 1;
                }
                max_shift = max_shift.max(raw - v);
                let (_, _, text) = json_roundtrip(v);
                max_digits = max_digits.max(text.bytes().filter(u8::is_ascii_digit).count());
                for off in [-60.0, 1.0, 60.0, 3_600.0] {
                    if lossy(v + off) {
                        derived_lossy += 1;
                        first_bad.get_or_insert(d);
                    }
                }
            }
            assert!(
                raw_lossy >= 1_000,
                "{label}: 원시 값이 기본 파서에서 {raw_lossy}/20000 건만 어긋난다 — 이 검체의 전제가 사라졌다(`serde_json` 의 `float_roundtrip` 이 켜졌나? 0.14.43 K1 검체도 함께 점검하라)"
            );
            assert_eq!(
                (us_lossy, derived_lossy, future, not_floor),
                (0, 0, 0, 0),
                "{label}: 마이크로초 시각이 JSON 왕복에서 바뀌었거나(지금 {us_lossy}건 · 정수 초 파생 {derived_lossy}건) 입력보다 크거나({future}건) 내림값이 아니다({not_floor}건) · 첫 불일치 입력 {first_bad:?}"
            );
            assert!(max_digits <= 16, "{label}: 값의 유효숫자가 {max_digits}자리다(기대 ≤ 16)");
            // 정확 산술이면 < 1µs 지만 두 값이 각각 가장 가까운 `f64`(칸 약 2.4e-7 초)로 가므로 차는 1µs + 한 칸까지 간다.
            assert!(max_shift < 1.25e-6, "{label}: 내림이 값을 {max_shift:e} 초 옮겼다(기대 < 1µs + f64 한 칸)");
        }
        for i in 0..20_000u64 {
            let d = grid(1_000, i);
            assert_eq!(epoch_secs_us(d).to_bits(), d.as_secs_f64().to_bits(), "1µs(맥 시계) 격자 i={i}: 값이 종전 식과 다르다 — 맥에서 시각이 바뀐다");
        }
    }

    /// 함수 원문 — `head` 부터 첫 `\n}\n` 앞까지(문서 주석 제외).
    fn fn_src<'a>(src: &'a str, head: &str) -> &'a str {
        let i = src.find(head).unwrap_or_else(|| panic!("`{head}` 소실"));
        let rest = &src[i..];
        &rest[..rest.find("\n}\n").unwrap_or_else(|| panic!("`{head}` 의 끝을 찾지 못했다"))]
    }

    /// ③ [소스 핀] 데몬의 두 `now_epoch`(state · events) 본문이 벽시계를 [`epoch_secs_us`] 로 읽는다 — 원시 `as_secs_f64()` 로 되돌리면 붉다(맥의 시계는 1µs 라 동작 검체로는 그 회귀가 보이지 않는다).
    /// 그 함수의 식(마이크로초 정수 ÷ 10^6 한 번)과, 데몬 소스 전체에서 `now_epoch` 정의가 이 둘뿐임(세 번째 사본이 원시 시계를 들고 생기지 않는다)도 함께 박는다. 바늘은 조각으로 이어 이 줄이 자기 자신에 걸리지 않게 한다.
    #[test]
    fn r2f_dm2_both_now_epoch_bodies_read_the_clock_through_epoch_secs_us_source_pin() {
        let st = include_str!("state.rs");
        let ev = include_str!("events.rs");
        let bodies = [
            ("state", fn_src(st, concat!("\npub fn now_", "epoch() -> f64 {")), concat!(".map(epoch_secs", "_us)")),
            ("events", fn_src(ev, concat!("\nfn now_", "epoch() -> f64 {")), concat!(".map(crate::state::epoch_secs", "_us)")),
        ];
        for (name, body, call) in bodies {
            assert!(
                body.contains("std::time::SystemTime::now()") && body.contains(".duration_since(std::time::UNIX_EPOCH)"),
                "{name}::now_epoch 가 벽시계(`SystemTime::now()` − `UNIX_EPOCH`)를 읽지 않는다:\n{body}"
            );
            assert!(body.contains(call), "{name}::now_epoch 가 `epoch_secs_us` 로 초를 만들지 않는다 — 윈도우·리눅스 시각이 다시 17자리가 된다:\n{body}");
            assert!(!body.contains(concat!("as_secs", "_f64")), "{name}::now_epoch 가 원시 `as_secs_f64()` 를 쓴다 — 윈도우·리눅스 시각이 다시 17자리가 된다:\n{body}");
        }
        let f = fn_src(st, concat!("\npub(crate) fn epoch_secs", "_us(d: std::time::Duration) -> f64 {"));
        assert!(f.contains(concat!("d.as_micros() as f64 ", "/ 1e6")), "`epoch_secs_us` 의 식이 바뀌었다(마이크로초 정수를 10^6 으로 한 번 나눈다):\n{f}");
        // 데몬 소스 전체(디렉터리 스캔 · 주석 줄 제외)에서 `now_epoch` 정의는 state·events 한 곳씩뿐이다.
        let needle = concat!("fn now_", "epoch(");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/cysd");
        let mut defs: Vec<(String, usize)> = Vec::new();
        let mut scanned = 0usize;
        for e in std::fs::read_dir(&dir).expect("cysd 소스 디렉터리") {
            let file = e.expect("항목").file_name().to_string_lossy().to_string();
            if !file.ends_with(".rs") {
                continue;
            }
            scanned += 1;
            let text = std::fs::read_to_string(dir.join(&file)).expect("소스 읽기");
            let n: usize = text.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| l.matches(needle).count()).sum();
            if n > 0 {
                defs.push((file, n));
            }
        }
        defs.sort();
        assert!(scanned >= 20, "데몬 소스 스캔이 공허하다({scanned}개)");
        assert_eq!(
            defs,
            vec![("events.rs".to_string(), 1), ("state.rs".to_string(), 1)],
            "데몬의 `now_epoch` 정의처가 바뀌었다 — 새 사본은 `epoch_secs_us` 를 쓰고 이 핀의 목록에 넣어라"
        );
    }

    /// ★(B2) 인계 표식의 동일성은 **순번**이다 — 같은 `Instant` 를 받은 두 표식을 가른다(윈도우 `Instant` 는 100ns 눈금이라 연달아 찍은 두 표식이 같은 값을 받을 수 있다 ·
    /// 윈도우 러너 실측: 진단 잡 37201047193 의 `inject_track_handoff_pending_until_an_arm_ends` ④ "뒤 인계의 표식을 앞 인계의 되돌림이 지웠다"). 같은 시각을 두 번 넣어 결정론으로 재현한다.
    /// 시간 판정(`handoff_pending` 의 경과 · 끝난 arm 과의 선후)은 종전대로 넘긴 시각만 본다.
    #[test]
    fn r2f_dm2_handoff_marks_with_the_same_instant_are_told_apart_by_sequence() {
        let t = Instant::now();
        // ① 같은 시각의 두 표식 — 앞 인계의 되돌림은 뒤 인계의 표식을 지우지 않는다.
        let track = InjectTrack::default();
        let stale = track.note_handoff_at(t);
        let newer = track.note_handoff_at(t);
        track.undo_handoff(stale);
        assert!(track.handoff_pending().is_some(), "같은 시각을 받은 뒤 인계의 표식을 앞 인계의 되돌림이 지웠다(동일성을 시각 값으로 가렸다)");
        // ② 뒤 인계를 되돌리면 그 앞의 표식(stale — 아직 어떤 arm 도 끝나지 않았다)으로 돌아간다 — 종전 계약 그대로.
        track.undo_handoff(newer);
        assert!(track.handoff_pending().is_some(), "뒤 인계를 되돌렸는데 앞 인계의 표식이 복원되지 않았다");
        // ③ 그 표식도 되돌리면 빈 좌석이다.
        track.undo_handoff(stale);
        assert!(track.handoff_pending().is_none(), "남은 표식을 되돌렸는데 대기가 남았다");
        // ④ 순번은 다시 쓰이지 않는다 — 되돌린 표식의 증표를 한 번 더 내밀어도(같은 시각의) 새 표식을 지우지 못한다.
        let track = InjectTrack::default();
        let first = track.note_handoff_at(t);
        track.undo_handoff(first);
        let _second = track.note_handoff_at(t);
        track.undo_handoff(first);
        assert!(track.handoff_pending().is_some(), "이미 되돌린 표식의 증표가 같은 시각의 새 표식을 지웠다(순번이 재사용됐다)");
        // ⑤ 시간 판정은 종전대로 넘긴 시각만 본다: 끝난 arm 이 인계보다 뒤이거나 같으면 대기가 아니고, 그 뒤 시각의 인계는 다시 대기다.
        let track = InjectTrack::default();
        let _m = track.note_handoff_at(t);
        track.end();
        assert!(track.handoff_pending().is_none(), "arm 이 끝났는데(done_at ≥ handed_at) 인계 대기가 남았다");
        let _later = track.note_handoff_at(Instant::now() + Duration::from_secs(1));
        assert!(track.handoff_pending().is_some(), "끝난 arm 보다 뒤 시각의 인계가 대기로 보이지 않는다");
        // ⑥ 경과는 넘긴 시각부터다(과거 시각으로 넘긴 표식 — 부팅 직후라 뺄 수 없으면 건너뛴다).
        if let Some(past) = Instant::now().checked_sub(Duration::from_secs(5)) {
            let track = InjectTrack::default();
            let _m = track.note_handoff_at(past);
            assert!(track.handoff_pending().is_some_and(|age| age >= Duration::from_secs(5)), "인계의 경과가 넘긴 시각부터가 아니다");
        }
    }

    /// ★(B3-b) 끝정리 도우미의 판정 — 유닉스(엄격)는 한 번 시도하고 실패를 그대로 돌려주고(이미 없는 폴더도 실패다 — 종전 `.unwrap()` 과 같다), 윈도우(느슨)는 다시 시도한 뒤 무시한다.
    /// 맥에서 두 갈래를 모두 잰다(삭제 동작을 인자로 받는다). 실제 폴더는 이 호스트의 갈래로 지워진다.
    #[test]
    fn r2f_dm2_test_rm_rf_policy_is_strict_on_unix_and_retries_then_ignores_elsewhere() {
        use std::io::{Error, ErrorKind};
        let busy = || Error::from_raw_os_error(32);
        let (long, none) = (Duration::from_secs(5), Duration::ZERO);
        // 엄격(유닉스): 한 번 · 실패는 실패.
        let mut n = 0u32;
        let r = test_rm_rf_policy(true, long, none, || {
            n += 1;
            Err(busy())
        });
        assert!(r.is_err() && n == 1, "유닉스: 삭제 실패를 삼켰거나 다시 시도했다({r:?} · {n}회)");
        let mut n = 0u32;
        let r = test_rm_rf_policy(true, long, none, || {
            n += 1;
            Err(Error::from(ErrorKind::NotFound))
        });
        assert!(r.is_err() && n == 1, "유닉스: 없는 폴더의 끝정리는 종전처럼 실패여야 한다({r:?})");
        assert_eq!(test_rm_rf_policy(true, long, none, || Ok(())).ok(), Some(1));
        // 느슨(윈도우): 성공할 때까지 다시 시도한다 · 이미 없으면 성공.
        let mut n = 0u32;
        let r = test_rm_rf_policy(false, long, none, || {
            n += 1;
            if n < 3 {
                Err(busy())
            } else {
                Ok(())
            }
        });
        assert_eq!(r.ok(), Some(3), "윈도우: 공유 위반이 풀린 뒤의 재시도가 성공으로 끝나지 않았다");
        assert_eq!(test_rm_rf_policy(false, long, none, || Err(Error::from(ErrorKind::NotFound))).ok(), Some(1));
        // 시한이 지나면 남은 실패를 무시한다(시한 0 = 첫 실패에서 그만둔다) · 시한 안에서는 여러 번 시도한다.
        let mut n = 0u32;
        let r = test_rm_rf_policy(false, none, none, || {
            n += 1;
            Err(busy())
        });
        assert_eq!((r.ok(), n), (Some(1), 1), "윈도우: 시한이 지났는데 실패를 돌려줬거나 계속 시도했다");
        // (시한은 넉넉히 300ms — 부하로 이 스레드가 잠깐 밀려도 두 번째 시도가 시한 안에 든다.)
        let mut n = 0u32;
        let r = test_rm_rf_policy(false, Duration::from_millis(300), Duration::from_millis(10), || {
            n += 1;
            Err(busy())
        });
        assert!(r.is_ok() && n >= 2, "윈도우: 시한 안에서 다시 시도하지 않았다({n}회)");
        // 실제 폴더(이 호스트의 갈래) — 유닉스에서는 하위 폴더·파일까지 지워진다.
        let dir = std::env::temp_dir().join(format!("cys-r2f2-rmrf-{}-{}", std::process::id(), now_epoch().to_bits()));
        std::fs::create_dir_all(dir.join("a/b")).expect("임시 폴더");
        std::fs::write(dir.join("a/b/f.txt"), "x").expect("임시 파일");
        test_rm_rf(&dir);
        // 유닉스(엄격)에서는 반드시 지워졌다. 윈도우(느슨)에서는 지워지지 않아도 이 도우미의 실패가 아니다 — 여기서 '없음' 을 단언하면 도우미가 덮으려는 바로 그 흔들림을 이 검체가 되살린다.
        if cfg!(unix) {
            assert!(!dir.exists(), "끝정리 뒤에도 폴더가 남았다");
        }
        // 소스 핀: 운영 도우미는 '유닉스인가'를 엄격 인자로 넘기고 실패하면 패닉한다(유닉스의 엄격함을 조용히 풀지 못하게).
        let f = fn_src(include_str!("state.rs"), concat!("\npub(crate) fn test_rm", "_rf(path: &std::path::Path) {"));
        assert!(f.contains("cfg!(unix),") && f.contains("panic!("), "`test_rm_rf` 가 유닉스에서 엄격하지 않다:\n{f}");
    }

    /// ★(B3-e) 조용한 관측 창의 판정과 재시도 코어 — 관측 창 앞뒤의 출력 세대가 **같고 짝수**일 때만 그 시도의 값을 돌려준다(끼어든 시도의 값으로 단언하지 않는다).
    /// 조용한 좌석(유닉스의 `sleep 30`)에서는 첫 시도가 그대로 통과하고, 끝내 조용해지지 않으면 통과로 접지 않는다(`Err`).
    #[test]
    fn r2f_dm2_quiet_window_rule_and_retry_core() {
        for (before, after, want) in [(0u64, 0u64, true), (2, 2, true), (1, 1, false), (3, 3, false), (2, 3, false), (2, 4, false), (3, 4, false)] {
            assert_eq!(test_pty_window_quiet(before, after), want, "({before}, {after})");
        }
        // 창 안에서 청크 하나가 통째로 반영된 시도(짝수 → 다른 짝수) 셋은 버리고, 네 번째(조용한 창)의 값만 돌려준다.
        let gen = AtomicU64::new(0);
        let mut calls = 0u32;
        let got = test_until_quiet_window(
            || gen.load(Ordering::Acquire),
            10,
            0,
            || {
                calls += 1;
                if calls <= 3 {
                    gen.fetch_add(2, Ordering::AcqRel);
                }
                calls
            },
        );
        assert_eq!(got, Ok(4), "끼어든 시도의 값을 돌려줬다");
        // 발행 중(홀수)으로 시작한 창은 세대가 그대로여도 버린다.
        let gen = AtomicU64::new(1);
        let mut calls = 0u32;
        let got = test_until_quiet_window(
            || gen.load(Ordering::Acquire),
            10,
            0,
            || {
                calls += 1;
                if calls == 2 {
                    gen.store(2, Ordering::Release);
                }
                calls
            },
        );
        assert_eq!(got, Ok(3), "발행 중(홀수)이거나 창 안에서 세대가 바뀐 시도의 값을 돌려줬다");
        // 끝내 조용해지지 않으면 `Err(시도 횟수)` — 전제가 서지 않은 것을 통과로 접지 않는다.
        let gen = AtomicU64::new(0);
        let mut calls = 0u32;
        let got = test_until_quiet_window(
            || gen.load(Ordering::Acquire),
            5,
            0,
            || {
                calls += 1;
                gen.fetch_add(2, Ordering::AcqRel);
                calls
            },
        );
        assert_eq!((got, calls), (Err(5), 5));
        // 조용한 좌석에서는 첫 시도가 그대로 통과한다(쉼 없음 · 한 번만 부른다).
        let gen = AtomicU64::new(8);
        let mut calls = 0u32;
        let got = test_until_quiet_window(
            || gen.load(Ordering::Acquire),
            5,
            25,
            || {
                calls += 1;
                "값"
            },
        );
        assert_eq!((got, calls), (Ok("값"), 1));

        // 짝(성공이 좌석에 쓰는 단계 — 큐 배달): 참이면 곧바로 참 · 거짓이면 창에 출력이 끼어든 시도만 다시 한다 · 조용한 창의 거짓은 그대로 거짓 · 유닉스(엄격)는 한 번뿐이다.
        let gen = AtomicU64::new(0);
        let mut calls = 0u32;
        let done = test_done_or_quiet_window(
            || gen.load(Ordering::Acquire),
            false,
            10,
            0,
            || {
                calls += 1;
                if calls <= 2 {
                    gen.fetch_add(2, Ordering::AcqRel);
                    false
                } else {
                    true
                }
            },
        );
        assert_eq!((done, calls), (true, 3), "윈도우 갈래: 출력이 끼어 보류된 두 시도 뒤 세 번째의 성공을 돌려줘야 한다");
        let gen = AtomicU64::new(0);
        let mut calls = 0u32;
        let done = test_done_or_quiet_window(
            || gen.load(Ordering::Acquire),
            false,
            10,
            0,
            || {
                calls += 1;
                false
            },
        );
        assert_eq!((done, calls), (false, 1), "조용한 창에서의 실패를 다시 시도했다(전제가 선 실패는 그대로 실패다)");
        let gen = AtomicU64::new(0);
        let mut calls = 0u32;
        let done = test_done_or_quiet_window(
            || gen.load(Ordering::Acquire),
            true,
            10,
            0,
            || {
                calls += 1;
                gen.fetch_add(2, Ordering::AcqRel);
                false
            },
        );
        assert_eq!((done, calls), (false, 1), "유닉스(엄격): 한 번뿐이어야 한다 — 재시도가 '쓰고도 빼지 않은' 결함을 가린다");
        let gen = AtomicU64::new(0);
        let mut calls = 0u32;
        let done = test_done_or_quiet_window(
            || gen.load(Ordering::Acquire),
            false,
            4,
            0,
            || {
                calls += 1;
                gen.fetch_add(2, Ordering::AcqRel);
                false
            },
        );
        assert_eq!((done, calls), (false, 4), "끝내 조용해지지 않으면 실패다(시도 상한)");
        let f = fn_src(include_str!("state.rs"), concat!("\npub(crate) fn test_done_or_no_pty", "_output(s: &Surface, attempt: impl FnMut() -> bool) -> bool {"));
        assert!(f.contains("cfg!(unix), 60, 25, attempt"), "`test_done_or_no_pty_output` 이 유닉스에서 한 번뿐이 아니다:\n{f}");
    }
}

#[cfg(test)]
mod c8_proof_pending_red {
    use super::{InjectGuard, SafetyProbe, INJECT_ABORTED, INJECT_CLAIMED,
        INJECT_CLAIMING, INJECT_PENDING};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, OnceLock, Weak};

    const OWNED: u8 = 0x80;

    fn deferred(safety: Option<SafetyProbe>) -> InjectGuard {
        let g = InjectGuard::new(Some(4), Arc::new(AtomicU64::new(4)), false, safety);
        // Fixture state injection only. Production must use bounded admission + defer_to_controller.
        g.state.store(OWNED | INJECT_PENDING, Ordering::Release);
        g
    }

    #[test]
    fn c8pp_disposer_can_cancel_proof_pending_without_losing_cleanup_owner() {
        let g = deferred(None);
        assert!(g.abort_if_pending(), "zero-byte proof-pending work must remain cancelable");
        assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_ABORTED, "managed cancellation retains its cleanup owner");
        assert!(!g.claim_for_write(), "canceled work must never regain first-byte authority");
    }

    #[test]
    fn c8pp_writer_fresh_claims_a_healthy_deferred_guard() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let g = deferred(Some(Arc::new(move || {
            observed.fetch_add(1, Ordering::AcqRel);
            false
        })));
        assert!(g.claim_for_write(), "controller ownership is not a permanent refusal");
        assert_eq!(calls.load(Ordering::Acquire), 1, "writer must actually run the safety probe");
        assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_CLAIMED);
        assert!(!g.abort_if_pending(), "already claimed work retains its in-delivery protection");
    }

    #[test]
    fn c8pp_late_modal_is_checked_inside_controller_owned_claiming() {
        let slot: Arc<OnceLock<Weak<InjectGuard>>> = Arc::new(OnceLock::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let (s, c) = (slot.clone(), calls.clone());
        let probe: SafetyProbe = Arc::new(move || {
            c.fetch_add(1, Ordering::AcqRel);
            let g = s.get().unwrap().upgrade().unwrap();
            assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_CLAIMING);
            // Caller observing a 0 ms budget must not steal rollback or ACK this check.
            assert_eq!(g.settle(0), OWNED | INJECT_PENDING);
            assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_CLAIMING);
            true
        });
        let g = Arc::new(deferred(Some(probe)));
        slot.set(Arc::downgrade(&g)).unwrap();
        assert!(!g.claim_for_write());
        assert_eq!(calls.load(Ordering::Acquire), 1, "an early refusal is not a tested late-modal veto");
        assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_ABORTED);
    }

    #[test]
    fn c8pp_caller_observation_never_takes_managed_cleanup_even_after_abort() {
        for phase in [INJECT_PENDING, INJECT_CLAIMING, INJECT_CLAIMED, INJECT_ABORTED] {
            let g = deferred(None);
            g.state.store(OWNED | phase, Ordering::Release);
            assert_eq!(g.settle(0), OWNED | INJECT_PENDING,
                "managed phase {phase}: caller receives ownership, not a legacy rollback decision");
            assert_eq!(g.state.load(Ordering::Acquire), OWNED | phase, "caller observation must not change controller-owned phase");
        }
    }

    #[test]
    fn c8pp_stale_generation_is_not_silently_rebased() {
        let g = deferred(None);
        g.output_gen.store(6, Ordering::Release);
        assert!(!g.claim_for_write());
        assert_eq!(g.expect_gen, Some(4));
        assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_ABORTED,
            "a stale managed attempt aborts without surrendering its cleanup owner");
    }

    #[test]
    fn c8pp_disposer_wins_while_the_fresh_safety_probe_is_running() {
        let slot: Arc<OnceLock<Weak<InjectGuard>>> = Arc::new(OnceLock::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let (s, c) = (slot.clone(), calls.clone());
        let g = Arc::new(deferred(Some(Arc::new(move || {
            c.fetch_add(1, Ordering::AcqRel);
            let g = s.get().unwrap().upgrade().unwrap();
            assert!(g.abort_if_pending(), "claiming is still pre-write and cancelable");
            false // safety itself passes; cancellation must independently defeat the final CAS
        }))));
        slot.set(Arc::downgrade(&g)).unwrap();
        assert!(!g.claim_for_write());
        assert_eq!(calls.load(Ordering::Acquire), 1);
        assert_eq!(g.state.load(Ordering::Acquire), OWNED | INJECT_ABORTED);
    }
}

#[cfg(test)]
mod c8_proof_pending_v2_api_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn guard() -> Arc<InjectGuard> {
        Arc::new(InjectGuard::new(None, Arc::new(AtomicU64::new(4)), false, None))
    }

    #[test]
    fn c8pp_v2_shared_arc_installs_once_and_redefer_cannot_replace_the_wake() {
        let g = guard();
        let already_shared = g.clone();
        let (first, first_rx) = controller_wake_channel();
        let (second, second_rx) = controller_wake_channel();
        g.defer_to_controller(first).unwrap();
        assert_eq!(already_shared.defer_to_controller(second.clone()), Err(DeferGuardError::AlreadyConfigured), "redeferral cannot replace the installed wake");
        assert_eq!(g.cleanup_owner(), Ok(InjectCleanupOwner::Controller));
        assert_eq!(already_shared.settle_handoff(0), InjectHandoff::ControllerOwned);
        assert!(already_shared.abort_if_pending());
        assert_eq!(first_rx.try_recv(), Ok(()), "successful deferred cancellation wakes its registered controller");
        assert!(matches!(second_rx.try_recv(), Err(mpsc::TryRecvError::Empty)), "a rejected sender must not replace the installed one");
    }

    #[test]
    fn c8pp_v2_cancel_between_wake_install_and_cas_keeps_legacy_cleanup() {
        let g = guard();
        let (wake, rx) = controller_wake_channel();
        // These are the same private steps called sequentially by defer_to_controller.
        // No callback/hook or timing assumption is needed to exercise the publication window.
        g.install_pending_wake(wake).unwrap();
        assert!(g.abort_if_pending());
        assert_eq!(g.commit_controller_ownership(), Err(DeferGuardError::NotPending(INJECT_ABORTED)), "pre-CAS cancellation keeps cleanup with the caller");
        assert_eq!(g.cleanup_owner(), Ok(InjectCleanupOwner::Caller));
        assert_eq!(g.settle_handoff(0), InjectHandoff::CallerAborted);
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)), "a configured wake does not confer cleanup ownership");
        assert!(!g.claim_for_write());
        let (retry, _retry_rx) = controller_wake_channel();
        assert_eq!(g.defer_to_controller(retry), Err(DeferGuardError::AlreadyConfigured));
    }

    #[test]
    fn c8pp_v2_configured_but_uncommitted_guard_rejects_a_second_installer() {
        let g = guard();
        let (winner, winner_rx) = controller_wake_channel();
        let (loser, loser_rx) = controller_wake_channel();
        g.install_pending_wake(winner).unwrap();
        assert_eq!(g.defer_to_controller(loser.clone()), Err(DeferGuardError::AlreadyConfigured));
        assert_eq!(g.state.load(Ordering::Acquire), INJECT_PENDING);
        g.commit_controller_ownership().unwrap();
        assert!(g.abort_if_pending());
        assert_eq!(winner_rx.try_recv(), Ok(()));
        assert!(matches!(loser_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    }

    #[test]
    fn c8pp_v2_unknown_raw_phase_has_no_inferred_owner_or_write_authority() {
        for raw in [5u8, 0x7f, 0x85, 0xff] {
            let g = guard();
            g.state.store(raw, Ordering::Release);
            assert_eq!(g.settle_handoff(0), InjectHandoff::InvalidState(raw), "invalid phase must not become controller-owned pending");
            assert_eq!(g.settle(0), INJECT_INVALID);
            assert_eq!(g.cleanup_owner(), Err(raw));
            assert!(!g.claim_for_write());
            assert!(!g.abort_if_pending());
            let (wake, _rx) = controller_wake_channel();
            assert_eq!(g.defer_to_controller(wake), Err(DeferGuardError::InvalidState(raw)));
            assert!(g.cancel_wake.get().is_none());
            assert_eq!(g.state.load(Ordering::Acquire), raw, "invalid state must remain reportable, not normalized into success/cancellation");
        }
    }

    #[test]
    fn c8pp_v2_unknown_phase_after_wake_install_does_not_complete_ownership() {
        let g = guard();
        let (wake, rx) = controller_wake_channel();
        g.install_pending_wake(wake).unwrap();
        g.state.store(0x85, Ordering::Release);
        assert_eq!(g.commit_controller_ownership(), Err(DeferGuardError::InvalidState(0x85)));
        assert_eq!(g.cleanup_owner(), Err(0x85));
        assert_eq!(g.settle_handoff(0), InjectHandoff::InvalidState(0x85));
        assert!(!g.claim_for_write());
        assert!(!g.abort_if_pending());
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    }

    #[test]
    fn c8pp_v2_cancel_wake_never_waits_for_a_receiver() {
        let (wake, notifications) = controller_wake_channel();
        wake.notify(); // fill the one slot; a blocking-send mutant must wait for the receiver
        let g = guard();
        g.defer_to_controller(wake).unwrap();
        let (tx, rx) = mpsc::channel();
        let actor = std::thread::spawn(move || tx.send(g.abort_if_pending()).unwrap());
        let result = rx.recv_timeout(Duration::from_secs(2));
        drop(notifications); // releases a blocking-send mutant before assertions
        actor.join().unwrap();
        assert_eq!(result.ok(), Some(true), "cancel notification must not block on a receiver");
    }

    #[test]
    fn c8pp_v2_coalesced_wake_and_repeated_abort_keep_persistent_facts() {
        let (wake, rx) = controller_wake_channel();
        let a = guard(); let b = guard();
        a.defer_to_controller(wake.clone()).unwrap(); b.defer_to_controller(wake).unwrap();
        assert!(a.abort_if_pending()); assert!(b.abort_if_pending());
        assert_eq!(rx.try_recv(), Ok(()));
        for g in [&a, &b] {
            assert_eq!(g.cleanup_owner(), Ok(InjectCleanupOwner::Controller));
            assert_eq!(g.state.load(Ordering::Acquire), INJECT_CONTROLLER_OWNED | INJECT_ABORTED);
            assert!(g.abort_if_pending());
            assert_eq!(g.settle_handoff(0), InjectHandoff::ControllerOwned);
        }
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)), "duplicate aborts never enqueue another wake");
    }

    #[test]
    fn c8pp_v2_stale_output_remains_stale_after_wake_installation() {
        let g = Arc::new(InjectGuard::new(Some(4), Arc::new(AtomicU64::new(4)), false, Some(Arc::new(|| false))));
        let (wake, _rx) = controller_wake_channel();
        g.defer_to_controller(wake).unwrap();
        g.output_gen.store(6, Ordering::Release);
        let snapshot = g.revalidation_snapshot();
        assert!(snapshot.output_is_stale());
        assert_eq!(g.expect_gen, Some(4));
        assert!(!g.claim_for_write());
        assert_eq!(g.cleanup_owner(), Ok(InjectCleanupOwner::Controller));
    }
}

#[cfg(test)]
mod h3_gap_atomic_tests {
    use super::*;

    #[test]
    fn h3_gap_boundary_and_completion_lock_span_handoff() {
        let track = InjectTrack::default();
        let done = Instant::now();
        *track.done_at.lock().unwrap() = Some(done);
        let gap = std::time::Duration::from_millis(1000);
        for elapsed in [std::time::Duration::ZERO, gap - std::time::Duration::from_nanos(1), gap] {
            *track.gap_test_now.lock().unwrap() = Some(done + elapsed);
            let result = track.handoff_after_gap(gap, || {
                assert!(track.done_at.try_lock().is_err(), "H3_ATOMIC: completion lock must span actual admission");
                // No exclusive writer transition: normal raw admissions remain available inside the gap decision.
                let (sender, receiver) = crate::writer_gate::WriterSender::channel(1);
                assert!(sender.try_send(WriteReq::Data(vec![b'x'])).is_ok());
                assert!(receiver.try_recv().is_ok());
                1
            });
            assert_eq!(result, (elapsed >= gap).then_some(1), "exact product1000ms boundary");
        }
    }
}
