//! 0156-OLDLINES. At the switch-over a line that an earlier release shipped in the same file is not the user's word; every line he wrote is.
//! And `cys rules status` says "on" only where the seats get the living rules. The old lines below are real ones, of 0.15.1.
use super::*;

const SOUL: &str = "soul.md";
const CSO: &str = "directives/CSO_DIRECTIVE.md";
const WORKER: &str = "directives/WORKER_DIRECTIVE.md";
const LEDGER: &str = "round/_archive/rules-activation.json";
const GOOD: &str = "round/_archive/rules-last-good.json";
const LIST: &str = "round/_archive/rules-older-lines.txt";

const CSO_HEADING: &str = "### 3-2. 자가치유 주기 잡 생존 점검 (탐지는 CSO 단독 책임 — 잡 자기감시의 순환 의존 차단 · 집행은 §1-1 · CSO 헌장 제8조·계약 §2-8)";
const CSO_A: &str = "**도구가 막지 않았다는 사실을 허가로 읽지 마라**(장치의 부재는 권한의 확대가 아니다).";
const CSO_B: &str = "교착이다. 이 조항이 그 출구이며, 출구는 **오너 채널**이지 네 자기인가가 아니다.";
const WORKER_A: &str = "- 시도는 장부 기준 **10회**까지, 매번 다른 방법으로 한다(방법을 `record` 에 남긴다). 그래도 남으면 시도한 것·남은 것·";
/// The one old row of a table of ours, and the row under a head of three columns.
const ROW: &str = "| `pane.idle` | 노드 장기 무출력 | read-screen으로 상태 확인 → hang이면 회생 조치(키 입력/재기동 건의) |";
const RULE: &str = "|---|---|---|";
/// What an old line of ours carries that stays above a line of his: in the file, in the start text and in the list.
const MARK: &str = " (예전 버전의 문장입니다. 지금 규칙과 다르면 지금 규칙을 따릅니다)";
const CEO_A: &str = "> 승격 시 `cys-dept`가 이 내용을 해당 데몬 pack_dir의 directives/MASTER_DIRECTIVE.md로 적용한다(role=master 유지).";

fn table() -> BTreeMap<&'static str, std::collections::BTreeSet<&'static str>> {
    let (mut all, mut file) = (BTreeMap::new(), "");
    for line in include_str!("older.txt").lines().filter(|l| !l.starts_with('#')) {
        match line.strip_prefix('@') {
            Some(name) => file = name,
            None => {
                all.entry(file).or_insert_with(std::collections::BTreeSet::new).insert(line);
            }
        }
    }
    all
}
fn entry(line: &str) -> String {
    pack::content_hash_pub(line.trim_end())[..16].to_owned()
}

/// A pack with today's files and these lines at the end of theirs.
fn pack_with(case: &str, more: &[(&str, String)]) -> PathBuf {
    let root = pack_at(case);
    for (file, text) in more {
        let body = read(&root, file).unwrap() + text;
        fs::write(root.join(file), body).unwrap();
    }
    root
}
fn lines(all: &[&str]) -> String {
    all.iter().map(|l| format!("{l}\n")).collect()
}
/// What stands beyond the shipped living text.
fn his(root: &Path, file: &str) -> String {
    let text = active(root).unwrap().remove(file).unwrap();
    text.strip_prefix(activation::shipped()[file].as_str()).expect("the living text does not stand first").to_owned()
}
fn listed(root: &Path) -> Vec<String> {
    let text = read(root, LIST).unwrap_or_default();
    text.lines().filter(|l| l.contains('\t')).map(str::to_owned).collect()
}
/// The first line of the status: the state, and behind the bracket (its words stay as they were) the lane it speaks of.
fn answer(root: &Path) -> (String, String) {
    let said = activation::status(root);
    let (state, rest) = said.lines().next().unwrap().split_once(" (machine ").unwrap_or_else(|| panic!("{said}"));
    (state.to_owned(), rest.split_once("), ").map_or("", |(_, lane)| lane).to_owned())
}
fn is(state: &str, lane: &str) -> (String, String) {
    (state.to_owned(), lane.to_owned())
}
/// The road of his own word: the file as it stands is approved.
fn approve(root: &Path, file: &str) {
    let origin = own::Origin { token_sha256: "t".into(), prompt_digest: "p".into(), seat: 1, at: 1, by: "test".into() };
    let text_sha256 = pack::content_hash_pub(&read(root, file).unwrap());
    own::take_in(root, &[own::Word { file: file.into(), text_sha256, origin }], &|| Ok(())).unwrap();
}

