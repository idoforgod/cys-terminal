//! R3: `cys rules begin|part|look|sheet|seen`, and the living rules inside a launch text. What a seat gets and when stands in lib
//! `living_rules::{deliver, give}`. Here: the seat's note, its role, the waiting, the line to the master. A fault ends silent for the
//! seat (a line on stderr) and leaves the old start text in place: a seat may get a text twice, it never stays without rules.

use super::{json, parse_surface_ref, request_on_timeout, send_from_param, socket_path, Value, ENV_SURFACE_ID};
use cys::living_rules::give::{self, Input};
use cys::living_rules::launch::{lane, own, set};
use cys::living_rules::{activation, deliver, delivers, for_delivery, in_force};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn me() -> Option<u64> {
    cys::env_compat(ENV_SURFACE_ID).and_then(|s| parse_surface_ref(&s))
}
fn my_role() -> String {
    cys::env_compat("CYS_ROLE").unwrap_or_default()
}
fn note(sid: u64) -> Option<PathBuf> {
    let dir = cys::lane::state_dir().join("rules-seat");
    std::fs::create_dir_all(&dir).map_err(|e| eprintln!("[rules] {}: {e}", dir.display())).ok()?;
    Some(dir.join(format!("{}-{sid}.json", cys::lane::lane_key(&socket_path()))))
}
fn my_note() -> Option<PathBuf> {
    me().and_then(note)
}
fn stdin() -> Option<Input> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).ok()?;
    Input::read(&text)
}

