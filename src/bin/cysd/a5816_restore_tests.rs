//! A5816 / CEO A5818 + A5829 RED tests - seats that come back empty (ticket round/tickets-0156/TICKET-A5816-RESTORE-710.md,
//! size page round/_evidence/A5816/RESTORE-SIZE.md, head 712's words (i)-(iii)). Written BEFORE the product code.
//! Gap 1: ~/.claude-<digits> folders are searched. Gap 2: the seat's own witness (folder + session id, never transcript
//! text), several copies decided by the newest LAST RECORD (never a file time), a null pin takes the witness's session id,
//! the CLI restore paths use the same witness. Gap 4: a failure text after the agent's first screen is no launch failure.
//! (Gap 3 - the re-pin after /resume - and the register-side witness tests live beside the R3-1 tests in handlers.rs.)
//!
//! New items this file names (none exists at 8914abf9, so the cysd test target does not compile until they do: RED by
//! absence, the A4578 convention):
//!   fn crate::governance::launch_witness_of(transcript: &Path, cwd: Option<&str>, observed_at: f64) -> Option<serde_json::Value>
//!   fn crate::governance::b2_last_record_ms(copy: &Path) -> std::io::Result<Option<i64>>
//!   fn cys::restore_resume_target(entry: &serde_json::Value) -> (Option<String>, Option<String>, Option<String>)
//!      (session, login folder, working folder)
//! RED-j (head 712, row j IN): the witness also keeps the seat's top Claude's working folder, read from the process at register,
//! kept only when it is the transcript's own project (its component is the project folder's name).
//!   fn cys::terminal_screen::launch_failure_before_agent(delta_text: &str) -> bool
//! Paths are temp folders. No real login folder, transcript, token or process environment is read.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("cys-a5816-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `<folder>/projects/<component(cwd)>/<sid>.jsonl` holding `lines` (one JSON record per line); returns its path.
fn plant_copy(folder: &Path, cwd: &str, sid: &str, lines: &[Value]) -> PathBuf {
    let dir = folder.join("projects").join(cys::claude_project_component(cwd));
    std::fs::create_dir_all(&dir).expect("projects dir");
    let p = dir.join(format!("{sid}.jsonl"));
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(&p, text).expect("plant copy");
    p
}

fn rec(ts: &str, said: &str) -> Value {
    json!({"type": "assistant", "timestamp": ts, "message": {"content": said}})
}

fn entry(role: &str, cwd: &str, sid: Option<&str>, folder: &Path) -> Value {
    json!({"role": role, "agent": "claude", "agent_bin": "claude", "cwd": cwd, "title": format!("{role}-claude"),
           "session_id": sid, "claude_config_dir": s(folder), "pack_reinject": null, "awakened_at": null})
}

fn write_topology(state: &Path, entries: Vec<Value>) {
    std::fs::create_dir_all(state).expect("state dir");
    let doc = json!({"schema_version": 1, "tombstones_rev": 0, "updated_at": 1_765_000_000.0, "entries": entries,
                     "tombstones": []});
    std::fs::write(state.join("topology.json"), serde_json::to_string_pretty(&doc).expect("json")).expect("topology");
}

fn entries(state: &Path) -> Vec<Value> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(state.join("topology.json")).expect("read")).expect("parse");
    v["entries"].as_array().cloned().unwrap_or_default()
}

fn of_role<'a>(es: &'a [Value], role: &str) -> &'a Value {
    es.iter().find(|e| e["role"] == json!(role)).unwrap_or_else(|| panic!("no record for {role}: {es:?}"))
}

/// The boot step as main.rs runs it: the boot list of `home`, then the migration (no registry).
fn boot(state: &Path, home: &Path, lane: &Path, def: &Path) -> Vec<Value> {
    let (owned, unknown) = crate::governance::b2_boot_folders(home, &home.join("no-depts.json"), &s(lane), &s(def));
    let folders: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    crate::governance::b2_migrate_topology_in(state, &s(lane), &s(def), &folders, &unknown).expect("boot step")
}

struct Rig {
    root: PathBuf,
    home: PathBuf,
    def: PathBuf,
    lane: PathBuf,
    state: PathBuf,
}

fn rig(tag: &str) -> Rig {
    let root = scratch(tag);
    let r = Rig { home: root.join("home"), def: root.join("default"), lane: root.join("lane"), state: root.join("state"), root };
    for f in [&r.home.join(".cys"), &r.def, &r.lane] {
        std::fs::create_dir_all(f).expect("folder");
    }
    r
}

const CWD: &str = "/Users/x/w/a5816";
const S1: &str = "a5816000-0000-4000-8000-000000000001";
const S2: &str = "a5816000-0000-4000-8000-000000000002";

// ───────────────────────────── gap 1: ~/.claude-<digits> ─────────────────────────────

/// RED-G1-1 (D: at 8914abf9 the list has only the lane, the default, ~/.cys/claude*, ~/.claude and account_dirs). Every
/// FOLDER in the home named `.claude-<digits>` is listed; a file, an empty or non-digit suffix, or `.claudeX` is not.
#[test]
fn a5816_g1_boot_list_has_every_home_claude_digits_folder() {
    let r = rig("g1list");
    for d in [".claude-7", ".claude-12", ".claude-x", ".claude-", ".claudeX", ".claude"] {
        std::fs::create_dir_all(r.home.join(d)).expect("folder");
    }
    std::fs::write(r.home.join(".claude-9"), b"a file\n").expect("file");
    let (owned, unknown) = crate::governance::b2_boot_folders(&r.home, &r.root.join("no-depts.json"), &s(&r.lane), &s(&r.def));
    assert!(unknown.is_empty(), "{unknown:?}");
    let homes: Vec<String> = owned
        .iter()
        .filter(|p| p.parent() == Some(r.home.as_path()))
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut want = vec![".claude".to_string(), ".claude-12".to_string(), ".claude-7".to_string()];
    let mut got = homes.clone();
    got.sort();
    want.sort();
    assert_eq!(got, want, "home folders listed: {homes:?}");
}

/// RED-G1-2 (D). The record names the default folder, the only copy lives in ~/.claude-7 (a seat moved there by an old lane
/// line): the boot step follows it. At 8914abf9 the folder is not searched: the record stays and the seat comes back empty.
#[test]
fn a5816_g1_record_follows_its_only_copy_in_a_home_claude_digits_folder() {
    let r = rig("g1follow");
    let moved = r.home.join(".claude-7");
    plant_copy(&moved, CWD, S1, &[rec("2026-12-20T09:00:00.000Z", "hello")]);
    write_topology(&r.state, vec![entry("worker-1", CWD, Some(S1), &r.def)]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    let e = of_role(&es, "worker-1");
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&moved).as_str()), "{e}");
    assert_eq!(e["session_id"].as_str(), Some(S1), "{e}");
    assert_eq!(e["b2_provenance"].as_str(), Some("b2-transcript"), "{e}");
}

// ───────────────────────────── gap 2: the witness, several copies, the null pin ─────────────────────────────

/// RED-G2-1 (N). The witness is the folder and session id read off the registered transcript path
/// `<folder>/projects/<component>/<id>.jsonl`, plus the time it was seen - three keys, never any transcript text. A path of
/// another shape, a relative path or a session id with other characters gives no witness.
#[test]
fn a5816_g2_witness_of_a_transcript_path_is_folder_and_session_id_only() {
    use crate::governance::launch_witness_of;
    let base = std::env::temp_dir().join("a5816-acct");
    let good = base.join("projects").join("-Users-x-w").join(format!("{S1}.jsonl"));
    let w = launch_witness_of(&good, None, 1_765_000_123.5).expect("witness");
    assert_eq!(w, json!({"folder": s(&base), "session_id": S1, "observed_at": 1_765_000_123.5}));
    assert_eq!(w.as_object().map(|m| m.len()), Some(3), "{w}");
    for bad in [
        base.join("history").join("-Users-x-w").join(format!("{S1}.jsonl")), // not under projects/
        base.join("projects").join(format!("{S1}.jsonl")),                  // no project level
        base.join("projects").join("-p").join("a b;c.jsonl"),               // not a session id
        base.join("projects").join("-p").join(format!("{S1}.json")),        // not .jsonl
        PathBuf::from("projects").join("-p").join(format!("{S1}.jsonl")),  // relative
    ] {
        assert_eq!(launch_witness_of(&bad, None, 1.0), None, "{bad:?}");
    }
}

/// RED-G2-2 (D; worker-6's scratch run, row h). A young seat stopped hard before the collector pinned it: its pin is NULL,
/// its witness names the folder and session it really ran. The boot step gives it the witness's session id and folder (it
/// resumes, never "fresh"). At 8914abf9 a null pin is H3 "no session": the lane folder, a fresh start = empty seat.
#[test]
fn a5816_g2_null_pin_takes_the_witness_session_and_folder() {
    let r = rig("g2null");
    let real = r.root.join("acct-real");
    plant_copy(&real, CWD, S1, &[rec("2026-12-20T09:33:25.000Z", "first answer")]);
    let mut e = entry("worker-1", CWD, None, &r.def);
    e["launch_witness"] = json!({"folder": s(&real), "session_id": S1, "observed_at": 1_765_000_000.0});
    write_topology(&r.state, vec![e]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    let e = of_role(&es, "worker-1");
    assert_eq!(e["session_id"].as_str(), Some(S1), "the null pin did not take the witness's session: {e}");
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&real).as_str()), "{e}");
    assert_eq!(entries(&r.state), es, "the decision is on disk");
    // control: the same record without its witness stays a null pin (today's H3 rule)
    let r2 = rig("g2nullctl");
    plant_copy(&real, CWD, S1, &[rec("2026-12-20T09:33:25.000Z", "first answer")]);
    write_topology(&r2.state, vec![entry("worker-1", CWD, None, &r2.def)]);
    let es = boot(&r2.state, &r2.home, &r2.lane, &r2.def);
    assert!(of_role(&es, "worker-1")["session_id"].is_null(), "control: {es:?}");
}

