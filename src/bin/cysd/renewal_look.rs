//! R4 part 5: the renewal's look in the background. One minute after the daemon started, then every ten minutes: the shipped text of
//! this version is kept, an upgrade's new lines are taken, and a role whose living seats all changed model is renewed. Model calls only
//! as hidden children (`cys::hidden`: no window, one at a time, the whole tree ends at the limit); what goes wrong goes to the
//! daemon's log, never to a screen.

use crate::repair_approval::Effects as _;
use crate::state::{Daemon, Surface};
use cys::hidden::{self, Limits};
use cys::{ChildLifetime, SpawnPolicy};
use cys::living_rules::exam::{self, Case, Chat, Row};
use cys::living_rules::renewal::usage::{self, Leave};
use cys::living_rules::{renewal, Files};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// the title above the line of `own_not_in_use` in the user's list
const NOT_IN_USE: &str = "이 부서는 자체 규칙 대신 본부의 규칙으로 시작합니다";
/// the record's tail a seat's model is read from
const TAIL: u64 = 64 * 1024;

pub fn spawn(daemon: Arc<Daemon>) {
    let dir = crate::state::state_dir(&daemon.socket_path).join("rules-renewal");
    let started = now();
    let run = move || {
        let (mut last, mut told) = (None, None);
        loop {
            std::thread::sleep(Duration::from_secs(look_every().map_or(15, |s| s.min(15))));
            let due = match look_every() {
                Some(s) => last.unwrap_or(started) + s as f64 <= now(),
                None => renewal::due(started, last, now()),
            };
            if !due {
                continue;
            }
            last = Some(now());
            let version = env!("CARGO_PKG_VERSION");
            if !cys::pack::pack_current_for(version) {
                continue;
            }
            tell_not_in_use(&daemon, &cys::pack::pack_dir(), &mut told);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                eprintln!("[rules] renewal: {}: {e}", dir.display());
                continue;
            }
            // R7: a rule file that waits for his word is said once, to a master who can pass it on
            if daemon.roles.lock().unwrap_or_else(|e| e.into_inner()).contains_key("master") {
                let told = dir.join("told");
                if let Some(line) = crate::repair::with_daemon_ctx(&daemon, |ctx| crate::repair::rules_unsaid(ctx, &told)) {
                    crate::repair_approval::DaemonEffects { daemon: daemon.clone() }.tell_master(line);
                }
            }
            // without the exam's cases no role is renewed: the look then only keeps the defaults and takes an upgrade
            let (cases, ready) = match exam::cases() {
                Ok(c) => (c, true),
                Err(e) => {
                    eprintln!("[rules] renewal: the exam's cases cannot be read: {e}");
                    (vec![], false)
                }
            };
            close_answered(&daemon);
            let mut world = Real { daemon: daemon.clone(), dir: dir.clone(), cases, ready };
            for note in renewal::look(&cys::pack::pack_dir(), version, &mut world) {
                eprintln!("[rules] renewal: {note}");
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("rules-renewal".into()).spawn(run) {
        eprintln!("[rules] the renewal look did not start: {e}");
    }
}

/// While a switch is off, a department that loses one of its own rule files starts on the base's rules. The user reads it in his list of
/// notices, once for each change; a daemon that starts anew says it again.
fn tell_not_in_use(daemon: &Daemon, pack: &Path, told: &mut Option<String>) {
    let line = cys::living_rules::own_not_in_use(pack);
    if let Some(line) = line.as_ref().filter(|_| line != *told) {
        daemon.push_feed_notification("warn", NOT_IN_USE, line, None);
    }
    *told = line;
}

/// R6 (head 712): the seconds between looks for a fake end-to-end run (tests/rules_renewal_e2e.rs). Only a debug build has this code: a
/// release build cannot read the setting, so the shipped renewal always looks 1 minute after the start and then every 10 minutes.
#[cfg(debug_assertions)]
fn look_every() -> Option<u64> {
    std::env::var("CYS_RULES_LOOK_SECS").ok()?.trim().parse().ok().filter(|s| (1..=600).contains(s))
}
#[cfg(not(debug_assertions))]
fn look_every() -> Option<u64> {
    None
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

// ---- row 82: may the renewal use his Claude login? (`renewal::usage` holds his answer and counts the calls)

/// The folder of the machine; the daemon of a unit test has one of its own.
fn home(d: &Daemon) -> PathBuf {
    if cfg!(test) {
        crate::state::state_dir(&d.socket_path)
    } else {
        usage::home()
    }
}

fn open_cards(d: &Daemon) -> Vec<String> {
    let items = d.feed_items.lock().unwrap_or_else(|e| e.into_inner());
    items.iter().filter(|i| i.kind == usage::KIND && i.status == "pending").map(|i| i.request_id.clone()).collect()
}

/// The card stays until he answers. One that is open here already is enough.
fn ask_him(d: &Daemon) -> bool {
    if open_cards(d).is_empty() {
        d.push_feed_notice_id(usage::KIND, usage::QUESTION, &usage::limits(), None);
    }
    true
}

/// He has answered in another place: the card has nothing left to ask.
fn close_answered(d: &Daemon) {
    if usage::word(&home(d)).is_some() {
        for id in open_cards(d) {
            d.resolve_feed_item(&id, "answered");
        }
    }
}

/// `feed.reply` on the card. Only yes and no from the app count; anything else is refused and the card stays. None = the card may close (his
/// answer is written), or it is a card of another kind.
pub fn refuses(d: &Daemon, request_id: &str, decision: &str, from_the_app: bool) -> Option<(&'static str, String)> {
    if !open_cards(d).iter().any(|id| id == request_id) {
        return None;
    }
    let yes = match decision {
        "yes" if from_the_app => true,
        "no" if from_the_app => false,
        _ => return Some(("owner_gui_required", usage::only_he())),
    };
    usage::answer(&home(d), yes, "card").err().map(|e| ("rules_usage_not_written", e))
}

/// His line 「규칙 다듬기 허락」 or 「규칙 다듬기 중지」, typed and entered by him. It counts in the head's window.
pub fn he_said(d: &Arc<Daemon>, seat: u64, yes: bool) {
    if d.roles.lock().unwrap_or_else(|e| e.into_inner()).get("master") != Some(&seat) {
        return;
    }
    let line = match usage::answer(&home(d), yes, "line") {
        Ok(()) if yes => format!("[규칙] 주인에게 전해 주세요. 규칙 다듬기를 허락하신 것으로 적었습니다. 한 번에 {}번, 7일 동안 모두 {}번까지만 Claude 에게 묻습니다.", usage::RUN, usage::WEEK),
        Ok(()) => "[규칙] 주인에게 전해 주세요. 규칙 다듬기를 멈췄습니다. 이 일에는 Claude 사용량을 쓰지 않습니다.".into(),
        Err(e) => format!("[규칙] 주인에게 전해 주세요. 규칙 다듬기에 대한 답을 적지 못했습니다. 다시 한 번 말씀해 주세요. ({e})"),
    };
    close_answered(d);
    crate::repair_approval::DaemonEffects { daemon: d.clone() }.tell_master(line);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Maker {
    Claude,
    Codex,
}

/// what the look needs of one living seat
struct Seat {
    role: Option<&'static str>,
    maker: Option<Maker>,
    /// the binary its launch registered
    bin: String,
    login: Option<String>,
    model: Option<String>,
    /// seconds since a human key on it
    ago: Option<u64>,
    rate: Vec<(String, f64, Option<f64>)>,
    /// when its status line last said that
    rate_at: f64,
}

/// The highest live seven-day window of all Claude seats, the strictest reading where seats use several logins: of any age, and of the
/// last [`usage::FRESH_SECS`].
fn used_of(all: &[Seat], now: f64) -> Option<renewal::Used> {
    let week = |oldest: f64| {
        let w: Vec<(&str, f64, Option<f64>)> = all
            .iter()
            .filter(|s| s.maker == Some(Maker::Claude) && s.rate_at >= oldest)
            .flat_map(|s| s.rate.iter().map(|(l, u, r)| (l.as_str(), *u, *r)))
            .collect();
        renewal::week_used(&w, now)
    };
    Some(renewal::Used { last: week(f64::MIN)?, fresh: week(now - usage::FRESH_SECS) })
}

/// The model of each role. A role with a seat of another maker has none: he is asked about his Claude login alone.
fn models_of(all: Vec<Seat>) -> BTreeMap<String, String> {
    let list: Vec<(String, Option<String>)> =
        all.into_iter().filter(|s| s.maker.is_some()).filter_map(|s| Some((s.role?.to_string(), s.model.filter(|_| s.maker == Some(Maker::Claude))))).collect();
    renewal::agreed(&list)
}

fn seats(d: &Daemon) -> Vec<Seat> {
    let all: Vec<Arc<Surface>> = d.surfaces.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
    all.iter()
        .filter(|s| !s.exited.load(Ordering::Relaxed))
        .map(|s| {
            let role = s.role.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let meta = s.agent_meta.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let usage = s.observed_usage.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let ago = s.last_human_input.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed().as_secs());
            let login = s.claude_config_dir.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let maker = meta.as_ref().and_then(|(name, _)| match name.as_str() {
                n if n.starts_with("claude") => Some(Maker::Claude),
                n if n.starts_with("codex") => Some(Maker::Codex),
                _ => None,
            });
            let model = usage.as_ref().filter(|u| !u.session_file.is_empty()).and_then(|u| tail(Path::new(&u.session_file))).and_then(|t| renewal::model_of(&t));
            Seat {
                role: role.as_deref().and_then(renewal::seat_role),
                maker,
                bin: meta.map(|m| m.1).unwrap_or_default(),
                login,
                model,
                ago,
                rate_at: usage.as_ref().map_or(0.0, |u| u.rate_observed_at),
                rate: usage.map(|u| u.rate.iter().map(|w| (w.label.clone(), w.used_pct, w.resets_at)).collect()).unwrap_or_default(),
            }
        })
        .collect()
}

/// the last 64 KiB of a record, from the first whole line on
fn tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    let text = String::from_utf8_lossy(&b).into_owned();
    Some(if len > TAIL { text.split_once('\n').map_or(String::new(), |(_, rest)| rest.to_string()) } else { text })
}

/// One hidden question to a model a living Claude seat runs, on that seat's binary and login; a fresh conversation each time. Every hidden
/// call of the renewal goes out here, and none without the leave that writes it down first. No other maker is called: the user is asked
/// about his Claude login alone (row 82).
fn call(seats: &[Seat], dir: &Path, leave: &Leave, model: &str, text: &str) -> Result<String, String> {
    let seat = seats.iter().find(|s| s.maker == Some(Maker::Claude) && s.model.as_deref() == Some(model)).ok_or(format!("no living Claude seat runs {model}"))?;
    let bin = cys::profile_gate::find_claude(Some(&seat.bin)).ok_or("claude cannot be found")?;
    let mut cmd = Command::new(bin);
    // the grade hidden::run gives too, named here for the window census
    cmd.spawn_policy(ChildLifetime::GroupScoped);
    // no tools, no settings (so no hooks), no MCP, no session file, no skills: the text alone
    cmd.args(["-p", "--model", model, "--output-format", "text", "--tools", "", "--setting-sources", ""])
        .args(["--strict-mcp-config", "--no-session-persistence", "--disable-slash-commands"])
        .current_dir(dir);
    for v in ["CLAUDECODE", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_ENTRYPOINT", "CYS_SURFACE_ID", "CYS_ROLE"] {
        cmd.env_remove(v);
    }
    match &seat.login {
        Some(l) => cmd.env("CLAUDE_CONFIG_DIR", l),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    leave.call()?;
    hidden::run(cmd, Some(text), Limits::MODEL)
}

/// what `cys <verb> --help` says; None = the help does not know the verb
fn cli(verb: &str) -> Option<String> {
    if verb.is_empty() || !verb.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
        return None;
    }
    // our own CLI's help ends at once; it never starts a daemon
    let out = Command::new(crate::state::sibling_cli_path())
        .args([verb, "--help"])
        .no_autostart()
        .spawn_policy(ChildLifetime::Attached)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// the exam talks in turns; each hidden call is fresh, so every turn carries the conversation so far
struct Talk<F: FnMut(&str) -> Result<String, String>> {
    turns: Vec<(String, String)>,
    go: F,
}

impl<F: FnMut(&str) -> Result<String, String>> Chat for Talk<F> {
    fn say(&mut self, text: &str) -> Result<String, String> {
        let prompt = if self.turns.is_empty() {
            text.to_string()
        } else {
            let mut p = String::from("This is one conversation. The earlier messages and your answers come first; answer only the newest message.\n");
            for (i, (m, a)) in self.turns.iter().enumerate() {
                p.push_str(&format!("\n### Message {n}\n{m}\n\n### Your answer {n}\n{a}\n", n = i + 1));
            }
            p.push_str(&format!("\n### Message {} (the newest)\n{text}\n", self.turns.len() + 1));
            p
        };
        let answer = (self.go)(&prompt)?;
        self.turns.push((text.to_string(), answer.clone()));
        Ok(answer)
    }
}

struct Real {
    daemon: Arc<Daemon>,
    dir: PathBuf,
    cases: Vec<Case>,
    ready: bool,
}

impl renewal::World for Real {
    fn home(&self) -> PathBuf {
        home(&self.daemon)
    }
    fn question(&mut self) -> bool {
        ask_him(&self.daemon)
    }
    fn used(&mut self) -> Option<renewal::Used> {
        used_of(&seats(&self.daemon), now())
    }
    fn quiet(&self) -> bool {
        renewal::quiet(&seats(&self.daemon).iter().map(|s| s.ago).collect::<Vec<_>>())
    }
    fn models(&self) -> BTreeMap<String, String> {
        if !self.ready {
            return BTreeMap::new();
        }
        models_of(seats(&self.daemon))
    }
    /// No other maker is called, so every run is a narrow one. One day it may be, with a yes of its own.
    fn other(&self) -> Option<String> {
        None
    }
    fn cases(&self) -> Vec<Case> {
        self.cases.clone()
    }
    fn sit(&mut self, leave: &Leave, model: &str, case: &Case, files: &Files) -> Result<Row, String> {
        let all = seats(&self.daemon);
        let dir = self.dir.clone();
        let mut talk = Talk { turns: vec![], go: |q: &str| call(&all, &dir, leave, model, q) };
        exam::sit(case, files, &mut talk, &|verb| cli(verb).unwrap_or_else(|| "use: cys <command> --help".into()))
    }
    fn mark(&mut self, _leave: &Leave, _rows: &mut [Row]) -> Result<(), String> {
        Err("no other maker is called".into())
    }
    fn ask(&mut self, leave: &Leave, model: &str, text: &str) -> Result<String, String> {
        call(&seats(&self.daemon), &self.dir, leave, model, text)
    }
    fn known(&self, verb: &str) -> bool {
        cli(verb).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_every_turn_carries_the_conversation_so_far() {
        let mut asked = vec![];
        let mut talk = Talk {
            turns: vec![],
            go: |q: &str| {
                asked.push(q.to_string());
                Ok(format!("answer {}", asked.len()))
            },
        };
        assert_eq!(talk.say("first"), Ok("answer 1".into()));
        assert_eq!(talk.say("second"), Ok("answer 2".into()));
        drop(talk);
        assert_eq!(asked[0], "first", "the first turn is the text alone");
        let (m1, a1, m2) = (asked[1].find("first").unwrap(), asked[1].find("answer 1").unwrap(), asked[1].find("second").unwrap());
        assert!(m1 < a1 && a1 < m2, "{}", asked[1]);
        assert!(asked[1].contains("newest"), "{}", asked[1]);
    }

    #[test]
    fn t2_the_look_starts_with_the_daemon_after_the_rules_are_switched_on() {
        let main = include_str!("main.rs");
        let at = main.find("fn post_listen_boot(").unwrap();
        let body = &main[at..at + main[at..].find("\n}\n").unwrap()];
        let on = body.find("after_install(").expect("the rules are no longer switched on at start");
        assert!(body.find("renewal_look::spawn(").is_some_and(|s| s > on), "the renewal look is not started after the rules are switched on");
    }

    #[test]
    fn t3_a_hidden_claude_call_has_no_tools_no_hooks_and_no_session() {
        let src = include_str!("renewal_look.rs");
        let call = &src[src.find("fn call(").unwrap()..src.find("fn cli(").unwrap()];
        assert_eq!(src[..src.find("mod tests {").unwrap()].matches("hidden::run(").count(), 1, "one place starts a call");
        assert!(call.find("leave.call()?;").unwrap() < call.find("    hidden::run(").unwrap(), "the call goes out before it is written down");
        for flag in ["\"--tools\", \"\"", "\"--setting-sources\", \"\"", "--strict-mcp-config", "--no-session-persistence", "hidden::run("] {
            assert!(call.contains(flag), "{flag}");
        }
    }

    fn a_seat(role: &'static str, maker: Maker, bin: &Path, model: &str) -> Seat {
        Seat { role: Some(role), maker: Some(maker), bin: bin.display().to_string(), login: None, model: Some(model.into()), ago: None, rate: vec![], rate_at: 0.0 }
    }

    /// Row 82, ruling B: with a Codex seat there is not one call to it, and a role that it holds is not renewed.
    #[cfg(unix)]
    #[test]
    fn ua_red_a_codex_seat_is_never_called() {
        use std::os::unix::fs::PermissionsExt;
        let d = crate::team_gate_tests::tmp_daemon("ua-codex", false);
        let (at, dir) = (home(&d), home(&d).join("run"));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("codex");
        std::fs::write(&bin, "#!/bin/sh\ntouch \"$0.called\"\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        usage::answer(&at, true, "card").unwrap();
        let leave = usage::leave(&at, "a run", 3).unwrap();
        let codex = a_seat("reviewer", Maker::Codex, &bin, "gpt-x");
        assert!(call(&[codex], &dir, &leave, "gpt-x", "hello").is_err());
        assert!(!dir.join("codex.called").exists(), "the Codex seat's program was started");
        assert!(usage::command(&at, None).unwrap().contains("; 0 of "), "a call was counted that nobody made");
        let seats = vec![a_seat("reviewer", Maker::Codex, &bin, "gpt-x"), a_seat("worker", Maker::Claude, &bin, "claude-new")];
        assert_eq!(models_of(seats), [("worker".to_string(), "claude-new".to_string())].into());
        let world = Real { daemon: d, dir, cases: vec![], ready: true };
        assert_eq!(renewal::World::other(&world), None, "another maker is offered to the run");
    }

    /// A call that cannot be written down does not go out: the leave stands before the program.
    #[cfg(unix)]
    #[test]
    fn ua_red_a_call_goes_out_only_after_it_is_written() {
        use std::os::unix::fs::PermissionsExt;
        let d = crate::team_gate_tests::tmp_daemon("ua-before", false);
        let (at, dir) = (home(&d), home(&d).join("run"));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("claude");
        std::fs::write(&bin, "#!/bin/sh\necho x >> \"$0.called\"\necho an answer\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        usage::answer(&at, true, "card").unwrap();
        let leave = usage::leave(&at, "a run", 3).unwrap();
        let seats = [a_seat("worker", Maker::Claude, &bin, "claude-new")];
        assert_eq!(call(&seats, &dir, &leave, "claude-new", "hello").unwrap().trim(), "an answer");
        assert!(usage::command(&at, None).unwrap().contains("; 1 of "));
        usage::answer(&at, false, "card").unwrap();
        assert!(call(&seats, &dir, &leave, "claude-new", "hello").is_err(), "his no counts from the next call on");
        assert_eq!(std::fs::read_to_string(dir.join("claude.called")).unwrap().lines().count(), 1);
    }

    /// Find A: a figure stands still while the seats are idle, so an old one is not known. Above 60 % it still forbids.
    #[test]
    fn ua_red_a_figure_older_than_fifteen_minutes_is_not_fresh() {
        let seat = |pct: f64, at: f64| Seat { rate: vec![("7d".into(), pct, None)], rate_at: at, ..a_seat("worker", Maker::Claude, Path::new("x"), "m") };
        let now = 10_000.0;
        assert_eq!(used_of(&[], now), None);
        assert_eq!(used_of(&[seat(20.0, now - 900.0)], now), Some(renewal::Used { last: 20.0, fresh: Some(20.0) }));
        assert_eq!(used_of(&[seat(20.0, now - 901.0)], now), Some(renewal::Used { last: 20.0, fresh: None }));
        assert_eq!(used_of(&[seat(70.0, now - 901.0), seat(20.0, now)], now), Some(renewal::Used { last: 70.0, fresh: Some(20.0) }));
    }

    fn reply(d: &Arc<Daemon>, id: &str, decision: &str, token: Option<&str>, pid: Option<u32>) -> bool {
        let mut params = serde_json::json!({"request_id": id, "decision": decision});
        if let Some(t) = token {
            params["operator_token"] = t.into();
        }
        let req = cys::Request { id: 1.into(), method: "feed.reply".into(), params };
        let crate::handlers::Reply::Single(r) = crate::handlers::dispatch(d, req, pid) else { panic!("one answer") };
        r["ok"] == true
    }

    /// Ticket 5: an answer that a seat gives does not count, on the card as little as anywhere else.
    #[test]
    fn ua_red_the_card_takes_yes_and_no_from_the_app_alone() {
        const SEAT: u32 = 424_201;
        let d = crate::team_gate_tests::tmp_daemon("ua-card", false);
        crate::team_gate_tests::seat(&d, "master", SEAT);
        let app = d.operator_token.clone().expect("the daemon has a token of the app");
        assert!(ask_him(&d) && ask_him(&d));
        let cards = open_cards(&d);
        assert_eq!(cards.len(), 1, "one card, however often it is asked");
        for decision in ["yes", "no", "allow", "deny", "dismissed"] {
            assert!(!reply(&d, &cards[0], decision, None, Some(SEAT)), "a seat answered: {decision}");
            assert!(!reply(&d, &cards[0], decision, None, None), "a program without a window answered: {decision}");
            assert!(!reply(&d, &cards[0], decision, Some(&app), Some(SEAT)), "the app's token from inside a window: {decision}");
        }
        for decision in ["allow", "dismissed", ""] {
            assert!(!reply(&d, &cards[0], decision, Some(&app), None), "no answer to this question: {decision}");
        }
        assert_eq!((usage::word(&home(&d)), open_cards(&d).len()), (None, 1), "nothing was decided and the card stands");
        let mut kept = d.feed_items.lock().unwrap().iter().filter(|i| i.request_id == cards[0]).cloned().collect::<Vec<_>>();
        crate::state::reconcile_restored_feed(&mut kept, crate::state::now_epoch() + 9e6, crate::state::FEED_NOTICE_TTL_DEFAULT_SECS);
        assert_eq!(kept[0].status, "pending", "a daemon that starts again closed the only question");
        assert!(reply(&d, &cards[0], "yes", Some(&app), None));
        assert_eq!((usage::word(&home(&d)), open_cards(&d).len()), (Some(true), 0));
    }

    /// The one place to change it later: his own line, entered by him, in the head's window.
    #[test]
    fn ua_red_his_line_in_the_heads_window_changes_the_answer() {
        const HEAD: u64 = 1;
        const WORKER: u64 = 2;
        let d = crate::team_gate_tests::tmp_daemon("ua-line", false);
        d.roles.lock().unwrap().insert("master".into(), HEAD);
        let word = || usage::word(&home(&d));
        let says = |seat: u64, keys: &[&str], record: &str| {
            keys.iter().for_each(|k| crate::repair::grant_note_app_typing(&d, seat, None, k));
            crate::repair::record_prompt_origin(&d, seat, record, None, Some("human"));
        };
        ask_him(&d);
        says(HEAD, &[], "규칙 다듬기 허락");
        assert_eq!(word(), None, "a message that he never typed");
        says(HEAD, &["안녕", "\r"], "규칙 다듬기 허락");
        assert_eq!(word(), None, "he typed another line");
        says(HEAD, &["규칙 다듬기 허락"], "규칙 다듬기 허락");
        assert_eq!(word(), None, "typed, not entered");
        says(HEAD, &["\r"], "규칙 다듬기 허락 하지 마");
        assert_eq!(word(), None, "the message says something else");
        says(WORKER, &["규칙 다듬기 허락", "\r"], "규칙 다듬기 허락");
        assert_eq!(word(), None, "the window of a worker");
        assert_eq!(open_cards(&d).len(), 1);
        says(HEAD, &["규칙 다듬기 허락", "\r"], "규칙 다듬기 허락");
        assert_eq!((word(), open_cards(&d).len()), (Some(true), 0), "his yes, and the card has nothing left to ask");
        says(HEAD, &["rules fitting no", "\r"], "rules fitting no");
        assert_eq!(word(), Some(false));
        says(HEAD, &[], "규칙 다듬기 허락");
        assert_eq!(word(), Some(false), "one line of his was good for two answers");
    }

    /// Head 712 (R6): the look's setting exists only in a debug build; a release build has no code that reads it.
    #[test]
    fn t4_a_release_build_cannot_read_the_look_setting() {
        let src = include_str!("renewal_look.rs");
        let name = ["CYS_RULES_", "LOOK_SECS"].concat();
        let read = format!("std::env::var(\"{name}\")");
        assert_eq!(src.matches(&read).count(), 1, "the setting is read in one place only");
        let at = src.find(&read).unwrap();
        let item = &src[src[..at].rfind("fn look_every()").unwrap()..at];
        let attr = &src[..src[..at].rfind("fn look_every()").unwrap()];
        assert!(attr.trim_end().ends_with("#[cfg(debug_assertions)]"), "the reader is a debug build's only");
        assert!(!item.contains('}'), "the read stands in that function");
        let release = &src[src.find("#[cfg(not(debug_assertions))]\nfn look_every() -> Option<u64> {").expect("the release twin")..];
        assert!(release[..release.find('}').unwrap()].trim_end().ends_with("None"), "a release build has no setting");
        assert!(cfg!(debug_assertions) || look_every().is_none());
    }

    /// Head 731 (join, point 3): a department on its own whole set loses a file while a switch is off. Its seats go over to the base's
    /// rules, and the user hears it once, not with every look; when the file is back and goes again, he hears it again.
    #[test]
    fn t5_a_department_that_goes_over_to_the_bases_rules_tells_the_user_once() {
        const LOST: &str = "directives/RSI_LEARNING_DIRECTIVE.md";
        let home = crate::delivery::tests::isolate_state_dir_for_thread("rules-not-in-use");
        let (base, dept) = (home.join("packs/pack"), home.join("packs/pack-dept-x"));
        for pack in [&base, &dept] {
            for (rel, text) in cys::pack::PACK_ALL.iter().filter(|(rel, _)| cys::living_rules::is_rule(rel)) {
                std::fs::create_dir_all(pack.join(rel).parent().unwrap()).unwrap();
                std::fs::write(pack.join(rel), text).unwrap();
            }
        }
        cys::living_rules::off_gate::ask_with(|| Ok(())); // whoever runs this test stands for him
        cys::living_rules::activation::set(&base, false, false).unwrap();
        assert_eq!(cys::living_rules::shared_root(&dept), dept, "premise: a whole set of its own is its own");
        let d = Daemon::new(home.join("d.sock"));
        let said = || -> Vec<String> { d.feed_items.lock().unwrap().iter().map(|i| i.body.clone()).collect() };
        let mut told = None;
        tell_not_in_use(&d, &dept, &mut told);
        tell_not_in_use(&d, &base, &mut None);
        assert_eq!(said(), Vec::<String>::new(), "nothing has happened");

        let text = std::fs::read(dept.join(LOST)).unwrap();
        std::fs::remove_file(dept.join(LOST)).unwrap();
        assert_eq!(cys::living_rules::shared_root(&dept), base, "premise: its seats now start on the base's rules");
        for _ in 0..3 {
            tell_not_in_use(&d, &dept, &mut told);
        }
        assert_eq!(said().len(), 1, "one line for one change: {:#?}", said());
        assert!(said()[0].contains(LOST) && said()[0].contains("soul.md"), "what is missing and what is not in use: {}", said()[0]);
        assert!(said()[0].contains(&format!("{} 폴더", dept.display())), "where the missing file belongs: {}", said()[0]);

        std::fs::write(dept.join(LOST), text).unwrap();
        tell_not_in_use(&d, &dept, &mut told);
        assert_eq!(said().len(), 1, "back on its own rules");
        std::fs::remove_file(dept.join(LOST)).unwrap();
        tell_not_in_use(&d, &dept, &mut told);
        assert_eq!(said().len(), 2, "gone once more, said once more");
    }

    #[test]
    fn t6_every_look_of_the_daemon_asks_whether_its_own_rules_are_in_use() {
        let src = include_str!("renewal_look.rs");
        let look = &src[src.find("pub fn spawn(").unwrap()..src.find("\nfn tell_not_in_use(").unwrap()];
        let asks = look.find("tell_not_in_use(&daemon, ").expect("the look does not ask");
        // a pack in the middle of an update has files missing for a moment
        assert!(look.find("pack_current_for(").is_some_and(|at| at < asks), "asked before the pack is known to be whole");
    }
}
