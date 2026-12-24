//! R3: every text here is made up. No sentence, heading or size of a shipped rule file is pinned; only the sealed list is real.
use super::*;
use serde_json::json;
use std::path::PathBuf;

const ROLES: [(&str, &str); 5] = [
    ("master", "directives/MASTER_DIRECTIVE.md"),
    ("worker-2", "directives/WORKER_DIRECTIVE.md"),
    ("cso-1", "directives/CSO_DIRECTIVE.md"),
    ("reviewer-gemini", "directives/REVIEWER_DIRECTIVE.md"),
    ("overseer", "directives/OVERSEER_DIRECTIVE.md"),
];

fn set() -> Files {
    let mut f = Files::new();
    f.insert("soul.md".into(), "# Soul\n- We are one team.\n".into());
    f.insert("directives/ABSOLUTE_RULES.md".into(), "# Core\n- Say what is true.\n".into());
    for (seat, rel) in ROLES {
        f.insert(
            rel.into(),
            format!("# I am {seat}\nMy work is named here.\n\n## Every day\n- Do one thing at a time.\n- Say when it is done.\n"),
        );
    }
    f
}
fn with(seat: &str, more: &str) -> Files {
    let mut f = set();
    let rel = ROLES.iter().find(|r| r.0 == seat).unwrap().1;
    f.get_mut(rel).unwrap().push_str(more);
    f
}
fn none() -> Files {
    Files::new()
}
fn chars(t: &str) -> usize {
    t.chars().count()
}
/// n rules of about 100 characters
fn rules(word: &str, n: usize) -> String {
    (0..n).map(|i| format!("- {word} {i:04}: {}\n", "x".repeat(85))).collect()
}
fn scratch(name: &str, text: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("deliver-{name}-{}.jsonl", std::process::id()));
    std::fs::write(&p, text).unwrap();
    p
}
/// a start row as Claude Code writes it: `stdout` is what the hook printed, `content` what the seat got
fn row(stdout: &str, content: &str) -> String {
    format!("{}\n", json!({"type": "attachment", "attachment": {"type": "hook_success", "hookName": "SessionStart:startup", "stdout": stdout, "content": content}}))
}
fn got(parts: &[String]) -> String {
    parts.iter().map(|p| row(p, p)).collect()
}

/// v10 chapter 5: who am I comes first, and what is permanent reaches every role letter for letter.
#[test]
fn d1_identity_first_and_every_permanent_passage_at_the_start() {
    for lane in ["base", "department"] {
        for (seat, _) in ROLES {
            let t = start_text(&set(), seat, lane).unwrap();
            assert!(t.starts_with(&format!("# I am {seat}\n")), "{seat}: the start begins with: {:?}", t.lines().next());
            let role = if seat == "master" { "master" } else { "worker" };
            for (id, raw) in permanent::required(lane, role).unwrap() {
                assert!(t.contains(raw.trim()), "{seat} at {lane} does not get {id}");
            }
            assert!(t.contains("- We are one team.") && t.contains("- Say what is true."), "{seat}: a shared text is missing");
            assert!(chars(&t) <= START_MAX, "{seat}: {}", chars(&t));
        }
    }
    assert!(start_text(&set(), "scan-bot", "base").is_err(), "a role nobody knows gets no text of another role");
    let mut gone = set();
    gone.remove("soul.md");
    assert!(start_text(&gone, "worker", "base").is_err(), "a missing file is said, not skipped");
}

/// A marked section comes at its step and leaves one line with the moment and the command.
#[test]
fn d2_a_marked_section_comes_at_its_step_and_leaves_one_line() {
    let body = "## How a team is made\n<!-- moment: team -->\n- First ask for the name.\n- Then make it.\n";
    let c = cut(&with("master", body), "master", "department", &none()).unwrap();
    assert!(!c.start.contains("- First ask for the name."), "the section still stands at the start");
    let line: Vec<&str> = c.start.lines().filter(|l| l.contains("How a team is made")).collect();
    assert_eq!(line.len(), 1, "one line for the moved section: {line:?}");
    assert!(line[0].contains("cys rules sheet team"), "the line names no command: {}", line[0]);
    let s = c.sheets.iter().find(|s| s.id == "team").expect("the sheet");
    assert!(s.text.contains("- First ask for the name.\n- Then make it."), "{}", s.text);
    // the same mark in a role that has no such step: the section stays at the start
    let w = cut(&with("worker-2", body), "worker-2", "department", &none()).unwrap();
    assert!(w.start.contains("- First ask for the name."), "a worker never gets this text");
}

