//! 0.15.4 item 3 — "this seat needs the owner": feed kind `owner-need`, the ONE definition of its rules.
//!
//! A head (or the CEO) who needs the owner's decision and cannot go on opens one record; the app and the owner's GUI list
//! it (read only); the head closes it when the owner has answered. Built exactly like the other restricted feed kind, `team-create-request` (`team_spec.rs`):
//! the daemon locks who may open it, how many, who may close it; the record is built by the daemon from kernel facts.
//!
//! The lock (accident-prevention layer):
//!   ① open: the caller must be a pane of THIS daemon whose role is `master` (a department head, or the CEO on the base
//!      daemon) - the role is read from the kernel peer pid, never from a parameter; [`publisher_ok`];
//!   ② the caller supplies ONE line ([`validate_line`]); the daemon builds the body ([`to_body`]: `{"v":1,"role","line"}`),
//!      the title ([`title_for`]) and the id (`on-…`); tier is d (no remote mirror), never auto-routed, no `--wait`;
//!   ③ at most [`PENDING_MAX`] pending per role; the same pending line again returns the existing id ([`admit`]);
//!   ④ close: ONLY the opener (`answered` / `withdrawn`, matched by ROLE - surface numbers do not survive a daemon restart); not
//!      another seat, not the app, not a holder of the operator token ([`reply_allowed`]). No decision of this kind ever claims the
//!      owner: the owner speaks to the head in the conversation, and the head closes the record;
//!   ⑤ no expiry: the record stays pending across a daemon restart until it is closed;
//!   ⑥ an open and a close are acknowledged only AFTER the append to `feed.jsonl` succeeded (otherwise the daemon refuses and memory
//!      is unchanged), so what was acknowledged is what a restart reloads;
//!   ⑦ the CLI asks the daemon first ([`GATE_METHOD`]) and posts nothing to a daemon that does not know the lock.
//!
//! ★Honest limit: this is an accident-prevention and visibility layer, not a security boundary. A worker that claims the `master`
//!   role of a lane whose head seat is dead inherits the product's role identity and can close that lane's records (the new master
//!   seat IS the head). The operator token closes nothing here. What the lock closes is the ordinary path: a seat opening a
//!   record as someone else, or closing another seat's. Every open and every close is stamped on its `feed.jsonl` line
//!   (publisher_* / resolver_* fields).

use serde_json::{json, Value};

/// feed kind — only items of this kind are locked (other kinds are byte-unchanged).
pub const KIND: &str = "owner-need";
/// Body schema version.
pub const SCHEMA_VERSION: u64 = 1;
/// Id prefix of a daemon-built record (never `daemon-`, the reserved namespace).
pub const ID_PREFIX: &str = "on-";
/// The one line, in characters (code points).
pub const LINE_MAX_CHARS: usize = 200;
/// Pending records per role.
pub const PENDING_MAX: usize = 3;
/// Only this role opens (heads and the CEO are `master` seats of their daemon).
pub const OPENER_ROLE: &str = "master";
/// Opener's closing words.
pub const ANSWERED: &str = "answered";
pub const WITHDRAWN: &str = "withdrawn";
/// The daemon probe the CLI asks BEFORE it posts anything: an older daemon answers "unknown method" and gets nothing posted.
pub const GATE_METHOD: &str = "owner_need.gate";

