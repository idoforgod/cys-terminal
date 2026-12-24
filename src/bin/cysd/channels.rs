//! C0 채널 계층 코어 — Slack·Discord 브리지를 cysd(신뢰 경계)가 스폰·재조정하고,
//! 인바운드는 inbox-first 내구 퍼널로, 아웃바운드는 단조 상태기계(at-least-once)로 다룬다.
//! 정본 설계: `_research/openclaw-absorption/DESIGN-ko.md` §2 (2.0~2.8).
//!
//! 원리: **프로세스가 아니라 상태가 영속한다**(불사조와 동일). 브리지는 cysd 스폰 자식이고,
//! 채널 상태(desired-state·inbox·원장)는 channels.db가 소유한다. cysd/master가 정기 재시작되는
//! 시스템 전제 위에서 "내구 상태 + 부팅 재조정(reconcile)"으로 설계한다(§1.1).
//!
//! analytics.rs(analytics.db)와 별개 DB. rusqlite(이미 의존)·sha2(이미 의존)·libc(이미 의존).
//! open 실패는 graceful — Daemon.channels=None이면 채널 RPC는 channels_disabled를 돌려주고
//! 데몬은 계속 동작한다(순수 추가 계층·제거 가능). 무결이 필요한 곳(dedupe·단조 전이)은 트랜잭션.

use crate::handlers::Reply;
use crate::state::{Daemon, LedgerEntry, ProcessHealth};
use cys::{err_response, ok_response};
use rusqlite::{params, Connection, OptionalExtension};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Arc, OnceLock};

// ── 튜닝 상수 (테스트 주입 가능하게 분리 · §2.8) ──────────────────────────────
/// 아웃바운드 receipt 부재 시 unknown 전이 창(초). 기본 30s(§2.3). 테스트는 env로 축소 가능.
fn outbound_unknown_secs() -> f64 {
    std::env::var("CYS_CHANNEL_OUTBOUND_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30.0)
}
/// 종결 원장 행 보존기간(일·M5) — 이 기간 지난 terminal outbound·acked inbox·denied/suppressed
/// inbound·late_receipt를 주기 sweep이 프룬한다(무한성장·disk DoS 차단). 기본 7일·env override.
fn channel_retain_secs() -> f64 {
    std::env::var("CYS_CHANNEL_RETAIN_DAYS")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| *d > 0.0)
        .unwrap_or(7.0)
        * 86400.0
}
/// 봇루프 슬라이딩 윈도우(초)와 상한 — 참여자쌍 20건/60초(+쿨다운 60초는 윈도우 유지로 발현).
const LOOP_WINDOW_SECS: f64 = 60.0;
const LOOP_LIMIT: u64 = 20;
/// inbox un-acked 재배달 TTL(초) — injected 후 10분 미-ack면 재주입(§2.2).
/// ★(0.14.42 · 설계 H3) 재배달 자체는 기본 **꺼짐**이다([`redeliver_max`] = 0 · 메시지 1건 = 주입 1회).
/// ack 는 배선된 호출자가 CLI 하나뿐이고 팩은 0 이라, 종전 계약(at-least-once)은 실제로 10분마다 끝없는
/// 재주입이었다(① 재주입 스톰). 노브로 켜면 이 TTL 이 재배달 간격이다.
const INBOX_REDELIVER_TTL_SECS: f64 = 600.0;
/// ★(0.14.42 · 설계 H3) 재배달 상한(회) — `CYS_CHANNEL_REDELIVER_MAX` · 기본 0(재배달 없음). 계수는 기존
/// `redelivered INTEGER` 열이다(스키마 변경 0 · 구 데몬은 이 값을 플래그로 읽는다 — 봉투 표기에만 쓴다).
fn redeliver_max() -> i64 {
    crate::governance::h_knob("CYS_CHANNEL_REDELIVER_MAX")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .max(0)
}
/// ★(0.14.42 · 설계 H3) 재배달 대상의 접수 나이 상한(초) — `CYS_CHANNEL_REDELIVER_MAX_AGE_SECS` · 기본 3600.
fn redeliver_max_age_secs() -> f64 {
    crate::governance::h_knob("CYS_CHANNEL_REDELIVER_MAX_AGE_SECS")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(3600.0)
}
/// ★(0.14.42 · 설계 H3) 이 나이(초) 이상 늦게 주입되는 행은 봉투에 지연 표기를 붙인다(미만은 byte-identical).
const INBOX_LAG_MARK_SECS: f64 = 600.0;
/// ★(0.14.42 · 설계 H3) 장기 보류 가시화 주기(초) — 가장 오래된 new 행의 나이가 이 배수 경계를 넘는 sweep 에서 1건.
const INBOX_STALLED_EVERY_SECS: f64 = 600.0;
/// ★(0.14.42 · 설계 H3) inbox 상태 기록 실패 이벤트 쿨다운(초).
const INBOX_WRITE_FAILED_COOLDOWN_SECS: f64 = 300.0;
/// 브리지 사망 후 재스폰 기본 백오프(초) — 1회성 사망의 즉시 회생 속도.
const RESPAWN_BACKOFF_SECS: f64 = 5.0;
/// ★재스폰 최소 생존 임계(초) — 스폰 **성공** 후 이 시간을 못 채우고 죽은 브리지는 '성공'이
/// 아니라 크래시 루프의 1회전으로 계수한다. 종전에는 spawn_bridge 가 Ok 를 내면 무조건
/// reset_respawn_failure 였고 bump 는 Err arm 에만 있어서, '스폰은 되는데 즉시 죽는' 브리지
/// (파이썬 import 실패·경로 파손 = Windows 고유 파손의 전형)는 백오프 간격마다 영구히
/// 재스폰되면서 health.alert 가 **단 한 번도** 뜨지 않았다(무경보 폭주 = 이 판이 없애려는
/// '조용한 고장'). G5-① 로 Windows pid_alive 가 실측이 되면서 그 문이 실제로 열렸다.
const RESPAWN_MIN_SURVIVAL_SECS: f64 = 90.0;
/// ★재스폰 백오프 상한(초) — 연속 실패 수에 따라 5→10→20→30(상한)으로 올린다. 상한을
/// RESPAWN_MIN_SURVIVAL_SECS 보다 **낮게** 두는 것이 계약이다: 상한이 최소 생존 임계를 넘으면
/// 재스폰 간격 자체가 '생존'으로 오독돼 실패 계수가 리셋되고 경보가 영원히 안 뜬다.
const RESPAWN_BACKOFF_MAX_SECS: f64 = 30.0;
/// 연속 재스폰 실패 임계(M12) — 초과 시 health.alert 1회 발행·status에 down 표시(무한 재시도는 유지).
const RESPAWN_FAIL_ALERT_THRESHOLD: u64 = 5;
/// 주기 sweep 간격(초) — 재배달·타임아웃·브리지 사망 재조정.
const SWEEP_INTERVAL_SECS: u64 = 15;
/// 봉투 sender 표기 최대 길이(초과 시 … 절단).
const SENDER_MAXLEN: usize = 16;
/// 승인 미러 본문 요지 최대 길이(초과 시 … 절단·L4 매직넘버 상수화).
const SUMMARY_MAXLEN: usize = 200;
/// V7 일일 원격 승인(allow) 상한(§5) — 채널계정 탈취 시 무단 allow 폭발반경을 하루 N건으로 제한.
/// 초과분은 원격 거부·로컬 feed로 강등(fail-closed). deny 해소는 안전측이라 비계수(§4 오너 확정=20).
const REMOTE_APPROVE_DAILY_CAP: u64 = 20;
/// V4 연속 실패 임계(§5) — 한 sender가 interaction 검증에 연속 N회 실패하면 쿨다운(브루트 속도제한).
const SENDER_COOLDOWN_FAIL_THRESHOLD: u64 = 5;
/// V4 sender 쿨다운 지속(초) — 임계 도달 시 이 기간 원격 interaction 거부(로컬 feed는 불변).
/// nonce 불위조성이 1차 방어이고 쿨다운은 속도제한 보조. 15분=정당 owner 락아웃 최소·브루트 억제 충분.
const SENDER_COOLDOWN_SECS: f64 = 900.0;

// ── DB open + 스키마 ─────────────────────────────────────────────────────────

/// channels.db 열고 스키마 보장. 실패 시 None(graceful degrade — 채널 모듈 비활성).
pub fn open(socket_path: &Path) -> Option<Connection> {
    let path = crate::state::state_dir(socket_path).join("channels.db");
    let conn = Connection::open(&path).ok()?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
         -- desired-state 채널: enabled·스폰 pgid·토큰 해시(영속 핀)·등록 여부.
         CREATE TABLE IF NOT EXISTS channels(
            channel      TEXT PRIMARY KEY,
            enabled      INTEGER NOT NULL DEFAULT 0,
            bridge_cmd   TEXT,
            scoped_pid   INTEGER,
            scoped_pgid  INTEGER,
            token_hash   TEXT,
            registered   INTEGER NOT NULL DEFAULT 0,
            bridge_ver   TEXT,
            caps         TEXT,
            last_spawn_ts REAL,
            last_in_ts   REAL,
            last_out_ts  REAL,
            updated_ts   REAL NOT NULL);
         -- 아웃바운드 원장 + 단조 outcome(pending→terminal). approval 3필드·retry_of 체인.
         CREATE TABLE IF NOT EXISTS outbound(
            id            INTEGER PRIMARY KEY,
            channel       TEXT NOT NULL,
            target        TEXT NOT NULL,
            kind          TEXT NOT NULL,
            body          TEXT NOT NULL,
            reply_to      TEXT,
            idempotency_key TEXT NOT NULL,
            retry_of      INTEGER,
            outcome       TEXT NOT NULL,
            platform_ref  TEXT,
            detail        TEXT,
            approval_feed_id TEXT,
            approval_nonce   TEXT,
            approval_owner   TEXT,
            approval_nonce_used INTEGER NOT NULL DEFAULT 0,
            created_ts    REAL NOT NULL,
            updated_ts    REAL NOT NULL,
            UNIQUE(channel, idempotency_key));
         CREATE INDEX IF NOT EXISTS ix_outbound_pending ON outbound(outcome, created_ts);
         -- terminal 후 도착한 늦은 receipt. LOW-4: 관측·감사 레코드로 남긴다(상태 불변 —
         -- 능동 재전송 억제는 미구현. at-least-once 계약상 중복 허용, 상위 계층이 수동 참조).
         CREATE TABLE IF NOT EXISTS late_receipt(
            id           INTEGER PRIMARY KEY,
            outbound_id  INTEGER NOT NULL,
            outcome      TEXT NOT NULL,
            platform_ref TEXT,
            detail       TEXT,
            ts           REAL NOT NULL);
         -- 인바운드 원장 + dedupe(UNIQUE key·body_hash). 본문 비저장(프라이버시-바이-디자인·O7).
         CREATE TABLE IF NOT EXISTS inbound(
            id           INTEGER PRIMARY KEY,
            channel      TEXT NOT NULL,
            idempotency_key TEXT NOT NULL,
            body_hash    TEXT NOT NULL,
            sender_id    TEXT,
            sender_kind  TEXT,
            peer         TEXT,
            msg_ref      TEXT,
            ts           REAL NOT NULL,
            verdict      TEXT NOT NULL,
            UNIQUE(channel, idempotency_key));
         -- 내구 inbox: 단조 id·state(new|injected|acked). text는 배달까지만 보관(ack 시 소거).
         CREATE TABLE IF NOT EXISTS inbox(
            id           INTEGER PRIMARY KEY,
            channel      TEXT NOT NULL,
            sender_id    TEXT,
            text         TEXT NOT NULL,
            state        TEXT NOT NULL,
            redelivered  INTEGER NOT NULL DEFAULT 0,
            created_ts   REAL NOT NULL,
            injected_ts  REAL,
            acked_ts     REAL);
         CREATE INDEX IF NOT EXISTS ix_inbox_state ON inbox(state, id);
         -- owner-only allowlist(fail-closed — 비면 전량 deny).
         CREATE TABLE IF NOT EXISTS allowlist(
            channel   TEXT NOT NULL,
            sender_id TEXT NOT NULL,
            added_ts  REAL NOT NULL,
            PRIMARY KEY(channel, sender_id));
         -- 봇루프 슬라이딩 윈도우 원장(참여자쌍 타임스탬프).
         CREATE TABLE IF NOT EXISTS loopwin(
            id        INTEGER PRIMARY KEY,
            channel   TEXT NOT NULL,
            sender_id TEXT NOT NULL,
            ts        REAL NOT NULL);
         CREATE INDEX IF NOT EXISTS ix_loopwin ON loopwin(channel, sender_id, ts);
         -- V4 원격 승인 브루트 방어: (채널,sender)별 연속 검증실패 카운터·쿨다운 만료 ts.
         -- 성공 해소가 카운터를 0으로 리셋한다(연속성 판정). 쿨다운은 시간창 — 계정 탈취 시
         -- 무단 시도의 속도를 제한한다(nonce 불위조성이 1차 방어·이건 보조 속도제한).
         CREATE TABLE IF NOT EXISTS approval_attempts(
            channel          TEXT NOT NULL,
            sender_id        TEXT NOT NULL,
            consecutive_fails INTEGER NOT NULL DEFAULT 0,
            cooldown_until   REAL NOT NULL DEFAULT 0,
            updated_ts       REAL NOT NULL DEFAULT 0,
            PRIMARY KEY(channel, sender_id));
         -- V7 일일 원격 allow 상한: 로컬 날짜(YYYY-MM-DD)별 성공 allow 해소 건수. 상한 초과 시
         -- 원격 allow 거부·로컬 강등(탈취 폭발반경 제한). deny 해소는 안전측이라 비계수.
         CREATE TABLE IF NOT EXISTS remote_approve_daily(
            day         TEXT PRIMARY KEY,
            allow_count INTEGER NOT NULL DEFAULT 0,
            updated_ts  REAL NOT NULL DEFAULT 0);",
    )
    .ok()?;
    // schema_version 핀(D8 마이그레이션 토대). 신규 DB는 3으로 출발(v3=OPP-21 원격승인 상한·쿨다운).
    conn.execute(
        "INSERT INTO meta(key, value) VALUES('schema_version','3') ON CONFLICT(key) DO NOTHING",
        [],
    )
    .ok()?;
    // C2 마이그레이션: C0/C1이 만든 기존 channels.db(v1)에는 approval_nonce_used 컬럼이 없다.
    // ALTER는 컬럼이 이미 있으면 에러(신규 DB) → `let _`로 흡수해 멱등(신규·기존 모두 안전).
    // 승인 미러 nonce 단회 소각의 영속 플래그로, 재생(replay) 공격을 재시작 후에도 차단한다.
    let _ = conn.execute(
        "ALTER TABLE outbound ADD COLUMN approval_nonce_used INTEGER NOT NULL DEFAULT 0",
        [],
    );
    // v1 DB를 v2로 올린다(신규 DB는 이미 3 → no-op). 실패해도 graceful.
    let _ = conn.execute("UPDATE meta SET value='2' WHERE key='schema_version' AND value='1'", []);
    // OPP-21 v2→v3: approval_attempts·remote_approve_daily 테이블은 위 배치의 CREATE TABLE IF NOT
    // EXISTS가 신규·기존 DB 모두에 멱등 생성한다(추가전용·비파괴). 버전 핀만 올린다(그래도 graceful).
    let _ = conn.execute("UPDATE meta SET value='3' WHERE key='schema_version' AND value='2'", []);
    Some(conn)
}

// ── 순수 헬퍼(테스트 핀 가능) ────────────────────────────────────────────────

fn now() -> f64 {
    crate::state::now_epoch()
}

/// sha256 hex(토큰 핀·body_hash 산식 — pack.rs content_hash와 동형).
fn hex_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// 1회용 32바이트 토큰의 hex 문자열(env CYS_CHANNEL_TOKEN로 브리지에 주입).
/// L2: unix=/dev/urandom·windows=CNG BCryptGenRandom. **실패 시 예측가능 폴백(sha256(pid,now))
/// 금지 — hard-fail(Err)** 로 예측가능 토큰/nonce를 원천 차단한다(브리지 인가·승인 nonce의 무결성
/// 근거). R-CLI-1: windows 시드 폴백을 실 CSPRNG(BCryptGenRandom·시스템 선호 RNG)로 대체.
/// ★GUI 오퍼레이터 승인(오너 2026-07-15): 오퍼레이터 토큰 발급(state.rs Daemon::new)이 재사용 —
/// pub(crate) 승격(동일 CSPRNG 정책 공유·중복 구현 금지).
pub(crate) fn random_token_hex() -> Result<String, String> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut f = std::fs::File::open("/dev/urandom")
            .map_err(|e| format!("open /dev/urandom failed: {e}"))?;
        let mut buf = [0u8; 32];
        f.read_exact(&mut buf)
            .map_err(|e| format!("read /dev/urandom failed: {e}"))?;
        Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
    }
    #[cfg(windows)]
    {
        // R-CLI-1: Windows CNG BCryptGenRandom(시스템 선호 CSPRNG)로 실 난수 확보. 예측가능
        // 시드 폴백(sha256(pid,now,SystemTime)) 제거 — 브리지 토큰·승인 nonce 예측불가성 확보.
        use windows_sys::Win32::Security::Cryptography::{
            BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        };
        let mut buf = [0u8; 32];
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        // BCryptGenRandom은 성공 시 STATUS_SUCCESS(0) — 비0은 hard-fail(예측가능 폴백 금지).
        if status != 0 {
            return Err(format!("BCryptGenRandom 실패: NTSTATUS {status:#010x}"));
        }
        Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
    }
}

/// 봇루프 판정(순수) — 윈도우 내 카운트가 상한 초과면 억제.
fn loop_suppressed(count_in_window: u64, limit: u64) -> bool {
    count_in_window > limit
}

/// 아웃바운드 receipt가 '늦은' 것인가(순수) — pending이 아니면 이미 terminal이라 late.
fn receipt_is_late(current_outcome: &str) -> bool {
    current_outcome != "pending"
}

/// tier가 채널 미러 가능한가(순수·fail-closed·§2.4-3 S8). None(무태그)·"d"·미지값은 **절대 미러 금지**
/// — Tier D(비가역·외부발행·헌법변경)는 구조적으로 채널에 도달 불가. "a"|"b"|"c"만 true.
fn tier_mirrorable(tier: Option<&str>) -> bool {
    matches!(tier, Some("a") | Some("b") | Some("c"))
}

/// V6 redact 필터(순수·§5 V6) — 아웃바운드 카드에 실릴 title·요지에서 **토큰·개인경로**를 스크럽한다.
/// 채널 계정 탈취 시에도 승인 카드 본문으로 비밀이 새지 않게 원문 전문 발송을 금지하고(원문은 로컬
/// feed 포인터), 매칭 스팬만 `[redacted]`로 치환한다. 반환 = (스크럽본, redact 발생 여부).
/// 패턴(deny-by-shape): Slack/GitHub/OpenAI/AWS 토큰 접두·장문 opaque(hex 32+·base64류 40+)·
/// bearer·홈 경로(/Users/·/home/·C:\Users\). 오탐(정상 문장 스크럽)보다 누출이 위험하므로
/// fail-closed 측(넓게 잡음)이되 일반 단어·짧은 토큰은 보존한다(길이 하한으로 구분).
pub(crate) fn redact(s: &str) -> (String, bool) {
    static PATS: OnceLock<Vec<Regex>> = OnceLock::new();
    let pats = PATS.get_or_init(|| {
        [
            // Slack: xoxb-/xoxp-/xoxa-/xoxr-/xoxs- 등 + 하이픈 세그먼트.
            r"xox[baprs]-[A-Za-z0-9-]{8,}",
            // OpenAI sk-, GitHub ghp_/gho_/ghs_/ghr_/github_pat_, Google AIza.
            r"sk-[A-Za-z0-9_-]{16,}",
            r"gh[pousr]_[A-Za-z0-9]{20,}",
            r"github_pat_[A-Za-z0-9_]{20,}",
            r"AIza[A-Za-z0-9_-]{20,}",
            // AWS access key id.
            r"AKIA[0-9A-Z]{16}",
            // Bearer 토큰.
            r"(?i)bearer\s+[A-Za-z0-9._-]{16,}",
            // JWT(3 base64url 세그먼트).
            r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
            // 홈/사용자 경로(개인정보) — 뒤 세그먼트까지 삼킨다.
            r"/Users/[^/\s]+(?:/[^\s]*)?",
            r"/home/[^/\s]+(?:/[^\s]*)?",
            r"[Cc]:\\Users\\[^\\\s]+(?:\\[^\s]*)?",
            // 장문 opaque hex(32+) — 시크릿/해시 유출 방어(짧은 hex는 보존).
            r"\b[0-9a-fA-F]{32,}\b",
            // 장문 opaque base64url류(40+, 하이픈/언더스코어 포함) — 일반 단어(공백 분절)와 구분.
            r"\b[A-Za-z0-9_-]{40,}\b",
        ]
        .iter()
        .filter_map(|p| Regex::new(p).ok())
        .collect()
    });
    let mut out = s.to_string();
    let mut hit = false;
    for re in pats {
        if re.is_match(&out) {
            hit = true;
            out = re.replace_all(&out, "[redacted]").into_owned();
        }
    }
    (out, hit)
}

/// V7 일일 상한 키(순수) — epoch 초를 로컬 날짜 `YYYY-MM-DD` 문자열로. 상한은 로컬 하루 단위.
fn local_date(ts: f64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts as i64, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".into())
}

/// V4 쿨다운 활성 판정(순수) — 만료 ts가 현재보다 미래면 쿨다운 중.
fn cooldown_active(cooldown_until: f64, now: f64) -> bool {
    cooldown_until > now
}

/// V7 상한 도달 판정(순수) — 오늘 allow 건수가 상한 이상이면 추가 원격 allow 금지(fail-closed).
fn cap_reached(count: u64, cap: u64) -> bool {
    count >= cap
}

/// inbox 재배달 대상 판정(순수·테스트 핀) — new는 즉시, injected는 TTL 초과 un-acked면 재주입.
/// 실경로(deliver_new_inbox·redeliver_unacked)는 동일 규칙을 SQL WHERE로 집행한다(등가 계약 박제).
#[allow(dead_code)] // 계약 문서화 순수 술어 — SQL 집행과 동형(state.rs is_reusable 선례).
fn redeliver_due(state: &str, injected_ts: Option<f64>, now: f64, ttl: f64) -> bool {
    match state {
        "new" => true,
        "injected" => injected_ts.map(|t| now - t >= ttl).unwrap_or(false),
        _ => false,
    }
}

/// 채널 인바운드 미신뢰 텍스트 살균(C1·순수) — 봉투 조립 전 ESC·C0 제어·CR·DEL을 제거한다.
/// bracketed-paste 종료 시퀀스(`\x1b[201~`)나 CR(`\r`)이 채널 text에 섞이면, master(무승인) PTY에
/// 붙여넣기가 조기 종료되어 이후 바이트가 실제 키입력·조기 제출되는 경계 붕괴가 난다(state.rs 주입은
/// `\x1b[200~{text}\x1b[201~`+`\r`). 여기서 미신뢰 text의 위험 바이트를 봉투 진입 전에 없앤다.
/// 보존: HT(`\t`)·LF(`\n`)·인쇄 가능 문자(한글·이모지 등 U+0020 이상, DEL 제외). 제거: 그 외 C0(0x00-0x1F
/// 중 \t·\n 제외 — CR·ESC 포함)·DEL(0x7F)·C1(0x80-0x9F, 8비트 CSI `\u{9b}`·NEL `\u{85}` 포함)·
/// U+2028(LS)·U+2029(PS). 8비트 C1을 CSI로 해석하는 수신 터미널에서 bracketed-paste 조기 종료를 막는다.
/// 화이트리스트가 아니라 범위검사면 C1·LS/PS가 새어 키입력 주입이 되므로 명시 제외한다(MED-1 감사).
/// 채널 전용 살균 — 공유 WriteReq::Inject·cys send 신뢰 경로는 절대 건드리지 않는다(회귀 방지·§C1).
fn sanitize_inbound_text(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            c == '\n'
                || c == '\t'
                || (c >= ' '
                    && c != '\u{7f}'
                    && !('\u{80}'..='\u{9f}').contains(&c)
                    && c != '\u{2028}'
                    && c != '\u{2029}')
        })
        .collect()
}

/// 봉투 문자열: `[CH:<channel>|<sender>|<HH:MM>|#<inbox_id>] <text>` (+재배달 표기).
/// ★(0.14.42 · 설계 H3) 배달 경로는 [`envelope_at`] 을 쓴다 — 이 판(지연 표기 없음 = 종전 봉투)은 살균·봉투 계약
/// 검체와 '600s 미만 byte-identical' 대조의 기준이다(`redeliver_due` 와 같은 계약 문서화 선례).
#[allow(dead_code)]
fn envelope(channel: &str, sender: &str, ts: f64, inbox_id: i64, redelivered: bool, text: &str) -> String {
    envelope_at(channel, sender, ts, inbox_id, redelivered, text, None)
}

/// ★(0.14.42 · 설계 H3) 지연 표기(순수) — 주입 시각 − 접수 시각 ≥ [`INBOX_LAG_MARK_SECS`] 이면
/// ` (지연 N분 · 접수 MM-DD HH:MM)`. 봉투의 `%H:%M` 만으로는 어제 지시가 방금 온 것처럼 읽힌다.
fn inbox_lag_mark(created_ts: f64, now: f64) -> Option<String> {
    use chrono::TimeZone;
    let lag = now - created_ts;
    if !(lag >= INBOX_LAG_MARK_SECS) {
        return None; // 미만·NaN 은 표기 없음(byte-identical)
    }
    let mins = (lag / 60.0).floor();
    let at = chrono::Local
        .timestamp_opt(created_ts as i64, 0)
        .single()
        .map(|dt| dt.format("%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "--".into());
    Some(format!(" (지연 {mins}분 · 접수 {at})"))
}

/// 봉투 + (주입 시각 `lag_now` 가 있으면) 지연 표기. `lag_now = None` 은 종전 봉투 그대로다.
fn envelope_at(
    channel: &str,
    sender: &str,
    ts: f64,
    inbox_id: i64,
    redelivered: bool,
    text: &str,
    lag_now: Option<f64>,
) -> String {
    // C1: 채널에서 온 미신뢰 text·channel·sender를 봉투에 넣기 직전 동일 불변식으로 살균한다
    // (ESC/C0/C1/LS/PS 유입 0). text만 살균하고 channel·sender는 미살균이면 같은 봉투에
    // 제어시퀀스가 보간되는 경계 붕괴가 난다(LOW-1 감사). sender는 char 단위 truncate 전에 살균한다.
    let text = sanitize_inbound_text(text);
    let channel = sanitize_inbound_text(channel);
    let sender = sanitize_inbound_text(sender);
    let short: String = if sender.chars().count() > SENDER_MAXLEN {
        let head: String = sender.chars().take(SENDER_MAXLEN).collect();
        format!("{head}…")
    } else {
        sender
    };
    let hhmm = {
        use chrono::TimeZone;
        chrono::Local
            .timestamp_opt(ts as i64, 0)
            .single()
            .map(|dt| dt.format("%H:%M").to_string())
            .unwrap_or_else(|| "--:--".into())
    };
    let mark = if redelivered { " (재배달)" } else { "" };
    let lag = lag_now.and_then(|now| inbox_lag_mark(ts, now)).unwrap_or_default();
    format!("[CH:{channel}|{short}|{hhmm}|#{inbox_id}]{mark}{lag} {text}")
}

fn p_str(params: &Value, key: &str) -> Option<String> {
    params.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}
fn p_i64(params: &Value, key: &str) -> Option<i64> {
    params
        .get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}
fn p_f64(params: &Value, key: &str) -> Option<f64> {
    params
        .get(key)
        .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

/// pid가 속한 프로세스 그룹(unix). 브리지 스폰 그룹 소속 검증(§2.1-3 pid 핀)에 쓴다.
#[cfg(unix)]
fn pgid_of(pid: u32) -> Option<i32> {
    let r = unsafe { libc::getpgid(pid as libc::pid_t) };
    if r < 0 {
        None
    } else {
        Some(r as i32)
    }
}
#[cfg(windows)]
fn pgid_of(_pid: u32) -> Option<i32> {
    None // Windows pid-핀은 C1 WINFIX에서 대칭화 — C0은 토큰 단독(문서화).
}

/// pid 생존 프로브 — 단일 정의처 state::pid_alive 위임(전 OS 실측 · unix=kill(pid,0),
/// windows=OpenProcess+WaitForSingleObject). 자가치유(respawn_dead_bridges)·이중 스폰 게이트·
/// channel.status alive 가 전부 이 실측 하나를 소비한다 — 판정 두 벌은 드리프트 원천.
fn pid_alive(pid: u32) -> bool {
    crate::state::pid_alive(pid)
}

// ── 브리지 스폰(cysd 스폰 자식·scoped 원장 등록·reaper 스레드로 zombie 회수) ────

/// bridge_cmd를 새 프로세스 그룹에서 스폰하고 (pid, pgid) 반환. env로 1회용 토큰·채널·소켓 주입.
/// scoped=true로 daemon 원장에 등록(shutdown_cleanup·reap_orphan_ledger 계약 재사용).
/// reaper 스레드가 wait()로 zombie를 회수하고 종료 시 registered=0 마킹+bridge.exited 발행한다.
fn spawn_bridge(
    daemon: &Arc<Daemon>,
    channel: &str,
    bridge_cmd: &str,
    token: &str,
) -> Result<(u32, i32), String> {
    use cys::SpawnPolicy;
    #[cfg(unix)]
    let mut cmd = {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(bridge_cmd);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(bridge_cmd);
        c
    };
    cmd.env("CYS_CHANNEL_TOKEN", token)
        .env("CYS_CHANNEL", channel)
        .env(cys::ENV_SOCKET, daemon.socket_path.to_string_lossy().as_ref());
    // ★U-7: 등급 `GroupScoped` — unix `setsid`(새 세션/그룹 → pgid == pid, 그룹 단위 회수 가능)
    // + Windows `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`. flag 두 개를 **한 등급값이**
    // 결정하므로, 종전 주석이 경고하던 함정(`creation_flags` 는 덮어쓰기라 `hide_console()` 을
    // 따로 부르면 그룹 flag 가 조용히 사라진다)이 구조적으로 재발하지 않는다.
    // 콘솔 창 은폐가 필요한 이유는 그대로다 — 콘솔 없는 cysd 가 띄우는 장수 브리지(cmd /C)마다
    // 검은 창이 뜬다. 이 자식은 시그널로는 안 죽고 **원장(scoped)의 pgid kill 로만** 회수된다.
    // 값 자체는 종전과 동일 — 이 커밋의 변화는 정의처 이동뿐이다(행동 무변경).
    cmd.spawn_policy(cys::ChildLifetime::GroupScoped);
    let child = cmd.spawn().map_err(|e| format!("bridge spawn failed: {e}"))?;
    let pid = child.id();
    let pgid = pid as i32; // setsid → pgid == pid(unix); windows는 pid 사용.

    // scoped 원장 등록 — surface_id=None(소유 surface 없음). reap_orphan_ledger는 surface_id
    // Some일 때만 '소유 surface 소멸' kill을 하므로 None은 pid 사망 시에만 원장에서 제거된다.
    // shutdown_cleanup(collect_scoped_for_shutdown)은 scoped 전량을 pgid로 회수 → 데몬 종료 시
    // 브리지 트리 동반 종료(§2.1-6).
    daemon.ledger.lock().unwrap().insert(
        pid,
        LedgerEntry {
            pid,
            pgid,
            cmd: format!("channel-bridge:{channel}"),
            surface_id: None,
            scoped: true,
            registered_at: now(),
            caps: None,
            health: ProcessHealth::Reusable,
        },
    );

    // reaper 스레드: 블로킹 wait()로 zombie 회수 + 종료 신호. std 스레드라 tokio 런타임 비의존
    // (RPC 동기 경로·sweep 동기 경로 어디서 스폰해도 안전).
    let d = Arc::clone(daemon);
    let ch = channel.to_string();
    let mut child = child;
    std::thread::spawn(move || {
        let _ = child.wait();
        on_bridge_exit(&d, &ch, pid);
    });
    Ok((pid, pgid))
}

/// 브리지 종료 콜백 — 현재 채널 scoped_pid가 이 pid일 때만(=새 스폰이 교체하지 않았을 때만)
/// registered=0 마킹 + channel.bridge.exited 발행. 원장 항목도 제거. 재스폰은 sweep 정책 소관.
fn on_bridge_exit(daemon: &Arc<Daemon>, channel: &str, pid: u32) {
    {
        let guard = daemon.channels.lock().unwrap();
        if let Some(conn) = guard.as_ref() {
            let cur: Option<i64> = conn
                .query_row(
                    "SELECT scoped_pid FROM channels WHERE channel=?1",
                    [channel],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten();
            if cur != Some(pid as i64) {
                return; // 이미 재스폰이 교체함 — 이 종료는 구 프로세스라 무시.
            }
            let _ = conn.execute(
                "UPDATE channels SET registered=0, updated_ts=?2 WHERE channel=?1",
                params![channel, now()],
            );
        } else {
            return;
        }
    }
    daemon.ledger.lock().unwrap().remove(&pid);
    daemon.bus.publish(
        "channel.bridge.exited",
        "channel",
        None,
        json!({"channel": channel, "pid": pid}),
    );
}

// ── RPC 위임 ─────────────────────────────────────────────────────────────────

/// dispatch에서 `channel.<sub>` 전량을 여기로 위임한다(match 비대화 방지·모듈 자기완결).
pub fn handle(daemon: &Arc<Daemon>, sub: &str, params: &Value, id: &Value, caller_pid: Option<u32>) -> Reply {
    let mut guard = daemon.channels.lock().unwrap();
    let Some(conn) = guard.as_mut() else {
        return Reply::Single(err_response(
            id,
            "channels_disabled",
            "channels module unavailable (channels.db open failed)",
        ));
    };
    let resp: Value = match sub {
        "start" => start(daemon, conn, params, id),
        "stop" => stop(daemon, conn, params, id),
        "register" => register(daemon, conn, params, id, caller_pid),
        "inbound" => inbound(daemon, conn, params, id, caller_pid),
        "outbound" => outbound(daemon, conn, params, id),
        "receipt" => receipt(daemon, conn, params, id),
        "ack" => ack(conn, params, id),
        "allow" => allow(conn, params, id),
        "allow-remote-approve" => allow_remote_approve(conn, params, id),
        "revoke" => revoke(conn, params, id),
        "lockdown" => lockdown(daemon, conn, id),
        "unlock" => unlock(daemon, conn, id),
        "status" => status(conn, id),
        other => err_response(id, "unknown_method", &format!("unknown channel method: channel.{other}")),
    };
    Reply::Single(resp)
}

fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}
fn meta_set(conn: &Connection, key: &str, val: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        params![key, val],
    )
}
fn lockdown_active(conn: &Connection) -> bool {
    meta_get(conn, "lockdown").as_deref() == Some("1")
}

/// Tier C 원격 승인 opt-in 만료 절대 ts(초). 미설정/파싱실패=0(=상시 만료·기본 OFF·§2.4-5).
fn remote_approve_until(conn: &Connection) -> f64 {
    meta_get(conn, "allow_remote_approve_until")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
}
/// 원격 승인 게이트가 지금 열려있는가 — 만료 ts가 now보다 미래일 때만. 기본 OFF(폰 분실 시 안전측).
/// 이 게이트가 닫혀있으면 **미러 발행도, interaction 승인 처리도** 하지 않는다(꺼짐=버튼 없음).
fn remote_approve_active(conn: &Connection, now: f64) -> bool {
    remote_approve_until(conn) > now
}

// ── channel.start / stop ─────────────────────────────────────────────────────

fn start(daemon: &Arc<Daemon>, conn: &mut Connection, params: &Value, id: &Value) -> Value {
    // H3: 채널은 메인 cysd 단독 소유(§2.5) — 부서 데몬은 브리지 스폰 금지(동일 봇토큰 이중
    // 게이트웨이 연결 차단). 부서 데몬은 자기 channels.db만 검사해 교차 스폰을 못 막으므로,
    // 스폰 진입점(start·register)에서 구조적으로 거부한다.
    if cys::is_dept_socket(&daemon.socket_path) {
        return err_response(
            id,
            "dept_channel_forbidden",
            "채널은 메인 cysd 단독 소유 — 부서 데몬은 브리지 스폰 불가",
        );
    }
    let Some(channel) = p_str(params, "channel") else {
        return err_response(id, "invalid_params", "missing channel");
    };
    // 동일 채널 활성 레코드 존재 시 거부(§2.1-4 이중 연결 금지).
    let existing: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT enabled, scoped_pid FROM channels WHERE channel=?1",
            [&channel],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    if let Some((1, Some(pid))) = existing {
        if pid_alive(pid as u32) {
            return err_response(
                id,
                "channel_active",
                &format!("channel '{channel}' already active (pid {pid}) — stop first"),
            );
        }
    }
    // bridge_cmd: --cmd로 신규 등록하거나 기록된 것 재사용. 둘 다 없으면 스폰 불가.
    let bridge_cmd = p_str(params, "cmd").or_else(|| {
        conn.query_row("SELECT bridge_cmd FROM channels WHERE channel=?1", [&channel], |r| r.get::<_, Option<String>>(0))
            .optional()
            .ok()
            .flatten()
            .flatten()
    });
    let Some(bridge_cmd) = bridge_cmd else {
        return err_response(id, "invalid_params", "no bridge command (pass --cmd on first start)");
    };
    let token = match random_token_hex() {
        Ok(t) => t,
        Err(e) => return err_response(id, "token_gen_failed", &e), // L2: 예측가능 폴백 금지.
    };
    let token_hash = hex_sha256(token.as_bytes());
    let (pid, pgid) = match spawn_bridge(daemon, &channel, &bridge_cmd, &token) {
        Ok(v) => v,
        Err(e) => return err_response(id, "spawn_failed", &e),
    };
    let ts = now();
    let r = conn.execute(
        "INSERT INTO channels(channel, enabled, bridge_cmd, scoped_pid, scoped_pgid, token_hash, registered, last_spawn_ts, updated_ts)
         VALUES(?1,1,?2,?3,?4,?5,0,?6,?6)
         ON CONFLICT(channel) DO UPDATE SET
            enabled=1, bridge_cmd=?2, scoped_pid=?3, scoped_pgid=?4, token_hash=?5, registered=0,
            last_spawn_ts=?6, updated_ts=?6",
        params![channel, bridge_cmd, pid as i64, pgid as i64, token_hash, ts],
    );
    if let Err(e) = r {
        // DB 반영 실패 = 브리지 생명주기를 추적 불가 → 즉시 회수(고아 방지).
        crate::governance::kill_group_or_pid(pid, pgid);
        daemon.ledger.lock().unwrap().remove(&pid);
        return err_response(id, "db_error", &format!("persist failed, bridge killed: {e}"));
    }
    // start가 명시 owner 동작이므로 이 채널의 lockdown 잔재는 없다고 보되, 전역 lockdown은
    // 명시 재개 신호로 해제하지 않는다(안전측 — lockdown 해제는 별도 owner 결정).
    ok_response(id, json!({"channel": channel, "pid": pid, "pgid": pgid, "started": true}))
}

fn stop(daemon: &Arc<Daemon>, conn: &mut Connection, params: &Value, id: &Value) -> Value {
    let Some(channel) = p_str(params, "channel") else {
        return err_response(id, "invalid_params", "missing channel");
    };
    let row: Option<(Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT scoped_pid, scoped_pgid FROM channels WHERE channel=?1",
            [&channel],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    if let Some((Some(pid), pgid)) = row {
        crate::governance::kill_group_or_pid(pid as u32, pgid.unwrap_or(pid) as i32);
        daemon.ledger.lock().unwrap().remove(&(pid as u32));
    }
    // CEO A6789 row 8: "stopped" is said only when the row reads back as stopped (a write can be skipped without an error).
    let written = conn.execute(
        "UPDATE channels SET enabled=0, registered=0, scoped_pid=NULL, scoped_pgid=NULL, updated_ts=?2 WHERE channel=?1",
        params![channel, now()],
    );
    let left_on = written.and_then(|_| {
        conn.query_row("SELECT COUNT(*) FROM channels WHERE channel=?1 AND (enabled<>0 OR registered<>0)", params![channel], |r| r.get::<_, i64>(0))
    });
    if !matches!(left_on, Ok(0)) {
        return err_response(id, "db_error", &format!("stop not recorded, the channel is still enabled: {left_on:?}"));
    }
    ok_response(id, json!({"channel": channel, "stopped": true}))
}

// ── channel.register ─────────────────────────────────────────────────────────

fn register(daemon: &Arc<Daemon>, conn: &mut Connection, params: &Value, id: &Value, caller_pid: Option<u32>) -> Value {
    // H3: 부서 데몬은 브리지를 스폰하지 않으므로 등록도 받지 않는다(메인 단독 소유·§2.5).
    if cys::is_dept_socket(&daemon.socket_path) {
        return err_response(
            id,
            "dept_channel_forbidden",
            "채널은 메인 cysd 단독 소유 — 부서 데몬은 브리지 등록 불가",
        );
    }
    let Some(channel) = p_str(params, "channel") else {
        return err_response(id, "invalid_params", "missing channel");
    };
    let Some(token) = p_str(params, "token") else {
        return err_response(id, "invalid_params", "missing token");
    };
    let row: Option<(String, Option<i64>)> = conn
        .query_row(
            "SELECT token_hash, scoped_pgid FROM channels WHERE channel=?1 AND enabled=1",
            [&channel],
            |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((token_hash, scoped_pgid)) = row else {
        return err_response(id, "not_started", &format!("channel '{channel}' is not started"));
    };
    // ① 토큰 해시 일치(§2.1-3).
    if hex_sha256(token.as_bytes()) != token_hash {
        daemon.bus.publish(
            "channel.auth.denied",
            "channel",
            None,
            json!({"channel": channel, "reason": "token mismatch", "caller_pid": caller_pid}),
        );
        return err_response(id, "auth_denied", "token mismatch");
    }
    // ② caller_pid가 스폰 pgid 소속(pid 핀). unix 전용 — windows는 토큰 단독(C1 WINFIX).
    #[cfg(unix)]
    {
        let ok = caller_pid
            .and_then(pgid_of)
            .zip(scoped_pgid)
            .map(|(cg, sg)| cg as i64 == sg)
            .unwrap_or(false);
        if !ok {
            daemon.bus.publish(
                "channel.auth.denied",
                "channel",
                None,
                json!({"channel": channel, "reason": "caller pid not in spawn process group",
                       "caller_pid": caller_pid, "scoped_pgid": scoped_pgid}),
            );
            return err_response(id, "auth_denied", "caller pid not in bridge spawn process group");
        }
    }
    #[cfg(windows)]
    let _ = scoped_pgid;
    let bridge_ver = p_str(params, "bridge_ver");
    let caps = p_str(params, "caps");
    let _ = conn.execute(
        "UPDATE channels SET registered=1, bridge_ver=?2, caps=?3, updated_ts=?4 WHERE channel=?1",
        params![channel, bridge_ver, caps, now()],
    );
    // §2.1-5 S1: 응답에 pending outbound 전량 동봉(재스폰 갭 중 발행분 재조정·outbound_id dedupe).
    let mut pending = pending_outbound(conn, &channel);
    // M6: sent 됐지만 feed가 아직 pending인 approval_prompt도 재조정(승인버튼 복원). outbound_id dedupe.
    let seen: std::collections::HashSet<i64> = pending
        .iter()
        .filter_map(|v| v.get("outbound_id").and_then(|x| x.as_i64()))
        .collect();
    pending.extend(sent_pending_approvals(daemon, conn, &channel, &seen));
    daemon.bus.publish(
        "channel.registered",
        "channel",
        None,
        json!({"channel": channel, "bridge_ver": bridge_ver, "pending": pending.len()}),
    );
    ok_response(id, json!({"channel": channel, "registered": true, "pending": pending}))
}

fn pending_outbound(conn: &Connection, channel: &str) -> Vec<Value> {
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, target, kind, body, reply_to, idempotency_key, retry_of,
                approval_feed_id, approval_nonce, approval_owner
         FROM outbound WHERE channel=?1 AND outcome='pending' ORDER BY id",
    ) {
        if let Ok(rows) = stmt.query_map([channel], |r| {
            Ok(json!({
                "outbound_id": r.get::<_, i64>(0)?,
                "target": r.get::<_, String>(1)?,
                "kind": r.get::<_, String>(2)?,
                "body": r.get::<_, String>(3)?,
                "reply_to": r.get::<_, Option<String>>(4)?,
                "idempotency_key": r.get::<_, String>(5)?,
                "retry_of": r.get::<_, Option<i64>>(6)?,
                "approval": approval_json(
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                ),
            }))
        }) {
            for row in rows.flatten() {
                out.push(row);
            }
        }
    }
    out
}

fn approval_json(feed_id: Option<String>, nonce: Option<String>, owner: Option<String>) -> Value {
    if feed_id.is_none() && nonce.is_none() && owner.is_none() {
        Value::Null
    } else {
        json!({"feed_id": feed_id, "nonce": nonce, "owner_sender_id": owner})
    }
}

/// M6: 이미 sent(비-pending)됐지만 대상 feed가 아직 pending인 approval_prompt를 register 재조정에
/// 포함시킨다(브리지 재스폰 후 승인버튼 복원). pending_outbound는 outcome='pending'만 잡아 sent 버튼을
/// 놓치는데, 그 사이 feed가 미해소면 새 브리지엔 버튼이 안 뜨고 승인이 영영 원격으로 안 온다.
/// nonce 미소각(재사용 가능) + feed pending인 행만 재-emit. outbound_id는 seen으로 dedupe.
fn sent_pending_approvals(
    daemon: &Arc<Daemon>,
    conn: &Connection,
    channel: &str,
    seen: &std::collections::HashSet<i64>,
) -> Vec<Value> {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, target, kind, body, reply_to, idempotency_key, retry_of,
                approval_feed_id, approval_nonce, approval_owner
         FROM outbound
         WHERE channel=?1 AND kind='approval_prompt' AND outcome!='pending' AND approval_nonce_used=0
         ORDER BY id",
    ) else {
        return out;
    };
    let rows = stmt.query_map([channel], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<i64>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
        ))
    });
    let Ok(rows) = rows else {
        return out;
    };
    for (oid, target, kind, body, reply_to, key, retry_of, feed, nonce, owner) in rows.flatten() {
        if seen.contains(&oid) {
            continue; // pending_outbound에 이미 포함(중복 방지).
        }
        // feed가 여전히 pending일 때만 버튼 복원(해소된 것은 재렌더 불필요).
        let feed_pending = feed
            .as_deref()
            .map(|f| daemon.feed_item_pending(f))
            .unwrap_or(false);
        if !feed_pending {
            continue;
        }
        out.push(json!({
            "outbound_id": oid, "target": target, "kind": kind, "body": body,
            "reply_to": reply_to, "idempotency_key": key, "retry_of": retry_of,
            "approval": approval_json(feed, nonce, owner),
        }));
    }
    out
}

