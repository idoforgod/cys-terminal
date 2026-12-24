//! A6682 (owner order 2026-12-21): an update in place must not leave a rule file out.
//! The real installer on packs in a scratch folder. No live pack, daemon or seat.
use super::*;
use crate::pack::{install_staged, EnvGuard, PackScope, PACK_ALL, PACK_ENV_LOCK};

/// The rule files that no release up to 0.15.1 shipped.
const NEW_SINCE_0_15_1: [&str; 4] = [
    "directives/ABSOLUTE_RULES.md",
    "directives/ABSOLUTE_RULES_FULL.md",
    "directives/MASTER_13B_DETAIL.md",
    "directives/OVERSEER_DIRECTIVE.md",
];
const WORKER: &str = "directives/WORKER_DIRECTIVE.md";
const RADIO: &str = "directives/RADIO_CONTRACT.md";

fn scratch(case: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("rules-update-{case}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&base).unwrap();
    base
}

/// `init-pack --no-install-hook` with this pack as the target.
fn init_pack(pack: &Path) -> Result<(usize, usize), String> {
    let base = pack.parent().unwrap();
    let _pack = EnvGuard::set(crate::pack::ENV_PACK_DIR, pack);
    let _config = EnvGuard::set(crate::pack::ENV_CONFIG_DIR, base.join("claude"));
    let _captures = EnvGuard::set("CYS_PACK_CAPTURES_DIR", base.join("captures"));
    let _local = EnvGuard::remove("CYS_LOCAL_DIR");
    crate::pack::whole::seam::take_back();
    let done = install_staged(false, None, false);
    if done.is_ok() {
        // The check at the end makes losses good. It must not hide one here.
        assert_eq!(crate::pack::whole::seam::take_back(), Some(vec![]), "files put back in a plain run");
    }
    done
}

fn shipped(rel: &str) -> &'static str {
    PACK_ALL.iter().find(|(p, _)| *p == rel).unwrap().1
}

fn rules() -> Vec<&'static str> {
    PACK_ALL.iter().map(|(p, _)| *p).filter(|p| is_rule(p)).collect()
}

fn missing(pack: &Path) -> Vec<&'static str> {
    rules().into_iter().filter(|p| !pack.join(p).is_file()).collect()
}

/// The pack as an older release left it: its version, and without the files that release did not have.
fn older(pack: &Path, without: &[&str]) {
    for rel in without {
        fs::remove_file(pack.join(rel)).unwrap();
    }
    fs::write(pack.join(".pack-version"), "0.15.1").unwrap();
}

fn version(pack: &Path) -> String {
    fs::read_to_string(pack.join(".pack-version")).unwrap().trim().to_owned()
}

fn add_own_line(pack: &Path, rel: &str) -> String {
    let own = format!("{}\nMy own line, keep it.\r\n", fs::read_to_string(pack.join(rel)).unwrap());
    fs::write(pack.join(rel), &own).unwrap();
    own
}

#[test]
fn update_brings_the_rule_files_an_older_release_never_had() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("older").join("pack");
    init_pack(&pack).unwrap();
    assert_eq!(rules().len(), 15, "premise: the number of shipped rule files");
    let (soul, worker) = (add_own_line(&pack, "soul.md"), add_own_line(&pack, WORKER));
    older(&pack, &NEW_SINCE_0_15_1);

    let first = init_pack(&pack);
    assert_eq!(missing(&pack), Vec::<&str>::new(), "rule files left out by the update ({first:?})");
    first.expect("the update of an older pack ends without an error");
    for rel in NEW_SINCE_0_15_1 {
        assert_eq!(fs::read_to_string(pack.join(rel)).unwrap(), shipped(rel), "{rel} as shipped");
    }
    assert_eq!(fs::read_to_string(pack.join("soul.md")).unwrap(), soul, "the user's soul.md, byte for byte");
    assert_eq!(fs::read_to_string(pack.join(WORKER)).unwrap(), worker, "the user's directive, byte for byte");
    assert_eq!(version(&pack), env!("CARGO_PKG_VERSION"));

    let (written, _) = init_pack(&pack).expect("a second run");
    assert_eq!(written, 0, "a second run has nothing left to write");
    assert_eq!(fs::read_to_string(pack.join("soul.md")).unwrap(), soul);
}

#[test]
fn update_brings_a_single_missing_rule_file() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("single").join("pack");
    init_pack(&pack).unwrap();
    older(&pack, &[RADIO]);
    let r = init_pack(&pack);
    assert_eq!(missing(&pack), Vec::<&str>::new(), "rule file left out by the update ({r:?})");
    r.expect("the update ends without an error");
    assert_eq!(fs::read_to_string(pack.join(RADIO)).unwrap(), shipped(RADIO));
}

/// The new version number on a pack that lacks rule files: what the first run of this fault left behind.
#[test]
fn next_run_cures_a_pack_that_carries_the_new_number_without_its_rule_files() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("marked").join("pack");
    init_pack(&pack).unwrap();
    let soul = add_own_line(&pack, "soul.md");
    for rel in NEW_SINCE_0_15_1 {
        fs::remove_file(pack.join(rel)).unwrap();
    }
    assert_eq!(version(&pack), env!("CARGO_PKG_VERSION"), "premise: the new number is there already");
    init_pack(&pack).expect("the next run cures it");
    assert_eq!(missing(&pack), Vec::<&str>::new());
    assert_eq!(fs::read_to_string(pack.join("soul.md")).unwrap(), soul, "the user's soul.md, byte for byte");
}

