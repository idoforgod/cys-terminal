//! A4578 RED tests, daemon side - written BEFORE any product code; status NOT RUN (the build disk was closed).
//! Plan: round/tickets-0156/A4578-PLAN-W693.md H1 (M4 M7, R-S0-2/4/5/6); addendum-2 C (B2, m1), head ruling 3.
//! RED kinds (addendum-2 C): D discriminating (red on v0.15.5, green after), N new behaviour, C control (green on old).
//!
//! The S1 1b (caller source / trust) and 1d (live reported folder, "no live seat = rewrite") tests first written here
//! were WITHDRAWN by head ruling 3: M1 (the daemon expands the spec once; the CLI sends no folder for a new launch) and
//! B2 (the transcript decides the folder; account.profile and caller-reported values are never evidence). The S1 cases
//! that must be measured on the old code (D, C) run in scripts/tests/rig_a4578_s1_restore.sh against real binaries;
//! this file keeps the B2 decision core as two N unit tests.
//!
//! New items this file names. None exists at v0.15.5, so this module - and with it the cysd bin test target - does not
//! compile until they do (RED by absence). Stub them with `todo!()` first: the tests then fail at run time instead.
//! (RED-2, 12-16: the B2 items below were reshaped by head ruling 5; the second list is new. See RED-2-MANIFEST.md.)
//!   fn crate::governance::b2_transcript_folders(session_id: &str, saved_cwd: &str, folders: &[&Path]) -> B2Witness
//!   struct crate::governance::B2Witness { found: Vec<String>, unknown: Vec<String> }
//!   enum crate::governance::B2Decision { Follow(String), Keep, Hold, Fresh }        (Debug + PartialEq)
//!   fn crate::governance::b2_decide(record: &str, lane_folder: &str, witness: &B2Witness) -> B2Decision
//!   enum crate::governance::StopStep { CtrlC, Wait(Duration), Kill }            (Debug + PartialEq)
//!   fn crate::governance::stop_plan(is_agent_pane: bool) -> Vec<StopStep>
//!   fn crate::alert_route::RouteState::drop_alerts_of_closed_seats(&mut self, live: &[u64]) -> usize
//! RED-2 additions (12-16):
//!   fn crate::governance::b2_migrate_topology(state_dir: &Path, lane_folder: &str, config_folders: &[&Path]) -> io::Result<()>
//!   struct crate::governance::LaneFacts<'a> + enum LaneVerdict { Keep, PutBack(Value), Hold { notice }, Deleted }
//!   fn crate::governance::lane_put_back_decision(f: &LaneFacts, noticed: &mut HashSet<String>) -> LaneVerdict
//!   fn crate::governance::forced_stop_timeline(folders: &[&str], exits_after: &[Option<u64>]) -> Vec<(u64, usize, StopStep)>
//!   fn cys::launchd::render_lane_plist(lane, daemon, log) -> String; enum LabelReply; enum StartMove; struct StartFacts;
//!   fn cys::launchd::start_move(&StartFacts) -> StartMove                                   (macOS library, #[doc(hidden)] pub)
//! S1 fix (head rulings S1-R1 + ADD1, 12-16; s1-fix/RED-TESTS-R1-R12.md):
//!   fn crate::governance::b2_migrate_topology_in(state, lane, daemon_default, folders, listing_unknown) -> io::Result<Vec<Value>>
//!   fn crate::governance::b2_boot_folders(home, registry, lane, daemon_default) -> (Vec<PathBuf>, Vec<String>)
//!   fn crate::governance::b2_boot_with(daemon, lane, folders, listing_unknown)
//!   fn crate::governance::b2_held_seats(daemon) -> Vec<Value>
//! Names and shapes are the proposal of this RED set; a design read may rename them (then rename here, same asserts).
//! Paths are placeholders or temp folders. No real login folder, token, Keychain item or process environment is read.
use crate::alert_route::{key_detail, AlertKey, HoldReason, Now, RouteState};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Body of the column-0 `fn <name>(` up to its column-0 closing brace, `//` comment lines removed.
pub(crate) fn code_body(src: &str, name: &str) -> String {
    let head = format!("\nfn {name}(");
    let i = src.find(&head).unwrap_or_else(|| panic!("fn {name} is gone"));
    let rest = &src[i + 1..];
    let end = rest.find("\n}\n").map(|e| e + 2).expect("end of fn");
    rest[..end].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

// ───────────────────────────── S1 B2: the transcript decides the folder (decision core) ─────────────────────────────

/// A fresh temp folder per call (no shared state between parallel tests).
fn scratch(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("cys-a4578-b2-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// Plant `<folder>/projects/<project>/<name>` (placeholder bytes - the witness lists names and never opens files).
fn plant(folder: &Path, project: &str, name: &str) {
    let p = folder.join("projects").join(project);
    std::fs::create_dir_all(&p).expect("projects dir");
    std::fs::write(p.join(name), b"{\"type\":\"placeholder\"}\n").expect("plant transcript");
}

/// RED-S1-B2-U1 (N, temp folders). CHANGED MEANING by head ruling 5 B2 (12-16): the first version counted the file
/// under ANY project folder; now the witness looks ONLY where resume looks, <folder>/projects/<component(saved cwd)>/<id>.jsonl
/// (cys.rs:17010-17020 builds exactly that path; component = cys::claude_project_component, lib.rs:2662). The same id
/// under another project is NOT a witness. Another id, a prefix of the id, or a `.jsonl.bak` is not the transcript. A
/// folder whose lookup fails with an error other than "not found" (here `projects` is a plain file, so the path cannot
/// be read: ENOTDIR - no chmod needed) is UNKNOWN, never "not found". v0.15.5 has no witness; its only check is
/// resolve_resume_suffix, ONE folder (the record) with `Path::exists` (cys.rs:17015), which maps every error to "missing".
#[test]
fn a4578_s1_b2_witness_lists_folders_holding_the_exact_file_under_the_saved_cwd_project() {
    use crate::governance::b2_transcript_folders;
    let root = scratch("witness");
    let (def, lane, other, broken) =
        (root.join("default"), root.join("lane folder é"), root.join("other"), root.join("broken"));
    for f in [&def, &lane, &other, &broken] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let cwd = "/Users/x/w/c1";
    let comp = cys::claude_project_component(cwd);
    let sid = "a4578b20-0000-4000-8000-000000000001";
    plant(&lane, &comp, &format!("{sid}.jsonl"));
    plant(&def, "-Users-x-w-elsewhere", &format!("{sid}.jsonl")); // another project: NOT a witness (ruling 5)
    plant(&other, &comp, "a4578b20-0000-4000-8000-000000000002.jsonl"); // another id
    plant(&other, &comp, &format!("{sid}.jsonl.bak"));
    plant(&other, &comp, "a4578b20-0000-4000-8000.jsonl"); // a prefix of the id
    std::fs::write(broken.join("projects"), b"not a folder\n").expect("unreadable fixture");
    let s = |p: &PathBuf| p.to_string_lossy().into_owned();
    let folders = [def.as_path(), lane.as_path(), other.as_path(), broken.as_path()];
    let got = b2_transcript_folders(sid, cwd, &folders);
    assert_eq!(got.found, vec![s(&lane)], "only the saved cwd's project counts: {got:?}");
    assert_eq!(got.unknown, vec![s(&broken)], "an unreadable folder is unknown, never 'not found': {got:?}");
    plant(&def, &comp, &format!("{sid}.jsonl"));
    let got = b2_transcript_folders(sid, cwd, &folders);
    assert_eq!(got.found, vec![s(&def), s(&lane)], "two copies under the right project, in the order given: {got:?}");
    assert!(b2_transcript_folders(sid, "/Users/x/w/c9", &folders).found.is_empty(), "another saved cwd: another project");
    assert!(b2_transcript_folders("a4578b20-0000-4000-8000-00000000ffff", cwd, &folders).found.is_empty());
    assert!(b2_transcript_folders("", cwd, &folders).found.is_empty(), "an empty id is no witness");
}

/// RED-S1-B2-U2 (N, table). CHANGED MEANING by head ruling 5 B2 (12-16): folder and conversation are two decisions, and
/// "record = lane folder, no file" is now `Fresh` (starts fresh on the recorded folder with one visible "old
/// conversation not found" line, never reported as resumed), where the first version said `Keep`. Exactly one folder
/// holds the file -> the record follows it (the default ~/.cys/claude too: a deliberate switch stays). Recorded folder !=
/// lane folder with the file in no folder, in two, or only in a third folder while one is unreadable -> Hold (ADD2 C1: an
/// unreadable folder no longer holds a file found in the record's own or the lane folder). Record = lane folder with two
/// copies -> starts on the lane folder (ruling 3 row 9; ruling 5 holds two copies only "inside the rule's hold" =
/// record != lane, my reading [INFERRED]). A trailing slash is the same folder. No input for account.profile or a
/// caller-reported value exists (addendum-2 B2: never evidence).
#[test]
fn a4578_s1_b2_decision_follows_one_witness_holds_only_on_a_differing_lane_and_starts_fresh_on_the_lane() {
    use crate::governance::{b2_decide, B2Decision, B2Witness};
    let def = "/Users/x/.cys/claude";
    let lane = "/Users/x/.cys/claude-default-dept-7";
    let other = "/Users/x/.cys/claude-acct-b";
    let w = |found: &[&str], unknown: &[&str]| B2Witness {
        found: found.iter().map(|x| x.to_string()).collect(),
        unknown: unknown.iter().map(|x| x.to_string()).collect(),
    };
    // (case, record, witness, expected)
    let rows: Vec<(&str, &str, B2Witness, B2Decision)> = vec![
        ("1 D: default record, file only in the lane", def, w(&[lane], &[]), B2Decision::Follow(lane.into())),
        ("3 C: deliberate switch, file in the default", def, w(&[def], &[]), B2Decision::Follow(def.into())),
        ("4 N: two copies, record differs from the lane", def, w(&[def, lane], &[]), B2Decision::Hold),
        ("5 N: no file, record differs from the lane", def, w(&[], &[]), B2Decision::Hold),
        ("ADD2 C1: one copy in the lane, a folder unreadable", def, w(&[lane], &[other]), B2Decision::Follow(lane.into())),
        ("ADD2 C1: one copy in the record's own folder, a folder unreadable", def, w(&[def], &[other]), B2Decision::Follow(def.into())),
        ("ADD2 C1: one copy only in a third folder, a folder unreadable", def, w(&[other], &["/Users/x/.cys/claude-acct-c"]), B2Decision::Hold),
        ("R5: record = lane, no file -> fresh (was Keep)", lane, w(&[], &[]), B2Decision::Fresh),
        ("R5: record = lane with a trailing slash, no file", "/Users/x/.cys/claude-default-dept-7/", w(&[], &[]), B2Decision::Fresh),
        ("one witness that is the record itself", lane, w(&[lane], &[]), B2Decision::Follow(lane.into())),
    ];
    for (case, record, witness, want) in rows {
        assert_eq!(b2_decide(record, lane, &witness), want, "{case}: record={record} witness={witness:?}");
    }
    // record = lane, two copies: starts on the lane folder (no hold, no fresh start, no move to the default)
    let got = b2_decide(lane, lane, &w(&[def, lane], &[]));
    assert!(matches!(got, B2Decision::Keep) || got == B2Decision::Follow(lane.into()), "record = lane, two copies: {got:?}");
    // record = lane, the only other folder unreadable: unknown is never "not found", so never a fresh start
    let got = b2_decide(lane, lane, &w(&[], &[def]));
    assert_ne!(got, B2Decision::Fresh, "an unreadable folder was read as 'no file': {got:?}");
    assert_ne!(got, B2Decision::Follow(def.into()), "{got:?}");
}

// ───────────────────────────── S0 R-S0-2: graceful stop (M4) ─────────────────────────────

/// RED-S0-R2-1. An agent pane stops with Ctrl-C, then a 30 s wait, then the kill. A plain shell pane still closes.
#[test]
fn a4578_s0_r2_agent_pane_stop_plan_is_ctrl_c_wait_30s_kill() {
    use crate::governance::{stop_plan, StopStep};
    assert_eq!(stop_plan(true), vec![StopStep::CtrlC, StopStep::Wait(Duration::from_secs(30)), StopStep::Kill]);
    assert_eq!(stop_plan(false).last(), Some(&StopStep::Kill), "a plain shell pane still closes");
}

/// RED-S0-R2-2 (source pin). The pane close path consults the stop plan BEFORE any SIGKILL. v0.15.5 SIGKILLs every
/// descendant at once (governance.rs:5322-5324 loop over kill_pid, kill_pid = SIGKILL at 5069-5077).
#[test]
fn a4578_s0_r2_close_path_runs_the_stop_plan_before_any_sigkill() {
    let body = code_body(include_str!("governance.rs"), "close_surface_effect");
    let plan = body
        .find("stop_plan(")
        .expect("close_surface_effect never consults stop_plan: the claude pane gets SIGKILL with no Ctrl-C and no grace");
    if let Some(kill) = body.find("kill_pid(") {
        assert!(plan < kill, "a SIGKILL (kill_pid) precedes the stop plan in close_surface_effect");
    }
}

// ───────────────────────────── S0 R-S0-5: an alert of a closed seat ─────────────────────────────

/// RED-S0-R5-1. A held login alert for a seat that has closed is dropped (head input: login_required#aaa4ca08409ee432
/// reached the CSO for seats 679 and 681 after both had closed). A live seat's alert stays, and the closed seat's own
/// close notice (surface.exited) is not an alert about a login and stays.
#[test]
fn a4578_s0_r5_alert_of_a_closed_seat_is_dropped() {
    let mut st = RouteState::default();
    let now = Now::at(100.0);
    let k = |sid: u64| {
        AlertKey::with_detail("health.alert", Some(sid), key_detail("health.alert", &json!({"rule": "login_required"})))
    };
    for sid in [679u64, 681, 700] {
        assert!(st.ingest(&k(sid), "rule=login_required", HoldReason::NoCso, now), "fixture: ingest {sid}");
    }
    let exited = AlertKey::new("surface.exited", Some(679));
    assert!(st.ingest(&exited, "role=worker agent=claude", HoldReason::NoCso, now), "fixture: ingest exited");
    let dropped = st.drop_alerts_of_closed_seats(&[700]);
    assert_eq!(dropped, 2, "the two closed seats' login alerts");
    assert!(!st.pending.contains_key(&k(679)) && !st.pending.contains_key(&k(681)), "a closed seat's alert is still held");
    assert!(st.pending.contains_key(&k(700)), "a live seat's alert stays");
    assert!(st.pending.contains_key(&exited), "the close notice itself stays");
}

// ═════════════════════════════ RED-2 (W 693 helper, 12-16): brief BRIEF-RED-2 + head ruling 5 ═════════════════════════════
// Every test below: status NOT RUN (no cargo in this task). Kinds: D red on v0.15.5, N new behaviour, C control.

/// A v0.15.5 topology entry, in the shape persist_topology writes (governance.rs:3083-3106; no provenance, no flag).
fn topo_entry(role: &str, cwd: &str, sid: &str, folder: &str) -> serde_json::Value {
    json!({"role": role, "agent": "claude", "agent_bin": "claude", "cwd": cwd, "title": format!("{role}-claude"),
           "session_id": sid, "claude_config_dir": folder, "pack_reinject": null, "awakened_at": null})
}

/// Write `<state>/topology.json` in the v0.15.5 document shape (governance.rs:3131-3137); returns the bytes written.
fn write_topology(state: &Path, entries: Vec<serde_json::Value>) -> String {
    std::fs::create_dir_all(state).expect("state dir");
    let doc = json!({"schema_version": 1, "tombstones_rev": 0, "updated_at": 1_765_000_000.0,
                     "entries": entries, "tombstones": []});
    let text = serde_json::to_string_pretty(&doc).expect("json");
    std::fs::write(state.join("topology.json"), &text).expect("write topology");
    text
}

fn read_entries(state: &Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(state.join("topology.json")).expect("read topology");
    let v: serde_json::Value = serde_json::from_str(&text).expect("topology parses");
    v["entries"].as_array().cloned().unwrap_or_default()
}

fn entry_of<'a>(entries: &'a [serde_json::Value], sid: &str) -> &'a serde_json::Value {
    entries.iter().find(|e| e["session_id"].as_str() == Some(sid)).unwrap_or_else(|| panic!("no record for {sid}: {entries:?}"))
}

/// Entries with every `*_at` key removed: a migration may stamp a time; "the same result" is about everything else.
fn without_times(entries: &[serde_json::Value]) -> Vec<serde_json::Value> {
    entries
        .iter()
        .map(|e| match e.as_object() {
            Some(m) => serde_json::Value::Object(m.iter().filter(|(k, _)| !k.ends_with("_at")).map(|(k, v)| (k.clone(), v.clone())).collect()),
            None => e.clone(),
        })
        .collect()
}

/// The stored unknown-kept flag (addendum-2 B2: "unknown-kept is a stored flag"). The field name is a PROPOSAL: rename
/// it here only, the asserts stay.
fn unknown_kept(e: &serde_json::Value) -> bool {
    e["unknown_kept"].as_bool() == Some(true)
}

/// RED-S1-B2-6 (N, temp folders; codex round 1 B2 "two generations with the same role"). The topology holds TWO
/// worker-1 records (an older pane and its successor; persist_topology lists every live surface with a role,
/// governance.rs:3070-3081, so a doubled role is written as two entries [INFERRED]). Each is decided by ITS OWN session
/// id and saved cwd: generation A (record = default) has its file only in the lane folder, generation B (record = lane)
/// only in the default folder. A follows the lane folder, B the default folder - opposite moves, so no decision keyed by
/// role can pass (the S8 fault class: the overseer merged a role's sessions, ITEM6-SUPERVISOR-LANE.md). v0.15.5 has no
/// migration: load_topology returns the entries as written (governance.rs:3184-3191).
#[test]
fn a4578_s1_b2_6_two_generations_of_one_role_are_each_decided_by_their_own_session_id() {
    use crate::governance::b2_migrate_topology;
    let root = scratch("gen");
    let (def, lane, state) = (root.join("default"), root.join("lane"), root.join("state"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (sa, sb) = ("a4578b26-0000-4000-8000-00000000000a", "a4578b26-0000-4000-8000-00000000000b");
    let (cwa, cwb) = ("/Users/x/w/gen-a", "/Users/x/w/gen-b");
    plant(&lane, &cys::claude_project_component(cwa), &format!("{sa}.jsonl"));
    plant(&def, &cys::claude_project_component(cwb), &format!("{sb}.jsonl"));
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    write_topology(&state, vec![topo_entry("worker-1", cwa, sa, &d), topo_entry("worker-1", cwb, sb, &l)]);
    b2_migrate_topology(&state, &l, &[def.as_path(), lane.as_path()]).expect("migration");
    let entries = read_entries(&state);
    assert_eq!(entries.len(), 2, "both generations are kept: {entries:?}");
    assert_eq!(entry_of(&entries, sa)["claude_config_dir"].as_str(), Some(l.as_str()), "generation A follows its own file");
    assert_eq!(entry_of(&entries, sb)["claude_config_dir"].as_str(), Some(d.as_str()), "generation B follows its own file");
}

/// RED-S1-B2-8 (N, temp folders; addendum-2 B2 "atomic and retry-safe" 1-3). A crash between the backup and the rename
/// leaves: topology.json.pre-a4578 written, topology.json still the 0.15.5 bytes, and a torn `.topology.json.tmp` (the
/// temp name write_json_atomic uses, governance.rs:3151). The rerun gives the same entries as an uninterrupted run
/// (times aside) and leaves the backup equal to the 0.15.5 bytes. A rerun of a finished migration changes nothing and
/// never overwrites the backup. The moved record keeps its old value and the provenance `b2-transcript` (field names
/// not pinned: any field). v0.15.5 has no migration and no backup (persist_topology overwrites in place, 3142).
#[test]
fn a4578_s1_b2_8_a_crash_between_backup_and_rename_reruns_to_the_same_result() {
    use crate::governance::b2_migrate_topology;
    let root = scratch("crash");
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s1, s5) = ("a4578b28-0000-4000-8000-000000000001", "a4578b28-0000-4000-8000-000000000005");
    let (c1, c5) = ("/Users/x/w/c1", "/Users/x/w/c5");
    plant(&lane, &cys::claude_project_component(c1), &format!("{s1}.jsonl")); // worker-1 moves to the lane
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned()); // worker-5: no file, held
    let records = || vec![topo_entry("worker-1", c1, s1, &d), topo_entry("worker-5", c5, s5, &d)];
    let folders = [def.as_path(), lane.as_path()];
    // an uninterrupted run
    let a = root.join("a");
    let original = write_topology(&a, records());
    b2_migrate_topology(&a, &l, &folders).expect("migration a");
    let clean = read_entries(&a);
    let backup = |dir: &Path| std::fs::read_to_string(dir.join("topology.json.pre-a4578")).expect("backup exists");
    assert_eq!(backup(&a), original, "the backup holds the 0.15.5 bytes");
    let w1 = entry_of(&clean, s1);
    assert_eq!(w1["claude_config_dir"].as_str(), Some(l.as_str()), "worker-1 follows its file: {w1}");
    let vals: Vec<&serde_json::Value> = w1.as_object().map(|m| m.values().collect()).unwrap_or_default();
    assert!(vals.iter().any(|v| v.as_str() == Some("b2-transcript")), "provenance b2-transcript kept: {w1}");
    assert!(vals.iter().any(|v| v.as_str() == Some(d.as_str())), "the old value kept: {w1}");
    // the crash state, then the rerun
    let b = root.join("b");
    assert_eq!(write_topology(&b, records()), original, "fixture: same bytes in b");
    std::fs::write(b.join("topology.json.pre-a4578"), &original).expect("backup written before the crash");
    std::fs::write(b.join(".topology.json.tmp"), "{\"schema_version\": 1, \"entries\": [{\"role\": \"wor").expect("torn temp");
    b2_migrate_topology(&b, &l, &folders).expect("rerun after the crash");
    assert_eq!(without_times(&read_entries(&b)), without_times(&clean), "the rerun differs from an uninterrupted run");
    assert_eq!(backup(&b), original, "the backup was rewritten by the rerun");
    // a second run of a finished migration: nothing changes, the backup is never overwritten
    b2_migrate_topology(&a, &l, &folders).expect("second run");
    assert_eq!(without_times(&read_entries(&a)), without_times(&clean), "a second run changed the records");
    assert_eq!(backup(&a), original, "the backup was overwritten by a second run");
    let w1 = entry_of(&read_entries(&a), s1).clone();
    let vals: Vec<&serde_json::Value> = w1.as_object().map(|m| m.values().collect()).unwrap_or_default();
    assert!(vals.iter().any(|v| v.as_str() == Some(d.as_str())), "the second run lost the ORIGINAL old value: {w1}");
}

/// RED-S1-B2-UK (N; addendum-2 B2 "unknown-kept is a stored flag. It survives a second restart and is cleared only by
/// the owner's choice or a positive witness"; codex round 1 B2). worker-5: record = default, lane folder differs, no
/// file -> held with the flag, record unchanged. Restart 1 ends with the daemon's own write: persist_topology
/// (governance.rs:3066) runs on every claim-role, close and watchdog pass, and v0.15.5 writes only LIVE surfaces
/// (3076-3081) - a held seat runs no surface, so on v0.15.5 semantics its record would vanish here. Restart 2: still
/// held, same record. Restart 3 after its file appears in the lane folder: follows it, flag cleared.
/// ASSUMPTION to confirm at the design read: the held record lives in topology.json without a surface; if the design
/// keeps held seats as surfaces, replace the persist step by that boot step (same asserts).
#[test]
fn a4578_s1_b2_unknown_kept_survives_a_second_restart() {
    use crate::governance::{b2_migrate_topology, load_topology, persist_topology};
    let root = scratch("uk");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let s5 = "a4578b2c-0000-4000-8000-000000000005";
    let c5 = "/Users/x/w/c5";
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let folders = [def.as_path(), lane.as_path()];
    write_topology(&state, vec![topo_entry("worker-5", c5, s5, &d)]);
    // restart 1
    b2_migrate_topology(&state, &l, &folders).expect("restart 1");
    let e = entry_of(&read_entries(&state), s5).clone();
    assert!(unknown_kept(&e), "held with the stored flag: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(d.as_str()), "the record is kept: {e}");
    let daemon = crate::state::Daemon::new(sock.clone());
    crate::governance::b2_boot_with(&daemon, &l, &folders, &[]); // S1-R1 R2: the carry is the boot step's memory
    persist_topology(&daemon);
    // restart 2
    b2_migrate_topology(&state, &l, &folders).expect("restart 2");
    let loaded = load_topology(&daemon);
    let entries = loaded.as_array().cloned().unwrap_or_default();
    let e = entries.iter().find(|x| x["session_id"].as_str() == Some(s5)).unwrap_or_else(|| panic!("worker-5 vanished: {entries:?}"));
    assert!(unknown_kept(e), "the flag did not survive the second restart: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(d.as_str()), "{e}");
    // a positive witness clears it
    plant(&lane, &cys::claude_project_component(c5), &format!("{s5}.jsonl"));
    b2_migrate_topology(&state, &l, &folders).expect("restart 3");
    let e = entry_of(&read_entries(&state), s5).clone();
    assert_eq!(e["claude_config_dir"].as_str(), Some(l.as_str()), "follows the positive witness: {e}");
    assert!(!unknown_kept(&e), "the flag stays after a positive witness: {e}");
}

// ───────────────────────────── B1 (head ruling 5, REPLACES ruling 4 point 1) ─────────────────────────────

/// RED-A5-B1-1 (N). A lane in the copy (lane-intent.json) but missing from depts.json: socket answers -> the FULL row is
/// put back (team_proposal_id included: javis_formation.py:1279-1282, 1462-1468 read it). Socket dead -> visible hold
/// "department <name> is not in the list any more: start or delete?", whatever tombstone or old removal record exists;
/// one notice, not one per tick. Tombstone + row both present (dept-14) -> the same hold. Only a 0.15.6 owner-intent
/// record for THIS lane AND generation is a confirmed deletion; one for an older generation is not. v0.15.5 has no
/// copy and no put-back (cys-dept reg_remove 4439-4441, 5190, 5234-5244 remove rows for good).
/// Replaces the ruling-4 rows (never written): "old tool deletes in the update window -> stays deleted",
/// "tombstone + row -> not started, named", "unreadable tombstone list -> notice".
#[test]
fn a4578_a5_b1_lane_missing_from_the_registry_is_put_back_held_or_deleted_only_by_owner_intent() {
    use crate::governance::{lane_put_back_decision as decide, LaneFacts, LaneVerdict};
    use std::collections::HashSet;
    let row = json!({"name": "dept-9", "socket": "/Users/x/.local/state/cys-dept-dept-9/cys.sock",
                     "pack_dir": "/Users/x/.cys/pack-dept-dept-9", "account_dir": "/Users/x/.cys/claude-default-dept-9",
                     "cwd": "/Users/x", "team_proposal_id": "tp-a4578-0009"});
    let up = LaneFacts { name: "dept-9", copy_row: &row, in_registry: false, socket_answers: true, tombstone: false,
                         old_removal_record: false, generation: 4, owner_delete_generation: None };
    let mut noticed = HashSet::new();
    assert_eq!(decide(&up, &mut noticed), LaneVerdict::PutBack(row.clone()), "answers: the full row back");
    let dead = LaneFacts { socket_answers: false, ..up };
    match decide(&dead, &mut noticed) {
        LaneVerdict::Hold { notice: Some(t) } => {
            assert!(t.contains("department dept-9 is not in the list any more: start or delete?"), "{t}")
        }
        other => panic!("a dead lane missing from the list is a visible hold with one notice, got {other:?}"),
    }
    assert_eq!(decide(&dead, &mut noticed), LaneVerdict::Hold { notice: None }, "one notice, not one per tick");
    let hold = |f: &LaneFacts| matches!(decide(f, &mut HashSet::new()), LaneVerdict::Hold { .. });
    assert!(hold(&LaneFacts { tombstone: true, ..dead }), "a v0.15.5 tombstone proves no owner delete");
    assert!(hold(&LaneFacts { old_removal_record: true, ..dead }), "an old removal record proves no owner delete");
    assert!(hold(&LaneFacts { in_registry: true, tombstone: true, ..dead }), "tombstone + row (dept-14), socket dead");
    assert!(hold(&LaneFacts { in_registry: true, tombstone: true, ..up }), "tombstone + row (dept-14), socket answers");
    assert!(hold(&LaneFacts { owner_delete_generation: Some(3), ..dead }), "an owner delete of an OLDER generation");
    assert_eq!(decide(&LaneFacts { owner_delete_generation: Some(4), ..dead }, &mut HashSet::new()), LaneVerdict::Deleted);
    assert_eq!(decide(&LaneFacts { in_registry: true, ..up }, &mut HashSet::new()), LaneVerdict::Keep, "control row");
}

/// RED-A5-B1-C1 (C, source pin, green on v0.15.5): the premise of ruling 5 B1. v0.15.5 writes the department tombstone
/// by itself: reap classifies an answering lane IDLE and runs down-sock (cys-dept:5251-5252), and down-sock writes the
/// tombstone (5094) before it removes the row (5100) - the exact "tombstone + missing row" shape ruling 4 had read as an
/// owner's delete. If this control fails on v0.15.5, the pin is broken, not the product.
/// INT3 R8: a7894dd29 (A5 P5 FIX, P5-697 M1) put `lane_word "$name" service-off` before reg_remove on the row-removal
/// line, and acc6a43af (P5 FIX 4, F-5b) records a service that stays; the pin follows that line (cys-dept:5114), so this
/// row is no longer green on v0.15.5 itself. What it proves is unchanged: the tombstone (5107) comes before the row removal.
#[test]
fn a4578_a5_b1_v0155_writes_the_tombstone_itself_on_an_idle_reap() {
    let src = include_str!("../../../cysjavis-pack/bin/cys-dept");
    assert!(src.contains("reap: IDLE $nm → down-sock teardown\"; \"$0\" down-sock \"$sk\""), "the idle reap calls down-sock");
    let tomb = src.find("[ -n \"$name\" ] && dept_tombstone \"$name\" || true").expect("down-sock writes the tombstone");
    let rm = src
        .find("if [ -n \"$name\" ]; then lane_word \"$name\" service-off || _svc=\"$SVC_LEFT\"; reg_remove \"$name\" || exit $?; fi")
        .expect("down-sock removes the row (the line since a7894dd29 / acc6a43af)");
    assert!(tomb < rm, "down-sock: the tombstone comes before the row removal");
}

// ───────────────────────────── ruling 4 points 2-3 (confirmed by ruling 5), N3 ─────────────────────────────

/// The element right after `<key>{key}</key>` in a plist text (`<true/>`, `<false/>`, `<dict>`, ...), or None.
#[cfg(target_os = "macos")]
fn plist_value_after<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("<key>{key}</key>");
    let i = plist.find(&k)? + k.len();
    let rest = plist[i..].trim_start();
    let end = rest.find('>')? + 1;
    Some(&rest[..end])
}

/// RED-A5-R4-2a (N, macOS). The rendered LANE plist neither runs at load nor keeps alive (absent or `<false/>`; a
/// KeepAlive dict would also restart), so only the base watcher starts a lane and A6's 3 restarts in 30 min hold. Its
/// label is the lane's own (addendum-2 A3: com.cysjavis.cysd.<lane>), and its program is the cysd of the registered
/// installation it is given - here a ~/Applications one (ruling 5 N3: "the lane service uses the same path").
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_r4_2_lane_plist_neither_runs_at_load_nor_keeps_alive() {
    let daemon = Path::new("/Users/x/Applications/cys.app/Contents/MacOS/cysd");
    // A5 P2: the plist takes the lane's HOME and values too (RED row 6); this row checks only what it checked at K.
    let p = cys::launchd::render_lane_plist(&cys::launchd::LanePlist {
        lane: "dept-7",
        daemon,
        log: Path::new("/Users/x/.local/state/cys-dept-dept-7/cysd.log"),
        home: Path::new("/Users/x"),
        socket: Path::new("/Users/x/.local/state/cys-dept-dept-7/cys.sock"),
        pack: Path::new("/Users/x/.cys/pack-dept-dept-7"),
        account: None,
    });
    for key in ["RunAtLoad", "KeepAlive"] {
        let v = plist_value_after(&p, key);
        assert!(v.is_none() || v == Some("<false/>"), "lane plist {key} = {v:?}:\n{p}");
    }
    assert!(p.contains("<string>com.cysjavis.cysd.dept-7</string>"), "the lane's own label:\n{p}");
    assert!(p.contains(&format!("<string>{}</string>", daemon.display())), "the registered installation's cysd:\n{p}");
}

/// RED-A5-R4-2b (C, macOS, green on v0.15.5). The BASE plist keeps RunAtLoad and KeepAlive true (src/launchd.rs:61-73).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_r4_2_base_plist_keeps_run_at_load_and_keep_alive() {
    let p = cys::launchd::render_plist(Path::new("/Applications/cys.app/Contents/MacOS/cysd"), Path::new("/tmp/cysd.log"));
    assert_eq!(plist_value_after(&p, "RunAtLoad"), Some("<true/>"), "{p}");
    assert_eq!(plist_value_after(&p, "KeepAlive"), Some("<true/>"), "{p}");
}

/// RED-A5-R4-3 (N, macOS). A starting cysd: the launchd job itself listens; a second start within 60 s of a handoff
/// joins, waits for the socket up to B(N) and verifies (never starts in place); a start in place (A4, with its notice)
/// only after the service itself failed or with no GUI session; an unreadable or timed-out launchctl reply is unknown,
/// never a licence to start in place (codex round 2 Q2.3). Base: while its label is loaded it keeps ownership - no
/// direct start even when the kickstart failed; with the label not loaded and the service failing, one direct start.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_r4_3_a_second_start_joins_and_only_a_failed_service_or_no_gui_starts_in_place() {
    use cys::launchd::{start_move as mv, LabelReply, StartFacts, StartMove};
    let lane = StartFacts { base: false, label: LabelReply::Loaded { pid: None }, own_pid: 4242, gui_session: true,
                            service_failed: false, secs_since_handoff: None };
    assert_eq!(mv(&StartFacts { label: LabelReply::Loaded { pid: Some(4242) }, ..lane }), StartMove::Listen, "the job listens");
    assert_eq!(mv(&StartFacts { label: LabelReply::Loaded { pid: Some(999) }, ..lane }), StartMove::JoinWaitVerify, "another live job");
    assert_eq!(mv(&lane), StartMove::HandOff, "a non-job start hands off to launchd");
    assert_eq!(mv(&StartFacts { label: LabelReply::NotLoaded, ..lane }), StartMove::HandOff, "not loaded: bootstrap + kickstart");
    assert_eq!(mv(&StartFacts { secs_since_handoff: Some(10), ..lane }), StartMove::JoinWaitVerify, "second start inside 60 s");
    assert_eq!(mv(&StartFacts { secs_since_handoff: Some(61), ..lane }), StartMove::HandOff, "after 60 s a new handoff");
    assert_eq!(mv(&StartFacts { service_failed: true, ..lane }), StartMove::StartInPlaceWithNotice, "launchctl failed");
    assert_eq!(mv(&StartFacts { gui_session: false, ..lane }), StartMove::StartInPlaceWithNotice, "no GUI session");
    for f in [StartFacts { label: LabelReply::Unreadable, ..lane },
              StartFacts { label: LabelReply::Unreadable, secs_since_handoff: Some(10), ..lane }] {
        let m = mv(&f);
        assert!(m != StartMove::StartInPlaceWithNotice && m != StartMove::Listen, "unreadable launchctl reply = unknown: {m:?}");
    }
    let base = StartFacts { base: true, ..lane };
    assert_eq!(mv(&StartFacts { label: LabelReply::Loaded { pid: Some(4242) }, ..base }), StartMove::Listen);
    for f in [StartFacts { label: LabelReply::Loaded { pid: Some(999) }, ..base },
              StartFacts { label: LabelReply::Loaded { pid: Some(999) }, service_failed: true, ..base },
              StartFacts { label: LabelReply::Unreadable, ..base }] {
        let m = mv(&f);
        assert!(m != StartMove::StartInPlaceWithNotice && m != StartMove::Listen, "base job runs, or unknown: no direct start: {m:?}");
    }
    // HEAD-RULING-A5-P123-R1-697.md F13 takes back "never in place beside a loaded label": the service failed and no pid is there
    for f in [StartFacts { service_failed: true, ..base },
              StartFacts { label: LabelReply::Unreadable, service_failed: true, ..base }] {
        assert_eq!(mv(&f), StartMove::StartInPlaceWithNotice, "base: its service failed and runs no job: one direct start");
    }
    assert_eq!(mv(&StartFacts { label: LabelReply::NotLoaded, service_failed: true, ..base }), StartMove::StartInPlaceWithNotice,
               "base: service cannot load -> one direct start (M3)");
}