/// Every Unicode format (Cf), line-separator (Zl) and paragraph-separator (Zp) character (Unicode 15.0, generated from the standard
/// library's table): soft hyphen, zero-width and direction marks, bidi controls and isolates, the BOM, interlinear anchors, tag characters ...
const FORBIDDEN_RANGES: &[(u32, u32)] = &[
    (0x00AD, 0x00AD), (0x0600, 0x0605), (0x061C, 0x061C), (0x06DD, 0x06DD), (0x070F, 0x070F), (0x0890, 0x0891), (0x08E2, 0x08E2),
    (0x180E, 0x180E), (0x200B, 0x200F), (0x2028, 0x202E), (0x2060, 0x2064), (0x2066, 0x206F), (0xFEFF, 0xFEFF), (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD), (0x110CD, 0x110CD), (0x13430, 0x1343F), (0x1BCA0, 0x1BCA3), (0x1D173, 0x1D17A), (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

/// A character that must not be in the one line: any control character (newline, tab, NUL, C1) and every format / line- or
/// paragraph-separator character in [`FORBIDDEN_RANGES`] (they can hide, reorder or split text).
fn is_forbidden_char(c: char) -> bool {
    let u = c as u32;
    c.is_control() || FORBIDDEN_RANGES.iter().any(|&(a, b)| (a..=b).contains(&u))
}

/// The one line: trimmed, 1..=[`LINE_MAX_CHARS`] characters, no control or invisible formatting character.
pub fn validate_line(raw: &str) -> Result<String, String> {
    let line = raw.trim();
    if line.is_empty() {
        return Err("owner-need: the line is empty - write ONE line saying what the owner must decide".into());
    }
    let n = line.chars().count();
    if n > LINE_MAX_CHARS {
        return Err(format!("owner-need: the line is {n} characters (limit {LINE_MAX_CHARS}) - cut it to one short line"));
    }
    if line.chars().any(is_forbidden_char) {
        return Err("owner-need: the line holds a control, line-separator or invisible formatting character (a newline, a tab, U+2028, a soft hyphen, a zero-width or direction character) - write plain ONE line".into());
    }
    Ok(line.to_string())
}

/// ① who may open — a pane of this daemon whose role is `master`.
pub fn publisher_ok(publisher_role: Option<&str>) -> Result<(), String> {
    match publisher_role {
        Some(OPENER_ROLE) => Ok(()),
        Some(r) => Err(format!(
            "owner-need: only a head or the CEO (the `master` seat) may ask the owner - this seat's role is {r}; tell your head and let the head ask"
        )),
        None => Err("owner-need: only a `master` seat inside its pane may open one (the calling seat could not be identified)".into()),
    }
}

/// The daemon-built body (JSON text). The caller never supplies it.
pub fn to_body(role: &str, line: &str) -> String {
    json!({"v": SCHEMA_VERSION, "role": role, "line": line}).to_string()
}

/// A parsed body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedBody {
    pub role: String,
    pub line: String,
}

/// Parse a stored body: schema version 1, a non-empty role, a valid line.
pub fn parse_body(body: &str) -> Result<NeedBody, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("owner-need body is not JSON: {e}"))?;
    if v["v"].as_u64() != Some(SCHEMA_VERSION) {
        return Err("owner-need body: unknown schema version".into());
    }
    let role = v["role"].as_str().unwrap_or("").to_string();
    if role.is_empty() || role.chars().count() > 64 {
        return Err("owner-need body: bad role".into());
    }
    let line = validate_line(v["line"].as_str().unwrap_or(""))?;
    Ok(NeedBody { role, line })
}

/// The feed title (daemon-built).
pub fn title_for(line: &str) -> String {
    format!("오너가 필요합니다: {line}")
}

/// What [`admit`] decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    /// A new record may be created.
    New,
    /// The same line is already pending for this role: return this id, create nothing.
    Existing(String),
}

/// ③ count and idempotency — `existing` = (request_id, kind, status, body) of every feed item. A pending record of this
/// role with the same line returns its id (even at the limit); otherwise at most [`PENDING_MAX`] pending per role.
pub fn admit<'a, I>(existing: I, role: &str, line: &str) -> Result<Admission, String>
where
    I: IntoIterator<Item = (&'a str, &'a str, &'a str, &'a str)>,
{
    let mut pending = 0usize;
    let mut same: Option<String> = None;
    for (rid, kind, status, body) in existing {
        if kind != KIND || status != "pending" {
            continue;
        }
        let Ok(b) = parse_body(body) else { continue };
        if b.role != role {
            continue;
        }
        pending += 1;
        if same.is_none() && b.line == line {
            same = Some(rid.to_string());
        }
    }
    if let Some(rid) = same {
        return Ok(Admission::Existing(rid));
    }
    if pending >= PENDING_MAX {
        return Err(format!(
            "owner-need: {pending} records of this seat are already waiting for the owner (limit {PENDING_MAX}) - close one first (`cys owner-need close <id> --answered|--withdrawn`)"
        ));
    }
    Ok(Admission::New)
}

/// ④ who may close - ONLY the opener: the caller's role equals the record's role (the caller is inside a pane) and the decision is
/// `answered` or `withdrawn`. Nobody else, no other decision word; a token (operator or any other) changes nothing.
pub fn reply_allowed(decision: &str, caller_role: Option<&str>, item_role: &str) -> bool {
    (decision == ANSWERED || decision == WITHDRAWN) && !item_role.is_empty() && caller_role.is_some_and(|r| r == item_role)
}

/// The refusal text (shown to the agent - it names the one lawful path).
pub const REPLY_DENIED: &str = "owner-need: a record is closed only by the seat (role) that opened it: `cys owner-need close <id> --answered` or `--withdrawn` - not by another seat, not by the app, not by a holder of the operator token";

/// The daemon marks every `feed.push` reply of this kind with `owner_need_gate: 1`. A daemon that does not know the kind
/// (0.15.3) leaves it out. The CLI no longer posts first and withdraws after: it asks [`GATE_METHOD`] BEFORE it posts and posts nothing to a
/// daemon that does not answer it.
pub fn gate_ok(response: &Value) -> bool {
    response["owner_need_gate"].as_u64() == Some(1)
}

