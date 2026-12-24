//! CEO A5963, A5975 and A5998. The names are the ones of round/_evidence/A5963/RED-TEXTS-717.tsv and RED-TEXTS-R2-717.tsv.
use super::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;

const PUBLISH: &str = "mcp__claude-artifacts__publish_version";

fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("cys-conn-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(d.join(".cys")).unwrap();
    d
}
const REASON: &str = "읽기만 하는 우리 회사 도구입니다";
const STOCK: &str = "mcp__our-shop__get_stock";
const REVIEWER_STOCK: &str = "reviewer mcp__our-shop__get_stock";

/// The daemon: it signs for the head only, and it is the only one who knows what is signed.
#[derive(Default)]
struct Fake {
    not_head: bool,
    silent: bool,
    feed_down: bool,
    signed: RefCell<BTreeSet<String>>,
    shown: RefCell<Vec<String>>,
}
impl Fake {
    fn holds(&self, words: &str) -> Option<bool> {
        (!self.silent).then(|| self.signed.borrow().contains(words))
    }
    fn with<T>(&self, act: impl FnOnce(&Daemon) -> T) -> T {
        let signs = |words: &str| match self.not_head {
            true => Err("부서장 자리가 아닙니다".to_string()),
            false => Ok(self.signed.borrow_mut().insert(words.to_string())).map(|_| "master surface:1 (s-1)".to_string()),
        };
        let shows = |title: &str, body: &str| match self.feed_down {
            true => Err("no feed".to_string()),
            false => Ok(self.shown.borrow_mut().push(format!("{title}\n{body}"))),
        };
        act(&Daemon { holds: &|w| self.holds(w), signs: &signs, shows: &shows })
    }
    fn open(&self, pack: &Path, role: &str, tool: &str) -> Result<String, String> {
        self.with(|d| open(pack, role, tool, REASON, d))
    }
    fn close(&self, pack: &Path, role: &str, tool: &str) -> Result<String, String> {
        self.with(|d| close(pack, role, tool, "", d))
    }
    /// The hook's question, without a time-limited yes.
    fn asks(&self, pack: &Path, role: &str, tool: &str) -> Result<(), String> {
        judge(pack, role, tool, |_| false, |w| self.holds(w))
    }
}
fn counted(pack: &Path, outcome: &str) -> Vec<String> {
    checks::read(pack).0.into_iter().filter(|r| r.check == CONNECTOR_TOOL && r.outcome == outcome).map(|r| r.name).collect()
}

#[test]
fn a5963_a_reading_role_is_refused_every_name_that_is_not_listed() {
    for role in ["cso", "cso-1", "reviewer", "reviewer-codex", "reviewer-gemini", "planner"] {
        for tool in [PUBLISH, "Mcp__Claude-Artifacts__Publish_Version", "mcp__brand-new__do_it", "mcp__claude-artifacts__read_file", "mcp__coding-brain__delete_card", "mcp__x", "mcp__"] {
            match decide(role, tool, false) {
                Verdict::Refuse(say) => assert!(say.contains(tool), "A5963-1 {say}"),
                other => panic!("A5963-1 {role} may use {tool}: {other:?}"),
            }
        }
        let Verdict::Refuse(say) = decide(role, STOCK, false) else { panic!("A5963-1 {role} may use {STOCK}") };
        assert!(say.contains("부서장에게 한 줄로 알리세요") && say.contains(&format!("cys connector allow {STOCK} --for {}", family(role))), "A5963-1 {say}");
    }
}

#[test]
fn a5963_the_listed_tools_pass_for_every_role() {
    let brains = ["blog-brain", "coding-brain", "cysfuturist-brain", "design-brain", "javis-mgmt-brain", "video-brain"];
    let mut names = vec!["mcp__claude_ai_Claude_Docs__guide".to_string()];
    brains.iter().for_each(|b| names.extend(["search_cards", "get_card", "get_principles", "get_skill"].iter().map(|t| format!("mcp__{b}__{t}"))));
    assert_eq!(names.len(), 25);
    for role in ["cso", "reviewer-codex", "planner", "worker", "worker-5", "master"] {
        names.iter().for_each(|n| assert_eq!(decide(role, n, false), Verdict::Pass, "A5963-2 {role} {n}"));
    }
}