#[test]
fn oldlines_the_lines_of_these_tests_were_shipped() {
    let all = table();
    for (file, line) in [(CSO, CSO_HEADING), (CSO, CSO_A), (CSO, CSO_B), (CSO, ROW), (WORKER, WORKER_A), (CEO, CEO_A)] {
        assert!(all[file].contains(entry(line).as_str()), "{file}: {line}");
        assert!(!release::original()[file].lines().any(|l| l == line), "stands in today's text: {line}");
    }
}

/// The guard for every next release: a line that this build ships and the table does not know would come back as the user's word.
#[test]
fn oldlines_every_line_this_build_ships_is_in_the_table() {
    let (all, mut missing) = (table(), Vec::new());
    for (file, text) in release::original() {
        let known = all.get(file.as_str());
        let new: std::collections::BTreeSet<String> =
            text.lines().filter(|l| !l.trim().is_empty()).map(entry).filter(|e| !known.is_some_and(|k| k.contains(e.as_str()))).collect();
        if !new.is_empty() {
            missing.push(format!("@{file}\n{}", new.into_iter().collect::<Vec<_>>().join("\n")));
        }
    }
    assert!(missing.is_empty(), "add these entries at the end of src/living_rules/older.txt:\n{}", missing.join("\n"));
}

/// The past does not change: an entry or a whole release taken out of the table is seen here. Entries are only added.
#[test]
fn oldlines_no_entry_leaves_the_table() {
    let now = pack::content_hash_pub(&include_str!("older.txt").replace('\r', ""));
    assert_eq!(now, include_str!("older.sha256").trim(), "after adding entries write the left value into src/living_rules/older.sha256");
}

#[test]
fn oldlines_a_pack_nobody_edited_brings_none_of_our_lines() {
    let root = pack_with(
        "older-none",
        &[(CSO, lines(&["", CSO_HEADING, CSO_A, "", CSO_B, CSO_B, ""])), (WORKER, lines(&[WORKER_A]))],
    );
    let old = active(&root).unwrap();
    first_start(&root);
    let (files, _, list) = current(&root).expect("not switched over");
    assert!(files == activation::shipped(), "old lines of ours stand below the living rules: {:?}", his(&root, CSO));
    assert!(list.personal.is_empty());
    assert_eq!(restore_source(&root, &list.previous.unwrap()).unwrap(), old);
    let said = listed(&root);
    assert_eq!(said.len(), 5, "{said:?}");
    let at = old[CSO].lines().position(|l| l == CSO_A).unwrap() + 1;
    assert!(said.contains(&format!("{CSO}:{at}\t{CSO_A}")), "{said:?}");
    // none vanishes unseen: the status names every one, with its place
    let status = activation::status(&root);
    assert!(status.starts_with("Living rules on ") && said.iter().all(|row| status.contains(row.as_str())), "{status}");
}

