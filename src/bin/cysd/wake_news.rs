//! 0156-WAKES (row 55): a seat is woken only by news.
//!
//! The event is written on the bus as always; the publishers know nothing of this file. Only the delivery to a seat asks one
//! question, for the alerts named in [`WakeRules::fact`] and for no other: is this news for this seat? The question stands
//! before the waiting list of `alert_route`, so an alert that is held back uses up no repeat pause and no place of the hour,
//! and never stands in front of another alert. Whatever cannot be judged (rule off, a number missing) is delivered as before.
//!
//! What a seat was told is remembered when the alert is handed to its queue, not when the event comes: an alert lost before
//! that is news again. So is one whose notice ran out in the queue or was dropped from it ([`lost`]). It is saved in the same
//! write as the waiting list (`told` in `alert-route-pending.json`; what a waiting alert says is `fact` in its row there).
use crate::alert_route::{AlertItem, AlertKey, Now};
use crate::state::Daemon;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

/// What was told and not seen again for two days is forgotten (a day's count needs one day, a waiting item is seen every few minutes).
const KEEP_SECS: f64 = 172_800.0;
/// At most this many remembered facts; past it the one not seen for the longest time goes (forgotten = it wakes again).
const TOLD_MAX: usize = 512;
/// So many lost queue entries are kept in mind, the last ones: far more than can be dropped while one alert is handed over.
const GONE_MAX: usize = 512;

/// The settings, from the pack's `alerts-config.json`, read at each event they are about. No key, 0, false or no number = off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WakeRules {
    /// `load_wake_min`: a high-load alert wakes only from this one-minute load on.
    pub load_min: Option<f64>,
    /// `duplicate_wake_on_growth`: duplicate processes wake only with a count above the seat's highest told count of the day.
    pub dup_growth: bool,
    /// `starved_wake_again_secs`: a waiting queue item wakes once, again for a reason never told or once its wait passes this.
    pub starved_again: Option<f64>,
}

/// What one alert says, as far as the question needs it.
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    Procs { key: String, count: f64 },
    Item { id: String, waited: f64, reason: String },
}

impl Fact {
    fn key(&self) -> &str {
        match self {
            Fact::Procs { key, .. } => key,
            Fact::Item { id, .. } => id,
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Fact::Procs { key, count } => json!({"key": key, "count": count}),
            Fact::Item { id, waited, reason } => json!({"key": id, "waited": waited, "reason": reason}),
        }
    }

    /// `None` = no fact in the row, or one that cannot be read: the line goes out and nothing is remembered of it.
    pub fn from_json(v: &Value) -> Option<Fact> {
        let key = v["key"].as_str()?.to_string();
        match v["count"].as_f64() {
            Some(count) => Some(Fact::Procs { key, count }),
            None => Some(Fact::Item { id: key, waited: v["waited"].as_f64()?, reason: v["reason"].as_str()?.to_string() }),
        }
    }
}

/// What the seat was told of one fact.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// The highest count or the longest wait told.
    pub high: f64,
    pub reasons: Vec<String>,
    /// The queue entries that carried it: the one with the highest count and those told after it; of a waiting item every one (one
    /// for each reason, one for the limit). One of them lost = the whole fact is news again, so at worst the seat hears a part of it twice.
    pub entries: Vec<String>,
    /// When it was told or seen again last (epoch).
    pub seen: f64,
}

#[derive(Debug, Default)]
pub struct News {
    pub told: BTreeMap<String, Told>,
    /// What the waiting copy of an alert says; it becomes `told` when that copy is handed over. Saved in the row of that copy.
    pub waiting: HashMap<AlertKey, Fact>,
    /// Queue entries that ended without delivery. An alert can be dropped before it is remembered as told; then it was not told.
    gone: VecDeque<String>,
    /// The settings file of a test; without one every rule is off there.
    #[cfg(test)]
    pub file: Option<std::path::PathBuf>,
}

impl WakeRules {
    pub fn load(file: &std::path::Path) -> Self {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|v| Self::from_value(&v))
            .unwrap_or_default()
    }

    pub fn from_value(v: &Value) -> Self {
        let above_zero = |k: &str| v.get(k).and_then(Value::as_f64).filter(|n| *n > 0.0);
        WakeRules {
            load_min: above_zero("load_wake_min"),
            dup_growth: v.get("duplicate_wake_on_growth").and_then(Value::as_bool).unwrap_or(false),
            starved_again: above_zero("starved_wake_again_secs"),
        }
    }

    /// `None` = no rule for this alert, or a number is missing: it is delivered as before.
    pub fn fact(&self, name: &str, payload: &Value, seat: &str, epoch: f64) -> Option<Fact> {
        let text = |k: &str| payload.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
        match name {
            "watchdog.duplicate_procs" if self.dup_growth => {
                Some(Fact::Procs { key: format!("procs {} {seat}", day(epoch)?), count: payload.get("count")?.as_f64()? })
            }
            "queue.starved" if self.starved_again.is_some() => Some(Fact::Item {
                id: text("head_entry_id")?.to_string(),
                waited: payload.get("waited_secs")?.as_f64()?,
                reason: text("blocked_by")?.split('(').next().unwrap_or_default().trim().to_string(),
            }),
            _ => None,
        }
    }
}

