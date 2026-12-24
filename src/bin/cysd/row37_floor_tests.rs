// Included only by handlers::tests. Uses an isolated daemon, its real RPC dispatcher
// and guard clock. The two fixture PTYs run sleep; no /clear is sent.
use super::*;
use crate::state::Surface;
use crate::usage::{ctx_guard_now, ctx_guard_tick_at, ctx_guard_wire};
use serde_json::{json, Value};
use std::sync::Arc;

const OLD: &str = "00000000-0000-4000-8000-000000000001";
const NEW: &str = "00000000-0000-4000-8000-000000000002";
const RESUME: &str = "[RESUME] row37 isolated fixture";
const METER_WINDOW: u64 = 400_000;

pub(crate) struct Seat {
    pub(crate) daemon: Arc<Daemon>,
    pub(crate) target: Arc<Surface>,
    pub(crate) executor: u32,
    pub(crate) transcript: std::path::PathBuf,
    pub(crate) meter_window: u64,
    pub(crate) disclose_window: bool,
    _pack: crate::governance::HOutsidePack,
}

impl Seat {
    pub(crate) fn new(role: &str) -> Self {
        let pack = crate::governance::HOutsidePack::new();
        let daemon = isolated_daemon();
        let target = daemon
            .get_surface(make_surface(&daemon, Some(role)))
            .unwrap();
        let master = daemon
            .get_surface(make_surface(&daemon, Some("master")))
            .unwrap();
        bind_caller(&daemon, master.pid, master.id);
        bind_caller(&daemon, target.pid, target.id);
        *target.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
        let transcript = crate::state::state_dir(&daemon.socket_path).join(format!("{NEW}.jsonl"));
        Self {
            daemon,
            target,
            executor: master.pid,
            transcript,
            meter_window: METER_WINDOW,
            disclose_window: true,
            _pack: pack,
        }
    }

    pub(crate) fn report(&self, tokens: u64, file: &std::path::Path) {
        self.report_extra(tokens, file, json!({}));
    }

    pub(crate) fn report_extra(&self, tokens: u64, file: &std::path::Path, extra: Value) {
        let mut sample = json!({
            "ctx_pct": 100.0 * tokens as f64 / self.meter_window as f64,
            "ctx_tokens": tokens, "ctx_window": 1_000_000, "session_file":file,
            "ctx_tokens_source":"current_usage", "effective_window":self.disclose_window.then_some(self.meter_window),
            "model":"fixture-haiku", "agent_version":"fixture-1",
            "request_id":if file == self.transcript { "req-first" } else { "req-old" },
            "observed_at":crate::state::now_epoch()
        });
        sample
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let r = usage_report(&self.daemon, self.target.id, sample, Some(self.target.pid));
        assert_eq!(r["ok"], true, "native usage input: {r}");
    }

    pub(crate) fn rpc(&self, method: &str, p: Value) -> Value {
        rpc_call(&self.daemon, method, p, Some(self.executor))
    }

    pub(crate) fn first_turn(&self, floor_tokens: u64, delivery: &str) -> f64 {
        self.capture(
            floor_tokens,
            delivery,
            |_, _| {},
            |s| s.report(floor_tokens, &s.transcript),
        )
    }

    pub(crate) fn capture(
        &self,
        floor_tokens: u64,
        delivery: &str,
        before_confirmation: impl FnOnce(&Seat, &mut Value),
        after_confirmation: impl FnOnce(&Seat),
    ) -> f64 {
        let old_path = self.transcript.with_file_name(format!("{OLD}.jsonl"));
        std::fs::write(&old_path, b"").unwrap();
        *self.target.registered_transcript.lock().unwrap() = Some(old_path.display().to_string());
        self.report(70 * self.meter_window / 100, &old_path);
        let first = threshold_events(&self.daemon, self.target.id);
        assert_eq!(
            first.len(),
            1,
            "first clear ever must still have its old fire"
        );
        let fire = first[0]["payload"]["fire_id"].clone();
        self.complete(
            old_path,
            fire,
            floor_tokens,
            delivery,
            before_confirmation,
            after_confirmation,
        )
    }

    pub(crate) fn complete(
        &self,
        old_path: std::path::PathBuf,
        fire: Value,
        floor_tokens: u64,
        delivery: &str,
        before_confirmation: impl FnOnce(&Seat, &mut Value),
        after_confirmation: impl FnOnce(&Seat),
    ) -> f64 {
        let session = self.transcript.file_stem().unwrap().to_str().unwrap();
        let sid = self.target.id;
        let claimed = self.rpc(
            "surface.cycle_claim",
            json!({"surface_id":sid,"fire_id":fire}),
        );
        assert_eq!(claimed["result"]["claim"], "claimed", "{claimed}");
        let start = self.rpc(
            "surface.quiesce",
            json!({"surface_id":sid,"on":true,"bind_owner":true}),
        );
        assert_eq!(start["ok"], true, "{start}");
        if claimed["result"]["floor_emergency"] == true {
            assert!(self.commit_reserved(), "a subsequent emergency clear must reach the writer before its confirmed swap");
        }

        let req = "req-first";
        let now = crate::state::now_epoch();
        let content = if delivery == "confirmed" {
            RESUME
        } else {
            "ordinary input"
        };
        let timestamp = chrono::Utc::now().to_rfc3339();
        let user = json!({"type":"user","sessionId":session,"isSidechain":false,"timestamp":timestamp,
                          "message":{"role":"user","content":content}});
        let assistant = json!({"type":"assistant","sessionId":session,"isSidechain":false,"requestId":req,"timestamp":timestamp,
                         "message":{"id":"msg-first","model":"fixture-haiku","usage":{
                         "input_tokens":1000,"cache_creation_input_tokens":0,"cache_read_input_tokens":floor_tokens-1000}}});
        std::fs::write(&self.transcript, format!("{user}\n{assistant}\n")).unwrap();
        *self.target.registered_transcript.lock().unwrap() =
            Some(self.transcript.display().to_string());
        *self.target.agent_session_id.lock().unwrap() = Some(session.into());
        // Only the claimed executor supplies cycle evidence. A usage report alone
        // cannot assert that reinjection landed. This fixture starts at the receipt boundary.
        let mut completion = json!({"surface_id":sid,"on":false,"outcome":"cleared",
            "floor_reinjection":{"old_session_file":old_path,"new_session_file":self.transcript,
                "fire_id":fire,"cycle_nonce":start["result"]["floor_cycle_nonce"],"delivery":delivery,
                "resume_sha256":crate::delivery::digest_text(RESUME),"confirmed_at":now}});
        before_confirmation(self, &mut completion);
        let end = self.rpc("surface.quiesce", completion);
        assert_eq!(end["ok"], true, "{end}");
        after_confirmation(self);
        let release = self.rpc(
            "surface.cycle_claim",
            json!({"surface_id":sid,"release":true}),
        );
        assert_eq!(release["ok"], true, "{release}");
        let after = ctx_guard_now(&self.daemon) + 601.0;
        ctx_guard_tick_at(&self.daemon, &self.target, after);
        after
    }

    pub(crate) fn grow(&self, pct: u8, t: f64) {
        let source = {
            let mut usage = self.target.observed_usage.lock().unwrap();
            let usage = usage.as_mut().expect("a real usage.report precedes growth");
            usage.ctx_pct = Some(pct);
            usage.ctx_tokens = Some(u64::from(pct) * self.meter_window / 100);
            usage.updated_at = crate::state::now_epoch();
            if usage.source == "statusline" {
                self.target.clear_floor.fixture_trusted_meter(usage.updated_at, f64::from(pct),ctx_guard_now(&self.daemon));
            }
            usage.source.clone()
        };
        let agent = self
            .target
            .agent_meta
            .lock()
            .unwrap()
            .as_ref()
            .map(|pair| pair.0.clone());
        maybe_fire_context_threshold_at(
            &self.daemon,
            &self.target,
            pct,
            &source,
            agent.as_deref(),
            t,
        );
    }

    pub(crate) fn fires(&self) -> usize {
        threshold_events(&self.daemon, self.target.id).len()
    }

    pub(crate) fn guard(&self) -> Value {
        ctx_guard_wire(&self.daemon, &self.target)
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        crate::state::test_stop_daemon(&self.daemon);
    }
}

#[test]
fn row37_foreign_sample_and_unissued_nonce_do_not_certify_a_floor() {
    for forged_nonce in [false, true] {
        let s = Seat::new("worker");
        let t = s.capture(248_874, "confirmed", |seat, end| {
            let params = json!({"surface_id":seat.target.id, "session_file":seat.transcript,
                "ctx_pct": 62.22, "ctx_tokens":248_874, "ctx_tokens_source":"current_usage",
                "turn_index":1, "request_id":"req-first","observed_at":crate::state::now_epoch()});
            let denied = seat.rpc("usage.report", params);
            assert_eq!(denied["error"]["code"], "usage_denied", "{denied}");
            if forged_nonce {
                end["floor_reinjection"]["cycle_nonce"] = json!("not-the-issued-nonce");
                seat.report(248_874, &seat.transcript);
            }
        }, |_| {});
        s.grow(63, t + 1.0);
        s.grow(78, t + 2.0);
        assert_eq!(s.fires(), 2, "forged inputs must leave legacy growth available");
    }
}

#[test]
fn row37_restart_requires_fresh_evidence_for_the_stored_identity() {
    let mut seat = Seat::new("worker");
    let t = seat.first_turn(248_874, "confirmed");
    seat.grow(62, t + 1.0);
    seat.reopen("worker", true);
    seat.report_extra(288_000, &seat.transcript, json!({
        "model":null,"agent_version":null,"request_id":"later","turn_index":2
    }));
    assert_eq!(seat.guard()["floor"]["fresh"], false, "model and version have not been rebound");
    seat.report_extra(288_000, &seat.transcript, json!({"request_id":"bound","turn_index":3}));
    assert_eq!(seat.guard()["floor"]["fresh"], true);
}

#[test]
fn row37_large_cumulative_count_cannot_mint_an_emergency_at_low_native_usage() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    let count = s.fires();
    s.report_extra(720_000, &s.transcript, json!({
        "request_id":"later-cumulative", "turn_index":2,
        "ctx_tokens_source":"cumulative", "ctx_pct":72.0,
    }));
    assert_eq!(s.fires(), count, "a cumulative count manufactured an emergency permit");
    assert!(s.guard()["fire_id"].is_null());
    s.report_extra(380_000, &s.transcript, json!({"request_id":"later-current","turn_index":3}));
    assert_eq!(s.fires(), count + 1, "genuine measured growth must still escape");
}

#[test]
fn row37_changed_startup_input_retires_evidence_at_admission() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    assert_eq!(s.guard()["floor"]["fresh"], true);
    // HOutsidePack owns and restores this fixture-only directory.
    std::fs::write(cys::pack::pack_dir().join("soul.md"), b"new startup input").unwrap();
    let claim = s.rpc("surface.cycle_claim", json!({"surface_id":s.target.id}));
    assert_eq!(claim["result"]["claim"], "claimed", "{claim}");
    assert_eq!(s.guard()["floor"]["fresh"], false);
}

#[test]
fn row37_delayed_resume_uses_only_its_settled_entry_id() {
    for matched in [false, true] {
        let s = Seat::new("worker");
        let t = s.capture(248_874, "confirmed", |_, end| {
            end["floor_reinjection"]["delivery"] = json!("queued");
            end["floor_reinjection"]["queue_entry_id"] = json!("resume-21");
        }, |seat| {
            seat.target.clear_floor.queue_delivered(
                &[if matched { "resume-21" } else { "other-21" }.to_string()],
                crate::state::now_epoch(),
            );
            seat.report(248_874, &seat.transcript);
        });
        s.grow(63, t + 1.0);
        s.grow(78, t + 2.0);
        assert_eq!(s.fires(), if matched { 1 } else { 2 }, "matched={matched}");
    }
}

#[test]
fn row37_high_floor_stops_growth_fire_and_keeps_one_episode() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    for (i, p) in [62, 72, 74, 76].iter().enumerate() {
        s.grow(*p, t + 1.0 + i as f64);
    }
    assert_eq!(
        s.fires(),
        1,
        "routine growth under a fresh high floor created another fire"
    );
    let episode = s.guard()["floor"]["episode_id"]
        .as_str()
        .expect("named floor episode")
        .to_owned();
    ctx_guard_tick_at(&s.daemon, &s.target, t + 2_101.0);
    assert_eq!(s.guard()["floor"]["episode_id"], episode);
    assert_eq!(s.fires(), 1, "tick/redelivery reused a canceled fire");
}

