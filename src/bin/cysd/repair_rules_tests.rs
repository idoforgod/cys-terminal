//! A7372-1, R7 (rows 70 and 77): the pack's OWN approved set, by the owner token that exists.
//! RED TESTS, NOT RUN: written on 500dffde2 without a build and without the product code. Design:
//! round/_evidence/A7372/DESIGN-R7.md. Everything goes through `handle_with` and the library's public roads, so the file needs no
//! name that is not there yet: `repair.rules_approve` is asked for by its word. Every refusal test ends with the good way, so an
//! unknown verb cannot pass for a refusal.

use super::*;
use cys::living_rules::{activation, for_delivery, is_rule, permanent, renewal, undo, Files, APPROVED};
use cys::pack::{CEO_SEPARATOR, MASTER_DIRECTIVE_REL as MASTER_DOC, PACK_ALL};
use cys::rules_approved;
use std::collections::BTreeMap;

const SOUL: &str = "soul.md";
const WORKER_DOC: &str = "directives/WORKER_DIRECTIVE.md";
const CEO_DOC: &str = "directives/CEO_TEMPLATE.md";
const CORE_DOC: &str = "directives/ABSOLUTE_RULES.md";
/// a rule file that the user has added himself
const OWN_DOC: &str = "directives/MY_HOUSE-RULES.md";
const HIS: &str = "The owner's own line: reports are one page.";

// ───────────────────────────── the rig ─────────────────────────────

fn stock(pack: &Path) {
    std::fs::create_dir_all(pack.join("directives")).unwrap();
    for (rel, text) in PACK_ALL.iter().filter(|(p, _)| is_rule(p)) {
        std::fs::write(pack.join(rel), text).unwrap();
    }
    std::fs::write(pack.join(".pack-version"), "0.15.6").unwrap();
    std::fs::write(pack.join(".living-rules"), "on\n").unwrap();
}

/// A base pack whose living rules are on, as its first start leaves it.
fn living(tag: &str) -> Rig {
    cys::living_rules::off_gate::ask_with(|| Ok(())); // whoever runs these tests stands for him
    let r = rig(tag);
    stock(&r.pack);
    activation::after_install(&r.pack, "0.15.6");
    assert_eq!(state(&r.pack), "approved", "premise: the first start switches the rules on");
    r
}

/// A pack that never had an approved set, with our rules in its files and the switch off.
fn never_approved(tag: &str) -> Rig {
    let model = living(&format!("{tag}-model"));
    let r = rig(tag);
    stock(&r.pack);
    for (rel, text) in for_delivery(&model.pack).unwrap().iter().filter(|(p, _)| is_rule(p)) {
        std::fs::write(r.pack.join(rel), text).unwrap();
    }
    std::fs::write(r.pack.join(".living-rules"), "off\n").unwrap();
    r
}

/// A department beside that base, both switches on, as its first start leaves it: it reads the base's rules. That start keeps the answer
/// whose rules it reads (0156-DEPTLINE); before it, a line in its files is one from before the update and gives it a set of its own.
fn department(base: &Rig, name: &str) -> Rig {
    let mut d = rig(name);
    d.pack = base.pack.with_file_name(format!("pack-dept-{name}"));
    stock(&d.pack);
    d.lane = LaneKey(format!("dept-{name}"));
    activation::after_install(&d.pack, "0.15.6");
    d
}

fn read(pack: &Path, rel: &str) -> String {
    std::fs::read_to_string(pack.join(rel)).unwrap()
}

fn state(pack: &Path) -> &'static str {
    rules_approved::check(pack).state
}

/// The user opens the file in his editor and adds a line.
fn by_hand(pack: &Path, rel: &str, line: &str) {
    let mut text = read(pack, rel);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    std::fs::write(pack.join(rel), format!("{text}{line}\n")).unwrap();
}

fn seats_get(pack: &Path, rel: &str, line: &str) -> bool {
    for_delivery(pack).unwrap()[rel].lines().any(|l| l == line)
}

