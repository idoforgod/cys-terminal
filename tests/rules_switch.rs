//! `cys rules off` and `cys rules on` as a user runs them, on a scratch home. Whatever he does in between: with the switch on the living
//! rules are in force, and no line of his is lost. No live pack, no daemon; the first switch-on is the call the daemon makes at its start.
use cys::living_rules::{activation, active, is_rule, launch, own, Files, APPROVED};
use std::path::{Path, PathBuf};
use std::process::Command;
#[path = "support/his_terminal.rs"]
mod his_terminal;
#[path = "support/machine_switch.rs"]
mod machine_switch;

const SOUL: &str = "soul.md";
const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
const ABSOLUTE: &str = "directives/ABSOLUTE_RULES.md";
const TEAM: &str = "directives/OUR_TEAM.md";

/// A home whose base pack holds the shipped rule files, `own` behind the soul file, and the living rules switched on as at a daemon's start.
fn switched_on(case: &str, own: &str) -> (PathBuf, PathBuf) {
    let (home, base) = shipped(case);
    edit(&base, SOUL, |t| t + own);
    activation::after_install(&base, "0.15.6");
    assert_eq!(state(&home, &base), "approved", "premise: switched on");
    (home, base)
}

fn shipped(case: &str) -> (PathBuf, PathBuf) {
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("rules-switch-{case}-{}", std::process::id()));
    let base = home.join(".cys/pack");
    machine_switch::unset(&home);
    std::fs::create_dir_all(base.join("directives")).unwrap();
    for (file, text) in cys::pack::PACK_ALL.iter().filter(|(file, _)| is_rule(file)) {
        std::fs::write(base.join(file), text).unwrap();
    }
    std::fs::write(base.join(".pack-version"), "0.15.6").unwrap();
    (home, base)
}

fn edit(pack: &Path, file: &str, change: impl Fn(String) -> String) {
    let text = std::fs::read_to_string(pack.join(file)).unwrap();
    std::fs::write(pack.join(file), change(text)).unwrap();
}

/// `cys rules ...` in a window of this pack: did it end well, and what it said.
fn rules(home: &Path, pack: &Path, args: &[&str]) -> (bool, String) {
    let mut run = Command::new(env!("CARGO_BIN_EXE_cys"));
    for (name, _) in std::env::vars_os() {
        if ["CYS", "JAVIS", "AITERM"].iter().any(|p| name.to_string_lossy().starts_with(p)) {
            run.env_remove(name);
        }
    }
    let out = run
        .arg("rules")
        .args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", home.join("local"))
        .env("CYS_PACK_DIR", pack)
        .env("CYS_SOCKET", home.join("no-daemon.sock"))
        .env("CYS_NO_AUTOSTART", "1");
    let (code, said) = his_terminal::run(out);
    (code == 0, said)
}

fn switch(home: &Path, pack: &Path, word: &str) {
    let (well, said) = rules(home, pack, &[word]);
    assert!(well, "cys rules {word}: {said}");
}

/// What the start check hears: "approved", "differs", "no-list" or "unreadable".
fn state(home: &Path, pack: &Path) -> String {
    let (_, said) = rules(home, pack, &["check", "--json"]);
    let said: serde_json::Value = serde_json::from_str(said.trim()).unwrap_or_else(|e| panic!("{e}: {said}"));
    said["state"].as_str().unwrap().to_string()
}

fn list(pack: &Path) -> String {
    std::fs::read_to_string(pack.join(APPROVED)).unwrap()
}

/// The sums of the version in force, as the list holds them.
fn sums_listed(pack: &Path) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(&list(pack)).unwrap()["files"].clone()
}

fn in_force(home: &Path, pack: &Path, living: &Files) {
    let now = active(pack).unwrap();
    let other: Vec<&String> = living.keys().chain(now.keys()).filter(|f| now.get(*f) != living.get(*f)).collect();
    assert!(other.is_empty(), "the switch is on, and these are not the living rules: {other:?}");
    assert_eq!(state(home, pack), "approved");
}

/// Every text below this folder, for the question whether one is kept somewhere.
fn kept(dir: &Path, text: &str) -> bool {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).any(|p| {
        if p.is_dir() { kept(&p, text) } else { std::fs::read_to_string(&p).is_ok_and(|t| t == text) }
    })
}

#[test]
fn off_then_on_puts_the_living_rules_back_in_force() {
    let (home, base) = switched_on("again", "The user's first line.\n");
    let dept = base.with_file_name("pack-dept-x");
    std::fs::create_dir_all(&dept).unwrap();
    let living = active(&base).unwrap();
    for round in 1..=2 {
        switch(&home, &base, "off");
        assert_ne!(active(&base).unwrap(), living, "premise: the first rule files are back, round {round}");
        assert_eq!((state(&home, &base).as_str(), state(&home, &dept).as_str()), ("no-list", "no-list"), "switched off is no alarm, round {round}");
        switch(&home, &base, "on");
        in_force(&home, &base, &living);
        assert_eq!(state(&home, &dept), "approved", "its department, round {round}");
    }
    let before = list(&base);
    switch(&home, &base, "on");
    activation::after_install(&base, "0.15.6");
    in_force(&home, &base, &living);
    assert_eq!(list(&base), before, "on twice, or a daemon's start after it, makes no new version");
}

