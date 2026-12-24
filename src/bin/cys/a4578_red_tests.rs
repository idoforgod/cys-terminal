//! A4578 RED tests, CLI side - written BEFORE any product code; status NOT RUN (the build disk was closed).
//! RED kinds (addendum-2 C): D discriminating, N new behaviour, C control.
//!
//! The S1 CLI tests first written here (1a launch_config_dir_param, 1c restore_config_dir, 1g seat_folder_gate) were
//! WITHDRAWN by head ruling 3 (addendum-2 C: M1 - the CLI no longer expands the spec; B2 - the transcript decides the
//! folder, account.profile is never evidence). S1 now lives in scripts/tests/rig_a4578_s1_restore.sh (real binaries)
//! and src/bin/cysd/a4578_red_tests.rs (the B2 decision core).
//!
//! Paths are placeholders. No real login folder, token, Keychain item or process environment is read or written.
use super::*;

// ═════════════════════════════ RED-2 (W 693 helper, 12-16): brief BRIEF-RED-2 + head ruling 5 ═════════════════════════════
// Every test below: status NOT RUN (no cargo in this task). Kinds: D red on v0.15.5, N new behaviour, C control.
// New items (stubs in cys.rs before the module line, or in the library): enum CallOrigin, enum RouteVerdict,
// fn route_verdict; fn windows_reconnect_accepts (Windows test builds only); cys::BaseTaskState, cys::BootstrapStep,
// cys::base_bootstrap_plan (library, #[doc(hidden)] pub).