#[test]
fn a5963_a_worker_or_head_is_asked_before_anything_goes_outside() {
    for role in ["worker", "worker-5", "master"] {
        // the last three say nothing about what they do: a new tool is not open by itself
        for tool in [PUBLISH, "mcp__mail__send_message", "mcp__calendar__createEvent", "mcp__files__move-page", "mcp__x__tag", "mcp__brand-new__do_it", "mcp__x__"] {
            match decide(role, tool, false) {
                Verdict::Ask(say) => assert!(
                    say.contains("다른 일을 계속하세요") && say.contains(&format!("cys approval sign --prefix \"connector {tool}\" --ttl 1800")),
                    "A5963-3 {say}"
                ),
                other => panic!("A5963-3 {role} is not asked for {tool}: {other:?}"),
            }
        }
        for tool in ["mcp__computer-use__left_click", "mcp__Claude_Browser__navigate", "mcp__mail__search_threads", "mcp__calendar__listEvents", "mcp__x__get_file"] {
            assert_eq!(decide(role, tool, false), Verdict::Pass, "A5963-4 {role} {tool} worked before");
        }
    }
}

#[test]
fn a5963_only_a_yes_for_this_tool_lets_it_run_and_both_are_counted_by_name() {
    let p = scratch("yes");
    let signed = |words: &str| words == "connector mcp__mail__send_message";
    let no = |_: &str| Some(false);
    let say = judge(&p, "worker-5", PUBLISH, signed, no).expect_err("A5963-5 a yes for another tool let it run");
    assert!(say.contains(PUBLISH), "A5963-5 {say}");
    assert_eq!(judge(&p, "worker-5", "mcp__mail__send_message", signed, no), Ok(()), "A5963-5 the yes does not count");
    assert_eq!(counted(&p, "refused"), [format!("worker {PUBLISH}")], "A5963-6 the refusal is not counted by name");
    assert_eq!(counted(&p, "allowed"), ["worker mcp__mail__send_message"], "A5963-6");
    // nobody can say yes for a role that only reads
    assert!(judge(&p, "cso", PUBLISH, |_| true, no).is_err(), "A5963-7 a yes opened it for a CSO");
    assert_eq!(judge(&p, "cso", "mcp__coding-brain__search_cards", |_| false, no), Ok(()));
    assert!(checks::list(&p, "").contains("connector-tool: 막음 2번, 이유를 적고 지나감 1번"), "A5963-6 {}", checks::list(&p, ""));
}

#[test]
fn a5998_a_line_that_a_seat_writes_opens_nothing_and_is_named() {
    let (p, d) = (scratch("line"), Fake::default());
    checks::count(&p, CONNECTOR_TOOL, REVIEWER_STOCK, OPENED, "master surface:1 (s-1)", REASON).unwrap();
    let say = d.asks(&p, "reviewer-codex", STOCK).expect_err("A5998-1 a line without the head's signature opened a tool");
    assert!(say.contains("부서장의 서명이 없어 쓰지 않습니다"), "A5998-1 the line is not named: {say}");
    let list = list(&p, &|w| d.holds(w));
    assert!(list.contains(&format!("쓰지 않는 줄: {REVIEWER_STOCK}")) && list.contains("  없음"), "A5998-1 {list}");
}

