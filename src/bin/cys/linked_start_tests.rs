//! Every seat of a department starts, and comes back, on ONE whole set of rules: the base's where the department has none of its own or
//! only some, its own where it has them all. Never a mix, never a half set, whichever switch is off. Scratch packs, no daemon.
use super::*;
use cys::living_rules::{activation, give, is_rule};
use cys::pack::EnvGuard;
use std::path::{Path, PathBuf};

const MARK: &str = "The user's own line in the base.";
const OWN: &str = "A line in the department's own file.";

fn write(pack: &Path, rel: &str, text: &str) {
    let p = pack.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn rule_files() -> Vec<&'static str> {
    cys::pack::PACK_ALL.iter().map(|(rel, _)| *rel).filter(|rel| is_rule(rel)).collect()
}

/// Runs `then` in a window of a department without rule files; the living rules of the base are switched on as at its daemon's start.
fn in_a_linked_department(case: &str, then: impl Fn(&Path, &Path)) {
    let _one = tests::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    cys::living_rules::off_gate::ask_with(|| Ok(())); // whoever runs this test stands for him
    let home = std::env::temp_dir().join(format!("cys-linked-start-{case}-{}", std::process::id()));
    let (base, dept) = (home.join(".cys/pack"), home.join(".cys/pack-dept-x"));
    for (rel, text) in cys::pack::PACK_ALL {
        write(&base, rel, text);
        if !is_rule(rel) {
            write(&dept, rel, text);
        }
    }
    let soul = std::fs::read_to_string(base.join("soul.md")).unwrap();
    write(&base, "soul.md", &format!("{soul}\n{MARK}\n"));
    write(&base, ".pack-version", env!("CARGO_PKG_VERSION"));
    let _home = [EnvGuard::set("HOME", &home), EnvGuard::set("USERPROFILE", &home), EnvGuard::set(cys::pack::ENV_PACK_DIR, &dept)];
    activation::after_install(&base, env!("CARGO_PKG_VERSION"));
    assert!(base.join(cys::living_rules::APPROVED).exists(), "premise: the base is switched on");
    assert!(own_files(&dept).is_empty(), "premise: no rule files of its own");
    then(&base, &dept);
}

fn own_files(pack: &Path) -> Vec<&'static str> {
    rule_files().into_iter().filter(|rel| pack.join(rel).exists()).collect()
}

/// Every role, fresh and on its saved conversation: it starts, with this line in its rules and without that one.
fn every_seat_starts(when: &str, with: &str, without: &str) {
    for role in ["master", "cso", "worker-2", "reviewer-codex", "overseer"] {
        for resumed in [false, true] {
            let text = boot_directive_for(role, resumed, None).unwrap_or_else(|e| panic!("{when}: {role}, resumed: {resumed}, does not start: {e}"));
            assert!(text.contains(with), "{when}: {role}, resumed: {resumed}, starts without: {with}");
            assert!(!text.contains(without), "{when}: {role}, resumed: {resumed}, is given: {without}");
        }
    }
}

fn no_file_of_its_own(case: &str, off: impl Fn(&Path, &Path)) {
    in_a_linked_department(case, |base, dept| {
        off(base, dept);
        every_seat_starts(case, MARK, OWN);
        assert!(own_files(dept).is_empty(), "{case}: a start copied rule files into the department");
    });
}

#[test]
fn every_seat_of_a_linked_department_starts_and_comes_back() {
    no_file_of_its_own("all-on", |_, _| {});
}

#[test]
fn they_start_when_the_base_is_switched_off() {
    no_file_of_its_own("base-off", |base, _| activation::set(base, false, false).unwrap());
}

#[test]
fn they_start_when_the_department_is_switched_off() {
    no_file_of_its_own("dept-off", |_, dept| activation::set(dept, false, false).unwrap());
}

#[test]
fn they_start_when_the_machine_is_switched_off() {
    no_file_of_its_own("machine-off", |_, dept| activation::set(dept, true, false).unwrap());
}

#[test]
fn a_line_typed_into_the_base_while_it_is_off_reaches_the_seats_of_the_department() {
    in_a_linked_department("typed", |base, _| {
        activation::set(base, false, false).unwrap();
        let typed = "A line typed into the base while it was off.";
        let soul = std::fs::read_to_string(base.join("soul.md")).unwrap();
        write(base, "soul.md", &format!("{soul}{typed}\n"));
        every_seat_starts("typed", typed, OWN);
    });
}

