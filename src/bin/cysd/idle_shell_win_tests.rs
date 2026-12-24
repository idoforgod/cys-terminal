//! 0.15.6 (CEO A5899; owner order 2026-12-01: the claude command types itself after the installation) - on Windows there
//! is no foreground group to ask, so the proof that a pane's shell itself reads the keys is "the shell has no living
//! child". The rule is pure and runs on every OS; the two cells at the end need a real Windows pane.

use crate::governance::{shell_childless_now, shell_childless_proof};

/// The shell's start time in these tables (epoch seconds).
const T0: u64 = 1_800_000_000;
const SHELL: u32 = 100;

#[test]
fn a5899_idle_shell_has_no_child() {
    // the daemon (50) and another pane's shell with its own child are not this shell's business
    let table = [(50, None, T0 - 9), (SHELL, Some(50), T0), (200, Some(50), T0), (201, Some(200), T0 + 1)];
    assert_eq!(shell_childless_proof(&table, SHELL), Ok(()));
}

#[test]
fn a5899_any_living_child_refuses() {
    let child = [(SHELL, Some(50), T0), (101, Some(SHELL), T0 + 5)];
    let deeper = [(SHELL, Some(50), T0), (101, Some(SHELL), T0 + 5), (102, Some(101), T0 + 6)];
    for table in [&child[..], &deeper[..]] {
        let why = shell_childless_proof(table, SHELL).expect_err("a program runs in the pane");
        assert!(why.contains("another program runs in this terminal"), "the refusal must name the program: {why:?}");
    }
}

/// Windows keeps a dead parent's number on its orphans, and numbers are used again: a process much older than the shell
/// is not its child. A child whose start time cannot be read (an elevated program) may be a real one: refused.
#[test]
fn a5899_reused_number_is_no_child_but_an_unreadable_start_is() {
    let orphan = [(SHELL, Some(50), T0), (7, Some(SHELL), T0 - 100_000)];
    let r = shell_childless_proof(&orphan, SHELL);
    assert!(r.is_ok(), "a much older process on a reused number is not a child: {r:?}");
    let unreadable = [(SHELL, Some(50), T0), (101, Some(SHELL), 0)];
    let why = shell_childless_proof(&unreadable, SHELL).expect_err("not known = not proved");
    assert!(why.contains("another program runs in this terminal"), "{why:?}");
}

#[test]
fn a5899_a_shell_missing_from_the_list_refuses() {
    for table in [&[][..], &[(200, Some(50), T0)][..]] {
        let why = shell_childless_proof(table, SHELL).expect_err("an unseen shell proves nothing");
        assert!(why.contains("was not found"), "the refusal must say the shell was not found: {why:?}");
    }
}

/// The live list: `cat` alone has no child; `sh` waiting for its `cat` has one. Both end when their input closes.
#[cfg(unix)]
#[test]
fn a5899_live_walk_sees_a_child_and_its_absence() {
    use std::process::{Command, Stdio};
    let mut idle = Command::new("/bin/cat").stdin(Stdio::piped()).spawn().expect("cat");
    let mut busy = Command::new("/bin/sh").args(["-c", "cat; :"]).stdin(Stdio::piped()).spawn().expect("sh");
    let alone = shell_childless_now(idle.id());
    let t = std::time::Instant::now();
    let mut with_child = shell_childless_now(busy.id());
    while with_child.is_ok() && t.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        with_child = shell_childless_now(busy.id());
    }
    drop((idle.stdin.take(), busy.stdin.take()));
    idle.wait().expect("cat ends");
    busy.wait().expect("sh ends");
    assert!(alone.is_ok(), "a live process without a child: {alone:?}");
    assert!(with_child.as_ref().is_err_and(|w| w.contains("another program runs in this terminal")), "{with_child:?}");
}

#[cfg(windows)]
mod native {
    use crate::handlers::{dispatch, Reply};
    use crate::state::{Daemon, Surface};
    use serde_json::{json, Value};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// A pane running the Windows default shell, once that shell is proved to be alone in it.
    fn pane(tag: &str) -> (Arc<Daemon>, Arc<Surface>) {
        let dir = std::env::temp_dir().join(format!("cys-a5899-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch folder");
        let d = Daemon::new(dir.join("cysd.sock"));
        let s = d.create_surface(None, None, None, None, 24, 100).expect("create surface");
        d.surfaces.lock().expect("surfaces").insert(s.id, s.clone());
        let last = until(60, || crate::governance::idle_shell_write_proof(&s).is_ok());
        assert!(last, "an idle PowerShell was never proved alone: {:?}", crate::governance::idle_shell_write_proof(&s));
        (d, s)
    }

    fn until(secs: u64, mut f: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(secs) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn type_line(d: &Arc<Daemon>, sid: u64, text: &str) -> Value {
        let req = cys::Request { id: json!(1), method: "surface.send_text_to_idle_shell".into(), params: json!({
            "surface_id": sid, "text": text, "quiet": true, "human": false, "queued": false, "machine_origin": true}) };
        let Reply::Single(resp) = dispatch(d, req, None) else { panic!("single reply expected") };
        resp
    }

    fn screen(s: &Surface) -> String {
        s.scrollback.lock().expect("scrollback").iter().cloned().collect::<Vec<_>>().join("\n")
    }

    /// The typed line runs: the sum is on the screen, not only the echo of the keys.
    #[test]
    fn a5899_native_idle_powershell_takes_the_line() {
        let (d, s) = pane("idle");
        let resp = type_line(&d, s.id, "Write-Host \"A5899_$(40+2)\"\r");
        assert_eq!(resp["result"]["outcome"], json!("written"), "{resp}");
        assert!(until(30, || screen(&s).contains("A5899_42")), "the line did not run: {:?}", screen(&s));
        crate::state::p1_e0_stop_daemon(&d);
    }

    #[test]
    fn a5899_native_running_program_refuses_with_zero_bytes() {
        let (d, s) = pane("busy");
        let resp = type_line(&d, s.id, "ping -n 60 127.0.0.1\r");
        assert_eq!(resp["result"]["outcome"], json!("written"), "{resp}");
        assert!(until(30, || crate::governance::idle_shell_write_proof(&s).is_err()), "ping was never seen: {:?}", screen(&s));
        let resp = type_line(&d, s.id, "echo A5899_ZERO\r");
        assert_eq!(resp["error"]["code"], json!("not_idle_shell"), "{resp}");
        let why = resp["error"]["message"].as_str().unwrap_or("").to_string();
        assert!(why.contains("another program runs in this terminal"), "{resp}");
        assert!(!screen(&s).contains("A5899_ZERO"), "zero bytes: {:?}", screen(&s));
        crate::state::p1_e0_stop_daemon(&d);
    }
}
