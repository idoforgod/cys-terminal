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
    }]))
    .unwrap();
    std::fs::write(dir.join(ACTIVE), &data).unwrap();
    data
}

fn rpc(daemon: &Arc<Daemon>, method: &str, params: Value) -> Value {
    match dispatch(
        daemon,
        cys::Request {
            id: json!(1),
            method: method.into(),
            params,
        },
        None,
    ) {
        Reply::Single(reply) => reply,
        _ => panic!("{method} did not return its ordinary single response"),
    }
}

fn row(daemon: &Arc<Daemon>, id: &str) -> Value {
    let reply = rpc(
        daemon,
        "queue.list",
        json!({"full":true,"include_expired":true}),
    );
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
fn clean_legacy_rehome_writes_through_the_existing_role() {
    let fixture = fx("row1-a7");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_row(&root);
    let daemon = Daemon::new(root.join("cysd.sock"));
    let receiver = p1_recorder(&daemon, &root, "row1-legacy", Some("master"));
    *receiver.surface.role.lock().unwrap() = Some("master".into());
    assert_eq!(daemon.rehome_restored_queue(), 1);
    assert_eq!(row(&daemon, ID)["text"], BODY);
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);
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
    }]))
    .unwrap();
    std::fs::write(root.join(WRITE_HOLDS_FILE), &data).unwrap();
    for name in ["original.sock", "renamed.sock"] {
        let daemon = Daemon::new(root.join(name));
        assert!(crate::codex_channel::persisted_id(&daemon, ID));
        let restored = daemon.restored_queue.lock().unwrap();
        assert_eq!(restored[0]["text"], BODY);
        assert_eq!(restored[0]["role"], "master");
    }
}
