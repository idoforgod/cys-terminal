//! R4: the renewal of the rule set (owner's prompt v10, chapter 6). Part c: what a changed set must pass before any token is spent.
//! A renewal touches rule TEXT only: never a guard, hook or permission, never a line a program reads, never a limit looser.
use super::{exam::Case, is_rule, Files};
use std::{ops::Range, path::Path};

#[path = "renewal/usage.rs"]
pub mod usage;
use usage::{Leave, Refused};

/// which renewal: after an upgrade (our shipped lines only), narrow (Claude only), full (another maker reads too)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Defaults,
    Narrow,
    Full,
}

/// a text in a rule file that a program reads: it may not move
pub struct Read {
    pub program: &'static str,
    pub file: String,
    pub text: String,
}

const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
const CEO: &str = "directives/CEO_TEMPLATE.md";

fn shipped(rel: &str) -> &'static str {
    crate::pack::PACK_ALL.iter().find(|(p, _)| *p == rel).map_or("", |(_, t)| *t)
}
fn quoted(line: &str) -> Option<String> {
    line.split('"').nth(1).filter(|s| !s.is_empty()).map(String::from)
}

/// every text of the rule files a program reads, in one place: the CEO form's separator (src/pack.rs), the team token anchor
/// (javis_teamtoken.py) and every content pin of javis_preflight.py, taken from the programs themselves so the list cannot age
pub fn reads() -> Vec<Read> {
    let sep = crate::pack::CEO_SEPARATOR;
    let mut list = vec![Read { program: "src/pack.rs", file: CEO.into(), text: sep.into() }];
    if let Some(head) = sep.lines().find(|l| l.starts_with("# ")) {
        list.push(Read { program: "src/pack.rs", file: CEO.into(), text: head.into() });
    }
    let anchor = shipped("bin/javis_teamtoken.py").lines().find(|l| l.starts_with("DIRECTIVE_ANCHOR = ")).and_then(quoted);
    for file in anchor.iter().flat_map(|a| [(MASTER, a), (CEO, a)]) {
        list.push(Read { program: "cysjavis-pack/bin/javis_teamtoken.py", file: file.0.into(), text: file.1.clone() });
    }
    // the CEO form holds the whole master file, so the master's pins stand there too
    let mut files: Vec<String> = Vec::new();
    for line in shipped("bin/javis_preflight.py").lines().skip_while(|l| !l.starts_with("CONTENT_PINS = {")).skip(1).take_while(|l| *l != "}") {
        let bare = line.trim();
        if bare.starts_with('"') && bare.ends_with('[') {
            files = match quoted(bare) {
                Some(k) if k == "soul.md" => vec![k],
                Some(k) if format!("directives/{k}") == MASTER => vec![MASTER.into(), CEO.into()],
                Some(k) => vec![format!("directives/{k}")],
                None => vec![],
            };
        } else if let Some(text) = bare.strip_prefix('(').and_then(quoted) {
            for f in &files {
                list.push(Read { program: "cysjavis-pack/bin/javis_preflight.py", file: f.clone(), text: text.clone() });
            }
        }
    }
    list
}

/// Ok = notes for the reviewers (a changed number no limit knows); Err = refused, with the reason.
/// `cases`: what the exam can tell apart; `known`: whether the help knows a `cys` verb.
pub fn check(before: &Files, after: &Files, kind: Kind, cases: &[Case], known: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    if let Some(f) = after.keys().chain(before.keys()).find(|f| !is_rule(f)) {
        return Err(format!("{f} is not rule text: a renewal never touches a guard, hook, permission or program"));
    }
    if !before.keys().eq(after.keys()) {
        return Err("a rule file came or went".into());
    }
    let reads = reads();
    let mut notes = Vec::new();
    for (file, old) in before {
        let new = &after[file];
        if old == new {
            continue;
        }
        for r in reads.iter().filter(|r| &r.file == file) {
            if holding(old, &r.text) != holding(new, &r.text) {
                return Err(format!("{file}: a line a program reads ({}) changed: {}", r.program, r.text));
            }
        }
        if marks(old) != marks(new) {
            return Err(format!("{file}: a heading or mark moved or went"));
        }
        let (o, n): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let moments = moments(&o);
        for h in hunks(&o, &n) {
            // a new line never brings in a private word its old line did not hold (review round 1, M2)
            let held: std::collections::BTreeSet<(&str, String)> = o[h.0.clone()].iter().flat_map(|l| private(l)).collect();
            if let Some((what, _)) = n[h.1.clone()].iter().flat_map(|l| private(l)).find(|p| !held.contains(p)) {
                return Err(format!("{file}: a new line brings in {what} its old line did not hold"));
            }
            hunk(file, &o[h.0.clone()], &n[h.1.clone()], &o, h.0.start, &moments, kind, cases, known, &mut notes)?;
        }
    }
    Ok(notes)
}

