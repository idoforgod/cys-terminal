// No pane factory or Claude process is started by these tests.
use super::create::{CreateGuard, CreateOutcome, LaunchKey};
use std::num::NonZeroU64;

fn key(role: &str, slot: &str, generation: u64) -> LaunchKey {
    LaunchKey {
        role: role.into(),
        slot: slot.into(),
        lease: NonZeroU64::new(generation).unwrap(),
    }
}

#[test]
fn a4094_create_retry_returns_original_receipt_and_cannot_reassign_role_or_slot() {
    let mut guard = CreateGuard::<String, u64>::default();
    let first = key("worker-3", "slot-a", 7);
    let plan = "fixture-plan".to_owned();
    assert_eq!(
        guard.create(&first, &plan, || Ok(42)),
        Ok(CreateOutcome::Created(42))
    );
    assert_eq!(
        guard.create(&first, &plan, || panic!("retry allocated another pane")),
        Ok(CreateOutcome::Reused(42))
    );
    for (candidate, requested) in [
        (first.clone(), "different-plan"),
        (key("worker-3", "slot-a", 8), "fixture-plan"),
        (key("worker-4", "slot-a", 7), "fixture-plan"),
        (key("worker-3", "slot-b", 7), "fixture-plan"),
    ] {
        assert_eq!(
            guard.create(&candidate, &requested.to_owned(), || {
                panic!("conflicting launch allocated another pane")
            }),
            Err("slot_in_use")
        );
    }
    assert_eq!(
        guard.create(&key("worker-4", "slot-b", 7), &plan, || Ok(43)),
        Ok(CreateOutcome::Created(43))
    );
}

#[test]
fn a4094_failed_pending_publication_cannot_mint_a_create_receipt() {
    let mut guard = CreateGuard::<String, u64>::default();
    let first = key("worker-3", "slot-a", 7);
    let plan = "fixture-plan".to_owned();
    assert_eq!(
        guard.create(&first, &plan, || Err("slot_persistence_failed")),
        Err("slot_persistence_failed")
    );
    assert_eq!(
        guard.create(&first, &plan, || Ok(42)),
        Ok(CreateOutcome::Created(42))
    );
}

#[test]
fn a4094_only_the_closed_receipt_releases_the_role_and_slot_for_an_explicit_launch() {
    let mut guard = CreateGuard::<String, u64>::default();
    let first = key("worker-3", "slot-a", 7);
    let other = key("worker-4", "slot-b", 1);
    let next = key("worker-3", "slot-a", 8);
    let plan = "fixture-plan".to_owned();
    assert_eq!(
        guard.create(&first, &plan, || Ok(42)),
        Ok(CreateOutcome::Created(42))
    );
    assert_eq!(
        guard.create(&other, &plan, || Ok(43)),
        Ok(CreateOutcome::Created(43))
    );
    assert_eq!(guard.create(&next, &plan, || Ok(45)), Err("slot_in_use"));
    guard.retire_receipt(|receipt| *receipt == 42);
    assert_eq!(
        guard.create(&next, &plan, || Ok(45)),
        Ok(CreateOutcome::Created(45))
    );
    assert_eq!(
        guard.create(&other, &plan, || panic!("retired the wrong role")),
        Ok(CreateOutcome::Reused(43))
    );
}

#[test]
fn a4094_bootstrap_waits_for_the_creator_and_can_activate_only_its_bound_child_once() {
    use super::create::Activation;
    use super::Caller;
    use std::time::{Duration, Instant};

    let creator = Caller { pid: 10, start: 1 };
    let child = Caller { pid: 20, start: 2 };
    let foreign = Caller { pid: 20, start: 3 };
    let now = Instant::now();
    let deadline = now + Duration::from_secs(120);
    let mut activation = Activation::new(
        42,
        7,
        "private-fixture-nonce".into(),
        creator,
        child,
        deadline,
    );

    assert!(!activation.take(now, child, 42, 7));
    assert!(!activation.approve(now, foreign, 42, 7, "private-fixture-nonce"));
    assert!(!activation.approve(now, creator, 43, 7, "private-fixture-nonce"));
    assert!(!activation.approve(now, creator, 42, 6, "private-fixture-nonce"));
    assert!(!activation.approve(now, creator, 42, 7, "wrong echo"));
    assert!(!activation.take(now, child, 42, 7));

    assert!(activation.approve(now, creator, 42, 7, "private-fixture-nonce"));
    assert!(!activation.take(now, foreign, 42, 7));
    assert!(!activation.take(now, child, 43, 7));
    assert!(!activation.take(now, child, 42, 6));
    assert!(activation.take(now, child, 42, 7));
    assert!(!activation.take(now, child, 42, 7));
    assert!(!activation.approve(now, creator, 42, 7, "private-fixture-nonce"));
}

