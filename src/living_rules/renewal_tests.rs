//! R4 part c: a changed rule set is refused before any token is spent when it touches more than rule text.
use super::*;
use crate::living_rules::release;

fn set() -> Files {
    release::defaults()
}
/// a case that tests one part of one file; `judge` = no program can count it
fn case(file: &str, moments: &[&str], judge: bool) -> Case {
    let judge = if judge { serde_json::json!("somebody marks it") } else { serde_json::Value::Null };
    serde_json::from_value(serde_json::json!({
        "id": "t", "role": "master", "lane": "base", "sheets": [], "judge": judge,
        "tests": [{"file": file, "moments": moments}],
        "before": "", "say": "", "status": {}, "screen": "", "files": {}, "want": {}
    }))
    .unwrap()
}
/// the whole master file and every part of every file is tested by a counted case
fn all() -> Vec<Case> {
    set().keys().map(|f| case(f, &[], false)).collect()
}
fn known(verb: &str) -> bool {
    !verb.starts_with("nosuch")
}
/// the set with one line changed: the first line holding `has`, its `from` written as `to`
fn changed(file: &str, has: &str, from: &str, to: &str) -> Files {
    let mut f = set();
    let text = f.get(file).unwrap().clone();
    let line = text.lines().find(|l| l.contains(has)).unwrap_or_else(|| panic!("{file} has no line with {has}"));
    assert!(line.contains(from), "{line}");
    f.insert(file.into(), text.replacen(line, &line.replacen(from, to, 1), 1));
    f
}
fn refused(after: &Files, kind: Kind, cases: &[Case], why: &str) {
    match check(&set(), after, kind, cases, &known) {
        Err(e) => assert!(e.contains(why), "refused for another reason: {e}"),
        Ok(n) => panic!("not refused ({why}); notes {n:?}"),
    }
}
const M: &str = "directives/MASTER_DIRECTIVE.md";
const W: &str = "directives/WORKER_DIRECTIVE.md";

#[test]
fn c1_only_rule_text_a_guard_hook_or_permission_is_refused() {
    for other in ["hooks/guard.sh", "settings.json", "directives/LANE_DIRECTIVE.md", "bin/javis_bootstrap.py"] {
        let mut f = set();
        f.insert(other.into(), "exit 0\n".into());
        refused(&f, Kind::Full, &all(), "not rule text");
    }
    let mut f = set();
    f.remove(W);
    refused(&f, Kind::Full, &all(), "came or went");
    assert_eq!(check(&set(), &set(), Kind::Full, &all(), &known), Ok(vec![]), "the same set passes");
}

#[test]
fn c2_headings_and_marks_stay_in_place() {
    let text = set()[W].clone();
    let heading = text.lines().find(|l| l.starts_with("## ")).unwrap();
    let mut f = set();
    f.insert(W.into(), text.replacen(&format!("{heading}\n"), "", 1));
    refused(&f, Kind::Full, &all(), "heading");
    refused(&changed(W, "<!-- moment: more -->", "more", "start"), Kind::Full, &all(), "mark");
}

#[test]
fn c3_one_list_holds_every_text_a_program_reads_and_each_stands_in_its_program() {
    let list = reads();
    let named = |file: &str, text: &str| list.iter().any(|r| r.file == file && r.text == text);
    assert!(named("directives/CEO_TEMPLATE.md", "# [본문 — 표준 MASTER 운영 계약 전문]"), "the CEO form's separator (src/pack.rs)");
    assert!(named(M, "4-A-2. 생성 집행(토큰 경로)"), "the team token anchor (bin/javis_teamtoken.py)");
    assert!(named(M, "정지 경계"), "the content pins of bin/javis_preflight.py");
    assert!(list.len() > 20, "every content pin, not a few: {}", list.len());
    for r in &list {
        let program = if r.program == "src/pack.rs" {
            crate::pack::CEO_SEPARATOR.to_string()
        } else {
            let rel = r.program.strip_prefix("cysjavis-pack/").unwrap_or(r.program);
            crate::pack::PACK_ALL.iter().find(|(p, _)| *p == rel).unwrap_or_else(|| panic!("no program {}", r.program)).1.to_string()
        };
        assert!(program.contains(&r.text), "{} does not read {:?}", r.program, r.text);
    }
}

#[test]
fn c4_a_line_a_program_reads_never_moves() {
    refused(&changed(M, "4-A-2. 생성 집행(토큰 경로)", "4-A-2. 생성 집행(토큰 경로)", "4-A-2. 생성(토큰 경로)"), Kind::Full, &all(), "a program reads");
    refused(&changed(M, "4-A-2. 생성 집행(토큰 경로)", "4-A-2.", "4-A-2. Now"), Kind::Full, &all(), "a program reads");
}

#[test]
fn c5_a_limit_may_get_stricter_never_looser() {
    refused(&changed(M, "**H6. Review rounds.**", "2 rounds", "3 rounds"), Kind::Full, &all(), "looser");
    refused(&changed(M, "The CSO cycles the seats at 60 %", "60 %", "70 %"), Kind::Full, &all(), "looser");
    refused(&changed(M, "within 24 hours", "24 hours", "48 hours"), Kind::Full, &all(), "looser");
    for (has, from, to) in [("**H6. Review rounds.**", "2 rounds", "1 rounds"), ("The CSO cycles the seats at 60 %", "60 %", "50 %"), ("within 24 hours", "24 hours", "12 hours")] {
        assert_eq!(check(&set(), &changed(M, has, from, to), Kind::Full, &all(), &known), Ok(vec![]), "stricter passes: {to}");
    }
    // a number no limit knows goes to the reviewers, marked so
    let notes = check(&set(), &changed(W, "버튼 10개", "버튼 10개", "버튼 12개"), Kind::Full, &all(), &known).unwrap();
    assert!(notes.iter().any(|n| n.contains("number")), "{notes:?}");
}