/// RED-A5-R4-4 (N; head ruling 4 point 4 as restated by ruling 5 "R4-4 STOP"; codex round 2 Q2.4). Six slow seats on
/// ONE login folder, forced stop (fake clock, seats never exit): every seat has its own Ctrl-C time; all are signalled
/// by 90 s; no kill before every seat was signalled, and none before that seat's own 30 s; the lane limit is 120 s.
/// Every seat is signalled at second 0, one folder too (HEAD-RULING-A4578-A5-P4-STOP-684.md Q1, in place of addendum-2 A5's
/// serial stop; the timeline lists each seat's first Ctrl-C only, ADD1 A3 sends a second one 0.3 s later). Control: seats
/// that exit 5 s after their Ctrl-C are never killed. v0.15.5 kills every descendant at once (governance.rs:5322-5324).
#[test]
fn a4578_a5_r4_4_six_slow_seats_on_one_folder_are_all_signalled_by_90s_and_none_is_killed_cold() {
    use crate::governance::{forced_stop_timeline, StopStep};
    let f = "/Users/x/.cys/claude-default-dept-7";
    let tl = forced_stop_timeline(&[f; 6], &[None; 6]);
    let times = |i: usize, k: &StopStep| tl.iter().filter(|(_, s, x)| *s == i && x == k).map(|(t, _, _)| *t).collect::<Vec<u64>>();
    let mut sig = Vec::new();
    let mut kill = Vec::new();
    for i in 0..6 {
        let c = times(i, &StopStep::CtrlC);
        let k = times(i, &StopStep::Kill);
        assert_eq!(c.len(), 1, "seat {i}: exactly one Ctrl-C: {tl:?}");
        assert_eq!(k.len(), 1, "seat {i}: a slow seat is killed once, at the end of a forced stop: {tl:?}");
        sig.push(c[0]);
        kill.push(k[0]);
    }
    let last = *sig.iter().max().expect("six seats");
    assert!(last <= 90, "every seat signalled by 90 s: {sig:?}");
    for i in 0..6 {
        assert!(kill[i] >= last, "seat {i} killed at {} before every seat was signalled ({last}): {tl:?}", kill[i]);
        assert!(kill[i] >= sig[i] + 30, "seat {i} killed at {} inside its own 30 s from {}: {tl:?}", kill[i], sig[i]);
        assert!(kill[i] <= 120, "seat {i} outlives the 120 s lane limit: {tl:?}");
    }
    assert!(tl.iter().all(|(t, _, _)| *t <= 120), "an event after the lane limit: {tl:?}");
    assert!(sig.iter().all(|&s| s == 0), "every seat is signalled at second 0, one folder too: {sig:?}");
    let fast = forced_stop_timeline(&[f; 6], &[Some(5); 6]);
    assert!(fast.iter().all(|(_, _, k)| *k != StopStep::Kill), "a seat that exits is never killed: {fast:?}");
    assert_eq!(fast.iter().filter(|(_, _, k)| *k == StopStep::CtrlC).count(), 6, "every seat was asked: {fast:?}");
}

// ───────────────────────────── M1 rows 3 (daemon side), B3 control ─────────────────────────────

/// RED-S1-M1-3a (D, source pin; addendum-2 M1 entry point 3). The idempotent create reply carries the folder, so the CLI
/// pins from the daemon's value. v0.15.5's reuse reply is surface_id, surface_ref, pid, idempotent_reuse only
/// (handlers.rs:6937-6941), so a reused seat's CLI falls back to its own env (cys.rs:17010-17012). The pin reads the
/// json! object around `"idempotent_reuse": true`; if the fix builds that reply in a helper, move the pin there.
#[test]
fn a4578_s1_m1_3_idempotent_create_reply_carries_the_folder() {
    let src = include_str!("handlers.rs");
    let i = src.find("\"idempotent_reuse\": true").expect("the idempotent reuse reply");
    let start = src[..i].rfind("json!({").expect("reply object start");
    let end = i + src[i..].find("})").expect("reply object end");
    let obj = &src[start..end];
    assert!(obj.contains("\"claude_config_dir\""), "the idempotent create reply carries no folder:\n{obj}");
}

/// RED-S6-B3-C1 (C, source pin, green on v0.15.5; ruling 5 B3 "old running lanes: use the incarnation already in
/// system.identify"). system.identify already answers `incarnation` (handlers.rs:6801).
#[test]
fn a4578_s6_b3_identify_already_answers_the_incarnation() {
    let src = include_str!("handlers.rs");
    let i = src.find("\"daemon_pid\": std::process::id(),").expect("the system.identify reply");
    let seg = &src[i..i + src[i..].find("}),").expect("end of the reply")];
    assert!(seg.contains("\"incarnation\": daemon.incarnation"), "{seg}");
}

// ═════════════════════════════ S1 fix RED (W 693, 12-16): head rulings S1-R1 + ADD1 ═════════════════════════════
// round/_evidence/a4578/s1-fix/RED-TESTS-R1-R12.md (+ ADDENDUM-1). Status when written: NOT RUN (no cargo on this seat);
// run in build s1-red2 at this commit (named tests red), then green in build s1-2 at the fix commit.

/// RED-S1-R1-1 (D; ruling R1 + ADD1 X1). A held role is refused at create unless the call says resolve_hold: true - a named
/// folder alone does not open it (restore and phoenix always send one). The refusal names role, recorded folder and the one
/// start command; no seat is made. A role that is not held is created (control). resolve_hold starts it and releases the
/// hold; the marker keeps the held row (R7). 88e6e022 creates every role (H:6830-7128).
#[test]
fn a4578_s1_r1_create_of_a_held_role_is_refused_unless_the_call_resolves_the_hold() {
    use crate::governance::{b2_boot_with, b2_held_seats};
    let root = scratch("r1");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let s5 = "a4578a11-0000-4000-8000-000000000005";
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    write_topology(&state, vec![topo_entry("worker-5", "/Users/x/w/c5", s5, &d)]); // no file anywhere, record != lane: held
    let daemon = crate::state::Daemon::new(sock.clone());
    b2_boot_with(&daemon, &l, &[def.as_path(), lane.as_path()], &[]);
    let create = |params: serde_json::Value| -> serde_json::Value {
        let req = cys::Request { id: json!(1), method: "surface.create".into(), params };
        match crate::handlers::dispatch(&daemon, req, None) {
            crate::handlers::Reply::Single(v) => v,
            _ => panic!("surface.create answers one reply"),
        }
    };
    let r = create(json!({"cmd": "sleep 30", "role": "worker-5", "claude_config_dir": l}));
    assert_eq!(r["error"]["code"], json!("held_login_folder"), "a named folder opened the hold: {r}");
    let msg = r["error"]["message"].as_str().unwrap_or("");
    for want in ["worker-5", d.as_str(), "--resolve-hold", "--config-dir"] {
        assert!(msg.contains(want), "the refusal names {want}: {msg}");
    }
    assert!(daemon.roles.lock().unwrap().get("worker-5").is_none(), "a seat was made for the held role");
    let ok = create(json!({"cmd": "sleep 30", "role": "worker-9"}));
    assert_eq!(ok["ok"], json!(true), "control: a role that is not held is created: {ok}");
    let ok = create(json!({"cmd": "sleep 30", "role": "worker-5", "claude_config_dir": l, "resolve_hold": true}));
    assert_eq!(ok["ok"], json!(true), "resolve_hold starts the held role: {ok}");
    assert!(b2_held_seats(&daemon).is_empty(), "the hold outlived the owner's choice");
    let marker: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state.join("a4578-b2.done")).expect("marker")).expect("marker parses");
    let row = marker["decisions"].as_array().and_then(|a| a.iter().find(|r| r["session_id"] == json!(s5)).cloned());
    let row = row.unwrap_or_else(|| panic!("the held record is not in the marker: {marker}"));
    assert_eq!((row["old_folder"].as_str(), row["decision"].as_str()), (Some(d.as_str()), Some("hold")), "{row}");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-R2-1 (D; ruling R2, codex B2). The held record is carried from the daemon's MEMORY: after the boot step the
