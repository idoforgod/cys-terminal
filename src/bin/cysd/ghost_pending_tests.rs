use super::*;
use crate::handlers::{dispatch, Reply};
use serde_json::json;

fn rpc(f: &Fx, method: &str, params: Value, caller: Option<u32>) -> Value {
    let request = cys::Request {
        id: json!(1),
        method: method.into(),
        params,
    };
    match dispatch(&f.daemon, request, caller) {
        Reply::Single(r) => r,
        _ => panic!("unexpected stream on {method}"),
    }
}
fn human(f: &Fx, s: &Surface, body: &str) -> Value {
    rpc(
        f,
        "surface.send_text",
        json!({"surface_id":s.id,"text":body,"quiet":true,
        "human":true,"machine_origin":false,"operator_token":f.daemon.operator_token.as_ref().expect("fixture owner")}),
        None,
    )
}
/// A normal role-tagged raw PTY consumer. The D9 recorder additionally requires
/// a head seat; Ghost exercises ordinary workers and does not need that policy.
fn ghost_recorder(f: &Fx, tag: &str, role: &str) -> (Arc<Surface>, std::path::PathBuf) {
    let out = f.dir.join(format!("rx-{tag}.bin"));
    let cmd = raw_recorder_cmd(&out, None);
    let s = f
        .daemon
        .create_surface(None, Some(cmd), None, Some(role.into()), 24, 200)
        .unwrap();
    recorder_file_ready(&out);
    #[cfg(windows)]
    stand_in_on_screen(&s);
    *s.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
    (s, out)
}

fn counts(s: &Surface) -> (u64, u64) {
    (
        s.pending_input_bytes.load(Ordering::Acquire),
        s.pending_input.lock().unwrap().human,
    )
}
fn bind(f: &Fx, s: &Surface) {
    f.daemon.caller_cache.lock().unwrap().insert(
        s.pid,
        crate::state::CallerCacheEntry::new(
            Some(s.id),
            crate::state::now_epoch(),
            None,
            f.daemon.caller_gen.load(Ordering::Relaxed),
        ),
    );
}

#[test]
fn ghost_g2_uncorrelated_reply_spelling_cannot_prove_nonediting_input() {
    let f = fx("ghost-g2");
    let (s, path) = ghost_recorder(&f, "input", "worker");
    // cat is a real raw PTY reader. It never emitted a terminal query.
    let raw = "\x1b[8;0$y";
    assert_eq!(human(&f, &s, raw)["ok"], true);
    assert_eq!(d9_received(&path, raw.len()), raw.as_bytes());
    let uncorrelated = counts(&s);
    assert_eq!(human(&f, &s, "x")["ok"], true);
    assert_eq!(
        d9_received(&path, raw.len() + 1),
        format!("{raw}x").as_bytes()
    );
    assert!(uncorrelated.1>0,"human-origin bytes on a no-query receiver acquired the terminal-reply exemption: {uncorrelated:?}");
}

#[test]
fn ghost_g2_split_fences_keep_real_paste_and_ime_payload() {
    use crate::governance::{
        pending_input_step_model, InputOrigin, PendingInputModel, PendingInputState,
    };
    let now = std::time::Instant::now();
    for split in 2..6 {
        let open = b"\x1b[200~";
        let close = b"\x1b[201~";
        let body = "한A";
        let mut st = PendingInputState::default();
        for part in [
            &open[..split],
            &open[split..],
            body.as_bytes(),
            &close[..split],
            &close[split..],
        ] {
            st =
                pending_input_step_model(&st, part, InputOrigin::Human, now, PendingInputModel::V3);
        }
        assert_eq!(
            (st.count, st.human, st.in_paste),
            (body.len() as u64, body.len() as u64, false),
            "split {split}"
        );
    }
}

