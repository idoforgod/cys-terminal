//! R3: one start of one seat with the real program and the real hooks, on a scratch pack. No daemon, no real login. The record is written
//! the way Claude Code writes it: what a hook prints arrives whole up to 10,000 characters, beyond that only its beginning.
#![cfg(unix)]
#[path = "support/his_terminal.rs"]
mod his_terminal;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const HOOKS: [&str; 6] = ["session-start.sh", "inject-context.sh", "rules-1.sh", "rules-2.sh", "rules-3.sh", "rules-4.sh"];

/// one empty home for this whole test program: no setting stands there, so the rules are on
fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let h = std::env::temp_dir().join(format!("rules-e2e-{}", std::process::id()));
        std::fs::create_dir_all(h.join("bin")).unwrap();
        let h = h.canonicalize().unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_cys"), h.join("bin/cys")).unwrap();
        python(&h.join("bin"));
        std::env::set_var("HOME", &h);
        h
    })
}
/// The python this run itself finds first, for the hooks: in a fenced job the system's own does not start.
fn python(bin: &Path) {
    let own = std::env::var("PATH").unwrap_or_default().split(':').map(|d| Path::new(d).join("python3")).find(|p| p.is_file());
    if let Some(p) = own {
        std::os::unix::fs::symlink(p, bin.join("python3")).unwrap();
    }
}
struct Seat {
    dir: PathBuf,
    role: &'static str,
}
fn seat(name: &str, role: &'static str) -> Seat {
    let s = Seat { dir: home().join(name), role };
    for (rel, text) in cys::pack::PACK_ALL {
        let p = s.pack().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    std::fs::write(s.pack().join(".pack-version"), env!("CARGO_PKG_VERSION")).unwrap();
    cys::living_rules::activation::after_install(&s.pack(), env!("CARGO_PKG_VERSION"));
    cys::living_rules::for_delivery(&s.pack()).expect("the shipped rules are on");
    s
}
impl Seat {
    fn pack(&self) -> PathBuf {
        self.dir.join("pack")
    }
    fn record(&self, session: &str) -> PathBuf {
        self.dir.join(format!("{session}.jsonl"))
    }
    fn env(&self, c: &mut Command) {
        c.env_clear().env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", home().join("bin").display())).env("HOME", home());
        c.env("CYS_PACK_DIR", self.pack()).env("CYS_STATE_DIR", self.dir.join("state")).env("CYS_SOCKET", self.dir.join("none.sock"));
        c.env("CYS_NO_AUTOSTART", "1").env("CYS_ROLE", self.role).env("CYS_SURFACE_ID", "7").env("LC_ALL", "en_US.UTF-8").current_dir(&self.dir);
    }
    fn cys(&self, args: &[&str]) -> (i32, String) {
        let mut c = Command::new(home().join("bin/cys"));
        self.env(&mut c);
        if args == ["rules", "off"] {
            return his_terminal::run(c.args(args));
        }
        let out = c.args(args).stdin(Stdio::null()).output().unwrap();
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
    }
    /// the hooks run beside each other, as Claude Code runs them
    fn hooks(&self, names: &[&str], input: &Value) -> Vec<String> {
        let run = |name: &&str| {
            let mut c = Command::new("sh");
            self.env(&mut c);
            c.arg(self.pack().join("hooks").join(name)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = c.spawn().unwrap();
            let _ = child.stdin.take().unwrap().write_all(format!("{input}\n").as_bytes());
            child
        };
        let all: Vec<_> = names.iter().map(run).collect();
        let end = |(child, name): (std::process::Child, &&str)| {
            let out = child.wait_with_output().unwrap();
            assert_eq!(out.status.code(), Some(0), "{name}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        all.into_iter().zip(names).map(end).collect()
    }
    fn event(&self, session: &str, name: &str, more: Value) -> Value {
        let mut v = json!({"session_id": session, "transcript_path": self.record(session), "hook_event_name": name, "cwd": self.dir});
        more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        v
    }
    fn start(&self, session: &str, source: &str, hooks: &[&str]) -> Vec<String> {
        self.hooks(hooks, &self.event(session, "SessionStart", json!({"source": source})))
    }
    fn write(&self, session: &str, hook: &str, texts: &[String]) {
        let whole = |t: &String| if t.chars().count() > 10_000 { t.chars().take(2_000).collect() } else { t.clone() };
        let row = |t: &String| format!("{}\n", json!({"type": "attachment", "attachment": {"hookName": hook, "stdout": t, "content": [whole(t)]}}));
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.record(session)).unwrap();
        f.write_all(texts.iter().filter(|t| !t.is_empty()).map(row).collect::<String>().as_bytes()).unwrap();
    }
    fn seen(&self, session: &str) -> (i32, String) {
        self.cys(&["rules", "seen", "--transcript", self.record(session).to_str().unwrap(), "--role", self.role])
    }
    fn look(&self, session: &str, command: &str) -> String {
        self.hooks(&["rules-look.sh"], &self.event(session, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"command": command}}))).remove(0)
    }
}