/// The rule files that 0.15.1 shipped: what a department has that came from there straight to this version. No absolute rules, no
/// overseer's sheet.
const OF_0_15_1: [&str; 11] = [
    "directives/CEO_TEMPLATE.md",
    "directives/CSO_DIRECTIVE.md",
    "directives/MASTER_DIRECTIVE.md",
    "directives/RADIO_CONTRACT.md",
    "directives/REVIEWER_DIRECTIVE.md",
    "directives/ROUTE_CONTRACT.md",
    "directives/RSI_LEARNING_DIRECTIVE.md",
    "directives/WORKER_DIRECTIVE.md",
    "soul.md",
    "directives/VIBECODING_CONSTITUTION.md",
    "directives/VIBECODING_ENFORCEMENT.md",
];

fn some_files_of_its_own(case: &str, files: &[&str]) {
    in_a_linked_department(case, |base, dept| {
        for (rel, text) in cys::pack::PACK_ALL.iter().filter(|(rel, _)| files.contains(rel)) {
            write(dept, rel, &format!("{text}\n{OWN}\n"));
        }
        assert_eq!(own_files(dept).len(), files.len(), "premise");
        let before: Vec<String> = files.iter().map(|f| std::fs::read_to_string(dept.join(f)).unwrap()).collect();
        every_seat_starts(&format!("{case}, all on"), MARK, OWN);
        activation::set(base, false, false).unwrap();
        every_seat_starts(&format!("{case}, the base is off"), MARK, OWN);
        activation::set(base, false, true).unwrap();
        activation::set(dept, false, false).unwrap();
        every_seat_starts(&format!("{case}, the department is off"), MARK, OWN);
        let after: Vec<String> = files.iter().map(|f| std::fs::read_to_string(dept.join(f)).unwrap()).collect();
        assert!(before == after && own_files(dept).len() == files.len(), "{case}: the department's files were touched");
    });
}

#[test]
fn a_department_with_one_role_sheet_of_its_own_starts_on_the_whole_set_of_the_base() {
    some_files_of_its_own("one-sheet", &["directives/CSO_DIRECTIVE.md"]);
}

#[test]
fn a_department_with_only_a_soul_file_of_its_own_starts_on_the_whole_set_of_the_base() {
    some_files_of_its_own("only-soul", &["soul.md"]);
}

#[test]
fn a_department_from_0_15_1_starts_on_the_whole_set_of_the_base() {
    some_files_of_its_own("from-0151", &OF_0_15_1);
}

#[test]
fn a_department_that_lost_one_sheet_of_its_own_set_starts_on_the_whole_set_of_the_base() {
    let rest: Vec<&str> = rule_files().into_iter().filter(|rel| *rel != "directives/WORKER_DIRECTIVE.md").collect();
    some_files_of_its_own("lost-one", &rest);
}

/// Guard: a department that has the whole set, with a line of his in it, keeps to its own, whichever switch is off and with all on (0156-DEPTLINE).
#[test]
fn a_department_with_the_whole_set_of_its_own_keeps_to_it() {
    in_a_linked_department("own-set", |base, dept| {
        for (rel, text) in cys::pack::PACK_ALL.iter().filter(|(rel, _)| is_rule(rel)) {
            write(dept, rel, &if *rel == "soul.md" { format!("{text}\n{OWN}\n") } else { text.to_string() });
        }
        every_fresh_seat_reads_its_own("all on");
        activation::set(base, false, false).unwrap();
        every_fresh_seat_reads_its_own("the base is off");
        activation::set(base, false, true).unwrap();
        activation::set(dept, false, false).unwrap();
        every_fresh_seat_reads_its_own("the department is off");
    });
}

fn every_fresh_seat_reads_its_own(when: &str) {
    for role in ["master", "cso", "worker-2", "reviewer-codex", "overseer"] {
        let text = boot_directive_for(role, false, None).unwrap_or_else(|e| panic!("{when}: {role} does not start: {e}"));
        assert!(text.contains(OWN) && !text.contains(MARK), "{when}: {role} is not given the department's own set");
    }
}

