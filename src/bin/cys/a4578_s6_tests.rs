//! A4578 S6/B3: a seat's command keeps its lane. HEAD-RULING-S6-B3-697.md (9a067498) + ADD1 (802e0606), design S6-DESIGN-703.md.
//! Worker-5 703, 2026-12-17. Every row is a real process tree: <parent> -> /bin/sh -> the CLI. The parent is this test program under
//! the name it plays (cysd, codex, cys-app), and it is CUT OFF from whoever started the test (its own parent is launchd): started from a
//! seat, a real claude and a real cysd would stand above it. Scratch HOME; no real daemon; the only list read is the scratch one.
#![cfg(all(test, target_os = "macos"))]
use crate::a4578_red_tests::{A5Scratch, A5_CHILD_ARGS};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Answers every request line and writes "<who> <method>" to `marks`; identify names `sock`, `pid`, the incarnation and `seat`.
fn serve(sock: &Path, marks: PathBuf, who: &'static str, seat: Option<u64>) {
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    let l = std::os::unix::net::UnixListener::bind(sock).unwrap();
    let (path, pid) = (sock.to_str().unwrap().to_string(), std::process::id());
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let (marks, path) = (marks.clone(), path.clone());
            std::thread::spawn(move || {
                let mut w = s.try_clone().unwrap();
                for line in BufReader::new(s).lines().map_while(Result::ok) {
                    let r: Value = serde_json::from_str(&line).unwrap_or_default();
                    let m = r["method"].as_str().unwrap_or("?").to_string();
                    if m != "system.identify" {
                        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&marks).unwrap();
                        // codex S6 r1 C1: which pack a text came from (the rows that write these markers; no other text holds them)
                        let tag = ["BASE_PACK_MARKER", "DEPT_PACK_MARKER"].into_iter().find(|k| line.contains(k)).map_or(String::new(), |k| format!(" {k}"));
                        writeln!(f, "{who} {m}{tag}").unwrap();
                    }
                    let result = json!({"socket_path": path, "daemon_pid": pid, "incarnation": "i-1", "caller": {"surface_id": seat}, "ok": true, "surfaces": []});
                    let _ = writeln!(w, "{}", json!({"id": r["id"], "ok": true, "result": result}));
                }
            });
        }
    });
}