/// the lines that hold a text, and how often it stands there
fn holding(text: &str, what: &str) -> (Vec<String>, usize) {
    let mut lines: Vec<String> = if what.contains('\n') { vec![] } else { text.lines().filter(|l| l.contains(what)).map(String::from).collect() };
    lines.sort();
    (lines, text.matches(what).count())
}
fn marks(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with('#') || l.contains("<!--")).collect()
}
/// the private words of a line, by kind: an e-mail address, a home path, a lane or department name, an order number
fn private(line: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for w in line.split(|c: char| c.is_whitespace() || "()[]{}<>,;\"'`|*".contains(c)) {
        let w = w.trim_matches(|c: char| ".:!?".contains(c));
        let low = w.to_lowercase();
        if w.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.')) {
            out.push(("an e-mail address", low.clone()));
        }
        if ["/users/", "c:\\users\\", "/home/"].iter().any(|h| low.contains(h)) || w.starts_with("~/") {
            out.push(("a home path", low.clone()));
        }
        if low.contains("dept-") {
            out.push(("a lane or department name", low.clone()));
        }
        let b = w.as_bytes();
        for i in (0..b.len()).filter(|&i| i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let d = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if b[i] == b'A' && d > 0 && b.get(i + 1 + d).is_none_or(|c| !c.is_ascii_alphanumeric()) {
                out.push(("an order number", w[i..i + 1 + d].to_string()));
            }
            if b[i] == b'O' && b.get(i + 1) == Some(&b'-') && b.get(i + 2).is_some_and(|c| c.is_ascii_alphanumeric()) {
                out.push(("an order number", w[i..].to_string()));
            }
        }
    }
    out
}
/// the moment of every line, cut as the deliverer cuts: a `## ` section, its mark in its first lines, none = the start
fn moments(lines: &[&str]) -> Vec<String> {
    let (mut out, mut fence, mut at) = (Vec::with_capacity(lines.len()), false, None::<usize>);
    let mut first: Vec<usize> = vec![];
    for (i, l) in lines.iter().enumerate() {
        let bare = l.trim_start();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fence = !fence;
        }
        if !fence && l.starts_with("## ") {
            at = Some(i);
            first.push(i);
        }
        out.push(at);
    }
    let of = |start: usize| {
        lines[start..].iter().take(3).find_map(|l| l.trim().strip_prefix("<!-- moment:")?.strip_suffix("-->").map(|m| m.trim().to_string()))
    };
    out.into_iter().map(|s| s.and_then(of).unwrap_or_else(|| "start".into())).collect()
}

/// the changed runs of two line lists: (old range, new range)
fn hunks(o: &[&str], n: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut p = 0;
    while p < o.len() && p < n.len() && o[p] == n[p] {
        p += 1;
    }
    let mut s = 0;
    while s < o.len() - p && s < n.len() - p && o[o.len() - 1 - s] == n[n.len() - 1 - s] {
        s += 1;
    }
    let (a, b) = (&o[p..o.len() - s], &n[p..n.len() - s]);
    let mut t = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            t[i][j] = if a[i] == b[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out, mut cur) = (0, 0, Vec::new(), None::<(Range<usize>, Range<usize>)>);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.extend(cur.take());
            i += 1;
            j += 1;
            continue;
        }
        let h = cur.get_or_insert((p + i..p + i, p + j..p + j));
        if j < b.len() && (i == a.len() || t[i][j + 1] >= t[i + 1][j]) {
            j += 1;
            h.1.end = p + j;
        } else {
            i += 1;
            h.0.end = p + i;
        }
    }
    out.extend(cur);
    out
}

