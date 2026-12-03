//! 0.15.3 AUTOINSTALL-B FIX2 F2 - `surface.send_text_to_idle_shell` with the proof inside the pane writer.
//!
//! Daemon-level cells drive the real RPC against real panes (`exec /bin/sh -i`: an interactive shell with job control,
//! so a started command becomes the terminal's foreground group). The test seam (`state::set_idle_shell_test_hook`)
//! runs on the writer thread AFTER the RPC accepted the line and BEFORE the writer's proof - the window the review
//! named. "Zero bytes" is read on the screen: a tty echoes typed bytes even when nobody reads them, so a line that
//! reached the terminal shows up in the scrollback; the marker's absence after the wait means nothing was typed.
//! Writer-level cells drive `run_writer_loop_tracked` with a recording writer (pane gone, withdrawal).
#![cfg(all(test, unix))]

use crate::handlers::dispatch;
use crate::state::{Daemon, IdleShellResult, WriteReq};
use crate::handlers::Reply;
use cys::Request;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const METHOD: &str = "surface.send_text_to_idle_shell";

fn daemon() -> Arc<Daemon> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cys-idle-{}-{}-{n}", std::process::id(), crate::state::now_epoch() as u64));
    std::fs::create_dir_all(&dir).unwrap();
    Daemon::new(dir.join("cysd.sock"))
}

/// A plain pane running an interactive `sh` (no role, no agent), once its shell is the terminal's foreground.
fn shell_pane(d: &Arc<Daemon>) -> Arc<crate::state::Surface> {
    let s = d.create_surface(None, Some("exec /bin/sh -i".into()), None, None, 24, 100).expect("create surface");
    d.surfaces.lock().unwrap().insert(s.id, s.clone());
    wait_until(Duration::from_secs(10), || crate::governance::idle_shell_write_proof(&s).is_ok())
        .expect("the pane's shell never became the terminal's foreground");
    s
}

