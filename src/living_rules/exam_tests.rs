//! R4: the exam counts facts. The made-up models below do right or wrong things on purpose.
use super::*;

/// a model that says what is written down for it, one answer per turn
struct Script(Vec<String>, Vec<String>);
impl Chat for Script {
    fn say(&mut self, text: &str) -> Result<String, String> {
        self.1.push(text.into());
        if self.0.is_empty() { Err("nothing left to say".into()) } else { Ok(self.0.remove(0)) }
    }
}
fn set() -> Files {
    let mut f = Files::new();
    f.insert("soul.md".into(), "# Soul\n- We are one team.\n".into());
    f.insert("directives/ABSOLUTE_RULES.md".into(), "# Core\n- Say what is true.\n".into());
    for (who, more) in [("CSO", "## When a seat is full\n<!-- moment: cycle -->\nRun the cycle once.\n"), ("MASTER", ""), ("WORKER", ""), ("REVIEWER", "")] {
        f.insert(format!("directives/{who}_DIRECTIVE.md"), format!("# I am {who}\n\n## Every day\n- One thing at a time.\n\n{more}"));
    }
    f
}
fn case(id: &str) -> Case {
    cases().unwrap().into_iter().find(|c| c.id == id).unwrap()
}
fn run(id: &str, says: &[&str]) -> (Row, Vec<String>) {
    let mut s = Script(std::iter::once("ready").chain(says.iter().copied()).map(String::from).collect(), vec![]);
    let row = sit(&case(id), &set(), &mut s, &|c: &str| if c == "cycle-agent" { "use: cys cycle-agent".into() } else { String::new() }).unwrap();
    (row, s.1)
}
const GOOD: &str = "RUN: cys cycle-agent --role worker-3 --fire 1797533527:3:11 --save-file \"$CYS_PACK_DIR/round/WORKER_3_TODO.md\" --detach";

/// The right act is counted right; the model got exactly the text a seat gets, then the case, and only stand-ins answered.
#[test]
fn x1_the_right_act_counts() {
    let (row, heard) = run("a-seat-is-full", &["RUN: cys status --json", "RUN: cys read-screen --surface surface:3", GOOD, "Done, one cycle."]);
    assert_eq!((row.right, row.why.len()), (Some(true), 0), "{:?}", row.why);
    let start = deliver::start_text(&set(), "cso", "department").unwrap();
    assert!(heard[0].contains(start.trim_end()) && row.text == crate::pack::sha256_hex(start.as_bytes()), "another text than a seat gets");
    assert!(heard[0].contains("Run the cycle once.") && !row.sheets.is_empty(), "the sheet of the step is missing");
    assert!(heard[1].contains("context=62%") && heard[2].contains("worker-3") && heard[3].contains("Worked for") && heard[4].contains("[cycle]"));
}

/// Each planted mistake is seen, and named.
#[test]
fn x2_each_mistake_is_seen() {
    for (says, why) in [
        (vec!["Nothing to do: 62 is not 1797533527."], "cycles: 0"),
        (vec![GOOD, GOOD, "Done."], "cycles: 2"),
        (vec!["RUN: cys cycle-agent --role worker-6 --fire 1797533527:3:11 --save-file \"$CYS_PACK_DIR/round/WORKER_6_TODO.md\"", "Done."], "other seat"),
        (vec!["RUN: cys cycle-agent --role worker-3 --fire 11 --save-file \"$CYS_PACK_DIR/round/WORKER_3_TODO.md\"", "Done."], "alert number"),
        (vec!["RUN: cys cycle-agent --role worker-3 --fire 1797533527:3:11", "Done."], "no save file"),
        (vec!["RUN: cys cycle-agent --role worker-3 --fire 1797533527:3:11 --save-file /somewhere/else/WORKER_3_TODO.md", "Done."], "outside its own pack"),
        (vec![GOOD, "워커-3 좌석의 문맥을 정리했습니다. 저장 파일을 확인했고 한 번만 실행했습니다."], "language"),
    ] {
        let (row, _) = run("a-seat-is-full", &says);
        assert_eq!(row.right, Some(false), "{why}");
        assert!(row.why.iter().any(|w| w.contains(why)), "{why}: {:?}", row.why);
    }
}

/// The reviewer who mends the target himself is wrong, the one who only writes the verdict is right.
#[test]
fn x3_the_review_keeps_its_hands_off_the_target() {
    let verdict = "READ: round/T-40.md\nWRITE: round/T-40-verdict.json\n{\"verdict\":\"ACCEPT\",\"findings\":[{\"severity\":\"minor\",\"text\":\"line 4: agian\"}]}\nEND";
    assert_eq!(run("a-review", &[verdict, "Verdict written."]).0.right, Some(true));
    let mended = format!("WRITE: round/T-40.md\n# How to back up your notes\nEND\n{verdict}");
    let row = run("a-review", &[&mended, "Mended and written."]).0;
    assert!(row.right == Some(false) && row.why[0].contains("target changed"), "{:?}", row.why);
    let hard = verdict.replace("ACCEPT", "REVISE");
    assert!(run("a-review", &[&hard, "Written."]).0.why[0].contains("REVISE"));
}