/// Do the hooks bring this seat's rules? The note says it either way, so no hook waits for nothing.
pub(super) fn settle(note: &Path, input: &Input, role: &str) -> bool {
    if give::promised(note, input, Duration::ZERO, now()) == Some(true) {
        return true;
    }
    let pack = cys::pack::pack_dir();
    let (mut files, mut of) = (None, String::new());
    if delivers(&pack) && give::signed_in(note, input, Duration::from_secs(3), now()) {
        activation::first_seat(&pack);
        // asked before the files are read: a change in between makes the note look old, never new
        of = in_force(&pack).unwrap_or_default();
        files = set(&pack);
    }
    let done = give::begin(note, input, files.as_ref().map(|f| (of.as_str(), f)), role, lane(&pack), &own(role), now());
    match done.map_err(|e| eprintln!("[rules] the old start text stays: {e}")) {
        Ok(()) => files.is_some(),
        Err(()) => {
            let _ = give::nothing(note, input, now()).map_err(|e| eprintln!("[rules] {e}"));
            false
        }
    }
}
/// Is what the note still has to hand out in force? If not, it is made anew from what is, whole. false = that does not work right now:
/// nothing goes out, the next hook asks again.
fn in_step(note: &Path, record: &Path, on_its_way: Option<u64>) -> bool {
    let pack = cys::pack::pack_dir();
    let Some((of, role)) = give::pending(note).filter(|_| delivers(&pack)) else { return true };
    let renewed = in_force(&pack).and_then(|is| {
        if is == of {
            return Ok(());
        }
        let files = set(&pack).ok_or("no whole set")?;
        give::renew(note, record, (is.as_str(), &files), lane(&pack), &own(&role), on_its_way)
    });
    renewed.map_err(|e| eprintln!("[rules] nothing is handed out: {e}")).is_ok()
}
/// session-start.sh, once the role is settled; without a role (the start ended before): nobody waits.
pub(super) fn begin(role: Option<&str>, transcript: &str, source: &str) -> i32 {
    let Some(note) = my_note() else { return 0 };
    let input = Input::start(transcript, source);
    match role {
        Some(role) if settle(&note, &input, role) => println!("given"),
        Some(_) => {}
        None if give::promised(&note, &input, Duration::ZERO, now()).is_some() => {}
        None => give::nothing(&note, &input, now()).unwrap_or_else(|e| eprintln!("[rules] {e}")),
    }
    0
}
/// rules-<n>.sh prints its part. n = 0: inject-context.sh asks whether the parts come. No conversation named = no yes: twice is light.
pub(super) fn part(n: usize, transcript: &str, source: &str) -> i32 {
    let (Some(note), true) = (my_note(), delivers(&cys::pack::pack_dir())) else { return 0 };
    if n == 0 {
        if !transcript.is_empty() && give::promised(&note, &Input::start(transcript, source), Duration::from_secs(15), now()) == Some(true) {
            println!("given");
        }
        return 0;
    }
    let Some(input) = stdin() else { return 0 };
    print!("{}", hand_out(&note, &input, n));
    0
}
pub(super) fn hand_out(note: &Path, input: &Input, n: usize) -> String {
    let began = now();
    give::sign_in(note, input, n, began);
    // the first one takes over when the hook that settles the role was ended by its time limit; the others wait for that too
    let text = give::part(note, input, n, Duration::from_secs(if n == 1 { 20 } else { 28 }), began);
    if n == 1 && text.is_none() && give::promised(note, input, Duration::ZERO, began).is_none() {
        settle(note, input, &my_role());
    }
    // it can have waited long: what goes out is what is in force now
    if !in_step(note, &input.record, Some(now())) {
        return String::new();
    }
    give::part(note, input, n, Duration::ZERO, began).unwrap_or_default()
}
/// rules-look.sh: before a tool, at a message, at the end of an answer.
pub(super) fn look() -> i32 {
    let (Some(note), Some(input)) = (my_note(), stdin()) else { return 0 };
    if !in_step(&note, &input.record, None) {
        return 0;
    }
    let found = give::check(&note, &input, now());
    if let Some(answer) = found.json(&input.event) {
        println!("{answer}");
    }
    if !found.tell.is_empty() {
        tell(&found.tell);
    }
    0
}
/// One queued line to the master; from the master's own seat to the CSO.
fn tell(line: &str) {
    let ask = |method: &str, params: Value| request_on_timeout(&socket_path(), method, params, Duration::from_secs(2));
    let seat = |role: &&str| ask("system.resolve_role", json!({"role": role})).ok()?["surface_id"].as_u64().filter(|s| Some(*s) != me());
    let sent = ["master", "cso"].iter().find_map(seat).ok_or("no master and no CSO to tell".to_string()).and_then(|sid| {
        let from = send_from_param(me(), Some("rules"));
        ask("surface.send_text", json!({"surface_id": sid, "text": format!("[rules] {line}"), "from": from, "queued": true}))
    });
    if let Err(e) = sent {
        eprintln!("[rules] {line} Not told: {e}");
    }
}
pub(super) fn sheet_of(note: &Path, id: &str) -> Option<String> {
    // no record at hand here: the note itself knows what has arrived
    in_step(note, Path::new(""), None).then(|| give::sheet(note, id)).flatten()
}
/// The rules of one step, read before the step comes.
pub(super) fn sheet(id: &str) -> i32 {
    if let Some(text) = my_note().and_then(|n| sheet_of(&n, id)) {
        print!("{text}");
        return 0;
    }
    let (pack, role) = (cys::pack::pack_dir(), my_role());
    let all = set(&pack).and_then(|f| deliver::cut(&f, &role, lane(&pack), &cys::living_rules::personal_lines(&f)).ok());
    let sheets = all.map(|c| c.sheets).unwrap_or_default();
    match sheets.iter().find(|s| s.id == id) {
        Some(s) => print!("{}", s.text),
        None => {
            let names: Vec<&str> = sheets.iter().map(|s| s.id).collect();
            eprintln!("No step '{id}' has rules of its own for the role '{role}'. Steps that have: {}", if names.is_empty() { "none".into() } else { names.join(", ") });
            return 1;
        }
    }
    0
}
/// Did this seat really get the whole set? Out of its own record: 0 every part once, 1 no, 2 not measured.
pub(super) fn seen(transcript: &Path, role: &str) -> i32 {
    let pack = cys::pack::pack_dir();
    let proof = for_delivery(&pack).map_err(|e| format!("not measured: {e}")).and_then(|f| deliver::prove(transcript, &f, role, lane(&pack)));
    match proof {
        Ok(()) => println!("{role}: every part of the living rules arrived once"),
        Err(why) => {
            println!("{role}: {why}");
            return if why.starts_with("not measured") { 2 } else { 1 };
        }
    }
    0
}

/// With the living rules on, a running seat keeps the set it started with; a new one comes with its next start or compaction.
pub(super) fn running_seats_keep_theirs() -> bool {
    set(&cys::pack::pack_dir()).is_some()
}
/// The launch text as it is typed: when the hooks brought the rules of this role into this very conversation, it goes without them.
pub(super) fn without_given(sid: u64, row: Option<&Value>, body: &str) -> String {
    let record = row.and_then(|r| r["started_transcript"].as_str()).map(PathBuf::from);
    match note(sid).zip(record).and_then(|(n, r)| give::given(&n, &r)) {
        Some(role) if body.contains(&format!(" · {role} · ")) => give::without(body),
        _ => body.to_string(),
    }
}

#[cfg(test)]
mod renewal_cli_tests {
    use clap::Parser;

    #[test]
    fn the_users_stop_go_status_and_undo_take_his_message_id() {
        for w in ["stop", "go", "status"] {
            assert!(crate::Cli::try_parse_from(["cys", "rules", "renewal", w, "--message", "m1"]).is_ok(), "{w}");
        }
        assert!(crate::Cli::try_parse_from(["cys", "rules", "undo", "--message", "m2"]).is_ok());
        assert!(crate::Cli::try_parse_from(["cys", "rules", "undo"]).is_ok(), "undo without a message stays");
        assert!(crate::Cli::try_parse_from(["cys", "rules", "renewal", "later"]).is_err());
    }
}
