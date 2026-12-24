//! R3: one start of one seat, on made-up rules and made-up records. Nothing here starts a daemon or reads a real seat.
use super::*;
use crate::living_rules::deliver::{parts, start_text};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const T: u64 = 1_800_000_000_000;

struct Seat {
    dir: PathBuf,
    note: PathBuf,
    record: PathBuf,
}
fn seat(name: &str) -> Seat {
    let dir = std::env::temp_dir().join(format!("give-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let s = Seat { note: dir.join("seat.json"), record: dir.join("record.jsonl"), dir };
    for f in [&s.note, &s.record] {
        if f.exists() {
            std::fs::write(f, "").unwrap();
        }
    }
    s
}
impl Seat {
    fn ev(&self, event: &str, more: Value) -> Input {
        let mut v = json!({"session_id": "s-1", "transcript_path": self.record, "hook_event_name": event});
        more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        Input::read(&v.to_string()).expect("a hook input")
    }
    fn start(&self, source: &str) -> Input {
        self.ev("SessionStart", json!({"source": source}))
    }
    fn call(&self, cmd: &str) -> Input {
        self.ev("PreToolUse", json!({"tool_name": "Bash", "tool_input": {"command": cmd}}))
    }
    fn write(&self, rows: &str) {
        let old = std::fs::read_to_string(&self.record).unwrap_or_default();
        std::fs::write(&self.record, old + rows).unwrap();
    }
    fn begin(&self, source: &str, files: &Files, role: &str, now: u64) {
        begin(&self.note, &self.start(source), Some(("v1 base", files)), role, "department", "", now).unwrap();
    }
}
/// the row Claude Code writes for a hook's text
fn row(event: &str, text: &str) -> String {
    format!("{}\n", json!({"type": "attachment", "attachment": {"hookName": event, "content": [text]}}))
}
fn rows(p: &[String]) -> String {
    p.iter().map(|x| row("SessionStart:startup", x)).collect()
}
fn set(size: usize) -> Files {
    let mut f = Files::new();
    f.insert("soul.md".into(), "# Soul\n- We are one team.\n".into());
    f.insert("directives/ABSOLUTE_RULES.md".into(), "# Core\n- Say what is true.\n".into());
    let long: String = (0..size).map(|i| format!("- rule {i:04}: {}\n", "x".repeat(85))).collect();
    let step = "## How a team is made\n<!-- moment: team -->\n- First ask for the name.\n";
    f.insert("directives/MASTER_DIRECTIVE.md".into(), format!("# I am the master\n\n## Every day\n{long}\n{step}"));
    f.insert("directives/WORKER_DIRECTIVE.md".into(), format!("# I am a worker\n\n## Every day\n{long}"));
    f
}
const SLOW: Duration = Duration::from_secs(5);

/// Guard: no approved set. The start hooks stay silent and nobody waits for a text that does not come.
#[test]
fn g1_no_set_gives_nothing_and_holds_nobody() {
    let s = seat("g1");
    begin(&s.note, &s.start("startup"), None, "worker", "department", "", T).unwrap();
    let t = Instant::now();
    assert_eq!(part(&s.note, &s.start("startup"), 1, SLOW, T), None);
    assert!(t.elapsed() < Duration::from_secs(2), "it waited {:?}", t.elapsed());
    let a = check(&s.note, &s.call("ls"), T + 60_000);
    assert!(a.text.is_empty() && !a.hold && a.tell.is_empty());
}

/// One hook per part. All parts come from one reading of the set, also when the set changes meanwhile.
#[test]
fn g2_each_hook_prints_its_part_of_one_set() {
    let s = seat("g2");
    let f = set(200);
    s.begin("startup", &f, "worker-2", T);
    let want = parts("worker-2", &start_text(&f, "worker-2", "department").unwrap());
    assert!(want.len() > 1);
    let got: Vec<String> = (1..=want.len()).filter_map(|n| part(&s.note, &s.start("startup"), n, SLOW, T)).collect();
    assert_eq!(got, want);
    assert_eq!(part(&s.note, &s.start("startup"), want.len() + 1, SLOW, T), None);
    let other = s.ev("SessionStart", json!({"source": "startup", "session_id": "s-2", "transcript_path": s.dir.join("s-2.jsonl")}));
    assert_eq!(part(&s.note, &other, 1, Duration::from_millis(100), T), None, "the note of another conversation");
}

/// The hooks run beside each other: a part waits for the hook that settles the role, and never takes the note of an earlier start.
#[test]
fn g3_a_part_waits_for_the_start_it_belongs_to() {
    let s = seat("g3");
    s.begin("startup", &set(3), "worker", T - 3_600_000);
    let new = set(5);
    let want = parts("worker", &start_text(&new, "worker", "department").unwrap());
    std::thread::scope(|x| {
        let waits = x.spawn(|| part(&s.note, &s.start("compact"), 1, SLOW, T));
        std::thread::sleep(Duration::from_millis(300));
        s.begin("compact", &new, "worker", T);
        assert_eq!(waits.join().unwrap().as_deref(), Some(want[0].as_str()));
    });
}

/// Everything arrived: silent, and from then on the record is not even read.
#[test]
fn g4_what_arrived_is_not_given_again_and_costs_no_reading() {
    let s = seat("g4");
    let f = set(200);
    s.begin("startup", &f, "worker", T);
    let p = parts("worker", &start_text(&f, "worker", "department").unwrap());
    s.write(&rows(&p));
    let a = check(&s.note, &s.call("ls"), T + 9_000);
    assert!(a.text.is_empty() && !a.hold, "{}", a.text.lines().next().unwrap_or(""));
    std::fs::write(&s.record, "not a record any more").unwrap();
    let a = check(&s.note, &s.call("ls"), T + 10_000);
    assert!(a.text.is_empty() && !a.hold && a.tell.is_empty());
    assert!(seen_whole(&s.note), "the note does not say that everything arrived");
}

/// A lost part comes with the next call; the call waits for it once. Then it goes through.
#[test]
fn g5_a_lost_part_is_given_again_and_the_call_repeated() {
    let s = seat("g5");
    let f = set(200);
    s.begin("startup", &f, "worker", T);
    let p = parts("worker", &start_text(&f, "worker", "department").unwrap());
    s.write(&rows(&p[1..]));
    let a = check(&s.note, &s.call("ls"), T + 9_000);
    assert_eq!(a.text, p[0]);
    assert!(a.hold, "the call ran before the seat had its rules");
    s.write(&row("PreToolUse:Bash", &a.text));
    let a = check(&s.note, &s.call("ls"), T + 12_000);
    assert!(a.text.is_empty() && !a.hold && a.tell.is_empty());
}

/// It never arrives: twice more, then one line to the master, and the seat works on.
#[test]
fn g6_after_two_more_tries_one_line_and_the_seat_works_on() {
    let s = seat("g6");
    let f = set(3);
    s.begin("startup", &f, "worker", T);
    s.write(&row("UserPromptSubmit", "hello"));
    let all: Vec<Answer> = (1..8).map(|i| check(&s.note, &s.call("ls"), T + i * 20_000)).collect();
    assert_eq!(all.iter().filter(|a| !a.text.is_empty()).count(), 2);
    assert_eq!(all.iter().filter(|a| a.hold).count(), 2);
    let told: Vec<&str> = all.iter().map(|a| a.tell.as_str()).filter(|t| !t.is_empty()).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(!told[0].contains('\n') && told[0].contains("worker") && told[0].contains("1 of 1"), "{}", told[0]);
    assert!(all.last().unwrap().text.is_empty() && !all.last().unwrap().hold);
}

/// A message brings a lost part too and is never held. Before the first rows are written nothing is judged.
#[test]
fn g7_a_message_brings_a_lost_part_and_is_not_held() {
    let s = seat("g7");
    let f = set(3);
    s.begin("startup", &f, "worker", T);
    let hello = s.ev("UserPromptSubmit", json!({"prompt": "hello"}));
    let a = check(&s.note, &hello, T + 1_000);
    assert!(a.text.is_empty(), "nothing was measured yet");
    s.write(&row("UserPromptSubmit", "hello"));
    let a = check(&s.note, &hello, T + 60_000);
    assert!(a.text.contains("# I am a worker") && !a.hold);
    let a = check(&s.note, &s.ev("Stop", json!({})), T + 120_000);
    assert!(a.text.is_empty() && !a.hold, "the end of an answer is only a look");
}

/// The sheet of a step comes before its first act, once; two calls of one answer both wait; another call does not.
#[test]
fn g8_the_sheet_of_a_step_comes_before_the_step() {
    let s = seat("g8");
    let f = set(3);
    s.begin("startup", &f, "master", T);
    s.write(&rows(&parts("master", &start_text(&f, "master", "department").unwrap())));
    assert!(check(&s.note, &s.call("ls"), T + 9_000).text.is_empty());
    let make = s.call("sh bin/cys-dept create sales");
    let a = check(&s.note, &make, T + 20_000);
    assert!(a.text.contains("- First ask for the name.") && a.hold, "{:?}", a.text);
    let b = check(&s.note, &make, T + 20_100);
    assert!(b.hold && b.text.is_empty(), "the second call of the same answer ran without the sheet");
    let c = check(&s.note, &s.call("ls"), T + 20_200);
    assert!(!c.hold && c.text.is_empty(), "a call of another kind was held");
    s.write(&row("PreToolUse:Bash", &a.text));
    for later in [23_000, 90_000_000] {
        let d = check(&s.note, &make, T + later);
        assert!(d.text.is_empty() && !d.hold, "given twice");
    }
    // after a compaction it is gone, so it comes again
    s.begin("compact", &f, "master", T + 95_000_000);
    s.write(&rows(&parts("master", &start_text(&f, "master", "department").unwrap())));
    assert!(check(&s.note, &make, T + 95_020_000).text.contains("- First ask for the name."));
}

/// After a resume nothing comes twice; what the record does not hold comes.
#[test]
fn g9_a_resume_gets_only_what_its_record_does_not_hold() {
    let s = seat("g9");
    let f = set(200);
    let p = parts("worker", &start_text(&f, "worker", "department").unwrap());
    s.write(&rows(&p[..1]));
    s.begin("resume", &f, "worker", T);
    let got: Vec<Option<String>> = (1..=p.len()).map(|n| part(&s.note, &s.start("resume"), n, SLOW, T)).collect();
    assert_eq!(got[0], None, "part 1 stands in the record already");
    assert!(got[1..].iter().zip(&p[1..]).all(|(g, w)| g.as_ref() == Some(w)));
}

/// Guard: a fault of this check never stops a seat, and a helper has its own conversation.
#[test]
fn g10_a_fault_never_holds_the_seat() {
    let s = seat("g10");
    s.begin("startup", &set(3), "master", T);
    let quiet = |a: Answer| assert!(!a.hold, "held by a fault");
    quiet(check(&s.note, &s.call("ls"), T + 60_000)); // no record at all
    let make = check(&s.note, &s.call("cys-dept create x"), T + 61_000);
    assert!(!make.hold, "without a record nobody can see whether the sheet came");
    let helper = s.ev("PreToolUse", json!({"agent_id": "a1", "tool_input": {"command": "cys-dept create x"}}));
    s.write(&row("UserPromptSubmit", "hello"));
    let a = check(&s.note, &helper, T + 90_000);
    assert!(a.text.is_empty() && !a.hold);
    std::fs::write(&s.note, "{ broken").unwrap();
    quiet(check(&s.note, &s.call("ls"), T + 99_000));
    quiet(check(&s.dir.join("no-such-note.json"), &s.call("ls"), T));
    assert!(Input::read("no json").is_none());
}

/// What does not fit into the start comes with the first calls and holds none.
#[test]
fn g11_the_rest_comes_with_the_first_calls_and_holds_none() {
    let s = seat("g11");
    let f = set(3);
    s.begin("startup", &f, "worker", T);
    // a made-up rule counts as the user's and never moves, so the rest is put into the note here
    let more: String = (0..250).map(|i| format!("- late {i:04}: {}\n", "y".repeat(85))).collect();
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&s.note).unwrap()).unwrap();
    v["sheets"].as_array_mut().unwrap().push(json!(["more", more]));
    std::fs::write(&s.note, v.to_string()).unwrap();
    s.write(&rows(&parts("worker", &start_text(&f, "worker", "department").unwrap())));
    let mut got = String::new();
    for i in 1..12 {
        let a = check(&s.note, &s.call("ls"), T + i * 10_000);
        assert!(!a.hold);
        s.write(&row("PreToolUse:Bash", &a.text));
        got.push_str(&a.text);
    }
    let wrong: Vec<(&str, usize)> = more.lines().map(|l| (&l[..11], got.matches(l).count())).filter(|x| x.1 != 1).collect();
    assert!(wrong.is_empty(), "missing or twice: {wrong:?}; heads: {:?}", got.lines().filter(|l| l.starts_with('■')).collect::<Vec<_>>());
}

