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
            "valid" => std::fs::write(
                &hold,
                serde_json::to_vec(&json!([{
                    "kind":"handover", "reason":"outcome unknown",
                    "request_id":"original-handover", "entry_ids":[ID],
                    "body_offset":0, "held_at":now_epoch(),
                }]))
                .unwrap(),
            )
            .unwrap(),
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
        drop(receiver);
        let _expected_fence = matches!(shape, "unreadable" | "invalid")
            .then(crate::state::test_quiet_expected_persist_fail);
        crate::state::test_stop_daemon(&daemon);
    }
    assert_eq!(
        decisions,
        [
            ("missing", 1, false),
            ("valid", 0, true),
            ("unreadable", 0, true),
            ("invalid", 0, true),
        ],
        "actual rehome decisions and queue visibility"
    );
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
    let visible = row(&daemon, ID);
    assert_eq!(visible["text"], BODY);
    assert_eq!(visible["blocked_by"], "write_holds_unreadable");
    assert!(visible["blocked_since"].is_number());
    let dropped = rpc(&daemon, "queue.drop", json!({"entry_id": ID}));
    let revived = rpc(&daemon, "queue.revive", json!({"entry_id": ID}));
    daemon.persist_queue_state();
    daemon.persist_write_holds();
    let active = std::fs::read(root.join(ACTIVE)).unwrap();
    let holds = std::fs::read(root.join(WRITE_HOLDS_FILE)).unwrap();
    assert_eq!(
        dropped["ok"], false,
        "drop must refuse unknown restored custody"
    );
    assert_eq!(
        revived["ok"], false,
        "revive must refuse unknown restored custody"
    );
    assert!(!daemon.queue_wal_durable());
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
    assert_eq!(
        entries.len(),
        1,
        "exact-key lookup must not emit unrelated work"
    );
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
    independent_store
        .execute_batch("CREATE TABLE private_test_body (body TEXT);")
        .unwrap();
    independent_store
        .execute(
            "INSERT INTO private_test_body VALUES (?)",
            ["secret private body"],
        )
        .unwrap();
    drop(independent_store);
    let original = std::fs::read(&private_path).unwrap();
    let daemon = Daemon::new(root.join("cysd.sock"));
    daemon.persist_queue_state();
    let legacy: Vec<Value> =
        serde_json::from_slice(&std::fs::read(root.join(ACTIVE)).unwrap()).unwrap();
    assert_eq!(
        legacy,
        serde_json::from_slice::<Vec<Value>>(&source).unwrap()
    );
    assert_eq!(std::fs::read(private_path).unwrap(), original);
    assert!(!crate::codex_channel::handover_enabled(&daemon));
}

use crate::channel_mailbox::{Failure, Mailbox, Offer};
use cys::cys_channel_receipt::{read_status, STORE_NAME};

const FIRST_KEY: &str = "44ec816ae94d83f6765940a67604279ba2bc5fff56fb91cded07f90e0b4b93bc";
const SECOND_KEY: &str = "2faff90be047ba9825516bdb346b1b37bf7ad736971cc91a2829b6b23bc06de1";

fn offer(lane: &str) -> Offer<'_> {
    Offer {
        request_id: "req-1",
        lane,
        sender: "original sender",
        role: Some("master"),
        original_seat: "seat incarnation 661.a",
        body: BODY.as_bytes(),
        admitted_at: 37,
        receipt_key: FIRST_KEY,
    }
}

#[test]
fn row1_a3_durable_store_admission_is_idempotent_and_binds_exact_tuple() {
    let fixture = fx("row1-a3-store");
    let mut first = Mailbox::open(&fixture.dir).unwrap();
    let lane = first.lane().to_owned();
    let item = first.admit(&offer(&lane)).unwrap();
    // Treat the first response as lost. The database, rather than the old connection, supplies the answer.
    drop(first);
    let mut second = Mailbox::open(&fixture.dir).unwrap();
    assert_eq!(second.admit(&offer(&lane)), Ok(item.clone()));
    for changed in [
        Offer {
            body: b"other bytes",
            ..offer(&lane)
        },
        Offer {
            sender: "other sender",
            ..offer(&lane)
        },
        Offer {
            lane: "other lane",
            ..offer(&lane)
        },
        Offer {
            role: None,
            ..offer(&lane)
        },
        Offer {
            original_seat: "seat 661.b",
            ..offer(&lane)
        },
    ] {
        assert_eq!(second.admit(&changed), Err(Failure::Refused));
    }
    let distinct = Offer {
        request_id: "req-2",
        receipt_key: SECOND_KEY,
        ..offer(&lane)
    };
    assert_ne!(
        second.admit(&distinct).unwrap(),
        item,
        "equal bytes and admission time are distinct requests"
    );
    assert_eq!(
        read_status(&fixture.dir, FIRST_KEY)
            .unwrap()
            .unwrap()
            .client_item_id,
        item
    );
}

