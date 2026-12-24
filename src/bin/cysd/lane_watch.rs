//! A4578 A5 P3: the base watcher, the only starter of lanes (ruling 4 p2, p7; ruling 5 B1; add-2 A1 A6 M2; P3 M1-M6, Q2).
use crate::governance::{lane_put_back_decision, LaneFacts, LaneVerdict};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

const WINDOW: u64 = 1800;
const PAUSES: [u64; 3] = [30, 120, 600];
const INTENT_KEYS: [&str; 4] = ["intent", "since", "by", "generation"];
static LANE_NOTES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// An owner intent of lane-intent.json (`intent`); no record = Running (A1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Intent {
    Running,
    Stopped,
    Deleted,
}

/// One lane at one look (CR-3); restarts and alerted come from lane-budget.json (across base restarts).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WatchFacts {
    pub intent: Intent,
    pub in_registry: bool,
    pub answers: bool,
    pub service_running: bool,
    pub down_for: u64,
    pub first_look: bool,
    pub restarts: usize,
    pub alerted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WatchMove {
    Nothing,
    Wait,
    Start { counted: bool },
    GiveUp(String),
    Quiet,
}

/// The decision table (CR-3). The first look of a base life starts a down lane uncounted; a base restart keeps the pause.
pub(crate) fn watch_move(lane: &str, f: &WatchFacts) -> WatchMove {
    match f.restarts {
        _ if f.intent != Intent::Running || !f.in_registry || f.answers || f.service_running => WatchMove::Nothing,
        _ if f.alerted => WatchMove::Quiet,
        n if n >= 3 => WatchMove::GiveUp(crashed(lane)),
        0 if f.first_look => WatchMove::Start { counted: false },
        n if f.down_for >= PAUSES[n] => WatchMove::Start { counted: true },
        _ => WatchMove::Wait,
    }
}

fn crashed(lane: &str) -> String {
    format!("lane {lane} crashed 3 times in 30 min; restart it from the app")
}

/// One lane's crash budget in lane-budget.json (M2 + A6).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Budget {
    pub restarts: Vec<u64>,
    pub alerted: bool,
}

pub(crate) fn read_budget(path: &Path) -> BTreeMap<String, Budget> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub(crate) fn write_budget(path: &Path, budget: &BTreeMap<String, Budget>) -> std::io::Result<()> {
    cys::atomic_write_json(path, budget)
}

#[derive(Debug, Clone)]
pub(crate) struct LaneNow {
    pub name: String,
    pub intent: Intent,
    pub generation: u64,
    pub in_registry: bool,
    pub answers: bool,
    pub seat_answers: bool,
    pub service_running: bool,
}

struct Starting {
    lane: String,
    at: u64,
    socket_at: Option<u64>,
    counted: bool,
}

/// One base life: down times, the start queue (one at a time: socket in `ready_secs`, seat answer `seat_secs` after it).
pub(crate) struct Watcher {
    budget: BTreeMap<String, Budget>,
    ready_secs: u64,
    seat_secs: u64,
    down_since: BTreeMap<String, u64>,
    seen: HashSet<String>,
    queue: Vec<(String, u64, bool)>,
    current: Option<Starting>,
    wanted: Box<dyn Fn(&str, u64) -> bool>,
}

impl Watcher {
    pub(crate) fn new(budget: BTreeMap<String, Budget>, ready_secs: u64, seat_secs: u64) -> Self {
        let (down_since, seen, queue) = (BTreeMap::new(), HashSet::new(), Vec::new());
        Watcher { budget, ready_secs, seat_secs, down_since, seen, queue, current: None, wanted: Box::new(|_: &str, _: u64| true) }
    }