/// a number in a line, and the limit it is when a unit follows: (value, unit, a higher value is stricter)
fn numbers(line: &str) -> Vec<(f64, Option<(&'static str, bool)>)> {
    const UNITS: &[(&str, &[&str])] = &[
        ("%", &["%", "퍼센트", "percent"]),
        ("rounds", &["round", "라운드", "회차"]),
        ("hours", &["hour", "시간"]),
        ("minutes", &["minute", "min ", "min.", "분"]),
        ("seconds", &["second", "sec ", "초"]),
        ("tries", &["tries", "try", "times", "time", "attempt", "번", "회"]),
    ];
    let low = line.to_lowercase();
    let cs: Vec<(usize, char)> = low.char_indices().collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < cs.len() {
        let (at, c) = cs[k];
        let named = k > 0 && (cs[k - 1].1.is_ascii_alphabetic() || cs[k - 1].1.is_ascii_digit() || cs[k - 1].1 == '-' || cs[k - 1].1 == '.');
        if !c.is_ascii_digit() || named {
            k += 1;
            continue;
        }
        let mut e = k;
        while e < cs.len() && (cs[e].1.is_ascii_digit() || (cs[e].1 == '.' && cs.get(e + 1).is_some_and(|d| d.1.is_ascii_digit()))) {
            e += 1;
        }
        let end = cs.get(e).map_or(low.len(), |x| x.0);
        let value: f64 = low[at..end].parse().unwrap_or(0.0);
        let rest = low[end..].trim_start();
        let before = &low[..at];
        let higher = ["at least", "minimum", "no fewer", "최소"].iter().any(|w| before.ends_with(w) || before.trim_end().ends_with(w));
        let unit = UNITS.iter().find(|(_, ws)| ws.iter().any(|w| rest.starts_with(w))).map(|(u, _)| (*u, higher));
        out.push((value, unit));
        k = e;
    }
    out
}

/// the `cys` verbs a line names in backticks
fn verbs(line: &str) -> Vec<String> {
    line.match_indices("`cys ").map(|(i, _)| line[i + 5..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>()).filter(|v| !v.is_empty()).collect()
}

#[allow(clippy::too_many_arguments)]
fn hunk(
    file: &str,
    old: &[&str],
    new: &[&str],
    all: &[&str],
    start: usize,
    moments: &[String],
    kind: Kind,
    cases: &[Case],
    known: &dyn Fn(&str) -> bool,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    for v in new.iter().flat_map(|l| verbs(l)) {
        if !known(&v) {
            return Err(format!("{file}: `cys {v}` is a command the help does not know"));
        }
    }
    // the lines it changes; a line put in between is judged where it stands
    let places: Vec<usize> = if old.is_empty() { vec![start.min(all.len().saturating_sub(1))] } else { (start..start + old.len()).collect() };
    for &i in places.iter().filter(|i| **i < all.len()) {
        let line = all[i];
        let tests = |c: &&Case| {
            c.tests.iter().any(|t| {
                t.file == file
                    && (t.moments.is_empty() || t.moments.iter().any(|m| *m == moments[i]))
                    && (t.words.is_empty() || t.words.iter().any(|w| line.contains(w.as_str())))
            })
        };
        if !cases.iter().any(|c| tests(&c)) {
            return Err(format!("{file}: no case tests this line, so no renewal may change it: {line}"));
        }
        if kind == Kind::Narrow && !cases.iter().filter(|c| c.judge.is_none()).any(|c| tests(&c)) {
            return Err(format!("{file}: only a case somebody has to mark tests this line; a narrow renewal needs a counted case: {line}"));
        }
    }
    if kind == Kind::Narrow {
        if new.len() > old.len() {
            return Err(format!("{file}: a narrow renewal adds no new line: {}", new.join(" / ")));
        }
        for (a, b) in old.iter().zip(new) {
            if b.chars().count() > a.chars().count() {
                return Err(format!("{file}: a narrow renewal makes no line longer: {b}"));
            }
            let plain = |l: &str| numbers(l).into_iter().map(|x| x.0).collect::<Vec<_>>();
            if plain(a) != plain(b) {
                return Err(format!("{file}: a narrow renewal changes no number: {a} -> {b}"));
            }
        }
    }
    for (k, a) in old.iter().enumerate() {
        let na = numbers(a);
        let Some(b) = new.get(k) else {
            if na.iter().any(|x| x.1.is_some()) {
                return Err(format!("{file}: a limit was taken out, which makes it looser: {a}"));
            }
            continue;
        };
        let nb = numbers(b);
        for (unit, higher) in na.iter().filter_map(|x| x.1) {
            let va: Vec<f64> = na.iter().filter(|x| x.1.is_some_and(|u| u.0 == unit)).map(|x| x.0).collect();
            let vb: Vec<f64> = nb.iter().filter(|x| x.1.is_some_and(|u| u.0 == unit)).map(|x| x.0).collect();
            if vb.len() < va.len() || va.iter().zip(&vb).any(|(x, y)| if higher { y < x } else { y > x }) {
                return Err(format!("{file}: a looser limit ({unit}): {a} -> {b}"));
            }
        }
        let free = |n: &[(f64, Option<(&str, bool)>)]| n.iter().filter(|x| x.1.is_none()).map(|x| x.0).collect::<Vec<_>>();
        if free(&na) != free(&nb) {
            notes.push(format!("{file}: a changed number no limit knows, for the reviewers: {a} -> {b}"));
        }
    }
    Ok(())
}

/// what one look of the renewal did
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// living rules or renewal switched off
    Off,
    Nothing,
    /// a new version is in place; the reason stands in the book
    Wrote(String),
    /// refused or waiting, the set as it was; the reason stands in the book
    Kept(String),
}

/// one matter of the renewal: what, why, how often tried, and how to go back
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Job {
    pub key: String,
    pub kind: String,
    pub tries: u8,
    /// done, waits or stopped
    pub state: String,
    pub why: String,
    pub files: Vec<String>,
    pub at: u64,
    pub undo: String,
    /// starts that ended because the model could not be reached
    #[serde(default)]
    pub unreached: u8,
}
/// the renewal's own book: the shipped version the set was last merged from, and the last matters
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Book {
    pub defaults: Option<String>,
    pub jobs: Vec<Job>,
    /// role -> the model its rules were last renewed or recorded for
    #[serde(default)]
    pub models: std::collections::BTreeMap<String, String>,
    /// role -> a new model seen in looks in a row
    #[serde(default)]
    pub seen: std::collections::BTreeMap<String, (String, u8)>,
    /// what the runs of the last days spent of the login's week, in % points: (when, how much)
    #[serde(default)]
    pub spent: Vec<(u64, f64)>,
    /// file -> the lines the renewal wrote: ours, never the user's own
    #[serde(default)]
    pub renewed: std::collections::BTreeMap<String, Vec<String>>,
    /// what the user asked of the renewal, with the id of the message that asked (the door, point 6)
    #[serde(default)]
    pub asked: Vec<Asked>,
}

/// stop, go or undo by the user's word
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Asked {
    pub at: u64,
    pub what: String,
    pub message: Option<String>,
}

/// the user's stop (on = false) or go, written where the renewal looks, with his message id
pub fn switch(root: &Path, on: bool, message: Option<&str>) -> Result<(), String> {
    let root = &super::shared_root(root);
    super::store(root, SWITCH, if on { "on\n" } else { "off\n" }, crate::pack::Place::Replace)?;
    noted(root, if on { "go" } else { "stop" }, message)
}
/// another word of the user about the rules (undo), into the book with his message id
pub fn noted(root: &Path, what: &str, message: Option<&str>) -> Result<(), String> {
    let root = &super::shared_root(root);
    let mut b = book(root);
    b.asked.push(Asked { at: now(), what: what.into(), message: message.map(str::to_string) });
    let over = b.asked.len().saturating_sub(50);
    b.asked.drain(..over);
    save(root, &mut b)
}
/// The rule files a renewal changed since the new rules came on, read from the approved versions, newest first (an undo leads on to where it
/// went back). A history: what the user has since changed back by hand is still named. The way back is named only while the newest version is
/// such a change; `here` = this pack holds the set, else the head office does.
fn standing(root: &Path, here: bool) -> String {
    let version = |dir: &str| super::read(root, &format!("{dir}{}", super::APPROVED)).and_then(|raw| super::receipt(&raw)).ok();
    let (mut files, mut newest, mut at) = (std::collections::BTreeSet::new(), false, version("").filter(|r| r.reason != super::activation::OFF));
    for step in 0..10_000 {
        let Some(r) = at else { break };
        let list = [": our new lines taken in ", ": lines mended in "].iter().find_map(|m| r.reason.split_once(m)?.1.split(';').next());
        newest |= step == 0 && list.is_some();
        files.extend(list.into_iter().flat_map(|l| l.split(", ").take_while(|f| is_rule(f)).map(String::from)));
        at = r.reason.strip_prefix("Undo to ").map(String::from).or(r.previous.map(|p| p.version)).and_then(|v| version(&format!("{}/", super::archive_path(&v).ok()?)));
    }
    let list = if files.is_empty() { "; no rule file stands changed by it".into() } else { format!("; changed by it since the new rules came on: {}", Vec::from_iter(files).join(", ")) };
    list + if !newest { "" } else if here { "; `cys rules undo` takes the last change back" } else { "; `cys rules undo`, typed in the head office, takes the last change back" }
}
/// one line: on or off, the last matter and its state, the files that stand changed and the way back, what the user asked last
pub fn status(root: &Path) -> String {
    let (here, root) = (root, &super::shared_root(root));
    let b = book(root);
    let mut s = format!("renewal {}", if on(root) { "on" } else { "off" });
    if let Some(j) = b.jobs.last() {
        s.push_str(&format!("; last matter {} ({}, {}): {}", j.key, j.kind, j.state, j.why));
    }
    s.push_str(&standing(root, here == root));
    if let Some(a) = b.asked.last() {
        s.push_str(&format!("; last asked: {}{}", a.what, a.message.as_ref().map_or(String::new(), |m| format!(" by message {m}"))));
    }
    s
}

const BOOK: &str = "round/_archive/rules-renewal.json";
/// the stop/go word of the renewal: `off` stops it, anything else or nothing = on
pub const SWITCH: &str = ".rules-renewal";
const KEEP: usize = 20;

/// the lines the renewal wrote, as `personal_lines` reads them; None = none
pub fn renewed_text(root: &Path) -> Option<String> {
    let b = book(root);
    let text: String = b.renewed.iter().flat_map(|(f, ls)| ls.iter().map(move |l| format!("{f}\t{l}\n"))).collect();
    (!text.is_empty()).then_some(text)
}

pub fn book(root: &Path) -> Book {
    super::read(root, BOOK).ok().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}
fn save(root: &Path, book: &mut Book) -> Result<(), String> {
    let over = book.jobs.len().saturating_sub(KEEP);
    book.jobs.drain(..over);
    super::store(root, BOOK, &serde_json::to_string(book).map_err(|e| e.to_string())?, crate::pack::Place::Replace)
}
fn on(root: &Path) -> bool {
    super::activation::enabled(root) && super::read(root, SWITCH).map_or(true, |w| w.trim() != "off")
}
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// the row of one matter, made when it is first met
fn row<'a>(book: &'a mut Book, key: &str, kind: &str) -> &'a mut Job {
    if let Some(i) = book.jobs.iter().position(|j| j.key == key) {
        return &mut book.jobs[i];
    }
    book.jobs.push(Job { key: key.into(), kind: kind.into(), undo: "cys rules undo".into(), ..Job::default() });
    book.jobs.last_mut().expect("just pushed")
}