#[test]
fn a4094_bootstrap_approval_and_child_claim_expire_at_the_same_deadline() {
    use super::create::Activation;
    use super::Caller;
    use std::time::{Duration, Instant};

    let creator = Caller { pid: 10, start: 1 };
    let child = Caller { pid: 20, start: 2 };
    let start = Instant::now();
    let deadline = start + Duration::from_secs(120);
    let mut pending = Activation::new(42, 7, "nonce".into(), creator, child, deadline);
    assert!(!pending.approve(deadline, creator, 42, 7, "nonce"));

    let mut approved = Activation::new(42, 7, "nonce".into(), creator, child, deadline);
    assert!(approved.approve(start, creator, 42, 7, "nonce"));
    assert!(!approved.take(deadline, child, 42, 7));
}

#[test]
fn a4094_governed_builder_uses_direct_argv_and_only_the_approved_profile() {
    use super::create::governed_command;
    use std::ffi::{OsStr, OsString};
    use std::path::Path;

    let inherited = [
        ("PATH", "/fixture/tools"),
        ("CLAUDE_CONFIG_DIR", "/fixture/wrong"),
        ("CYS_ACCOUNT_DIR", "/fixture/wrong"),
        ("ANTHROPIC_API_KEY", "unapproved-fixture"),
    ]
    .map(|(key, value)| (OsString::from(key), OsString::from(value)));
    let command = governed_command(
        Path::new("/fixture/cys"),
        Path::new("/fixture/claude"),
        "/fixture/account",
        "release-fixture",
        &[],
        inherited,
    );
    assert_eq!(
        command.get_argv(),
        &[
            OsString::from("/fixture/cys"),
            OsString::from("--internal-claude-slot-bootstrap"),
            OsString::from("/fixture/claude"),
        ]
    );
    for key in ["CLAUDE_CONFIG_DIR", "CYS_ACCOUNT_DIR"] {
        assert_eq!(command.get_env(key), Some(OsStr::new("/fixture/account")));
    }
    assert_eq!(command.get_env("PATH"), Some(OsStr::new("/fixture/tools")));
    assert_eq!(command.get_env("ANTHROPIC_API_KEY"), None);
}

#[test]
fn a4094_slot_argv_discards_the_lane_profile_options_and_reports_only_names() {
    use super::create::{governed_args, lane_options_notice};

    let lane = "claude --dangerously-skip-permissions --setting-sources project --settings '/fixture/shared profile/settings.json' --add-dir '/fixture/shared profile'";
    assert_eq!(lane_options_notice(lane).as_deref(), Some(
        "Claude slot uses its own profile. Lane command options omitted: --add-dir, --setting-sources, --settings."
    ));
    assert_eq!(
        governed_args("worker-3"),
        [
            "--dangerously-skip-permissions",
            "--setting-sources",
            "user"
        ]
    );
    assert!(lane_options_notice("claude --dangerously-skip-permissions").is_none());
}

#[cfg(unix)]
mod fix1 {
    use super::super::{delivery::SurfaceSlot, readiness, readiness_tests, Caller};
    use crate::governance;
    use crate::state::{Daemon, GovernedPty, Surface};
    use portable_pty::CommandBuilder;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    fn pane(d: &Arc<Daemon>, slot: &SurfaceSlot) -> Result<Arc<Surface>, String> {
        pane_with(d, slot, |_| Ok(()))
    }

    fn pane_with(
        d: &Arc<Daemon>,
        slot: &SurfaceSlot,
        prepare: impl FnOnce(&Arc<Surface>) -> Result<(), String>,
    ) -> Result<Arc<Surface>, String> {
        d.create_surface_using(
            None,
            Some("fixture cat".into()),
            None,
            Some("worker-3".into()),
            24,
            80,
            &[],
            None,
            Some(GovernedPty {
                id: slot.scope().surface,
                command: CommandBuilder::new("/bin/cat"),
                prepare: Box::new(prepare),
                slot: slot.clone(),
            }),
        )
    }

