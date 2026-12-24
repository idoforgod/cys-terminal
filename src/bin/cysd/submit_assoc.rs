//! S-a legacy submit association (DESIGN-S-FROZEN-R3 §4.5 orphan legacy body rule S3-5;
//! HEAD-R3-RULING S4-3; HEAD-RULINGS-W4-1 D3 as amended by HEAD-RULINGS-W4-2).
//!
//! An automatic body that arrives WITHOUT its own submit phase (the legacy two-step `cys send` then
//! `cys send-key Return`) is never typed on its own. It is held untyped here. A legacy Return from
//! the SAME daemon-resolved caller to the SAME seat generation within [`LEGACY_ASSOCIATION_WINDOW_MS`]
//! of the body's FULL receipt binds to it, and the daemon then types body + Return as one owned
//! request. The deadline is fixed once, at receipt: neither load, later calls, nor other held
//! bodies can widen it (the association must not become a spoofing window). A caller holds at most
//! one body per seat generation: a newer body from the same caller supersedes the older one, so a
//! legacy Return never has two candidates to guess between. Expiry and supersession are explicit
//! undelivered dispositions, never typing.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// S4-3 association window, from FULL receipt of the body. D3 locked 10,000 ms before any
/// measurement; HEAD-RULINGS-W4-2 amended it to 60,000 ms on a measurement of REAL caller
/// behaviour (a 34.1 s split send/Return in this lane that 10,000 ms would have dropped) -
/// LOCK-W4-AMEND-1-D3-20261016.json.
pub const LEGACY_ASSOCIATION_WINDOW_MS: u64 = 60_000;

/// Held bodies per seat; a full table refuses the new body (the caller keeps it).
pub const MAX_HELD_PER_SURFACE: usize = 16;

/// ★(0153 SEND-HELD) How long a body that was lost (disposed without its own Return) is still named to a Return that
/// binds nothing - its own caller's or any other's (a script whose Return runs under another parent process): ten
/// minutes after the loss. Later such a Return is an ordinary key press. Naming is all it does: nothing is typed or revived.
pub const LOST_NOTE_MS: u64 = 600_000;
/// Lost bodies remembered per seat (ids and caller only, never the text).
pub const MAX_LOST_PER_SURFACE: usize = MAX_HELD_PER_SURFACE;

/// The caller a held body belongs to (IMPL-PLAN I4 as narrowed by C5B-PLAN I9), in this order:
/// the daemon-resolved caller surface; else the request's self-declared `from` seat (the same
/// `Claimed` grade the Return-absorb tickets use for cross-socket callers - it can only get a body
/// the caller's ACL already admitted submitted, which a bare Return could always do); else the
/// kernel peer's parent process (pid + native birth, so a reused pid is another caller).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CallerKey {
    Surface(u64),
    Claimed(u64),
    Process { parent_pid: u32, parent_birth_us: u64 },
}

impl CallerKey {
    /// Display form for the held-body record and its listing (never used for binding): the verified seat, the
    /// self-declared seat, or the sender's parent process.
    pub fn label(&self) -> String {
        match self {
            CallerKey::Surface(n) => format!("surface:{n}"),
            CallerKey::Claimed(n) => format!("from:{n}"),
            CallerKey::Process { parent_pid, .. } => format!("pid:{parent_pid}"),
        }
    }
}

/// ★(0153 SEND-HELD) A body that left the table without being submitted by its own Return.
#[derive(Debug)]
struct Lost {
    request_id: String,
    caller: CallerKey,
    reason: String,
    at: Instant,
}

/// ★(0153 SEND-HELD) What a Return that submitted none of a held body must say: which body, its state (`waiting` or the
/// disposal reason) and whether it is the Return's own caller's.
#[derive(Debug, PartialEq, Eq)]
pub struct Unbound {
    pub request_id: String,
    pub state: String,
    pub own_caller: bool,
}

/// One untyped body awaiting its submit. Not Clone: moves/restores retain its residency identity.
#[derive(Debug, PartialEq, Eq)]
pub struct HeldBody {
    /// The request token returned at admission (a migrated caller attaches its Return by it).
    pub request_id: String,
    pub caller: CallerKey,
    /// Seat generation the body was admitted for (binding / conversation epoch).
    pub generation: u64,
    pub received_at: Instant,
    pub deadline: Instant,
    /// The caller's text exactly as admitted (a queued Return re-enqueues it; the queue fences it).
    pub text: String,
    /// The direct path's paste-fence decision made at admission (direct send bytes = fenced head).
    pub fenced: bool,
    /// Who sent it and the order it states, for its receipt (receipts::note).
    pub receipt: serde_json::Value,
    /// Private residency only; not caller, binding or writer authority.
    retention: Arc<()>,
}

