//! A7372-1, rulings D2 and D6: who switches the living rules off. Below a daemon the command is refused and says what helps; in the user's
//! own terminal it always works, also without a daemon, and what waited for his word is in force from then on and named. Scratch homes.
use cys::living_rules::{activation, active, is_rule, Files};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
#[path = "support/his_terminal.rs"]
mod his_terminal;
#[path = "support/machine_switch.rs"]
mod machine_switch;

const SOUL: &str = "soul.md";
const HIS: &str = "His line that waits.";

fn switched_on(case: &str) -> (PathBuf, PathBuf) {
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("rules-off-gate-{case}-{}", std::process::id()));
    let base = home.join(".cys/pack");
    machine_switch::unset(&home);
    std::fs::create_dir_all(base.join("directives")).unwrap();
    for (file, text) in cys::pack::PACK_ALL.iter().filter(|(file, _)| is_rule(file)) {
        std::fs::write(base.join(file), text).unwrap();
    }
    std::fs::write(base.join(".pack-version"), "0.15.6").unwrap();
    std::fs::write(base.join(".living-rules"), "on\n").unwrap();
    activation::after_install(&base, "0.15.6");
    // from here on the pack follows the switch of its machine, which is this scratch home: every state is asked of the real command
    std::fs::remove_file(base.join(".living-rules")).unwrap();
    assert_eq!(check(&home).0, "approved", "premise: switched on");
    (home, base)
}

/// What the start check hears: the state and the line.
fn check(home: &Path) -> (String, String) {
    let out = here(Path::new(env!("CARGO_BIN_EXE_cys")), home).args(["rules", "check", "--json"]).output().unwrap();
    let said: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"));
    (said["state"].as_str().unwrap().to_string(), said["line"].as_str().unwrap().to_string())
}

/// `program` in a window of this pack, without a word of the seat that runs this test.
fn here(program: &Path, home: &Path) -> Command {
    let mut run = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if ["CYS", "JAVIS", "AITERM"].iter().any(|p| name.to_string_lossy().starts_with(p)) {
            run.env_remove(name);
        }
    }
    run.env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", home.join("local"))
        .env("CYS_PACK_DIR", home.join(".cys/pack"))
        .env("CYS_SOCKET", home.join("no-daemon.sock"))
        .env("CYS_NO_AUTOSTART", "1");
    run
}

fn in_his_terminal(home: &Path, words: &[&str]) -> (i32, String) {
    his_terminal::run(here(Path::new(env!("CARGO_BIN_EXE_cys")), home).arg("rules").args(words))
}

/// The same below a program named `cysd`: a copy of this test, which runs `stands_for_the_daemon`.
fn as_a_seat(home: &Path, words: &[&str]) -> (i32, String) {
    let daemon = home.join(if cfg!(windows) { "cysd.exe" } else { "cysd" });
    if !daemon.exists() {
        std::fs::copy(std::env::current_exe().unwrap(), &daemon).unwrap();
    }
    let said = home.join("said");
    let done = here(&daemon, home)
        .args(["--exact", "stands_for_the_daemon"])
        .env("OFF_GATE_WORDS", words.join(" "))
        .env("OFF_GATE_SAID", &said)
        .output()
        .expect("the copy of this test starts");
    assert!(done.status.success(), "{done:?}");
    let said = std::fs::read_to_string(&said).unwrap();
    let (code, said) = said.split_once('\n').unwrap();
    (code.parse().unwrap(), said.to_string())
}