#[test]
fn a5998_the_head_opens_a_reading_tool_for_one_role_and_the_owner_is_told_once() {
    let (p, d) = (scratch("open"), Fake::default());
    d.open(&p, "reviewer", STOCK).expect("A5998-2 not opened");
    assert_eq!(d.asks(&p, "reviewer-codex", STOCK), Ok(()), "A5998-2 the opening does not count");
    assert!(d.asks(&p, "cso", STOCK).is_err(), "A5998-2 it counts for another role too");
    d.open(&p, "worker", "mcp__our-shop__tag").unwrap();
    assert_eq!(d.asks(&p, "worker-3", "mcp__our-shop__tag"), Ok(()), "A5998-2 a name that says nothing can be opened for a worker");
    assert!(d.open(&p, "reviewer", STOCK).is_ok_and(|say| say.contains("이미 열려 있습니다")));
    let shown = d.shown.borrow();
    assert!(shown.len() == 2 && [REVIEWER_STOCK, REASON, "master surface:1", "--remove"].iter().all(|w| shown[0].contains(w)), "A5998-2 the owner was not told once: {shown:?}");
    let row = rows(&p).into_iter().find(|r| r.outcome == OPENED).expect("A5998-2 no record");
    assert!(row.name == REVIEWER_STOCK && row.by == "master surface:1 (s-1)" && row.why == REASON && row.ts.ends_with('Z'), "A5998-2 who, when and why: {} {} {} {}", row.name, row.by, row.why, row.ts);
    let list = list(&p, &|w| d.holds(w));
    assert!(list.contains(&format!("  {REVIEWER_STOCK} | master surface:1 (s-1) | {} | {REASON}", row.ts)) && list.contains("coding-brain"), "A5998-2 {list}");
    assert!(checks::list(&p, "").contains(&format!("지나간 이유: {REASON}")), "A5998-2 {}", checks::list(&p, ""));
    assert!(d.with(|daemon| open(&p, "cso", STOCK, "짧다", daemon)).is_err(), "A5998-2 opened without a reason");
}

#[test]
fn a5998_what_goes_outside_is_never_opened_for_good() {
    let (p, d) = (scratch("outside"), Fake::default());
    for role in ["cso", "reviewer", "planner"] {
        for tool in [PUBLISH, "mcp__x__get_and_send", "mcp__x__email_report", "mcp__brand-new__do_it"] {
            assert!(d.open(&p, role, tool).is_err(), "A5998-3 opened for {role}: {tool}");
            // not with a signature, a line and a time-limited yes either
            let name = format!("{role} {tool}").to_ascii_lowercase();
            checks::count(&p, CONNECTOR_TOOL, &name, OPENED, "master", REASON).unwrap();
            let say = judge(&p, role, tool, |_| true, |w| Some(w.starts_with("connector-opened "))).expect_err(&format!("A5998-3 {role} may use {tool}"));
            assert!(say.contains("이 자리에 열 수도 없습니다") && !say.contains("cys connector allow"), "A5998-3 {say}");
        }
    }
    for role in ["worker", "master"] {
        assert!(d.open(&p, role, PUBLISH).is_err_and(|e| e.contains("cys approval sign")), "A5998-3 opened for {role}");
        checks::count(&p, CONNECTOR_TOOL, &format!("{role} {PUBLISH}"), OPENED, "master", REASON).unwrap();
        assert!(judge(&p, role, PUBLISH, |_| false, |w| Some(w.starts_with("connector-opened "))).is_err(), "A5998-3 {role} is not asked any more");
    }
    for role in ["supervisor", "overseer", ""] {
        assert!(d.open(&p, role, STOCK).is_err(), "A5998-3 opened for {role:?}");
    }
    assert!(d.signed.borrow().is_empty() && d.shown.borrow().is_empty(), "A5998-3 signed or shown: {:?}", d.signed);
}