#[test]
fn oldlines_every_line_he_wrote_stays_whole_and_in_order() {
    let near = CSO_A.replace("허가", "허락");
    let cso = ["", CSO_A, "- 일요일에는 하지 않는다", "", near.as_str(), "가운데 줄도 그의 것이다", "", "| 요일 | 하는 일 | 누가 |", RULE, "| 월 | 보고서 | 나 |", CSO_B];
    // the same sentence was shipped in another file only: here it is his
    let root = pack_with("older-his", &[(CSO, lines(&cso)), (SOUL, lines(&[CSO_B]))]);
    first_start(&root);
    let words: Vec<String> = his(&root, CSO).lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
    let marked = format!("{CSO_A}{MARK}");
    assert_eq!(words, [marked.as_str(), cso[2], cso[4], cso[5], cso[7], cso[8], cso[9]]);
    assert_eq!(his(&root, SOUL), lines(&[CSO_B]));
    for role in ["master", "worker", "cso"] {
        assert!(deliver::start_text(&for_delivery(&root).unwrap(), role, "base").unwrap().contains(CSO_B), "{role}");
    }
}

/// CEO A7742 and A7771: of our old lines the one directly above his line stays, so that half a sentence keeps its other half, and in a table
/// the head and the row under it. It says what it is wherever it is read, and it is none of his words.
#[test]
fn oldlines_the_line_above_his_stays_and_says_what_it_is() {
    let cso = ["", CSO_B, CSO_HEADING, "- 일요일에는 하지 않는다", CSO_A, "", ROW, RULE, ROW, "| `mine` | 그의 줄 | 그의 일 |", CSO_B, "", "| 홀로 |", CSO_A];
    let root = pack_with("older-above", &[(CSO, lines(&cso))]);
    first_start(&root);
    let heading = format!("{CSO_HEADING}{MARK}");
    let row = format!("{ROW}{MARK}");
    let words: Vec<String> = his(&root, CSO).lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
    assert_eq!(words, [heading.as_str(), cso[3], row.as_str(), RULE, cso[9], cso[12]]);
    let start = deliver::start_text(&for_delivery(&root).unwrap(), "cso", "base").unwrap();
    for line in [&heading, &row] {
        assert!(start.lines().any(|l| l == line.as_str()), "the start text does not say what this line is: {line}");
    }
    assert!(!start.lines().any(|l| l == CSO_HEADING || l == ROW), "an old line of ours stands there like a rule");
    // the list and the status name each of them, beside the five that left
    let said = listed(&root);
    assert_eq!(said.iter().filter(|l| l.ends_with(MARK)).count(), 2, "{said:?}");
    assert_eq!(said.len(), 7, "{said:?}");
    let status = activation::status(&root);
    assert!(said.iter().all(|line| status.contains(line.as_str())), "{status}");
    let (_, _, list) = current(&root).unwrap();
    let his: Vec<&str> = list.personal.values().map(|p| p.digest.as_str()).collect();
    assert_eq!(his.len(), 3, "an old line of ours is listed as his word");
    assert!(his.contains(&pack::content_hash_pub(cso[3]).as_str()) && his.contains(&pack::content_hash_pub(cso[9]).as_str()));
}

/// Fences are lines that we shipped too. Round a line of his both stay, as he wrote them; of an old block of ours beside a line of his none
/// is left standing alone, or all that follows would stand in an open block.
#[test]
fn oldlines_a_code_block_of_his_keeps_both_fences() {
    let reviewer = "directives/REVIEWER_DIRECTIVE.md";
    assert!(table()[reviewer].contains(entry("```").as_str()) && table()[reviewer].contains(entry("```sh").as_str()), "premise");
    let block = ["Before every verdict:", "```sh", "make my-check", "```", "and read the answer."];
    let root = pack_with("older-fence", &[(reviewer, lines(&block))]);
    first_start(&root);
    assert_eq!(his(&root, reviewer), lines(&block));
    assert!(listed(&root).is_empty(), "{:?}", listed(&root));
    let root = pack_with("older-fence-ours", &[(reviewer, lines(&["his line above", "```sh", "```", "his line below"]))]);
    first_start(&root);
    assert_eq!(his(&root, reviewer), lines(&["his line above", "his line below"]));
    assert_eq!(listed(&root).len(), 2, "{:?}", listed(&root));
}

