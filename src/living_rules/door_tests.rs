//! R5: the onboarding door, a release gate (LIVING-RULES-PLAN-712 R5; head 712 GO choice A, 2026-12-20). Read and measure only:
//! owner A6064 「온보딩 부분은 자비스의 정체성과 기능 등을 담은 지침들이다. 함부로 손을 대면 안된다. 아주 신중하게 작업을 해야 한다.」
//! Nothing of the onboarding is changed here.
//!
//! TODAY = what "너는 마스터다" hands a master now.
//! - A window that starts as master: what session-start.sh prints (its own lines, the master directive - header first in the base
//!   lane -, soul.md, the pack's memory index), what inject-context.sh leaves out when the rules are given (the core block; the 13b
//!   line in a CEO pack) and the 13b detail its read order names. With the rules given, session-start.sh prints none of it.
//! - A plain cys window: the hooks print the same before and after (no role = not given); the seat reads the master directive and
//!   soul.md by path.
//! NEW = what the living rules hand the same seat: deliver::cut of the shipped defaults (the start, rules-1..4, and the sheets);
//! in a plain window the same two files by path, now the defaults.
//! A TODAY line is FOUND (in the named part, sheet or file) or MISSING. A MISSING line may be dropped only for one of three
//! reasons (door/drops.tsv), and the drop list counts only with the owner's mark (door/owner-mark.txt, checked in the base ledger).
use super::{deliver, release, Files};
use std::collections::{BTreeMap, BTreeSet};

const HOOKS: &str = include_str!("door/hook-lines.txt");
/// what the same start hooks still print at a master window when the rules are given (measured: A5816/r5/capture-given.sh)
const GIVEN: &str = include_str!("door/given-lines.txt");
/// the config template the product seeds into a seat's config folder (src/pack.rs setup_isolated_config_dir), which Claude Code
/// loads there as the user's memory file: every window reads it (head 712, R5: a part; seeded once, never renewed, missing on a
/// hand-made login - a known limit in the cut note)
const TEMPLATE: &str = "CLAUDE.md.template";
const DROPS: &str = include_str!("door/drops.tsv");
const MARK: &str = include_str!("door/owner-mark.txt");
const DUTIES: &str = include_str!("door/missing-duties.tsv");
const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
/// "replaced" (head 712, R5): the new set holds a newer owner rule in place of the old duty; proved like "same", shown first to the owner
const REASONS: [&str; 4] = ["house", "same", "program", "replaced"];
/// The one line a head's named ruling lets pass the duty-word guard as "program"; the guard stays as it is for every other line.
const RULED: [(&str, &str); 1] = [(
    "MASTER 13b DETAIL - the master's 0.15.2 working rules (unit 13b; read by path, never pasted; code points here next to the owner's absolute rules)",
    "head 712, R5: the 13b file's title, a heading that names no duty of its own",
)];
/// words that make a line a duty (something a seat must or must not do): such a line is never dropped as "program"
const DUTY: &[&str] = &["must", "never", "do not", "don't", "always", "forbid", "금지", "하라", "마라", "말라", "해야", "하지 마", "말 것", "않는다"];

#[derive(Clone, Copy, PartialEq)]
enum Window {
    Master,
    Plain,
}
const CASES: [(Window, &str, &str); 4] = [
    (Window::Master, "department", "master window, department lane"),
    (Window::Master, "base", "master window, base lane"),
    (Window::Plain, "department", "plain window, department lane"),
    (Window::Plain, "base", "plain window, base lane"),
];

/// one line as both sides are compared: emphasis, code marks, list or quote marks and a heading's level off, spaces as one
fn norm(line: &str) -> String {
    let t = line.replace("**", "").replace("__", "").replace('`', "");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s = t.as_str();
    loop {
        let was = s;
        for p in ["- ", "* ", "+ ", "> "] {
            s = s.strip_prefix(p).unwrap_or(s);
        }
        // a heading's level: the deliverer sets a section one level deeper in a sheet; the words are what counts
        let h = s.bytes().take_while(|b| *b == b'#').count();
        if h > 0 && s[h..].starts_with(' ') {
            s = &s[h + 1..];
        }
        let d = s.bytes().take_while(u8::is_ascii_digit).count();
        if d > 0 && (s[d..].starts_with(". ") || s[d..].starts_with(") ")) {
            s = &s[d + 2..];
        }
        if s == was {
            return s.trim().to_string();
        }
    }
}
/// the lines that carry words: no empty line, no rule (---, |---|), no fence mark; code lines count
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("```") && !l.trim_start().starts_with("~~~"))
        .map(norm)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .collect()
}
fn pack(rel: &str) -> &'static str {
    crate::pack::PACK_ALL.iter().find(|(p, _)| *p == rel).map(|(_, t)| *t).unwrap_or_else(|| panic!("{rel} is not in the pack"))
}
fn file<'a>(files: &'a Files, rel: &str) -> &'a str {
    files.get(rel).map(String::as_str).unwrap_or_else(|| pack(rel))
}
fn set(defaults: bool, lane: &str) -> Files {
    let mut files = if defaults { release::defaults() } else { release::original() };
    if lane == "base" {
        release::compose(&mut files).unwrap();
    }
    files
}

/// door/hook-lines.txt: the sums of the hooks it was captured from, then the hooks' own lines by source (rules off)
fn hooks() -> (Vec<(String, String)>, Vec<(String, Vec<String>)>) {
    captured(HOOKS)
}
/// door/given-lines.txt: the same hooks with the rules given, in the same form
fn given() -> (Vec<(String, String)>, Vec<(String, Vec<String>)>) {
    captured(GIVEN)
}
fn captured(text: &str) -> (Vec<(String, String)>, Vec<(String, Vec<String>)>) {
    let (mut sums, mut parts) = (vec![], Vec::<(String, Vec<String>)>::new());
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("@sum ") {
            let (p, h) = r.split_once(' ').unwrap();
            sums.push((p.to_string(), h.to_string()));
        } else if let Some(r) = l.strip_prefix("@source ") {
            parts.push((r.to_string(), vec![]));
        } else if !l.starts_with("# ") {
            parts.last_mut().expect("a line before any @source").1.push(l.to_string());
        }
    }
    (sums, parts)
}

