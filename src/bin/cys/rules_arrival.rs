//! A6065: did a new Claude really take the rules typed into it? Measured on 12-20 (A5989 case-0901): its prompt stands BEFORE its SessionStart
//! hooks begin. Text typed before they begin is lost; text typed while they run is kept and taken at their end. The first input makes the
//! conversation file. So: wait until the hooks have begun and ended, type once, then look in the file, never at the screen.

use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The conversation this start's Claude registered (the record this start's Codex holds open), and its length before the rules were typed.
#[derive(Default)]
pub(super) struct Arrival {
    file: Option<PathBuf>,
    from: u64,
    /// 0.15.6 S13, Codex only: its record can be an older one, but each of its rows has a time. Only rows from here on count
    since: Option<SystemTime>,
}

/// What the file says about the typed text.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Seen {
    There,
    Absent,
    /// no conversation was registered (another program than Claude and Codex, no hooks of ours, an older daemon): nothing to look at
    Unknown,
}

impl Arrival {
    /// Takes the registered conversation off the seat's row, once. `typed` = when the rules were typed, None before that: a conversation first
    /// seen after the typing and older than it stays unknown, because what stood in it before is not known.
    pub(super) fn note(&mut self, row: &Value, typed: Option<SystemTime>) {
        let Some(file) = row["started_transcript"].as_str().map(PathBuf::from).filter(|_| self.file.is_none()) else { return };
        let meta = std::fs::metadata(&file).ok();
        self.since = typed.filter(|_| file.file_name().is_some_and(|n| n.to_string_lossy().starts_with("rollout-")));
        if let (Some(typed), Some(m), None) = (typed, &meta, self.since) {
            if !m.created().is_ok_and(|c| c >= typed) {
                return;
            }
        }
        self.from = if typed.is_some() { 0 } else { meta.map_or(0, |m| m.len()) };
        self.file = Some(file);
    }

    pub(super) fn seen(&self, text: &str) -> Seen {
        let Some(file) = &self.file else { return Seen::Unknown };
        let said = said(file, self.from, self.since);
        if said.iter().any(|s| holds(s, text)) {
            Seen::There
        } else if self.since.is_some() && said.is_empty() {
            Seen::Unknown // Codex: nothing at all was said yet
        } else {
            Seen::Absent
        }
    }

    /// The login folder the conversation lies in: `<folder>/projects/<project>/<session>.jsonl`.
    fn folder(&self) -> Option<&Path> {
        self.file.as_deref()?.ancestors().nth(3)
    }
}

