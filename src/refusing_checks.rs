//! 0.15.6 rows 10-II and 11: checks that REFUSE a step instead of writing about it. Each one has the same three parts: it refuses only
//! what the files themselves show, it has one way out (`cys refusals allow`, a written reason), and it is counted by name from the
//! first day (`cys refusals list`), so that a check which stops rightful work can be seen and loosened.
//!
//! - [`DONE_MISSING`]: "done" on an owner order whose own record says something was left, while the report names nothing left.
//! - [`TICKET_SPLIT`], [`TICKET_INPUT`], [`TICKET_DECISION`]: a ticket on its way from a head to a worker.
//! - [`ORDER_ORIGIN`]: an order line of the head office that does not say which order of the owner it comes from. Its way out is a
//!   flag of the send itself (`--no-origin "<reason>"`).
//! - [`CONNECTOR_TOOL`]: a connector tool a seat may not use (`cys::connector_gate`). Its way out is `cys connector allow`.
//! - [`SCRIPT_OUTSIDE`]: a script or an `ssh` call that sends something outside (`cys::script_gate`). Its way out is the owner's signed yes;
//!   a script that could not be read is counted as `unread`.
//! - [`APP_TOKEN`]: the app's token shown by a program that is not the app (`cys::app_only`). Its way out: the app itself, or the switch its refusal names.
//! - [`APPROVAL_KEY`]: an approval in the files that no daemon signed, or a key that cannot be read (`approval.rs`, `cys::approval_key`). Its way out: the approval is signed again.
//! - [`REVIEWER_FENCE`]: something a reviewer's window may not ask of the daemon (`cys::reviewer_fence`). Its way out: the head does it in its own window.
//! - [`SHELL_SIGN`]: a text the window that gets it would run as a command (`cys::shell_sign`). Its way out is a word before the sign.
//!
//! What cannot be judged is not refused: a report that is no text, or a ledger that cannot be written (nobody could take the way out
//! then), lets the step go on, and the step says so.
//! The ledger holds names, paths and reasons - never the text of a ticket or an order.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const DONE_MISSING: &str = "done-missing";
pub const TICKET_SPLIT: &str = "ticket-split";
pub const TICKET_INPUT: &str = "ticket-input";
pub const TICKET_DECISION: &str = "ticket-decision";
pub const ORDER_ORIGIN: &str = "order-origin";
pub const CONNECTOR_TOOL: &str = "connector-tool";
pub const SCRIPT_OUTSIDE: &str = "script-outside";
pub const REVIEWER_FENCE: &str = "reviewer-fence";
pub const APP_TOKEN: &str = "app-token";
pub const SHELL_SIGN: &str = "shell-sign";
pub const APPROVAL_KEY: &str = "approval-key";
pub const CHECKS: &[&str] = &[DONE_MISSING, TICKET_SPLIT, TICKET_INPUT, TICKET_DECISION, ORDER_ORIGIN, CONNECTOR_TOOL, SCRIPT_OUTSIDE, REVIEWER_FENCE, SHELL_SIGN, APP_TOKEN, APPROVAL_KEY];
/// A reason shorter than this is no reason (characters, not bytes).
pub const MIN_REASON: usize = 10;
/// A report or ticket larger than this is not read.
const READ_CAP: u64 = 4 << 20;

/// One line of the ledger. `outcome`: `refused` | `allowed` (the way out, `why` = the written reason) | `given` (a ticket went to the
/// worker `by`; `why` = the start of the ticket's sha256 at that moment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub ts: String,
    pub check: String,
    pub name: String,
    pub outcome: String,
    pub by: String,
    pub why: String,
}

pub fn ledger_path(pack: &Path) -> PathBuf {
    pack.join("round").join("_refusals").join("ledger.jsonl")
}

/// The rows, and how many lines could not be read as a row. A missing ledger is an empty one.
fn read_rows(pack: &Path) -> std::io::Result<(Vec<Row>, usize)> {
    let bytes = match std::fs::read(ledger_path(pack)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        other => other?,
    };
    let (mut rows, mut bad) = (Vec::new(), 0);
    for line in String::from_utf8_lossy(&bytes).lines().filter(|l| !l.trim().is_empty()) {
        match serde_json::from_str(line) {
            Ok(r) => rows.push(r),
            Err(_) => bad += 1,
        }
    }
    Ok((rows, bad))
}

pub fn read(pack: &Path) -> (Vec<Row>, usize) {
    read_rows(pack).unwrap_or_default()
}

