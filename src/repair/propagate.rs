//! Department propagation (track T7b · mechanism M14's propagation part · contract C11 · design
//! §4-14, §4-9): every lane's daemon applies, at its own job tick, the in-force repairs to its OWN
//! pack and keeps its OWN row of each (K1 — no daemon writes another lane's file); the pack-instance
//! pass (I8 / K2 / K7 / L1 / L5 / O4 / O5); the assignment gate's local reader (I1 / I7 / I8 / P5 /
//! R7); a lane's catch-up status (H3 / H5); the `recheck` verb's lane re-evaluation (H8); the one
//! summary line of lanes left in 충돌 (11.7 · RULINGS HH7 — a pull, never a push).
//!
//! What this module never does (fatal class 1 — RULINGS HH (2)): it sends nothing, queues nothing,
//! injects nothing; a lane's conflict is a row state read from the ledger. Every write of a live pack
//! file goes through T6's engine (`apply::run_op` — the one door); the pass's only write inside a
//! pack is the id file `<pack>/.repair-pack-id` (I8). Every comparison is of STATES (U2).

use super::apply::{self, ApplyOutcome, Bound, CheckFn, HookStep, HookUnitEnd, OpEnv, OpSpec, Recorded, ReferenceFn, RepairLock, Source};
use super::durable::{self, RecordRead};
use super::ledger::{
    self, DirIdentity, GateVerdict, HoldCause, JobState, LaneRecord, MergeRecord, PackGeneration, RegisteredLanes,
    RepairRecord,
};
use super::platform::{ApplyForm, WINDOWS_REPAIR_TRUTH_KO};
use super::rehearsal::CheckResult;
use super::types::{Classification, LaneKey, LaneState, Observed, RepairError, RepairId, RepairState, TargetState};
use std::path::{Path, PathBuf};

// ───────────────────────────── reads with their answers (FG1 · GK5 · O5) ─────────────────────────────

/// One read of a small file of this mechanism: a VALUE; ABSENT (the name does not exist); MALFORMED
/// (present but not a valid instance — counts as "different", O5); a READ ERROR (a transient failure
/// — the pass is skipped for the tick, O5; the gate answers HELD, I7 (4)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRead<T> {
    Value(T),
    Absent,
    Malformed(String),
    ReadError(String),
}

/// The job state's size limit (a JobState is a few hundred bytes).
pub const JOB_STATE_MAX_BYTES: u64 = 1 << 20;
/// O5: the id file is a regular file of at most 128 bytes holding exactly one id line.
pub const PACK_INSTANCE_MAX_BYTES: u64 = 128;

/// `<root>/lanes/<lane>.job.json` (the layout of `paths::job_state_path`).
pub fn job_state_path_in(root: &Path, lane: &LaneKey) -> PathBuf {
    root.join("lanes").join(format!("{}.job.json", lane.0))
}

/// The shape of an entry, read with `lstat` (no link followed): ABSENT, a read error, not a regular
/// file / too large (MALFORMED), or the size of a regular file.
fn shape(p: &Path, max: u64) -> FileRead<u64> {
    match std::fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => FileRead::Absent,
        Err(e) => FileRead::ReadError(format!("{}: {e}", p.display())),
        Ok(m) if !m.file_type().is_file() => FileRead::Malformed(format!("{}: 일반 파일이 아닙니다", p.display())),
        Ok(m) if m.len() > max => FileRead::Malformed(format!("{}: {}바이트 — 한도 {max}바이트를 넘습니다", p.display(), m.len())),
        Ok(m) => FileRead::Value(m.len()),
    }
}

/// The bytes of a small file through THE bounded reader (GK5): no link followed, non-blocking, a
/// regular file, capped.
fn small_bytes(p: &Path, max: u64) -> FileRead<Vec<u8>> {
    match shape(p, max) {
        FileRead::Value(_) => {}
        FileRead::Absent => return FileRead::Absent,
        FileRead::Malformed(w) => return FileRead::Malformed(w),
        FileRead::ReadError(w) => return FileRead::ReadError(w),
    }
    match durable::read_record_bytes(p) {
        RecordRead::Bytes(b) if b.len() as u64 <= max => FileRead::Value(b),
        RecordRead::Bytes(b) => FileRead::Malformed(format!("{}: {}바이트 — 한도를 넘습니다", p.display(), b.len())),
        RecordRead::NotFound => FileRead::Absent,
        RecordRead::Unreadable(why) => FileRead::ReadError(why),
    }
}

/// The lane's job state with its four answers (one reader for the pass, the gate and the catch-up).
pub fn read_job_state_checked(root: &Path, lane: &LaneKey) -> FileRead<JobState> {
    let p = job_state_path_in(root, lane);
    let bytes = match small_bytes(&p, JOB_STATE_MAX_BYTES) {
        FileRead::Value(b) => b,
        FileRead::Absent => return FileRead::Absent,
        FileRead::Malformed(w) => return FileRead::Malformed(w),
        FileRead::ReadError(w) => return FileRead::ReadError(w),
    };
    let v: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return FileRead::Malformed(format!("{}: {e}", p.display())),
    };
    match v.get("schema").and_then(|s| s.as_u64()) {
        Some(s) if s <= u64::from(super::REPAIR_SCHEMA) => {}
        other => return FileRead::Malformed(format!("{}: schema {other:?}", p.display())),
    }
    match serde_json::from_value::<JobState>(v) {
        Ok(st) if st.lane == *lane => FileRead::Value(st),
        Ok(st) => FileRead::Malformed(format!("{}: 다른 부서({})의 상태입니다", p.display(), st.lane.0)),
        Err(e) => FileRead::Malformed(format!("{}: {e}", p.display())),
    }
}