/// TODAY: (source, line) in print order; one line once per window and lane
fn today(window: Window, lane: &str) -> Vec<(String, String)> {
    let files = set(false, lane);
    let mut out: Vec<(String, String)> = vec![];
    let mut add = |src: &str, text: &str| {
        for l in lines(text) {
            if !out.iter().any(|(_, o)| *o == l) {
                out.push((src.to_string(), l));
            }
        }
    };
    match window {
        Window::Master => {
            for (src, ls) in hooks().1 {
                if src.contains("CEO pack") && lane != "base" {
                    continue;
                }
                add(&format!("hook {src}"), &ls.join("\n"));
            }
            for rel in [MASTER, "soul.md", "memory/MEMORY.md", "directives/ABSOLUTE_RULES.md", "directives/MASTER_13B_DETAIL.md"] {
                add(rel, file(&files, rel));
            }
        }
        Window::Plain => {
            for rel in [MASTER, "soul.md"] {
                add(rel, file(&files, rel));
            }
        }
    }
    out
}
/// NEW: line -> where it stands (start, sheet <id>, or the file)
fn new(window: Window, lane: &str) -> BTreeMap<String, String> {
    let files = set(true, lane);
    let mut at = BTreeMap::new();
    let mut put = |w: &str, text: &str| {
        for l in lines(text) {
            at.entry(l).or_insert_with(|| w.to_string());
        }
    };
    match window {
        Window::Master => {
            let cut = deliver::cut(&files, "master", lane, &Files::new()).unwrap();
            put("start", &cut.start);
            for s in &cut.sheets {
                put(&format!("sheet {}", s.id), &s.text);
            }
            for (src, ls) in given().1 {
                put(&format!("hook {src}"), &ls.join("\n"));
            }
        }
        Window::Plain => {
            for rel in [MASTER, "soul.md"] {
                put(rel, file(&files, rel));
            }
        }
    }
    put(TEMPLATE, pack(TEMPLATE));
    at
}

struct Row {
    case: &'static str,
    source: String,
    line: String,
    found: Option<String>,
}
fn rows() -> (Vec<Row>, Vec<BTreeMap<String, String>>) {
    let (mut rows, mut news) = (vec![], vec![]);
    for (window, lane, case) in CASES {
        let n = new(window, lane);
        for (source, line) in today(window, lane) {
            let found = n.get(&line).cloned();
            rows.push(Row { case, source, line, found });
        }
        news.push(n);
    }
    (rows, news)
}

/// one named part of the new set that a seat is handed: "start", "sheet <id>" of the master's cut, or a file the living rules
/// hand (one of their own defaults: a role's sheet, soul.md, the owner's words). A file they leave as it was (ABSOLUTE_RULES_FULL.md:
/// "이 파일은 좌석에 붙여 넣지 않는다") is read by path only and is no proof.
/// the files a master's start and sheets are cut from: a line named in one of them must also be in what his cut hands
const OWN: [&str; 4] = [MASTER, "directives/CEO_TEMPLATE.md", "soul.md", "directives/ABSOLUTE_RULES.md"];
/// every line a master gets in a lane with the rules given: his cut (the start and every sheet) and what the start hooks still print
fn handed(lane: &str) -> &'static BTreeSet<String> {
    static CUTS: std::sync::OnceLock<[BTreeSet<String>; 2]> = std::sync::OnceLock::new();
    let all = CUTS.get_or_init(|| {
        ["department", "base"].map(|lane| {
            let cut = deliver::cut(&set(true, lane), "master", lane, &Files::new()).unwrap();
            let mut s: BTreeSet<String> = lines(&cut.start).into_iter().collect();
            cut.sheets.iter().for_each(|x| s.extend(lines(&x.text)));
            given().1.iter().for_each(|(_, ls)| s.extend(lines(&ls.join("\n"))));
            s.extend(lines(pack(TEMPLATE)));
            s
        })
    });
    &all[usize::from(lane == "base")]
}
fn part(lane: &str, w: &str) -> Option<String> {
    let files = set(true, lane);
    if let Some(t) = files.get(w) {
        return (set(false, lane).get(w) != Some(t)).then(|| t.clone());
    }
    if w == TEMPLATE {
        return Some(pack(TEMPLATE).to_string());
    }
    if let Some(src) = w.strip_prefix("hook ") {
        return given().1.into_iter().find(|(s, _)| s == src).map(|(_, ls)| ls.join("\n"));
    }
    let cut = deliver::cut(&files, "master", lane, &Files::new()).unwrap();
    if w == "start" {
        return Some(cut.start);
    }
    let id = w.strip_prefix("sheet ")?;
    cut.sheets.into_iter().find(|s| s.id == id).map(|s| s.text)
}
struct Drop {
    line: String,
    reason: String,
    at: String,
}
/// door/drops.tsv: <line as compared> TAB <house|same|program> TAB <for same: where: the new line of the same duty[ ;; where: line]>
fn drops() -> Vec<Drop> {
    drops_of(DROPS)
}
fn drops_of(text: &str) -> Vec<Drop> {
    text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut c = l.split('\t');
            let (line, reason, at) = (c.next().unwrap_or(""), c.next().unwrap_or(""), c.next().unwrap_or(""));
            Drop { line: norm(line), reason: reason.trim().to_string(), at: at.trim().to_string() }
        })
        .collect()
}
/// door/missing-duties.tsv: a duty with no line in the new set is never dropped; it is listed for the neutral set (head 712, 2026-12-20):
/// <the line as compared> TAB <source> TAB <why it is a duty> TAB <note>
fn duties() -> Vec<(String, String, String)> {
    duties_of(DUTIES)
}
fn duties_of(text: &str) -> Vec<(String, String, String)> {
    text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut c = l.split('\t');
            (norm(c.next().unwrap_or("")), c.next().unwrap_or("").trim().to_string(), c.next().unwrap_or("").trim().to_string())
        })
        .collect()
}
fn duty(line: &str) -> bool {
    let low = line.to_lowercase();
    DUTY.iter().any(|w| low.contains(w))
}