/// One write per row, at the end of the file. A last line without its end (a write cut short) keeps its own line.
fn append(pack: &Path, check: &str, name: &str, outcome: &str, by: &str, why: &str) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let row = Row {
        ts: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        check: check.into(),
        name: name.into(),
        outcome: outcome.into(),
        by: by.into(),
        why: why.into(),
    };
    let path = ledger_path(pack);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(&path)?;
    let mut line = serde_json::to_string(&row).map_err(std::io::Error::other)? + "\n";
    if f.metadata()?.len() > 0 {
        let mut last = [0u8; 1];
        f.seek(SeekFrom::End(-1))?;
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            line.insert(0, '\n');
        }
    }
    f.write_all(line.as_bytes())
}

/// One row for a check that decides elsewhere (`cys::connector_gate`).
pub fn count(pack: &Path, check: &str, name: &str, outcome: &str, by: &str, why: &str) -> std::io::Result<()> {
    append(pack, check, name, outcome, by, why)
}

/// The way out: the written reason goes into the ledger, and this one name passes this one check from now on.
pub fn allow(pack: &Path, check: &str, name: &str, reason: &str, by: &str) -> Result<(), String> {
    if !CHECKS.contains(&check) {
        return Err(format!("그런 검사는 없습니다: {check}. 있는 검사: {}", CHECKS.join(", ")));
    }
    if check == ORDER_ORIGIN {
        return Err("이 검사는 미리 열어 둘 수 없습니다. 보내는 명령에 --no-origin \"<이유>\" 를 붙이세요.".into());
    }
    if check == SCRIPT_OUTSIDE {
        return Err("바깥으로 보내는 스크립트는 이 명령으로 열리지 않습니다. 주인님의 허락을 부서장이 적습니다: cys approval sign (막힌 줄에 명령이 그대로 있습니다)".into());
    }
    if check == CONNECTOR_TOOL {
        return Err("연결 도구는 이 명령으로 열리지 않습니다. 부서장이 자기 창에서 엽니다: cys connector allow <도구> --for <역할> --reason \"<이유>\"".into());
    }
    if check == REVIEWER_FENCE {
        return Err("검토자 자리에서 막힌 일은 이 명령으로 열리지 않습니다. 필요한 일이면 부서장이 자기 창에서 합니다.".into());
    }
    if check == SHELL_SIGN {
        return Err("느낌표(!)로 시작하는 글은 이유를 적어도 나가지 않습니다. 맨 앞의 느낌표를 빼거나 그 앞에 말을 붙여 보내세요.".into());
    }
    if check == APP_TOKEN {
        return Err("앱의 확인값은 이 명령으로 열리지 않습니다. 앱을 다시 시작하세요. 직접 만든 앱이면 막힌 줄에 적힌 파일을 만드세요.".into());
    }
    if check == APPROVAL_KEY {
        return Err("승인은 이 명령으로 열리지 않습니다. master 가 `cys approval sign` 으로 다시 서명하게 하세요.".into());
    }
    let reason = reason.trim();
    if reason.chars().count() < MIN_REASON {
        return Err(format!("이유를 {MIN_REASON}자 이상으로 적어 주세요. 이 이유는 기록에 남고 목록에 보입니다."));
    }
    append(pack, check, name, "allowed", by, reason).map_err(|e| format!("기록을 남기지 못해 통과시키지 않았습니다: {e}"))
}

/// A refusal that is not excused: counted by name, and its text ends with the way out. `who` = the role that was refused. Ok = it goes
/// on: excused (""), or not judged, with the reason - without a record there is no way out, so there is no refusal either.
fn settle(pack: &Path, check: &str, name: &str, who: &str, what: String) -> Result<String, String> {
    let no_record = |e: std::io::Error| format!("{check}: 기록을 쓸 수 없어 막지 않았습니다 ({e})");
    match read_rows(pack) {
        Err(e) => return Ok(no_record(e)),
        Ok((rows, _)) if rows.iter().any(|r| r.outcome == "allowed" && r.check == check && r.name == name) => return Ok(String::new()),
        Ok(_) => {}
    }
    if let Err(e) = append(pack, check, name, "refused", who, what.lines().next().unwrap_or_default()) {
        return Ok(no_record(e));
    }
    Err(format!("{what}\n그대로 가야 할 이유가 있으면 적고 다시 하세요: cys refusals allow {check} \"{name}\" --reason \"<이유>\""))
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a fixed pattern"))
}

// ------------------------------------------------------------------------------------------------ done-missing
/// What the order ledger knows when a head closes an order as done. `said` = the close evidence, the ticked lines, the worker's claim.
#[derive(Debug, Deserialize)]
pub struct DoneAsk {
    pub oid: String,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub said: Vec<String>,
    pub artifact: PathBuf,
}