/// The other door: the transaction of `cys pack-update`.
#[test]
fn pack_update_brings_the_missing_rule_files_itself() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("signed").join("pack");
    init_pack(&pack).unwrap();
    let soul = add_own_line(&pack, "soul.md");
    older(&pack, &NEW_SINCE_0_15_1);
    let state = pack::PackState { channel: "free".into(), base_version: "99.0.0".into(), pro_revision: 0 };
    let _pack = EnvGuard::set(crate::pack::ENV_PACK_DIR, &pack);
    let _config = EnvGuard::set(crate::pack::ENV_CONFIG_DIR, pack.with_file_name("claude"));
    pack::apply_pack_transactional(PACK_ALL, "99.0.0", &state, None, || Ok(())).unwrap();
    assert_eq!(crate::pack::whole::seam::take_back(), Some(vec![]), "written by the update, not by the check");
    assert_eq!(missing(&pack), Vec::<&str>::new());
    assert_eq!(fs::read_to_string(pack.join("soul.md")).unwrap(), soul, "the user's soul.md, byte for byte");
}

/// S4 of the reflection: both switches on, the base has not gone over (yet, or not at two starts), and the department comes from 0.15.1.
/// Its update gives it the files it never had, so no seat of it starts on a part of the rules. So does a first install into an empty folder.
#[test]
fn reflect_s4_beside_a_base_that_has_not_gone_over_a_department_gets_its_whole_set() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = scratch("not-over");
    let (head, lane, new) = (base.join("pack"), base.join("pack-dept-example"), base.join("pack-dept-new"));
    init_pack(&head).unwrap();
    init_pack(&lane).unwrap();
    older(&lane, &NEW_SINCE_0_15_1);
    assert!(!enrolled(&head) && activation::enabled(&head) && activation::enabled(&lane), "premise: on, and not gone over");
    assert!(!starts_every_seat(&lane) && shared_root(&lane) == lane, "premise: half a set of its own, and nobody else's");
    for pack in [&lane, &new] {
        init_pack(pack).unwrap();
        assert!(missing(pack).is_empty() && starts_every_seat(pack), "{}: {:?}", pack.display(), missing(pack));
    }
}

/// A linked department reads the rules of the base pack. It gets no copies, and that is no fault of its update.
#[test]
fn update_of_a_linked_department_gives_it_no_rule_files_and_succeeds() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = scratch("linked");
    let (head, lane) = (base.join("pack"), base.join("pack-dept-example"));
    init_pack(&head).unwrap();
    activation::after_install(&head, env!("CARGO_PKG_VERSION"));
    assert!(linked(&lane, PackScope::Dept), "premise: the base pack has an approved set");
    init_pack(&lane).expect("the first install of a linked department");
    assert_eq!(missing(&lane), rules(), "premise: no copies at the first install");

    older(&lane, &[]);
    let r = init_pack(&lane);
    assert_eq!(missing(&lane), rules(), "a linked department still gets no copies");
    r.expect("the update of a linked department ends without an error");
    assert_eq!(version(&lane), env!("CARGO_PKG_VERSION"));
}

/// With an approved set the right text of a missing file is the approved one. The shipped text would drop the user's
/// lines and make the whole set count as changed since its approval.
#[test]
fn update_puts_a_missing_file_of_the_approved_set_back_as_approved() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("approved").join("pack");
    init_pack(&pack).unwrap();
    add_own_line(&pack, WORKER);
    activation::after_install(&pack, env!("CARGO_PKG_VERSION"));
    let (set, receipt, _) = current(&pack).expect("premise: an approved set");
    assert!(set[WORKER].contains("My own line, keep it."), "premise: the user's line is in the set");
    older(&pack, &[WORKER]);
    assert!(current(&pack).is_err(), "premise: without the file the set is not whole");

    let r = init_pack(&pack);
    assert_eq!(missing(&pack), Vec::<&str>::new(), "rule file left out by the update ({r:?})");
    r.expect("the update ends without an error");
    let (after, same, _) = current(&pack).expect("the approved set is whole again");
    assert_eq!((after, same), (set, receipt), "the approved bytes and the same approval");
}

/// A rule file that is not in the approved set is not slipped in beside it: that would void the approval. It waits in
/// round/_incoming, and the update does not count it as lost.
#[test]
fn update_leaves_a_rule_file_outside_the_approved_set_waiting() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("waiting").join("pack");
    init_pack(&pack).unwrap();
    older(&pack, &[RADIO]);
    let set = active(&pack).unwrap();
    activate_checked(&pack, "1.0.0", &set, |_, _, _| Ok(())).unwrap();

    let r = init_pack(&pack);
    assert_eq!(missing(&pack), vec![RADIO], "not slipped in beside the approved set");
    r.expect("a file that waits is not a lost file");
    assert_eq!(current(&pack).expect("the approval still holds").0, set);
    assert_eq!(incoming(&pack, env!("CARGO_PKG_VERSION")).unwrap()[RADIO], shipped(RADIO), "it waits, whole");

    // A department linked to this set waits for the same file: neither its first install nor its update is refused.
    let lane = pack.with_file_name("pack-dept-example");
    for run in ["first install", "update"] {
        init_pack(&lane).expect(run);
        assert_eq!(missing(&lane), rules(), "{run}: a linked department gets no copies");
    }
}