    /// One tick at `now` (epoch seconds) over `lanes`; `start` starts one lane and returns at once. Returns the alerts.
    pub(crate) fn tick(&mut self, now: u64, lanes: &[LaneNow], start: &mut dyn FnMut(&str)) -> Vec<String> {
        let by: BTreeMap<&str, &LaneNow> = lanes.iter().map(|l| (l.name.as_str(), l)).collect();
        self.budget.values_mut().for_each(|b| b.restarts.retain(|&t| now < t + WINDOW));
        if let Some(c) = self.current.as_mut() {
            let released = match by.get(c.lane.as_str()) {
                Some(l) if l.intent != Intent::Running || (l.answers && l.seat_answers) => true,
                Some(l) if l.answers => now > *c.socket_at.get_or_insert(now) + self.seat_secs,
                _ if c.socket_at.is_some() => true, // it answered, then went down: the next look restarts it, counted
                _ if now > c.at + self.ready_secs => {
                    if !c.counted && !by.get(c.lane.as_str()).is_some_and(|l| l.service_running) {
                        self.budget.entry(c.lane.clone()).or_default().restarts.push(now); // M2: a timeout is a crash
                    }
                    true
                }
                _ => false,
            };
            if released {
                self.current = None;
            }
        }
        let mut alerts = Vec::new();
        for l in lanes {
            let first_look = self.seen.insert(l.name.clone());
            if l.answers || l.service_running {
                self.queue.retain(|q| q.0 != l.name); // F10: it runs by now
                self.down_since.remove(&l.name);
                if l.answers && self.budget.get(&l.name).is_some_and(|b| b.alerted) {
                    self.budget.remove(&l.name); // it runs again after the alert: an owner retry clears the budget
                }
                continue;
            }
            let b = self.budget.get(&l.name).cloned().unwrap_or_default();
            let down_for = now - *self.down_since.entry(l.name.clone()).or_insert(now);
            let f = WatchFacts { intent: l.intent, in_registry: l.in_registry, answers: false, service_running: false, down_for,
                first_look, restarts: b.restarts.len(), alerted: b.alerted };
            match watch_move(&l.name, &f) {
                WatchMove::Start { counted } if !self.current.as_ref().is_some_and(|c| c.lane == l.name)
                    && !self.queue.iter().any(|q| q.0 == l.name) => self.queue.push((l.name.clone(), l.generation, counted)),
                // F9: not while this lane is being started: the third start gets its full time
                WatchMove::GiveUp(t) if !self.current.as_ref().is_some_and(|c| c.lane == l.name) => {
                    self.budget.entry(l.name.clone()).or_default().alerted = true;
                    alerts.push(t);
                }
                _ => {}
            }
        }
        while self.current.is_none() && !self.queue.is_empty() {
            let (lane, generation, counted) = self.queue.remove(0);
            // B1-5 + M2: just before the act the lane is still wanted, of the same generation, and down; both files again
            let l = by.get(lane.as_str());
            if l.is_some_and(|l| l.intent == Intent::Running && l.generation == generation && l.in_registry && !l.answers)
                && (self.wanted)(&lane, generation)
            {
                if counted {
                    self.budget.entry(lane.clone()).or_default().restarts.push(now);
                }
                start(&lane);
                self.current = Some(Starting { lane, at: now, socket_at: None, counted });
            }
        }
        alerts
    }

    #[cfg(test)]
    pub(crate) fn budget(&self) -> &BTreeMap<String, Budget> {
        &self.budget
    }

    /// Q2: the lanes held after three crashes in 30 min, until they answer again.
    pub(crate) fn given_up(&self) -> Vec<String> {
        self.budget.iter().filter(|(_, b)| b.alerted).map(|(n, _)| n.clone()).collect()
    }
}

/// One lane socket at one look (M1): Gone = refused or nothing there; Silent = another connect error, or no usable answer
/// in 5 s (alive: a full backlog refuses, an old-class lane answers late); Answer = the result.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Reply {
    Gone,
    Silent,
    Answer(Value),
}