/// Kept with one actual received Return until its dispatch completes. The table
/// remains the only body owner; these tokens cannot reconstruct a removed body.
#[derive(Debug)]
pub(crate) struct HeldSubmitRetention { _tokens: Vec<Arc<()>> }
impl HeldSubmitRetention {
    /// Original lookup eligibility only; no caller/native/write permission.
    fn contains(&self, body: &HeldBody) -> bool {
        self._tokens.iter().any(|token| Arc::ptr_eq(token, &body.retention))
    }
}

impl HeldBody {
    pub fn new(request_id: String, caller: CallerKey, generation: u64, received_at: Instant, text: String, fenced: bool) -> HeldBody {
        let deadline = received_at + Duration::from_millis(LEGACY_ASSOCIATION_WINDOW_MS);
        HeldBody { request_id, caller, generation, received_at, deadline, text, fenced, receipt: serde_json::Value::Null, retention: Arc::new(()) }
    }
}

/// Outcome of a legacy Return's association attempt.
#[derive(Debug, PartialEq, Eq)]
pub enum Associate {
    /// The held body of this caller and generation, inside its window: type body + Return.
    Bound(HeldBody),
    /// Nothing to bind: the Return is an ordinary AgentControl key (with its own full checks).
    NoBody,
}

/// Per-seat table. All times are monotonic and supplied by the caller, so tests control the clock.
#[derive(Debug, Default)]
pub struct AssociationTable {
    held: Vec<HeldBody>,
    /// Newest last; bounded by [`MAX_LOST_PER_SURFACE`].
    lost: Vec<Lost>,
}

impl AssociationTable {
    /// ★(0153 SEND-HELD) Remember that `body` was disposed (`reason`) without its own Return.
    pub fn note_lost(&mut self, body: &HeldBody, reason: &str, at: Instant) {
        if self.lost.len() >= MAX_LOST_PER_SURFACE {
            self.lost.remove(0);
        }
        self.lost.push(Lost { request_id: body.request_id.clone(), caller: body.caller.clone(), reason: reason.to_string(), at });
    }

    /// Whether any body waits here or was lost lately enough to be named (cheap: asked before the caller is resolved).
    pub fn owes_a_note(&self, now: Instant) -> bool {
        !self.held.is_empty()
            || self.lost.iter().any(|l| now.saturating_duration_since(l.at) <= Duration::from_millis(LOST_NOTE_MS))
    }

    /// The body a Return of `caller` that bound nothing at `now` has to name, newest first: the caller's own waiting one,
    /// the caller's own lost one, any waiting one, any lost one (lost ones for [`LOST_NOTE_MS`]). `None` = nothing owed.
    pub fn unbound(&self, caller: Option<&CallerKey>, now: Instant) -> Option<Unbound> {
        let own = |k: &CallerKey| caller.is_some_and(|c| c == k);
        let lost_within = |l: &Lost, ms: u64| now.saturating_duration_since(l.at) <= Duration::from_millis(ms);
        let waiting = |b: &HeldBody| Unbound { request_id: b.request_id.clone(), state: "waiting".into(), own_caller: own(&b.caller) };
        let gone = |l: &Lost| Unbound { request_id: l.request_id.clone(), state: l.reason.clone(), own_caller: own(&l.caller) };
        self.held.iter().rev().find(|b| own(&b.caller)).map(waiting)
            .or_else(|| self.lost.iter().rev().find(|l| own(&l.caller) && lost_within(l, LOST_NOTE_MS)).map(gone))
            .or_else(|| self.held.last().map(waiting))
            .or_else(|| self.lost.iter().rev().find(|l| lost_within(l, LOST_NOTE_MS)).map(gone))
    }

    /// Hold a body. A body of the same caller and generation already held is superseded and
    /// returned (`Ok(Some(old))`: the caller records it as undelivered). A full table refuses the
    /// new body and gives it back (`Err`, no silent eviction of another caller's body).
    pub fn hold(&mut self, body: HeldBody) -> Result<Option<HeldBody>, HeldBody> {
        let mine = self.held.iter().position(|b| b.caller == body.caller && b.generation == body.generation);
        if mine.is_none() && self.held.len() >= MAX_HELD_PER_SURFACE {
            return Err(body);
        }
        let old = mine.map(|i| self.held.remove(i));
        self.held.push(body);
        Ok(old)
    }