/// The head's condition a: what is permanent stands at the start, also when its section moves.
#[test]
fn d3_a_permanent_passage_in_a_moved_section_stays_at_the_start() {
    let (id, raw) = permanent::required("department", "master").unwrap().into_iter().next().unwrap();
    let body = format!("## How a team is made\n<!-- moment: team -->\n- First ask for the name.\n{raw}\n");
    let c = cut(&with("master", &body), "master", "department", &none()).unwrap();
    assert!(!c.start.contains("- First ask for the name."));
    assert!(c.start.contains(raw.trim()), "{id} left the start with its section");
    let s = c.sheets.iter().find(|s| s.id == "team").expect("the sheet");
    assert!(s.text.contains(raw.trim()), "the sheet is not whole");
}

/// Too much text and no mark: our last sections wait for the first tool call. Nothing disappears.
#[test]
fn d4_over_the_cap_our_sections_wait_for_the_first_tool_call_and_none_is_lost() {
    let mut more = String::new();
    for n in 1..=6 {
        more.push_str(&format!("\n## Part {n}\n{}", rules(&format!("rule-{n}"), 80)));
    }
    let f = with("cso-1", &more);
    let c = cut(&f, "cso-1", "department", &none()).unwrap();
    assert!(chars(&c.start) <= START_MAX, "the start has {} characters", chars(&c.start));
    let late = c.sheets.iter().find(|s| s.id == "more").expect("the sheet for the first tool call");
    for l in more.lines().filter(|l| l.starts_with("- ")) {
        assert!(c.start.contains(l) || late.text.contains(l), "lost: {l}");
    }
    assert!(c.start.contains("rule-1 0000"), "the last sections go, not the first");
    assert!(c.start.contains("cys rules sheet more"));
}

/// CEO line of 11:03: his own lines come whole, however many; characters count, not bytes.
#[test]
fn d5_the_users_own_lines_come_whole_and_first() {
    let his: String = (0..200).map(|i| format!("- 내 규칙 {i:03}: {}\n", "가".repeat(88))).collect();
    assert!((19_000..21_000).contains(&chars(&his)), "{}", chars(&his));
    let ours: String = (1..=4).map(|n| format!("\n## Part {n}\n{}", rules(&format!("rule-{n}"), 60))).collect();
    let f = with("worker-2", &format!("\n## His\n<!-- moment: learn -->\n{his}{ours}"));
    let mut own = none();
    own.insert("directives/WORKER_DIRECTIVE.md".into(), his.clone());
    let c = cut(&f, "worker-2", "department", &own).unwrap();
    for l in his.lines() {
        assert!(c.start.contains(l), "his line is not at the start: {}", l.chars().take(12).collect::<String>());
    }
    assert!(chars(&c.start) <= START_MAX, "{} characters, our sections did not make room", chars(&c.start));
    // his lines alone are over the cap: still whole, and no error
    let much: String = (0..400).map(|i| format!("- 내 규칙 {i:03}: {}\n", "나".repeat(88))).collect();
    own.insert("directives/WORKER_DIRECTIVE.md".into(), much.clone());
    let c = cut(&with("worker-2", &format!("\n## His\n{much}")), "worker-2", "department", &own).unwrap();
    assert!(much.lines().all(|l| c.start.contains(l)), "one of his lines is missing");
}

/// Parts of at most 9,500 characters, each with n of N, role and sum, cut between two rules.
#[test]
fn d6_parts_hold_whole_rules_and_give_the_text_back() {
    let text = format!("# I am\n{}\n## Second\n{}", rules("first", 120), "- 긴 규칙\n  second line of the same rule\n".repeat(300));
    let p = parts("worker", &text);
    assert!(p.len() > 1, "one part of {} characters", chars(&p[0]));
    let sum = &crate::pack::sha256_hex(text.as_bytes())[..16];
    let mut back = String::new();
    for (i, x) in p.iter().enumerate() {
        assert!(chars(x) <= PART_MAX, "part {} has {} characters", i + 1, chars(x));
        let (head, body) = x.split_once('\n').unwrap();
        assert!(head.contains(&format!("{}/{}", i + 1, p.len())) && head.contains("worker") && head.contains(sum), "{head}");
        assert!(!body.starts_with("  second line"), "part {} begins inside a rule", i + 1);
        back.push_str(body);
    }
    assert_eq!(back, text, "the parts together are not the text");
    // one rule longer than a part: cut all the same, nothing lost
    let long = format!("- {}\n", "word ".repeat(4_000));
    let p = parts("worker", &long);
    assert!(p.iter().all(|x| chars(x) <= PART_MAX));
    assert_eq!(p.iter().map(|x| x.split_once('\n').unwrap().1).collect::<String>(), long);
}