// ── 승인 미러(§2.4·§2.6 O9) — feed.push/aging 시 tier≤C·게이트 ON이면 채널 버튼 발행 ──────

/// 미러 버튼 본문: 제목·요지(절단)·feed_id·유효기간. nonce는 표시 텍스트가 아니라 outbound
/// approval_* 원장·이벤트 payload(버튼 custom_id)로만 흐른다(§2.3 각인).
fn mirror_body(title: &str, summary: &str, feed_id: &str, until: f64) -> String {
    // V6: title·요지를 카드 조립 전 redact 필터 경유(토큰·개인경로 스크럽). redact 후 절단해
    // 창 안에 남은 비밀도 스크럽되게 한다(절단 후 redact면 창 경계의 비밀이 샐 수 있음).
    let (title_r, hit_t) = redact(title);
    let (summary_r, hit_s) = redact(summary);
    let redacted = hit_t || hit_s;
    let s: String = summary_r.chars().take(SUMMARY_MAXLEN).collect();
    let ell = if summary_r.chars().count() > SUMMARY_MAXLEN { "…" } else { "" };
    let title = title_r.as_str();
    // redact 발생 시 원문은 로컬 feed 전용임을 명시(§5 V6: 원문=로컬 패널 포인터).
    let note = if redacted { "\n(민감정보 가림 — 전문은 로컬 cys 패널 확인)" } else { "" };
    let hhmm = {
        use chrono::TimeZone;
        chrono::Local
            .timestamp_opt(until as i64, 0)
            .single()
            .map(|dt| dt.format("%H:%M").to_string())
            .unwrap_or_else(|| "--:--".into())
    };
    format!("[승인 요청] {title}\n{s}{ell}\nfeed:{feed_id}\n(원격 승인 버튼 · 유효 ~{hhmm}){note}")
}

/// 한 (채널,owner)에 approval_prompt 미러 1건을 멱등 발행한다(§2.6 O9: feed당 1버튼).
/// idempotency_key=`approval:<feed_id>:<owner>` — 재호출(aging)은 기존 행 존재로 skip(중복 버튼 0).
/// 신규 발행 시 32B hex nonce 단회를 outbound 원장에 각인하고 channel.outbound.<ch> 이벤트를 낸다
/// (pause 중이면 행만 남기고 이벤트 동결 — resume_flush가 재발행·outbound() 정책과 동형).
fn mirror_one(daemon: &Arc<Daemon>, conn: &Connection, channel: &str, owner: &str, feed_id: &str, body: &str) {
    let key = format!("approval:{feed_id}:{owner}");
    let exists = conn
        .query_row(
            "SELECT 1 FROM outbound WHERE channel=?1 AND idempotency_key=?2",
            params![channel, key],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if exists {
        return; // 이미 미러됨 — 중복 버튼 금지(aging은 갱신이지 신규 발행 아님).
    }
    // L2: nonce 생성 실패 시 예측가능 폴백 금지 — 미러를 건너뛴다(약한 nonce 버튼 발행 방지).
    let Ok(nonce) = random_token_hex() else {
        return;
    };
    let ts = now();
    if conn
        .execute(
            "INSERT INTO outbound(channel, target, kind, body, reply_to, idempotency_key, retry_of, outcome,
                                  approval_feed_id, approval_nonce, approval_owner, approval_nonce_used, created_ts, updated_ts)
             VALUES(?1,?2,'approval_prompt',?3,NULL,?4,NULL,'pending',?5,?6,?2,0,?7,?7)",
            params![channel, owner, body, key, feed_id, nonce, ts],
        )
        .is_err()
    {
        return;
    }
    let oid = conn.last_insert_rowid();
    let _ = conn.execute("UPDATE channels SET last_out_ts=?2 WHERE channel=?1", params![channel, ts]);
    if !daemon.paused.load(std::sync::atomic::Ordering::Relaxed) {
        daemon.bus.publish(
            &format!("channel.outbound.{channel}"),
            "channel",
            None,
            json!({"outbound_id": oid, "channel": channel, "target": owner, "kind": "approval_prompt",
                   "body": body, "reply_to": Value::Null, "idempotency_key": key, "retry_of": Value::Null,
                   "approval": {"feed_id": feed_id, "nonce": nonce, "owner_sender_id": owner}}),
        );
    }
}