/// The day on this machine's clock.
fn day(epoch: f64) -> Option<String> {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(epoch as i64, 0).single().map(|t| t.format("%Y-%m-%d").to_string())
}

impl News {
    /// `waiting` = what the copy says that still waits for its delivery. A lower count never writes over a higher one there.
    pub fn is_news(&self, rules: &WakeRules, fact: &Fact, waiting: Option<&Fact>) -> bool {
        let told = self.told.get(fact.key());
        match fact {
            Fact::Procs { key, count } => {
                told.is_none_or(|t| *count > t.high)
                    && !matches!(waiting, Some(Fact::Procs { key: k, count: c }) if k == key && c > count)
            }
            Fact::Item { waited, reason, .. } => told.is_none_or(|t| {
                !t.reasons.contains(reason) || rules.starved_again.is_some_and(|again| *waited >= again && t.high < again)
            }),
        }
    }

    /// The alert was handed to the seat's queue as `entry`.
    pub fn tell(&mut self, fact: Fact, entry: &str, epoch: f64) {
        if self.gone.iter().any(|id| id == entry) {
            return;
        }
        let t = self.told.entry(fact.key().to_string()).or_default();
        let (high, reason) = match fact {
            Fact::Procs { count, .. } => {
                // Two lines of one role can go out after a restart, the lower one last: the highest keeps its entry.
                if count > t.high {
                    t.entries.clear();
                }
                (count, None)
            }
            Fact::Item { waited, reason, .. } => (waited, Some(reason)),
        };
        t.high = t.high.max(high);
        if let Some(r) = reason.filter(|r| !t.reasons.contains(r)) {
            t.reasons.push(r);
        }
        t.entries.push(entry.to_string());
        t.seen = epoch;
        self.prune(epoch);
    }

    fn prune(&mut self, epoch: f64) {
        self.told.retain(|_, t| epoch - t.seen <= KEEP_SECS);
        while self.told.len() > TOLD_MAX {
            let Some(k) = self.told.iter().min_by(|a, b| a.1.seen.total_cmp(&b.1.seen)).map(|(k, _)| k.clone()) else { return };
            self.told.remove(&k);
        }
    }

    pub fn to_json(&self) -> Value {
        self.told
            .iter()
            .map(|(k, t)| json!({"key": k, "high": t.high, "reasons": t.reasons, "entries": t.entries, "seen": t.seen}))
            .collect()
    }

