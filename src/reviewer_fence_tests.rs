//! CEO A5982 a: what a reviewer's window may ask of the daemon. The daemon's own cases are in `src/bin/cysd/reviewer_fence_tests.rs`.

use super::*;
use serde_json::json;

const ME: u64 = 7;

fn seat(role: Option<&str>, agent: bool) -> Seat {
    Seat { id: 3, role: role.map(str::to_string), agent, own_text: false }
}

fn asks(method: &str, params: Value) -> Result<(), No> {
    judge(ME, method, &params, None, None)
}

fn sends(to: Seat, text: &str) -> Result<(), No> {
    judge(ME, "surface.send_text", &json!({"surface_id": to.id, "text": text}), Some(to), None)
}

fn answers(kind: &str, by: Option<u64>) -> Result<(), No> {
    judge(ME, "feed.reply", &json!({"request_id": "q", "decision": "allow"}), None, Some(Question { kind: kind.into(), by }))
}

/// The refusal, or a failure that says which case went through.
fn no(r: Result<(), No>, case: &str) -> No {
    match r {
        Ok(()) => panic!("{case}: went through"),
        Err(no) => no,
    }
}

#[test]
fn reading_and_the_calls_of_the_hooks_pass() {
    for m in ["system.ping", "surface.list", "surface.read_text", "feed.list", "feed.push", "status.set", "hook.decide", "usage.event", "claude_slot.bootstrap",
        "approval.check", "repair.attest", "repair.list", "surface.close", "system.topology", "queue.list"]
    {
        assert!(asks(m, json!({})).is_ok(), "{m} was refused");
    }
}

#[test]
fn what_is_not_named_is_refused() {
    for m in ["surface.create", "boot.enqueue", "schedule.run_now", "approval.sign", "system.pause", "tombstone.set", "ledger.kill", "queue.clear", "surface.quiesce",
        "channel.outbound", "team.token.consume", "trash.delete", "surface.send_text_to_idle_shell", "a.method_of_next_year"]
    {
        match asks(m, json!({})) {
            Ok(()) => panic!("{m} went through"),
            Err(no) => assert_eq!(no.name, m),
        }
    }
}

#[test]
fn a_text_goes_only_to_another_window_with_a_role_and_a_program() {
    assert_eq!(no(sends(seat(Some("worker-2"), false), "hello"), "a bare shell").name, "surface.send_text:bare-shell");
    assert_eq!(no(sends(seat(None, true), "hello"), "a window without a role").name, "surface.send_text:no-role");
    assert_eq!(no(sends(Seat { id: ME, ..seat(Some("reviewer-x"), true) }, "hello"), "the own window").name, "surface.send_text:own-window");
    for to in ["master", "worker-2", "reviewer-y", "cso"] {
        assert!(sends(seat(Some(to), true), "ACCEPT 0/0/0 round/_reviews/x.json").is_ok(), "{to}");
    }
    // a window that is not there: the daemon's own answer ("not found") is the right one
    assert!(asks("surface.send_text", json!({"surface_id": 99, "text": "x"})).is_ok());
    for flag in ["clear_first", "authoritative", "human"] {
        let r = judge(ME, "surface.send_text", &json!({"surface_id": 3, "text": "x", flag: true}), Some(seat(Some("worker-2"), true)), None);
        assert_eq!(no(r, flag).name, format!("surface.send_text:{flag}"));
    }
}

#[test]
fn a_text_that_the_other_window_would_run_is_refused() {
    let to = || seat(Some("worker-2"), true);
    // the prompt of claude, codex and gemini runs a text that starts with "!" as a command of the shell, and no hook of that window sees it
    for text in ["! touch x", "!touch x", "  \n!touch x", "\u{1b}[200~!touch x\u{1b}[201~", "hello\r!touch x", "hello\r\n! touch x"] {
        assert_eq!(no(sends(to(), text), &format!("{text:?}")).name, "surface.send_text:runs-there", "{text:?}");
    }
    for text in ["/clear", "/exit now", " /permissions", "ok\r/clear"] {
        assert_eq!(no(sends(to(), text), &format!("{text:?}")).name, "surface.send_text:runs-there", "{text:?}");
    }
    for text in ["a\u{1b}[201~\rb", "a\u{9b}201~b", "\u{3}"] {
        assert_eq!(no(sends(to(), text), &format!("{text:?}")).name, "surface.send_text:control-characters", "{text:?}");
    }
    for text in ["/Users/x/round/_reviews/a.json ACCEPT 0/0/0", "/tmp/a.json", "REVISE 1/0/0\r\nsee line 4\r\n", "wrong! look again", "a\tb\n! is a list mark here", "\u{1b}[200~ACCEPT\nsecond line\u{1b}[201~", ""] {
        assert!(sends(to(), text).is_ok(), "{text:?} was refused");
    }
}