/// "Seen" comes from what the seat got. What a hook printed, a ledger or an older start is no proof.
#[test]
fn d7_seen_reads_what_the_seat_got() {
    let p = parts("worker", &format!("# I am\n{}", rules("rule", 200)));
    assert!(p.len() > 1);
    assert_eq!(seen(&got(&p), &p), Seen::Whole);
    assert_eq!(seen(&got(&p[1..]), &p), Seen::Missing(vec![1]));
    let preview: String = p[0].chars().take(2_000).collect();
    let cut_off = format!("{}{}", row(&p[0], &preview), got(&p[1..]));
    assert_eq!(seen(&cut_off, &p), Seen::Missing(vec![1]), "the hook printed all of it, the seat got a preview");
    let compacted = format!("{}{}\n", got(&p), json!({"type": "system", "subtype": "compact_boundary"}));
    assert_eq!(seen(&compacted, &p), Seen::Missing((1..=p.len()).collect()), "before the compaction does not count");
    assert_eq!(seen(&format!("{compacted}{}", got(&p)), &p), Seen::Whole);
    let typed = format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": p.join("\n")}}));
    assert_eq!(seen(&typed, &p), Seen::Whole, "a launch text counts too");
    assert!(matches!(seen("", &p), Seen::NotMeasured(_)), "an empty record proves nothing");
}

/// 0.15.6 row 21: a Codex seat gets its rules typed. Its record writes what was said a second time as an event, and its compaction names what stays.
#[test]
fn d14_the_record_of_a_codex_seat_is_read_too() {
    let files = with("worker-2", &format!("\n## More\n{}", rules("new", 150)));
    let p = parts("worker-2", &start_text(&files, "worker-2", "department").unwrap());
    let (all, none) = (p.join("\n"), Seen::Missing((1..=p.len()).collect()));
    let item = |role: &str, text: &str| json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]});
    let row = |kind: &str, payload: Value| format!("{}\n", json!({"timestamp": "2026-12-23T08:32:32.776Z", "type": kind, "payload": payload}));
    let event = row("event_msg", json!({"type": "item_completed", "item": {"type": "UserMessage", "content": [{"type": "text", "text": all}]}}));
    let typed = row("response_item", item("user", "<environment_context>")) + &row("response_item", item("user", &all)) + &event;
    assert_eq!(seen(&typed, &p), Seen::Whole);
    assert_eq!(prove(&scratch("codex", &typed), &files, "worker-2", "department"), Ok(()), "the event is not a second time");
    let not_said = row("response_item", item("user", "hello")) + &row("response_item", item("developer", &all)) + &event;
    assert_eq!(seen(&not_said, &p), none, "nobody said it to the seat");
    let compacted = |stays: Value| format!("{typed}{}", row("compacted", json!({"message": "", "replacement_history": stays})));
    assert_eq!(seen(&compacted(json!([item("developer", "x"), item("user", &all)])), &p), Seen::Whole, "it stays through the compaction");
    assert_eq!(seen(&compacted(json!([item("user", "hello")])), &p), none, "it went with the compaction");
}

/// CEO A6149: the set is on in the ledger and the seat got the old text. The proof must say no.
#[test]
fn d8_the_proof_can_say_no() {
    let files = with("worker-2", &format!("\n## More\n{}", rules("new", 150)));
    let now = parts("worker-2", &start_text(&files, "worker-2", "department").unwrap());
    let yes = scratch("yes", &got(&now));
    assert_eq!(prove(&yes, &files, "worker-2", "department"), Ok(()));
    let old = scratch("old", &row("old text", "# I am worker-2\nThe text of the last version, whole.\n"));
    let why = prove(&old, &files, "worker-2", "department").unwrap_err();
    assert!(why.contains("part 1"), "{why}");
    let mut before = files.clone();
    before.insert("soul.md".into(), "# Soul\n- Another line.\n".into());
    let stale = parts("worker-2", &start_text(&before, "worker-2", "department").unwrap());
    let both = scratch("both", &format!("{}{}", got(&stale), got(&now)));
    assert!(prove(&both, &files, "worker-2", "department").is_err(), "two versions in one start");
    let twice = scratch("twice", &format!("{}{}", got(&now), got(&now)));
    assert!(prove(&twice, &files, "worker-2", "department").is_err(), "everything came twice");
    let gone = std::env::temp_dir().join("deliver-no-such-record.jsonl");
    assert!(prove(&gone, &files, "worker-2", "department").unwrap_err().starts_with("not measured"));
}