/// A step that goes on. `lines` = what was left; `not_judged` = why a check could not say anything ("" = it looked).
#[derive(Debug, Default, PartialEq)]
pub struct Left {
    pub lines: Vec<String>,
    pub not_judged: String,
}

/// The number a word is: 3 of "3", "3건", "3/12". "0a1b2c3" is a name.
fn number(word: &str) -> Option<u64> {
    let (digits, rest) = word.split_at(word.find(|c: char| !c.is_ascii_digit()).unwrap_or(word.len()));
    (rest.starts_with('/') || !rest.contains(|c: char| c.is_ascii_alphanumeric())).then(|| digits.parse().ok()).flatten()
}

/// Does this line say that something was left undone? Read inside its own part of the sentence. "now pass" = it was done since;
/// else a count in front decides ("3 skipped"); else a zero or a "nothing" / "없음" means the opposite.
pub fn says_left(line: &str) -> bool {
    static LEFT: OnceLock<Regex> = OnceLock::new();
    static FROM: OnceLock<Regex> = OnceLock::new();
    static SINCE: OnceLock<Regex> = OnceLock::new();
    let left = re(
        &LEFT,
        r"(?i)\bnot done\b|\bnot measured\b|\bnot tested\b|\bnot run\b|\bskipped\b|\bleft open\b|\bleft undone\b|\bnot finished\b|하지 못했|하지 못함|못 했|측정하지 않|재지 못|건너뛰었|건너뛴|남은 일|미완료",
    );
    let from = re(&FROM, r"(?i)[.,;:(]|\b(?:so|because|therefore|but)\b|때문에|그래서|하지만");
    let since = re(&SINCE, r"(?i)\bnow\s+(?:all\s+)?(?:pass|run|ran|done|green|measured|tested|finished|closed|fixed|covered|ok)|이제|지금은");
    let plain = |text: &str| -> Vec<String> {
        text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect()
    };
    left.find_iter(line).any(|m| {
        let start = from.find_iter(&line[..m.start()]).last().map_or(0, |x| x.end());
        let end = line[m.end()..].find(['.', ',', ';', ')']).map_or(line.len(), |i| m.end() + i);
        if since.is_match(&line[m.end()..end]) {
            return false;
        }
        let (before, after) = (plain(&line[start..m.start()]), plain(&line[m.end()..end]));
        if before.last().and_then(|w| number(w)).is_some_and(|n| n > 0) {
            return true;
        }
        let word = |w: &String| matches!(w.as_str(), "no" | "none" | "nothing" | "never" | "zero" | "without" | "없이" | "previously" | "earlier" | "이전에");
        let nothing = |w: &String| number(w) == Some(0) || (w.starts_with('없') && w != "없어" && !w.starts_with("없어서"));
        let opposite = before.iter().any(|w| word(w) || number(w) == Some(0))
            || after.first().is_some_and(|w| w == "none" || w == "nothing" || (w == "again" && m.as_str().eq_ignore_ascii_case("not run")))
            || after.iter().take(3).any(nothing);
        !opposite
    })
}

/// Does the report name something that was left? A part that says "none" names nothing, and neither does "all remaining rows were done".
fn report_names_left(report: &str) -> bool {
    static PART: OnceLock<Regex> = OnceLock::new();
    static NONE: OnceLock<Regex> = OnceLock::new();
    static FINISHED: OnceLock<Regex> = OnceLock::new();
    let part = re(
        &PART,
        r"(?i)not done|left open|what is missing|still missing|still open|remaining|not measured|deferred|postponed|omitted|out of scope|빠진 것|남은 것|남은 일|하지 않은 것|하지 못한 것|못 한 것|미룬 것",
    );
    let none = re(&NONE, r"(?i)^\W*(?:none|nothing|no|0\s*(?:건|개|items?|rows?)?|(?:해당\s*)?없음|없습니다)\W*$");
    let finished = re(&FINISHED, r"(?i)\bremaining\b[^.:]*\b(?:completed|done|finished|closed|passed|fixed|merged|green)\b");
    let open = |l: &str| ["not ", "n't", "kept", "still", "except"].iter().any(|w| l.to_lowercase().contains(w));
    let lines: Vec<&str> = report.lines().collect();
    lines.iter().enumerate().any(|(i, l)| {
        says_left(l)
            || part.find(l).is_some_and(|m| {
                let body = value(&l[m.end()..], &lines[i + 1..]);
                !body.is_empty() && !none.is_match(&body) && !(finished.is_match(l) && !open(l))
            })
    })
}

/// What stands behind a field or heading: the rest of its line, else the next line that says something (three lines at most, and not
/// past the next heading).
fn value(rest: &str, below: &[&str]) -> String {
    let says = |t: &&str| t.contains(char::is_alphanumeric);
    Some(rest).filter(says).or_else(|| below.iter().copied().take(3).take_while(|l| !l.trim_start().starts_with('#')).find(says)).unwrap_or_default().to_string()
}