fn wait_until(limit: Duration, mut f: impl FnMut() -> bool) -> Result<(), ()> {
    let t = Instant::now();
    while t.elapsed() < limit {
        if f() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(())
}

fn screen(s: &crate::state::Surface) -> String {
    s.scrollback.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n")
}

fn call(d: &Arc<Daemon>, method: &str, sid: u64, text: &str) -> Value {
    let req = Request { id: json!(1), method: method.into(), params: json!({
        "surface_id": sid, "text": text, "quiet": true, "human": false, "queued": false, "machine_origin": true}) };
    let Reply::Single(resp) = dispatch(d, req, None) else { panic!("single reply expected") };
    resp
}

fn shell_pgid(s: &crate::state::Surface) -> i32 {
    unsafe { libc::getpgid(s.pid as libc::pid_t) }
}

/// "Zero bytes" proved by an event, not by a sleep (B12f): the pane writer takes requests in FIFO order from one
/// channel on one thread, and the terminal echoes input in arrival order. A fence line handed to the writer AFTER the
/// job under test has settled reaches the screen only after every earlier write - so once the fence is on the screen,
/// a line the writer had written before it would be on the screen too. The bounds are `wait_until`'s hang guards.
fn fence(s: &crate::state::Surface, tag: &str) {
    let line = format!(": {tag}\r").into_bytes();
    wait_until(Duration::from_secs(10), || s.write_tx.try_send(WriteReq::Data(line.clone())).is_ok())
        .expect("the pane writer never took the fence");
    wait_until(Duration::from_secs(10), || screen(s).contains(tag)).expect("the fence never reached the screen");
}

/// A pane writer held inside one idle-shell job (see [`hold_writer`]). Dropping it releases the writer on every path,
/// a failing assert included (B12f FIX1 M-b), so a regression shows up as a FAILED test, never as a test that hangs
/// with the writer parked.
struct Held {
    release: std::sync::mpsc::Sender<()>,
    caller: Option<std::thread::JoinHandle<Value>>,
}
impl Held {
    /// Release the writer, then join the held job's caller (its settle is bounded, so it returns).
    fn release(mut self) -> Value {
        let _ = self.release.send(());
        self.caller.take().expect("released once").join().expect("the held job's caller panicked")
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.release.send(());
    }
}

/// Hold the pane writer inside one idle-shell job (it has claimed the job and runs the seam before its proof) until
/// the guard is released or dropped. Returns once the writer is inside: an event, not a sleep, so nothing drains the
/// channel behind it. The seam's own wait is bounded too (60 s) - a second line of defence for a hung test.
fn hold_writer(d: &Arc<Daemon>, s: &crate::state::Surface, tag: &'static str) -> Held {
    let (entered_tx, entered_rx) = std::sync::mpsc::channel::<()>();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    crate::state::set_idle_shell_test_hook(s.pid, Box::new(move |_w: &mut dyn Write| {
        let _ = entered_tx.send(());
        let _ = release_rx.recv_timeout(Duration::from_secs(60));
    }));
    let (d1, sid) = (d.clone(), s.id);
    let caller = std::thread::spawn(move || call(&d1, METHOD, sid, &format!(": {tag}\r")));
    let held = Held { release: release_tx, caller: Some(caller) };
    entered_rx.recv_timeout(Duration::from_secs(60)).expect("the writer never entered the held job");
    held
}

/// One idle-shell RPC on its own thread, its answer awaited under a hang watchdog (B12f FIX1 M-b, m-2). The product
/// answers by `try_send` (a full channel refuses at once) or by settle's two bounded waits, so a call that does not
/// answer within 30 s is a FAILED test on this line, not a hung one. On the passing path the thread is joined, so it
/// no longer holds the daemon Arc at teardown.
fn call_within(d: &Arc<Daemon>, sid: u64, text: &str, what: &str) -> Value {
    let (tx, rx) = std::sync::mpsc::channel();
    let (d1, text) = (d.clone(), text.to_string());
    let t = std::thread::spawn(move || {
        let _ = tx.send(call(&d1, METHOD, sid, &text));
    });
    let resp = rx
        .recv_timeout(Duration::from_secs(30))
        .unwrap_or_else(|_| panic!("{what}: the RPC did not answer within 30 s (the hand-off or a wait blocked)"));
    t.join().expect("the RPC thread panicked");
    resp
}

/// Positive control: the shell is in the foreground at the write -> the line is written, the answer says so, and the
/// bytes reach the terminal.
#[test]
fn idle_shell_line_is_written_and_says_written() {
    let d = daemon();
    let s = shell_pane(&d);
    let resp = call(&d, METHOD, s.id, "echo IDLEW_POS_1\r");
    assert_eq!(resp["ok"], json!(true), "{resp}");
    assert_eq!(resp["result"]["outcome"], json!("written"), "the answer must name the writer's actual outcome: {resp}");
    assert!(wait_until(Duration::from_secs(5), || screen(&s).contains("IDLEW_POS_1")).is_ok(), "the line never reached the pane");
    crate::state::p1_e0_stop_daemon(&d);
}

/// F2 (review r2 finding 2): a foreground command takes over AFTER the RPC accepted the line and BEFORE the native
/// write. The writer's proof refuses: zero bytes, and the answer is not a start.
#[test]
fn a_foreground_change_between_accept_and_write_is_refused_with_zero_bytes() {
    let d = daemon();
    let s = shell_pane(&d);
    let s2 = s.clone();
    crate::state::set_idle_shell_test_hook(s.pid, Box::new(move |w: &mut dyn Write| {
        w.write_all(b"sleep 5\r").unwrap();
        w.flush().unwrap();
        wait_until(Duration::from_secs(5), || s2.foreground_pgid_now().is_some_and(|fg| fg != shell_pgid(&s2)))
            .expect("sleep never became the foreground");
    }));
    let resp = call(&d, METHOD, s.id, "echo IDLEW_FG_2\r");
    let leftover = crate::state::take_idle_shell_test_hook(s.pid).is_some();
    assert!(!leftover, "the writer never ran the seam: the proof did not run in the writer");
    assert_eq!(resp["ok"], json!(false), "a line for the shell was accepted while sleep reads the terminal: {resp}");
    assert_eq!(resp["error"]["code"], json!("not_idle_shell"), "{resp}");
    assert!(resp["error"]["message"].as_str().unwrap_or("").contains("another program reads this terminal"), "{resp}");
    fence(&s, "IDLEW_FENCE_2");
    let text = screen(&s);
    assert!(text.contains("sleep 5"), "control: the seam's own command is on the screen: {text:?}");
    assert!(!text.contains("IDLEW_FG_2"), "zero bytes: the refused line reached the terminal: {text:?}");
    crate::state::p1_e0_stop_daemon(&d);
}

/// F2: a pane that gets a role, or an agent, between accept and write is refused by the writer (zero bytes).
#[test]
fn a_pane_that_becomes_a_seat_before_the_write_is_refused() {
    let d = daemon();
    let a = shell_pane(&d);
    let a2 = a.clone();
    crate::state::set_idle_shell_test_hook(a.pid, Box::new(move |_w: &mut dyn Write| {
        *a2.role.lock().unwrap() = Some("worker-9".into());
    }));
    let resp = call(&d, METHOD, a.id, "echo IDLEW_ROLE_3\r");
    assert_eq!(resp["error"]["code"], json!("not_idle_shell"), "{resp}");
    assert!(resp["error"]["message"].as_str().unwrap_or("").contains("belongs to the seat"), "{resp}");

    let b = shell_pane(&d);
    let b2 = b.clone();
    crate::state::set_idle_shell_test_hook(b.pid, Box::new(move |_w: &mut dyn Write| {
        *b2.agent_meta.lock().unwrap() = Some(("claude".into(), "x".into()));
    }));
    let resp = call(&d, METHOD, b.id, "echo IDLEW_AGENT_3\r");
    assert_eq!(resp["error"]["code"], json!("not_idle_shell"), "{resp}");
    assert!(resp["error"]["message"].as_str().unwrap_or("").contains("an agent (claude) runs in this pane"), "{resp}");

    fence(&a, "IDLEW_FENCE_3A");
    fence(&b, "IDLEW_FENCE_3B");
    assert!(!screen(&a).contains("IDLEW_ROLE_3") && !screen(&b).contains("IDLEW_AGENT_3"), "zero bytes on both panes");
    crate::state::p1_e0_stop_daemon(&d);
}

/// F2 / F4: the pane closes between accept and write (its shell is killed) -> no 'written', zero bytes, and the call
/// returns (B12f FIX1 m-2: the whole call is supervised by `call_within`; a hung dispatch fails the test there).
#[test]
fn a_pane_closed_between_accept_and_write_types_nothing_and_does_not_hang() {
    let d = daemon();
    let s = shell_pane(&d);
    let s2 = s.clone();
    crate::state::set_idle_shell_test_hook(s.pid, Box::new(move |_w: &mut dyn Write| {
        unsafe { libc::kill(s2.pid as libc::pid_t, libc::SIGKILL) };
        wait_until(Duration::from_secs(5), || crate::governance::idle_shell_write_proof(&s2).is_err())
            .expect("the killed shell still passes the proof");
    }));
    let resp = call_within(&d, s.id, "echo IDLEW_GONE_4\r", "pane closed");
    assert_eq!(resp["ok"], json!(false), "a closed pane was reported as written: {resp}");
    assert_eq!(resp["error"]["code"], json!("not_idle_shell"), "{resp}");
    assert!(!screen(&s).contains("IDLEW_GONE_4"));
    crate::state::p1_e0_stop_daemon(&d);
}

/// G-R1 case 2: the pane is resized and a client attaches between accept and write. Neither changes who reads the
/// terminal, so the line is still written (measured, not assumed).
#[test]
fn a_resize_and_an_attach_between_accept_and_write_still_write() {
    let d = daemon();
    let s = shell_pane(&d);
    let (d2, sid) = (d.clone(), s.id);
    crate::state::set_idle_shell_test_hook(s.pid, Box::new(move |_w: &mut dyn Write| {
        let resize = Request { id: json!(2), method: "surface.resize".into(), params: json!({"surface_id": sid, "rows": 30, "cols": 120}) };
        let Reply::Single(r) = dispatch(&d2, resize, None) else { panic!("resize reply") };
        assert_eq!(r["ok"], json!(true), "{r}");
        let attach = Request { id: json!(3), method: "surface.attach".into(), params: json!({"surface_id": sid}) };
        assert!(matches!(dispatch(&d2, attach, None), Reply::Attach { .. }));
    }));
    let resp = call(&d, METHOD, s.id, "echo IDLEW_RESIZE_5\r");
    assert_eq!(resp["result"]["outcome"], json!("written"), "{resp}");
    assert!(wait_until(Duration::from_secs(5), || screen(&s).contains("IDLEW_RESIZE_5")).is_ok());
    crate::state::p1_e0_stop_daemon(&d);
}

/// G-R1 case 1: a backlog of program writes ahead of ours. (a) 1,000 queued sends cannot all be queued: the channel
/// holds 128, so a full channel refuses ours at hand-off (zero bytes). (b) A shorter backlog behind a writer stalled
/// longer than the first bound: the caller withdraws, the writer later skips the line (zero bytes).
#[test]
fn a_backlog_before_ours_refuses_or_withdraws_with_zero_bytes() {
    let d = daemon();
    let s = shell_pane(&d);
    // The writer is held inside one job (an event, not a sleep: B12f), so nothing drains the channel while we fill it
    // (before: a 2.5 s write stall plus a 400 ms sleep "so the writer takes the stall first").
    let held = hold_writer(&d, &s, "IDLEW_HOLD_6A");
    let mut queued = 0usize;
    for _ in 0..1_000 {
        if s.write_tx.try_send(WriteReq::Program(Vec::new())).is_ok() {
            queued += 1;
        }
    }
    eprintln!("G-R1 backlog: {queued} of 1000 program sends were queued");
    assert!(queued < 1_000, "the writer channel is bounded");
    let resp = call_within(&d, s.id, "echo IDLEW_FULL_6\r", "full channel");
    assert_eq!(resp["error"]["code"], json!("write_stalled"), "{resp}");
    let _ = held.release();

    // (b) The writer is held until AFTER our call has answered (before: a stall of the first bound + 800 ms, a margin).
    let s2 = shell_pane(&d);
    let held2 = hold_writer(&d, &s2, "IDLEW_HOLD_6B");
    for _ in 0..50 {
        s2.write_tx.try_send(WriteReq::Program(Vec::new())).ok().unwrap();
    }
    let resp = call_within(&d, s2.id, "echo IDLEW_SLOW_6\r", "withdrawal");
    eprintln!("G-R1 backlog (slow writer): {resp}");
    assert_eq!(resp["error"]["code"], json!("not_idle_shell"), "{resp}");
    assert!(resp["error"]["message"].as_str().unwrap_or("").contains("did not reach"), "{resp}");
    let _ = held2.release();
    fence(&s, "IDLEW_FENCE_6A");
    fence(&s2, "IDLEW_FENCE_6B");
    assert!(!screen(&s).contains("IDLEW_FULL_6") && !screen(&s2).contains("IDLEW_SLOW_6"), "zero bytes on both panes");
    crate::state::p1_e0_stop_daemon(&d);
}

/// The ordinary `surface.send_text` path is unchanged: same answer shape (no `outcome` key), and it never builds an
/// idle-shell job (a seam left for this pane is not consumed).
#[test]
fn the_ordinary_send_text_answer_and_path_are_unchanged() {
    let d = daemon();
    let s = shell_pane(&d);
    crate::state::set_idle_shell_test_hook(s.pid, Box::new(|_w: &mut dyn Write| panic!("ordinary send ran the seam")));
    let resp = call(&d, "surface.send_text", s.id, "echo IDLEW_PLAIN_7\r");
    assert_eq!(resp["ok"], json!(true), "{resp}");
    assert_eq!(resp["result"], json!({"surface_id": s.id, "sent": true}), "the ordinary answer changed: {resp}");
    assert!(crate::state::take_idle_shell_test_hook(s.pid).is_some(), "the ordinary path built an idle-shell job");
    assert!(wait_until(Duration::from_secs(5), || screen(&s).contains("IDLEW_PLAIN_7")).is_ok());
    crate::state::p1_e0_stop_daemon(&d);
}

// ---- writer level --------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Rec {
    bytes: Arc<Mutex<Vec<u8>>>,
    fail: Arc<AtomicBool>,
}
impl Write for Rec {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.fail.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("pty closed"));
        }
        self.bytes.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn spawn_writer(rec: Rec, rx: std::sync::mpsc::Receiver<crate::writer_gate::QueuedWrite>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || crate::state::run_writer_loop_tracked(rec, rx, Arc::new(AtomicBool::new(false)), None))
}

