//! The words and lists of the system fence. That the system really holds is tried before every start (`unix::holds`) and with the real programs by a rig: a test run
//! that is itself inside a sandbox cannot start a second one.
use super::*;

const CODEX: &str = "codex --no-daemon --dangerously-bypass-approvals-and-sandbox";
const AGY: &str = "~/.local/bin/agy --dangerously-skip-permissions";

fn line(line: &str, role: &str, agent: &str, web: Option<&str>) -> String {
    behind(line, role, agent, web, "/Applications/cys.app/Contents/MacOS/cys", false, "/h").unwrap()
}

#[test]
fn only_codex_and_gemini_reviewers_stand_behind_the_fence() {
    for (role, agent) in [("worker-2", "codex"), ("worker", "gemini"), ("reviewer-claude", "claude"), ("cso", "claude"), ("master", "codex"), ("reviewer-x", "grok")] {
        assert_eq!(line("prog --x", role, agent, None), "prog --x", "{role} {agent}: the line changed");
    }
}

#[test]
fn the_fence_stands_right_before_the_program_word() {
    let front = |role: &str, agent: &str| format!("\"/Applications/cys.app/Contents/MacOS/cys\" seat-fence --role {role} --agent {agent} -- ");
    assert_eq!(line(CODEX, "reviewer-codex", "codex", None), format!("{}{CODEX}", front("reviewer-codex", "codex")));
    assert_eq!(line(AGY, "reviewer-gemini-2", "gemini", None), format!("{}{AGY}", front("reviewer-gemini-2", "gemini")));
    assert_eq!(line("A=1 codex --x", "reviewer", "codex", None), format!("A=1 {}codex --x", front("reviewer", "codex")));
    // what `launch-agent` really types for codex: shell words before the program, the same name in a value
    let typed = "_cys_c=$(printf 'x'); for _cys_n in A B; do eval \"x\"; done; A=1 codex ${_cys_A:+-c} --x resume codex-7";
    let got = line(typed, "reviewer", "codex", None);
    assert_eq!(got, format!("_cys_c=$(printf 'x'); for _cys_n in A B; do eval \"x\"; done; A=1 {}codex ${{_cys_A:+-c}} --x resume codex-7", front("reviewer", "codex")));
}

