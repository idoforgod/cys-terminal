//! R3: the start check, as a start runs it (the shipped javis_preflight.py, which asks the built `cys`), on a scratch home: the rule
//! files are compared with the approved version, not with a fixed list of old passages, and a difference never stops the start.
//! 0156-TICKETRULES: on the same home, the tickets and the review requests of javis_orchestra.py.
use cys::living_rules::{active, sums, APPROVED};
use cys::pack::CEO_SEPARATOR;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const WORKER: &str = "directives/WORKER_DIRECTIVE.md";
const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
const CEO: &str = "directives/CEO_TEMPLATE.md";
const LAW: &str = "directives/ABSOLUTE_RULES.md";

/// A scratch home whose `.cys/pack` holds the rule files this version ships.
fn home(case: &str) -> PathBuf {
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("rules-start-{case}-{}", std::process::id()));
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack");
    for pack in [".cys/pack", ".cys/pack-dept-x"] {
        std::fs::create_dir_all(home.join(pack).join("directives")).unwrap();
        for (file, text) in active(&shipped).unwrap() {
            std::fs::write(home.join(pack).join(file), text).unwrap();
        }
    }
    home
}

/// The text the program puts in place when it switches the living rules on, and which every permanent rule is in.
fn switch_on(home: &Path) {
    let living = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/living_rules/defaults");
    for file in ["soul.md", "directives/ABSOLUTE_RULES.md", CEO, "directives/CSO_DIRECTIVE.md", MASTER, "directives/OVERSEER_DIRECTIVE.md",
                 "directives/REVIEWER_DIRECTIVE.md", WORKER] {
        std::fs::copy(living.join(file), home.join(".cys/pack").join(file)).unwrap();
    }
}

/// What R1 writes when a version is put in place.
fn approve(home: &Path) {
    let pack = home.join(".cys/pack");
    let list = json!({"v": 1, "version": "7", "approved_at": 1, "files": sums(&active(&pack).unwrap())});
    std::fs::write(pack.join(APPROVED), list.to_string()).unwrap();
}

fn edit(home: &Path, file: &str, change: impl Fn(String) -> String) {
    let path = home.join(".cys/pack").join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    let new = change(text.clone());
    assert_ne!(text, new, "the test changed nothing in {file}");
    std::fs::write(path, new).unwrap();
}

/// A shipped tool on the scratch home, with the built `cys` in front and no daemon.
fn tool(home: &Path, pack: &str, script: &str, args: &[&str]) -> std::process::Output {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/bin").join(script);
    let mut run = Command::new(if cfg!(windows) { "python" } else { "python3" });
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("CYS") || name.to_string_lossy().starts_with("JAVIS") {
            run.env_remove(name);
        }
    }
    let mut path = vec![home.join("front"), Path::new(env!("CARGO_BIN_EXE_cys")).parent().unwrap().to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(path).unwrap();
    let out = run
        .arg(script)
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("CYS_PACK_DIR", home.join(".cys").join(pack))
        .env("PATH", path)
        .env("CYS_SOCKET", home.join("no-daemon.sock"))
        .env("PYTHONUTF8", "1")
        .output()
        .expect("python starts");
    assert!(!home.join("no-daemon.sock").exists(), "the check started a daemon");
    out
}

