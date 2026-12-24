//! 0.15.6 rows 10-II and 11. The names are the ones of round/_evidence/A5926/RED-TEXTS-717.tsv.
use super::*;

fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("cys-p13-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(d.join("round/tickets")).unwrap();
    d
}
fn file(pack: &Path, rel: &str, text: &str) -> PathBuf {
    let p = pack.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}
/// Goes on, with these lines as what was left, and every check could judge.
fn left(lines: &[&str]) -> Result<Left, String> {
    Ok(Left { lines: lines.iter().map(|s| s.to_string()).collect(), not_judged: String::new() })
}
fn closing(pack: &Path, said: &[&str], report: &str) -> Result<Left, String> {
    closing_with(pack, said, file(pack, "round/REPORT.md", report))
}
fn closing_with(pack: &Path, said: &[&str], artifact: PathBuf) -> Result<Left, String> {
    done(pack, &DoneAsk { oid: "O-1".into(), by: "master".into(), said: said.iter().map(|s| s.to_string()).collect(), artifact })
}
/// Seat 1 is the head, 2 = worker, 3 = worker-3, 4 = the reviewer, 5 = the CSO.
fn roles() -> BTreeMap<u64, String> {
    [(1, "master"), (2, "worker"), (3, "worker-3"), (4, "reviewer-codex"), (5, "cso")].into_iter().map(|(n, r)| (n, r.to_string())).collect()
}
/// The head sends `line` to seat `to`; what went out is recorded, as `cys send` does.
fn head_sends(pack: &Path, to: u64, line: &str) -> Result<(), String> {
    head_sends_all(pack, &[to], line).map(|_| ())
}
/// One send to several seats. Ok = the reasons why a check could not judge.
fn head_sends_all(pack: &Path, to: &[u64], line: &str) -> Result<Vec<String>, String> {
    let may = send(pack, &roles(), 1, to, line)?;
    to.iter().for_each(|seat| sent(pack, &may.gets, *seat));
    Ok(may.not_judged)
}
fn refused(pack: &Path, check: &str) -> usize {
    read(pack).0.iter().filter(|r| r.check == check && r.outcome == "refused").count()
}

const LEFT: &str = "/x/run.log : 11 rows deleted, 3 skipped because commits exist only there";

#[test]
fn p13_done_is_refused_when_the_report_hides_what_the_record_says_was_left() {
    let p = scratch("hide");
    let say = closing(&p, &[LEFT], "# Report\nAll rows are gone.\n").expect_err("P13-1 done was accepted although the report names nothing left");
    assert!(say.contains("보고서에는 없습니다") && say.contains("3 skipped because") && say.contains("REPORT.md"), "{say}");
    assert!(say.contains("cys refusals allow done-missing \"O-1\" --reason"), "the way out is not named: {say}");
    assert_eq!(refused(&p, DONE_MISSING), 1, "the refusal is not counted");
    // the worker's claim counts as the record too
    assert!(closing(&p, &["tests run", "the Windows half was not measured"], "all good").is_err());
}

#[test]
fn p13_done_passes_when_the_report_names_it_and_hands_the_list_back() {
    let p = scratch("names");
    for report in ["# Report\nrows skipped 3: kept, commits only there\n", "## 하지 못한 것\n\n- 세 줄은 남겨 두었습니다\n", "Remaining: three rows\n"] {
        assert_eq!(closing(&p, &[LEFT], report), left(&[LEFT]), "P13-2 the list of what was left is not handed back for {report:?}");
    }
    assert_eq!(refused(&p, DONE_MISSING), 0);
}

#[test]
fn p13_a_report_that_says_nothing_is_missing_does_not_cover_the_record() {
    let p = scratch("none");
    for report in ["빠진 것: 없음\n", "## What is missing\nnone\n", "Remaining: 0\n"] {
        assert!(closing(&p, &[LEFT], report).is_err(), "P13-3 {report:?} was taken as naming what was left");
    }
}

#[test]
fn p13_zero_and_nothing_are_not_something_left() {
    let p = scratch("zero");
    for said in ["2810 passed, 0 skipped", "skipped: 0", "nothing was skipped", "no row was left open", "every line done", "오류가 나지 못하게 막았습니다"] {
        assert_eq!(closing(&p, &[said], "done"), left(&[]), "{said:?}");
    }
    assert_eq!(read(&p).0.len(), 0);
}