/// Head 731, 2026-12-22: a word with NAME= in front is never the program, whatever its folder is called, and a folder may hold a space.
#[test]
fn win5_a_setting_before_the_program_is_never_the_program() {
    let mut wrong = Vec::new();
    for (role, agent, front, program) in [
        ("reviewer-codex", "codex", r#"CODEX_HOME="/x/codex" "#, CODEX),
        ("reviewer-codex", "codex", r#"CODEX_HOME="/my dir/codex" "#, CODEX),
        ("reviewer-codex", "codex", r#"CODEX_HOME="/my dir/x" "#, CODEX),
        ("reviewer-codex", "codex", r#"_cys_c=$(printf 'x'); for _cys_n in A B; do eval "x"; done; A=1 CODEX_HOME="/my codex dir/codex" B="a b" "#, CODEX),
        ("reviewer-gemini", "gemini", r#"SOME_DIR="/x/agy" "#, AGY),
        ("reviewer-gemini", "gemini", r#"SOME_DIR="/my dir/agy" "#, AGY),
    ] {
        let want = format!("{front}\"/c/cys\" seat-fence --role {role} --agent {agent} -- {program}");
        let got = behind(&format!("{front}{program}"), role, agent, None, "/c/cys", false, "/h");
        if got.as_ref() != Ok(&want) {
            wrong.push(format!("{front}: {got:?}"));
        }
    }
    let claude = r#"CLAUDE_CONFIG_DIR="/my dir/claude" claude --x"#;
    assert_eq!(line(claude, "reviewer-claude", "claude", None), claude, "CONTROL: a claude reviewer has no fence");
    assert!(behind(r#"CODEX_HOME="/x/codex" mywrapper"#, "reviewer-codex", "codex", None, "cys", false, "/h").is_err(), "a setting alone starts no codex");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_line_without_the_program_is_no_start() {
    assert!(behind("mywrapper --x", "reviewer-codex", "codex", None, "cys", false, "/h").is_err());
}

#[test]
fn the_web_is_off_and_on_only_for_a_named_review() {
    let p = program("reviewer-codex", "codex").unwrap();
    assert_eq!(switches(p, false, "/h").join(" "), "-c check_for_update_on_startup=false -c web_search=disabled --disable apps --disable plugins");
    // 0.15.6 S13: behind the fence no update can be installed; the question at the start only swallowed the rules. It stays off in a review with the web too.
    assert_eq!(switches(p, true, "/h").join(" "), "-c check_for_update_on_startup=false");
    assert!(line(CODEX, "reviewer-codex", "codex", Some("0156-A1-r1")).contains(" --web-for 0156-A1-r1 -- codex "));
    let g = program("reviewer-gemini", "gemini").unwrap();
    assert_eq!(switches(g, false, "/h").join(" "), "--add-dir /h");
    assert!(switches(g, true, "/h").is_empty());
    assert!(plain_id("0156-A1-r1") && !plain_id("a b") && !plain_id("a;b") && !plain_id(""));
}

#[test]
fn on_windows_the_program_starts_as_before_with_the_switches() {
    let w = |l: &str, a: &str| behind(l, "reviewer", a, None, "cys", true, r"C:\Users\x y\hooks").unwrap();
    assert_eq!(w(CODEX, "codex"), "codex -c check_for_update_on_startup=false -c web_search=disabled --disable apps --disable plugins --no-daemon --dangerously-bypass-approvals-and-sandbox");
    assert_eq!(w(r"C:\p\agy.exe --x", "gemini"), r#"C:\p\agy.exe --add-dir "C:\Users\x y\hooks" --x"#);
}

/// 0156-WIN5 S5: on Windows the agy line is typed as `& '<path>' <args>` (cys.rs windows_agy_launch); the path may hold a space and a doubled apostrophe.
#[test]
fn win5_the_quoted_path_of_windows_gets_the_switches() {
    let w = |l: &str| behind(l, "reviewer-gemini", "gemini", None, "cys", true, r"C:\Users\x y\hooks");
    let mut wrong = Vec::new();
    for call in [r"& 'C:\Users\x\AppData\Local\agy\bin\agy.exe'", r"& 'C:\Users\x y\AppData\Local\agy\bin\agy.exe'", r"& 'C:\Users\O''Brien x\agy.exe'", r#"& "C:\Users\x y\agy.exe""#] {
        let want = format!(r#"{call} --add-dir "C:\Users\x y\hooks" --dangerously-skip-permissions"#);
        let got = w(&format!("{call} --dangerously-skip-permissions"));
        if got.as_ref() != Ok(&want) { wrong.push(format!("{call}: {got:?}")); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    for other in ["Write-Host 'cys: agy was not found, so this seat did not start. Looked for: C:\\x\\agy.exe'", r"& 'C:\Users\agy\other.exe' --x", r"& 'C:\Users\x\agy.exe --x", r"& 'C:\Users\x\agy.exe'x --x"] {
        assert!(w(other).is_err(), "CONTROL: no agy is started there: {other}");
    }
}

/// 0156-WIN5 S5: "the web tools are off" is said only when the switches stand in the line that is typed.
#[test]
fn win5_web_tools_off_is_said_only_with_the_switches_in_the_line() {
    let typed = behind(CODEX, "reviewer", "codex", None, "cys", true, "h").unwrap();
    assert!(said_on_windows(CODEX, &typed).contains("웹 도구만 끄고"), "CONTROL: the switches are in the line");
    let for_a_review = behind(CODEX, "reviewer", "codex", Some("0156-A1-r1"), "cys", true, "h").unwrap();
    for same in [CODEX, &for_a_review] {
        let said = said_on_windows(CODEX, same);
        assert!(!said.contains("웹 도구만 끄고") && said.contains("웹 도구도 끄지 않았습니다"), "the web tools are on, and the window says: {said}");
    }
    // gemini has no word for it but its hook folder; a folder the user's own line names is no hook
    for own in [AGY.to_string(), format!("{AGY} --add-dir /my/own")] {
        let typed = |web| behind(&own, "reviewer", "gemini", web, "cys", true, "h").unwrap();
        assert!(said_on_windows(&own, &typed(None)).contains("웹 도구만 끄고"), "CONTROL: the hook folder is in the line: {own}");
        assert!(said_on_windows(&own, &typed(Some("0156-A1-r1"))).contains("웹 도구도 끄지 않았습니다"), "the web tools are on: {own}");
    }
}

#[test]
fn gemini_reads_no_web_and_everything_else() {
    for no in [r#"{"toolCall":{"name":"search_web"}}"#, r#"{"tool_name":"read_url_content"}"#, r#"broken "search_web""#] {
        assert!(web_hook(no).contains("deny"), "{no}");
    }
    for yes in [r#"{"toolCall":{"name":"run_command"},"lastUserInput":"do not use search_web"}"#, r#"{"tool_name":"view_file"}"#] {
        assert!(web_hook(yes).contains("allow"), "{yes}");
    }
    assert!(serde_json::from_str::<serde_json::Value>(web_hook("search_web")).is_ok());
}

#[test]
fn the_door_opens_the_hosts_of_the_model_and_nothing_else() {
    let hosts: Vec<String> = program("reviewer", "codex").unwrap().hosts.iter().map(|h| h.to_string()).collect();
    assert!(opens("chatgpt.com:443", &hosts) && opens("ChatGPT.com:443", &hosts));
    for no in ["chatgpt.com:80", "evil-chatgpt.com:443", "chatgpt.com.evil.net:443", "example.com:443", "chatgpt.com", ""] {
        assert!(!opens(no, &hosts), "{no}");
    }
    assert_eq!(own_list("# mine\nhost New.Example.com\nport 47811\nport x\nhosts a\n"), (vec!["new.example.com".to_string()], vec![47811]));
}

#[test]
fn a_client_goes_through_the_door_to_its_own_daemon_only() {
    let door = Some("/s/cys.sock\n/s/seat-fence/r/1.sock");
    assert_eq!(way_in(Path::new("/s/cys.sock"), door), PathBuf::from("/s/seat-fence/r/1.sock"));
    assert_eq!(way_in(Path::new("/other/cys.sock"), door), PathBuf::from("/other/cys.sock"));
    assert_eq!(way_in(Path::new("/s/cys.sock"), None), PathBuf::from("/s/cys.sock"));
}

#[test]
fn the_daily_report_names_a_host_once_on_the_day_it_is_new() {
    let dir = std::env::temp_dir().join(format!("seat-fence-news-{}", std::process::id()));
    let seat = dir.join("reviewer-codex");
    std::fs::create_dir_all(&seat).unwrap();
    std::fs::write(seat.join("door.log"), "1000 refused old.example:443\n90000 open chatgpt.com:443\n95000 refused old.example:443\n95000 refused new.example:443\n").unwrap();
    let said = news(&dir, 100_000);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("reviewer-codex") && said[0].contains("new.example:443") && !said[0].contains("old.example"), "{said:?}");
    assert!(news(Path::new("/nowhere"), 1).is_empty());
}
