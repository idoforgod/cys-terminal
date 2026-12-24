//! A7372-1, R7 part (ii), F8: a publication that a stop cut off is finished at the next start.
//! RED TESTS, NOT RUN: written on 500dffde2 without a build and without the product code. Design:
//! round/_evidence/A7372/DESIGN-R7.md. The cut state is made from a real publication whose last steps are taken back.
use super::*;

const SOUL: &str = "soul.md";
const WORKER: &str = "directives/WORKER_DIRECTIVE.md";
const GOOD: &str = "round/_archive/rules-last-good.json";

struct Published {
    root: PathBuf,
    before: Files,
    after: Files,
    receipt: String,
    good: String,
    next: String,
}

/// Two files of a set get a new line, by the road every renewal and undo takes.
fn published(case: &str) -> Published {
    let root = pack_at(case);
    fs::write(root.join(".living-rules"), "on\n").unwrap();
    first_start(&root);
    let (before, receipt, _) = current(&root).expect("premise: the first start switches the rules on");
    let good = read(&root, GOOD).unwrap();
    let mut after = before.clone();
    for rel in [SOUL, WORKER] {
        after.get_mut(rel).unwrap().push_str("A line of the next version.\n");
    }
    publish(&root, &before, &after, "Next version").unwrap();
    let next = read(&root, APPROVED).unwrap();
    assert_ne!(next, receipt, "premise: a new version was published");
    Published { root, before, after, receipt, good, next }
}

impl Published {
    /// As a stop after the first file leaves it: the worker's file is new, soul.md is `soul`, receipt and pointer are the old ones.
    fn cut(&self, soul: &str) {
        fs::write(self.root.join(SOUL), soul).unwrap();
        fs::write(self.root.join(APPROVED), &self.receipt).unwrap();
        fs::write(self.root.join(GOOD), &self.good).unwrap();
        assert!(current(&self.root).is_err(), "premise: a mixed set is no approved set");
    }
}

/// Today the seats get the old set for ever: every later start and every renewal stops at the mixed files.
#[test]
fn r7_a_publication_cut_off_between_two_files_is_finished_at_the_next_start() {
    let p = published("r7-cut");
    p.cut(&p.before[SOUL]);
    first_start(&p.root);
    assert_eq!(active(&p.root).unwrap(), p.after, "the second file was never put in place");
    assert_eq!(read(&p.root, APPROVED).unwrap(), p.next);
    assert_eq!(for_delivery(&p.root).unwrap(), p.after);
    assert_ne!(read(&p.root, GOOD).unwrap(), p.good, "the pointer still names the set before");
}

/// The seat need not start anew for it: any `cys rules` command finishes the work as well (ruling G4).
#[test]
fn r7_the_next_rules_command_finishes_a_cut_off_publication() {
    let p = published("r7-cut-command");
    p.cut(&p.before[SOUL]);
    own::finish(&p.root);
    assert_eq!(active(&p.root).unwrap(), p.after);
    assert_eq!(read(&p.root, APPROVED).unwrap(), p.next);
}

/// An `undo` is a publication too. Cut off after its first file it is finished, and once: a second start changes nothing more.
#[test]
fn r7_an_undo_that_a_stop_cut_off_is_finished() {
    let p = published("r7-cut-undo");
    let good = read(&p.root, GOOD).unwrap();
    undo(&p.root).unwrap();
    assert_eq!(active(&p.root).unwrap(), p.before, "premise: undo went back");
    let undone = read(&p.root, APPROVED).unwrap();
    fs::write(p.root.join(SOUL), &p.after[SOUL]).unwrap();
    fs::write(p.root.join(APPROVED), &p.next).unwrap();
    fs::write(p.root.join(GOOD), &good).unwrap();
    for _ in 0..2 {
        first_start(&p.root);
        assert_eq!(active(&p.root).unwrap(), p.before);
        assert_eq!(read(&p.root, APPROVED).unwrap(), undone);
    }
}