/// The user's own file beside the rules comes whole, and the release proof is not disturbed by it.
#[test]
fn g12_the_users_own_file_comes_whole() {
    let s = seat("g12");
    let f = set(3);
    let his: String = (0..130).map(|i| format!("- 내 규칙 {i:03}: {}\n", "가".repeat(88))).collect();
    begin(&s.note, &s.start("startup"), Some(("v1 base", &f)), "worker", "department", &his, T).unwrap();
    let got: Vec<String> = (1..9).filter_map(|n| part(&s.note, &s.start("startup"), n, SLOW, T)).collect();
    assert!(his.lines().all(|l| got.iter().any(|g| g.contains(l))), "one of his lines is missing");
    s.write(&rows(&got));
    assert_eq!(crate::living_rules::deliver::prove(&s.record, &f, "worker", "department"), Ok(()));
}

/// `cys rules sheet <id>` reads the same sheet that the step would bring.
#[test]
fn g13_a_sheet_can_be_read_early() {
    let s = seat("g13");
    s.begin("startup", &set(3), "master", T);
    assert!(sheet(&s.note, "team").expect("the sheet").contains("- First ask for the name."));
    assert_eq!(sheet(&s.note, "nonsense"), None);
}

/// The start hook promises parts only when the four hooks that bring them run in this very start. Else the old way stays.
#[test]
fn g14_parts_are_promised_only_when_their_hooks_run() {
    let s = seat("g14");
    let (now, clear, short) = (s.start("startup"), s.start("clear"), Duration::from_millis(80));
    assert!(!signed_in(&s.note, &now, short, T), "nobody runs");
    for n in 1..=3 {
        sign_in(&s.note, &now, n, T);
    }
    assert!(!signed_in(&s.note, &now, short, T), "one of the four is missing");
    sign_in(&s.note, &now, 4, T);
    assert!(signed_in(&s.note, &now, SLOW, T), "all four run");
    assert!(!signed_in(&s.note, &clear, short, T), "they belong to another start");
    assert!(!signed_in(&s.note, &now, short, T + 120_000), "that was two minutes ago");
}