/// The word lists above are English and Korean: a text without Korean and with almost no common English word is in another language.
fn is_readable_language(report: &str) -> bool {
    static COMMON: OnceLock<Regex> = OnceLock::new();
    let words = report.split_whitespace().count();
    let common = re(&COMMON, r"(?i)\b(?:the|and|is|are|were|of|to|not|all|no|with|for|this|that)\b").find_iter(report).count();
    report.contains(|c: char| ('가'..='힣').contains(&c)) || common * 20 >= words.max(1) || (words < 5 && report.is_ascii())
}

/// A file as text; None = it is not there, no plain file, too large, or not text.
fn read_text(path: &Path) -> Option<String> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() || m.len() > READ_CAP {
        return None;
    }
    std::fs::read(path).ok().filter(|b| !b.contains(&0)).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Ok = the step goes on with the lines that say what was left (they go into the close record and the final report). Err = refused, in
/// the owner's language.
pub fn done(pack: &Path, ask: &DoneAsk) -> Result<Left, String> {
    let lines: Vec<String> = ask.said.iter().map(|s| s.trim()).filter(|s| says_left(s)).map(String::from).collect();
    if lines.is_empty() {
        return Ok(Left::default());
    }
    let not_judged = match read_text(&ask.artifact) {
        None => format!("{DONE_MISSING}: 보고서를 글로 읽을 수 없어 판단하지 않았습니다"),
        Some(t) if report_names_left(&t) => String::new(),
        Some(t) if !is_readable_language(&t) => format!("{DONE_MISSING}: 보고서가 한국어도 영어도 아니어서 판단하지 않았습니다"),
        Some(_) => {
            let what = format!(
                "아직 「완료」로 적을 수 없습니다. 끝내지 못한 것이 기록에는 있는데 보고서에는 없습니다.\n기록에 있는 말:\n{}\n보고서 {} 에 「하지 못한 것」을 적고 다시 닫으세요.",
                lines.iter().map(|l| format!("  - {}", l.chars().take(200).collect::<String>())).collect::<Vec<_>>().join("\n"),
                ask.artifact.display()
            );
            settle(pack, DONE_MISSING, &ask.oid, &ask.by, what)?
        }
    };
    Ok(Left { lines, not_judged })
}

// ------------------------------------------------------------------------------------------------ tickets
/// A named file: absolute, or under the lane's pack, or under its `round/`.
fn find(pack: &Path, word: &str) -> Option<PathBuf> {
    let p = Path::new(word);
    let tries = if p.is_absolute() { vec![p.to_path_buf()] } else { vec![pack.join(p), pack.join("round").join(p)] };
    tries.into_iter().find(|x| x.exists())
}

/// Words that can be file names: no spaces, brackets or quotes; a full stop or colon at the end is the sentence's.
fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| c.is_whitespace() || "()[],;\"'`<>".contains(c)).map(|w| w.trim_end_matches(['.', ':'])).filter(|w| !w.is_empty())
}

/// A path that says where it is, up to a file with an ending. Folders, patterns and bare names are not judged.
fn is_placed_file(word: &str) -> bool {
    static FILE: OnceLock<Regex> = OnceLock::new();
    let placed = Path::new(word).is_absolute() || ["round/", "tickets", "_evidence/", "_reviews/"].iter().any(|s| word.starts_with(s));
    placed
        && word.contains(['/', '\\'])
        && !word.contains("..")
        && !word.contains(['*', '?', '{', '|', '$', '…'])
        && re(&FILE, r"(?i)\.(md|txt|json|jsonl|tsv|csv|rs|py|sh|ts|toml|log|html|pdf)$").is_match(word)
}

/// The ticket files a line names: `TICKET*.md` / `.txt`, as written. The second half is the file when it is there.
pub fn tickets_named(pack: &Path, body: &str) -> Vec<(String, Option<PathBuf>)> {
    let mut out: Vec<(String, Option<PathBuf>)> = Vec::new();
    for w in words(body) {
        let name = w.rsplit(['/', '\\']).next().unwrap_or(w).to_lowercase();
        if name.starts_with("ticket") && (name.ends_with(".md") || name.ends_with(".txt")) && !out.iter().any(|(x, _)| x == w) {
            out.push((w.to_string(), find(pack, w)));
        }
    }
    out
}