    /// Remove and return every body whose window has closed (`now > deadline`): each becomes an
    /// explicit undelivered disposition at the caller; none is ever typed.
    pub fn expire(&mut self, now: Instant) -> Vec<HeldBody> {
        let (gone, keep): (Vec<HeldBody>, Vec<HeldBody>) = self.held.drain(..).partition(|b| now > b.deadline && Arc::strong_count(&b.retention) == 1);
        self.held = keep;
        gone
    }

    /// Remove and return every body held for another seat generation (the agent changed): each is
    /// an undelivered disposition; none may bind to the new agent.
    pub fn take_stale(&mut self, generation: u64) -> Vec<HeldBody> {
        let (gone, keep): (Vec<HeldBody>, Vec<HeldBody>) = self.held.drain(..).partition(|b| b.generation != generation);
        self.held = keep;
        gone
    }

    /// Remove and return every held body (a clear-first write erases the composer line every one of
    /// them would have been typed into under the old two-step).
    pub fn drain_all(&mut self) -> Vec<HeldBody> {
        std::mem::take(&mut self.held)
    }

    /// Put a body back after a bind-time refusal. Its deadline is the one fixed at receipt (never
    /// widened); a body whose caller already holds a newer one, or that no longer fits, is returned.
    pub fn restore(&mut self, body: HeldBody) -> Result<(), HeldBody> {
        if self.held.len() >= MAX_HELD_PER_SURFACE
            || self.held.iter().any(|b| b.caller == body.caller && b.generation == body.generation)
        {
            return Err(body);
        }
        self.held.push(body);
        Ok(())
    }

    /// A legacy (untokened) Return from `caller` for seat `generation` at `now`. Expired bodies never
    /// bind (they are left for [`Self::expire`]); a body of another caller or generation never binds.
    /// [`Self::hold`] keeps at most one body per caller and generation, so there is no candidate set.
    pub fn take_for_return(&mut self, caller: &CallerKey, generation: u64, now: Instant) -> Associate {
        match self.held.iter().position(|b| b.caller == *caller && b.generation == generation && b.received_at <= now && now <= b.deadline) {
            Some(i) => Associate::Bound(self.held.remove(i)),
            None => Associate::NoBody,
        }
    }

    /// A migrated caller's Return carrying the admission token: binds that body only, inside its
    /// window and for the same seat generation.
    pub fn take_by_token(&mut self, request_id: &str, generation: u64, now: Instant) -> Option<HeldBody> {
        let i = self
            .held
            .iter()
            .position(|b| b.request_id == request_id && b.generation == generation && b.received_at <= now && now <= b.deadline)?;
        Some(self.held.remove(i))
    }

    /// Call only while the daemon's receipt registry still protects its unparsed
    /// frame. This transfers residency to existing target-local entries before
    /// the global guard is released. ACL/caller/token matching still runs later.
    pub(crate) fn retain_for_receipt(&self, at: Instant, generation: u64, token: Option<&str>) -> HeldSubmitRetention {
        let tokens = self.held.iter().filter(|b| b.generation == generation
            && b.received_at <= at && at <= b.deadline
            && token.is_none_or(|id| b.request_id == id))
            .map(|b| b.retention.clone()).collect();
        HeldSubmitRetention { _tokens: tokens }
    }

    pub(crate) fn take_received_return(&mut self, received: &HeldSubmitRetention, caller: &CallerKey,
        generation: u64, at: Instant) -> Associate {
        match self.held.iter().position(|b| received.contains(b) && b.caller == *caller
            && b.generation == generation && b.received_at <= at && at <= b.deadline) {
            Some(i) => Associate::Bound(self.held.remove(i)),
            None => Associate::NoBody,
        }
    }