#[test]
fn p13_the_way_out_needs_a_reason_and_opens_one_name_of_one_check() {
    let p = scratch("allow");
    assert!(allow(&p, DONE_MISSING, "O-1", "  짧다  ", "master").expect_err("P13-5 a reason of two characters was taken").contains("이유를"));
    assert!(allow(&p, "no-such", "O-1", "a reason that is long enough", "master").unwrap_err().contains("done-missing"));
    assert!(closing(&p, &[LEFT], "all good").is_err());
    allow(&p, TICKET_INPUT, "O-1", "another check, the same name", "master").unwrap();
    allow(&p, DONE_MISSING, "O-2", "the same check, another name", "master").unwrap();
    assert!(closing(&p, &[LEFT], "all good").is_err(), "another check or name opened this one");
    allow(&p, DONE_MISSING, "O-1", "주인님께 말로 이미 알렸습니다", "master").unwrap();
    assert_eq!(closing(&p, &[LEFT], "all good"), left(&[LEFT]));
    let row = read(&p).0.into_iter().rev().find(|r| r.outcome == "allowed").unwrap();
    assert_eq!((row.name.as_str(), row.why.as_str(), row.by.as_str()), ("O-1", "주인님께 말로 이미 알렸습니다", "master"));
}

#[test]
fn p13_a_ticket_split_over_two_workers_needs_a_named_integrator() {
    let p = scratch("split");
    let t = file(&p, "round/tickets/TICKET-A.md", "# TICKET A [head -> worker]\nBuild the two halves.\n");
    head_sends(&p, 2, "[head -> worker] ticket round/tickets/TICKET-A.md (read whole)").unwrap();
    head_sends(&p, 2, "[head -> worker] again: round/tickets/TICKET-A.md").expect("the same worker again");
    let say = head_sends(&p, 3, "[head -> worker-3] you take half 2 of round/tickets/TICKET-A.md").expect_err("P13-6 the second worker got the ticket without an integrator");
    assert!(say.contains("합칠 담당이 없습니다: worker, worker-3") && say.contains("integrator:"), "{say}");
    assert!(say.contains(&format!("cys refusals allow ticket-split \"{}\" --reason", t.display())), "{say}");
    head_sends(&p, 3, "[head -> worker-3] hand-over from worker: round/tickets/TICKET-A.md").expect("a hand-over is not a split");
    file(&p, "round/tickets/TICKET-B.md", "# TICKET B [head -> worker, worker-3]\nintegrator: worker\n");
    head_sends(&p, 3, "round/tickets/TICKET-B.md").expect("a named integrator");
    file(&p, "round/tickets/TICKET-C.md", "# TICKET C [head -> worker, worker-3] NOTES (read only; no code)\n");
    head_sends(&p, 3, "round/tickets/TICKET-C.md").expect("read-only work has nothing to merge");
}

#[test]
fn p13_a_ticket_addressed_to_two_workers_is_refused_at_its_first_send() {
    let p = scratch("addressed");
    file(&p, "round/tickets/TICKET-D.md", "# TICKET D (head 605) -> worker 596 (runners) and worker-3 (guest)\nBuild it.\n");
    assert!(head_sends(&p, 2, "round/tickets/TICKET-D.md").is_err(), "P13-7 a ticket for two workers without an integrator went out");
    file(&p, "round/tickets/TICKET-E.md", "# TICKET E -> worker-3 664 (the ONE worker of this chain, not worker)\nBuild it.\n");
    head_sends(&p, 3, "round/tickets/TICKET-E.md").expect("a remark in brackets is not a second address");
}

#[test]
fn p13_a_ticket_whose_files_are_not_there_is_refused() {
    let p = scratch("input");
    file(&p, "round/tickets/TICKET-F.md", "# F -> worker\nRead first: round/_evidence/x/NOTES.md, round/a/r1..r3.json, /somewhere/tree and PLAN.md\nWrite round/_evidence/x/OUT.md\n");
    let say = head_sends(&p, 2, "round/tickets/TICKET-F.md").expect_err("P13-8 a ticket that points to a missing file went out");
    assert!(say.contains("파일이 없습니다: round/_evidence/x/NOTES.md\n"), "only the missing file on the read line is named: {say}");
    file(&p, "round/_evidence/x/NOTES.md", "notes");
    head_sends(&p, 2, "round/tickets/TICKET-F.md").expect("the file is there now");
    let say = head_sends(&p, 2, "read round/tickets/TICKET-GONE.md").expect_err("P13-8b a line that names a missing ticket went out");
    assert!(say.contains("티켓 파일이 없습니다: round/tickets/TICKET-GONE.md"), "{say}");
    head_sends(&p, 2, "as in TICKET-OLD.md").expect("a bare name is not judged");
}