/// The parent of a row. S6_LANE = "<socket> <its seat number>": it is that department's daemon (socket, epoch file). Then it runs
/// `/bin/sh -c $S6_SH` with the environment S6_ENV (JSON, nothing else) and leaves the exit code and stderr in S6_OUT.
#[test]
#[ignore = "the parent process of the S6 rows; a no-op unless a row starts it"]
fn a4578_s6_parent() {
    let Ok(out) = std::env::var("S6_OUT").map(PathBuf::from) else { return };
    let t = std::time::Instant::now();
    while unsafe { libc::getppid() } != 1 {
        assert!(t.elapsed().as_secs() < 20, "still hangs below the process that started it"); // wallclock: guard the starter sh has already exited (the row waits for it), so launchd owns this process at once; 20 s only ends a hang
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if let Ok(lane) = std::env::var("S6_LANE") {
        let (sock, seat) = lane.split_once(' ').unwrap();
        serve(Path::new(sock), out.with_file_name("marks"), "lane", seat.parse().ok());
        let epoch = cys::lane::epoch_path_in(&cys::lane::state_dir(), Path::new(sock));
        std::fs::create_dir_all(epoch.parent().unwrap()).unwrap();
        std::fs::write(epoch, json!({"socket": sock, "pid": std::process::id(), "incarnation": "i-1"}).to_string()).unwrap();
    }
    let env: std::collections::BTreeMap<String, String> = serde_json::from_str(&std::env::var("S6_ENV").unwrap()).unwrap();
    let o = Command::new("/bin/sh").args(["-c", &std::env::var("S6_SH").unwrap()]).env_clear().envs(env).stdin(Stdio::null()).output().unwrap();
    let part = out.with_extension("part"); // the row waits for the whole file
    std::fs::write(&part, json!({"rc": o.status.code(), "err": String::from_utf8_lossy(&o.stderr), "out": String::from_utf8_lossy(&o.stdout)}).to_string()).unwrap();
    std::fs::rename(part, out).unwrap();
}

struct Rig {
    s: A5Scratch,
    base: PathBuf,
    lane: PathBuf,
    said: std::cell::RefCell<String>,
}

impl Rig {
    fn new(tag: &str) -> Self {
        let s = A5Scratch::new(tag);
        let (base, lane) = (s.base_socket(), s.home.join(".local/state/cys-dept-d1/cys.sock"));
        serve(&base, s.root.join("marks"), "base", None);
        std::fs::create_dir_all(s.home.join(".cys")).unwrap();
        std::fs::write(s.home.join(".cys/depts.json"), json!({"depts": {"d1": {"socket": lane}}}).to_string()).unwrap();
        Rig { s, base, lane, said: Default::default() }
    }

    /// `cys <args>` below a parent named `parent` ("cysd" = d1's daemon, whose seat is `seat`) with `names` besides HOME and PATH.
    /// Returns (exit code, stderr without the test program's own lines, the changes the two daemons saw).
    fn run(&self, parent: &str, seat: u64, names: &[(&str, &str)], args: &[&str]) -> (i64, String, Vec<String>) {
        let cli = format!("'{}' a4578_red_tests::a4578_a5_cli_child --exact --ignored --nocapture --test-threads=1", self.s.bin.join("cys-a5").display());
        self.run_sh(parent, seat, names, args, &cli)
    }

    /// `run` with the shell line `sh` in place of the CLI alone (a terminal around it, a hook script).
    fn run_sh(&self, parent: &str, seat: u64, names: &[(&str, &str)], args: &[&str], sh: &str) -> (i64, String, Vec<String>) {
        let exe = self.s.root.join(parent).join(parent);
        if !exe.exists() {
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::copy(self.s.bin.join("cys-a5"), &exe).unwrap(); // a copy: a link would keep the first name
        }
        for f in [self.s.root.join("marks"), self.lane.clone()] {
            let _ = std::fs::remove_file(f);
        }
        let argv = serde_json::to_string(&[&["cys"][..], args].concat()).unwrap();
        let mut env: std::collections::BTreeMap<&str, &str> = [("HOME", self.s.home.to_str().unwrap()), ("PATH", self.s.bin.to_str().unwrap()),
            ("TMPDIR", self.s.root.to_str().unwrap()), ("RUST_MIN_STACK", "8388608"), (A5_CHILD_ARGS, argv.as_str())].into();
        env.extend(names.iter().copied());
        let out = self.s.root.join("out");
        let _ = std::fs::remove_file(&out);
        let mut c = Command::new("/bin/sh"); // it starts the parent and ends at once: launchd takes the parent over
        c.args(["-c", "\"$0\" \"$@\" & exit 0"]).arg(&exe).args(["a4578_s6_tests::a4578_s6_parent", "--exact", "--ignored", "--test-threads=1"]).env_clear()
            .env("HOME", &self.s.home).env("PATH", &self.s.bin).env("RUST_MIN_STACK", "8388608").env("S6_OUT", &out)
            .env("S6_SH", sh).env("S6_ENV", serde_json::to_string(&env).unwrap()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if parent == "cysd" {
            c.env("S6_LANE", format!("{} {seat}", self.lane.display()));
        }
        assert!(c.status().unwrap().success());
        let t = std::time::Instant::now();
        while !out.exists() {
            assert!(t.elapsed().as_secs() < 120, "CONTROL: the parent {parent} did not end");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        let marks = std::fs::read_to_string(self.s.root.join("marks")).unwrap_or_default().lines().map(String::from).collect();
        *self.said.borrow_mut() = v["out"].as_str().unwrap_or_default().to_string();
        (v["rc"].as_i64().unwrap_or(-1), v["err"].as_str().unwrap_or_default().to_string(), marks)
    }
}

const FEED: [&str; 6] = ["feed", "push", "--title", "t", "--body", "b"];

/// Row 1. A stripped tool shell (no CYS_* name) below a department's daemon: a command that changes something reaches the LANE.
/// acc6a43a: only 17 commands use the found lane, these three go to the base.
#[test]
fn a4578_s6_b3_a_tool_child_without_a_socket_changes_nothing_at_the_base() {
    let r = Rig::new("s6a");
    let letter = r.s.root.join("letter");
    std::fs::write(&letter, "hello").unwrap();
    for (args, method) in [(vec!["close-surface", "surface:7"], "surface.close"), (FEED.to_vec(), "feed.push"), (vec!["pause"], "system.pause"),
        (vec!["send", "--surface", "surface:7", "--file", letter.to_str().unwrap()], "surface.send_text")] {
        let (rc, err, marks) = r.run("cysd", 7, &[], &args);
        let base: Vec<&String> = marks.iter().filter(|m| m.starts_with("base ")).collect();
        assert!(base.is_empty(), "{args:?}: the change went to the base: {base:?} ({rc})\n{err}");
        assert!(marks.contains(&format!("lane {method}")), "{args:?}: it did not reach the lane: {marks:?} ({rc})\n{err}");
    }
}

/// Q4 (ADD1). The socket is gone but another seat name is there: taken away on purpose = the BASE, in the three forms our own
/// scripts use, each below a department's real daemon. acc6a43a: `send` uses the found lane; `feed push` reaches the base.
#[test]
fn a4578_s6_b3_a_socket_taken_away_on_purpose_is_the_base() {
    let r = Rig::new("s6q");
    let pack = ("CYS_PACK_DIR", "/x/pack-dept-d1");
    let (id, sref, role) = (("CYS_SURFACE_ID", "7"), ("CYS_SURFACE_REF", "surface:7"), ("CYS_ROLE", "master"));
    let mut wrong = Vec::new();
    for (form, names) in [("1 only the socket (cys-dept)", vec![pack, id, sref, role]), ("2 socket, id and ref (bootstrap)", vec![pack, role]), ("3 only the pack left (the tick)", vec![pack])] {
        for (args, method) in [(vec!["send", "--surface", "surface:3", "hello"], "surface.send_text"), (FEED.to_vec(), "feed.push")] {
            let (rc, err, marks) = r.run("cysd", 7, &names, &args);
            if marks.iter().any(|m| m.starts_with("lane ")) || !marks.contains(&format!("base {method}")) {
                wrong.push(format!("{form}, {}: {marks:?} ({rc}) {err}", args[0]));
            }
        }
    }
    assert!(wrong.is_empty(), "meant for the base, but: {wrong:#?}");
}

/// Row 4 (Q2). No terminal, no cysd, no tool service, no name: a job of the owner goes on, at the base, with ONE warning line.
/// M3: below the app the same call says nothing. acc6a43a: the base, and no line at all.
#[test]
fn a4578_s6_b3_a_detached_job_goes_to_the_base_with_one_warning_and_the_app_without() {
    let r = Rig::new("s6d");
    let (rc, err, marks) = r.run("cys-app", 0, &[], &FEED);
    assert!(marks.contains(&"base feed.push".into()) && !err.contains("CYS_SOCKET"), "the app: {marks:?} ({rc})\n{err}");
    let (rc, err, marks) = r.run("job", 0, &[], &FEED);
    assert!(marks.contains(&"base feed.push".into()), "the owner's job was stopped: {marks:?} ({rc})\n{err}");
    assert_eq!(err.lines().filter(|l| l.contains("CYS_SOCKET")).count(), 1, "not one warning line:\n{err}");
}

/// Rows 2 and M2. A tool service (codex) without a cysd above it: a change is refused before anything is sent, exit 93, one line that
/// names the way out; a read answers "unknown" with 93. A named target goes through. acc6a43a: everything goes to the base.
#[test]
fn a4578_s6_b3_a_tool_service_without_a_lane_changes_nothing() {
    let r = Rig::new("s6t");
    let (rc, err, marks) = r.run("codex", 0, &[], &FEED);
    assert!(marks.is_empty(), "a tool service without a lane changed the base: {marks:?}\n{err}");
    assert_eq!(rc, 93, "{err}");
    assert!(err.contains("--socket") && err.contains("depts.json"), "the line does not say what to do:\n{err}");
    assert_eq!(r.run("codex", 0, &[], &["list"]).0, 93, "a read");
    let lane = r.base.to_str().unwrap().to_string();
    assert!(r.run("codex", 0, &[("CYS_SOCKET", lane.as_str())], &FEED).2.contains(&"base feed.push".into()), "a named target");
}

/// M1. The commands that our hooks and status lines call in a person's own Claude or Codex outside cys answer as v0.15.5 does: below
/// a tool service exactly as below a plain job - same exit code, same stdout, same stderr, no new line, never 93. GREEN before and
/// after; the values themselves are printed and kept in the evidence, to be compared between the two commits.
#[test]
fn a4578_s6_b3_our_hooks_outside_cys_answer_as_before() {
    let r = Rig::new("s6h");
    for args in [vec!["usage-event-stdin"], vec!["usage-report-stdin"], vec!["usage-report-stdin", "--quiet"], vec!["usage-report-stdin", "--agy"], vec!["hook", "user-prompt-submit"],
        vec!["boot-intent"], vec!["reclaim-role", "--auto"]] {
        let mut seen = Vec::new();
        for parent in ["codex", "job"] {
            let (rc, err, marks) = r.run(parent, 0, &[], &args);
            let own = |t: &str| t.lines().filter(|l| !l.starts_with("running 1 test") && !l.trim().is_empty()).map(String::from).collect::<Vec<_>>();
            seen.push((rc, own(&r.said.borrow()), own(&err), marks));
        }
        println!("M1 {args:?}: {:?}", seen[0]);
        assert!(seen[0].0 != 93 && !seen[0].2.iter().any(|l| l.contains("CYS_SOCKET") || l.contains("--socket")), "{args:?}: a hook outside cys gets a new answer: {:?}", seen[0]);
        assert_eq!(seen[0], seen[1], "{args:?}: below a tool service it answers differently");
    }
}

/// Row 5 (Q3). The number of the seat that is CHANGED comes from the environment, and this daemon knows the caller as another seat: refused.
/// The environment that only names the SENDER never refuses: a department writes to the base. acc6a43a: seat 7 of the other life is changed.
#[test]
fn a4578_s6_b3_a_seat_number_of_another_life_changes_nothing() {
    let r = Rig::new("s6n");
    let (lane, base) = (r.lane.to_str().unwrap().to_string(), r.base.to_str().unwrap().to_string());
    let names = |sock: &'static str| vec![("CYS_SOCKET", sock), ("CYS_PACK_DIR", "/x/pack-dept-d1"), ("CYS_SURFACE_ID", "7"), ("CYS_SURFACE_REF", "surface:7"), ("CYS_ROLE", "master")];
    let (l, b): (&'static str, &'static str) = (lane.leak(), base.leak());
    let set = ["set-status", "--state", "working"];
    let (_, err, marks) = r.run("cysd", 7, &names(l), &set);
    assert!(marks.iter().any(|m| m == "lane status.set"), "CONTROL: its own seat: {marks:?}\n{err}");
    let (_, err, marks) = r.run("cysd", 7, &names(b), &["send", "--surface", "surface:3", "hello"]);
    assert!(marks.contains(&"base surface.send_text".into()), "CONTROL: a head writes to the base: {marks:?}\n{err}");
    let (rc, err, marks) = r.run("cysd", 9, &names(l), &set);
    assert!(!marks.iter().any(|m| m == "lane status.set"), "the seat of another life was changed: {marks:?} ({rc})\n{err}");
    assert_eq!(rc, 93, "{err}");
}

/// Row 7. A command that also needs the pack, below a department's daemon and without CYS_PACK_DIR: refused, both names in the line.
#[test]
fn a4578_s6_b3_a_mixed_command_without_the_pack_is_refused() {
    let r = Rig::new("s6m");
    let (rc, err, _) = r.run("cysd", 7, &[], &["todo-path"]);
    assert_eq!(rc, 93, "the base's pack was used for the lane: {}\n{err}", r.said.borrow());
    assert!(err.contains("CYS_SOCKET") && err.contains("CYS_PACK_DIR"), "{err}");
}

/// Review 1, gemini M1 (HEAD-RULING-S6-R1-GEMINI-707): Q3 refuses only a seat number taken from the environment. `set-status --surface`
/// names the seat itself (the way out S6's own refusal prints) and is never refused, whatever CYS_SURFACE_ID says. 9fdf17ba: refused, 93.
#[test]
fn a4578_s6_b3_a_named_seat_is_never_refused_for_the_environments_number() {
    let r = Rig::new("s6q");
    let lane = r.lane.to_str().unwrap().to_string();
    let names = [("CYS_SOCKET", lane.as_str()), ("CYS_PACK_DIR", "/x/pack-dept-d1"), ("CYS_SURFACE_ID", "7"), ("CYS_SURFACE_REF", "surface:7"), ("CYS_ROLE", "master")];
    let (rc, err, marks) = r.run("cysd", 9, &names, &["set-status", "--state", "working", "--surface", "surface:9"]);
    assert_ne!(rc, 93, "an explicit --surface was refused for CYS_SURFACE_ID's number: {marks:?}\n{err}");
    assert!(marks.iter().any(|m| m == "lane status.set"), "the named seat was not changed: {marks:?} ({rc})\n{err}");
}

/// Review 1, gemini M2 (HEAD-RULING-S6-R1-GEMINI-707): the route puts the seat's lane into the environment, and `cys run` starts its child
/// with it: a pack command there would use the base's pack for the lane (row 7 by a child). So a stripped seat's `cys run` is refused like
/// row 7, and its child never starts. The child here is the same CLI (bin/cys), the base pack holds directives. 9fdf17ba: the child runs.
#[test]
fn a4578_s6_b3_a_stripped_seats_run_is_refused_and_its_child_never_starts() {
    use std::os::unix::fs::PermissionsExt;
    let r = Rig::new("s6r");
    let (pack, dept) = (r.s.home.join(".cys/pack"), r.s.home.join(".cys/pack-dept-d1")); // distinct markers: which pack the child used
    for (dir, mark) in [(&pack, "BASE_PACK_MARKER\n"), (&dept, "DEPT_PACK_MARKER\n")] {
        for f in ["directives/WORKER_DIRECTIVE.md", "directives/RSI_LEARNING_DIRECTIVE.md", "soul.md", "memory/MEMORY.md"] {
            std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            std::fs::write(dir.join(f), mark).unwrap();
        }
    }
    std::fs::write(r.s.home.join(".cys/depts.json"), json!({"depts": {"d1": {"socket": r.lane, "pack_dir": dept}}}).to_string()).unwrap();
    let cys = r.s.bin.join("cys");
    let body = "#!/bin/sh\nIFS=$(printf '\\037'); S6_ARGV=\"cys$IFS$*\"; export S6_ARGV\nexec '@' a4578_s6_tests::a4578_s6_hook_cli --exact --ignored --nocapture --test-threads=1\n";
    std::fs::write(&cys, body.replace('@', &r.s.bin.join("cys-a5").display().to_string())).unwrap();
    std::fs::set_permissions(&cys, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (rc, err, marks) = r.run("cysd", 7, &[], &["run", "--", "cys", "reinject", "--surface", "surface:7", "--timeout", "2"]);
    assert_eq!(rc, 93, "cys run was not refused (exit {rc}): its child had the lane without the pack; the daemons were asked: {marks:?}\n{}\n{err}", r.said.borrow());
    assert!(err.contains("CYS_SOCKET") && err.contains("CYS_PACK_DIR"), "{err}");
    assert!(marks.is_empty(), "something reached a daemon: {marks:?}\n{err}");
}

/// Review 1, codex M2 = F3 (HEAD-RULING-S6-R1-CODEX-707): usage-report-stdin and usage-event-stdin take their seat from CYS_SURFACE_ID too: the
/// same rule as set-status, where the target is taken. They never block an agent (status line, hook): nothing is sent, the exit stays 0.
/// 9fdf17ba: seat 7 of the other life gets the report and the event.
#[test]
fn a4578_s6_b3_usage_from_a_stale_seat_number_reaches_no_seat() {
    let r = Rig::new("s6u");
    let lane = r.lane.to_str().unwrap().to_string();
    let names = [("CYS_SOCKET", lane.as_str()), ("CYS_PACK_DIR", "/x/pack-dept-d1"), ("CYS_SURFACE_ID", "7"), ("CYS_SURFACE_REF", "surface:7"),
        ("CYS_ROLE", "master"), ("CYS_OUTSIDE_USAGE", "0")];
    let cli = format!("'{}' a4578_red_tests::a4578_a5_cli_child --exact --ignored --nocapture --test-threads=1", r.s.bin.join("cys-a5").display());
    let report = r#"{"session_id":"s-1","model":{"display_name":"M"},"workspace":{"current_dir":"/x"},"context_window":{"used_percentage":12}}"#;
    let event = r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_response":{"is_error":false},"session_id":"s-1"}"#;
    for (verb, stdin, method) in [("usage-report-stdin", report, "lane usage.report"), ("usage-event-stdin", event, "lane usage.event")] {
        let sh = format!("printf '%s' '{stdin}' | {cli}");
        let (_, err, marks) = r.run_sh("cysd", 7, &names, &[verb], &sh);
        assert!(marks.iter().any(|m| m == method), "CONTROL {verb}: its own seat got nothing: {marks:?}\n{err}");
        let (rc, err, marks) = r.run_sh("cysd", 9, &names, &[verb], &sh);
        assert!(!marks.iter().any(|m| m == method), "{verb}: seat 7 of another life got it: {marks:?} ({rc})\n{err}");
        assert_eq!(rc, 0, "{verb} blocked the agent\n{err}");
    }
}

/// PowerShell's own words: '...' (inside, '' is one '), "..." kept as written, the rest split on spaces.
fn ps_words(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut it) = (Vec::new(), String::new(), None, line.chars().peekable());
    while let Some(c) = it.next() {
        match (q, c) {
            (None, ' ') => if !cur.is_empty() { out.push(std::mem::take(&mut cur)) },
            (None, '\'' | '"') => { q = Some(c); cur.push(c) }
            (Some('\''), '\'') if it.peek() == Some(&'\'') => { it.next(); cur.push_str("''") }
            (Some(x), c) if c == x => { q = None; cur.push(c) }
            (_, c) => cur.push(c),
        }
    }
    out.extend((!cur.is_empty()).then_some(cur));
    out
}

/// Review 1, codex M4 = F5 (gemini m0 raised): on Windows each seat value goes to codex as ONE PowerShell literal ('...', nothing expanded)
/// holding a TOML literal string ('''...''', nothing escaped): a folder like O'Brien, a $ sign, spaces and backslashes arrive exactly.
/// 9fdf17ba: "...='<value>'" inside "...": the apostrophe ends the TOML string and PowerShell expands $name.
#[test]
fn a4578_s6_b3_windows_seat_values_reach_codex_exactly() {
    let values = [r"D:\seats\O'Brien\.local\state\cys-dept-d1\cys.sock", r"D:\seats\a$HOME b\.cys\pack-dept-d1", "7", "surface:7", r"worker-5\"];
    let env: Vec<(String, String)> = crate::CODEX_SEAT_TOOL_VARS[5..].iter().zip(values).map(|(n, v)| (n.to_string(), v.to_string())).collect();
    let line = crate::windows_codex_seat_names("codex --no-daemon resume --last", &env);
    let words = ps_words(&line);
    let mut seen = 0;
    for i in (0..words.len()).filter(|&i| words[i] == "-c") {
        let arg = &words[i + 1];
        assert!(arg.len() >= 2 && arg.starts_with('\'') && arg.ends_with('\''), "not one PowerShell literal: {arg}\n{line}");
        let text = arg[1..arg.len() - 1].replace("''", "'");
        let (name, toml) = text.strip_prefix("shell_environment_policy.set.").and_then(|t| t.split_once('=')).unwrap_or_else(|| panic!("{text}"));
        let got = toml.strip_prefix("'''").and_then(|t| t.strip_suffix("'''")).filter(|t| !t.contains("'''")).unwrap_or_else(|| panic!("not one TOML literal: {toml}"));
        assert_eq!(got, env.iter().find(|(n, _)| n == name).unwrap().1, "{name} does not arrive exactly\n{line}");
        seen += 1;
    }
    assert_eq!(seen, 5, "{line}");
    assert!(words.ends_with(&["--no-daemon".to_string(), "resume".into(), "--last".into()]), "{line}");
}

/// Review 2, codex F5 (head 707, S6 r3, form C): on Windows every seat value reaches codex EXACTLY or is not given at all and one line says so;
/// never a changed value, never a dropped seat start. A TOML multi-line literal ('''...''') carries a value without ''' and without a control
/// character; a " inside a native argument is dropped by powershell.exe 5.1 (round3/S6-R3-F5-NATIVE-QUOTES-708.md). Both ways: the value known
/// when the line is built, and the seat's own $env: value at run time (PowerShell checks it by the same rule). 84961c82: ''' , a control
/// character and " are given, U+2019 ends the PowerShell literal, the run-time value is given unchecked.
#[test]
fn a4578_s6_b3_a_windows_value_reaches_codex_exactly_or_not_at_all() {
    const Q: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];
    // PowerShell's verbatim string at the start of s ('...'; a quote character doubled = one): (its text, the rest of s)
    let ps_literal = |s: &str| -> Option<(String, String)> {
        let mut it = s.chars().peekable();
        if !Q.contains(&it.next()?) { return None; }
        let mut out = String::new();
        while let Some(c) = it.next() {
            if !Q.contains(&c) { out.push(c) } else if it.peek() == Some(&c) { it.next(); out.push(c) } else { return Some((out, it.collect())) }
        }
        None
    };
    // TOML 1.0 multi-line literal string: ''' body ''' where one or two more apostrophes before the closing three are the body's, a newline just
    // after the opening is dropped, and the body holds no ''' and no control character but tab and newline.
    let toml_ml_literal = |s: &str| -> Result<String, String> {
        let rest = s.strip_prefix("'''").ok_or(format!("no opening ''' in {s}"))?;
        let k = rest.chars().rev().take_while(|&c| c == '\'').count();
        if !(3..=5).contains(&k) { return Err(format!("{k} apostrophes at the end of {s}")); }
        let body = &rest[..rest.len() - 3];
        let body = body.strip_prefix('\n').unwrap_or(body);
        if body.contains("'''") { return Err(format!("''' inside {s}")); }
        match body.chars().find(|&c| c.is_control() && c != '\t' && c != '\n') { Some(c) => Err(format!("control {c:?} in {s}")), None => Ok(body.into()) }
    };
    let one = |v: &str| crate::windows_codex_seat_names("codex resume --last", &[("CYS_PACK_DIR".to_string(), v.to_string())]);
    let refused = ["D:\\O'''Brien", "D:\\a\nb", "D:\\a\tb", "\nD:\\a", "D:\\a\"b"];
    let exact = ["D:\\O'Brien", "D:\\a$HOME", "D:\\a b", "D:\\a\\b", "D:\\a b\\", "D:\\O\u{2019}Brien", "D:\\it'", "D:\\it''", "'D:\\a"];
    let notice = |n: &str| format!("Write-Host 'cys: {n} is not given to codex: its value holds three apostrophes in a row, a control character or a double quote");
    let mut wrong = Vec::new();
    for v in exact {
        let line = one(v);
        let got = line.find(" -c '").and_then(|i| ps_literal(&line[i + 4..])).ok_or("no -c '...' in the line".to_string()).and_then(|(arg, _)| {
            if arg.contains('"') { return Err(format!("a \" in the native argument: {arg}")); }
            toml_ml_literal(arg.strip_prefix("shell_environment_policy.set.CYS_PACK_DIR=").ok_or(format!("not CYS_PACK_DIR: {arg}"))?)
        });
        match got { Ok(g) if g == v => {} Ok(g) => wrong.push(format!("{v:?} arrives as {g:?}")), Err(e) => wrong.push(format!("{v:?}: {e}")) }
        if !line.ends_with(" resume --last") { wrong.push(format!("{v:?}: the seat start is not whole: {line}")); }
    }
    for v in refused {
        let line = one(v);
        if line.contains("set.CYS_PACK_DIR=") { wrong.push(format!("{v:?} is given to codex: {line:?}")); }
        if !line.contains(&notice("CYS_PACK_DIR")) { wrong.push(format!("{v:?}: no line says it is not given")); }
        if !line.ends_with(" resume --last") { wrong.push(format!("{v:?}: the seat start is not whole: {line:?}")); }
    }
    // the run time: $(if ($env:N -match '<rule>') { <the line> } else { '-c'; "...set.N='''$env:N'''" }); the rule must refuse what the literal cannot carry
    let line = crate::windows_codex_seat_names("codex resume --last", &[]);
    for n in &crate::CODEX_SEAT_TOOL_VARS[5..] {
        let Some(at) = line.find(&format!("$(if ($env:{n} -match ")) else { wrong.push(format!("{n}: the run-time value is given unchecked")); continue };
        let Some((rule, rest)) = ps_literal(&line[at + format!("$(if ($env:{n} -match ").len()..]) else { wrong.push(format!("{n}: no rule")); continue };
        let Ok(re) = regex::Regex::new(&rule) else { wrong.push(format!("{n}: the rule is no regex: {rule}")); continue };
        for v in refused.iter().filter(|v| !re.is_match(v)) { wrong.push(format!("{n}: the run-time rule lets {v:?} through")); }
        for v in exact.iter().filter(|v| re.is_match(v)) { wrong.push(format!("{n}: the run-time rule refuses {v:?}")); }
        let tail = format!(") {{ {}, which cannot reach codex exactly' }} else {{ '-c'; \"shell_environment_policy.set.{n}='''$env:{n}'''\" }})", notice(n));
        if !rest.starts_with(&tail) { wrong.push(format!("{n}: the branches are not {tail:?}: {rest:?}")); }
    }
    if !line.ends_with(" resume --last") { wrong.push(format!("the run-time line's seat start is not whole: {line}")); }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review 2 F5 on macOS and Linux (head 707, S6 r3: the amended rule binds every system): the seat shell checks each of the ten values
/// before the line's first assignment (a `case` cannot follow one) and gives codex only a value the TOML literal carries exactly; for any
/// other one line says so. 340f2292: each value is expanded into codex's -c unchecked, and no line says anything.
#[cfg(unix)]
#[test]
fn a4578_s6_b3_a_unix_line_checks_each_value_before_its_first_assignment() {
    let (line, _) = crate::render_launch("codex --no-daemon resume --last", &[("K".to_string(), "v".to_string())]);
    let mut wrong: Vec<String> = crate::CODEX_SEAT_TOOL_VARS.iter().filter(|n| line.contains(&format!("${{{n}:+"))).map(|n| format!("{n}: the run-time value is given unchecked")).collect();
    wrong.extend(crate::CODEX_SEAT_TOOL_VARS.iter().filter(|n| !line.contains(&format!("shell_environment_policy.set.{n}="))).map(|n| format!("{n}: not in the line")));
    if !line.contains("is not given to codex: its value holds three apostrophes in a row, a newline at its start or a control character other than tab and newline, which cannot reach codex exactly") {
        wrong.push("no line says a value is not given".to_string());
    }
    if line.find("case ").map_or(true, |c| Some(c) > line.find("K=\"v\" ")) {
        wrong.push(format!("no check before the line's first assignment: {line}"));
    }
    if !line.ends_with(" --no-daemon resume --last") { wrong.push(format!("the seat start is not whole: {line}")); }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same, run: /bin/sh, zsh and bash, in the C and a UTF-8 locale, expand the built line (after an assignment K="v", as a seat line has its
/// env) with the seat's CYS_PACK_DIR, and a stand-in codex writes its arguments. Head 707: refuse ONLY what the form cannot carry exactly. A TOML
/// 1.0 decoder gives back every exact value below from '''<value>''' and fails or changes every refused one (round3/class-probe, tomllib):
/// ''' ends the literal, a newline just after the opening is dropped, CR, the other C0 bytes and DEL are refused (CRLF becomes LF). The exact
/// ones reach codex as exactly ...'''<value>'''; the refused ones give no -c and one line, and codex still starts. 340f2292: they are given.
#[cfg(unix)]
#[test]
fn a4578_s6_b3_a_unix_shell_gives_codex_the_exact_value_or_none() {
    use std::os::unix::fs::PermissionsExt;
    let td = std::env::temp_dir().join(format!("a4578-s6-r3-shell-{}", std::process::id()));
    let bin = td.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex"), "#!/bin/sh\nprintf '%s\\0' \"$@\" > \"$ARGV_LOG\"\n").unwrap();
    std::fs::set_permissions(bin.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let (line, _) = crate::render_launch("codex --no-daemon resume --last", &[("K".to_string(), "v".to_string())]);
    let exact = ["/x/O'Brien", "/x/a$HOME", "/x/a b", "/x/a\\b", "/x/a b\\", "/x/O\u{2019}Brien", "/x/it'", "/x/it''", "'/x/a", "/x/a\"b",
        "/x/a\tb", "\t/x/a", "/x/a\nb", "/x/a\n", "/x/a\u{85}b"];
    let refused = ["/x/O'''Brien", "/x/it'''", "\n/x/a", "/x/a\rb", "/x/a\r\nb", "/x/a\u{1}b", "/x/a\u{1b}b", "/x/a\u{7f}b"];
    let tail = ["--no-daemon", "resume", "--last"].map(String::from);
    let log = td.join("argv");
    let mut wrong = Vec::new();
    for loc in ["C", "en_US.UTF-8"] {
        for shell in ["/bin/sh", "/bin/zsh", "/bin/bash"].into_iter().filter(|s| Path::new(s).exists()) {
            for v in exact.iter().chain(&refused) {
                let _ = std::fs::remove_file(&log);
                let mut c = Command::new(shell);
                if shell.ends_with("zsh") {
                    c.arg("-f");
                }
                let out = c.arg("-c").arg(&line).env_clear().env("PATH", format!("{}:/usr/bin:/bin", bin.display())).env("HOME", &td)
                    .env("LANG", loc).env("LC_ALL", loc).env("ARGV_LOG", &log).env("CYS_PACK_DIR", v).output().unwrap();
                let Ok(raw) = std::fs::read(&log) else {
                    wrong.push(format!("{shell} {loc} {v:?}: codex did not start: {}", String::from_utf8_lossy(&out.stderr)));
                    continue;
                };
                let argv: Vec<String> = String::from_utf8_lossy(&raw).split_terminator('\0').map(String::from).collect();
                let mut want: Vec<String> = if refused.contains(v) { vec![] } else { vec!["-c".into(), format!("shell_environment_policy.set.CYS_PACK_DIR='''{v}'''")] };
                want.extend(tail.iter().cloned());
                if argv != want { wrong.push(format!("{shell} {loc} {v:?}: codex gets {argv:?}")); }
                let said = String::from_utf8_lossy(&out.stdout).matches("cys: CYS_PACK_DIR is not given to codex").count();
                if said != usize::from(refused.contains(v)) { wrong.push(format!("{shell} {loc} {v:?}: {said} lines say it is not given")); }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&td);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Row 3 (M5). The codex launch line gives the tool child the five names of its seat and never the token or the account folder.
#[test]
fn a4578_s6_b3_the_codex_line_carries_the_seats_lane_and_no_credential() {
    let (line, _) = crate::render_launch("codex --search", &[]);
    let missing: Vec<&str> = ["CYS_SOCKET", "CYS_PACK_DIR", "CYS_SURFACE_ID", "CYS_SURFACE_REF", "CYS_ROLE"].into_iter().filter(|n| !line.contains(&format!("policy.set.{n}="))).collect();
    assert!(missing.is_empty(), "not in the codex line: {missing:?}");
    assert!(!line.contains("CYS_SEAT_TOKEN") && !line.contains("CYS_ACCOUNT_DIR"), "{line}");
}

/// Row 6. Every command has a class (changes | reads | local) in ONE table without a catch-all arm: a new command does not compile without one.
#[test]
fn a4578_s6_b3_every_command_has_a_class() {
    let src = include_str!("../cys.rs");
    let i = src.find("\nfn command_class(").expect("no class table: fn command_class");
    let body = &src[i..i + src[i..].find("\n}\n").unwrap()];
    assert!(!body.lines().any(|l| l.trim_start().starts_with("_ =>")), "a catch-all arm:\n{body}");
}

/// Rows 8 and 9, controls, GREEN before and after: a person's Terminal (a tty, no cysd above it) reaches the base, without a line.
#[test]
fn a4578_s6_b3_control_a_terminal_reaches_the_base() {
    let r = Rig::new("s6c");
    let tty = format!("/usr/bin/script -q /dev/null '{}' a4578_red_tests::a4578_a5_cli_child --exact --ignored --nocapture --test-threads=1", r.s.bin.join("cys-a5").display());
    let (_, _, marks) = r.run_sh("job", 0, &[], &FEED, &tty);
    let said = r.said.borrow().clone();
    assert!(marks.contains(&"base feed.push".into()) && !said.contains("CYS_SOCKET"), "{marks:?}\n{said}");
}

/// The CLI for the hook scripts: argv from S6_ARGV, its parts joined with 0x1f (the wrapper `bin/cys` writes it).
#[test]
#[ignore = "the CLI behind bin/cys in the hook row; a no-op unless the wrapper starts it"]
fn a4578_s6_hook_cli() {
    let Ok(argv) = std::env::var("S6_ARGV") else { return };
    let argv: Vec<&str> = argv.split('\u{1f}').collect();
    std::env::set_var(A5_CHILD_ARGS, serde_json::to_string(&argv).unwrap());
    let e = std::os::unix::process::CommandExt::exec(Command::new(std::env::current_exe().unwrap())
        .args(["a4578_red_tests::a4578_a5_cli_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"]));
    panic!("{e}");
}

/// What the whole hook scripts answered before the S6 fix (recorded by the RED run; "{}" = not recorded yet).
const HOOKS_BEFORE: &str = include_str!("a4578_s6_hooks_before.json");

/// M1, second half. The hook scripts themselves, whole, in a person's own Codex outside cys (below "codex", no CYS_* name, a copy of
/// the pack in the scratch HOME): exit code, stdout, stderr and what reached the base are as recorded before the fix. Each runs twice; two
/// runs that differ would make the record worthless. The prompt is a plain one: a master's declaration would start a real boot.
#[test]
#[ignore = "runs our real hook scripts with /usr/bin in PATH: only in the build slot's sandbox (--include-ignored), never from a seat"]
fn a4578_s6_b3_the_hook_scripts_outside_cys_answer_as_recorded() {
    use std::os::unix::fs::PermissionsExt;
    let r = Rig::new("s6w");
    let pack = r.s.home.join(".cys/pack");
    let cp = Command::new("/bin/cp").args(["-Rc", concat!(env!("CARGO_MANIFEST_DIR"), "/cysjavis-pack")]).arg(&pack).status().unwrap();
    assert!(cp.success(), "CONTROL: the copy of the pack");
    let cys = r.s.bin.join("cys");
    let body = "#!/bin/sh\n# the CLI with the test program's own lines taken out\nIFS=$(printf '\\037'); S6_ARGV=\"cys$IFS$*\"; export S6_ARGV\n\
        o=$('@' a4578_s6_tests::a4578_s6_hook_cli --exact --ignored --nocapture --test-threads=1); rc=$?\n\
        printf '%s\\n' \"$o\" | /usr/bin/sed -e '/^running 1 test$/d' -e 's/^test a4578_[^ ]* \\.\\.\\. //' | /usr/bin/sed -e '/./,$!d'\nexit $rc\n";
    std::fs::write(&cys, body.replace('@', &r.s.bin.join("cys-a5").display().to_string())).unwrap();
    std::fs::set_permissions(&cys, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", r.s.bin.display()); // the fakes first; the scripts need sed, python3 and so on
    let root = r.s.root.display().to_string();
    let plain = |t: &str| {
        let t = t.replace(&format!("/private{root}"), "ROOT").replace(&root, "ROOT");
        let mut out = String::new();
        for c in t.chars() { // numbers (pids, times, ages) are not part of the answer
            if c.is_ascii_digit() { if !out.ends_with('#') { out.push('#') } } else { out.push(c) }
        }
        out
    };
    let start = r#"{"hook_event_name":"SessionStart","source":"startup","session_id":"s-1","transcript_path":"/x/t.jsonl","cwd":"/x"}"#;
    let prompt = r#"{"hook_event_name":"UserPromptSubmit","prompt":"hello","session_id":"s-1","transcript_path":"/x/t.jsonl","cwd":"/x"}"#;
    let status = r#"{"session_id":"s-1","model":{"display_name":"M"},"workspace":{"current_dir":"/x"},"context_window":{"used_percentage":12}}"#;
    let mut now = serde_json::Map::new();
    for (script, stdin) in [("session-start.sh", start), ("role-bootstrap.sh", prompt), ("cys-hook.sh", start), ("cys-statusline.sh", status), ("cys-agy-statusline.sh", status)] {
        let once = || {
            let sh = format!("printf '%s' '{stdin}' | /bin/bash '{}'", pack.join("hooks").join(script).display());
            let (rc, err, mut marks) = r.run_sh("codex", 0, &[("PATH", path.as_str())], &[], &sh);
            marks.sort();
            json!({"rc": rc, "out": plain(&r.said.borrow()), "err": plain(&err), "reached": marks})
        };
        let (a, b) = (once(), once());
        assert_eq!(a, b, "{script}: two runs of the same commit differ, the record would be worthless");
        now.insert(script.into(), a);
    }
    let before: Value = serde_json::from_str(HOOKS_BEFORE).unwrap();
    println!("HOOKS {}", Value::Object(now.clone()));
    assert!(before != json!({}), "not recorded yet");
    for (script, was) in before.as_object().unwrap() {
        assert_eq!(&now[script], was, "{script} answers differently outside cys");
    }
}