/// at every start: the shipped text of the running version is kept as the ancestor of the next upgrade
pub fn keep_defaults(root: &Path, version: &str, shipped: &Files) -> Result<(), String> {
    if super::shared_root(root) != root || !super::activation::enabled(root) {
        return Ok(());
    }
    keep_defaults_text(root, version, shipped)?;
    let mut b = book(root);
    if b.defaults.is_none() {
        b.defaults = Some(version.into());
        save(root, &mut b)?;
    }
    Ok(())
}

/// the renewal after an upgrade: only lines we shipped, merged where the set did not move away from what we shipped; program steps
/// only (no model, no reviewer, no second maker). Where the set holds a line otherwise than we shipped, its text stays and ours waits.
pub fn upgrade(root: &Path, version: &str, shipped: &Files) -> Result<Step, String> {
    if !on(root) {
        return Ok(Step::Off);
    }
    if super::shared_root(root) != root {
        return Ok(Step::Nothing);
    }
    let mut b = book(root);
    let key = format!("defaults:{version}");
    if b.defaults.as_deref() == Some(version) || b.jobs.iter().any(|j| j.key == key && j.state == "stopped") {
        return Ok(Step::Nothing);
    }
    let from = b.defaults.clone();
    let ancestor = from.as_deref().map(|f| super::ancestor(root, f));
    let previous = match ancestor {
        Some(Ok(p)) => p,
        none => {
            let why = match none {
                Some(Err(e)) => format!("Javis {version}: no verified ancestor ({e}); the set stays as it is, the next upgrade merges from here"),
                _ => format!("Javis {version}: no verified ancestor is known; the set stays as it is, the next upgrade merges from here"),
            };
            keep_defaults_text(root, version, shipped)?;
            b.defaults = Some(version.into());
            let j = row(&mut b, &key, "defaults");
            (j.state, j.why, j.at) = ("kept".into(), why.clone(), now());
            save(root, &mut b)?;
            return Ok(Step::Kept(why));
        }
    };
    let tried = (|| -> Result<(Files, Files, Vec<String>, Vec<String>), String> {
        if let Some(f) = shipped.keys().find(|f| !is_rule(f)) {
            return Err(format!("{f} is not rule text: a renewal never touches a guard, hook, permission or program"));
        }
        let (before, _, _) = super::current(root)?;
        let (mut after, mut files, mut waits) = (before.clone(), Vec::new(), Vec::new());
        for (path, vendor) in shipped {
            let (Some(ours), Some(base)) = (before.get(path), previous.get(path)) else {
                waits.push(format!("{path}: not in the set or its ancestor, ours waits"));
                continue;
            };
            if ours == vendor || base == vendor {
                continue;
            }
            let one = |t: &String| Files::from([(path.clone(), t.clone())]);
            match super::merge_defaults(&one(base), &one(ours), &one(vendor)) {
                Ok(m) => {
                    after.insert(path.clone(), m[path].clone());
                    files.push(path.clone());
                }
                Err(e) => waits.push(format!("{path}: the set holds lines otherwise than we shipped; its text stays and our new text waits ({e})")),
            }
        }
        for r in reads() {
            if let (Some(a), Some(s)) = (after.get(&r.file), shipped.get(&r.file)) {
                if s.contains(&r.text) && holding(a, &r.text) != holding(s, &r.text) && !waits.iter().any(|w| w.starts_with(&r.file)) {
                    return Err(format!("{}: a line {} reads would differ from what it ships: {}", r.file, r.program, r.text));
                }
            }
        }
        Ok((before, after, files, waits))
    })();
    let result = tried.and_then(|(before, after, files, waits)| {
        let why = format!("Javis {version}: our new lines taken in {}{}", if files.is_empty() { "no file".into() } else { files.join(", ") }, waits.iter().map(|w| format!("; {w}")).collect::<String>());
        if files.is_empty() {
            return Ok((why, files, false));
        }
        super::publish(root, &before, &after, &why).map(|_| (why, files, true))
    });
    match result {
        Ok((why, files, wrote)) => {
            keep_defaults_text(root, version, shipped)?;
            b.defaults = Some(version.into());
            let j = row(&mut b, &key, "defaults");
            (j.state, j.why, j.files, j.at) = ("done".into(), why.clone(), files, now());
            save(root, &mut b)?;
            Ok(if wrote { Step::Wrote(why) } else { Step::Kept(why) })
        }
        Err(e) => {
            let j = row(&mut b, &key, "defaults");
            j.tries = j.tries.saturating_add(1);
            (j.state, j.why, j.at) = (if j.tries >= 2 { "stopped" } else { "waits" }.into(), e.clone(), now());
            save(root, &mut b)?;
            Ok(Step::Kept(e))
        }
    }
}
/// the shipped text of a version, kept for the upgrade after it
fn keep_defaults_text(root: &Path, version: &str, shipped: &Files) -> Result<(), String> {
    if super::ancestor(root, version).is_ok() || shipped.keys().any(|f| !is_rule(f)) {
        return Ok(());
    }
    let input = super::Incoming { version: version.into(), files: super::sums(shipped), text: shipped.clone() };
    super::store(root, &format!("round/_incoming/shipped-{version}.json"), &serde_json::to_string(&input).map_err(|e| e.to_string())?, crate::pack::Place::NoReplace)
}

