// Included only by handlers::tests. A6644: `cys node-recover` of a head brings a dead seat back with its role text. The command
// asks `surface.recover_begin` before it types anything; only what was let through there may register the agent once more.
use super::*;

/// A seat with a registered claude whose agent was seen and has ended.
fn dead_seat(daemon: &Arc<Daemon>, role: &str) -> Arc<crate::state::Surface> {
    let seat = daemon.get_surface(make_surface(daemon, Some(role))).unwrap();
    *seat.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
    seat.agent_seen.store(true, Ordering::Relaxed);
    seat.agent_exit_notified.store(true, Ordering::Relaxed);
    seat
}

fn caller(daemon: &Arc<Daemon>, role: Option<&str>, pid: u32) -> u32 {
    let sid = make_surface(daemon, role);
    bind_caller(daemon, pid, sid);
    pid
}

fn begin(daemon: &Arc<Daemon>, sid: u64, agent: &str, caller_pid: Option<u32>) -> Value {
    let req = Request { id: json!(1), method: "surface.recover_begin".into(), params: json!({"surface_id": sid, "agent": agent}) };
    let Reply::Single(r) = dispatch(daemon, req, caller_pid) else { panic!("expected single reply") };
    r
}

fn refused(r: &Value) -> bool {
    r["ok"] == json!(false) && r["error"]["code"] == json!("recover_denied")
}

/// What the watchdog does when it sees the agent that the recovery has just started.
fn seen_alive(seat: &crate::state::Surface) {
    seat.agent_seen.store(true, Ordering::Relaxed);
    seat.agent_exit_notified.store(false, Ordering::Relaxed);
    seat.bump_agent_epoch();
}

#[test]
fn a6644_1_a_head_recovers_the_dead_seat_of_its_department() {
    for role in ["master", "cso"] {
        for watchdog_was_faster in [false, true] {
            let daemon = claim_daemon();
            let seat = dead_seat(&daemon, "worker-1");
            let head = caller(&daemon, Some(role), 991_601);
            let r = begin(&daemon, seat.id, "claude", Some(head));
            assert_eq!(r["ok"], json!(true), "{role}: {r}");
            if watchdog_was_faster {
                seen_alive(&seat); // between the start line and the registration
            }
            let r = set_meta(&daemon, seat.id, "claude", Some(head));
            assert_eq!(r["ok"], json!(true), "{role}, watchdog first {watchdog_was_faster}: {r}");
            seen_alive(&seat);
            let r = set_meta(&daemon, seat.id, "claude", Some(head));
            assert_eq!(r["error"]["code"], json!("meta_denied"), "the permission serves one registration: {r}");
        }
    }
}

#[test]
fn a6644_2_a_stranger_is_refused_as_before() {
    let daemon = claim_daemon();
    let seat = dead_seat(&daemon, "worker-1");
    // a reviewer's window never gets this far: the reviewer fence stops it before every command (reviewer_fence_tests)
    for (role, pid) in [(Some("worker-2"), 991_611), (None, 991_613)] {
        let stranger = caller(&daemon, role, pid);
        let r = begin(&daemon, seat.id, "claude", Some(stranger));
        assert!(refused(&r), "{role:?}: {r}");
        let r = set_meta(&daemon, seat.id, "claude", Some(stranger));
        assert_eq!(r["error"]["code"], json!("meta_denied"), "{role:?}: {r}");
    }
    // the permission of a head serves its own process only
    let head = caller(&daemon, Some("master"), 991_614);
    let r = begin(&daemon, seat.id, "claude", Some(head));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = set_meta(&daemon, seat.id, "claude", Some(991_611));
    assert_eq!(r["error"]["code"], json!("meta_denied"), "a worker used the head's permission: {r}");
    assert!(seat.agent_exit_notified.load(Ordering::Relaxed), "a refused call has touched the death watch");
}