// Addition 15 B (codex round 1, finding 2): an approved file comes back with the approved bytes or not at all.

/// A pack with an approved set that holds the user's own line in WORKER, and the approved text of WORKER.
fn approved_pack(case: &str) -> (PathBuf, String) {
    let pack = scratch(case).join("pack");
    init_pack(&pack).unwrap();
    add_own_line(&pack, WORKER);
    activation::after_install(&pack, env!("CARGO_PKG_VERSION"));
    let set = current(&pack).expect("premise: an approved set").0;
    assert!(set[WORKER].contains("My own line, keep it."), "premise: the user's line is in the set");
    (pack, set[WORKER].clone())
}

fn assert_said_and_not_faked(pack: &Path, case: &str) {
    let r = init_pack(pack);
    assert_eq!(missing(pack), vec![WORKER], "{case}: a text that is not the approved one was put in its place");
    let line = r.expect_err(case);
    assert!(line.contains(WORKER) && !line.contains('\n'), "{case}: one sentence that names the file: {line}");
    assert_eq!(version(pack), "0.15.1", "{case}: the old number, so the next start tries again");
}

#[test]
fn a_lost_approved_file_without_its_bytes_is_said_and_never_faked() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (pack, _) = approved_pack("no-archive");
    older(&pack, &[WORKER]);
    fs::remove_dir_all(pack.join("round/_archive")).unwrap();
    assert_said_and_not_faked(&pack, "no archive");
}

#[test]
fn a_lost_approved_file_is_not_filled_from_an_older_approval() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (pack, _) = approved_pack("stale-archive");
    // A newer approval of another text. The archive that is named as the last good one still holds the older text.
    let newer = add_own_line(&pack, WORKER);
    let mut proof: serde_json::Value = serde_json::from_str(&read(&pack, APPROVED).unwrap()).unwrap();
    proof["version"] = "newer".into();
    proof["files"][WORKER] = pack::content_hash_pub(&newer).into();
    fs::write(pack.join(APPROVED), proof.to_string()).unwrap();
    assert_eq!(current(&pack).expect("premise: the newer approval holds").0[WORKER], newer);
    older(&pack, &[WORKER]);
    assert_said_and_not_faked(&pack, "stale archive");
}

#[test]
fn a_lost_approved_file_is_found_in_the_archive_of_its_own_approval() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (pack, approved) = approved_pack("no-pointer");
    older(&pack, &[WORKER]);
    fs::remove_file(pack.join("round/_archive/rules-last-good.json")).unwrap();
    let r = init_pack(&pack);
    assert!(read(&pack, WORKER).as_ref() == Ok(&approved), "not the approved bytes ({r:?})");
    r.expect("the approved bytes were there to be had");
    current(&pack).expect("the approved set is whole again");
}

#[test]
fn an_approved_file_that_was_cut_off_is_said_and_an_edited_one_is_not() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (pack, approved) = approved_pack("cut-off");
    older(&pack, &[]);
    let cut = &approved[..approved.char_indices().nth(approved.chars().count() / 2).unwrap().0];
    assert!(!cut.ends_with('\n') && !approved[cut.len()..].starts_with('\n'), "premise: it ends inside a line");
    fs::write(pack.join(WORKER), cut).unwrap();
    let line = init_pack(&pack).expect_err("half a rule file is no success");
    assert!(line.contains(WORKER), "{line}");
    assert!(read(&pack, WORKER).as_deref() == Ok(cut), "what is there stays");
    assert_eq!(version(&pack), "0.15.1");

    // The user's own edit after the approval is no fault of the update and does not stop it.
    fs::write(pack.join(WORKER), &approved).unwrap();
    let edited = add_own_line(&pack, WORKER);
    init_pack(&pack).expect("an edit does not stop an update");
    assert_eq!(read(&pack, WORKER).unwrap(), edited);
}

/// Addition 15 D (finding 5): what the base pack has lost is a matter of the base pack.
#[test]
fn a_file_lost_in_the_base_pack_makes_no_stray_copy_in_a_linked_department() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, approved) = approved_pack("base-loss");
    let lane = head.with_file_name("pack-dept-example");
    init_pack(&lane).expect("the first install of a linked department");
    older(&lane, &[]);
    fs::remove_file(head.join(WORKER)).unwrap();
    let r = init_pack(&lane);
    assert_eq!(missing(&lane), rules(), "a stray copy in the department ({r:?})");
    r.expect("the department itself lacks nothing");
    assert_eq!(missing(&head), vec![WORKER], "the department's run does not write in the base pack");
    init_pack(&head).expect("the base pack brings it back");
    assert_eq!(read(&head, WORKER).unwrap(), approved);
}

// Row 76, F1 (head's ruling 1a of 2026-12-22): one question for the installer and for the start of a seat, whose rules these are.

fn switched_off(pack: &Path) {
    fs::write(pack.join(".living-rules"), "off\n").unwrap();
}

/// The start of a daemon on this pack, as src/bin/cysd/main.rs does it: the look, the install if it asks for one, the living rules.
fn daemon_start(pack: &Path) {
    let v = env!("CARGO_PKG_VERSION");
    let _pack = EnvGuard::set(crate::pack::ENV_PACK_DIR, pack);
    if !crate::pack::pack_current_for(v) {
        init_pack(pack).expect("the install at the start of a daemon");
    }
    activation::after_install(pack, v);
}