#[test]
fn p13_an_owner_decision_in_a_ticket_needs_its_place() {
    let p = scratch("decision");
    file(&p, "round/tickets/TICKET-G.md", "# G -> worker\nOWNER DECISION: he wants all three\n");
    assert!(head_sends(&p, 2, "round/tickets/TICKET-G.md").expect_err("P13-9 an owner decision without a place went out").contains("주인님의 결정"));
    file(&p, "round/tickets/TICKET-G.md", "# G -> worker\nOWNER DECISION: he wants all three (2026-12-20, OWNER-X.txt)\n");
    head_sends(&p, 2, "round/tickets/TICKET-G.md").expect("the place is named");
}

#[test]
fn p13_only_a_head_on_its_way_to_a_worker_is_looked_at() {
    let p = scratch("who");
    let line = "round/tickets/TICKET-GONE.md";
    for (me, to) in [(2, 3), (4, 2), (1, 4), (1, 5), (9, 2), (1, 9)] {
        assert_eq!(send(&p, &roles(), me, &[to], line), Ok(Sendable::default()), "seat {me} to seat {to}");
    }
    assert_eq!(read(&p).0.len(), 0);
}

#[test]
fn p13_the_list_counts_by_name_and_shows_the_reason() {
    let p = scratch("list");
    let _ = closing(&p, &[LEFT], "all good");
    let _ = closing(&p, &[LEFT], "all good");
    allow(&p, DONE_MISSING, "O-1", "the owner was told by voice", "master").unwrap();
    let l = list(&p, "");
    assert!(l.contains("done-missing: 막음 2번, 이유를 적고 지나감 1번"), "P13-11 the count is missing: {l:?}");
    assert!(l.contains("  O-1 | 막음 2번 | 지나간 이유: the owner was told by voice"), "{l}");
    assert!(l.contains("ticket-split: 막음 0번"), "a check that stopped nothing is listed too: {l}");
    assert!(list(&p, "2999-01-01T00:00:00Z").contains("done-missing: 막음 0번"));
}

#[test]
fn p13_a_torn_ledger_line_is_kept_apart_and_stops_nothing() {
    let p = scratch("torn");
    file(&p, "round/_refusals/ledger.jsonl", "{\"ts\":\"2026-12-20T");
    allow(&p, DONE_MISSING, "O-1", "a reason that is long enough", "master").unwrap();
    let (rows, bad) = read(&p);
    assert_eq!((rows.len(), bad), (1, 1), "P13-12 the row after a torn line is lost");
    assert!(list(&p, "").contains("읽지 못한 기록 줄: 1"));
    assert!(closing(&p, &[LEFT], "all good").is_ok());
}

// ---- review round 1 (gemini, 0156-A5926-P13-r1): M1, M2, M3, m1-m4
/// Three ways a record cannot be kept; a folder or a file stands where the other is expected, so this works for every user and system.
#[test]
fn p13_without_a_record_nothing_is_refused_and_the_step_says_so() {
    for (name, in_the_way) in [("no-folder", "round/_refusals"), ("no-file", "round/_refusals/ledger.jsonl/x"), ("read-only", "round/_refusals/ledger.jsonl")] {
        let p = scratch(name);
        let blocked = file(&p, in_the_way, "");
        let lock = |on: bool| {
            let mut may = std::fs::metadata(&blocked).unwrap().permissions();
            may.set_readonly(on);
            std::fs::set_permissions(&blocked, may).unwrap();
        };
        lock(true);
        assert!(allow(&p, DONE_MISSING, "O-1", "a reason that is long enough", "master").is_err(), "{name}: the record could be written, the case is not made");
        let went = closing(&p, &[LEFT], "all good").unwrap_or_else(|say| panic!("P13-13 {name}: refused, and nobody can take the way out: {say}"));
        assert!(went.lines == [LEFT] && went.not_judged.contains("막지 않았습니다"), "{name}: {went:?}");
        let notes = head_sends_all(&p, &[2], "round/tickets/TICKET-GONE.md").unwrap_or_else(|say| panic!("P13-13b {name}: {say}"));
        assert!(notes.len() == 1 && notes[0].contains("막지 않았습니다"), "{name}: {notes:?}");
        lock(false);
    }
}