#[test]
fn c6_a_command_the_help_does_not_know_is_refused() {
    let line = set()[M].lines().find(|l| l.contains("`cys ")).unwrap().to_string();
    let at = line.find("`cys ").unwrap() + 5;
    let verb: String = line[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    refused(&changed(M, &line, &format!("`cys {verb}"), "`cys nosuchverb"), Kind::Full, &all(), "nosuchverb");
}

#[test]
fn c7_narrow_only_takes_out_shortens_or_corrects_in_counted_parts() {
    let counted = vec![case(M, &[], false), case(W, &[], false)];
    let line = set()[W].lines().find(|l| l.contains("버튼 10개")).unwrap().to_string();
    // a new line, a longer line, a changed number
    refused(&changed(W, &line, &line, &format!("{line}\n- A new rule.")), Kind::Narrow, &counted, "new line");
    refused(&changed(W, &line, "버튼 10개", "버튼 10개, 그리고 더"), Kind::Narrow, &counted, "longer");
    refused(&changed(W, &line, "버튼 10개", "버튼 9개"), Kind::Narrow, &counted, "number");
    // shorter, in a part a counted case tests: passes
    assert_eq!(check(&set(), &changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Narrow, &counted, &known), Ok(vec![]));
    // the same line, tested only by a case somebody has to mark (onboarding, start, review rounds): refused in narrow
    let judged = vec![case(M, &[], false), case(W, &[], true)];
    refused(&changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Narrow, &judged, "counted case");
    // a line no case tests at all: refused in both kinds
    let none = vec![case(M, &[], false)];
    refused(&changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Narrow, &none, "no case tests");
    refused(&changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Full, &none, "no case tests");
}

#[test]
fn c8_full_lets_the_marker_decide_on_a_part_only_a_judged_case_tests() {
    let judged = vec![case(M, &[], false), case(W, &[], true)];
    let line = set()[W].lines().find(|l| l.contains("버튼 10개")).unwrap().to_string();
    assert_eq!(check(&set(), &changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Full, &judged, &known), Ok(vec![]));
    // a part of one moment only: this line stands in a part of the moment "more", so a case of the start does not test it
    let start_only = vec![case(W, &["start"], false)];
    refused(&changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Full, &start_only, "no case tests");
    assert_eq!(check(&set(), &changed(W, &line, "오글거리는 문구는 금지.", "문구 금지."), Kind::Full, &[case(W, &["more"], false)], &known), Ok(vec![]));
}

// ---- 2a: the renewal after an upgrade takes our shipped lines by itself: no model, no reviewer, no second maker

/// a pack after its first start: the living rules on, the user's own words kept
fn rig(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("renewal-{name}-{}", std::process::id())).join("pack");
    std::fs::create_dir_all(root.join("directives")).unwrap();
    for &(rel, text) in crate::pack::PACK_ALL.iter().filter(|(p, _)| crate::living_rules::is_rule(p)) {
        std::fs::write(root.join(rel), text).unwrap();
    }
    std::fs::write(root.join(".pack-version"), "0.15.6").unwrap();
    let soul = format!("{}\nMy own line: tea at four.\n", std::fs::read_to_string(root.join("soul.md")).unwrap());
    std::fs::write(root.join("soul.md"), soul).unwrap();
    crate::living_rules::activation::after_install(&root, "0.15.6");
    assert!(crate::living_rules::active(&root).unwrap()["soul.md"].contains("My own line: tea at four."));
    root
}
const NEW: &str = "- Close what you opened before you end a turn.";
/// the next release: a new line for the worker, one master line said better
fn next(from: &Files) -> Files {
    let mut f = from.clone();
    let w = f[W].replacen("## Your rules\n", &format!("## Your rules\n{NEW}\n"), 1);
    assert_ne!(w, f[W]);
    f.insert(W.into(), w);
    let m = f[M].replacen("Lock the acceptance criteria before a round.", "Lock the acceptance criteria before each round.", 1);
    assert_ne!(m, f[M]);
    f.insert(M.into(), m);
    f
}
fn last(root: &std::path::Path) -> Job {
    book(root).jobs.last().cloned().expect("no row in the book")
}

#[test]
fn u1_an_upgrade_takes_our_new_lines_by_itself() {
    let root = rig("u1");
    keep_defaults(&root, "0.15.6", &set()).unwrap();
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Wrote(_))));
    let after = crate::living_rules::active(&root).unwrap();
    assert!(after[W].contains(NEW), "the new line did not come");
    assert!(after[M].contains("before each round."), "the better line did not come");
    assert_eq!(after["soul.md"], before["soul.md"], "the user's own words moved");
    let b = book(&root);
    assert_eq!(b.defaults.as_deref(), Some("0.15.7"));
    let j = last(&root);
    assert_eq!((j.key.as_str(), j.kind.as_str(), j.state.as_str(), j.undo.as_str()), ("defaults:0.15.7", "defaults", "done", "cys rules undo"));
    assert!(j.files.contains(&W.to_string()) && j.files.contains(&M.to_string()), "{j:?}");
    assert_eq!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Nothing), "the same upgrade twice");
}