/// Whether `s` is a pack-instance id: 64 lowercase hex characters.
pub fn is_pack_instance_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<pack>/.repair-pack-id` with its four answers (O5: anything but a regular file of at most 128
/// bytes holding exactly one id line is MALFORMED; a read error is transient).
pub fn read_pack_instance(pack: &Path) -> FileRead<String> {
    let p = super::paths::pack_instance_path(pack);
    let bytes = match small_bytes(&p, PACK_INSTANCE_MAX_BYTES) {
        FileRead::Value(b) => b,
        FileRead::Absent => return FileRead::Absent,
        FileRead::Malformed(w) => return FileRead::Malformed(w),
        FileRead::ReadError(w) => return FileRead::ReadError(w),
    };
    let text = String::from_utf8_lossy(&bytes);
    let line = text.strip_suffix('\n').unwrap_or(&text);
    if is_pack_instance_id(line) {
        FileRead::Value(line.to_string())
    } else {
        FileRead::Malformed(format!("{}: 한 줄의 식별자가 아닙니다", p.display()))
    }
}

/// The pack directory's identity (L1): volume + inode of the directory itself.
pub fn dir_identity(pack: &Path) -> Result<DirIdentity, String> {
    match super::exchange::entry_identity(pack) {
        Ok((volume_uuid, inode)) => Ok(DirIdentity { volume_uuid, inode }),
        Err(e) => Err(format!("{e:?}")),
    }
}

fn fresh_job_state(lane: &LaneKey) -> JobState {
    JobState {
        schema: super::REPAIR_SCHEMA,
        lane: lane.clone(),
        last_incarnation: String::new(),
        last_probation_check: 0.0,
        last_sweep: 0.0,
        initial_catchup_complete: false,
        pack_instance: None,
        pack_dir: None,
        pack_dir_identity: None,
        pack_generation: None,
    }
}

fn write_job_state(root: &Path, st: &JobState) -> Result<(), RepairError> {
    durable::write_json_durable(&job_state_path_in(root, &st.lane), st)
}

// ───────────────────────────── the in-force set of a lane ─────────────────────────────

/// A repair is in force while it is `시험 기간` or `사용 중`.
pub fn in_force(rec: &RepairRecord) -> bool {
    matches!(rec.state, RepairState::Probation | RepairState::InUse)
}

/// RULINGS LA1 / LB — a row whose probation bundle is OPEN (`closed: null`): this lane applied R itself
/// and owes the return if the check fails; T6's probation is its one judge until it closes the bundle.
fn open_bundle(row: &LaneRecord) -> bool {
    row.probation.as_ref().is_some_and(|p| p.closed.is_none())
}

/// A repair that concerns its ORIGIN lane only: RULINGS R7 — one made with `resolves`; RULINGS KF2 — a
/// RULE-DOCUMENT repair (the record's class, which `begin` sets from the daemon's ONE definition,
/// `rule_document_name`, for every repair naming a rule document — C10 refuses to mix one with any other
/// file or hook): in 0.15.0 the owner's order names the document in one seat of one lane, and it does
/// not travel further. `status` and the gate use the same predicate.
pub fn lane_local(rec: &RepairRecord) -> bool {
    rec.resolves.is_some() || rec.classification == Classification::RuleDocument
}

/// RULINGS R7 / KF2: a lane-local repair made in ANOTHER lane — no decision here, not in this lane's
/// catch-up set or gate, never propagated, never a merge ticket (a rule-document repair gets ONE
/// informational row here — `note_rule_document`).
pub fn concerns_lane(rec: &RepairRecord, lane: &LaneKey) -> bool {
    !lane_local(rec) || rec.origin_lane == *lane
}

/// Every in-force repair that concerns `lane` (R7 / KF2), in id order. `Err` names the first member that
/// could not be read (FG1: an unreadable listing or record is never "no repair").
pub fn in_force_for_lane(root: &Path, lane: &LaneKey) -> Result<Vec<RepairRecord>, String> {
    in_force_split(root, lane).map(|(mine, _)| mine)
}

/// One listing of the in-force repairs, split for `lane`: those that concern it, and the RULE-DOCUMENT
/// repairs of other lanes (KF2: each gets its informational row here).
fn in_force_split(root: &Path, lane: &LaneKey) -> Result<(Vec<RepairRecord>, Vec<RepairRecord>), String> {
    let ids = ledger::list_ids_checked_in(root).map_err(|e| format!("수리 장부 목록을 읽을 수 없습니다({e:?})"))?;
    let (mut mine, mut docs) = (Vec::new(), Vec::new());
    for id in ids {
        match ledger::read_record_in(root, &id) {
            Ok(Some(rec)) if in_force(&rec) && concerns_lane(&rec, lane) => mine.push(rec),
            Ok(Some(rec)) if in_force(&rec) && rec.classification == Classification::RuleDocument => docs.push(rec),
            Ok(_) => {}
            Err(e) => return Err(format!("{}: 수리 기록을 읽을 수 없습니다({e:?})", id.as_str())),
        }
    }
    Ok((mine, docs))
}

/// RULINGS KF2 — the sentence of a rule-document repair's row in a lane that did not make it.
pub const RULE_DOCUMENT_ELSEWHERE: &str = "규칙 문서 수리 — 고친 부서에서만 적용됩니다. 이 부서에는 이 부서의 주인 지시로 적용하세요";

fn is_approval_class(c: Classification) -> bool {
    matches!(c, Classification::BootCritical | Classification::ProtectionRelated)
}

/// The record's class, or a target on either compiled list (the gate has no daemon classifier; the
/// list lookups fold the spelling — BN1 / CD1).
fn approval_class_by_lists(rec: &RepairRecord) -> bool {
    is_approval_class(rec.classification)
        || ledger::file_targets(rec).any(|f| {
            super::boot_critical::protection_entry(&f.rel).is_some() || super::boot_critical::boot_critical_entry(&f.rel).is_some()
        })
}

// ───────────────────────────── the assignment gate (I1 / I7 / I8 / P5) ─────────────────────────────

/// A 충돌 row that HOLDS work assignment (P3 · CAUSE-A2 option 2): the row of a boot-critical or
/// protection-related repair — by the record's class, by a target on a compiled list, or by the sentence the
/// daemon's own approval path put on the row (the daemon's classifier saw an identity alias that the gate's
/// lists cannot). Every other 충돌 row is a GENERAL one: a warning, never a hold.
fn holding_conflict(rec: &RepairRecord, row: &LaneRecord) -> bool {
    approval_class_by_lists(rec) || row.reason.starts_with(APPROVAL_CONFLICT_PREFIX)
}

/// RULINGS I7 / I8 decision table (P3 · 0.15.5, CAUSE-A2 option 2): (1) the ledger is read FIRST — an
/// in-force record that cannot be read HOLDS, a recorded catch-up included (finding D3); (2) no in-force
/// repair → OPEN; (3) catch-up recorded and the id file in the recorded pack equals the recorded instance →
/// OPEN; (4) catch-up recorded but the id file absent / unreadable / different → HELD "pack instance
/// changed"; (5) job state absent / unreadable → HELD; (6) otherwise the lane's rows decide, with no stamp
/// and no pack comparison: a pending row (no row counts as pending) and a boot-critical / protection-related
/// 충돌 row HOLD; a GENERAL 충돌 row does not — it is a warning (`conflict_summary_line_in`, and on every
/// ticket of the lane); every row applied or verified with no catch-up recorded yet is HELD "first pass not
/// done". No time escape, no allow-on-error; reads only.
pub fn gate_verdict_in(root: &Path, lane: &LaneKey) -> GateVerdict {
    let job = read_job_state_checked(root, lane);
    // (1) the ledger before any Open — a recorded catch-up does not skip it (D3)
    let recs = match in_force_for_lane(root, lane) {
        Ok(r) => r,
        Err(why) => return GateVerdict::Held(HoldCause::StateUnreadable(why)),
    };
    if recs.is_empty() {
        return GateVerdict::Open;
    }
    // (3): a recorded catch-up with the same pack instance is OPEN — a later repair does not hold it (E④)
    if let FileRead::Value(st) = &job {
        if st.initial_catchup_complete {
            if let (Some(dir), Some(id)) = (&st.pack_dir, &st.pack_instance) {
                if read_pack_instance(dir) == FileRead::Value(id.clone()) {
                    return GateVerdict::Open;
                }
            }
        }
    }
    let st = match job {
        FileRead::Value(st) => st,
        FileRead::Absent => return GateVerdict::Held(HoldCause::FirstPassNotDone),
        FileRead::Malformed(w) | FileRead::ReadError(w) => return GateVerdict::Held(HoldCause::StateUnreadable(w)),
    };
    if st.initial_catchup_complete {
        // (4) / interpretation 24: recorded, but the id file absent, unreadable or different
        return GateVerdict::Held(HoldCause::PackInstanceChanged);
    }
    let (mut pending, mut held, mut awaiting, mut warned) = (0u32, 0u32, 0u32, 0u32);
    for rec in &recs {
        match ledger::read_lane_in(root, &rec.id, lane) {
            Ok(None) => pending += 1,
            Ok(Some(row)) => match row.state {
                LaneState::Pending => pending += 1,
                LaneState::Conflict if holding_conflict(rec, &row) => {
                    held += 1;
                    if rec.origin_lane != *lane {
                        awaiting += 1;
                    }
                }
                LaneState::Conflict => warned += 1,
                LaneState::Applied | LaneState::Verified => {}
            },
            Err(e) => return GateVerdict::Held(HoldCause::StateUnreadable(format!("{}: 이 부서의 행({e:?})", rec.id.as_str()))),
        }
    }
    if awaiting > 0 {
        GateVerdict::Held(HoldCause::AwaitingFinalApproval { rows: awaiting })
    } else if pending > 0 || held > 0 {
        GateVerdict::Held(HoldCause::Pending { pending, conflict: held })
    } else if warned > 0 {
        GateVerdict::Open
    } else {
        // every row applied / verified, the catch-up not recorded yet: nothing completed the pass
        GateVerdict::Held(HoldCause::FirstPassNotDone)
    }
}

/// The first words of the sentence the daemon's approval path puts on an approval-class 충돌 row — the gate
/// reads them as the daemon's own classification of that row (P3).
const APPROVAL_CONFLICT_PREFIX: &str = "기동 필수·보호장치 수리는 부서마다 그 부서의 승인으로 적용됩니다";
/// The mark of a row that holds work assignment, in the summary line (read by `javis_orchestra.py`).
const APPROVAL_MARK: &str = "최종 승인 필요";

/// The P5 wording of O1(c)'s cause (contract text, quoted verbatim).
pub const AWAITING_FINAL_APPROVAL_EN: &str =
    "needs a candidate, both reviewer signatures and the owner's final approval in this department — see `cys repair status`";

/// The sentence of a HELD cause (what `cys repair gate` and `task-prompt` print). Built from what the gate
/// observed — never a promise of an automatic way out that cannot come (P3 · F1-3 / F2-4).
pub fn hold_text(cause: &HoldCause) -> String {
    hold_text_on(cause, super::platform::on_windows())
}

/// A5795: [`hold_text`] per OS form (`windows` = what a Windows user can do today).
pub fn hold_text_on(cause: &HoldCause, windows: bool) -> String {
    match cause {
        HoldCause::Pending { pending, conflict } => {
            let mut s = format!("이 부서가 아직 따라잡지 못한 수리가 있습니다(대기 {pending}건 · 승인이 필요한 충돌 {conflict}건)");
            if *pending > 0 {
                s.push_str(" — 대기 건은 이 부서 데몬의 다음 차례에 결정됩니다(데몬이 꺼져 있으면 결정되지 않습니다)");
            }
            if *conflict > 0 && windows {
                s.push_str(&format!(" — 승인이 필요한 충돌 건은 데몬이 적용하지 않습니다 — {WINDOWS_REPAIR_TRUTH_KO}"));
            } else if *conflict > 0 {
                s.push_str(" — 승인이 필요한 충돌 건은 데몬이 적용하지 않고, 이 부서의 후보 · 리뷰어 두 서명 · 주인의 최종 승인이 있어야 풀립니다(Windows 에서는 이 최종 승인 경로가 이 릴리스에 아직 없습니다 · P12)");
            }
            s.push_str(" · 수리 티켓과 팀 편성은 되고, 일반 작업 배정은 풀린 뒤에 됩니다(cys repair status)");
            s
        }
        HoldCause::FirstPassNotDone => "이 부서의 수리 따라잡기 첫 차례가 끝났다는 기록이 없습니다(first pass not done) — 그 차례는 이 부서의 데몬이 켜져 있어야 하고, 끝나면 대기 · 충돌 행이 장부에 쓰입니다. 언제 끝나는지는 약속하지 않습니다(cys repair status 로 행을 확인하세요)".to_string(),
        HoldCause::StateUnreadable(why) => format!("이 부서의 수리 상태 파일을 읽을 수 없어 일반 작업 배정을 보류합니다 — {why}"),
        HoldCause::PackInstanceChanged => {
            "이 부서의 팩이 바뀌었습니다(pack instance changed — first pass not done) — 이 부서의 데몬이 켜져 있으면 다음 차례에 팩 식별을 다시 맞추고 행을 새로 결정합니다. 그 결과 대기 건이나 승인이 필요한 충돌이 남으면 계속 보류되고, 데몬이 꺼져 있으면 열리지 않습니다".to_string()
        }
        HoldCause::AwaitingFinalApproval { rows } if windows => format!(
            "이 부서의 기동 필수·보호장치 수리 충돌 {rows}건: 데몬은 이 행을 적용하지 않고, 윈도우에서 최종 승인을 받을 수 있게 될 때까지 이 부서의 일반 작업 배정은 보류됩니다 ({AWAITING_FINAL_APPROVAL_EN}) — {WINDOWS_REPAIR_TRUTH_KO}"
        ),
        HoldCause::AwaitingFinalApproval { rows } => format!(
            "이 부서의 기동 필수·보호장치 수리 충돌 {rows}건: 이 부서에서 후보, 리뷰어 두 서명, 주인의 최종 승인이 필요합니다 ({AWAITING_FINAL_APPROVAL_EN}) — 데몬은 이 행을 적용하지 않습니다. Windows 에서는 기동 필수 파일의 최종 승인 경로가 이 릴리스에 아직 없습니다(P12 의 승인 경로가 필요합니다) — 그때까지 이 부서의 일반 작업 배정은 보류됩니다"
        ),
    }
}

/// A short kind name of a cause (the gate's JSON).
pub fn hold_kind(cause: &HoldCause) -> &'static str {
    match cause {
        HoldCause::Pending { .. } => "pending",
        HoldCause::FirstPassNotDone => "first_pass_not_done",
        HoldCause::StateUnreadable(_) => "state_unreadable",
        HoldCause::PackInstanceChanged => "pack_instance_changed",
        HoldCause::AwaitingFinalApproval { .. } => "awaiting_final_approval",
    }
}

/// A lane's catch-up status (H3 / H5): `complete` = the job state records the catch-up; `pending` =
/// in-force repairs without a row or with a `대기` row; `conflict` = `충돌` rows.
pub fn catchup_status_in(root: &Path, lane: &LaneKey) -> Result<apply::CatchupStatus, RepairError> {
    let complete = match read_job_state_checked(root, lane) {
        FileRead::Value(st) => st.initial_catchup_complete,
        FileRead::Absent => false,
        FileRead::Malformed(w) | FileRead::ReadError(w) => return Err(RepairError::Corrupt(w)),
    };
    let recs = in_force_for_lane(root, lane).map_err(RepairError::Corrupt)?;
    let (mut pending, mut conflict) = (0u32, 0u32);
    for rec in &recs {
        match ledger::read_lane_in(root, &rec.id, lane)? {
            None => pending += 1,
            Some(row) if row.state == LaneState::Pending => pending += 1,
            Some(row) if row.state == LaneState::Conflict => conflict += 1,
            Some(_) => {}
        }
    }
    Ok(apply::CatchupStatus { complete, pending, conflict })
}

/// P3-FIX1 (M1) — the R-ids of the GENERAL 충돌 rows of `lane`, as DATA, from the lane's OWN rows: the in-force
/// repairs that concern it and its row of each (the same reads the gate's verdict makes), in listing order.
/// No registry is read — a lane the registry cannot list (absent from a readable one, missing, unreadable) is
/// answered all the same. The row that HOLDS (`holding_conflict`) is not listed: it belongs to the hold text.
/// `Err` names the first member that could not be read; the consumer then says it could not list the
/// conflicts — never "none". A lane key is a folder's name (spaces, a spaced em dash, parentheses, a comma,
/// Hangul): nothing here builds or parses text from it.
pub fn lane_conflict_ids_in(root: &Path, lane: &LaneKey) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for rec in in_force_for_lane(root, lane)? {
        match ledger::read_lane_in(root, &rec.id, lane) {
            Ok(Some(row)) if row.state == LaneState::Conflict && !holding_conflict(&rec, &row) => ids.push(rec.id.as_str().to_string()),
            Ok(_) => {}
            Err(e) => return Err(format!("{}: 이 부서의 행을 읽을 수 없습니다({e:?})", rec.id.as_str())),
        }
    }
    Ok(ids)
}

/// RULINGS HH7 — ONE line over every registered lane holding a `충돌` row of an in-force repair
/// (`None` when there is none). A pure read; shown by `status` / the delegation tool — never sent.
pub fn conflict_summary_line_in(root: &Path, registry: &Path) -> Option<String> {
    // an unreadable registry cannot name the lanes — and must not take the warning with it (P3): the gate is OPEN
    // for a lane that holds only general conflict rows, so a summary lost here would open it with no warning on
    // any ticket. The lanes that hold a row of an in-force repair stand in (a lane no longer registered shows
    // up too: harmless; a lost warning is not).
    let registered = match ledger::registered_lanes_from(registry) {
        RegisteredLanes::Known(l) => Some(l),
        RegisteredLanes::Unknown(_) => None,
    };
    let ids = ledger::list_ids_checked_in(root).ok()?;
    let mut by_lane: Vec<(String, Vec<String>)> = Vec::new();
    for id in ids {
        let rec = match ledger::read_record_in(root, &id) {
            Ok(Some(rec)) if in_force(&rec) => rec,
            _ => continue, // display only: an unreadable member is shown by `status` itself
        };
        let lanes: Vec<LaneKey> = match &registered {
            Some(l) => l.clone(),
            None => ledger::lane_rows_in(root, &id).0.into_iter().map(|r| r.lane).collect(),
        };
        for lane in &lanes {
            if !concerns_lane(&rec, lane) {
                continue;
            }
            if let Ok(Some(row)) = ledger::read_lane_in(root, &id, lane) {
                if row.state == LaneState::Conflict {
                    // a row that HOLDS work assignment is marked; the others are the lane's warning (P3)
                    let shown = if holding_conflict(&rec, &row) { format!("{}[{APPROVAL_MARK}]", id.as_str()) } else { id.as_str().to_string() };
                    match by_lane.iter_mut().find(|(l, _)| *l == lane.0) {
                        Some((_, v)) => v.push(shown),
                        None => by_lane.push((lane.0.clone(), vec![shown])),
                    }
                }
            }
        }
    }
    if by_lane.is_empty() {
        return None;
    }
    by_lane.sort();
    let list: Vec<String> = by_lane.iter().map(|(l, v)| format!("{l}({})", v.join(", "))).collect();
    Some(conflict_summary_text(by_lane.len(), &list.join(", "), super::platform::on_windows()))
}

/// The sentence of [`conflict_summary_line_in`] per OS form (A5795).
fn conflict_summary_text(lanes: usize, list: &str, windows: bool) -> String {
    let held = if windows { format!(" — {WINDOWS_REPAIR_TRUTH_KO}") } else { "(그 부서의 후보 · 리뷰어 두 서명 · 주인의 최종 승인)".to_string() };
    format!(
        "수리 충돌로 남은 부서 {lanes}곳: {list} — 일반 수리 충돌은 작업 배정을 막지 않고 그 부서의 티켓마다 경고로 따라갑니다(합치는 길: 그 부서 워커가 `cys repair begin --joins <R>` 로 합친 뒤 `cys repair recheck <R>`). [{APPROVAL_MARK}] 표시는 작업 배정을 막습니다{held}"
    )
}

// ───────────────────────────── the pack-instance pass (I8 · K2 · K7 · L1 · L5 · O4 · O5) ─────────────────────────────

/// What the pass did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassOutcome {
    /// Same instance, same directory, same generation — nothing written.
    Equal,
    /// L5 (a) / O4: same id, another directory or generation — rows whose live state differs from
    /// their recorded result went back to 대기.
    VerifyOnly { demoted: u32 },
    /// L5 (b): another instance — the full reset completed.
    Reset { demoted: u32 },
    /// O5: a transient read error (or a step that could not complete) — nothing decided this tick.
    Skipped(String),
}

/// The test points between the four steps of the full reset (a crash injected there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassStep {
    AfterCatchupCleared,
    AfterRowsDemoted,
    AfterIdWritten,
    AfterRecorded,
}

/// Everything the pass needs.
pub struct PassEnv<'a> {
    pub root: &'a Path,
    pub lane: &'a LaneKey,
    pub pack: &'a Path,
    pub now: f64,
    /// The daemon's per-repair mutex (R3) around each row's re-read and write.
    pub locked: &'a RepairLock<'a>,
    /// Tests: `true` = stop here (a crash).
    pub stop: &'a dyn Fn(PassStep) -> bool,
}

/// Marker of a test's stop (never produced in production).
pub const PASS_STOPPED: &str = "__pass_stopped__";

/// The recorded result of a row: the current merge's result, else what was applied.
fn recorded_result(row: &LaneRecord) -> &[(String, String)] {
    match &row.merge {
        Some(m) => &m.result,
        None => &row.applied,
    }
}

/// A target's live canon (the verify-only pass, L5 (a)). JH1: a file over the engine's read limit has no
/// canon — `Err` with its sentence: it differs from every recorded result (the row goes back to 대기 and
/// the next decision makes it a 충돌 naming the limit).
fn live_canon(pack: &Path, rel: &str) -> Result<String, String> {
    match TargetState::observe(&pack.join(rel)) {
        Ok(Observed::State(st)) => Ok(st.canon()),
        Ok(over) => Err(over_limit_sentence(rel, &over)),
        Err(e) => Err(format!("{rel}: {e:?}")),
    }
}

/// Re-reads a row under the per-repair mutex and writes `f`'s change durably (FG4) — nothing when
/// the row is gone or unreadable.
fn update_row(root: &Path, lane: &LaneKey, id: &RepairId, locked: &RepairLock<'_>, now: f64, f: &dyn Fn(&mut LaneRecord) -> bool) -> Result<bool, RepairError> {
    let mut changed = false;
    locked(id, &mut || {
        let _scope = super::guard::MutexScope::enter();
        if let Some(mut row) = ledger::read_lane_in(root, id, lane)? {
            if f(&mut row) {
                row.updated_at = now;
                ledger::write_lane_durable_in(root, &row)?;
                changed = true;
            }
        }
        Ok(())
    })?;
    Ok(changed)
}

/// RULINGS I8 / K2 / L5 — the pack-instance pass, run at EVERY tick after readiness and before any
/// propagation. `fresh_id` (64 hex, the daemon's CSPRNG) is used only by a full reset.
pub fn pack_instance_pass_in(env: &PassEnv<'_>, fresh_id: &str) -> PassOutcome {
    pack_instance_pass_used(env, fresh_id).0
}

/// RULINGS IZ3 — the pass, and the generation and instance it USED (read inside the pass's lock at its
/// start; the instance the pass found equal, or the fresh one a reset recorded). That value — never a
/// later reading — is the tick's stamp for completeness and for the catch-up record (unit (d)).
pub fn pack_instance_pass_used(env: &PassEnv<'_>, fresh_id: &str) -> (PassOutcome, Option<PackGeneration>, Option<String>) {
    if !is_pack_instance_id(fresh_id) {
        return (PassOutcome::Skipped("새 팩 식별자가 형식에 맞지 않습니다".into()), None, None);
    }
    let job = read_job_state_checked(env.root, env.lane);
    if let FileRead::ReadError(w) = &job {
        return (PassOutcome::Skipped(format!("상태 파일을 지금 읽을 수 없습니다 — {w}")), None, None);
    }
    let id_now = read_pack_instance(env.pack);
    if let FileRead::ReadError(w) = &id_now {
        return (PassOutcome::Skipped(format!("팩 식별자를 지금 읽을 수 없습니다 — {w}")), None, None);
    }
    // interpretation 31 / P5: the identity and the generation are read ONCE at the start and recorded
    // at the end; an unreadable one skips its watch for this tick (never "changed")
    let identity = dir_identity(env.pack).ok();
    let generation = apply::pack_generation_checked(env.pack).ok();
    let same_instance = match (&job, &id_now) {
        (FileRead::Value(st), FileRead::Value(id)) => st.pack_instance.as_deref() == Some(id.as_str()),
        _ => false,
    };
    if same_instance {
        let FileRead::Value(st) = job else { unreachable!("same_instance needs a value") };
        let dir_changed = st.pack_dir.as_deref() != Some(env.pack)
            || identity.as_ref().is_some_and(|i| st.pack_dir_identity.as_ref() != Some(i));
        let gen_changed = generation.as_ref().is_some_and(|g| st.pack_generation.as_ref() != Some(g));
        let used = match &id_now {
            FileRead::Value(id) => Some(id.clone()),
            _ => None,
        };
        if !dir_changed && !gen_changed {
            return (PassOutcome::Equal, generation, used);
        }
        let g = generation.clone();
        return match verify_only(env, st, identity, generation) {
            Ok(demoted) => (PassOutcome::VerifyOnly { demoted }, g, used),
            Err(e) => (PassOutcome::Skipped(format!("{e:?}")), None, None),
        };
    }
    let g = generation.clone();
    match full_reset(env, job, id_now, fresh_id, identity, generation) {
        Ok(demoted) => (PassOutcome::Reset { demoted }, g, Some(fresh_id.to_string())),
        Err(e) => (PassOutcome::Skipped(format!("{e:?}")), None, None),
    }
}

/// L5 (a): every in-force row `적용됨` / `검증됨` whose live state differs from its recorded result
/// goes back to 대기 (the recorded result kept); no check runs; the lane is not held.
fn verify_only(env: &PassEnv<'_>, mut st: JobState, identity: Option<DirIdentity>, generation: Option<PackGeneration>) -> Result<u32, RepairError> {
    let recs = in_force_for_lane(env.root, env.lane).map_err(RepairError::Corrupt)?;
    let mut demoted = 0u32;
    for rec in &recs {
        let Some(row) = ledger::read_lane_in(env.root, &rec.id, env.lane)? else { continue };
        // RULINGS LA1 / LB: a row holding an OPEN probation bundle is T6's — its re-check judges a
        // changed file (and its generation rule an update); the pass leaves it as it is
        if open_bundle(&row) || !matches!(row.state, LaneState::Applied | LaneState::Verified) {
            continue;
        }
        let differs = recorded_result(&row).iter().any(|(rel, canon)| live_canon(env.pack, rel).as_deref() != Ok(canon.as_str()));
        if differs
            && update_row(env.root, env.lane, &rec.id, env.locked, env.now, &|r| {
                if !open_bundle(r) && matches!(r.state, LaneState::Applied | LaneState::Verified) {
                    r.state = LaneState::Pending;
                    true
                } else {
                    false
                }
            })?
        {
            demoted += 1;
        }
    }
    st.pack_dir = Some(env.pack.to_path_buf());
    if identity.is_some() {
        st.pack_dir_identity = identity;
    }
    if generation.is_some() {
        st.pack_generation = generation;
    }
    write_job_state(env.root, &st)?;
    Ok(demoted)
}

fn stopped(env: &PassEnv<'_>, at: PassStep) -> Result<(), RepairError> {
    if (env.stop)(at) {
        return Err(RepairError::Io(format!("{PASS_STOPPED} at {at:?}")));
    }
    Ok(())
}

/// L5 (b) / K7 / I8 mechanics, in this order, each step idempotent: (1) catch-up cleared → (2) every
/// in-force row 적용됨 / 검증됨 / 충돌 → 대기 (merge lock and attempt cleared, the merge record moved to
/// history, recorded results kept) → (3) a different id file unlinked, the new one created new and
/// flushed with its folder → (4) the instance, folder and its identity, and the generation recorded
/// LAST. A stop anywhere leaves a mismatch: the next tick repeats.
fn full_reset(
    env: &PassEnv<'_>,
    job: FileRead<JobState>,
    id_now: FileRead<String>,
    fresh_id: &str,
    identity: Option<DirIdentity>,
    generation: Option<PackGeneration>,
) -> Result<u32, RepairError> {
    // (1)
    let mut st = match job {
        FileRead::Value(st) => st,
        _ => fresh_job_state(env.lane),
    };
    st.initial_catchup_complete = false;
    write_job_state(env.root, &st)?;
    stopped(env, PassStep::AfterCatchupCleared)?;
    // (2)
    let recs = in_force_for_lane(env.root, env.lane).map_err(RepairError::Corrupt)?;
    let mut demoted = 0u32;
    for rec in &recs {
        let changed = update_row(env.root, env.lane, &rec.id, env.locked, env.now, &|r| {
            // RULINGS LA1 / LB: a row holding an OPEN probation bundle (this lane applied R itself — T6's
            // approved apply, T3's commit, or this lane's own propagate — and owes the return if the check
            // fails) is not demoted: T6's probation alone judges it until T6 closes the bundle
            if open_bundle(r) || !matches!(r.state, LaneState::Applied | LaneState::Verified | LaneState::Conflict) {
                return false;
            }
            r.state = LaneState::Pending;
            r.merge_lock = None;
            r.merge_attempt = 0;
            r.merge_base.clear();
            r.conflict_live.clear();
            if let Some(m) = r.merge.take() {
                r.merge_history.push(m);
            }
            true
        })?;
        if changed {
            demoted += 1;
        }
    }
    stopped(env, PassStep::AfterRowsDemoted)?;
    // (3)
    let idp = super::paths::pack_instance_path(env.pack);
    let present = matches!(id_now, FileRead::Value(_) | FileRead::Malformed(_));
    replace_pack_instance(env.pack, &idp, present, fresh_id)?;
    stopped(env, PassStep::AfterIdWritten)?;
    // (4)
    st.pack_instance = Some(fresh_id.to_string());
    st.pack_dir = Some(env.pack.to_path_buf());
    st.pack_dir_identity = identity;
    st.pack_generation = generation;
    write_job_state(env.root, &st)?;
    stopped(env, PassStep::AfterRecorded)?;
    Ok(demoted)
}

/// I8 step (3) / E1 — the pass's ONLY write inside the pack (RULINGS HH9: one row of its own class
/// in T6's write census): a present id file (a different or malformed one — this mechanism's own
/// bookkeeping file, not pack content) is unlinked; the new one is created NEW (never over anything),
/// flushed, and its folder flushed.
fn replace_pack_instance(pack: &Path, idp: &Path, present: bool, fresh_id: &str) -> Result<(), RepairError> {
    use std::io::Write;
    let io = |e: std::io::Error| RepairError::Io(format!("{}: {e}", idp.display()));
    if present {
        match std::fs::remove_file(idp) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(e)),
        }
    }
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(idp).map_err(io)?;
    f.write_all(format!("{fresh_id}\n").as_bytes()).map_err(io)?;
    durable::full_flush_file(&f).map_err(io)?;
    durable::full_flush_dir(pack)
}

// ───────────────────────────── the lane's tick: its own rows (K1 · J2 · P2 · R7 · H8) ─────────────────────────────

/// Where an edit's / a creation's result BYTES come from: a file holding R's committed bytes of `rel`
/// (`Err(reason)` → the lane's row 충돌 with that reason). Production: R's sealed committed copy
/// (RULINGS HI2); tests: a double.
pub type ResultBytesFn<'a> = dyn Fn(&RepairRecord, &str) -> Result<PathBuf, String> + 'a;
/// The class of a target in THIS lane (the daemon's `production_classify` over this lane's pack —
/// protection asked first, BN2).
pub type ClassifyFn<'a> = dyn Fn(&str) -> Result<Classification, RepairError> + 'a;

/// T6's hook step with a GUARD (RULINGS IZ2): `(R, lane, step, guard) → how the unit ended`.
pub type HookUnitFn<'a> = dyn Fn(&RepairId, &LaneKey, HookStep, &dyn Fn() -> Result<(), String>) -> Result<HookUnitEnd, RepairError> + 'a;

/// Everything a lane's tick needs (the daemon builds it; tests build it with doubles).
pub struct LaneEnv<'a> {
    pub op: OpEnv<'a>,
    pub check: &'a CheckFn<'a>,
    /// RULINGS IG4 (P3 / D④): the built-in reference check of a kind — the SAME function T6's origin
    /// apply and T6's job use (`apply::production_reference` in production).
    pub reference: &'a ReferenceFn<'a>,
    pub classify: &'a ClassifyFn<'a>,
    pub locked: &'a RepairLock<'a>,
    /// The hook unit (RULINGS IZ1 (b) / IZ2): T6's hook step with a guard it runs right before its
    /// first durable write (`apply::hook_lines_unit` in production).
    pub hooks: &'a HookUnitFn<'a>,
    pub result_bytes: &'a ResultBytesFn<'a>,
    /// RULINGS HH1: what "known vendor content" means for a deletion (C11 11.3) — only its embedded
    /// copies and the compiled previous-release table are read (`pack::released_bytes`); production
    /// passes `UpdateSources::none()`, which holds exactly those.
    pub sources: &'a crate::pack::UpdateSources,
    /// The existing pack-apply lock file (TRIED, never waited for).
    pub apply_lock: &'a Path,
    /// Tests: a stop of the pass between its steps.
    pub pass_stop: &'a dyn Fn(PassStep) -> bool,
}

/// What one tick did (ledger only — nothing is sent).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TickReport {
    pub pass: Option<PassOutcome>,
    /// (repair, the row's state after this tick, why) for every row the tick decided.
    pub rows: Vec<(RepairId, LaneState, String)>,
    /// Rows left as they were this tick (busy, generation unknown, a step not available).
    pub left: Vec<(RepairId, String)>,
    pub lines: Vec<String>,
    pub catchup_completed: bool,
}

/// One tick of this lane: the pack-instance pass, then every in-force repair's row of this lane,
/// then the catch-up completion. Runs under the pack-apply lock, TRIED.
pub fn propagation_tick_in(env: &LaneEnv<'_>, fresh_id: Option<&str>) -> Result<TickReport, RepairError> {
    let mut report = TickReport::default();
    let Some(fresh_id) = fresh_id else {
        report.lines.push("새 팩 식별자를 만들 난수를 얻지 못해 이번 차례는 건너뜁니다".into());
        return Ok(report);
    };
    sweep_own_scratch(env.op.root, env.op.lane);
    // RULINGS IK3 — the machine-wide pack-apply lock is TRIED only around writes: the pass here, then
    // each repair's door operations and each row's publication; NO check child runs while it is held
    // (a check that hangs to its deadline in one lane never holds another lane's turn or an update)
    let pass_env = PassEnv { root: env.op.root, lane: env.op.lane, pack: env.op.pack, now: env.op.now, locked: env.locked, stop: env.pass_stop };
    let (pass, used_generation, used_instance) = match crate::pack_apply_lock::try_with_apply_lock(env.apply_lock, || pack_instance_pass_used(&pass_env, fresh_id)) {
        Ok(Some(p)) => p,
        Ok(None) => {
            report.lines.push("다른 적용이나 업데이트가 팩을 바꾸는 중 — 이번 차례의 전파는 하지 않습니다".into());
            return Ok(report);
        }
        Err(e) => {
            report.lines.push(format!("팩 적용 잠금을 확인할 수 없어 이번 차례의 전파는 하지 않습니다 — {e}"));
            return Ok(report);
        }
    };
    #[cfg(test)]
    seam(&AFTER_PASS, env.op.pack);
    // IZ3: the tick's stamp for completeness and the catch-up = what the pass used inside its lock
    let judged = Stamp { committed: Vec::new(), generation: used_generation, instance: used_instance, states: None };
    tick_body(env, pass, &judged, &mut report)?;
    Ok(report)
}

fn tick_body(env: &LaneEnv<'_>, pass: PassOutcome, judged: &Stamp, report: &mut TickReport) -> Result<(), RepairError> {
    let root = env.op.root;
    let lane = env.op.lane;
    report.pass = Some(pass.clone());
    if let PassOutcome::Skipped(why) = &pass {
        if why.contains(PASS_STOPPED) {
            return Err(RepairError::Io(why.clone()));
        }
        report.lines.push(format!("팩 식별 확인을 이번 차례에 하지 못했습니다 — {why}"));
        return Ok(());
    }
    let (recs, rule_docs) = match in_force_split(root, lane) {
        Ok(r) => r,
        Err(why) => {
            report.lines.push(why);
            return Ok(());
        }
    };
    // KF2: a rule-document repair of another lane — its ONE informational row (written once per state;
    // never a decision, never a write to the pack, not in this lane's gate or catch-up)
    for rec in &rule_docs {
        note_rule_document(env, rec, report);
    }
    // EJ1: the binding of every apply this tick is born here, once
    let bound = Bound::now(env.op.pack);
    let mut complete = true;
    for rec in &recs {
        let left_before = report.left.len();
        match decide(env, rec, &bound, report) {
            Ok(Some(st)) if matches!(st, LaneState::Applied | LaneState::Verified) => {}
            Ok(_) => complete = false,
            Err(e) if format!("{e:?}").contains(apply::INJECTED_STOP) => return Err(e),
            Err(e) => {
                complete = false;
                report.left.push((rec.id.clone(), format!("{e:?}")));
            }
        }
        // RULINGS IK2: why a row was left as it was is kept ON the row (a persistent cause — a
        // generation that cannot be read, an error of the engine — would otherwise hold a lane with no
        // visible reason); a passing cause (the lock held, another writer, the guard) is only logged
        if let Some((_, why)) = report.left[left_before..].iter().rev().find(|(_, w)| !is_passing_cause(w)) {
            note_reason(env, &rec.id, why);
        }
    }
    if complete {
        #[cfg(test)]
        seam(&BEFORE_CATCHUP, env.op.pack);
        // IV3: the catch-up record is written inside the tried lock, after the generation and instance
        // its completeness was judged on were measured again (a difference → not recorded this tick)
        let ran = crate::pack_apply_lock::try_with_apply_lock(env.apply_lock, || -> Result<Option<String>, RepairError> {
            if !judged.pack_holds(env.op.pack, true) {
                return Ok(Some(format!("따라잡기 완료를 이번 차례에 적지 않습니다 — {STATES_CHANGED}")));
            }
            match read_job_state_checked(root, lane) {
                FileRead::Value(mut st) if !st.initial_catchup_complete => {
                    st.initial_catchup_complete = true;
                    write_job_state(root, &st)?;
                    Ok(None)
                }
                FileRead::Value(_) => Ok(Some(String::new())),
                other => Ok(Some(format!("따라잡기 완료를 적지 못했습니다 — 상태 파일 {other:?}"))),
            }
        });
        match ran {
            Ok(Some(Ok(None))) => report.catchup_completed = true,
            Ok(Some(Ok(Some(line)))) if line.is_empty() => {} // recorded before
            Ok(Some(Ok(Some(line)))) => report.lines.push(line),
            Ok(Some(Err(e))) => return Err(e),
            Ok(None) => report.lines.push(format!("따라잡기 완료를 이번 차례에 적지 않습니다 — {LOCK_BUSY_ROW}")),
            Err(why) => report.lines.push(format!("따라잡기 완료를 적지 못했습니다 — 팩 적용 잠금을 확인할 수 없습니다 — {why}")),
        }
    }
    Ok(())
}

/// RULINGS KF2 — the informational row of a RULE-DOCUMENT repair made in another lane: 대기, nothing
/// applied, its reason `RULE_DOCUMENT_ELSEWHERE` — written once (absent, or a row of another state that
/// applied nothing), compare-and-write under the per-repair mutex, logged once. It holds no gate and no
/// catch-up (the repair does not concern this lane — `concerns_lane`). An OLDER row that applied the
/// document here (an apply recorded, or an open probation) is left as it is: T6's probation and
/// `revert` act on it as before.
fn note_rule_document(env: &LaneEnv<'_>, rec: &RepairRecord, report: &mut TickReport) {
    let stored = match ledger::read_lane_in(env.op.root, &rec.id, env.op.lane) {
        Ok(s) => s,
        Err(e) => {
            report.lines.push(format!("{}: 이 부서의 행을 읽을 수 없습니다 — {e:?}", rec.id.as_str()));
            return;
        }
    };
    if let Some(r) = &stored {
        let said = r.state == LaneState::Pending && r.reason == RULE_DOCUMENT_ELSEWHERE;
        let applied_here = !r.applied.is_empty() || r.probation.as_ref().is_some_and(|p| p.closed.is_none());
        if said || applied_here {
            return;
        }
    }
    let mut row = match &stored {
        Some(r) => r.clone(),
        None => new_row(&rec.id, env.op.lane, env.op.now),
    };
    row.state = LaneState::Pending;
    row.merge_lock = None;
    row.conflict_live.clear();
    row.reason = RULE_DOCUMENT_ELSEWHERE.to_string();
    row.updated_at = env.op.now;
    match write_row_if(env, stored.as_ref(), &row) {
        Ok(true) => report.rows.push((rec.id.clone(), LaneState::Pending, RULE_DOCUMENT_ELSEWHERE.to_string())),
        Ok(false) => {} // another writer meanwhile — the next tick says it
        Err(e) => report.lines.push(format!("{}: 규칙 문서 수리의 안내 행을 쓰지 못했습니다 — {e:?}", rec.id.as_str())),
    }
}

/// A new 대기 row of this lane (K1 — created by this lane's daemon only).
fn new_row(id: &RepairId, lane: &LaneKey, now: f64) -> LaneRecord {
    LaneRecord {
        schema: super::REPAIR_SCHEMA,
        repair: id.clone(),
        lane: lane.clone(),
        state: LaneState::Pending,
        probation: None,
        merge: None,
        merge_history: Vec::new(),
        approval_ref: None,
        conflict_live: Vec::new(),
        applied: Vec::new(),
        applied_history: Vec::new(),
        merge_base: Vec::new(),
        merge_lock: None,
        merge_attempt: 0,
        reason: String::new(),
        updated_at: now,
    }
}

/// Writes `row` under the per-repair mutex only if the stored row is still the one this tick decided
/// on (R3: re-read and write; another writer meanwhile → left for the next tick).
fn write_row_if(env: &LaneEnv<'_>, before: Option<&LaneRecord>, row: &LaneRecord) -> Result<bool, RepairError> {
    let mut written = false;
    let root = env.op.root;
    (env.locked)(&row.repair, &mut || {
        let _scope = super::guard::MutexScope::enter();
        let now_row = ledger::read_lane_in(root, &row.repair, &row.lane)?;
        if now_row.as_ref() == before {
            ledger::write_lane_durable_in(root, row)?;
            written = true;
        }
        Ok(())
    })?;
    Ok(written)
}

/// RULINGS IG5 (contract R3) — the record as the decision saw it: still in force, the same committed
/// result. A record that cannot be read is "changed" (nothing is written on a doubt).
fn record_unchanged(env: &LaneEnv<'_>, rec: &RepairRecord) -> bool {
    matches!(ledger::read_record_in(env.op.root, &rec.id), Ok(Some(now)) if in_force(&now) && now.committed == rec.committed)
}

/// The sentence of a decision dropped because the record changed after it was made (IG5).
pub const RECORD_CHANGED: &str = "이 결정 뒤에 수리 기록이 바뀌었습니다(되돌림·대체·다시 확정) — 이 부서에는 아무것도 쓰지 않았고 다음 차례에 새로 결정합니다";
/// The sentence of a publication that found the pack-apply lock held (IK3).
pub const LOCK_BUSY_ROW: &str = "다른 적용이나 업데이트가 팩 적용 잠금을 쥐고 있어 이 행은 다음 차례에 씁니다";

/// A cause that passes by itself at a later tick (logged, not kept on the row — IK2).
fn is_passing_cause(why: &str) -> bool {
    why == LOCK_BUSY_ROW || why.starts_with("다른 작성자가") || why.contains(super::guard::BUSY) || why.starts_with("팩 적용 잠금을 확인할 수 없습니다")
}

/// RULINGS IK2 — keeps `why` as the reason of this lane's EXISTING row of `id` (only when it differs —
/// one write per new reason, never one per tick). IV2: inside the tried pack-apply lock like every
/// other row write; it is validated by NO stamp, by design — it records why the decision's own writes
/// were dropped (a changed record, changed states), so it changes nothing but the reason text (no
/// state, no applied result, no probation). A held lock or a row that cannot be read or written keeps
/// the old reason (the job log still prints the new one).
fn note_reason(env: &LaneEnv<'_>, id: &RepairId, why: &str) {
    let why: String = why.chars().take(400).collect();
    let _ = crate::pack_apply_lock::try_with_apply_lock(env.apply_lock, || {
        update_row(env.op.root, env.op.lane, id, env.locked, env.op.now, &|r| {
            if r.reason == why {
                return false;
            }
            r.reason = why.clone();
            true
        })
    }); // a note only: the job log carries the reason whatever happens here
}

/// The sentence of a check result that is not published because what it was made on changed (IQ1).
pub const STATES_CHANGED: &str = "검사한 뒤 이 부서의 대상 파일·팩 세대·팩 식별 중 하나가 바뀌어 이 검사 결과를 쓰지 않았습니다 — 다음 차례에 새로 결정합니다";

/// RULINGS IV1 — ONE STAMP PER DECISION, TAKEN ONCE, CHECKED AT EVERY WRITE. Fixed when the decision
/// for a repair is made (the first reading of the record and of the lane's states): R's committed result
/// (with "in force" read again from the record), the pack's generation and instance, and each target's
/// measured state (`None` when the decision read no state). Nothing later re-bases it from a fresh
/// reading; the ONLY change is by this lane's own door — after a door operation the target's state is
/// what the door itself placed (`placed`). Every write for the decision begins, inside the tried
/// pack-apply lock, with `holds`.
#[derive(Debug, Clone, PartialEq)]
pub struct Stamp {
    committed: Vec<(String, String)>,
    generation: Option<PackGeneration>,
    instance: Option<String>,
    states: Option<Vec<(String, String)>>,
}

impl Stamp {
    /// The pack's generation and instance as they are now.
    fn pack_now(pack: &Path) -> (Option<PackGeneration>, Option<String>) {
        let generation = apply::pack_generation_checked(pack).ok();
        let instance = match read_pack_instance(pack) {
            FileRead::Value(id) => Some(id),
            _ => None,
        };
        (generation, instance)
    }
    /// The stamp of a decision on `rec` made on `live` (`None`: the decision read no state).
    fn take(env: &LaneEnv<'_>, rec: &RepairRecord, live: Option<&[(String, TargetState)]>) -> Stamp {
        let (generation, instance) = Stamp::pack_now(env.op.pack);
        Stamp { committed: rec.committed.clone(), generation, instance, states: live.map(canon_list) }
    }
    /// After a door operation of THIS lane: the target's state is what the door itself placed.
    fn placed(&mut self, rel: &str, st: &TargetState) {
        if let Some(e) = self.states.as_mut().and_then(|v| v.iter_mut().find(|(r, _)| r == rel)) {
            e.1 = st.canon();
        }
    }
    /// The generation and instance measured again; `strict` = every part must also be KNOWN (a check's
    /// result, a door operation, the catch-up — an unreadable part is never "unchanged").
    fn pack_holds(&self, pack: &Path, strict: bool) -> bool {
        if strict && (self.generation.is_none() || self.instance.is_none()) {
            return false;
        }
        Stamp::pack_now(pack) == (self.generation.clone(), self.instance.clone())
    }
    /// Inside the tried lock: the record (in force, the same committed result), the generation and
    /// instance, and every target's state measured again. `Err` = why nothing is written.
    fn holds(&self, env: &LaneEnv<'_>, rec: &RepairRecord, strict: bool) -> Result<(), &'static str> {
        if !record_unchanged(env, rec) || rec.committed != self.committed {
            return Err(RECORD_CHANGED);
        }
        if !self.pack_holds(env.op.pack, strict) {
            return Err(STATES_CHANGED);
        }
        if let Some(states) = &self.states {
            match live_states(env.op.pack, rec) {
                Ok(l) if canon_list(&l) == *states => {}
                _ => return Err(STATES_CHANGED),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    /// Test-only (IV1 / IV3): a seam run right after a decision's stamp was taken (the pack path), right
    /// after the door phase released its lock, and right before the catch-up record.
    pub(crate) static AFTER_DECISION: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) };
    pub(crate) static AFTER_DOOR_PHASE: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) };
    pub(crate) static BEFORE_CATCHUP: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) };
    /// IZ3: right after the instance pass released its lock.
    pub(crate) static AFTER_PASS: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn seam(which: &'static std::thread::LocalKey<std::cell::RefCell<Option<Box<dyn Fn(&Path)>>>>, pack: &Path) {
    which.with(|h| {
        if let Some(f) = h.borrow().as_ref() {
            f(pack);
        }
    });
}

/// What a publication did.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Published {
    Written,
    OtherWriter,
    RecordChanged,
    StatesChanged,
    LockBusy,
    /// IQ2: the tombstones that belong to this row could not be written — the row is not written either.
    NotWritten(String),
}

/// How a row is published (IV1: ALWAYS against the decision's stamp): `checked` = the result of a check
/// made outside the lock (IQ1 — every part of the stamp must be known and unchanged); `tombstones` = the
/// tombstones of a deleting repair are completed in the same unit as the row (IQ2).
#[derive(Clone, Copy)]
struct Publication<'a> {
    stamp: &'a Stamp,
    checked: bool,
    tombstones: bool,
}

impl<'a> Publication<'a> {
    fn plain(stamp: &'a Stamp) -> Publication<'a> {
        Publication { stamp, checked: false, tombstones: false }
    }
    fn checked(stamp: &'a Stamp, tombstones: bool) -> Publication<'a> {
        Publication { stamp, checked: true, tombstones }
    }
}

/// RULINGS IK3 + IG5 — a row decided OUTSIDE the lock is PUBLISHED inside it: the pack-apply lock is
/// tried, the record is read AGAIN (still in force, the same committed result), and the row is written
/// only when no other writer changed it meanwhile. ★Never called while this thread holds the lock.
fn publish(env: &LaneEnv<'_>, rec: &RepairRecord, stored: Option<&LaneRecord>, row: &LaneRecord, how: Publication<'_>) -> Result<Published, RepairError> {
    let ran = crate::pack_apply_lock::try_with_apply_lock(env.apply_lock, || -> Result<Published, RepairError> {
        // IV1: the decision's stamp measured AGAIN inside this lock — the record, the generation and
        // instance, every target's state (IQ1 for a check's result: every part known)
        match how.stamp.holds(env, rec, how.checked) {
            Ok(()) => {}
            Err(why) if why == RECORD_CHANGED => return Ok(Published::RecordChanged),
            Err(_) => return Ok(Published::StatesChanged),
        }
        // IQ2: the tombstones of a deleting repair, in the same unit as the row (after the stamp)
        if how.tombstones {
            if let Err(why) = ensure_tombstones(env, rec) {
                return Ok(Published::NotWritten(why));
            }
        }
        Ok(if write_row_if(env, stored, row)? { Published::Written } else { Published::OtherWriter })
    })
    .map_err(|why| RepairError::Io(format!("팩 적용 잠금을 확인할 수 없습니다 — {why}")))?;
    match ran {
        Some(p) => p,
        None => Ok(Published::LockBusy),
    }
}

/// `publish`, with the reason of a row NOT written put in the report (`left`); `true` = written.
fn publish_row(env: &LaneEnv<'_>, rec: &RepairRecord, stored: Option<&LaneRecord>, row: &LaneRecord, stamp: &Stamp, report: &mut TickReport) -> Result<bool, RepairError> {
    publish_row_as(env, rec, stored, row, Publication::plain(stamp), report)
}

fn publish_row_as(env: &LaneEnv<'_>, rec: &RepairRecord, stored: Option<&LaneRecord>, row: &LaneRecord, how: Publication<'_>, report: &mut TickReport) -> Result<bool, RepairError> {
    let why = match publish(env, rec, stored, row, how)? {
        Published::Written => return Ok(true),
        Published::OtherWriter => "다른 작성자가 이 행을 바꿔 다음 차례에 다시 봅니다".to_string(),
        Published::RecordChanged => RECORD_CHANGED.to_string(),
        Published::StatesChanged => STATES_CHANGED.to_string(),
        Published::LockBusy => LOCK_BUSY_ROW.to_string(),
        Published::NotWritten(why) => why,
    };
    report.left.push((rec.id.clone(), why));
    Ok(false)
}

/// The per-target position of a lane's live state.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Position {
    AtResult,
    AtPre,
    AtPrevApplied,
    /// RULINGS HH1 (C11 11.3): a DELETION whose live file is a known vendor version, byte for byte —
    /// the state read once by `Recorded::released` (the door re-verifies it at the act).
    AtVendor(Recorded),
    Other,
}

/// The committed (result) state of `rel` (U2 canon in `committed`).
fn result_state(rec: &RepairRecord, rel: &str) -> Result<TargetState, String> {
    let canon = rec
        .committed
        .iter()
        .find(|(r, _)| r == rel)
        .map(|(_, c)| c.as_str())
        .ok_or_else(|| format!("{rel}: 확정된 상태가 기록에 없습니다"))?;
    apply::state_of_canon(canon).ok_or_else(|| format!("{rel}: 확정된 상태를 읽을 수 없습니다({canon})"))
}

/// The live states of R's file targets in this lane, `(rel, state)` in rel order — each measured by
/// the engine's ONE bounded read (`TargetState::observe`: at most the limit + 1 bytes from one handle,
/// none at all for a file whose length at the open is over it — RULINGS IE4 / IG1).
/// RULINGS IG1 + JH1 — a regular file longer than the engine's read limit is a MEASURED DIFFERENCE
/// (`Observed::OverLimit`): different from R's pre-image, from its result and from every recorded state
/// — never a state, never a hash, never a verified row. It ends this repair's decision with the sentence
/// naming the limit (`Err` → the caller's 충돌 row, or "nothing written" where a stamp is measured
/// again); an `Err` that is not that sentence is a real read failure.
fn live_states(pack: &Path, rec: &RepairRecord) -> Result<Vec<(String, TargetState)>, String> {
    let mut rels: Vec<&str> = ledger::file_targets(rec).map(|f| f.rel.as_str()).collect();
    rels.sort_unstable();
    rels.dedup();
    let mut out = Vec::new();
    for rel in rels {
        match TargetState::observe(&pack.join(rel)) {
            Ok(Observed::State(st)) => out.push((rel.to_string(), st)),
            Ok(over @ Observed::OverLimit { .. }) => return Err(over_limit_sentence(rel, &over)),
            Err(e) => return Err(format!("{rel}: 읽을 수 없습니다({e:?})")),
        }
    }
    Ok(out)
}

/// RULINGS IG1 / JH1 — the row sentence for a target over the engine's read limit (the limit named).
/// RULINGS KI2: the measured length and the limit come FIRST — KF1's key is this sentence as the row keeps
/// it (cut at 400 characters), so a long path can only shorten the path, never hide a grown file.
fn over_limit_sentence(rel: &str, over: &Observed) -> String {
    format!("{} — {rel}: 수리 전 내용과도 수리 결과와도 다른 파일로 잽니다(상태로 매기지 않습니다) — 이 부서의 워커가 합칩니다", over.describe())
}

fn canon_list(states: &[(String, TargetState)]) -> Vec<(String, String)> {
    states.iter().map(|(r, s)| (r.clone(), s.canon())).collect()
}

/// RULINGS CB1 / CG / T8b: a lane's composed (promoted) MASTER directive is never written by
/// propagation.
fn promoted_directive(pack: &Path, rec: &RepairRecord) -> Option<String> {
    let key = super::types::fold_name("directives/MASTER_DIRECTIVE.md");
    ledger::file_targets(rec)
        .find(|f| super::types::fold_name(&f.rel) == key)
        .filter(|_| crate::pack::ceo_promoted_in(pack))
        .map(|f| format!("{}: 이 부서의 지침은 CEO 조립본입니다 — 전파로 바꾸지 않습니다(이 부서의 워커가 합칩니다)", f.rel))
}

/// The decision of one repair's row in this lane (§4.2 of the plan). `Ok(Some(state))` = decided;
/// `Ok(None)` = left as it was this tick (busy, generation unknown, a step not available).
fn decide(env: &LaneEnv<'_>, rec: &RepairRecord, bound: &Bound, report: &mut TickReport) -> Result<Option<LaneState>, RepairError> {
    let root = env.op.root;
    let lane = env.op.lane;
    let id = &rec.id;
    // EJ4: the repair's ONE guard for the decision and its writes (tried; held → next tick)
    let Some(_guard) = super::guard::RepairGuard::try_take(root, id) else {
        report.left.push((id.clone(), super::guard::BUSY.to_string()));
        return Ok(None);
    };
    let stored = ledger::read_lane_in(root, id, lane)?;
    let mut row = match &stored {
        Some(r) => r.clone(),
        None => new_row(id, lane, env.op.now),
    };
    // RULINGS LA1 / LB — an OPEN probation bundle is T6's: no decision ends, replaces, drops or re-stamps
    // it, and no decision re-applies R under it (P2, the "already there" branch, the door are never
    // reached with one). The ONE exception (LB2): the after-apply check of THIS lane's own propagate that
    // stopped before its check (적용됨) — and only while the bundle's `expected`, the row's `applied` and
    // R's current result agree and every target still holds that result; anything else is left to T6
    // (after T6 closes an older bundle, P2 delivers the newer result)
    if open_bundle(&row) {
        let ours_now = row.state == LaneState::Applied
            && row.applied == rec.committed
            && row.probation.as_ref().is_some_and(|p| p.expected == rec.committed);
        if !ours_now {
            return Ok(Some(row.state));
        }
        // a target that cannot be measured (or is over the read limit) is not "still at the result": T6
        let live = match live_states(env.op.pack, rec) {
            Ok(l) => l,
            Err(_unmeasured) => return Ok(Some(row.state)),
        };
        if canon_list(&live) != rec.committed {
            return Ok(Some(row.state));
        }
        let stamp = Stamp::take(env, rec, Some(&live));
        return check_live(env, stored.as_ref(), row, rec, None, &stamp, report);
    }
    // T6's probation in THIS lane returned or failed the propagated apply (its closure `실패 — …` /
    // `되돌려짐 — …` on a row of the CURRENT result) while R is still in force: the lane does not hold R
    // — 충돌 for its worker (H8), never "검증됨" over files that were put back
    let closed_failed = row.probation.as_ref().and_then(|p| p.closed.as_deref()).is_some_and(|c| c.starts_with(apply::CLOSED_FAILED) || c.starts_with(apply::CLOSED_REVERTED));
    // IV1: a decision taken from the record and the row only (no state read yet) has its stamp now
    let stamp0 = Stamp::take(env, rec, None);
    if closed_failed && row.applied == rec.committed && row.state != LaneState::Conflict {
        return finish(env, rec, stored.as_ref(), row, LaneState::Conflict, "이 부서의 시험 기간 재검사가 전파된 수리를 되돌렸거나 실패로 닫았습니다 — 이 부서의 워커가 맡습니다", &stamp0, report);
    }
    // P2: a row whose applied result is not the record's current result goes back to 대기; its
    // previous applied result is a valid pre-image — a merge row's bytes are not (interpretation 41)
    let mut prev_applied: Option<LaneRecord> = None;
    let mut prev_was_merge = false;
    if !row.applied.is_empty() && row.applied != rec.committed {
        prev_applied = stored.clone();
        prev_was_merge = row.merge.is_some();
        let old = std::mem::take(&mut row.applied);
        row.applied_history.push(old);
        if let Some(m) = row.merge.take() {
            row.merge_history.push(m);
        }
        row.state = LaneState::Pending;
    }
    // interpretation 42 (R7): a merge pointing to a repair no longer in force → 대기
    if let Some(v) = row.merge.as_ref().and_then(|m| m.via_repair.clone()) {
        let alive = matches!(ledger::read_record_in(root, &v), Ok(Some(r)) if in_force(&r));
        if !alive {
            if let Some(m) = row.merge.take() {
                row.merge_history.push(m);
            }
            row.state = LaneState::Pending;
        }
    }
    // an unchanged 검증됨 row costs nothing more this tick (no classification, no file read): a change of
    // its files is the verify-only pass's (directory / generation) or T6's probation's
    if row.state == LaneState::Verified && stored.as_ref() == Some(&row) {
        return Ok(Some(LaneState::Verified));
    }
    let approval = is_approval_class(rec.classification) || {
        let mut any = false;
        for f in ledger::file_targets(rec) {
            any |= is_approval_class((env.classify)(&f.rel)?);
        }
        any
    };
    // RULINGS HJ1 — THE RULE OF THE CORE: a boot-critical / protection-related repair is never
    // written by the daemon into a lane that did not make it
    let receiving_approval = approval && rec.origin_lane != *lane;
    if !receiving_approval && row.state == LaneState::Conflict {
        // H8: a general conflict ends only through the lane worker's merge + `recheck` (no file read)
        if stored.as_ref() != Some(&row) && !publish_row(env, rec, stored.as_ref(), &row, &stamp0, report)? {
            return Ok(None);
        }
        return Ok(Some(LaneState::Conflict));
    }
    let live = match live_states(env.op.pack, rec) {
        Ok(l) => l,
        Err(why) => {
            // RULINGS KF1 — the SAME observation is published once (an approval-class row in a receiving
            // lane never takes the general 충돌 early return above): the stored 충돌 row of THIS repair,
            // unchanged by this decision, already carries exactly this sentence — the target, its measured
            // length and the engine's limit (or the read failure). That sentence is the key: never a hash
            // (JH1), and a different length or another target is a different observation, evaluated again.
            let said: String = why.chars().take(400).collect();
            if row.state == LaneState::Conflict && stored.as_ref() == Some(&row) && row.reason == said {
                return Ok(Some(LaneState::Conflict));
            }
            return finish(env, rec, stored.as_ref(), row, LaneState::Conflict, &why, &stamp0, report);
        }
    };
    // IV1 — THE stamp of this decision: the record, the generation and instance, every target's state as
    // read just now; every later write for it is checked against THIS, never against a fresh reading
    let stamp = Stamp::take(env, rec, Some(&live));
    #[cfg(test)]
    seam(&AFTER_DECISION, env.op.pack);
    if receiving_approval {
        return approval_row(env, stored.as_ref(), row, rec, &live, &stamp, report);
    }
    match row.state {
        LaneState::Verified => {
            if !publish_row(env, rec, stored.as_ref(), &row, &stamp, report)? {
                return Ok(None);
            }
            return Ok(Some(LaneState::Verified));
        }
        LaneState::Applied => {
            // a stop between the apply and the lane's check: the check now, when every target still
            // holds what was applied
            if canon_list(&live) == *recorded_result(&row) || canon_list(&live) == row.applied {
                return check_live(env, stored.as_ref(), row, rec, None, &stamp, report);
            }
            row.state = LaneState::Pending;
        }
        LaneState::Conflict | LaneState::Pending => {}
    }
    decide_pending(env, stored.as_ref(), row, rec, &live, approval, prev_applied.as_ref(), prev_was_merge, bound, &stamp, report)
}

/// The sentence of an approval-class row in a lane that did not make the repair (O1(c) / P5 · HJ1):
/// true, and what to do now.
pub fn approval_conflict_text(rec: &RepairRecord) -> String {
    let files: Vec<&str> = ledger::file_targets(rec).map(|f| f.rel.as_str()).collect();
    let trigger = match rec.trigger {
        super::types::Trigger::OwnerOrder => "owner-order",
        super::types::Trigger::Grant => "grant",
        super::types::Trigger::Update => "update",
    };
    approval_conflict_text_on(&files.join(" "), trigger, rec.id.as_str(), super::platform::on_windows())
}

/// The sentence of [`approval_conflict_text`] per OS form (A5795). The stored row is cut at 400 characters
/// ([`finish_as`]): the Windows form says the facts first, so only the command can be cut.
fn approval_conflict_text_on(files: &str, trigger: &str, id: &str, windows: bool) -> String {
    if windows {
        return format!("{APPROVAL_CONFLICT_PREFIX} — {WINDOWS_REPAIR_TRUTH_KO} · 이 부서의 후보를 준비하려면: cys repair begin --files {files} --trigger {trigger} --resolves {id}");
    }
    format!(
        "{APPROVAL_CONFLICT_PREFIX} — 이 부서의 워커가 `cys repair begin --files {files} --trigger {trigger} --resolves {id}` 로 이 부서의 수리를 시작해 후보를 만들고, 리뷰어 두 서명과 주인의 최종 승인을 받습니다(cys repair status · {AWAITING_FINAL_APPROVAL_EN})"
    )
}

/// The cause of the origin lane's own approval-class row whose approved bytes are not live any more, per
/// OS form (A5795).
fn approved_bytes_gone_text(windows: bool) -> String {
    if windows {
        return format!("이 부서에서 승인되어 적용된 수리의 내용이 지금 살아 있지 않습니다 — 다시 적용할 후보를 이 부서의 수리로 준비할 수 있습니다(cys repair status) — {WINDOWS_REPAIR_TRUTH_KO}");
    }
    "이 부서에서 승인되어 적용된 수리의 내용이 지금 살아 있지 않습니다 — 다시 적용하려면 이 부서의 수리로 후보·리뷰어 두 서명·주인의 최종 승인을 거칩니다(cys repair status)".to_string()
}

/// RULINGS HJ1 (+ U1 (a), R6, R7, interpretation 42) — a row of a boot-critical / protection-related
/// repair R in a lane that did NOT make it. The daemon never writes R's bytes here. The row becomes
/// `검증됨` only when R's check passes on the live files AND every live target is an APPROVED copy in
/// this lane — the F9 evidence of an R′ of this lane with `resolves: R` (the merge record points to
/// R′); otherwise it is `충돌` with the O1(c) cause (re-evaluated only when the live files change).
/// ★Unit T7d's identical apply would stand in front of the final `충돌` — nothing of it is built here.
fn approval_row(
    env: &LaneEnv<'_>,
    stored: Option<&LaneRecord>,
    mut row: LaneRecord,
    rec: &RepairRecord,
    live: &[(String, TargetState)],
    stamp: &Stamp,
    report: &mut TickReport,
) -> Result<Option<LaneState>, RepairError> {
    if row.state == LaneState::Verified {
        if stored != Some(&row) && !publish_row(env, rec, stored, &row, stamp, report)? {
            return Ok(None);
        }
        return Ok(Some(LaneState::Verified));
    }
    let now = canon_list(live);
    if row.state == LaneState::Conflict && now == row.conflict_live && stored == Some(&row) {
        return Ok(Some(LaneState::Conflict)); // nothing changed since the conflict: no loop, no check
    }
    // U1 (a) / R6: every live target an approved copy here, by an R′ of THIS lane resolving R
    let mut via: Option<RepairId> = None;
    let mut approved = !live.iter().all(|(_, st)| *st == TargetState::Absent);
    for (rel, st) in live {
        if *st == TargetState::Absent {
            continue;
        }
        match apply::resolve_approved_copy_in(env.op.root, env.op.pack, env.op.lane, rel) {
            apply::ApprovedCopy::Approved { id, state, .. } if state == *st && id != rec.id => {
                let resolves_r = matches!(ledger::read_record_in(env.op.root, &id), Ok(Some(b))
                    if b.resolves.as_ref() == Some(&rec.id) && b.origin_lane == *env.op.lane && in_force(&b));
                if resolves_r && via.as_ref().is_none_or(|v| *v == id) {
                    via = Some(id);
                } else {
                    approved = false;
                }
            }
            _ => approved = false,
        }
    }
    if approved {
        if let Some(v) = via {
            let merge = MergeRecord {
                by_seat: 0,
                result: now.clone(),
                changed: true,
                note: format!("이 부서의 승인된 수리 {} 로 맞춤", v.as_str()),
                via_repair: Some(v),
            };
            return check_live(env, stored, row, rec, Some(merge), stamp, report);
        }
    }
    row.conflict_live = now;
    finish(env, rec, stored, row, LaneState::Conflict, &approval_conflict_text(rec), stamp, report)
}

/// Publishes the row in `state` with `why` (a 충돌 records the live states — R1) — through `publish`
/// (IK3 / IG5: the lock tried, the record read again; changed → nothing written).
#[allow(clippy::too_many_arguments)]
fn finish(
    env: &LaneEnv<'_>,
    rec: &RepairRecord,
    stored: Option<&LaneRecord>,
    row: LaneRecord,
    state: LaneState,
    why: &str,
    stamp: &Stamp,
    report: &mut TickReport,
) -> Result<Option<LaneState>, RepairError> {
    finish_as(env, rec, stored, row, state, why, Publication::plain(stamp), report)
}

/// `finish` with the publication's kind (IQ1 / IQ2 for the result of a check made outside the lock).
#[allow(clippy::too_many_arguments)]
fn finish_as(
    env: &LaneEnv<'_>,
    rec: &RepairRecord,
    stored: Option<&LaneRecord>,
    mut row: LaneRecord,
    state: LaneState,
    why: &str,
    how: Publication<'_>,
    report: &mut TickReport,
) -> Result<Option<LaneState>, RepairError> {
    row.state = state;
    row.reason = why.chars().take(400).collect(); // IK2: the reason travels with the row
    if state == LaneState::Conflict && row.conflict_live.is_empty() {
        // R1: the live states at the conflict (display; an unreadable member leaves the list empty)
        if let Ok(l) = live_states(env.op.pack, rec) {
            row.conflict_live = canon_list(&l);
        }
    }
    row.updated_at = env.op.now;
    if !publish_row_as(env, rec, stored, &row, how, report)? {
        return Ok(None);
    }
    report.rows.push((row.repair.clone(), state, why.to_string()));
    Ok(Some(state))
}

/// The closure of a row whose lane had nothing of its own replaced (it already held R's result — RULINGS
/// IG3): the timing record is kept, no 24-hour re-check (T6's probation skips a closed bundle), no report.
pub const NOTHING_REPLACED_HERE: &str = "사용 중 — 이 부서는 이미 이 수리의 결과를 갖고 있었습니다(이 부서에서 바꾼 것이 없어 24시간 시험 기간이 없습니다)";

/// The closure of a lane's failed check after THIS lane applied R (C11 11.4): on macOS the return of
/// this lane's operations is owed to T6's probation; on Windows the automatic return is off.
fn failed_closure(env: &LaneEnv<'_>, why: &str) -> String {
    let closed = if env.op.form == ApplyForm::Exchange {
        format!("{} — {} · 적용 뒤 이 부서의 검사 실패: {why}", apply::CLOSED_FAILED, apply::RETURN_OWED)
    } else {
        format!("{} — 적용 뒤 이 부서의 검사 실패(윈도우: 자동으로 되돌리지 않음): {why}", apply::CLOSED_FAILED)
    };
    closed.chars().take(400).collect()
}

/// RULINGS IG3 — evidence that THIS lane applied R's current result itself: a completed (`applied`)
/// door operation of kind `propagate`, of this lane, for R, bound to the present generation, whose
/// incoming state is R's committed state of that file AND the live state now (the write-ahead records
/// of 1.13). `Ok(Some(at))` = the time of the latest such operation; `Ok(None)` = none; `Err` = the
/// records cannot be read (nothing is decided on a partial log).
fn own_apply_evidence(env: &LaneEnv<'_>, rec: &RepairRecord, live: &[(String, TargetState)], bound: &Bound) -> Result<Option<f64>, String> {
    let Bound::Known(gen) = bound else { return Ok(None) };
    let mut at: Option<f64> = None;
    for op in super::wal::list_checked_in(env.op.root, &rec.id)? {
        if op.lane_key != *env.op.lane || !op.finished || op.outcome.as_deref() != Some("applied") || op.pack_generation.as_ref() != Some(gen) {
            continue;
        }
        // JA1 / IG3: THIS lane's completed hook unit for R (also one T6's recovery completed after a
        // stop) is evidence that this lane applied R — its row gets the probation bundle (the return of
        // a hook repair is the re-registration T6's revert does)
        if op.kind == "hook-unregister" && ledger::hook_lines(rec).next().is_some() {
            at = Some(at.map_or(op.updated_at, |a| a.max(op.updated_at)));
            continue;
        }
        if op.kind != "propagate" {
            continue;
        }
        let committed = rec.committed.iter().find(|(r, _)| *r == op.rel).map(|(_, c)| c.as_str());
        let live_now = live.iter().find(|(r, _)| *r == op.rel).map(|(_, st)| st.canon());
        if committed == Some(op.incoming.as_str()) && live_now.as_deref() == Some(op.incoming.as_str()) {
            at = Some(at.map_or(op.updated_at, |a| a.max(op.updated_at)));
        }
    }
    Ok(at)
}

/// J2 / 11.4: R's check on the LIVE files of this lane → `검증됨` (with the merge record restored or
/// given, `CheckTiming`s recorded — R5), else `충돌`.
fn check_live(
    env: &LaneEnv<'_>,
    stored: Option<&LaneRecord>,
    mut row: LaneRecord,
    rec: &RepairRecord,
    merge: Option<MergeRecord>,
    stamp: &Stamp,
    report: &mut TickReport,
) -> Result<Option<LaneState>, RepairError> {
    // IQ1 / IV1: this check is attached to the decision's stamp — its result is published only if the
    // stamp still holds inside the lock (never re-based on a fresh reading taken here)
    let timings = match run_checks(env, rec, env.op.pack, true) {
        Ok(t) => t,
        Err(why) => {
            // IG3 / 11.4: a lane that applied R itself (an open probation bundle) owes the return of its
            // own operations, as after an uninterrupted apply
            if let Some(p) = row.probation.as_mut().filter(|p| p.closed.is_none()) {
                p.closed = Some(failed_closure(env, &why));
            }
            return finish_as(env, rec, stored, row, LaneState::Conflict, &format!("이 부서의 검사 실패 — {why}"), Publication::checked(stamp, false), report);
        }
    };
    row.applied = rec.committed.clone();
    if merge.is_some() {
        row.merge = merge;
    }
    row.conflict_live.clear();
    // R5 / IG3: the check's timing record is persisted in BOTH cases — in the open probation bundle of a
    // lane that applied R itself, or in a CLOSED bundle of a lane that replaced nothing (no 24-hour
    // re-check: there is nothing of its own to return to)
    match row.probation.as_mut() {
        Some(p) => {
            if p.check_timings.is_empty() {
                p.check_timings = timings;
            }
        }
        None => {
            let g = apply::pack_generation(env.op.pack);
            row.probation = Some(ledger::Probation {
                pack_generation: g.version,
                pro_revision: g.pro_revision,
                applied_at: env.op.now,
                expected: rec.committed.clone(),
                closed: Some(NOTHING_REPLACED_HERE.to_string()),
                check_timings: timings,
                check_timeouts: Vec::new(),
            });
        }
    }
    // IG2 + IQ2: the tombstones of a deleting repair are completed INSIDE the publication's lock, after
    // the record and the checked states were validated again — one unit with the 검증됨 row
    finish_as(env, rec, stored, row, LaneState::Verified, "이 부서의 검사 통과", Publication::checked(stamp, true), report)
}

/// R's recorded check of every FILE target whose result is a file, against `root` (the live pack, or
/// a copy). `Err` = a failure, a timeout or a check that could not run (never "passed").
fn run_checks(env: &LaneEnv<'_>, rec: &RepairRecord, root: &Path, measure_reference: bool) -> Result<Vec<ledger::CheckTiming>, String> {
    let mut timings = Vec::new();
    for f in ledger::file_targets(rec) {
        if !matches!(result_state(rec, &f.rel)?, TargetState::File { .. }) {
            continue;
        }
        let deadline = apply::check_deadline(&f.rel);
        let out = (env.check)(&f.rel, root, deadline).map_err(|e| format!("{}: 검사를 돌릴 수 없습니다({e:?})", f.rel))?;
        match out.result {
            CheckResult::Pass => timings.push(ledger::CheckTiming {
                rel: f.rel.clone(),
                check_ms: out.ms,
                reference_kind: apply::check_kind_of(&f.rel),
                // RULINGS IG4 — the reference measured in THIS lane at its apply, exactly as T6's origin
                // apply records it (`reference(check_kind_of(rel), deadline).ok()`, its `ms`; 0 when it
                // could not run — T6's attribution then never blames, the conservative side)
                reference_ms: if measure_reference { (env.reference)(apply::check_kind_of(&f.rel), deadline).ok().map(|x| x.ms).unwrap_or(0) } else { 0 },
            }),
            CheckResult::Fail(m) => return Err(format!("{}: {m}", f.rel)),
            CheckResult::Timeout => return Err(format!("{}: 검사 시간 초과", f.rel)),
        }
    }
    Ok(timings)
}

/// A 대기 row (§4.2 / §4.4 of the plan).
#[allow(clippy::too_many_arguments)]
fn decide_pending(
    env: &LaneEnv<'_>,
    stored: Option<&LaneRecord>,
    mut row: LaneRecord,
    rec: &RepairRecord,
    live: &[(String, TargetState)],
    approval: bool,
    prev_applied: Option<&LaneRecord>,
    prev_was_merge: bool,
    bound: &Bound,
    stamp: &Stamp,
    report: &mut TickReport,
) -> Result<Option<LaneState>, RepairError> {
    if let Some(why) = promoted_directive(env.op.pack, rec) {
        return finish(env, rec, stored, row, LaneState::Conflict, &why, stamp, report);
    }
    // the position of every target
    let mut positions: Vec<(String, Position)> = Vec::new();
    for (rel, st) in live {
        let result = match result_state(rec, rel) {
            Ok(r) => r,
            Err(why) => return finish(env, rec, stored, row, LaneState::Conflict, &why, stamp, report),
        };
        let pre = ledger::file_targets(rec).find(|f| f.rel == *rel).map(|f| f.pre.state());
        let prev = prev_applied.and_then(|p| p.applied.iter().find(|(r, _)| r == rel)).and_then(|(_, c)| apply::state_of_canon(c));
        let pos = if *st == result {
            Position::AtResult
        } else if pre.as_ref() == Some(st) && !prev_was_merge {
            Position::AtPre
        } else if prev.as_ref() == Some(st) && !prev_was_merge {
            Position::AtPrevApplied
        } else if result == TargetState::Absent && matches!(st, TargetState::File { .. }) {
            // HH1 / 11.3: delete only if byte-identical to known vendor content; anything else → 충돌
            match Recorded::released(env.op.pack, rel, env.sources) {
                Some(r) => Position::AtVendor(r),
                None => Position::Other,
            }
        } else {
            Position::Other
        };
        positions.push((rel.clone(), pos));
    }
    let all_result = positions.iter().all(|(_, p)| *p == Position::AtResult);
    if all_result {
        // "already there" (I7(4) / J2): no file write; the hook lines (under the tried lock, the record
        // read again — IK3 / IG5), then this lane's own check (outside the lock)
        let unit = match locked_hook_step(env, rec, stamp, stored) {
            Ok(u) => u,
            Err(left) => {
                report.left.push((rec.id.clone(), left));
                return Ok(None);
            }
        };
        if let Some(why) = unit.conflict {
            return finish(env, rec, stored, row, LaneState::Conflict, &why, stamp, report);
        }
        // JA1: a hook unit that began writing has left its trace on the row (its new `stored`)
        let traced = unit.traced.clone();
        let stored = match &traced {
            Some(t) => Some(t),
            None => stored,
        };
        if let Some(t) = &traced {
            row = t.clone();
        }
        if unit.failed {
            report.rows.push((rec.id.clone(), LaneState::Conflict, unit.trace.clone().unwrap_or_default()));
            return Ok(Some(LaneState::Conflict));
        }
        row.merge = None;
        // IG3: "already there" because THIS lane applied R and stopped before its row (evidence: its own
        // completed door operations) → the probation bundle, as if the write had not been interrupted
        match own_apply_evidence(env, rec, live, bound) {
            Ok(Some(at)) => {
                // IQ3: the row this lane's uninterrupted apply would have written — R's committed result
                // as `applied` (what T6's `revert_in` / `revertible_here` return), no merge state — BEFORE
                // the check, so every later path (pass, fail, time-out) acts on a RETURNABLE row
                row.applied = rec.committed.clone();
                row.merge_base.clear();
                row.merge_lock = None;
                row.conflict_live.clear();
                row.approval_ref = None;
                let (version, pro) = bound.row_fields();
                row.probation = Some(ledger::Probation {
                    pack_generation: version,
                    pro_revision: pro,
                    applied_at: at,
                    expected: rec.committed.clone(),
                    closed: None,
                    check_timings: Vec::new(),
                    check_timeouts: Vec::new(),
                });
            }
            Ok(None) => row.probation = None,
            Err(why) => {
                report.left.push((rec.id.clone(), format!("이 부서의 동작 기록을 읽을 수 없어 이번 차례에는 결정하지 않습니다 — {why}")));
                return Ok(None);
            }
        }
        let out = check_live(env, stored, row, rec, None, stamp, report)?;
        if out.is_none() {
            // JA1: the row keeps the hook unit's trace — the reason says it and why nothing more was written
            if let Some(trace) = &unit.trace {
                let then = report.left.iter().rev().find(|(i, _)| *i == rec.id).map(|(_, w)| w.clone()).unwrap_or_default();
                report.left.push((rec.id.clone(), after_trace(trace, &then)));
            }
        }
        return Ok(out);
    }
    // interpretation 35: a kept merge result OF THE CURRENT RESULT (the row's recorded base is the
    // record's current result — never after a re-commit, P2 / interpretation 41) that is live again is
    // taken back as current; a merge through a lane repair (`via_repair`) is never restored here
    if prev_applied.is_none() && row.applied == rec.committed {
        if let Some(i) = row.merge_history.iter().rposition(|m| m.via_repair.is_none() && m.result == canon_list(live)) {
            let m = row.merge_history.remove(i);
            return check_live(env, stored, row, rec, Some(m), stamp, report);
        }
    }
    if positions.iter().any(|(_, p)| *p == Position::Other) {
        let why = if prev_was_merge {
            "다시 확정된 수리의 결과와 이 부서가 합친 내용이 다릅니다 — 이 부서의 워커가 다시 합칩니다"
        } else {
            "이 부서의 파일이 수리 전 내용과도 수리 결과와도 다릅니다 — 이 부서의 워커가 합칩니다"
        };
        return finish(env, rec, stored, row, LaneState::Conflict, why, stamp, report);
    }
    if approval {
        // the ORIGIN's own approval-class row (receiving lanes never reach here — HJ1): its approved
        // bytes are not live any more; the daemon writes nothing without a new approval
        return finish(env, rec, stored, row, LaneState::Conflict, &approved_bytes_gone_text(super::platform::on_windows()), stamp, report);
    }
    if *bound == Bound::Unknown {
        let why = "팩 세대를 알 수 없어 이번 차례에는 적용하지 않습니다";
        report.left.push((rec.id.clone(), why.into()));
        if stored.is_none() {
            row.reason = why.into();
            publish_row(env, rec, None, &row, stamp, report)?;
        }
        return Ok(None);
    }
    apply_general(env, stored, row, rec, &positions, prev_applied, bound, stamp, report)
}

/// The hook unit of a hook-unregistration repair in this lane (X1 / Y1 · IZ1 (b)): T6's hook step with
/// `guard` run right before its first durable write.
fn hook_step(env: &LaneEnv<'_>, rec: &RepairRecord, guard: &dyn Fn() -> Result<(), String>) -> HookOutcome {
    if ledger::hook_lines(rec).next().is_none() {
        return HookOutcome::Nothing;
    }
    match (env.hooks)(&rec.id, env.op.lane, HookStep::Unregister, guard) {
        Ok(HookUnitEnd::Nothing) => HookOutcome::Nothing,
        Ok(HookUnitEnd::Refused(why)) => HookOutcome::Refused(why),
        Ok(HookUnitEnd::Ran { op, lines, result: Ok(_) }) => HookOutcome::Done(format!("이 부서의 훅 등록을 해제했습니다(작업 {op}: {})", lines.join(", ")), op),
        Ok(HookUnitEnd::Ran { op, lines, result: Err(e) }) => {
            HookOutcome::FailedAfter(format!("이 부서의 훅 등록 해제를 시작했으나 마치지 못했습니다(작업 {op}: {}) — {e:?}", lines.join(", ")))
        }
        Err(e) => HookOutcome::FailedBefore(format!("훅 등록 해제를 이 부서에서 마치지 못했습니다(아무것도 바꾸지 않음) — {e:?}")),
    }
}

/// How the hook unit of a decision ended (RULINGS IZ1 (b) / JA1).
enum HookOutcome {
    /// R names no hook line.
    Nothing,
    /// The guard refused right before the unit's first durable write: nothing was written.
    Refused(String),
    /// Failed before any durable write (the dry run or the settings could not be measured).
    FailedBefore(String),
    /// The unit began AND finished its writes — this sentence is its trace (the operation, what changed),
    /// and the id of its operation record (JI1: what the call changed is READ from that record).
    Done(String, String),
    /// The unit began its writes and did not finish them — its trace (the operation, the error).
    FailedAfter(String),
}

/// The guard of a hook unit: the decision's stamp measured again (strict) — run by T6's hook step after
/// its dry run and its settings measurement, right before its first durable write (IZ2).
fn stamp_guard<'s>(env: &'s LaneEnv<'_>, rec: &'s RepairRecord, stamp: &'s Stamp) -> impl Fn() -> Result<(), String> + 's {
    move || stamp.holds(env, rec, true).map_err(str::to_string)
}

/// RULINGS JA1 — a hook unit that BEGAN its durable writes leaves its trace on the lane's row, whether
/// or not R is still what the decision saw: called inside the unit's own lock, with no stamp (it
/// records what THIS lane changed). The row keeps its state (a new one is 대기), or becomes 충돌 when the
/// unit could not finish; its reason is the trace. Returns the row as written.
fn record_hook_trace(env: &LaneEnv<'_>, rec: &RepairRecord, stored: Option<&LaneRecord>, trace: &str, failed: bool) -> Result<Option<LaneRecord>, RepairError> {
    let mut row = match stored {
        Some(r) => r.clone(),
        None => new_row(&rec.id, env.op.lane, env.op.now),
    };
    if failed {
        row.state = LaneState::Conflict;
        if let Ok(l) = live_states(env.op.pack, rec) {
            row.conflict_live = canon_list(&l);
        }
    }
    row.reason = trace.chars().take(400).collect();
    row.updated_at = env.op.now;
    Ok(if write_row_if(env, stored, &row)? { Some(row) } else { None })
}

/// JA1: the reason of a row that carries a hook unit's trace when the decision's row could not be
/// published after it (true: the unit DID write — never "nothing was written").
fn after_trace(trace: &str, then: &str) -> String {
    let cause = if then == RECORD_CHANGED {
        "수리 기록이 바뀌었습니다(되돌림·대체·다시 확정)".to_string()
    } else if then == STATES_CHANGED {
        "이 부서의 대상 파일·팩 세대·팩 식별 중 하나가 바뀌었습니다".to_string()
    } else {
        then.to_string()
    };
    format!("{trace} — 그 뒤 {cause} — 이 결정의 나머지는 쓰지 않았고 다음 차례에 새로 결정합니다")
}

/// What `locked_hook_step` did: `conflict` = the unit failed BEFORE writing (the caller publishes 충돌,
/// validated); `trace` = the unit began writing — its trace, ALREADY on the row (`traced` = that row,
/// the caller's new `stored`); `failed` = it began and did not finish (the row is already 충돌).
#[derive(Default)]
struct HookUnitDone {
    conflict: Option<String>,
    trace: Option<String>,
    traced: Option<LaneRecord>,
    failed: bool,
    /// The operation id of a unit that finished (JI1: `recheck`'s answer reads that record).
    op: Option<String>,
}

/// The hook unit of the "already there" arm and of `recheck` (IZ1 (b)), inside the tried pack-apply
/// lock: T6's hook step runs with the stamp guard (validated after its dry run, right before its first
/// durable write); a unit that began writing leaves its trace on the row inside the SAME lock (JA1).
/// `Err(why)` = not run (the lock held, the stamp changed before the unit's first write): nothing written.
fn locked_hook_step(env: &LaneEnv<'_>, rec: &RepairRecord, stamp: &Stamp, stored: Option<&LaneRecord>) -> Result<HookUnitDone, String> {
    if ledger::hook_lines(rec).next().is_none() {
        return Ok(HookUnitDone::default());
    }
    let ran = crate::pack_apply_lock::try_with_apply_lock(env.apply_lock, || -> Result<HookUnitDone, String> {
        let guard = stamp_guard(env, rec, stamp);
        match hook_step(env, rec, &guard) {
            HookOutcome::Nothing => Ok(HookUnitDone::default()),
            HookOutcome::Refused(why) => Err(why),
            HookOutcome::FailedBefore(why) => Ok(HookUnitDone { conflict: Some(why), ..HookUnitDone::default() }),
            HookOutcome::Done(trace, op) => {
                let traced = record_hook_trace(env, rec, stored, &trace, false).map_err(|e| format!("{trace} — 그 흔적을 행에 남기지 못했습니다({e:?})"))?;
                Ok(HookUnitDone { trace: Some(trace), traced, op: Some(op), ..HookUnitDone::default() })
            }
            HookOutcome::FailedAfter(trace) => {
                let traced = record_hook_trace(env, rec, stored, &trace, true).map_err(|e| format!("{trace} — 그 흔적을 행에 남기지 못했습니다({e:?})"))?;
                Ok(HookUnitDone { trace: Some(trace), traced, failed: true, ..HookUnitDone::default() })
            }
        }
    });
    match ran {
        Ok(Some(r)) => r,
        Ok(None) => Err(LOCK_BUSY_ROW.to_string()),
        Err(why) => Err(format!("팩 적용 잠금을 확인할 수 없습니다 — {why}")),
    }
}

/// RULINGS IG2 — an applied / verified row of a DELETING repair implies THIS lane's tombstone: every
/// deletion of R (a pre-image present, the committed result absent) whose target is absent here is
/// recorded in this lane's file — idempotently (`tombstones::record_in` keeps one entry), also when the
/// lane was at the result from the start or a stop fell between the door operation and its tombstone
/// (else the next update would put the vendor file back). `Err` = the reason (→ 충돌).
fn ensure_tombstones(env: &LaneEnv<'_>, rec: &RepairRecord) -> Result<(), String> {
    for f in ledger::file_targets(rec) {
        if f.pre == ledger::PreImage::Absent || result_state(rec, &f.rel)? != TargetState::Absent {
            continue;
        }
        // JH1: a file over the engine's read limit is PRESENT (a measured difference) — not at the
        // deletion's result, so no tombstone
        match TargetState::observe(&env.op.pack.join(&f.rel)) {
            Ok(Observed::State(TargetState::Absent)) => {}
            Ok(_) => continue,
            Err(e) => return Err(format!("{}: 읽을 수 없습니다 — {e:?}", f.rel)),
        }
        let t = super::tombstones::Tombstone { rel: f.rel.clone(), kind: super::tombstones::TombstoneKind::File, repair: rec.id.clone() };
        super::tombstones::record_in(env.op.root, env.op.lane, &t).map_err(|e| format!("{}: 삭제 표식(묘비) 기록 실패 — {e:?}", f.rel))?;
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Test-only (IG2): a stop right after a door operation completed, before its tombstone.
    pub(crate) static STOP_AFTER_DOOR_OP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How the door phase of one repair ended (IK3 / IG5 — everything here ran under ONE tried lock).
enum DoorEnd {
    /// Every target applied, the hook step done, the row published as 적용됨 (this is the row).
    Applied(LaneRecord),
    /// A door refusal / a tombstone or hook error → 충돌 with this reason (published after the lock).
    Conflict(String),
    /// Nothing written: the lock was held, or the record changed before the first operation, or the
    /// generation moved (Superseded) — the row stays as it was; `bool` = write a NEW 대기 row.
    Left(String, bool),
    /// RULINGS IG5 + IO1 — the record changed AFTER some targets were applied: no further target, the row
    /// already PUBLISHED as 충돌 (inside this lock) with its reason; nothing put back.
    ChangedMidway(String),
}

/// This lane's own scratch folder for the copy-check (removed on every exit; a leftover of a dead
/// process is swept at the next tick).
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0); // our own scratch copy — never the ledger or a pack
    }
}

fn scratch_prefix(lane: &LaneKey) -> String {
    format!(".propagate-{}-", lane.0)
}

/// Removes leftovers `lanes/.propagate-<lane>-<pid>-<n>` of OTHER processes (exact names only): only
/// this lane's daemon makes this lane's scratch and one daemon runs per lane (the startup lock), so a
/// scratch of another pid is a previous incarnation's.
fn sweep_own_scratch(root: &Path, lane: &LaneKey) {
    let dir = root.join("lanes");
    let Ok(rd) = std::fs::read_dir(&dir) else { return }; // nothing to sweep (absent or unreadable — retried next tick)
    let prefix = scratch_prefix(lane);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(rest) = name.strip_prefix(&prefix) else { continue };
        let mut parts = rest.split('-');
        let (Some(pid), Some(n), None) = (parts.next(), parts.next(), parts.next()) else { continue };
        if pid.parse::<u32>().is_err() || n.parse::<u128>().is_err() || pid == std::process::id().to_string() {
            continue;
        }
        let _ = std::fs::remove_dir_all(dir.join(&name)); // a dead process's scratch copy (exact name)
    }
}

/// Copies `src` into `dst` from ONE bounded read ([`read_pack_file_bounded`]), checking that the
/// bytes' hash AND the mode of that same handle are exactly `want` (a file state).
fn copy_checked(src: &Path, dst: &Path, want: &TargetState) -> Result<(), String> {
    let TargetState::File { sha256, mode } = want else {
        return Err("파일 상태가 아닙니다".into());
    };
    let (bytes, got_mode) = read_pack_file_bounded(src)?;
    if sha256_hex(&bytes) != *sha256 || got_mode != *mode {
        return Err(format!("{}: 내용이나 권한이 수리 결과({})와 다릅니다", src.display(), want.canon()));
    }
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    apply::write_new(dst, &bytes, *mode).map_err(|e| format!("{e:?}"))
}

/// A mode-only change: this lane's own bytes (their hash equal to the result's) with the result's
/// mode — read from one handle, the hash checked.
fn copy_checked_bytes_of(src: &Path, dst: &Path, want: &TargetState) -> Result<(), String> {
    let TargetState::File { sha256, mode } = want else {
        return Err("파일 상태가 아닙니다".into());
    };
    let (bytes, _) = read_pack_file_bounded(src)?;
    if sha256_hex(&bytes) != *sha256 {
        return Err(format!("{}: 내용이 수리 결과와 다릅니다", src.display()));
    }
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    apply::write_new(dst, &bytes, *mode).map_err(|e| format!("{e:?}"))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

// ───────────────────────────── the committed copy (RULINGS HI2 as bounded by HJ2) ─────────────────────────────

/// The `kind` of a committed copy's write-once metadata.
pub const COMMITTED_COPY_KIND: &str = "committed-copy";

/// RULINGS HJ2 — ONE size rule for sealing and receiving: the bounded reader's cap.
pub const SEAL_LIMIT: u64 = durable::RECORD_READ_CAP;

/// The sentence part that names the limit (a refused seal says it).
pub fn seal_limit_text() -> String {
    format!("한도 {SEAL_LIMIT}바이트 — {} MiB", SEAL_LIMIT / (1024 * 1024))
}

/// RULINGS HJ2 — the bytes AND the mode of a pack file from ONE handle, bounded: the same open as
/// `durable::read_record_bytes` (non-blocking, no link followed — unix `O_NONBLOCK | O_NOFOLLOW`,
/// Windows the reparse point itself), a regular file per that handle's `fstat`, at most
/// [`SEAL_LIMIT`] bytes (at most limit + 1 are read, so a source that keeps growing cannot hold the
/// copy), and the length read equal to the length at open (a size change refuses). The mode is that
/// handle's permission bits (`TargetState`'s rule: 0 on Windows).
pub fn read_pack_file_bounded(p: &Path) -> Result<(Vec<u8>, u32), String> {
    use std::io::Read;
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT: a link is opened as itself
    }
    let f = opts.open(p).map_err(|e| format!("{}: 열 수 없음(링크이거나 읽을 수 없음) — {e}", p.display()))?;
    let m = f.metadata().map_err(|e| format!("{}: {e}", p.display()))?;
    if !m.file_type().is_file() {
        return Err(format!("{}: 일반 파일이 아님", p.display()));
    }
    if m.len() > SEAL_LIMIT {
        return Err(format!("{}: 크기 {}바이트가 {}를 넘음", p.display(), m.len(), seal_limit_text()));
    }
    #[cfg(test)]
    BETWEEN_STAT_AND_READ.with(|h| {
        if let Some(f) = h.borrow().as_ref() {
            f(p);
        }
    });
    let mut buf = Vec::with_capacity(m.len() as usize);
    (&f).take(SEAL_LIMIT + 1).read_to_end(&mut buf).map_err(|e| format!("{}: {e}", p.display()))?;
    if buf.len() as u64 != m.len() {
        return Err(format!("{}: 읽는 동안 크기가 바뀜({} → {}바이트 · {})", p.display(), m.len(), buf.len(), seal_limit_text()));
    }
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        m.permissions().mode() & 0o7777
    };
    #[cfg(not(unix))]
    let mode = 0u32;
    Ok((buf, mode))
}

#[cfg(test)]
thread_local! {
    /// Test-only: runs between the `fstat` of the open handle and the read (a source growing or
    /// changing while it is copied).
    pub(crate) static BETWEEN_STAT_AND_READ: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) };
}

/// One sealed committed copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedCopy {
    pub rel: String,
    pub slot: PathBuf,
    /// The state of the sealed bytes (hash + the mode of the handle they were read from).
    pub state: TargetState,
}

/// RULINGS HI2 / HJ2 — seals the bytes of `live` (the repair's target `rel` in the ORIGIN lane) at
/// `commit`: ONE bounded read ([`read_pack_file_bounded`]), then a FRESH slot of R's vault —
/// `displaced/R-<n>/<시각>[-n]/payload/<basename>` published new (temporary, full flush, no-replace
/// placement) and a write-once `meta/pre.json` `{…, op: "commit", kind: "committed-copy", sha256,
/// mode}` — every folder flushed. The caller compares the returned state with the state it verified
/// (never the other way round) before it publishes the commit.
pub fn seal_committed_copy_in(root: &Path, id: &RepairId, lane: &LaneKey, rel: &str, live: &Path, now: f64) -> Result<SealedCopy, String> {
    let (bytes, mode) = read_pack_file_bounded(live)?;
    let sha256 = sha256_hex(&bytes);
    let vault = ledger::vault_dir_in(root, id);
    std::fs::create_dir_all(&vault).map_err(|e| format!("{}: {e}", vault.display()))?;
    let base_name = ledger::utc_slot_name(now);
    let mut slot = vault.join(&base_name);
    let mut n = 0u32;
    loop {
        match std::fs::create_dir(&slot) {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 999 => {
                n += 1;
                slot = vault.join(format!("{base_name}-{n}"));
            }
            Err(e) => return Err(format!("{}: {e}", slot.display())),
        }
    }
    let payload = slot.join("payload");
    let meta = slot.join("meta");
    for d in [&payload, &meta] {
        std::fs::create_dir(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let basename = super::vault::basename(rel);
    apply::write_new(&payload.join(&basename), &bytes, mode).map_err(|e| format!("{e:?}"))?;
    let pre = serde_json::json!({
        "schema": super::REPAIR_SCHEMA,
        "repair": id.as_str(),
        "lane_key": lane.0,
        "rel": rel,
        "op": "commit",
        "kind": COMMITTED_COPY_KIND,
        "sha256": sha256,
        "mode": mode,
        "link_target": serde_json::Value::Null,
    });
    let mut pre_bytes = serde_json::to_vec_pretty(&pre).map_err(|e| e.to_string())?;
    pre_bytes.push(b'\n');
    apply::write_new(&meta.join("pre.json"), &pre_bytes, 0o644).map_err(|e| format!("{e:?}"))?;
    for d in [&payload, &meta, &slot, &vault] {
        durable::full_flush_dir(d).map_err(|e| format!("{e:?}"))?;
    }
    Ok(SealedCopy { rel: rel.to_string(), slot, state: TargetState::File { sha256, mode } })
}

/// RULINGS HI2 / P6 — the committed copies an in-force repair still depends on (every lane takes R's
/// bytes from them): the slots whose write-once metadata names R, R's origin lane, `committed-copy`
/// and R's committed state of that file (hash and mode). Metadata only — no payload is read. A slot
/// whose metadata cannot be read is kept as well (never deleted on a doubt); a copy of other bytes
/// (a refused or interrupted commit) is not needed and stays for `cleanup` like any other slot.
pub fn committed_copy_slots_in(root: &Path, rec: &RepairRecord) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for s in ledger::list_slots_in(root, &rec.id) {
        let v: serde_json::Value = match small_bytes(&s.dir.join("meta").join("pre.json"), JOB_STATE_MAX_BYTES) {
            FileRead::Absent => continue, // no metadata (positive evidence): not a committed copy
            FileRead::Value(b) => match serde_json::from_slice(&b) {
                Ok(v) => v,
                Err(_) => {
                    out.push(s.dir.clone()); // unreadable metadata: kept
                    continue;
                }
            },
            FileRead::Malformed(_) | FileRead::ReadError(_) => {
                out.push(s.dir.clone()); // unreadable metadata: kept
                continue;
            }
        };
        if v["kind"] != COMMITTED_COPY_KIND || v["repair"] != rec.id.as_str() || v["lane_key"] != rec.origin_lane.0.as_str() {
            continue;
        }
        let sealed = match (v["rel"].as_str(), v["sha256"].as_str(), v["mode"].as_u64()) {
            (Some(rel), Some(sha256), Some(mode)) => Some((rel, TargetState::File { sha256: sha256.to_string(), mode: mode as u32 })),
            _ => None,
        };
        match sealed {
            Some((rel, st)) if result_state(rec, rel).as_ref() == Ok(&st) => out.push(s.dir.clone()),
            Some(_) => {}
            None => out.push(s.dir.clone()), // a committed copy whose metadata lacks a field: kept
        }
    }
    out
}

/// The file holding R's committed bytes of `rel`: a committed copy of R's vault whose write-once
/// metadata names (R, the origin lane, `rel`, `committed-copy`) and whose bytes — read through the
/// bounded path, from one handle — hash, with that handle's mode, to R's committed state of `rel`.
/// Content-addressed: a copy left by a refused or interrupted commit holds other bytes (never
/// accepted) or the same bytes (equally valid). `Err` = the true reason (→ the lane's row 충돌).
pub fn committed_copy_in(root: &Path, rec: &RepairRecord, rel: &str) -> Result<PathBuf, String> {
    let want = result_state(rec, rel)?;
    let none = || format!("{rel}: 고친 부서가 확정 때 남긴 결과 사본이 없거나 읽을 수 없거나 확정 상태와 다릅니다 — 이 부서의 워커가 합칩니다");
    let basename = super::vault::basename(rel);
    for s in ledger::list_slots_in(root, &rec.id) {
        let meta = match small_bytes(&s.dir.join("meta").join("pre.json"), JOB_STATE_MAX_BYTES) {
            FileRead::Value(b) => b,
            _ => continue, // a slot without readable metadata is not a committed copy
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&meta) else { continue }; // not a committed copy (unreadable metadata)
        if v["kind"] != COMMITTED_COPY_KIND || v["repair"] != rec.id.as_str() || v["rel"] != rel || v["lane_key"] != rec.origin_lane.0.as_str() {
            continue;
        }
        let holder = s.dir.join("payload").join(&basename);
        if let Ok((bytes, mode)) = read_pack_file_bounded(&holder) {
            if (TargetState::File { sha256: sha256_hex(&bytes), mode }) == want {
                return Ok(holder);
            }
        }
    }
    Err(none())
}

/// The general apply: copy-check of the whole set, then every target not yet at R's result through
/// T6's engine (`run_op`, kind `propagate`), deletions tombstoned in THIS lane's file, the hook lines,
/// the row `적용됨`, then this lane's own check → `검증됨` (with the probation bundle — C11 11.4) or
/// `충돌` with the return owed to T6's probation.
#[allow(clippy::too_many_arguments)]
fn apply_general(
    env: &LaneEnv<'_>,
    stored: Option<&LaneRecord>,
    row: LaneRecord,
    rec: &RepairRecord,
    positions: &[(String, Position)],
    prev_applied: Option<&LaneRecord>,
    bound: &Bound,
    stamp: &Stamp,
    report: &mut TickReport,
) -> Result<Option<LaneState>, RepairError> {
    let pack = env.op.pack;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let scratch = Scratch(env.op.root.join("lanes").join(format!("{}{}-{nanos}", scratch_prefix(env.op.lane), std::process::id())));
    // 11.2: the would-be state of every file target in a COPY (nothing live is touched yet)
    for (rel, pos) in positions {
        let result = match result_state(rec, rel) {
            Ok(r) => r,
            Err(why) => return finish(env, rec, stored, row, LaneState::Conflict, &why, stamp, report),
        };
        if !matches!(result, TargetState::File { .. }) {
            continue;
        }
        let dst = scratch.0.join(rel);
        let got = match pos {
            Position::AtResult => copy_checked(&pack.join(rel), &dst, &result),
            _ => {
                // the lane's own bytes already ARE the result's (a mode-only change): no foreign bytes
                let pre = ledger::file_targets(rec).find(|f| f.rel == *rel).map(|f| f.pre.state());
                let own_bytes_are_result = match pos {
                    Position::AtPre => matches!((&pre, &result), (Some(TargetState::File { sha256: a, .. }), TargetState::File { sha256: b, .. }) if a == b),
                    Position::AtPrevApplied => same_bytes(prev_applied, rel, &result),
                    _ => false,
                };
                if own_bytes_are_result {
                    copy_checked_bytes_of(&pack.join(rel), &dst, &result)
                } else {
                    match (env.result_bytes)(rec, rel) {
                        Ok(holder) => copy_checked(&holder, &dst, &result),
                        Err(why) => Err(why),
                    }
                }
            }
        };
        if let Err(why) = got {
            return finish(env, rec, stored, row, LaneState::Conflict, &format!("{rel}: 수리 결과의 바이트를 마련하지 못했습니다 — {why}"), stamp, report);
        }
    }
    // the copy-check runs OUTSIDE the pack-apply lock (IK3)
    if let Err(why) = run_checks(env, rec, &scratch.0, false) {
        return finish(env, rec, stored, row, LaneState::Conflict, &format!("사본 검사 실패 — 살아 있는 파일은 바꾸지 않았습니다 · {why}"), stamp, report);
    }
    // IK3 + IG5: the door operations, the tombstones, the hook step and the 적용됨 row under ONE tried
    // lock; the record is read AGAIN before the first operation, before each further target and before
    // the row is written
    // IV1: the door works on a copy of the decision's stamp; each of its operations updates it with
    // what the door itself placed — that stamp is what the live check below is published against
    let mut stamp = stamp.clone();
    let ran = crate::pack_apply_lock::try_with_apply_lock(env.apply_lock, || door_phase(env, stored, &row, rec, positions, prev_applied, bound, &scratch, &mut stamp));
    let end = match ran {
        Ok(Some(r)) => r?,
        Ok(None) => DoorEnd::Left(LOCK_BUSY_ROW.to_string(), false),
        Err(why) => DoorEnd::Left(format!("팩 적용 잠금을 확인할 수 없습니다 — {why}"), false),
    };
    drop(scratch);
    let mut row = match end {
        DoorEnd::Applied(r) => r,
        DoorEnd::Conflict(why) => return finish(env, rec, stored, row, LaneState::Conflict, &why, &stamp, report),
        DoorEnd::Left(why, new_row) => {
            report.left.push((rec.id.clone(), why.clone()));
            if new_row && stored.is_none() {
                let mut row = row;
                row.reason = why.chars().take(400).collect();
                publish_row(env, rec, None, &row, &stamp, report)?;
            }
            return Ok(None);
        }
        DoorEnd::ChangedMidway(why) => {
            report.rows.push((rec.id.clone(), LaneState::Conflict, why));
            return Ok(Some(LaneState::Conflict));
        }
    };
    #[cfg(test)]
    seam(&AFTER_DOOR_PHASE, env.op.pack);
    let applied_row = row.clone();
    match run_checks(env, rec, pack, true) {
        Ok(timings) => {
            if let Some(p) = row.probation.as_mut() {
                p.check_timings = timings;
            }
            finish_as(env, rec, Some(&applied_row), row, LaneState::Verified, "적용 뒤 이 부서의 검사 통과", Publication::checked(&stamp, true), report)
        }
        Err(why) => {
            // the lane's own failure: T6's probation owes the return of THIS lane's operations
            // (macOS); on Windows the automatic return is off — reported only
            if let Some(p) = row.probation.as_mut() {
                p.closed = Some(failed_closure(env, &why));
            }
            finish_as(env, rec, Some(&applied_row), row, LaneState::Conflict, &format!("적용 뒤 이 부서의 검사 실패 — {why}"), Publication::checked(&stamp, false), report)
        }
    }
}

/// The door phase of one repair in this lane, run under ONE tried pack-apply lock (IK3 — no check in
/// it): per target the record read AGAIN (IG5 / R3), then `apply::run_op` kind `propagate`, then a real
/// deletion's tombstone in THIS lane's file; the hook step (a target of its own); the record read once
/// more; the row published as 적용됨 with its probation bundle.
#[allow(clippy::too_many_arguments)]
fn door_phase(
    env: &LaneEnv<'_>,
    stored: Option<&LaneRecord>,
    row: &LaneRecord,
    rec: &RepairRecord,
    positions: &[(String, Position)],
    prev_applied: Option<&LaneRecord>,
    bound: &Bound,
    scratch: &Scratch,
    stamp: &mut Stamp,
) -> Result<DoorEnd, RepairError> {
    let mut done: Vec<String> = Vec::new();
    // IV1 + IO1: the stamp measured again before every write; a difference before the first write →
    // nothing written; MIDWAY → the 충돌 row published now (naming what this lane already changed)
    let changed = |done: &Vec<String>, why: &'static str| -> Result<DoorEnd, RepairError> {
        if done.is_empty() {
            Ok(DoorEnd::Left(why.to_string(), false))
        } else {
            changed_midway(env, stored, row, rec, done, why)
        }
    };
    // rule one per target through T6's engine; the binding was born at the tick's start (EJ1)
    for (rel, pos) in positions {
        if *pos == Position::AtResult {
            continue;
        }
        if let Err(why) = stamp.holds(env, rec, true) {
            return changed(&done, why);
        }
        let result = match result_state(rec, rel) {
            Ok(r) => r,
            Err(why) => return Ok(DoorEnd::Conflict(why)),
        };
        let expected = match pos {
            Position::AtPrevApplied => match prev_applied.map(|p| Recorded::applied_in(p, rel)) {
                Some(Ok(r)) => r,
                _ => return Ok(DoorEnd::Conflict(format!("{rel}: 이전에 적용한 상태를 읽을 수 없습니다"))),
            },
            Position::AtVendor(r) => r.clone(),
            _ => Recorded::pre_of(rec, rel),
        };
        let source = match &result {
            TargetState::File { .. } => Source::Fresh(scratch.0.join(rel)),
            _ => Source::None,
        };
        let spec = OpSpec {
            id: rec.id.clone(),
            rel: rel.clone(),
            kind: "propagate".into(),
            expected,
            incoming: result.clone(),
            source,
            bound: bound.clone(),
        };
        match apply::run_op(&env.op, &spec)?.outcome {
            ApplyOutcome::Applied => {
                // IV1: the stamp now holds what the door itself placed (never a read after the lock)
                stamp.placed(rel, &result);
                done.push(rel.clone());
            }
            ApplyOutcome::Superseded(m) => return Ok(DoorEnd::Left(format!("{rel}: {m}"), true)),
            ApplyOutcome::Declined(m) => return Ok(DoorEnd::Conflict(format!("{rel}: {m}"))),
        }
        #[cfg(test)]
        if STOP_AFTER_DOOR_OP.with(|c| c.replace(false)) {
            return Err(RepairError::Io(format!("{} after the door operation of {rel}", apply::INJECTED_STOP)));
        }
        // B1 / AD3: a real deletion is tombstoned in THIS lane's own file
        let pre_present = ledger::file_targets(rec).find(|f| f.rel == *rel).is_some_and(|f| f.pre != ledger::PreImage::Absent);
        if result == TargetState::Absent && pre_present {
            let t = super::tombstones::Tombstone { rel: rel.clone(), kind: super::tombstones::TombstoneKind::File, repair: rec.id.clone() };
            if let Err(e) = super::tombstones::record_in(env.op.root, env.op.lane, &t) {
                return Ok(DoorEnd::Conflict(format!("{rel}: 삭제 표식(묘비) 기록 실패 — {e:?}")));
            }
        }
    }
    if ledger::hook_lines(rec).next().is_some() {
        // IZ1 (b) / IZ2: the hook unit validates the stamp ITSELF — after its dry run and its settings
        // measurement, right before its first durable write
        let guard = stamp_guard(env, rec, stamp);
        match hook_step(env, rec, &guard) {
            HookOutcome::Nothing => {}
            HookOutcome::Refused(why) => return changed(&done, if why == RECORD_CHANGED { RECORD_CHANGED } else { STATES_CHANGED }),
            HookOutcome::FailedBefore(why) => return Ok(DoorEnd::Conflict(why)),
            HookOutcome::Done(trace, _) => done.push(trace),
            HookOutcome::FailedAfter(trace) => {
                // JA1: it began writing and did not finish — its trace (and every target this phase
                // already changed) on the row NOW, inside this lock, whatever R is now
                done.push(trace);
                return changed_midway(env, stored, row, rec, &done, "훅 등록 해제를 마치지 못했습니다");
            }
        }
    }
    if let Err(why) = stamp.holds(env, rec, true) {
        return changed(&done, why);
    }
    // IG2: an applied row of a deleting repair implies this lane's tombstones
    if let Err(why) = ensure_tombstones(env, rec) {
        return Ok(DoorEnd::Conflict(why));
    }
    // 적용됨, durably, before this lane's own check (a stop here is resumed by the next tick's check)
    let mut row = row.clone();
    row.state = LaneState::Applied;
    row.applied = rec.committed.clone();
    row.merge = None;
    row.merge_base.clear();
    row.merge_lock = None;
    row.conflict_live.clear();
    row.approval_ref = None;
    let (version, pro) = bound.row_fields();
    row.probation = Some(ledger::Probation {
        pack_generation: version,
        pro_revision: pro,
        applied_at: env.op.now,
        expected: rec.committed.clone(),
        closed: None,
        check_timings: Vec::new(),
        check_timeouts: Vec::new(),
    });
    row.updated_at = env.op.now;
    if !write_row_if(env, stored, &row)? {
        return Ok(DoorEnd::Left("적용한 뒤 다른 작성자가 행을 바꿔 다음 차례에 검사합니다".into(), false));
    }
    Ok(DoorEnd::Applied(row))
}

/// RULINGS IO1 — the record changed BETWEEN two targets of this lane's apply (a writer that takes no
/// pack-apply lock — T3's `commit` superseding an older repair — or Windows): no undo in 0.15.0. The
/// remaining targets are not applied and the row is PUBLISHED NOW as 충돌 — called inside the door
/// phase's lock, so without asking the record to be unchanged (the row describes what THIS lane did,
/// not what R is now) — with the reason naming the targets already changed and the live states
/// (`conflict_live`). Nothing is put back, nothing further is written; the lane's worker merges it.
fn changed_midway(env: &LaneEnv<'_>, stored: Option<&LaneRecord>, row: &LaneRecord, rec: &RepairRecord, done: &[String], cause: &str) -> Result<DoorEnd, RepairError> {
    let what = if cause == RECORD_CHANGED {
        "수리 기록이 바뀌었습니다(대체·다시 확정·되돌림)"
    } else if cause == STATES_CHANGED {
        "이 부서의 대상 파일·팩 세대·팩 식별 중 하나가 바뀌었습니다"
    } else {
        cause
    };
    let why = format!(
        "이 부서에 적용하는 도중 {what} — 이미 바꾼 대상: {} · 나머지 대상은 바꾸지 않았고 아무것도 되돌리지 않았습니다 — 이 부서의 워커가 합칩니다(cys repair status {})",
        done.join(", "),
        rec.id.as_str()
    );
    let mut row = row.clone();
    row.state = LaneState::Conflict;
    row.reason = why.chars().take(400).collect();
    row.conflict_live = match live_states(env.op.pack, rec) {
        Ok(l) => canon_list(&l),
        Err(e) => vec![("?".into(), e)], // shown as it is: the state could not be read
    };
    row.updated_at = env.op.now;
    if !write_row_if(env, stored, &row)? {
        return Ok(DoorEnd::Left("다른 작성자가 이 행을 바꿔 다음 차례에 다시 봅니다".into(), false));
    }
    Ok(DoorEnd::ChangedMidway(why))
}

fn same_bytes(prev: Option<&LaneRecord>, rel: &str, result: &TargetState) -> bool {
    let prev_state = prev.and_then(|p| p.applied.iter().find(|(r, _)| r == rel)).and_then(|(_, c)| apply::state_of_canon(c));
    matches!((prev_state, result), (Some(TargetState::File { sha256: a, .. }), TargetState::File { sha256: b, .. }) if a == *b)
}

// ───────────────────────────── what a lane's hook units did (JI1) ─────────────────────────────

/// One hook operation a lane COMPLETED for a repair, as its write-ahead operation record says (RULINGS
/// JI1 — the ONE source: the record the unit wrote before it changed anything; the engine's recovery
/// completes it in the same record).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedHookOp {
    pub lane: LaneKey,
    pub op: String,
    /// `hook-unregister` | `hook-reregister`
    pub kind: String,
    /// `event:script`
    pub lines: Vec<String>,
}