/// Every role gets the whole set at its first start, once, without anybody typing a word. The record alone proves it.
#[test]
fn e1_each_role_gets_the_whole_set_once() {
    for role in ["master", "cso", "worker", "reviewer", "overseer"] {
        let s = seat(&format!("e1-{role}"), role);
        let got = s.start("s-1", "startup", &HOOKS);
        for (hook, text) in HOOKS.iter().zip(&got) {
            assert!(text.chars().count() <= 10_000, "{role} {hook}: {} characters", text.chars().count());
        }
        let files = cys::living_rules::for_delivery(&s.pack()).unwrap();
        let titles = files.values().filter_map(|t| t.lines().find(|l| l.starts_with("# ")));
        let twice: Vec<&str> = titles.filter(|t| got[0].contains(t)).collect();
        assert!(got[0].contains(&format!("CYS_ROLE={role}")) && twice.is_empty(), "{role}: {twice:?}");
        assert!(!got[1].contains("ABSOLUTE_RULES.md (the owner"), "{role}: the core rules a second time");
        s.write("s-1", "SessionStart:startup", &got);
        assert_eq!(s.seen("s-1").0, 0, "{role}: {}", s.seen("s-1").1);
    }
}

/// The proof says no: to a record with the old text, to a record without one part, to a part that came twice. Off = not measured.
#[test]
fn e2_the_proof_says_no() {
    let s = seat("e2", "worker");
    let old = std::fs::read_to_string(s.pack().join("directives/WORKER_DIRECTIVE.md")).unwrap();
    s.write("old", "SessionStart:startup", &[old]);
    assert_eq!(s.seen("old").0, 1, "{}", s.seen("old").1);
    let got = s.start("s-1", "startup", &HOOKS);
    s.write("less", "SessionStart:startup", &[&got[..3], &got[4..]].concat());
    assert_eq!(s.seen("less").0, 1, "{}", s.seen("less").1);
    s.write("twice", "SessionStart:startup", &[&got[..], &got[2..3]].concat());
    assert_eq!(s.seen("twice").0, 1, "{}", s.seen("twice").1);
    assert_eq!(s.seen("nothing-there").0, 2, "{}", s.seen("nothing-there").1);
    assert_eq!(s.cys(&["rules", "off"]).0, 0);
    s.write("s-1", "SessionStart:startup", &got);
    assert_eq!(s.seen("s-1").0, 2, "{}", s.seen("s-1").1);
}

/// A part got lost: the next call is held once and brings it, the same call then runs.
#[test]
fn e3_a_lost_part_comes_back_with_the_next_call() {
    let s = seat("e3", "worker");
    let got = s.start("s-1", "startup", &HOOKS);
    s.write("s-1", "SessionStart:startup", &[&got[..3], &got[4..]].concat());
    std::thread::sleep(Duration::from_millis(5_300));
    let v: Value = serde_json::from_str(&s.look("s-1", "ls")).expect("an answer");
    let o = &v["hookSpecificOutput"];
    assert_eq!(o["permissionDecision"], "deny");
    let text = o["additionalContext"].as_str().unwrap().to_string();
    assert_eq!(text.trim_end(), got[3].trim_end(), "another text than the lost part");
    s.write("s-1", "PreToolUse:Bash", &[text]);
    assert!(!s.look("s-1", "ls").contains("permissionDecision"), "the same call is held again");
    assert_eq!(s.seen("s-1").0, 0, "{}", s.seen("s-1").1);
}

