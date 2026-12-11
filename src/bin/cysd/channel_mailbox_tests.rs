//! Slice A controls through actual startup and legacy queue entry points.
use crate::agent_queue_tests::{fx, p1_recorder};
use crate::handlers::{dispatch, Reply};
use crate::state::{now_epoch, Daemon, WRITE_HOLDS_FILE};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const ACTIVE: &str = "queue-state.json";
const ID: &str = "q661.1";
const BODY: &str = "slice-a original protected body";

fn seed_row(dir: &Path) -> Vec<u8> {
    let data = serde_json::to_vec_pretty(&json!([{
        "id": ID, "seq": 1, "surface_id": 661, "role": "master",
        "text": BODY, "enqueued_at": now_epoch(), "origin": "send",
        "from": "surface:42", "ttl_secs": 0,
    }])).unwrap();
    std::fs::write(dir.join(ACTIVE), &data).unwrap();
    data
}

fn rpc(daemon: &Arc<Daemon>, method: &str, params: Value) -> Value {
    match dispatch(daemon, cys::Request { id: json!(1), method: method.into(), params }, None) {
        Reply::Single(reply) => reply,
        _ => panic!("{method} did not return its ordinary single response"),
    }
}

fn row(daemon: &Arc<Daemon>, id: &str) -> Value {
    let reply = rpc(daemon, "queue.list", json!({"full":true,"include_expired":true}));
    assert_eq!(reply["ok"], true);
    reply["result"]["entries"]
        .as_array()
        .expect("queue list supplies entries")
        .iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("{id} was hidden: {reply}"))
        .clone()
}

#[cfg(unix)]
#[test]
fn row1_a1_restore_distinguishes_missing_valid_unreadable_and_invalid_holds() {
    let fixture = fx("row1-a1");
    let mut decisions = Vec::new();
    for shape in ["missing", "valid", "unreadable", "invalid"] {
        let root = fixture.dir.join(shape);
        std::fs::create_dir(&root).unwrap();
        seed_row(&root);
        let hold = root.join(WRITE_HOLDS_FILE);
        match shape {
            "missing" => {}
            "valid" => std::fs::write(&hold, serde_json::to_vec(&json!([{
                "kind":"handover", "reason":"outcome unknown",
                "request_id":"original-handover", "entry_ids":[ID],
                "body_offset":0, "held_at":now_epoch(),
            }])).unwrap()).unwrap(),
            "unreadable" => std::fs::create_dir(&hold).unwrap(),
            "invalid" => std::fs::write(&hold, b"[{").unwrap(),
            _ => unreachable!(),
        }
        let daemon = Daemon::new(root.join("cysd.sock"));
        assert_eq!(row(&daemon, ID)["text"], BODY);
        let receiver = p1_recorder(&daemon, &root, "row1-restore", Some("master"));
        *receiver.surface.role.lock().unwrap() = Some("master".into());
        let moved = daemon.rehome_restored_queue();
        let visible = row(&daemon, ID);
        decisions.push((shape, moved, visible["restored"] == true));
    }
    assert_eq!(decisions, [
        ("missing", 1, false),
        ("valid", 0, true),
        ("unreadable", 0, true),
        ("invalid", 0, true),
    ], "actual rehome decisions and queue visibility");
}

#[test]
fn row1_a2_invalid_hold_cannot_be_dropped_or_rewritten_by_snapshot() {
    let fixture = fx("row1-a2");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    let source = seed_row(&root);
    let bad = b"{ unfinished hold";
    std::fs::write(root.join(WRITE_HOLDS_FILE), bad).unwrap();
    let daemon = Daemon::new(root.join("cysd.sock"));
    assert_eq!(row(&daemon, ID)["text"], BODY);
    let dropped = rpc(&daemon, "queue.drop", json!({"entry_id": ID}));
    daemon.persist_queue_state();
    daemon.persist_write_holds();
    let active = std::fs::read(root.join(ACTIVE)).unwrap();
    let holds = std::fs::read(root.join(WRITE_HOLDS_FILE)).unwrap();
    assert_eq!(dropped["ok"], false, "drop must refuse unknown restored custody");
    assert_eq!(active, source, "snapshot must retain original WAL bytes");
    assert_eq!(holds, bad, "snapshot must retain original hold bytes");
    let again = Daemon::new(root.join("cysd.sock"));
    assert_eq!(row(&again, ID)["text"], BODY);
}

