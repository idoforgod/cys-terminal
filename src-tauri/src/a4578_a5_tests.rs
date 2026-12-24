//! A4578 A5 P4, A1: the app's base restart waits for the old daemon's exit (W2 worker-5; HEAD-RULING-A4578-A5-P4-STOP-ADD1-684.md
//! A1). The stop takes up to 45 s now and the socket goes first, so "the socket is gone" no longer means "the daemon is gone".
//! 98945850: stop_running_daemon looks at the socket for 3 s.
#![cfg(all(test, unix))] // the module line has it too; the window-policy census of lib.rs reads each file alone
use crate::wait_daemon_exit;
use std::time::{Duration, Instant};

fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
}

/// A process that is not our child: started by a shell that ends at once, so launchd takes it over and reaps it.
fn stranger(secs: u32) -> u32 {
    let o = std::process::Command::new("/bin/sh")
        .args(["-c", &format!("/bin/sleep {secs} >/dev/null 2>&1 </dev/null & echo $!")])
        .output()
        .expect("start the stand-in daemon");
    String::from_utf8_lossy(&o.stdout).trim().parse().expect("its pid")
}

/// The unix branch of `stop_running_daemon`, comment lines removed.
fn stop_source() -> String {
    let src = include_str!("main.rs");
    let i = src.find("\nasync fn stop_running_daemon() {").expect("stop_running_daemon is gone");
    let end = src[i + 1..].find("\n}\n").expect("its end");
    src[i..i + end].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

/// A1 (a). The daemon needs 8 s to end and its socket is gone at once: the wait ends only after the exit. The wiring too: the
/// unix stop waits with this function.
#[test]
fn stop_wait_a_stop_of_8s_with_the_socket_gone_at_once_returns_only_after_the_exit() {
    let pid = stranger(8);
    let t = Instant::now();
    let gone = block_on(wait_daemon_exit(pid, || t.elapsed()));
    let took = t.elapsed();
    assert!(gone, "the process ended and the wait says it did not ({took:?})");
    assert!(unsafe { libc::kill(pid as i32, 0) } != 0, "the wait returned while the daemon was still running ({took:?})");
    assert!(took >= Duration::from_secs(6) && took < Duration::from_secs(20), "returned after {took:?}, want about 8 s");
    assert!(stop_source().contains("wait_daemon_exit(pid"), "stop_running_daemon does not wait for the exit");
}

/// A1 (b). Our own child that has exited stays a zombie and kill(pid, 0) keeps answering 0 (spawn_bundled_cysd drops its
/// handle): the wait ends within 2 s, not after 45.
#[test]
fn stop_wait_our_own_child_that_exits_at_once_returns_within_2s() {
    let pid = std::process::Command::new("/usr/bin/true").spawn().expect("start a child").id();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(unsafe { libc::kill(pid as i32, 0) }, 0, "CONTROL: the exited child is not a zombie");
    let t = Instant::now();
    let gone = block_on(wait_daemon_exit(pid, || t.elapsed()));
    assert!(gone && t.elapsed() < Duration::from_secs(2), "gone: {gone}, after {:?}", t.elapsed());
}

/// A1 (c). A process that never ends: the wait gives up when the given clock says 45 s (the clock jumps 1 s per look).
#[test]
fn stop_wait_a_process_that_never_ends_gives_up_at_45s_on_the_given_clock() {
    let pid = stranger(120);
    let mut secs = 0;
    let gone = block_on(wait_daemon_exit(pid, || {
        secs += 1;
        Duration::from_secs(secs)
    }));
    let runs = unsafe { libc::kill(pid as i32, 0) } == 0;
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    assert!(runs, "CONTROL: the stand-in ended by itself");
    assert!(!gone, "the wait says the process is gone");
    assert!((45..=46).contains(&secs), "gave up at {secs} s on the given clock, want 45");
}