/// Body of the column-0 `fn <name>(` up to its column-0 closing brace, `//` comment lines removed.
fn fn_body(src: &str, name: &str) -> String {
    let head = format!("\nfn {name}(");
    let i = src.find(&head).unwrap_or_else(|| panic!("fn {name} is gone")) + 1;
    let end = i + src[i..].find("\n}\n").expect("end of fn");
    src[i..end].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

/// The top-level arguments of the first `<callee>(` call in `body`, trimmed (a trailing comma adds nothing).
fn call_args(body: &str, callee: &str) -> Vec<String> {
    let at = body.find(&format!("{callee}(")).unwrap_or_else(|| panic!("no call to {callee}")) + callee.len() + 1;
    let (mut depth, mut cur, mut out) = (0i32, String::new(), Vec::new());
    for ch in body[at..].chars() {
        match ch {
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(ch);
            }
            ')' if depth == 0 => {
                out.push(cur.trim().to_string());
                break;
            }
            ')' | ']' | '}' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    out.retain(|a| !a.is_empty());
    out
}

// ───────────────────────────── M1 rows 2, 3 (CLI side), 5 ─────────────────────────────

/// RED-S1-M1-2 (D, source pin; addendum-2 M1 entry point 1 "node-recover launches with restore and the recorded
/// folder"). boot_agent_on_surface(sid, role, agent, spec, resume, session_id, RESTORE, cwd, CONFIG_DIR, followup):
/// only restore=true inlines the recorded folder into the typed line (apply_config_dir_override, cys.rs:17226-17241).
/// v0.15.5 node-recover passes restore=false (cys.rs:25410) with rec_cfg (25412; call 25403-25414), so the pane shell expands the spec
/// template instead of the recorded folder - the same fault C5 fixed for in-seat restore (cys.rs:25625-25641).
#[test]
fn a4578_s1_m1_2_node_recover_launches_with_restore_and_the_recorded_folder() {
    let body = fn_body(include_str!("../cys.rs"), "run_node_recover");
    let args = call_args(&body, "boot_agent_on_surface");
    assert_eq!(args.len(), 10, "boot_agent_on_surface arity changed - re-read this pin: {args:?}");
    // S1-R1 R10: restore=false (60 s readiness); the folder is pinned by config_dir (M1-f ignores restore).
    assert_eq!(args[6], "false", "node-recover takes the 20 s restore cap; R10 keeps 60 s and pins the folder by config_dir: {args:?}");
    assert_eq!(budget_readiness_max(10, false).as_secs(), 60);
    assert!(args[8].contains("rec_cfg"), "node-recover does not pass the recorded folder: {args:?}");
}

/// RED-S1-M1-3b (C, source pin, green on v0.15.5; addendum-2 M1 entry point 3, the CLI half). The CLI already pins
/// from the create reply: it reads `claude_config_dir` from it (cys.rs:21508) and hands that value to
/// boot_agent_on_surface (call 21523-21535, the value at 21532). Its D half is the reply itself (src/bin/cysd/a4578_red_tests.rs RED-S1-M1-3a).
#[test]
fn a4578_s1_m1_3_cli_pins_the_folder_from_the_create_reply() {
    let body = fn_body(include_str!("../cys.rs"), "run_launch_agent_opts");
    assert!(body.contains("let recorded_cfg = r[\"claude_config_dir\"].as_str().map(String::from);"), "the CLI reads the reply");
    let args = call_args(&body, "boot_agent_on_surface");
    assert_eq!(args.get(8).map(String::as_str), Some("recorded_cfg.as_deref()"), "{args:?}");
}

/// RED-S1-M1-5 (N, Windows only - NOT RUNNABLE on this Mac; addendum-2 M1 entry point 2). Windows in-seat reconnect
/// accepts an empty pane only when its injected folder is the recorded one; a pane injected with another folder is
/// replaced deliberately (after its work is safe). v0.15.5 accepts any env-injected pane (cys.rs:25602-25605).
#[cfg(windows)]
#[test]
fn a4578_s1_m1_5_windows_reconnect_refuses_a_pane_injected_with_another_folder() {
    let lane = r"C:\Users\x\.cys\claude-default-dept-7";
    let def = r"C:\Users\x\.cys\claude";
    assert!(windows_reconnect_accepts(true, Some(lane), Some(lane)), "the recorded folder");
    assert!(!windows_reconnect_accepts(true, Some(def), Some(lane)), "injected with another folder");
    assert!(!windows_reconnect_accepts(false, None, Some(lane)), "no injected env (the v0.15.5 rule stays)");
    assert!(windows_reconnect_accepts(true, Some(r"C:\Users\x\.cys\claude-default-dept-7\"), Some(lane)), "a trailing separator");
}

// ───────────────────────────── B3 (head ruling 5) ─────────────────────────────

/// RED-S6-B3-1 (N; ruling 5 B3, codex round 2 Q5). Only a positive Terminal origin (a tty whose ancestry has no cysd
/// and no tool service) gets base by default. A shared or detached tool service with no explicit target: a change is
/// refused with one line, a read answers "unknown" with a non-zero code - never base. An explicit target decides the
/// destination (it proves nothing about the sender): a base scheduled job keeps its explicit lane route without a seat
/// (schedule.rs:413; javis_formation.py:784-788). v0.15.5: a nonempty CYS_SOCKET returns early (cys.rs:3633) and an
/// undiscovered lane falls to the default socket (3646-3648).
/// CHANGED by HEAD-RULING-S6-B3-697.md Q2: a Detached call with no target goes to the base (a job of the owner or of the
/// app must not stop unseen; its one warning line is the caller's, row 4 of a4578_s6_tests). A tool service stays refused.
#[test]
fn a4578_s6_b3_only_a_positive_terminal_origin_falls_to_base() {
    let base = "/Users/x/.local/state/cys/cys.sock";
    let lane = "/Users/x/.local/state/cys-dept-dept-7/cys.sock";
    for changes in [true, false] {
        assert_eq!(route_verdict(&CallOrigin::Detached, None, changes, base), RouteVerdict::To(base.into()), "a detached job");
    }
    for o in [CallOrigin::ToolService] {
        match route_verdict(&o, None, true, base) {
            RouteVerdict::Refuse(line) => assert!(!line.trim().is_empty(), "{o:?}: the refusal names the conflict"),
            other => panic!("{o:?}: a change with no explicit target must be refused, got {other:?}"),
        }
        match route_verdict(&o, None, false, base) {
            RouteVerdict::Unknown { exit } => assert_ne!(exit, 0, "{o:?}: unknown must exit non-zero"),
            other => panic!("{o:?}: a read with no explicit target must answer unknown, got {other:?}"),
        }
    }
    for changes in [true, false] {
        assert_eq!(route_verdict(&CallOrigin::Terminal, None, changes, base), RouteVerdict::To(base.into()), "a Terminal");
        let seat = CallOrigin::Seat { socket: lane.into() };
        assert_eq!(route_verdict(&seat, None, changes, base), RouteVerdict::To(lane.into()), "a recognised seat");
        assert_eq!(route_verdict(&CallOrigin::Detached, Some(lane), changes, base), RouteVerdict::To(lane.into()), "a scheduled job");
        assert_eq!(route_verdict(&CallOrigin::ToolService, Some(lane), changes, base), RouteVerdict::To(lane.into()), "explicit");
    }
}

/// RED-S6-B3-2 (D, Windows only - NOT RUNNABLE on this Mac; ruling 5 B3 "the binding goes into the Codex TOOL child's
/// own environment setting, not only the pane's"). v0.15.5's Windows render_launch returns the bare command before the
/// codex policy helper (cys.rs:16838-16857), and the helper's list has no CYS_* name (16926-16927), so codex's
/// core-only tool child loses the lane binding. Where the binding enters the line is a PROPOSAL [GUESS]: here through
/// render_launch's env input.
#[cfg(windows)]
#[test]
fn a4578_s6_b3_windows_codex_tool_child_carries_the_lane_binding() {
    let env = vec![
        ("CYS_SOCKET".to_string(), r"\\.\pipe\cys-dept-dept-7".to_string()),
        ("CYS_PACK_DIR".to_string(), r"C:\Users\x\.cys\pack-dept-dept-7".to_string()),
    ];
    let (line, _inject) = render_launch("codex --dangerously-bypass-approvals-and-sandbox", &env);
    assert!(line.contains("shell_environment_policy"), "the codex tool child gets no env setting: {line}");
    assert!(line.contains("CYS_SOCKET") && line.contains("cys-dept-dept-7"), "the lane socket is not carried: {line}");
    assert!(line.contains("CYS_PACK_DIR"), "the lane pack is not carried: {line}");
}

// ───────────────────────────── M3 (head ruling 5) ─────────────────────────────

/// RED-M3-1 (N; ruling 5 M3, codex round 2 Q5). One bootstrap for the app and the CLI: register (or repair) the base
/// task BEFORE its first run, run it, wait for the base. A failed registration gives exactly one direct start and one
/// line saying what to do, and no run of a task that does not exist. v0.15.5: the GUI starts the daemon (main.rs:9626)
/// and reaches the task install only after a successful start (9711-9712, 5946-5954).
#[test]
fn a4578_m3_one_bootstrap_registers_or_repairs_then_runs_then_waits() {
    use cys::{base_bootstrap_plan as plan, BaseTaskState, BootstrapStep as S};
    assert_eq!(plan(BaseTaskState::Missing, false), vec![S::Register, S::Run, S::WaitBase], "a clean install");
    assert_eq!(plan(BaseTaskState::Stale, false), vec![S::Repair, S::Run, S::WaitBase], "a task pointing at a removed exe");
    assert_eq!(plan(BaseTaskState::Present, false), vec![S::Run, S::WaitBase], "the task exists");
    let failed = plan(BaseTaskState::Missing, true);
    assert_eq!(failed.iter().filter(|s| **s == S::DirectStart).count(), 1, "one direct start: {failed:?}");
    let lines: Vec<&S> = failed.iter().filter(|s| matches!(s, S::Line(_))).collect();
    assert_eq!(lines.len(), 1, "one line: {failed:?}");
    assert!(matches!(lines[0], S::Line(t) if !t.trim().is_empty()), "the line says what to do: {failed:?}");
    assert!(!failed.contains(&S::Run), "a task that was not registered is never run: {failed:?}");
}

/// RED-M3-2 (N, source pin). The app and the CLI call the SAME function (ruling 5 M3: "App and CLI call one function").
#[test]
fn a4578_m3_app_and_cli_call_the_same_bootstrap() {
    assert!(include_str!("../cys.rs").contains("cys::base_bootstrap_plan("), "the CLI does not call the shared bootstrap");
    assert!(
        include_str!("../../../src-tauri/src/main.rs").contains("cys::base_bootstrap_plan("),
        "the app does not call the shared bootstrap"
    );
}

// ═════════════════════════════ S1 fix RED (W 693, 12-16): head rulings S1-R1 + ADD1 ═════════════════════════════
// round/_evidence/a4578/s1-fix/RED-TESTS-R1-R12.md (+ ADDENDUM-1). Status when written: NOT RUN (no cargo on this seat);
// run in build s1-red2 at this commit (named tests red), then green in build s1-2 at the fix commit.

/// RED-S1-R1-2 (D, source pin; ruling R1, ADD1 X1). launch-agent turns the daemon's held_login_folder refusal into exit 92 in
/// an arm before the closing arm (no seat was made, nothing is closed); restore counts 92 as held, not failed.
/// 88e6e022 folds every create error into exit 1 (C:21608) and restore counts it as a failure (C:25782).
#[test]
fn a4578_s1_r1_launch_agent_exits_92_on_a_held_role_and_restore_counts_it_held() {
    let src = include_str!("../cys.rs");
    let body = fn_body(src, "run_launch_agent_opts");
    let held = body.find("\"held_login_folder:\"").expect("launch-agent does not read the held_login_folder refusal");
    let close = body.find("Ok(BootVerdict::LaunchFailed { evidence: e }) | Err(e) => {").expect("closing arm");
    assert!(held < close, "the held arm must come before the closing arm");
    let arm = &body[held..close];
    assert!(arm.contains("EXIT_HELD_LOGIN_FOLDER") && !arm.contains("surface.close"), "{arm}");
    assert!(include_str!("../../lib.rs").contains("pub const EXIT_HELD_LOGIN_FOLDER: i32 = 92;"), "the exit code");
    assert!(fn_body(src, "run_restore").contains("rc == cys::EXIT_HELD_LOGIN_FOLDER"), "restore counts a held role as failed");
}

/// RED-S1-R1-5 (N; ADD1 X1). Only `cys launch-agent --resolve-hold` sends resolve_hold: the CLI names the key once (the create
/// params), its two other launch calls pass false, and no pack script or app source names the flag.
#[test]
fn a4578_s1_r1_only_launch_agent_resolve_hold_sends_the_flag() {
    let src = include_str!("../cys.rs");
    assert_eq!(src.matches("\"resolve_hold\"").count(), 1, "the create params name resolve_hold once");
    let arm = &src[src.find("Command::LaunchAgent {").expect("the LaunchAgent arm")..];
    assert_eq!(call_args(arm, "run_launch_agent_opts").last().map(String::as_str), Some("resolve_hold"), "the flag's one sender");
    for f in ["run_launch_agent", "run_restore"] {
        assert_eq!(call_args(&fn_body(src, f), "run_launch_agent_opts").last().map(String::as_str), Some("false"), "{f}");
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("src-tauri/src/main.rs")];
    files.extend(std::fs::read_dir(root.join("cysjavis-pack/bin")).expect("pack bin").flatten().map(|d| d.path())
        .filter(|p| p.extension().is_some_and(|x| x == "py")));
    assert!(files.len() > 10, "population: {files:?}");
    for p in &files {
        let t = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(!t.contains("resolve-hold") && !t.contains("resolve_hold"), "an automatic path sends the flag: {}", p.display());
    }
}

/// RED-S1-R4-4 (D; ruling R4, codex M2). The CLI resume check needs a regular FILE. On 88e6e022 it is Path::exists
/// (cys.rs:17001): a directory at the leaf prepares a resume.
#[test]
fn a4578_s1_r4_cli_resume_needs_a_regular_transcript_file() {
    let base = std::env::temp_dir().join(format!("cys-a4578-r4cli-{}-{}", std::process::id(), line!()));
    let _ = std::fs::remove_dir_all(&base);
    let cwd = "/Users/x/w/r4cli";
    let comp = cys::claude_project_component(cwd);
    let sid = "a4578r44-0000-4000-8000-000000000001";
    let cfg = base.join("claude");
    let leaf = cfg.join("projects").join(&comp).join(format!("{sid}.jsonl"));
    std::fs::create_dir_all(&leaf).expect("a directory at the transcript name");
    let c = cfg.to_string_lossy().into_owned();
    let arg = "--resume {session_id}";
    assert_eq!(resolve_resume_suffix("claude", arg, Some(sid), Some(&c), Some(cwd), "--continue"), None,
               "a directory was taken for the conversation file");
    std::fs::remove_dir(&leaf).expect("remove the directory");
    std::fs::write(&leaf, "{}").expect("the transcript file");
    assert_eq!(resolve_resume_suffix("claude", arg, Some(sid), Some(&c), Some(cwd), "--continue"),
               Some(format!("--resume {sid}")), "control: a regular file resumes");
    let _ = std::fs::remove_dir_all(&base);
}

/// RED-S1-R9-1 (D; ruling R9, codex M4). A Claude seat's folder is typed even when the adapter's env map has no such key.
#[test]
fn a4578_s1_r9_the_recorded_folder_is_typed_even_when_the_adapter_has_no_folder_key() {
    let lane = "/Users/x/.cys/claude-default-dept-7";
    let mut pairs: Vec<(String, String)> = vec![("OTHER".to_string(), "v".to_string())];
    apply_config_dir_override(&mut pairs, false, Some(lane));
    assert!(pairs.contains(&("CLAUDE_CONFIG_DIR".to_string(), lane.to_string())), "no folder key: {pairs:?}");
    assert!(pairs.contains(&("OTHER".to_string(), "v".to_string())), "another key was touched: {pairs:?}");
    #[cfg(unix)]
    assert!(render_launch("claude", &pairs).0.contains(&format!("CLAUDE_CONFIG_DIR=\"{lane}\" ")), "not on the typed line");
}

/// RED-S1-R9-2 (D, unix; H2). The typed folder survives the shell: \ " $ ` are escaped inside "...". Run through /bin/sh.
#[cfg(unix)]
#[test]
fn a4578_s1_r9_h2_the_typed_folder_reaches_the_process_unchanged() {
    let f = r#"/Users/x/odd "dir" $HOME `true` \end"#;
    let mut pairs = vec![("CLAUDE_CONFIG_DIR".to_string(), "${CYS_ACCOUNT_DIR:-$HOME/.cys/claude}".to_string())];
    apply_config_dir_override(&mut pairs, true, Some(f));
    let (line, _) = render_launch("printenv CLAUDE_CONFIG_DIR", &pairs);
    let out = std::process::Command::new("/bin/sh").arg("-c").arg(&line).output().expect("sh");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n'), f, "the shell changed the folder: {line}");
}

/// RED-S1-R9-3 (D, source pin). Only a Claude process gets the folder, and the settings reconcile takes the RAW folder.
#[test]
fn a4578_s1_r9_only_claude_gets_the_folder_and_settings_get_the_raw_value() {
    let body = fn_body(include_str!("../cys.rs"), "boot_agent_on_surface");
    let args = call_args(&body, "apply_config_dir_override");
    // D4: the Claude filter is the adapter identity (launches_claude), not the bare command word.
    assert!(body.contains("let is_claude = launches_claude(agent, exe);"), "no adapter-identity Claude test");
    assert!(args.get(2).is_some_and(|a| a.contains("config_dir") && a.contains("is_claude")), "no Claude filter: {args:?}");
    let raw = body.find("let settings_dir = config_dir").expect("settings read the typed (escaped) value");
    assert!(raw < body.find("reconcile_for_launch(").expect("settings reconcile"));
    assert!(fn_body(include_str!("../cys.rs"), "run_launch_agent_opts").contains("spec_cfg.is_none()"), "R6 x R9: no folder to type");
}

/// RED-S1-R10-1 (D; ruling R10, codex M6). "/" and "\" are one separator (case and a trailing separator already were).
#[test]
fn a4578_s1_r10_windows_reconnect_counts_slash_and_backslash_as_one_separator() {
    let rec = r"C:\Users\x\.cys\claude-default-dept-7";
    assert!(windows_reconnect_accepts(true, Some("C:/Users/x/.cys/claude-default-dept-7"), Some(rec)), "forward slashes");
    assert!(windows_reconnect_accepts(true, Some(r"c:\Users/x\.cys/Claude-Default-Dept-7/"), Some(rec)), "mixed, case, trailing");
    assert!(!windows_reconnect_accepts(true, Some("C:/Users/x/.cys/claude"), Some(rec)), "another folder stays refused");
    assert!(!windows_reconnect_accepts(false, Some(rec), Some(rec)), "no injected env stays refused");
}

/// RED-S1-R10-2 (D, source pin; G1, codex M6). Windows node-recover compares the pane's injected folder with the record BEFORE it
/// clears (C-u) or types. 88e6e022 checks env_injected only (C:25392-25399).
#[test]
fn a4578_s1_r10_node_recover_checks_the_injected_folder_before_it_clears() {
    let body = fn_body(include_str!("../cys.rs"), "run_node_recover");
    let at = body.find("windows_reconnect_accepts(").expect("node-recover does not use windows_reconnect_accepts");
    let args = call_args(&body[at..], "windows_reconnect_accepts");
    assert!(args.len() == 3 && args[1].contains("injected_config_dir") && args[2].contains("claude_config_dir"), "{args:?}");
    assert!(at < body.find("\"key\": \"C-u\"").expect("the clearing C-u"), "the folder check runs after the pane was cleared");
}

/// D5 (source pin; head S1-R2 final, codex M7, gemini m2 - replaces the R12 "armed before typing" pin, which C made red to
/// the other side). Agent meta and note are written only AFTER both launch writes returned Ok (each ends in `?`), so a refused
/// or unknown launch write leaves neither: no fresh-start note and no agent identity on a bare shell. The note is still
/// decided by the looked-for-and-not-found fact (G2).
#[test]
fn a4578_s1_d5_a_refused_launch_write_leaves_neither_agent_meta_nor_note() {
    let body = fn_body(include_str!("../cys.rs"), "boot_agent_on_surface");
    let meta = body.find("\"surface.set_meta\"").expect("boot_agent_on_surface no longer registers the agent meta");
    assert_eq!(body.matches("\"surface.set_meta\"").count(), 1, "a second meta write");
    assert!(body[meta..].contains("\"resume_note\": resume_note"), "the note is not written with the agent meta");
    let typed = body.find("request(\"surface.send_text\"").expect("the launch line write");
    let ret = body.find("\"surface.send_key\"").expect("the launch Return write");
    for (at, what) in [(typed, "launch line"), (ret, "launch Return")] {
        let ok = at + body[at..].find(".map_err(tag_launch_write)?").expect("a launch write that does not return on error");
        assert!(ok < meta, "agent meta and note are written before the {what} write returned");
    }
    assert!(body.contains("conversation_file_missing("), "the note is not decided by the looked-for-and-not-found fact (G2)");
}

/// RED-S1-R12-3 (N; ruling R12, gemini G2). Only a Claude seat whose conversation file was looked for and not found waits.
#[test]
fn a4578_s1_r12_only_a_claude_seat_whose_file_was_looked_for_and_not_found_waits() {
    let id = Some("a4578c12-0000-4000-8000-000000000001");
    assert!(conversation_file_missing("claude", id, Some(None)), "looked for, not found");
    assert!(!conversation_file_missing("claude", id, Some(Some("--resume a4578c12-0000-4000-8000-000000000001"))), "found");
    assert!(!conversation_file_missing("claude", id, None), "never looked for (no resume asked, no resume_arg)");
    assert!(!conversation_file_missing("claude", None, Some(None)), "no saved id: nothing was lost");
    assert!(!conversation_file_missing("claude", Some("  "), Some(None)), "a blank legacy id (C:16970)");
    assert!(!conversation_file_missing("gemini", id, Some(Some("--continue"))), "G2: gemini --continue");
    assert!(!conversation_file_missing("codex", id, Some(None)), "not a Claude seat");
}

/// D4 (head S1-R2 final; codex M6, a regression of B). A Claude adapter whose cmd is a full path keeps its recorded folder, as
/// v0.15.5 did: Claude is the adapter identity (agent "claude") or the command's file name without its folder and a
/// .exe/.cmd ending. Tested with and without the folder key in the adapter env; the settings folder takes the same test.
#[test]
fn a4578_s1_d4_a_full_path_claude_cmd_keeps_the_recorded_folder_and_its_settings_folder() {
    for (agent, cmd) in [
        ("claude", "/opt/homebrew/bin/claude --dangerously-skip-permissions"),
        ("claude", r"C:\Users\x\AppData\Roaming\npm\claude.cmd"),
        ("claude", "FOO=1 /usr/local/bin/claude.exe"),
        ("claude", "npx some-wrapper"),
        ("custom", "/usr/local/bin/claude"),
        ("claude", "claude"),
    ] {
        assert!(launches_claude(agent, extract_bin(cmd, agent)), "not seen as Claude: {agent} {cmd}");
    }
    for (agent, cmd) in [("codex", "/usr/local/bin/codex"), ("codex", "claudette"), ("gemini", "/x/claude/gemini")] {
        assert!(!launches_claude(agent, extract_bin(cmd, agent)), "seen as Claude: {agent} {cmd}");
    }
    let rec = "/Users/x/.cys/claude-default-dept-7";
    let is_claude = launches_claude("claude", extract_bin("/opt/homebrew/bin/claude", "claude"));
    for start in [vec![], vec![("CLAUDE_CONFIG_DIR".to_string(), "${CYS_ACCOUNT_DIR:-$HOME/.cys/claude}".to_string())]] {
        let mut pairs = start.clone();
        apply_config_dir_override(&mut pairs, true, Some(rec).filter(|_| is_claude));
        assert!(pairs.contains(&("CLAUDE_CONFIG_DIR".to_string(), rec.to_string())), "folder dropped ({start:?}): {pairs:?}");
        assert_eq!(seat_claude_config_dir(&pairs, is_claude).as_deref(), Some(rec), "settings folder ({start:?})");
    }
}

/// D2 (source pin; head S1-R2 final, codex M1). `cys restore` counts a held seat as its own outcome, in both places one arises
/// (a record flagged held is skipped; launch-agent answers 92), and its totals line says "held N". C printed the line for each
/// held seat but left it out of the totals.
#[test]
fn a4578_s1_d2_restore_counts_held_seats_in_its_totals() {
    let body = fn_body(include_str!("../cys.rs"), "run_restore");
    let skip = body.find("if entry[\"unknown_kept\"].as_bool() == Some(true) {").expect("the skip of a held record");
    let arm = body.find("rc == cys::EXIT_HELD_LOGIN_FOLDER").expect("the exit-92 arm");
    // A5834 u1-u3: a third way a seat is held - an automatic restore of a seat gone for a day waits (each of the three arms ends the seat)
    let gone = body.find("cys::gone_for_a_day(&entry, now_secs_f64()) {").expect("the gone-for-a-day hold");
    // A7135: a login folder that is gone (B), and a checked agy conversation that does not start (C), in the seat's own window and in a new one
    let folder = body.find("cys::seat_folder(role, &entry)) {").expect("the hold of a seat without its login folder");
    let own = body.find("seat_now(role, Some(sid)).is_ok() && agy_held(role, agent, sess.as_deref()) {").expect("the hold in the seat's own window");
    let new = body.find("rc == 1 && !no_resume && agy_held(role, agent, sess.as_deref()) {").expect("the hold after a new window");
    for (at, what) in [(skip, "held-record skip"), (arm, "exit-92 arm"), (gone, "gone-for-a-day hold"), (folder, "login folder"), (own, "own window"), (new, "new window")] {
        let next = body[at..].find("held += 1;").map(|o| at + o).expect("no held count");
        assert!(body[at..next].matches('\n').count() <= 3, "the {what} does not count the seat as held");
    }
    assert_eq!(body.matches("held += 1;").count(), 6, "held is counted elsewhere too");
    assert!(body.contains("· held {held} ·"), "the totals line leaves held seats out");
}

// ═════════════════════════════ A5 part P1 (worker-5 695, 12-16): no client starts a daemon ═════════════════════════════
// ORDER-A4578-A5-W695-684.md (P1: rows 1, 2, 10, 11); rows 1-5 of round/_evidence/a4578-a5/A5-RED-LIST-695.md (+ ADDENDUM-1).
// Status when written: NOT RUN (this seat runs no cargo). New item named here, stubbed with todo!() in cys.rs:
//   fn dead_socket_refusal(socket: &Path, default_base: &Path) -> String   (the one refusal line)
// The child-process rows run a COPY of this test binary as the CLI, with a scratch HOME and a fake `cysd` and `launchctl`
// first on PATH; both fakes only append one line to a marks file. No real launchctl, daemon, pack or login folder is used.

/// Names the argv (JSON array) the child CLI runs; unset = the child does nothing.
#[cfg(unix)]
pub(crate) const A5_CHILD_ARGS: &str = "CYS_A4578_A5_CLI_ARGS";

/// The child half: parses the argv as `main` does, sets the socket, the lane identity, then `run`, and exits with its code.
#[cfg(unix)]
#[test]
#[ignore = "child process of the A5 P1 rows; a no-op unless one of them starts it"]
fn a4578_a5_cli_child() {
    use std::io::Write;
    let Ok(raw) = std::env::var(A5_CHILD_ARGS) else { return };
    let argv: Vec<String> = serde_json::from_str(&raw).expect("argv JSON");
    let rc = match <Cli as clap::Parser>::try_parse_from(&argv) {
        Ok(cli) => {
            if let Some(s) = &cli.socket {
                std::env::set_var(cys::ENV_SOCKET, s);
            }
            initialize_lane_identity(&cli.command);
            run(cli.command)
        }
        Err(e) => {
            eprint!("{e}");
            2
        }
    };
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    std::process::exit(rc);
}

/// A short scratch root under /tmp (a unix socket path must stay under 104 bytes) holding `bin/` (a copy of this test
/// binary as `cys-a5`, so its sibling `cysd` is the fake; a fake `launchctl`), `h/` (HOME) and `marks`. Removed on drop.
#[cfg(unix)]
pub(crate) struct A5Scratch {
    pub(crate) root: std::path::PathBuf,
    pub(crate) bin: std::path::PathBuf,
    pub(crate) home: std::path::PathBuf,
    pub(crate) marks: std::path::PathBuf,
}

#[cfg(unix)]
impl A5Scratch {
    pub(crate) fn new(tag: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let root = std::path::PathBuf::from(format!("/tmp/.a5-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (bin, home, marks) = (root.join("bin"), root.join("h"), root.join("marks"));
        std::fs::create_dir_all(&bin).expect("scratch bin");
        std::fs::create_dir_all(&home).expect("scratch HOME");
        std::fs::copy(std::env::current_exe().expect("test binary"), bin.join("cys-a5")).expect("copy the test binary");
        let m = marks.display();
        let serve = root.join("serve-now");
        let fakes = [
            (
                "cysd",
                format!(
                    "#!/bin/sh\necho \"cysd pid=$$ cwd=$(pwd -P) direct=${{CYS_DAEMON_DIRECT_START:-}}\" >> '{m}'\n: > '{}'\nexit 0\n",
                    serve.display()
                ),
            ),
            // P1 revise (head ruling P1): one exit code per subcommand, 5 unless the row sets A5_RC_LIST / A5_RC_LOAD
            // (load and unload) / A5_RC_KICK; a kickstart that succeeds lets the fake daemon serve, as launchd would.
            (
                "launchctl",
                format!(
                    "#!/bin/sh\necho \"launchctl $*\" >> '{m}'\ncase \"$1\" in\n  list) exit \"${{A5_RC_LIST:-5}}\" ;;\n  \
                     load|unload) exit \"${{A5_RC_LOAD:-5}}\" ;;\n  kickstart) rc=\"${{A5_RC_KICK:-5}}\"; [ \"$rc\" = 0 ] && : > '{}'; \
                     exit \"$rc\" ;;\nesac\nexit 5\n",
                    serve.display()
                ),
            ),
        ];
        for (name, body) in fakes {
            let p = bin.join(name);
            std::fs::write(&p, body).expect("write a fake");
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod a fake");
        }
        Self { root, bin, home, marks }
    }

    /// The default base socket under this HOME (macOS: home/.local/state/cys; Linux: XDG state = home/.local/state).
    pub(crate) fn base_socket(&self) -> std::path::PathBuf {
        self.home.join(".local/state/cys/cys.sock")
    }

    pub(crate) fn marks(&self) -> Vec<String> {
        std::fs::read_to_string(&self.marks).unwrap_or_default().lines().map(str::to_string).collect()
    }

    pub(crate) fn clear_marks(&self) {
        let _ = std::fs::remove_file(&self.marks);
    }

    /// `<dir>/Applications/cys.app/Contents/MacOS` (an installed bundle, as the app's classify_bundle_dir names one)
    /// with a hard link of `bin/cys-a5` and a fake cysd that marks `bcysd` (the bundle's daemon) and lets the fake serve.
    #[cfg(target_os = "macos")]
    pub(crate) fn bundle_at(&self, dir: &std::path::Path) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let mac = dir.join("Applications/cys.app/Contents/MacOS");
        std::fs::create_dir_all(&mac).expect("scratch bundle");
        std::fs::hard_link(self.bin.join("cys-a5"), mac.join("cys-a5")).expect("link the CLI into the bundle");
        let body = format!(
            "#!/bin/sh\necho \"bcysd pid=$$ cwd=$(pwd -P) direct=${{CYS_DAEMON_DIRECT_START:-}}\" >> '{}'\n: > '{}'\nexit 0\n",
            self.marks.display(),
            self.root.join("serve-now").display()
        );
        std::fs::write(mac.join("cysd"), body).expect("write the bundle's fake cysd");
        std::fs::set_permissions(mac.join("cysd"), std::fs::Permissions::from_mode(0o755)).expect("chmod");
        mac
    }

    /// Runs `argv` through the child CLI with only PATH (fakes first), HOME, TMPDIR and `envs`. Returns (code, stderr).
    pub(crate) fn run(&self, argv: &[&str], envs: &[(&str, &str)]) -> (i32, String) {
        self.run_at(&self.bin.join("cys-a5"), &self.home, argv, envs)
    }

    /// `run` with the CLI started through `exe` (a link or a bundle copy of `bin/cys-a5`) and HOME = `home`.
    pub(crate) fn run_at(&self, exe: &std::path::Path, home: &std::path::Path, argv: &[&str], envs: &[(&str, &str)]) -> (i32, String) {
        let out = std::process::Command::new(exe)
            .args(["a4578_red_tests::a4578_a5_cli_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
            .env_clear()
            .env("RUST_MIN_STACK", "8388608") // .cargo/config.toml (B-464): clap in a libtest thread needs it
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("HOME", home)
            .env("TMPDIR", &self.root)
            .env(A5_CHILD_ARGS, serde_json::to_string(argv).unwrap())
            .envs(envs.iter().copied())
            .stdin(std::process::Stdio::null())
            .output()
            .expect("spawn the child CLI");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(stdout.contains("running 1 test"), "the child CLI did not run:\n{stdout}\n{stderr}");
        (out.status.code().unwrap_or(-1), stderr)
    }
}

#[cfg(unix)]
impl Drop for A5Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// RED-A5-P1-1 = R-A5-1 = M3 RED 1 (D; plan A5 rule 2, addendum-2 1.5 and M3, CEO A4590 "a probe must never start a
/// daemon"). A client command on a dead socket refuses with ONE line that names the starter and exits 69 (EX_UNAVAILABLE);
/// it starts no daemon and calls no launchctl - for the base, for a department lane, and with CYS_NO_AUTOSTART=1 (the
/// formation's child calls carry it). v0.15.5 / K: the base asks `launchctl list` and both spawn the sibling cysd
/// (cys.rs connect -> spawn_detached_daemon), then fail with exit 1 after 4 s.
#[cfg(unix)]
#[test]
fn a4578_a5_r1_a_client_on_a_dead_socket_refuses_with_69_and_starts_nothing() {
    let s = A5Scratch::new("r1");
    let base = s.base_socket();
    let lane = s.home.join(".local/state/cys-dept-dept-9/cys.sock");
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    std::fs::create_dir_all(lane.parent().unwrap()).unwrap();
    std::fs::create_dir_all(s.home.join(".cys/pack-dept-dept-9")).unwrap(); // K starts a lane only when its pack exists
    let (b, l) = (base.to_str().unwrap(), lane.to_str().unwrap());
    let cases: [(&str, Vec<(&str, &str)>, &str); 3] = [
        ("base", vec![("CYS_SOCKET", b)], "cys daemon start"),
        ("lane", vec![("CYS_SOCKET", l)], "cys-dept launch dept-9"),
        ("lane with CYS_NO_AUTOSTART=1", vec![("CYS_SOCKET", l), ("CYS_NO_AUTOSTART", "1")], "cys-dept launch dept-9"),
    ];
    for (what, envs, verb) in cases {
        s.clear_marks();
        let (rc, err) = s.run(&["cys", "status"], &envs);
        assert_eq!(rc, 69, "{what}: exit {rc}, stderr:\n{err}");
        let refusals: Vec<&str> = err.lines().filter(|x| x.contains("not running")).collect();
        assert_eq!(refusals.len(), 1, "{what}: one refusal line:\n{err}");
        assert!(refusals[0].contains(verb), "{what}: the refusal names `{verb}`: {}", refusals[0]);
        assert!(s.marks().is_empty(), "{what}: something was started or asked: {:?}\nstderr:\n{err}", s.marks());
    }
}

/// RED-A5-P1-2 = M3 RED 2 (N; addendum-2 M3, ruling 5 M3). `cys daemon start` when the service cannot load: ONE bounded
/// direct start (marked, so it never enters the handoff; cwd = HOME, daemon rule 3), then the command checks that the
/// daemon answers. Ten starts in a row give one direct daemon and no loop; every start ends 0; on macOS the first one
/// says that the service did not load. K: `daemon start` does not exist (clap usage error, exit 2).
#[cfg(unix)]
#[test]
fn a4578_m3_r2_a_failed_service_gives_at_most_one_direct_daemon_in_ten_starts() {
    use std::io::{BufRead, BufReader, Write};
    let s = A5Scratch::new("m3r2");
    let base = s.base_socket();
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    // The fake daemon's other half: once the fake cysd has run, this thread binds the base socket and answers everything.
    let (sock, serve) = (base.clone(), s.root.join("serve-now"));
    let server = std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        while !serve.exists() {
            if t0.elapsed() > std::time::Duration::from_secs(60) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let Ok(listener) = std::os::unix::net::UnixListener::bind(&sock) else { return };
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut line = String::new();
            if BufReader::new(&mut stream).read_line(&mut line).is_err() || line.trim().is_empty() {
                continue;
            }
            let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
            if req["method"] == "__stop" {
                break;
            }
            let _ = writeln!(stream, "{}", json!({"id": req["id"], "ok": true, "result": {"pong": true}}));
        }
    });
    let runs: Vec<(i32, String)> = (0..10).map(|_| s.run(&["cys", "daemon", "start"], &[])).collect();
    let marks = s.marks();
    if let Ok(mut w) = std::os::unix::net::UnixStream::connect(&base) {
        let _ = writeln!(w, "{}", json!({"id": 1, "method": "__stop"}));
        let _ = server.join();
    }
    let starts: Vec<&String> = marks.iter().filter(|m| m.starts_with("cysd ")).collect();
    assert_eq!(starts.len(), 1, "one direct daemon in ten starts: {marks:?}\nfirst stderr:\n{}", runs[0].1);
    let home = std::fs::canonicalize(&s.home).unwrap();
    assert!(starts[0].contains(&format!("cwd={}", home.display())), "the direct daemon runs in HOME: {}", starts[0]);
    let asked = marks.iter().filter(|m| m.starts_with("launchctl ")).count();
    assert!(asked <= 40, "no loop: {asked} launchctl calls in ten starts");
    for (i, (rc, err)) in runs.iter().enumerate() {
        assert_eq!(*rc, 0, "start {i}: exit {rc}\n{err}");
    }
    #[cfg(target_os = "macos")]
    {
        assert!(starts[0].contains("direct=1"), "the direct start is not marked (it would enter the handoff): {}", starts[0]);
        assert!(runs[0].1.contains("without its own macOS service"), "the first start does not say the service did not load:\n{}", runs[0].1);
    }
}

/// RED-A5-P1-3 = M3 RED 3 (N; addendum-2 M3 "refusal texts are checked against the commands shipped on each OS"). The
/// refusal is one line naming its socket and a verb that exists: `cys daemon start` for the base (in the clap tree on
/// every OS), `cys-dept launch <lane>` for a lane (a `launch)` arm in cys-dept). K: no such line, no `daemon start`.
#[test]
fn a4578_m3_r3_the_refusal_names_a_shipped_verb() {
    let base = std::path::Path::new("/Users/x/.local/state/cys/cys.sock");
    let lane = std::path::Path::new("/Users/x/.local/state/cys-dept-dept-9/cys.sock");
    assert!(<Cli as clap::Parser>::try_parse_from(["cys", "daemon", "start"]).is_ok(), "`cys daemon start` is not a shipped verb");
    let dept = include_str!("../../../cysjavis-pack/bin/cys-dept");
    assert!(dept.lines().any(|x| x.trim() == "launch)"), "cys-dept has no `launch` verb");
    let (b, l) = (dead_socket_refusal(base, base), dead_socket_refusal(lane, base));
    for (what, line, sock, verb) in [("base", &b, base, "cys daemon start"), ("lane", &l, lane, "cys-dept launch dept-9")] {
        assert!(!line.contains('\n') && !line.trim().is_empty(), "{what}: not one line: {line:?}");
        assert!(line.contains("not running"), "{what}: does not say the daemon is not running: {line}");
        assert!(line.contains(&sock.display().to_string()), "{what}: does not name its socket: {line}");
        assert!(line.contains(verb), "{what}: does not name `{verb}`: {line}");
    }
}

/// RED-A5-P1-4 = R-CR-4, Windows half (N; addendum-2 1.1/1.7 and 1.5). The task XML keeps RestartOnFailure (C: kept), the
/// CLI has `cys daemon start`, and the Windows arm of `cys daemon` runs the task (`schtasks /Run`) instead of leaving the
/// first start to the next logon. K: the Windows arm creates, deletes and queries only. Real Windows: not run until the
/// machine; this row reads the source on every OS.
#[test]
fn a4578_cr4_windows_task_restarts_on_failure_and_install_runs_it_at_once() {
    let src = include_str!("../cys.rs");
    assert!(fn_body(src, "cysd_task_xml").contains("RestartOnFailure"), "the task XML lost RestartOnFailure");
    let body = fn_body(src, "run_daemon_cmd");
    assert!(body.contains("DaemonAction::Start"), "`cys daemon` has no start arm");
    let w = body.find("#[cfg(windows)]").expect("the Windows arm of run_daemon_cmd");
    let end = w + body[w..].find("#[cfg(not(any(").expect("end of the Windows arm");
    assert!(body[w..end].contains("\"/Run\""), "the Windows arm never runs the task: a first start waits for the next logon");
}

// ═══════════════ A5 P1 revise (worker-5 695, 12-16): round/tickets-0156/HEAD-RULING-A4578-A5-P1-684.md ═══════════════
// M1 a daemon that accepts is never touched (M1b: a socket that is not the base never touches the base service); M2 the
// link into the bundle, no plist pointed at another cysd, no cysd outside /Applications registered; M3 no start during a
// factory reset; M4 a failed run = the failed-registration branch; M6/S1 the app (source pin). Status when written: NOT
// RUN (this seat runs no cargo). Same child-process rig as the P1 rows; no new product item is named.

/// The fake daemon of these rows: once a fake cysd (or a kickstart that succeeds) touched `serve`, it binds `sock` and
/// answers every request. Stopped, joined and cleaned up on drop.
#[cfg(unix)]
pub(crate) struct A5Base {
    pub(crate) sock: std::path::PathBuf,
    pub(crate) serve: std::path::PathBuf,
    pub(crate) stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) server: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl A5Base {
    pub(crate) fn start(sock: &std::path::Path, serve: &std::path::Path) -> Self {
        use std::io::{BufRead, BufReader, Write};
        use std::sync::atomic::Ordering;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s, v, halt) = (sock.to_path_buf(), serve.to_path_buf(), stop.clone());
        let server = std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            while !v.exists() {
                if halt.load(Ordering::SeqCst) || t0.elapsed() > std::time::Duration::from_secs(60) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let Ok(listener) = std::os::unix::net::UnixListener::bind(&s) else { return };
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                if halt.load(Ordering::SeqCst) {
                    break;
                }
                let mut line = String::new();
                if BufReader::new(&mut stream).read_line(&mut line).is_err() || line.trim().is_empty() {
                    continue;
                }
                let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                let _ = writeln!(stream, "{}", json!({"id": req["id"], "ok": true, "result": {"pong": true}}));
            }
        });
        Self { sock: sock.to_path_buf(), serve: serve.to_path_buf(), stop, server: Some(server) }
    }
}

#[cfg(unix)]
impl Drop for A5Base {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = std::os::unix::net::UnixStream::connect(&self.sock); // wakes a server that waits in accept
        if let Some(s) = self.server.take() {
            let _ = s.join();
        }
        let _ = std::fs::remove_file(&self.serve);
        let _ = std::fs::remove_file(&self.sock);
    }
}

/// A daemon that accepts and never answers (M1): bound at once; every connection is held open until drop.
#[cfg(unix)]
struct A5Mute {
    sock: std::path::PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    server: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl A5Mute {
    fn start(sock: &std::path::Path) -> Self {
        let listener = std::os::unix::net::UnixListener::bind(sock).expect("bind the mute socket");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let halt = stop.clone();
        let server = std::thread::spawn(move || {
            let mut held = Vec::new();
            for stream in listener.incoming() {
                if halt.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                if let Ok(s) = stream {
                    held.push(s);
                }
            }
        });
        Self { sock: sock.to_path_buf(), stop, server: Some(server) }
    }
}

#[cfg(unix)]
impl Drop for A5Mute {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = std::os::unix::net::UnixStream::connect(&self.sock);
        if let Some(s) = self.server.take() {
            let _ = s.join();
        }
        let _ = std::fs::remove_file(&self.sock);
    }
}

/// Writes the base plist that the app (or `cys daemon install`) writes for `daemon`, under the scratch `home` and with its
/// PATH (render_plist reads this test process's HOME, which is not the child's). Returns the plist path.
#[cfg(target_os = "macos")]
pub(crate) fn a5_plist(home: &std::path::Path, daemon: &std::path::Path) -> std::path::PathBuf {
    let real = cys::launchd::launchd_env_path(&cys::home_dir());
    let text = cys::launchd::render_plist(daemon, &home.join(".local/state/cys/cysd.log"));
    assert!(text.contains(&real), "render_plist no longer carries this HOME's PATH:\n{text}");
    let path = home.join("Library/LaunchAgents/com.cysjavis.cysd.plist");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text.replace(&real, &cys::launchd::launchd_env_path(home))).unwrap();
    path
}

/// RED-A5-P1-M1 (D; head ruling P1 M1, C-LOUD row 3). A daemon that accepts and never answers is never touched: `cys daemon
/// start` waits up to 15 s for an answer, then says in one line that it accepts but does not answer, exits 1, and has
/// registered, repaired, run and started nothing - with the base plist missing, naming a removed cysd, or naming this one.
/// The three run at once, each with its own HOME. 7fd31f66: one answer within 1 s decides; then the plist is written or
/// repaired, launchctl unload/load runs and one cysd is started (a living slow base would be unloaded).
#[cfg(unix)]
#[test]
fn a4578_a5_m1_a_daemon_that_accepts_and_never_answers_is_never_touched() {
    let s = A5Scratch::new("m1");
    let cysd = std::fs::canonicalize(s.bin.join("cysd")).unwrap().display().to_string();
    let cases = [("plist missing", None), ("plist stale", Some("/nonexistent/cys.app/Contents/MacOS/cysd".to_string())), ("plist present", Some(cysd))];
    let mut prepared = Vec::new();
    for (i, (what, program)) in cases.into_iter().enumerate() {
        let home = s.root.join(format!("h{i}"));
        let sock = home.join(".local/state/cys/cys.sock");
        std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
        let plist = home.join("Library/LaunchAgents/com.cysjavis.cysd.plist");
        if let Some(p) = program {
            std::fs::create_dir_all(plist.parent().unwrap()).unwrap();
            let text = format!("<plist><dict><key>ProgramArguments</key><array><string>{p}</string></array></dict></plist>\n");
            std::fs::write(&plist, text).unwrap();
        }
        let before = std::fs::read(&plist).ok();
        prepared.push((what, home, plist, before, A5Mute::start(&sock)));
    }
    let runs: Vec<_> = std::thread::scope(|sc| {
        let handles: Vec<_> = prepared
            .into_iter()
            .map(|(what, home, plist, before, mute)| {
                let s = &s;
                sc.spawn(move || {
                    let (rc, err) = s.run_at(&s.bin.join("cys-a5"), &home, &["cys", "daemon", "start"], &[]);
                    drop(mute);
                    (what, rc, err, before, std::fs::read(&plist).ok())
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("a run thread")).collect()
    });
    let marks = s.marks();
    assert!(!marks.iter().any(|m| m.contains("cysd pid=")), "a cysd was started beside a daemon that accepts: {marks:?}");
    let changing: Vec<&String> = marks.iter().filter(|m| m.starts_with("launchctl ") && !m.starts_with("launchctl list")).collect();
    assert!(changing.is_empty(), "launchctl changed something: {changing:?}");
    for (what, rc, err, before, after) in runs {
        assert_eq!(rc, 1, "{what}: exit {rc}\n{err}");
        assert!(err.contains("accepts but does not answer"), "{what}: no such line:\n{err}");
        assert_eq!(before, after, "{what}: the plist was changed");
    }
}

/// RED-A5-P1-M1b (D; head ruling P1 M1 "a live daemon is never touched", found while fixing it). `cys daemon start` on a
/// socket that is not the base (a department lane, a scratch socket) never touches the base service - repairing a stale
/// base plist unloads the base with its seats - and starts ONE cysd for that socket directly, in HOME, marked. 7fd31f66:
/// the base service is registered or repaired for any socket (launchctl unload/load); on Windows the base task is run and
/// the lane is waited for in vain (javis_phoenix _win_restart_daemon passes a lane socket).
#[cfg(unix)]
#[test]
fn a4578_a5_m1_a_socket_that_is_not_the_base_never_touches_the_base_service() {
    let s = A5Scratch::new("m1b");
    let lane = s.home.join(".local/state/cys-dept-dept-9/cys.sock");
    std::fs::create_dir_all(lane.parent().unwrap()).unwrap();
    std::fs::create_dir_all(s.home.join(".cys/pack-dept-dept-9")).unwrap(); // the direct start's lane-pack pair guard
    let scratch = s.root.join("x.sock");
    let home = std::fs::canonicalize(&s.home).unwrap();
    for (what, sock) in [("lane", &lane), ("scratch socket", &scratch)] {
        s.clear_marks();
        let fake = A5Base::start(sock, &s.root.join("serve-now"));
        let (rc, err) = s.run(&["cys", "daemon", "start"], &[("CYS_SOCKET", sock.to_str().unwrap())]);
        drop(fake);
        let marks = s.marks();
        assert_eq!(rc, 0, "{what}: exit {rc}\n{err}\n{marks:?}");
        assert!(!marks.iter().any(|m| m.starts_with("launchctl ")), "{what}: the base service was asked: {marks:?}");
        assert!(!s.home.join("Library/LaunchAgents/com.cysjavis.cysd.plist").exists(), "{what}: a base plist was written");
        let starts: Vec<&String> = marks.iter().filter(|m| m.starts_with("cysd ")).collect();
        assert_eq!(starts.len(), 1, "{what}: one direct start: {marks:?}\n{err}");
        assert!(starts[0].contains(&format!("cwd={}", home.display())), "{what}: not in HOME: {}", starts[0]);
        assert!(starts[0].contains("direct=1"), "{what}: the direct start is not marked: {}", starts[0]);
    }
}

/// RED-A5-P1-M2a (D, macOS; head ruling P1 M2). /usr/local/bin/cys and cysd are links into /Applications/cys.app, and
/// current_exe() gives the link (measured 12-16: _NSGetExecutablePath through a link answers the link path, which Rust's
/// std returns unchanged: _evidence/a4578-a5/p1/m2-current-exe-probe.out). `cys daemon start` through such a link compares
/// the RESOLVED cysd with the plist the app wrote for the bundle: Present - the plist stays byte for byte, nothing is
/// loaded or unloaded, the service is run once. 7fd31f66: the sibling is the link, the plist looks stale and is rewritten.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_m2_a_cli_through_a_link_into_the_bundle_finds_the_service_present() {
    let s = A5Scratch::new("m2a");
    let mac = s.bundle_at(&s.root);
    let links = s.root.join("usr-local-bin");
    std::fs::create_dir_all(&links).unwrap();
    std::os::unix::fs::symlink(mac.join("cys-a5"), links.join("cys-a5")).unwrap();
    std::os::unix::fs::symlink(mac.join("cysd"), links.join("cysd")).unwrap();
    let plist = a5_plist(&s.home, &std::fs::canonicalize(mac.join("cysd")).unwrap());
    let before = std::fs::read(&plist).unwrap();
    let base = s.base_socket();
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    let fake = A5Base::start(&base, &s.root.join("serve-now"));
    let envs = [("A5_RC_LIST", "0"), ("A5_RC_KICK", "0")];
    let (rc, err) = s.run_at(&links.join("cys-a5"), &s.home, &["cys", "daemon", "start"], &envs);
    drop(fake);
    let marks = s.marks();
    assert_eq!(rc, 0, "exit {rc}\n{err}\n{marks:?}");
    assert_eq!(std::fs::read(&plist).unwrap(), before, "the plist of the bundle was rewritten:\n{err}\n{marks:?}");
    let reload = marks.iter().any(|m| m.starts_with("launchctl load") || m.starts_with("launchctl unload"));
    assert!(!reload, "the service was unloaded or loaded: {marks:?}");
    assert_eq!(marks.iter().filter(|m| m.starts_with("launchctl kickstart")).count(), 1, "the service runs once: {marks:?}");
    assert!(!marks.iter().any(|m| m.contains("cysd pid=")), "a cysd was started directly beside the service: {marks:?}");
}

/// RED-A5-P1-M2b (D, macOS; head ruling P1 M2). `cys daemon start` never registers a cysd outside /Applications and
/// ~/Applications (the app refuses that too: classify_bundle_dir) and never points a plist whose program file exists at
/// another cysd: (1) a worktree binary and a good plist, (2) a worktree binary and no plist, (3) the bundle in
/// Applications and a plist naming the one in ~/Applications. Each time the plist stays as it was, nothing is loaded, and
/// the start is the failed-registration branch: its line and ONE direct start of THIS cysd. 7fd31f66: (1) and (3) rewrite
/// the plist, (2) writes one naming the worktree.
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_m2_a_cysd_outside_applications_or_a_plist_for_another_cysd_is_never_registered() {
    let s = A5Scratch::new("m2b");
    let mac = s.bundle_at(&s.root);
    let other = s.bundle_at(&s.home); // ~/Applications/cys.app
    let base = s.base_socket();
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    let plist = s.home.join("Library/LaunchAgents/com.cysjavis.cysd.plist");
    let cases = [
        ("worktree binary, good plist", s.bin.join("cys-a5"), Some(mac.join("cysd")), "cysd pid="),
        ("worktree binary, no plist", s.bin.join("cys-a5"), None, "cysd pid="),
        ("bundle binary, plist for another bundle", mac.join("cys-a5"), Some(other.join("cysd")), "bcysd pid="),
    ];
    for (what, exe, named, started) in cases {
        s.clear_marks();
        let _ = std::fs::remove_file(&plist);
        if let Some(d) = &named {
            a5_plist(&s.home, &std::fs::canonicalize(d).unwrap());
        }
        let before = std::fs::read(&plist).ok();
        let fake = A5Base::start(&base, &s.root.join("serve-now"));
        let (rc, err) = s.run_at(&exe, &s.home, &["cys", "daemon", "start"], &[]);
        drop(fake);
        let marks = s.marks();
        assert_eq!(rc, 0, "{what}: exit {rc}\n{err}\n{marks:?}");
        assert_eq!(std::fs::read(&plist).ok(), before, "{what}: the plist was written:\n{err}\n{marks:?}");
        let reload = marks.iter().any(|m| m.starts_with("launchctl load") || m.starts_with("launchctl unload"));
        assert!(!reload, "{what}: the service was unloaded or loaded: {marks:?}");
        let direct: Vec<&String> = marks.iter().filter(|m| m.contains("cysd pid=")).collect();
        assert_eq!(direct.len(), 1, "{what}: one direct start: {marks:?}\n{err}");
        assert!(direct[0].starts_with(started), "{what}: another cysd was started: {}", direct[0]);
        assert!(err.contains("without its own macOS service"), "{what}: the failed-registration line is missing:\n{err}");
    }
}

/// RED-A5-P1-M3 (D; head ruling P1 M3, the A3 rule of the old connect()). While a factory reset runs, `cys daemon start`
/// starts nothing: one line, exit 1, no launchctl, no cysd, and the reset's sentinel stays (it was read as live). The
/// reset's owner is a process named `cys`, as factory_reset::reset_in_progress requires: a copy of this test program,
/// waiting in a4578_a5_tests::a4578_a5_m3_reset_owner_child, alive before and after the start (a copy of /bin/sleep is killed by macOS at
/// once, exit 137: then no reset was live and the start was right to go on - head ruling P3C-GREEN-REDS).
/// 7fd31f66: no such check; the base is registered and a cysd started in the middle of the reset.
#[cfg(unix)]
#[test]
fn a4578_a5_m3_a_factory_reset_in_progress_starts_nothing() {
    let s = A5Scratch::new("m3");
    let holder_dir = s.root.join("holder");
    std::fs::create_dir_all(&holder_dir).unwrap();
    std::fs::copy(s.bin.join("cys-a5"), holder_dir.join("cys")).expect("copy this test program as cys");
    let ready = s.root.join("holder-ready");
    let mut holder = std::process::Command::new(holder_dir.join("cys"))
        .args(["a4578_a5_tests::a4578_a5_m3_reset_owner_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env(crate::a4578_a5_tests::A5_M3_OWNER, &ready)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the reset owner");
    // INT3 R5: until the copy runs its own code (macOS kills a refused copy before that), in place of a fixed 2 s pause
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !ready.exists() && matches!(holder.try_wait(), Ok(None)) {
        assert!(std::time::Instant::now() < until, "the reset owner neither ran nor ended in 60 s"); // wallclock: guard ends only a wait for a child that never starts; the verdict is the alive check below
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(matches!(holder.try_wait(), Ok(None)), "the reset owner is not alive before the start: {:?}", holder.try_wait());
    let sentinel = s.home.join(".local/state/.cys-factory-reset-in-progress");
    std::fs::create_dir_all(sentinel.parent().unwrap()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    std::fs::write(&sentinel, format!("{now} {}", holder.id())).unwrap();
    let (rc, err) = s.run(&["cys", "daemon", "start"], &[]);
    let alive_after = matches!(holder.try_wait(), Ok(None));
    let _ = holder.kill();
    let _ = holder.wait();
    assert!(alive_after, "the reset owner was not alive after the start: the row proves nothing\n{err}");
    assert_eq!(rc, 1, "exit {rc}\n{err}");
    assert!(err.contains("factory reset"), "no line about the reset:\n{err}");
    assert!(s.marks().is_empty(), "something was asked or started during the reset: {:?}\n{err}", s.marks());
    assert!(sentinel.exists(), "the reset sentinel was removed: the check did not see the reset as live");
}

/// RED-A5-P1-M4 (D, macOS; head ruling P1 M4). The service registers but does not run (kickstart fails, e.g. no GUI
/// session): treated like a failed registration - the reason, the plan's line and ONE direct start of the bundle's cysd,
/// then the wait; never two. 7fd31f66: the failed run is an error and no daemon (v0.15.5 fell back to the sibling).
#[cfg(target_os = "macos")]
#[test]
fn a4578_a5_m4_a_service_that_registers_but_does_not_run_gives_one_direct_start() {
    let s = A5Scratch::new("m4");
    let mac = s.bundle_at(&s.home); // F2: only /Applications and ~/Applications may register
    let base = s.base_socket();
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    let fake = A5Base::start(&base, &s.root.join("serve-now"));
    let (rc, err) = s.run_at(&mac.join("cys-a5"), &s.home, &["cys", "daemon", "start"], &[("A5_RC_LOAD", "0")]);
    drop(fake);
    let marks = s.marks();
    assert_eq!(rc, 0, "exit {rc}\n{err}\n{marks:?}");
    assert!(s.home.join("Library/LaunchAgents/com.cysjavis.cysd.plist").exists(), "not registered: {marks:?}\n{err}");
    assert_eq!(marks.iter().filter(|m| m.starts_with("launchctl kickstart")).count(), 1, "one run: {marks:?}");
    let direct: Vec<&String> = marks.iter().filter(|m| m.contains("cysd pid=")).collect();
    assert_eq!(direct.len(), 1, "one direct start after the failed run: {marks:?}\n{err}");
    assert!(direct[0].starts_with("bcysd pid=") && direct[0].contains("direct=1"), "not the bundle's, or not marked: {}", direct[0]);
    assert!(err.contains("without its own macOS service"), "the plan's line is missing:\n{err}");
}

/// RED-A5-P1-M6/S1 (N, source pin; head ruling P1 M6 and S1). On Windows the app starts `cys daemon start` and does not
/// wait for it inside the async boot step; it waits for the daemon itself, async, 45 s, and that limit kills nothing. On
/// macOS with launchd_owns the app does not print the plan's "without its own macOS service": there the service exists
/// and is only slow. 7fd31f66: `.status()` (no limit, on the async worker) and the plan's line in both cases.
#[test]
fn a4578_a5_m6_s1_the_app_does_not_block_its_boot_on_the_windows_start_and_names_a_slow_service() {
    let app = include_str!("../../../src-tauri/src/main.rs");
    let body = fn_body(app, "bootstrap_start");
    let w = body.find("#[cfg(windows)]").expect("the Windows half of bootstrap_start");
    let end = w + body[w..].find("#[cfg(not(windows))]").expect("the end of the Windows half");
    let win = &body[w..end];
    assert!(!win.contains(".status()") && !win.contains(".output()"), "the app waits for `cys daemon start` on its async worker");
    assert!(win.contains(".spawn()"), "the app does not start `cys daemon start`");
    assert!(!win.contains(".kill()"), "the limit kills something");
    assert!(app.contains("const ROW4_ATTEMPTS: u32 = if cfg!(windows) { 450 } else { 40 };"), "the Windows wait is not 45 s");
    assert!(body.contains("Line(_) if launchd_owns =>"), "with launchd_owns the app still says the service is missing");
}

/// RED-A5-P2-S3 (D; head ruling P1 S3: "the app's direct start has no CYS_DAEMON_DIRECT_START. Set it with the handoff, or
/// the direct daemon hands itself to the service that failed"). The app's one direct start (BootstrapStep::DirectStart ->
/// spawn_bundled_cysd) carries the marker, as `cys daemon start`'s direct start does (cys.rs spawn_detached_daemon): with it
/// the starting base cysd knows the service could not run and listens in place (cysd lane_start, R4-3 base rows).
/// K / P1: spawn_bundled_cysd sets no such variable.
#[test]
fn a4578_a5_s3_the_app_direct_start_carries_the_direct_start_marker() {
    let app = include_str!("../../../src-tauri/src/main.rs");
    let body = fn_body(app, "spawn_bundled_cysd");
    assert!(body.contains(r#".env("CYS_DAEMON_DIRECT_START", "1")"#), "the app's direct start carries no marker:\n{body}");
    let calls = app.matches("spawn_bundled_cysd()").count() - app.matches("fn spawn_bundled_cysd()").count();
    assert_eq!(calls, 1, "the app starts cysd directly at a second place");
}
