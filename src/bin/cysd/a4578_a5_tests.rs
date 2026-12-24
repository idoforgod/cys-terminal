//! A4578 A5 P4, the stop (W2 worker-5). Rulings in round/tickets-0156: HEAD-RULING-A4578-A5-P4-STOP-684.md + ADD1,
//! HEAD-RULING-A5-P4-RED-V2-684.md, HEAD-RULING-A5-P3-CLOSED-P4-GO-697.md.
//! One stop for every case: save, freeze, Ctrl-C to every pane at once, a second one 0.3 s later, 30 s for each pane to
//! exit, then the kill. 98945850: shutdown_cleanup (main.rs) kills the scoped groups only and sends nothing to the panes.
#![cfg(all(test, unix))] // the module line has it too; the window-policy census of lib.rs reads each file alone
use crate::governance::{run_forced_stop, StopOps};
use crate::state::{Daemon, Surface};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

pub(crate) fn scratch(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("a5p4-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

pub(crate) fn daemon_in(dir: &Path) -> Arc<Daemon> {
    crate::delivery::tests::isolate_state_dir_for_thread("a5p4");
    Daemon::new(dir.join("cysd.sock"))
}

/// A pane that runs `script` under /bin/sh (no single quote in it), kept as the pane's own process.
pub(crate) fn pane(daemon: &Arc<Daemon>, role: Option<&str>, script: &str) -> Arc<Surface> {
    let s = daemon
        .create_surface(None, Some(format!("exec /bin/sh -c '{script}'")), None, role.map(String::from), 24, 80)
        .expect("create surface");
    daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
    s
}

/// The pane's process is still running (not exited, not reaped).
fn runs(s: &Surface) -> bool {
    s.child.lock().map(|mut c| matches!(c.try_wait(), Ok(None))).unwrap_or(false)
}

/// INT3 R5: until every pane has set its trap (each script writes its file right after `trap`), in place of a fixed 1500 ms pause
/// that a loaded machine can outlast (a Ctrl-C before the trap ends the pane).
fn trapped(files: &[PathBuf]) {
    let until = Instant::now() + Duration::from_secs(60);
    while !files.iter().all(|f| f.exists()) {
        assert!(Instant::now() < until, "a pane did not set its trap within 60 s: {files:?}"); // wallclock: guard ends only a wait for a pane that never starts; the row's own checks decide
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn within(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    cond()
}

/// Ends what a red run leaves behind, so no pane outlives its test.
struct Panes(Vec<Arc<Surface>>);
impl Drop for Panes {
    fn drop(&mut self) {
        let mut sys = sysinfo::System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        for s in &self.0 {
            for (pid, _) in crate::governance::collect_descendants_guarded(&sys, s.pid) {
                crate::governance::kill_pid(pid);
            }
            if let Ok(mut c) = s.child.lock() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

/// Row 29 (process). One pane ignores Ctrl-C and would live 60 s: it gets its 30 s, then the kill. Gone between 28 s (not
/// cold) and 50 s (not left to run on).
#[test]
fn a4578_a5_stop_r1_a_pane_ignoring_ctrl_c_is_killed_at_30s() {
    let dir = scratch("r1");
    let daemon = daemon_in(&dir);
    let ready = dir.join("trapped");
    let p = pane(&daemon, Some("worker-1"), &format!("trap \"\" INT; : > {}; /bin/sleep 60; exit 0", ready.display()));
    let guard = Panes(vec![p.clone()]);
    trapped(&[ready]);
    assert!(runs(&p), "CONTROL: the pane did not start");
    let started = Instant::now();
    let d = Arc::clone(&daemon);
    let stop = std::thread::spawn(move || crate::shutdown_cleanup(&d, "a5-p4-r1"));
    let gone = within(Duration::from_secs(75), || !runs(&p)).then(|| started.elapsed().as_secs_f64());
    drop(guard);
    let _ = stop.join();
    let gone = gone.expect("the pane was still there after 75 s");
    assert!(gone >= 28.0, "a pane was killed cold, {gone:.1} s after the stop began (its 30 s after Ctrl-C were not given)"); // wallclock: guard a lower bound: a slow machine only makes it longer
    assert!(gone < 50.0, "a pane that ignores Ctrl-C lived past its 30 s: gone after {gone:.1} s");
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    CtrlC,
    Kill,
}

/// Panes on a clock in milliseconds. One look shows every pane (one process table) and costs `look`; `exits` = when a pane
/// exits after its first Ctrl-C (None = never).
struct Fake {
    t: u64,
    look: u64,
    calls: u64,
    exits: Vec<Option<u64>>,
    first: Vec<Option<u64>>,
    dead: Vec<bool>,
    log: Vec<(u64, usize, Act)>,
}

impl Fake {
    fn new(look: u64, exits: &[Option<u64>]) -> Self {
        let n = exits.len();
        Fake { t: 0, look, calls: 0, exits: exits.to_vec(), first: vec![None; n], dead: vec![false; n], log: Vec::new() }
    }
    fn tick(&mut self) {
        self.calls += 1;
        assert!(self.t < 1_000_000 && self.calls < 100_000, "the stop never ended: {:?}", self.log);
    }
    fn times(&self, i: usize, a: Act) -> Vec<u64> {
        self.log.iter().filter(|(_, p, x)| *p == i && *x == a).map(|(t, _, _)| *t).collect()
    }
}

impl StopOps for Fake {
    fn now_ms(&self) -> u64 {
        self.t
    }
    fn ctrl_c(&mut self, i: usize) {
        self.tick();
        self.first[i].get_or_insert(self.t);
        self.log.push((self.t, i, Act::CtrlC));
    }
    fn alive(&mut self) -> Vec<bool> {
        self.tick();
        self.t += self.look;
        (0..self.exits.len())
            .map(|i| !self.dead[i] && !matches!((self.first[i], self.exits[i]), (Some(c), Some(e)) if self.t >= c + e))
            .collect()
    }
    fn kill(&mut self, i: usize) {
        self.tick();
        self.dead[i] = true;
        self.log.push((self.t, i, Act::Kill));
    }
    fn pause(&mut self, ms: u64) {
        self.tick();
        self.t += ms.max(1);
    }
}

/// Row 31 (unit). Looks that cost 7 s each (a slow process table on a loaded Mac); panes that exit never, at 31 s, at 40 s
/// and at 5 s after their Ctrl-C. First Ctrl-C to all at second 0, the second to all at 0.3 s, no kill before a pane's own
/// 30 s, nothing left at 45 s, and a pane that exited is never killed.
#[test]
fn a4578_a5_stop_r3_looks_of_7s_kill_no_pane_before_its_30s_and_all_are_gone_by_45s() {
    let mut f = Fake::new(7_000, &[None, Some(31_000), Some(40_000), Some(5_000), None]);
    run_forced_stop(5, &mut f);
    for i in 0..5 {
        assert_eq!(f.times(i, Act::CtrlC), vec![0, 300], "pane {i}: Ctrl-C at 0 and at 0.3 s: {:?}", f.log);
        let k = f.times(i, Act::Kill);
        assert!(k.len() <= 1 && k.iter().all(|t| (30_000..=45_000).contains(t)), "pane {i}: kill times {k:?}: {:?}", f.log);
        let exited = f.exits[i].is_some_and(|e| e <= 45_000);
        assert!(k.len() == 1 || exited, "pane {i} is still there at 45 s: {:?}", f.log);
    }
    assert!(f.times(3, Act::Kill).is_empty(), "pane 3 exited at 5 s and was killed: {:?}", f.log);
    assert!(f.t <= 45_000, "the stop took {} ms", f.t);
    // Control: every pane exits at once -> no kill, and the stop does not sit out the 30 s.
    let mut q = Fake::new(10, &[Some(1), Some(1)]);
    run_forced_stop(2, &mut q);
    assert!(q.log.iter().all(|(_, _, a)| *a == Act::CtrlC) && q.t < 2_000, "{} ms, {:?}", q.t, q.log);
}

/// Row 32 (process), on a PAUSED daemon (the stop pauses it; P4-TWO-CHECKS-703.md check 1): every live pane gets exactly two
/// Ctrl-C. Each pane writes one line per SIGINT and goes on running.
#[test]
fn a4578_a5_stop_r5_a_stop_signal_sends_ctrl_c_twice_to_every_live_pane() {
    let dir = scratch("r5");
    let daemon = daemon_in(&dir);
    let marks: Vec<PathBuf> = (0..3).map(|i| dir.join(format!("int-{i}"))).collect();
    let panes: Vec<_> = marks
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let script = format!("trap \"echo int >> {0}\" INT; : > {0}.trapped; while :; do read x; done", m.display());
            pane(&daemon, Some(&format!("worker-{i}")), &script)
        })
        .collect();
    let guard = Panes(panes.clone());
    trapped(&marks.iter().map(|m| PathBuf::from(format!("{}.trapped", m.display()))).collect::<Vec<_>>());
    assert!(panes.iter().all(|p| runs(p)), "CONTROL: a pane did not start");
    daemon.set_paused(true);
    let d = Arc::clone(&daemon);
    let stop = std::thread::spawn(move || crate::shutdown_cleanup(&d, "signal"));
    let got = || marks.iter().map(|m| std::fs::read_to_string(m).unwrap_or_default().lines().count()).collect::<Vec<_>>();
    within(Duration::from_secs(10), || got().iter().all(|n| *n >= 2));
    let first = got();
    std::thread::sleep(Duration::from_secs(2)); // a third one would show here
    let n = got();
    drop(guard);
    let _ = stop.join();
    let none: Vec<usize> = (0..3).filter(|&i| first[i] == 0).collect();
    assert!(none.is_empty(), "panes {none:?} got no Ctrl-C within 10 s of the stop"); // wallclock: guard the stop sends its Ctrl-C at once; 10 s only ends a wait, and the 2 s after it only gives a wrong third Ctrl-C time to show (a slow machine cannot lower a count read at 2)
    assert_eq!(n, vec![2, 2, 2], "Ctrl-C per live pane");
}

/// Row 33 (process; head 697, 2026-12-17: "a frozen daemon that still counts as alive blocks every new one"). A lock of the save
/// path is poisoned, as a caught watchdog panic leaves it: the stop still sets its flag, takes the socket file away, sends
/// every pane its two Ctrl-C and ends. 07b0d902: the stop's thread dies at that lock; nothing of it happens and the daemon stays.
#[test]
fn a4578_a5_stop_r6_a_poisoned_lock_neither_keeps_the_daemon_nor_the_ctrl_c() {
    let dir = scratch("r6");
    let daemon = daemon_in(&dir);
    let mark = dir.join("int");
    let p = pane(&daemon, Some("worker-1"), &format!("trap \"echo int >> {0}\" INT; : > {0}.trapped; while :; do read x; done", mark.display()));
    let guard = Panes(vec![p.clone()]);
    trapped(&[PathBuf::from(format!("{}.trapped", mark.display()))]);
    assert!(runs(&p), "CONTROL: the pane did not start");
    let d = Arc::clone(&daemon);
    let _ = std::thread::spawn(move || {
        let _held = d.tombstones.lock().unwrap();
        panic!("expected by this row: it poisons a lock that persist_topology takes");
    })
    .join();
    assert!(daemon.tombstones.is_poisoned(), "CONTROL: the lock is not poisoned");
    std::fs::write(&daemon.socket_path, "").unwrap(); // stands for the socket file
    let (tx, over) = mpsc::channel();
    crate::begin_stop(Arc::clone(&daemon), "signal", crate::STOP_END, move || { let _ = tx.send(()); });
    let ended = over.recv_timeout(Duration::from_secs(45)).is_ok();
    let ints = std::fs::read_to_string(&mark).unwrap_or_default().lines().count();
    drop(guard);
    assert!(ended, "the stop never ended after a panic on its save path: the daemon stays, frozen");
    assert_eq!(ints, 2, "Ctrl-C for the pane");
    assert!(daemon.stopping.load(std::sync::atomic::Ordering::SeqCst), "the stopping flag is not set");
    assert!(!daemon.socket_path.exists(), "the socket file is still there");
}

/// Z1 (P4 review round 1). The save path waits for a lock that nobody gives back: the process still ends, at the stop's own limit
/// (3 s here, 44 s in both callers: before cys-dept's kill and the app's 45 s). c9144b31: the stop waits for ever.
#[test]
fn a4578_a5_stop_r7_a_stop_that_waits_for_ever_still_ends_the_process() {
    let dir = scratch("r7");
    let daemon = daemon_in(&dir);
    let held = daemon.topology_write.lock().unwrap();
    let (tx, over) = mpsc::channel();
    let t = Instant::now();
    crate::begin_stop(Arc::clone(&daemon), "signal", Duration::from_secs(3), move || { let _ = tx.send(()); });
    let ended = over.recv_timeout(Duration::from_secs(15)).is_ok();
    let (took, flag) = (t.elapsed(), daemon.stopping.load(std::sync::atomic::Ordering::SeqCst));
    drop(held);
    assert!(ended, "the stop waits for a lock and the process never ends");
    assert!(took >= Duration::from_secs(3), "ended before its limit: {took:?}");
    assert!(!flag, "CONTROL: the save path did not wait for the lock");
    assert_eq!(crate::STOP_END, Duration::from_secs(44));
    assert_eq!(include_str!("main.rs").matches(", STOP_END, || std::process::exit(0))").count(), 2, "both callers");
}

/// Z2 (P4 review round 1). A `system.resume` during the stop opens no queue; before the stop it does. c9144b31: it does in both.
#[test]
fn a4578_a5_stop_r8_a_late_resume_does_not_open_the_queues_during_the_stop() {
    let dir = scratch("r8");
    let daemon = daemon_in(&dir);
    let paused = || daemon.paused.load(std::sync::atomic::Ordering::SeqCst);
    daemon.set_paused(true);
    daemon.set_paused(false);
    assert!(!paused(), "CONTROL: a resume before the stop");
    crate::governance::freeze_for_stop(&daemon);
    daemon.set_paused(false);
    assert!(paused(), "a late resume opened the queues during the stop");
}

/// The M1+M2 child: a daemon with the real watchdog loop in a copy of this test binary; its `cys` is a stand-in beside it.
#[test]
#[ignore = "child of a4578_a5_stop_m1_m2: runs only when A5_STOP_CHILD=1"]
fn a4578_a5_stop_child() {
    if std::env::var("A5_STOP_CHILD").as_deref() != Ok("1") {
        return;
    }
    let root = PathBuf::from(std::env::var("A5_STOP_ROOT").expect("A5_STOP_ROOT"));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let _in = rt.enter();
    let dir = root.join("lane");
    std::fs::create_dir_all(&dir).unwrap();
    let daemon = daemon_in(&dir);
    let (topo, queue, pause) = (dir.join("topology.json"), dir.join("queue-state.json"), dir.join("autopilot.json"));
    let (snap, agent) = (root.join("topology-at-first-ctrl-c"), root.join("bin/claude"));
    let text = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    let count = |name: &str| daemon.bus.tail(5000).iter().filter(|e| e["name"] == name).count();
    let recovers = || text(&root.join("cys-calls")).lines().filter(|l| l.starts_with("node-recover ")).count();
    let entry = |s: &Surface, t: &str| s.pending_queue.lock().unwrap().push_back(daemon.next_queue_entry(t.into(), None, "test"));
    let as_claude = |s: &Surface, i: usize| {
        *s.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
        *s.agent_session_id.lock().unwrap() = Some(format!("conv-{i}"));
        *s.claude_config_dir.lock().unwrap() = Some(format!("/Users/x/.cys/claude-{i}"));
    };
    // Three seats that exit at once on Ctrl-C; the first one copies the saved list at that moment.
    let seats: Vec<_> = (1..=3)
        .map(|i| {
            let note = if i == 1 { format!("/bin/cp {} {}; ", topo.display(), snap.display()) } else { String::new() };
            let s = pane(&daemon, Some(&format!("worker-{i}")), &format!("trap \"{note}exit 0\" INT; while :; do /bin/sleep 1; done"));
            as_claude(&s, i);
            s
        })
        .collect();
    // A seat whose agent exits on Ctrl-C while its shell stays: the case that gives "agent died" and the restart.
    let shell = pane(&daemon, Some("worker-4"), &format!("trap : INT; {} 600; while :; do read x; done", agent.display()));
    as_claude(&shell, 4);
    // The same death before the stop: its agent ends by itself after about 12 s (positive control).
    let ctl = pane(&daemon, Some("worker-5"), &format!("trap : INT; {} 12; while :; do read x; done", agent.display()));
    as_claude(&ctl, 5);
    // A plain pane that takes queued messages and ignores Ctrl-C, so the stop lasts its 30 s.
    let stubborn = pane(&daemon, None, "trap \"\" INT; /bin/sleep 600; exit 0");
    let mut all = seats.clone();
    all.extend([shell.clone(), ctl.clone(), stubborn.clone()]);
    let guard = Panes(all);
    crate::governance::spawn_watchdog(Arc::clone(&daemon));
    entry(&stubborn, "control-entry");
    let ctl_delivered = within(Duration::from_secs(90), || count("queue.delivered") >= 1);
    let ctl_exited = within(Duration::from_secs(90), || count("agent.exited") >= 1 && recovers() >= 1);
    let ctl_alert = within(Duration::from_secs(90), || count("master.deadman") >= 1);
    let seen = within(Duration::from_secs(60), || shell.agent_seen.load(std::sync::atomic::Ordering::Relaxed));
    let before = [count("queue.delivered"), count("agent.exited"), recovers(), count("master.deadman")];
    let pause_before = text(&pause);
    entry(&seats[0], "kept-on-a-seat-that-exits");
    entry(&stubborn, "kept-on-the-stubborn-pane");
    std::fs::write(&topo, "sentinel").unwrap();
    std::fs::write(&queue, "sentinel").unwrap();
    let started = Instant::now();
    let d = Arc::clone(&daemon);
    let stop = std::thread::spawn(move || crate::shutdown_cleanup(&d, "signal"));
    let signalled = within(Duration::from_secs(15), || snap.exists());
    let mut secs = 0.0;
    if signalled {
        within(Duration::from_secs(10), || seats.iter().all(|s| !runs(s)));
        crate::governance::persist_topology(&daemon); // what a close or an exit does during the stop: must not be written
        daemon.persist_queue_state();
        let _ = stop.join();
        secs = started.elapsed().as_secs_f64();
        std::thread::sleep(Duration::from_secs(7)); // one more watchdog look after the stop
    }
    let after = [count("queue.delivered"), count("agent.exited"), recovers(), count("master.deadman")];
    let out = json!({"ctl_delivered": ctl_delivered, "ctl_exited": ctl_exited, "ctl_alert": ctl_alert, "agent_seen": seen, "signalled": signalled,
        "secs": secs, "snap": text(&snap), "topo": text(&topo), "queue": text(&queue), "before": before, "after": after,
        "pause_same": pause_before == text(&pause), "stubborn_runs": runs(&stubborn)});
    println!("\nA5STOP {out}");
    drop(guard);
    std::process::exit(0); // the watchdog thread never ends by itself
}

/// Rows M1+M2 (process, child). M1: the topology and the queues are saved before the first Ctrl-C and never written after
/// it: three seats that exit at once are still in the saved list with conversation and folder, waiting entries still there.
/// M2: during the 30 s (a pane ignores Ctrl-C; the watchdog looks every 5 s) no delivery, no "agent died", no restart, no
/// dead-role alert (worker-1 is watched and exits; the alert needs three looks). Positive control in the same child before the
/// stop: one of each (the alert for worker-5).
#[test]
fn a4578_a5_stop_m1_m2_the_stop_saves_first_and_wakes_nobody() {
    use std::os::unix::fs::PermissionsExt;
    let root = PathBuf::from(format!("/tmp/.a5s-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["bin", "home", "state", "pack"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let twin = root.join("bin/cysd-twin"); // sibling_cli_path() = the `cys` beside the running program
    std::fs::copy(std::env::current_exe().unwrap(), &twin).unwrap();
    let fakes = [
        ("bin/cys", format!("#!/bin/sh\necho \"$*\" >> {}\nexit 0\n", root.join("cys-calls").display())),
        ("bin/claude", "#!/bin/sh\ntrap \"exit 0\" INT\nn=$1\nwhile [ $n -gt 0 ]; do /bin/sleep 1; n=$((n-1)); done\n".to_string()),
    ];
    for (name, body) in fakes {
        std::fs::write(root.join(name), body).unwrap();
        std::fs::set_permissions(root.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut cmd = std::process::Command::new(&twin);
    cmd.args(["a4578_a5_tests::a4578_a5_stop_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env_clear()
        .envs([("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"), ("SHELL", "/bin/sh"), ("LANG", "en_US.UTF-8"), ("A5_STOP_CHILD", "1")])
        .envs([("CYS_ROLE_DEADMAN_ROLES", "worker-1,worker-5"), ("CYS_ROLE_DEADMAN_GRACE_SECS", "0")])
        .envs([("CYS_AGENT_AUTORESTART", "1"), ("CYS_NO_AUTOSTART", "1"), ("RUST_MIN_STACK", "8388608")])
        .envs([("HOME", root.join("home")), ("TMPDIR", root.clone()), ("A5_STOP_ROOT", root.clone())])
        .envs([("CYS_STATE_DIR", root.join("state")), ("CYS_PACK_DIR", root.join("pack")), ("CYS_SOCKET", root.join("none.sock"))])
        .stdin(std::process::Stdio::null());
    let o = cmd.output().expect("run the stop child");
    let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
    let _ = std::fs::remove_dir_all(&root);
    let line = out.lines().find_map(|l| l.strip_prefix("A5STOP ")).unwrap_or_else(|| panic!("NO RESULT from the child\n{out}\n{err}"));
    let r: Value = serde_json::from_str(line).unwrap();
    assert_eq!(r["ctl_delivered"], true, "CONTROL: no delivery before the stop: {r}");
    assert_eq!(r["ctl_exited"], true, "CONTROL: no death notice with a restart attempt before the stop: {r}");
    assert_eq!(r["ctl_alert"], true, "CONTROL: no dead-role alert for worker-5 before the stop: {r}");
    assert_eq!(r["agent_seen"], true, "CONTROL: the agent of worker-4 was never seen alive: {r}");
    let seats = |v: &Value| -> Vec<(String, String, String)> {
        let t: Value = serde_json::from_str(v.as_str().unwrap_or("")).unwrap_or_default();
        let list = t["entries"].as_array().cloned().unwrap_or_default();
        let s = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
        list.iter().map(|e| (s(e, "role"), s(e, "session_id"), s(e, "claude_config_dir"))).collect()
    };
    let want: Vec<_> = (1..=3).map(|i| (format!("worker-{i}"), format!("conv-{i}"), format!("/Users/x/.cys/claude-{i}"))).collect();
    let has_all = |v: &Value| { let got = seats(v); want.iter().all(|w| got.contains(w)) };
    assert!(has_all(&r["snap"]), "the stop did not save the topology before its first Ctrl-C: {r}");
    assert!(has_all(&r["topo"]), "a seat that exited during the stop is gone from the saved list: {r}");
    for kept in ["kept-on-a-seat-that-exits", "kept-on-the-stubborn-pane"] {
        assert!(r["queue"].as_str().unwrap_or("").contains(kept), "the waiting entry `{kept}` is not in the saved queue: {r}");
    }
    assert!(r["secs"].as_f64().unwrap_or(0.0) >= 28.0, "the stop was over before the stubborn pane's 30 s: {r}");
    assert_eq!(r["after"], r["before"], "[deliveries, death notices, restart attempts, dead-role alerts] grew during the stop: {r}");
    assert_eq!(r["pause_same"], true, "the stop saved its pause (it would freeze the next daemon): {r}");
    assert_eq!(r["stubborn_runs"], false, "the stubborn pane outlived the stop: {r}");
}

/// One request on an open connection: the first byte of the answer within `limit`.
async fn answered(s: &mut tokio::net::UnixStream, limit: Duration) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ping = b"{\"id\":1,\"method\":\"system.ping\",\"params\":{}}\n";
    if s.write_all(ping).await.is_err() {
        return false;
    }
    let mut buf = [0u8; 512];
    matches!(tokio::time::timeout(limit, s.read(&mut buf)).await, Ok(Ok(n)) if n > 0)
}

/// Rows M3+M4 (process, in one program; head ruling Q1). A runtime with ONE worker runs the daemon's 10 s heartbeat loop and
/// the stop's entry; one pane ignores Ctrl-C, so the stop lasts 30 s. During it: the start lock is still held, a second
/// daemon would judge the holder Healthy on the real files (so it kills nobody), the socket file is gone, an open connection
/// gets no answer, and the heartbeat moves at least twice (a stop that blocks the worker fails that).
#[test]
fn a4578_a5_stop_m3_a_second_daemon_during_the_stop_neither_kills_the_first_nor_serves() {
    use crate::deadman;
    use std::os::unix::io::AsRawFd;
    let dir = scratch("m3");
    let daemon = daemon_in(&dir);
    let (sock, lock) = (daemon.socket_path.clone(), dir.join("cysd.lock"));
    let held = crate::acquire_startup_lock(&lock, &sock, &dir).expect("CONTROL: the first daemon has its lock");
    std::fs::write(&sock, "").unwrap(); // stands for the socket file
    let ready = dir.join("trapped");
    let stubborn = pane(&daemon, Some("worker-1"), &format!("trap \"\" INT; : > {}; /bin/sleep 600; exit 0", ready.display()));
    let guard = Panes(vec![stubborn.clone()]);
    trapped(&[ready]);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let hb = deadman::heartbeat_path(&dir);
    let beat = hb.clone();
    rt.spawn(async move {
        // main.rs async_main, the heartbeat loop
        let mut tick = tokio::time::interval(deadman::HEARTBEAT_INTERVAL);
        loop {
            tick.tick().await;
            deadman::touch_heartbeat(&beat);
        }
    });
    let (mut client, server) = {
        let _in = rt.enter();
        tokio::net::UnixStream::pair().unwrap()
    };
    let d = Arc::clone(&daemon);
    rt.spawn(async move { crate::handle_connection(d, Box::new(server), None).await });
    assert!(rt.block_on(answered(&mut client, Duration::from_secs(10))), "CONTROL: the open connection answers before the stop");
    let mtime = || std::fs::metadata(&hb).and_then(|m| m.modified()).ok();
    let (tx, over) = mpsc::channel();
    let started = Instant::now();
    let d = Arc::clone(&daemon);
    rt.spawn(async move { crate::begin_stop(d, "signal", crate::STOP_END, move || { let _ = tx.send(()); }) });
    let early = over.recv_timeout(Duration::from_secs(4)).is_ok();
    let (gone, second) = (!sock.exists(), std::fs::File::open(&lock).unwrap());
    let refused = unsafe { libc::flock(second.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0;
    let judged = deadman::judge_holder(
        deadman::read_holder_pid(&lock),
        deadman::probe_holder(&sock, deadman::PROBE_TIMEOUT),
        deadman::heartbeat_stale(&hb, deadman::HEARTBEAT_STALE_THRESHOLD),
    );
    let spoke = rt.block_on(answered(&mut client, Duration::from_secs(3)));
    let mut beats = std::collections::BTreeSet::new();
    let ended = early || within(Duration::from_secs(60), || { beats.extend(mtime()); over.try_recv().is_ok() });
    let secs = started.elapsed().as_secs_f64();
    drop(guard);
    drop(held);
    rt.shutdown_background();
    assert!(!early, "the stop was over within 4 s: a pane that ignores Ctrl-C did not get its 30 s");
    assert!(ended && secs >= 28.0, "the stop ended after {secs:.1} s (ended: {ended})"); // wallclock: guard a lower bound (28 s), and the stop ends by its own 30 s clock well inside the 60 s wait
    assert!(gone, "the socket file was still there during the stop");
    assert!(refused, "a second daemon got the start lock during the stop");
    assert_eq!(judged, deadman::HolderVerdict::Healthy, "a second daemon would end the first one");
    assert!(!spoke, "an open connection was still answered during the stop");
    assert!(beats.len() >= 3, "the heartbeat moved {} times during the stop, want at least 2", beats.len().saturating_sub(1));
}

// A5 P1-P3 review round 1 (HEAD-RULING-A5-P123-R1-697.md), rows F4, F7, F9 to F14.
use crate::a4578_red_tests::{code_body, p3_lane};
use crate::lane_watch::{look_files, Budget, Watcher};

/// F4. The row is taken by name; by socket only when no row has the name. 07b0d902: the first row that matches name OR socket,
/// here an older row that still names this lane's socket, gives the lane its login folder.
#[cfg(target_os = "macos")]
#[test]
fn a4578_f4_the_row_is_taken_by_name_before_socket() {
    let l = crate::a4578_red_tests::A5Lane::new("f4");
    let wrong = l.home.join(".cys/claude-of-another");
    let row = |acct: &Path| json!({"socket": l.sock, "pack_dir": l.home.join(".cys/pack-dept-dept-9"), "account_dir": acct});
    let reg = json!({"depts": {"a-old": row(&wrong), "dept-9": row(&l.acct)}});
    std::fs::write(l.home.join(".cys/depts.json"), reg.to_string()).unwrap();
    let o = l.run(&l.sock, &[("A5_RC_PRINT", "113")]);
    let plist = l.home.join("Library/LaunchAgents/com.cysjavis.cysd.dept-9.plist");
    let text = std::fs::read_to_string(&plist).unwrap_or_default();
    assert!(text.contains("CYS_ACCOUNT_DIR"), "CONTROL: the lane was handed off with a login folder: {o}\n{text}");
    assert!(!text.contains(&*wrong.to_string_lossy()), "another row's login folder went into the lane's service:\n{text}");
    assert!(text.contains(&format!("<string>{}</string>", l.acct.display())), "not the lane's own folder:\n{text}");
}

/// F7 (source pin: the fault is a second between two reads of the marker's age). The age is read once per turn of the loop, and
/// once more only under the takeover lock (F6). 07b0d902: the waiting time reads it again after the decision.
#[test]
fn a4578_f7_the_marker_age_is_read_once_per_turn() {
    let src = include_str!("lane_start.rs");
    let i = src.find("\n        loop {\n").expect("the loop of the gate");
    let body = &src[i..i + src[i..].find("\n        }\n").expect("its end")];
    assert!(!body.contains("match since()"), "the loop reads the marker's age again after its decision");
    assert_eq!(body.matches("since()").count(), 2, "one read per turn, one under the takeover lock");
}

/// F7, behaviour (round 2, R1). A slow `launchctl print` (7 s) while the marker is 51 s old, 14 s in all: the age counts at the
/// decision, so the second turn comes at about 9 s and hands the lane off. c9a706dd: the age from before the print asks for 9 s
/// more, the time is over and nobody started the lane.
#[cfg(target_os = "macos")]
#[test]
fn a4578_f7_a_slow_print_does_not_cost_the_second_turn() {
    use std::os::unix::fs::PermissionsExt;
    let l = crate::a4578_red_tests::A5Lane::new("f7s");
    let (fake, real, once) = (l.bin.join("launchctl"), l.bin.join("launchctl.real"), l.root.join("slow-once"));
    std::fs::rename(&fake, &real).unwrap();
    let slow = format!("#!/bin/sh\n[ -f '{0}' ] || {{ : > '{0}'; /bin/sleep 7; }}\nexec '{1}' \"$@\"\n", once.display(), real.display());
    std::fs::write(&fake, slow).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let marker = l.sock.with_file_name("launchd-handoff");
    std::fs::write(&marker, "").unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(51);
    std::fs::File::options().write(true).open(&marker).unwrap().set_modified(old).unwrap();
    let o = l.run(&l.sock, &[("CYS_DEPT_READY_SECS", "14")]);
    assert!(once.exists(), "CONTROL: the slow print ran");
    assert_eq!(l.count("launchctl kickstart"), 1, "nobody started the lane: {o} {:?}", l.marks());
    assert_eq!((o["kind"].as_str(), o["code"].as_i64()), (Some("exit"), Some(0)), "{o}");
}

const NOW: u64 = 100_000;

/// F9. The third counted start gets its full time: no give-up while it runs, none at all when it then answers; one give-up when
/// its time is over. 07b0d902: the next look, 10 s later, says "crashed 3 times".
#[test]
fn a4578_f9_no_give_up_while_the_third_start_still_runs() {
    let third = |name: &str| {
        let b = [(name.to_string(), Budget { restarts: vec![NOW - 900, NOW - 700], alerted: false })];
        let mut w = Watcher::new(b.into_iter().collect(), 60, 180);
        let mut started = 0;
        w.tick(NOW, &[p3_lane(name, false, false)], &mut |_: &str| started += 1);
        w.tick(NOW + 600, &[p3_lane(name, false, false)], &mut |_: &str| started += 1);
        assert_eq!(started, 1, "CONTROL: the third start after its 600 s pause");
        w
    };
    let mut w = third("dept-9");
    let said = w.tick(NOW + 610, &[p3_lane("dept-9", false, false)], &mut |_: &str| {});
    assert!(said.is_empty() && w.given_up().is_empty(), "given up while the third start still runs: {said:?}");
    let said = w.tick(NOW + 620, &[p3_lane("dept-9", true, true)], &mut |_: &str| {});
    assert!(said.is_empty() && w.given_up().is_empty(), "it answered: {said:?}");
    let mut w = third("dept-8");
    let said: Vec<String> = [670, 680].iter().flat_map(|t| w.tick(NOW + t, &[p3_lane("dept-8", false, false)], &mut |_: &str| {})).collect();
    assert_eq!(said.len(), 1, "CONTROL: its time is over, one give-up: {said:?}");
}

/// F10. A queued lane whose service runs by now is not started again, and a start whose service still runs at the time limit is
/// not a crash. 07b0d902: both.
#[test]
fn a4578_f10_a_running_service_is_neither_started_again_nor_counted_as_a_crash() {
    let runs = |name: &str| { let mut l = p3_lane(name, false, false); l.service_running = true; l };
    let mut w = Watcher::new(Default::default(), 60, 180);
    let mut started = Vec::new();
    w.tick(NOW, &[p3_lane("dept-1", false, false), p3_lane("dept-2", false, false)], &mut |n: &str| started.push(n.to_string()));
    w.tick(NOW + 10, &[p3_lane("dept-1", true, true), runs("dept-2")], &mut |n: &str| started.push(n.to_string()));
    assert_eq!(started, ["dept-1"], "the queued lane was started although its service runs");
    let mut w = Watcher::new(Default::default(), 60, 180);
    w.tick(NOW, &[p3_lane("dept-3", false, false)], &mut |_: &str| {});
    w.tick(NOW + 61, &[runs("dept-3")], &mut |_: &str| {});
    let booked = w.budget().get("dept-3").map_or(0, |b| b.restarts.len());
    assert_eq!(booked, 0, "a slow service that runs was counted as a crash");
}

/// F11. No lane-intent.json after the write: the look says so. 07b0d902: Ok, and every start is thrown away in silence, because
/// the last check before a launch reads the file again.
#[test]
fn a4578_f11_an_intent_file_that_cannot_be_written_is_said() {
    let dir = scratch("f11");
    let reg = dir.join("depts.json");
    std::fs::write(&reg, json!({"depts": {"dept-9": {"socket": "/tmp/a5f/dept-9.sock"}}}).to_string()).unwrap();
    assert!(look_files(&reg, &dir.join("lane-intent.json"), NOW).is_ok(), "CONTROL: a writable folder");
    let r = look_files(&reg, &dir.join("no-such-folder/lane-intent.json"), NOW).map(|_| ());
    assert_eq!(r, Err("lane-intent.json cannot be written"), "not said");
}

/// F12. No department list: with nothing recorded, or only deleted lanes, that is an empty installation and nothing is said; with
/// a live record the list is missing. 07b0d902: every user without departments gets "the department list cannot be read".
#[test]
fn a4578_f12_no_list_and_no_live_record_is_an_empty_installation() {
    let look = |tag: &str, lanes: Option<Value>| {
        let dir = scratch(tag);
        let intents = dir.join("lane-intent.json");
        if let Some(l) = lanes {
            std::fs::write(&intents, json!({"version": 1, "lanes": l}).to_string()).unwrap();
        }
        look_files(&dir.join("depts.json"), &intents, NOW).map(|(rows, _)| rows.len())
    };
    assert_eq!(look("f12a", None), Ok(0), "a fresh installation");
    assert_eq!(look("f12b", Some(json!({"dept-9": {"intent": "deleted", "generation": 2}}))), Ok(0), "its only lane was deleted");
    let dir = scratch("f12d"); // round 2, R3: a list that is there and cannot be reached is not "no list"
    std::fs::write(dir.join("file"), "").unwrap();
    let r = look_files(&dir.join("file/depts.json"), &dir.join("lane-intent.json"), NOW).map(|_| ());
    assert_eq!(r, Err("the department list cannot be read"), "an unreachable list is taken for an empty installation");
    assert_eq!(look("f12c", Some(json!({"dept-9": {"intent": "running"}}))), Err("the department list is missing"), "a live record");
}

/// F13. A base started directly because its service failed runs in place unless a job with a pid is there. 07b0d902: it joins a
/// job that does not run and waits for it up to 15 min.
#[cfg(target_os = "macos")]
#[test]
fn a4578_f13_a_direct_base_start_beside_a_job_without_a_pid_runs_in_place() {
    use cys::launchd::{start_move, LabelReply, StartFacts, StartMove};
    let mv = |label: LabelReply| {
        start_move(&StartFacts { base: true, label, own_pid: 4242, gui_session: true, service_failed: true, secs_since_handoff: None })
    };
    assert_eq!(mv(LabelReply::Loaded { pid: None }), StartMove::StartInPlaceWithNotice, "loaded, no pid");
    assert_eq!(mv(LabelReply::Unreadable), StartMove::StartInPlaceWithNotice, "no readable answer");
    assert_eq!(mv(LabelReply::Loaded { pid: Some(999) }), StartMove::JoinWaitVerify, "CONTROL: a running job is joined");
}

/// The F14 child: the base watcher of this program for A5_WATCH_SECS s, then its lane notes.
#[test]
#[ignore = "child of a4578_f14: runs only when A5_F14_CHILD=1"]
fn a4578_f14_watch_child() {
    if std::env::var("A5_F14_CHILD").as_deref() == Ok("1") {
        crate::lane_watch::run_watch_for(&cys::home_dir(), 6, &|_: &str| {});
        println!("\nA5NOTES {}", crate::lane_watch::lane_notes());
    }
}

/// F14. The watcher's launch runs with the bundled runtime's PATH and HOME and without a console window, as the app's buttons
/// do; when it cannot be started, the lane has a note. 07b0d902: a bare `bash` and only a log line. Windows: the pin only.
#[test]
fn a4578_f14_a_launch_that_cannot_start_is_a_lane_note_and_has_the_runtime_environment() {
    let root = PathBuf::from(format!("/tmp/.a5f14-{}", std::process::id()));
    let home = root.join("h");
    std::fs::create_dir_all(home.join(".cys")).unwrap();
    std::fs::create_dir_all(home.join(".local/state/cys")).unwrap();
    std::fs::write(home.join(".cys/depts.json"), json!({"depts": {"dept-9": {"socket": root.join("l9.sock")}}}).to_string()).unwrap();
    let o = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["a4578_a5_tests::a4578_f14_watch_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env_clear()
        .envs([("PATH", "/nonexistent"), ("CYS_A5_WATCH_SCALE", "0.05"), ("A5_F14_CHILD", "1"), ("CYS_DEPT_READY_SECS", "12")])
        .envs([("HOME", home.clone()), ("TMPDIR", root.clone()), ("CYS_DEPTS_JSON", home.join(".cys/depts.json"))])
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run the watcher child");
    let _ = std::fs::remove_dir_all(&root);
    let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
    let notes = out.lines().find_map(|l| l.strip_prefix("A5NOTES ")).unwrap_or_else(|| panic!("NO RESULT\n{out}\n{err}"));
    assert!(err.contains("cys-dept launch"), "CONTROL: the launch was tried and failed:\n{err}");
    assert!(notes.contains("dept-9") && notes.contains("could not be started"), "no lane note about the failed launch: {notes}");
    let src = include_str!("lane_watch.rs").replace("\npub(crate) fn launch_command(", "\nfn launch_command(");
    let body = code_body(&src, "launch_command");
    assert!(body.contains("spawn_env_pairs_from_process") && body.contains("spawn_policy"), "a bare command:\n{body}");
    // round 2, R2: what the launcher is given, on every OS
    let cmd = crate::lane_watch::launch_command(Path::new("/x/cys-dept"), "dept-9", 7);
    let given = |k: &str| cmd.get_envs().find(|(n, _)| *n == std::ffi::OsStr::new(k)).map(|(_, v)| v.map(|v| v.to_os_string()));
    assert_eq!(given("HOME"), Some(Some(cys::home_dir().into_os_string())), "the launcher does not get the watcher's HOME");
    assert_eq!(given("CYS_ACCOUNT_DIR"), Some(None), "the base's login folder goes along");
    let auto = given("CYS_LANE_AUTO").flatten().unwrap_or_default().into_string().unwrap();
    assert!(auto.starts_with("7 ") && auto.ends_with("dept_tombstones.json"), "{auto}");
}

/// Row 37 = R-CR-2 (P5; condition 3, M4). A lane its owner deleted, its job still running (a delete that was cut off): at the next
/// base start the watcher takes the job out of launchd, removes its plist, says so once, and nothing starts it again. The plist of a
/// lane that is only missing from the list stays (ruling 5 B1). v0.15.5 / 65c08990: job and plist stay for good.
/// Real launchd: the throwaway label com.cysjavis.test.cr2-<pid>, scratch HOME, a lane name no department has.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "macOS rig (launchd, throwaway label): a line to the head before each run"]
fn a4578_cr2_rig_a_deleted_lane_stays_down_after_a_base_restart() {
    use cys::launchd::{label_reply, launchctl, LabelReply};
    let (uid, pid) = (unsafe { libc::getuid() }, std::process::id());
    let (lane, label) = (format!("cr2rig{pid}"), format!("com.cysjavis.test.cr2-{pid}"));
    let target = format!("gui/{uid}/{label}");
    let root = PathBuf::from(format!("/tmp/.a5w-cr2-{pid}"));
    let _ = std::fs::remove_dir_all(&root);
    let (home, agents, sock) = (root.join("h"), root.join("h/Library/LaunchAgents"), root.join("l.sock"));
    for d in [&agents, &home.join(".cys"), &home.join(".local/state/cys"), &root.join("MacOS")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let cysd = root.join("MacOS/cysd"); // the program of a lane plist is a cysd (M5)
    std::fs::copy(std::env::current_exe().unwrap(), &cysd).unwrap();
    std::fs::write(home.join(".cys/depts.json"), json!({"depts": {}}).to_string()).unwrap();
    let intents = json!({"version": 1, "lanes": {lane.as_str(): {"intent": "deleted", "generation": 2, "by": "owner", "since": 1, "socket": sock}}});
    std::fs::write(home.join(".cys/lane-intent.json"), intents.to_string()).unwrap();
    let text = |label: &str| format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
        \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n  <key>Label</key><string>{label}</string>\n  \
        <key>ProgramArguments</key><array><string>{}</string><string>a4578_red_tests::a4578_a5_rig_lane_child</string>\
        <string>--exact</string><string>--ignored</string></array>\n  <key>EnvironmentVariables</key><dict><key>A5_RIG_LANE</key>\
        <string>1</string><key>A5_RIG_SOCK</key><string>{}</string></dict>\n  <key>RunAtLoad</key><false/>\n  <key>KeepAlive</key>\
        <false/>\n</dict></plist>\n", cysd.display(), sock.display());
    let (plist, missing) = (agents.join(format!("{label}.plist")), agents.join(format!("com.cysjavis.cysd.missing{pid}.plist")));
    std::fs::write(&plist, text(&label)).unwrap();
    std::fs::write(&missing, text(&format!("com.cysjavis.cysd.missing{pid}"))).unwrap(); // never loaded, only a file
    let ctl = |args: &[&str]| launchctl(args, 10).is_some_and(|r| r.0 == 0);
    let up = ctl(&["bootstrap", &format!("gui/{uid}"), plist.to_str().unwrap()]) && ctl(&["kickstart", &target]);
    let serves = || std::os::unix::net::UnixStream::connect(&sock).is_ok();
    within(Duration::from_secs(60), serves);
    let began = up && serves();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["a4578_red_tests::a4578_a5_watch_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env_clear()
        .envs([("PATH", "/usr/bin:/bin"), ("CYS_A5_WATCH_SCALE", "0.1"), ("A5_WATCH_CHILD", "1"), ("A5_WATCH_SECS", "25")])
        .env("HOME", &home)
        .env("CYS_DEPTS_JSON", home.join(".cys/depts.json"))
        .env("CYS_A5_TEST_LABEL", &label)
        .output()
        .unwrap();
    let end = label_reply(launchctl(&["print", target.as_str()], 10));
    let (file, other, answers) = (plist.exists(), missing.exists(), serves());
    let _ = launchctl(&["bootout", target.as_str()], 10); // the rig's own label, whatever came out
    let _ = std::fs::remove_dir_all(&root);
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(began, "CONTROL: the lane's job did not run before the base start");
    assert!(!file, "the plist of the deleted lane is still there after the base start\n{said}");
    assert_eq!(end, LabelReply::NotLoaded, "its job is still in launchd\n{said}");
    assert!(!answers, "the deleted lane still answers");
    assert!(other, "the plist of a lane that is only missing from the list was removed");
    assert_eq!(said.lines().filter(|l| l.contains(&lane) && l.contains("service")).count(), 1, "one line:\n{said}");
}