    /// A row that cannot be read is left out: that fact is news again.
    pub fn restore(&mut self, rows: &Value, epoch: f64) {
        for r in rows.as_array().into_iter().flatten() {
            let (Some(key), Some(high), Some(seen)) = (r["key"].as_str(), r["high"].as_f64(), r["seen"].as_f64()) else { continue };
            let texts = |k: &str| -> Vec<String> { r[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
            self.told.insert(key.to_string(), Told { high, reasons: texts("reasons"), entries: texts("entries"), seen });
        }
        self.prune(epoch);
    }
}

/// These queue entries ended without delivery (called where every such end is recorded): what they told is news again.
pub fn lost(daemon: &Daemon, entries: &[crate::state::QueueEntry]) {
    let mut st = daemon.alert_route.lock().unwrap_or_else(|e| e.into_inner());
    st.news.gone.extend(entries.iter().map(|e| e.id.clone()));
    let over = st.news.gone.len().saturating_sub(GONE_MAX);
    st.news.gone.drain(..over);
    let before = st.news.told.len();
    st.news.told.retain(|_, t| !t.entries.iter().any(|id| entries.iter().any(|e| e.id == *id)));
    if st.news.told.len() != before {
        st.pending_gen += 1;
    }
}

/// One of the queue entries ran out before the seat read it (it lies in an expired list). A list in use just now = not known = no.
fn ran_out(daemon: &Arc<Daemon>, entries: &[String]) -> bool {
    let told_by = |id: &str| entries.iter().any(|e| e == id);
    let restored = daemon.restored_expired.lock().unwrap_or_else(|e| e.into_inner());
    if restored.iter().any(|r| r["id"].as_str().is_some_and(told_by)) {
        return true;
    }
    drop(restored);
    let surfaces = daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner());
    let found = surfaces.values().any(|s| s.expired_queue.try_lock().is_ok_and(|x| x.iter().any(|e| told_by(&e.id))));
    found
}

/// The one question. `None` = not news: nothing goes to a seat (the event itself is written already).
pub fn only_news(daemon: &Arc<Daemon>, event: &Value, mut item: AlertItem, now: Now) -> Option<AlertItem> {
    if !matches!(item.key.name.as_str(), "watchdog.load_high" | "watchdog.duplicate_procs" | "queue.starved") {
        return Some(item);
    }
    #[cfg(test)]
    let file = daemon.alert_route.lock().unwrap_or_else(|e| e.into_inner()).news.file.clone().unwrap_or_default();
    #[cfg(not(test))]
    let file = cys::pack::pack_dir().join("alerts-config.json");
    let rules = WakeRules::load(&file);
    if item.key.name == "watchdog.load_high" {
        // Nothing to remember: the number alone decides.
        let held = matches!((rules.load_min, event["payload"]["load_1m"].as_f64()), (Some(min), Some(load)) if load < min);
        return (!held).then_some(item);
    }
    // A seat gets a new number when the daemon starts again, its role stays: the day's count is kept by role.
    let role = item.key.surface.and_then(|s| daemon.get_surface(s)).and_then(|s| s.role.lock().unwrap_or_else(|e| e.into_inner()).clone());
    let seat = role.unwrap_or_else(|| format!("surface:{}", item.key.surface.map_or("-".to_string(), |s| s.to_string())));
    let lock = || daemon.alert_route.lock().unwrap_or_else(|e| e.into_inner());
    let Some(fact) = rules.fact(&item.key.name, event.get("payload").unwrap_or(&Value::Null), &seat, now.epoch) else {
        // This line takes the place of the one that waits, and it names no number: nothing may be remembered of it.
        lock().news.waiting.remove(&item.key);
        return Some(item);
    };
    let entries = lock().news.told.get(fact.key()).map(|t| t.entries.clone());
    let unread = entries.is_some_and(|e| ran_out(daemon, &e));
    let mut st = lock();
    if unread {
        st.news.told.remove(fact.key());
    }
    let waits = st.pending.get(&item.key).is_some_and(|p| p.admitted_as.is_none());
    if !st.news.is_news(&rules, &fact, st.news.waiting.get(&item.key).filter(|_| waits)) {
        if let Some(t) = st.news.told.get_mut(fact.key()) {
            t.seen = now.epoch;
            st.pending_gen += 1;
        }
        return None;
    }
    if let Fact::Item { id, .. } = &fact {
        if id.len() <= 32 && item.summary.len() + id.len() < 190 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') {
            item.summary.push_str(&format!(" item={id}"));
        }
    }
    st.news.waiting.insert(item.key.clone(), fact);
    Some(item)
}

#[cfg(test)]
mod rules {
    use super::*;

    #[test]
    fn wakes_no_key_zero_or_no_number_is_off_and_the_shipped_file_is_off() {
        for v in [
            json!({}),
            json!({"load_wake_min": 0, "duplicate_wake_on_growth": false, "starved_wake_again_secs": 0}),
            json!({"load_wake_min": "abc", "duplicate_wake_on_growth": "yes", "starved_wake_again_secs": "abc"}),
            json!({"load_wake_min": -1, "duplicate_wake_on_growth": 1, "starved_wake_again_secs": -5}),
            json!([]),
            serde_json::from_str(include_str!("../../../cysjavis-pack/alerts-config.json")).unwrap(),
        ] {
            assert_eq!(WakeRules::from_value(&v), WakeRules::default(), "{v}");
        }
        let on = WakeRules::from_value(&json!({"load_wake_min": 300, "duplicate_wake_on_growth": true, "starved_wake_again_secs": 10800}));
        assert_eq!(on, WakeRules { load_min: Some(300.0), dup_growth: true, starved_again: Some(10800.0) });
    }