impl CompletedHookOp {
    /// The operation in a person's words: `훅 등록 해제(작업 <op>: <lines>)` / `훅 다시 등록(…)`.
    pub fn text(&self) -> String {
        let what = if self.kind == "hook-reregister" { "훅 다시 등록" } else { "훅 등록 해제" };
        format!("{what}(작업 {}: {})", self.op, self.lines.join(", "))
    }
}

/// RULINGS JL1 (a) — the display read stops at this many operation records of one repair: a repair holds
/// a few door and hook operations per lane (tens of records); 256 leaves room for many lanes and many
/// re-checks and keeps the read to milliseconds, far inside the time the merge ticket gives `status`.
pub const DISPLAY_RECORDS_MAX: usize = 256;
/// RULINGS JL1 (a) — … and at this many bytes in total (by the size each entry reports before it is
/// read): a record is about 1 KiB; 4 MiB = 256 records of 16 KiB. The per-file limit stays the bounded
/// reader's own (`durable::RECORD_READ_CAP`).
pub const DISPLAY_BYTES_MAX: u64 = 4 * 1024 * 1024;
/// The cause the display read gives when it stops at its bound (JL1 (a)) — nothing else fails.
pub const TOO_MANY_RECORDS: &str = "작업 기록이 많습니다";

#[cfg(test)]
thread_local! {
    /// Test-only (JL1): the operation records the display reads have parsed (a seam counts them).
    pub(crate) static DISPLAY_RECORD_READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Test-only (JL1 (c)): runs right before `recheck`'s answer reads its operation record.
    pub(crate) static BEFORE_ANSWER_READ: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// One operation record through T6's bounded reader (GK5 — no link, a regular file, at most
/// `RECORD_READ_CAP` bytes): `Ok(None)` = absent.
fn read_op_bounded(p: &Path) -> Result<Option<super::wal::OpRecord>, String> {
    #[cfg(test)]
    DISPLAY_RECORD_READS.with(|c| c.set(c.get() + 1));
    match durable::read_record_bytes(p) {
        RecordRead::Bytes(b) => serde_json::from_slice(&b).map(Some).map_err(|e| format!("{}: {e}", p.display())),
        RecordRead::NotFound => Ok(None),
        RecordRead::Unreadable(why) => Err(why),
    }
}

/// A record that is a COMPLETED hook operation (form `hook`, kind `hook-unregister` / `hook-reregister`,
/// finished, outcome `applied`), as shown.
fn completed_hook_op(o: super::wal::OpRecord) -> Option<CompletedHookOp> {
    let done = o.form == "hook" && matches!(o.kind.as_str(), "hook-unregister" | "hook-reregister") && o.finished && o.outcome.as_deref() == Some("applied");
    if !done {
        return None;
    }
    Some(CompletedHookOp { lane: o.lane_key.clone(), kind: o.kind.clone(), lines: o.hooks.iter().map(|h| format!("{}:{}", h.event, h.script)).collect(), op: o.op })
}

/// RULINGS JI1 + JL1 (a) — the hook operations each lane COMPLETED for R, for DISPLAY (`status`, the
/// merge ticket): R's operation records read one by one through the bounded reader, only the completed
/// hook operations kept; the read stops at `DISPLAY_RECORDS_MAX` records or `DISPLAY_BYTES_MAX` bytes —
/// `Err(TOO_MANY_RECORDS …)`. `Err(why)` also when the folder or any record cannot be read: the caller says
/// "확인할 수 없습니다", never "none". It holds no lock; no decision reads it.
pub fn completed_hook_ops_in(root: &Path, id: &RepairId) -> Result<Vec<CompletedHookOp>, String> {
    let dir = super::wal::ops_dir_in(root, id);
    let rd = match std::fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // no record yet — only with the repair's own folder readable (FG1: absence on evidence)
            let up = ledger::repair_dir_in(root, id);
            return match std::fs::read_dir(&up) {
                Ok(_) => Ok(Vec::new()),
                Err(e2) => Err(format!("{}: 없음, 그러나 {}를 읽을 수 없음 — {e2}", dir.display(), up.display())),
            };
        }
        Err(e) => return Err(format!("{}: 목록을 읽을 수 없음 — {e}", dir.display())),
    };
    let (mut records, mut bytes) = (0usize, 0u64);
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry.map_err(|e| format!("{}: 항목을 읽을 수 없음 — {e}", dir.display()))?;
        let p = entry.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let len = entry.metadata().map_err(|e| format!("{}: {e}", p.display()))?.len();
        records += 1;
        bytes = bytes.saturating_add(len);
        if records > DISPLAY_RECORDS_MAX || bytes > DISPLAY_BYTES_MAX {
            return Err(format!("{TOO_MANY_RECORDS}({DISPLAY_RECORDS_MAX}건·{DISPLAY_BYTES_MAX}바이트까지만 읽습니다)"));
        }
        if let Some(o) = read_op_bounded(&p)?.and_then(completed_hook_op) {
            out.push(o);
        }
    }
    out.sort_by(|a, b| a.op.cmp(&b.op));
    Ok(out)
}