fn seats_read(pack: &Path) -> String {
    for_delivery(pack).expect("the seats of this department get their rules")[WORKER].clone()
}

#[test]
fn a_department_that_reads_the_base_while_a_switch_is_off_gets_no_rule_files() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for off in ["base", "department"] {
        let (head, approved) = approved_pack(&format!("off-{off}"));
        let lane = head.with_file_name("pack-dept-example");
        init_pack(&lane).expect("the first install of a linked department");
        switched_off(if off == "base" { &head } else { &lane });
        assert!(!linked(&lane, PackScope::Dept) && shared_root(&lane) == head, "{off} off: premise: not linked, and its seats read the base's rules");
        assert_eq!(seats_read(&lane), approved, "{off} off: premise: with the owner's own line");

        daemon_start(&lane);
        assert_eq!(missing(&lane), rules(), "{off} off: the start of the daemon brought shipped rule files");
        older(&lane, &[]);
        daemon_start(&lane);
        assert_eq!(version(&lane), env!("CARGO_PKG_VERSION"), "{off} off: the update did not end");
        assert_eq!(missing(&lane), rules(), "{off} off: the update brought shipped rule files");
        init_pack(&lane).expect("init-pack typed by the user");
        assert_eq!(missing(&lane), rules(), "{off} off: init-pack brought shipped rule files");

        assert!(!lane.join(APPROVED).exists(), "{off} off: the department has a rule set of its own now");
        assert_eq!(seats_read(&lane), approved, "{off} off: the owner's line is gone from what the seats read");
        assert!(not_ours(&lane, WORKER).is_some(), "{off} off: a command may still make one of them here");
    }
}

/// 0156-DEPTRULES: the start hooks ask the same question when the program gives no answer. One table for both; the other reader is
/// cysjavis-pack/bin/tests/test_session_start_hook.py (26e).
#[test]
fn the_folder_of_the_rules_is_the_one_the_start_hooks_choose() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let table: serde_json::Value = serde_json::from_str(include_str!("../../cysjavis-pack/bin/tests/fixtures/rules-root-cases.json")).unwrap();
    let names = |v: &serde_json::Value| -> Vec<String> { v.as_array().map_or(vec![], |a| a.iter().map(|x| x.as_str().unwrap().to_owned()).collect()) };
    let start = names(&table["start"]);
    let set = |all: &[&str]| -> std::collections::BTreeSet<String> { all.iter().map(|r| r.to_string()).collect() };
    assert_eq!(start.iter().cloned().collect::<std::collections::BTreeSet<_>>(), set(&START), "the table's eight files are not the program's");
    let cases = table["cases"].as_array().unwrap();
    assert!(cases.len() >= 13, "rows are gone from the table");
    for (n, case) in cases.iter().enumerate() {
        let home = scratch(&format!("root-{n}"));
        let (own, base) = (home.join(case["pack"].as_str().unwrap()), home.join("pack"));
        for (pack, has) in [(&own, &case["own_has"]), (&base, &case["base_has"])] {
            fs::create_dir_all(pack.join("directives")).unwrap();
            let only = if has == "none" { Some(vec![]) } else { has.get("only").map(names) };
            let (lacks, empty) = (names(&has["lacks"]), names(&has["empty"]));
            for rel in start.iter().filter(|r| only.as_ref().is_none_or(|o| o.contains(r)) && !lacks.contains(r)) {
                fs::write(pack.join(rel), if empty.contains(rel) { "" } else { "one line\n" }).unwrap();
            }
            switched_off(pack);
        }
        let want = if case["reads"] == "own" { own.clone() } else { base };
        assert_eq!(shared_root(&own), want, "{}", case["name"]);
    }
}

/// The staged folder of a first install has a name of its own; it answers like the department it becomes.
#[test]
fn a_department_made_while_the_base_is_off_reads_the_base_too() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, approved) = approved_pack("off-new");
    switched_off(&head);
    let lane = head.with_file_name("pack-dept-new");
    daemon_start(&lane);
    assert_eq!(missing(&lane), rules(), "the first install brought shipped rule files");
    assert_eq!(seats_read(&lane), approved, "the owner's line is missing from what the seats read");
}

/// With some rule files of its own, none of them in use: they stay as they are, nothing is filled up beside them.
#[test]
fn an_incomplete_own_set_is_not_filled_up_while_a_switch_is_off() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, approved) = approved_pack("off-some");
    switched_off(&head);
    let lane = scratch("off-some-own").join("pack");
    init_pack(&lane).unwrap();
    older(&lane, &NEW_SINCE_0_15_1);
    let own = add_own_line(&lane, RADIO);
    let there = head.with_file_name("pack-dept-old");
    fs::rename(&lane, &there).unwrap();
    assert_eq!(seats_read(&there), approved, "premise: half a set is not used, the base's is");
    daemon_start(&there);
    assert_eq!(missing(&there), NEW_SINCE_0_15_1, "old files that no seat read would come into force");
    assert_eq!(read(&there, RADIO).unwrap(), own, "the user's own file was touched");
    assert_eq!(seats_read(&there), approved);
}