/// A fresh seat with a role outside the standard ones (the heartbeat's scan-bot) is given the worker's rules, whichever switch is off.
#[test]
fn a_fresh_seat_of_no_standard_role_starts_on_the_workers_rules() {
    in_a_linked_department("scan-bot", |base, dept| {
        let starts = |when: &str| {
            let text = boot_directive_for("scan-bot", false, None).unwrap_or_else(|e| panic!("{when}: scan-bot does not start: {e}"));
            assert!(text.contains(MARK), "{when}: scan-bot is not given the base's rules");
            let worker = cys::living_rules::launch::launch_text("worker", dept).unwrap();
            assert!(text.contains(&worker), "{when}: scan-bot is not given the whole set of a worker");
        };
        starts("all on");
        activation::set(base, false, false).unwrap();
        starts("the base is off");
        activation::set(base, false, true).unwrap();
        activation::set(dept, false, false).unwrap();
        starts("the department is off");
        assert!(own_files(dept).is_empty(), "a start copied rule files into the department");
    });
}

/// The base is switched off, a line is typed into its soul file, the base is switched on: the line waits. No seat of a department gets it,
/// whatever the department's own switch says, and the start check compares the files the seats are given.
#[test]
fn a_line_that_waits_in_the_base_reaches_no_seat_of_a_department_that_is_switched_off() {
    in_a_linked_department("waits", |base, dept| {
        activation::set(base, false, false).unwrap();
        let waits = "A line nobody has approved.";
        let soul = std::fs::read_to_string(base.join("soul.md")).unwrap();
        write(base, "soul.md", &format!("{soul}{waits}\n"));
        activation::set(base, false, true).unwrap();
        assert!(std::fs::read_to_string(base.join("soul.md")).unwrap().contains(waits), "premise: it waits in the file");
        every_seat_starts("waits, the department is on", MARK, waits);
        activation::set(dept, false, false).unwrap();
        every_seat_starts("waits, the department is off", MARK, waits);
        let given = cys::living_rules::for_delivery(dept).unwrap();
        assert!(!given["soul.md"].contains(waits), "the hooks are given it");
        assert_eq!(cys::rules_approved::check(dept).state, "differs", "the start check looks at another version than the seats are given");
    });
}

/// Neither folder holds a whole set and a switch is off: no seat starts on a part. It says what is missing where, and the way out.
#[test]
fn no_seat_starts_on_a_part_when_the_base_has_lost_a_sheet_too() {
    in_a_linked_department("two-parts", |base, dept| {
        let (sheet, kept) = ("directives/WORKER_DIRECTIVE.md", "directives/CSO_DIRECTIVE.md");
        write(dept, kept, &std::fs::read_to_string(base.join(kept)).unwrap());
        activation::set(base, false, false).unwrap();
        let text = std::fs::read_to_string(base.join(sheet)).unwrap();
        std::fs::rename(base.join(sheet), base.join("moved-sheet")).unwrap();
        for role in ["master", "cso", "worker-2", "scan-bot"] {
            for resumed in [false, true] {
                let why = boot_directive_for(role, resumed, None).err().unwrap_or_else(|| panic!("{role}, resumed: {resumed}, starts on a part"));
                assert!(why.contains(sheet) && why.contains("soul.md") && why.contains("cys init-pack"), "{role}: {why}");
            }
        }
        assert!(boot_directive_for(MGRLOOP_RUN_ROLE, false, None).is_ok(), "the seat that reads only its own brief is refused");
        write(base, sheet, &text);
        every_seat_starts("two-parts, the sheet is back", MARK, OWN);
    });
}