fn daemon_issued(item: &Value) -> bool {
    item["daemon_issued"]
        .as_bool()
        .unwrap_or_else(|| item["request_id"].as_str().unwrap_or("").starts_with("daemon-"))
}

/// The rows `cys owner-need list` prints, from a `feed.list` result: kind `owner-need`, never daemon-issued, pending only
/// unless `include_closed`. A record whose body cannot be read is NOT dropped (a question the owner has not answered must
/// not vanish): it shows with `role: null`, the raw text cut to the limit and `malformed: true`.
pub fn list_rows(feed_list_result: &Value, include_closed: bool) -> Vec<Value> {
    let Some(items) = feed_list_result["items"].as_array() else { return Vec::new() };
    items
        .iter()
        .filter(|i| i["kind"].as_str() == Some(KIND) && !daemon_issued(i))
        .filter(|i| include_closed || i["status"].as_str() == Some("pending"))
        .map(|i| {
            let parsed = parse_body(i["body"].as_str().unwrap_or(""));
            let (role, line, malformed) = match parsed {
                Ok(b) => (json!(b.role), b.line, false),
                Err(_) => (Value::Null, i["body"].as_str().unwrap_or("").chars().take(LINE_MAX_CHARS).collect::<String>(), true),
            };
            json!({
                "request_id": i["request_id"],
                "role": role,
                "line": line,
                "since": i["created_at"],
                "status": i["status"],
                "decision": i["decision"],
                "resolved_at": i["resolved_at"],
                "publisher_alive": i["publisher_alive"],
                "malformed": malformed,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_rules() {
        assert_eq!(validate_line("  one line  ").as_deref(), Ok("one line"));
        assert!(validate_line("").is_err());
        assert!(validate_line("   ").is_err());
        assert!(validate_line("a\nb").is_err());
        assert!(validate_line("a\tb").is_err());
        assert!(validate_line("a\u{0}b").is_err());
        assert!(validate_line("a\u{202e}b").is_err(), "bidi override");
        assert!(validate_line("a\u{200b}b").is_err(), "zero width");
        assert!(validate_line("a\u{feff}b").is_err(), "BOM");
        for (what, c) in [("line separator", '\u{2028}'), ("paragraph separator", '\u{2029}'), ("soft hyphen", '\u{00AD}'), ("arabic letter mark", '\u{061C}'), ("mongolian vowel separator", '\u{180E}'), ("nominal digit shapes", '\u{206F}'), ("interlinear anchor", '\u{FFF9}'), ("tag character", '\u{E0041}'), ("zero width joiner", '\u{200D}')] {
            assert!(validate_line(&format!("a{c}b")).is_err(), "{what}");
        }
        assert!(validate_line("한글 · ASCII (ok) ✅ — ·").is_ok(), "ordinary text must stay");
        assert!(validate_line(&"x".repeat(200)).is_ok());
        assert!(validate_line(&"x".repeat(201)).is_err());
        assert!(validate_line(&"가".repeat(200)).is_ok(), "characters, not bytes");
        assert!(validate_line(&"가".repeat(201)).is_err());
    }

    #[test]
    fn publisher_is_master_only() {
        assert!(publisher_ok(Some("master")).is_ok());
        for r in ["worker", "cso", "reviewer-codex", "worker-2", ""] {
            assert!(publisher_ok(Some(r)).is_err(), "{r}");
        }
        assert!(publisher_ok(None).is_err());
    }

    #[test]
    fn body_round_trip_and_rejections() {
        let b = to_body("master", "decide the window");
        assert_eq!(parse_body(&b), Ok(NeedBody { role: "master".into(), line: "decide the window".into() }));
        assert!(parse_body("not json").is_err());
        assert!(parse_body(r#"{"v":2,"role":"master","line":"x"}"#).is_err(), "schema version");
        assert!(parse_body(r#"{"v":1,"role":"","line":"x"}"#).is_err(), "empty role");
        assert!(parse_body(r#"{"v":1,"role":"master","line":""}"#).is_err(), "empty line");
        assert!(parse_body(r#"{"v":1,"role":"master","line":"a\nb"}"#).is_err(), "newline in a stored line");
    }

    fn row(rid: &'static str, status: &'static str, role: &str, line: &str) -> (&'static str, &'static str, &'static str, String) {
        (rid, KIND, status, to_body(role, line))
    }

    fn run(rows: &[(&'static str, &'static str, &'static str, String)], role: &str, line: &str) -> Result<Admission, String> {
        admit(rows.iter().map(|(a, b, c, d)| (*a, *b, *c, d.as_str())), role, line)
    }

    #[test]
    fn admit_limit_and_idempotency() {
        let mut rows = vec![row("a", "pending", "master", "one"), row("b", "pending", "master", "two")];
        assert_eq!(run(&rows, "master", "three"), Ok(Admission::New));
        rows.push(row("c", "pending", "master", "three"));
        assert!(run(&rows, "master", "four").is_err(), "limit is 3 pending");
        assert_eq!(run(&rows, "master", "one"), Ok(Admission::Existing("a".into())), "same line at the limit returns the id");
        // closed records do not count; other roles do not count; other kinds do not count
        rows[0].2 = "resolved";
        assert_eq!(run(&rows, "master", "four"), Ok(Admission::New));
        assert_eq!(run(&rows, "master", "one"), Ok(Admission::New), "a closed record is not an existing one");
        assert_eq!(run(&rows, "worker", "x"), Ok(Admission::New));
        let other = [("o", "permission", "pending", "{}".to_string())];
        assert_eq!(admit(other.iter().map(|(a, b, c, d)| (*a, *b, *c, d.as_str())), "master", "x"), Ok(Admission::New));
    }

    #[test]
    fn close_rules() {
        // the opener: its own two words, by role, inside a pane
        assert!(reply_allowed(ANSWERED, Some("master"), "master"));
        assert!(reply_allowed(WITHDRAWN, Some("master"), "master"));
        let owner_word = concat!("answered-by-", "owner");
        for d in [owner_word, "allow", "deny", "dismissed", "yes", ""] {
            assert!(!reply_allowed(d, Some("master"), "master"), "{d}");
        }
        // another seat / no pane / a record without a readable role: refused for every word (a token cannot change that - it is not an input)
        for d in [ANSWERED, WITHDRAWN, owner_word, "allow"] {
            assert!(!reply_allowed(d, Some("worker"), "master"), "{d}");
            assert!(!reply_allowed(d, None, "master"), "{d}");
            assert!(!reply_allowed(d, Some("master"), ""), "{d}");
        }
    }

    #[test]
    fn gate_marker() {
        assert!(gate_ok(&json!({"request_id": "on-1-1", "status": "pending", "owner_need_gate": 1})));
        assert!(!gate_ok(&json!({"request_id": "x", "status": "pending"})), "an old daemon leaves the marker out");
        assert!(!gate_ok(&json!({"owner_need_gate": 2})));
        assert_eq!(GATE_METHOD, "owner_need.gate", "the CLI spells the probe as a literal (its source pin reads it)");
    }

    #[test]
    fn list_rows_filter_and_shape() {
        let real = json!({"request_id": "on-1-1", "kind": KIND, "status": "pending", "body": to_body("master", "ask"),
                          "created_at": 5.0, "decision": null, "resolved_at": null, "daemon_issued": false, "publisher_alive": true});
        let closed = json!({"request_id": "on-1-2", "kind": KIND, "status": "resolved", "body": to_body("master", "old"),
                            "created_at": 4.0, "decision": "answered", "resolved_at": 6.0, "daemon_issued": false, "publisher_alive": null});
        let alarm = json!({"request_id": "daemon-1-1", "kind": KIND, "status": "pending", "body": to_body("master", "fake"),
                           "created_at": 1.0, "daemon_issued": true});
        let alarm_old_daemon = json!({"request_id": "daemon-2-2", "kind": KIND, "status": "pending", "body": to_body("master", "fake"), "created_at": 1.0});
        let other = json!({"request_id": "r1", "kind": "approval", "status": "pending", "body": "x", "created_at": 1.0, "daemon_issued": false});
        let broken = json!({"request_id": "on-9-9", "kind": KIND, "status": "pending", "body": "plain text from an old client", "created_at": 2.0, "daemon_issued": false});
        let res = json!({"items": [real, closed, alarm, alarm_old_daemon, other, broken]});
        let rows = list_rows(&res, false);
        let ids: Vec<&str> = rows.iter().map(|r| r["request_id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["on-1-1", "on-9-9"], "daemon alarms, other kinds and closed records are not listed");
        assert_eq!(rows[0]["role"], json!("master"));
        assert_eq!(rows[0]["line"], json!("ask"));
        assert_eq!(rows[0]["since"], json!(5.0));
        assert_eq!(rows[0]["malformed"], json!(false));
        assert_eq!(rows[1]["malformed"], json!(true), "an unreadable record must not vanish");
        assert!(rows[1]["role"].is_null());
        let all = list_rows(&res, true);
        assert_eq!(all.len(), 3, "include_closed adds the closed record only");
        assert!(list_rows(&json!({}), true).is_empty());
    }

    #[test]
    fn title_names_the_line() {
        assert_eq!(title_for("x"), "오너가 필요합니다: x");
    }
}
