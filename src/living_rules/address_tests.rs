//! 0156-ADDRESS. The new sheet for every seat has the field "Preferred address [ ]", and it says that no other line counts. So the word the
//! user chose in his old file has to stand in it after the switch-over, or every seat calls him by the default.
use super::*;

const SOUL: &str = "soul.md";
const HINT: &str = "- **오너 호칭**: (원하는 호칭을 적어라 — 비어 있으면 master 는 따로 정한 호칭 없이 \"오너\"라고 부른다)";
/// Our own sentence in more than a hundred releases. It looks like a field that he filled.
const OURS: &str = "- **오너 호칭: master는 오너를 \"주인님\"으로 호칭한다** (오너가 다른 호칭을 원하면 이 줄을 수정하라)";
/// The same in 44 releases.
const OURS_LATER: &str = "- **오너 호칭(제품 출하 기본값): master는 오너를 \"주인님\"으로 호칭한다** — 오너가 정한 값이";
const HIS: &str = "- **오너 호칭**: 대표님";

/// A pack from before the switch-over with this line in the place of our hint.
fn saying(case: &str, line: &str) -> PathBuf {
    let root = pack_at(case);
    let text = read(&root, SOUL).unwrap();
    assert_eq!(text.matches(HINT).count(), 1, "premise: the field of the old file");
    fs::write(root.join(SOUL), text.replacen(HINT, line, 1)).unwrap();
    root
}
fn department(of: &Path, name: &str, line: &str) -> PathBuf {
    let dept = of.with_file_name(format!("pack-dept-{name}"));
    fs::rename(saying(&format!("address-dept-{name}"), line), &dept).unwrap();
    dept
}
/// What stands between the brackets of the one field in this text.
fn field(text: &str) -> String {
    let all: Vec<&str> = text.split("Preferred address [").skip(1).map(|rest| rest.split_once("]. Every role").expect("a broken field").0).collect();
    assert_eq!(all.len(), 1, "one field: {all:?}");
    all[0].to_owned()
}
fn here(root: &Path) -> String {
    field(&read(root, SOUL).unwrap())
}

#[test]
fn address_his_word_stands_in_the_field_and_nothing_else_of_the_sheet_moves() {
    let root = saying("address-his", HIS);
    first_start(&root);
    current(&root).expect("no switch-over");
    assert_eq!(here(&root), "대표님");
    let text = read(&root, SOUL).unwrap();
    let empty = text.replacen("Preferred address [대표님].", "Preferred address [ ].", 1);
    let behind = empty.strip_prefix(activation::shipped()[SOUL].as_str()).expect("another line of the sheet was changed");
    assert_eq!(behind.trim_start_matches('\n'), format!("{HIS}\n"), "his line does not stand behind the sheet as it was");
    for role in ["master", "cso", "worker", "reviewer", "overseer"] {
        let start = deliver::start_text(&for_delivery(&root).unwrap(), role, "base").unwrap();
        assert_eq!(field(&start), "대표님", "the start of the {role}");
    }
}

#[test]
fn address_the_word_is_the_rest_of_his_line_in_each_way_to_write_it() {
    for (n, (line, word)) in [
        // the head office of the owner's own Mac, 2026-12-20
        ("- **오너 호칭: 모든 좌석은 오너를 \"주인님\"으로 부른다** — 오너가 정한 값이다(2026-12-20).", "모든 좌석은 오너를 \"주인님\"으로 부른다 — 오너가 정한 값이다(2026-12-20)."),
        ("오너 호칭 :  사장님  ", "사장님"),
        ("- **오너 호칭**: 김 대표님\r", "김 대표님"),
        // our hint is still there and he wrote below it
        (format!("{HINT}\n{HIS}").as_str(), "대표님"),
    ]
    .into_iter()
    .enumerate()
    {
        let root = saying(&format!("address-way-{n}"), line);
        first_start(&root);
        assert_eq!(here(&root), word, "{line}");
    }
}

/// Both older sentences of ours told him to change the word inside that very line, and 44 releases have a bracket before the colon.
#[test]
fn address_a_word_changed_inside_an_older_line_of_ours_counts_too() {
    let changed = |line: &str| line.replacen("주인님", "대표님", 1);
    for (n, (line, word)) in [
        (changed(OURS), "master는 오너를 \"대표님\"으로 호칭한다 (오너가 다른 호칭을 원하면 이 줄을 수정하라)"),
        (changed(OURS_LATER), "master는 오너를 \"대표님\"으로 호칭한다 — 오너가 정한 값이"),
        ("- **오너 호칭(제품 출하 기본값)**: 대표님".to_owned(), "대표님"),
    ]
    .into_iter()
    .enumerate()
    {
        let root = saying(&format!("address-inside-{n}"), &line);
        first_start(&root);
        assert_eq!(here(&root), word, "{line}");
    }
}