/// the list for the owner (through the head and the CEO): every TODAY line of every case, FOUND where, MISSING, or dropped why
fn list(rows: &[Row]) -> String {
    let mut dropped: BTreeMap<String, String> = drops().into_iter().map(|d| (d.line, d.reason)).collect();
    for (l, _, _) in duties() {
        dropped.insert(l, "duty".into());
    }
    let mut out = String::from("# LIST-DOOR (R5): what \"너는 마스터다\" hands a master today, line by line, against the living rules\n\nWritten by living_rules::door_tests::r5_door_list_and_drops_agree (R5_DOOR_LIST=<file>). Lines as compared: emphasis, code marks, list marks and repeated spaces off.\n\n| case | lines | FOUND | MISSING | dropped: replaced | house | same | program | missing duties | open |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for (_, _, case) in CASES {
        let r: Vec<&Row> = rows.iter().filter(|r| r.case == case).collect();
        let miss: Vec<&&Row> = r.iter().filter(|r| r.found.is_none()).collect();
        let by = |w: &str| miss.iter().filter(|r| dropped.get(&r.line).map(String::as_str) == Some(w)).count();
        let open = miss.iter().filter(|r| !dropped.contains_key(&r.line)).count();
        out.push_str(&format!("| {case} | {} | {} | {} | {} | {} | {} | {} | {} | {open} |\n", r.len(), r.len() - miss.len(), miss.len(), by("replaced"), by("house"), by("same"), by("program"), by("duty")));
    }
    // the owner sees these first (head 712, R5): a duty of today that a newer rule replaced, and a line dropped as our house's
    out.push_str("\n## For the owner first: lines a newer rule replaced, and lines dropped as our house's\n\n| line today | reason | the newer rule, or why |\n|---|---|---|\n");
    for d in drops().into_iter().filter(|d| d.reason == "replaced" || d.reason == "house") {
        out.push_str(&format!("| {} | {} | {} |\n", d.line.replace('|', "\\|"), d.reason, d.at.replace('|', "\\|")));
    }
    for (l, why) in RULED {
        out.push_str(&format!("\nNamed ruling, dropped as \"program\" past the duty-word guard: {l} ({why})\n"));
    }
    for (_, _, case) in CASES {
        out.push_str(&format!("\n## {case}\n\n| # | from | result | line |\n|---|---|---|---|\n"));
        for (i, r) in rows.iter().filter(|r| r.case == case).enumerate() {
            let result = match (&r.found, dropped.get(&r.line)) {
                (Some(w), _) => format!("FOUND {w}"),
                (None, Some(why)) if why == "duty" => "MISSING, a duty (missing-duties.tsv)".to_string(),
                (None, Some(why)) => format!("MISSING, dropped: {why}"),
                (None, None) => "MISSING".to_string(),
            };
            out.push_str(&format!("| {} | {} | {result} | {} |\n", i + 1, r.source, r.line.replace('|', "\\|")));
        }
    }
    out
}

/// A help for the drop list, never a ruling: for each distinct MISSING line, the closest NEW line of its case (character pairs, Dice).
/// Columns: score, cases, where, the missing line, the closest line. Every "same" is read by a person before it is written.
fn near(rows: &[Row], news: &[BTreeMap<String, String>]) -> String {
    fn pairs(s: &str) -> BTreeSet<(char, char)> {
        let c: Vec<char> = s.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
        c.windows(2).map(|w| (w[0], w[1])).collect()
    }
    let mut by: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.found.is_none()) {
        let k = CASES.iter().position(|(_, _, c)| *c == r.case).unwrap();
        let v = by.entry(r.line.as_str()).or_default();
        if !v.contains(&k) {
            v.push(k);
        }
    }
    let cands: Vec<Vec<(&String, &String, BTreeSet<(char, char)>)>> =
        news.iter().map(|n| n.iter().map(|(l, w)| (l, w, pairs(l))).collect()).collect();
    let mut out = vec![];
    for (line, cases) in by {
        let p = pairs(line);
        let best = cases
            .iter()
            .flat_map(|&k| cands[k].iter())
            .map(|(l, w, q)| (2.0 * p.intersection(q).count() as f64 / (p.len() + q.len()).max(1) as f64, *w, *l))
            .fold(None::<(f64, &String, &String)>, |b, x| if b.is_none_or(|b| x.0 > b.0) { Some(x) } else { b });
        let (s, w, l) = best.map_or((0.0, String::new(), String::new()), |(s, w, l)| (s, w.clone(), l.clone()));
        let cs: Vec<String> = cases.iter().map(|k| k.to_string()).collect();
        out.push(format!("{s:.2}\t{}\t{w}\t{line}\t{l}", cs.join(",")));
    }
    out.sort_by(|a, b| b.cmp(a));
    out.join("\n") + "\n"
}

/// the drop list and the duty list against the rows: every rule of head 712's GO and his drop-list order
fn checks(rows: &[Row], drops: &[Drop], duties: &[(String, String, String)]) -> Vec<String> {
    let missing: BTreeSet<&str> = rows.iter().filter(|r| r.found.is_none()).map(|r| r.line.as_str()).collect();
    let mut bad = vec![];
    let mut seen = BTreeSet::new();
    for d in drops {
        if !seen.insert(d.line.clone()) {
            bad.push(format!("dropped twice: {}", d.line));
        }
        if !REASONS.contains(&d.reason.as_str()) {
            bad.push(format!("not one of the reasons ({}): {}", d.reason, d.line));
        }
        if !missing.contains(d.line.as_str()) {
            bad.push(format!("not missing (a stale drop): {}", d.line));
        }
        if d.reason == "program" && duty(&d.line) && !RULED.iter().any(|(l, _)| *l == d.line) {
            bad.push(format!("a duty is never dropped as describing the starting program: {}", d.line));
        }
        if d.reason == "same" || d.reason == "replaced" {
            // the proof (head 712): the part, sheet or file of the new set and the new line of the same duty, by meaning; a line
            // that holds several duties names one new line for each, " ;; " between; a piece the lanes hand in different words
            // names each lane's line, " || " between; each must stand where it is named
            for at in d.at.split(" ;; ").flat_map(|p| p.split(" || ")) {
                let (w, f) = at.split_once(": ").unwrap_or(("", ""));
                let f = norm(f);
                if !["department", "base"].iter().any(|lane| part(lane, w).is_some_and(|t| lines(&t).contains(&f))) {
                    bad.push(format!("'{}' names no new line where it says ({at}): {}", d.reason, d.line));
                }
            }
            // and it reaches him: in each master window where the old line is missing, a line of his own files (or of his start
            // or a sheet) is in what that lane's cut hands; a line of another role's sheet is that role's duty
            for (window, lane, case) in CASES {
                if window != Window::Master || !rows.iter().any(|r| r.case == case && r.line == d.line && r.found.is_none()) {
                    continue;
                }
                for piece in d.at.split(" ;; ") {
                    let his: Vec<String> = piece
                        .split(" || ")
                        .filter_map(|at| at.split_once(": "))
                        .filter(|(w, _)| OWN.contains(w) || *w == "start" || w.starts_with("sheet "))
                        .map(|(_, f)| norm(f))
                        .collect();
                    if !his.is_empty() && !his.iter().any(|f| handed(lane).contains(f)) {
                        bad.push(format!("'{}' line not handed to the master in the {case} ({piece}): {}", d.reason, d.line));
                    }
                }
            }
        }
    }
    let dropped: BTreeSet<&String> = drops.iter().map(|d| &d.line).collect();
    let mut listed = BTreeSet::new();
    for (l, src, why) in duties {
        if !listed.insert(l.clone()) {
            bad.push(format!("a duty listed twice: {l}"));
        }
        if !missing.contains(l.as_str()) {
            bad.push(format!("a listed duty is not missing (stale): {l}"));
        }
        if dropped.contains(l) {
            bad.push(format!("a duty is never dropped: {l}"));
        }
        if src.is_empty() || why.is_empty() {
            bad.push(format!("a listed duty needs its source and why it is a duty: {l}"));
        }
    }
    bad
}