/// disk copy turns unreadable mid-life and the daemon's own write still keeps it (id, original folder, flag); a held row
/// written to disk later by someone else is NOT carried. 88e6e022 re-reads the disk on every write (governance.rs:3133 ->
/// 36592-36597) and an unreadable file becomes an empty carry.
#[test]
fn a4578_s1_r2_held_record_is_carried_from_memory_not_from_a_disk_reread() {
    use crate::governance::{b2_boot_with, persist_topology};
    let root = scratch("r2mem");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s5, s8) = ("a4578a21-0000-4000-8000-000000000005", "a4578a21-0000-4000-8000-000000000008");
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    write_topology(&state, vec![topo_entry("worker-5", "/Users/x/w/c5", s5, &d)]);
    let daemon = crate::state::Daemon::new(sock.clone());
    b2_boot_with(&daemon, &l, &[def.as_path(), lane.as_path()], &[]);
    std::fs::write(state.join("topology.json"), "{\"schema_version\": 1, \"entries\": [").expect("torn copy");
    persist_topology(&daemon);
    let e = entry_of(&read_entries(&state), s5).clone();
    assert!(unknown_kept(&e) && e["claude_config_dir"].as_str() == Some(d.as_str()), "the hold was lost: {e}");
    let mut later = topo_entry("worker-8", "/Users/x/w/c8", s8, &d);
    later["unknown_kept"] = json!(true);
    write_topology(&state, vec![e, later]);
    persist_topology(&daemon);
    assert!(read_entries(&state).iter().all(|x| x["session_id"].as_str() != Some(s8)), "the carry re-read the disk");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-R2-2 (D; ruling R2). The migration fails on every try (the backup's temp name `.topology.json.pre-a4578.tmp` is a
/// folder, so write_json_atomic's File::create fails, governance.rs:3155-3157): the records stay byte-equal, no marker is
/// written, every Claude record whose folder differs from the lane folder is held for this life (a create without a folder is
/// refused; the lane-folder record and a non-Claude record are not), and ONE feed notice says so (ADD1 X2; the topology
/// overlay of the first draft was dropped by ADD1 X1). 88e6e022 logs and goes on with nothing held (36585-36587).
#[test]
fn a4578_s1_r2_failed_migration_holds_claude_records_off_the_lane_for_this_life_with_one_alert() {
    use crate::governance::b2_boot_with;
    let root = scratch("r2fail");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s1, s2, s3) = ("a4578a22-0000-4000-8000-000000000001", "a4578a22-0000-4000-8000-000000000002", "a4578a22-0000-4000-8000-000000000003");
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    plant(&lane, &cys::claude_project_component("/Users/x/w/c1"), &format!("{s1}.jsonl")); // a working migration would move it
    let mut codex = topo_entry("reviewer-codex", "/Users/x/w/c3", s3, &d);
    codex["agent"] = json!("codex");
    codex["agent_bin"] = json!("codex");
    let original = write_topology(&state, vec![
        topo_entry("worker-1", "/Users/x/w/c1", s1, &d), topo_entry("worker-2", "/Users/x/w/c2", s2, &l), codex]);
    std::fs::create_dir_all(state.join(".topology.json.pre-a4578.tmp")).expect("block every backup write");
    let daemon = crate::state::Daemon::new(sock.clone());
    let before = daemon.feed_items.lock().unwrap().len();
    b2_boot_with(&daemon, &l, &[def.as_path(), lane.as_path()], &[]);
    assert_eq!(std::fs::read_to_string(state.join("topology.json")).expect("topology"), original, "records changed");
    assert!(!state.join("a4578-b2.done").exists(), "a failed migration wrote the marker");
    let alerts: Vec<String> = daemon.feed_items.lock().unwrap()[before..].iter().filter(|i| i.kind == "warn").map(|i| i.body.clone()).collect();
    assert_eq!(alerts.len(), 1, "one alert says so: {alerts:?}");
    assert!(alerts[0].contains("worker-1"), "{alerts:?}");
    let rpc = |method: &str, params: serde_json::Value| -> serde_json::Value {
        let req = cys::Request { id: json!(1), method: method.into(), params };
        match crate::handlers::dispatch(&daemon, req, None) {
            crate::handlers::Reply::Single(v) => v,
            _ => panic!("one reply"),
        }
    };
    assert_eq!(rpc("surface.create", json!({"cmd": "sleep 30", "role": "worker-1"}))["error"]["code"], json!("held_login_folder"));
    assert_eq!(rpc("surface.create", json!({"cmd": "sleep 30", "role": "worker-2"}))["ok"], json!(true), "lane-folder record held");
    assert_eq!(rpc("surface.create", json!({"cmd": "sleep 30", "role": "reviewer-codex"}))["ok"], json!(true), "non-Claude held");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-R2-3 (N; ADD1 X5a, X5b). (a) With the marker present a failed step holds only the records already flagged; a record
/// off the lane folder that an earlier boot decided is not held. (b) An unparseable topology.json is set aside as
/// topology.json.unreadable-<epoch> with its bytes before the first write over it. 88e6e022 holds nothing and its
/// persist_topology overwrites the file (G:3142-3157). D3 (head S1-R2 final): (b) is the kind Daemon::new's tombstone reader
/// leaves in place - not UTF-8 (a malformed JSON text is that reader's, pinned by the C2 test); the notice names the file.
#[test]
fn a4578_s1_r2_failed_step_with_marker_holds_only_flagged_records_and_an_unreadable_file_is_set_aside() {
    use crate::governance::{b2_boot_with, b2_held_seats, persist_topology};
    let root = scratch("r2x5");
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let folders = [def.as_path(), lane.as_path()];
    // (a) marker present, the backup write fails on every try
    let sock = root.join("a").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (s1, s5) = ("a4578a23-0000-4000-8000-000000000001", "a4578a23-0000-4000-8000-000000000005");
    let mut flagged = topo_entry("worker-5", "/Users/x/w/c5", s5, &d);
    flagged["unknown_kept"] = json!(true);
    write_topology(&state, vec![topo_entry("worker-1", "/Users/x/w/c1", s1, &d), flagged]);
    std::fs::write(state.join("a4578-b2.done"), "{\"a4578_b2\": 1}\n").expect("an earlier boot's marker");
    std::fs::create_dir_all(state.join(".topology.json.pre-a4578.tmp")).expect("block every backup write");
    let daemon = crate::state::Daemon::new(sock.clone());
    b2_boot_with(&daemon, &l, &folders, &[]);
    let roles: Vec<String> = b2_held_seats(&daemon).iter().filter_map(|h| h["role"].as_str().map(String::from)).collect();
    assert_eq!(roles, vec!["worker-5".to_string()], "with the marker only the flagged record is held");
    crate::state::test_stop_daemon(&daemon);
    // (b) an unparseable file
    let sock = root.join("b").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    std::fs::create_dir_all(&state).expect("state dir");
    let torn: &[u8] = b"{\"schema_version\": 1, \"entries\": [{\"role\": \"wor\xff\xfe";
    std::fs::write(state.join("topology.json"), torn).expect("topology that is not UTF-8");
    let daemon = crate::state::Daemon::new(sock.clone());
    assert!(state.join("topology.json").exists(), "fixture: Daemon::new left the not-UTF-8 file in place");
    let before = daemon.feed_items.lock().unwrap().len();
    b2_boot_with(&daemon, &l, &folders, &[]);
    persist_topology(&daemon);
    let aside: Vec<PathBuf> = std::fs::read_dir(&state).expect("state").flatten().map(|d| d.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("topology.json.unreadable-"))).collect();
    assert_eq!(aside.len(), 1, "the unreadable file was not set aside: {aside:?}");
    assert_eq!(std::fs::read(&aside[0]).expect("aside"), torn, "its bytes changed");
    let name = aside[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let alerts: Vec<String> = daemon.feed_items.lock().unwrap()[before..].iter().filter(|i| i.kind == "warn").map(|i| i.body.clone()).collect();
    assert!(alerts.len() == 1 && alerts[0].contains(name.as_str()), "one notice naming {name}: {alerts:?}");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-H1-1 (N; head finding H1, ruling R3). One alert per held role at boot through the feed notice the app shows
/// (kind "warn": state.rs:5481-5488, ui/src/feedclass.ts:99), naming role, folder and the command; a role with a decided
/// record left gets none (H5); a second boot step in the same life adds none; org.status (= `cys status --json`,
/// cys.rs:23832-23840) carries the same text in `held_seats`. 88e6e022: the hold shows only in the text mode of
/// `cys status` (cys.rs:23862-23870); no feed item, no JSON key.
#[test]
fn a4578_s1_h1_one_alert_per_held_role_and_the_same_text_in_status_json() {
    use crate::governance::b2_boot_with;
    let root = scratch("h1");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s5, sa, sb) = ("a4578a31-0000-4000-8000-000000000005", "a4578a31-0000-4000-8000-00000000000a", "a4578a31-0000-4000-8000-00000000000b");
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    plant(&lane, &cys::claude_project_component("/Users/x/w/b"), &format!("{sb}.jsonl")); // worker-1 gen B is decided
    write_topology(&state, vec![
        topo_entry("worker-5", "/Users/x/w/c5", s5, &d),   // held
        topo_entry("worker-1", "/Users/x/w/a", sa, &d),    // held generation
        topo_entry("worker-1", "/Users/x/w/b", sb, &l),    // decided generation -> worker-1 is not a held role
    ]);
    let daemon = crate::state::Daemon::new(sock.clone());
    let before = daemon.feed_items.lock().unwrap().len();
    let folders = [def.as_path(), lane.as_path()];
    b2_boot_with(&daemon, &l, &folders, &[]);
    b2_boot_with(&daemon, &l, &folders, &[]); // once per daemon life
    let alerts: Vec<String> = daemon.feed_items.lock().unwrap()[before..].iter().filter(|i| i.kind == "warn").map(|i| i.body.clone()).collect();
    assert_eq!(alerts.len(), 1, "one alert per held role, once per life: {alerts:?}");
    for want in ["worker-5", d.as_str(), "--resolve-hold", "--config-dir"] {
        assert!(alerts[0].contains(want), "the alert names {want}: {}", alerts[0]);
    }
    assert!(!alerts.iter().any(|a| a.contains("worker-1")), "a role with a decided record is not held: {alerts:?}");
    let req = cys::Request { id: json!(1), method: "org.status".into(), params: json!({}) };
    let crate::handlers::Reply::Single(r) = crate::handlers::dispatch(&daemon, req, None) else { panic!("one reply") };
    let held = r["result"]["held_seats"].as_array().cloned().unwrap_or_default();
    assert_eq!(held.len(), 1, "status json: {held:?}");
    assert_eq!(held[0]["role"], json!("worker-5"));
    assert_eq!(held[0]["text"].as_str(), Some(alerts[0].as_str()), "the same text in status and in the alert");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S0-SP-1 (S9 ruling F4; one dispatch, no process start). org.status names the socket of the daemon that answers,
/// as identify does (handlers.rs `"socket_path": daemon.socket_path.to_string_lossy()`), so a formation binds roster and
/// lane in ONE answer. K d1598ef1 has no such key: a formation had to ask identify as a second call.
#[test]
fn a4578_s0_org_status_names_the_socket_of_the_answering_daemon() {
    let sock = scratch("orgsock").join("cysd.sock");
    let daemon = crate::state::Daemon::new(sock.clone());
    let req = cys::Request { id: json!(1), method: "org.status".into(), params: json!({}) };
    let crate::handlers::Reply::Single(r) = crate::handlers::dispatch(&daemon, req, None) else { panic!("one reply") };
    assert_eq!(r["result"]["daemon"]["socket_path"], json!(sock.to_string_lossy()), "org.status daemon: {}", r["result"]["daemon"]);
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-H3-1 (D; head finding H3; 0.15.6, 12-23: the login folder stays). A Claude record with no session id and a folder other than
/// the lane folder has no conversation to lose: it is not held, and it keeps its own folder as v0.15.5 does. Both shapes: a null id
/// and an empty id.
#[test]
fn a4578_s1_h3_a_record_without_a_session_id_keeps_its_folder_and_is_not_held() {
    use crate::governance::b2_migrate_topology;
    let root = scratch("h3");
    let (def, lane, state) = (root.join("default"), root.join("lane"), root.join("state"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let mut a = topo_entry("worker-3", "/Users/x/w/c3", "", &d);
    a["session_id"] = serde_json::Value::Null;
    write_topology(&state, vec![a, topo_entry("worker-4", "/Users/x/w/c4", "", &d)]);
    b2_migrate_topology(&state, &l, &[def.as_path(), lane.as_path()]).expect("migration");
    let entries = read_entries(&state);
    assert_eq!(entries.len(), 2, "{entries:?}");
    for e in &entries {
        let role = e["role"].as_str().unwrap_or("?");
        assert!(!unknown_kept(e), "{role}: a record with no conversation was held: {e}");
        assert_eq!(e["claude_config_dir"].as_str(), Some(d.as_str()), "{role}: keeps its folder: {e}");
    }
}

/// RED-S1-R4-1 (D; ruling R4, codex M2). A DIRECTORY named like the transcript is no witness: found = a regular file.
/// On 88e6e022 any metadata success counts (governance.rs:36436).
#[test]
fn a4578_s1_r4_a_directory_named_like_the_transcript_is_no_witness() {
    use crate::governance::{b2_decide, b2_transcript_folders, B2Decision};
    let root = scratch("r4dir");
    let (lane, other) = (root.join("lane"), root.join("other"));
    let cwd = "/Users/x/w/r4";
    let comp = cys::claude_project_component(cwd);
    let sid = "a4578r41-0000-4000-8000-000000000001";
    std::fs::create_dir_all(lane.join("projects").join(&comp).join(format!("{sid}.jsonl"))).expect("a directory at the leaf");
    std::fs::create_dir_all(&other).expect("folder");
    let l = lane.to_string_lossy().into_owned();
    let got = b2_transcript_folders(sid, cwd, &[lane.as_path(), other.as_path()]);
    assert!(got.found.is_empty(), "a directory counted as the transcript: {got:?}");
    assert_eq!(b2_decide(&l, &l, &got), B2Decision::Fresh, "record = lane, no transcript file: {got:?}"); // see (b)1 note
    plant(&other, &comp, &format!("{sid}.jsonl")); // positive control: the same name as a regular file
    let got = b2_transcript_folders(sid, cwd, &[lane.as_path(), other.as_path()]);
    assert_eq!(got.found, vec![other.to_string_lossy().into_owned()], "{got:?}");
}

/// RED-S1-R4-2 (D, unix; ruling R4 + H4). One file under two folder names (a symlinked folder) is ONE witness, by the
/// canonical path of the found file; the record's own name wins. On 88e6e022 text comparison makes it two copies.
#[cfg(unix)]
#[test]
fn a4578_s1_r4_one_file_under_two_folder_names_is_one_witness_and_the_record_name_wins() {
    use crate::governance::{b2_migrate_topology, b2_transcript_folders};
    let root = scratch("r4alias");
    let (real, alias, lane, state) = (root.join("real"), root.join("alias"), root.join("lane"), root.join("state"));
    for f in [&real, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    std::os::unix::fs::symlink(&real, &alias).expect("alias -> real");
    let cwd = "/Users/x/w/r4b";
    let sid = "a4578r42-0000-4000-8000-000000000001";
    plant(&real, &cys::claude_project_component(cwd), &format!("{sid}.jsonl"));
    let s = |p: &PathBuf| p.to_string_lossy().into_owned();
    let got = b2_transcript_folders(sid, cwd, &[real.as_path(), alias.as_path(), lane.as_path()]);
    assert_eq!(got.found, vec![s(&real)], "one file under two names is one witness, first name given: {got:?}");
    assert!(got.unknown.is_empty(), "{got:?}");
    // the record names the alias, the lane differs, the boot list names the real folder first
    write_topology(&state, vec![topo_entry("worker-2", cwd, sid, &s(&alias))]);
    b2_migrate_topology(&state, &s(&lane), &[real.as_path(), lane.as_path()]).expect("migration");
    let e = entry_of(&read_entries(&state), sid).clone();
    assert!(!unknown_kept(&e), "one file under two names was held as two copies: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&alias).as_str()), "the record's own name wins, no move: {e}");
}

/// RED-S1-R4-3 (N; ruling R4, codex M2). The boot list includes every account_dir in depts.json (also one outside
/// ~/.cys/claude*); an error while listing folders is reported as unknown (ADD2 C1: it no longer blocks the one copy in the
/// lane folder). 88e6e022 reads no registry and drops a
/// read_dir error (G:36565-36588).
#[test]
fn a4578_s1_r4_boot_list_includes_registry_account_folders_and_a_listing_error_is_unknown() {
    use crate::governance::{b2_boot_folders, b2_migrate_topology_in};
    let root = scratch("r4reg");
    let (home, def, lane) = (root.join("home"), root.join("default"), root.join("lane"));
    let acct = root.join("elsewhere").join("acct-x");
    for f in [&home.join(".cys"), &def, &lane, &acct] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let reg = root.join("depts.json");
    let doc = json!({"depts": {"dept-9": {"socket": "/Users/x/.local/state/cys-dept-dept-9/cys.sock", "account_dir": s(&acct)}}});
    std::fs::write(&reg, serde_json::to_string_pretty(&doc).expect("json")).expect("registry");
    let no_reg = root.join("no-depts.json"); // missing registry = no lanes, not an error
    let (owned, unknown) = b2_boot_folders(&home, &reg, &s(&lane), &s(&def));
    assert!(owned.contains(&acct) && unknown.is_empty(), "the registry's account folder is listed: {owned:?} {unknown:?}");
    let cwd = "/Users/x/w/r4c";
    let sid = "a4578r43-0000-4000-8000-000000000001";
    let comp = cys::claude_project_component(cwd);
    plant(&lane, &comp, &format!("{sid}.jsonl"));
    plant(&acct, &comp, &format!("{sid}.jsonl")); // a second copy in a registered account folder
    let run = |state: &Path, home: &Path, reg: &Path| {
        write_topology(state, vec![topo_entry("worker-1", cwd, sid, &s(&def))]);
        let (owned, unknown) = b2_boot_folders(home, reg, &s(&lane), &s(&def));
        let folders: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
        b2_migrate_topology_in(state, &s(&lane), &s(&def), &folders, &unknown).expect("boot step");
        entry_of(&read_entries(state), sid).clone()
    };
    let e = run(&root.join("state-a"), &home, &reg); // two copies, record (default) != lane -> held, unchanged
    assert!(unknown_kept(&e), "the copy in the registry's account folder was not seen: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&def).as_str()), "{e}");
    let home2 = root.join("home2");
    std::fs::create_dir_all(&home2).expect("home2");
    std::fs::write(home2.join(".cys"), b"not a folder\n").expect("unlistable ~/.cys");
    // ~/.cys cannot be listed: reported as unknown. ADD2 C1: the one copy is in the lane folder, so it still decides (one copy
    // only in a third folder with a folder unknown stays held: a4578_s1_c1_a_file_only_in_a_third_folder_with_an_unknown_folder_is_held)
    assert!(!b2_boot_folders(&home2, &no_reg, &s(&lane), &s(&def)).1.is_empty(), "the listing error is not reported");
    let e = run(&root.join("state-b"), &home2, &no_reg);
    assert!(!unknown_kept(&e), "one copy in the lane folder was held for an unreadable folder: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&lane).as_str()), "{e}");
    let e = run(&root.join("state-c"), &home, &no_reg); // control: readable ~/.cys, no registry -> the one copy decides
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&lane).as_str()), "control: {e}");
}

/// RED-S1-R5-1 (D; ruling R5, codex M1/M5). After the marker the witness still runs for every claude record: a record that
/// was not held is moved by a positive unique witness (a late record of an older CLI is put right), never newly held, never
/// otherwise changed. On 88e6e022 a non-held record is skipped once the marker exists (governance.rs:36503).
#[test]
fn a4578_s1_r5_after_the_marker_a_unique_witness_moves_a_record_and_nothing_is_newly_held() {
    use crate::governance::b2_migrate_topology;
    let root = scratch("r5marker");
    let (def, lane, state) = (root.join("default"), root.join("lane"), root.join("state"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s2, s5, s6) = ("a4578r51-0000-4000-8000-000000000002", "a4578r51-0000-4000-8000-000000000005",
                        "a4578r51-0000-4000-8000-000000000006");
    let (c2, c5, c6) = ("/Users/x/w/r5-2", "/Users/x/w/r5-5", "/Users/x/w/r5-6");
    plant(&lane, &cys::claude_project_component(c2), &format!("{s2}.jsonl")); // worker-2: one copy, in the lane
    plant(&def, &cys::claude_project_component(c6), &format!("{s6}.jsonl"));  // worker-6: two copies
    plant(&lane, &cys::claude_project_component(c6), &format!("{s6}.jsonl"));
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned()); // worker-5: no file
    write_topology(&state, vec![topo_entry("worker-2", c2, s2, &d), topo_entry("worker-5", c5, s5, &d),
                                topo_entry("worker-6", c6, s6, &d)]);
    std::fs::write(state.join("a4578-b2.done"), "{\"a4578_b2\": 1}\n").expect("the marker of an earlier boot");
    b2_migrate_topology(&state, &l, &[def.as_path(), lane.as_path()]).expect("a later boot");
    let entries = read_entries(&state);
    let w2 = entry_of(&entries, s2);
    assert_eq!(w2["claude_config_dir"].as_str(), Some(l.as_str()), "a later boot did not follow the unique witness: {w2}");
    let vals: Vec<&serde_json::Value> = w2.as_object().map(|m| m.values().collect()).unwrap_or_default();
    assert!(vals.iter().any(|v| v.as_str() == Some("b2-transcript")), "provenance: {w2}");
    assert!(vals.iter().any(|v| v.as_str() == Some(d.as_str())), "the old value: {w2}");
    for sid in [s5, s6] {
        let e = entry_of(&entries, sid);
        assert!(!unknown_kept(e), "a later boot added a hold: {e}");
        assert_eq!(e["claude_config_dir"].as_str(), Some(d.as_str()), "changed without a unique witness: {e}");
    }
}

/// RED-S1-R5-2 (N; ruling R5, codex M1). A claude record with a session id and NO folder is decided as if its folder were
/// the daemon default. On 88e6e022 it is skipped (governance.rs:36502) and bypasses the witness.
#[test]
fn a4578_s1_r5_a_record_with_a_session_and_no_folder_is_decided_on_the_daemon_default() {
    use crate::governance::b2_migrate_topology_in;
    let root = scratch("r5nofolder");
    let (def, lane, state) = (root.join("default"), root.join("lane"), root.join("state"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s1, s5) = ("a4578r52-0000-4000-8000-000000000001", "a4578r52-0000-4000-8000-000000000005");
    let (c1, c5) = ("/Users/x/w/r5n-1", "/Users/x/w/r5n-5");
    plant(&lane, &cys::claude_project_component(c1), &format!("{s1}.jsonl"));
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let no_folder = |role: &str, cwd: &str, sid: &str| {
        let mut e = topo_entry(role, cwd, sid, "");
        e.as_object_mut().expect("entry").remove("claude_config_dir");
        e
    };
    write_topology(&state, vec![no_folder("worker-1", c1, s1), no_folder("worker-5", c5, s5)]);
    b2_migrate_topology_in(&state, &l, &d, &[def.as_path(), lane.as_path()], &[]).expect("migration");
    let entries = read_entries(&state);
    let w1 = entry_of(&entries, s1);
    assert_eq!(w1["claude_config_dir"].as_str(), Some(l.as_str()), "one witness in the lane: the record follows it: {w1}");
    let w5 = entry_of(&entries, s5);
    assert!(unknown_kept(w5), "no file and the default differs from the lane: held like a record on the default: {w5}");
}

/// RED-S1-R6-1 (D; ruling R6, codex M5). The create reply says config_dir_is_launch_folder only when the call carried the
/// folder or the spec. An older CLI sends neither: the daemon records its default, which is NOT the folder that CLI typed.
/// On 88e6e022 both replies say true unconditionally (handlers.rs:6963, 7124).
#[test]
fn a4578_s1_r6_launch_folder_flag_only_when_the_call_carried_the_folder_or_the_spec() {
    let root = scratch("r6");
    let daemon = crate::state::Daemon::new(root.join("cysd.sock"));
    let create = |params: serde_json::Value| -> serde_json::Value {
        let req = cys::Request { id: json!(1), method: "surface.create".into(), params };
        let crate::handlers::Reply::Single(resp) = crate::handlers::dispatch(&daemon, req, None) else { panic!("single reply") };
        assert_eq!(resp["ok"], json!(true), "surface.create failed: {resp}");
        resp["result"].clone()
    };
    let (spec, pinned) = (root.join("spec-folder").to_string_lossy().into_owned(), root.join("pinned").to_string_lossy().into_owned());
    let old = create(json!({"cmd": "sleep 30", "idempotency_key": "a4578-r6-old"}));
    assert_ne!(old["config_dir_is_launch_folder"], json!(true), "a fallback to the daemon default was called the launch folder: {old}");
    let again = create(json!({"cmd": "sleep 30", "idempotency_key": "a4578-r6-old"}));
    assert_eq!(again["idempotent_reuse"], json!(true), "fixture: the retry reuses: {again}");
    assert_ne!(again["config_dir_is_launch_folder"], json!(true), "the reuse reply: {again}");
    let with_spec = create(json!({"cmd": "sleep 30", "claude_config_dir_spec": spec}));
    assert_eq!(with_spec["config_dir_is_launch_folder"], json!(true), "control: the spec was carried: {with_spec}");
    assert_eq!(with_spec["claude_config_dir"].as_str(), Some(spec.as_str()), "{with_spec}");
    let with_pin = create(json!({"cmd": "sleep 30", "claude_config_dir": pinned}));
    assert_eq!(with_pin["config_dir_is_launch_folder"], json!(true), "control: the folder was carried: {with_pin}");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-R7-1 (D; ruling R7, codex m1). The marker file holds the list of decisions: role, session id, old folder, new
/// folder, decision - one row per Claude record decided (follow, hold, fresh, keep); the `a4578_b2` key stays; a
/// rerun keeps the list. 88e6e022 writes `{"a4578_b2": 1}` only (governance.rs:36540).
#[test]
fn a4578_s1_r7_marker_lists_role_session_old_new_and_decision() {
    use crate::governance::b2_migrate_topology;
    let root = scratch("r7");
    let (def, lane, state) = (root.join("default"), root.join("lane"), root.join("state"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (s1, s5, s6) = ("a4578a71-0000-4000-8000-000000000001", "a4578a71-0000-4000-8000-000000000005", "a4578a71-0000-4000-8000-000000000006");
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    plant(&lane, &cys::claude_project_component("/Users/x/w/c1"), &format!("{s1}.jsonl"));
    write_topology(&state, vec![
        topo_entry("worker-1", "/Users/x/w/c1", s1, &d), // follow -> lane
        topo_entry("worker-5", "/Users/x/w/c5", s5, &d), // hold
        topo_entry("worker-6", "/Users/x/w/c6", s6, &l), // fresh on the lane
        topo_entry("worker-3", "/Users/x/w/c3", "", &d), // no session id (H3)
    ]);
    let folders = [def.as_path(), lane.as_path()];
    b2_migrate_topology(&state, &l, &folders).expect("migration");
    let read = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(state.join("a4578-b2.done")).expect("marker")).expect("marker parses")
    };
    let marker = read();
    assert_eq!(marker["a4578_b2"], json!(1), "the done key stays: {marker}");
    let rows = marker["decisions"].as_array().cloned().unwrap_or_else(|| panic!("the marker holds no list: {marker}"));
    let row = |role: &str| rows.iter().find(|r| r["role"] == json!(role)).cloned().unwrap_or_else(|| panic!("no row for {role}: {rows:?}"));
    let got = |r: serde_json::Value| (r["old_folder"].as_str().map(String::from), r["new_folder"].as_str().map(String::from), r["decision"].as_str().map(String::from));
    let s = |x: &str| Some(x.to_string());
    assert_eq!(got(row("worker-1")), (s(&d), s(&l), s("follow")));
    assert_eq!(row("worker-1")["session_id"], json!(s1));
    assert_eq!(got(row("worker-5")), (s(&d), s(&d), s("hold")));
    assert_eq!(got(row("worker-6")), (s(&l), s(&l), s("fresh")));
    assert_eq!(got(row("worker-3")), (s(&d), s(&d), s("keep")));
    for r in &rows {
        let mut keys: Vec<&str> = r.as_object().map(|m| m.keys().map(String::as_str).collect()).unwrap_or_default();
        keys.sort_unstable();
        assert_eq!(keys, ["decision", "new_folder", "old_folder", "role", "session_id"], "{r}");
    }
    b2_migrate_topology(&state, &l, &folders).expect("rerun");
    assert_eq!(read()["decisions"], marker["decisions"], "a rerun changed the list");
}

/// RED-S1-R10-3 (D; G1). surface.list (what node-recover reads, C:3788) shows the pane's injected folder; null when none.
#[test]
fn a4578_s1_r10_surface_list_shows_the_injected_folder() {
    let daemon = crate::state::Daemon::new(scratch("r10").join("cysd.sock"));
    let lane = "/Users/x/.cys/claude-default-dept-7";
    let s = daemon.create_surface_with_env(None, Some("sleep 30".into()), None, Some("worker-r10".into()), 24, 80,
        &[("CLAUDE_CONFIG_DIR".to_string(), lane.to_string())], None).expect("create");
    let bare = daemon.create_surface_with_env(None, Some("sleep 30".into()), None, None, 24, 80, &[], None).expect("create bare");
    let req = cys::Request { id: json!(1), method: "surface.list".into(), params: json!({}) };
    let crate::handlers::Reply::Single(r) = crate::handlers::dispatch(&daemon, req, None) else { panic!("single reply") };
    let row = |sid: u64| r["result"]["surfaces"].as_array().and_then(|a| a.iter().find(|x| x["surface_id"].as_u64() == Some(sid)).cloned())
        .unwrap_or_else(|| panic!("no row for {sid}: {r}"));
    assert_eq!(row(s.id)["injected_config_dir"].as_str(), Some(lane), "surface.list hides the injected folder");
    assert!(row(bare.id).get("injected_config_dir").is_some_and(|v| v.is_null()), "the key is present (null) when none was injected");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-R12-1 (D; ruling R12, codex M7, head H6). The wait is checked at the ONE shared hand-off (deliver_head_locked: the tick
/// G:14361 and queue.deliver G:13931 pass through it, pin G:28124), so a forced hand-off waits too, and the wait ends at 180 s.
#[test]
fn a4578_s1_r12_first_answer_wait_holds_at_the_shared_handoff_for_at_most_180s() {
    use crate::governance::{deliver_head_locked, BLOCKED_FIRST_ANSWER};
    use std::sync::atomic::Ordering;
    crate::delivery::tests::isolate_state_dir_for_thread("a4578-r12");
    let daemon = crate::state::Daemon::new(scratch("r12").join("cysd.sock"));
    let s = daemon.create_surface(None, Some("exec sleep 30".into()), None, None, 24, 80).expect("create surface");
    daemon.surfaces.lock().unwrap().insert(s.id, s.clone()); // as force_deliver_rig (G:27893)
    crate::state::test_panes_settled(&daemon); // the panes print nothing more; "exec": bash 3.2 (login shell of GitHub's Mac) starts sleep as its child, zsh turns into it
    s.pending_queue.lock().unwrap().push_back(daemon.next_queue_entry("r12 held".into(), None, "test"));
    let now = crate::state::now_epoch() as u64;
    s.await_first_answer.store(now - 179, Ordering::Relaxed);
    let mut why = None;
    assert!(deliver_head_locked(&daemon, &s, true, false, None, None, None, None, Some(&mut why)).is_none(),
            "a forced hand-off delivered to a seat still waiting for its first answer");
    assert_eq!(why, Some(BLOCKED_FIRST_ANSWER), "the hand-off names the wait");
    assert_eq!(s.pending_queue.lock().unwrap().len(), 1, "the held entry stays queued");
    s.await_first_answer.store(now - 181, Ordering::Relaxed);
    assert!(deliver_head_locked(&daemon, &s, true, false, None, None, None, None, None).is_some(), "the wait outlived 180 s (H6)");
}

// ═════════════════════════════ S1 fix C (W 693, 12-16): head ruling ADD2 C1 + C2 ═════════════════════════════
// round/tickets-0156/HEAD-RULING-A4578-S1-R1-ADD2-684.md. The head ran B's rule on the 57 real records: 0 held, but ONE
// unreadable folder or a torn depts.json would hold the 27 whose file is in their lane folder at once (a fleet stop).

/// Three Claude records on the default folder, their files in the lane folder (the 27-record shape).
fn c1_records(lane: &Path, tag: &str) -> Vec<(String, String, String)> {
    let recs: Vec<(String, String, String)> = (1..=3)
        .map(|i| (format!("worker-{i}"), format!("/Users/x/w/{tag}-{i}"), format!("a4578{tag}-0000-4000-8000-00000000000{i}")))
        .collect();
    for (_, cwd, sid) in &recs {
        plant(lane, &cys::claude_project_component(cwd), &format!("{sid}.jsonl"));
    }
    recs
}

/// RED-S1-C1-a (D; ADD2 C1). Three records off the lane folder with their file in the lane folder, and ONE folder whose
/// transcript path cannot be read (its `projects` is a file: the lookup errors, so the folder is unknown): none is held,
/// all three follow the lane folder. B holds all three (b2_decide wanted "none unknown" for every Follow).
#[test]
fn a4578_s1_c1_an_unreadable_folder_holds_no_record_whose_file_is_in_the_lane_folder() {
    use crate::governance::{b2_boot_with, b2_held_seats};
    let root = scratch("c1a");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane, bad) = (root.join("default"), root.join("lane"), root.join("claude-bad"));
    for f in [&def, &lane, &bad] {
        std::fs::create_dir_all(f).expect("folder");
    }
    std::fs::write(bad.join("projects"), b"not a folder\n").expect("an unreadable transcript path");
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let recs = c1_records(&lane, "c1a");
    write_topology(&state, recs.iter().map(|(r, c, s)| topo_entry(r, c, s, &d)).collect());
    let daemon = crate::state::Daemon::new(sock.clone());
    b2_boot_with(&daemon, &l, &[def.as_path(), lane.as_path(), bad.as_path()], &[]);
    assert!(b2_held_seats(&daemon).is_empty(), "an unreadable folder held seats: {:?}", b2_held_seats(&daemon));
    let entries = read_entries(&state);
    for (role, _, sid) in &recs {
        let e = entry_of(&entries, sid);
        assert!(!unknown_kept(e), "{role} held: {e}");
        assert_eq!(e["claude_config_dir"].as_str(), Some(l.as_str()), "{role} did not follow its file to the lane folder: {e}");
    }
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-C1-b (D; ADD2 C1). The same with a torn depts.json at that boot (a listing error = unknown for every decision):
/// none is held, all three follow the lane folder. B holds all three.
#[test]
fn a4578_s1_c1_a_torn_registry_holds_no_record_whose_file_is_in_the_lane_folder() {
    use crate::governance::{b2_boot_folders, b2_boot_with, b2_held_seats};
    let root = scratch("c1b");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (home, def, lane) = (root.join("home"), root.join("default"), root.join("lane"));
    for f in [&home.join(".cys"), &def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let reg = root.join("depts.json");
    std::fs::write(&reg, "{\"depts\": {\"dept-9\": {\"account_dir\": ").expect("torn registry");
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let recs = c1_records(&lane, "c1b");
    write_topology(&state, recs.iter().map(|(r, c, s)| topo_entry(r, c, s, &d)).collect());
    let (owned, unknown) = b2_boot_folders(&home, &reg, &l, &d);
    assert!(!unknown.is_empty(), "fixture: the torn registry is a listing error: {unknown:?}");
    let folders: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let daemon = crate::state::Daemon::new(sock.clone());
    b2_boot_with(&daemon, &l, &folders, &unknown);
    assert!(b2_held_seats(&daemon).is_empty(), "a torn registry held seats: {:?}", b2_held_seats(&daemon));
    let entries = read_entries(&state);
    for (role, _, sid) in &recs {
        let e = entry_of(&entries, sid);
        assert!(!unknown_kept(e), "{role} held: {e}");
        assert_eq!(e["claude_config_dir"].as_str(), Some(l.as_str()), "{role} did not follow its file to the lane folder: {e}");
    }
    crate::state::test_stop_daemon(&daemon);
}

/// RED-S1-C1-c (N; ADD2 C1 keeps it). The one file only in a THIRD folder (neither the record's own nor the lane folder)
/// while another folder is unknown: held, unchanged. Control: the same with every folder read follows the third folder.
#[test]
fn a4578_s1_c1_a_file_only_in_a_third_folder_with_an_unknown_folder_is_held() {
    use crate::governance::b2_migrate_topology_in;
    let root = scratch("c1c");
    let (def, lane) = (root.join("default"), root.join("lane"));
    let (third, bad) = (root.join("claude-third"), root.join("claude-bad"));
    for f in [&def, &lane, &third, &bad] {
        std::fs::create_dir_all(f).expect("folder");
    }
    std::fs::write(bad.join("projects"), b"not a folder\n").expect("an unreadable transcript path");
    let (d, l, t) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned(), third.to_string_lossy().into_owned());
    let (cwd, sid) = ("/Users/x/w/c1c", "a4578c1c-0000-4000-8000-000000000001");
    plant(&third, &cys::claude_project_component(cwd), &format!("{sid}.jsonl"));
    let run = |state: &Path, folders: &[&Path]| {
        write_topology(state, vec![topo_entry("worker-3", cwd, sid, &d)]);
        b2_migrate_topology_in(state, &l, &d, folders, &[]).expect("boot step");
        entry_of(&read_entries(state), sid).clone()
    };
    let e = run(&root.join("state-a"), &[def.as_path(), lane.as_path(), third.as_path(), bad.as_path()]);
    assert!(unknown_kept(&e), "one file only in a third folder decided while a folder was unknown: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(d.as_str()), "{e}");
    let e = run(&root.join("state-b"), &[def.as_path(), lane.as_path(), third.as_path()]); // control: every folder read
    assert_eq!(e["claude_config_dir"].as_str(), Some(t.as_str()), "control: {e}");
}

/// RED-S1-C2-1 (D; ADD2 C2). A failed migration with no held role says "No seat is held", never "these Claude seats are
/// held: ."; the unreadable topology.json that was set aside is named. B writes "held: ." with no name.
/// D3 (head S1-R2 final, codex B1): on the real constructor path a malformed JSON text is set aside by Daemon::new's
/// tombstone reader as topology.json.corrupt-<ts> (C's boot step then found no file and said nothing); the boot step gives
/// the one notice and names that file, whose bytes are kept.
#[test]
fn a4578_s1_c2_a_failed_step_with_no_held_role_says_so_and_names_the_set_aside_file() {
    use crate::governance::{b2_boot_with, b2_held_seats};
    let root = scratch("c2");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane, &state] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let torn = "{\"schema_version\": 1, \"entries\": [";
    std::fs::write(state.join("topology.json"), torn).expect("torn topology");
    let l = lane.to_string_lossy().into_owned();
    let daemon = crate::state::Daemon::new(sock.clone());
    let before = daemon.feed_items.lock().unwrap().len();
    b2_boot_with(&daemon, &l, &[def.as_path(), lane.as_path()], &[]);
    assert!(b2_held_seats(&daemon).is_empty(), "fixture: nothing to hold");
    let alerts: Vec<String> = daemon.feed_items.lock().unwrap()[before..].iter().filter(|i| i.kind == "warn").map(|i| i.body.clone()).collect();
    assert_eq!(alerts.len(), 1, "one notice: {alerts:?}");
    let aside: Vec<String> = std::fs::read_dir(&state).expect("state").flatten()
        .filter_map(|d| d.file_name().to_str().map(String::from))
        .filter(|n| n.starts_with("topology.json.corrupt-") || n.starts_with("topology.json.unreadable-")).collect();
    assert!(aside.len() == 1 && aside[0].starts_with("topology.json.corrupt-"), "Daemon::new sets it aside, once: {aside:?}");
    assert_eq!(std::fs::read_to_string(state.join(&aside[0])).expect("aside"), torn, "its bytes changed");
    assert!(alerts[0].contains("No seat is held") && alerts[0].contains(aside[0].as_str()), "{}", alerts[0]);
    assert!(!alerts[0].contains("held: ."), "an empty list of held seats: {}", alerts[0]);
    crate::state::test_stop_daemon(&daemon);
}

// ═════════════════════════════ S1 fix D (W 693, 12-16): review round 2 ═════════════════════════════

/// RED-S1-D1-1 (D; gemini round 2 MAJOR, head finding H5 "the role is held only if no decided record of it is left"). One role
/// with a held Claude record (default folder, no conversation file anywhere) and a decided codex record: the role is NOT held,
/// so the codex seat is not refused (surface.create asks b2_held_refusal by role). C counts only Claude records as decided and
/// holds the role. Control: the same role without the codex record is held.
#[test]
fn a4578_s1_d1_a_role_with_a_decided_codex_record_is_not_held_for_a_held_claude_record() {
    use crate::governance::{b2_boot_with, b2_held_refusal, b2_held_seats};
    let root = scratch("d1");
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    let (sc, sx) = ("a4578d11-0000-4000-8000-000000000001", "a4578d11-0000-4000-8000-000000000002");
    let held_claude = topo_entry("worker-1", "/Users/x/w/d1", sc, &d); // no file anywhere, record != lane -> held
    let mut codex = topo_entry("worker-1", "/Users/x/w/d1x", sx, &d);
    codex["agent"] = json!("codex");
    codex["agent_bin"] = json!("codex");
    let folders = [def.as_path(), lane.as_path()];
    let boot = |tag: &str, entries: Vec<serde_json::Value>| {
        let sock = root.join(tag).join("cysd.sock");
        write_topology(&crate::state::state_dir(&sock), entries);
        let daemon = crate::state::Daemon::new(sock);
        b2_boot_with(&daemon, &l, &folders, &[]);
        daemon
    };
    let daemon = boot("a", vec![held_claude.clone(), codex]);
    assert!(unknown_kept(entry_of(&read_entries(&crate::state::state_dir(&daemon.socket_path)), sc)), "fixture: the Claude record is held");
    assert!(b2_held_seats(&daemon).is_empty(), "a role with a decided codex record is held: {:?}", b2_held_seats(&daemon));
    assert_eq!(b2_held_refusal(&daemon, "worker-1"), None, "the decided codex seat would be refused");
    crate::state::test_stop_daemon(&daemon);
    let daemon = boot("b", vec![held_claude]); // control: no decided record left -> held
    assert!(b2_held_refusal(&daemon, "worker-1").is_some(), "control: the role with only a held record is not held");
    crate::state::test_stop_daemon(&daemon);
}

/// D6 (head S1-R2 final; codex M2, part). `resolve_hold: true` opens a hold only with a nonblank claude_config_dir: without a
/// folder, or with a blank one, the create is refused with held_login_folder and the hold stays. C resolved on the flag alone
/// (handlers.rs surface.create). Both refusals come before any PTY: this test starts no process (the resolved start is
/// pinned by a4578_s1_r1_create_of_a_held_role_is_refused_unless_the_call_resolves_the_hold).
#[test]
fn a4578_s1_d6_resolve_hold_without_a_nonblank_folder_is_refused_and_the_hold_stays() {
    use crate::governance::{b2_boot_with, b2_held_seats};
    let root = scratch("d6");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let (def, lane) = (root.join("default"), root.join("lane"));
    for f in [&def, &lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (d, l) = (def.to_string_lossy().into_owned(), lane.to_string_lossy().into_owned());
    write_topology(&state, vec![topo_entry("worker-5", "/Users/x/w/c5", "a4578d06-0000-4000-8000-000000000005", &d)]);
    let daemon = crate::state::Daemon::new(sock.clone());
    b2_boot_with(&daemon, &l, &[def.as_path(), lane.as_path()], &[]);
    assert_eq!(b2_held_seats(&daemon).len(), 1, "fixture: worker-5 is held");
    for params in [
        json!({"cmd": "sleep 30", "role": "worker-5", "resolve_hold": true}),
        json!({"cmd": "sleep 30", "role": "worker-5", "resolve_hold": true, "claude_config_dir": "  "}),
    ] {
        let req = cys::Request { id: json!(1), method: "surface.create".into(), params: params.clone() };
        let r = match crate::handlers::dispatch(&daemon, req, None) {
            crate::handlers::Reply::Single(v) => v,
            _ => panic!("surface.create answers one reply"),
        };
        assert_eq!(r["error"]["code"], json!("held_login_folder"), "resolved without a folder: {params} -> {r}");
        assert!(daemon.roles.lock().unwrap().get("worker-5").is_none(), "a seat was made: {params}");
    }
    assert_eq!(b2_held_seats(&daemon).len(), 1, "the hold was used up by a refused resolve");
    crate::state::test_stop_daemon(&daemon);
}

/// B2 second half (head S1-R2 final + S0-P2 ruling: YES when the record is in no backup). A held record whose role has a live
/// entry is carried by persist_topology while topology.json.pre-a4578 does not exist (a failed first boot step: its backup write
/// failed and the file it held from is the only copy); with the backup it is not (the backup keeps it, as ruled). A held record
/// of a role with no live entry is carried either way. Also check the saved file with a live role in an isolated daemon.
#[test]
pub(crate) fn a4578_s1_b2_a_held_record_of_a_live_role_is_carried_while_no_backup_exists() {
    use crate::governance::b2_carried;
    let mut h1 = topo_entry("worker-1", "/Users/x/w/c1", "a4578b2c-0000-4000-8000-000000000001", "/Users/x/.cys/claude");
    h1["unknown_kept"] = json!(true);
    let mut h5 = topo_entry("worker-5", "/Users/x/w/c5", "a4578b2c-0000-4000-8000-000000000005", "/Users/x/.cys/claude");
    h5["unknown_kept"] = json!(true);
    let live = vec![json!({"role": "worker-1", "agent": "codex", "agent_bin": "codex", "cwd": "/Users/x/w/c1"})];
    let sids = |v: Vec<serde_json::Value>| v.iter().filter_map(|e| e["session_id"].as_str().map(String::from)).collect::<Vec<_>>();
    let held = [h1.clone(), h5.clone()];
    assert_eq!(sids(b2_carried(&held, &live, false)), sids(vec![h1, h5.clone()]), "no backup: both held records carried");
    assert_eq!(sids(b2_carried(&held, &live, true)), sids(vec![h5]), "with the backup: only the role with no live entry");
    let src = include_str!("governance.rs");
    let body = |signature: &str| {
        let (_, rest) = src.split_once(signature).expect(signature);
        rest.split_once("\n}\n").expect("function end").0
    };
    assert!(body("pub fn persist_topology(").contains("try_persist_topology(daemon)"));
    assert!(body("pub(crate) fn try_persist_topology(").contains("save_topology_snapshot(daemon,"));
    let snapshot = body("pub(crate) fn save_topology_snapshot");
    assert!(snapshot.contains("b2_carried(") && snapshot.contains("dir.join(B2_BACKUP).exists()"));

    let root = scratch("held-backup");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let daemon = crate::state::Daemon::new(sock);
    let _seat = daemon.create_surface(None, Some("sleep 30".into()), None, Some("worker-1".into()), 24, 80).unwrap();
    daemon.b2_held.lock().unwrap().entries = held.to_vec();
    crate::governance::persist_topology(&daemon);
    let first = read_entries(&state);
    assert_eq!(first.iter().filter(|e| e["role"] == "worker-1").count(), 2);
    assert_eq!(sids(first), sids(held.to_vec()));
    let path = state.join("topology.json");
    std::fs::copy(&path, state.join("topology.json.pre-a4578")).unwrap();
    crate::governance::persist_topology(&daemon);
    let second = read_entries(&state);
    assert_eq!(second.iter().filter(|e| e["role"] == "worker-1").count(), 1);
    assert_eq!(sids(second), sids(vec![held[1].clone()]));
    crate::state::test_stop_daemon(&daemon);
}

// ───────────────────────────── where the claude program is (the renewal of the living rules asks) ─────────────────────────────

/// E2: the finder takes the seat's agent_bin only when it is a full path to a file, then PATH, then the known folders; on
/// Windows the names are claude.exe and claude.cmd. Not found = None.
#[test]
fn a4578_s0_e2_claude_is_found_by_full_path_then_path_then_known_folders() {
    use cys::profile_gate::find_claude_in;
    let root = scratch("e2-find");
    let (in_path, known, full) = (root.join("p"), root.join("k"), root.join("f"));
    for d in [&in_path, &known, &full] {
        std::fs::create_dir_all(d).expect("dir");
    }
    std::fs::write(full.join("claude"), "x").expect("full");
    std::fs::write(known.join("claude"), "x").expect("known");
    std::fs::write(known.join("claude.cmd"), "x").expect("known cmd");
    let path_var = std::env::join_paths([&in_path]).expect("PATH");
    let full_bin = full.join("claude").to_string_lossy().into_owned();
    let k = [known.clone()];
    let pv = Some(path_var.as_os_str());
    assert_eq!(find_claude_in(Some(full_bin.as_str()), pv, &k, false), Some(full.join("claude")), "a full agent_bin wins");
    assert_eq!(find_claude_in(Some("claude"), pv, &k, false), Some(known.join("claude")), "a bare name is not a path");
    std::fs::write(in_path.join("claude"), "x").expect("path");
    assert_eq!(find_claude_in(None, pv, &k, false), Some(in_path.join("claude")), "PATH before the known folders");
    assert_eq!(find_claude_in(None, None, &k, true), Some(known.join("claude.cmd")), "Windows: claude.cmd in a known folder");
    assert_eq!(find_claude_in(None, None, &[root.join("none")], false), None, "not found");
}

// ──────────────── A5 P2: lane service and handoff (A5-RED-LIST-695.md rows 6-13 and 16; head ruling 4 points 2-3) ────────────────

/// The text of the `<string>` right after `<key>{key}</key>`, or None.
#[cfg(target_os = "macos")]
fn plist_string_after<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("<key>{key}</key>");
    let rest = plist[plist.find(&k)? + k.len()..].trim_start().strip_prefix("<string>")?;
    Some(&rest[..rest.find("</string>")?])
}

/// The body of main.rs's column-0 function whose signature is `sig`, to its column-0 closing brace, `//` lines removed.
fn main_rs_fn_body(sig: &str) -> String {
    let src = include_str!("main.rs");
    let i = src.find(sig).expect(sig);
    let rest = &src[i + 1..];
    let end = rest.find("\n}\n").expect("end of the function") + 2;
    rest[..end].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

/// responsibility_get_pid_responsible_for_pid through dlsym (a private libSystem call: a missing symbol fails only the
/// caller, never the link of this test target). None when the symbol is not there.
#[cfg(target_os = "macos")]
fn responsible_pid(pid: u32) -> Option<u32> {
    let name = std::ffi::CString::new("responsibility_get_pid_responsible_for_pid").unwrap();
    let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if f.is_null() {
        return None;
    }
    let f: extern "C" fn(libc::pid_t) -> libc::pid_t = unsafe { std::mem::transmute(f) };
    Some(f(pid as libc::pid_t) as u32)
}

/// A socket that answers every JSON line with `ok` (and `{"pid","cwd"}` of this process) - bound at once, or once `wait_for`
/// exists (the fake launchctl's kickstart creates it, as launchd would start the job). Stops on drop. `answered` = the methods it
/// answered, in order (INT3 R5: a row waits for one of them instead of a fixed pause).
#[cfg(unix)]
pub(crate) struct A5Answer {
    pub(crate) sock: PathBuf,
    pub(crate) stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) server: Option<std::thread::JoinHandle<()>>,
    pub(crate) answered: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

#[cfg(unix)]
impl A5Answer {
    pub(crate) fn start(sock: &Path, wait_for: Option<PathBuf>) -> Self {
        use std::io::{BufRead, BufReader, Write};
        use std::sync::atomic::Ordering;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s, halt) = (sock.to_path_buf(), stop.clone());
        let answered = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let said = answered.clone();
        let server = std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            while wait_for.as_ref().is_some_and(|w| !w.exists()) {
                if halt.load(Ordering::SeqCst) || t0.elapsed() > Duration::from_secs(90) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = std::fs::remove_file(&s);
            let Ok(listener) = std::os::unix::net::UnixListener::bind(&s) else { return };
            for stream in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { break };
                let mut line = String::new();
                if BufReader::new(&mut stream).read_line(&mut line).is_err() || line.trim().is_empty() {
                    continue;
                }
                let req: serde_json::Value = serde_json::from_str(line.trim()).unwrap_or(serde_json::Value::Null);
                let _ = writeln!(stream, "{}", json!({"id": req["id"], "ok": true, "result": {"pong": true}}));
                said.lock().unwrap().push(req["method"].as_str().unwrap_or("").to_string());
            }
        });
        Self { sock: sock.to_path_buf(), stop, server: Some(server), answered }
    }
}

#[cfg(unix)]
impl Drop for A5Answer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        // knock until the thread has ended: it may bind its socket only after the first knock (head 712, TO-719-CR4A)
        if let Some(s) = self.server.take() {
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while !s.is_finished() && std::time::Instant::now() < until { // wallclock: guard 10 s only ends a wait for a thread that never ends; the assert below says so
                let _ = std::os::unix::net::UnixStream::connect(&self.sock);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(s.is_finished() || std::thread::panicking(), "the fake lane did not stop within 10 s of its drop");
        }
        let _ = std::fs::remove_file(&self.sock);
    }
}

/// A scratch lane under a short /tmp root (a unix socket path stays under 104 bytes):
/// - `h/Applications/cys.app/Contents/MacOS/cysd` = a copy of this test binary: an installed cysd (the P1 M2 rule; ruling 5
///   N3: the lane service uses the registered installation's path), named by the base plist `h/Library/LaunchAgents/
///   com.cysjavis.cysd.plist` as the app writes it;
/// - `bin/launchctl` = a fake that marks each call: `print` answers A5_PRINT (default "state = not running": loaded, no
///   pid), or `pid = <its caller>` with A5_PRINT_SELF=1, or "Could not find service" with exit A5_RC_PRINT (113 = not
///   loaded); `bootstrap` exits A5_RC_BOOT; `kickstart` exits A5_RC_KICK and on 0 lets the in-test lane job serve, but only
///   when its target is the lane's own `gui/<uid>/com.cysjavis.cysd.dept-9` (a kick of another label starts nothing);
///   after a `bootstrap` call, `print` answers A5_PRINT_AFTER_BOOT when it is set (another start loaded the label meanwhile);
///   with A5_HANG_PRINT=1 `print` never answers (a slow computer right after login);
///   with A5_HANG_PRINT_ONCE=1 only the first `print` never answers, the gui domain then answers 0 (P2-FINAL R7);
/// - `h/` = HOME with `.cys/depts.json` listing lane dept-9 (socket, pack, login folder).
/// The gate runs in a child (`a4578_a5_lane_gate_child`); no real launchctl and no real cysd run. Removed on drop.
#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // most rows are macOS rows
pub(crate) struct A5Lane {
    pub(crate) root: PathBuf,
    pub(crate) exe: PathBuf,
    pub(crate) bin: PathBuf,
    pub(crate) home: PathBuf,
    pub(crate) marks: PathBuf,
    pub(crate) sock: PathBuf,
    pub(crate) acct: PathBuf,
    pub(crate) job: Option<A5Answer>,
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl A5Lane {
    pub(crate) fn new(tag: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let root = PathBuf::from(format!("/tmp/.a5l-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (bin, home, marks) = (root.join("bin"), root.join("h"), root.join("marks"));
        let mac = home.join("Applications/cys.app/Contents/MacOS");
        for d in [&bin, &home, &mac] {
            std::fs::create_dir_all(d).expect("scratch dir");
        }
        let exe = mac.join("cysd");
        std::fs::copy(std::env::current_exe().expect("test binary"), &exe).expect("copy the test binary");
        let (serve, booted) = (root.join("serve-now"), root.join("booted"));
        let launchctl = format!(
            "#!/bin/sh\necho \"launchctl $*\" >> '{m}'\ncase \"$1\" in\n  print)\n    \
             if [ -n \"${{A5_HANG_PRINT:-}}\" ]; then exec /bin/sleep 30; fi\n    \
             if [ -n \"${{A5_HANG_PRINT_ONCE:-}}\" ]; then if [ ! -f '{h}' ]; then : > '{h}'; exec /bin/sleep 30; fi; \
             case \"$2\" in gui/*/*) ;; *) exit 0 ;; esac; fi\n    \
             if [ -n \"${{A5_PRINT_AFTER_BOOT:-}}\" ] && [ -f '{b}' ]; then printf '%s\\n' \"$A5_PRINT_AFTER_BOOT\"; exit 0; fi\n    \
             if [ \"${{A5_RC_PRINT:-0}}\" != 0 ]; then echo 'Could not find service' >&2; exit \"$A5_RC_PRINT\"; fi\n    \
             if [ -n \"${{A5_PRINT_SELF:-}}\" ]; then printf 'state = running\\n\\tpid = %s\\n' \"$PPID\"; \
             else printf '%s\\n' \"${{A5_PRINT:-state = not running}}\"; fi\n    exit 0 ;;\n  \
             bootstrap) : > '{b}'; exit \"${{A5_RC_BOOT:-0}}\" ;;\n  \
             kickstart) rc=\"${{A5_RC_KICK:-0}}\"; [ \"$rc\" = 0 ] && [ \"$2\" = '{k}' ] && : > '{s}'; exit \"$rc\" ;;\n  \
             bootout) exit 0 ;;\nesac\nexit 5\n",
            m = marks.display(),
            k = format!("gui/{}/com.cysjavis.cysd.dept-9", unsafe { libc::getuid() }),
            s = serve.display(),
            b = booted.display(),
            h = root.join("hung-once").display()
        );
        std::fs::write(bin.join("launchctl"), launchctl).expect("write the fake launchctl");
        std::fs::set_permissions(bin.join("launchctl"), std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let agents = home.join("Library/LaunchAgents");
        std::fs::create_dir_all(&agents).unwrap();
        let base_plist = format!(
            "<plist><dict><key>Label</key><string>com.cysjavis.cysd</string><key>ProgramArguments</key><array>\
             <string>{}</string></array></dict></plist>\n",
            exe.display()
        );
        std::fs::write(agents.join("com.cysjavis.cysd.plist"), base_plist).unwrap();
        let sock = home.join(".local/state/cys-dept-dept-9/cys.sock");
        let (acct, pack) = (home.join(".cys/claude-dept-9"), home.join(".cys/pack-dept-dept-9"));
        for d in [sock.parent().unwrap(), acct.as_path(), pack.as_path()] {
            std::fs::create_dir_all(d).unwrap();
        }
        let reg = json!({"depts": {"dept-9": {"socket": sock, "pack_dir": pack, "account_dir": acct}}});
        std::fs::write(home.join(".cys/depts.json"), serde_json::to_vec_pretty(&reg).unwrap()).unwrap();
        let job = Some(A5Answer::start(&sock, Some(serve)));
        Self { root, exe, bin, home, marks, sock, acct, job }
    }

    pub(crate) fn marks(&self) -> Vec<String> {
        std::fs::read_to_string(&self.marks).unwrap_or_default().lines().map(str::to_string).collect()
    }

    pub(crate) fn count(&self, prefix: &str) -> usize {
        self.marks().iter().filter(|m| m.starts_with(prefix)).count()
    }

    pub(crate) fn clear_marks(&self) {
        let _ = std::fs::remove_file(&self.marks);
    }

    /// Runs the gate for `sock` in a child (only PATH with the fakes first, HOME, TMPDIR, the registry, B(N) = 12 s, cwd =
    /// the scratch root) and returns its `A5GATE` outcome.
    pub(crate) fn run(&self, sock: &Path, envs: &[(&str, &str)]) -> serde_json::Value {
        self.run_with(&self.exe, sock, envs)
    }

    /// `run` from another copy of the test binary (the rig, whose bundle cysd is a wrapper).
    pub(crate) fn run_with(&self, exe: &Path, sock: &Path, envs: &[(&str, &str)]) -> serde_json::Value {
        let args = ["a4578_red_tests::a4578_a5_lane_gate_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"];
        // A5_ORPHAN=1 (R2 rows): a shell starts the child in the background and exits, so launchd (pid 1) becomes its
        // parent, as of a launchd job; the output still ends only when the child ends (it holds the pipes). /bin/sh on macOS
        // gives the children it starts XPC_SERVICE_NAME=0 (measured, p3/harness/xpc-sh-probe.out): env hands the name on
        let mut cmd = std::process::Command::new(if envs.contains(&("A5_ORPHAN", "1")) { Path::new("/bin/sh") } else { exe });
        if envs.contains(&("A5_ORPHAN", "1")) {
            cmd.args(["-c", "/usr/bin/env XPC_SERVICE_NAME=\"$XPC_SERVICE_NAME\" \"$0\" \"$@\" & exit 0"]).arg(exe);
        }
        let out = cmd
            .args(args)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("HOME", &self.home)
            .env("TMPDIR", &self.root)
            .env("CYS_SOCKET", sock)
            .env("CYS_DEPTS_JSON", self.home.join(".cys/depts.json"))
            .env("CYS_DEPT_READY_SECS", "12")
            .env("A5_LANE_CHILD", "1")
            .env("CYS_A5_TEST_RIG", "1") // P2 F1: the scratch HOME is not the account's; the rig opts in (a row may set 0)
            .envs(envs.iter().copied())
            // the child checks that it has the name it was given, before the gate
            .envs(envs.iter().filter(|(k, _)| *k == "XPC_SERVICE_NAME").map(|(_, v)| ("A5_WANT_XPC", *v)))
            .current_dir(&self.root)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("spawn the gate child");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        // libtest prints "test ... " before the child's own line, on the same line
        let line = stdout.lines().find_map(|l| l.find("A5GATE ").map(|i| l[i + "A5GATE ".len()..].to_string()));
        let line = line.unwrap_or_else(|| panic!("the gate child gave no outcome:\n{stdout}\n{stderr}"));
        serde_json::from_str(&line).expect("the outcome is JSON")
    }
}

#[cfg(unix)]
impl Drop for A5Lane {
    fn drop(&mut self) {
        self.job.take();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// `path` resolved (macOS /tmp is /private/tmp), as text.
#[cfg(unix)]
fn canon(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).display().to_string()
}

#[cfg(unix)]
fn outcome(o: &serde_json::Value) -> (Option<&str>, Option<i64>) {
    (o["kind"].as_str(), o["code"].as_i64())
}

/// The child of the A5 P2 process rows: the gate for CYS_SOCKET, as async_main calls it, then one `A5GATE {json}` line:
/// kind (listen | notice | exit), code, line, and after the gate the cwd, CYS_ACCOUNT_DIR, this pid and the pid
/// responsible for it (macOS), the gate's milliseconds and the parent pid. With A5_ORPHAN=1 it first waits up to 5 s to be
/// re-parented to launchd. Does nothing unless A5_LANE_CHILD=1.
#[cfg(unix)]
#[test]
#[ignore = "child process of the A5 P2 rows"]
fn a4578_a5_lane_gate_child() {
    if std::env::var("A5_LANE_CHILD").as_deref() != Ok("1") {
        return;
    }
    let sock = std::env::var("CYS_SOCKET").expect("CYS_SOCKET");
    if std::env::var("A5_ORPHAN").as_deref() == Ok("1") {
        for _ in 0..50 {
            if unsafe { libc::getppid() } == 1 {
                break; // re-parented to launchd
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if let Ok(want) = std::env::var("A5_WANT_XPC") {
        let have = std::env::var("XPC_SERVICE_NAME").ok();
        assert_eq!(have.as_deref(), Some(want.as_str()), "the gate child lost the XPC_SERVICE_NAME it was given");
    }
    let t0 = std::time::Instant::now();
    let (kind, code, line) = match crate::lane_start::lane_gate(Path::new(&sock)) {
        crate::lane_start::LaneGate::Listen => ("listen", 0, String::new()),
        crate::lane_start::LaneGate::ListenWithNotice(l) => ("notice", 0, l),
        crate::lane_start::LaneGate::Exit { code, line } => ("exit", code, line),
    };
    let pid = std::process::id();
    #[cfg(target_os = "macos")]
    let resp = responsible_pid(pid);
    #[cfg(not(target_os = "macos"))]
    let resp: Option<u32> = None;
    let cwd = std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default();
    let account = std::env::var("CYS_ACCOUNT_DIR").ok();
    let (ms, ppid) = (t0.elapsed().as_millis() as u64, unsafe { libc::getppid() });
    println!("A5GATE {}", json!({"kind": kind, "code": code, "line": line, "cwd": cwd, "account": account, "pid": pid, "resp": resp,
                                 "ms": ms, "ppid": ppid}));
}

/// RED-A5-P2-6 = R-A5-2 + A5 RED 4 (N, macOS; plan A5 rule 1, ruling 4 point 2). The lane plist starts the lane cysd in
/// HOME with the lane's three values (XML-escaped) and a PATH as the base plist has (B3 #6), RunAtLoad and KeepAlive false,
/// ExitTimeOut 135 (launchd waits 135 s after SIGTERM: the 120 s lane stop bound of P4 plus margin), the lane's label and
/// the installation's cysd. A lane with no login folder of its own has no CYS_ACCOUNT_DIR key (the daemon takes the
/// shipped default). K: render_lane_plist is a stub.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_r2_lane_plist_has_home_cwd_lane_env_and_exit_timeout_135() {
    use cys::launchd::{render_lane_plist, LanePlist};
    let home = Path::new("/srv/a5 home");
    let sock = Path::new("/srv/a5 home/.local/state/cys-dept-dept-7/cys.sock");
    let pack = Path::new("/srv/a5 home/.cys/pack-dept-dept-7");
    let acct = Path::new("/srv/a5 home/.cys/claude-7 & <b>");
    let daemon = Path::new("/Applications/cys.app/Contents/MacOS/cysd");
    let log = Path::new("/srv/a5 home/.local/state/cys-dept-dept-7/cysd.log");
    let lane = LanePlist { lane: "dept-7", daemon, log, home, socket: sock, pack, account: Some(acct) };
    let p = render_lane_plist(&lane);
    assert_eq!(plist_string_after(&p, "Label"), Some("com.cysjavis.cysd.dept-7"), "{p}");
    assert!(p.contains(&format!("<string>{}</string>", daemon.display())), "the installation's cysd:\n{p}");
    assert_eq!(plist_string_after(&p, "WorkingDirectory"), Some("/srv/a5 home"), "cwd = HOME:\n{p}");
    assert_eq!(plist_string_after(&p, "CYS_SOCKET"), sock.to_str(), "{p}");
    assert_eq!(plist_string_after(&p, "CYS_PACK_DIR"), pack.to_str(), "{p}");
    assert_eq!(plist_string_after(&p, "CYS_ACCOUNT_DIR"), Some("/srv/a5 home/.cys/claude-7 &amp; &lt;b&gt;"), "escaped:\n{p}");
    assert!(p.contains("<key>PATH</key>"), "the lane cysd gets a PATH as the base does:\n{p}");
    for key in ["RunAtLoad", "KeepAlive"] {
        let v = plist_value_after(&p, key);
        assert!(v.is_none() || v == Some("<false/>"), "lane plist {key} = {v:?}:\n{p}");
    }
    let exit = p.split("<key>ExitTimeOut</key>").nth(1).map(|r| r.trim_start().starts_with("<integer>135</integer>"));
    assert_eq!(exit, Some(true), "ExitTimeOut 135:\n{p}");
    let none = render_lane_plist(&LanePlist { account: None, ..lane });
    assert!(!none.contains("CYS_ACCOUNT_DIR"), "no login folder of its own, no key:\n{none}");
}

/// RED-A5-P2-7a (N; head ruling on the RED list: "the test-only label value must be refused in a release build path
/// too"). The lane label is com.cysjavis.cysd.<lane>; an override (CYS_A5_TEST_LABEL, the rig's throwaway label) is taken
/// only when it starts with com.cysjavis.test. followed by a name, and never in a release build. K: stubs.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_r3_the_test_label_is_refused_outside_com_cysjavis_test_and_in_a_release_build() {
    use cys::launchd::{label_override_allowed as ok, lane_label};
    assert!(ok("com.cysjavis.test.a5.20261216T0600Z", false), "the rig's label");
    for bad in ["com.cysjavis.cysd.dept-7", "com.cysjavis.cysd", "com.apple.x", "", "com.cysjavis.test", "com.cysjavis.test.",
                "com.cysjavis.testx.a5", " com.cysjavis.test.a5", "com.cysjavis.test.a5/../x"] {
        assert!(!ok(bad, false), "{bad:?} accepted as a label");
    }
    assert!(!ok("com.cysjavis.test.a5.20261216T0600Z", true), "a release build takes the test label");
    if std::env::var_os("CYS_A5_TEST_LABEL").is_none() {
        assert_eq!(lane_label("dept-7"), "com.cysjavis.cysd.dept-7");
    }
}

/// RED-A5-P2-7 = R-A5-3 corrected (N, macOS RIG ONLY; plan A5, addendum-2 m1). Runs only with CYS_A5_RIG=1, and the head
/// is told before each run (label + folder). A scratch lane with the REAL launchctl (the fake is removed) and the
/// throwaway label com.cysjavis.test.a5.<utc>. The installation's "cysd" is a wrapper that exports the scratch HOME,
/// registry and label (launchd gives a job the user's HOME, not the plist's) and execs this test binary as the lane
/// daemon (`a4578_a5_lane_daemon_child`). A plain child of this test starts the lane the way `cys-dept launch` does (a
/// non-job cysd): it hands off and exits 0; the process answering on the lane socket is responsible for itself
/// (responsibility_get_pid_responsible_for_pid = its own pid) and runs in HOME. Control: CYS_LANE_LAUNCHD=0 - the plain
/// child stays (in place) and the pid responsible for it is not its own. The job is booted out and its plist removed at
/// the end. K: no gate - the plain child listens (responsible = its starter: 61565 -> 1744 in plan A5).
#[cfg(target_os = "macos")]
#[test]
#[ignore = "macOS rig: CYS_A5_RIG=1, and one line to the head before each run"]
fn a4578_a5_r3_rig_a_lane_started_by_the_real_path_is_launchd_rooted() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    if std::env::var("CYS_A5_RIG").as_deref() != Ok("1") {
        return;
    }
    let l = A5Lane::new("rig");
    std::fs::remove_file(l.bin.join("launchctl")).expect("drop the fake launchctl");
    let label = format!("com.cysjavis.test.a5.{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs());
    let real = l.root.join("bin/cysd-test");
    std::fs::rename(&l.exe, &real).expect("move the test binary out of the bundle");
    let wrapper = format!(
        "#!/bin/sh\nexport HOME='{h}' CYS_DEPTS_JSON='{h}/.cys/depts.json' CYS_A5_TEST_LABEL='{label}' A5_LANE_DAEMON=1\n\
         exec '{r}' a4578_red_tests::a4578_a5_lane_daemon_child --exact --ignored --nocapture --test-threads=1\n",
        h = l.home.display(),
        r = real.display()
    );
    std::fs::write(&l.exe, wrapper).unwrap();
    std::fs::set_permissions(&l.exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let uid = unsafe { libc::getuid() };
    let plist = l.home.join(format!("Library/LaunchAgents/{label}.plist"));
    let ask = |what: &str| -> serde_json::Value {
        let mut s = std::os::unix::net::UnixStream::connect(&l.sock).unwrap_or_else(|e| panic!("{what}: lane socket: {e}"));
        writeln!(s, "{}", json!({"id": 1, "method": "a5.who"})).unwrap();
        let mut line = String::new();
        BufReader::new(&s).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or(serde_json::Value::Null)
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let o = l.run_with(&real, &l.sock, &[("CYS_A5_TEST_LABEL", label.as_str())]);
        assert_eq!(outcome(&o), (Some("exit"), Some(0)), "the plain child did not hand off: {o}");
        let who = ask("job");
        let pid = who["result"]["pid"].as_u64().expect("the job's pid") as u32;
        assert_eq!(responsible_pid(pid), Some(pid), "the job is not its own responsible process: {who}");
        assert_eq!(who["result"]["cwd"].as_str(), Some(canon(&l.home).as_str()), "the job does not run in HOME: {who}");
    }));
    let _ = std::process::Command::new("launchctl").arg("bootout").arg(format!("gui/{uid}/{label}")).status();
    let _ = std::fs::remove_file(&plist);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
    let c = l.run_with(&real, &l.sock, &[("CYS_A5_TEST_LABEL", label.as_str()), ("CYS_LANE_LAUNCHD", "0")]);
    assert_eq!(c["kind"], "notice", "control: the plain child stays in place: {c}");
    assert_ne!(c["resp"].as_u64(), c["pid"].as_u64(), "control: a plain child is responsible for itself: {c}");
}

/// The rig's lane daemon (launchd starts it through the wrapper; A5_LANE_DAEMON=1): the gate, then - when it may listen -
/// one answer per line on CYS_SOCKET with this pid and cwd, until "__stop" or 120 s.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "launchd job of the A5 rig"]
fn a4578_a5_lane_daemon_child() {
    use std::io::{BufRead, BufReader, Write};
    if std::env::var("A5_LANE_DAEMON").as_deref() != Ok("1") {
        return;
    }
    let sock = PathBuf::from(std::env::var("CYS_SOCKET").expect("CYS_SOCKET"));
    if let crate::lane_start::LaneGate::Exit { code, line } = crate::lane_start::lane_gate(&sock) {
        eprintln!("{line}");
        std::process::exit(code);
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(120));
        std::process::exit(0);
    });
    let _ = std::fs::remove_file(&sock);
    let listener = std::os::unix::net::UnixListener::bind(&sock).expect("bind the lane socket"); // wallclock: guard the 120 s sleep above is a background end of life for a forgotten child; nothing here waits for it
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { break };
        let mut line = String::new();
        if BufReader::new(&mut stream).read_line(&mut line).is_err() {
            continue;
        }
        if line.contains("__stop") {
            break;
        }
        let cwd = std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default();
        let _ = writeln!(stream, "{}", json!({"id": 1, "ok": true, "result": {"pid": std::process::id(), "cwd": cwd}}));
    }
}

/// RED-A5-P2-8 = A3 RED 1 (N, macOS; addendum-2 A3). A lane cysd started from a pane of the lane inherits XPC_SERVICE_NAME =
/// the lane's label, so that variable proves nothing: the gate asks `launchctl print`, the service is loaded but its job is
/// not this process -> it hands off: one kickstart of gui/<uid>/com.cysjavis.cysd.dept-9, no bootstrap (loaded), it waits
/// for the socket, never listens, and exits 0 once the job serves. Control (A3 RED 2 in process form): `launchctl print`
/// names this process -> it listens and asks nothing else. K: no gate - the pane's cysd listens with the pane's rights.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a3_r1_a_lane_cysd_from_a_pane_with_inherited_xpc_name_hands_off() {
    let l = A5Lane::new("a3r1");
    let target = format!("gui/{}/com.cysjavis.cysd.dept-9", unsafe { libc::getuid() });
    // the label was loaded from the plist a handoff writes (P2 ruling C3: only an old plist is loaded again)
    let first = l.run(&l.sock, &[("A5_RC_PRINT", "113")]);
    assert_eq!(outcome(&first), (Some("exit"), Some(0)), "the first handoff: {first}\n{:?}", l.marks());
    let _ = std::fs::remove_file(l.sock.with_file_name("launchd-handoff"));
    l.clear_marks();
    let o = l.run(&l.sock, &[("XPC_SERVICE_NAME", "com.cysjavis.cysd.dept-9")]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{o}\n{:?}", l.marks());
    assert!(l.marks().contains(&format!("launchctl print {target}")), "the label was not asked: {:?}", l.marks());
    let kicks: Vec<String> = l.marks().into_iter().filter(|m| m.starts_with("launchctl kickstart")).collect();
    assert_eq!(kicks.len(), 1, "one handoff: {:?}", l.marks());
    assert!(kicks[0].ends_with(&target), "the lane's own service: {}", kicks[0]);
    assert_eq!(l.count("launchctl bootstrap"), 0, "the service is loaded, no bootstrap: {:?}", l.marks());
    l.clear_marks();
    let job = l.run(&l.sock, &[("XPC_SERVICE_NAME", "com.cysjavis.cysd.dept-9"), ("A5_PRINT_SELF", "1")]);
    assert_eq!(job["kind"], "listen", "the job itself listens: {job}");
    assert!(l.marks().iter().all(|m| m.starts_with("launchctl print")), "the job only asks who it is: {:?}", l.marks());
}

/// RED-A5-P2-9 = A3 RED 3 + head ruling 4 point 3 (N, macOS). Two non-job starts within 60 s: the first hands off (one
/// kickstart); the second neither hands off again nor starts in place: it waits for the socket, verifies and exits 0. Where
/// the gate runs: a4578_a5_p2_r6_the_sync_main_calls_the_gate_before_the_runtime_the_lock_and_daemon_new. K: no gate.
/// Fixture (head ruling P3C-GREEN-REDS): after a real bootstrap the stand-in answers as launchd does, the job running with
/// a live pid; every start of the row gets it, the first one too. Control: the job stops and the pid is taken away = a
/// second handoff, and only a kickstart of the lane's own label lets a new job serve (head ruling P3D-PLAN, codex M1).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a3_r3_two_non_job_starts_in_60s_hand_off_once_and_the_second_waits() {
    let mut l = A5Lane::new("a3r3");
    let running = format!("state = running\n\tpid = {}", std::process::id());
    let first = l.run(&l.sock, &[("A5_PRINT_AFTER_BOOT", running.as_str())]);
    let second = l.run(&l.sock, &[("A5_PRINT_AFTER_BOOT", running.as_str())]);
    for (what, o) in [("first", &first), ("second", &second)] {
        assert_eq!(outcome(o), (Some("exit"), Some(0)), "{what}: {o}\n{:?}", l.marks());
    }
    assert_eq!(l.count("launchctl kickstart"), 1, "one handoff in 60 s: {:?}", l.marks());
    let serve = l.root.join("serve-now");
    l.job = None; // the job stops; launchd keeps the label loaded without a pid
    std::fs::remove_file(&serve).expect("the first kickstart's mark");
    l.job = Some(A5Answer::start(&l.sock, Some(serve)));
    let down = l.run(&l.sock, &[("A5_PRINT_AFTER_BOOT", "state = not running")]);
    assert_eq!(outcome(&down), (Some("exit"), Some(0)), "control: {down}\n{:?}", l.marks());
    assert_eq!(l.count("launchctl kickstart"), 2, "control: a service that is down was not handed off again: {:?}", l.marks());
}

/// RED-A5-P2-R6 (C; P2-CODE ruling R6; the order pin of a3r3 moved here). The lane gate sets the process env in place
/// (set_var), so the sync main calls it before async_main() builds the tokio runtime and its worker threads; async_main,
/// which takes the startup lock and constructs the daemon via daemon_with_queue_startup
/// (int-0156), must not call the gate. An open error keeps the lockless fallback.
#[test]
fn a4578_a5_p2_r6_the_sync_main_calls_the_gate_before_the_runtime_the_lock_and_daemon_new() {
    let main = main_rs_fn_body("\nfn main() {");
    let gate = main.find("lane_start::lane_gate(").expect("the sync main does not call the lane gate");
    assert!(gate < main.find("async_main();").expect("async_main()"), "the gate runs inside the tokio runtime");
    let body = main_rs_fn_body("\nasync fn async_main() {");
    assert!(!body.contains("lane_gate("), "async_main still calls the gate, after its runtime started threads");
    let lock = body.find("acquire_startup_lock(").expect("startup lock moved out of async_main");
    let startup = body.find("daemon_with_queue_startup(").expect("queue startup moved out of async_main");
    assert!(lock < startup, "queue startup precedes the startup lock");
}

/// A real contender must exit, not return an open error and start without the lock.
#[cfg(unix)]
#[test]
fn a4578_startup_contender_exits_while_healthy_holder_keeps_lock() {
    const CHILD: &str = "A4578_LOCK_CONTENDER_DIR";
    if let Some(path) = std::env::var_os(CHILD) {
        let root = PathBuf::from(path);
        let _lock = crate::acquire_startup_lock(&root.join("cysd.lock"), &root.join("cysd.sock"), &root);
        panic!("contender returned instead of exiting");
    }
    let dir = crate::delivery::tests::isolate_state_dir("a4578-lock-contender");
    let root = dir.path();
    let lock = root.join("cysd.lock");
    let _held = crate::acquire_startup_lock(&lock, &root.join("cysd.sock"), root).expect("holder");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a4578_red_tests::a4578_startup_contender_exits_while_healthy_holder_keeps_lock", "--nocapture"])
        .env(CHILD, root)
        .env("CYS_LOCK_RETRY_MS", "0")
        .output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("reason=healthy-holder"), "{out:?}");
    assert_eq!(crate::deadman::read_holder_pid(&lock), Some(std::process::id()));
}

/// RED-A5-P2-10 = A3 RED 4 (C; addendum-2 A3: "applies only to sockets listed in depts.json"). A socket that is no
/// department lane (a person's own, a test rig) listens as today: no launchctl call, in the folder it was started in. It
/// fails at the RED commit only because the gate is a stub; the behaviour it keeps is today's.
#[cfg(unix)]
#[test]
fn a4578_a3_r4_an_unregistered_socket_listens_as_today() {
    let l = A5Lane::new("a3r4");
    let o = l.run(&l.root.join("own.sock"), &[]);
    assert_eq!(o["kind"], "listen", "{o}");
    assert!(l.marks().is_empty(), "launchctl was asked for a person's own socket: {:?}", l.marks());
    assert_eq!(o["cwd"].as_str(), Some(canon(&l.root).as_str()), "the cwd was changed: {o}");
}

/// RED-A5-P2-F1 (macOS; W2's own finding after 5b3e62c4, p2/P2-F1-SCRATCH-HOME-695.md). A start under a HOME that is not
/// the account's (a rig, a scratch home) never reaches launchctl: launchd would run the job with the account's own HOME.
/// A lane socket with its row and a base-shaped socket both listen as before P2, in the folder they were started in, and
/// the fake launchctl is asked nothing. 5b3e62c4: the lane is handed off (print, bootstrap, kickstart; exit 0 when the
/// in-test job serves); the base label is asked (print).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_f1_a_start_under_another_home_never_calls_launchctl() {
    let l = A5Lane::new("f1");
    let base = l.home.join(".local/state/cys/cys.sock");
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    for (what, sock) in [("lane", &l.sock), ("base", &base)] {
        l.clear_marks();
        let o = l.run(sock, &[("CYS_A5_TEST_RIG", "0"), ("A5_RC_PRINT", "113")]);
        assert_eq!(o["kind"], "listen", "{what}: {o}\n{:?}", l.marks());
        assert!(l.marks().is_empty(), "{what}: launchctl was asked from a scratch HOME: {:?}", l.marks());
        assert_eq!(o["cwd"].as_str(), Some(canon(&l.root).as_str()), "{what}: the cwd was changed: {o}");
    }
}

/// RED-A5-P2-F1b (unit). The rig opt-in CYS_A5_TEST_RIG counts only as "1" and never in a release build.
#[test]
fn a4578_a5_p2_f1_the_rig_opt_in_is_refused_in_a_release_build() {
    use crate::lane_start::rig_opt_in;
    assert!(rig_opt_in(Some("1"), false), "a debug build's rig may opt in");
    assert!(!rig_opt_in(Some("1"), true), "never in a release build");
    for v in [None, Some(""), Some("0"), Some("yes")] {
        assert!(!rig_opt_in(v, false), "{v:?} is no opt-in");
    }
}

/// RED-A5-P2-R1 (unit; P2-CODE ruling R1 = W2's F1 fix A with the list condition). Only a start with the account's own HOME
/// AND that home's ~/.cys/depts.json hands off: the launchd job gets neither the caller's HOME nor his CYS_DEPTS_JSON, so
/// with another list it would look itself up in the wrong one and end with 78. A link to the same folder is the same.
/// 5b3e62c4: no such condition (the stub at the RED commit says yes to every start).
#[test]
fn a4578_a5_p2_r1_only_the_account_home_with_its_own_list_hands_off() {
    use crate::lane_start::account_start;
    let root = std::env::temp_dir().join(format!("a5-r1-{}", std::process::id()));
    let (acct, other) = (root.join("acct"), root.join("scratch"));
    for d in [&acct, &other] {
        std::fs::create_dir_all(d.join(".cys")).expect("scratch dir");
    }
    let own = acct.join(".cys/depts.json");
    assert!(account_start(&acct, &own, Some(&acct)), "the account's own HOME and list");
    assert!(!account_start(&acct, &other.join(".cys/depts.json"), Some(&acct)), "another list (CYS_DEPTS_JSON)");
    assert!(!account_start(&other, &other.join(".cys/depts.json"), Some(&acct)), "another HOME");
    assert!(!account_start(&acct, &own, None), "the account's home is not known");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&acct, root.join("link")).expect("link");
        assert!(account_start(&root.join("link"), &own, Some(&acct)), "a link to the account's home is that home");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// RED-A5-P2-R2b (unit; P2-CODE ruling R2). The job itself = XPC_SERVICE_NAME equals its label AND its parent is process 1,
/// both: seats and children inherit the variable, not the parent.
#[test]
fn a4578_a5_p2_r2_the_job_needs_its_label_and_launchd_as_its_parent() {
    use crate::lane_start::own_job;
    let label = "com.cysjavis.cysd.dept-9";
    assert!(own_job(Some(label), 1, label), "the job launchd started");
    assert!(!own_job(Some(label), 4242, label), "the name inherited by a seat or a child");
    assert!(!own_job(Some("com.cysjavis.cysd"), 1, label), "another job's name");
    assert!(!own_job(None, 1, label), "an orphan without the name");
}

/// RED-A5-P2-R2 (N, macOS; P2-CODE ruling R2, MAJOR). The job knows itself before any launchctl call. With a `launchctl
/// print` that never answers, the lane job and the base job (XPC_SERVICE_NAME = their label, parent = launchd) both listen
/// at once and ask launchctl nothing. A start that only inherited the name (another parent) still asks. 5b3e62c4: the job
/// asks `print`, has no answer in 10 s (unknown), joins, pings its own socket for B(N) and ends with 1, and nobody restarts a
/// lane job; the base comes back by KeepAlive only after B(N).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_r2_the_job_listens_before_any_launchctl_call_and_an_inherited_name_does_not_count() {
    let l = A5Lane::new("r2");
    let base = l.home.join(".local/state/cys/cys.sock");
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    let lane = format!("{}.dept-9", cys::launchd::LAUNCHD_LABEL);
    for (what, sock, label) in [("lane", &l.sock, lane.as_str()), ("base", &base, cys::launchd::LAUNCHD_LABEL)] {
        l.clear_marks();
        let o = l.run(sock, &[("A5_ORPHAN", "1"), ("XPC_SERVICE_NAME", label), ("A5_HANG_PRINT", "1")]);
        assert_eq!(o["ppid"], 1, "{what}: the child was not re-parented to launchd: {o}");
        assert_eq!(o["kind"], "listen", "{what}: {o}\n{:?}", l.marks());
        assert!(l.marks().is_empty(), "{what}: the job asked launchctl: {:?}", l.marks());
        assert!(o["ms"].as_u64().is_some_and(|ms| ms < 5_000), "{what}: the job waited: {o}");
    }
    l.clear_marks();
    let o = l.run(&l.sock, &[("XPC_SERVICE_NAME", lane.as_str()), ("A5_RC_PRINT", "113")]);
    assert_ne!(o["ppid"], 1, "{o}");
    assert!(l.marks().iter().any(|m| m.starts_with("launchctl print")), "an inherited name passed for the job: {o}\n{:?}", l.marks());
}

/// RED-A5-P2-R3 (N, macOS; P2-CODE ruling R3, MAJOR). (a) The marker goes once the handed-over socket answers, so a lane
/// handed over, stopped (rotate, update, crash) and started again within 60 s is handed over again: a second kickstart.
/// (b) A join that rests only on a young marker decides once more when the marker is 60 s old: label loaded without a pid,
/// no job serving, B(N) 60 s (the rows' 12 s would end the join before marker age 60), twice, marker 40 s and 50 s old, a
/// lane each -> the start joins, decides again at marker age 60 s, hands off and exits 0 inside B(N). Measured (head
/// rulings RIG-R2-MARGINS 2, P2R3-FINAL): exactly two `launchctl print <target>` before the kickstart (one join, one
/// decision: a fixed retry that loops looks a third time), and the moment of the kickstart = the marks file's mtime after
/// the run (the fake launchctl appends a line per call; the kickstart must be the last) minus the marker's mtime,
/// 60.0 <= it < 70.0. A fixed wait X then needs X >= 20 at age 40 and gives 70 or more at age 50; at once fails; never =
/// exit 1. Named limit: a claim up to one second early is not told apart (the product counts whole seconds). A child whose
/// gate began at marker age 58 or later says nothing (2 s for its first print and decision: it may see a mature marker and
/// never join): NO RESULT with that age. The parent's sum is only printed.
/// 5b3e62c4: (a) the marker stays, the restart joins, nobody starts the job, exit 1 after B(N); (b) exit 1 after B(N).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_r3_the_marker_goes_when_the_socket_answers_and_a_young_marker_join_decides_again() {
    let mut l = A5Lane::new("r3");
    let (marker, serve) = (l.sock.with_file_name("launchd-handoff"), l.root.join("serve-now"));
    let first = l.run(&l.sock, &[("A5_RC_PRINT", "113")]);
    assert_eq!(outcome(&first), (Some("exit"), Some(0)), "{first}\n{:?}", l.marks());
    assert!(!marker.exists(), "the marker stayed after the socket answered");
    l.job = None; // the job stops; launchd keeps the label loaded without a pid
    std::fs::remove_file(&serve).expect("the kickstart's mark");
    l.job = Some(A5Answer::start(&l.sock, Some(serve.clone())));
    let again = l.run(&l.sock, &[]);
    assert_eq!(outcome(&again), (Some("exit"), Some(0)), "the restart within 60 s: {again}\n{:?}", l.marks());
    assert_eq!(l.count("launchctl kickstart"), 2, "the restart was not handed over again: {:?}", l.marks());

    for (tag, given) in [("r3b40", 40), ("r3b50", 50)] {
        let l = A5Lane::new(tag);
        let marker = l.sock.with_file_name("launchd-handoff");
        let old = std::time::SystemTime::now() - Duration::from_secs(given);
        std::fs::File::create(&marker).and_then(|f| f.set_modified(old)).expect("a young marker");
        let set = std::fs::metadata(&marker).and_then(|m| m.modified()).expect("the marker's mtime");
        let (age, t) = (set.elapsed().map_or(0.0, |d| d.as_secs_f64()), std::time::Instant::now());
        let o = l.run(&l.sock, &[("CYS_DEPT_READY_SECS", "60")]);
        let whole = t.elapsed().as_secs_f64();
        let up = age + whole - o["ms"].as_f64().unwrap_or(0.0) / 1000.0; // the gate began by this marker age
        let kick = std::fs::metadata(&l.marks).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(set).ok());
        let kick = kick.map_or(-1.0, |d| d.as_secs_f64());
        let when = format!("marker {given} s: {age:.1} s at the child's start, gate by {up:.1} s, kickstart at {kick:.1} s, end at {:.1} s", age + whole);
        assert!(up < 58.0, "NO RESULT, the child came up at marker age {up:.1} ({when})");
        assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{when}: {o}\n{:?}", l.marks());
        assert_eq!(l.count("launchctl kickstart"), 1, "{when}: {:?}", l.marks());
        assert!(l.marks().last().is_some_and(|m| m.starts_with("launchctl kickstart")), "the kickstart is not the last call: {:?}", l.marks());
        let print = format!("launchctl print gui/{}/com.cysjavis.cysd.dept-9", unsafe { libc::getuid() });
        assert_eq!(l.marks().iter().filter(|m| **m == print).count(), 2, "not one join and one decision ({when}): {:?}", l.marks());
        assert!((60.0..70.0).contains(&kick), "not decided again at marker age 60 s ({when}): {o}");
    }
}

/// RED-A5-P2-R4 (D; P2-CODE ruling R4). A department list that is there but cannot be read keeps no lane down: after one
/// retry a second later the lane starts in place with the line that says why (macOS: in HOME), asking no launchctl, unless
/// its owner intent says deleted (exit 78). A list that is missing (factory reset): exit 78 as before (not named: row 17).
/// 5b3e62c4: an unreadable list = exit 78 at once, the lane stays down.
#[cfg(unix)]
#[test]
fn a4578_a5_p2_r4_an_unreadable_list_starts_the_lane_in_place_and_a_missing_one_refuses() {
    use crate::lane_start::EXIT_LANE_NOT_REGISTERED as NOT_REGISTERED;
    let l = A5Lane::new("r4");
    let reg = l.home.join(".cys/depts.json");
    std::fs::write(&reg, b"{\"depts\": {\"dept-9\": ").expect("a list torn mid-write");
    let o = l.run(&l.sock, &[]);
    assert_eq!(o["kind"], "notice", "{o}");
    assert!(o["line"].as_str().unwrap_or_default().contains("the department list cannot be read"), "{o}");
    assert!(o["ms"].as_u64().is_some_and(|ms| ms >= 1_000), "no retry a second later: {o}");
    assert!(l.marks().is_empty(), "{:?}", l.marks());
    #[cfg(target_os = "macos")]
    assert_eq!(o["cwd"].as_str(), Some(canon(&l.home).as_str()), "in place runs in HOME: {o}");
    let intent = json!({"version": 1, "lanes": {"dept-9": {"intent": "deleted"}}});
    std::fs::write(l.home.join(".cys/lane-intent.json"), serde_json::to_vec(&intent).unwrap()).unwrap();
    let o = l.run(&l.sock, &[]);
    assert_eq!(outcome(&o), (Some("exit"), Some(NOT_REGISTERED as i64)), "unreadable and deleted: {o}");
    std::fs::remove_file(l.home.join(".cys/lane-intent.json")).unwrap();
    std::fs::remove_file(&reg).unwrap();
    let o = l.run(&l.sock, &[]);
    assert_eq!(outcome(&o), (Some("exit"), Some(NOT_REGISTERED as i64)), "a missing list: {o}");
}

/// RED-A5-P2-11 = A3 RED 5 (N, macOS; the loop guard). Ten starts in a row on a lane whose service is not loaded: one
/// bootstrap and one kickstart (the first start hands off, the others join inside 60 s), every start exits 0 once the job
/// serves, none listens, and the plist written for the bootstrap names the registered installation's cysd. K: no gate.
/// Fixture (head ruling P3C-GREEN-REDS): after a real bootstrap the stand-in answers as launchd does, the job running with
/// a live pid; all ten starts get it, the first one too. Control: the job stops and the pid is taken away = a second
/// handoff (kickstart only), and only a kickstart of the lane's own label lets a new job serve (head ruling P3D-PLAN, M1).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a3_r5_ten_starts_make_at_most_one_job_and_no_recursion() {
    let mut l = A5Lane::new("a3r5");
    let running = format!("state = running\n\tpid = {}", std::process::id());
    let env = [("A5_RC_PRINT", "113"), ("A5_PRINT_AFTER_BOOT", running.as_str())];
    let runs: Vec<serde_json::Value> = (0..10).map(|_| l.run(&l.sock, &env)).collect();
    for (i, o) in runs.iter().enumerate() {
        assert_eq!(outcome(o), (Some("exit"), Some(0)), "start {i}: {o}\n{:?}", l.marks());
    }
    assert_eq!((l.count("launchctl bootstrap"), l.count("launchctl kickstart")), (1, 1), "{:?}", l.marks());
    let plist = l.home.join("Library/LaunchAgents/com.cysjavis.cysd.dept-9.plist");
    let text = std::fs::read_to_string(&plist).expect("the lane plist the bootstrap loads");
    let named = [l.exe.display().to_string(), canon(&l.exe)].iter().any(|e| text.contains(&format!("<string>{e}</string>")));
    assert!(named, "not the installation's cysd:\n{text}");
    let serve = l.root.join("serve-now");
    l.job = None; // the job stops; launchd keeps the label loaded without a pid
    std::fs::remove_file(&serve).expect("the first kickstart's mark");
    l.job = Some(A5Answer::start(&l.sock, Some(serve)));
    let down = l.run(&l.sock, &[("A5_RC_PRINT", "113"), ("A5_PRINT_AFTER_BOOT", "state = not running")]);
    assert_eq!(outcome(&down), (Some("exit"), Some(0)), "control: {down}\n{:?}", l.marks());
    let counts = (l.count("launchctl bootstrap"), l.count("launchctl kickstart"));
    assert_eq!(counts, (1, 2), "control: a service that is down was not handed off again: {:?}", l.marks());
}

/// RED-A5-P2-12 = A4 RED (N, macOS; addendum-2 A4, ruling 4 point 3). The bootstrap fails (no GUI session, launchctl
/// error): the lane cysd runs in place with the notice `lane dept-9 runs without its own macOS service (<error>); external
/// disks and protected folders may be refused`, in HOME, with CYS_ACCOUNT_DIR = the registry row's login folder. The next
/// start tries the service again (a failed handoff leaves no 60 s join behind). K: no gate.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a4_a_failed_bootstrap_listens_with_the_notice_cwd_home_and_retries() {
    let l = A5Lane::new("a4");
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113"), ("A5_RC_BOOT", "5")]);
    assert_eq!(o["kind"], "notice", "{o}");
    let line = o["line"].as_str().unwrap_or_default();
    assert!(line.starts_with("lane dept-9 runs without its own macOS service ("), "{line}");
    assert!(line.ends_with("); external disks and protected folders may be refused"), "{line}");
    assert_eq!(o["cwd"].as_str(), Some(canon(&l.home).as_str()), "not in HOME: {o}");
    assert_eq!(o["account"].as_str(), l.acct.to_str(), "not the row's login folder: {o}");
    l.clear_marks();
    let again = l.run(&l.sock, &[("A5_RC_PRINT", "113")]);
    assert_eq!(outcome(&again), (Some("exit"), Some(0)), "the next start hands off: {again}");
    assert_eq!(l.count("launchctl bootstrap"), 1, "the next start retried the service: {:?}", l.marks());
}

/// RED-A5-P2-13 = 1.1/1.7 RED (D; addendum-2 1.1/1.7, ruling 5 B1). A cysd on a department socket that is not in the
/// registry (dept-14's case), or whose owner intent in ~/.cys/lane-intent.json is `deleted`, replays nothing: one line
/// naming the socket, exit 78, no launchctl call; the lane's saved state stays as it was. The gate runs before Daemon::new
/// (row 9 pins the order). v0.15.5 / K: the cysd replays the saved topology and its seats come back (cysd/main.rs:2204-2210).
#[cfg(unix)]
#[test]
fn a4578_a5_17_a_cysd_on_an_unregistered_or_deleted_lane_socket_restores_nothing() {
    use crate::lane_start::EXIT_LANE_NOT_REGISTERED as NOT_REGISTERED;
    let l = A5Lane::new("a517");
    let gone = l.home.join(".local/state/cys-dept-dept-14/cys.sock");
    std::fs::create_dir_all(gone.parent().unwrap()).unwrap();
    let saved = gone.parent().unwrap().join("topology.json");
    let topo = br#"{"surfaces":[{"role":"master","cwd":"/Users/x"}]}"#;
    std::fs::write(&saved, topo).unwrap();
    let o = l.run(&gone, &[]);
    assert_eq!(outcome(&o), (Some("exit"), Some(NOT_REGISTERED as i64)), "unregistered: {o}");
    assert!(o["line"].as_str().unwrap_or_default().contains(gone.to_str().unwrap()), "the line names the socket: {o}");
    let row = json!({"socket": l.sock, "pack_dir": l.home.join(".cys/pack-dept-dept-9"), "account_dir": l.acct,
                     "intent": "deleted", "since": 1.0, "by": "owner", "generation": 2});
    let intent = json!({"version": 1, "lanes": {"dept-9": row}});
    std::fs::write(l.home.join(".cys/lane-intent.json"), serde_json::to_vec(&intent).unwrap()).unwrap();
    let o = l.run(&l.sock, &[]);
    assert_eq!(outcome(&o), (Some("exit"), Some(NOT_REGISTERED as i64)), "owner intent deleted: {o}");
    assert!(l.marks().is_empty(), "launchctl was asked: {:?}", l.marks());
    assert_eq!(std::fs::read(&saved).unwrap(), topo.to_vec(), "the saved state was touched");
}

/// RED-A5-P2-base (N, macOS; head ruling 4 point 3, the base half; P1 ruling S3; the base rows of R4-3 in process form). The
/// base launchd job (print names its own pid) listens. A direct base start (CYS_DAEMON_DIRECT_START=1, set by `cys daemon
/// start` and - S3 - by the app) beside a loaded label whose job runs elsewhere does not start: it waits for the socket and
/// exits. With the label not loaded (the service could not load) the direct start listens in place with its notice. A base
/// cysd started by hand with no service listens as today. The base gate never bootstraps or kickstarts. K: no gate.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_the_base_job_listens_and_a_direct_base_start_beside_a_loaded_label_joins() {
    let l = A5Lane::new("base");
    let base = l.home.join(".local/state/cys/cys.sock");
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    let job = l.run(&base, &[("A5_PRINT_SELF", "1")]);
    assert_eq!(job["kind"], "listen", "the base job: {job}");
    let answer = A5Answer::start(&base, None);
    let joined = l.run(&base, &[("A5_PRINT", "state = running\n\tpid = 1"), ("CYS_DAEMON_DIRECT_START", "1")]);
    drop(answer);
    assert_eq!(outcome(&joined), (Some("exit"), Some(0)), "a direct start beside the loaded label: {joined}");
    let alone = l.run(&base, &[("A5_RC_PRINT", "113"), ("CYS_DAEMON_DIRECT_START", "1")]);
    assert_eq!(alone["kind"], "notice", "the service could not load: one direct start in place: {alone}");
    let by_hand = l.run(&base, &[("A5_RC_PRINT", "113")]);
    assert_eq!(by_hand["kind"], "listen", "no service, started by hand: {by_hand}");
    assert_eq!(l.count("launchctl bootstrap") + l.count("launchctl kickstart"), 0, "the base gate started a service: {:?}", l.marks());
}