/// The workers the first line of a ticket is addressed to (`-> worker, worker-3`); brackets without an arrow hold a remark.
fn addressed(ticket: &str) -> Vec<String> {
    static REMARK: OnceLock<Regex> = OnceLock::new();
    static TO: OnceLock<Regex> = OnceLock::new();
    static ONE: OnceLock<Regex> = OnceLock::new();
    let first = ticket.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
    let keep = |c: &regex::Captures| if c[0].contains("->") || c[0].contains('→') { c[0].to_string() } else { " ".into() };
    let first = re(&REMARK, r"\([^)]*\)").replace_all(first, keep).into_owned();
    let list = re(&TO, r"(?:->|→)\s*((?:worker(?:-\d+)?(?:\s+\d+)?\s*(?:,|and\b|\+|&|및|과|와)?\s*)+)");
    let mut out: Vec<String> = Vec::new();
    if let Some(c) = list.captures(&first) {
        for m in re(&ONE, r"worker(?:-\d+)?").find_iter(&c[1]) {
            if !out.iter().any(|x| x == m.as_str()) {
                out.push(m.as_str().to_string());
            }
        }
    }
    out
}

fn names_integrator(text: &str) -> bool {
    static INT: OnceLock<Regex> = OnceLock::new();
    let seat = r"(?:worker(?:-\d+)?|master|head|reviewer(?:-\w+)?|(?:surface|seat)[: ]?\d+|\d{3})";
    re(&INT, &format!(r"(?i)(?:integrat\w*|통합|합치는|합칠)[^\n.]{{0,40}}?\b{seat}\b|\b{seat}\b[^\n.]{{0,40}}?(?:integrat\w*|통합|합친|합칠)")).is_match(text)
}

fn says_handover(line: &str) -> bool {
    static HAND: OnceLock<Regex> = OnceLock::new();
    re(&HAND, r"(?i)hand(?:s|ed)?[ -]?over|takes? over|took over|moves? to you|moved to you|reassigned|now yours|continues? (?:where|from|after)\b|instead of worker|replaces worker|from worker|이어받|이어서|넘겨|인계").is_match(line)
}

/// Said of the whole ticket: in its first line, or as a line of its own. "open the config read-only" inside a code ticket is not it.
fn is_read_only(ticket: &str) -> bool {
    static ANY: OnceLock<Regex> = OnceLock::new();
    static LINE: OnceLock<Regex> = OnceLock::new();
    let first = ticket.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
    re(&ANY, r"(?i)read[ -]only|measure only|\bno code\b|읽기만|측정만").is_match(first)
        || re(&LINE, r"(?im)^\W*(?:(?:rules?|kind|mode|scope)\W+)?(?:(?:read[ -]only|measure only)(?:\W*$|\s*[:;,.(]|\s+(?:ticket|task|work|review|count|check|study|notes?)\b)|no code\b|읽기만|측정만)").is_match(ticket)
}

/// The files a ticket tells the worker to read: on a line that starts with read / input (up to the first word about writing), and in the
/// list under such a heading.
fn files_to_read(ticket: &str) -> Vec<&str> {
    static READ: OnceLock<Regex> = OnceLock::new();
    static HEADING: OnceLock<Regex> = OnceLock::new();
    static ITEM: OnceLock<Regex> = OnceLock::new();
    static WRITE: OnceLock<Regex> = OnceLock::new();
    let heads = r"(?:read first|must read|read|input files?|inputs?)(?:[\s:：*]|$)|읽을 ?것|읽을 파일|입력 ?파일|입력\s*[:：]";
    let read = re(&READ, &format!(r"(?i)^\W*(?:{heads})"));
    let heading = re(&HEADING, &format!(r"(?i)^\W*(?:{heads})\W*$"));
    let item = re(&ITEM, r"^\s*(?:[-*•]|\d+[.)])\s");
    let write = re(&WRITE, r"(?i)\b(?:writes?|writing|outputs?|saves?|creates?|produces?|deliver|verdict)\b|쓰|저장|만들");
    let (mut out, mut under) = (Vec::new(), false);
    for l in ticket.lines().filter(|l| !l.trim().is_empty()) {
        under = heading.is_match(l) || (under && item.is_match(l));
        if under || read.is_match(l) {
            out.extend(words(&l[..write.find(l).map_or(l.len(), |m| m.start())]).filter(|w| is_placed_file(w)));
        }
    }
    out
}

/// A line may name a ticket that is still to be written ("write round/tickets/TICKET-N.md"): one of the words just before it says so.
fn is_announced(line: &str, named: &str) -> bool {
    let before = line.split(named).next().unwrap_or_default();
    before.split_whitespace().rev().take(5).any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        ["write", "create", "draft", "wait", "coming", "만들", "작성", "기다"].iter().any(|s| w.starts_with(s))
    })
}

