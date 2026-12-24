//! A5795 (CEO A5876) — the census of what a Windows user is promised about the owner's approval.
//!
//! On Windows a protected ('기동 필수·보호장치') repair can be prepared and reviewed but not yet approved.
//! This file walks ALL Rust sources and pack texts, finds every sentence that promises or names that
//! approval, and fails on each one that is not on the reviewed list below. It has no dependency, so the
//! finder does not share code with the product it reads.
//!
//! A sentence is in order when it has a row in `REVIEWED`:
//! * `Gated`  — the Mac words of an item that has a Windows form: the SAME item must hold the Windows sentence
//!   (`WINDOWS_REPAIR_TRUTH_KO` and its forms). Without it the sentence is a finding, row or no row.
//! * the other kinds say why a Windows user is promised nothing false by it.
//!
//! To add a sentence: give it a Windows form that says the three facts and the way back that exists, then add its
//! row. Never add a `Gated` row for words a Windows user still reads.
//!
//! `CYS_A5795_OLD_TREE=<folder>` points `the_old_tree_is_found_by_itself` at a tree from before the fix.
#![cfg(test)] // test-only file (same convention as src/seat_identity_scrub_tests.rs)

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Why a sentence may stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// the Mac words of an item that carries the Windows sentence too
    Gated,
    /// the Mac words of a constant that only the named item of its file hands out, next to the Windows form
    Through(&'static str),
    /// the Windows sentence itself, or a sentence that is true on Windows as it stands
    True,
    /// reached only after `cys repair submit` was accepted, which Windows refuses first
    AfterSubmit,
    /// another approval (teams, irreversible commands, feed, missions), or a note that is no text for a user
    Other,
    /// a rule document: it changes only on the owner's word (product rule 4)
    Rule,
}
use Why::*;

/// the one function that hands the pack scripts their sentences
const SCRIPT_GUIDE: &str = "pub fn script_guide(";