#[test]
fn a6644_3_a_head_of_another_department_is_refused() {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            OF_ANOTHER_DEPARTMENT.with(|c| c.set(None));
        }
    }
    let daemon = claim_daemon();
    let seat = dead_seat(&daemon, "worker-1");
    let outside = 4_294_000_061_u32; // a process without a seat in this daemon
    let _off = Off;
    OF_ANOTHER_DEPARTMENT.with(|c| c.set(Some(true)));
    let r = begin(&daemon, seat.id, "claude", Some(outside));
    assert!(refused(&r), "{r}");
    // the head office sets a department up with `cys boot`: that step stays as it was
    let params = json!({"surface_id": seat.id, "agent": "claude", "boot": true});
    let req = Request { id: json!(1), method: "surface.recover_begin".into(), params };
    let Reply::Single(r) = dispatch(&daemon, req, Some(outside)) else { panic!("expected single reply") };
    assert_eq!(r["ok"], json!(true), "{r}");
    // this daemon's own recovery and a plain terminal have no seat either: as before
    OF_ANOTHER_DEPARTMENT.with(|c| c.set(Some(false)));
    for own in [Some(outside), None] {
        let r = begin(&daemon, seat.id, "claude", own);
        assert_eq!(r["ok"], json!(true), "{own:?}: {r}");
        let r = set_meta(&daemon, seat.id, "claude", own);
        assert_eq!(r["ok"], json!(true), "{own:?}: {r}");
        seat.agent_seen.store(true, Ordering::Relaxed);
        seat.agent_exit_notified.store(true, Ordering::Relaxed);
    }
}

#[test]
fn a6644_4_a_living_seat_is_never_replaced() {
    use crate::governance::SeatState;
    let daemon = claim_daemon();
    let seat = dead_seat(&daemon, "worker-1");
    let head = caller(&daemon, Some("master"), 991_631);
    seen_alive(&seat);
    let epoch = seat.agent_epoch.load(Ordering::Relaxed);
    let r = begin(&daemon, seat.id, "claude", Some(head));
    assert!(refused(&r), "{r}");
    let r = set_meta(&daemon, seat.id, "claude", Some(head));
    assert_eq!(r["error"]["code"], json!("meta_denied"), "{r}");
    assert!(seat.agent_seen.load(Ordering::Relaxed), "the death watch was reset");
    assert_eq!(seat.agent_epoch.load(Ordering::Relaxed), epoch, "the seat counts as a new agent");
    // never seen yet: only a seat that is known to be an empty shell
    seat.agent_seen.store(false, Ordering::Relaxed);
    for (state, free) in [(SeatState::Occupied, false), (SeatState::Unknown, false), (SeatState::Empty, true)] {
        seat.seat_cache.store(state.as_u8(), Ordering::Relaxed);
        let r = begin(&daemon, seat.id, "claude", Some(head));
        assert_eq!((refused(&r), r["ok"] == json!(true)), (!free, free), "seat {}: {r}", state.as_u8());
    }
}

#[test]
fn a6644_5_another_agent_is_refused() {
    let daemon = claim_daemon();
    let seat = dead_seat(&daemon, "worker-1");
    let head = caller(&daemon, Some("master"), 991_641);
    let r = begin(&daemon, seat.id, "codex", Some(head));
    assert!(refused(&r), "{r}");
    let r = begin(&daemon, seat.id, "claude", Some(head));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = set_meta(&daemon, seat.id, "codex", Some(head));
    assert_eq!(r["error"]["code"], json!("meta_denied"), "asked for claude, registered codex: {r}");
    assert_eq!(seat.agent_meta.lock().unwrap().as_ref().map(|(n, _)| n.clone()), Some("claude".into()));
}

/// The dead seat in a real window: a shell with job control runs `script` and then waits for keys.
#[cfg(unix)]
fn dead_seat_in_a_window(daemon: &Arc<Daemon>, script: &str) -> Arc<crate::state::Surface> {
    let line = format!("exec /bin/sh -c 'set -m; {script}; read x'");
    let seat = daemon.create_surface(None, Some(line), None, Some("worker-1".into()), 24, 80).expect("create surface");
    daemon.surfaces.lock().unwrap().insert(seat.id, seat.clone());
    *seat.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
    seat.agent_seen.store(true, Ordering::Relaxed);
    seat.agent_exit_notified.store(true, Ordering::Relaxed);
    seat
}

