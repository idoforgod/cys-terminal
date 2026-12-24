//! A4578 slice A5 tests of worker-5 (695) for the cys binary, added after ORDER-ONE-CORE-ADD2-A4872-684.md point 1:
//! new tests of 695 go into a file of their own; the rows written before stay in a4578_red_tests.rs.

/// Names the M3 reset owner's wait; unset = the child does nothing.
#[cfg(unix)]
pub(crate) const A5_M3_OWNER: &str = "CYS_A4578_A5_M3_OWNER";

/// The reset owner of a4578_red_tests::a4578_a5_m3_a_factory_reset_in_progress_starts_nothing: a copy of this test
/// program named `cys` that waits (up to 60 s) until the row ends it. A value other than "1" is a file it creates first: the row
/// waits for it (this copy runs its own code) instead of a fixed pause.
#[cfg(unix)]
#[test]
#[ignore = "child process of the A5 P1 M3 row; a no-op unless it starts it"]
fn a4578_a5_m3_reset_owner_child() {
    if let Some(v) = std::env::var_os(A5_M3_OWNER) {
        if v.as_os_str() != "1" {
            std::fs::write(&v, "").expect("the ready mark of the reset owner");
        }
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

// A5 P1-P3 review round 1 (HEAD-RULING-A5-P123-R1-697.md), rows F1, F2, F3. The rig is a4578_red_tests.rs's.

/// F1. Only the REAL default socket is the base: `cys daemon start` on another `.../cys/cys.sock`, with the base service loaded
/// from an older plist, asks launchd nothing and writes no plist; it starts one cysd for that socket. 07b0d902: the socket's
/// shape decides, the old plist is repaired and the living base is unloaded with its seats.
#[cfg(target_os = "macos")]
#[test]
fn a4578_f1_a_socket_shaped_like_the_base_never_unloads_the_real_base() {
    use crate::a4578_red_tests::{a5_plist, A5Base, A5Scratch};
    let s = A5Scratch::new("f1");
    let mac = s.bundle_at(&s.home);
    let plist = a5_plist(&s.home, &std::fs::canonicalize(mac.join("cysd")).unwrap());
    let old = std::fs::read_to_string(&plist).unwrap().replace("  <key>ProcessType</key><string>Interactive</string>\n", "");
    std::fs::write(&plist, &old).unwrap();
    let sock = s.root.join("cys/cys.sock");
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    let fake = A5Base::start(&sock, &s.root.join("serve-now"));
    let envs = [("CYS_SOCKET", sock.to_str().unwrap()), ("A5_RC_LIST", "0"), ("A5_RC_LOAD", "0"), ("A5_RC_KICK", "0")];
    let (rc, err) = s.run_at(&mac.join("cys-a5"), &s.home, &["cys", "daemon", "start"], &envs);
    drop(fake);
    let marks = s.marks();
    let asked: Vec<&String> = marks.iter().filter(|m| m.starts_with("launchctl ") && !m.starts_with("launchctl list")).collect();
    assert!(asked.is_empty(), "the base service was changed for another socket: {asked:?}\n{err}");
    assert_eq!(std::fs::read_to_string(&plist).unwrap(), old, "the base plist was rewritten for another socket");
    assert_eq!(marks.iter().filter(|m| m.contains("cysd pid=")).count(), 1, "one direct start: {marks:?}");
    assert_eq!(rc, 0, "exit {rc}\n{err}");
}

/// F2. Exactly /Applications or <home>/Applications. 07b0d902: any folder whose name ends in Applications.
#[cfg(target_os = "macos")]
#[test]
fn a4578_f2_only_the_two_applications_folders_may_register() {
    let refused = |p: &str| cys::launchd::start_may_register(std::path::Path::new(p)).err().is_some_and(|e| e.contains("is not inside"));
    assert!(refused("/tmp/build/Applications/cys.app/Contents/MacOS/cysd"), "a build folder named Applications may register");
    assert!(!refused("/Applications/cys.app/Contents/MacOS/cysd"), "CONTROL: the installed app");
    let user = cys::home_dir().join("Applications/cys.app/Contents/MacOS/cysd");
    assert!(!refused(user.to_str().unwrap()), "CONTROL: the per-user app");
}

/// F3. The service runs (kickstart 0) but the daemon never answers: after the wait ONE direct start, then the wait again.
/// 07b0d902: an error after 15 s and no Javis at all.
#[cfg(target_os = "macos")]
#[test]
fn a4578_f3_a_service_that_runs_and_never_answers_gives_one_direct_start() {
    use crate::a4578_red_tests::{A5Base, A5Scratch};
    let s = A5Scratch::new("f3");
    let mac = s.bundle_at(&s.home);
    let base = s.base_socket();
    std::fs::create_dir_all(base.parent().unwrap()).unwrap();
    // the base serves only after a cysd was started directly, never after the kickstart
    let (direct, marks, done) = (s.root.join("serve-direct"), s.marks.clone(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let (go, stop) = (direct.clone(), done.clone());
    let watch = std::thread::spawn(move || {
        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
            if std::fs::read_to_string(&marks).unwrap_or_default().contains("cysd pid=") {
                let _ = std::fs::write(&go, "");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
    let fake = A5Base::start(&base, &direct);
    let (rc, err) = s.run_at(&mac.join("cys-a5"), &s.home, &["cys", "daemon", "start"], &[("A5_RC_LOAD", "0"), ("A5_RC_KICK", "0")]);
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = watch.join();
    drop(fake);
    let marks = s.marks();
    assert_eq!(marks.iter().filter(|m| m.starts_with("launchctl kickstart")).count(), 1, "CONTROL: one run of the service: {marks:?}"); // wallclock: guard the 50 ms is the poll of a watcher that waits for the direct start's mark; cys waits 15 s after it (daemon_start)
    let starts: Vec<&String> = marks.iter().filter(|m| m.contains("cysd pid=")).collect();
    assert_eq!(starts.len(), 1, "direct starts after a service that never answers, want one: {marks:?}\n{err}");
    assert!(starts[0].contains("direct=1"), "not marked: {}", starts[0]);
    assert_eq!(rc, 0, "exit {rc}\n{err}");
}

// A5 P5 (HEAD-RULING-A5-P5-697.md), rows 33 and 38. DANGER: the takeover of v0.15.5 runs `pkill -TERM -f MacOS/cysd`, which is every
// live lane of this Mac. These rows give the CLI a PATH that holds the scratch fakes ONLY: no real pkill, kill or launchctl is found.

/// `launchctl` with a memory (a label it booted out or unloaded answers 113), `pkill` that only marks, and `kill` that marks and
/// signals the one pid in A5_MAY_KILL. sh builtins only: the PATH has no /bin. Returns the PATH.
#[cfg(target_os = "macos")]
fn p5_fakes(s: &crate::a4578_red_tests::A5Scratch) -> String {
    use std::os::unix::fs::PermissionsExt;
    let (m, gone) = (s.marks.display(), s.root.join("gone"));
    std::fs::create_dir_all(&gone).unwrap();
    let launchctl = format!(
        "#!/bin/sh\necho \"launchctl $*\" >> '{m}'\nl=\"${{2##*/}}\"\ncase \"$1\" in\n  bootout) : > '{g}'/\"$l\"; exit 0 ;;\n  \
         print) [ -e '{g}'/\"$l\" ] && exit 113; echo 'state = not running'; exit 0 ;;\n  list) [ -e '{g}'/\"$2\" ] && exit 113; exit 0 ;;\n  \
         load|unload) exit 0 ;;\nesac\nexit 5\n",
        g = gone.display()
    );
    let pkill = format!("#!/bin/sh\necho \"pkill $*\" >> '{m}'\nexit 0\n");
    let kill = format!("#!/bin/sh\necho \"kill $*\" >> '{m}'\n[ \"$2\" = \"$A5_MAY_KILL\" ] && kill -TERM \"$2\"\nexit 0\n");
    for (name, body) in [("launchctl", launchctl), ("pkill", pkill), ("kill", kill)] {
        std::fs::write(s.bin.join(name), body).unwrap();
        std::fs::set_permissions(s.bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    s.bin.display().to_string()
}

/// Row 33 (condition 3, M5, M6). `cys daemon uninstall` takes the base and every lane service of ours out and says before how many
/// departments that stops. A plist counts as ours only when its file name, its Label and its program (a cysd) agree: two that begin
/// like ours and do not agree stay, with one line each. v0.15.5: only the base goes; the lanes' jobs and files stay.
#[cfg(target_os = "macos")]
#[test]
fn a4578_c3_daemon_uninstall_removes_the_base_and_every_lane_label() {
    use crate::a4578_red_tests::{a5_plist, A5Scratch};
    let s = A5Scratch::new("c3u");
    let path = p5_fakes(&s);
    let cysd = s.bin.join("cysd");
    let base = a5_plist(&s.home, &cysd);
    let dir = base.parent().unwrap();
    let write = |file: &str, lane: &str, program: &std::path::Path| {
        let (log, sock, pack) = (s.root.join("l"), s.home.join(format!(".local/state/cys-dept-{lane}/cys.sock")), s.home.join("pack"));
        let p = cys::launchd::LanePlist { lane, daemon: program, log: &log, home: &s.home, socket: &sock, pack: &pack, account: None };
        std::fs::write(dir.join(file), cys::launchd::render_lane_plist(&p)).unwrap();
    };
    write("com.cysjavis.cysd.dept-1.plist", "dept-1", &cysd);
    write("com.cysjavis.cysd.dept-2.plist", "dept-2", &cysd);
    write("com.cysjavis.cysd.foreign.plist", "someone-else", &cysd); // its Label is another one
    write("com.cysjavis.cysd.tool.plist", "tool", std::path::Path::new("/usr/bin/true")); // its program is no cysd
    let rows = serde_json::json!({"depts": {"dept-1": {"socket": s.home.join(".local/state/cys-dept-dept-1/cys.sock")},
        "dept-2": {"socket": s.home.join(".local/state/cys-dept-dept-2/cys.sock")}}});
    std::fs::create_dir_all(s.home.join(".cys")).unwrap();
    std::fs::write(s.home.join(".cys/depts.json"), rows.to_string()).unwrap();
    let (rc, err) = s.run(&["cys", "daemon", "uninstall"], &[("PATH", path.as_str())]);
    let left = |n: &str| dir.join(format!("com.cysjavis.cysd.{n}.plist")).exists();
    let ours: Vec<&str> = ["dept-1", "dept-2"].into_iter().filter(|n| left(n)).collect();
    assert!(!base.exists(), "CONTROL: the base plist is still there ({rc})\n{err}");
    assert!(ours.is_empty(), "lane services left after the uninstall: {ours:?}\n{err}");
    let marks = s.marks();
    let booted: Vec<&String> = marks.iter().filter(|m| m.starts_with("launchctl bootout") && m.contains("cysd.")).collect();
    assert_eq!(booted.len(), 2, "one bootout per lane of ours, no pattern: {marks:?}");
    assert!(left("foreign") && left("tool"), "a plist that is not ours was removed");
    assert_eq!(err.lines().filter(|l| l.contains("left alone")).count(), 2, "one line for each plist left alone:\n{err}");
    assert!(err.contains("2 departments"), "not said how many departments this stops:\n{err}");
    assert!(!marks.iter().any(|m| m.starts_with("pkill")), "{marks:?}");
    assert_eq!(rc, 0, "{err}");
}

/// A stand-in daemon for row 38: this test program under the name `cysd`, so that its pid is a cysd's. It waits (up to 60 s).
#[cfg(target_os = "macos")]
fn p5_standin(s: &crate::a4578_red_tests::A5Scratch, dir: &str) -> std::process::Child {
    let exe = s.root.join(dir).join("MacOS/cysd");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::hard_link(s.bin.join("cys-a5"), &exe).unwrap();
    std::process::Command::new(exe)
        .args(["a4578_a5_tests::a4578_a5_m3_reset_owner_child", "--exact", "--ignored", "--test-threads=1"])
        .env(A5_M3_OWNER, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start a stand-in daemon")
}

/// Row 38 (P3-PLAN ruling point 5). Two daemons; this socket's one accepts and gives no pid. The takeover stops that one, found by
/// the lock file of the socket's folder, and no other; without a pid anywhere it changes nothing. v0.15.5: `pkill` by name, every lane.
#[cfg(target_os = "macos")]
#[test]
fn a4578_p5_takeover_stops_only_the_daemon_of_this_socket() {
    use crate::a4578_red_tests::A5Scratch;
    for known in [true, false] {
        let s = A5Scratch::new(if known { "p5t" } else { "p5n" });
        let path = p5_fakes(&s);
        let (mut mine, mut other) = (p5_standin(&s, "a"), p5_standin(&s, "b")); // each ends by itself after 60 s
        let sock = s.base_socket();
        std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
        let silent = std::os::unix::net::UnixListener::bind(&sock).unwrap(); // accepts and hangs up: no identify
        std::thread::spawn(move || silent.incoming().for_each(drop));
        if known {
            std::fs::write(sock.with_file_name("cys.lock"), mine.id().to_string()).unwrap();
        }
        let pid = mine.id().to_string();
        // launchd takes a real daemon's exit at once; here this thread does, else the pid stays as a zombie
        let mine = std::thread::spawn(move || mine.wait());
        let envs = [("PATH", path.as_str()), ("A5_MAY_KILL", pid.as_str())];
        let (rc, err) = s.run(&["cys", "daemon", "install", "--takeover"], &envs);
        let (stopped, alive) = (mine.is_finished(), other.try_wait().unwrap().is_none());
        if !stopped {
            unsafe { libc::kill(pid.parse().unwrap(), libc::SIGKILL) }; // our own stand-in, its wait is still open
        }
        let _ = (mine.join(), other.kill(), other.wait());
        let marks = s.marks();
        let pkill: Vec<&String> = marks.iter().filter(|m| m.starts_with("pkill")).collect();
        assert!(pkill.is_empty(), "pid known {known}: every lane's daemon would be stopped by name: {pkill:?}\n{err}");
        assert!(alive, "the other daemon was stopped too");
        if known {
            assert!(stopped, "the daemon of this socket was not stopped: {marks:?}\n{err}");
            assert_eq!((rc, marks.iter().filter(|m| m.starts_with("launchctl load")).count()), (0, 1), "the takeover did not load the service: {marks:?}\n{err}");
        } else {
            assert!(!stopped && !marks.iter().any(|m| m.starts_with("kill") || m.contains("load")), "no pid, and something was changed: {marks:?}");
            assert!(rc != 0 && err.contains("nothing was stopped"), "no plain error ({rc}):\n{err}");
        }
    }
}

/// F-7 (P5 review round 1). `daemon install` registers the BASE: on a department's socket it is refused in one line, before a plist is
/// written or anything is stopped. 2f325234: the department's daemon is stopped and the base's plist is written and reloaded.
#[cfg(target_os = "macos")]
#[test]
fn a4578_p5r1_f7_a_takeover_on_a_departments_socket_touches_nothing() {
    use crate::a4578_red_tests::A5Scratch;
    for args in [vec!["cys", "daemon", "install", "--takeover"], vec!["cys", "daemon", "install"]] {
        let s = A5Scratch::new("r1f7");
        let path = p5_fakes(&s);
        let sock = s.root.join("cys-dept-d1/cys.sock");
        let envs = [("PATH", path.as_str()), ("CYS_SOCKET", sock.to_str().unwrap())];
        let (rc, err) = s.run(&args, &envs);
        let plist = s.home.join("Library/LaunchAgents/com.cysjavis.cysd.plist");
        assert!(!plist.exists() && s.marks().is_empty(), "{args:?}: the base service was changed for a department's socket: {:?}\n{err}", s.marks());
        assert!(rc != 0 && err.contains("the base"), "{args:?}: no plain refusal ({rc}):\n{err}");
    }
}

/// F-11 (P5 review round 1). A department list that cannot be read is "an unknown number", never 0.
#[cfg(target_os = "macos")]
#[test]
fn a4578_p5r1_f11_an_unreadable_list_is_not_zero_departments() {
    use crate::a4578_red_tests::{a5_plist, A5Scratch};
    let s = A5Scratch::new("r1f11");
    let path = p5_fakes(&s);
    a5_plist(&s.home, &s.bin.join("cysd"));
    std::fs::create_dir_all(s.home.join(".cys")).unwrap();
    std::fs::write(s.home.join(".cys/depts.json"), "{ broken").unwrap();
    let (_, err) = s.run(&["cys", "daemon", "uninstall"], &[("PATH", path.as_str())]);
    assert!(!err.contains(" 0 departments") && err.contains("an unknown number of departments"), "an unreadable list was counted as 0 departments:\n{err}");
}

/// A5963 x A4578 A5 P1 (head 722, TICKET-A5963-GATE69). A refusal by `cys connector gate` is an answer: it ends with 1, its reason on
/// stdout, also when no daemon answers; the role gate hook shows the reason for 1 only. 3ff86ace3: the right text with exit 69, and the
/// seat read "could not verify" instead. What really failed because no daemon runs keeps 69 (the control row).
#[cfg(unix)]
#[test]
fn a5963_gate69_a_refusal_without_a_daemon_is_an_answer_and_keeps_1() {
    use crate::a4578_red_tests::{A5Scratch, A5_CHILD_ARGS};
    let s = A5Scratch::new("gate69");
    let (pack, sock) = (s.root.join("pack"), s.root.join("none.sock"));
    let ledger = cys::refusing_checks::ledger_path(&pack);
    std::fs::create_dir_all(ledger.parent().unwrap()).unwrap();
    // an opening that a seat wrote itself: the gate has to ask the daemon for the head's signature
    let line = r#"{"ts":"2026-12-20T00:00:00Z","check":"connector-tool","name":"cso mcp__our-shop__get_stock","outcome":"opened","by":"master","why":"a line that a seat wrote"}"#;
    std::fs::write(&ledger, format!("{line}\n")).unwrap();
    let cys = |argv: &[&str]| {
        let out = std::process::Command::new(s.bin.join("cys-a5"))
            .args(["a4578_red_tests::a4578_a5_cli_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
            .env_clear()
            .env("RUST_MIN_STACK", "8388608")
            .env("PATH", format!("{}:/usr/bin:/bin", s.bin.display()))
            .env("HOME", &s.home)
            .env("TMPDIR", &s.root)
            .env("CYS_SOCKET", &sock)
            .env("CYS_PACK_DIR", &pack)
            .env("CYS_STATE_DIR", s.root.join("state"))
            .env("CYS_NO_AUTOSTART", "1")
            .env(A5_CHILD_ARGS, serde_json::to_string(argv).unwrap())
            .stdin(std::process::Stdio::null())
            .output()
            .expect("spawn the child CLI");
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let gate = |role: &str, tool: &str| cys(&["cys", "connector", "gate", "--role", role, "--tool", tool]);
    // controls: a command that needs the daemon keeps 69, and a listed tool passes without one
    let (rc, _, err) = cys(&["cys", "status"]);
    assert!(rc == 69 && err.contains("cysd is not running"), "control: `cys status` ended with {rc}:\n{err}");
    let (rc, out, err) = gate("cso", "mcp__coding-brain__search_cards");
    assert!(rc == 0 && out.contains("pass"), "control: a listed tool ended with {rc}:\n{out}\n{err}");
    let publish = "mcp__claude-artifacts__publish_version";
    let rows = [
        ("worker-5", publish, "cys approval sign --prefix"),
        ("master", publish, "cys approval sign --prefix"),
        ("cso", "mcp__our-shop__get_stock", "부서장의 서명이 없어"),
    ];
    let mut wrong = Vec::new();
    for (role, tool, reason) in rows {
        let (rc, out, _) = gate(role, tool);
        if rc != 1 || !out.contains(reason) {
            wrong.push(format!("{role} {tool}: exit {rc}, the reason on stdout: {}", out.contains(reason)));
        }
    }
    assert!(wrong.is_empty(), "a refusal has to end with 1 and its reason:\n{}", wrong.join("\n"));
    assert!(s.marks().is_empty(), "something was started: {:?}", s.marks());
}
