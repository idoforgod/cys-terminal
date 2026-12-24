//! 0.15.6, CEO A5963 and A5975: which connector tool (`mcp__<server>__<tool>`) a seat may use. ONE table for every role; the hook
//! `role-capability-gate.sh` asks it through the hidden verb `cys connector-gate` and holds no list of its own.
//! - CSO, reviewers, planner read: a name on [`BRAINS`]/[`LISTED`] passes, every other name is refused, also one that nobody knows yet.
//! - Workers and heads work: a tool that sends, publishes, shares or deletes outside is ASKED, and so is a name that says nothing.
//!   Asked = refused at once with one line that says how the yes is written; no window, nobody waits (CEO A3830, A5975).
//! - Supervisors and the research run have stricter lists of their own in the hook and never come here.
//!
//! A further tool is opened with one command in the head's window (`cys connector allow`, CEO A5998). The daemon signs the opening, and
//! the closing too (only the head's seat can have that done); the reason stands in the refusal ledger. A line there without the signature
//! opens nothing and is named. No answer of the daemon = not open. What goes outside is never opened for good, for a reading role not at all.
use crate::refusing_checks::{self as checks, CONNECTOR_TOOL, MIN_REASON};
use std::path::Path;

const BRAINS: &[&str] = &["blog-brain", "coding-brain", "cysfuturist-brain", "design-brain", "javis-mgmt-brain", "video-brain"];
const BRAIN_TOOLS: &[&str] = &["search_cards", "get_card", "get_principles", "get_skill"];
/// Help texts and the like, by whole name.
const LISTED: &[&str] = &["mcp__claude_ai_claude_docs__guide"];
/// This computer's screen, this session or this folder: the name cannot say what a click sends (workers and heads, as before).
const OWN_SCREEN: &[&str] =
    &["computer-use", "chrome-devtools", "claude-in-chrome", "claude_browser", "remote-devices", "easel", "serena", "ccd_turn", "ccd_directory"];
const OUTSIDE: &[&str] = &[
    "send", "publish", "share", "shareable", "unshare", "delete", "trash", "untrash", "remove", "forward", "reply", "respond", "upload", "create",
    "update", "edit", "write", "append", "replace", "modify", "manage", "import", "copy", "move", "rename", "post", "comment", "invite", "pin",
    "unpin", "resolve", "declare", "set", "apply", "label", "unlabel", "mark", "unmark", "insert", "convert", "duplicate", "link", "run", "batch",
    "save", "sync", "add", "watch", "unwatch", "certify", "uncertify", "destructive", "public", "pipeline", "trigger", "exec", "execute",
    "dispatch", "submit", "deliver", "notify", "deploy", "export",
];
/// Outside as the first word (`email_report`), unless the name also says that it reads (`email_search`, `get_email`).
const OUTSIDE_ALONE: &[&str] = &["email", "mail"];
const READING: &[&str] = &[
    "get", "list", "search", "read", "find", "describe", "query", "fetch", "guide", "show", "status", "download", "view", "suggest", "usage",
    "info", "suggested", "check", "health", "analyze", "recent", "shared", "cross",
];
/// The roles a tool can be opened for.
pub const FAMILIES: &[&str] = &["cso", "reviewer", "planner", "worker", "master"];

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Pass,
    Refuse(String),
    /// Refused unless a signed, time-limited yes for [`approval_words`] is there.
    Ask(String),
}

pub fn is_connector(tool: &str) -> bool {
    tool.trim().to_ascii_lowercase().starts_with("mcp__")
}

/// `worker-5` is a worker, `reviewer-codex` a reviewer, `cso-1` a CSO.
pub fn family(role: &str) -> &str {
    let role = role.trim();
    FAMILIES.iter().copied().find(|f| role.starts_with(f)).unwrap_or(role)
}

/// What the yes is signed for. The whole name of the tool is one word of it, so a yes for one tool is none for another.
pub fn approval_words(tool: &str) -> String {
    format!("connector {}", tool.trim())
}