pub(crate) fn connect_reply(kind: std::io::ErrorKind) -> Reply {
    match kind {
        std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound => Reply::Gone,
        _ => Reply::Silent,
    }
}

/// M1: down = Gone twice, 2 s apart: the Gone lanes of a look are asked again after one pause.
pub(crate) fn ask_twice(names: &[String], ask: &mut dyn FnMut(&str) -> Reply, pause: &mut dyn FnMut()) -> BTreeMap<String, Reply> {
    let mut r: BTreeMap<String, Reply> = names.iter().map(|n| (n.clone(), ask(n))).collect();
    if r.values().any(|x| *x == Reply::Gone) {
        pause();
        r.iter_mut().filter(|(_, x)| **x == Reply::Gone).for_each(|(n, x)| *x = ask(n));
    }
    r
}

/// M2: right before a launch, both files again: row there, intent running, same generation (no record = running, 0).
pub(crate) fn still_wanted(registry: &Path, intents: &Path, lane: &str, generation: u64) -> bool {
    let (Some(reg), Some(v)) = (read_json(registry), read_json(intents)) else { return false };
    let rec = &v["lanes"][lane];
    reg["depts"].get(lane).is_some()
        && rec["intent"].as_str().unwrap_or("running") == "running"
        && rec["generation"].as_u64().unwrap_or(0) == generation
}

/// M4 + M5: the rows of depts.json and the seeded intent copy; Err names the file and what is wrong with it. F12: no list and
/// no record that is not deleted = an installation without departments.
pub(crate) fn look_files(registry: &Path, intents: &Path, now: u64) -> Result<(Map<String, Value>, Map<String, Value>), &'static str> {
    if std::fs::metadata(registry).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        let copy = seed_intents(intents, &Map::new(), now).ok_or("lane-intent.json cannot be read")?;
        let live = copy.values().any(|r| r["intent"] != "deleted");
        return if live { Err("the department list is missing") } else { Ok((Map::new(), copy)) };
    }
    let rows = read_json(registry).and_then(|v| v.get("depts")?.as_object().cloned()).ok_or("the department list cannot be read")?;
    let copy = seed_intents(intents, &rows, now).ok_or("lane-intent.json cannot be read")?;
    // F11: the last check before a launch reads this file again; without it no lane would ever start
    if intents.exists() || rows.is_empty() { Ok((rows, copy)) } else { Err("lane-intent.json cannot be written") }
}

/// M4: never silently off: one line when lanes stop being started (or the reason changes), one when watched again.
pub(crate) fn blind_line(was: &mut Option<&'static str>, now: Option<&'static str>) -> Option<String> {
    let line = match now {
        Some(w) if *was != Some(w) => Some(format!("lanes are not started while {w}")),
        None if was.is_some() => Some("lanes are watched again".to_string()),
        _ => None,
    };
    *was = now;
    line
}