/// The four sign in at the same moment; none may push another out.
#[test]
fn g15_all_four_can_sign_in_at_once() {
    let s = seat("g15");
    for round in 0..20 {
        let at = T + round * 100_000;
        std::thread::scope(|t| {
            for n in 1..=4 {
                let s = &s;
                t.spawn(move || sign_in(&s.note, &s.start("startup"), n, at));
            }
        });
        assert!(signed_in(&s.note, &s.start("startup"), Duration::from_millis(50), at), "round {round}");
    }
}

/// The start hook ended without rules, on whatever way: the others stop waiting at once and nothing is checked later.
#[test]
fn g16_a_start_without_rules_lets_the_others_go() {
    let s = seat("g16");
    let no_record = Input::start("", "");
    for end in [&s.start("startup"), &no_record] {
        nothing(&s.note, end, T).unwrap();
        let t = Instant::now();
        assert_eq!(part(&s.note, &s.start("startup"), 1, SLOW, T), None);
        assert!(t.elapsed() < Duration::from_secs(2), "it waited {:?}", t.elapsed());
        assert!(check(&s.note, &s.call("ls"), T + 60_000).text.is_empty());
        assert_eq!(given(&s.note, &s.record), None);
    }
    // a word without a record counts only for the start it fell into
    nothing(&s.note, &no_record, T).unwrap();
    assert_eq!(part(&s.note, &s.start("startup"), 1, Duration::from_millis(50), T + 30_000), None);
    s.begin("startup", &set(3), "worker", T + 30_000);
    assert!(part(&s.note, &s.start("startup"), 1, SLOW, T + 30_000).is_some());
}