/// Writes the registry with one row for dept-9: its socket, and the pack and login folders when given.
#[cfg(target_os = "macos")]
fn a5_row(l: &A5Lane, pack: bool, account: bool) {
    let mut row = json!({"socket": l.sock});
    if pack {
        row["pack_dir"] = json!(l.home.join(".cys/pack-dept-dept-9"));
    }
    if account {
        row["account_dir"] = json!(l.acct);
    }
    let reg = json!({"depts": {"dept-9": row}});
    std::fs::write(l.home.join(".cys/depts.json"), serde_json::to_vec(&reg).unwrap()).unwrap();
}

/// RED-A5-P2-C1 (N, macOS; P2 ruling C1). The lane's login folder is the registry row's account_dir, else this start's
/// CYS_ACCOUNT_DIR (older rows have none: `cys-dept launch` takes the value from the pack seed and passes it in the
/// environment). Both there and different: the row wins and the line names both. The same in place (A4). Before C1: a row
/// without account_dir gave a plist without CYS_ACCOUNT_DIR, so the lane started on the default login.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_c1_the_login_folder_is_the_row_else_this_start_and_both_are_named() {
    let l = A5Lane::new("c1");
    let plist = l.home.join("Library/LaunchAgents/com.cysjavis.cysd.dept-9.plist");
    let other = l.root.join("login-of-this-start");
    let (acct, env) = (l.acct.to_str().unwrap(), other.to_str().unwrap());
    let names_both = |o: &serde_json::Value| o["line"].as_str().is_some_and(|t| t.contains(acct) && t.contains(env));
    a5_row(&l, true, false);
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113"), ("CYS_ACCOUNT_DIR", env)]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{o}\n{:?}", l.marks());
    let text = std::fs::read_to_string(&plist).expect("the lane plist");
    assert_eq!(plist_string_after(&text, "CYS_ACCOUNT_DIR"), Some(env), "a row without account_dir: this start's folder:\n{text}");
    a5_row(&l, true, true);
    let _ = std::fs::remove_file(l.sock.with_file_name("launchd-handoff"));
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113"), ("CYS_ACCOUNT_DIR", env)]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{o}\n{:?}", l.marks());
    let text = std::fs::read_to_string(&plist).expect("the lane plist");
    assert_eq!(plist_string_after(&text, "CYS_ACCOUNT_DIR"), Some(acct), "both there: the row wins:\n{text}");
    assert!(names_both(&o), "the line names both folders: {o}");
    let o = l.run(&l.sock, &[("CYS_LANE_LAUNCHD", "0"), ("CYS_ACCOUNT_DIR", env)]);
    assert_eq!((o["kind"].as_str(), o["account"].as_str()), (Some("notice"), Some(acct)), "in place: the row wins: {o}");
    assert!(names_both(&o), "in place, the line names both folders: {o}");
    a5_row(&l, true, false);
    let o = l.run(&l.sock, &[("CYS_LANE_LAUNCHD", "0"), ("CYS_ACCOUNT_DIR", env)]);
    assert_eq!(o["account"].as_str(), Some(env), "in place, a row without account_dir keeps this start's folder: {o}");
}