/// The rows of the rule-file check: (id, status, words).
fn start(home: &Path, pack: &str) -> Vec<(String, String, String)> {
    let out = tool(home, pack, "javis_preflight.py", &["--only", "C03", "--json"]);
    let said: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("no report: {e}; {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    let word = |row: &Value, key: &str| row[key].as_str().unwrap().to_string();
    said["checks"].as_array().unwrap().iter().map(|r| (word(r, "id"), word(r, "status"), word(r, "detail"))).collect()
}

/// The one line of the comparison.
fn line(rows: &[(String, String, String)]) -> (&str, &str) {
    let mut found = rows.iter().filter(|r| r.0 == "C03.approved");
    let row = found.next().unwrap_or_else(|| panic!("the start compared nothing with the approved version: {rows:#?}"));
    assert!(found.next().is_none() && !row.2.contains('\n'), "not one line: {rows:#?}");
    (&row.1, &row.2)
}

fn nothing_failed(rows: &[(String, String, String)]) {
    assert!(rows.iter().all(|r| r.1 != "FAIL"), "the start reports a failure: {rows:#?}");
}

#[test]
fn a_changed_a_missing_and_an_unapproved_rule_file_are_named_and_the_start_goes_on() {
    let home = home("named");
    switch_on(&home);
    approve(&home);
    edit(&home, WORKER, |t| t + "One more line; every old passage is still there.\n");
    std::fs::rename(home.join(".cys/pack/directives/RADIO_CONTRACT.md"), home.join("moved.md")).unwrap();
    std::fs::write(home.join(".cys/pack/directives/EXTRA.md"), "Nobody approved this.\n").unwrap();
    for pack in ["pack", "pack-dept-x"] {
        let rows = start(&home, pack);
        let (status, words) = line(&rows);
        assert_eq!(status, "WARN", "{words}");
        for part in [WORKER, "directives/RADIO_CONTRACT.md", "directives/EXTRA.md", "(7)"] {
            assert!(words.contains(part), "{pack}: {part} is not in: {words}");
        }
        assert!(!words.contains("CSO_DIRECTIVE"), "a file that is as approved is named: {words}");
        nothing_failed(&rows);
    }
}

#[test]
fn an_approved_version_without_an_old_passage_is_not_called_damaged() {
    let home = home("renewed");
    switch_on(&home);
    edit(&home, WORKER, |_| "# The renewed rules\n\nNot one of the old passages.\n".into());
    // the user's own lines, in the head's sheet and in the soul file, are part of an approved version like any other
    for file in [MASTER, "soul.md"] {
        edit(&home, file, |t| t + "The user's own line.\n");
    }
    approve(&home);
    let rows = start(&home, "pack");
    nothing_failed(&rows);
    assert_eq!(line(&rows).0, "PASS", "{rows:#?}");
    // switched off: nothing is compared, so nothing is called changed
    std::fs::write(home.join(".cys/pack/.living-rules"), "off\n").unwrap();
    assert_eq!(line(&start(&home, "pack")).0, "SKIP");
}

#[test]
fn the_directive_of_the_ceo_put_together_by_the_program_counts_as_approved() {
    let home = home("ceo");
    switch_on(&home);
    approve(&home);
    let template = std::fs::read_to_string(home.join(".cys/pack").join(CEO)).unwrap();
    let head = template.split_once(CEO_SEPARATOR).expect("the shipped CEO template has the separator").0.to_string();
    edit(&home, MASTER, |t| format!("{head}{CEO_SEPARATOR}{t}"));
    let rows = start(&home, "pack");
    assert_eq!(line(&rows).0, "PASS", "the CEO form: {rows:#?}");
    edit(&home, MASTER, |t| t + "A line nobody approved.\n");
    let rows = start(&home, "pack");
    assert!(line(&rows).0 == "WARN" && line(&rows).1.contains(MASTER), "a change below the separator: {rows:#?}");
}

#[test]
fn what_was_not_compared_is_never_called_a_pass() {
    let home = home("not-compared");
    // no version put in place yet: the old passages are still asked, and the line says that nothing was compared
    let rows = start(&home, "pack");
    assert_eq!(line(&rows).0, "SKIP", "{rows:#?}");
    assert!(rows.iter().any(|r| r.0 == "C03.pin.worker"), "nothing at all was checked: {rows:#?}");
    for broken in ["", "{\"v\":1,\"version\":\"7\",\"files\":{}}", "{\"v\":2,\"version\":\"7\",\"files\":{\"soul.md\":\"00\"}}"] {
        std::fs::write(home.join(".cys/pack").join(APPROVED), broken).unwrap();
        let rows = start(&home, "pack");
        assert!(line(&rows).0 == "WARN" && line(&rows).1.contains("비교하지 않았다"), "{broken:?}: {rows:#?}");
        nothing_failed(&rows);
    }
}

/// The owner's two sentences as the new sheet has them, and the two old lines they take the place of.
const HIS: [&str; 2] = [
    "- 문서나 발표 자료라면: 구간은 절반으로, 슬라이드 하나에 생각 하나, 읽는 사람의 이해를 바꾸지 않는 단어는 전부 잘라.",
    "- 막히면 무엇 때문에 막혔는지 정확히 말하고, 나머지는 계속 진행해.",
];
const OLD: [&str; 2] = ["요약·압축 절대 금지", "충돌 시 상위 기준 절대 우선"];
const STAY: [&str; 3] = ["- a) **품질 절대우선**", "- b) **할루시네이션 방지**", "- c) **의도 합의**"];

/// (what the receiver gets, what the head is told) of one call of the ticket tool.
fn ask(home: &Path, pack: &str, args: &[&str]) -> (String, String) {
    let out = tool(home, pack, "javis_orchestra.py", args);
    let text = |b: &[u8]| String::from_utf8_lossy(b).replace('\r', "");
    assert!(out.status.success(), "{args:?}: {}{}", text(&out.stdout), text(&out.stderr));
    (text(&out.stdout), text(&out.stderr))
}

/// The tickets of both callers.
fn tickets(home: &Path, pack: &str) -> [(String, String); 2] {
    std::fs::create_dir_all(home.join(".cys/local/repairs")).unwrap(); // as on every installation: without it no ordinary ticket is given out
    let task = ["task-prompt", "--no-survival-gate", "--task", "T", "--scope", "S", "--success", "C"];
    let phases = ["phase-plan", "--task", "T", "--scope", "S", "--phases", "one"];
    [ask(home, pack, &task), ask(home, pack, &phases)]
}

fn review(home: &Path, pack: &str) -> String {
    ask(home, pack, &["review-prompt", "--task", "T", "--scope", "S"]).0
}

fn holds(text: &str, parts: &[&str], none_of: &[&str]) {
    for part in parts {
        assert_eq!(text.matches(part).count(), 1, "not there once: {part}\n{text}");
    }
    for part in none_of {
        assert!(!text.contains(part), "still there: {part}\n{text}");
    }
}

#[test]
fn with_the_new_sheets_a_ticket_holds_the_owners_two_sentences_and_not_the_two_old_lines() {
    let home = home("ticket-new");
    switch_on(&home);
    approve(&home);
    // the department keeps its old sheets, but its seats read the base's
    for pack in ["pack", "pack-dept-x"] {
        for (ticket, told) in tickets(&home, pack) {
            holds(&ticket, &[&STAY[..], &HIS[..]].concat(), &OLD);
            assert!(!told.contains("WORKER_DIRECTIVE"), "{pack}: the head is sent to repair a sheet that is right: {told}");
        }
    }
    // a line of the user's own does not bring the old rules back
    edit(&home, WORKER, |t| t + "The user's own line.\n");
    holds(&tickets(&home, "pack")[0].0, &HIS, &OLD);
    // a sentence that is not in the sheet is left out; the old line does not come back for it
    edit(&home, LAW, |t| t.replace("이해를 바꾸지 않는 단어는 전부 잘라", "이해를 돕는 말만 남겨"));
    for (ticket, _) in tickets(&home, "pack") {
        holds(&ticket, &[&STAY[..], &HIS[1..]].concat(), &[&OLD[..], &["전부 잘라", "돕는 말만"][..]].concat());
    }
}

#[test]
fn with_the_old_sheets_or_the_new_rules_switched_off_a_ticket_is_as_before() {
    let home = home("ticket-old");
    let sheet = std::fs::read_to_string(home.join(".cys/pack").join(WORKER)).unwrap();
    let own = "- d) **요약·압축 절대 금지**: 최종 결과물은 일반인도 이해하고 읽기 편하게 첨삭하되";
    assert!(sheet.contains(own), "the old sheet of this test has another line d");
    for approved in [false, true] {
        for (ticket, told) in tickets(&home, "pack") {
            holds(&ticket, &[&STAY[..], &OLD[1..], &[own][..]].concat(), &HIS); // its line a names line d once more
            assert!(!told.contains("추출 실패"), "approved {approved}: {told}");
        }
        approve(&home);
    }
    // the new sheets in place, but switched off: the built-in copy and its warning, as before
    switch_on(&home);
    std::fs::write(home.join(".cys/pack/.living-rules"), "off\n").unwrap();
    for (ticket, told) in tickets(&home, "pack") {
        holds(&ticket, &[&STAY[..], &OLD[..]].concat(), &HIS);
        assert!(told.contains("추출 실패"), "{told}");
    }
}

/// A `cys` in front that gives no word about the rules, as a busy one after its time is up; everything else goes to the built one. Each question is noted.
fn silent_about_the_rules(home: &Path) {
    let (front, cys) = (home.join("front"), env!("CARGO_BIN_EXE_cys"));
    std::fs::create_dir_all(&front).unwrap();
    #[cfg(windows)]
    std::fs::write(front.join("cys.bat"), format!("@if \"%1\"==\"rules\" (echo asked>>\"%~dp0asked\"& exit /b 1)\r\n@\"{cys}\" %*\r\n")).unwrap();
    #[cfg(unix)]
    {
        std::fs::write(front.join("cys"), format!("#!/bin/sh\n[ \"$1\" = rules ] && {{ echo asked >> \"${{0%/*}}/asked\"; exit 1; }}\nexec '{cys}' \"$@\"\n")).unwrap();
        std::fs::set_permissions(front.join("cys"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
}

#[test]
fn an_approved_version_and_a_silent_cys_never_bring_the_old_sentences_back() {
    let home = home("ticket-silent");
    let asked = || std::fs::read_to_string(home.join("front/asked")).map_or(0, |t| t.lines().count());
    // CONTROL: nothing was approved yet: the old sheet's own lines, after one question
    silent_about_the_rules(&home);
    holds(&tickets(&home, "pack")[0].0, &OLD[1..], &HIS);
    assert_eq!(asked(), 2, "one question for each of the two tickets");
    switch_on(&home);
    approve(&home);
    for pack in ["pack", "pack-dept-x"] {
        let before = asked();
        for (ticket, told) in tickets(&home, pack) {
            holds(&ticket, &[&STAY[..], &HIS[..]].concat(), &OLD);
            assert!(!told.contains("추출 실패"), "{pack}: a sheet that is right is blamed: {told}");
        }
        assert_eq!(asked() - before, 4, "{pack}: asked once more for each of the two tickets");
        holds(&review(&home, pack), &["REVIEWER_DIRECTIVE V2", "Stay on the target"], &["§2"]);
    }
    // his sentences are not to be found either: the ticket says so
    edit(&home, LAW, |t| t.replace("이해를 바꾸지 않는 단어", "이해를 돕는 말").replace("막히면 무엇 때문에", "막히면 왜"));
    for (ticket, _) in tickets(&home, "pack") {
        holds(&ticket, &[&STAY[..], &["not measured"][..]].concat(), &[&OLD[..], &HIS[..]].concat());
    }
}

#[test]
fn a_review_request_names_the_limits_of_the_sheet_that_is_in_force() {
    let home = home("review");
    let old = review(&home, "pack");
    holds(&old, &["Strict constraints (REVIEWER_DIRECTIVE §2 — no violation):"], &["Stay on the target"]);
    switch_on(&home);
    approve(&home);
    let limits = "  - **V2. Stay on the target.** Review only the named files and task. Do not edit the target, start servers or run state-changing commands.";
    for pack in ["pack", "pack-dept-x"] {
        holds(&review(&home, pack), &["Strict constraints (REVIEWER_DIRECTIVE V2 — no violation):", limits], &["§2", "선합의"]);
    }
    // a request without any limit is worse than one with the old ones
    edit(&home, "directives/REVIEWER_DIRECTIVE.md", |t| t.replace("Stay on the target", "Stay there"));
    holds(&review(&home, "pack"), &["§2", "선합의"], &["Stay"]);
}

#[test]
fn the_list_of_silent_failures_follows_the_same_sentence() {
    let home = home("catalog");
    let row = |home: &Path| {
        ask(home, "pack", &["silent-failure-catalog"]);
        let all = std::fs::read_to_string(home.join(".cys/pack/round/SILENT_FAILURE_CATALOG.md")).unwrap();
        all.lines().find(|l| l.contains("SF-SUMMARY-COMPRESSION")).expect("the row").to_string()
    };
    holds(&row(&home), &["길이 원문 수준"], &["전부 잘라"]);
    switch_on(&home);
    approve(&home);
    holds(&row(&home), &["읽는 사람의 이해를 바꾸지 않는 단어는 전부 잘라."], &["길이 원문 수준"]);
}
