//! CEO A5982 a, the first part of the reviewer's fence: what the window of a reviewer may ask of the daemon. A reviewer reads everything and reports; it opens no
//! window, types into no bare shell, answers no question that was put to somebody else, presses no key in another window and takes no other role.
//!
//! The judgement is pure: the daemon hands in what it knows of the window that is named and of the question that is answered. What is not named here is refused, and
//! every refusal is counted by name (`cys refusals list`). The way out is the head's: it does the step in its own window, after the reviewer asked for it in writing.
//!
//! LIMITS: the daemon knows a caller by its parents. A process that cut itself loose from its window, and a call from a window of another department, are nobody's
//! window here. On the Mac the second part of the fence (the operating system around the process) closes both; on Windows and Linux they stay open.

use serde_json::Value;

/// The error code of a refusal.
pub const CODE: &str = "reviewer_fence";

/// Reading, what the hooks and status lines of every window call, and calls that already have their own rule for roles or windows (`surface.close`: the own window only).
pub const OPEN: &[&str] = &[
    "system.ping", "system.identify", "system.resolve_role", "system.gate_check", "system.topology", "org.status", "claude_slot.bootstrap",
    "hook.decide", "hook.machine_origin", "boot.exit_ack", "boot.arm_nonce", "directive.verify", "reinject.mark", "status.set",
    "usage.accounts", "usage.register", "usage.report", "usage.report_account", "usage.event",
    "surface.list", "surface.read_text", "surface.wait_for", "surface.gate_pending", "surface.close", "seat_lines.read", "events.stream",
    "feed.push", "feed.list", "queue.list", "queue.reconciliation", "approval.check", "approval.capabilities", "attest.verify",
    "ledger.list", "health.list_rules", "recall.search", "schedule.status", "skill.run_started", "skill.runs", "learn.status", "learn.history",
    "control.dashboard", "control.hw", "control.analytics", "control.cost_baseline", "control.skills", "control.weekly", "control.alerts", "control.sessions",
    "control.session_detail", "editor.action_catalog", "editor.action_info", "dept_tombstone.list",
];

/// Judged by what they name: [`judge`].
pub const LOOKED_AT: &[&str] = &["system.claim_role", "surface.send_text", "surface.send_key", "feed.reply"];

pub fn is_reviewer(role: &str) -> bool {
    role.starts_with("reviewer")
}

/// Passes without a look at the caller (the repair module has its own table of roles).
pub fn open(method: &str) -> bool {
    OPEN.contains(&method) || method.starts_with("repair.")
}

/// The window a text or a key goes to. `agent` = a program runs in it (not a bare shell); `own_text` = a text of the caller waits there for its Return.
#[derive(Debug, Clone)]
pub struct Seat {
    pub id: u64,
    pub role: Option<String>,
    pub agent: bool,
    pub own_text: bool,
}

/// The question of the approval list that is answered; `by` = the window that asked.
#[derive(Debug, Clone)]
pub struct Question {
    pub kind: String,
    pub by: Option<u64>,
}

/// `name` is what the ledger counts, `text` what the reviewer reads: what was not done, and what to do.
#[derive(Debug, Clone, PartialEq)]
pub struct No {
    pub name: String,
    pub text: String,
}

const ASK_THE_HEAD: &str = "꼭 필요한 일이면 이유를 적어 부서장에게 부탁하세요. cys send --queued --to master --file <적은 파일>";
const SEND_A_REPORT: &str = "보고는 이렇게 보냅니다. cys send --queued --to <역할> --file <적은 파일>";

fn no<T>(name: impl Into<String>, what: &str, next: &str) -> Result<T, No> {
    Err(No { name: name.into(), text: format!("이 창은 검토자 자리라서 하지 않았습니다: {what}\n이렇게 하세요: {next}") })
}

/// The window must be another one, hold a role, and run a program: a bare shell runs a text as a command.
fn goes_to(me: u64, method: &str, seat: &Seat) -> Result<(), No> {
    if seat.id == me {
        return no(format!("{method}:own-window"), "자기 창에 글이나 키를 넣기", SEND_A_REPORT);
    }
    if seat.role.is_none() {
        return no(format!("{method}:no-role"), "역할이 없는 창에 글이나 키를 넣기", SEND_A_REPORT);
    }
    if !seat.agent {
        return no(format!("{method}:bare-shell"), "프로그램이 떠 있지 않은 창에 글이나 키를 넣기. 그런 창은 받은 글을 명령으로 실행합니다", ASK_THE_HEAD);
    }
    Ok(())
}