/// Always run: the drop list is about lines that are missing now, with a fixed reason, never a duty as "program", and a "same"
/// names where the line it says again stands. R5_DOOR_LIST=<file> writes the whole list.
#[test]
fn r5_door_list_and_drops_agree() {
    let (rows, news) = rows();
    if let Some(p) = std::env::var_os("R5_DOOR_LIST") {
        std::fs::write(p, list(&rows)).unwrap();
    }
    if let Some(dir) = std::env::var_os("R5_DOOR_NEW") {
        // the parts of the new set a master gets, one file each, to read a line in its place (a help, never a ruling)
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for lane in ["department", "base"] {
            let cut = deliver::cut(&set(true, lane), "master", lane, &Files::new()).unwrap();
            std::fs::write(dir.join(format!("{lane}-start.md")), &cut.start).unwrap();
            for s in &cut.sheets {
                std::fs::write(dir.join(format!("{lane}-sheet-{}.md", s.id.replace('/', "-"))), &s.text).unwrap();
            }
        }
    }
    if let Some(p) = std::env::var_os("R5_DOOR_NEAR") {
        std::fs::write(p, near(&rows, &news)).unwrap();
    }
    if let Some(p) = std::env::var_os("R5_DOOR_DUTIES") {
        let mut out = String::from("# MISSING-DUTIES (R5): duties a master gets today that have no line in the new set\n\nWritten from src/living_rules/door/missing-duties.tsv by living_rules::door_tests (R5_DOOR_DUTIES=<file>). Never dropped: each goes to the neutral set (head 712, 2026-12-20).\n\n| # | source | line | why it is a duty | note |\n|---|---|---|---|---|\n");
        for (i, l) in DUTIES.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).enumerate() {
            let c: Vec<&str> = l.split('\t').map(|c| c.trim()).collect();
            let g = |k: usize| c.get(k).copied().unwrap_or("").replace('|', "\\|");
            out.push_str(&format!("| {} | {} | {} | {} | {} |\n", i + 1, g(1), g(0), g(2), g(3)));
        }
        std::fs::write(p, out).unwrap();
    }
    let bad = checks(&rows, &drops(), &duties());
    for (_, _, case) in CASES {
        let n = rows.iter().filter(|r| r.case == case).count();
        let m = rows.iter().filter(|r| r.case == case && r.found.is_none()).count();
        eprintln!("R5 door, {case}: {n} lines, {} found, {m} missing", n - m);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Always run, the control of the checks above: a right row passes, and each kind of wrong row is refused for its own reason.
#[test]
fn r5_door_checks_refuse_each_wrong_row() {
    let (rows, _) = rows();
    let gone = |s: &str| rows.iter().find(|r| r.found.is_none() && r.line.starts_with(s)).map(|r| r.line.clone()).unwrap();
    let (twin, bg) = (gone("4.3 The same duty also runs as Python code"), gone("(4) Background only"));
    let found = rows.iter().find(|r| r.found.is_some()).unwrap().line.clone();
    let sheet = "directives/OVERSEER_DIRECTIVE.md";
    let o3 = part("department", sheet).unwrap();
    let o3 = o3.lines().find(|l| l.contains("Doubled by code")).unwrap().to_string();
    let one = |line: &str, reason: &str, at: &str| checks(&rows, &drops_of(&format!("{line}\t{reason}\t{at}\n")), &[]);
    // right: a line of the supervisor's own sheet (a file the living rules hand)
    assert_eq!(one(&twin, "same", &format!("{sheet}: {o3}")), Vec::<String>::new());
    // the first finding names the fault (a line that stands nowhere is, besides, handed nowhere)
    let refused = |bad: Vec<String>, why: &str| assert!(bad.first().is_some_and(|b| b.starts_with(why)), "{why}: {bad:?}");
    // wrong: the full text is read by path only, never handed (no proof); a new line that is not there; no part named
    refused(one(&twin, "same", "directives/ABSOLUTE_RULES_FULL.md: ### 4.7"), "'same' names no new line");
    refused(one(&twin, "same", &format!("{sheet}: a line the sheet does not hold")), "'same' names no new line");
    refused(one(&twin, "same", ""), "'same' names no new line");
    refused(one(&twin, "same", &format!("{sheet}: {o3} ;; start: no such line")), "'same' names no new line");
    // wrong: a line of the master's own files that his cut does not hand (where there is one)
    let ma = part("department", MASTER).unwrap();
    let unhanded = lines(&ma).into_iter().find(|l| !handed("department").contains(l) && !handed("base").contains(l));
    eprintln!("R5 control: a master-file line no cut hands: {unhanded:?}");
    if let Some(l) = unhanded {
        let bad = one(&twin, "same", &format!("{MASTER}: {l}"));
        assert!(bad.len() == 2 && bad.iter().all(|b| b.starts_with("'same' line not handed to the master")), "{bad:?}");
    }
    // wrong: a duty as "program"; a fourth reason; a line that is FOUND
    refused(one(&bg, "program", ""), "a duty is never dropped as describing the starting program");
    refused(one(&twin, "older", ""), "not one of the reasons");
    refused(one(&found, "program", ""), "not missing");
    // "replaced" needs its newer rule like "same"; the head's named ruling lets its one line pass as "program", and only it
    refused(one(&twin, "replaced", ""), "'replaced' names no new line");
    refused(one(&twin, "replaced", &format!("{sheet}: a line the sheet does not hold")), "'replaced' names no new line");
    assert_eq!(one(&twin, "replaced", &format!("{sheet}: {o3}")), Vec::<String>::new());
    if rows.iter().any(|r| r.found.is_none() && r.line == RULED[0].0) {
        assert_eq!(one(RULED[0].0, "program", ""), Vec::<String>::new(), "the named ruling");
    }
    // wrong: twice; a duty both dropped and listed; a listed duty without its why; a listed duty that is FOUND
    refused(checks(&rows, &drops_of(&format!("{twin}\tprogram\t\n{twin}\tprogram\t\n")), &[]), "dropped twice");
    let both = checks(&rows, &drops_of(&format!("{twin}\tprogram\t\n")), &duties_of(&format!("{twin}\tsource\twhy\tnote\n")));
    refused(both, "a duty is never dropped");
    refused(checks(&rows, &[], &duties_of(&format!("{twin}\tsource\t\tnote\n"))), "a listed duty needs");
    refused(checks(&rows, &[], &duties_of(&format!("{found}\tsource\twhy\tnote\n"))), "a listed duty is not missing");
}

/// Always run: the hooks' own lines were captured from the hooks as they are; a changed hook needs a new capture.
#[test]
fn r5_door_hooks_are_the_captured_ones() {
    for ((sums, parts), name, script) in [(hooks(), "hook-lines.txt", "capture-door.sh"), (given(), "given-lines.txt", "capture-given.sh")] {
        assert_eq!(sums.len(), 3, "door/{name} names three hooks");
        assert!(parts.iter().all(|(_, l)| !l.is_empty()), "an empty source in door/{name}");
        for (rel, sum) in sums {
            assert_eq!(crate::pack::content_hash_pub(pack(&rel)), sum, "{rel} changed since the capture: run A5816/r5/{script} again and renew door/{name}");
        }
    }
}

/// The order and the item number of a mark line `O-<id>.<item>`.
fn mark_ref(order: &str) -> Result<(&str, u64), String> {
    let no = || format!("not an open item typed by the owner ({order}): wanted is O-<id>.<item>");
    let (oid, n) = order.rsplit_once('.').filter(|(o, _)| o.starts_with("O-")).ok_or_else(no)?;
    Ok((oid, n.parse().map_err(|_| no())?))
}

/// The text of the item `order` names, from the base ledger's answer to `open <oid> --no-ingest --json`: only an item the owner
/// TYPED and that is still open; a pasted or closed item, or one the answer does not hold, is no mark.
fn typed_open_item(answer: &serde_json::Value, order: &str) -> Result<String, String> {
    let no = |w: &str| format!("not an open item typed by the owner ({order}): {w}");
    let (oid, n) = mark_ref(order)?;
    let orders: Vec<&serde_json::Value> = match answer {
        serde_json::Value::Array(v) => v.iter().collect(),
        x => vec![x],
    };
    let item = orders
        .into_iter()
        .filter(|x| x["oid"].as_str() == Some(oid))
        .filter_map(|x| x["items"].as_array())
        .flatten()
        .find(|i| i["n"].as_u64() == Some(n))
        .ok_or_else(|| no("not in the ledger, or closed"))?;
    if item["origin"].as_str() == Some("typed") && item["state"].as_str() == Some("open") {
        Ok(item["text"].as_str().unwrap_or("").to_string())
    } else {
        Err(no("pasted or closed"))
    }
}

/// Does the owner's typed text name the drop list whose sha256 is `sum`? One word of it (letters and digits between other signs) is
/// the sum's first 12 hex characters or more of its start, in any case (head 712, R5: nobody types 64; the whole sum still counts).
fn mark_names_the_list(text: &str, sum: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| (12..=sum.len()).contains(&w.len()) && w.chars().all(|c| c.is_ascii_hexdigit()) && sum.starts_with(&w.to_ascii_lowercase()))
}