/// RULINGS JL1 (b) — the ONE operation record of the operation `recheck` just ran, by its id, through the
/// bounded reader (nothing is listed): `Ok(None)` = not a completed hook operation of this lane.
fn completed_hook_op_in(root: &Path, id: &RepairId, lane: &LaneKey, op: &str) -> Result<Option<CompletedHookOp>, String> {
    Ok(read_op_bounded(&super::wal::op_path_in(root, id, op))?.and_then(completed_hook_op).filter(|o| o.lane == *lane))
}

/// The sentence a reader shows when the operation records cannot be read (JI1).
pub fn hook_ops_unreadable(why: &str) -> String {
    format!("완료한 훅 작업을 확인할 수 없습니다 — {why}")
}

// ───────────────────────────── `recheck` (H8) ─────────────────────────────

/// `recheck`'s answer (RULINGS JD2): the row's state and ONE sentence naming what the call changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rechecked {
    pub state: LaneState,
    pub changed: String,
}

/// RULINGS JD2 / JI1 — the sentence of `recheck`'s answer naming what the call changed: the row (검증됨,
/// or 충돌 with a new reason), the hook operation the call completed — READ from that ONE operation record
/// by its id through the bounded reader (JL1 (b)), after the guard was released (JL1 (c)) — and a
/// deleting repair's tombstones.
fn recheck_changed(env: &LaneEnv<'_>, rec: &RepairRecord, verified: bool, hook_op: Option<&str>) -> String {
    let mut parts = vec![if verified {
        "이 부서의 행('충돌' → '검증됨', 합친 기록을 남기고 합치기 잠금을 풂)".to_string()
    } else {
        "이 부서의 행('충돌' 그대로, 사유와 살아 있는 상태를 새로 적음)".to_string()
    }];
    if let Some(op) = hook_op {
        #[cfg(test)]
        BEFORE_ANSWER_READ.with(|h| {
            if let Some(f) = h.borrow().as_ref() {
                f();
            }
        });
        parts.push(match completed_hook_op_in(env.op.root, &rec.id, env.op.lane, op) {
            Ok(Some(o)) => format!("이 부서의 {}", o.text()),
            Ok(None) => format!("이 부서의 훅 작업(작업 {op}): {}", hook_ops_unreadable("그 동작 기록에 완료가 없습니다")),
            Err(why) => format!("이 부서의 훅 작업(작업 {op}): {}", hook_ops_unreadable(&why)),
        });
    }
    let deletes = ledger::file_targets(rec).any(|f| f.pre != ledger::PreImage::Absent && matches!(result_state(rec, &f.rel), Ok(TargetState::Absent)));
    if verified && deletes {
        parts.push("이 부서의 삭제 표식(묘비) 확인·기록".to_string());
    }
    format!("이 호출이 바꾼 것: {}", parts.join(", "))
}