/// What the user said in `file` after byte `from`, in Claude's entries and in those that Codex wrote from `since` on.
fn said(file: &Path, from: u64, since: Option<SystemTime>) -> Vec<String> {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(file).and_then(|mut f| f.seek(SeekFrom::Start(from)).and_then(|_| f.read_to_end(&mut bytes)));
    let time = |e: &Value| e["timestamp"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(SystemTime::from);
    let entry = |e: Value| {
        let c = match e["type"].as_str()? {
            "user" => &e["message"]["content"],
            "response_item" if e["payload"]["role"] == "user" && since.is_some_and(|s| time(&e).is_some_and(|t| t >= s)) => &e["payload"]["content"],
            _ => return None,
        };
        let parts = c.as_array().into_iter().flatten().filter_map(|p| p["text"].as_str());
        Some(c.as_str().into_iter().chain(parts).collect::<String>())
    };
    let text = if read.is_ok() { String::from_utf8_lossy(&bytes) } else { Default::default() };
    text.lines().filter(|l| l.contains("\"user\"")).filter_map(|l| entry(serde_json::from_str(l).ok()?)).collect()
}

/// Does the entry `said` hold `text`? Claude puts a tag around a paste, so: its first and last 200 characters and nine tenths of its length,
/// spaces aside.
fn holds(said: &str, text: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<char>>();
    let want = bare(text);
    let (head, tail): (String, String) = (want.iter().take(200).collect(), want[want.len().saturating_sub(200)..].iter().collect());
    let got = bare(said);
    let flat: String = got.iter().collect();
    got.len() * 10 >= want.len() * 9 && flat.contains(&head) && flat.contains(&tail)
}

/// The SessionStart commands in the settings of login folder `folder`, without quotes.
fn start_hooks(folder: &Path) -> Vec<String> {
    let set: Value = std::fs::read_to_string(folder.join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let groups = set["hooks"]["SessionStart"].as_array().into_iter().flatten();
    groups.flat_map(|g| g["hooks"].as_array().into_iter().flatten()).filter_map(|h| h["command"].as_str()).map(unquoted).filter(|c| !c.is_empty()).collect()
}

fn unquoted(s: &str) -> String {
    s.replace(['"', '\''], "").trim().to_string()
}

/// Does one of `hooks` run below process `root`? `rows` = (process, parent, its words joined).
fn runs_below(rows: &[(u32, Option<u32>, String)], root: u32, hooks: &[String]) -> bool {
    let parent = |p: u32| rows.iter().find(|r| r.0 == p).and_then(|r| r.1);
    rows.iter().filter(|r| hooks.iter().any(|h| r.2.contains(h.as_str()))).any(|r| std::iter::successors(r.1, |p| parent(*p)).take(32).any(|p| p == root))
}

fn processes() -> Vec<(u32, Option<u32>, String)> {
    let mut sys = sysinfo::System::new();
    let what = sysinfo::ProcessRefreshKind::nothing().with_cmd(sysinfo::UpdateKind::Always);
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, what);
    let words = |p: &sysinfo::Process| unquoted(&p.cmd().iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" "));
    sys.processes().iter().map(|(id, p)| (id.as_u32(), p.parent().map(|q| q.as_u32()), words(p))).collect()
}

/// Do start hooks of the seat `row` run now? None = its login folder names none.
pub(super) fn hooks_run(row: &Value, known: &Arrival) -> Option<bool> {
    let folder = known.folder().map(Path::to_path_buf).or_else(|| row["claude_config_dir"].as_str().map(PathBuf::from))?;
    let hooks = start_hooks(&folder);
    (!hooks.is_empty()).then(|| row["pid"].as_u64().is_some_and(|root| runs_below(&processes(), root as u32, &hooks)))
}

