//! 0156-CRLFMARK. The mark between the CEO's part and the master text, in a sheet that an editor on Windows saved with its own line ends.
//! The bytes break it on every system, so these tests run everywhere.
use super::*;

const TYPED: &str = "A line typed on Windows.";

fn windows(text: &str) -> String {
    text.replace('\n', "\r\n")
}
/// The head's sheet as it stands, saved again on Windows, with `more` at its end.
fn save_on_windows(root: &Path, more: &str) {
    let text = windows(&(read(root, MASTER).unwrap() + more));
    fs::write(root.join(MASTER), text).unwrap();
}
fn marks(text: &str) -> usize {
    text.lines().filter(|l| *l == "# [본문 — 표준 MASTER 운영 계약 전문]").count()
}

#[test]
fn crlfmark_the_switch_over_comes_and_off_gives_his_bytes_back() {
    let root = pack_at("crlf-over");
    promote_fixture(&root);
    save_on_windows(&root, "");
    let old = active(&root).unwrap();
    first_start(&root);
    let (files, _, list) = current(&root).expect("the switch-over is refused");
    assert_eq!(files[MASTER], release::defaults()[CEO]);
    assert!(list.personal.is_empty(), "lines of ours stand as his");
    let dept = root.with_file_name("pack-dept-check");
    assert_eq!(for_delivery(&dept).unwrap()[MASTER], release::defaults()[MASTER]);
    activation::set(&root, false, false).unwrap();
    assert!(active(&root).unwrap() == old, "off does not bring his bytes back");
    activation::set(&root, false, true).unwrap();
    assert_eq!(for_delivery(&root).unwrap()[MASTER], release::defaults()[CEO]);
}

/// The rules are off and he saves the head's sheet on Windows, with a line of his own.
#[test]
fn crlfmark_the_next_on_keeps_the_ceo_part() {
    let root = pack_at("crlf-back");
    promote_fixture(&root);
    first_start(&root);
    activation::set(&root, false, false).unwrap();
    save_on_windows(&root, &format!("{TYPED}\n"));
    activation::set(&root, false, true).unwrap();
    let files = for_delivery(&root).unwrap();
    assert_eq!(files[MASTER], release::defaults()[CEO], "the head office starts without the CEO part");
    let there = read(&root, MASTER).unwrap();
    assert_eq!((marks(&there), there.matches(TYPED).count()), (1, 1), "the sheet is not the CEO part, the living text and his line");
}

/// The head office is given the master text first and the CEO part behind it (today by the sheet `start`, not in the start itself); the
/// permanent passages of that part stand in the start itself. A department gets nothing of that part.
#[test]
fn crlfmark_the_ceo_part_comes_behind_the_master_text() {
    let mut files = release::defaults();
    let whole = files[CEO].clone();
    let (head, body) = whole.split_once(pack::CEO_SEPARATOR).unwrap();
    let of_head = head.lines().find(|l| l.len() > 60 && !body.contains(l)).unwrap();
    let forever = permanent::required("base", "master").unwrap().into_iter().map(|(_, t)| permanent::norm(&t));
    let forever: Vec<String> = forever.filter(|t| permanent::norm(head).contains(t)).collect();
    assert!(!forever.is_empty(), "premise: the CEO part has permanent passages");
    // the master text begins with its own card for each lane
    let card = |lane: &str| body.split(&format!("<!-- lane: {lane} -->\n")).nth(1).unwrap().lines().next().unwrap();
    let mut wrong = vec![];
    for (form, text) in [("plain", whole.clone()), ("windows", windows(&whole))] {
        files.insert(MASTER.into(), text);
        // all that a master of this lane is given
        let given = |lane: &str| {
            let cut = deliver::cut(&files, "master", lane, &personal_lines(&files)).unwrap();
            cut.sheets.iter().fold(cut.start, |all, s| all + &s.text)
        };
        let start = permanent::norm(&deliver::cut(&files, "master", "base", &personal_lines(&files)).unwrap().start);
        if let Some(lost) = forever.iter().find(|t| !start.contains(*t)) {
            wrong.push(format!("{form}: a permanent passage of the CEO part is not in the start: {lost}"));
        }
        let (base, dept) = (given("base"), given("department"));
        let master = base.find(card("base"));
        let ceo: Vec<usize> = base.match_indices(of_head).map(|m| m.0).collect();
        if ceo.len() != 1 || !master.is_some_and(|m| m < ceo[0]) {
            wrong.push(format!("{form}: head office, master text at {master:?}, CEO part at {ceo:?}"));
        }
        if dept.contains(of_head) {
            wrong.push(format!("{form}: a department gets the CEO part"));
        }
        if !dept.contains(card("department")) {
            wrong.push(format!("{form}: a department gets no master text"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The first department and the last one put the sheet together and take it apart; neither is a change of the text.
#[test]
fn crlfmark_an_approved_set_counts_in_both_forms() {
    let mut plain = release::defaults();
    let (head, body) = {
        let (h, b) = plain[CEO].split_once(pack::CEO_SEPARATOR).unwrap();
        (windows(h), windows(b))
    };
    plain.insert(MASTER.into(), body.clone());
    let list = sums(&plain);
    let mut whole = plain.clone();
    whole.insert(MASTER.into(), format!("{head}{}{body}", windows(pack::CEO_SEPARATOR)));
    assert!(crate::rules_approved::matches_files(&whole, &list), "put together, the same text counts as changed");
    // control: one word more is a change
    whole.get_mut(MASTER).unwrap().push_str("more");
    assert!(!crate::rules_approved::matches_files(&whole, &list));
}

#[test]
fn crlfmark_one_place_finds_both_spellings() {
    let lf = format!("head{}body\n", pack::CEO_SEPARATOR);
    assert_eq!(pack::split_ceo(&lf), Some(("head", "body\n")));
    assert_eq!(pack::split_ceo(&windows(&lf)), Some(("head", "body\r\n")));
    assert_eq!(pack::split_ceo("# [본문 — 표준 MASTER 운영 계약 전문]\n"), None);
}