#[cfg(unix)]
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !is_so() {
        assert!(start.elapsed().as_secs() < 60, "not reached in 60 s: {what}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The agent has ended and a person runs another program in its window (vim, ssh): the start line would go into that program.
#[cfg(unix)]
#[test]
fn a6644_6_a_program_in_front_of_a_dead_seat_is_not_typed_into() {
    let daemon = claim_daemon();
    let seat = dead_seat_in_a_window(&daemon, "sleep 120");
    until("the program is in front", || {
        crate::governance::surface_shell_foreground(&seat).is_err_and(|e| e.contains("another program"))
    });
    let head = caller(&daemon, Some("master"), 991_651);
    for who in [Some(head), None] {
        let r = begin(&daemon, seat.id, "claude", who); // None = this daemon's own recovery, a plain terminal
        assert!(refused(&r), "{who:?}: {r}");
        let says = r["error"]["message"].as_str().unwrap_or("");
        assert!(says.contains("another program") && says.contains("end that program"), "it must say what to do: {r}");
    }
    let r = set_meta(&daemon, seat.id, "claude", Some(head));
    assert_eq!(r["error"]["code"], json!("meta_denied"), "{r}");
    // typed in that window itself, `cys node-recover` is the program in front
    bind_caller(&daemon, 991_652, seat.id);
    let r = begin(&daemon, seat.id, "claude", Some(991_652));
    assert_eq!(r["ok"], json!(true), "{r}");
}

/// Control, the same before and after: what runs in the background of the window does not make a dead seat unrecoverable.
#[cfg(unix)]
#[test]
fn a6644_7_a_child_left_behind_does_not_stop_a_recovery() {
    use crate::governance::{seat_state, surface_shell_foreground, SeatState};
    for (what, script, state) in [
        ("a child of the dead agent", r#"/bin/sh -c "sleep 120 & echo kid=\$!.""#, SeatState::Empty),
        ("a job of the shell", "sleep 120 & echo kid=$!.", SeatState::Occupied),
    ] {
        let daemon = claim_daemon();
        let seat = dead_seat_in_a_window(&daemon, script);
        let mut kid = 0;
        until(what, || {
            let screen = seat.parser.lock().unwrap().screen().contents();
            kid = screen.split("kid=").skip(1).find_map(|r| r.split_once('.')?.0.parse().ok()).unwrap_or(0);
            kid > 0 && surface_shell_foreground(&seat).is_ok()
        });
        let mut sys = sysinfo::System::new();
        until("the seat state that the watchdog would write", || {
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            seat_state(&sys, &seat) == state
        });
        assert_eq!(unsafe { libc::kill(kid, 0) }, 0, "{what} runs no more, the test shows nothing");
        seat.seat_cache.store(state.as_u8(), Ordering::Relaxed);
        let head = caller(&daemon, Some("master"), 991_661);
        let r = begin(&daemon, seat.id, "claude", Some(head));
        unsafe { libc::kill(kid, libc::SIGTERM) };
        assert_eq!(r["ok"], json!(true), "{what}: {r}");
    }
}

/// Not on unix: which program is in front cannot be asked there, so every child of the shell counts.
#[cfg(not(unix))]
#[test]
fn a6644_6_an_occupied_window_of_a_dead_seat_is_not_typed_into() {
    use crate::governance::SeatState;
    let daemon = claim_daemon();
    let seat = dead_seat(&daemon, "worker-1");
    let head = caller(&daemon, Some("master"), 991_651);
    for (state, free) in [(SeatState::Occupied, false), (SeatState::Unknown, true), (SeatState::Empty, true)] {
        seat.seat_cache.store(state.as_u8(), Ordering::Relaxed);
        let r = begin(&daemon, seat.id, "claude", Some(head));
        assert_eq!((refused(&r), r["ok"] == json!(true)), (!free, free), "seat {}: {r}", state.as_u8());
    }
}

#[test]
fn a6644_3_the_nearest_daemon_above_the_caller_decides() {
    // (process, its parent, the parent's name); this daemon is 50
    let above = |table: &'static [(u32, u32, &'static str)]| move |pid: u32| table.iter().find(|r| r.0 == pid).map(|r| (r.1, r.2.to_string()));
    for (what, table, other) in [
        ("a seat of another department", &[(9, 8, "zsh"), (8, 40, "cysd"), (40, 1, "launchd")][..], true),
        ("on Windows", &[(9, 8, "cmd.exe"), (8, 40, "cysd.exe")][..], true),
        ("our own recovery", &[(9, 50, "cysd"), (50, 1, "launchd")][..], false),
        ("ours, started from a window of another department", &[(9, 50, "cysd"), (50, 8, "zsh"), (8, 40, "cysd")][..], false),
        ("a scratch daemon in the seat of the caller", &[(9, 8, "zsh"), (8, 40, "cysd"), (50, 8, "zsh"), (40, 1, "launchd")][..], false),
        ("a plain terminal", &[(9, 8, "zsh"), (8, 7, "Terminal"), (7, 1, "launchd")][..], false),
        ("nothing to read", &[(1, 0, "")][..], false),
        ("a circle", &[(9, 8, "zsh"), (8, 9, "zsh")][..], false),
    ] {
        assert_eq!(under_another_daemon(9, 50, above(table)), other, "{what}");
    }
}