#[test]
fn ghost_g3_only_witnessed_writes_update_accounting() {
    let f = fx("ghost-g3");
    let (s, path) = ghost_recorder(&f, "writer", "worker");
    let transition = s
        .write_tx
        .gate()
        .try_transition()
        .expect("fixture writer idle");
    let refused = human(&f, &s, "x");
    drop(transition);
    assert_eq!(refused["ok"], false, "a closed writer admitted the control");
    assert_eq!(
        (counts(&s), std::fs::read(&path).unwrap()),
        ((0, 0), vec![])
    );
    let unblock = hold_writer(&s);
    let sender = {
        let daemon = f.daemon.clone();
        let sid = s.id;
        std::thread::spawn(move || {
            let request = cys::Request {
                id: json!(2),
                method: "surface.send_text".into(),
                params: json!({"surface_id":sid,"text":"known","human":true,"quiet":true,
                    "operator_token":daemon.operator_token.as_ref().unwrap()}),
            };
            matches!(dispatch(&daemon,request,None),Reply::Single(r) if r["ok"]==true)
        })
    };
    wait_until(
        "the human request was admitted behind the blocked writer",
        || s.write_tx.gate().pending() >= 2,
    );
    let before_write = counts(&s);
    let before_bytes = std::fs::read(&path).unwrap();
    unblock.send(()).unwrap();
    assert!(sender.join().unwrap());
    assert_eq!(d9_received(&path, 5), b"known");
    assert_eq!(counts(&s), (5, 5));
    assert!(before_bytes.is_empty());
    assert_eq!(
        before_write,
        (0, 0),
        "admission was charged before the first native write"
    );
}

#[test]
fn ghost_g4_clear_and_drop_select_queue_entries_without_editing_the_receiver() {
    let f = fx("ghost-g4");
    let (s, path) = ghost_recorder(&f, "raw", "worker");
    let peer = seat(&f);
    bind(&f, &peer);
    bind(&f, &s);
    // The raw consumer has consumed this input and has no editor buffer. Its
    // delivered bytes provide an independent oracle for every queue operation.
    assert_eq!(human(&f, &s, "debt")["ok"], true);
    assert_eq!(d9_received(&path, 4), b"debt");
    assert_eq!(counts(&s), (4, 4));
    let keep = enqueue(&f, &s, "keep");
    let selected = enqueue(&f, &s, "drop only me");
    let selected_params = json!({"surface_id":s.id,"entry_id":selected});
    assert_eq!(
        rpc(
            &f,
            "queue.clear",
            json!({"surface_id":s.id}),
            Some(peer.pid)
        )["ok"],
        false
    );
    assert_eq!(
        rpc(&f, "queue.drop", selected_params.clone(), Some(peer.pid))["ok"],
        false
    );
    assert_eq!(queue_len(&s), 2);
    assert_eq!(
        rpc(&f, "queue.drop", selected_params, Some(s.pid))["ok"],
        true
    );
    assert_eq!(s.pending_queue.lock().unwrap().front().unwrap().id, keep);
    assert_eq!(queue_len(&s), 1);
    assert_eq!(
        rpc(&f, "queue.clear", json!({"surface_id":s.id}), Some(s.pid))["ok"],
        true
    );
    assert_eq!(queue_len(&s), 0);
    assert_eq!(counts(&s), (4, 4));
    assert_eq!(std::fs::read(&path).unwrap(), b"debt");
}

// Ghost g5 (head ruling on ASK-G5-CODEX-WINDOWS 5b68a28c2f226a1c, option (a)): Codex keeps the owner's Return only where its
//   frame proof is measured (macOS); elsewhere the Return resets (pinned by `governance::ghost_g5_turn_source_tests`).
#[cfg(target_os = "macos")]
#[test]
fn ghost_g5_return_without_provider_acceptance_keeps_real_multiline_draft() {
    let f = fx("ghost-g5-return");
    let (s, path) = ghost_recorder(&f, "buffer", "worker");
    *s.agent_meta.lock().unwrap() = Some(("codex".into(), "codex".into()));
    // This raw editor oracle stores the whole buffer. Return is data and
    // there is no provider turn submission. Home moves only the display cursor.
    let mut expected = String::new();
    for part in ["a long draft below the cursor", "\x1b[H", "\r"] {
        assert_eq!(human(&f, &s, part)["ok"], true);
        expected.push_str(part);
    }
    assert_eq!(d9_received(&path, expected.len()), expected.as_bytes());
    assert!(
        counts(&s).1 > 0,
        "a Return byte retired human provenance without a consumed turn"
    );
}