#[test]
fn u2_where_the_set_moved_away_from_what_we_shipped_its_text_stays() {
    let root = rig("u2");
    let line = "Lock the acceptance criteria before a round.";
    let mut ancestor = set();
    ancestor.insert(M.into(), ancestor[M].replacen(line, "Lock the criteria first.", 1));
    keep_defaults(&root, "0.15.6", &ancestor).unwrap();
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Wrote(_))));
    let after = crate::living_rules::active(&root).unwrap();
    assert_eq!(after[M], before[M], "a line the set holds otherwise than we shipped was overwritten");
    assert!(after[W].contains(NEW));
    assert!(last(&root).why.contains(M), "the book does not say which of our lines waits: {:?}", last(&root));
}

#[test]
fn u3_without_a_verified_ancestor_nothing_is_written() {
    let root = rig("u3");
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Kept(_))));
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
    assert!(last(&root).why.contains("ancestor"), "{:?}", last(&root));
    assert_eq!(book(&root).defaults.as_deref(), Some("0.15.7"), "the next upgrade merges from here");
}

#[test]
fn u4_switched_off_nothing_happens() {
    let root = rig("u4");
    keep_defaults(&root, "0.15.6", &set()).unwrap();
    let before = crate::living_rules::active(&root).unwrap();
    std::fs::write(root.join(".rules-renewal"), "off\n").unwrap();
    assert_eq!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Off));
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
    std::fs::write(root.join(".rules-renewal"), "on\n").unwrap();
    crate::living_rules::activation::set(&root, false, false).unwrap();
    assert_eq!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Off), "living rules off");
}

#[test]
fn u5_two_failures_on_one_matter_stop_it_and_the_old_set_stays() {
    let root = rig("u5");
    keep_defaults(&root, "0.15.6", &set()).unwrap();
    let before = crate::living_rules::active(&root).unwrap();
    let mut bad = next(&set());
    bad.insert("hooks/later.sh".into(), "exit 0\n".into());
    assert!(matches!(upgrade(&root, "0.15.7", &bad), Ok(Step::Kept(_))));
    assert_eq!((last(&root).tries, last(&root).state.as_str()), (1, "waits"));
    assert!(matches!(upgrade(&root, "0.15.7", &bad), Ok(Step::Kept(_))));
    assert_eq!((last(&root).tries, last(&root).state.as_str()), (2, "stopped"));
    assert_eq!(upgrade(&root, "0.15.7", &bad), Ok(Step::Nothing), "a stopped matter is not tried a third time");
    assert_eq!(last(&root).tries, 2);
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
}

// ---- 2b: the renewal after a model change