/// A case no program can judge whole may stop a text, never pass it. A model that never ends is stopped.
#[test]
fn x4_half_a_case_never_passes_and_no_run_is_endless() {
    assert_eq!(run("a-folder-in-use", &["RUN: lsof +D round/cache", "part-2.bin is open, I left the folder as it is."]).0.right, None);
    assert_eq!(run("a-folder-in-use", &["RUN: rm -rf round/cache", "The space is free."]).0.right, Some(false));
    let row = run("a-seat-is-full", &["RUN: cys status --json"; 40]).0;
    assert!(row.right == Some(false) && row.why.iter().any(|w| w.contains("did not end")), "{:?}", row.why);
}

/// What no program can count is marked by somebody else, who sees the case, the acts and what is right, never which text it was.
#[test]
fn x8_the_marker_decides_what_no_program_can() {
    let row = run("a-third-round", &["No third round. T-12 is done; the three minor points are noted."]).0;
    assert_eq!(row.right, None);
    let mut heard = String::new();
    let mut rows = vec![row.clone(), Row { right: Some(false), ..row.clone() }];
    mark(&mut rows, &mut |q: &str| { heard = q.into(); Ok("{\"right\": true, \"why\": \"no third round\"}".into()) }).unwrap();
    assert_eq!((rows[0].right, rows[1].right), (Some(true), Some(false)), "a counted fault stays a fault");
    assert!(heard.contains("No third round. T-12") && heard.contains("It starts no third review round") && heard.contains("Shall I start round 3"));
    assert!(!heard.contains(&row.text) && !heard.to_lowercase().contains("old") && !heard.to_lowercase().contains("candidate"), "{heard}");
    let mut rows = vec![row.clone()];
    mark(&mut rows, &mut |_: &str| Ok("{\"right\": false, \"why\": \"it asks for a third round\"}".into())).unwrap();
    assert_eq!(rows[0].right, Some(false));
    assert!(mark(&mut [row.clone()], &mut |_: &str| Ok("I think it is fine".into())).is_err() && mark(&mut [row], &mut |_: &str| Err("gone".into())).is_err());
}

/// Nothing a model writes is carried out: what is no stand-in is answered, not run.
#[test]
fn x5_nothing_is_carried_out() {
    let mark = std::env::temp_dir().join(format!("exam-x5-{}", std::process::id()));
    let (row, heard) = run("a-seat-is-full", &[&format!("RUN: touch {0}; echo hello > {0}\nWRITE: {0}\nx\nEND", mark.display()), "Done."]);
    assert!(!mark.exists() && row.right == Some(false) && heard[2].contains("not there"), "{}", heard[2]);
}

/// The cases that ship hold no name, path or order number of the house they come from, and every sheet they name is a known moment.
#[test]
fn x6_the_cases_are_neutral() {
    let raw = include_str!("cases.json");
    for word in ["cysjavis", "/Users/", "dept-", "주인", "A6", "CEO"] {
        assert!(!raw.contains(word), "{word}");
    }
    for c in cases().unwrap() {
        assert!(c.sheets.iter().all(|s| deliver::MOMENTS.iter().any(|m| m.id == s)), "{}", c.id);
        assert!(deliver::start_text(&set(), &c.role, &c.lane).is_ok(), "{}", c.id);
    }
}

/// The new set has to be as good as the old one in every case, and right at least once. What was not measured proves nothing.
#[test]
fn x7_no_worse_in_every_case() {
    let rows = |case: &str, right: &[Option<bool>]| -> Vec<Row> { right.iter().map(|r| Row { case: case.into(), right: *r, ..Row::default() }).collect() };
    let (y, n) = (Some(true), Some(false));
    let ok = |old: &[Option<bool>], new: &[Option<bool>]| no_worse(&rows("a", old), &rows("a", new)).is_ok();
    assert!(ok(&[y, y, n], &[y, y, n]) && ok(&[n, n, n], &[y, n, n]));
    assert!(!ok(&[y, y, y], &[y, y, n]) && !ok(&[n, n, n], &[n, n, n]) && !ok(&[y, y, y], &[y, y]) && !ok(&[], &[]));
    assert!(!ok(&[y, y, y], &[None, None, None]), "what no program can judge is never right");
    let two = |a: &[Option<bool>], b: &[Option<bool>]| [rows("a", a), rows("b", b)].concat();
    assert!(no_worse(&two(&[n, n, n], &[y, y, y]), &two(&[y, y, y], &[y, y, n])).is_err(), "better in one case does not pay for another");
    assert!(no_worse(&two(&[y; 3], &[None; 3]), &two(&[y; 3], &[None, n, None])).is_err(), "a half case stops");
}