#[test]
fn row37_one_token_around_threshold_uses_first_measurement_before_rounding() {
    let mut outcomes = Vec::new();
    for tokens in [239_999, 240_000, 240_001] {
        let s = Seat::new("worker");
        let t = s.first_turn(tokens, "confirmed");
        s.grow(60, t + 1.0);
        s.grow(78, t + 2.0);
        outcomes.push(s.fires());
    }
    assert_eq!(
        outcomes,
        [2, 1, 1],
        "one initial fire each; only below-line evidence allows ordinary growth"
    );
}

#[test]
fn row37_swap_without_confirmed_resume_keeps_legacy_clear_available() {
    for delivery in ["refused", "unknown"] {
        let s = Seat::new("worker");
        let t = s.first_turn(248_874, delivery);
        s.grow(62, t + 1.0);
        s.grow(76, t + 2.0);
        assert_eq!(
            s.fires(),
            2,
            "{delivery}: an unproved floor locked out an ordinary clear"
        );
        assert!(s.guard()["floor"]["episode_id"].is_null());
    }
}

#[test]
fn row37_only_recoverable_floor_authorizes_emergency_once() {
    let mut outcomes = Vec::new();
    for tokens in [248_874, 360_000, 380_000] {
        let s = Seat::new("worker");
        let t = s.first_turn(tokens, "confirmed");
        for (i, p) in [95, 96, 97].iter().enumerate() {
            s.grow(*p, t + 1.0 + i as f64);
        }
        let state = s.guard();
        outcomes.push((
            s.fires(),
            state["floor"]["emergency_notice"]
                .as_str()
                .map(str::to_owned),
        ));
    }
    let notice = Some("context.clear_floor_emergency".to_owned());
    assert_eq!(
        outcomes,
        [(2, notice.clone()), (1, notice.clone()), (1, notice)]
    );
}

#[test]
fn row37_emergency_rechecks_before_execution_and_rearms_after_real_relief() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    s.grow(89, t + 2.0);
    assert_eq!(
        s.fires(),
        1,
        "ordinary growth must not spend an emergency permit"
    );
    s.grow(90, t + 3.0);
    assert_eq!(s.fires(), 2, "equality at E must offer a safe-point clear");
    let fire = threshold_events(&s.daemon, s.target.id)[1]["payload"]["fire_id"].clone();
    s.grow(89, t + 4.0);
    let claim = s.rpc(
        "surface.cycle_claim",
        json!({"surface_id":s.target.id,"fire_id":fire}),
    );
    assert_ne!(
        claim["result"]["claim"], "claimed",
        "a recovery below E revoked the grant: {claim}"
    );
    // 0156-QHOLDSTART part 2: this line asked for 2 ("a one-point dip must not rearm"). The permit is for ONE clear that ran
    // (`spent`); an offer taken back before anything was written has used up nothing.
    s.grow(90, t + 604.0);
    assert_eq!(s.fires(), 3, "nothing was cleared: at the ceiling again the clear is offered again");
    s.grow(85, t + 605.0);
    s.grow(90, t + 1_210.0);
    s.grow(90, t + 1_211.0);
    assert_eq!(
        s.fires(),
        4,
        "a five-point recovery and later crossing start one new episode"
    );
}

/// 0156-QHOLDSTART part 2: the emergency clear of a seat at its ceiling, one reading a point lower, and over it again.
#[test]
fn row37_dip_a_taken_back_emergency_clear_is_offered_again() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    let notices = || {
        let items = s.daemon.feed_items.lock().unwrap();
        items.iter().filter(|i| i.kind == "context.clear_floor_emergency").count()
    };
    s.grow(90, t + 1.0);
    let first = s.guard()["fire_id"].clone();
    assert!(first.is_string(), "at the ceiling: offered");
    s.grow(89, t + 2.0);
    assert!(s.guard()["fire_id"].is_null(), "below it: taken back");
    assert_ne!(fix1_claim(&s, &first)["claim"], "claimed", "the old offer stays refused");
    s.grow(91, t + 3.0);
    let second = s.guard()["fire_id"].clone();
    assert!(second.is_string() && second != first, "over it again and nothing cleared: offered again, got {second}");
    assert_ne!(fix1_claim(&s, &first)["claim"], "claimed", "the old offer stays refused");
    assert_eq!(notices(), 1, "the notice stays one");
    // the clear asked for by name goes through, once
    assert_eq!(fix1_claim(&s, &second)["claim"], "claimed");
    assert!(fix1_writer_commit(&s), "the clear is written");
    fix1_release(&s);
}

/// 0156-FLOORDIP F1: a seat that rests sends no reading. The one alert at its ceiling stands all the same, is told again
/// once when an executor gives up, and leads to the clear as soon as the seat has worked the turn for its save.
#[test]
fn floordip_a_seat_that_rests_at_its_ceiling_is_still_cleared() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert!(fire.is_string(), "at the ceiling: offered");
    let seq = s.target.ctx_loop_guard.lock().unwrap().seq;
    s.target.clear_floor.fixture_age_reading(61.0, 61.0);
    assert_eq!(s.guard()["fire_id"], fire, "nobody has served the alert: it stands");
    assert!(s.target.clear_floor.allows(Some(seq), ctx_guard_now(&s.daemon)), "--detach takes it");
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed", "and so does the executor");
    assert!(!fix1_writer_commit(&s), "no byte is written on an old reading");
    let fires = s.fires();
    fix1_release(&s);
    assert_eq!(s.fires(), fires + 1, "told again, once");
    let last = threshold_events(&s.daemon, s.target.id).pop().unwrap();
    assert_eq!(last["payload"]["fire_id"], fire, "the same alert");
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    s.grow(91, t + 2.0);
    assert!(fix1_writer_commit(&s), "the clear is written");
    fix1_release(&s);
}

/// The control: a reading under the ceiling takes the alert back, however old the one before it was.
#[test]
fn floordip_a_reading_under_the_ceiling_still_takes_the_alert_back() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    s.target.clear_floor.fixture_age_reading(61.0, 61.0);
    s.grow(89, t + 2.0);
    assert!(!fix1_writer_commit(&s), "nothing is written");
    fix1_release(&s);
    assert_ne!(fix1_claim(&s, &fire)["claim"], "claimed", "taken back");
}

/// 0156-FLOORDIP, second part (worker-402, head 12-23): the seat is in a long turn when its emergency clear is ordered. The try sends
/// nothing (84 busy, 1 no save). The same seat may order it again: once with the alert told again, then once in ten minutes.
#[test]
fn floordip_a_busy_seat_at_its_ceiling_is_tried_again() {
    use crate::cycle_jobs::{Admit, Done, JobState, Spec, MAX_RUNNING};
    let s = Seat::new("worker");
    let cso = fix2_cso(&s);
    // every place is taken, so an accepted job waits and starts no program
    for target in 9001..9001 + MAX_RUNNING as u64 {
        let spec = Spec {
            target, target_role: None, requester: cso.id, fire: None, verifier: None, verifier_sid: None, timeout: 120,
            save_files: vec![], resume_text: None, priority: false, headroom: 1, emergency: false,
        };
        let mut j = s.daemon.cycle_jobs.lock().unwrap();
        assert!(matches!(j.submit(spec, 0.0), Admit::Accepted { .. }));
        j.jobs.last_mut().unwrap().state = JobState::Running { pid: 0, since: 0.0 };
    }
    let order = |seat: u64, fire: &Value| {
        let p = json!({"surface_id": seat, "fire_id": fire});
        rpc_call(&s.daemon, "surface.cycle_detach", p, Some(cso.pid))["result"]["detach"].clone()
    };
    // the job of that seat ends with this code
    let ends = |seat: u64, fire: &Value, rc: Option<i32>| {
        let mut j = s.daemon.cycle_jobs.lock().unwrap();
        j.jobs.retain(|x| x.spec.target != seat);
        let fire = fire.as_str().map(String::from);
        let (at, summary) = (crate::state::now_epoch(), String::new());
        j.recent.push_back(Done { id: 77, target: seat, requester: cso.id, fire, rc, at, secs: 240.0, summary, delivered: true });
    };
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let (seat, fire) = (s.target.id, s.guard()["fire_id"].clone());
    assert_eq!(order(seat, &fire), "accepted", "premise: the emergency clear is ordered");
    // 85: his draft stands in the window; no code: the program was stopped, or never came up
    for rc in [Some(84), Some(1), Some(85), None] {
        s.daemon.cycle_jobs.lock().unwrap().recent.clear();
        ends(seat, &fire, rc);
        assert_eq!(order(seat, &fire), "accepted", "rc {rc:?}: nothing was sent, and the seat may not be cleared for three hours");
        ends(seat, &fire, rc);
        assert_eq!(order(seat, &fire), "repeat", "rc {rc:?}: a loop");
        s.daemon.cycle_jobs.lock().unwrap().recent.iter_mut().for_each(|d| d.at -= 601.0);
        assert_eq!(order(seat, &fire), "accepted", "rc {rc:?}: ten minutes later");
    }
    // controls: a clear that was sent, and an ordinary alert
    s.daemon.cycle_jobs.lock().unwrap().recent.clear();
    ends(seat, &fire, Some(80));
    assert_eq!(order(seat, &fire), "repeat", "a clear that was sent is not sent again");
    // the program wrote its clear and was stopped then: no code, and still never a second clear
    s.daemon.cycle_jobs.lock().unwrap().recent.clear();
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    assert!(fix1_writer_commit(&s), "premise: the clear is written");
    fix1_release(&s);
    ends(seat, &fire, None);
    assert_eq!(order(seat, &fire), "stale", "a clear that was written is written again");
    let other = make_surface(&s.daemon, Some("worker-2"));
    usage_report(&s.daemon, other, json!({"ctx_pct": 75, "ctx_window": 200000}), None);
    let ordinary = threshold_events(&s.daemon, other)[0]["payload"]["fire_id"].clone();
    assert_eq!(order(other, &ordinary), "accepted");
    ends(other, &ordinary, Some(84));
    assert_eq!(order(other, &ordinary), "repeat", "an ordinary alert comes again by itself");
}

/// The sheets say: after 84 or 1 not a second time. So the alert that is told again says itself that this one may be tried again.
#[test]
fn floordip_the_emergency_told_again_says_that_it_may_be_tried_again() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let line = || crate::alert_route::summarize_payload("context.threshold", &threshold_events(&s.daemon, s.target.id).pop().unwrap()["payload"]);
    assert!(!line().contains("같은 --fire"), "control: the first alert needs no such word: {}", line());
    assert_eq!(fix1_claim(&s, &s.guard()["fire_id"])["claim"], "claimed");
    fix1_release(&s);
    let told = line();
    assert!(told.contains(" redelivery"), "premise: told again: {told}");
    assert!(told.ends_with("비상: 1·84·85·- 뒤에도 같은 --fire 로 다시 집행하라"), "the seat is not told that it may try again: {told}");
}

/// An ordinary alert that nobody could serve runs out after 20 minutes and comes again. The one of an emergency never runs out, so it is
/// told again, once in the same time, until a reading takes it back.
#[test]
fn floordip_an_emergency_nobody_could_serve_is_told_again() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let (fire, told) = (s.guard()["fire_id"].clone(), s.fires());
    // the first try and the second one end without a clear
    for _ in 0..2 {
        assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
        fix1_release(&s);
    }
    assert_eq!(s.fires(), told + 1, "premise: told again once");
    let wait = crate::usage::CTX_GUARD_CLEAR_WAIT_SECS;
    ctx_guard_tick_at(&s.daemon, &s.target, t + wait);
    assert_eq!(s.fires(), told + 1, "too early");
    for n in 1..=2 {
        for late in [2 * n, 2 * n + 1, 1199] {
            ctx_guard_tick_at(&s.daemon, &s.target, t + f64::from(n) * wait + f64::from(late));
            assert_eq!(s.fires(), told + 1 + n as usize, "round {n}, {late} s: a seat at its ceiling is forgotten, or told too often");
        }
    }
    let last = threshold_events(&s.daemon, s.target.id).pop().unwrap();
    assert_eq!((&last["payload"]["fire_id"], &last["payload"]["redelivery"]), (&fire, &json!(true)), "the same alert");
    // taken back: silence
    s.grow(89, t + 2.0);
    ctx_guard_tick_at(&s.daemon, &s.target, t + 9.0 * wait);
    assert_eq!(s.fires(), told + 3, "told after it was taken back");
}