/// Any seat can type `cys rules off`, a line and `cys rules on`. The line is kept where he typed it and waits for him; in force is the version from before.
#[test]
fn what_was_typed_while_it_was_off_stays_in_the_files_and_waits() {
    let (home, base) = switched_on("typed", "The user's first line.\nHis second line.\n");
    let (living, approved) = (active(&base).unwrap(), sums_listed(&base));
    switch(&home, &base, "off");
    edit(&base, SOUL, |t| t.replace("The user's first line.\n", "The user's first line, changed.\n"));
    edit(&base, MASTER, |t| t + "Typed while it was off.\n");
    std::fs::write(base.join(TEAM), "A file of his own.\n").unwrap();
    let typed = active(&base).unwrap();

    let (well, said) = rules(&home, &base, &["on"]);
    assert!(well, "{said}");
    assert_eq!(sums_listed(&base), approved, "the list holds something nobody has approved");
    assert_eq!(state(&home, &base), "differs");
    for (file, lines) in [(SOUL, "1줄 추가, 1줄 빠짐"), (MASTER, "1줄 추가, 0줄 빠짐"), (TEAM, "1줄 추가, 0줄 빠짐")] {
        assert!(said.lines().any(|l| l.replace('\\', "/").contains(file) && l.contains(lines)), "{file}, {lines}: {said}");
    }
    let start = launch::launch_text("master", &base).expect("the living rules are on");
    assert!(start.contains("The user's first line."), "the approved line does not reach the head");
    assert!(!start.contains("Typed while it was off.") && !start.contains("The user's first line, changed."), "in force without his word");

    let now = active(&base).unwrap();
    assert_eq!(now[MASTER], format!("{}Typed while it was off.\n", living[MASTER]), "behind the living text, and nothing else");
    assert!(now[SOUL].contains("The user's first line, changed.\n") && now[SOUL].contains("His second line.\n"), "{}", now[SOUL]);
    assert!(!now[SOUL].contains("The user's first line.\n"), "the line he replaced stands beside the new one");
    assert_eq!(now.get(TEAM), typed.get(TEAM), "a file of his own");
    for (file, text) in &typed {
        assert!(kept(&base.join("round/_archive"), text), "{file} as he left it is kept nowhere");
    }
    let was = list(&base);
    switch(&home, &base, "on");
    assert!(list(&base) == was && active(&base).unwrap() == now, "on twice is once");
}

/// Two files wait for his word when he switches off, just the two by which a living set is known. `off` leaves them as they stand, and
/// the next `on` took that mixed set for the living one: the switch said on, and the other seats worked by the old rules.
fn two_files_waited_at_the_off(taken_out: bool) {
    let (home, base) = switched_on(&format!("mixed-{taken_out}"), "");
    let (living, approved) = (active(&base).unwrap(), sums_listed(&base));
    for file in [ABSOLUTE, MASTER] {
        edit(&base, file, |t| t + "Typed, not approved.\n");
    }
    switch(&home, &base, "off");
    assert_ne!(active(&base).unwrap()[SOUL], living[SOUL], "premise: the first soul file is back");
    if taken_out {
        for file in [ABSOLUTE, MASTER] {
            std::fs::write(base.join(file), &living[file]).unwrap();
        }
        switch(&home, &base, "off");
    }
    switch(&home, &base, "on");
    assert_eq!(sums_listed(&base), approved, "the switch is on, and another set is listed (taken out: {taken_out})");
    let now = active(&base).unwrap();
    for (file, text) in &living {
        let waits = !taken_out && [ABSOLUTE, MASTER].contains(&file.as_str());
        let want = if waits { format!("{text}Typed, not approved.\n") } else { text.clone() };
        assert!(now[file] == want, "{file} is not the living text (taken out: {taken_out})");
    }
}

#[test]
fn on_brings_every_rule_file_back_when_two_files_waited_at_the_off() {
    two_files_waited_at_the_off(false)
}

/// He takes his two lines out and types `off` once more: now the first rule files are listed, and the mixed set stands behind them.
#[test]
fn on_does_not_stop_at_the_mixed_set_of_an_earlier_off() {
    two_files_waited_at_the_off(true)
}

/// His word for the text of a file as it stands, as `cys rules approve` hands it on.
fn approve(pack: &Path, file: &str) {
    let text_sha256 = cys::pack::content_hash_pub(&std::fs::read_to_string(pack.join(file)).unwrap());
    let origin = own::Origin { token_sha256: "t".into(), prompt_digest: "p".into(), seat: 1, at: 1, by: "rules approve".into() };
    own::take_in(pack, &[own::Word { file: file.into(), text_sha256, origin }], &|| Ok(())).unwrap();
}