/// Nobody can know at the switch-over who typed a line that equals an old one of ours. Later his own word counts, and the table is not asked.
#[test]
fn oldlines_a_line_he_approves_afterwards_is_his_through_off_and_on() {
    let root = pack_with("older-later", &[(CSO, lines(&["his first line", CSO_A, CSO_B]))]);
    first_start(&root);
    assert_eq!(his(&root, CSO), lines(&["his first line"]));
    // the one way back stands in the status, with the line itself; these are its two steps
    let status = activation::status(&root);
    assert!(status.contains(CSO_A) && status.contains("승인"), "{status}");
    let body = read(&root, CSO).unwrap() + &lines(&[CSO_A]);
    fs::write(root.join(CSO), body).unwrap();
    approve(&root, CSO);
    assert_eq!(personal_lines(&for_delivery(&root).unwrap())[CSO], lines(&["his first line", CSO_A]));
    activation::set(&root, false, false).unwrap();
    let body = read(&root, CSO).unwrap() + &lines(&["typed while it was off"]);
    fs::write(root.join(CSO), body).unwrap();
    activation::set(&root, false, true).unwrap();
    let there = his(&root, CSO);
    assert!(there.contains(CSO_A) && there.contains("his first line") && there.contains("typed while it was off"), "{there}");
    assert!(!there.contains(CSO_B), "{there}");
    assert_eq!(listed(&root).len(), 2, "the list of the switch-over changed");
}

#[test]
fn oldlines_line_ends_of_windows_and_blanks_at_the_end_make_no_difference() {
    let root = pack_at("older-windows");
    let body = (read(&root, CSO).unwrap() + &lines(&[CSO_A, CSO_B, "his line"])).replace('\n', "\r\n") + CSO_B + "  ";
    fs::write(root.join(CSO), &body).unwrap();
    let old = active(&root).unwrap();
    first_start(&root);
    assert_eq!(his(&root, CSO), format!("{CSO_B}{MARK}\r\nhis line\r\n"));
    assert_eq!(listed(&root).len(), 3);
    activation::set(&root, false, false).unwrap();
    assert!(active(&root).unwrap() == old, "off does not bring his bytes back");
}

/// The update renews the CEO's template and leaves the head's sheet as the first department made it.
fn old_head(case: &str, in_the_head: &str, in_the_body: &str) -> (PathBuf, Files) {
    let root = pack_at(case);
    let (head, body) = {
        let whole = read(&root, CEO).unwrap();
        let (h, b) = whole.split_once(pack::CEO_SEPARATOR).unwrap();
        (h.to_owned(), b.to_owned())
    };
    fs::write(root.join(format!("{MASTER}.pre-ceo")), &body).unwrap();
    fs::write(root.join(MASTER), format!("{head}\n{CEO_A}{in_the_head}{}{in_the_body}{body}", pack::CEO_SEPARATOR)).unwrap();
    let old = active(&root).unwrap();
    (root, old)
}

#[test]
fn oldlines_a_head_from_an_earlier_release_switches_over() {
    let (root, old) = old_head("older-head", "", "");
    first_start(&root);
    let (files, _, list) = current(&root).expect("the switch-over is refused");
    assert_eq!(files[MASTER], release::defaults()[CEO]);
    assert!(list.personal.is_empty());
    assert_eq!(listed(&root), [format!("{MASTER}:{}\t{CEO_A}", old[MASTER].lines().position(|l| l == CEO_A).unwrap() + 1)]);
    activation::set(&root, false, false).unwrap();
    assert!(active(&root).unwrap() == old, "off does not bring the old sheet back byte for byte");
    activation::set(&root, false, true).unwrap();
    assert_eq!(for_delivery(&root).unwrap()[MASTER], release::defaults()[CEO]);
}

#[test]
fn oldlines_his_lines_in_both_parts_of_an_old_head_stay() {
    let (root, old) = old_head("older-head-his", "\nhis line in the CEO's part", "his line right behind the separator\n");
    first_start(&root);
    let (files, _, list) = current(&root).expect("the switch-over is refused");
    assert_eq!(files[MASTER], format!("{}{CEO_A}{MARK}\nhis line in the CEO's part\nhis line right behind the separator\n", release::defaults()[CEO]));
    assert_eq!(list.personal.len(), 2);
    activation::set(&root, false, false).unwrap();
    assert!(active(&root).unwrap() == old);
    activation::set(&root, false, true).unwrap();
    assert_eq!(for_delivery(&root).unwrap()[MASTER], files[MASTER]);
}