/// RED-A5-P2-C2 (N, macOS; P2 ruling C2). A row without pack_dir and no CYS_PACK_DIR in this start: the handoff fails with
/// that reason (an empty CYS_PACK_DIR would mean the base pack); no plist is written, nothing is loaded, and the lane runs
/// in place as A4 says. Before C2: a plist with CYS_PACK_DIR "" was bootstrapped.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_c2_no_pack_folder_is_a_failed_handoff_never_an_empty_value() {
    let l = A5Lane::new("c2");
    a5_row(&l, false, true);
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113")]);
    assert_eq!(o["kind"], "notice", "{o}\n{:?}", l.marks());
    assert!(o["line"].as_str().unwrap_or_default().contains("pack"), "the reason names the pack folder: {o}");
    assert_eq!(l.count("launchctl bootstrap") + l.count("launchctl kickstart"), 0, "{:?}", l.marks());
    assert!(!l.home.join("Library/LaunchAgents/com.cysjavis.cysd.dept-9.plist").exists(), "a plist was written");
    assert_eq!(o["account"].as_str(), l.acct.to_str(), "in place as A4: the row's login folder: {o}");
}

/// RED-A5-P2-C3 (N, macOS; P2 ruling C3). A loaded label whose job does not run keeps the plist it was loaded with, so a
/// changed login folder, pack or cysd path would never be seen again. The handoff renders the plist: a file that differs
/// is written, booted out and bootstrapped, then kickstarted; a file that matches is only kickstarted. A running job (print
/// names a pid) is never touched: no bootout, bootstrap or kickstart, the file stays. Before C3: a loaded label was only
/// kickstarted.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_c3_an_idle_label_with_an_old_plist_is_loaded_again_and_a_running_job_never_touched() {
    let l = A5Lane::new("c3");
    let plist = l.home.join("Library/LaunchAgents/com.cysjavis.cysd.dept-9.plist");
    let marker = l.sock.with_file_name("launchd-handoff");
    let old = "<plist><dict><key>Label</key><string>com.cysjavis.cysd.dept-9</string></dict></plist>\n";
    std::fs::write(&plist, old).unwrap();
    let o = l.run(&l.sock, &[]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{o}\n{:?}", l.marks());
    let verbs: Vec<String> = l.marks().iter().filter_map(|m| m.split_whitespace().nth(1)).filter(|v| *v != "print").map(str::to_string).collect();
    assert_eq!(verbs, ["bootout", "bootstrap", "kickstart"], "an old plist: load it again, then start: {:?}", l.marks());
    let text = std::fs::read_to_string(&plist).unwrap();
    assert!(text.contains(l.acct.to_str().unwrap()), "the plist was not rendered again:\n{text}");
    let _ = std::fs::remove_file(&marker);
    l.clear_marks();
    let o = l.run(&l.sock, &[]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{o}");
    let counts = (l.count("launchctl bootout"), l.count("launchctl bootstrap"), l.count("launchctl kickstart"));
    assert_eq!(counts, (0, 0, 1), "a current plist: kickstart only: {:?}", l.marks());
    std::fs::write(&plist, old).unwrap();
    let _ = std::fs::remove_file(&marker);
    l.clear_marks();
    let o = l.run(&l.sock, &[("A5_PRINT", "state = running\n\tpid = 1")]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "a running job is joined: {o}");
    assert!(l.marks().iter().all(|m| m.starts_with("launchctl print")), "a running job was touched: {:?}", l.marks());
    assert_eq!(std::fs::read_to_string(&plist).unwrap(), old, "the plist of a running job was written");
}

/// RED-A5-P2-C4 (N, macOS; P2 ruling C4). Two handoffs at once (both took a marker older than 60 s): the second bootstrap
/// fails because the first loaded the label. After a failed handoff the gate reads the label once more: loaded = join, it
/// waits for the socket and exits 0, it never starts in place beside the job. Controls: the label is still not loaded
/// after the failed bootstrap -> in place (A4); a failed kickstart of a loaded label that no job runs -> in place (a join
/// would wait for an answer nobody gives). Before C4: in place beside the job.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p2_c4_a_handoff_that_loses_the_bootstrap_to_another_joins_the_loaded_label() {
    let l = A5Lane::new("c4");
    std::fs::write(l.root.join("serve-now"), b"").unwrap(); // the job of the other handoff serves
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113"), ("A5_RC_BOOT", "5"), ("A5_PRINT_AFTER_BOOT", "state = running\n\tpid = 1")]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "the loser joins: {o}\n{:?}", l.marks());
    assert_eq!(l.count("launchctl kickstart"), 0, "{:?}", l.marks());
    let after_boot: Vec<String> = l.marks().into_iter().skip_while(|m| !m.starts_with("launchctl bootstrap")).collect();
    assert!(after_boot.iter().any(|m| m.starts_with("launchctl print")), "the label was not read again: {:?}", l.marks());
    let _ = std::fs::remove_file(l.root.join("booted"));
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113"), ("A5_RC_BOOT", "5")]);
    assert_eq!(o["kind"], "notice", "still not loaded after the failed bootstrap: in place: {o}");
    let o = l.run(&l.sock, &[("A5_RC_KICK", "5")]);
    assert_eq!(o["kind"], "notice", "a failed kickstart, loaded but no job: in place: {o}");
}