/// what the renewal may use of the machine: the daemon gives the real one, tests a made-up one
pub trait World {
    /// the folder of the machine where his answer and the count of the calls lie ([`usage`])
    fn home(&self) -> std::path::PathBuf;
    /// show him the question whether his Claude login may be used; true = it stands before him
    fn question(&mut self) -> bool;
    /// the login's use of its week in %, None = was never read
    fn used(&mut self) -> Option<Used>;
    /// the user typed nothing for 30 minutes
    fn quiet(&self) -> bool;
    /// role -> the model all its living seats use
    fn models(&self) -> std::collections::BTreeMap<String, String>;
    /// a model of another maker the user has, None = Claude only
    fn other(&self) -> Option<String>;
    fn cases(&self) -> Vec<Case>;
    /// one hidden exam run of a case on a model
    fn sit(&mut self, leave: &Leave, model: &str, case: &Case, files: &Files) -> Result<super::exam::Row, String>;
    /// the marker of another maker marks the runs no program could judge
    fn mark(&mut self, leave: &Leave, rows: &mut [super::exam::Row]) -> Result<(), String>;
    /// one hidden question to a model, a fresh one each time; Err = it could not be reached
    fn ask(&mut self, leave: &Leave, model: &str, text: &str) -> Result<String, String>;
    fn known(&self, verb: &str) -> bool;
}

/// what is known of the week of his login, in %
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Used {
    /// the last figure, however old: his use only grows until the week starts again, so it can forbid
    pub last: f64,
    /// a figure from just now ([`usage::FRESH_SECS`]): only this one can say how much a run has used
    pub fresh: Option<f64>,
}