/// A stop after some files are written and before the receipt. The next start goes on from the set before it: the same lines, the same list.
#[test]
fn oldlines_a_switch_over_that_a_stop_cut_off_ends_the_same() {
    let make = |case: &str| pack_with(case, &[(CSO, lines(&[CSO_A, "his line"])), (SOUL, lines(&["his other line"]))]);
    let whole = make("older-whole");
    first_start(&whole);
    let want = (active(&whole).unwrap(), listed(&whole), current(&whole).unwrap().2.personal);
    // cut off before the first file, after some of them, after the last one
    for (case, done) in [("older-cut-none", 0), ("older-cut-some", 5), ("older-cut-all", usize::MAX)] {
        let root = make(case);
        let old = active(&root).unwrap();
        first_start(&root);
        for name in [APPROVED, GOOD, LEDGER] {
            fs::remove_file(root.join(name)).unwrap();
        }
        for (file, text) in old.iter().skip(done) {
            fs::write(root.join(file), text).unwrap();
        }
        first_start(&root);
        let (files, _, list) = current(&root).expect("the second try is refused");
        assert!(files == want.0, "{case}: {:?}", files.iter().filter(|(f, t)| want.0.get(*f) != Some(*t)).map(|(f, t)| (f, t.len())).collect::<Vec<_>>());
        assert_eq!(listed(&root), want.1, "{case}");
        assert!(list.personal == want.2, "{case}");
        assert_eq!(restore_source(&root, &list.previous.unwrap()).unwrap(), old, "{case}: his files from before are not kept");
    }
}

/// S3 of the reflection: the disk is full in the middle of the switch-over, so the way back fails too, and the next start finds it still full.
/// Two sets at once may not stay: a start with room again finishes it. Here the folder refuses the writes, the ledger beside it does not.
#[cfg(unix)]
#[test]
fn reflect_s3_a_half_done_switch_over_is_finished_when_there_is_room_again() {
    use std::os::unix::fs::PermissionsExt;
    let root = pack_with("reflect-s3", &[(CSO, lines(&["his line"]))]);
    let old = active(&root).unwrap();
    first_start(&root);
    let want = active(&root).unwrap();
    for name in [APPROVED, GOOD, LEDGER] {
        fs::remove_file(root.join(name)).unwrap();
    }
    for (file, text) in old.iter().skip(4) {
        fs::write(root.join(file), text).unwrap();
    }
    let half = active(&root).unwrap();
    let writable = |yes: bool| fs::set_permissions(root.join("directives"), fs::Permissions::from_mode(if yes { 0o755 } else { 0o555 })).unwrap();
    writable(false);
    first_start(&root);
    first_start(&root);
    writable(true);
    assert!(active(&root).unwrap() == half && half != old && half != want, "premise: two starts failed, and the files are of two sets");
    let said = activation::status(&root);
    first_start(&root);
    assert!(active(&root).unwrap() == want && current(&root).is_ok(), "the pack stays half new, half old for ever: {}", activation::status(&root));
    assert!(said.contains("다음 시작 때 한 번 더 바꿉니다"), "{said}");
}