/// Green before the cure too: what must not change.
#[test]
fn address_a_line_of_ours_or_an_empty_one_is_no_word_of_his() {
    // an old line of ours that stayed above a line of his, and a sentence that only speaks about the address
    let (marked, about) = (format!("{OURS}{}", older::MARK), "- 오너 호칭(기본 \"주인님\")을 다른 문서가 다시 정하지 않는다: 예외 없음");
    for (n, line) in [HINT, OURS, OURS_LATER, "- **오너 호칭**:", "- **오너 호칭**:   ", "", marked.as_str(), about].into_iter().enumerate() {
        let root = saying(&format!("address-none-{n}"), line);
        first_start(&root);
        current(&root).expect("no switch-over");
        assert_eq!(here(&root), " ", "{line}");
    }
}

#[test]
fn address_off_and_undo_give_his_file_back_and_on_brings_the_word_again() {
    let root = saying("address-off", HIS);
    let before = active(&root).unwrap();
    first_start(&root);
    assert_eq!(here(&root), "대표님");
    activation::set(&root, false, false).unwrap();
    assert!(active(&root).unwrap() == before, "off does not give his files back byte for byte");
    activation::set(&root, false, true).unwrap();
    assert_eq!(here(&root), "대표님");
    let other = saying("address-undo", HIS);
    let before = active(&other).unwrap();
    first_start(&other);
    undo(&other).unwrap();
    assert!(active(&other).unwrap() == before, "undo does not give his files back byte for byte");
}

/// The next release comes with a new sentence: the daemon's own renewal takes it and leaves his word, and nothing waits for an approval.
#[test]
fn address_the_next_renewal_keeps_his_word() {
    const NEW: &str = "[D062] A sentence of the next release.";
    let root = saying("address-next", HIS);
    first_start(&root);
    assert!(own::waiting(&root).unwrap().is_empty(), "the sheet counts as changed by hand");
    renewal::keep_defaults(&root, "0.15.6", &activation::shipped()).unwrap();
    let mut next = activation::shipped();
    let sheet = next.get_mut(SOUL).unwrap();
    let below = sheet.lines().find(|l| l.starts_with("[D062]")).expect("premise: a line further down").to_owned();
    *sheet = sheet.replacen(&below, &format!("{below}\n{NEW}"), 1);
    assert!(matches!(renewal::upgrade(&root, "0.15.7", &next), Ok(renewal::Step::Wrote(_))));
    assert!(read(&root, SOUL).unwrap().contains(NEW), "the new sentence did not come");
    assert_eq!(here(&root), "대표님");
    assert!(own::waiting(&root).unwrap().is_empty(), "the sheet counts as changed by hand");
}

#[test]
fn address_a_department_takes_the_word_of_the_base_unless_it_has_its_own() {
    // it runs its own rules while the base is off
    let base = saying("address-base", HIS);
    fs::write(base.join(".living-rules"), "off").unwrap();
    let there = active(&base).unwrap();
    let plain = department(&base, "plain", OURS_LATER);
    let own = department(&base, "own", "- **오너 호칭**: 팀장님");
    for (dept, word) in [(&plain, "대표님"), (&own, "팀장님")] {
        first_start(dept);
        current(dept).expect("no switch-over");
        assert_eq!(shared_root(dept), *dept, "premise: rules of its own");
        assert_eq!(here(dept), word);
    }
    assert!(active(&base).unwrap() == there, "the base was written");
    // it reads the rules of the base
    let base = saying("address-shared", HIS);
    first_start(&base);
    let linked = base.with_file_name("pack-dept-linked");
    fs::create_dir_all(&linked).unwrap();
    assert_eq!(field(&for_delivery(&linked).unwrap()[SOUL]), "대표님");
    // nobody has chosen a word: the default, as now
    let base = pack_at("address-nobody");
    fs::write(base.join(".living-rules"), "off").unwrap();
    let dept = department(&base, "nobody", OURS);
    first_start(&dept);
    assert_eq!(here(&dept), " ");
}
