//! 0.15.4 item 3 (app product request item 3) — "this seat needs the owner" as a record: feed kind `owner-need`.
//!
//! The contract (head ruling RULING-ITEMS-3-5, notes NOTE-item3):
//!   · only a `master` seat of THIS daemon (a head, or the CEO on the base daemon) may open one - identified by the kernel
//!     peer pid, never by a parameter; a worker, cso, a no-pane process: refused;
//!   · the daemon builds the record (role, line, id, title); the caller supplies only ONE line (<= 200 chars, no control
//!     characters); tier is d, never auto-routed, never mirrored, `--wait` refused;
//!   · at most 3 pending per role; the same pending line again returns the existing id;
//!   · closed ONLY by the opener (`answered` / `withdrawn`, matched by ROLE - surface numbers do not survive a daemon
//!     restart) or by the owner's GUI (operator token, `answered-by-owner`); not by any other seat, not by the app;
//!   · no expiry: it stays pending across a daemon restart until closed;
//!   · additive per-seat key `needs_owner` in `org.status` and `surface.list` rows, bound by role; nothing else in a row changes;
//!   · `feed.list` with `kind=owner-need` answers only owner-need items that are not daemon-issued (a daemon alarm never
//!     appears in the list); without `kind` the rows and their keys are exactly as before;
//!   · events `owner_need.opened` / `owner_need.closed`.
//!
//! Honest limit (same sentence the product writes for its owner grade): governance grade, not a security boundary - a
//! same-UID process that reads `operator.token` and writes raw RPC is not stopped.
//!
//! This file uses ONLY the existing public API (dispatch, create_surface, caller_cache, Daemon::new), so it compiles on the
//! tree before the feature and the RED can be observed for the production reason (the feature is missing), as
//! `team_gate_tests.rs` does.
#![cfg(test)]

use crate::handlers::{dispatch, Reply};
use crate::state::{Daemon, FeedItem};
use cys::Request;
use serde_json::{json, Value};
use std::sync::Arc;

const KIND: &str = "owner-need";

fn rpc(daemon: &Arc<Daemon>, pid: Option<u32>, method: &str, params: Value) -> Value {
    let req = Request { id: json!(1), method: method.into(), params };
    match dispatch(daemon, req, pid) {
        Reply::Single(v) => v,
        _ => panic!("{method} must answer with a single reply"),
    }
}

fn open(daemon: &Arc<Daemon>, pid: Option<u32>, line: &str) -> Value {
    rpc(daemon, pid, "feed.push", json!({"kind": KIND, "title": "t", "body": line, "wait": false, "tier": "d"}))
}

fn close(daemon: &Arc<Daemon>, pid: Option<u32>, rid: &str, decision: &str, token: Option<&str>) -> Value {
    let mut params = json!({"request_id": rid, "decision": decision});
    if let Some(t) = token {
        params["operator_token"] = json!(t);
    }
    rpc(daemon, pid, "feed.reply", params)
}

fn rid_of(r: &Value) -> String {
    r["result"]["request_id"].as_str().unwrap_or_else(|| panic!("no request_id in {r}")).to_string()
}

fn item(daemon: &Arc<Daemon>, rid: &str) -> Option<FeedItem> {
    daemon.feed_items.lock().unwrap().iter().find(|i| i.request_id == rid).cloned()
}

fn count_kind(daemon: &Arc<Daemon>) -> usize {
    daemon.feed_items.lock().unwrap().iter().filter(|i| i.kind == KIND).count()
}

fn events_named(daemon: &Arc<Daemon>, name: &str) -> Vec<Value> {
    daemon.bus.replay_after(0).into_iter().filter(|e| e["name"].as_str() == Some(name)).collect()
}

fn seat_row(daemon: &Arc<Daemon>, method: &str, sid: u64) -> Value {
    let r = rpc(daemon, None, method, json!({}));
    r["result"]["surfaces"]
        .as_array()
        .unwrap_or_else(|| panic!("{method} has no surfaces: {r}"))
        .iter()
        .find(|row| row["surface_id"].as_u64() == Some(sid))
        .cloned()
        .unwrap_or_else(|| panic!("{method}: seat {sid} not listed"))
}

