//! R3: one start of one seat. The start hook settles the role, reads the set once and writes what this seat gets into one note;
//! every other hook takes its text from there, so no start mixes two versions. The note says what the set was made from; when something
//! else is in force before all of it has gone out, the rest is made anew, whole, from that (`pending`, `renew`). Before a tool, at a
//! message and at the end of an answer the program looks in the seat's own record. A part that is not there comes again, at most twice;
//! then one line goes to the master and the seat works on. A fault in here never holds a seat.
use super::deliver::{arrived, cut, moments_of, parts, Event, MORE, PART_MAX};
use super::Files;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// so long a text can be on its way into the record
const ON_ITS_WAY_MS: u64 = 5_000;
/// a note belongs to the start that is going on now only when it is this young: two compactions can follow each other
const SAME_START_MS: u64 = 10_000;
/// how long before the start hook asks a part hook may have begun: the role is settled first
const SIGNED_MS: u64 = 60_000;
/// how the word of `living_rules::in_force` begins for text that nobody has approved
pub const UNAPPROVED: &str = "off ";
/// the hooks that bring the parts, rules-1.sh to rules-4.sh
pub const HOOKS: usize = 4;

/// what a hook gets from Claude Code
pub struct Input {
    pub session: String,
    pub record: PathBuf,
    pub event: String,
    source: String,
    call: String,
    message: String,
    helper: bool,
}
/// One conversation = one record file. The start hook knows only the file.
fn conversation(record: &Path, id: &str) -> String {
    record.file_stem().map_or(id.into(), |s| s.to_string_lossy().into_owned())
}
impl Input {
    /// what the start hook itself knows
    pub fn start(record: &str, source: &str) -> Input {
        Input {
            session: conversation(Path::new(record), ""),
            record: record.into(),
            event: "SessionStart".into(),
            source: source.into(),
            call: String::new(),
            message: String::new(),
            helper: false,
        }
    }
    pub fn read(json: &str) -> Option<Input> {
        let v: Value = serde_json::from_str(json).ok()?;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let input = Input {
            session: conversation(Path::new(&s("transcript_path")), &s("session_id")),
            record: s("transcript_path").into(),
            event: s("hook_event_name"),
            source: s("source"),
            call: v["tool_input"]["command"].as_str().unwrap_or("").into(),
            message: s("prompt"),
            helper: v["agent_id"].is_string(),
        };
        Some(input).filter(|i| !i.session.is_empty() && !i.event.is_empty())
    }
}
/// what a check says: a text for the seat, whether this one call waits for it, and a line for the master
#[derive(Default)]
pub struct Answer {
    pub text: String,
    pub hold: bool,
    pub tell: String,
}

impl Answer {
    /// as Claude Code reads it from a hook
    pub fn json(&self, event: &str) -> Option<String> {
        if self.text.is_empty() && !self.hold {
            return None;
        }
        let mut o = json!({"hookEventName": event});
        if !self.text.is_empty() {
            o["additionalContext"] = json!(self.text);
        }
        if self.hold {
            let from = if self.text.is_empty() { "comes with another call of the same answer" } else { "comes with this message" };
            o["permissionDecision"] = json!("deny");
            o["permissionDecisionReason"] =
                json!(format!("This call did NOT run. A part of your rules belongs before it and {from}. Read it, then repeat the same call."));
        }
        Some(json!({"hookSpecificOutput": o}).to_string())
    }
}

fn chars(t: &str) -> usize {
    t.chars().count()
}
fn load(note: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(note).ok()?).ok()
}
fn save(note: &Path, v: &Value) -> Result<(), String> {
    crate::atomic_write_bytes(note, v.to_string().as_bytes()).map_err(|e| format!("{}: {e}", note.display()))
}
/// several hooks run at once; one that cannot get the note within a second leaves it to the next one
fn lock(note: &Path) -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(note.with_extension("lock")).ok()?;
    (0..40).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(25));
        }
        f.try_lock().is_ok()
    })
    .then_some(f)
}
fn items(id: &str, parts: Vec<String>) -> Vec<Value> {
    parts.into_iter().map(|t| json!({"id": id, "text": t, "given": [], "seen": false})).collect()
}
fn record_from(record: &Path, from: u64) -> Result<Vec<String>, String> {
    let mut f = std::fs::File::open(record).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(from)).map_err(|e| e.to_string())?;
    let mut b = vec![];
    f.read_to_end(&mut b).map_err(|e| e.to_string())?;
    arrived(&String::from_utf8_lossy(&b))
}
fn mark_seen(items: &mut [Value], got: &[String]) {
    for i in items.iter_mut().filter(|i| i["seen"] == false) {
        let there = i["text"].as_str().is_some_and(|t| got.iter().any(|g| g.contains(t.trim_end())));
        i["seen"] = json!(there);
    }
}