/// The head's condition c: a step is known by what is done, not by one spelling of it.
#[test]
fn d9_a_moment_is_known_in_every_spelling() {
    let call = |role: &str, cmd: &str| moments_of(role, Event::Call(cmd));
    for cmd in [
        "cys launch-agent --role worker",
        "\"$HOME/.local/bin/cys\" launch-agent --role worker",
        "cd /tmp && cys --socket /x/y.sock launch-agent --role cso",
        "D:\\tools\\cys.exe launch-agent --role worker",
        "\"C:\\Program Files\\cys\\cys.exe\" new-surface",
        "CYS_ROLE=master cys cycle-agent --role worker",
    ] {
        assert!(call("master", cmd).contains(&"seats"), "not seen as a seat step: {cmd}");
    }
    for cmd in ["python3 bin/javis_teamtoken.py issue", "cys team-propose x", "sh ~/.cys/bin/cys-dept create a"] {
        assert!(call("master", cmd).contains(&"team"), "not seen as team making: {cmd}");
    }
    assert!(call("master", "cys status --json").is_empty() && call("master", "ls cys-department").is_empty());
    assert!(call("worker", "cys team-propose x").is_empty(), "this step is not a worker's");
    assert!(moments_of("master", Event::Message("너는 마스터다")).contains(&"start"));
    assert!(moments_of("master", Event::Message("You are the master.")).contains(&"start"));
    assert!(moments_of("cso", Event::Message("[alert] context.threshold surface:7")).contains(&"cycle"));
    for source in ["clear", "resume", "compact"] {
        assert!(moments_of("master", Event::Start(source)).contains(&"restore"), "after {source}");
    }
    assert!(!moments_of("master", Event::Start("startup")).contains(&"restore"));
    for m in MOMENTS {
        assert!(!m.when.is_empty() && !m.roles.is_empty(), "{} says nothing", m.id);
        assert!(m.id == "more" || !m.starts.is_empty() || !m.calls.is_empty() || !m.messages.is_empty(), "{} can never come", m.id);
    }
}

/// For whatever text ships: a mark nobody knows would leave its section at the start unnoticed.
#[test]
fn d10_every_mark_in_the_shipped_texts_is_known() {
    for (rel, text) in crate::pack::PACK.iter().filter(|(r, _)| crate::living_rules::is_rule(r)) {
        for l in text.lines().filter(|l| l.trim_start().starts_with("<!-- moment:")) {
            assert!(mark(l).is_some(), "{rel}: {l}");
        }
    }
    assert!(mark("<!-- moment: team -->").is_some() && mark("<!-- moment: nonsense -->").is_none());
}

/// Every text of ours can make room for his lines, also the shared ones; what moved is not lost.
#[test]
fn d11_the_shared_texts_make_room_too() {
    let his: String = (0..200).map(|i| format!("- 내 규칙 {i:03}: {}\n", "가".repeat(88))).collect();
    let mut f = with("worker-2", &format!("\n## His\n{his}"));
    let shared: String = (1..=4).map(|n| format!("\n## Shared {n}\n{}", rules(&format!("shared-{n}"), 60))).collect();
    f.get_mut("directives/ABSOLUTE_RULES.md").unwrap().push_str(&shared);
    let mut own = none();
    own.insert("directives/WORKER_DIRECTIVE.md".into(), his.clone());
    let c = cut(&f, "worker-2", "department", &own).unwrap();
    assert!(his.lines().all(|l| c.start.contains(l)), "one of his lines is missing");
    assert!(chars(&c.start) <= START_MAX, "{} characters, the shared text did not make room", chars(&c.start));
    let late = c.sheets.iter().find(|s| s.id == "more").expect("the sheet for the first tool call");
    assert!(shared.lines().filter(|l| l.starts_with("- ")).all(|l| c.start.contains(l) || late.text.contains(l)), "a shared rule is lost");
}