/// A text that the prompt of the other window would run instead of read. A carriage return submits what stands before it, so every piece is looked at.
fn text_is_a_report(text: &str) -> Result<(), No> {
    let body = text.strip_prefix("\u{1b}[200~").unwrap_or(text);
    let body = body.strip_suffix("\u{1b}[201~").unwrap_or(body);
    if body.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return no("surface.send_text:control-characters", "화면 제어 문자가 든 글 보내기", "제어 문자를 빼고 글자만 보내세요.");
    }
    for piece in body.split('\r').map(str::trim_start) {
        let first = piece.split_whitespace().next().unwrap_or_default();
        let command = first.strip_prefix('/').is_some_and(|w| w.starts_with(|c: char| c.is_ascii_alphabetic()) && !w.contains(['/', '.']));
        if piece.starts_with('!') || command {
            return no("surface.send_text:runs-there", "느낌표(!)나 빗금(/) 명령으로 시작하는 글 보내기. 받는 창이 읽지 않고 실행합니다", "맨 앞의 느낌표나 빗금 명령을 빼고 보내세요.");
        }
    }
    Ok(())
}

/// `Ok` = the daemon goes on as before. A window or a question that is not there is `None`: the daemon's own answer ("not found") is the right one.
pub fn judge(me: u64, method: &str, params: &Value, seat: Option<Seat>, question: Option<Question>) -> Result<(), No> {
    let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or_default();
    let set = |key: &str| params.get(key).and_then(Value::as_bool).unwrap_or(false);
    match method {
        m if open(m) => Ok(()),
        "system.claim_role" if is_reviewer(text("role")) => Ok(()),
        "system.claim_role" => no("system.claim_role:other-role", "검토자가 아닌 다른 역할 맡기", "다른 역할은 새 창에서 맡습니다. 부서장이나 주인님이 새 창을 엽니다."),
        "surface.send_text" => {
            let Some(seat) = seat else { return Ok(()) };
            goes_to(me, method, &seat)?;
            if let Some(flag) = ["clear_first", "authoritative", "human"].into_iter().find(|f| set(f)) {
                return no(format!("{method}:{flag}"), "다른 창을 비우거나 사람이 친 것처럼 글 넣기", SEND_A_REPORT);
            }
            text_is_a_report(text("text"))
        }
        "surface.send_key" => {
            let Some(seat) = seat else { return Ok(()) };
            goes_to(me, method, &seat)?;
            if !matches!(text("key"), "Return" | "Enter") {
                return no(format!("{method}:other-key"), "다른 창에서 키 누르기", SEND_A_REPORT);
            }
            if !seat.own_text || set("queued") {
                return no(format!("{method}:nothing-of-mine"), "내가 보낸 글이 없는 창에서 엔터 누르기. 그 엔터는 그 창에 떠 있는 질문에 대답하게 됩니다", SEND_A_REPORT);
            }
            Ok(())
        }
        "feed.reply" => match question {
            // "cycle-verify" = the save check before a window is emptied: it is asked of the reviewer, and only the named reviewer's answer counts
            Some(q) if q.by != Some(me) && q.kind != "cycle-verify" && q.kind != crate::owner_need::KIND =>
                no("feed.reply:not-asked", "다른 창이 올린 질문에 대답하기", "그 대답은 주인님이나 질문을 맡은 창이 합니다. 의견은 글로 보내세요. cys send --queued --to master --file <적은 파일>"),
            _ => Ok(()),
        },
        "surface.create" => no(method, "새 창이나 새 자리 열기", "자리는 부서장이 자기 창에서 켭니다(cys launch-agent --role <역할> --agent <프로그램>). 필요하면 부서장에게 부탁하세요. cys send --queued --to master --file <적은 파일>"),
        other => no(other, &format!("검토에 필요하지 않은 요청({other})"), ASK_THE_HEAD),
    }
}

#[cfg(test)]
#[path = "reviewer_fence_tests.rs"]
mod tests;