/// Fields "OWNER DECISION" of a ticket that name no place: no date, order number, file or commit. "pending" is no decision yet.
fn has_unplaced_decision(ticket: &str) -> bool {
    static FIELD: OnceLock<Regex> = OnceLock::new();
    static PLACE: OnceLock<Regex> = OnceLock::new();
    static OPEN: OnceLock<Regex> = OnceLock::new();
    let field = re(&FIELD, r"(?i)^\W*(?:owner decision|owner's decision|오너 결정|주인님? 결정)\W*?(?:[:：](.*))?$");
    let place = re(&PLACE, r"(?i)20\d\d-?\d\d-?\d\d|\.(?:jsonl?|md|txt|pdf|html)\b|\bO-20\d{6}|\bA\d{3,6}\b|\b[0-9a-f]{7,40}\b");
    let open = re(&OPEN, r"(?i)^\W*(?:pending|open|none|tbd|waiting|not yet|미정|대기|없음|아직)");
    let lines: Vec<&str> = ticket.lines().collect();
    lines.iter().enumerate().any(|(i, l)| {
        field.captures(l).is_some_and(|c| {
            let said = value(c.get(1).map_or("", |m| m.as_str()), &lines[i + 1..]);
            !said.is_empty() && !open.is_match(&said) && !place.is_match(&said)
        })
    })
}

/// Who takes a ticket out of one send. A line to several workers may name the ticket of one of them: the ticket says whose it is.
fn getters(addressed: &[String], to: &[String]) -> Vec<String> {
    match addressed {
        [one] if to.contains(one) => vec![one.clone()],
        _ => to.to_vec(),
    }
}

/// One ticket on its way to the workers `to`, all of one send: `named` as the line writes it, `file` when it is there. Err = do not send.
/// Ok = the reasons why a check could not judge.
fn ticket(pack: &Path, named: &str, file: Option<&Path>, line: &str, to: &[String]) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let Some(file) = file else {
        if is_placed_file(named) && !is_announced(line, named) {
            notes.push(settle(pack, TICKET_INPUT, named, "master", format!("보내지 않았습니다. 이 티켓 파일이 없습니다: {named}\n경로를 고치고 다시 보내세요."))?);
        }
        return Ok(notes);
    };
    let name = file.display().to_string();
    let Some(text) = read_text(file) else { return Ok(notes) };

    let gone: Vec<&str> = files_to_read(&text).into_iter().filter(|w| find(pack, w).is_none()).collect();
    if !gone.is_empty() {
        let what = format!("보내지 않았습니다. 티켓이 읽으라고 한 파일이 없습니다: {}\n경로를 고치거나 파일을 먼저 만드세요.", gone.join(", "));
        notes.push(settle(pack, TICKET_INPUT, &name, "master", what)?);
    }
    if has_unplaced_decision(&text) {
        let what = "보내지 않았습니다. 티켓이 주인님의 결정을 적었는데, 어디서 나온 말인지가 없습니다.\n그 줄에 날짜, 지시 번호, 파일 중 하나를 적으세요.";
        notes.push(settle(pack, TICKET_DECISION, &name, "master", what.into())?);
    }

    let addressed = addressed(&text);
    let to = getters(&addressed, to);
    let rows = read(pack).0;
    let had: Vec<&str> = rows.iter().filter(|r| r.check == TICKET_SPLIT && r.outcome == "given" && r.name == name).map(|r| r.by.as_str()).collect();
    let at_once = addressed.len() > 1 || to.len() > 1;
    let is_new = to.iter().any(|w| !had.contains(&w.as_str()));
    let excused = is_read_only(&text) || names_integrator(&text) || names_integrator(line) || (!at_once && says_handover(line));
    if is_new && (at_once || !had.is_empty()) && !excused {
        let mut seats: Vec<&str> = had.iter().copied().chain(addressed.iter().chain(&to).map(String::as_str)).collect();
        seats.sort_unstable();
        seats.dedup();
        let what = format!(
            "보내지 않았습니다. 한 티켓을 두 워커가 나눠 맡는데 합칠 담당이 없습니다: {}\n티켓에 「integrator: <자리 이름>」을 적거나, 넘겨주는 일이면 보내는 줄에 「hand-over from <워커>」를 적으세요.",
            seats.join(", ")
        );
        notes.push(settle(pack, TICKET_SPLIT, &name, "master", what)?);
    }
    Ok(notes)
}

/// What may go out: who gets which ticket (seat number, file, worker), and why a check could not judge.
#[derive(Debug, Default, PartialEq)]
pub struct Sendable {
    pub gets: Vec<(u64, PathBuf, String)>,
    pub not_judged: Vec<String>,
}