/// A line that waits stays in its file at the `off`; one that he had approved was gone from it.
#[test]
fn a_line_that_he_approved_stays_when_the_rules_go_off() {
    let (home, base) = switched_on("approved", "The user's first line.\n");
    let first = std::fs::read_to_string(base.join(SOUL)).unwrap();
    for line in ["He takes this one out again.\n", "His approved line.\n"] {
        edit(&base, SOUL, |t| t + line);
        approve(&base, SOUL);
    }
    edit(&base, SOUL, |t| t.replace("He takes this one out again.\n", ""));
    approve(&base, SOUL);
    let living = active(&base).unwrap();
    assert_eq!(living[SOUL], format!("{first}His approved line.\n"), "premise");
    for round in 1..=2 {
        switch(&home, &base, "off");
        let off = active(&base).unwrap();
        assert_ne!(off[MASTER], living[MASTER], "premise: the first rule files are back, round {round}");
        for (line, times) in [("The user's first line.", 1), ("His approved line.", 1), ("He takes this one out again.", 0)] {
            assert_eq!(off[SOUL].lines().filter(|l| *l == line).count(), times, "{line} round {round}");
        }
        switch(&home, &base, "on");
        in_force(&home, &base, &living);
    }
}

/// He takes the approved line out while the rules are off. It does not come back unsaid at the `on`: it waits for his word, as a line of his
/// from before the switch-over does. The same where the way back was an `undo` right after an `on`.
#[test]
fn an_approved_line_taken_out_while_it_was_off_waits_at_the_on() {
    for back in ["off", "undo"] {
        let (home, base) = switched_on(&format!("taken-out-{back}"), "");
        edit(&base, SOUL, |t| t + "His approved line.\n");
        approve(&base, SOUL);
        let (living, listed) = (active(&base).unwrap(), sums_listed(&base));
        if back == "undo" {
            switch(&home, &base, "off");
            switch(&home, &base, "on");
        }
        switch(&home, &base, back);
        edit(&base, SOUL, |t| t.replace("His approved line.\n", ""));
        let (well, said) = rules(&home, &base, &["on"]);
        assert!(well && said.contains("soul.md: 0줄 추가, 1줄 빠짐"), "{back}: nothing says that a line waits: {said}");
        assert_eq!(std::fs::read_to_string(base.join(SOUL)).unwrap(), living[SOUL].replace("His approved line.\n", ""), "{back}");
        assert_eq!(sums_listed(&base), listed, "{back}: approved is what was approved");
    }
}

/// Not his: a line of ours that he only moved, in one approval or cut in one and put back in the next. Nor does a line come twice that the
/// first file holds anyway.
#[test]
fn a_line_of_ours_that_he_moved_does_not_come_into_the_first_file() {
    let (home, base) = switched_on("moved", "");
    let (living, first) = (active(&base).unwrap()[SOUL].clone(), cys::pack::PACK_ALL.iter().find(|(file, _)| *file == SOUL).unwrap().1);
    let only = |a: &str, b: &str| -> Vec<String> {
        let once = |l: &str| l.len() > 40 && a.lines().filter(|x| *x == l).count() == 1 && !b.lines().any(|x| x == l);
        a.lines().filter(|l| once(l)).map(|l| format!("{l}\n")).collect()
    };
    let (ours, old) = (only(&living, first), only(first, &living));
    let (at_once, in_two, old) = (ours[ours.len() - 1].as_str(), ours[ours.len() - 2].as_str(), old[0].as_str());
    edit(&base, SOUL, |t| t.replace(at_once, "").replace(in_two, "") + at_once + old);
    approve(&base, SOUL);
    edit(&base, SOUL, |t| t + in_two);
    approve(&base, SOUL);
    switch(&home, &base, "off");
    let off = std::fs::read_to_string(base.join(SOUL)).unwrap();
    for (line, times) in [(at_once, 0), (in_two, 0), (old, 1)] {
        assert_eq!(off.matches(line).count(), times, "{line}");
    }
    assert!(off == first, "nothing of his is in it, so it is the first file, byte for byte");
}

/// `undo` takes back the last approval, as before: its line goes, the one approved before it stays.
#[test]
fn undo_takes_back_the_last_approval_and_only_that() {
    let (home, base) = switched_on("undo-approval", "");
    let first = std::fs::read_to_string(base.join(SOUL)).unwrap();
    for line in ["Approved first.\n", "Approved second.\n"] {
        edit(&base, SOUL, |t| t + line);
        approve(&base, SOUL);
    }
    switch(&home, &base, "undo");
    assert_eq!(std::fs::read_to_string(base.join(SOUL)).unwrap(), first + "Approved first.\n");
    assert_eq!(state(&home, &base), "approved");
}

#[test]
fn undo_and_on_never_leave_the_old_rules_in_force() {
    let (home, base) = switched_on("undo", "");
    let living = active(&base).unwrap();
    // undo of the first switch-on switches off; on brings the living rules back
    switch(&home, &base, "undo");
    assert_eq!(state(&home, &base), "no-list", "premise: undone to the first rule files, switched off");
    let first = active(&base).unwrap();
    switch(&home, &base, "on");
    in_force(&home, &base, &living);
    // undo of that on goes back to where he was: the first rule files, switched off
    switch(&home, &base, "undo");
    assert_eq!((active(&base).unwrap() == first, state(&home, &base).as_str()), (true, "no-list"));
}