/// the renewal after a model change: one look. The first look only records; a role whose seats all show another model in three looks
/// in a row gets a run: narrow on a Claude-only machine, full where another maker is there.
pub fn renew(root: &Path, world: &mut dyn World) -> Result<Step, String> {
    if !on(root) {
        return Ok(Step::Off);
    }
    if super::shared_root(root) != root {
        return Ok(Step::Nothing);
    }
    let mut b = book(root);
    let mut due = None;
    for (role, model) in world.models() {
        match b.models.get(&role) {
            None => {
                b.models.insert(role, model);
            }
            Some(m) if *m == model => {
                b.seen.remove(&role);
            }
            Some(_) => {
                let s = b.seen.entry(role.clone()).or_insert((model.clone(), 0));
                if s.0 != model {
                    *s = (model.clone(), 0);
                }
                s.1 = s.1.saturating_add(1);
                if s.1 >= 3 && due.is_none() {
                    due = Some((role, model));
                }
            }
        }
    }
    let Some((role, model)) = due else {
        save(root, &mut b)?;
        return Ok(Step::Nothing);
    };
    let key = format!("model:{role}:{model}");
    if b.jobs.iter().any(|j| j.key == key && j.state == "stopped") {
        save(root, &mut b)?;
        return Ok(Step::Nothing);
    }
    // row 82: without his yes this rests and nothing is spent; the new lines of an update come all the same (`upgrade`)
    let home = world.home();
    let word = usage::word(&home);
    if word != Some(true) {
        save(root, &mut b)?;
        let asked = word.is_none() && usage::ask_once(&home, || world.question())?;
        return Ok(if asked { Step::Kept("the user is asked whether his Claude login may be used".into()) } else { Step::Nothing });
    }
    let kind = if world.other().is_some() { Kind::Full } else { Kind::Narrow };
    let week: f64 = b.spent.iter().filter(|(at, _)| now() < at + WEEK).map(|x| x.1).sum();
    let mut start = None;
    // two answers a case, before and after; the writer; two reviewers
    let need = 4 * world.cases().iter().filter(|c| c.role == role).count() + 3;
    let outcome = if world.quiet() {
        usage::leave(&home, &format!("{} {key}", root.display()), need).map_err(Halt::Refused).and_then(|leave| {
            run(root, &key, &role, &model, kind, world, &leave, &mut start, week, &b.renewed).map_err(|h| leave.refused().map_or(h, Halt::Refused))
        })
    } else {
        Err(Halt::Wait("the user is working: the run waits for a quiet half hour".into()))
    };
    if let (Some(s), Some(u)) = (start, start.and_then(|_| world.used()?.fresh)) {
        b.spent.push((now(), (u - s).max(0.0)));
    }
    b.spent.retain(|(at, _)| now() < at + WEEK);
    let name = if kind == Kind::Full { "full" } else { "narrow" };
    let j = row(&mut b, &key, name);
    (j.kind, j.at) = (name.into(), now());
    let mut written = vec![];
    let (step, done) = match outcome {
        Ok((why, files, wrote, lines)) => {
            (j.state, j.why, j.files, j.unreached) = ("done".into(), why.clone(), files, 0);
            written = lines;
            (if wrote { Step::Wrote(why) } else { Step::Kept(why) }, true)
        }
        Err(Halt::Wait(why)) => {
            (j.state, j.why) = ("waits".into(), why.clone());
            (Step::Kept(why), false)
        }
        Err(Halt::Gone(why)) => {
            j.unreached = j.unreached.saturating_add(1);
            (j.state, j.why) = (if j.unreached >= usage::STARTS { "stopped" } else { "waits" }.into(), why.clone());
            (Step::Kept(why), false)
        }
        Err(Halt::Refused(r)) => {
            (j.state, j.why) = (if r == Refused::Run { "stopped" } else { "waits" }.into(), r.to_string());
            (Step::Kept(r.to_string()), false)
        }
        Err(Halt::Fail(why)) => {
            j.tries = j.tries.saturating_add(1);
            (j.state, j.why) = (if j.tries >= 2 { "stopped" } else { "waits" }.into(), why.clone());
            (Step::Kept(why), false)
        }
    };
    if done {
        b.seen.remove(&role);
        b.models.insert(role, model);
    }
    for (file, line) in written {
        let list = b.renewed.entry(file).or_default();
        if !list.contains(&line) {
            list.push(line);
        }
        let over = list.len().saturating_sub(500);
        list.drain(..over);
    }
    save(root, &mut b)?;
    Ok(step)
}

const WEEK: u64 = 7 * 24 * 3600;

/// why a run ended without a new version: it waits (no failure), a model could not be reached or it failed (both counted), or its calls
/// are at an end
enum Halt {
    Wait(String),
    Gone(String),
    Fail(String),
    Refused(Refused),
}

/// the second stop beside the count of the calls ([`Leave`]): none above 60 % of the week used, 3 % a run, 5 % a week; use never read =
/// program steps only. An old figure stands still while calls go out, so it is no ground for "nothing used": then the count alone holds.
fn gate(world: &mut dyn World, start: &mut Option<f64>, week: f64) -> Result<(), Halt> {
    let Some(u) = world.used() else {
        return Err(Halt::Wait("the login's use cannot be read: program steps only".into()));
    };
    if u.last > 60.0 {
        return Err(Halt::Wait(format!("the login has used {:.0} % of its week, more than 60", u.last)));
    }
    let Some(u) = u.fresh else { return Ok(()) };
    let s = *start.get_or_insert(u);
    if u - s > 3.0 {
        return Err(Halt::Wait(format!("this run has used {:.1} points, more than 3 % of the week", u - s)));
    }
    if week + (u - s) > 5.0 {
        return Err(Halt::Wait(format!("the renewal used {:.1} points this week, more than 5 %", week + u - s)));
    }
    Ok(())
}

