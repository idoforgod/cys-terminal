//! CEO A5982 a: the reviewer's fence inside the daemon - through `dispatch`, with windows of this daemon and callers known by their (made up) kernel pid. The table of
//! what is judged how is in `src/reviewer_fence_tests.rs`; here: the rule is asked, it is asked before every arm, and it knows the windows rightly.
#![cfg(test)]

use crate::handlers::{dispatch, Reply};
use crate::state::{Daemon, Surface};
use cys::Request;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard};

struct Fx {
    daemon: Arc<Daemon>,
    dir: std::path::PathBuf,
    _g: MutexGuard<'static, ()>,
}

impl Drop for Fx {
    fn drop(&mut self) {
        crate::state::test_stop_daemon(&self.daemon);
        std::env::remove_var(cys::pack::ENV_PACK_DIR);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fx(tag: &str) -> Fx {
    let g = crate::governance::PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::delivery::tests::isolate_state_dir_for_thread(tag);
    let dir = std::env::temp_dir().join(format!("cys-a5982-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("acl.json"), r#"{"default":"allow","rules":[]}"#).unwrap();
    std::env::set_var(cys::pack::ENV_PACK_DIR, &dir);
    let daemon = Daemon::new(dir.join("cysd.sock"));
    Fx { daemon, dir, _g: g }
}

/// Kernel pids above the macOS ceiling (99,999): no live process can own one.
const REVIEWER: u32 = 998_200;
const HEAD: u32 = 998_201;
const WORKER: u32 = 998_202;

/// A window with a role whose programs answer to `pid`.
fn window(fx: &Fx, role: &str, pid: u32) -> Arc<Surface> {
    let s = fx.daemon.create_surface(None, Some("sleep 30".into()), None, Some(role.into()), 24, 80).expect("create surface");
    fx.daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
    fx.daemon.caller_cache.lock().unwrap().insert(
        pid,
        crate::state::CallerCacheEntry::new(Some(s.id), crate::state::now_epoch(), None, fx.daemon.caller_gen.load(Ordering::Relaxed)),
    );
    s
}

/// The same window with a program of claude's kind in it (without it, it is a bare shell).
fn with_program(s: Arc<Surface>) -> Arc<Surface> {
    *s.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
    s.agent_seen.store(true, Ordering::Relaxed);
    s
}

fn rpc(fx: &Fx, pid: Option<u32>, method: &str, params: Value) -> Value {
    let Reply::Single(resp) = dispatch(&fx.daemon, Request { id: json!(1), method: method.into(), params }, pid) else {
        panic!("expected a single reply");
    };
    resp
}

fn refused(r: &Value) -> bool {
    r["error"]["code"] == json!("reviewer_fence")
}

#[test]
fn a_reviewer_opens_no_window_and_the_head_does() {
    let fx = fx("open");
    window(&fx, "reviewer-x", REVIEWER);
    window(&fx, "master", HEAD);
    let count = || fx.daemon.surfaces.lock().unwrap().len();
    let before = count();
    let r = rpc(&fx, Some(REVIEWER), "surface.create", json!({"cmd": "sleep 1"}));
    assert!(refused(&r) && count() == before, "the reviewer's window opened a window: {r}");
    for m in ["boot.enqueue", "channel.status", "trash.list", "team.token.inspect", "claude_slot.prepare", "system.pause"] {
        let r = rpc(&fx, Some(REVIEWER), m, json!({}));
        assert!(refused(&r), "{m} is asked before its own module answers: {r}");
    }
    let r = rpc(&fx, Some(HEAD), "surface.create", json!({"cmd": "sleep 1"}));
    assert!(r["ok"] == json!(true) && count() == before + 1, "the head's window: {r}");
    // nobody's window = the app, and everything this part of the fence cannot see
    let r = rpc(&fx, None, "surface.create", json!({"cmd": "sleep 1"}));
    assert_eq!(r["ok"], json!(true), "{r}");
}

#[test]
fn a_reviewer_types_into_no_bare_shell_and_reports_to_the_head() {
    let fx = fx("type");
    window(&fx, "reviewer-x", REVIEWER);
    let head = with_program(window(&fx, "master", HEAD));
    let bare = window(&fx, "worker-1", WORKER);
    let gen = bare.input_gen.load(Ordering::Acquire);
    let r = rpc(&fx, Some(REVIEWER), "surface.send_text", json!({"surface_id": bare.id, "text": "touch x"}));
    assert!(refused(&r) && bare.input_gen.load(Ordering::Acquire) == gen, "typed into a bare shell: {r}");
    let r = rpc(&fx, Some(REVIEWER), "surface.send_text", json!({"surface_id": head.id, "text": "ACCEPT 0/0/0 round/_reviews/x.json", "queued": true}));
    assert_eq!(r["ok"], json!(true), "the report to the head: {r}");
    let r = rpc(&fx, Some(REVIEWER), "surface.send_text", json!({"surface_id": head.id, "text": "! touch x", "queued": true}));
    assert!(refused(&r), "a text the head's window would run: {r}");
    let r = rpc(&fx, Some(REVIEWER), "surface.send_key", json!({"surface_id": head.id, "key": "Return"}));
    assert!(refused(&r), "a Return that answers a question of the head's window: {r}");
    let r = rpc(&fx, Some(HEAD), "surface.send_text", json!({"surface_id": bare.id, "text": "echo hello"}));
    assert_eq!(r["ok"], json!(true), "the head types into a shell as before: {r}");
}

#[test]
fn a_reviewer_says_yes_only_to_the_save_check() {
    let fx = fx("yes");
    window(&fx, "reviewer-x", REVIEWER);
    window(&fx, "worker-1", WORKER);
    for (id, kind) in [("q-perm", "permission"), ("q-save", "cycle-verify")] {
        let r = rpc(&fx, Some(WORKER), "feed.push", json!({"kind": kind, "title": "t", "body": "b", "request_id": id}));
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    let r = rpc(&fx, Some(REVIEWER), "feed.reply", json!({"request_id": "q-perm", "decision": "allow"}));
    assert!(refused(&r), "answered another window's question: {r}");
    let r = rpc(&fx, Some(REVIEWER), "feed.reply", json!({"request_id": "q-save", "decision": "allow"}));
    assert_eq!(r["ok"], json!(true), "the save check is the reviewer's: {r}");
    let items = fx.daemon.feed_items.lock().unwrap();
    assert_eq!(items.iter().find(|i| i.request_id == "q-perm").map(|i| i.status.as_str()), Some("pending"));
}

#[test]
fn a_window_that_lost_the_reviewers_role_stays_fenced() {
    let fx = fx("lost");
    let old = window(&fx, "reviewer-x", REVIEWER);
    // a new window takes the role over while the program of the old one runs on
    *old.role.lock().unwrap() = None;
    let r = rpc(&fx, Some(REVIEWER), "surface.create", json!({"cmd": "sleep 1"}));
    assert!(refused(&r), "the old reviewer's window opened a window: {r}");
}

/// The arms of `dispatch_method`, read from the source: a method that is added later is a decision here, not an accident.
#[test]
fn every_method_of_the_daemon_is_decided() {
    const REFUSED: &[&str] = &[
        "daemon.stop", "boot.enqueue", "surface.create", "surface.resize", "surface.reset_pending_input", "surface.rename", "surface.reap_due", "surface.reap", "surface.attach",
        "tombstone.set", "dept_tombstone.set", "role.reclaim_auto", "ledger.register", "ledger.deregister", "ledger.kill", "health.add_rule", "learn.propose",
        "learn.checkpoint", "schedule.run_now", "control.session_star", "surface.recover_begin", "surface.set_meta", "surface.quiesce", "surface.cycle_claim", "surface.inject_lock",
        "surface.cycle_detach", "system.pause", "system.resume", "queue.quarantine_ack", "queue.revive", "queue.drop", "queue.clear", "queue.deliver", "attest.pin", "approval.sign",
    ];
    let src = include_str!("handlers.rs").replace("\r\n", "\n");
    let from = src.find("\nfn dispatch_method(").expect("dispatch_method");
    let body = &src[from..from + src[from + 1..].find("\n}\n").expect("its end")];
    let arm = regex::Regex::new(r#"(?m)^        ("[a-z_.]+"(?: \| (?:"[a-z_.]+"|[A-Z_]+))*) =>"#).unwrap();
    let name = regex::Regex::new(r#""([a-z_]+\.[a-z_.]+)""#).unwrap();
    let mut arms: Vec<String> = arm.captures_iter(body).flat_map(|c| name.captures_iter(c.get(1).unwrap().as_str()).map(|n| n[1].to_string()).collect::<Vec<_>>()).collect();
    arms.sort();
    arms.dedup();
    assert!(arms.len() > 80, "the arms were not read: {}", arms.len());
    use cys::reviewer_fence::{LOOKED_AT, OPEN};
    let decided = |m: &str| [OPEN, LOOKED_AT, REFUSED].iter().filter(|l| l.contains(&m)).count();
    let open: Vec<&String> = arms.iter().filter(|m| decided(m) != 1).collect();
    assert!(open.is_empty(), "methods not decided, or decided twice: {open:?}");
    let gone: Vec<&&str> = OPEN.iter().chain(LOOKED_AT).chain(REFUSED).filter(|m| **m != "claude_slot.bootstrap" && !arms.iter().any(|a| a == **m)).collect();
    assert!(gone.is_empty(), "named here, but no method of the daemon: {gone:?}");
}

#[test]
fn a_refusal_is_counted_by_name() {
    let fx = fx("count");
    window(&fx, "reviewer-x", REVIEWER);
    rpc(&fx, Some(REVIEWER), "surface.create", json!({"cmd": "sleep 1"}));
    let rows = cys::refusing_checks::read(&fx.dir).0;
    let row = rows.iter().find(|r| r.check == "reviewer-fence").expect("no row in the ledger");
    assert_eq!((row.name.as_str(), row.outcome.as_str(), row.by.as_str()), ("surface.create", "refused", "reviewer-x"));
}

/// CEO A5990: the app's token opens nothing from inside a window, whoever holds it there. The same token from nobody's window is the app's own click.
#[test]
fn the_token_of_the_app_from_inside_a_window_is_refused() {
    let fx = fx("token");
    window(&fx, "worker-1", WORKER);
    let token = fx.daemon.operator_token.clone().expect("a token of this scratch daemon");
    let r = rpc(&fx, Some(HEAD), "feed.push", json!({"kind": "permission", "title": "t", "body": "b", "request_id": "q"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = rpc(&fx, Some(WORKER), "feed.reply", json!({"request_id": "q", "decision": "allow", "operator_token": token.clone()}));
    assert_eq!(r["error"]["code"], json!("token_from_a_window"), "the token was taken from inside a window: {r}");
    let r = rpc(&fx, None, "feed.reply", json!({"request_id": "q", "decision": "allow", "operator_token": token}));
    assert_eq!(r["ok"], json!(true), "the app's own click: {r}");
}

// CEO A6043: a text that starts with `!` runs in the window that gets it, past every hook of that window. Nobody sends one.

fn runs_there(r: &Value) -> bool {
    r["error"]["code"] == json!("shell_sign")
}

#[test]
fn no_seat_sends_a_text_that_the_other_window_runs() {
    let fx = fx("sign");
    window(&fx, "master", HEAD);
    let to = with_program(window(&fx, "worker-1", WORKER));
    let depth = || to.pending_queue.lock().unwrap().len();
    for (how, more) in [("typed", json!({})), ("queued", json!({"queued": true})), ("with the line emptied first", json!({"clear_first": true}))] {
        for from in [Some(HEAD), None] {
            let mut params = json!({"surface_id": to.id, "text": "  ! echo X"});
            params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let r = rpc(&fx, from, "surface.send_text", params);
            assert!(runs_there(&r) && depth() == 0, "{how}, from {from:?}: the text went out: {r}");
        }
    }
    let r = rpc(&fx, Some(HEAD), "surface.send_key", json!({"surface_id": to.id, "key": "!"}));
    assert!(runs_there(&r), "the sign went out as a key: {r}");
    let rows = cys::refusing_checks::read(&fx.dir).0;
    let row = rows.iter().find(|r| r.check == "shell-sign").expect("no row in the ledger");
    assert_eq!((row.name.as_str(), row.outcome.as_str(), row.by.as_str()), ("surface.send_text", "refused", "master"));
}

#[test]
fn a_label_before_the_sign_the_owners_hand_and_a_bare_shell_are_not_touched() {
    let fx = fx("sign-ok");
    window(&fx, "master", HEAD);
    let to = with_program(window(&fx, "worker-1", WORKER));
    let token = fx.daemon.operator_token.clone().expect("a token of this scratch daemon");
    let shell = fx.daemon.create_surface(None, Some("sleep 30".into()), None, None, 24, 80).expect("create surface");
    fx.daemon.surfaces.lock().unwrap().insert(shell.id, shell.clone());
    for (why, from, params) in [
        ("a label", Some(HEAD), json!({"surface_id": to.id, "text": "[CEO] ! echo X", "queued": true})),
        ("a word", Some(HEAD), json!({"surface_id": to.id, "text": "done! next", "queued": true})),
        ("the owner types", None, json!({"surface_id": to.id, "text": "!", "human": true, "operator_token": token})),
        ("the owner types, the app has no token", None, json!({"surface_id": to.id, "text": "!", "human": true})),
        ("a bare shell", Some(HEAD), json!({"surface_id": shell.id, "text": "! true"})),
    ] {
        let r = rpc(&fx, from, "surface.send_text", params);
        assert!(!runs_there(&r), "{why}: {r}");
    }
    let r = rpc(&fx, Some(HEAD), "surface.send_text", json!({"surface_id": to.id, "text": "! echo X", "human": true}));
    assert!(runs_there(&r), "a window that calls itself the owner's hand: {r}");
}

/// The one place where schedules, alerts and the daemon's own notes enter a queue.
#[test]
fn a_text_of_the_daemon_itself_is_held_to_the_same_rule() {
    let fx = fx("sign-own");
    let to = with_program(window(&fx, "worker-1", WORKER));
    let put = |text: &str| crate::alert_route::enqueue_into_seat(&fx.daemon, to.id, text.into(), None, "schedule", 100, None, crate::alert_route::FreezeGuard::Daemon, None);
    assert_eq!(put("! echo X").map_err(|e| e.as_str()).err(), Some("shell_sign"), "it was queued");
    assert!(put("[SCHEDULE] ! echo X").is_ok(), "a label before it");
}