// Ghost FIX1 M1 (head ruling on the first review, 7c598592973bb6ed; codex major M1): seat telemetry is read-only for human
//   provenance. This brought method (was `ghost_g5_only_the_matching_consumed_lineage_retires_debt`) expected the seat's own
//   `usage.event` turn report to retire the matching lineage ("same"). Event, session and generation are all caller-supplied,
//   and here the owner typed without a Return: an unsubmitted draft. Every case now keeps it protected; retirement comes only
//   from the recorder's own evidence (`usage::ghost_g5_pair_tests`, the collector's transcript turn after the kept Return).
/// A seat that has just started: what its terminal and our side said to each other for the first screen is nobody's typing, and
/// the first thing the client reads is the owner's first key.
#[test]
fn ghost_first_screen_is_nobodys_typing() {
    let f = fx("ghost-first-screen");
    let (s, out) = ghost_recorder(&f, "first-screen", "worker");
    bind(&f, &s);
    assert_eq!(counts(&s), (0, 0), "the start of the seat was charged as typing");
    assert_eq!(s.pending_view().in_flight, 0);
    assert_eq!(human(&f, &s, "first")["ok"], true);
    assert_eq!(d9_received(&out, 5), b"first", "the client read something before the owner's first key");
    wait_until("the owner's keys are charged", || counts(&s) == (5, 5));
}

#[test]
fn ghost_g5_seat_turn_reports_never_retire_human_provenance() {
    let mut observed = vec![];
    for case in ["same", "later_edit", "other_session", "writer_in_flight"] {
        let f = fx(case);
        let path = f.dir.join("accepted-turn");
        let next = f.dir.join("next-draft");
        let cmd = raw_recorder_cmd(&next, Some((8, &path)));
        let s = f
            .daemon
            .create_surface(None, Some(cmd), None, Some("worker".into()), 24, 80)
            .unwrap();
        #[cfg(windows)]
        stand_in_on_screen(&s);
        *s.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
        bind(&f, &s);
        *s.agent_session_id.lock().unwrap() = Some("fixture-session".into());
        assert_eq!(human(&f, &s, "consumed")["ok"], true);
        assert_eq!(d9_received(&path, 8), b"consumed");
        let observed_gen = s.input_gen.load(Ordering::Acquire);
        let held = (case == "writer_in_flight").then(|| hold_writer(&s));
        let start = rpc(
            &f,
            "usage.event",
            json!({"surface_id":s.id,"session_id":if case=="other_session" {"archived"} else {"fixture-session"},
            "event_type":"UserPromptSubmit","raw_hook_event":"UserPromptSubmit",
            "input_gen":observed_gen,"turn_id":"fixture-turn"}),
            Some(s.pid),
        );
        assert_eq!(start["ok"], true);
        if case == "later_edit" {
            assert_eq!(human(&f, &s, "new draft")["ok"], true);
        }
        let done = rpc(
            &f,
            "usage.event",
            json!({"surface_id":s.id,
            "session_id":if case=="other_session" {"archived"} else {"fixture-session"},
            "event_type":"Stop","raw_hook_event":"Stop","input_gen":observed_gen,
            "turn_id":"fixture-turn"}),
            Some(s.pid),
        );
        if let Some(tx) = held {
            tx.send(()).unwrap();
        }
        assert_eq!(done["ok"], true);
        observed.push((case, counts(&s).1 > 0));
    }
    assert_eq!(
        observed,
        [
            ("same", true),
            ("later_edit", true),
            ("other_session", true),
            ("writer_in_flight", true)
        ]
    );
}

#[test]
fn ghost_g6_owner_reset_is_accounting_only_and_checks_hidden_drafts() {
    let f = fx("ghost-g6");
    let (s, path) = ghost_recorder(&f, "reset", "worker");
    assert_eq!(human(&f, &s, "observed")["ok"], true);
    assert_eq!(d9_received(&path, 8), b"observed");
    let before = counts(&s);
    assert_eq!(before, (8, 8));
    let mut params = json!({"surface_id":s.id,"created_at":s.created_at,"input_gen":s.input_gen.load(Ordering::Acquire),
        "output_gen":s.output_gen.load(Ordering::Acquire),"pending_input_bytes":before.0,
        "pending_input_human_bytes":before.1,"confirmed_empty":true,"rows":24,"cols":200,
        "geometry_gen":s.resize_gate.lock().unwrap().gen});
    let anonymous = rpc(&f, "surface.reset_pending_input", params.clone(), None);
    assert_ne!(anonymous["ok"], true);
    params["owner_token"] = json!(f.daemon.operator_token.as_ref().unwrap());
    let mut stale = params.clone();
    stale["input_gen"] = json!(0);
    assert_ne!(
        rpc(&f, "surface.reset_pending_input", stale, None)["ok"],
        true
    );
    // Ghost FIX1 (head ruling 7c598592973bb6ed, codex minor C-GHOST-2 done as a one-line change): the shown frame's
    //   geometry generation is required - without it a same-size resize cycle would pass the geometry check.
    let mut no_geometry = params.clone();
    no_geometry.as_object_mut().unwrap().remove("geometry_gen");
    let refused = rpc(&f, "surface.reset_pending_input", no_geometry, None);
    assert_eq!(refused["error"]["code"], "invalid_params", "a frame without geometry_gen was not refused: {refused}");
    assert_eq!(counts(&s), before, "a refused reset changed the record");
    let reset = rpc(&f, "surface.reset_pending_input", params, None);
    assert_eq!(
        reset["ok"], true,
        "owner reset route is absent or refused: {}",
        reset["error"]["code"]
    );
    assert_eq!(counts(&s), (0, 0));
    assert_eq!(std::fs::read(&path).unwrap(), b"observed");
    assert!(f.daemon.bus.tail(128).iter().any(
        |e| e["surface_id"] == s.id && e["name"].as_str().is_some_and(|n| n.contains("reset"))
    ));
}

