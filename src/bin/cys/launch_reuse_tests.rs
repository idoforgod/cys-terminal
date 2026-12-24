//! LAUNCH-REUSE (CEO A4929; round/tickets-0156/ORDER-LAUNCH-REUSE-A4929-697.md, W 702, 2026-12-17): a launch never closes and never
//! types over a seat it did not create. The daemon gives a second `launch-agent` of the same role, agent and folder inside 120 s the
//! FIRST launch's seat back (`idempotent_reuse: true`). Each row runs the real `run_launch_agent_opts` in a child of this test program
//! against a fake daemon on a scratch socket (scratch HOME and pack, no login folder, no agent process) and reads the child's exit
//! code, its stdout and stderr, and which calls the daemon got.
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

const CHILD: &str = "CYS_A4929_LAUNCH_CHILD";
const SHELL: &str = "user@mac ~ % ";

/// No row of its own: the child half (a plain pass in a normal run). The variable holds the folder to launch in.
#[test]
fn a4929_launch_child() {
    if let Ok(cwd) = std::env::var(CHILD) {
        std::process::exit(run_launch_agent_opts("worker", "claude", Some(cwd), false, None, false, None, Value::Null, false));
    }
}

/// What the fake daemon says about seat 7. Every `surface.set_meta` is refused (meta_denied, what the daemon tells a caller seat about
/// another seat's recorded agent), so a launch that types always ends there as a failed launch, without the readiness wait.
struct Seat {
    reused: bool,
    agent: Option<&'static str>,
    alive: Option<bool>,
    gate: Option<&'static str>,
    list_ok: bool,
    screen: &'static str,
}

/// What one launch did: exit code, the calls that type into, register or close a seat (in order), the typed texts, stdout, stderr.
struct Did {
    rc: Option<i32>,
    acts: Vec<String>,
    typed: String,
    close_cause: Value,
    key: String,
    out: String,
    err: String,
}

fn launch_on(seat: Seat) -> Did {
    launch_in(seat, "/tmp")
}