/// RULINGS H8 — the lane's re-evaluation after its worker's merge: a general repair's `충돌` row
/// whose merge lock this seat holds; R's check on the LIVE files → `검증됨` with the merge record
/// `{by_seat, result (rel, canon), changed, note}` (V2(c)), the merge lock released; a failure leaves
/// `충돌` (the lock kept). A boot-critical / protection-related path is refused (R1 / T1). The answer
/// (`Rechecked`, or the failure's sentence) says what the call changed (JD2).
#[allow(clippy::too_many_arguments)]
pub fn recheck_lane_in(
    env: &LaneEnv<'_>,
    id: &RepairId,
    seat: u64,
    owner: &super::types::LockOwner,
    incarnation: &str,
    note: &str,
) -> Result<Rechecked, RepairError> {
    let root = env.op.root;
    let lane = env.op.lane;
    let rec = ledger::read_record_in(root, id)?.ok_or_else(|| RepairError::Precondition(format!("{}: 그런 수리가 없습니다", id.as_str())))?;
    let mut approval = is_approval_class(rec.classification);
    for f in ledger::file_targets(&rec) {
        approval |= is_approval_class((env.classify)(&f.rel)?);
    }
    if approval {
        return Err(RepairError::Precondition(format!(
            "{}: 기동 필수·보호장치 경로는 합치기 모드로 직접 고치지 않습니다 — `cys repair begin --files … --trigger … --resolves {}` 로 이 부서의 수리를 따로 시작하세요(RULINGS R1/T1)",
            id.as_str(),
            id.as_str()
        )));
    }
    if !in_force(&rec) || !concerns_lane(&rec, lane) {
        return Err(RepairError::Precondition(format!("{}: 이 부서에 적용할 수리가 아닙니다('{}')", id.as_str(), rec.state.label_ko())));
    }
    let Some(guard) = super::guard::RepairGuard::try_take(root, id) else {
        return Err(RepairError::Locked(format!("{}: {}", id.as_str(), super::guard::BUSY)));
    };
    let stored = ledger::read_lane_in(root, id, lane)?
        .ok_or_else(|| RepairError::Precondition(format!("{}: 이 부서에는 합칠 충돌이 없습니다", id.as_str())))?;
    if stored.state != LaneState::Conflict {
        return Err(RepairError::Precondition(format!("{}: 이 부서의 상태가 '충돌'이 아닙니다({})", id.as_str(), stored.state.label_ko())));
    }
    match super::lock::view(stored.merge_lock.as_ref(), owner, env.op.now, lane, incarnation) {
        super::lock::LockView::Mine => {}
        _ => {
            return Err(RepairError::Locked(format!(
                "{}: 이 부서의 합치기 잠금을 이 좌석이 쥐고 있지 않습니다 — 먼저 `cys repair begin --files … --joins {} --trigger …`",
                id.as_str(),
                id.as_str()
            )))
        }
    }
    let live = live_states(env.op.pack, &rec).map_err(RepairError::Precondition)?;
    // RULINGS IV4 — the same stamp and the same publication as the tick: fixed now, at the decision
    let stamp = Stamp::take(env, &rec, Some(&live));
    #[cfg(test)]
    seam(&AFTER_DECISION, env.op.pack);
    // the hook unit (it writes the registrar's file and the lane's tombstones) inside the tried lock;
    // T6's hook step runs the stamp guard after its dry run, right before its first durable write (IZ2);
    // a unit that began writing leaves its trace on the row in the same lock (JA1)
    let unit = match locked_hook_step(env, &rec, &stamp, Some(&stored)) {
        Ok(u) => u,
        Err(why) => return Err(RepairError::Locked(format!("{}: {why} — 아무것도 쓰지 않았습니다. 다시 하세요", id.as_str()))),
    };
    if let Some(why) = unit.conflict {
        return Err(RepairError::CheckFailed(why));
    }
    let stored = unit.traced.clone().unwrap_or(stored);
    if unit.failed {
        // JA1: the caller's answer says what the row says
        return Err(RepairError::CheckFailed(format!("{}: {}", id.as_str(), unit.trace.clone().unwrap_or_default())));
    }
    let mut row = stored.clone();
    let trace = unit.trace.clone();
    let hook_op = unit.op.clone();
    let refused = |p: Published| -> RepairError {
        let why = match p {
            Published::RecordChanged => RECORD_CHANGED.to_string(),
            Published::StatesChanged => STATES_CHANGED.to_string(),
            Published::LockBusy => LOCK_BUSY_ROW.to_string(),
            Published::NotWritten(w) => w,
            Published::OtherWriter => "이 부서의 행이 그 사이 바뀌었습니다".to_string(),
            Published::Written => String::new(),
        };
        // JA1: never "nothing was written" after a hook unit that wrote — the answer names its trace
        match &trace {
            Some(t) => RepairError::Locked(format!("{}: {} · 행은 그 흔적을 담고 있습니다. 다시 하세요", id.as_str(), after_trace(t, &why))),
            None => RepairError::Locked(format!("{}: {why} — 아무것도 쓰지 않았습니다. 다시 하세요", id.as_str())),
        }
    };
    match run_checks(env, &rec, env.op.pack, false) {
        Ok(_) => {
            let result = canon_list(&live);
            row.merge = Some(MergeRecord {
                by_seat: seat,
                changed: result != row.merge_base,
                result,
                note: note.chars().take(400).collect(),
                via_repair: None,
            });
            // RULINGS LB5: an OPEN bundle (T3's commit with a failed hook step, …) stays as it is, with the
            // `applied` it was opened for — T6 judges the merged files against its `expected` (never newer
            // committed bytes recorded under an older bundle, LB2); without one, as before
            if !open_bundle(&row) {
                row.applied = rec.committed.clone();
                row.probation = None;
            }
            row.state = LaneState::Verified;
            row.merge_lock = None;
            row.conflict_live.clear();
            row.reason = "합친 뒤 이 부서의 살아 있는 파일에서 검사 통과(recheck)".into();
            row.updated_at = env.op.now;
            // IQ1 + IQ2 + IV4: the checked publication (the stamp measured again; a deleting repair's
            // tombstones in the same unit as the 검증됨 row)
            match publish(env, &rec, Some(&stored), &row, Publication::checked(&stamp, true))? {
                Published::Written => {
                    // JL1 (c): the answer's read holds nothing — the guard is released first
                    drop(guard);
                    Ok(Rechecked { state: LaneState::Verified, changed: recheck_changed(env, &rec, true, hook_op.as_deref()) })
                }
                other => Err(refused(other)),
            }
        }
        Err(why) => {
            row.conflict_live = canon_list(&live);
            row.reason = format!("합친 뒤의 다시 검사 실패 — {why}").chars().take(400).collect();
            row.updated_at = env.op.now;
            match publish(env, &rec, Some(&stored), &row, Publication::checked(&stamp, false))? {
                Published::Written => {
                    drop(guard);
                    Err(RepairError::CheckFailed(format!(
                        "{}: 이 부서의 살아 있는 파일에서 검사가 실패해 '충돌'로 남습니다 — {why} · {}",
                        id.as_str(),
                        recheck_changed(env, &rec, false, hook_op.as_deref())
                    )))
                }
                other => Err(refused(other)),
            }
        }
    }
}

#[cfg(test)]
#[path = "propagate_tests.rs"]
mod tests;