fn tmp_daemon_auto_route_on(tag: &str) -> Arc<Daemon> {
    let _g = crate::governance::PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let auto_env = crate::governance::ReapEnvGuard::set(&[("CYS_APPROVE_AUTO_ROUTE", "1")]);
    let d = crate::team_gate_tests::tmp_daemon(tag, false);
    drop(auto_env);
    d
}

fn plant(daemon: &Arc<Daemon>, rid: &str, kind: &str, status: &str, body: &str) {
    daemon.feed_items.lock().unwrap().push(FeedItem {
        request_id: rid.into(),
        kind: kind.into(),
        title: "planted".into(),
        body: body.into(),
        surface_id: None,
        status: status.into(),
        decision: None,
        created_at: crate::state::now_epoch(),
        resolved_at: None,
        tier: None,
        publisher_pid: None,
        publisher_pgid: None,
        publisher_surface: None,
        risk_class: None,
        auto_route: false,
        resolver_surface: None,
        resolver_pid: None,
    });
}

use crate::team_gate_tests::{seat, tmp_daemon};

// ── acceptance part 1: a head opens one -> listed with seat and time, event arrives ──────────────────────────────

#[test]
fn owner_need_open_by_master_is_listed_with_role_and_time() {
    let d = tmp_daemon("on-open", false);
    let sid = seat(&d, "master", 730_001);
    let before = crate::state::now_epoch();
    let r = open(&d, Some(730_001), "need the owner's decision on the update window");
    assert_eq!(r["ok"], json!(true), "a master seat's open was refused: {r}");
    assert_eq!(r["result"]["owner_need_gate"], json!(1), "the reply carries no gate marker: this daemon does not know the kind: {r}");
    let rid = rid_of(&r);
    assert!(rid.starts_with("on-"), "the daemon builds the id: {rid}");
    let it = item(&d, &rid).expect("item stored");
    assert_eq!(it.kind, KIND);
    assert_eq!(it.status, "pending");
    assert_eq!(it.tier.as_deref(), Some("d"));
    assert_eq!(it.surface_id, Some(sid), "the record names the kernel-derived seat, not a parameter");
    assert!(it.created_at >= before, "since = created_at");
    let body: Value = serde_json::from_str(&it.body).unwrap_or_else(|e| panic!("body is not daemon-built JSON ({e}): {}", it.body));
    assert_eq!(body["v"], json!(1));
    assert_eq!(body["role"], json!("master"));
    assert_eq!(body["line"], json!("need the owner's decision on the update window"));
    let list = rpc(&d, None, "feed.list", json!({"kind": KIND, "status": "pending"}));
    let rows = list["result"]["items"].as_array().expect("items").clone();
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["request_id"], json!(rid));
}

#[test]
fn owner_need_open_publishes_opened_event() {
    let d = tmp_daemon("on-event", false);
    seat(&d, "master", 730_002);
    let r = open(&d, Some(730_002), "question for the owner");
    let rid = rid_of(&r);
    let evs = events_named(&d, "owner_need.opened");
    assert_eq!(evs.len(), 1, "no owner_need.opened event: {:?}", d.bus.replay_after(0).iter().map(|e| e["name"].clone()).collect::<Vec<_>>());
    assert_eq!(evs[0]["payload"]["request_id"], json!(rid));
    assert_eq!(evs[0]["payload"]["role"], json!("master"));
    assert_eq!(evs[0]["payload"]["line"], json!("question for the owner"));
}

#[test]
fn owner_need_head_of_a_department_lane_may_open() {
    let d = tmp_daemon("on-dept", true);
    seat(&d, "master", 730_003);
    let r = open(&d, Some(730_003), "a head asks the owner");
    assert_eq!(r["result"]["owner_need_gate"], json!(1), "a department head (master of a lane daemon) could not open: {r}");
    assert_eq!(count_kind(&d), 1);
}

// ── who may open ─────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn owner_need_open_by_non_master_or_no_pane_caller_is_refused() {
    let d = tmp_daemon("on-who", false);
    seat(&d, "worker", 730_010);
    seat(&d, "cso", 730_011);
    seat(&d, "reviewer-codex", 730_012);
    for (pid, who) in [(Some(730_010), "worker"), (Some(730_011), "cso"), (Some(730_012), "reviewer"), (None, "no-pane process"), (Some(999_999), "unknown pid")] {
        let r = open(&d, pid, "forged ask");
        assert_eq!(r["ok"], json!(false), "{who} opened an owner-need: {r}");
        assert_eq!(r["error"]["code"], json!("forbidden"), "{who}: {r}");
    }
    assert_eq!(count_kind(&d), 0, "a refused open left a record");
}