/// Every ticket a line names, for all the workers of this one send. `roles` = seat number -> role, as the daemon says. Only a head
/// (`master`) is looked at, and only on its way to a worker.
pub fn send(pack: &Path, roles: &BTreeMap<u64, String>, me: u64, to: &[u64], line: &str) -> Result<Sendable, String> {
    let mut out = Sendable::default();
    let workers: Vec<(u64, String)> =
        to.iter().filter_map(|s| roles.get(s).map(|r| (*s, r.clone()))).filter(|(_, r)| r == "worker" || r.starts_with("worker-")).collect();
    if workers.is_empty() || roles.get(&me).map(String::as_str) != Some("master") {
        return Ok(out);
    }
    let names: Vec<String> = workers.iter().map(|(_, w)| w.clone()).collect();
    for (named, file) in tickets_named(pack, line) {
        out.not_judged.extend(ticket(pack, &named, file.as_deref(), line, &names)?.into_iter().filter(|n| !n.is_empty()));
        if let Some(f) = file {
            let takes = getters(&read_text(&f).map(|t| addressed(&t)).unwrap_or_default(), &names);
            out.gets.extend(workers.iter().filter(|(_, w)| takes.contains(w)).map(|(s, w)| (*s, f.clone(), w.clone())));
        }
    }
    Ok(out)
}

/// The line reached `seat`: its worker has these tickets now. A failed write only means that a later split is not seen.
pub fn sent(pack: &Path, gets: &[(u64, PathBuf, String)], seat: u64) {
    for (_, file, worker) in gets.iter().filter(|(s, _, _)| *s == seat) {
        let name = file.display().to_string();
        if !read(pack).0.iter().any(|r| r.outcome == "given" && r.name == name && r.by == *worker) {
            let sha = read_text(file).map(|t| crate::pack::sha256_hex(t.as_bytes())[..16].to_string()).unwrap_or_default();
            let _ = append(pack, TICKET_SPLIT, &name, "given", worker, &sha);
        }
    }
}

// ------------------------------------------------------------------------------------------------ order-origin (CEO A5961)
/// One order of the owner, as `javis_open_orders.py open --all --json` prints it (the first line comes masked).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Order {
    pub oid: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub at: f64,
    #[serde(default)]
    pub first_line: String,
    #[serde(default)]
    pub close: serde_json::Value,
}

/// What the sender said about the origin of the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Said<'a> {
    Nothing,
    Order(&'a str),
    NoOrder(&'a str),
}

/// The origin as the request carries it: the order's id, "none" (the sender said there is none), or nothing. `note` = why it was not judged.
#[derive(Debug, Default, PartialEq)]
pub struct Origin {
    pub field: Option<String>,
    pub note: String,
}

/// The ledger's rows; None = it could not be read (an empty answer is an empty list).
pub fn orders(json_lines: &str) -> Option<Vec<Order>> {
    json_lines.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).ok()).collect()
}

/// A line that hands an order down begins with the order mark. The team tool's own line ("[CEO 지시 · 편성 ...]") hands none down.
pub fn hands_down(line: &str) -> bool {
    let l = line.trim_start();
    l.starts_with("[CEO handdown") || l.strip_prefix("[CEO 지시").is_some_and(|rest| !rest.trim_start().starts_with("· 편성"))
}

/// The lane of the sender is the one of its own pack: the CEO sends with the socket of the department.
pub fn is_head_office(pack: &Path) -> bool {
    pack.file_name().is_some_and(|n| !n.to_string_lossy().starts_with("pack-dept-"))
}

fn ago(seconds: f64) -> String {
    match seconds.max(0.0) as u64 / 60 {
        m @ 0..=59 => format!("{m}분 전"),
        m @ 60..=1439 => format!("{}시간 전", m / 60),
        m => format!("{}일 전", m / 1440),
    }
}

/// The open orders, newest first, and the two ways to go on. Nothing is chosen for the sender, also when only one order is open.
fn offer(orders: &[Order], now: f64) -> String {
    let mut open: Vec<&Order> = orders.iter().filter(|o| o.state == "open" || o.state == "claimed").collect();
    open.sort_by(|a, b| b.at.total_cmp(&a.at));
    let mut out = if open.is_empty() { "열린 주인님 지시가 없습니다.\n".to_string() } else { "열린 주인님 지시 (새 것부터):\n".to_string() };
    for o in open.iter().take(5) {
        out += &format!("  {} | {} | {}\n", o.oid, ago(now - o.at), o.first_line.chars().take(60).collect::<String>());
    }
    if open.len() > 5 {
        out += &format!("  그 밖에 {}건\n", open.len() - 5);
    }
    out + "둘 중 하나를 붙여 다시 보내세요:\n  --origin <지시 번호>      그 지시에서 나온 일입니다\n  --no-origin \"<이유>\"    주인님 지시에서 나온 일이 아닙니다 (이유 10자 이상, 기록에 남습니다)"
}