#[test]
fn on_without_an_off_before_does_what_it_did() {
    let (home, base) = shipped("plain");
    let before = active(&base).unwrap();
    switch(&home, &base, "on");
    assert!(active(&base).unwrap() == before && !base.join(APPROVED).exists(), "the daemon's next start switches the rules on, not this command");
    // switched off by the word alone: the living text never left the disk
    activation::after_install(&base, "0.15.6");
    let (living, was) = (active(&base).unwrap(), list(&base));
    std::fs::write(base.join(".living-rules"), "off\n").unwrap();
    switch(&home, &base, "on");
    in_force(&home, &base, &living);
    assert_eq!(list(&base), was);
}

#[test]
fn a_rule_file_deleted_while_it_was_off_is_named_and_nothing_changes() {
    let (home, base) = switched_on("lost", "");
    switch(&home, &base, "off");
    let (before, was) = (active(&base).unwrap(), list(&base));
    for (file, aside) in [(MASTER, home.join("moved-1.md")), (SOUL, home.join("moved-2.md"))] {
        std::fs::rename(base.join(file), &aside).unwrap();
        let (well, said) = rules(&home, &base, &["on"]);
        assert!(!well && said.contains(file) && said.contains("cys init-pack"), "{file}: {said}");
        assert!(list(&base) == was && state(&home, &base) == "no-list" && !base.join(file).exists(), "{file}");
        std::fs::rename(&aside, base.join(file)).unwrap();
        assert!(active(&base).unwrap() == before, "{file}: another file was changed");
    }
}

/// The switch of the machine brings the first rule files back, and a line goes into those. After `on` the living text stands there again and
/// his line waits behind it. Both ways back.
#[test]
fn a_line_typed_while_the_machine_was_off_waits_after_on() {
    for (case, on) in [("machine-on", &["on", "--machine"][..]), ("pack-on", &["on"][..])] {
        let (home, base) = switched_on(case, "");
        let living = active(&base).unwrap();
        let (well, said) = rules(&home, &base, &["off", "--machine"]);
        assert!(well && state(&home, &base) == "no-list", "premise, {case}: {said}");
        let typed = "Typed while the machine was off.";
        edit(&base, SOUL, |t| t + typed + "\n");
        let (well, said) = rules(&home, &base, on);
        assert!(well, "{case}: {said}");
        assert_eq!(sums_listed(&base), serde_json::json!(cys::living_rules::sums(&living)), "{case}: another version than the living one is in force");
        assert_eq!(state(&home, &base), "differs", "{case}");
        assert!(said.lines().any(|l| l.contains(SOUL) && l.contains("1줄 추가, 0줄 빠짐")), "{case}: {said}");
        let start = launch::launch_text("worker", &base).expect("the living rules are on");
        assert!(!start.contains(typed), "{case}: in force without his word");
        let mut waits = living.clone();
        waits.insert(SOUL.into(), format!("{}{typed}\n", living[SOUL]));
        assert!(active(&base).unwrap() == waits, "{case}: something else than his one line differs");
    }
}

const WORD: &str = ".living-rules";

/// The rule files of this pack as they stand in its own folder, whoever its seats read.
fn on_disk(pack: &Path) -> Files {
    let rule = |file: &&str| is_rule(file) && pack.join(file).exists();
    cys::pack::PACK_ALL.iter().map(|(file, _)| *file).filter(rule).map(|f| (f.to_string(), std::fs::read_to_string(pack.join(f)).unwrap())).collect()
}

/// A pack that was switched over, with its rule files from before and the living ones.
struct Over {
    pack: PathBuf,
    first: Files,
    living: Files,
}

/// A base and a department that were both switched over for themselves, as lanes that start at the same moment are, each with a line of the
/// user's. Neither has a word of its own: both follow the switch of the machine.
fn two_packs(case: &str) -> (PathBuf, Over, Over) {
    let (home, base) = shipped(case);
    let dept = base.with_file_name("pack-dept-x");
    std::fs::rename(shipped(&format!("{case}-own")).1, &dept).unwrap();
    std::fs::write(base.join(WORD), "off\n").unwrap();
    let over = |pack: &Path, line: &str| {
        edit(pack, SOUL, |t| t + line);
        let first = on_disk(pack);
        std::fs::write(pack.join(WORD), "on\n").unwrap();
        activation::after_install(pack, "0.15.6");
        let living = on_disk(pack);
        assert!(living != first && pack.join(APPROVED).exists(), "premise: {} was switched over", pack.display());
        Over { pack: pack.to_owned(), first, living }
    };
    let dept = over(&dept, "The line of the department.\n");
    let base = over(&base, "The line of the base.\n");
    for one in [&base, &dept] {
        std::fs::remove_file(one.pack.join(WORD)).unwrap();
        assert_eq!(state(&home, &one.pack), "approved", "premise");
    }
    (home, base, dept)
}

