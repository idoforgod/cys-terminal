//! The hand-over between the pack install and the living rules (head 712, 2026-12-21; the faults: R6-RESULTS-719.md). The real install
//! writes the real pack into a scratch folder; no daemon, no seat.
//! (a) a second install of a version goes through after the look  (b) after an update the next release's lines arrive
//! (c) an update from 0.15.1 brings the rule files that release did not have  (d) a recorded deletion stays  (e) an edited file is not touched
//! (f) in a living set a missing file comes back like any other, and the seats keep the approved text
//! (g) `cys init-pack` goes through in a department whose base pack runs the living rules  (h) a file the base has lost does not stop it, and is named
use super::*;
use crate::repair::tombstones::{Tombstone, TombstoneKind};
use crate::repair::types::RepairId;
use pack::UpdateSources;

const V: &str = env!("CARGO_PKG_VERSION");
const M: &str = "directives/MASTER_DIRECTIVE.md";
const W: &str = "directives/WORKER_DIRECTIVE.md";
const ROUTE: &str = "directives/ROUTE_CONTRACT.md";
/// the rule files of the release tag v0.15.1, byte for byte
const OLD: &str = include_str!("old-0.15.1.json");
/// what 0.15.1 did not have yet
const CAME_LATER: [&str; 4] =
    ["directives/ABSOLUTE_RULES.md", "directives/ABSOLUTE_RULES_FULL.md", "directives/MASTER_13B_DETAIL.md", "directives/OVERSEER_DIRECTIVE.md"];

fn dir(case: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("handover-{case}-{}", std::process::id())).join("pack");
    fs::create_dir_all(&root).unwrap();
    root
}
fn items() -> Vec<(&'static str, &'static str)> {
    pack::PACK_ALL.iter().map(|(p, t)| (*p, *t)).collect()
}
/// what `cys init-pack` does to a pack that is there: the install in place, then the check that every shipped file stands
fn init_pack(root: &Path, src: &UpdateSources) -> Result<(), String> {
    pack::install_into_with(root.to_path_buf(), items(), false, V, false, false, pack::PackScope::Base, None, None, src)?;
    pack::verify_staging_with(root, &items(), &src.authorised_absent())
}
fn plain() -> UpdateSources {
    UpdateSources::none()
}
fn deleted(rel: &str) -> UpdateSources {
    let repair: RepairId = serde_json::from_value(serde_json::json!("R-1")).expect("repair id");
    let src = UpdateSources::none().with_tombstones(vec![Tombstone { rel: rel.into(), kind: TombstoneKind::File, repair }]);
    assert!(src.authorised_absent().contains(rel), "{rel} is a protected file: this test would measure nothing");
    src
}
fn old_pack(case: &str) -> (PathBuf, Files) {
    let doc: serde_json::Value = serde_json::from_str(OLD).unwrap();
    assert_eq!(doc["tag"], "v0.15.1");
    let files: Files = serde_json::from_value(doc["files"].clone()).unwrap();
    assert!(files.len() == 11 && files.keys().all(|p| is_rule(p)) && CAME_LATER.iter().all(|p| !files.contains_key(*p)));
    let root = dir(case);
    fs::create_dir_all(root.join("directives")).unwrap();
    for (p, t) in &files {
        fs::write(root.join(p), t).unwrap();
    }
    fs::write(root.join(".pack-version"), "0.15.1\n").unwrap();
    (root, files)
}
/// a new machine: the first install, the first start, the look one minute later
fn fresh(case: &str) -> PathBuf {
    let root = dir(case);
    init_pack(&root, &plain()).expect("the first install");
    activation::after_install(&root, V);
    current(&root).expect("the living rules are not on after the first start");
    renewal::keep_defaults(&root, V, &release::defaults()).expect("the look");
    root
}
fn handed(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(root.join("round/_incoming"))
        .map(|d| d.flatten().filter(|e| e.path().is_file()).map(|e| (e.file_name().to_string_lossy().into_owned(), fs::read(e.path()).unwrap())).collect())
        .unwrap_or_default()
}
fn program() -> &'static str {
    pack::PACK_ALL.iter().map(|(p, _)| *p).find(|p| p.starts_with("bin/") && p.ends_with(".py")).expect("a program in the pack")
}

#[test]
fn a_second_install_of_the_same_version_goes_through_after_the_look() {
    let root = fresh("second");
    let (before, kept) = (active(&root).unwrap(), handed(&root));
    assert!(!kept.is_empty(), "the look kept nothing: this test would measure nothing");
    // the reason somebody installs again: a program is gone, the version marker too
    fs::remove_file(root.join(program())).unwrap();
    fs::remove_file(root.join(".pack-version")).unwrap();
    for round in 1..=2 {
        init_pack(&root, &plain()).unwrap_or_else(|e| panic!("install {round} after the look: {e}"));
    }
    assert!(root.join(program()).is_file(), "the rest of the pack was skipped");
    assert_eq!(read(&root, ".pack-version").unwrap().trim(), V);
    assert_eq!(active(&root).unwrap(), before, "the living set moved");
    let after = handed(&root);
    assert!(kept.iter().all(|(n, b)| after.get(n) == Some(b)), "a file that stood there was written over");
}