/// The launcher leaves the rules out of its own text only for the conversation that got them from the hooks.
#[test]
fn g17_the_launcher_asks_for_this_very_conversation() {
    let s = seat("g17");
    assert_eq!(given(&s.note, &s.record), None, "no note");
    s.begin("startup", &set(3), "worker", T);
    assert_eq!(given(&s.note, &s.record).as_deref(), Some("worker"));
    assert_eq!(given(&s.note, &s.dir.join("other.jsonl")), None, "another conversation");
    assert_eq!(given(&s.note, Path::new("")), None, "no conversation known");
}

/// What Claude Code reads. A held call says that it did not run; a text alone never decides about a call.
#[test]
fn g18_the_answer_has_the_form_claude_code_reads() {
    let a = |text: &str, hold| Answer { text: text.into(), hold, tell: String::new() };
    assert_eq!(a("", false).json("PreToolUse"), None);
    let v: Value = serde_json::from_str(&a("RULE", false).json("UserPromptSubmit").unwrap()).unwrap();
    assert_eq!(v, json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": "RULE"}}));
    let v: Value = serde_json::from_str(&a("RULE", false).json("PreToolUse").unwrap()).unwrap();
    assert_eq!(v["hookSpecificOutput"]["additionalContext"], "RULE");
    assert!(v["hookSpecificOutput"].get("permissionDecision").is_none());
    for text in ["RULE", ""] {
        let v: Value = serde_json::from_str(&a(text, true).json("PreToolUse").unwrap()).unwrap();
        let o = &v["hookSpecificOutput"];
        assert_eq!(o["permissionDecision"], "deny");
        assert!(o["permissionDecisionReason"].as_str().is_some_and(|r| r.contains("did NOT run") && r.contains("same call")), "{o}");
        assert_eq!(o.get("additionalContext").is_some(), !text.is_empty());
    }
}

/// Two compactions one after the other: the second start never takes the note of the first, where everything has arrived.
#[test]
fn g19_a_second_compaction_gets_its_own_parts() {
    let s = seat("g19");
    let f = set(3);
    s.begin("compact", &f, "worker", T);
    s.write(&rows(&parts("worker", &start_text(&f, "worker", "department").unwrap())));
    check(&s.note, &s.call("ls"), T + 6_000);
    assert!(seen_whole(&s.note));
    assert_eq!(promised(&s.note, &s.start("compact"), Duration::from_millis(50), T + 40_000), None, "that is the first one's word");
    s.begin("compact", &f, "worker", T + 41_000);
    assert_eq!(promised(&s.note, &s.start("compact"), SLOW, T + 40_000), Some(true));
    assert!(part(&s.note, &s.start("compact"), 1, SLOW, T + 40_000).is_some());
}

/// A seat without our hooks gets everything in one text. When the hooks have brought it, exactly that block falls out of the launch.
#[test]
fn g20_one_text_for_a_seat_without_hooks() {
    let f = set(3);
    let all = whole(&f, "master", "department", "- my own wish").unwrap();
    for p in parts("master", &start_text(&f, "master", "department").unwrap()) {
        assert_eq!(all.matches(p.trim_end()).count(), 1);
    }
    assert!(all.contains("First ask for the name.") && all.contains("my own wish") && all.trim_end().ends_with(END));
    assert_eq!(without(&format!("{all}\n\nThe index.")), "The index.");
    assert_eq!(without(&format!("Welcome back.\n{all}\nGo on.")), "Welcome back.\nGo on.");
    assert_eq!(without("no rules here"), "no rules here");
    assert!(!without(&all).trim().is_empty(), "an empty launch text would not start the seat");
}

/// A seat that has its whole start out of an approved version keeps that version. While a part is missing, a change brings everything anew:
/// no part of one version beside a part of the other. Text that nobody has approved is compared as long as the seat lives.
#[test]
fn g21_what_is_still_to_come_comes_from_one_version() {
    let s = seat("g21");
    let (old, new) = (set(200), set(300));
    let want = parts("worker", &start_text(&new, "worker", "department").unwrap());
    s.begin("startup", &old, "worker", T);
    let had = parts("worker", &start_text(&old, "worker", "department").unwrap());
    assert!(had.len() > 1, "premise");
    assert_eq!(pending(&s.note), Some(("v1 base".into(), "worker".into())), "nothing has arrived yet");
    s.write(&rows(&had[1..]));
    renew(&s.note, &s.record, ("v2 base", &new), "department", "", Some(T)).unwrap();
    assert_eq!(pending(&s.note).unwrap().0, "v2 base");
    assert_eq!(part(&s.note, &s.start("startup"), 1, SLOW, T).as_ref(), Some(&want[0]));
    s.write(&rows(&want));
    check(&s.note, &s.call("ls"), T + 6_000);
    assert_eq!(pending(&s.note), None, "a running seat keeps its approved version");
    let raw = format!("{UNAPPROVED}1 base");
    begin(&s.note, &s.start("startup"), Some((raw.as_str(), &new)), "worker", "department", "", T).unwrap();
    s.write(&rows(&want));
    check(&s.note, &s.call("ls"), T + 6_000);
    // the sheet "more" goes out with this very call, so only the parts of the start can have arrived
    assert!(start_is_there(load(&s.note).unwrap()["items"].as_array().unwrap()), "premise: the whole start is there");
    assert_eq!(pending(&s.note), Some((raw, "worker".into())), "nobody has approved it");
}

/// Its start is there whole, out of an approved version, but no hook has looked into the record yet when another version is approved. The seat
/// keeps the version of its start, for the steps too.
#[test]
fn g22_a_whole_start_that_no_hook_has_looked_at_keeps_its_version_for_the_steps() {
    let s = seat("g22");
    let old = set(3);
    let mut new = old.clone();
    let role = new.get_mut("directives/MASTER_DIRECTIVE.md").unwrap();
    *role = role.replace("First ask for the name.", "First ask for the place.");
    s.begin("startup", &old, "master", T);
    s.write(&rows(&parts("master", &start_text(&old, "master", "department").unwrap())));
    assert_eq!(pending(&s.note).expect("premise: nobody has looked yet").0, "v1 base");
    renew(&s.note, &s.record, ("v2 base", &new), "department", "", None).unwrap();
    let team = sheet(&s.note, "team").unwrap();
    assert!(team.contains("ask for the name."), "the start of one version, a step of the other: {team}");
    assert_eq!(load(&s.note).unwrap()["of"], "v1 base");
    assert_eq!(pending(&s.note), None, "a seat with its whole start is not compared any more");
    assert!(check(&s.note, &s.call("ls"), T + 6_000).text.is_empty(), "nothing comes a second time");
}