/// Every file of the pack, byte for byte. Left out: the empty lock file and the ledger row a delivery from the archive writes.
fn bytes(pack: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if !["/.rules-write.lock", "/rules-activation.json"].iter().any(|n| p.to_string_lossy().replace('\\', "/").ends_with(n)) {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(pack, &mut out);
    out
}

fn rule_files(pack: &Path) -> Files {
    PACK_ALL.iter().filter(|(p, _)| is_rule(p)).map(|(p, _)| (p.to_string(), read(pack, p))).collect()
}

/// The owner types one message that names the files; the master gets one token for each of them.
fn say(r: &Rig, rels: &[&str], t: f64) -> Vec<String> {
    r.typed(MASTER, &format!("{} 승인", rels.join(", ")), t);
    let token = |rel: &&str| {
        let v = r.call(t + 1.0, &master(), "owner_token", json!({"path": rel})).unwrap();
        v["token"].as_str().unwrap().to_string()
    };
    rels.iter().map(token).collect()
}

fn approve(r: &Rig, who: &Caller, tokens: &[String], at: f64) -> Result<Value, VerbError> {
    r.call(at, who, "rules_approve", json!({"owner_tokens": tokens}))
}

/// Refused with this word in the sentence, and not one byte of the pack moved.
fn refused(r: &Rig, tokens: &[String], at: f64, word: &str) -> String {
    let before = bytes(&r.pack);
    let e = approve(r, &master(), tokens, at).expect_err("it was approved");
    assert!(e.message.contains(word), "the sentence does not say {word:?}: {}", e.message);
    assert_eq!(bytes(&r.pack), before, "a refusal wrote into the pack");
    e.message
}

/// begin, edit, record, reviewer's signature, commit: the repair road as it is today.
fn repair(r: &Rig, rel: &str, t: f64, edit: impl FnOnce()) -> (String, Result<Value, VerbError>) {
    let (w, token) = (seat(3, "worker"), token_for(r, rel, t));
    let b = r
        .call(t + 2.0, &w, "begin", json!({"trigger": "owner_order", "files": [rel], "owner_token": token}))
        .unwrap();
    let id = b["repair"].as_str().unwrap().to_string();
    edit();
    r.call(t + 3.0, &w, "record", json!({"repair": id, "note": "the owner's order"})).unwrap();
    r.call(
        t + 4.0,
        &seat(7, "reviewer-codex"),
        "attest_verify",
        json!({"repair": id, "verdict": "pass", "note": "it stands there"}),
    )
    .unwrap();
    let c = r.call(t + 5.0, &w, "commit", json!({"repair": id}));
    (id, c)
}

/// Takes the last letter off a permanent text that stands in the master file alone; returns the first words of that text.
fn break_a_permanent_line(pack: &Path) -> String {
    let (master, core) = (read(pack, MASTER_DOC), read(pack, CORE_DOC));
    let whole = permanent::required("base", "master")
        .unwrap()
        .into_iter()
        .map(|(_, s)| s)
        .find(|s| !s.is_empty() && master.contains(s.as_str()) && !core.contains(s.as_str()))
        .expect("premise: a permanent text that stands in the master file alone");
    let mut cut = whole.clone();
    cut.pop();
    std::fs::write(pack.join(MASTER_DOC), master.replace(&whole, &cut)).unwrap();
    whole.lines().next().unwrap().chars().take(20).collect()
}

// ───────────────────────────── F2: does the user's change reach his seats? ─────────────────────────────

/// F2, the first red: the owner ordered the line, the token was his, the repair says done. The next seat must get the line.
#[test]
fn r7_a_rule_the_owner_had_repaired_reaches_the_seats() {
    let r = living("r7-repair");
    let t = now0();
    let (_, done) = repair(&r, SOUL, t, || by_hand(&r.pack, SOUL, HIS));
    assert_eq!(done.unwrap()["state"], "probation");
    assert!(read(&r.pack, SOUL).contains(HIS), "premise: the line stands in the file");
    assert!(seats_get(&r.pack, SOUL, HIS), "the repair says done and no seat gets the line");
    assert_eq!(state(&r.pack), "approved");
}

/// The other half of it: once a commit publishes, taking the repair back must reach the seats as well.
#[test]
fn r7_taking_that_repair_back_reaches_the_seats_too() {
    let r = living("r7-revert");
    let (t, first) = (now0(), for_delivery(&r.pack).unwrap());
    let (id, done) = repair(&r, SOUL, t, || by_hand(&r.pack, SOUL, HIS));
    done.unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS), "the commit did not reach the seats");
    let back = r.call(t + 6.0, &seat(3, "worker"), "revert", json!({"repair": id})).unwrap();
    assert_eq!(back["reverted"], true, "{back}");
    assert_eq!(for_delivery(&r.pack).unwrap(), first, "the seats still get the text that was taken back");
    assert_eq!(state(&r.pack), "approved");
}

/// A change that nobody approved stood in the file before the repair began. The owner ordered the repair, not that change: the commit
/// carries neither in, says so with his sentence, and taking the repair back does not bring the change in either.
#[test]
fn r7_a_repair_does_not_carry_in_a_change_that_waited_before_it() {
    let r = living("r7-repair-beside");
    let (t, first, foreign) = (now0(), for_delivery(&r.pack).unwrap(), "A line that some seat put there.");
    by_hand(&r.pack, SOUL, foreign);
    let (id, done) = repair(&r, SOUL, t, || by_hand(&r.pack, SOUL, HIS));
    let done = done.unwrap();
    assert_eq!(for_delivery(&r.pack).unwrap(), first, "a line nobody approved came in with a repair");
    assert!(done["warnings"].to_string().contains("soul.md 승인"), "the reply does not say what is missing: {done}");
    tells_him(&r.pack, SOUL);
    r.call(t + 6.0, &seat(3, "worker"), "revert", json!({"repair": id})).unwrap();
    assert!(read(&r.pack, SOUL).contains(foreign) && !read(&r.pack, SOUL).contains(HIS), "premise: the repair was taken back");
    assert_eq!(for_delivery(&r.pack).unwrap(), first, "taking a repair back approved a line nobody approved");
    approve(&r, &master(), &say(&r, &[SOUL], t + 10.0), t + 12.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, foreign));
}

/// Row 77, "somebody says so": a change that waits is said once, not every ten minutes. Not while a repair has the file in hand, and a
/// change that was said before is not said again when another one goes.
#[test]
fn r7_a_change_that_waits_is_said_once() {
    let r = living("r7-notice");
    let (t, told) = (now0(), r.pack.with_file_name("told"));
    let look = |at: f64| r.with_ctx(at, &general, |ctx| rules_unsaid(ctx, &told));
    assert_eq!(look(t), None, "nothing waits");
    by_hand(&r.pack, SOUL, HIS);
    let line = look(t + 1.0).expect("nobody says that a change waits");
    assert!(line.starts_with("[규칙] ") && line.contains("soul.md 승인"), "{line}");
    assert!(line.contains("`cys repair owner-token --path soul.md`") && line.contains("`cys rules approve --owner-token "), "{line}");
    assert_eq!(look(t + 601.0), None, "the same change was said twice");
    let one = read(&r.pack, SOUL);
    by_hand(&r.pack, SOUL, "A second line.");
    assert!(look(t + 1201.0).is_some(), "another change was not said");
    std::fs::write(r.pack.join(SOUL), one).unwrap();
    assert_eq!(look(t + 1801.0), None, "a change that was said before came again");
    let token = token_for(&r, WORKER_DOC, t + 1900.0);
    r.call(t + 1902.0, &seat(3, "worker"), "begin", json!({"trigger": "owner_order", "files": [WORKER_DOC], "owner_token": token})).unwrap();
    by_hand(&r.pack, WORKER_DOC, HIS);
    assert_eq!(look(t + 2401.0), None, "a repair at work was told as a change that waits");
    // the look of the daemon is the one that asks, and only when there is a master to tell
    let source = include_str!("renewal_look.rs");
    assert!(source.contains("crate::repair::rules_unsaid(ctx, &told)") && source.contains(".tell_master(line)"));
}

/// A repair that cuts a permanent line is stopped BEFORE it says done; the set in force does not move.
#[test]
fn r7_a_repair_that_cuts_a_permanent_line_is_not_committed() {
    let r = living("r7-repair-permanent");
    let (receipt, first) = (read(&r.pack, APPROVED), for_delivery(&r.pack).unwrap());
    let mut line = String::new();
    let (id, done) = repair(&r, MASTER_DOC, now0(), || line = break_a_permanent_line(&r.pack));
    let e = done.expect_err("a repair that cut a permanent line was committed");
    assert!(e.message.contains("영구 규칙") && e.message.contains(&line), "{}", e.message);
    assert_eq!(r.rec(&id).state, RepairState::InProgress);
    assert_eq!(read(&r.pack, APPROVED), receipt);
    assert_eq!(for_delivery(&r.pack).unwrap(), first);
}