fn is_back(one: &Over, when: &str) {
    let now = on_disk(&one.pack);
    let other: Vec<&String> = one.first.keys().chain(now.keys()).filter(|f| now.get(*f) != one.first.get(*f)).collect();
    assert!(other.is_empty(), "{when}: {} says off, and these are not its files from before: {other:?}", one.pack.display());
}

/// `off --machine` says off for every pack without a word of its own. Then every one of them has its files from before, a start of the
/// daemon leaves them so, and `on --machine` puts the living rules back, whole.
#[test]
fn off_for_the_machine_brings_back_every_pack_that_it_turns_off() {
    let (home, base, dept) = two_packs("machine-back");
    let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
    assert!(well && said.contains("Living rules off (machine off, pack unset)"), "{said}");
    for one in [&base, &dept] {
        is_back(one, "after off --machine");
        assert_eq!(state(&home, &one.pack), "no-list");
        activation::after_install(&one.pack, "0.15.6");
        is_back(one, "after the next start of the daemon");
    }
    let (well, said) = rules(&home, &base.pack, &["on", "--machine"]);
    assert!(well, "{said}");
    for one in [&base, &dept] {
        assert!(on_disk(&one.pack) == one.living, "{}: `on` has not brought the living rules back whole", one.pack.display());
        assert_eq!(state(&home, &one.pack), "approved");
    }
}

/// The word of the machine says off already, written by hand or by a version that changed no file with it: `off` in the lane still means off.
#[test]
fn off_in_a_lane_goes_back_when_the_machine_is_off_already() {
    let (home, base, dept) = two_packs("lane-after");
    std::fs::write(machine_switch::at(&home), "off\n").unwrap();
    switch(&home, &dept.pack, "off");
    is_back(&dept, "after off in the lane");
    assert!(on_disk(&base.pack) == base.living, "the base was not asked");
    switch(&home, &base.pack, "off");
    is_back(&base, "after off in the base");
    // typed once more there is nothing left to do
    let was = list(&base.pack);
    switch(&home, &base.pack, "off");
    is_back(&base, "after a second off");
    assert_eq!(list(&base.pack), was, "a second `off` made a new version");
}

/// The word says off already and nobody can tell which version is listed here: its archive is gone and a file differs from the list. Then
/// `off` does not say off. It says why, and changes nothing.
#[test]
fn off_is_not_said_where_nobody_can_tell_what_is_listed() {
    let (home, base) = switched_on("cannot-tell", "");
    std::fs::write(machine_switch::at(&home), "off\n").unwrap();
    let listed: serde_json::Value = serde_json::from_str(&list(&base)).unwrap();
    let archive = base.join("round/_archive");
    std::fs::rename(archive.join(format!("rules-{}", listed["version"].as_str().unwrap())), archive.join("moved-away")).unwrap();
    edit(&base, SOUL, |t| t + "Typed since.\n");
    let was = on_disk(&base);
    for words in [&["off"][..], &["off", "--machine"]] {
        let (well, said) = rules(&home, &base, words);
        assert!(!well && !said.contains("Living rules off"), "{words:?} says off over living files: {said}");
        assert!(said.contains("보관본"), "{words:?} gives no reason: {said}");
        assert!(on_disk(&base) == was, "{words:?} changed a file");
    }
}

#[test]
fn a_pack_with_its_own_on_stays_on_and_is_named() {
    let (home, base, dept) = two_packs("own-on");
    std::fs::write(dept.pack.join(WORD), "on\n").unwrap();
    let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
    assert!(well, "{said}");
    is_back(&base, "after off --machine");
    assert!(on_disk(&dept.pack) == dept.living && state(&home, &dept.pack) == "approved", "its own word says on");
    let path = dept.pack.display().to_string();
    assert!(said.lines().any(|l| l.contains(&path) && l.contains("cys rules off")), "the pack that stays on is not named: {said}");
    let (_, said) = rules(&home, &dept.pack, &["off"]);
    assert!(!said.contains("그대로 켜져"), "nothing is on any more: {said}");
}

/// One pack cannot be written: the others are back, the answer is no plain "off", and the one command it names finishes.
#[cfg(unix)]
#[test]
fn a_pack_that_cannot_go_back_is_named_and_does_not_hold_up_the_others() {
    use std::os::unix::fs::PermissionsExt;
    let may = |pack: &Path, mode: u32| std::fs::set_permissions(pack.join("directives"), std::fs::Permissions::from_mode(mode)).unwrap();
    for stuck_base in [false, true] {
        let (home, base, dept) = two_packs(if stuck_base { "stuck-base" } else { "stuck-dept" });
        let (stuck, other) = if stuck_base { (&base, &dept) } else { (&dept, &base) };
        may(&stuck.pack, 0o555);
        let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
        may(&stuck.pack, 0o755);
        let path = format!("{}:", stuck.pack.display());
        assert!(!well && said.contains(&path) && said.contains("cys rules off"), "not named, or no command: {said}");
        assert!(!said.contains("Living rules off") && !said.contains(&format!("{}:", other.pack.display())), "{said}");
        is_back(other, "beside a pack that cannot be written");
        switch(&home, &stuck.pack, "off");
        is_back(stuck, "after the command that the answer names");
    }
}