/// The other side: a department whose own set is whole keeps it, and the base itself still gets a lost file back.
#[test]
fn with_a_switch_off_a_whole_own_set_and_the_base_are_served_as_before() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, approved) = approved_pack("off-whole");
    switched_off(&head);
    let lane = scratch("off-whole-own").join("pack");
    init_pack(&lane).unwrap();
    fs::write(lane.join(".pack-version"), "0.15.1").unwrap();
    let there = head.with_file_name("pack-dept-whole");
    fs::rename(&lane, &there).unwrap();
    assert_eq!(shared_root(&there), there, "premise: a whole set of its own is its own");
    init_pack(&there).expect("an update of a department with its own rules");
    assert_eq!(missing(&there), Vec::<&str>::new());
    assert_eq!(not_ours(&there, WORKER), None);

    fs::remove_file(head.join(WORKER)).unwrap();
    init_pack(&head).expect("the base brings back what it lost");
    assert_eq!(read(&head, WORKER).unwrap(), approved);
}

// 0156-DEPTLINE (owner 2026-12-23): a line he wrote only in a department reaches that department after the update.

const ROLES: [&str; 5] = ["master", "cso", "worker", "reviewer", "overseer"];
const HERS: &str = "부서에만 적은 줄: 보고는 아침 아홉 시에 한다.";
const HEADS: &str = "부서의 마스터 지침에만 적은 줄: 회의록은 표로 쓴다.";
const FROM_BASE: &str = "본부에 적은 줄: 모든 글은 존댓말로 쓴다.";

fn append(pack: &Path, rel: &str, line: &str) {
    let text = read(pack, rel).unwrap();
    fs::write(pack.join(rel), format!("{text}\n{line}\n")).unwrap();
}

/// The head office and a department beside it as an older release left them, both before the switch-over. The department's soul file is made
/// by the program out of the head office's, his line there included, with the stamp in front.
fn both_older(case: &str) -> (PathBuf, PathBuf) {
    let head = scratch(case).join("pack");
    let lane = head.with_file_name("pack-dept-dept-7");
    init_pack(&head).unwrap();
    append(&head, "soul.md", FROM_BASE);
    init_pack(&lane).unwrap();
    let soul = read(&lane, "soul.md").unwrap();
    assert!(soul.starts_with("# 부서 정체 — dept-7 ") && soul.contains(FROM_BASE), "premise: the stamp and the copy of the head office's text");
    assert!(!enrolled(&head) && !enrolled(&lane), "premise: nobody has switched over");
    for pack in [&head, &lane] {
        older(pack, &[]);
    }
    (head, lane)
}

fn times(pack: &Path, role: &str, line: &str) -> usize {
    let files = for_delivery(pack).expect("the seats of this department get their rules");
    deliver::start_text(&files, role, "department").unwrap().matches(line).count()
}

/// Both of his lines, each where it belongs and once; the base's line, which stands in the department's own file too, once as well.
fn his_lines_arrive(lane: &Path, when: &str) {
    for role in ROLES {
        assert_eq!(times(lane, role, HERS), 1, "{when}: his line in the soul file of the department, start of the {role}");
        assert_eq!(times(lane, role, FROM_BASE), 1, "{when}: the line of the head office, start of the {role}");
        assert_eq!(times(lane, role, HEADS), usize::from(role == "master"), "{when}: his line in the department's master sheet, start of the {role}");
    }
}

/// Lets both daemons start in this order, or at once.
fn start_both(order: &str, head: &Path, lane: &Path) {
    match order {
        "department first" => [lane, head].into_iter().for_each(daemon_start),
        "base first" => [head, lane].into_iter().for_each(daemon_start),
        _ => {
            // the installs are done, as `init-pack` leaves them; the two switch-overs run at the same time
            for pack in [head, lane] {
                init_pack(pack).unwrap();
            }
            let gate = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                for pack in [head, lane] {
                    s.spawn(|| {
                        gate.wait();
                        activation::after_install(pack, env!("CARGO_PKG_VERSION"));
                    });
                }
            });
        }
    }
}

#[test]
fn deptline_his_line_in_a_department_reaches_it_whichever_daemon_starts_first() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for order in ["department first", "base first", "same second", "same second again"] {
        let (head, lane) = both_older(&format!("own-{}", order.replace(' ', "-")));
        append(&lane, "soul.md", HERS);
        append(&lane, pack::MASTER_DIRECTIVE_REL, HEADS);
        let before = read_files(&lane, &lane).unwrap();
        start_both(order, &head, &lane);
        assert!(enrolled(&head), "{order}: premise: the head office has switched over");
        his_lines_arrive(&lane, order);
        for _ in 0..2 {
            init_pack(&lane).unwrap();
        }
        his_lines_arrive(&lane, &format!("{order}, after init-pack twice"));
        for pack in [&head, &lane, &head, &lane] {
            daemon_start(pack);
        }
        his_lines_arrive(&lane, &format!("{order}, after the next restart"));
        assert_eq!(shared_root(&lane), lane, "{order}: the department reads its own set");
        let mut kept = fs::read_dir(lane.join("round/_archive")).unwrap().flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|name| name.starts_with("rules-old-"));
        let whole = |name: String| before.iter().all(|(rel, text)| read(&lane, &format!("round/_archive/{name}/{rel}")).as_ref() == Ok(text));
        assert!(kept.any(whole), "{order}: his files from before the switch-over are not kept whole");
        let told = activation::status(&lane);
        assert!(told.contains("자기 규칙") && told.contains("본부에서 고친 규칙은") && told.starts_with("Living rules on"), "{order}: {told}");
    }
}