/// 승인 미러 진입점 — feed.push·aging에서 호출. **fail-closed 2중 게이트**:
/// ① tier≤C(a|b|c)만(무태그/D 차단) ② 원격승인 게이트 ON(OFF면 버튼 없음이 안전측). 둘 다 통과 시
/// enabled+registered 채널의 owner allowlist마다 멱등 미러(§2.4·§2.6 O9). 데몬 lock: channels만
/// 잡는다(호출자는 feed_items 락을 이미 해제 — lock-order 안전).
pub fn mirror_approval(daemon: &Arc<Daemon>, feed_id: &str, title: &str, summary: &str, tier: Option<&str>) {
    if !tier_mirrorable(tier) {
        return; // ① tier fail-closed — 무태그/D는 절대 미러 금지.
    }
    let mut guard = daemon.channels.lock().unwrap();
    let Some(conn) = guard.as_mut() else {
        return;
    };
    if !remote_approve_active(conn, now()) {
        return; // ② 원격승인 게이트 OFF — 미러 발행 자체 금지.
    }
    let until = remote_approve_until(conn);
    // (채널, owner) 쌍을 먼저 수집(prepared stmt 대여 종료) 후 삽입 — borrow 충돌 회피.
    let channels: Vec<String> = conn
        .prepare("SELECT channel FROM channels WHERE enabled=1 AND registered=1")
        .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
        .unwrap_or_default();
    let mut targets: Vec<(String, String)> = Vec::new();
    for ch in &channels {
        let owners: Vec<String> = conn
            .prepare("SELECT sender_id FROM allowlist WHERE channel=?1")
            .and_then(|mut s| s.query_map([ch], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
            .unwrap_or_default();
        for o in owners {
            targets.push((ch.clone(), o));
        }
    }
    let body = mirror_body(title, summary, feed_id, until);
    for (ch, owner) in targets {
        mirror_one(daemon, conn, &ch, &owner, feed_id, &body);
    }
}

// ── channel.inbound — inbox-first 내구 퍼널(§2.2 ①~⑤) ─────────────────────────

fn inbound(daemon: &Arc<Daemon>, conn: &mut Connection, params: &Value, id: &Value, caller_pid: Option<u32>) -> Value {
    let Some(channel) = p_str(params, "channel") else {
        return err_response(id, "invalid_params", "missing channel");
    };
    let Some(idempotency_key) = p_str(params, "idempotency_key") else {
        return err_response(id, "invalid_params", "missing idempotency_key");
    };
    let text = p_str(params, "text").unwrap_or_default();
    let sender_id = p_str(params, "sender_id").unwrap_or_default();
    let sender_kind = p_str(params, "sender_kind").unwrap_or_else(|| "user".into());
    let peer = p_str(params, "peer");
    let msg_ref = p_str(params, "msg_ref");
    let ts = p_f64(params, "ts").unwrap_or_else(now);
    // body_hash: 브리지 제공값 우선, 없으면 text로 산출(계약 명세 — S3).
    let body_hash = p_str(params, "body_hash").unwrap_or_else(|| hex_sha256(text.as_bytes()));

    // lockdown 중이면 인바운드 전면 차단(§2.4-5).
    if lockdown_active(conn) {
        return err_response(id, "locked", "channel layer is in lockdown");
    }

    // ── ① 인가: 채널 enabled+registered + caller_pid가 스폰 pgid 소속(pid 핀) ──
    let auth: Option<(i64, i64, Option<i64>)> = conn
        .query_row(
            "SELECT enabled, registered, scoped_pgid FROM channels WHERE channel=?1",
            [&channel],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((enabled, registered, scoped_pgid)) = auth else {
        return err_response(id, "not_registered", &format!("channel '{channel}' unknown"));
    };
    if enabled != 1 || registered != 1 {
        return err_response(id, "not_registered", &format!("channel '{channel}' not registered/enabled"));
    }
    #[cfg(unix)]
    {
        let ok = caller_pid
            .and_then(pgid_of)
            .zip(scoped_pgid)
            .map(|(cg, sg)| cg as i64 == sg)
            .unwrap_or(false);
        if !ok {
            daemon.bus.publish(
                "channel.auth.denied",
                "channel",
                None,
                json!({"channel": channel, "reason": "inbound caller not in bridge group",
                       "caller_pid": caller_pid}),
            );
            return err_response(id, "auth_denied", "inbound caller pid not in bridge spawn process group");
        }
    }
    #[cfg(windows)]
    let _ = (caller_pid, scoped_pgid);

    // ── 승인 버튼 클릭(interaction) 분기(§2.4-4·§2.7) — 브리지 인가를 통과한 뒤에만.
    // kind=interaction이면 inbox 퍼널이 아니라 nonce 3중 검증 경로로 간다(원격 승인 해소).
    if p_str(params, "kind").as_deref() == Some("interaction") {
        return verify_interaction(daemon, conn, &channel, params, id);
    }

    // 이하 판정·적재는 단일 트랜잭션(dedupe check+insert 원자성).
    let tx = match conn.transaction() {
        Ok(t) => t,
        Err(e) => return err_response(id, "db_error", &e.to_string()),
    };

    // ── ② dedupe: 같은 (channel, key) 존재 시 body_hash 비교 ──
    let prior: Option<(String, String)> = tx
        .query_row(
            "SELECT body_hash, verdict FROM inbound WHERE channel=?1 AND idempotency_key=?2",
            params![channel, idempotency_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    if let Some((prior_hash, prior_verdict)) = prior {
        if prior_hash == body_hash {
            let _ = tx.commit();
            return ok_response(id, json!({"action": "dup", "verdict": prior_verdict}));
        } else {
            let _ = tx.commit();
            // 같은 키·다른 해시 = 조용한 드롭 금지, 경보(S3·O11).
            daemon.bus.publish(
                "channel.dedup.conflict",
                "channel",
                None,
                json!({"channel": channel, "idempotency_key": idempotency_key,
                       "prior_hash": prior_hash, "new_hash": body_hash}),
            );
            return err_response(id, "dedup_conflict", "same idempotency_key with different body_hash");
        }
    }

    // ── ③ owner-only fail-closed: allowlist(channel, sender_id) 존재해야 통과 ──
    // M9: owner-only를 봇루프보다 **앞**에 둔다 — 비owner sender는 loopwin 행조차 만들지 못하게
    // 즉시 deny(자원 절약·원장 무한성장 완화). 봇루프는 인가된 sender에만 적용된다.
    let allowed: bool = tx
        .query_row(
            "SELECT 1 FROM allowlist WHERE channel=?1 AND sender_id=?2",
            params![channel, sender_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if !allowed {
        let _ = tx.execute(
            "INSERT INTO inbound(channel, idempotency_key, body_hash, sender_id, sender_kind, peer, msg_ref, ts, verdict)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'denied')",
            params![channel, idempotency_key, body_hash, sender_id, sender_kind, peer, msg_ref, ts],
        );
        let _ = tx.execute(
            "UPDATE channels SET last_in_ts=?2 WHERE channel=?1",
            params![channel, ts],
        );
        let _ = tx.commit();
        daemon.bus.publish(
            "channel.auth.denied",
            "channel",
            None,
            json!({"channel": channel, "sender_id": sender_id, "reason": "not in owner allowlist"}),
        );
        return ok_response(id, json!({"action": "deny", "reason": "sender not in owner allowlist"}));
    }

    // ── ④ 봇루프: (인가된) sender_kind=bot이면 20건/60s 슬라이딩 윈도우 ──
    if sender_kind == "bot" {
        let _ = tx.execute(
            "INSERT INTO loopwin(channel, sender_id, ts) VALUES(?1,?2,?3)",
            params![channel, sender_id, ts],
        );
        let cnt: u64 = tx
            .query_row(
                "SELECT COUNT(*) FROM loopwin WHERE channel=?1 AND sender_id=?2 AND ts >= ?3",
                params![channel, sender_id, ts - LOOP_WINDOW_SECS],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if loop_suppressed(cnt, LOOP_LIMIT) {
            let _ = tx.execute(
                "INSERT INTO inbound(channel, idempotency_key, body_hash, sender_id, sender_kind, peer, msg_ref, ts, verdict)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'loop_suppressed')",
                params![channel, idempotency_key, body_hash, sender_id, sender_kind, peer, msg_ref, ts],
            );
            let _ = tx.commit();
            daemon.bus.publish(
                "channel.loop.suppressed",
                "channel",
                None,
                json!({"channel": channel, "sender_id": sender_id, "count": cnt, "limit": LOOP_LIMIT}),
            );
            return ok_response(id, json!({"action": "suppressed", "count": cnt}));
        }
    }

    // ── ⑤ inbox 적재(state=new, 단조 id) + 인바운드 원장(accepted) ──
    if tx
        .execute(
            "INSERT INTO inbox(channel, sender_id, text, state, created_ts) VALUES(?1,?2,?3,'new',?4)",
            params![channel, sender_id, text, ts],
        )
        .is_err()
    {
        return err_response(id, "db_error", "inbox insert failed");
    }
    let inbox_id = tx.last_insert_rowid();
    let _ = tx.execute(
        "INSERT INTO inbound(channel, idempotency_key, body_hash, sender_id, sender_kind, peer, msg_ref, ts, verdict)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'accepted')",
        params![channel, idempotency_key, body_hash, sender_id, sender_kind, peer, msg_ref, ts],
    );
    let _ = tx.execute(
        "UPDATE channels SET last_in_ts=?2 WHERE channel=?1",
        params![channel, ts],
    );
    if let Err(e) = tx.commit() {
        return err_response(id, "db_error", &e.to_string());
    }

    // 즉시 배달 시도(master 가용+비-quiescing이면 주입, 아니면 queued 유지).
    let res = deliver_new_inbox_with(daemon, conn);
    let action = if res.delivered.contains(&inbox_id) { "delivered" } else { "queued" };
    let evt = if action == "delivered" { "channel.message" } else { "channel.message.queued" };
    let mut payload = json!({"channel": channel, "inbox_id": inbox_id, "sender_id": sender_id});
    // ★(0.14.52 · S-a C6b) `delivered` keeps its wire meaning (handed to the master's writer) for external bridges; the
    //   writer's verdict follows as `channel.message.written` / `.write_refused` / `.write_partial` with this request id.
    let request_id = res.requests.iter().find(|(i, _)| *i == inbox_id).map(|(_, r)| r.clone());
    if let (Some(r), Some(obj)) = (&request_id, payload.as_object_mut()) {
        obj.insert("written".into(), json!("pending"));
        obj.insert("request_id".into(), json!(r));
    }
    // ★(0.14.42 · 설계 H3) 보류 사유(가산 키) — 모달·초안·사람 입력·셸 단독·master 부재 등.
    if action == "queued" {
        if let (Some(h), Some(obj)) = (res.hold, payload.as_object_mut()) {
            obj.insert("hold_reason".into(), json!(h.reason()));
        }
    }
    daemon.bus.publish(evt, "channel", None, payload);
    let mut reply = json!({"action": action, "inbox_id": inbox_id});
    if let (Some(r), Some(obj)) = (request_id, reply.as_object_mut()) {
        obj.insert("written".into(), json!("pending"));
        obj.insert("request_id".into(), json!(r));
    }
    ok_response(id, reply)
}

// ── V4/V7 원격 승인 브루트·상한 원장 헬퍼(§5) ────────────────────────────────

/// V4: (채널,sender) 연속 검증실패 1 증가. 임계 도달 시 쿨다운 설정+카운터 리셋(만료 후 새 슬레이트).
/// 반환 = 이번 실패로 쿨다운이 발동됐는지(이벤트 표기용). 성공 해소는 reset_attempt로 0 복귀.
fn record_attempt_failure(conn: &Connection, channel: &str, sender_id: &str, now: f64) -> bool {
    let _ = conn.execute(
        "INSERT INTO approval_attempts(channel, sender_id, consecutive_fails, cooldown_until, updated_ts)
         VALUES(?1,?2,1,0,?3)
         ON CONFLICT(channel,sender_id) DO UPDATE SET consecutive_fails=consecutive_fails+1, updated_ts=?3",
        params![channel, sender_id, now],
    );
    let fails: u64 = conn
        .query_row(
            "SELECT consecutive_fails FROM approval_attempts WHERE channel=?1 AND sender_id=?2",
            params![channel, sender_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
        .max(0) as u64;
    if fails >= SENDER_COOLDOWN_FAIL_THRESHOLD {
        let _ = conn.execute(
            "UPDATE approval_attempts SET consecutive_fails=0, cooldown_until=?3, updated_ts=?4
             WHERE channel=?1 AND sender_id=?2",
            params![channel, sender_id, now + SENDER_COOLDOWN_SECS, now],
        );
        return true;
    }
    false
}

/// V4: 성공 해소 시 (채널,sender) 연속실패·쿨다운을 0으로 리셋(연속성 판정 — 성공이 브루트 의심 해제).
fn reset_attempt(conn: &Connection, channel: &str, sender_id: &str, now: f64) {
    let _ = conn.execute(
        "UPDATE approval_attempts SET consecutive_fails=0, cooldown_until=0, updated_ts=?3
         WHERE channel=?1 AND sender_id=?2",
        params![channel, sender_id, now],
    );
}

/// V4: (채널,sender) 현재 쿨다운 만료 ts(없으면 0.0). cooldown_active와 함께 진입 게이트에서 쓴다.
fn attempt_cooldown_until(conn: &Connection, channel: &str, sender_id: &str) -> f64 {
    conn.query_row(
        "SELECT cooldown_until FROM approval_attempts WHERE channel=?1 AND sender_id=?2",
        params![channel, sender_id],
        |r| r.get::<_, f64>(0),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or(0.0)
}

/// V7: 로컬 날짜 day의 원격 allow 건수(행이 없으면 0). 읽지 못하면 Err — 호출자는 거부한다(CEO A6789 row 9).
fn daily_allow_count(conn: &Connection, day: &str) -> rusqlite::Result<u64> {
    conn.query_row(
        "SELECT allow_count FROM remote_approve_daily WHERE day=?1",
        params![day],
        |r| r.get::<_, i64>(0),
    )
    .optional()
    .and_then(|n| match n {
        None => Ok(0),
        Some(n) => u64::try_from(n).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, n)),
    })
}

/// V7: 로컬 날짜 day의 원격 allow 건수 +1. 결정을 적용하기 **전에** 자리를 잡는다: 못 쓰면 거부, 재기동해도 상한이 늘지 않는다.
fn bump_daily_allow(conn: &Connection, day: &str, now: f64) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO remote_approve_daily(day, allow_count, updated_ts) VALUES(?1,1,?2)
         ON CONFLICT(day) DO UPDATE SET allow_count=allow_count+1, updated_ts=?2",
        params![day, now],
    )
}

// ── 승인 버튼 interaction 검증(§2.4-4) — nonce 3중 + 게이트 + allow-once ─────────

/// 브리지가 보고한 버튼 클릭을 검증해 원격 승인을 해소한다. 순서(각 실패는 구분된 사유+이벤트):
/// ★V4 쿨다운(연속 실패 sender 속도제한) ⓪ 게이트 ON(allow-remote-approve 유효) ① sender=owner
/// allowlist ② decision∈{allow,deny} ③ nonce 실재+feed 일치+미사용+owner 바인딩 ④ feed_id 실재·pending
/// ★V7 일일 allow 상한(초과 시 로컬 강등) ⑤ nonce 원자 소각(재생 차단) ⑥ feed reply 경로로 해소 →
/// channel.approval.resolved. allow는 allow-once만(단회 nonce가 강제).
/// 거부는 2종: **fail_deny**(위조·미인가 시도 = V4 연속실패 계수) vs **soft_deny**(정책·게이트·상한·레이스
/// = 정당 owner거나 무해 → 비계수, 정당 owner 락아웃 방지). 성공 해소는 카운터 리셋(+allow는 상한 +1).
fn verify_interaction(daemon: &Arc<Daemon>, conn: &Connection, channel: &str, params: &Value, id: &Value) -> Value {
    let sender_id = p_str(params, "sender_id").unwrap_or_default();
    let Some(feed_id) = p_str(params, "feed_id") else {
        return err_response(id, "invalid_params", "missing feed_id");
    };
    let Some(nonce) = p_str(params, "nonce") else {
        return err_response(id, "invalid_params", "missing nonce");
    };
    let decision = p_str(params, "decision").unwrap_or_default();
    let now_ts = now();

    // 거부 헬퍼 — 이벤트 발행 + interaction_denied 결과(브리지가 ephemeral 회신).
    let publish_denied = |reason: &str, cooldown_tripped: bool| {
        daemon.bus.publish(
            "channel.approval.denied",
            "channel",
            None,
            json!({"channel": channel, "feed_id": feed_id, "sender_id": sender_id,
                   "reason": reason, "cooldown_tripped": cooldown_tripped}),
        );
    };
    // fail_deny: 위조·미인가 시도 — V4 연속실패 카운터 증가(임계 도달 시 쿨다운 발동).
    let fail_deny = |reason: &str| -> Value {
        let tripped = record_attempt_failure(conn, channel, &sender_id, now_ts);
        publish_denied(reason, tripped);
        ok_response(id, json!({"action": "interaction_denied", "reason": reason}))
    };
    // soft_deny: 정책·게이트·상한·무해 레이스 — 비계수(정당 owner 락아웃·brute 오탐 방지).
    let soft_deny = |reason: &str| -> Value {
        publish_denied(reason, false);
        ok_response(id, json!({"action": "interaction_denied", "reason": reason}))
    };

    // ★V4 진입 게이트: sender가 쿨다운 중이면 즉시 비계수 거부(가장 저렴·게이트 상태 비노출).
    if cooldown_active(attempt_cooldown_until(conn, channel, &sender_id), now_ts) {
        return soft_deny("sender_cooldown");
    }
    // ⓪ 원격 승인 게이트(OFF면 버튼 무효 — 폰 분실 안전측). 비계수(owner 정책).
    if !remote_approve_active(conn, now_ts) {
        return soft_deny("remote_approve_off");
    }
    // ① sender=owner allowlist(fail-closed). 미인가 sender = fail 계수(V1·V4 브루트 주표적).
    let is_owner = conn
        .query_row(
            "SELECT 1 FROM allowlist WHERE channel=?1 AND sender_id=?2",
            params![channel, sender_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if !is_owner {
        return fail_deny("not_owner");
    }
    // ② decision 화이트리스트(allow|deny만 — allow-always 등 불가). 변조 = fail 계수.
    if decision != "allow" && decision != "deny" {
        return fail_deny("bad_decision");
    }
    // ③ nonce 실재 + feed 일치 + 미사용 + owner 바인딩(다른 owner의 nonce 도용 차단).
    let row: Option<(i64, String, i64, Option<String>)> = conn
        .query_row(
            "SELECT id, approval_feed_id, approval_nonce_used, approval_owner
             FROM outbound WHERE channel=?1 AND approval_nonce=?2 AND kind='approval_prompt'",
            params![channel, nonce],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten();
    let Some((oid, row_feed, used, owner)) = row else {
        return fail_deny("nonce_invalid"); // V4 브루트 주표적 — 축약 오타·비존재 nonce.
    };
    if row_feed != feed_id {
        return fail_deny("nonce_feed_mismatch");
    }
    if used != 0 {
        return soft_deny("nonce_used"); // 유효 nonce 재생·double-click — 창은 valid, brute 아님(비계수).
    }
    if owner.as_deref() != Some(sender_id.as_str()) {
        return fail_deny("owner_mismatch"); // 타 owner nonce 도용 = 미인가(계수).
    }
    // ④ feed_id 실재·pending(해소 대상이 살아있어야 함). M8: feed_items 직접 순회 대신 캡슐 헬퍼.
    if !daemon.feed_item_pending(&feed_id) {
        return soft_deny("feed_not_pending"); // 유효 creds·stale feed — brute 아님(비계수).
    }
    // ★V7 일일 원격 allow 상한 — nonce 소각 前 검사(초과 시 소각·해소 없이 pending 유지=로컬 강등).
    // allow만 계수·검사(deny 해소는 안전측이라 상한 비적용). soft_deny(정당 owner·비계수).
    if decision == "allow" {
        let day = local_date(now_ts);
        let n = match daily_allow_count(conn, &day) {
            Err(_) => return soft_deny("daily_cap_unreadable"),
            Ok(n) if cap_reached(n, REMOTE_APPROVE_DAILY_CAP) => return soft_deny("daily_cap"),
            Ok(n) => n,
        };
        // The slot is taken before the nonce is burned or the item resolved, and must read back one higher; a later
        // refusal leaves it counted.
        let booked = bump_daily_allow(conn, &day, now_ts).and_then(|_| daily_allow_count(conn, &day));
        if !matches!(booked, Ok(m) if m == n + 1) {
            return soft_deny("daily_cap_unwritable");
        }
    }
    // ⑤ nonce 원자 소각(WHERE used=0 → 0행이면 동시 재생이 이미 태움 = 재생 차단).
    let burned = conn
        .execute(
            "UPDATE outbound SET approval_nonce_used=1, updated_ts=?2 WHERE id=?1 AND approval_nonce_used=0",
            params![oid, now_ts],
        )
        .unwrap_or(0);
    if burned == 0 {
        return soft_deny("nonce_race"); // 동시 소각 레이스 — 창은 valid였음(비계수).
    }
    // ⑥ 기존 feed reply 경로로 해소(pending→resolved·대기 pusher wake·feed.item.resolved).
    match daemon.resolve_feed_item(&feed_id, &decision) {
        Some(_) => {
            // 성공 = brute 의심 해제 → V4 카운터 리셋. allow면 V7 일일 상한 +1(소각~bump 사이 동시
            // allow 경합의 off-by-one 초과는 허용 — 상한은 soft 폭발반경 제한이라 정밀 원자성 불요).
            reset_attempt(conn, channel, &sender_id, now_ts);
            daemon.bus.publish(
                "channel.approval.resolved",
                "channel",
                None,
                json!({"channel": channel, "feed_id": feed_id, "sender_id": sender_id, "decision": decision}),
            );
            ok_response(id, json!({"action": "approval_resolved", "feed_id": feed_id, "decision": decision}))
        }
        // 소각~해소 사이 레이스로 feed가 사라짐(다른 경로가 해소) — nonce는 이미 태워 안전(비계수).
        None => soft_deny("feed_gone"),
    }
}

// ── inbox 배달기(§2.2 배달 상태기계) ─────────────────────────────────────────

/// master surface가 (a) resolve_role 성공 (b) quiescing 아님 (c) 데몬 non-paused 이면 그
/// surface_id, 아니면 None.
fn deliverable_master(daemon: &Arc<Daemon>) -> Option<u64> {
    // pause(kill-switch) 게이트(§2.6 O5): pause 중엔 inbox 주입을 동결한다(적재·inbound 판정은
    // 계속=유실 0). outbound 이벤트 발행 동결과 짝이며, resume 시 resume_flush가 드레인한다.
    if daemon.paused.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let sid = {
        let roles = daemon.roles.lock().unwrap();
        roles.get("master").copied()?
    };
    let surface = daemon.get_surface(sid)?;
    if surface.exited.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    // quiescing 게이트(S5): 자기보고 상태가 quiescing이면 주입 보류.
    // ★(R2NC-F3) 실효 판독 — 세운 cycle-agent 가 죽었으면 여기서 풀린다(H0·H1 과 같은 함수).
    let quiescing = crate::governance::effective_quiescing_since(daemon, &surface).is_some();
    if quiescing {
        return None;
    }
    Some(sid)
}

/// ★(0.14.42 · 설계 H3) inbox 배달이 멈춘 사유 — 행은 `new` 로 남는다(영속 보류 버퍼 · 15s sweep 재시도 · FIFO 보존).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InboxHold {
    /// master 부재·pause·quiescing(종전 무기한)·exited·루프 중 교체 — `deliverable_master` 재확인 실패.
    Unavailable,
    /// 양성 관측된 하드축(셸 단독·사람 입력 30s·모달·화면 초안) 또는 판정 불능(`ProbeFailed` — 보류 방향).
    Gate(crate::governance::MachineHold),
    /// 상태 기록(UPDATE)이 실패했다 — 주입하지 않는다(기록 선행 · 재주입 루프 차단).
    WriteFailed,
    /// writer 채널 포화·닫힘 — 기록을 되돌리고 멈춘다.
    WriterBusy,
    /// ★(리뷰 F1-H3-batch-flush-stale-verdict) 배달 간격 — 이 루프가 이미 1행을 주입했거나, master 좌석 writer 가 데몬
    /// Inject 를 쓰는 중이거나 끝난 지 [`CHANNEL_ROW_GAP_MS`] 가 안 됐다(★H3 간격 경쟁: 넘긴 앞 행을 writer 가 아직 집지
    /// 않은 창 포함 — [`master_inject_settling`]). 다음 행은 간격 뒤 **새 판정**으로 나간다
    /// (후속 배달 루프 [`schedule_paced_followup`] · 없으면 15s sweep).
    Paced,
}

impl InboxHold {
    fn reason(self) -> &'static str {
        match self {
            InboxHold::Unavailable => "master_unavailable",
            InboxHold::Gate(h) => h.axis(),
            InboxHold::WriteFailed => "write_failed",
            InboxHold::WriterBusy => "writer_busy",
            InboxHold::Paced => "paced",
        }
    }
}

/// ★(0.14.42 · 설계 H3) 채널이 보는 하드축 — pause·quiescing 은 `deliverable_master` 가 종전대로(무기한) 본다.
/// busy(작업 중)는 막지 않는다(원격 steer · C0 p95<10s). 사람 입력 창은 큐 게이트와 같은 값(기본 30s).
///
/// ★(리뷰 F1-H3-batch-flush-stale-verdict) 초안 축은 **행마다** 본다. 83d67185 는 같은 루프 두 번째 행부터 초안 축을
/// 뺐다(우리 자신의 붙여넣기에 걸려 1행/15s 로 새던 현상 · 드릴 D4). 그 대신 한 루프가 보류 행 전부를 µs 간격으로
/// 판정해 writer 에 쏟았고, k번째 행의 판정→CR 이 k×(붙여넣기+500ms)로 낡았다(앞 행이 띄운 창에 뒤 행 CR — S41 HG1).
/// 이제 한 루프는 1행만 주입하고([`deliver_new_inbox_with`] 간격), 자기 붙여넣기는 H0 의 기계 소유 귀속
/// (`governance::draft_machine_owned` — writer Inject 진행 표식)이 초안에서 뺀다 — 생산자 공통 규칙이다.
fn channel_hold_axes() -> crate::governance::MachineHoldAxes {
    crate::governance::MachineHoldAxes {
        // ★(0.14.56 · PKG1-M1 · design sec 3.5 W-6) the master's queue holds the cycle's converted [RESUME]: the row stays `new`
        //   (InboxHold::Gate(Authoritative)) and a later sweep delivers it after the job.
        authoritative: true,
        shell: true,
        human: true,
        modal: true,
        draft: true,
        human_window_secs: crate::governance::queue_human_quiet_secs(),
        ..crate::governance::MachineHoldAxes::NONE
    }
}

/// ★(리뷰 F1-H3-batch-flush-stale-verdict) 채널 행 사이 최소 간격(ms) — master 좌석 writer 의 **마지막 데몬 Inject 가
/// 끝난(CR 기록) 뒤** 이만큼 지나야 다음 행을 판정한다. 앞 행을 받은 에이전트가 권한·질문 창을 띄울 틈을 판정 앞에
/// 둔다(판정은 그 뒤 화면을 본다). 20행 백로그 ≈ 20×(붙여넣기+500ms+1s) ≈ 30s(종전 1행/15s 스로틀 ≈ 5분 ·
/// 83d67185 의 일괄 ≈ 10s). 판정→CR 500ms 창(직접 주입 공통 잔여)은 행마다 남는다.
/// ★(0.14.42 · H3 간격 경쟁) 앞 행이 writer 대기열에만 있고 아직 쓰이지 않은 동안도 간격 안이다(인계 표식 — 종전은 그 창이 비었다).
const CHANNEL_ROW_GAP_MS: u64 = 1000;

/// ★(R1-F4) master 좌석 writer 가 한 Inject arm 을 이만큼 넘게 쓰고 있으면 막힌 것이다(에이전트가 stdin 을 읽지 않음 ·
/// SIGSTOP · PTY 입력 버퍼 포화). 그때는 간격 후속(500ms 재무장)을 걸지 않고 15s sweep 에 넘긴다 — 주입은 어차피 늘지
/// 않고, 종료 조건 없는 2Hz 타이머·채널 락·SQLite 조회만 남기 때문이다.
const CHANNEL_WRITER_STUCK_SECS: u64 = 10;

/// master 좌석 writer 가 데몬 Inject 를 쓰는 중이거나 끝난 지 [`CHANNEL_ROW_GAP_MS`] 가 안 됐는가(자기·타 생산자 무관).
/// ★(0.14.42 · H3 간격 경쟁) 채널이 넘긴 앞 행을 writer 가 **아직 집지 않은** 창도 포함한다
/// ([`crate::state::InjectTrack::handoff_pending`] — 종전은 writer `begin()` 부터만 재서 그 창에 뒤 행이 간격 0 으로 들어갔다).
/// 판독 순서 = 인계 표식 → `busy_within`(active → done_at) — 표식이 풀린 순간은 `done_at` 이 이어받는다.
fn master_inject_settling(surface: &crate::state::Surface) -> bool {
    surface.inject_track.handoff_pending().is_some()
        || surface
            .inject_track
            .busy_within(std::time::Duration::from_millis(CHANNEL_ROW_GAP_MS))
}

/// ★(R1-F4) master 좌석 writer 가 막혔는가 — 한 Inject arm 을 [`CHANNEL_WRITER_STUCK_SECS`] 넘게 쓰는 중이거나,
/// ★(H3 간격 경쟁) 채널이 넘긴 앞 행을 그만큼 지나도록 집어 끝내지 못했다(선행 쓰기에서 막힘). 막혔으면 간격 후속을
/// 걸지 않는다(15s sweep · `WriterBusy`) — 뒤 행을 더 넘겨도 대기열에 쌓일 뿐이고, 풀리는 순간 간격 없이 이어 쓰인다.
fn master_writer_stuck(surface: &crate::state::Surface) -> bool {
    let over = std::time::Duration::from_secs(CHANNEL_WRITER_STUCK_SECS);
    surface.inject_track.stuck_over(over) || surface.inject_track.handoff_pending().is_some_and(|age| age > over)
}

/// ★(리뷰 F1-H3-batch-flush-stale-verdict) 간격으로 멈춘 배달의 **후속 루프 1회**를 예약한다 — 데몬(소켓)당 대기 중
/// 예약은 최대 1개(중복 예약 무시). 후속 루프도 같은 판정·간격을 거치므로 행마다 새로 판정되고, 남은 행이 있으면
/// 다시 예약한다(행이 유한하므로 유계 · 보류(하드축)면 예약하지 않고 15s sweep 이 이어받는다). tokio 런타임 밖
/// (동기 검체)에서는 예약하지 않는다(sweep 이 이어받는다 = 종전 동작 방향).
fn schedule_paced_followup(daemon: &Arc<Daemon>) {
    static ARMED: OnceLock<std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>> = OnceLock::new();
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let key = daemon.socket_path.clone();
    {
        let mut g = ARMED.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if !g.insert(key.clone()) {
            return;
        }
    }
    let d = Arc::clone(daemon);
    rt.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(CHANNEL_ROW_GAP_MS / 2)).await;
        ARMED
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        // 부서 데몬도 인바운드 즉시 시도(ingest)와 같은 배달만 한다 — sweep 의 재배달·재스폰은 돌리지 않는다.
        // ★(R4-04) 본문(std 뮤텍스 channels · SQLite · 어댑터 파일 판독 · 파서 락 화면 관측)은 **블로킹 풀**에서 돈다 —
        //   async 워커에서 돌리면 sweep(같은 락 보유)과 겹칠 때 저코어 기계에서 워커 둘이 선다.
        let _ = tokio::task::spawn_blocking(move || {
            let mut guard = d.channels.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(conn) = guard.as_mut() {
                let _ = deliver_new_inbox_with(&d, conn);
            }
        })
        .await;
    });
}

/// ★(0.14.42 · 설계 H3) **주입 직전 재확인**(MED-3 봉합 유지 · 행마다) — `deliverable_master(daemon)==Some(sid)`
/// (paused·exited·quiescing·surface 교체) 뒤 공용 하드축 판정. 보류면 행을 `new` 로 두고 멈춘다(FIFO).
/// 판정 패닉(`ProbeFailed`)도 보류다(채널의 실패 방향 = 지연 · `channel.message.stalled` 로 보인다).
/// 노브 `CYS_MACHINE_INJECT_HOLD` 에서 channel 을 빼면 종전 재확인만 한다.
fn master_hold(daemon: &Arc<Daemon>, sid: u64) -> Result<Arc<crate::state::Surface>, InboxHold> {
    if deliverable_master(daemon) != Some(sid) {
        return Err(InboxHold::Unavailable);
    }
    let surface = daemon.get_surface(sid).ok_or(InboxHold::Unavailable)?;
    if crate::governance::machine_hold_enabled(crate::governance::MachineInjector::Channel) {
        let axes = channel_hold_axes();
        if let Some(h) = crate::governance::machine_direct_hold(daemon, &surface, axes) {
            return Err(InboxHold::Gate(h));
        }
    }
    Ok(surface)
}

/// master stdin에 봉투를 주입(bracketed paste + Return). schedule.rs inject와 동형.
/// ★(0.14.42 · 설계 H3) 판정([`master_hold`])과 상태 기록은 호출부가 **먼저** 끝낸 뒤 부른다 — 이 함수는
/// 원장 선기록(delivery.rs 불변식 ①)과 writer 인계만 한다. 반환 = 인계 성공(그 요청 id).
/// ★(0.14.52 · S-a C6b) The envelope is ONE checked agent request (body + its own Return); its settlement
/// ([`ChannelSettle`], writer thread) decides what the hand-off only promised: written -> `channel.message.written`;
/// zero bytes -> the hand-off mark is undone (the writer's `end()` never ran, so a stale mark would pace every later row and
/// then report the master's writer busy) and the row goes back to exactly the state it had before this hand-off, so the next
/// sweep retries it; stopped part-way -> the row stays `injected` (never re-typed), `channel.message.write_partial`.
fn inject_master_confirmed(
    daemon: &Arc<Daemon>,
    surface: &Arc<crate::state::Surface>,
    envelope: &str,
    inbox_id: i64,
    handoff: InboxHandoff,
    d9: Option<crate::governance::D9WriterGuard>,
) -> Result<String, InboxHold> {
    // ★R1 배달 원장 — 주입보다 앞(delivery.rs 불변식 ①). 외부 채널 봉투도 기계 유래다.
    crate::delivery::record_audited(
        daemon,
        surface.id,
        envelope,
        crate::delivery::Origin::Channel,
        None,
    );
    // ★(0.14.42 · H3 간격 경쟁) 인계 표식 — `try_send` **앞**(writer 가 집어 끝내기 전에 반드시 서 있어야 한다 ·
    //   InjectTrack::note_handoff doc). 다음 배달 루프는 writer 가 이 행을 끝낸 뒤 + 간격까지 다음 행을 판정하지 않는다.
    let request = crate::agent_write::Request::new(
        crate::agent_write::new_request_id((daemon.started_at * 1000.0) as u64),
        surface.id,
        "channel",
        crate::delivery::digest_text(envelope),
    );
    let request_id = request.id.clone();
    let (proof, journal) = (surface.agent_proof(), daemon.agent_journal());
    let mark = surface.inject_track.note_handoff();
    let settle = ChannelSettle {
        daemon: Arc::downgrade(daemon),
        surface: Arc::downgrade(surface),
        inbox_id,
        handoff,
        mark,
        request_id: request_id.clone(),
        d9: d9.clone(),
    };
    let job = crate::agent_write::AgentJob {
        attempt: None,
        request,
        plan: crate::agent_write::Plan::paste(envelope).with_submit(500, 0),
        proof,
        journal: Some(journal),
        resume: None,
        settle: Some(Box::new(move |t: &crate::agent_write::Terminal| settle.run(t))),
        guard: d9.as_ref().map(|g| g.guard()), // ★(0.14.56 · P1 D9 §5-7) in D9 scope the claim check; outside it none (the pin)
        note_body: true, // the old Inject arm recorded every envelope (owner None)
        body_owner: None,
    };
    let busy = d9.is_some() && crate::governance::d9_writer_busy(daemon, surface, handoff.producer(), &inbox_id.to_string(), true);
    let paced = crate::governance::machine_hold_enabled(crate::governance::MachineInjector::Channel);
    let result = if busy {
        Err(counted_writer_hold(surface, handoff.producer(), &inbox_id.to_string()))
    } else {
        let send = || surface.write_tx.try_send(crate::state::WriteReq::Agent(Box::new(job)));
        // Fresh completion check AFTER ledger/proof/idle waits, in the same critical section as handoff.
        // Do not use master_inject_settling here: our own handoff mark has already been installed.
        let admitted = if paced {
            surface.inject_track.handoff_after_gap(std::time::Duration::from_millis(CHANNEL_ROW_GAP_MS), send)
        } else { Some(send()) };
        match admitted {
            None => {
                crate::governance::d9_nonwriter_hold(surface, handoff.producer());
                Err(InboxHold::Paced)
            }
            Some(Ok(())) => Ok(request_id),
            Some(Err(_)) => Err(InboxHold::WriterBusy),
        }
    };
    if result.is_err() {
        surface.inject_track.undo_handoff(mark);
    }
    result
}

/// ★(0.14.52 · S-a C6b) The row state a channel hand-off changed, so a zero-byte terminal can put it back exactly.
#[derive(Clone, Copy, Debug)]
enum InboxHandoff {
    /// `new` -> `injected` (deliver_new_inbox_with).
    New,
    /// A redelivery of an `injected` row: its previous `injected_ts` and `redelivered` (redeliver_unacked).
    Redeliver { prev_injected_ts: f64, prev_redelivered: i64 },
}

impl InboxHandoff {
    fn producer(self) -> crate::governance::ClaimProducer {
        match self {
            Self::New => crate::governance::ClaimProducer::ChannelNew,
            Self::Redeliver { .. } => crate::governance::ClaimProducer::ChannelRedeliver,
        }
    }
}

fn counted_writer_hold(surface: &crate::state::Surface, producer: crate::governance::ClaimProducer, item: &str) -> InboxHold {
    if crate::governance::d9_hold_age(surface, producer, item)
        .is_some_and(|age| age > std::time::Duration::from_secs(CHANNEL_WRITER_STUCK_SECS)) {
        InboxHold::WriterBusy
    } else { InboxHold::Paced }
}

/// ★(0.14.52 · S-a C6b) Settlement of one inbox envelope after the writer's terminal (design 4.5; runs on the master seat's
/// writer thread). Lock note: it takes `daemon.channels` for one UPDATE; holders of that lock never wait for a writer (they
/// only `try_send`), so no cycle.
struct ChannelSettle {
    daemon: std::sync::Weak<Daemon>,
    surface: std::sync::Weak<crate::state::Surface>,
    inbox_id: i64,
    handoff: InboxHandoff,
    mark: crate::state::HandoffMark,
    request_id: String,
    d9: Option<crate::governance::D9WriterGuard>,
}

impl ChannelSettle {
    fn run(self, t: &crate::agent_write::Terminal) {
        use crate::agent_write::Terminal as T;
        let Some(daemon) = self.daemon.upgrade() else { return };
        let sid = self.surface.upgrade().map(|s| s.id);
        if let Some(surface) = self.surface.upgrade() {
            let wrote = matches!(t, T::WrittenSubmitted { .. } | T::WrittenBody { .. } | T::PartialExact { .. } | T::PartialUnknown { .. });
            crate::governance::d9_terminal(&surface, self.handoff.producer(), &self.inbox_id.to_string(), wrote);
        }
        match t {
            T::WrittenSubmitted { .. } => {
                daemon.bus.publish(
                    "channel.message.written",
                    "channel",
                    sid,
                    json!({"inbox_id": self.inbox_id, "request_id": self.request_id}),
                );
            }
            T::RefusedNoWrite { .. } | T::CancelledBeforeWrite => {
                if let Some(s) = self.surface.upgrade() {
                    s.inject_track.undo_handoff(self.mark);
                }
                let rolled_back = rollback_inbox_handoff(&daemon, self.inbox_id, self.handoff);
                let foreign = self.d9.as_ref().map(|g| g.moved()).unwrap_or_default();
                // Exhaustive/disjoint partition of zero-byte terminals: moved counters or none.
                let claim_refusal = !foreign.is_empty();
                let refusal_n = if claim_refusal {
                    // Keep ACK/head membership stable through the slot update. A late terminal
                    // still counts historically, but cannot resurrect an acknowledged row.
                    let channels = daemon.channels.lock().unwrap_or_else(|e| e.into_inner());
                    let current = channels.as_ref().map_or(true, |conn| {
                        let query = match self.handoff {
                            InboxHandoff::New => "SELECT EXISTS(SELECT 1 FROM inbox WHERE id=?1 AND id=(SELECT id FROM inbox WHERE state='new' ORDER BY id LIMIT 1))",
                            InboxHandoff::Redeliver { .. } => "SELECT EXISTS(SELECT 1 FROM inbox WHERE id=?1 AND state='injected')",
                        };
                        conn.query_row(query, [self.inbox_id], |r| r.get::<_, bool>(0)).unwrap_or(true)
                    });
                    self.surface.upgrade().map(|s| crate::governance::d9_note_refusal(&daemon, &s, self.handoff.producer(), &self.inbox_id.to_string(), &foreign, current))
                } else { None };
                let publish = if claim_refusal { refusal_n.is_some_and(crate::governance::d9_refusal_event_due) }
                    else { first_nonclaim_write_refusal(&daemon, self.inbox_id) };
                if publish {
                    let reason = match t {
                        T::RefusedNoWrite { reason } => reason.clone(),
                        _ => "cancelled".to_string(),
                    };
                    daemon.bus.publish(
                        "channel.message.write_refused",
                        "channel",
                        sid,
                        {
                            let mut payload = json!({"inbox_id": self.inbox_id, "request_id": self.request_id, "reason": reason,
                                "rolled_back": rolled_back,
                                "note": if claim_refusal {
                                    "Zero bytes were written; every claim refusal is counted in status and events follow the bounded refusal sequence."
                                } else {
                                    "Zero bytes were written to the master for this inbox row; the row is back to its state before the hand-off and the next sweep retries it (this event is published once per row)."
                                }});
                            if claim_refusal { payload["foreign"] = json!(foreign); payload["refusal_n"] = json!(refusal_n); }
                            payload
                        },
                    );
                }
            }
            T::WrittenBody { .. } | T::PartialExact { .. } | T::PartialUnknown { .. } => {
                let (reason, offset) = match t {
                    T::PartialExact { reason, envelope, .. } | T::PartialUnknown { reason, envelope, .. } => {
                        (reason.clone(), Some(envelope.body_offset))
                    }
                    _ => ("return_not_written".to_string(), None),
                };
                daemon.bus.publish(
                    "channel.message.write_partial",
                    "channel",
                    sid,
                    json!({"inbox_id": self.inbox_id, "request_id": self.request_id, "kind": t.kind(), "reason": reason,
                           "body_offset": offset,
                           "note": "The envelope stopped part-way; the row stays injected and is never re-typed; the daemon neither \
                                    erases nor types more."}),
                );
            }
        }
    }
}

/// Put an inbox row back to its state before a hand-off that wrote nothing (same statements as the hand-off failure
/// branches). `true` = exactly one row changed.
fn rollback_inbox_handoff(daemon: &Arc<Daemon>, inbox_id: i64, handoff: InboxHandoff) -> bool {
    let mut g = daemon.channels.lock().unwrap_or_else(|e| e.into_inner());
    let Some(conn) = g.as_mut() else { return false };
    let r = match handoff {
        InboxHandoff::New => conn.execute(
            "UPDATE inbox SET state='new', injected_ts=NULL WHERE id=?1 AND state='injected'",
            [inbox_id],
        ),
        InboxHandoff::Redeliver { prev_injected_ts, prev_redelivered } => conn.execute(
            "UPDATE inbox SET injected_ts=?2, redelivered=?3 WHERE id=?1 AND state='injected'",
            params![inbox_id, prev_injected_ts, prev_redelivered],
        ),
    };
    matches!(r, Ok(1))
}

/// First non-claim zero-byte report only (per socket); retain the original 256-row bound and eviction.
fn first_nonclaim_write_refusal(daemon: &Arc<Daemon>, inbox_id: i64) -> bool {
    static NONCLAIM_SEEN: OnceLock<std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, std::collections::HashSet<i64>>>> =
        OnceLock::new();
    let mut g = NONCLAIM_SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let set = g.entry(daemon.socket_path.clone()).or_default();
    if set.len() >= 256 {
        set.clear();
    }
    set.insert(inbox_id)
}

/// ★(0.14.42 · 설계 H3) 상태 기록 실패 통지 — 데몬(소켓)별 쿨다운 [`INBOX_WRITE_FAILED_COOLDOWN_SECS`].
/// 실패 방향 = 보류(주입하지 않는다). 디스크가 회복되면 다음 sweep 이 그대로 배달한다.
fn note_inbox_write_failed(daemon: &Arc<Daemon>, inbox_id: i64, detail: String) {
    static LAST: OnceLock<std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, f64>>> = OnceLock::new();
    let now = now();
    {
        let mut g = LAST.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        let key = daemon.socket_path.clone();
        if g.get(&key).is_some_and(|t| now - *t < INBOX_WRITE_FAILED_COOLDOWN_SECS) {
            return;
        }
        g.insert(key, now);
    }
    daemon.bus.publish(
        "channel.inbox.write_failed",
        "channel",
        None,
        json!({"inbox_id": inbox_id, "detail": detail,
               "note": "inbox 상태 기록이 실패해 주입하지 않았다(기록 선행 — 재주입 루프 차단). 행은 new 로 남아 \
                        다음 sweep 에서 다시 시도한다"}),
    );
}

/// ★(0.14.42 · 설계 H3) 장기 보류 가시화 판정(순수·상태 없음) — 가장 오래된 new 행의 나이가
/// [`INBOX_STALLED_EVERY_SECS`] 배수 경계를 넘은 **첫 sweep** 에서만 참(`age % 600 < sweep 간격`) = 10분에 1건.
fn inbox_stalled_due(age_secs: f64, sweep_interval_secs: f64) -> bool {
    age_secs >= INBOX_STALLED_EVERY_SECS && (age_secs % INBOX_STALLED_EVERY_SECS) < sweep_interval_secs
}

/// 배달 결과 — 배달된 inbox_id 들과 멈춘 사유(있으면).
#[derive(Default)]
struct InboxDelivery {
    delivered: Vec<i64>,
    /// ★(0.14.52 · S-a C6b) The writer request of each handed-off row (`delivered` = handed to the master's writer; the
    /// settlement publishes what was written).
    requests: Vec<(i64, String)>,
    hold: Option<InboxHold>,
}

/// state=new inbox 항목을 단조 id 순서로 배달(master 가용+비-quiescing일 때만). 배달된 inbox_id들 반환.
fn deliver_new_inbox(daemon: &Arc<Daemon>, conn: &Connection) -> Vec<i64> {
    deliver_new_inbox_with(daemon, conn).delivered
}

/// ★(0.14.42 · 설계 H3) 행마다 ① 하드축 재확인 → ② **상태 기록 선행**(`UPDATE … WHERE state='new'` 영향 1행일 때만)
/// → ③ 주입. 종전(주입 → `let _ = UPDATE`)은 UPDATE 가 실패하면 행이 new 로 남아 15s sweep 마다 재주입했다.
/// 기록 실패 = 주입 안 함(보류) · 인계 실패 = 기록을 되돌리고(최선노력) 멈춘다.
///
/// ★(리뷰 F1-H3-batch-flush-stale-verdict) **루프당 1행** — ⓪ 이 루프가 이미 1행을 주입했거나 master writer 가 데몬
/// Inject 를 쓰는 중·끝난 지 [`CHANNEL_ROW_GAP_MS`] 안이면 `Paced` 로 멈추고 후속 루프를 예약한다. 그래서 k번째 행의
/// 판정은 앞 행 CR + 간격 **뒤**의 화면을 본다(종전: 1번 행 쓰기 전 µs 간격 판정 · writer 에 백로그 일괄 인계).
/// 노브에서 channel 을 빼면 간격도 없다(HEAD 동작).
fn deliver_new_inbox_with(daemon: &Arc<Daemon>, conn: &Connection) -> InboxDelivery {
    let mut out = InboxDelivery::default();
    let Some(sid) = deliverable_master(daemon) else {
        out.hold = Some(InboxHold::Unavailable);
        return out; // master 부재/quiescing → 적재만(queued).
    };
    let rows: Vec<(i64, String, String, f64)> = {
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, channel, sender_id, created_ts FROM inbox WHERE state='new' ORDER BY id",
        ) else {
            return out;
        };
        let mapped = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                r.get::<_, f64>(3)?,
            ))
        });
        match mapped {
            Ok(m) => m.flatten().collect(),
            Err(_) => return out,
        }
    };
    let producer = crate::governance::ClaimProducer::ChannelNew;
    if let Some(s) = daemon.get_surface(sid) {
        crate::governance::d9_keep_item(&s, producer, rows.first().map(|r| r.0.to_string()).as_deref());
    }
    let lag_on = crate::governance::machine_hold_enabled(crate::governance::MachineInjector::Channel);
    for (inbox_id, channel, sender_id, created_ts) in rows {
        if lag_on && !out.delivered.is_empty() {
            out.hold = Some(InboxHold::Paced);
            break;
        }
        if lag_on && daemon.get_surface(sid).is_some_and(|s| (!crate::governance::d9_scope(daemon, &s, false) || s.write_tx.gate().pending() == 0) && master_inject_settling(&s)) {
            if let Some(s) = daemon.get_surface(sid) { crate::governance::d9_nonwriter_hold(&s, producer); }
            let stuck = daemon.get_surface(sid).is_some_and(|s| master_writer_stuck(&s));
            out.hold = Some(if stuck { InboxHold::WriterBusy } else { InboxHold::Paced });
            break;
        }
        h3_after_cooldown();
        // ★(0.14.56 · P1 D9 §5-7 · D3-BOUND r2 §1.2) the claim guard and its baseline S0, BEFORE the judgment (`master_hold`),
        //   the record-first UPDATE and the ledger pre-record.
        let d9 = daemon.get_surface(sid).and_then(|m| crate::governance::D9WriterGuard::for_target(daemon, &m));
        // ① 주입 직전 재확인(행마다 — 루프 중 quiescing·모달·초안 봉합).
        let surface = match master_hold(daemon, sid) {
            Ok(s) => s,
            Err(h) => {
                if let Some(s) = daemon.get_surface(sid) { crate::governance::d9_nonwriter_hold(&s, producer); }
                out.hold = Some(h);
                break; // 행은 new — 다음 sweep 에서 재시도(순서 보존).
            }
        };
        if d9.is_some() && crate::governance::d9_writer_busy(daemon, &surface, producer, &inbox_id.to_string(), false) {
            out.hold = Some(counted_writer_hold(&surface, producer, &inbox_id.to_string()));
            break;
        }
        let text: String = conn
            .query_row("SELECT text FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0))
            .unwrap_or_default();
        let now = now();
        // ② 기록 선행 — 영향 행이 정확히 1 이 아니면 주입하지 않는다.
        match conn.execute(
            "UPDATE inbox SET state='injected', injected_ts=?2 WHERE id=?1 AND state='new'",
            params![inbox_id, now],
        ) {
            Ok(1) => {}
            other => {
                note_inbox_write_failed(daemon, inbox_id, format!("{other:?}"));
                out.hold = Some(InboxHold::WriteFailed);
                break;
            }
        }
        let env = envelope_at(&channel, &sender_id, created_ts, inbox_id, false, &text, lag_on.then_some(now));
        // ③ 주입.
        match inject_master_confirmed(daemon, &surface, &env, inbox_id, InboxHandoff::New, d9) {
            Ok(request_id) => {
                out.delivered.push(inbox_id);
                out.requests.push((inbox_id, request_id));
            }
            Err(hold) => {
            // 인계 실패(채널 정체) — 기록을 되돌린다(최선노력). 되돌림까지 실패하는 이중 결함이면 그 행은
            // injected 로 남는다(재배달 기본 0 이라 재주입되지 않는다 · 잔여 · 원장에 선기록은 남는다).
            let _ = conn.execute(
                "UPDATE inbox SET state='new', injected_ts=NULL WHERE id=?1 AND state='injected'",
                [inbox_id],
            );
            out.hold = Some(hold);
            break; // 주입 채널 정체 — 다음 sweep에서 재시도(순서 보존).
            }
        }
    }
    if out.hold == Some(InboxHold::Paced) {
        schedule_paced_followup(daemon);
    }
    out
}

/// un-acked 재배달 sweep(§2.2): injected 후 TTL 초과 미-ack 항목을 재주입(`(재배달)` 표기).
/// ★(0.14.42 · 설계 H3) 기본 **꺼짐**([`redeliver_max`] = 0). 켜면 `redelivered < N ∧ 접수 < MAX_AGE` 행만,
/// 같은 순서(하드축 재확인 → 기록 선행(redelivered+1) → 주입)로 한다. 보류면 멈춘다.
fn redeliver_unacked(daemon: &Arc<Daemon>, conn: &Connection) -> usize {
    let max = redeliver_max();
    if max <= 0 {
        return 0;
    }
    let Some(sid) = deliverable_master(daemon) else {
        return 0;
    };
    let now = now();
    let rows: Vec<(i64, String, String, f64, i64, f64)> = conn
        .prepare(
            "SELECT id, channel, sender_id, created_ts, redelivered, injected_ts FROM inbox
             WHERE state='injected' AND injected_ts IS NOT NULL AND (?1 - injected_ts) >= ?2
               AND redelivered < ?3 AND (?1 - created_ts) < ?4 ORDER BY id",
        )
        .and_then(|mut stmt| {
            stmt.query_map(params![now, INBOX_REDELIVER_TTL_SECS, max, redeliver_max_age_secs()], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    r.get::<_, f64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, f64>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    let producer = crate::governance::ClaimProducer::ChannelRedeliver;
    if let Some(s) = daemon.get_surface(sid) {
        // Eligibility (TTL/count/age) is not existence: an in-flight row has a fresh injected_ts.
        let item = s.claim_streaks.lock().unwrap_or_else(|e| e.into_inner())[producer.index()].as_ref().map(|x| x.item.clone());
        if let Some(item) = item {
            let still_unacked: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM inbox WHERE id=?1 AND state='injected')", [&item], |r| r.get(0)).unwrap_or(true);
            if !still_unacked { crate::governance::d9_clear_item(&s, producer, &item); }
        }
    }
    let lag_on = crate::governance::machine_hold_enabled(crate::governance::MachineInjector::Channel);
    let mut n = 0;
    for (inbox_id, channel, sender_id, created_ts, redelivered, injected_ts) in rows {
        if lag_on && n > 0 { break; }
        if lag_on && daemon.get_surface(sid).is_some_and(|s| (!crate::governance::d9_scope(daemon, &s, false) || s.write_tx.gate().pending() == 0) && master_inject_settling(&s)) {
            if let Some(s) = daemon.get_surface(sid) { crate::governance::d9_nonwriter_hold(&s, producer); }
            break;
        }
        h3_after_cooldown();
        // ★(0.14.56 · D3-BOUND r2 §1.2, §3.3) S0 before the judgment, as for a new row.
        let d9 = daemon.get_surface(sid).and_then(|m| crate::governance::D9WriterGuard::for_target(daemon, &m));
        let Ok(surface) = master_hold(daemon, sid) else {
            if let Some(s) = daemon.get_surface(sid) { crate::governance::d9_nonwriter_hold(&s, producer); }
            break;
        };
        if d9.is_some() && crate::governance::d9_writer_busy(daemon, &surface, producer, &inbox_id.to_string(), false) { break; }
        let text: String = conn
            .query_row("SELECT text FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0))
            .unwrap_or_default();
        match conn.execute(
            "UPDATE inbox SET injected_ts=?2, redelivered=redelivered+1
             WHERE id=?1 AND state='injected' AND redelivered=?3",
            params![inbox_id, now, redelivered],
        ) {
            Ok(1) => {}
            other => {
                note_inbox_write_failed(daemon, inbox_id, format!("{other:?}"));
                break;
            }
        }
        let env = envelope_at(&channel, &sender_id, created_ts, inbox_id, true, &text, lag_on.then_some(now));
        let handoff = InboxHandoff::Redeliver { prev_injected_ts: injected_ts, prev_redelivered: redelivered };
        if inject_master_confirmed(daemon, &surface, &env, inbox_id, handoff, d9).is_ok() {
            n += 1;
        } else {
            let _ = conn.execute(
                "UPDATE inbox SET injected_ts=?2, redelivered=?3 WHERE id=?1",
                params![inbox_id, injected_ts, redelivered],
            );
            break;
        }
    }
    n
}

/// ★(0.14.42 · 설계 H3) 보류된 sweep 의 장기 보류 가시화 — 가장 오래된 new 행 기준(상태 없음 · 10분에 1건).
/// kill-switch pause 는 의도된 동결이라 내지 않는다.
fn note_inbox_stalled(daemon: &Arc<Daemon>, conn: &Connection, hold: InboxHold, now: f64) {
    if daemon.paused.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let oldest: Option<(i64, f64)> = conn
        .query_row(
            "SELECT id, created_ts FROM inbox WHERE state='new' ORDER BY id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((inbox_id, created_ts)) = oldest else {
        return;
    };
    let age = now - created_ts;
    if !inbox_stalled_due(age, SWEEP_INTERVAL_SECS as f64) {
        return;
    }
    let pending: i64 = conn
        .query_row("SELECT COUNT(*) FROM inbox WHERE state='new'", [], |r| r.get(0))
        .unwrap_or(0);
    daemon.bus.publish(
        "channel.message.stalled",
        "channel",
        None,
        json!({"inbox_id": inbox_id, "age_secs": age.round(), "reason": hold.reason(), "pending": pending,
               "note": "오너 채널 지시가 master 좌석의 하드축(모달·초안·사람 입력·셸 단독·사이클 등) 때문에 보류 중이다 \
                        — 축이 풀리면 순서대로 나간다(원격으로 치울 수단은 없다)"}),
    );
}

// ── channel.ack ──────────────────────────────────────────────────────────────

fn ack(conn: &mut Connection, params: &Value, id: &Value) -> Value {
    let Some(inbox_id) = p_i64(params, "inbox_id") else {
        return err_response(id, "invalid_params", "missing inbox_id");
    };
    // ack 시 text 소거(프라이버시-바이-디자인·O7 — 배달 완료 후 본문 비보관).
    let n = conn
        .execute(
            "UPDATE inbox SET state='acked', acked_ts=?2, text='' WHERE id=?1 AND state!='acked'",
            params![inbox_id, now()],
        )
        .unwrap_or(0);
    if n == 0 {
        return err_response(id, "not_found", &format!("no un-acked inbox item {inbox_id}"));
    }
    ok_response(id, json!({"inbox_id": inbox_id, "acked": true}))
}

// ── channel.outbound — 단조 상태기계 + at-least-once(§2.3) ────────────────────

fn outbound(daemon: &Arc<Daemon>, conn: &mut Connection, params: &Value, id: &Value) -> Value {
    // L1: lockdown 중엔 outbound도 게이트한다(행 생성·이벤트 발행 차단·완결성). inbound·reconcile와
    // 대칭 — 긴급 잠금은 발신도 멈춘다. 해제는 channel.unlock(H2).
    if lockdown_active(conn) {
        return err_response(id, "lockdown_active", "channel lockdown active — outbound blocked");
    }
    let Some(channel) = p_str(params, "channel") else {
        return err_response(id, "invalid_params", "missing channel");
    };
    let Some(target) = p_str(params, "target") else {
        return err_response(id, "invalid_params", "missing target");
    };
    let Some(idempotency_key) = p_str(params, "idempotency_key") else {
        return err_response(id, "invalid_params", "missing idempotency_key");
    };
    let kind = p_str(params, "kind").unwrap_or_else(|| "message".into());
    let body = p_str(params, "body").unwrap_or_default();
    let reply_to = p_str(params, "reply_to");
    let retry_of = p_i64(params, "retry_of");
    let (ap_feed, ap_nonce, ap_owner) = match params.get("approval") {
        Some(a) if a.is_object() => (
            a.get("feed_id").and_then(|v| v.as_str()).map(String::from),
            a.get("nonce").and_then(|v| v.as_str()).map(String::from),
            a.get("owner_sender_id").and_then(|v| v.as_str()).map(String::from),
        ),
        _ => (None, None, None),
    };

    // owner allowlist 대상만(fail-closed) — target이 allowlist에 없으면 발신 거부.
    let allowed: bool = conn
        .query_row(
            "SELECT 1 FROM allowlist WHERE channel=?1 AND sender_id=?2",
            params![channel, target],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if !allowed {
        return err_response(id, "target_not_allowed", "outbound target not in owner allowlist (fail-closed)");
    }

    // idempotency(§2.3): 같은 (channel, key) 재호출 = 기존 행 outcome 반환(신규 생성 안 함).
    let existing: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, outcome FROM outbound WHERE channel=?1 AND idempotency_key=?2",
            params![channel, idempotency_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    if let Some((oid, outcome)) = existing {
        return ok_response(id, json!({"outbound_id": oid, "outcome": outcome, "idempotent": true}));
    }

    let ts = now();
    if conn
        .execute(
            "INSERT INTO outbound(channel, target, kind, body, reply_to, idempotency_key, retry_of, outcome,
                                  approval_feed_id, approval_nonce, approval_owner, created_ts, updated_ts)
             VALUES(?1,?2,?3,?4,?5,?6,?7,'pending',?8,?9,?10,?11,?11)",
            params![channel, target, kind, body, reply_to, idempotency_key, retry_of,
                    ap_feed, ap_nonce, ap_owner, ts],
        )
        .is_err()
    {
        return err_response(id, "db_error", "outbound insert failed");
    }
    let oid = conn.last_insert_rowid();
    let _ = conn.execute(
        "UPDATE channels SET last_out_ts=?2 WHERE channel=?1",
        params![channel, ts],
    );
    // 브리지가 구독할 전문 이벤트(channel.outbound.<ch>) — payload에 outbound_id·전문.
    // pause(§2.6 O5) 중엔 발행을 동결한다(행은 pending 유지·유실 0). resume 시 resume_flush가
    // 미확정(pending) 아웃바운드를 재발행해 브리지가 배달 지시를 다시 받는다.
    if !daemon.paused.load(std::sync::atomic::Ordering::Relaxed) {
        daemon.bus.publish(
            &format!("channel.outbound.{channel}"),
            "channel",
            None,
            json!({"outbound_id": oid, "channel": channel, "target": target, "kind": kind,
                   "body": body, "reply_to": reply_to, "idempotency_key": idempotency_key,
                   "retry_of": retry_of, "approval": approval_json(ap_feed, ap_nonce, ap_owner)}),
        );
    }
    ok_response(id, json!({"outbound_id": oid, "outcome": "pending"}))
}

// ── channel.receipt — 단조 전이 + late_receipt 화해(§2.3) ─────────────────────

fn receipt(daemon: &Arc<Daemon>, conn: &mut Connection, params: &Value, id: &Value) -> Value {
    let Some(oid) = p_i64(params, "outbound_id") else {
        return err_response(id, "invalid_params", "missing outbound_id");
    };
    let Some(outcome) = p_str(params, "outcome") else {
        return err_response(id, "invalid_params", "missing outcome");
    };
    const TERMINAL: [&str; 5] = ["sent", "suppressed", "partial_failed", "failed", "unknown"];
    if !TERMINAL.contains(&outcome.as_str()) {
        return err_response(id, "invalid_params", &format!("outcome must be one of {TERMINAL:?}"));
    }
    let platform_ref = p_str(params, "platform_ref");
    let detail = p_str(params, "detail");
    let current: Option<String> = conn
        .query_row("SELECT outcome FROM outbound WHERE id=?1", [oid], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    let Some(current) = current else {
        return err_response(id, "not_found", &format!("no outbound {oid}"));
    };
    if receipt_is_late(&current) {
        // 이미 terminal — 상태 불변, late_receipt 관측·감사 레코드 + 이벤트(§2.3, 재전송 억제 미구현).
        let _ = conn.execute(
            "INSERT INTO late_receipt(outbound_id, outcome, platform_ref, detail, ts) VALUES(?1,?2,?3,?4,?5)",
            params![oid, outcome, platform_ref, detail, now()],
        );
        daemon.bus.publish(
            "channel.receipt.late",
            "channel",
            None,
            json!({"outbound_id": oid, "current": current, "late_outcome": outcome}),
        );
        return ok_response(id, json!({"outbound_id": oid, "outcome": current, "late": true}));
    }
    // pending → terminal(단조 1회).
    let _ = conn.execute(
        "UPDATE outbound SET outcome=?2, platform_ref=?3, detail=?4, updated_ts=?5 WHERE id=?1",
        params![oid, outcome, platform_ref, detail, now()],
    );
    if outcome == "failed" {
        daemon.bus.publish(
            "channel.receipt.failed",
            "channel",
            None,
            json!({"outbound_id": oid, "detail": detail}),
        );
    }
    ok_response(id, json!({"outbound_id": oid, "outcome": outcome, "late": false}))
}

// ── channel.allow / revoke ───────────────────────────────────────────────────

fn allow(conn: &mut Connection, params: &Value, id: &Value) -> Value {
    let (Some(channel), Some(sender_id)) = (p_str(params, "channel"), p_str(params, "sender_id")) else {
        return err_response(id, "invalid_params", "missing channel or sender_id");
    };
    let _ = conn.execute(
        "INSERT INTO allowlist(channel, sender_id, added_ts) VALUES(?1,?2,?3)
         ON CONFLICT(channel, sender_id) DO NOTHING",
        params![channel, sender_id, now()],
    );
    ok_response(id, json!({"channel": channel, "sender_id": sender_id, "allowed": true}))
}

// ── channel.allow-remote-approve — Tier C 원격 승인 기간 한정 opt-in(§2.4-5) ────

/// `cys channel allow-remote-approve --for <기간>` → meta에 만료 ts 기록(기본 OFF에서 기간 열기).
/// duration_secs=0(또는 --off)이면 즉시 닫는다(만료 ts=0=상시 만료). 폰 분실 시 기본이 안전측.
fn allow_remote_approve(conn: &mut Connection, params: &Value, id: &Value) -> Value {
    let secs = p_f64(params, "duration_secs").unwrap_or(0.0);
    if secs <= 0.0 {
        // CEO A6789 row 8: "off" is said only when the closed gate reads back.
        let stored = meta_set(conn, "allow_remote_approve_until", "0").and_then(|_| {
            conn.query_row("SELECT value FROM meta WHERE key='allow_remote_approve_until'", [], |r| r.get::<_, String>(0))
        });
        if !matches!(&stored, Ok(v) if v == "0") {
            return err_response(id, "db_error", &format!("remote approve NOT switched off: {stored:?}"));
        }
        return ok_response(id, json!({"allow_remote_approve": false, "until": 0.0}));
    }
    let until = now() + secs;
    let _ = meta_set(conn, "allow_remote_approve_until", &until.to_string());
    ok_response(id, json!({"allow_remote_approve": true, "until": until, "for_secs": secs}))
}

fn revoke(conn: &mut Connection, params: &Value, id: &Value) -> Value {
    let (Some(channel), Some(sender_id)) = (p_str(params, "channel"), p_str(params, "sender_id")) else {
        return err_response(id, "invalid_params", "missing channel or sender_id");
    };
    let n = conn
        .execute(
            "DELETE FROM allowlist WHERE channel=?1 AND sender_id=?2",
            params![channel, sender_id],
        )
        .unwrap_or(0);
    ok_response(id, json!({"channel": channel, "sender_id": sender_id, "revoked": n > 0}))
}

// ── channel.lockdown — 전 채널 즉시 정지·인바운드 전면 차단(§2.4-5) ───────────

fn lockdown(daemon: &Arc<Daemon>, conn: &mut Connection, id: &Value) -> Value {
    let rows: Vec<(Option<i64>, Option<i64>)> = conn
        .prepare("SELECT scoped_pid, scoped_pgid FROM channels WHERE enabled=1")
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    let mut killed = 0;
    for (pid, pgid) in &rows {
        if let Some(pid) = pid {
            crate::governance::kill_group_or_pid(*pid as u32, pgid.unwrap_or(*pid) as i32);
            daemon.ledger.lock().unwrap().remove(&(*pid as u32));
            killed += 1;
        }
    }
    let disabled = conn.execute(
        "UPDATE channels SET enabled=0, registered=0, scoped_pid=NULL, scoped_pgid=NULL, updated_ts=?1",
        params![now()],
    );
    // CEO A6789 row 8: both writes are tried; "lockdown" is said only when both read back.
    let locked = meta_set(conn, "lockdown", "1");
    let left_on = conn.query_row("SELECT COUNT(*) FROM channels WHERE enabled<>0 OR registered<>0", [], |r| r.get::<_, i64>(0));
    if disabled.is_err() || locked.is_err() || !matches!(left_on, Ok(0)) || !lockdown_active(conn) {
        let why = format!("{disabled:?} {locked:?} channels_left_on={left_on:?}");
        return err_response(id, "db_error", &format!("lockdown not fully recorded ({killed} bridges killed), do not rely on it: {why}"));
    }
    daemon.bus.publish(
        "channel.lockdown",
        "channel",
        None,
        json!({"channels_stopped": rows.len(), "bridges_killed": killed}),
    );
    ok_response(id, json!({"lockdown": true, "channels_stopped": rows.len(), "bridges_killed": killed}))
}

// ── channel.unlock — lockdown 해제(one-way door 제거·H2) ──────────────────────

/// `cys channel unlock` → lockdown 플래그 해제(meta lockdown="0") + channel.unlocked 이벤트.
/// lockdown은 전 채널을 enabled=0으로 내리고 인바운드를 전면 차단하는데, 지금까지 "1" 쓰기만 있고
/// "0" 복원 경로가 없어 1회 잠금이 영구 불능(DB 수동편집 외 복구 불가)이었다. 이 RPC가 그 유일한
/// 해제 경로다. LOW-2: 인가 경계는 인바운드 차단 논리가 아니라 소켓 0o600 same-UID 봉인이다
/// (pause/resume 등 여타 RPC와 동일 신뢰층위 — 브리지는 lockdown 시 kill되고 소켓은 어차피 동일
/// UID 전용). 긴급 unlock에 추가 인가(오너 토큰/feed)를 원하면 별도 결합 — 현재는 미결합. 해제는 desired-state를
/// 되돌리지 않는다(enabled는 그대로 0) — 채널 재개는 `cys channel start`로 명시한다(안전측).
fn unlock(daemon: &Arc<Daemon>, conn: &mut Connection, id: &Value) -> Value {
    let was = lockdown_active(conn);
    let _ = meta_set(conn, "lockdown", "0");
    daemon.bus.publish(
        "channel.unlocked",
        "channel",
        None,
        json!({"was_locked": was}),
    );
    ok_response(id, json!({"unlocked": true, "was_locked": was}))
}

// ── channel.status ───────────────────────────────────────────────────────────

fn status(conn: &Connection, id: &Value) -> Value {
    let mut channels = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT channel, enabled, registered, scoped_pid, bridge_ver, last_in_ts, last_out_ts FROM channels ORDER BY channel",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<f64>>(6)?,
            ))
        }) {
            for (channel, enabled, registered, pid, bridge_ver, last_in, last_out) in rows.flatten() {
                let alive = pid.map(|p| pid_alive(p as u32)).unwrap_or(false);
                // outcome 분포
                let mut outcomes = serde_json::Map::new();
                if let Ok(mut s2) = conn.prepare(
                    "SELECT outcome, COUNT(*) FROM outbound WHERE channel=?1 GROUP BY outcome",
                ) {
                    if let Ok(rr) = s2.query_map([&channel], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
                        for (oc, c) in rr.flatten() {
                            outcomes.insert(oc, json!(c));
                        }
                    }
                }
                // inbox 상태 카운트
                let mut inbox = serde_json::Map::new();
                if let Ok(mut s3) = conn.prepare(
                    "SELECT state, COUNT(*) FROM inbox WHERE channel=?1 GROUP BY state",
                ) {
                    if let Ok(rr) = s3.query_map([&channel], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
                        for (st, c) in rr.flatten() {
                            inbox.insert(st, json!(c));
                        }
                    }
                }
                let allow_n: i64 = conn
                    .query_row("SELECT COUNT(*) FROM allowlist WHERE channel=?1", [&channel], |r| r.get(0))
                    .unwrap_or(0);
                // M12: 연속 재스폰 실패 카운터 + down 관측(임계 이상이면 채널 수준 down).
                let respawn_fails: i64 = meta_get(conn, &format!("respawn_fails:{channel}"))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let down = respawn_fails >= RESPAWN_FAIL_ALERT_THRESHOLD as i64;
                channels.push(json!({
                    "channel": channel, "enabled": enabled == 1, "registered": registered == 1,
                    "alive": alive, "pid": pid, "bridge_ver": bridge_ver,
                    "last_in_ts": last_in, "last_out_ts": last_out,
                    "outcomes": Value::Object(outcomes), "inbox": Value::Object(inbox),
                    "allowlist": allow_n, "respawn_fails": respawn_fails, "down": down,
                }));
            }
        }
    }
    let ra_until = remote_approve_until(conn);
    ok_response(
        id,
        json!({"channels": channels, "lockdown": lockdown_active(conn),
               "remote_approve": {"active": ra_until > now(), "until": ra_until}}),
    )
}

// ── 부팅 재조정(reconcile) — §2.1-2 ─────────────────────────────────────────

/// cysd 기동 시 enabled=1 채널마다: ①기록된 pgid 생존 시 고아 선-kill ②새 토큰으로 재스폰
/// ③channel.reconciled 발행. lockdown 중이면 재스폰 보류(안전측 — lockdown은 재부팅에도 유지).
pub fn reconcile(daemon: &Arc<Daemon>) {
    // LOW-3 H3 심층방어 — 채널 sweep/reconcile은 메인 cysd 전용(부서 데몬 no-op).
    if cys::is_dept_socket(&daemon.socket_path) {
        return;
    }
    let mut guard = daemon.channels.lock().unwrap();
    let Some(conn) = guard.as_mut() else {
        return;
    };
    if lockdown_active(conn) {
        eprintln!("[cysd] channels: lockdown active — reconcile skips respawn");
        return;
    }
    let rows: Vec<(String, Option<String>, Option<i64>, Option<i64>)> = conn
        .prepare("SELECT channel, bridge_cmd, scoped_pid, scoped_pgid FROM channels WHERE enabled=1")
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    for (channel, bridge_cmd, old_pid, old_pgid) in rows {
        // ① 고아 선-kill(구 토큰 브리지의 이중 연결·블랙홀 차단).
        if let Some(pid) = old_pid {
            if pid_alive(pid as u32) {
                // MED-4: killpg 직전 정체 재확인. 브리지는 setsid로 스폰돼 pgid==pid(세션 리더)이므로,
                // 지금 관측한 pgid가 저장된 old_pgid와 일치(둘 다 Some & 상등)할 때만 kill한다.
                // 재사용된 pid는 우리 세션 리더 pgid를 거의 공유하지 않음 → pgid 일치가 정체 프록시.
                // 불일치=이미 죽은 브리지(스킵 안전·되살아난 무관 그룹 오살상 방지). old_pgid None(검증 불가)도 보수적 스킵.
                let now_pgid = pgid_of(pid as u32);
                match (old_pgid, now_pgid) {
                    (Some(stored), Some(cur)) if stored as i32 == cur => {
                        crate::governance::kill_group_or_pid(pid as u32, cur);
                    }
                    _ => {
                        eprintln!("[cysd] channels: '{channel}' pid {pid} pgid mismatch (stored {old_pgid:?}, now {now_pgid:?}) — stale pid reuse, skip kill");
                    }
                }
            }
            daemon.ledger.lock().unwrap().remove(&(pid as u32)); // stale 엔트리 정리(kill 여부 무관).
        }
        // ② 새 토큰으로 재스폰(bridge_cmd 있을 때만).
        let Some(cmd) = bridge_cmd else {
            eprintln!("[cysd] channels: '{channel}' enabled but no bridge_cmd — cannot respawn");
            continue;
        };
        let token = match random_token_hex() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[cysd] channels: '{channel}' token gen failed, skip reconcile: {e}");
                continue; // L2: 예측가능 폴백 금지 — 다음 sweep/재시도에서 다시 시도.
            }
        };
        let token_hash = hex_sha256(token.as_bytes());
        match spawn_bridge(daemon, &channel, &cmd, &token) {
            Ok((pid, pgid)) => {
                let _ = conn.execute(
                    "UPDATE channels SET scoped_pid=?2, scoped_pgid=?3, token_hash=?4, registered=0, last_spawn_ts=?5, updated_ts=?5 WHERE channel=?1",
                    params![channel, pid as i64, pgid as i64, token_hash, now()],
                );
                daemon.bus.publish(
                    "channel.reconciled",
                    "channel",
                    None,
                    json!({"channel": channel, "pid": pid, "reason": "boot reconcile"}),
                );
            }
            Err(e) => eprintln!("[cysd] channels: reconcile respawn '{channel}' failed: {e}"),
        }
    }
}

