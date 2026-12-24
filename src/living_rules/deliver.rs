//! R3: what a seat gets of the one rule set, when it gets it, and whether it arrived.
//!
//! The start holds who the seat is, the permanent passages, the user's own lines and our sections. A section that belongs to one step
//! comes at that step and leaves one line at the start. It says so itself, in the line below its heading: `<!-- moment: team -->`.
//! No sentence, heading or size of a rule file stands in this program, so a rule text can change without it.
use super::{permanent, Files};
use crate::pack::sha256_hex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// characters a role reads at a start (v10, chapter 5)
pub const START_MAX: usize = 33_000;
/// characters of one part with its head line: a start hook gives 10,000 at most, then only a preview
pub const PART_MAX: usize = 9_500;
const HEAD_MAX: usize = 160;

/// One step that has its own sheet. A call is a list of words that follow each other in one command, the program first;
/// a message is (how a line begins, what it also holds). `*` at the end of a word: anything may follow.
pub struct Moment {
    pub id: &'static str,
    pub roles: &'static [&'static str],
    pub when: &'static str,
    pub starts: &'static [&'static str],
    pub calls: &'static [&'static [&'static str]],
    pub messages: &'static [(&'static str, &'static str)],
}
const M: Moment = Moment { id: "", roles: &[], when: "", starts: &[], calls: &[], messages: &[] };
const MASTER: &[&str] = &["master"];
const CSO: &[&str] = &["cso"];

/// The one table. A renewal of the rules cannot change it, so it cannot make a sheet stay away.
pub const MOMENTS: &[Moment] = &[
    Moment {
        id: "start",
        roles: MASTER,
        when: "when the user makes you the master, or with the boot program",
        calls: &[&["javis_bootstrap.py"], &["cys", "boot"], &["cys", "claim-role"]],
        messages: &[("너는 마스터", ""), ("you are the master", ""), ("you are master", "")],
        ..M
    },
    Moment {
        id: "restore",
        roles: MASTER,
        when: "when you start again after a clear, a resume or a compaction",
        starts: &["clear", "resume", "compact"],
        calls: &[&["javis_restore_card.py"]],
        ..M
    },
    Moment {
        id: "team",
        roles: MASTER,
        when: "before you make a team or a department",
        calls: &[&["cys-dept", "create"], &["cys", "team-propose"], &["javis_teamtoken.py"], &["javis_bootstrap.py", "issue-ticket"]],
        ..M
    },
    Moment {
        id: "assign",
        roles: MASTER,
        when: "before you give work to a worker",
        calls: &[&["javis_orchestra.py", "task-prompt"], &["javis_handdown.py"], &["cys", "send", "--to", "worker*"]],
        ..M
    },
    Moment {
        id: "rounds",
        roles: MASTER,
        when: "before you send or count a review, and when a message about one comes in",
        calls: &[
            &["javis_review_send.py"],
            &["javis_orchestra.py", "review-prompt"],
            &["javis_orchestra.py", "round-status"],
            &["cys", "send", "--to", "reviewer*"],
        ],
        messages: &[("[worker", "review"), ("[worker", "verdict"), ("[reviewer", "")],
        ..M
    },
    Moment {
        id: "seats",
        roles: &["master", "cso"],
        when: "before you start, clear, open or close a seat",
        calls: &[&["cys", "launch-agent"], &["cys", "cycle-agent"], &["cys", "new-surface"], &["cys", "close-surface"], &["cys", "restore"]],
        ..M
    },
    Moment {
        id: "repair",
        roles: &["master", "worker"],
        when: "before you touch the repair ledger, and when the user says 고쳐라 (repair it)",
        calls: &[&["cys", "repair"]],
        messages: &[("", "고쳐라"), ("repair it", "")],
        ..M
    },
    Moment { id: "alerts", roles: CSO, when: "when an alert arrives", messages: &[("[alert]", "")], ..M },
    Moment {
        id: "cycle",
        roles: &["cso", "master"],
        when: "when a seat reaches its context limit",
        calls: &[&["cys", "cycle-agent"]],
        messages: &[("[alert]", "context.threshold")],
        ..M
    },
    Moment {
        id: "stuck-master",
        roles: CSO,
        when: "when an alert is about your master's seat",
        messages: &[("[alert]", "master.idle"), ("[alert]", "master.hang"), ("[alert]", "role=master")],
        ..M
    },
    Moment {
        id: "hourly",
        roles: CSO,
        when: "when the hourly check is due",
        messages: &[("[schedule", "hourly"), ("[schedule", "cso-alert-inbox-check")],
        ..M
    },
    Moment {
        id: "learn",
        roles: &["master", "worker"],
        when: "before you write something into the long-term memory or a skill",
        calls: &[&["javis_memory.py"], &["cys", "learn"], &["cys", "skill"]],
        ..M
    },
    // what does not fit into a start
    Moment { id: MORE, roles: &["master", "cso", "worker", "reviewer", "overseer"], when: "with your first tool call", ..M },
];
pub const MORE: &str = "more";