/// `createEvent` and `create_event` both say "create".
fn words(tool: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut small = false;
    for c in tool.chars() {
        if !c.is_alphanumeric() || (small && c.is_uppercase()) {
            out.push(String::new());
        }
        if c.is_alphanumeric() {
            out.last_mut().unwrap().extend(c.to_lowercase());
        }
        small = c.is_lowercase() || c.is_ascii_digit();
    }
    out.retain(|w| !w.is_empty());
    out
}

/// The server and whether the name says that it goes outside or that it reads. None = not a name of the form `mcp__<server>__<tool>`.
fn says(tool: &str) -> Option<(String, bool, bool)> {
    let tool = tool.trim();
    let (server, act) = tool.get("mcp__".len()..)?.split_once("__")?;
    let said = words(act);
    let has = |list: &[&str]| said.iter().any(|w| list.contains(&w.as_str()));
    let reads = has(READING);
    let outside = has(OUTSIDE) || (!reads && said.first().is_some_and(|w| OUTSIDE_ALONE.contains(&w.as_str())));
    is_connector(tool).then(|| (server.to_ascii_lowercase(), outside, reads))
}

fn only_reads(family: &str) -> bool {
    matches!(family, "cso" | "reviewer" | "planner")
}

/// May this tool be opened for good for this role? Ok = its name in the record.
fn openable(role: &str, tool: &str) -> Result<String, String> {
    let (family, tool) = (family(role), tool.trim());
    if !FAMILIES.contains(&family) {
        return Err(format!("--for 에는 이 가운데 하나를 적으세요: {}", FAMILIES.join(", ")));
    }
    let plain = tool.chars().all(|c| c.is_alphanumeric() || "_-.".contains(c)) && !tool.ends_with("__");
    let Some((_, outside, reads)) = says(tool).filter(|(server, ..)| plain && !server.is_empty()) else {
        return Err(format!("연결 도구의 이름이 아닙니다: {tool} (mcp__<서버>__<도구> 모양입니다)"));
    };
    if only_reads(family) && (outside || !reads) {
        return Err(format!("{tool} 은 {family} 자리에 열 수 없습니다. 이 자리에는 읽기만 한다고 이름이 말하는 도구만 열 수 있습니다. 필요한 일은 워커가 허락을 받아 합니다."));
    }
    if outside {
        return Err(format!("{tool} 은 바깥으로 보내거나 지우는 도구라 미리 열어 둘 수 없습니다. 쓸 때마다 허락을 적습니다: cys approval sign --prefix \"{}\" --ttl 1800 --cwd <그 자리의 폴더>", approval_words(tool)));
    }
    Ok(format!("{family} {tool}").to_ascii_lowercase())
}

pub fn decide(role: &str, tool: &str, opened: bool) -> Verdict {
    let tool = tool.trim();
    let name = tool.to_ascii_lowercase();
    let Some((server, outside, reads)) = says(tool) else {
        return Verdict::Refuse(format!("도구 이름을 알아볼 수 없습니다: {tool}"));
    };
    if LISTED.contains(&name.as_str()) || BRAINS.iter().any(|b| BRAIN_TOOLS.iter().any(|t| name == format!("mcp__{b}__{t}"))) {
        return Verdict::Pass;
    }
    let family = family(role);
    let can_open = openable(role, tool);
    if opened && can_open.is_ok() {
        return Verdict::Pass;
    }
    if only_reads(family) {
        let way = match can_open {
            Ok(_) => format!("부서장이 자기 창에서 이 명령으로 열 수 있습니다: cys connector allow {tool} --for {family} --reason \"<이유>\""),
            Err(_) => "이 자리에 열 수도 없습니다. 필요한 일은 워커가 허락을 받아 합니다.".to_string(),
        };
        return Verdict::Refuse(format!("이 자리({role})는 정해진 읽기 도구만 씁니다. {tool} 은 쓸 수 없습니다. 필요한 일이면 부서장에게 한 줄로 알리세요. {way}"));
    }
    if OWN_SCREEN.contains(&server.as_str()) || (reads && !outside) {
        return Verdict::Pass;
    }
    Verdict::Ask(format!(
        "{tool} 은 바깥으로 보내거나 지우는 도구일 수 있어 멈췄습니다. 이 일은 두고 다른 일을 계속하세요. 꼭 필요하면 부서장에게 한 줄로 알리고, 주인님이 허락하시면 부서장이 이 명령으로 적습니다(30분 동안 유효): cys approval sign --prefix \"{}\" --ttl 1800 --cwd <이 자리의 폴더>",
        approval_words(tool)
    ))
}