/// F4: the writer ends (its PTY write fails) with our job still queued -> the job is dropped and the caller learns
/// `PaneGone` at once, never waiting out the bounds.
#[test]
fn a_writer_that_ends_with_our_line_queued_answers_pane_gone_at_once() {
    let (tx, rx) = crate::writer_gate::WriterSender::channel(4);
    let rec = Rec::default();
    rec.fail.store(true, Ordering::Relaxed);
    let (job, ticket) = crate::state::idle_shell_write(b"LINE\r".to_vec(), Box::new(|| Ok(())));
    tx.try_send(WriteReq::Data(b"x".to_vec())).ok().unwrap();
    tx.try_send(WriteReq::IdleShell(Box::new(job))).ok().unwrap();
    let h = spawn_writer(rec.clone(), rx);
    // "At once" by control flow, not by a clock (B12f FIX1 M-a): settle waits only through `IdleShellTicket::wait`,
    // which records each wait on the calling thread (a thread_local, cleared first on this thread, which only this
    // settle uses). The writer's end must be answered by the FIRST wait with no wait after it.
    // Limit: a delay made by a raw sleep, not through the outcome channel, is not seen by this test.
    let (answer_tx, answer_rx) = std::sync::mpsc::channel();
    let caller = std::thread::spawn(move || {
        crate::state::IDLE_SETTLE_WAITS.with(|w| w.borrow_mut().clear());
        let answer = ticket.settle(600_000, 600_000);
        let waits = crate::state::IDLE_SETTLE_WAITS.with(|w| w.borrow().clone());
        let _ = answer_tx.send((answer, waits));
    });
    // Watchdog for a hung test only: the product answers on the disconnect (the ended writer dropped the job).
    let (answer, waits) = answer_rx.recv_timeout(Duration::from_secs(30)).expect("settle hung after the writer ended");
    assert_eq!(answer, IdleShellResult::PaneGone);
    assert_eq!(waits, vec![600_000], "after the disconnect settle must not wait again (waits asked: {waits:?})");
    caller.join().unwrap();
    h.join().unwrap();
    assert!(rec.bytes.lock().unwrap().is_empty());
}

