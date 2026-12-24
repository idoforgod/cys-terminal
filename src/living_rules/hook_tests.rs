//! R3: the real start hooks, run with a stand-in for `cys`. What a seat gets, what it must not get twice, and that no hook fails.
use crate::{ChildLifetime, SpawnPolicy};
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PACK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/cysjavis-pack");
/// `STUB` says how the program answers: given = the parts come from the hooks, off = no rules switched on, old = a program
/// from before the command.
const STAND_IN: &str = r#"#!/bin/sh
echo "$*" >> "$STUB_DIR/calls"
[ "$1" != rules ] || [ "$STUB" != old ] || exit 2
case "$1 $2" in
  "rules begin") case "$*" in *--none*) ;; *) [ "$STUB" != given ] || echo given ;; esac ;;
  "rules part") if [ "$3" = 0 ]; then [ "$STUB" != given ] || echo given; else cat > "$STUB_DIR/in-$3"; echo "PART $3"; fi ;;
  "rules look") cat > "$STUB_DIR/in-look"; echo '{"answer":1}' ;;
  "repair rules") echo "ROLE BLOCK" ;;
  *) exit 1 ;;
esac
"#;
const START: &str = r#"{"session_id":"s-1","transcript_path":"/x/s-1.jsonl","hook_event_name":"SessionStart","source":"startup","cwd":"/"}"#;
const ALL: [&str; 3] = ["given", "off", "old"];