/// CONTROL (find 4 of the second reader, ruling of 2026-12-22): an `undo` cut off after its first file while a third file waits is not
/// finished by itself, for the disk holds a text of the user. Given again it moves the file that is left, and the third stays his.
#[test]
fn r7_an_undo_given_again_after_a_stop_moves_the_rest_beside_a_waiting_file() {
    const THIRD: &str = "directives/CSO_DIRECTIVE.md";
    let p = published("r7-cut-undo-waiting");
    let his = format!("{}A line that waits for his word.\n", p.after[THIRD]);
    fs::write(p.root.join(THIRD), &his).unwrap();
    let good = read(&p.root, GOOD).unwrap();
    undo(&p.root).unwrap();
    // the state after a stop behind the first file: the worker's file is back, soul.md is not, receipt and pointer are those before the undo
    fs::write(p.root.join(SOUL), &p.after[SOUL]).unwrap();
    fs::write(p.root.join(APPROVED), &p.next).unwrap();
    fs::write(p.root.join(GOOD), &good).unwrap();
    assert_eq!(read(&p.root, WORKER).unwrap(), p.before[WORKER], "premise: the first file was moved");
    undo(&p.root).expect("the undo given again was refused");
    for rel in [SOUL, WORKER] {
        assert_eq!(read(&p.root, rel).unwrap(), p.before[rel], "{rel} was not moved back");
    }
    assert_eq!(read(&p.root, THIRD).unwrap(), his, "undo wrote over a line of his");
    let version = |raw: &str| receipt(raw).unwrap().version;
    let now = version(&read(&p.root, APPROVED).unwrap());
    assert!(now != version(&p.next) && now != version(&p.receipt), "no new receipt");
    assert_eq!(for_delivery(&p.root).unwrap(), p.before);
}

/// GUARD, green today and to stay green: a text that is neither the old nor the new one is the user's, so nothing is finished over it.
#[test]
fn r7_a_cut_off_publication_beside_a_later_edit_touches_nothing() {
    let p = published("r7-cut-edit");
    let his = format!("{}A line the user wrote after the stop.\n", p.before[SOUL]);
    p.cut(&his);
    let disk = active(&p.root).unwrap();
    first_start(&p.root);
    assert_eq!(active(&p.root).unwrap(), disk);
    assert_eq!(read(&p.root, APPROVED).unwrap(), p.receipt);
    assert_eq!(for_delivery(&p.root).unwrap(), p.before);
}

/// The second window: files and receipt are new, only the pointer to the last good set is old. Damage later must not send the seats
/// back to the set before.
#[test]
fn r7_a_new_receipt_without_its_pointer_is_remembered_at_the_next_start() {
    let p = published("r7-pointer");
    fs::write(p.root.join(GOOD), &p.good).unwrap();
    first_start(&p.root);
    fs::write(p.root.join(SOUL), "damaged").unwrap();
    assert_eq!(for_delivery(&p.root).unwrap(), p.after, "the seats got the superseded set");
}

// ── ruling G4: the approved set is read from its archive, never from the disk ──

impl Published {
    /// The worker's file holds a line that nobody has approved, behind the text of this set.
    fn waits_behind(&self, set: &Files) -> String {
        let text = format!("{}A line that waits for his word.\n", set[WORKER]);
        fs::write(self.root.join(WORKER), &text).unwrap();
        text
    }
}

/// A stop at any step of a publication, beside a file that waits: the seats get the old set whole or the new set whole, at once and not
/// only after the next start.
#[test]
fn r7_after_a_stop_at_any_step_the_seats_get_one_whole_set() {
    let p = published("r7-steps");
    p.cut(&p.before[SOUL]);
    p.waits_behind(&p.before);
    assert_eq!(for_delivery(&p.root).unwrap(), p.before, "before the receipt the old set is in force");
    fs::write(p.root.join(SOUL), &p.after[SOUL]).unwrap();
    fs::write(p.root.join(APPROVED), &p.next).unwrap();
    p.waits_behind(&p.after);
    assert_eq!(for_delivery(&p.root).unwrap(), p.after, "the receipt is new and the seats got the superseded set");
}

/// `undo` goes back in the approved set. The file that waits is his and stays as it is, and it still waits.
#[test]
fn r7_undo_goes_back_and_leaves_a_waiting_file_as_it_is() {
    let p = published("r7-undo-waiting");
    let his = p.waits_behind(&p.after);
    undo(&p.root).expect("undo refuses while a line waits");
    assert_eq!(for_delivery(&p.root).unwrap(), p.before);
    assert_eq!(read(&p.root, SOUL).unwrap(), p.before[SOUL]);
    assert_eq!(read(&p.root, WORKER).unwrap(), his, "undo wrote over a line of his");
}