/// The owner's mark, judged on a ledger answer: his typed, open item names the drop list.
fn owner_mark(answer: &serde_json::Value, order: &str, sum: &str) -> Result<(), String> {
    let text = typed_open_item(answer, order)?;
    if mark_names_the_list(&text, sum) {
        Ok(())
    } else {
        Err(format!("the owner's item {order} does not name the drop list: its first 12 hex characters are {} (sha256 {sum})", &sum[..12.min(sum.len())]))
    }
}

/// The mark line of door/owner-mark.txt (its first line that starts with `O-`):
/// (a) `O-<id>.<item>` - the owner's typed base-ledger item that names the drop list itself (above);
/// (b) `O-<id>.<item> delegation base` or `O-<id> delegation dept-<n>` - an order by which the owner handed the confirmation to the
///     head (head 712, 12-20, under owner order O-20261221T030327Z-947ba2f377): judged by `delegation` below.
#[derive(Debug, PartialEq)]
enum Mark {
    Typed(String),
    Delegation { order: String, ledger: String },
}

fn mark_line(mark: &str) -> Result<Mark, String> {
    let line = mark.lines().map(str::trim).find(|l| l.starts_with("O-")).ok_or("no owner mark: door/owner-mark.txt names no O-<id>")?;
    let lane = |l: &str| l.strip_prefix("dept-").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    match line.split_whitespace().collect::<Vec<_>>().as_slice() {
        [o] => Ok(Mark::Typed(o.to_string())),
        [o, "delegation", "base"] if mark_ref(o).is_ok() => Ok(Mark::Delegation { order: o.to_string(), ledger: "base".into() }),
        [o, "delegation", l] if lane(l) && !o.contains('.') => Ok(Mark::Delegation { order: o.to_string(), ledger: l.to_string() }),
        _ => Err(format!("a mark line is `O-<id>.<item>`, `O-<id>.<item> delegation base` or `O-<id> delegation dept-<n>`: {line}")),
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` (UTC; such times compare as text).
fn utc(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let digits = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
    (b.len() == 20 && digits.iter().all(|&i| b[i].is_ascii_digit()) && [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':'), (19, b'Z')].iter().all(|&(i, c)| b[i] == c))
        .then(|| s.to_string())
}

/// The time in an order id `O-YYYYMMDDTHHMMSSZ-<hex>` (the base ledger stamps its orders so), as `utc` writes it.
fn oid_time(oid: &str) -> Result<String, String> {
    let t = oid.strip_prefix("O-").and_then(|r| r.get(..16)).filter(|_| oid.as_bytes().get(18) == Some(&b'-'));
    t.and_then(|t| utc(&format!("{}-{}-{}T{}:{}:{}Z", &t[..4], &t[4..6], &t[6..8], &t[9..11], &t[11..13], &t[13..15])).filter(|_| &t[8..9] == "T" && t.ends_with('Z')))
        .ok_or_else(|| format!("no time in the order id {oid}"))
}

/// The lane ledger's answer to `javis_open_orders.py show <oid>`: its first line `<oid> <state> from <seat> at <utc>, <door>,
/// received <n>x`. Only an order the owner TYPED (door `typed`; `queued` is a message a seat sent - the head's, the CEO's) and still
/// open counts; its time is the ledger's own.
fn lane_order(show: &str, oid: &str) -> Result<String, String> {
    let no = |w: &str| format!("not an open order typed by the owner ({oid}): {w}");
    let first = show.lines().next().unwrap_or("");
    let rest = first.strip_prefix(oid).and_then(|r| r.strip_prefix(' ')).ok_or_else(|| no("the ledger does not hold it"))?;
    let (state, rest) = rest.split_once(" from ").ok_or_else(|| no("no state"))?;
    let (_, rest) = rest.split_once(" at ").ok_or_else(|| no("no time"))?;
    let mut f = rest.split(", ");
    let at = f.next().and_then(utc).ok_or_else(|| no("no time"))?;
    let door = f.next().unwrap_or("");
    if state == "open" && door == "typed" {
        Ok(at)
    } else {
        Err(no(&format!("{state}, {door}")))
    }
}

/// (b) the owner's delegation, judged: `typed_at` = the time of the owner's typed, open order (from its ledger), newer than `page` =
/// when the drop list was written (the author time of door/drops.tsv's last change: the owner page was sent after it), and the head's
/// confirmation line in door/owner-mark.txt, `confirmed by head <seat> under <oid>: drops.tsv sha256 <sha256>`, naming that order and
/// the drop list's WHOLE sha256. A head or CEO entry alone never opens the gate: without the owner's typed order there is no mark.
fn delegation(typed_at: Result<String, String>, page: &str, mark: &str, oid: &str, sum: &str) -> Result<(), String> {
    let at = typed_at?;
    if at.as_str() <= page {
        return Err(format!("the owner's order {oid} ({at}) is not newer than the drop list ({page}): a delegation counts only typed after the owner page"));
    }
    let named = |l: &&str| l.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').any(|w| w == oid) && l.split_whitespace().any(|w| w.eq_ignore_ascii_case(sum));
    if mark.lines().map(str::trim).filter(|l| l.starts_with("confirmed by head ")).any(|l| named(&l)) {
        Ok(())
    } else {
        Err(format!("no line `confirmed by head <seat> under {oid}: drops.tsv sha256 {sum}` in door/owner-mark.txt"))
    }
}

/// When the drop list was written: the author time of door/drops.tsv's last change (a cherry-pick keeps it), as `utc` writes it.
#[cfg(unix)]
fn drops_written() -> Result<String, String> {
    let o = std::process::Command::new("git")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("TZ", "UTC")
        .args(["log", "-1", "--format=%ad", "--date=format-local:%Y-%m-%dT%H:%M:%SZ", "--", "src/living_rules/door/drops.tsv"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("not measured: git log of door/drops.tsv: {e}"))?;
    utc(String::from_utf8_lossy(&o.stdout).trim()).ok_or_else(|| format!("not measured: git gave no time for door/drops.tsv (exit {:?})", o.status.code()))
}

/// The lane ledger's answer about an order, asked from its own tool (`javis_open_orders.py show <oid>`) in the lane's pack
/// `~/.cys/pack-dept-<lane>`, the home found as `owner_ledger` finds it.
#[cfg(unix)]
fn lane_show(lane: &str, oid: &str) -> Result<String, String> {
    let pack = std::path::Path::new(&account_home()?).join(format!(".cys/pack-dept-{lane}"));
    let o = crate::python_command("/usr/bin/python3")
        .args(["-I", "-B"])
        .arg(pack.join("bin/javis_open_orders.py"))
        .arg("--pack")
        .arg(&pack)
        .args(["show", oid])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("not an open order typed by the owner ({oid}): {e}"))?;
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The account's home from the user database, not from HOME.
#[cfg(unix)]
fn account_home() -> Result<String, String> {
    // SAFETY: getpwuid returns a pointer into static storage or null; it is read at once and not kept.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return Err("no home in the user database".to_string());
        }
        Ok(std::ffi::CStr::from_ptr((*pw).pw_dir).to_string_lossy().into_owned())
    }
}

/// The base ledger's answer about the order of an item, asked from its own tool, as safe-remove asks it (CEO A5816 disk orders).
/// The base pack is found from the account's home in the user database, not from HOME.
#[cfg(unix)]
fn owner_ledger(order: &str) -> Result<serde_json::Value, String> {
    let no = |w: &str| format!("not an open item typed by the owner ({order}): {w}");
    let (oid, _) = mark_ref(order)?;
    // SAFETY: getpwuid returns a pointer into static storage or null; it is read at once and not kept.
    let home = unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return Err(no("no home in the user database"));
        }
        std::ffi::CStr::from_ptr((*pw).pw_dir).to_string_lossy().into_owned()
    };
    let base = std::path::Path::new(&home).join(".cys/pack");
    // through the sealed factory (no bytecode beside the pack's scripts), as tests::bundled_python_spawn_sites_are_enumerated_and_sealed wants
    let o = crate::python_command("/usr/bin/python3")
        .args(["-I", "-B"])
        .arg(base.join("bin/javis_owner_orders.py"))
        .arg("--pack")
        .arg(&base)
        .args(["open", oid, "--no-ingest", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| no(&e.to_string()))?;
    serde_json::from_slice(&o.stdout).map_err(|_| no("the ledger gave no answer"))
}

