use super::*;
use serde_json::json;

#[test]
fn a_request_that_shows_any_of_the_three_names_is_looked_at() {
    for k in KEYS {
        assert!(shown(&json!({k: "x"})), "{k}");
    }
    assert!(!shown(&json!({"surface_id": 1, "text": "operator_token"})) && !shown(&json!({"operator_token": null})) && !shown(&json!(null)));
}

#[test]
fn the_daemons_file_names_every_key_it_compares() {
    let src = include_str!("bin/cysd/handlers.rs");
    for k in KEYS {
        assert!(src.contains(&format!("\"{k}\"")), "{k} is no longer compared: take it out here");
    }
    let compared = src.matches("daemon_token_matches(daemon, ").count();
    assert_eq!(compared, 5, "a new comparison of the token: is its name in KEYS?");
}

#[test]
fn without_a_makers_signature_the_app_is_the_file_beside_the_daemon() {
    let dir = std::env::temp_dir().join(format!("app-only-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let p = |s: &str| Some(dir.join(s));
    assert!(beside(p("cys-app"), p("cysd")).is_ok() && beside(p("CYS-APP.exe"), p("cysd.exe")).is_ok());
    for (program, why) in [(p("python3"), "another name"), (p("cys-app-2"), "a longer name"), (None, "not readable")] {
        assert!(beside(program, p("cysd")).is_err(), "{why}");
    }
    if !cfg!(target_os = "linux") {
        assert!(beside(p("other/cys-app"), p("cysd")).is_err(), "another folder");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn this_test_program_is_not_the_app_and_is_named() {
    let no = is_the_app(Some(std::process::id()), None).unwrap_err();
    assert!(no.contains(&format!("({})", std::process::id())), "{no}");
    assert!(is_the_app(None, None).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn the_connection_names_the_process_and_apples_check_tells_makers_apart() {
    use std::os::fd::AsRawFd;
    let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
    let me = peer(a.as_raw_fd()).expect("the system names the other end");
    assert_eq!(me[5], std::process::id());
    assert!(mac::checked(me, "anchor apple generic").unwrap_err().starts_with("signature"), "a build without a maker passed");
    let mut other_program = me;
    other_program[7] += 1;
    assert!(mac::checked(other_program, "anchor apple generic").unwrap_err().starts_with("process"), "the number of another program of this process passed");
}

#[test]
fn the_refusal_names_both_ways_on_and_no_code_word() {
    let text = refusal("python3 (7)", Path::new("/x/state"));
    assert!(text.contains("python3 (7)") && text.contains("앱을 다시 시작") && text.contains("/x/state/any-app") && !text.contains("token"), "{text}");
}

#[test]
fn a_key_held_down_is_one_row() {
    let pack = std::env::temp_dir().join(format!("app-only-note-{}", std::process::id()));
    for _ in 0..5 {
        note(&pack, 7, "surface.send_text", "refused", "outside", "python3");
    }
    note(&pack, 7, "feed.reply", "refused", "outside", "python3");
    let rows = crate::refusing_checks::read(&pack).0;
    std::fs::remove_dir_all(&pack).unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|r| r.check == crate::refusing_checks::APP_TOKEN));
}