#[cfg(unix)]
#[test]
fn row1_a7_clean_legacy_rehome_never_needs_a_new_channel_store() {
    let fixture = fx("row1-a7");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_row(&root);
    std::fs::create_dir(root.join("codex-channel-v1.sqlite")).unwrap();
    let daemon = Daemon::new(root.join("cysd.sock"));
    let receiver = p1_recorder(&daemon, &root, "row1-legacy", Some("master"));
    *receiver.surface.role.lock().unwrap() = Some("master".into());
    assert_eq!(daemon.rehome_restored_queue(), 1);
    assert_eq!(row(&daemon, ID)["text"], BODY);
}

#[test]
fn row1_a3_duplicate_restored_request_never_changes_body_or_route() {
    let fixture = fx("row1-a3");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    let source = seed_row(&root);
    let mut rows: Vec<Value> = serde_json::from_slice(&source).unwrap();
    let mut conflict = rows[0].clone();
    conflict["text"] = json!("different body for the same immutable ID");
    conflict["role"] = json!("another role");
    rows.push(conflict);
    std::fs::write(root.join(ACTIVE), serde_json::to_vec(&rows).unwrap()).unwrap();
    let daemon = Daemon::new(root.join("cysd.sock"));
    let restored = daemon.restored_queue.lock().unwrap();
    assert_eq!(restored.len(), 1, "legacy duplicate control");
    assert_eq!(restored[0]["text"], BODY);
    assert_eq!(restored[0]["role"], "master");
}

#[test]
fn row1_a4_known_legacy_handover_remains_bound_across_reopen() {
    let fixture = fx("row1-a4");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_row(&root);
    let data = serde_json::to_vec(&json!([{
        "kind":"handover", "reason":"outcome unknown", "request_id":"held-1",
        "entry_ids":[ID], "body_offset":0, "held_at":now_epoch(),
    }])).unwrap();
    std::fs::write(root.join(WRITE_HOLDS_FILE), &data).unwrap();
    for name in ["original.sock", "renamed.sock"] {
        let daemon = Daemon::new(root.join(name));
        assert!(crate::codex_channel::persisted_id(&daemon, ID));
        let restored = daemon.restored_queue.lock().unwrap();
        assert_eq!(restored[0]["text"], BODY);
        assert_eq!(restored[0]["role"], "master");
    }
}

#[test]
fn row1_a5_keyed_lookup_does_not_list_other_restored_work() {
    let fixture = fx("row1-a5");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    let source = seed_row(&root);
    let mut rows: Vec<Value> = serde_json::from_slice(&source).unwrap();
    let mut other = rows[0].clone();
    other["id"] = json!("q661.2");
    other["seq"] = json!(2);
    rows.push(other);
    std::fs::write(root.join(ACTIVE), serde_json::to_vec(&rows).unwrap()).unwrap();
    let daemon = Daemon::new(root.join("renamed.sock"));
    let result = rpc(&daemon, "queue.list", json!({"entry_id":ID}));
    assert_eq!(result["ok"], true);
    let entries = result["result"]["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "exact-key lookup must not emit unrelated work");
    assert_eq!(entries[0]["id"], ID);
    assert!(entries[0].get("text").is_none());
}

#[test]
fn row1_a6_dark_start_does_not_project_unowned_private_body_into_legacy_wal() {
    let fixture = fx("row1-a6");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    let source = seed_row(&root);
    let private_path = root.join("codex-channel-v1.sqlite");
    let independent_store = rusqlite::Connection::open(&private_path).unwrap();
    independent_store.execute_batch("CREATE TABLE private_test_body (body TEXT);").unwrap();
    independent_store.execute("INSERT INTO private_test_body VALUES (?)", ["secret private body"]).unwrap();
    drop(independent_store);
    let original = std::fs::read(&private_path).unwrap();
    let daemon = Daemon::new(root.join("cysd.sock"));
    daemon.persist_queue_state();
    let legacy: Vec<Value> = serde_json::from_slice(&std::fs::read(root.join(ACTIVE)).unwrap()).unwrap();
    assert_eq!(legacy, serde_json::from_slice::<Vec<Value>>(&source).unwrap());
    assert_eq!(std::fs::read(private_path).unwrap(), original);
    assert!(!crate::codex_channel::handover_enabled(&daemon));
}