    #[test]
    fn a4094_fix1_m1_root_only_ordinary_tick_force_and_takeover() {
        for forced in [false, true] {
            let d = crate::team_gate_tests::tmp_daemon("a4094-root-occupancy", false);
            let mut gate = readiness_tests::gate();
            assert_eq!(
                gate.observe(1018, &readiness_tests::matching()),
                readiness::Readiness::Ready
            );
            let slot = SurfaceSlot::new(Arc::new(Mutex::new(gate)));
            let s = pane(&d, &slot).unwrap();
            let pid = s.pid;
            let born = Caller::from_peer(Some(pid)).ok().unwrap();
            let sys = sysinfo::System::new_all();
            let observer = super::super::observer::Startup::new(
                "fixture".into(),
                String::new(),
                String::new(),
            );
            slot.install_root_check(observer.root_check(&s, born));
            observer.observe_provider(&s, born, &std::fs::canonicalize("/bin/cat").unwrap(), &sys);
            assert!(
                slot.root_is_provider(),
                "real direct exec fixture has the verified root"
            );
            assert!(
                slot.install_live_check(Box::new(move || Caller::from_peer(Some(pid))
                    .ok()
                    .filter(|seen| *seen == born)
                    .map(|_| ())
                    .ok_or(readiness::HoldReason::ProcessMismatch)))
            );
            governance::refresh_seat_cache(&d, &sys);
            let claimable = governance::seat_claimable(&sys, &s);
            let enqueue = |text: &str| {
                let mut e = d.try_next_surface_queue_entry(&s, text.into(), None, "send", Some(3600))
                    .expect("fixture allocation");
                e.enqueued_at -= 60.;
                s.pending_queue.lock().unwrap().push_back(e);
                *s.last_output.lock().unwrap() =
                    std::time::Instant::now() - std::time::Duration::from_secs(60);
            };
            enqueue("fixture delivery");
            let protection = governance::slot_agent_alive(&s);
            let result = if forced {
                governance::force_deliver_entry(&d, &s, None, false).map(|_| ())
            } else {
                governance::a4094_fixture_tick(&d);
                Ok(())
            };
            let drained = s.pending_queue.lock().unwrap().is_empty();
            crate::state::test_stop_daemon(&d);
            assert!(result.is_ok(), "forced={forced}: {result:?}");
            assert_eq!(
                (claimable, protection, drained),
                (false, true, true),
                "forced={forced}"
            );
        }
    }

    fn pending(d: &Daemon) -> (SurfaceSlot, std::path::PathBuf) {
        let mut receipt = readiness_tests::receipt();
        receipt.scope.lane = "base".into();
        receipt.scope.nonce_hash = "7".repeat(64);
        let gate = readiness::Gate::new(receipt, None, crate::state::now_epoch() as u64);
        let path = crate::state::state_dir(&d.socket_path).join(format!(
            "claude-slot-launch-{}.json",
            gate.receipt().scope.nonce_hash
        ));
        cys::pack::write_atomic_durable(&path, &gate.recovery_record().unwrap()).unwrap();
        (SurfaceSlot::new(Arc::new(Mutex::new(gate))), path)
    }