/// RED-G2-3 (N). The pin's file in the witness folder wins over a copy in the recorded folder, even when that copy's last
/// record is newer: the witness is where the seat's own top Claude really wrote (CEO A5818 order (a) before (c)).
#[test]
fn a5816_g2_witness_folder_wins_over_a_newer_copy_in_the_record() {
    let r = rig("g2wins");
    let real = r.root.join("acct-real");
    plant_copy(&real, CWD, S1, &[rec("2026-12-20T08:00:00.000Z", "real")]);
    plant_copy(&r.def, CWD, S1, &[rec("2026-12-20T09:00:00.000Z", "stale twin")]);
    let mut e = entry("worker-1", CWD, Some(S1), &r.def);
    e["launch_witness"] = json!({"folder": s(&real), "session_id": S1, "observed_at": 1_765_000_000.0});
    write_topology(&r.state, vec![e]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    assert_eq!(of_role(&es, "worker-1")["claude_config_dir"].as_str(), Some(s(&real).as_str()), "{es:?}");
}

/// RED-G2-4 (C on the folder decision). A witness of ANOTHER session than the pin is not used: the pin's one copy decides,
/// as today. A witness whose folder no longer holds the file is not used either.
#[test]
fn a5816_g2_witness_of_another_session_or_without_the_file_is_not_used() {
    let r = rig("g2other");
    let real = r.root.join("acct-real");
    plant_copy(&real, CWD, S2, &[rec("2026-12-20T08:00:00.000Z", "other session")]);
    plant_copy(&r.lane, CWD, S1, &[rec("2026-12-20T08:00:00.000Z", "the pin")]);
    let mut a = entry("worker-1", CWD, Some(S1), &r.def);
    a["launch_witness"] = json!({"folder": s(&real), "session_id": S2, "observed_at": 1.0});
    let mut b = entry("worker-2", CWD, Some(S1), &r.def);
    b["launch_witness"] = json!({"folder": s(&r.root.join("gone")), "session_id": S1, "observed_at": 1.0});
    write_topology(&r.state, vec![a]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    assert_eq!(of_role(&es, "worker-1")["claude_config_dir"].as_str(), Some(s(&r.lane).as_str()), "{es:?}");
    assert_eq!(of_role(&es, "worker-1")["session_id"].as_str(), Some(S1), "{es:?}");
    let r2 = rig("g2gone");
    plant_copy(&r2.lane, CWD, S1, &[rec("2026-12-20T08:00:00.000Z", "the pin")]);
    write_topology(&r2.state, vec![b]);
    let es = boot(&r2.state, &r2.home, &r2.lane, &r2.def);
    assert_eq!(of_role(&es, "worker-2")["claude_config_dir"].as_str(), Some(s(&r2.lane).as_str()), "{es:?}");
}

/// RED-G2-5 (D; acceptance row c). Two copies, no witness: the copy whose LAST RECORD is newest wins, although the other
/// copy has the newer file time. The other copy is untouched (bytes and file time). At 8914abf9 two copies = hold.
#[test]
fn a5816_g2_two_copies_follow_the_newest_last_record_not_the_file_time() {
    let r = rig("g2copies");
    let (a, b) = (r.root.join("acct-a"), r.root.join("acct-b"));
    let pb = plant_copy(&b, CWD, S1, &[rec("2026-12-20T08:00:00.000Z", "x"), rec("2026-12-20T11:00:00.000Z", "newest")]);
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::File::options().write(true).open(&pb).and_then(|f| f.set_modified(long_ago)).expect("b's file time");
    let pa = plant_copy(&a, CWD, S1, &[rec("2026-12-20T10:00:00.000Z", "older, written later")]);
    let (before, mt) = (std::fs::read(&pa).expect("a"), std::fs::metadata(&pa).and_then(|m| m.modified()).expect("mtime"));
    assert!(mt > std::fs::metadata(&pb).and_then(|m| m.modified()).expect("mtime b"), "fixture: a has the newer file time");
    let reg = r.root.join("depts.json");
    let doc = json!({"depts": {"d-a": {"account_dir": s(&a)}, "d-b": {"account_dir": s(&b)}}});
    std::fs::write(&reg, doc.to_string()).expect("registry");
    write_topology(&r.state, vec![entry("worker-1", CWD, Some(S1), &r.def)]);
    let (owned, unknown) = crate::governance::b2_boot_folders(&r.home, &reg, &s(&r.lane), &s(&r.def));
    let folders: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let es = crate::governance::b2_migrate_topology_in(&r.state, &s(&r.lane), &s(&r.def), &folders, &unknown).expect("boot");
    let e = of_role(&es, "worker-1");
    assert_eq!(e["claude_config_dir"].as_str(), Some(s(&b).as_str()), "{e}");
    assert_ne!(e["unknown_kept"], json!(true), "{e}");
    assert_eq!(std::fs::read(&pa).expect("a after"), before, "the other copy was changed");
    assert_eq!(std::fs::metadata(&pa).and_then(|m| m.modified()).expect("mtime"), mt, "the other copy's time moved");
}

/// RED-G2-6 (N; acceptance rows e and i1). An equal last record decides nothing new: today's rule (a record off the lane
/// folder is held). An UNREADABLE copy holds the seat even on the lane folder (today: kept on the lane's copy, which may be
/// the older one), and the other seat of the same topology still follows its own copy.
#[cfg(unix)]
#[test]
fn a5816_g2_equal_last_record_is_todays_rule_and_an_unreadable_copy_holds_only_its_seat() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig("g2tie");
    let (a, b) = (r.root.join("acct-a"), r.root.join("acct-b"));
    let reg = r.root.join("depts.json");
    let doc = json!({"depts": {"d-a": {"account_dir": s(&a)}, "d-b": {"account_dir": s(&b)}}});
    std::fs::write(&reg, doc.to_string()).expect("registry");
    let same = [rec("2026-12-20T10:00:00.000Z", "same")];
    plant_copy(&a, CWD, S1, &same);
    plant_copy(&b, CWD, S1, &same);
    let locked = plant_copy(&a, CWD, S2, &[rec("2026-12-20T10:00:00.000Z", "locked")]);
    plant_copy(&r.lane, CWD, S2, &[rec("2026-12-20T09:00:00.000Z", "lane copy")]);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod 000");
    let healthy = "/Users/x/w/healthy";
    plant_copy(&b, healthy, S1, &[rec("2026-12-20T10:00:00.000Z", "healthy")]);
    write_topology(
        &r.state,
        vec![entry("worker-1", CWD, Some(S1), &r.def), entry("worker-2", CWD, Some(S2), &r.lane), entry("worker-3", healthy, Some(S1), &r.def)],
    );
    let (owned, unknown) = crate::governance::b2_boot_folders(&r.home, &reg, &s(&r.lane), &s(&r.def));
    let folders: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let es = crate::governance::b2_migrate_topology_in(&r.state, &s(&r.lane), &s(&r.def), &folders, &unknown).expect("boot");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).expect("chmod back");
    let w1 = of_role(&es, "worker-1");
    assert_eq!((w1["unknown_kept"].clone(), w1["claude_config_dir"].as_str()), (json!(true), Some(s(&r.def).as_str())), "tie: {w1}");
    let w2 = of_role(&es, "worker-2");
    assert_eq!(w2["unknown_kept"], json!(true), "an unreadable copy on the lane folder was not held: {w2}");
    let w3 = of_role(&es, "worker-3");
    assert_eq!((w3["unknown_kept"].clone(), w3["claude_config_dir"].as_str()), (Value::Null, Some(s(&b).as_str())), "{w3}");
}

/// RED-G2-7 (N). The last record is read from the last 256 KiB only, and only its time is returned: a timed record that
/// lies only before the tail gives Ok(None); a torn last line is skipped; a missing copy is an error.
#[test]
fn a5816_g2_last_record_reads_only_the_tail() {
    use crate::governance::b2_last_record_ms;
    let d = scratch("g2tail");
    let ok = d.join("ok.jsonl");
    let pad = format!("{}\n", json!({"type": "summary", "summary": "x".repeat(1000)}));
    let mut t = format!("{}\n", rec("2026-12-20T01:00:00.000Z", "early"));
    t.push_str(&pad.repeat(300));
    t.push_str(&format!("{}\n{}\n{{\"type\":\"assistant\",\"timest", rec("2026-12-20T09:33:25.250Z", "x"), pad.trim_end()));
    std::fs::write(&ok, &t).expect("ok");
    let want = chrono::DateTime::parse_from_rfc3339("2026-12-20T09:33:25.250Z").expect("ts").timestamp_millis();
    assert_eq!(b2_last_record_ms(&ok).expect("readable"), Some(want));
    let old = d.join("old.jsonl");
    let mut t = format!("{}\n", rec("2026-12-20T01:00:00.000Z", "only before the tail"));
    t.push_str(&pad.repeat(300));
    std::fs::write(&old, &t).expect("old");
    assert_eq!(b2_last_record_ms(&old).expect("readable"), None, "read beyond the last 256 KiB");
    assert!(b2_last_record_ms(&d.join("missing.jsonl")).is_err());
}

/// RED-G2-8 (D; the CLI restore paths, daemon not restarted: node-recover cys.rs:26175/26181, cys restore :26588/26590).
/// (session, folder) to resume: a null pin takes the witness; the witness folder wins when it holds the pin's file, and (A7135 B) when
/// neither folder holds it; else the record as today.
#[test]
fn a5816_g2_cli_restore_target_uses_the_witness() {
    let d = scratch("g2cli");
    let (real, recd) = (d.join("acct-real"), d.join("recorded"));
    plant_copy(&real, CWD, S1, &[rec("2026-12-20T09:00:00.000Z", "x")]);
    let wit = |sid: &str, f: &Path| json!({"folder": s(f), "session_id": sid, "observed_at": 1.0});
    let mut e = entry("worker-1", CWD, None, &recd);
    let t = |e: &Value| cys::restore_resume_target(e);
    let here = Some(CWD.to_string());
    assert_eq!(t(&e), (None, Some(s(&recd)), here.clone()), "no witness: today");
    e["launch_witness"] = wit(S1, &real);
    assert_eq!(t(&e), (Some(S1.into()), Some(s(&real)), here.clone()), "null pin");
    e["session_id"] = json!(S1);
    assert_eq!(t(&e), (Some(S1.into()), Some(s(&real)), here.clone()), "pin == witness, file there");
    e["launch_witness"] = wit(S1, &d.join("gone"));
    assert_eq!(t(&e), (Some(S1.into()), Some(s(&d.join("gone"))), here.clone()), "the file in neither folder: the one the seat ran on");
    plant_copy(&recd, CWD, S1, &[rec("2026-12-20T09:00:00.000Z", "x")]);
    assert_eq!(t(&e), (Some(S1.into()), Some(s(&recd)), here.clone()), "the file in the recorded folder");
    e["launch_witness"] = wit(S2, &real);
    assert_eq!(t(&e), (Some(S1.into()), Some(s(&recd)), here.clone()), "witness of another session");
    // row j: the conversation lies in the project of the top Claude's working folder, not of the recorded cwd
    let round = "/Users/x/pack/round";
    plant_copy(&real, round, S2, &[rec("2026-12-20T09:00:00.000Z", "j")]);
    let mut j = entry("supervisor", CWD, Some(S2), &recd);
    j["launch_witness"] = json!({"folder": s(&real), "session_id": S2, "cwd": round, "observed_at": 1.0});
    assert_eq!(t(&j), (Some(S2.into()), Some(s(&real)), Some(round.to_string())), "row j");
    j["launch_witness"]["cwd"] = json!("/Users/x/elsewhere");
    assert_eq!(t(&j), (Some(S2.into()), Some(s(&real)), here.clone()), "row j: no file in that project");
    let src = include_str!("../cys.rs");
    // gemini 1-4J major: the in-seat reconnect types the resume into a pane that stays in the RECORDED folder - a seat whose
    // witness working folder is another one is not reconnected in place but starts fresh there (no --cwd given).
    let restore = crate::a4578_red_tests::code_body(src, "run_restore");
    assert!(restore.contains("let pane_elsewhere = cwd.is_none() && own_cwd.as_deref() != entry[\"cwd\"].as_str();"), "row j pane");
    assert!(restore.contains("let safe = !pane_elsewhere && (cfg!(unix) || windows_reconnect_accepts("), "in-seat only in its folder");
}

// ───────────────────────────── row j: the conversation lies in another project than the recorded cwd ─────────────────────────────

