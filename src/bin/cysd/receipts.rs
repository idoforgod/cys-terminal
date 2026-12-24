//! Receipts, piece R1 (A5838, PLAN-RECEIPTS-719 + addenda 1 to 5). Every Return a person types in the app at an agent seat
//! gets one line in `receipts-<lane>.jsonl` (state folder, never any text) and later exactly one outcome line. The daemon
//! starts the pack's order intake itself, with its own list of seats and session files, so an order typed at a seat whose
//! login folder has no hook reaches the order list too. Whatever does not end as `swept` is said in one line per seat session.
//! The choice of a session file feeds the intake only, never the resume pin.
//! Piece R2: a machine's message gets its line when the writer reports it written, with the sender the kernel proves and the
//! owner order the sender states. A seat whose typing reaches no order list carries the reason, for the lists and its title.
use crate::state::{now_epoch, Daemon, Surface};
use cys::SpawnPolicy;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc};
use std::time::{Duration, Instant};

const FIRST_LOOK_SECS: f64 = 3.0; // after the seat's last Return
const QUIET_SECS: f64 = 5.0; // no output for this long: the seat's turn is over
const ROW_WINDOW_SECS: f64 = 10.0; // a typed message's row carries the time of typing
const GIVE_UP_SECS: f64 = 600.0;
const NEVER_QUIET_SECS: f64 = 3600.0; // a window that always prints still gets its outcome
const APP_PROOF_SECS: f64 = 60.0;
const TRIES: u32 = 3;
const INGEST_LIMIT: Duration = Duration::from_secs(20);
const TAIL_BYTES: u64 = 8 * 1024 * 1024;
#[cfg(target_os = "macos")]
const LANE_ANSWER: Duration = Duration::from_millis(300); // a message never waits longer for the name of its sender

/// Per seat: when the app last proved a person's typing, and the Returns not yet written down.
#[derive(Default)]
pub(crate) struct TypedMarks {
    pub app_at: f64,
    pub returns: Vec<f64>,
    /// Why what is typed here reaches no order list; `None` = it does, or nothing was typed yet.
    gap: Option<String>,
}

impl TypedMarks {
    /// A person's Return outside a paste reached the pane. Without the app's proof it is a program that claims to be one.
    pub(crate) fn person_return(&mut self, now: f64) {
        if now - self.app_at <= APP_PROOF_SECS {
            self.returns.push(now);
        }
    }
}

#[derive(Clone, Default)]
struct Receipt {
    id: String,
    at: f64,
    surface: u64,
    role: String,
    session: Option<String>,
    folder: Option<String>,
    /// Written before this daemon started: its window is gone, the number may belong to another seat now.
    read_back: bool,
    /// One ingest has read the file while the seat was still working.
    seen: bool,
    tries: u32,
    next: f64,
}

impl Receipt {
    fn row(&self, daemon: &Daemon) -> Value {
        let lane = cys::lane::lane_key(&daemon.socket_path);
        json!({"v": 1, "id": self.id, "kind": "human", "at": self.at, "lane": lane,
            "to": {"surface": self.surface, "role": self.role, "session": self.session, "folder": self.folder},
            "sender": {"lane": lane, "surface": null, "role": null, "proof": "app"},
            "bytes": null, "sha256": null, "ref": null, "origin_order": null})
    }
}

#[derive(Default)]
pub(crate) struct Receipts {
    path: PathBuf,
    count: u64,
    open: Vec<Receipt>,
    last: HashMap<u64, f64>,
    /// Seats without a hook: the file proven to be theirs.
    pairs: HashMap<u64, PathBuf>,
    told: HashSet<(u64, Option<String>)>,
    store_due: f64,
}