/// Nothing the program writes into a department by itself is a line of his, and neither is a copy of what he wrote in the head office.
#[test]
fn deptline_an_untouched_department_reads_the_head_office_whichever_daemon_starts_first() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (order, changed) in [("department first", true), ("base first", true), ("same second", true), ("base first", false)] {
        let case = format!("{order}, the head office changed since: {changed}");
        let (head, lane) = both_older(&format!("none-{}-{changed}", order.replace(' ', "-")));
        let mut line = FROM_BASE;
        if changed {
            line = "본부에 적은 줄을 나중에 고쳤다.";
            fs::write(head.join("soul.md"), read(&head, "soul.md").unwrap().replace(FROM_BASE, line)).unwrap();
        }
        start_both(order, &head, &lane);
        for _ in 0..2 {
            init_pack(&lane).unwrap();
            daemon_start(&head);
            daemon_start(&lane);
        }
        assert_eq!(shared_root(&lane), head, "{case}: cut off from the head office without a line of his");
        for role in ROLES {
            assert_eq!(times(&lane, role, line), 1, "{case}: the head office's line, start of the {role}");
            assert!(!changed || times(&lane, role, FROM_BASE) == 0, "{case}: the old line of the head office, start of the {role}");
        }
        assert!(!activation::status(&lane).contains("자기 규칙"), "{case}: {}", activation::status(&lane));
    }
}

/// The same line in both places arrives once, and alone it is no reason to leave the head office.
#[test]
fn deptline_the_same_line_in_the_head_office_and_the_department_arrives_once() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for own_beside in [false, true] {
        let (head, lane) = both_older(&format!("same-{own_beside}"));
        append(&head, "soul.md", HERS);
        append(&lane, "soul.md", HERS);
        if own_beside {
            append(&lane, WORKER, HEADS);
        }
        start_both("base first", &head, &lane);
        assert_eq!(shared_root(&lane) == lane, own_beside);
        for role in ROLES {
            assert_eq!(times(&lane, role, HERS), 1, "own line beside it: {own_beside}, start of the {role}");
        }
        assert_eq!(times(&lane, "worker", HEADS), usize::from(own_beside));
    }
}

/// A line typed into the stamp is his: the stamp counts line by line, not as a place.
#[test]
fn deptline_a_line_typed_into_the_stamp_is_his() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, lane) = both_older("stamp");
    let soul = read(&lane, "soul.md").unwrap();
    fs::write(lane.join("soul.md"), soul.replacen("\n---\n", &format!("- {HERS}\n\n---\n"), 1)).unwrap();
    start_both("base first", &head, &lane);
    assert_eq!(times(&lane, "worker", HERS), 1);
}

/// From 0.15.1, where four of today's rule files did not exist: with a line of his it gets them and goes over, without one it gets none.
#[test]
fn deptline_a_department_from_0_15_1_with_a_line_of_his_gets_a_whole_set() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for his in [true, false] {
        let (head, lane) = both_older(&format!("0151-{his}"));
        older(&lane, &NEW_SINCE_0_15_1);
        if his {
            append(&lane, WORKER, HERS);
        }
        start_both("base first", &head, &lane);
        assert_eq!(missing(&lane), if his { vec![] } else { NEW_SINCE_0_15_1.to_vec() });
        assert_eq!(times(&lane, "worker", HERS), usize::from(his));
        assert_eq!(shared_root(&lane) == lane, his);
    }
}

/// The kept answer is lost or damaged: it is asked again, of the set from before the switch-over. A rule file that nobody can read counts as
/// his. And the receipt has no part in it: taken away, or another one put there, the department reads what it read.
#[test]
fn deptline_a_lost_answer_is_asked_again_and_the_receipt_is_not_asked() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let kept = "round/_archive/rules-whose";
    for his in [true, false] {
        let (head, lane) = both_older(&format!("asked-{his}"));
        if his {
            append(&lane, "soul.md", HERS);
        }
        // the department goes over by itself first: its files hold the new text, which no release up to now carried
        start_both("department first", &head, &lane);
        daemon_start(&lane);
        let want = if his { lane.clone() } else { head.clone() };
        assert_eq!(shared_root(&lane), want);
        for broken in [None, Some("damaged"), Some("")] {
            match broken {
                None => fs::remove_file(lane.join(kept)).expect("the answer is kept"),
                Some(text) => fs::write(lane.join(kept), text).unwrap(),
            }
            assert_eq!(shared_root(&lane), want, "his line: {his}, the answer is {broken:?}");
            daemon_start(&lane);
            assert_eq!(shared_root(&lane), want, "his line: {his}, the answer was {broken:?}, after a start");
        }
        let receipt = read(&lane, APPROVED).unwrap();
        for other in ["not a receipt".to_owned(), read(&head, APPROVED).unwrap()] {
            fs::write(lane.join(APPROVED), other).unwrap();
            assert_eq!(shared_root(&lane), want, "his line: {his}: another receipt chose another source");
        }
        fs::write(lane.join(APPROVED), receipt).unwrap();
        if !his {
            // typed later, while it reads the head office's: that does not take the department out
            append(&lane, "soul.md", HERS);
            daemon_start(&lane);
            assert_eq!(shared_root(&lane), head);
        }
    }
    // with the whole archive gone there is no proof left: the question still ends, and the department keeps its own files
    let (head, lane) = both_older("no-archive");
    append(&lane, "soul.md", HERS);
    start_both("base first", &head, &lane);
    fs::rename(lane.join("round/_archive"), lane.join("round/moved-archive")).unwrap();
    for list in [read(&lane, APPROVED).unwrap(), "{".into()] {
        fs::write(lane.join(APPROVED), list).unwrap();
        assert_eq!(shared_root(&lane), lane);
    }
    let (head, lane) = both_older("unreadable");
    fs::write(lane.join(RADIO), [0xff, 0xfe, 0xff]).unwrap();
    daemon_start(&head);
    assert_eq!(shared_root(&lane), lane, "a rule file nobody can read was passed over");
}