#[test]
fn a_return_only_submits_ones_own_text() {
    let press = |key: &str, own_text: bool, queued: bool| {
        judge(ME, "surface.send_key", &json!({"surface_id": 3, "key": key, "queued": queued}), Some(Seat { own_text, ..seat(Some("worker-2"), true) }), None)
    };
    assert_eq!(no(press("Return", false, false), "no text of mine there").name, "surface.send_key:nothing-of-mine");
    assert_eq!(no(press("Return", false, true), "a queued Return").name, "surface.send_key:nothing-of-mine");
    for key in ["C-c", "Up", "1", "Escape"] {
        assert_eq!(no(press(key, true, false), key).name, "surface.send_key:other-key");
    }
    assert!(press("Return", true, false).is_ok() && press("Enter", true, false).is_ok(), "the Return after ones own text");
    let bare = judge(ME, "surface.send_key", &json!({"surface_id": 3, "key": "Return"}), Some(Seat { own_text: true, ..seat(Some("worker-2"), false) }), None);
    assert_eq!(no(bare, "a Return into a bare shell").name, "surface.send_key:bare-shell");
}

#[test]
fn a_reviewer_answers_the_save_check_and_its_own_questions() {
    assert_eq!(no(answers("permission", Some(3)), "permission of another window").name, "feed.reply:not-asked");
    assert_eq!(no(answers("permission", None), "a question of nobody").name, "feed.reply:not-asked");
    assert!(answers("cycle-verify", Some(3)).is_ok(), "the save check before a window is emptied is asked of the reviewer");
    assert!(answers("permission", Some(ME)).is_ok(), "ones own question: the daemon's rule on saying yes to oneself decides");
    assert!(answers(crate::owner_need::KIND, Some(3)).is_ok(), "a need of the owner is closed by the role that opened it, the daemon's own rule");
    assert!(asks("feed.reply", json!({"request_id": "gone"})).is_ok(), "no such question: the daemon's own answer");
}

#[test]
fn a_reviewer_takes_only_a_reviewers_role() {
    for role in ["worker-9", "master", "cso", "Reviewer", ""] {
        assert_eq!(no(asks("system.claim_role", json!({"role": role})), role).name, "system.claim_role:other-role");
    }
    assert!(asks("system.claim_role", json!({"role": "reviewer-gemini"})).is_ok());
    assert!(is_reviewer("reviewer") && is_reviewer("reviewer-codex-2") && !is_reviewer("worker-reviewer") && !is_reviewer("planner"));
}

#[test]
fn a_refusal_says_what_to_do_and_names_no_code_word() {
    let mut all = vec![match asks("surface.create", json!({})) {
        Ok(()) => panic!("surface.create went through"),
        Err(no) => no,
    }];
    all.push(no(sends(seat(Some("worker-2"), false), "x"), "bare"));
    all.push(no(sends(seat(Some("worker-2"), true), "!x"), "runs"));
    all.push(no(answers("permission", Some(3)), "answer"));
    all.push(no(asks("system.claim_role", json!({"role": "master"})), "role"));
    for no in all {
        let lines: Vec<&str> = no.text.lines().collect();
        assert_eq!(lines.len(), 2, "what was refused, and what to do: {}", no.text);
        assert!(lines[0].starts_with("이 창은 검토자 자리라서 하지 않았습니다: "), "{}", lines[0]);
        assert!(lines[1].starts_with("이렇게 하세요: "), "{}", lines[1]);
        for word in ["fence", "daemon", "RPC", "denied"] {
            assert!(!no.text.contains(word), "{word} in: {}", no.text);
        }
    }
}