pub enum Event<'a> {
    /// why the seat started: startup, resume, clear, compact
    Start(&'a str),
    /// the command of a tool call
    Call(&'a str),
    Message(&'a str),
}
pub struct Sheet {
    pub id: &'static str,
    pub text: String,
}
pub struct Cut {
    pub start: String,
    pub sheets: Vec<Sheet>,
}
#[derive(Debug, PartialEq)]
pub enum Seen {
    Whole,
    /// the numbers of the parts that are not there, from 1
    Missing(Vec<usize>),
    NotMeasured(String),
}

pub(crate) fn role_of(seat: &str) -> Option<&'static str> {
    Some(match seat {
        "master" => "master",
        x if x.starts_with("worker") => "worker",
        x if x.starts_with("cso") => "cso",
        x if x.starts_with("reviewer") => "reviewer",
        x if x.starts_with("overseer") => "overseer",
        _ => return None,
    })
}
/// the names the sealed list has for a role
fn sealed_names(role: &'static str) -> &'static [&'static str] {
    match role {
        "master" => &["master"],
        "worker" => &["worker"],
        "cso" => &["cso"],
        "reviewer" => &["reviewer-1", "reviewer-2"],
        _ => &["supervisor"],
    }
}
fn chars(t: &str) -> usize {
    t.chars().count()
}

/// the moment a mark line names; None = no mark, or one nobody knows
pub fn mark(line: &str) -> Option<&'static Moment> {
    let id = line.trim().strip_prefix("<!-- moment:")?.strip_suffix("-->")?.trim();
    MOMENTS.iter().find(|m| m.id == id)
}

/// What one lane gets of a file. `<!-- lane: base -->` (head office) or `<!-- lane: department -->` begins a block for that lane; it ends at
/// `<!-- /lane -->`, at the next such line or at the next section. A lane nobody knows: the block stays, no rule gets lost.
fn for_lane(text: &str, lane: &str) -> String {
    let (mut out, mut away, mut fence) = (String::new(), false, false);
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        if let Some(of) = bare.strip_prefix("<!-- lane:").and_then(|x| x.strip_suffix("-->")).filter(|_| !fence) {
            away = ["base", "department"].iter().any(|l| *l == of.trim() && *l != lane);
            continue;
        }
        if bare == "<!-- /lane -->" && !fence {
            away = false;
            continue;
        }
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fence = !fence;
        }
        away &= fence || !line.starts_with("## ");
        if !away {
            out.push_str(line);
        }
    }
    out
}