/// The ledger answer of the base tool's `open <oid> --no-ingest --json` (one order), for a test ledger.
fn test_ledger(oid: &str, items: &[(u64, &str, &str, &str)]) -> serde_json::Value {
    let items: Vec<serde_json::Value> = items
        .iter()
        .map(|(n, text, state, origin)| {
            serde_json::json!({"n": n, "text": text, "state": state, "scoped": false, "scope_kind": null, "mood": "order", "origin": origin})
        })
        .collect();
    serde_json::json!({"oid": oid, "context": "owner", "scope": "base", "drift": false, "items": items})
}

/// Head 712, R5: nobody types 64 hex characters, and a pasted line may be booked as pasted and refused - the owner's TYPED item
/// names the drop list by the first 12 hex characters of its sha256 (any case, as one word); 11, or a wrong one, is no mark.
#[test]
fn r5_owner_mark_is_the_first_12_hex_of_the_sum_typed_as_one_word() {
    let sum = crate::pack::content_hash_pub("a drop list");
    let (p12, p11) = (&sum[..12], &sum[..11]);
    let mut wrong = p12.to_string();
    wrong.replace_range(11.., if p12.ends_with('0') { "1" } else { "0" });
    let o = "O-20261220T235900Z-0123456789";
    let mark = |text: &str, state: &str, origin: &str| owner_mark(&test_ledger(o, &[(1, "다른 항목", "open", "typed"), (2, text, state, origin)]), &format!("{o}.2"), &sum);
    for (text, why) in [
        (format!("드롭 목록 승인 {p12}"), "the first 12"),
        (format!("승인: {}.", p12.to_ascii_uppercase()), "the first 12 in capitals"),
        (format!("{sum} 승인"), "the whole sum"),
    ] {
        assert_eq!(mark(&text, "open", "typed"), Ok(()), "{why} is the owner's mark: {text}");
    }
    for (text, why) in [
        (format!("승인 {p11}"), "11 characters"),
        (format!("승인 {wrong}"), "a wrong 12th character"),
        (format!("승인 x{p12}"), "not one word"),
        (format!("승인 {p12}{}", if &sum[12..13] == "0" { "1" } else { "0" }), "a word longer than the 12 that is no start of the sum"),
        ("승인".to_string(), "no characters"),
    ] {
        assert!(mark(&text, "open", "typed").is_err(), "{why} is no mark: {text}");
    }
    let right = format!("승인 {p12}");
    assert!(mark(&right, "open", "pasted").is_err(), "a pasted item is no mark");
    assert!(mark(&right, "done", "typed").is_err(), "a closed item is no mark");
    assert!(owner_mark(&test_ledger(o, &[(2, &right, "open", "typed")]), &format!("{o}.3"), &sum).is_err(), "an item the ledger does not hold");
    assert!(owner_mark(&test_ledger("O-20261220T235900Z-other", &[(2, &right, "open", "typed")]), &format!("{o}.2"), &sum).is_err(), "another order");
}