/// `off` and `on` in a department with a set of its own, the head office on all the time: the first files, byte for byte, and then the new
/// text with his line again.
#[test]
fn deptline_off_and_on_in_a_department_with_its_own_set() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    off_gate::ask_with(|| Ok(()));
    let (head, lane) = both_older("off-on");
    append(&lane, "soul.md", HERS);
    let first = read_files(&lane, &lane).unwrap();
    start_both("base first", &head, &lane);
    let living = for_delivery(&lane).unwrap();
    activation::set(&lane, false, false).unwrap();
    assert_eq!(read_files(&lane, &lane).unwrap(), first, "off: the files from before the switch-over");
    assert_eq!(shared_root(&lane), lane);
    activation::set(&lane, false, true).unwrap();
    assert!(for_delivery(&lane).unwrap() == living, "on again: the living text with his line did not come back");
    his_line_in_every_role(&lane);
    undo(&lane).unwrap();
    assert_eq!(read_files(&lane, &lane).unwrap(), first, "undo: the files from before the switch-over");
}

fn his_line_in_every_role(lane: &Path) {
    for role in ROLES {
        assert_eq!(times(lane, role, HERS), 1, "start of the {role}");
    }
}

/// A line in the folder of a department that reads the head office's reaches nobody, and whoever asks for the state is told so. One department
/// carried over from an older release, one made by this one.
#[test]
fn deptline_the_state_names_a_line_that_reaches_nobody() {
    const SAID: &str = "아무 직원에게도 전달되지 않는 줄";
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, lane) = both_older("unread");
    start_both("base first", &head, &lane);
    let new = lane.with_file_name("pack-dept-dept-8");
    daemon_start(&new);
    assert!(!new.join("soul.md").exists(), "premise: a department made by this version has no rule files");
    let silent = |when: &str| {
        for pack in [&lane, &new] {
            assert_eq!(shared_root(pack), head, "{when}: premise: it reads the head office's");
            assert!(!activation::status(pack).contains(SAID), "{when}: named without a line of his: {}", pack.display());
        }
    };
    silent("untouched");
    fs::create_dir_all(new.join("directives")).unwrap();
    for (rel, text) in read_files(&head, &head).unwrap() {
        fs::write(new.join(rel), text).unwrap();
    }
    silent("with a copy of the head office's files");
    for pack in [&lane, &new] {
        append(pack, "soul.md", HERS);
        daemon_start(pack);
        assert_eq!(times(pack, "master", HERS), 0, "premise: the line reaches nobody");
        let told = activation::status(pack);
        assert!(told.starts_with("Living rules on") && told.matches(SAID).count() == 1, "nobody says so: {told}");
    }
}

/// 「soul.md 승인」 in the master's window of this pack.
fn approve_soul(pack: &Path) {
    let origin = own::Origin { token_sha256: String::new(), prompt_digest: String::new(), seat: 0, at: 0, by: "test".into() };
    let word = own::Word { file: "soul.md".into(), text_sha256: pack::content_hash_pub(&read(pack, "soul.md").unwrap()), origin };
    own::take_in(pack, &[word], &|| Ok(())).expect("his word for his line");
}

/// The department goes over first and settles for the head office's rules; he approves a line there; only then the head office goes over
/// (worker-15, find 1). With and without a start of the department in between.
#[test]
fn deptline_a_line_approved_before_the_head_office_goes_over_is_not_lost() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for started in [false, true] {
        let (head, lane) = both_older(&format!("approved-{started}"));
        daemon_start(&lane);
        append(&lane, "soul.md", HERS);
        approve_soul(&lane);
        his_line_in_every_role(&lane);
        if started {
            daemon_start(&lane);
        }
        daemon_start(&head);
        assert!(enrolled(&head), "premise: the head office has gone over");
        his_line_in_every_role(&lane);
        for pack in [&lane, &head, &lane] {
            daemon_start(pack);
        }
        his_line_in_every_role(&lane);
        assert!(activation::status(&lane).contains("자기 규칙"));
    }
}

/// The first files, listed again by an `off`, are no line of his (worker-15, find 2).
#[test]
fn deptline_off_and_on_everywhere_does_not_cut_off_an_untouched_department() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    off_gate::ask_with(|| Ok(()));
    for order in ["department first", "base first"] {
        let (head, lane) = both_older(&format!("switches-{}", order.replace(' ', "-")));
        start_both(order, &head, &lane);
        for (pack, on) in [(&lane, false), (&lane, true), (&head, false), (&head, true)] {
            activation::set(pack, false, on).unwrap();
        }
        for _ in 0..2 {
            daemon_start(&lane);
        }
        assert_eq!(shared_root(&lane), head, "{order}: cut off from the head office without a line of his");
        assert!(!activation::status(&lane).contains("자기 규칙"), "{order}: it says that he wrote lines there");
    }
}

