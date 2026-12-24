//! A7372-1, R7 (row 77), second ruling, points 3 and 5: what `cys rules check` says while a changed rule file waits for the user's word.
//! RED TESTS, NOT RUN: written on 500dffde2 without a build and without the product code. Design: round/_evidence/A7372/DESIGN-R7.md and
//! its addenda. The built `cys` is run as a window runs it, on a scratch home: no live pack, no daemon.
use cys::living_rules::{activation, is_rule};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const SOUL: &str = "soul.md";
const LATER: &str = "그동안 자비스의 새 규칙도 들어오지 않습니다.";

/// A home whose base pack holds the shipped rule files, with the living rules switched on as at a daemon's start.
fn switched_on(case: &str) -> (PathBuf, PathBuf) {
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("rules-waiting-{case}-{}", std::process::id()));
    let base = home.join(".cys/pack");
    std::fs::create_dir_all(base.join("directives")).unwrap();
    for (file, text) in cys::pack::PACK_ALL.iter().filter(|(file, _)| is_rule(file)) {
        std::fs::write(base.join(file), text).unwrap();
    }
    std::fs::write(base.join(".pack-version"), "0.15.6").unwrap();
    std::fs::write(base.join(".living-rules"), "on\n").unwrap();
    activation::after_install(&base, "0.15.6");
    assert_eq!(reply(&home, &base)["state"], "approved", "premise: switched on");
    (home, base)
}

fn check(home: &Path, pack: &Path, args: &[&str]) -> String {
    let mut run = Command::new(env!("CARGO_BIN_EXE_cys"));
    for (name, _) in std::env::vars_os() {
        if ["CYS", "JAVIS", "AITERM"].iter().any(|p| name.to_string_lossy().starts_with(p)) {
            run.env_remove(name);
        }
    }
    let out = run
        .args(["rules", "check"])
        .args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", home.join("local"))
        .env("CYS_PACK_DIR", pack)
        .env("CYS_SOCKET", home.join("no-daemon.sock"))
        .env("CYS_NO_AUTOSTART", "1")
        .output()
        .expect("cys starts");
    String::from_utf8(out.stdout).unwrap()
}

fn reply(home: &Path, pack: &Path) -> Value {
    let said = check(home, pack, &["--json"]);
    serde_json::from_str(said.trim()).unwrap_or_else(|e| panic!("{e}: {said}"))
}

/// The master shows him what he approves: the reply carries the changed lines themselves, new and gone, at most ten per file, and says
/// how many it leaves out. With nothing changed it carries none.
#[test]
fn r7_the_reply_of_the_check_carries_the_changed_lines_at_most_ten_per_file() {
    let (home, base) = switched_on("lines");
    let was = std::fs::read_to_string(base.join(SOUL)).unwrap();
    let (first, rest) = was.split_once('\n').unwrap();
    std::fs::write(base.join(SOUL), format!("{rest}His one new line.\n")).unwrap();
    let said = reply(&home, &base);
    assert_eq!(said["changed"], json!([{"file": SOUL, "new": ["His one new line."], "gone": [first], "more": 0}]), "{said}");

    let many: Vec<String> = (1..=13).map(|n| format!("His new line number {n}.")).collect();
    std::fs::write(base.join(SOUL), format!("{was}{}\n", many.join("\n"))).unwrap();
    let said = reply(&home, &base);
    assert_eq!(said["changed"], json!([{"file": SOUL, "new": many[..10], "gone": [], "more": 3}]), "{said}");
    let text = check(&home, &base, &[]);
    assert!(text.contains(&many[9]) && !text.contains(&many[10]) && text.contains("and 3 more"), "{text}");

    std::fs::write(base.join(SOUL), &was).unwrap();
    assert_eq!(reply(&home, &base)["changed"], json!([]), "nothing is changed any more");
}

/// While a change waits no new rule of ours comes in either. The line says so once the file has stood changed for more than a day, not
/// before. (How long: the time of the changed file itself, so the check keeps no record of its own.)
#[test]
fn r7_a_change_that_waits_over_a_day_says_that_our_new_rules_wait_too() {
    let (home, base) = switched_on("a-day");
    let mut text = std::fs::read_to_string(base.join(SOUL)).unwrap();
    text.push_str("His one new line.\n");
    std::fs::write(base.join(SOUL), text).unwrap();
    let line = |hours: u64| {
        let then = SystemTime::now() - Duration::from_secs(hours * 3600);
        std::fs::File::options().write(true).open(base.join(SOUL)).unwrap().set_modified(then).unwrap();
        reply(&home, &base)["line"].as_str().unwrap().to_string()
    };
    let (fresh, old) = (line(23), line(25));
    assert!(fresh.contains("soul.md 승인") && !fresh.contains(LATER), "{fresh}");
    assert!(old.contains("soul.md 승인") && old.contains(LATER), "{old}");
}

/// The head's word of 2026-12-22: no rule text names the two commands of an approval, so the line names them where a file waits: in the
/// answer of the check and in its reply, which the start of the head shows. A department that reads the base has nothing to approve.
#[test]
fn r7_the_line_names_the_master_the_two_commands_of_an_approval() {
    let (home, base) = switched_on("commands");
    let line = |pack: &Path| reply(&home, pack)["line"].as_str().unwrap().to_string();
    assert!(!line(&base).contains("owner-token"), "nothing waits: {}", line(&base));
    for file in [SOUL, "directives/WORKER_DIRECTIVE.md"] {
        let text = std::fs::read_to_string(base.join(file)).unwrap();
        std::fs::write(base.join(file), format!("{text}His one new line.\n")).unwrap();
    }
    for said in [line(&base), check(&home, &base, &[])] {
        for command in [
            "`cys repair owner-token --path soul.md`",
            "`cys repair owner-token --path directives/WORKER_DIRECTIVE.md`",
            "`cys rules approve --owner-token ",
        ] {
            assert!(said.contains(command), "the line does not name {command}: {said}");
        }
    }
    assert!(!line(&base).contains('\n'), "the start shows one line: {}", line(&base));
    let lane = home.join(".cys/pack-dept-x");
    std::fs::create_dir_all(&lane).unwrap();
    assert!(!reply(&home, &lane)["base"].is_null(), "premise: this department reads the base");
    let there = line(&lane);
    assert!(there.contains("soul.md 승인") && there.contains("본부의 마스터") && !there.contains("owner-token"), "{there}");
}

/// Ruling G4: a stop before the last step leaves the set in force without its pointer. The next `cys rules` call puts it there.
#[test]
fn r7_the_next_rules_command_finishes_what_a_stop_cut_off() {
    let (home, base) = switched_on("finish");
    let pointer = base.join("round/_archive/rules-last-good.json");
    let whole = std::fs::read_to_string(&pointer).unwrap();
    std::fs::remove_file(&pointer).unwrap();
    check(&home, &base, &[]);
    assert_eq!(std::fs::read_to_string(&pointer).ok(), Some(whole), "the next rules command left the work unfinished");
}