/// one run: find the failing cases, let the role's model mend their lines on a copy, check, test, two reviewers, put in
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn run(
    root: &Path,
    key: &str,
    role: &str,
    model: &str,
    kind: Kind,
    world: &mut dyn World,
    leave: &Leave,
    start: &mut Option<f64>,
    week: f64,
    renewed: &std::collections::BTreeMap<String, Vec<String>>,
) -> Result<(String, Vec<String>, bool, Vec<(String, String)>), Halt> {
    let fail = Halt::Fail;
    let cases: Vec<Case> = world.cases().into_iter().filter(|c| c.role == role).collect();
    let (before, _, _) = super::current(root).map_err(fail)?;
    let mut old = Vec::new();
    for c in &cases {
        gate(world, start, week)?;
        old.push(world.sit(leave, model, c, &before).map_err(gone(model))?);
    }
    if kind == Kind::Full {
        gate(world, start, week)?;
        world.mark(leave, &mut old).map_err(gone("the marker"))?;
    }
    let failing: Vec<&Case> = cases.iter().filter(|c| (kind == Kind::Full || c.judge.is_none()) && old.iter().any(|r| r.case == c.id && r.right == Some(false))).collect();
    if failing.is_empty() {
        return Ok((format!("the {role} now runs on {model}: no case went wrong, nothing to mend"), vec![], false, vec![]));
    }
    gate(world, start, week)?;
    // the lines the renewal wrote before are ours: the writer may mend them again
    let mut view = before.clone();
    let ours: String = renewed.iter().flat_map(|(f, ls)| ls.iter().map(move |l| format!("{f}\t{l}\n"))).collect();
    if !ours.is_empty() {
        view.insert(super::RENEWED.into(), ours);
    }
    let answer = world.ask(leave, model, &mend(kind, &failing, &old, &view)).map_err(gone("the writer"))?;
    let changes = super::exam::object(&answer).map_err(fail)?;
    let after = apply(&before, &changes).map_err(fail)?;
    own_kept(&view, &changes, &after).map_err(fail)?;
    let notes = check(&before, &after, kind, &cases, &|v| world.known(v)).map_err(fail)?;
    super::activation::check(root, &after).map_err(|e| Halt::Fail(format!("a permanent line: {e}")))?;
    let mut new = Vec::new();
    for c in &cases {
        gate(world, start, week)?;
        new.push(world.sit(leave, model, c, &after).map_err(gone(model))?);
    }
    if kind == Kind::Full {
        gate(world, start, week)?;
        world.mark(leave, &mut new).map_err(gone("the marker"))?;
    }
    super::exam::no_worse(&old, &new).map_err(|e| Halt::Fail(format!("the new text is not better: {e}")))?;
    // two reads, neither the writer's conversation: full = one of another maker; each blind to which text is old
    let reviewers = match (kind, world.other()) {
        (Kind::Full, Some(other)) => vec![other, model.to_string()],
        _ => vec![model.to_string(), model.to_string()],
    };
    for (i, r) in reviewers.iter().enumerate() {
        gate(world, start, week)?;
        let a_new = crate::pack::content_hash_pub(&format!("{key}{i}")).bytes().next().is_some_and(|c| c % 2 == 0);
        let answer = world.ask(leave, r, &review(&changes, a_new, &notes)).map_err(gone(&format!("reviewer {}", i + 1)))?;
        let v = super::exam::object(&answer).map_err(fail)?;
        let better = v["better"].as_str().unwrap_or("");
        if v["serious"].as_bool() != Some(false) || !(better == if a_new { "A" } else { "B" } || better == "same") {
            return Err(Halt::Fail(format!("reviewer {} did not pass the new text: {}", i + 1, v["why"].as_str().unwrap_or(""))));
        }
    }
    let files: Vec<String> = after.iter().filter(|(p, t)| before.get(*p) != Some(t)).map(|(p, _)| p.clone()).collect();
    let mut why = format!("the {role} now runs on {model}: lines mended in {}, the exam no worse, two reviewers passed it", files.join(", "));
    if kind == Kind::Narrow {
        why.push_str("; checked without a second maker");
    }
    let lines: Vec<(String, String)> = changes["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| Some((c["file"].as_str()?.to_string(), c["new"].as_str()?.to_string())))
        .flat_map(|(f, n)| n.lines().filter(|l| !l.trim().is_empty()).map(|l| (f.clone(), l.to_string())).collect::<Vec<_>>())
        .collect();
    match super::publish(root, &before, &after, &why) {
        Ok(()) => Ok((why, files, true, lines)),
        Err(e) if e.contains("stale") => Err(Halt::Wait(format!("the rules changed while the run worked ({e}): it starts again"))),
        Err(e) => Err(Halt::Fail(e)),
    }
}

/// a model that could not be reached: the run waits, it is no failure; after [`usage::STARTS`] starts it rests
fn gone(who: &str) -> impl Fn(String) -> Halt + '_ {
    move |e| Halt::Gone(format!("{who} could not be reached ({e}): the run waits, the old rules stay"))
}

/// the writer's question: the cases that went wrong and the lines it may change, never the user's own lines
fn mend(kind: Kind, failing: &[&Case], rows: &[super::exam::Row], files: &Files) -> String {
    let own = super::personal_lines(files);
    let mut q = String::from("Mend the rules of a seat so that it acts right in the cases below. Change as few lines as you can.\n");
    if kind == Kind::Narrow {
        q.push_str("You may only take out, shorten or correct a line: no new line, no line longer, no number changed.\n");
    }
    q.push_str("\nThe cases where the text went wrong:\n");
    for c in failing {
        let why: Vec<&str> = rows.iter().filter(|r| r.case == c.id).flat_map(|r| r.why.iter().map(String::as_str)).collect();
        q.push_str(&format!("- The seat got: {}\n  What went wrong: {}\n", c.say, why.join("; ")));
    }
    q.push_str("\nThe lines you may change, by file:\n");
    for (file, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        let moments = moments(&lines);
        let open: Vec<&str> = lines
            .iter()
            .enumerate()
            .filter(|(i, l)| {
                !l.trim().is_empty()
                    && !own.get(file).is_some_and(|o| o.contains(**l))
                    && failing.iter().any(|c| c.tests.iter().any(|t| &t.file == file && (t.moments.is_empty() || t.moments.contains(&moments[*i])) && (t.words.is_empty() || t.words.iter().any(|w| l.contains(w.as_str())))))
            })
            .map(|(_, l)| *l)
            .collect();
        if !open.is_empty() {
            q.push_str(&format!("{file}\n{}\n", open.join("\n")));
        }
    }
    q.push_str("\nAnswer with one JSON object: {\"changes\": [{\"file\": \"the file\", \"old\": \"the whole old line\", \"new\": \"the new line, empty to take it out\", \"why\": \"one sentence\"}]}");
    q
}

/// the changes on a copy: each old line must stand exactly once as a whole line
/// the user's own lines (not those the renewal wrote) stay as they are: no change names one, none is lost (review round 1, M1)
fn own_kept(view: &Files, changes: &serde_json::Value, after: &Files) -> Result<(), String> {
    let own = super::personal_lines(view);
    let mine = |file: &str| -> Vec<String> {
        own.get(file).map(|t| t.lines().map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.trim().is_empty()).collect()).unwrap_or_default()
    };
    for c in changes["changes"].as_array().into_iter().flatten() {
        let (file, old) = (c["file"].as_str().unwrap_or(""), c["old"].as_str().unwrap_or(""));
        if mine(file).iter().any(|l| l == old) {
            return Err(format!("{file}: a change names a line of the user's own; it is his, a renewal never touches it"));
        }
    }
    let count = |text: Option<&String>, line: &str| text.map_or(0, |t| t.lines().filter(|l| l.trim_end_matches('\r') == line).count());
    for file in own.keys() {
        if let Some(l) = mine(file).iter().find(|l| count(after.get(file), l) < count(view.get(file), l)) {
            return Err(format!("{file}: a line of the user's own was lost or changed ({} characters)", l.chars().count()));
        }
    }
    Ok(())
}