#[cfg(unix)] // the module is #[cfg(all(test, unix))] (src/bin/cys.rs); the window-policy guard reads this file alone
fn launch_in(seat: Seat, cwd: &str) -> Did {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::path::PathBuf::from(format!("/tmp/a4929-{}-{n}", std::process::id())); // short: a socket path has 104 bytes
    std::fs::create_dir_all(dir.join("pack/directives")).unwrap();
    let agents = cys::pack::PACK_ALL.iter().find(|(p, _)| *p == "agents.json").map(|(_, b)| *b).expect("embedded agents.json");
    std::fs::write(dir.join("pack/agents.json"), agents).unwrap();
    std::fs::write(dir.join("pack/directives/WORKER_DIRECTIVE.md"), "W").unwrap();
    std::fs::write(dir.join("pack/directives/RSI_LEARNING_DIRECTIVE.md"), "R").unwrap();
    let sock = dir.join("s.sock");
    let listener = UnixListener::bind(&sock).expect("fake daemon socket");
    let config = dir.join("config").display().to_string();
    let server = std::thread::spawn(move || {
        let mut calls: Vec<(String, Value)> = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut line = String::new();
            if BufReader::new(&mut stream).read_line(&mut line).is_err() || line.trim().is_empty() {
                continue;
            }
            let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
            let method = req["method"].as_str().unwrap_or("").to_string();
            if method == "__stop" {
                break;
            }
            calls.push((method.clone(), req["params"].clone()));
            let refuse = |code: &str, why: &str| json!({"id": req["id"], "ok": false, "error": {"code": code, "message": why}});
            let reply = match method.as_str() {
                "surface.list" if !seat.list_ok => refuse("internal", "stub: no list"),
                "surface.set_meta" => refuse("meta_denied", "stub: may not overwrite the live agent meta of another surface"),
                _ => {
                    let result = match method.as_str() {
                        "surface.create" => {
                            let mut r = json!({"surface_id": 7, "surface_ref": "surface:7", "pid": 1, "claude_config_dir": config,
                                               "config_dir_is_launch_folder": true});
                            if seat.reused {
                                r["idempotent_reuse"] = json!(true);
                            }
                            r
                        }
                        "surface.list" => json!({"surfaces": [{"surface_id": 7, "surface_ref": "surface:7", "role": "worker", "exited": false,
                            "agent": seat.agent, "agent_alive": seat.alive, "line_count": 1, "rows": 40,
                            "gate_pending": seat.gate.map(|g| json!({"gate": g, "since": 1.0}))}]}),
                        "surface.read_text" => json!({"text": seat.screen, "rows": 40, "quiet_secs": 5.0, "line_count": 1, "next_cursor": 1}),
                        _ => json!({"ok": true}),
                    };
                    json!({"id": req["id"], "ok": true, "result": result})
                }
            };
            let _ = writeln!(stream, "{reply}");
        }
        calls
    });
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "launch_reuse_tests::a4929_launch_child", "--nocapture", "--test-threads=1"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("RUST_MIN_STACK", "8388608")
        .env(CHILD, cwd)
        .env("HOME", &dir)
        .env("TMPDIR", &dir)
        .env("CYS_SOCKET", &sock)
        .env("CYS_PACK_DIR", dir.join("pack"))
        .env("CYS_CONFIG_DIR", dir.join("config"))
        .env("CYS_LOCAL_DIR", dir.join("local"))
        .env("CYS_NO_AUTOSTART", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("child launch");
    // a hung child is ended, its exit code is then None
    let until = std::time::Instant::now() + std::time::Duration::from_secs(90);
    while child.try_wait().expect("wait").is_none() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = child.kill();
    let (mut out, mut err) = (String::new(), String::new());
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    let rc = child.wait().expect("reap").code();
    let _ = writeln!(UnixStream::connect(&sock).expect("stop the fake daemon"), "{}", json!({"id": 0, "method": "__stop"}));
    let calls = server.join().expect("fake daemon");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(calls.iter().any(|(m, _)| m == "surface.create"), "fixture: the launch did not reach the daemon: {out} {err}");
    let acting = ["surface.send_text", "surface.send_key", "surface.set_meta", "surface.close"];
    Did {
        rc,
        acts: calls.iter().filter(|(m, _)| acting.contains(&m.as_str())).map(|(m, _)| m.trim_start_matches("surface.").to_string()).collect(),
        typed: calls.iter().filter(|(m, _)| m == "surface.send_text").filter_map(|(_, p)| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        close_cause: calls.iter().find(|(m, _)| m == "surface.close").map_or(Value::Null, |(_, p)| p["cause"].clone()),
        key: calls.iter().find(|(m, _)| m == "surface.create").and_then(|(_, p)| p["idempotency_key"].as_str()).unwrap_or_default().to_string(),
        out,
        err,
    }
}

const STAYS: &str = "surface:7 was there before this launch: it stays open";

/// L1 + L3 (RED a, c). A reused seat that is still an empty shell (the first launch was cut off before it typed) is booted: the launch
/// line is typed. That launch fails here (set_meta refused): the seat lives, the launch says so and ends with 1. fc5e3e10 closes the
/// seat (dept-11, repair c3a0a8a73153).
#[test]
fn a4929_l1_a_failed_second_launch_never_closes_the_seat_it_was_given_back() {
    let d = launch_on(Seat { reused: true, agent: None, alive: None, gate: None, list_ok: true, screen: SHELL });
    assert!(d.typed.contains("claude"), "L3: the reused empty shell was not booted: {:?} {}", d.acts, d.err);
    assert_eq!((d.rc, d.acts.contains(&"close".to_string())), (Some(1), false), "L1 (exit code, the given-back seat was closed): {}", d.err);
    assert!(d.err.contains(STAYS), "L1: the launch does not say that the seat stays: {}", d.err);
}

/// L2 (RED b). The seat already has its agent recorded, seen alive or still starting (`agent_alive` null): the same launch asked twice.
/// Nothing is typed, registered or closed, stdout carries the same seat, exit 0. fc5e3e10 types its launch line into the agent.
#[test]
fn a4929_l2_a_second_launch_types_nothing_into_a_seat_with_its_agent() {
    for alive in [Some(true), None] {
        let d = launch_on(Seat { reused: true, agent: Some("claude"), alive, gate: None, list_ok: true, screen: "\u{276f} " });
        assert_eq!((d.rc, d.acts.clone()), (Some(0), vec![]), "L2 alive={alive:?} (exit code, acts on the seat): {}", d.err);
        assert!(d.out.contains("surface:7"), "L2: stdout does not name the seat: {}", d.out);
    }
}

/// L2, the edges. (1) The seat is marked as held at a first-run gate and the gate is no longer on its screen: still held (78, as the first
/// launch said; `cys boot` adopts it and types the directive), nothing typed. (2) The seat list cannot be read: nothing is typed into a
/// seat whose state is not known, exit 1, the seat stays.
#[test]
fn a4929_l2_a_held_seat_stays_held_and_an_unread_list_types_nothing() {
    let d = launch_on(Seat { reused: true, agent: Some("claude"), alive: Some(true), gate: Some("claude-login"), list_ok: true, screen: "\u{276f} " });
    assert_eq!((d.rc, d.acts.clone()), (Some(cys::EXIT_GATE_PENDING), vec![]), "L2 held seat (exit code, acts on the seat): {}", d.err);
    let d = launch_on(Seat { reused: true, agent: Some("claude"), alive: Some(true), gate: None, list_ok: false, screen: "\u{276f} " });
    assert_eq!((d.rc, d.acts.clone()), (Some(1), vec![]), "L2 unread list (exit code, acts on the seat): {}", d.err);
    assert!(d.err.contains(STAYS), "L1: the launch does not say that the seat stays: {}", d.err);
}

/// CONTROLS, green before and after. A launch that made its own seat and fails closes it (cause "reap": no tombstone). A reused seat whose
/// recorded agent the daemon saw END is a shell again: it is booted as before.
#[test]
fn a4929_control_an_own_seat_is_closed_and_a_seat_whose_agent_ended_is_booted() {
    let d = launch_on(Seat { reused: false, agent: None, alive: None, gate: None, list_ok: true, screen: SHELL });
    assert_eq!((d.rc, d.close_cause.clone()), (Some(1), json!("reap")), "control: an own seat that failed stays open: {:?} {}", d.acts, d.err);
    let d = launch_on(Seat { reused: true, agent: Some("claude"), alive: Some(false), gate: None, list_ok: true, screen: SHELL });
    assert!(d.typed.contains("claude"), "control: a seat whose agent ended was not booted: {:?} {}", d.acts, d.err);
}

/// U1 (review, codex 3). The reuse key names the folder itself: /tmp/Aa and /tmp/BB, which had the same 31-fold number, give two keys, so the
/// second launch gets its own seat. The same folder twice still gives one key. c3c5966e: one key for both folders.
#[test]
fn a4929_u1_two_folders_never_share_a_reuse_key() {
    let key = |cwd: &str| launch_in(Seat { reused: false, agent: None, alive: None, gate: None, list_ok: true, screen: SHELL }, cwd).key;
    let (aa, bb) = (key("/tmp/Aa"), key("/tmp/BB"));
    assert!(aa.contains("/tmp/Aa") && bb.contains("/tmp/BB"), "U1: the key does not name its folder: {aa} {bb}");
    assert_ne!(aa, bb, "U1: two folders share a reuse key");
    assert_eq!(aa, key("/tmp/Aa"), "U1: the same launch twice has two keys");
}

/// U2 (review, gemini 1). A seat that has exited is not "there", whatever its last record says: the launch does not answer "nothing to do".
/// CONTROL: the same row of a seat that lives is there. c3c5966e: both are.
#[test]
fn a4929_u2_an_exited_seat_is_not_there() {
    let there = |exited: bool| {
        reused_seat_verdict(&[json!({"surface_id": 7, "agent": "claude", "agent_alive": true, "exited": exited, "gate_pending": null})], 7).is_some()
    };
    assert_eq!((there(true), there(false)), (false, true), "U2 (an exited seat, a living seat) counted as there");
}