#[test]
fn row1_a4_held_and_reserved_body_survive_reopen_without_a_live_holder() {
    let fixture = fx("row1-a4-store");
    let mut start = Mailbox::open(&fixture.dir).unwrap();
    let lane = start.lane().to_owned();
    start.admit(&offer(&lane)).unwrap();
    let permit = start.reserve("req-1", 44).unwrap();
    start.release_unused(permit, 45).unwrap();
    let held = read_status(&fixture.dir, FIRST_KEY).unwrap().unwrap();
    assert_eq!((held.state.as_str(), held.since), ("held", 45));
    let lost = start.reserve("req-1", 46).unwrap();
    drop(lost);
    drop(start);
    let mut restart = Mailbox::open(&fixture.dir).unwrap();
    assert_eq!(restart.lane(), lane);
    assert!(matches!(
        restart.reserve("req-1", 50),
        Err(Failure::Refused)
    ));
    assert_eq!(restart.close_unsent("req-1", 50), Err(Failure::Refused));
    let held = read_status(&fixture.dir, FIRST_KEY).unwrap().unwrap();
    assert_eq!((held.state.as_str(), held.since), ("reserved", 46));
    assert_eq!(held.original_seat, "seat incarnation 661.a");
    assert_eq!(held.role.as_deref(), Some("master"));
    let db = rusqlite::Connection::open(fixture.dir.join(STORE_NAME)).unwrap();
    let body: Vec<u8> = db
        .query_row(
            "SELECT body FROM offers WHERE request_id = 'req-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(body, BODY.as_bytes());
}

#[test]
fn row1_a5_retained_key_reads_one_compact_receipt_and_checks_lane() {
    let fixture = fx("row1-a5-store");
    let wrong = fixture.dir.join("other-lane");
    std::fs::create_dir(&wrong).unwrap();
    let mut store = Mailbox::open(&fixture.dir).unwrap();
    let lane = store.lane().to_owned();
    store.admit(&offer(&lane)).unwrap();
    store
        .admit(&Offer {
            request_id: "req-2",
            receipt_key: SECOND_KEY,
            role: None,
            ..offer(&lane)
        })
        .unwrap();
    store.close_unsent("req-1", i64::MAX - 1).unwrap();
    drop(store);
    let status = read_status(&fixture.dir, FIRST_KEY).unwrap().unwrap();
    assert_eq!(status.request_id, "req-1");
    assert_eq!(status.state, "closed_unsent");
    assert_eq!(status.admitted_at, 37);
    let json = serde_json::to_string(&status).unwrap();
    assert!(!json.contains(BODY) && !json.contains("req-2") && json.len() < 512);
    assert!(read_status(&fixture.dir, "req-1").unwrap().is_none());
    assert!(read_status(&wrong, FIRST_KEY).unwrap().is_none());
    std::fs::copy(fixture.dir.join(STORE_NAME), wrong.join(STORE_NAME)).unwrap();
    assert!(read_status(&wrong, FIRST_KEY).is_err());
    assert!(read_status(&fixture.dir, SECOND_KEY).unwrap().is_some());
}

#[test]
fn row1_a6_restored_daemon_does_not_dispatch_a_real_mailbox_row() {
    let fixture = fx("row1-a6-store");
    let mut store = Mailbox::open(&fixture.dir).unwrap();
    let lane = store.lane().to_owned();
    store.admit(&offer(&lane)).unwrap();
    drop(store.reserve("req-1", 40).unwrap());
    drop(store);
    for name in ["original.sock", "renamed.sock"] {
        let daemon = Daemon::new(fixture.dir.join(name));
        assert!(!crate::codex_channel::handover_enabled(&daemon));
        daemon.persist_queue_state();
        assert!(daemon.restored_queue.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(fixture.dir.join(ACTIVE)).unwrap(), b"[]");
        assert_eq!(
            read_status(&fixture.dir, FIRST_KEY).unwrap().unwrap().state,
            "reserved"
        );
    }
}