    #[test]
    fn wakes_the_file_is_read_again_and_a_broken_one_is_off() {
        let f = std::env::temp_dir().join(format!("cys-wakes-rules-{}.json", std::process::id()));
        assert_eq!(WakeRules::load(&f), WakeRules::default(), "no file");
        std::fs::write(&f, r#"{"duplicate_wake_on_growth": true}"#).unwrap();
        assert!(WakeRules::load(&f).dup_growth);
        std::fs::write(&f, "{").unwrap();
        assert_eq!(WakeRules::load(&f), WakeRules::default(), "a broken file");
        std::fs::remove_file(&f).unwrap();
    }

    #[test]
    fn wakes_the_memory_is_bounded_and_forgets_what_is_not_seen() {
        let mut n = News::default();
        let item = |i: usize| Fact::Item { id: format!("q.{i}"), waited: 700.0, reason: "busy".into() };
        for i in 0..TOLD_MAX + 10 {
            n.tell(item(i), "e", 1000.0 + i as f64);
        }
        assert_eq!(n.told.len(), TOLD_MAX);
        assert!(!n.told.contains_key("q.0") && n.told.contains_key("q.521"), "the one not seen for the longest time goes");
        n.tell(item(9999), "e", 1000.0 + 600.0 + KEEP_SECS);
        assert_eq!(n.told.len(), 1);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::alert_route::{handle_event, load_pending, persist_pending, reevaluate, BOOT_GRACE_SECS};

    const DUP: &str = "watchdog.duplicate_procs";
    const STARVED: &str = "queue.starved";
    /// 2026-12-20 at noon on this machine's clock: hours away from the change of the day.
    fn noon() -> f64 {
        use chrono::TimeZone;
        chrono::Local.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap().timestamp() as f64
    }
    /// `s` seconds after the grace of the start.
    fn t(s: f64) -> Now {
        Now { mono: BOOT_GRACE_SECS + 100.0 + s, epoch: noon() + s }
    }
    /// A folder of its own at every call: a daemon in a used folder takes over what was saved there.
    fn dir(tag: &str) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("cys-wakes-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    const ON: &str = r#"{"load_wake_min": 300, "duplicate_wake_on_growth": true, "starved_wake_again_secs": 10800}"#;
    /// A daemon with its settings in a real file, read the way the product reads it.
    fn daemon(at: &std::path::Path, settings: &str) -> Arc<Daemon> {
        let file = at.join("alerts-config.json");
        std::fs::write(&file, settings).unwrap();
        let d = Daemon::new(at.join("cysd.sock"));
        d.alert_route.lock().unwrap().news.file = Some(file);
        d
    }
    fn seat(d: &Arc<Daemon>, role: &str) -> u64 {
        let s = d.create_surface(None, Some("sleep 30".into()), None, Some(role.into()), 24, 80).expect("create surface");
        d.roles.lock().unwrap().insert(role.into(), s.id);
        d.surfaces.lock().unwrap().insert(s.id, s.clone());
        *s.agent_meta.lock().unwrap() = Some(("claude".into(), "/usr/local/bin/claude".into()));
        s.id
    }
    fn ev(name: &str, sid: Option<u64>, payload: Value) -> Value {
        json!({"type": "event", "seq": 1, "name": name, "category": "test", "surface_id": sid, "payload": payload})
    }
    fn dup(d: &Arc<Daemon>, sid: u64, count: u64, now: Now) {
        handle_event(d, &ev(DUP, Some(sid), json!({"count": count, "auto_kill": false, "scope": "cmdline", "key": "k", "surface_id": sid})), now);
    }
    fn load(d: &Arc<Daemon>, one: f64, now: Now) {
        handle_event(d, &ev("watchdog.load_high", None, json!({"load_1m": one, "load_5m": one, "threshold": 32.0})), now);
    }
    fn starved(d: &Arc<Daemon>, sid: u64, id: &str, waited: u64, why: &str, now: Now) {
        handle_event(d, &ev(STARVED, Some(sid), json!({"head_entry_id": id, "waited_secs": waited, "depth": 3, "blocked_by": why})), now);
    }
    fn texts(d: &Arc<Daemon>, sid: u64) -> Vec<String> {
        d.get_surface(sid).unwrap().pending_queue.lock().unwrap().iter().map(|e| e.text.clone()).collect()
    }

    #[test]
    fn wakes_without_a_setting_everything_is_as_before() {
        let at = dir("off");
        let d = daemon(&at, "{}");
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        for i in 0..3 {
            dup(&d, w, 6, t(i as f64 * 400.0));
            starved(&d, w, "q1.1", 700 + i * 400, "busy(출력 중)", t(i as f64 * 400.0));
            load(&d, 36.8, t(i as f64 * 400.0));
        }
        let got = texts(&d, cso);
        assert_eq!(got.len(), 9, "every repeat past the pause wakes: {got:?}");
        assert_eq!(got[1], format!("[alert] queue.starved surface:{w} depth=3 head_wait=700s blocked_by=busy(출력 중)"), "the line is the same to the byte");
        persist_pending(&d, t(2000.0), true);
        let raw = std::fs::read_to_string(crate::state::state_dir(&d.socket_path).join(crate::alert_route::PENDING_FILE)).unwrap();
        assert!(!raw.contains("\"told\""), "nothing new is saved: {raw}");
    }

    /// The cases T1 to T4 and T10 of dept-13, and a payload without the number.
    #[test]
    fn wakes_w1_a_high_load_wakes_only_from_the_limit_on() {
        for (one, wakes) in [(36.8, 0), (197.7, 0), (299.99, 0), (300.0, 1), (326.0, 1), (520.8, 1)] {
            let d = daemon(&dir("w1"), ON);
            let cso = seat(&d, "cso");
            load(&d, one, t(0.0));
            reevaluate(&d, t(400.0));
            assert_eq!(texts(&d, cso).len(), wakes, "load {one}: {:?}", texts(&d, cso));
        }
        let d = daemon(&dir("w1"), ON);
        let cso = seat(&d, "cso");
        handle_event(&d, &ev("watchdog.load_high", None, json!({"threshold": 32.0})), t(0.0));
        assert_eq!(texts(&d, cso).len(), 1, "no number: as before");
    }

    /// T5, T6, T7: the setting comes from the file at each event, not from the environment and not from the start.
    #[test]
    fn wakes_w1_the_limit_is_read_from_the_file_while_running_and_after_a_restart() {
        let at = dir("w1file");
        let d = daemon(&at, "{}");
        let cso = seat(&d, "cso");
        let file = at.join("alerts-config.json");
        let mut n = 0;
        for (i, (settings, wakes)) in [
            ("{}", true),
            (r#"{"load_wake_min": 0}"#, true),
            (r#"{"load_wake_min": "abc"}"#, true),
            (r#"{"load_wake_min": 300}"#, false),
            (r#"{"load_wake_min": 100}"#, true),
        ]
        .into_iter()
        .enumerate()
        {
            std::fs::write(&file, settings).unwrap();
            load(&d, 197.7, t(i as f64 * 400.0));
            n += usize::from(wakes);
            assert_eq!(texts(&d, cso).len(), n, "{settings}: {:?}", texts(&d, cso));
        }
        drop(d);
        let d = daemon(&at, r#"{"load_wake_min": 300}"#);
        load_pending(&d, t(3000.0));
        let cso = seat(&d, "cso");
        let before = texts(&d, cso).len();
        load(&d, 197.7, t(3400.0));
        assert_eq!(texts(&d, cso).len(), before, "a new daemon reads the same file: {:?}", texts(&d, cso));
    }

    /// T8 and T9, and the condition of the ticket: what is held back stands in nobody's way.
    #[test]
    fn wakes_w1_a_load_held_back_holds_back_nothing_else() {
        let d = daemon(&dir("w1others"), ON);
        let w = seat(&d, "worker");
        // Nobody is there to be woken: what is to be delivered waits together.
        load(&d, 197.7, t(0.0));
        handle_event(&d, &ev("surface.exited", Some(w), json!({"role": "worker", "agent": "claude", "count": 1})), t(1.0));
        let cso = seat(&d, "cso");
        reevaluate(&d, t(100.0));
        let got = texts(&d, cso);
        assert!(got.len() == 1 && got[0].contains("surface.exited"), "the exit alone, in the same delivery: {got:?}");
        load(&d, 197.7, t(200.0));
        load(&d, 326.0, t(230.0));
        let got = texts(&d, cso);
        assert!(got.len() == 2 && got[1].contains("load_1m=326"), "a real rise wakes at once: {got:?}");
        assert!(!got[1].contains("반복"), "{got:?}");
        load(&d, 197.7, t(900.0));
        assert_eq!(texts(&d, cso).len(), 2, "and below the limit it is quiet again");
    }

    /// dept-13, seat 86: 5 -> 6 must wake; 6 again must not.
    #[test]
    fn wakes_w2_duplicate_procs_wake_only_when_they_grow() {
        let d = daemon(&dir("w2"), ON);
        let (cso, w, other) = (seat(&d, "cso"), seat(&d, "worker"), seat(&d, "worker-2"));
        dup(&d, w, 5, t(0.0));
        dup(&d, w, 6, t(400.0));
        dup(&d, w, 6, t(800.0));
        dup(&d, w, 5, t(1200.0));
        reevaluate(&d, t(1600.0));
        let got = texts(&d, cso);
        assert_eq!(got.len(), 2, "5, then 6, and no more: {got:?}");
        assert!(got[1].contains("count=6"), "{got:?}");
        dup(&d, other, 3, t(1700.0));
        assert_eq!(texts(&d, cso).len(), 3, "another seat has its own count");
        // The day turns 12 hours after noon.
        dup(&d, w, 6, t(13.0 * 3600.0));
        assert_eq!(texts(&d, cso).len(), 4, "a new day begins its own count");
    }

    #[test]
    fn wakes_w2_a_lower_count_does_not_write_over_a_higher_one_that_waits() {
        let d = daemon(&dir("w2wait"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        dup(&d, w, 4, t(0.0));
        dup(&d, w, 6, t(60.0));
        dup(&d, w, 5, t(120.0));
        assert_eq!(texts(&d, cso).len(), 1, "fixture: the repeat pause holds the second one");
        reevaluate(&d, t(400.0));
        let got = texts(&d, cso);
        assert!(got.len() == 2 && got[1].contains("count=6"), "the seat hears the highest: {got:?}");
    }

    /// The daemon starts again: the seat has another number and the same role.
    #[test]
    fn wakes_w2_the_highest_count_survives_a_restart_of_the_daemon() {
        let at = dir("w2restart");
        {
            let d = daemon(&at, ON);
            let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
            dup(&d, w, 6, t(0.0));
            assert_eq!(texts(&d, cso).len(), 1, "fixture");
        }
        let d = daemon(&at, ON);
        load_pending(&d, t(500.0));
        let (cso, _, w) = (seat(&d, "cso"), seat(&d, "reviewer"), seat(&d, "worker"));
        let before = texts(&d, cso).len();
        dup(&d, w, 6, t(1000.0));
        assert_eq!(texts(&d, cso).len(), before, "6 was told before the restart");
        dup(&d, w, 7, t(1400.0));
        assert_eq!(texts(&d, cso).len(), before + 1, "7 was not");
    }

    /// dept-13, seat 83 (the same item, the same reason, the next repeat) and seat 81 (a worker really stalled for 11,501 s).
    #[test]
    fn wakes_w3_a_waiting_item_wakes_once_then_for_a_new_reason_or_past_the_limit() {
        let d = daemon(&dir("w3"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        starved(&d, w, "q1.1", 604, "busy(출력 중)", t(0.0));
        starved(&d, w, "q1.1", 1204, "busy(출력 중)", t(600.0));
        starved(&d, w, "q1.1", 1804, "busy(출력 중)", t(1200.0));
        let got = texts(&d, cso);
        assert_eq!(got.len(), 1, "one item, one reason, one wake: {got:?}");
        assert!(got[0].ends_with(" item=q1.1"), "the line names the item: {got:?}");
        starved(&d, w, "q1.1", 2404, "input_pending(입력줄에 미제출 입력)", t(1800.0));
        assert_eq!(texts(&d, cso).len(), 2, "a reason never told");
        starved(&d, w, "q1.1", 3004, "busy(출력 중)", t(2400.0));
        assert_eq!(texts(&d, cso).len(), 2, "a reason told before");
        starved(&d, w, "q1.1", 11_501, "busy(출력 중)", t(10_900.0));
        assert_eq!(texts(&d, cso).len(), 3, "the wait passed the limit");
        starved(&d, w, "q1.1", 12_101, "busy(출력 중)", t(11_500.0));
        assert_eq!(texts(&d, cso).len(), 3, "once");
        starved(&d, w, "q1.2", 610, "busy(출력 중)", t(12_100.0));
        assert_eq!(texts(&d, cso).len(), 4, "another item");
    }

    #[test]
    fn wakes_what_is_held_back_uses_up_no_pause_and_no_place_of_the_hour() {
        let d = daemon(&dir("pause"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        dup(&d, w, 6, t(0.0));
        for i in 0..30 {
            dup(&d, w, 6, t(400.0 + i as f64));
        }
        dup(&d, w, 7, t(431.0));
        let got = texts(&d, cso);
        assert!(got.len() == 2 && got[1].contains("count=7"), "the rise wakes at once: {got:?}");
        assert!(!got[1].contains("반복"), "what was held back is not counted as a repeat: {got:?}");
    }

    /// Every other alert passes, however often it comes, with all rules on.
    #[test]
    fn wakes_no_other_alert_is_ever_held_back() {
        let d = daemon(&dir("others"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        dup(&d, w, 6, t(0.0));
        let others = [
            ("surface.exited", json!({"role": "worker", "agent": "claude", "count": 1})),
            ("context.threshold", json!({"role": "worker", "context": 60, "threshold": 60})),
            ("health.alert", json!({"rule": "not_logged_in"})),
            ("queue.depth_high", json!({"depth": 9, "threshold": 5, "blocked_by": "busy", "head_entry_id": "q1.1", "waited_secs": 5})),
            ("writer.claim_escalated", json!({"producer": "p"})),
            ("watchdog.load_high", json!({"load_1m": 326.0, "load_5m": 30.0, "threshold": 32.0})),
            ("watchdog.proc_count_high", json!({"count": 99, "threshold": 50})),
            ("alert.node_liveness", json!({"kind": "node_liveness", "severity": "crit", "key": "node_liveness:worker"})),
        ];
        for (n, (name, payload)) in others.iter().enumerate() {
            for i in 0..2 {
                let now = t(4000.0 * (n + 1) as f64 + i as f64 * 400.0);
                let before = texts(&d, cso).len();
                dup(&d, w, 6, now);
                handle_event(&d, &ev(name, Some(w), payload.clone()), now);
                let got = texts(&d, cso);
                assert!(got.len() == before + 1 && got[before].contains(name), "{name}, time {i}: {got:?}");
            }
        }
    }

    #[test]
    fn wakes_an_event_without_its_number_is_delivered_as_before() {
        let d = daemon(&dir("nonumber"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        for i in 0..2 {
            handle_event(&d, &ev(DUP, Some(w), json!({"auto_kill": false})), t(i as f64 * 400.0));
            handle_event(&d, &ev(STARVED, Some(w), json!({"depth": 3, "waited_secs": 700, "blocked_by": "busy"})), t(i as f64 * 400.0));
        }
        assert_eq!(texts(&d, cso).len(), 4);
    }

    /// Told means handed over. What is lost before that, or runs out in the queue unread, is news again.
    #[test]
    fn wakes_what_the_seat_never_got_is_news_again() {
        let d = daemon(&dir("lost"), ON);
        let w = seat(&d, "worker");
        starved(&d, w, "q1.1", 604, "busy", t(0.0));
        d.alert_route.lock().unwrap().pending.clear();
        let cso = seat(&d, "cso");
        starved(&d, w, "q1.1", 904, "busy", t(300.0));
        assert_eq!(texts(&d, cso).len(), 1, "lost while no CSO was there");
        {
            let s = d.get_surface(cso).unwrap();
            let mut q = s.pending_queue.lock().unwrap();
            let mut x = s.expired_queue.lock().unwrap();
            x.extend(q.drain(..));
        }
        starved(&d, w, "q1.1", 1504, "busy", t(900.0));
        assert_eq!(texts(&d, cso).len(), 1, "the notice ran out unread");
        d.get_surface(cso).unwrap().pending_queue.lock().unwrap().clear();
        starved(&d, w, "q1.1", 2104, "busy", t(1500.0));
        assert_eq!(texts(&d, cso).len(), 0, "read: not news any more");
    }

    /// The notices of the seat that ran out unread go from its queue to the expired list (`n` from the front).
    fn run_out(d: &Arc<Daemon>, sid: u64, n: usize) {
        let s = d.get_surface(sid).unwrap();
        let mut q = s.pending_queue.lock().unwrap();
        let mut x = s.expired_queue.lock().unwrap();
        x.extend(q.drain(..n));
    }

    /// Review 2, find 1: the seat ends after its notice ran out; the expired list is emptied before the next event comes.
    #[test]
    fn wakes_a_notice_that_ran_out_and_was_dropped_is_news_again() {
        let d = daemon(&dir("dropped"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        starved(&d, w, "q1.1", 604, "busy", t(0.0));
        assert_eq!(texts(&d, cso).len(), 1, "fixture");
        run_out(&d, cso, 1);
        let s = d.get_surface(cso).unwrap();
        assert_eq!(crate::governance::discard_expired_queue(&d, &s, "expired"), 1, "fixture: what the end of a seat does");
        assert!(s.expired_queue.lock().unwrap().is_empty(), "fixture");
        starved(&d, w, "q1.1", 1204, "busy", t(600.0));
        assert_eq!(texts(&d, cso).len(), 1, "nobody ever read it");
        starved(&d, w, "q1.1", 1804, "busy", t(1200.0));
        assert_eq!(texts(&d, cso).len(), 1, "and now it stands in the queue, once");
    }

    /// Review 2, find 1, second half: a later notice for another reason does not hide that the first one ran out.
    #[test]
    fn wakes_the_first_of_two_notices_ran_out_and_its_reason_is_news_again() {
        let d = daemon(&dir("tworeasons"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        starved(&d, w, "q1.1", 604, "busy", t(0.0));
        starved(&d, w, "q1.1", 1204, "input_pending", t(600.0));
        assert_eq!(texts(&d, cso).len(), 2, "fixture");
        run_out(&d, cso, 1);
        starved(&d, w, "q1.1", 1804, "busy", t(1200.0));
        let got = texts(&d, cso);
        assert!(got.len() == 2 && got[1].contains("blocked_by=busy"), "the first reason was never read: {got:?}");
    }

    /// Review 2, find 2: 4 told, 6 waits, the daemon starts again, 5 comes in the grace of the start.
    #[test]
    fn wakes_w2_the_highest_count_that_waits_survives_a_restart() {
        let at = dir("w2waitrestart");
        let first = {
            let d = daemon(&at, ON);
            let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
            dup(&d, w, 4, t(0.0));
            dup(&d, w, 6, t(60.0));
            assert_eq!(texts(&d, cso).len(), 1, "fixture: 6 waits for the repeat pause");
            persist_pending(&d, t(61.0), true);
            w
        };
        let d = daemon(&at, ON);
        load_pending(&d, Now { mono: 5.0, epoch: noon() + 500.0 });
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        assert_eq!(first, w, "fixture: the same seat number, so the same line waits");
        let before = texts(&d, cso).len();
        dup(&d, w, 5, Now { mono: 10.0, epoch: noon() + 505.0 });
        assert_eq!(texts(&d, cso).len(), before, "fixture: nothing goes out in the grace of the start");
        reevaluate(&d, t(900.0));
        let got = texts(&d, cso);
        assert!(got.len() == before + 1 && got[before].contains("count=6"), "the seat hears the highest: {got:?}");
        dup(&d, w, 6, t(1300.0));
        assert_eq!(texts(&d, cso).len(), before + 1, "and it was told 6");
    }

    /// Review 2, find 2, second half: the line that waits lost its number, so the seat was never told the count.
    #[test]
    fn wakes_w2_a_line_without_its_number_tells_no_count() {
        let d = daemon(&dir("w2nonumber"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        dup(&d, w, 4, t(0.0));
        dup(&d, w, 6, t(60.0));
        handle_event(&d, &ev(DUP, Some(w), json!({"auto_kill": false, "scope": "cmdline", "key": "k"})), t(120.0));
        reevaluate(&d, t(400.0));
        let got = texts(&d, cso);
        assert!(got.len() == 2 && !got[1].contains("count=6"), "fixture: the line without a number went out: {got:?}");
        dup(&d, w, 6, t(800.0));
        let got = texts(&d, cso);
        assert!(got.len() == 3 && got[2].contains("count=6"), "6 was never said: {got:?}");
    }

    /// The same for a waiting item: the notice that waits over a restart is told when it goes out, and does not come twice.
    #[test]
    fn wakes_w3_a_notice_that_waits_over_a_restart_wakes_once() {
        let at = dir("w3waitrestart");
        {
            let d = daemon(&at, ON);
            let w = seat(&d, "worker");
            starved(&d, w, "q1.1", 604, "busy", t(0.0));
            persist_pending(&d, t(1.0), true);
        }
        let d = daemon(&at, ON);
        load_pending(&d, t(500.0));
        let (w, cso) = (seat(&d, "worker"), seat(&d, "cso"));
        reevaluate(&d, t(900.0));
        let got = texts(&d, cso);
        assert!(got.len() == 1 && got[0].contains("item=q1.1"), "fixture: {got:?}");
        starved(&d, w, "q1.1", 1904, "busy", t(1300.0));
        assert_eq!(texts(&d, cso).len(), 1, "the same item, the same reason");
    }

    /// Review 3, find 1: the notice is dropped from the queue before it is remembered as told (another thread, in between).
    #[test]
    fn wakes_a_notice_dropped_before_it_is_remembered_is_news_again() {
        let d = daemon(&dir("race"), ON);
        let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
        starved(&d, w, "q1.1", 604, "busy", t(0.0));
        let s = d.get_surface(cso).unwrap();
        let entry = s.pending_queue.lock().unwrap()[0].id.clone();
        // Back to the moment after the queue took it and before it is remembered; the drop comes first, then the memory.
        assert_eq!(std::mem::take(&mut d.alert_route.lock().unwrap().news.told).len(), 1, "fixture");
        run_out(&d, cso, 1);
        assert_eq!(crate::governance::discard_expired_queue(&d, &s, "expired"), 1, "fixture");
        let fact = Fact::Item { id: "q1.1".into(), waited: 604.0, reason: "busy".into() };
        d.alert_route.lock().unwrap().news.tell(fact, &entry, t(0.0).epoch);
        starved(&d, w, "q1.1", 1204, "busy", t(600.0));
        assert_eq!(texts(&d, cso).len(), 1, "nobody ever read it");
        starved(&d, w, "q1.1", 1804, "busy", t(1200.0));
        assert_eq!(texts(&d, cso).len(), 1, "and now it stands in the queue, once");
    }

    /// Review 3, find 2: after the restart the seat has another number, so 6 (from before) and 5 (new) both wait and both go out.
    #[test]
    fn wakes_w2_the_highest_of_two_lines_ran_out_and_is_news_again() {
        let at = dir("w2twolines");
        let first = {
            let d = daemon(&at, ON);
            let (cso, w) = (seat(&d, "cso"), seat(&d, "worker"));
            dup(&d, w, 4, t(0.0));
            dup(&d, w, 6, t(60.0));
            assert_eq!(texts(&d, cso).len(), 1, "fixture: 6 waits for the repeat pause");
            persist_pending(&d, t(61.0), true);
            w
        };
        let d = daemon(&at, ON);
        load_pending(&d, Now { mono: 5.0, epoch: noon() + 500.0 });
        let (cso, _, w) = (seat(&d, "cso"), seat(&d, "reviewer"), seat(&d, "worker"));
        assert_ne!(first, w, "fixture: another seat number, so two lines wait");
        dup(&d, w, 5, Now { mono: 10.0, epoch: noon() + 505.0 });
        reevaluate(&d, t(900.0));
        let got = texts(&d, cso);
        let at_count = |c: &str| got.iter().position(|x| x.contains(c));
        let six = at_count("count=6").expect("fixture: 6 went out");
        assert!(at_count("count=5").is_some_and(|five| six < five), "fixture: first 6, then 5: {got:?}");
        let s = d.get_surface(cso).unwrap();
        let unread = s.pending_queue.lock().unwrap().remove(six);
        s.expired_queue.lock().unwrap().extend(unread);
        dup(&d, w, 6, t(1300.0));
        let got = texts(&d, cso);
        assert!(got.last().is_some_and(|x| x.contains("count=6")), "the 6 was never read: {got:?}");
        dup(&d, w, 6, t(1700.0));
        assert_eq!(texts(&d, cso).len(), got.len(), "and it comes once");
    }
}
