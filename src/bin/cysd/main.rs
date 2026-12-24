//! cysd — CYSJavis 터미널 헤드리스 코어 데몬.
//! UI와 완전 분리: UI가 hang이어도 이 데몬과 소켓 제어 채널은 항상 살아있다 (OOB 회생).
// Windows: 데몬은 콘솔이 없어야 한다. 콘솔 서브시스템으로 두면 GUI(windows_subsystem)가
// cysd.exe 를 띄울 때 Windows가 실제 콘솔을 할당(Win11=Windows Terminal 검은 빈 창)하고,
// 그 상속 콘솔이 ConPTY 유사콘솔 핸드오프를 오염시켜 셸 surface가 즉시 종료된다([surface exited]).
// GUI 앱과 동일하게 릴리스에서 windows subsystem 으로 빌드해 콘솔을 원천 제거한다(디버그는 콘솔 유지).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// ★(0.14.43 · R1F-IN m-1) 데몬 전역 로그 매크로 — 표준 `eprintln!`·`eprint!` 는 stderr 쓰기가 실패하면(디스크 가득·닫힌 파이프) **패닉**한다. 이 데몬의 stderr 는 로그 파일이고,
//   워치독 틱 안의 로그 한 줄이 패닉하면 그 틱의 나머지 검사(사망 감지·데드맨·승인 스캔)를 버린다(적대 검증 S1 m-1 실측 P5 · 표준 매크로는 종료 코드 101, 아래 매크로는 정상 종료).
//   같은 이름을 크레이트 전역으로 가려 쓰기 실패를 무시한다 — 호출처(약 170곳)는 고치지 않는다(그대로 이 매크로로 풀린다). 로그는 부가 정보라 실패해도 계속 돈다.
//   ★반드시 **첫 모듈 선언보다 앞**에 둔다(macro_rules 의 텍스트 범위 — 뒤에 선언한 모듈 전부에 적용된다). 핀: `eprintln_guard_tests`.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}
macro_rules! eprint {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = write!(std::io::stderr(), $($arg)*);
    }};
}

mod accounts;
mod activity;
mod agent_write;
mod input_intent;
mod alert_route;
mod alerts;
mod analytics;
mod approval;
mod approval_risk;
mod boot_supervisor;
mod caps;
mod channels;
mod queue_quarantine;
mod claude_slot;
mod classifier;
// A-ID S1 (0.14.52) close authorization: original-child probe + pure owner evaluator (not wired yet — S3/S11).
mod close_auth;
// 0156 codex-channel slice 1 (hand a held Codex seat's queued body to `codex queue`).
mod codex_channel;
mod cost;
mod cwd_probe;
mod cycle_jobs;
mod deadman;
mod delivery;
mod events;
// ★E(0.14.42) fd soft 한도 자체 상향 — 모듈은 파일 단위 unix 게이트(윈도우에서는 빈 모듈).
mod fdlimit;
mod governance;
mod handlers;
mod hwmon;
mod knobs;
// A4578 A5 P2: a starting cysd on a department lane socket (handoff to its launchd service, in place, or refused).
mod lane_start;
// A4578 A5 P3: the base watcher (owner intent, put-back, start queue, crash budget, roster notice).
mod lane_watch;
mod office_bridge;
mod native_publication;
mod pending_requests;
mod phoenix_plan;
mod policy_loader;
mod power;
mod recall;
mod receipts;
mod reclaim;
mod receiver;
mod rpc_receipt;
mod writer_gate;
mod repaint;
mod root_registration;
mod s5_escalation;
mod schedule;
mod severity;
mod skillrun;
mod spool_watch;
mod state;
#[cfg(any(windows, test))]
mod conpty_exit;
mod submit_assoc;
mod teamtoken;
mod trash;
mod repair;
// 「스스로 해결」 T6 — the appended job's readiness flag and its tick / sweep request side (C7).
mod repair_job;
mod renewal_look;
// Track T5b — the final-approval channel (C5), a FLAT file (the C8 census refuses nested modules).
mod repair_approval;
mod undo;
mod usage;
mod wake_news;
// ★U16(0.14.41) 팀 만들기 제안 데몬 잠금 핀 — 테스트 전용 모듈(프로덕션 코드 0).
// 선언은 파일 맨 끝(다른 테스트 전용(cfg-gated) 모듈들 뒤)에 있다 — REVIEW1 B-1: 부트스트랩
// 건강성 러너(run_bootstrap_health.py _rs_prod())는 파일에서 그 cfg 속성 문자열이 처음
// 나타나는 지점 뒤를 전부 잘라 프로덕션 창으로 본다. 그 속성이 맨 위에 있으면
// boot_supervisor::spawn( 호출이 그 창에서 사라져 H-TICK-ALIVE(감독자 기동 지점 검체)가
// 오탐 실패한다. 그래서 이 주석에도 그 속성 문자열을 그대로 적지 않는다.

use cys::Request;
use handlers::Reply;
use serde_json::json;
use state::Daemon;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

type Stream = Box<dyn AsyncReadWrite>;

trait AsyncReadWrite: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncReadWrite for T {}

// ═══ 업데이트 잔해(.prev*) 회수 — 판정·행동 규칙 (P1b · Windows 전용 · 회귀 핀 대상) ═══
//
// 생성원은 설치기 두 곳뿐이다(src-tauri/nsis-hooks.nsh — 라인 대신 매크로·규약 이름으로 인용):
//   ① CYS_PLACE 배치 트랜잭션 ⑤(구 CYS_SWAP_IN_PLACE) — `<bin>.prev.exe` · `.prev2.exe` ·
//      `.prev3.exe` 고정 3칸 체인 + tick 슬롯 `<bin>.prev<GetTickCount>.exe`(숫자만 · 훅 잠금 규약 L3)
//   ② PREINSTALL 의 unlock-sweep(잠금 규약 L4·L5) — `<원본이름>.prev<rand>` (rand = Get-Random -Maximum 99999)
// 둘 다 "잠긴 파일을 죽이는 대신 이름을 비우는" 무중단 업데이트의 부산물이고, 그 뒷정리는
// **새 cysd 기동**이 진다(nsis-hooks.nsh L6).
//
// ★2026-08-26 T4-6 회귀에서 드러난 종전 설계의 결손:
//   삭제(remove_file)는 **매핑된 PE 이미지에 대해 반드시 실패**한다. 종전 코드는 그 실패를
//   무음 스킵했으므로("다음 기동이 마저 청소한다"), 홀더가 살아있는 한 잔해가 runtime 트리에
//   영구히 남고 스윕의 사후 상태가 비결정적이었다. 이 수리는 **삭제 실패를 무시하지 않고**
//   같은 볼륨 격리함으로 rename 해 완결시킨다 — 매핑된 이미지는 삭제는 거부돼도 **rename 은
//   허용**된다(설치기 unlock-sweep 이 이미 의존하는 Windows 특성이고, 매핑은 경로가 아니라
//   파일 오브젝트에 걸리므로 홀더 프로세스는 아무 영향을 받지 않는다).
//   ⇒ 사후 불변식: "부트 후 설치 트리(격리함 제외)에 잔해 0" 이 홀더 생존 여부와 무관하게 성립.
//
// ★W1(2026-08-29) 잔해 회수 **가드**: 위 규칙 전체는 "정식 파일 `<bin>.exe` 가 살아 있다"는
//   전제 위에서만 안전하다. 설치 도중 전원 차단·설치기 강제종료로 "정식 없음 + .prev 만 존재"가
//   되면, 이름 문법만 보는 스윕이 **유일한 동작본을 지운다**(T3 사고 계열 — CLI 영구 소실).
//   그래서 스윕 전에 가드(guard_canonical_binaries)가 cys·cysd·cys-app 3종의 정식 존재를
//   확인하고, 부재면 삭제 대신 복구(승격)·동결한다 — 규칙의 정의처는 plan_leftover_action(순수).
//   설치기가 배치 직전 단계에 만드는 `<bin>.new.exe`(W4-B)는 is_update_leftover 문법 **밖**이다
//   (설치 중 데몬 재부팅이 신본을 격리하면 안 되므로 의도적) — 가드의 명시 규칙이 전담한다.

/// 삭제 불가(=아직 매핑 중) 잔해를 모아두는 **설치 루트 하위** 격리 디렉토리 이름.
/// `runtime\` **밖**이어야 한다 — 격리의 목적이 runtime 트리를 결정론적으로 비우는 것이다.
/// 설치기 unlock-sweep 은 루트 **최상위 파일**만 보므로(하위 디렉토리 미스캔) 격리본이 다시
/// rename 대상이 되는 일도 없다.
#[cfg(any(windows, test))]
pub(crate) const UPDATE_TRASH_DIR: &str = ".cys-update-trash";

/// 한 부트에서 격리할 수 있는 잔해 상한 — 병리적 트리에서 부트가 길어지지 않게 한다.
#[cfg(any(windows, test))]
pub(crate) const MAX_QUARANTINE_PER_BOOT: usize = 500;

/// 업데이트 잔해 파일명 판정(순수 · 회귀 핀).
///
/// 종전 규칙은 `name.contains(".prev")` 였다 — `notes.preview.png` 같은 **사용자 파일**까지
/// 삭제 대상으로 삼는 과대매칭이다. 청소가 실패하는 결함을 고치면서 **범위를 넓히는 대신
/// 좁힌다**(오너 앵커 ④ — 살아있는 파일을 지우는 방향은 금지). 위 생성원 2종의 명명 규칙만
/// 매칭한다: 마지막 `.prev` 뒤가 (숫자*) 또는 (숫자* + `.exe`) 인 경우.
#[cfg(any(windows, test))]
pub(crate) fn is_update_leftover(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(i) = lower.rfind(".prev") else {
        return false;
    };
    let tail = &lower[i + ".prev".len()..];
    let digits_end = tail
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(tail.len());
    let rest = &tail[digits_end..];
    rest.is_empty() || rest == ".exe"
}

/// 격리본의 파일명(순수 · 회귀 핀). **결과 자체가 다시 `is_update_leftover` 를 만족해야 한다** —
/// 홀더가 죽은 뒤 다음 부트의 스윕이 같은 규칙으로 집어 삭제하는 것이 회수의 마지막 단계다.
/// `.prev<숫자>` 를 덧붙여 그 계약을 이름으로 강제한다(설치기 unlock-sweep 과 같은 형식).
#[cfg(any(windows, test))]
pub(crate) fn quarantine_file_name(orig: &str, stamp: u64, seq: usize) -> String {
    format!("{orig}.prev{stamp}{seq:03}")
}

// ── W1 부팅 잔해 회수 가드 — 정식(canonical) **동작본** 부재 시 잔해는 쓰레기가 아니라 복구
//    재료다(존재해도 <64KiB 절단본이면 부재로 센다 — plan_leftover_action 주석) ──
//
// 이 가드는 부팅 시퀀스에서 스윕보다 먼저, 소켓 서빙 **전에** 돈다 — 규칙이 틀리면 전 조직의
// CLI 가 죽는 자리다. 그래서 판정 전량을 순수 함수(plan_leftover_action)에 두고, 파일시스템
// 배선(guard_canonical_binaries)은 실행·동결만 한다(스윕과 같은 순수판정+배선 구조).

/// 가드 대상 3종 — 설치 루트($INSTDIR)에 정식 이름으로 놓이는 우리 바이너리 전부.
/// (runtime\ 밑 이미지는 아카이브 전개의 산물이라 `.new` 승격 개념이 없다 — 가드 범위 밖.)
#[cfg(any(windows, test))]
pub(crate) const GUARDED_BINS: [&str; 3] = ["cys", "cysd", "cys-app"];

/// 복구 재료로 믿을 최소 크기 64KiB — 설치기 배치 검증(nsis-hooks W4-B ④)·LASTDITCH 크기
/// 프로브와 같은 임계다.
/// `.new` 는 파일 **복사**의 산물이라 전원 차단 시 잘린 채 남을 수 있고, 잘린 파일을 정식으로
/// 승격하면 다음 부팅이 "정식 존재"로 오판해 **남은 진짜 재료(.prev)를 지운다** — 승격 실수가
/// 삭제 사고로 전이되는 유일한 경로라서, prev 에도 같은 문턱을 건다(정상 prev 는 rename 산물
/// = 원자적이라 잘릴 수 없으므로, 이 문턱이 거르는 것은 병리적 이력의 쓰레기뿐이다).
///
/// ★같은 문턱을 **정식 자신에게도** 건다(R1 라운드1 수리 · 2026-08-29): 새 PREINSTALL 은
/// 정식 3종을 스윕에서 제외하므로, 비잠금 경로에서는 **템플릿 File 추출이 정식을 제자리
/// truncate-write** 한다 — 그 도중의 전원 차단·취소는 0바이트/절단 정식을 남긴다. 절단 정식을
/// '존재'로 읽으면 판정이 SweepAll 로 흘러 살아있는 `.prev`·stale-good `.new` 전부(= 마지막
/// 동작본들)를 지운다. 그래서 정식은 존재가 아니라 **동작본(≥이 문턱)일 때만 존재**로 센다.
#[cfg(any(windows, test))]
pub(crate) const MIN_PROMOTABLE_BYTES: u64 = 64 * 1024;

/// ★R2 라운드2 수리 — 크기 프로브의 나머지 반쪽: **크기 통과 절단본**.
///
/// 64KiB 는 절단의 하한이지 상한이 아니다 — ~20MB 바이너리의 순차 truncate-write 는 어느
/// 지점에서 끊겨도 >99% 확률로 64KiB 를 넘긴 채 남는다(헤더는 온전, 후미 소실). 그 절단
/// 정식을 SweepAll('정식 건강')로 읽으면 스윕이 가족 prev(마지막 동작본)를 지운다 —
/// exit-4 기계의 재실행 + 전원차단 복합 시나리오에서 실증된 T3 계급 경로다.
///
/// 판정 결과 3값. **`Unknown`(측정 불능)은 통과가 아니다** — 재료가 걸린 자리에서는 Torn 과
/// 같이 '삭제 보류' 방향으로 접는다(측정 실패를 근거로 지우는 것도, 지나가는 것도 금지).
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanonicalProbe {
    /// PE 구조 검증 통과(모든 섹션의 원시 데이터 끝 ≤ 파일 크기) — 절단 반증 없음.
    Working,
    /// 구조적 절단 확정 — MZ/PE 서명 부재·섹션 0개(실행물에 불가)·섹션 원시 끝 > 파일 크기.
    Torn,
    /// 측정 불능 — 열기/읽기 실패, 또는 헤더가 4KiB 프리픽스 밖(비정형 레이아웃).
    Unknown,
}

/// PE 구조 절단 검사(순수) — 파일 프리픽스(≤4KiB)와 실측 파일 크기만으로 판정한다.
///
/// 원리: 순차 기록 중 끊긴 파일은 **헤더가 온전**하므로(먼저 써진다) 헤더가 주장하는 섹션
/// 원시 범위(`PointerToRawData + SizeOfRawData` 의 최댓값)와 실제 파일 크기를 대조하면
/// 후미 소실을 결정론으로 잡는다. 서명 오버레이(마지막 섹션 뒤 인증서 영역)만 잘린 파일은
/// 통과한다 — 그 파일은 로드 가능한 바이트가 전부 실재하므로 오탐이 아니다(정직한 한계).
/// VERSIONINFO 에 의존하지 않으므로 **구본(0.14.27 이하 · 리소스 부재 가능)에도 안전**하다
/// — GetDLLVersion 계 프로브가 여기 부적격인 이유가 그것이다(건강한 구본을 절단으로 오판).
#[cfg(any(windows, test))]
pub(crate) fn pe_extent_verdict(prefix: &[u8], file_size: u64) -> CanonicalProbe {
    fn u16_at(b: &[u8], off: usize) -> Option<u16> {
        b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32_at(b: &[u8], off: usize) -> Option<u32> {
        b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    // 호출 전제가 크기 프로브 통과(≥64KiB)이므로, 64B 도 못 읽힌 프리픽스는 그 자체가 병리다.
    if prefix.len() < 0x40 {
        return CanonicalProbe::Torn;
    }
    if &prefix[0..2] != b"MZ" {
        return CanonicalProbe::Torn;
    }
    let Some(e_lfanew) = u32_at(prefix, 0x3c) else {
        return CanonicalProbe::Torn;
    };
    let pe = e_lfanew as usize;
    // PE 헤더·섹션 테이블이 프리픽스 밖이면 파싱 불능 = Unknown (비정형이지 절단 증명이 아니다
    // — 실무 링커의 e_lfanew 는 0x80~0x200 대라 4KiB 프리픽스 안이 정상).
    let Some(sig) = prefix.get(pe..pe + 4) else {
        return CanonicalProbe::Unknown;
    };
    if sig != b"PE\0\0" {
        return CanonicalProbe::Torn;
    }
    let (Some(nsect), Some(optsz)) = (u16_at(prefix, pe + 6), u16_at(prefix, pe + 20)) else {
        return CanonicalProbe::Unknown;
    };
    // 섹션 0개는 실행물에 존재하지 않고, 96개 초과는 PE 스펙 위반 — 둘 다 쓰레기 확정.
    if nsect == 0 || nsect > 96 {
        return CanonicalProbe::Torn;
    }
    let table = pe + 24 + optsz as usize;
    let mut max_end: u64 = 0;
    for i in 0..nsect as usize {
        let ent = table + i * 40;
        let (Some(raw_size), Some(raw_ptr)) = (u32_at(prefix, ent + 16), u32_at(prefix, ent + 20))
        else {
            return CanonicalProbe::Unknown;
        };
        max_end = max_end.max(raw_ptr as u64 + raw_size as u64);
    }
    if max_end > file_size {
        CanonicalProbe::Torn
    } else {
        CanonicalProbe::Working
    }
}

/// PE 구조 절단 검사(배선) — 프리픽스 4KiB 읽기 + 크기 실측 후 순수 판정에 위임.
/// 부트 경로 비용: 크기 프로브를 통과한 정식(가족당 최대 1파일)에만 4KiB 읽기 1회.
#[cfg(any(windows, test))]
pub(crate) fn probe_pe_extents(path: &std::path::Path) -> CanonicalProbe {
    use std::io::Read;
    let Ok(md) = std::fs::metadata(path) else {
        return CanonicalProbe::Unknown;
    };
    let Ok(mut f) = std::fs::File::open(path) else {
        return CanonicalProbe::Unknown;
    };
    let mut buf = vec![0u8; 4096];
    let mut got = 0usize;
    while got < buf.len() {
        match f.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(_) => return CanonicalProbe::Unknown,
        }
    }
    pe_extent_verdict(&buf[..got], md.len())
}

/// 승격 후보(.prev 계열)의 관측값 — 판정의 입력. 순수 판정을 위해 파일시스템이 아니라 값으로
/// 받는다(Windows 전용 상황 "정식 소실"을 어느 OS 의 단위 테스트로도 박제하기 위함).
#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrevCandidate {
    pub name: String,
    /// epoch 초. 못 읽었으면 0 — '가장 오래됨'으로 접혀 mtime 을 아는 후보가 항상 이긴다(보수적).
    pub mtime: u64,
    pub size: u64,
}

/// 한 바이너리 가족에 대한 이번 부트의 행동 계획(순수 · 회귀 핀).
///
/// ★배선 실행 순서 계약: 삭제는 어떤 갈래에서든 **정식이 실재하게 된 뒤에만** 한다. 승격
///   rename 이 실패하면 계획이 무엇이었든 가족 전체를 동결한다 — "정식 부재인데 지운다"로
///   전이하는 분기가 코드 어디에도 없어야 이 가드가 성립한다.
///   **유일한 예외 = 절단 정식 자신**(`replace_canonical`): 그것은 재료가 아니라 승격 rename 의
///   장애물이고(Windows rename 은 실재하는 dest 에 실패한다), 동작본 재료를 손에 쥔 승격 갈래
///   에서만, 승격 **직전**에 치운다. 치우기가 거부되면 승격을 시도하지 않고 동결로 강등한다 —
///   재료 삭제는 여전히 정식(동작본)이 실재하게 된 뒤에만 한다.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LeftoverPlan {
    /// 정식이 **동작본**(≥64KiB)으로 존재 — 가족 잔해는 종전 규칙(스윕)이 지운다. `delete_new` 는
    /// 문법 밖 `<bin>.new` 의 명시 처분(정식이 있으니 그 신본은 남을 이유가 없는 배치 중단 흔적이다).
    SweepAll { delete_new: bool },
    /// 동작본 부재 — `<bin>.new`(≥64KiB) 를 정식으로 rename 승격. 성공 시 잔여 prev 는 스윕이 정리.
    /// `replace_canonical` = 절단 정식(존재하되 <64KiB)이 자리를 막고 있으니 승격 직전에 치우라.
    PromoteNew { replace_canonical: bool },
    /// 동작본 부재·쓸 만한 `.new` 없음 — `source`(최신 mtime 의 승격 가능 prev)를 정식으로 rename
    /// 승격. `delete_new` = 미달(잘린) `.new` 의 처분 지시 — 단 **승격 성공 후에만**(위 계약).
    /// `replace_canonical` 은 PromoteNew 와 동일.
    PromotePrev { source: String, delete_new: bool, replace_canonical: bool },
    /// 동작본 부재 + 가족 파일 자체가 하나도 없음(절단 정식도 없음) — 지킬 것도 고칠 것도 없다
    /// (개발 트리·미설치 바이너리의 정상 상태). **조용히** 지나간다 — 매 부팅 우는 배너는 이
    /// 파일이 없애온 실패다.
    NothingToDo,
    /// 동작본 부재 + 재료는 있으나 전부 승격 부적격(미달 크기) — **아무것도 지우지 않는다**.
    /// 가족 전체 무접촉 동결 + loud. 잘린 재료도, 절단 정식도 보존한다(다음 설치·수동 복구의
    /// 단서 — 절단 정식은 재료가 생겨야만 치울 가치가 있다).
    Hold,
    /// ★R2 라운드2 — 정식이 크기 프로브(≥64KiB)는 통과했으나 **PE 구조 검사가 절단 반증에
    /// 실패**(Torn/Unknown)했고, 승격 가능 재료가 스윕에 걸려 있다: **아무것도 지우지 않는다**
    /// (스윕 위임 금지 · `.new` 삭제 금지 · 정식 교체도 안 한다 — 프로브는 삭제 보류의 근거이지
    /// 정식 삭제의 근거로는 쓰지 않는다. 재설치가 오라클로 정식을 재배치하는 것이 치유 경로다).
    /// 가족 전체 무접촉 동결 + loud. 재료가 안 걸린 자리에서는 이 판정을 내리지 않는다(크기
    /// 단독 폴백 — 구본·비정형 PE 오탐으로 매 부팅 우는 배너를 만들지 않기 위한 스코프 축소).
    HoldSuspectCanonical,
}

/// **판정의 정의처(순수).** 정식 크기(None=부재)·정식 구조 프로브 · `.new` 크기 · prev 후보들
/// → 이번 부트의 행동.
///
/// ★정식은 `is_file` 존재가 아니라 **크기로** 받는다(R1 라운드1 수리): 절단 정식(<64KiB)을
///   '존재'로 읽으면 SweepAll 이 마지막 동작본(.prev·stale-good `.new`)을 지운다. 절단 정식은
///   '부재 + 자리 막힘(replace_canonical)'으로 판정한다.
/// ★크기 통과 절단본(R2 라운드2): 크기 프로브를 통과한 정식이라도, **승격 가능 재료가 스윕에
///   걸려 있고** PE 구조 프로브가 절단을 반증하지 못하면(Torn/Unknown — 측정 불능은 통과가
///   아니다) SweepAll 대신 HoldSuspectCanonical 로 접는다 — 유일하게 파괴적인 갈래(재료 삭제)
///   앞에서만 더 센 프로브를 요구하고, 재료가 안 걸린 자리는 종전 크기 단독 판정을 유지한다
///   (구본은 VERSIONINFO 가 없을 수 있어 구조 프로브만이 구본-안전하다 — pe_extent_verdict 주석).
#[cfg(any(windows, test))]
pub(crate) fn plan_leftover_action(
    canonical_size: Option<u64>,
    canonical_probe: CanonicalProbe,
    new_size: Option<u64>,
    prevs: &[PrevCandidate],
) -> LeftoverPlan {
    if canonical_size.is_some_and(|s| s >= MIN_PROMOTABLE_BYTES) {
        let material_at_stake = new_size.is_some_and(|s| s >= MIN_PROMOTABLE_BYTES)
            || prevs.iter().any(|p| p.size >= MIN_PROMOTABLE_BYTES);
        if material_at_stake && canonical_probe != CanonicalProbe::Working {
            return LeftoverPlan::HoldSuspectCanonical;
        }
        return LeftoverPlan::SweepAll { delete_new: new_size.is_some() };
    }
    // 이 아래는 전부 "동작본 부재". 절단 정식이 있으면 승격 갈래에 자리 비우기를 지시한다.
    let replace_canonical = canonical_size.is_some();
    if new_size.is_some_and(|s| s >= MIN_PROMOTABLE_BYTES) {
        return LeftoverPlan::PromoteNew { replace_canonical };
    }
    // 최신 mtime 우선 — 가장 마지막까지 정식 자리에 있었던 본이 최신이다. 동률은 이름으로 깨서
    // 부트 간 순서를 결정론으로 고정한다(read_dir 순서 의존 금지 — 격리함 유계 패스와 같은 규율).
    let best = prevs
        .iter()
        .filter(|p| p.size >= MIN_PROMOTABLE_BYTES)
        .max_by(|a, b| a.mtime.cmp(&b.mtime).then_with(|| a.name.cmp(&b.name)));
    if let Some(p) = best {
        return LeftoverPlan::PromotePrev {
            source: p.name.clone(),
            delete_new: new_size.is_some(),
            replace_canonical,
        };
    }
    if canonical_size.is_none() && new_size.is_none() && prevs.is_empty() {
        LeftoverPlan::NothingToDo
    } else {
        LeftoverPlan::Hold
    }
}

/// `<bin>` 가족의 잔해인가(순수) — `is_update_leftover` 문법 위에 "누구의 것인가"를 얹는다.
/// 마지막 `.prev` 앞 줄기가 정확히 `<bin>` 또는 `<bin>.<ext>` 인 것만 가족이다:
///   체인 슬롯 `cys.prev.exe`·`cys.prev2.exe`(줄기 cys) · unlock-sweep `cys.exe.prev4213`
///   (줄기 cys.exe) · W4-B tick 슬롯 `cys.prev<틱>.exe`(줄기 cys). 정확 일치라 `cys` 가족이
///   `cys-app.prev.exe`·`cysd.prev.exe` 를 삼키는 접두 오염은 구조적으로 불가능하다.
#[cfg(any(windows, test))]
pub(crate) fn is_family_leftover(name: &str, bin: &str, ext: &str) -> bool {
    if !is_update_leftover(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let Some(i) = lower.rfind(".prev") else {
        return false;
    };
    let stem = &lower[..i];
    let bin_l = bin.to_ascii_lowercase();
    stem == bin_l || stem == format!("{bin_l}.{}", ext.to_ascii_lowercase())
}

/// 가드 계수 — 로그(guard_log_lines)와 테스트 핀의 관측 지점. 동결의 계수·고지 소유자는 스윕이
/// 아니라 가드다(스윕의 hold 스킵은 무계수 — 계수 소유자가 하나여야 정직하다, 격리함 규율과 동형).
#[cfg(any(windows, test))]
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct GuardStats {
    /// (정식 이름, 재료 이름) — 정식 부재를 rename 승격으로 복구했다. **항상 loud**.
    pub promoted: Vec<(String, String)>,
    /// (정식 이름, 시도한 재료 이름) — 승격 rename 실패. 가족 전체 무접촉 동결. **항상 loud**.
    pub promote_failed: Vec<(String, String)>,
    /// (정식 이름, 보존한 가족 파일 수) — 정식 부재 + 승격 가능 재료 전무. 무행동. **항상 loud**.
    pub held: Vec<(String, usize)>,
    /// 정식 존재(승격 성공 직후 포함) 하에 지운 `<bin>.new.<ext>` 수 — 문법 밖 명시 규칙의
    /// 삭제 경로. info(배치 중단 흔적 청소 — 조치 불요).
    pub deleted_new: usize,
    /// 동작본 승격 직전에 치운 **절단 정식**(<64KiB · 전원 차단 truncate-write 잔해) 수.
    /// 유일한 다른 삭제 경로 — 침묵 금지 규율에 따라 계수한다(info: 같은 가족의 promoted loud
    /// 가 사건 자체는 이미 알리고, 이 줄은 "정식 자리에 있던 것이 쓰레기였다"를 사후 판독에 남긴다).
    pub truncated_removed: usize,
    /// (정식 이름, 보존한 재료 파일 수) — ★R2 라운드2: 크기 통과 정식의 PE 구조 검사 실패
    /// (절단 의심) + 승격 가능 재료가 걸린 자리 → 가족 전체 무접촉 동결. **항상 loud**.
    pub suspect_held: Vec<(String, usize)>,
}

/// 동결: 가족 잔해 전체를 스윕이 건너뛸 집합에 넣는다(`.new` 는 문법 밖이라 스윕이 원래 못 본다).
#[cfg(any(windows, test))]
fn freeze_family(
    hold: &mut std::collections::HashSet<std::path::PathBuf>,
    dir: &std::path::Path,
    family: &[PrevCandidate],
) {
    for c in family {
        hold.insert(dir.join(&c.name));
    }
}

/// 가드 배선 — 설치 루트 **최상위**만 본다(정식·`.new`·가족 prev 는 전부 루트에 놓인다: 체인
/// 슬롯도 unlock-sweep 도 루트만 만든다). 반환값은 스윕이 건너뛸 동결 경로 집합.
///
/// `remove`·`promote`·`probe` 를 주입받는 이유는 스윕과 같다: Windows 전용 실패 분기(잠긴
/// 대상의 rename 거부 등)를 타 OS 의 단위 테스트에서 결정론으로 재현한다. 참고로 승격 rename
/// 은 매핑 중인(실행 중인) 옛 본이 .prev 를 붙들고 있어도 성공한다 — 매핑은 경로가 아니라 파일
/// 오브젝트에 걸린다(파일 상단 주석의 unlock-sweep 이 의존하는 그 Windows 특성).
/// `probe` = 크기 프로브 통과 정식의 PE 구조 절단 검사(실배선 = probe_pe_extents) — 크기
/// 프로브 미달·부재 정식에는 호출되지 않는다(그 갈래는 종전 판정 그대로).
#[cfg(any(windows, test))]
pub(crate) fn guard_canonical_binaries(
    dir: &std::path::Path,
    ext: &str,
    remove: &mut dyn FnMut(&std::path::Path) -> bool,
    promote: &mut dyn FnMut(&std::path::Path, &std::path::Path) -> bool,
    probe: &mut dyn FnMut(&std::path::Path) -> CanonicalProbe,
    stats: &mut GuardStats,
) -> std::collections::HashSet<std::path::PathBuf> {
    let mut hold = std::collections::HashSet::new();
    // 루트 잔해를 한 번만 훑어 두고 가족별로 나눈다(가족당 재스캔 금지 — 부트 경로다).
    // DirEntry::metadata 는 심볼릭링크를 따라가지 않으므로 링크는 is_file 에서 탈락한다
    // (링크 너머의 살아있는 파일이 승격 rename 으로 이동되는 경로 차단 — 오너 앵커 ④).
    let mut root_leftovers: Vec<PrevCandidate> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if !md.is_file() {
                continue; // 디렉토리(격리함 포함)·링크는 가드의 관심 밖
            }
            let p = e.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_update_leftover(name) {
                continue;
            }
            let mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            root_leftovers.push(PrevCandidate {
                name: name.to_string(),
                mtime,
                size: md.len(),
            });
        }
    }
    for bin in GUARDED_BINS {
        let canonical_name = format!("{bin}.{ext}");
        let new_name = format!("{bin}.new.{ext}");
        let canonical = dir.join(&canonical_name);
        // 존재가 아니라 크기 — 절단 정식(truncate-write 중 사망)을 '존재'로 읽으면 SweepAll 이
        // 마지막 동작본을 지운다(R1 라운드1 수리 · MIN_PROMOTABLE_BYTES 주석).
        let canonical_size = std::fs::metadata(&canonical)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len());
        // PE 구조 프로브는 크기 프로브 통과분에만 건다(비용·오탐 스코프 축소 — plan 주석).
        // 통과 못 한 정식의 값은 판정에서 소비되지 않으므로 Working 이 무해한 기본값이다.
        let canonical_probe = if canonical_size.is_some_and(|s| s >= MIN_PROMOTABLE_BYTES) {
            probe(&canonical)
        } else {
            CanonicalProbe::Working
        };
        let new_path = dir.join(&new_name);
        let new_size = std::fs::metadata(&new_path)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len());
        let family: Vec<PrevCandidate> = root_leftovers
            .iter()
            .filter(|c| is_family_leftover(&c.name, bin, ext))
            .cloned()
            .collect();
        match plan_leftover_action(canonical_size, canonical_probe, new_size, &family) {
            LeftoverPlan::NothingToDo => {}
            LeftoverPlan::SweepAll { delete_new } => {
                // 정식이 살아 있으니 가족 prev 는 스윕 관할로 되돌린다(무동결). `.new` 만 여기서
                // 지운다. 삭제 실패는 조용히 둔다 — 문법 밖이라 스윕도 못 보는 무해 잔류물이고,
                // 잠겨 있다면 설치기가 진행 중이라는 뜻이라 다투지 않는 쪽이 안전하다(다음 설치의
                // 배치 단계가 어차피 지운다 — W4-B ②).
                if delete_new && remove(&new_path) {
                    stats.deleted_new += 1;
                }
            }
            LeftoverPlan::PromoteNew { replace_canonical } => {
                // 절단 정식은 재료가 아니라 승격 rename 의 장애물이다(Windows rename 은 실재하는
                // dest 에 실패) — 동작본 재료를 손에 쥔 지금만, 승격 **직전**에 치운다. 치우기가
                // 거부되면(잠금 등) 승격을 시도하지 않고 동결로 강등한다(실행 순서 계약의 예외 조항).
                if replace_canonical && !remove(&canonical) {
                    stats.promote_failed.push((canonical_name, new_name));
                    freeze_family(&mut hold, dir, &family);
                } else {
                    if replace_canonical {
                        stats.truncated_removed += 1;
                    }
                    if promote(&new_path, &canonical) {
                        stats.promoted.push((canonical_name, new_name));
                        // 잔여 prev 는 정식이 실재하게 됐으므로 스윕이 종전 규칙으로 정리한다(무동결).
                    } else {
                        stats.promote_failed.push((canonical_name, new_name));
                        freeze_family(&mut hold, dir, &family);
                    }
                }
            }
            LeftoverPlan::PromotePrev { source, delete_new, replace_canonical } => {
                let src = dir.join(&source);
                // 절단 정식 처리는 PromoteNew 와 동일(위 주석).
                if replace_canonical && !remove(&canonical) {
                    stats.promote_failed.push((canonical_name, source));
                    freeze_family(&mut hold, dir, &family);
                } else {
                    if replace_canonical {
                        stats.truncated_removed += 1;
                    }
                    if promote(&src, &canonical) {
                        stats.promoted.push((canonical_name, source));
                        // ★정식이 이제 실재한다 — 그때만 미달 `.new` 를 처분한다(실행 순서 계약).
                        if delete_new && remove(&new_path) {
                            stats.deleted_new += 1;
                        }
                    } else {
                        stats.promote_failed.push((canonical_name, source));
                        freeze_family(&mut hold, dir, &family);
                    }
                }
            }
            LeftoverPlan::Hold => {
                // 절단 정식·미달 `.new` 도 보존 계수에 넣는다 — held 의 둘째 값은 "무접촉으로
                // 남긴 가족 파일 수"다(계수 소유자 단일 규율).
                stats.held.push((
                    canonical_name,
                    family.len()
                        + usize::from(new_size.is_some())
                        + usize::from(canonical_size.is_some()),
                ));
                freeze_family(&mut hold, dir, &family);
            }
            LeftoverPlan::HoldSuspectCanonical => {
                // ★R2 라운드2 — 크기 통과 절단 의심 정식: 재료가 걸린 자리이므로 스윕 위임
                // 대신 전량 무접촉 동결. `.new` 는 문법 밖이라 동결 불요(SweepAll 의 delete_new
                // 가 유일한 삭제 경로인데 그 갈래로 가지 않는 것 자체가 보존이다). 정식은
                // 건드리지 않는다 — 프로브는 재료 삭제를 멈추는 근거이지 정식을 지울 근거가
                // 아니다(치유 = 재설치의 오라클 재배치 또는 다음 부팅 재판정).
                stats.suspect_held.push((
                    canonical_name,
                    family.len() + usize::from(new_size.is_some()),
                ));
                freeze_family(&mut hold, dir, &family);
            }
        }
    }
    hold
}

/// 가드 결과를 로그 줄로 환원한다(순수 · leftover_log_lines 계열 — 같은 stderr 채널로 흘러간다.
/// 신규 이벤트 타입은 만들지 않는다 — EVENT_CONTRACT 밖 타입은 거부되는 계약).
/// 복구·동결·실패는 전부 **loud** 다: 정식 부재는 "직전 설치가 도중에 죽었다"는 뜻이라 사용자
/// 조치(설치기 재실행)가 실재한다 — "조치 가능한 이상만 ⚠"라는 이 파일의 등급 규율에 부합한다.
#[cfg(any(windows, test))]
pub(crate) fn guard_log_lines(stats: &GuardStats) -> Vec<(LeftoverLog, String)> {
    let mut out = Vec::new();
    for (canonical, source) in &stats.promoted {
        out.push((
            LeftoverLog::Loud,
            format!(
                "[cysd] ⚠ 부팅 복구: 정식 {canonical} 동작본 부재 → {source} 를 rename 승격해 \
                 재건했다 — 직전 업데이트가 중단된 흔적이다. 설치기를 다시 실행해 최신본으로 \
                 마무리하라"
            ),
        ));
    }
    for (canonical, source) in &stats.promote_failed {
        out.push((
            LeftoverLog::Loud,
            format!(
                "[cysd] ⚠ 정식 {canonical} 동작본 부재·복구 승격 실패({source} 를 정식 자리에 \
                 앉히지 못함 — rename/자리 비우기 거부) — 복구 재료 보존을 위해 가족 잔해를 \
                 무접촉 동결했다. 다음 기동이 재시도한다"
            ),
        ));
    }
    for (canonical, kept) in &stats.held {
        out.push((
            LeftoverLog::Loud,
            format!(
                "[cysd] ⚠ 정식 {canonical} 동작본 부재 + 승격 가능한 복구 재료 전무 — 아무것도 \
                 지우지 않는다(가족 파일 {kept}개 무접촉 보존). 설치기를 다시 실행해 복구하라"
            ),
        ));
    }
    for (canonical, kept) in &stats.suspect_held {
        out.push((
            LeftoverLog::Loud,
            format!(
                "[cysd] ⚠ 정식 {canonical} 이 크기 프로브(≥64KiB)는 통과했으나 PE 구조 검사에 \
                 실패했다(절단 의심 — 섹션 원시 데이터가 파일 크기를 초과/헤더 판독 불능). 승격 \
                 가능한 복구 재료가 걸려 있어 아무것도 지우지 않는다(재료 {kept}개 무접촉 동결). \
                 설치기를 다시 실행해 정식을 재배치하라"
            ),
        ));
    }
    if stats.deleted_new > 0 {
        out.push((
            LeftoverLog::Info,
            format!(
                "[cysd] update leftovers: 정식 존재 확인 후 배치 중단 흔적 .new 신본 {}건 삭제",
                stats.deleted_new
            ),
        ));
    }
    if stats.truncated_removed > 0 {
        out.push((
            LeftoverLog::Info,
            format!(
                "[cysd] update leftovers: 절단 정식(truncate-write 중단 잔해 <64KiB) {}건을 동작본 \
                 승격 직전에 제거",
                stats.truncated_removed
            ),
        ));
    }
    out
}

/// 스윕 계수 — 로그(침묵 금지)와 테스트 핀의 관측 지점.
#[cfg(any(windows, test))]
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SweepStats {
    /// 삭제 성공(홀더 없음).
    pub removed: usize,
    /// 삭제 실패 → 격리함으로 rename 성공(홀더 생존 · runtime 트리에서는 사라짐).
    pub quarantined: usize,
    /// 삭제도 격리도 실패 — **살아있는 설치 트리에 잔해가 그대로 남는 유일한 경우**.
    /// 격리함 **안**의 미회수분은 여기에 섞이지 않는다(그건 `TrashBoundStats::remaining`).
    /// 이 값이 0 이 아니면 봉쇄 자체가 실패한 것이므로 **무조건 loud**.
    pub stuck: usize,
    /// 격리는 됐는데 **격리 시각(체류시계)을 심지 못한** 항목 수 — `set_quarantine_stamp` 실패.
    /// 봉쇄는 성공했고 그 항목은 나이 축에서 '신선'으로 접히므로 지금 할 조치가 없다 = **info**.
    /// 침묵하지는 않는다: 나이 승격이 그만큼 늦어지는 사실은 로그에 남아야 사후 진단이 된다.
    pub stamp_failed: usize,
}

/// 격리 시각을 **격리본 자신에게 심는다** — 유계의 나이 축이 재는 것은 파일 *내용*의 나이가
/// 아니라 **격리함 체류시간**이기 때문이다.
///
/// ★없으면 나이 축의 입력이 통째로 틀린다: 격리는 `fs::rename` 이라 원본 mtime 이 그대로
///   보존되는데, 격리 대상의 대종인 runtime PE 이미지는 업스트림 아카이브(PortableGit·Python
///   embeddable 등)에서 풀린 것이라 **수개월 전 mtime** 을 갖는다. 그 값을 나이로 읽으면 격리되는
///   순간 이미 14일 상한을 넘겨 있어 **업데이트 직후 첫 부팅부터** ⚠ 가 뜬다 — 이 수리가 없애려던
///   오탐 배너 클래스 그 자체다(CI 실측: 체류 ~7분인데 aged 8건).
///
/// ★같은 값으로 다시 부르면 **멱등 no-op** 이다. `bound_update_trash` 가 이 성질을 이용해
///   "지금 읽은 mtime 이 우리가 심은 스탬프인가"를 값 변경 없이 되묻는다(그쪽 나이 축 주석 참조).
///
/// Windows 에서 접근권을 `FILE_WRITE_ATTRIBUTES` 로 **좁혀** 여는 것이 load-bearing 이다:
/// 격리본은 아직 홀더가 이미지로 매핑 중인 파일이라 `GENERIC_WRITE` 로는 공유 위반으로 열리지
/// 않는다(로더는 `FILE_SHARE_READ|FILE_SHARE_DELETE` 로 연다). 시각 기록은 데이터 접근이 아니라
/// **속성** 접근이라 공유 모드 검사에 걸리지 않으므로, 잠긴 이미지에도 스탬프가 박힌다.
#[cfg(any(windows, test))]
fn set_quarantine_stamp(path: &std::path::Path, secs: u64) -> bool {
    let Some(t) = std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(secs)) else {
        return false;
    };
    let times = std::fs::FileTimes::new().set_modified(t);
    open_for_stamp(path)
        .and_then(|f| f.set_times(times))
        .is_ok()
}

/// 시각 기록 전용 open — 데이터 쓰기 권한을 요구하지 않는다(위 주석의 공유 위반 회피).
#[cfg(windows)]
fn open_for_stamp(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x0000_0100;
    const FILE_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004; // READ|WRITE|DELETE
    std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .share_mode(FILE_SHARE_ALL)
        .open(path)
}

/// 타 OS(=단위 테스트 레인)에는 속성 전용 접근권이 없다 — 쓰기 열기로 같은 능력을 대표한다.
#[cfg(all(not(windows), test))]
fn open_for_stamp(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().write(true).open(path)
}

/// 설치 트리를 재귀 순회하며 업데이트 잔해를 회수한다(삭제 → 실패 시 격리).
///
/// `remove`·`relocate` 를 주입받는 이유는 Windows 전용 실패 분기(=매핑된 이미지 삭제 거부)를
/// 다른 OS 의 단위 테스트에서 결정론으로 재현하기 위함이다(실기기 재현 불가 경로의 박제).
/// 디렉토리는 삭제 대상이 아니다(설치기는 파일만 rename 한다) — 재귀만 한다.
///
/// ★격리함(`trash`)은 **통째로 건너뛴다** — 소유자가 하나여야 계수가 정직해진다.
///   격리함 안의 회수(=삭제 재시도)·유계·승격은 전부 `bound_update_trash` 가 진다.
///   종전에는 스윕이 격리함 안에서도 삭제를 시도하고 실패분을 `stuck` 에 섞었는데, 그 탓에
///   "봉쇄 실패(살아있는 트리에 잔해 잔존)"와 "봉쇄 성공 후 정상 대기"가 같은 계수로 합쳐져
///   같은 ⚠ 경고를 냈다 — 조치할 것이 없는데 부팅마다 울리는 오탐 배너 클래스의 재발이다.
///
/// ★`hold` 는 W1 가드가 동결한 복구 재료(정식 부재 가족의 잔해)의 경로 집합 — **무접촉으로
///   건너뛴다**. 계수도 남기지 않는다: 동결의 계수·고지 소유자는 가드(GuardStats)다(위와 같은
///   소유자 단일화 규율). 가드가 없던 종전 계약은 빈 집합을 넘기는 것과 동치다.
#[cfg(any(windows, test))]
pub(crate) fn sweep_update_leftovers(
    dir: &std::path::Path,
    depth: u8,
    trash: &std::path::Path,
    stamp: u64,
    hold: &std::collections::HashSet<std::path::PathBuf>,
    remove: &mut dyn FnMut(&std::path::Path) -> bool,
    relocate: &mut dyn FnMut(&std::path::Path, &std::path::Path) -> bool,
    stats: &mut SweepStats,
) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return; // 권한·경로 문제로 못 읽는 서브트리는 종전과 동일하게 통째 skip
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            // 격리함 서브트리는 재귀조차 하지 않는다 — 재격리(무한 이동)·이중 삭제 시도 원천 차단.
            if p == trash {
                continue;
            }
            sweep_update_leftovers(&p, depth - 1, trash, stamp, hold, remove, relocate, stats);
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_update_leftover(name) {
            continue;
        }
        if hold.contains(&p) {
            // W1 가드가 동결한 복구 재료(정식 부재 가족) — 이번 부트는 무접촉. 계수도 없다:
            // 동결의 계수·고지는 가드(GuardStats.held)가 이미 졌다(소유자 단일화).
            continue;
        }
        if remove(&p) {
            stats.removed += 1;
            continue;
        }
        if stats.quarantined >= MAX_QUARANTINE_PER_BOOT {
            stats.stuck += 1;
            continue;
        }
        let dest = trash.join(quarantine_file_name(name, stamp, stats.quarantined));
        if relocate(&p, &dest) {
            stats.quarantined += 1;
            // ★격리 시각을 격리본에 심는다 — 나이 축의 입력을 '내용 mtime'에서 **체류시간**으로
            //   바꾸는 지점이다(rename 은 원본 mtime 을 보존하므로 심지 않으면 남의 시각을 읽는다).
            //   실패는 **신선한 쪽으로** 접는다: 등급은 info 이고, 판정 쪽 접힘은
            //   `bound_update_trash` 의 나이 축이 진다(스탬프 실패가 조기 경고를 만드는 방향 금지).
            if !set_quarantine_stamp(&dest, stamp) {
                stats.stamp_failed += 1;
            }
        } else {
            stats.stuck += 1;
        }
    }
}

// ── 격리함 유계(bound) 정책 ────────────────────────────────────────────────────
//
// 격리는 runtime 트리를 결정론적으로 비우지만, **홀더가 끝내 죽지 않는 세션**에서 업데이트가
// 반복되면 매 세대의 잔해가 격리함에 새로 쌓인다(같은 이름이 아니라 매번 새 파일 오브젝트다).
// 회수의 유일한 기전은 "홀더가 죽은 뒤의 삭제"이고 그건 우리가 앞당길 수 없으므로, 유계 장치는
// ①회수 가능한 것은 매 부트 전량 회수하고 ②회수 불가분을 **계산에서 빼지 않고** 그대로 세어
// ③상한을 넘는 순간 사람에게 소리내어 알리는 것으로 성립한다. 상한 초과를 조용히 삼키면
// 무한 성장이 은폐된다 — 그것이 이 장치가 막는 실패다.
//
// ★안전 경계(오너 앵커 ④): 이 장치는 **우리가 만든 격리함 한 디렉토리의, 우리가 붙인 이름
//   규칙에 맞는 정규 파일**만 만진다. 재귀하지 않고(격리는 항상 격리함 루트에 평평하게 놓는다),
//   디렉토리·심볼릭링크는 건드리지 않으며, 격리함 밖으로는 어떤 삭제도 넓히지 않는다.

/// **나이 상한 14일.** 재는 축은 파일 *내용*의 나이가 아니라 **격리함 체류시간**이다
/// (입력은 격리 순간 `set_quarantine_stamp` 이 심는 시각 — 그 함수 주석이 왜인지를 진다).
/// 격리본이 남아있다는 것은 그 파일 오브젝트를 매핑한 홀더가 아직 살아있다는
/// 뜻이다(홀더가 죽으면 다음 부트의 회수가 즉시 지운다). 데스크톱 세션이 재부팅 없이 2주를
/// 넘겨 같은 이미지를 붙들고 있는 것은 정상 범위 밖이므로, 14일을 넘긴 격리본은 "홀더 문제가
/// 아닌 다른 원인(권한·ACL·백신 잠금)" 신호로 보고 승격 사유로 삼는다.
#[cfg(any(windows, test))]
pub(crate) const TRASH_MAX_AGE_SECS: u64 = 14 * 24 * 60 * 60;

/// **개수 상한 64.** 한 업데이트 세대가 남기는 잔해는 루트 체인 3칸 + unlock-sweep 이 훑는
/// runtime 이미지 몇 개 규모다(T4-6 실측 9개). 64 는 그런 세대가 일곱 번 누적되도록 **한 번도**
/// 회수되지 않은 상태 — "정상 대기 중"이라는 설명이 더는 성립하지 않는 지점이다.
/// ※ 이 축이 재는 것은 세대 수가 아니라 **현재 점유**다. 한 번의 병리적 업데이트가 단숨에
///   64 를 넘겨도 발화하는데, 그것도 정당한 신호다(잠긴 이미지 64개 이상은 그 자체로 이상).
///   홀더가 죽으면 다음 부트의 회수로 0 에 수렴하며 경고도 함께 사라진다 — 자기해소형 경고다.
#[cfg(any(windows, test))]
pub(crate) const TRASH_MAX_ENTRIES: usize = 64;

/// **총 바이트 상한 512 MiB.** 격리 대상의 대종은 runtime PE 이미지(msys-2.0.dll·python313.dll·
/// bash.exe 등 수 MB 단위)다. 개수 상한과 **독립**으로 두는 이유는 소수의 거대 파일이 개수
/// 상한을 우회하는 경로를 막기 위함이고, 512 MiB 는 사용자가 디스크 압박을 체감하기 시작하는
/// 규모다.
#[cfg(any(windows, test))]
pub(crate) const TRASH_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// **한 부트의 회수 시도 예산 2000건.** 병리적으로 커진 격리함에서 부트가 길어지지 않게 한다.
/// 예산은 **오래된 것부터** 쓰고(정렬이 여기서 load-bearing 이다), 예산 밖 항목도 잔존 계수·
/// 바이트에는 **그대로 포함**한다 — 안 세면 무한 성장이 숨는다.
/// 한 부트의 격리 상한(`MAX_QUARANTINE_PER_BOOT` = 500)보다 크게 잡아, 직전 부트가 최대로
/// 격리한 뒤라도 다음 부트가 그 전량에 회수를 시도할 수 있게 한다(예산이 병목이 되지 않는다).
#[cfg(any(windows, test))]
pub(crate) const TRASH_MAX_RECLAIM_PER_BOOT: usize = 2_000;

/// 격리함 유계 패스의 계수 — 로그 등급 판정과 테스트 핀의 관측 지점.
#[cfg(any(windows, test))]
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TrashBoundStats {
    /// 삭제 성공 = 회수 완료(홀더 사망). 격리함이 줄어드는 **유일한** 경로.
    pub reclaimed: usize,
    /// 패스 종료 후 격리함에 남은 항목 수 — 회수 실패분·예산 밖 항목을 **전부 포함**한다.
    pub remaining: usize,
    /// 남은 항목의 총 바이트.
    pub remaining_bytes: u64,
    /// 나이 상한(`TRASH_MAX_AGE_SECS`) 초과인데 회수도 못한 항목 수 — 승격 사유.
    pub aged_stuck: usize,
    /// 회수 시도 예산(`TRASH_MAX_RECLAIM_PER_BOOT`)을 넘겨 이번 부트에 손대지 못한 항목 수.
    pub deferred: usize,
}

#[cfg(any(windows, test))]
impl TrashBoundStats {
    /// 평시(=정상 대기) 대 이상(=사람이 봐야 함)의 판정. **이 함수 하나가 경고 등급의 정의처다.**
    ///
    /// 격리함 안의 미회수분은 그 자체로는 이상이 아니다 — 봉쇄가 성공했고 홀더가 죽기를 기다리는
    /// 설계된 상태이며, 사용자가 취할 조치가 없다. 조치할 것이 없는데 부팅마다 ⚠ 를 띄우면
    /// 경고의 신호가치가 죽는다. 그래서 승격은 **유계가 깨졌을 때만** 한다:
    ///   ① 개수 상한 초과 ② 총 바이트 상한 초과 ③ 나이 상한 초과 미회수분 존재.
    /// 셋 다 실측 가능한 축이고, 셋 중 하나라도 참이면 "대기"로는 설명되지 않는 상태다.
    pub fn over_bound(&self) -> bool {
        self.remaining > TRASH_MAX_ENTRIES
            || self.remaining_bytes > TRASH_MAX_BYTES
            || self.aged_stuck > 0
    }
}

/// 격리함을 회수·유계한다. 스윕 **뒤**에 돌아야 이번 부트에 새로 격리된 것까지 계산에 든다.
///
/// 계약:
/// - 대상은 `trash` **직속**의 정규 파일 중 `is_update_leftover` 를 만족하는 이름뿐이다
///   (격리본은 `quarantine_file_name` 계약상 항상 이 규칙을 만족한다 — 회귀 핀 있음).
///   규칙 밖 파일·디렉토리·심볼릭링크는 **읽지도 지우지도 않는다**.
/// - 오래된 것부터 처리한다. 예산이 모자라면 오래된 쪽이 먼저 회수되고 새 쪽이 다음 부트로 밀린다.
/// - 삭제 실패·예산 밖 항목은 `remaining`/`remaining_bytes` 에 그대로 남는다(성장 은폐 금지).
/// - "나이 초과분 강제 삭제 시도"는 별도 분기가 아니라 **전건 시도의 부분집합**이다 — 매 부트
///   모든 항목에 삭제를 시도하므로 나이 초과분은 반드시 시도된다. 나이 축은 그 시도가 **실패**
///   했을 때의 등급(승격)을 정한다.
#[cfg(any(windows, test))]
pub(crate) fn bound_update_trash(
    trash: &std::path::Path,
    now_secs: u64,
    remove: &mut dyn FnMut(&std::path::Path) -> bool,
    stats: &mut TrashBoundStats,
) {
    // ★격리함은 **우리가 만든 실제 디렉토리**여야 한다. 심볼릭링크·정션이면 삭제가 링크 너머의
    //   남의 트리로 새어나간다(오너 앵커 ④ — 살아있는 파일 삭제 금지). symlink_metadata 는 링크를
    //   따라가지 않으므로 여기서 정확히 갈린다. 링크면 회수를 포기한다 —
    //   "못 지우고 남는 것"은 다음 부트가 재시도할 수 있지만, "잘못 지운 것"은 되돌릴 수 없다.
    if !std::fs::symlink_metadata(trash).is_ok_and(|m| m.file_type().is_dir()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(trash) else {
        return; // 격리함 없음 = 유계 대상 없음(정상 · 대다수 부트가 여기)
    };
    // (mtime, size, path). DirEntry::metadata 는 심볼릭링크를 따라가지 않는다 — 링크는 is_file
    // 이 false 가 되어 여기서 탈락한다(링크 너머의 살아있는 파일을 지우는 경로 차단).
    let mut items: Vec<(u64, u64, std::path::PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let Ok(md) = e.metadata() else { continue };
        if !md.is_file() {
            continue;
        }
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_update_leftover(name) {
            continue; // 우리가 만든 이름이 아니면 남의 파일이다 — 무접촉
        }
        let mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(now_secs); // mtime 을 못 읽으면 '방금'으로 간주 = 나이 승격 대상 아님(보수적)
        items.push((mtime, md.len(), p));
    }
    // 오래된 것부터. 동률은 경로로 깨서 부트 간 순서를 결정론으로 고정한다.
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));

    for (i, (mtime, size, p)) in items.iter().enumerate() {
        if i >= TRASH_MAX_RECLAIM_PER_BOOT {
            // 예산 소진 — 시도는 못 해도 **계수에는 남긴다**.
            stats.deferred += 1;
            stats.remaining += 1;
            stats.remaining_bytes = stats.remaining_bytes.saturating_add(*size);
            continue;
        }
        if remove(p) {
            stats.reclaimed += 1;
            continue;
        }
        stats.remaining += 1;
        stats.remaining_bytes = stats.remaining_bytes.saturating_add(*size);
        // 나이 축이 재는 것은 **격리함 체류시간**이다 — 격리 순간 `set_quarantine_stamp` 이 심어둔
        // 시각. 둘째 조건은 "방금 읽은 mtime 이 정말 우리 스탬프인가"를 되묻는다: **같은 값**을 다시
        // 쓰는 멱등 no-op 이라 시계를 되돌리지 않으면서, 시각을 **쓸 수 없는 파일**(권한·FS 미지원
        // → 격리 때도 스탬프가 실패했다는 뜻)을 걸러낸다. 그런 항목의 mtime 은 업스트림 아카이브가
        // 준 남의 시각이라 나이 근거가 될 수 없으므로 **신선한 쪽으로 접는다** — 스탬프 실패가 조기
        // 경고를 유발하는 방향은 금지다(경고는 조치 가능할 때만 울린다). 늦게 우는 것은 안전하고,
        // 일찍 우는 것은 오탐 배너 클래스의 재발이다.
        if now_secs.saturating_sub(*mtime) > TRASH_MAX_AGE_SECS && set_quarantine_stamp(p, *mtime) {
            stats.aged_stuck += 1;
        }
    }
}

/// 부트 1회의 잔해 유지보수 전체 — 스윕(설치 트리 → 격리함) → 유계(격리함 회수·상한) → 로그.
///
/// ★`main()` 의 `#[cfg(windows)]` 블록에는 **이 함수 호출 한 줄만** 남긴다. 실동작 전량을
/// `cfg(any(windows, test))` 로 끌어올린 이유는 컴파일 커버리지다 — 종전에는 호출·정책·포맷이
/// 전부 `cfg(windows)` 안에 있어 macOS·Linux 의 `cargo test --bin cysd` 로는 **컴파일조차 되지
/// 않았고**, Windows CI 는 `--bin cysd` 를 돌리지 않는다(release.yml 은 ubuntu/macOS 레인).
/// 즉 이 경로는 어느 레인에서도 타입체크되지 않는 사각지대였다. 이제 타 OS 의 단위 테스트가
/// 같은 코드를 컴파일하고 파일시스템 동작까지 실제로 돌린다.
///
/// 반환값은 호출자가 그대로 stderr 로 흘리는 로그 줄이다(등급은 진단·테스트용).
#[cfg(any(windows, test))]
pub(crate) fn run_update_leftover_maintenance(
    dir: &std::path::Path,
    now_secs: u64,
) -> Vec<(LeftoverLog, String)> {
    let trash = dir.join(UPDATE_TRASH_DIR);
    let mut remove = |p: &std::path::Path| std::fs::remove_file(p).is_ok();
    let mut relocate = |src: &std::path::Path, dest: &std::path::Path| {
        dest.parent()
            .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
            && std::fs::rename(src, dest).is_ok()
    };
    // ★W1 가드 — 스윕보다 **먼저**: 정식 부재 가족의 잔해는 쓰레기가 아니라 복구 재료다.
    //   승격(정식 재건)에 성공한 가족만 스윕에 되돌아가고, 실패·재료 전무 가족은 hold 로 동결된다.
    let mut promote =
        |src: &std::path::Path, dest: &std::path::Path| std::fs::rename(src, dest).is_ok();
    // ★R2 라운드2 — 크기 통과 정식의 PE 구조 절단 검사(재료가 걸린 SweepAll 판정에만 소비).
    let mut probe = |p: &std::path::Path| probe_pe_extents(p);
    let mut guard = GuardStats::default();
    let hold = guard_canonical_binaries(dir, "exe", &mut remove, &mut promote, &mut probe, &mut guard);
    let mut sweep = SweepStats::default();
    sweep_update_leftovers(
        dir,
        12,
        &trash,
        now_secs,
        &hold,
        &mut remove,
        &mut relocate,
        &mut sweep,
    );
    // 격리함 회수·유계는 스윕 **뒤**에 — 이번 부트에 새로 격리된 것까지 계산에 들어가야 한다.
    let mut bound = TrashBoundStats::default();
    bound_update_trash(&trash, now_secs, &mut remove, &mut bound);
    // 격리함이 비었으면 흔적을 남기지 않는다(빈 디렉토리 제거 — 비어있지 않으면 실패=no-op).
    let _ = std::fs::remove_dir(&trash);
    // 가드 줄이 먼저다 — 복구·동결이 스윕보다 먼저 일어난 사건이고, 정식 부재는 가장 큰 소식이다.
    let mut lines = guard_log_lines(&guard);
    lines.extend(leftover_log_lines(&sweep, &bound, &trash));
    lines
}

/// 로그 등급. `Loud` 만이 사용자에게 "봐야 할 것이 있다"고 말한다.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LeftoverLog {
    /// 관측 기록 — 사후 진단용. 조치 불요.
    Info,
    /// ⚠ — 사람이 봐야 하는 이상. **아껴 쓴다**(남발하면 경고의 신호가치가 죽는다).
    Loud,
}

/// 부트 1회의 잔해 처리 결과를 로그 줄로 환원한다(순수 · 회귀 핀).
///
/// ★이 함수가 **경고 등급의 유일한 결정처**다. 종전에는 등급 판정이 `#[cfg(windows)]` 블록
/// 안에만 있어서 macOS·Linux 의 `cargo test` 로는 컴파일조차 되지 않았다 — 정책이 테스트
/// 사각지대에 갇혀 있었다는 뜻이다. 순수 함수로 끌어내 등급 자체를 박제한다.
#[cfg(any(windows, test))]
pub(crate) fn leftover_log_lines(
    sweep: &SweepStats,
    bound: &TrashBoundStats,
    trash: &std::path::Path,
) -> Vec<(LeftoverLog, String)> {
    let mut out = Vec::new();
    // ① info — 이번 부트에 무슨 일이 있었는지 + 격리함의 현재 점유. 격리함에 남은 것은 평시엔
    //    **정상 대기**(봉쇄 성공 · 홀더가 죽기를 기다리는 설계된 상태 · 사용자 조치 불요)이므로
    //    여기까지만 말한다. 아무 일도 없었으면 한 줄도 내지 않는다.
    if sweep.removed + sweep.quarantined + sweep.stuck + bound.reclaimed + bound.remaining > 0 {
        let deferred = if bound.deferred > 0 {
            format!(", {} deferred", bound.deferred)
        } else {
            String::new()
        };
        out.push((
            LeftoverLog::Info,
            format!(
                "[cysd] update leftovers: removed={} quarantined={} stuck={} · trash: reclaimed={} pending={} ({} KiB{}) at {}",
                sweep.removed,
                sweep.quarantined,
                sweep.stuck,
                bound.reclaimed,
                bound.remaining,
                bound.remaining_bytes / 1024,
                deferred,
                trash.display()
            ),
        ));
    }
    // ①-b info — 격리는 됐는데 **체류시계를 심지 못한** 항목이 있다. 그 항목은 나이 축에서
    //    '신선'으로 접히므로 지금 사용자가 할 조치가 없다(= loud 아님). 다만 나이 승격이 그만큼
    //    늦어진다는 사실 자체는 남긴다 — 침묵하면 사후에 "왜 안 울렸나"를 되짚을 근거가 사라진다.
    if sweep.stamp_failed > 0 {
        out.push((
            LeftoverLog::Info,
            format!(
                "[cysd] update trash: 격리 시각 기록 실패 {}건 — 해당 항목은 나이 축에서 '신선'으로 접는다(조기 경고 방지)",
                sweep.stamp_failed
            ),
        ));
    }
    // ② loud — 삭제도 격리도 실패 = **살아있는 설치 트리에 잔해가 그대로 남았다**(봉쇄 실패).
    //    등급 강등 대상이 아니다. 종전 코드는 삭제 실패를 무음 스킵해 "청소가 됐는지"를 로그만으로
    //    판정할 수 없었다(T4-6 진단 난항의 원인) — 침묵 금지.
    if sweep.stuck > 0 {
        out.push((
            LeftoverLog::Loud,
            format!(
                "[cysd] ⚠ 업데이트 잔해 {}개 회수 불가(삭제·격리 모두 실패) — 다음 기동이 재시도한다",
                sweep.stuck
            ),
        ));
    }
    // ③ loud — 격리함이 유계를 벗어났다. **여기까지 와야** 사람이 볼 값어치가 있다
    //    (상한·근거는 TRASH_MAX_* 상수 주석 · 판정처는 TrashBoundStats::over_bound).
    if bound.over_bound() {
        out.push((
            LeftoverLog::Loud,
            format!(
                "[cysd] ⚠ 격리함 유계 이탈: {}개/{} MiB 미회수(상한 {}개/{} MiB), 나이초과 미회수 {}개 — \
                 오래 열어둔 세션(터미널·셸)을 닫고 재기동하면 회수된다. 계속되면 {} 를 확인하라",
                bound.remaining,
                bound.remaining_bytes / (1024 * 1024),
                TRASH_MAX_ENTRIES,
                TRASH_MAX_BYTES / (1024 * 1024),
                bound.aged_stuck,
                trash.display()
            ),
        ));
    }
    out
}

/// Claude Code 세션 안에서 spawn된 데몬이 그 세션의 정체성 env를 PTY 자식들에게
/// 물려주면, pane의 claude가 **child-session 모드**(부모 세션 종속)로 동작해 트랜스크립트
/// .jsonl을 영속하지 않는다 — 복원(restore)·recall·사용량 관측(T5)이 전부 깨진다
/// (2026-06-13 실측: 데몬을 `cys ping`으로 claude Bash에서 재기동하자 신규 노드 4종
/// 전부 트랜스크립트 미생성, env에 CLAUDE_CODE_SESSION_ID=부모세션 확인).
/// 데몬은 어떤 환경에서 spawn되든 자식에게 세션 정체성을 누설하면 안 된다 — 기동 즉시 제거.
fn scrub_claude_session_env() {
    const LEAKY: [&str; 5] = [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_SSE_PORT",
    ];
    for k in LEAKY {
        if std::env::var_os(k).is_some() {
            std::env::remove_var(k);
            eprintln!("[cysd] scrubbed leaky claude session env: {k}");
        }
    }
}

/// cysd 명령줄 판정(순수 · argv[0] 제외).
#[derive(Debug, PartialEq, Eq)]
enum CysdCli {
    Run,
    Version,
    Help,
    Unknown(String),
}

fn parse_cysd_args<I: IntoIterator<Item = String>>(args: I) -> CysdCli {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return CysdCli::Run;
    };
    let command = match first.as_str() {
        "--version" | "-V" => CysdCli::Version,
        "--help" | "-h" => CysdCli::Help,
        _ => return CysdCli::Unknown(first),
    };
    match args.next() {
        Some(extra) => CysdCli::Unknown(extra),
        None => command,
    }
}

/// `cysd <version> (build <id>)` 한 줄.
fn cysd_version_line() -> String {
    format!("cysd {} (build {})", env!("CARGO_PKG_VERSION"), cys::pack::build_id())
}

/// usage 본문 — `usage: cysd [--version|-V|--help|-h]` 로 시작하고 무인자만 데몬을 기동한다.
fn cysd_usage() -> String {
    concat!(
        "usage: cysd [--version|-V|--help|-h]\n",
        "  cysd            데몬을 기동한다(무인자만 기동 · 소켓은 CYS_SOCKET · 팩은 CYS_PACK_DIR)\n",
        "  --version, -V   버전과 빌드 ID 를 stdout 에 내고 exit 0\n",
        "  --help, -h      이 도움말 · exit 0\n",
        "  그 밖의 인자    usage 를 stderr 에 내고 exit 2 — 데몬은 기동하지 않는다\n",
    )
    .to_string()
}

/// 종전에는 `src/bin/cysd/**` 에 `env::args` 가 없어 `cysd --version` 도 데몬을 기동했다
/// (1차 검증 샌드박스 실사고). 인자를 먼저 판정하고 무인자만 데몬을 기동한다.
///
/// ★SEAL-1 층3 배선 지점(sync main). `#[tokio::main]` 은 `async_main` 으로 내려가 있고, 여기서
/// **런타임(=워커 스레드)이 만들어지기 전에** 프로세스 env 를 봉인한다 — `set_var` 는 프로세스
/// 전역이라 스레드가 살아 있는 동안 쓰면 경합한다(lib.rs `seal_python_bytecode_in_process` 계약).
/// 이 한 줄로 데몬의 **모든** 자손이 덮인다: pane(층2 가 이미 명시 주입) + 층1·층2 가 닿지 않는
/// 임의 명령 경로 — `channels::spawn_bridge`(사용자 bridge_cmd)·`accounts` cmd 어댑터(주기 폴링).
fn main() {
    match parse_cysd_args(std::env::args().skip(1)) {
        CysdCli::Version => {
            println!("{}", cysd_version_line());
            std::process::exit(0);
        }
        CysdCli::Help => {
            print!("{}", cysd_usage());
            std::process::exit(0);
        }
        CysdCli::Unknown(a) => {
            eprintln!("cysd: unknown argument '{a}'");
            eprint!("{}", cysd_usage());
            std::process::exit(2);
        }
        CysdCli::Run => {}
    }
    cys::seal_python_bytecode_in_process();
    // A4578 A5 P2: the lane gate (lane_start.rs), here before the tokio runtime has a thread (R6: in place sets the process
    // env, as above), the startup lock (the launchd job must win it) and Daemon::new (nothing replayed).
    let gate = lane_start::lane_gate(&cys::socket_path());
    lane_start::note_start(&gate); // A4 place ruling: system.identify answers the line as start_notice
    match gate {
        lane_start::LaneGate::Listen => {}
        lane_start::LaneGate::ListenWithNotice(line) => eprintln!("[cysd] {line}"),
        lane_start::LaneGate::Exit { code, line } => {
            eprintln!("[cysd] {line} (cysd {})", env!("CARGO_PKG_VERSION"));
            std::process::exit(code);
        }
    }
    async_main();
}

#[tokio::main]
async fn async_main() {
    // ★수리 세대 부팅 로그 — 릴리스 게이트 마커의 확정 임베드 지점(v4).
    // main() 첫 실행 경로라 어떤 타깃·최적화에서도 데드코드 제거가 불가능하다
    // (v3 status() 참조는 x86_64 코드젠에서 함수째 소거됨 — run 30367192331 실증).
    // 부수 효용: 데몬 stderr 로그 첫 줄에서 설치본 수리 세대를 즉시 판별.
    eprintln!(
        "[cysd] v{} {}",
        env!("CARGO_PKG_VERSION"),
        crate::schedule::FIX_GENERATION
    );
    scrub_claude_session_env();

    // ★W1(조기 단일 인스턴스 게이트): 소켓 경로 확정 직후·pack 설치보다 먼저 단일 인스턴스 게이트를
    // 통과시킨다. 목적 — 락/싱글턴 경쟁의 **패자**가 상태를 오염시키는 부트 부수효과 전에 죽게 하는 것.
    // (게이트 뒤 부수효과: Daemon::new 의 operator.token 디스크 덮어쓰기·feed.jsonl compaction, 워치독·
    //  스케줄러·오피스 브리지 spawn, pack install, daemon.started 발행 등.) ★리뷰어1 F2: 패자의 잔여
    // 부수효과는 상태디렉터리 mkdir/chmod 0o700(멱등·무해)뿐 — operator.token·feed.jsonl 등 상태 파일과
    // 프로세스 spawn 은 무접촉이다. 과거엔 락 획득을 accept_loop 진입까지 미뤄 패자가 부수효과 전량을
    // 실행한 뒤에야 죽었다 → launchd KeepAlive 재기동 폭주 시 패자가 매번 operator.token 을 덮어써 라이브
    // 데몬 메모리 토큰과 불일치 → GUI 승인 Feed 우회가 무력화되어 Allow 전멸.
    let socket_path = cys::socket_path();

    // unix: flock 기반 startup 락 — 경합 시 hung 홀더는 데드맨이 회수·인수, 건강한 홀더/구 락파일은
    // fail-closed exit. 락 파일 핸들은 이 main 스코프에서 데몬 수명 동안 보유한다(핸들 drop = flock 해제 =
    // 게이트 소멸이므로 절대 조기 drop 금지 — accept_loop 는 반환하지 않아 main 종료까지 살아있다).
    #[cfg(unix)]
    let _lock_file = {
        use std::os::unix::fs::PermissionsExt;
        // 상태 디렉터리 선생성: 락 파일이 이 디렉터리에 놓이므로 락 획득 전에 반드시 존재해야 한다
        // (소유자 전용 0o700 — transcripts.db·feed.jsonl·소켓을 같은 UID로 봉인).
        if let Some(dir) = socket_path.parent() {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        // ★W3: 경합 시 단순 exit(1)이 아니라, 홀더가 hung(무응답 + heartbeat stale)이면 데드맨이
        // 회수·인수한다. 건강한 홀더/구 락파일(pid 미상)은 fail-closed로 exit(무손실·오살상 차단).
        let lock_path = socket_path.with_extension("lock");
        let state_dir = socket_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let lock = acquire_startup_lock(&lock_path, &socket_path, &state_dir);
        // ★W3 heartbeat: 승자만 주기적으로 mtime을 갱신한다 → 런타임이 wedge되면 interval 태스크가
        // 진행하지 못해 자연히 stale이 되고, 다음 경합자의 데드맨이 dead로 판정할 수 있다.
        // 기동 창(락 획득~첫 주기 touch)은 claim_lock의 동기 초기 touch가 방어한다.
        {
            let hb = deadman::heartbeat_path(&state_dir);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(deadman::HEARTBEAT_INTERVAL);
                loop {
                    tick.tick().await;
                    deadman::touch_heartbeat(&hb);
                }
            });
        }
        lock
    };

    // ★E(0.14.42 WP-transport) fd soft 한도 자체 상향(RLIMIT_NOFILE → min(8192, hard,
    // kern.maxfilesperproc) · never-lower · hard 불변). 위치 계약: 시작 락 획득 **뒤**(패자는 위에서
    // 이미 exit — 패자 부수효과는 종전대로 mkdir/chmod 뿐, crashloop 로그 dedupe 보존)이고, pack
    // 복구·Daemon::new·리스너·모든 pane/자식 스폰보다 **앞**이다(자식이 올린 soft 를 상속).
    // 실패는 경고 한 줄 뒤 상속값으로 계속(부트 중단 0). 롤백: ~/.cys/nofile-raise-off · CYS_NOFILE_RAISE=0.
    #[cfg(unix)]
    {
        let fd_limit = fdlimit::raise();
        eprintln!("{}", fdlimit::log_line(&fd_limit));
    }

    // S1-HOME A1: an AC-only "no idle sleep" assertion, held ONLY while the owner's choice file exists (none by default).
    power::spawn_watcher(cys::lane::state_dir());

    // windows: named pipe first-instance 선점 = 데몬 싱글턴 가드. 조기에 first 인스턴스를 만들어
    // accept_loop 로 넘겨 재사용한다(probe-후-close-재open 레이스 없이 그대로 리스너 풀에 편입).
    // 선점 실패(이미 홀더 존재)는 기존 즉사 의미 유지 — eprintln 후 exit 1.
    #[cfg(windows)]
    let first_pipe = {
        let pipe_name = socket_path.to_string_lossy().into_owned();
        match create_pipe_instance(&pipe_name, true) {
            Ok(s) => s,
            Err(e) => {
                // ★리뷰어1 F3: 구 panic!(exit 101) → exit(1) 통일 — 즉사 의미는 동일하되 종료코드를
                // unix 패자(acquire_startup_lock 의 exit(1))와 일치화한다.
                eprintln!("error: another cysd already owns the pipe {pipe_name}: {e}");
                std::process::exit(1);
            }
        }
    };

    // windows .prev sweep 은 위 싱글턴 게이트 **뒤**에서 수행 — 승자만 잔해를 정리한다(패자는 이미 즉사).
    // ★무중단 rename-swap 잔해 청소(nsis-hooks.nsh의 짝): 업데이트가 잠긴 파일을 죽이는 대신
    // <이름>.prev*(cysd/cys 고정 체인 + unlock-sweep의 <이름>.prev<rand> — msys-2.0.dll 등 세션이
    // 로드한 runtime 이미지)로 밀어두므로, 새 cysd 기동 시 설치 트리를 재귀 순회하며 잔해를
    // 회수한다. 삭제가 실패하는 경우(=아직 살아있는 홀더가 이미지로 매핑 중)의 처리는
    // sweep_update_leftovers 주석 참조 — **격리(rename)로 완결**한다. 깊이 상한 12.
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            for (_, line) in run_update_leftover_maintenance(dir, now) {
                eprintln!("{line}");
            }
        }
    }
    // ★G34(W3) 데몬측 (소켓,팩) 정합 검사 — 이 데몬이 어떤 레인을 어떤 팩으로 서빙하는지 **기동
    // 로그에 못박는다**. 부서 소켓+본부 팩 조합은 부서 부트를 exit 8 로 영구 차단하고 본부 팩을
    // 교차 서빙한다(F1 격리 붕괴·schedule 중복 발화). CLI 측은 스폰 전에 거부하지만(ensure_daemon_
    // lane_pack), GUI·launchd·수동 기동 등 다른 진입점이 남으므로 데몬 자신도 판정해 기록한다.
    // ※비치명(로그): 이미 뜬 데몬을 죽이는 것은 이 웨이브의 범위가 아니다 — 진단 가시성이 목적이다.
    {
        let is_dept = cys::is_dept_socket(&socket_path);
        let pack = cys::pack::pack_dir();
        let pack_is_dept = pack
            .file_name()
            .map(|n| n.to_string_lossy().starts_with("pack-dept-"))
            .unwrap_or(false);
        if is_dept != pack_is_dept {
            eprintln!(
                "[cysd] ⚠ 레인↔팩 불일치: socket={} (dept={is_dept}) pack={} (dept={pack_is_dept}) \
                 — 부서 데몬은 `cys-dept launch <name>`(CYS_SOCKET+CYS_PACK_DIR 쌍)으로 기동해야 한다. \
                 이 조합은 부서 부트 차단·팩 교차 서빙을 유발한다.",
                socket_path.display(),
                pack.display()
            );
        } else {
            eprintln!(
                "[cysd] lane: socket={} pack={} (dept={is_dept})",
                socket_path.display(),
                pack.display()
            );
        }
    }
    // crash recovery(§7-⑤): 직전 pack-update가 apply 도중 죽어 남긴 orphan 저널을 install(false)
    // **이전에** 자가치유한다(미커밋=rollback / 커밋완료=정리). 순서가 중요 — install(false)가
    // 부분반영 트리 위에서 돌면 안 되므로 반드시 선행한다.
    // ★리뷰어1 F1: 조기 락 전진(W1)으로 "락 보유~소켓 bind" 창이 이 pack recover/install 동기 블로킹을
    // 통째로 포함하게 됐다 — 단일 워커(1코어)에서 이 블로킹이 tokio 워커를 45초(HEARTBEAT_STALE_THRESHOLD)+
    // 굶기면 heartbeat interval 태스크가 못 돌아 stale → 경합자 데드맨이 정당한 승자를 Dead 오판·SIGKILL 할
    // 수 있다. spawn_blocking 으로 별도 블로킹 풀에 태워 main 태스크가 yield 해도 interval 이 계속 돌게 한다.
    match tokio::task::spawn_blocking(cys::pack::recover_pack_journal).await {
        Ok(Ok(true)) => eprintln!("[cysd] pack-update orphan journal recovered (self-heal)"),
        Ok(Ok(false)) => {}
        Ok(Err(e)) => eprintln!("[cysd] pack journal recovery skipped: {e}"),
        Err(e) => eprintln!("[cysd] pack journal recovery task failed: {e}"),
    }
    // 온보딩②: 팩이 이 바이너리 버전으로 미커밋일 때만 자동 설치 — 신규 머신·바이너리 업그레이드·
    // 팩 소실(.pack-version/매니페스트 부재 = 게이트 개방)이 실행 조건. launch-agent·디렉티브·acl이
    // "init-pack을 아는 사람"에게만 동작하는 것을 없앤다는 원목적은 유지된다(보존 모드·사용자 파일 불가침).
    // ★게이트(pack_current_for): 평시 부트는 stat 2회로 조기 반환 — 부서 데몬 N개·RestartOnFailure
    // 재기동·로그온 자동기동마다 전량 스윕(320파일 read+해시)이 돌던 비용 제거(2026-07-12 Win11 이슈 실측).
    // 손상+마커 무결 상태의 치유는 cys init-pack/pack-update/doctor --fix 명시 경로가 담당한다
    // (매 부트 전량 치유는 seed-once 원복 사고(7-12)의 원인 기전 — 의도적 축소).
    if !cys::pack::pack_current_for(env!("CARGO_PKG_VERSION"))
        && cys::pack::boot_install_permitted(env!("CARGO_PKG_VERSION"), &socket_path)
    {
        // ★리뷰어1 F1: install(false)도 동기 블로킹(최대 320파일 read+해시+write)이라 위 heartbeat 굶김
        // 위험이 동일 — spawn_blocking 으로 분리한다. (pack_current_for 게이트는 stat 2회라 동기 유지.)
        // W0-d: cysd 부팅 자동설치는 라이브 팩 쓰기 프로덕션 진입점 — 인가 부여.
        // ★(0.14.45 · B1 · 치명위험 ④) 설치 경로의 agy 상태줄 조정(윈도우 실연 검사 ≤5.2초)은 **소켓 바인드 뒤**로 미룬다 —
        //   바인드 앞에서 돌면 CLI 자동기동의 4초 폴링이 데몬을 못 본다. 소비는 post_listen_boot(별도 스레드 · 락 0 · 로그만).
        cys::pack::defer_agy_statusline_probe();
        match tokio::task::spawn_blocking(|| {
            cys::pack::install(false, Some(cys::pack::PackWriteAuth::production()))
        })
        .await
        {
            Ok(Ok((written, _))) if written > 0 => eprintln!(
                "[cysd] CYSJavis Pack: {written} file(s) installed at {}",
                cys::pack::pack_dir().display()
            ),
            Ok(Ok(_)) => {}
            Ok(Err(e)) => eprintln!("[cysd] pack auto-install skipped: {e}"),
            Err(e) => eprintln!("[cysd] pack auto-install task failed: {e}"),
        }
    }
    let daemon = {
        #[cfg(unix)]
        let daemon = match &_lock_file {
            Ok(lock) => daemon_with_queue_startup(&socket_path, Some(lock)),
            Err(error) => Daemon::new_without_endpoint_lock(socket_path.clone(), error.to_string()),
        };
        #[cfg(not(unix))]
        let daemon = daemon_with_queue_startup(&socket_path, None);
        daemon
    };
    // A4578 S1 1d: decide each claude record's folder by its own transcript ONCE, before anything is served
    // (Daemon::new reads only the tombstones). S1-R1 R2: 3 tries; a failure leaves the records as they were and holds the
    // Claude seats off the lane folder for this daemon life.
    #[cfg(not(unix))]
    governance::waiting_while_off(&state::state_dir(&daemon.socket_path), None);
    governance::b2_boot_migration(&daemon);
    // ★(0.14.44 · A3) 승인 묶음 식별자를 부팅 때 한 번 만들어 둔다(상태 폴더의 `approval-lane` 파일 · 만들지 못하면 메모리 값 + 로그 한 줄 · 부팅을 막지 않는다).
    let _ = approval::lane_value(&socket_path, &crate::state::state_dir(&socket_path));
    // ★R1 배달 원장: 이 데몬 인스턴스 표식을 팩 계약 상태 디렉터리에 쓴다(best-effort).
    //   임무 대장(javis_mission)이 이 값을 **세션 결박**에 쓴다 — 데몬이 재기동하면 과거 세션의
    //   오너 임무는 무효가 된다(적발 (a): ts 를 기록만 하고 읽지 않아 과거 임무가 무기한 유효했다).
    //   실패해도 기동을 막지 않는다: 표식 부재는 판독자 쪽에서 'TTL 만 적용'으로 degrade 된다.
    delivery::write_epoch(&socket_path, daemon.started_at, &daemon.incarnation);
    let registry = cys::lane::registry_sockets(&cys::lane::registry_path());
    let classification = cys::lane::classify(&socket_path.to_string_lossy(), registry.as_deref());
    if let Some(line) = cys::lane::boot_diagnostic(&socket_path.to_string_lossy(),
        &cys::default_socket_path().to_string_lossy(), cys::env_compat(cys::ENV_SOCKET).is_some(), &classification) {
        eprintln!("{line}");
    }
    // ★R4 fail-open ② 봉합: 기동 표식 1줄을 원장에 append 해 "정상 원장은 절대 0바이트가 아니다"
    //   를 성립시킨다. 이것이 있어야 판독자가 '존재하지만 0바이트 = 손상'을 fail-closed 로
    //   판정할 수 있다(종전엔 빈 파일이 LEDGER_OK 로 통과해, 원장을 비우기만 하면 게이트가 열렸다).
    //   실패는 기동을 막지 않되 **조용히 넘기지 않는다** — 흔적을 stderr 에 남긴다.
    if let delivery::Outcome::Failed(why) = delivery::write_boot_sentinel(&socket_path, daemon.started_at, &daemon.incarnation) {
        eprintln!(
            "cysd: ★배달 원장 기동 표식 기록 실패({why}) — 판독자가 이 레인 원장을 '손상'으로 \
             볼 수 있다(임무 게이트 fail-closed). 상태 디렉터리 권한을 확인하라."
        );
    }

    governance::spawn_watchdog(Arc::clone(&daemon));
    // ★(U-23) 부트 감독자 — **watchdog 과 별도 태스크**다. 근본원인 R3(감독자 없는 단발 체인)의
    //   해소 지점이며, 훅이 잘려도 부트가 살아남게 하는 유일한 층이다.
    //   ★여기서 `spawn_watchdog` 다음 줄에 두는 것은 순서 의존이 아니라 가독성이다 — 두 태스크는
    //     서로의 상태를 읽지 않고 cadence 도 다르다(5초 vs 3초). watchdog 틱 본문(동기 클로저)에
    //     이 일을 얹으면 부트 1회가 큐 배달·승인 격상·데드맨을 수십 초 정지시킨다(치명위험 ②③).
    //   ★롤백: `CYS_BOOT_GATES=0`(마스터) 또는 `CYS_BOOT_SUPERVISOR=0` → 이 태스크가 뜨지 않는다.
    boot_supervisor::spawn(Arc::clone(&daemon));
    // ★B2-1(W3): built-in phoenix 잡을 부트 시 idempotent ensure — schedule.json 이 user-owned 로 전환돼
    //   팩 배달로는 built-in 잡을 갱신할 수 없으므로 코드가 upsert 한다(부재 생성·구버전 갱신·중복 0). 스케줄러 기동 전.
    schedule::ensure_builtin_jobs();
    schedule::spawn_scheduler(Arc::clone(&daemon));
    // ★(0.14.31 · WP-3 B) 데몬 alert → CSO inbox 라우터. **별도 구독 태스크**다(EventBus publish
    //   안의 동기 콜백 금지 — publish 는 inner 락을 쥔 채 broadcast 한다). 스케줄러 뒤·채널 재조정
    //   앞이 자리다: 60분 점검 잡(ensure_builtin_jobs)이 먼저 등록돼 있어야 하고, 채널 재조정이
    //   내는 부트 이벤트는 어차피 300s 유예 창에서 보류로 간다.
    //   ★롤백: `CYS_ALERT_ROUTE=0` → 이 태스크가 뜨지 않는다(status 의 alert_route.enabled=false).
    alert_route::spawn(Arc::clone(&daemon));
    // ★(0.14.56 X-8 CARRIER) every daemon - base and dept, no dept skip - watches the HUD bridge's /health for its OWN
    //   spool lane and tells its OWN master through the router above (DESIGN-r3 4-2 step 3). Read-only: one GET + one stat a minute.
    spool_watch::spawn(Arc::clone(&daemon));
    usage::spawn_usage_collector(Arc::clone(&daemon));
    receipts::spawn(Arc::clone(&daemon)); // A5838
    usage::spawn_agy_collector(Arc::clone(&daemon));
    // F-01 (0.14.52) display-only activity observer — its own OS thread; failure leaves dots Unknown.
    //   Rollback / OFF arm: CYS_DISPLAY_ACTIVITY=0.
    activity::spawn_observer(Arc::clone(&daemon));
    // CC v2 WS-A: 계정 발견(프로필 스캔)+스냅샷 예열 — 관측 전에도 전 계정이 CC에 보인다.
    // 전부 fail-open(파일 부재·파싱 실패=빈 뷰) — 부트체인 비치명.
    accounts::seed_known(&daemon);
    accounts::spawn_custom_adapters(Arc::clone(&daemon));
    // CC v2 WS-B: 스킬 run 생애주기 — 이전 데몬의 열린 run 정리 후 전이 워처 기동.
    skillrun::reconcile_boot(&daemon);
    skillrun::spawn_watcher(Arc::clone(&daemon));
    // CC "🏢 오피스" 탭의 상시 가용성 — 메타버스 오피스 브리지(127.0.0.1:8642) 자동기동.
    spawn_office_bridge(crate::state::state_dir(&socket_path), socket_path.clone());
    // C0: 채널 부팅 재조정(고아 선-kill→새 토큰 재스폰) — 이벤트버스·state 준비 후(§2.1-2).
    // 불사조 복원 프로토콜의 "채널 재조정" 단계. 그 다음 주기 sweep(재배달·타임아웃·재스폰) 등록.
    channels::reconcile(&daemon);
    channels::spawn_channel_sweep(Arc::clone(&daemon));
    // ★(0.14.42 · R4-01) 입장 게이트 포화 관측 — ping·하트비트가 초록인 채 전 RPC 가 서는 사각을 이벤트·feed 로 드러낸다.
    spawn_dispatch_gate_watch(Arc::clone(&daemon));
    // 셧다운 경로: 원장은 메모리 전용이라 데몬이 죽으면 scoped 프로세스를 아무도 회수하지
    // 못한다 — SIGTERM/SIGINT 때 scoped 그룹을 전부 정리한 뒤 종료한다.
    #[cfg(unix)]
    {
        let d = Arc::clone(&daemon);
        tokio::spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            let (Ok(mut term), Ok(mut int)) = (
                signal(SignalKind::terminate()),
                signal(SignalKind::interrupt()),
            ) else {
                return;
            };
            tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
            begin_stop(d, "signal", STOP_END, || std::process::exit(0));
        });
    }
    // Windows: SIGTERM/SIGINT가 없으므로 콘솔 제어 이벤트로 같은 회수를 건다.
    // Ctrl-C·콘솔 닫힘·로그오프/셧다운(=catchable) 시 scoped 그룹을 정리한다.
    // (taskkill /F는 TerminateProcess라 어떤 핸들러도 못 받음 — 그 경로는 호출측
    //  taskkill /T·원장 정리의 몫. 여기선 unix가 잡던 모든 catchable 종료를 대칭화.)
    #[cfg(windows)]
    {
        let d = Arc::clone(&daemon);
        tokio::spawn(async move {
            use tokio::signal::windows::{ctrl_c, ctrl_close, ctrl_shutdown};
            let (Ok(mut cc), Ok(mut close), Ok(mut shutdown)) =
                (ctrl_c(), ctrl_close(), ctrl_shutdown())
            else {
                return;
            };
            tokio::select! {
                _ = cc.recv() => {},
                _ = close.recv() => {},
                _ = shutdown.recv() => {},
            }
            begin_stop(d, "console_event", STOP_END, || std::process::exit(0));
        });
    }
    daemon.bus.publish(
        "daemon.started",
        "system",
        None,
        json!({"pid": std::process::id(), "socket": socket_path.to_string_lossy()}),
    );

    eprintln!(
        "cysd (CYSJavis terminal daemon) listening on {}",
        socket_path.display()
    );
    #[cfg(unix)]
    accept_loop(daemon, &socket_path).await;
    // windows: main()에서 조기 선점한 first 파이프 인스턴스를 넘겨 리스너 풀에 재사용시킨다.
    #[cfg(windows)]
    accept_loop(daemon, &socket_path, first_pipe).await;
}

/// 종료 직전 회수: 원장의 scoped 그룹을 전부 죽이고, stopping 이벤트 발행 후
/// 소켓 파일을 제거한다. unix·windows 양쪽 종료 핸들러가 공유한다 (크로스플랫폼 대칭).
/// (windows named pipe엔 제거할 파일이 없어 remove_file은 무해한 no-op이 된다.)
/// A4578 A5 P4: the state is saved and frozen first; the panes come last, when the socket is gone, and get up to 30 s.
fn shutdown_cleanup(daemon: &Arc<Daemon>, reason: &str) {
    let save = || {
        governance::freeze_for_stop(daemon);
        let scoped = governance::collect_scoped_for_shutdown(&daemon.ledger.lock().unwrap());
        for (pid, pgid) in scoped {
            governance::kill_group_or_pid(pid, pgid);
        }
        daemon
            .bus
            .publish("daemon.stopping", "system", None, json!({"reason": reason}));
    };
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(save)).is_err() && !daemon.stopping.swap(true, std::sync::atomic::Ordering::SeqCst) {
        eprintln!("[cysd] stop: a panic (a poisoned lock?): the seat list or the waiting messages were not saved now; their files keep the last save");
    }
    let _ = std::fs::remove_file(&daemon.socket_path);
    governance::stop_all_panes(daemon);
    #[cfg(windows)]
    {
        let seats: Vec<_> = daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner())
            .values().cloned().collect();
        for seat in seats {
            seat.teardown_console();
        }
    }
}

const STOP_END: std::time::Duration = std::time::Duration::from_secs(44); // Z1: before cys-dept's kill and the app's limit, 45 s
/// A4578 A5 P4: the stop on its own thread, then `over`; after `limit` `over` in any case, whatever the stop waits for (Z1). A runtime worker held for 30 s would stop the heartbeat, and a
/// second daemon could then take this one for dead and kill it. A panic ends the process too: a frozen daemon blocks a new one.
fn begin_stop(daemon: Arc<Daemon>, reason: &'static str, limit: std::time::Duration, over: impl FnOnce() + Clone + Send + 'static) {
    let (d, then, late) = (Arc::clone(&daemon), over.clone(), over.clone());
    let _ = std::thread::Builder::new().name("cysd-stop-end".into()).spawn(move || {
        std::thread::sleep(limit);
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("[cysd] stop ({reason}): not over after {} s, the process ends now\n", limit.as_secs()));
        late();
    });
    let stop = move |d: &Arc<Daemon>| drop(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shutdown_cleanup(d, reason))));
    let run = move || {
        stop(&d);
        then();
    };
    if std::thread::Builder::new().name("cysd-stop".into()).spawn(run).is_err() {
        stop(&daemon); // no thread: on this worker rather than not at all
        over();
    }
}

/// ★F / G-01 rev2(0.14.42 WP-transport) unix accept 오류 분류·표본 로그.
///
/// 종전 Err arm 은 `eprintln!("accept error: {e}")` 한 줄뿐이었다 — 분류·sleep·카운터가 없었다.
/// · macOS 에서 fd 고갈(EMFILE)은 accept 가 대기 연결 1개를 꺼내 **버린다**(실측: EMFILE×5 → EAGAIN,
///   클라이언트 5/5 EOF, backlog 잔류 0). 즉시 재시도해도 오류 수는 도착 수를 넘지 않는 자기 제한
///   루프라 핫스핀이 아니다. 여기서 sleep 하면 backlog 배출이 초당 1/backoff 로 묶여 ECONNREFUSED 가
///   생기고(200 버스트 거절 55 실측) CLI 자동 기동·sibling 스폰·데드맨 회수(④) 경로가 새로 열린다 →
///   **macOS 는 연결을 소비하는 errno 에 sleep 하지 않는다**(배출 속도 종전과 같음).
/// · listener 가 쓸 수 없는 상태의 errno(EBADF·ENOTSOCK·EINVAL·EOPNOTSUPP·errno 없음)는 같은 오류가
///   끝없이 반복되는 진짜 핫스핀이다 — 어느 OS 든 짧게 잔다(배출은 원래 0 이라 클라이언트 결과 불변).
/// · 비macOS(Linux: EMFILE 에도 연결이 큐에 남아 스핀)는 모든 오류에 짧게 잔다.
/// · EAGAIN/EWOULDBLOCK 은 tokio 가 WouldBlock 으로 흡수(clear_readiness)해 여기 도달하지 않는다.
/// · 오류마다 쓰던 로그는 **표본화**한다(연속열 시작·errno 변경 ≥1s, 그 외 60s, 회복 1줄, 억제 건수
///   병기) — 무회전 stderr 가 디스크를 채우면 `eprintln!` 이 패닉하고(실측 rc=101) 이 루프는 main
///   태스크라 곧 데몬 사망(전 pane)이다. 쓰기는 실패를 무시하는 `writeln!` 이다.
#[cfg(unix)]
const UNIX_ACCEPT_ERROR_BACKOFF: std::time::Duration = std::time::Duration::from_millis(10);
/// 연결을 소비하는 errno 가 자기 제한인 OS(= sleep 하지 않는 OS). 테스트는 두 분기를 모두 주입해 잰다.
#[cfg(unix)]
const ACCEPT_ERROR_SELF_LIMITING_OS: bool = cfg!(target_os = "macos");
/// 표본 로그: 연속열 시작·errno 변경은 직전 줄에서 이만큼 지나야 기록한다.
#[cfg(unix)]
const ACCEPT_LOG_MIN_GAP: std::time::Duration = std::time::Duration::from_secs(1);
/// 표본 로그: 실패가 이어지는 동안 적어도 이 간격마다 1줄(지금도 실패 중인가를 읽을 수 있게).
#[cfg(unix)]
const ACCEPT_LOG_MAX_GAP: std::time::Duration = std::time::Duration::from_secs(60);

/// accept 오류 뒤 재시도 전 지연(순수). 실패 방향: **미분류 errno 는 즉시 재시도**(종전 거동)로
/// 접는다 — 소비형 errno 를 잘못 재우면 ECONNREFUSED·자동 기동 연쇄가 새로 생기기 때문이다(대가:
/// 반복형 미분류 errno 는 종전처럼 스핀하되 로그는 표본화된다).
#[cfg(unix)]
fn accept_error_retry_delay(raw: Option<i32>, self_limiting_os: bool) -> std::time::Duration {
    let listener_fatal = match raw {
        None => true,
        Some(e) => {
            e == libc::EBADF || e == libc::ENOTSOCK || e == libc::EINVAL || e == libc::EOPNOTSUPP
        }
    };
    if self_limiting_os && !listener_fatal {
        std::time::Duration::ZERO
    } else {
        UNIX_ACCEPT_ERROR_BACKOFF
    }
}

/// accept 루프 Err arm 의 재시도 지연 — **실상수 배선의 단일 지점**(★CS-1 · 리뷰 변이 MUT-A).
/// 게이트 켬 = `accept_error_retry_delay(raw, ACCEPT_ERROR_SELF_LIMITING_OS)`, 끔(롤백 노브) = 즉시 재시도.
/// 종전에는 이 결정이 루프 본문에 인라인이라 인자를 상수 `false` 로 바꾼 변이(macOS 에서 EMFILE 마다
/// 10ms sleep → backlog 배출이 초당 100 으로 묶여 ECONNREFUSED·자동 기동 연쇄 = ④ 경로)가 단위 검체
/// 12건을 모두 통과했다. 이제 T13 이 실상수로 이 함수를 재고 T12 가 루프의 호출 문자열을 핀한다.
#[cfg(unix)]
fn accept_err_arm_delay(gate_on: bool, raw: Option<i32>) -> std::time::Duration {
    if gate_on {
        accept_error_retry_delay(raw, ACCEPT_ERROR_SELF_LIMITING_OS)
    } else {
        std::time::Duration::ZERO
    }
}

/// 표본 로그 게이트(순수 · 시각 주입). 산술 패닉 없음 — u64 는 saturating, 시간은
/// saturating_duration_since(시계 역행 허용), Instant+Duration 연산을 쓰지 않는다.
/// 줄 수 상한(임의 구간 W): 2·(⌊W/1s⌋+1) + ⌊W/60s⌋.
#[cfg(unix)]
#[derive(Debug, Default)]
struct AcceptLogGate {
    streak: u64,
    streak_started: Option<std::time::Instant>,
    announced: bool,
    notice: bool,
    last_errno: Option<i32>,
    last_line: Option<std::time::Instant>,
    suppressed: u64,
}

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcceptLogLine {
    /// 연속 `streak` 번째 오류 · 직전 기록 이후 억제 `suppressed` 건.
    Error { streak: u64, suppressed: u64 },
    /// 연속 `errors` 건 오류 뒤 첫 수락 · 연속열 경과 · 직전 기록 이후 억제 건.
    Recovered { errors: u64, elapsed: std::time::Duration, suppressed: u64 },
}

#[cfg(unix)]
impl AcceptLogGate {
    fn on_error(&mut self, raw: Option<i32>, now: std::time::Instant) -> Option<AcceptLogLine> {
        self.streak = self.streak.saturating_add(1);
        if self.streak == 1 {
            self.streak_started = Some(now);
            self.announced = false;
            self.notice = true;
        }
        if raw != self.last_errno {
            self.notice = true; // 기록될 때까지 유지(sticky)
        }
        self.last_errno = raw;
        let write = match self.last_line {
            None => true,
            Some(t) => {
                let d = now.saturating_duration_since(t);
                d >= ACCEPT_LOG_MAX_GAP || (self.notice && d >= ACCEPT_LOG_MIN_GAP)
            }
        };
        if !write {
            self.suppressed = self.suppressed.saturating_add(1);
            return None;
        }
        let line = AcceptLogLine::Error { streak: self.streak, suppressed: self.suppressed };
        self.suppressed = 0;
        self.announced = true;
        self.notice = false;
        self.last_line = Some(now);
        Some(line)
    }

    fn streak_open(&self) -> bool {
        self.streak > 0
    }

    /// 연속열을 닫는다. 기록된(announced) 연속열만 회복 1줄 — 기록되지 않은 연속열의 오류는 이미
    /// 억제 건수에 들어 있어 다음 줄로 이월된다.
    fn on_success(&mut self, now: std::time::Instant) -> Option<AcceptLogLine> {
        if self.streak == 0 {
            return None;
        }
        let errors = self.streak;
        let elapsed = self
            .streak_started
            .map_or(std::time::Duration::ZERO, |t| now.saturating_duration_since(t));
        self.streak = 0;
        self.streak_started = None;
        if !self.announced {
            return None;
        }
        self.announced = false;
        let line = AcceptLogLine::Recovered { errors, elapsed, suppressed: self.suppressed };
        self.suppressed = 0;
        self.last_line = Some(now);
        Some(line)
    }
}

/// 롤백 노브 판정(순수) — 값이 u64 로 0 이면(`0`·` 0 `·`00`) 종전 정책, 그 밖(미설정 포함)은 게이트 켬.
/// 불리언이라 노브로 sleep 을 늘려 ④ 증폭 경로를 다시 여는 것이 구조적으로 불가능하다.
#[cfg(unix)]
fn parse_accept_error_gate(raw: Option<&str>) -> bool {
    !matches!(raw.map(|v| v.trim().parse::<u64>()), Some(Ok(0)))
}

/// `CYS_ACCEPT_ERROR_GATE` — accept 루프 진입 때 1회 읽는다(데몬 env 는 수명 동안 불변).
#[cfg(unix)]
fn accept_error_gate_enabled() -> bool {
    parse_accept_error_gate(cys::env_compat("CYS_ACCEPT_ERROR_GATE").as_deref())
}

#[cfg(unix)]
async fn accept_loop(daemon: Arc<Daemon>, socket_path: &std::path::Path) {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt;
    // ★W1: startup 락 획득·heartbeat spawn·상태 디렉터리 선생성은 부트 부수효과보다 먼저 실행돼야
    // 하므로 main()으로 전진했다(경쟁 패자가 부수효과 실행 전 즉사). 락 파일 핸들은 main 스코프에서
    // 데몬 수명 동안 보유된다. 여기(accept_loop)에는 소켓 바인드·수신 준비만 남긴다.
    // Refuse to start if a live daemon already owns the socket (중복 기동 방지 — 거버넌스 철학).
    if daemon.endpoint_lock_error.is_some() {
        // The tolerated fallback may serve status and direct typing. Hold
        // inherited queue work before binding if custody is unresolved.
        let _ = daemon.queue_quarantine_refusal();
    }
    if socket_path.exists() {
        if std::os::unix::net::UnixStream::connect(socket_path).is_ok() {
            eprintln!(
                "error: another cysd is already listening on {}",
                socket_path.display()
            );
            std::process::exit(1);
        }
        let _ = std::fs::remove_file(socket_path);
    }
    let listener = tokio::net::UnixListener::bind(socket_path)
        .unwrap_or_else(|e| panic!("bind {} failed: {e}", socket_path.display()));
    // 소켓 파일은 소유자만 read/write — 인증 없는 제어 채널을 같은 UID로 한정한다.
    // (master·worker·gemini·codex 노드는 모두 오너 UID로 도는 단일 사용자 구조)
    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600));

    // ★W2 콜드부트 자동 복원: 소켓 바인드·수신 준비가 끝난 '이후'에만 1회 발화한다(자식
    // phoenix가 이 데몬 소켓으로 즉시 RPC할 수 있어야 하므로 바인드 성공이 선행 조건).
    // raw `cys restore`가 아니라 phoenix를 태워 desired_roster·묘비·회로차단기·저널을 경유한다.
    // ★P0-7(D1/W5): prune + auto-restore 를 공통 post_listen_boot 로 — Windows accept_loop 와 동일 함수 호출
    //   (한쪽만 배선되던 미배선 결함 봉인). state_dir 은 함수 내부에서 canonical 매핑으로 재계산.
    post_listen_boot(socket_path, &daemon);

    // ★F / G-01 rev2: 오류 분류·표본 로그. 노브는 여기서 1회(0 = 종전 정책: 즉시 재시도·매 오류 로그).
    let gate_on = accept_error_gate_enabled();
    let mut log_gate = AcceptLogGate::default();
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                if gate_on && log_gate.streak_open() {
                    if let Some(AcceptLogLine::Recovered { errors, elapsed, suppressed }) =
                        log_gate.on_success(std::time::Instant::now())
                    {
                        let _ = writeln!(
                            std::io::stderr(),
                            "accept recovered: 연속 {errors}건 오류 뒤 수락 재개 ({}ms · 억제 {suppressed}건)",
                            elapsed.as_millis()
                        );
                    }
                }
                // T1-3 발신자 신원: 커널이 보증하는 peer pid (자기신고 from의 검증 토대)
                let caller_pid = peer_pid(&stream);
                let peer = cys::app_only::peer(std::os::fd::AsRawFd::as_raw_fd(&stream));
                let daemon = Arc::clone(&daemon);
                tokio::spawn(PEER.scope(peer, async move {
                    handle_connection(daemon, Box::new(stream) as Stream, caller_pid).await;
                }));
            }
            Err(e) => {
                // 로그 쓰기 실패는 무시한다(`eprintln!` 은 실패 시 패닉 → 이 루프는 main 태스크 → 데몬 사망).
                let delay = accept_err_arm_delay(gate_on, e.raw_os_error());
                if !gate_on {
                    let _ = writeln!(std::io::stderr(), "accept error: {e}");
                } else if let Some(AcceptLogLine::Error { streak, suppressed }) =
                    log_gate.on_error(e.raw_os_error(), std::time::Instant::now())
                {
                    let _ = writeln!(
                        std::io::stderr(),
                        "accept error: {e} (연속 {streak}건째 · 직전 기록 이후 억제 {suppressed}건 · {}ms 후 재시도 · 표본: 연속열 시작·errno 변경 ≥1s, 그 외 60s)",
                        delay.as_millis()
                    );
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }
}

fn daemon_with_queue_startup(
    socket: &std::path::Path,
    endpoint_lock: Option<&std::fs::File>,
) -> Arc<Daemon> {
    let root = state::state_dir(socket);
    let mut told = Vec::new();
    let selected = std::fs::create_dir_all(&root)
        .and_then(|()| queue_quarantine::startup(&root, socket, endpoint_lock, &mut told));
    let daemon = match selected {
        Ok(startup) => Daemon::new_from_queue_startup(socket.to_owned(), startup),
        Err(error) => {
            eprintln!("queue held for {}: {error}", root.display());
            let daemon = Daemon::new_with_queue_held(socket.to_owned(), error.to_string());
            let held = daemon.queue_quarantine_refusal();
            told.extend(held.map(|why| format!("메시지 배달이 멈춰 있습니다. 자비스를 다시 시작하면 한 번 더 확인합니다. 이유: {why}")));
            daemon
        }
    };
    for line in &told {
        daemon.push_feed_notification("notification", "대기 중인 메시지", line, None);
    }
    daemon
}

/// ★W3 startup lock 획득 — 경합 시 데드맨 에스컬레이션(hung 홀더 회수·인수)까지 수행한다.
/// 성공 시 락파일에 자기 pid 기록 + heartbeat 초기 touch 후 락 핸들 반환(데몬 수명 동안 보유).
/// 락 파일 자체를 못 열면 None(기존 동작 — connect 점검만으로 진행).
/// 회수 실패·건강한 홀더·구 락파일(pid 미상)은 fail-closed로 exit(1)(dedupe 로그).
#[cfg(unix)]
fn acquire_startup_lock(
    lock_path: &std::path::Path,
    socket_path: &std::path::Path,
    state_dir: &std::path::Path,
) -> std::io::Result<std::fs::File> {
    use std::os::unix::io::AsRawFd;
    let mut file = match std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)
    {
        Ok(f) => f,
        Err(error) => return Err(error), // The existing lock-less startup fallback still proceeds.
    };
    let try_flock =
        |f: &std::fs::File| unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 };

    if try_flock(&file) {
        deadman::claim_lock(&mut file, state_dir);
        return Ok(file);
    }

    // ★WS-7: try_flock 실패는 곧바로 데드맨 판정으로 넘기지 않고 **지수 백오프+지터로 재시도**한다.
    // 근거: `cys doctor`가 진단 스팬 동안 같은 락을 순간 보유한다(cys.rs diag_orphan_socket·
    // diag_stale_lock). 재시도가 없으면 그 순간 부팅한 데몬이 홀더를 dead로 오판→회수 실패→
    // `dead-holder-reclaim-failed` **오사유로 exit(1)** 하고, 30회당 1줄 로그 억제(deadman.rs:197)와
    // launchd 10s 재기동이 겹쳐 **무로그 crashloop**이 된다.
    // ★적용 범위 엄수: 재시도는 **try_flock에만** 붙인다. judge_holder의 입력(holder_pid·responded·
    // hb_stale)과 진리표는 무접촉이다 — 데드맨 계약(X5·X6)을 침범하지 않는다.
    for backoff in lock_retry_schedule() {
        std::thread::sleep(jittered(backoff));
        if try_flock(&file) {
            deadman::claim_lock(&mut file, state_dir);
            return Ok(file);
        }
    }

    // 경합: 현재 홀더 상태 진단(pid·소켓 응답·heartbeat 신선도) → 판정.
    let holder_pid = deadman::read_holder_pid(lock_path);
    let responded = deadman::probe_holder(socket_path, deadman::PROBE_TIMEOUT);
    let hb_stale = deadman::heartbeat_stale(
        &deadman::heartbeat_path(state_dir),
        deadman::HEARTBEAT_STALE_THRESHOLD,
    );
    match deadman::judge_holder(holder_pid, responded, hb_stale) {
        deadman::HolderVerdict::Dead => {
            // 홀더 hung 확정 → 회수(SIGTERM→SIGKILL, cysd 검증 후) → 락 1회 재획득 시도.
            let pid = holder_pid.expect("Dead 판정은 pid 존재를 함의");
            if deadman::reclaim_from_dead_holder(pid, deadman::RECLAIM_GRACE, deadman::pid_is_cysd)
                && try_flock(&file)
            {
                deadman::claim_lock(&mut file, state_dir);
                eprintln!("[cysd] deadman: reclaimed startup lock from dead holder (pid {pid})");
                return Ok(file);
            }
            log_lock_loss(state_dir, lock_path, "dead-holder-reclaim-failed");
            std::process::exit(1);
        }
        deadman::HolderVerdict::Healthy => {
            log_lock_loss(state_dir, lock_path, "healthy-holder");
            std::process::exit(1);
        }
        deadman::HolderVerdict::FailClosed => {
            // 구 락파일(pid 미상) — 오살상 방지 위해 개입하지 않고 exit.
            log_lock_loss(state_dir, lock_path, "unknown-holder-pid");
            std::process::exit(1);
        }
    }
}

/// startup flock 재시도 백오프 스케줄(순수 — 테스트 가능). 기본 50→100→200→400→800ms(총 1550ms).
/// 총 예산이 1초를 넘어야 doctor의 순간 보유(진단 2건 연속 + 테스트 노브)를 흡수한다.
/// `CYS_LOCK_RETRY_MS`로 총 예산을 주입할 수 있다(테스트 결정론용 — 0이면 재시도 없음).
fn lock_retry_schedule() -> Vec<std::time::Duration> {
    schedule_for_budget(
        std::env::var("CYS_LOCK_RETRY_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1550),
    )
}

fn schedule_for_budget(budget_ms: u64) -> Vec<std::time::Duration> {
    let mut out = Vec::new();
    let (mut used, mut step) = (0u64, 50u64);
    while used < budget_ms {
        let d = step.min(budget_ms - used);
        out.push(std::time::Duration::from_millis(d));
        used += d;
        step = (step * 2).min(800);
    }
    out
}

/// 백오프에 ±20% 지터 — 여러 데몬이 동시에 재시도해 같은 순간에 몰리는 thundering herd를 흩는다.
/// 신규 크레이트 금지 계약을 지키려 시스템 시각 나노초를 엔트로피로 쓴다(공정성 요구 없음).
fn jittered(d: std::time::Duration) -> std::time::Duration {
    let ms = d.as_millis() as u64;
    if ms < 5 {
        return d;
    }
    let span = ms / 5;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|x| x.subsec_nanos() as u64)
        .unwrap_or(0);
    std::time::Duration::from_millis(ms + (nanos % (2 * span + 1)) - span)
}

/// ★W3 crashloop 로그 dedupe — 동일 사유 연속 패배는 N회당 1줄만(누적 카운트 병기).
/// 상태는 state_dir 파일 기반(프로세스가 매번 새로 뜨므로 in-memory 불가).
#[cfg(unix)]
fn log_lock_loss(state_dir: &std::path::Path, lock_path: &std::path::Path, reason: &str) {
    let state_path = state_dir.join("lockloss.state");
    let prev = std::fs::read_to_string(&state_path).ok();
    let (should_log, count, new_state) =
        deadman::dedupe_loss_log(prev.as_deref(), reason, deadman::LOCK_LOSS_LOG_EVERY_N);
    let _ = std::fs::write(&state_path, new_state);
    if should_log {
        eprintln!(
            "error: another cysd holds the startup lock ({}) — reason={reason}, occurrence #{count}",
            lock_path.display()
        );
    }
}

/// ★W2 콜드부트 자동 복원 판정(순수 함수 — 부수효과 없음, 단위 테스트 가능).
/// opt-out(CYS_NO_AUTORESTORE)이 아니면 항상 Ready — ★B1: phoenix 는 바이너리 임베드본이 권위이므로
/// 디스크 팩 phoenix 부재가 "미설치 skip"이 아니다(임베드 추출로 실행). args[0]=디스크 phoenix(폴백 후보).
#[derive(Debug, PartialEq)]
enum AutoRestore {
    /// CYS_NO_AUTORESTORE=1 — 사용자가 콜드부트 복원을 껐다.
    OptedOut,
    /// 스폰 대상: `python3 <phoenix> restore --auto`. args[0]=디스크 phoenix(B1 폴백 후보).
    /// ★W1/B3(§5-1): env 에 PHOENIX_CYS(exe 옆 cys 절대경로)·PATH(runtime 선두주입)를 주입한다 —
    /// GUI/데몬 최소 PATH(/usr/bin:/bin:…)에서 phoenix 가 `cys` 를 못 찾아 FileNotFoundError→exit 1
    /// 침묵사하던 라이브 결함(2026-07-06 실증)의 근원 수리. 순수 판정이라 단위 테스트로 env 를 검증한다.
    Ready {
        program: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
}

/// ★W1/B3: exe_dir·current_path 를 인자로 받는 순수 함수(부수효과 없음·env 주입까지 단위 테스트 가능).
/// ★W6/E1: socket_path 를 phoenix 에 `--socket` 으로 명시 전달 — phoenix 의 상태 디렉터리(topology/desired/저널)가
/// 데몬 자신의 소켓에서 파생되게 한다. 프로덕션 무변경(dirname(라이브 소켓)==phoenix LIVE_STATE 로 동일 해석)이면서,
/// 격리 상태 디렉터리 E2E(데몬 교체 시뮬레이션)에서 phoenix 가 올바른 격리 소켓/상태를 타게 하는 enabler다.
fn decide_auto_restore(
    pack_dir: &std::path::Path,
    opted_out: bool,
    exe_dir: &std::path::Path,
    current_path: &str,
    socket: &str,
) -> AutoRestore {
    if opted_out {
        return AutoRestore::OptedOut;
    }
    // ★B1: 디스크 존재 게이트 제거 — 임베드본이 권위(디스크 부재여도 추출 실행). 이 경로는 폴백 후보다.
    let phoenix = pack_dir.join("bin").join("javis_phoenix.py");
    let mut env: Vec<(String, String)> = Vec::new();
    // PHOENIX_CYS: 데몬 exe 옆 동봉 cys 절대경로. 실존할 때만 주입한다(없으면 phoenix 의 which→표준경로
    // 폴백에 맡긴다 — 존재하지 않는 경로를 강제 주입해 재차 FileNotFoundError 를 만들지 않는다).
    let cys_name = if cfg!(windows) { "cys.exe" } else { "cys" };
    let cys_path = exe_dir.join(cys_name);
    if cys_path.is_file() {
        env.push((
            "PHOENIX_CYS".to_string(),
            cys_path.to_string_lossy().into_owned(),
        ));
    }
    // PATH 재합성 — pane 자식(state.rs)과 동일 유틸 재사용(중복 구현 금지). 무변경이면 None(무주입).
    if let Some(newp) = cys::runtime_prefixed_path(exe_dir, current_path) {
        env.push(("PATH".to_string(), newp));
    }
    // ★B3(§2 축B): 인터프리터 절대경로 해석 — 동봉 runtime python3 우선(win runtime\python\python3.exe /
    // mac Resources/runtime/python/bin/python3), 없으면 "python3" 리터럴(PATH 폴백). 순정 Windows(python3 부재)·
    // mac CLT 미설치 소비자에서 첫 스폰 단절(P0-7·P1-9)을 절대경로로 끊는다. PATH 선두주입과 이중 방어.
    let python = bundled_python3(exe_dir).unwrap_or_else(|| "python3".to_string());
    env.push(("CYS_RESTORE_AUTO".to_string(), "1".to_string())); // A5816: `cys restore` leaves a seat gone for a day (cys::gone_for_a_day)
    // args[0]=디스크 phoenix(폴백 후보) · 이후 `--socket <s> restore --auto`. spawn 이 args[0]을 실 실행원으로 교체.
    AutoRestore::Ready {
        program: python,
        args: vec![
            phoenix.to_string_lossy().into_owned(),
            "--socket".to_string(),
            socket.to_string(),
            "restore".to_string(),
            "--auto".to_string(),
        ],
        env,
    }
}

/// 메타버스 오피스 브리지(팩 javis_hud_bridge.py · 127.0.0.1 한정) 자동기동 — CC "🏢 오피스" 탭이
/// 수동 python3 기동 없이 항상 열리게 한다. 단일 인스턴스 가드: HUD 포트가 이미 listen 중이면
/// (선행 cysd·수동 기동) 스폰하지 않는다 — 동일 서버 누적이 구조적으로 0(자원 거버넌스 '누적·미종료' 차단).
/// 사망·부재는 주기 재확인이 이어받는다. ★(0.14.44) 데몬이 정상 종료(`process::exit`)·강제 종료돼도 브리지가 같이 죽는다는 보장은 `kill_on_drop` 이 아니라 managed 모드의 **표준입력 수명줄**이다
/// (legacy — 윈도우 기본 — 에서는 종전처럼 살아남는다[실측 R4]).
/// CYS_NO_OFFICE_BRIDGE=1 opt-out · 팩에 브리지 부재(구팩)면 조용히 skip.
/// python 해석·PATH·cys 주입은 auto-restore(★B3)와 동일 SOT(bundled_python3·runtime_prefixed_path).
#[deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
fn spawn_office_bridge(state_dir: std::path::PathBuf, socket_path: std::path::PathBuf) {
    if cys::env_compat("CYS_NO_OFFICE_BRIDGE").map(|v| v == "1").unwrap_or(false) {
        eprintln!("[cysd] office-bridge skipped (CYS_NO_OFFICE_BRIDGE=1)");
        return;
    }
    // ★(0.14.44 · B1) 브리지는 **본부 데몬만** 띄운다 — 부서 데몬이 띄우면 그 부서의 좌석을 "본부 · CEO"로 보여 주고 진짜 본부 좌석이 화면에서 사라졌다[실측 R3-b].
    //   판별은 데몬 자신의 소켓 경로 하나(`cys::is_dept_socket`). 손잡이 `CYS_OFFICE_BRIDGE_ANY_OWNER=1` → 종전처럼 어느 데몬이든(환경도 그대로 물려준다).
    let any_owner = crate::knobs::bridge_any_owner();
    if !crate::office_bridge::owner_may_spawn(&socket_path, any_owner) {
        eprintln!("[cysd] office-bridge skipped (dept daemon)");
        return;
    }
    let script = cys::pack::pack_dir().join("bin").join("javis_hud_bridge.py");
    if !script.is_file() {
        return; // 구팩(브리지 미배포) — 다음 팩 업데이트가 채운다.
    }
    let port: u16 = crate::office_bridge::bridge_port();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    tokio::spawn(async move {
        use crate::knobs::BridgeMode;
        let exe_dir_ref = exe_dir.as_deref().unwrap_or_else(|| std::path::Path::new("."));
        let python = bundled_python3(exe_dir_ref).unwrap_or_else(|| "python3".to_string());
        let log_path = state_dir.join("office-bridge.log");
        // ★(0.14.44 · B3·B7) 감독 상태 — 재기동 상한(30분 3회) · 죽은 뒤 대기 단계 · 옛 브리지 교체(데몬 수명당 한 번). 데몬의 잠금은 하나도 쥐지 않는다.
        let started = std::time::Instant::now();
        let mut limiter = crate::office_bridge::SpawnLimiter::default();
        let mut deaths: u32 = 0;
        let mut replace_done = false;
        let mut replace_rounds: u32 = 0;
        loop {
            // 스폰마다 읽는다 — 실행 중에 정책 파일로 `legacy` 가 되면 **다음 스폰부터** 적용된다(수명줄로 이어진 지금의 브리지를 그 자리에서 넘기지 않는다).
            let mode = crate::knobs::bridge_mode();
            let managed = mode == BridgeMode::Managed;
            // 단일 인스턴스 가드 — 이미 서비스 중(선행 데몬·수동 기동)이면 스폰하지 않고 재확인만.
            let port_busy = if managed {
                matches!(
                    tokio::time::timeout(
                        std::time::Duration::from_secs(2),
                        tokio::net::TcpStream::connect(("127.0.0.1", port)),
                    )
                    .await,
                    Ok(Ok(_))
                )
            } else {
                tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok()
            };
            if port_busy {
                // ★(0.14.44 · B7 · 맥) 판을 올린 직후 남아 있는 **옛 세대** 브리지를 한 번 교체한다 — 브리지는 데몬·앱과 따로 살아남아[실측 R4] 0.14.43 의 브리지가 포트를 쥐고
                //   있으면 새 판의 수정이 재부팅 전까지 닿지 않는다. 옛 세대 확인 + 토큰으로 가린 포트 주인 + 경로 완전 일치 + 후보 하나일 때만(절차는 office_bridge::replace_old_bridge).
                if managed
                    && !replace_done
                    && cfg!(target_os = "macos")
                    && crate::knobs::bridge_replace_old_enabled()
                {
                    let owners = crate::office_bridge::owner_dirs(
                        &state_dir,
                        &script,
                        &std::env::var("CYS_DEPTS_JSON")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_else(|_| cys::home_dir().join(".cys").join("depts.json")),
                        &cys::home_dir(),
                    );
                    let step = tokio::task::spawn_blocking(move || {
                        crate::office_bridge::replace_old_bridge(
                            &crate::office_bridge::RealReplaceEnv { port },
                            &owners,
                        )
                    })
                    .await;
                    use crate::office_bridge::ReplaceStep as Rs;
                    match step {
                        Ok(Rs::Replaced { pid, owner, children }) => {
                            replace_done = true;
                            eprintln!("[cysd] office-bridge: 옛 세대 브리지 교체(pid {pid} · 주인 {owner} · 이벤트 구독 자식 {children}개 정리) — 새 브리지를 띄운다");
                            continue; // 포트가 비었다 — 곧바로 새 브리지
                        }
                        Ok(Rs::PortNotFreed { pid }) => {
                            replace_done = true;
                            eprintln!("[cysd] office-bridge: 옛 브리지(pid {pid})가 종료 신호 뒤 3초 안에 포트를 놓지 않아 멈춘다(강제 종료 없음 · 이 데몬이 사는 동안 다시 시도하지 않는다)");
                        }
                        Ok(Rs::Changed) => {
                            replace_done = true;
                            eprintln!("[cysd] office-bridge: 후보 프로세스가 신호 직전에 달라져 교체를 중단한다(다시 시도하지 않는다)");
                        }
                        Ok(Rs::Ambiguous(n)) => {
                            replace_rounds += 1;
                            if replace_rounds >= crate::office_bridge::REPLACE_AMBIGUOUS_ROUNDS {
                                replace_done = true;
                                eprintln!("[cysd] office-bridge: 옛 브리지 후보가 하나로 좁혀지지 않아({n}개) 교체하지 않는다 — 옛 브리지를 계속 쓴다");
                            }
                        }
                        Ok(Rs::NoOwner) => {
                            // 주인을 가리지 못한 채 토큰을 포트 주인에게 60초마다 보내지 않게 — Ambiguous 와 같은 주기 상한(리뷰 1 의 5번).
                            replace_rounds += 1;
                            if replace_rounds >= crate::office_bridge::REPLACE_AMBIGUOUS_ROUNDS {
                                replace_done = true;
                                eprintln!("[cysd] office-bridge: 옛 세대 브리지의 주인을 가리지 못해 교체하지 않는다 — 옛 브리지를 계속 쓴다");
                            }
                        }
                        Ok(Rs::NotOld) | Err(_) => {}
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                continue;
            }
            // ★(0.14.44 · B3) 재기동 상한 — 30분에 3회. 넘으면 30분 쉬고(로그 한 줄) 다시 센다. 종전(legacy)에는 상한이 없다.
            if managed {
                let now = started.elapsed().as_secs_f64();
                if let crate::office_bridge::SpawnGate::Rest(secs) = limiter.gate(now) {
                    eprintln!("[cysd] office-bridge: 30분 안에 {}회 띄웠다 — {secs}초 쉬고 다시 센다(재기동 상한)", crate::office_bridge::RESTART_MAX);
                    tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
                    continue;
                }
            }
            let pack_version = crate::office_bridge::installed_pack_version(&cys::pack::pack_dir());
            let plan = crate::office_bridge::spawn_plan(&socket_path, any_owner, mode, pack_version.as_deref());
            let mut cmd = tokio::process::Command::new(&python);
            cmd.arg(&script)
                // 브리지의 cys 호출이 라이벌 데몬을 autostart하는 재귀 차단(auto-restore와 동일 계약).
                .env("CYS_NO_AUTOSTART", "1")
                // ★SEAL-1: 브리지는 **장수 프로세스**라 import 표면이 가장 넓다 — 번들 python 이
                // 여기서 `.pyc` 를 쓰면 코드서명 봉인이 깨진다. tokio 빌더라 python_command 팩토리를
                // 못 쓰므로 같은 상수를 직접 소비한다(규약 산재 아님 · lib.rs ENV_PY_NO_BYTECODE).
                .env(cys::ENV_PY_NO_BYTECODE, cys::PY_NO_BYTECODE_ON)
                // 런타임 상태는 팩 트리 밖으로(팩 본체 오염 0 — 팩 편입 계약 HUD_STATE_DIR).
                .env("HUD_STATE_DIR", state_dir.join("office-bridge"))
                .kill_on_drop(true);
            // ★(0.14.44 · B1·B2) 더하는 설정: `CYS_SOCKET`(이 데몬 — 본부) · managed 면 수명줄(`HUD_LIFELINE=stdin` + 표준입력 파이프)과 `HUD_PACK_VERSION`.
            //   legacy 는 표준입력 `null` · 수명줄 환경 없음 = 0.14.43 의 스폰 설정(윈도우 기본 · 단위 시험이 고정한다).
            for (k, v) in &plan.env {
                cmd.env(k, v);
            }
            if plan.stdin_piped {
                cmd.stdin(std::process::Stdio::piped());
            } else {
                cmd.stdin(std::process::Stdio::null());
            }
            {
                // Windows: 콘솔 없는 cysd가 콘솔 자식(python3.exe)을 그냥 스폰하면 새 콘솔 창이
                // 할당된다(Win11 기본터미널=WT → AppData 경로 제목의 검은 상주 탭). 브리지는
                // 장수 프로세스라 앱 기동마다 빈 터미널 창이 함께 뜨던 실사고(2026-07-10)의 주범.
                use crate::state::HideConsole;
                cmd.hide_console();
            }
            if let Some(newp) =
                cys::runtime_prefixed_path(exe_dir_ref, &std::env::var("PATH").unwrap_or_default())
            {
                cmd.env("PATH", newp);
            }
            let cys_name = if cfg!(windows) { "cys.exe" } else { "cys" };
            let cys_path = exe_dir_ref.join(cys_name);
            if cys_path.is_file() {
                cmd.env("HUD_CYS_BIN", &cys_path); // 사이드카 cys 절대경로(PHOENIX_CYS 주입과 동일 패턴)
            }
            match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
                Ok(log) => {
                    if let Ok(err) = log.try_clone() {
                        cmd.stderr(err);
                    }
                    cmd.stdout(log);
                }
                Err(_) => {
                    cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                }
            }
            let mut delay_secs: u64 = 60;
            match cmd.spawn() {
                Ok(mut child) => {
                    let born = std::time::Instant::now();
                    if managed {
                        limiter.record(started.elapsed().as_secs_f64());
                    }
                    eprintln!("[cysd] office-bridge spawned (127.0.0.1:{port})");
                    if managed {
                        // ★(0.14.44 · B2) 표준입력의 **쓰기 쪽을 스폰 직후 자식 객체에서 꺼내** 감독 태스크가 따로 쥔다 — `child.wait()` 는 기다리기 전에 자식의 표준입력을 닫는다.
                        let lifeline = child.stdin.take();
                        let exit = crate::office_bridge::supervise_managed_child(
                            &mut child,
                            lifeline,
                            port,
                            &cys::pack::pack_dir(),
                        )
                        .await;
                        match exit {
                            crate::office_bridge::SuperviseExit::Died => {
                                eprintln!("[cysd] office-bridge exited — 곧 다시 확인");
                            }
                            crate::office_bridge::SuperviseExit::Stopped { reason, how } => {
                                eprintln!("[cysd] office-bridge: {reason} — 끝내고 다시 띄운다({how})");
                            }
                        }
                        // 죽은 뒤 기다리는 시간은 5초 → 30초 → 60초로 늘린다(오래 산 자식이었으면 처음부터 다시).
                        if born.elapsed().as_secs_f64() >= crate::office_bridge::HEALTHY_LIFE_SECS {
                            deaths = 1;
                        } else {
                            deaths += 1;
                        }
                        delay_secs = crate::office_bridge::restart_delay_secs(deaths);
                    } else {
                        let _ = child.wait().await; // 사망 감지 → 아래 백오프 후 루프가 재스폰 판단
                        eprintln!("[cysd] office-bridge exited — 60s 후 재확인");
                    }
                }
                Err(e) => eprintln!("[cysd] office-bridge spawn failed: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(delay_secs)).await;
        }
    });
}

/// ★B3: 동봉 runtime python3 절대경로(exe 옆 번들). runtime_bin_dirs(pane 자식과 동일 SOT)에서 python3 실행파일을
/// 찾는다. 없으면 None(호출측이 "python3" 리터럴로 폴백 — PATH 선두주입이 동봉본을 잡거나 시스템 python3).
pub(crate) fn bundled_python3(exe_dir: &std::path::Path) -> Option<String> {
    let names: &[&str] = if cfg!(windows) {
        &["python3.exe", "python.exe"]
    } else {
        &["python3"]
    };
    for d in cys::runtime_bin_dirs(exe_dir) {
        for n in names {
            let p = d.join(n);
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// ★P0-7 최종 층위(D1/W5·CI 28780215417 계열): 소켓/파이프 listening 직후 공통 부트 — **양 플랫폼 accept_loop가
/// 반드시 호출한다**. ①이전 실행 잔재 phoenix-embed prune(temp 누수 0) ②콜드부트 auto-restore 1회 발화.
/// state_dir 은 canonical 매핑(crate::state::state_dir — Windows LOCALAPPDATA/cys/<slug>·unix 소켓 부모)으로
/// 계산해 phoenix·스모크와 로그 경로가 일치한다(unix 의 socket_path.parent()는 Windows 파이프엔 부적합).
/// ★과거 `#[cfg(windows)] accept_loop` 에 이 호출이 없어(unix 만 배선) Windows 는 auto-restore 가 발동조차
/// 안 하고(triggered/skipped 라인 전무) phoenix-restore.log 가 빈 파일이던 P0-7 마지막 결함(CI 주입 우회가
/// 가려온 미배선)을 봉인. cfg 무관 단일 함수라 한쪽 누락이 재발하지 않는다(회귀 테스트로 소스 잠금).
fn post_listen_boot(socket_path: &std::path::Path, daemon: &Arc<Daemon>) {
    // 「스스로 해결」(T6 · C7 O-C7-3 / RULINGS F8): the listener is bound and the startup lock is held —
    // the readiness flag and its time are set FIRST, at one instant; the appended job does nothing before.
    crate::repair_job::mark_ready(daemon);
    // No validation on the listener thread. The first stock hook has its own deadline.
    if !cfg!(test) {
        drop(tokio::task::spawn_blocking(|| {
            if cys::pack::pack_current_for(env!("CARGO_PKG_VERSION")) {
                cys::living_rules::activation::after_install(&cys::pack::pack_dir(), env!("CARGO_PKG_VERSION"));
            }
        }));
    }
    // R4: the living rules renew themselves in the background - the first look one minute after start, then every ten minutes
    if !cfg!(test) {
        crate::renewal_look::spawn(Arc::clone(daemon));
    }
    let state_dir = crate::state::state_dir(socket_path);
    crate::claude_slot::fence_startup_recovery(daemon);
    prune_stale_phoenix_embed(&state_dir);
    spawn_auto_restore(&state_dir, socket_path, daemon);
    spawn_deferred_agy_statusline_reconcile();
    // A4578 A5 P3: only the base of this account, on its default socket and own list, starts lanes again (lane_watch.rs)
    let home = cys::home_dir();
    let own = *socket_path == cys::default_socket_path()
        && lane_start::account_start(&home, &cys::lane::registry_path(), lane_start::account_home().as_deref());
    if !cfg!(test) && own {
        let d = Arc::clone(daemon); // Q2 a: the owner's one notice, in the feed
        let notify = move |t: &str| d.push_feed_notification("warn", "Department stopped three times", t, None);
        let watch = std::thread::Builder::new().name("lane-watch".into()).spawn(move || lane_watch::run_watch_for(&home, 0, &notify));
        let _ = watch.map_err(|e| eprintln!("[cysd] the lane watcher did not start: {e}"));
    }
}

/// ★(0.14.45 · B1) agy 상태줄 조정(윈도우 실연 검사 포함)을 **소켓 바인드 뒤** 별도 스레드에서 매 부트 한 번 한다 —
/// 데몬 락 0 · 결과는 로그 한 줄(실패해도 데몬·설치는 유효). 이미 연결·전에 연결·같은 버전 실패 기록이면 stat 몇 번으로 끝난다.
/// 스레드 생성 실패도 로그 한 줄이다(조정은 다음 설치 경로·`cys doctor --fix` 가 다시 한다).
fn spawn_deferred_agy_statusline_reconcile() {
    // 표식은 **여기서 동기로** 내린다 — 스레드 생성이 실패해도 그 뒤 설치 경로(런타임 pack-update)가 영영 미뤄지지 않는다.
    cys::pack::end_agy_statusline_deferral();
    let spawned = std::thread::Builder::new().name("cysd-agy-statusline".into()).spawn(|| {
        if cys::pack::run_deferred_agy_statusline_reconcile() {
            eprintln!("[cysd] agy 상태줄 조정(부트에서 미뤄 둔 실연 검사) 완료");
        }
    });
    if let Err(e) = spawned {
        eprintln!("[cysd] agy 상태줄 조정 스레드 생성 실패 — 건너뜀(다음 설치 경로·cys doctor --fix 가 다시 한다): {e}");
    }
}

/// 콜드부트 auto-restore를 detached 스폰한다(env에 CYS_NO_AUTOSTART=1 — 자식 CLI가 라이벌
/// 데몬을 autostart하는 재귀를 차단). 대기 스레드가 자식을 reap해 좀비 잔존을 막는다.
/// ★W1: PHOENIX_CYS·PATH 주입(§5-1 침묵사 근원 수리) · stdout/stderr 를 null 대신 phoenix-restore.log 로
/// 캡처(P0-5 사후 진단 불가 수리) · exit 계약 처리(5·6=재시도 금지, 그 외 비0=60s 후 1회 재시도).
fn spawn_auto_restore(
    state_dir: &std::path::Path,
    socket_path: &std::path::Path,
    daemon: &std::sync::Arc<Daemon>,
) {
    let opted_out = cys::env_compat("CYS_NO_AUTORESTORE")
        .map(|v| v == "1")
        .unwrap_or(false);
    // exe_dir(데몬 바이너리 디렉터리) — PHOENIX_CYS·PATH 계산 기준.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let current_path = std::env::var("PATH").unwrap_or_default();
    let exe_dir_ref = exe_dir.as_deref().unwrap_or_else(|| std::path::Path::new("."));
    let socket = socket_path.to_string_lossy();
    match decide_auto_restore(&cys::pack::pack_dir(), opted_out, exe_dir_ref, &current_path, &socket) {
        AutoRestore::OptedOut => {
            eprintln!("[cysd] auto-restore skipped (CYS_NO_AUTORESTORE=1)");
        }
        AutoRestore::Ready { program, mut args, env } => {
            // args = [disk_phoenix, "restore", "--auto"]. disk_phoenix 는 B1 폴백 후보.
            let disk_phoenix = std::path::PathBuf::from(args.remove(0));
            let tail = args; // ["restore","--auto"]
            let log_path = state_dir.join("phoenix-restore.log");
            let state_dir = state_dir.to_path_buf();
            let daemon = daemon.clone();
            let socket_owned = socket.to_string();
            std::thread::spawn(move || {
                let log_for_panic = log_path.clone();
                // ★P0-5 침묵사 차단(D3/W5·CI 28780215417 실증: auto-restore 스레드가 std/time.rs panic 으로 즉사
                //   → phoenix-restore.log 빈 파일·원인 불가시). 스레드 본문을 guard_restore_panic(catch_unwind)로
                //   감싸 panic 을 삼키지 않고 stderr + phoenix-restore.log 에 **1회 기록**한다 — 무한 재스폰 금지
                //   (재기동은 다음 데몬 부트/schtasks 소관). 이 웨이브가 죽이려는 '스레드 침묵사' 클래스의 구조 수리.
                guard_restore_panic(&log_for_panic, || {
                    // ★(0.14.56 PHX · r2 §3) 사용자 스크립트 결정이 먼저다 — allow 파일이 없으면 열기 한 번의 실패로
                    //   끝나고(C1) 아래는 오늘과 같은 길이다.
                    let pre = read_prerestore();
                    // ★B1: 임베드 추출 실행 우선(바이너리=스크립트 동일 커밋 하드보장) → 실패 시 manifest-검증 디스크 폴백.
                    match resolve_phoenix_source(&state_dir, &disk_phoenix, &program, &daemon) {
                        PhoenixResolve::Ready { script, cleanup } => {
                            let mut run_args = vec![script.to_string_lossy().into_owned()];
                            run_args.extend(tail);
                            // ★(0.14.56 PHX · r2 §7) 결과 파일 채널의 자리 — 추출 트리 E, 디스크 폴백이면 부트별 디렉터리.
                            let own_rdir = if cleanup.is_none() { authority_results_dir(&state_dir) } else { None };
                            let rdir = cleanup.clone().or_else(|| own_rdir.clone());
                            let run = AuthorityRun {
                                daemon: &daemon,
                                program: &program,
                                script: &script,
                                socket: &socket_owned,
                                args: &run_args,
                                env: &env,
                                log_path: &log_path,
                                state_dir: &state_dir,
                                rdir: rdir.as_deref(),
                                roots_at_plan: None,
                            };
                            prerestore_then_authority(&run, cleanup.as_deref(), pre);
                            if let Some(dir) = own_rdir {
                                let _ = std::fs::remove_dir_all(&dir);
                            }
                            // temp 누수 0: 추출본은 실행 후 정리(디스크 폴백은 cleanup=None).
                            if let Some(dir) = cleanup {
                                let _ = std::fs::remove_dir_all(&dir);
                            }
                        }
                        PhoenixResolve::Failed(reason) => {
                            eprintln!("[cysd] auto-restore ABORTED — 안전한 phoenix 없음: {reason}");
                            daemon.push_feed_notification(
                                "error",
                                "auto-restore 중단",
                                &format!("안전한 phoenix 실행원 없음(임베드 추출·디스크 폴백 모두 실패): {reason}"),
                                None,
                            );
                        }
                    }
                });
            });
            eprintln!("[cysd] auto-restore triggered (phoenix restore --auto · 임베드 추출 우선)");
        }
    }
}

/// ★B1 phoenix 실행원 해석 결과.
enum PhoenixResolve {
    /// 실행 가능한 phoenix 스크립트. cleanup=Some(dir)면 실행 후 그 임시 디렉터리를 정리한다(추출본).
    Ready {
        script: std::path::PathBuf,
        cleanup: Option<std::path::PathBuf>,
    },
    /// 임베드 추출·디스크 폴백 모두 실패 — auto-restore 중단(사유 보고).
    Failed(String),
}

/// PACK_ALL 에서 phoenix 실행에 필요한 bin/ 트리(javis_phoenix.py + 형제 의존 javis_state_snapshot.py 등)를 추린다.
fn phoenix_embed_files() -> Vec<(&'static str, &'static str)> {
    cys::pack::PACK_ALL
        .iter()
        .copied()
        .filter(|(rel, _)| rel.starts_with("bin/"))
        .collect()
}

/// ★B1①: 임베드 phoenix 트리를 <state>/phoenix-embed/<version>-<uuid>/ 에 추출한다(버전+고유 ID 격리).
/// 추출 실패(공간·권한·noexec)는 Err — 호출측이 디스크 폴백으로 강등한다. 반환=(추출 루트, phoenix 스크립트 경로).
/// ★codex W4 major: 중간 실패(create_dir_all/write) 시 이미 만든 partial root 를 즉시 remove_dir_all(정리 후 Err)
///   — temp 누수 0(다음 부팅 prune 에 의존하지 않는다).
fn extract_phoenix_embed(
    state_dir: &std::path::Path,
) -> std::io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let version = env!("CARGO_PKG_VERSION");
    let uniq = {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{version}-{}-{nanos}", std::process::id())
    };
    let root = state_dir.join("phoenix-embed").join(uniq);
    let write_all = || -> std::io::Result<()> {
        let mut written = 0u32;
        for (rel, content) in phoenix_embed_files() {
            let path = root.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
            written += 1;
            // 테스트 seam: root+일부 파일 생성 후 강제 실패 주입(중간 실패 정리 결정론 검증).
            if written == 1 && std::env::var("CYS_PHOENIX_EXTRACT_FAIL").is_ok() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "injected mid-extraction failure",
                ));
            }
        }
        Ok(())
    };
    match write_all() {
        Ok(()) => {
            let script = root.join("bin").join("javis_phoenix.py");
            Ok((root, script))
        }
        Err(e) => {
            // partial root 즉시 정리(temp 누수 0). best-effort — 정리 실패해도 원 에러를 반환.
            let _ = std::fs::remove_dir_all(&root);
            Err(e)
        }
    }
}

/// ★B1③: 추출된 phoenix self-test — `<python> <script> --selftest` 가 exit 0 + "selftest ok" 응답이면 통과.
/// 실행성만 확인(데몬·상태 무접촉). 실패=false(호출측이 정리 후 디스크 폴백).
fn phoenix_self_test(python: &str, script: &std::path::Path) -> bool {
    use crate::state::HideConsole;
    // ★SEAL-1: 동봉 python 직스폰 — 팩토리가 PYTHONDONTWRITEBYTECODE 를 얹는다(번들 봉인 보호).
    let out = cys::python_command(python)
        .arg(script)
        .arg("--selftest")
        .env("CYS_NO_AUTOSTART", "1")
        .stdin(std::process::Stdio::null())
        .hide_console()
        .output();
    match out {
        Ok(o) => o.status.success() && String::from_utf8_lossy(&o.stdout).contains("selftest ok"),
        Err(_) => false,
    }
}

/// ★B1②④: phoenix 실행원 해석 — 임베드 추출+self-test 우선, 실패 시 manifest-해시 검증 디스크 폴백.
/// stale 디스크(임베드와 해시 불일치)는 거부+보고(구버전 phoenix 실행 금지). 전 폴백 실패=Failed.
fn resolve_phoenix_source(
    state_dir: &std::path::Path,
    disk_phoenix: &std::path::Path,
    python: &str,
    daemon: &std::sync::Arc<Daemon>,
) -> PhoenixResolve {
    // 1) 임베드 추출 우선.
    match extract_phoenix_embed(state_dir) {
        Ok((root, script)) => {
            if phoenix_self_test(python, &script) {
                return PhoenixResolve::Ready { script, cleanup: Some(root) };
            }
            let _ = std::fs::remove_dir_all(&root); // temp 누수 0(self-test 실패분 즉시 정리)
            eprintln!("[cysd] phoenix 임베드 self-test 실패 — 디스크 폴백 시도");
            daemon.push_feed_notification(
                "warn",
                "phoenix 임베드 self-test 실패",
                "임베드 추출본이 --selftest 를 통과하지 못함 — 디스크 폴백으로 강등(침묵 금지).",
                None,
            );
        }
        Err(e) => {
            eprintln!("[cysd] phoenix 임베드 추출 실패({e}) — 디스크 폴백 시도");
            daemon.push_feed_notification(
                "warn",
                "phoenix 임베드 추출 실패",
                &format!("추출 실패({e}) — manifest-검증 디스크 폴백으로 강등(침묵 금지)."),
                None,
            );
        }
    }
    // 2) 디스크 폴백 — ★codex W4 major: script-only 해시가 아니라 phoenix 실행 closure **전체**(phoenix_embed_files
    //    단일 소스 — 추출과 동일 목록)를 대조한다. javis_phoenix.py 만 일치하고 형제 의존(javis_state_snapshot.py)이
    //    부재/stale 인 디스크 팩이 통과하던 구멍을 막는다. 하나라도 불일치/부재=거부+어느 rel 인지 보고.
    match disk_fallback_verify(disk_phoenix) {
        Ok(()) => {
            eprintln!(
                "[cysd] phoenix 디스크 폴백 채택(전 closure 해시 일치·verified): {}",
                disk_phoenix.display()
            );
            PhoenixResolve::Ready {
                script: disk_phoenix.to_path_buf(),
                cleanup: None,
            }
        }
        Err(reason) => {
            daemon.push_feed_notification(
                "error",
                "phoenix 디스크 폴백 거부(stale/불완전)",
                &format!("디스크 팩 phoenix closure 검증 실패 — 실행 거부(구/불완전 phoenix 부활 금지): {reason}"),
                None,
            );
            PhoenixResolve::Failed(format!("디스크 폴백 closure 검증 실패 — {reason}"))
        }
    }
}

/// ★B1②(codex W4): 디스크 팩 phoenix closure 전체 검증 — phoenix_embed_files(추출과 동일 단일 소스)의
/// 각 rel 이 <pack>/<rel> 로 존재하고 임베드 내용과 해시 일치해야 Ok. 부재/불일치=Err(어느 rel 인지 명시).
/// disk_phoenix = <pack>/bin/javis_phoenix.py → pack_dir = 그 조부모(bin 의 부모).
fn disk_fallback_verify(disk_phoenix: &std::path::Path) -> Result<(), String> {
    let pack_dir = disk_phoenix
        .parent()
        .and_then(|bin| bin.parent())
        .ok_or_else(|| "디스크 phoenix 경로에서 pack_dir 파생 실패".to_string())?;
    let files = phoenix_embed_files();
    if files.is_empty() {
        return Err("임베드 phoenix closure 비었음(빌드 이상)".to_string());
    }
    for (rel, content) in files {
        let path = pack_dir.join(rel);
        match std::fs::read_to_string(&path) {
            Ok(disk) => {
                if cys::pack::content_hash_pub(&disk) != cys::pack::content_hash_pub(content) {
                    return Err(format!("stale(해시 불일치): {rel}"));
                }
            }
            Err(_) => return Err(format!("부재/읽기실패: {rel}")),
        }
    }
    Ok(())
}

/// ★B1: 이전 실행의 잔여 phoenix-embed 디렉터리를 정리한다(크래시로 cleanup 못한 잔재 — temp 누수 방지).
fn prune_stale_phoenix_embed(state_dir: &std::path::Path) {
    let root = state_dir.join("phoenix-embed");
    if let Ok(rd) = std::fs::read_dir(&root) {
        for ent in rd.flatten() {
            let _ = std::fs::remove_dir_all(ent.path());
        }
    }
}

/// ★W1 재시도 지연(codex major test seam): 기본 60000ms. CYS_AUTORESTORE_RETRY_DELAY_MS 로 override —
/// 테스트가 sleep 0 으로 결정론 검증(1차 비0→2차 NOOP·중복 스폰 0, 5/6 무재시도)을 돌리게 한다.
fn autorestore_retry_delay() -> std::time::Duration {
    let ms = std::env::var("CYS_AUTORESTORE_RETRY_DELAY_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60_000);
    std::time::Duration::from_millis(ms)
}

/// ★(0.14.56 PHX) authority 한 부팅분의 입력 — 루프·재확인·계획 호출이 같은 값을 쓴다.
struct AuthorityRun<'a> {
    daemon: &'a std::sync::Arc<Daemon>,
    program: &'a str,
    /// 실행할 phoenix(임베드 추출본 또는 검증된 디스크본) — 계획도 **같은** 스크립트로 묻는다(r1 §5-1).
    script: &'a std::path::Path,
    socket: &'a str,
    args: &'a [String],
    env: &'a [(String, String)],
    log_path: &'a std::path::Path,
    state_dir: &'a std::path::Path,
    /// 결과 파일·계획 출력의 자리(데몬 소유). None 이면 결과 채널이 없다.
    rdir: Option<&'a std::path::Path>,
    /// 관찰 이음매(r2 §9 D1-a): 계획을 띄우는 순간의 `restore_roots` 길이를 적는다. 프로덕션은 None.
    roots_at_plan: Option<&'a std::sync::Mutex<Vec<usize>>>,
}

/// 마지막 시도의 사실(r2 §7-1): exit · 결과 파일 바이트 · 결과 채널을 넘겼는가.
struct LastAttempt {
    exit: Option<i32>,
    result: Option<Vec<u8>>,
    channel: bool,
}

/// auto-restore 자식을 실행하고 exit 계약에 따라 처리한다. 비0(단 5·6 제외)은 delay 후 정확히 1회 재시도한다
/// — 재시도의 멱등성은 phoenix 의 lease·liveness 재산정에 맡긴다(수동 복원이 이미 끝났으면 재시도는 NOOP·중복 스폰 0).
/// ★(0.14.56 PHX · r2 §7-1) 시도마다 결과 파일 채널을 넘기고 **마지막 시도**의 사실을 돌려준다(판정은 호출자).
fn loop_auto_restore(run: &AuthorityRun) -> LastAttempt {
    let mut last = LastAttempt { exit: None, result: None, channel: false };
    loop_auto_restore_with(
        |attempt| {
            last = run_attempt_with_result(run, attempt);
            last.exit
        },
        autorestore_retry_delay(),
    );
    last
}

/// ★(0.14.56 PHX · r1 §8-2 · r2 §7-1) authority 1회 + 결과 파일. 시도 **전에** 그 자리의 파일을 지운다(낡은 판정을
/// 읽지 않게) — 지우지 못하면 변수를 넘기지 않는다(exit 0 이면 `no_result_channel` 로 판독 불가). 판독 ≤ 64 KiB 후 지운다.
fn run_attempt_with_result(run: &AuthorityRun, attempt: u32) -> LastAttempt {
    let path = run.rdir.map(|d| d.join(format!("result-{attempt}.json"))).filter(|p| match std::fs::remove_file(p) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    });
    let mut env = run.env.to_vec();
    if let Some(p) = &path {
        env.push(("PHOENIX_RESULT_FILE".to_string(), p.to_string_lossy().into_owned()));
    }
    let exit = run_auto_restore_once(run.daemon, run.program, run.args, &env, run.log_path);
    let result = path.as_ref().and_then(|p| {
        let b = read_capped(p, phoenix_plan::PLAN_OUTPUT_CAP);
        let _ = std::fs::remove_file(p);
        b
    });
    LastAttempt { exit, result, channel: path.is_some() }
}

/// 파일 앞 `cap` + 1 바이트(넘치면 판독기가 판정한다). 없거나 못 읽으면 None.
fn read_capped(p: &std::path::Path, cap: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let f = std::fs::File::open(p).ok()?;
    let mut b = Vec::new();
    f.take(cap as u64 + 1).read_to_end(&mut b).ok()?;
    Some(b)
}

/// 디스크 폴백(추출 트리 없음)용 부트별 결과 디렉터리 — `phoenix-embed/` 아래라 다음 부팅의 prune 이 치운다.
/// 만들지 못하면 None(결과 채널 없음 → exit 0 은 판독 불가로 한 번 재확인한다: 복원 쪽).
fn authority_results_dir(state_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = state_dir
        .join("phoenix-embed")
        .join(format!("results-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).ok().map(|_| d)
}

/// ★재시도 결정 루프(test seam · 순수 로직 — 러너·지연 주입). 반환 = 실행 횟수(테스트 단언용).
/// exit 계약: 0=성공 종료 · 5(BREAKER)/6(CORRUPT·identity)=재시도 금지 · 그 외 비0/None=delay 후 1회 재시도.
fn loop_auto_restore_with<F>(mut run: F, retry_delay: std::time::Duration) -> u32
where
    F: FnMut(u32) -> Option<i32>,
{
    let mut attempt = 0u32;
    loop {
        let code = run(attempt);
        attempt += 1;
        match code {
            Some(0) => {
                eprintln!("[cysd] auto-restore finished (exit=0)");
                return attempt;
            }
            Some(5) => {
                eprintln!("[cysd] auto-restore BREAKER_OPEN (exit=5) — 재시도 금지(크래시루프 정지·사람 승인 필요)");
                return attempt;
            }
            Some(6) => {
                eprintln!("[cysd] auto-restore CORRUPT/identity (exit=6) — 재시도 금지(사람 개입 필요)");
                return attempt;
            }
            other => {
                if attempt >= 2 {
                    eprintln!(
                        "[cysd] auto-restore finished (exit={other:?}) — 재시도 소진(1회). phoenix-restore.log 참조"
                    );
                    return attempt;
                }
                eprintln!(
                    "[cysd] auto-restore non-zero (exit={other:?}) — {}ms 후 1회 재시도 (lease/liveness 재산정에 위임)",
                    retry_delay.as_millis()
                );
                std::thread::sleep(retry_delay);
            }
        }
    }
}

/// ★W1 로그 대상 결정(codex major): phoenix-restore.log(primary) → temp_dir 폴백 → 둘 다 실패면 inherit.
/// null 로 떨어뜨리지 않는다 — 파일시스템/경로 실패가 진단 대상인데 그 순간 증거를 소실시키는 게 정확히 W1 관측성
/// 위반이므로, 최악이라도 자식 stdio 를 데몬 stderr 로 inherit 해 증거를 보존한다.
fn open_restore_log(log_path: &std::path::Path) -> Option<std::fs::File> {
    use std::io::Write;
    let open = |p: &std::path::Path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .ok()
    };
    let f = open(log_path).or_else(|| {
        let tmp = std::env::temp_dir().join("cys-phoenix-restore.log");
        let alt = open(&tmp);
        if alt.is_some() {
            eprintln!(
                "[cysd] auto-restore primary log 실패({}) — temp 폴백 {}",
                log_path.display(),
                tmp.display()
            );
        }
        alt
    });
    if let Some(mut f) = f {
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(
            f,
            "\n===== phoenix auto-restore @ epoch={epoch} (pid cysd={}) =====",
            std::process::id()
        );
        Some(f)
    } else {
        eprintln!(
            "[cysd] auto-restore log(primary+temp) 모두 open 실패 — 자식 stdio 를 데몬 stderr 로 inherit(증거 소실 방지)"
        );
        None
    }
}

/// ★P0-5 침묵사 차단(D3/W5): auto-restore 스레드 본문을 catch_unwind 로 감싸 panic 을 삼키지 않는다. panic 시
/// stderr + phoenix-restore.log 에 1회 기록하고 반환(스레드는 자연 종료 — 무한 재스폰 없음). 순수·테스트 가능:
/// 반환 true=정상 완료·false=panic 포착(테스트 단언용).
fn guard_restore_panic<F: FnOnce()>(log_path: &std::path::Path, body: F) -> bool {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(()) => true,
        Err(panic) => {
            let msg = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic payload".to_string());
            eprintln!("[cysd] ★auto-restore 스레드 panic 포착(P0-5 침묵사 차단·재스폰 안 함): {msg}");
            // phoenix-restore.log 에도 남겨 관측성 확보(빈 로그 → panic 기록으로 원인 직결).
            if let Some(mut f) = open_restore_log(log_path) {
                use std::io::Write;
                let _ = writeln!(f, "[cysd] AUTO-RESTORE THREAD PANIC (P0-5 차단·재스폰 안 함): {msg}");
            }
            false
        }
    }
}

/// 자식 1회 실행 — stdout/stderr 를 phoenix-restore.log(폴백 포함)에 append. exit code 반환(None=스폰 실패/대기 실패).
/// ★T6: status()→spawn()+wait() 전환. spawn 직후 무블로킹 최우선으로 pid+start_time 을 확보해,
/// Some(start_time)일 때만 RestoreRootGuard 로 restore_roots 에 등록한다(자식이 살아있는 동안만
/// authoritative 면제 창을 연다·게이트=handlers.rs). 관측 실패(None)면 bounded retry 후에도 None 이면
/// **등록 없이** 진행하고(면제 없음 — phoenix 2회 재시도 경로가 커버) 자식은 반드시 wait/reap 한다(좀비 0).
/// guard 는 함수 종료(정상·early return·panic unwind)에서 Drop 되어 등록을 해제한다. exit 매핑은
/// 기존 status().code() 계약과 동형(0/5/6/비0/None).
fn run_auto_restore_once(
    daemon: &std::sync::Arc<Daemon>,
    program: &str,
    args: &[String],
    env: &[(String, String)],
    log_path: &std::path::Path,
) -> Option<i32> {
    // ★SEAL-1: program 은 동봉 python(decide_auto_restore 가 해석) — 팩토리가
    // PYTHONDONTWRITEBYTECODE 를 얹어 콜드부트 복원이 번들 봉인을 깨지 않게 한다.
    let mut cmd = cys::python_command(program);
    cmd.args(args).env("CYS_NO_AUTOSTART", "1");
    // ★(0.14.56 PHX · S4 R1-3) 결과 채널은 데몬이 **이번 시도에** 넘긴 값뿐이다 — 데몬 자신의 환경에 같은 이름이
    //   있어도 물려주지 않는다(채널이 없는 시도는 변수가 없어야 한다).
    cmd.env_remove("PHOENIX_RESULT_FILE");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.stdin(std::process::Stdio::null());
    {
        // Windows: 콜드부트 auto-restore(launch-agent 등)가 수십 초 돌며 콘솔 창을 띄우지 않게.
        use crate::state::HideConsole;
        cmd.hide_console();
    }
    match open_restore_log(log_path) {
        Some(f) => {
            // stderr 는 clone 으로 같은 파일에 합류. clone 실패 시 null 이 아니라 inherit(증거 보존).
            match f.try_clone() {
                Ok(errf) => {
                    cmd.stdout(std::process::Stdio::from(f))
                        .stderr(std::process::Stdio::from(errf));
                }
                Err(e) => {
                    eprintln!("[cysd] auto-restore log stderr clone 실패({e}) — stderr inherit 폴백(null 금지)");
                    cmd.stdout(std::process::Stdio::from(f))
                        .stderr(std::process::Stdio::inherit());
                }
            }
        }
        None => {
            cmd.stdout(std::process::Stdio::inherit())
                .stderr(std::process::Stdio::inherit());
        }
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[cysd] auto-restore spawn failed: {e}");
            return None;
        }
    };
    let pid = child.id();
    // spawn 직후 다른 blocking 없이 최우선으로 start_time 확보(publication race 최소화·C2).
    // bounded retry(3회) — 갓 스폰된 자식이 프로세스표에 반영될 짧은 창을 흡수한다.
    let start_time = {
        let mut st = None;
        for _ in 0..3 {
            if let Some(s) = crate::state::peer_start_time(pid) {
                st = Some(s);
                break;
            }
        }
        st
    };
    // Some(start_time)일 때만 등록 — None 은 restore_roots 에 저장 금지(면제 없음·fail-safe).
    let _guard = start_time.map(|s| crate::state::RestoreRootGuard::new(daemon.clone(), pid, s));
    match child.wait() {
        Ok(s) => Some(s.code().unwrap_or(-1)),
        Err(e) => {
            eprintln!("[cysd] auto-restore wait failed: {e}");
            None
        }
    }
}

/// ★(0.14.56 PHX · r1 §5-3) 계획 호출 상한 60 s. 시험 이음매 `CYS_PHOENIX_PLAN_TIMEOUT_MS` 는 시험 빌드에서만 읽는다.
const PLAN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn plan_timeout() -> std::time::Duration {
    if cfg!(test) {
        if let Some(ms) = std::env::var("CYS_PHOENIX_PLAN_TIMEOUT_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
            return std::time::Duration::from_millis(ms);
        }
    }
    PLAN_TIMEOUT
}

/// ★(0.14.56 PHX · r1 §8-2 · r2 §7-2) 재확인은 기본 켜짐 — `CYS_AUTORESTORE_LEASE_RECHECK=0` 만 끈다.
fn lease_recheck_enabled() -> bool {
    std::env::var("CYS_AUTORESTORE_LEASE_RECHECK").map(|v| v != "0").unwrap_or(true)
}

/// 재확인 지연 D: 기본 30 s, `CYS_AUTORESTORE_LEASE_RECHECK_DELAY_MS` 는 [5 000, 300 000] 로 묶는다(0 은 시험 빌드만).
fn lease_recheck_delay() -> std::time::Duration {
    let raw = std::env::var("CYS_AUTORESTORE_LEASE_RECHECK_DELAY_MS").ok();
    std::time::Duration::from_millis(recheck_delay_ms(raw.as_deref(), cfg!(test)))
}

/// 순수 — 해석 불가·부재 = 30 000. 하한 5 000 은 시험 빌드(`allow_zero`)에서만 풀린다.
fn recheck_delay_ms(raw: Option<&str>, allow_zero: bool) -> u64 {
    let ms = raw.and_then(|v| v.parse::<u64>().ok()).unwrap_or(30_000);
    if allow_zero { ms.min(300_000) } else { ms.clamp(5_000, 300_000) }
}

/// 복원 로그에 줄을 덧붙인다(머리말 없이 — `open_restore_log` 는 부팅 머리말을 쓰므로 여기 쓰지 않는다).
fn append_restore_log(log_path: &std::path::Path, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(f, "{line}");
    }
}

/// ★(0.14.56 PHX · r2 §7-1·§7-2) 루프가 끝난 뒤 마지막 시도를 판정한다. Done·Exited 는 오늘과 같은 길이다
/// (복원 로그에 아무것도 더하지 않는다 — C1). Retreat·Ambiguous 만 재확인으로 간다: 판독 불가는 done 이 아니다.
fn finish_authority(run: &AuthorityRun, last: LastAttempt) {
    use phoenix_plan::AuthorityOutcome as A;
    let outcome = if last.channel {
        phoenix_plan::classify_authority(last.exit, last.result.as_deref())
    } else if last.exit == Some(0) {
        A::Ambiguous(phoenix_plan::CAUSE_NO_RESULT_CHANNEL.to_string())
    } else {
        A::Exited(last.exit)
    };
    match outcome {
        A::Done => {}
        A::Exited(code) => {
            if let Some(b) = &last.result {
                eprintln!("[cysd] auto-restore exit={code:?} result-file={}", String::from_utf8_lossy(b).trim());
            }
        }
        trigger => lease_recheck(run, &trigger),
    }
}

/// N8 의 원인 문구(r2 §6-4).
fn recheck_cause(trigger: &phoenix_plan::AuthorityOutcome) -> String {
    match trigger {
        phoenix_plan::AuthorityOutcome::Ambiguous(c) => format!("결과 파일을 읽지 못함({c})"),
        _ => "LEASE_HELD".to_string(),
    }
}

/// N8(escalation · r1 §8-2 문안 + r2 §6-4 원인). 이번 부팅의 자동복원이 일어나지 않았을 수 있다 — 성공으로 보고하지 않는다.
fn push_n8(daemon: &std::sync::Arc<Daemon>, delay: std::time::Duration, cause: &str) {
    daemon.push_feed_notification(
        "error",
        &format!(
            "다른 복원이 {}초 뒤에도 끝나지 않았습니다 — 이번 부팅의 자동복원은 일어나지 않았을 수 있습니다",
            delay.as_secs()
        ),
        &format!(
            "`restore.run.lock`/`restore.lease` 를 쥔 프로세스가 아직 있습니다. 같은 역할을 두 번 띄우지 않으려고 \
             물러났습니다. 좌석이 비어 있으면 그 프로세스를 확인한 뒤 데몬을 다시 시작하십시오. 원인: {cause}."
        ),
        None,
    );
}

/// ★(0.14.56 PHX · r2 §7-2) 한 번의 재확인 — 꼬리말 → D 대기 → 두 잠금 관측(Held ⇒ N8, 멈춤) → 계획 →
/// 게이트된 Empty ⇒ 「남은 대상이 없습니다」 멈춤 · 그 밖 ⇒ authority **한 번**(Done 끝 · Retreat/Ambiguous ⇒ N8 · 비0 ⇒ 로그).
/// 두 번째 재확인은 없다(유계). 모호한 상태는 done 도 skip 도 아니다(r2 §7-3).
fn lease_recheck(run: &AuthorityRun, trigger: &phoenix_plan::AuthorityOutcome) {
    use phoenix_plan::{AuthorityOutcome as A, PlanOutcome};
    use reclaim::{probe_restore_lock, LeaseState};
    let cause = match trigger {
        A::Ambiguous(c) => Some(c.as_str()),
        _ => None,
    };
    if !lease_recheck_enabled() {
        append_restore_log(
            run.log_path,
            &match cause {
                Some(c) => format!("[cysd] ambiguous result, recheck disabled ({c}; CYS_AUTORESTORE_LEASE_RECHECK=0)"),
                None => "[cysd] LEASE_HELD, recheck disabled (CYS_AUTORESTORE_LEASE_RECHECK=0)".to_string(),
            },
        );
        return;
    }
    let d = lease_recheck_delay();
    append_restore_log(
        run.log_path,
        &match cause {
            Some(c) => format!(
                "===== phoenix auto-restore exit=0 (결과 파일 판독 불가: {c} — {}초 뒤 한 번 재확인) =====",
                d.as_secs()
            ),
            None => format!(
                "===== phoenix auto-restore exit=0 (LEASE_HELD: 다른 복원이 진행 중이라 이번 실행은 물러났습니다 — {}초 뒤 한 번 재확인) =====",
                d.as_secs()
            ),
        },
    );
    std::thread::sleep(d);
    let probe = || {
        (
            probe_restore_lock(run.state_dir, "restore.lease"),
            probe_restore_lock(run.state_dir, "restore.run.lock"),
        )
    };
    let (lease, runlock) = probe();
    if lease == LeaseState::Held || runlock == LeaseState::Held {
        append_restore_log(run.log_path, &format!("[cysd] recheck: restore lock held (lease={lease:?} run.lock={runlock:?}) — 이번 부팅은 멈춘다"));
        push_n8(run.daemon, d, &recheck_cause(trigger));
        return;
    }
    if lease == LeaseState::Unavailable || runlock == LeaseState::Unavailable {
        append_restore_log(run.log_path, &format!("[cysd] recheck: restore lock probe unavailable (lease={lease:?} run.lock={runlock:?}) — 계획으로 진행"));
    }
    let mut plan = call_plan(run, "recheck", 0);
    if plan == PlanOutcome::Empty {
        let (lease, runlock) = probe();
        plan = phoenix_plan::gate_empty(plan, lease, runlock);
    }
    if plan.permits_skip() {
        append_restore_log(run.log_path, "[cysd] recheck: 다른 복원이 끝났고 남은 대상이 없습니다");
        return;
    }
    let again = run_attempt_with_result(run, 2);
    let outcome = if again.channel {
        phoenix_plan::classify_authority(again.exit, again.result.as_deref())
    } else if again.exit == Some(0) {
        A::Ambiguous(phoenix_plan::CAUSE_NO_RESULT_CHANNEL.to_string())
    } else {
        A::Exited(again.exit)
    };
    match &outcome {
        A::Done => {}
        A::Exited(code) => append_restore_log(run.log_path, &format!("[cysd] recheck attempt exit={code:?} — 더 반복하지 않는다")),
        retreat_or_ambiguous => push_n8(run.daemon, d, &recheck_cause(retreat_or_ambiguous)),
    }
}

/// ★(0.14.56 PHX · r1 §5) 계획 호출 — authority 와 **같은** 스크립트·인터프리터·env 로 `plan` 을 묻는다. 출력은
/// 데몬 소유 파일(`<rdir>/plan-<n>.out`)로 받고(파이프 없음), 100 ms 폴링·60 s 상한(넘기면 kill → reap → Timeout),
/// 끝난 뒤 앞 64 KiB 를 판정하고 파일 전체를 복원 로그에 머리말과 함께 붙인다. 순수 판정은 `classify_plan`.
fn call_plan(run: &AuthorityRun, why: &str, n: u32) -> phoenix_plan::PlanOutcome {
    use phoenix_plan::{PlanFailure, PlanOutcome};
    let Some(dir) = run.rdir else {
        let o = PlanOutcome::Unobtainable(PlanFailure::SpawnFailed("plan output file: no daemon-owned directory".into()));
        append_restore_log(run.log_path, &format!("===== phoenix plan ({why}) outcome={o:?} ====="));
        return o;
    };
    let out_path = dir.join(format!("plan-{n}.out"));
    let outcome = run_plan(run, &out_path, None);
    log_plan(run, why, &outcome, &out_path);
    outcome
}

/// 계획 한 번을 띄워 판정한다(복원 로그에는 쓰지 않는다 — `log_plan` 몫). `compare` 가 있으면
/// `--compare-plan <파일>`(r2 §3 훅 뒤 계획). 출력 파일은 호출자가 고른다 — 훅 앞·훅 뒤·재확인이 서로 다른
/// 파일이다(S4 R1-9: 훅 뒤 계획이 비교할 훅 앞 출력을 덮지 않는다).
fn run_plan(
    run: &AuthorityRun,
    out_path: &std::path::Path,
    compare: Option<&std::path::Path>,
) -> phoenix_plan::PlanOutcome {
    use phoenix_plan::{classify_plan, PlanFailure, PlanOutcome};
    if let Some(rec) = run.roots_at_plan {
        let n = run.daemon.restore_roots.lock().unwrap_or_else(|e| e.into_inner()).len();
        rec.lock().unwrap_or_else(|e| e.into_inner()).push(n);
    }
    match spawn_and_bound_plan(run, out_path, compare) {
        Err(e) => classify_plan(Err(e), None, false, b""),
        Ok(PlanWait::WaitFailed(e)) => PlanOutcome::Unobtainable(PlanFailure::WaitFailed(e)),
        Ok(PlanWait::Ended { code, timed_out }) => {
            let out = read_capped(out_path, phoenix_plan::PLAN_OUTPUT_CAP).unwrap_or_default();
            classify_plan(Ok(()), code, timed_out, &out)
        }
    }
}

/// 계획 블록을 복원 로그에 남긴다 — 머리말 한 줄 + 출력 파일 전체.
fn log_plan(run: &AuthorityRun, header: &str, outcome: &phoenix_plan::PlanOutcome, out_path: &std::path::Path) {
    append_restore_log(run.log_path, &format!("===== phoenix plan ({header}) outcome={outcome:?} ====="));
    if let Ok(all) = std::fs::read(out_path) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(run.log_path) {
            let _ = f.write_all(&all);
        }
    }
}

/// 계획 자식이 어떻게 끝났는가(판정 전 프로세스 사실).
enum PlanWait {
    Ended { code: Option<i32>, timed_out: bool },
    WaitFailed(String),
}

/// 계획 자식을 띄우고 상한 안에서 기다린다. 출력 파일을 못 만들면 띄우지 않는다(Err).
fn spawn_and_bound_plan(
    run: &AuthorityRun,
    out_path: &std::path::Path,
    compare: Option<&std::path::Path>,
) -> Result<PlanWait, String> {
    use crate::state::HideConsole;
    let out = std::fs::File::create(out_path).map_err(|e| format!("plan output file: {e}"))?;
    let err = out.try_clone().map_err(|e| format!("plan output file: {e}"))?;
    let mut cmd = cys::python_command(run.program);
    cmd.arg(run.script)
        .args(["--socket", run.socket, "plan"])
        .env("CYS_NO_AUTOSTART", "1");
    if let Some(f) = compare {
        cmd.arg("--compare-plan").arg(f);
    }
    for (k, v) in run.env {
        cmd.env(k, v);
    }
    cmd.env_remove("PHOENIX_RESULT_FILE"); // S4 R1-3 — 계획은 결과 채널을 받지 않는다

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(out))
        .stderr(std::process::Stdio::from(err));
    cmd.hide_console();
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let deadline = std::time::Instant::now() + plan_timeout();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ok(PlanWait::Ended { code: st.code(), timed_out: false }),
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(PlanWait::Ended { code: None, timed_out: true });
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(PlanWait::WaitFailed(e.to_string()));
            }
        }
    }
}

// ── 사용자 스크립트 사전 복원 훅(0.14.56 PHX · r2 §3 · §6 · r1 §7) ─────────────────────────────────────────

/// 이전 부팅의 훅이 아직 살아 있는지 알려 주는 잠금(unix) — 훅이 표준입력으로 물려받아 자기 수명 동안 쥔다.
const HOOK_RUN_LOCK: &str = "hook.run.lock";
/// 상한에서 끊은 훅을 거두는 데 쓰는 상한(r2 §6-2 "bounded reap").
const HOOK_REAP_BOUND: std::time::Duration = std::time::Duration::from_secs(10);

/// 훅 단계가 끝난 뒤 이 부팅이 할 일.
#[derive(Debug, PartialEq, Eq)]
enum HookNext {
    /// 내장 phoenix(authority)를 돌린다 — r1 §3-1 경로 그대로(루프 ≤ 2 · r2 §7 재확인).
    Authority,
    /// 훅 뒤 계획이 certified Empty 이고 두 복원 잠금이 비었다 — authority 를 건너뛴다.
    Skip,
    /// 이번 부팅은 멈춘다(N3 · N7).
    Stop,
}

/// ★(0.14.56 PHX · r1 §7-1·§7-2) 이번 부팅의 사용자 스크립트 결정 — I/O 는 여기, 판정은 `decide_prerestore`.
/// allow 파일을 못 열면(없음 포함) 그 한 번으로 끝난다(C1 — 다른 판독·로그·통지 0).
fn read_prerestore() -> phoenix_plan::Prerestore {
    let allow = read_capped(&cys::pack::local_dir().join("phoenix-allow.sha256"), phoenix_plan::ALLOW_FILE_CAP);
    let selector = cys::env_compat("CYS_PHOENIX_SCRIPT");
    phoenix_plan::decide_prerestore(allow.as_deref(), selector.as_deref(), &read_hook_script)
}

/// 스크립트 판독(r1 §7-2) — `lstat` 으로 심링크·일반 파일 아님을 먼저 가리고, 일반 파일이면 한 번 읽는다
/// (상한 + 1 바이트까지). 해시는 이 바이트로 하고, 실행하는 것도 이 바이트의 사본이다.
fn read_hook_script(p: &str) -> phoenix_plan::ScriptRead {
    use phoenix_plan::ScriptRead as R;
    match std::fs::symlink_metadata(p) {
        Err(e) => R::Error(e.to_string()),
        Ok(m) if m.file_type().is_symlink() => R::Symlink,
        Ok(m) if !m.is_file() => R::NotRegular,
        Ok(_) => match read_capped(std::path::Path::new(p), phoenix_plan::SCRIPT_CAP) {
            Some(b) => R::Regular(b),
            None => R::Error("read failed".into()),
        },
    }
}

/// 결정 → (훅) → authority. `None` 은 오늘의 경로 그대로다(C1). `Refused` 는 복원 로그 한 줄 뒤 같은 경로다
/// (설계에 통지 문구가 없다 — S4 R1-6 읽기). `e` = 이번 부팅의 추출 트리(디스크 폴백이면 None).
fn prerestore_then_authority(run: &AuthorityRun, e: Option<&std::path::Path>, pre: phoenix_plan::Prerestore) {
    use phoenix_plan::Prerestore as P;
    let next = match pre {
        P::None => HookNext::Authority,
        P::Refused { path, reason } => {
            append_restore_log(run.log_path, &format!("===== phoenix hook refused: {path} ({reason}) — 내장 복원만 실행 ====="));
            HookNext::Authority
        }
        P::Run { path, sha256, bytes } => run_prerestore_hook(run, e, &path, &sha256, &bytes),
    };
    if next == HookNext::Authority {
        let last = loop_auto_restore(run);
        finish_authority(run, last);
    }
}

/// 훅 단계 전체(r2 §3): 이전 훅 확인(unix) → 훅 앞 계획(기준선 · D4′ 입력) → 검증된 바이트의 사본 → 훅(상한 둘)
/// → 훅 뒤 계획 → 건너뛰기 · authority · 멈춤. 모르는 것은 건너뛰지 않는다 — 건너뛰기는 certified Empty 와
/// 두 복원 잠금 Free 가 함께일 때뿐이다.
fn run_prerestore_hook(
    run: &AuthorityRun,
    e: Option<&std::path::Path>,
    path: &str,
    sha: &str,
    bytes: &[u8],
) -> HookNext {
    use phoenix_plan::PlanOutcome;
    use reclaim::{probe_restore_lock, LeaseState};
    let Some(e) = e else {
        // 사본은 같은 빌드의 임베드 형제 옆에서만 돈다 — 디스크 폴백의 팩 bin/ 은 살아 있는 팩이라 쓰지 않는다.
        append_restore_log(run.log_path, &format!("===== phoenix hook {path}: not run — no extraction tree (disk fallback) ====="));
        push_n1(run.daemon, path, &HookEnd::NotRun("no extraction tree (disk fallback)".into()));
        return HookNext::Authority;
    };
    let d = lease_recheck_delay();
    // ① (unix) 이전 부팅의 훅이 아직 사는가 — 관측만(만들지 않는다). Held ⇒ D 뒤 한 번 더 · 그래도 Held ⇒ N7 · 멈춤.
    if cfg!(unix) {
        match probe_restore_lock(run.state_dir, HOOK_RUN_LOCK) {
            LeaseState::Held => {
                append_restore_log(run.log_path, &format!("[cysd] hook: {HOOK_RUN_LOCK} held at boot — {}초 뒤 다시 본다", d.as_secs()));
                std::thread::sleep(d);
                if probe_restore_lock(run.state_dir, HOOK_RUN_LOCK) == LeaseState::Held {
                    append_restore_log(run.log_path, &format!("[cysd] hook: {HOOK_RUN_LOCK} still held — 이번 부팅은 아무것도 실행하지 않는다"));
                    push_n7(run.daemon, d);
                    return HookNext::Stop;
                }
            }
            LeaseState::Unavailable => {
                append_restore_log(run.log_path, &format!("[cysd] hook: {HOOK_RUN_LOCK} probe unavailable — 계속(획득에서 다시 가린다)"));
            }
            LeaseState::Free => {}
        }
    }
    // ② 훅 앞 계획 — 기준선이자 D4′ 의 예산(X·U·단위). 계획을 얻지 못해도 훅은 돈다(요청 1) — 다만 이번 부팅에는
    //    건너뛰기가 없다(기준선이 없다).
    let pre_out = e.join("plan-pre.out");
    let pre = run_plan(run, &pre_out, None);
    let baseline = !matches!(pre, PlanOutcome::Unobtainable(_));
    let budget = if baseline {
        read_capped(&pre_out, phoenix_plan::PLAN_OUTPUT_CAP).and_then(|b| phoenix_plan::plan_budget(&b))
    } else {
        None
    };
    let bounds = phoenix_plan::hook_bounds(
        std::env::var("CYS_PHOENIX_HOOK_STALL_S").ok().as_deref(),
        std::env::var("CYS_PHOENIX_HOOK_TIMEOUT_S").ok().as_deref(),
        budget,
    );
    // CEO 조건 ⒝ — W·X·U 를 계획 산출물(훅 앞 계획 출력 파일)에 싣는다. 계획 줄이 아니라 판독기는 세지 않는다.
    append_line(&pre_out, &phoenix_plan::hook_wall_line(&bounds));
    let header = match &bounds.budget {
        Some(b) => format!("pre-hook · wall={}s budget={}s units={}", bounds.wall_s, b.outer_s, b.units),
        None => format!("pre-hook · wall={}s budget=unknown", bounds.wall_s),
    };
    log_plan(run, &header, &pre, &pre_out);
    // r2 §6-3(6) — 훅 **앞에서** 비교한다. 상한이 묶여 한 단위의 여유를 못 주면 크게 알린다(CEO 조건 ⒜).
    append_restore_log(run.log_path, &format!("[cysd] {}", phoenix_plan::wall_check_sentence(&bounds)));
    if bounds.loud() {
        push_wall_loud(run.daemon, &bounds);
    }
    // ③ 검증된 바이트의 사본 — 임베드 형제 옆(형제 import 가 같은 빌드로 풀린다). 실행하는 것은 이 사본이다.
    let copy = run.script.with_file_name("javis_phoenix.py.user");
    if let Err(err) = std::fs::write(&copy, bytes) {
        let end = HookEnd::NotRun(format!("hook copy: {err}"));
        append_restore_log(run.log_path, &format!("===== phoenix hook end: {end} ====="));
        push_n1(run.daemon, path, &end);
        return HookNext::Authority;
    }
    // ④ 훅 — 두 상한(정지 · 벽). 시험 빌드만 밀리초 이음매를 읽는다.
    let secs_or_ms = |ms_knob: &str, s: u64| {
        let ms = if cfg!(test) { std::env::var(ms_knob).ok().and_then(|v| v.parse::<u64>().ok()) } else { None };
        ms.map(std::time::Duration::from_millis).unwrap_or(std::time::Duration::from_secs(s))
    };
    let stall = secs_or_ms("CYS_PHOENIX_HOOK_STALL_MS", bounds.stall_s);
    let wall = secs_or_ms("CYS_PHOENIX_HOOK_TIMEOUT_MS", bounds.wall_s);
    let end = run_hook(run, &copy, path, sha, &e.join("hook-0.out"), stall, wall);
    append_restore_log(run.log_path, &format!("===== phoenix hook end: {end} ====="));
    match &end {
        HookEnd::Exited(Some(0)) => {}
        HookEnd::Exited(Some(c @ (5 | 6))) => {
            push_n3(run.daemon, path, *c);
            return HookNext::Stop;
        }
        HookEnd::RunLockHeld => {
            push_n7(run.daemon, d);
            return HookNext::Stop;
        }
        HookEnd::Bound { kind, after } => {
            push_n2(run.daemon, path, kind, *after, d, &bounds);
            std::thread::sleep(d);
        }
        _ => {
            push_n1(run.daemon, path, &end);
            return HookNext::Authority;
        }
    }
    // ⑤ 훅 뒤 계획 — 기준선이 있어야 비교한다. 없으면 N5(baseline) ⇒ authority.
    if let PlanOutcome::Unobtainable(f) = &pre {
        push_n5(run.daemon, &format!("사전 계획(baseline): {}", plan_failure_cause(f)));
        return HookNext::Authority;
    }
    let post_out = e.join("plan-post.out");
    let post = run_plan(run, &post_out, Some(&pre_out));
    log_plan(run, "post-hook", &post, &post_out);
    match post {
        PlanOutcome::Empty => {
            let gated = phoenix_plan::gate_empty(
                PlanOutcome::Empty,
                probe_restore_lock(run.state_dir, "restore.lease"),
                probe_restore_lock(run.state_dir, "restore.run.lock"),
            );
            if gated.permits_skip() {
                append_restore_log(run.log_path, "[cysd] hook: 계획이 비었고 복원 잠금도 비어 있다 — 내장 복원을 건너뛴다");
                return HookNext::Skip;
            }
            append_restore_log(run.log_path, &format!("[cysd] hook: 계획은 비었지만 {gated:?} — 내장 복원을 실행한다"));
        }
        PlanOutcome::Targets(roles) => push_n4(run.daemon, &roles),
        PlanOutcome::Uncertified(reasons) => {
            append_restore_log(run.log_path, &format!("[cysd] hook: 계획이 비었다고 증명되지 않았다({}) — 내장 복원을 실행한다", reasons.join(", ")));
            let (shrunk, unproven) = phoenix_plan::hook_attributable(&reasons);
            if !shrunk.is_empty() {
                push_n6(run.daemon, &shrunk);
            }
            if !unproven.is_empty() {
                push_n6b(run.daemon, &unproven);
            }
        }
        PlanOutcome::Unobtainable(f) => push_n5(run.daemon, &plan_failure_cause(&f)),
    }
    HookNext::Authority
}

/// 훅이 어떻게 끝났는가(프로세스 사실 — 판정은 호출자).
#[derive(Debug, PartialEq, Eq)]
enum HookEnd {
    /// 끝났다 — 종료코드(None = 신호).
    Exited(Option<i32>),
    /// 상한이 끊었다(`stall` | `wall`) — 끊고 거둔 뒤다.
    Bound { kind: &'static str, after: std::time::Duration },
    /// (unix) `hook.run.lock` 을 잡지 못했다 — 다른 보유자가 있다(관측 뒤 획득 사이에 생겼다).
    #[cfg_attr(not(unix), allow(dead_code))]
    RunLockHeld,
    /// 띄우지 않았거나 띄우지 못했다(원인 문구).
    NotRun(String),
    /// 기다림(`try_wait`)이 실패했다 — 끊고 거둔 뒤다.
    WaitFailed(String),
}

impl std::fmt::Display for HookEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HookEnd::Exited(Some(c)) => write!(f, "exit={c}"),
            HookEnd::Exited(None) => write!(f, "signal"),
            HookEnd::Bound { kind, after } => write!(f, "{kind} bound ({} s) — killed and reaped", after.as_secs()),
            HookEnd::RunLockHeld => write!(f, "not run — {HOOK_RUN_LOCK} held"),
            HookEnd::NotRun(c) => write!(f, "not run — {c}"),
            HookEnd::WaitFailed(c) => write!(f, "wait failed: {c} — killed"),
        }
    }
}

/// 훅을 띄우고 두 상한 안에서 기다린다. 출력은 데몬 소유 파일(`out_path`)로만 받는다 — 그 파일을 만들 수 없으면
/// 훅을 **띄우지 않는다**(정지 탐지기 없이는 돌지 않는다 · r2 §6-3(1)). 100 ms 마다 그 파일의 크기를 보고 새 바이트를
/// 복원 로그에 덧붙인다. 정지 = 마지막으로 자란 뒤 `stall` · 벽 = 띄운 뒤 `wall`. 상한이면 끊고(Windows 는 훅의
/// Job 째) 거둔다. restore root 등록은 이 함수의 지역이라 돌아가는 순간 풀린다(훅 뒤 계획 전 · r2 §6-1).
fn run_hook(
    run: &AuthorityRun,
    copy: &std::path::Path,
    path: &str,
    sha: &str,
    out_path: &std::path::Path,
    stall: std::time::Duration,
    wall: std::time::Duration,
) -> HookEnd {
    use crate::state::HideConsole;
    use std::process::Stdio;
    let out = match std::fs::File::create(out_path) {
        Ok(f) => f,
        Err(err) => return HookEnd::NotRun(format!("hook output file: {err}")),
    };
    let err_out = match out.try_clone() {
        Ok(f) => f,
        Err(err) => return HookEnd::NotRun(format!("hook output file: {err}")),
    };
    // (unix) 이전 훅 탐지 잠금은 훅의 표준입력으로 넘긴다 — 데몬 사본은 띄운 직후 닫으므로 잠금은 훅(과 표준입력을
    // 물려받은 자손)의 수명이다. 자식 분리 규약(U-7)상 자식 쪽 fd 조작을 쓰지 않는다.
    #[cfg(unix)]
    let stdin = match reclaim::hold_named_lock_for_child(run.state_dir, HOOK_RUN_LOCK) {
        Ok(f) => Stdio::from(f),
        Err(reclaim::LeaseState::Held) => return HookEnd::RunLockHeld,
        Err(_) => return HookEnd::NotRun(format!("{HOOK_RUN_LOCK}: unavailable")),
    };
    #[cfg(not(unix))]
    let stdin = Stdio::null();
    let mut cmd = cys::python_command(run.program);
    cmd.arg(copy)
        .args(["--socket", run.socket, "restore", "--auto"])
        .env("CYS_NO_AUTOSTART", "1");
    for (k, v) in run.env {
        cmd.env(k, v);
    }
    cmd.env_remove("PHOENIX_RESULT_FILE") // S4 R1-3 — 훅은 authority 의 결과 채널에 쓰지 않는다
        .env("CYS_PHOENIX_HOOK", "1")
        .env("PYTHONUNBUFFERED", "1")
        .stdin(stdin)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err_out));
    cmd.hide_console();
    append_restore_log(run.log_path, &format!("===== phoenix hook {path} sha256={} =====", sha.get(..16).unwrap_or(sha)));
    let spawned = cmd.spawn();
    drop(cmd); // 데몬이 쥔 표준입력 사본(잠금 파일)을 여기서 닫는다
    let mut child = match spawned {
        Ok(c) => c,
        Err(err) => return HookEnd::NotRun(format!("spawn: {err}")),
    };
    let pid = child.id();
    #[cfg(windows)]
    let hook_job = {
        if !crate::state::winjob::try_assign_child(pid) {
            push_n9(run.daemon, "데몬 Job");
        }
        let j = crate::state::winjob::HookJob::create_and_assign(pid);
        if j.is_none() {
            push_n9(run.daemon, "스크립트 Job");
        }
        j
    };
    let start_time = {
        let mut st = None;
        for _ in 0..3 {
            if let Some(s) = crate::state::peer_start_time(pid) {
                st = Some(s);
                break;
            }
        }
        st
    };
    let _guard = start_time.map(|s| crate::state::RestoreRootGuard::new(run.daemon.clone(), pid, s));
    let kill = |child: &mut std::process::Child| {
        #[cfg(windows)]
        {
            if hook_job.as_ref().is_some_and(|j| j.terminate()) {
                return;
            }
        }
        let _ = child.kill();
    };
    let started = std::time::Instant::now();
    let mut last_growth = std::time::Instant::now();
    let mut copied: u64 = 0;
    let end = loop {
        match child.try_wait() {
            Ok(Some(st)) => break HookEnd::Exited(st.code()),
            Ok(None) => {}
            Err(err) => {
                kill(&mut child);
                reap_bounded(&mut child);
                break HookEnd::WaitFailed(err.to_string());
            }
        }
        let len = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(copied);
        if len > copied {
            copy_to_restore_log(out_path, copied, len, run.log_path);
            copied = len;
            last_growth = std::time::Instant::now();
        }
        let bound = if last_growth.elapsed() >= stall {
            Some(("stall", stall))
        } else if started.elapsed() >= wall {
            Some(("wall", wall))
        } else {
            None
        };
        if let Some((kind, after)) = bound {
            kill(&mut child);
            if !reap_bounded(&mut child) {
                append_restore_log(run.log_path, &format!("[cysd] hook pid {pid} not reaped within {} s", HOOK_REAP_BOUND.as_secs()));
            }
            break HookEnd::Bound { kind, after };
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let len = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(copied);
    if len > copied {
        copy_to_restore_log(out_path, copied, len, run.log_path);
    }
    end
}

/// 끊은 자식을 상한 안에서 거둔다. 거두었으면 참.
fn reap_bounded(child: &mut std::process::Child) -> bool {
    let deadline = std::time::Instant::now() + HOOK_REAP_BOUND;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => return false,
        }
    }
}

/// `from..to` 바이트를 복원 로그에 덧붙인다(로그를 못 열면 조용히 건너뛴다 — 정지 탐지는 출력 파일로 한다).
fn copy_to_restore_log(src: &std::path::Path, from: u64, to: u64, log_path: &std::path::Path) {
    use std::io::{Read, Seek, SeekFrom, Write};
    let Ok(mut f) = std::fs::File::open(src) else { return };
    if f.seek(SeekFrom::Start(from)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    if f.take(to - from).read_to_end(&mut buf).is_err() {
        return;
    }
    if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = log.write_all(&buf);
    }
}

/// 파일 끝에 한 줄을 덧붙인다(계획 산출물에 W·X·U 를 싣는다 — 실패해도 복원 로그 머리말이 같은 값을 갖는다).
fn append_line(p: &std::path::Path, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(p) {
        let _ = writeln!(f, "{line}");
    }
}

/// N5 의 원인 문구.
fn plan_failure_cause(f: &phoenix_plan::PlanFailure) -> String {
    use phoenix_plan::PlanFailure as F;
    match f {
        F::SpawnFailed(e) => format!("spawn failed: {e}"),
        F::Timeout => format!("timeout ({} s)", plan_timeout().as_secs()),
        F::Signal => "signal".into(),
        F::Exit(n) => format!("exit {n}"),
        F::NoOutput => "no plan line".into(),
        F::Garbled(w) => format!("garbled: {w}"),
        F::ProtocolMismatch(p) => format!("protocol {p}"),
        F::WaitFailed(e) => format!("wait failed: {e}"),
    }
}

// 통지 문안 — r1 DESIGN §7-4(N1–N9) + r2 §6-4(N2·N5·N6b·N9 개정). 수(초·단위)는 백틱 없이(S4 N8 과 같다).

fn push_n1(daemon: &std::sync::Arc<Daemon>, path: &str, end: &HookEnd) {
    let body = match end {
        HookEnd::Exited(Some(n)) => format!(
            "스크립트 `{path}` 가 종료코드 `{n}` 로 끝났습니다. 내장 phoenix 로 자동복원을 이어서 실행했습니다. 스크립트 출력은 `phoenix-restore.log` 에 있습니다."
        ),
        other => format!(
            "스크립트 `{path}` 를 정상적으로 실행하지 못했습니다(원인: `{other}`). 내장 phoenix 로 자동복원을 이어서 실행했습니다. 스크립트 출력이 있으면 `phoenix-restore.log` 에 있습니다."
        ),
    };
    daemon.push_feed_notification("warn", "지정한 자동복원 스크립트가 실패했습니다 — 내장 복원으로 진행했습니다", &body, None);
}

fn push_n2(
    daemon: &std::sync::Arc<Daemon>,
    path: &str,
    kind: &str,
    after: std::time::Duration,
    d: std::time::Duration,
    bounds: &phoenix_plan::HookBounds,
) {
    use phoenix_plan::WallCheck;
    let mut body = format!(
        "스크립트 `{path}` 가 `{kind}` 상한({}초) 안에 끝나지 않아 종료시켰습니다. {}초 뒤 복원 계획을 다시 확인해 필요한 역할만 내장 phoenix 로 복원합니다. 스크립트가 띄운 다른 프로세스가 남아 있으면 그것이 끝날 때까지 복원 잠금이 잡혀 있을 수 있습니다.",
        after.as_secs(),
        d.as_secs()
    );
    if kind == "wall" {
        if let Some(b) = &bounds.budget {
            match bounds.check {
                WallCheck::BelowBudget => body.push_str(&format!(" 이 로스터의 복원 예산({}초, {}단위)이 상한보다 깁니다.", b.outer_s, b.units)),
                WallCheck::BelowOneUnit => body.push_str(&format!(
                    " 이 로스터의 복원 예산({}초, {}단위)에 한 단위({}초)를 더한 값이 상한보다 깁니다.",
                    b.outer_s,
                    b.units,
                    b.unit_s.unwrap_or(0)
                )),
                _ => {}
            }
        }
    }
    daemon.push_feed_notification("warn", &format!("지정한 자동복원 스크립트가 멈춰서 중단했습니다 ({kind})"), &body, None);
}

fn push_n3(daemon: &std::sync::Arc<Daemon>, path: &str, code: i32) {
    let name = if code == 5 { "BREAKER_OPEN" } else { "CORRUPT/identity" };
    daemon.push_feed_notification(
        "error",
        "지정한 자동복원 스크립트가 사람 확인이 필요한 상태로 끝났습니다 — 이번 부팅의 자동복원을 멈췄습니다",
        &format!(
            "스크립트 `{path}` 가 종료코드 `{code}` (`{name}`) 로 끝났습니다. 이 두 코드는 '사람이 확인해야 한다'는 뜻이라 내장 phoenix 도 실행하지 않았습니다. 할 일: `phoenix-restore.log` 를 확인하고 원인을 해결한 뒤 데몬을 다시 시작하십시오."
        ),
        None,
    );
}

fn push_n4(daemon: &std::sync::Arc<Daemon>, roles: &[String]) {
    daemon.push_feed_notification(
        "warn",
        "지정한 스크립트가 끝난 뒤에도 복원되지 않은 역할이 있어 내장 복원을 실행했습니다",
        &format!("남아 있던 역할: `{}`.", roles.join(", ")),
        None,
    );
}

fn push_n5(daemon: &std::sync::Arc<Daemon>, cause: &str) {
    daemon.push_feed_notification(
        "warn",
        "복원 계획을 확인하지 못해 내장 복원을 실행했습니다(안전한 쪽)",
        &format!("원인: `{cause}`. 계획을 얻지 못한 것을 '복원할 것이 없다'로 읽지 않습니다."),
        None,
    );
}

fn push_n6(daemon: &std::sync::Arc<Daemon>, roles: &[String]) {
    daemon.push_feed_notification(
        "warn",
        "지정한 스크립트가 복원 대상 목록에서 역할을 지웠습니다",
        &format!(
            "스크립트 실행 전에는 있었고 실행 뒤에는 묘비 없이 사라진 역할: `{}`. 의도한 폐역이면 `cys tombstone <role>` 로 등록하십시오. 내장 복원을 실행했습니다.",
            roles.join(", ")
        ),
        None,
    );
}

fn push_n6b(daemon: &std::sync::Arc<Daemon>, roles: &[String]) {
    daemon.push_feed_notification(
        "warn",
        "지정한 스크립트 실행 뒤, 데몬 기록에 없는 폐역이 생겼습니다",
        &format!(
            "스크립트 실행 전에는 복원 대상이었고 실행 뒤 묘비로 바뀌었지만 데몬의 묘비 기록(topology.json)에는 없는 역할: `{}`. 의도한 폐역이면 `cys tombstone <role>` 로 등록하십시오. 내장 복원을 실행했지만 이 역할은 지금 묘비로 보이므로 복원되지 않았을 수 있습니다.",
            roles.join(", ")
        ),
        None,
    );
}

/// N7 의 원인·처방 한 문장(헤드 재정 2026-10-29 R1-1 조건 2) — 잠금은 훅의 표준입력으로 넘어가므로(U-7 핀이 다른 길을
/// 막는다) 표준입력을 물려받은 도우미도 쥔다. 보유자 pid 는 적지 않는다: flock 보유자는 이식 가능한 값싼 조회가 없다
/// (Linux `F_GETLK` 은 flock 을 보지 않는다) — 데몬은 lsof 를 띄우지 않는다.
const N7_CAUSE_AND_REMEDY: &str = "원인은 대개 사전 복원 스크립트가 띄운 도우미 프로세스가 스크립트의 표준입력(stdin)을 물려받아 이 잠금을 쥐고 있는 것입니다 — 그 프로세스를 끝내고, 도우미는 표준입력을 돌려서(`</dev/null`, `stdin=DEVNULL`) 띄우십시오.";

fn push_n7(daemon: &std::sync::Arc<Daemon>, d: std::time::Duration) {
    daemon.push_feed_notification(
        "error",
        "이전 부팅에서 시작된 자동복원 스크립트가 아직 실행 중입니다 — 이번 부팅의 자동복원은 일어나지 않았습니다",
        &format!(
            "`hook.run.lock` 을 쥔 프로세스가 {}초 뒤에도 남아 있습니다. {N7_CAUSE_AND_REMEDY} 두 복원이 같은 역할을 동시에 띄우지 않도록 이번에는 아무것도 실행하지 않았습니다. 실패로 보고하지 않고 그대로 알립니다. 할 일: 그 스크립트 프로세스를 종료하고 데몬을 다시 시작하십시오. 스크립트를 끄려면 allow 파일에서 해당 줄을 지우면 됩니다.",
            d.as_secs()
        ),
        None,
    );
}

#[cfg(windows)]
fn push_n9(daemon: &std::sync::Arc<Daemon>, step: &str) {
    let body = if step == "데몬 Job" {
        format!("실패한 단계: `{step}`. 데몬이 스크립트 실행 중에 종료되면 스크립트가 남아 있을 수 있습니다. 다음 부팅에서 복원 잠금이 잡혀 있으면 따로 알립니다.")
    } else {
        format!("실패한 단계: `{step}`. 시간 초과 시 스크립트가 띄운 하위 프로세스를 함께 종료하지 못할 수 있습니다.")
    };
    daemon.push_feed_notification("warn", "지정한 자동복원 스크립트를 데몬 수명에 묶지 못했습니다(Windows Job 편입 실패)", &body, None);
}

/// CEO 조건 ⒜(d34b1099 §4) — 기본 벽이 3600 에서 잘려 한 단위의 여유를 못 줄 때, 훅 **앞에서** 알린다
/// (조용히 잘리는 상한이 바로 없애려는 결함이다). 설계 문안이 없는 새 문구다(S5 보고에 밝힌다).
fn push_wall_loud(daemon: &std::sync::Arc<Daemon>, bounds: &phoenix_plan::HookBounds) {
    let Some(b) = &bounds.budget else { return };
    daemon.push_feed_notification(
        "warn",
        "자동복원 스크립트의 시간 상한이 이 로스터의 복원 예산을 덮지 못합니다",
        &format!(
            "상한 {}초(최댓값)가 복원 예산 {}초({}단위)에 한 단위({}초)를 더한 값보다 짧습니다. 스크립트가 끝까지 일하면 상한에서 중단되고, 남은 역할은 그 뒤 내장 phoenix 가 복원합니다.",
            bounds.wall_s,
            b.outer_s,
            b.units,
            b.unit_s.unwrap_or(0)
        ),
        None,
    );
}

/// T1-3: UDS peer pid 조회 — macOS LOCAL_PEERPID, Linux SO_PEERCRED.
#[cfg(unix)]
fn peer_pid(stream: &impl std::os::unix::io::AsRawFd) -> Option<u32> {
    let fd = stream.as_raw_fd();
    #[cfg(target_os = "macos")]
    {
        const SOL_LOCAL: libc::c_int = 0;
        const LOCAL_PEERPID: libc::c_int = 0x002;
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        let r = unsafe {
            libc::getsockopt(
                fd,
                SOL_LOCAL,
                LOCAL_PEERPID,
                &mut pid as *mut _ as *mut libc::c_void,
                &mut len,
            )
        };
        if r == 0 && pid > 0 {
            return Some(pid as u32);
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let r = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut _ as *mut libc::c_void,
                &mut len,
            )
        };
        if r == 0 && cred.pid > 0 {
            return Some(cred.pid as u32);
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = fd;
        None
    }
}

/// Windows accept_loop가 `connect()` 오류 후 같은 broken 인스턴스에 곧장 재시도하다
/// 100% CPU로 spin하지 않도록 두는 backoff. mio `ConnectNamedPipe`는 정상 대기는
/// WouldBlock(→tokio가 await)으로, 진짜 OS 오류는 즉시 Err로 반환하므로(connecting 플래그도
/// 즉시 해제 → self-throttle 없음), 오류 분기는 ①로그 ②인스턴스 재생성 ③이 짧은 sleep로
/// 회생해야 Unix arm(errno 분류 뒤 즉시 재시도 또는 짧은 sleep, UNIX_ACCEPT_ERROR_BACKOFF)·tokio 표준 루프(?로 전파)와 대칭이 된다.
/// (Windows arm은 이 호스트에서 컴파일/실행 불가하므로, 정책 값을 모듈 최상위로 빼
///  비-Windows 테스트가 'spin 방지=non-zero backoff' 불변을 박제하게 한다.)
#[cfg_attr(not(windows), allow(dead_code))]
const PIPE_ACCEPT_ERROR_BACKOFF: std::time::Duration = std::time::Duration::from_millis(100);

/// Windows named pipe 리스너 풀 크기 — UDS listen backlog 의 대응물. named pipe 엔 backlog 가
/// 없어 '여분 listening 인스턴스 수'가 곧 동시 접속 수용량이다. 1이면 accept→인스턴스 재생성
/// 사이 창(tokio 스케줄링 지연 포함)에 도착한 동시 접속이 전부 ERROR_PIPE_BUSY(os error 231,
/// "모든 파이프 인스턴스가 사용 중")로 튕긴다 — 멀티 노드(master·cso·worker·reviewer 동시 RPC)
/// + GUI 기동 fan-out(daemon_status·pane attach·event forwarder)에서 상시 재현
/// (2026-07-10 Windows 실사고: GUI "startup failed … os error 231"). 클라이언트 busy-retry 와
/// 이중 방어. (Windows arm 은 이 호스트에서 컴파일/실행 불가하므로, 정책 값을 모듈 최상위로 빼
///  비-Windows 테스트가 '풀 ≥ 2' 불변을 박제하게 한다 — PIPE_ACCEPT_ERROR_BACKOFF 와 같은 방식.)
#[cfg_attr(not(windows), allow(dead_code))]
const PIPE_LISTENER_POOL: usize = 8;

/// owner-only DACL의 SDDL: D:P=보호된(상속차단) DACL, FA=full access를
/// OW(OWNER_RIGHTS=creator)·SY(SYSTEM)·BA(BUILTIN\Administrators)에게만 부여.
/// WD(Everyone)·AU(Authenticated Users) 같은 광역 SID가 없어 같은 머신의 임의 사용자를 배제한다.
/// (cfg(windows) 밖에서도 회귀 테스트가 참조할 수 있게 모듈 최상위 const로 둔다.
///  비-Windows 비-test 빌드에서는 실사용처가 없으므로 dead_code를 명시 허용한다.)
#[cfg_attr(not(windows), allow(dead_code))]
const PIPE_SDDL_OWNER_ONLY: &str = "D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FA;;;BA)";

/// Windows named pipe 보안 디스크립터: 소유자(creator)·SYSTEM·Administrators에게만
/// full access를 허용하는 owner-only DACL(PIPE_SDDL_OWNER_ONLY)을 SECURITY_ATTRIBUTES에 싣는다.
/// UDS 0o700 dir + 0o600 소켓의 단일-UID 봉인과 대칭 — 같은 머신의 임의 로컬 사용자가
/// 인증 없는 제어 채널(send_text·send_key·ledger.kill)에 접근하는 권한 우회를 차단한다.
/// 반환된 PSECURITY_DESCRIPTOR는 LocalFree로 해제해야 하므로, RAII 가드로 SA와 함께 수명을 묶는다.
#[cfg(windows)]
struct OwnerOnlySecurity {
    sa: windows_sys::Win32::Security::SECURITY_ATTRIBUTES,
    psd: windows_sys::Win32::Security::PSECURITY_DESCRIPTOR,
}

#[cfg(windows)]
impl OwnerOnlySecurity {
    fn new() -> Option<Self> {
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
        // 와이드 널종단 SDDL 문자열
        let sddl: Vec<u16> = PIPE_SDDL_OWNER_ONLY
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut psd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut psd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || psd.is_null() {
            return None;
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: psd,
            bInheritHandle: 0,
        };
        Some(Self { sa, psd })
    }

    /// create_with_security_attributes_raw에 넘길 *mut SECURITY_ATTRIBUTES (가드 수명 동안 유효).
    fn as_ptr(&self) -> *mut std::ffi::c_void {
        &self.sa as *const _ as *mut std::ffi::c_void
    }
}

#[cfg(windows)]
impl Drop for OwnerOnlySecurity {
    fn drop(&mut self) {
        // ConvertString…가 LocalAlloc로 잡은 SD를 해제 (가드가 데몬 수명 동안 살아있으므로
        // 실무상 프로세스 종료 시점에만 호출되나, 누수 방지를 위해 명시 해제).
        unsafe {
            windows_sys::Win32::Foundation::LocalFree(self.psd as *mut _);
        }
    }
}

/// named pipe listening 인스턴스 1개 생성. owner-only DACL 은 인스턴스마다 새로 변환한다 —
/// 커널이 CreateNamedPipe 시점에 SD 를 파이프 객체로 복사하므로 SECURITY_ATTRIBUTES 는 이 호출
/// 동안만 살아있으면 되고(호출 후 drop 안전), 가드를 태스크 간 공유하지 않아 리스너 풀의
/// spawn(Send 경계)과 충돌하지 않는다. SDDL 변환 실패(이론상 거의 없음)면 null 폴백 + 경고
/// — 기존 accept_loop 폴백 정책 그대로.
#[cfg(windows)]
fn create_pipe_instance(
    pipe_name: &str,
    first: bool,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let security = OwnerOnlySecurity::new();
    if security.is_none() {
        eprintln!(
            "warning: failed to build owner-only pipe security descriptor; \
             falling back to default DACL (any local user may connect)"
        );
    }
    let sa_ptr = security
        .as_ref()
        .map(|s| s.as_ptr())
        .unwrap_or(std::ptr::null_mut());
    // Safety: sa_ptr는 null이거나 `security` 가드가 소유한 유효한 SECURITY_ATTRIBUTES를 가리키며,
    // 그 가드는 이 함수 끝까지 살아있어 파이프 생성 호출보다 오래 산다.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .create_with_security_attributes_raw(pipe_name, sa_ptr)
    }
}

/// listening 인스턴스 재생성 — 실패 시 backoff 후 무한 재시도(리스너 태스크 침묵사 방지).
/// 과거 `.expect()` panic 은 메인 accept 태스크에선 데몬 전사(fail-fast·Task Scheduler 재기동)
/// 였지만, 풀의 spawn 태스크에선 tokio 가 panic 을 삼켜 리스너만 조용히 줄어드는 최악
/// (전 리스너 소진 = 무증상 접속 불능)이 된다 — 로그 + 재시도가 정직하다.
#[cfg(windows)]
async fn recreate_pipe_instance(
    pipe_name: &str,
) -> tokio::net::windows::named_pipe::NamedPipeServer {
    loop {
        match create_pipe_instance(pipe_name, false) {
            Ok(s) => return s,
            Err(e) => {
                eprintln!("recreate pipe {pipe_name} failed: {e} — retrying");
                tokio::time::sleep(PIPE_ACCEPT_ERROR_BACKOFF).await;
            }
        }
    }
}

/// 리스너 풀의 태스크 1개 — 자기 listening 인스턴스로 accept 루프를 돈다.
#[cfg(windows)]
async fn pipe_listener(
    daemon: Arc<Daemon>,
    pipe_name: String,
    mut server: tokio::net::windows::named_pipe::NamedPipeServer,
) {
    loop {
        match server.connect().await {
            Ok(()) => {
                // 접속 완료된 클라이언트를 먼저 서빙한다 — 재생성(recreate)을 앞에 두면 재생성이
                // 실패를 반복하는 비정상 상태에서 '이미 accept 된' 클라이언트까지 무기한 기아가
                // 된다(liveness 역전). 재생성 지연으로 listening 정원이 잠깐 N-1이 되는 것은
                // 나머지 리스너 + 클라이언트 busy-retry 가 흡수한다.
                let connected = server;
                // 발신자 신원: 커널이 보증하는 named pipe 클라이언트 pid (UDS peer_pid와 대칭).
                // 박는 이유: claim_role·surface.close·status.set 등은 발신 신원이 None이면 무조건
                // 거부하므로, 미구현(None)이면 Windows에서 자기 surface 자가-claim('cys claim-role
                // master' 등 launch-agent 밖 직접 기동 노드)이 영영 막힌다. boxing 전에 조회한다.
                let caller_pid = peer_pid(&connected);
                let handler_daemon = Arc::clone(&daemon);
                tokio::spawn(async move {
                    handle_connection(handler_daemon, Box::new(connected) as Stream, caller_pid)
                        .await;
                });
                server = recreate_pipe_instance(&pipe_name).await;
            }
            Err(e) => {
                // connect()가 즉시 Err를 반환하면(broken 핸들 등) 같은 인스턴스에 곧장
                // 재시도해도 같은 Err가 무한 반복돼 100% CPU spin이 된다(mio가 connecting
                // 플래그를 즉시 해제해 self-throttle도 없음). Unix arm(errno 분류 뒤 즉시 재시도 또는 짧은 sleep, UNIX_ACCEPT_ERROR_BACKOFF)·
                // tokio 표준 루프(?로 전파)와 대칭이 되도록: ①로그 ②인스턴스 재생성 ③짧은 backoff.
                eprintln!("accept error: {e}");
                server = recreate_pipe_instance(&pipe_name).await;
                tokio::time::sleep(PIPE_ACCEPT_ERROR_BACKOFF).await;
            }
        }
    }
}

#[cfg(windows)]
async fn accept_loop(
    daemon: Arc<Daemon>,
    socket_path: &std::path::Path,
    first: tokio::net::windows::named_pipe::NamedPipeServer,
) {
    let pipe_name = socket_path.to_string_lossy().into_owned();
    // ★W1-c: 첫 인스턴스(= 데몬 싱글턴 가드)는 main()에서 부트 부수효과보다 먼저 조기 선점해 넘겨받는다.
    // 여기서 다시 만들지 않고 그대로 리스너 풀에 편입한다(probe-후-close-재open 레이스 제거·경쟁 패자는
    // main()의 선점 실패 지점에서 이미 즉사).
    // ★P0-7 최종 층위(D1/W5): 파이프 listening 직후 공통 부트 — unix accept_loop 와 **동일 함수**(prune +
    //   콜드부트 auto-restore). 과거 이 호출이 Windows 에만 빠져 auto-restore 가 발동조차 안 하고 phoenix-restore.log
    //   가 빈 파일이던 결함(CI 실경로 스모크 ⑧)을 봉인. state_dir 은 함수 내부 canonical 매핑(Windows 슬러그).
    post_listen_boot(socket_path, &daemon);
    // ★리스너 풀(PIPE_LISTENER_POOL): listening 인스턴스 N개를 병렬 대기 — 단일 인스턴스의
    // accept→재생성 사이 창에서 동시 접속이 ERROR_PIPE_BUSY(231)로 튕기던 결함 봉인(상수 주석 참조).
    let mut first = Some(first);
    let mut tasks = Vec::new();
    for _ in 0..PIPE_LISTENER_POOL {
        let server = match first.take() {
            Some(s) => s,
            None => recreate_pipe_instance(&pipe_name).await,
        };
        tasks.push(tokio::spawn(pipe_listener(
            Arc::clone(&daemon),
            pipe_name.clone(),
            server,
        )));
    }
    // accept_loop 는 반환하지 않는 계약(unix arm 대칭) — 리스너 태스크들을 영구 대기한다.
    for t in tasks {
        let _ = t.await;
    }
}

/// Windows named pipe 클라이언트 pid 조회 — UDS peer_pid(macOS LOCAL_PEERPID/Linux SO_PEERCRED)와
/// 대칭. GetNamedPipeClientProcessId는 서버 측 핸들에서 연결된 클라이언트 프로세스 id를 돌려준다.
/// 실패(0 반환 또는 pid 0)면 None — 호출부는 UDS와 동일하게 익명 발신으로 처리한다.
#[cfg(windows)]
fn peer_pid(pipe: &tokio::net::windows::named_pipe::NamedPipeServer) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    let mut pid: u32 = 0;
    let ok = unsafe {
        windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(
            pipe.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE,
            &mut pid,
        )
    };
    if ok != 0 && pid != 0 {
        Some(pid)
    } else {
        None
    }
}

/// 개행 없는 무한 스트림이 데몬 메모리를 잠식하지 못하게 줄 길이 상한을 둔 line reader.
/// Compatibility helper for direct reader tests. Network connections use the shared daemon
/// registry below; this helper cannot claim an earlier network receipt for an already parsed RPC.
/// It still returns an EOF-terminated tail as a line; the dispatch path refuses such a tail
/// (`parse_received_line`).
#[cfg_attr(not(test), allow(dead_code))]
async fn next_line_capped<R: tokio::io::AsyncBufRead + Unpin>(
    r: &mut R,
    cap: usize,
) -> std::io::Result<Option<String>> {
    let registry = Arc::new(crate::rpc_receipt::ReceiptRegistry::default());
    Ok(next_received_line_capped(r, cap, &registry).await?.map(|(line, frame, _end)| {
        drop(frame);
        line
    }))
}

#[derive(Clone, Copy)]
enum ReceivedLineEnd { Newline(usize), Eof }

/// Recognition and expiry have one order. Never hold the registry mutex across fill_buf/IO.
/// Copy/UTF-8 conversion happen with PendingFrame alive, after its bounded recognition lock.
/// Returns how the line ended: a request is dispatched only after its terminating `\n` has been
/// received (0.14.56 #19). The GUI's single BeforeSend retry relies on that: a failed write never
/// delivered its last byte, the `\n`, so it was not executed.
async fn next_received_line_capped<R: tokio::io::AsyncBufRead + Unpin>(
    r: &mut R,
    cap: usize,
    registry: &Arc<crate::rpc_receipt::ReceiptRegistry>,
) -> std::io::Result<Option<(String, crate::rpc_receipt::PendingFrame, ReceivedLineEnd)>> {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let available = r.fill_buf().await?;
        let complete = registry.recognize(|| {
            if available.is_empty() {
                (!buf.is_empty()).then_some(ReceivedLineEnd::Eof)
            } else {
                available.iter().position(|&b| b == b'\n').map(ReceivedLineEnd::Newline)
            }
        });
        if let Some((end, frame)) = complete {
            match end {
                ReceivedLineEnd::Newline(pos) => {
                    buf.extend_from_slice(&available[..pos]);
                    r.consume(pos + 1);
                }
                ReceivedLineEnd::Eof => (),
            }
            return Ok(Some((String::from_utf8_lossy(&buf).into_owned(), frame, end)));
        }
        if available.is_empty() { return Ok(None); }
        let n = available.len();
        buf.extend_from_slice(available);
        r.consume(n);
        // Preserve the existing cap/check placement; this is not a separate framing change.
        if buf.len() > cap {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "request line too long"));
        }
    }
}

enum ParsedReceivedLine {
    Blank,
    Invalid(serde_json::Value),
    Request(Request, handlers::ReceivedRpc),
}
/// Reply text for a non-blank line that ended at EOF instead of `\n` (0.14.56 #19).
const UNTERMINATED_AT_EOF: &str = "request line not terminated by a newline before EOF; not executed";

/// No await: the non-Send global guard is always dropped/narrowed inside this function.
fn parse_received_line(
    daemon: &Arc<Daemon>, line: String, frame: crate::rpc_receipt::PendingFrame, end: ReceivedLineEnd,
) -> ParsedReceivedLine {
    let line = line.trim().to_string();
    if line.is_empty() { drop(frame); return ParsedReceivedLine::Blank; }
    // An EOF tail is never parsed, so a valid request in it never becomes a ReceivedRpc.
    if matches!(end, ReceivedLineEnd::Eof) {
        drop(frame);
        return ParsedReceivedLine::Invalid(cys::err_response(&serde_json::Value::Null, "parse_error", UNTERMINATED_AT_EOF));
    }
    match serde_json::from_str::<Request>(&line) {
        Ok(req) => {
            let received = handlers::ReceivedRpc::from_frame(daemon, &req, frame);
            ParsedReceivedLine::Request(req, received)
        }
        Err(e) => {
            drop(frame);
            ParsedReceivedLine::Invalid(cys::err_response(&serde_json::Value::Null, "parse_error", &e.to_string()))
        }
    }
}

const MAX_REQUEST_LINE: usize = 10 * 1024 * 1024; // 지침 주입(수백 KB)에 충분한 10MB

/// ★U-6(서버측) 연결 후 **첫 요청 줄**이 도착하기까지의 상한(초).
///
/// 고친 것: `next_line_capped` 는 줄 길이만 유계이고 **시간은 무계**였다. 연결만 잡고 한 줄도
/// 보내지 않는 클라이언트가 연결 태스크를 영구 점유한다 — 태스크·소켓 핸들·버퍼가 회수되지
/// 않는 누수이고, 이것은 클라이언트측 상한(cys.rs `RpcDeadline`)이 막을 수 없는 반대 방향의
/// wedge다.
///
/// ★근거 정정(P1-4 · 리뷰어 2인 독립 반박 · 코드 재확인 완료): 종전 주석은 "Windows 는 named
/// pipe 인스턴스 풀이 8(`PIPE_LISTENER_POOL`)이라 그런 클라이언트 8개면 데몬이 전원에게
/// 무응답"이라고 적었다. **틀렸다.** `pipe_listener` 는 accept 직후 클라이언트를
/// `tokio::spawn` 으로 떼어내고 **곧바로** listening 인스턴스를 재생성한다
/// (`server = recreate_pipe_instance(&pipe_name).await` — 이 파일의 `pipe_listener`).
/// 그러므로 침묵 클라이언트는 listening 슬롯을 점유하지 않고, `PIPE_LISTENER_POOL` 은
/// "accept→재생성 창의 동시 접속 흡수량"이지 동시 연결 수용량이 아니다.
/// 실제 상한은 **파이프 인스턴스 총수**다: `create_pipe_instance` 는 `ServerOptions::new()` 기본값을
/// 쓰고 그 기본 `max_instances` 는 `PIPE_UNLIMITED_INSTANCES` = **255**
/// (tokio 1.52.3 `net/windows/named_pipe.rs` `ServerOptions::new` · windows-sys
/// `PIPE_UNLIMITED_INSTANCES: u32 = 255`). 즉 무응답까지 필요한 침묵 클라이언트 수는 8이 아니라
/// **연결분 + listening 8이 255에 닿을 때**로, 종전 주석의 약 30배다.
/// ∴ 이 상한의 실효는 "인스턴스 8개 고갈 방지"가 아니라 **누수 태스크·핸들의 회수**이며,
/// 그 회수가 255 고갈이라는 먼 한계선까지의 거리를 유지시킨다. 값 60초는 그대로 둔다 —
/// 근거 문장만 실제 구조로 바꾼 것이고 판정 축·거동은 무변이다.
///
/// ★상한을 **첫 줄에만** 거는 이유(확립된 연결은 건드리지 않는다): GUI(src-tauri `RPC_POOL`)는
/// 소켓별 **영속 연결**을 재사용한다. 유휴 중 서버가 끊으면 다음 RPC 가 `rpc_full` 의
/// `AfterSend`(= 재시도 금지 분기)로 떨어져 사용자에게 오류로 보인다. 유휴 끊기는 그래서 금지다.
/// 첫 줄 상한은 그 경로에 닿지 않는다 — 풀은 연결 직후 곧바로 요청을 쓴다.
/// 판정 축을 옮긴 것이 아니라(줄 길이 상한 그대로), 시간 축을 **없던 곳에 새로** 둔 것이다.
///
/// 값 60초: 연결 후 60초 동안 한 줄도 못 보내는 클라이언트는 정상 상태가 아니다. 정상 클라이언트는
/// connect 직후 write 하므로(cys `rpc_roundtrip` · GUI `rpc_once` · deadman `probe_holder`) 실측
/// 여유가 3자릿수 배다. 생존 프로브(connect 후 즉시 drop)는 EOF 로 먼저 빠져나가 무관하다.
const FIRST_LINE_IDLE_SECS: u64 = 60;

/// 노브가 받아들이는 **상한**(초 · 1일). 이보다 큰 선언은 여기로 접는다.
///
/// ★왜 상한이 필요한가(실사고 클래스): 아래 판정부의 결과는 곧바로
/// `tokio::time::Instant::now() + cap` 이 된다. std `Instant::add` 는 오버플로에서
/// **패닉**하므로, `CYS_CONN_FIRST_LINE_SECS` 에 대략 9.2e18 이상이 들어오면 **모든 연결
/// 핸들러 태스크가 패닉**한다 — 데몬은 accept 만 하고 전 RPC 가 불통이 된다(살아 있는 척하는
/// 데몬이 가장 나쁜 상태다). 음수·비숫자는 이미 안전하다(parse 실패 → 기본값 · 진리표가 박제).
/// 뚫린 것은 **거대 양수** 한 축뿐이었다.
/// 값 1일: "첫 줄을 하루 동안 안 보내는 클라이언트"는 어떤 운용에서도 정상이 아니고,
/// 상한 해제를 원하면 계약대로 `0`(= 무한 대기)을 쓰면 된다 — 노브의 표현력이 줄지 않는다.
const FIRST_LINE_IDLE_MAX_SECS: u64 = 86_400;

/// 롤백 스위치 — `CYS_CONN_FIRST_LINE_SECS=0` 이면 첫 줄 상한 해제(개정 전 무한 대기 거동),
/// 양수면 그 값(초 · [`FIRST_LINE_IDLE_MAX_SECS`] 로 클램프). 코드 revert 없이 무력화 가능해야
/// 한다는 단위 계약의 집행부다.
fn first_line_idle_timeout() -> Option<std::time::Duration> {
    parse_first_line_cap(cys::env_compat("CYS_CONN_FIRST_LINE_SECS").as_deref())
}

/// 순수 판정부 — env 를 인자로 받아 테스트가 프로세스 전역 env 를 흔들지 않게 한다.
///
/// **불변식**: 반환값은 언제나 `Instant` 에 더할 수 있다(오버플로 패닉 도달 불가).
/// 진리표가 그 불변식을 전 축에서 실측한다.
fn parse_first_line_cap(raw: Option<&str>) -> Option<std::time::Duration> {
    match raw.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => None,
        Some(v) => Some(std::time::Duration::from_secs(v.min(FIRST_LINE_IDLE_MAX_SECS))),
        None => Some(std::time::Duration::from_secs(FIRST_LINE_IDLE_SECS)),
    }
}

/// ★R3-5(S09 (c) · P2-final G-03 ①) **단발 응답 프레임**의 무진행 쓰기 상한(초).
///
/// 【고친 것】 `write_line` 은 `write_all(..).await; flush().await` 로 **시간 무계**였다. 요청 1줄을 보내고
/// 응답을 읽지 않는 클라이언트(멈춘·SIGSTOP 된·교착한 프로세스)가 있으면 커널 송신 버퍼(unix 8 KB)가 찬 뒤
/// 연결 태스크가 영구히 쓰기에서 기다린다 — 태스크·fd·응답 버퍼가 클라이언트가 닫을 때까지 회수되지 않는다
/// (S09 (c): 64 연결 60 s 해제 0).
///
/// 【축 = 무진행(idle)이지 총 기한이 아니다】 커널이 **이 시간 동안 한 바이트도 받지 않을 때만** 끊는다.
/// 느리지만 읽고 있는 소비자(큰 read_text 를 느린 파이프로 받는 경우)는 몇 분이 걸려도 끊지 않는다.
/// 클라이언트 `RpcDeadline`(cys.rs)과 모양(진행마다 재장전)은 같지만 **방향이 반대**다 — 그쪽은 '서버가 안
/// 보내는' 무진행, 이쪽은 '클라이언트가 안 읽는' 무진행을 잰다. 한 연결에서 두 조건은 동시에 성립하지 않으므로
/// 두 상수 사이에 대소 제약은 없다(서로 핀하지 않는다).
///
/// 【값 30】 ① 값은 "정상 클라이언트가 응답 **도중** N 초 넘게 읽지 않는 경로가 있는가" 하나로 정한다 —
/// 트리 안의 소비자(cys CLI `read_frame_line` · GUI `rpc_once` · 팩 `javis_report_gate`/`deploy_gate` ·
/// deadman `probe_holder`)는 요청을 쓴 직후 응답을 끝까지 읽는다. 그런 경로는 없다.
/// ② 문제 연결의 해제 시한은 첫 줄 상한([`FIRST_LINE_IDLE_SECS`] = 60 s · S09 (c) 창도 60 s)과 **한 계약**이다.
/// 무수신 연결의 해제 시각 = dispatch 완료 + 버퍼 채움 + 이 상한이므로 dispatch·채움 여유를 ≥ 10 s 남겨야
/// 60 s 안에 든다(검체 `write_stall_default_leaves_release_margin` 이 핀). 30 이면 여유 30 s — 부하로
/// dispatch 가 늘어나도 창을 넘지 않는 여유를 **구조적으로** 둔다. ③ 비교(S09 실측): herdr 무수신 절단
/// 9–10 s · cmux-tui 3–4 s — 우리는 정상 판독자 보호 쪽으로 여유를 더 둔다.
///
/// 【범위 = 단발 응답만】 `events.stream`·`surface.attach` 스트림은 면제다(클라이언트 `RPC_STREAMING_METHODS`
/// 면제와 대칭). attach 를 끊으면 GUI 가 재attach 없이 `[surface exited]` 를 그린다(G-08) — 좌석이 살아
/// 있는데 pane 이 죽어 보인다. ★알려진 잔여: **전혀 읽지 않는** 스트림 소비자는 `run_event_stream`
/// 의 쓰기에서 영구히 멈춘다 — 그동안 `rx.recv()` 가 다시 poll 되지 않으므로 Lagged·
/// slow_consumer 분기에도 닿지 않고, 그 태스크·fd 는 소비자가 닫을 때까지 남는다. `run_attach` 는
/// (0.14.56 #12) 소비자가 닫을 때까지 남되, 좌석이 사라지면(reader EOF 또는 맵에서 빠짐 —
/// `attach_surface_gone`) 읽는 소비자는 새 출력 없이 1초 뒤, 멈춘 쓰기는 그 쓰기 호출이 진행 없이
/// `ATTACH_GONE_STALL`(5초) 지난 뒤 끝난다 — 살아 있는 좌석의 attach 는 여전히 끊지 않는다. 버스·PTY 는 막히지
/// 않고(tokio broadcast 는 송신자를 막지 않는다) 메모리 영향은 실측상 작다(무수신 attach 16개: fd 만 증가 ·
/// RSS 는 소비자 0 대조군과 같음). 스트림 쪽 회수는 GUI 재attach 가 생긴 뒤의 별도 과제다.
///
/// 【플랫폼】 unix(macOS·Linux): 위 그대로. Windows: 같은 코드가 컴파일된다(cfg(windows) 변경 0). mio
/// `NamedPipe::write` 는 쓰기 1건을 내부 버퍼로 통째로 받아 즉시 완료하므로 **단발·비파이프라인** 응답의
/// 거동 변화는 0 이다. 다만 앞선 overlapped write 가 끝나지 않았으면 다음 쓰기가 WouldBlock 이라, 요청을
/// 여러 개 보내고 읽지 않는 클라이언트는 두 번째 응답에서 종전의 영구 대기 대신 이 상한에 절단된다(무해).
/// 거꾸로 요청 1개·큰 응답을 읽지 않는 연결은 mio 내부 버퍼와 파이프 인스턴스를 여전히 클라이언트 수명
/// 동안 쥔다 — 이 상한은 그것을 풀지 않는다(S09 (c) 열위 해소는 **unix 한정**).
///
/// 【실패 방향】 상한 만료 = 그 연결만 닫는다(부분 프레임이 이미 나갔으므로 오류 줄을 덧쓰지 않는다 —
/// 덧쓰면 두 프레임이 한 줄로 붙는다). macOS: 상대는 개행 없는 꼬리 뒤 EOF 를 본다. Linux: 서버 수신 큐에
/// 읽지 않은 바이트가 남아 있으면(파이프라이닝 · 절단 탐지용 프로브 바이트) 커널이 EOF 대신 ECONNRESET 을
/// 줄 수 있다. cys CLI 는 `RpcIoFail::Eof`(ECONNRESET 이면 `Io`) — 자동 재시도 없음 · '비멱등 명령은 재시도
/// 전 상태 확인' 문안. GUI 풀은 파싱 오류 뒤 다음 호출의 BeforeSend 재연결. 데몬·다른 연결·좌석 무접촉.
/// 롤백: `CYS_CONN_WRITE_STALL_SECS=0`(개정 전 무한 대기).
const WRITE_STALL_SECS: u64 = 30;

/// 노브 **하한**(초). 양수 1~9 는 여기로 접는다 — 부하 높은 호스트에서 잠깐 스케줄되지 못한 정상 판독자가
/// 잘리면 `cys status --json` 등이 Eof 를 받아 orchestra check·부트 readiness 가 흔들린다. `0`(해제)은 그대로다.
const WRITE_STALL_MIN_SECS: u64 = 10;

/// 노브 상한(초 · 1일) — 첫 줄 상한과 같은 이유(거대값 → Instant 가산 오버플로 경로 차단 · 0 이 곧 무제한).
const WRITE_STALL_MAX_SECS: u64 = 86_400;

/// 롤백 스위치 — `CYS_CONN_WRITE_STALL_SECS=0` 이면 해제, 양수면 그 값(초 · [10, 86400] 로 클램프),
/// 그 밖(비숫자·음수·빈 값)은 기본값.
fn write_stall_timeout() -> Option<std::time::Duration> {
    parse_write_stall_cap(cys::env_compat("CYS_CONN_WRITE_STALL_SECS").as_deref())
}

/// 순수 판정부(env 무접촉 · 진리표가 박제). 불변식: 반환값은 언제나 `Instant` 에 더할 수 있다.
fn parse_write_stall_cap(raw: Option<&str>) -> Option<std::time::Duration> {
    match raw.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => None,
        Some(v) => Some(std::time::Duration::from_secs(
            v.clamp(WRITE_STALL_MIN_SECS, WRITE_STALL_MAX_SECS),
        )),
        None => Some(std::time::Duration::from_secs(WRITE_STALL_SECS)),
    }
}

/// ★FATAL-1(0.14.42 WP-transport 리뷰 · G-09 의 dispatch 몫) — 동시에 **실행 중인** dispatch 상한.
///
/// 【무엇을 대체하나】 launchd·GUI 기동의 soft 256 은 연결 수를 묶어 동시 dispatch 를 약 240 으로
/// 막는 **사실상의 입장 상한**이었다. E(fd soft 자체 상향)가 그것을 없앴고, 그 뒤 상한은 tokio 블로킹
/// 풀 기본 512 뿐이었다 — 동시 surface.list ≈350 에서 데몬이 SIGABRT(전 pane 사망)했다(리뷰 실측).
/// 근본 원인(sysinfo rayon 중첩 스틸)은 Cargo.toml 에서 끊었고, 이 상한은 **명시적 입장 제어**로 그
/// 자리를 잇는다.
///
/// 【값 128】 ① 종전 사실상 상한은 **연결 수**(≈240 · 유휴 영속 연결·이벤트 스트림·attach·pty fd 까지
/// 셌다)였고 넘친 연결은 EOF/EPIPE 로 버려졌다. 이 상한은 **실행 중인 dispatch 수**만 묶고 넘친 요청은
/// 기다리게 한다 — 이벤트 스트림·attach·FeedWait 대기는 dispatch 가 끝난 뒤라 허가를 쥐지 않는다.
/// ② 블로킹 풀 512 의 1/4 — RPC 폭주가 풀을 포화시켜 다른 블로킹 작업을 굶기지 않는다. ③ 리뷰가 관측한
/// 가장 낮은 크래시 동시 수(rayon 이 살아 있던 legacy 신원 워크 K=200)보다 낮다 — 참고치이며, 이 상한
/// 단독으로 크래시를 막는다고 증명하지는 않았다(근본 차단은 multithread 제거다). ④ 정상 운용(좌석
/// 수십·훅 호출 ms 단위)은 이 수에 닿지 않는다 — 닿아도 **거절이 아니라 대기**다.
///
/// 【실패 방향】 초과분은 FIFO 로 **기다린다**(typed busy 응답 없음) — 거절은 클라이언트 재시도·자동
/// 기동·sibling 스폰(④ 증폭) 경로를 새로 연다. 세마포어는 닫지 않으므로 `acquire` 실패는 도달 불가이고,
/// 도달하더라도 **허가 없이 진행**(fail-open = 종전 거동)한다 — 게이트 고장이 전 RPC 불통이 되면 안 된다.
const DISPATCH_INFLIGHT_MAX: usize = 128;
static DISPATCH_GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(DISPATCH_INFLIGHT_MAX);

/// ★(0.14.42 · R4-01) 게이트 포화 관측 주기(초)와 경보 문턱(연속 포화 초).
const DISPATCH_GATE_WATCH_SECS: u64 = 5;
const DISPATCH_GATE_SATURATED_ALERT_SECS: u64 = 30;

/// ★(0.14.42 · R4-01) 포화 판정(순수) — 틱마다 `available == 0` 이면 연속 포화 초를 늘리고, 아니면 0. 반환 `(새 연속 초, 이번에
/// 경보를 낼 것인가, 이번에 회복을 알릴 것인가)`. 경보는 문턱을 **처음** 넘은 틱에 1회, 회복은 경보 뒤 첫 비포화 틱에 1회.
fn dispatch_gate_watch_step(saturated_secs: u64, alerted: bool, available: usize, tick_secs: u64) -> (u64, bool, bool) {
    if available == 0 {
        let next = saturated_secs.saturating_add(tick_secs);
        (next, !alerted && next >= DISPATCH_GATE_SATURATED_ALERT_SECS, false)
    } else {
        (0, false, alerted)
    }
}

/// ★(0.14.42 · R4-01) 입장 게이트([`DISPATCH_INFLIGHT_MAX`]) 포화 관측 태스크. 무기한 멈춘 핸들러가 허가를 전부 쥐면 ping 을 뺀
/// 모든 RPC(GUI 키 입력·훅·CLI)가 대기하는데, ping·하트비트·데드맨은 초록이라 자동 회복도 진단도 되지 않았다(④ 관측 사각).
/// 연속 [`DISPATCH_GATE_SATURATED_ALERT_SECS`] 포화면 `dispatch.saturated` 이벤트 + feed(kind=`error` — 정보성 알림 kind · 승인 요청으로 보이지 않게) 1회, 풀리면
/// `dispatch.recovered` 1회. 발행뿐(자동 조치 없음 — 회수는 운영자 판단).
fn spawn_dispatch_gate_watch(daemon: Arc<Daemon>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(DISPATCH_GATE_WATCH_SECS));
        let (mut sat, mut alerted) = (0u64, false);
        loop {
            tick.tick().await;
            let available = DISPATCH_GATE.available_permits();
            let (next, alert, recovered) = dispatch_gate_watch_step(sat, alerted, available, DISPATCH_GATE_WATCH_SECS);
            sat = next;
            if alert {
                alerted = true;
                let body = format!(
                    "데몬 RPC 입장 게이트가 {next}초째 포화(동시 실행 {DISPATCH_INFLIGHT_MAX}건 전부 점유)다 — ping 은 응답하지만 \
                     키 입력·훅·CLI 요청이 대기 중이다. 멈춘 요청(느린 파일시스템 경로 등)을 의심하라."
                );
                daemon.bus.publish(
                    "dispatch.saturated",
                    "system",
                    None,
                    serde_json::json!({"inflight_max": DISPATCH_INFLIGHT_MAX, "saturated_secs": next, "note": body}),
                );
                daemon.push_feed_notification("error", "데몬 요청 처리 포화", &body, None);
            }
            if recovered {
                alerted = false;
                daemon.bus.publish(
                    "dispatch.recovered",
                    "system",
                    None,
                    serde_json::json!({"inflight_max": DISPATCH_INFLIGHT_MAX, "available": available}),
                );
            }
        }
    });
}

/// 입장 면제 — 생존 프로브(`system.ping`) 하나뿐. 핸들러가 즉답(`"pong"`)이라 블로킹 스레드를
/// 마이크로초만 쓴다. 폭주 중에도 데드맨 `probe_holder`·CLI 생존 확인이 줄 뒤에 서지 않게 해
/// '살아 있는데 hung 으로 오판 → 회수'(④) 경로를 막는다. 판정은 정확 일치(대소문자·공백 변형 불인정).
fn dispatch_admission_exempt(method: &str) -> bool {
    method == "system.ping"
}

/// 동기 작업 `f` 를 블로킹 풀에서 돌리되, 면제가 아니면 `gate` 허가를 쥔 **동안만** 돌린다.
/// 허가는 블로킹 클로저 안으로 옮겨져 그 작업이 끝나는 순간 풀린다 — 기다리던 연결 태스크가 도중에
/// 사라져도 허가가 작업보다 먼저 풀리지 않는다(상한이 새지 않는다).
async fn run_admitted<T, F>(
    gate: &'static tokio::sync::Semaphore,
    exempt: bool,
    f: F,
) -> Result<T, tokio::task::JoinError>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let permit = if exempt { None } else { gate.acquire().await.ok() };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
}

tokio::task_local! {
    /// CEO A5990 A: who made this connection, as the Mac named it at that moment (`cys::app_only::peer`).
    static PEER: Option<cys::app_only::Peer>;
}

async fn handle_connection(daemon: Arc<Daemon>, stream: Stream, caller_pid: Option<u32>) {
    handle_connection_capped(
        daemon,
        stream,
        caller_pid,
        first_line_idle_timeout(),
        write_stall_timeout(),
    )
    .await
}

/// `handle_connection` 의 본체 — 첫 줄 상한을 인자로 받는다(테스트가 짧은 상한으로 실제 경로를
/// 그대로 돌릴 수 있게. env 를 흔들면 병렬 테스트가 서로를 오염시킨다).
async fn handle_connection_capped(
    daemon: Arc<Daemon>,
    stream: Stream,
    caller_pid: Option<u32>,
    first_line_cap: Option<std::time::Duration>,
    write_stall_cap: Option<std::time::Duration>,
) {
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    let mut awaiting_first_line = true;
    // ★P1-3: 첫 줄 상한은 **절대 데드라인**이다(매 반복 재장전하는 상대 상한이 아니다).
    //   상대 상한이면 빈 줄을 상한보다 짧은 주기로 흘리는 것만으로 상한이 무한히 밀린다
    //   — 그건 이 상한이 막으려던 바로 그 wedge 다. 한 번만 계산해 `timeout_at` 에 넘긴다.
    let first_line_deadline = first_line_cap.map(|cap| tokio::time::Instant::now() + cap);

    loop {
        // 첫 줄만 시간 유계(위 상수 주석의 근거). 그 뒤 줄들은 종전대로 무계 — 영속 연결을
        // 쥔 정상 클라이언트를 유휴만으로 끊지 않는다.
        // This lexical block must end before any response/admission await: PendingFrame is !Send.
        let parsed = {
            let read = match (awaiting_first_line, first_line_deadline) {
                (true, Some(at)) => {
                    match tokio::time::timeout_at(at, next_received_line_capped(&mut reader, MAX_REQUEST_LINE, &daemon.receipt_registry)).await {
                        Ok(r) => r,
                        Err(_) => return,
                    }
                }
                _ => next_received_line_capped(&mut reader, MAX_REQUEST_LINE, &daemon.receipt_registry).await,
            };
            let Ok(Some((line, frame, end))) = read else { return; };
            parse_received_line(&daemon, line, frame, end)
        };
        let (req, received) = match parsed {
            ParsedReceivedLine::Blank => continue, // blank frames do not reset the original first-line deadline
            ParsedReceivedLine::Invalid(resp) => {
                awaiting_first_line = false; // same existing malformed-nonblank behavior
                if let Err(e) = write_reply_line(&mut write_half, resp, write_stall_cap).await {
                    note_write_stall(&e); return;
                }
                continue;
            }
            ParsedReceivedLine::Request(req, received) => {
                awaiting_first_line = false;
                (req, received)
            }
        };
        if daemon.stopping.load(std::sync::atomic::Ordering::SeqCst) {
            return; // A4578 A5 P4: nothing is saved any more, so nothing is promised
        }

        // ★(0.14.31 · 리뷰 R2 · claude minor) dispatch 는 **동기**다 — 파일 I/O·락·그리고 이제는
        //   큐 배달의 인계 결판 대기(최대 800ms)까지 그 안에서 돈다. 커넥션 태스크에서 그대로
        //   부르면 그 시간만큼 tokio 워커 하나가 통째로 묶인다(운영자 `queue.deliver` 1회가
        //   0.8s). `spawn_blocking` 은 그 일을 블로킹 풀로 옮긴다 — 이 커넥션 안의 순서는
        //   `await` 로 그대로 직렬이고(요청 하나씩), 다른 커넥션·이벤트 스트림은 막히지 않는다.
        let dispatched = {
            let d = daemon.clone();
            // ★(성찰 A15) `req` 는 클로저로 **이동**한다 — 패닉 응답이 그 id 를 잃으면 클라이언트는
            //   어느 요청이 실패했는지 모른다(파이프라인 호출자는 응답을 id 로 짝짓는다). 미리 복사.
            let req_id = req.id.clone();
            // ★FATAL-1: 입장 게이트 — 동시 실행 dispatch ≤ DISPATCH_INFLIGHT_MAX(초과분은 대기 · 거절 없음).
            let exempt = dispatch_admission_exempt(&req.method);
            let peer = PEER.try_with(|p| *p).ok().flatten();
            match run_admitted(&DISPATCH_GATE, exempt, move || match handlers::app_only_refusal(&d, &req, caller_pid, peer) {
                Some(no) => no,
                None => handlers::dispatch_received(&d, req, caller_pid, received),
            })
                .await
            {
                Ok(r) => r,
                // 블로킹 태스크 패닉 — 커넥션을 조용히 끊지 않고 사실을 답한다(종전에는 프로세스
                // 전체가 그 패닉을 안았다 · 이 변경으로 나빠지지 않는다).
                Err(e) => handlers::Reply::Single(cys::err_response(
                    &req_id,
                    "internal_error",
                    &format!("dispatch task failed: {e}"),
                )),
            }
        };
        if daemon.stopping.load(std::sync::atomic::Ordering::SeqCst) {
            return; // the stop began during this request: its change may have missed the save
        }
        match dispatched {
            Reply::Single(resp) => {
                if let Err(e) = write_reply_line(&mut write_half, resp, write_stall_cap).await {
                    note_write_stall(&e);
                    return;
                }
            }
            Reply::EventStream {
                ack,
                after_seq,
                names,
                categories,
            } => {
                run_event_stream(&daemon, &mut write_half, ack, after_seq, names, categories).await;
                return;
            }
            Reply::Attach { ack, surface_id } => {
                run_attach(&daemon, &mut write_half, ack, surface_id).await;
                return;
            }
            Reply::FeedWait {
                id,
                request_id,
                rx,
                timeout_secs,
            } => {
                // T4-15: pause 중에는 카운트다운 동결 — kill-switch가 대기 중인 워커들을
                // timeout-deny로 우수수 떨어뜨리지 않는다 (resume 후 잔여 시간부터 재개).
                let mut rx = rx;
                let mut remaining = timeout_secs;
                let outcome: Option<String> = loop {
                    tokio::select! {
                        r = &mut rx => break r.ok(),
                        // 클라이언트 연결 끊김 감지: 대기 중에는 응답을 아직 쓰기 전이라
                        // events.stream·attach의 write 실패 안전망이 닿지 않는다. read half를
                        // 함께 감시해, 워커가 응답 전에 끊으면(EOF/에러) 즉시 정리하고 빠져나간다.
                        // 없으면 끊긴 워커의 waiter·연결 태스크가 timeout(최대 3600초)까지,
                        // pause 중에는 remaining이 동결돼 resume까지 무기한 잔존한다.
                        read = reader.fill_buf() => match read {
                            // EOF(빈 슬라이스) = 끊김. 비어있지 않은 바이트는 대기 중 추가 전송으로
                            // 프로토콜 위반이라 연결을 신뢰할 수 없다 — 셋 다 끊김으로 정리.
                            Ok([]) | Ok([_, ..]) | Err(_) => break None,
                        },
                        _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                            if !daemon.paused.load(std::sync::atomic::Ordering::Relaxed) {
                                if remaining <= 1 { break None; }
                                remaining -= 1;
                            }
                        }
                    }
                };
                let resp = match outcome {
                    Some(decision) => cys::ok_response(
                        &id,
                        json!({"request_id": request_id, "status": "resolved", "decision": decision}),
                    ),
                    None => {
                        // Timeout or dropped: mark the item and tell the caller.
                        daemon.feed_waiters.lock().unwrap().remove(&request_id);
                        let snapshot = {
                            let mut items = daemon.feed_items.lock().unwrap();
                            items
                                .iter_mut()
                                .find(|i| i.request_id == request_id)
                                .filter(|i| i.status == "pending")
                                .map(|item| {
                                    item.status = "timeout".into();
                                    item.resolved_at = Some(crate::state::now_epoch());
                                    item.clone()
                                })
                        };
                        if let Some(s) = &snapshot {
                            daemon.persist_feed_item(s);
                            daemon.bus.publish(
                                "feed.item.timeout",
                                "feed",
                                None,
                                json!({"request_id": request_id}),
                            );
                            cys::ok_response(
                                &id,
                                json!({"request_id": request_id, "status": "timeout", "decision": null}),
                            )
                        } else {
                            // 동시 feed.reply가 이미 종결 — 승인 결정을 삼키고 timeout으로
                            // 오보하는 대신 실제 결정을 돌려준다 (모순 이벤트도 미발행)
                            let decision = daemon
                                .feed_items
                                .lock()
                                .unwrap()
                                .iter()
                                .find(|i| i.request_id == request_id)
                                .and_then(|i| i.decision.clone());
                            match decision {
                                Some(d) => cys::ok_response(
                                    &id,
                                    json!({"request_id": request_id, "status": "resolved", "decision": d}),
                                ),
                                None => cys::ok_response(
                                    &id,
                                    json!({"request_id": request_id, "status": "timeout", "decision": null}),
                                ),
                            }
                        }
                    }
                };
                if let Err(e) = write_reply_line(&mut write_half, resp, write_stall_cap).await {
                    note_write_stall(&e);
                    return;
                }
            }
            Reply::WaitFor {
                id,
                surface_id,
                pattern,
                timeout_secs,
                since_line,
            } => {
                // T3-14 완료 대기: 데몬 내부 폴링(토큰 비용 0) — plain-line 마커 규약 전제.
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_secs(timeout_secs);
                let mut cursor = since_line;
                let resp = loop {
                    let Some(surface) = daemon.get_surface(surface_id) else {
                        break cys::err_response(
                            &id,
                            "not_found",
                            &format!("surface {surface_id} closed"),
                        );
                    };
                    let (lines, start, echo) = {
                        // ★레이스 차단: scrollback 락을 먼저 잡고 그 안에서 line_count를 읽는다
                        // (writer가 push·fetch_add를 같은 락 아래 수행 — total/sb.len 일관 관측).
                        let sb = surface.scrollback.lock().unwrap_or_else(|e| e.into_inner());
                        let total = surface
                            .line_count
                            .load(std::sync::atomic::Ordering::Relaxed);
                        let oldest = total.saturating_sub(sb.len() as u64);
                        let start = cursor.max(oldest);
                        let skip = (start - oldest) as usize;
                        let lines: Vec<String> = sb.iter().skip(skip).cloned().collect();
                        // ★(0.14.45 · 성찰 2회차 M1-a) 다시 그리기 요청의 반향 줄 구간 — 같은 락 아래에서 읽어 줄과 구간이 한 관측이다.
                        let echo = crate::repaint::echo_ranges(&surface);
                        (lines, start, echo)
                    };
                    // 반향 구간(다시 그려진 옛 줄의 재방송)은 건너뛴다 — 옛 "완료" 표지에 거짓 일치하지 않는다.
                    let matched = crate::repaint::wait_for_match(&lines, start, &echo, &pattern);
                    cursor = start + lines.len() as u64;
                    if let Some((line_no, line)) = matched {
                        break cys::ok_response(
                            &id,
                            json!({"matched": true, "line": line, "line_no": line_no,
                                   "next_cursor": line_no + 1}),
                        );
                    }
                    if surface.exited.load(std::sync::atomic::Ordering::Relaxed) {
                        break cys::ok_response(
                            &id,
                            json!({"matched": false, "reason": "surface_exited",
                                   "next_cursor": cursor}),
                        );
                    }
                    if std::time::Instant::now() >= deadline {
                        break cys::ok_response(
                            &id,
                            json!({"matched": false, "reason": "timeout",
                                   "next_cursor": cursor}),
                        );
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                };
                if let Err(e) = write_reply_line(&mut write_half, resp, write_stall_cap).await {
                    note_write_stall(&e);
                    return;
                }
            }
        }
    }
}

/// T1-6: cys↔cysd ABI producer 자기검증 경계. 응답 `Value`를 `cys::wire::frame_response`로
/// 통과시켜 round-trip 동일성(선언==실제 직렬화)을 검증하고 `_flen`/`_pv`를 additive하게
/// 부착한다(top-level `ok`/`result`는 보존 → 구 디코더 호환). 위반은 T1-3 `Severity`로
/// 사상해 fail-loud 기록한다(Drift/LenMismatch=Critical 격리, VersionSkew=Recoverable).
/// ★(0.14.43 · K1) 부동소수 표기 정밀도 차(`FloatInexact`)만이면 Recoverable 이고 **로그 없이** 카운터만 올린다
/// (진짜 `Drift` 는 카운터 + 프로세스 전역 60초 1줄 — [`abi_note`]).
/// 검증 실패가 응답 자체를 삼켜 클라이언트를 무기한 대기시키지 않도록, 기록 후 legacy 직렬화로
/// 폴백해 한 줄은 항상 내보낸다(가용성 보존 — 격리 판정은 Severity 로그가 담당).
fn abi_severity(e: &cys::wire::AbiError) -> severity::Severity {
    match e {
        cys::wire::AbiError::Drift | cys::wire::AbiError::LenMismatch => severity::Severity::Critical,
        // ★(0.14.43 · K1) 부동소수 표기 정밀도 차는 무결성 위반이 아니다(구조·키·문자열·정수는 동일) → Recoverable.
        cys::wire::AbiError::FloatInexact | cys::wire::AbiError::VersionSkew { .. } => severity::Severity::Recoverable,
    }
}

/// ★(0.14.43 · K1) ABI 자기검증이 **부동소수 표기 정밀도 차만으로** 걸러 legacy 직렬화로 폴백한 프레임 누적(프로세스 전역).
/// 로그는 없다 — `org.status.daemon.abi_float_inexact_total` 로만 보인다(부동소수가 실리는 한 평시에도 값에 따라 늘어나는 정상 신호).
static ABI_FLOAT_INEXACT_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// ★(0.14.43 · K1) **진짜** ABI 불일치(구조·키·문자열·정수·비객체 …)로 폴백한 프레임 누적(프로세스 전역) —
/// `org.status.daemon.abi_drift_total`. 0 이 아니면 와이어 결함이다(로그는 [`ABI_DRIFT_LOG_MIN_GAP`] 에 1줄).
static ABI_DRIFT_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// 진짜 Drift 로그의 프로세스 전역 최소 간격 — 폭주 차단(종전: 폴백마다 1줄 → 라이브 데몬 로그의 약 98%).
const ABI_DRIFT_LOG_MIN_GAP: std::time::Duration = std::time::Duration::from_secs(60);
/// 진짜 Drift 로그 게이트(프로세스 전역 1개).
static ABI_DRIFT_LOG: AbiDriftLog = AbiDriftLog::new();

/// `org.status.daemon.abi_float_inexact_total` — 부동소수 표기 정밀도 차로만 폴백한 프레임 누적(이 프로세스).
fn abi_float_inexact_total() -> u64 {
    ABI_FLOAT_INEXACT_TOTAL.load(std::sync::atomic::Ordering::Relaxed)
}

/// `org.status.daemon.abi_drift_total` — 진짜 ABI 불일치로 폴백한 프레임 누적(이 프로세스).
fn abi_drift_total() -> u64 {
    ABI_DRIFT_TOTAL.load(std::sync::atomic::Ordering::Relaxed)
}

/// 순수: 지금 진짜 Drift 로그를 한 줄 낼 차례인가 — 한 번도 안 냈거나(`last == None`) 마지막 로그 뒤
/// [`ABI_DRIFT_LOG_MIN_GAP`] 이상 지났을 때. `now < last`(시계 역행)는 아직 아님(`saturating` — 패닉 없음).
fn drift_log_due(now: std::time::Instant, last: Option<std::time::Instant>) -> bool {
    match last {
        None => true,
        Some(t) => now.saturating_duration_since(t) >= ABI_DRIFT_LOG_MIN_GAP,
    }
}

/// 진짜 Drift 로그 게이트 — 마지막으로 찍은 시각과 그 뒤 억제한 건수.
struct AbiDriftLog {
    last: std::sync::Mutex<Option<std::time::Instant>>,
    suppressed: std::sync::atomic::AtomicU64,
}

impl AbiDriftLog {
    const fn new() -> Self {
        Self {
            last: std::sync::Mutex::new(None),
            suppressed: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Drift 한 건을 센다: 지금 찍을 차례면 `Some(그 사이 억제한 건수)`(억제 건수는 0 으로 되돌린다), 아니면 `None`(억제 +1).
    /// 락은 시각 판정·갱신에만 짧게 잡는다(I/O·await 없음 · 중독돼도 그대로 쓴다 — 패닉 없음). 동시 호출에서도 승자는 하나다.
    fn take_due(&self, now: impl FnOnce() -> std::time::Instant) -> Option<u64> {
        use std::sync::atomic::Ordering::Relaxed;
        let due = {
            let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
            let now = now();
            let due = drift_log_due(now, *last);
            if due {
                *last = Some(now);
            }
            due
        };
        if due {
            Some(self.suppressed.swap(0, Relaxed))
        } else {
            self.suppressed.fetch_add(1, Relaxed);
            None
        }
    }
}

/// 진짜 Drift 로그 한 줄 — 종전 문구 앞부분(`[cysd] ABI producer self-verify critical (Drift) — falling back to legacy serialization`)은
/// 그대로(운영자 grep 호환)이고 뒤에 억제 건수만 붙인다.
fn abi_drift_log_line(e: &cys::wire::AbiError, suppressed: u64) -> String {
    format!(
        "[cysd] ABI producer self-verify {} ({:?}) — falling back to legacy serialization (suppressed {suppressed} since last)",
        abi_severity(e).as_str(),
        e
    )
}

/// ABI 자기검증 실패 한 건의 기록 — 계수하고, **지금 찍어야 할 로그 한 줄**이 있으면 돌려준다(출력은 호출자 몫 — 테스트가 줄 수를 센다).
/// `FloatInexact` 는 카운터만 올리고 로그는 **없다**. 그 밖(`Drift` …)은 `drift` 카운터를 올리고 `gate` 가 허락할 때만 한 줄.
/// 시각(`now`)은 로그 판정이 필요한 Drift 갈래에서만 잰다(정상 프레임·부동소수 갈래는 시계를 읽지 않는다).
fn abi_note(
    e: &cys::wire::AbiError,
    now: impl FnOnce() -> std::time::Instant,
    float_inexact: &std::sync::atomic::AtomicU64,
    drift: &std::sync::atomic::AtomicU64,
    gate: &AbiDriftLog,
) -> Option<String> {
    use std::sync::atomic::Ordering::Relaxed;
    if matches!(e, cys::wire::AbiError::FloatInexact) {
        float_inexact.fetch_add(1, Relaxed);
        return None;
    }
    drift.fetch_add(1, Relaxed);
    gate.take_due(now).map(|suppressed| abi_drift_log_line(e, suppressed))
}

/// 응답 `Value` → 전송 프레임(개행 포함) — 응답 상한·ABI 자기검증을 거친다(종전 `write_line` 앞부분 그대로).
/// ★(0.14.43 · K1) 계수·로그는 `abi_note` 한 곳에서 결정한다(전역 카운터·60초 1줄 게이트·stderr 출력). 로그 쓰기 실패
/// (EPIPE·ENOSPC)는 무시한다 — `eprintln!` 은 그때 패닉하는데 모든 응답이 이 함수를 지나므로 로그 때문에 연결이 죽으면
/// 안 된다(`note_write_stall` 과 같은 관례).
fn frame_line(value: &serde_json::Value) -> String {
    frame_line_with(
        value,
        std::time::Instant::now,
        &ABI_FLOAT_INEXACT_TOTAL,
        &ABI_DRIFT_TOTAL,
        &ABI_DRIFT_LOG,
        &mut |line| {
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "{line}");
        },
    )
}

/// [`frame_line`] 의 본체 — 시계·카운터·게이트·로그 출력구를 주입받는다(테스트가 격리 상태로 바이트·카운터·줄 수를 잰다).
fn frame_line_with(
    value: &serde_json::Value,
    now: impl FnOnce() -> std::time::Instant,
    float_inexact: &std::sync::atomic::AtomicU64,
    drift: &std::sync::atomic::AtomicU64,
    gate: &AbiDriftLog,
    emit: &mut dyn FnMut(&str),
) -> String {
    // T4-5A(==T5-6 strand-3, ONE guard): 단일 RPC 응답 바이트 상한. cap 초과 시 fail-loud
    // 트렁케이트 sentinel로 치환(컨텍스트/메모리 폭주 차단). 직교 가드 — watchdog와 별개 책임.
    let capped = cys::wire::cap_response(value);
    let value: &serde_json::Value = capped.as_ref().unwrap_or(value);
    match cys::wire::frame_response(value) {
        Ok(framed) => framed,
        Err(e) => {
            if let Some(line) = abi_note(&e, now, float_inexact, drift, gate) {
                emit(&line);
            }
            // legacy 직렬화 폴백 — `Drift`·`FloatInexact` 모두 종전 Drift 폴백과 바이트 동일(메타 `_flen`/`_pv` 없음 →
            // 구 클라이언트도 무검증 수용).
            let mut body = serde_json::to_string(value).unwrap_or_default();
            body.push('\n');
            body
        }
    }
}

/// 한 줄 쓰기(무기한) — 스트림(`events.stream`·`surface.attach`) 전용. 단발 응답은 [`write_reply_line`].
async fn write_line<W: AsyncWrite + Unpin>(
    w: &mut W,
    value: &serde_json::Value,
) -> std::io::Result<()> {
    let line = frame_line(value);
    w.write_all(line.as_bytes()).await?;
    w.flush().await
}

/// ★R3-5 단발 응답 한 프레임 쓰기 — `stall` 동안 커널이 **한 바이트도** 받지 않으면 `TimedOut`.
/// 진행(부분 쓰기)이 있을 때마다 상한을 새로 건다(무진행 축 — [`WRITE_STALL_SECS`] 주석).
/// `value` 를 **소유**로 받아 프레임을 만든 즉시 버린다 — 멈춘 연결이 응답 `Value` 와 프레임 문자열을
/// 둘 다 쥐지 않게(멈춘 연결당 점유가 프레임 하나로 준다).
/// `None` = 종전 `write_line` 과 바이트·거동 동일(롤백). 만료 뒤 호출자는 **아무것도 더 쓰지 않고** 닫는다.
async fn write_reply_line<W: AsyncWrite + Unpin>(
    w: &mut W,
    value: serde_json::Value,
    stall: Option<std::time::Duration>,
) -> std::io::Result<()> {
    let line = frame_line(&value);
    drop(value);
    let Some(stall) = stall else {
        w.write_all(line.as_bytes()).await?;
        return w.flush().await;
    };
    let total = line.len();
    let mut rest = line.as_bytes();
    let stalled = |sent: usize| {
        std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("write stalled {}s ({sent}/{total} bytes sent)", stall.as_secs()),
        )
    };
    while !rest.is_empty() {
        let n = match tokio::time::timeout(stall, w.write(rest)).await {
            Ok(r) => r?,
            Err(_) => return Err(stalled(total - rest.len())),
        };
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        rest = &rest[n..];
    }
    match tokio::time::timeout(stall, w.flush()).await {
        Ok(r) => r,
        Err(_) => Err(stalled(total)),
    }
}

/// 쓰기 상한으로 닫은 연결의 흔적 — 처음 3회와 그 뒤 2의 거듭제곱 번째만 남긴다(로그 폭주 차단).
/// 상한 만료(`TimedOut`) 외의 쓰기 실패(EPIPE 등 = 상대가 먼저 닫음)는 종전대로 조용히 끝낸다.
/// 로그 쓰기 실패는 무시한다(`eprintln!` 은 stderr 쓰기 실패(EPIPE·ENOSPC) 시 패닉 — accept 루프와 같은
/// 관례. 이 경로는 상대가 유발하므로 디스크가 찬 호스트에서 패닉을 만들지 않는다).
static WRITE_STALL_CLOSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn note_write_stall(e: &std::io::Error) {
    use std::io::Write as _;
    if e.kind() != std::io::ErrorKind::TimedOut {
        return;
    }
    let n = WRITE_STALL_CLOSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if n <= 3 || n.is_power_of_two() {
        let _ = writeln!(
            std::io::stderr(),
            "[cysd] write-stall: 응답을 읽지 않는 연결을 닫았다 — {e} · 누적 {n}회 \
             (해제 CYS_CONN_WRITE_STALL_SECS=0)"
        );
    }
}

/// Push channel: replay missed events, then forward live events until the client disconnects.
async fn run_event_stream<W: AsyncWrite + Unpin>(
    daemon: &Arc<Daemon>,
    w: &mut W,
    ack: serde_json::Value,
    after_seq: Option<u64>,
    names: Vec<String>,
    categories: Vec<String>,
) {
    // Subscribe BEFORE replay so no events fall into the gap.
    let mut rx = daemon.bus.subscribe();
    // dispatch 시점이 아닌 구독 직후의 최신 seq로 갱신 — 클라이언트 커서 시드 정확화
    let mut ack = ack;
    let live_latest = daemon.bus.latest_seq();
    ack["latest_seq"] = json!(live_latest);
    // (1)-sync: resume 블록도 구독 직후 최신값으로 동기 — dispatch 시점 값과 어긋나지 않게
    if ack.get("resume").is_some() {
        ack["resume"]["latest_seq"] = json!(live_latest);
        ack["resume"]["next_seq"] = json!(live_latest + 1);
    }
    if write_line(w, &ack).await.is_err() {
        return;
    }
    let mut last_seq = after_seq.unwrap_or(0);
    if let Some(after) = after_seq {
        // 갭 신호: 커서 이후 일부 이벤트가 ring에서 밀려나 재생 불가하면 무음 유실 대신 알린다
        let (oldest, latest) = daemon.bus.replay_bounds();
        let gap_until = oldest.map(|o| o.saturating_sub(1)).unwrap_or(latest);
        if gap_until > after {
            let warn = json!({"type": "error", "ok": false,
                "error": {"code": "replay_gap",
                    "message": format!("events {}..={} no longer available (ring evicted or daemon restarted)", after + 1, gap_until)}});
            if write_line(w, &warn).await.is_err() {
                return;
            }
        }
        for event in daemon.bus.replay_after(after) {
            last_seq = event["seq"].as_u64().unwrap_or(last_seq);
            if events::event_matches(&event, &names, &categories)
                && write_line(w, &event).await.is_err()
            {
                return;
            }
        }
    }
    // (2b) live 루프: 15s heartbeat 타이머와 함께 select! — 이벤트 무발생 구간에서도
    // half-open 소켓을 조기 감지·재연결 유도. 패턴은 run_attach(아래)의 select! 동일.
    let mut hb = tokio::time::interval(std::time::Duration::from_secs(15));
    hb.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    hb.tick().await; // 첫 tick은 즉시 발화 — 소비해 15s 후부터 heartbeat
    loop {
        tokio::select! {
            r = rx.recv() => match r {
                Ok(event) => {
                    let seq = event["seq"].as_u64().unwrap_or(0);
                    if seq <= last_seq {
                        continue; // already replayed
                    }
                    last_seq = seq; // 중복 차단 커서 전진(원본 누락 — 의도 명확화, 동작 동일)
                    if events::event_matches(&event, &names, &categories)
                        && write_line(w, &event).await.is_err()
                    {
                        return;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    let warn = json!({"type": "error", "ok": false,
                        "error": {"code": "slow_consumer", "message": format!("dropped {n} events")}});
                    let _ = write_line(w, &warn).await;
                    return; // (2a) 종료해 클라이언트가 last_seq부터 재replay로 갭을 메우게 강제
                }
                Err(_) => return,
            },
            _ = hb.tick() => {
                let beat = json!({"type": "heartbeat", "latest_seq": daemon.bus.latest_seq()});
                if write_line(w, &beat).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// 0.14.56 #12: no-progress time after which a pending attach write is abandoned — only once the
/// surface is gone ([`attach_surface_gone`]). Never applied to a live surface.
const ATTACH_GONE_STALL: std::time::Duration = std::time::Duration::from_secs(5);
/// How often a write that already passed [`ATTACH_GONE_STALL`] re-checks whether the surface is gone.
const ATTACH_GONE_RECHECK: std::time::Duration = std::time::Duration::from_secs(1);

/// Gone = reader EOF (`exited`), or no longer this Arc in the daemon map (`close_surface_effect`
/// is the only remover; on ConPTY a closed seat never reaches reader EOF while it is held).
fn attach_surface_gone(daemon: &Arc<Daemon>, s: &Arc<crate::state::Surface>) -> bool {
    s.exited.load(std::sync::atomic::Ordering::Relaxed)
        || !daemon.get_surface(s.id).is_some_and(|cur| Arc::ptr_eq(&cur, s))
}

/// Writes attach bytes. Abandons (returns false) only when the surface is gone AND the pending write
/// call has made no progress for [`ATTACH_GONE_STALL`] since that call started — a fresh clock per
/// call, so a client that keeps reading, or any live surface, is never cut. A pending `write` call
/// has accepted nothing, so dropping it loses no byte. `flush` stays outside the guard: the writer is
/// a split of the raw connection stream (no user-space buffer), so it completes at once — if a
/// buffered writer is ever put here, move the flush under the guard.
async fn write_attach_bytes<W: AsyncWrite + Unpin>(w: &mut W, bytes: &[u8], gone: impl Fn() -> bool) -> bool {
    let mut off = 0;
    while off < bytes.len() {
        let mut wake = tokio::time::Instant::now() + ATTACH_GONE_STALL;
        let write = w.write(&bytes[off..]);
        tokio::pin!(write);
        let n = loop {
            tokio::select! {
                biased;
                r = &mut write => match r {
                    Ok(0) | Err(_) => return false,
                    Ok(n) => break n,
                },
                _ = tokio::time::sleep_until(wake) => {
                    if gone() {
                        return false;
                    }
                    wake = tokio::time::Instant::now() + ATTACH_GONE_RECHECK;
                }
            }
        };
        off += n;
    }
    w.flush().await.is_ok()
}

/// Raw PTY output mirror: ack line (JSON), then raw bytes as they arrive.
async fn run_attach<W: AsyncWrite + Unpin>(
    daemon: &Arc<Daemon>,
    w: &mut W,
    ack: serde_json::Value,
    surface_id: u64,
) {
    let Some(surface) = daemon.get_surface(surface_id) else {
        // dispatch 검사와 재조회 사이에 surface가 닫힌 경우 — 무응답 종료 대신 에러를 알린다
        let err = json!({"type": "ack", "ok": false,
            "error": {"code": "not_found", "message": format!("surface {surface_id} closed")}});
        let _ = write_line(w, &err).await;
        return;
    };
    // parser 락 아래에서 구독+스냅샷 — 그 사이 도착한 청크가 스냅샷과 live 양쪽에
    // 중복 배달되는 창을 닫는다 (reader 스레드는 parser 락에서 직렬화됨)
    let (mut rx, snapshot) = {
        let parser = surface.parser.lock().unwrap_or_else(|e| e.into_inner());
        let rx = surface.out_tx.subscribe();
        (rx, parser.screen().contents_formatted())
    };
    if write_line(w, &ack).await.is_err() {
        return;
    }
    let gone = || attach_surface_gone(daemon, &surface);
    // Send a formatted (color/cursor-accurate) redraw of the current screen first.
    if !snapshot.is_empty() && !write_attach_bytes(w, &snapshot, gone).await {
        return;
    }
    loop {
        // out_tx Sender는 Surface 구조체가 소유라 자력 종료(셸 exit) 후에도 채널이 닫히지
        // 않는다 — 좌석이 사라졌는지(reader EOF 또는 맵에서 빠짐)를 주기 점검해 스트림을 끝내야
        // 클라이언트가 EOF를 받는다. 출력이 1초 없을 때만 보므로 진행 중인 쓰기를 자르지 않는다.
        tokio::select! {
            r = rx.recv() => match r {
                Ok(chunk) => {
                    if !write_attach_bytes(w, &chunk, gone).await {
                        return;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            },
            _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                if gone() {
                    return;
                }
            }
        }
    }
}

#[cfg(all(test, unix))]
mod startup_lock_retry_tests {
    use super::*;
    use std::os::unix::io::AsRawFd;
    use std::time::Duration;

    #[test]
    fn default_schedule_exceeds_one_second_and_backs_off() {
        let s = schedule_for_budget(1550);
        let ms: Vec<u64> = s.iter().map(|d| d.as_millis() as u64).collect();
        assert_eq!(ms, vec![50, 100, 200, 400, 800], "지수 백오프");
        let total: u64 = ms.iter().sum();
        assert!(
            total >= 1000,
            "총 예산 ≥1s여야 doctor의 순간 락 보유를 흡수한다(실제 {total}ms)"
        );
    }

    #[test]
    fn budget_knob_is_injectable_for_deterministic_tests() {
        assert!(
            schedule_for_budget(0).is_empty(),
            "예산 0 = 재시도 없음(구 동작 재현용)"
        );
        let s = schedule_for_budget(120);
        assert_eq!(
            s.iter().map(|d| d.as_millis() as u64).sum::<u64>(),
            120,
            "예산을 넘지 않는다"
        );
    }

    #[test]
    fn jitter_stays_within_twenty_percent() {
        for _ in 0..200 {
            let d = jittered(Duration::from_millis(100));
            assert!(
                (80..=120).contains(&(d.as_millis() as u64)),
                "±20% 밖: {d:?}"
            );
        }
        assert_eq!(jittered(Duration::from_millis(1)).as_millis(), 1, "미세값 무변");
    }

    #[test]
    fn retry_loop_wins_the_lock_a_doctor_briefly_held() {
        // ★결정론: 벽시계 경합이 아니라 "doctor 보유 구간 < 재시도 예산"을 노브로 고정해 재현한다.
        // 재시도가 없으면 이 시나리오에서 부팅 데몬은 dead-holder-reclaim-failed로 오사유 exit(1)한다.
        let d = std::env::temp_dir().join(format!(
            "cysd-lockretry-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        let lock = d.join("cys.lock");
        let doctor = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock)
            .unwrap();
        assert_eq!(
            unsafe { libc::flock(doctor.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0,
            "doctor가 락을 쥔 상태 모사"
        );
        let hold_ms = 300u64; // doctor 진단 2건 연속 실행의 상한을 넉넉히 상회하는 보유 구간.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(hold_ms));
            drop(doctor);
        });

        let booting = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock)
            .unwrap();
        let try_flock = |f: &std::fs::File| unsafe {
            libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0
        };
        assert!(!try_flock(&booting), "첫 시도는 실패(경합 재현)");
        let mut won = false;
        for backoff in schedule_for_budget(1550) {
            std::thread::sleep(jittered(backoff));
            if try_flock(&booting) {
                won = true;
                break;
            }
        }
        assert!(won, "재시도 예산(1550ms) 안에서 {hold_ms}ms 보유를 흡수해 승리해야 한다");
        std::fs::remove_dir_all(&d).ok();
    }
}

#[cfg(test)]
mod env_scrub_tests {
    /// 회귀 박제: claude 세션 안에서 spawn된 데몬이 세션 정체성 env를 보존하면 PTY 자식
    /// claude가 child-session으로 강등돼 트랜스크립트 미영속(복원·recall·T5 전부 파괴).
    /// scrub은 누설 변수만 제거하고 무관 변수는 보존해야 한다.
    #[test]
    fn scrub_removes_leaky_session_vars_only() {
        let _scrub_env = crate::governance::ReapEnvGuard::set(&[
            ("CLAUDE_CODE_SESSION_ID", "parent-session"),
            ("CLAUDE_CODE_CHILD_SESSION", "1"),
            ("CLAUDECODE", "1"),
            ("CYS_SCRUB_TEST_KEEP", "yes"), // 무관 변수 — 보존 확인용
        ]);
        super::scrub_claude_session_env();
        assert!(std::env::var_os("CLAUDE_CODE_SESSION_ID").is_none());
        assert!(std::env::var_os("CLAUDE_CODE_CHILD_SESSION").is_none());
        assert!(std::env::var_os("CLAUDECODE").is_none());
        assert_eq!(
            std::env::var("CYS_SCRUB_TEST_KEEP").as_deref(),
            Ok("yes"),
            "무관 env까지 지우면 안 된다"
        );
    }
}

#[cfg(test)]
mod abi_severity_tests {
    use crate::severity::Severity;

    /// T1-6: AbiError → T1-3 Severity 사상이 §4.2 계약과 일치하는지 박제.
    /// Drift/LenMismatch=Critical(격리), VersionSkew=Recoverable(graceful).
    #[test]
    fn abi_error_to_severity() {
        assert_eq!(super::abi_severity(&cys::wire::AbiError::Drift), Severity::Critical);
        assert_eq!(
            super::abi_severity(&cys::wire::AbiError::LenMismatch),
            Severity::Critical
        );
        assert_eq!(
            super::abi_severity(&cys::wire::AbiError::VersionSkew {
                peer_pv: 2,
                local_pv: cys::wire::PROTO_PV
            }),
            Severity::Recoverable
        );
        // 격리 술어와의 정합: Critical만 격리, Recoverable은 재시도.
        assert!(super::abi_severity(&cys::wire::AbiError::Drift).is_critical());
        assert!(!super::abi_severity(&cys::wire::AbiError::VersionSkew {
            peer_pv: 2,
            local_pv: cys::wire::PROTO_PV
        })
        .is_critical());
    }

    /// ★(0.14.43 · K1) 부동소수 표기 정밀도 차(`FloatInexact`)는 무결성 위반이 아니다 → Recoverable(격리 안 함).
    /// 진짜 불일치(`Drift`·`LenMismatch`)는 Critical 그대로. 적색(돌연변이 M5 = FloatInexact → Critical): 첫 단언이 깨진다.
    #[test]
    fn k1_float_inexact_is_not_critical_while_drift_still_is() {
        let fi = super::abi_severity(&cys::wire::AbiError::FloatInexact);
        assert_eq!(fi, Severity::Recoverable);
        assert!(!fi.is_critical(), "FloatInexact 는 critical 이 아니다");
        assert!(super::abi_severity(&cys::wire::AbiError::Drift).is_critical(), "Drift 는 critical");
        assert!(super::abi_severity(&cys::wire::AbiError::LenMismatch).is_critical(), "LenMismatch 는 critical");
    }
}

/// ★(0.14.43 · K1) ABI producer 자기검증의 부동소수 거짓 양성 — `frame_line` 의 판정·계수·로그·와이어 바이트 핀.
///
/// 증상(라이브 0.14.42): 데몬 로그의 약 98% 가 `ABI producer self-verify critical (Drift) — falling back to legacy serialization`
/// 한 줄이었다. 원인: serde_json 기본 기능의 부동소수 재파싱이 best-effort 라 17자리 f64 가 1ulp 어긋나 `Drift` 로 잡힌다.
/// 수리: 판정만 가른다(`FloatInexact` = 로그 없이 카운터만 · 진짜 `Drift` = 카운터 + 프로세스 전역 60초 1줄). **와이어 바이트는
/// 종전과 같다**(`float_roundtrip` 을 켜지 않는다 — 켜면 구 클라이언트가 부동소수 프레임에서 `LenMismatch` 로 값에 따라 간헐 실패한다).
/// 적색(수정 전 = 어긋나면 로그 한 줄·카운터 없음): `k1_frame_line_float_inexact_*`. 돌연변이: M4(FloatInexact 도 로그) ·
/// M6(로그 게이트 항상 허용) · M7(폴백 바이트 변경) · M11(억제 건수 미초기화) · M12(float 카운터 미증가) · M14(전역 배선 뒤바뀜).
#[cfg(test)]
mod abi_frame_tests {
    use super::{
        abi_drift_log_line, abi_drift_total, abi_float_inexact_total, drift_log_due, frame_line, frame_line_with,
        AbiDriftLog, ABI_DRIFT_LOG_MIN_GAP,
    };
    use cys::wire::AbiError;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::{Duration, Instant};

    /// 종전 로그 문구의 앞부분 — 운영자 grep 호환(바꾸지 않는다).
    const LEGACY_PREFIX: &str =
        "[cysd] ABI producer self-verify critical (Drift) — falling back to legacy serialization";

    /// 이 빌드에서 round-trip 이 어긋나는 f64 하나 — 결정론 벡터 `92.2547419781119086`(최단 표기 `92.25474197811191` 이 1ulp 어긋남)를
    /// 먼저 쓰고, 어긋나지 않으면 `1.0 + k*EPSILON`(k < 2000) 후보에서 첫 값을 쓴다. 둘 다 없으면 계측 무효(패닉).
    pub(crate) fn inexact_frame() -> Value {
        fn frame(x: f64) -> Value {
            json!({"id": 1, "ok": true, "result": {"used_pct": x}})
        }
        fn reparse_differs(v: &Value) -> bool {
            let back: Value = serde_json::from_str(&serde_json::to_string(v).unwrap()).unwrap();
            back != *v
        }
        let brief = frame(92.2547419781119086_f64);
        if reparse_differs(&brief) {
            return brief;
        }
        (0..2000u32)
            .map(|k| frame(1.0 + f64::from(k) * f64::EPSILON))
            .find(reparse_differs)
            .expect("계측 무효 — 이 빌드의 serde_json 은 재파싱이 어긋나는 f64 를 만들지 못한다(float_roundtrip 이 켜졌나?)")
    }

    /// `frame_line_with` 를 격리 상태(로컬 카운터·게이트·시계)로 돌려 (프레임, 찍힌 로그 줄들) 을 얻는다.
    fn run(value: &Value, now: Instant, f: &AtomicU64, d: &AtomicU64, gate: &AbiDriftLog) -> (String, Vec<String>) {
        let mut lines: Vec<String> = Vec::new();
        let out = frame_line_with(value, move || now, f, d, gate, &mut |l| lines.push(l.to_string()));
        (out, lines)
    }

    /// ★와이어 바이트 동일 핀 — 부동소수 정밀도 차(`FloatInexact`)로 폴백한 프레임은 종전 `Drift` 폴백이 내보내던 바이트
    /// (`serde_json::to_string(value) + "\n"`)와 **한 바이트도 다르지 않다**(`_flen`·`_pv` 없음 → 구 클라이언트는 무검증 수용).
    /// 그리고: float 카운터 +1 · drift 카운터 0 · 로그 0줄(몇 번을 반복해도) · 로그 게이트 무접촉.
    #[test]
    fn k1_frame_line_float_inexact_fallback_is_byte_identical_counts_and_never_logs() {
        let v = inexact_frame();
        let (f, d, gate) = (AtomicU64::new(0), AtomicU64::new(0), AbiDriftLog::new());
        let t0 = Instant::now();
        let legacy = format!("{}\n", serde_json::to_string(&v).unwrap());

        let (out, lines) = run(&v, t0, &f, &d, &gate);
        assert_eq!(out, legacy, "폴백 바이트가 종전 Drift 폴백과 다르다");
        assert!(!out.contains("_flen") && !out.contains("_pv"), "폴백 프레임에 메타가 붙었다: {out}");
        assert_eq!((f.load(Relaxed), d.load(Relaxed)), (1, 0), "FloatInexact 는 float 카운터만 +1");
        assert!(lines.is_empty(), "FloatInexact 는 로그 0줄: {lines:?}");

        for i in 1..1000u64 {
            let (out, lines) = run(&v, t0 + Duration::from_secs(i), &f, &d, &gate);
            assert_eq!(out, legacy);
            assert!(lines.is_empty(), "반복 {i}회째 로그가 나왔다: {lines:?}");
        }
        assert_eq!((f.load(Relaxed), d.load(Relaxed)), (1000, 0));
        assert_eq!(gate.suppressed.load(Relaxed), 0, "로그 게이트는 FloatInexact 에 무접촉");
        assert!(gate.last.lock().unwrap().is_none(), "로그 게이트가 시각을 기록했다");
    }

    /// ★와이어 바이트 동일 핀(Ok 경로) — 검증을 통과한 프레임은 종전과 한 바이트도 다르지 않다(메타 `_flen`·`_pv` 부착) ·
    /// 카운터 0 · 로그 0줄. (리터럴은 wire.rs `k1_wire_bytes_ok_path_golden` 과 같다.)
    #[test]
    fn k1_frame_line_ok_path_bytes_unchanged_and_silent() {
        let v = json!({"id": 1, "ok": true, "result": {"used_pct": 92.5, "rows": [1, 2, 3]}});
        let (f, d, gate) = (AtomicU64::new(0), AtomicU64::new(0), AbiDriftLog::new());
        let (out, lines) = run(&v, Instant::now(), &f, &d, &gate);
        assert_eq!(
            out,
            "{\"_flen\":32,\"_pv\":1,\"id\":1,\"ok\":true,\"result\":{\"rows\":[1,2,3],\"used_pct\":92.5}}\n"
        );
        assert_eq!((f.load(Relaxed), d.load(Relaxed)), (0, 0));
        assert!(lines.is_empty(), "정상 프레임에 로그가 나왔다: {lines:?}");
    }

    /// 진짜 Drift(비-객체 응답 = 와이어 계약 위반)는 여전히 Drift — 폴백 바이트는 종전과 같고, drift 카운터가 매번 오르며,
    /// 로그는 **프로세스 전역 60초에 1줄**이고 억제한 건수를 함께 찍는다(`… (suppressed N since last)`).
    /// 적색(돌연변이 M6 = 게이트 항상 허용): 2번째 호출에서 줄이 또 나와 깨진다.
    #[test]
    fn k1_frame_line_real_drift_counts_and_logs_once_per_minute_with_suppressed_count() {
        let v = json!([1, 2, 3]);
        let (f, d, gate) = (AtomicU64::new(0), AtomicU64::new(0), AbiDriftLog::new());
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);

        let (out, lines) = run(&v, at(0), &f, &d, &gate);
        assert_eq!(out, "[1,2,3]\n", "Drift 폴백 바이트 불변(메타 없음)");
        assert_eq!((f.load(Relaxed), d.load(Relaxed)), (0, 1));
        assert_eq!(lines, vec![format!("{LEGACY_PREFIX} (suppressed 0 since last)")], "첫 Drift 는 바로 한 줄");

        for s in [1, 2, 3, 4, 5, 59] {
            let (out, lines) = run(&v, at(s), &f, &d, &gate);
            assert_eq!(out, "[1,2,3]\n");
            assert!(lines.is_empty(), "{s}초: 60초 안에는 찍지 않는다: {lines:?}");
        }
        assert_eq!(d.load(Relaxed), 7, "억제해도 센다");

        let (_, lines) = run(&v, at(60), &f, &d, &gate);
        assert_eq!(lines, vec![format!("{LEGACY_PREFIX} (suppressed 6 since last)")], "60초째: 한 줄 + 그 사이 억제 6건");
        let (_, lines) = run(&v, at(61), &f, &d, &gate);
        assert!(lines.is_empty());
        let (_, lines) = run(&v, at(120), &f, &d, &gate);
        assert_eq!(lines, vec![format!("{LEGACY_PREFIX} (suppressed 1 since last)")], "120초째: 직전 로그(60초) 뒤 억제는 61초의 1건");
        assert_eq!((f.load(Relaxed), d.load(Relaxed)), (0, 10), "float 카운터는 Drift 에 무접촉");
    }

    /// 로그 상한 판정(순수) 진리표 — 한 번도 안 냈으면 항상 낼 차례 · 직전 로그 뒤 정확히 60초부터 · 시계 역행은 아직 아님.
    #[test]
    fn k1_drift_log_due_truth_table() {
        let t = Instant::now();
        assert!(drift_log_due(t, None), "한 번도 안 냈으면 낼 차례");
        assert!(!drift_log_due(t, Some(t)), "같은 순간은 아직");
        assert!(!drift_log_due(t + Duration::from_secs(1), Some(t)));
        assert!(!drift_log_due(t + ABI_DRIFT_LOG_MIN_GAP - Duration::from_millis(1), Some(t)), "59.999초는 아직");
        assert!(drift_log_due(t + ABI_DRIFT_LOG_MIN_GAP, Some(t)), "정확히 60초부터");
        assert!(drift_log_due(t + ABI_DRIFT_LOG_MIN_GAP + Duration::from_secs(1), Some(t)));
        assert!(!drift_log_due(t, Some(t + Duration::from_secs(5))), "시계 역행(now < last)은 아직 — 패닉 없음");
        assert_eq!(ABI_DRIFT_LOG_MIN_GAP, Duration::from_secs(60), "상한은 60초 1줄");
    }

    /// 동시 호출에서도 한 창에 승자는 하나이고, 승자가 보고한 억제 건수 + 남은 억제 건수 = 승자를 뺀 전 호출 — 하나도 잃지 않는다.
    #[test]
    fn k1_drift_log_gate_admits_exactly_one_per_window_under_contention() {
        const THREADS: u64 = 8;
        const CALLS: u64 = 500;
        let gate = AbiDriftLog::new();
        let t0 = Instant::now();
        let (winners, reported) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|s| {
            for _ in 0..THREADS {
                s.spawn(|| {
                    for _ in 0..CALLS {
                        if let Some(n) = gate.take_due(move || t0) {
                            winners.fetch_add(1, Relaxed);
                            reported.fetch_add(n, Relaxed);
                        }
                    }
                });
            }
        });
        assert_eq!(winners.load(Relaxed), 1, "한 창에 로그 승자는 정확히 하나");
        assert_eq!(
            reported.load(Relaxed) + gate.suppressed.load(Relaxed),
            THREADS * CALLS - 1,
            "억제 건수를 잃었다"
        );
    }

    /// 로그 문구 핀 — 종전 문구의 앞부분은 한 글자도 바뀌지 않는다(운영자 grep 호환) · 뒤에 억제 건수만 붙는다.
    #[test]
    fn k1_drift_log_line_keeps_legacy_prefix_and_appends_suppressed_count() {
        assert_eq!(abi_drift_log_line(&AbiError::Drift, 0), format!("{LEGACY_PREFIX} (suppressed 0 since last)"));
        assert_eq!(abi_drift_log_line(&AbiError::Drift, 41), format!("{LEGACY_PREFIX} (suppressed 41 since last)"));
        assert!(abi_drift_log_line(&AbiError::Drift, 7).starts_with(LEGACY_PREFIX));
    }

    /// 실제 전역 카운터 경로 — `frame_line`(운영 진입점)이 부동소수 정밀도 차 프레임을 종전 Drift 폴백과 같은 바이트로 내보내고
    /// 전역 `ABI_FLOAT_INEXACT_TOTAL` 을 올린다(로그 출력은 FloatInexact 갈래에 없다). 병렬 검체도 올리므로 `>` 로 잰다(단조).
    #[test]
    fn k1_frame_line_real_globals_count_float_inexact_with_identical_bytes() {
        let v = inexact_frame();
        let before = abi_float_inexact_total();
        let out = frame_line(&v);
        assert_eq!(out, format!("{}\n", serde_json::to_string(&v).unwrap()));
        assert!(abi_float_inexact_total() > before, "frame_line 이 전역 float 카운터를 올리지 않았다");
        let _ = abi_drift_total(); // 접근자 실재(org.status 가 읽는다)
    }

    /// 배선 소스 핀 — `frame_line` 은 전역 카운터·게이트·시계를 `frame_line_with` 에 물리고, 어느 쪽 본문에도 `eprintln!`/`println!` 이
    /// 없다(출력은 `emit` 한 곳 — 로그 쓰기 실패가 패닉이 되지 않게 `let _ = writeln!(stderr)`). 이 배선이 소실되면 위 격리 검체는
    /// 초록인 채로 운영 진입점만 죽는다.
    #[test]
    fn k1_frame_line_wires_the_global_state_and_has_no_panicking_print() {
        let src = include_str!("main.rs");
        let start = src.find("\nfn frame_line(value: &serde_json::Value) -> String {").expect("frame_line 소실");
        let mid = start + src[start..].find("\nfn frame_line_with(").expect("frame_line_with 소실");
        let end = mid + src[mid..].find("\n}\n").expect("frame_line_with 끝");
        let (wrapper, body) = (&src[start..mid], &src[mid..end]);
        for must in ["&ABI_FLOAT_INEXACT_TOTAL", "&ABI_DRIFT_TOTAL", "&ABI_DRIFT_LOG", "std::time::Instant::now"] {
            assert!(wrapper.contains(must), "frame_line 이 {must} 를 물리지 않는다");
        }
        assert!(wrapper.contains("let _ = writeln!(std::io::stderr()"), "로그 쓰기 실패를 무시하지 않는다");
        for (name, text) in [("frame_line", wrapper), ("frame_line_with", body)] {
            assert!(!text.contains("eprintln!") && !text.contains("println!"), "{name} 에 패닉 가능한 print 가 있다");
        }
        assert_eq!(body.matches("emit(").count(), 1, "로그 출력구는 한 곳");
        assert_eq!(body.matches("abi_note(").count(), 1, "계수·로그 판정은 abi_note 한 곳");
    }
}

#[cfg(test)]
mod eprintln_guard_tests {
    //! ★(0.14.43 · R1F-IN m-1) 데몬 전역 로그 매크로 핀 — 파일 맨 위의 `eprintln!`·`eprint!` 가림 매크로는 stderr 쓰기가 실패해도(디스크 가득·닫힌 파이프) 패닉하지 않는다.
    //! 표준 매크로는 그때 패닉하고, 워치독 틱 안의 로그 한 줄이 그 틱의 나머지 검사(사망 감지·데드맨·승인 스캔)를 버린다(적대 검증 S1 m-1 실측 P5).

    /// 소스 핀 — ① 매크로 정의가 **첫 `mod` 선언보다 앞**이다(macro_rules 의 텍스트 범위 — 뒤에 선언한 모듈 전부에 적용된다) ② 쓰기 실패를 버린다(`let _ = writeln!`/`write!`) ③ cysd 소스 어디에도
    /// 표준 경로(`std::` 접두) 호출이 없다 — 경로 호출은 이 매크로를 우회해 그대로 패닉한다(바늘은 조각으로 만들어 이 파일에 그 문자열이 남지 않게 한다).
    #[test]
    fn global_eprintln_macro_is_defined_before_the_first_mod_and_nothing_bypasses_it() {
        let src = include_str!("main.rs");
        let mac = src.find("macro_rules! eprintln {").expect("eprintln 가림 매크로 소실");
        let macp = src.find("macro_rules! eprint {").expect("eprint 가림 매크로 소실");
        let first_mod = src.find("\nmod ").expect("첫 mod 선언");
        assert!(mac < first_mod && macp < first_mod, "매크로 정의가 첫 `mod` 선언보다 앞이어야 모든 모듈에 적용된다");
        // ★(R2F-DM · 성찰 2회차 A1 m-1 ⓒ) `\nmod ` 만 찾으면 `pub mod x;` · `pub(crate) mod x;` · 속성 뒤 `mod x;` 꼴로 매크로 **앞**에 더한 모듈은 첫 `mod` 가 아니라서 위 단언을 지나간다 —
        //   그 모듈 안의 `eprintln!` 는 가림 매크로가 아니라 표준 매크로로 풀려 stderr 쓰기 실패에서 패닉한다. 매크로 정의 **앞 구간**의 주석 아닌 줄에 `mod` 선언이 없음을 단언한다.
        fn declares_mod(line: &str) -> bool {
            let mut t = line.trim_start();
            if t.starts_with("//") {
                return false;
            }
            // 같은 줄의 속성 접두(`#[…]` · `#![…]`)를 걷는다.
            while t.starts_with("#[") || t.starts_with("#![") {
                match t.find(']') {
                    Some(i) => t = t[i + 1..].trim_start(),
                    None => return false,
                }
            }
            // 가시성 접두 — `pub` · `pub(crate)` · `pub(super)` · `pub(in path)`.
            if let Some(r) = t.strip_prefix("pub") {
                let r = r.trim_start();
                t = match r.strip_prefix('(') {
                    Some(inner) => match inner.find(')') {
                        Some(i) => inner[i + 1..].trim_start(),
                        None => return false,
                    },
                    None => r,
                };
            }
            t.starts_with("mod ")
        }
        // 탐지기 생존 증명(합성) — 선언 꼴은 적발하고, 주석·비슷한 낱말은 놓아준다.
        for yes in ["mod x;", "pub mod x;", "pub(crate) mod x;", "pub(super) mod x {", "pub(in crate::a) mod x;", "#[cfg(test)] mod x;", "#[path = \"a.rs\"] pub mod x;", "    mod x;"] {
            assert!(declares_mod(yes), "탐지기가 선언을 놓친다: {yes}");
        }
        for no in ["// mod x;", "//! pub mod x;", "/// pub mod x;", "let modes = 1;", "fn mod_x() {}", "mod_name!();", "use a::mod_b;", "pub fn model() {}", "pub model();", "", "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]"] {
            assert!(!declares_mod(no), "탐지기가 선언이 아닌 줄을 적발한다: {no:?}");
        }
        let before_macros = &src[..mac.min(macp)];
        for (i, l) in before_macros.lines().enumerate() {
            assert!(!declares_mod(l), "매크로 정의 앞 {}번째 줄에 `mod` 선언이 있다 — 그 모듈은 가림 매크로의 범위 밖이다: {l:?}", i + 1);
        }
        let def = &src[mac..first_mod];
        assert!(def.contains("let _ = writeln!(std::io::stderr(), $($arg)*);"), "eprintln 은 쓰기 실패를 버린다");
        assert!(def.contains("let _ = write!(std::io::stderr(), $($arg)*);"), "eprint 도 같은 꼴이다");
        let needles = [format!("{}{}", "std::", "eprintln!"), format!("{}{}", "std::", "eprint!")];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/cysd");
        let mut scanned = 0;
        for entry in std::fs::read_dir(&dir).expect("cysd 소스 디렉터리") {
            let path = entry.expect("디렉터리 항목").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("소스 읽기");
            scanned += 1;
            for n in &needles {
                // `::std::…` 접두 호출도 부분 문자열로 걸린다.
                assert!(
                    !text.contains(n.as_str()),
                    "{} 에 표준 경로 호출 `{n}` 이 있다 — 가림 매크로를 우회해 stderr 쓰기 실패에서 패닉한다",
                    path.display()
                );
            }
        }
        assert!(scanned >= 20, "cysd 소스 스캔이 공허하다({scanned}개)");
    }

    /// 자식 전용 탐침의 표식 env — 부모 검체가 같은 하네스를 다시 띄울 때만 켠다.
    const EPRINTLN_CHILD_ENV: &str = "CYS_EPRINTLN_CHILD_PROBE";

    /// 자식 전용 탐침 — 표식이 없으면(일반 전량 실행) 즉시 통과한다. 부모 검체가 stderr 를 **닫힌 파이프**로 주고 같은 하네스를 `--exact` 로 다시 띄워 이 줄을 읽는다(`v3_current_child_probe` 와 같은 기법).
    /// 측정 유효성: 맨 쓰기(`writeln!(stderr)`)가 실제로 실패해야(= EPIPE) 이 탐침이 의미가 있다 — 그 값도 함께 찍는다.
    #[test]
    fn eprintln_child_probe() {
        if std::env::var_os(EPRINTLN_CHILD_ENV).is_none() {
            return;
        }
        use std::io::Write as _;
        let raw_write_failed = writeln!(std::io::stderr(), "raw").is_err();
        let macros = std::panic::catch_unwind(|| {
            eprintln!("probe {}", 1);
            eprint!("probe {}", 2);
            eprintln!();
        });
        println!("@@EPRINT raw_write_failed={raw_write_failed} macros_ok={}", macros.is_ok());
    }

    /// 행동 핀(unix) — stderr 가 닫힌 파이프인 프로세스에서 가림 매크로(`eprintln!`·`eprint!` · 인자 없는 꼴 포함)는 패닉하지 않는다. 같은 프로세스의 맨 쓰기는 실패한다(측정 유효성).
    /// 매크로를 지우면(표준 매크로로 돌아가면) 자식이 패닉을 잡아 `macros_ok=false` 가 되어 이 검체가 적색이다.
    #[cfg(unix)]
    #[test]
    fn eprintln_macros_survive_a_broken_stderr() {
        use std::os::fd::FromRawFd as _;
        if std::env::var_os(EPRINTLN_CHILD_ENV).is_some() {
            return;
        }
        let exe = std::env::current_exe().expect("current_exe");
        let mut fds = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0, "pipe 생성");
        unsafe { libc::close(fds[0]) }; // 읽는 쪽을 닫는다 → 쓰기는 EPIPE(러스트 런타임은 SIGPIPE 를 무시한다)
        let broken = unsafe { std::os::fd::OwnedFd::from_raw_fd(fds[1]) };
        let out = std::process::Command::new(&exe)
            .args(["--exact", "eprintln_guard_tests::eprintln_child_probe", "--nocapture", "--test-threads=1"])
            .env(EPRINTLN_CHILD_ENV, "1")
            .stderr(std::process::Stdio::from(broken))
            .output()
            .expect("자식 하네스 실행");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let line = stdout
            .lines()
            .find_map(|l| l.find("@@EPRINT ").map(|i| l[i + "@@EPRINT ".len()..].trim().to_string()))
            .unwrap_or_else(|| panic!("자식 검체 줄 누락(결측은 값이 아니다) — rc={:?}\nstdout:\n{stdout}", out.status.code()));
        assert_eq!(
            line, "raw_write_failed=true macros_ok=true",
            "닫힌 파이프에서 가림 매크로가 패닉했거나(macros_ok=false) 탐침이 stderr 를 닫지 못했다(raw_write_failed=false)"
        );
        assert!(out.status.success(), "자식 하네스가 비정상 종료했다: {:?}", out.status.code());
    }
}

#[cfg(test)]
mod attach_race_tests {
    use crate::state::Daemon;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    /// ★회귀 박제 (state.rs reader thread ↔ main.rs run_attach 불변식):
    /// run_attach는 parser 락 아래에서 `out_tx.subscribe()`+화면 스냅샷을 원자적으로 뜬다
    /// (main.rs:538-542). 그 불변식이 성립하려면 reader 스레드도 `parser.process(chunk)`와
    /// `out_tx.send(chunk)`를 같은 parser 락 임계영역에 묶어야 한다. 둘이 분리되면
    /// (과거 버그) 다음 인터리빙이 같은 청크를 스냅샷·live 양쪽에 중복 배달한다:
    ///   ① reader: process(C) 후 락 해제
    ///   ② attach: 락 획득→subscribe(rx)→스냅샷(C 반영됨)→락 해제
    ///   ③ reader: out_tx.send(C) → ②의 rx가 C를 live로 수신  ⇒ C가 스냅샷+live 중복
    ///
    /// 이 테스트는 run_attach가 하는 일(락 아래 subscribe+스냅샷)을 그대로 모사하는 관측자를
    /// 실제 Surface reader 스레드와 동시에 돌려, "스냅샷 시점에 파서에 이미 반영된 마지막
    /// 청크가 그 직후 새 rx로 live 도착하는" 중복 창이 닫혔는지 다회 검증한다. 버그(분리)면
    /// 충분한 반복에서 중복이 잡히고, 수정(결합)이면 불변식이 무조건 성립해 0건이다.
    ///
    /// 핵심 신호: parser 락을 쥔 채 화면에 반영된 출력 바이트 수(=process가 본 누적 바이트)와
    /// 같은 락 구간에서 subscribe한 rx로 이후 도착하는 바이트가 겹치면(겹친 청크 존재) 중복.
    /// 마커를 청크 단위로 유일하게 만들어 "스냅샷에 보였는데 live로도 온" 마커를 직접 센다.
    #[test]
    fn process_and_send_are_atomic_under_parser_lock_no_dup_delivery() {
        // 멀티스레드 런타임 불필요 — 동기 스레드만 사용. PTY reader는 create_surface가
        // 내부에서 std::thread로 띄운다.
        let tmp = std::env::temp_dir().join(format!(
            "cys-attach-race-{}-{}.sock",
            std::process::id(),
            now_nanos()
        ));
        let daemon = Daemon::new(tmp.clone());

        // 출력 스트림: 각 라인은 유일 토큰 "MK<seq>E". reader 스레드가 끊임없이 청크
        // 경계를 만들도록 긴 루프로 연속 출력하며, 32라인마다 짧은 양보(usleep 미사용 —
        // 셸 내장만)로 reader/observer가 process↔send 경계를 다수 통과하게 한다.
        const N: usize = 6000;
        let script = format!(
            "i=0; while [ $i -lt {N} ]; do printf 'MK%dE\\n' $i; i=$((i+1)); done; sleep 3"
        );
        let surface = daemon
            .create_surface(None, Some(script), None, None, 35, 120)
            .expect("create_surface");

        // 다수 관측자 스레드: run_attach의 '락-아래 subscribe+스냅샷'을 그대로 모사하며
        // process↔send 분리 시 열리는 중복 창(스냅샷에 이미 보인 마커가 새 rx로 live 도착)을
        // 동시 다발로 두드린다. 여러 스레드가 경합해야 좁은 창에 안정적으로 착지한다.
        const OBSERVERS: usize = 6;
        let mut handles = Vec::new();
        for _ in 0..OBSERVERS {
            let surf = Arc::clone(&surface);
            handles.push(std::thread::spawn(move || {
                let mut dup_incidents: Vec<usize> = Vec::new();
                loop {
                    if surf.exited.load(Ordering::Relaxed) {
                        break;
                    }
                    // ── run_attach와 동일: parser 락 아래 subscribe + 스냅샷 ──
                    let (mut rx, snapshot_markers) = {
                        let parser = surf.parser.lock().unwrap_or_else(|e| e.into_inner());
                        let rx = surf.out_tx.subscribe();
                        let snap = parser.screen().contents();
                        (rx, parse_markers(snap.as_bytes()))
                    };
                    // 스냅샷에 마지막으로 보인(=파서에 이미 반영된) 마커. 이 마커는
                    // 결합(수정) 시 '이미 send 완료'라 새 rx로는 절대 오면 안 된다.
                    let Some(&last_in_snapshot) = snapshot_markers.iter().max() else {
                        continue;
                    };
                    // 새 rx를 잠깐 비워 live 마커를 수집 (non-blocking try_recv 폴링).
                    let mut live: Vec<usize> = Vec::new();
                    let deadline =
                        std::time::Instant::now() + std::time::Duration::from_micros(500);
                    while std::time::Instant::now() < deadline {
                        match rx.try_recv() {
                            Ok(bytes) => live.extend(parse_markers(&bytes)),
                            Err(tokio::sync::broadcast::error::TryRecvError::Empty) => {
                                std::thread::yield_now()
                            }
                            Err(_) => break,
                        }
                    }
                    // 중복 판정: 스냅샷에 보였던(≤last_in_snapshot) 마커가 live로도 도착하면
                    // 그 청크가 스냅샷·live 양쪽에 배달된 것 — run_attach 주석이 막겠다던 케이스.
                    // (수정본은 process↔send가 원자적이라 새 rx에는 항상 >last_in_snapshot만 온다.)
                    for m in &live {
                        if *m <= last_in_snapshot {
                            dup_incidents.push(*m);
                        }
                    }
                }
                dup_incidents
            }));
        }

        let mut dup_incidents: Vec<usize> = Vec::new();
        for h in handles {
            dup_incidents.extend(h.join().expect("observer thread"));
        }

        // 정리: surface 종료 유도 (자력 종료 전에 kill — 좀비 방지)
        if let Ok(mut child) = surface.child.lock() {
            let _ = child.kill();
        }
        let _ = std::fs::remove_file(&tmp);

        assert!(
            dup_incidents.is_empty(),
            "process↔send가 parser 락에서 분리되어 청크 중복 배달 발생: {} 건 (예: {:?}). \
             reader 스레드는 process(chunk)와 out_tx.send(chunk)를 같은 parser 락 \
             임계영역에 묶어야 한다.",
            dup_incidents.len(),
            &dup_incidents[..dup_incidents.len().min(8)]
        );
    }

    /// "MK<n>E" 토큰을 바이트 스트림에서 추출 (청크/스냅샷 공통 파서).
    fn parse_markers(bytes: &[u8]) -> Vec<usize> {
        let s = String::from_utf8_lossy(bytes);
        let mut out = Vec::new();
        let mut rest = s.as_ref();
        while let Some(p) = rest.find("MK") {
            rest = &rest[p + 2..];
            if let Some(e) = rest.find('E') {
                if let Ok(n) = rest[..e].parse::<usize>() {
                    out.push(n);
                }
                rest = &rest[e + 1..];
            } else {
                break;
            }
        }
        out
    }

    fn now_nanos() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod feed_wait_disconnect_tests {
    use super::{handle_connection, Stream};
    use crate::state::Daemon;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::AsyncWriteExt;

    /// ★회귀 박제 (FeedWait 대기 중 클라이언트 끊김 + pause 동결):
    /// feed.push --wait의 대기 루프(main.rs)는 ① oneshot rx(=feed.reply) ② 1초 sleep ③ read
    /// half(끊김 감지) 세 가지를 select! 한다. ③이 없으면 워커가 응답 전에 연결을 끊어도
    /// 연결 태스크와 feed_waiters 엔트리가 timeout(최대 3600초)까지 살아남고, 데몬이 pause되면
    /// remaining이 영영 감소하지 않아(if !paused) timeout 분기에 절대 도달하지 못해 resume까지
    /// 무기한 잔존한다. 끊긴 워커가 pause 전후로 반복되면 연결 태스크·oneshot 채널이 단조 누적.
    ///
    /// 이 테스트는 ① feed.push --wait를 보내 waiter를 등록시키고 ② 데몬을 pause한 뒤
    /// ③ 클라이언트를 끊어, 연결 태스크가 (a) 유한 시간 내 종료하고 (b) feed_waiters 엔트리를
    /// 정리하는지 검증한다. 버그(③ 부재)면 pause 동결로 태스크가 영영 살아 timeout이 터지고
    /// waiter도 남는다. 수정(③ 존재)이면 끊김을 감지해 즉시 정리·종료한다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn feed_wait_releases_waiter_when_client_disconnects_during_pause() {
        // ★상태 격리: state_dir = socket의 부모 디렉터리이고 거기에 feed.jsonl이 영속된다.
        // 소켓을 고유 하위 디렉터리에 두지 않으면 temp_dir/feed.jsonl을 다른 실행과 공유해
        // 직전 실행이 남긴 같은 request_id가 replay되어 'duplicate request_id'로 오염된다.
        let dir = std::env::temp_dir().join(format!(
            "cys-feedwait-disc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join("cysd.sock");
        let daemon = Daemon::new(tmp.clone());

        // 인메모리 양방향 스트림: server는 handle_connection이, client는 테스트가 보유.
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection(Arc::clone(&daemon), server, None));

        // feed.push --wait — timeout_secs는 길게 줘서 끊김이 아닌 timeout으로 빠지는 오판을 배제.
        let mut client = client;
        let req = serde_json::json!({
            "id": "1",
            "method": "feed.push",
            "params": {
                "request_id": "disc-test-1",
                "kind": "approval",
                "title": "t",
                "body": "b",
                "wait": true,
                "timeout_secs": 3600
            }
        });
        let mut line = serde_json::to_vec(&req).unwrap();
        line.push(b'\n');
        client.write_all(&line).await.unwrap();
        client.flush().await.unwrap();

        // waiter 등록 대기 (FeedWait 진입 확인).
        let registered = wait_until(Duration::from_secs(5), || {
            daemon.feed_waiters.lock().unwrap().contains_key("disc-test-1")
        })
        .await;
        assert!(registered, "feed.push --wait가 waiter를 등록하지 못함");

        // 데몬 pause — 이 상태에서 timeout 카운트다운은 동결된다.
        daemon.paused.store(true, Ordering::Relaxed);

        // 클라이언트 끊김 (워커 프로세스 kill 모사).
        drop(client);

        // 수정본: 끊김을 감지해 유한 시간 내 연결 태스크 종료 + waiter 정리.
        // 버그: pause 동결로 영영 살아 timeout이 터진다.
        let finished = tokio::time::timeout(Duration::from_secs(10), conn).await;
        assert!(
            finished.is_ok(),
            "FeedWait 대기 태스크가 클라이언트 끊김을 감지하지 못해 종료하지 않음 \
             (pause 중 remaining 동결 → timeout 분기 영구 미도달)"
        );

        let waiter_cleared = daemon
            .feed_waiters
            .lock()
            .unwrap()
            .get("disc-test-1")
            .is_none();
        assert!(
            waiter_cleared,
            "끊김 후 feed_waiters['disc-test-1'] 엔트리가 정리되지 않고 잔존"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    async fn wait_until<F: FnMut() -> bool>(limit: Duration, mut cond: F) -> bool {
        let deadline = std::time::Instant::now() + limit;
        while std::time::Instant::now() < deadline {
            if cond() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cond()
    }
}

#[cfg(test)]
mod pipe_security_tests {
    use super::PIPE_SDDL_OWNER_ONLY;

    /// ★회귀 박제 (Windows named pipe = UDS 0o600 대칭 봉인):
    /// 기본 ServerOptions::create()는 lpSecurityAttributes=NULL로 파이프를 만들어
    /// 기본 DACL(같은 머신 임의 로컬 사용자에게 read/write 허용)을 받는다 — 인증 없는
    /// 제어 채널(send_text·send_key·ledger.kill)이 권한 우회로 노출되는 비대칭.
    /// 수정본은 owner-only SDDL을 SECURITY_ATTRIBUTES로 실어 creator·SYSTEM·Administrators만
    /// 접근하게 봉인한다. 이 테스트는 그 SDDL이 (a)광역 SID를 포함하지 않고 (b)보호된 DACL이며
    /// (c)owner를 명시 허용함을 단정해, 누군가 광역 권한을 다시 끼워넣거나 D:P를 떼어내면 깨진다.
    /// (Windows arm은 이 호스트에서 컴파일/실행 불가하므로, SDDL 문자열 정합성으로 의도를 박제한다.)
    #[test]
    fn pipe_sddl_excludes_world_and_is_protected_owner_only() {
        let sddl = PIPE_SDDL_OWNER_ONLY;
        // (b) 보호된 DACL — 부모 ACL 상속을 차단해 광역 ACE가 흘러들지 않게 한다.
        assert!(
            sddl.starts_with("D:P"),
            "DACL must be protected (D:P) to block inherited world ACEs: {sddl}"
        );
        // (c) owner(creator)·SYSTEM·Administrators full-access ACE 존재.
        assert!(
            sddl.contains("(A;;FA;;;OW)"),
            "owner (OW) must have full access: {sddl}"
        );
        assert!(
            sddl.contains("(A;;FA;;;SY)") && sddl.contains("(A;;FA;;;BA)"),
            "SYSTEM (SY) and Administrators (BA) must be present: {sddl}"
        );
        // (a) 광역 SID 금지: Everyone(WD)·Authenticated Users(AU)·Anonymous(AN)·
        //     Network(NU)가 ACE로 들어오면 같은 머신/네트워크의 타 사용자가 접근 가능 → 회귀.
        for world in [";;;WD)", ";;;AU)", ";;;AN)", ";;;NU)"] {
            assert!(
                !sddl.contains(world),
                "broad SID {world} would re-open the pipe to other users: {sddl}"
            );
        }
        // deny ACE("D;")가 아닌 allow ACE("A;")만으로 구성 — 의도된 화이트리스트.
        assert!(
            !sddl.contains("(D;"),
            "owner-only seal should be an allow-list, not contain deny ACEs: {sddl}"
        );
    }

    /// ★회귀 박제 (Windows accept_loop의 connect() 오류 후 100% CPU spin 방지):
    /// 과거 Windows arm은 `loop { if server.connect().await.is_ok() { ... } }` 형태로
    /// 오류 분기가 전무했다. mio `ConnectNamedPipe`는 진짜 OS 오류를 즉시 Err로 돌려주고
    /// (정상 대기만 WouldBlock→tokio await) connecting 플래그도 즉시 해제하므로, 같은 broken
    /// 인스턴스에 sleep 없이 곧장 재시도하면 같은 Err가 무한 반복돼 tokio 워커 스레드가 영구
    /// 100% CPU를 태운다(자원 거버넌스를 표방하는 24/365 데몬에 치명적). 수정본은 오류 분기에서
    /// ①로그 ②인스턴스 재생성 ③backoff sleep로 회생한다. 그 backoff가 0이면 spin이 되살아나므로,
    /// 정책 상수가 non-zero임을 단정해 누가 다시 0/제거하면 깨지게 박제한다.
    /// (Windows arm은 이 호스트에서 컴파일/실행 불가하므로 정책 상수 정합성으로 의도를 박제한다 —
    ///  PIPE_SDDL_OWNER_ONLY 박제와 같은 방식.)
    #[test]
    fn pipe_accept_error_backoff_is_nonzero_to_prevent_cpu_spin() {
        let backoff = super::PIPE_ACCEPT_ERROR_BACKOFF;
        assert!(
            !backoff.is_zero(),
            "accept-error backoff must be non-zero, else connect() Err re-tries on the same \
             broken pipe instance with no yield → 100% CPU spin: {backoff:?}"
        );
    }

    /// ★회귀 박제 (Windows named pipe 리스너 풀 — ERROR_PIPE_BUSY 231 봉인):
    /// named pipe 엔 UDS listen backlog 가 없어 '여분 listening 인스턴스 수'가 곧 동시 접속
    /// 수용량이다. 풀이 1로 돌아가면 accept→인스턴스 재생성 사이 창에 도착한 동시 접속
    /// (멀티 노드 RPC + GUI 기동 fan-out)이 전부 os error 231("모든 파이프 인스턴스가 사용 중")
    /// 로 튕긴다 — 2026-07-10 Windows GUI "startup failed" 실사고의 서버측 근원. 누가 풀을
    /// 다시 1로 줄이면 이 테스트가 깨진다. (Windows arm 은 이 호스트에서 컴파일/실행 불가하므로
    /// 정책 상수 정합성으로 의도를 박제한다 — PIPE_ACCEPT_ERROR_BACKOFF 박제와 같은 방식.)
    #[test]
    fn pipe_listener_pool_absorbs_concurrent_connects() {
        let pool = super::PIPE_LISTENER_POOL;
        assert!(
            pool >= 2,
            "listener pool must be ≥2, else concurrent connects hit ERROR_PIPE_BUSY(231) \
             in the accept→recreate window: {pool}"
        );
    }
}

/// ★F / G-01 rev2 — unix accept 오류 분류(재시도 지연)·표본 로그 게이트·롤백 노브·루프 소스핀.
#[cfg(all(test, unix))]
mod unix_accept_error_gate_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// T1 — 백오프는 0 < b ≤ 20ms. 0 이면 Linux·listener_fatal 스핀, 크면 불필요한 지연.
    #[test]
    fn accept_error_backoff_small_nonzero() {
        assert!(UNIX_ACCEPT_ERROR_BACKOFF > Duration::ZERO);
        assert!(UNIX_ACCEPT_ERROR_BACKOFF <= Duration::from_millis(20));
    }

    /// T2 — macOS(자기 제한 OS)에서 연결을 **소비하는** errno 와 미분류 errno 는 즉시 재시도.
    #[test]
    fn macos_self_limiting_errnos_retry_immediately() {
        assert_eq!(ACCEPT_ERROR_SELF_LIMITING_OS, cfg!(target_os = "macos"));
        // EAGAIN/EWOULDBLOCK 은 tokio 가 흡수해(WouldBlock → clear_readiness) 여기 도달하지 않는다 —
        // 도달하더라도 즉시 재시도(종전 흐름)여야 한다.
        for e in [
            libc::EMFILE,
            libc::ENFILE,
            libc::ECONNABORTED,
            libc::ENOMEM,
            libc::ENOBUFS,
            libc::EINTR,
            libc::EAGAIN,
            9999,
        ] {
            assert_eq!(
                accept_error_retry_delay(Some(e), true),
                Duration::ZERO,
                "errno {e}: 재우면 backlog 배출이 1/backoff 로 묶여 ECONNREFUSED → 자동 기동 → \
                 sibling → 데드맨 회수(④) 경로가 새로 열린다"
            );
        }
    }

    /// T3 — listener 가 쓸 수 없는 상태의 errno(+ errno 없음)는 어느 OS 든 백오프.
    #[test]
    fn listener_fatal_errnos_back_off_on_every_os() {
        for self_limiting in [true, false] {
            for raw in [
                Some(libc::EBADF),
                Some(libc::ENOTSOCK),
                Some(libc::EINVAL),
                Some(libc::EOPNOTSUPP),
                None,
            ] {
                assert_eq!(
                    accept_error_retry_delay(raw, self_limiting),
                    UNIX_ACCEPT_ERROR_BACKOFF,
                    "raw={raw:?} self_limiting={self_limiting}: 쓸 수 없는 listener 는 스핀을 막아야 한다"
                );
            }
        }
    }

    /// T4 — 비macOS(자기 제한 아님)는 모든 errno 백오프(Linux EMFILE 은 연결이 큐에 남아 스핀한다).
    #[test]
    fn non_macos_all_errnos_back_off() {
        for e in [libc::EMFILE, libc::ENFILE, libc::ECONNABORTED, 9999] {
            assert_eq!(accept_error_retry_delay(Some(e), false), UNIX_ACCEPT_ERROR_BACKOFF, "errno {e}");
        }
    }

    fn err_line(streak: u64, suppressed: u64) -> Option<AcceptLogLine> {
        Some(AcceptLogLine::Error { streak, suppressed })
    }

    /// T5 — 같은 순간 1000회: 첫 줄 1개(streak 1 · 억제 0)뿐, 나머지 999 는 억제로 센다.
    #[test]
    fn log_gate_first_error_then_silent() {
        let mut g = AcceptLogGate::default();
        let t0 = Instant::now();
        let mut lines = Vec::new();
        for _ in 0..1000 {
            if let Some(l) = g.on_error(Some(libc::EMFILE), t0) {
                lines.push(l);
            }
        }
        assert_eq!(lines, vec![AcceptLogLine::Error { streak: 1, suppressed: 0 }]);
        assert_eq!(g.suppressed, 999);
    }

    /// T6 — 성공 없이 같은 errno 를 1s 간격으로 181회: t=0·60·120·180 에 4줄, 뒤 3줄은 억제 59.
    #[test]
    fn log_gate_floor_every_60s() {
        let mut g = AcceptLogGate::default();
        let t0 = Instant::now();
        let mut lines = Vec::new();
        for i in 0..=180u64 {
            if let Some(l) = g.on_error(Some(libc::EMFILE), t0 + Duration::from_secs(i)) {
                lines.push((i, l));
            }
        }
        assert_eq!(
            lines,
            vec![
                (0, AcceptLogLine::Error { streak: 1, suppressed: 0 }),
                (60, AcceptLogLine::Error { streak: 61, suppressed: 59 }),
                (120, AcceptLogLine::Error { streak: 121, suppressed: 59 }),
                (180, AcceptLogLine::Error { streak: 181, suppressed: 59 }),
            ]
        );
    }

    /// T7 — errno 변경은 notice 로 **유지**되어 1s 가 지나면 기록된다.
    #[test]
    fn log_gate_errno_change_sticky() {
        let mut g = AcceptLogGate::default();
        let t0 = Instant::now();
        let ms = |m: u64| t0 + Duration::from_millis(m);
        assert_eq!(g.on_error(Some(libc::EMFILE), ms(0)), err_line(1, 0));
        assert_eq!(g.on_error(Some(libc::ENFILE), ms(500)), None, "errno 변경이어도 1s 안은 억제");
        assert_eq!(g.on_error(Some(libc::EMFILE), ms(900)), None);
        assert_eq!(g.on_error(Some(libc::EMFILE), ms(1000)), err_line(4, 2), "notice 가 유지돼 1s 에 기록");
        assert_eq!(g.on_error(Some(libc::ENFILE), ms(30_000)), err_line(5, 0), "errno 변경 ≥1s → 즉시 기록");
    }

    /// T8 — 오류 뒤 성공 = 회복 1줄 · 오류 없는 성공 = 없음 · 0.999s 안 1000회 번갈아 = 정확히 2줄 ·
    /// 10s 100Hz 번갈아 = 상한 2·(10+1) 이하.
    #[test]
    fn log_gate_recovery_pairs_and_bound() {
        let t0 = Instant::now();
        let mut g = AcceptLogGate::default();
        assert!(!g.streak_open());
        assert_eq!(g.on_success(t0), None, "오류 없는 성공은 줄이 없다");
        assert_eq!(g.on_error(Some(libc::EMFILE), t0), err_line(1, 0));
        assert!(g.streak_open());
        assert_eq!(
            g.on_success(t0 + Duration::from_millis(250)),
            Some(AcceptLogLine::Recovered { errors: 1, elapsed: Duration::from_millis(250), suppressed: 0 })
        );
        assert!(!g.streak_open());

        let mut g = AcceptLogGate::default();
        let mut n = 0;
        for i in 0..1000u64 {
            let t = t0 + Duration::from_micros(i * 999);
            if i % 2 == 0 {
                n += g.on_error(Some(libc::EMFILE), t).is_some() as usize;
            } else {
                n += g.on_success(t).is_some() as usize;
            }
        }
        assert_eq!(n, 2, "0.999s 안 번갈아 1000회는 오류 1줄 + 회복 1줄");

        let mut g = AcceptLogGate::default();
        let mut n = 0;
        for i in 0..1000u64 {
            let t = t0 + Duration::from_millis(i * 10);
            if i % 2 == 0 {
                n += g.on_error(Some(libc::EMFILE), t).is_some() as usize;
            } else {
                n += g.on_success(t).is_some() as usize;
            }
        }
        assert!(n <= 2 * (10 + 1), "10s 100Hz 번갈아 {n} 줄 — 상한 2·(⌊W⌋+1)+⌊W/60⌋ 위반");
        assert!(n >= 2, "기록이 아예 없다 — 게이트가 진단을 지운다");
    }

    /// T9 — 기록되지 않은(announced 아님) 연속열은 회복 줄이 없고, 그 억제 건수는 다음 줄로 이월된다.
    #[test]
    fn log_gate_unannounced_streak_carries_suppressed() {
        let t0 = Instant::now();
        let ms = |m: u64| t0 + Duration::from_millis(m);
        let mut g = AcceptLogGate::default();
        assert_eq!(g.on_error(Some(libc::EMFILE), ms(0)), err_line(1, 0));
        assert!(g.on_success(ms(100)).is_some(), "announced 연속열의 회복 줄");
        assert_eq!(g.on_error(Some(libc::EMFILE), ms(200)), None, "직전 줄 1s 안 — 억제");
        assert_eq!(g.on_success(ms(300)), None, "announced 아닌 연속열은 회복 줄이 없다");
        assert_eq!(g.on_error(Some(libc::EMFILE), ms(2000)), err_line(1, 1), "억제 1건이 다음 줄로 이월");
    }

    /// T10 — u64 포화·시계 역행에서도 패닉 없음(debug 빌드 산술 검사 포함).
    #[test]
    fn log_gate_saturates_and_tolerates_clock_skew() {
        let now = Instant::now();
        let mut g = AcceptLogGate {
            streak: u64::MAX - 1,
            suppressed: u64::MAX,
            last_line: Some(now),
            ..Default::default()
        };
        for _ in 0..3 {
            let _ = g.on_error(Some(libc::EMFILE), now);
        }
        assert_eq!(g.streak, u64::MAX);
        assert_eq!(g.suppressed, u64::MAX);
        // 시계 역행: now < last_line
        let mut g = AcceptLogGate { last_line: Some(now + Duration::from_secs(5)), ..Default::default() };
        let _ = g.on_error(Some(libc::EMFILE), now);
        let _ = g.on_error(Some(libc::ENFILE), now);
        let _ = g.on_success(now);
        let mut g = AcceptLogGate { streak: 3, streak_started: Some(now + Duration::from_secs(9)), announced: true, ..Default::default() };
        assert!(matches!(g.on_success(now), Some(AcceptLogLine::Recovered { elapsed, .. }) if elapsed == Duration::ZERO));
    }

    /// T11 — 롤백 노브 진리표: '0' 계열(u64 로 0)만 종전 정책, 나머지는 게이트 켬.
    #[test]
    fn parse_accept_error_gate_truth_table() {
        for v in [None, Some("1"), Some("abc"), Some("-1"), Some("")] {
            assert!(parse_accept_error_gate(v), "{v:?} 는 게이트 켬");
        }
        for v in ["0", " 0 ", "00"] {
            assert!(!parse_accept_error_gate(Some(v)), "{v:?} 는 종전 정책");
        }
    }

    /// T13 — ★CS-1: Err arm 지연을 **실상수**(`ACCEPT_ERROR_SELF_LIMITING_OS`)로 잰다. 순수 함수 검체(T2~T4)는
    /// 인자를 주입하므로 호출부 배선이 상수 `false` 로 바뀌어도 초록이었다(리뷰 변이 MUT-A · 12/12 통과).
    /// macOS: 게이트 켬 + 소비형·미분류 errno = 즉시 재시도(0) · listener_fatal = 백오프. 비macOS: 게이트 켬 =
    /// 모든 errno 백오프. 롤백 노브(게이트 끔) = 어느 OS 든 즉시 재시도(종전 정책).
    #[test]
    fn err_arm_delay_uses_real_os_constant() {
        let consuming = [
            libc::EMFILE,
            libc::ENFILE,
            libc::ECONNABORTED,
            libc::ENOMEM,
            libc::ENOBUFS,
            libc::EINTR,
            9999,
        ];
        for e in consuming {
            let want = if cfg!(target_os = "macos") { Duration::ZERO } else { UNIX_ACCEPT_ERROR_BACKOFF };
            assert_eq!(
                accept_err_arm_delay(true, Some(e)),
                want,
                "errno {e}: macOS 에서 재우면 backlog 배출이 1/backoff 로 묶여 ECONNREFUSED → 자동 기동 → \
                 sibling → 데드맨 회수(④) 경로가 열린다"
            );
            assert_eq!(accept_err_arm_delay(false, Some(e)), Duration::ZERO, "errno {e}: 노브 끔 = 종전 즉시 재시도");
        }
        for raw in [Some(libc::EBADF), Some(libc::ENOTSOCK), Some(libc::EINVAL), Some(libc::EOPNOTSUPP), None] {
            assert_eq!(accept_err_arm_delay(true, raw), UNIX_ACCEPT_ERROR_BACKOFF, "raw={raw:?}: listener_fatal 은 백오프");
        }
    }

    /// T12 — unix accept 루프 본문 소스핀: 루프 안에 exit·panic·eprintln·unwrap·expect 가 없고
    /// 분류 지연·sleep·게이트 on_error/on_success 가 있다. 노브 판독은 루프 **앞**(1회).
    #[test]
    fn unix_accept_loop_body_pinned() {
        let src = include_str!("main.rs");
        let sig = concat!("async fn accept_loop(daemon: Arc<Daemon>, ", "socket_path: &std::path::Path) {");
        let start = src.find(sig).expect("unix accept_loop 시그니처");
        let rest = &src[start..];
        let loop_at = rest.find("\n    loop {").expect("accept 루프");
        let head = &rest[..loop_at];
        let end = rest[loop_at..].find("\n}").expect("함수 끝") + loop_at;
        let body = &rest[loop_at..end];
        assert!(
            head.contains(concat!("accept_error_gate_", "enabled()")),
            "노브 판독이 루프 앞에 없다(연결마다 읽거나 누락)"
        );
        for banned in [
            concat!("process::", "exit"),
            concat!("panic", "!("),
            concat!("eprint", "ln!("),
            concat!(".unw", "rap()"),
            concat!(".exp", "ect("),
        ] {
            assert!(!body.contains(banned), "accept 루프 안에 `{banned}` — main 태스크 패닉·종료 = 전 pane 사망");
        }
        for needed in [
            concat!("accept_err_arm_", "delay("),
            concat!("tokio::time::", "sleep("),
            concat!("on_", "error("),
            concat!("on_", "success("),
        ] {
            assert!(body.contains(needed), "accept 루프에 `{needed}` 가 없다");
        }
        // ★CS-1(리뷰 변이 MUT-A): Err arm 의 지연 결정은 **실상수를 쓰는 헬퍼 한 곳**을 거친다.
        //   종전 핀은 부분 문자열 `accept_error_retry_delay(` 의 존재만 봐서, 호출부 인자를 상수
        //   `false` 로 바꾼 변이(macOS 에서 EMFILE 마다 10ms sleep = 금지된 거동)가 초록이었다.
        let call = concat!("accept_err_arm_delay(", "gate_on, e.raw_os_error())");
        assert!(body.contains(call), "accept 루프 Err arm 이 `{call}` 를 거치지 않는다");
        assert!(
            !body.contains(concat!("accept_error_retry_", "delay(")),
            "accept 루프가 분류 함수를 직접 부른다 — 인자(자기 제한 OS 여부)가 핀 밖으로 샌다"
        );
        let helper_sig = concat!("fn accept_err_arm_", "delay(gate_on: bool, raw: Option<i32>)");
        let h_at = src.find(helper_sig).expect("Err arm 지연 헬퍼 시그니처");
        let h_end = src[h_at..].find("\n}").expect("헬퍼 끝") + h_at;
        let helper = &src[h_at..h_end];
        let wired = concat!("accept_error_retry_delay(raw, ", "ACCEPT_ERROR_SELF_LIMITING_OS)");
        assert!(helper.contains(wired), "헬퍼가 실상수 `ACCEPT_ERROR_SELF_LIMITING_OS` 로 분류하지 않는다");
    }
}

/// ★FATAL-1(0.14.42 WP-transport 리뷰) — E 가 없앤 '사실상의 입장 상한'(soft 256)의 대체 장치 2겹.
///   (b) 근본: sysinfo `multithread`(rayon 전역 풀) 제거 — 요청마다 rayon 작업이 전역 풀에 들어가
///       join 대기 중인 워커가 다른 요청의 작업을 훔쳐 같은 스택에 중첩 실행하다 2MiB 워커 스택이
///       넘쳐 데몬이 SIGABRT(전 pane 사망)했다. 호출 스레드에서 순차로 돌면 중첩 자체가 없다.
///   (a) 상한: dispatch 동시 실행을 `DISPATCH_INFLIGHT_MAX` 로 묶는다(초과분은 거절이 아니라 대기).
#[cfg(test)]
mod fatal1_admission_tests {
    use super::*;

    /// (b) 선언 핀 — Cargo.toml 이 sysinfo 기본 feature 를 끄고 multithread 를 켜지 않으며,
    /// 해석된 그래프(Cargo.lock)의 sysinfo 가 rayon 에 의존하지 않는다(다른 크레이트의 feature
    /// 통합으로 되살아나도 여기서 적색). 실패 방향: 판독 실패(항목 부재)는 계측 무효 = 적색.
    #[test]
    fn sysinfo_has_no_rayon_multithread() {
        let toml = include_str!("../../../Cargo.toml");
        let decl = toml
            .lines()
            .find(|l| l.trim_start().starts_with("sysinfo ") || l.trim_start().starts_with("sysinfo="))
            .expect("Cargo.toml 에 sysinfo 선언이 없다 — 계측 무효");
        assert!(
            decl.contains("default-features = false"),
            "sysinfo 기본 feature(= multithread 포함)가 켜져 있다: {decl}"
        );
        assert!(!decl.contains("multithread"), "sysinfo multithread 를 명시로 켰다: {decl}");
        let lock = include_str!("../../../Cargo.lock");
        let blocks: Vec<&str> = lock
            .split("[[package]]")
            .filter(|b| b.contains("\nname = \"sysinfo\"\n"))
            .collect();
        assert!(!blocks.is_empty(), "Cargo.lock 에 sysinfo 항목이 없다 — 계측 무효");
        for b in blocks {
            assert!(
                !b.contains("\"rayon\""),
                "해석된 sysinfo 가 rayon 에 의존한다(multithread 부활 — 중첩 스틸 스택 오버플로 경로): {b}"
            );
        }
    }

    /// (a) 배선 핀 — 연결 핸들러의 dispatch 는 입장 게이트를 거친다(직접 spawn_blocking 금지).
    #[test]
    fn dispatch_goes_through_admission_gate() {
        let src = include_str!("main.rs");
        let sig = concat!("async fn handle_connection_", "capped(");
        let at = src.find(sig).expect("handle_connection_capped 시그니처");
        let end = src[at..].find("\n}\n").expect("함수 끝") + at;
        let body = &src[at..end];
        assert!(
            body.contains(concat!("run_admitted(&DISPATCH_", "GATE, exempt,")),
            "dispatch 가 입장 게이트(DISPATCH_GATE)를 거치지 않는다"
        );
        assert!(
            !body.contains(concat!("spawn_blocking(move || ", "handlers::dispatch")),
            "게이트 밖 직접 spawn_blocking(dispatch) 이 남아 있다"
        );
    }

    /// (a) 값 핀 — 상한은 정상 운용을 조르지 않을 만큼 크고(≥32), 블로킹 풀(tokio 기본 512)의 절반
    /// 이하라 RPC 폭주가 풀을 포화시키지 못한다. 면제는 `system.ping` 정확 일치 하나뿐.
    #[test]
    fn admission_cap_bounds_and_exemption_truth_table() {
        assert!((32..=256).contains(&DISPATCH_INFLIGHT_MAX), "상한 {DISPATCH_INFLIGHT_MAX}");
        assert!(dispatch_admission_exempt("system.ping"));
        for m in ["surface.list", "org.status", "surface.reap", "system.ping ", "System.ping", "", "system.pingx"] {
            assert!(!dispatch_admission_exempt(m), "{m:?} 는 면제가 아니다");
        }
    }

    /// ★(R4-01) 게이트 포화 관측 판정 — 연속 포화가 문턱(30s)에 처음 닿은 틱에 경보 1회 · 계속 포화면 재경보 없음 ·
    /// 풀리면 회복 1회 · 포화가 끊기면 계수 0. 배선은 부트 경로에 1곳(소스 핀).
    #[test]
    fn dispatch_gate_watch_alerts_once_then_recovers() {
        let t = DISPATCH_GATE_WATCH_SECS;
        let (mut sat, mut alerted) = (0u64, false);
        let mut alerts = 0;
        for _ in 0..(DISPATCH_GATE_SATURATED_ALERT_SECS / t + 5) {
            let (n, a, r) = dispatch_gate_watch_step(sat, alerted, 0, t);
            sat = n;
            assert!(!r);
            if a {
                alerts += 1;
                alerted = true;
            }
        }
        assert_eq!(alerts, 1, "포화 경보는 에피소드당 1회");
        let (n, a, r) = dispatch_gate_watch_step(sat, alerted, 3, t);
        assert_eq!((n, a, r), (0, false, true), "풀리면 회복 1회 · 계수 0");
        let (n, a, _) = dispatch_gate_watch_step(0, false, 0, t);
        assert!(!a && n == t, "짧은 포화는 경보가 아니다");
        let src = include_str!("main.rs");
        let body = &src[..src.find("#[cfg(test)]").expect("테스트 앵커")];
        assert_eq!(body.matches("spawn_dispatch_gate_watch(Arc::clone(&daemon));").count(), 1, "포화 관측 태스크 배선 소실");
    }

    fn leak_gate(n: usize) -> &'static tokio::sync::Semaphore {
        Box::leak(Box::new(tokio::sync::Semaphore::new(n)))
    }

    /// (a) 거동 — 상한의 10배를 한꺼번에 넣어도 동시 실행은 상한을 넘지 않고(허가는 블로킹 작업이 끝날
    /// 때까지 쥔다), 상한까지는 실제로 병렬이며(직렬화로 조이지 않는다), 전부 완료된다(거절 0).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn admission_gate_bounds_concurrency_without_rejecting() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        const CAP: usize = 4;
        const N: usize = CAP * 10;
        let gate = leak_gate(CAP);
        let now = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut hs = Vec::new();
        for i in 0..N {
            let (now, peak) = (Arc::clone(&now), Arc::clone(&peak));
            hs.push(tokio::spawn(async move {
                run_admitted(gate, false, move || {
                    let cur = now.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(cur, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    now.fetch_sub(1, Ordering::SeqCst);
                    i
                })
                .await
            }));
        }
        let mut done = 0;
        for h in hs {
            let r = tokio::time::timeout(std::time::Duration::from_secs(30), h)
                .await
                .expect("게이트 대기가 끝나지 않는다(교착)")
                .expect("연결 태스크 패닉");
            assert!(r.is_ok(), "블로킹 작업 실패");
            done += 1;
        }
        assert_eq!(done, N, "거절·유실 없이 전부 완료");
        let p = peak.load(Ordering::SeqCst);
        assert!(p <= CAP, "동시 실행 {p} > 상한 {CAP}");
        assert!(p >= 2, "동시 실행 최대 {p} — 상한 안에서도 직렬화됐다");
        assert_eq!(gate.available_permits(), CAP, "허가 누수");
    }

    /// (a) 거동 — 허가가 모두 잡힌 동안: 면제(`system.ping`)는 즉시 돌고, 비면제는 **거절되지 않고**
    /// 기다리다 허가가 풀리면 돈다(typed busy 없음 · 우회 없음).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn saturated_gate_lets_ping_through_and_queues_others() {
        let gate = leak_gate(2);
        let held = gate.acquire_many(2).await.expect("세마포어는 닫히지 않는다");
        let pinged = tokio::time::timeout(std::time::Duration::from_secs(5), run_admitted(gate, true, || 7u8))
            .await
            .expect("포화 중 면제(ping)가 줄 뒤에 섰다");
        assert_eq!(pinged.expect("블로킹 작업"), 7);
        let queued = tokio::spawn(run_admitted(gate, false, || 8u8));
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!queued.is_finished(), "포화 중 비면제가 게이트를 우회했다");
        drop(held);
        let r = tokio::time::timeout(std::time::Duration::from_secs(5), queued)
            .await
            .expect("허가 반환 뒤에도 대기가 풀리지 않는다")
            .expect("태스크");
        assert_eq!(r.expect("블로킹 작업"), 8);
    }
}

#[cfg(test)]
mod auto_restore_tests {
    use super::{
        autorestore_retry_delay, decide_auto_restore, guard_restore_panic, loop_auto_restore_with,
        run_auto_restore_once, AutoRestore,
    };

    /// ★P0-7 회귀 잠금(D1/W5·CI 실경로 ⑧): 양 플랫폼 accept_loop 가 콜드부트 부트 공통 함수를 호출하는지 소스
    /// 수준으로 잠근다 — Windows accept_loop 에 배선이 빠져 auto-restore 가 발동조차 안 하던 P0-7 최종 결함 재발
    /// 차단. 호출 형태가 정확히 2회(unix+windows)여야 한다. (needle 은 concat! 으로 쪼개 이 테스트 자신을 세지
    /// 않게 한다 — 소스에 contiguous 리터럴이 없다.)
    #[test]
    fn post_listen_boot_wired_in_both_accept_loops() {
        let src = include_str!("main.rs");
        let needle = concat!("post_listen_boot", "(socket_path, &daemon)");
        let calls = src.matches(needle).count();
        assert_eq!(
            calls, 2,
            "콜드부트 부트 호출이 양 accept_loop(unix+windows)에 정확히 2회여야 한다(현재 {calls}회) — \
             한쪽 미배선/중복은 콜드부트 auto-restore 플랫폼 비대칭(P0-7) 재발"
        );
    }

    /// ★(0.14.45 · B1) agy 상태줄 실연 검사는 소켓 바인드 **앞**에서 돌지 않는다 — 부트 설치 앞에서 미루기 표식을 세우고,
    /// 바인드 뒤 공통 부트(post_listen_boot)가 별도 스레드로 소비한다(양 플랫폼 공통 — 한쪽 누락 불가).
    #[test]
    fn agy_statusline_probe_is_deferred_until_after_bind() {
        let src = include_str!("main.rs");
        let defer = src.find("cys::pack::defer_agy_statusline_probe();").expect("부트 설치 앞 미루기 표식 소실");
        let install = src.find("cys::pack::install(false, Some(cys::pack::PackWriteAuth::production()))").expect("부트 설치");
        assert!(defer < install, "미루기 표식은 부트 설치 호출 앞이어야 한다");
        let plb = src.find("fn post_listen_boot(").expect("post_listen_boot");
        let body = &src[plb..src[plb..].find("\n}\n").expect("fn end") + plb];
        assert!(body.contains("spawn_deferred_agy_statusline_reconcile();"), "바인드 뒤 공통 부트에 소비 배선이 없다");
        let consumer = src.find("fn spawn_deferred_agy_statusline_reconcile(").expect("소비 함수");
        let cbody = &src[consumer..src[consumer..].find("\n}\n").expect("fn end") + consumer];
        assert!(cbody.contains("std::thread::Builder::new()") && cbody.contains("run_deferred_agy_statusline_reconcile()"));
    }

    /// RED-A5660 (head 712 ruling on the guard scope): the boot auto-install asks the one A5660 guard in the boot gate's
    /// condition, before it installs. The boot install line itself stays as it was (its pin is the test above).
    #[test]
    fn boot_auto_install_asks_the_a5660_guard_first() {
        let src = include_str!("main.rs");
        let boot = src.find("\nasync fn async_main() {").expect("async_main");
        let install = src.find("cys::pack::install(false, Some(cys::pack::PackWriteAuth::production()))").expect("boot install");
        let block = &src[boot..install];
        let gate = block.rfind("if !cys::pack::pack_current_for(env!(\"CARGO_PKG_VERSION\"))").expect("boot gate");
        let guard = block.find(concat!("&& cys::pack::boot_install", "_permitted(env!(\"CARGO_PKG_VERSION\"), &socket_path)"));
        assert!(guard.is_some_and(|g| g > gate), "the boot install is not gated by cys::pack::boot_install_permitted");
        let open = block[gate..].find('{').expect("gate brace") + gate;
        assert!(guard.is_some_and(|g| g < open), "the guard must sit in the gate's condition, not inside its block");
    }

    /// ★P0-5(D3/W5·CI 28780215417): auto-restore 스레드 panic 을 삼키지 않고 포착·기록하는지 — 재현 테스트.
    /// panic 하는 body → guard 는 false 반환(전파 안 함)·phoenix-restore.log 에 PANIC 기록. 정상 body → true.
    #[test]
    fn guard_restore_panic_catches_and_logs_no_propagation() {
        let dir = std::env::temp_dir().join(format!("cys-ar-panic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("phoenix-restore.log");

        // ① panic body → 포착(프로세스 안 죽음)·false 반환·로그에 PANIC 기록.
        let ok = guard_restore_panic(&log, || panic!("boom time.rs"));
        assert!(!ok, "panic 은 false 로 포착돼야 한다(전파 금지)");
        let logged = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(
            logged.contains("AUTO-RESTORE THREAD PANIC") && logged.contains("boom time.rs"),
            "panic 이 phoenix-restore.log 에 기록돼야 한다(침묵사 금지): {logged}"
        );

        // ② 정상 body → true·body 실행됨.
        let ran = std::sync::atomic::AtomicBool::new(false);
        let ok2 = guard_restore_panic(&log, || {
            ran.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        assert!(ok2 && ran.load(std::sync::atomic::Ordering::SeqCst), "정상 body 는 true·실행");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// opt-out(CYS_NO_AUTORESTORE=1)이면 phoenix가 있어도 스폰하지 않는다.
    #[test]
    fn opted_out_never_spawns() {
        let dir = std::env::temp_dir().join(format!("cys-ar-optout-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("javis_phoenix.py"), "#!/usr/bin/env python3\n").unwrap();
        assert_eq!(
            decide_auto_restore(&dir, true, &bin, "/usr/bin:/bin", "sock:test"),
            AutoRestore::OptedOut
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★B1: 디스크 phoenix 부재여도 Ready(임베드 추출이 권위) — 과거 PhoenixMissing skip 은 폐기.
    /// args[0]=디스크 phoenix 경로(폴백 후보)로 유지된다.
    #[test]
    fn missing_disk_phoenix_still_ready_embed_authoritative() {
        let dir = std::env::temp_dir().join(format!("cys-ar-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        match decide_auto_restore(&dir, false, &dir, "/usr/bin:/bin", "sock:test") {
            AutoRestore::Ready { args, .. } => {
                // ★(R2F-DM · ⓑ) 윈도우는 `Path::join` 이 `\` 를 넣어 `…\bin\javis_phoenix.py` 로 나온다 — 구분자에 무관하게 비교한다(제품 출력은 그대로).
                assert!(args[0].replace('\\', "/").ends_with("bin/javis_phoenix.py"), "폴백 후보 경로: {}", args[0]);
                // args = [phoenix, "--socket", <sock>, "restore", "--auto"] — W6/E1 소켓 명시 전달.
                assert_eq!(args[1], "--socket");
                assert_eq!(&args[3..], &["restore".to_string(), "--auto".to_string()]);
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// phoenix 설치 시 `python3 <phoenix> restore --auto` 스폰 스펙을 낸다(--auto 필수).
    #[test]
    fn present_phoenix_builds_auto_restore_command() {
        let dir = std::env::temp_dir().join(format!("cys-ar-ready-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let ph = bin.join("javis_phoenix.py");
        std::fs::write(&ph, "#!/usr/bin/env python3\n").unwrap();
        match decide_auto_restore(&dir, false, &bin, "/usr/bin:/bin", "sock:test") {
            AutoRestore::Ready { program, args, .. } => {
                assert_eq!(program, "python3");
                assert_eq!(args[0], ph.to_string_lossy());
                // args = [phoenix, "--socket", <sock>, "restore", "--auto"] — W6/E1 소켓 명시 전달.
                assert_eq!(args[1], "--socket");
                assert_eq!(&args[3..], &["restore".to_string(), "--auto".to_string()]);
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★D4(W5): 인터프리터 해석 — 동봉 runtime python3 이 실존하면 program 은 **그 절대경로**여야 한다
    /// ("python3" 리터럴 폴백이 아니라). 순정 Windows(python3 부재)·mac CLT 미설치 소비자에서 첫 스폰 단절
    /// (P0-7·P1-9)을 절대경로로 끊는 핵심. 기존 present_phoenix_builds_auto_restore_command 는 **번들 부재
    /// 폴백**만 검증(program=="python3")했다 — 그 리터럴 단언만으로는 절대경로 해석 결함을 통과시킨다(설계 D4 지적).
    #[test]
    fn ready_prefers_bundled_python_absolute_path() {
        let dir = std::env::temp_dir().join(format!("cys-ar-bundlepy-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("javis_phoenix.py"), "#!/usr/bin/env python3\n").unwrap();
        // exe_dir(bin) 기준 동봉 runtime python 디렉터리에 python3 실행파일을 둔다(runtime_bin_dirs SOT 와 일치).
        //   mac: <exe_dir>/runtime/python/bin/python3 · win: <exe_dir>/runtime/python/python3.exe
        let (py_dir, py_name) = if cfg!(windows) {
            (bin.join("runtime").join("python"), "python3.exe")
        } else {
            (bin.join("runtime").join("python").join("bin"), "python3")
        };
        std::fs::create_dir_all(&py_dir).unwrap();
        let py_path = py_dir.join(py_name);
        std::fs::write(&py_path, "#!/bin/sh\n").unwrap();
        match decide_auto_restore(&dir, false, &bin, "/usr/bin:/bin", "sock:test") {
            AutoRestore::Ready { program, .. } => {
                assert_eq!(
                    program,
                    py_path.to_string_lossy(),
                    "동봉 python3 실존 시 program 은 절대경로여야 한다(리터럴 'python3' 아님)"
                );
                assert_ne!(program, "python3", "리터럴 폴백이면 D4 결함(절대경로 미해석)");
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★W1/B3: exe 옆에 cys 가 실존하면 PHOENIX_CYS 를 그 절대경로로 주입하고, exe_dir 가 PATH 에 없으면
    /// PATH 를 선두주입한다(GUI/데몬 최소 PATH 침묵사 근원 수리). "python3" 문자열 단언만으로는 불충분(D4).
    #[test]
    fn ready_injects_phoenix_cys_and_path_env() {
        let dir = std::env::temp_dir().join(format!("cys-ar-env-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("javis_phoenix.py"), "#!/usr/bin/env python3\n").unwrap();
        // exe_dir 에 실행가능 cys 스텁을 둔다(PHOENIX_CYS 주입 조건 = 파일 실존).
        let cys_name = if cfg!(windows) { "cys.exe" } else { "cys" };
        let cys_path = bin.join(cys_name);
        std::fs::write(&cys_path, "#!/bin/sh\n").unwrap();
        // GUI/데몬 최소 PATH 모사 — exe_dir 미포함이라 선두주입이 일어나야 한다.
        match decide_auto_restore(&dir, false, &bin, "/usr/bin:/bin:/usr/sbin:/sbin", "sock:test") {
            AutoRestore::Ready { env, .. } => {
                let cys_env = env
                    .iter()
                    .find(|(k, _)| k == "PHOENIX_CYS")
                    .map(|(_, v)| v.clone());
                assert_eq!(
                    cys_env.as_deref(),
                    Some(cys_path.to_string_lossy().as_ref()),
                    "PHOENIX_CYS 는 exe 옆 cys 절대경로여야 한다"
                );
                let path_env = env
                    .iter()
                    .find(|(k, _)| k == "PATH")
                    .map(|(_, v)| v.clone())
                    .expect("PATH 선두주입이 있어야 한다(exe_dir 미포함 PATH)");
                assert!(
                    path_env.starts_with(bin.to_string_lossy().as_ref()),
                    "PATH 는 exe_dir 선두여야 한다: {path_env}"
                );
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★W1/B3: exe 옆에 cys 가 없으면 PHOENIX_CYS 를 주입하지 않는다(존재하지 않는 경로 강제 주입으로
    /// 재차 FileNotFoundError 를 만들지 않는다 — phoenix 의 which→표준경로 폴백에 위임).
    #[test]
    fn ready_omits_phoenix_cys_when_absent() {
        let dir = std::env::temp_dir().join(format!("cys-ar-nocys-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("javis_phoenix.py"), "#!/usr/bin/env python3\n").unwrap();
        match decide_auto_restore(&dir, false, &bin, "/usr/bin:/bin", "sock:test") {
            AutoRestore::Ready { env, .. } => {
                assert!(
                    !env.iter().any(|(k, _)| k == "PHOENIX_CYS"),
                    "cys 부재 시 PHOENIX_CYS 무주입이어야 한다: {env:?}"
                );
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::{
        bundled_python3, disk_fallback_verify, extract_phoenix_embed, phoenix_embed_files,
        phoenix_self_test,
    };
    use std::cell::RefCell;
    use std::time::Duration;

    /// ★(T-0147-7 W2 부수) `CYS_PHOENIX_EXTRACT_FAIL` 은 **프로세스 전역** env 이고, 이 시임을 쓰는
    /// 테스트와 정상 추출을 검증하는 테스트가 같은 테스트 바이너리에서 **병렬로** 돈다. 종전 코드는
    /// `set_var` → 본문 → `remove_var` 였는데 그 사이 창에서 형제 테스트가 시임을 관측해
    /// `b1_extract_writes_phoenix_and_deps` 가 "injected mid-extraction failure" 로 죽었다
    /// (실측 재현 — 선재 red). 게다가 본문 assert 가 실패하면 언와인딩이 remove_var 를 건너뛰어
    /// **누출이 영구화**된다. 수리는 두 겹이다:
    ///   ① 이 락으로 시임 set/remove 윈도를 **직렬화**한다 → `--test-threads` 값과 무관하게 통과.
    ///   ② 해제를 RAII(`cys::pack::EnvGuard`)로 바꿔 패닉 언와인딩에도 복원된다.
    /// (pack.rs 의 `PACK_ENV_LOCK` 이 ENV_PACK_DIR 에 대해 쓰는 것과 같은 패턴 — 선례 재사용.)
    static EXTRACT_FAIL_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// ★codex W4 fix1: 추출 중간 실패(seam CYS_PHOENIX_EXTRACT_FAIL) 시 partial root 즉시 정리 — phoenix-embed 잔여 0.
    #[test]
    fn b1_extract_mid_failure_leaves_no_partial_root() {
        let _serial = EXTRACT_FAIL_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let sd = std::env::temp_dir().join(format!("cys-b1mf-{}", std::process::id()));
        std::fs::create_dir_all(&sd).unwrap();
        let res = {
            let _g = cys::pack::EnvGuard::set("CYS_PHOENIX_EXTRACT_FAIL", "1");
            extract_phoenix_embed(&sd)
        }; // ← 여기서 EnvGuard drop = 시임 복원(패닉 경로 포함)
        assert!(res.is_err(), "주입된 중간 실패가 Err 여야 한다");
        // phoenix-embed 하위 child dir 0(즉시 정리 — 다음 부팅 prune 의존 금지).
        let root = sd.join("phoenix-embed");
        let children = std::fs::read_dir(&root).map(|r| r.count()).unwrap_or(0);
        assert_eq!(children, 0, "중간 실패 후 partial root 잔존");
        let _ = std::fs::remove_dir_all(&sd);
    }

    /// ★codex W4 fix2: 디스크 폴백은 script-only 가 아니라 phoenix closure 전체 대조.
    /// phoenix.py 는 일치해도 형제(javis_state_snapshot.py) 부재/stale 이면 거부(어느 rel 인지 보고).
    #[test]
    fn b1_disk_fallback_full_tree_verify() {
        let pack = std::env::temp_dir().join(format!("cys-b1ft-{}", std::process::id()));
        let bin = pack.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // 전 closure 를 임베드 내용 그대로 디스크에 배치 → verified(Ok).
        for (rel, content) in phoenix_embed_files() {
            let p = pack.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, content).unwrap();
        }
        let disk_phoenix = bin.join("javis_phoenix.py");
        assert!(disk_fallback_verify(&disk_phoenix).is_ok(), "전 closure 일치 → verified");
        // 형제 stale: snapshot.py 를 변조 → 거부(rel 명시).
        std::fs::write(bin.join("javis_state_snapshot.py"), "STALE-SNAPSHOT-DRIFT").unwrap();
        let e = disk_fallback_verify(&disk_phoenix).unwrap_err();
        assert!(e.contains("javis_state_snapshot.py"), "stale 형제 rel 미보고: {e}");
        // 형제 부재: snapshot.py 삭제 → 거부(부재 명시).
        std::fs::remove_file(bin.join("javis_state_snapshot.py")).unwrap();
        let e2 = disk_fallback_verify(&disk_phoenix).unwrap_err();
        assert!(e2.contains("javis_state_snapshot.py") && e2.contains("부재"), "부재 형제 미보고: {e2}");
        let _ = std::fs::remove_dir_all(&pack);
    }

    /// ★B1①: 임베드 추출이 phoenix.py + 형제 의존(javis_state_snapshot.py)을 버전+uuid 격리 디렉터리에
    /// 임베드 내용 그대로 쓴다. temp 누수 0: 정리 후 디렉터리 소멸.
    #[test]
    fn b1_extract_writes_phoenix_and_deps() {
        // ★같은 시임(전역 env)을 만지는 형제 테스트와 직렬화 — 이 테스트는 시임이 **없는** 상태를
        //   전제하므로, 형제의 set/remove 윈도와 겹치면 결정론이 깨진다(선재 red 의 근저원인).
        //   추가로 상속된 누출(이전 실행 잔재·외부 env)도 이 스코프에서 명시 제거한다.
        let _serial = EXTRACT_FAIL_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _clean = cys::pack::EnvGuard::remove("CYS_PHOENIX_EXTRACT_FAIL");
        let sd = std::env::temp_dir().join(format!("cys-b1x-{}", std::process::id()));
        std::fs::create_dir_all(&sd).unwrap();
        let (root, script) = extract_phoenix_embed(&sd).expect("추출 성공");
        assert!(script.ends_with("bin/javis_phoenix.py"));
        assert!(script.is_file(), "phoenix.py 추출 안됨");
        let snap = root.join("bin").join("javis_state_snapshot.py");
        assert!(snap.is_file(), "형제 의존 javis_state_snapshot.py 미추출");
        // 내용 == 임베드
        let embed_phoenix = phoenix_embed_files()
            .into_iter()
            .find(|(rel, _)| *rel == "bin/javis_phoenix.py")
            .map(|(_, c)| c)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&script).unwrap(), embed_phoenix);
        // 버전+uuid 격리 경로
        assert!(root.parent().unwrap().ends_with("phoenix-embed"));
        // temp 누수 0
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!root.exists());
        let _ = std::fs::remove_dir_all(&sd);
    }

    /// ★B1③: 추출된 실 phoenix 가 --selftest 를 통과한다(python3 가용 시). self-test 게이트 실증.
    #[test]
    fn b1_self_test_passes_on_real_embed() {
        // ★플레이키 봉인(W4 감사): 이 테스트도 extract_phoenix_embed 를 호출하므로 시임이
        //   **없는** 상태를 전제한다 — 형제(b1_extract_mid_failure...)의 CYS_PHOENIX_EXTRACT_FAIL
        //   set/remove 윈도와 병렬로 겹치면 "injected mid-extraction failure" 로 죽는다.
        //   b1_extract_writes_phoenix_and_deps 와 동형으로 락 직렬화 + 상속 누출 명시 제거.
        let _serial = EXTRACT_FAIL_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _clean = cys::pack::EnvGuard::remove("CYS_PHOENIX_EXTRACT_FAIL");
        let py = match std::process::Command::new("python3").arg("--version").output() {
            Ok(o) if o.status.success() => "python3".to_string(),
            _ => {
                eprintln!("python3 미가용 — self-test 게이트 skip");
                return;
            }
        };
        let sd = std::env::temp_dir().join(format!("cys-b1st-{}", std::process::id()));
        std::fs::create_dir_all(&sd).unwrap();
        let (root, script) = extract_phoenix_embed(&sd).expect("추출 성공");
        assert!(phoenix_self_test(&py, &script), "실 임베드 self-test 실패");
        // 존재하지 않는 스크립트는 self-test 실패(정직 강등 경로)
        assert!(!phoenix_self_test(&py, &root.join("bin").join("nope.py")));
        std::fs::remove_dir_all(&root).unwrap();
        let _ = std::fs::remove_dir_all(&sd);
    }

    /// ★B1 temp 누수 0: 크래시로 남은 이전 추출 디렉터리를 부트 시 prune 한다(정리 후 phoenix-embed 비움).
    #[test]
    fn b1_prune_stale_embed_dirs() {
        use super::prune_stale_phoenix_embed;
        let sd = std::env::temp_dir().join(format!("cys-b1p-{}", std::process::id()));
        let root = sd.join("phoenix-embed");
        // 이전 실행 잔재 2개 모사(크래시로 cleanup 못한 것).
        for u in ["0.12.20-111-222", "0.12.20-333-444"] {
            std::fs::create_dir_all(root.join(u).join("bin")).unwrap();
            std::fs::write(root.join(u).join("bin").join("x.py"), "stale").unwrap();
        }
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        prune_stale_phoenix_embed(&sd);
        // prune 후 잔재 0(디렉터리 자체는 남아도 하위 비움).
        let remaining = std::fs::read_dir(&root).map(|r| r.count()).unwrap_or(0);
        assert_eq!(remaining, 0, "prune 후 잔여 추출 디렉터리 존재");
        // phoenix-embed 부재(부트 첫 회)에서도 panic 없이 무해.
        let empty = std::env::temp_dir().join(format!("cys-b1p-empty-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        prune_stale_phoenix_embed(&empty); // no-op·무패닉
        let _ = std::fs::remove_dir_all(&sd);
        let _ = std::fs::remove_dir_all(&empty);
    }


    /// ★B3: 동봉 runtime python3 가 있으면 program 은 그 절대경로(리터럴 "python3" 아님). mac 레이아웃
    /// (runtime/python/bin/python3)으로 검증 — 순정 Windows/mac CLT 미설치 첫 스폰 단절 수리의 핵심.
    #[cfg(target_os = "macos")]
    #[test]
    fn b3_bundled_python_absolute_path_preferred() {
        let dir = std::env::temp_dir().join(format!("cys-b3-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("javis_phoenix.py"), "#!/usr/bin/env python3\n").unwrap();
        // exe_dir=bin. 동봉 python: bin/runtime/python/bin/python3.
        let pybin = bin.join("runtime").join("python").join("bin");
        std::fs::create_dir_all(&pybin).unwrap();
        let py = pybin.join("python3");
        std::fs::write(&py, "#!/bin/sh\n").unwrap();
        assert_eq!(bundled_python3(&bin).as_deref(), Some(py.to_string_lossy().as_ref()));
        match decide_auto_restore(&dir, false, &bin, "/usr/bin:/bin", "sock:test") {
            AutoRestore::Ready { program, .. } => {
                assert_eq!(program, py.to_string_lossy(), "동봉 python3 절대경로여야 한다");
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★B3: 동봉 runtime 이 없으면 program 은 "python3" 리터럴(PATH 폴백).
    #[test]
    fn b3_no_bundled_python_falls_back_to_literal() {
        let dir = std::env::temp_dir().join(format!("cys-b3-nolit-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("javis_phoenix.py"), "#!/usr/bin/env python3\n").unwrap();
        assert_eq!(bundled_python3(&bin), None);
        match decide_auto_restore(&dir, false, &bin, "/usr/bin:/bin", "sock:test") {
            AutoRestore::Ready { program, .. } => assert_eq!(program, "python3"),
            other => panic!("expected Ready, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★W1(codex major): 1차 비0 → (수동 복원으로 대상 라이브) → 2차 NOOP(=0)·정확히 2회 실행·중복 스폰 0.
    /// run_auto_restore_once 대신 스크립트 러너를 주입해 sleep 0 으로 결정론 검증(60s 실 sleep 회귀 회피).
    #[test]
    fn retry_first_nonzero_then_noop_runs_twice() {
        let calls = RefCell::new(Vec::<u32>::new());
        // 1차=exit 1(비0) → 2차=exit 0(수동 복원 후 재산정 NOOP). 스폰은 각 attempt 1회씩만(중복 0).
        let scripted = |attempt: u32| -> Option<i32> {
            calls.borrow_mut().push(attempt);
            if attempt == 0 { Some(1) } else { Some(0) }
        };
        let runs = loop_auto_restore_with(scripted, Duration::from_millis(0));
        assert_eq!(runs, 2, "1차 비0→2차 실행이어야 한다(정확히 2회)");
        assert_eq!(*calls.borrow(), vec![0, 1], "attempt 0,1 각 1회 — 중복 스폰 0");
    }

    /// ★재시도 소진: 2차도 비0이면 무한 재시도 금지(정확히 2회에서 종료).
    #[test]
    fn retry_exhausts_after_one_retry() {
        let n = RefCell::new(0u32);
        let runs = loop_auto_restore_with(
            |_a| {
                *n.borrow_mut() += 1;
                Some(1)
            },
            Duration::from_millis(0),
        );
        assert_eq!(runs, 2, "비0 후 1회만 재시도 — 무한 루프 금지");
        assert_eq!(*n.borrow(), 2);
    }

    /// ★exit 5(BREAKER)·6(CORRUPT/identity)=재시도 금지 — 정확히 1회 실행.
    #[test]
    fn breaker_and_corrupt_never_retry() {
        for code in [5, 6] {
            let n = RefCell::new(0u32);
            let runs = loop_auto_restore_with(
                |_a| {
                    *n.borrow_mut() += 1;
                    Some(code)
                },
                Duration::from_millis(0),
            );
            assert_eq!(runs, 1, "exit {code} 는 재시도 금지(1회 실행)");
        }
    }

    /// ★성공(0)은 재시도 없음 — 1회 실행.
    #[test]
    fn success_runs_once() {
        let runs = loop_auto_restore_with(|_a| Some(0), Duration::from_millis(0));
        assert_eq!(runs, 1);
    }

    /// ★스폰 실패(None)도 비0 클래스 — 1회 재시도 후 소진(2회).
    #[test]
    fn spawn_failure_retries_once() {
        let runs = loop_auto_restore_with(|_a| None, Duration::from_millis(0));
        assert_eq!(runs, 2, "None(스폰 실패)도 1회 재시도 후 종료");
    }

    /// ★CYS_AUTORESTORE_RETRY_DELAY_MS override 파싱(기본 60000·override 반영).
    #[test]
    fn retry_delay_env_override() {
        // 기본값
        let _retry_env = crate::governance::ReapEnvGuard::set(&[("CYS_AUTORESTORE_RETRY_DELAY_MS", "")]);
        std::env::remove_var("CYS_AUTORESTORE_RETRY_DELAY_MS");
        assert_eq!(autorestore_retry_delay(), Duration::from_millis(60_000));
        // override — 이 테스트만 단일 스레드 실행 계약(--test-threads=1)이라 env 격리 안전.
        std::env::set_var("CYS_AUTORESTORE_RETRY_DELAY_MS", "0");
        assert_eq!(autorestore_retry_delay(), Duration::from_millis(0));
    }

    /// ★T6-L1: RestoreRootGuard 수명 계약 — 정상 스코프·panic unwind·loop 다중 attempt 모든 경로에서
    /// restore_roots 가 정확히 비워진다(등록 해제의 유일 경로가 Drop 임을 고정). guard drop 이 빠지면
    /// 복원 종료 후 잔존 자손이 authoritative 면제를 얻는 A7 취약이 재발한다.
    #[test]
    fn restore_roots_cleared_on_all_paths_l1() {
        use crate::state::{Daemon, RestoreRootGuard};
        let dir = std::env::temp_dir().join(format!(
            "cys-l1-{}-{}",
            std::process::id(),
            crate::state::now_epoch() as u64
        ));
        let _ = std::fs::create_dir_all(&dir);
        let daemon = Daemon::new(dir.join("cysd.sock"));

        // ① 정상 스코프: 등록 중 1개, 스코프 종료(drop) 후 빔.
        {
            let _g = RestoreRootGuard::new(daemon.clone(), 4242, 111);
            assert_eq!(daemon.restore_roots.lock().unwrap().len(), 1, "등록 중 1개여야");
        }
        assert!(
            daemon.restore_roots.lock().unwrap().is_empty(),
            "정상 drop 후 restore_roots 가 비지 않았다"
        );

        // ② panic unwind: catch_unwind 안에서 guard 살아있는 채 panic → Drop 이 unwind 중 해제.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = RestoreRootGuard::new(daemon.clone(), 4243, 222);
            assert_eq!(daemon.restore_roots.lock().unwrap().len(), 1);
            panic!("unwind through guard");
        }));
        assert!(
            daemon.restore_roots.lock().unwrap().is_empty(),
            "panic unwind 후 restore_roots 가 비지 않았다 (A7/L1)"
        );

        // ③ loop 다중 attempt: 각 attempt 가 자기 guard 를 등록·해제 → attempt 중 정확히 1개, 종료 후 빔.
        let d2 = daemon.clone();
        let runs = loop_auto_restore_with(
            move |attempt| {
                let _g = RestoreRootGuard::new(d2.clone(), 5000 + attempt, 333);
                assert_eq!(
                    d2.restore_roots.lock().unwrap().len(),
                    1,
                    "attempt 중 정확히 1개여야(누적 0)"
                );
                if attempt == 0 { Some(1) } else { Some(0) } // 1차 비0 → 2차 실행
            },
            Duration::from_millis(0),
        );
        assert_eq!(runs, 2, "1차 비0→2차 실행(정확히 2회)");
        assert!(
            daemon.restore_roots.lock().unwrap().is_empty(),
            "loop 종료 후 restore_roots 가 비지 않았다 (L1)"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★T6-L1(실 실행): run_auto_restore_once 가 자식을 spawn·reap(좀비 0)하고 종료 후 restore_roots 를
    /// 비우며 exit code 를 계약대로 매핑한다(status().code() 동형). sleep 자식으로 등록 창을 실재화한다.
    #[cfg(unix)]
    #[test]
    fn run_auto_restore_once_reaps_and_clears_l1() {
        use crate::state::Daemon;
        let dir = std::env::temp_dir().join(format!(
            "cys-l1run-{}-{}",
            std::process::id(),
            crate::state::now_epoch() as u64
        ));
        let _ = std::fs::create_dir_all(&dir);
        let daemon = Daemon::new(dir.join("cysd.sock"));
        let log = dir.join("phoenix-restore.log");

        // sleep 후 특정 코드 종료 — 관측 창 확보 + exit 매핑 검증. wait() 가 reap 한다.
        let code = run_auto_restore_once(
            &daemon,
            "sh",
            &["-c".to_string(), "sleep 0.2; exit 7".to_string()],
            &[],
            &log,
        );
        assert_eq!(code, Some(7), "exit code 계약 매핑이 깨졌다(status().code() 동형)");
        assert!(
            daemon.restore_roots.lock().unwrap().is_empty(),
            "run_auto_restore_once 종료 후 guard drop 으로 restore_roots 가 비어야 한다 (L1)"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod first_line_idle_tests {
    use super::{
        handle_connection_capped, parse_first_line_cap, Stream, FIRST_LINE_IDLE_MAX_SECS,
        FIRST_LINE_IDLE_SECS,
    };
    use crate::state::Daemon;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    fn temp_daemon(tag: &str) -> (std::path::PathBuf, Arc<Daemon>) {
        let dir = std::env::temp_dir().join(format!(
            "cys-u6-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let d = Daemon::new(dir.join("cysd.sock"));
        (dir, d)
    }

    /// 롤백 노브 진리표 — 순수 판정부만 시험한다(프로세스 env 무접촉).
    #[test]
    fn first_line_cap_rollback_knob() {
        assert_eq!(
            parse_first_line_cap(None),
            Some(Duration::from_secs(FIRST_LINE_IDLE_SECS))
        );
        assert_eq!(parse_first_line_cap(Some("0")), None, "0 = 상한 해제(개정 전 거동)");
        assert_eq!(parse_first_line_cap(Some(" 7 ")), Some(Duration::from_secs(7)));
        assert_eq!(
            parse_first_line_cap(Some("nope")),
            Some(Duration::from_secs(FIRST_LINE_IDLE_SECS)),
            "오타가 상한을 조용히 없애면 안 된다"
        );
        // ── ★거대값 축(2026-08-24) — 종전엔 이 축이 통째로 없었고, 그래서 뚫려 있었다 ──
        // 음수·비숫자는 이미 안전하다(parse 실패 → 기본값 · 바로 위 두 줄이 박제). 위험은
        // **거대 양수** 하나였다: 판정 결과가 그대로 `Instant::now() + cap` 이 되는데
        // std `Instant::add` 는 오버플로에서 **패닉**하므로, 그 값이 들어오면 **모든 연결
        // 핸들러 태스크가 패닉**하고 데몬은 accept 만 하는 전 RPC 불통 상태가 된다.
        assert_eq!(
            parse_first_line_cap(Some("-5")),
            Some(Duration::from_secs(FIRST_LINE_IDLE_SECS)),
            "음수는 종전대로 파싱 실패 → 기본값(이 축은 이미 안전했다)"
        );
        for giant in ["9223372036854775807", "18446744073709551615", "9300000000000000000"] {
            assert_eq!(
                parse_first_line_cap(Some(giant)),
                Some(Duration::from_secs(FIRST_LINE_IDLE_MAX_SECS)),
                "거대값 {giant} 이 클램프되지 않았다 — 연결 핸들러 전면 패닉 경로"
            );
        }
        // ★불변식 실측: 어떤 입력에서도 결과는 `Instant` 에 더할 수 있다(패닉 도달 불가).
        //   `checked_add` 가 `None` 이면 그것이 곧 프로덕션의 패닉 지점이다.
        for raw in [
            None,
            Some("0"),
            Some(" 7 "),
            Some("nope"),
            Some("-5"),
            Some("86400"),
            Some("86401"),
            Some("9223372036854775807"),
            Some("18446744073709551615"),
        ] {
            if let Some(cap) = parse_first_line_cap(raw) {
                assert!(
                    std::time::Instant::now().checked_add(cap).is_some(),
                    "raw={raw:?} → cap={cap:?} 이 Instant 오버플로를 만든다 \
                     (프로덕션의 `Instant::now() + cap` 이 패닉한다)"
                );
                assert!(
                    tokio::time::Instant::now().checked_add(cap).is_some(),
                    "raw={raw:?} → tokio Instant 오버플로(실제 사용 지점)"
                );
            }
        }
    }

    /// ★U-6(서버측) 회귀 박제: **연결만 잡고 한 줄도 보내지 않는 클라이언트**에서 연결 태스크가
    /// 유계 종료한다. 개정 전에는 `next_line_capped` 가 시간 무계라 이 태스크가 영구 잔존했다
    /// (태스크·핸들 누수. Windows 파이프 인스턴스 총 상한 255 에 대한 잔여 거리도 함께 갉는다 —
    /// 근거는 `FIRST_LINE_IDLE_SECS` 주석의 P1-4 정정문).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn silent_client_connection_is_reclaimed() {
        let (dir, daemon) = temp_daemon("silent");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            Some(Duration::from_millis(300)),
            None, // 쓰기 무진행 상한 해제 — 첫 줄 축만 시험
        ));
        // 클라이언트를 살려 둔 채(= EOF 를 주지 않는다) 아무것도 쓰지 않는다.
        let finished = tokio::time::timeout(Duration::from_secs(5), conn).await;
        assert!(
            finished.is_ok(),
            "첫 줄을 보내지 않는 연결이 회수되지 않았다(연결 태스크 영구 잔존)"
        );
        drop(client);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★계측 타당성(negation): **상한을 끄면(=개정 전 코드) 같은 연결이 회수되지 않는다.**
    /// 위 테스트의 종료가 '무언의 클라이언트라 어차피 끝나서'가 아니라 **상한이 일한 결과**임을
    /// 증명한다. 롤백 노브(`CYS_CONN_FIRST_LINE_SECS=0`)의 실효 확인이기도 하다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn silent_client_persists_without_the_cap_instrument_validity() {
        let (dir, daemon) = temp_daemon("silent-nocap");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            None, // 상한 해제 = 개정 전 거동
            None, // 쓰기 무진행 상한 해제 — 첫 줄 축만 시험
        ));
        let still_running = tokio::time::timeout(Duration::from_millis(700), conn).await;
        assert!(
            still_running.is_err(),
            "상한이 없는데도 연결이 스스로 회수됐다 — 위 회수 테스트가 상한을 시험하지 못한다"
        );
        drop(client); // EOF 로 태스크를 정리한다(테스트 누수 방지)
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★비회귀 박제(더 중요): **첫 줄을 보낸 뒤의 유휴는 끊지 않는다.**
    /// GUI(src-tauri `RPC_POOL`)는 소켓별 영속 연결을 재사용하고, 서버가 유휴 중 끊으면 다음
    /// RPC 가 `rpc_full` 의 AfterSend(재시도 금지) 분기로 떨어져 사용자에게 오류로 보인다.
    /// 상한을 '연결 유휴 전체'로 넓히면 이 테스트가 적색이 된다 — 판정 축의 경계선이다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn established_connection_survives_idle_beyond_the_cap() {
        let (dir, daemon) = temp_daemon("established");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let _conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            Some(Duration::from_millis(200)),
            None, // 쓰기 무진행 상한 해제 — 첫 줄 축만 시험
        ));
        let mut client = BufReader::new(client);
        let ping = b"{\"id\":1,\"method\":\"system.ping\",\"params\":{}}\n";

        client.get_mut().write_all(ping).await.unwrap();
        client.get_mut().flush().await.unwrap();
        let mut first = String::new();
        tokio::time::timeout(Duration::from_secs(5), client.read_line(&mut first))
            .await
            .expect("첫 응답이 오지 않았다")
            .unwrap();
        assert!(first.contains("\"ok\":true"), "첫 응답이 성공이 아니다: {first}");

        // 상한의 5배를 유휴로 보낸다 — 확립된 연결은 살아 있어야 한다.
        tokio::time::sleep(Duration::from_millis(1000)).await;

        client.get_mut().write_all(ping).await.unwrap();
        client.get_mut().flush().await.unwrap();
        let mut second = String::new();
        let got = tokio::time::timeout(Duration::from_secs(5), client.read_line(&mut second))
            .await
            .expect("두 번째 응답이 오지 않았다(유휴 끊김 = GUI 영속 풀 파괴)")
            .unwrap();
        assert!(got > 0 && second.contains("\"ok\":true"), "유휴 뒤 왕복 실패: {second}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★P1-3 회귀 박제: **개행 1바이트로 첫 줄 상한을 무장 해제할 수 없다.**
    ///
    /// 【고친 결함】 `awaiting_first_line = false;` 가 `if line.is_empty() { continue; }` **앞**에
    /// 있었다. 그래서 클라이언트가 `"\n"` 하나만 보내고 침묵하면 그 빈 줄이 '첫 요청 줄'로
    /// 계상돼 상한이 통째로 풀렸고, 연결 태스크가 **영구 잔존**했다. 요청으로 파싱조차 되지
    /// 않는 줄이 상한을 해제한다는 것이 결함의 핵심이다.
    ///
    /// 【적색 증명】 수정 전 코드에서 이 검체는 `finished` 가 `Err`(=회수 안 됨)로 적색이다 —
    /// 위 `silent_client_persists_without_the_cap_instrument_validity` 가 "상한이 없으면 회수되지
    /// 않는다"를 이미 박제하므로, 빈 줄이 상한을 없앤다는 것이 곧 이 검체의 적색이다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn blank_line_does_not_disarm_the_first_line_cap() {
        let (dir, daemon) = temp_daemon("blankline");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            Some(Duration::from_millis(300)),
            None, // 쓰기 무진행 상한 해제 — 첫 줄 축만 시험
        ));
        let mut client = client;
        // 개행 1바이트만 보내고 침묵한다(EOF 도 주지 않는다).
        client.write_all(b"\n").await.unwrap();
        client.flush().await.unwrap();
        let finished = tokio::time::timeout(Duration::from_secs(5), conn).await;
        assert!(
            finished.is_ok(),
            "빈 줄 하나로 첫 줄 상한이 풀려 연결이 영구 잔존했다(개행 1바이트 무장 해제)"
        );
        drop(client);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★P1-3 (두 번째 축): **빈 줄을 계속 흘려도** 상한을 밀어낼 수 없다.
    /// 상한이 반복마다 재장전되는 상대 상한이면 빈 줄 드립(상한보다 짧은 주기)으로 연결을
    /// 무한히 붙잡을 수 있다 — 그건 상한이 막으려던 wedge 그 자체다. 절대 데드라인
    /// (`timeout_at`)이 그 경로를 닫는다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn blank_line_drip_cannot_push_the_first_line_deadline() {
        let (dir, daemon) = temp_daemon("blankdrip");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            Some(Duration::from_millis(400)),
            None, // 쓰기 무진행 상한 해제 — 첫 줄 축만 시험
        ));
        let mut client = client;
        // 상한(400ms)보다 짧은 주기로 빈 줄을 흘린다 — 상대 상한이면 영원히 살아남는다.
        // ★드립은 관측창(3초)보다 **오래** 돌아야 한다. 드립이 먼저 끝나면 그 뒤 한 번의 상한
        //   만료로 연결이 회수돼, 상대 상한에서도 이 검체가 초록이 된다(계측 무효).
        let drip = tokio::spawn(async move {
            for _ in 0..300 {
                // 30초분
                if client.write_all(b"\n").await.is_err() {
                    break; // 서버가 회수했다 — 여기서 끝난다
                }
                let _ = client.flush().await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            client // EOF 를 주지 않기 위해 소유권을 유지한 채 반환
        });
        let finished = tokio::time::timeout(Duration::from_secs(3), conn).await;
        assert!(
            finished.is_ok(),
            "빈 줄 드립이 첫 줄 데드라인을 무한히 밀어냈다(상대 상한 부활)"
        );
        drip.abort();
        let _ = drip.await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★비회귀: 빈 줄 뒤에 **진짜 요청**이 오면 종전대로 처리되고, 그 뒤 유휴는 끊지 않는다.
    /// (P1-3 이 빈 줄을 '계상하지 않는다'로 바꿨을 뿐 '거부한다'로 바꾸지 않았음을 박제한다.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn blank_lines_before_a_real_request_are_still_tolerated() {
        let (dir, daemon) = temp_daemon("blankthenreq");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server: Stream = Box::new(server);
        let _conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            Some(Duration::from_millis(600)),
            None, // 쓰기 무진행 상한 해제 — 첫 줄 축만 시험
        ));
        let mut client = BufReader::new(client);
        let ping = b"{\"id\":1,\"method\":\"system.ping\",\"params\":{}}\n";
        client.get_mut().write_all(b"\n\n  \n").await.unwrap();
        client.get_mut().write_all(ping).await.unwrap();
        client.get_mut().flush().await.unwrap();
        let mut first = String::new();
        tokio::time::timeout(Duration::from_secs(5), client.read_line(&mut first))
            .await
            .expect("빈 줄 뒤 요청의 응답이 오지 않았다")
            .unwrap();
        assert!(first.contains("\"ok\":true"), "빈 줄 뒤 요청이 처리되지 않았다: {first}");

        // 상한의 5배 유휴 후에도 확립된 연결은 살아 있어야 한다(첫 줄 상한이 놓였다).
        tokio::time::sleep(Duration::from_millis(3000)).await;
        client.get_mut().write_all(ping).await.unwrap();
        client.get_mut().flush().await.unwrap();
        let mut second = String::new();
        let got = tokio::time::timeout(Duration::from_secs(5), client.read_line(&mut second))
            .await
            .expect("두 번째 응답이 오지 않았다 — 첫 줄 상한이 확립 연결까지 끊었다")
            .unwrap();
        assert!(got > 0 && second.contains("\"ok\":true"), "유휴 뒤 왕복 실패: {second}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ★R3-5(S09 (c) · P2-final G-03 ①) 단발 응답의 **무진행 쓰기 상한** 검체.
/// 적색(개정 전 = 쓰기 무기한): `non_reading_client_connection_is_reclaimed`(Reply::Single) ·
/// `non_reading_client_of_parse_errors_is_reclaimed`(parse_error) · `single_reply_sites_all_carry_the_write_stall`
/// (4곳 전수 소스 핀 — FeedWait·WaitFor 는 좌석·승인 대기가 있어야 거동 재현이 되므로 소스로 박제한다).
/// 비회귀: 느리지만 진행하는 소비자·스트림 면제·확립 연결 유휴(첫 줄 검체가 이미 박제).
#[cfg(test)]
mod write_stall_tests {
    use super::{
        handle_connection_capped, parse_write_stall_cap, Stream, FIRST_LINE_IDLE_SECS,
        WRITE_STALL_MAX_SECS, WRITE_STALL_MIN_SECS, WRITE_STALL_SECS,
    };
    use crate::state::Daemon;
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    const PING: &[u8] = b"{\"id\":1,\"method\":\"system.ping\",\"params\":{}}\n";

    fn temp_daemon(tag: &str) -> (std::path::PathBuf, Arc<Daemon>) {
        let dir = std::env::temp_dir().join(format!(
            "cys-r35-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let d = Daemon::new(dir.join("cysd.sock"));
        (dir, d)
    }

    /// 응답을 읽지 않는 클라이언트를 흉내 낸다 — `line` 을 서버가 막을 때까지 되풀이해 쓰고
    /// 읽기 쪽은 건드리지 않는다. 쓰기 절반은 반환해 EOF 를 주지 않는다(소유권 유지).
    fn pump_without_reading(
        wr: tokio::io::WriteHalf<tokio::io::DuplexStream>,
        line: &'static [u8],
    ) -> tokio::task::JoinHandle<tokio::io::WriteHalf<tokio::io::DuplexStream>> {
        tokio::spawn(async move {
            let mut wr = wr;
            for _ in 0..100_000 {
                if wr.write_all(line).await.is_err() {
                    break; // 서버가 닫았다
                }
            }
            wr
        })
    }

    /// 회수 뒤 상대가 본 바이트 = 완결 프레임들 + (있으면) 개행 없는 꼬리. 꼬리는 같은 응답의 접두여야
    /// 한다(상한 뒤 아무것도 덧쓰지 않는다 = 두 프레임이 한 줄로 붙지 않는다). 완결 프레임 목록을 돌려준다.
    fn frames_then_prefix_tail(all: &[u8]) -> Vec<serde_json::Value> {
        let text = String::from_utf8_lossy(all).into_owned();
        let mut parts: Vec<&str> = text.split('\n').collect();
        let tail = parts.pop().unwrap_or("");
        assert!(!parts.is_empty(), "버퍼를 채운 완결 응답이 하나도 없다 — 계측 무효");
        assert!(
            parts[0].starts_with(tail),
            "개행 없는 꼬리가 같은 응답의 접두가 아니다(상한 뒤 덧쓰기): {tail:?}"
        );
        parts
            .iter()
            .map(|l| serde_json::from_str(l).expect("완결 프레임이 JSON 이 아니다"))
            .collect()
    }

    /// 롤백 노브 진리표(순수 판정부 · env 무접촉).
    #[test]
    fn write_stall_cap_rollback_knob() {
        let dflt = Some(Duration::from_secs(WRITE_STALL_SECS));
        assert_eq!(parse_write_stall_cap(None), dflt);
        assert_eq!(parse_write_stall_cap(Some("0")), None, "0 = 해제(개정 전 무한 대기)");
        assert_eq!(parse_write_stall_cap(Some(" 17 ")), Some(Duration::from_secs(17)));
        // 하한: 양수 1~9 는 10 으로 접는다(부하 호스트에서 정상 판독자 오절단 차단). 10 은 그대로.
        for low in ["1", "5", "9", " 10 "] {
            assert_eq!(
                parse_write_stall_cap(Some(low)),
                Some(Duration::from_secs(WRITE_STALL_MIN_SECS)),
                "{low:?} → 하한"
            );
        }
        for bad in ["nope", "-5", "", " ", "1.5", "99999999999999999999999"] {
            assert_eq!(parse_write_stall_cap(Some(bad)), dflt, "{bad:?} → 기본값");
        }
        for giant in ["86401", "18446744073709551615"] {
            let got = parse_write_stall_cap(Some(giant));
            assert_eq!(got, Some(Duration::from_secs(WRITE_STALL_MAX_SECS)), "{giant} 클램프");
            // 불변식: 반환값은 Instant 에 더할 수 있다(오버플로 패닉 도달 불가).
            let _ = tokio::time::Instant::now() + got.unwrap();
        }
    }

    /// 값 핀 — 문제 연결의 해제 시한은 하나다. 무수신 연결의 해제 시각(= dispatch 완료 + 버퍼 채움 + 이 상한)이
    /// 무언 연결의 해제 시한(첫 줄 상한 60 s · S09 (c) 창)을 넘지 않도록 dispatch·채움 여유 ≥ 10 s 를 남긴다.
    /// 그리고 하한(10) ≤ 기본값 ≤ 상한. (클라이언트 무진행 상한과는 방향이 반대라 결합하지 않는다.)
    #[test]
    fn write_stall_default_leaves_release_margin() {
        const DISPATCH_FILL_MARGIN_SECS: u64 = 10;
        assert!(
            (..=FIRST_LINE_IDLE_SECS).contains(&(WRITE_STALL_SECS + DISPATCH_FILL_MARGIN_SECS)),
            "쓰기 상한 {WRITE_STALL_SECS}s + 여유 {DISPATCH_FILL_MARGIN_SECS}s > 해제 시한 {FIRST_LINE_IDLE_SECS}s"
        );
        assert!(
            (WRITE_STALL_MIN_SECS..=WRITE_STALL_MAX_SECS).contains(&WRITE_STALL_SECS),
            "기본값 {WRITE_STALL_SECS} 이 [하한, 상한] 밖"
        );
        assert!((10..=WRITE_STALL_SECS).contains(&WRITE_STALL_MIN_SECS), "하한 {WRITE_STALL_MIN_SECS}");
    }

    /// ★적색 검체(S09 (c) 축소판 · Reply::Single): 요청만 쓰고 응답을 읽지 않는 클라이언트 — 버퍼가 찬 뒤
    /// 상한 안에 연결이 회수되고, 상대는 완결 프레임들 + (있으면) 개행 없는 꼬리 뒤 EOF 를 본다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn non_reading_client_connection_is_reclaimed() {
        let (dir, daemon) = temp_daemon("noread");
        let (client, server) = tokio::io::duplex(1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            None,
            Some(Duration::from_millis(300)),
        ));
        let (mut rd, wr) = tokio::io::split(client);
        let pump = pump_without_reading(wr, PING);
        let finished = tokio::time::timeout(Duration::from_secs(10), conn).await;
        assert!(
            finished.is_ok(),
            "응답을 읽지 않는 연결이 회수되지 않았다(단발 응답 쓰기 무기한 — S09 (c))"
        );
        let mut all = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), rd.read_to_end(&mut all))
            .await
            .expect("회수 뒤 EOF 가 오지 않았다")
            .unwrap();
        for v in frames_then_prefix_tail(&all) {
            assert_eq!(v["ok"], json!(true), "완결 프레임: {v}");
        }
        pump.abort();
        let _ = pump.await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★적색 검체(parse_error 경로): 비JSON 줄만 흘리고 응답을 읽지 않는 클라이언트 — 줄마다 parse_error
    /// 응답이 나가고, 버퍼가 차면 그 쓰기도 상한 안에 연결을 회수한다(dispatch 를 거치지 않는 쓰기 자리).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn non_reading_client_of_parse_errors_is_reclaimed() {
        let (dir, daemon) = temp_daemon("noread-parse");
        let (client, server) = tokio::io::duplex(1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            None,
            Some(Duration::from_millis(300)),
        ));
        let (mut rd, wr) = tokio::io::split(client);
        let pump = pump_without_reading(wr, b"not-json\n");
        let finished = tokio::time::timeout(Duration::from_secs(10), conn).await;
        assert!(
            finished.is_ok(),
            "비JSON 줄에 대한 parse_error 응답을 읽지 않는 연결이 회수되지 않았다(parse_error 쓰기 무기한)"
        );
        let mut all = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), rd.read_to_end(&mut all))
            .await
            .expect("회수 뒤 EOF 가 오지 않았다")
            .unwrap();
        for v in frames_then_prefix_tail(&all) {
            assert_eq!(v["error"]["code"], json!("parse_error"), "완결 프레임: {v}");
        }
        pump.abort();
        let _ = pump.await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★계측 타당성(negation): 상한을 끄면(노브 0 = 개정 전) 같은 연결이 회수되지 않는다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn non_reading_client_persists_without_the_cap_instrument_validity() {
        let (dir, daemon) = temp_daemon("noread-nocap");
        let (client, server) = tokio::io::duplex(1024);
        let server: Stream = Box::new(server);
        let conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            None,
            None,
        ));
        let (_rd, wr) = tokio::io::split(client);
        let pump = pump_without_reading(wr, PING);
        let still = tokio::time::timeout(Duration::from_millis(1500), conn).await;
        assert!(still.is_err(), "상한이 없는데도 회수됐다 — 위 적색 검체가 상한을 시험하지 못한다");
        pump.abort();
        let _ = pump.await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★비회귀(핵심 안전): **느리지만 읽고 있는** 소비자는 끊지 않는다 — 상한은 총 기한이 아니라
    /// 무진행 기한이다. 한 프레임을 상한(300ms)의 수 배에 걸쳐 4바이트씩 읽어도 완결 수신되고,
    /// 연결은 다음 요청도 받는다. (총 기한으로 구현하면 적색 — 변이로 확인.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn slow_but_progressing_reader_is_not_cut() {
        let (dir, daemon) = temp_daemon("slowread");
        let cap = Duration::from_millis(300);
        let (client, server) = tokio::io::duplex(16);
        let server: Stream = Box::new(server);
        let _conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            None,
            Some(cap),
        ));
        let (mut rd, mut wr) = tokio::io::split(client);
        wr.write_all(PING).await.unwrap();
        let t0 = Instant::now();
        let mut line = Vec::new();
        let mut b = [0u8; 4];
        loop {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let n = tokio::time::timeout(Duration::from_secs(5), rd.read(&mut b))
                .await
                .expect("읽기 정체")
                .unwrap();
            assert!(n > 0, "느린 소비자가 EOF 를 받았다(진행 중 절단): {:?}", String::from_utf8_lossy(&line));
            line.extend_from_slice(&b[..n]);
            if line.ends_with(b"\n") {
                break;
            }
        }
        let took = t0.elapsed();
        assert!(took >= cap * 2, "프레임이 상한의 2배보다 빨리 끝났다({took:?}) — 계측 무효");
        let v: serde_json::Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(v["ok"], json!(true));
        // 연결은 살아 있다 — 두 번째 왕복.
        wr.write_all(PING).await.unwrap();
        let mut rd = BufReader::new(rd);
        let mut second = String::new();
        tokio::time::timeout(Duration::from_secs(5), rd.read_line(&mut second))
            .await
            .expect("두 번째 응답 없음")
            .unwrap();
        assert!(second.contains("\"ok\":true"), "두 번째 왕복 실패: {second}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 함수 본문 구간(시그니처 ~ 열 0 의 닫는 괄호) — 소스 핀 공용. `marker` 가 구간 안에 있어야 한다
    /// (경계를 잘못 잘랐으면 계측 무효로 적색 — 조용한 통과 차단).
    fn fn_body<'a>(src: &'a str, sig: &str, marker: &str) -> &'a str {
        let at = src.find(sig).unwrap_or_else(|| panic!("{sig} 시그니처 — 계측 무효"));
        let end = src[at..].find("\n}\n").expect("함수 끝") + at;
        let body = &src[at..end];
        assert!(body.contains(marker), "{sig} 구간에 {marker} 가 없다 — 함수 경계 계측 무효");
        body
    }

    /// ★배선 핀(4곳 전수): 단발 응답 쓰기(parse_error · Single · FeedWait · WaitFor)는 전부 상한을 거친다.
    /// 한 곳이라도 무기한 `write_line` 으로 되돌리면 적색(거동 검체는 parse_error·Single 두 곳만 싸게 재현된다).
    #[test]
    fn single_reply_sites_all_carry_the_write_stall() {
        let src = include_str!("main.rs");
        let body = fn_body(src, concat!("async fn handle_connection_", "capped("), "Reply::WaitFor {");
        // Parsing now constructs the error in parse_received_line; the actual bounded
        // write site is this Invalid arm. Keep all four reply sites and the unbounded-write veto.
        for arm in ["ParsedReceivedLine::Invalid(resp)", "Reply::Single(resp)", "Reply::FeedWait {", "Reply::WaitFor {"] {
            assert!(body.contains(arm), "{arm} 가 본문에 없다 — 계측 무효");
        }
        assert_eq!(
            body.matches(concat!("write_line(&mut ", "write_half")).count(),
            0,
            "단발 응답 자리에 무기한 write_line 이 남아 있다"
        );
        assert_eq!(
            body.matches(concat!("write_reply_", "line(")).count(),
            4,
            "단발 응답 쓰기 자리 4곳(parse_error·Single·FeedWait·WaitFor)이 모두 상한을 거치지 않는다"
        );
    }

    /// ★스트림 면제 소스 핀(attach 는 좌석이 있어야 거동 시험이 되므로 소스로 박제한다):
    /// `run_attach`·`run_event_stream` 본문은 단발 응답용 상한 쓰기를 쓰지 않는다. attach 를 끊으면 GUI 가
    /// 재attach 없이 `[surface exited]` 를 그린다(G-08 · src-tauri `start_surface_stream`) — 이 핀을 풀려면
    /// GUI 재attach 가 먼저다. (쓰기 상한과 무관한 timeout 은 막지 않는다 — 금지어는 하나뿐이다.)
    #[test]
    fn stream_paths_do_not_carry_the_write_stall() {
        let src = include_str!("main.rs");
        for (sig, marker) in [
            (concat!("async fn run_", "attach<"), "contents_formatted"),
            (concat!("async fn run_", "event_stream<"), "slow_consumer"),
        ] {
            let body = fn_body(src, sig, marker);
            assert!(
                !body.contains(concat!("write_reply", "_line")),
                "{sig} 본문에 write_reply_line — 스트림 면제 위반"
            );
        }
    }

    /// ★스트림 면제 핀: `events.stream` 은 무진행 상한을 받지 않는다(클라이언트 `RPC_STREAMING_METHODS`
    /// 면제와 대칭). replay 로 버퍼를 넘치게 한 뒤 상한의 수 배를 읽지 않아도 연결은 살아 있고, 다시 읽으면
    /// 온전한 프레임이 이어진다.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn event_stream_is_exempt_from_write_stall() {
        let (dir, daemon) = temp_daemon("evexempt");
        for i in 0..300 {
            daemon.bus.publish("r35.test", "test", None, json!({"i": i, "pad": "x".repeat(80)}));
        }
        let (client, server) = tokio::io::duplex(256);
        let server: Stream = Box::new(server);
        let mut conn = tokio::spawn(handle_connection_capped(
            Arc::clone(&daemon),
            server,
            None,
            None,
            Some(Duration::from_millis(200)),
        ));
        let (rd, mut wr) = tokio::io::split(client);
        wr.write_all(b"{\"id\":1,\"method\":\"events.stream\",\"params\":{\"after_seq\":0}}\n")
            .await
            .unwrap();
        let still = tokio::time::timeout(Duration::from_millis(1200), &mut conn).await;
        assert!(still.is_err(), "읽지 않는 events.stream 구독이 쓰기 상한으로 끊겼다(스트림 면제 위반)");
        let mut rd = BufReader::new(rd);
        let mut n_events = 0;
        for _ in 0..50 {
            let mut l = String::new();
            tokio::time::timeout(Duration::from_secs(5), rd.read_line(&mut l))
                .await
                .expect("재개 뒤 프레임 없음")
                .unwrap();
            let v: serde_json::Value = serde_json::from_str(l.trim()).expect("프레임 훼손");
            if v["type"] == json!("event") {
                n_events += 1;
            }
        }
        assert!(n_events > 0, "replay 이벤트가 오지 않았다 — 계측 무효");
        conn.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ═══════════════════════════════════════════════════════════════════════════════
// 업데이트 잔해(.prev*) 회수 회귀 핀 — Windows 전용 경로의 **로직**을 다른 OS 에서 박제한다.
//
// 실기기(Windows) 재현이 불가능한 축은 "매핑된 PE 이미지의 삭제 거부" 하나뿐이라, 그 축만
// remove 클로저의 반환값으로 주입하고 나머지(판정 규칙·재귀·격리 대상 선정·깊이 상한·
// 격리함 내부 재격리 금지)는 실제 파일시스템으로 검증한다.
//   근거: T4-6 FAIL(run 32976498890 · 2026-08-26 · 잔존 9개) — 재설치 순간 살아있던 홀더가
//   runtime\*.exe|dll 을 매핑 중이라 remove_file 이 전건 실패했고, 종전 코드는 그 실패를
//   무음 스킵해 잔해가 runtime 트리에 그대로 남았다.
// ═══════════════════════════════════════════════════════════════════════════════
#[cfg(test)]
mod update_leftover_sweep_tests {
    use super::{
        bound_update_trash, guard_canonical_binaries, guard_log_lines, is_family_leftover,
        is_update_leftover, leftover_log_lines, pe_extent_verdict, plan_leftover_action,
        quarantine_file_name, run_update_leftover_maintenance, sweep_update_leftovers,
        CanonicalProbe, GuardStats, LeftoverLog, LeftoverPlan, PrevCandidate, SweepStats,
        TrashBoundStats, MIN_PROMOTABLE_BYTES, TRASH_MAX_AGE_SECS, TRASH_MAX_BYTES,
        TRASH_MAX_ENTRIES, TRASH_MAX_RECLAIM_PER_BOOT, UPDATE_TRASH_DIR,
    };
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    fn workdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "cys-prevsweep-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    /// 크기·mtime 을 지정해 파일을 만든다 — 유계 3축(개수·나이·바이트)을 결정론으로 재현하기 위함.
    /// `File::set_modified`(std · 1.75+)를 쓰므로 외부 크레이트·플랫폼 분기가 필요 없다.
    fn touch_at(p: &Path, mtime_secs: u64, size: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'x'; size]).unwrap();
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(mtime_secs))
            .unwrap();
    }

    /// 테스트 기준시각 — 실기 시계와 무관하게 나이 축을 계산하기 위한 고정점(2026-08-26).
    const T0: u64 = 1_756_200_000;

    fn real_remove(p: &Path) -> bool {
        std::fs::remove_file(p).is_ok()
    }

    fn real_relocate(src: &Path, dest: &Path) -> bool {
        dest.parent()
            .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
            && std::fs::rename(src, dest).is_ok()
    }

    /// 가드 동결이 없는 종전 스윕 계약을 그대로 핀하기 위한 빈 hold(가드 도입 전과 동치).
    fn no_hold() -> HashSet<PathBuf> {
        HashSet::new()
    }

    /// 지정 크기·채움 바이트의 파일 — 가드 테스트에서 '온전한 재료'(≥64KiB)와 승격본의 정체
    /// (어느 파일이 정식이 됐는가)를 내용으로 구별하기 위함.
    fn touch_sized(p: &Path, size: u64, fill: u8) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![fill; size as usize]).unwrap();
    }

    /// ① 판정 규칙 — 설치기가 만드는 두 형식만 잔해다. 사용자 파일(`*.preview.*`)은 **불가침**.
    #[test]
    fn leftover_rule_matches_installer_forms_only() {
        // CYS_PLACE ⑤ 의 prev 3칸 체인 (nsis-hooks.nsh · 구 CYS_SWAP_IN_PLACE)
        for n in ["cysd.prev.exe", "cys.prev2.exe", "cysd.prev3.exe", "CYSD.PREV.EXE"] {
            assert!(is_update_leftover(n), "체인 잔해를 놓쳤다: {n}");
        }
        // unlock-sweep 의 <원본이름>.prev<rand> (nsis-hooks.nsh · PREINSTALL unlock-sweep.ps1)
        for n in [
            "msys-2.0.dll.prev4213",
            "bash.exe.prev0",
            "python313.dll.prev99999",
            "vcruntime140.dll.prev",
        ] {
            assert!(is_update_leftover(n), "unlock-sweep 잔해를 놓쳤다: {n}");
        }
        // 과대매칭 금지 — 종전 `contains(".prev")` 는 아래를 전부 삭제했다.
        for n in [
            "notes.preview.png",
            "release.previous.json",
            "prev.exe",
            "cysd.prev.exe.bak",
            "cys.prevX.exe", // .prev 뒤가 숫자가 아니다 — 잔해 아님(W1-5 과매칭 회귀 핀)
            "cys.new.exe",   // 배치 직전 신본 — 문법 **밖**은 의도다(가드의 명시 규칙 전담)
            "readme.md",
        ] {
            assert!(!is_update_leftover(n), "살아있는 파일을 잔해로 오판했다: {n}");
        }
    }

    /// ② 격리본의 이름은 **다시 잔해로 판정**돼야 한다 — 다음 부트가 마저 지우는 유일한 기전.
    #[test]
    fn quarantined_name_is_itself_a_leftover() {
        for n in ["msys-2.0.dll.prev4213", "cysd.prev.exe", "bash.exe.prev0"] {
            let q = quarantine_file_name(n, 1_756_200_000, 7);
            assert!(
                is_update_leftover(&q),
                "격리본이 다음 스윕에서 회수 불가 이름이 됐다: {n} → {q}"
            );
        }
    }

    /// ③ 정상 경로 — 잔해는 삭제되고 살아있는 파일은 그대로. 디렉토리는 삭제 대상이 아니다.
    #[test]
    fn sweep_removes_leftovers_and_spares_live_files() {
        let root = workdir("plain");
        touch(&root.join("cysd.prev.exe"));
        touch(&root.join("cysd.exe"));
        touch(&root.join("runtime/git/usr/bin/bash.exe"));
        touch(&root.join("runtime/git/usr/bin/msys-2.0.dll.prev4213"));
        touch(&root.join("runtime/python/notes.preview.png"));
        std::fs::create_dir_all(root.join("runtime/x.prev12")).unwrap(); // 디렉토리는 무접촉

        let mut stats = SweepStats::default();
        sweep_update_leftovers(
            &root,
            12,
            &root.join(UPDATE_TRASH_DIR),
            1,
            &no_hold(),
            &mut real_remove,
            &mut real_relocate,
            &mut stats,
        );

        assert_eq!(
            stats,
            SweepStats { removed: 2, quarantined: 0, stuck: 0, stamp_failed: 0 },
            "계수 불일치"
        );
        assert!(!root.join("cysd.prev.exe").exists());
        assert!(!root.join("runtime/git/usr/bin/msys-2.0.dll.prev4213").exists());
        assert!(root.join("cysd.exe").exists(), "살아있는 바이너리를 지웠다");
        assert!(root.join("runtime/git/usr/bin/bash.exe").exists(), "살아있는 바이너리를 지웠다");
        assert!(root.join("runtime/python/notes.preview.png").exists(), "사용자 파일을 지웠다");
        assert!(root.join("runtime/x.prev12").is_dir(), "디렉토리를 건드렸다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ④ ★T4-6 회귀의 본체 — 삭제가 전건 실패(=홀더 생존)해도 **runtime 트리는 비어야 한다**.
    ///    종전 구현은 여기서 무음 스킵했고, 그 결과가 `잔존 9개` FAIL 이었다.
    #[test]
    fn sweep_quarantines_when_delete_fails_so_runtime_tree_is_empty() {
        let root = workdir("locked");
        let trash = root.join(UPDATE_TRASH_DIR);
        touch(&root.join("cysd.prev.exe"));
        touch(&root.join("runtime/git/usr/bin/bash.exe.prev777"));
        touch(&root.join("runtime/python/python313.dll.prev12"));

        let mut stats = SweepStats::default();
        let mut never_removes = |_: &Path| false; // 매핑된 이미지 = 삭제 거부
        sweep_update_leftovers(
            &root,
            12,
            &trash,
            1_756_200_000,
            &no_hold(),
            &mut never_removes,
            &mut real_relocate,
            &mut stats,
        );

        assert_eq!(stats, SweepStats { removed: 0, quarantined: 3, stuck: 0, stamp_failed: 0 });
        // T4-6 이 세는 바로 그 값 = runtime\ 재귀 잔해 수. 격리 후에는 0 이어야 한다.
        let rt_left = walk(&root.join("runtime"))
            .into_iter()
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(is_update_leftover)
            })
            .count();
        assert_eq!(rt_left, 0, "runtime 트리에 잔해가 남았다(T4-6 FAIL 재현)");
        assert!(!root.join("cysd.prev.exe").exists(), "루트 체인 잔해가 남았다");
        assert_eq!(walk(&trash).len(), 3, "격리함에 3건이 모여야 한다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑤ 스윕은 격리함 서브트리를 **통째로 건너뛴다** — 재격리(무한 이동)도, 삭제 시도도 없다.
    ///    소유자를 하나로 못박는 핀: 격리함 안의 회수·유계·등급은 `bound_update_trash` 전담이고,
    ///    그래야 `SweepStats::stuck` 이 "살아있는 트리의 봉쇄 실패" 하나만 뜻하게 된다.
    #[test]
    fn sweep_never_touches_trash_subtree() {
        let root = workdir("trash");
        let trash = root.join(UPDATE_TRASH_DIR);
        let held = trash.join("msys-2.0.dll.prev4213.prev1756200000000");
        touch(&held);
        touch(&trash.join("nested/deep.prev7")); // 격리함 하위 디렉토리도 재귀 금지

        let mut stats = SweepStats::default();
        let mut remove_must_not_run = |p: &Path| panic!("격리함 안의 파일을 삭제하려 했다: {p:?}");
        let mut relocate_must_not_run = |_: &Path, _: &Path| {
            panic!("격리함 안의 파일을 다시 격리하려 했다");
        };
        sweep_update_leftovers(
            &root,
            12,
            &trash,
            1,
            &no_hold(),
            &mut remove_must_not_run,
            &mut relocate_must_not_run,
            &mut stats,
        );
        assert_eq!(stats, SweepStats::default(), "격리함이 스윕 계수에 섞였다");
        assert!(held.exists(), "격리함 파일이 사라졌다");
        assert!(trash.join("nested/deep.prev7").exists(), "격리함 하위로 재귀했다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑥ 깊이 상한 — 상한 밖 서브트리는 이번 부트에서 손대지 않는다(종전 계약 보존).
    #[test]
    fn sweep_respects_depth_cap() {
        let root = workdir("depth");
        touch(&root.join("a/b/deep.prev1"));

        let mut stats = SweepStats::default();
        sweep_update_leftovers(
            &root,
            2, // root(1) → a(2) 까지만 — b 는 못 본다
            &root.join(UPDATE_TRASH_DIR),
            1,
            &no_hold(),
            &mut real_remove,
            &mut real_relocate,
            &mut stats,
        );
        assert_eq!(stats, SweepStats::default(), "깊이 상한을 넘어 순회했다");
        assert!(root.join("a/b/deep.prev1").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    // ── 격리함 유계·경고 등급 핀 ────────────────────────────────────────────────
    // 마감 ①(경고 등급)·②(유계)의 계약을 박제한다. 등급 판정의 정의처는 `over_bound()` 하나이므로
    // 임계 3축은 순수 함수로 진리표를 박고, 파일시스템 축(회수·정렬·예산·무접촉)은 실제 디렉토리로 건다.

    /// ⑦ **등급의 정의처** — 격리함에 남은 것은 평시엔 경고가 아니다(조치 불요 = ⚠ 금지).
    ///    승격은 세 축(개수·바이트·나이) 중 하나가 깨졌을 때만. 상한 **경계값**까지 조용해야 한다.
    #[test]
    fn trash_bound_predicate_escalates_only_past_a_threshold() {
        let quiet = |remaining: usize, bytes: u64, aged: usize| TrashBoundStats {
            reclaimed: 0,
            remaining,
            remaining_bytes: bytes,
            aged_stuck: aged,
            deferred: 0,
        };
        // 평시: T4-6 이 실제로 본 9개 대기 — 봉쇄 성공 후의 설계된 상태다.
        assert!(!quiet(9, 9 * 4 * 1024 * 1024, 0).over_bound(), "정상 대기를 경고로 올렸다");
        // 경계: 상한 '도달'은 아직 조용, '초과'부터 시끄럽다(off-by-one 고정).
        assert!(!quiet(TRASH_MAX_ENTRIES, 0, 0).over_bound(), "개수 상한 경계에서 조기 발화했다");
        assert!(quiet(TRASH_MAX_ENTRIES + 1, 0, 0).over_bound(), "개수 상한 초과를 삼켰다");
        assert!(!quiet(1, TRASH_MAX_BYTES, 0).over_bound(), "바이트 상한 경계에서 조기 발화했다");
        assert!(quiet(1, TRASH_MAX_BYTES + 1, 0).over_bound(), "바이트 상한 초과를 삼켰다");
        // 나이 축은 개수·바이트가 아무리 작아도 단독으로 승격시킨다(홀더 문제가 아닌 다른 원인 신호).
        assert!(quiet(1, 1, 1).over_bound(), "나이 초과 미회수를 삼켰다");
        assert!(!TrashBoundStats::default().over_bound(), "빈 격리함이 경고를 냈다");
    }

    /// ⑧ 평시 경로(파일시스템) — 홀더 생존으로 전건 회수 실패해도, 상한 아래면 승격하지 않는다.
    ///    T5 가 실제로 낸 `stuck=9` 가 바로 이 상태였다(경고가 아니라 대기).
    #[test]
    fn trash_pending_under_bound_is_not_a_warning() {
        let trash = workdir("bound-quiet");
        for i in 0..9 {
            touch_at(&trash.join(format!("msys-2.0.dll.prev{i}")), T0 - 60, 1024);
        }
        let mut stats = TrashBoundStats::default();
        let mut never_removes = |_: &Path| false;
        bound_update_trash(&trash, T0, &mut never_removes, &mut stats);

        assert_eq!(stats.remaining, 9, "잔존 계수가 실제 점유와 다르다");
        assert_eq!(stats.remaining_bytes, 9 * 1024, "바이트 계수가 실제 점유와 다르다");
        assert_eq!(stats.aged_stuck, 0);
        assert!(!stats.over_bound(), "평시 대기에 ⚠ 를 달았다(오탐 배너 재발)");
        let _ = std::fs::remove_dir_all(&trash);
    }

    /// ⑨ 나이 축 — 상한을 넘긴 미회수분은 단독으로 승격한다. 경계 바로 아래는 조용.
    #[test]
    fn trash_aged_stuck_escalates_at_the_age_threshold() {
        let trash = workdir("bound-age");
        let old = T0 - TRASH_MAX_AGE_SECS - 1;
        touch_at(&trash.join("python313.dll.prev1"), old, 8);
        touch_at(&trash.join("bash.exe.prev2"), T0 - TRASH_MAX_AGE_SECS, 8); // 경계 = 아직 아님

        let mut stats = TrashBoundStats::default();
        let mut never_removes = |_: &Path| false;
        bound_update_trash(&trash, T0, &mut never_removes, &mut stats);

        assert_eq!(stats.remaining, 2);
        assert_eq!(stats.aged_stuck, 1, "나이 경계 판정이 어긋났다(초과분만 1건이어야 한다)");
        assert!(stats.over_bound(), "나이 초과 미회수가 조용히 넘어갔다");
        let _ = std::fs::remove_dir_all(&trash);
    }

    /// ⑩ 회수 — 홀더가 죽은 것만 지워지고, 남은 것은 계수·바이트에 **그대로** 남는다.
    ///    (삭제 실패분을 계산에서 빼면 무한 성장이 은폐된다 — 이 장치가 막는 실패.)
    #[test]
    fn trash_reclaims_dead_holders_and_still_counts_the_survivors() {
        let trash = workdir("bound-reclaim");
        touch_at(&trash.join("a.dll.prev1"), T0 - 10, 100); // 홀더 사망 → 회수
        touch_at(&trash.join("b.dll.prev2"), T0 - 10, 200); // 홀더 생존 → 잔존
        touch_at(&trash.join("c.dll.prev3"), T0 - 10, 400); // 홀더 사망 → 회수

        let mut stats = TrashBoundStats::default();
        let mut selective = |p: &Path| {
            let held = p.file_name().and_then(|n| n.to_str()) == Some("b.dll.prev2");
            !held && std::fs::remove_file(p).is_ok()
        };
        bound_update_trash(&trash, T0, &mut selective, &mut stats);

        assert_eq!(stats.reclaimed, 2);
        assert_eq!(stats.remaining, 1);
        assert_eq!(stats.remaining_bytes, 200, "잔존 바이트가 생존자만 세지 않았다");
        assert!(!trash.join("a.dll.prev1").exists());
        assert!(trash.join("b.dll.prev2").exists(), "잠긴 격리본을 지운 척했다");
        assert!(!trash.join("c.dll.prev3").exists());
        let _ = std::fs::remove_dir_all(&trash);
    }

    /// ⑪ 정렬 — 처리는 **가장 오래된 것부터**다. 회수 예산이 모자랄 때 오래된 쪽이 먼저 비워지는
    ///    성질이 여기에 걸린다(예산이 없으면 정렬은 관측 불가한 내부 사정이 된다).
    #[test]
    fn trash_processes_oldest_first() {
        let trash = workdir("bound-order");
        // 생성 순서를 나이 순서와 **반대로** 둔다 — read_dir 순서에 기대는 구현이면 여기서 깨진다.
        touch_at(&trash.join("newest.dll.prev3"), T0 - 10, 8);
        touch_at(&trash.join("oldest.dll.prev1"), T0 - 3000, 8);
        touch_at(&trash.join("middle.dll.prev2"), T0 - 300, 8);

        let mut seen: Vec<String> = Vec::new();
        let mut record = |p: &Path| {
            seen.push(p.file_name().unwrap().to_string_lossy().into_owned());
            false
        };
        let mut stats = TrashBoundStats::default();
        bound_update_trash(&trash, T0, &mut record, &mut stats);

        assert_eq!(
            seen,
            vec!["oldest.dll.prev1", "middle.dll.prev2", "newest.dll.prev3"],
            "오래된 것부터 돌지 않았다"
        );
        let _ = std::fs::remove_dir_all(&trash);
    }

    /// ⑫ 예산 — 한 부트의 회수 시도는 상한이 있고, 그 예산은 **오래된 것부터** 쓴다.
    ///    ★예산 밖으로 밀린 항목도 `remaining`/`remaining_bytes` 에 **반드시** 포함된다
    ///    (안 세면 격리함이 조용히 무한히 자란다 — 은폐 금지).
    #[test]
    fn trash_reclaim_budget_defers_newest_but_never_hides_them() {
        let trash = workdir("bound-budget");
        let over = 5usize;
        let total = TRASH_MAX_RECLAIM_PER_BOOT + over;
        for i in 0..total {
            // i 가 클수록 새 파일. 이름은 정렬 tie-break 이 아니라 mtime 으로 갈리게 한다.
            touch_at(&trash.join(format!("img{i:05}.dll.prev1")), T0 - (total - i) as u64, 4);
        }
        let mut attempts = 0usize;
        let mut newest_touched = false;
        let mut record = |p: &Path| {
            attempts += 1;
            let n = p.file_name().unwrap().to_string_lossy().into_owned();
            if n == format!("img{:05}.dll.prev1", total - 1) {
                newest_touched = true;
            }
            false
        };
        let mut stats = TrashBoundStats::default();
        bound_update_trash(&trash, T0, &mut record, &mut stats);

        assert_eq!(attempts, TRASH_MAX_RECLAIM_PER_BOOT, "부트 예산을 넘겨 시도했다");
        assert!(!newest_touched, "예산을 새 파일부터 썼다(오래된 것부터가 아니다)");
        assert_eq!(stats.deferred, over);
        assert_eq!(stats.remaining, total, "예산 밖 항목이 잔존 계수에서 빠졌다(무한 성장 은폐)");
        assert_eq!(stats.remaining_bytes, (total * 4) as u64);
        assert!(stats.over_bound(), "상한을 한참 넘겼는데 조용했다");
        let _ = std::fs::remove_dir_all(&trash);
    }

    /// ⑬ ★음성 대조(오너 앵커 ④) — 유계 장치는 **격리함 안의, 우리가 붙인 이름**만 만진다.
    ///    남의 파일·디렉토리·심볼릭링크·격리함 밖은 어떤 경로로도 삭제되지 않는다.
    #[test]
    fn trash_bound_never_reaches_outside_its_own_names() {
        let root = workdir("bound-safety");
        let trash = root.join(UPDATE_TRASH_DIR);
        // 격리함 **안**: 우리 이름 1건(회수 대상) + 남의 파일 2건 + 디렉토리 1건
        touch_at(&trash.join("ours.dll.prev1"), T0 - 10, 8);
        touch_at(&trash.join("notes.preview.png"), T0 - 10, 8);
        touch_at(&trash.join("README.txt"), T0 - 10, 8);
        std::fs::create_dir_all(trash.join("subdir.prev9")).unwrap();
        // 격리함 **밖**: 잔해 이름이어도 bound 는 읽지도 않는다(스윕의 관할이다).
        touch_at(&root.join("outside.dll.prev1"), T0 - 10, 8);
        touch_at(&root.join("runtime/live.exe"), T0 - 10, 8);
        // 심볼릭링크: 링크 너머의 살아있는 파일로 삭제가 새는 경로 차단.
        #[cfg(unix)]
        {
            let victim = root.join("runtime/live.exe");
            std::os::unix::fs::symlink(&victim, trash.join("link.dll.prev2")).unwrap();
        }

        let mut stats = TrashBoundStats::default();
        let mut real = |p: &Path| std::fs::remove_file(p).is_ok();
        bound_update_trash(&trash, T0, &mut real, &mut stats);

        assert_eq!(stats.reclaimed, 1, "우리 격리본 1건만 회수돼야 한다");
        assert!(!trash.join("ours.dll.prev1").exists());
        for keep in [
            trash.join("notes.preview.png"),
            trash.join("README.txt"),
            root.join("outside.dll.prev1"),
            root.join("runtime/live.exe"),
        ] {
            assert!(keep.exists(), "만지면 안 되는 파일을 지웠다: {keep:?}");
        }
        assert!(trash.join("subdir.prev9").is_dir(), "격리함 안 디렉토리를 지웠다");
        #[cfg(unix)]
        {
            assert!(
                trash.join("link.dll.prev2").symlink_metadata().is_ok(),
                "심볼릭링크를 삭제 대상으로 삼았다"
            );
            assert!(root.join("runtime/live.exe").exists(), "링크 너머로 삭제가 샜다");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑬-b 격리함 **자신**이 심볼릭링크면 회수를 통째로 포기한다 — 삭제가 링크 너머 남의 트리로
    ///      새는 경로 차단. 못 지우고 남는 것은 다음 부트가 재시도하지만, 잘못 지운 것은 못 되돌린다.
    #[cfg(unix)]
    #[test]
    fn trash_that_is_a_symlink_is_refused_outright() {
        let root = workdir("bound-symlink-trash");
        let victim_dir = root.join("someone-elses");
        touch_at(&victim_dir.join("their.dll.prev1"), T0 - 10, 8);
        let trash = root.join(UPDATE_TRASH_DIR);
        std::os::unix::fs::symlink(&victim_dir, &trash).unwrap();

        let mut stats = TrashBoundStats::default();
        let mut must_not_run = |p: &Path| panic!("링크 너머 파일을 삭제하려 했다: {p:?}");
        bound_update_trash(&trash, T0, &mut must_not_run, &mut stats);

        assert_eq!(stats, TrashBoundStats::default(), "링크 격리함을 처리했다");
        assert!(victim_dir.join("their.dll.prev1").exists(), "링크 너머로 삭제가 샜다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑭ 부트 파이프라인 전체(스윕 → 유계) — main() 의 호출 순서를 그대로 재현한 통합 핀.
    ///    홀더 전건 생존 시: 설치 트리 잔해 0(봉쇄 성공·`stuck=0`) + 격리함 대기 + **조용**.
    #[test]
    fn boot_pipeline_quarantines_then_bounds_and_stays_quiet_when_healthy() {
        let root = workdir("bound-pipeline");
        let trash = root.join(UPDATE_TRASH_DIR);
        touch(&root.join("cysd.prev.exe"));
        touch(&root.join("cysd.exe")); // 정식 존재 — W1 가드가 가족 잔해를 스윕에 되돌리는 상태
        touch(&root.join("runtime/git/usr/bin/msys-2.0.dll.prev4213"));
        touch(&root.join("runtime/python/notes.preview.png")); // 사용자 파일 — 불가침
        touch(&root.join("runtime/git/usr/bin/bash.exe")); // 살아있는 바이너리 — 불가침

        let mut sweep = SweepStats::default();
        let mut never_removes = |_: &Path| false; // 홀더 전건 생존
        sweep_update_leftovers(
            &root,
            12,
            &trash,
            T0,
            &no_hold(),
            &mut never_removes,
            &mut real_relocate,
            &mut sweep,
        );
        let mut bound = TrashBoundStats::default();
        bound_update_trash(&trash, T0, &mut never_removes, &mut bound);

        assert_eq!(
            sweep,
            SweepStats { removed: 0, quarantined: 2, stuck: 0, stamp_failed: 0 },
            "봉쇄가 깨졌다"
        );
        assert_eq!(bound.remaining, 2, "격리본이 유계 계수에 잡히지 않았다");
        assert!(!bound.over_bound(), "건강한 상태에서 ⚠ 가 울렸다");
        let live_left = walk(&root)
            .into_iter()
            .filter(|p| !p.starts_with(&trash))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(is_update_leftover)
            })
            .count();
        assert_eq!(live_left, 0, "살아있는 설치 트리에 잔해가 남았다");
        assert!(root.join("runtime/python/notes.preview.png").exists());
        assert!(root.join("runtime/git/usr/bin/bash.exe").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑮ ★마감 ① 의 본체 — **부팅마다 울리던 ⚠ 가 평시엔 사라진다.**
    ///    T5 가 낸 그 상태(`stuck=9`)를 새 구조로 옮겨 재현: 9건은 격리함 안에서 대기 중이고,
    ///    사용자가 할 수 있는 조치가 없으므로 loud 는 0줄이어야 한다. 장수 홀더를 가진 실사용자가
    ///    부팅마다 보던 경고가 바로 이 줄이었다(오탐 배너 클래스 — 반복되면 신호가치가 죽는다).
    #[test]
    fn healthy_pending_trash_emits_no_warning_only_one_info_line() {
        let trash = PathBuf::from("C:\\Program Files\\cys\\.cys-update-trash");
        let sweep = SweepStats { removed: 0, quarantined: 9, stuck: 0, stamp_failed: 0 };
        let bound = TrashBoundStats {
            reclaimed: 0,
            remaining: 9,
            remaining_bytes: 9 * 4 * 1024 * 1024,
            aged_stuck: 0,
            deferred: 0,
        };
        let lines = leftover_log_lines(&sweep, &bound, &trash);
        assert_eq!(lines.len(), 1, "평시에 줄이 늘었다: {lines:?}");
        assert_eq!(lines[0].0, LeftoverLog::Info, "정상 대기를 ⚠ 로 올렸다");
        assert!(!lines[0].1.contains('⚠'), "info 줄에 경고 기호가 섞였다");
        assert!(lines[0].1.contains("pending=9"), "점유가 로그에서 사라졌다: {}", lines[0].1);

        // 완전히 조용한 부트(할 일 없음)는 **한 줄도** 내지 않는다.
        assert!(
            leftover_log_lines(&SweepStats::default(), &TrashBoundStats::default(), &trash)
                .is_empty(),
            "아무 일도 없는 부트가 로그를 냈다"
        );

        // 체류시계를 못 심은 경우도 **info 로만** 남는다 — 그 항목은 나이 축에서 '신선'으로
        // 접히므로 사용자가 할 조치가 없다(경고는 조치 가능할 때만 울린다).
        let unstamped = SweepStats { removed: 0, quarantined: 2, stuck: 0, stamp_failed: 2 };
        let pending = TrashBoundStats {
            reclaimed: 0,
            remaining: 2,
            remaining_bytes: 8,
            aged_stuck: 0,
            deferred: 0,
        };
        let lines = leftover_log_lines(&unstamped, &pending, &trash);
        assert!(
            lines.iter().all(|(l, _)| *l == LeftoverLog::Info),
            "스탬프 실패를 ⚠ 로 올렸다: {lines:?}"
        );
        assert!(
            lines.iter().any(|(_, s)| s.contains("격리 시각 기록 실패 2건")),
            "스탬프 실패를 통째로 삼켰다: {lines:?}"
        );
    }

    /// ⑯ 승격 경로 — 봉쇄 실패(살아있는 트리 잔존)와 유계 이탈은 **각각** loud 를 낸다.
    #[test]
    fn broken_containment_and_broken_bound_each_go_loud() {
        let trash = PathBuf::from("/tmp/.cys-update-trash");
        // 봉쇄 실패: 삭제도 격리도 실패 → 잔해가 살아있는 설치 트리에 남았다.
        let lines = leftover_log_lines(
            &SweepStats { removed: 0, quarantined: 0, stuck: 3, stamp_failed: 0 },
            &TrashBoundStats::default(),
            &trash,
        );
        assert_eq!(lines.iter().filter(|(l, _)| *l == LeftoverLog::Loud).count(), 1);
        assert!(lines.iter().any(|(_, s)| s.contains("회수 불가")));

        // 유계 이탈: 격리는 됐지만 상한을 넘었다 → 대기로는 설명되지 않는다.
        let over = TrashBoundStats {
            reclaimed: 0,
            remaining: TRASH_MAX_ENTRIES + 1,
            remaining_bytes: 1024,
            aged_stuck: 2,
            deferred: 0,
        };
        let lines = leftover_log_lines(&SweepStats::default(), &over, &trash);
        let loud: Vec<_> = lines.iter().filter(|(l, _)| *l == LeftoverLog::Loud).collect();
        assert_eq!(loud.len(), 1, "유계 이탈 고지는 1회 loud 여야 한다: {lines:?}");
        assert!(loud[0].1.contains("유계 이탈"), "{}", loud[0].1);
        assert!(loud[0].1.contains(&TRASH_MAX_ENTRIES.to_string()), "상한값이 안 보인다");
    }

    /// ⑰ ★부트 진입점 전체를 실제 파일시스템으로 돌린다 — `main()` 의 `cfg(windows)` 블록이
    ///    호출하는 바로 그 함수다. 종전에는 이 경로 전체가 타 OS 에서 **컴파일조차 되지 않아**
    ///    어느 CI 레인에서도 타입체크되지 않았다(Windows CI 는 `--bin cysd` 를 돌리지 않는다).
    ///    2 부트 수렴까지 건다: 부트1 이 회수·정리하고, 부트2 는 할 일이 없어 **한 줄도 내지 않는다**.
    #[test]
    fn maintenance_entrypoint_runs_end_to_end_and_converges_to_silence() {
        let root = workdir("maintenance");
        let trash = root.join(UPDATE_TRASH_DIR);
        touch(&root.join("cysd.prev.exe"));
        touch(&root.join("runtime/git/usr/bin/msys-2.0.dll.prev4213"));
        touch(&root.join("runtime/python/notes.preview.png")); // 사용자 파일 — 불가침
        // 살아있는 바이너리 — 불가침. ≥64KiB 로 만든다: 정식은 이제 존재가 아니라 **동작본**
        // (MIN_PROMOTABLE_BYTES)으로 판정한다 — 1바이트 정식은 '건강'이 아니라 절단 잔해다(G⑨~G⑫).
        touch_sized(&root.join("cysd.exe"), MIN_PROMOTABLE_BYTES, b'C');
        touch_at(&trash.join("old.dll.prev1"), T0 - 10, 32); // 지난 부트의 격리본(홀더 사망)

        // ── 부트 1 ──
        let lines = run_update_leftover_maintenance(&root, T0);
        assert!(
            lines.iter().all(|(l, _)| *l == LeftoverLog::Info),
            "건강한 부트에서 ⚠ 가 울렸다: {lines:?}"
        );
        assert_eq!(lines.len(), 1, "info 는 1줄이어야 한다: {lines:?}");
        assert!(lines[0].1.contains("removed=2"), "{}", lines[0].1);
        assert!(lines[0].1.contains("reclaimed=1"), "{}", lines[0].1);
        assert!(lines[0].1.contains("pending=0"), "{}", lines[0].1);
        assert!(!trash.exists(), "빈 격리함이 흔적으로 남았다");
        assert!(root.join("cysd.exe").exists(), "살아있는 바이너리를 지웠다");
        assert!(root.join("runtime/python/notes.preview.png").exists(), "사용자 파일을 지웠다");

        // ── 부트 2: 수렴 — 할 일이 없으면 로그도 없다(부팅마다의 소음 0) ──
        assert!(
            run_update_leftover_maintenance(&root, T0 + 1).is_empty(),
            "수렴 후에도 부트가 로그를 냈다"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑱ ★나이 축 **입력**의 회귀 핀 — **sweep 이 방금 격리한 항목은 `aged_stuck` 이 아니다.**
    ///
    ///    격리는 `fs::rename` 이라 원본 mtime 이 보존되는데, 격리 대상의 대종인 runtime PE 이미지는
    ///    업스트림 아카이브(PortableGit·Python embeddable 등)에서 풀려 **수개월 전 mtime** 을 갖는다.
    ///    나이 축이 그 값을 읽으면 격리되는 순간 이미 14일 상한을 넘겨 있어 **업데이트 직후 첫
    ///    부팅부터** ⚠ 가 뜬다 — 이 수리가 없애려던 오탐 배너 클래스 그 자체다
    ///    (CI 실측: 격리함 체류는 ~7분인데 aged 8건).
    ///
    ///    기존 핀 ⑨(`trash_aged_stuck_escalates_at_the_age_threshold`)는 mtime 을 **합성 주입**해
    ///    술어만 보므로 이 사각(입력이 틀린 경우)을 못 잡는다 — 그래서 그 핀을 유지한 채 **추가**한다.
    #[test]
    fn freshly_quarantined_item_is_not_aged_even_when_its_content_is_ancient() {
        let root = workdir("stamp-residency");
        let trash = root.join(UPDATE_TRASH_DIR);
        let ancient = T0 - 200 * 24 * 60 * 60; // 업스트림 아카이브가 준 mtime(수개월 전)
        touch_at(&root.join("runtime/git/usr/bin/msys-2.0.dll.prev4213"), ancient, 64);
        touch_at(&root.join("cysd.prev.exe"), ancient, 64);

        let mut sweep = SweepStats::default();
        let mut never_removes = |_: &Path| false; // 홀더 생존 = 삭제 거부 → 격리로 완결
        sweep_update_leftovers(
            &root,
            12,
            &trash,
            T0,
            &no_hold(),
            &mut never_removes,
            &mut real_relocate,
            &mut sweep,
        );
        assert_eq!(sweep.quarantined, 2, "격리가 안 됐다 — 이 핀의 전제가 깨졌다");
        assert_eq!(sweep.stamp_failed, 0, "격리 시각을 심지 못했다(체류시계 미기록)");

        // 같은 부트의 유계 패스 — 체류시간 0초다.
        let mut bound = TrashBoundStats::default();
        bound_update_trash(&trash, T0, &mut never_removes, &mut bound);
        assert_eq!(bound.remaining, 2);
        assert_eq!(bound.aged_stuck, 0, "방금 격리한 항목을 나이초과로 판정했다(오탐 배너 재발)");
        assert!(!bound.over_bound(), "업데이트 직후 첫 부팅에 ⚠ 가 울렸다");

        // ★대조 — 나이 축을 **죽인 게 아니라 입력을 고친 것**임을 같은 핀에서 못박는다.
        //   체류가 실제로 상한을 넘기면 그때는 승격한다(⑨ 의 술어가 여전히 살아있다).
        let mut later = TrashBoundStats::default();
        bound_update_trash(
            &trash,
            T0 + TRASH_MAX_AGE_SECS + 1,
            &mut never_removes,
            &mut later,
        );
        assert_eq!(later.aged_stuck, 2, "체류가 상한을 넘겼는데 조용했다(나이 축이 죽었다)");
        assert!(later.over_bound(), "나이 초과 미회수가 승격되지 않았다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑲ ★실패 방향 규율 — 체류시계를 **쓸 수 없는** 항목은 나이 축에서 '신선'으로 접힌다.
    ///    스탬프 실패가 조기 경고를 유발하는 방향은 금지다(경고는 조치 가능할 때만 울린다).
    ///    늦게 우는 것은 안전하고, 일찍 우는 것은 오탐 배너 클래스의 재발이다.
    #[cfg(unix)]
    #[test]
    fn unstampable_item_folds_to_fresh_instead_of_warning_early() {
        use std::os::unix::fs::PermissionsExt;
        let trash = workdir("bound-unstampable");
        let p = trash.join("python313.dll.prev1");
        touch_at(&p, T0 - TRASH_MAX_AGE_SECS - 1, 8); // 남의 시각(=스탬프가 실패했을 때 남는 값)
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o444)).unwrap();
        if std::fs::File::options().write(true).open(&p).is_ok() {
            // root 로 도는 러너에서는 '쓸 수 없는 파일'을 만들 수 없다 — 이 축은 재현 불가.
            let _ = std::fs::remove_dir_all(&trash);
            return;
        }

        let mut stats = TrashBoundStats::default();
        let mut never_removes = |_: &Path| false;
        bound_update_trash(&trash, T0, &mut never_removes, &mut stats);

        assert_eq!(stats.remaining, 1, "잔존 계수에서 빠졌다(성장 은폐)");
        assert_eq!(stats.aged_stuck, 0, "스탬프를 못 쓰는 항목을 나이초과로 올렸다(조기 경고)");
        assert!(!stats.over_bound(), "조치할 수 없는 항목에 ⚠ 를 달았다");
        let _ = std::fs::remove_dir_all(&trash);
    }

    // ── W1 부팅 잔해 회수 가드 핀 — "정식 부재 시 잔해는 복구 재료다"(T3 사고 계열 차단) ──

    /// G① 스펙 W1-1 — 정식 부재 + prev 1개: **삭제 0건**, prev 가 rename 으로 정식에 승격된다.
    ///    종전 스윕은 여기서 유일한 동작본을 지웠다(CLI 영구 소실) — 이 가드의 존재 이유.
    #[test]
    fn guard_promotes_lone_prev_instead_of_deleting_it() {
        let root = workdir("guard-lone-prev");
        touch_sized(&root.join("cys.prev.exe"), MIN_PROMOTABLE_BYTES, b'P');

        let lines = run_update_leftover_maintenance(&root, T0);

        let canonical = root.join("cys.exe");
        assert!(canonical.exists(), "정식이 재건되지 않았다");
        assert_eq!(
            std::fs::metadata(&canonical).unwrap().len(),
            MIN_PROMOTABLE_BYTES,
            "승격본이 prev 의 내용이 아니다"
        );
        assert!(!root.join("cys.prev.exe").exists(), "승격은 rename 이어야 한다(원본 잔류)");
        assert!(!root.join(UPDATE_TRASH_DIR).exists(), "복구 재료가 격리함으로 갔다");
        assert_eq!(lines.len(), 1, "복구 1건 = loud 1줄이어야 한다: {lines:?}");
        assert!(
            lines[0].0 == LeftoverLog::Loud
                && lines[0].1.contains("부팅 복구")
                && lines[0].1.contains("cys.exe"),
            "복구가 유음으로 기록되지 않았다: {lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G② 스펙 W1-2 — 정식 부재 + `.new`(≥64KiB) + prev 2개: `.new` 가 1순위로 승격되고,
    ///    잔여 prev 는 **승격 성공 뒤** 종전 규칙(스윕)으로 정리된다.
    #[test]
    fn guard_prefers_new_binary_then_sweeps_the_prevs() {
        let root = workdir("guard-new-first");
        touch_sized(&root.join("cysd.new.exe"), MIN_PROMOTABLE_BYTES + 7, b'N');
        touch_at(&root.join("cysd.prev.exe"), T0 - 10, MIN_PROMOTABLE_BYTES as usize);
        touch_at(&root.join("cysd.prev2.exe"), T0 - 20, MIN_PROMOTABLE_BYTES as usize);

        let lines = run_update_leftover_maintenance(&root, T0);

        assert_eq!(
            std::fs::metadata(root.join("cysd.exe")).unwrap().len(),
            MIN_PROMOTABLE_BYTES + 7,
            "승격본이 .new 가 아니다(우선순위 위반)"
        );
        assert!(!root.join("cysd.new.exe").exists(), ".new 가 rename 되지 않고 남았다");
        assert!(
            !root.join("cysd.prev.exe").exists() && !root.join("cysd.prev2.exe").exists(),
            "승격 후 잔여 prev 가 정리되지 않았다"
        );
        assert!(
            lines
                .iter()
                .any(|(l, s)| *l == LeftoverLog::Loud && s.contains("부팅 복구")),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|(_, s)| s.contains("removed=2")),
            "잔여 prev 정리가 계수되지 않았다: {lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G③ 스펙 W1-3 — 정식 존재 + prev 3개 + `.new`: 종전과 동일하게 정리되고, 문법 밖의
    ///    `.new` 는 "정식이 존재할 때만 삭제"라는 명시 규칙으로 함께 지워진다. ⚠ 는 없다.
    #[test]
    fn guard_with_canonical_present_sweeps_prevs_and_deletes_new() {
        let root = workdir("guard-canonical-ok");
        touch_sized(&root.join("cys.exe"), MIN_PROMOTABLE_BYTES, b'C');
        touch(&root.join("cys.prev.exe"));
        touch(&root.join("cys.prev2.exe"));
        touch(&root.join("cys.exe.prev4213")); // unlock-sweep 형식도 같은 가족
        touch(&root.join("cys.new.exe"));

        let lines = run_update_leftover_maintenance(&root, T0);

        assert!(root.join("cys.exe").exists(), "정식을 건드렸다");
        for gone in ["cys.prev.exe", "cys.prev2.exe", "cys.exe.prev4213", "cys.new.exe"] {
            assert!(!root.join(gone).exists(), "{gone} 이 정리되지 않았다");
        }
        assert!(
            lines.iter().all(|(l, _)| *l == LeftoverLog::Info),
            "정상 정리에 ⚠ 가 울렸다: {lines:?}"
        );
        assert!(lines.iter().any(|(_, s)| s.contains("removed=3")), "{lines:?}");
        assert!(
            lines.iter().any(|(_, s)| s.contains(".new 신본 1건 삭제")),
            ".new 처분이 침묵했다: {lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G④ 스펙 W1-4 — 정식 부재 + **승격 가능한** 재료 전무(전부 미달 크기): 무행동 + 경고.
    ///    잘린 재료를 승격하면 다음 부팅이 "정식 존재"로 오판해 남은 재료를 지운다 — 그 전이를
    ///    여기서 끊는다. 대조: 가족 파일이 **하나도 없는** 바이너리(개발 트리의 cys-app 등)는
    ///    지킬 것이 없으므로 조용하다(정식 부재 ≠ 무조건 경고 — 매 부팅 우는 배너 금지).
    #[test]
    fn guard_holds_everything_loudly_when_no_usable_material_exists() {
        let root = workdir("guard-hold");
        touch(&root.join("cys.prev.exe")); // 1바이트 = 승격 부적격
        touch_sized(&root.join("cys.new.exe"), 4, b'T'); // 잘린 신본 = 승격 부적격

        let lines = run_update_leftover_maintenance(&root, T0);

        assert!(root.join("cys.prev.exe").exists(), "동결해야 할 복구 재료를 지웠다");
        assert!(root.join("cys.new.exe").exists(), "정식 부재인데 .new 를 지웠다");
        assert!(!root.join("cys.exe").exists(), "미달 재료를 승격했다");
        assert!(!root.join(UPDATE_TRASH_DIR).exists(), "복구 재료가 격리함으로 갔다");
        let loud: Vec<_> = lines.iter().filter(|(l, _)| *l == LeftoverLog::Loud).collect();
        assert_eq!(loud.len(), 1, "무행동 동결은 정확히 1회 loud 여야 한다: {lines:?}");
        assert!(
            loud[0].1.contains("복구 재료 전무") && loud[0].1.contains("cys.exe"),
            "{}",
            loud[0].1
        );
        // 가족이 통째로 없는 cysd·cys-app 은 침묵해야 한다(개발 트리가 매 부팅 울면 안 된다).
        assert!(
            !lines.iter().any(|(_, s)| s.contains("cys-app") || s.contains("cysd.exe")),
            "{lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G⑤ 판정 순수함수 진리표 — 우선순위(정식 > `.new` ≥64KiB > 최신 prev)·문턱·동률 결정론.
    #[test]
    fn plan_leftover_action_priority_thresholds_and_determinism() {
        let pc = |name: &str, mtime: u64, size: u64| PrevCandidate {
            name: name.into(),
            mtime,
            size,
        };
        let big = MIN_PROMOTABLE_BYTES;
        // 정식 **동작본**(≥64KiB) 존재 → 스윕 위임. `.new` 는 존재할 때만(크기 무관) 삭제 지시.
        assert_eq!(
            plan_leftover_action(Some(big), CanonicalProbe::Working, None, &[]),
            LeftoverPlan::SweepAll { delete_new: false }
        );
        assert_eq!(
            plan_leftover_action(Some(big + 9), CanonicalProbe::Working, Some(3), &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::SweepAll { delete_new: true }
        );
        // 정식 부재: 온전한 `.new` 가 prev 보다 우선한다(경계 64KiB 정확히 = 승격 가능).
        assert_eq!(
            plan_leftover_action(None, CanonicalProbe::Working, Some(big), &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::PromoteNew { replace_canonical: false }
        );
        // ★R1 라운드1 핀 — **절단 정식**(존재하되 <64KiB · truncate-write 중 사망)은 '존재'가
        //   아니다. 존재로 읽으면 SweepAll 이 마지막 동작본(.prev·stale-good .new)을 지운다.
        //   판정은 승격 + 자리 비우기 지시(replace_canonical)다.
        assert_eq!(
            plan_leftover_action(Some(0), CanonicalProbe::Working, Some(big), &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::PromoteNew { replace_canonical: true }
        );
        assert_eq!(
            plan_leftover_action(Some(big - 1), CanonicalProbe::Working, None, &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::PromotePrev {
                source: "cys.prev.exe".into(),
                delete_new: false,
                replace_canonical: true
            }
        );
        // 절단 정식 + 승격 가능 재료 전무 → Hold(절단 정식도 지우지 않는다 — 수동 복구 단서).
        assert_eq!(plan_leftover_action(Some(3), CanonicalProbe::Working, None, &[]), LeftoverPlan::Hold);
        // `.new` 미달(잘림) → 최신 mtime 의 prev 폴백 + 미달 신본은 승격 성공 후 처분 지시.
        assert_eq!(
            plan_leftover_action(
                None,
                CanonicalProbe::Working,
                Some(big - 1),
                &[pc("cys.prev.exe", 5, big), pc("cys.prev2.exe", 9, big)]
            ),
            LeftoverPlan::PromotePrev {
                source: "cys.prev2.exe".into(),
                delete_new: true,
                replace_canonical: false
            }
        );
        // prev 중 미달 크기는 최신이어도 건너뛴다 — 잘린 본 승격은 다음 부팅의 "정식 존재" 오판
        // → 남은 진짜 재료 삭제로 전이된다(가드가 막는 사고 그 자체).
        assert_eq!(
            plan_leftover_action(None, CanonicalProbe::Working, None, &[pc("cys.prev.exe", 99, 10), pc("cys.prev2.exe", 5, big)]),
            LeftoverPlan::PromotePrev {
                source: "cys.prev2.exe".into(),
                delete_new: false,
                replace_canonical: false
            }
        );
        // mtime 동률은 이름으로 깬다 — read_dir 순서와 무관한 부트 간 결정론.
        assert_eq!(
            plan_leftover_action(None, CanonicalProbe::Working, None, &[pc("cys.prev.exe", 7, big), pc("cys.prev3.exe", 7, big)]),
            LeftoverPlan::PromotePrev {
                source: "cys.prev3.exe".into(),
                delete_new: false,
                replace_canonical: false
            }
        );
        // 가족이 통째로 없으면 조용(NothingToDo) · 미달 재료뿐이면 동결(Hold) — 둘은 다른 상태다.
        assert_eq!(plan_leftover_action(None, CanonicalProbe::Working, None, &[]), LeftoverPlan::NothingToDo);
        assert_eq!(plan_leftover_action(None, CanonicalProbe::Working, Some(8), &[]), LeftoverPlan::Hold);
        assert_eq!(
            plan_leftover_action(None, CanonicalProbe::Working, None, &[pc("cys.prev.exe", 9, 8)]),
            LeftoverPlan::Hold
        );
    }

    /// G⑬ ★R2 라운드2 핀(순수) — **크기 통과 절단본**: 크기 프로브(≥64KiB)를 통과한 정식이라도
    ///    PE 구조 프로브가 절단을 반증하지 못하면(Torn/Unknown — 측정 불능은 통과가 아니다),
    ///    승격 가능 재료가 걸린 자리에서는 SweepAll(→재료 삭제) 대신 무접촉 동결이다.
    ///    재료가 안 걸린 자리는 종전 크기 단독 판정 그대로다(스코프 축소 — 오탐 배너 금지).
    #[test]
    fn plan_suspect_canonical_never_sweeps_material_away() {
        let pc = |name: &str, mtime: u64, size: u64| PrevCandidate {
            name: name.into(),
            mtime,
            size,
        };
        let big = MIN_PROMOTABLE_BYTES;
        // 절단 의심 + 승격 가능 prev → 동결(마지막 동작본을 스윕에 넘기지 않는다 — T3 계급 차단).
        assert_eq!(
            plan_leftover_action(Some(big * 300), CanonicalProbe::Torn, None, &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::HoldSuspectCanonical
        );
        // 절단 의심 + 승격 가능 `.new` → 동결(delete_new 로 마지막 신본 재료를 지우지 않는다).
        assert_eq!(
            plan_leftover_action(Some(big), CanonicalProbe::Torn, Some(big), &[]),
            LeftoverPlan::HoldSuspectCanonical
        );
        // 측정 불능(Unknown)도 통과가 아니다 — 재료가 걸려 있으면 같은 동결.
        assert_eq!(
            plan_leftover_action(Some(big), CanonicalProbe::Unknown, None, &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::HoldSuspectCanonical
        );
        // 구조 검증 통과면 종전 그대로 SweepAll.
        assert_eq!(
            plan_leftover_action(Some(big), CanonicalProbe::Working, Some(3), &[pc("cys.prev.exe", 9, big)]),
            LeftoverPlan::SweepAll { delete_new: true }
        );
        // 재료가 안 걸린 자리(미달 재료뿐/전무)는 프로브와 무관하게 크기 단독 판정 유지 —
        // 지울 가치 있는 것이 없으니 동결이 줄 보호도 없고, 매 부팅 우는 배너만 남는다.
        assert_eq!(
            plan_leftover_action(Some(big), CanonicalProbe::Torn, None, &[]),
            LeftoverPlan::SweepAll { delete_new: false }
        );
        assert_eq!(
            plan_leftover_action(Some(big), CanonicalProbe::Torn, Some(8), &[pc("cys.prev.exe", 9, 8)]),
            LeftoverPlan::SweepAll { delete_new: true }
        );
    }

    /// G⑭ PE 구조 프로브(순수) — 순차 기록 tear 는 "헤더 온전 + 후미 소실"이므로 섹션 원시
    ///    범위 vs 실측 크기 대조가 결정론으로 잡는다. VERSIONINFO 无 구본도 통과해야 한다
    ///    (구본-안전이 이 프로브를 GetDLLVersion 대신 채택한 이유다).
    #[test]
    fn pe_extent_verdict_separates_torn_from_working() {
        // 합성 PE 프리픽스: e_lfanew=0x80 · 섹션 1개 · 원시 데이터 [0x400, 0x400+claim).
        fn pe_prefix(claimed_raw_size: u32) -> Vec<u8> {
            let mut v = vec![0u8; 4096];
            v[0] = b'M';
            v[1] = b'Z';
            let pe = 0x80usize;
            v[0x3c..0x40].copy_from_slice(&(pe as u32).to_le_bytes());
            v[pe..pe + 4].copy_from_slice(b"PE\0\0");
            v[pe + 6..pe + 8].copy_from_slice(&1u16.to_le_bytes()); // NumberOfSections=1
            v[pe + 20..pe + 22].copy_from_slice(&240u16.to_le_bytes()); // SizeOfOptionalHeader
            let ent = pe + 24 + 240;
            v[ent + 16..ent + 20].copy_from_slice(&claimed_raw_size.to_le_bytes());
            v[ent + 20..ent + 24].copy_from_slice(&0x400u32.to_le_bytes());
            v
        }
        let big = MIN_PROMOTABLE_BYTES;
        // 온전: 섹션 끝(0x400+0x8000) ≤ 파일 크기 — VERSIONINFO 유무와 무관하게 Working.
        assert_eq!(pe_extent_verdict(&pe_prefix(0x8000), big), CanonicalProbe::Working);
        // 절단: 헤더는 20MB 를 주장하는데 실측은 64KiB — 순차 기록 tear 의 전형.
        assert_eq!(
            pe_extent_verdict(&pe_prefix(20 * 1024 * 1024), big),
            CanonicalProbe::Torn
        );
        // 경계: 섹션 끝 == 파일 크기 = 온전(오버레이 0).
        assert_eq!(
            pe_extent_verdict(&pe_prefix((big - 0x400) as u32), big),
            CanonicalProbe::Working
        );
        // 구조 부재 = 절단 확정 계열: MZ 아님 · PE 서명 아님 · 섹션 0개.
        assert_eq!(pe_extent_verdict(&vec![0u8; 4096], big), CanonicalProbe::Torn);
        let mut no_pe = pe_prefix(0x100);
        no_pe[0x80..0x84].copy_from_slice(b"XX\0\0");
        assert_eq!(pe_extent_verdict(&no_pe, big), CanonicalProbe::Torn);
        let mut zero_sect = pe_prefix(0x100);
        zero_sect[0x86..0x88].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(pe_extent_verdict(&zero_sect, big), CanonicalProbe::Torn);
        // 파싱 불능 = Unknown (절단 증명이 아니다): e_lfanew 가 프리픽스 밖.
        let mut far = pe_prefix(0x100);
        far[0x3c..0x40].copy_from_slice(&0x10000u32.to_le_bytes());
        assert_eq!(pe_extent_verdict(&far, big), CanonicalProbe::Unknown);
    }

    /// G⑮ ★R2 라운드2 배선(실 파일시스템 + 실 프로브) — 실증된 복합 시나리오의 박제:
    ///    "크기 통과 절단 정식(20MB 주장·64KiB 실측) + 살아있는 prev" 부트에서 prev 를 지우지
    ///    않고(무 SweepAll), 가족을 동결하며, loud 로 고지한다. 수렴 검사 짝: 건강한 PE 정식은
    ///    같은 재료 배치에서 종전대로 스윕이 prev 를 정리한다.
    #[test]
    fn guard_holds_size_passing_torn_canonical_instead_of_sweeping_prevs() {
        // 합성 PE 파일(실 프로브 probe_pe_extents 가 읽는다): 프리픽스는 G⑭ 와 동일 문법.
        fn write_pe(path: &Path, file_size: u64, claimed_raw_size: u32) {
            let mut v = vec![0u8; file_size as usize];
            v[0] = b'M';
            v[1] = b'Z';
            let pe = 0x80usize;
            v[0x3c..0x40].copy_from_slice(&(pe as u32).to_le_bytes());
            v[pe..pe + 4].copy_from_slice(b"PE\0\0");
            v[pe + 6..pe + 8].copy_from_slice(&1u16.to_le_bytes());
            v[pe + 20..pe + 22].copy_from_slice(&240u16.to_le_bytes());
            let ent = pe + 24 + 240;
            v[ent + 16..ent + 20].copy_from_slice(&claimed_raw_size.to_le_bytes());
            v[ent + 20..ent + 24].copy_from_slice(&0x400u32.to_le_bytes());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, v).unwrap();
        }
        let root = workdir("guard-torn-size-passing");
        // 절단 정식: 64KiB 실측인데 헤더는 20MB 원시 데이터를 주장(전원차단 tear 재현).
        write_pe(&root.join("cys.exe"), MIN_PROMOTABLE_BYTES, 20 * 1024 * 1024);
        touch_at(&root.join("cys.prev.exe"), T0 - 10, MIN_PROMOTABLE_BYTES as usize);

        let lines = run_update_leftover_maintenance(&root, T0);

        assert!(root.join("cys.prev.exe").exists(), "절단 의심 정식인데 마지막 동작본 prev 를 지웠다(T3 계급 재발)");
        assert_eq!(
            std::fs::metadata(root.join("cys.exe")).unwrap().len(),
            MIN_PROMOTABLE_BYTES,
            "동결이어야 하는데 정식을 건드렸다"
        );
        assert!(!root.join(UPDATE_TRASH_DIR).exists(), "동결 재료가 격리함으로 갔다");
        assert!(
            lines.iter().any(|(l, s)| *l == LeftoverLog::Loud
                && s.contains("PE 구조 검사")
                && s.contains("cys.exe")),
            "절단 의심 동결이 침묵했다: {lines:?}"
        );

        // 짝 검증: 구조 통과 정식(같은 크기·주장 범위 ≤ 실측)이면 종전대로 prev 는 스윕이 지운다.
        let root2 = workdir("guard-working-canonical-sweeps");
        write_pe(&root2.join("cys.exe"), MIN_PROMOTABLE_BYTES, 0x8000);
        touch_at(&root2.join("cys.prev.exe"), T0 - 10, MIN_PROMOTABLE_BYTES as usize);
        let _ = run_update_leftover_maintenance(&root2, T0);
        assert!(
            !root2.join("cys.prev.exe").exists(),
            "건강한 정식인데 prev 정리가 멈췄다(스코프 과확장 — 오탐 동결)"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
    }

    /// G⑥ 가족 판정 — 설치기 형식(체인·unlock-sweep·W4-B tick)은 가족이고, 이웃 바이너리·
    ///    남의 파일·`.new` 는 아니다. 확장자는 순수 로직의 매개변수다(exe 하드코딩 금지).
    #[test]
    fn family_membership_matches_exactly_one_binary() {
        for n in [
            "cys.prev.exe",      // 체인 슬롯
            "cys.prev2.exe",
            "cys.prev1756.exe",  // W4-B tick 슬롯 형식
            "cys.exe.prev4213",  // unlock-sweep 형식
            "CYS.PREV.EXE",      // Windows 대소문자 무구분
            "cys.prev",
        ] {
            assert!(is_family_leftover(n, "cys", "exe"), "가족을 놓쳤다: {n}");
        }
        for n in [
            "cysd.prev.exe",         // 이웃 바이너리의 잔해 — 접두 오염 금지
            "cys-app.prev.exe",
            "msys-2.0.dll.prev4213", // runtime 이미지 — 가드 범위 밖
            "cys.new.exe",           // 문법 밖(잔해 아님) — 명시 규칙 전담
            "cys.prevX.exe",         // 숫자 아님 = 잔해 아님(W1-5 과매칭 핀)
            "notes.preview.png",
        ] {
            assert!(!is_family_leftover(n, "cys", "exe"), "가족 과매칭: {n}");
        }
        // 확장자 무관(순수) — unlock-sweep 형식은 exe 없는 세계에서도 같은 문법이다.
        assert!(is_family_leftover("cys.bin.prev7", "cys", "bin"));
        assert!(!is_family_leftover("cys.bin.prev7", "cys", "exe"));
    }

    /// G⑦ 승격 실패는 **동결로 강등**된다 — "정식 부재인데 지운다"로 전이하는 분기가 없음을
    ///    주입 실패(rename 거부 = 잠긴 대상·권한·설치기 경합)로 박제한다.
    #[test]
    fn guard_failed_promotion_freezes_the_family_and_deletes_nothing() {
        let root = workdir("guard-promote-fail");
        touch_sized(&root.join("cys-app.new.exe"), MIN_PROMOTABLE_BYTES, b'N');
        touch_sized(&root.join("cys-app.prev.exe"), MIN_PROMOTABLE_BYTES, b'P');
        touch_sized(&root.join("cys-app.prev2.exe"), MIN_PROMOTABLE_BYTES, b'Q');

        let mut guard = GuardStats::default();
        let mut real_rm = |p: &Path| std::fs::remove_file(p).is_ok();
        let mut refuse_promote = |_: &Path, _: &Path| false;
        let mut probe_ok = |_: &Path| CanonicalProbe::Working;
        let hold = guard_canonical_binaries(
            &root,
            "exe",
            &mut real_rm,
            &mut refuse_promote,
            &mut probe_ok,
            &mut guard,
        );

        assert_eq!(
            guard.promote_failed,
            vec![("cys-app.exe".to_string(), "cys-app.new.exe".to_string())]
        );
        assert!(guard.promoted.is_empty() && guard.deleted_new == 0, "{guard:?}");
        assert_eq!(
            hold,
            [root.join("cys-app.prev.exe"), root.join("cys-app.prev2.exe")]
                .into_iter()
                .collect::<HashSet<_>>(),
            "동결 집합이 가족 잔해 전체가 아니다"
        );
        // 동결이 실제로 스윕을 이긴다 — hold 를 그대로 넘긴 스윕은 무접촉·무계수여야 한다.
        let mut sweep = SweepStats::default();
        sweep_update_leftovers(
            &root,
            12,
            &root.join(UPDATE_TRASH_DIR),
            T0,
            &hold,
            &mut real_rm,
            &mut real_relocate,
            &mut sweep,
        );
        assert_eq!(sweep, SweepStats::default(), "동결된 재료를 스윕이 만졌다");
        for keep in ["cys-app.new.exe", "cys-app.prev.exe", "cys-app.prev2.exe"] {
            assert!(root.join(keep).exists(), "승격 실패에서 {keep} 를 잃었다");
        }
        let lines = guard_log_lines(&guard);
        assert!(
            lines
                .iter()
                .any(|(l, s)| *l == LeftoverLog::Loud && s.contains("승격 실패")),
            "실패가 침묵했다: {lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G⑧ prev 여러 개면 **최신 mtime** 이 승격된다(실제 파일시스템 mtime 배선까지) —
    ///    가장 마지막까지 정식 자리에 있었던 본이 최신이다. unlock-sweep 형식도 후보다.
    #[test]
    fn guard_promotes_the_newest_prev_by_mtime() {
        let root = workdir("guard-newest-prev");
        touch_at(&root.join("cysd.prev.exe"), T0 - 100, MIN_PROMOTABLE_BYTES as usize);
        touch_at(
            &root.join("cysd.exe.prev777"),
            T0 - 5,
            MIN_PROMOTABLE_BYTES as usize + 3,
        );

        let lines = run_update_leftover_maintenance(&root, T0);

        assert_eq!(
            std::fs::metadata(root.join("cysd.exe")).unwrap().len(),
            MIN_PROMOTABLE_BYTES + 3,
            "최신 mtime 의 prev 가 아니라 다른 본이 승격됐다"
        );
        assert!(!root.join("cysd.exe.prev777").exists(), "승격은 rename 이어야 한다");
        assert!(!root.join("cysd.prev.exe").exists(), "승격 후 잔여 prev 가 정리되지 않았다");
        assert!(
            lines
                .iter()
                .any(|(l, s)| *l == LeftoverLog::Loud && s.contains("cysd.exe.prev777")),
            "{lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G⑨ R1 라운드1 핀(파일시스템 배선까지) — **절단 정식**(0바이트 · truncate-write 중 전원
    ///    차단)은 '존재'가 아니다: SweepAll 오판으로 마지막 동작본 prev 를 지우는 대신, 절단
    ///    정식을 치우고 prev 를 rename 승격한다. rename 은 실재하는 dest 에 실패하므로(Windows)
    ///    자리 비우기 없는 승격은 성립하지 않는다 — 그 순서까지 여기서 돈다.
    #[test]
    fn guard_replaces_truncated_canonical_with_last_working_prev() {
        let root = workdir("guard-truncated-canonical");
        touch_sized(&root.join("cys.exe"), 0, b'0'); // 절단 정식(0바이트)
        touch_sized(&root.join("cys.prev.exe"), MIN_PROMOTABLE_BYTES, b'P');

        let lines = run_update_leftover_maintenance(&root, T0);

        assert_eq!(
            std::fs::metadata(root.join("cys.exe")).unwrap().len(),
            MIN_PROMOTABLE_BYTES,
            "절단 정식이 마지막 동작본으로 교체되지 않았다"
        );
        assert!(!root.join("cys.prev.exe").exists(), "승격은 rename 이어야 한다(원본 잔류)");
        assert!(!root.join(UPDATE_TRASH_DIR).exists(), "복구 재료가 격리함으로 갔다");
        assert!(
            lines
                .iter()
                .any(|(l, s)| *l == LeftoverLog::Loud && s.contains("부팅 복구")),
            "복구가 유음으로 기록되지 않았다: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|(l, s)| *l == LeftoverLog::Info && s.contains("절단 정식")),
            "절단 정식 제거가 침묵했다(삭제 침묵 금지): {lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G⑩ 절단 정식 + 온전한 `.new` — `.new` 1순위 규칙이 절단 정식 자리 비우기와 함께 돈다.
    ///    (도달 경로: 새 PREINSTALL 은 정식 3종을 스윕에서 제외 → 비잠금 정식은 템플릿 File 이
    ///    제자리 truncate-write → 그 도중 사망 + 직전 배치의 stale-good `.new` 잔존.)
    #[test]
    fn guard_replaces_truncated_canonical_with_new_binary_first() {
        let root = workdir("guard-truncated-new-first");
        touch_sized(&root.join("cysd.exe"), 12, b'T'); // 절단 정식(미달 크기)
        touch_sized(&root.join("cysd.new.exe"), MIN_PROMOTABLE_BYTES + 5, b'N');
        touch_at(&root.join("cysd.prev.exe"), T0 - 10, MIN_PROMOTABLE_BYTES as usize);

        let lines = run_update_leftover_maintenance(&root, T0);

        assert_eq!(
            std::fs::metadata(root.join("cysd.exe")).unwrap().len(),
            MIN_PROMOTABLE_BYTES + 5,
            "승격본이 .new 가 아니다(우선순위 위반)"
        );
        assert!(!root.join("cysd.new.exe").exists(), ".new 가 rename 되지 않고 남았다");
        assert!(
            !root.join("cysd.prev.exe").exists(),
            "승격 후 잔여 prev 가 정리되지 않았다"
        );
        assert!(
            lines
                .iter()
                .any(|(l, s)| *l == LeftoverLog::Loud && s.contains("부팅 복구")),
            "{lines:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G⑪ 절단 정식 + 승격 가능 재료 전무 → **아무것도 지우지 않는다**(절단 정식 포함 보존).
    ///    절단 정식은 재료가 생겨야만 치울 가치가 있다 — 홀로 남은 그것을 지우면 "무엇이 있던
    ///    자리인가"라는 수동 복구의 단서까지 없앤다.
    #[test]
    fn guard_holds_truncated_canonical_when_no_material_exists() {
        let root = workdir("guard-truncated-hold");
        touch_sized(&root.join("cys.exe"), 7, b'T'); // 절단 정식
        touch(&root.join("cys.prev.exe")); // 1바이트 = 승격 부적격

        let lines = run_update_leftover_maintenance(&root, T0);

        assert!(root.join("cys.exe").exists(), "재료도 없는데 절단 정식을 지웠다");
        assert_eq!(std::fs::metadata(root.join("cys.exe")).unwrap().len(), 7);
        assert!(root.join("cys.prev.exe").exists(), "동결해야 할 재료를 지웠다");
        let loud: Vec<_> = lines.iter().filter(|(l, _)| *l == LeftoverLog::Loud).collect();
        assert_eq!(loud.len(), 1, "무행동 동결은 정확히 1회 loud 여야 한다: {lines:?}");
        assert!(
            loud[0].1.contains("복구 재료 전무") && loud[0].1.contains("cys.exe"),
            "{}",
            loud[0].1
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G⑫ 절단 정식 **자리 비우기 거부**(잠금 등)는 승격 시도 없이 동결로 강등된다 — 배선
    ///    실행 순서 계약의 예외 조항이 실패 방향까지 지켜지는지 주입 실패로 박제한다(재료 무손실).
    #[test]
    fn guard_refused_truncated_removal_freezes_without_promoting() {
        let root = workdir("guard-truncated-remove-refused");
        let canonical = root.join("cys-app.exe");
        touch_sized(&canonical, 3, b'T'); // 절단 정식
        touch_sized(&root.join("cys-app.prev.exe"), MIN_PROMOTABLE_BYTES, b'P');

        let mut guard = GuardStats::default();
        let mut refuse_canonical_rm = |p: &Path| {
            assert_ne!(
                p.file_name().and_then(|n| n.to_str()),
                Some("cys-app.prev.exe"),
                "동결 대상 재료에 삭제를 시도했다"
            );
            false // 절단 정식 제거 거부(잠금 모사)
        };
        let mut must_not_promote = |_: &Path, _: &Path| -> bool {
            panic!("자리 비우기 실패인데 승격을 시도했다(rename 은 실재 dest 에 실패 — 순서 위반)")
        };
        let mut probe_ok = |_: &Path| CanonicalProbe::Working;
        let hold = guard_canonical_binaries(
            &root,
            "exe",
            &mut refuse_canonical_rm,
            &mut must_not_promote,
            &mut probe_ok,
            &mut guard,
        );

        assert_eq!(
            guard.promote_failed,
            vec![("cys-app.exe".to_string(), "cys-app.prev.exe".to_string())]
        );
        assert_eq!(guard.truncated_removed, 0, "거부됐는데 제거로 계수했다");
        assert!(hold.contains(&root.join("cys-app.prev.exe")), "가족 재료가 동결되지 않았다");
        assert!(canonical.exists() && root.join("cys-app.prev.exe").exists(), "무언가를 잃었다");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
        out
    }
}

#[cfg(test)]
mod cysd_args_tests {
    use super::*;

    #[test]
    fn cysd_args_no_args_runs() {
        assert_eq!(parse_cysd_args(Vec::<String>::new()), CysdCli::Run);
    }

    #[test]
    fn cysd_args_version_flags() {
        for flag in ["--version", "-V"] {
            assert_eq!(parse_cysd_args([flag.to_string()]), CysdCli::Version, "{flag}");
        }
    }

    #[test]
    fn cysd_args_help_flags() {
        for flag in ["--help", "-h"] {
            assert_eq!(parse_cysd_args([flag.to_string()]), CysdCli::Help, "{flag}");
        }
    }

    #[test]
    fn cysd_args_unknown_is_rejected() {
        for (args, unknown) in [
            (vec!["--socket", "x"], "--socket"),
            (vec!["foo"], "foo"),
            (vec!["--version", "extra"], "extra"),
        ] {
            assert_eq!(
                parse_cysd_args(args.into_iter().map(str::to_string)),
                CysdCli::Unknown(unknown.to_string())
            );
        }
    }

    #[test]
    fn cysd_args_version_line_has_version_and_build_id() {
        let line = cysd_version_line();
        assert!(line.starts_with("cysd "), "버전 출력 접두 누락: {line:?}");
        assert!(line.contains(env!("CARGO_PKG_VERSION")), "패키지 버전 누락: {line:?}");
        assert!(line.contains(cys::pack::build_id()), "빌드 ID 누락: {line:?}");
    }

    #[test]
    fn cysd_args_usage_mentions_flags_and_daemon_start() {
        let usage = cysd_usage();
        assert!(
            usage.lines().next().is_some_and(|line| line.starts_with("usage:")),
            "usage 첫 줄 누락: {usage:?}"
        );
        for expected in ["--version", "--help", "cysd"] {
            assert!(usage.contains(expected), "usage에 {expected} 누락: {usage:?}");
        }
    }

    #[test]
    fn cysd_args_main_dispatches_before_daemon_start_source_pin() {
        let src = include_str!("main.rs");
        let start = src.find("\nfn main() {").expect("main 함수 앵커") + "\nfn main() {".len();
        let tail = &src[start..];
        let end = ["\nfn ", "\n#[tokio::main]"]
            .iter()
            .filter_map(|boundary| tail.find(*boundary))
            .min()
            .expect("main 함수 다음 경계");
        let body = &tail[..end];
        let parse = body.find("parse_cysd_args(").expect("데몬 기동 전 인자 판정 누락");
        let daemon = body.find("async_main()").expect("데몬 기동 호출 누락");
        assert!(parse < daemon, "인자 판정이 데몬 기동보다 늦다");
        assert!(body.contains("std::process::exit(2)"), "잘못된 인자의 종료 코드 2 누락");
        assert!(body.contains("std::process::exit(0)"), "조회 인자의 종료 코드 0 누락");
    }

    /// ★E(0.14.42) P1 — fd 한도 상향의 **위치 계약**: 시작 락 획득 뒤(패자 무부수효과·dedupe 보존),
    /// pack 저널 복구·Daemon::new 앞(모든 pane·자식·리스너가 올린 soft 를 상속).
    #[test]
    fn fd_limit_raise_is_wired_after_startup_lock_before_boot_side_effects_source_pin() {
        let src = include_str!("main.rs");
        let after = src
            .split_once("\nasync fn async_main() {")
            .expect("async_main 함수 앵커")
            .1;
        let body = &after[..after.find("\n}\n").expect("async_main 끝")];
        let raise = body.find("fdlimit::raise()").expect("fd 한도 상향 배선 누락");
        let lock = body.find("acquire_startup_lock(").expect("시작 락 앵커");
        let journal = body.find("recover_pack_journal").expect("pack 저널 복구 앵커");
        let daemon = body.find("let daemon = {\n        #[cfg(unix)]").expect("daemon construction anchor");
        assert_eq!(body.matches("daemon_with_queue_startup(&socket_path").count(), 2);
        assert!(lock < raise, "fd 한도 상향이 시작 락보다 앞이다 — 락 패자에게 부수효과가 생긴다");
        assert!(raise < journal && raise < daemon, "fd 한도 상향이 부트 부수효과보다 늦다");
        assert_eq!(body.matches("fdlimit::raise()").count(), 1, "상향 호출은 정확히 1곳");
    }

    #[test]
    fn cysd_args_startup_marker_stays_first_in_async_main_source_pin() {
        let src = include_str!("main.rs");
        let body = src
            .split_once("\nasync fn async_main() {")
            .expect("async_main 함수 앵커")
            .1;
        let first_log = body.split_once("eprintln!(").expect("기동 로그 누락").1.trim_start();
        assert!(first_log.starts_with("\"[cysd] v{} {}\""), "첫 기동 로그의 릴리스 게이트 마커 변경");
    }
}

// ★U16(0.14.41) 팀 만들기 제안 데몬 잠금 핀 — 테스트 전용 모듈(프로덕션 코드 0).
// 파일 맨 끝에 둔다(REVIEW1 B-1) — 부트스트랩 건강성 러너가 첫 #[cfg(test)] 뒤를
// "프로덕션 창"에서 제외하므로, 이 선언이 앞쪽에 있으면 boot_supervisor::spawn(
// 호출이 안 보여 H-TICK-ALIVE가 오탐 실패한다.
#[cfg(test)]
mod team_gate_tests;

// ★0.14.42 P5 대화 승인 1회용 팀 생성 토큰 — 데몬 집행 핀(테스트 전용 · 파일 끝 규약은 위 U16 과 같다).
#[cfg(test)]
mod team_token_tests;

// ★A2(0.14.42 · WP-delivery) 짝 Return 흡수 RPC 회귀 핀 — 테스트 전용 모듈(프로덕션 코드 0).
// team_gate_tests 와 같은 이유로 파일 맨 끝에 둔다(부트스트랩 건강성 러너의 첫 #[cfg(test)] 앵커).
#[cfg(test)]
mod return_absorb_tests;

// ★(0.14.42 · S21-SETTLE) 직접 send 제출 정착(분리 보류·정착 증명) RPC 회귀 핀 — 테스트 전용 모듈(프로덕션 코드 0).
// team_gate_tests 와 같은 이유로 파일 맨 끝에 둔다(부트스트랩 건강성 러너의 첫 #[cfg(test)] 앵커).
#[cfg(test)]
mod send_settle_tests;

// ★(0.14.44 · WP-A) 승인 사유·데몬 묶음·command_text RPC 시험 — 테스트 전용 모듈(프로덕션 코드 0 · 파일 끝 규약은 위와 같다).
#[cfg(test)]
mod approval_a_tests;

// ★(0.14.44 · C1·C3) 승인 Feed 쓸기·파생 칸 시험 — 테스트 전용 모듈(프로덕션 코드 0 · 파일 끝 규약은 위와 같다).
#[cfg(test)]
mod feed_sweep_tests;

// F-01 (0.14.52) display activity observer tests — test-only module (no production code · end-of-file rule as above).
#[cfg(test)]
mod activity_tests;

// F-01 U4-3 lock-cost / operational-latency measurement harness — test-only module, one #[ignore] entry point (no production code).
#[cfg(test)]
mod activity_bench_tests;

// ★(0.14.47 · 계측·관측 보강) 벤더 vt100 사본의 흐림(SGR 2) 패치 지킴이 — 테스트 전용 모듈(프로덕션 코드 0 · 파일 끝 규약은 위와 같다).
#[cfg(test)]
mod vt100_dim_tests;

// A-ID S1 (0.14.52) close authorization fixtures — test-only module (no production code; file-end convention as above).
#[cfg(test)]
mod close_auth_tests;

// R-PTY-1: actual allocator/admission composition, isolated from other PTY tests.
#[cfg(all(test, unix))]
mod pty_admission_tests;
#[cfg(test)]
mod agent_queue_tests;
#[cfg(test)]
mod channel_mailbox_tests;
#[cfg(test)]
mod direct_agent_tests;

// P4 C-13: the POSIX half of the Ctrl+C / ETX measurement. The Windows half is UNMEASURED by
// construction and the module note says so - no cell here stands in for it.
#[cfg(test)]
mod etx_ctrlc_tests;

#[cfg(test)]
mod receipt_framing_tests {
    include!("receipt_framing_tests.rs");
}

#[cfg(test)]
mod attach_exit_tests {
    include!("attach_exit_tests.rs");
}

// ★(0.14.56 PHX-IMPL S4) 결과 파일 채널 · authority 판정 · 재확인 · 계획 호출 — 가짜 phoenix(python)로 실제 스폰한다.
#[cfg(all(test, unix))]
mod phoenix_s4_tests {
    use super::*;
    use crate::phoenix_plan::{PlanFailure, PlanOutcome};
    use crate::state::Daemon;

    /// 이 모듈의 노브(재확인 지연·계획 상한·재확인 끄기)는 프로세스 env 라 검체끼리 직렬화한다(S5 hook_tests 도 같은 자물쇠).
    pub(super) static KNOBS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub(super) const FAKE: &str = r#"import json, os, sys, threading
d = os.environ["FAKE_DIR"]
argv = sys.argv[1:]
with open(os.path.join(d, "calls.txt"), "a") as f:
    f.write(" ".join(argv[2:]) + "\n")
def cfg(name, default):
    p = os.path.join(d, name)
    return open(p).read().strip() if os.path.exists(p) else default
EMPTY = {"phoenix_plan": 1, "outcome": "empty", "targets": [], "reasons": [], "identity": "verified",
         "observed": json.loads(cfg("plan.observed", "{}"))}
if "plan" in argv:
    with open(os.path.join(d, "plan-env.txt"), "a") as f:
        f.write((os.environ.get("PHOENIX_RESULT_FILE") or "-") + "\n")
    mode = cfg("plan.post.mode", cfg("plan.mode", "targets")) if "--compare-plan" in argv else cfg("plan.mode", "targets")
    print("plan log line before")
    if mode == "empty":
        print("phoenix-plan/1 " + json.dumps(EMPTY))
    elif mode == "targets":
        print("phoenix-plan/1 " + json.dumps(dict(EMPTY, outcome="targets", targets=["worker-2"])))
    elif mode == "uncertified":
        print("phoenix-plan/1 " + json.dumps(dict(EMPTY, outcome="uncertified", reasons=cfg("plan.reasons", "liveness_unknown").split(";"))))
    elif mode == "skew":
        print("phoenix-plan/1 " + json.dumps(dict(EMPTY, phoenix_plan=2)))
    elif mode == "two":
        print("phoenix-plan/1 " + json.dumps(EMPTY)); print("phoenix-plan/1 " + json.dumps(EMPTY))
    elif mode == "crash":
        raise RuntimeError("plan crashed")
    elif mode.startswith("exit"):
        sys.exit(int(mode[4:]))
    elif mode == "signal":
        os.kill(os.getpid(), 9)
    elif mode == "empty_hold":
        import fcntl
        os.makedirs(os.path.join(d, "phoenix"), exist_ok=True)
        f = open(os.path.join(d, "phoenix", "restore.run.lock"), "a+")
        fcntl.flock(f, fcntl.LOCK_EX)
        pid = os.fork()
        if pid == 0:
            threading.Event().wait()
        with open(os.path.join(d, "hold.pid"), "w") as h:
            h.write(str(pid))
        print("phoenix-plan/1 " + json.dumps(EMPTY))
        sys.stdout.flush()
        os._exit(0)
    elif mode == "block":
        with open(os.path.join(d, "plan.pid"), "w") as f:
            f.write(str(os.getpid()))
        threading.Event().wait()
    sys.exit(0)
n = sum(1 for l in open(os.path.join(d, "calls.txt")) if l.split()[:1] == ["restore"])
seq = cfg("restore.verdicts", "VERIFIED").split()
v = seq[min(n, len(seq)) - 1]
print("fake phoenix restore " + v)
p = os.environ.get("PHOENIX_RESULT_FILE")
with open(os.path.join(d, "result-env.txt"), "a") as f:
    f.write((p or "-") + "\n")
if v == "EXIT1":
    sys.exit(1)
if p and v != "NOFILE":
    with open(p, "w") as f:
        f.write("{garbled" if v == "GARBLED" else json.dumps({"phoenix_restore": v, "exit": 0}))
sys.exit(0)
"#;

    pub(super) struct Rig {
        pub(super) dir: std::path::PathBuf,
        pub(super) daemon: std::sync::Arc<Daemon>,
        pub(super) script: std::path::PathBuf,
        sock: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
        pub(super) log: std::path::PathBuf,
        pub(super) rdir: std::path::PathBuf,
        /// 계획을 띄우는 순간의 `restore_roots` 길이(D1-a 관찰 이음매).
        pub(super) roots: std::sync::Mutex<Vec<usize>>,
    }

    impl Rig {
        pub(super) fn new(label: &str) -> Rig {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("cys-s4-{label}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let rdir = dir.join("E");
            std::fs::create_dir_all(&rdir).unwrap();
            let script = rdir.join("javis_phoenix.py");
            std::fs::write(&script, FAKE).unwrap();
            let sock = dir.join("cysd.sock").to_string_lossy().into_owned();
            let args = vec![
                script.to_string_lossy().into_owned(),
                "--socket".into(),
                sock.clone(),
                "restore".into(),
                "--auto".into(),
            ];
            let env = vec![("FAKE_DIR".to_string(), dir.to_string_lossy().into_owned())];
            Rig {
                daemon: Daemon::new(dir.join("cysd.sock")),
                log: dir.join("phoenix-restore.log"),
                dir,
                script,
                sock,
                args,
                env,
                rdir,
                roots: std::sync::Mutex::new(Vec::new()),
            }
        }
        pub(super) fn run(&self) -> AuthorityRun<'_> {
            AuthorityRun {
                daemon: &self.daemon,
                program: "python3",
                script: &self.script,
                socket: &self.sock,
                args: &self.args,
                env: &self.env,
                log_path: &self.log,
                state_dir: &self.dir,
                rdir: Some(&self.rdir),
                roots_at_plan: Some(&self.roots),
            }
        }
        pub(super) fn set(&self, name: &str, v: &str) {
            std::fs::write(self.dir.join(name), v).unwrap();
        }
        pub(super) fn calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("calls.txt")).unwrap_or_default().lines().map(str::to_string).collect()
        }
        pub(super) fn log(&self) -> String {
            std::fs::read_to_string(&self.log).unwrap_or_default()
        }
        pub(super) fn n8(&self) -> usize {
            self.daemon.feed_items.lock().unwrap().iter().filter(|i| i.title.contains("뒤에도 끝나지 않았습니다")).count()
        }
        fn results_left(&self) -> usize {
            std::fs::read_dir(&self.rdir)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("result-"))
                .count()
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            for f in ["hold.pid", "plan.pid"] {
                if let Some(pid) = std::fs::read_to_string(self.dir.join(f)).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                    unsafe { libc::kill(pid, libc::SIGKILL) };
                }
            }
            for f in ["hook.pid", "grandchild.pid"] {
                self.kill_ours(f);
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Rig {
        /// S5: pid 파일의 프로세스를 그 명령줄에 이 리그 경로가 있을 때만 끝낸다(끝난 pid 가 재사용됐으면 남의 프로세스다).
        pub(super) fn kill_ours(&self, pidfile: &str) {
            let Some(pid) = std::fs::read_to_string(self.dir.join(pidfile)).ok().and_then(|s| s.trim().parse::<u32>().ok()) else {
                return;
            };
            use crate::state::HideConsole;
            let cmdline = std::process::Command::new("ps")
                .args(["-o", "command=", "-p", &pid.to_string()])
                .hide_console()
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            if cmdline.contains(&*self.dir.to_string_lossy()) {
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
        }
    }

    pub(super) fn knobs(delay_ms: &str) -> std::sync::MutexGuard<'static, ()> {
        let g = KNOBS.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("CYS_AUTORESTORE_LEASE_RECHECK_DELAY_MS", delay_ms);
        std::env::remove_var("CYS_AUTORESTORE_LEASE_RECHECK");
        std::env::remove_var("CYS_PHOENIX_PLAN_TIMEOUT_MS");
        g
    }

    fn last(exit: Option<i32>, result: Option<&str>) -> LastAttempt {
        LastAttempt { exit, result: result.map(|r| r.as_bytes().to_vec()), channel: true }
    }

    // ── C1 · AT2 ──

    /// ★C1 (r1 §7-1 · r2 §7-4) — 보통 부팅(VERIFIED)은 결과 채널을 거쳐도 복원 로그가 오늘과 같다: 부팅 머리말 +
    /// 자식 출력 한 줄뿐이고, 꼬리말·계획·재확인이 없으며, 루프 뒤 결과 파일이 남지 않는다. 채널은 실제로 넘어갔다.
    #[test]
    fn c1_unset_is_byte_identical() {
        let _g = knobs("0");
        let rig = Rig::new("c1");
        let run = rig.run();
        let l = loop_auto_restore(&run);
        assert_eq!(l.exit, Some(0));
        finish_authority(&run, l);
        let log = rig.log();
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 3, "{log:?}");
        assert_eq!(lines[0], "");
        assert!(lines[1].starts_with("===== phoenix auto-restore @ epoch=") && lines[1].ends_with(" =====") && !lines[1].contains("exit="), "{log:?}");
        assert_eq!(lines[2], "fake phoenix restore VERIFIED");
        assert_eq!(rig.calls(), vec!["restore --auto"]);
        assert_eq!(rig.results_left(), 0, "결과 파일이 루프 뒤에 남았다");
        let env = std::fs::read_to_string(rig.dir.join("result-env.txt")).unwrap();
        assert!(env.trim().ends_with("result-0.json"), "결과 채널이 넘어가지 않았다: {env:?}");
    }

    /// 낡은 결과 파일은 시도 전에 지워진다 — 이전 부팅의 VERIFIED 가 이번 무응답을 Done 으로 만들지 못한다.
    #[test]
    fn stale_result_file_is_removed_before_the_attempt() {
        let _g = knobs("0");
        let rig = Rig::new("stale");
        rig.set("restore.verdicts", "NOFILE");
        std::fs::write(rig.rdir.join("result-0.json"), r#"{"phoenix_restore":"VERIFIED","exit":0}"#).unwrap();
        let l = run_attempt_with_result(&rig.run(), 0);
        assert_eq!(l.exit, Some(0));
        assert!(l.channel);
        assert_eq!(l.result, None, "낡은 VERIFIED 를 읽었다");
        assert_eq!(phoenix_plan::classify_authority(l.exit, l.result.as_deref()),
                   phoenix_plan::AuthorityOutcome::Ambiguous("result_missing".into()));
    }

    // ── 재확인 (r2 §7-2 · D3-a/b/c · AT4 · AT5) ──

    /// ★D3-b 대조 — Done 은 재확인하지 않는다(계획 호출 0 · 로그 무변화 · N8 0).
    #[test]
    fn exit0_verified_or_noop_is_done() {
        let _g = knobs("0");
        for v in ["VERIFIED", "NOOP", "VERIFIED_FRESH", "VERIFIED_SEAT_ONLY"] {
            let rig = Rig::new("done");
            finish_authority(&rig.run(), last(Some(0), Some(&format!(r#"{{"phoenix_restore":"{v}","exit":0}}"#))));
            assert!(rig.calls().is_empty(), "{v}: {:?}", rig.calls());
            assert_eq!(rig.log(), "", "{v}");
            assert_eq!(rig.n8(), 0);
        }
    }

    /// ★D3-a — exit 0 인데 결과를 읽을 수 없으면(없음·빈·깨짐·모르는 판정·exit 필드 1·FAILED·채널 없음) 꼬리말을 쓰고
    /// 계획을 묻고, 계획이 Targets 면 authority 를 **한 번** 더 돌린다(그 시도가 VERIFIED 면 끝).
    #[test]
    fn exit0_ambiguous_result_rechecks() {
        let _g = knobs("0");
        let cases: Vec<(LastAttempt, &str)> = vec![
            (last(Some(0), None), "result_missing"),
            (last(Some(0), Some("")), "result_empty"),
            (last(Some(0), Some("{x")), "result_not_json"),
            (last(Some(0), Some(r#"{"phoenix_restore":"NEW","exit":0}"#)), "verdict:NEW"),
            (last(Some(0), Some(r#"{"phoenix_restore":"VERIFIED","exit":1}"#)), "exit_field:1"),
            (last(Some(0), Some(r#"{"phoenix_restore":"FAILED","exit":0}"#)), "verdict:FAILED"),
            (LastAttempt { exit: Some(0), result: None, channel: false }, "no_result_channel"),
        ];
        for (l, cause) in cases {
            let rig = Rig::new("amb");
            finish_authority(&rig.run(), l);
            let log = rig.log();
            assert!(log.contains(&format!("===== phoenix auto-restore exit=0 (결과 파일 판독 불가: {cause} — 0초 뒤 한 번 재확인) =====")), "{cause}: {log}");
            assert!(log.contains("===== phoenix plan (recheck) outcome=Targets([\"worker-2\"]) ====="), "{cause}: {log}");
            assert_eq!(rig.calls(), vec!["plan", "restore --auto"], "{cause}");
            assert_eq!(rig.n8(), 0, "{cause}");
        }
    }

    /// ★AT4 — LEASE_HELD 는 LEASE_HELD 와 exit=0 을 한 줄에 남긴다.
    #[test]
    fn lease_held_footer_written() {
        let _g = knobs("0");
        let rig = Rig::new("at4");
        rig.set("plan.mode", "empty");
        finish_authority(&rig.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        let log = rig.log();
        assert!(log.contains("===== phoenix auto-restore exit=0 (LEASE_HELD: 다른 복원이 진행 중이라 이번 실행은 물러났습니다 — 0초 뒤 한 번 재확인) ====="), "{log}");
        assert!(log.contains("[cysd] recheck: 다른 복원이 끝났고 남은 대상이 없습니다"), "{log}");
        assert_eq!(rig.calls(), vec!["plan"], "gated Empty 뒤에 authority 를 돌렸다");
    }

    /// ★AT5 — 보유자가 D 안에 죽으면(잠금 Free) 계획 Targets ⇒ authority **정확히 한 번**.
    #[test]
    fn lease_recheck_restores_after_holder_dies() {
        let _g = knobs("0");
        let rig = Rig::new("at5");
        let (st, holder) = reclaim::try_hold_restore_lease(&rig.dir);
        assert_eq!(st, reclaim::LeaseState::Free);
        drop(holder); // 보유자 사망
        finish_authority(&rig.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        assert_eq!(rig.calls(), vec!["plan", "restore --auto"]);
        assert_eq!(rig.n8(), 0);
    }

    /// ★lock_held_after_empty_is_not_a_skip (r1 §10-2 · r2 §5-2) — 재확인 앞 관측은 Free 였고 계획은 Empty 인데, 계획이
    /// 끝날 때 다른 프로세스(계획이 포크한 손자 — 잠금을 쥔 fd 를 물려받았다)가 `restore.run.lock` 을 쥐고 있다.
    /// Empty 뒤의 관측이 그것을 보고 Uncertified ⇒ authority 한 번. Empty 를 그대로 믿으면 아무도 복원하지 않는다.
    #[test]
    fn lock_held_after_empty_is_not_a_skip() {
        let _g = knobs("0");
        let rig = Rig::new("heldafter");
        rig.set("plan.mode", "empty_hold");
        finish_authority(&rig.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        assert!(rig.log().contains("outcome=Empty"), "{}", rig.log());
        assert_eq!(rig.calls(), vec!["plan", "restore --auto"], "Empty 뒤 잠금 보유를 보지 못하고 건너뛰었다");
        assert!(!rig.log().contains("남은 대상이 없습니다"));
    }

    #[test]
    fn recheck_delay_is_clamped_in_production_only() {
        assert_eq!(recheck_delay_ms(None, false), 30_000);
        assert_eq!(recheck_delay_ms(Some("x"), false), 30_000);
        assert_eq!(recheck_delay_ms(Some("0"), false), 5_000);
        assert_eq!(recheck_delay_ms(Some("4999"), false), 5_000);
        assert_eq!(recheck_delay_ms(Some("400000"), false), 300_000);
        assert_eq!(recheck_delay_ms(Some("12345"), false), 12_345);
        assert_eq!(recheck_delay_ms(Some("0"), true), 0);
        assert_eq!(recheck_delay_ms(Some("400000"), true), 300_000);
    }

    /// ★D3-c — 재확인 관측에서 Held 면 N8 로 멈추고(계획 0), Unavailable 이면 기록하고 계획으로 간다.
    #[test]
    fn recheck_unavailable_proceeds_held_stops() {
        let _g = knobs("0");
        let held = Rig::new("held");
        let (_st, guard) = reclaim::try_hold_restore_lease(&held.dir);
        finish_authority(&held.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        drop(guard);
        assert!(held.calls().is_empty(), "Held 인데 계획/복원을 돌렸다: {:?}", held.calls());
        assert_eq!(held.n8(), 1);
        let it = held.daemon.feed_items.lock().unwrap().last().cloned().unwrap();
        assert_eq!(it.kind, "error");
        assert!(it.body.ends_with("원인: LEASE_HELD."), "{}", it.body);

        let unav = Rig::new("unav");
        std::fs::create_dir_all(unav.dir.join("phoenix").join("restore.run.lock")).unwrap();
        finish_authority(&unav.run(), last(Some(0), Some("{x")));
        assert!(unav.log().contains("restore lock probe unavailable"), "{}", unav.log());
        assert_eq!(unav.calls(), vec!["plan", "restore --auto"], "Unavailable 에서 멈췄다");
        assert_eq!(unav.n8(), 0);
    }

    /// 재확인의 시도가 다시 물러나거나 판독 불가면 N8(원인 포함)로 멈춘다 — 두 번째 재확인은 없다.
    #[test]
    fn recheck_attempt_that_retreats_again_raises_n8() {
        let _g = knobs("0");
        for (v, cause) in [("LEASE_HELD", "원인: LEASE_HELD."), ("GARBLED", "원인: 결과 파일을 읽지 못함(result_not_json).")] {
            let rig = Rig::new("again");
            rig.set("restore.verdicts", v);
            finish_authority(&rig.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
            assert_eq!(rig.calls(), vec!["plan", "restore --auto"], "{v}");
            assert_eq!(rig.n8(), 1, "{v}");
            let it = rig.daemon.feed_items.lock().unwrap().last().cloned().unwrap();
            assert!(it.body.ends_with(cause), "{v}: {}", it.body);
        }
        let rig = Rig::new("again1");
        rig.set("restore.verdicts", "EXIT1");
        finish_authority(&rig.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        assert_eq!(rig.calls(), vec!["plan", "restore --auto"]);
        assert!(rig.log().contains("[cysd] recheck attempt exit=Some(1)"), "{}", rig.log());
        assert_eq!(rig.n8(), 0);
    }

    /// 노브 0 이면 재확인하지 않고 한 줄만 남긴다(꼬리말은 '재확인한다'고 말하므로 쓰지 않는다).
    #[test]
    fn recheck_disabled_logs_and_stops() {
        let _g = knobs("0");
        std::env::set_var("CYS_AUTORESTORE_LEASE_RECHECK", "0");
        let a = Rig::new("off1");
        finish_authority(&a.run(), last(Some(0), Some("{x")));
        let b = Rig::new("off2");
        finish_authority(&b.run(), last(Some(0), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        std::env::remove_var("CYS_AUTORESTORE_LEASE_RECHECK");
        assert_eq!(a.log(), "[cysd] ambiguous result, recheck disabled (result_not_json; CYS_AUTORESTORE_LEASE_RECHECK=0)\n");
        assert_eq!(b.log(), "[cysd] LEASE_HELD, recheck disabled (CYS_AUTORESTORE_LEASE_RECHECK=0)\n");
        assert!(a.calls().is_empty() && b.calls().is_empty());
    }

    /// exit ≠ 0 은 결과 파일이 무엇이든 오늘의 길이다(재확인 0 · 복원 로그 무변화).
    #[test]
    fn nonzero_exit_keeps_todays_path() {
        let _g = knobs("0");
        let rig = Rig::new("nz");
        finish_authority(&rig.run(), last(Some(1), Some(r#"{"phoenix_restore":"LEASE_HELD","exit":0}"#)));
        finish_authority(&rig.run(), LastAttempt { exit: None, result: None, channel: false });
        assert!(rig.calls().is_empty());
        assert_eq!(rig.log(), "");
    }

    // ── 계획 호출 (r1 §5 · §10-2 gate 2 실스폰) ──

    fn plan(rig: &Rig, mode: &str) -> PlanOutcome {
        rig.set("plan.mode", mode);
        call_plan(&rig.run(), "test", 0)
    }

    #[test]
    fn plan_consistent_empty_permits_skip() {
        let _g = knobs("0");
        let rig = Rig::new("pe");
        let o = plan(&rig, "empty");
        assert_eq!(o, PlanOutcome::Empty);
        let log = rig.log();
        assert!(log.contains("===== phoenix plan (test) outcome=Empty =====\nplan log line before\nphoenix-plan/1 "), "{log}");
    }

    #[test]
    fn plan_failures_are_not_empty() {
        let _g = knobs("0");
        let rig = Rig::new("pf");
        assert_eq!(plan(&rig, "crash"), PlanOutcome::Unobtainable(PlanFailure::Exit(1)));
        assert_eq!(plan(&rig, "exit2"), PlanOutcome::Unobtainable(PlanFailure::Exit(2)));
        assert_eq!(plan(&rig, "exit6"), PlanOutcome::Unobtainable(PlanFailure::Exit(6)));
        assert_eq!(plan(&rig, "silent"), PlanOutcome::Unobtainable(PlanFailure::NoOutput));
        assert_eq!(plan(&rig, "two"), PlanOutcome::Unobtainable(PlanFailure::Garbled("multiple-framed-lines")));
        assert_eq!(plan(&rig, "skew"), PlanOutcome::Unobtainable(PlanFailure::ProtocolMismatch("2".into())));
        assert_eq!(plan(&rig, "signal"), PlanOutcome::Unobtainable(PlanFailure::Signal));
        assert_eq!(plan(&rig, "targets"), PlanOutcome::Targets(vec!["worker-2".into()]));
    }

    #[test]
    fn plan_missing_interpreter_or_script_is_not_empty() {
        let _g = knobs("0");
        let rig = Rig::new("pm");
        let mut run = rig.run();
        run.program = "/nonexistent/cys-test/python3";
        assert!(matches!(call_plan(&run, "test", 0), PlanOutcome::Unobtainable(PlanFailure::SpawnFailed(_))));
        let missing = rig.dir.join("no-such-phoenix.py");
        let mut run = rig.run();
        run.script = missing.as_path();
        assert_eq!(call_plan(&run, "test", 1), PlanOutcome::Unobtainable(PlanFailure::Exit(2)));
    }

    /// 출력 파일을 만들 수 없으면 계획을 **띄우지 않는다**(Unobtainable · 스크립트 호출 0).
    #[test]
    fn plan_output_file_failure_spawns_nothing() {
        let _g = knobs("0");
        let rig = Rig::new("pof");
        let notdir = rig.dir.join("a-file");
        std::fs::write(&notdir, b"x").unwrap();
        let mut run = rig.run();
        run.rdir = Some(notdir.as_path());
        let o = call_plan(&run, "test", 0);
        assert!(matches!(&o, PlanOutcome::Unobtainable(PlanFailure::SpawnFailed(m)) if m.starts_with("plan output file:")), "{o:?}");
        assert!(rig.calls().is_empty());
    }

    /// ★plan_timeout_is_not_empty — 상한(시험 이음매 2 s)에서 Timeout 이고 자식은 거두어졌다(pid 가 사라졌다).
    /// 상한이 사라지면 호출이 영원히 막히므로 다른 스레드에서 부르고 기다림에 백스톱을 둔다(막힘 = 실패).
    #[test]
    fn plan_timeout_is_not_empty() {
        let _g = knobs("0");
        std::env::set_var("CYS_PHOENIX_PLAN_TIMEOUT_MS", "2000");
        let rig = std::sync::Arc::new(Rig::new("pt"));
        rig.set("plan.mode", "block");
        let (tx, rx) = std::sync::mpsc::channel();
        let r2 = rig.clone();
        std::thread::spawn(move || {
            let _ = tx.send(call_plan(&r2.run(), "test", 0));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(60)); // wallclock: guard hang if the plan bound is gone
        std::env::remove_var("CYS_PHOENIX_PLAN_TIMEOUT_MS");
        if got.is_err() {
            // 막힌 계획 자식을 남기지 않는다(그 뒤 call_plan 은 자식 종료를 보고 돌아온다).
            if let Some(pid) = std::fs::read_to_string(rig.dir.join("plan.pid")).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        let o = got.expect("call_plan did not return: the plan bound did not fire");
        assert_eq!(o, PlanOutcome::Unobtainable(PlanFailure::Timeout));
        let pid: i32 = std::fs::read_to_string(rig.dir.join("plan.pid")) // wallclock: guard python start inside the 2 s plan bound
            .expect("the blocked plan wrote its pid")
            .trim()
            .parse()
            .unwrap();
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        assert!(!alive, "timed-out plan pid {pid} still exists (not reaped)");
    }
}

// ★(0.14.56 PHX-IMPL S5) 사용자 스크립트 훅 — 가짜 phoenix(계획·authority) + 가짜 사용자 스크립트(python)로 실제 스폰한다.
#[cfg(all(test, unix))]
mod hook_tests {
    use super::phoenix_s4_tests::{knobs, Rig};
    use super::*;
    use crate::phoenix_plan::Prerestore;

    /// 사용자 스크립트 — allow 파일이 검증한 바이트로 보고 사본으로 돈다. 동작은 `FAKE_DIR/hook.mode`.
    const HOOK: &str = r#"import json, os, subprocess, sys, threading, time
d = os.environ["FAKE_DIR"]
def cfg(name, default):
    p = os.path.join(d, name)
    return open(p).read().strip() if os.path.exists(p) else default
mode = cfg("hook.mode", "ok")
with open(os.path.join(d, "calls.txt"), "a") as f:
    f.write("hook " + mode + "\n")
with open(os.path.join(d, "hook-env.json"), "w") as f:
    json.dump({k: os.environ.get(k) for k in ("PHOENIX_RESULT_FILE", "CYS_PHOENIX_HOOK", "PYTHONUNBUFFERED", "CYS_NO_AUTOSTART")}, f)
with open(os.path.join(d, "hook-argv.json"), "w") as f:
    json.dump(sys.argv, f)
def released():
    return os.path.exists(os.path.join(d, "release"))
if mode == "ok":
    print("HOOK-MARKER-OUTPUT")
    sys.exit(0)
if mode.startswith("exit"):
    print("hook exiting")
    sys.exit(int(mode[4:]))
with open(os.path.join(d, "hook.pid"), "w") as f:
    f.write(str(os.getpid()))
if mode == "silent":
    threading.Event().wait()
elif mode == "chatty":
    while True:
        print("tick", flush=True)
        time.sleep(0.2)
elif mode == "release":
    print("HOOK-EARLY-MARKER", flush=True)
    while not released():
        time.sleep(0.05)
    print("HOOK-LATE-MARKER")
elif mode == "grandchild":
    p = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(120)", d], stdin=subprocess.DEVNULL)
    with open(os.path.join(d, "grandchild.pid"), "w") as f:
        f.write(str(p.pid))
    while not released():
        time.sleep(0.05)
sys.exit(0)
"#;

    const OBS_1300: &str = r#"{"restore_outer_s":1300,"restore_unit_s":69,"restore_units":19,"restore_budget_source":"javis_budget"}"#;

    fn hook_knobs() -> std::sync::MutexGuard<'static, ()> {
        let g = knobs("0");
        for k in [
            "CYS_PHOENIX_HOOK_STALL_MS",
            "CYS_PHOENIX_HOOK_TIMEOUT_MS",
            "CYS_PHOENIX_HOOK_STALL_S",
            "CYS_PHOENIX_HOOK_TIMEOUT_S",
            "PHOENIX_RESULT_FILE",
            "CYS_LOCAL_DIR",
            "CYS_PHOENIX_SCRIPT",
        ] {
            std::env::remove_var(k);
        }
        g
    }

    fn user_script(rig: &Rig, body: &str) -> Prerestore {
        use sha2::{Digest, Sha256};
        let p = rig.dir.join("user-hook.py");
        std::fs::write(&p, body).unwrap();
        let sha: String = Sha256::digest(body.as_bytes()).iter().map(|x| format!("{x:02x}")).collect();
        Prerestore::Run { path: p.to_string_lossy().into_owned(), sha256: sha, bytes: body.as_bytes().to_vec() }
    }

    fn boot(rig: &Rig) {
        let pre = user_script(rig, HOOK);
        prerestore_then_authority(&rig.run(), Some(rig.rdir.as_path()), pre);
    }

    /// 훅 단계를 다른 스레드에서 돌린다(상한이 사라지면 영원히 막히므로 — 기다림은 호출자가 백스톱으로 묶는다).
    fn hook_on_thread(rig: &std::sync::Arc<Rig>) -> std::sync::mpsc::Receiver<HookNext> {
        let (tx, rx) = std::sync::mpsc::channel();
        let r = rig.clone();
        std::thread::spawn(move || {
            let Prerestore::Run { path, sha256, bytes } = user_script(&r, HOOK) else { unreachable!() };
            let _ = tx.send(run_prerestore_hook(&r.run(), Some(r.rdir.as_path()), &path, &sha256, &bytes));
        });
        rx
    }

    fn post_call(rig: &Rig) -> String {
        format!("plan --compare-plan {}", rig.rdir.join("plan-pre.out").display())
    }

    fn feed(rig: &Rig) -> Vec<(String, String, String)> {
        rig.daemon.feed_items.lock().unwrap().iter().map(|i| (i.kind.clone(), i.title.clone(), i.body.clone())).collect()
    }

    fn notice(rig: &Rig, title_part: &str) -> Option<(String, String)> {
        feed(rig).into_iter().find(|(_, t, _)| t.contains(title_part)).map(|(k, _, b)| (k, b))
    }

    /// 파일이 생길 때까지 기다린다(사건) — 백스톱은 막힘 방지일 뿐 판정이 아니다.
    fn wait_for_file(p: &std::path::Path) -> bool {
        for _ in 0..600 {
            // wallclock: guard hang — the hook writes this file at its own start
            if p.exists() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    // ── AT1 · 경로 ──

    /// ★AT1 hook_output_reaches_restore_log — 훅 출력이 머리말 아래 복원 로그에 있고, 훅 뒤 계획이 certified Empty 이고
    /// 잠금이 비었으니 authority 를 건너뛴다. 실행된 것은 원본 경로가 아니라 검증된 바이트의 사본이다.
    #[test]
    fn hook_output_reaches_restore_log() {
        let _g = hook_knobs();
        let rig = Rig::new("at1");
        rig.set("plan.mode", "targets");
        rig.set("plan.post.mode", "empty");
        let pre = user_script(&rig, HOOK);
        let Prerestore::Run { path, sha256, .. } = pre.clone() else { unreachable!() };
        prerestore_then_authority(&rig.run(), Some(rig.rdir.as_path()), pre);
        assert_eq!(rig.calls(), vec!["plan".to_string(), "hook ok".into(), post_call(&rig)]);
        let log = rig.log();
        let header = format!("===== phoenix hook {path} sha256={} =====", &sha256[..16]);
        let at = log.find(&header).unwrap_or_else(|| panic!("no hook header: {log}"));
        assert!(log[at..].contains("HOOK-MARKER-OUTPUT"), "{log}");
        assert!(log.contains("===== phoenix hook end: exit=0 ====="), "{log}");
        assert!(log.contains("내장 복원을 건너뛴다"), "{log}");
        assert!(feed(&rig).is_empty(), "{:?}", feed(&rig));
        let copy = rig.script.with_file_name("javis_phoenix.py.user");
        assert_eq!(std::fs::read(&copy).unwrap(), HOOK.as_bytes());
        // K8 (r1 §7-2): argv 벡터 — 사본 · --socket S · restore --auto. 셸도 문자열 조립도 없다.
        let argv: Vec<String> = serde_json::from_str(&std::fs::read_to_string(rig.dir.join("hook-argv.json")).unwrap()).unwrap();
        let sock = rig.run().socket.to_string();
        assert_eq!(argv, vec![copy.to_string_lossy().into_owned(), "--socket".into(), sock, "restore".into(), "--auto".into()]);
    }

    /// ★r1 §7-2 (S5 R1-2) — 해시한 뒤 원본이 바뀌어도 바뀐 파일은 **돌지 않는다**: 데몬은 해시한 그 바이트의 사본을 돌린다.
    #[test]
    fn swapped_source_after_hashing_is_never_executed() {
        let _g = hook_knobs();
        let rig = Rig::new("toctou");
        rig.set("plan.post.mode", "empty");
        let pre = user_script(&rig, HOOK);
        let Prerestore::Run { path, .. } = pre.clone() else { unreachable!() };
        std::fs::write(
            &path,
            "import os\nopen(os.path.join(os.environ['FAKE_DIR'], 'calls.txt'), 'a').write('hook swapped\\n')\nprint('SWAPPED-SOURCE-RAN')\n",
        )
        .unwrap();
        prerestore_then_authority(&rig.run(), Some(rig.rdir.as_path()), pre);
        assert_eq!(rig.calls(), vec!["plan".to_string(), "hook ok".into(), post_call(&rig)], "the swapped source ran");
        assert!(!rig.log().contains("SWAPPED-SOURCE-RAN") && rig.log().contains("HOOK-MARKER-OUTPUT"), "{}", rig.log());
    }

    /// ★C1 — 결정이 None 이면 오늘의 경로 그대로(복원 로그 3줄 · authority 한 번 · 통지 0). Refused 는 한 줄을 더하고 같은 경로.
    #[test]
    fn no_hook_and_refused_hook_take_todays_path() {
        let _g = hook_knobs();
        let rig = Rig::new("c1hook");
        prerestore_then_authority(&rig.run(), Some(rig.rdir.as_path()), Prerestore::None);
        assert_eq!(rig.calls(), vec!["restore --auto"]);
        let log = rig.log();
        assert_eq!(log.lines().count(), 3, "{log:?}");
        assert!(feed(&rig).is_empty());
        let r = Rig::new("refused");
        prerestore_then_authority(&r.run(), Some(r.rdir.as_path()), Prerestore::Refused { path: "/u/h.py".into(), reason: "sha256_mismatch" });
        assert_eq!(r.calls(), vec!["restore --auto"]);
        assert!(r.log().starts_with("===== phoenix hook refused: /u/h.py (sha256_mismatch) — 내장 복원만 실행 =====\n"), "{}", r.log());
        assert!(feed(&r).is_empty());
    }

    /// 실제 판독 경로 — allow 파일은 `CYS_LOCAL_DIR/phoenix-allow.sha256`. 없으면 None, default 줄과 바이트가 맞으면 Run,
    /// 목록에 없는 선택자는 Refused.
    #[test]
    fn read_prerestore_reads_the_local_allow_file() {
        let _g = hook_knobs();
        let rig = Rig::new("allow");
        let local = rig.dir.join("local");
        std::fs::create_dir_all(&local).unwrap();
        std::env::set_var("CYS_LOCAL_DIR", &local);
        let none = read_prerestore();
        let Prerestore::Run { path, sha256, .. } = user_script(&rig, HOOK) else { unreachable!() };
        std::fs::write(local.join("phoenix-allow.sha256"), format!("default {sha256}  {path}\n")).unwrap();
        let run = read_prerestore();
        std::env::set_var("CYS_PHOENIX_SCRIPT", rig.dir.join("other.py"));
        let refused = read_prerestore();
        std::env::remove_var("CYS_PHOENIX_SCRIPT");
        std::env::remove_var("CYS_LOCAL_DIR");
        assert_eq!(none, Prerestore::None);
        assert!(matches!(&run, Prerestore::Run { path: p, .. } if *p == path), "{run:?}");
        assert!(matches!(refused, Prerestore::Refused { reason: "not_in_allow_file", .. }));
    }

    /// 디스크 폴백(추출 트리 없음)이면 훅을 돌리지 않는다 — N1(원인) 뒤 authority.
    #[test]
    fn disk_fallback_runs_no_hook() {
        let _g = hook_knobs();
        let rig = Rig::new("nofe");
        prerestore_then_authority(&rig.run(), None, user_script(&rig, HOOK));
        assert_eq!(rig.calls(), vec!["restore --auto"]);
        let (kind, body) = notice(&rig, "스크립트가 실패했습니다").expect("N1");
        assert_eq!(kind, "warn");
        assert!(body.contains("no extraction tree (disk fallback)"), "{body}");
    }

    // ── D4 (r2 §6-3 · §9) ──

    /// ★D4-a — 조용히 멈춘 훅은 **정지 상한**이 끝낸다(복원 로그를 열 수 없어도 — 측정 대상은 훅 출력 파일이다).
    /// 벽이 끝낸다면 정지 탐지기가 없는 것이고 이 검체는 실패한다(r2 §6-3(3)).
    #[test]
    fn silent_hang_ends_by_stall_without_restore_log() {
        let _g = hook_knobs();
        std::env::set_var("CYS_PHOENIX_HOOK_STALL_MS", "1000");
        std::env::set_var("CYS_PHOENIX_HOOK_TIMEOUT_MS", "30000");
        let rig = std::sync::Arc::new(Rig::new("d4a"));
        std::fs::create_dir_all(&rig.log).unwrap(); // 복원 로그 자리가 디렉터리 — 열 수 없다
        rig.set("hook.mode", "silent");
        rig.set("plan.post.mode", "empty");
        let rx = hook_on_thread(&rig);
        let got = rx.recv_timeout(std::time::Duration::from_secs(120)); // wallclock: guard hang if no bound ends the hook
        std::env::remove_var("CYS_PHOENIX_HOOK_STALL_MS");
        std::env::remove_var("CYS_PHOENIX_HOOK_TIMEOUT_MS");
        if got.is_err() {
            rig.kill_ours("hook.pid");
        }
        assert_eq!(got.expect("the hook phase did not return"), HookNext::Skip);
        let (kind, body) = notice(&rig, "멈춰서 중단했습니다").expect("N2");
        assert_eq!(kind, "warn");
        assert!(notice(&rig, "멈춰서 중단했습니다 (stall)").is_some(), "the wall, not the stall, ended the hang: {body}");
        assert!(body.contains("`stall` 상한"), "{body}");
    }

    /// ★D4-b — 훅 출력은 훅이 **살아 있는 동안** 복원 로그에 덧붙는다(끝난 뒤 한 번 복사가 아니다).
    #[test]
    fn hook_output_reaches_restore_log_incrementally() {
        let _g = hook_knobs();
        let rig = std::sync::Arc::new(Rig::new("d4b"));
        rig.set("hook.mode", "release");
        rig.set("plan.post.mode", "empty");
        let rx = hook_on_thread(&rig);
        let mut seen_while_alive = false;
        for _ in 0..400 {
            // wallclock: guard hang — the hook waits for the release file, so it is alive for this whole loop
            if rig.log().contains("HOOK-EARLY-MARKER") {
                seen_while_alive = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        rig.set("release", "1");
        let got = rx.recv_timeout(std::time::Duration::from_secs(60)); // wallclock: guard hang
        if got.is_err() {
            rig.kill_ours("hook.pid");
        }
        assert_eq!(got.expect("hook phase did not return"), HookNext::Skip);
        assert!(seen_while_alive, "the hook's output reached the restore log only after it ended: {}", rig.log());
        assert!(rig.log().contains("HOOK-LATE-MARKER"));
    }

    /// ★D4-c — 출력 파일을 만들 수 없으면 훅을 **띄우지 않는다**(정지 탐지기 없이 돌지 않는다): N1 · authority.
    #[test]
    fn hook_not_run_when_output_file_fails() {
        let _g = hook_knobs();
        let rig = Rig::new("d4c");
        std::fs::create_dir_all(rig.rdir.join("hook-0.out")).unwrap();
        boot(&rig);
        assert_eq!(rig.calls(), vec!["plan", "restore --auto"], "the hook ran without its output file");
        let (_, body) = notice(&rig, "스크립트가 실패했습니다").expect("N1");
        assert!(body.contains("hook output file"), "{body}");
    }

    /// ★D4-d — 벽이 이 로스터의 예산보다 짧으면 훅 **앞에서** 로그에 남는다(노브 1800 · 예산 2000). 예산이 덮이면 남지 않는다.
    #[test]
    fn wall_below_restore_budget_is_logged() {
        let _g = hook_knobs();
        std::env::set_var("CYS_PHOENIX_HOOK_TIMEOUT_S", "1800");
        let below = Rig::new("d4d1");
        below.set("plan.observed", r#"{"restore_outer_s":2000,"restore_unit_s":69,"restore_units":29,"restore_budget_source":"javis_budget"}"#);
        below.set("plan.post.mode", "empty");
        boot(&below);
        let covered = Rig::new("d4d2");
        covered.set("plan.observed", OBS_1300);
        covered.set("plan.post.mode", "empty");
        boot(&covered);
        std::env::remove_var("CYS_PHOENIX_HOOK_TIMEOUT_S");
        let log = below.log();
        let line = "[cysd] hook wall bound 1800 s is below this roster's restore budget 2000 s (29 units)";
        let (at_line, at_hook) = (log.find(line), log.find("===== phoenix hook /"));
        assert!(at_line.is_some() && at_line < at_hook, "{log}");
        assert!(notice(&below, "시간 상한").is_none(), "a knob wall is logged, not loud");
        assert!(!covered.log().contains("is below"), "{}", covered.log());
        assert!(covered.log().contains("covers this roster's restore budget 1300 s (19 units) plus one unit (69 s)"), "{}", covered.log());
    }

    /// ★D4′ (CEO d34b1099 §4 ⒜⒝) — 기본 벽이 3600 에서 잘리면(52 단위) 훅 앞에서 **크게**(통지) 알리고, W·X·U 는
    /// 계획 산출물(훅 앞 계획 출력)과 그 머리말에 실린다. 대조: 1300 s 로스터는 1800 · 조용.
    #[test]
    fn d4_prime_cap_binds_is_loud_before_the_hook_and_in_the_plan_artifact() {
        let _g = hook_knobs();
        let capped = Rig::new("cap");
        capped.set("plan.observed", r#"{"restore_outer_s":3557,"restore_unit_s":68,"restore_units":52,"restore_budget_source":"javis_budget"}"#);
        capped.set("plan.post.mode", "empty");
        boot(&capped);
        let (kind, body) = notice(&capped, "시간 상한이 이 로스터의 복원 예산을 덮지 못합니다").expect("loud notice");
        assert_eq!(kind, "warn");
        assert!(body.contains("상한 3600초") && body.contains("3557초(52단위)") && body.contains("한 단위(68초)"), "{body}");
        let log = capped.log();
        let at_sentence = log.find("hook wall bound 3600 s is less than one unit (68 s) above this roster's restore budget 3557 s (52 units)");
        assert!(at_sentence.is_some() && at_sentence < log.find("===== phoenix hook /"), "{log}");
        assert!(log.contains("===== phoenix plan (pre-hook · wall=3600s budget=3557s units=52) outcome="), "{log}");
        let artifact = std::fs::read_to_string(capped.rdir.join("plan-pre.out")).unwrap();
        let wl = artifact.lines().find(|l| l.starts_with(phoenix_plan::HOOK_WALL_PREFIX)).expect("W/X/U line in the plan artifact");
        let v: serde_json::Value = serde_json::from_str(&wl[phoenix_plan::HOOK_WALL_PREFIX.len()..]).unwrap();
        assert_eq!((v["wall_s"].as_u64(), v["restore_outer_s"].as_u64(), v["restore_units"].as_u64()), (Some(3600), Some(3557), Some(52)));
        assert_eq!(v["wall_from"], "default_capped");

        let small = Rig::new("nocap");
        small.set("plan.observed", OBS_1300);
        small.set("plan.post.mode", "empty");
        boot(&small);
        assert!(notice(&small, "시간 상한").is_none());
        let a = std::fs::read_to_string(small.rdir.join("plan-pre.out")).unwrap();
        assert!(a.contains(r#""wall_s":1800"#) && a.contains(r#""check":"ok""#), "{a}");
    }

    /// 벽은 계속 출력하는 훅을 끝낸다(정지는 넉넉하다) — N2(wall) 와 예산 문장(r2 §6-4).
    #[test]
    fn wall_ends_a_chatty_hook_with_the_budget_sentence() {
        let _g = hook_knobs();
        std::env::set_var("CYS_PHOENIX_HOOK_TIMEOUT_S", "90");
        std::env::set_var("CYS_PHOENIX_HOOK_TIMEOUT_MS", "1500");
        std::env::set_var("CYS_PHOENIX_HOOK_STALL_MS", "30000");
        let rig = std::sync::Arc::new(Rig::new("wall"));
        rig.set("hook.mode", "chatty");
        rig.set("plan.observed", OBS_1300);
        rig.set("plan.post.mode", "empty");
        let rx = hook_on_thread(&rig);
        let got = rx.recv_timeout(std::time::Duration::from_secs(60)); // wallclock: guard hang if the wall bound is gone
        for k in ["CYS_PHOENIX_HOOK_TIMEOUT_S", "CYS_PHOENIX_HOOK_TIMEOUT_MS", "CYS_PHOENIX_HOOK_STALL_MS"] {
            std::env::remove_var(k);
        }
        if got.is_err() {
            rig.kill_ours("hook.pid");
        }
        assert_eq!(got.expect("hook phase did not return"), HookNext::Skip);
        let (_, body) = notice(&rig, "멈춰서 중단했습니다 (wall)").expect("N2 (wall)");
        assert!(body.ends_with("이 로스터의 복원 예산(1300초, 19단위)이 상한보다 깁니다."), "{body}");
    }

    // ── 결과 → 통지 (r1 §7-4 · r2 §6-4) ──

    /// ★AT3 — 문법 오류인 스크립트(exit 1)는 N1(종료코드) 뒤 authority.
    #[test]
    fn hook_syntax_error_falls_back_with_notice() {
        let _g = hook_knobs();
        let rig = Rig::new("at3");
        let bad = "def (:\n";
        let pre = user_script(&rig, bad);
        prerestore_then_authority(&rig.run(), Some(rig.rdir.as_path()), pre);
        assert_eq!(rig.calls(), vec!["plan", "restore --auto"]);
        let (_, body) = notice(&rig, "스크립트가 실패했습니다").expect("N1");
        assert!(body.contains("종료코드 `1` 로 끝났습니다"), "{body}");
    }

    /// exit 5 · 6 은 사람 확인 — N3(error) · 이번 부팅은 authority 도 돌리지 않는다.
    #[test]
    fn hook_exit_5_or_6_stops_the_boot() {
        let _g = hook_knobs();
        for (code, name) in [(5, "BREAKER_OPEN"), (6, "CORRUPT/identity")] {
            let rig = Rig::new("n3");
            rig.set("hook.mode", &format!("exit{code}"));
            boot(&rig);
            assert_eq!(rig.calls(), vec!["plan".to_string(), format!("hook exit{code}")], "{code}");
            let (kind, body) = notice(&rig, "사람 확인이 필요한 상태").expect("N3");
            assert_eq!(kind, "error");
            assert!(body.contains(&format!("종료코드 `{code}` (`{name}`)")), "{body}");
        }
    }

    /// 훅 뒤 계획: Targets ⇒ N4 · Uncertified(축소 · 증명 없는 묘비) ⇒ N6 · N6b · 판독 불가 ⇒ N5 — 모두 authority.
    #[test]
    fn post_plan_outcomes_route_to_notices_and_the_authority() {
        let _g = hook_knobs();
        let t = Rig::new("n4");
        t.set("plan.post.mode", "targets");
        boot(&t);
        assert_eq!(t.calls(), vec!["plan".to_string(), "hook ok".into(), post_call(&t), "restore --auto".into()]);
        assert_eq!(notice(&t, "복원되지 않은 역할이 있어").expect("N4").1, "남아 있던 역할: `worker-2`.");

        let u = Rig::new("n6");
        u.set("plan.post.mode", "uncertified");
        u.set("plan.reasons", "liveness_unknown;roster_shrunk_across_hook:worker-2,worker-3;tombstoned_across_hook_unproven:cso");
        boot(&u);
        assert_eq!(u.calls().last().map(String::as_str), Some("restore --auto"));
        assert!(notice(&u, "복원 대상 목록에서 역할을 지웠습니다").expect("N6").1.contains("`worker-2, worker-3`"));
        assert!(notice(&u, "데몬 기록에 없는 폐역").expect("N6b").1.contains("`cso`"));

        let x = Rig::new("n5");
        x.set("plan.post.mode", "crash");
        boot(&x);
        assert_eq!(x.calls().last().map(String::as_str), Some("restore --auto"));
        assert!(notice(&x, "복원 계획을 확인하지 못해").expect("N5").1.starts_with("원인: `exit 1`."));
    }

    /// 훅 앞 계획을 얻지 못해도 훅은 돈다 — 기준선이 없으니 훅 뒤 계획 없이 N5(baseline) · authority, 비교도 없다고 적는다.
    #[test]
    fn pre_plan_unobtainable_runs_the_hook_then_baseline_n5() {
        let _g = hook_knobs();
        let rig = Rig::new("n5b");
        rig.set("plan.mode", "crash");
        boot(&rig);
        assert_eq!(rig.calls(), vec!["plan", "hook ok", "restore --auto"]);
        assert!(notice(&rig, "복원 계획을 확인하지 못해").expect("N5").1.starts_with("원인: `사전 계획(baseline): exit 1`."));
        assert!(rig.log().contains("no comparison with the restore budget"), "{}", rig.log());
    }

    /// 훅 뒤 계획이 Empty 여도 복원 잠금이 잡혀 있으면 건너뛰지 않는다(r2 §5-2).
    #[test]
    fn post_empty_with_a_held_lock_runs_the_authority() {
        let _g = hook_knobs();
        let rig = Rig::new("held");
        rig.set("plan.post.mode", "empty");
        let (_st, guard) = reclaim::try_hold_restore_lease(&rig.dir);
        boot(&rig);
        drop(guard);
        assert_eq!(rig.calls().last().map(String::as_str), Some("restore --auto"));
        assert!(rig.log().contains("계획은 비었지만 Uncertified([\"restore_lock_held\"])"), "{}", rig.log());
    }

    // ── hook.run.lock (r1 §7-2 · r2 §5-2 · N7) ──

    /// 이전 부팅의 훅이 `hook.run.lock` 을 쥐고 있으면 D 뒤에도 쥐고 있을 때 N7 · 이번 부팅은 아무것도 띄우지 않는다.
    #[test]
    fn previous_hook_alive_stops_the_boot() {
        let _g = hook_knobs();
        let rig = Rig::new("n7");
        let held = reclaim::hold_named_lock_for_child(&rig.dir, "hook.run.lock").expect("test holds the lock");
        boot(&rig);
        drop(held);
        assert!(rig.calls().is_empty(), "{:?}", rig.calls());
        let (kind, body) = notice(&rig, "아직 실행 중입니다").expect("N7");
        assert_eq!(kind, "error");
        assert!(body.starts_with("`hook.run.lock` 을 쥔 프로세스가 0초 뒤에도 남아 있습니다."), "{body}");
        // 헤드 재정(R1-1 조건 2): 원인과 처방을 한 문장으로 — 표준입력을 물려받은 도우미 · 끝내고 stdin 을 돌려 띄운다.
        assert!(body.contains(&format!("남아 있습니다. {N7_CAUSE_AND_REMEDY} 두 복원이")), "{body}");
        assert!(N7_CAUSE_AND_REMEDY.contains("stdin") && N7_CAUSE_AND_REMEDY.contains("</dev/null") && N7_CAUSE_AND_REMEDY.contains("DEVNULL"));
        assert!(N7_CAUSE_AND_REMEDY.ends_with('.') && N7_CAUSE_AND_REMEDY.matches('.').count() == 1, "one sentence");
    }

    /// ★헤드 재정 R1-1 조건 1 — allow 파일이 없는 기본 사용자는 N7 관측에도 표준입력 잠금 전달에도 닿지 않는다: 남이
    /// `hook.run.lock` 을 쥐고 있어도 오늘의 경로 그대로 authority 가 돌고(N7 0), 데몬은 그 잠금 파일을 만들지도 않는다.
    #[test]
    fn default_boot_never_reaches_n7_or_the_stdin_carrier() {
        let _g = hook_knobs();
        let fresh = Rig::new("defnolock");
        let local = fresh.dir.join("local");
        std::fs::create_dir_all(&local).unwrap();
        std::env::set_var("CYS_LOCAL_DIR", &local);
        let pre = read_prerestore();
        prerestore_then_authority(&fresh.run(), Some(fresh.rdir.as_path()), pre.clone());
        let held = Rig::new("defheld");
        let lock = reclaim::hold_named_lock_for_child(&held.dir, "hook.run.lock").expect("test holds the lock");
        prerestore_then_authority(&held.run(), Some(held.rdir.as_path()), read_prerestore());
        drop(lock);
        std::env::remove_var("CYS_LOCAL_DIR");
        assert_eq!(pre, Prerestore::None);
        assert_eq!(fresh.calls(), vec!["restore --auto"]);
        assert!(!fresh.dir.join("phoenix").join("hook.run.lock").exists(), "a default boot created hook.run.lock");
        assert_eq!(held.calls(), vec!["restore --auto"], "a held hook.run.lock stopped a boot that has no allow file");
        assert!(notice(&held, "아직 실행 중입니다").is_none() && feed(&held).is_empty(), "{:?}", feed(&held));
    }

    /// 잠금은 훅의 수명이다 — 훅이 사는 동안 Held, 끝난 뒤 Free(데몬은 사본을 쥐지 않는다).
    #[test]
    fn hook_holds_hook_run_lock_for_its_life() {
        let _g = hook_knobs();
        let rig = std::sync::Arc::new(Rig::new("lock"));
        rig.set("hook.mode", "release");
        rig.set("plan.post.mode", "empty");
        let rx = hook_on_thread(&rig);
        let started = wait_for_file(&rig.dir.join("hook.pid"));
        let during = reclaim::probe_restore_lock(&rig.dir, "hook.run.lock");
        rig.set("release", "1");
        let got = rx.recv_timeout(std::time::Duration::from_secs(60)); // wallclock: guard hang
        if got.is_err() {
            rig.kill_ours("hook.pid");
        }
        got.expect("hook phase did not return");
        assert!(started);
        assert_eq!(during, reclaim::LeaseState::Held, "the hook did not hold hook.run.lock");
        assert_eq!(reclaim::probe_restore_lock(&rig.dir, "hook.run.lock"), reclaim::LeaseState::Free);
    }

    // ── R1-3 · R1-9 (S4 carries) ──

    /// ★R1-3 — 데몬의 환경에 `PHOENIX_RESULT_FILE` 이 있어도 훅·두 계획·채널 없는 authority 시도는 그것을 받지 않는다.
    /// 훅은 `CYS_PHOENIX_HOOK=1` · `PYTHONUNBUFFERED=1` 을 받는다.
    #[test]
    fn result_file_channel_never_leaks_to_hook_plans_or_channelless_attempts() {
        let _g = hook_knobs();
        let rig = Rig::new("r13");
        let leak = rig.dir.join("leak.json");
        std::env::set_var("PHOENIX_RESULT_FILE", &leak);
        rig.set("plan.post.mode", "targets");
        boot(&rig);
        let mut run = rig.run();
        run.rdir = None;
        let channelless = run_attempt_with_result(&run, 0);
        std::env::remove_var("PHOENIX_RESULT_FILE");
        let env: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(rig.dir.join("hook-env.json")).unwrap()).unwrap();
        assert_eq!(env["PHOENIX_RESULT_FILE"], serde_json::Value::Null, "{env}");
        assert_eq!((env["CYS_PHOENIX_HOOK"].as_str(), env["PYTHONUNBUFFERED"].as_str(), env["CYS_NO_AUTOSTART"].as_str()), (Some("1"), Some("1"), Some("1")));
        let plans = std::fs::read_to_string(rig.dir.join("plan-env.txt")).unwrap();
        assert_eq!(plans, "-\n-\n", "a plan saw the daemon's PHOENIX_RESULT_FILE");
        let attempts = std::fs::read_to_string(rig.dir.join("result-env.txt")).unwrap();
        let lines: Vec<&str> = attempts.lines().collect();
        assert!(lines[0].ends_with("result-0.json") && !lines[0].contains("leak"), "{attempts}");
        assert_eq!(lines.last(), Some(&"-"), "a channel-less attempt inherited the daemon's variable");
        assert!(!channelless.channel);
        assert!(!leak.exists());
    }

    /// ★R1-9 — 훅 앞·훅 뒤·재확인 계획은 서로 다른 파일이다: 재확인이 훅 앞 기준선(과 그 W·X·U 줄)을 덮지 않는다.
    #[test]
    fn pre_post_and_recheck_plans_use_distinct_files() {
        let _g = hook_knobs();
        let rig = Rig::new("r19");
        rig.set("plan.post.mode", "targets");
        rig.set("restore.verdicts", "NOFILE");
        boot(&rig);
        assert_eq!(
            rig.calls(),
            vec!["plan".to_string(), "hook ok".into(), post_call(&rig), "restore --auto".into(), "plan".into(), "restore --auto".into()]
        );
        let pre = std::fs::read_to_string(rig.rdir.join("plan-pre.out")).unwrap();
        assert!(pre.contains(phoenix_plan::HOOK_WALL_PREFIX), "the recheck overwrote the pre-hook plan: {pre}");
        assert!(rig.rdir.join("plan-post.out").exists() && rig.rdir.join("plan-0.out").exists());
        assert_eq!(rig.n8(), 1);
    }

    // ── D1 (r2 §6-1) ──

    /// ★D1-a — 훅이 사는 동안만 restore root 로 등록되고, 두 계획(훅 앞 · 훅 뒤)을 띄우는 순간에는 등록이 없다.
    #[test]
    fn restore_root_dropped_before_post_plan() {
        let _g = hook_knobs();
        let rig = std::sync::Arc::new(Rig::new("d1a"));
        rig.set("hook.mode", "release");
        rig.set("plan.post.mode", "empty");
        let rx = hook_on_thread(&rig);
        let started = wait_for_file(&rig.dir.join("hook.pid"));
        let during = rig.daemon.restore_roots.lock().unwrap().len();
        rig.set("release", "1");
        let got = rx.recv_timeout(std::time::Duration::from_secs(60)); // wallclock: guard hang
        if got.is_err() {
            rig.kill_ours("hook.pid");
        }
        assert_eq!(got.expect("hook phase did not return"), HookNext::Skip);
        assert!(started);
        assert_eq!(during, 1, "the live hook was not a restore root");
        assert_eq!(*rig.roots.lock().unwrap(), vec![0, 0], "a plan was spawned while the hook's registration was still held");
        assert_eq!(rig.daemon.restore_roots.lock().unwrap().len(), 0);
    }

    /// ★D1-b — 훅의 손자는 훅이 사는 동안에만 restore root 의 자손으로 면제된다.
    #[test]
    fn hook_grandchild_exempt_only_while_hook_lives() {
        let _g = hook_knobs();
        let rig = std::sync::Arc::new(Rig::new("d1b"));
        rig.set("hook.mode", "grandchild");
        rig.set("plan.post.mode", "empty");
        let rx = hook_on_thread(&rig);
        let ready = wait_for_file(&rig.dir.join("grandchild.pid"));
        let gpid: u32 = std::fs::read_to_string(rig.dir.join("grandchild.pid")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let during = crate::handlers::caller_in_restore_root(&rig.daemon, gpid, crate::state::peer_start_time);
        rig.set("release", "1");
        let got = rx.recv_timeout(std::time::Duration::from_secs(60)); // wallclock: guard hang
        if got.is_err() {
            rig.kill_ours("hook.pid");
        }
        got.expect("hook phase did not return");
        let after = crate::handlers::caller_in_restore_root(&rig.daemon, gpid, crate::state::peer_start_time);
        let alive = unsafe { libc::kill(gpid as i32, 0) } == 0;
        rig.kill_ours("grandchild.pid");
        assert!(ready && gpid > 1);
        assert!(during, "the hook's grandchild was not exempt while the hook lived");
        assert!(alive, "control: the grandchild outlived the hook (so 'after' tests the exemption, not its death)");
        assert!(!after, "the grandchild stayed exempt after the hook ended");
    }
}

// ★(0.14.56 PHX-IMPL S5 · r2 §6-2 D2) Windows 훅 하나의 Job — 이 맥에서는 타입 검사만 한다(실기 동작은 windows-health 런이 잰다 ·
// UNMEASURED). 손자는 Job 편입 **뒤에** 생겨야 Job 안에 든다(편입 전 창은 r2 §6-2.4 의 잔여) — 그래서 자식은 표준입력 한
// 줄을 받은 뒤에야 손자를 띄운다.
#[cfg(all(test, windows))]
mod hook_job_win_tests {
    use crate::state::HideConsole;
    use std::io::{BufRead, Write};

    const TREE: &str = "import subprocess, sys, time\nsys.stdin.readline()\np = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])\nprint(p.pid, flush=True)\ntime.sleep(60)\n";

    /// (자식, 손자 pid). 손자는 `go` 뒤에 생긴다.
    fn spawn_tree(before_go: impl FnOnce(u32)) -> (std::process::Child, u32) {
        let mut child = cys::python_command("python")
            .args(["-c", TREE])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .hide_console()
            .spawn()
            .expect("python on the runner");
        before_go(child.id());
        child.stdin.as_mut().unwrap().write_all(b"go\n").unwrap();
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        (child, line.trim().parse().expect("grandchild pid"))
    }

    fn alive(pid: u32) -> bool {
        let mut sys = sysinfo::System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true);
        sys.process(sysinfo::Pid::from_u32(pid)).is_some()
    }

    fn gone_within(pid: u32) -> bool {
        for _ in 0..100 {
            // wallclock: guard hang — TerminateJobObject is synchronous for the job's processes; this only absorbs teardown
            if !alive(pid) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }

    /// ★D2 — 훅의 Job 을 끝내면 편입 뒤 생긴 손자도 함께 끝난다.
    #[test]
    fn hook_timeout_terminates_per_hook_job_tree() {
        let mut job = None;
        let (mut child, g) = spawn_tree(|pid| job = crate::state::winjob::HookJob::create_and_assign(pid));
        let job = job.expect("per-hook job created and assigned (N9 otherwise)");
        assert!(job.terminate(), "TerminateJobObject failed");
        let _ = child.wait();
        assert!(gone_within(g), "the grandchild survived the per-hook job's termination");
    }

    /// ★D2-ctl — 대조: Job 없이 `Child::kill` 만 하면 손자는 남는다(그래서 D2 가 무엇을 재는지 드러난다).
    #[test]
    fn child_kill_alone_leaves_the_grandchild() {
        let (mut child, g) = spawn_tree(|_| {});
        let _ = child.kill();
        let _ = child.wait();
        let survived = alive(g);
        let mut sys = sysinfo::System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(g)]), true);
        if let Some(p) = sys.process(sysinfo::Pid::from_u32(g)) {
            p.kill();
        }
        assert!(survived, "control: Child::kill already ended the grandchild, so D2 measures nothing");
    }

    /// `try_assign_child` 는 실패를 돌려준다(N9 `데몬 Job` 의 탐지기) — 없는 pid 는 거짓.
    #[test]
    fn try_assign_child_reports_failure() {
        assert!(!crate::state::winjob::try_assign_child(0));
        assert!(!crate::state::winjob::try_assign_child(u32::MAX - 1));
    }
}

// ★(0.14.56 · P1 D9) master/CEO composer specimens (send conversion, pair key, Return arm, creator boot-gate carve-out) -
// test-only module; it calls only entry points that exist at 9da2418d, so applied to the pin it is the RED run.
#[cfg(test)]
mod d9_tests;

// ★(0.15.0 · S5-PINS 8/9 · H-14-A1-05-01) the daemon's lane↔pack mismatch log line — test-only module.
#[cfg(test)]
mod lane_pack_mismatch_log_tests {
    /// H-14-A1-05-01 (TESTPLAN_RULINGS OQ-H-12 (e) · appendix A-1 #5 "소켓과 팩의 부서 불일치 기록" · RULINGS HN3 · stage-5
    /// map H2 #71 "no test pin"): a daemon started with a socket of one lane and a pack of the other (a department socket
    /// with the HQ pack, or the reverse) says so in its start log, as at v0.14.56. Pinned in `async_main`: the condition —
    /// the socket side `cys::is_dept_socket(&socket_path)` (its semantics are pinned in lib.rs
    /// `is_dept_socket_detects_dept_not_main`), the pack side the pack folder's `pack-dept-` prefix (a missing name counts
    /// as HQ), the two compared with `!=` (both directions) — and the branch that writes the mismatch line with both
    /// paths. Source pin in this file's form: every needle is split with `concat!`, so this test never counts itself.
    #[test]
    fn lane_pack_mismatch_is_logged_at_start() {
        let src = include_str!("main.rs");
        let start = src.find(concat!("\nasync fn async", "_main() {")).expect("async_main 소실");
        let body = &src[start..start + 1 + src[start + 1..].find("\n}\n").expect("async_main 끝")];
        let need = |from: usize, needle: &str, what: &str| -> usize {
            from + body[from..]
                .find(needle)
                .unwrap_or_else(|| panic!("{what}: `{needle}` 소실 — 레인↔팩 불일치 기록(부록 A-1 #5)이 바뀌었다"))
        };
        let a = need(0, concat!("let is_dept = cys::is_dept", "_socket(&socket_path);"), "소켓 쪽 판정");
        let b = need(a, concat!("let pack = cys::pack::pack", "_dir();"), "팩 경로");
        let c = need(b, concat!(".map(|n| n.to_string_lossy().starts_with(\"pack-", "dept-\"))"), "팩 쪽 판정");
        let c2 = need(c, concat!(".unwrap_or(fal", "se);"), "이름 없는 팩 = 본부");
        assert!(c2 - c < 80, "팩 쪽 판정의 기본값이 그 판정에 붙어 있지 않다");
        let d = need(c2, concat!("if is_dept != pack_is", "_dept {"), "불일치 조건(양방향)");
        let e = need(d, "} else {", "일치 갈래");
        let branch = &body[d..e];
        assert!(branch.contains("eprintln!("), "불일치 갈래가 기록하지 않는다");
        assert!(
            branch.contains(concat!("\"[cysd] ⚠ 레인↔팩 ", "불일치: socket={} (dept={is_dept}) pack={} (dept={pack_is_dept})")),
            "불일치 줄의 문면이 바뀌었다"
        );
        assert!(branch.contains("socket_path.display(),") && branch.contains("pack.display()"), "불일치 줄에 소켓·팩 경로가 없다");
        assert_eq!(src.matches(concat!("if is_dept != pack_is", "_dept {")).count(), 1, "판정은 기동 경로 한 곳");
    }
}

// 0.15.3 AUTOINSTALL-B FIX2 F2 - surface.send_text_to_idle_shell with the proof inside the pane writer (test-only module).
#[cfg(all(test, unix))]
mod idle_shell_tests;

// 0.15.6 (CEO A5899) - the same line on Windows: the proof is "the shell has no living child" (test-only module).
#[cfg(test)]
mod idle_shell_win_tests;

// 0.15.4 item 3 - feed kind `owner-need` (this seat needs the owner): daemon contract pins (test-only module; the end-of-file convention is the one above).
#[cfg(test)]
mod owner_need_tests;
#[cfg(test)]
#[path = "row9_tests.rs"]
mod row9_tests;
#[cfg(test)] mod a4578_red_tests;
#[cfg(test)] mod a5816_restore_tests;
#[cfg(all(test, unix))] mod receipts_tests;
#[cfg(all(test, unix))] mod a4578_a5_tests;
#[cfg(all(test, unix))] mod a4578_s2_tests;
// 0.15.6, CEO A5982 a: the reviewer's fence inside the daemon (test-only module).
#[cfg(test)]
mod reviewer_fence_tests;