#[test]
fn ghost_g6_owner_confirmation_names_scrolled_and_clipped_text() {
    let ui = include_str!("../../../ui/src/main.ts");
    let at = ui
        .to_lowercase()
        .find("reset pending-input record")
        .expect("owner reset action is not exposed by the app");
    let tail = &ui[at..];
    let copy = tail
        .lines()
        .take(24)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    assert!(
        copy.contains("scrolled") && copy.contains("clipped"),
        "owner must be asked about scrolled or clipped draft text"
    );
}

#[test]
fn ghost_g3_native_error_partial_and_unknown_keep_distinct_receipts() {
    #[derive(Clone, Copy, Debug)]
    enum Effect {
        Zero,
        Partial,
        Uncertain,
        Complete,
    }
    struct Io {
        effect: Effect,
        bytes: Arc<Mutex<Vec<u8>>>,
    }
    impl std::io::Write for Io {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            let mut bytes = self.bytes.lock().unwrap();
            let n = match self.effect {
                Effect::Zero => return Err(std::io::Error::other("known-zero test writer")),
                Effect::Partial | Effect::Uncertain if bytes.is_empty() => data.len().min(2),
                Effect::Partial => return Err(std::io::Error::other("known prefix then refusal")),
                Effect::Uncertain => {
                    drop(bytes);
                    panic!("outcome unavailable after confirmed prefix");
                }
                Effect::Complete => data.len(),
            };
            bytes.extend_from_slice(&data[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut observations = Vec::new();
    for effect in [
        Effect::Zero,
        Effect::Partial,
        Effect::Uncertain,
        Effect::Complete,
    ] {
        let f = fx("ghost-g3-cut");
        // Reuse the real surface's locks, accounting, and authority. Once its
        // fixture child has exited, swap only the native writer for a fault sink.
        let s = f
            .daemon
            .create_surface(None, Some("exit 0".into()), None, None, 24, 80)
            .unwrap();
        wait_until("fixture child exited", || s.exited.load(Ordering::Acquire));
        f.daemon.surfaces.lock().unwrap().remove(&s.id);
        wait_until("fixture reader released surface", || {
            Arc::strong_count(&s) == 1
        });
        let mut owned = Arc::try_unwrap(s).ok().expect("unique test surface");
        let (tx, rx) = crate::writer_gate::WriterSender::channel(8);
        owned.write_tx = tx;
        owned.exited.store(false, Ordering::Release);
        let s = Arc::new(owned);
        f.daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        let bytes = Arc::new(Mutex::new(vec![]));
        let sink = Io {
            effect,
            bytes: bytes.clone(),
        };
        let track = s.inject_track.clone();
        let writer = std::thread::spawn(move || {
            crate::state::run_writer_loop_tracked(
                sink,
                rx,
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
                Some(track),
            )
        });
        let reply = human(&f, &s, "abcd");
        wait_until("native writer lease released", || {
            s.write_tx.gate().pending() == 0
        });
        let pending = counts(&s);
        let rows = rpc(&f, "org.status", json!({}), None);
        let row = rows["result"]["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["surface_id"] == s.id)
            .unwrap();
        assert_eq!(row["pending_input_bytes"], pending.0);
        assert_eq!(row["pending_input_human_bytes"], pending.1);
        let accepted = bytes.lock().unwrap().len();
        let named_uncertain = row
            .get("pending_input_unresolved")
            .is_some_and(|v| v == true)
            || reply["error"]["code"]
                .as_str()
                .is_some_and(|c| c.contains("unknown") || c.contains("partial"))
            || f.daemon
                .bus
                .tail(128)
                .iter()
                .any(|e| e["name"] == "surface.write_partial");
        observations.push((effect, accepted, pending, named_uncertain));
        f.daemon.surfaces.lock().unwrap().remove(&s.id);
        drop(s);
        let _ = writer.join();
    }
    let bad = observations
        .iter()
        .any(|(kind, accepted, (all, human), uncertain)| match kind {
            Effect::Zero => (*accepted, *all, *human) != (0, 0, 0),
            Effect::Complete => (*accepted, *all, *human) != (4, 4, 4),
            Effect::Partial | Effect::Uncertain => {
                (*accepted, *all, *human) != (2, 2, 2) || !uncertain
            }
        });
    assert!(
        !bad,
        "observed native bytes, counters and unresolved state: {observations:?}"
    );
}

#[test]
fn ghost_g4_claimed_queue_entry_survives_drop_and_clear() {
    let f = fx("ghost-g4-claim");
    let (s, path) = ghost_recorder(&f, "protected", "worker");
    bind(&f, &s);
    assert_eq!(human(&f, &s, "debt")["ok"], true);
    assert_eq!(d9_received(&path, 4), b"debt");
    let live = enqueue(&f, &s, "claimed");
    let other = enqueue(&f, &s, "removable");
    let guard = Arc::new(crate::state::InjectGuard::new(
        None,
        s.output_gen.clone(),
        false,
        None,
    ));
    assert!(guard.claim_for_write());
    *s.inject_reservation.lock().unwrap() = Some(crate::state::InjectReservation {
        ids: vec![live.clone()],
        guard,
    });
    assert_eq!(
        rpc(
            &f,
            "queue.drop",
            json!({"entry_id":live,"surface_id":s.id}),
            Some(s.pid)
        )["ok"],
        false
    );
    let cleared = rpc(&f, "queue.clear", json!({"surface_id":s.id}), Some(s.pid));
    assert_eq!(cleared["ok"], true);
    let left = s
        .pending_queue
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(left, vec![live]);
    assert!(!left.contains(&other));
    assert_eq!(std::fs::read(&path).unwrap(), b"debt");
}

#[test]
fn ghost_g6_reset_cannot_reuse_a_shown_confirmation_after_an_edit_or_replacement() {
    for cut in ["edit", "incarnation", "geometry", "writer"] {
        let f = fx("ghost-g6-race");
        let (s, path) = ghost_recorder(&f, "race", "worker");
        assert_eq!(human(&f, &s, "old")["ok"], true);
        assert_eq!(d9_received(&path, 3), b"old");
        let mut shown = json!({"surface_id":s.id,"created_at":s.created_at,"input_gen":s.input_gen.load(Ordering::Acquire),
            "output_gen":s.output_gen.load(Ordering::Acquire),"rows":24,"cols":200,
            "geometry_gen":s.resize_gate.lock().unwrap().gen,
            "pending_input_bytes":3,"pending_input_human_bytes":3,"confirmed_empty":true,"owner_token":f.daemon.operator_token.as_ref().unwrap()});
        let mut held = None;
        match cut {
            "edit" => {
                assert_eq!(human(&f, &s, "new")["ok"], true);
                assert_eq!(d9_received(&path, 6), b"oldnew");
            }
            "incarnation" => {
                shown["created_at"] = json!(s.created_at - 1.0);
            }
            "geometry" => {
                assert_eq!(
                    rpc(
                        &f,
                        "surface.resize",
                        json!({"surface_id":s.id,"rows":12,"cols":40}),
                        None
                    )["ok"],
                    true
                );
            }
            _ => {
                held = Some(hold_writer(&s));
            }
        }
        let before = counts(&s);
        let bytes = std::fs::read(&path).unwrap();
        let result = rpc(&f, "surface.reset_pending_input", shown, None);
        if let Some(tx) = held {
            tx.send(()).unwrap();
        }
        assert_ne!(
            result["error"]["code"], "method_not_found",
            "owner reset not implemented; {cut} guard unmeasured"
        );
        assert_eq!(result["ok"], false);
        // Ghost FIX1: each cut is refused by its own guard (the frame now carries geometry_gen, so a missing field is not the reason).
        let code = match cut {
            "edit" => "input_changed",
            "incarnation" => "surface_replaced",
            "geometry" => "geometry_changed",
            _ => "writer_in_flight",
        };
        assert_eq!(result["error"]["code"], code, "{cut}: refused by another guard: {result}");
        assert_eq!((counts(&s), std::fs::read(&path).unwrap()), (before, bytes));
    }
}