/// The words of each command in a call. Quotes, paths and `.exe` fall away, so a program is known however it is called.
fn commands(call: &str) -> Vec<Vec<String>> {
    call.split(|c: char| ";|&()`{}\n\r".contains(c))
        .map(|part| {
            part.split(|c: char| c.is_whitespace() || c == '=')
                .map(|w| w.trim_matches(|c| c == '"' || c == '\'' || c == '$'))
                .filter(|w| !w.is_empty())
                .map(|w| {
                    let name = w.rsplit(['/', '\\']).next().unwrap_or(w);
                    let name = name.to_lowercase();
                    name.strip_suffix(".exe").map(String::from).unwrap_or(name)
                })
                .collect()
        })
        .collect()
}
fn called(words: &[String], call: &[&str]) -> bool {
    let mut left = words.iter();
    call.iter().all(|want| {
        left.any(|w| match want.strip_suffix('*') {
            Some(begin) => w.starts_with(begin),
            None => w == want,
        })
    })
}
/// the sheets one event asks for
pub fn moments_of(seat: &str, event: Event) -> Vec<&'static str> {
    let Some(role) = role_of(seat) else { return vec![] };
    let mine = MOMENTS.iter().filter(|m| m.roles.contains(&role));
    match event {
        Event::Start(source) => mine.filter(|m| m.starts.contains(&source)).map(|m| m.id).collect(),
        Event::Call(text) => {
            let all = commands(text);
            mine.filter(|m| m.calls.iter().any(|c| all.iter().any(|words| called(words, c)))).map(|m| m.id).collect()
        }
        Event::Message(text) => {
            let low = text.to_lowercase();
            let said = |(begin, also): &(&str, &str)| low.lines().any(|l| l.trim_start().starts_with(begin) && l.contains(also));
            mine.filter(|m| m.messages.iter().any(said)).map(|m| m.id).collect()
        }
    }
}

struct Section {
    title: String,
    text: String,
    moment: Option<&'static Moment>,
}
/// what stands before the first `## ` heading, and the sections
fn sections(text: &str, role: &str) -> (String, Vec<Section>) {
    let (mut head, mut out, mut fence) = (String::new(), Vec::<Section>::new(), false);
    for line in text.split_inclusive('\n') {
        let bare = line.trim_start();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fence = !fence;
        }
        if !fence && line.starts_with("## ") {
            out.push(Section { title: line.trim_start_matches('#').trim().into(), text: String::new(), moment: None });
        }
        match out.last_mut() {
            Some(s) => {
                if s.moment.is_none() && s.text.lines().take(3).count() <= 2 {
                    s.moment = mark(line).filter(|m| m.roles.contains(&role));
                }
                s.text.push_str(line);
            }
            None => head.push_str(line),
        }
    }
    (head, out)
}

/// The whole start of a role. Longer than `START_MAX` only when the lines that may not move are longer.
pub fn start_text(files: &Files, role: &str, lane: &str) -> Result<String, String> {
    cut(files, role, lane, &super::personal_lines(files)).map(|c| c.start)
}