#[test]
fn other_bytes_under_the_same_name_are_told_once_and_end_nothing() {
    let root = fresh("other");
    let rel = format!("round/_incoming/rules-{V}.json");
    let other = Files::from([(W.to_string(), "Another build's worker text\n".to_string())]);
    let other = serde_json::to_string(&Incoming { version: V.into(), files: sums(&other), text: other }).unwrap();
    fs::write(root.join(&rel), &other).unwrap();
    fs::remove_file(root.join(program())).unwrap();
    for _ in 0..2 {
        init_pack(&root, &plain()).expect("other bytes ended the install");
    }
    assert!(root.join(program()).is_file(), "the rest of the pack was skipped");
    assert_eq!(read(&root, &rel).unwrap(), other, "the file that stood there was written over");
    let told = read(&root, "round/_archive/rules-handover.json").expect("no record of the other bytes");
    assert!(told.contains(V) && told.contains(&pack::content_hash_pub(&other)), "{told}");
    // a hand-over that cannot be written at all ends nothing either
    let root = fresh("blocked");
    fs::rename(root.join("round/_incoming"), root.join("round/_incoming-old")).unwrap();
    fs::write(root.join("round/_incoming"), "a file where the folder should be").unwrap();
    fs::remove_file(root.join(program())).unwrap();
    init_pack(&root, &plain()).expect("a blocked hand-over ended the install");
    assert!(root.join(program()).is_file());
}

#[test]
fn b_after_an_update_the_next_releases_lines_arrive() {
    // an updated machine: the install hands over first, the look comes second
    let (root, _) = old_pack("next");
    for (p, t) in pack::PACK_ALL.iter().filter(|(p, _)| is_rule(p)) {
        fs::write(root.join(p), t).unwrap();
    }
    let own = "My own line: tea at four.";
    fs::write(root.join("soul.md"), format!("{}\n{own}\n", read(&root, "soul.md").unwrap())).unwrap();
    init_pack(&root, &plain()).expect("the update");
    assert!(!handed(&root).is_empty(), "the install handed nothing over: this test would measure nothing");
    activation::after_install(&root, V);
    current(&root).expect("the living rules are not on after the update");
    renewal::keep_defaults(&root, V, &release::defaults()).expect("the look");
    let mut next = release::defaults();
    let line = "- Close what you opened before you end a turn.";
    let text = next[W].replacen("## Your rules\n", &format!("## Your rules\n{line}\n"), 1);
    assert_ne!(text, next[W]);
    next.insert(W.into(), text);
    let step = renewal::upgrade(&root, "0.99.0", &next).unwrap();
    let now = active(&root).unwrap();
    assert!(now[W].contains(line), "the next release's line waits: {step:?}");
    assert!(now["soul.md"].contains(own), "the owner's own line is gone");
}

#[test]
fn c_an_update_from_0_15_1_brings_the_files_it_did_not_have() {
    let (root, old) = old_pack("from-0-15-1");
    init_pack(&root, &plain()).expect("init-pack on a 0.15.1 pack");
    for p in CAME_LATER {
        let shipped = items().into_iter().find(|(r, _)| *r == p).unwrap().1;
        assert_eq!(read(&root, p).as_deref(), Ok(shipped), "{p}");
    }
    for (p, t) in &old {
        assert_eq!(read(&root, p).as_ref(), Ok(t), "{p}: a file that stood there was touched");
    }
    assert_eq!(read(&root, ".pack-version").unwrap().trim(), V);
}

#[test]
fn c2_the_living_rules_start_on_a_pack_that_came_from_0_15_1() {
    let (root, old) = old_pack("start-0-15-1");
    init_pack(&root, &plain()).expect("init-pack on a 0.15.1 pack");
    activation::after_install(&root, V);
    let (_, _, r) = current(&root).unwrap_or_else(|e| panic!("no living rules after the update: {e}; {:?}", read(&root, "round/_archive/rules-activation.json")));
    let before = restore_source(&root, &r.previous.unwrap()).unwrap();
    assert!(old.iter().all(|(p, t)| before.get(p) == Some(t)), "the old set was not kept");
    init_pack(&root, &plain()).expect("init-pack again, with the living rules on");
}