pub(crate) fn spawn(daemon: Arc<Daemon>) {
    let spawned = std::thread::Builder::new().name("cysd-receipts".into()).spawn(move || {
        let mut receipts = Receipts::open(&daemon);
        loop {
            let tick = std::panic::AssertUnwindSafe(|| receipts.tick(&daemon, now_epoch()));
            if std::panic::catch_unwind(tick).is_err() {
                eprintln!("cysd: a receipts tick panicked; the next one goes on");
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    if let Err(e) = spawned {
        eprintln!("cysd: the receipts did not start ({e}) - orders typed at a seat without a hook are not listed");
    }
}

fn state_file(daemon: &Daemon, name: &str, kind: &str) -> PathBuf {
    crate::delivery::pack_state_dir().join(format!("{name}-{}.{kind}", cys::lane::lane_key(&daemon.socket_path)))
}

fn store_dir() -> PathBuf {
    cys::pack::pack_dir().join("round").join("_open_orders")
}

/// What a machine's message carries until it is delivered: who sent it and the owner order it states. `Err` = a wrong order.
/// Nothing for a person's message.
pub(crate) fn note(daemon: &Daemon, params: &Value, from: Option<u64>, caller: Option<u32>, person: bool) -> Result<Value, String> {
    let stated = params.get("origin_order").cloned().unwrap_or(Value::Null);
    let id = |s: &str| s.len() <= 64 && !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let good = stated.as_str().is_some_and(|s| s == "none" || s.strip_prefix("O-").is_some_and(id));
    if !good && !stated.is_null() {
        return Err("origin_order is \"none\" or an order id (O- and at most 64 letters, digits, hyphens); nothing was typed".into());
    }
    Ok(if person { Value::Null } else { json!({"sender": sender(daemon, from, caller), "origin_order": stated}) })
}

/// The receipt of a message as far as it is known before its delivery; never the text.
pub(crate) fn draft(note: &Value, text: &str, reference: &str) -> Value {
    if note["sender"].is_null() {
        return Value::Null;
    }
    let text = text.trim_end_matches(['\r', '\n']);
    json!({"v": 1, "id": format!("R-{reference}"), "kind": "machine", "sender": note["sender"], "bytes": text.len(),
           "sha256": crate::delivery::digest_text(text), "ref": reference, "origin_order": note["origin_order"]})
}

/// The writer wrote this message with its Return into an agent's window.
pub(crate) fn delivered(daemon: &Daemon, s: &Surface, mut draft: Value) {
    if draft.is_null() || agent_of(s).is_empty() {
        return;
    }
    draft["at"] = json!(now_epoch());
    draft["lane"] = json!(cys::lane::lane_key(&daemon.socket_path));
    draft["to"] = json!({"surface": s.id, "role": role_of(s), "session": registered(s).as_deref().and_then(stem),
                         "folder": *s.claude_config_dir.lock().unwrap_or_else(|e| e.into_inner())});
    append(&state_file(daemon, "receipts", "jsonl"), &draft);
}

/// Who sent it, proven by the process at the other end of the connection; a name the message gives is never used.
fn sender(daemon: &Daemon, from: Option<u64>, caller: Option<u32>) -> Value {
    if let Some(sid) = from {
        let role = daemon.get_surface(sid).map(|s| role_of(&s));
        return json!({"lane": cys::lane::lane_key(&daemon.socket_path), "surface": sid, "role": role, "proof": "pane"});
    }
    #[cfg(target_os = "macos")]
    if let Some(caller) = caller {
        let (tx, rx) = std::sync::mpsc::channel();
        let own = daemon.socket_path.clone();
        let asked = std::thread::Builder::new().name("cysd-sender".into()).spawn(move || tx.send(other_lane(caller, &own)));
        if let Some(found) = asked.ok().and_then(|_| rx.recv_timeout(LANE_ANSWER).ok()).flatten() {
            return found;
        }
    }
    let _ = caller;
    json!({"lane": null, "surface": null, "role": null, "proof": "none"})
}

/// The seat of another lane this process runs in. The kernel names the process behind each lane's socket; if one of them is an
/// ancestor of the caller, that lane is asked which of its seats holds the caller. Nothing is kept: seats and daemons change.
#[cfg(target_os = "macos")]
fn other_lane(caller: u32, own: &Path) -> Option<Value> {
    let mut line = vec![caller];
    while let Some(parent) = crate::state::proc_brief(line[line.len() - 1]).and_then(|b| b.parent).filter(|p| *p > 1 && line.len() < 32) {
        line.push(parent);
    }
    let mut doors = cys::lane::registry_sockets(&cys::lane::registry_path())?;
    doors.push(cys::default_socket_path().display().to_string());
    let behind = |door: &String| std::os::unix::net::UnixStream::connect(door).ok().and_then(|c| crate::peer_pid(&c));
    let door = doors.iter().filter(|d| Path::new(d) != own).find(|d| behind(d).is_some_and(|p| line.contains(&p)))?;
    let crate::lane_watch::Reply::Answer(said) = crate::lane_watch::ask(Path::new(door), "surface.list") else { return None };
    let seats = said["surfaces"].as_array()?;
    let seat = line.iter().find_map(|p| seats.iter().find(|s| s["pid"] == *p && s["exited"] != true))?;
    Some(json!({"lane": cys::lane::lane_key(Path::new(door)), "surface": seat["surface_id"], "role": seat["role"], "proof": "other-lane"}))
}

/// `order_list_gap` of surface.list and org.status: why what is typed at this seat reaches no order list, or null.
pub(crate) fn gap(s: &Surface) -> Value {
    json!(s.typed_marks.lock().unwrap_or_else(|e| e.into_inner()).gap)
}

fn set_gap(s: &Surface, why: Option<String>) {
    s.typed_marks.lock().unwrap_or_else(|e| e.into_inner()).gap = why;
}

fn append(path: &Path, row: &Value) {
    if let crate::delivery::Outcome::Failed(why) = crate::delivery::append_line(path, row) {
        eprintln!("cysd: a receipt could not be written: {why}");
    }
}

/// When the order list was created: it ignores every message older than that.
fn store_created() -> Option<f64> {
    let text = std::fs::read_to_string(store_dir().join("store.json")).ok()?;
    serde_json::from_str::<Value>(&text).ok()?["created_at"].as_f64()
}

/// The end of a file, at most `TAIL_BYTES`.
fn tail(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))?;
    let mut bytes = Vec::new();
    f.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Did the intake write a message of this seat down although the store is younger (the hook brought it)?
fn already_listed(r: &Receipt) -> bool {
    let seat = r.surface.to_string();
    tail(&store_dir().join("log.jsonl")).unwrap_or_default().lines().any(|l| {
        serde_json::from_str::<Value>(l).is_ok_and(|v| {
            v["surface"] == seat.as_str() && v["ts"].as_f64().is_some_and(|t| t >= r.at - 2.0 && t <= r.at + ROW_WINDOW_SECS)
        })
    })
}

/// The time of typing, for a row that holds a message typed at the seat (also one queued behind a running turn).
fn typed_row_at(line: &str) -> Option<f64> {
    if !line.contains("\"user\"") && !line.contains("queued_command") {
        return None;
    }
    crate::usage::user_turn_at("claude", line).or_else(|| {
        let v: Value = serde_json::from_str(line).ok()?;
        (v["attachment"]["type"] == "queued_command").then_some(())?;
        let at = chrono::DateTime::parse_from_rfc3339(v["timestamp"].as_str()?).ok()?;
        Some(at.timestamp_millis() as f64 / 1000.0)
    })
}

/// Did the file gain the row of a Return at `at`? How far its closest row is from that moment.
fn row_distance(path: &Path, at: f64) -> Option<f64> {
    if crate::usage::mtime_epoch(path) < at - 1.0 {
        return None;
    }
    let text = tail(path).unwrap_or_default();
    let rows = text.lines().filter_map(typed_row_at).filter(|t| *t >= at - 1.0 && *t <= at + ROW_WINDOW_SECS);
    rows.map(|t| (t - at).abs()).min_by(f64::total_cmp)
}

fn silent_for(s: &Surface) -> f64 {
    s.last_output.lock().unwrap_or_else(|e| e.into_inner()).elapsed().as_secs_f64()
}

fn gone(s: &Surface) -> bool {
    s.exited.load(Ordering::Relaxed)
}

fn name(role: &str, surface: u64) -> String {
    if role.is_empty() { cys::surface_ref(surface) } else { role.to_string() }
}

fn role_of(s: &Surface) -> String {
    s.role.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// The agent that runs in the window, "" for none.
fn agent_of(s: &Surface) -> String {
    s.agent_meta.lock().unwrap_or_else(|e| e.into_inner()).clone().map(|(a, _)| a).unwrap_or_default()
}

fn registered(s: &Surface) -> Option<PathBuf> {
    s.registered_transcript.lock().unwrap_or_else(|e| e.into_inner()).clone().map(PathBuf::from)
}

fn stem(p: &Path) -> Option<String> {
    p.file_stem().map(|s| s.to_string_lossy().into_owned())
}

impl Receipts {
    /// Reads the open receipts back: a receipt without an outcome line is open, whatever the daemon did in between.
    pub(crate) fn open(daemon: &Daemon) -> Self {
        let path = state_file(daemon, "receipts", "jsonl");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut open: Vec<Receipt> = Vec::new();
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            let Some(id) = v["id"].as_str() else { continue };
            if v.get("outcome").is_some() {
                open.retain(|r| r.id != id);
            } else if v["kind"] == "human" {
                let field = |k: &str| v["to"][k].as_str().map(String::from);
                open.push(Receipt {
                    id: id.into(),
                    at: v["at"].as_f64().unwrap_or(0.0),
                    surface: v["to"]["surface"].as_u64().unwrap_or(0),
                    role: field("role").unwrap_or_default(),
                    session: field("session"),
                    folder: field("folder"),
                    read_back: true,
                    ..Default::default()
                });
            }
        }
        Receipts { path, open, ..Default::default() }
    }

    pub(crate) fn tick(&mut self, daemon: &Arc<Daemon>, now: f64) {
        let mut all: Vec<Arc<Surface>> =
            daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        all.sort_by_key(|s| s.id);
        for s in &all {
            let returns = std::mem::take(&mut s.typed_marks.lock().unwrap_or_else(|e| e.into_inner()).returns);
            if returns.is_empty() || agent_of(s).is_empty() {
                continue;
            }
            for at in returns {
                self.receive(daemon, s, &all, at);
            }
        }
        self.begin_anew(daemon);
        if store_created().is_none() && now >= self.store_due {
            // The list ignores messages older than itself, so it has to exist before the first one.
            let first = self.store_due == 0.0;
            self.store_due = now + 60.0;
            match self.ingest(daemon, &all, &[]) {
                Err((why, _)) if first => eprintln!("cysd: the order list of this lane does not exist yet: {why}; tried every minute"),
                _ => {}
            }
        }
        let mut wanted: Vec<(Receipt, PathBuf, bool)> = Vec::new();
        for r in self.open.clone() {
            let last = self.last.get(&r.surface).copied().unwrap_or(0.0);
            if now < r.next || now - last < FIRST_LOOK_SECS {
                continue;
            }
            let seat = all.iter().find(|s| !r.read_back && s.id == r.surface && !gone(s));
            let quiet = seat.is_none_or(|s| silent_for(s) >= QUIET_SECS) || now - r.at >= NEVER_QUIET_SECS;
            if r.seen && !quiet {
                continue;
            }
            match self.session_file(&r, &all, now) {
                Ok(file) => wanted.push((r, file, quiet)),
                Err((outcome, why)) if quiet && now - r.at >= GIVE_UP_SECS => self.settle(&r, &all, outcome, &why, now),
                Err(_) => self.change(&r.id, |r| r.next = now + 10.0),
            }
        }
        if wanted.is_empty() {
            return;
        }
        let files: Vec<(Receipt, PathBuf)> = wanted.iter().map(|(r, f, _)| (r.clone(), f.clone())).collect();
        match self.ingest(daemon, &all, &files) {
            Ok(()) => {
                for (r, _, quiet) in wanted {
                    if !quiet {
                        self.change(&r.id, |r| r.seen = true);
                    } else if store_created().is_none_or(|born| born > r.at) && !already_listed(&r) {
                        let why = "the order list is younger than this message; please type it again";
                        self.settle(&r, &all, "before-store", why, now);
                    } else {
                        self.settle(&r, &all, "swept", "", now);
                    }
                }
            }
            Err((why, busy)) => {
                for (r, _, _) in wanted {
                    if busy && now - r.at < GIVE_UP_SECS {
                        self.change(&r.id, |r| r.next = now + 10.0); // a hook's ingest holds the list: no failure yet
                    } else if r.tries + 1 >= TRIES {
                        self.settle(&r, &all, "ingest-failed", &format!("the intake failed {TRIES} times: {why}"), now);
                    } else {
                        self.change(&r.id, |r| r.tries += 1);
                    }
                }
            }
        }
    }

    /// The file stays under the size of the delivery ledger: the full one is kept once beside it, the open receipts go along.
    fn begin_anew(&self, daemon: &Daemon) {
        if crate::delivery::rotate_if_needed(&self.path) {
            self.open.iter().for_each(|r| append(&self.path, &r.row(daemon)));
        }
    }

    fn change(&mut self, id: &str, f: impl FnOnce(&mut Receipt)) {
        if let Some(r) = self.open.iter_mut().find(|r| r.id == id) {
            f(r);
        }
    }

    fn receive(&mut self, daemon: &Daemon, s: &Arc<Surface>, all: &[Arc<Surface>], at: f64) {
        self.count += 1;
        let mut r = Receipt {
            id: format!("R-{}-{}-{}", (at * 1000.0) as u64, s.id, self.count),
            at,
            surface: s.id,
            role: role_of(s),
            session: None,
            folder: s.claude_config_dir.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            ..Default::default()
        };
        let found = self.session_file(&r, all, at);
        r.session = found.as_deref().ok().and_then(stem);
        if let (true, Err((_, why))) = (agent_of(s) != "claude", found) {
            set_gap(s, Some(why)); // said at once: waiting cannot change it
        }
        append(&self.path, &r.row(daemon));
        self.last.insert(s.id, at);
        self.open.push(r);
    }

    fn settle(&mut self, r: &Receipt, all: &[Arc<Surface>], outcome: &str, why: &str, now: f64) {
        let mut row = json!({"v": 1, "id": r.id, "outcome": outcome, "at": now});
        if let Some(s) = all.iter().find(|s| !r.read_back && s.id == r.surface) {
            set_gap(s, (outcome != "swept").then(|| why.to_string()));
        }
        if outcome != "swept" && self.told.insert((r.surface, r.session.clone())) {
            let at = chrono::DateTime::from_timestamp(r.at as i64, 0).map(|t| t.to_rfc3339()).unwrap_or_default();
            row["line"] = json!(format!(
                "seat {}: the messages typed here reach no order list (login folder {}): {why} (message of {at})",
                name(&r.role, r.surface),
                r.folder.as_deref().unwrap_or("unknown"),
            ));
        }
        append(&self.path, &row);
        self.open.retain(|o| o.id != r.id);
    }

    /// Which session file holds this seat's messages. `Err` = (the outcome if it stays so, why).
    fn session_file(&mut self, r: &Receipt, all: &[Arc<Surface>], now: f64) -> Result<PathBuf, (&'static str, String)> {
        let file = self.find_file(r, all, now)?;
        match std::fs::File::open(&file) {
            Ok(_) => Ok(file),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(no_file()),
            Err(e) => Err(("unreadable", format!("its conversation file cannot be read ({})", e.kind()))),
        }
    }

    fn find_file(&mut self, r: &Receipt, all: &[Arc<Surface>], now: f64) -> Result<PathBuf, (&'static str, String)> {
        let seat = all.iter().find(|s| !r.read_back && s.id == r.surface);
        if let Some(s) = seat {
            let agent = agent_of(s);
            if agent != "claude" {
                return Err(("unreadable", format!("the order list reads Claude seats only, this is {agent}")));
            }
            if let Some(file) = registered(s) {
                return Ok(file);
            }
        }
        let Some(s) = seat.filter(|s| !gone(s)) else {
            // The window is gone: only what was proven while it stood counts.
            let proven = if r.read_back { None } else { self.pairs.get(&r.surface).cloned() };
            return proven.or_else(|| by_session(r)).ok_or_else(|| {
                ("undecided", "its window closed before its conversation file was known".to_string())
            });
        };
        let Some(place) = crate::usage::unregistered_claude(s, all) else { return Err(no_file()) };
        let known = self.pairs.get(&s.id).filter(|p| place.written_since_start(p)).cloned();
        let others: HashSet<PathBuf> = self.pairs.iter().filter(|(id, _)| **id != s.id).map(|(_, p)| p.clone()).collect();
        let free: Vec<PathBuf> = place.files().into_iter().filter(|p| !others.contains(p)).collect();
        let mut gained: Vec<(f64, &PathBuf)> = free.iter().filter_map(|p| Some((row_distance(p, r.at)?, p))).collect();
        gained.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Another seat in the same folders that printed anything since 10 s before this Return may own the row.
        let alone = place.sharers.iter().all(|o| silent_for(o) >= now - r.at + ROW_WINDOW_SECS);
        if let Some((_, closest)) = gained.first() {
            let only = gained.len() == 1 || place.sharers.is_empty();
            if only && (alone || known.as_ref() == Some(*closest)) {
                self.pairs.insert(s.id, (*closest).clone());
                return Ok((*closest).clone());
            }
        }
        if let Some(k) = known {
            if gained.is_empty() || gained.iter().any(|(_, p)| **p == k) {
                return Ok(k); // nothing typed as a message (a menu, /model), or its own row among others
            }
        }
        if gained.is_empty() && place.sharers.is_empty() {
            if let Some(newest) = free.into_iter().filter(|p| place.written_since_start(p)).max_by(|a, b| {
                crate::usage::mtime_epoch(a).total_cmp(&crate::usage::mtime_epoch(b))
            }) {
                return Ok(newest);
            }
            return Err(no_file());
        }
        let names: Vec<String> = place.sharers.iter().map(|o| name(&role_of(o), o.id)).collect();
        Err(("undecided", format!("not told apart from what else runs in the same folders ({})", names.join(", "))))
    }

    /// One run of the pack's intake with the daemon's own seat list. `Err` = (why, another ingest holds the list).
    fn ingest(&self, daemon: &Daemon, all: &[Arc<Surface>], wanted: &[(Receipt, PathBuf)]) -> Result<(), (String, bool)> {
        let script = cys::pack::pack_dir().join("bin").join("javis_open_orders.py");
        if !script.is_file() {
            return Err((format!("no intake at {}", script.display()), false));
        }
        let mut rows: Vec<Value> = Vec::new();
        let seat_row = |surface: u64, role: &str, agent: &str, file: &Path| {
            json!({"surface_ref": cys::surface_ref(surface), "role": role, "agent": agent,
                   "usage": {"session_file": file}, "registered_session_id": stem(file)})
        };
        for s in all.iter().filter(|s| !gone(s)) {
            let agent = agent_of(s);
            let seen = s.observed_usage.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|u| PathBuf::from(&u.session_file));
            let file = registered(s).or_else(|| self.pairs.get(&s.id).cloned()).or(seen).unwrap_or_default();
            rows.push(seat_row(s.id, &role_of(s), &agent, &file));
        }
        for (r, file) in wanted {
            let row = seat_row(r.surface, &r.role, "claude", file);
            if !rows.iter().any(|o| o["usage"] == row["usage"]) {
                rows.push(row);
            }
        }
        let list = state_file(daemon, "receipts-seats", "json");
        let out = state_file(daemon, "receipts-ingest", "out");
        let fail = |e: std::io::Error| (e.to_string(), false);
        std::fs::write(&list, json!({"surfaces": rows}).to_string()).map_err(fail)?;
        let log = std::fs::File::create(&out).map_err(fail)?;
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
        let mut cmd = cys::python_command(crate::bundled_python3(&exe_dir).unwrap_or_else(|| "python3".into()));
        cmd.arg(&script)
            .args(["ingest", "--status-file"])
            .arg(&list)
            .env(cys::ENV_SOCKET, &daemon.socket_path)
            .env(cys::pack::ENV_PACK_DIR, cys::pack::pack_dir())
            .env("CYS_STATE_DIR", crate::delivery::pack_state_dir())
            .env(cys::ENV_PY_UTF8, cys::PY_UTF8_ON)
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone().map_err(fail)?)
            .stderr(log)
            .no_autostart()
            .spawn_policy(cys::ChildLifetime::Attached);
        let mut child = cmd.spawn().map_err(|e| (format!("no Python to run it ({e})"), false))?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait().map_err(fail)? {
                Some(status) => break status,
                None if started.elapsed() >= INGEST_LIMIT => {
                    let stopped = child.kill().and_then(|()| child.wait());
                    return Err((format!("time limit of {} s ({stopped:?})", INGEST_LIMIT.as_secs()), false));
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        let said = std::fs::read_to_string(&out).unwrap_or_default();
        if !status.success() {
            return Err((format!("it ended with {status}, see {}", out.display()), false));
        }
        let result = said.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok()).unwrap_or_default();
        let short = &result["sweep"]["deadline"];
        match result["state"].as_str() {
            Some("ok") if short.is_null() => Ok(()),
            Some("ok") => Err((format!("not finished in its time: {short}"), false)),
            Some("locked") => Err(("another run holds the list".into(), true)),
            _ => Err((format!("it said {}, see {}", result["detail"], out.display()), false)),
        }
    }
}

fn no_file() -> (&'static str, String) {
    ("no-session-file", "no conversation file of it was found".into())
}

/// A seat that is gone: `<login folder>/projects/<any>/<session>.jsonl`.
fn by_session(r: &Receipt) -> Option<PathBuf> {
    let (folder, session) = (r.folder.as_ref()?, r.session.as_ref()?);
    let projects = std::fs::read_dir(Path::new(folder).join("projects")).ok()?;
    projects.flatten().map(|d| d.path().join(format!("{session}.jsonl"))).find(|p| p.is_file())
}