/// One start of a seat as its hooks see it: the start hook has read the files and left its note, the part hooks have still to come.
struct Start {
    note: PathBuf,
    record: PathBuf,
}
impl Start {
    fn new(home: &Path, name: &str, role: &str) -> Start {
        let s = Start { note: home.join(format!("{name}.json")), record: home.join(format!("{name}.jsonl")) };
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        (1..=give::HOOKS).for_each(|n| give::sign_in(&s.note, &s.event("SessionStart"), n, at));
        assert!(rules_give::settle(&s.note, &s.event("SessionStart"), role), "{name}, premise: the hooks bring the rules");
        s
    }
    fn event(&self, name: &str) -> give::Input {
        let v = json!({"transcript_path": self.record, "hook_event_name": name, "source": "startup", "tool_input": {"command": "ls"}});
        give::Input::read(&v.to_string()).unwrap()
    }
    fn parts(&self) -> Vec<String> {
        (1..=give::HOOKS).map(|n| self.part(n)).collect()
    }
    fn part(&self, n: usize) -> String {
        rules_give::hand_out(&self.note, &self.event("SessionStart"), n)
    }
    /// the parts stand in the conversation, and the seat makes its first call six seconds later
    fn arrived(&self, parts: &[String]) -> give::Answer {
        let row = |t: &String| format!("{}\n", json!({"type": "attachment", "attachment": {"hookName": "SessionStart:startup", "content": [t]}}));
        std::fs::write(&self.record, parts.iter().filter(|t| !t.is_empty()).map(row).collect::<String>()).unwrap();
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        give::check(&self.note, &self.event("PreToolUse"), at + 6_000)
    }
    /// what `cys rules sheet` gives for every step
    fn sheets(&self) -> Vec<(String, String)> {
        let _ = rules_give::sheet_of(&self.note, "");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&self.note).unwrap()).unwrap();
        let ids = v["sheets"].as_array().unwrap().iter().map(|s| s[0].as_str().unwrap().to_string());
        ids.map(|id| (id.clone(), rules_give::sheet_of(&self.note, &id).unwrap())).collect()
    }
}

/// The switch of the base is turned after the start hook has read the files. From then on nothing goes out of the version that was in force
/// before, no part and no step's sheet; the seat gets every part of the one that is in force now. Both directions.
#[test]
fn the_switch_is_turned_between_the_start_hook_and_the_parts() {
    in_a_linked_department("between", |base, _| {
        let home = base.parent().unwrap();
        let typed = "A line nobody has approved.";
        let off = || {
            activation::set(base, false, false).unwrap();
            let soul = std::fs::read_to_string(base.join("soul.md")).unwrap();
            write(base, "soul.md", &format!("{soul}{typed}\n"));
        };
        let on = || activation::set(base, false, true).unwrap();
        let turned = |name: &str, turn: &dyn Fn()| {
            let old = Start::new(home, name, "worker");
            let mut got = vec![old.part(1)];
            turn();
            got.extend((2..=give::HOOKS).map(|n| old.part(n)));
            let new = Start::new(home, &format!("{name}-after"), "worker");
            let want = new.parts();
            assert!(got[0] != want[0] && !want[0].is_empty(), "{name}, premise: the first part differs");
            assert!(got[1..] == want[1..], "{name}: a part of the version before goes out");
            assert!(old.sheets() == new.sheets(), "{name}: a step's sheet of the version before goes out");
            assert!(old.arrived(&got).text.starts_with(want[0].trim_end()), "{name}: the first part does not come again");
            std::fs::read_to_string(&old.note).unwrap()
        };
        assert!(turned("switched-off", &off).contains(typed), "off: the files as they stand");
        assert!(!turned("switched-on", &on).contains(typed), "on: a line nobody has approved reaches a seat");
    });
}

/// A seat that has its whole start already gets no second one. A line nobody has approved does not go out later either, in the sheet of a step.
#[test]
fn a_running_seat_gets_no_sheet_that_nobody_has_approved() {
    in_a_linked_department("running", |base, _| {
        let (home, sheet, typed) = (base.parent().unwrap(), "directives/MASTER_DIRECTIVE.md", "A line nobody has approved.");
        // the word of the machine written by hand: the living text stays on the disk, and the seats read the files as they stand
        write(home, "living-rules", "off\n");
        let text = std::fs::read_to_string(base.join(sheet)).unwrap();
        write(base, sheet, &text.replacen("<!-- moment: team -->\n", &format!("<!-- moment: team -->\n{typed}\n"), 1));
        let seat = Start::new(home, "running", "master");
        let mut got = seat.parts();
        // what is more than the four hooks bring comes with the first calls
        while let Some(more) = Some(seat.arrived(&got).text).filter(|t| !t.is_empty()) {
            assert!(got.len() < 40, "the start never ends");
            got.push(more);
        }
        assert!(seat.sheets().iter().any(|(_, t)| t.contains(typed)), "premise: it stands in the sheet of a step");
        activation::set(base, true, true).unwrap();
        let approved = Start::new(home, "running-after", "master").sheets();
        assert!(!approved.iter().any(|(_, t)| t.contains(typed)), "premise: it waits");
        assert!(seat.sheets() == approved, "a sheet nobody has approved goes out");
        assert!(seat.arrived(&got).text.is_empty(), "the start comes a second time");
    });
}