/// The python and the jq this run itself finds first, for the hooks: in a fenced job the system's own python does not start, and an
/// older Mac has its jq in another folder.
fn tools(bin: &Path) {
    for tool in ["python3", "jq"] {
        let own = std::env::var("PATH").unwrap_or_default().split(':').map(|d| Path::new(d).join(tool)).find(|p| p.is_file());
        if let Some(p) = own {
            std::os::unix::fs::symlink(p, bin.join(tool)).unwrap();
        }
    }
}
struct Seat {
    dir: PathBuf,
    pack: PathBuf,
}
fn seat(name: &str) -> Seat {
    // the folder's own name, not a link to it: a hook compares its real path with the registered line
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("hook-{name}-{}", std::process::id()));
    let pack = dir.join("pack");
    for sub in ["hooks", "directives"] {
        std::fs::create_dir_all(pack.join(sub)).unwrap();
        for e in std::fs::read_dir(Path::new(PACK).join(sub)).unwrap().flatten().filter(|e| e.path().is_file()) {
            std::fs::copy(e.path(), pack.join(sub).join(e.file_name())).unwrap();
        }
    }
    for sub in ["bin", "home", "login", "pack/memory"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::copy(Path::new(PACK).join("soul.md"), pack.join("soul.md")).unwrap();
    let memory: String = (0..400).map(|i| format!("- [note {i:03}](n{i:03}.md) - what was learned there\n")).collect();
    std::fs::write(pack.join("memory/MEMORY.md"), memory).unwrap();
    std::fs::create_dir_all(pack.join("bin")).unwrap();
    for tool in ["javis_bootstrap.py", "_owned_process.py"] {
        std::fs::copy(Path::new(PACK).join("bin").join(tool), pack.join("bin").join(tool)).unwrap();
    }
    tools(&dir.join("bin"));
    std::fs::write(dir.join("bin/cys"), STAND_IN).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("bin/cys"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Seat { dir, pack }
}
impl Seat {
    /// the hook's own output; it may never end with another code than 0
    fn run(&self, hook: &str, role: &str, stub: &str, input: &str) -> String {
        std::fs::write(self.dir.join("calls"), "").unwrap();
        let path = format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", self.dir.join("bin").display());
        let mut c = Command::new("sh");
        c.spawn_policy(ChildLifetime::Attached);
        c.arg(self.pack.join("hooks").join(hook)).env_clear().env("PATH", path).env("HOME", self.dir.join("home"));
        c.env("CYS_PACK_DIR", &self.pack).env("CYS_LOCAL_DIR", self.dir.join("local")).env("CYS_STATE_DIR", self.dir.join("state"));
        c.env("CYS_ROLE", role).env("CYS_SURFACE_ID", "7").env("STUB", stub).env("STUB_DIR", &self.dir).env("LC_ALL", "en_US.UTF-8");
        let mut child = c.current_dir(&self.dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        // a hook that reads nothing has closed its end: that is its right
        let _ = child.stdin.take().unwrap().write_all(format!("{input}\n").as_bytes());
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{hook} {role} {stub}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
    /// the same below a process that `ps` shows as Claude, started with `words` in this seat's login folder; `hook` may be another pack's
    fn under_claude(&self, hook: &Path, words: &[&str], role: &str, input: &str) -> String {
        self.below(hook, words, false, role, input)
    }
    /// `helper`: a second program without any option stands between that Claude and the hook, as when a seat starts a helper of its own
    fn below(&self, hook: &Path, words: &[&str], helper: bool, role: &str, input: &str) -> String {
        // awk is the program and gets Claude's name and words as its own; ` --` ends them, what awk needs for itself comes behind it
        let call = format!("claude {} --", words.join(" "));
        // a fenced job cannot start the system's `ps`: there its answers for the program next to the hook are written down for it
        if !Command::new("/bin/ps").spawn_policy(ChildLifetime::Attached).args(["-o", "ppid=", "-p", "1"]).output().is_ok_and(|o| o.status.success()) {
            let ps = self.dir.join("bin/ps");
            let next = if helper { "claude --" } else { call.as_str() };
            let answers = format!("*comm=*) echo claude ;;\n*args=*) cat <<'LINE'\n{next}\nLINE\n;;\n*) echo 1 ;;");
            std::fs::write(&ps, format!("#!/bin/sh\ncase \"$*\" in\n{answers}\nesac\n")).unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(&ps, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        let mut c = Command::new("awk");
        c.spawn_policy(ChildLifetime::Attached);
        c.arg0(&call).arg(r#"BEGIN { exit system(ENVIRON["BELOW"]) }"#).env_clear().env("HOOK", format!("sh {}", hook.display()));
        c.env("BELOW", if helper { r#"awk 'BEGIN { exit system(ENVIRON["HOOK"]) }'"# } else { "$HOOK" });
        c.env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", self.dir.join("bin").display())).env("HOME", self.dir.join("home"));
        c.env("CYS_PACK_DIR", &self.pack).env("CLAUDE_CONFIG_DIR", self.dir.join("login")).env("CYS_ROLE", role).env("CYS_SURFACE_ID", "7");
        c.env("STUB", "off").env("STUB_DIR", &self.dir).env("LC_ALL", "en_US.UTF-8").current_dir(&self.dir);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().unwrap();
        assert!(matches!(out.status.code(), Some(0 | 2)), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
    /// the office's hook run in this lane, started without a start line, with the hook's path in a --settings text and in a
    /// --settings file: whether this lane's copy (which only says that it ran) ran each time
    fn hands_over(&self, office: &Seat, hook: &str) -> [bool; 3] {
        let copy = self.pack.join("hooks").join(hook);
        std::fs::write(&copy, format!("echo LANE-RAN {hook}\n")).unwrap();
        let note = serde_json::json!({"note": copy}).to_string();
        let file = self.dir.join(format!("note-{hook}.json"));
        std::fs::write(&file, &note).unwrap();
        let stop = r#"{"hook_event_name":"Stop","stop_hook_active":false}"#;
        [vec![], vec!["--settings", note.as_str()], vec!["--settings", file.to_str().unwrap()]]
            .map(|words| self.under_claude(&office.pack.join("hooks").join(hook), &words, "worker", stop).contains(&format!("LANE-RAN {hook}")))
    }
    /// Claude, started with `words`, runs the office's first rule hook in this lane: whether the lane's copy ran for it (= the seat
    /// has its rules from here), or the office's hook stepped aside because the lane's own one runs as well
    fn asks(&self, office: &Seat, words: &[&str], helper: bool) -> bool {
        std::fs::write(self.pack.join("hooks/rules-1.sh"), "echo LANE-RAN\n").unwrap();
        self.below(&office.pack.join("hooks/rules-1.sh"), words, helper, "worker", START).contains("LANE-RAN")
    }
    fn calls(&self, what: &str) -> Vec<String> {
        let all = std::fs::read_to_string(self.dir.join("calls")).unwrap();
        all.lines().filter(|l| l.starts_with(what)).map(String::from).collect()
    }
    /// a line from the middle of one of the pack's files, long enough to be nowhere else
    fn line(&self, rel: &str) -> String {
        let text = std::fs::read_to_string(self.pack.join(rel)).unwrap();
        let long: Vec<&str> = text.lines().filter(|l| l.chars().count() > 60).collect();
        long[long.len() / 2].to_string()
    }
}

/// The parts come from their own hooks: the start hook prints no rule text, and what it prints fits into one hook's output.
#[test]
fn h1_the_start_hook_prints_no_rules_when_the_parts_come() {
    let s = seat("h1");
    std::fs::create_dir_all(s.dir.join("local/directives")).unwrap();
    for (role, file) in [("worker", "WORKER"), ("master", "MASTER"), ("cso", "CSO"), ("reviewer-gemini", "REVIEWER")] {
        std::fs::write(s.dir.join(format!("local/directives/{file}_DIRECTIVE.local.md")), "- my own wish\n").unwrap();
        let out = s.run("session-start.sh", role, "given", START);
        assert!(out.contains(&format!("CYS_ROLE={role}")) && out.contains("[note 000]"), "{role}: {out}");
        for no in [s.line(&format!("directives/{file}_DIRECTIVE.md")).as_str(), &s.line("soul.md"), "ROLE BLOCK", "my own wish"] {
            assert!(!out.contains(no), "{role}: printed a second time: {no}");
        }
        assert!(out.chars().count() < 10_000, "{role}: {} characters", out.chars().count());
        assert!(role != "master" || out.contains("javis_bootstrap.py"), "the way to the team's start is gone");
        let want = format!("rules begin --role {role} --transcript /x/s-1.jsonl --source startup");
        assert_eq!(s.calls("rules begin"), [want], "{role}");
    }
}

/// Guard: without switched on rules, and with an older program, the start hook does what it did.
#[test]
fn h2_without_living_rules_the_start_is_the_old_one() {
    let s = seat("h2");
    for stub in ["off", "old"] {
        let out = s.run("session-start.sh", "worker", stub, START);
        for yes in [s.line("directives/WORKER_DIRECTIVE.md").as_str(), &s.line("soul.md"), "ROLE BLOCK", "[note 150]"] {
            assert!(out.contains(yes), "{stub}: missing {yes}");
        }
    }
}

/// Every way out without rules says so, else the hooks with the parts wait for nothing.
#[test]
fn h3_a_start_without_rules_says_so() {
    let s = seat("h3");
    for role in ["", "scan-bot"] {
        s.run("session-start.sh", role, "given", START);
        assert_eq!(s.calls("rules begin"), ["rules begin --none --transcript /x/s-1.jsonl --source startup"], "role '{role}'");
    }
    std::fs::write(s.pack.join("directives/WORKER_DIRECTIVE.md"), "").unwrap();
    s.run("session-start.sh", "worker", "off", START);
    assert_eq!(s.calls("rules begin").len(), 1, "the program has said it itself");
}

/// A damaged rule file does not matter when the program gives the last good set.
#[test]
fn h4_a_damaged_file_is_no_start_without_rules() {
    let s = seat("h4");
    std::fs::write(s.pack.join("directives/WORKER_DIRECTIVE.md"), "").unwrap();
    let out = s.run("session-start.sh", "worker", "given", START);
    assert!(out.contains("CYS_ROLE=worker") && !out.contains("지침 없이 시작됐다"), "{out}");
}

/// Four hooks, four parts. Each hands its input on and prints what the program says, and nothing with an older program.
#[test]
fn h5_each_part_hook_brings_its_part() {
    let s = seat("h5");
    for n in 1..=4 {
        let hook = format!("rules-{n}.sh");
        assert_eq!(s.run(&hook, "worker", "given", START), format!("PART {n}\n"));
        assert_eq!(std::fs::read_to_string(s.dir.join(format!("in-{n}"))).unwrap().trim_end(), START);
        assert_eq!(s.calls("rules"), [format!("rules part {n}")]);
        assert_eq!(s.run(&hook, "worker", "old", START), "");
    }
}

/// The check hands the event on, prints the answer as it is, and is silent with an older program.
#[test]
fn h6_the_check_hook_hands_on_and_never_fails() {
    let s = seat("h6");
    for event in ["PreToolUse", "UserPromptSubmit", "Stop"] {
        let input = format!(r#"{{"session_id":"s-1","transcript_path":"/x/s-1.jsonl","hook_event_name":"{event}"}}"#);
        assert_eq!(s.run("rules-look.sh", "worker", "given", &input), "{\"answer\":1}\n");
        assert_eq!(std::fs::read_to_string(s.dir.join("in-look")).unwrap().trim_end(), input);
        assert_eq!(s.run("rules-look.sh", "worker", "old", &input), "");
    }
}

/// The owner's core rules are in the parts: the context hook prints them only when the parts do not come.
#[test]
fn h7_the_core_rules_come_once() {
    let s = seat("h7");
    let core = s.line("directives/ABSOLUTE_RULES.md");
    let word = core.trim_start_matches(|c: char| !c.is_alphabetic()).split(['"', '\\', '`']).next().unwrap().to_string();
    assert!(word.chars().count() > 20, "a poor line for this test: {core}");
    for stub in ALL {
        let out = s.run("inject-context.sh", "worker", stub, START);
        assert_eq!(out.contains(&word), stub != "given", "{stub}: {out}");
    }
}

/// Both lists of our hooks name the five files, and the files are there.
#[test]
fn h8_both_lists_name_the_new_hooks() {
    let rust = include_str!("../pack.rs");
    let check = std::fs::read_to_string(Path::new(PACK).join("bin/javis_preflight.py")).unwrap();
    let mut rows: Vec<(String, String)> = (1..=4).map(|n| ("SessionStart".into(), format!("rules-{n}.sh"))).collect();
    rows.extend(["PreToolUse", "UserPromptSubmit", "Stop"].map(|e| (e.into(), "rules-look.sh".into())));
    for (event, file) in &rows {
        assert!(rust.contains(&format!("(\"{event}\", \"{file}\"),")), "pack.rs: {event} {file}");
        assert!(check.contains(&format!("(\"{file}\", \"{event}\"): ")), "javis_preflight.py: no time limit for {event} {file}");
        assert!(check.contains(&format!("    (\"{file}\", [(\"{event}\"")) || file == "rules-look.sh", "javis_preflight.py: {file}");
        assert!(Path::new(PACK).join("hooks").join(file).is_file(), "{file}");
    }
    assert!(check.contains(r#"("rules-look.sh", [("PreToolUse", None), ("UserPromptSubmit", None), ("Stop", None)]),"#));
}

/// A seat that moved to another login: its folder names the head office's hooks, the settings file in its start line names the
/// department's own. Claude runs both. Every start text comes once (before, it came twice).
#[test]
fn h9_a_moved_seat_gets_every_start_text_once() {
    let (office, own) = (seat("h9-office"), seat("h9-own"));
    let line = |s: &Seat, hook: &str| format!("sh {}", s.pack.join("hooks").join(hook).display());
    let rows = |of: &[&Seat]| {
        let all: Vec<_> = of.iter().map(|s| serde_json::json!({"hooks": [{"type": "command", "command": line(s, "session-start.sh")}]})).collect();
        serde_json::json!({"hooks": {"SessionStart": all}}).to_string()
    };
    std::fs::write(own.dir.join("login/settings.json"), rows(&[&office])).unwrap();
    let file = own.dir.join("own settings.json");
    let mark = own.line("directives/WORKER_DIRECTIVE.md");
    // how often the text comes when Claude, started with `words`, runs the hooks of `packs`
    let times = |words: &[&str], packs: &[&Seat]| -> usize {
        let text = |s: &&Seat| own.under_claude(&s.pack.join("hooks/session-start.sh"), words, "worker", "");
        packs.iter().map(|s| text(s).matches(&mark).count()).sum()
    };
    std::fs::write(&file, rows(&[&own])).unwrap();
    let f = file.to_str().unwrap();
    assert_eq!(times(&["--settings", f, "--model", "x"], &[&office, &own]), 1, "both hooks run");
    let whole = ["--model", "x", "--dangerously-skip-permissions", "--setting-sources", "project", "--settings", f, "--mcp-config", "/m.json"];
    assert_eq!(times(&whole, &[&office, &own]), 1, "with everything that a seat's start line has before the file");
    // two spellings that nothing of ours writes are not read: the text comes twice, as in every release before
    assert_eq!(times(&[&format!("--settings={f}")], &[&office, &own]), 2, "the other spelling");
    assert_eq!(times(&["--settings", &rows(&[&own])], &[&office, &own]), 2, "the rows themselves in the line");
    // guard: only the head office's hook runs - it must still bring the department's text
    assert_eq!(times(&["--model", "x"], &[&office]), 1, "no settings in the line");
    std::fs::write(&file, rows(&[&office])).unwrap();
    assert_eq!(times(&["--settings", f], &[&office]), 1, "the file names only the head office's hook");
    assert_eq!(times(&["--settings", "/no/such/file.json"], &[&office]), 1, "no such file");
}

/// A guard never steps aside because of the start line: a path that is only named there registers nothing, and then nobody would
/// check. Running twice does a guard no harm.
#[test]
fn h10_no_start_line_moves_a_guard_aside() {
    let (office, own) = (seat("h10-office"), seat("h10-own"));
    std::fs::write(own.dir.join("login/settings.json"), "{}").unwrap();
    let push = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git push origin main"}}"#;
    let agent = r#"{"hook_event_name":"PreToolUse","tool_name":"Agent","tool_input":{"prompt":"x","description":"x"}}"#;
    for (hook, role, input) in [("guard.sh", "worker", push), ("role-capability-gate.sh", "cso", agent)] {
        let note = serde_json::json!({"note": own.pack.join("hooks").join(hook)}).to_string();
        let file = own.dir.join("note.json");
        std::fs::write(&file, &note).unwrap();
        for words in [vec![], vec!["--settings", &note], vec!["--settings", file.to_str().unwrap()]] {
            let said = own.under_claude(&office.pack.join("hooks").join(hook), &words, role, input);
            assert!(said.contains(r#""deny""#), "{hook} let it pass, started with {words:?}: {said}");
        }
    }
    // the other hooks that can refuse (grill-stop.sh blocks the end of a turn, rules-look.sh can answer deny) hand over to the
    // lane's own copy however the start line reads; here that copy only says it ran
    for hook in ["grill-stop.sh", "rules-look.sh"] {
        assert_eq!(own.hands_over(&office, hook), [true, true, true], "{hook} stepped aside on the word of a start line");
    }
}

#[test]
fn h11_only_a_hook_that_brings_text_steps_aside() {
    let (office, own) = (seat("h11-office"), seat("h11-own"));
    std::fs::write(own.dir.join("login/settings.json"), "{}").unwrap();
    // a hook a later release adds, not on the short list: never moved aside
    std::fs::write(office.pack.join("hooks/later-hook.sh"), ". \"$(dirname \"$0\")/_lib.sh\"\ncys_lane_redirect \"$@\"\necho OFFICE\n").unwrap();
    assert_eq!(own.hands_over(&office, "later-hook.sh"), [true, true, true], "a hook not on the list stepped aside");
    // nor does one on the list when the start line, or its file, only names the path: that registers nothing
    assert_eq!(own.hands_over(&office, "rules-1.sh"), [true, true, true], "a path that is only named");
}

/// The settings of a start: (event, matcher or "" for none, command) each.
fn settings(rows: &[(&str, &str, &str)]) -> String {
    let mut hooks = serde_json::Map::new();
    for (event, matcher, command) in rows {
        let mut row = serde_json::json!({"hooks": [{"type": "command", "command": command}]});
        if !matcher.is_empty() {
            row["matcher"] = (*matcher).into();
        }
        hooks.entry(*event).or_insert_with(|| serde_json::json!([])).as_array_mut().unwrap().push(row);
    }
    serde_json::json!({"hooks": hooks}).to_string()
}
/// A moved seat: its login names the office's first rule hook, `lane.json` in its folder the lane's own. Back: the two seats, the lines.
fn moved(name: &str) -> (Seat, Seat, [String; 2], String) {
    let (office, own) = (seat(&format!("{name}-office")), seat(&format!("{name}-own")));
    let line = |s: &Seat| format!("sh {}", s.pack.join("hooks/rules-1.sh").display());
    let lines = [line(&office), line(&own)];
    std::fs::write(own.dir.join("login/settings.json"), settings(&[("SessionStart", "", &lines[0])])).unwrap();
    let file = own.dir.join("lane.json");
    std::fs::write(&file, settings(&[("SessionStart", "", &lines[1])])).unwrap();
    let file = file.to_str().unwrap().to_string();
    assert!(!own.asks(&office, &["--settings", &file, "--model", "m"], false), "control: this seat runs its own hook, the office's steps aside");
    (office, own, lines, file)
}

/// A seat starts a helper of its own, without the settings file: the helper runs the office's hook alone. The file of the seat above it
/// is not the helper's, so that hook must hand over - else the helper starts without any rules.
#[test]
fn h12_a_helper_below_a_moved_seat_keeps_its_rules() {
    let (office, own, _, file) = moved("h12");
    assert!(own.asks(&office, &["--settings", &file, "--model", "m"], true), "the helper got no rules: the hook read the start line of the seat above");
}

/// `ps` gives the start line as one text, so a prompt can look like an option.
#[test]
fn h13_words_of_a_prompt_are_no_option() {
    let (office, own, _, file) = moved("h13");
    let prompt = format!("Explain --settings {file}");
    let prompt = prompt.as_str();
    for words in [vec!["-p", prompt], vec![prompt, "--model", "m"], vec!["--model", "m", prompt], vec!["--dangerously-skip-permissions", prompt],
                  vec!["--append-system-prompt", prompt, "--model", "m"]] {
        assert!(own.asks(&office, &words, false), "no rules: a prompt was taken for the option, started with {words:?}");
    }
}

/// The file must be the one that Claude reads: not a shorter name inside a longer one, not the first of two, not one that is looked up
/// from another folder.
#[test]
fn h14_another_file_than_claudes_is_no_answer() {
    let (office, own, _, file) = moved("h14");
    let other = |name: &str| {
        let p = own.dir.join(name);
        std::fs::write(&p, "{}").unwrap();
        p.to_str().unwrap().to_string()
    };
    let (long, twice, empty) = (other("lane.json --old.json"), other("lane.json.json"), other("empty.json"));
    let equal = format!("--settings={empty}");
    for words in [vec!["--settings", long.as_str(), "--model", "m"], vec!["--settings", &twice, "--model", "m"], vec!["--settings", &file, "--settings", &empty],
                  vec!["--settings", &file, "--model", "m", &equal], vec!["--settings", "lane.json", "--model", "m"]] {
        assert!(own.asks(&office, &words, false), "no rules: a file was read that Claude does not use, started with {words:?}");
    }
}

/// The lane's hook must run whenever the office's does: at the same events, for the same matchers, as a command that runs it.
#[test]
fn h15_only_a_hook_that_runs_at_the_same_times_counts() {
    let (office, own, [there, here], file) = moved("h15");
    let (bak, test) = (format!("{here}.bak"), here.replacen("sh ", "test -f ", 1));
    let (here, bak, test) = (here.as_str(), bak.as_str(), test.as_str());
    for rows in [[("SessionStart", "startup", here)], [("Stop", "", here)], [("SessionStart", "", bak)], [("SessionStart", "", test)]] {
        std::fs::write(&file, settings(&rows)).unwrap();
        assert!(own.asks(&office, &["--settings", &file, "--model", "m"], false), "no rules at some starts, the file has {rows:?}");
    }
    // the office's hook stands in the lane's file as well, for one more event: there nobody would bring the text
    std::fs::write(&file, settings(&[("SessionStart", "", here), ("Stop", "", &there)])).unwrap();
    assert!(own.asks(&office, &["--settings", &file, "--model", "m"], false), "no text at the event that only the office's hook has");
}

/// One function of hooks/_lib.sh as text, to be run alone.
fn function(name: &str) -> String {
    let lib = std::fs::read_to_string(Path::new(PACK).join("hooks/_lib.sh")).unwrap();
    let from = lib.find(&format!("\n{name}() {{")).unwrap_or_else(|| panic!("hooks/_lib.sh has no {name}"));
    let to = lib[from..].find("\n}\n").unwrap() + 3;
    lib[from..from + to].to_string()
}
/// `script` in every shell of this machine that a hook may meet, with `args`: its lines, by shell.
fn in_every_shell(script: &str, args: &[String]) -> Vec<(&'static str, Vec<String>)> {
    let there = |s: &&str| ["/bin", "/usr/bin"].iter().any(|d| Path::new(d).join(s).is_file());
    let one = |shell: &'static str| {
        let mut c = Command::new(shell);
        c.spawn_policy(ChildLifetime::Attached);
        let out = c.args(["-c", &format!("set -eu\n{script}"), "x"]).args(args).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{shell}: {}", String::from_utf8_lossy(&out.stderr));
        (shell, String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect())
    };
    ["sh", "bash", "dash", "zsh"].into_iter().filter(there).map(one).collect()
}

/// Which file the hook reads out of a start line: the counterexamples of the reviews (A7293) and ours. Empty = no answer = both texts.
#[test]
fn h16_the_file_of_a_start_line_or_no_answer() {
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("hook-h16-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (short, long) = (dir.join("lane.json").display().to_string(), dir.join("lane.json --old.json").display().to_string());
    for f in [&short, &long] {
        std::fs::write(f, "{}").unwrap();
    }
    let (two_names, one_name) = (format!("claude --settings {long} --model m"), format!("claude --settings {short}.gone --model m"));
    let prompt = format!("claude --settings /l/a.json --model m {}", "word ".repeat(2000));
    // the program next to the hook, the one above it, that one's start line, the answer
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        ("claude", "-", "claude --setting-sources project --settings /l/a.json --mcp-config /m.json", "/l/a.json"),
        ("/x/claude", "-", "/x/claude --model m --dangerously-skip-permissions --setting-sources local --settings /l/a.json --model m", "/l/a.json"),
        ("claude", "-", "claude --setting-sources project --settings /l/a b/a.json --model m", "/l/a b/a.json"),
        ("claude", "-", "claude --settings /l/a.json", "/l/a.json"),
        ("sh", "claude", "claude --settings /l/a.json --model m", "/l/a.json"),
        ("-zsh", "2.1.9", "claude --settings /l/a.json --model m", "/l/a.json"),
        ("sh", "sh", "sh -c claude --settings /l/a.json", ""),
        ("python3", "claude", "python3 /w.py --settings /l/a.json", ""),
        ("claude", "-", "claude", ""),
        ("claude", "-", "claude --model m", ""),
        ("claude", "-", "claude -p check --settings /l/a.json", ""),
        ("claude", "-", "claude Explain --settings /l/a.json --model m", ""),
        ("claude", "-", "claude --model m Explain --settings /l/a.json", ""),
        ("claude", "-", "claude --dangerously-skip-permissions Explain --settings /l/a.json", ""),
        ("claude", "-", "claude Explain --settings /l/a.json --settings /l/b.json", ""),
        ("claude", "-", "claude --append-system-prompt x --settings /l/a.json --model m", ""),
        ("claude", "-", two_names.as_str(), ""),
        ("claude", "-", one_name.as_str(), &one_name["claude --settings ".len()..one_name.len() - " --model m".len()]),
        // ours: two files (Claude takes one of them, and it need not be the first), a prompt that looks like a second one, a name without
        // its folder, a line so long that reading it word by word could cost the hook its time
        ("claude", "-", "claude --settings /l/a.json --settings /l/b.json", ""),
        ("claude", "-", "claude --settings /l/a.json --model m --settings=/l/b.json", ""),
        ("claude", "-", "claude --settings /l/a.json --model m Explain --settings /l/b.json", ""),
        ("claude", "-", "claude --settings a.json --model m", ""),
        ("claude", "-", prompt.as_str(), ""),
    ];
    let ps = r#"ps() { case "$*" in *comm=*"-p 500") echo "$above" ;; *comm=*) echo "$next" ;; *args=*) printf '%s\n' "$line" ;; *) echo "  500" ;; esac; }"#;
    let all = r#"while [ $# -gt 0 ]; do next=$1; above=$2; line=$3; shift 3; cys_own_settings; echo "[$CYS_OWN_SETTINGS]"; done"#;
    let args: Vec<String> = cases.iter().flat_map(|c| [c.0, c.1, c.2].map(String::from)).collect();
    for (shell, said) in in_every_shell(&format!("{}\n{ps}\n{all}", function("cys_own_settings")), &args) {
        assert_eq!(said.len(), cases.len(), "{shell}");
        for (case, got) in cases.iter().zip(said) {
            assert_eq!(got, format!("[{}]", case.3), "{shell}: {} < {}: {}", case.0, case.1, case.2.chars().take(120).collect::<String>());
        }
    }
}

/// When the lane's own hook covers the office's: the counterexamples of the reviews (A7293) and ours. false = hand over = both texts.
#[test]
fn h17_which_rows_cover_the_offices_hook() {
    const B: &str = "sh /b/hooks/rules-1.sh";
    const L: &str = "sh /l/hooks/rules-1.sh";
    let (s, p) = ("SessionStart", "PreToolUse");
    let row = |text: &str| format!(r#"{{"hooks":{{"SessionStart":[{{"hooks":[{text}]}}]}}}}"#);
    let one = |c: &str| settings(&[(s, "", c)]);
    let mut cases: Vec<(&str, String, String, bool)> = vec![
        ("the same, no matcher", one(B), one(L), true),
        ("the lane's only at startup", one(B), settings(&[(s, "startup", L)]), false),
        ("the lane's always, the office's at startup", settings(&[(s, "startup", B)]), settings(&[(s, "*", L)]), true),
        ("the same matcher", settings(&[(p, "Bash|Write", B)]), settings(&[(p, "Bash|Write", L)]), true),
        ("the lane's is narrower", settings(&[(p, "Bash|Write", B)]), settings(&[(p, "Bash", L)]), false),
        ("one of two events is missing", settings(&[(s, "", B), (p, "", B)]), one(L), false),
        ("both events", settings(&[(s, "", B), (p, "", B)]), settings(&[(s, "", L), (p, "", L)]), true),
        ("only another event", one(B), settings(&[("Stop", "", L)]), false),
        ("a longer file name", one(B), one(&format!("{L}.bak")), false),
        ("a test for the file", one(B), one("test -f /l/hooks/rules-1.sh"), false),
        ("another first word", one(B), one(&format!("echo {L}")), false),
        ("switched off", one(B), one(&format!("true || {L}")), false),
        ("the office's in a second form", settings(&[(s, "", B), (s, "", &format!("{B} extra"))]), one(L), false),
        ("the lane's has a condition", one(B), row(&format!(r#"{{"type":"command","if":"Bash(git *)","command":"{L}"}}"#)), false),
        ("the office's by HOME, a check beside it", settings(&[(s, "", r#"sh "$HOME/hooks/rules-1.sh""#), (s, "", "test -f /b/hooks/rules-1.sh.bak")]),
         one("test -f /l/hooks/rules-1.sh.bak"), false),
        ("the office's by HOME and plain", settings(&[(s, "", "sh $HOME/hooks/rules-1.sh"), (s, "", B)]), one(L), false),
        ("the office's hidden at another event", settings(&[(s, "", B), ("Stop", "", "sh $D/$N")]), one(L), false),
        ("a test on both sides", one("test -f /b/hooks/rules-1.sh"), one("test -f /l/hooks/rules-1.sh"), false),
        ("a stranger's line beside it", settings(&[(s, "", B), (s, "", "node /x/y.mjs")]), one(L), true),
        ("quoted paths", one(r#"sh "/b/hooks/rules-1.sh""#), one(r#"sh "/l/hooks/rules-1.sh""#), false),
        ("the office's is not known here", one("sh /other.sh"), one(L), false),
        ("the lane's file has no hooks", one(B), "{}".into(), false),
        ("a broken file", one(B), "{broken".into(), false),
        // ours: the office's hook in the lane's own file too, and a row that Claude does not simply run and wait for
        ("the office's in the lane's file, one more event", one(B), settings(&[(s, "", L), ("Stop", "", B)]), false),
        ("the office's in the lane's file, the same event", one(B), settings(&[(s, "", L), (s, "", B)]), true),
        ("the lane's runs beside the start", one(B), row(&format!(r#"{{"type":"command","command":"{L}","async":true}}"#)), false),
        ("the lane's is no command", one(B), row(&format!(r#"{{"type":"prompt","command":"{L}"}}"#)), false),
        ("the lane's with a time limit and a note", one(B), row(&format!(r#"{{"type":"command","command":"{L}","timeout":40,"statusMessage":"x"}}"#)), true),
    ];
    let mut paths = vec![("/b/hooks/rules-1.sh", "/l/hooks/rules-1.sh"); cases.len()];
    cases.push(("a space in the lane's path", one(B), one("sh /tmp/A B/hooks/rules-1.sh"), false));
    paths.push(("/b/hooks/rules-1.sh", "/tmp/A B/hooks/rules-1.sh"));
    cases.push(("a guard, however it is registered", one("sh /b/hooks/guard.sh"), one("sh /l/hooks/guard.sh"), false));
    paths.push(("/b/hooks/guard.sh", "/l/hooks/guard.sh"));
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("hook-h17-{}", std::process::id()));
    let mut args = Vec::new();
    for (i, (case, path)) in cases.iter().zip(&paths).enumerate() {
        let d = dir.join(i.to_string());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("settings.json"), &case.1).unwrap();
        std::fs::write(d.join("own file.json"), &case.2).unwrap();
        args.extend([d.display().to_string(), path.0.to_string(), path.1.to_string()]);
    }
    let all = r#"cys_own_settings() { CYS_OWN_SETTINGS="$CLAUDE_CONFIG_DIR/own file.json"; }
while [ $# -gt 0 ]; do export CLAUDE_CONFIG_DIR="$1"; cd "$1"; if cys_own_settings_cover "$2" "$3" "$3"; then echo true; else echo false; fi; shift 3; done"#;
    for (shell, said) in in_every_shell(&format!("{}\n{all}", function("cys_own_settings_cover")), &args) {
        assert_eq!(said.len(), cases.len(), "{shell}");
        for (case, got) in cases.iter().zip(said) {
            assert_eq!(got, case.3.to_string(), "{shell}: {}", case.0);
        }
    }
}

const PARTS: [&str; 4] = ["rules-1.sh", "rules-2.sh", "rules-3.sh", "rules-4.sh"];

/// What a launch writes into the login folder of `own` (0156-PARTHOOKS), beside what the user has there.
fn served(own: &Seat, office: &Seat, user: &str) -> serde_json::Value {
    let _g = crate::pack::PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _l = crate::pack::EnvGuard::set("CYS_LOCAL_DIR", own.dir.join("local"));
    let file = own.dir.join("login/settings.json");
    std::fs::write(&file, user).unwrap();
    crate::pack::serve_login_folder_from(&own.dir.join("login"), &office.pack, &own.pack).unwrap();
    serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap()
}
fn start_commands(settings: &serde_json::Value) -> Vec<String> {
    let rows = settings["hooks"]["SessionStart"].as_array().cloned().unwrap_or_default();
    rows.iter().flat_map(|r| r["hooks"].as_array().cloned().unwrap_or_default()).filter_map(|h| h["command"].as_str().map(String::from)).collect()
}

/// CEO A7758 (c): a login folder that a launch has served, and the lane's own file by --settings: every part once. A row of the user's own
/// with a `$` in it is a doubt for the office's hook (the rule since 0.15.5): twice is good enough then (the head, 12-23 07:04, known limit 12),
/// not at all never is. A row of his own without such a character changes nothing.
#[test]
fn h18_a_served_folder_beside_a_lane_file_gives_every_part_once() {
    let (office, own) = (seat("h18-office"), seat("h18-own"));
    let line = |s: &Seat, hook: &str| format!("sh {}", s.pack.join("hooks").join(hook).display());
    let rows = PARTS.map(|h| serde_json::json!({"hooks": [{"type": "command", "command": line(&own, h), "timeout": 40}]}));
    let file = own.dir.join("lane.json");
    std::fs::write(&file, serde_json::json!({"hooks": {"SessionStart": rows}}).to_string()).unwrap();
    let words = ["--settings", file.to_str().unwrap()];
    let his = |command: &str| serde_json::json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": command}]}]}}).to_string();
    for (user, most) in [("{}".to_string(), 1), (his("sh /opt/mine/mine.sh"), 1), (his("sh \"$HOME/mine.sh\""), 2)] {
        let folder = start_commands(&served(&own, &office, &user));
        for (n, hook) in PARTS.iter().enumerate() {
            assert_eq!(folder.iter().filter(|c| **c == line(&office, hook)).count(), 1, "{hook} in the folder: {folder:?}");
            // Claude runs the row of the folder and the row of the lane's file
            let said = [&office, &own].map(|s| own.under_claude(&s.pack.join("hooks").join(hook), &words, "worker", START)).concat();
            let times = said.matches(&format!("PART {}", n + 1)).count();
            println!("{hook} with {user}: {times}");
            assert!((1..=most).contains(&times), "{hook} with {user}: {times} times, {said}");
        }
    }
}

/// A home with a blank in its name ("Kim Min"): the row a launch or an install writes there runs, as Claude runs it (a shell gets the command).
#[test]
fn h19_the_rows_run_in_a_home_with_a_blank_in_its_name() {
    let own = seat("h19 Kim Min");
    let all = start_commands(&served(&own, &own, "{}"));
    let rules: Vec<_> = all.iter().filter(|c| c.contains("/hooks/rules-")).collect();
    assert_eq!(rules.len(), 4, "{all:?}");
    for (n, command) in rules.iter().enumerate() {
        let mut c = Command::new("sh");
        c.spawn_policy(ChildLifetime::Attached);
        c.arg("-c").arg(command).env_clear().env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", own.dir.join("bin").display()));
        c.env("HOME", own.dir.join("home")).env("CYS_PACK_DIR", &own.pack).env("CYS_ROLE", "worker").env("CYS_SURFACE_ID", "7");
        c.env("STUB", "off").env("STUB_DIR", &own.dir).env("LC_ALL", "en_US.UTF-8").current_dir(&own.dir);
        let out = c.stdin(Stdio::null()).output().unwrap();
        assert_eq!((out.status.code(), String::from_utf8_lossy(&out.stdout).trim()), (Some(0), format!("PART {}", n + 1).as_str()), "{command}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

/// 0156-LATESTART: with the rules on this file is longer than the start hook shows, and the program joins the user's own lines at its end without
/// a heading. They come first, whole and once, ours fill the room that is left. Our last line not there or twice, or nothing of his = as before.
#[test]
fn h20_a_long_file_shows_the_users_own_lines_first() {
    const OURS: &str = include_str!("defaults/directives/ABSOLUTE_RULES.md");
    const HEAD: &str = "■ ABSOLUTE_RULES.md (the owner's absolute rules - every role; his own words: directives/ABSOLUTE_RULES_FULL.md, read by path)\n";
    let last = OURS.lines().last().unwrap();
    let own = seat("h20");
    let block = |body: &str| {
        std::fs::write(own.pack.join("directives/ABSOLUTE_RULES.md"), body).unwrap();
        let mut c = Command::new("bash");
        c.spawn_policy(ChildLifetime::Attached);
        c.args(["-c", "set -u; _CYS_LIB_DEFINE_ONLY=1; . \"$1\"; cys_core_rules_block \"$2\"", "x"]).arg(own.pack.join("hooks/_lib.sh")).arg(&own.pack);
        let out = c.env("LC_ALL", "en_US.UTF-8").stdin(Stdio::null()).output().unwrap();
        assert_eq!((out.status.code(), String::from_utf8_lossy(&out.stderr).trim()), (Some(0), ""));
        String::from_utf8_lossy(&out.stdout).strip_prefix(HEAD).expect("the header line").to_string()
    };
    let lines = |n: usize, long: usize| -> Vec<String> { (1..=n).map(|i| format!("{i}. 주인의 줄 \\n `x` $HOME {}", "x".repeat(long))).collect() };
    let whole = |shown: &str, his: &[String]| {
        let (text, warning) = shown.trim_end().rsplit_once('\n').unwrap();
        assert!(text.chars().count() < 4600, "{} characters", text.chars().count());
        assert!(text.lines().all(|l| OURS.lines().any(|o| o == l) || his.iter().any(|h| h == l)), "half a line in {text}");
        assert!(warning.starts_with("⚠ ABSOLUTE_RULES.md is too long") && warning.ends_with("read the whole file: directives/ABSOLUTE_RULES.md"), "{warning}");
        (his.iter().map(|h| text.lines().filter(|l| l == h).count()).collect::<Vec<_>>(), text.lines().filter(|l| OURS.lines().any(|o| o == *l)).count(), warning.contains("NOT ALL"))
    };
    let his = lines(25, 90);
    for end in ["\n", "\r\n", ""] {
        let mut body = format!("{OURS}{}\n", his.join("\n")).replace('\n', if end.is_empty() { "\n" } else { end });
        body.truncate(body.len() - usize::from(end.is_empty()));
        let shown = block(&body);
        assert!(shown.starts_with(&format!("{}\n{}\n", his.join("\n"), OURS.lines().next().unwrap())), "his lines first, then ours from the top: {shown}");
        let (times, ours, cut) = whole(&shown, &his);
        assert!(times.iter().all(|n| *n == 1) && ours > 3 && !cut, "{times:?} {ours} {cut}");
    }
    // more of his than there is room: whole lines, and it says so; one line that never fits does not hold back the others
    let mut many = lines(60, 150);
    many.insert(3, "y".repeat(9000));
    let (times, _, cut) = whole(&block(&format!("{OURS}{}\n", many.join("\n"))), &many);
    assert!(cut && times[3] == 0 && times.iter().sum::<usize>() > 20 && times.iter().all(|n| *n < 2), "{times:?} {cut}");
    // everything else as before: cut at 8,192 bytes from the top, or whole when it is short
    let before = |body: &str| {
        let top = String::from_utf8_lossy(&body.as_bytes()[..8192]).into_owned();
        format!("{top}\n⚠ ABSOLUTE_RULES.md is longer than 8,192 characters - only the first 8,192 are shown; read the whole file: directives/ABSOLUTE_RULES.md\n")
    };
    let (mark, joined) = (format!("{last}\n"), his.join("\n"));
    for body in [OURS.to_string(), format!("{OURS}\n \n"), format!("{}{joined}\n", OURS.replace(&mark, "")), format!("{OURS}{joined}\n{mark}"), "x".repeat(9000)] {
        assert_eq!(block(&body), before(&body));
    }
    let short = format!("# short\n{mark}{joined}\n");
    assert_eq!(block(&short), short);
    let lib = std::fs::read_to_string(Path::new(PACK).join("hooks/_lib.sh")).unwrap();
    assert!(lib.contains(&format!("_chf_m='{last}'\n")), "hooks/_lib.sh does not name the last line of the shipped file: {last}");
}