/// RED-A5-P2-16 = R-LR-3, Rust side (D; addendum-1 3.4, repair A70). B(N) = min(180 x max(1, N), 900) s for N registered
/// departments: N = 0, 1, 2, 5, 6, 12 -> 180, 180, 360, 900, 900, 900; an unreadable registry -> the named 180 s fallback;
/// a valid override 12..86400 (leading zeros read as decimal) wins, anything else is ignored. v0.15.5: 12 s fixed, override
/// 12..180 (cys-dept dept_ready_secs); K: ready_budget_secs is a stub.
#[test]
fn a4578_lr3_bn_values_and_override_range() {
    use cys::lane::ready_budget_secs as b;
    for (n, want) in [(0, 180), (1, 180), (2, 360), (5, 900), (6, 900), (12, 900)] {
        assert_eq!(b(Some(n), None), want, "N = {n}");
    }
    assert_eq!(b(None, None), 180, "unreadable registry: the named fallback");
    for (v, want) in [("12", 12), ("86400", 86400), ("060", 60), ("600", 600)] {
        assert_eq!(b(Some(3), Some(v)), want, "override {v:?}");
    }
    for v in ["11", "86401", "", "abc", "-5", "1.5", "0", "99999999999999999999"] {
        assert_eq!(b(Some(3), Some(v)), 540, "{v:?} is no valid override");
    }
    assert_eq!(b(None, Some("30")), 30, "a valid override wins over the fallback too");
}