/// 0156-FLOORDIP F1: the CSO's own alert goes to the master with the command in it. It names no second seat: the one it
/// named lives only while the autopilot is on.
#[test]
fn floordip_the_notice_about_a_cso_names_no_seat_that_may_not_live() {
    let s = Seat::new("cso");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    let event = threshold_events(&s.daemon, s.target.id).pop().unwrap();
    assert_eq!(event["payload"]["fire_id"], fire, "control: the alert at the ceiling");
    let now = crate::alert_route::Now { mono: 100_000.0, epoch: crate::state::now_epoch() };
    let master = s.daemon.roles.lock().unwrap()["master"];
    let master = s.daemon.get_surface(master).unwrap();
    *master.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into())); // an empty seat gets no notice (empty_master_seat)
    crate::alert_route::handle_event(&s.daemon, &event, now);
    let text = master.pending_queue.lock().unwrap().back().expect("the master is told").text.clone();
    assert!(text.ends_with(&format!(": cys cycle-agent --role cso --fire {}", fire.as_str().unwrap())), "{text}");
}

/// The control, green before too: a clear that RAN is not repeated by a dip of one point, at 99 % neither.
#[test]
fn row37_dip_a_spent_emergency_clear_is_not_repeated() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    assert!(fix1_writer_commit(&s), "the clear is written");
    fix1_release(&s);
    let fires = s.fires();
    for (i, pct) in [89, 91, 89, 99].into_iter().enumerate() {
        s.grow(pct, t + 2.0 + i as f64);
        assert_eq!((s.fires(), s.guard()["floor"]["spent"].clone()), (fires, json!(true)), "{pct} %");
    }
}

#[test]
fn row37_floor_expiry_restores_eligible_growth_without_an_expiry_only_clear() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    s.grow(77, t + 2.0);
    assert_eq!(s.fires(), 1, "fresh floor veto");
    s.grow(59, t + 3.0);
    let expired = t + 86_401.0;
    ctx_guard_tick_at(&s.daemon, &s.target, expired);
    assert_eq!(s.fires(), 1, "expiry at low usage never commands a clear");
    s.grow(78, expired + 1.0);
    // The preceding 18-point drop opened the legacy post-compaction window.
    // Its first later observation (78) is folded; 84 then exceeds the 83 bar.
    // The independent unknown-floor control below exercises the identical sequence.
    assert_eq!(s.fires(), 1, "legacy post-compaction fold");
    s.grow(84, expired + 2.0);
    assert_eq!(s.fires(), 2, "expired evidence must not veto the old rule");
}

#[test]
fn row37_floor_on_one_seat_leaves_first_clear_available_on_a_peer() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    let other = make_surface(&s.daemon, Some("worker-2"));
    let peer = s.daemon.get_surface(other).unwrap();
    let before = peer.pending_queue.lock().unwrap().len();
    let reply = usage_report(
        &s.daemon,
        other,
        json!({
            "ctx_pct":75.0,"ctx_tokens":150_000,"ctx_window":200_000,
            "session_file":s.transcript.with_file_name("unrelated.jsonl")
        }),
        Some(peer.pid),
    );
    assert_eq!(reply["ok"], true);
    let fires = threshold_events(&s.daemon, other);
    assert_eq!(
        fires.len(),
        1,
        "an unrelated seat without evidence still gets its first clear"
    );
    assert!(!fires[0]["payload"]["fire_id"].is_null());
    s.grow(62, t + 1.0);
    s.grow(77, t + 2.0);
    assert_eq!(s.fires(), 1, "this seat has the high floor");
    assert_eq!(peer.pending_queue.lock().unwrap().len(), before);
    assert!(!peer.exited.load(std::sync::atomic::Ordering::Acquire));
}

#[test]
fn row37_unresolved_emergency_does_not_spend_a_second_permit() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    s.grow(90, t + 2.0);
    let events = threshold_events(&s.daemon, s.target.id);
    assert_eq!(events.len(), 2);
    let fire = &events[1]["payload"]["fire_id"];
    let claim = s.rpc(
        "surface.cycle_claim",
        json!({"surface_id":s.target.id,"fire_id":fire}),
    );
    assert_eq!(
        claim["result"]["claim"], "claimed",
        "a recoverable seat must have one usable permit: {claim}"
    );
    assert!(s.commit_reserved());
    assert_eq!(
        s.rpc(
            "surface.quiesce",
            json!({"surface_id":s.target.id,"on":true,"bind_owner":true})
        )["ok"],
        true
    );
    assert_eq!(
        s.rpc(
            "surface.quiesce",
            json!({"surface_id":s.target.id,"on":false,"outcome":"unknown"})
        )["ok"],
        true
    );
    assert_eq!(
        s.rpc(
            "surface.cycle_claim",
            json!({"surface_id":s.target.id,"release":true})
        )["ok"],
        true
    );
    for (i, pct) in [91, 92, 96].iter().enumerate() {
        s.grow(*pct, t + 1_305.0 + 700.0 * i as f64);
    }
    assert_eq!(
        s.fires(),
        2,
        "ambiguous write and repeated pressure cannot mint a second emergency"
    );
    assert_eq!(
        s.guard()["floor"]["emergency_notice"],
        "context.clear_floor_emergency"
    );
}

#[test]
fn row37_high_floor_episode_is_durable_and_polling_retains_its_identity() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    let dir = crate::state::state_dir(&s.daemon.socket_path).join("context-floors/v1");
    let records = || {
        if !dir.exists() {
            return Vec::new();
        }
        std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect::<Vec<_>>()
    };
    let first = records();
    assert_eq!(
        first.len(),
        1,
        "the one high-floor episode must survive a daemon restart"
    );
    let episode = s.guard()["floor"]["episode_id"]
        .as_str()
        .expect("diagnostic episode ID")
        .to_owned();
    assert!(!episode.is_empty());
    assert!(
        first[0].contains(&episode),
        "the visible episode must match its durable record"
    );
    assert!(!first[0].contains(RESUME));
    assert!(!first[0].contains(s.transcript.to_str().unwrap()));
    s.grow(75, t + 2.0);
    ctx_guard_tick_at(&s.daemon, &s.target, t + 602.0);
    let repeat = records();
    assert_eq!(repeat.len(), 1);
    assert!(repeat[0].contains(&episode));
    assert_eq!(s.guard()["floor"]["episode_id"], episode);
}

#[test]
fn row37_emergency_ceiling_uses_effective_budget_or_conservative_unknown_cap() {
    let mut counts = Vec::new();
    for (window, disclose) in [
        (200_000, true),
        (400_000, false),
        (400_000, true),
        (1_000_000, true),
    ] {
        let mut s = Seat::new("worker");
        s.meter_window = window;
        s.disclose_window = disclose;
        let t = s.first_turn(window * 62 / 100, "confirmed");
        s.grow(62, t + 1.0);
        s.grow(84, t + 2.0);
        let before = s.fires();
        s.grow(85, t + 3.0);
        let at_85 = s.fires();
        s.grow(90, t + 4.0);
        counts.push((before, at_85, s.fires()));
    }
    assert_eq!(counts, [(1, 2, 2), (1, 2, 2), (1, 1, 2), (1, 1, 2)]);
}

#[test]
fn row37_machine_claim_without_an_actionable_fire_cannot_escape_a_high_floor() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(70, t + 1.0);
    for optional_id in [None, Some("not-a-fire-id")] {
        let mut params = json!({"surface_id":s.target.id});
        if let Some(id) = optional_id {
            params["fire_id"] = json!(id);
        }
        let reply = s.rpc("surface.cycle_claim", params);
        assert_ne!(
            reply["result"]["claim"], "claimed",
            "machine claim escaped the high-floor veto: {reply}"
        );
        assert!(
            s.guard()["claim"].is_null(),
            "a refusal must not strand the cycle slot"
        );
    }
}

impl Seat {
    /// Recreate daemon and PTYs from the same private directory. Carry only the
    /// logical registration and real transcript on disk, never a guard or permit.
    pub(crate) fn reopen(&mut self, role: &str, same_binding: bool) {
        let sock = self.daemon.socket_path.clone();
        crate::state::test_stop_daemon(&self.daemon);
        self.daemon = Daemon::new(sock);
        self.target = self
            .daemon
            .get_surface(make_surface(&self.daemon, Some(role)))
            .unwrap();
        let head = self
            .daemon
            .get_surface(make_surface(&self.daemon, Some("master")))
            .unwrap();
        self.executor = head.pid;
        bind_caller(&self.daemon, head.pid, head.id);
        bind_caller(&self.daemon, self.target.pid, self.target.id);
        *self.target.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
        if !same_binding {
            self.transcript = self
                .transcript
                .with_file_name("00000000-0000-4000-8000-000000000003.jsonl");
            std::fs::write(&self.transcript, b"").unwrap();
        }
        *self.target.registered_transcript.lock().unwrap() =
            Some(self.transcript.display().to_string());
        *self.target.agent_session_id.lock().unwrap() = self
            .transcript
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_owned);
    }
}