#[test]
fn oldlines_status_says_on_only_where_the_seats_get_the_living_rules() {
    // switched on, and the daemon has not started since
    let root = pack_at("older-status");
    let said = activation::status(&root);
    assert!(!said.contains("Living rules on") && said.contains("↻ 재시작") && said.contains("모든 부서"), "{said}");
    first_start(&root);
    // and it says which lane it speaks of: in an ordinary terminal that is the head office
    assert_eq!(answer(&root), is("Living rules on", "본부"));
    // a department that reads the base's set has none of its own, and that is right
    let dept = root.with_file_name("pack-dept-status");
    fs::create_dir_all(&dept).unwrap();
    assert_eq!(answer(&dept), is("Living rules on", "부서 status"));
    // its own word says off, and still it has nothing else to read than the base's new rules: a plain "off" would be untrue
    fs::write(dept.join(".living-rules"), "off\n").unwrap();
    assert_eq!(answer(&dept), is("Living rules on", "부서 status"));
    let said = activation::status(&dept);
    assert!(said.contains("본부에서 `cys rules off`"), "{said}");
    assert!(delivers(&dept) && for_delivery(&dept).unwrap()[SOUL] == activation::shipped()[SOUL], "premise: its seats get the base's living rules");
    fs::remove_file(dept.join(".living-rules")).unwrap();
    // only the base's word is written off and its files keep the new text: the department's seats still get it, and its status says so
    fs::write(root.join(".living-rules"), "off\n").unwrap();
    assert_eq!(answer(&dept), is("Living rules off", "부서 status"));
    let said = activation::status(&dept);
    assert!(said.contains("본부의 새 규칙으로 시작합니다") && said.contains("본부에서 `cys rules off`"), "{said}");
    assert!(for_delivery(&dept).unwrap()[SOUL] == activation::shipped()[SOUL], "premise: its seats get the text that stands there");
    fs::remove_file(root.join(".living-rules")).unwrap();
    // the base goes off: the department, which has nothing else to read, gets the old start again
    activation::set(&root, false, false).unwrap();
    assert!(activation::status(&root).starts_with("Living rules off"));
    let said = activation::status(&dept);
    assert!(!said.contains("Living rules on") && said.contains("본부의 새 규칙이 꺼져 있습니다"), "{said}");
    // a department with its own rules: the button in its own row, which starts no other lane again
    let own = pack_at("older-status-own");
    fs::write(own.join(".living-rules"), "off").unwrap();
    let dept = own.with_file_name("pack-dept-own");
    fs::rename(pack_at("older-status-own-dept"), &dept).unwrap();
    let said = activation::status(&dept);
    assert_eq!(answer(&dept), is("Living rules not in force yet", "부서 own"));
    assert!(said.contains("「다시 시작」") && !said.contains("↻ 재시작"), "{said}");
    // a base that is on and has not started since: the same reason as there
    let early = pack_at("older-status-early");
    let dept = early.with_file_name("pack-dept-early");
    fs::create_dir_all(&dept).unwrap();
    let said = activation::status(&dept);
    assert!(!said.contains("Living rules on") && said.contains("↻ 재시작"), "{said}");
}

/// A word written by hand, or a way back that stuck: "off" alone would be half the truth, the seats start on the rewritten files.
#[test]
fn oldlines_status_off_says_when_the_new_text_still_stands_in_the_files() {
    let root = pack_at("older-status-left");
    first_start(&root);
    fs::write(root.join(".living-rules"), "off\n").unwrap();
    let said = activation::status(&root);
    assert_eq!(answer(&root), is("Living rules off", "본부"));
    assert!(said.contains("`cys rules off`"), "{said}");
    // the first rule files stand there again: nothing more to say
    for (file, text) in release::original() {
        fs::write(root.join(file), text).unwrap();
    }
    let said = activation::status(&root);
    assert_eq!(answer(&root), is("Living rules off", "본부"));
    assert_eq!(said.lines().count(), 1, "{said}");
    // `off` is done and somebody puts the new text there by hand: the command has nothing to bring back, so it is not named
    let root = pack_at("older-status-done");
    first_start(&root);
    let new = active(&root).unwrap();
    activation::set(&root, false, false).unwrap();
    for (file, text) in &new {
        fs::write(root.join(file), text).unwrap();
    }
    assert_eq!(activation::status(&root).lines().count(), 1, "{}", activation::status(&root));
}