/// An order line on its way down. `orders` = the sender's own ledger (None = it could not be read), `to` = the seats it goes to.
/// Err = do not send. The id may name one part of an order (`O-...-67a53634.1`).
pub fn origin(pack: &Path, orders: Option<&[Order]>, now: f64, to: &str, line: &str, said: Said) -> Result<Origin, String> {
    let name = format!("{to} {}", &crate::pack::sha256_hex(line.as_bytes())[..8]);
    let no_record = |e: std::io::Error| format!("{ORDER_ORIGIN}: 기록을 쓸 수 없어 막지 않았습니다 ({e})");
    let refuse = |field: Option<String>, what: String| match append(pack, ORDER_ORIGIN, &name, "refused", "head-office", what.lines().next().unwrap_or_default()) {
        Ok(()) => Err(what),
        Err(e) => Ok(Origin { field, note: no_record(e) }),
    };
    let unread = || format!("{ORDER_ORIGIN}: 주인님 지시 목록을 읽지 못해 판단하지 않았습니다");
    match said {
        Said::NoOrder(why) if why.trim().chars().count() < MIN_REASON => {
            refuse(Some("none".into()), format!("보내지 않았습니다. --no-origin 의 이유를 {MIN_REASON}자 이상으로 적어 주세요. 이 이유는 기록에 남습니다."))
        }
        Said::NoOrder(why) => {
            let note = append(pack, ORDER_ORIGIN, &name, "allowed", "head-office", why.trim()).map_or_else(no_record, |()| String::new());
            Ok(Origin { field: Some("none".into()), note })
        }
        Said::Order(id) => {
            let field = Some(id.to_string());
            let Some(orders) = orders else { return Ok(Origin { field, note: unread() }) };
            let whole = id.rsplit_once('.').filter(|(_, part)| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())).map_or(id, |(o, _)| o);
            match orders.iter().find(|o| o.oid == whole) {
                None => refuse(field, format!("보내지 않았습니다. 그런 지시 번호가 없습니다: {id}\n{}", offer(orders, now))),
                Some(o) if o.state == "closed" => {
                    let kind = o.close["close_kind"].as_str().unwrap_or("?");
                    let when = o.close["ts"].as_f64().map_or_else(String::new, |ts| format!(", {}", ago(now - ts)));
                    refuse(field, format!("보내지 않았습니다. 이미 닫힌 지시입니다: {id} ({kind}{when})\n{}", offer(orders, now)))
                }
                Some(_) => Ok(Origin { field, note: String::new() }),
            }
        }
        Said::Nothing => {
            let Some(orders) = orders else { return Ok(Origin { field: None, note: unread() }) };
            refuse(None, format!("보내지 않았습니다. 이 줄이 주인님의 어느 지시에서 나왔는지 적혀 있지 않습니다.\n{}", offer(orders, now)))
        }
    }
}

// ------------------------------------------------------------------------------------------------ the list
/// The count by name since `since` (an ISO time, "" = everything): what was stopped, how often, and which reason let it pass.
pub fn list(pack: &Path, since: &str) -> String {
    let (rows, bad) = match read_rows(pack) {
        Ok(read) => read,
        Err(e) => return format!("기록을 읽지 못했습니다: {} ({e})\n", ledger_path(pack).display()),
    };
    let rows: Vec<&Row> = rows.iter().filter(|r| r.ts.as_str() >= since).collect();
    let mut out = String::new();
    for check in CHECKS {
        let of = |outcome: &str| rows.iter().filter(|r| r.check == *check && r.outcome == outcome).collect::<Vec<_>>();
        let (refused, mut allowed) = (of("refused"), of("allowed"));
        allowed.extend(of(crate::connector_gate::OPENED));
        out += &format!("{check}: 막음 {}번, 이유를 적고 지나감 {}번\n", refused.len(), allowed.len());
        let mut names: Vec<&str> = refused.iter().chain(allowed.iter()).map(|r| r.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        for n in names {
            let count = refused.iter().filter(|r| r.name == n).count();
            let why = allowed.iter().rev().find(|r| r.name == n).map(|r| format!(" | 지나간 이유: {}", r.why)).unwrap_or_default();
            out += &format!("  {n} | 막음 {count}번{why}\n");
        }
    }
    if bad > 0 {
        out += &format!("읽지 못한 기록 줄: {bad}\n");
    }
    out
}

#[cfg(test)]
#[path = "refusing_checks_tests.rs"]
mod tests;