/// Why the release notes send him to the head office with a rule he writes after the update: a line typed into a department that reads the
/// head office's reaches nobody. After `off` and `on` in that department it arrives, at once or, where the department has gone over once
/// itself, after his word for it: until then it is named as waiting.
#[test]
fn deptline_a_line_typed_later_arrives_after_off_and_on_in_that_department() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    off_gate::ask_with(|| Ok(()));
    for order in ["base first", "department first"] {
        let (head, lane) = both_older(&format!("later-{}", order.replace(' ', "-")));
        start_both(order, &head, &lane);
        append(&lane, "soul.md", HERS);
        daemon_start(&lane);
        assert_eq!(shared_root(&lane), head, "{order}: premise: it reads the head office's");
        for role in ROLES {
            assert_eq!(times(&lane, role, HERS), 0, "{order}: the notes say that nobody gets it yet, start of the {role}");
        }
        activation::set(&lane, false, false).unwrap();
        assert!(shared_root(&lane) == lane && read(&lane, "soul.md").unwrap().contains(HERS), "{order}: off, the old start with his line");
        activation::set(&lane, false, true).unwrap();
        assert!(shared_root(&lane) == lane && read(&lane, "soul.md").unwrap().contains(HERS), "{order}: on, before the next start of the daemon");
        daemon_start(&lane);
        if order == "department first" {
            assert_eq!(times(&lane, "master", HERS), 0, "a line nobody approved is in force");
            assert!(activation::waiting(&lane, false).iter().any(|w| w.starts_with("승인 대기") && w.contains("soul.md")), "it waits and nothing says so");
            approve_soul(&lane);
        }
        his_line_in_every_role(&lane);
        // and a department without such a line is still with the head office after the same two commands
        let (head, lane) = both_older(&format!("later-none-{}", order.replace(' ', "-")));
        start_both(order, &head, &lane);
        activation::set(&lane, false, false).unwrap();
        activation::set(&lane, false, true).unwrap();
        daemon_start(&lane);
        assert_eq!(shared_root(&lane), head, "{order}: off and on alone cut the department off from the head office");
    }
}

/// He switches the head office off, works in the department on its old files, writes a line there and switches on again.
#[test]
fn deptline_a_line_typed_while_the_head_office_was_off_is_not_lost() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    off_gate::ask_with(|| Ok(()));
    let (head, lane) = both_older("typed-off");
    start_both("base first", &head, &lane);
    assert_eq!(shared_root(&lane), head, "premise: linked");
    activation::set(&head, false, false).unwrap();
    assert_eq!(shared_root(&lane), lane, "premise: the department has its old files");
    append(&lane, "soul.md", HERS);
    activation::set(&head, false, true).unwrap();
    daemon_start(&lane);
    his_line_in_every_role(&lane);
}

/// Switches this pack over and leaves what a stop in the middle leaves: the archives, some files new and some old, no receipt and no
/// pointer. Gives back the set that would have come into force.
fn cut_off(pack: &Path, old: &Files) -> Files {
    daemon_start(pack);
    let whole = for_delivery(pack).unwrap();
    for gone in [APPROVED, "round/_archive/rules-last-good.json", "round/_archive/rules-activation.json"] {
        fs::remove_file(pack.join(gone)).unwrap();
    }
    for rel in ["soul.md", WORKER] {
        fs::write(pack.join(rel), &old[rel]).unwrap();
    }
    assert!(read_files(pack, pack).unwrap() != *old, "premise: files of two sets");
    whole
}

/// Without a line of his the department reads the head office's from then on: its next start takes the half switch-over back. So does `off`,
/// in a department and in the head office, also when no start came in between.
#[test]
fn deptline_a_half_done_switch_over_that_nobody_finishes_is_taken_back() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    off_gate::ask_with(|| Ok(()));
    for case in ["next start", "off in the department", "off in the head office"] {
        let (head, lane) = both_older(&format!("half-{}", case.replace(' ', "-")));
        let pack = if case == "off in the head office" { &head } else { &lane };
        let old = read_files(pack, pack).unwrap();
        cut_off(pack, &old);
        if pack == &lane {
            daemon_start(&head);
            assert_eq!(shared_root(&lane), head, "{case}: premise: linked, nobody finishes it");
        }
        match case {
            "next start" => daemon_start(&lane),
            _ => activation::set(pack, false, false).unwrap(),
        }
        for (rel, text) in &old {
            assert!(read(pack, rel).as_ref() == Ok(text), "{case}: {rel} is not the text from before the switch-over");
        }
        assert_eq!(read_files(pack, pack).unwrap().len(), old.len());
    }
}

/// A stop between two files of the department's switch-over, and then the head office is the first to start.
#[test]
fn deptline_a_switch_over_cut_off_in_the_middle_is_finished_beside_a_head_office_that_is_on() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (head, lane) = both_older("cut");
    append(&lane, "soul.md", HERS);
    let old = read_files(&lane, &lane).unwrap();
    let whole = cut_off(&lane, &old);
    daemon_start(&head);
    daemon_start(&lane);
    assert_eq!(shared_root(&lane), lane);
    assert!(for_delivery(&lane).unwrap() == whole, "the switch-over did not end the same");
    his_line_in_every_role(&lane);
}