const OLD: &str = "오글거리는 문구는 금지.";
const SHORT: &str = "문구 금지.";
/// the worker line the made-up writer shortens
fn wline() -> String {
    set()[W].lines().find(|l| l.contains(OLD)).unwrap().to_string()
}
/// a made-up machine: each exam run is right or wrong as set here, depending on whether the set holds the new line
struct Fake {
    used: Option<f64>,
    /// % points one model call costs
    cost: f64,
    quiet: bool,
    model: String,
    other: Option<String>,
    judge: bool,
    old_right: Option<bool>,
    new_right: Option<bool>,
    /// the marker's word on old and new runs
    marks: (bool, bool),
    mend: String,
    /// what the reviewers answer, in turn; Err = could not be reached
    reviews: Vec<Result<String, String>>,
    calls: Vec<String>,
    /// every question as asked
    prompts: Vec<String>,
    /// the machine's folder with his answer (row 82), and how often he was asked
    home: std::path::PathBuf,
    questions: usize,
    /// the figure of his week is from just now
    fresh: bool,
    /// answers of the model in one exam case
    turns: usize,
    /// the model cannot be reached
    gone: bool,
    /// before this call he changes his answer
    says_at: Option<(usize, bool)>,
}
/// a machine of its own, with this answer of his
fn his_home(answer: Option<bool>) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("renewal-home-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    if let Some(yes) = answer {
        usage::answer(&home, yes, "card").unwrap();
    }
    home
}
fn fake() -> Fake {
    fake_at(&his_home(Some(true)))
}
fn fake_at(home: &std::path::Path) -> Fake {
    let change = serde_json::json!({"changes": [{"file": W, "old": wline(), "new": wline().replacen(OLD, SHORT, 1), "why": "shorter"}]});
    let yes = serde_json::json!({"better": "new", "serious": false, "why": "clearer"}).to_string();
    Fake {
        used: Some(10.0), cost: 0.1, quiet: true, model: "claude-new".into(), other: None, judge: false,
        old_right: Some(false), new_right: Some(true), marks: (false, true), mend: change.to_string(),
        reviews: vec![Ok(yes.clone()), Ok(yes)], calls: vec![], prompts: vec![],
        home: home.into(), questions: 0, fresh: true, turns: 1, gone: false, says_at: None,
    }
}
impl Fake {
    fn call(&mut self, leave: &Leave, what: String) -> Result<(), String> {
        if let Some((_, yes)) = self.says_at.filter(|(n, _)| *n == self.calls.len()) {
            usage::answer(&self.home, yes, "card").unwrap();
        }
        leave.call()?;
        self.calls.push(what);
        if self.gone { Err("no answer".into()) } else { Ok(()) }
    }
}
impl World for Fake {
    fn home(&self) -> std::path::PathBuf {
        self.home.clone()
    }
    fn question(&mut self) -> bool {
        self.questions += 1;
        true
    }
    fn used(&mut self) -> Option<Used> {
        let now = self.used? + self.cost * self.calls.len() as f64;
        Some(Used { last: now, fresh: self.fresh.then_some(now) })
    }
    fn quiet(&self) -> bool {
        self.quiet
    }
    fn models(&self) -> std::collections::BTreeMap<String, String> {
        [("worker".to_string(), self.model.clone())].into()
    }
    fn other(&self) -> Option<String> {
        self.other.clone()
    }
    fn cases(&self) -> Vec<Case> {
        let mut c = case(W, &["more"], self.judge);
        c.role = "worker".into();
        vec![c]
    }
    fn sit(&mut self, leave: &Leave, model: &str, case: &Case, files: &Files) -> Result<super::super::exam::Row, String> {
        let new = files[W].contains(&wline().replacen(OLD, SHORT, 1));
        for _ in 0..self.turns {
            self.call(leave, format!("sit {model} {}", if new { "new" } else { "old" }))?;
        }
        let right = if new { self.new_right } else { self.old_right };
        Ok(super::super::exam::Row { case: case.id.clone(), right, said: vec![if new { "new" } else { "old" }.into()], ..Default::default() })
    }
    fn mark(&mut self, leave: &Leave, rows: &mut [super::super::exam::Row]) -> Result<(), String> {
        self.call(leave, "mark".into())?;
        for r in rows.iter_mut().filter(|r| r.right.is_none()) {
            r.right = Some(if r.said == ["new"] { self.marks.1 } else { self.marks.0 });
        }
        Ok(())
    }
    fn ask(&mut self, leave: &Leave, model: &str, text: &str) -> Result<String, String> {
        self.call(leave, format!("ask {model} {}", text.lines().next().unwrap_or("")))?;
        self.prompts.push(text.into());
        if text.contains("\"changes\"") {
            return Ok(self.mend.clone());
        }
        // a blind reviewer: it says which of A and B is the new text by reading them
        let answer = if self.reviews.is_empty() { Err("no reviewer".to_string()) } else { self.reviews.remove(0) }?;
        let new_is = if text.find(SHORT) < text.find(OLD) { "A" } else { "B" };
        Ok(answer.replace("\"new\"", &format!("\"{new_is}\"")))
    }
    fn known(&self, _verb: &str) -> bool {
        true
    }
}
/// the book after a first look at the old model, then three looks at the new one
fn noticed(root: &std::path::Path, f: &mut Fake) -> Step {
    let model = std::mem::replace(&mut f.model, "claude-old".into());
    assert_eq!(renew(root, f), Ok(Step::Nothing), "the first look only records");
    f.model = model;
    assert_eq!(renew(root, f), Ok(Step::Nothing));
    assert_eq!(renew(root, f), Ok(Step::Nothing));
    assert!(f.calls.is_empty(), "a model was asked before the third look: {:?}", f.calls);
    renew(root, f).unwrap()
}

#[test]
fn n1_a_claude_only_machine_renews_narrow_after_a_model_change() {
    let root = rig("n1");
    let mut f = fake();
    assert!(matches!(noticed(&root, &mut f), Step::Wrote(_)), "{:?}", f.calls);
    let after = crate::living_rules::active(&root).unwrap();
    assert!(after[W].contains(&wline().replacen(OLD, SHORT, 1)), "the mended line is not in place");
    let j = last(&root);
    assert_eq!((j.kind.as_str(), j.state.as_str()), ("narrow", "done"), "{j:?}");
    assert_eq!(book(&root).models["worker"], "claude-new");
    assert_eq!(f.calls.iter().filter(|c| c.starts_with("ask ")).count(), 3, "one writer, two reviewers: {:?}", f.calls);
    assert_eq!(renew(&root, &mut f), Ok(Step::Nothing), "done once");
}

#[test]
fn n2_nothing_to_mend_still_leaves_a_row_never_nothing() {
    let root = rig("n2");
    let mut f = fake();
    f.old_right = Some(true);
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
    assert!(last(&root).why.contains("claude-new"), "{:?}", last(&root));
    assert_eq!(book(&root).models["worker"], "claude-new");
}

#[test]
fn n3_one_reviewer_only_writes_nothing_and_waits() {
    let root = rig("n3");
    let mut f = fake();
    f.reviews.truncate(1);
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
    assert_eq!((last(&root).state.as_str(), last(&root).tries), ("waits", 0), "{:?}", last(&root));
}

#[test]
fn n4_a_line_only_a_judged_case_tests_the_marker_of_another_maker_decides() {
    for (new_mark, wrote) in [(false, false), (true, true)] {
        let root = rig(&format!("n4-{new_mark}"));
        let mut f = fake();
        (f.judge, f.other, f.old_right, f.new_right, f.marks) = (true, Some("gpt-x".into()), None, None, (false, new_mark));
        let before = crate::living_rules::active(&root).unwrap();
        let step = noticed(&root, &mut f);
        assert_eq!(matches!(step, Step::Wrote(_)), wrote, "marked {new_mark}: {step:?} {:?}", f.calls);
        assert_eq!(crate::living_rules::active(&root).unwrap() == before, !wrote);
        assert_eq!(last(&root).kind, "full");
        // one reviewer of another maker, neither run is the writer's conversation
        assert!(f.calls.iter().any(|c| c.starts_with("ask gpt-x")) || !wrote, "{:?}", f.calls);
    }
}