/// The caller withdraws after the first bound; the writer reaches the job later and skips it (zero bytes). A job the
/// writer reaches in time is proved and written; a failed proof writes nothing.
#[test]
fn withdrawal_refusal_and_write_at_the_writer() {
    let (tx, rx) = crate::writer_gate::WriterSender::channel(8);
    let rec = Rec::default();
    let h = spawn_writer(rec.clone(), rx);
    tx.try_send(WriteReq::DataAfter { bytes: b"A".to_vec(), delay_ms: 400 }).ok().unwrap();
    let (late, late_ticket) = crate::state::idle_shell_write(b"LATE".to_vec(), Box::new(|| Ok(())));
    tx.try_send(WriteReq::IdleShell(Box::new(late))).ok().unwrap();
    assert_eq!(late_ticket.settle(50, 2_000), IdleShellResult::WriterBusy);
    let (no, no_ticket) = crate::state::idle_shell_write(b"NO".to_vec(), Box::new(|| Err("proof failed".into())));
    tx.try_send(WriteReq::IdleShell(Box::new(no))).ok().unwrap();
    assert_eq!(no_ticket.settle(2_000, 2_000), IdleShellResult::Refused("proof failed".into()));
    let (yes, yes_ticket) = crate::state::idle_shell_write(b"YES".to_vec(), Box::new(|| Ok(())));
    tx.try_send(WriteReq::IdleShell(Box::new(yes))).ok().unwrap();
    assert_eq!(yes_ticket.settle(2_000, 2_000), IdleShellResult::Written);
    drop(tx);
    h.join().unwrap();
    assert_eq!(rec.bytes.lock().unwrap().as_slice(), b"AYES", "only the stall bytes and the proved line were written");
}

/// FIX3 R-B (review r3 new major): the owner types after the writer wrote our line and before the RPC settles it.
/// The settlement of the older submission must not reset that newer draft: the draft guard still refuses a machine
/// cancel (Ctrl-U) afterwards.
#[test]
fn owner_input_after_written_survives_the_settlement() {
    let d = daemon();
    let s = shell_pane(&d);
    let owner = s.clone();
    crate::state::set_idle_shell_after_written(s.pid, Box::new(move || {
        let _gate = owner.input_gate.lock().unwrap();
        owner.apply_pending_input(b"draft", crate::governance::InputOrigin::Human);
    }));
    let resp = call(&d, METHOD, s.id, "true\r");
    assert_eq!(resp["result"]["outcome"], "written", "{resp}");
    let human = s.pending_input.lock().unwrap().human;
    assert!(human > 0, "the owner's draft lost its human bytes to an older Return (human = {human})");
    assert!(
        crate::governance::draft_gate(&d, &s, crate::governance::DirectSendKind::CancelKey).is_some(),
        "a machine cancel must still be refused while the owner's draft is in the line"
    );
}