/// The whole question of the hook: decide, look for the yes, count by name (`cys refusals list`). `once` = a signed, time-limited yes
/// for these words; `holds` = see [`Daemon::holds`]. Ok = the tool runs, Err = the line for the seat. A record that cannot be written
/// changes no answer here: what goes outside stays refused.
pub fn judge(pack: &Path, role: &str, tool: &str, once: impl Fn(&str) -> bool, holds: impl Fn(&str) -> Option<bool>) -> Result<(), String> {
    let mut verdict = decide(role, tool, false);
    let mut unsigned = "";
    if verdict != Verdict::Pass {
        if let Some(name) = openable(role, tool).ok().filter(|name| recorded(pack, name)) {
            match is_open(&name, &holds) {
                true => verdict = decide(role, tool, true),
                false => unsigned = "\n기록에는 이 도구를 연 줄이 있지만 부서장의 서명이 없어 쓰지 않습니다.",
            }
        }
    }
    let count = |outcome: &str, why: &str| {
        let name = format!("{} {}", family(role), tool.trim());
        if let Err(e) = checks::count(pack, CONNECTOR_TOOL, &name, outcome, role, why) {
            eprintln!("[connector] 기록을 쓰지 못했습니다: {e}");
        }
    };
    let say = match verdict {
        Verdict::Pass => return Ok(()),
        Verdict::Ask(_) if once(&approval_words(tool)) => {
            count("allowed", "서명된 허락이 있습니다");
            return Ok(());
        }
        Verdict::Ask(say) | Verdict::Refuse(say) => say,
    };
    count("refused", &say);
    Err(say + unsigned)
}

// ------------------------------------------------------------------------------------------------ opened for good
pub const OPENED: &str = "opened";
const CLOSED: &str = "closed";
/// A tool can be opened and closed again this often.
const TURNS: u32 = 50;

/// What the verb does outside this module.
pub struct Daemon<'a> {
    /// Does the daemon hold a signed yes for these words, in this pack? None = no answer.
    pub holds: &'a dyn Fn(&str) -> Option<bool>,
    /// Has the daemon sign these words; it does so only for the head's seat. Ok = who signed, with the number of the signature.
    pub signs: &'a dyn Fn(&str) -> Result<String, String>,
    /// Title and text of a notice for the owner; it asks for no click.
    pub shows: &'a dyn Fn(&str, &str) -> Result<(), String>,
}

fn signed_words(what: &str, name: &str, turn: u32) -> String {
    format!("connector-{what} {name} {turn}")
}

/// An opening that was closed stays closed: the next one gets the next number. None = no answer, or no number left.
fn turn(name: &str, holds: &dyn Fn(&str) -> Option<bool>) -> Option<u32> {
    for n in 1..=TURNS {
        if !holds(&signed_words(CLOSED, name, n))? {
            return Some(n);
        }
    }
    None
}

fn is_open(name: &str, holds: &dyn Fn(&str) -> Option<bool>) -> bool {
    turn(name, holds).is_some_and(|n| holds(&signed_words(OPENED, name, n)) == Some(true))
}

fn rows(pack: &Path) -> Vec<checks::Row> {
    checks::read(pack).0.into_iter().filter(|r| r.check == CONNECTOR_TOOL).collect()
}

/// Is the last line about this name an opening?
fn recorded(pack: &Path, name: &str) -> bool {
    rows(pack).iter().rfind(|r| r.name == name && (r.outcome == OPENED || r.outcome == CLOSED)).is_some_and(|r| r.outcome == OPENED)
}

const NO_ANSWER: &str = "데몬이 답하지 않아 아무것도 바꾸지 않았습니다. 잠시 뒤 다시 하세요.";