/// Switched off: the start is the old one, the part hooks end at once and print nothing.
#[test]
fn e4_switched_off_the_start_is_the_old_one() {
    let s = seat("e4", "worker");
    assert_eq!(s.cys(&["rules", "off"]).0, 0);
    // wallclock: guard a part hook that waits for a start hook that never comes needs 20 s and more, one that ends at once a single call of cys
    let t = Instant::now();
    let alone = s.start("s-0", "startup", &HOOKS[2..]);
    assert!(t.elapsed() < Duration::from_secs(15), "the part hooks wait although the rules are off: {:?}", t.elapsed());
    assert!(alone.iter().all(String::is_empty), "{alone:?}");
    let got = s.start("s-1", "startup", &HOOKS);
    assert!(got[0].contains("\n# ") && got[1].contains("ABSOLUTE_RULES.md (the owner"), "the old text is gone");
    assert!(got[2..].iter().all(String::is_empty), "{:?}", &got[2..]);
    assert_eq!(s.look("s-1", "ls"), "");
}

/// After /clear and after a compaction everything comes again, to the same seat.
#[test]
fn e5_clear_and_compaction_bring_everything_again() {
    let s = seat("e5", "cso");
    for (session, source) in [("s-1", "startup"), ("s-2", "clear"), ("s-2", "compact")] {
        if source == "compact" {
            std::fs::write(s.record(session), "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n").unwrap();
            std::thread::sleep(Duration::from_secs(11)); // a compaction is never ten seconds old when the next one ends
        }
        let got = s.start(session, source, &HOOKS);
        s.write(session, &format!("SessionStart:{source}"), &got);
        assert_eq!(s.seen(session).0, 0, "{source}: {}", s.seen(session).1);
    }
}

/// The hook that settles the role was ended by its time limit: the first part hook gives the rules out itself.
#[test]
fn e6_no_start_without_rules_when_the_start_hook_is_lost() {
    let s = seat("e6", "worker");
    let got = s.start("s-1", "clear", &HOOKS[2..]);
    s.write("s-1", "SessionStart:clear", &got);
    assert_eq!(s.seen("s-1").0, 0, "{}", s.seen("s-1").1);
}

/// Two /clear within ten seconds, and the part hooks of the second one do not come: it gets the old text, the owner's core rules
/// too. The word of the first start is not taken for it. A second start in time gets its parts, and the core rules not twice.
#[test]
fn e8_a_second_start_does_not_take_the_word_of_the_first() {
    let s = seat("e8", "worker");
    let core = "ABSOLUTE_RULES.md (the owner";
    let first = s.start("s-1", "clear", &HOOKS);
    assert!(!first[1].contains(core) && first[2].contains("RULES 1/"), "the first start has no parts");
    let late = s.start("s-2", "clear", &HOOKS[..2]);
    assert!(late[0].contains("\n# "), "the old text is gone");
    assert!(late[1].contains(core), "nobody gives the core rules to the second start");
    s.start("s-3", "clear", &HOOKS);
    let next = s.start("s-4", "clear", &HOOKS);
    assert!(!next[1].contains(core), "the core rules twice");
    s.write("s-4", "SessionStart:clear", &next);
    assert_eq!(s.seen("s-4").0, 0, "{}", s.seen("s-4").1);
}

/// A step's own rules can be read at any time; a name that is none says so.
#[test]
fn e7_a_steps_rules_can_be_read() {
    let s = seat("e7", "master");
    let (rc, text) = s.cys(&["rules", "sheet", "more"]);
    assert!(rc == 0 || text.contains("'more'"), "{rc} {text}");
    let (rc, text) = s.cys(&["rules", "sheet", "no-such-step"]);
    assert!(rc == 1 && text.contains("no-such-step"), "{rc} {text}");
}
