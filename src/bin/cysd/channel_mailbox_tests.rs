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
    rpc_from(daemon, method, params, None)
}

fn rpc_from(daemon: &Arc<Daemon>, method: &str, params: Value, peer: Option<u32>) -> Value {
    match dispatch(
        daemon,
        cys::Request {
            id: json!(1),
            method: method.into(),
            params,
        },
        peer,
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

#[cfg(unix)]
const INHERITED_SUMMARY: &str = "role=worker-old";

#[cfg(unix)]
fn start_with_custody(root: &Path) -> (Arc<Daemon>, std::fs::File) {
    let socket = root.join("cysd.sock");
    let endpoint_lock = crate::acquire_startup_lock(&socket.with_extension("lock"), &socket, root)
        .expect("hold the fixture's endpoint lock");
    let startup = crate::queue_quarantine::prepare_startup(root, &socket, Some(&endpoint_lock))
        .expect("use normal quarantine startup selection");
    let daemon = Daemon::new_from_queue_startup(socket, startup);
    if let Some(runtime) = &daemon.queue_quarantine {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while let Some(reason) = runtime.refusal() {
            assert!(
                std::time::Instant::now() < deadline && reason.contains("in progress"),
                "fixture custody never reached admission: {reason}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    (daemon, endpoint_lock)
}

#[cfg(unix)]
fn seed_quarantine_alert(root: &Path, linked: Option<bool>, incomplete_wal: bool, count: u32) {
    use crate::alert_route::{Now, PENDING_FILE};

    let mut original: Vec<Value> = serde_json::from_slice(&seed_row(root)).unwrap();
    if incomplete_wal {
        original.push(json!({"text": "membership unknown"}));
        std::fs::write(root.join(ACTIVE), serde_json::to_vec(&original).unwrap()).unwrap();
    }
    std::fs::write(root.join(WRITE_HOLDS_FILE), b"[{ unfinished").unwrap();
    let first_seen = Now::at(0.0).epoch;
    let pending = json!({
        "v": 1, "saved_at": first_seen, "routed_at": [], "cooldowns": [],
        "pending": [{
            "name": "context.threshold", "surface": 42, "first_seen": first_seen,
            "last_seen": first_seen, "count": count, "summary": INHERITED_SUMMARY,
            "admitted_as": linked.map(|_| ID), "admit_durable": linked.unwrap_or(false)
        }]
    });
    std::fs::write(
        root.join(PENDING_FILE),
        serde_json::to_vec(&pending).unwrap(),
    )
    .unwrap();
}

#[cfg(unix)]
fn check_alert_custody(cell: &str, linked: Option<bool>, incomplete_wal: bool, count: u32) {
    use crate::alert_route::{self, Now, BOOT_GRACE_SECS};
    let fixture = fx(cell);
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_quarantine_alert(&root, linked, incomplete_wal, count);
    let (daemon, _endpoint_lock) = start_with_custody(&root);
    let receiver = p1_recorder(&daemon, &root, cell, Some("cso"));
    *receiver.surface.role.lock().unwrap() = Some("cso".into());
    let now = Now::at(BOOT_GRACE_SECS + 100.0);
    alert_route::load_pending(&daemon, Now::at(0.0));
    let routed_old = alert_route::reevaluate(&daemon, now);
    let old_queue = receiver.surface.pending_queue.lock().unwrap().len();

    alert_route::handle_event(
        &daemon,
        &json!({
            "type": "event", "seq": 1, "name": "context.threshold", "category": "test",
            "surface_id": 43, "payload": {"role": "worker-fresh", "context_pct": 62, "threshold": 60}
        }),
        now,
    );
    let fresh_queue = receiver.surface.pending_queue.lock().unwrap().len();
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);

    assert_eq!(routed_old, 0, "tick must not re-admit inherited alert work");
    assert_eq!(old_queue, 0, "no inherited alert at the queue transport");
    assert_eq!(
        fresh_queue, 1,
        "new producer traffic still routes with existing gates"
    );
}

#[cfg(unix)]
#[test]
fn q15_linked_nondurable_and_durable_alerts_do_not_readmit() {
    for (tag, durable) in [("q15-volatile", false), ("q15-durable", true)] {
        check_alert_custody(tag, Some(durable), false, 3);
    }
}

#[cfg(unix)]
#[test]
fn q25_uncountable_wal_cannot_release_an_inherited_admission() {
    check_alert_custody("q25-uncountable", Some(true), true, 3);
}

#[cfg(unix)]
#[test]
fn q26_pending_before_admission_marker_is_not_fresh() {
    check_alert_custody("q26-pre-marker", None, false, 3);
}

#[cfg(unix)]
#[test]
fn q26_status_reports_archived_alert_dispositions_after_restart() {
    use crate::alert_route::{FOLDED_FILE, PENDING_FILE};

    let fixture = fx("q26-status");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_quarantine_alert(&root, None, false, 3);
    let pending = root.join(PENDING_FILE);
    let mut original: Value = serde_json::from_slice(&std::fs::read(&pending).unwrap()).unwrap();
    original["pending"].as_array_mut().unwrap().extend([
        json!({"name":"context.threshold","surface":40,"admitted_as":ID,"admit_durable":true,"count":0}),
        json!({"name":"context.threshold","surface":41,"admitted_as":ID,"admit_durable":false,"count":2}),
    ]);
    std::fs::write(&pending, original.to_string()).unwrap();
    let folded = format!(
        "{}\n",
        json!({"name":"context.threshold","surface":42,"count":7,"summary":"private alert summary"})
    );
    std::fs::write(root.join(FOLDED_FILE), &folded).unwrap();
    std::fs::write(root.join(format!("{FOLDED_FILE}.1")), folded).unwrap();

    let (daemon, endpoint_lock) = start_with_custody(&root);
    let first = rpc(&daemon, "org.status", json!({}));
    let expected = json!({
        "linked_durable": {"records":1, "observations":0},
        "linked_non_durable": {"records":1, "observations":2},
        "pre_marker": {"records":1, "observations":3},
        "folded": {"records":1, "observations":7},
        "unclassified_sources": 0,
    });
    let notice = &first["result"]["queue_quarantine"];
    assert_eq!(notice["alert_dispositions"], expected, "{notice}");
    let line = notice["line"].as_str().unwrap();
    for text in [
        "Pre-marker alerts held: 1 record(s), 3 observation(s).",
        "Recorded durable links held: 1 record(s), 0 observation(s).",
        "Recorded non-durable links held: 1 record(s), 2 observation(s).",
        "Folded alerts held: 1 record(s), 7 observation(s).",
    ] {
        assert!(line.contains(text), "missing {text}: {line}");
    }
    assert!(!notice.to_string().contains("private alert summary"));
    assert!(!notice.to_string().contains(INHERITED_SUMMARY));
    crate::state::test_stop_daemon(&daemon);
    drop(daemon);
    drop(endpoint_lock);

    original["pending"][0]["count"] = json!(99);
    std::fs::write(pending, original.to_string()).unwrap();
    let (restarted, _endpoint_lock) = start_with_custody(&root);
    let after = rpc(&restarted, "org.status", json!({}));
    let after = &after["result"]["queue_quarantine"];
    assert_eq!(after["alert_dispositions"], expected, "{after}");
    assert_eq!(after["id"], notice["id"]);
    assert_eq!(after["revision"], notice["revision"]);
    crate::state::test_stop_daemon(&restarted);
}

#[cfg(unix)]
#[test]
pub(crate) fn q26_status_distinguishes_unclassified_alert_sources_from_no_alerts() {
    use crate::alert_route::PENDING_FILE;

    let fixture = fx("q26-status-damaged");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_quarantine_alert(&root, None, false, 3);
    std::fs::write(root.join(PENDING_FILE), [0xff]).unwrap();
    let (daemon, _endpoint_lock) = start_with_custody(&root);
    let status = rpc(&daemon, "org.status", json!({}));
    let notice = &status["result"]["queue_quarantine"];
    assert_eq!(
        notice["alert_dispositions"]["unclassified_sources"], 1,
        "{notice}"
    );
    assert!(notice["line"].as_str().unwrap().contains(
        "Alert counts are incomplete: 1 archived source(s) could not be fully classified."
    ));
    crate::state::test_stop_daemon(&daemon);
}

#[cfg(unix)]
#[test]
pub(crate) fn a1_12_unbound_body_uses_the_normal_waiting_path_without_inherited_rows() {
    let fixture = fx("a1-12");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_row(&root);
    std::fs::write(root.join(WRITE_HOLDS_FILE), b"[{ unfinished").unwrap();
    let (daemon, _endpoint_lock) = start_with_custody(&root);
    let mut receiver = p1_recorder(&daemon, &root, "a1-12", Some("worker-fresh"));
    *receiver.surface.role.lock().unwrap() = Some("worker-fresh".into());
    let reply = rpc_from(
        &daemon,
        "surface.send_text",
        json!({"surface_id": receiver.surface.id, "text": "new held body"}),
        Some(std::process::id()),
    );
    let written = receiver.barrier();
    let old_live = crate::governance::locate_queue_entry(&daemon, ID, None).is_some();
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);

    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["result"]["held"], "awaiting_submit", "{reply}");
    assert!(
        written.is_empty(),
        "unbound body is still untyped: {written:?}"
    );
    assert!(
        !old_live,
        "ordinary lookup exposed the archived inherited ID"
    );
}

#[cfg(unix)]
#[test]
fn q37_folded_survivor_cannot_supply_the_fresh_same_key_count_or_text() {
    use crate::alert_route::{self, Now, BOOT_GRACE_SECS, FOLDED_FILE};
    let fixture = fx("q37-folded");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_row(&root);
    std::fs::write(root.join(WRITE_HOLDS_FILE), b"[{ unfinished").unwrap();
    let first_seen = Now::at(0.0).epoch;
    let cold = json!({
        "folded_at": first_seen, "name": "context.threshold", "surface": 42,
        "detail": null, "first_seen": first_seen, "last_seen": first_seen,
        "count": 7, "summary": "role=worker-old context=91% threshold=60%", "reason": "folded"
    });
    // This is the surviving folded input from an interrupted rewrite. The first
    // real tick must decide its custody before merge or admission.
    std::fs::write(root.join(FOLDED_FILE), format!("{cold}\n")).unwrap();
    let (daemon, _endpoint_lock) = start_with_custody(&root);
    alert_route::load_pending(&daemon, Now::at(0.0));
    let now = Now::at(BOOT_GRACE_SECS + 100.0);
    let fresh = json!({
        "type": "event", "seq": 1, "name": "context.threshold", "category": "test",
        "surface_id": 42, "payload": {"role": "worker-fresh", "context_pct": 62, "threshold": 60}
    });
    let expected = alert_route::render_text(&alert_route::summarize(&fresh).unwrap(), 1);
    alert_route::handle_event(&daemon, &fresh, now);
    let receiver = p1_recorder(&daemon, &root, "q37-folded", Some("cso"));
    *receiver.surface.role.lock().unwrap() = Some("cso".into());
    let routed = alert_route::reevaluate(&daemon, now);
    let actual: Vec<_> = receiver
        .surface
        .pending_queue
        .lock()
        .unwrap()
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);

    assert_eq!(routed, 1, "one new routed contribution");
    assert_eq!(actual, [expected], "no inherited summary or repeat count");
}

#[cfg(unix)]
#[test]
fn a1_06_known_hold_leaves_unrelated_restored_work_deliverable() {
    let fixture = fx("a1-06");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    let mut rows: Vec<Value> = serde_json::from_slice(&seed_row(&root)).unwrap();
    const OTHER: &str = "q661.2";
    const OTHER_BODY: &str = "independent legacy body";
    let mut ordinary = rows[0].clone();
    ordinary["id"] = json!(OTHER);
    ordinary["seq"] = json!(2);
    ordinary["text"] = json!(OTHER_BODY);
    rows.push(ordinary);
    std::fs::write(root.join(ACTIVE), serde_json::to_vec(&rows).unwrap()).unwrap();
    let known = json!([{
        "kind":"handover", "reason":"outcome unknown", "request_id":"held-1",
        "entry_ids":[ID], "body_offset":0, "held_at":now_epoch(),
    }]);
    std::fs::write(
        root.join(WRITE_HOLDS_FILE),
        serde_json::to_vec(&known).unwrap(),
    )
    .unwrap();

    let daemon = Daemon::new(root.join("cysd.sock"));
    let mut receiver = p1_recorder(&daemon, &root, "a1-06", Some("master"));
    *receiver.surface.role.lock().unwrap() = Some("master".into());
    receiver.install_always_admit();
    crate::governance::h_paint(&receiver.surface, crate::governance::H_IDLE_SCREEN);
    *receiver.surface.last_output.lock().unwrap() =
        std::time::Instant::now() - std::time::Duration::from_secs(60);
    let moved = daemon.rehome_restored_queue();
    let sent = rpc(
        &daemon,
        "queue.deliver",
        json!({"surface_id": receiver.surface.id, "entry_id": OTHER}),
    );
    let written = receiver.barrier();
    let kept = row(&daemon, ID);
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);

    assert_eq!(moved, 1);
    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(sent["result"]["queue_entry_id"], OTHER);
    assert_eq!(kept["restored"], true);
    let observed = String::from_utf8(written).unwrap();
    assert!(observed.contains(OTHER_BODY), "{observed}");
    assert!(!observed.contains(BODY), "{observed}");
}