#[test]
fn d_a_recorded_deletion_of_a_rule_file_stays() {
    let (root, _) = old_pack("deleted");
    fs::remove_file(root.join(ROUTE)).unwrap();
    init_pack(&root, &deleted(ROUTE)).expect("init-pack failed on a recorded deletion");
    assert!(!root.join(ROUTE).exists(), "a recorded deletion came back");
    assert!(CAME_LATER.iter().all(|p| root.join(p).is_file()), "a missing file without a record stayed away");
    // the record is taken back: the file comes again, like every other pack file
    init_pack(&root, &plain()).unwrap();
    assert!(root.join(ROUTE).is_file(), "a missing file without a record stayed away");
}

#[test]
fn e_an_edited_rule_file_keeps_its_bytes_through_all_of_it() {
    let (root, old) = old_pack("edited");
    let mine = format!("{}\r\nMy own rule, with my own line end.\r\n", old[W]);
    fs::write(root.join(W), &mine).unwrap();
    fs::remove_file(root.join(M)).unwrap();
    for src in [deleted(ROUTE), plain()] {
        init_pack(&root, &src).unwrap();
        assert_eq!(fs::read(root.join(W)).unwrap(), mine.as_bytes(), "an edited rule file was touched");
        assert!(!root.join(format!("{W}.new")).exists(), "a second rule file beside the edited one");
    }
    assert!(root.join(M).is_file());
}

#[test]
fn f_in_a_living_set_a_missing_file_comes_back_and_the_seats_keep_the_approved_text() {
    let root = fresh("living");
    let approved = for_delivery(&root).unwrap();
    fs::remove_file(root.join(W)).unwrap();
    init_pack(&root, &plain()).expect("init-pack on a living set with a file gone");
    assert!(root.join(W).is_file(), "a missing file without a record stayed away");
    assert_eq!(for_delivery(&root).unwrap(), approved, "the seats got another text than the approved one");
}

/// `cys init-pack` itself, without the hooks: the pack and its login folder are given the way the command finds them
fn command(root: &Path, login: &Path) -> Result<(usize, usize), String> {
    let _one = pack::PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _env = (pack::EnvGuard::set("CYS_PACK_DIR", root), pack::EnvGuard::set("CYS_CONFIG_DIR", login));
    pack::install_staged(false, None, false)
}
/// a department beside a base pack that runs the living rules, after its first install; its login folder is empty again
fn department(case: &str) -> (PathBuf, PathBuf, PathBuf) {
    let base = fresh(case);
    let (dept, login) = (base.with_file_name("pack-dept-one"), base.with_file_name("login"));
    command(&dept, &login).expect("the department's first install");
    assert!(linked(&dept, pack::PackScope::Dept) && !dept.join(W).exists(), "the department does not share the rules: this test would measure nothing");
    let router = login.join("CLAUDE.md");
    fs::remove_file(&router).expect("the first install sets the login folder up");
    (base, dept, router)
}

#[test]
fn g_init_pack_goes_through_in_a_linked_department() {
    let (_, dept, router) = department("dept");
    fs::remove_file(dept.join(program())).unwrap();
    command(&dept, router.parent().unwrap()).expect("init-pack in a department that shares its rules");
    assert!(dept.join(program()).is_file());
    assert!(router.is_file(), "the login folder was not set up");
    assert!(!dept.join(W).exists(), "the department got a rule copy of its own");
}

#[test]
fn g2_init_pack_goes_through_in_a_linked_department_from_0_15_1() {
    let (base, _, router) = department("dept-old");
    let (old_root, old) = old_pack("dept-old-lane");
    let dept = base.with_file_name("pack-dept-old");
    fs::rename(old_root, &dept).unwrap();
    command(&dept, router.parent().unwrap()).expect("init-pack in a 0.15.1 department that shares its rules");
    assert!(router.is_file(), "the login folder was not set up");
    assert!(old.iter().all(|(p, t)| read(&dept, p).as_ref() == Ok(t)), "a file that stood there was touched");
}

/// The base's own update puts such a file back; a department cannot, and is not stopped by it.
#[test]
fn h_a_file_the_base_has_lost_does_not_stop_a_linked_department() {
    let (base, dept, router) = department("dept-hole");
    fs::remove_file(base.join(ROUTE)).unwrap();
    command(&dept, router.parent().unwrap()).expect("init-pack in a department whose base has lost a rule file");
    assert!(router.is_file(), "the login folder was not set up");
    assert!(!dept.join(ROUTE).exists() && !dept.join(W).exists(), "the department got a rule copy of its own");
    assert!(!base.join(ROUTE).exists(), "a department wrote into the base");
    let line = base_lacks(&dept, pack::PackScope::Dept).expect("nobody says that the base has lost a file");
    assert!(line.contains(ROUTE) && line.contains("cys init-pack"), "the file and the way out: {line}");
}