/// One reviewed place: file, enclosing item ("" = a pack text), words the sentence holds, how many, why.
struct Row(&'static str, &'static str, &'static str, usize, Why);

#[rustfmt::skip]
const REVIEWED: &[Row] = &[
    // ── the Mac words of texts that have a Windows form ──
    Row("src/bin/cys/repair_cli.rs", "merged_next_line", "주인 최종 승인", 1, Gated),
    Row("src/bin/cys/repair_cli.rs", "pending_line", "이 운영체제에서는 이 릴리스에서 최종 승인을 받지 않습니다", 1, Gated),
    Row("src/bin/cys.rs", "vendor_first_plan_note", "다시 입히기는 승인 절차", 1, Gated),
    Row("src/bin/cys.rs", "boot_critical_adopt_line", "승인 절차로만", 1, Gated),
    Row("src/bin/cys.rs", "adopt_list_footer", "기동 필수는 승인 절차", 1, Gated),
    Row("src/bin/cys.rs", "vendor_first_status_line", "다시 입히기(워커 · 주인 승인)", 1, Gated),
    Row("src/bin/cys.rs", "listed_repair_route_on", "예행·검사 → 주인 승인", 1, Gated),
    Row("src/bin/cys.rs", "parked_reapply_way_on", "주인 최종 승인 뒤에", 1, Gated),
    Row("src/bin/cys.rs", "vendor_first_merge_refusal_on", "승인 절차뿐입니다", 1, Gated),
    Row("src/bin/cys.rs", "unrecorded_copy_route_on", "주인 최종 승인 뒤에", 1, Gated),
    Row("src/bin/cys.rs", "rollback_link_refusal_on", "예행·검사 → 주인 승인", 1, Gated),
    Row("src/bin/cys.rs", "rollback_guarded_restored_on", "예행·검사 → 주인 승인", 2, Gated),
    Row("src/bin/cysd/repair.rs", "owner_approval_refusal", "앱의 카드에서 주인만", 1, Gated),
    Row("src/bin/cysd/repair.rs", "protected_commit_refusal", "주인의 최종 승인으로 적용됩니다", 1, Gated),
    Row("src/bin/cysd/repair.rs", "kept_copy_way", "주인 최종 승인", 1, Gated),
    Row("src/pack.rs", "HOOKS_LOCAL_GUIDANCE", "수정 최종 승인을 받습니다", 1, Through("pub fn hooks_local_guidance(")),
    Row("src/pack.rs", "GUIDE_PACK_GUARD", "승인 절차로 다시 입힙니다", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "GUIDE_GATE_WORKER", "주인의 수정 최종 승인 뒤", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "GUIDE_REAPPLY_UNRECORDED", "워커가 승인 절차로", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "GUIDE_REAPPLY_VENDOR_FIRST", "워커가 승인 절차로", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "GUIDE_WAKE_PARKED", "주인 승인)", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "GUIDE_WAKE_LEGACY", "기동 필수는 승인 절차", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "GUIDE_MERGE_TICKET", "주인의 최종 승인은", 1, Through(SCRIPT_GUIDE)),
    Row("src/pack.rs", "listed_file_refusal_on", "예행·검사 → 주인 승인", 1, Gated),
    Row("src/pack.rs", "unknown_release_refusal_on", "예행·검사·서명 → 주인 승인", 1, Gated),
    Row("src/repair/apply.rs", "reach_of_other_departments_on", "주인 최종 승인으로만", 1, Gated),
    Row("src/repair/probation.rs", "m10_way_back_on", "주인 최종 승인", 1, Gated),
    Row("src/repair/propagate.rs", "hold_text_on", "주인의 최종 승인이", 2, Gated),
    Row("src/repair/propagate.rs", "conflict_summary_text", "주인의 최종 승인)", 1, Gated),
    Row("src/repair/propagate.rs", "approval_conflict_text_on", "주인의 최종 승인을 받습니다", 1, Gated),
    Row("src/repair/propagate.rs", "approved_bytes_gone_text", "주인의 최종 승인을 거칩니다", 1, Gated),
    // ── the Windows words, and sentences that are true on Windows as they stand ──
    Row("src/repair/platform.rs", "windows_repair_truth_facts_ko", "최종 승인은 아직 윈도우에서 받을 수 없습니다", 1, True),
    Row("src/repair/platform.rs", "windows_repair_truth", "{WINDOWS_REPAIR_TRUTH_FACTS_KO}", 1, True),
    Row("src/repair/platform.rs", "PENDING_OTHER", "지원하지 않습니다", 1, True),
    Row("src/repair/propagate.rs", "hold_text_on", "윈도우에서 최종 승인을 받을 수 있게 될 때까지", 1, True),
    Row("src/repair/propagate.rs", "hold_text_on", "데몬이 적용하지 않습니다 — {WINDOWS_REPAIR_TRUTH_KO}", 1, True),
    Row("src/repair/propagate.rs", "approved_bytes_gone_text", "준비할 수 있습니다(cys repair status) — {WINDOWS_REPAIR_TRUTH_KO}", 1, True),
    Row("src/repair/propagate.rs", "APPROVAL_MARK", "최종 승인 필요", 1, True),
    Row("src/repair/propagate.rs", "AWAITING_FINAL_APPROVAL_EN", "needs a candidate", 1, True),
    Row("src/repair/propagate.rs", "failed_closure", "윈도우: 자동으로 되돌리지 않음", 1, True),
    Row("src/repair/apply.rs", "revert_in", "윈도우에서는 기동 필수·보호장치 관련 수리를 되돌리지 않습니다", 1, True),
    Row("src/repair/apply.rs", "checked_revert", "윈도우에서는 기동 필수·보호장치 관련 수리를 되돌리지 않습니다", 1, True),
    Row("src/repair/apply.rs", "apply_candidate_in_until", "적용하지 않습니다(대기)", 1, True),
    Row("src/repair/probation.rs", "recheck_one", "이 운영체제에서는 자동으로 되돌리지 않", 2, True),
    Row("src/repair/probation.rs", "m10_sweep_full", "이 운영체제에서는 기록·알림만 합니다", 1, True),
    Row("src/repair/probation.rs", "m10_sweep_full", "주인 승인 여부를 확인할 수 없어", 1, True),
    Row("src/repair/rehearsal.rs", "bundled_check_program_for", "동봉 런타임에서", 1, True),
    Row("src/bin/cysd/repair.rs", "WINDOWS_SEATLESS_REFUSAL_KO", "명령 팔레트에서 '직전 수리 되돌리기'", 1, True),
    Row("src/bin/cysd/repair.rs", "owner_approval_refusal", "최종 승인은 주인만 합니다", 1, True),
    Row("src/bin/cysd/repair.rs", "mixed_start_refusal", "아직 반영할 수 없어", 1, True),
    Row("src/bin/cysd/repair_approval.rs", "step3_windows_refusal", "윈도우에서는 이 검사를 하지 않습니다", 1, True),
    Row("src/bin/cysd/repair_approval.rs", "submit", "최종 승인을 아직 받지 않습니다(대기) — {why}", 1, True),
    Row("src/bin/cysd/repair_approval.rs", "submit", "최종 승인 대상이 아닙니다", 1, True),
    // ── his word for a changed RULE file (「soul.md 승인」): no final approval of a repair, and the same road on Windows: his Enter in the app
    //    (`note_app_keys`), the message record (`apply_prompt`), the token (`owner_token`), `rules_approve`, `own::take_in`. The role table
    //    lets the master through on every system (`OwnerDecision`); no step asks which system it is. Read, not yet tried on a Windows PC ──
    Row("src/rules_approved.rs", "waits", "이렇게 말해 주세요: {} 승인", 1, True),
    Row("src/living_rules/own.rs", "take_in", "주인이 다시 '{} 승인'이라고 말해야", 1, True),
    Row("src/living_rules/own.rs", "take_back", "승인된 적이 없어서 주인의 승인을", 1, True),
    Row("src/bin/cysd/repair.rs", "owner_token", "`cys rules approve --owner-token {token}`", 1, True),
    // ── only after an accepted submit ──
    Row("src/bin/cysd/repair_approval.rs", "submit", "번 만료되어", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "submit", "제출을 받았습니다", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "label_ko", "주인 승인 대기", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "reason_text", "최종 승인 — 대상", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "budget_line", "네 번 만료되어", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "check", "최종 승인된 후보를", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "announce", "최종 승인 요청 {}", 1, AfterSubmit),
    Row("src/bin/cysd/repair_approval.rs", "finish_verification", "승인", 2, AfterSubmit),
    Row("src/bin/cysd/repair.rs", "check", "최종 승인 요청이 아직 살아 있습니다", 1, AfterSubmit),
    Row("src/bin/cysd/repair.rs", "record_in", "최종 승인 요청", 2, AfterSubmit),
    Row("cysjavis-pack/bin/javis_report_gate.py", "", "승인 탭", 2, AfterSubmit),
    // ── another approval, or no text for a user ──
    Row("src/bin/cys.rs", "run_team_propose", "", 2, Other),
    Row("src/bin/cys.rs", "run_claim_role", "새 부서장을 세우려는 경우", 1, Other),
    Row("src/bin/cysd/governance.rs", "queue_remedy", "승인 절차(feed)", 1, Other),
    Row("src/repair/boot_critical_derive.rs", "PROOF_ANCHORS", "protection 2", 1, Other),
    Row("src/repair/screen.rs", "protection_of", "외부 발송·영구 삭제 전 주인 승인", 1, Other),
    Row("src/repair/screen_corpus.rs", "BACKSTOP_CLASSES", "AUTOPILOT GUARD DENY", 2, Other),
    Row("cysjavis-pack/hooks/guard.sh", "", "오너 승인", 12, Other),
    Row("cysjavis-pack/hooks/role-capability-gate.sh", "", "\"cys repair submit\"", 3, Other),
    Row("cysjavis-pack/hooks/role-capability-gate.sh", "", "· cys repair submit", 1, Other), // its self-test's stand-in answer
    Row("cysjavis-pack/hooks/README.md", "", "받는다(맥)", 1, True), // names both systems
    Row("cysjavis-pack/hooks/vibecoding/README.md", "", "오너 승인(approval_id)", 1, Other),
    Row("cysjavis-pack/bin/javis_preflight.py", "", "오너 승인", 5, Other),
    Row("cysjavis-pack/bin/javis_orchestra.py", "", "오너가 승인한 재개", 1, Other),
    Row("cysjavis-pack/bin/cys-dept", "", "", 3, Other),
    Row("cysjavis-pack/bin/javis_bootstrap.py", "", "둘 다 오너 승인이", 2, Other),
    Row("cysjavis-pack/bin/javis_guard_register.py", "", "[OT-2] 오너 승인 라인", 2, Other),
    Row("cysjavis-pack/bin/javis_home.py", "", "the owner's approval through", 1, Other),
    Row("cysjavis-pack/bin/javis_mission.py", "", "오너 승인", 3, Other),
    Row("cysjavis-pack/bin/javis_org.py", "", "new_dept_approved", 1, Other),
    Row("cysjavis-pack/bin/javis_task.py", "", "strict 승격", 1, Other),
    Row("cysjavis-pack/bin/javis_teamtoken.py", "", "오너가 승인을 거의 동시에", 1, Other),
    Row("cysjavis-pack/agents.json", "", "P0-6 · 오너 승인", 1, Other),
    Row("cysjavis-pack/bench/fixtures/role-worker-design.json", "", "최종 승인까지 스스로", 1, Other),
    Row("cysjavis-pack/state/hook-targets.json.example", "", "", 1, Other),
    Row("cysjavis-pack/resources/mgrloop_brief.md", "", "owner approvals", 1, Other),
    Row("cysjavis-pack/round/TOOL_RESULT_VOCAB.md", "", "오너 승인 대기", 1, Other),
    Row("cysjavis-pack/round/capability_catalog.json", "", "오너 승인이 나면", 1, Other),
    Row("cysjavis-pack/skills/rsi-learning-loop/SKILL.md", "", "오너 승인", 4, Other),
    Row("cysjavis-pack/skills/harness-engineering/SKILL.md", "", "오너 승인", 2, Other),
    Row("cysjavis-pack/skills/insane-search/SKILL.md", "", "오너 승인 경계", 1, Other),
    Row("cysjavis-pack/CHARTER-RATIONALE.md", "", "개정 근거: 오너 승인", 2, Other),
    // ── rule documents ──
    Row("src/repair/rules.rs", "RULES_COMMON", "", 1, Rule),
    Row("src/repair/rules.rs", "RULES_WORKER", "", 1, Rule),
    Row("cysjavis-pack/soul.md", "", "", 2, Rule),
    Row("cysjavis-pack/hooks/session-start.sh", "", "", 2, Rule),
    Row("cysjavis-pack/directives/CEO_TEMPLATE.md", "", "", 7, Rule),
    Row("cysjavis-pack/directives/MASTER_DIRECTIVE.md", "", "", 6, Rule),
    Row("cysjavis-pack/directives/WORKER_DIRECTIVE.md", "", "", 4, Rule),
    Row("cysjavis-pack/directives/CSO_DIRECTIVE.md", "", "", 2, Rule),
    Row("cysjavis-pack/directives/RSI_LEARNING_DIRECTIVE.md", "", "", 1, Rule),
    Row("cysjavis-pack/directives/VIBECODING_CONSTITUTION.md", "", "", 1, Rule),
    Row("cysjavis-pack/directives/VIBECODING_ENFORCEMENT.md", "", "", 2, Rule),
];

/// One sentence of a source: where it stands and what it says (whitespace folded).
#[derive(Debug, Clone)]
struct Said {
    file: String,
    item: String,
    line: usize,
    text: String,
    /// the source of the enclosing item (for `Gated`)
    body: String,
}

fn fold(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Does the sentence promise or name the owner's approval of a repair (or the verb that asks for it)?
/// Spaces do not count: a phrase broken over two source lines is still that phrase.
fn names_the_approval(text: &str) -> bool {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    const WORDS: &[&str] = &[
        "최종승인", "승인절차", "승인경로", "승인탭", "주인승인", "주인의승인", "주인이승인", "주인님승인", "주인님의승인", "주인님이승인",
        "오너승인", "오너의승인", "오너가승인", "cysrepairsubmit", "finalapproval", "ownerapproval", "owner'sapproval", "owner’sapproval",
    ];
    WORDS.iter().any(|w| t.contains(w))
}

/// Does a sentence of the repair feature speak about Windows (or "this OS") and what is held there?
fn speaks_of_windows(file: &str, text: &str) -> bool {
    let t = text.to_lowercase();
    file.contains("repair")
        && (t.contains("윈도우") || t.contains("windows") || t.contains("운영체제"))
        && ["수리", "승인", "검사", "좌석", "보류", "출시"].iter().any(|w| t.contains(w))
}

fn wanted(file: &str, text: &str) -> bool {
    names_the_approval(text) || speaks_of_windows(file, text)
}

/// The wanted string literals of a Rust source outside comments and tests, each with its enclosing item.
fn rust_sentences(file: &str, src: &str) -> Vec<Said> {
    let b: Vec<char> = src.chars().collect();
    let at = |i: usize| b.get(i).copied().unwrap_or('\0');
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut i, mut line, mut round) = (0usize, 1usize, 0i32);
    // open braces: the item they belong to ("" = none), start of its source, is test code
    let mut open: Vec<(String, usize, bool)> = vec![];
    // a declared item whose body or value has not ended: name, start, bracket depth, is test code
    let mut decl: Option<(String, usize, i32, bool)> = None;
    // a test attribute waits for what it stands on; the bracket depth it was written at
    let mut test_next: Option<i32> = None;
    let mut out: Vec<(Said, usize)> = vec![];
    let mut ends: HashMap<usize, usize> = HashMap::new();
    while i < b.len() {
        let c = at(i);
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c == '/' && at(i + 1) == '/' {
            while i < b.len() && at(i) != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut deep = 0;
            loop {
                if at(i) == '/' && at(i + 1) == '*' {
                    deep += 1;
                    i += 2;
                } else if at(i) == '*' && at(i + 1) == '/' {
                    deep -= 1;
                    i += 2;
                } else {
                    if at(i) == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
                if deep == 0 || i >= b.len() {
                    break;
                }
            }
        } else if c == '"' || (matches!(c, 'r' | 'b') && !(i > 0 && word(at(i - 1))) && {
            let mut j = i + 1;
            if c == 'b' && at(j) == 'r' {
                j += 1;
            }
            while at(j) == '#' && (c == 'r' || at(i + 1) == 'r') {
                j += 1;
            }
            at(j) == '"'
        }) {
            // a string literal: plain, raw, byte
            let mut raw = false;
            while at(i) != '"' {
                raw |= at(i) == 'r';
                i += 1;
            }
            let mut hashes = 0;
            while raw && hashes < i && at(i - 1 - hashes) == '#' {
                hashes += 1;
            }
            i += 1;
            let (first, mut text) = (line, String::new());
            while i < b.len() {
                let d = at(i);
                if d == '\n' {
                    line += 1;
                }
                if !raw && d == '\\' {
                    let e = at(i + 1);
                    i += 2;
                    match e {
                        '\n' => {
                            line += 1;
                            while at(i).is_whitespace() {
                                if at(i) == '\n' {
                                    line += 1;
                                }
                                i += 1;
                            }
                        }
                        'n' | 't' | 'r' => text.push(' '),
                        'u' if at(i) == '{' => {
                            let hex: String = b[i + 1..].iter().take_while(|h| **h != '}').collect();
                            i += hex.len() + 2;
                            text.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                        }
                        other => text.push(other),
                    }
                } else if d == '"' && (0..hashes).all(|k| at(i + 1 + k) == '#') {
                    i += 1 + hashes;
                    break;
                } else {
                    text.push(d);
                    i += 1;
                }
            }
            let test = test_next.is_some() || open.iter().any(|o| o.2) || decl.as_ref().is_some_and(|d| d.3);
            let text = fold(&text);
            if !test && wanted(file, &text) {
                let (item, start) = match &decl {
                    Some((n, s, _, _)) => (n.clone(), *s),
                    None => open.iter().rev().find(|o| !o.0.is_empty()).map_or((String::new(), usize::MAX), |o| (o.0.clone(), o.1)),
                };
                out.push((Said { file: file.to_string(), item, line: first, text, body: String::new() }, start));
            }
        } else if c == '\'' {
            // a char literal or a lifetime
            if at(i + 1) == '\\' {
                i += 3;
                while i < b.len() && at(i) != '\'' {
                    i += 1;
                }
                i += 1;
            } else if at(i + 2) == '\'' {
                i += 3;
            } else {
                // a lifetime: its name (`'static`) declares nothing
                i += 1;
                while word(at(i)) {
                    i += 1;
                }
            }
        } else if c == '#' && (at(i + 1) == '[' || (at(i + 1) == '!' && at(i + 2) == '[')) {
            let a: String = b[i..].iter().take(60).filter(|x| !x.is_whitespace()).collect();
            if ["#[test]", "#[cfg(test)]", "#[cfg(all(test", "#[tokio::test"].iter().any(|t| a.starts_with(t)) {
                test_next = Some(round);
            }
            i += if at(i + 1) == '!' { 3 } else { 2 };
            round += 1;
        } else if word(c) && !(i > 0 && word(at(i - 1))) {
            let start = i;
            let mut w = String::new();
            while word(at(i)) {
                w.push(at(i));
                i += 1;
            }
            let pointer = w == "const" && start > 0 && at(start - 1) == '*';
            if matches!(w.as_str(), "fn" | "const" | "static" | "macro_rules" | "mod") && decl.is_none() && !pointer {
                let mut j = i;
                while matches!(at(j), ' ' | '!' | '\n') {
                    j += 1;
                }
                let mut name: String = b[j..].iter().take_while(|x| word(**x)).collect();
                if name == "mut" || name == "_" || name == "unsafe" || name == "fn" || name == "extern" || name == "async" {
                    name.clear(); // `const fn`, `static mut`, `const _`: named by what follows, or not at all
                }
                // a module only says whether its contents are tests; it is never the enclosing item
                if w == "mod" && !name.is_empty() {
                    decl = Some((String::new(), start, round, test_next.is_some()));
                } else if !name.is_empty() {
                    decl = Some((name, start, round, test_next.is_some()));
                }
            }
        } else {
            match c {
                '(' | '[' => round += 1,
                ')' | ']' => round -= 1,
                '{' => {
                    let (n, s, t) = match decl.take() {
                        Some((n, s, r, t)) if r == round => (n, s, t),
                        kept => {
                            decl = kept;
                            (String::new(), usize::MAX, false)
                        }
                    };
                    open.push((n, s, t || test_next.is_some()));
                    test_next = None;
                }
                '}' => {
                    if let Some((_, s, _)) = open.pop() {
                        ends.insert(s, i);
                    }
                    test_next = None;
                }
                ';' | ',' => {
                    if c == ';' && decl.as_ref().is_some_and(|d| d.2 == round) {
                        ends.insert(decl.take().unwrap().1, i);
                    }
                    if test_next == Some(round) && decl.is_none() {
                        test_next = None;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    out.into_iter()
        .map(|(mut s, start)| {
            if let Some(end) = ends.get(&start) {
                s.body = b[start..*end].iter().collect();
            }
            s
        })
        .collect()
}

/// The wanted lines of a pack text (whole-line `#` comments of scripts are not shown to anybody). A phrase broken
/// over two adjacent string pieces of a script is joined.
fn pack_sentences(file: &str, src: &str) -> Vec<Said> {
    let script = [".py", ".sh"].iter().any(|e| file.ends_with(e)) || !file.rsplit('/').next().unwrap_or("").contains('.');
    let lines: Vec<&str> = src.lines().collect();
    let shown = |l: &str| !(script && l.trim_start().starts_with('#'));
    let mut out = vec![];
    for (n, l) in lines.iter().enumerate().filter(|(_, l)| shown(l)) {
        let mut text = fold(l);
        if let Some(next) = lines.get(n + 1).filter(|x| script && shown(x)) {
            let (a, z) = (text.trim_end_matches(['"', '\'']), next.trim_start().trim_start_matches(['f', 'r']).trim_start_matches(['"', '\'']));
            let joined = format!("{a}{z}");
            if a.len() < text.len() && names_the_approval(&joined) && !names_the_approval(&text) && !names_the_approval(next) {
                text = fold(&joined);
            }
        }
        if wanted(file, &text) {
            out.push(Said { file: file.to_string(), item: String::new(), line: n + 1, text, body: String::new() });
        }
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).map(|e| e.unwrap().path()).collect();
    all.sort();
    for p in all {
        if p.is_symlink() {
            continue;
        }
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Every sentence of the tree that names the approval or speaks of what is held on Windows, and how many
/// files were read (Rust, pack).
fn sentences(root: &Path) -> (Vec<Said>, usize, usize) {
    let (mut found, mut rust, mut pack) = (vec![], 0, 0);
    for top in ["src", "src-tauri/src", "cysjavis-pack"] {
        let mut files = vec![];
        walk(&root.join(top), &mut files);
        for p in files {
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            // tests are read by us, not by a user
            if rel.contains("/tests/") || rel.ends_with("_tests.rs") || rel.ends_with("/tests.rs") || rel.contains("/__pycache__/") {
                continue;
            }
            let Ok(src) = String::from_utf8(fs::read(&p).unwrap()) else { continue };
            let said = if top == "cysjavis-pack" {
                pack += 1;
                pack_sentences(&rel, &src)
            } else if rel.ends_with(".rs") {
                rust += 1;
                rust_sentences(&rel, &src)
            } else {
                continue;
            };
            found.extend(said);
        }
    }
    (found, rust, pack)
}

/// Does the item carry the Windows sentence?
fn has_windows_form(body: &str) -> bool {
    body.to_lowercase().contains("windows_repair_truth")
}

fn row_of(root: &Path, s: &Said) -> Option<usize> {
    REVIEWED.iter().position(|Row(file, item, words, _, why)| {
        *file == s.file
            && *item == s.item
            && s.text.contains(words)
            && match why {
                Gated => has_windows_form(&s.body),
                Through(way) => handed_out_by(root, file, item, way),
                _ => true,
            }
    })
}

/// Is the constant handed out only by `way` of its own file, and does `way` hold the Windows form?
fn handed_out_by(root: &Path, file: &str, constant: &str, way: &str) -> bool {
    let src = fs::read_to_string(root.join(file)).unwrap();
    let body = src.split_once(way).map_or("", |(_, rest)| rest.split("\n}\n").next().unwrap_or(""));
    let mut others = vec![];
    walk(&root.join("src"), &mut others);
    walk(&root.join("src-tauri/src"), &mut others);
    let elsewhere = others
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "rs") && !p.ends_with(file) && !p.ends_with("windows_approval_promises_tests.rs"))
        .filter(|p| fs::read_to_string(p).unwrap_or_default().lines().any(|l| l.contains(constant) && !l.trim_start().starts_with("//")))
        .count();
    body.contains(constant) && has_windows_form(body) && elsewhere == 0
}

fn show(s: &Said) -> String {
    let t: String = s.text.chars().take(170).collect();
    format!("{}:{} [{}] {t}", s.file, s.line, s.item)
}

/// The finder on the tree from before the fix (the folder in `CYS_A5795_OLD_TREE`): each text of the list
/// (`CYS_A5795_LISTED`, one `id<TAB>file<TAB>words` a line) must be among the findings.
#[test]
#[ignore = "needs a tree from before the fix: CYS_A5795_OLD_TREE and CYS_A5795_LISTED"]
fn the_old_tree_is_found_by_itself() {
    let root = std::env::var("CYS_A5795_OLD_TREE").expect("CYS_A5795_OLD_TREE");
    let listed = fs::read_to_string(std::env::var("CYS_A5795_LISTED").expect("CYS_A5795_LISTED")).unwrap();
    let (said, rust, pack) = sentences(Path::new(&root));
    let found: Vec<&Said> = said.iter().filter(|s| row_of(Path::new(&root), s).is_none()).collect();
    for s in &found {
        println!("FOUND {}", show(s));
    }
    let (mut rows, mut missed) = (0, vec![]);
    let mut hit: Vec<*const Said> = vec![];
    for l in listed.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        rows += 1;
        match found.iter().find(|s| s.file == f[1] && s.text.contains(&fold(f[2])) && !hit.contains(&(**s as *const Said))) {
            Some(s) => hit.push(*s as *const Said),
            None => missed.push(l),
        }
    }
    println!(
        "a5795 census on the old tree: read {rust} Rust files, {pack} pack files; {} sentences name the approval, {} of them not reviewed; listed {rows}, found {}, missed {}; beyond the list {}",
        said.len(), found.len(), hit.len(), missed.len(), found.len() - hit.len()
    );
    assert!(rows > 0 && missed.is_empty(), "a5795 census: the finder misses {missed:#?}");
}

/// THE census: every sentence has its reviewed row, and every row still has its sentences.
#[test]
fn no_unreviewed_promise_of_the_approval_to_a_windows_user() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (said, rust, pack) = sentences(root);
    let mut used = vec![0usize; REVIEWED.len()];
    let mut wrong = vec![];
    for s in &said {
        match row_of(root, s) {
            Some(r) => used[r] += 1,
            None => wrong.push(show(s)),
        }
    }
    println!("a5795 census: read {rust} Rust files, {pack} pack files; {} sentences, {} not on the reviewed list", said.len(), wrong.len());
    for (Row(file, item, words, n, _), u) in REVIEWED.iter().zip(&used) {
        if n != u {
            wrong.push(format!("reviewed row {file} [{item}] {words:?}: {n} sentences expected, {u} found"));
        }
    }
    assert!(wrong.is_empty(), "a5795 census: {} to review:\n{}", wrong.len(), wrong.join("\n"));
}