/// The start and the sheets of a seat. `own` = the user's lines per file: they never leave the start of a lane they are for.
pub fn cut(files: &Files, seat: &str, lane: &str, own: &Files) -> Result<Cut, String> {
    let role = role_of(seat).ok_or(format!("no rules for the role '{seat}'"))?;
    let main = format!("directives/{}_DIRECTIVE.md", role.to_uppercase());
    let full = "directives/ABSOLUTE_RULES_FULL.md";
    let core = Some("directives/ABSOLUTE_RULES.md").filter(|c| files.contains_key(*c)).unwrap_or(full);
    // The disk form remains header + exact separator + plain master. For the
    // seat the identity comes first and the header is its start sheet.
    let mut view = files.clone();
    if role == "master" {
        if let Some((header, body)) = files.get(&main).and_then(|s| crate::pack::split_ceo(s)) {
            let text = if lane == "base" { format!("{body}\n\n{header}") } else { body.to_owned() };
            view.insert(main.clone(), text);
        }
    }
    super::release::project_supplements(&mut view);
    let files = &view;
    let more: &[&str] = match role {
        "master" => &["directives/MASTER_13B_DETAIL.md", "directives/RSI_LEARNING_DIRECTIVE.md"],
        "worker" => &["directives/RSI_LEARNING_DIRECTIVE.md"],
        _ => &[],
    };
    let block = crate::repair::rules::rules_text(crate::repair::roles::role_block_for(role)).map_err(|e| format!("{e:?}"))?;
    let (mut identity, mut all, mut his) = (String::new(), Vec::<Section>::new(), Vec::<&str>::new());
    for rel in ["soul.md", core, main.as_str()].iter().chain(more) {
        let text = files.get(*rel).filter(|t| !t.trim().is_empty());
        if text.is_none() && more.contains(rel) {
            continue;
        }
        let text = text.ok_or(format!("Missing {rel}"))?;
        let here = for_lane(text, lane);
        let (head, rest) = sections(&here, role);
        if *rel == main {
            all.push(Section { title: "Repair rules".into(), text: block.clone(), moment: None });
            identity = head;
        } else if !head.trim().is_empty() {
            let title = head.trim().lines().next().unwrap_or("").trim_start_matches('#').trim().to_string();
            all.push(Section { title, text: head, moment: None });
        }
        all.extend(rest);
        // a line of his that stands in the file, and nowhere outside the blocks of the other lane, is for that lane alone; any other one stays
        let away = |l: &str| text.lines().any(|x| x == l) && !here.lines().any(|x| x == l);
        his.extend(own.get(*rel).into_iter().flat_map(|t| t.lines()).filter(|l| !l.trim().is_empty() && !away(l)));
    }

    // What may never leave the start: the permanent passages and his lines, each with the sections that hold it.
    let mut fixed: Vec<(String, Vec<usize>)> = vec![];
    let words: Vec<String> = all.iter().map(|s| permanent::norm(&s.text)).collect();
    let (who, everything) = (permanent::norm(&identity), words.join(" "));
    let mut across = vec![];
    for name in sealed_names(role) {
        for (_, raw) in permanent::required(lane, name)? {
            let (raw, want) = (raw.trim().to_string(), permanent::norm(&raw));
            if who.contains(&want) || fixed.iter().any(|f| f.0 == raw) || across.contains(&raw) {
                continue;
            }
            let homes: Vec<usize> = words.iter().enumerate().filter(|(_, w)| w.contains(&want)).map(|(i, _)| i).collect();
            if homes.is_empty() && everything.contains(&want) {
                across.push(raw); // it goes over a heading
            } else {
                fixed.push((raw, homes));
            }
        }
    }
    let permanent_ones = fixed.len();
    let mut at: BTreeMap<&str, Vec<usize>> = his.iter().map(|l| (*l, vec![])).collect();
    for (i, s) in all.iter().enumerate() {
        s.text.lines().for_each(|l| if let Some(homes) = at.get_mut(l) { homes.push(i) });
    }
    for l in his {
        let Some(homes) = at.remove(l) else { continue };
        if !identity.lines().any(|x| x == l) {
            fixed.push((l.into(), homes));
        }
    }

    let late_line = |s: &Section, m: &Moment| format!("- {}: {}. `cys rules sheet {}`\n", s.title, m.when, m.id);
    let compose = |late: &[Option<&'static Moment>]| -> String {
        let mut rest = String::new();
        for s in all.iter().zip(late).filter(|(_, l)| l.is_none()).map(|(s, _)| s) {
            rest.push_str(&format!("\n{}\n", s.text.trim_end()));
        }
        let homeless = |f: &&(String, Vec<usize>)| f.1.iter().all(|i| late[*i].is_some());
        let (first, missing) = fixed.split_at(permanent_ones);
        let mut first: Vec<&str> = first.iter().filter(homeless).map(|f| f.0.as_str()).collect();
        if !across.is_empty() {
            let there = permanent::norm(&rest);
            first.extend(across.iter().filter(|raw| !there.contains(&permanent::norm(raw))).map(|raw| raw.as_str()));
        }
        let missing: Vec<&str> = missing.iter().filter(homeless).map(|f| f.0.as_str()).collect();
        let mut t = format!("{}\n", identity.trim_end());
        if !first.is_empty() {
            t.push_str(&format!("\n■ These rules never change\n{}\n", first.join("\n")));
        }
        if !missing.is_empty() {
            t.push_str(&format!("\n■ The user's own rules\n{}\n", missing.join("\n")));
        }
        t.push_str(&rest);
        if late.iter().any(|l| l.is_some()) {
            t.push_str("\n■ These sections come by themselves at their step. Need one earlier: run its command.\n");
            all.iter().zip(late).filter_map(|(s, l)| l.map(|m| late_line(s, m))).for_each(|l| t.push_str(&l));
        }
        t
    };

    let mut late: Vec<Option<&'static Moment>> = all.iter().map(|s| s.moment).collect();
    let mut start = compose(&late);
    let rest = MOMENTS.iter().find(|m| m.id == MORE).ok_or("no moment for the rest")?;
    while chars(&start) > START_MAX {
        // from the last section on, as many as the count asks for; then one text, not one per section
        let (mut over, mut moved) = (chars(&start) - START_MAX, false);
        for i in (0..all.len()).rev() {
            if late[i].is_some() || over == 0 {
                continue;
            }
            let stays = fixed.iter().filter(|(_, h)| h.contains(&i) && h.iter().all(|x| *x == i || late[*x].is_some()));
            let costs = chars(&late_line(&all[i], rest)) + stays.map(|(t, _)| chars(t) + 1).sum::<usize>();
            let gain = (chars(all[i].text.trim_end()) + 2).saturating_sub(costs);
            if gain > 0 {
                late[i] = Some(rest);
                over = over.saturating_sub(gain);
                moved = true;
            }
        }
        if !moved {
            break; // only his own lines and what is permanent are left
        }
        start = compose(&late);
    }
    for name in sealed_names(role) {
        let mut faults = permanent::Faults::new();
        permanent::role(lane, name, &start, &mut faults)?;
        if let Some((item, what)) = faults.keys().next() {
            return Err(format!("permanent rule {item}: {what}"));
        }
    }
    let mut sheets: Vec<Sheet> = vec![];
    for (s, m) in all.iter().zip(&late).filter_map(|(s, l)| l.map(|m| (s, m))) {
        match sheets.iter_mut().find(|x| x.id == m.id) {
            Some(x) => x.text.push_str(&format!("\n{}\n", s.text.trim_end())),
            None => sheets.push(Sheet { id: m.id, text: format!("{}\n", s.text.trim_end()) }),
        }
    }
    Ok(Cut { start, sheets })
}