// ── 주기 sweep — 재배달·타임아웃·브리지 사망 재스폰 ──────────────────────────

/// outbound 타임아웃 전이(순수 SQL 캡슐) — pending이 timeout 창을 넘으면 unknown(단조).
fn sweep_outbound_timeouts(conn: &Connection, now: f64, timeout: f64) -> usize {
    conn.execute(
        "UPDATE outbound SET outcome='unknown', updated_ts=?1 WHERE outcome='pending' AND (?1 - created_ts) >= ?2",
        params![now, timeout],
    )
    .unwrap_or(0)
}

/// loopwin 오래된 행 프룬(윈도우 밖).
fn prune_loopwin(conn: &Connection, now: f64) {
    let _ = conn.execute(
        "DELETE FROM loopwin WHERE ts < ?1",
        params![now - LOOP_WINDOW_SECS * 2.0],
    );
}

/// M5: 종결 원장 행 보존기간 프룬(무한성장·disk DoS 차단). pending·최근 행·**미소각 approval_prompt
/// (M6 재조정 대상 = 살아있는 버튼)**는 보존한다. 삭제한 총 행수 반환(관측용).
fn prune_retention(conn: &Connection, now: f64, retain_secs: f64) -> usize {
    let cutoff = now - retain_secs;
    let mut n = 0;
    // terminal outbound(비-pending·updated_ts 기준) — 단, 미소각 approval_prompt는 살아있는 버튼이라 보존.
    n += conn
        .execute(
            "DELETE FROM outbound WHERE outcome!='pending' AND updated_ts < ?1
             AND NOT (kind='approval_prompt' AND approval_nonce_used=0)",
            params![cutoff],
        )
        .unwrap_or(0);
    // acked inbox(본문은 ack 때 이미 소거) — new/injected는 배달 대기라 보존.
    n += conn
        .execute(
            "DELETE FROM inbox WHERE state='acked' AND acked_ts IS NOT NULL AND acked_ts < ?1",
            params![cutoff],
        )
        .unwrap_or(0);
    // denied·loop_suppressed inbound(거부·억제 판정) — accepted는 감사 추적으로 보존.
    n += conn
        .execute(
            "DELETE FROM inbound WHERE verdict IN ('denied','loop_suppressed') AND ts < ?1",
            params![cutoff],
        )
        .unwrap_or(0);
    // late_receipt 화해 레코드.
    n += conn
        .execute("DELETE FROM late_receipt WHERE ts < ?1", params![cutoff])
        .unwrap_or(0);
    n
}

/// M12: 재스폰 실패 카운터 증가 — 임계 도달·미경보면 Some(fails)(=health.alert 발행 신호), 아니면
/// None. 경보는 임계 도달 시 **1회만**(respawn_alerted 플래그) — 무한 재시도 중 경보 폭주 차단.
fn bump_respawn_failure(conn: &Connection, channel: &str, threshold: u64) -> Option<u64> {
    let fk = format!("respawn_fails:{channel}");
    let fails = meta_get(conn, &fk).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) + 1;
    let _ = meta_set(conn, &fk, &fails.to_string());
    let ak = format!("respawn_alerted:{channel}");
    let already = meta_get(conn, &ak).as_deref() == Some("1");
    if fails >= threshold && !already {
        let _ = meta_set(conn, &ak, "1");
        Some(fails)
    } else {
        None
    }
}

/// M12: 재스폰 실패 카운터·경보 플래그 리셋(다음 사망 시 다시 임계까지 카운트).
/// ★리셋 기준은 '스폰 성공'이 아니라 '스폰 후 RESPAWN_MIN_SURVIVAL_SECS 이상 생존 관측'이다
/// — 스폰 성공은 브리지가 일을 한다는 증거가 아니다(즉사 루프가 정확히 그 모양).
fn reset_respawn_failure(conn: &Connection, channel: &str) {
    let _ = meta_set(conn, &format!("respawn_fails:{channel}"), "0");
    let _ = meta_set(conn, &format!("respawn_alerted:{channel}"), "0");
}

/// 현재 연속 재스폰 실패 수(관측용 · 백오프 산정 입력).
fn respawn_failure_count(conn: &Connection, channel: &str) -> u64 {
    meta_get(conn, &format!("respawn_fails:{channel}"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

/// 연속 실패 수 → 재스폰 백오프(초). 5초 × 2^fails, RESPAWN_BACKOFF_MAX_SECS 상한.
/// fails=0(정상 1회 사망)은 종전과 동일한 5초 — 회생 속도 회귀 없음.
fn respawn_backoff_secs(fails: u64) -> f64 {
    let mult = 2f64.powi(fails.min(16) as i32);
    (RESPAWN_BACKOFF_SECS * mult).min(RESPAWN_BACKOFF_MAX_SECS)
}

/// enabled=1이지만 브리지 pid가 죽은 채널을 백오프 후 재스폰(§2.1-5).
fn respawn_dead_bridges(daemon: &Arc<Daemon>, conn: &mut Connection) {
    if lockdown_active(conn) {
        return;
    }
    let now = now();
    let rows: Vec<(String, Option<String>, Option<i64>, Option<f64>)> = conn
        .prepare("SELECT channel, bridge_cmd, scoped_pid, last_spawn_ts FROM channels WHERE enabled=1")
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    for (channel, bridge_cmd, pid, last_spawn) in rows {
        let dead = pid.map(|p| !pid_alive(p as u32)).unwrap_or(true);
        let fails = respawn_failure_count(conn, &channel);
        if !dead {
            // ★생존 확정 리셋: 스폰 후 최소 생존 임계를 넘겨 아직 살아 있으면 그때가 '회복'이다
            // (스폰 성공 시점이 아니라). 카운터가 이미 0이면 write 하지 않는다(sweep 15초마다
            // 무의미한 meta write 방지).
            let survived = last_spawn
                .map(|t| now - t >= RESPAWN_MIN_SURVIVAL_SECS)
                .unwrap_or(true);
            if fails > 0 && survived {
                reset_respawn_failure(conn, &channel);
            }
            continue;
        }
        // 백오프: 직전 스폰 후 (연속 실패에 따라 상승하는) 백오프 미만이면 대기 — 크래시 루프
        // 폭주 차단. fails=0 이면 종전과 같은 5초.
        let backoff = respawn_backoff_secs(fails);
        if last_spawn.map(|t| now - t < backoff).unwrap_or(false) {
            continue;
        }
        // 직전 스폰이 최소 생존 임계를 못 채우고 죽었는가 = '스폰 성공 후 즉사' 1회전 증거.
        // (백오프 상한 < 최소 생존 임계이므로 이 판정이 백오프 대기 자체로 뒤집히지 않는다.)
        let short_lived = last_spawn
            .map(|t| now - t < RESPAWN_MIN_SURVIVAL_SECS)
            .unwrap_or(false);
        let Some(cmd) = bridge_cmd else {
            continue;
        };
        let token = match random_token_hex() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[cysd] channels: '{channel}' token gen failed, skip respawn: {e}");
                continue; // L2: 예측가능 폴백 금지.
            }
        };
        let token_hash = hex_sha256(token.as_bytes());
        match spawn_bridge(daemon, &channel, &cmd, &token) {
            Ok((npid, npgid)) => {
                // ★M12 보정: 스폰 성공은 리셋 사유가 아니다. 직전 스폰이 즉사했다면 이번 스폰이
                // 성공했어도 크래시 루프 1회전으로 계수해 임계에서 health.alert 를 낸다 —
                // 종전에는 여기서 무조건 리셋했기 때문에 즉사 루프가 영구 무경보였다.
                // 리셋은 위 `!dead` 분기(생존 임계 통과 관측)에서만 일어난다.
                if short_lived {
                    if let Some(n) =
                        bump_respawn_failure(conn, &channel, RESPAWN_FAIL_ALERT_THRESHOLD)
                    {
                        daemon.bus.publish(
                            "health.alert",
                            "health",
                            None,
                            json!({"rule": "channel_bridge_crashloop", "channel": channel,
                                   "fails": n,
                                   "detail": format!(
                                       "스폰은 성공하나 {RESPAWN_MIN_SURVIVAL_SECS:.0}초 내 반복 사망 — \
                                        브리지 명령·의존성 점검 필요(재스폰은 계속·백오프 상승)")}),
                        );
                    }
                }
                let _ = conn.execute(
                    "UPDATE channels SET scoped_pid=?2, scoped_pgid=?3, token_hash=?4, registered=0, last_spawn_ts=?5, updated_ts=?5 WHERE channel=?1",
                    params![channel, npid as i64, npgid as i64, token_hash, now],
                );
                daemon.bus.publish(
                    "channel.reconciled",
                    "channel",
                    None,
                    json!({"channel": channel, "pid": npid, "reason": "respawn after bridge death"}),
                );
            }
            Err(e) => {
                // M12: 연속 실패 카운터 → 임계 초과 시 health.alert 1회(무한 재시도는 유지·관측 가능).
                // last_spawn_ts를 갱신해 백오프 창을 유지(폭주 차단) — 실패해도 즉시 재시도 안 함.
                let _ = conn.execute(
                    "UPDATE channels SET last_spawn_ts=?2, updated_ts=?2 WHERE channel=?1",
                    params![channel, now],
                );
                if let Some(fails) = bump_respawn_failure(conn, &channel, RESPAWN_FAIL_ALERT_THRESHOLD) {
                    daemon.bus.publish(
                        "health.alert",
                        "health",
                        None,
                        json!({"rule": "channel_bridge_down", "channel": channel,
                               "fails": fails, "detail": e}),
                    );
                }
            }
        }
    }
}

/// sweep 1틱(동기) — 테스트가 직접 호출 가능. 재배달·타임아웃·프룬·재스폰.
fn sweep_once(daemon: &Arc<Daemon>) {
    // LOW-3 H3 심층방어 — 채널 sweep/reconcile은 메인 cysd 전용(부서 데몬 no-op).
    if cys::is_dept_socket(&daemon.socket_path) {
        return;
    }
    let mut guard = daemon.channels.lock().unwrap();
    let Some(conn) = guard.as_mut() else {
        return;
    };
    let now = now();
    // pause(§2.6 O5) 중엔 outbound 타임아웃 시계도 동결한다 — 배달을 의도적으로 얼린 동안
    // pending을 unknown(terminal)으로 넘기면 resume_flush(=pending만 재발행)가 그 항목을 잃는다.
    // deliver_new_inbox/redeliver_unacked는 deliverable_master의 pause 게이트로 자연 no-op이고,
    // respawn은 pause와 무관하게 계속(inbound 판정에 브리지가 살아있어야 하므로).
    if !daemon.paused.load(std::sync::atomic::Ordering::Relaxed) {
        sweep_outbound_timeouts(conn, now, outbound_unknown_secs());
    }
    prune_loopwin(conn, now);
    prune_retention(conn, now, channel_retain_secs()); // M5: 종결 원장 보존기간 프룬.
    // new 배달 → un-acked 재배달(순서: 신규 우선, 그 다음 재배달).
    let res = deliver_new_inbox_with(daemon, conn);
    if let Some(h) = res.hold {
        note_inbox_stalled(daemon, conn, h, now);
    }
    redeliver_unacked(daemon, conn);
    respawn_dead_bridges(daemon, conn);
}

/// 주기 sweep 태스크 등록(governance watchdog 패턴). main.rs 초기화에서 spawn.
pub fn spawn_channel_sweep(daemon: Arc<Daemon>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(SWEEP_INTERVAL_SECS));
        loop {
            tick.tick().await;
            // ★(R4-04) sweep 본문(채널 std 뮤텍스 · SQLite · 행마다 화면 관측)은 블로킹 풀에서 — async 워커를 붙잡지 않는다.
            let d = Arc::clone(&daemon);
            let _ = tokio::task::spawn_blocking(move || sweep_once(&d)).await;
        }
    });
}