    /// ★(0.14.56 · P1 r2 §10-5 N1) A token Return binds the body with that token only for the caller that holds it:
    /// the token is announced on the event bus (`surface.submit_held`) and in `submit-held.json`, so the token alone
    /// says nothing about who sent the Return. `caller` is the Return's resolved key; `None` (unresolved) never binds.
    pub(crate) fn take_received_token(&mut self, received: &HeldSubmitRetention, token: &str,
        caller: Option<&CallerKey>, generation: u64, at: Instant) -> Option<HeldBody> {
        let i = self.held.iter().position(|b| received.contains(b) && b.request_id == token
            && caller.is_some_and(|c| b.caller == *c)
            && b.generation == generation && b.received_at <= at && at <= b.deadline)?;
        Some(self.held.remove(i))
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Tests only: make every held body `by` old now (receipt moved back; deadline = receipt + window, as at hold).
    #[cfg(test)]
    pub fn backdate(&mut self, by: Duration) {
        let received = Instant::now().checked_sub(by).expect("monotonic clock older than the backdate");
        for b in &mut self.held {
            b.received_at = received;
            b.deadline = received + Duration::from_millis(LEGACY_ASSOCIATION_WINDOW_MS);
        }
    }

    /// The held bodies (for the durable record of the held set, C7e).
    pub fn records(&self) -> impl Iterator<Item = &HeldBody> {
        self.held.iter()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn ids(&self) -> Vec<String> {
        self.held.iter().map(|b| b.request_id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: Duration = Duration::from_millis(LEGACY_ASSOCIATION_WINDOW_MS);
    const MS: Duration = Duration::from_millis(1);

    fn body(id: &str, caller: CallerKey, generation: u64, at: Instant) -> HeldBody {
        HeldBody::new(id.into(), caller, generation, at, format!("body {id}"), false)
    }

    /// The amended D3 bar (HEAD-RULINGS-W4-2): 60,000 ms from full receipt.
    #[test]
    fn the_window_is_the_amended_sixty_seconds() {
        assert_eq!(LEGACY_ASSOCIATION_WINDOW_MS, 60_000);
    }

    /// D3 as amended: a Return at 59,999 ms binds; at 60,001 ms it does not, and that body expires
    /// as an undelivered disposition instead of being typed.
    #[test]
    fn return_binds_at_59999_ms_and_not_at_60001_ms() {
        let t0 = Instant::now();
        let me = CallerKey::Surface(7);
        let mut t = AssociationTable::default();
        assert_eq!(t.hold(body("a", me.clone(), 1, t0)), Ok(None));
        match t.take_for_return(&me, 1, t0 + Duration::from_millis(59_999)) {
            Associate::Bound(b) => assert_eq!(b.request_id, "a"),
            other => panic!("{other:?}"),
        }
        assert_eq!(t.hold(body("b", me.clone(), 1, t0)), Ok(None));
        assert_eq!(t.take_for_return(&me, 1, t0 + Duration::from_millis(60_001)), Associate::NoBody);
        assert_eq!(t.len(), 1, "a late Return neither binds nor drops the body");
        assert!(t.expire(t0 + W).is_empty(), "the window end itself is still inside");
        let gone = t.expire(t0 + W + MS);
        assert_eq!(gone.iter().map(|b| b.request_id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(t.len(), 0);
    }

    /// The window does not widen under load: the deadline is fixed at full receipt and does not
    /// move with later calls, retries or other callers' held bodies.
    #[test]
    fn deadline_is_fixed_at_receipt_and_never_widens() {
        let t0 = Instant::now();
        let me = CallerKey::Surface(7);
        let mut t = AssociationTable::default();
        t.hold(body("a", me.clone(), 1, t0)).unwrap();
        // Load: other callers' bodies and failed association attempts in between.
        for i in 0..10u64 {
            t.hold(body(&format!("x{i}"), CallerKey::Surface(100 + i), 1, t0 + W / 2)).unwrap();
            assert_eq!(t.take_for_return(&CallerKey::Surface(999), 1, t0 + W / 2), Associate::NoBody);
        }
        let held: Vec<&HeldBody> = t.held.iter().filter(|b| b.request_id == "a").collect();
        assert_eq!(held[0].deadline, t0 + W, "deadline moved");
        assert_eq!(t.take_for_return(&me, 1, t0 + W + MS), Associate::NoBody);
    }

    /// The SAME authenticated caller and the SAME seat generation only.
    #[test]
    fn association_requires_same_caller_and_same_generation() {
        let t0 = Instant::now();
        let me = CallerKey::Process { parent_pid: 4242, parent_birth_us: 1_000_000 };
        let reused_pid = CallerKey::Process { parent_pid: 4242, parent_birth_us: 2_000_000 };
        let mut t = AssociationTable::default();
        t.hold(body("a", me.clone(), 3, t0)).unwrap();
        assert_eq!(t.take_for_return(&reused_pid, 3, t0), Associate::NoBody, "a reused parent pid is another caller");
        assert_eq!(t.take_for_return(&CallerKey::Surface(1), 3, t0), Associate::NoBody);
        assert_eq!(t.take_for_return(&CallerKey::Claimed(1), 3, t0), Associate::NoBody, "a claimed seat is not that process");
        assert_eq!(t.take_for_return(&me, 4, t0), Associate::NoBody, "a new seat generation never binds an old body");
        assert_eq!(t.ids(), ["a"]);
    }

    /// Head condition (2) at table level: A without Return, then B from the same caller -> A is
    /// superseded (handed back for its undelivered event), the Return binds B, nothing is left to
    /// bind twice.
    #[test]
    fn a_newer_body_from_the_same_caller_supersedes_and_the_return_binds_it() {
        let t0 = Instant::now();
        let me = CallerKey::Surface(7);
        let mut t = AssociationTable::default();
        assert_eq!(t.hold(body("a", me.clone(), 1, t0)), Ok(None));
        let old = t.hold(body("b", me.clone(), 1, t0 + MS)).unwrap().expect("A superseded");
        assert_eq!(old.request_id, "a");
        assert_eq!(t.ids(), ["b"], "one held body per caller and generation");
        match t.take_for_return(&me, 1, t0 + 2 * MS) {
            Associate::Bound(b) => assert_eq!(b.request_id, "b"),
            other => panic!("{other:?}"),
        }
        assert_eq!(t.take_for_return(&me, 1, t0 + 3 * MS), Associate::NoBody, "a second Return binds nothing");
    }

    /// Head condition (3): a body from a DIFFERENT caller (or the same caller in another seat
    /// generation) never supersedes.
    #[test]
    fn a_different_caller_or_generation_never_supersedes() {
        let t0 = Instant::now();
        let mut t = AssociationTable::default();
        t.hold(body("a", CallerKey::Surface(7), 1, t0)).unwrap();
        assert_eq!(t.hold(body("b", CallerKey::Surface(8), 1, t0)), Ok(None));
        assert_eq!(t.hold(body("c", CallerKey::Surface(7), 2, t0)), Ok(None));
        assert_eq!(t.ids(), ["a", "b", "c"]);
    }

    #[test]
    fn stale_generations_and_clear_drain_and_restore_keeps_the_receipt_deadline() {
        let t0 = Instant::now();
        let mut t = AssociationTable::default();
        t.hold(body("a", CallerKey::Surface(7), 1, t0)).unwrap();
        t.hold(body("b", CallerKey::Surface(8), 2, t0)).unwrap();
        assert_eq!(t.take_stale(2).iter().map(|b| b.request_id.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(t.ids(), ["b"]);
        let Associate::Bound(b) = t.take_for_return(&CallerKey::Surface(8), 2, t0 + W / 2) else { panic!() };
        t.restore(b).unwrap();
        assert_eq!(t.held[0].deadline, t0 + W, "a refused bind puts the body back with its receipt deadline");
        t.hold(body("c", CallerKey::Surface(8), 2, t0 + MS)).unwrap();
        let Associate::Bound(c) = t.take_for_return(&CallerKey::Surface(8), 2, t0 + 2 * MS) else { panic!() };
        t.hold(body("d", CallerKey::Surface(8), 2, t0 + 3 * MS)).unwrap();
        assert_eq!(t.restore(c).unwrap_err().request_id, "c", "a newer body of that caller wins");
        assert_eq!(t.drain_all().len(), 1);
        assert_eq!(t.len(), 0);
    }

    #[test]
    fn token_binds_its_own_body_inside_the_window_only() {
        let t0 = Instant::now();
        let mut t = AssociationTable::default();
        t.hold(body("a", CallerKey::Surface(7), 1, t0)).unwrap();
        t.hold(body("b", CallerKey::Surface(8), 1, t0)).unwrap();
        assert_eq!(t.take_by_token("b", 1, t0 + W).map(|b| b.request_id), Some("b".into()));
        assert_eq!(t.take_by_token("a", 2, t0), None, "token for another generation");
        assert_eq!(t.take_by_token("a", 1, t0 + W + MS), None, "token after the window");
        assert_eq!(t.ids(), ["a"]);
    }

    #[test]
    fn a_full_table_refuses_the_new_body_without_evicting() {
        let t0 = Instant::now();
        let mut t = AssociationTable::default();
        for i in 0..MAX_HELD_PER_SURFACE {
            t.hold(body(&format!("h{i}"), CallerKey::Surface(i as u64), 1, t0)).unwrap();
        }
        let back = t.hold(body("late", CallerKey::Surface(99), 1, t0)).unwrap_err();
        assert_eq!(back.request_id, "late");
        assert_eq!(t.len(), MAX_HELD_PER_SURFACE);
        assert!(t.ids().contains(&"h0".to_string()));
        // A caller already holding a body may still replace it in a full table.
        let old = t.hold(body("h0b", CallerKey::Surface(0), 1, t0)).unwrap().unwrap();
        assert_eq!(old.request_id, "h0");
        assert_eq!(t.len(), MAX_HELD_PER_SURFACE);
    }
    #[test]
    fn received_return_retains_only_eligible_original_bodies_until_dispatch_finishes() {
        let now=Instant::now();let mut table=AssociationTable::default();
        table.hold(body("a",CallerKey::Surface(1),1,now)).unwrap();
        table.hold(body("b",CallerKey::Surface(2),1,now)).unwrap();
        let retained=table.retain_for_receipt(now+W-MS,1,Some("a"));
        assert_eq!(table.expire(now+W+MS).iter().map(|b|b.request_id.as_str()).collect::<Vec<_>>(),["b"]);
        assert_eq!(table.ids(),["a"]);
        drop(retained);
        assert_eq!(table.expire(now+W+MS).iter().map(|b|b.request_id.as_str()).collect::<Vec<_>>(),["a"]);
    }
    #[test]
    fn receipt_before_body_or_after_deadline_cannot_retain_or_associate() {
        let now=Instant::now();let mut table=AssociationTable::default();let caller=CallerKey::Surface(1);
        table.hold(body("a",caller.clone(),1,now+MS)).unwrap();
        let early=table.retain_for_receipt(now,1,None);
        assert!(matches!(table.take_for_return(&caller,1,now),Associate::NoBody));
        assert!(table.take_by_token("a",1,now).is_none());
        let late=table.retain_for_receipt(now+W+MS+MS,1,None);
        assert_eq!(table.expire(now+W+MS+MS).len(),1);
        drop((early,late));
    }
    #[test]
    fn restore_keeps_pending_receipt_identity_and_never_renews_deadline() {
        let now=Instant::now();let mut table=AssociationTable::default();let caller=CallerKey::Surface(1);
        table.hold(body("a",caller.clone(),1,now)).unwrap();
        let first=table.retain_for_receipt(now+W-MS,1,None);
        let second=table.retain_for_receipt(now+W,1,None);
        let Associate::Bound(b)=table.take_for_return(&caller,1,now+W-MS) else {panic!()};
        assert_eq!(b.deadline,now+W);table.restore(b).unwrap();drop(first);
        assert!(table.expire(now+W+MS).is_empty());
        let Associate::Bound(b)=table.take_for_return(&caller,1,now+W) else {panic!()};
        assert_eq!(b.deadline,now+W);drop((second,b));assert_eq!(table.len(),0);
    }
    #[test]
    fn stale_superseded_and_drained_bodies_cannot_be_resurrected_by_receipt_guards() {
        let now=Instant::now();let mut table=AssociationTable::default();let caller=CallerKey::Surface(1);
        table.hold(body("a",caller.clone(),1,now)).unwrap();
        let retained=table.retain_for_receipt(now,1,None);
        assert_eq!(table.hold(body("b",caller.clone(),1,now+MS)).unwrap().unwrap().request_id,"a");
        assert_eq!(table.take_stale(2).pop().unwrap().request_id,"b");
        drop(retained);assert_eq!(table.len(),0);
        table.hold(body("c",caller,2,now)).unwrap();let retained=table.retain_for_receipt(now,2,None);
        assert_eq!(table.drain_all().len(),1);drop(retained);assert_eq!(table.len(),0);
    }
    #[test]
    fn retained_bodies_still_occupy_the_existing_capacity() {
        let now=Instant::now();let mut table=AssociationTable::default();
        for n in 0..MAX_HELD_PER_SURFACE {table.hold(body(&format!("{n}"),CallerKey::Surface(n as u64),1,now)).unwrap();}
        let retained=table.retain_for_receipt(now+W,1,None);
        assert!(table.expire(now+W+MS).is_empty());
        assert!(table.hold(body("overflow",CallerKey::Surface(999),1,now+W+MS)).is_err());
        drop(retained);assert_eq!(table.expire(now+W+MS).len(),MAX_HELD_PER_SURFACE);
    }

    #[test]
    fn an_empty_captured_set_cannot_float_to_a_later_admitted_body_with_earlier_receipt() {
        let now=Instant::now();let mut table=AssociationTable::default();let caller=CallerKey::Surface(1);
        let received=table.retain_for_receipt(now+MS,1,None);
        table.hold(body("late-admission",caller.clone(),1,now)).unwrap();
        assert!(matches!(table.take_received_return(&received,&caller,1,now+MS),Associate::NoBody));
        assert!(table.take_received_token(&received,"late-admission",Some(&caller),1,now+MS).is_none());
        assert_eq!(table.len(),1);
    }


    #[test]
    fn two_received_legacy_returns_sharing_one_body_bind_at_most_once() {
        let now = Instant::now(); let mut table = AssociationTable::default();
        let caller = CallerKey::Surface(71);
        table.hold(body("once-legacy", caller.clone(), 9, now)).unwrap();
        let first = table.retain_for_receipt(now + MS, 9, None);
        let second = table.retain_for_receipt(now + MS + MS, 9, None);
        let Associate::Bound(bound) = table.take_received_return(&first, &caller, 9, now + MS)
            else { panic!("first retained legacy Return must bind its admitted body") };
        assert_eq!(bound.request_id, "once-legacy");
        assert_eq!(bound.text, "body once-legacy");
        assert_eq!(bound.deadline, now + W);
        // Keep both retention objects and the first owned result alive at the second take.
        assert!(matches!(table.take_received_return(&second, &caller, 9, now + MS + MS), Associate::NoBody),
            "second retained legacy Return rebound an already taken body");
        assert_eq!(table.len(), 0);
        drop((first, second, bound));
    }

    #[test]
    fn two_received_token_returns_sharing_one_body_bind_at_most_once() {
        let now = Instant::now(); let mut table = AssociationTable::default();
        table.hold(body("once-token", CallerKey::Surface(72), 10, now)).unwrap();
        let first = table.retain_for_receipt(now + MS, 10, Some("once-token"));
        let second = table.retain_for_receipt(now + MS + MS, 10, Some("once-token"));
        let bound = table.take_received_token(&first, "once-token", Some(&CallerKey::Surface(72)), 10, now + MS)
            .expect("first retained token Return must bind its admitted body");
        assert_eq!(bound.request_id, "once-token");
        assert_eq!(bound.text, "body once-token");
        assert_eq!(bound.deadline, now + W);
        assert!(table.take_received_token(&second, "once-token", Some(&CallerKey::Surface(72)), 10, now + MS + MS).is_none(),
            "second retained token Return rebound an already taken body");
        assert_eq!(table.len(), 0);
        drop((first, second, bound));
    }

    /// ★(0153 SEND-HELD) What a Return that bound nothing names, and for how long: the caller's own waiting body, then
    /// its own lost one, then anyone's waiting one, then anyone's lost one (lost ones for ten minutes). Never the text,
    /// never a binding; the memory stays bounded.
    #[test]
    fn held_0153_unbound_names_own_first_and_forgets_on_the_horizon() {
        let t0 = Instant::now();
        let (me, other) = (CallerKey::Surface(7), CallerKey::Process { parent_pid: 4242, parent_birth_us: 1 });
        let (own_ms, any_ms) = (Duration::from_millis(LOST_NOTE_MS), Duration::from_millis(LOST_NOTE_MS));
        let mut t = AssociationTable::default();
        assert!(!t.owes_a_note(t0) && t.unbound(Some(&me), t0).is_none());
        t.note_lost(&body("mine", me.clone(), 1, t0), "expired", t0);
        let said = |t: &AssociationTable, c: Option<&CallerKey>, at: Instant| t.unbound(c, at).map(|u| (u.request_id, u.state, u.own_caller));
        assert_eq!(said(&t, Some(&me), t0 + own_ms), Some(("mine".into(), "expired".into(), true)));
        assert_eq!(said(&t, Some(&me), t0 + own_ms + MS), None);
        assert!(!t.owes_a_note(t0 + own_ms + MS));
        assert_eq!(said(&t, Some(&other), t0 + any_ms), Some(("mine".into(), "expired".into(), false)));
        assert_eq!(said(&t, None, t0 + any_ms), Some(("mine".into(), "expired".into(), false)), "an unresolved caller is told too");
        assert_eq!(said(&t, Some(&other), t0 + any_ms + MS), None);
        // Another caller's waiting body does not hide the caller's own lost one.
        t.hold(body("theirs", other.clone(), 1, t0)).unwrap();
        assert_eq!(said(&t, Some(&me), t0 + MS).map(|s| s.0), Some("mine".into()));
        assert_eq!(said(&t, Some(&CallerKey::Surface(9)), t0 + MS), Some(("theirs".into(), "waiting".into(), false)));
        assert_eq!(said(&t, Some(&other), t0 + MS), Some(("theirs".into(), "waiting".into(), true)));
        for i in 0..(MAX_LOST_PER_SURFACE + 3) {
            t.note_lost(&body(&format!("l{i}"), me.clone(), 1, t0), "superseded", t0);
        }
        assert_eq!(t.lost.len(), MAX_LOST_PER_SURFACE);
        assert_eq!(said(&t, Some(&me), t0 + MS).map(|s| s.0), Some(format!("l{}", MAX_LOST_PER_SURFACE + 2)), "newest first");
        assert_eq!(t.ids(), ["theirs"], "naming never binds or drops");
        assert_eq!(me.label(), "surface:7");
        assert_eq!(CallerKey::Claimed(900).label(), "from:900");
        assert_eq!(other.label(), "pid:4242");
    }

    /// ★(0.14.56 · P1 r2 §10-5 N1) A token binds only for the body's own caller: another caller or an unresolved one
    /// (`None`) binds nothing and leaves the body held. Mutants M-N1a (drop the caller match) and M-N1b (an unresolved
    /// caller binds by the token alone) each turn this red.
    #[test]
    fn a_token_binds_only_for_its_own_caller_and_never_for_an_unresolved_one() {
        let now = Instant::now(); let mut table = AssociationTable::default();
        table.hold(body("n1", CallerKey::Claimed(900), 4, now)).unwrap();
        let received = table.retain_for_receipt(now + MS, 4, Some("n1"));
        assert!(table.take_received_token(&received, "n1", Some(&CallerKey::Claimed(901)), 4, now + MS).is_none(), "another caller bound");
        assert!(table.take_received_token(&received, "n1", None, 4, now + MS).is_none(), "an unresolved caller bound");
        assert_eq!(table.ids(), ["n1"], "a refused token Return leaves the body held");
        let bound = table.take_received_token(&received, "n1", Some(&CallerKey::Claimed(900)), 4, now + MS);
        assert_eq!(bound.map(|b| b.request_id), Some("n1".to_string()));
    }

    /// ★(0153 SEND-HELD FIX 1 · review r1 F2) Another caller's Return is told about a lost body as long as the caller's own
    /// is: just past one window (60.001 s) and at ten minutes it is named; past ten minutes it is an ordinary key press.
    /// Clock cells only, no sleep.
    #[test]
    fn held_0153_fix1_another_callers_return_is_told_as_long_as_the_own_callers() {
        let t0 = Instant::now();
        let (me, other) = (CallerKey::Surface(7), CallerKey::Claimed(8));
        let mut t = AssociationTable::default();
        t.note_lost(&body("mine", me.clone(), 1, t0), "expired", t0);
        let said = |c: Option<&CallerKey>, ms: u64| t.unbound(c, t0 + Duration::from_millis(ms)).map(|u| (u.request_id, u.own_caller));
        for ms in [60_000, 60_001, 600_000] {
            assert_eq!(said(Some(&other), ms), Some(("mine".into(), false)), "another caller at {ms} ms");
            assert_eq!(said(None, ms), Some(("mine".into(), false)), "an unresolved caller at {ms} ms");
            assert_eq!(said(Some(&me), ms), Some(("mine".into(), true)), "the own caller at {ms} ms");
            assert!(t.owes_a_note(t0 + Duration::from_millis(ms)), "{ms} ms");
        }
        for c in [Some(&other), None, Some(&me)] {
            assert_eq!(said(c, 600_001), None, "past ten minutes: {c:?}");
        }
        assert!(!t.owes_a_note(t0 + Duration::from_millis(600_001)));
    }
}