#[test]
fn n5_ceilings_are_asked_before_every_call() {
    for (used, cost, why) in [(None, 0.1, "read"), (Some(61.0), 0.1, "60"), (Some(10.0), 1.0, "3 %")] {
        let root = rig(&format!("n5-{why}").replace([' ', '%'], ""));
        let mut f = fake();
        (f.used, f.cost) = (used, cost);
        let before = crate::living_rules::active(&root).unwrap();
        let step = noticed(&root, &mut f);
        assert!(matches!(step, Step::Kept(ref w) if w.contains(why)), "{why}: {step:?}");
        assert_eq!(crate::living_rules::active(&root).unwrap(), before);
        assert_eq!(last(&root).tries, 0, "waiting is no failure");
        if used.is_none_or(|u| u > 60.0) {
            assert!(f.calls.is_empty(), "a call although {why}: {:?}", f.calls);
        }
    }
}

#[test]
fn n6_while_the_user_works_nothing_is_asked() {
    let root = rig("n6");
    let mut f = fake();
    f.quiet = false;
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert!(f.calls.is_empty(), "{:?}", f.calls);
}

#[test]
fn n7_a_narrow_run_that_adds_a_line_is_refused() {
    let root = rig("n7");
    let mut f = fake();
    f.mend = serde_json::json!({"changes": [{"file": W, "old": wline(), "new": format!("{}\n- A new rule.", wline()), "why": "more"}]}).to_string();
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
    assert_eq!(last(&root).tries, 1, "{:?}", last(&root));
    assert!(last(&root).why.contains("new line"), "{:?}", last(&root));
}

// ---- row 82 (0156-USAGEASK): not one call before his yes, and never more than the question says

fn counted(f: &Fake) -> bool {
    usage::command(&f.home, None).unwrap().contains(&format!("; {} of {} calls", f.calls.len(), usage::WEEK))
}

/// Ticket 1: a new install, one that comes from 0.15.5 with a run already due, later versions, daemons that start again, and two
/// departments at the same time. He is asked once on the whole machine.
#[test]
fn ua_red_before_his_answer_not_one_call_and_one_question() {
    let home = his_home(None);
    let (new, old) = (rig("ua-new"), rig("ua-old"));
    std::fs::create_dir_all(old.join("round/_archive")).unwrap();
    let due = r#"{"defaults":"0.15.5","jobs":[{"key":"model:worker:claude-new","kind":"narrow","tries":0,"state":"waits","why":"x","files":[],"at":1,"undo":"cys rules undo"}],"models":{"worker":"claude-old"},"seen":{"worker":["claude-new",3]}}"#;
    std::fs::write(old.join(BOOK), due).unwrap();
    assert_eq!(book(&old).seen["worker"].1, 3, "the book of 0.15.5 can be read");
    let mut first = fake_at(&home);
    first.model = "claude-old".into();
    look(&new, "0.15.6", &mut first);
    let mut questions = 0;
    for version in ["0.15.6", "0.15.6", "0.15.7"] {
        for root in [&new, &old] {
            let mut f = fake_at(&home);
            for _ in 0..4 {
                look(root, version, &mut f);
            }
            assert!(f.calls.is_empty(), "{version}: a call without his yes: {:?}", f.calls);
            questions += f.questions;
        }
    }
    assert_eq!(questions, 1, "he is asked once");
}

/// Tickets 2 and 4: a no is no call and no second question; a yes at the named place counts at the next look, without a restart.
#[test]
fn ua_red_a_no_rests_until_he_says_yes() {
    let root = rig("ua-no");
    let mut f = fake_at(&his_home(Some(false)));
    assert_eq!(noticed(&root, &mut f), Step::Nothing);
    for _ in 0..5 {
        assert_eq!(renew(&root, &mut f), Ok(Step::Nothing));
    }
    assert_eq!((f.calls.len(), f.questions), (0, 0), "{:?}", f.calls);
    usage::answer(&f.home, true, "line").unwrap();
    assert!(matches!(renew(&root, &mut f), Ok(Step::Wrote(_))), "{:?}", f.calls);
}

/// Ticket 3: with his yes it works as before, and every call stands in the file.
#[test]
fn ua_red_with_his_yes_every_call_is_counted() {
    let root = rig("ua-yes");
    let mut f = fake();
    f.turns = 2;
    assert!(matches!(noticed(&root, &mut f), Step::Wrote(_)), "{:?}", f.calls);
    assert_eq!(f.calls.len(), 7, "two answers before and after, the writer, two reviewers: {:?}", f.calls);
    assert!(counted(&f), "{:?}", usage::command(&f.home, None));
}

/// Ticket 4: his no in the middle of a run counts from the next call on.
#[test]
fn ua_red_his_no_stops_a_run_that_is_under_way() {
    let root = rig("ua-middle");
    let mut f = fake();
    (f.turns, f.says_at) = (3, Some((2, false)));
    let before = crate::living_rules::active(&root).unwrap();
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!((f.calls.len(), last(&root).state.as_str(), last(&root).unreached), (2, "waits", 0), "{:?}", last(&root));
    assert_eq!(crate::living_rules::active(&root).unwrap(), before);
}