/// Nobody can read whether a pack has a word of its own: that is not "it has one". It is named with the reason, the others are back, and the
/// command that the answer names finishes.
#[test]
fn a_pack_whose_own_word_cannot_be_read_is_named() {
    let (home, base, dept) = two_packs("word-damaged");
    std::fs::write(dept.pack.join(WORD), "maybe\n").unwrap();
    let mut cases = vec![(home, base, dept, "damaged")];
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let (home, base, dept) = two_packs("word-shut");
        std::fs::set_permissions(&dept.pack, std::fs::Permissions::from_mode(0o000)).unwrap();
        cases.push((home, base, dept, "a folder that cannot be read"));
    }
    for (home, base, dept, case) in cases {
        let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
        #[cfg(unix)]
        std::fs::set_permissions(&dept.pack, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(!well && !said.contains("Living rules off"), "{case}: says off over living files: {said}");
        assert!(said.contains(&format!("{}:", dept.pack.display())) && said.contains(WORD), "{case}: not named, or no reason: {said}");
        is_back(&base, "beside a pack that cannot be read");
        assert!(on_disk(&dept.pack) == dept.living, "{case}: a file changed");
        switch(&home, &dept.pack, "off");
        is_back(&dept, "after the command that the answer names");
    }
}

/// Somebody cleaned up round/_archive: the first rule files are gone with it, and the list still names the living ones, or cannot be read.
/// Then nobody says off. A pack without a list never went over and is not asked.
#[test]
fn without_the_archive_off_is_not_said() {
    let (home, base, dept) = two_packs("no-archive");
    let (archive, aside, list_at) = (dept.pack.join("round/_archive"), home.join("archive-aside"), dept.pack.join(APPROVED));
    std::fs::rename(&archive, &aside).unwrap();
    let whole = list(&dept.pack);
    for text in [whole.as_str(), "{"] {
        std::fs::write(&list_at, text).unwrap();
        let (well, said) = rules(&home, &dept.pack, &["off"]);
        assert!(!well && !said.contains("Living rules off"), "says off over living files: {said}");
        assert!(said.contains("round/_archive") || text == "{", "what is missing is not said: {said}");
        assert!(said.contains("규칙은 그대로 켜져 있습니다"), "that the rules are still on is not said: {said}");
        assert!(!dept.pack.join(WORD).exists() && on_disk(&dept.pack) == dept.living, "something changed");
    }
    std::fs::write(&list_at, &whole).unwrap();
    let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
    assert!(!well && said.contains(&format!("{}:", dept.pack.display())) && said.contains("round/_archive"), "{said}");
    is_back(&base, "beside a pack without its archive");
    // the archive is there again, but for the note of the last good version: that is enough to go back
    std::fs::create_dir_all(archive.parent().unwrap()).unwrap();
    if archive.exists() {
        std::fs::rename(&archive, home.join("archive-new")).unwrap();
    }
    std::fs::rename(&aside, &archive).unwrap();
    std::fs::rename(archive.join("rules-last-good.json"), home.join("note-aside")).unwrap();
    switch(&home, &dept.pack, "off");
    is_back(&dept, "with its archive again");

    let (home, base, dept) = two_packs("no-list");
    std::fs::rename(dept.pack.join("round/_archive"), home.join("archive-aside")).unwrap();
    std::fs::rename(dept.pack.join(APPROVED), home.join("list-aside")).unwrap();
    let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
    assert!(well, "a pack that never went over held it up: {said}");
    is_back(&base, "beside a pack that never went over");
}