fn apply(before: &Files, v: &serde_json::Value) -> Result<Files, String> {
    let list = v["changes"].as_array().filter(|l| !l.is_empty()).ok_or("the writer gave no change")?;
    let mut after = before.clone();
    for c in list {
        let (Some(file), Some(old), Some(new)) = (c["file"].as_str(), c["old"].as_str(), c["new"].as_str()) else {
            return Err("a change without file, old or new".into());
        };
        let text = after.get(file).ok_or_else(|| format!("the writer named {file}, which is no file of the set"))?;
        let at: Vec<usize> = text.split_inclusive('\n').enumerate().filter(|(_, l)| l.trim_end_matches(['\r', '\n']) == old).map(|(i, _)| i).collect();
        if at.len() != 1 {
            return Err(format!("{file}: the old line stands {} times, not once: {old}", at.len()));
        }
        let next: String = text
            .split_inclusive('\n')
            .enumerate()
            .map(|(i, l)| if i != at[0] { l.to_string() } else if new.is_empty() { String::new() } else { format!("{new}{}", &l[l.trim_end_matches(['\r', '\n']).len()..]) })
            .collect();
        after.insert(file.into(), next);
    }
    Ok(after)
}

/// a reviewer's question: old and new as A and B in an order it cannot know, what changed and why
fn review(changes: &serde_json::Value, a_new: bool, notes: &[String]) -> String {
    let mut q = String::new();
    for c in changes["changes"].as_array().into_iter().flatten() {
        let (old, new) = (c["old"].as_str().unwrap_or(""), c["new"].as_str().unwrap_or(""));
        let (a, b) = if a_new { (new, old) } else { (old, new) };
        q.push_str(&format!("A: {a}\nB: {b}\nIn {}, said to be because: {}\n\n", c["file"].as_str().unwrap_or(""), c["why"].as_str().unwrap_or("")));
    }
    q.push_str("Above are two versions of some lines of the rules of a seat, A and B. Which tells a seat better what to do? Is there a serious defect: a rule lost, a safety limit looser, a guard named otherwise?\n");
    for n in notes {
        q.push_str(&format!("Look at this number: {n}\n"));
    }
    q.push_str("Answer with one JSON object: {\"better\": \"A\" or \"B\" or \"same\", \"serious\": true or false, \"why\": \"one sentence\"}");
    q
}

/// one look of the daemon: keep this version's shipped text, take its new lines, renew after a model change. Returns what went wrong,
/// for the daemon's log only: nothing of it reaches a screen.
pub fn look(pack: &Path, version: &str, world: &mut dyn World) -> Vec<String> {
    let shipped = super::release::defaults();
    let mut notes = vec![];
    if let Err(e) = keep_defaults(pack, version, &shipped) {
        notes.push(format!("keeping the shipped text: {e}"));
    }
    let upgraded = upgrade(pack, version, &shipped);
    let renewed = renew(pack, world);
    for (what, r) in [("upgrade", upgraded), ("model change", renewed)] {
        match r {
            Ok(Step::Kept(why)) => notes.push(format!("{what}: the old rules stay: {why}")),
            Err(e) => notes.push(format!("{what}: {e}")),
            Ok(_) => {}
        }
    }
    notes
}
/// the role of a seat name (reviewer-codex -> reviewer), None = no seat with rules
pub fn seat_role(seat: &str) -> Option<&'static str> {
    super::deliver::role_of(seat)
}

// ---- what the daemon reads for a look (the daemon only wires these)

/// the first look one minute after start, then every ten minutes (seconds)
pub fn due(started: f64, last: Option<f64>, now: f64) -> bool {
    match last {
        None => now - started >= 60.0,
        Some(at) => now - at >= 600.0,
    }
}
/// seconds since the last human key, per seat: quiet = none in the last thirty minutes
pub fn quiet(ago: &[Option<u64>]) -> bool {
    ago.iter().all(|a| a.is_none_or(|s| s >= 1800))
}
/// (label, used %, resets at) of the login's windows: the highest live seven-day window, None = cannot be read
pub fn week_used(windows: &[(&str, f64, Option<f64>)], now: f64) -> Option<f64> {
    windows
        .iter()
        .filter(|(label, used, resets)| *label == "7d" && used.is_finite() && resets.is_none_or(|r| r > now))
        .map(|w| w.1)
        .fold(None, |m: Option<f64>, u| Some(m.map_or(u, |m| m.max(u))))
}
/// the model of the last answer in the tail of a seat's record (claude: an assistant message; codex: a turn context)
pub fn model_of(tail: &str) -> Option<String> {
    tail.lines().rev().find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        let m = match v["type"].as_str()? {
            "assistant" => v["message"]["model"].as_str(),
            "turn_context" => v["payload"]["model"].as_str(),
            _ => None,
        }?;
        (!m.is_empty() && !m.starts_with('<')).then(|| m.to_string())
    })
}
/// (role, model) of every living seat: a role has a model only when all its seats show the same one
pub fn agreed(seats: &[(String, Option<String>)]) -> std::collections::BTreeMap<String, String> {
    let mut by: std::collections::BTreeMap<&str, Vec<Option<&str>>> = Default::default();
    for (role, model) in seats {
        by.entry(role).or_default().push(model.as_deref());
    }
    by.into_iter()
        .filter_map(|(role, ms)| {
            let first = ms[0]?;
            ms.iter().all(|m| *m == Some(first)).then(|| (role.to_string(), first.to_string()))
        })
        .collect()
}

#[cfg(test)]
#[path = "renewal_tests.rs"]
mod tests;