/// RED-J-1 (N). The witness keeps the top Claude's working folder only when its component is the transcript's project folder
/// name (the process and the path agree); otherwise it keeps folder + session id only.
#[test]
fn a5816_j_witness_keeps_the_working_folder_only_when_it_is_the_transcripts_project() {
    use crate::governance::launch_witness_of;
    let round = "/Users/x/pack/round";
    let base = std::env::temp_dir().join("a5816-acct-j");
    let t = base.join("projects").join(cys::claude_project_component(round)).join(format!("{S1}.jsonl"));
    let w = launch_witness_of(&t, Some(round), 2.0).expect("witness");
    assert_eq!(w, json!({"folder": s(&base), "session_id": S1, "cwd": round, "observed_at": 2.0}));
    let w = launch_witness_of(&t, Some("/Users/x/other"), 2.0).expect("witness");
    assert_eq!(w, json!({"folder": s(&base), "session_id": S1, "observed_at": 2.0}), "a working folder of another project");
}

/// RED-J-2 (D; worker-6 correction 5: 4 living seats, e.g. supervisors working in <pack>/round). The record's cwd is the
/// home folder, the conversation lies under the project of the top Claude's working folder: the boot step finds it there
/// and follows its folder; the record's cwd keeps its meaning and the witness stays for the restore. At 8914abf9 only
/// component(recorded cwd) is searched: the record off the lane folder is HELD and the seat does not come back.
#[test]
fn a5816_j_boot_step_looks_in_the_project_of_the_witness_working_folder() {
    let r = rig("j");
    let (real, round) = (r.root.join("acct-real"), "/Users/x/pack/round");
    plant_copy(&real, round, S1, &[rec("2026-12-20T09:00:00.000Z", "supervisor")]);
    let mut e = entry("supervisor", CWD, Some(S1), &r.def);
    e["launch_witness"] = json!({"folder": s(&real), "session_id": S1, "cwd": round, "observed_at": 1.0});
    write_topology(&r.state, vec![e.clone()]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    let got = of_role(&es, "supervisor");
    assert_eq!(got["claude_config_dir"].as_str(), Some(s(&real).as_str()), "{got}");
    assert_ne!(got["unknown_kept"], json!(true), "{got}");
    assert_eq!((got["cwd"].as_str(), &got["launch_witness"]), (Some(CWD), &e["launch_witness"]), "{got}");
    let r2 = rig("jctl"); // control: the witness without its working folder - today's search, held
    e["launch_witness"].as_object_mut().unwrap().remove("cwd");
    write_topology(&r2.state, vec![e]);
    let es = boot(&r2.state, &r2.home, &r2.lane, &r2.def);
    assert_eq!(of_role(&es, "supervisor")["unknown_kept"], json!(true), "control: {es:?}");
}

// ───────────────────────────── gap 4: judge only before the agent's first screen ─────────────────────────────

/// RED-G4-1 (D; acceptance row d). A shell error before the agent's banner fails the start; the same words inside the
/// resumed conversation, after the banner (also a narrow, folded banner), do not. At 8914abf9 the judge reads the whole new
/// output (cys.rs:18990), so every resumed seat whose old conversation shows "command not found" is closed.
#[test]
fn a5816_g4_failure_text_after_the_agent_banner_is_no_launch_failure() {
    use cys::terminal_screen::launch_failure_before_agent as fail;
    assert!(fail("$ claude --resume x\nzsh: command not found: claude\n"));
    assert!(fail("bash: /opt/claude: No such file or directory\n ▐▛███▜▌ Claude Code v2.1.300\n"));
    assert!(!fail("$ claude --resume x\n ▐▛███▜▌ Claude Code v2.1.300\n> run it\n  zsh: command not found: foo\n"));
    assert!(!fail("╭────────────╮\n│ Welcome to Claude │\n│ Code v2.1.300 │\n╰──╯\n bash: x: command not found\n"));
    assert!(!fail("$ claude\n"));
    let body = crate::a4578_red_tests::code_body(include_str!("../cys.rs"), "boot_agent_on_surface");
    assert!(body.contains("launch_failure_before_agent(") && !body.contains("screen_shows_launch_failure(&delta_flat)"), "the judge");
}

// ═════════════════════════════ CEO A5834 / A5840: the pre-update check (u1), the hold after the update (u2), the gate (u3) ═════════════════════════════
// Ticket sections CEO A5834 + CEO A5840; head 712: u1 + u2 + u3 all, in piece 1. New items (none exists at ed33991b8: RED by absence):
//   fn cys::update_listed_seats(topo: &Value, status: &Value) -> (Vec<Value>, Vec<String>)   (listed seats, roles not measured)
//   fn cys::update_listed_line(seat: &Value, hold: bool) -> String; update_listed_line_on(seat, hold, windows) = for a named host
//   fn cys::lane::update_listed_path_in(dir: &Path, socket_path: &Path) -> PathBuf
//   fn crate::governance::b2_migrate_listed_in(state, lane, default, folders, listing_unknown, listed: &[Value]) -> io::Result<Vec<Value>>
//   cys restore-check [--json] [--record]; cys launch-agent ... --resolve-hold --session <id>; the app's listed_seats_gate.

const S3: &str = "a5816000-0000-4000-8000-000000000003";
const S4: &str = "a5816000-0000-4000-8000-000000000004";
const S5: &str = "a5816000-0000-4000-8000-000000000005";

/// A seat row as `org.status` sends it (0.15.5 has the same keys): the statusline reports the seat's own conversation file.
fn row(role: &str, file: &str, source: &str, live_cwd: &str, exited: bool) -> Value {
    json!({"surface_id": 7, "role": role, "cwd": "/Users/x/pane", "live_cwd": live_cwd, "exited": exited,
           "usage": {"source": source, "session_file": file}})
}

fn file_in(folder: &str, cwd: &str, sid: &str) -> String {
    format!("{folder}/projects/{}/{sid}.jsonl", cys::claude_project_component(cwd))
}

/// RED-U1-1. A Claude seat is listed when its statusline file's stem is not the saved pin (or there is no pin); the pin's
/// own file, another agent, a role with no seat row are not; a non-statusline source is "not measured", never a guess. Of
/// two rows of one role the living one counts. The working folder is the one (live first, then the seat's, then the
/// record's) whose project holds the file - none = null, never a guess.
#[test]
fn a5834_u1_listed_seats_are_claude_seats_whose_statusline_file_is_not_the_pin() {
    let f = "/Users/x/.claude-7";
    let saved = json!([
        entry("w1", CWD, Some(S1), Path::new(f)), entry("w2", CWD, Some(S2), Path::new(f)), entry("w3", CWD, None, Path::new(f)),
        {"role": "w4", "agent": "codex", "session_id": S1, "cwd": CWD}, entry("w5", CWD, Some(S1), Path::new(f)),
        entry("w6", CWD, Some(S1), Path::new(f)), entry("w7", CWD, Some(S2), Path::new(f)), entry("w8", "/Users/x/rec", Some(S1), Path::new(f)),
    ]);
    let status = json!({"surfaces": [
        row("w1", &file_in(f, CWD, S1), "statusline", CWD, false),
        row("w2", &file_in(f, CWD, S3), "statusline", "/Users/x/elsewhere", false),
        row("w3", &file_in(f, CWD, S4), "statusline", CWD, false),
        row("w4", &file_in(f, CWD, S3), "statusline", CWD, false),
        row("w6", &file_in(f, CWD, S3), "transcript", CWD, false),
        row("w7", &file_in(f, CWD, S3), "statusline", CWD, true), row("w7", &file_in(f, CWD, S2), "statusline", CWD, false),
        row("w8", &file_in(f, "/Users/x/gone", S3), "statusline", "/Users/x/pane", false),
    ]});
    let (listed, unmeasured) = cys::update_listed_seats(&json!({"saved": saved, "live": []}), &status);
    let roles: Vec<&str> = listed.iter().filter_map(|l| l["role"].as_str()).collect();
    assert_eq!(roles, vec!["w2", "w3", "w8"], "{listed:?}");
    assert_eq!(unmeasured, vec!["w6".to_string()]);
    assert_eq!(listed[0], json!({"role": "w2", "pin": S2, "file": file_in(f, CWD, S3), "cwd": CWD}), "the record's cwd holds the project");
    assert_eq!(listed[1]["pin"], Value::Null, "no pin is listed as none: {}", listed[1]);
    assert_eq!(listed[2]["cwd"], Value::Null, "no folder of that project is known: {}", listed[2]);
}

/// RED-U1-2 (CEO A5834, A5877). Before the update the line names the seat, the pin, its file and the way out: the ONE command
/// with the right conversation id and login folder, to be run only after the restart. cycle-agent, /clear and a saved card do
/// not put a wrong pin right (worker-6's measure), so the line never names them.
#[test]
fn a5834_u1_line_before_the_update_names_the_file_and_the_way_out() {
    let sock = "/Users/x/My Work/dept-5/cysd.sock";
    let seat = json!({"role": "w2", "pin": S2, "file": file_in("/Users/x/.claude-7", CWD, S3), "cwd": CWD, "socket": sock});
    let line = cys::update_listed_line(&seat, false);
    let file = file_in("/Users/x/.claude-7", CWD, S3);
    let after = cys::update_listed_line(&seat, true);
    let cmd = &after[after.find("cys launch-agent").expect("the hold line's command")..];
    assert!(cmd.contains("/.claude-7") && cmd.contains(&format!("--session {S3}")), "the right folder and conversation: {cmd}");
    assert!(cmd.ends_with(&format!(" --socket '{sock}'")), "the seat's own daemon, not the base one a plain terminal reaches: {cmd}");
    let mut open = seat.clone();
    open["cwd"] = json!(null);
    for hold in [false, true] {
        let l = cys::update_listed_line(&open, hold);
        assert!(l.contains("--cwd <FILL IN the full path of the folder this seat works in, project "), "an unknown folder says what to fill in: {l}");
    }
    for want in ["w2", S2, file.as_str(), "kept", "only after it", cmd] {
        assert!(line.contains(want), "the line names {want}: {line}");
    }
    for wrong in ["cycle-agent", "/clear", "save the card"] {
        assert!(!line.contains(wrong), "{wrong} does not put a wrong pin right: {line}");
    }
    assert!(!line.contains('\n'), "one line: {line}");
}

/// RED-U2-1 (CEO A5840 4). After the update the held seat's line names the conversation file and the ONE command that
/// starts it on that conversation: its login folder (the file's), working folder and session id, every path quoted.
/// "Does not resume" never reads as "lost": the file is said to be kept.
#[test]
fn a5834_u2_hold_line_names_the_conversation_file_and_the_one_command() {
    let file = file_in("/Users/x/Mobile Documents/.claude-7", "/Users/x/My Work", S3);
    let seat = json!({"role": "w2", "pin": S2, "file": file, "cwd": "/Users/x/My Work"});
    let line = cys::update_listed_line(&seat, true);
    let cmd = format!("cys launch-agent --role w2 --agent claude --resolve-hold --config-dir '/Users/x/Mobile Documents/.claude-7' \
                       --cwd '/Users/x/My Work' --session {S3}");
    assert!(line.contains(&file) && line.contains(&cmd) && line.contains("kept"), "{line}");
    assert!(!line.contains('\n'), "one line: {line}");
    let unknown = cys::update_listed_line(&json!({"role": "w2", "pin": null, "file": file, "cwd": null}), true);
    assert!(unknown.contains("--cwd <") && unknown.contains(&format!("--session {S3}")), "an unknown folder is said, not guessed: {unknown}");
}

/// RED-U2-5 (head 712, 12-20). The line is quoted for the shell of the computer it is built on: PowerShell on Windows (an
/// apostrophe is doubled), a Unix shell elsewhere. A user's folder may hold an apostrophe. The PowerShell half is the text only.
#[test]
fn a5834_u2_line_quotes_paths_for_the_shell_of_its_host() {
    let (folder, cwd, sock) = ("/Users/x/O'Brien/.claude-7", "/Users/x/O'Brien/My Work", "/Users/x/O'Brien/run/cys.sock");
    let seat = json!({"role": "w2", "pin": S2, "file": file_in(folder, cwd, S3), "cwd": cwd, "socket": sock});
    let mut wrong = Vec::new();
    for hold in [true, false] {
        for (windows, q) in [(false, r"'\''"), (true, "''")] {
            let line = cys::update_listed_line_on(&seat, hold, windows);
            for (flag, path) in [("--config-dir", folder), ("--cwd", cwd), ("--socket", sock)] {
                let want = format!("{flag} '{}'", path.replace('\'', q));
                if !line.contains(&want) {
                    wrong.push(format!("hold {hold}, windows {windows}: no {want}"));
                }
            }
        }
        assert_eq!(cys::update_listed_line(&seat, hold), cys::update_listed_line_on(&seat, hold, cfg!(windows)), "the host's own");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// RED-U2-2. The list lives in the pack state root, lane-suffixed like the delivery ledger, so the CLI that writes it and
/// the daemon that reads it name one file per lane.
#[test]
fn a5834_u2_list_path_is_lane_suffixed_like_the_ledger() {
    let dir = Path::new("/s");
    let base = cys::socket_path();
    assert_eq!(cys::lane::update_listed_path_in(dir, &base), dir.join("update-listed-base.json"));
    let dept = Path::new("/Users/x/.cys/run/dept-5/cysd.sock");
    assert_eq!(cys::lane::update_listed_path_in(dir, dept), dir.join(format!("update-listed-{}.json", cys::lane::lane_key(dept))));
}

/// RED-U2-3 (CEO A5840 4: stale-pin, moved and healthy seats). The boot step holds a listed Claude record whose pin is still
/// the listed pin - even where B2 alone would keep it (its pin's file exists) - with the list row kept on the record, the
/// pin and folder unchanged. A healthy seat and a seat whose pin changed since the list are not held; a seat that moved to
/// ~/.claude-N still follows its file (gap 1). A later boot with no list keeps the hold.
#[test]
fn a5834_u2_boot_step_holds_a_listed_seat_whose_pin_is_unchanged() {
    let r = rig("u2boot");
    let n7 = r.home.join(".claude-7");
    for (sid, folder) in [(S1, &r.lane), (S2, &r.lane), (S5, &r.lane), (S4, &n7)] {
        plant_copy(folder, CWD, sid, &[rec("2026-12-20T01:00:00Z", "x")]);
    }
    write_topology(&r.state, vec![
        entry("w1", CWD, Some(S1), &r.lane), entry("w2", CWD, Some(S2), &r.lane),
        entry("w3", CWD, Some(S5), &r.lane), entry("w4", CWD, Some(S4), &r.lane),
    ]);
    let listed = vec![
        json!({"role": "w2", "pin": S2, "file": file_in(&s(&n7), CWD, S3), "cwd": CWD}),
        json!({"role": "w3", "pin": "a5816000-0000-4000-8000-0000000000ff", "file": file_in(&s(&n7), CWD, S3), "cwd": CWD}),
    ];
    let (owned, unknown) = crate::governance::b2_boot_folders(&r.home, &r.home.join("no-depts.json"), &s(&r.lane), &s(&r.def));
    let folders: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let es = crate::governance::b2_migrate_listed_in(&r.state, &s(&r.lane), &s(&r.def), &folders, &unknown, &listed).expect("boot");
    let w2 = of_role(&es, "w2");
    assert_eq!(w2["unknown_kept"], json!(true), "the listed seat is held: {w2}");
    assert_eq!(w2["update_listed"], listed[0], "the list row stays on the record: {w2}");
    assert_eq!((w2["session_id"].as_str(), w2["claude_config_dir"].as_str()), (Some(S2), Some(s(&r.lane).as_str())), "{w2}");
    for role in ["w1", "w3"] {
        let e = of_role(&es, role);
        assert!(e.get("unknown_kept").is_none() && e.get("update_listed").is_none(), "{role} is not held: {e}");
    }
    assert_eq!(of_role(&es, "w4")["claude_config_dir"], json!(s(&n7)), "the moved seat follows its file");
    let again = boot(&r.state, &r.home, &r.lane, &r.def);
    assert_eq!(of_role(&again, "w2")["unknown_kept"], json!(true), "a later boot keeps the hold");
    assert_eq!(of_role(&again, "w2")["update_listed"], listed[0]);
}

/// RED-U2-4 (CEO A5834 + A5840). The daemon's boot step reads the lane's list, then sets it aside (kept as .used-<time>,
/// never deleted): the held seat's text - in `cys status` (held_seats), the create refusal and the feed - is the u2 line.
/// The one command (resolve_hold) starts it and ends the hold.
#[test]
fn a5834_u2_daemon_holds_the_listed_seat_names_it_and_sets_the_list_aside() {
    let _root = crate::delivery::tests::isolate_state_dir("a5834-u2");
    let root = scratch("u2daemon");
    let sock = root.join("run").join("cysd.sock");
    let state = crate::state::state_dir(&sock);
    let lane = root.join("lane");
    plant_copy(&lane, CWD, S2, &[rec("2026-12-20T01:00:00Z", "x")]);
    write_topology(&state, vec![entry("w2", CWD, Some(S2), &lane)]);
    let seat = json!({"role": "w2", "pin": S2, "file": file_in(&s(&root.join(".claude-7")), CWD, S3), "cwd": CWD});
    let list = cys::lane::update_listed_path_in(&crate::delivery::pack_state_dir(), &sock);
    std::fs::write(&list, json!({"at": 1.0, "seats": [seat.clone()]}).to_string()).expect("list");
    let daemon = crate::state::Daemon::new(sock.clone());
    crate::governance::b2_boot_with(&daemon, &s(&lane), &[lane.as_path()], &[]);
    // piece 2 (head 712, gemini's minor on u2): this stored row has no "socket" - the line names the daemon that reads it
    let mut with = seat.clone();
    with["socket"] = json!(s(&sock));
    let want = cys::update_listed_line(&with, true);
    assert!(want.contains(" --socket "), "{want}");
    let held = crate::governance::b2_held_seats(&daemon);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["text"], json!(want));
    assert_eq!(crate::governance::b2_held_refusal(&daemon, "w2"), Some(want.clone()));
    assert!(!list.exists(), "the list is read once");
    let kept = std::fs::read_dir(list.parent().expect("dir")).expect("dir").flatten()
        .any(|d| d.file_name().to_string_lossy().starts_with("update-listed-") && d.file_name().to_string_lossy().contains(".used-"));
    assert!(kept, "the list is set aside, not deleted");
    let req = cys::Request { id: json!(1), method: "surface.create".into(),
                             params: json!({"cmd": "sleep 30", "role": "w2", "claude_config_dir": s(&lane), "resolve_hold": true}) };
    let ok = match crate::handlers::dispatch(&daemon, req, None) { crate::handlers::Reply::Single(v) => v, _ => panic!("one reply") };
    assert_eq!(ok["ok"], json!(true), "the one command starts it: {ok}");
    assert!(crate::governance::b2_held_seats(&daemon).is_empty(), "the hold outlived the owner's command");
    crate::state::test_stop_daemon(&daemon);
}

/// RED-U1/U2-CLI (source pins on cys.rs). `cys restore-check` reads system.topology + org.status (both in 0.15.5), prints a
/// line per listed seat and exits non-zero; --record writes the list. The plain drain (which the 0.15.5 updater runs from
/// the new bundle before it stops the daemon) records the list BEFORE it signals the seats. Restore says the u2 line for a
/// listed hold. launch-agent --session resumes that conversation, only with --resolve-hold.
#[test]
fn a5834_u1_u2_cli_check_record_restore_line_and_session() {
    let src = include_str!("../cys.rs");
    let body = |name: &str| crate::a4578_red_tests::code_body(src, name);
    let check = body("run_restore_check");
    for want in ["\"system.topology\"", "\"org.status\"", "cys::update_listed_seats(", "cys::update_listed_line(s, false)",
                 "s[\"socket\"] = json!(cys::socket_path()"] {
        assert!(check.contains(want), "restore-check: {want}");
    }
    assert!(src.contains("Command::RestoreCheck { json, record } => return run_restore_check(json, record)"), "the command");
    let drain = &src[src.find("Command::Drain { .. } => {").expect("plain drain")..];
    let rec = drain.find("update_listed_now(true)").expect("the drain records the list");
    assert!(rec < drain.find("inject_text(sid").expect("the save signal"), "recorded before the seats are signalled");
    assert!(body("run_restore").contains("cys::update_listed_line_stored(l, &cys::socket_path())"), "restore names the listed hold");
    assert!(src.contains("run_launch_agent_opts(&role, &agent, cwd, session.is_some(), session, false, config_dir, own, resolve_hold)"));
    assert!(src.contains("let own = held_own_words(&role, session.as_deref());"), "W4: read before the create ends the hold");
    // --session only with --resolve-hold: checked in the arm, so the create params stay the one "resolve_hold" (a4578 S1-R1-5)
    assert!(src.contains("if session.is_some() && !resolve_hold {"), "--session only with --resolve-hold");
}

/// RED-U3 (source pins; CEO A5834 3rd point, head: u3). The 0.15.6 app does not start an update or a rotation by itself over
/// a listed seat: before it downloads or stops anything the gate runs `cys restore-check --json --record` and refuses with
/// "listed_seats:<n>" (unreadable = "listed_seats:unknown") unless the user was asked. The UI: an automatic rotation keeps it
/// held; every manual path asks (the listed lines) and only then repeats the call with listedOk.
#[test]
fn a5834_u3_app_gate_refuses_listed_seats_and_the_ui_asks() {
    let app = include_str!("../../../src-tauri/src/main.rs");
    let fn_of = |sig: &str| { let at = app.find(sig).unwrap_or_else(|| panic!("{sig}")); &app[at..at + app[at..].find("\n}\n").expect("end")] };
    let gate = fn_of("async fn listed_seats_gate(");
    for want in ["\"restore-check\", \"--json\", \"--record\"", "listed_seats:", "listed_seats:unknown"] {
        assert!(gate.contains(want), "gate: {want}");
    }
    for (f, before) in [("async fn install_update(", "build_updater("), ("async fn rotate_daemon(", "prepare_native_rotation_binaries("),
                        ("async fn rotate_dept_daemon(", ".arg(\"drain\")")] {
        let b = fn_of(f);
        let g = b.find("listed_seats_gate(").unwrap_or_else(|| panic!("{f} has no gate"));
        assert!(g < b.find(before).unwrap_or_else(|| panic!("{f}: {before}")), "{f}: the gate runs first");
    }
    let ui = include_str!("../../../ui/src/main.ts");
    assert_eq!(ui.matches("String(e).includes(\"listed_seats:\")").count(), 2, "the two automatic wrappers hold");
    assert!(ui.contains("async function askOverListedSeats("), "one asking step");
    assert!(ui.matches("askOverListedSeats(").count() >= 4, "install + the manual restarts ask");
}

// ───────────────────────────── piece 2: own profile words, a wrong pin put right, the label phoenix reads ─────────────────────────────

/// RED-P2-G5-4. The five profile options of a running Claude's argv, in its order, all or none: inline JSON (it may hold a
/// credential), a relative path, an unknown source or a missing value keeps nothing. Every other word is left out.
#[test]
fn a5816_g5_own_profile_words_are_taken_whole_or_not_at_all() {
    let abs = |p: &str| if cfg!(windows) { format!("C:{}", p.replace('/', "\\")) } else { p.to_string() };
    let (set, mcp, a, b) = (abs("/x/set.json"), abs("/x/m.json"), abs("/x/a b"), abs("/x/b"));
    let words = |v: &[&str]| cys::claude_launch::own_profile_words(&v.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    let kept = |v: &[&str]| Some(v.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    assert_eq!(
        words(&["claude", "--model", "opus", "--setting-sources", "project", "--settings", &set, "--add-dir", &a, &b, "--mcp-config", &mcp,
                "--dangerously-skip-permissions", "--resume", S1]),
        kept(&["--setting-sources", "project", "--settings", &set, "--add-dir", &a, &b, "--mcp-config", &mcp])
    );
    assert_eq!(words(&["claude", &format!("--settings={set}"), "--setting-sources=user,local"]),
               kept(&["--settings", &set, "--setting-sources", "user,local"]), "the = form");
    assert_eq!(words(&["claude", "--plugin-dir", &a, "--plugin-dir", &b]), kept(&["--plugin-dir", &a, "--plugin-dir", &b]));
    assert_eq!(words(&["claude", "--dangerously-skip-permissions"]), None, "a plain lane line has none");
    for bad in [vec!["--settings", "{\"env\":{\"K\":\"v\"}}"], vec!["--mcp-config", "{}"], vec!["--settings", "rel.json"],
                vec!["--setting-sources", "everything"], vec!["--settings"], vec!["--settings", "--model"]] {
        let mut v = vec!["claude", "--add-dir", &a];
        v.extend(bad.iter().copied());
        assert_eq!(words(&v), None, "half a profile was kept: {bad:?}");
    }
}

/// RED-P2-PIN-1 (head 712: 3 reports over 60 s). The same other id in 3 reports over 60 s asks for the proofs, then at most once
/// a minute; another id starts again; the pin's own id forgets it; a seat without a pin is corrected the same way.
#[test]
fn a5877_three_reports_over_sixty_seconds_ask_for_the_proofs() {
    let mut open = None;
    let mut step = |pin: Option<&str>, id: &str, t: f64| crate::usage::pin_differs_step(&mut open, pin, id, t);
    assert_eq!(step(Some("a"), "a", 90.0), None, "a healthy seat");
    let got: Vec<Option<f64>> = [100.0, 130.0, 159.0, 160.0, 200.0, 220.0].iter().map(|t| step(Some("a"), "b", *t)).collect();
    assert_eq!(got, [None, None, None, Some(100.0), None, Some(100.0)], "3 reports, 60 s, then once a minute");
    let two: Vec<Option<f64>> = [300.0, 360.0, 361.0].iter().map(|t| step(Some("a"), "c", *t)).collect();
    assert_eq!(two, [None, None, Some(300.0)], "another id starts again; two reports are not enough");
    assert_eq!(step(Some("a"), "a", 362.0), None);
    let again: Vec<Option<f64>> = [363.0, 364.0, 365.0, 423.0].iter().map(|t| step(Some("a"), "c", *t)).collect();
    assert_eq!(again, [None, None, None, Some(363.0)], "the pin's own id forgets the difference");
    let none: Vec<Option<f64>> = [500.0, 530.0, 560.0].iter().map(|t| step(None, "d", *t)).collect();
    assert_eq!(none, [None, None, Some(500.0)], "a seat without a pin");
}

/// RED-P2-PIN-2 (head 712's binding points). Every proof must hold; each refusal has its own word and keeps the pin.
#[test]
fn a5877_the_pin_moves_only_when_every_proof_holds() {
    let d = scratch("a5877v");
    let cwd = "/Users/x/w/a5877";
    let file = plant_copy(&d.join(".claude-7"), cwd, S3, &[rec("2026-12-20T09:00:00.000Z", "x")]);
    let since = crate::state::now_epoch() - 61.0;
    let ask = |p: &Path, since: f64, held: bool, chain: Option<(usize, bool)>, top: Option<&str>| {
        crate::usage::report_repin_verdict(p, since, |c| { assert_eq!(c, S3); held }, || chain, || top.map(String::from))
    };
    let top = Some((1, true));
    assert_eq!(ask(&file, since, false, top, Some(cwd)), Ok(S3.to_string()));
    assert_eq!(ask(&file, since, true, top, Some(cwd)), Err("held_by_other_seat"));
    assert_eq!(ask(&file, since + 120.0, false, top, Some(cwd)), Err("not_written"), "not written to since the first report");
    assert_eq!(ask(&file.with_file_name(format!("{S3}.jsonl.d")).join(format!("{S3}.jsonl")), since, false, top, Some(cwd)), Err("not_written"));
    assert_eq!(ask(&file, since, false, Some((2, true)), Some(cwd)), Err("nested_agent"));
    assert_eq!(ask(&file, since, false, Some((1, false)), Some(cwd)), Err("not_statusline"));
    for chain in [None, Some((0, true))] {
        assert_eq!(ask(&file, since, false, chain, Some(cwd)), Err("lineage_unverified"));
    }
    assert_eq!(ask(&file, since, false, top, Some("/Users/x/elsewhere")), Err("other_project"));
    assert_eq!(ask(&file, since, false, top, None), Err("other_project"), "a working folder that cannot be read");
    for bad in [PathBuf::from(format!("rel/{S3}.jsonl")), file.with_extension("txt"), d.join("..").join(format!("{S3}.jsonl"))] {
        assert_eq!(ask(&bad, since, false, top, Some(cwd)), Err("bad_path"), "{bad:?}");
    }
}

/// RED-A9421-P2 (0.15.10). Windows gives a process's folder with a "\" at its end; Claude names its project without it. The same
/// folder moves the pin, another one does not, and a root agrees as before. Only text is compared, so the rows run on every system.
#[test]
fn a9421_a_windows_folder_with_a_backslash_at_its_end_is_the_same_folder() {
    let d = scratch("a9421");
    let since = crate::state::now_epoch() - 61.0;
    let mut wrong = Vec::new();
    for (project, top, same) in [
        (r"C:\w\a9421", r"C:\w\a9421\", true),
        (r"C:\w\a9421", r"C:\w\a9421", true),
        (r"d:\한 글\a b", r"d:\한 글\a b\", true),
        (r"C:\", r"C:\", true),
        (r"\\server\share\", r"\\server\share\", true),
        ("/w/a9421", "/w/a9421", true),
        (r"C:\w\other", r"C:\w\a9421\", false),
        (r"C:\w\a9421\sub", r"C:\w\a9421\", false),
        (r"C:\w\a9421", r"C:\w\a9421\sub\", false),
        (r"C:\w\a9421-", r"C:\w\a9421\", false),
        (r"C:\w\a9421-", r"C:\w\a9421", false),
        ("/w/a9421", r"/w/a9421\", false),
    ] {
        let file = plant_copy(&d.join(".claude"), project, S3, &[rec("2026-12-26T09:00:00.000Z", "x")]);
        let got = crate::usage::report_repin_verdict(&file, since, |_| false, || Some((1, true)), || Some(top.to_string()));
        let want = if same { Ok(S3.to_string()) } else { Err("other_project") };
        if got != want {
            wrong.push(format!("project of {project}, Claude's folder {top}: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// RED-P2-SOCK (head 712, gemini's minor on u2). A stored row without "socket" names the reader's own daemon; a row with one keeps it.
#[test]
fn a5877_a_stored_row_without_a_socket_names_the_readers_own_daemon() {
    let mut seat = json!({"role": "w2", "pin": S2, "file": file_in("/Users/x/.claude-7", CWD, S3), "cwd": CWD});
    let own = Path::new("/Users/x/run/cys.sock");
    let with = |seat: &Value, sock: &str| { let mut s = seat.clone(); s["socket"] = json!(sock); cys::update_listed_line(&s, true) };
    assert_eq!(cys::update_listed_line_stored(&seat, own), with(&seat, "/Users/x/run/cys.sock"));
    seat["socket"] = json!("/Users/x/run/lane.sock");
    assert_eq!(cys::update_listed_line_stored(&seat, own), with(&seat, "/Users/x/run/lane.sock"), "the row's own socket wins");
}

/// RED-P2-PHX (CEO A5840 2: the decision in Rust, Python only reads the label). `cys restore` prints one line for a seat it
/// resumes elsewhere than its record says; phoenix takes the expected conversation and its folder from that line. A seat resumed
/// from its record has no line. The line is said once, right before the start, and not for --no-resume or a given --cwd.
#[test]
fn a5816_the_restore_says_what_it_resumes_and_phoenix_reads_it() {
    let d = scratch("p2phx");
    let (real, recd) = (d.join("acct real"), d.join("recorded"));
    let file = plant_copy(&real, CWD, S1, &[rec("2026-12-20T09:00:00.000Z", "x")]);
    let label = |e: &Value| cys::restore_resume_label("worker-1", e);
    let mut e = entry("worker-1", CWD, Some(S1), &recd);
    assert_eq!(label(&e), None, "resumed from its record");
    e["launch_witness"] = json!({"folder": s(&real), "session_id": S1, "observed_at": 1.0});
    let want = format!("[restore] role=worker-1 resume={S1} in={}", s(file.parent().expect("project")));
    assert_eq!(label(&e), Some(want.clone()), "the witness's folder");
    e["session_id"] = Value::Null;
    assert_eq!(label(&e), Some(want.clone()), "a null pin takes the witness's conversation");
    e["claude_config_dir"] = json!(s(&real));
    e["session_id"] = json!(S1);
    assert_eq!(label(&e), None, "the record already says it");
    let body = crate::a4578_red_tests::code_body(include_str!("../cys.rs"), "run_restore");
    let said = body.find("cys::restore_resume_label(role, &entry)").expect("restore says it");
    assert!(said < body.find("let in_seat = ").expect("in-seat"), "said before the start");
    assert!(body.contains("if !no_resume && cwd.is_none() {"), "only where the restore picks conversation and folder");
    let phx = include_str!("../../../cysjavis-pack/bin/javis_phoenix.py");
    let pat = phx.lines().find_map(|l| l.strip_prefix("_RESTORE_RESUME_RE = re.compile(r\"")?.strip_suffix("\")")).expect("phoenix's pattern");
    let re = regex::Regex::new(pat).expect("pattern");
    let text = format!("noise\n{want}\nmore [restore] role=x resume=y in=z\n");
    let got: Vec<_> = re.captures_iter(&text).map(|c| [c[1].to_string(), c[2].to_string(), c[3].to_string()]).collect();
    assert_eq!(got, [["worker-1".to_string(), S1.to_string(), s(file.parent().expect("project"))]], "phoenix reads the line whole");
}

/// RED-P2-PHX-2 (gemini m1). No line for a conversation the restore will not resume: `cys restore` starts new when
/// `<folder>/projects/<project>/<id>.jsonl` is no file (cys.rs `resolve_resume_suffix`), and the line asks the same question.
#[test]
fn a5816_no_resume_line_for_a_conversation_that_is_not_there() {
    let d = scratch("p2nofile");
    let (gone, recd) = (d.join("gone"), d.join("recorded"));
    let mut e = entry("worker-1", CWD, None, &recd);
    e["launch_witness"] = json!({"folder": s(&gone), "session_id": S1, "observed_at": 1.0});
    let label = |e: &Value| cys::restore_resume_label("worker-1", e);
    assert_eq!(label(&e), None, "the witness names a conversation, no folder holds it: the seat starts new");
    let file = plant_copy(&recd, CWD, S1, &[rec("2026-12-20T09:00:00.000Z", "x")]);
    assert_eq!(label(&e), Some(format!("[restore] role=worker-1 resume={S1} in={}", s(file.parent().expect("project")))), "the record's folder holds it");
}

// ---- K1 (CEO A5955 point 1; K1-PLAN-719.md + ADDENDUM-1/-2): the saved record stays until the seat is really back or closed on purpose ----

/// A daemon on `state` after its real boot step, and a window that carries `role` as a start leaves it: no agent, no conversation yet.
#[cfg(unix)]
fn k1_daemon(state: &Path, lane: &Path) -> std::sync::Arc<crate::state::Daemon> {
    let d = crate::a4578_a5_tests::daemon_in(state);
    crate::governance::b2_boot_with(&d, &s(lane), &[lane], &[]);
    d
}

#[cfg(unix)]
fn k1_window(d: &std::sync::Arc<crate::state::Daemon>, role: &str) -> std::sync::Arc<crate::state::Surface> {
    let w = crate::a4578_a5_tests::pane(d, Some(role), "sleep 60");
    *w.role.lock().unwrap() = Some(role.into());
    d.roles.lock().unwrap().insert(role.into(), w.id);
    w
}

/// The seat's Claude registered conversation `sid`.
#[cfg(unix)]
fn k1_registers(w: &crate::state::Surface, agent: &str, sid: &str) {
    *w.agent_meta.lock().unwrap() = Some((agent.into(), agent.into()));
    *w.agent_session_id.lock().unwrap() = Some(sid.into());
}

/// A saved lane of 17 December: the master on S1 with its witness, a second seat on S2; both conversations are there.
#[cfg(unix)]
fn k1_lane(tag: &str) -> (PathBuf, PathBuf) {
    let root = scratch(tag);
    let (state, lane) = (root.join("state"), root.join("lane"));
    for sid in [S1, S2] {
        plant_copy(&lane, CWD, sid, &[rec("2026-12-17T01:00:00Z", "x")]);
    }
    let mut master = entry("master", CWD, Some(S1), &lane);
    master["launch_witness"] = json!({"folder": s(&lane), "session_id": S1, "cwd": CWD, "args": ["--model", "m"], "at": 1.0});
    write_topology(&state, vec![master, entry("w2", CWD, Some(S2), &lane)]);
    (state, lane)
}

#[cfg(unix)]
fn k1_rows(state: &Path, role: &str) -> Vec<Value> {
    entries(state).into_iter().filter(|e| e["role"] == json!(role)).collect()
}

/// What a later restore resumes: conversation, login folder, working folder and the seat's own words are still those of the saved master.
#[cfg(unix)]
fn k1_is_the_saved_master(state: &Path, lane: &Path, when: &str) {
    let rows = k1_rows(state, "master");
    assert_eq!(rows.len(), 1, "{when}: not exactly one record of the master: {:?}", entries(state));
    let r = &rows[0];
    assert_eq!(r["session_id"], json!(S1), "{when}: the conversation is lost from the record: {r}");
    assert_eq!((&r["agent"], &r["claude_config_dir"], &r["cwd"]), (&json!("claude"), &json!(s(lane)), &json!(CWD)), "{when}: {r}");
    assert_eq!(r["launch_witness"]["args"], json!(["--model", "m"]), "{when}: the seat's own words are lost: {r}");
}

/// K1-1, 17 December 2026 itself. A window opens for the saved master, its start is judged failed and the window is closed as
/// launch-agent closes it (cause reap); then another seat makes the daemon save. The record still carries the master's conversation, so
/// the next try resumes it. 494dfa125: the save writes living windows only, the record is gone and the master comes back empty.
#[cfg(unix)]
#[test]
fn a5816_k1_a_start_judged_failed_leaves_the_saved_conversation_in_the_record() {
    let (state, lane) = k1_lane("k1a");
    let d = k1_daemon(&state, &lane);
    let m = k1_window(&d, "master");
    crate::governance::close_surface(&d, m.id, crate::governance::CloseCause::Reap).expect("close");
    let w = k1_window(&d, "w2");
    k1_registers(&w, "claude", S2);
    crate::governance::persist_topology(&d);
    k1_is_the_saved_master(&state, &lane, "after the failed start");
    assert!(!d.tombstones.lock().unwrap().contains("master"), "CONTROL: a failed start is no closing on purpose");
    // the daemon goes and comes back: still there
    crate::state::test_stop_daemon(&d);
    let d = k1_daemon(&state, &lane);
    crate::governance::persist_topology(&d);
    k1_is_the_saved_master(&state, &lane, "after a restart of the daemon");
    crate::state::test_stop_daemon(&d);
}

/// K1-3. The window is open and its Claude has not registered; the daemon saves. The entry of the living window keeps the saved
/// conversation, so a crash in that minute loses nothing. 494dfa125: an entry with no conversation is written over the good record.
#[cfg(unix)]
#[test]
fn a5816_k1_a_window_without_a_conversation_does_not_write_over_the_saved_one() {
    let (state, lane) = k1_lane("k1b");
    let d = k1_daemon(&state, &lane);
    let _m = k1_window(&d, "master");
    crate::governance::persist_topology(&d);
    k1_is_the_saved_master(&state, &lane, "window open, nothing registered");
    crate::governance::persist_topology(&d);
    k1_is_the_saved_master(&state, &lane, "saved a second time");
    crate::state::test_stop_daemon(&d);
}

/// K1, a seat whose window dies while the daemon lives on (no restart in between): same rule. 494dfa125: gone with the next save.
#[cfg(unix)]
#[test]
fn a5816_k1_a_window_that_dies_later_keeps_its_last_conversation_in_the_record() {
    let (state, lane) = k1_lane("k1c");
    let d = k1_daemon(&state, &lane);
    let m = k1_window(&d, "master");
    k1_registers(&m, "claude", S3); // a newer conversation than the saved one
    crate::governance::persist_topology(&d);
    crate::governance::close_surface(&d, m.id, crate::governance::CloseCause::Reap).expect("close");
    crate::governance::persist_topology(&d);
    let rows = k1_rows(&state, "master");
    assert_eq!(rows.iter().map(|r| &r["session_id"]).collect::<Vec<_>>(), [&json!(S3)], "the window that died took its record along: {rows:?}");
    crate::state::test_stop_daemon(&d);
}

/// K1-4 and K1-5 (guards): once the seat registers, its own entry is the only one - the same conversation or a new one.
#[cfg(unix)]
#[test]
fn a5816_k1_a_seat_that_is_back_has_one_record_and_it_is_its_own() {
    for sid in [S1, S3] {
        let (state, lane) = k1_lane("k1d");
        let d = k1_daemon(&state, &lane);
        let m = k1_window(&d, "master");
        crate::governance::persist_topology(&d);
        k1_registers(&m, "claude", sid);
        crate::governance::persist_topology(&d);
        let rows = k1_rows(&state, "master");
        assert_eq!(rows.iter().map(|r| &r["session_id"]).collect::<Vec<_>>(), [&json!(sid)], "{rows:?}");
        crate::state::test_stop_daemon(&d);
    }
}

/// K1-6 (guard): closed on purpose = the record goes and stays away, also after a restart of the daemon.
#[cfg(unix)]
#[test]
fn a5816_k1_a_seat_closed_on_purpose_does_not_come_back() {
    let (state, lane) = k1_lane("k1e");
    let d = k1_daemon(&state, &lane);
    let m = k1_window(&d, "master");
    k1_registers(&m, "claude", S1);
    crate::governance::persist_topology(&d);
    crate::governance::close_surface(&d, m.id, crate::governance::CloseCause::OwnerClose).expect("close");
    crate::governance::persist_topology(&d);
    assert!(k1_rows(&state, "master").is_empty(), "{:?}", entries(&state));
    crate::state::test_stop_daemon(&d);
    let d = k1_daemon(&state, &lane);
    crate::governance::persist_topology(&d);
    assert!(k1_rows(&state, "master").is_empty(), "after a restart: {:?}", entries(&state));
    assert!(d.tombstones.lock().unwrap().contains("master"), "CONTROL: closed on purpose");
    crate::state::test_stop_daemon(&d);
}

/// K1-7 (guard): a held record stays held and stands once, not twice.
#[cfg(unix)]
#[test]
fn a5816_k1_a_held_seat_stays_held_and_stands_once() {
    let (state, lane) = k1_lane("k1f");
    let mut held = entry("w9", CWD, Some(S4), &lane.join("other"));
    held["unknown_kept"] = json!(true);
    let mut all = entries(&state);
    all.push(held);
    write_topology(&state, all);
    let d = k1_daemon(&state, &lane);
    crate::governance::persist_topology(&d);
    crate::governance::persist_topology(&d);
    let rows = k1_rows(&state, "w9");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["unknown_kept"], json!(true), "{rows:?}");
    crate::state::test_stop_daemon(&d);
}

/// K1-8 (guard): one conversation never stands under two roles, else a restore would open two Claudes on it. The seat took another role.
#[cfg(unix)]
#[test]
fn a5816_k1_a_conversation_that_lives_under_another_role_is_not_kept_for_the_old_one() {
    let (state, lane) = k1_lane("k1g");
    let d = k1_daemon(&state, &lane);
    let w = k1_window(&d, "worker-7");
    k1_registers(&w, "claude", S1);
    crate::governance::persist_topology(&d);
    let of_s1: Vec<Value> = entries(&state).into_iter().filter(|e| e["session_id"] == json!(S1)).collect();
    assert_eq!(of_s1.iter().map(|r| &r["role"]).collect::<Vec<_>>(), [&json!("worker-7")], "{of_s1:?}");
    crate::state::test_stop_daemon(&d);
}

/// A7135 C: for an agy seat the other way round. Its record is never dropped because another seat names the conversation: both stay, so neither
/// is started on it (cys::agy_own).
#[cfg(unix)]
#[test]
fn a7135_c_a_saved_agy_record_stays_beside_another_seat_that_names_its_conversation() {
    let (state, lane) = k1_lane("a7135k");
    let mut row = entry("reviewer-1", CWD, Some(S1), &lane);
    (row["agent"], row["agent_bin"]) = (json!("gemini"), json!("agy"));
    write_topology(&state, vec![row]);
    let d = k1_daemon(&state, &lane);
    let w = k1_window(&d, "reviewer-2");
    k1_registers(&w, "gemini", S1);
    crate::governance::persist_topology(&d);
    let mut of_s1: Vec<String> = entries(&state).iter().filter(|e| e["session_id"] == json!(S1)).map(|e| e["role"].to_string()).collect();
    of_s1.sort();
    assert_eq!(of_s1, ["\"reviewer-1\"", "\"reviewer-2\""], "{:?}", entries(&state));
    crate::state::test_stop_daemon(&d);
}

/// A7135 B: a topology.json that cannot be read is not one without seats.
#[cfg(unix)]
#[test]
fn a7135_b_a_torn_record_file_is_not_an_empty_one() {
    let (state, lane) = k1_lane("a7135t");
    let d = k1_daemon(&state, &lane);
    let file = crate::state::state_dir(&d.socket_path).join("topology.json");
    for (text, unread) in [(Some("{torn"), true), (Some("{\"rows\": []}"), true), (Some("{\"entries\": []}"), false), (None, false)] {
        match text {
            Some(t) => std::fs::write(&file, t).expect("write"),
            None => std::fs::remove_file(&file).expect("remove"),
        }
        assert_eq!(crate::governance::load_topology(&d).is_null(), unread, "{text:?}");
    }
    crate::state::test_stop_daemon(&d);
}

/// K1-9 (guard): another program in the seat (a codex that registers no conversation) is not given the Claude conversation of before.
#[cfg(unix)]
#[test]
fn a5816_k1_another_agent_in_the_seat_does_not_inherit_the_conversation() {
    let (state, lane) = k1_lane("k1h");
    let d = k1_daemon(&state, &lane);
    let m = k1_window(&d, "master");
    *m.agent_meta.lock().unwrap() = Some(("codex".into(), "codex".into()));
    crate::governance::persist_topology(&d);
    let rows = k1_rows(&state, "master");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((&rows[0]["agent"], &rows[0]["session_id"]), (&json!("codex"), &Value::Null), "{rows:?}");
    crate::state::test_stop_daemon(&d);
}

// ---- A5816 start unit (head 712, TO-719-BOOTA; K1-PLAN-719-ADDENDUM-1.md): the 24-hour split, and what a seat that started empty keeps ----

/// A seat without a window is noted in its record, and only the time Javis ran without it counts. (hours the note is old, hours since the
/// daemon's last beat) -> its age after the next start. 87da6644a: no note, so an automatic start cannot tell yesterday from last month.
#[cfg(unix)]
#[test]
fn a5816_split_only_the_time_javis_ran_without_the_seat_counts() {
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_secs_f64();
    // two days running; Friday evening to Monday morning; the clock set back 5 h since the note; the clock set back 3 h since the last beat
    for (noted, beat, want) in [(48.0, 0.0, 48.0), (61.0, 60.0, 1.0), (-5.0, 0.0, 0.0), (2.0, -3.0, 2.0)] {
        let (state, lane) = k1_lane("split");
        let d = k1_daemon(&state, &lane);
        let w2 = k1_window(&d, "w2");
        k1_registers(&w2, "claude", S2);
        crate::governance::persist_topology(&d);
        crate::state::test_stop_daemon(&d);
        assert!(k1_rows(&state, "w2")[0]["waiting_since"].is_null(), "CONTROL: a seat with a window does not wait");
        let mut rows = entries(&state);
        let master = rows.iter_mut().find(|e| e["role"] == json!("master")).expect("the saved master");
        let since = master["waiting_since"].as_f64();
        assert!(since.is_some_and(|t| (now() - t).abs() < 600.0), "the record does not say since when the seat waits: {master}"); // wallclock: guard 600 s is only "noted now, not some other day"
        master["waiting_since"] = json!(now() - noted * 3600.0);
        write_topology(&state, rows);
        let file = std::fs::File::create(crate::deadman::heartbeat_path(&state)).expect("heartbeat");
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(now() - beat * 3600.0)).expect("its time");
        let mut lock = std::fs::File::create(state.join("cys.lock")).expect("lock");
        crate::deadman::claim_lock(&mut lock, &state); // the first thing a starting daemon does with its folder
        let row = k1_rows(&state, "master").remove(0);
        let age = (now() - row["waiting_since"].as_f64().expect("the note")) / 3600.0;
        assert!((age - want).abs() < 0.2, "noted {noted} h ago, last beat {beat} h ago: the age is {age} h, wanted {want} h"); // wallclock: guard 0.2 h against ages of 0, 1, 2 and 48 h
    }
}

/// A new window registered another conversation than the saved one: the record keeps the older one beside it while that window stands, so
/// it can be counted, named and brought back with its own words. Not for a person's own new conversation in the same window.
/// 87da6644a: the older conversation leaves the record with the first save.
#[cfg(unix)]
#[test]
fn a5816_start_a_seat_that_started_empty_keeps_the_older_conversation_on_record() {
    let (state, lane) = k1_lane("older");
    let d = k1_daemon(&state, &lane);
    let w2 = k1_window(&d, "w2");
    k1_registers(&w2, "claude", S2);
    crate::governance::persist_topology(&d);
    k1_registers(&w2, "claude", S3); // the same window, a new conversation: nobody lost anything
    let m = k1_window(&d, "master");
    crate::governance::persist_topology(&d); // as it goes: the window is saved before its Claude registers
    k1_registers(&m, "claude", "a5816999-0000-4000-8000-000000000009");
    for when in ["first save", "second save"] {
        crate::governance::persist_topology(&d);
        assert!(k1_rows(&state, "w2")[0]["older"].is_null(), "CONTROL, {when}: a new conversation in the same window is no empty start");
        let row = k1_rows(&state, "master").remove(0);
        assert_eq!(row["older"]["session_id"], json!(S1), "{when}: the older conversation is not on record: {row}");
        assert_eq!(row["older"]["launch_witness"]["args"], json!(["--model", "m"]), "{when}: the seat's own words are lost: {row}");
    }
    crate::governance::close_surface(&d, m.id, crate::governance::CloseCause::Reap).expect("close");
    let back = k1_window(&d, "master");
    k1_registers(&back, "claude", S1);
    crate::governance::persist_topology(&d);
    let row = k1_rows(&state, "master").remove(0);
    assert_eq!((&row["session_id"], &row["older"]), (&json!(S1), &Value::Null), "brought back: nothing older is left to count: {row}");
    crate::state::test_stop_daemon(&d);
}

/// A Claude typed by hand in a new window has no pin, only its recorded start. That start is the seat's record from then on, the saved
/// conversation stays beside it. 87da6644a: the saved one is written over the hand-typed one, so a crash brings back the wrong conversation.
#[cfg(unix)]
#[test]
fn a5816_start_a_claude_typed_by_hand_is_not_written_over_by_the_saved_one() {
    let (state, lane) = k1_lane("hand");
    let d = k1_daemon(&state, &lane);
    let m = k1_window(&d, "master");
    crate::governance::persist_topology(&d);
    *m.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
    *m.launch_witness.lock().unwrap() = Some(json!({"folder": s(&lane), "session_id": S3, "cwd": CWD, "args": ["--model", "own"], "at": 2.0}));
    for when in ["first save", "second save"] {
        crate::governance::persist_topology(&d);
        let row = k1_rows(&state, "master").remove(0);
        let takes = cys::restore_resume_target(&row).0;
        assert_eq!((takes.as_deref(), &row["launch_witness"]["args"]), (Some(S3), &json!(["--model", "own"])), "{when}: the hand-typed Claude is lost from the record: {row}");
        assert_eq!(row["older"]["session_id"], json!(S1), "{when}: the saved conversation is not beside it: {row}");
    }
    crate::state::test_stop_daemon(&d);
}

/// W4, the daemon's half (guard): the held seat's saved row keeps its recorded start, words included, until the one command has started it.
#[cfg(unix)]
#[test]
fn a5816_w4_the_held_row_keeps_the_start_with_its_words_until_the_command() {
    let _root = crate::delivery::tests::isolate_state_dir("a5816-w4");
    let root = scratch("w4daemon");
    let sock = root.join("run").join("cysd.sock");
    let (state, lane) = (crate::state::state_dir(&sock), root.join("lane"));
    plant_copy(&lane, CWD, S2, &[rec("2026-12-20T01:00:00Z", "x")]);
    let start = json!({"folder": s(&lane), "session_id": S3, "cwd": CWD, "args": ["--settings", "/x/own set.json"], "at": 1.0});
    let mut row = entry("w2", CWD, Some(S2), &lane);
    row["launch_witness"] = start.clone();
    write_topology(&state, vec![row]);
    let seat = json!({"role": "w2", "pin": S2, "file": file_in(&s(&lane), CWD, S3), "cwd": CWD, "socket": s(&sock)});
    let list = cys::lane::update_listed_path_in(&crate::delivery::pack_state_dir(), &sock);
    std::fs::write(&list, json!({"at": 1.0, "seats": [seat]}).to_string()).expect("list");
    let daemon = crate::state::Daemon::new(sock.clone());
    crate::governance::b2_boot_with(&daemon, &s(&lane), &[lane.as_path()], &[]);
    assert_eq!(crate::governance::b2_held_seats(&daemon).len(), 1, "CONTROL: the seat is held");
    crate::governance::persist_topology(&daemon);
    let req = cys::Request { id: json!(1), method: "system.topology".into(), params: json!({}) };
    let got = match crate::handlers::dispatch(&daemon, req, None) { crate::handlers::Reply::Single(v) => v, _ => panic!("one reply") };
    let rows: Vec<&Value> = got["result"]["saved"].as_array().expect("saved").iter().filter(|e| e["role"] == "w2").collect();
    assert_eq!(rows.len(), 1, "{got}");
    assert_eq!(rows[0]["launch_witness"], start, "{got}");
    crate::state::test_stop_daemon(&daemon);
}

// ---- the words file (WORDS-FILE-RULE f2db288c): the one start 0.15.5 -> 0.15.6 reads the seat book's rows for records that are wrong ----

#[cfg(unix)]
struct Book {
    state: PathBuf,
    lane: PathBuf,
    acct: PathBuf,
    d: std::sync::Arc<crate::state::Daemon>,
}

#[cfg(unix)]
const W2: &str = "/Users/x/w/a5816-words";

/// A lane of 0.15.5: worker-1 was recorded on S1 (last line 08:00, lane folder); its book row says S3 in another login folder (10:00).
#[cfg(unix)]
fn book(tag: &str) -> Book {
    let root = scratch(tag);
    let (state, lane, acct) = (root.join("state"), root.join("lane"), root.join("acct"));
    plant_copy(&lane, CWD, S1, &[rec("2026-12-20T08:00:00.000Z", "old")]);
    plant_copy(&acct, W2, S3, &[rec("2026-12-20T10:00:00.000Z", "new")]);
    write_topology(&state, vec![entry("worker-1", CWD, Some(S1), &lane)]);
    let d = crate::a4578_a5_tests::daemon_in(&state);
    Book { state, lane, acct, d }
}

#[cfg(unix)]
fn book_row(role: &str, sid: &str, folder: &Path, cwd: &str, args: &[&str]) -> Value {
    json!({"role": role, "surface": "surface:7", "session_id": sid, "folder": s(folder), "cwd": cwd, "at": 1.0, "args": args})
}

/// The lane's words file holds `rows`, then the daemon's real boot step runs. Gives the records and what the step wrote down per row.
#[cfg(unix)]
fn book_boot(b: &Book, rows: &[Value]) -> (Vec<Value>, String) {
    let file = crate::delivery::pack_state_dir().join(format!("own-words-{}.json", cys::lane::lane_key(&b.d.socket_path)));
    std::fs::write(&file, json!({"v": 1, "rows": rows}).to_string()).expect("words file");
    crate::governance::b2_boot_with(&b.d, &s(&b.lane), &[&b.lane, &b.acct], &[]);
    let said = std::fs::read_to_string(b.state.join("own-words.done")).unwrap_or_default();
    if !said.is_empty() {
        let dir = std::fs::read_dir(file.parent().expect("dir")).expect("dir").flatten();
        let aside = dir.filter(|d| d.file_name().to_string_lossy().contains(".json.used-")).count();
        assert!(!file.exists() && aside >= 1, "the words file is read once and set aside, not deleted");
    }
    (entries(&b.state), said)
}

/// The row wins over a wrong record: what a restore resumes is the row's conversation in its folder and working folder, with the seat's own
/// words. The whole record of before stays beside it. A later start changes nothing more. 0f37d8613: the old conversation comes back.
#[cfg(unix)]
#[test]
fn a5816_words_a_row_of_the_seat_book_puts_a_wrong_record_right() {
    let b = book("words-win");
    let args = ["--settings", "/Users/x/own.json"];
    let (es, said) = book_boot(&b, &[book_row("worker-1", S3, &b.acct, W2, &args)]);
    let want = (Some(S3.to_string()), Some(s(&b.acct)), Some(W2.to_string()));
    assert_eq!(cys::restore_resume_target(of_role(&es, "worker-1")), want, "the wrong record was followed");
    assert_eq!(of_role(&es, "worker-1")["launch_witness"]["args"], json!(args), "{es:?}");
    assert!(said.contains(&format!("worker-1: {S1} -> {S3}")), "{said}");
    let kept = std::fs::read_to_string(b.state.join("topology.json.pre-own-words")).expect("the record of before");
    assert!(kept.contains(S1) && !kept.contains(S3), "{kept}");
    crate::governance::b2_boot_with(&b.d, &s(&b.lane), &[&b.lane, &b.acct], &[]);
    assert_eq!(cys::restore_resume_target(of_role(&entries(&b.state), "worker-1")), want, "a later start");
    crate::state::test_stop_daemon(&b.d);
}

/// Two seats whose records hold each other's conversation are both put right, whatever the times say.
#[cfg(unix)]
#[test]
fn a5816_words_two_records_that_were_mixed_up_are_both_put_right() {
    let b = book("words-pair");
    write_topology(&b.state, vec![entry("worker-1", CWD, Some(S1), &b.lane), entry("worker-2", W2, Some(S3), &b.acct)]);
    let (es, said) = book_boot(&b, &[book_row("worker-1", S3, &b.acct, W2, &[]), book_row("worker-2", S1, &b.lane, CWD, &[])]);
    let got = ["worker-1", "worker-2"].map(|r| cys::restore_resume_target(of_role(&es, r)).0);
    assert_eq!(got, [Some(S3.to_string()), Some(S1.to_string())], "the pair is still mixed up: {said}");
    crate::state::test_stop_daemon(&b.d);
}

/// Each condition with exactly one thing wrong: the record stays byte for byte what it was for a restore, and the step names the reason.
/// A word that is not allowed is the one exception: the conversation comes back, without the words.
#[cfg(unix)]
#[test]
fn a5816_words_a_row_that_misses_one_condition_leaves_the_record_and_says_why() {
    type Change = fn(&Book, &mut Vec<Value>, &mut Vec<Value>);
    let cases: [(&str, &str, Change); 9] = [
        ("tworows", "two rows", |b, _, rows| rows.push(book_row("worker-1", S2, &b.acct, W2, &[]))),
        ("norecord", "0 records", |_, _, rows| rows[0]["role"] = json!("worker-9")),
        ("witness", "witness", |b, es, _| es[0]["launch_witness"] = json!({"folder": s(&b.lane), "session_id": S1, "cwd": CWD, "observed_at": 1.0})),
        ("gone", "file is not there", |_, _, rows| rows[0]["session_id"] = json!(S2)),
        ("folder", "login folder", |b, _, rows| {
            let other = b.state.join("not-listed");
            plant_copy(&other, W2, S3, &[rec("2026-12-20T10:00:00.000Z", "new")]);
            rows[0]["folder"] = json!(s(&other));
        }),
        ("older", "not newer", |b, _, _| drop(plant_copy(&b.lane, CWD, S1, &[rec("2026-12-20T11:00:00.000Z", "still used")]))),
        ("claims", "two rows claim", |b, es, rows| {
            es.push(entry("worker-2", CWD, Some(S2), &b.lane));
            rows.push(book_row("worker-2", S3, &b.acct, W2, &[]));
        }),
        ("record", "record of worker-2", |b, es, _| es.push(entry("worker-2", W2, Some(S3), &b.acct))),
        ("word", "without its own words", |_, _, rows| rows[0]["args"] = json!(["--settings", "/Users/x/own.json", "--dangerously-skip-permissions"])),
    ];
    let mut wrong = Vec::new();
    for (tag, why, change) in cases {
        let b = book(&format!("words-{tag}"));
        let (mut es, mut rows) = (entries(&b.state), vec![book_row("worker-1", S3, &b.acct, W2, &["--settings", "/Users/x/own.json"])]);
        change(&b, &mut es, &mut rows);
        write_topology(&b.state, es);
        let (es, said) = book_boot(&b, &rows);
        let e = of_role(&es, "worker-1");
        let want = if tag == "word" { S3 } else { S1 };
        if cys::restore_resume_target(e).0.as_deref() != Some(want) || !e["launch_witness"]["args"].is_null() || !said.contains(why) {
            wrong.push(format!("{tag}: {:?}, said {said:?}", cys::restore_resume_target(e).0));
        }
        crate::state::test_stop_daemon(&b.d);
    }
    assert!(wrong.is_empty(), "rows judged wrongly: {wrong:#?}");
}

// ───────────────────────────── UPDATE4 (CEO A6172): two records of one role ─────────────────────────────

/// UPDATE4-2 (dept-5's overseers, 2026-12-20): the working one is written first, and its conversation lies in another login folder than its
/// record says; the silent one is written last, in the recorded place. The silent one is still written TO (the user's line, the machine's own
/// note), so only Claude's answers count. The daemon notes the time of the last answer in both records, before anything is restored.
/// Today no record carries a time, and a restore takes the one written last.
#[test]
fn update4_the_start_notes_when_each_of_two_records_of_a_role_answered_last() {
    let r = rig("u4two");
    let (office, round, other) = ("/Users/x/office", "/Users/x/pack/round", r.home.join(".cys/claude-default-dept-2"));
    plant_copy(&other, office, S1, &[rec("2026-12-20T11:00:00.500Z", "works")]);
    let note = json!({"type": "assistant", "timestamp": "2026-12-20T13:00:00.000Z", "message": {"model": "<synthetic>", "content": "no answer"}});
    let told = json!({"type": "user", "timestamp": "2026-12-20T12:00:00.000Z", "message": {"content": "are you there"}});
    plant_copy(&r.lane, round, S2, &[rec("2026-12-18T09:30:44.000Z", "last words"), told, note]);
    let before = vec![entry("overseer", office, Some(S1), &r.lane), entry("overseer", round, Some(S2), &r.lane), entry("worker", CWD, None, &r.lane)];
    write_topology(&r.state, before);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    assert_eq!(es.len(), 3, "a record is gone: {es:?}");
    assert_eq!(es[0]["claude_config_dir"], json!(s(&other)), "fixture: the conversation is followed into its folder");
    let at = |e: &Value| e["answered_at"].as_f64();
    assert_eq!((at(&es[0]), at(&es[1])), (Some(1_797_764_400.5), Some(1_797_586_244.0)), "the time of the last answer of each record");
    assert_eq!(entries(&r.state), es, "the file says the same");
    assert!(es[2].get("answered_at").is_none(), "a role with one record needs no time: {}", es[2]);
}

/// UPDATE4-2, the unreadable one: no time, the record stays, and a time noted at an earlier start does not stand in for it.
#[cfg(unix)]
#[test]
fn update4_an_unreadable_conversation_gets_no_time_and_stays_on_record() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig("u4unread");
    plant_copy(&r.lane, CWD, S1, &[rec("2026-12-20T11:00:00.000Z", "works")]);
    let locked = plant_copy(&r.lane, CWD, S2, &[rec("2026-12-20T12:00:00.000Z", "locked")]);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod 000");
    let mut old = entry("overseer", CWD, Some(S2), &r.lane);
    old["answered_at"] = json!(1_900_000_000.0);
    write_topology(&r.state, vec![entry("overseer", CWD, Some(S1), &r.lane), old]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).expect("chmod back");
    assert_eq!(es.len(), 2, "a record is gone: {es:?}");
    assert_eq!((es[0]["answered_at"].as_f64(), es[1].get("answered_at")), (Some(1_797_764_400.0), None), "{es:?}");
}

/// UPDATE4-2 (head 712): the working seat was cleared one minute before the save. Its new conversation has no answer yet, so the time it began
/// counts; by answers alone it would lose against the silent seat's old record.
#[test]
fn update4_a_seat_cleared_just_before_the_save_counts_from_the_start_of_its_conversation() {
    let r = rig("u4clear");
    let began = json!({"type": "user", "timestamp": "2026-12-20T11:00:00.000Z", "message": {"content": "/clear"}});
    let later = json!({"type": "user", "timestamp": "2026-12-20T11:00:30.000Z", "message": {"content": "go on"}});
    plant_copy(&r.lane, CWD, S1, &[json!({"type": "summary", "summary": "no time"}), began, later]);
    plant_copy(&r.lane, CWD, S2, &[rec("2026-12-18T09:30:44.000Z", "last words")]);
    write_topology(&r.state, vec![entry("overseer", CWD, Some(S1), &r.lane), entry("overseer", CWD, Some(S2), &r.lane)]);
    let es = boot(&r.state, &r.home, &r.lane, &r.def);
    let at: Vec<Option<f64>> = es.iter().map(|e| e["answered_at"].as_f64()).collect();
    assert_eq!(at, [Some(1_797_764_400.0), Some(1_797_586_244.0)], "{es:?}");
}

/// UPDATE4-2: two 0.15.5 records of one role (no window mark in either), in either order. The seat comes back on the conversation that
/// answered last, or (its resume failed) on a new one. At every save the record that is not running stays beside it: the silent one, or the one
/// that answered last. Only in the second case did the seat start empty.
#[cfg(unix)]
#[test]
fn update4_the_other_record_of_a_role_stays_on_record_while_the_seat_comes_back() {
    let mut wrong = Vec::new();
    for (back, came, want) in [(false, S1, (S2, true)), (true, S1, (S2, true)), (false, S4, (S1, false)), (true, S4, (S1, false))] {
        let (state, lane) = k1_lane("u4keep");
        plant_copy(&lane, CWD, S2, &[rec("2026-12-16T01:00:00Z", "silent since")]);
        let mut two = vec![entry("overseer", CWD, Some(S1), &lane), entry("overseer", CWD, Some(S2), &lane)];
        if back {
            two.reverse();
        }
        write_topology(&state, two);
        let d = k1_daemon(&state, &lane);
        let w = k1_window(&d, "overseer");
        let mut see = |when: &str, talks: &str| {
            crate::governance::persist_topology(&d);
            let rows = k1_rows(&state, "overseer");
            let got: Vec<_> = rows.iter().map(|r| (r["session_id"].as_str(), r["older"]["session_id"].as_str(), r["older"]["second_record"] == true)).collect();
            let want = if talks == S1 { (Some(S1), Some(S2), true) } else { (Some(came), Some(want.0), want.1) };
            if got != [want] {
                wrong.push(format!("reversed {back}, came back on {came}, {when}: {got:?}, wanted {want:?}"));
            }
        };
        see("the window is open, no Claude yet", S1);
        k1_registers(&w, "claude", came);
        see("its Claude registered", came);
        see("a later save", came);
        crate::state::test_stop_daemon(&d);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