/// No test of its own: as `cysd` it runs the one command, which then stands below a daemon.
#[test]
fn stands_for_the_daemon() {
    let (Ok(words), Ok(said)) = (std::env::var("OFF_GATE_WORDS"), std::env::var("OFF_GATE_SAID")) else { return };
    let out = Command::new(env!("CARGO_BIN_EXE_cys")).arg("rules").args(words.split(' ')).output().unwrap();
    let text = format!("{}\n{}{}", out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    std::fs::write(said, text).unwrap();
}

fn add_a_line(pack: &Path) {
    let text = std::fs::read_to_string(pack.join(SOUL)).unwrap();
    std::fs::write(pack.join(SOUL), format!("{text}{HIS}\n")).unwrap();
}

/// Every file below the pack and the machine's switch, byte for byte; not the empty lock file.
fn bytes(home: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if !p.ends_with(".rules-write.lock") {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&home.join(".cys"), &mut out);
    out
}

/// D2 and D6: no road to "off" leads round the question. `undo` of the first switch-on is one of them.
#[test]
fn r7_below_a_daemon_no_road_leads_to_off_without_his_line() {
    for words in [&["off"][..], &["off", "--machine"], &["undo"]] {
        let (home, _) = switched_on(&format!("seat-{}", words.join("")));
        let before = bytes(&home);
        let (code, said) = as_a_seat(&home, words);
        assert_ne!(code, 0, "a seat switched the rules off by {words:?}: {said}");
        assert!(said.contains("'규칙 끄기'") && said.contains("터미널"), "{words:?} does not say what helps: {said}");
        assert!(bytes(&home) == before && check(&home).0 == "approved", "{words:?} was refused and changed something");
        assert_eq!(in_his_terminal(&home, words).0, 0, "premise: he can do it");
        assert_eq!(check(&home).0, "no-list", "premise: {words:?} leads to off");
    }
}

/// Everything else of `cys rules` stays open to a seat: this is no lock on the rules.
#[test]
fn r7_below_a_daemon_the_other_words_work_as_before() {
    let (home, _) = switched_on("others");
    for words in [&["on"][..], &["status"], &["check"], &["renewal", "status"]] {
        let (code, said) = as_a_seat(&home, words);
        assert_eq!(code, 0, "{words:?}: {said}");
    }
}

/// D2: his line does not stop `off` and is not put aside. It stays where he typed it, is in force, and the command says so; with the next
/// `on` it waits again.
#[test]
fn r7_in_his_terminal_off_works_while_a_line_waits_and_names_it() {
    let (home, base) = switched_on("waits");
    let living = active(&base).unwrap();
    add_a_line(&base);
    let (code, said) = in_his_terminal(&home, &["off"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("지금부터 적용") && said.contains(SOUL) && said.contains(HIS), "the line that comes in force is not named: {said}");
    let now: Files = active(&base).unwrap();
    assert_eq!(now[SOUL], format!("{}{HIS}\n", living[SOUL]), "his file was changed");
    assert!(now.iter().any(|(file, text)| file != SOUL && living[file] != *text), "premise: the first rule files are back");

    let (code, said) = in_his_terminal(&home, &["on"]);
    assert_eq!(code, 0, "{said}");
    let mut waits = living.clone();
    waits.insert(SOUL.into(), format!("{}{HIS}\n", living[SOUL]));
    assert!(active(&base).unwrap() == waits, "after `on` something else than his one line differs");
    let (state, line) = check(&home);
    assert!(state == "differs" && line.contains("soul.md: 1줄 추가, 0줄 빠짐"), "{line}");
}

#[test]
fn r7_the_switch_of_the_machine_names_the_waiting_line_too() {
    let (home, base) = switched_on("machine");
    add_a_line(&base);
    let (code, said) = in_his_terminal(&home, &["off", "--machine"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("지금부터 적용") && said.contains(HIS), "the line that comes in force is not named: {said}");
    machine_switch::unset(&home); // the next group on this runner starts as a new machine too
}

/// His typed line is good for one time. `off --machine` over two packs asks for it once, and without it writes nothing in either.
#[cfg(unix)]
#[test]
fn off_for_the_machine_takes_one_line_of_his_for_all_packs() {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::{atomic::AtomicUsize, atomic::Ordering, Arc};
    for (case, good_for) in [("one", 1), ("none", 0)] {
        let (home, base) = switched_on(case);
        // a department that was switched over for itself: its own word and the base's are gone again afterwards
        let dept = base.with_file_name("pack-dept-x");
        std::fs::create_dir_all(dept.join("directives")).unwrap();
        for (file, text) in cys::pack::PACK_ALL.iter().filter(|(file, _)| is_rule(file)) {
            std::fs::write(dept.join(file), text).unwrap();
        }
        std::fs::write(dept.join(".pack-version"), "0.15.6").unwrap();
        add_a_line(&dept);
        let first = std::fs::read(dept.join(SOUL)).unwrap();
        let words = [(&base, "off\n"), (&dept, "on\n")].map(|(pack, word)| (pack.join(".living-rules"), word));
        words.iter().for_each(|(file, word)| std::fs::write(file, word).unwrap());
        activation::after_install(&dept, "0.15.6");
        words.iter().for_each(|(file, _)| std::fs::remove_file(file).unwrap());
        assert!(std::fs::read(dept.join(SOUL)).unwrap() != first, "premise: the department was switched over");

        let asked = Arc::new(AtomicUsize::new(0));
        let (count, door) = (asked.clone(), std::os::unix::net::UnixListener::bind(home.join("no-daemon.sock")).unwrap());
        std::thread::spawn(move || {
            for c in door.incoming().flatten() {
                let mut back = c.try_clone().unwrap();
                for line in BufReader::new(c).lines().map_while(Result::ok) {
                    let ask: serde_json::Value = serde_json::from_str(&line).unwrap();
                    let his = ask["method"] == "repair.rules_off" && count.fetch_add(1, Ordering::SeqCst) < good_for;
                    let answer = if his {
                        serde_json::json!({"id": ask["id"], "ok": true, "result": {"off": "once"}})
                    } else {
                        serde_json::json!({"id": ask["id"], "ok": false, "error": {"code": "precondition_failed", "message": "no line of his"}})
                    };
                    let _ = writeln!(back, "{answer}");
                }
            }
        });
        let before = bytes(&home);
        let (code, said) = as_a_seat(&home, &["off", "--machine"]);
        assert_eq!(asked.load(Ordering::SeqCst), 1, "{case}: {said}");
        if good_for == 0 {
            assert!(code != 0 && bytes(&home) == before, "refused, and something was written: {said}");
        } else {
            assert!(code == 0 && std::fs::read(dept.join(SOUL)).unwrap() == first, "his one line did not bring both back: {said}");
            assert_eq!(check(&home).0, "no-list");
        }
    }
}