#[test]
fn oldlines_status_names_why_the_switch_over_failed() {
    let root = pack_at("older-status-head");
    // two separators: nobody can say where the head's own part begins
    let twice = format!("head{}{}", pack::CEO_SEPARATOR, read(&root, CEO).unwrap());
    fs::write(root.join(MASTER), &twice).unwrap();
    first_start(&root);
    let once = activation::status(&root);
    assert!(!once.contains("Living rules on") && once.contains("Unrecognized master composition"), "{once}");
    first_start(&root);
    let stopped = activation::status(&root);
    assert!(!stopped.contains("Living rules on") && stopped != once, "{stopped}");
    assert!(stopped.contains("Unrecognized master composition"), "{stopped}");
    // a rule file changed: the next start tries again, and that is what is said
    fs::write(root.join(MASTER), read(&root, CEO).unwrap()).unwrap();
    assert!(!activation::status(&root).contains("Unrecognized"), "{}", activation::status(&root));
}

/// Whole packs as they stand on a disk go over, back, on again and off. RULE_TEST_OLD_PACKS = their folders, parted as in PATH (published
/// releases, private copies); without it one made here.
#[test]
fn oldlines_whole_packs_go_over_and_back() {
    let made = || vec![pack_with("older-made", &[(CSO, lines(&["", CSO_A, "", CSO_HEADING, "his line"])), (WORKER, lines(&[WORKER_A]))])];
    let packs = std::env::var_os("RULE_TEST_OLD_PACKS").map_or_else(made, |all| std::env::split_paths(&all).collect());
    let all = table();
    let old_head = ["directives/CEO_TEMPLATE.md", "directives/CEO_OVERLAY.md"];
    for (n, source) in packs.iter().enumerate() {
        let name = source.display();
        let root = pack_at(&format!("older-pack-{n}"));
        for (file, text) in read_files(source, source).unwrap() {
            fs::write(root.join(file), text).unwrap();
        }
        let old = active(&root).unwrap();
        let head = old[MASTER].contains(pack::CEO_SEPARATOR);
        first_start(&root);
        let (files, _, list) = current(&root).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (mut before, mut now) = (release::original(), activation::shipped());
        if head {
            release::compose(&mut before).unwrap();
            release::compose(&mut now).unwrap();
        }
        let ours = |file: &str, line: &str| {
            let of = |f: &str| all.get(f).is_some_and(|k| k.contains(entry(line).as_str()));
            of(file) || file == MASTER && old_head.iter().any(|f| of(f))
        };
        let (mut stray, mut lost, mut his, mut marked) = (vec![], vec![], 0, 0);
        for (file, text) in &old {
            let more = lines_beyond(now.get(file).map_or("", String::as_str), &files[file]);
            stray.extend(more.lines().filter(|l| l.chars().any(char::is_alphanumeric) && ours(file, l)).map(str::to_owned));
            marked += more.lines().filter(|l| l.ends_with(MARK)).count();
            for line in lines_beyond(before.get(file).map_or("", String::as_str), text).lines().filter(|l| !l.trim().is_empty() && !ours(file, l)) {
                his += 1;
                if !more.lines().any(|l| l == line) {
                    lost.push(line.to_owned());
                }
            }
        }
        println!("{name}: his {his}, listed as his {}, old lines of ours left out {}, kept with the mark {marked}", list.personal.len(), listed(&root).len() - marked);
        assert!(stray.is_empty(), "{name}: {} old lines of ours stand as his, the first: {}", stray.len(), stray[0]);
        assert!(lost.is_empty(), "{name}: {} lines of his are gone, the first: {}", lost.len(), lost[0]);
        undo(&root).unwrap();
        assert!(active(&root).unwrap() == old, "{name}: undo does not bring the old bytes back");
        activation::set(&root, false, true).unwrap();
        assert!(for_delivery(&root).unwrap() == files, "{name}: another set after it was switched on again");
        activation::set(&root, false, false).unwrap();
        assert!(active(&root).unwrap() == old, "{name}: off does not bring the old bytes back");
    }
}