#[test]
fn row37_role_line_recovery() {
    let s = Seat::new("worker");
    let path = cys::overrides::override_path("worker");
    assert!(path.starts_with(cys::pack::pack_dir()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    cys::atomic_write_json(&path, &json!({"params":{"context_clear_pct":60}})).unwrap();
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    s.grow(71, t + 2.0);
    let blocked = s.fires();
    let episode = s.guard()["floor"]["episode_id"].clone();
    cys::atomic_write_json(&path, &json!({"params":{"context_clear_pct":75}})).unwrap();
    assert_eq!(cys::overrides::context_clear_pct("worker"), Some(75));
    s.grow(73, t + 603.0);
    s.grow(79, t + 604.0);
    assert_eq!(blocked, 1, "ordinary growth was not held at the old line");
    assert!(!episode.is_null());
    assert_eq!(
        s.fires(),
        2,
        "a raised line did not restore eligible growth"
    );
    assert!(s.guard()["floor"]["episode_id"].is_null());

    // A later genuine low first reading is the other way to resolve an episode.
    drop(s);
    let mut other = Seat::new("worker");
    let t = other.first_turn(248_874, "confirmed");
    other.grow(62, t + 1.0);
    other.grow(90, t + 2.0);
    let fire = other.guard()["fire_id"].clone();
    let old = other.transcript.clone();
    other.transcript = old.with_file_name("00000000-0000-4000-8000-000000000003.jsonl");
    let t = other.complete(
        old,
        fire,
        220_000,
        "confirmed",
        |_, _| {},
        |s| s.report(220_000, &s.transcript),
    );
    let n = other.fires();
    other.grow(55, t + 606.0);
    other.grow(78, t + 607.0);
    assert_eq!(
        other.fires(),
        n + 1,
        "a subsequent low first reading closes the earlier high episode"
    );
    assert!(other.guard()["floor"]["episode_id"].is_null());
}

#[test]
fn row37_restart_from_real_unspent_record_recovers_only_the_same_episode() {
    let mut s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(62, t + 1.0);
    s.grow(90, t + 2.0);
    let episode = s.guard()["floor"]["episode_id"].clone();
    assert!(episode.is_string());
    let dir = crate::state::state_dir(&s.daemon.socket_path).join("context-floors/v1");
    let file = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .unwrap();
    let durable: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(durable["episode"], episode);
    assert_eq!(durable["spent"], false);
    s.reopen("worker", true);
    s.report_extra(
        372_000,
        &s.transcript,
        json!({"request_id":"req-new","turn_index":2}),
    );
    let status = s.guard();
    assert_eq!(status["floor"]["episode_id"], episode);
    assert_eq!(
        status["phase"], "awaiting",
        "unspent recoverable emergency was lost"
    );
    let fire = status["fire_id"].clone();
    assert_eq!(
        s.rpc(
            "surface.cycle_claim",
            json!({"surface_id":s.target.id,"fire_id":fire})
        )["result"]["claim"],
        "claimed"
    );
    assert!(s.commit_reserved());
    assert_eq!(
        s.rpc(
            "surface.cycle_claim",
            json!({"surface_id":s.target.id,"release":true})
        )["ok"],
        true
    );
    assert_ne!(
        s.rpc(
            "surface.cycle_claim",
            json!({"surface_id":s.target.id,"fire_id":fire})
        )["result"]["claim"],
        "claimed"
    );
}

#[test]
fn row37_final_writer_revocation_preserves_the_commit_boundary() {
    use crate::state::{run_writer_loop, InjectGuard, WriteReq};
    use std::sync::{atomic::AtomicBool, mpsc::sync_channel, Mutex};
    use std::time::Duration;
    struct Sink(Arc<Mutex<Vec<u8>>>, std::sync::mpsc::SyncSender<()>);
    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            let _ = self.1.try_send(());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    for revoke_before_commit in [true, false] {
        let s = Seat::new("worker");
        let t = s.first_turn(248_874, "confirmed");
        s.grow(62, t + 1.0);
        s.grow(90, t + 2.0);
        let fire = s.guard()["fire_id"].clone();
        assert_eq!(
            s.rpc(
                "surface.cycle_claim",
                json!({"surface_id":s.target.id,"fire_id":fire})
            )["result"]["claim"],
            "claimed"
        );
        let (entered, at_last_check) = sync_channel(1);
        let (resume, release) = sync_channel(1);
        let release = Mutex::new(release);
        let checks=std::sync::atomic::AtomicUsize::new(0);
        let guard = Arc::new(InjectGuard::new(
            None,
            s.target.output_gen.clone(),
            false,
            Some(Arc::new(move || {
                if checks.fetch_add(1,std::sync::atomic::Ordering::AcqRel)==0{return false;}
                let _ = entered.try_send(());
                release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .is_err()
            })),
        ));
        assert!(s
            .target
            .clear_floor
            .writer(&s.daemon, Some(s.executor), &guard));
        let extra = Arc::new(InjectGuard::new(
            None,
            s.target.output_gen.clone(),
            false,
            None,
        ));
        assert!(
            !s.target
                .clear_floor
                .writer(&s.daemon, Some(s.executor), &extra),
            "one grant authorized two writers"
        );
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let (wrote, first_byte) = sync_channel(1);
        let sink = Sink(bytes.clone(), wrote);
        let (tx, rx) = sync_channel(1);
        let writer =
            std::thread::spawn(move || run_writer_loop(sink, rx, Arc::new(AtomicBool::new(false))));
        tx.send(WriteReq::Inject {
            text: "R37".into(),
            cr_delay_ms: 0,
            clear_first: true,
            guard: Some(guard.clone()),
        })
        .unwrap();
        drop(tx);
        at_last_check.recv_timeout(Duration::from_secs(5)).unwrap();
        if revoke_before_commit {
            s.grow(89, t + 3.0);
        }
        resume.send(()).unwrap();
        if !revoke_before_commit {
            first_byte.recv_timeout(Duration::from_secs(5)).unwrap();
            s.grow(89, t + 3.0);
        }
        writer.join().unwrap();
        let observed = bytes.lock().unwrap().clone();
        if revoke_before_commit {
            assert!(observed.is_empty(), "revoked writer emitted {observed:?}");
        } else {
            assert_eq!(
                observed.windows(3).filter(|w| *w == b"R37").count(),
                1,
                "committed body: {observed:?}"
            );
        }
    }
}

#[test]
fn row37_expiry_legacy_late_fold_control() {
    for proof in ["unknown", "confirmed"] {
        let s = Seat::new("worker");
        let t = s.first_turn(248_874, proof);
        s.grow(62, t + 1.0);
        s.grow(77, t + 2.0);
        s.grow(59, t + 3.0);
        let before = s.fires();
        let expired = t + 86_401.0;
        ctx_guard_tick_at(&s.daemon, &s.target, expired);
        assert_eq!(s.fires(), before);
        s.grow(78, expired + 1.0);
        let after_first = s.fires();
        s.grow(84, expired + 2.0);
        assert_eq!(
            (after_first - before, s.fires() - before),
            (0, 1),
            "{proof}: post-compaction fold at 78 and next eligible clear at 84"
        );
    }
}

fn fix1_claim(seat: &Seat, fire: &Value) -> Value {
    seat.rpc(
        "surface.cycle_claim",
        json!({"surface_id":seat.target.id,"fire_id":fire}),
    )["result"]
        .clone()
}
fn fix1_release(seat: &Seat) {
    let result = seat.rpc(
        "surface.cycle_claim",
        json!({"surface_id":seat.target.id,"release":true}),
    );
    assert_eq!(result["result"]["claim"], "released", "{result}");
}
impl Seat {
    pub(crate) fn commit_reserved(&self) -> bool {
        fix1_writer_commit(self)
    }
}
fn fix1_writer_commit(seat: &Seat) -> bool {
    let guard = Arc::new(crate::state::InjectGuard::new(
        None,
        seat.target.output_gen.clone(),
        false,
        None,
    ));
    if !seat
        .target
        .clear_floor
        .writer(&seat.daemon, Some(seat.executor), &guard)
    {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    tx.send(crate::state::WriteReq::Inject {
        text: "/clear".into(),
        cr_delay_ms: 0,
        clear_first: true,
        guard: Some(guard),
    })
    .unwrap();
    drop(tx);
    let mut bytes = Vec::new();
    crate::state::run_writer_loop(
        &mut bytes,
        rx,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    bytes.windows(6).any(|part| part == b"/clear")
}
#[test]
fn row37_fix1_m1_zero_write_preflight_allows_verified_retry_after_restart() {
    let mut s = Seat::new("cso");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&s, &fire)["floor_emergency"], true);
    // The shipped emergency preflight (covered by the child-CLI test) bails
    // before send_text and Drop issues this exact release RPC.
    fix1_release(&s);
    assert_eq!(
        fix1_claim(&s, &fire)["claim"],
        "claimed",
        "known-zero preflight consumed the emergency"
    );
    s.reopen("cso", true);
    s.report(372_000, &s.transcript);
    let fire = s.guard()["fire_id"].clone();
    assert!(
        fire.is_string(),
        "restart between reservation and spend lost the opportunity"
    );
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    assert!(fix1_writer_commit(&s), "verified writer could not commit");
    fix1_release(&s);
    s.reopen("cso", true);
    s.report(372_000, &s.transcript);
    assert_eq!(s.guard()["floor"]["spent"], true);
    assert!(s.guard()["fire_id"].is_null());
}

#[test]
#[ignore = "paired serializer replay; ROW37_TEST_WIRE is written by the preceding CLI test"]
fn row37_fix1_m2_replay_shipped_statusline_at_daemon() {
    let cases: Value = serde_json::from_slice(
        &std::fs::read(std::env::var_os("ROW37_TEST_WIRE").expect("CLI wire evidence")).unwrap(),
    )
    .unwrap();
    for (index, message) in cases.as_array().unwrap().iter().enumerate() {
        let mut s = Seat::new("worker");
        s.meter_window = 1_000_000;
        s.disclose_window = false;
        let _ = s.capture(
            if index == 0 { 880_000 } else { 352_000 },
            "confirmed",
            |_, _| {},
            |s| {
                let mut packet = message.clone();
                packet["session_file"] = json!(s.transcript);
                packet["observed_at"] = json!(crate::state::now_epoch());
                assert_eq!(
                    usage_report(&s.daemon, s.target.id, packet, Some(s.target.pid))["ok"],
                    true
                );
            },
        );
        assert_eq!(s.guard()["floor"]["pct"], 88.0);
        // The later observation has no verified denominator. Its 90% native
        // reading stays authoritative even when the nominal token ratio conflicts.
        s.report_extra(
            360_000,
            &s.transcript,
            json!({"request_id":"later","turn_index":2,"ctx_pct":90.0,"effective_window":null}),
        );
        assert_eq!(
            s.guard()["fire_id"].is_string(),
            index == 0,
            "wrong emergency for shipped case {index}"
        );
    }
}

#[test]
fn row37_fix1_m4_line_change_cannot_reopen_spent_pressure() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    assert!(fix1_writer_commit(&s));
    fix1_release(&s);
    let path = cys::overrides::override_path("worker");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    cys::atomic_write_json(&path, &json!({"params":{"context_clear_pct":75}})).unwrap();
    s.grow(92, t + 2.0);
    assert_eq!(
        s.guard()["floor"]["spent"],
        true,
        "raising only the ordinary line erased the spent pressure episode"
    );
    cys::atomic_write_json(&path, &json!({"params":{"context_clear_pct":60}})).unwrap();
    s.grow(92, t + 3.0);
    assert!(
        s.guard()["fire_id"].is_null(),
        "unchanged pressure got a second emergency"
    );
    s.grow(85, t + 4.0);
    s.grow(90, t + 5.0);
    assert!(
        s.guard()["fire_id"].is_string(),
        "real relief must permit a later crossing"
    );
}

#[test]
fn row37_fix1_m5_replay_preserves_the_first_accepted_queue_receipt() {
    let s = Seat::new("worker");
    let original = std::cell::RefCell::new(Value::Null);
    s.capture(
        248_874,
        "confirmed",
        |_, end| {
            end["floor_reinjection"]["delivery"] = json!("queued");
            end["floor_reinjection"]["queue_entry_id"] = json!("settle-me");
            original.replace(end.clone());
        },
        |s| {
            let same = original.borrow().clone();
            assert_eq!(s.rpc("surface.quiesce", same.clone())["ok"], true);
            let mut replacement = same;
            replacement["floor_reinjection"]["delivery"] = json!("confirmed");
            let r = s.rpc("surface.quiesce", replacement);
            s.report(248_874, &s.transcript);
            assert!(
                s.guard()["floor"].is_null(),
                "conflict bypassed the queued delivery witness: {r}"
            );
            assert_eq!(r["ok"], false, "the conflicting completion was accepted");
            s.target
                .clear_floor
                .queue_delivered(&["settle-me".into()], crate::state::now_epoch());
            s.report(248_874, &s.transcript);
            assert_eq!(
                s.guard()["floor"]["fresh"],
                true,
                "conflict destroyed the original receipt"
            );
        },
    );
}

#[test]
fn row37_fix1_m6_elapsed_pressure_cannot_be_renewed_by_wall_clock() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed", "control: recent pressure");
    // Monotonic time advanced 61 seconds; the wall is still just after the
    // original sample (a backward adjustment). The 24h floor is still fresh.
    // 0156-FLOORDIP: asked where the bytes are written; the alert itself stands until a reading takes it back.
    s.target.clear_floor.fixture_age_reading(61.0, 0.0);
    assert!(!fix1_writer_commit(&s), "wall time revived expired pressure");
    s.target.clear_floor.fixture_age_reading(-61.0, 61.0);
    assert!(!fix1_writer_commit(&s), "the daemon's clock revived expired pressure");
    s.target.clear_floor.fixture_age_reading(0.0, -61.0);
    assert!(fix1_writer_commit(&s), "control: recent on both clocks");
    fix1_release(&s);
}