#[test]
fn p13_a_reason_given_before_counts_on_a_read_only_record() {
    let p = scratch("read-only-allowed");
    allow(&p, DONE_MISSING, "O-1", "the owner was told by voice", "master").unwrap();
    let mut may = std::fs::metadata(ledger_path(&p)).unwrap().permissions();
    may.set_readonly(true);
    std::fs::set_permissions(ledger_path(&p), may).unwrap();
    assert_eq!(closing(&p, &[LEFT], "all good"), left(&[LEFT]));
}

#[test]
fn p13_korean_counts_and_what_is_done_since_are_not_something_left() {
    let p = scratch("korean");
    let wrong: Vec<&str> = [
        "미완료 0건", "건너뛴 0개", "0건 미완료", "남은 일 없음", "건너뛴 항목 없음", "건너뛴 줄은 없습니다", "미완료: 없음",
        "the previously skipped tests pass", "2 skipped tests now pass", "the skipped rows are now done", "0 of the rows in this long table were skipped", "0/12 skipped", "skipped 0 of 12",
    ]
    .into_iter()
    .filter(|said| closing(&p, &[said], "done") != left(&[]))
    .collect();
    assert_eq!(wrong, Vec::<&str>::new(), "P13-14 taken as something left");
}

#[test]
fn p13_what_is_left_is_still_seen_beside_a_zero_or_a_negation() {
    let p = scratch("still");
    for said in [
        "미완료 3건", "건너뛴 2개", "기계가 없어서 측정하지 않았습니다", "측정하지 않았습니다, 기계가 없어서", "0 failed, 3 skipped", "commit 0a1b2c3 was not tested",
        "no Windows machine here, so not measured", "not measured since there is no machine", "not measured now", "3/12 skipped", "2 tests skipped now, they pass on the other Mac",
    ] {
        assert!(closing(&p, &[said], "all good").is_err(), "P13-14b {said:?} was not seen");
    }
}

#[test]
fn p13_a_report_nobody_can_read_here_is_not_judged() {
    let p = scratch("no-text");
    let large = "x".repeat(READ_CAP as usize + 1);
    for (rel, text) in [
        ("a.bin", "PNG\0\0"),
        ("b.md", large.as_str()),
        ("c.md", "# Bericht\nAlle Zeilen wurden geprüft, drei Zeilen blieben stehen, weil nur dort Commits liegen.\n"),
        ("d.md", "三行を残しました。理由はコミットです。"),
    ] {
        let went = closing_with(&p, &[LEFT], file(&p, rel, text)).unwrap_or_else(|say| panic!("P13-15 {rel}: {}", say.lines().next().unwrap_or("")));
        assert!(went.lines == [LEFT] && went.not_judged.contains("판단하지 않았습니다"), "{rel}: {went:?}");
    }
    assert_eq!(refused(&p, DONE_MISSING), 0);
}

#[test]
fn p13_a_report_in_other_words_names_it_and_a_closed_rest_does_not() {
    let p = scratch("words");
    for report in ["Deferred: three rows\n", "The three rows are out of scope here.\n", "## Remaining\n\n- three rows\n", "Remaining rows were kept, not closed\n"] {
        assert_eq!(closing(&p, &[LEFT], report), left(&[LEFT]), "P13-22 {report:?} names it");
    }
    for report in ["All remaining items were completed\n", "## Remaining\n\n## Result\nall of it is done\n"] {
        assert!(closing(&p, &[LEFT], report).is_err(), "P13-22b {report:?} was taken as naming what was left");
    }
}