// ───────────────────────────── A5 P3: the base watcher (rows 18-28 of A5-RED-LIST-695.md) ─────────────────────────────

#[cfg(test)]
fn p3_facts() -> crate::lane_watch::WatchFacts {
    crate::lane_watch::WatchFacts { intent: crate::lane_watch::Intent::Running, in_registry: true, answers: false,
        service_running: false, down_for: 0, first_look: false, restarts: 0, alerted: false }
}

#[cfg(test)]
pub(crate) fn p3_lane(name: &str, answers: bool, seat: bool) -> crate::lane_watch::LaneNow {
    crate::lane_watch::LaneNow { name: name.to_string(), intent: crate::lane_watch::Intent::Running, generation: 1,
        in_registry: true, answers, seat_answers: seat, service_running: false }
}

/// RED-A5-P3-18 = R-CR-3 (N; addendum 1 1.1, addendum 2 A1 A6 M2, ruling 4 point 2). The watcher decision table: a lane
/// that answers or whose service runs is left alone; stopped, deleted and unregistered lanes are never started; the first
/// look of a base life starts a down lane at once and does not count it (A1: after an update all lanes are down); later a
/// down lane starts after 30 s, 2 min, 10 min for its 1st, 2nd, 3rd counted restart in 30 min; at 3 it stays down with
/// ONE alert "lane <lane> crashed 3 times in 30 min; restart it from the app", then quiet, also across a base restart.
/// f3e6d245: no watcher (lane plists have no KeepAlive since P2, so a crashed lane is started by nobody).
#[test]
fn a4578_cr3_the_watcher_decision_table() {
    use crate::lane_watch::{watch_move as m, Intent, WatchFacts, WatchMove::*};
    let f = p3_facts();
    let at = |restarts: usize, down_for: u64| WatchFacts { restarts, down_for, ..f };
    assert_eq!(m("dept-9", &WatchFacts { answers: true, ..f }), Nothing, "answers");
    assert_eq!(m("dept-9", &WatchFacts { service_running: true, ..f }), Nothing, "its service runs (starting)");
    assert_eq!(m("dept-9", &WatchFacts { answers: true, restarts: 3, ..f }), Nothing, "answers, budget spent");
    for g in [WatchFacts { intent: Intent::Stopped, first_look: true, ..f }, WatchFacts { intent: Intent::Deleted, ..at(0, 900) },
              WatchFacts { in_registry: false, first_look: true, ..f }] {
        assert_eq!(m("dept-9", &g), Nothing, "never started: {g:?}");
    }
    assert_eq!(m("dept-9", &WatchFacts { first_look: true, ..f }), Start { counted: false }, "A1: first look, at once");
    for (n, pause) in [(0usize, 30u64), (1, 120), (2, 600)] {
        assert_eq!(m("dept-9", &at(n, pause - 1)), Wait, "restart {} waits {pause} s", n + 1);
        assert_eq!(m("dept-9", &at(n, pause)), Start { counted: true }, "restart {} after {pause} s", n + 1);
    }
    assert_eq!(m("dept-9", &WatchFacts { first_look: true, ..at(1, 0) }), Wait, "a base restart keeps the pause");
    match m("dept-9", &at(3, 5000)) {
        GiveUp(t) => assert!(t.contains("lane dept-9 crashed 3 times in 30 min; restart it from the app"), "{t}"),
        other => panic!("a fourth crash in 30 min gives the one alert, got {other:?}"),
    }
    assert_eq!(m("dept-9", &WatchFacts { alerted: true, ..at(3, 5000) }), Quiet, "one alert, not one per look");
    assert_eq!(m("dept-9", &WatchFacts { alerted: true, first_look: true, ..at(3, 0) }), Quiet, "across a base restart");
}

/// RED-A5-P3-22 = B1 RED 3 = A1 RED (D; addendum 2 A1 + M2). All registered lanes down (after an update): every lane with
/// no intent record starts, ONE AT A TIME: the next starts only when the current one's socket and first seat answered;
/// none of these first starts is counted against the crash budget. Injected starter and clock. f3e6d245: no watcher.
#[test]
fn a4578_a1_all_lanes_down_every_registered_lane_starts_one_at_a_time() {
    use crate::lane_watch::Watcher;
    let mut w = Watcher::new(Default::default(), 60, 180);
    let mut started: Vec<String> = Vec::new();
    let names = ["dept-1", "dept-2", "dept-3"];
    let mut up: Vec<&str> = Vec::new();
    for (i, now) in (0u64..12).map(|k| (k, 1_000 + 5 * k)) {
        let lanes: Vec<_> = names.iter().map(|n| p3_lane(n, up.contains(n), up.contains(n))).collect();
        w.tick(now, &lanes, &mut |n: &str| started.push(n.to_string()));
        assert_eq!(started.len(), up.len() + 1, "tick {i}: one start in flight at a time: {started:?}");
        if i % 3 == 2 && up.len() < names.len() - 1 {
            up.push(names[up.len()]); // the lane started first answers (socket and first seat)
        }
    }
    assert_eq!(started, ["dept-1", "dept-2", "dept-3"], "each registered lane once, in order");
    assert!(w.budget().values().all(|b| b.restarts.is_empty()), "first starts are not counted: {:?}", w.budget());
}

/// RED-A5-P3-25 = M2 RED 1 (N; addendum 2 M2). A lane that never answers does not hold the queue: after `ready_secs`
/// without its socket the next lane starts and the timeout counts as one crash attempt of the silent lane; a lane whose
/// socket answers but whose first seat never answers releases the queue `seat_secs` after its socket answered. f3e6d245:
/// no watcher.
#[test]
fn a4578_m2_r1_a_lane_that_never_answers_does_not_hold_the_queue() {
    use crate::lane_watch::Watcher;
    let mut w = Watcher::new(Default::default(), 60, 180);
    let mut started: Vec<String> = Vec::new();
    let tick = |w: &mut Watcher, now: u64, b_socket: bool, started: &mut Vec<String>| {
        let lanes = [p3_lane("dept-a", false, false), p3_lane("dept-b", b_socket, false), p3_lane("dept-c", false, false)];
        w.tick(now, &lanes, &mut |n: &str| started.push(n.to_string()))
    };
    tick(&mut w, 0, false, &mut started);
    tick(&mut w, 59, false, &mut started);
    assert_eq!(started, ["dept-a"], "inside its socket bound the queue waits");
    tick(&mut w, 61, false, &mut started);
    assert_eq!(started, ["dept-a", "dept-b"], "dept-a never answered: the next lane starts");
    assert_eq!(w.budget().get("dept-a").map(|b| b.restarts.len()), Some(1), "the timeout is a crash attempt");
    tick(&mut w, 70, true, &mut started);
    tick(&mut w, 70 + 179, true, &mut started);
    assert_eq!(started.len(), 2, "dept-b's socket answers, its seat bound runs: {started:?}");
    tick(&mut w, 70 + 181, true, &mut started);
    assert_eq!(started.last().map(String::as_str), Some("dept-c"), "no first seat answer in 180 s: released");
}