/// does this line begin a new rule? (a heading, a list entry, a table row, or a line after an empty one)
fn begins(line: &str, after_empty: bool) -> bool {
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    ["#", "- ", "* ", "|", "■", "★", ">"].iter().any(|b| line.starts_with(b))
        || digits.len() < line.len() && (digits.starts_with(". ") || digits.starts_with(") "))
        || after_empty && !line.starts_with([' ', '\t']) && !line.trim().is_empty()
}
/// pieces of at most `max` characters that give the text back when joined; cut between rules, inside one only when it is longer than a part
fn pieces(text: &str, max: usize) -> Vec<String> {
    let (mut rules, mut fence, mut empty) = (Vec::<String>::new(), false, false);
    for line in text.split_inclusive('\n') {
        let new = !fence && begins(line, empty);
        let bare = line.trim_start();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fence = !fence;
        }
        empty = line.trim().is_empty();
        match rules.last_mut().filter(|_| !new) {
            Some(r) => r.push_str(line),
            None => rules.push(line.into()),
        }
    }
    let mut small = vec![];
    for r in rules {
        if chars(&r) <= max {
            small.push(r);
            continue;
        }
        let mut now = String::new();
        let mut n = 0;
        for word in r.split_inclusive(char::is_whitespace) {
            let k = chars(word);
            if n + k > max && !now.is_empty() {
                small.push(std::mem::take(&mut now));
                n = 0;
            }
            for c in word.chars() {
                if n == max {
                    small.push(std::mem::take(&mut now));
                    n = 0;
                }
                now.push(c);
                n += 1;
            }
        }
        small.push(now);
    }
    let (mut out, mut now, mut n) = (Vec::<String>::new(), Vec::<String>::new(), 0);
    for r in small {
        let k = chars(&r);
        if n + k > max && !now.is_empty() {
            // a heading goes with what it heads
            let keep = now.iter().rev().take_while(|x| x.starts_with('#')).count();
            let tail = if keep < now.len() { now.split_off(now.len() - keep) } else { vec![] };
            out.push(now.concat());
            n = tail.iter().map(|x| chars(x)).sum();
            now = tail;
            if n + k > max {
                out.push(now.concat());
                now = vec![];
                n = 0;
            }
        }
        now.push(r);
        n += k;
    }
    if !now.is_empty() {
        out.push(now.concat());
    }
    out
}
const RULES: &str = "■ RULES ";
/// The parts of a text for one seat. Each says which of how many it is, for whom and from which version: they can arrive in any order.
pub fn parts(name: &str, text: &str) -> Vec<String> {
    let sum = &sha256_hex(text.as_bytes())[..16];
    let name: String = name.chars().take(60).collect();
    let p = pieces(text, PART_MAX - HEAD_MAX);
    let n = p.len();
    p.iter().enumerate().map(|(i, b)| format!("{RULES}{}/{n} · {name} · {sum}\n{b}", i + 1)).collect()
}