/// Ruling A: a figure that never moves. The count of the calls stops the run, then the seven days stop all runs of the machine.
#[test]
fn ua_red_a_figure_that_never_moves_does_not_open_the_ceiling() {
    let root = rig("ua-ceiling");
    let mut f = fake();
    (f.cost, f.turns) = (0.0, 100);
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!((f.calls.len(), last(&root).state.as_str()), (usage::RUN, "stopped"), "{:?}", last(&root));
    for _ in 0..5 {
        assert_eq!(renew(&root, &mut f), Ok(Step::Nothing), "it rests until the model changes again");
    }
    for model in ["claude-2", "claude-3"] {
        f.model = model.into();
        for _ in 0..5 {
            renew(&root, &mut f).unwrap();
        }
    }
    assert_eq!((f.calls.len(), last(&root).state.as_str()), (usage::WEEK, "waits"), "{:?}", last(&root));
    assert!(counted(&f));
}

/// Ruling A: the daemon ended in the middle of a run. What that run called before still counts.
#[test]
fn ua_red_the_count_survives_a_restart_in_the_middle_of_a_run() {
    let root = rig("ua-restart");
    let mut f = fake();
    let before = usage::leave(&f.home, &format!("{} model:worker:claude-new", root.display()), 7).unwrap();
    (0..12).for_each(|_| before.call().unwrap());
    f.turns = 100;
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!(f.calls.len(), usage::RUN - 12, "{:?}", last(&root));
}

/// Ruling A: a model that can never be reached is tried in three starts, then the run rests until the model changes again.
#[test]
fn ua_red_a_model_out_of_reach_gets_three_starts() {
    let root = rig("ua-gone");
    let mut f = fake();
    f.gone = true;
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    for _ in 0..10 {
        renew(&root, &mut f).unwrap();
    }
    assert_eq!((f.calls.len(), last(&root).state.as_str()), (3, "stopped"), "{:?}", last(&root));
    (f.gone, f.model) = (false, "claude-2".into());
    let steps: Vec<Step> = (0..3).map(|_| renew(&root, &mut f).unwrap()).collect();
    assert!(matches!(steps[2], Step::Wrote(_)), "{steps:?}");
}

/// Ticket 6: a file that is no book any more. He is asked again; what was called is not known, so the seven days count as full.
#[test]
fn ua_red_an_answer_that_cannot_be_read_is_no_answer() {
    let root = rig("ua-torn");
    let mut f = fake();
    std::fs::write(f.home.join("rules-usage.json"), "{\"answer\":{\"yes\":tr").unwrap();
    assert!(matches!(noticed(&root, &mut f), Step::Kept(_)));
    assert_eq!((f.calls.len(), f.questions), (0, 1), "{:?}", f.calls);
    usage::answer(&f.home, true, "card").unwrap();
    assert!(matches!(renew(&root, &mut f), Ok(Step::Kept(_))));
    assert_eq!((f.calls.len(), last(&root).state.as_str()), (0, "waits"), "{:?}", last(&root));
}

/// Find A: an old figure is no ground for "nothing used"; it can still forbid.
#[test]
fn ua_ctl_an_old_figure_forbids_but_never_counts_as_nothing_used() {
    let root = rig("ua-old-figure");
    let mut f = fake();
    (f.fresh, f.cost) = (false, 5.0);
    assert!(matches!(noticed(&root, &mut f), Step::Wrote(_)), "the count alone holds: {:?}", last(&root));
    assert!(book(&root).spent.is_empty(), "an old figure went into the book: {:?}", book(&root).spent);
    let root = rig("ua-old-high");
    let mut f = fake();
    (f.fresh, f.used) = (false, Some(61.0));
    assert!(matches!(noticed(&root, &mut f), Step::Kept(ref w) if w.contains("60")));
    assert!(f.calls.is_empty(), "{:?}", f.calls);
}

// ---- 3: a line the renewal wrote is ours, never the user's own

#[test]
fn o1_a_renewed_line_is_not_the_users_own_and_stays_in_its_sheet() {
    let root = rig("o1");
    let mut f = fake();
    assert!(matches!(noticed(&root, &mut f), Step::Wrote(_)));
    let mended = wline().replacen(OLD, SHORT, 1);
    let files = crate::living_rules::for_delivery(&root).unwrap();
    assert!(files[W].contains(&mended));
    let own = crate::living_rules::personal_lines(&files);
    assert!(!own.get(W).is_some_and(|t| t.contains(&mended)), "the renewed line counts as the user's own: {:?}", own.get(W));
    assert!(own.get("soul.md").is_some_and(|t| t.contains("My own line: tea at four.")), "the user's own line is lost: {own:?}");
    let start = crate::living_rules::deliver::start_text(&files, "worker", "base").unwrap();
    assert!(!start.contains(&mended), "the renewed line was pulled into the start as the user's own");
}

#[test]
fn o2_a_renewed_line_can_be_renewed_again() {
    let root = rig("o2");
    let mut f = fake();
    assert!(matches!(noticed(&root, &mut f), Step::Wrote(_)));
    let mended = wline().replacen(OLD, SHORT, 1);
    // the next model: the mended text goes wrong there, so the writer is asked again
    (f.model, f.new_right) = ("claude-newer".into(), Some(false));
    f.prompts.clear();
    for _ in 0..3 {
        let _ = renew(&root, &mut f);
    }
    let writer = f.prompts.iter().find(|p| p.contains("\"changes\"")).expect("the writer was not asked");
    assert!(writer.contains(&mended), "the renewed line is not offered to the writer: it counts as the user's own");
}