/// RED-A5-P3-26 = M2 RED 2 + A6 (N; addendum 2 M2 + A6). The crash budget lives in lane-budget.json: a lane with three
/// counted restarts in the last 30 min gets no fourth; ONE alert, and after a base restart (a new watcher from the file)
/// neither a start nor a second alert. Restarts older than 30 min do not count. f3e6d245: no budget file, no watcher.
#[test]
fn a4578_m2_r2_a_fourth_crash_in_30_min_gives_no_restart_and_one_alert_across_a_base_restart() {
    use crate::lane_watch::{read_budget, write_budget, Budget, Watcher};
    let dir = std::env::temp_dir().join(format!("a5p3-m2r2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lane-budget.json");
    let now = 100_000u64;
    let mut b = std::collections::BTreeMap::new();
    b.insert("dept-9".to_string(), Budget { restarts: vec![now - 1500, now - 1000, now - 500], alerted: false });
    b.insert("dept-8".to_string(), Budget { restarts: vec![now - 1900, now - 1850, now - 1820], alerted: false });
    write_budget(&file, &b).expect("write lane-budget.json");
    let lanes = [p3_lane("dept-9", false, false), p3_lane("dept-8", false, false)];
    let mut started: Vec<String> = Vec::new();
    let mut w = Watcher::new(read_budget(&file), 60, 180);
    let alerts = w.tick(now, &lanes, &mut |n: &str| started.push(n.to_string()));
    assert_eq!(started, ["dept-8"], "restarts older than 30 min do not count; dept-9 gets no fourth");
    assert_eq!(alerts.iter().filter(|a| a.contains("lane dept-9 crashed 3 times in 30 min")).count(), 1, "{alerts:?}");
    write_budget(&file, w.budget()).unwrap();
    let mut w = Watcher::new(read_budget(&file), 60, 180); // a base restart
    started.clear();
    let alerts = w.tick(now + 60, &[p3_lane("dept-9", false, false)], &mut |n: &str| started.push(n.to_string()));
    assert!(started.is_empty() && alerts.is_empty(), "after a base restart: {started:?} {alerts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-27 = M2 RED 3 (N; addendum 2 M2). Two lanes on one login folder start one after the other: the second
/// starts only after the first one's socket and first seat answered. f3e6d245: no watcher (and cys-dept starts whatever
/// is asked, at once).
#[test]
fn a4578_m2_r3_two_lanes_on_one_login_folder_start_one_after_the_other() {
    use crate::lane_watch::Watcher;
    let mut w = Watcher::new(Default::default(), 60, 180);
    let mut started: Vec<String> = Vec::new();
    for (now, a_up, seat) in [(0u64, false, false), (10, true, false), (20, true, false), (30, true, true)] {
        let lanes = [p3_lane("dept-a", a_up, seat), p3_lane("dept-b", false, false)];
        w.tick(now, &lanes, &mut |n: &str| started.push(n.to_string()));
        let want: &[&str] = if seat { &["dept-a", "dept-b"] } else { &["dept-a"] };
        assert_eq!(started, want, "at {now} s");
    }
}

/// RED-A5-P3-24 = B1 RED 5 (N; addendum 2 B1, ruling 5 B1 "the last generation check and the act under one lock").
/// (a) A lane queued for its start whose owner stops it meanwhile (intent stopped, generation bumped) is not started.
/// (b) A department list that is there but cannot be read changes nothing: no put-back, both files byte for byte as
/// before. f3e6d245: no watcher, no put-back.
#[test]
fn a4578_b1_r5_a_queued_restore_after_a_stop_does_not_start_and_an_unreadable_registry_changes_nothing() {
    use crate::lane_watch::{put_back_pass, Intent, Watcher};
    let mut w = Watcher::new(Default::default(), 60, 180);
    let mut started: Vec<String> = Vec::new();
    w.tick(0, &[p3_lane("dept-a", false, false), p3_lane("dept-b", false, false)], &mut |n: &str| started.push(n.to_string()));
    let mut b = p3_lane("dept-b", false, false);
    b.intent = Intent::Stopped;
    b.generation = 2;
    for now in [10u64, 20, 30] {
        w.tick(now, &[p3_lane("dept-a", true, true), b.clone()], &mut |n: &str| started.push(n.to_string()));
    }
    assert_eq!(started, ["dept-a"], "the owner stopped dept-b while it waited in the queue");
    let dir = std::env::temp_dir().join(format!("a5p3-b1r5-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    std::fs::write(&reg, b"{\"depts\": {\"dept-1\": ").unwrap();
    let copy = json!({"version": 1, "lanes": {"dept-9": {"socket": "/tmp/a5p3/dept-9.sock", "pack_dir": "/tmp/a5p3/p9",
        "intent": "running", "generation": 1}}});
    std::fs::write(&intents, serde_json::to_vec(&copy).unwrap()).unwrap();
    let before = (std::fs::read(&reg).unwrap(), std::fs::read(&intents).unwrap());
    let r = put_back_pass(&reg, &intents, &|_: &str| true, &mut Default::default());
    assert!(r.is_err(), "an unreadable list is no put-back: {r:?}");
    assert_eq!((std::fs::read(&reg).unwrap(), std::fs::read(&intents).unwrap()), before, "both files unchanged");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-23 = B1 RED 4 (N; ruling 5 B1, addendum 2 B1). A row the old tool removed (v0.15.5 reap and down-sock)
/// is back at the next pass when its socket answers: the FULL copy row, without the intent fields, other rows and keys
/// of depts.json kept. A dead missing lane is a visible hold, said once; an owner-deleted lane stays out. Scratch files.
/// f3e6d245: no copy, no put-back.
#[test]
fn a4578_b1_r4_a_row_removed_by_the_old_tool_is_back_next_tick_unless_owner_deleted() {
    use crate::lane_watch::put_back_pass;
    let dir = std::env::temp_dir().join(format!("a5p3-b1r4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    let one = json!({"socket": "/tmp/a5p3/dept-1.sock", "pack_dir": "/tmp/a5p3/p1"});
    std::fs::write(&reg, serde_json::to_vec(&json!({"version": 3, "depts": {"dept-1": one}})).unwrap()).unwrap();
    let rec = |n: &str, intent: &str, g: u64| json!({"socket": format!("/tmp/a5p3/{n}.sock"), "pack_dir": format!("/tmp/a5p3/{n}"),
        "account_dir": format!("/tmp/a5p3/acct-{n}"), "team_proposal_id": format!("tp-{n}"), "intent": intent, "since": 1,
        "by": "owner", "generation": g});
    let copy = json!({"version": 1, "lanes": {"dept-1": rec("dept-1", "running", 1), "dept-9": rec("dept-9", "running", 2),
        "dept-8": rec("dept-8", "running", 1), "dept-7": rec("dept-7", "deleted", 3)}});
    std::fs::write(&intents, serde_json::to_vec(&copy).unwrap()).unwrap();
    let answers = |n: &str| n == "dept-9" || n == "dept-7";
    let mut noticed = std::collections::HashSet::new();
    let notes = put_back_pass(&reg, &intents, &answers, &mut noticed).expect("a readable list");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&reg).unwrap()).unwrap();
    assert_eq!(v["version"], 3, "other keys kept: {v}");
    assert_eq!(v["depts"]["dept-1"], one, "rows present are untouched: {v}");
    let back = &v["depts"]["dept-9"];
    assert_eq!(back["team_proposal_id"], "tp-dept-9", "the full row is back: {v}");
    assert_eq!(back["account_dir"], "/tmp/a5p3/acct-dept-9", "{v}");
    for k in ["intent", "since", "by", "generation"] {
        assert!(back.get(k).is_none(), "the intent field {k} went into the list: {v}");
    }
    assert!(v["depts"].get("dept-7").is_none(), "an owner-deleted lane stays out, even when it answers: {v}");
    assert!(v["depts"].get("dept-8").is_none(), "a dead missing lane is held, not put back: {v}");
    assert_eq!(notes.iter().filter(|t| t.contains("department dept-8 is not in the list any more: start or delete?")).count(), 1, "{notes:?}");
    let again = put_back_pass(&reg, &intents, &answers, &mut noticed).expect("a readable list");
    assert!(again.is_empty(), "one notice, not one per pass: {again:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-28 = S9-g (N; ruling 4 point 7, A5 order C2). A lane that answers but whose roster cannot be read is said
/// once by the base watcher at 30 min: nothing before, once at or after, nothing again while it stays unknown, a new one
/// only after a readable roster in between. Injected clock. f3e6d245: nothing watches it (test_a4578_s9_red.py S9-g skip).
#[test]
fn a4578_s9g_roster_unknown_for_30_min_is_said_once_by_the_base_watcher() {
    let mut r = crate::lane_watch::RosterWatch::default();
    let said: Vec<(u64, bool)> = [(0u64, false), (1_799, false), (1_800, false), (3_600, false), (3_700, true), (3_800, false),
        (5_599, false), (5_600, false)]
        .iter()
        .map(|&(t, known)| (t, r.observe("dept-9", known, 1_000_000 + t).is_some()))
        .collect();
    let at: Vec<u64> = said.iter().filter(|s| s.1).map(|s| s.0).collect();
    assert_eq!(at, [1_800, 5_600], "{said:?}");
    let mut r = crate::lane_watch::RosterWatch::default();
    let _ = r.observe("dept-9", false, 0);
    let t = r.observe("dept-9", false, 1_800).expect("said at 30 min");
    assert!(t.contains("dept-9") && t.contains("30 min"), "{t}");
}

/// RED-A5-P3-M1 (N; HEAD-RULING-A4578-A5-P3-684.md M1). One failed connect is not "down": a living daemon with a full
/// backlog refuses a connect on this Mac, and an old-class lane answers slowly (A4774). Down = ConnectionRefused or
/// NotFound twice, 2 s apart (one pause for the whole look); any other connect error = alive. Refused once, then
/// answering = no start. 1cc01451: stubs.
#[test]
fn a4578_a5_p3_m1_one_failed_connect_is_not_down() {
    use crate::lane_watch::{ask_twice, connect_reply, Reply, Watcher};
    use std::io::ErrorKind::*;
    assert_eq!(connect_reply(ConnectionRefused), Reply::Gone);
    assert_eq!(connect_reply(NotFound), Reply::Gone);
    for k in [WouldBlock, TimedOut, PermissionDenied, ConnectionReset, Other] {
        assert_eq!(connect_reply(k), Reply::Silent, "{k:?} is no proof that nobody is there");
    }
    let names: Vec<String> = ["dept-a", "dept-b", "dept-c"].iter().map(|n| n.to_string()).collect();
    let (mut asked, mut pauses) = (Vec::<String>::new(), 0);
    let r = ask_twice(&names, &mut |n: &str| {
        asked.push(n.to_string());
        match (n, asked.iter().filter(|a| a.as_str() == n).count()) {
            ("dept-a", 1) | ("dept-b", _) => Reply::Gone,
            ("dept-a", _) => Reply::Answer(json!({"pong": true})),
            _ => Reply::Silent,
        }
    }, &mut || pauses += 1);
    assert_eq!(pauses, 1, "one pause for the whole look");
    assert_eq!(r["dept-a"], Reply::Answer(json!({"pong": true})), "refused once, then answering: alive");
    assert_eq!(r["dept-b"], Reply::Gone, "refused twice: down");
    assert_eq!(r["dept-c"], Reply::Silent, "another error: alive");
    assert_eq!(asked.iter().filter(|a| a.as_str() == "dept-c").count(), 1, "asked once: {asked:?}");
    let mut none = 0;
    ask_twice(&names[2..], &mut |_: &str| Reply::Silent, &mut || none += 1);
    assert_eq!(none, 0, "no pause when nobody is Gone");
    let lanes: Vec<_> = names.iter().map(|n| p3_lane(n, r[n] != Reply::Gone, false)).collect();
    let mut started: Vec<String> = Vec::new();
    Watcher::new(Default::default(), 60, 180).tick(0, &lanes, &mut |n: &str| started.push(n.to_string()));
    assert_eq!(started, ["dept-b"], "only the lane refused twice starts");
}

/// RED-A5-P3-M2a (N; ruling P3 M2, ruling 5 B1 "the last check and the act under one lock"). put_back_pass asks the
/// sockets (up to 5 s each) between its read of lane-intent.json and its write; under the lock it reads the intent file
/// again: a record now deleted, gone from the file, or of another generation, is not put back. Here the owner acts inside
/// the answers closure itself. Control: nobody acts = put back. The record that is gone has generation 0, the base's
/// default, so that the generation check alone cannot refuse it (HEAD-RULING-A4578-A5-BUILD1-P3SIZE-684.md C2).
/// 1cc01451: stubs.
#[test]
fn a4578_a5_p3_m2a_an_owner_delete_during_the_put_back_pass_wins() {
    use crate::lane_watch::put_back_pass;
    let dir = std::env::temp_dir().join(format!("a5p3-m2a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    let cases = [(2, Some(("intent", json!("deleted"))), false), (2, Some(("generation", json!(3))), false),
        (0, Some(("record", json!(null))), false), (2, None, true), (0, None, true)];
    for (generation, owner_sets, back) in cases {
        let rec = json!({"socket": "/tmp/a5p3/dept-9.sock", "pack_dir": "/tmp/a5p3/p9", "intent": "running", "since": 1,
            "by": "owner", "generation": generation});
        std::fs::write(&reg, br#"{"version": 3, "depts": {}}"#).unwrap();
        std::fs::write(&intents, serde_json::to_vec(&json!({"version": 1, "lanes": {"dept-9": rec}})).unwrap()).unwrap();
        let answers = |n: &str| {
            if let Some((k, x)) = &owner_sets {
                let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&intents).unwrap()).unwrap();
                match *k {
                    "record" => drop(v["lanes"].as_object_mut().unwrap().remove(n)),
                    _ => v["lanes"][n][*k] = x.clone(),
                }
                std::fs::write(&intents, serde_json::to_vec(&v).unwrap()).unwrap();
            }
            true
        };
        let r = put_back_pass(&reg, &intents, &answers, &mut Default::default());
        assert!(r.is_ok(), "{r:?}");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&reg).unwrap()).unwrap();
        assert_eq!(v["depts"].get("dept-9").is_some(), back, "generation {generation}, the owner set {owner_sets:?} while the base asked: {v}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-M2b (N; ruling P3 M2). The tick's facts can be minutes old (10 s per silent launchctl, 5 s per silent lane),
/// and cys-dept launch writes its row back (reg_upsert): right before a launch both files are read again; not running,
/// another generation or no row = no launch. 1cc01451: stubs.
#[test]
fn a4578_a5_p3_m2b_right_before_the_launch_both_files_are_read_again() {
    use crate::lane_watch::still_wanted;
    let dir = std::env::temp_dir().join(format!("a5p3-m2b-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    let row = json!({"version": 3, "depts": {"dept-9": {"socket": "/tmp/a5p3/dept-9.sock"}}});
    let put = |intent: &str, g: u64| {
        let v = json!({"version": 1, "lanes": {"dept-9": {"intent": intent, "since": 1, "by": "owner", "generation": g}}});
        std::fs::write(&intents, serde_json::to_vec(&v).unwrap()).unwrap();
    };
    std::fs::write(&reg, serde_json::to_vec(&row).unwrap()).unwrap();
    put("running", 2);
    assert!(still_wanted(&reg, &intents, "dept-9", 2), "control: still wanted");
    assert!(!still_wanted(&reg, &intents, "dept-9", 1), "another generation");
    put("stopped", 2);
    assert!(!still_wanted(&reg, &intents, "dept-9", 2), "stopped meanwhile");
    put("deleted", 2);
    assert!(!still_wanted(&reg, &intents, "dept-9", 2), "deleted meanwhile");
    put("running", 2);
    std::fs::write(&reg, br#"{"version": 3, "depts": {}}"#).unwrap();
    assert!(!still_wanted(&reg, &intents, "dept-9", 2), "no row: the launch would write a deleted department back");
    std::fs::write(&reg, serde_json::to_vec(&row).unwrap()).unwrap();
    std::fs::write(&intents, b"{\"version\": 1, \"lanes\": ").unwrap();
    assert!(!still_wanted(&reg, &intents, "dept-9", 2), "an unreadable intent file starts nothing");
    std::fs::write(&intents, br#"{"version": 1, "lanes": {}}"#).unwrap();
    assert!(still_wanted(&reg, &intents, "dept-9", 0), "no record = running, generation 0 (A1)");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-M3 (N; ruling P3 M3). No lock, no write, and never a wait: while another writer holds `<file>.lock` (here
/// the test, as cys-dept's writers do), put_back_pass comes back at once and writes nothing, and the look's seed writes
/// no lane-intent.json (its copy still serves the look); with the locks free the next pass and the next seed write.
/// 1cc01451: stubs.
#[cfg(unix)]
#[test]
fn a4578_a5_p3_m3_no_lock_no_write_and_never_a_wait() {
    use crate::lane_watch::{look_files, put_back_pass};
    use std::os::fd::AsRawFd;
    let dir = std::env::temp_dir().join(format!("a5p3-m3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    std::fs::write(&reg, br#"{"version": 3, "depts": {"dept-1": {"socket": "/tmp/a5p3/dept-1.sock"}}}"#).unwrap();
    let copy = json!({"version": 1, "lanes": {"dept-9": {"socket": "/tmp/a5p3/dept-9.sock", "intent": "running", "since": 1,
        "by": "base", "generation": 1}}});
    std::fs::write(&intents, serde_json::to_vec(&copy).unwrap()).unwrap();
    let held = |p: &std::path::Path| {
        let f = std::fs::OpenOptions::new().create(true).append(true).open(format!("{}.lock", p.display())).unwrap();
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) }, 0, "the test takes the writers' lock");
        f
    };
    let before = (std::fs::read(&reg).unwrap(), std::fs::read(&intents).unwrap());
    let locks = (held(&reg), held(&intents));
    let (tx, rx) = std::sync::mpsc::channel();
    let (r2, i2) = (reg.clone(), intents.clone());
    std::thread::spawn(move || {
        let _ = put_back_pass(&r2, &i2, &|_: &str| true, &mut Default::default());
        let _ = tx.send(look_files(&r2, &i2, 1000).map(|(_, c)| c.contains_key("dept-1")));
    });
    let seen = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("no wait on a held lock");
    assert_eq!(seen, Ok(true), "the seed's copy still serves the look");
    assert_eq!((std::fs::read(&reg).unwrap(), std::fs::read(&intents).unwrap()), before, "no lock, no write");
    drop(locks);
    put_back_pass(&reg, &intents, &|_: &str| true, &mut Default::default()).expect("a readable list");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&reg).unwrap()).unwrap();
    assert!(v["depts"]["dept-9"].is_object(), "locks free: put back: {v}");
    look_files(&reg, &intents, 1000).expect("both readable");
    let c: serde_json::Value = serde_json::from_slice(&std::fs::read(&intents).unwrap()).unwrap();
    assert!(c["lanes"]["dept-1"].is_object(), "locks free: the seed writes: {c}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-M4 (N; ruling P3 M4). Never silently off: an unreadable lane-intent.json (or depts.json) gives the look no
/// lanes (an owner-stopped lane must not start) and the file is left alone, but it is said: one line when it begins (and
/// when its reason changes), one when it ends, not one per look. 1cc01451: stubs.
#[test]
fn a4578_a5_p3_m4_an_unreadable_intent_file_starts_nothing_and_is_said_once() {
    use crate::lane_watch::{blind_line, look_files};
    let dir = std::env::temp_dir().join(format!("a5p3-m4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    let good = br#"{"version": 3, "depts": {"dept-9": {"socket": "/tmp/a5p3/dept-9.sock"}}}"#;
    std::fs::write(&reg, good).unwrap();
    std::fs::write(&intents, b"{\"version\": 1, \"lanes\": ").unwrap();
    let before = std::fs::read(&intents).unwrap();
    let r = look_files(&reg, &intents, 1000);
    assert_eq!(r.as_ref().err(), Some(&"lane-intent.json cannot be read"), "no lanes for the look: {:?}", r.as_ref().ok());
    assert_eq!(std::fs::read(&intents).unwrap(), before, "left alone");
    let mut was = None;
    let first = blind_line(&mut was, r.err()).expect("said when it begins");
    assert!(first.contains("lane-intent.json cannot be read") && first.contains("not started"), "{first}");
    assert_eq!(blind_line(&mut was, Some("lane-intent.json cannot be read")), None, "once, not at every look");
    std::fs::write(&reg, b"{\"depts\": ").unwrap();
    let why = look_files(&reg, &intents, 1000).err();
    assert_eq!(why, Some("the department list cannot be read"));
    assert!(blind_line(&mut was, why).is_some_and(|t| t.contains("the department list cannot be read")), "a new reason is said");
    std::fs::write(&reg, good).unwrap();
    std::fs::write(&intents, br#"{"version": 1, "lanes": {}}"#).unwrap();
    assert!(look_files(&reg, &intents, 1000).is_ok(), "both readable again");
    assert!(blind_line(&mut was, None).is_some(), "said when it ends");
    assert_eq!(blind_line(&mut was, None), None, "and then quiet");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-M5 (N; ruling P3 M5). The copy is the row: a key the owner removed from a row (account_dir) leaves the copy
/// too, or a put-back would bring it back and the lane could start on an old login folder. Copy = the row's keys exactly
/// plus the four intent fields (kept); a new row gets running, by the base, generation 0; a record whose row is gone
/// stays (the put-back source). 1cc01451: stubs.
#[test]
fn a4578_a5_p3_m5_the_copy_is_the_row() {
    use crate::lane_watch::look_files;
    let dir = std::env::temp_dir().join(format!("a5p3-m5-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (reg, intents) = (dir.join("depts.json"), dir.join("lane-intent.json"));
    let nine = json!({"socket": "/tmp/a5p3/dept-9.sock", "pack_dir": "/tmp/a5p3/p9"});
    let one = json!({"socket": "/tmp/a5p3/dept-1.sock", "pack_dir": "/tmp/a5p3/p1", "account_dir": "/tmp/a5p3/acct-1"});
    std::fs::write(&reg, serde_json::to_vec(&json!({"version": 3, "depts": {"dept-9": nine, "dept-1": one}})).unwrap()).unwrap();
    let seven = json!({"socket": "/tmp/a5p3/dept-7.sock", "intent": "running", "since": 3, "by": "base", "generation": 1});
    let old9 = json!({"socket": "/tmp/a5p3/dept-9.sock", "pack_dir": "/tmp/a5p3/p9", "account_dir": "/tmp/a5p3/old-login",
        "team_proposal_id": "tp-9", "intent": "stopped", "since": 5, "by": "owner", "generation": 4});
    std::fs::write(&intents, serde_json::to_vec(&json!({"version": 1, "lanes": {"dept-9": old9, "dept-7": seven.clone()}})).unwrap())
        .unwrap();
    let (rows, copy) = look_files(&reg, &intents, 1000).expect("both readable");
    assert_eq!(rows.len(), 2);
    let want9 = json!({"socket": "/tmp/a5p3/dept-9.sock", "pack_dir": "/tmp/a5p3/p9", "intent": "stopped", "since": 5,
        "by": "owner", "generation": 4});
    assert_eq!(copy["dept-9"], want9, "the keys the owner removed left the copy; his intent stayed");
    let want1 = json!({"socket": "/tmp/a5p3/dept-1.sock", "pack_dir": "/tmp/a5p3/p1", "account_dir": "/tmp/a5p3/acct-1",
        "intent": "running", "since": 1000, "by": "base", "generation": 0});
    assert_eq!(copy["dept-1"], want1, "a new row: running, by the base, generation 0");
    let disk: serde_json::Value = serde_json::from_slice(&std::fs::read(&intents).unwrap()).unwrap();
    assert_eq!((&disk["lanes"]["dept-9"], &disk["lanes"]["dept-1"]), (&want9, &want1), "written: {disk}");
    assert_eq!(disk["lanes"]["dept-7"], seven, "a record whose row is gone stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RED-A5-P3-Q2a (N; ruling P3 Q2 a + b). The lanes held after three crashes in 30 min (the base gives the owner ONE
/// notice for each and lists them in lane_notes): held from the look that gives up, across looks, until the lane answers
/// again (an owner retry). 1cc01451: stubs.
#[test]
fn a4578_a5_p3_q2_given_up_lists_a_lane_held_after_three_crashes_until_it_answers() {
    use crate::lane_watch::{Budget, Watcher};
    let now = 100_000u64;
    let mut b = std::collections::BTreeMap::new();
    b.insert("dept-9".to_string(), Budget { restarts: vec![now - 1500, now - 1000, now - 500], alerted: false });
    let mut w = Watcher::new(b, 60, 180);
    assert!(w.given_up().is_empty(), "before any look");
    let down = [p3_lane("dept-9", false, false), p3_lane("dept-8", true, true)];
    w.tick(now, &down, &mut |_: &str| {});
    assert_eq!(w.given_up(), ["dept-9"]);
    w.tick(now + 30, &down, &mut |_: &str| {});
    assert_eq!(w.given_up(), ["dept-9"], "held across looks");
    w.tick(now + 60, &[p3_lane("dept-9", true, true)], &mut |_: &str| {});
    assert!(w.given_up().is_empty(), "it answers again: no longer held");
}

/// RED-A5-P3-R7 (N, macOS; P2-FINAL ruling R7, same family as R2, for a start that is NOT the job). After a stop
/// (rotate), the new start asks `launchctl print`, gets no answer in 10 s while the gui domain answers: unknown = join.
/// A join resting on an unreadable answer waits 10 s at most, then asks again inside B(N): the label is not loaded now,
/// so the start hands off and ends with 0 inside B(N). f3e6d245: the join waits the whole B(N) for a lane nobody
/// started and ends with 1.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p3_r7_a_join_on_a_silent_launchctl_asks_again_after_10_s_and_hands_off() {
    let l = A5Lane::new("r7");
    let o = l.run(&l.sock, &[("A5_HANG_PRINT_ONCE", "1"), ("A5_RC_PRINT", "113"), ("CYS_DEPT_READY_SECS", "45")]);
    assert_eq!(outcome(&o), (Some("exit"), Some(0)), "{o}\n{:?}", l.marks());
    assert!(o["ms"].as_u64().is_some_and(|ms| ms < 45_000), "inside B(N): {o}");
    assert_eq!((l.count("launchctl bootstrap"), l.count("launchctl kickstart")), (1, 1), "handed off: {:?}", l.marks());
    let label = l.marks().iter().filter(|m| m.starts_with("launchctl print gui/") && m.matches('/').count() >= 2).count();
    assert!(label >= 2, "the label was asked again after the silent answer: {:?}", l.marks());
}

/// RED-A5-P3-R8 (N, macOS; P2-FINAL ruling R8: the line must be true). The lane's own job (XPC_SERVICE_NAME = its label,
/// parent launchd) with a department list that is there but cannot be read listens and says only that the list cannot be
/// read: it IS the service, so "runs without its own macOS service ... may be refused" would be false (P3 shows this line
/// to the owner as start_notice). A start that is not the job keeps the A4 line (control). f3e6d245: the job prints the
/// A4 line, because the gate returns before it knows whether it is the service.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_p3_r8_the_job_with_an_unreadable_list_says_only_that_the_list_cannot_be_read() {
    let l = A5Lane::new("r8");
    std::fs::write(l.home.join(".cys/depts.json"), b"{\"depts\": {\"dept-9\": ").expect("a list torn mid-write");
    let lane = format!("{}.dept-9", cys::launchd::LAUNCHD_LABEL);
    let o = l.run(&l.sock, &[("A5_ORPHAN", "1"), ("XPC_SERVICE_NAME", lane.as_str())]);
    assert_eq!(o["ppid"], 1, "the child was not re-parented to launchd: {o}");
    assert_eq!(o["kind"], "notice", "the job listens with the line: {o}");
    let line = o["line"].as_str().unwrap_or_default();
    assert!(line.contains("the department list cannot be read"), "{o}");
    assert!(!line.contains("without its own macOS service"), "the job says it runs without its service: {o}");
    assert!(l.marks().is_empty(), "{:?}", l.marks());
    let o = l.run(&l.sock, &[]);
    assert!(o["line"].as_str().unwrap_or_default().contains("without its own macOS service"), "control, not the job: {o}");
}

/// The CR-4 child: the base watcher loop of this test binary under the scratch HOME for A5_WATCH_SECS seconds.
#[cfg(unix)]
#[test]
#[ignore = "child of a4578_cr4: runs only when A5_WATCH_CHILD=1"]
fn a4578_a5_watch_child() {
    if std::env::var("A5_WATCH_CHILD").as_deref() != Ok("1") {
        return;
    }
    let secs = std::env::var("A5_WATCH_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    crate::lane_watch::run_watch_for(&cys::home_dir(), secs, &|t: &str| eprintln!("A5 NOTIFY {t}"));
}

/// RED-A5-P3-20 = R-CR-4, D form (m1; addendum 1 1.1, ruling 4 point 2). A registered lane crashes and no client is
/// running: the base watcher alone starts it again. Scratch base and lane: the watcher runs in a child copy of the test
/// binary (pauses scaled by CYS_A5_WATCH_SCALE = 0.1, debug only); its starter is the pack's `cys-dept launch <lane>`, here
/// a fake that only marks the call and lets the in-test lane serve (adaptation of the RED list's "the fake launchctl's
/// kickstart starts the scratch lane": the watcher starts lanes through cys-dept launch on every OS, which on macOS hands
/// off to the lane's service). Expected: the first look starts the down lane at once, not counted; after the crash it is
/// started again after the scaled pause and that restart is counted in lane-budget.json. f3e6d245: no watcher.
/// Timing (head ruling P3D-JOB1-R3B, margins under 10 s): scale 0.1 (was 0.01, where the watcher had 1 s real to see the
/// lane answer: its seat bound 1.8 s, its ready bound 2.1 s; a miss books an M2 crash and two restarts). Now a look per 1 s
/// while the start runs, seat bound 18 s, ready bound B(N) + 30 = 21 s: the lane crashes only after a look was answered
/// (INT3 R5; was a fixed 10 s, ~10 looks); a pause of 3 s, a look per 3 s, so the second launch ~3-7 s after the crash. Each launch wait is bounded at
/// 60 s (the first includes the watcher child's own start), the lane's readiness at 21 s (the ready bound; codex m1), the
/// crash once its look was answered (INT3 R5: the lane answered `org.status`, at most 15 s, in place of a 10 s pause); the watcher
/// lives 160 s (> 60 + 21 + 15 + 60).
#[cfg(unix)]
#[test]
fn a4578_cr4_a_crashed_registered_lane_is_recovered_by_the_base_with_no_clients() {
    use std::os::unix::fs::PermissionsExt;
    let root = PathBuf::from(format!("/tmp/.a5w-cr4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (bin, home, marks, serve) = (root.join("bin"), root.join("h"), root.join("marks"), root.join("serve-now"));
    let packbin = home.join(".cys/pack/bin");
    for d in [&bin, &packbin, &home.join(".local/state/cys")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let sock = root.join("l9.sock");
    let row = json!({"socket": sock, "pack_dir": home.join(".cys/pack-dept-dept-9"), "role": "dept-master"});
    std::fs::write(home.join(".cys/depts.json"), serde_json::to_vec(&json!({"depts": {"dept-9": row}})).unwrap()).unwrap();
    let fakes = [(packbin.join("cys-dept"), format!("#!/bin/sh\necho \"cys-dept $*\" >> '{}'\n: > '{}'\nexit 0\n", marks.display(), serve.display())),
                 (bin.join("launchctl"), "#!/bin/sh\necho 'Could not find service' >&2\nexit 113\n".to_string())];
    for (p, text) in fakes {
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut lane = Some(A5Answer::start(&sock, Some(serve.clone())));
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["a4578_red_tests::a4578_a5_watch_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("HOME", &home)
        .env("TMPDIR", &root)
        .env("CYS_DEPTS_JSON", home.join(".cys/depts.json"))
        .env("CYS_A5_WATCH_SCALE", "0.1")
        .env("A5_WATCH_CHILD", "1")
        .env("A5_WATCH_SECS", "160")
        .stdin(std::process::Stdio::null())
        .spawn()
        .expect("spawn the watcher child");
    let launches = || std::fs::read_to_string(&marks).unwrap_or_default().lines().filter(|l| *l == "cys-dept launch dept-9").count();
    let wait = |n: usize| (0..1200).any(|_| { std::thread::sleep(Duration::from_millis(50)); launches() >= n });
    let first = wait(1);
    let up = first && (0..420).any(|_| { std::thread::sleep(Duration::from_millis(50)); std::os::unix::net::UnixStream::connect(&sock).is_ok() });
    // the watcher has seen the lane answer: its look (org.status) got a reply, so a later look finds it down AFTER it answered
    let answered = lane.as_ref().map(|l| l.answered.clone()).unwrap();
    let looked = || answered.lock().unwrap().iter().any(|m| m == "org.status");
    let until = std::time::Instant::now() + Duration::from_secs(15);
    while up && !looked() && std::time::Instant::now() < until { // wallclock: guard the watcher looks every 1 s; the bound only ends a wait for a look that never comes, checked below
        std::thread::sleep(Duration::from_millis(20));
    }
    let seen = looked();
    drop(lane.take()); // the lane crashes
    let _ = std::fs::remove_file(&serve);
    let _ = std::fs::remove_file(&sock);
    lane = Some(A5Answer::start(&sock, Some(serve.clone())));
    let second = wait(2);
    let budget = std::fs::read_to_string(home.join(".local/state/cys/lane-budget.json")).unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    drop(lane);
    let _ = std::fs::remove_dir_all(&root);
    assert!(first && up, "the first look did not start the down lane (launches {})", launches()); // wallclock: guard first and up come from waits that end on their event (a launch: 60 s; the socket: 21 s, the product's ready bound); the 50 ms is their poll
    assert!(seen, "the watcher's look (org.status) never reached the lane before the crash");
    assert!(second, "the crashed lane was not started again by the base alone");
    let b: serde_json::Value = serde_json::from_str(&budget).unwrap_or_default();
    assert_eq!(b["dept-9"]["restarts"].as_array().map(Vec::len), Some(1), "one counted restart: {budget}");
}

/// The fake lane stops when it is dropped, also in the moment in which its "serve now" file has just appeared and its socket is not there
/// yet (head 712, TO-719-CR4A; it held a job for 25 minutes on 2026-12-20, A5816/p2-green/HANG-cr4a). 20 rounds, each dropped while the
/// lane's thread sleeps between two looks for the file. 494dfa125: the one knock finds no socket, the thread binds it afterwards and waits
/// for ever. The drop runs on a thread of its own, so this test fails and does not hang.
#[cfg(unix)]
#[test]
fn a5816_k1_the_fake_lane_stops_when_it_is_dropped_before_its_socket_is_there() {
    let root = PathBuf::from(format!("/tmp/.a5w-k1rig-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (done, rounds) = std::sync::mpsc::channel();
    let dir = root.clone();
    std::thread::spawn(move || {
        for n in 0..20 {
            let file = dir.join(format!("serve-{n}"));
            let lane = A5Answer::start(&dir.join(format!("{n}.sock")), Some(file.clone()));
            std::thread::sleep(Duration::from_millis(50));
            std::fs::write(&file, "").unwrap();
            drop(lane);
            let _ = done.send(n);
        }
    });
    for n in 0..20 {
        let got = rounds.recv_timeout(Duration::from_secs(15));
        assert_eq!(got, Ok(n), "round {n}: the dropped lane did not stop"); // wallclock: guard 15 s only ends a wait for a drop that never returns
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The CR-1 rig's lane job: a socket that answers until the job is killed (run by launchd under a throwaway label).
#[cfg(target_os = "macos")]
#[test]
#[ignore = "child of a4578_cr1 (the launchd job): runs only when A5_RIG_LANE=1"]
fn a4578_a5_rig_lane_child() {
    if std::env::var("A5_RIG_LANE").as_deref() != Ok("1") {
        return;
    }
    let _answer = A5Answer::start(Path::new(&std::env::var("A5_RIG_SOCK").expect("A5_RIG_SOCK")), None);
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

/// RED-A5-P3-19 = R-CR-1 (N, macOS RIG ONLY: a line to the head before each run; throwaway label com.cysjavis.test.cr1-<pid>,
/// scratch HOME, real launchd; addendum 1 1.1, A6, ruling 4 point 2). A lane job with RunAtLoad and KeepAlive false is
/// killed four times; the base watcher (child, pauses scaled by CYS_A5_WATCH_SCALE) starts it again after the pause the
/// first three times, through cys-dept launch, here a fake that kickstarts the throwaway label; after the fourth kill
/// inside 30 min it stays down and the watcher says "crashed 3 times in 30 min" once. f3e6d245: nobody restarts it.
/// Timing (head rulings P3D-RIG-RESULT 3a-3e, RIGFIX-R1): a job is killed 11 s after its socket's first answer, so
/// launchd's own 10 s throttle (real time; the plist keeps launchd's default, as render_lane_plist does) defers no start and
/// the watcher has seen the lane up. Scale 0.1: window 1800 -> 180 s, pauses 30/120/600 -> 3/12/60 s, a look every 3 s
/// (1 s while a start runs; +0.2 s re-ask). Course (an answer ~0.1 s after the pid): start 0 (uncounted) ~1 s, killed
/// ~12.1 s; restart 1 ~16.6 s, killed ~27.7 s; restart 2 ~41.8 s, killed ~52.9 s; restart 3 ~115 s, fourth kill ~126.2 s,
/// give-up at the next look ~127.4 s; the 35 s stays-down watch ends ~161.2 s. Restart 1 to the give-up ~111 s, to the end
/// of the watch ~145 s: inside one 180 s window (~35 s to spare). "Stays down" (RIGFIX-R1 m3): an unreadable launchctl
/// answer is unknown, never down; it needs a readable "loaded, no pid" at the end (asked again up to 30 s more), no pid
/// but the killed one in between, and at least 10 readable answers.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "macOS rig (launchd, throwaway label): a line to the head before each run"]
fn a4578_cr1_rig_a_killed_lane_comes_back_after_the_pause_and_the_fourth_stays_down() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    let (uid, pid) = (unsafe { libc::getuid() }, std::process::id());
    let label = format!("com.cysjavis.test.cr1-{pid}");
    let target = format!("gui/{uid}/{label}");
    let root = PathBuf::from(format!("/tmp/.a5w-cr1-{pid}"));
    let _ = std::fs::remove_dir_all(&root);
    let (home, packbin, sock) = (root.join("h"), root.join("h/.cys/pack/bin"), root.join("l1.sock"));
    for d in [&packbin, &home.join(".local/state/cys")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let row = json!({"socket": sock, "pack_dir": home.join(".cys/pack-dept-cr1"), "role": "dept-master"});
    std::fs::write(home.join(".cys/depts.json"), serde_json::to_vec(&json!({"depts": {"cr1": row}})).unwrap()).unwrap();
    let fake = format!("#!/bin/sh\n/bin/launchctl kickstart '{target}'\n");
    std::fs::write(packbin.join("cys-dept"), fake).unwrap();
    std::fs::set_permissions(packbin.join("cys-dept"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let exe = std::env::current_exe().unwrap();
    let plist = root.join(format!("{label}.plist"));
    std::fs::write(&plist, format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
        \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>{label}</string>\
        <key>ProgramArguments</key><array><string>{}</string><string>a4578_red_tests::a4578_a5_rig_lane_child</string>\
        <string>--exact</string><string>--ignored</string></array><key>EnvironmentVariables</key><dict><key>A5_RIG_LANE</key>\
        <string>1</string><key>A5_RIG_SOCK</key><string>{}</string></dict><key>RunAtLoad</key><false/><key>KeepAlive</key>\
        <false/></dict></plist>\n", exe.display(), sock.display())).unwrap();
    let boot = std::process::Command::new("/bin/launchctl").args(["bootstrap", &format!("gui/{uid}")]).arg(&plist).output();
    let why = boot.as_ref().map_or_else(|e| e.to_string(), |o| {
        format!("{}: {}{}", o.status, String::from_utf8_lossy(&o.stderr).trim(), String::from_utf8_lossy(&o.stdout).trim())
    });
    assert!(boot.is_ok_and(|o| o.status.success()), "bootstrap of the throwaway label failed: {why}");
    use cys::launchd::LabelReply;
    let job = || cys::launchd::label_reply(cys::launchd::launchctl(&["print", target.as_str()], 10));
    let job_pid = || match job() {
        LabelReply::Loaded { pid } => pid,
        _ => None,
    };
    let mut watcher = std::process::Command::new(&exe)
        .args(["a4578_red_tests::a4578_a5_watch_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &home)
        .env("CYS_DEPTS_JSON", home.join(".cys/depts.json"))
        .env("CYS_A5_WATCH_SCALE", "0.1")
        .env("CYS_A5_TEST_LABEL", &label)
        .env("A5_WATCH_CHILD", "1")
        .env("A5_WATCH_SECS", "700") // longer than this row can take: 4 x (120 + 11) + 35 + 30 = 589 s
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn the watcher child");
    let t0 = std::time::Instant::now();
    let answered = || {
        let Ok(mut s) = std::os::unix::net::UnixStream::connect(&sock) else { return false };
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        writeln!(s, "{}", json!({"id": 1, "method": "system.ping"})).is_ok()
            && BufReader::new(&s).lines().next().is_some_and(|l| l.is_ok_and(|l| l.contains("pong")))
    };
    let (mut back, mut times, mut last) = (Vec::new(), Vec::new(), None);
    for kill in 1..=4 { // wallclock: guard each wait ends on the event (a new pid that answers), bounded at 120 s = twice the longest scaled pause; the 11 s before a kill is a lower bound (launchd's 10 s throttle)
        // up = a new pid (not the one just killed) whose socket answers, within 120 s
        let (wait, mut seen, mut said) = (std::time::Instant::now(), None, None);
        while said.is_none() && wait.elapsed() < Duration::from_secs(120) {
            std::thread::sleep(Duration::from_millis(100));
            if seen.is_none() {
                seen = job_pid().filter(|&p| Some(p) != last).map(|p| (p, t0.elapsed()));
            } else if answered() {
                said = Some(t0.elapsed());
            }
        }
        let (Some((p, born)), Some(said)) = (seen, said) else {
            let what = seen.map_or("no pid".to_string(), |(p, at)| format!("pid {p} seen {:.1} s, no answer", at.as_secs_f64()));
            times.push(format!("job {kill}: {what} by {:.1} s", t0.elapsed().as_secs_f64()));
            back.push(false);
            break;
        };
        back.push(true);
        if let Some(rest) = (said + Duration::from_secs(11)).checked_sub(t0.elapsed()) {
            std::thread::sleep(rest);
        }
        if job_pid() != Some(p) { // a second look: in these 11 s the job may have ended and its number gone to another program
            times.push(format!("job {kill}: launchd does not give pid {p} any more, nothing was killed"));
            back.push(false);
            break;
        }
        let at = t0.elapsed();
        let killed = match unsafe { libc::kill(p as libc::pid_t, libc::SIGKILL) } {
            0 => "ok".to_string(),
            _ => std::io::Error::last_os_error().to_string(),
        };
        last = Some(p);
        times.push(format!("job {kill}: pid {p} seen {:.1} s, answered {:.1} s, kill at {:.1} s: {killed}", born.as_secs_f64(),
            said.as_secs_f64(), at.as_secs_f64()));
    }
    let quiet = std::time::Instant::now();
    let (mut readable, mut unknown, mut other, mut end) = (0u32, 0u32, None, None);
    while other.is_none() && quiet.elapsed() < Duration::from_secs(65) {
        std::thread::sleep(Duration::from_millis(200));
        let r = job();
        match r {
            LabelReply::Unreadable => unknown += 1,
            LabelReply::Loaded { pid: Some(p) } if Some(p) != last => other = Some((p, t0.elapsed())),
            _ => readable += 1,
        }
        if quiet.elapsed() >= Duration::from_secs(35) && !matches!(r, LabelReply::Unreadable) {
            end = Some(r);
            break;
        }
    }
    let down = match (other, end) {
        (Some((p, at)), _) => Err(format!("a new pid {p} at {:.1} s", at.as_secs_f64())),
        (None, None) => Err(format!("no readable launchctl answer at the end of 35 s (+30 s); unknown {unknown}")),
        (None, Some(r)) if !matches!(r, LabelReply::Loaded { pid: None }) => Err(format!("the last readable answer is {r:?}, not loaded with no pid")),
        _ if readable < 10 => Err(format!("too few readable launchctl answers: {readable} (unknown {unknown})")),
        _ => Ok(()),
    };
    times.push(format!("stays down: readable {readable}, unknown {unknown}, end {end:?}, verdict {down:?}"));
    let _ = watcher.kill();
    let out = watcher.wait_with_output().map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
    let budget = std::fs::read_to_string(home.join(".local/state/cys/lane-budget.json")).unwrap_or_default();
    let _ = std::process::Command::new("/bin/launchctl").args(["bootout", target.as_str()]).status();
    let _ = std::fs::remove_dir_all(&root);
    let out = out.unwrap_or_default();
    let why = format!("times after the watcher began: {times:?}\nlane-budget.json: {budget}\nwatcher output:\n{out}");
    assert_eq!(back, [true, true, true, true], "the job was not up before each kill (first start + 3 restarts)\n{why}");
    assert!(down.is_ok(), "the fourth crash in 30 min got a restart, or staying down was not shown\n{why}");
    assert_eq!(out.matches("lane cr1 crashed 3 times in 30 min").count(), 1, "one alert:\n{out}");
}