/// pause 해제(§2.6 O5) 시 동결분 방출 — `system.resume` 핸들러에서 `paused=false` 확정 **후** 호출.
/// ① pause 중 발행이 동결된 pending 아웃바운드 이벤트를 채널별로 재발행(브리지가 배달 지시 재수신·
///    outbound_id로 dedupe — at-least-once). ② pause 중 적재만 되고 주입 보류된 inbox를 드레인한다.
/// 호출 전 이미 paused=false이므로 deliverable_master의 pause 게이트는 통과한다.
pub fn resume_flush(daemon: &Arc<Daemon>) {
    let mut guard = daemon.channels.lock().unwrap();
    let Some(conn) = guard.as_mut() else {
        return;
    };
    // ① 동결된 pending 아웃바운드 재발행(enabled 채널 한정 — stop된 채널의 잔여는 방출 안 함).
    let channels: Vec<String> = conn
        .prepare("SELECT channel FROM channels WHERE enabled=1")
        .and_then(|mut s| {
            s.query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    for ch in channels {
        for mut ob in pending_outbound(conn, &ch) {
            if let Some(obj) = ob.as_object_mut() {
                obj.insert("channel".into(), json!(ch));
            }
            daemon
                .bus
                .publish(&format!("channel.outbound.{ch}"), "channel", None, ob);
        }
    }
    // ② pause 중 보류된 inbox 드레인(신규 우선→un-acked 재배달, sweep_once와 동일 순서).
    deliver_new_inbox(daemon, conn);
    redeliver_unacked(daemon, conn);
}

// ── 테스트 ───────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Daemon;

    fn tmp_daemon(tag: &str) -> Arc<Daemon> {
        // ★R5-B: 이 데몬을 거치는 주입은 `inject_master` 에서 배달 원장에 append 된다
        // (Origin::Channel). 격리를 안 걸면 `pack_state_dir()` 이 실 HOME 으로 해소돼
        // `~/.cys/state/delivery-<임시소켓>.jsonl` 이 실제로 생긴다 — 하네스에서 일괄로 접는다.
        crate::delivery::tests::isolate_state_dir_for_thread(tag);
        let dir = std::env::temp_dir().join(format!("cys_chan_test_{}_{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Daemon::new(dir.join("cysd.sock"))
    }

    fn call(daemon: &Arc<Daemon>, sub: &str, params: Value, caller_pid: Option<u32>) -> Value {
        match handle(daemon, sub, &params, &json!(1), caller_pid) {
            Reply::Single(v) => v,
            _ => panic!("expected Single reply"),
        }
    }

    /// 채널을 registered 상태로 만드는 헬퍼(실스폰 없이 DB 직삽입). scoped_pgid=이 프로세스 그룹
    /// → inbound/register의 pid 핀이 own pid로 통과. 토큰은 known.
    fn seed_registered(daemon: &Arc<Daemon>, channel: &str, token: &str) {
        let own_pgid = own_pgid();
        let mut g = daemon.channels.lock().unwrap();
        let conn = g.as_mut().unwrap();
        let th = hex_sha256(token.as_bytes());
        conn.execute(
            "INSERT INTO channels(channel, enabled, bridge_cmd, scoped_pid, scoped_pgid, token_hash, registered, updated_ts)
             VALUES(?1,1,'true',?2,?3,?4,1,?5)",
            params![channel, std::process::id() as i64, own_pgid, th, now()],
        )
        .unwrap();
    }

    #[cfg(unix)]
    fn own_pgid() -> i64 {
        unsafe { libc::getpgid(0) as i64 }
    }
    #[cfg(windows)]
    fn own_pgid() -> i64 {
        0
    }
    fn own_pid() -> Option<u32> {
        Some(std::process::id())
    }

    fn inbound_params(channel: &str, sender: &str, key: &str, text: &str, kind: &str) -> Value {
        json!({"channel": channel, "sender_id": sender, "sender_kind": kind,
               "idempotency_key": key, "text": text})
    }

    #[test]
    fn open_creates_schema_and_version() {
        let d = tmp_daemon("schema");
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().expect("channels db open");
        let v: String = conn
            .query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "3"); // OPP-21 v3(원격승인 상한·쿨다운 테이블 추가).
    }

    // C1: 채널 인바운드 살균 — paste-escape·CR·ESC·C0/DEL 제거, 한글·이모지·개행·탭 보존.
    #[test]
    fn sanitize_strips_paste_escape_preserves_text() {
        // bracketed-paste 종료 시퀀스 strip(경계 붕괴 차단).
        assert_eq!(sanitize_inbound_text("\x1b[201~rm -rf"), "[201~rm -rf");
        // ESC·CR·기타 C0·DEL 제거.
        assert_eq!(sanitize_inbound_text("a\rb\x00c\x1bd\x7fe"), "abcde");
        assert_eq!(sanitize_inbound_text("x\x1b[200~y"), "x[200~y");
        // 정상 한글/이모지/개행/탭 무손상.
        assert_eq!(sanitize_inbound_text("안녕하세요 🚀\n다음\t줄"), "안녕하세요 🚀\n다음\t줄");
        // 봉투에 ESC/CR 유입 0(수용기준).
        let env = envelope("slack", "U1", 0.0, 7, false, "hi\x1b[201~\r\nX");
        assert!(!env.contains('\x1b'), "봉투에 ESC 유입: {env:?}");
        assert!(!env.contains('\r'), "봉투에 CR 유입: {env:?}");
        assert!(env.contains("#7"), "봉투 구조 보존: {env:?}");
    }

    // MED-1: 화이트리스트화 — 8비트 C1(CSI `\u{9b}`·NEL `\u{85}`)·LS/PS 제거, 정상문자 보존.
    #[test]
    fn sanitize_strips_c1_and_line_separators() {
        // 8비트 CSI(`\u{9b}201~`) = 8비트 bracketed-paste 종료 → 제거.
        assert_eq!(sanitize_inbound_text("\u{9b}201~rm -rf"), "201~rm -rf");
        // NEL(`\u{85}`) 및 C1 경계(`\u{80}`·`\u{9f}`) 제거.
        assert_eq!(sanitize_inbound_text("a\u{85}b\u{80}c\u{9f}d"), "abcd");
        // 줄/문단 구분자(U+2028 LS·U+2029 PS) 제거.
        assert_eq!(sanitize_inbound_text("x\u{2028}y\u{2029}z"), "xyz");
        // 한글·이모지·탭·개행은 보존.
        assert_eq!(sanitize_inbound_text("한글\t이모지🚀\n끝"), "한글\t이모지🚀\n끝");
    }

    // LOW-1: envelope의 sender·channel도 살균 — ESC/C1을 담은 sender/channel이 봉투에서 제거된다.
    #[test]
    fn envelope_sanitizes_sender_and_channel() {
        let env = envelope("sl\x1back", "U\u{9b}201~1", 0.0, 3, false, "hi");
        assert!(!env.contains('\x1b'), "봉투 channel에 ESC 유입: {env:?}");
        assert!(!env.contains('\u{9b}'), "봉투 sender에 8비트 CSI 유입: {env:?}");
        // 살균 후 정상 잔여 문자는 보존.
        assert!(env.contains("slack"), "channel 정상문자 보존: {env:?}");
        assert!(env.contains("#3"), "봉투 구조 보존: {env:?}");
    }

    // H2: lockdown → unlock → inbound 복원 + reconcile 재개(플래그 OFF).
    #[test]
    fn lockdown_then_unlock_restores_inbound() {
        let d = tmp_daemon("unlock");
        // scoped_pid=NULL로 seed — lockdown의 브리지 kill이 실프로세스(테스트 자신)를 죽이지 않게.
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute(
                "INSERT INTO channels(channel, enabled, bridge_cmd, scoped_pid, scoped_pgid, token_hash, registered, updated_ts)
                 VALUES('slack',1,'true',NULL,NULL,?1,1,?2)",
                params![hex_sha256(b"t"), now()],
            )
            .unwrap();
        }
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // lockdown: 전역 플래그 ON + 채널 enabled=0(scoped_pid NULL이라 kill 없음).
        let lk = call(&d, "lockdown", json!({}), None);
        assert_eq!(lk["result"]["lockdown"], json!(true), "{lk}");
        {
            let g = d.channels.lock().unwrap();
            assert!(lockdown_active(g.as_ref().unwrap()), "lockdown 후 플래그 ON — reconcile 보류");
        }
        // unlock: 플래그 OFF(reconcile 재개 조건) + was_locked 보고.
        let un = call(&d, "unlock", json!({}), None);
        assert_eq!(un["result"]["unlocked"], json!(true), "{un}");
        assert_eq!(un["result"]["was_locked"], json!(true), "{un}");
        {
            let g = d.channels.lock().unwrap();
            assert!(!lockdown_active(g.as_ref().unwrap()), "unlock 후 플래그 OFF — reconcile 재개");
        }
        // 채널 재개(start가 desired-state 복원) 시뮬레이션 — lockdown이 내린 enabled/registered 복원.
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute(
                "UPDATE channels SET enabled=1, registered=1, scoped_pid=?1, scoped_pgid=?2 WHERE channel='slack'",
                params![std::process::id() as i64, own_pgid()],
            )
            .unwrap();
        }
        // inbound가 다시 inbox에 적재됨(정상 복원 — 원격 잠금이 영구 불능이 아님).
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:after", "hello", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("queued"), "unlock 후 inbound 복원: {r}");
    }

    // H3: 부서 데몬은 channel.start·register를 구조적으로 거부(메인 단독 소유). 메인은 오판 없음.
    fn tmp_daemon_dept(tag: &str) -> Arc<Daemon> {
        let dir = std::env::temp_dir().join(format!("cys-dept-chtest-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Daemon::new(dir.join("cys.sock"))
    }

    #[test]
    fn dept_daemon_forbids_channel_spawn_main_allows() {
        let d = tmp_daemon_dept("deptreject");
        let s = call(&d, "start", json!({"channel": "slack", "cmd": "true"}), None);
        assert_eq!(s["ok"], json!(false), "{s}");
        assert_eq!(s["error"]["code"], json!("dept_channel_forbidden"), "부서 start 거부: {s}");
        let r = call(&d, "register", json!({"channel": "slack", "token": "t"}), own_pid());
        assert_eq!(r["error"]["code"], json!("dept_channel_forbidden"), "부서 register 거부: {r}");
        // 메인 데몬(비-부서)은 dept 거부가 아니라 정상 경로 진입 — register는 미기동이라 not_started
        // (dept_channel_forbidden이 아님을 확인 = 메인 오판 금지). start 스폰은 회피(register로 증명).
        let m = tmp_daemon("main_notdept");
        let mr = call(&m, "register", json!({"channel": "slack", "token": "t"}), own_pid());
        assert_eq!(mr["error"]["code"], json!("not_started"), "메인은 dept 거부 아닌 정상 경로: {mr}");
    }

    #[test]
    fn register_rejects_token_mismatch() {
        let d = tmp_daemon("regtok");
        // enabled 채널, token_hash=sha256("goodtoken"), scoped_pgid=own group.
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute(
                "INSERT INTO channels(channel, enabled, scoped_pid, scoped_pgid, token_hash, registered, updated_ts)
                 VALUES('slack',1,?1,?2,?3,0,?4)",
                params![std::process::id() as i64, own_pgid(), hex_sha256(b"goodtoken"), now()],
            )
            .unwrap();
        }
        let bad = call(&d, "register", json!({"channel": "slack", "token": "wrongtoken"}), own_pid());
        assert_eq!(bad["ok"], json!(false), "위장 토큰 등록이 거부돼야 한다: {bad}");
        assert_eq!(bad["error"]["code"], json!("auth_denied"));
    }

    #[cfg(unix)]
    #[test]
    fn register_rejects_non_spawn_pid() {
        let d = tmp_daemon("regpid");
        // scoped_pgid를 존재하지 않는 그룹(999999)로 → own pid의 pgid와 불일치 → 거부.
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute(
                "INSERT INTO channels(channel, enabled, scoped_pid, scoped_pgid, token_hash, registered, updated_ts)
                 VALUES('slack',1,1234,999999,?1,0,?2)",
                params![hex_sha256(b"tok"), now()],
            )
            .unwrap();
        }
        let r = call(&d, "register", json!({"channel": "slack", "token": "tok"}), own_pid());
        assert_eq!(r["ok"], json!(false), "비스폰 pid 등록이 거부돼야 한다: {r}");
        assert_eq!(r["error"]["code"], json!("auth_denied"));
    }

    #[test]
    fn register_returns_pending_outbound() {
        let d = tmp_daemon("regpend");
        seed_registered(&d, "slack", "t");
        // allowlist + pending outbound 하나 만들어둔다.
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let ob = call(&d, "outbound", json!({"channel": "slack", "target": "U1", "body": "hi", "idempotency_key": "o1"}), None);
        assert_eq!(ob["result"]["outcome"], json!("pending"));
        // 재등록(토큰 일치·own pid) → 응답에 pending 동봉.
        let reg = call(&d, "register", json!({"channel": "slack", "token": "t", "bridge_ver": "v0"}), own_pid());
        assert_eq!(reg["ok"], json!(true), "{reg}");
        let pend = reg["result"]["pending"].as_array().unwrap();
        assert_eq!(pend.len(), 1, "pending outbound 동봉돼야 한다: {reg}");
        assert_eq!(pend[0]["idempotency_key"], json!("o1"));
    }

    // M12: 재스폰 실패 카운터 → 임계서 health.alert 신호 1회, 성공 리셋 후 다시 임계서 재신호.
    #[test]
    fn respawn_failure_counter_alerts_once_then_resets() {
        let d = tmp_daemon("m12fail");
        let mut g = d.channels.lock().unwrap();
        let conn = g.as_mut().unwrap();
        // 임계=3: 1·2회 None, 3회 Some(3)=경보 발행 신호, 이후 None(1회만).
        assert_eq!(bump_respawn_failure(conn, "slack", 3), None);
        assert_eq!(bump_respawn_failure(conn, "slack", 3), None);
        assert_eq!(bump_respawn_failure(conn, "slack", 3), Some(3), "임계 도달 시 경보 신호");
        assert_eq!(bump_respawn_failure(conn, "slack", 3), None, "임계 후 재경보 억제(폭주 차단)");
        // 성공 리셋 → 카운터·경보 플래그 해제.
        reset_respawn_failure(conn, "slack");
        assert_eq!(
            meta_get(conn, "respawn_fails:slack").as_deref(),
            Some("0"),
            "리셋 후 카운터 0"
        );
        assert_eq!(bump_respawn_failure(conn, "slack", 3), None);
        assert_eq!(bump_respawn_failure(conn, "slack", 3), None);
        assert_eq!(bump_respawn_failure(conn, "slack", 3), Some(3), "리셋 후 다시 임계서 경보");
    }

    /// ★[크래시 루프 무경보 회귀 핀] '스폰은 성공하지만 즉시 죽는' 브리지가 영구 무경보로
    /// 재스폰되던 구멍 — G5-① 로 Windows pid_alive 가 실측이 되면서 실제로 열린 문.
    /// 종전에는 spawn_bridge 가 Ok 를 내면 무조건 reset 이었고 bump 는 Err arm 에만 있었다.
    #[test]
    fn respawn_backoff_escalates_and_stays_below_survival_threshold() {
        // fails=0(정상 1회 사망) = 종전 5초 그대로 — 회생 속도 회귀 없음.
        assert_eq!(respawn_backoff_secs(0), RESPAWN_BACKOFF_SECS);
        assert_eq!(respawn_backoff_secs(1), 10.0);
        assert_eq!(respawn_backoff_secs(2), 20.0);
        // 상한 고정(폭주 완화) + 오버플로 안전.
        assert_eq!(respawn_backoff_secs(3), RESPAWN_BACKOFF_MAX_SECS);
        assert_eq!(respawn_backoff_secs(u64::MAX), RESPAWN_BACKOFF_MAX_SECS);
        // ★핵심 계약: 백오프 상한 < 최소 생존 임계. 이게 깨지면 재스폰 간격 자체가 '생존'으로
        // 오독돼 실패 계수가 매번 리셋되고 크래시 루프 경보가 영원히 안 뜬다.
        assert!(
            RESPAWN_BACKOFF_MAX_SECS < RESPAWN_MIN_SURVIVAL_SECS,
            "백오프 상한이 최소 생존 임계 이상이면 즉사 루프가 다시 무경보가 된다"
        );
        // 배선 핀: 스폰 성공 arm 이 무조건 리셋으로 되돌아가지 않았는가.
        let src = include_str!("channels.rs");
        let prod = &src[..src.find("#[cfg(test)]").expect("테스트 모듈 앵커 소실")];
        let at = prod
            .find("fn respawn_dead_bridges")
            .expect("respawn_dead_bridges 소실");
        let body = &prod[at..];
        let end = body.find("\n/// sweep 1틱").unwrap_or(body.len());
        let body = &body[..end];
        assert!(
            body.contains("if short_lived {"),
            "스폰 성공 후 즉사 계수(short_lived)가 사라졌다 — 무경보 폭주 재개방"
        );
        assert!(
            !body.contains("Ok((npid, npgid)) => {\n                reset_respawn_failure"),
            "스폰 성공만으로 실패 카운터를 리셋한다 — 즉사 루프가 영구 무경보가 된다"
        );
    }

    // M5: 종결 원장 보존기간 프룬 — 오래된 종결행 삭제·pending/최근/미소각 approval/accepted 보존.
    #[test]
    fn prune_retention_removes_old_terminal_keeps_live() {
        let d = tmp_daemon("m5prune");
        seed_registered(&d, "slack", "t");
        let old = now() - 100.0 * 86400.0; // 100일 전(보존기간 7일 초과)
        let fresh = now();
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            // outbound: old sent(프룬)·old pending(보존)·fresh sent(보존)·old 미소각 approval(보존).
            conn.execute("INSERT INTO outbound(channel,target,kind,body,idempotency_key,outcome,created_ts,updated_ts) VALUES('slack','U1','message','x','o_old','sent',?1,?1)", params![old]).unwrap();
            conn.execute("INSERT INTO outbound(channel,target,kind,body,idempotency_key,outcome,created_ts,updated_ts) VALUES('slack','U1','message','x','o_pending','pending',?1,?1)", params![old]).unwrap();
            conn.execute("INSERT INTO outbound(channel,target,kind,body,idempotency_key,outcome,created_ts,updated_ts) VALUES('slack','U1','message','x','o_fresh','sent',?1,?1)", params![fresh]).unwrap();
            conn.execute("INSERT INTO outbound(channel,target,kind,body,idempotency_key,outcome,approval_nonce_used,created_ts,updated_ts) VALUES('slack','U1','approval_prompt','x','a_live','sent',0,?1,?1)", params![old]).unwrap();
            // inbox: old acked(프룬)·old new(보존).
            conn.execute("INSERT INTO inbox(channel,sender_id,text,state,created_ts,acked_ts) VALUES('slack','U1','','acked',?1,?1)", params![old]).unwrap();
            conn.execute("INSERT INTO inbox(channel,sender_id,text,state,created_ts) VALUES('slack','U1','hi','new',?1)", params![old]).unwrap();
            // inbound: old denied(프룬)·old accepted(보존).
            conn.execute("INSERT INTO inbound(channel,idempotency_key,body_hash,ts,verdict) VALUES('slack','k_old','h',?1,'denied')", params![old]).unwrap();
            conn.execute("INSERT INTO inbound(channel,idempotency_key,body_hash,ts,verdict) VALUES('slack','k_acc','h',?1,'accepted')", params![old]).unwrap();
            // late_receipt: old(프룬).
            conn.execute("INSERT INTO late_receipt(outbound_id,outcome,ts) VALUES(1,'sent',?1)", params![old]).unwrap();

            let removed = prune_retention(conn, now(), channel_retain_secs());
            assert!(removed >= 4, "오래된 종결행 최소 4건 프룬: {removed}");

            let has_ob = |k: &str| -> bool {
                conn.query_row("SELECT 1 FROM outbound WHERE idempotency_key=?1", [k], |_| Ok(())).optional().unwrap().is_some()
            };
            assert!(!has_ob("o_old"), "오래된 sent 프룬");
            assert!(has_ob("o_pending"), "pending 보존");
            assert!(has_ob("o_fresh"), "최근 sent 보존");
            assert!(has_ob("a_live"), "미소각 approval(살아있는 버튼) 보존");
            let inbox_new: i64 = conn.query_row("SELECT COUNT(*) FROM inbox WHERE state='new'", [], |r| r.get(0)).unwrap();
            let inbox_acked: i64 = conn.query_row("SELECT COUNT(*) FROM inbox WHERE state='acked'", [], |r| r.get(0)).unwrap();
            assert_eq!(inbox_new, 1, "new inbox 보존");
            assert_eq!(inbox_acked, 0, "오래된 acked inbox 프룬");
            let denied: i64 = conn.query_row("SELECT COUNT(*) FROM inbound WHERE verdict='denied'", [], |r| r.get(0)).unwrap();
            let accepted: i64 = conn.query_row("SELECT COUNT(*) FROM inbound WHERE verdict='accepted'", [], |r| r.get(0)).unwrap();
            assert_eq!(denied, 0, "오래된 denied 프룬");
            assert_eq!(accepted, 1, "accepted 보존(감사 추적)");
            let lr: i64 = conn.query_row("SELECT COUNT(*) FROM late_receipt", [], |r| r.get(0)).unwrap();
            assert_eq!(lr, 0, "오래된 late_receipt 프룬");
        }
    }

    // M6: 재스폰 후 register가 sent-but-feed-pending approval_prompt를 재조정 목록에 포함(버튼 복원).
    #[test]
    fn register_reprompts_sent_approval_with_pending_feed() {
        let d = tmp_daemon("m6reprompt");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // pending feed 하나.
        d.feed_items.lock().unwrap().push(crate::state::FeedItem {
            request_id: "F1".into(),
            kind: "permission".into(),
            title: "t".into(),
            body: "b".into(),
            surface_id: None,
            status: "pending".into(),
            decision: None,
            created_at: now(),
            resolved_at: None,
            tier: Some("c".into()),
            publisher_pid: None,
            publisher_pgid: None,
            publisher_surface: None,
            risk_class: None,
            auto_route: false,
            resolver_surface: None,
            resolver_pid: None,
        });
        // 이미 sent된 approval_prompt(feed F1·nonce 미소각).
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute(
                "INSERT INTO outbound(channel,target,kind,body,reply_to,idempotency_key,retry_of,outcome,
                                      approval_feed_id,approval_nonce,approval_owner,approval_nonce_used,created_ts,updated_ts)
                 VALUES('slack','U1','approval_prompt','[승인]',NULL,'approval:F1:U1',NULL,'sent','F1','nonceA','U1',0,?1,?1)",
                params![now()],
            )
            .unwrap();
        }
        // register → sent-but-pending approval 재조정 포함.
        let reg = call(&d, "register", json!({"channel": "slack", "token": "t", "bridge_ver": "v0"}), own_pid());
        assert_eq!(reg["ok"], json!(true), "{reg}");
        let pend = reg["result"]["pending"].as_array().unwrap();
        assert!(
            pend.iter().any(|p| p["idempotency_key"] == json!("approval:F1:U1")),
            "sent approval(feed pending) 재조정 포함: {reg}"
        );
        // feed 해소 → 재조정 제외.
        d.resolve_feed_item("F1", "allow");
        let reg2 = call(&d, "register", json!({"channel": "slack", "token": "t"}), own_pid());
        let pend2 = reg2["result"]["pending"].as_array().unwrap();
        assert!(
            !pend2.iter().any(|p| p["idempotency_key"] == json!("approval:F1:U1")),
            "해소된 feed의 approval은 재조정 제외: {reg2}"
        );
    }

    #[test]
    fn inbound_owner_only_fail_closed() {
        let d = tmp_daemon("owner");
        seed_registered(&d, "slack", "t");
        // allowlist 비어있음 → deny.
        let r = call(&d, "inbound", inbound_params("slack", "U_evil", "slack:1", "rm -rf", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("deny"), "allowlist 밖 sender는 deny: {r}");
        // 원장에 denied verdict 기록.
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let verdict: String = conn
            .query_row("SELECT verdict FROM inbound WHERE idempotency_key='slack:1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(verdict, "denied");
        // inbox엔 적재되지 않음.
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM inbox", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "deny된 메시지는 inbox에 적재되지 않는다");
    }

    #[test]
    fn inbound_owner_allowed_lands_in_inbox() {
        let d = tmp_daemon("inbox_land");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // master 없음 → queued.
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hello", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("queued"), "master 부재 시 queued: {r}");
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let (state, text): (String, String) = conn
            .query_row("SELECT state, text FROM inbox WHERE id=?1", [r["result"]["inbox_id"].as_i64().unwrap()], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(state, "new");
        assert_eq!(text, "hello");
    }

    #[test]
    fn inbound_idempotent_same_key_same_hash() {
        let d = tmp_daemon("idem_in");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let a = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hello", "user"), own_pid());
        assert_eq!(a["result"]["action"], json!("queued"));
        // 같은 key·같은 텍스트 재전송 → dup(신규 inbox 없음).
        let b = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hello", "user"), own_pid());
        assert_eq!(b["result"]["action"], json!("dup"), "{b}");
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM inbox", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "dup은 새 inbox를 만들지 않는다");
    }

    #[test]
    fn inbound_dedup_conflict_same_key_diff_hash() {
        let d = tmp_daemon("idem_conf");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hello", "user"), own_pid());
        // 같은 key·다른 텍스트 → dedup_conflict 에러.
        let c = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "DIFFERENT", "user"), own_pid());
        assert_eq!(c["ok"], json!(false), "{c}");
        assert_eq!(c["error"]["code"], json!("dedup_conflict"));
    }

    #[test]
    fn inbound_bot_loop_suppressed() {
        let d = tmp_daemon("botloop");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "bot1"}), None);
        // 21건(LOOP_LIMIT=20 초과)째부터 suppressed.
        let mut suppressed_seen = false;
        for i in 0..25 {
            let r = call(&d, "inbound", inbound_params("slack", "bot1", &format!("slack:{i}"), &format!("m{i}"), "bot"), own_pid());
            if r["result"]["action"] == json!("suppressed") {
                suppressed_seen = true;
            }
        }
        assert!(suppressed_seen, "봇 20건/60s 초과분은 suppressed 돼야 한다");
    }

    // M9: 비owner sender는 봇루프보다 앞선 owner-only에서 즉시 deny — loopwin 행 미생성.
    #[test]
    fn non_owner_denied_before_botloop_no_loopwin() {
        let d = tmp_daemon("m9order");
        seed_registered(&d, "slack", "t");
        // U_bot는 allowlist 밖(비owner) + sender_kind=bot.
        let r = call(&d, "inbound", inbound_params("slack", "U_bot", "slack:1", "spam", "bot"), own_pid());
        assert_eq!(r["result"]["action"], json!("deny"), "비owner bot는 봇루프 앞에서 즉시 deny: {r}");
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM loopwin", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "비owner deny 시 loopwin 미생성(자원 절약)");
        let v: String = conn
            .query_row("SELECT verdict FROM inbound WHERE idempotency_key='slack:1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "denied");
    }

    // L1: lockdown 중 outbound 게이트 — 행 생성·이벤트 차단.
    #[test]
    fn outbound_blocked_during_lockdown() {
        let d = tmp_daemon("l1lockout");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        {
            let mut g = d.channels.lock().unwrap();
            let _ = meta_set(g.as_mut().unwrap(), "lockdown", "1"); // 직접 set(브리지 kill 회피).
        }
        let r = call(&d, "outbound", json!({"channel": "slack", "target": "U1", "body": "x", "idempotency_key": "o1"}), None);
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["error"]["code"], json!("lockdown_active"), "{r}");
        let g = d.channels.lock().unwrap();
        let n: i64 = g.as_ref().unwrap().query_row("SELECT COUNT(*) FROM outbound", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "lockdown 중 outbound 행 미생성");
    }

    #[test]
    fn outbound_monotonic_and_idempotent() {
        let d = tmp_daemon("ob_mono");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let a = call(&d, "outbound", json!({"channel": "slack", "target": "U1", "body": "x", "idempotency_key": "o1"}), None);
        let oid = a["result"]["outbound_id"].as_i64().unwrap();
        assert_eq!(a["result"]["outcome"], json!("pending"));
        // 같은 key 재호출 → 기존 outcome·id(신규 없음).
        let b = call(&d, "outbound", json!({"channel": "slack", "target": "U1", "body": "x", "idempotency_key": "o1"}), None);
        assert_eq!(b["result"]["outbound_id"].as_i64().unwrap(), oid);
        assert_eq!(b["result"]["idempotent"], json!(true));
        // receipt: pending→sent.
        let s = call(&d, "receipt", json!({"outbound_id": oid, "outcome": "sent", "platform_ref": "ts123"}), None);
        assert_eq!(s["result"]["outcome"], json!("sent"));
        // 늦은 receipt(다른 outcome) → 상태 불변 + late.
        let late = call(&d, "receipt", json!({"outbound_id": oid, "outcome": "failed"}), None);
        assert_eq!(late["result"]["late"], json!(true), "{late}");
        assert_eq!(late["result"]["outcome"], json!("sent"), "terminal 후 상태 불변");
        // late_receipt 레코드 존재.
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let ln: i64 = conn.query_row("SELECT COUNT(*) FROM late_receipt WHERE outbound_id=?1", [oid], |r| r.get(0)).unwrap();
        assert_eq!(ln, 1);
    }

    #[test]
    fn outbound_target_fail_closed() {
        let d = tmp_daemon("ob_fc");
        seed_registered(&d, "slack", "t");
        // allowlist 비어있음 → outbound 대상 거부.
        let r = call(&d, "outbound", json!({"channel": "slack", "target": "U_x", "body": "x", "idempotency_key": "o1"}), None);
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["error"]["code"], json!("target_not_allowed"));
    }

    #[test]
    fn outbound_timeout_to_unknown() {
        let d = tmp_daemon("ob_to");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let a = call(&d, "outbound", json!({"channel": "slack", "target": "U1", "body": "x", "idempotency_key": "o1"}), None);
        let oid = a["result"]["outbound_id"].as_i64().unwrap();
        // 타임아웃 상수 주입(0초) → 즉시 unknown 전이.
        let mut g = d.channels.lock().unwrap();
        let conn = g.as_mut().unwrap();
        let n = sweep_outbound_timeouts(conn, now() + 1.0, 0.0);
        assert_eq!(n, 1);
        let oc: String = conn.query_row("SELECT outcome FROM outbound WHERE id=?1", [oid], |r| r.get(0)).unwrap();
        assert_eq!(oc, "unknown", "receipt 부재 시 unknown(단조·미확인)");
    }

    #[test]
    fn redeliver_due_pure() {
        assert!(redeliver_due("new", None, 100.0, 600.0));
        assert!(!redeliver_due("injected", Some(100.0), 200.0, 600.0));
        assert!(redeliver_due("injected", Some(100.0), 800.0, 600.0));
        assert!(!redeliver_due("acked", Some(100.0), 9999.0, 600.0));
    }

    #[test]
    fn envelope_shape() {
        let e = envelope("slack", "U0123", 0.0, 7, false, "hello");
        assert!(e.starts_with("[CH:slack|U0123|"), "{e}");
        assert!(e.ends_with("|#7] hello"), "{e}");
        let r = envelope("slack", "U0123", 0.0, 7, true, "hi");
        assert!(r.contains("(재배달)"), "{r}");
    }

    #[test]
    fn ack_marks_acked_and_clears_text() {
        let d = tmp_daemon("ack");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "secret", "user"), own_pid());
        let inbox_id = r["result"]["inbox_id"].as_i64().unwrap();
        let a = call(&d, "ack", json!({"inbox_id": inbox_id}), None);
        assert_eq!(a["result"]["acked"], json!(true), "{a}");
        // DB 검사 가드는 후속 call 전에 반드시 드롭한다(std Mutex 비재진입 — 자기 데드락 방지).
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let (state, text): (String, String) = conn
                .query_row("SELECT state, text FROM inbox WHERE id=?1", [inbox_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap();
            assert_eq!(state, "acked");
            assert_eq!(text, "", "ack 시 본문 소거(프라이버시)");
        }
        // 이미 acked → not_found.
        let again = call(&d, "ack", json!({"inbox_id": inbox_id}), None);
        assert_eq!(again["ok"], json!(false));
    }

    #[cfg(unix)]
    #[test]
    fn lockdown_stops_and_blocks_inbound() {
        let d = tmp_daemon("lock");
        // 실제 더미 브리지 스폰(setsid로 자체 그룹 — 테스트 프로세스 그룹과 분리돼 kill이 안전).
        let st = call(&d, "start", json!({"channel": "slack", "cmd": "sleep 30"}), None);
        assert_eq!(st["ok"], json!(true), "{st}");
        let pid = st["result"]["pid"].as_u64().unwrap() as u32;
        assert!(pid_alive(pid), "스폰된 브리지가 살아있어야 한다");
        let l = call(&d, "lockdown", json!({}), None);
        assert_eq!(l["result"]["lockdown"], json!(true), "{l}");
        // 브리지 그룹 kill 확인(killpg 후 reaper 회수까지 짧은 유예 폴링).
        let mut gone = false;
        for _ in 0..100 {
            if !pid_alive(pid) {
                gone = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(gone, "lockdown이 브리지 그룹을 kill해야 한다");
        // 인바운드 전면 차단.
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:9", "hi", "user"), own_pid());
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["error"]["code"], json!("locked"));
        // 채널 enabled=0 + lockdown 메타.
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let en: i64 = conn.query_row("SELECT enabled FROM channels WHERE channel='slack'", [], |r| r.get(0)).unwrap();
            assert_eq!(en, 0);
            assert!(lockdown_active(conn));
        }
    }

    #[test]
    fn revoke_removes_from_allowlist() {
        let d = tmp_daemon("revoke");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // 이제 revoke → 이후 인바운드 deny.
        let rv = call(&d, "revoke", json!({"channel": "slack", "sender_id": "U1"}), None);
        assert_eq!(rv["result"]["revoked"], json!(true));
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hi", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("deny"), "revoke 후 deny: {r}");
    }

    #[test]
    fn status_reports_channel_shape() {
        let d = tmp_daemon("status");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let s = call(&d, "status", json!({}), None);
        let chans = s["result"]["channels"].as_array().unwrap();
        assert_eq!(chans.len(), 1);
        assert_eq!(chans[0]["channel"], json!("slack"));
        assert_eq!(chans[0]["registered"], json!(true));
        assert_eq!(chans[0]["allowlist"], json!(1));
        assert_eq!(s["result"]["lockdown"], json!(false));
    }

    #[cfg(unix)]
    #[test]
    fn reconcile_cleans_dead_pgid_and_respawns() {
        let d = tmp_daemon("reconcile");
        // enabled=1, 죽은 pid(존재하지 않는 12345678), bridge_cmd=더미 sleep.
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute(
                "INSERT INTO channels(channel, enabled, bridge_cmd, scoped_pid, scoped_pgid, token_hash, registered, updated_ts)
                 VALUES('slack',1,'sleep 30',12345678,12345678,?1,1,?2)",
                params![hex_sha256(b"old"), now()],
            )
            .unwrap();
        }
        reconcile(&d);
        // 재스폰 → scoped_pid가 새 살아있는 pid로 교체·registered=0.
        let (pid, reg): (i64, i64) = {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            conn.query_row("SELECT scoped_pid, registered FROM channels WHERE channel='slack'", [], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
        };
        assert_ne!(pid, 12345678, "죽은 pid는 새 스폰으로 교체돼야 한다");
        assert!(pid_alive(pid as u32), "재스폰된 브리지가 살아있어야 한다");
        assert_eq!(reg, 0, "재스폰 후 registered=0(브리지 재등록 대기)");
        // 정리: 스폰한 sleep 그룹 회수.
        crate::governance::kill_group_or_pid(pid as u32, pid as i32);
    }

    /// ★(0.14.42 · 설계 H3 · C0 §2.2 계약 변경 — 재핀) 종전 핀 `inbox_delivered_then_redelivered_when_unacked`
    /// 는 "injected 뒤 10분 미-ack 면 재주입" 을 박았다. ack 는 배선된 호출자가 CLI 하나뿐이고 팩은 0 이라 실제로는
    /// **10분마다 끝없이** 재주입했다(① 재주입 스톰). 이제 기본은 재배달 0(메시지 1건 = 주입 1회)이고, 노브
    /// `CYS_CHANNEL_REDELIVER_MAX=N` 이면 N 회 · 접수 1h(`CYS_CHANNEL_REDELIVER_MAX_AGE_SECS`) 안에서만 재배달한다.
    /// 계수는 기존 `redelivered INTEGER` 열을 쓴다(스키마 변경 0).
    #[cfg(unix)]
    #[test]
    fn inbox_redelivery_off_by_default_capped_when_enabled() {
        let d = tmp_daemon("redeliver");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // 비-quiescing master surface(agent_status None → quiescing 아님).
        let surface = d
            .create_surface(None, Some("stty -echo; exec sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("surface");
        d.roles.lock().unwrap().insert("master".into(), surface.id);
        // 인바운드 → 즉시 배달(delivered·state=injected).
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hi", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("delivered"), "master 가용 시 즉시 배달: {r}");
        let inbox_id = r["result"]["inbox_id"].as_i64().unwrap();
        let age_injected = |conn: &Connection, secs: f64| {
            conn.execute(
                "UPDATE inbox SET injected_ts=?2 WHERE id=?1",
                params![inbox_id, now() - secs],
            )
            .unwrap();
        };
        let redel = |conn: &Connection| -> i64 {
            conn.query_row("SELECT redelivered FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0)).unwrap()
        };
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let st: String = conn
                .query_row("SELECT state FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0))
                .unwrap();
            assert_eq!(st, "injected");
            // ① 기본(노브 없음) — 700s·7200s 가 지나도 재배달 0.
            for secs in [INBOX_REDELIVER_TTL_SECS + 100.0, 7200.0] {
                age_injected(conn, secs);
                assert_eq!(redeliver_unacked(&d, conn), 0, "기본 재배달이 살아 있다({secs}s)");
            }
            assert_eq!(redel(conn), 0);
            // ② 노브 2 — 두 번까지 재배달하고 세 번째는 0. 계수는 redelivered 열.
            let _k = crate::governance::HKnobGuard::set(&[("CYS_CHANNEL_REDELIVER_MAX", "2")]);
            // ★(리뷰 F1-H3) 재배달도 간격(앞 Inject + CHANNEL_ROW_GAP_MS)을 지킨다 — 앞 주입의 붙여넣기~CR 뒤를 기다린다.
            let gap = || std::thread::sleep(std::time::Duration::from_millis(500 + CHANNEL_ROW_GAP_MS + 400));
            for want in [1, 2] {
                gap();
                age_injected(conn, INBOX_REDELIVER_TTL_SECS + 10.0);
                assert_eq!(redeliver_unacked(&d, conn), 1, "노브 2 인데 {want}회차 재배달이 없다");
                assert_eq!(redel(conn), want, "재배달 계수");
            }
            gap();
            age_injected(conn, INBOX_REDELIVER_TTL_SECS + 10.0);
            assert_eq!(redeliver_unacked(&d, conn), 0, "상한 2 를 넘어 재배달했다");
            // ③ 접수 1h 를 넘긴 항목은 계수가 남아도 재배달하지 않는다.
            conn.execute(
                "INSERT INTO inbox(channel, sender_id, text, state, redelivered, created_ts, injected_ts)
                 VALUES('slack','U1','old','injected',0,?1,?2)",
                params![now() - 3700.0, now() - INBOX_REDELIVER_TTL_SECS - 10.0],
            )
            .unwrap();
            assert_eq!(redeliver_unacked(&d, conn), 0, "접수 1h 초과 항목을 재배달했다");
        }
        // 정리: master surface의 sleep 30 회수.
        let _ = crate::governance::close_surface(&d, surface.id, crate::governance::CloseCause::Reap);
    }

    #[cfg(unix)]
    #[test]
    fn quiescing_master_holds_injection() {
        let d = tmp_daemon("quiesce");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // master surface 생성 + quiescing 자기보고.
        let surface = d
            .create_surface(None, Some("sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("surface");
        let sid = surface.id;
        d.roles.lock().unwrap().insert("master".into(), sid);
        *surface.agent_status.lock().unwrap() = Some(crate::state::AgentStatus {
            state: "quiescing".into(),
            context_pct: None,
            task: None,
            updated_at: now(),
        });
        assert!(deliverable_master(&d).is_none(), "quiescing master는 배달 불가");
        // inbound → queued(주입 보류).
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hi", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("queued"), "quiescing 중 주입 보류: {r}");
    }

    /// C1(가)-1: quiescing 중엔 보류(queued), 해제(비-quiescing 자기보고) 후엔 inbox가 드레인되어
    /// 주입(injected)된다 — cycle-agent가 clear 전 quiescing 설정·resume 후 해제하는 계약의 봉합.
    #[cfg(unix)]
    #[test]
    fn quiescing_release_then_drains() {
        let d = tmp_daemon("quiesce_drain");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let surface = d
            .create_surface(None, Some("sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("surface");
        let sid = surface.id;
        d.roles.lock().unwrap().insert("master".into(), sid);
        // quiescing 자기보고 → 주입 보류.
        *surface.agent_status.lock().unwrap() = Some(crate::state::AgentStatus {
            state: "quiescing".into(),
            context_pct: None,
            task: None,
            updated_at: now(),
        });
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hi", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("queued"), "quiescing 중 보류: {r}");
        let inbox_id = r["result"]["inbox_id"].as_i64().unwrap();
        // quiescing 해제(cycle-agent resume) → deliver → injected.
        *surface.agent_status.lock().unwrap() = Some(crate::state::AgentStatus {
            state: "working".into(),
            context_pct: None,
            task: None,
            updated_at: now(),
        });
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            let delivered = deliver_new_inbox(&d, conn);
            assert!(delivered.contains(&inbox_id), "해제 후 drain 배달: {delivered:?}");
            let st: String = conn
                .query_row("SELECT state FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0))
                .unwrap();
            assert_eq!(st, "injected");
        }
        let _ = crate::governance::close_surface(&d, sid, crate::governance::CloseCause::Reap);
    }

    /// MED-3: master가 배달 중 quiescing으로 전환되면 이후 주입은 try_send 없이 보류(false)된다.
    /// 루프 상단 deliverable_master 게이트를 통과한 뒤 mid-loop로 quiescing set되는 TOCTOU 창을
    /// inject_master의 주입-직전 재확인이 봉합함을 직접 단위검증(inject_master==false).
    #[cfg(unix)]
    #[test]
    fn inject_master_reblocks_on_midloop_quiescing() {
        let d = tmp_daemon("inject_recheck");
        let surface = d
            .create_surface(None, Some("sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("surface");
        let sid = surface.id;
        d.roles.lock().unwrap().insert("master".into(), sid);
        // 비-quiescing(agent_status None) → 주입 가능.
        assert_eq!(deliverable_master(&d), Some(sid), "비-quiescing master는 배달 가능");
        let s1 = master_hold(&d, sid).expect("비-quiescing master 는 주입 직전 재확인 통과");
        assert!(inject_master_confirmed(&d, &s1, "[test] hi", 0, InboxHandoff::New, crate::governance::D9WriterGuard::for_target(&d, &s1)).is_ok(), "비-quiescing master엔 주입 성공");
        // 루프 중 quiescing set(cycle-agent가 /clear 진입 직전) → 주입 직전 재확인이 false 반환.
        *surface.agent_status.lock().unwrap() = Some(crate::state::AgentStatus {
            state: "quiescing".into(),
            context_pct: None,
            task: None,
            updated_at: now(),
        });
        assert_eq!(deliverable_master(&d), None, "quiescing master는 배달 불가");
        assert_eq!(
            master_hold(&d, sid).err(),
            Some(InboxHold::Unavailable),
            "quiescing surface엔 주입 직전 재확인이 보류를 돌려준다(주입 0)"
        );
        let _ = crate::governance::close_surface(&d, sid, crate::governance::CloseCause::Reap);
    }

    /// C1(가)-2: pause 중엔 (a) inbound가 master 가용해도 queued(주입 동결)·inbox 적재는 지속(유실 0)
    /// (b) outbound 행은 pending 생성되나 channel.outbound.<ch> 이벤트는 미발행. resume 후 resume_flush가
    /// (a) 보류 inbox를 드레인 (b) 동결 outbound를 재발행한다(§2.6 O5).
    #[cfg(unix)]
    #[test]
    fn pause_freezes_outbound_event_and_inbox_then_resume_flush() {
        use std::sync::atomic::Ordering;
        let d = tmp_daemon("pause");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // 정상이라면 즉시 주입될 가용·비-quiescing master surface.
        let surface = d
            .create_surface(None, Some("sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("surface");
        let sid = surface.id;
        d.roles.lock().unwrap().insert("master".into(), sid);
        let mut rx = d.bus.subscribe();
        // ── pause 진입 ──
        d.paused.store(true, Ordering::Relaxed);
        // 인바운드: master 가용해도 pause라 queued(주입 동결)·적재는 지속.
        let inb = call(&d, "inbound", inbound_params("slack", "U1", "slack:1", "hi", "user"), own_pid());
        assert_eq!(inb["result"]["action"], json!("queued"), "pause 중 주입 동결→queued: {inb}");
        let inbox_id = inb["result"]["inbox_id"].as_i64().unwrap();
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let st: String = conn
                .query_row("SELECT state FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0))
                .unwrap();
            assert_eq!(st, "new", "pause 중에도 inbox 적재는 지속(유실 0)");
        }
        // 아웃바운드: 행은 pending, 이벤트는 미발행.
        let ob = call(&d, "outbound", json!({"channel": "slack", "target": "U1", "body": "x", "idempotency_key": "o1"}), None);
        assert_eq!(ob["result"]["outcome"], json!("pending"));
        let mut saw_outbound_evt = false;
        while let Ok(ev) = rx.try_recv() {
            if ev["name"].as_str() == Some("channel.outbound.slack") {
                saw_outbound_evt = true;
            }
        }
        assert!(!saw_outbound_evt, "pause 중 outbound 이벤트가 발행되면 안 된다");
        // ── resume ──
        d.paused.store(false, Ordering::Relaxed);
        resume_flush(&d);
        let mut republished = false;
        while let Ok(ev) = rx.try_recv() {
            if ev["name"].as_str() == Some("channel.outbound.slack")
                && ev["payload"]["idempotency_key"].as_str() == Some("o1")
            {
                republished = true;
            }
        }
        assert!(republished, "resume_flush가 동결된 outbound를 재발행해야 한다");
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let st: String = conn
                .query_row("SELECT state FROM inbox WHERE id=?1", [inbox_id], |r| r.get(0))
                .unwrap();
            assert_eq!(st, "injected", "resume 후 보류 inbox가 드레인되어 주입돼야 한다");
        }
        let _ = crate::governance::close_surface(&d, sid, crate::governance::CloseCause::Reap);
    }

    /// C1(가)-2 보강: pause 중엔 sweep의 outbound 타임아웃 시계도 동결된다 — 배달을 얼린 동안
    /// pending을 unknown(terminal)으로 넘기면 resume_flush(pending만 재발행)가 항목을 잃기 때문.
    #[test]
    fn pause_freezes_outbound_timeout_clock() {
        use std::sync::atomic::Ordering;
        let d = tmp_daemon("pause_to");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let a = call(&d, "outbound", json!({"channel":"slack","target":"U1","body":"x","idempotency_key":"o1"}), None);
        let oid = a["result"]["outbound_id"].as_i64().unwrap();
        // created_ts를 타임아웃 창보다 훨씬 과거로 → 정상이라면 sweep이 unknown 전이.
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            conn.execute("UPDATE outbound SET created_ts=?2 WHERE id=?1", params![oid, now() - 100000.0]).unwrap();
        }
        // pause 중 sweep → 타임아웃 동결(pending 유지).
        d.paused.store(true, Ordering::Relaxed);
        sweep_once(&d);
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let oc: String = conn.query_row("SELECT outcome FROM outbound WHERE id=?1", [oid], |r| r.get(0)).unwrap();
            assert_eq!(oc, "pending", "pause 중엔 타임아웃 동결(pending 유지)");
        }
        // resume 후 sweep → 타임아웃 시계 재개 → unknown 전이.
        d.paused.store(false, Ordering::Relaxed);
        sweep_once(&d);
        {
            let g = d.channels.lock().unwrap();
            let conn = g.as_ref().unwrap();
            let oc: String = conn.query_row("SELECT outcome FROM outbound WHERE id=?1", [oid], |r| r.get(0)).unwrap();
            assert_eq!(oc, "unknown", "resume 후엔 타임아웃 시계가 재개되어 unknown");
        }
    }

    // ── C2: feed tier 태깅·승인 미러·interaction 검증 ─────────────────────────────

    fn push_pending_feed(d: &Arc<Daemon>, request_id: &str) {
        d.feed_items.lock().unwrap().push(crate::state::FeedItem {
            request_id: request_id.into(),
            kind: "permission".into(),
            title: "approval".into(),
            body: "body".into(),
            surface_id: None,
            status: "pending".into(),
            decision: None,
            created_at: now(),
            resolved_at: None,
            tier: Some("c".into()),
            publisher_pid: None,
            publisher_pgid: None,
            publisher_surface: None,
            risk_class: None,
            auto_route: false,
            resolver_surface: None,
            resolver_pid: None,
        });
    }

    fn mirror_nonce(d: &Arc<Daemon>, channel: &str, feed_id: &str, target: &str) -> Option<String> {
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        conn.query_row(
            "SELECT approval_nonce FROM outbound WHERE channel=?1 AND approval_feed_id=?2 AND target=?3 AND kind='approval_prompt'",
            params![channel, feed_id, target],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    fn count_approval_prompts(d: &Arc<Daemon>, channel: &str, feed_id: &str) -> i64 {
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM outbound WHERE channel=?1 AND approval_feed_id=?2 AND kind='approval_prompt'",
            params![channel, feed_id],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    }

    fn interaction_params(channel: &str, sender: &str, feed_id: &str, nonce: &str, decision: &str) -> Value {
        json!({"channel": channel, "sender_id": sender,
               "idempotency_key": format!("{channel}:interaction:{feed_id}:{nonce}"),
               "kind": "interaction", "feed_id": feed_id, "nonce": nonce, "decision": decision})
    }

    #[test]
    fn tier_mirrorable_pure() {
        assert!(tier_mirrorable(Some("a")));
        assert!(tier_mirrorable(Some("b")));
        assert!(tier_mirrorable(Some("c")));
        assert!(!tier_mirrorable(Some("d")), "Tier D는 절대 미러 금지");
        assert!(!tier_mirrorable(None), "무태그=D 취급(fail-closed)");
        assert!(!tier_mirrorable(Some("x")), "미지 tier도 fail-closed");
    }

    #[test]
    fn schema_version_is_3() {
        let d = tmp_daemon("schema3");
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let v: String = conn
            .query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "3", "OPP-21 v3(원격승인 상한·쿨다운)");
        // approval_nonce_used 컬럼 존재(v2 마이그레이션 확인).
        let has: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('outbound') WHERE name='approval_nonce_used'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has, 1, "approval_nonce_used 컬럼이 있어야 한다");
        // v3 신규 테이블 존재(OPP-21 마이그레이션 확인).
        for t in ["approval_attempts", "remote_approve_daily"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "v3 테이블 {t} 존재해야");
        }
    }

    #[test]
    fn mirror_blocked_when_tier_d_or_untagged() {
        let d = tmp_daemon("mirror_faild");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None); // 게이트 ON
        // tier=d → 미러 금지.
        mirror_approval(&d, "feedD", "t", "b", Some("d"));
        assert_eq!(count_approval_prompts(&d, "slack", "feedD"), 0, "Tier D는 미러되면 안 된다");
        // 무태그(None) → 미러 금지(fail-closed).
        mirror_approval(&d, "feedNone", "t", "b", None);
        assert_eq!(count_approval_prompts(&d, "slack", "feedNone"), 0, "무태그는 미러되면 안 된다");
    }

    #[test]
    fn mirror_blocked_when_gate_off() {
        let d = tmp_daemon("mirror_gateoff");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // 게이트 OFF(기본) — tier=c여도 미러 금지.
        mirror_approval(&d, "feedC", "t", "b", Some("c"));
        assert_eq!(count_approval_prompts(&d, "slack", "feedC"), 0, "게이트 OFF면 미러 금지");
        // 게이트 ON 후엔 미러됨.
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        mirror_approval(&d, "feedC", "t", "b", Some("c"));
        assert_eq!(count_approval_prompts(&d, "slack", "feedC"), 1, "게이트 ON·tier≤C면 미러 1건");
    }

    #[test]
    fn mirror_idempotent_no_duplicate_button() {
        let d = tmp_daemon("mirror_idem");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        mirror_approval(&d, "feedX", "t", "b", Some("c"));
        // 재호출(aging 모사) → 신규 outbound 발행 없음(중복 버튼 금지·O9).
        mirror_approval(&d, "feedX", "t", "b", Some("c"));
        assert_eq!(count_approval_prompts(&d, "slack", "feedX"), 1, "aging 재미러는 버튼 1건 유지");
    }

    #[test]
    fn status_reports_remote_approve() {
        let d = tmp_daemon("status_ra");
        seed_registered(&d, "slack", "t");
        let s0 = call(&d, "status", json!({}), None);
        assert_eq!(s0["result"]["remote_approve"]["active"], json!(false), "기본 OFF");
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        let s1 = call(&d, "status", json!({}), None);
        assert_eq!(s1["result"]["remote_approve"]["active"], json!(true), "opt-in 후 ON");
        // --off(duration_secs=0) → 다시 OFF.
        call(&d, "allow-remote-approve", json!({"duration_secs": 0}), None);
        let s2 = call(&d, "status", json!({}), None);
        assert_eq!(s2["result"]["remote_approve"]["active"], json!(false), "--off 후 OFF");
    }

    #[test]
    fn interaction_valid_button_resolves_feed() {
        let d = tmp_daemon("intr_ok");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").expect("nonce minted");
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("approval_resolved"), "{r}");
        assert_eq!(r["result"]["decision"], json!("allow"));
        // feed가 resolved.
        let resolved = d
            .feed_items
            .lock()
            .unwrap()
            .iter()
            .any(|i| i.request_id == "feed1" && i.status == "resolved" && i.decision.as_deref() == Some("allow"));
        assert!(resolved, "interaction이 feed를 resolved로 해소해야 한다");
    }

    #[test]
    fn interaction_replay_rejected_nonce_burned() {
        let d = tmp_daemon("intr_replay");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        let ok = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(ok["result"]["action"], json!("approval_resolved"));
        // 재생(같은 nonce 재사용) → 소각됨 → denied(nonce_used).
        push_pending_feed(&d, "feed1b"); // (feed는 이미 resolved라 상관없이) nonce가 먼저 막는다
        let replay = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(replay["result"]["action"], json!("interaction_denied"), "{replay}");
        assert_eq!(replay["result"]["reason"], json!("nonce_used"), "재생은 nonce_used로 거부");
    }

    #[test]
    fn interaction_forged_nonce_rejected() {
        let d = tmp_daemon("intr_forge");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", "deadbeefforged", "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("nonce_invalid"), "위조 nonce는 nonce_invalid");
    }

    #[test]
    fn interaction_non_owner_rejected() {
        let d = tmp_daemon("intr_nonowner");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        // 비-allowlist sender가 유효 nonce로 시도 → not_owner.
        let r = call(&d, "inbound", interaction_params("slack", "U_evil", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("not_owner"), "비owner는 not_owner");
    }

    #[test]
    fn interaction_gate_off_rejected() {
        let d = tmp_daemon("intr_gateoff");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        // 게이트 ON 상태로 미러 발행해 nonce 확보.
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        // 게이트 닫기(--off) → 유효 nonce·owner여도 승인 처리 금지.
        call(&d, "allow-remote-approve", json!({"duration_secs": 0}), None);
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("remote_approve_off"), "게이트 OFF면 승인 처리 금지");
    }

    #[test]
    fn interaction_owner_mismatch_rejected() {
        // 다른 owner용으로 발행된 nonce를 또 다른 allowlist owner가 도용 → owner_mismatch.
        let d = tmp_daemon("intr_ownermis");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U2"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        // U1용 nonce를 U2가 사용 시도.
        let nonce_u1 = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        let r = call(&d, "inbound", interaction_params("slack", "U2", "feed1", &nonce_u1, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("owner_mismatch"), "타 owner nonce 도용은 owner_mismatch");
    }

    #[test]
    fn interaction_unknown_feed_rejected() {
        // 유효 nonce·owner·게이트 ON이지만 feed_id가 pending 목록에 없음(미존재/미지) → feed_not_pending.
        let d = tmp_daemon("intr_unknownfeed");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        // feed를 pending으로 push하지 않은 채 미러만 발행(nonce 확보) → feed는 미존재.
        mirror_approval(&d, "ghostfeed", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "ghostfeed", "U1").unwrap();
        let r = call(&d, "inbound", interaction_params("slack", "U1", "ghostfeed", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("feed_not_pending"), "미지 feed_id는 feed_not_pending");
    }

    #[test]
    fn interaction_expired_rejected() {
        // opt-in 기간 만료 후엔 유효 nonce·owner여도 승인 처리 금지(remote_approve_off).
        let d = tmp_daemon("intr_expired");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        // 자연 만료 모사: 만료 ts를 과거로 민다(remote_approve_active = until > now → false).
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            let _ = meta_set(conn, "allow_remote_approve_until", &(now() - 10.0).to_string());
        }
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("remote_approve_off"), "만료 후는 remote_approve_off");
    }

    #[test]
    fn mirror_blocked_after_expiry() {
        // opt-in 만료 후 발행되는 feed는 미러되지 않는다(미러 게이트가 만료를 재확인).
        let d = tmp_daemon("mirror_expired");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        {
            let mut g = d.channels.lock().unwrap();
            let conn = g.as_mut().unwrap();
            let _ = meta_set(conn, "allow_remote_approve_until", &(now() - 10.0).to_string());
        }
        mirror_approval(&d, "feedLate", "t", "b", Some("c"));
        assert_eq!(count_approval_prompts(&d, "slack", "feedLate"), 0, "만료 후엔 미러 금지");
    }

    // ── OPP-21 §5 자기공격 변이 테스트(V4·V6·V7 신규 · V2 누락분 보강) ──────────────

    fn seed_daily_allow(d: &Arc<Daemon>, count: i64) {
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        let day = local_date(now());
        conn.execute(
            "INSERT INTO remote_approve_daily(day, allow_count, updated_ts) VALUES(?1,?2,?3)
             ON CONFLICT(day) DO UPDATE SET allow_count=?2, updated_ts=?3",
            params![day, count, now()],
        )
        .unwrap();
    }

    fn read_daily(d: &Arc<Daemon>) -> u64 {
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        daily_allow_count(conn, &local_date(now())).unwrap()
    }

    fn nonce_used_flag(d: &Arc<Daemon>, channel: &str, nonce: &str) -> i64 {
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        conn.query_row(
            "SELECT approval_nonce_used FROM outbound WHERE channel=?1 AND approval_nonce=?2",
            params![channel, nonce],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    }

    fn feed_status(d: &Arc<Daemon>, feed_id: &str) -> Option<String> {
        d.feed_items
            .lock()
            .unwrap()
            .iter()
            .find(|i| i.request_id == feed_id)
            .map(|i| i.status.clone())
    }

    // ── V6: redact 필터(토큰·개인경로 스크럽) ──
    #[test]
    fn v6_redact_scrubs_tokens_and_paths_preserves_plain() {
        // 토큰·경로는 스크럽, 일반 단어는 보존.
        // secret-scan(공개 발행 fail-closed) 통과: 시크릿 형상을 조각으로 조립 —
        // 런타임 값은 동일(redact 검증 불변), 소스엔 연속 시크릿 패턴 미존재.
        let sf = |a: &str, b: &str| format!("{a}{b}");
        let home = sf("/Users/", "cys");
        let slack = sf("xoxb-", "123456789-abcdefghij");
        let (r, hit) = redact(&format!("token {slack} path {home}/secret/key.txt done"));
        assert!(hit, "토큰/경로 있으면 redact 발생");
        assert!(!r.contains(&sf("xoxb-", "123456789")), "Slack 토큰 스크럽: {r}");
        assert!(!r.contains(&home), "개인경로 스크럽: {r}");
        assert!(r.contains("[redacted]"), "치환 마커 존재: {r}");
        assert!(r.contains("token") && r.contains("path") && r.contains("done"), "일반 단어 보존: {r}");
        // 다양한 시크릿 형상.
        assert!(redact(&sf("sk-", "abcdefghijklmnop1234567")).1, "OpenAI sk- 스크럽");
        assert!(redact(&sf("ghp_", "ABCDEFGHIJKLMNOPQRSTUVWXYZ012345")).1, "GitHub 토큰 스크럽");
        assert!(redact(&sf("AKIA", "IOSFODNN7EXAMPLE")).1, "AWS access key 스크럽");
        assert!(redact("deadbeefdeadbeefdeadbeefdeadbeef01").1, "장문 hex 스크럽");
        // 짧은/평범한 문자열·한국어는 보존(오탐 방지).
        let (p, hitp) = redact("일반 승인 요청 배포 확인 abc123");
        assert!(!hitp, "평범한 문자열은 redact 없음");
        assert_eq!(p, "일반 승인 요청 배포 확인 abc123");
    }

    #[test]
    fn v6_mirror_body_redacts_and_points_local() {
        // 카드 조립 경로가 redact를 경유하는지(V6 배선).
        let sf = |a: &str, b: &str| format!("{a}{b}");
        let home = sf("/Users/", "cys");
        let tok = sf("xoxb-", "999888777-secrettoken");
        let body = mirror_body(&format!("배포 {tok}"), &format!("경로 {home}/.env 유출 위험"), "feedZ", now());
        assert!(!body.contains(&sf("xoxb-", "999888777")), "카드에 토큰 유출 금지: {body}");
        assert!(!body.contains(&home), "카드에 개인경로 유출 금지: {body}");
        assert!(body.contains("[redacted]"), "가림 마커: {body}");
        assert!(body.contains("민감정보 가림"), "원문=로컬 포인터 명시: {body}");
        assert!(body.contains("feed:feedZ"), "feed 포인터 유지: {body}");
        // 민감정보 없으면 note 미부착(외과적).
        let clean = mirror_body("일반 배포 승인", "스테이징 반영", "feedC", now());
        assert!(!clean.contains("민감정보 가림"), "클린 본문엔 가림 note 없음: {clean}");
    }

    // ── V7: 일일 원격 allow 상한 ──
    #[test]
    fn v7_daily_cap_21st_allow_rejected_pending_preserved() {
        let d = tmp_daemon("v7_cap");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        // 오늘 이미 상한(20) 소진 → 21건째 allow는 거부.
        seed_daily_allow(&d, REMOTE_APPROVE_DAILY_CAP as i64);
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("daily_cap"), "상한 초과는 daily_cap");
        // 소각 前 거부이므로 nonce 미소각·feed pending 유지(로컬 처리 가능).
        assert_eq!(nonce_used_flag(&d, "slack", &nonce), 0, "상한 거부는 nonce 미소각");
        assert_eq!(feed_status(&d, "feed1").as_deref(), Some("pending"), "상한 거부는 feed pending 유지");
    }

    #[test]
    fn v7_under_cap_allow_succeeds_and_increments() {
        let d = tmp_daemon("v7_under");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        seed_daily_allow(&d, (REMOTE_APPROVE_DAILY_CAP - 1) as i64); // 19 → 20건째는 통과.
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("approval_resolved"), "{r}");
        assert_eq!(read_daily(&d), REMOTE_APPROVE_DAILY_CAP, "성공 allow는 상한 카운터 +1(19→20)");
    }

    // ── CEO A6789 row 9: a daily counter that cannot be read or written refuses the approval ──
    fn approve_with_broken_counter(name: &str, break_it: &str) -> (Arc<Daemon>, String, Value) {
        let d = tmp_daemon(name);
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        seed_daily_allow(&d, 1);
        d.channels.lock().unwrap().as_ref().unwrap().execute_batch(break_it).unwrap();
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "allow"), own_pid());
        (d, nonce, r)
    }

    #[test]
    fn r9_unreadable_daily_counter_refuses() {
        let (d, nonce, r) = approve_with_broken_counter("r9_read", "UPDATE remote_approve_daily SET allow_count='broken';");
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("daily_cap_unreadable"), "{r}");
        assert_eq!(nonce_used_flag(&d, "slack", &nonce), 0);
        assert_eq!(feed_status(&d, "feed1").as_deref(), Some("pending"));
    }

    #[test]
    fn r9_unwritable_daily_counter_refuses() {
        let (d, nonce, r) = approve_with_broken_counter(
            "r9_write",
            "CREATE TRIGGER no_i BEFORE INSERT ON remote_approve_daily BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        );
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("daily_cap_unwritable"), "{r}");
        assert_eq!(nonce_used_flag(&d, "slack", &nonce), 0);
        assert_eq!(feed_status(&d, "feed1").as_deref(), Some("pending"));
    }

    // codex rv-033711: a write that is skipped without an SQL error is not a write either
    fn skip_writes(d: &Arc<Daemon>, table: &str) {
        d.channels.lock().unwrap().as_ref().unwrap().execute("UPDATE channels SET scoped_pid=NULL, scoped_pgid=NULL", []).unwrap();
        let g = d.channels.lock().unwrap();
        for op in ["INSERT", "UPDATE"] {
            g.as_ref()
                .unwrap()
                .execute_batch(&format!("CREATE TRIGGER skip_{op}_{table} BEFORE {op} ON {table} BEGIN SELECT RAISE(IGNORE); END;"))
                .unwrap();
        }
    }

    #[test]
    fn r8_stop_lockdown_off_skipped_without_an_error_are_not_reported_done() {
        for (tag, table, method, params) in [
            ("r8s_stop", "channels", "stop", json!({"channel": "slack"})),
            ("r8s_lock", "channels", "lockdown", json!({})),
            ("r8s_flag", "meta", "lockdown", json!({})),
            ("r8s_off", "meta", "allow-remote-approve", json!({"duration_secs": 0})),
        ] {
            let d = tmp_daemon(tag);
            seed_registered(&d, "slack", "tok");
            if method == "allow-remote-approve" {
                call(&d, method, json!({"duration_secs": 600}), None);
            }
            skip_writes(&d, table);
            let r = call(&d, method, params, None);
            assert_eq!(r["error"]["code"], json!("db_error"), "{tag}: {r}");
        }
    }

    #[test]
    fn r9_a_skipped_reservation_refuses() {
        let (d, nonce, r) = approve_with_broken_counter(
            "r9_skip",
            "CREATE TRIGGER sk BEFORE INSERT ON remote_approve_daily BEGIN SELECT RAISE(IGNORE); END;",
        );
        assert_eq!(r["result"]["reason"], json!("daily_cap_unwritable"), "{r}");
        assert_eq!(nonce_used_flag(&d, "slack", &nonce), 0);
        assert_eq!(feed_status(&d, "feed1").as_deref(), Some("pending"));
    }

    #[test]
    fn r9_a_negative_counter_refuses() {
        let (d, nonce, r) = approve_with_broken_counter(
            "r9_neg",
            "UPDATE remote_approve_daily SET allow_count=-1;",
        );
        assert_eq!(r["result"]["reason"], json!("daily_cap_unreadable"), "{r}");
        assert_eq!(nonce_used_flag(&d, "slack", &nonce), 0);
        assert_eq!(feed_status(&d, "feed1").as_deref(), Some("pending"));
    }

    // ── CEO A6789 row 8 (B-142): an "off" that was not written is not reported as done ──
    fn refuse_writes(d: &Arc<Daemon>, table: &str) {
        // seed_registered records this test run as the bridge: unbind it, or stop/lockdown kill the run itself.
        d.channels.lock().unwrap().as_ref().unwrap().execute("UPDATE channels SET scoped_pid=NULL, scoped_pgid=NULL", []).unwrap();
        let g = d.channels.lock().unwrap();
        for op in ["INSERT", "UPDATE"] {
            g.as_ref()
                .unwrap()
                .execute_batch(&format!("CREATE TRIGGER no_{op}_{table} BEFORE {op} ON {table} BEGIN SELECT RAISE(ABORT, 'refused'); END;"))
                .unwrap();
        }
    }

    #[test]
    fn r8_stop_that_is_not_written_is_not_reported_stopped() {
        let d = tmp_daemon("r8_stop");
        seed_registered(&d, "slack", "t");
        refuse_writes(&d, "channels");
        let r = call(&d, "stop", json!({"channel": "slack"}), None);
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["error"]["code"], json!("db_error"), "{r}");
    }

    #[test]
    fn r8_lockdown_that_is_not_written_is_not_reported_locked() {
        for table in ["channels", "meta"] {
            let d = tmp_daemon(&format!("r8_lock_{table}"));
            seed_registered(&d, "slack", "t");
            refuse_writes(&d, table);
            let r = call(&d, "lockdown", json!({}), None);
            assert_eq!(r["ok"], json!(false), "{table}: {r}");
            assert_eq!(r["error"]["code"], json!("db_error"), "{table}: {r}");
        }
    }

    #[test]
    fn r8_remote_approve_off_that_is_not_written_is_not_reported_off() {
        let d = tmp_daemon("r8_off");
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        refuse_writes(&d, "meta");
        let r = call(&d, "allow-remote-approve", json!({"duration_secs": 0}), None);
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["error"]["code"], json!("db_error"), "{r}");
    }

    #[test]
    fn v7_cap_counts_allow_not_deny() {
        // 상한 소진 상태여도 deny 해소는 허용(안전측)·카운터 불변.
        let d = tmp_daemon("v7_deny");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        seed_daily_allow(&d, REMOTE_APPROVE_DAILY_CAP as i64); // 상한 도달.
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &nonce, "deny"), own_pid());
        assert_eq!(r["result"]["action"], json!("approval_resolved"), "deny는 상한과 무관 해소: {r}");
        assert_eq!(r["result"]["decision"], json!("deny"));
        assert_eq!(read_daily(&d), REMOTE_APPROVE_DAILY_CAP, "deny 해소는 allow 카운터 불변");
    }

    // ── V4: 연속 실패 sender 쿨다운 ──
    #[test]
    fn v4_sender_cooldown_after_consecutive_fails() {
        let d = tmp_daemon("v4_cool");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U2"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        // U1이 위조 nonce로 임계(5)회 연속 실패 → 브루트.
        for i in 0..SENDER_COOLDOWN_FAIL_THRESHOLD {
            let bogus = format!("forged{i}");
            let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &bogus, "allow"), own_pid());
            assert_eq!(r["result"]["reason"], json!("nonce_invalid"), "브루트 {i}회차는 nonce_invalid: {r}");
        }
        // 6번째: 유효 nonce여도 쿨다운으로 거부(가장 앞선 게이트).
        let good = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &good, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("sender_cooldown"), "임계 초과 sender는 쿨다운");
        // feed 미해소(쿨다운이 유효 승인도 막음).
        assert_eq!(feed_status(&d, "feed1").as_deref(), Some("pending"), "쿨다운 중 feed pending 유지");
        // 다른 sender(U2)는 영향 없음(per-sender 쿨다운).
        let r2 = call(&d, "inbound", interaction_params("slack", "U2", "feed1", "forgedX", "allow"), own_pid());
        assert_eq!(r2["result"]["reason"], json!("nonce_invalid"), "U2는 쿨다운 무관(신선): {r2}");
    }

    #[test]
    fn v4_success_resets_consecutive_fails() {
        let d = tmp_daemon("v4_reset");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        // 임계 미만(4)회 실패.
        for i in 0..(SENDER_COOLDOWN_FAIL_THRESHOLD - 1) {
            let bogus = format!("forged{i}");
            call(&d, "inbound", interaction_params("slack", "U1", "feed1", &bogus, "allow"), own_pid());
        }
        // 유효 승인 성공 → 카운터 리셋.
        let good = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        let ok = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &good, "allow"), own_pid());
        assert_eq!(ok["result"]["action"], json!("approval_resolved"), "{ok}");
        // 리셋 후: 다시 임계-1회 실패해도 쿨다운 미발동(리셋 안 됐다면 4+1=5로 이미 쿨다운).
        for i in 0..(SENDER_COOLDOWN_FAIL_THRESHOLD - 1) {
            let bogus = format!("post{i}");
            let r = call(&d, "inbound", interaction_params("slack", "U1", "feed1", &bogus, "allow"), own_pid());
            assert_eq!(r["result"]["reason"], json!("nonce_invalid"), "리셋 후 {i}회차는 nonce_invalid(쿨다운 아님): {r}");
        }
    }

    // ── V2 보강: nonce_feed_mismatch(기존 owner_mismatch만 명명돼 누락분 박제) ──
    #[test]
    fn v2_nonce_feed_mismatch_rejected() {
        let d = tmp_daemon("v2_feedmis");
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        call(&d, "allow-remote-approve", json!({"duration_secs": 3600}), None);
        push_pending_feed(&d, "feed1");
        mirror_approval(&d, "feed1", "t", "b", Some("c"));
        let nonce = mirror_nonce(&d, "slack", "feed1", "U1").unwrap();
        // feed1에 결박된 nonce를 다른 feed_id로 제시(재생/오결박) → nonce_feed_mismatch.
        let r = call(&d, "inbound", interaction_params("slack", "U1", "feedOTHER", &nonce, "allow"), own_pid());
        assert_eq!(r["result"]["action"], json!("interaction_denied"), "{r}");
        assert_eq!(r["result"]["reason"], json!("nonce_feed_mismatch"), "타 feed 결박 nonce는 mismatch");
    }

    // ═══════════ ★(0.14.42 · 설계 H3) 채널 inbox → master: 하드축 보류 · 기록 선행 · 재배달 기본 0 · 지연 표기 ═══════════

    #[cfg(unix)]
    fn h3_rig(tag: &str) -> (Arc<Daemon>, Arc<crate::state::Surface>) {
        let d = tmp_daemon(tag);
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let m = h3_master(&d);
        (d, m)
    }

    /// 에코 없는 master 좌석(주입 본문이 화면을 더럽히지 않게) — claude 마커 · 유휴 composer.
    #[cfg(unix)]
    fn h3_master(d: &Arc<Daemon>) -> Arc<crate::state::Surface> {
        let m = d
            .create_surface(None, Some("stty -echo; exec sleep 30".into()), None, Some("master".into()), 24, 80)
            .expect("master");
        d.roles.lock().unwrap().insert("master".into(), m.id);
        *m.agent_meta.lock().unwrap() = Some(("claude".into(), "/usr/local/bin/claude".into()));
        std::thread::sleep(std::time::Duration::from_millis(400));
        crate::governance::h_paint(&m, crate::governance::H_IDLE_SCREEN);
        m
    }

    /// A non-master claude seat with the same echo-free idle composer as `h3_master` (role `role`).
    #[cfg(unix)]
    fn h3_seat(d: &Arc<Daemon>, role: &str) -> Arc<crate::state::Surface> {
        let w = d
            .create_surface(None, Some("stty -echo; exec sleep 30".into()), None, Some(role.into()), 24, 80)
            .expect("seat");
        d.roles.lock().unwrap().insert(role.into(), w.id);
        *w.agent_meta.lock().unwrap() = Some(("claude".into(), "/usr/local/bin/claude".into()));
        std::thread::sleep(std::time::Duration::from_millis(400));
        crate::governance::h_paint(&w, crate::governance::H_IDLE_SCREEN);
        w
    }

    #[cfg(unix)]
    fn h3_state(d: &Arc<Daemon>, id: i64) -> String {
        let g = d.channels.lock().unwrap();
        g.as_ref()
            .unwrap()
            .query_row("SELECT state FROM inbox WHERE id=?1", [id], |r| r.get(0))
            .unwrap()
    }

    #[cfg(unix)]
    fn h3_queued_reason(d: &Arc<Daemon>, id: i64) -> Option<String> {
        d.bus
            .tail(200)
            .into_iter()
            .find(|ev| ev["name"] == "channel.message.queued" && ev["payload"]["inbox_id"] == json!(id))
            .and_then(|ev| ev["payload"]["hold_reason"].as_str().map(str::to_string))
    }

    #[cfg(unix)]
    fn h3_seed(d: &Arc<Daemon>, text: &str, created_ts: f64) -> i64 {
        let g = d.channels.lock().unwrap();
        let conn = g.as_ref().unwrap();
        conn.execute(
            "INSERT INTO inbox(channel, sender_id, text, state, created_ts) VALUES('slack','U1',?1,'new',?2)",
            params![text, created_ts],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[cfg(unix)]
    fn h3_done(m: &Arc<crate::state::Surface>) {
        let _ = m.child.lock().unwrap().kill();
    }

    /// ★(R1-F4) master 좌석 writer 가 한 Inject arm 에서 막혔다(에이전트가 stdin 을 읽지 않음 — `active` 가 내려오지 않는다) —
    /// 배달 루프는 `Paced`(500ms 후속 재무장 → 종료 조건 없는 2Hz 루프)가 아니라 `WriterBusy` 로 멈춰 15s sweep 에 넘긴다.
    /// 음성 대조: 방금 시작한 정상 arm 은 종전대로 `Paced`. RED(HEAD 1b614e47): 막힌 writer 에서도 Paced.
    #[cfg(unix)]
    #[test]
    fn h3_stuck_master_writer_does_not_rearm_paced_followup() {
        let (d, m) = h3_rig("h3-stuck");
        let id = h3_seed(&d, "막힌 writer 뒤의 행", now());
        m.inject_track.begin();
        m.inject_track.backdate_begin(std::time::Duration::from_secs(CHANNEL_WRITER_STUCK_SECS + 20));
        let hold = {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox_with(&d, g.as_mut().unwrap()).hold
        };
        assert!(hold == Some(InboxHold::WriterBusy), "막힌 writer 를 간격(Paced)으로 봤다 — 후속 루프가 무기한 재무장된다");
        assert_eq!(h3_state(&d, id), "new", "행은 new 로 남아야 한다(유실 0)");
        m.inject_track.backdate_begin(std::time::Duration::from_millis(10));
        let hold = {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox_with(&d, g.as_mut().unwrap()).hold
        };
        assert!(hold == Some(InboxHold::Paced), "정상 arm 의 간격을 잃었다");
        m.inject_track.end();
        h3_done(&m);
    }

    /// ★(R4-04) 후속 루프·sweep 본문은 블로킹 풀에서 돈다(소스 핀 — async 워커에서 std 뮤텍스·SQLite 를 잡지 않는다).
    #[test]
    fn channel_followup_and_sweep_run_on_blocking_pool() {
        let src = include_str!("channels.rs");
        let f = src.find("fn schedule_paced_followup(").expect("후속 루프 소실");
        let body = &src[f..f + src[f..].find("\n}\n").expect("끝")];
        assert!(body.contains("tokio::task::spawn_blocking"), "후속 루프 본문이 async 워커에서 돈다");
        let w = src.find("pub fn spawn_channel_sweep(").expect("sweep 소실");
        let body = &src[w..w + src[w..].find("\n}\n").expect("끝")];
        assert!(body.contains("spawn_blocking(move || sweep_once("), "sweep 본문이 async 워커에서 돈다");
    }

    /// ★(리뷰 F1-H3-batch-flush-stale-verdict) 간격(루프당 1행 · 앞 Inject + [`CHANNEL_ROW_GAP_MS`])을 지키며 배달
    /// 루프를 돌아 `want` 행이 나갈 때까지 기다린다(상한 20s) — 나간 순서를 돌려준다. 동기 검체라 후속 루프 예약은
    /// 없고(런타임 밖) 여기서 루프를 다시 부른다. 루프당 1행 상한을 매번 단언한다.
    #[cfg(unix)]
    fn h3_drain(d: &Arc<Daemon>, want: usize) -> Vec<i64> {
        let mut got = Vec::new();
        let t0 = std::time::Instant::now();
        while got.len() < want && t0.elapsed() < std::time::Duration::from_secs(20) {
            let r = {
                let mut g = d.channels.lock().unwrap();
                deliver_new_inbox_with(d, g.as_mut().unwrap())
            };
            assert!(r.delivered.len() <= 1, "루프당 1행 상한 위반: {:?}", r.delivered);
            got.extend(r.delivered);
            if got.len() < want {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        got
    }

    /// [H3] master 좌석에 모달·화면 초안·사람 입력(30s 안)이 양성 관측되면 inbox 행을 new 로 두고 주입하지 않는다
    /// (행 = 영속 보류 버퍼 · 15s sweep 재시도). 인바운드 즉시 시도의 `channel.message.queued` 에 hold_reason 가산.
    /// RED(HEAD): 즉시 injected.
    #[cfg(unix)]
    #[test]
    fn h3_modal_draft_human_master_holds_row_new() {
        let (d, m) = h3_rig("h3-hold");
        let cases: [(&str, &str); 3] = [
            ("modal", cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT),
            ("draft", crate::governance::H_DRAFT_SCREEN),
            ("human", crate::governance::H_IDLE_SCREEN),
        ];
        for (i, (reason, screen)) in cases.iter().enumerate() {
            crate::governance::h_paint(&m, screen);
            *m.last_human_input.lock().unwrap() = (*reason == "human")
                .then(|| std::time::Instant::now() - std::time::Duration::from_secs(10));
            let r = call(&d, "inbound", inbound_params("slack", "U1", &format!("slack:h{i}"), "지시", "user"), own_pid());
            assert_eq!(r["result"]["action"], json!("queued"), "{reason}: 하드축 좌석에 즉시 주입했다: {r}");
            let id = r["result"]["inbox_id"].as_i64().unwrap();
            assert_eq!(h3_state(&d, id), "new", "{reason}: 행이 new 가 아니다");
            assert_eq!(h3_queued_reason(&d, id).as_deref(), Some(*reason), "{reason}: hold_reason");
        }
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 0, "보류인데 주입(원장)이 있었다");
        h3_done(&m);
    }

    /// [H3 ⓑ] 셸 단독 master(양성 부재 증거 — SEAT Empty)는 보류한다. SEAT Unknown(Windows 미도달)은 종전 즉시 주입.
    #[cfg(unix)]
    #[test]
    fn h3_shell_only_master_holds() {
        let (d, m, out) = h3_recording_rig("h3-shell");
        m.seat_cache.store(crate::governance::SeatState::Empty.as_u8(), std::sync::atomic::Ordering::Relaxed);
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:s1", "h3row0. 셸에 치면 안 됨", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("queued"), "셸 단독 master 에 주입했다: {r}");
        let id = r["result"]["inbox_id"].as_i64().unwrap();
        assert_eq!(h3_queued_reason(&d, id).as_deref(), Some("shell"));
        m.seat_cache.store(crate::governance::SeatState::Unknown.as_u8(), std::sync::atomic::Ordering::Relaxed);
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:s2", "h3row1. Unknown 은 종전", "user"), own_pid());
        let id2 = r["result"]["inbox_id"].as_i64().unwrap();
        assert_eq!(h3_state(&d, id), "injected", "Unknown 좌석은 보류 근거가 아니다 — FIFO 앞 행이 이 시도에서 나갔다: {r}");
        // ★(리뷰 F1-H3) 루프당 1행 — 새 행은 앞 행 Inject + 간격 뒤 새 판정으로 나간다(paced).
        assert_eq!(r["result"]["action"], json!("queued"), "한 루프가 두 행을 쏟았다: {r}");
        assert_eq!(h3_queued_reason(&d, id2).as_deref(), Some("paced"));
        assert_eq!(h3_drain(&d, 1), vec![id2], "간격 뒤 종전 즉시 주입");
        assert_eq!(h3_typed(&m, &out, 2), vec![0, 1], "각 1회 · 순서대로");
        assert!(crate::governance::h_ledger_count(&d, "channel") >= 2, "every typed row was recorded first");
        h3_done(&m);
    }

    /// [H3 steer 핀] busy(작업 중) master 에는 종전대로 즉시 주입한다(원격 steer · C0 p95<10s). 전후 GREEN.
    #[cfg(unix)]
    #[test]
    fn h3_busy_master_injects_immediately() {
        let (d, m) = h3_rig("h3-busy");
        crate::governance::h_paint(&m, "✻ Working… (esc to interrupt)\n────────────────────\n❯ ");
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:b1", "steer", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("delivered"), "busy master 즉시 주입(steer): {r}");
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 1);
        h3_done(&m);
    }

    /// A master seat that records the bytes its PTY receives ([`h3_typed`] reads them), painted idle.
    #[cfg(unix)]
    fn h3_recording_rig(tag: &str) -> (Arc<Daemon>, Arc<crate::state::Surface>, std::path::PathBuf) {
        let d = tmp_daemon(tag);
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let dir = d.socket_path.parent().unwrap().to_path_buf();
        let (m, out) = crate::agent_queue_tests::d9_role_recorder(&d, &dir, tag, "master");
        crate::governance::h_paint(&m, crate::governance::H_IDLE_SCREEN);
        (d, m, out)
    }

    /// The `h3row<n>.` bodies on the master's wire, in the order typed (waits for the writer and for `want` of them,
    /// then 300 ms for anything more). Rows 0, 1, 2 typed once each, in order = `[0, 1, 2]`.
    #[cfg(unix)]
    fn h3_typed(m: &Arc<crate::state::Surface>, out: &std::path::Path, want: usize) -> Vec<usize> {
        let rows = || {
            let bytes = std::fs::read(out).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            text.split("h3row").skip(1).filter_map(|t| t.split('.').next()?.parse().ok()).collect::<Vec<usize>>()
        };
        crate::agent_queue_tests::wait_until("h3: the typed rows reach the recorder", || {
            m.write_tx.gate().pending() == 0 && rows().len() >= want
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        rows()
    }

    /// [H3] 보류된 3행은 축이 풀리면 id 순서대로 각 1회 주입된다(FIFO 보존 · 중복 0).
    /// "Once" is read from the bytes the master receives, not counted in the delivery ledger: the ledger record is written
    /// BEFORE the last pacing check, so an attempt that check refuses (the previous row's write ended between the loop's
    /// two looks at the writer) leaves a record and types nothing - a macOS runner counted 4 records for these 3 rows.
    #[cfg(unix)]
    #[test]
    fn h3_held_rows_flush_in_order_after_clear() {
        let (d, m, out) = h3_recording_rig("h3-flush");
        crate::governance::h_paint(&m, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        let mut ids = Vec::new();
        for i in 0..3 {
            let r = call(&d, "inbound", inbound_params("slack", "U1", &format!("slack:f{i}"), &format!("h3row{i}."), "user"), own_pid());
            ids.push(r["result"]["inbox_id"].as_i64().unwrap());
        }
        assert!(ids.iter().all(|id| h3_state(&d, *id) == "new"), "모달 중 보류");
        crate::governance::h_paint(&m, crate::governance::H_IDLE_SCREEN);
        let delivered = h3_drain(&d, 3);
        assert_eq!(delivered, ids, "id 순서대로 배달");
        assert_eq!(h3_typed(&m, &out, 3), vec![0, 1, 2], "각 1회 · 순서대로");
        {
            let mut g = d.channels.lock().unwrap();
            assert!(deliver_new_inbox(&d, g.as_mut().unwrap()).is_empty(), "재주입이 있었다");
        }
        assert_eq!(h3_typed(&m, &out, 3), vec![0, 1, 2]);
        assert!(crate::governance::h_ledger_count(&d, "channel") >= 3, "every typed row was recorded first");
        h3_done(&m);
    }

    /// Control for [`h3_typed`]: a row that really is typed twice (put back to `new` after its delivery, as a lost state
    /// record would leave it) shows twice, so the flush cell's `[0, 1, 2]` cannot pass over a double typing.
    #[cfg(unix)]
    #[test]
    fn h3_typed_check_sees_a_row_typed_twice() {
        let (d, m, out) = h3_recording_rig("h3-twice");
        let id = h3_seed(&d, "h3row0.", now());
        assert_eq!(h3_drain(&d, 1), vec![id]);
        assert_eq!(h3_typed(&m, &out, 1), vec![0]);
        {
            let g = d.channels.lock().unwrap();
            g.as_ref().unwrap().execute("UPDATE inbox SET state='new', injected_ts=NULL WHERE id=?1", [id]).unwrap();
        }
        assert_eq!(h3_drain(&d, 1), vec![id]);
        assert_eq!(h3_typed(&m, &out, 2), vec![0, 0]);
        h3_done(&m);
    }

    /// ★(리뷰 F1-H3-batch-flush-stale-verdict · S41 HG1) 보류됐던 행을 한 루프에서 한꺼번에 쏟지 않는다 — 한 배달
    /// 루프는 **1행**만 주입하고, 다음 행은 앞 행의 붙여넣기~CR 과 간격이 지난 뒤 **새 판정**으로 나간다. 그래서 앞 행이
    /// 띄운 권한·질문 창(플러시 도중 창 발생)은 뒤 행의 판정이 본다 — 뒤 행의 붙여넣기·CR 이 그 창에 떨어지지 않는다
    /// (종전 83d67185: 판정은 1번 행 쓰기 전 µs 간격 · k번째 행의 판정→CR 이 k×(붙여넣기+500ms)).
    /// RED(HEAD): 첫 루프가 3행을 모두 주입.
    #[cfg(unix)]
    #[test]
    fn h3_flush_rejudges_each_row_after_own_paste_settles() {
        let (d, m, out) = h3_recording_rig("h3-pace");
        crate::governance::h_paint(&m, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        let mut ids = Vec::new();
        for i in 0..3 {
            let r = call(&d, "inbound", inbound_params("slack", "U1", &format!("slack:p{i}"), &format!("h3row{i}."), "user"), own_pid());
            ids.push(r["result"]["inbox_id"].as_i64().unwrap());
        }
        assert!(ids.iter().all(|id| h3_state(&d, *id) == "new"), "전제: 모달 중 보류");
        crate::governance::h_paint(&m, crate::governance::H_IDLE_SCREEN);
        let pass = |d: &Arc<Daemon>| {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox_with(d, g.as_mut().unwrap())
        };
        let r1 = pass(&d);
        assert_eq!(r1.delivered, vec![ids[0]], "한 배달 루프가 보류 행을 한꺼번에 쏟았다(뒤 행 판정이 낡는다)");
        assert_eq!(h3_state(&d, ids[1]), "new");
        // 앞 행의 붙여넣기·CR 이 끝나기 전의 루프는 다음 행을 판정조차 하지 않는다(간격).
        assert!(pass(&d).delivered.is_empty(), "앞 행 붙여넣기 창 안에서 다음 행을 주입했다");
        // 앞 행이 새 창을 띄웠다(플러시 도중 창 발생) — 간격이 지난 뒤의 새 판정이 그 창을 본다.
        std::thread::sleep(std::time::Duration::from_millis(500 + 1000 + 600));
        crate::governance::h_paint(&m, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        let r2 = pass(&d);
        assert!(r2.delivered.is_empty(), "플러시 도중 뜬 창 위에 뒤 행을 주입했다(S41 HG1)");
        assert_eq!(r2.hold, Some(InboxHold::Gate(crate::governance::MachineHold::Modal)));
        assert_eq!(h3_state(&d, ids[1]), "new");
        assert_eq!(h3_state(&d, ids[2]), "new");
        assert_eq!(h3_typed(&m, &out, 1), vec![0], "창 뒤 주입 0");
        // 창이 닫히면 나머지가 순서대로 1행씩 나간다(중복 0).
        crate::governance::h_paint(&m, crate::governance::H_IDLE_SCREEN);
        let mut rest = Vec::new();
        let t0 = std::time::Instant::now();
        while rest.len() < 2 && t0.elapsed() < std::time::Duration::from_secs(15) {
            let r = pass(&d);
            assert!(r.delivered.len() <= 1, "루프당 1행 상한 위반: {:?}", r.delivered);
            rest.extend(r.delivered);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(rest, vec![ids[1], ids[2]], "나머지 FIFO");
        assert_eq!(h3_typed(&m, &out, 3), vec![0, 1, 2], "각 1회 · 순서대로");
        assert!(crate::governance::h_ledger_count(&d, "channel") >= 3, "every typed row was recorded first");
        h3_done(&m);
    }

    /// D3-BOUND h3 pin changed beyond the design's list: an already-busy writer holds; a write racing after the
    /// final idle observation still causes a claim refusal. Row 1 is retried, and row 2 follows its CR plus gap.
    /// Ledger count = 3 (one refused handoff and two written envelopes), as required by head ruling B.
    #[cfg(unix)]
    #[test]
    fn h3_row_handed_before_writer_pickup_paces_next_row() {
        let (d, m) = h3_rig("h3-handoff");
        let ids = [h3_seed(&d, "q0", now()), h3_seed(&d, "q1", now())];
        let pass = |d: &Arc<Daemon>| {
            let g = d.channels.lock().unwrap();
            deliver_new_inbox_with(d, g.as_ref().unwrap())
        };
        // First population: already busy -> no handoff (RED on pre-I2).
        let held = crate::agent_queue_tests::hold_writer(&m);
        let busy = pass(&d);
        assert!(busy.delivered.is_empty(), "h3: busy before judgment must hold");
        held.send(()).unwrap();
        crate::agent_queue_tests::wait_until("idle before race", || m.write_tx.gate().pending() == 0);
        // Second population: a write enters AFTER the late idle observation; D9 must still refuse it.
        let release = Arc::new(std::sync::Mutex::new(None));
        {
            let m = m.clone(); let release = release.clone();
            crate::agent_write::set_test_after_writer_idle(move || {
                *release.lock().unwrap() = Some(crate::agent_queue_tests::hold_writer(&m));
                m.write_tx.send(crate::state::WriteReq::Data(Vec::new())).unwrap();
            });
        }
        assert_eq!(pass(&d).delivered, vec![ids[0]], "h3: row 1 handed in the late race");
        assert!(pass(&d).delivered.is_empty(), "h3: row 2 must wait for row 1");
        release.lock().unwrap().take().unwrap().send(()).unwrap();
        crate::agent_queue_tests::wait_until("race settlement", || m.write_tx.gate().pending() == 0);
        assert_eq!(h3_state(&d, ids[0]), "new", "h3: claim must refuse the write ahead");
        let refused: Vec<_> = d.bus.tail(400).into_iter().filter(|e| e["name"] == "channel.message.write_refused").collect();
        assert_eq!(refused.len(), 1, "h3: claim refusal count");
        assert_eq!(refused[0]["payload"]["reason"], json!("guard_aborted"));
        let retry_started = std::time::Instant::now();
        assert_eq!(pass(&d).delivered, vec![ids[0]], "h3: retry delivered row 1");
        // The exact audit count below excludes a pre-recorded late pacing hold.
        // Await the actual retry completion outside the channels mutex before judging row 2.
        h3_await_writer(&d, &m, "q0 retry");
        assert_eq!(h3_drain(&d, 1), vec![ids[1]], "h3: delivered row 2 after retry and gap");
        assert!(retry_started.elapsed() >= std::time::Duration::from_millis(500 + CHANNEL_ROW_GAP_MS), "h3: second row before row 1 CR plus gap");
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 3, "h3: refusal + two written rows");
        h3_done(&m);
    }

    #[cfg(unix)]
    fn h3_await_writer(d: &Arc<Daemon>, m: &Arc<crate::state::Surface>, phase: &str) {
        if let Err(error) = crate::agent_queue_tests::p1_wait_completion(
            crate::agent_queue_tests::p1_writer_idle(m), std::time::Duration::from_secs(60),
        ) {
            let audit = std::fs::read_to_string(crate::delivery::ledger_path(&d.socket_path));
            let journal = std::fs::read_to_string(crate::state::state_dir(&d.socket_path).join(crate::state::WRITER_JOURNAL_FILE));
            panic!("h3 {phase}: writer completion failed: {error:?}; audit={audit:?}; journal={journal:?}");
        }
    }

    /// A real predecessor writes its CR during a controlled producer descheduling AFTER the early cooldown check.
    /// The per-seat consumer clock is frozen at that actual done_at: elapsed=0 deterministically, even on a slow host.
    /// No sleep duration decides this verdict. The original h3 timing specimen remains unchanged.
    #[cfg(unix)]
    #[test]
    fn h3_post_wait_completion_rechecks_actual_done_at() {
        h3_post_wait_case(false);
    }

    #[cfg(unix)]
    #[test]
    fn h3_post_wait_redelivery_rechecks_actual_done_at() {
        h3_post_wait_case(true);
    }

    #[cfg(unix)]
    fn h3_post_wait_case(redelivery: bool) {
        let _knob = crate::governance::HKnobGuard::set(&[("CYS_CHANNEL_REDELIVER_MAX", "2")]);
        let (d, recorder) = p1_wc2_channel_rig(if redelivery { "h3-postwait-again" } else { "h3-postwait" });
        let m = recorder.surface.clone();
        let id = h3_seed(&d, "must remain queued", now());
        let previous_stamp = now() - INBOX_REDELIVER_TTL_SECS - 1.0;
        if redelivery {
            let conn = d.channels.lock().unwrap();
            conn.as_ref().unwrap().execute("UPDATE inbox SET state='injected', injected_ts=?2, redelivered=0 WHERE id=?1", params![id, previous_stamp]).unwrap();
        }
        let release = crate::agent_queue_tests::p1_hold_writer(&m);
        m.write_tx.send(crate::state::WriteReq::Inject {
            text: "previous row".into(), cr_delay_ms: 0, clear_first: false, guard: None,
        }).unwrap();
        let seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let clock_seat = m.clone();
        let hook_seen = seen.clone();
        H3_AFTER_COOLDOWN.with(|slot| *slot.borrow_mut() = Some(Box::new(move || {
            assert!(clock_seat.write_tx.gate().pending() > 0, "predecessor is pending at skipped cooldown");
            assert!(matches!(crate::agent_queue_tests::p1_wait_completion(
                crate::agent_queue_tests::p1_writer_idle(&clock_seat), std::time::Duration::ZERO),
                Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" })),
                "H3_NEVER: retained predecessor cannot acknowledge idle");
            release.release(); // actual holder release; shared typed idle ACK follows predecessor CR

            clock_seat.inject_track.test_freeze_gap_at_done();
            hook_seen.store(true, std::sync::atomic::Ordering::Release);
        })));
        let _journal = d.agent_journal();
        let journal_path = crate::state::state_dir(&d.socket_path).join(crate::state::WRITER_JOURNAL_FILE);
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 0, "H3_AUDIT baseline audit");
        let (delivered, hold) = {
            let conn = d.channels.lock().unwrap();
            if redelivery { (redeliver_unacked(&d, conn.as_ref().unwrap()), None) }
            else {
                let result = deliver_new_inbox_with(&d, conn.as_ref().unwrap());
                (result.delivered.len(), result.hold)
            }
        };
        assert!(seen.load(std::sync::atomic::Ordering::Acquire), "controlled scheduling seam executed");
        // This assertion, not a timeout or compile error, must kill the omitted post-wait check.
        assert_eq!(delivered, 0, "H3_POSTWAIT: a fresh actual done_at must prevent row handoff");
        if redelivery {
            let conn = d.channels.lock().unwrap();
            let restored: (f64, i64) = conn.as_ref().unwrap().query_row("SELECT injected_ts, redelivered FROM inbox WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert_eq!(restored, (previous_stamp, 0), "redelivery preserves its exact previous stamp/count");
        } else {
            assert_eq!(hold, Some(InboxHold::Paced), "fresh gap is a pacing hold");
            assert_eq!(h3_state(&d, id), "new", "record-first update restored");
        }
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 1, "H3_AUDIT late pacing pre-record");
        let before = std::fs::read_to_string(&journal_path).expect("opened journal");
        let before_rows: Vec<Value> = before.lines().map(|s| serde_json::from_str(s).unwrap()).collect();
        assert!(!before_rows.iter().any(|v| v["origin"] == "channel"), "H3_AUDIT no channel writing before retry");
        eprintln!("H3-AUDIT held: redelivery={redelivery} audit=1 delivered=0 state={} channel_writing=0 journal={}", h3_state(&d, id), journal_path.display());
        m.inject_track.test_release_gap_clock();
        if redelivery {
            crate::agent_queue_tests::wait_until("h3 post-wait redelivery handoff", || {
                let conn = d.channels.lock().unwrap();
                let delivered = redeliver_unacked(&d, conn.as_ref().unwrap());
                assert!(delivered <= 1, "H3_POSTWAIT: only the retained row may retry");
                delivered == 1
            });
        } else {
            assert_eq!(h3_drain(&d, 1), vec![id], "H3_POSTWAIT: retry eventually hands off");
        }
        h3_await_writer(&d, &m, "post-wait retry");
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 2, "H3_AUDIT two audits for one row");
        let after = std::fs::read_to_string(&journal_path).expect("journal after retry");
        let after_rows: Vec<Value> = after.lines().map(|s| serde_json::from_str(s).unwrap()).collect();
        let writes: Vec<_> = after_rows.iter().filter(|v| v["rec"] == "writing" && v["origin"] == "channel").collect();
        assert_eq!(writes.len(), 1, "H3_AUDIT exactly one actual channel writer request");
        assert_eq!(after_rows.iter().filter(|v| v["rec"] == "terminal" && v["id"] == writes[0]["id"] && v["kind"] == "written_submitted").count(), 1, "H3_AUDIT actual submitted terminal");
        eprintln!("H3-AUDIT final: audit=2 delivered=1 channel_writing=1 submitted=1");
        h3_done(&m);
    }

    // WC-2 fixture data only; READY/ACK/writer synchronization lives in the sole shared recorder.
    #[cfg(unix)]
    fn p1_wc2_channel_rig(tag: &str) -> (Arc<Daemon>, crate::agent_queue_tests::P1Recorder) {
        let d = tmp_daemon(tag);
        seed_registered(&d, "slack", "t");
        call(&d, "allow", json!({"channel": "slack", "sender_id": "U1"}), None);
        let recorder = crate::agent_queue_tests::p1_recorder(&d, d.socket_path.parent().unwrap(), tag, Some("master"));
        *recorder.surface.agent_meta.lock().unwrap() = Some(("claude".into(), "/usr/local/bin/claude".into()));
        crate::governance::h_paint(&recorder.surface, crate::governance::H_IDLE_SCREEN);
        (d, recorder)
    }

    /// S-C1: five busy observations hold without a ledger record; the first idle pass delivers.
    #[cfg(unix)]
    #[test]
    fn d9_h3_row_refused_on_every_pass_with_a_write_ahead_until_one_without() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let (d, mut recorder) = p1_wc2_channel_rig("d9-h3-kpass"); let m = recorder.surface.clone();
        let id = h3_seed(&d, "k0", now());
        let release = crate::agent_queue_tests::p1_hold_writer(&m);
        for k in 0..5 {
            let r = {
                let g = d.channels.lock().unwrap();
                deliver_new_inbox_with(&d, g.as_ref().unwrap())
            };
            assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 0, "S-C1: zero pre-records during busy pass {k}");
            assert!(r.delivered.is_empty(), "S-C1: busy pass holds");
            assert_eq!(r.hold, Some(InboxHold::Paced));
            assert_eq!(h3_state(&d, id), "new");
        }
        assert_eq!(d.bus.tail(400).iter().filter(|e| e["name"] == "channel.message.write_refused").count(), 0, "S-C1: no refusals during holds");
        assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
        release.release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("writer idle");
        let r = {
            let g = d.channels.lock().unwrap();
            deliver_new_inbox_with(&d, g.as_ref().unwrap())
        };
        assert_eq!(r.delivered, vec![id], "S-C1: first idle pass delivers");
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 1);
        let _complete_prefix = recorder.barrier();
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i2_outside_scope_keeps_channel_pacing() {
        let (d, m) = h3_rig("i2-ch-scope");
        *m.agent_meta.lock().unwrap() = None;
        m.seat_cache.store(crate::governance::SeatState::Empty.as_u8(), std::sync::atomic::Ordering::Relaxed);
        assert!(!crate::governance::d9_scope(&d, &m, false));
        h3_seed(&d, "scope", now());
        let release = crate::agent_queue_tests::hold_writer(&m);
        m.inject_track.note_handoff();
        let r = { let g = d.channels.lock().unwrap(); deliver_new_inbox_with(&d, g.as_ref().unwrap()) };
        release.send(()).unwrap();
        assert_eq!(r.hold, Some(InboxHold::Paced), "S-SCOPE channel: old pacing precedes empty-seat gate");
        assert_eq!(m.writer_holds.load(std::sync::atomic::Ordering::Relaxed), 0);
        assert!(m.claim_streaks.lock().unwrap().iter().all(Option::is_none));
        h3_done(&m);
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i2_channel_late_hold_rolls_back_row_and_mark() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let (d, mut recorder) = p1_wc2_channel_rig("i2-ch-late"); let m = recorder.surface.clone();
        let id = h3_seed(&d, "late", now());
        let release = Arc::new(std::sync::Mutex::new(None));
        {
            let m = m.clone(); let release = release.clone();
            crate::agent_write::set_test_after_pre_record(move |_| *release.lock().unwrap() = Some(crate::agent_queue_tests::p1_hold_writer(&m)));
        }
        let r = { let g = d.channels.lock().unwrap(); deliver_new_inbox_with(&d, g.as_ref().unwrap()) };
        assert!(r.delivered.is_empty(), "channel late hold must not hand off");
        assert_eq!(r.hold, Some(InboxHold::Paced));
        assert_eq!(h3_state(&d, id), "new", "late hold rolls back UPDATE");
        assert!(m.inject_track.handoff_pending().is_none(), "late hold undoes owned handoff mark");
        assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
        release.lock().unwrap().take().unwrap().release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("idle");
        assert_eq!({ let g = d.channels.lock().unwrap(); deliver_new_inbox_with(&d, g.as_ref().unwrap()).delivered }, vec![id]);
        let _complete_prefix = recorder.barrier();
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i2_redelivery_holds_restore_exact_state_and_keep_inflight_slot() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let (d, mut recorder) = p1_wc2_channel_rig("i2-redeliver"); let m = recorder.surface.clone();
        let _k = crate::governance::HKnobGuard::set(&[("CYS_CHANNEL_REDELIVER_MAX", "2")]);
        let id = h3_seed(&d, "redelivery", now());
        let old_ts = now() - INBOX_REDELIVER_TTL_SECS - 20.0;
        {
            let g = d.channels.lock().unwrap();
            g.as_ref().unwrap().execute("UPDATE inbox SET state='injected',injected_ts=?2,redelivered=0 WHERE id=?1", params![id, old_ts]).unwrap();
        }
        let pass = || { let g = d.channels.lock().unwrap(); redeliver_unacked(&d, g.as_ref().unwrap()) };
        let row = || { let g = d.channels.lock().unwrap(); g.as_ref().unwrap().query_row("SELECT injected_ts,redelivered FROM inbox WHERE id=?1", [id], |r| Ok((r.get::<_, f64>(0)?,r.get::<_, i64>(1)?))).unwrap() };
        let held = crate::agent_queue_tests::p1_hold_writer(&m);
        assert_eq!(pass(), 0, "redelivery early hold");
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 0);
        assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
        held.release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("idle");
        let release = Arc::new(std::sync::Mutex::new(None));
        {
            let m = m.clone(); let release = release.clone();
            crate::agent_write::set_test_after_pre_record(move |_| *release.lock().unwrap() = Some(crate::agent_queue_tests::p1_hold_writer(&m)));
        }
        assert_eq!(pass(), 0, "redelivery late hold");
        assert_eq!(row(), (old_ts, 0), "late hold restores timestamp and retry count exactly");
        assert!(m.inject_track.handoff_pending().is_none());
        release.lock().unwrap().take().unwrap().release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("idle");
        let late_release = crate::agent_queue_tests::p1_late_hold(&m, None);
        assert_eq!(pass(), 1, "idle redelivery hands off");
        assert_eq!(pass(), 0, "inflight row not eligible yet");
        assert!(m.claim_streaks.lock().unwrap()[2].is_some(), "ineligible but unacked row keeps its slot until terminal");
        late_release.lock().unwrap().take().expect("late idle seam did not run").release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("terminal");
        assert!(m.claim_streaks.lock().unwrap()[2].is_none(), "byte-writing terminal clears redelivery slot");
        let _complete_prefix = recorder.barrier();
    }

    #[cfg(unix)]
    struct D9H3Stop(Arc<crate::state::Surface>);
    #[cfg(unix)]
    impl Drop for D9H3Stop {
        fn drop(&mut self) { if let Ok(mut child) = self.0.child.lock() { let _ = child.kill(); } }
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i3_claim_and_nonclaim_refusals_have_disjoint_reporting() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let(d,mut recorder)=p1_wc2_channel_rig("i3-c2"); let m = recorder.surface.clone();let _cleanup=D9H3Stop(m.clone());let id=h3_seed(&d,"i3-c2",now());
        let pass=||{let g=d.channels.lock().unwrap();deliver_new_inbox_with(&d,g.as_ref().unwrap())};
        let refused=||d.bus.tail(1000).into_iter().filter(|e|e["name"]=="channel.message.write_refused").collect::<Vec<_>>();
        *m.receiver_proof.lock().unwrap()=Some(Arc::new(C6bRefuse));
        for _ in 0..5 {
            let delayed = crate::agent_queue_tests::p1_late_hold(&m, None);
            assert_eq!(pass().delivered,vec![id]);assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
            delayed.lock().unwrap().take().expect("actual late-idle producer seam").release();
            crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("nonclaim terminal");
            assert_eq!(refused().len(),1,"nonclaim repeated K sweeps is reported once");
        }
        *m.receiver_proof.lock().unwrap()=None;
        for n in 1..=5 {
            crate::agent_queue_tests::p1_s0_foreign_write_after_pre_record(&m,b"");
            assert_eq!(pass().delivered,vec![id]);crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("claim terminal");
            let ns:Vec<_>=refused().iter().filter_map(|e|e["payload"]["refusal_n"].as_u64()).collect();
            let want:Vec<_>=(1..=n.min(3)).collect();
            assert_eq!(ns,want,"S-C2: retained nonclaim map must not suppress claim events");
        }
        let ev:Vec<_>=d.bus.tail(1000).into_iter().filter(|e|e["name"]=="writer.claim_escalated").collect();
        assert_eq!(ev.len(),1,"S-C2: one escalation");assert_eq!(ev[0]["payload"]["producer"],"channel_new");
        assert_eq!(crate::agent_queue_tests::d9_status(&d,m.id)["writer_claim"]["refusals_total"]["channel_new"],5);
        assert_eq!({ let g = d.channels.lock().unwrap(); deliver_new_inbox_with(&d, g.as_ref().unwrap()).delivered },vec![id]);crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("written terminal");
        assert!(crate::agent_queue_tests::d9_status(&d,m.id)["writer_claim"]["slots"]["channel_new"].is_null());
        let _complete_prefix = recorder.barrier();
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i3_settling_busy_channel_escalates_once() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        for redelivery in [false, true] {
            let(d,mut recorder)=p1_wc2_channel_rig(if redelivery { "i3-f4-red" } else { "i3-f4-new" }); let m = recorder.surface.clone();
            let _cleanup=D9H3Stop(m.clone());let id=h3_seed(&d,"i3-f4",now());
            let _k=crate::governance::HKnobGuard::set(&[("CYS_WRITER_HOLD_ESCALATE_SECS","1"),("CYS_CHANNEL_REDELIVER_MAX","2")]);
            if redelivery { let g=d.channels.lock().unwrap();g.as_ref().unwrap().execute("UPDATE inbox SET state='injected',injected_ts=?2 WHERE id=?1",params![id,now()-INBOX_REDELIVER_TTL_SECS-20.0]).unwrap(); }
            let release=crate::agent_queue_tests::p1_hold_writer(&m);let mark=m.inject_track.note_handoff();
            assert!(m.write_tx.gate().pending()>0 && master_inject_settling(&m),"F4 fixture is both pending and settling");
            let escalated=||d.bus.tail(1000).into_iter().filter(|e|e["name"]=="writer.claim_escalated").collect::<Vec<_>>();
            // Fixture DATA: the held interval is already older than the one-second input threshold.
            // The tested pass must publish the event; do not wait for the event before invoking it.
            let held_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(2))
                .expect("fixture monotonic clock supports a two-second held age");
            let mut slot = crate::state::ClaimStreak::new(&id.to_string(), held_at);
            slot.held_since = Some(held_at);
            slot.held_epoch = Some(now() - 2.0);
            m.claim_streaks.lock().unwrap()[if redelivery { 2 } else { 1 }] = Some(slot);
            {
                let g=d.channels.lock().unwrap();
                if redelivery { assert_eq!(redeliver_unacked(&d,g.as_ref().unwrap()),0); }
                else { assert!(deliver_new_inbox_with(&d,g.as_ref().unwrap()).delivered.is_empty()); }
            }
            let ev=escalated();assert_eq!(ev.len(),1,"S-F4: pending writer must not hide under uncounted cooldown, redelivery={redelivery}");
            assert_eq!(ev[0]["payload"]["cause"],"not_idle");assert_eq!(ev[0]["payload"]["refusals"],0);
            assert_eq!(ev[0]["payload"]["producer"],if redelivery { "channel_redeliver" } else { "channel_new" });
            assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
            release.release();crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("idle");m.inject_track.undo_handoff(mark);
            if redelivery { let g=d.channels.lock().unwrap();assert_eq!(redeliver_unacked(&d,g.as_ref().unwrap()),1); }
            else { assert_eq!({ let g = d.channels.lock().unwrap(); deliver_new_inbox_with(&d, g.as_ref().unwrap()).delivered },vec![id]); }
            crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("written terminal");
            assert_eq!(d.bus.tail(1000).iter().filter(|e|e["name"]=="channel.message.written").count(),1,"S-C3: one completed submission after idle");
            let _complete_prefix = recorder.barrier();
        }
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i3_new_and_redelivery_streaks_are_independent() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let(d,mut recorder)=p1_wc2_channel_rig("i3-f3d"); let m = recorder.surface.clone();let _cleanup=D9H3Stop(m.clone());let new_id=h3_seed(&d,"new",now());let old_id=h3_seed(&d,"retry",now());
        let _k=crate::governance::HKnobGuard::set(&[("CYS_CHANNEL_REDELIVER_MAX","2")]);
        {let g=d.channels.lock().unwrap();g.as_ref().unwrap().execute("UPDATE inbox SET state='injected',injected_ts=?2 WHERE id=?1",params![old_id,now()-INBOX_REDELIVER_TTL_SECS-20.0]).unwrap();}
        for _ in 0..3 {
            crate::agent_queue_tests::p1_s0_foreign_write_after_pre_record(&m,b"");
            let delayed = crate::agent_queue_tests::p1_late_hold(&m, None);
            {let g=d.channels.lock().unwrap();assert_eq!(deliver_new_inbox_with(&d,g.as_ref().unwrap()).delivered,vec![new_id]);}
            assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
            delayed.lock().unwrap().take().expect("actual new-row admission behind holder").release();
            crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("new refused");
            crate::agent_queue_tests::p1_s0_foreign_write_after_pre_record(&m,b"");
            {let g=d.channels.lock().unwrap();assert_eq!(redeliver_unacked(&d,g.as_ref().unwrap()),1);}
            crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("redelivery refused");
        }
        let ev:Vec<_>=d.bus.tail(1000).into_iter().filter(|e|e["name"]=="writer.claim_escalated").collect();
        assert_eq!(ev.len(),2,"S-F3d: two independent producers each escalate at third refusal");
        let row=crate::agent_queue_tests::d9_status(&d,m.id);
        assert_eq!(row["writer_claim"]["refusals_total"]["channel_new"],3);assert_eq!(row["writer_claim"]["refusals_total"]["channel_redeliver"],3);
        let _complete_prefix = recorder.barrier();
    }

    #[cfg(unix)]
    #[test]
    fn d9_bound_i3_acked_row_does_not_escalate_at_late_terminal() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let(d,mut recorder)=p1_wc2_channel_rig("i3-ack-race"); let m = recorder.surface.clone();let _cleanup=D9H3Stop(m.clone());let id=h3_seed(&d,"ack race",now());
        let pass=||{let g=d.channels.lock().unwrap();deliver_new_inbox_with(&d,g.as_ref().unwrap())};
        for _ in 0..2 {
            crate::agent_queue_tests::p1_s0_foreign_write_after_pre_record(&m,b"");
            assert_eq!(pass().delivered,vec![id]);crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("refused");
        }
        let release=crate::agent_queue_tests::p1_late_hold(&m,Some(b""));assert_eq!(pass().delivered,vec![id]);
        let acked=call(&d,"ack",json!({"inbox_id":id}),None);assert_eq!(acked["result"]["acked"],json!(true));
        assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
        release.lock().unwrap().take().expect("late seam").release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("late terminal");
        assert_eq!(d.bus.tail(1000).iter().filter(|e|e["name"]=="writer.claim_escalated").count(),0,"acked row must not escalate from a late refusal");
        let row=crate::agent_queue_tests::d9_status(&d,m.id);
        assert!(row["writer_claim"]["slots"]["channel_new"].is_null(),"acked row must not regain a slot");
        assert_eq!(row["writer_claim"]["refusals_total"]["channel_new"],3,"historical terminal still counted");
        assert_eq!(h3_state(&d,id),"acked");
        let _complete_prefix = recorder.barrier();
    }

    #[test]
    fn d9_bound_i3_nonclaim_history_keeps_256_eviction() {
        let d=tmp_daemon("i3-map-bound");
        for id in 0..255 { assert!(first_nonclaim_write_refusal(&d,id)); }
        assert!(!first_nonclaim_write_refusal(&d,0),"255 entries retain first key");
        assert!(first_nonclaim_write_refusal(&d,255));assert!(first_nonclaim_write_refusal(&d,256));
        assert!(!first_nonclaim_write_refusal(&d,256),"new key retained after 257th distinct key");
        assert!(first_nonclaim_write_refusal(&d,0),"old keys evicted at exactly the existing 256 bound");
    }

    /// T-S0 / W-6 (D3-BOUND r2 §1.5, F1): a foreign `Data` write admitted after the row's judgment (`master_hold`) and ledger
    /// pre-record and FINISHED before the hand-off. The guard's baseline S0 is read before the judgment, so the claim refuses:
    /// the row goes back to `new` (0 bytes), `channel.message.write_refused` names `guard_aborted`; the next pass delivers it. On
    /// the D3 bytes the stamp was taken after that window and the row was written over the foreign write (the RED).
    #[cfg(unix)]
    #[test]
    fn d9_bound_t_s0_channel_row_refused_after_a_write_finished_inside_the_window() {
        let (d, m) = h3_rig("d9-ts0-ch");
        let id = h3_seed(&d, "s0", now());
        let w0 = m.inject_track.wrote();
        crate::agent_queue_tests::d9_s0_foreign_write_after_pre_record(&m, b"");
        let r = {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox_with(&d, g.as_mut().unwrap())
        };
        assert_eq!(r.delivered, vec![id], "premise: the row is handed: hold {:?}", r.hold);
        assert_eq!(m.inject_track.wrote(), w0 + 1, "premise: the foreign write was counted inside the window");
        let t0 = std::time::Instant::now();
        while h3_state(&d, id) != "new" && t0.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(h3_state(&d, id), "new", "refused at claim and rolled back (0 bytes)");
        let refused: Vec<_> = d.bus.tail(400).into_iter().filter(|e| e["name"] == "channel.message.write_refused").collect();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert_eq!(h3_drain(&d, 1), vec![id], "the next pass delivers it");
        h3_done(&m);
    }

    /// [H3 간격 경쟁 · R1-F4 짝] 넘긴 앞 행을 writer 가 [`CHANNEL_WRITER_STUCK_SECS`] 넘게 끝내지 못하면(선행 쓰기에서 막힘)
    /// 간격(Paced · 500ms 후속 재무장)이 아니라 `WriterBusy`(후속 없음 · 15s sweep)다 — 뒤 행은 new 로 남는다(더 넘기면 대기열에
    /// 쌓였다가 풀리는 순간 간격 없이 이어 쓰인다). 음성 대조: 방금 넘긴 인계는 `Paced`(인계 실패 되돌림은 state 검체).
    #[cfg(unix)]
    #[test]
    fn h3_handoff_stuck_is_writer_busy_not_paced() {
        let (d, m) = h3_rig("h3-handoff-stuck");
        let id = h3_seed(&d, "막힌 인계 뒤의 행", now());
        let pass = |d: &Arc<Daemon>| {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox_with(d, g.as_mut().unwrap())
        };
        let _mark = m.inject_track.note_handoff(); // writer 에 넘겼으나 집지 못한 앞 행(표식만 — 대기열 재현)
        let r = pass(&d);
        assert_eq!((r.delivered.is_empty(), r.hold), (true, Some(InboxHold::Paced)), "방금 넘긴 인계는 간격");
        m.inject_track.backdate_handoff(std::time::Duration::from_secs(CHANNEL_WRITER_STUCK_SECS + 5));
        let r = pass(&d);
        assert_eq!(r.hold, Some(InboxHold::WriterBusy), "오래 못 끝낸 인계를 간격(Paced)으로 봤다 — 후속 루프가 재무장된다");
        assert!(r.delivered.is_empty(), "막힌 writer 에 뒤 행을 더 넘겼다");
        assert_eq!(h3_state(&d, id), "new", "행은 new 로 남아야 한다(유실 0)");
        h3_done(&m);
    }

    /// [H3 간격 경쟁 음성 대조] 인계 표식은 **채널 간격 전용**이다 — writer 가 아직 집지 않은 앞 행은 화면에 한 글자도 없으므로
    /// 그 창의 화면 초안은 우리 붙여넣기가 아니다. H0 자기 붙여넣기 귀속(`draft_machine_owned` · `busy_within`)은 그대로
    /// Draft 로 본다(인계 표식을 `active` 로 세우면 사람 초안 위에 다른 생산자가 주입한다). 전후 GREEN(핀).
    #[cfg(unix)]
    #[test]
    fn h3_handoff_window_draft_is_not_own_paste() {
        let (d, m) = h3_rig("h3-handoff-draft");
        let sid = m.id;
        let id = h3_seed(&d, "대기열의 앞 행", now());
        let release = crate::agent_queue_tests::d9_late_hold(&m, None);
        {
            let mut g = d.channels.lock().unwrap();
            assert_eq!(deliver_new_inbox_with(&d, g.as_mut().unwrap()).delivered, vec![id], "전제: 인계");
        }
        crate::governance::h_paint(&m, crate::governance::H_DRAFT_SCREEN);
        assert!(
            crate::governance::draft_machine_owned(&m, Some(crate::governance::H_DRAFT_SCREEN)).is_none(),
            "writer 가 집기 전 창의 화면 초안을 자기 붙여넣기로 귀속했다"
        );
        assert_eq!(
            master_hold(&d, sid).err(),
            Some(InboxHold::Gate(crate::governance::MachineHold::Draft)),
            "인계 창에서도 H0 초안 축은 종전대로 본다"
        );
        release.recv_timeout(std::time::Duration::from_secs(10)).expect("late idle seam did not run").send(()).unwrap();
        h3_done(&m);
    }

    /// [H3 검토 3 · ① 폭주] 상태 기록(UPDATE)이 실패하면 주입하지 않는다 — 기록 선행. 종전(주입 → `let _ = UPDATE`)은
    /// UPDATE 가 실패하면 행이 new 로 남아 **15s sweep 마다 재주입**했다. 트리거로 RAISE(FAIL) 를 심는다.
    /// RED(HEAD): sweep 마다 재주입(원장 10).
    #[cfg(unix)]
    #[test]
    fn h3_update_failure_never_injects() {
        let (d, m) = h3_rig("h3-updfail");
        {
            let g = d.channels.lock().unwrap();
            g.as_ref()
                .unwrap()
                .execute_batch("CREATE TRIGGER h3_fail BEFORE UPDATE ON inbox BEGIN SELECT RAISE(FAIL, 'h3 disk'); END;")
                .unwrap();
        }
        let id = h3_seed(&d, "기록 실패 행", now());
        for _ in 0..10 {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox(&d, g.as_mut().unwrap());
        }
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 0, "기록 실패인데 주입했다(재주입 루프)");
        let wf = d.bus.tail(300).iter().filter(|ev| ev["name"] == "channel.inbox.write_failed").count();
        assert!(wf <= 1, "write_failed 쿨다운 위반: {wf}");
        assert_eq!(h3_state(&d, id), "new");
        {
            let g = d.channels.lock().unwrap();
            g.as_ref().unwrap().execute_batch("DROP TRIGGER h3_fail;").unwrap();
        }
        {
            let mut g = d.channels.lock().unwrap();
            assert_eq!(deliver_new_inbox(&d, g.as_mut().unwrap()), vec![id]);
        }
        assert_eq!(crate::governance::h_ledger_count(&d, "channel"), 1, "트리거 제거 뒤 정확히 1회");
        assert_eq!(h3_state(&d, id), "injected");
        h3_done(&m);
    }

    /// [H3] 늦게 도착한 지시는 봉투에 `(지연 N분 · 접수 MM-DD HH:MM)` 를 붙인다(봉투 %H:%M 만으로는 어제 지시가
    /// 방금 온 것처럼 읽힌다). 600s 미만은 봉투가 종전과 byte-identical. RED(HEAD): 지연 표기 없음.
    #[cfg(unix)]
    #[test]
    fn h3_lag_mark_only_when_late() {
        use chrono::TimeZone;
        let (d, m) = h3_rig("h3-lag");
        let created = now() - 700.0;
        let late = h3_seed(&d, "늦은 지시", created);
        let fresh_ts = now();
        let fresh = h3_seed(&d, "새 지시", fresh_ts);
        assert_eq!(h3_drain(&d, 2), vec![late, fresh]);
        let local = |ts: f64, f: &str| chrono::Local.timestamp_opt(ts as i64, 0).single().unwrap().format(f).to_string();
        let want_late = format!(
            "[CH:slack|U1|{}|#{late}] (지연 11분 · 접수 {}) 늦은 지시",
            local(created, "%H:%M"),
            local(created, "%m-%d %H:%M")
        );
        let want_fresh = envelope("slack", "U1", fresh_ts, fresh, false, "새 지시");
        let led = std::fs::read_to_string(crate::delivery::ledger_path(&d.socket_path)).unwrap();
        let shas: Vec<String> = led
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|r| r["origin"] == json!("channel"))
            .map(|r| r["sha256"].as_str().unwrap_or("").to_string())
            .collect();
        assert_eq!(shas, vec![crate::delivery::digest_text(&want_late), crate::delivery::digest_text(&want_fresh)],
            "늦은 봉투는 지연 표기 · 새 봉투는 종전 byte-identical");
        h3_done(&m);
    }

    /// [H3] 보류가 길어지면 sweep 이 `channel.message.stalled` 로 보인다(600s 경계마다 1건 · 상태 없음).
    #[cfg(unix)]
    #[test]
    fn h3_stalled_event_once_per_600s() {
        let (d, m) = h3_rig("h3-stalled");
        crate::governance::h_paint(&m, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        let id = h3_seed(&d, "오래 보류된 지시", now() - 605.0);
        let stalled = |d: &Arc<Daemon>| {
            d.bus.tail(300).into_iter().filter(|ev| ev["name"] == "channel.message.stalled").collect::<Vec<_>>()
        };
        sweep_once(&d);
        let evs = stalled(&d);
        assert_eq!(evs.len(), 1, "600s 경계를 넘긴 보류가 보이지 않는다");
        assert_eq!(evs[0]["payload"]["inbox_id"], json!(id));
        assert_eq!(evs[0]["payload"]["reason"], json!("modal"));
        assert_eq!(h3_state(&d, id), "new");
        // 경계 밖(300s)은 조용하다.
        let d2 = h3_rig("h3-stalled2");
        crate::governance::h_paint(&d2.1, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        h3_seed(&d2.0, "보류 5분", now() - 300.0);
        sweep_once(&d2.0);
        assert!(stalled(&d2.0).is_empty(), "경계 밖에서 stalled 를 냈다");
        h3_done(&m);
        h3_done(&d2.1);
    }

    /// [H3 순수] 장기 보류 가시화 — 15s sweep 로 보류가 1300s 이어지는 동안 정확히 2회(600s·1200s 경계) ·
    /// 지연 표기는 600s 이상에서만(미만·NaN 은 없음 = byte-identical).
    #[test]
    fn h3_stalled_due_and_lag_mark_pure() {
        let fired = (0..=1300).step_by(15).filter(|age| inbox_stalled_due(*age as f64, 15.0)).count();
        assert_eq!(fired, 2, "1300s 보류 동안 stalled 는 정확히 2회");
        for phase in [0.0, 3.7, 11.2, 14.9] {
            let n = (0..=90).map(|k| phase + 15.0 * k as f64).filter(|a| inbox_stalled_due(*a, 15.0)).count();
            assert_eq!(n, 2, "위상 {phase}: 경계마다 1회");
        }
        assert!(inbox_lag_mark(1000.0, 1000.0 + 599.9).is_none());
        assert!(inbox_lag_mark(1000.0, f64::NAN).is_none());
        let m = inbox_lag_mark(1000.0, 1000.0 + 700.0).expect("700s 는 표기");
        assert!(m.starts_with(" (지연 11분 · 접수 "), "{m}");
        assert_eq!(envelope("s", "u", 1000.0, 1, false, "t"), envelope_at("s", "u", 1000.0, 1, false, "t", Some(1100.0)));
    }

    /// [H3 · 리뷰 F1-H3] 초안 축은 행마다 본다(루프 한정 예외 폐지). 데몬 자신의 붙여넣기(writer Inject 진행 중 · 끝난 뒤
    /// settle 안)는 H0 기계 소유 귀속이 초안에서 뺀다 — 생산자 공통. settle 뒤 같은 화면 초안은 다시 Draft · 모달은 언제나 본다.
    #[cfg(unix)]
    #[test]
    fn h3_own_paste_in_flight_is_not_a_draft() {
        let a = channel_hold_axes();
        assert_eq!((a.shell, a.human, a.modal, a.draft), (true, true, true, true), "행마다 전 축");
        let (d, m) = h3_rig("h3-own-paste");
        let sid = m.id;
        crate::governance::h_paint(&m, crate::governance::H_DRAFT_SCREEN);
        assert_eq!(master_hold(&d, sid).err(), Some(InboxHold::Gate(crate::governance::MachineHold::Draft)));
        m.write_tx
            .send(crate::state::WriteReq::Inject {
                text: "앞 행 붙여넣기".into(),
                cr_delay_ms: 900,
                clear_first: false,
                guard: None,
            })
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert!(master_hold(&d, sid).is_ok(), "우리 자신의 붙여넣기(쓰는 중)를 초안으로 봤다");
        crate::governance::h_paint(&m, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        assert_eq!(
            master_hold(&d, sid).err(),
            Some(InboxHold::Gate(crate::governance::MachineHold::Modal)),
            "모달 축은 붙여넣기 중에도 본다"
        );
        std::thread::sleep(std::time::Duration::from_millis(900 + 500 + 600));
        crate::governance::h_paint(&m, crate::governance::H_DRAFT_SCREEN);
        assert_eq!(master_hold(&d, sid).err(), Some(InboxHold::Gate(crate::governance::MachineHold::Draft)), "settle 뒤 초안");
        h3_done(&m);
    }

    /// ★(리뷰 RR1-F1-XSOCK · RV1-CS-F1-CLAIMED · ③) master 입력줄에 **좌석 밖** 발신자(교차 소켓 CEO·부서장 = 자기신고 from ·
    /// 데몬 command 잡 = from 없음)의 Return 누락 잔여가 있어도 오너 채널 행은 보류되지 않는다 — 그 잔여를 치울 원격
    /// 수단이 없어 행이 무기한 draft 보류된다. 실제로 행이 배달(병합 제출)되는지까지 본다. 음성 대조: GUI 모양 삽입
    /// (human + machine_origin + 오너 토큰)은 종전대로 Draft. RED(HEAD f1b1a7e8): Err(Gate(Draft)) · 행 new 유지.
    #[cfg(unix)]
    #[test]
    fn h3_cross_socket_residue_does_not_hold_row() {
        // ★(0.14.56 · P1 · head ruling on Q-suites-17-pins 5fffe0d9) Intent kept: an off-seat machine sender's residue is never a
        //   draft for the channel's hold axes (else the owner's row is held forever, fatal risk 3). On a master/CEO D9 makes that
        //   send one queue job, so the residue half runs on a NON-master claude seat through the verdict `master_hold` delegates to
        //   (`machine_direct_hold` + `channel_hold_axes`); the master half is `h3_d9_master_off_seat_send_still_delivers_row`.
        let pack = crate::governance::HOutsidePack::new(); // 좌석보다 먼저(락 대기 중 좌석 만료 방지)
        let (d, m) = h3_rig("h3-xsock");
        let w = h3_seat(&d, "worker-1");
        let tok = d.operator_token.clone().expect("데몬 토큰");
        let leave = |body: &str, extra: Value| {
            w.clear_pending_input();
            *w.last_human_input.lock().unwrap() = None;
            crate::governance::h_paint(&w, crate::governance::H_IDLE_SCREEN);
            crate::governance::h_send_outside(&pack, &d, w.id, body, extra);
            std::thread::sleep(std::time::Duration::from_millis(200));
            *w.last_human_input.lock().unwrap() = None;
            crate::governance::h_paint(&w, &crate::governance::h_residue_screen(body));
        };
        for (label, extra) in [("claimed", json!({"from": 900})), ("unattributed", json!({}))] {
            leave(&format!("XSOCK-{label} residue"), extra);
            assert_eq!(
                crate::governance::machine_direct_hold(&d, &w, channel_hold_axes()),
                None,
                "{label}: 좌석 밖 발신자의 잔여를 초안으로 봤다 — 채널 행 무기한 보류(③)"
            );
            std::thread::sleep(std::time::Duration::from_millis(500 + 500 + 1100));
        }
        // 음성 대조 — GUI 모양 삽입(오너 클릭)은 사람 의도 = Draft.
        leave("GUI insert", json!({"human": true, "machine_origin": true, "owner_token": tok}));
        assert_eq!(
            crate::governance::machine_direct_hold(&d, &w, channel_hold_axes()),
            Some(crate::governance::MachineHold::Draft),
            "GUI 삽입을 기계 잔여로 봤다"
        );
        h3_done(&w);
        h3_done(&m);
    }

    /// ★(0.14.56 · P1 D9 · head ruling on Q-suites-17-pins 5fffe0d9) The master form: an off-seat non-owner send into the master
    /// is ONE queue job at receipt (nothing typed, no residue), and the owner's channel row is still delivered.
    #[cfg(unix)]
    #[test]
    fn h3_d9_master_off_seat_send_still_delivers_row() {
        let pack = crate::governance::HOutsidePack::new();
        let (d, m) = h3_rig("h3-d9-master");
        let g0 = m.input_gen.load(std::sync::atomic::Ordering::Acquire);
        let r = crate::governance::h_send_outside(&pack, &d, m.id, "XSOCK-master residue", json!({"from": 900}));
        assert_eq!(r["result"]["converted"], json!("one_job"), "the off-seat send is one queue job: {r}");
        assert_eq!(m.input_gen.load(std::sync::atomic::Ordering::Acquire), g0, "nothing typed at receipt - no residue");
        assert!(master_hold(&d, m.id).is_ok(), "an idle master composer holds no row");
        let id = h3_seed(&d, "오너 원격 지시", now());
        assert_eq!(h3_drain(&d, 1), vec![id], "the owner's channel row is delivered");
        assert_eq!(h3_state(&d, id), "injected");
        h3_done(&m);
    }

    /// [H3 ③ 재기동 뒤 처리] 보류된 행은 channels.db 에 영속된다 — 데몬이 재기동해도 새 master 가 유휴가 되면 FIFO 로 나간다.
    #[cfg(unix)]
    #[test]
    fn h3_held_rows_survive_daemon_restart() {
        let (d, m) = h3_rig("h3-restart");
        crate::governance::h_paint(&m, crate::governance::H_DRAFT_SCREEN);
        let a = call(&d, "inbound", inbound_params("slack", "U1", "slack:r1", "재기동 전 1", "user"), own_pid());
        let b = call(&d, "inbound", inbound_params("slack", "U1", "slack:r2", "재기동 전 2", "user"), own_pid());
        let ids = vec![a["result"]["inbox_id"].as_i64().unwrap(), b["result"]["inbox_id"].as_i64().unwrap()];
        assert!(ids.iter().all(|id| h3_state(&d, *id) == "new"));
        h3_done(&m);
        let d2 = Daemon::new(d.socket_path.clone());
        let m2 = h3_master(&d2);
        let delivered = h3_drain(&d2, 2);
        assert_eq!(delivered, ids, "재기동 뒤 보류 행이 FIFO 로 나가지 않았다");
        h3_done(&m2);
    }

    /// [노브] `CYS_MACHINE_INJECT_HOLD` 에서 channel 을 빼면 HEAD 동작(모달 master 에도 즉시 주입 · 지연 표기 없음).
    #[cfg(unix)]
    #[test]
    fn h3_knob_off_is_head_identical() {
        let _async_scope = crate::agent_write::p1_sync_settle(false);
        let (d, mut recorder) = p1_wc2_channel_rig("h3-knob"); let m = recorder.surface.clone();
        let _k = crate::governance::HKnobGuard::set(&[("CYS_MACHINE_INJECT_HOLD", "schedule,ceo,supervisor,takeover")]);
        crate::governance::h_paint(&m, cys::first_run_gates::fixtures::LIVE_PERMISSION_PROMPT);
        let delayed = crate::agent_queue_tests::p1_late_hold(&m, None);
        let r = call(&d, "inbound", inbound_params("slack", "U1", "slack:k1", "HEAD", "user"), own_pid());
        assert_eq!(r["result"]["action"], json!("delivered"), "노브로 끈 채널이 보류했다: {r}");
        assert_eq!(crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::ZERO), Err(crate::agent_queue_tests::P1WaitError::CompletionTimeout { event: "writer operation leases released" }), "retained non-expiring holder: exact named guard failure");
        delayed.lock().unwrap().take().expect("knob-off real admission behind holder").release();
        crate::agent_queue_tests::p1_wait_completion(crate::agent_queue_tests::p1_writer_idle(&m), std::time::Duration::from_secs(60)).expect("first envelope terminal");
        let created = now() - 700.0;
        let late = h3_seed(&d, "늦은 HEAD", created);
        {
            let mut g = d.channels.lock().unwrap();
            assert_eq!(deliver_new_inbox(&d, g.as_mut().unwrap()), vec![late]);
        }
        let want = envelope("slack", "U1", created, late, false, "늦은 HEAD");
        let led = std::fs::read_to_string(crate::delivery::ledger_path(&d.socket_path)).unwrap();
        assert!(led.contains(&crate::delivery::digest_text(&want)), "노브 0 봉투가 HEAD 와 다르다");
        let _complete_prefix = recorder.barrier();
    }

    // ── ★(0.14.52 · S-a C6b) inbox envelopes settle on the writer's terminal (DESIGN-S-FROZEN-R3 §3.3 channel row, §4.5) ──

    /// Refuses every admission: zero bytes.
    struct C6bRefuse;
    impl crate::agent_write::Proof for C6bRefuse {
        fn admit(&self) -> Result<(), crate::receiver::ProofLoss> {
            Err(crate::receiver::ProofLoss::Unknown("test_refuse".into()))
        }
        fn recheck(&self, _: crate::agent_write::Phase) -> Result<(), crate::receiver::ProofLoss> {
            Ok(())
        }
    }

    fn c6b_wait(what: &str, cond: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !cond() {
            assert!(std::time::Instant::now() < deadline, "not within 10 s: {what}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn c6b_events(d: &Arc<Daemon>, name: &str, id: i64) -> usize {
        d.bus.tail(2000).into_iter().filter(|e| e["name"] == name && e["payload"]["inbox_id"] == json!(id)).count()
    }

    /// T-b1: a refused envelope wrote nothing; its row goes back to `new`, the hand-off mark is undone (the writer's `end()`
    /// never ran, so a stale mark would pace every later row and then read as a busy writer), the next pass hands it off again
    /// (not `Paced`), and the refusal event is published once per row.
    #[cfg(unix)]
    #[test]
    fn c6b_refused_envelope_rolls_the_row_back_and_leaves_no_handoff_mark() {
        let (d, m) = h3_rig("c6b-refused");
        *m.receiver_proof.lock().unwrap() = Some(Arc::new(C6bRefuse));
        let id = h3_seed(&d, "refused envelope", now());
        let pass = |d: &Arc<Daemon>| {
            let mut g = d.channels.lock().unwrap();
            deliver_new_inbox_with(d, g.as_mut().unwrap())
        };
        let r = pass(&d);
        assert_eq!(r.delivered, vec![id], "premise: handed off");
        assert!(r.requests.iter().any(|(i, _)| *i == id), "the hand-off carries its request id");
        c6b_wait("row rolled back to new", || h3_state(&d, id) == "new");
        c6b_wait("refusal event", || c6b_events(&d, "channel.message.write_refused", id) == 1);
        assert!(m.inject_track.handoff_pending().is_none(), "a zero-byte terminal left the hand-off mark set");
        assert!(m.inject_track.last_body().is_none(), "a refused envelope was recorded as written");
        let r = pass(&d);
        assert_eq!(r.delivered, vec![id], "the next pass did not retry the rolled-back row (hold {:?})", r.hold);
        c6b_wait("row rolled back again", || h3_state(&d, id) == "new");
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(c6b_events(&d, "channel.message.write_refused", id), 1, "the refusal event was not coalesced per row");
        assert_eq!(c6b_events(&d, "channel.message.written", id), 0);
        h3_done(&m);
    }

    /// T-b2 (queue pair (b)): a healthy envelope is written with its Return once; the row stays `injected` and
    /// `channel.message.written` follows the write.
    #[cfg(unix)]
    #[test]
    fn c6b_written_envelope_is_announced_after_its_return() {
        let (d, m) = h3_rig("c6b-written");
        let id = h3_seed(&d, "written envelope", now());
        {
            let mut g = d.channels.lock().unwrap();
            assert_eq!(deliver_new_inbox_with(&d, g.as_mut().unwrap()).delivered, vec![id], "premise: handed off");
        }
        c6b_wait("written event", || c6b_events(&d, "channel.message.written", id) == 1);
        assert_eq!(h3_state(&d, id), "injected", "a written row was rolled back");
        assert_eq!(m.inject_track.last_body().map(|b| b.norm.contains("written envelope")), Some(true));
        assert_eq!(c6b_events(&d, "channel.message.write_refused", id), 0);
        h3_done(&m);
    }

    /// T-b3: a refused REDELIVERY restores the row's previous `injected_ts` and `redelivered` (not `new`).
    #[cfg(unix)]
    #[test]
    fn c6b_refused_redelivery_restores_the_previous_stamp_and_count() {
        let (d, m) = h3_rig("c6b-redeliver");
        *m.receiver_proof.lock().unwrap() = Some(Arc::new(C6bRefuse));
        let id = h3_seed(&d, "redelivered envelope", now());
        {
            // As redeliver_unacked leaves it right before its hand-off: injected, stamp moved, count +1.
            let g = d.channels.lock().unwrap();
            g.as_ref()
                .unwrap()
                .execute("UPDATE inbox SET state='injected', injected_ts=?2, redelivered=2 WHERE id=?1", params![id, now()])
                .unwrap();
        }
        let handoff = InboxHandoff::Redeliver { prev_injected_ts: 1000.5, prev_redelivered: 1 };
        assert!(inject_master_confirmed(&d, &m, "redelivered envelope", id, handoff, crate::governance::D9WriterGuard::for_target(&d, &m)).is_ok(), "premise: handed off");
        let read = || -> (String, f64, i64) {
            let g = d.channels.lock().unwrap();
            g.as_ref()
                .unwrap()
                .query_row("SELECT state, injected_ts, redelivered FROM inbox WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .unwrap()
        };
        c6b_wait("redelivery rolled back", || read() == ("injected".to_string(), 1000.5, 1));
        h3_done(&m);
    }
}

/// ★(0.14.56 · P1 D9 pre-CR · design r3 §5-7, §12 T-W4) W-6: a channel envelope into the master gets the claim check.
#[cfg(test)]
mod d9_writer_guard_tests {
    use super::*;
    use crate::agent_queue_tests::{d9_received, d9_role_recorder, d9_with_late_write_ahead, fx, wait_until};

    fn refused(daemon: &Arc<Daemon>) -> Vec<serde_json::Value> {
        daemon.bus.tail(400).into_iter().filter(|e| e["name"] == "channel.message.write_refused").collect()
    }

    /// T-W4 / W-6: a write lands between the envelope's hand-off and its claim -> the claim refuses, 0 bytes of the envelope,
    /// and the row settles through its own zero-byte path (`channel.message.write_refused`, reason `guard_aborted`; the row
    /// goes back for the next sweep). With no foreign write the envelope's bytes are the pin's exactly. Mutant: the envelope
    /// keeps `guard: None`.
    #[test]
    #[cfg_attr(not(unix), ignore = "좌석 명령이 POSIX 셸 문법")]
    fn d9_pre_cr_t_w4_channel_envelope_refused_at_claim_writes_nothing() {
        let f = fx("d9-tw4-chan");
        let (s, out) = d9_role_recorder(&f.daemon, &f.dir, "tw4-chan", "master");
        // The settlement now checks row membership; model the handoff's real injected row.
        {
            let channels = f.daemon.channels.lock().unwrap();
            channels.as_ref().unwrap().execute(
                "INSERT INTO inbox(id,channel,sender_id,text,state,created_ts) VALUES(7,'slack','U1','tw4','injected',?1)",
                [now()],
            ).unwrap();
        }
        let handed = d9_with_late_write_ahead(&s, || inject_master_confirmed(&f.daemon, &s, "[channel] tw4", 7, InboxHandoff::New, crate::governance::D9WriterGuard::for_target(&f.daemon, &s)));
        assert!(handed.is_ok(), "premise: handed off");
        // The discriminating assertion first (a written envelope follows the write ahead at once), then its settlement.
        assert_eq!(d9_received(&out, 1), b"T".to_vec(), "0 bytes of the envelope - only the write ahead");
        wait_until("the envelope settled", || !refused(&f.daemon).is_empty());
        let r = refused(&f.daemon);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0]["payload"]["reason"], serde_json::json!("guard_aborted"), "{r:?}");
        assert_eq!(r[0]["payload"]["inbox_id"], serde_json::json!(7), "{r:?}");
        // No foreign write: the pin's bytes.
        assert!(inject_master_confirmed(&f.daemon, &s, "[channel] tw4b", 8, InboxHandoff::New, crate::governance::D9WriterGuard::for_target(&f.daemon, &s)).is_ok());
        let mut want = b"T".to_vec();
        want.extend(crate::agent_write::Plan::paste("[channel] tw4b").with_submit(500, 0).planned_bytes());
        let got = d9_received(&out, want.len());
        let _ = s.child.lock().unwrap().kill();
        assert_eq!(got, want, "the pin's bytes after the refused envelope");
        assert_eq!(refused(&f.daemon).len(), 1, "the second envelope was refused");
    }
}

/// ★(0.14.56 · PKG1-M1 · DESIGN-ADDENDUM-PKG1-M1.md sec 5) W-6: a channel envelope that arrives between quiesce-off and the queue
/// tick waits (row stays `new`) behind the cycle's converted [RESUME], and the next sweep delivers it without a human (S2).
#[cfg(test)]
mod pkg1_auth_hold_tests {
    use super::*;
    use crate::agent_queue_tests::{d9_received, d9_role_recorder, fx, pkg1_at, pkg1_authoritative_job, pkg1_drain, wait_until};

    /// S2: RESUME queued (converted step 7) -> inbox row -> sweep before the tick: held, row stays `new`; after the tick delivers
    /// the [RESUME], a later sweep delivers the envelope. The [RESUME] bytes precede the envelope bytes.
    /// RED (77f66491): the first sweep types the envelope ahead of the [RESUME].
    #[test]
    #[cfg_attr(not(unix), ignore = "좌석 명령이 POSIX 셸 문법")]
    fn pkg1_s2_inbox_row_before_the_tick_waits_behind_the_resume() {
        let f = fx("pkg1-s2");
        let (s, out) = d9_role_recorder(&f.daemon, &f.dir, "pkg1-s2", "master");
        let _resume = pkg1_authoritative_job(&f.daemon, &s, "[RESUME] pkg1-s2");
        {
            let channels = f.daemon.channels.lock().unwrap();
            channels
                .as_ref()
                .unwrap()
                .execute(
                    "INSERT INTO inbox(id,channel,sender_id,text,state,created_ts) VALUES(11,'slack','U1','pkg1-s2 envelope','new',?1)",
                    [now()],
                )
                .unwrap();
        }
        let first = {
            let mut g = f.daemon.channels.lock().unwrap();
            deliver_new_inbox_with(&f.daemon, g.as_mut().unwrap())
        };
        assert!(first.delivered.is_empty(), "the envelope must wait behind the queued [RESUME] (hold {:?})", first.hold);
        assert!(format!("{:?}", first.hold).contains("Authoritative"), "held by the authoritative axis: {:?}", first.hold);
        pkg1_drain(&f.daemon, &s, 3);
        assert!(s.pending_queue.lock().unwrap().is_empty(), "premise: the tick delivered the [RESUME]");
        wait_until("a later sweep delivers the held envelope", || {
            let mut g = f.daemon.channels.lock().unwrap();
            !deliver_new_inbox_with(&f.daemon, g.as_mut().unwrap()).delivered.is_empty()
        });
        let bytes = d9_received(&out, 2);
        let _ = s.child.lock().unwrap().kill();
        let (r, e) = (pkg1_at(&bytes, "[RESUME] pkg1-s2"), pkg1_at(&bytes, "pkg1-s2 envelope"));
        assert!(r.is_some() && e.is_some(), "both reached the receiver: {}", String::from_utf8_lossy(&bytes));
        assert!(r < e, "the [RESUME] must be the first machine input: {}", String::from_utf8_lossy(&bytes));
    }
}

#[cfg(test)]
thread_local! {
    static H3_AFTER_COOLDOWN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = std::cell::RefCell::new(None);
}

// No-op in production; keep test cfg inside the hook so source pins retain the real test-module boundary.
fn h3_after_cooldown() {
    #[cfg(test)]
    {
        let hook = H3_AFTER_COOLDOWN.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook { hook(); }
    }
}