fn deep(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(t) => out.push(t.clone()),
        Value::Array(a) => a.iter().for_each(|x| deep(x, out)),
        Value::Object(o) => ["text", "content"].iter().filter_map(|k| o.get(*k)).for_each(|x| deep(x, out)),
        _ => {}
    }
}
/// Every text the seat got since its last start or compaction. A start row also says what the hook printed; that is not read.
pub fn arrived(record: &str) -> Result<Vec<String>, String> {
    let (mut got, mut rows) = (vec![], 0);
    for line in record.lines() {
        if !["compact_boundary", "\"compacted\"", "\"hookName\"", "\"user\""].iter().any(|k| line.contains(k)) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["subtype"] == "compact_boundary" {
            got.clear();
        } else if v["attachment"]["hookName"].is_string() {
            deep(&v["attachment"]["content"], &mut got);
        } else if v["type"] == "user" {
            deep(&v["message"]["content"], &mut got);
        } else if v["type"] == "response_item" && v["payload"]["role"] == "user" {
            deep(&v["payload"]["content"], &mut got); // Codex
        } else if v["type"] == "compacted" {
            got.clear(); // Codex: only what it names here stays
            v["payload"]["replacement_history"].as_array().into_iter().flatten().filter(|m| m["role"] == "user").for_each(|m| deep(&m["content"], &mut got));
        } else {
            continue;
        }
        rows += 1;
    }
    if rows == 0 { Err("the record holds no start and no message".into()) } else { Ok(got) }
}
pub fn seen(record: &str, parts: &[String]) -> Seen {
    let got = match arrived(record) {
        Ok(g) => g,
        Err(why) => return Seen::NotMeasured(why),
    };
    let missing: Vec<usize> =
        parts.iter().enumerate().filter(|(_, p)| !got.iter().any(|g| g.contains(p.trim_end()))).map(|(i, _)| i + 1).collect();
    if missing.is_empty() { Seen::Whole } else { Seen::Missing(missing) }
}
/// The release proof (CEO A6149): this seat got this set, whole, once, and no other version beside it. From its own record alone.
pub fn prove(record: &Path, files: &Files, role: &str, lane: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(record).map_err(|e| format!("not measured: {}: {e}", record.display()))?;
    let want = parts(role, &start_text(files, role, lane)?);
    let got = arrived(&text).map_err(|e| format!("not measured: {e}"))?;
    let times = |p: &String| got.iter().map(|g| g.matches(p.trim_end()).count()).sum::<usize>();
    for (i, p) in want.iter().enumerate() {
        match times(p) {
            1 => {}
            0 => return Err(format!("part {} of {} did not arrive", i + 1, want.len())),
            n => return Err(format!("part {} of {} arrived {n} times", i + 1, want.len())),
        }
    }
    // for this very role with another sum; a sheet and the user's own file have another name
    let (name, sum) = (format!(" · {role} · "), want[0].lines().next().and_then(|h| h.rsplit(' ').next()).unwrap_or("").to_string());
    match got.iter().flat_map(|g| g.lines()).find(|l| l.starts_with(RULES) && l.contains(&name) && !l.ends_with(&sum)) {
        Some(other) => Err(format!("another version arrived too: {other}")),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "deliver_tests.rs"]
mod tests;