#[test]
fn row37_fix1_m1_journal_refusal_and_stop_at_first_native_call() {
    use crate::agent_write::{self as aw, AgentJob, PassThrough, Plan, WriterIo};
    use std::sync::atomic::{AtomicBool, Ordering};
    struct StopAtFirst {
        file: std::path::PathBuf,
        called: Arc<AtomicBool>,
        durable: Arc<AtomicBool>,
    }
    impl std::io::Write for StopAtFirst {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            self.called.store(true, Ordering::Release);
            let record: Value =
                serde_json::from_slice(&std::fs::read(&self.file).unwrap()).unwrap();
            self.durable
                .store(record["spent"] == true, Ordering::Release);
            panic!("controlled stop before accepting the first byte");
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    for fail_journal in [true, false] {
        let mut s = Seat::new("worker");
        let t = s.first_turn(248_874, "confirmed");
        s.grow(90, t + 1.0);
        let fire = s.guard()["fire_id"].clone();
        assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
        let g = Arc::new(crate::state::InjectGuard::new(
            None,
            s.target.output_gen.clone(),
            false,
            None,
        ));
        assert!(s.target.clear_floor.writer(&s.daemon, Some(s.executor), &g));
        let job = AgentJob {
            request: aw::Request::new(
                "native-boundary".into(),
                s.target.id,
                "test",
                "owned".into(),
            ),
            plan: Plan::raw("/clear"),
            proof: Arc::new(PassThrough),
            guard: Some(g),
            journal: fail_journal.then(|| {
                Arc::new(aw::UnavailableJournal("injected refusal".into())) as Arc<dyn aw::Journal>
            }),
            attempt: None,
            resume: None,
            settle: None,
            note_body: false,
            body_owner: None,
        };
        let dir = crate::state::state_dir(&s.daemon.socket_path).join("context-floors/v1");
        let file = std::fs::read_dir(dir)
            .unwrap()
            .map(|r| r.unwrap().path())
            .find(|p| p.extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let called = Arc::new(AtomicBool::new(false));
        let durable = Arc::new(AtomicBool::new(false));
        let mut sink = StopAtFirst {
            file,
            called: called.clone(),
            durable: durable.clone(),
        };
        let mut last = None;
        let mut io = WriterIo {
            sleep: &|_| {},
            last_program_write: &mut last,
            on_first_byte: &mut || {},
            on_body_written: &mut |_| {},
        };
        let _ = aw::execute(&mut sink, &job, &mut io);
        assert_eq!(called.load(Ordering::Acquire), !fail_journal);
        assert_eq!(durable.load(Ordering::Acquire), !fail_journal);
        s.reopen("worker", true);
        s.report(372_000, &s.transcript);
        assert_eq!(
            s.guard()["floor"]["spent"],
            !fail_journal,
            "journal failure must not spend, possible native write must stay spent"
        );
    }
}

#[test]
#[ignore = "paired with the shipped CLI statusline serializer"]
fn row37_fix1_m2_later_shipped_basis_resolves_first_transcript_request() {
    let cases: Value = serde_json::from_slice(
        &std::fs::read(std::env::var_os("ROW37_TEST_WIRE").unwrap()).unwrap(),
    )
    .unwrap();
    for (index, wire) in cases.as_array().unwrap().iter().enumerate() {
        let mut s = Seat::new("worker");
        s.meter_window = 1_000_000;
        s.disclose_window = false;
        s.capture(
            880_000,
            "confirmed",
            |_, _| {},
            |s| {
                let mut packet = wire.clone();
                packet["session_file"] = json!(s.transcript);
                packet["request_id"] = json!("later-turn");
                packet["turn_index"] = json!(2);
                packet["observed_at"] = json!(crate::state::now_epoch());
                assert_eq!(
                    usage_report(&s.daemon, s.target.id, packet, Some(s.target.pid))["ok"],
                    true
                );
            },
        );
        if index == 0 {
            assert_eq!(
                s.guard()["floor"]["source"],
                "transcript_fallback",
                "first request lost its corroborated same-session denominator"
            );
            assert_eq!(s.guard()["floor"]["effective_window"], 1_000_000);
        } else {
            assert!(
                s.guard()["floor"].is_null(),
                "conflicting advertised denominator certified a transcript floor"
            );
        }
    }
}

#[test]
fn row37_fix1_m1_failed_spend_storage_writes_zero_and_escalates() {
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    let store = crate::state::state_dir(&s.daemon.socket_path).join("context-floors/v1");
    std::fs::rename(&store, store.with_extension("saved")).unwrap();
    std::fs::write(
        &store,
        b"fixture: a regular file blocks directory replacement",
    )
    .unwrap();
    assert!(
        !s.commit_reserved(),
        "native bytes escaped failed spend persistence"
    );
    assert_eq!(s.guard()["floor"]["needs_supervision"], true);
    fix1_release(&s);
    assert_ne!(fix1_claim(&s, &fire)["claim"], "claimed");
}

#[cfg(unix)]
/// The next request of the shipped CLI for the two rigs below: the next client, then up to 5 s for its line. A client that
/// went without a word is passed over. None = the rig was told to stop.
fn rig_request(
    listener: &std::os::unix::net::UnixListener,
    stop: &std::sync::atomic::AtomicBool,
) -> Option<(std::os::unix::net::UnixStream, cys::Request)> {
    use std::io::BufRead;
    while !stop.load(std::sync::atomic::Ordering::Acquire) {
        let (stream, _) = match listener.accept() {
            Ok(pair) => pair,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            Err(e) => panic!("{e}"),
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(&stream)
            .read_line(&mut line)
            .unwrap();
        if !line.is_empty() {
            return Some((stream, serde_json::from_str(&line).unwrap()));
        }
    }
    None
}

/// A5963: the gate was red twice with WouldBlock (35) right after the accept: the CLI had connected and not written yet. On
/// the Mac an accepted stream inherits the non-blocking mode of its listener, and the 5 s of `rig_request` are no wait at all.
/// Read off the stream itself, without a clock: it blocks, and it blocks for 5 s. The client has written already.
#[cfg(unix)]
#[test]
fn row37_rig_waits_for_a_client_that_writes_late() {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    let sock = std::env::temp_dir().join(format!("r37-late-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut client = UnixStream::connect(&sock).unwrap(); // the accept below finds it at once
    client.write_all(b"{\"id\":1,\"method\":\"late\"}\n").unwrap();
    let (stream, req) = rig_request(&listener, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    std::fs::remove_file(&sock).unwrap();
    assert_eq!(req.method, "late");
    let flags = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0 && flags & libc::O_NONBLOCK == 0, "the rig does not wait for a client that writes late: flags {flags:#x}");
    assert_eq!(stream.read_timeout().unwrap(), Some(std::time::Duration::from_secs(5)));
}

#[cfg(unix)]
#[test]
#[ignore = "requires ROW37_TEST_CLI built from the pinned worktree"]
fn row37_fix1_m1_cli_preflight_releases_the_real_daemon_reservation() {
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    let s = Seat::new("worker");
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let fire = s.guard()["fire_id"].clone();
    let sock = std::env::temp_dir().join(format!("floor-preflight-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let server = {
        let daemon = s.daemon.clone();
        let stop = stop.clone();
        let seen = seen.clone();
        let caller = s.executor;
        std::thread::spawn(move || {
            while let Some((mut stream, req)) = rig_request(&listener, &stop) {
                let method = req.method.clone();
                let release = req.params["release"] == true;
                let Reply::Single(r) = dispatch(&daemon, req, Some(caller)) else {
                    panic!("unexpected stream method {method}")
                };
                seen.lock().unwrap().push((method, release));
                writeln!(stream, "{r}").unwrap();
            }
        })
    };
    let out = std::process::Command::new(std::env::var_os("ROW37_TEST_CLI").unwrap())
        .args([
            "--socket",
            sock.to_str().unwrap(),
            "cycle-agent",
            "--surface",
            &cys::surface_ref(s.target.id),
            "--fire",
            fire.as_str().unwrap(),
            "--clear-cmd",
            "/clear",
            "--force-no-verify",
        ])
        .env("CYS_SOCKET", &sock)
        .env("CYS_NO_AUTOSTART", "1")
        .output()
        .unwrap();
    stop.store(true, Ordering::Release);
    server.join().unwrap();
    std::fs::remove_file(&sock).unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("emergency clear requires a verified save"),
        "{stderr}"
    );
    let calls = seen.lock().unwrap();
    assert!(calls.contains(&("surface.cycle_claim".into(), true)));
    assert!(!calls.iter().any(|(m, _)| m == "surface.send_text"));
    assert_eq!(fix1_claim(&s, &fire)["claim"], "claimed");
    assert!(s.commit_reserved());
}

#[test]
fn row37_fix1_m1_expired_prewrite_reservation_cannot_hold_the_next_claim() {
    for use_tick in [false, true] {
        let seat = Seat::new("worker");
        let t = seat.first_turn(248_874, "confirmed");
        seat.grow(90, t + 1.0);
        let fire = seat.guard()["fire_id"].clone();
        assert_eq!(fix1_claim(&seat, &fire)["claim"], "claimed");
        let queued = Arc::new(crate::state::InjectGuard::new(None, seat.target.output_gen.clone(), false, None));
        assert!(seat.target.clear_floor.writer(&seat.daemon, Some(seat.executor), &queued));
        seat.target.cycle_claim.lock().unwrap().as_mut().unwrap().mono -= crate::state::CYCLE_CLAIM_MAX_SECS + 1.0;
        if use_tick {ctx_guard_tick_at(&seat.daemon, &seat.target, ctx_guard_now(&seat.daemon));}
        assert_eq!(fix1_claim(&seat, &fire)["claim"], "claimed", "expired reservation kept its writer");
        assert!(!queued.claim_for_write(), "expired holder still has first-byte authority");
        assert!(seat.commit_reserved());
    }
}

fn spend_seat() -> (Seat, Value) {
    let seat = Seat::new("worker");
    let t = seat.first_turn(248_874, "confirmed");
    seat.grow(90, t + 1.0);
    let fire = seat.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&seat, &fire)["claim"], "claimed");
    (seat, fire)
}
fn spend_guard(
    s: &Seat,
    probe: Option<crate::state::SafetyProbe>,
) -> Arc<crate::state::InjectGuard> {
    let g = Arc::new(crate::state::InjectGuard::new(
        Some(
            s.target
                .output_gen
                .load(std::sync::atomic::Ordering::Acquire),
        ),
        s.target.output_gen.clone(),
        false,
        probe,
    ));
    assert!(s.target.clear_floor.writer(&s.daemon, Some(s.executor), &g));
    g
}
fn spend_job(s: &Seat, g: Arc<crate::state::InjectGuard>) -> crate::agent_write::AgentJob {
    use crate::agent_write as aw;
    aw::AgentJob {
        request: aw::Request::new("spend".into(), s.target.id, "test", "digest".into()),
        plan: aw::Plan::raw("/clear"),
        proof: Arc::new(aw::PassThrough),
        guard: Some(g),
        journal: None,
        attempt: None,
        resume: None,
        settle: None,
        note_body: false,
        body_owner: None,
    }
}
fn spend_run(req: crate::state::WriteReq) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    tx.send(req).unwrap();
    drop(tx);
    let mut bytes = Vec::new();
    crate::state::run_writer_loop(
        &mut bytes,
        rx,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    bytes
}
#[test]
fn row37_spend_storage_wait_rechecks_both_paths_and_refunds() {
    use crate::agent_write::{Phase, Proof};
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Receiver(Arc<AtomicBool>);
    impl Proof for Receiver {
        fn admit(&self) -> Result<(), crate::receiver::ProofLoss> {
            if self.0.load(Ordering::Acquire) {
                Err(crate::receiver::ProofLoss::AgentDead)
            } else {
                Ok(())
            }
        }
        fn recheck(&self, _: Phase) -> Result<(), crate::receiver::ProofLoss> {
            self.admit()
        }
    }
    let mut failures = Vec::new();
    for (typed, change) in [
        (true, "draft"),
        (false, "draft"),
        (true, "modal"),
        (false, "modal"),
        (true, "receiver"),
        (false, "receiver"),
        (true, "cancel"),
        (true, "control"),
        (false, "control"),
    ] {
        let (s, fire) = spend_seat();
        let moved = Arc::new(AtomicBool::new(false));
        let seat = s.target.clone();
        let gate = moved.clone();
        let g = spend_guard(
            &s,
            Some(Arc::new(move || {
                seat.pending_input.lock().unwrap().human != 0
                    || (gate.load(Ordering::Acquire)
                        && (change == "modal" || (!typed && change == "receiver")))
            })),
        );
        let mut job = spend_job(&s, g.clone());
        let pid = s.executor;
        let req = job.request.clone();
        job.proof = Arc::new(Receiver(moved.clone()));
        let seat = s.target.clone();
        let observed = Arc::new(AtomicBool::new(false));
        let marker = observed.clone();
        let (at_store, observed_store) = std::sync::mpsc::sync_channel(0);
        let (changed, release) = std::sync::mpsc::sync_channel(0);
        *s.target.clear_floor.after_spend_sync.lock().unwrap() = Some(Box::new(move || {
            at_store.send(()).unwrap();
            release
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("mutation while storage holds the writer");
        }));
        let actor = std::thread::spawn(move || {
            observed_store
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("writer reached actual synced prewrite");
            assert_eq!(
                spend_run(crate::state::WriteReq::Data(b"independent".to_vec())),
                b"independent"
            );
            match change {
                "draft" => {
                    seat.apply_pending_input(b"my draft", crate::governance::InputOrigin::Human);
                }
                "modal" | "receiver" => moved.store(true, Ordering::Release),
                "cancel" => req.cancel(),
                _ => {}
            }
            marker.store(true, Ordering::Release);
            changed.send(()).unwrap();
        });
        let bytes = if typed {
            spend_run(crate::state::WriteReq::Agent(Box::new(job)))
        } else {
            spend_run(crate::state::WriteReq::Inject {
                text: "/clear".into(),
                clear_first: true,
                cr_delay_ms: 0,
                guard: Some(g),
            })
        };
        actor.join().unwrap();
        assert!(observed.load(Ordering::Acquire), "no storage cut");
        let spent = s.guard()["floor"]["spent"] == true;
        if change == "control" {
            assert!(spent && bytes.windows(6).filter(|part| *part == b"/clear").count() == 1);
        } else {
            let retry = fix1_claim(&s, &fire);
            if !bytes.is_empty() || spent || retry["claim"] != "claimed" {
                failures.push((typed, change, bytes.len(), spent, retry));
            }
            if change == "draft" {
                assert_eq!(s.target.pending_input.lock().unwrap().human, 8);
            }
        }
        let _ = pid;
    }
    assert!(
        failures.is_empty(),
        "post-persistence safety/compensation failures: {failures:?}"
    );
}

#[test]
fn row37_spend_journal_then_retry_without_restart_or_new_fire() {
    use crate::agent_write::UnavailableJournal;
    let (s, fire) = spend_seat();
    let on = s.rpc(
        "surface.quiesce",
        json!({"surface_id":s.target.id,"on":true,"bind_owner":true}),
    );
    assert_eq!(on["ok"], true);
    let g = spend_guard(&s, None);
    let mut failed = spend_job(&s, g.clone());
    failed.journal = Some(Arc::new(UnavailableJournal(
        "blocked fixture journal".into(),
    )));
    assert!(spend_run(crate::state::WriteReq::Agent(Box::new(failed))).is_empty());
    assert_eq!(s.guard()["floor"]["spent"], false);
    // Exactly the client's second send: same pid, same still-held claim,
    // new writer attempt, without an intervening claim or daemon restart.
    let next = Arc::new(crate::state::InjectGuard::new(
        None,
        s.target.output_gen.clone(),
        false,
        None,
    ));
    assert!(
        s.target
            .clear_floor
            .writer(&s.daemon, Some(s.executor), &next),
        "journal zero stranded fire {fire} in the previous writer"
    );
    g.abort_if_pending();
    assert_eq!(
        spend_run(crate::state::WriteReq::Agent(Box::new(spend_job(&s, next)))),
        b"/clear"
    );
    let mut late = spend_job(&s, g);
    late.journal = Some(Arc::new(UnavailableJournal(
        "late terminal from the first writer".into(),
    )));
    assert!(spend_run(crate::state::WriteReq::Agent(Box::new(late))).is_empty());
    assert_eq!(
        s.guard()["floor"]["spent"],
        true,
        "a stale zero refunded the later spend"
    );
}

#[test]
fn row37_spend_live_orphan_and_timeout_preserve_only_proven_zero() {
    let mut observations = Vec::new();
    for cause in ["owner_exited", "cycling_timeout", "quiesce_off"] {
        for entered in [false, true] {
            let (mut s, fire) = spend_seat();
            assert_eq!(
                s.rpc(
                    "surface.quiesce",
                    json!({"surface_id":s.target.id,"on":true,"bind_owner":true})
                )["ok"],
                true
            );
            let g = spend_guard(&s, None);
            if entered {
                assert_eq!(
                    spend_run(crate::state::WriteReq::Agent(Box::new(spend_job(
                        &s,
                        g.clone()
                    )))),
                    b"/clear"
                );
            }
            match cause {
                "owner_exited" => {
                    // End the actual isolated executor; keep its daemon and target alive.
                    let executor=s.daemon.surfaces.lock().unwrap().values().find(|x|x.pid==s.executor).unwrap().clone();
                    {let mut child=executor.child.lock().unwrap();child.kill().unwrap();let _=child.wait();}
                    assert!(!crate::state::pid_alive(s.executor));
                    assert!(
                        crate::governance::effective_quiescing_since(&s.daemon, &s.target)
                            .is_none()
                    );
                }
                "cycling_timeout" => {
                    let now = ctx_guard_now(&s.daemon);
                    if let crate::usage::clear_guard::Phase::Cycling { since } =
                        &mut s.target.ctx_loop_guard.lock().unwrap().phase
                    {
                        *since = now - 661.0;
                    } else {
                        panic!("not cycling")
                    }
                    ctx_guard_tick_at(&s.daemon, &s.target, now);
                }
                _ => {
                    s.rpc(
                        "surface.quiesce",
                        json!({"surface_id":s.target.id,"on":false,"outcome":"unknown"}),
                    );
                }
            }
            if !entered {
                let bytes = spend_run(crate::state::WriteReq::Agent(Box::new(spend_job(&s, g))));
                if !bytes.is_empty() {
                    observations.push((cause, entered, "late bytes".to_string()));
                }
            }
            if cause == "quiesce_off" {
                fix1_release(&s);
            } else {
                let replacement=s.daemon.get_surface(make_surface(&s.daemon,Some("worker-2"))).unwrap();
                s.executor=replacement.pid;bind_caller(&s.daemon,s.executor,replacement.id);
            }
            // The orphan/timeout resolver must not need the vanished CLI to release.
            let retry = fix1_claim(&s, &fire);
            if (retry["claim"] == "claimed") == entered {
                observations.push((cause, entered, format!("claim: {retry}")));
            }
        }
    }
    assert!(
        observations.is_empty(),
        "live resolution lost or reopened an emergency: {observations:?}"
    );
}

/// The child is the built CLI. The provider save, verifier and post-clear session
/// observation are fixtures. Claim, quiesce, both native clear requests, journal
/// settlement and claim release go through the same real daemon.
#[cfg(unix)]
#[test]
#[ignore = "requires the exact native CLI in ROW37_TEST_CLI"]
fn row37_spend_shipped_cli_journal_retry_same_fire() {
    let (rcs, claims, replies, err) = shipped_cli(FirstClear::JournalFails, &["--verifier", "cycle-verifier"], 1);
    assert_eq!(claims.len(), 1);
    assert_eq!(replies.len(), 2, "expected exact real journal retry: {replies:?} {err}");
    assert_eq!(replies[0]["error"]["code"], cys::ERR_JOURNAL_UNAVAILABLE);
    assert_eq!(replies[1]["ok"], true, "second native attempt failed: {replies:?}");
    assert_eq!(rcs, [0], "{err}");
}

/// 0156-FLOORDIP F1, the real way: the alert's own words, the command of the CSO's sheet for a worker, a clear.
#[cfg(unix)]
#[test]
#[ignore = "requires the exact native CLI in ROW37_TEST_CLI"]
fn floordip_shipped_cli_the_alerts_own_words_lead_to_a_clear() {
    let (rcs, claims, replies, err) = shipped_cli(FirstClear::Goes, &[], 1);
    assert_eq!((rcs, claims.len(), replies.len()), (vec![0], 1, 1), "{replies:?} {err}");
    assert_eq!(replies[0]["ok"], true, "{replies:?}");
}

/// The same with a reading too old at the writer: not done (88, the one result a second try is allowed after), and the
/// same command with the same alert leads to the clear.
#[cfg(unix)]
#[test]
#[ignore = "requires the exact native CLI in ROW37_TEST_CLI"]
fn floordip_shipped_cli_a_veto_at_the_writer_leaves_the_alert_usable() {
    let (rcs, claims, replies, err) = shipped_cli(FirstClear::ReadingTooOld, &[], 2);
    assert_eq!(replies[0]["error"]["code"], "context_floor_held", "{replies:?} {err}");
    assert_eq!((rcs, claims.len(), replies.len()), (vec![88, 0], 2, 2), "{replies:?} {err}");
    assert_eq!(replies[1]["ok"], true, "{replies:?}");
}

#[cfg(unix)]
#[derive(Clone, Copy, PartialEq)]
enum FirstClear {
    Goes,
    JournalFails,
    ReadingTooOld,
}

/// A worker at its ceiling and the built program, `runs` times with the words of the alert: its exit codes, the fire ids it
/// claimed, the answers to its clears and what it said.
#[cfg(unix)]
fn shipped_cli(first: FirstClear, more: &[&str], runs: usize) -> (Vec<i32>, Vec<Value>, Vec<Value>, String) {
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    let s = Seat::new("worker");
    let dir = crate::state::state_dir(&s.daemon.socket_path);
    let save = dir.join("worker-save.md");
    std::fs::write(&save, b"old").unwrap();
    let pack = cys::pack::pack_dir();
    std::fs::create_dir_all(pack.join("directives")).unwrap();
    let (_, agents) = cys::pack::PACK_ALL.iter().find(|(name, _)| *name == "agents.json").unwrap();
    std::fs::write(pack.join("agents.json"), agents).unwrap();
    for name in [
        "WORKER_DIRECTIVE.md",
        "RSI_LEARNING_DIRECTIVE.md",
        "ABSOLUTE_RULES.md",
    ] {
        std::fs::write(pack.join("directives").join(name), "fixture").unwrap();
    }
    let t = s.first_turn(248_874, "confirmed");
    s.grow(90, t + 1.0);
    let alert = threshold_events(&s.daemon, s.target.id).pop().unwrap()["payload"].clone();
    let (role, fire) = (alert["role"].as_str().unwrap().to_string(), alert["fire_id"].clone());
    assert!(fire.is_string());
    let verifier = more.contains(&"--verifier");
    let sock = std::env::temp_dir().join(format!("r37-{}-{}.sock", first as u8, std::process::id()));
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let server = {
        let daemon = s.daemon.clone();
        let target = s.target.clone();
        let caller = s.executor;
        let stop = stop.clone();
        let save = save.clone();
        std::thread::spawn(move || {
            let mut clear_replies = Vec::new();
            let mut completed = false;
            let mut last_verify = false;
            let mut saves = 0;
            let journal = dir.join(crate::state::WRITER_JOURNAL_FILE);
            let mut claim_ids = Vec::new();
            while let Some((mut stream, req)) = rig_request(&listener, &stop) {
                let id = req.id.clone();
                let ok = |v| cys::ok_response(&id, v);
                let response = match req.method.as_str() {
                    "system.resolve_role" => ok(json!({"surface_id":if req.params["role"] == "worker" {target.id} else {877}})),
                    "surface.list" => ok(
                        json!({"surfaces":[{"surface_id":target.id,"role":"worker","agent":"claude","exited":false,
                        "cwd":dir,"live_cwd":dir,"awakened_at":1.0,"usage":{"source":"statusline","session_file":if completed {"S2"}else{"S1"}}}]}),
                    ),
                    "feed.push" => ok(json!({"request_id":"verify-one"})),
                    "feed.list" => ok(
                        json!({"items":[{"request_id":"verify-one","status":"resolved","decision":"allow","resolver_surface":877}]}),
                    ),
                    "surface.inject_lock" => ok(json!({"lock":"locked"})),
                    "surface.read_text" => ok(
                        json!({"quiet_secs":10,"line_count":40,"text":cys::first_run_gates::fixtures::LIVE_TUI_AT_PROMPT,
                        "composer":{"verdict":"empty","before_cursor_empty":true,"human_bytes":0,"pending_bytes":0,"modal":false,
                        "input_gen":target.input_gen.load(Ordering::Acquire),"output_gen":target.output_gen.load(Ordering::Acquire)}}),
                    ),
                    "surface.send_text" if req.params["clear_first"] != true => {
                        if req.params["surface_id"] == 877 {
                            last_verify = true;
                        } else if !completed {
                            saves += 1;
                            std::fs::write(&save, format!("verified save {saves}")).unwrap();
                        }
                        ok(json!({}))
                    }
                    "surface.send_text" => {
                        assert_eq!(last_verify, verifier, "clear before verifier handshake, or a handshake nobody asked for");
                        let fault = clear_replies.is_empty().then_some(first);
                        if fault == Some(FirstClear::JournalFails) {
                            *daemon.writer_journal.lock().unwrap() = None;
                            std::fs::create_dir(&journal).unwrap();
                        }
                        let age = if fault == Some(FirstClear::ReadingTooOld) { 61.0 } else { 0.0 };
                        target.clear_floor.fixture_age_reading(age, age);
                        let Reply::Single(result) = dispatch(&daemon, req, Some(caller)) else {
                            panic!("direct reply")
                        };
                        if fault == Some(FirstClear::JournalFails) {
                            std::fs::remove_dir(&journal).unwrap();
                        }
                        target.clear_floor.fixture_age_reading_if_any(-age);
                        completed = result["ok"] == true;
                        clear_replies.push(result.clone());
                        result
                    }
                    "surface.cycle_claim" | "surface.quiesce" => {
                        if req.method == "surface.cycle_claim" && req.params["release"] != true {
                            claim_ids.push(req.params["fire_id"].clone());
                        }
                        let Reply::Single(result) = dispatch(&daemon, req, Some(caller)) else {
                            panic!("single reply")
                        };
                        result
                    }
                    _ => ok(json!({})),
                };
                writeln!(stream, "{response}").unwrap();
            }
            (claim_ids, clear_replies)
        })
    };
    s.target
        .parser
        .lock()
        .unwrap()
        .process("\x1b[2J\x1b[H❯ ".as_bytes());
    *s.target.receiver_proof.lock().unwrap() = Some(Arc::new(crate::agent_write::PassThrough));
    let (mut rcs, mut said) = (Vec::new(), String::new());
    for _ in 0..runs {
        let out = std::process::Command::new(std::env::var_os("ROW37_TEST_CLI").unwrap())
            .args(["--socket", sock.to_str().unwrap(), "cycle-agent", "--role", &role, "--fire", fire.as_str().unwrap()])
            .args(["--save-file", save.to_str().unwrap(), "--timeout", "25"])
            .args(more)
            .env("CYS_SOCKET", &sock)
            .env("CYS_NO_AUTOSTART", "1")
            .env("CYS_SURFACE_ID", "surface:876")
            .output()
            .unwrap();
        rcs.push(out.status.code().unwrap_or(-1));
        said.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    stop.store(true, Ordering::Release);
    let (claims, replies) = server.join().unwrap();
    std::fs::remove_file(sock).unwrap();
    assert!(claims.iter().all(|c| *c == fire), "{claims:?}");
    (rcs, claims, replies, said)
}

/// FIX2 (R1, no durable compensation): proof lost after the spend sync but before native
/// entry releases the reservation in memory. No storage runs, so unavailable storage cannot
/// strand the fire; the next attempt stores its own spend.
#[test]
fn row37_spend_zero_before_entry_releases_the_reservation_without_storage() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (seat, fire) = spend_seat();
    let lost = Arc::new(AtomicBool::new(false));
    let probe = lost.clone();
    let g = spend_guard(&seat, Some(Arc::new(move || probe.load(Ordering::Acquire))));
    let root = crate::state::state_dir(&seat.daemon.socket_path).join("context-floors/v1");
    let path = root.clone();
    *seat.target.clear_floor.after_spend_sync.lock().unwrap() = Some(Box::new(move || {
        std::fs::rename(&path, path.with_extension("saved")).unwrap();
        std::fs::write(&path, b"storage unavailable").unwrap();
        lost.store(true, Ordering::Release);
    }));
    let bytes = spend_run(crate::state::WriteReq::Agent(Box::new(spend_job(&seat, g))));
    assert!(
        bytes.is_empty(),
        "loss during storage reached native writer"
    );
    let observed = seat.guard();
    assert_eq!(observed["floor"]["spent"], false, "a zero before native entry kept the spend");
    assert_eq!(observed["floor"]["needs_supervision"], false, "{observed}");
    fix1_release(&seat);
    assert_eq!(fix1_claim(&seat, &fire)["claim"], "claimed", "the same fire needs no storage to stay usable");
    std::fs::remove_file(&root).unwrap();
    std::fs::rename(root.with_extension("saved"), &root).unwrap();
    assert!(seat.commit_reserved());
}

#[test]
fn row37_spend_restart_at_prewrite_and_compensation_boundaries() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for cut in [
        "reserved",
        "handed",
        "persisted_before_native",
        "zero_before_entry",
        "effect",
    ] {
        let (mut s, _) = spend_seat();
        let dir = crate::state::state_dir(&s.daemon.socket_path).join("context-floors/v1");
        let record = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .unwrap();
        let at_cut = Arc::new(std::sync::Mutex::new(None::<Vec<u8>>));
        if cut != "reserved" {
            let loss = Arc::new(AtomicBool::new(false));
            let observed = loss.clone();
            let g = spend_guard(&s, Some(Arc::new(move || observed.load(Ordering::Acquire))));
            if cut != "handed" {
                let save = at_cut.clone();
                let path = record.clone();
                *s.target.clear_floor.after_spend_sync.lock().unwrap() =
                    Some(Box::new(move || {
                        if cut == "persisted_before_native" {
                            *save.lock().unwrap() = Some(std::fs::read(&path).unwrap());
                        }
                        if cut != "effect" {
                            loss.store(true, Ordering::Release);
                        }
                    }));
                let bytes = spend_run(crate::state::WriteReq::Agent(Box::new(spend_job(&s, g))));
                assert_eq!(bytes.is_empty(), cut != "effect", "write ledger at {cut}");
            }
        }
        let image = at_cut
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| std::fs::read(&record).unwrap());
        std::fs::write(&record, image).unwrap();
        s.reopen("worker", true);
        s.report(372_000, &s.transcript);
        // FIX2: a zero before native entry releases the spend in memory only, so a restart
        // that loads the stored image stays closed (the conservative side).
        let closed = matches!(cut, "effect" | "persisted_before_native" | "zero_before_entry");
        assert_eq!(s.guard()["floor"]["spent"], closed, "restart at {cut}");
        assert_eq!(s.guard()["fire_id"].is_string(), !closed, "offer at {cut}");
    }
}

#[test]
fn row37_spend_deferred_end_cannot_confirm_or_resolve_the_next_writer() {
    use std::sync::{mpsc,atomic::AtomicBool};
    struct Cut { entered:mpsc::SyncSender<()>, release:mpsc::Receiver<()> }
    impl std::io::Write for Cut {
        fn write(&mut self,_:&[u8])->std::io::Result<usize>{
            self.entered.send(()).unwrap();
            self.release.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            Err(std::io::Error::other("native definitively refused all bytes"))
        }
        fn flush(&mut self)->std::io::Result<()>{Ok(())}
    }
    let (seat,fire,_,t)=fix_seat();
    let marker=|on,outcome:&str|seat.rpc("surface.quiesce",json!({"surface_id":seat.target.id,"on":on,
        "bind_owner":true,"outcome":outcome}));
    assert_eq!(marker(true,"")["ok"],true);
    let guard=spend_guard(&seat,None);
    let (entered,at_native)=mpsc::sync_channel(0);
    let (release,wait)=mpsc::sync_channel(0);
    let (tx,rx)=mpsc::sync_channel(1);
    tx.send(crate::state::WriteReq::Agent(Box::new(spend_job(&seat,guard)))).unwrap();
    drop(tx);
    let writer=std::thread::spawn(move||crate::state::run_writer_loop(Cut{entered,release:wait},rx,Arc::new(AtomicBool::new(false))));
    at_native.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(marker(false,"unknown")["ok"],true);
    assert_eq!(seat.guard()["floor"]["spent"],true,"in-flight native effect must remain closed");
    release.send(()).unwrap();writer.join().unwrap();
    // FIX2 (R2): A's zero after native entry keeps the spend; measured relief and a new
    // crossing give writer B its own fire.
    assert_eq!(seat.guard()["floor"]["spent"],true,"a zero after native entry released the spend");
    assert_ne!(fix1_claim(&seat,&fire)["claim"],"claimed","a zero after native entry reopened A's fire");
    seat.grow(80,t+2.0);
    seat.grow(90,t+3.0);
    let next=seat.guard()["fire_id"].clone();
    assert!(next.is_string() && next!=fire,"no new fire after relief: {next}");
    assert_eq!(fix1_claim(&seat,&next)["claim"],"claimed");
    assert_eq!(marker(true,"")["ok"],true);
    assert!(seat.commit_reserved());
    ctx_guard_tick_at(&seat.daemon,&seat.target,ctx_guard_now(&seat.daemon));
    assert_eq!(seat.guard()["phase"],"cycling","A's deferred Unknown consumed B's verified cycle");
    assert_eq!(marker(false,"cleared")["ok"],true);
    assert_ne!(seat.guard()["phase"],"cycling");
}

// FIX (head ruling HEAD-RULING-ROW37-SPEND-READ-FIX-668-659, 662 M1): retirement of
// an emergency fire while its exact first native call is held. The native sink blocks
// inside the first write until the test releases it with a definitive zero or an effect.
struct FixHeldCall {
    entered: Option<std::sync::mpsc::SyncSender<()>>,
    release: std::sync::mpsc::Receiver<()>,
    effect: bool,
}
impl std::io::Write for FixHeldCall {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if let Some(entered) = self.entered.take() {
            entered.send(()).unwrap();
            self.release.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        }
        if self.effect {
            Ok(b.len())
        } else {
            Err(std::io::Error::other("native definitively refused all bytes"))
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn fix_seat() -> (Seat, Value, u64, f64) {
    let seat = Seat::new("worker");
    let t = seat.first_turn(248_874, "confirmed");
    seat.grow(90, t + 1.0);
    let fire = seat.guard()["fire_id"].clone();
    let seq = seat.target.ctx_loop_guard.lock().unwrap().fire.expect("emergency fire").seq;
    assert_eq!(fix1_claim(&seat, &fire)["claim"], "claimed");
    (seat, fire, seq, t + 1.0)
}
fn fix_hold_first_call(
    seat: &Seat,
    effect: bool,
    quiesce: bool,
) -> (std::sync::mpsc::SyncSender<()>, std::thread::JoinHandle<()>, u64) {
    use std::sync::{atomic::AtomicBool, mpsc};
    if quiesce {
        let on = seat.rpc(
            "surface.quiesce",
            json!({"surface_id":seat.target.id,"on":true,"bind_owner":true}),
        );
        assert_eq!(on["ok"], true, "{on}");
    }
    let guard = spend_guard(seat, None);
    let (entered, at_native) = mpsc::sync_channel(0);
    let (release, wait) = mpsc::sync_channel(0);
    let (tx, rx) = mpsc::sync_channel(1);
    tx.send(crate::state::WriteReq::Agent(Box::new(spend_job(seat, guard))))
        .unwrap();
    drop(tx);
    let sink = FixHeldCall { entered: Some(entered), release: wait, effect };
    let writer = std::thread::spawn(move || {
        crate::state::run_writer_loop(sink, rx, Arc::new(AtomicBool::new(false)))
    });
    at_native
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the first native call was not entered");
    let generation = match seat.target.clear_floor.first_call.resolution() {
        crate::state::EmergencyResolution::InFlight(g) => g,
        _ => panic!("held first call is not in flight"),
    };
    (release, writer, generation)
}
fn fix_eligibility(line: u8) {
    let path = cys::overrides::override_path("worker");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    cys::atomic_write_json(&path, &json!({"params":{"context_clear_pct":line}})).unwrap();
}
fn fix_retire(seat: &Seat, cause: &str, t: f64) {
    if cause == "below_ceiling" {
        // 662's cut: a verified report below the ceiling but above relief.
        seat.grow(87, t);
    } else {
        // Floor eligibility changes: the ordinary line moves above the floor.
        fix_eligibility(75);
        seat.target
            .clear_floor
            .refresh(&seat.daemon, &seat.target, ctx_guard_now(&seat.daemon));
    }
}
fn fix_resolved(seat: &Seat) -> u64 {
    seat.target.ctx_loop_guard.lock().unwrap().resolved_through
}

#[test]
fn row37_fix_s1_retirement_during_held_first_call_settles_the_exact_attempt() {
    let mut observations = Vec::new();
    for cause in ["below_ceiling", "eligibility", "timeout_then_below_ceiling"] {
        for effect in [false, true] {
            let case = format!("{cause}/{}", if effect { "effect" } else { "zero" });
            let (seat, fire, seq, t) = fix_seat();
            let timeout = cause == "timeout_then_below_ceiling";
            let (release, writer, generation) = fix_hold_first_call(&seat, effect, timeout);
            if timeout {
                // The cycle marker outlives its bound first: the end is deferred to the
                // held attempt's terminal, then the floor withdraws the offer.
                if let crate::usage::clear_guard::Phase::Cycling { since } =
                    &mut seat.target.ctx_loop_guard.lock().unwrap().phase
                {
                    *since = t + 0.5 - 661.0;
                } else {
                    panic!("not cycling")
                }
                ctx_guard_tick_at(&seat.daemon, &seat.target, t + 0.5);
            }
            let fires = seat.fires();
            fix_retire(&seat, if timeout { "below_ceiling" } else { cause }, t + 1.0);
            // Policy withdrawal hides the offer at once; the exact attempt stays attached.
            {
                let g = seat.target.ctx_loop_guard.lock().unwrap();
                if g.resolved_through >= seq || g.fire.is_none_or(|f| f.seq != seq) {
                    observations.push(format!(
                        "{case}: fire {seq} disposed while its first native call was held (resolved_through {})",
                        g.resolved_through
                    ));
                }
                if !g.stale(seq) {
                    observations.push(format!("{case}: withdrawn fire still offered to executors"));
                }
            }
            if seat.guard()["fire_id"] == fire {
                observations.push(format!("{case}: withdrawn fire still visible"));
            }
            // A further report while held must not offer any clear.
            seat.grow(88, t + 2.0);
            if seat.fires() != fires {
                observations.push(format!("{case}: a clear was offered while the first call had no terminal"));
            }
            if !matches!(seat.target.clear_floor.first_call.resolution(),
                crate::state::EmergencyResolution::InFlight(g) if g == generation)
            {
                observations.push(format!("{case}: the held attempt lost its latch"));
            }
            release.send(()).unwrap();
            writer.join().unwrap();
            ctx_guard_tick_at(&seat.daemon, &seat.target, t + 3.0);
            if fix_resolved(&seat) < seq {
                observations.push(format!("{case}: terminal did not settle fire {seq}"));
            }
            // FIX2 (R2): after native entry a zero keeps the spend like an effect.
            let spent = seat.guard()["floor"]["spent"] == true;
            if !spent {
                observations.push(format!("{case}: spent={spent} after the terminal"));
            }
            if fix1_claim(&seat, &fire)["claim"] == "claimed" {
                observations.push(format!("{case}: the withdrawn fire became claimable"));
            }
            // Only measured relief reopens the seat, for a zero and an effect alike.
            if cause == "eligibility" {
                fix_eligibility(60);
            } else {
                seat.grow(85, t + 4.0);
            }
            seat.grow(90, t + 5.0);
            let next = seat.guard()["fire_id"].clone();
            if cause == "eligibility" {
                if next.is_string() {
                    observations.push(format!("{case}: entered attempt reopened without relief"));
                }
            } else if !next.is_string() || next == fire {
                observations.push(format!("{case}: no new verified fire after relief: {next}"));
            } else {
                if fix1_claim(&seat, &next)["claim"] != "claimed" || !seat.commit_reserved() {
                    observations.push(format!("{case}: the seat lost its one clear"));
                }
                fix1_release(&seat);
                if fix1_claim(&seat, &next)["claim"] == "claimed" && seat.commit_reserved() {
                    observations.push(format!("{case}: two clears without relief"));
                }
            }
            if cause == "eligibility" {
                let _ = std::fs::remove_file(cys::overrides::override_path("worker"));
            }
        }
    }
    assert!(observations.is_empty(), "{observations:#?}");
}

#[test]
fn row37_fix_s1_relief_while_held_cannot_rearm_the_shared_latch() {
    let (seat, _fire, _seq, t) = fix_seat();
    let (release, writer, generation) = fix_hold_first_call(&seat, true, false);
    let fires = seat.fires();
    fix_retire(&seat, "below_ceiling", t + 1.0);
    seat.grow(80, t + 2.0);
    seat.grow(90, t + 3.0);
    let rearmed = !matches!(seat.target.clear_floor.first_call.resolution(),
        crate::state::EmergencyResolution::InFlight(g) if g == generation);
    let offered = seat.fires() != fires;
    release.send(()).unwrap();
    writer.join().unwrap();
    assert!(!rearmed && !offered,
        "a new pressure episode re-armed the shared latch while the first call had no terminal (rearmed={rearmed}, offered={offered})");
    ctx_guard_tick_at(&seat.daemon, &seat.target, t + 4.0);
    seat.grow(90, t + 5.0);
    assert_eq!(seat.fires(), fires + 1, "after the terminal the relieved crossing gets exactly one fire");
}

#[test]
fn row37_fix_s1_restart_between_retirement_and_late_terminal_stays_closed() {
    let (mut seat, _fire, _seq, t) = fix_seat();
    let (release, writer, _) = fix_hold_first_call(&seat, false, false);
    fix_retire(&seat, "below_ceiling", t + 1.0);
    let dir = crate::state::state_dir(&seat.daemon.socket_path).join("context-floors/v1");
    let record = std::fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .unwrap();
    // The daemon dies after retirement; its late terminal never reaches the next daemon.
    let image = std::fs::read(&record).unwrap();
    release.send(()).unwrap();
    writer.join().unwrap();
    std::fs::write(&record, image).unwrap();
    seat.reopen("worker", true);
    seat.report(372_000, &seat.transcript);
    assert_eq!(seat.guard()["floor"]["spent"], true, "restart reopened a possibly entered attempt");
    assert!(seat.guard()["fire_id"].is_null(), "restart offered a clear without a terminal");
}

/// Source census: only the one settle function disposes of a fire. Arming lives in
/// floor_emergency; decide creates ordinary fires only while no emergency is attached.
#[test]
fn row37_fix_s1_census_one_settle_chokepoint() {
    fn production(text: &str) -> &str {
        text.find("\n#[cfg(test)]\nmod ").map_or(text, |at| &text[..at])
    }
    fn body<'a>(src: &'a str, head: &str) -> std::ops::Range<usize> {
        let start = src.find(head).unwrap_or_else(|| panic!("{head} missing"));
        let end = start + src[start..].find("\n        }\n").expect("method end");
        start..end
    }
    fn writes(src: &str, field: &str) -> Vec<usize> {
        let mut out = vec![];
        let mut from = 0;
        while let Some(rel) = src[from..].find(field) {
            let at = from + rel;
            from = at + field.len();
            let before = src[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            if field == "fire" && before != Some('.') {
                continue;
            }
            let rest = &src[from..];
            if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = rest.trim_start();
            let assign = rest.starts_with('=') && !rest.starts_with("==");
            let take = [".take()", ".replace(", ".insert(", ".get_or_insert"]
                .iter()
                .any(|m| rest.starts_with(m));
            let moved = src[..at].trim_end().ends_with("&mut self.") || src[..at].ends_with("mem::take(&mut self.");
            if assign || take || moved {
                out.push(at);
            }
        }
        out
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs")
                && !path.to_string_lossy().ends_with("_tests.rs")
            {
                files.push(path);
            }
        }
    }
    assert!(files.len() > 20, "source tree not found");
    let mut stray = vec![];
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let src = production(&text);
        let usage = path.ends_with("src/bin/cysd/usage.rs");
        let settle = usage.then(|| body(src, "fn settle_emergency("));
        let arm = usage.then(|| body(src, "fn floor_emergency("));
        let decide = usage.then(|| body(src, "fn decide("));
        let inside = |r: &Option<std::ops::Range<usize>>, at: usize| r.as_ref().is_some_and(|r| r.contains(&at));
        let mut fields = vec!["emergency_fire", "resolved_through"];
        if usage {
            fields.push("fire");
        }
        for field in fields {
            for at in writes(src, field) {
                let allowed = inside(&settle, at)
                    || (field != "resolved_through" && inside(&arm, at))
                    || (field == "fire" && inside(&decide, at));
                if !allowed {
                    let line = src[..at].matches('\n').count() + 1;
                    stray.push(format!("{}:{line}: {field}", path.display()));
                }
            }
        }
    }
    assert!(stray.is_empty(), "fire disposal outside the one settle function: {stray:#?}");
}

/// FIX S1 census (withdrawal without a write): a usage report that sees the floor stop
/// (expiry, session change, line above the floor) before the collector's refresh does must
/// settle the emergency fire as a withdrawal. Otherwise the fire stays attached: Awaiting
/// never times out and the fire reads as an ordinary clear the executor can claim.
#[test]
fn row37_fix_s1_floor_invalidated_by_a_report_withdraws_its_emergency_fire() {
    let seat = Seat::new("worker");
    let t = seat.first_turn(248_874, "confirmed");
    seat.grow(90, t + 1.0);
    let fire = seat.guard()["fire_id"].clone();
    assert!(fire.is_string(), "no emergency fire: {}", seat.guard());
    let seq = seat.target.ctx_loop_guard.lock().unwrap().fire.expect("emergency fire").seq;
    // The report reaches the floor after its life, before any collector tick.
    let expired = t + 86_401.0;
    seat.grow(90, expired);
    ctx_guard_tick_at(&seat.daemon, &seat.target, expired + 1.0);
    let mut observations = Vec::new();
    if !seat.target.ctx_loop_guard.lock().unwrap().stale(seq) {
        observations.push("the withdrawn emergency fire is unresolved");
    }
    if seat.guard()["fire_id"] == fire {
        observations.push("the withdrawn emergency fire is still offered");
    }
    if fix1_claim(&seat, &fire)["claim"] == "claimed" {
        observations.push("the withdrawn emergency fire was claimable as an ordinary clear");
    }
    assert!(observations.is_empty(), "{observations:#?}");
}

// FIX2 (head ruling HEAD-RULING-ROW37-SIMPLIFY-NO-REFUND-668-659): once native entry is
// reached the durable spend stays spent whatever the terminal; relief releases it only
// together with the attempt's exact terminal; a zero after entry tells the lane CSO once.
const FIX2_NO_EFFECT: &str = "context.clear_floor_emergency_no_effect";
fn fix2_cso(seat: &Seat) -> Arc<Surface> {
    let cso = seat
        .daemon
        .get_surface(make_surface(&seat.daemon, Some("cso")))
        .unwrap();
    bind_caller(&seat.daemon, cso.pid, cso.id);
    cso
}
fn fix2_record(seat: &Seat) -> std::path::PathBuf {
    let dir = crate::state::state_dir(&seat.daemon.socket_path).join("context-floors/v1");
    std::fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .unwrap()
}
fn fix2_no_effect_notices(seat: &Seat) -> Vec<(String, Option<u64>, String)> {
    seat.daemon
        .feed_items
        .lock()
        .unwrap()
        .iter()
        .filter(|f| f.kind == FIX2_NO_EFFECT)
        .map(|f| (f.request_id.clone(), f.surface_id, f.body.clone()))
        .collect()
}

/// R4 (662 M1, the combined cut): held native call + measured relief + persisted image +
/// restart. With no terminal the spend stays spent through the restart. The no-relief case
/// is the plain restart between native entry and terminal.
#[test]
fn row37_fix2_r4_relief_behind_held_call_keeps_the_spend_through_restart() {
    let mut observations = Vec::new();
    for (effect, relief) in [(false, true), (true, true), (false, false)] {
        let case = format!("{}/{}", if effect { "effect" } else { "zero" }, if relief { "relief" } else { "no-relief" });
        let (mut seat, _fire, _seq, t) = fix_seat();
        let record = fix2_record(&seat);
        let (release, writer, _) = fix_hold_first_call(&seat, effect, false);
        if relief {
            // A verified report five points under the ceiling while the call has no terminal.
            seat.grow(80, t + 1.0);
        }
        let image = std::fs::read(&record).unwrap();
        let stored: Value = serde_json::from_slice(&image).unwrap();
        release.send(()).unwrap();
        writer.join().unwrap();
        if stored["spent"] != true {
            observations.push(format!("{case}: the persisted image released the spend before a terminal: spent={}", stored["spent"]));
        }
        // The daemon dies before the terminal: the next daemon loads the image taken above.
        std::fs::write(&record, &image).unwrap();
        seat.reopen("worker", true);
        seat.report(372_000, &seat.transcript);
        if seat.guard()["floor"]["spent"] != true {
            observations.push(format!("{case}: restart reopened the spend"));
        }
        if seat.guard()["fire_id"].is_string() {
            observations.push(format!("{case}: restart offered a second emergency clear"));
        }
    }
    assert!(observations.is_empty(), "{observations:#?}");
}

/// R2 + R3: a zero terminal after native entry keeps the spend, and the lane CSO (not the
/// head) gets exactly one supervision notice for the episode. Head ruling 6be156580e48019a:
/// the notice names what ends the veto and the exact rebind path.
#[test]
fn row37_fix2_r3_zero_after_entry_keeps_the_spend_and_tells_the_cso_once() {
    let (seat, fire, _seq, t) = fix_seat();
    let cso = fix2_cso(&seat);
    let (release, writer, _) = fix_hold_first_call(&seat, false, false);
    release.send(()).unwrap();
    writer.join().unwrap();
    for k in 0..3 {
        ctx_guard_tick_at(&seat.daemon, &seat.target, t + 1.0 + f64::from(k));
        seat.grow(91, t + 1.5 + f64::from(k));
    }
    assert_eq!(seat.guard()["floor"]["spent"], true, "a zero after native entry released the spend");
    assert_ne!(fix1_claim(&seat, &fire)["claim"], "claimed", "a zero after native entry reopened the fire");
    let notices = fix2_no_effect_notices(&seat);
    assert_eq!(notices.len(), 1, "one no-effect notice per episode: {notices:?}");
    assert_eq!(notices[0].1, Some(cso.id), "the notice goes to the lane CSO, not the head: {notices:?}");
    let rebind = format!("cys node-recover --surface {} --role worker", seat.target.id);
    for named in ["no effect", "measured relief", "floor expiry (24 h)", "startup-input change", "auto-compaction", "save the seat's card", rebind.as_str()] {
        assert!(notices[0].2.contains(named), "the notice does not name {named:?}: {}", notices[0].2);
    }
}

/// R3 measurement for the head: with the emergency permit spent and the floor high, does
/// the CSO's ordinary cycle (a claim without a fire) get through the floor? Measured at RED
/// 9145f715: no, for both terminals. Head ruling 6be156580e48019a (b): no exception, the gates
/// stay; this is now the control that they still refuse.
#[test]
fn row37_fix2_r3_spent_high_floor_and_the_csos_ordinary_cycle() {
    let mut observations = Vec::new();
    for effect in [false, true] {
        let case = if effect { "effect" } else { "zero" };
        let (seat, _fire, _seq, t) = fix_seat();
        let cso = fix2_cso(&seat);
        let (release, writer, _) = fix_hold_first_call(&seat, effect, false);
        release.send(()).unwrap();
        writer.join().unwrap();
        fix1_release(&seat);
        ctx_guard_tick_at(&seat.daemon, &seat.target, t + 1.0);
        let floor = seat.guard()["floor"].clone();
        let reply = rpc_call(
            &seat.daemon,
            "surface.cycle_claim",
            json!({"surface_id":seat.target.id}),
            Some(cso.pid),
        );
        if floor["spent"] != true
            || reply["result"]["claim"] != "stale"
            || reply["result"]["reason"] != "context_floor"
        {
            observations.push(format!(
                "{case}: spent={} decision={} reply={}",
                floor["spent"], floor["decision"], reply["result"]
            ));
        }
    }
    assert!(observations.is_empty(), "the spent high floor did not keep its veto on the CSO's ordinary cycle: {observations:#?}");
}
