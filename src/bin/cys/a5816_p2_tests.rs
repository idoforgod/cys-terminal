//! A5816 piece 2, CLI side - written BEFORE the product code. Gap 5: a seat moved by hand comes back with its own profile
//! words (the witness keeps them, src/claude_launch.rs `own_profile_words`). They go right after the program word, and only
//! when the launch line names no profile itself. Paths are temp files; no real login folder or settings file is read.
use super::*;

/// A folder with a blank in its name, holding set.json, m.json and tools/.
fn profile(tag: &str) -> (std::path::PathBuf, String, String, String) {
    let d = std::env::temp_dir().join(format!("cys a5816 p2-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(d.join("tools")).expect("folder");
    for f in ["set.json", "m.json"] {
        std::fs::write(d.join(f), "{}").expect("file");
    }
    let p = |n: &str| d.join(n).to_string_lossy().into_owned();
    (d.clone(), p("set.json"), p("m.json"), p("tools"))
}

/// RED-P2-G5-1. The seat's own words stand right after the program word, each value quoted, the rest of the line unchanged -
/// also behind a NAME=value prefix; the CSO's model pin still holds; the overseer's line is never touched.
#[test]
fn a5816_g5_own_words_go_right_after_the_program_word() {
    let (d, set, mcp, tools) = profile("after");
    let own = json!(["--setting-sources", "project", "--settings", set, "--add-dir", tools, "--mcp-config", mcp]);
    let words = format!("--setting-sources 'project' --settings '{set}' --add-dir '{tools}' --mcp-config '{mcp}'");
    let got = |cmd: &str| own_words_cmd(cmd, &own, "worker-1", "claude", false);
    assert_eq!(got("claude --dangerously-skip-permissions"), format!("claude {words} --dangerously-skip-permissions"));
    assert_eq!(got("A=1 claude --model x"), format!("A=1 claude {words} --model x"));
    let spec = json!({"cmd": "claude --dangerously-skip-permissions", "_own_args": own});
    if cfg!(unix) {
        let cso = launch_cmd_for(&spec, "cso", "claude").expect("cso line");
        assert!(cso.contains(&words) && cso.matches("--model").count() == 1 && cso.contains(CSO_MODEL), "{cso}");
        let worker = launch_cmd_for(&spec, "worker-1", "claude").expect("worker line");
        assert!(worker.contains(&words), "a restored seat's line lacks its own words: {worker}");
    }
    let plain = json!({"cmd": "claude --dangerously-skip-permissions"});
    assert_eq!(launch_cmd_for(&spec, "overseer", "claude"), launch_cmd_for(&plain, "overseer", "claude"), "the overseer's line");
    let _ = std::fs::remove_dir_all(&d);
}

/// P2-G5-2 (control). The line stays byte for byte when it names a profile itself (a lane line, later a rules package), when
/// one path is gone (Claude would not start on it), when the record holds no plain words, and without a record.
#[test]
fn a5816_g5_the_line_stays_when_it_names_a_profile_or_a_path_is_gone() {
    let (d, set, mcp, _) = profile("stays");
    let own = json!(["--settings", set, "--mcp-config", mcp]);
    for line in ["claude --settings /x/lane.json --model y", "claude --setting-sources=project", "claude --add-dir '/x/a b'"] {
        assert_eq!(own_words_cmd(line, &own, "worker-1", "claude", false), line);
    }
    let gone = d.join("gone.json").to_string_lossy().into_owned();
    for own in [json!(["--settings", set, "--mcp-config", gone]), json!(["--settings", "{\"env\":{}}"]), json!(["--settings", "rel.json"]),
                json!(["; echo x"]), json!([1, 2]), json!([]), json!("--settings /x"), Value::Null] {
        assert_eq!(own_words_cmd("claude --model y", &own, "worker-1", "claude", false), "claude --model y", "{own}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// RED-P2-G5-4 (gemini m2). Claude's own options never go on another agent's line.
#[test]
fn a5816_g5_only_a_claude_line_takes_the_words() {
    let (d, set, _, _) = profile("agent");
    let own = json!(["--settings", set]);
    for (line, agent) in [("codex --yolo", "codex"), ("gemini --yolo", "gemini")] {
        assert_eq!(own_words_cmd(line, &own, "worker-1", agent, false), line);
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// P2-G5-5 (control, gemini m2). On Windows the line is PowerShell: the words stand after the quoted program behind `&`, and
/// an apostrophe in a path is doubled.
#[test]
fn a5816_g5_windows_words_are_quoted_for_powershell() {
    let (d, set, _, _) = profile("it's");
    let own = json!(["--settings", set]);
    let line = r"& 'C:\Program Files\c\claude.exe' --model x";
    let want = format!(r"& 'C:\Program Files\c\claude.exe' --settings '{}' --model x", set.replace('\'', "''"));
    assert_eq!(own_words_cmd(line, &own, "worker-1", "claude", true), want);
    let _ = std::fs::remove_dir_all(&d);
}

/// RED-P2-G5-3 (source pins). The three ways back - an empty pane, a fresh start, `cys node-recover` - hand the witness's words
/// to the launch line; a plain `cys launch-agent` hands none.
#[test]
fn a5816_g5_every_way_back_hands_the_words_over() {
    let src = include_str!("../cys.rs");
    let body = |name: &str| {
        let at = src.find(&format!("\nfn {name}(")).unwrap_or_else(|| panic!("{name}"));
        &src[at..at + src[at..].find("\n}\n").expect("end")]
    };
    let take = "spec[\"_own_args\"] = entry[\"launch_witness\"][\"args\"].clone();";
    let mut missing = Vec::new();
    for (name, want) in [
        ("run_restore", take),
        ("run_restore", "!no_resume, sess.clone(), true, cfg, entry[\"launch_witness\"][\"args\"].clone(), false)"),
        ("run_node_recover", take),
        ("run_launch_agent_opts", "spec[\"_own_args\"] = own_args;"),
        ("run_launch_agent", "false, None, false, None, Value::Null, false)"),
    ] {
        if !body(name).contains(want) {
            missing.push(format!("{name}: {want}"));
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

/// A terminal drops a line over 1024 bytes that is typed before its shell reads (measured on macOS: 920 runs, 1030 is lost). Own words
/// that would make the launch line that long stay away: the seat comes back without them instead of not at all.
#[test]
fn a5816_start_own_words_too_long_for_a_terminal_leave_the_line_as_it_is() {
    let (d, set, _, tools) = profile("long");
    let mut own = vec!["--settings".to_string(), set.clone(), "--add-dir".to_string()];
    while own.iter().map(|w| w.len() + 3).sum::<usize>() <= 700 {
        own.push(tools.clone());
    }
    assert_eq!(own_words_cmd("claude --model y", &json!(own), "worker-1", "claude", false), "claude --model y", "a line the terminal drops");
    let short = own_words_cmd("claude --model y", &json!(["--settings", set]), "worker-1", "claude", false);
    assert!(short.contains("--settings"), "control, short words are typed: {short}");
    let _ = std::fs::remove_dir_all(&d);
}