#[test]
fn owner_need_open_refuses_wait_and_bad_lines_without_side_effects() {
    let d = tmp_daemon("on-fmt", false);
    seat(&d, "master", 730_020);
    let long = "x".repeat(201);
    let bad: Vec<(&str, Value)> = vec![
        ("empty", json!({"kind": KIND, "title": "t", "body": "   ", "wait": false})),
        ("201 chars", json!({"kind": KIND, "title": "t", "body": long, "wait": false})),
        ("newline", json!({"kind": KIND, "title": "t", "body": "two\nlines", "wait": false})),
        ("nul", json!({"kind": KIND, "title": "t", "body": "a\u{0}b", "wait": false})),
        ("bidi override", json!({"kind": KIND, "title": "t", "body": "a\u{202e}b", "wait": false})),
        ("wait", json!({"kind": KIND, "title": "t", "body": "fine line", "wait": true})),
    ];
    for (what, params) in bad {
        let r = rpc(&d, Some(730_020), "feed.push", params);
        assert_eq!(r["ok"], json!(false), "{what} was accepted: {r}");
    }
    assert_eq!(count_kind(&d), 0);
    let ok = open(&d, Some(730_020), &"x".repeat(200));
    assert_eq!(ok["ok"], json!(true), "a 200-char line is the limit and must pass: {ok}");
}

#[test]
fn owner_need_limit_is_three_pending_and_a_same_line_is_idempotent() {
    let d = tmp_daemon("on-limit", false);
    seat(&d, "master", 730_030);
    let a = rid_of(&open(&d, Some(730_030), "ask one"));
    let _b = rid_of(&open(&d, Some(730_030), "ask two"));
    let _c = rid_of(&open(&d, Some(730_030), "ask three"));
    let again = open(&d, Some(730_030), "ask one");
    assert_eq!(again["ok"], json!(true), "{again}");
    assert_eq!(rid_of(&again), a, "the same pending line must return the existing id");
    assert_eq!(count_kind(&d), 3, "a repeated line created a record");
    let fourth = open(&d, Some(730_030), "ask four");
    assert_eq!(fourth["ok"], json!(false), "a fourth pending record was accepted: {fourth}");
    assert_eq!(fourth["error"]["code"], json!("owner_need_limit"), "{fourth}");
    assert_eq!(count_kind(&d), 3);
    // closing one frees a place
    assert_eq!(close(&d, Some(730_030), &a, "withdrawn", None)["ok"], json!(true));
    assert_eq!(open(&d, Some(730_030), "ask four")["ok"], json!(true));
}

// ── acceptance part 2: he answers -> closed ──────────────────────────────────────────────────────────────────────

#[test]
fn owner_need_opener_closes_answered_or_withdrawn_and_closed_event_fires() {
    let d = tmp_daemon("on-close", false);
    seat(&d, "master", 730_040);
    let a = rid_of(&open(&d, Some(730_040), "ask answered"));
    let b = rid_of(&open(&d, Some(730_040), "ask withdrawn"));
    let ra = close(&d, Some(730_040), &a, "answered", None);
    assert_eq!(ra["ok"], json!(true), "the opener could not close its record: {ra}");
    let rb = close(&d, Some(730_040), &b, "withdrawn", None);
    assert_eq!(rb["ok"], json!(true), "{rb}");
    let ia = item(&d, &a).unwrap();
    assert_eq!((ia.status.as_str(), ia.decision.as_deref()), ("resolved", Some("answered")));
    assert_eq!(item(&d, &b).unwrap().decision.as_deref(), Some("withdrawn"));
    let evs = events_named(&d, "owner_need.closed");
    assert_eq!(evs.len(), 2, "owner_need.closed events: {evs:?}");
    assert_eq!(evs[0]["payload"]["request_id"], json!(a));
    assert_eq!(evs[0]["payload"]["decision"], json!("answered"));
    // closed twice: the second is refused, nothing changes
    assert_eq!(close(&d, Some(730_040), &a, "withdrawn", None)["ok"], json!(false));
    // a closed record no longer counts as pending
    let list = rpc(&d, None, "feed.list", json!({"kind": KIND, "status": "pending"}));
    assert_eq!(list["result"]["items"].as_array().map(|v| v.len()), Some(0), "{list}");
}