/// The shipped set, whatever it says today: unedited it fits every role; with 20,000 characters of the user's it is given, all his lines in it.
#[test]
fn d12_the_shipped_set_fits_and_holds_twenty_thousand_characters_of_his() {
    let ships: Files = crate::pack::PACK
        .iter()
        .filter(|(r, _)| crate::living_rules::is_rule(r))
        .map(|(r, t)| (r.to_string(), t.to_string()))
        .collect();
    let his: String = (0..200).map(|i| format!("- 내 규칙 {i:03}: {}\n", "가".repeat(88))).collect();
    for lane in ["base", "department"] {
        for (seat, rel) in ROLES {
            let t = start_text(&ships, seat, lane).unwrap_or_else(|e| panic!("{seat} at {lane}: {e}"));
            assert!(chars(&t) <= START_MAX, "{seat} at {lane}: our own text has {} characters", chars(&t));
            let mut f = ships.clone();
            f.get_mut(rel).unwrap().push_str(&format!("\n{his}"));
            let t = start_text(&f, seat, lane).unwrap_or_else(|e| panic!("{seat} at {lane} with his lines: {e}"));
            assert!(his.lines().all(|l| t.contains(l)), "{seat} at {lane}: one of his lines is missing");
            eprintln!("SIZE {seat} {lane} with his 20,000: {}", chars(&t));
        }
    }
}

/// One file serves head office and every department: a block marked for one lane reaches only that lane, and no mark reaches a seat.
/// On a computer without departments the only master stands in head office with this very file.
#[test]
fn d13_a_block_for_one_lane_reaches_only_that_lane() {
    let mut f = set();
    let main = f.get_mut("directives/MASTER_DIRECTIVE.md").unwrap();
    *main = format!(
        "<!-- lane: base -->\nYou lead head office.\n<!-- lane: department -->\nYou lead one department.\n<!-- /lane -->\nFor both.\n\n{main}\n\n## Who decides\nOne.\n<!-- lane: base -->\nYou decide.\n\n## The end\nLast.\n"
    );
    for (lane, yes, no) in [("base", ["You lead head office.", "You decide."], "You lead one department."), ("department", ["You lead one department."; 2], "You lead head office.")] {
        let t = cut(&f, "master", lane, &none()).unwrap().start;
        for y in yes {
            assert_eq!(t.matches(y).count(), 1, "{lane}: {y}");
        }
        assert!(!t.contains(no) && !t.contains("<!-- lane:") && !t.contains("<!-- /lane"), "{lane}: the text of the other one, or a mark");
        assert!(t.contains("For both.") && t.contains("One.") && t.contains("Last."), "{lane}: a text for both is gone");
        assert_eq!(t.contains("You decide."), lane == "base", "{lane}");
    }
}

/// A line the user wrote inside a block for one lane is for that lane alone (0156-LANELINE). Every other line of his reaches both: one that
/// stands outside the blocks, one that stands in a block and outside, and one that the file does not hold at all.
#[test]
fn d15_his_line_inside_a_block_for_one_lane_reaches_only_that_lane() {
    const FILE: &str = "directives/MASTER_DIRECTIVE.md";
    const BASE: &str = "- His line for head office alone.";
    const DEPT: &str = "- His line for the departments alone.";
    const BOTH: &str = "- His line for everybody.";
    const TWICE: &str = "- His line in a block and below it.";
    const NOWHERE: &str = "- His line that the file does not hold.";
    let mut f = crate::living_rules::release::defaults();
    let m = f.get_mut(FILE).unwrap();
    for (mark, block) in [
        ("<!-- lane: base -->\n", format!("<!-- lane: base -->\n{BASE}\n{TWICE}\n")),
        ("<!-- lane: department -->\n", format!("<!-- lane: department -->\n{DEPT}\n")),
    ] {
        assert!(m.contains(mark), "premise: the shipped file has a block for each lane");
        *m = m.replacen(mark, &block, 1);
    }
    m.push_str(&format!("\n{BOTH}\n{TWICE}\n"));
    let mut own = crate::living_rules::personal_lines(&f);
    let his = own.get_mut(FILE).unwrap();
    for l in [BASE, DEPT, BOTH, TWICE] {
        assert!(his.lines().any(|x| x == l), "premise: not found as his: {l}");
    }
    his.push_str(&format!("{NOWHERE}\n"));
    let mut wrong = vec![];
    for (lane, yes, no) in [("base", BASE, DEPT), ("department", DEPT, BASE)] {
        let c = cut(&f, "master", lane, &own).unwrap();
        for l in [yes, BOTH, TWICE, NOWHERE] {
            if !c.start.lines().any(|x| x == l) {
                wrong.push(format!("{lane}: missing: {l}"));
            }
        }
        if c.start.contains(no) || c.sheets.iter().any(|s| s.text.contains(no)) {
            wrong.push(format!("{lane}: holds the line of the other lane: {no}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