/// Head 712, 12-20 (owner order O-20261221T030327Z-947ba2f377 handed the owner's R5 confirmations to the head): the mark may be the
/// owner's DELEGATION - his typed order (lane ledger or base ledger), newer than the drop list, with the head's line naming that order
/// and the whole sha256. Red stay: a head or CEO entry alone, an order not typed by the owner, a typed order older than the page, a
/// wrong sha.
#[test]
fn r5_owner_mark_may_be_the_owners_typed_delegation_with_the_heads_confirmation() {
    let sum = crate::pack::content_hash_pub("a drop list");
    let other = crate::pack::content_hash_pub("another drop list");
    let o = "O-20261221T030327Z-947ba2f377";
    let page = "2026-12-20T23:49:34Z";
    let show = |state: &str, at: &str, door: &str| format!("{o} {state} from master at {at}, {door}, received 1x\n§1   (the owner's words)\n");
    let confirm = |oid: &str, s: &str| format!("{o} delegation dept-5\nconfirmed by head 712 under {oid}: drops.tsv sha256 {s}\n");
    let judge = |show: &str, mark: &str| delegation(lane_order(show, o), page, mark, o, &sum);
    let now = "2026-12-21T03:03:27Z";
    assert_eq!(judge(&show("open", now, "typed"), &confirm(o, &sum)), Ok(()), "the owner's typed order after the page, the head's line with the whole sum");
    // a head or CEO entry alone
    assert!(judge(&show("open", now, "queued"), &confirm(o, &sum)).is_err(), "a queued entry is a seat's message (head, CEO)");
    assert!(judge(&format!("{o}: no such order\n"), &confirm(o, &sum)).is_err(), "the head's line with no order in the ledger");
    assert!(mark_line(&format!("confirmed by head 712 under {o}: drops.tsv sha256 {sum}\n")).is_err(), "the head's line alone names no order");
    // an order not typed by the owner, or no longer open
    assert!(judge(&show("open", now, "pasted"), &confirm(o, &sum)).is_err(), "not typed");
    assert!(judge(&show("closed", now, "typed"), &confirm(o, &sum)).is_err(), "closed");
    // a typed order older than the page, or as old
    assert!(judge(&show("open", "2026-12-20T23:49:33Z", "typed"), &confirm(o, &sum)).is_err(), "older than the page");
    assert!(judge(&show("open", page, "typed"), &confirm(o, &sum)).is_err(), "as old as the page");
    // a wrong sha, a prefix only, another order named, no line of the head
    assert!(judge(&show("open", now, "typed"), &confirm(o, &other)).is_err(), "a wrong sha");
    assert!(judge(&show("open", now, "typed"), &confirm(o, &sum[..12])).is_err(), "a prefix is no confirmation");
    assert!(judge(&show("open", now, "typed"), &confirm("O-20261221T030328Z-947ba2f378", &sum)).is_err(), "the head's line names another order");
    assert!(judge(&show("open", now, "typed"), &format!("{o} delegation dept-5\n")).is_err(), "no line of the head");
    // the answer of another order, no time
    assert!(judge(&show("open", now, "typed").replace(o, "O-20261221T030327Z-aaaaaaaaaa"), &confirm(o, &sum)).is_err(), "another order's answer");
    assert!(judge(&show("open", "yesterday", "typed"), &confirm(o, &sum)).is_err(), "no time");
    // (b) from the base ledger: the owner's typed open item; its time is its order's
    let item = format!("{o}.1");
    let base_at = |answer: &serde_json::Value, oid: &str| typed_open_item(answer, &format!("{oid}.1")).and_then(|_| oid_time(oid));
    let yes = test_ledger(o, &[(1, "(the owner's words)", "open", "typed")]);
    assert_eq!(delegation(base_at(&yes, o), page, &confirm(o, &sum), o, &sum), Ok(()), "the base ledger's typed item");
    assert!(delegation(base_at(&test_ledger(o, &[(1, "x", "open", "pasted")]), o), page, &confirm(o, &sum), o, &sum).is_err(), "base: pasted");
    let old = "O-20261220T120000Z-0123456789";
    assert!(delegation(base_at(&test_ledger(old, &[(1, "x", "open", "typed")]), old), page, &confirm(old, &sum), old, &sum).is_err(), "base: older than the page");
    // the mark lines
    assert_eq!(mark_line(&format!("# a note\n{item}\n")), Ok(Mark::Typed(item.clone())));
    assert_eq!(mark_line(&format!("{o} delegation dept-5\n")), Ok(Mark::Delegation { order: o.into(), ledger: "dept-5".into() }));
    assert_eq!(mark_line(&format!("{item} delegation base\n")), Ok(Mark::Delegation { order: item.clone(), ledger: "base".into() }));
    for bad in [format!("{o} delegation"), format!("{o} delegation base"), format!("{item} delegation dept-5"), format!("{o} delegation ../x"), format!("{o} delegation dept-")] {
        assert!(mark_line(&bad).is_err(), "no mark line: {bad}");
    }
    assert_eq!(oid_time(o), Ok(now.to_string()));
    assert!(oid_time("O-2026122T030327Z-947ba2f377").is_err() && utc("2026-12-21 03:03:27Z").is_none());
}