#[test]
fn owner_need_only_the_opener_closes_and_the_operator_token_changes_nothing() {
    // CUT R1 (codex F1): no owner-GUI close path, no `answered-by-owner`: an operator-token holder in a worker pane (or a plain process with
    // the token) must NOT be able to write a decision that reads as the owner's. Only the opener's ROLE closes, with answered / withdrawn.
    let d = tmp_daemon("on-closer", false);
    seat(&d, "master", 730_050);
    seat(&d, "worker", 730_051);
    let tok = d.operator_token.clone().expect("a test daemon issues an operator token");
    let rid = rid_of(&open(&d, Some(730_050), "who may close this"));
    // CEO A5990: whoever shows the app's token from inside a window is refused for that, before the record is looked at.
    let callers: [(Option<u32>, Option<&str>, &str, &str); 4] = [
        (Some(730_051), None, "owner_need_close_denied", "a worker"),
        (None, None, "owner_need_close_denied", "a no-pane process"),
        (Some(730_051), Some(tok.as_str()), "token_from_a_window", "a worker pane holding the operator token"),
        (None, Some(tok.as_str()), "owner_need_close_denied", "a no-pane process holding the operator token (the old GUI path)"),
    ];
    for (pid, token, code, who) in callers {
        for dec in ["answered", "withdrawn", "answered-by-owner", "allow", "deny", "dismissed"] {
            let r = close(&d, pid, &rid, dec, token);
            assert_eq!(r["ok"], json!(false), "{who} closed another seat's record with `{dec}`: {r}");
            assert_eq!(r["error"]["code"], json!(code), "{who} / {dec}: {r}");
            let now = item(&d, &rid).expect("a refused close took the record away");
            assert_eq!((now.status.as_str(), now.decision.as_deref()), ("pending", None), "{who} / {dec}: the record did not stay open");
        }
    }
    assert_eq!(item(&d, &rid).unwrap().status, "pending", "a refused close changed the record");
    // the opener: only its own two words
    for dec in ["answered-by-owner", "allow", "deny", "dismissed", "whatever"] {
        let r = close(&d, Some(730_050), &rid, dec, None);
        assert_eq!(r["ok"], json!(false), "the opener closed with `{dec}`: {r}");
    }
    let r = close(&d, Some(730_050), &rid, "answered", None);
    assert_eq!(r["ok"], json!(true), "the opener could not close its own record: {r}");
    assert_eq!(item(&d, &rid).unwrap().decision.as_deref(), Some("answered"));
    assert_eq!(events_named(&d, "owner_need.closed").len(), 1);
}

#[test]
fn owner_need_no_source_claims_the_owner() {
    // CUT R1: no record can carry a decision that claims the owner - the word is gone from the rules and the daemon (tests excluded).
    let lib = include_str!("../../owner_need.rs");
    let lib_prod = &lib[..lib.find("#[cfg(test)]").expect("test module boundary")];
    assert!(!lib_prod.contains("answered-by-owner"), "src/owner_need.rs still names the owner's decision word");
    assert!(!lib_prod.contains("ANSWERED_BY_OWNER"), "src/owner_need.rs still has the owner's decision constant");
    let handlers = include_str!("handlers.rs");
    assert!(!handlers.contains("answered-by-owner"), "handlers.rs still names the owner's decision word");
}

// ── no expiry, restart ───────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn owner_need_survives_a_daemon_restart_pending_and_the_new_head_seat_closes_it_by_role() {
    let d = tmp_daemon("on-restart", false);
    seat(&d, "master", 730_060);
    let rid = rid_of(&open(&d, Some(730_060), "still waiting after a restart"));
    let sock = d.socket_path.clone();
    let before = item(&d, &rid).unwrap();
    // an old record: a day and a week old must not be swept
    d.feed_items.lock().unwrap().iter_mut().for_each(|i| i.created_at -= 8.0 * 86_400.0);
    d.persist_feed_item(&d.feed_items.lock().unwrap().iter().find(|i| i.request_id == rid).cloned().unwrap());
    let d2 = Daemon::new(sock);
    let after = item(&d2, &rid).expect("the record is gone after a restart");
    assert_eq!(after.status, "pending", "the restart reconcile closed an owner-need record");
    assert_eq!(after.body, before.body, "the body changed across the restart");
    // surface numbers do not survive a restart: a NEW seat with the same role closes it
    let new_sid = seat(&d2, "master", 730_061);
    let row = seat_row(&d2, "org.status", new_sid);
    assert_eq!(row["needs_owner"]["request_id"], json!(rid), "the flag did not rebind to the new head seat by role: {row}");
    let r = close(&d2, Some(730_061), &rid, "answered", None);
    assert_eq!(r["ok"], json!(true), "the new head seat could not close the record by role: {r}");
}