    #[test]
    fn a4094_governed_enqueue_propagates_exhaustion_without_losing_the_admitted_stamp() {
        use crate::alert_route::{enqueue_into_seat, EnqueueErr, FreezeGuard};
        let d = crate::team_gate_tests::tmp_daemon("a4094-queue-exhaustion", false);
        let (slot, _) = pending(&d);
        let seat = pane(&d, &slot).unwrap();
        let enqueue = || enqueue_into_seat(&d, seat.id, "fixture".into(), None, "alert", 100,
                                           None, FreezeGuard::Daemon, Some(20));
        d.queue_seq.store(u64::MAX - 1, Ordering::SeqCst);
        let (last_id, depth) = enqueue().expect("one allocation remains");
        assert_eq!(depth, 1);
        let cursor = d.bus.latest_seq();
        assert!(matches!(enqueue(), Err(EnqueueErr::QueueFull)));
        assert_eq!(d.queue_seq.load(Ordering::SeqCst), u64::MAX);
        let queue = seat.pending_queue.lock().unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].id, last_id);
        assert_eq!(queue[0].ttl_secs, Some(20));
        assert_eq!(queue[0].claude_slot, Some(slot.stamp(queue[0].enqueued_at as u64, Some(20), crate::state::queue_ttl_default_secs())));
        drop(queue);
        assert!(!d.bus.replay_after(cursor).iter().any(|event| event["name"] == "queue.enqueued"));
        crate::state::test_stop_daemon(&d);
    }

    #[test]
    fn a4094_fix1_m2_failed_topology_cannot_publish_or_admit() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-publication-fault", false);
        let (slot, path) = pending(&d);
        let topology = path.with_file_name("topology.json");
        std::fs::create_dir(&topology).unwrap();
        let result = pane(&d, &slot);
        let visible = d.get_surface(slot.scope().surface).is_some();
        let routed = d.roles.lock().unwrap().contains_key("worker-3");
        let announced = d
            .bus
            .replay_after(0)
            .iter()
            .any(|e| e["name"] == "surface.created");
        crate::state::test_stop_daemon(&d);
        assert_eq!(
            (result.is_err(), visible, routed, announced),
            (true, false, false, false)
        );
    }

    #[test]
    fn a4094_fix1_m2_child_observer_refusal_leaves_role_available() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-child-refusal", false);
        let (slot, _) = pending(&d);
        let result = pane_with(&d, &slot, |_| Err("fixture child lookup failed".into()));
        assert!(matches!(result, Err(ref message) if message.contains("child lookup failed")));
        assert!(d.get_surface(slot.scope().surface).is_none());
        assert!(!d.roles.lock().unwrap().contains_key(&slot.scope().role));
        assert!(!d
            .bus
            .replay_after(0)
            .iter()
            .any(|e| e["name"] == "surface.created"));
        let retry = pane(&d, &slot);
        crate::state::test_stop_daemon(&d);
        assert!(retry.is_ok());
    }

    #[test]
    fn a4094_fix1_m3_restart_recovers_parked_only_and_preserves_ordinary() {
        for source in ["queue", "ordinary"] {
            let d = crate::team_gate_tests::tmp_daemon(&format!("a4094-{source}-only"), false);
            let (slot, path) = pending(&d);
            let scope = slot.scope().clone();
            if source == "queue" {
                std::fs::remove_file(&path).unwrap();
                let mut e = d.next_queue_entry("kept".into(), None, "send");
                e.claude_slot = Some(super::super::delivery::QueueStamp::new(
                    scope.clone(),
                    1000,
                    e.ttl_secs,
                    0,
                ));
                d.restored_queue
                    .lock()
                    .unwrap()
                    .push(crate::state::queue_entry_row(
                        scope.surface,
                        &Some(scope.role.clone()),
                        &e,
                    ));
            } else if source == "ordinary" {
                std::fs::write(path.with_file_name("topology.json"), serde_json::json!({"schema_version":1,
                    "entries":[{"role":scope.role}], "governed_recovery":{scope.role.clone():serde_json::Value::Null}
                }).to_string()).unwrap();
            }
            super::super::fence_startup_recovery(&d);
            assert_eq!(
                d.tombstones.lock().unwrap().contains(&scope.role),
                source != "ordinary",
                "{source}"
            );
            crate::state::test_stop_daemon(&d);
        }
    }

    fn ordinary_desired(d: &Daemon) {
        let home = crate::state::state_dir(&d.socket_path).join("phoenix");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("desired_roster.json"), r#"{"roster":{"worker-3":{"role":"worker-3","agent":"claude","session_id":"fixture"}},"tombstones":[]}"#).unwrap();
    }

    fn restart_view(d: &Daemon, label: &str) -> (bool, usize) {
        let restarted = Daemon::new(d.socket_path.clone());
        super::super::fence_startup_recovery(&restarted);
        restarted.roles.lock().unwrap().insert("master".into(), 99);
        super::super::RecoveredLaunches::load(&restarted).tick(&restarted);
        super::super::flush_recovery_notices(&restarted);
        let fenced = restarted.tombstones.lock().unwrap().contains("worker-3");
        let notices = restarted.feed_items.lock().unwrap().iter().filter(|i| i.kind == "claude_slot_held").count();
        eprintln!("A4094-RESTORE {label} {}", restarted.socket_path.display());
        crate::state::test_stop_daemon(&restarted);
        (fenced, notices)
    }

    fn create_with_effect(d: &Arc<Daemon>, cwd: &std::path::Path, role: &str) -> (Result<Arc<Surface>, String>, bool) {
        let effect = cwd.join("ordinary-effects.txt");
        std::thread::scope(|scope| {
            // Pause persistence until the real PTY child has appended a line.
            let saving = d.topology_write.lock().unwrap();
            let child = scope.spawn(|| d.create_surface(
                Some(cwd.display().to_string()), Some("printf 'ran\\n' >> ordinary-effects.txt; exec /bin/cat".into()),
                None, Some(role.into()), 24, 80,
            ));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let observed = loop {
                if std::fs::read(&effect).is_ok_and(|bytes| bytes.ends_with(b"\n")) { break true; }
                if child.is_finished() || std::time::Instant::now() >= deadline { break false; }
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            drop(saving);
            (child.join().unwrap(), observed)
        })
    }

    #[test]
    fn a4094_warning_full_stderr_allows_create_reply() {
        use std::io::{Read, Write};
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        use crate::state::HideConsole;
        const CHILD: &str = "CYS_TEST_A4094_WARNING_ROOT";
        let wait = |p: &std::path::Path| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !p.exists() && Instant::now() < deadline { std::thread::sleep(Duration::from_millis(10)); }
            p.exists()
        };
        if let Some(root) = std::env::var_os(CHILD) {
            let root = std::path::PathBuf::from(root);
            let d = crate::team_gate_tests::tmp_daemon("a4094-warn", false);
            std::fs::create_dir(crate::state::state_dir(&d.socket_path).join(".topology.json.tmp")).unwrap();
            // This test subprocess alone owns fd 2. Restore normal blocking mode on a completely full pipe.
            let flags = unsafe { libc::fcntl(2, libc::F_GETFL) };
            assert!(flags >= 0);
            assert_eq!(unsafe { libc::fcntl(2, libc::F_SETFL, flags | libc::O_NONBLOCK) }, 0);
            let mut err = std::io::stderr();
            for chunk in [&[b'x'; 4096][..], b"x"] {
                while let Ok(n) = err.write(chunk) { assert!(n > 0); }
                assert_eq!(err.write(chunk).unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
            }
            assert_eq!(unsafe { libc::fcntl(2, libc::F_SETFL, flags) }, 0);
            let params = serde_json::json!({"role":"worker-3","cwd":root,"cmd":"printf 'ran\\n' >> effect; exec /bin/cat","idempotency_key":"warn"});
            let create = || match crate::handlers::dispatch(&d, cys::Request { id: 1.into(), method: "surface.create".into(), params: params.clone() }, None) {
                crate::handlers::Reply::Single(v) => v, _ => panic!("expected a create reply"),
            };
            let reply = create();
            let id = reply["result"]["surface_id"].as_u64().expect("create success");
            assert!(d.get_surface(id).is_some_and(|s| !s.exited.load(Ordering::Acquire)));
            assert_eq!(d.roles.lock().unwrap().get("worker-3"), Some(&id));
            assert_eq!(create()["result"]["surface_id"], id);
            assert_eq!(d.bus.replay_after(0).iter().filter(|e| e["name"] == "surface.created" && e["surface_id"] == id).count(), 1);
            assert!(wait(&root.join("effect")));
            assert_eq!(std::fs::read(root.join("effect")).unwrap(), b"ran\n");
            std::fs::write(root.join("verified"), b"ok").unwrap();
            std::io::stdin().read_exact(&mut [0]).unwrap(); // keep the writer alive through the parent's read
            crate::state::test_stop_daemon(&d);
            return;
        }
        let root = std::env::temp_dir().join(format!("a4094-warning-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap()).hide_console()
            .args(["a4094_warning_full_stderr_allows_create_reply", "--nocapture"]).env(CHILD, &root)
            .stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let effect = wait(&root.join("effect"));
        let before_drain = effect && wait(&root.join("verified"));
        let (sent, line) = std::sync::mpsc::channel();
        let stderr = child.stderr.take().unwrap();
        let drain = std::thread::spawn(move || {
            use std::io::BufRead;
            for s in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(at) = s.find("cysd: topology save failed for role") { let _ = sent.send(s[at..].to_owned()); }
            }
        });
        let warning = line.recv_timeout(Duration::from_secs(10));
        let _ = child.stdin.take().unwrap().write_all(b"x");
        let status = child.wait().unwrap();
        drain.join().unwrap();
        assert!(status.success(), "fixture {status}");
        let warning = warning.expect("recorded warning must reach stderr after draining");
        assert!(warning.contains("\"worker-3\": Is a directory"), "{warning}");
        assert!(effect && before_drain, "effect={effect} create_reply_before_drain={before_drain} {warning}");
        println!("effect=1 create_reply_before_drain=true role_event_and_retry_verified=true {warning}");
    }

    #[cfg(target_os = "macos")]
    fn ordinary_write_fault(journal_fault: bool) {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix3-ordinary", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let old = pane(&d, &slot).unwrap();
        old.exited.store(true, Ordering::Release);
        governance::persist_topology(&d);
        let journal = path.with_file_name("claude-slot-dispositions.json");
        let prior = std::fs::read(&journal).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&prior).unwrap()["generation"], 1);
        let name = std::ffi::CString::new(journal.to_str().unwrap()).unwrap();
        if journal_fault {
            assert_eq!(unsafe { libc::chflags(name.as_ptr(), libc::UF_IMMUTABLE) }, 0);
        } else {
            std::fs::create_dir(path.with_file_name(".claude-slot-topology-a")).unwrap();
        }
        let unrelated = d.create_surface(None, Some("exec /bin/cat".into()), None, Some("unrelated".into()), 24, 80);
        let cwd = path.parent().unwrap();
        let effect = cwd.join("ordinary-effects.txt");
        let id = d.next_id.load(Ordering::SeqCst);
        let (replacement, observed) = create_with_effect(&d, cwd, "worker-3");
        let published = replacement.as_ref().is_ok_and(|seat| seat.id == id && !seat.exited.load(Ordering::Acquire)
            && d.get_surface(id).is_some_and(|s| Arc::ptr_eq(&s, seat))
            && d.roles.lock().unwrap().get("worker-3") == Some(&id));
        let announcements = d.bus.replay_after(0).iter().filter(|e| e["name"] == "surface.created" && e["surface_id"] == id).count();
        let view = restart_view(&d, if journal_fault { "journal-write" } else { "stage-write" });
        if journal_fault { assert_eq!(unsafe { libc::chflags(name.as_ptr(), 0) }, 0); }
        old.exited.store(false, Ordering::Release);
        crate::state::test_stop_daemon(&d);
        let bytes = std::fs::read(effect).unwrap_or_default();
        eprintln!("A4094-ORDINARY fault={} observed={observed} receipt={bytes:?} success={} published={published} announcements={announcements} restart={view:?}",
            if journal_fault { "journal" } else { "stage" }, replacement.is_ok());
        assert_eq!(std::fs::read(journal).unwrap(), prior);
        assert!(observed);
        assert_eq!(bytes, b"ran\n");
        assert_eq!((unrelated.is_ok(), replacement.is_ok(), published, announcements, view),
                   (true, true, true, 1, (true, 1)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a4094_fix3_ordinary_stage_write_fault() { ordinary_write_fault(false); }

    #[cfg(target_os = "macos")]
    #[test]
    fn a4094_fix3_ordinary_journal_write_fault() { ordinary_write_fault(true); }

    #[test]
    fn a4094_decision_unreadable_authority_checks_the_role_before_command_execution() {
        let mut failures = Vec::new();
        for kind in ["receipt", "plain", "primary", "scoped-work", "resolved", "dedup-held", "dedup-plain"] {
            let d = crate::team_gate_tests::tmp_daemon("a4094-decision-manual", false);
            ordinary_desired(&d);
            let dir = crate::state::state_dir(&d.socket_path);
            let generic = kind.starts_with("dedup-");
            if generic {
                d.create_surface(None, Some("exec /bin/cat".into()), None, Some("worker".into()), 24, 80).unwrap();
            }
            let requested = if generic { "worker" } else { "worker-3" };
            let target = if generic { "worker-2" } else { requested };
            if kind != "plain" {
                let (slot, receipt) = pending(&d);
                let mut scope = slot.scope().clone();
                if kind == "scoped-work" {
                    std::fs::remove_file(receipt).unwrap();
                    let mut entry = d.next_queue_entry("fixture".into(), None, "send");
                    entry.claude_slot = Some(super::super::delivery::QueueStamp::new(scope.clone(), 1000, entry.ttl_secs, 0));
                    d.restored_queue.lock().unwrap().push(crate::state::queue_entry_row(scope.surface, &Some(scope.role.clone()), &entry));
                } else if kind != "receipt" {
                    if kind != "resolved" { std::fs::remove_file(receipt).unwrap(); }
                    if kind == "dedup-held" { scope.role = target.into(); }
                    let key = scope.role.clone();
                    let marker = if kind == "resolved" { serde_json::Value::Null } else { serde_json::json!(scope) };
                    std::fs::write(dir.join("topology.json"), serde_json::json!({"entries":[],"governed_recovery":{key:marker}}).to_string()).unwrap();
                }
            }
            std::fs::write(dir.join("claude-slot-dispositions.json"), b"invalid journal").unwrap();
            let id = d.next_id.load(Ordering::SeqCst);
            let (result, observed) = create_with_effect(&d, &dir, requested);
            let exists = d.get_surface(id).is_some();
            let routed = d.roles.lock().unwrap().get(target) == Some(&id);
            let events = d.bus.replay_after(0).iter().filter(|e| e["name"] == "surface.created" && e["surface_id"] == id).count();
            crate::state::test_stop_daemon(&d);
            let effect = std::fs::read(dir.join("ordinary-effects.txt")).unwrap_or_default();
            let held = matches!(kind, "receipt" | "primary" | "scoped-work" | "dedup-held");
            eprintln!("A4094-MANUAL kind={kind} role={target} observed={observed} effect={effect:?} success={} exists={exists} routed={routed} events={events} error={:?}", result.is_ok(), result.as_ref().err());
            let status_ok = match result {
                Ok(_) => !held,
                Err(error) => held && error.contains(target) && error.contains("unreadable recovery journal")
                    && error.contains("governed status unknown") && error.lines().count() == 1,
            };
            let expected_effect = if held { &b""[..] } else { &b"ran\n"[..] };
            if !status_ok || (observed, exists, routed, events, effect.as_slice()) !=
                (!held, !held, !held, usize::from(!held), expected_effect) { failures.push(kind); }
        }
        assert!(failures.is_empty(), "unexpected manual create outcomes: {failures:?}");
    }

    #[test]
    fn a4094_fix3_unavailable_journal_cannot_reuse_selected_bank() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix3-bank", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let _old = pane(&d, &slot).unwrap();
        let journal = path.with_file_name("claude-slot-dispositions.json");
        let backup = path.with_file_name("fixture-journal-backup");
        std::fs::rename(&journal, &backup).unwrap();
        std::fs::create_dir(&journal).unwrap();
        governance::persist_topology(&d);
        let bank_reused = path.with_file_name(".claude-slot-topology-b").exists();
        std::fs::remove_dir(&journal).unwrap();
        std::fs::rename(backup, journal).unwrap();
        let view = restart_view(&d, "journal-restored");
        crate::state::test_stop_daemon(&d);
        assert_eq!((bank_reused,view),(false,(true,1)));
    }

    #[test]
    fn a4094_fix3_invalid_journal_without_primary_fences_desired_role() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix3-unknown", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let _old = pane(&d, &slot).unwrap();
        let journal = path.with_file_name("claude-slot-dispositions.json");
        std::fs::write(&journal, b"invalid journal").unwrap();
        std::fs::remove_file(path.with_file_name("topology.json")).unwrap();
        let view = restart_view(&d, "unknown");
        governance::persist_topology(&d);
        let preserved = std::fs::read(journal).unwrap() == b"invalid journal";
        crate::state::test_stop_daemon(&d);
        assert_eq!((view,preserved),((true,1),true));
    }

    /// 0156-ROSTER: the restore program now reads the copy of a roster that is gone, so the hold must read the same names.
    #[test]
    fn roster404_a_roster_left_only_as_its_copy_still_fences_its_roles() {
        let d = crate::team_gate_tests::tmp_daemon("roster404-copy", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let _old = pane(&d, &slot).unwrap();
        let roster = path.with_file_name("phoenix").join("desired_roster.json");
        std::fs::rename(&roster, roster.with_file_name("desired_roster.json.bak")).unwrap();
        std::fs::write(path.with_file_name("claude-slot-dispositions.json"), b"invalid journal").unwrap();
        std::fs::remove_file(path.with_file_name("topology.json")).unwrap();
        let view = restart_view(&d, "roster-copy");
        crate::state::test_stop_daemon(&d);
        assert_eq!(view, (true, 1));
    }

    #[test]
    fn a4094_fix2_uncommitted_receipt_keeps_ordinary_role_recoverable() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix2-prepare", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let expired = readiness::Gate::new(slot.receipt().unwrap(), None, 0);
        std::fs::write(path, expired.recovery_record().unwrap()).unwrap();
        assert_eq!(restart_view(&d, "prepared"), (false, 0));
    }

    #[test]
    fn a4094_fix2_failed_topology_rename_leaves_ordinary_recovery_open() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix2-interrupted", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let topology = path.with_file_name("topology.json");
        std::fs::create_dir(&topology).unwrap();
        assert!(pane(&d, &slot).is_err());
        std::fs::remove_dir(topology).unwrap();
        assert_eq!(restart_view(&d, "interrupted"), (false, 0));
    }

    #[test]
    fn a4094_fix2_committed_role_fences_without_primary_topology() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix2-commit", false);
        ordinary_desired(&d);
        let (slot, path) = pending(&d);
        let _published = pane(&d, &slot).unwrap();
        std::fs::remove_file(path.with_file_name("topology.json")).unwrap();
        let view = restart_view(&d, "committed");
        crate::state::test_stop_daemon(&d);
        assert_eq!(view, (true, 1));
    }

    #[test]
    fn a4094_fix2_retained_predecessor_cannot_fence_exited_ordinary_replacement() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-fix2-replace", false);
        ordinary_desired(&d);
        let (slot, _) = pending(&d);
        let old = pane(&d, &slot).unwrap();
        old.exited.store(true, Ordering::Release);
        governance::persist_topology(&d);
        let ordinary = d.create_surface(None, Some("exec /bin/cat".into()), None, Some("worker-3".into()), 24, 80).unwrap();
        assert_eq!(d.roles.lock().unwrap().get("worker-3"), Some(&ordinary.id));
        assert_ne!(old.id, ordinary.id);
        ordinary.exited.store(true, Ordering::Release);
        d.create_surface(None, Some("exec /bin/cat".into()), None, Some("unrelated".into()), 24, 80).unwrap();
        let view = restart_view(&d, "replacement");
        old.exited.store(false, Ordering::Release);
        ordinary.exited.store(false, Ordering::Release);
        crate::state::test_stop_daemon(&d);
        assert_eq!(view, (false, 0));
    }

    #[test]
    fn a4094_fix1_m3_exit_snapshot_and_restart_keep_fence_and_notice() {
        let d = crate::team_gate_tests::tmp_daemon("a4094-grace", false);
        let (slot, path) = pending(&d);
        let s = pane(&d, &slot).unwrap();
        s.exited.store(true, Ordering::Release);
        governance::persist_topology(&d);
        let restarted = Daemon::new(d.socket_path.clone());
        super::super::fence_startup_recovery(&restarted);
        let fenced = restarted.tombstones.lock().unwrap().contains("worker-3");
        restarted.roles.lock().unwrap().insert("master".into(), 99);
        super::super::flush_recovery_notices(&restarted);
        let notices = restarted
            .feed_items
            .lock()
            .unwrap()
            .iter()
            .filter(|item| item.kind == "claude_slot_held")
            .count();
        assert!(path.is_file());
        s.exited.store(false, Ordering::Release);
        crate::state::test_stop_daemon(&d);
        crate::state::test_stop_daemon(&restarted);
        assert_eq!((fenced, notices), (true, 1));
    }
}