/// Q2 b: system.identify `lane_notes`, the holds of the base watcher's last look by lane ({} in a lane).
pub(crate) fn lane_notes() -> Value {
    json!(*LANE_NOTES.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn set_lane_notes(notes: BTreeMap<String, String>) {
    *LANE_NOTES.lock().unwrap_or_else(|e| e.into_inner()) = notes;
}

/// B1-4 + B1-5 (ruling 5 B1): records missing from depts.json are put back, held or left; returns the notices.
pub(crate) fn put_back_pass(
    registry: &Path,
    intents: &Path,
    answers: &dyn Fn(&str) -> bool,
    noticed: &mut HashSet<String>,
) -> Result<Vec<String>, String> {
    let rows = |r: &Path| read_json(r).and_then(|v| v.get("depts")?.as_object().cloned()).ok_or("the department list cannot be read");
    let have = rows(registry)?;
    let copy = read_json(intents).unwrap_or_default();
    let (mut notes, mut back) = (Vec::new(), Vec::new());
    for (name, rec) in copy["lanes"].as_object().into_iter().flatten().filter(|(n, _)| !have.contains_key(*n)) {
        let mut row = rec.clone();
        row.as_object_mut().into_iter().for_each(|o| INTENT_KEYS.iter().for_each(|k| drop(o.remove(*k))));
        let generation = rec["generation"].as_u64().unwrap_or(0);
        let f = LaneFacts { name, copy_row: &row, in_registry: false, socket_answers: answers(name), tombstone: false,
            old_removal_record: false, generation, owner_delete_generation: (rec["intent"] == "deleted").then_some(generation) };
        match lane_put_back_decision(&f, noticed) {
            LaneVerdict::PutBack(r) => back.push((name.clone(), r, generation)),
            LaneVerdict::Hold { notice: Some(t) } => notes.push(t),
            _ => {}
        }
    }
    // M2 + M3: under both writers' locks, taken without waiting (none = no write in this look), the intent file is read
    // again: a record its owner deleted, removed or gave a new generation while the sockets were asked is not put back
    let (Some(_i), Some(_r)) = (lock(intents), lock(registry)) else { return Ok(notes) };
    let mut reg = read_json(registry).filter(|v| v["depts"].is_object()).ok_or("the department list cannot be read")?;
    let now = read_json(intents).ok_or("lane-intent.json cannot be read")?;
    let d = reg["depts"].as_object_mut().ok_or("the department list cannot be read")?;
    let before = d.len();
    for (n, r, g) in back {
        let rec = &now["lanes"][n.as_str()];
        if rec.is_object() && rec["intent"] != "deleted" && rec["generation"].as_u64().unwrap_or(0) == g {
            d.entry(n).or_insert(r);
        }
    }
    if d.len() > before {
        cys::atomic_write_json(registry, &reg).map_err(|e| e.to_string())?;
    }
    Ok(notes)
}

/// S9-g: a lane that answers but whose roster cannot be read; one notice at 30 min, a readable roster resets.
#[derive(Debug, Default)]
pub(crate) struct RosterWatch {
    since: BTreeMap<String, u64>,
    said: HashSet<String>,
}

impl RosterWatch {
    pub(crate) fn observe(&mut self, lane: &str, known: bool, now: u64) -> Option<String> {
        if known {
            self.since.remove(lane);
            self.said.remove(lane);
            return None;
        }
        let since = *self.since.entry(lane.to_string()).or_insert(now);
        (now >= since + WINDOW && self.said.insert(lane.to_string())).then(|| roster_unknown(lane))
    }
}

fn roster_unknown(lane: &str) -> String {
    format!("department {lane} answers, but its seat list could not be read for 30 min")
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(cys::strip_utf8_bom(&std::fs::read_to_string(path).ok()?)).ok()
}

/// The writers' lock on `<file>.lock`, taken without waiting (M3: none = no write in this look), on every OS; Windows locks no file
/// that was opened for append.
pub(crate) fn lock(path: &Path) -> Option<std::fs::File> {
    let mut p = path.as_os_str().to_owned();
    p.push(".lock");
    let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(p).ok()?;
    f.try_lock().is_ok().then_some(f)
}

/// B1 + M5: a record per row = its keys + the four intent fields (new: running, base, 0); written under the lock only.
fn seed_intents(path: &Path, rows: &Map<String, Value>, now: u64) -> Option<Map<String, Value>> {
    let lock = lock(path);
    let mut v = match std::fs::read_to_string(path) {
        Ok(t) => serde_json::from_str::<Value>(cys::strip_utf8_bom(&t)).ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({"version": 1, "lanes": {}}),
        Err(_) => return None,
    };
    let lanes = v.get_mut("lanes")?.as_object_mut()?;
    let mut changed = false;
    for (name, row) in rows {
        let old = lanes.get(name).cloned().unwrap_or_else(|| json!({"intent": "running", "since": now, "by": "base", "generation": 0}));
        let mut rec = row.as_object().cloned().unwrap_or_default();
        rec.extend(INTENT_KEYS.iter().filter_map(|k| Some((k.to_string(), old.get(*k)?.clone()))));
        if lanes.get(name) != Some(&Value::Object(rec.clone())) {
            lanes.insert(name.clone(), Value::Object(rec));
            changed = true;
        }
    }
    let out = lanes.clone();
    if changed && lock.is_some() {
        let _ = cys::atomic_write_json(path, &v).map_err(|e| eprintln!("[cysd] lane-intent.json not written: {e}"));
    }
    Some(out)
}

/// A lane socket (M1). The read runs in its own thread so that a pipe that never answers cannot hold the watcher (5 s).
pub(crate) fn ask(sock: &Path, method: &str) -> Reply {
    use std::io::{BufRead, BufReader, Write};
    #[cfg(unix)]
    let s = std::os::unix::net::UnixStream::connect(sock);
    #[cfg(windows)]
    let s = std::fs::OpenOptions::new().read(true).write(true).open(sock); // all instances busy (231) = Silent: alive
    let s = match s {
        Ok(s) => s,
        Err(e) => return connect_reply(e.kind()),
    };
    #[cfg(unix)]
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let (tx, rx) = std::sync::mpsc::channel();
    let req = json!({"id": 1, "method": method, "params": {}}).to_string();
    std::thread::spawn(move || {
        let mut line = String::new();
        let ok = writeln!(&s, "{req}").is_ok() && BufReader::new(&s).read_line(&mut line).is_ok();
        let _ = tx.send(ok.then_some(line));
    });
    let line = rx.recv_timeout(std::time::Duration::from_secs(5)).ok().flatten();
    let v = line.and_then(|l| serde_json::from_str::<Value>(&l).ok()).filter(|v| v["ok"] == true);
    v.map_or(Reply::Silent, |mut v| Reply::Answer(v["result"].take()))
}

/// macOS: the lane's label names a running pid.
#[cfg(target_os = "macos")]
fn service_running(lane: &str) -> bool {
    let target = format!("gui/{}/{}", unsafe { libc::getuid() }, cys::launchd::lane_label(lane));
    let reply = cys::launchd::label_reply(cys::launchd::launchctl(&["print", target.as_str()], 10));
    matches!(reply, cys::launchd::LabelReply::Loaded { pid: Some(_) })
}
#[cfg(not(target_os = "macos"))]
fn service_running(_lane: &str) -> bool {
    false
}

/// `bash <pack>/bin/cys-dept launch <lane>` as the app's button: the bundled runtime's PATH and HOME, no console window (F14),
/// without seat identity or the base's login folder (R5). F8: CYS_LANE_AUTO tells cys-dept that it is automatic, for which
/// generation, and where the tombstones are; cys-dept asks the owner's files once more before it acts.
fn launch(dept: &Path, lane: &str, generation: u64) -> Result<std::process::Child, String> {
    launch_command(dept, lane, generation).spawn().map_err(|e| format!("lane {lane} could not be started: cys-dept launch: {e}"))
}

pub(crate) fn launch_command(dept: &Path, lane: &str, generation: u64) -> std::process::Command {
    use cys::SpawnPolicy as _;
    let mut cmd = std::process::Command::new("bash");
    let exe = std::env::current_exe().unwrap_or_default();
    cmd.envs(cys::spawn_env_pairs_from_process(exe.parent().unwrap_or(Path::new("."))));
    cmd.env("HOME", cys::home_dir()); // the watcher's own: both read the same lane-intent.json
    cys::scrub_seat_identity(&mut cmd).env_remove("CYS_ACCOUNT_DIR").arg(dept).args(["launch", lane]);
    let tombs = crate::governance::dept_tombstones_path(&cys::socket_path());
    cmd.env("CYS_LANE_AUTO", format!("{generation} {}", tombs.display()));
    cmd.spawn_policy(cys::ChildLifetime::Attached).stdin(std::process::Stdio::null());
    cmd
}

/// The watcher under `home` for `secs` s (0 = for ever): a look per 30 s, per 10 s while a start runs (M6), scaled by
/// CYS_A5_WATCH_SCALE (debug only); each look rebuilds lane_notes (Q2 b); `notify` = the owner's one notice (Q2 a).
pub(crate) fn run_watch_for(home: &Path, secs: u64, notify: &dyn Fn(&str)) {
    let scale = std::env::var("CYS_A5_WATCH_SCALE").ok().and_then(|v| v.parse::<f64>().ok());
    let scale = scale.filter(|s| cfg!(debug_assertions) && *s > 0.0 && *s <= 1.0).unwrap_or(1.0);
    let pause = |s: f64| std::thread::sleep(std::time::Duration::from_secs_f64(s * scale));
    let (t0, e0) = (std::time::Instant::now(), crate::state::now_epoch() as u64);
    let (budget_file, intents) = (home.join(".local/state/cys/lane-budget.json"), home.join(".cys/lane-intent.json"));
    let (reg, dept) = (cys::lane::registry_path(), cys::pack::pack_dir().join("bin/cys-dept"));
    let mut w = Watcher::new(read_budget(&budget_file), 0, 180);
    let (r2, i2) = (reg.clone(), intents.clone());
    w.wanted = Box::new(move |lane: &str, g: u64| still_wanted(&r2, &i2, lane, g));
    let (mut saved, mut roster, mut told, mut kids, mut blind) = (w.budget.clone(), RosterWatch::default(), HashSet::<String>::new(), Vec::new(), None);
    let mut unstarted: BTreeMap<String, String> = BTreeMap::new(); // F14: the last launch of a lane that could not be started
    // P5: the base's first act here, on this thread: a delete that was cut off is finished, the service of that lane goes
    // (F-4: his word is read again right before each one)
    #[cfg(target_os = "macos")]
    for (lane, _) in read_json(&intents).unwrap_or_default()["lanes"].as_object().into_iter().flatten() {
        if read_json(&intents).unwrap_or_default()["lanes"][lane]["intent"] != "deleted" {
            continue;
        }
        let done = cys::launchd::remove_lane_service(lane).map(|gone| gone.then(|| "its owner deleted it, its service is removed".to_string()));
        done.unwrap_or_else(Some).into_iter().for_each(|t| eprintln!("[cysd] lane {lane}: {t}"));
    }
    while secs == 0 || t0.elapsed().as_secs() < secs {
        let now = e0 + (t0.elapsed().as_secs_f64() / scale) as u64;
        let files = look_files(&reg, &intents, now);
        blind_line(&mut blind, files.as_ref().err().copied()).into_iter().for_each(|t| eprintln!("[cysd] {t}"));
        let mut notes: BTreeMap<String, String> = BTreeMap::new();
        blind.into_iter().for_each(|b| drop(notes.insert("base".to_string(), format!("lanes are not started while {b}")))); // M4
        let mut said = HashSet::new(); // the texts of this look: each is logged once while it lasts, two of one lane joined
        if let Ok((rows, copy)) = files {
            let mut say = |lane: &str, t: String| {
                if !told.contains(&t) {
                    eprintln!("[cysd] {t}");
                }
                let n = notes.entry(lane.to_string()).or_default();
                *n = if n.is_empty() { t.clone() } else { format!("{n}; {t}") };
                said.insert(t);
            };
            let tombs = crate::governance::load_dept_tombstones_from_disk(&cys::socket_path());
            // the bound of `cys-dept launch` itself, B(N), plus 30 s
            w.ready_secs = cys::lane::ready_budget_secs(Some(rows.len()), std::env::var("CYS_DEPT_READY_SECS").ok().as_deref()) + 30;
            let names: Vec<String> = rows.keys().cloned().collect();
            let sock = |n: &str| Path::new(rows[n]["socket"].as_str().unwrap_or_default()).to_path_buf();
            let replies = ask_twice(&names, &mut |n: &str| ask(&sock(n), "org.status"), &mut || pause(2.0));
            let lanes: Vec<LaneNow> = rows.iter().map(|(name, row)| {
                let (rec, reply) = (copy.get(name).unwrap_or(&Value::Null), &replies[name]);
                let status = match reply { Reply::Answer(v) => v.clone(), _ => Value::Null };
                let (started, seats) = (status["daemon"]["started_at"].as_f64().unwrap_or(f64::MAX), status["surfaces"].as_array());
                if *reply != Reply::Gone && (roster.observe(name, seats.is_some(), now).is_some() || roster.said.contains(name)) {
                    say(name, roster_unknown(name));
                }
                let mut intent = match rec["intent"].as_str() {
                    Some("stopped") => Intent::Stopped,
                    Some("deleted") => Intent::Deleted,
                    _ => Intent::Running,
                };
                if tombs.contains(name) {
                    // ruling 5 B1: a tombstone with its row is the same visible hold; nothing is started
                    let f = LaneFacts { name, copy_row: row, in_registry: true, socket_answers: *reply != Reply::Gone, tombstone: true,
                        old_removal_record: false, generation: 0, owner_delete_generation: None };
                    if let LaneVerdict::Hold { notice: Some(t) } = lane_put_back_decision(&f, &mut HashSet::new()) {
                        say(name, t);
                    }
                    intent = Intent::Stopped;
                }
                LaneNow { name: name.clone(), intent, generation: rec["generation"].as_u64().unwrap_or(0), in_registry: true,
                    answers: *reply != Reply::Gone, service_running: *reply == Reply::Gone && service_running(name),
                    seat_answers: seats.is_some_and(|a| a.iter().any(|s| s["awakened_at"].as_f64().is_some_and(|t| t >= started))) }
            }).collect();
            let gone = |p: &Path| ask(p, "system.ping") == Reply::Gone && { pause(2.0); ask(p, "system.ping") == Reply::Gone };
            let up = |n: &str| copy.get(n).and_then(|r| r["socket"].as_str()).is_some_and(|s| !gone(Path::new(s)));
            for t in put_back_pass(&reg, &intents, &up, &mut HashSet::new()).unwrap_or_default() {
                let lane = t.split(' ').nth(1).unwrap_or_default().to_string(); // "department <lane> ...", a key of depts.json
                say(&lane, t);
            }
            let was = w.given_up();
            // its alerts are said below
            let _ = w.tick(now, &lanes, &mut |lane: &str| {
                let generation = lanes.iter().find(|l| l.name == lane).map_or(0, |l| l.generation);
                unstarted.remove(lane);
                match launch(&dept, lane, generation) {
                    Ok(kid) => kids.push(kid),
                    Err(e) => drop(unstarted.insert(lane.to_string(), e)),
                }
            });
            unstarted.retain(|n, _| lanes.iter().any(|l| l.name == *n && !l.answers));
            unstarted.iter().for_each(|(n, t)| say(n, t.clone()));
            for l in w.given_up().into_iter().filter(|l| rows.contains_key(l)) {
                if !was.contains(&l) {
                    notify(&format!("Department {l} stopped three times in 30 minutes and was not started again. Start it in the app."));
                }
                say(&l, crashed(&l));
            }
            if w.budget != saved && write_budget(&budget_file, &w.budget).is_ok() {
                saved = w.budget.clone();
            }
        }
        told = said;
        set_lane_notes(notes);
        kids.retain_mut(|c: &mut std::process::Child| !matches!(c.try_wait(), Ok(Some(_))));
        pause(if w.current.is_some() { 10.0 } else { 30.0 });
    }
}
