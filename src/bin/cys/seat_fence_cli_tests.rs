//! CEO A5982: the launch command types the fence for a codex or gemini reviewer, and its two ways out are written down.
use super::*;

#[test]
fn a_reviewers_line_gets_the_fence_and_no_other_line_changes() {
    for (role, agent) in [("worker-2", "codex"), ("reviewer-claude", "claude"), ("cso", "claude")] {
        assert_eq!(fenced_launch("codex --x".into(), role, agent).unwrap(), "codex --x", "{role} {agent}");
    }
    let env = [("CODEX_HOME".to_string(), "/x/codex".to_string())];
    for env_pairs in [&env[..], &[]] {
        let (typed, _) = render_launch("codex --no-daemon --dangerously-bypass-approvals-and-sandbox", env_pairs);
        let got = fenced_launch(typed.clone(), "reviewer-codex", "codex").unwrap();
        if cfg!(windows) {
            assert!(got.contains("codex -c check_for_update_on_startup=false -c web_search=disabled") && !got.contains("seat-fence"), "{got}");
        } else {
            let (front, rest) = got.split_once(" seat-fence --role reviewer-codex --agent codex -- ").unwrap_or_else(|| panic!("no fence: {got}"));
            let (before, _cys) = front.rsplit_once('"').and_then(|(f, _)| f.rsplit_once('"')).unwrap();
            assert_eq!(format!("{before}{rest}"), typed, "more than the fence changed");
            assert!(rest.starts_with("codex "), "the fence stands right before the program: {rest}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_line_that_cannot_be_fenced_is_not_typed_and_the_message_names_the_way_out() {
    let no = fenced_launch("mywrapper --x".into(), "reviewer-codex", "codex").unwrap_err();
    assert!(no.contains("시작하지 않았습니다") && no.contains("--no-fence"), "{no}");
}

#[test]
fn the_two_choices_belong_to_fenced_seats_and_need_a_name_or_a_reason() {
    let some = |s: &str| Some(s.to_string());
    assert!(fence_choice("worker-2", "codex", None, None).is_ok());
    for (role, agent, web, off) in [
        ("worker-2", "codex", some("0156-A1"), None),
        ("reviewer", "claude", None, some("a reason that is long enough")),
        ("reviewer-codex", "codex", some("two words"), None),
        ("reviewer-codex", "codex", None, some("short")),
    ] {
        assert!(fence_choice(role, agent, web.clone(), off.clone()).is_err(), "{role} {agent} {web:?} {off:?}");
    }
}

#[test]
fn every_start_goes_through_the_fence() {
    let src = include_str!("../cys.rs");
    let boot = &src[src.find("\nfn boot_agent_on_surface(").expect("anchor")..];
    let boot = &boot[..boot.find("\n}\n").unwrap()];
    let line = boot.find("render_launch(&cmd").expect("the typed line");
    assert!(boot[line..].lines().nth(1).unwrap().contains("fenced_launch(send, role, agent)?"), "the fence no longer follows the typed line");
}