/// The release gate: run at the cut, on the release machine. Red while one door line is missing and not dropped, or while the owner
/// has not marked the drop list: an open item he typed in the base ledger whose text names the first 12 hex characters of door/drops.tsv's sha256.
#[test]
#[ignore = "R5 release gate: run at the cut with --ignored; red until every door line is found or dropped and the owner marked the drop list"]
fn r5_release_gate_every_door_line_found_or_dropped_with_the_owners_mark() {
    let (rows, _) = rows();
    let dropped: BTreeSet<String> = drops().into_iter().map(|d| d.line).collect();
    let open = rows.iter().filter(|r| r.found.is_none() && !dropped.contains(&r.line)).count();
    assert_eq!(open, 0, "{open} door lines are missing and not dropped (R5_DOOR_LIST=<file> writes the list)");
    let sum = crate::pack::content_hash_pub(DROPS);
    let mark = mark_line(MARK).unwrap_or_else(|e| panic!("{e} (drop list: first 12 hex characters {}, sha256 {sum})", &sum[..12]));
    #[cfg(unix)]
    match &mark {
        Mark::Typed(order) => {
            let answer = owner_ledger(order).unwrap_or_else(|e| panic!("{e}"));
            owner_mark(&answer, order, &sum).unwrap_or_else(|e| panic!("{e}"));
        }
        Mark::Delegation { order, ledger } => {
            let page = drops_written().unwrap_or_else(|e| panic!("{e}"));
            let (oid, at) = if ledger == "base" {
                let oid = mark_ref(order).unwrap_or_else(|e| panic!("{e}")).0;
                (oid, owner_ledger(order).and_then(|a| typed_open_item(&a, order)).and_then(|_| oid_time(oid)))
            } else {
                (order.as_str(), lane_show(ledger, order).and_then(|s| lane_order(&s, order)))
            };
            delegation(at, &page, MARK, oid, &sum).unwrap_or_else(|e| panic!("{e}"));
        }
    }
    #[cfg(not(unix))]
    panic!("not measured: the ledgers are read on the release machine only ({mark:?}, {sum})");
}

/// The note fault (A6063, proven 8 of 8): a handled start (exit 6, or 3 = held back) writes its note to `<input>.note`, and
/// role-bootstrap.sh deletes the input and ends without showing that note, so the seat starts the program a second time.
/// The cure is PLANNED only (A5816/r5/PLAN-R5-719.md): the handled branch shows the note's line. Nothing built before the owner's word.
#[test]
#[ignore = "R5 note fault: cure planned, not built before the owner's word (A6064); red until a handled start shows its note"]
fn r5_note_fault_a_handled_start_shows_its_note() {
    let hook = pack("hooks/role-bootstrap.sh");
    let arms: Vec<&str> = hook.match_indices("6|3)").map(|(i, _)| &hook[i..i + hook[i..].find(";;").unwrap_or(hook.len() - i)]).collect();
    assert_eq!(arms.len(), 2, "the two handled branches moved: {arms:?}");
    for arm in arms {
        let shows = arm.contains("$IN.note") && ["cat ", "printf", "echo"].iter().any(|w| arm.contains(w));
        assert!(shows, "a handled start deletes its input and shows no note: {arm}");
    }
}

/// Always run (head 712, R5): a seat with the rules given also has the config template the product seeds; on a role declaration it says to read
/// the directive file and soul.md ("읽고 각성한다"). The given start must say that its numbered parts stand for those files, so that one rule
/// text reaches the seat, not the parts and the files' older text beside them.
#[test]
fn r5_given_start_says_its_parts_stand_for_the_files() {
    assert!(pack(TEMPLATE).contains("읽고 각성한다"), "the config template no longer tells a seat to read the files: this test has lost its cause");
    let (_, parts) = given();
    let start = parts.iter().find(|(s, _)| s.starts_with("session-start.sh")).map(|(_, l)| l.join("\n")).unwrap_or_default();
    assert!(
        start.lines().any(|l| l.contains("이 조각이 그 파일들을 대신한다") && l.contains("CLAUDE.md")),
        "the given start does not say that its parts stand for the files the config template names:\n{start}"
    );
}