#[test]
fn owner_need_old_feed_jsonl_lines_load_unchanged() {
    // PIN (passes on the tree before the feature too): a 0.15.3-shaped feed.jsonl loses no row at boot compaction.
    let dir = std::env::temp_dir().join(format!("cys-on-old-{}-{}", std::process::id(), crate::state::now_epoch() as u64));
    let sock = dir.join("cysd.sock");
    std::fs::create_dir_all(&dir).unwrap();
    crate::delivery::tests::isolate_state_dir_for_thread("on-old");
    let lines = [
        r#"{"request_id":"old-1","kind":"permission","title":"t1","body":"b1","surface_id":null,"status":"pending","decision":null,"created_at":1000.0,"resolved_at":null}"#,
        r#"{"request_id":"old-2","kind":"question","title":"t2","body":"b2","surface_id":3,"status":"resolved","decision":"allow","created_at":1001.0,"resolved_at":1002.0}"#,
        r#"{"request_id":"old-3","kind":"notification","title":"t3","body":"b3","surface_id":null,"status":"pending","decision":null,"created_at":1003.0,"resolved_at":null}"#,
        r#"{"request_id":"on-1-1","kind":"owner-need","title":"t4","body":"{\"v\":1,\"role\":\"master\",\"line\":\"kept\"}","surface_id":5,"status":"pending","decision":null,"created_at":1004.0,"resolved_at":null}"#,
    ];
    std::fs::write(dir.join("feed.jsonl"), format!("{}\n", lines.join("\n"))).unwrap();
    let d = Daemon::new(sock);
    for (rid, status) in [("old-1", "pending"), ("old-2", "resolved"), ("old-3", "pending"), ("on-1-1", "pending")] {
        let it = item(&d, rid).unwrap_or_else(|| panic!("{rid} lost at boot"));
        assert_eq!(it.status, status, "{rid}");
    }
    assert_eq!(item(&d, "on-1-1").unwrap().body, r#"{"v":1,"role":"master","line":"kept"}"#);
    let file = std::fs::read_to_string(dir.join("feed.jsonl")).unwrap();
    for rid in ["old-1", "old-2", "old-3", "on-1-1"] {
        assert!(file.contains(&format!("\"request_id\":\"{rid}\"")), "{rid} missing from the compacted feed.jsonl");
    }
}

// ── per-seat flag; golden key sets ───────────────────────────────────────────────────────────────────────────────

#[test]
fn owner_need_flag_is_in_org_status_and_surface_list_bound_by_role() {
    let d = tmp_daemon("on-flag", false);
    let head = seat(&d, "master", 730_070);
    let other = seat(&d, "worker", 730_071);
    for method in ["org.status", "surface.list"] {
        assert!(seat_row(&d, method, head).get("needs_owner").is_some(), "{method}: the key is missing before any record (it must be null, not absent)");
        assert!(seat_row(&d, method, head)["needs_owner"].is_null(), "{method}");
    }
    let rid = rid_of(&open(&d, Some(730_070), "flag me"));
    let created = item(&d, &rid).unwrap().created_at;
    for method in ["org.status", "surface.list"] {
        let row = seat_row(&d, method, head);
        assert_eq!(row["needs_owner"]["request_id"], json!(rid), "{method}: {row}");
        assert_eq!(row["needs_owner"]["line"], json!("flag me"), "{method}");
        assert_eq!(row["needs_owner"]["since"], json!(created), "{method}");
        assert!(seat_row(&d, method, other)["needs_owner"].is_null(), "{method}: the flag leaked to another seat");
    }
    assert_eq!(close(&d, Some(730_070), &rid, "answered", None)["ok"], json!(true));
    for method in ["org.status", "surface.list"] {
        assert!(seat_row(&d, method, head)["needs_owner"].is_null(), "{method}: the flag stayed after the close");
    }
}

/// The golden key set of an `org.status` seat row on the merged 0.15.4 tree BEFORE item 3's key (45 keys): the 42 keys of 0.15.3,
/// measured from the source of the row builder (the 41 keys of its literal + `created_by`, set after it), plus item 2's three
/// additive keys (`display_activity`, `turn_running`, `turn_source`, set right after `created_by`). Item 3 adds exactly one key: `needs_owner`.
const ORG_STATUS_SEAT_KEYS_BEFORE: [&str; 45] = [
    "surface_id", "surface_ref", "role", "title", "cwd", "live_cwd", "effective_cwd", "cwd_source", "idle_source", "exited",
    "idle_secs", "queue_depth", "queue_paused", "writer_claim", "queue_blocked_by", "queue_blocked_since", "queue_remedy_code",
    "pending_input_bytes", "pending_input_human_bytes", "input_paste_open", "agent", "agent_alive", "seat", "seat_agent",
    "status", "awakened_at", "directive_verified", "registered_session_id", "ack_nonce_ok", "ack_source",
    "boot_nonce_generation", "alt_screen", "gate_pending", "cwd_blocked", "usage", "ctx_guard", "account", "line_count",
    "created_at", "parser_panics", "last_parser_panic", "created_by", "display_activity", "turn_running", "turn_source",
];

#[test]
fn owner_need_flag_is_the_only_new_org_status_seat_key() {
    let d = tmp_daemon("on-keys", false);
    let sid = seat(&d, "master", 730_080);
    let row = seat_row(&d, "org.status", sid);
    let mut have: Vec<String> = row.as_object().expect("row is an object").keys().cloned().collect();
    have.sort();
    let mut want: Vec<String> = ORG_STATUS_SEAT_KEYS_BEFORE.iter().map(|s| s.to_string()).collect();
    want.push("needs_owner".into());
    want.push("order_list_gap".into()); // A5838 R2: why what is typed at the seat reaches no order list (receipts.rs `gap`; rs8 pins it)
    want.sort();
    assert_eq!(have, want, "org.status seat row keys differ from the golden set (+ needs_owner, + A5838 R2's order_list_gap)");
}

#[test]
fn owner_need_feed_list_rows_keep_their_keys() {
    // PIN: the rows of `feed.list` without a `kind` filter are exactly as before (15 keys), whatever the new kind does.
    let d = tmp_daemon("on-listkeys", false);
    plant(&d, "plain-1", "permission", "pending", "b");
    let r = rpc(&d, None, "feed.list", json!({}));
    let row = r["result"]["items"][0].as_object().expect("a row").clone();
    let mut have: Vec<&str> = row.keys().map(|k| k.as_str()).collect();
    have.sort();
    let mut want = vec![
        "request_id", "kind", "title", "body", "surface_id", "status", "decision", "created_at", "resolved_at", "tier",
        "daemon_issued", "resolver_surface", "resolver_pid", "waiter", "publisher_alive",
    ];
    want.sort();
    assert_eq!(have, want, "feed.list row keys changed");
}

// ── a daemon alarm never appears in the list ─────────────────────────────────────────────────────────────────────

#[test]
fn owner_need_list_never_shows_daemon_alarms_notices_approvals_or_other_kinds() {
    let d = tmp_daemon("on-alarm", false);
    seat(&d, "master", 730_090);
    seat(&d, "worker", 730_091);
    let mine = rid_of(&open(&d, Some(730_090), "the one real record"));
    d.push_feed_notification("approval", "daemon alarm: approval waiting", "x", None);
    d.push_feed_notification("notification", "daemon notice", "y", None);
    d.push_feed_notification(KIND, "daemon-issued with the owner-need kind", "{\"v\":1,\"role\":\"master\",\"line\":\"fake\"}", None);
    plant(&d, "daemon-9-9", KIND, "pending", "{\"v\":1,\"role\":\"master\",\"line\":\"planted fake\"}");
    let _ = rpc(&d, Some(730_091), "feed.push", json!({"kind": "permission", "title": "worker approval", "body": "b"}));
    let all = rpc(&d, None, "feed.list", json!({}));
    assert!(all["result"]["items"].as_array().unwrap().len() >= 6, "the instrument needs the other items to exist");
    let r = rpc(&d, None, "feed.list", json!({"kind": KIND}));
    let rows = r["result"]["items"].as_array().unwrap_or_else(|| panic!("{r}")).clone();
    let ids: Vec<&str> = rows.iter().map(|x| x["request_id"].as_str().unwrap_or("")).collect();
    assert_eq!(ids, vec![mine.as_str()], "the owner-need list holds more than the one real record: {ids:?}");
    assert!(rows.iter().all(|x| x["daemon_issued"] == json!(false)));
}

// ── what a restricted kind must not do ───────────────────────────────────────────────────────────────────────────

#[test]
fn owner_need_is_not_auto_routed_not_mirrored_tier_d_even_when_the_flag_is_on() {
    let d = tmp_daemon_auto_route_on("on-auto");
    seat(&d, "master", 730_100);
    // "학습추천" is an AutoEligible marker (approval_risk): with the flag ON the generic path would route this to the CEO.
    let r = open(&d, Some(730_100), "학습추천 이어서 해도 되는지 오너에게 묻는다");
    assert_eq!(r["ok"], json!(true), "{r}");
    let it = item(&d, &rid_of(&r)).expect("item");
    assert_eq!(it.risk_class.as_deref(), Some("auto"), "the instrument is void: the text was not classed AutoEligible");
    assert!(!it.auto_route, "an owner-need record was routed to the CEO seat");
    assert_eq!(it.tier.as_deref(), Some("d"));
    assert!(
        d.bus.replay_after(0).iter().all(|e| e["name"].as_str() != Some("feed.auto_routed")),
        "an owner-need record caused a CEO auto-route event"
    );
}

#[test]
fn owner_need_other_kinds_push_exactly_as_before() {
    // PIN (passes on the tree before the feature too): a notification from a worker is untouched by the new gate.
    let d = tmp_daemon("on-others", false);
    seat(&d, "worker", 730_110);
    let r = rpc(&d, Some(730_110), "feed.push", json!({"kind": "notification", "title": "hello", "body": "plain body", "request_id": "client-1"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(r["result"]["request_id"], json!("client-1"));
    assert!(r["result"].get("owner_need_gate").is_none(), "the gate marker leaked into another kind's reply");
    let it = item(&d, "client-1").unwrap();
    assert_eq!((it.title.as_str(), it.body.as_str()), ("hello", "plain body"));
}

// ── CUT R2 (codex F3): acknowledge only after the append succeeded ───────────────────────────────────────────────

fn feed_file(d: &Arc<Daemon>) -> std::path::PathBuf {
    d.socket_path.parent().expect("state dir").join("feed.jsonl")
}

#[test]
fn owner_need_open_is_refused_when_the_append_fails_and_leaves_nothing_after_a_restart() {
    let d = tmp_daemon("on-open-fail", false);
    seat(&d, "master", 730_120);
    let feed = feed_file(&d);
    std::fs::create_dir_all(&feed).expect("a directory where feed.jsonl belongs: every append fails");
    let r = open(&d, Some(730_120), "this open cannot be stored");
    assert_eq!(r["ok"], json!(false), "an open whose append failed was acknowledged: {r}");
    assert_eq!(r["error"]["code"], json!("owner_need_storage_failed"), "{r}");
    assert_eq!(count_kind(&d), 0, "memory changed although nothing was stored");
    assert!(events_named(&d, "owner_need.opened").is_empty(), "an opened event went out for a record that was not stored");
    std::fs::remove_dir(&feed).expect("remove the blocking directory");
    let ok = open(&d, Some(730_120), "this open can be stored");
    assert_eq!(ok["ok"], json!(true), "the refused open used up a place or poisoned the lane: {ok}");
    let d2 = Daemon::new(d.socket_path.clone());
    assert_eq!(count_kind(&d2), 1, "the lane reloads with a different number of records than were acknowledged");
    assert_eq!(item(&d2, &rid_of(&ok)).unwrap().status, "pending");
}

#[test]
fn owner_need_acknowledged_opens_all_survive_a_restart_and_the_limit_still_counts_them() {
    let d = tmp_daemon("on-open-three", false);
    seat(&d, "master", 730_122);
    for line in ["one", "two", "three"] {
        assert_eq!(open(&d, Some(730_122), line)["ok"], json!(true));
    }
    let d2 = Daemon::new(d.socket_path.clone());
    assert_eq!(count_kind(&d2), 3, "three acknowledged opens reloaded as a different number");
    seat(&d2, "master", 730_123);
    let r = open(&d2, Some(730_123), "four");
    assert_eq!(r["ok"], json!(false), "the limit lost count across a restart: {r}");
    assert_eq!(r["error"]["code"], json!("owner_need_limit"), "{r}");
}

#[test]
fn owner_need_close_is_refused_when_the_append_fails_and_the_record_stays_pending_after_a_restart() {
    let d = tmp_daemon("on-close-fail", false);
    seat(&d, "master", 730_121);
    let rid = rid_of(&open(&d, Some(730_121), "this close cannot be stored"));
    let feed = feed_file(&d);
    let bak = feed.with_extension("jsonl.bak");
    std::fs::rename(&feed, &bak).expect("move the feed file away");
    std::fs::create_dir_all(&feed).expect("a directory where feed.jsonl belongs");
    let r = close(&d, Some(730_121), &rid, "answered", None);
    assert_eq!(r["ok"], json!(false), "a close whose append failed was acknowledged: {r}");
    assert_eq!(r["error"]["code"], json!("owner_need_storage_failed"), "{r}");
    assert_eq!(item(&d, &rid).unwrap().status, "pending", "memory changed although the close was not stored");
    assert!(events_named(&d, "owner_need.closed").is_empty(), "a closed event went out for a close that was not stored");
    assert!(d.owner_need_flags().contains_key("master"), "the flag disappeared for a close that was not stored");
    std::fs::remove_dir(&feed).expect("remove the blocking directory");
    std::fs::rename(&bak, &feed).expect("move the feed file back");
    let ok = close(&d, Some(730_121), &rid, "answered", None);
    assert_eq!(ok["ok"], json!(true), "the refused close poisoned the record: {ok}");
    let d2 = Daemon::new(d.socket_path.clone());
    let it = item(&d2, &rid).expect("record after restart");
    assert_eq!((it.status.as_str(), it.decision.as_deref()), ("resolved", Some("answered")), "an acknowledged close came back as pending");
}

// ── CUT R3 (codex F5): the daemon is asked FIRST; nothing is posted to an old one ────────────────────────────────

#[test]
fn owner_need_gate_probe_answers_any_caller_and_creates_nothing() {
    let d = tmp_daemon("on-gate", false);
    seat(&d, "worker", 730_130);
    for pid in [Some(730_130), None] {
        let r = rpc(&d, pid, "owner_need.gate", json!({}));
        assert_eq!(r["ok"], json!(true), "the probe is unknown to this daemon: {r}");
        assert_eq!(r["result"]["owner_need_gate"], json!(1), "{r}");
    }
    assert_eq!(d.feed_items.lock().unwrap().len(), 0, "the probe created a record");
}

// ── CUT R4 (codex F4): more characters refused ───────────────────────────────────────────────────────────────────

#[test]
fn owner_need_open_refuses_unicode_line_separators_and_format_characters() {
    let d = tmp_daemon("on-uni", false);
    seat(&d, "master", 730_140);
    let bad = [
        ("U+2028 line separator", "a\u{2028}b"),
        ("U+2029 paragraph separator", "a\u{2029}b"),
        ("U+00AD soft hyphen", "a\u{00AD}b"),
        ("U+061C arabic letter mark", "a\u{061C}b"),
        ("U+180E mongolian vowel separator", "a\u{180E}b"),
        ("U+206F nominal digit shapes", "a\u{206F}b"),
        ("U+FFF9 interlinear annotation anchor", "a\u{FFF9}b"),
        ("U+E0041 tag latin capital a", "a\u{E0041}b"),
        ("U+200D zero width joiner", "a\u{200D}b"),
    ];
    for (what, line) in bad {
        let r = open(&d, Some(730_140), line);
        assert_eq!(r["ok"], json!(false), "{what} was accepted in the line: {r}");
    }
    assert_eq!(count_kind(&d), 0);
    for line in ["한글 문장 · 그리고 ASCII punctuation: (ok) [ok] \"ok\"", "check mark ✅ and a dash — and a middle dot ·"] {
        assert_eq!(open(&d, Some(730_140), line)["ok"], json!(true), "an ordinary line was refused: {line}");
    }
}