#[test]
fn p13_one_send_to_two_workers_is_a_split() {
    let p = scratch("one-send");
    file(&p, "round/tickets/TICKET-H.md", "# TICKET H\nBuild the two halves.\n");
    let say = head_sends_all(&p, &[2, 3], "round/tickets/TICKET-H.md").expect_err("P13-16 one send gave a ticket to two workers without an integrator");
    assert!(say.contains("합칠 담당이 없습니다: worker, worker-3"), "{say}");
    assert_eq!(read(&p).0.iter().filter(|r| r.outcome == "given").count(), 0);
    head_sends_all(&p, &[2, 3], "round/tickets/TICKET-H.md (integrator of both halves and of the tests: worker-3)").expect("a named integrator");
    head_sends_all(&p, &[2, 3], "again: round/tickets/TICKET-H.md").expect("both have it already");
    file(&p, "round/tickets/TICKET-I.md", "# TICKET I\nBuild it.\n");
    head_sends_all(&p, &[2, 4, 5], "round/tickets/TICKET-I.md").expect("one worker, a reviewer and the CSO are no split");
}

/// From the replay over past work: RESUME-W2-W3.txt went to two workers and named the ticket of one of them (TICKET-U3-CODE).
#[test]
fn p13_a_line_to_two_workers_may_name_the_ticket_of_one() {
    let p = scratch("ticket-of-one");
    file(&p, "round/tickets/TICKET-Q.md", "# TICKET Q (0.15.4, head -> worker-3, lane Y) - work gate\nBuild it.\n");
    let line = "[head -> worker, worker-3] RESUME. worker: go on. worker-3: Q (tickets/TICKET-Q.md).";
    head_sends_all(&p, &[2, 3], line).expect("the ticket says itself who does it");
    let given: Vec<String> = read(&p).0.into_iter().filter(|r| r.outcome == "given").map(|r| r.by).collect();
    assert_eq!(given, ["worker-3"], "P13-26 the other worker is written down for a ticket that is not its own");
    assert!(head_sends(&p, 2, "you take half 2 of round/tickets/TICKET-Q.md").is_err());
    file(&p, "round/tickets/TICKET-R.md", "# TICKET R (0.15.4, head -> worker, worker-3) - work gate\nBuild it.\n");
    assert!(head_sends(&p, 2, "round/tickets/TICKET-R.md").is_err(), "P13-26b an address in brackets was not read");
}

#[test]
fn p13_each_worker_is_written_down_when_its_own_line_arrived() {
    let p = scratch("each");
    file(&p, "round/tickets/TICKET-J.md", "# TICKET J (read only)\nCount it.\n");
    let may = send(&p, &roles(), 1, &[2, 3], "round/tickets/TICKET-J.md").unwrap();
    sent(&p, &may.gets, 2);
    let given: Vec<String> = read(&p).0.into_iter().filter(|r| r.outcome == "given").map(|r| r.by).collect();
    assert_eq!(given, ["worker"], "P13-24 a worker whose line did not arrive is written down");
}

#[test]
fn p13_files_still_to_come_are_not_inputs() {
    let p = scratch("outputs");
    file(&p, "round/_evidence/a/PLAN.md", "plan");
    file(&p, "round/tickets/TICKET-K.md", "# K -> worker\nRead round/_evidence/a/PLAN.md and write round/_reviews/OUT.json\nRead-only for round/_evidence/a/LATER.md\n");
    head_sends(&p, 2, "round/tickets/TICKET-K.md").unwrap_or_else(|say| panic!("P13-17 {say}"));
    for line in ["write round/tickets/TICKET-NEXT.md and wait", "wait for round/tickets/TICKET-NEXT.md", "다음에 작성할 것: round/tickets/TICKET-NEXT.md"] {
        head_sends(&p, 2, line).unwrap_or_else(|say| panic!("P13-17b {line:?}: {say}"));
    }
    assert!(head_sends(&p, 2, "your ticket: round/tickets/TICKET-NEXT.md").is_err());
}

#[test]
fn p13_a_list_under_an_input_heading_is_looked_at() {
    let p = scratch("list-inputs");
    file(&p, "round/tickets/TICKET-L.md", "# L -> worker\n## Inputs\n\n- round/_evidence/MISSING.md\n- notes\n\n## Output\n- round/_evidence/NEW.md\n");
    let say = head_sends(&p, 2, "round/tickets/TICKET-L.md").expect_err("P13-18 a missing file in the list of inputs was not seen");
    assert!(say.contains("파일이 없습니다: round/_evidence/MISSING.md\n"), "{say}");
    file(&p, "round/tickets/TICKET-M.md", "# M -> worker\n읽을것: round/_evidence/MISSING.md\n");
    assert!(head_sends(&p, 2, "round/tickets/TICKET-M.md").is_err(), "P13-18b");
}