/// The line for the user: which file, that his windows still work by the former text, the one sentence that puts it in force.
fn tells_him(pack: &Path, rel: &str) {
    let line = rules_approved::check(pack).line;
    for word in [rel, "바뀌기 전 내용", &format!("{rel} 승인")] {
        assert!(line.contains(word), "the line does not say {word:?}: {line}");
    }
    assert!(!line.contains("승인된 판") && !line.contains("start-"), "internal words in a line for the user: {line}");
}

/// F2 by hand: until he says the word his seats keep the approved text and still start, and every check tells him so in plain words.
/// The line goes when the state is settled: by his word, or by taking his change out again.
#[test]
fn r7_a_rule_changed_by_hand_is_said_with_the_words_that_bring_it_in() {
    let r = living("r7-hand");
    let first = read(&r.pack, SOUL);
    by_hand(&r.pack, SOUL, HIS);
    assert_eq!(for_delivery(&r.pack).unwrap()[SOUL], first, "premise: a text nobody approved is not given to a seat");
    tells_him(&r.pack, SOUL);
    activation::after_install(&r.pack, "0.15.6");
    tells_him(&r.pack, SOUL);
    std::fs::write(r.pack.join(SOUL), &first).unwrap();
    assert_eq!(state(&r.pack), "approved", "the line stays although nothing is changed any more");
    by_hand(&r.pack, SOUL, HIS);
    approve(&r, &master(), &say(&r, &[SOUL], now0()), now0() + 2.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
    assert_eq!(state(&r.pack), "approved");
}

/// Holds for both cuts of R7: a repair that says done has reached the seats, or the line tells him the one sentence that is missing.
#[test]
fn r7_a_committed_repair_is_in_force_or_says_what_is_missing() {
    let r = living("r7-repair-said");
    let t = now0();
    repair(&r, SOUL, t, || by_hand(&r.pack, SOUL, HIS)).1.unwrap();
    if !seats_get(&r.pack, SOUL, HIS) {
        tells_him(&r.pack, SOUL);
        approve(&r, &master(), &say(&r, &[SOUL], t + 10.0), t + 12.0).unwrap();
    }
    assert!(seats_get(&r.pack, SOUL, HIS));
}

// ───────────────────────────── the refusals: files and record byte-identical ─────────────────────────────

/// No seat's word is enough: no token, a made-up token, a machine's prompt, a worker who holds a real token.
#[test]
fn r7_a_seat_alone_cannot_approve() {
    let r = living("r7-alone");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    refused(&r, &[], t, "주인 지시 표");
    refused(&r, &["ot-aaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()], t, "발급된 적이 없습니다");
    r.prompt(MASTER, "soul.md 승인", "machine", t);
    assert!(r.call(t + 1.0, &master(), "owner_token", json!({"path": SOUL})).is_err());
    let real = say(&r, &[SOUL], t + 2.0);
    let before = bytes(&r.pack);
    assert!(approve(&r, &seat(3, "worker"), &real, t + 4.0).is_err(), "a worker approved");
    assert_eq!(bytes(&r.pack), before);
    assert!(!seats_get(&r.pack, SOUL, HIS));
    approve(&r, &master(), &real, t + 5.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// Naming a file is not approving it: his question about soul.md gives a token for a repair, as today, and none for the approval.
#[test]
fn r7_a_question_about_a_file_is_no_approval() {
    let r = living("r7-question");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    r.typed(MASTER, "soul.md 에서 무엇이 바뀌었어?", t);
    let v = r.call(t + 1.0, &master(), "owner_token", json!({"path": SOUL})).unwrap();
    refused(&r, &[v["token"].as_str().unwrap().to_string()], t + 2.0, "승인");
    approve(&r, &master(), &say(&r, &[SOUL], t + 3.0), t + 5.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// A token counts for the file he named. With two files changed only the named one goes in, and the other one is still named.
#[test]
fn r7_a_token_for_another_file_approves_nothing() {
    let r = living("r7-other-file");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    refused(&r, &say(&r, &[WORKER_DOC], t), t + 2.0, SOUL);
    by_hand(&r.pack, WORKER_DOC, "A line he did not speak about.");
    let v = approve(&r, &master(), &say(&r, &[SOUL], t + 3.0), t + 5.0).unwrap();
    assert_eq!((&v["files"], &v["waiting"]), (&json!([SOUL]), &json!([WORKER_DOC])), "the other changed file is not named: {v}");
    assert!(seats_get(&r.pack, SOUL, HIS));
    assert!(!seats_get(&r.pack, WORKER_DOC, "A line he did not speak about."));
    let said = rules_approved::check(&r.pack);
    assert_eq!(said.state, "differs");
    assert!(said.line.contains(WORKER_DOC) && !said.line.contains(SOUL), "{}", said.line);
}

/// A token older than a day, and one that was used.
#[test]
fn r7_an_old_token_approves_nothing() {
    let r = living("r7-old");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    let token = say(&r, &[SOUL], t);
    refused(&r, &token, t + 1.0 + 86_400.0, "유효 기간");
    approve(&r, &master(), &token, t + 2.0).unwrap();
    undo(&r.pack).unwrap();
    by_hand(&r.pack, SOUL, HIS);
    refused(&r, &token, t + 3.0, "이미");
    assert!(!seats_get(&r.pack, SOUL, HIS));
}

/// Ruling, point 7: message, then the file changes, then the token is fetched. The digest is taken when his message is recorded, so his
/// yes does not cover the later text. (With the code `Rig::typed` types the words and his Enter by the road of `after_keys`.)
#[test]
fn r7_a_change_between_his_message_and_the_token_is_refused() {
    let r = living("r7-before-token");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    r.typed(MASTER, "soul.md 승인", t);
    by_hand(&r.pack, SOUL, "A line some seat added before the token was fetched.");
    let late = r.call(t + 1.0, &master(), "owner_token", json!({"path": SOUL})).unwrap();
    refused(&r, &[late["token"].as_str().unwrap().to_string()], t + 2.0, "바뀌었습니다");
    approve(&r, &master(), &say(&r, &[SOUL], t + 3.0), t + 5.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// Ruling, point 8: he sees what he approves. The line and the refusal say how many lines are new and how many are gone against the
/// approved text, so a line that a seat put in beside his own shows.
#[test]
fn r7_the_line_and_the_refusal_count_the_new_and_the_gone_lines() {
    let r = living("r7-count");
    let t = now0();
    let line = || rules_approved::check(&r.pack).line;
    by_hand(&r.pack, SOUL, HIS);
    assert!(line().contains("soul.md: 1줄 추가, 0줄 빠짐"), "{}", line());
    let token = say(&r, &[SOUL], t);
    by_hand(&r.pack, SOUL, "A line some seat put in beside his own.");
    assert!(line().contains("soul.md: 2줄 추가, 0줄 빠짐"), "{}", line());
    refused(&r, &token, t + 2.0, "soul.md: 2줄 추가, 0줄 빠짐");
    let shorter = read(&r.pack, SOUL).split_once('\n').unwrap().1.to_string();
    std::fs::write(r.pack.join(SOUL), shorter).unwrap();
    assert!(line().contains("soul.md: 2줄 추가, 1줄 빠짐"), "{}", line());
    approve(&r, &master(), &say(&r, &[SOUL], t + 3.0), t + 5.0).unwrap();
    assert!(!line().contains("줄 추가"), "{}", line());
}

/// His word stands for the text that stood there when he said it, not for what a seat writes there after the token was fetched.
#[test]
fn r7_a_text_changed_after_the_owners_word_is_refused() {
    let r = living("r7-after-word");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    let token = say(&r, &[SOUL], t);
    by_hand(&r.pack, SOUL, "A line some seat added afterwards.");
    refused(&r, &token, t + 2.0, "바뀌었습니다");
    approve(&r, &master(), &say(&r, &[SOUL], t + 3.0), t + 5.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// One letter off in one permanent line: refused, nothing moves, and the token is not spent.
#[test]
fn r7_one_permanent_line_changed_is_refused_and_nothing_moves() {
    let r = living("r7-permanent");
    let (t, whole) = (now0(), read(&r.pack, MASTER_DOC));
    let line = break_a_permanent_line(&r.pack);
    let token = say(&r, &[MASTER_DOC], t);
    let record = || std::fs::read(oo::token_path_in(&r.root, &oo::token_sha256(&token[0]))).unwrap();
    let unspent = record();
    let said = refused(&r, &token, t + 2.0, "영구 규칙");
    assert!(said.contains(&line), "the refusal does not name the line: {said}");
    assert_eq!(record(), unspent, "a refusal spent the owner's word");
    std::fs::write(r.pack.join(MASTER_DOC), whole).unwrap();
    by_hand(&r.pack, MASTER_DOC, HIS);
    approve(&r, &master(), &say(&r, &[MASTER_DOC], t + 3.0), t + 5.0).unwrap();
    assert!(seats_get(&r.pack, MASTER_DOC, HIS));
}

// ───────────────────────────── the word is HIS, it is an approval, and it means one file (rulings G1 to G3) ─────────────────────────────

/// What the daemon remembers of the master's seat after these keys from the app and then this message record. Any process of the seat can
/// send such a record (`hook.machine_origin`). Both go in by the daemon's own two entries; `between` happens after the keys.
fn after_keys_and(r: &Rig, keys: &[&str], between: impl FnOnce(), record: &str) {
    let _one = crate::governance::PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _pack = crate::governance::ReapEnvGuard::set(&[(cys::pack::ENV_PACK_DIR, &r.pack.to_string_lossy())]);
    let daemon = crate::team_gate_tests::tmp_daemon("r7-keys", false);
    for chunk in keys {
        grant_note_app_typing(&daemon, MASTER, None, chunk);
    }
    between();
    record_prompt_origin(&daemon, MASTER, record, None, Some("human"));
    *r.prompts.lock().unwrap() = daemon.repair_prompt_origin.lock().unwrap().clone();
    let _ = std::fs::remove_dir_all(production_root(&daemon));
}

fn after_keys(r: &Rig, keys: &[&str], record: &str) {
    after_keys_and(r, keys, || (), record)
}

fn token(r: &Rig, rel: &str) -> Result<String, VerbError> {
    let v = r.call(now0() + 1.0, &master(), "owner_token", json!({"path": rel}))?;
    Ok(v["token"].as_str().unwrap().to_string())
}

/// G1, open today for the approval and for `repair begin` alike: he pressed ONE key, and a process of the master's seat sends the record
/// of a message he never typed. His words count with his own Enter behind them, and only then.
#[test]
fn r7_one_key_of_his_and_a_forged_message_give_no_token() {
    for forged in ["soul.md 승인", "고쳐라 soul.md"] {
        let r = living("r7-forged");
        by_hand(&r.pack, SOUL, "A line some seat wrote.");
        after_keys(&r, &["a"], forged);
        assert!(token(&r, SOUL).is_err(), "a token was given for a message he never typed: {forged}");
        after_keys(&r, &[forged], forged);
        assert!(token(&r, SOUL).is_err(), "a token was given before his Enter: {forged}");
        after_keys(&r, &[forged, "\r"], forged);
        token(&r, SOUL).expect("his own words and his own Enter");
    }
}

/// G1, not sure = no approval, whatever the record says. What the app sends while he types (a syllable corrected by the Korean input,
/// the window left and entered again, the mouse moved) takes nothing away from him.
#[test]
fn r7_only_a_line_he_typed_whole_and_entered_approves() {
    let r = living("r7-keys");
    by_hand(&r.pack, SOUL, HIS);
    let not_sure: [&[&str]; 5] = [
        &["soul.md 승인 하지 마", "\r"],
        &["soul.md 승인?", "\r"],
        &["soul.md", "\x1b[A", " 승인", "\r"],
        &["승인 ", "\x7f", "\x7f", "soul.md", "\r"],
        &["soul.md 승인", "\x15", "soul.md", "\r"],
    ];
    for keys in not_sure {
        after_keys(&r, keys, "soul.md 승인");
        if let Ok(given) = token(&r, SOUL) {
            refused(&r, &[given], now0() + 2.0, "승인");
        }
    }
    after_keys(&r, &["soul.md ", "스", "\x7f승", "인", "\x1b[O", "\x1b[I", "\x1b[<35;10;5M", "\r"], "soul.md 승인");
    approve(&r, &master(), &[token(&r, SOUL).unwrap()], now0() + 2.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// G1 with point 7: the digest is taken at his Enter. A seat that writes between his Enter and the message record gains nothing.
#[test]
fn r7_a_change_between_his_enter_and_the_record_is_refused() {
    let r = living("r7-enter");
    by_hand(&r.pack, SOUL, HIS);
    let sneak = || by_hand(&r.pack, SOUL, "A line some seat added right after his Enter.");
    after_keys_and(&r, &["soul.md 승인", "\r"], sneak, "soul.md 승인");
    refused(&r, &[token(&r, SOUL).unwrap()], now0() + 2.0, "바뀌었습니다");
    let t = now0() + 3.0;
    approve(&r, &master(), &say(&r, &[SOUL], t), t + 2.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// G2: his approval is no order to repair, and his order to repair is no approval, nor is his "예" to the question for a repair. The token
/// carries which of the two it is, and once used it is used for both.
#[test]
fn r7_a_token_is_for_a_repair_or_for_an_approval_never_for_both() {
    let r = living("r7-purpose");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    let begin = |token: &str, at: f64| {
        r.call(at, &seat(3, "worker"), "begin", json!({"trigger": "owner_order", "files": [SOUL], "owner_token": token}))
    };
    let fetch = |at: f64| {
        let v = r.call(at, &master(), "owner_token", json!({"path": SOUL})).unwrap();
        v["token"].as_str().unwrap().to_string()
    };
    let approval = say(&r, &[SOUL], t);
    assert!(begin(&approval[0], t + 2.0).is_err(), "a repair was begun on his word for an approval");
    for (i, words) in ["soul.md 고쳐줘", "고쳐라 soul.md", "soul.md 해줘", "soul.md 진행해", "soul.md ok"].iter().enumerate() {
        let at = t + 10.0 * (i + 1) as f64;
        r.typed(MASTER, words, at);
        refused(&r, &[fetch(at + 1.0)], at + 2.0, "승인");
    }
    r.call(t + 100.0, &master(), "owner_token_ask", json!({"path": SOUL})).unwrap();
    r.typed(MASTER, "예", t + 101.0);
    refused(&r, &[fetch(t + 102.0)], t + 103.0, "승인");
    approve(&r, &master(), &approval, t + 104.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
    assert!(begin(&approval[0], t + 105.0).is_err(), "a token used for an approval began a repair");
}

/// G3: the whole path counts. A name that two rule files have is answered with both paths; a path that is no rule file is no word at all.
#[test]
fn r7_a_name_that_two_rule_files_have_is_answered_with_both_paths() {
    let r = living("r7-two-names");
    let (t, twin) = (now0(), "directives/soul.md");
    by_hand(&r.pack, SOUL, HIS);
    std::fs::write(r.pack.join(twin), "# A rule file of his own\n").unwrap();
    let given = |words: &str, at: f64| {
        r.typed(MASTER, words, at);
        r.call(at + 1.0, &master(), "owner_token", json!({"path": SOUL}))
    };
    let e = given("soul.md 승인", t).expect_err("a name that two files have was taken for one of them");
    assert!(e.message.contains("./soul.md") && e.message.contains(twin), "{}", e.message);
    assert!(given("other/soul.md 승인", t + 10.0).is_err(), "the path of no rule file was taken for soul.md");
    assert!(given("directives/soul.md 승인", t + 20.0).is_err(), "his word for one file was taken for the other");
    let v = given("./soul.md 승인", t + 30.0).unwrap();
    let said = approve(&r, &master(), &[v["token"].as_str().unwrap().to_string()], t + 32.0).unwrap();
    assert_eq!((&said["files"], &said["waiting"]), (&json!([SOUL]), &json!([twin])), "{said}");
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// Two of his lines before one message record: each approves the text that stood in ITS file at ITS Enter. His first line names soul.md
/// alone, so it says nothing about the other file: the text of that moment does not come in, and the one he did approve is not refused.
#[test]
fn r7_two_lines_before_one_record_each_keep_the_text_of_their_own_file() {
    let r = living("r7-two-lines");
    let (t, ours) = (now0(), read(&r.pack, WORKER_DOC));
    let [at_the_first, at_the_second] = ["A line some seat wrote.", HIS].map(|line| format!("{ours}\n{line}\n"));
    let put = |text: &str| std::fs::write(r.pack.join(WORKER_DOC), text).unwrap();
    by_hand(&r.pack, SOUL, HIS);
    put(&at_the_first);
    r.enters(MASTER, "soul.md 승인", t);
    put(&at_the_second);
    r.enters(MASTER, &format!("{WORKER_DOC} 승인"), t + 1.0);
    r.prompt(MASTER, &format!("soul.md 승인 {WORKER_DOC} 승인"), "human", t + 2.0);
    let tokens = [SOUL, WORKER_DOC].map(|rel| {
        let v = r.call(t + 3.0, &master(), "owner_token", json!({"path": rel})).unwrap();
        v["token"].as_str().unwrap().to_string()
    });
    put(&at_the_first);
    refused(&r, &tokens, t + 4.0, "바뀌었습니다");
    put(&at_the_second);
    if let Err(e) = approve(&r, &master(), &tokens, t + 5.0) {
        panic!("the text he approved was refused: {}", e.message);
    }
    assert!(seats_get(&r.pack, SOUL, HIS) && seats_get(&r.pack, WORKER_DOC, HIS));
}

/// GUARD, green before the cure and to stay green: one file named in two lines before one record counts with the text of the FIRST line,
/// for nobody knows here which of the two the record is.
#[test]
fn r7_a_file_named_in_two_lines_counts_with_its_first_text() {
    let r = living("r7-named-twice");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    let first = read(&r.pack, SOUL);
    r.enters(MASTER, "soul.md 승인", t);
    by_hand(&r.pack, SOUL, "A line some seat wrote.");
    r.enters(MASTER, "./soul.md 승인", t + 1.0);
    r.prompt(MASTER, "./soul.md 승인", "human", t + 2.0);
    let v = r.call(t + 3.0, &master(), "owner_token", json!({"path": SOUL})).unwrap();
    let tokens = [v["token"].as_str().unwrap().to_string()];
    refused(&r, &tokens, t + 4.0, "바뀌었습니다");
    std::fs::write(r.pack.join(SOUL), first).unwrap();
    approve(&r, &master(), &tokens, t + 5.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS));
}

/// One set of names on every road, the line that tells him, his own line, the ticket and the approval: each rule file we ship and one he
/// has added himself comes in by the very words that the line shows him.
#[test]
fn r7_every_rule_file_comes_in_by_the_words_that_he_is_shown() {
    let r = living("r7-every-file");
    let (t, mut files) = (now0(), PACK_ALL.iter().map(|(p, _)| *p).filter(|p| is_rule(p)).collect::<Vec<_>>());
    files.push(OWN_DOC);
    for (i, rel) in files.into_iter().enumerate() {
        if rel == OWN_DOC {
            std::fs::write(r.pack.join(rel), "# His own rule file\n").unwrap();
        }
        by_hand(&r.pack, rel, HIS);
        let (words, line) = (format!("{rel} 승인"), rules_approved::check(&r.pack).line);
        assert!(line.contains(&words), "{rel}: the line does not show the words: {line}");
        let at = t + 10.0 * i as f64;
        r.typed(MASTER, &words, at);
        let v = r
            .call(at + 1.0, &master(), "owner_token", json!({"path": rel}))
            .unwrap_or_else(|e| panic!("{rel} waits for ever: {}", e.message));
        approve(&r, &master(), &[v["token"].as_str().unwrap().to_string()], at + 2.0)
            .unwrap_or_else(|e| panic!("{rel} was not taken in: {}", e.message));
        assert!(seats_get(&r.pack, rel, HIS), "{rel} was approved and no seat gets the line");
    }
    assert_eq!(state(&r.pack), "approved");
}

/// The first set needs his word for ALL changed files at once: one file that no word of his can name would keep every other one out.
#[test]
fn r7_a_first_set_takes_in_a_file_of_his_own_as_well() {
    let r = never_approved("r7-first-own");
    std::fs::write(r.pack.join(OWN_DOC), "# His own rule file\n").unwrap();
    let (t, ours) = (now0(), [SOUL, CORE_DOC, OWN_DOC]);
    for rel in ours {
        by_hand(&r.pack, rel, HIS);
    }
    refused(&r, &say(&r, &ours[..2], t), t + 2.0, OWN_DOC);
    approve(&r, &master(), &say(&r, &ours, t + 3.0), t + 5.0).unwrap();
    activation::set(&r.pack, false, true).unwrap();
    activation::after_install(&r.pack, "0.15.6");
    assert!(ours.iter().all(|rel| seats_get(&r.pack, rel, HIS)));
    assert_eq!(state(&r.pack), "approved");
}

/// A file that he can approve now is checked like the others: one letter off in a permanent line of the absolute rules is refused.
#[test]
fn r7_a_permanent_line_lost_from_the_absolute_rules_is_refused() {
    let r = living("r7-permanent-core");
    let (t, core) = (now0(), read(&r.pack, CORE_DOC));
    let whole = permanent::required("base", "worker")
        .unwrap()
        .into_iter()
        .map(|(_, s)| s)
        .find(|s| !s.is_empty() && core.contains(s.as_str()))
        .expect("premise: the permanent texts stand in this file");
    let mut cut = whole.clone();
    cut.pop();
    std::fs::write(r.pack.join(CORE_DOC), core.replace(&whole, &cut)).unwrap();
    let said = refused(&r, &say(&r, &[CORE_DOC], t), t + 2.0, "영구 규칙");
    let line: String = whole.lines().next().unwrap().chars().take(20).collect();
    assert!(said.contains(&line), "the refusal does not name the line: {said}");
}

// ───────────────────────────── his line that lets the head switch the rules off (ruling D2) ─────────────────────────────

fn may_switch_off(r: &Rig, who: &Caller, at: f64) -> bool {
    r.call(at, who, "rules_off", json!({})).is_ok()
}

#[test]
fn r7_his_typed_line_lets_the_head_switch_off_once() {
    let r = living("r7-off");
    assert!(!may_switch_off(&r, &master(), now0()), "nobody typed anything");
    for words in ["규칙 끄기", "rules off", "Rules  OFF "] {
        after_keys(&r, &[words, "\r"], words.trim());
        assert!(!may_switch_off(&r, &seat(3, "worker"), now0() + 1.0), "a worker used it: {words}");
        assert!(may_switch_off(&r, &master(), now0() + 1.0), "{words}");
        assert!(!may_switch_off(&r, &master(), now0() + 2.0), "one line was good for two: {words}");
    }
    after_keys(&r, &["규칙 끄기", "\r"], "규칙 끄기");
    assert!(!may_switch_off(&r, &master(), now0() + 31.0 * 60.0), "a line from half an hour ago");
}

/// Exactly this line, typed by him, and the latest one. Not sure = no.
#[test]
fn r7_nothing_else_lets_the_head_switch_off() {
    let r = living("r7-off-not");
    let not: [(&[&str], &str); 9] = [
        (&["a"], "규칙 끄기"),
        (&["안녕", "\r"], "규칙 끄기"),
        (&["규칙 끄기"], "규칙 끄기"),
        (&["규칙 끄기", "\r"], "규칙 끄기 하고 계속해"),
        (&["규칙 끄기 하지 마", "\r"], "규칙 끄기"),
        (&["이 규칙 끄기", "\r"], "규칙 끄기"),
        (&["규칙 끄기?", "\r"], "규칙 끄기"),
        (&["\x1b[200~규칙 끄기\n이 말은 무슨 뜻이야\x1b[201~", "\r"], "규칙 끄기"),
        (&["규칙 ", "\x1b[A", "끄기", "\r"], "규칙 끄기"),
    ];
    for (keys, record) in not {
        after_keys(&r, keys, record);
        assert!(!may_switch_off(&r, &master(), now0() + 1.0), "{keys:?}, recorded as {record}");
    }
    after_keys(&r, &["규칙 끄기", "\r"], "규칙 끄기");
    r.typed(MASTER, "아니, 그대로 둬", now0() + 1.0);
    assert!(!may_switch_off(&r, &master(), now0() + 2.0), "he said something else after it");
}

// ───────────────────────────── the good way, and back ─────────────────────────────

/// The record says whose word it was. The approval writes no rule file, and the token itself stands nowhere in the pack.
#[test]
fn r7_the_good_way_records_where_the_approval_came_from() {
    let r = living("r7-good");
    let t = now0();
    by_hand(&r.pack, SOUL, HIS);
    let (files, token) = (rule_files(&r.pack), say(&r, &[SOUL], t));
    let sha = oo::token_sha256(&token[0]);
    let given = oo::read_token_in(&r.root, &sha).unwrap().unwrap();
    let v = approve(&r, &master(), &token, t + 2.0).unwrap();
    assert_eq!(v["files"], json!([SOUL]), "{v}");
    assert_eq!(rule_files(&r.pack), files, "an approval wrote a rule file");
    assert_eq!((state(&r.pack), seats_get(&r.pack, SOUL, HIS)), ("approved", true));
    let receipt: Value = serde_json::from_str(&read(&r.pack, APPROVED)).unwrap();
    let origin = &receipt["origin"][SOUL];
    assert_eq!(origin["token_sha256"], json!(sha), "{receipt}");
    assert_eq!(origin["prompt_digest"], json!(given.prompt_digest));
    assert_eq!(origin["by"], "rules approve");
    assert!(receipt["origin"].as_object().unwrap().len() == 1, "a file he did not name has an origin");
    assert!(bytes(&r.pack).values().all(|b| !String::from_utf8_lossy(b).contains(&token[0])));
}

/// One command back: the set before returns to the files and the seats; his text stays whole in the archive.
#[test]
fn r7_undo_brings_the_set_before_back_and_keeps_his_text() {
    let r = living("r7-undo");
    let (t, first) = (now0(), for_delivery(&r.pack).unwrap());
    by_hand(&r.pack, SOUL, HIS);
    let his = read(&r.pack, SOUL);
    let v = approve(&r, &master(), &say(&r, &[SOUL], t), t + 2.0).unwrap();
    let kept = format!("round/_archive/rules-{}/soul.md", v["version"].as_str().unwrap());
    assert!(seats_get(&r.pack, SOUL, HIS));
    undo(&r.pack).unwrap();
    assert_eq!(for_delivery(&r.pack).unwrap(), first);
    assert_eq!(read(&r.pack, SOUL), first[SOUL]);
    assert_eq!(read(&r.pack, &kept), his);
}

/// A pack that is off, with his own text in three files. One message of his takes it in as the FIRST set, as it stands, not taken apart
/// and laid behind the shipped text. Then on, a start, and back. The text here is the LIVING text with his lines, so every permanent
/// line is whole. Our own house's files of 0.15.5 are not of that kind (measured 12-22: 0 of 50 where the check looks): they are refused
/// until they hold those lines (DESIGN-R7-ADDENDUM-2.md, section 3).
#[test]
fn r7_a_pack_with_his_own_text_takes_it_as_its_first_set() {
    let r = never_approved("r7-first");
    let ours = [SOUL, MASTER_DOC, WORKER_DOC];
    for rel in ours {
        by_hand(&r.pack, rel, HIS);
    }
    let soul = read(&r.pack, SOUL).replacen('\n', "\nA line of his in the middle of our text.\n", 1);
    std::fs::write(r.pack.join(SOUL), soul).unwrap();
    let (t, files) = (now0(), rule_files(&r.pack));
    refused(&r, &say(&r, &ours[..2], t), t + 2.0, WORKER_DOC);
    approve(&r, &master(), &say(&r, &ours, t + 3.0), t + 5.0).unwrap();
    activation::set(&r.pack, false, true).unwrap();
    activation::after_install(&r.pack, "0.15.6");
    assert_eq!(rule_files(&r.pack), files, "his text was changed by switching it on");
    let given = for_delivery(&r.pack).unwrap();
    assert!(ours.iter().all(|rel| given[*rel] == files[*rel]));
    assert_eq!(state(&r.pack), "approved");
    undo(&r.pack).unwrap();
    assert!(!activation::enabled(&r.pack), "before the approval the rules were off");
    assert_eq!(rule_files(&r.pack), files);
}

// ───────────────────────────── what others do to an own set ─────────────────────────────

/// An update over an own set: our new line comes where he left our text alone, his file stays his, the origin stays recorded,
/// and a file lost afterwards is still given as he approved it.
#[test]
fn r7_an_update_never_lays_the_shipped_set_over_his() {
    let r = living("r7-update");
    let (t, shipped) = (now0(), for_delivery(&r.pack).unwrap());
    renewal::keep_defaults(&r.pack, "0.15.6", &shipped).unwrap();
    by_hand(&r.pack, SOUL, HIS);
    approve(&r, &master(), &say(&r, &[SOUL], t), t + 2.0).unwrap();
    let his = read(&r.pack, SOUL);
    let origin = |r: &Rig| serde_json::from_str::<Value>(&read(&r.pack, APPROVED)).unwrap()["origin"].clone();
    let said = origin(&r);
    std::fs::write(r.pack.join(".pack-version"), "0.15.7").unwrap();
    activation::after_install(&r.pack, "0.15.7");
    let mut next = shipped.clone();
    for rel in [SOUL, WORKER_DOC] {
        next.get_mut(rel).unwrap().push_str("A line of the next version.\n");
    }
    let step = renewal::upgrade(&r.pack, "0.15.7", &next).unwrap();
    assert!(matches!(step, renewal::Step::Wrote(_)), "the worker's file is ours and takes our line");
    assert!(seats_get(&r.pack, WORKER_DOC, "A line of the next version."));
    assert_eq!(for_delivery(&r.pack).unwrap()[SOUL], his);
    assert!(said[SOUL].is_object() && origin(&r) == said, "the update lost where his approval came from");
    std::fs::remove_file(r.pack.join(SOUL)).unwrap();
    assert_eq!(for_delivery(&r.pack).unwrap()[SOUL], his);
}

/// Road 28, one file with both: his line in the middle, our new line at the end. The renewal merges against the set he approved.
#[test]
fn r7_an_update_keeps_his_line_and_brings_ours_into_the_same_file() {
    let r = living("r7-update-one-file");
    let (t, shipped) = (now0(), for_delivery(&r.pack).unwrap());
    renewal::keep_defaults(&r.pack, "0.15.6", &shipped).unwrap();
    let his = read(&r.pack, WORKER_DOC).replacen('\n', &format!("\n{HIS}\n"), 1);
    std::fs::write(r.pack.join(WORKER_DOC), his).unwrap();
    approve(&r, &master(), &say(&r, &[WORKER_DOC], t), t + 2.0).unwrap();
    std::fs::write(r.pack.join(".pack-version"), "0.15.7").unwrap();
    activation::after_install(&r.pack, "0.15.7");
    let mut next = shipped.clone();
    next.get_mut(WORKER_DOC).unwrap().push_str("A line of the next version.\n");
    let step = renewal::upgrade(&r.pack, "0.15.7", &next).unwrap();
    assert!(matches!(step, renewal::Step::Wrote(_)), "nothing was taken in");
    assert!(seats_get(&r.pack, WORKER_DOC, HIS), "the update took his line away");
    assert!(seats_get(&r.pack, WORKER_DOC, "A line of the next version."), "our new line did not come");
    assert_eq!(state(&r.pack), "approved");
}

/// A linked department reads the base's own set and has none of its own: an approval and a rule repair there are refused, with the
/// head office named, before anybody works; neither pack moves.
#[test]
fn r7_a_linked_department_reads_the_base_and_is_told_where_to_change() {
    let base = living("r7-linked-base");
    let dept = department(&base, "r7linked");
    let t = now0();
    by_hand(&base.pack, SOUL, HIS);
    approve(&base, &master(), &say(&base, &[SOUL], t), t + 2.0).unwrap();
    assert!(seats_get(&dept.pack, SOUL, HIS));
    by_hand(&dept.pack, SOUL, "A line for this department only.");
    let unmoved = bytes(&base.pack);
    let token = say(&dept, &[SOUL], t + 3.0);
    refused(&dept, &token, t + 5.0, "본부");
    let order = token_for(&dept, SOUL, t + 6.0);
    let begun = dept.call(
        t + 8.0,
        &seat(3, "worker"),
        "begin",
        json!({"trigger": "owner_order", "files": [SOUL], "owner_token": order}),
    );
    assert!(begun.expect_err("a repair no seat would ever get was begun").message.contains("본부"));
    assert!(dept.ids().is_empty());
    assert_eq!(bytes(&base.pack), unmoved);
    assert!(!seats_get(&dept.pack, SOUL, "A line for this department only."));
}

/// The daemon of a department starts under this version: the install, then the rules, in the order of main.rs.
fn starts(d: &Rig) {
    let v = env!("CARGO_PKG_VERSION");
    let none = cys::pack::UpdateSources::none();
    let dept = cys::pack::PackScope::Dept;
    cys::pack::install_into_with(d.pack.clone(), PACK_ALL.iter().copied(), false, v, false, false, dept, None, None, &none).expect("the install at a start");
    activation::after_install(&d.pack, v);
}

/// 0156-DEPTLINE. A department carried over from 0.15.5 beside a head office that has gone over. A line that he typed before its first start
/// under this version gives it a set of its own and reaches its seats; one that he typed after it is answered with the way to the head
/// office. The answer of a pack without a list, "approve all files at once", comes in neither case, at no later start.
#[test]
fn deptline_an_approval_in_a_department_never_asks_for_all_files() {
    for typed in ["after", "before"] {
        let base = living(&format!("ask-{typed}"));
        let name = format!("ask{typed}");
        let mut dept = rig(&name);
        dept.pack = base.pack.with_file_name(format!("pack-dept-{name}"));
        stock(&dept.pack);
        std::fs::write(dept.pack.join(".pack-version"), "0.15.5").unwrap();
        std::fs::remove_file(dept.pack.join(".living-rules")).unwrap();
        dept.lane = LaneKey(format!("dept-{name}"));
        let line = "A line for this department only.";
        if typed == "before" {
            by_hand(&dept.pack, SOUL, line);
        }
        starts(&dept);
        if typed == "after" {
            by_hand(&dept.pack, SOUL, line);
        }
        let t = now0();
        for (again, at) in [(false, t), (true, t + 20.0)] {
            if again {
                starts(&dept);
            }
            assert_eq!(seats_get(&dept.pack, SOUL, line), typed == "before", "{typed}, second start {again}: the line at the seats");
            let answer = approve(&dept, &master(), &say(&dept, &[SOUL], at), at + 2.0);
            let said = answer.map_or_else(|e| e.message, |v| v.to_string());
            eprintln!("SAID {typed} again={again}: {said}");
            assert!(!said.contains("한 번에 모두"), "{typed}, second start {again}: {said}");
            assert_eq!(said.contains("본부에서 승인"), typed == "after", "{typed}, second start {again}: {said}");
        }
    }
}

/// The base becomes the CEO's with the first department and goes back with the last one: his set stays the approved one in both
/// forms, and he can approve another file while the master file stands in the CEO's form.
#[test]
fn r7_his_set_stays_approved_when_the_base_becomes_the_ceos_and_back() {
    let r = living("r7-ceo");
    let t = now0();
    by_hand(&r.pack, MASTER_DOC, HIS);
    approve(&r, &master(), &say(&r, &[MASTER_DOC], t), t + 2.0).unwrap();
    let (body, template) = (read(&r.pack, MASTER_DOC), read(&r.pack, CEO_DOC));
    let (head, _) = template.split_once(CEO_SEPARATOR).unwrap();
    let kept = r.pack.join(format!("{MASTER_DOC}.pre-ceo"));
    std::fs::write(&kept, &body).unwrap();
    std::fs::write(r.pack.join(MASTER_DOC), format!("{head}{CEO_SEPARATOR}{body}")).unwrap();
    assert_eq!(state(&r.pack), "approved");
    by_hand(&r.pack, SOUL, HIS);
    let given = for_delivery(&r.pack).unwrap();
    assert!(given[MASTER_DOC].contains(CEO_SEPARATOR), "while another file waits the CEO gets the plain master file");
    approve(&r, &master(), &say(&r, &[SOUL], t + 3.0), t + 5.0).unwrap();
    assert!(seats_get(&r.pack, SOUL, HIS) && seats_get(&r.pack, MASTER_DOC, HIS));
    let dept = department(&r, "r7ceo");
    assert_eq!(for_delivery(&dept.pack).unwrap()[MASTER_DOC], body);
    std::fs::write(r.pack.join(MASTER_DOC), &body).unwrap();
    std::fs::remove_file(&kept).unwrap();
    assert_eq!(state(&r.pack), "approved");
}