/// `cys connector allow <tool> --for <role> --reason`. It counts when the reason is written, and that is the last step: what the owner
/// was not shown is not open.
pub fn open(pack: &Path, role: &str, tool: &str, reason: &str, daemon: &Daemon) -> Result<String, String> {
    let name = openable(role, tool)?;
    let reason = reason.trim();
    if reason.chars().count() < MIN_REASON {
        return Err(format!("이유를 {MIN_REASON}자 이상으로 적어 주세요. 이 이유는 기록에 남습니다."));
    }
    let n = turn(&name, daemon.holds).ok_or(NO_ANSWER)?;
    if is_open(&name, daemon.holds) && recorded(pack, &name) {
        return Ok(format!("이미 열려 있습니다: {name}"));
    }
    let by = (daemon.signs)(&signed_words(OPENED, &name, n))?;
    let body = format!("{name}\n이유: {reason}\n연 자리: {by}\n닫으려면 부서장에게 말씀하시면 됩니다. 명령: cys connector allow {} --for {} --remove", tool.trim(), family(role));
    if let Err(e) = (daemon.shows)("연결 도구 하나를 열었습니다", &body) {
        // what is signed and was not shown is taken back, so no later line can use it
        let back = (daemon.signs)(&signed_words(CLOSED, &name, n)).err().map(|e| format!(" (서명을 되돌리지도 못했습니다: {e})")).unwrap_or_default();
        return Err(format!("주인님께 알리지 못해 열지 않았습니다. 같은 명령을 다시 하세요: {e}{back}"));
    }
    checks::count(pack, CONNECTOR_TOOL, &name, OPENED, &by, reason).map_err(|e| format!("기록을 남기지 못해 열지 않았습니다: {e}"))?;
    Ok(format!("열었습니다. 다음 호출부터 쓸 수 있습니다: {name}"))
}

/// `cys connector allow <tool> --for <role> --remove`.
pub fn close(pack: &Path, role: &str, tool: &str, reason: &str, daemon: &Daemon) -> Result<String, String> {
    let name = format!("{} {}", family(role), tool.trim()).to_ascii_lowercase();
    let n = turn(&name, daemon.holds).ok_or(NO_ANSWER)?;
    if !(daemon.holds)(&signed_words(OPENED, &name, n)).ok_or(NO_ANSWER)? {
        return Err(format!("열려 있지 않습니다: {name}. 열린 도구 보기: cys connector allow --list"));
    }
    let by = (daemon.signs)(&signed_words(CLOSED, &name, n))?;
    checks::count(pack, CONNECTOR_TOOL, &name, CLOSED, &by, reason.trim()).map_err(|e| format!("닫았지만 기록을 남기지 못했습니다: {e}"))?;
    Ok(format!("닫았습니다: {name}"))
}

/// `cys connector allow --list`.
pub fn list(pack: &Path, holds: &dyn Fn(&str) -> Option<bool>) -> String {
    let mut out = format!("cso, reviewer, planner 자리가 처음부터 쓰는 도구:\n  {} (브레인: {})\n  {}\n더 열어 준 도구:\n", BRAIN_TOOLS.join(", "), BRAINS.join(", "), LISTED.join(", "));
    let mut last = std::collections::BTreeMap::new();
    rows(pack).into_iter().filter(|r| r.outcome == OPENED || r.outcome == CLOSED).for_each(|r| drop(last.insert(r.name.clone(), r)));
    let (open, rest): (Vec<_>, Vec<_>) = last.into_values().partition(|r| r.outcome == OPENED && is_open(&r.name, holds));
    open.iter().for_each(|r| out += &format!("  {} | {} | {} | {}\n", r.name, r.by, r.ts, r.why));
    if open.is_empty() {
        out += "  없음\n";
    }
    for r in rest.iter().filter(|r| r.outcome == OPENED) {
        out += &format!("부서장의 서명을 확인하지 못해 쓰지 않는 줄: {} | {} | {}\n", r.name, r.by, r.ts);
    }
    out
}

#[cfg(test)]
#[path = "connector_gate_tests.rs"]
mod tests;