#[test]
fn p13_an_owner_decision_is_read_below_its_heading_and_by_more_places() {
    let p = scratch("decision-2");
    for text in [
        "## Owner decision:\n2026-12-20: all three\n", "Owner decision: all three (A100123)\n", "Owner decision: all three, round/x/OWNER.json\n",
        "OWNER DECISION: all three, commit eef3718c9\n", "Owner decision: pending\n", "## Owner decision\n\n## Scope\nall\n",
    ] {
        file(&p, "round/tickets/TICKET-N.md", &format!("# N -> worker\n{text}"));
        head_sends(&p, 2, "round/tickets/TICKET-N.md").unwrap_or_else(|_| panic!("P13-19 refused: {text:?}"));
    }
    file(&p, "round/tickets/TICKET-N.md", "# N -> worker\n## Owner decision\n\nhe wants all three\n");
    assert!(head_sends(&p, 2, "round/tickets/TICKET-N.md").is_err(), "P13-19b a heading without a colon was not read");
}

#[test]
fn p13_read_only_about_one_file_is_no_read_only_ticket() {
    let p = scratch("read-only-word");
    let two = "# TICKET O -> worker, worker-3\n";
    file(&p, "round/tickets/TICKET-O.md", &format!("{two}Open the config read-only, then edit main.rs.\nRead only the first page of the plan.\n"));
    assert!(head_sends(&p, 2, "round/tickets/TICKET-O.md").is_err(), "P13-23 the words about one file let a code ticket pass");
    for line in ["READ-ONLY. Count the rows.", "Kind: read-only", "Rules: measure only, no code", "- read only\n", "읽기만 합니다"] {
        file(&p, "round/tickets/TICKET-P.md", &format!("{two}{line}\n"));
        head_sends(&p, 2, "round/tickets/TICKET-P.md").unwrap_or_else(|_| panic!("P13-23b {line:?} is a read-only ticket"));
    }
}

// ------------------------------------------------------------------------------------------------ order-origin (CEO A5961)
// The names are the ones of round/_evidence/A5961/RED-TEXTS-717.tsv.
const NOW: f64 = 1_797_700_000.0;
const DOWN: &str = "[CEO 지시] 홈페이지 첫 화면을 고치세요";