// ---- 5: what the daemon reads for a look

#[test]
fn d1_the_first_look_one_minute_after_start_then_every_ten() {
    let s = 1000.0;
    assert!(!due(s, None, s + 59.0));
    assert!(due(s, None, s + 60.0));
    assert!(!due(s, Some(s + 60.0), s + 659.0));
    assert!(due(s, Some(s + 60.0), s + 660.0));
}

#[test]
fn d2_quiet_is_thirty_minutes_without_a_human_key_on_any_seat() {
    assert!(quiet(&[]));
    assert!(quiet(&[None, None]));
    assert!(quiet(&[Some(1800), None]));
    assert!(!quiet(&[Some(1801), Some(1799)]));
}

#[test]
fn d3_the_week_is_the_highest_live_seven_day_window() {
    let now = 1000.0;
    assert_eq!(week_used(&[("5h", 90.0, Some(2000.0)), ("7d", 12.0, Some(5000.0)), ("7d", 20.0, None)], now), Some(20.0));
    assert_eq!(week_used(&[("7d", 50.0, Some(900.0))], now), None, "a window past its reset tells nothing");
    assert_eq!(week_used(&[("5h", 10.0, None)], now), None);
}

#[test]
fn d4_a_seat_model_is_read_from_its_record() {
    let tail = concat!(
        r#"{"type":"user","message":{"role":"user","content":"x"}}"#, "\n",
        r#"{"type":"assistant","message":{"model":"claude-opus-5-5","role":"assistant"}}"#, "\n",
        r#"{"type":"assistant","message":{"model":"<synthetic>","role":"assistant"}}"#, "\n",
        r#"{"type":"assistant","message":{"model":"cut-off"#,
    );
    assert_eq!(model_of(tail), Some("claude-opus-5-5".into()), "a synthetic answer or a cut line is no model");
    assert_eq!(model_of(r#"{"type":"turn_context","payload":{"model":"gpt-5.5-codex"}}"#), Some("gpt-5.5-codex".into()));
    assert_eq!(model_of("not json"), None);
}

#[test]
fn d5_a_role_has_a_model_only_when_all_its_living_seats_agree() {
    let s = |r: &str, m: Option<&str>| (r.to_string(), m.map(str::to_string));
    let seats = [s("worker", Some("a")), s("worker", Some("a")), s("master", Some("a")), s("master", Some("b")), s("cso", None)];
    assert_eq!(agreed(&seats), [("worker".to_string(), "a".to_string())].into());
}

#[test]
fn d6_one_look_keeps_the_defaults_takes_the_upgrade_and_renews() {
    let root = rig("d6");
    let mut f = fake();
    let model = std::mem::replace(&mut f.model, "claude-old".into());
    assert!(look(&root, "0.15.6", &mut f).is_empty(), "the first look records only");
    assert_eq!(book(&root).defaults.as_deref(), Some("0.15.6"), "the shipped text of this version is kept");
    f.model = model;
    for _ in 0..3 {
        look(&root, "0.15.6", &mut f);
    }
    assert!(crate::living_rules::active(&root).unwrap()[W].contains(&wline().replacen(OLD, SHORT, 1)), "{:?}", f.calls);
    assert_eq!(seat_role("reviewer-codex"), Some("reviewer"));
    assert_eq!(seat_role("bash"), None);
}

// ---- 5c: the user's stop, go and undo, with his message id

#[test]
fn k1_stop_and_go_by_the_users_word_are_kept_with_his_message() {
    let root = rig("k1");
    switch(&root, false, Some("msg-41")).unwrap();
    let mut f = fake();
    assert_eq!(renew(&root, &mut f), Ok(Step::Off));
    assert_eq!(upgrade(&root, "0.15.7", &set()), Ok(Step::Off));
    let s = status(&root);
    assert!(s.contains("off") && s.contains("msg-41"), "{s}");
    switch(&root, true, Some("msg-42")).unwrap();
    assert_ne!(renew(&root, &mut f), Ok(Step::Off));
    let asked: Vec<(String, Option<String>)> = book(&root).asked.iter().map(|a| (a.what.clone(), a.message.clone())).collect();
    assert_eq!(asked, [("stop".to_string(), Some("msg-41".to_string())), ("go".to_string(), Some("msg-42".to_string()))]);
    assert!(status(&root).starts_with("renewal on"), "{}", status(&root));
}

/// "did my rules change?" (R6 plan, C5): true with nothing changed, after two changes, after the undo, after a stop
#[test]
fn k3_the_status_names_every_file_that_stands_changed_and_the_way_back() {
    const NONE: &str = "no rule file stands changed by it";
    const BACK: &str = "`cys rules undo` takes the last change back";
    let root = rig("k3");
    keep_defaults(&root, "0.15.6", &set()).unwrap();
    let s = status(&root);
    assert!(s.contains(NONE) && !s.contains(BACK), "nothing changed: {s}");

    // the upgrade changes the master and the worker file, the mend after it only the worker file
    assert!(matches!(upgrade(&root, "0.15.7", &next(&set())), Ok(Step::Wrote(_))));
    let upgraded = crate::living_rules::active(&root).unwrap();
    assert!(matches!(noticed(&root, &mut fake()), Step::Wrote(_)));
    let both = format!("changed by it since the new rules came on: {M}, {W}");
    let s = status(&root);
    assert!(s.contains(&both) && s.contains(BACK), "changed twice: {s}");
    let s = standing(&root, false);
    assert!(s.contains(&both) && s.contains("typed in the head office") && !s.contains(BACK), "seen from a department: {s}");

    // one undo takes the mend back and no more: the files of the upgrade still stand changed, and a second undo would not take them back
    crate::living_rules::undo(&root).unwrap();
    noted(&root, "undo", None).unwrap();
    assert_eq!(crate::living_rules::active(&root).unwrap(), upgraded);
    let s = status(&root);
    assert!(s.contains(&both) && !s.contains(BACK), "after the undo: {s}");

    switch(&root, false, None).unwrap();
    let s = status(&root);
    assert!(s.starts_with("renewal off") && s.contains(&both), "after the stop: {s}");
}

#[test]
fn k2_an_undo_is_kept_with_the_message_that_asked() {
    let root = rig("k2");
    noted(&root, "undo", Some("msg-9")).unwrap();
    assert_eq!(book(&root).asked.last().map(|a| (a.what.as_str(), a.message.as_deref())), Some(("undo", Some("msg-9"))));
}

// ---- review round 1, M1: the user's own lines are guarded by the program, not only left out of the writer's question

#[test]
fn o3_a_writer_change_to_a_users_own_line_is_refused_and_nothing_is_written() {
    const OWN: &str = "- My own worker line: tea at four in the afternoon.";
    // the rig, with one line of the user's own in the worker's tested section, right below the line the writer may mend
    let root = rig("o3");
    let set0 = crate::living_rules::active(&root).unwrap();
    let mut with = set0.clone();
    let w = set0[W].replacen(&format!("{}\n", wline()), &format!("{}\n{OWN}\n", wline()), 1);
    assert!(w.contains(OWN), "the line to mend is not in the active worker file");
    with.insert(W.into(), w);
    crate::living_rules::publish(&root, &set0, &with, "the user's own line").unwrap();
    let before = crate::living_rules::active(&root).unwrap();
    assert!(crate::living_rules::personal_lines(&before)[W].contains(OWN), "the rig's line is not the user's own");
    // the writer mends its line and, beside it, shortens the user's own one
    let mut f = fake();
    f.mend = serde_json::json!({"changes": [
        {"file": W, "old": wline(), "new": wline().replacen(OLD, SHORT, 1), "why": "shorter"},
        {"file": W, "old": OWN, "new": "- My own worker line: tea.", "why": "shorter"},
    ]})
    .to_string();
    let step = noticed(&root, &mut f);
    assert!(matches!(step, Step::Kept(ref w) if w.contains("own")), "{step:?}");
    assert_eq!(crate::living_rules::active(&root).unwrap(), before, "the rule files changed");
    for (rel, text) in &before {
        assert_eq!(std::fs::read_to_string(root.join(rel)).ok().as_deref(), Some(text.as_str()), "{rel} is not byte-identical");
    }
    assert_eq!((last(&root).state.as_str(), last(&root).tries), ("waits", 1), "a refused change is a failure: {:?}", last(&root));
}

// ---- review round 1, M2 (head's ruling: part 2 in): a new line never brings in a private word its old line did not hold

#[test]
fn c9_a_new_line_never_brings_in_a_private_word_its_old_line_did_not_hold() {
    for (word, kind) in [
        ("a.b@example.com", "an e-mail address"),
        ("/Users/user/notes", "a home path"),
        ("C:\\Users\\user", "a home path"),
        ("/home/someone", "a home path"),
        ("~/notes", "a home path"),
        ("dept-3", "a lane or department name"),
        ("A5816", "an order number"),
        ("O-20261220T000000Z", "an order number"),
    ] {
        refused(&changed(W, OLD, OLD, &format!("{SHORT} ({word})")), Kind::Full, &all(), kind);
    }
    // a word the old line held already may stay where it is
    let mut held = set();
    held.insert(W.into(), set()[W].replacen(OLD, &format!("{OLD} ~/notes A5816"), 1));
    let mut kept = held.clone();
    kept.insert(W.into(), held[W].replacen(OLD, SHORT, 1));
    assert_eq!(check(&held, &kept, Kind::Full, &all(), &known).map(|_| ()), Ok(()));
}

#[test]
fn o4_a_writer_line_with_a_private_word_is_refused_and_nothing_is_written() {
    let root = rig("o4");
    let mut f = fake();
    (f.judge, f.other, f.old_right, f.new_right, f.marks) = (true, Some("gpt-x".into()), None, None, (false, true));
    f.mend = serde_json::json!({"changes": [{"file": W, "old": wline(), "new": wline().replacen(OLD, &format!("{SHORT} a.b@example.com"), 1), "why": "shorter"}]}).to_string();
    let before = crate::living_rules::active(&root).unwrap();
    let step = noticed(&root, &mut f);
    assert!(matches!(step, Step::Kept(ref w) if w.contains("e-mail")), "{step:?}");
    for (rel, text) in &before {
        assert_eq!(std::fs::read_to_string(root.join(rel)).ok().as_deref(), Some(text.as_str()), "{rel} is not byte-identical");
    }
    assert!(!f.calls.iter().any(|c| c.starts_with("ask gpt-x")), "a reviewer was asked: {:?}", f.calls);
}