/// A part hook says that it runs. Not written = not signed in: the start stays the old one.
pub fn sign_in(note: &Path, input: &Input, n: usize, now: u64) {
    let list = note.with_extension("here");
    let Some(_held) = lock(note) else { return };
    let mut all: Vec<Value> = load(&list).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    all.retain(|x| x[3].as_u64().is_some_and(|at| at + SIGNED_MS >= now));
    all.push(json!([n, input.session, input.source, now]));
    if let Err(e) = save(&list, &json!(all)) {
        eprintln!("[rules] {e}");
    }
}
/// Do all part hooks run in this very start? Asked by the start hook before it leaves the rules to them.
pub fn signed_in(note: &Path, input: &Input, wait: Duration, now: u64) -> bool {
    let list = note.with_extension("here");
    until(wait, || {
        let all = load(&list)?;
        let here = |n: usize| {
            all.as_array().into_iter().flatten().any(|x| {
                x[0] == n && x[1] == input.session.as_str() && x[2] == input.source.as_str() && x[3].as_u64().is_some_and(|at| at + SIGNED_MS >= now)
            })
        };
        (1..=HOOKS).all(here).then_some(())
    })
    .is_some()
}
fn until<T>(wait: Duration, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let t = Instant::now();
    loop {
        let found = look();
        if found.is_some() || t.elapsed() >= wait {
            return found;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
/// The start ends without rules: nobody waits for them.
pub fn nothing(note: &Path, input: &Input, now: u64) -> Result<(), String> {
    begin(note, input, None, "", "", "", now)
}
/// The role whose rules the hooks brought into this very conversation.
pub fn given(note: &Path, record: &Path) -> Option<String> {
    let this = conversation(record, "");
    let v = load(note).filter(|v| !this.is_empty() && v["session"] == this.as_str() && promises(v))?;
    v["seat"].as_str().map(String::from)
}
fn promises(v: &Value) -> bool {
    v["items"].as_array().is_some_and(|a| !a.is_empty())
}
/// the note of the start that is going on now
fn this_start(note: &Path, input: &Input, now: u64) -> Option<Value> {
    load(note).filter(|v| {
        let young = |ms| v["at"].as_u64().unwrap_or(0) + ms >= now;
        let same = input.session.is_empty() || v["session"] == input.session.as_str();
        // a start hook that could not read its input knows no conversation: its word counts for the start it fell into
        same && v["source"] == input.source.as_str() && young(SAME_START_MS) || v["session"] == "" && young(ON_ITS_WAY_MS)
    })
}
/// Some(true) = the parts come from their hooks, Some(false) = they do not, None = the start hook has not said it yet.
pub fn promised(note: &Path, input: &Input, wait: Duration, now: u64) -> Option<bool> {
    until(wait, || this_start(note, input, now)).map(|v| promises(&v))
}

/// One set for one seat: the parts of its start, and the sheets of the steps.
fn made(files: &Files, seat: &str, lane: &str, local: &str) -> Result<(Vec<Value>, Vec<super::deliver::Sheet>), String> {
    let c = cut(files, seat, lane, &super::personal_lines(files))?;
    let mut list = items("", parts(seat, &c.start));
    if !local.trim().is_empty() {
        list.extend(items("", parts(&format!("{seat}, the user's own file"), local)));
    }
    Ok((list, c.sheets))
}

/// The start hook, once the role is settled. `set` None = the rules are off or not switched on: the note says that nothing comes.
/// Beside it what it was made from, the word of `living_rules::in_force`. `local` = the user's own file beside the rules.
pub fn begin(note: &Path, input: &Input, set: Option<(&str, &Files)>, seat: &str, lane: &str, local: &str, now: u64) -> Result<(), String> {
    let mut list = vec![];
    let mut sheets = vec![];
    if let Some((_, files)) = set {
        let (start, steps) = made(files, seat, lane, local)?;
        list = start;
        let now_due = moments_of(seat, Event::Start(&input.source));
        for s in steps {
            if now_due.contains(&s.id) {
                list.extend(items(s.id, parts(&format!("{seat}, {}", s.id), &s.text)));
            }
            sheets.push(json!([s.id, s.text]));
        }
        if input.source == "resume" {
            if let Ok(got) = record_from(&input.record, 0) {
                mark_seen(&mut list, &got);
            }
        }
        for i in list.iter_mut().filter(|i| i["seen"] == false) {
            i["given"] = json!([now]);
        }
    }
    let asked: Vec<Value> = list.iter().map(|i| i["id"].clone()).collect();
    let from = std::fs::metadata(&input.record).map_or(0, |m| m.len());
    let v = json!({"session": input.session, "source": input.source, "seat": seat, "at": now, "from": from, "of": set.map(|s| s.0), "items": list,
        "sheets": sheets, "asked": asked, "told": false});
    let held = lock(note);
    let done = save(note, &v);
    drop(held);
    done
}

fn start_is_there(items: &[Value]) -> bool {
    items.iter().filter(|i| i["id"] == "").all(|i| i["seen"] == true)
}
/// What the note was made from, and for which seat, while that still matters: a part of the start has not arrived, or nobody had approved the
/// text. A seat that has its whole start out of an approved version keeps that version until its next start.
pub fn pending(note: &Path) -> Option<(String, String)> {
    let v = load(note).filter(promises)?;
    let of = v["of"].as_str().unwrap_or("").to_string();
    let open = of.starts_with(UNAPPROVED) || !start_is_there(v["items"].as_array()?);
    open.then(|| (of, v["seat"].as_str().unwrap_or("").to_string()))
}
/// Something else is in force now: what has not arrived is thrown away and made anew out of `set`, all of it. A start of which a part is
/// missing comes whole again; one that is there whole, out of an approved version, stays, with its steps. `on_its_way` = the part hooks run
/// right now and bring it.
pub fn renew(note: &Path, record: &Path, set: (&str, &Files), lane: &str, local: &str, on_its_way: Option<u64>) -> Result<(), String> {
    let (of, files) = set;
    let _held = lock(note).ok_or("the note is in use")?;
    let mut v = load(note).ok_or("the note is gone")?;
    if v["of"] == of {
        return Ok(()); // another hook was first
    }
    let seat = v["seat"].as_str().unwrap_or("").to_string();
    let mut old = v["items"].as_array().cloned().unwrap_or_default();
    if let Ok(got) = record_from(record, v["from"].as_u64().unwrap_or(0)) {
        mark_seen(&mut old, &got);
    }
    let whole = start_is_there(&old);
    if whole && !v["of"].as_str().unwrap_or("").starts_with(UNAPPROVED) {
        v["items"] = json!(old); // no hook had looked into the record yet: the seat keeps the approved version of its start
        return save(note, &v);
    }
    let (start, steps) = made(files, &seat, lane, local)?;
    let mut list = if whole { old.iter().filter(|i| i["id"] == "").cloned().collect() } else { start };
    for s in steps.iter().filter(|s| v["asked"].as_array().is_some_and(|a| a.iter().any(|x| x == s.id))) {
        let had: Vec<Value> = old.iter().filter(|i| i["id"] == s.id).cloned().collect();
        let keep = whole && had.iter().all(|i| i["seen"] == true);
        list.extend(if keep { had } else { items(s.id, parts(&format!("{seat}, {}", s.id), &s.text)) });
    }
    for i in list.iter_mut().filter(|i| i["seen"] == false) {
        i["given"] = json!(on_its_way.into_iter().collect::<Vec<_>>());
    }
    v["items"] = json!(list);
    v["sheets"] = steps.iter().map(|s| json!([s.id, s.text])).collect();
    v["of"] = json!(of);
    save(note, &v)
}

/// The n-th start hook: its part, or nothing. It waits for the hook that settles the role.
pub fn part(note: &Path, input: &Input, n: usize, wait: Duration, now: u64) -> Option<String> {
    let v = until(wait, || this_start(note, input, now))?;
    v["items"].get(n.checked_sub(1)?).filter(|i| i["seen"] == false).and_then(|i| i["text"].as_str()).map(String::from)
}

pub const HOOKS_BRING: &str = "Your rules come with this start, in parts that begin with '■ RULES'. Read them first, then go on with your own list.";
/// closes the rules inside a launch text
pub const END: &str = "■ END OF THE RULES";
/// The whole set as one text, for a seat that no hook serves: the parts of the start, the user's own file, the rules of every step.
pub fn whole(files: &Files, seat: &str, lane: &str, local: &str) -> Result<String, String> {
    let c = cut(files, seat, lane, &super::personal_lines(files))?;
    let mut all = parts(seat, &c.start);
    if !local.trim().is_empty() {
        all.extend(parts(&format!("{seat}, the user's own file"), local));
    }
    all.extend(c.sheets.iter().flat_map(|s| parts(&format!("{seat}, {}", s.id), &s.text)));
    Ok(format!("{}\n{END}\n", all.join("\n").trim_end()))
}
/// A launch text without its rules, because the hooks brought them. No such block = the text as it is: rather twice than never.
pub fn without(body: &str) -> String {
    let from = if body.starts_with("■ RULES 1/") { Some(0) } else { body.find("\n■ RULES 1/").map(|i| i + 1) };
    let close = format!("\n{END}\n");
    let Some((from, to)) = from.and_then(|f| body[f..].find(&close).map(|t| (f, f + t + close.len()))) else { return body.into() };
    let rest = format!("{}{}", &body[..from], body[to..].trim_start_matches('\n'));
    if rest.trim().is_empty() { HOOKS_BRING.into() } else { rest }
}

/// Before a tool, at a message, at the end of an answer.
pub fn check(note: &Path, input: &Input, now: u64) -> Answer {
    let mut out = Answer::default();
    if input.helper || !note.exists() {
        return out;
    }
    let Some(_held) = lock(note) else { return out };
    let Some(mut v) = load(note).filter(|v| v["session"] == input.session.as_str()) else { return out };
    let before = v.clone();
    let seat = v["seat"].as_str().unwrap_or("").to_string();
    let call = input.event == "PreToolUse";
    let due = match input.event.as_str() {
        "PreToolUse" => moments_of(&seat, Event::Call(&input.call)).into_iter().chain([MORE]).collect(),
        "UserPromptSubmit" => moments_of(&seat, Event::Message(&input.message)),
        _ => vec![],
    };
    for id in &due {
        let sheet = v["sheets"].as_array().and_then(|a| a.iter().find(|s| s[0] == *id)).and_then(|s| s[1].as_str()).map(String::from);
        let known = v["asked"].as_array().is_some_and(|a| a.iter().any(|x| x == id));
        if let (Some(text), false, Some(list)) = (sheet, known, v["items"].as_array_mut()) {
            list.extend(items(id, parts(&format!("{seat}, {id}"), &text)));
            v["asked"].as_array_mut().map(|a| a.push(json!(id)));
        }
    }
    let Some(mut list) = v["items"].as_array().cloned() else { return out };
    let given = |i: &Value| -> Vec<u64> { i["given"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect() };
    let end = std::fs::metadata(&input.record).map_or(0, |m| m.len());
    // the record is read only when something is on its way
    let (there, mut judged) = (end > 0, true);
    if list.iter().any(|i| i["seen"] == false && !given(i).is_empty()) {
        match record_from(&input.record, v["from"].as_u64().unwrap_or(0)) {
            Ok(got) => mark_seen(&mut list, &got),
            Err(_) => judged = false, // no new row yet, or not readable: nothing is called missing
        }
    } else {
        v["from"] = json!(end);
    }
    let (mut lost, all) = (vec![], list.iter().filter(|i| i["id"] == "").count());
    for (n, i) in list.iter_mut().enumerate().filter(|(_, i)| i["seen"] == false) {
        let (id, times) = (i["id"].as_str().unwrap_or("").to_string(), given(i));
        // the rules of the start and the sheet of this very step belong before the call
        let first = call && there && id != MORE && (id.is_empty() || due.contains(&id.as_str()));
        if times.last().is_some_and(|t| now < t + ON_ITS_WAY_MS) {
            out.hold |= first && !id.is_empty();
            continue;
        }
        if !times.is_empty() && !judged || input.event == "Stop" {
            continue;
        }
        if times.len() > if id.is_empty() { 2 } else { 1 } {
            lost.push(if id.is_empty() { format!("part {} of {all} of its rules", n + 1) } else { format!("the rules for '{id}'") });
            continue;
        }
        let text = i["text"].as_str().unwrap_or("").to_string();
        if out.text.is_empty() || chars(&out.text) + chars(&text) < PART_MAX {
            if !out.text.is_empty() {
                out.text.push('\n');
            }
            out.text.push_str(&text);
            out.hold |= first;
            i["given"] = json!(times.iter().copied().chain([now]).collect::<Vec<_>>());
        }
    }
    if !lost.is_empty() && v["told"] == false {
        out.tell = format!("{seat}: {} did not arrive, also when given again. The seat works on.", lost.join(", "));
        v["told"] = json!(true);
    }
    v["items"] = json!(list);
    // a note that cannot be written would give the same text with every call: then say nothing
    if v != before && save(note, &v).is_err() {
        return Answer::default();
    }
    out
}

/// did everything of this start arrive?
pub fn seen_whole(note: &Path) -> bool {
    load(note).and_then(|v| v["items"].as_array().map(|a| !a.is_empty() && a.iter().all(|i| i["seen"] == true))).unwrap_or(false)
}
/// the text of one step, for a seat that wants it earlier
pub fn sheet(note: &Path, id: &str) -> Option<String> {
    load(note)?["sheets"].as_array()?.iter().find(|s| s[0] == id)?[1].as_str().map(String::from)
}

#[cfg(test)]
#[path = "give_tests.rs"]
mod tests;