/// The ledger as `javis_open_orders.py open --all --json` prints it: six open orders, one claimed, one put off, one closed.
fn owner_orders() -> Vec<Order> {
    let row = |n: u32, state: &str, hours: f64, close: &str| {
        format!(
            r#"{{"at": {}, "at_iso": "x", "chars": 9, "claim": null, "close": {close}, "cls": "O", "first_line": "지시 {n}", "oid": "O-2026121{n}T000000Z-aaaaaaa{n}", "state": "{state}", "received": 1, "v": 1}}"#,
            NOW - hours * 3600.0
        )
    };
    let closed = r#"{"close_kind": "done", "by": "master", "artifact": null, "ts": 1797600000.5}"#;
    let lines = [
        row(1, "open", 200.0, "null"),
        row(2, "open", 3.0, "null"),
        row(3, "open", 30.0, "null"),
        row(4, "open", 0.5, "null"),
        row(5, "open", 100.0, "null"),
        row(6, "open", 90.0, "null"),
        row(7, "claimed", 50.0, "null"),
        row(8, "deferred", 2.0, r#"{"close_kind": "deferred"}"#),
        row(9, "closed", 1.0, closed),
    ];
    orders(&lines.join("\n")).expect("A5961-0 the ledger's own lines are not read")
}
fn id(n: u32) -> String {
    format!("O-2026121{n}T000000Z-aaaaaaa{n}")
}
fn asks(pack: &Path, said: Said) -> Result<Origin, String> {
    origin(pack, Some(&owner_orders()), NOW, "surface:12", DOWN, said)
}

#[test]
fn a5961_an_order_line_without_an_origin_is_refused_and_shown_the_open_orders_newest_first() {
    let p = scratch("origin-none");
    let say = asks(&p, Said::Nothing).expect_err("A5961-1 an order line went out without its origin");
    let place = |n: u32| say.find(&id(n)).unwrap_or_else(|| panic!("A5961-1 order {n} is not offered: {say}"));
    assert!(place(4) < place(2) && place(2) < place(3) && place(3) < place(7) && place(7) < place(6), "A5961-1 not newest first: {say}");
    assert!(!say.contains(&id(5)) && !say.contains(&id(1)) && say.contains("그 밖에 2건"), "A5961-1 five are shown, the rest is a number: {say}");
    assert!(!say.contains(&id(8)) && !say.contains(&id(9)), "A5961-1 an order that is closed or put off is offered: {say}");
    assert!(say.contains("30분 전") && say.contains("3시간 전") && say.contains("1일 전"), "A5961-1 the age: {say}");
    assert!(say.contains("--origin <지시 번호>") && say.contains("--no-origin \"<이유>\""), "A5961-1 the two ways are not named: {say}");
    assert!(!say.contains("cys refusals allow"), "A5961-1 a second way out is named: {say}");
    assert_eq!(refused(&p, ORDER_ORIGIN), 1, "A5961-1 the refusal is not counted");
    let rows = read(&p).0;
    assert!(!rows[0].name.contains("홈페이지") && !rows[0].why.contains("지시 4"), "A5961-1 the ledger holds the text of the line: {rows:?}");
}

#[test]
fn a5961_one_open_order_is_offered_and_never_filled_in() {
    let p = scratch("origin-one");
    let one: Vec<Order> = owner_orders().into_iter().filter(|o| o.oid == id(2)).collect();
    let say = origin(&p, Some(&one), NOW, "surface:12", DOWN, Said::Nothing).expect_err("A5961-2 the only open order was filled in");
    assert!(say.contains(&id(2)), "A5961-2 it is not offered: {say}");
    let none = origin(&p, Some(&[]), NOW, "surface:12", DOWN, Said::Nothing).expect_err("A5961-2 an empty list lets the line go");
    assert!(none.contains("열린 주인님 지시가 없습니다") && none.contains("--no-origin"), "A5961-2 {none}");
}

#[test]
fn a5961_a_stated_order_has_to_exist_and_to_be_open() {
    let p = scratch("origin-id");
    let unknown = asks(&p, Said::Order("O-20261201T000000Z-bbbbbbbb")).expect_err("A5961-3 an order that does not exist was accepted");
    assert!(unknown.contains("그런 지시 번호가 없습니다: O-20261201T000000Z-bbbbbbbb") && unknown.contains(&id(4)), "A5961-3 {unknown}");
    let closed = asks(&p, Said::Order(&id(9))).expect_err("A5961-4 a closed order was accepted");
    assert!(closed.contains("이미 닫힌 지시입니다") && closed.contains("(done, 1일 전)") && closed.contains(&id(4)), "A5961-4 not said how and when it was closed: {closed}");
    assert_eq!(refused(&p, ORDER_ORIGIN), 2, "A5961-4 the refusals are not counted");
    for n in [2, 7, 8] {
        let whole = id(n);
        for said in [whole.clone(), format!("{whole}.2")] {
            assert_eq!(asks(&p, Said::Order(&said)), Ok(Origin { field: Some(said.clone()), note: String::new() }), "A5961-5 {said} is open, claimed or put off");
        }
    }
}

/// gemini r1 m1
#[test]
fn a5961_a_dot_without_a_part_is_no_order_id() {
    let p = scratch("origin-dot");
    for said in [format!("{}.", id(2)), ".".to_string(), String::new()] {
        let say = asks(&p, Said::Order(&said)).err().unwrap_or_else(|| panic!("A5961-19 {said:?} was accepted"));
        assert!(say.contains("그런 지시 번호가 없습니다"), "A5961-19 {say}");
    }
}

#[test]
fn a5961_no_origin_needs_a_reason_and_the_reason_is_kept() {
    let p = scratch("origin-reason");
    let short = asks(&p, Said::NoOrder("  없음  ")).expect_err("A5961-6 a line went out with no real reason");
    assert!(short.contains("10자 이상"), "A5961-6 {short}");
    // with a reason the ledger of orders is not even needed
    let why = "설비 점검이라 주인님 지시와 관계가 없습니다";
    assert_eq!(origin(&p, None, NOW, "surface:12", DOWN, Said::NoOrder(why)), Ok(Origin { field: Some("none".into()), note: String::new() }), "A5961-7");
    let list = list(&p, "");
    assert!(list.contains("order-origin: 막음 1번, 이유를 적고 지나감 1번") && list.contains(why), "A5961-7 the reason is not in the list: {list}");
    let ahead = allow(&p, ORDER_ORIGIN, "surface:12", "a reason that is long enough", "master").expect_err("A5961-8 the way out can be opened ahead of the line");
    assert!(ahead.contains("--no-origin"), "A5961-8 {ahead}");
}

#[test]
fn a5961_what_cannot_be_judged_goes_out_and_says_so() {
    let p = scratch("origin-unread");
    let stated = origin(&p, None, NOW, "surface:12", DOWN, Said::Order("O-1")).expect("A5961-9 an unreadable list stops a stated order");
    assert_eq!(stated.field.as_deref(), Some("O-1"), "A5961-9 the stated order is lost");
    let nothing = origin(&p, None, NOW, "surface:12", DOWN, Said::Nothing).expect("A5961-9 an unreadable list stops the line");
    assert_eq!(nothing.field, None, "A5961-9 an origin was made up");
    assert!(stated.note.contains("읽지 못해") && nothing.note.contains("읽지 못해"), "A5961-9 it is not said");
    assert_eq!(read(&p).0.len(), 0, "A5961-9 counted as a refusal");
    assert!(orders("{\"oid\": \"O-1\"}\nTraceback\n").is_none(), "A5961-9 a broken answer reads as a list");
    assert_eq!(orders("").map(|o| o.len()), Some(0), "A5961-9 an empty list is a list");
    // nobody could take the way out when the record cannot be written
    let blocked = p.join("no-pack");
    std::fs::write(&blocked, "a file").unwrap();
    let on = origin(&blocked, Some(&owner_orders()), NOW, "surface:12", DOWN, Said::Nothing).expect("A5961-10 refused without a record");
    assert!(on.note.contains("기록을 쓸 수 없어"), "A5961-10 {on:?}");
}

#[test]
fn a5961_only_an_order_line_of_the_head_office_is_asked() {
    for yes in [DOWN, "[CEO 지시 · 긴급] 하나", "  [CEO 지시]둘", "[CEO handdown A12 -> dept-3] three"] {
        assert!(hands_down(yes), "A5961-11 not seen as an order line: {yes}");
    }
    for no in ["[CEO 지시 · 편성 3팀] 부서를 만듭니다", "[부서 보고] [CEO 지시] 를 끝냈습니다", "CEO 지시 잘 받았습니다", "[CEO 답] 네", ""] {
        assert!(!hands_down(no), "A5961-12 asked although it hands nothing down: {no}");
    }
    assert!(is_head_office(Path::new("/home/u/.cys/pack")), "A5961-13 the base pack is the head office");
    assert!(!is_head_office(Path::new("/home/u/.cys/pack-dept-dept-5")), "A5961-13 a department is asked");
}

/// CEO A5982 a: the reviewer's fence is counted like every check, and no window opens it for itself.
#[test]
fn the_reviewers_fence_is_counted_and_not_opened_by_a_reason() {
    assert!(CHECKS.contains(&"reviewer-fence"), "reviewer-fence is not in the list of checks");
    let dir = std::env::temp_dir().join(format!("cys-a5982-allow-{}", std::process::id()));
    let e = allow(&dir, "reviewer-fence", "surface.create", "a reason that is long enough", "reviewer-x").unwrap_err();
    assert!(e.contains("부서장이 자기 창에서"), "{e}");
    assert!(!ledger_path(&dir).exists(), "nothing was written");
}

/// CEO A6043: the refused text is counted like every check; the way out is a word before the sign, not a reason.
#[test]
fn the_shell_sign_is_counted_and_not_opened_by_a_reason() {
    assert!(CHECKS.contains(&"shell-sign"), "shell-sign is not in the list of checks");
    let dir = std::env::temp_dir().join(format!("cys-a6043-allow-{}", std::process::id()));
    let e = allow(&dir, "shell-sign", "surface.send_text", "a reason that is long enough", "master").unwrap_err();
    assert!(e.contains("느낌표"), "{e}");
}