/// Waits, `limit` at most, until this start's hooks have begun (its conversation is registered, or one of them was seen running) and none runs
/// any more, two looks in a row. A seat without start hooks does not wait. Returns whether they have ended.
pub(super) fn wait_for_hooks(known: &mut Arrival, limit: Duration, mut row: impl FnMut() -> Option<Value>) -> bool {
    let (end, mut begun, mut quiet, mut gone) = (Instant::now() + limit, false, 0, 0);
    loop {
        if let Some(row) = row() {
            known.note(&row, None);
            let Some(run) = hooks_run(&row, known) else { return true };
            begun |= run || known.file.is_some();
            quiet = if begun && !run { quiet + 1 } else { 0 };
            if quiet == 2 {
                return true;
            }
        } else {
            gone += 1; // no such window, or no answer: nothing to wait for
            if gone == 2 {
                return true;
            }
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// 0.15.6 S13: waits, `limit` at most, until Codex has set itself up ([`cys::readiness::codex_still_sets_up`]), two looks in a row: its question about an
/// update is half drawn for a moment. Until then a typed text can be lost with that question. Returns whether it has.
pub(super) fn wait_for_setup(limit: Duration, mut screen: impl FnMut() -> Option<String>) -> bool {
    let (end, mut done) = (Instant::now() + limit, 0);
    loop {
        // no answer = nothing to wait for
        done = if screen().is_some_and(|s| cys::readiness::codex_still_sets_up(&s)) { 0 } else { done + 1 };
        if done == 2 {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The file decides: the whole text in a user entry written after the typing; not an older one, not a half, not another kind of entry.
    #[test]
    fn a6065_only_the_whole_text_typed_now_counts() {
        let dir = std::env::temp_dir().join(format!("cys-a6065-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("login/projects/p")).unwrap();
        let (file, rules) = (dir.join("login/projects/p/s.jsonl"), format!("# RULES \"1\"\n{}\nthe end\n", "가나다 rule line\n".repeat(400)));
        let entry = |kind: &str, text: &str| json!({"type": kind, "message": {"role": kind, "content": text}}).to_string() + "\n";
        let row = json!({"started_transcript": file});
        let mut new = Arrival::default();
        assert_eq!(new.seen(&rules), Seen::Unknown, "no conversation is known yet");
        new.note(&row, None);
        assert_eq!((new.seen(&rules), new.folder()), (Seen::Absent, Some(dir.join("login").as_path())), "registered, the file is not made yet");
        let tagged = format!("<pasted_content id=\"x\">\n{rules}\n</pasted_content>");
        for (what, text, want) in [
            ("a message of somebody else", entry("user", "hello"), Seen::Absent),
            ("the same text as an answer", entry("assistant", &rules), Seen::Absent),
            ("half of it", entry("user", &rules[..rules.len() / 2 - rules.len() / 2 % 2]).replace('\u{fffd}', ""), Seen::Absent),
            ("all of it in Claude's tag", entry("user", &tagged), Seen::There),
            ("all of it in parts", json!({"type": "user", "message": {"content": [{"type": "text", "text": rules}]}}).to_string(), Seen::There),
        ] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(new.seen(&rules), want, "{what}");
        }
        let mut again = Arrival::default();
        again.note(&row, None);
        assert_eq!(again.seen(&rules), Seen::Absent, "what stood there before the typing is not this typing");
        let mut late = Arrival::default();
        late.note(&row, Some(SystemTime::now() + Duration::from_secs(60)));
        assert_eq!(late.seen(&rules), Seen::Unknown, "an old conversation first seen after the typing");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 0.15.6 S13: Codex's record. Only what the user said in it counts, not its events, and only since the typing: each of its rows has a time.
    #[test]
    fn a7372_the_record_of_codex_is_read_by_its_own_rows() {
        let dir = std::env::temp_dir().join(format!("cys-a7372r-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, rules) = (dir.join("rollout-2026-12-23T00-00-00-test.jsonl"), format!("# RULES\n{}\nthe end\n", "가나다 rule line\n".repeat(400)));
        let entry = |time: &str, kind: &str, role: &str, text: &str| {
            json!({"timestamp": time, "type": kind, "payload": {"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]}}).to_string() + "\n"
        };
        let (before, after) = ("2026-12-23T08:32:32.286Z", "2026-12-23T08:32:40.555Z");
        let typed = SystemTime::from(chrono::DateTime::parse_from_rfc3339("2026-12-23T08:32:36.000Z").unwrap());
        let old = entry(before, "response_item", "user", &rules);
        for (what, text, want) in [
            ("the rules", entry(after, "response_item", "user", &rules), Seen::There),
            ("a conversation taken up again", old.clone() + &entry(after, "response_item", "user", &rules), Seen::There),
            ("taken up again, nothing said yet", old.clone(), Seen::Unknown),
            ("taken up again, something else was said", old + &entry(after, "response_item", "user", "hello"), Seen::Absent),
            ("a message of somebody else", entry(after, "response_item", "user", "hello"), Seen::Absent),
            ("half of them", entry(after, "response_item", "user", &rules[..rules.len() / 2 - rules.len() / 2 % 2]).replace('\u{fffd}', ""), Seen::Absent),
            ("its own text and an event", entry(after, "response_item", "user", "hello") + &entry(after, "response_item", "developer", &rules) + &entry(after, "event_msg", "user", &rules), Seen::Absent),
        ] {
            std::fs::write(&file, text).unwrap();
            let mut known = Arrival::default();
            known.note(&json!({"started_transcript": file}), Some(typed));
            assert_eq!(known.seen(&rules), want, "{what}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A start hook counts below this seat's shell only, also when a shell runs its whole line, and quotes do not matter.
    #[test]
    fn a6065_a_start_hook_is_seen_below_its_own_seat_only() {
        let hooks = [unquoted("sh \"/p/hooks/inject-context.sh\""), unquoted("/usr/bin/python3 '/p/a b.py'; exit 0")];
        let rows = |words: &str, parent: u32| vec![(10, Some(1), "-zsh".to_string()), (11, Some(10), "claude --resume x".into()), (12, Some(parent), unquoted(words)), (20, Some(1), "-zsh".into())];
        for (words, parent, root, want) in [
            ("sh /p/hooks/inject-context.sh", 11, 10, true),
            ("/bin/sh -c /usr/bin/python3 '/p/a b.py'; exit 0", 11, 10, true),
            ("sh /p/hooks/inject-context.sh", 11, 20, false),
            ("sh /p/hooks/inject-context.sh", 1, 10, false),
            ("node /p/mcp-server.js", 11, 10, false),
        ] {
            assert_eq!(runs_below(&rows(words, parent), root, &hooks), want, "{words} below {parent}, seat {root}");
        }
    }

    /// The same with a real program: seen while it runs, not seen after its end.
    #[cfg(unix)]
    #[test]
    fn a6065_a_running_hook_is_seen_in_the_process_list() {
        let dir = std::env::temp_dir().join(format!("cys-a6065r-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hook.sh"), "read line\n").unwrap();
        let command = format!("sh \"{}\"", dir.join("hook.sh").display());
        std::fs::write(dir.join("settings.json"), json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": command}]}]}}).to_string()).unwrap();
        let row = json!({"claude_config_dir": dir, "pid": std::process::id()});
        let mut hook = std::process::Command::new("/bin/sh").arg("-c").arg(&command).stdin(std::process::Stdio::piped()).spawn().unwrap();
        assert_eq!(hooks_run(&row, &Arrival::default()), Some(true));
        drop(hook.stdin.take()); // its input ends, so it ends
        hook.wait().unwrap();
        assert_eq!(hooks_run(&row, &Arrival::default()), Some(false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 0.15.6 S13: the wait for Codex ends at the second look in a row that shows it set up, at once without an answer, and by its limit.
    #[test]
    fn a7372_the_wait_for_codex_wants_two_looks_in_a_row() {
        use cys::first_run_gates::fixtures::{CODEX_SETS_UP, CODEX_SET_UP};
        let (long, mut looks) = (Duration::from_secs(30), 0);
        let done = wait_for_setup(long, || { looks += 1; Some(if [1, 2, 4].contains(&looks) { CODEX_SETS_UP } else { CODEX_SET_UP }.to_string()) });
        assert!(done && looks == 6, "set up at look 3, not at 4, again at 5 and 6: {looks} looks");
        assert!(!wait_for_setup(Duration::from_millis(700), || Some(CODEX_SETS_UP.into())), "it never ends to set itself up");
        assert!(wait_for_setup(long, || None), "no answer");
    }

    /// The wait ends when the hooks have begun and ended, at once where there are none, and by its limit when none begins.
    #[test]
    fn a6065_the_wait_wants_the_hooks_begun_and_ended() {
        let dir = std::env::temp_dir().join(format!("cys-a6065w-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (none, registered) = (json!({"claude_config_dir": dir, "pid": std::process::id()}), json!({"claude_config_dir": dir, "pid": std::process::id(), "started_transcript": dir.join("projects/p/s.jsonl")}));
        let long = Duration::from_secs(30);
        assert!(wait_for_hooks(&mut Arrival::default(), long, || Some(none.clone())), "a login folder without start hooks");
        std::fs::write(dir.join("settings.json"), json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "sh /nowhere/a6065-hook.sh"}]}]}}).to_string()).unwrap();
        assert!(!wait_for_hooks(&mut Arrival::default(), Duration::from_millis(700), || Some(none.clone())), "no hook has begun: not ended");
        let (mut looks, mut known) = (0, Arrival::default());
        let ended = wait_for_hooks(&mut known, long, || { looks += 1; Some(if looks < 4 { none.clone() } else { registered.clone() }) });
        assert!(ended && looks == 5 && known.file.is_some(), "begun at look 4, quiet at 4 and 5: {looks} looks");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