/// One pack is stuck: the packs that stay on by their own word, and the text that was waiting and is in force now, are named all the same.
#[cfg(unix)]
#[test]
fn a_stuck_pack_does_not_keep_the_others_from_being_named() {
    use std::os::unix::fs::PermissionsExt;
    let (home, base, dept) = two_packs("stuck-and-on");
    std::fs::write(dept.pack.join(WORD), "on\n").unwrap();
    edit(&base.pack, SOUL, |t| t + "This line waits.\n");
    let may = |mode: u32| std::fs::set_permissions(base.pack.join("directives"), std::fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
    may(0o755);
    assert!(!well && said.contains(&format!("{}:", base.pack.display())), "premise: the base is stuck: {said}");
    let path = dept.pack.display().to_string();
    assert!(said.lines().any(|l| l.contains(&path) && l.contains("그대로 켜져") && l.contains("cys rules off")), "the pack that stays on is not named: {said}");
    assert!(said.contains("승인을 기다리던 내용") && said.contains("This line waits."), "what is in force now is not named: {said}");
}

/// Ended between two packs: the first is back, the word still says on. Typed again the command finishes and leaves the first one alone.
#[test]
fn an_off_for_the_machine_that_broke_off_between_two_packs_is_simply_typed_again() {
    let (home, base, dept) = two_packs("between");
    switch(&home, &base.pack, "off");
    std::fs::remove_file(base.pack.join(WORD)).unwrap();
    is_back(&base, "premise: the first pack");
    let was = list(&base.pack);
    let (well, said) = rules(&home, &base.pack, &["off", "--machine"]);
    assert!(well, "{said}");
    is_back(&base, "after the second try");
    is_back(&dept, "after the second try");
    assert_eq!(list(&base.pack), was, "the pack that was back already got a new version");
}

/// Control: with every switch on, a file changed by hand is no approved version, and no `on` makes it one.
#[test]
fn a_line_typed_while_the_rules_are_on_is_named_not_taken_in() {
    let (home, base) = switched_on("while-on", "");
    let was = list(&base);
    edit(&base, SOUL, |t| t + "Typed while the rules were on.\n");
    switch(&home, &base, "on");
    assert_eq!((state(&home, &base).as_str(), list(&base) == was), ("differs", true));
}

/// A department that ran its own rules once and has lost a sheet since reads the base's: it holds up nobody's `on`.
#[test]
fn a_department_with_a_lost_sheet_does_not_hold_up_the_switch_of_the_machine() {
    let (home, base) = switched_on("lost-beside", "");
    let dept = base.with_file_name("pack-dept-x");
    let beside = shipped("lost-beside-own").1;
    std::fs::rename(&beside, &dept).unwrap();
    std::fs::write(base.join(".living-rules"), "off\n").unwrap();
    activation::after_install(&dept, "0.15.6");
    assert!(dept.join(APPROVED).exists(), "premise: the department ran its own rules");
    std::fs::rename(base.join(".living-rules"), home.join("moved-word")).unwrap();
    let (well, said) = rules(&home, &base, &["off", "--machine"]);
    assert!(well, "{said}");
    std::fs::rename(dept.join("directives/WORKER_DIRECTIVE.md"), home.join("moved-sheet.md")).unwrap();
    edit(&dept, SOUL, |t| t + "Typed in the department.\n");
    let left = std::fs::read_to_string(dept.join(SOUL)).unwrap();
    let (well, said) = rules(&home, &base, &["on", "--machine"]);
    assert!(well, "{said}");
    assert_eq!((state(&home, &base).as_str(), state(&home, &dept).as_str()), ("approved", "approved"));
    assert_eq!(std::fs::read_to_string(dept.join(SOUL)).unwrap(), left, "its own file was touched");
}

/// The files of a pack as they stand, to put a broken-off command back together.
fn copy_of(pack: &Path, files: &[&str]) -> Vec<(PathBuf, String)> {
    files.iter().map(|f| (pack.join(f), std::fs::read_to_string(pack.join(f)).unwrap())).collect()
}

/// `on` writes the rule files one after the other, then the pointer to the last good version, the list and the word. Ended in between, it is typed again.
#[test]
fn an_on_that_broke_off_between_two_files_is_simply_typed_again() {
    let (home, base) = switched_on("broke-off", "");
    let living = active(&base).unwrap();
    switch(&home, &base, "off");
    for file in [MASTER, SOUL] {
        edit(&base, file, |t| t + "Typed while it was off.\n");
    }
    let before = copy_of(&base, &[SOUL, "round/_archive/rules-last-good.json", APPROVED, ".living-rules"]);
    switch(&home, &base, "on");
    let whole = active(&base).unwrap();
    assert_eq!(whole[MASTER], format!("{}Typed while it was off.\n", living[MASTER]), "premise");
    for (path, text) in &before {
        std::fs::write(path, text).unwrap();
    }
    let half = active(&base).unwrap();
    assert!(half[MASTER] == whole[MASTER] && half[SOUL] != whole[SOUL], "premise: ended after the first file");
    switch(&home, &base, "on");
    let now = active(&base).unwrap();
    for file in [MASTER, SOUL] {
        assert_eq!(now[file].lines().count(), whole[file].lines().count(), "{file}: the living lines stand there twice");
    }
    assert!(now == whole && sums_listed(&base) == serde_json::json!(cys::living_rules::sums(&living)));
}

/// A department that ran its own rules reads the base's from the moment the base has its own again. A line in its own file is named then.
#[test]
fn a_line_in_a_file_of_the_department_that_no_seat_reads_any_more_is_named() {
    let (home, base) = switched_on("unread", "");
    let dept = base.with_file_name("pack-dept-x");
    std::fs::rename(shipped("unread-own").1, &dept).unwrap();
    std::fs::write(base.join(".living-rules"), "off\n").unwrap();
    activation::after_install(&dept, "0.15.6");
    assert!(dept.join(APPROVED).exists(), "premise: the department ran its own rules");
    switch(&home, &base, "on");
    let path = dept.join(SOUL).display().to_string();
    let (well, said) = rules(&home, &dept, &["status"]);
    assert!(well && !said.contains(&path), "nothing was typed there: {said}");
    edit(&dept, SOUL, |t| t + "Typed in the department.\n");
    let left = active(&base).unwrap();
    for (pack, args) in [(&dept, &["status"][..]), (&dept, &["on"][..]), (&base, &["on", "--machine"][..])] {
        let (well, said) = rules(&home, pack, args);
        let line = said.lines().find(|l| l.contains(&path)).unwrap_or_else(|| panic!("{args:?} does not name it: {said}"));
        assert!(well && line.starts_with("지금 쓰이지 않는 파일") && line.contains("1줄 추가, 0줄 빠짐"), "{args:?}: {said}");
    }
    let start = launch::launch_text("worker", &dept).expect("the living rules are on");
    assert!(!start.contains("Typed in the department.") && active(&base).unwrap() == left);
}

/// The same while the department is switched off and has lost a sheet: its seats read the base's then too.
#[test]
fn a_line_that_no_seat_reads_is_named_while_the_department_is_switched_off() {
    let (home, base) = switched_on("unread-off", "");
    let dept = base.with_file_name("pack-dept-x");
    std::fs::rename(shipped("unread-off-own").1, &dept).unwrap();
    std::fs::write(base.join(".living-rules"), "off\n").unwrap();
    activation::after_install(&dept, "0.15.6");
    assert!(dept.join(APPROVED).exists(), "premise: the department ran its own rules");
    switch(&home, &base, "on");
    switch(&home, &dept, "off");
    std::fs::rename(dept.join("directives/WORKER_DIRECTIVE.md"), home.join("moved-sheet.md")).unwrap();
    let (well, said) = rules(&home, &dept, &["status"]);
    let path = dept.join(SOUL).display().to_string();
    assert!(well && !said.contains(&path), "nothing was typed there: {said}");
    edit(&dept, SOUL, |t| t + "Typed in the department.\n");
    for (pack, args) in [(&dept, &["status"][..]), (&base, &["on", "--machine"][..])] {
        let (well, said) = rules(&home, pack, args);
        let line = said.lines().find(|l| l.contains(&path)).unwrap_or_else(|| panic!("{args:?} does not name it: {said}"));
        assert!(well && line.starts_with("지금 쓰이지 않는 파일") && line.contains("1줄 추가, 0줄 빠짐"), "{args:?}: {said}");
    }
    let start = launch::launch_text("worker", &dept).expect("its seats read the base's");
    assert!(!start.contains("Typed in the department."), "premise: that line reaches nobody");
}

/// A department beside a base that is switched on: it ran its own rules once and reads the base's now. With it, the version its list names.
fn beside_the_base(case: &str) -> (PathBuf, PathBuf, PathBuf, Files) {
    let (home, base) = switched_on(case, "");
    let dept = base.with_file_name("pack-dept-x");
    std::fs::rename(shipped(&format!("{case}-own")).1, &dept).unwrap();
    std::fs::write(base.join(".living-rules"), "off\n").unwrap();
    activation::after_install(&dept, "0.15.6");
    let living = active(&dept).unwrap();
    assert_eq!(sums_listed(&dept), serde_json::json!(cys::living_rules::sums(&living)), "premise: the department ran its own rules");
    switch(&home, &base, "on");
    (home, base, dept, living)
}

/// What he typed into a file of such a department is his: `off` leaves it there and takes the other files back to the first ones. The
/// list keeps the approved text of that file, so the next `on` finds it, and his line waits for his word.
#[test]
fn off_beside_the_base_leaves_what_he_typed_and_the_next_on_finds_the_approved_text() {
    let first = shipped("typed-beside-first").1;
    let (home, base, dept, living) = beside_the_base("typed-beside");
    let text = |pack: &Path, file: &str| std::fs::read_to_string(pack.join(file)).unwrap();
    assert_ne!(text(&first, MASTER), living[MASTER], "premise: `off` has a file to take back");
    edit(&dept, SOUL, |t| t + "Typed in the department.\n");
    let his = text(&dept, SOUL);

    switch(&home, &dept, "off");
    assert_eq!(text(&dept, SOUL), his, "his line is gone");
    assert_eq!(text(&dept, MASTER), text(&first, MASTER), "a file he never touched was not taken back");

    // the department goes its own way again
    switch(&home, &base, "off");
    switch(&home, &dept, "on");
    let mut now = living.clone();
    now.insert(SOUL.into(), his);
    assert!(active(&dept).unwrap() == now, "not the approved text with his line behind it");
    assert_eq!(sums_listed(&dept), serde_json::json!(cys::living_rules::sums(&living)), "the list holds something nobody has approved");
    assert_eq!(state(&home, &dept), "differs", "his line does not wait");
}

/// The same with a rule file that he deleted there: `off` goes through, the file stays away, and the list still knows its approved text.
#[test]
fn off_beside_the_base_goes_through_when_a_rule_file_was_deleted_by_hand() {
    const WORKER: &str = "directives/WORKER_DIRECTIVE.md";
    let (home, _, dept, living) = beside_the_base("deleted-beside");
    std::fs::rename(dept.join(WORKER), home.join("moved-sheet.md")).unwrap();
    switch(&home, &dept, "off");
    assert!(!dept.join(WORKER).exists(), "a file he took away came back");
    assert_eq!(sums_listed(&dept)[WORKER], serde_json::json!(cys::living_rules::sums(&living)[WORKER]));
}