#[test]
fn a5998_a_closed_tool_stays_closed_until_the_head_opens_it_again() {
    let (p, d) = (scratch("close"), Fake::default());
    d.open(&p, "reviewer", STOCK).unwrap();
    d.close(&p, "reviewer", STOCK).expect("A5998-4 not closed");
    let say = d.asks(&p, "reviewer", STOCK).expect_err("A5998-4 still open after it was closed");
    assert!(!say.contains("서명이 없어"), "A5998-4 a closed tool is called a line without a signature: {say}");
    checks::count(&p, CONNECTOR_TOOL, REVIEWER_STOCK, OPENED, "master surface:1 (s-1)", REASON).unwrap();
    assert!(d.asks(&p, "reviewer", STOCK).is_err(), "A5998-4 a line opened it again with the old signature");
    assert!(d.close(&p, "reviewer", STOCK).is_err_and(|e| e.contains("열려 있지 않습니다")), "A5998-4 closed twice");
    d.open(&p, "reviewer", STOCK).expect("A5998-4 not opened again");
    assert_eq!(d.asks(&p, "reviewer", STOCK), Ok(()), "A5998-4 the second opening does not count");
}

#[test]
fn a5998_nothing_opens_without_the_head_the_daemon_or_the_notice() {
    for (what, d) in [("not the head", Fake { not_head: true, ..Fake::default() }), ("no answer", Fake { silent: true, ..Fake::default() }), ("no notice", Fake { feed_down: true, ..Fake::default() })] {
        let p = scratch("without");
        assert!(d.open(&p, "reviewer", STOCK).is_err(), "A5998-5 opened: {what}");
        assert!(rows(&p).is_empty() && d.shown.borrow().is_empty(), "A5998-5 recorded or shown: {what}");
        assert!(d.asks(&p, "reviewer", STOCK).is_err(), "A5998-5 usable: {what}");
        // a line written by a seat afterwards cannot use what was signed on the way
        checks::count(&p, CONNECTOR_TOOL, REVIEWER_STOCK, OPENED, "master", REASON).unwrap();
        assert!(d.asks(&p, "reviewer", STOCK).is_err(), "A5998-8 a line opened it afterwards: {what}");
    }
    let (p, d) = (scratch("later"), Fake::default());
    d.open(&p, "reviewer", STOCK).unwrap();
    assert!(judge(&p, "reviewer", STOCK, |_| true, |_| None).is_err(), "A5998-5 open although the daemon does not answer");
    assert!(d.with(|daemon| close(&p, "reviewer", STOCK, "", &Daemon { holds: &|_| None, ..*daemon })).is_err(), "A5998-5 closed without an answer");
}

#[test]
fn a5998_only_the_whole_name_of_a_connector_tool_is_taken() {
    let (p, d) = (scratch("name"), Fake::default());
    for tool in ["Bash", "mcp__", "mcp__get", "mcp__x__", "mcp____get", "mcp__a b__get", "mcp__a__get x", "mcp__a__get\"x"] {
        assert!(d.open(&p, "cso", tool).is_err_and(|e| e.contains("연결 도구의 이름이 아닙니다")), "A5998-6 taken: {tool}");
    }
}

#[test]
fn a5998_ten_more_words_say_outside_and_reading_mail_does_not() {
    for word in ["trigger", "exec", "execute", "dispatch", "submit", "deliver", "notify", "deploy", "export"] {
        let tool = format!("mcp__x__{word}_status");
        assert!(matches!(decide("worker", &tool, true), Verdict::Ask(_)), "A5998-7 not asked: {tool}");
    }
    assert!(openable("worker", "mcp__x__email_report").is_err(), "A5998-7 email_report can be opened for good");
    for tool in ["mcp__x__get_email", "mcp__x__email_search", "mcp__x__mail_list"] {
        assert_eq!(decide("worker", tool, false), Verdict::Pass, "A5998-7 {tool} only reads");
    }
}

#[test]
fn a5963_the_general_way_out_names_the_one_for_connector_tools() {
    let p = scratch("way");
    let say = checks::allow(&p, CONNECTOR_TOOL, "cso x", "a reason that is long enough", "cso").expect_err("A5963-13 a seat opened it for itself");
    assert!(say.contains("cys connector allow"), "A5963-13 {say}");
}