/// Without the archive of the set in force nobody can say what was approved: refused with a sentence, and nothing moves.
#[test]
fn r7_undo_without_the_archive_says_so_and_moves_nothing() {
    let p = published("r7-undo-lost");
    p.waits_behind(&p.after);
    let disk = active(&p.root).unwrap();
    let version = receipt(&p.next).unwrap().version;
    fs::remove_dir_all(p.root.join(archive_path(&version).unwrap())).unwrap();
    let said = undo(&p.root).expect_err("it went back without knowing from where");
    assert!(said.contains("보관본"), "the sentence does not say what is missing: {said}");
    assert_eq!(active(&p.root).unwrap(), disk);
    assert_eq!(read(&p.root, APPROVED).unwrap(), p.next);
}

/// Second reader of `off` beside the base (R7-OFF, 2026-12-23): a file of the first set that he deleted and then approved would be in no
/// set when `off` writes, and `restore_first` would end the program there. The road is closed at the approval: a file that is gone is
/// refused, and an approval of another file keeps its name in the list. So `off` goes through, and the file stays away.
#[test]
fn r7_a_deleted_rule_file_is_not_approved_away_and_off_beside_the_base_goes_through() {
    // 0156-DEPTLINE: with a rule file of his own the department keeps its own set beside the base; one that settled for the base's before
    // reads that
    for settled in ["own", "shared"] {
        a_deleted_rule_file_beside_the_base(settled);
    }
}

fn a_deleted_rule_file_beside_the_base(settled: &str) {
    const HIS: &str = "directives/CUSTOM.md";
    let base = pack_at(&format!("r7-gone-base-{settled}"));
    let dept = base.with_file_name("pack-dept-gone");
    fs::rename(pack_at(&format!("r7-gone-{settled}")), &dept).unwrap();
    fs::write(base.join(".living-rules"), "off\n").unwrap();
    fs::write(dept.join(".living-rules"), "on\n").unwrap();
    let text = "A rule file of his own.\n";
    fs::write(dept.join(HIS), text).unwrap();
    let first = active(&dept).unwrap();
    first_start(&dept);
    let named = || receipt(&read(&dept, APPROVED).unwrap()).unwrap().files.contains_key(HIS);
    assert!(first.contains_key(HIS) && named(), "premise: his file is in the first set and in the list");

    fs::rename(dept.join(HIS), base.with_file_name("moved-custom.md")).unwrap();
    let approve = |file: &str, text: &str| {
        let origin = own::Origin { token_sha256: String::new(), prompt_digest: String::new(), seat: 0, at: 0, by: "test".into() };
        own::take_in(&dept, &[own::Word { file: file.into(), text_sha256: pack::content_hash_pub(text), origin }], &|| Ok(()))
    };
    assert!(own::waiting(&dept).unwrap().iter().all(|c| c.file != HIS), "a file that is gone is offered for approval");
    for said in ["", text] {
        let why = approve(HIS, said).expect_err("a file that is gone was approved");
        assert!(why.contains("승인할 것이 없습니다"), "refused for another reason: {why}");
    }
    // control: the approval itself works here, and it keeps the name of the file that is gone
    let soul = format!("{}A line he approves.\n", read(&dept, SOUL).unwrap());
    fs::write(dept.join(SOUL), &soul).unwrap();
    approve(SOUL, &soul).expect("control: his word for another file");
    assert!(named(), "the approval of another file took his file out of the list");

    fs::write(base.join(".living-rules"), "on\n").unwrap();
    first_start(&base);
    let whose = dept.join("round/_archive/rules-whose");
    assert_eq!(fs::read_to_string(&whose).unwrap(), "own", "a rule file that stands only here is his");
    fs::write(&whose, settled).unwrap();
    assert_eq!(shared_root(&dept), if settled == "own" { &dept } else { &base }.clone(), "premise: whose rules the department reads");
    activation::set(&dept, false, false).expect("off was refused");
    // a pack that reads its own set keeps the line he approved, as every pack does at an `off`
    let (now, line) = (read(&dept, SOUL).unwrap(), "A line he approves.\n");
    assert_eq!(now.matches(line).count(), usize::from(settled == "own"), "{settled}: the line he approved");
    assert_eq!(now.replace(line, "").trim_end(), first[SOUL].trim_end(), "{settled}: `off` took nothing back");
    assert!(!dept.join(HIS).exists() && named(), "the file he deleted came back, or the list forgot it");
}