#[cfg(unix)]
#[test]
fn a1_11_converted_send_and_its_return_cannot_replay_the_archived_body() {
    let fixture = fx("a1-11");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    seed_row(&root);
    std::fs::write(root.join(WRITE_HOLDS_FILE), b"[{ unfinished").unwrap();
    let (daemon, _endpoint_lock) = start_with_custody(&root);
    let mut receiver = p1_recorder(&daemon, &root, "a1-11", Some("master"));
    *receiver.surface.role.lock().unwrap() = Some("master".into());
    crate::governance::h_paint(&receiver.surface, crate::governance::H_IDLE_SCREEN);
    *receiver.surface.last_output.lock().unwrap() =
        std::time::Instant::now() - std::time::Duration::from_secs(60);
    let sid = receiver.surface.id;
    let peer = Some(std::process::id());
    let sent = rpc_from(
        &daemon,
        "surface.send_text",
        json!({"surface_id": sid, "text": "new converted body"}),
        peer,
    );
    let paired = rpc_from(
        &daemon,
        "surface.send_key",
        json!({"surface_id": sid, "key": "Return", "pair_return": true}),
        peer,
    );
    let pending_len = receiver.surface.pending_queue.lock().unwrap().len();
    let written = receiver.barrier();
    let inherited = crate::governance::locate_queue_entry(&daemon, ID, None).is_some();
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);

    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(sent["result"]["converted"], "one_job", "{sent}");
    assert_eq!(sent["result"]["durable"], true, "{sent}");
    assert_eq!(paired["ok"], true, "{paired}");
    assert_eq!(paired["result"]["absorbed"], true, "{paired}");
    assert_eq!(pending_len, 1);
    assert!(written.is_empty(), "{written:?}");
    assert!(
        !inherited,
        "converted send must not rediscover old live membership"
    );
}

#[cfg(unix)]
fn check_force_permission(quarantined: bool) {
    let fixture = fx("force-permission");
    let root = fixture.dir.join("restart");
    std::fs::create_dir(&root).unwrap();
    if quarantined {
        seed_row(&root);
        std::fs::write(root.join(WRITE_HOLDS_FILE), b"[{ unfinished").unwrap();
    }
    std::fs::write(
        fixture.dir.join("acl.json"),
        r#"{"default":"allow","rules":[{"from":"worker-denied","to":"master","allow":false}]}"#,
    )
    .unwrap();
    let (daemon, _endpoint_lock) = start_with_custody(&root);
    let mut receiver = p1_recorder(&daemon, &root, "q09", Some("master"));
    *receiver.surface.role.lock().unwrap() = Some("master".into());
    receiver.install_always_admit();
    crate::governance::h_paint(&receiver.surface, crate::governance::H_IDLE_SCREEN);
    *receiver.surface.last_output.lock().unwrap() =
        std::time::Instant::now() - std::time::Duration::from_secs(60);
    let sid = receiver.surface.id;
    let new = rpc(
        &daemon,
        "surface.send_text",
        json!({"surface_id": sid, "queued": true, "text": "healthy positive writer"}),
    );
    let new_id = new["result"]["queue_entry_id"].clone();
    let moved = daemon.rehome_restored_queue();
    let old = rpc(
        &daemon,
        "queue.deliver",
        json!({"surface_id": sid, "entry_id": ID}),
    );
    let denied_peer = crate::agent_queue_tests::pkg1_pane_caller(&daemon, "worker-denied");
    let denied = rpc_from(
        &daemon,
        "queue.deliver",
        json!({"surface_id": sid, "entry_id": new_id}),
        Some(denied_peer),
    );
    let sent = rpc(
        &daemon,
        "queue.deliver",
        json!({"surface_id": sid, "entry_id": new_id}),
    );
    daemon.persist_queue_state();
    let bytes = receiver.barrier();
    let old_live = crate::governance::locate_queue_entry(&daemon, ID, None).is_some();
    drop(receiver);
    crate::state::test_stop_daemon(&daemon);

    assert_eq!(new["result"]["durable"], true, "{new}");
    assert_eq!(denied["error"]["code"], "acl_denied", "{denied}");
    assert_eq!(moved, 0, "role rebind must not restore inherited work");
    assert_eq!(old["ok"], false, "{old}");
    assert_eq!(sent["ok"], true, "{sent}");
    assert!(!old_live, "snapshot cannot republish inherited IDs");
    let written = String::from_utf8(bytes).unwrap();
    assert_eq!(written.matches("healthy positive writer").count(), 1);
    assert!(!written.contains(BODY), "{written}");
}

#[cfg(unix)]
#[test]
fn a2_19_verified_role_and_existing_acl_allow_healthy_force() {
    check_force_permission(false);
}

#[cfg(unix)]
#[test]
fn q09_quarantined_id_never_rebinds_and_force_keeps_the_existing_acl() {
    check_force_permission(true);
}
