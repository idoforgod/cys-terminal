//! A4578 S2: a restore starts each role once, in its own folder. HEAD-RULING-S2-DESIGN-697.md (c51e1fb1), design S2-DESIGN-703.md.
//! Worker-5 703, 2026-12-17. The real `cys restore` against a scratch daemon that counts the windows it is asked for and opens none.
//! Scratch HOME, PATH = fakes only. The records and the wanted answers stand in ONE file that phoenix's test reads too.
#![cfg(all(test, unix))]
use crate::a4578_red_tests::{A5Scratch, A5_CHILD_ARGS};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const RECORDS: &str = include_str!("../../../cysjavis-pack/bin/tests/fixtures/a4578_s2_records.json");

/// One lane d1 with a registered folder. Its daemon answers `system.topology` with `saved`, counts surface.create as (role, folder) and
/// refuses it; with `hold` the role counts as occupied from then on (another restorer has it), and the FIRST create is held until a
/// `system.topology` comes in after it began: the other restore has read the roles (INT3 R5: an event in place of a 1500 ms pause).
/// S2 r2: it also keeps the methods asked (`calls`), and a row may set the reply to its second `system.topology` (`later`, topology_later).
struct Lane {
    s: A5Scratch,
    sock: PathBuf,
    pack: PathBuf,
    made: Arc<Mutex<Vec<(String, String)>>>,
    calls: Arc<Mutex<Vec<String>>>,
    later: Arc<Mutex<Option<Value>>>,
}

impl Lane {
    fn new(tag: &str, saved: Value, registered: &str, hold: bool) -> Self {
        let s = A5Scratch::new(tag);
        let home = s.home.display().to_string();
        let (sock, pack) = (s.home.join(".local/state/cys-dept-d1/cys.sock"), s.home.join(".cys/pack-dept-d1"));
        for d in [sock.parent().unwrap(), &pack.join("round"), &s.home.join("project"), &s.home.join("other"), &s.home.join("work"), &s.home.join(".cys/local/base/office")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(pack.join("agents.json"), json!({"claude": {"cmd": "claude", "env": {}}}).to_string()).unwrap();
        let row = json!({"socket": sock, "pack_dir": pack, "role": "dept-master", "cwd": registered.replace("@HOME@", &home)});
        std::fs::write(s.home.join(".cys/depts.json"), json!({"depts": {"d1": row}}).to_string()).unwrap();
        let text = saved.to_string().replace("@HOME@", &home).replace("@PACK@", pack.to_str().unwrap());
        let saved: Value = serde_json::from_str(&text).unwrap();
        let made: Arc<Mutex<Vec<(String, String)>>> = Default::default();
        let (calls, later, reads): (Arc<Mutex<Vec<String>>>, Arc<Mutex<Option<Value>>>, Arc<Mutex<u32>>) = Default::default();
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let (seen, live) = (made.clone(), Arc::new(Mutex::new(Vec::<String>::new())));
        let (asked, after) = (calls.clone(), later.clone());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let (seen, live, saved) = (seen.clone(), live.clone(), saved.clone());
                let (asked, after, reads) = (asked.clone(), after.clone(), reads.clone());
                std::thread::spawn(move || {
                    let mut w = c.try_clone().unwrap();
                    for line in BufReader::new(c).lines().map_while(Result::ok) {
                        let r: Value = serde_json::from_str(&line).unwrap_or_default();
                        asked.lock().unwrap().push(r["method"].as_str().unwrap_or("").to_string());
                        if let Some(v) = topology_later(&r, &reads, &after) {
                            let _ = writeln!(w, "{v}");
                            continue;
                        }
                        let role = r["params"]["role"].as_str().unwrap_or("?").to_string();
                        let no = |code: &str| json!({"id": r["id"], "ok": false, "error": {"code": code, "message": "scratch daemon"}});
                        let a = match r["method"].as_str().unwrap_or("") {
                            "system.topology" => {
                                let l: Vec<Value> = live.lock().unwrap().iter().map(|r| json!({"role": r, "surface_id": 9, "seat": "agent"})).collect();
                                json!({"id": r["id"], "ok": true, "result": {"live": l, "saved": saved, "tombstones": []}})
                            }
                            "surface.create" => {
                                let first = {
                                    let mut s = seen.lock().unwrap();
                                    s.push((role.clone(), r["params"]["cwd"].as_str().unwrap_or("none").to_string()));
                                    s.len() == 1
                                };
                                if hold {
                                    let (at, until) = (*reads.lock().unwrap(), std::time::Instant::now() + std::time::Duration::from_secs(60));
                                    while first && *reads.lock().unwrap() == at && std::time::Instant::now() < until {
                                        std::thread::sleep(std::time::Duration::from_millis(10));
                                    }
                                    live.lock().unwrap().push(role);
                                }
                                no("internal")
                            }
                            "system.resolve_role" if live.lock().unwrap().contains(&role) => json!({"id": r["id"], "ok": true, "result": {"surface_id": 9}}),
                            "system.resolve_role" => no("not_found"),
                            _ => json!({"id": r["id"], "ok": true, "result": {}}),
                        };
                        let _ = writeln!(w, "{a}");
                    }
                });
            }
        });
        Lane { s, sock, pack, made, calls, later }
    }

    /// `cys <args>` in this lane: (exit code, stderr); the windows asked for are in `made`.
    fn run(&self, args: &[&str]) -> (i32, String) {
        let envs = [("PATH", self.s.bin.to_str().unwrap()), ("CYS_SOCKET", self.sock.to_str().unwrap()), ("CYS_PACK_DIR", self.pack.to_str().unwrap())];
        self.s.run(args, &envs)
    }

    fn plain(&self, t: &str) -> String {
        t.replace(self.pack.to_str().unwrap(), "@PACK@").replace(self.s.home.to_str().unwrap(), "@HOME@")
    }

    fn asked(&self, role: &str) -> Vec<String> {
        self.made.lock().unwrap().iter().filter(|(r, _)| r == role).map(|(_, c)| self.plain(c)).collect()
    }

    /// INT3 R5: until the first window is asked for (that restore holds the launch lock), in place of a fixed 300 ms pause.
    fn wait_first_create(&self) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.made.lock().unwrap().is_empty() {
            assert!(std::time::Instant::now() < until, "the first restore asked for no window in 60 s"); // wallclock: guard ends only a wait for a restore that never starts; the counts below decide
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// Every case of the file, the records in both orders: each role once, in the wanted folder. 2f325234 and before: a role with two records
/// is started twice. The cases with one record per role are the controls.
#[test]
fn a4578_s2_one_seat_per_role_from_the_same_records_as_phoenix() {
    let all: Value = serde_json::from_str(RECORDS).unwrap();
    let mut wrong = Vec::new();
    for (n, case) in all["cases"].as_array().unwrap().iter().enumerate() {
        for back in [false, true] {
            let mut saved = case["entries"].as_array().unwrap().clone();
            if back { saved.reverse() }
            let l = Lane::new(&format!("s2a{n}{back}"), json!(saved), "@HOME@", false);
            let (rc, err) = l.run(&["cys", "restore"]);
            for (role, want) in case["want"].as_object().unwrap() {
                let got = l.asked(role);
                let twins = saved.iter().filter(|e| e["role"] == json!(role)).count();
                let lines = err.lines().filter(|l| l.contains(role.as_str()) && l.contains("second record of this role")).count();
                if got.len() == 1 && lines != twins - 1 {
                    wrong.push(format!("{}, reversed {back}: {role}: {lines} lines for {} records that were not started\n{err}", case["name"], twins - 1));
                }
                if got != [want[1].as_str().unwrap()] {
                    wrong.push(format!("{}, reversed {back}: {role} started {} times: {got:?}, wanted {} ({rc}) {}", case["name"], got.len(), want[1], err.lines().last().unwrap_or("")));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Row 3, old records without a mark: two foreign folders = one seat, in the lane's registered folder.
#[test]
fn a4578_s2_two_records_in_foreign_folders_give_one_seat_in_the_registered_one() {
    let case = serde_json::from_str::<Value>(RECORDS).unwrap()["two_foreign"].clone();
    let l = Lane::new("s2f", case["entries"].clone(), "@HOME@", false);
    let (_, err) = l.run(&["cys", "restore"]);
    assert_eq!(l.asked("overseer"), [case["want_folder"].as_str().unwrap()], "overseer started in {:?}\n{err}", l.asked("overseer"));
}

/// Rows 6 and 12 (2a). No saved folder, or one that is gone: the registered folder, never the folder of the process, never a folder that does
/// not exist; a folder that is gone is named in one line. bc8b845b: the first starts where `cys` was called, the second asks for the gone one.
#[test]
fn a4578_s2_no_folder_or_a_gone_one_is_the_registered_folder() {
    let rec = |cwd: Value| json!([{"role": "worker", "agent": "claude", "cwd": cwd, "session_id": "w1"}]);
    let l = Lane::new("s2n", rec(Value::Null), "@HOME@/work", false);
    let (_, err) = l.run(&["cys", "restore"]);
    assert_eq!(l.asked("worker"), ["@HOME@/work"], "no saved folder: started in the folder of the process\n{err}");
    let l = Lane::new("s2g", rec(json!("@HOME@/gone")), "@HOME@/work", false);
    let (_, err) = l.run(&["cys", "restore"]);
    assert_eq!(l.asked("worker"), ["@HOME@/work"], "a folder that is gone was asked for\n{err}");
    assert_eq!(err.lines().filter(|t| l.plain(t).contains("@HOME@/gone") && l.plain(t).contains("@HOME@/work")).count(), 1, "no line names both folders\n{err}");
}

/// Row 7 (R8). Two restores at once (phoenix's and the app's): each role once. The one that comes second waits for the launch lock, asks the
/// daemon again and leaves the role alone. bc8b845b: both start it. (A lock that is not given in time: by reading.)
#[test]
fn a4578_s2_two_restores_at_once_start_each_role_once() {
    let saved = json!([{"role": "reviewer-codex", "agent": "claude", "cwd": "@HOME@", "session_id": "c"}, {"role": "overseer", "agent": "claude", "cwd": "@HOME@", "session_id": "o"}]);
    let l = Lane::new("s2t", saved, "@HOME@", true);
    std::thread::scope(|t| {
        t.spawn(|| l.run(&["cys", "restore"]));
        l.wait_first_create(); // the second one reads the live roles before the first has any (the first create waits for that read)
        t.spawn(|| l.run(&["cys", "restore", "--include-master"]));
    });
    for role in ["reviewer-codex", "overseer"] {
        assert_eq!(l.asked(role).len(), 1, "{role} started {} times", l.asked(role).len());
    }
}

/// One lane d1 whose role SEAT_ROLE has a live but EMPTY seat (surface 7): `cys restore` takes the in-seat way. The daemon counts the
/// launch lines (only they hold WORD); the first one is held `hold` s (a slow pane) and only then the seat counts as taken. It also counts
/// the windows asked for (surface.create, answered without an id): a start the fresh way. HEAD-RULING-S2-R1-JOB-707 P1: the role has no
/// typed-line wall (an `overseer` role refuses a program that is not claude before anything is typed, cys.rs:15856 and :16098); its
/// directive file is there, so a fresh composition can read it. S2 r2: a row may set the reply to its second `system.topology` (`later`).
struct EmptySeat {
    s: A5Scratch,
    sock: PathBuf,
    pack: PathBuf,
    launches: Arc<Mutex<u32>>,
    windows: Arc<Mutex<u32>>,
    later: Arc<Mutex<Option<Value>>>,
    /// K1: Some = the start shows a failure text although its agent lives, and the daemon's look at the seat is one read old (reads since the launch line).
    old_look: Arc<Mutex<Option<u32>>>,
    /// K2: the new output the start sees after its launch line, one text per look (2.5 s); after the last one the daemon answers with an error.
    play: Arc<Mutex<std::collections::VecDeque<&'static str>>>,
    played: Arc<Mutex<bool>>,
}

const WORD: &str = "s2m1-agent-word";
const SEAT_ROLE: &str = "reviewer-s2m1";

impl EmptySeat {
    fn new(tag: &str, hold: u64) -> Self {
        let s = A5Scratch::new(tag);
        let home = s.home.display().to_string();
        let (sock, pack) = (s.home.join(".local/state/cys-dept-d1/cys.sock"), s.home.join(".cys/pack-dept-d1"));
        for d in [sock.parent().unwrap(), &pack.join("round"), &pack.join("directives")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(pack.join("directives/REVIEWER_DIRECTIVE.md"), "S2M1-DIRECTIVE\n").unwrap();
        std::fs::write(pack.join("agents.json"), json!({"claude": {"cmd": WORD, "env": {}}}).to_string()).unwrap();
        std::fs::write(s.home.join(".cys/depts.json"), json!({"depts": {"d1": {"socket": sock, "pack_dir": pack, "role": "dept-master", "cwd": home}}}).to_string()).unwrap();
        let saved = json!([{"role": SEAT_ROLE, "agent": "claude", "cwd": home, "session_id": "o"}]);
        let (launches, windows, taken) = (Arc::new(Mutex::new(0u32)), Arc::new(Mutex::new(0u32)), Arc::new(Mutex::new(false)));
        let (later, reads): (Arc<Mutex<Option<Value>>>, Arc<Mutex<u32>>) = Default::default();
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let old_look: Arc<Mutex<Option<u32>>> = Default::default();
        let (play, played): (Arc<Mutex<std::collections::VecDeque<&'static str>>>, Arc<Mutex<bool>>) = Default::default();
        let (texts, over) = (play.clone(), played.clone());
        let (n, m, t, after, look) = (launches.clone(), windows.clone(), taken.clone(), later.clone(), old_look.clone());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let (n, m, t, saved) = (n.clone(), m.clone(), t.clone(), saved.clone());
                let (after, reads, look) = (after.clone(), reads.clone(), look.clone());
                let (texts, over) = (texts.clone(), over.clone());
                std::thread::spawn(move || {
                    let mut w = c.try_clone().unwrap();
                    for line in BufReader::new(c).lines().map_while(Result::ok) {
                        let r: Value = serde_json::from_str(&line).unwrap_or_default();
                        if let Some(v) = topology_later(&r, &reads, &after) {
                            let _ = writeln!(w, "{v}");
                            continue;
                        }
                        // K2: both reads of one look get the same text; the second one (`since_line`) moves on to the next
                        if r["method"] == "surface.read_text" && *n.lock().unwrap() > 0 && (*over.lock().unwrap() || !texts.lock().unwrap().is_empty()) {
                            let mut left = texts.lock().unwrap();
                            let text = if r["params"]["since_line"].is_null() { left.front().copied() } else { left.pop_front() };
                            *over.lock().unwrap() = true;
                            let v = match text {
                                Some(x) => json!({"id": r["id"], "ok": true, "result": {"text": x, "next_cursor": 1, "line_count": 1}}),
                                None => json!({"id": r["id"], "ok": false, "error": {"code": "k2_play_over", "message": "k2: the play is over"}}),
                            };
                            let _ = writeln!(w, "{v}");
                            continue;
                        }
                        let late = look.lock().unwrap().is_some() && *n.lock().unwrap() > 0; // K1: after the launch line
                        let result = match r["method"].as_str().unwrap_or("") {
                            "surface.read_text" if late => json!({"text": "zsh: command not found: s2-helper", "next_cursor": 1, "line_count": 1}),
                            "system.topology" => {
                                if late {
                                    let mut k = look.lock().unwrap();
                                    *k = k.map(|x| x + 1);
                                    *t.lock().unwrap() = *k >= Some(2); // the first read still shows the look from before the start
                                }
                                let seat = if *t.lock().unwrap() { "agent" } else { "empty" };
                                json!({"live": [{"role": SEAT_ROLE, "surface_id": 7, "seat": seat}], "saved": saved, "tombstones": []})
                            }
                            "surface.create" => {
                                *m.lock().unwrap() += 1;
                                json!({})
                            }
                            "surface.send_text" if r["params"]["text"].as_str().unwrap_or("").contains(WORD) => {
                                let first = { let mut k = n.lock().unwrap(); *k += 1; *k == 1 };
                                if first {
                                    std::thread::sleep(std::time::Duration::from_secs(hold));
                                    *t.lock().unwrap() = look.lock().unwrap().is_none();
                                }
                                json!({})
                            }
                            _ => json!({}),
                        };
                        let _ = writeln!(w, "{}", json!({"id": r["id"], "ok": true, "result": result}));
                    }
                });
            }
        });
        EmptySeat { s, sock, pack, launches, windows, later, old_look, play, played }
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        let envs = [("PATH", self.s.bin.to_str().unwrap()), ("CYS_SOCKET", self.sock.to_str().unwrap()), ("CYS_PACK_DIR", self.pack.to_str().unwrap())];
        self.s.run(args, &envs)
    }

    fn launches(&self) -> u32 {
        *self.launches.lock().unwrap()
    }

    fn windows(&self) -> u32 {
        *self.windows.lock().unwrap()
    }
}

/// Review 1, gemini M1 (HEAD-RULING-S2-R1-GEMINI-707). Two restores of one EMPTY seat (the in-seat way): one boot. The daemon holds the first
/// launch line 13 s (a slow pane) and only then counts the seat as taken; the second restore waits for the lock as the fresh way does
/// (RESTORE_LOCK_TICKS, 60 s), not 10 s. 8efea8fe: after 10 s it goes on, still sees the seat empty and sends the launch line a second time.
/// HEAD-RULING-S2-R1-JOB-707 P1: and no start the fresh way after it (no window asked for by either restore).
#[test]
fn a4578_s2_two_restores_of_one_empty_seat_boot_it_once() {
    let seat = EmptySeat::new("s2e", 13);
    let errs: Vec<String> = std::thread::scope(|sc| {
        let a = sc.spawn(|| seat.run(&["cys", "restore"]).1);
        // the second asks while the first holds the lock: INT3 R5, until the first launch line reached the seat, in place of a 300 ms pause
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while seat.launches() == 0 {
            assert!(std::time::Instant::now() < until, "the first restore sent no launch line in 60 s"); // wallclock: guard ends only a wait for a restore that never starts; the counts below decide
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let b = sc.spawn(|| seat.run(&["cys", "restore"]).1);
        vec![a.join().unwrap(), b.join().unwrap()]
    });
    let k = seat.launches();
    assert!(k >= 1, "CONTROL: no launch line reached the empty seat\n{}", errs.join("\n---\n"));
    assert_eq!(k, 1, "the empty seat got the launch line {k} times\n{}", errs.join("\n---\n"));
    let w = seat.windows();
    assert_eq!(w, 0, "a start the fresh way after the in-seat way: {w} windows asked for\n{}", errs.join("\n---\n"));
}

/// Review 1, m0 (HEAD 707 on S2-M0-LOCK-FACTS-708): a restore whose wait for another start's launch lock runs out starts NOTHING, on both
/// ways: exit EXIT_BOOT_BUSY (75, as `cys boot`), one line naming the role, no window asked for, no launch line. The test holds each lane's
/// boot lock past the wait (60 s). 8efea8fe: both ways go on without the lock (fresh after 120 s asks for a window; in-seat after 10 s
/// sends the launch line), and phoenix then starts the role a second way. HEAD-RULING-S2-R1-JOB-707 P1: every check is collected, so the
/// in-seat half shows its own text when the fresh half fails too; the in-seat busy does not start the role the fresh way (no window).
#[test]
fn a4578_s2_a_lock_held_past_the_wait_starts_nothing_on_either_way() {
    use std::os::unix::io::AsRawFd;
    let fresh = Lane::new("s2bf", json!([{"role": "overseer", "agent": "claude", "cwd": "@HOME@", "session_id": "o"}]), "@HOME@", false);
    let seat = EmptySeat::new("s2bs", 0);
    let hold = |sock: &PathBuf| {
        let f = std::fs::OpenOptions::new().create(true).write(true).open(sock.parent().unwrap().join("cys-boot.lock")).unwrap();
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0, "CONTROL: the test could not take the boot lock");
        f
    };
    let (_held_fresh, _held_seat) = (hold(&fresh.sock), hold(&seat.sock));
    let ((rf, ef), (rs, es)) = std::thread::scope(|t| {
        let a = t.spawn(|| fresh.run(&["cys", "restore"]));
        let b = t.spawn(|| seat.run(&["cys", "restore"]));
        (a.join().unwrap(), b.join().unwrap())
    });
    let busy = |e: &str, role: &str| e.lines().filter(|l| l.contains(role) && l.contains("another start holds the launch lock")).count();
    let mut wrong = Vec::new();
    if !fresh.asked("overseer").is_empty() {
        wrong.push(format!("fresh way: a window was asked for while another start held the lock ({rf})"));
    }
    if seat.launches() != 0 {
        wrong.push(format!("in-seat way: the seat got the launch line while another start held the lock ({rs})"));
    }
    if seat.windows() != 0 {
        wrong.push(format!("in-seat way: a window was asked for after the busy in-seat way ({rs})"));
    }
    if (rf, rs) != (cys::EXIT_BOOT_BUSY, cys::EXIT_BOOT_BUSY) {
        wrong.push(format!("exit codes (fresh, in-seat) {rf}, {rs}"));
    }
    if (busy(&ef, "overseer"), busy(&es, SEAT_ROLE)) != (1, 1) {
        wrong.push(format!("the busy line (fresh, in-seat) {}, {}", busy(&ef, "overseer"), busy(&es, SEAT_ROLE)));
    }
    assert!(wrong.is_empty(), "{}\n{ef}\n---\n{es}", wrong.join("\n"));
}

// ---- Review 2 (codex 700 r2; HEAD 707 on S2-R2-CODEX-PLAN-708.md, 3ea660a4: D1 = R, D2 = IN, D3 = skip) ----
// `cys restore` prints one line per role it leaves alone or cannot say, `[restore] role=<role> outcome=<word>`, on stdout; phoenix reads it.

/// S2 r2: the reply a row set (`later`, a whole reply without its id) to the SECOND `system.topology` of the lane: the read a restore makes
/// under the launch lock. The first is run_restore's own (by reading: no other read of it on `cys restore`'s way; run_command reads it for
/// drain only). Every other read is answered as before.
fn topology_later(r: &Value, reads: &Mutex<u32>, later: &Mutex<Option<Value>>) -> Option<Value> {
    if r["method"] != "system.topology" {
        return None;
    }
    let k = {
        let mut k = reads.lock().unwrap();
        *k += 1;
        *k
    };
    let mut v = later.lock().unwrap().clone().filter(|_| k == 2)?;
    v["id"] = r["id"].clone();
    Some(v)
}

/// S2 r2: `cys <args>` in a lane, with its stdout as well (a rig's `run` gives the exit code and stderr): (exit code, stdout, stderr).
/// The same child and environment as A5Scratch::run_at with the rigs' variables.
fn run_out(s: &A5Scratch, sock: &std::path::Path, pack: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    run_out_env(s, sock, pack, args, &[])
}

fn run_out_env(s: &A5Scratch, sock: &std::path::Path, pack: &std::path::Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let out = std::process::Command::new(s.bin.join("cys-a5"))
        .args(["a4578_red_tests::a4578_a5_cli_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env_clear()
        .env("RUST_MIN_STACK", "8388608")
        .env("PATH", &s.bin)
        .env("HOME", &s.home)
        .env("TMPDIR", &s.root)
        .env(A5_CHILD_ARGS, serde_json::to_string(args).unwrap())
        .env("CYS_SOCKET", sock)
        .env("CYS_PACK_DIR", pack)
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::null())
        .output()
        .expect("spawn the child CLI");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    assert!(stdout.contains("running 1 test"), "CONTROL: the child CLI did not run:\n{stdout}\n{stderr}");
    (out.status.code().unwrap_or(-1), stdout, stderr)
}

/// S2 r2: how many lines of `out` say `[restore] role=<role> outcome=<word>` (libtest may put its own words in front of the first one).
fn said(out: &str, role: &str, word: &str) -> usize {
    let line = format!("[restore] role={role} outcome={word}");
    out.lines().filter(|l| l.trim_end().ends_with(&line)).count()
}

/// S2 r2: a read the daemon cannot answer.
fn failed_read() -> Value {
    json!({"ok": false, "error": {"code": "internal", "message": "scratch daemon: this read fails"}})
}

/// S2 r2: a reply to the read under the lock with these live rows and tombstones.
fn read_with(live: Value, tombstones: Value) -> Value {
    json!({"ok": true, "result": {"live": live, "saved": [], "tombstones": tombstones}})
}

/// Review 2, codex M0, the in-seat way. The read under the launch lock FAILS and the daemon answers the rest (send works): nothing is typed,
/// no window is asked for, exit 1 and one line `outcome=unreadable`. 1a7a6f58: a failed read counts as "nobody holds the role", and the
/// launch line is typed into the seat.
#[test]
fn a4578_s2_r2_in_seat_a_failed_read_under_the_lock_types_nothing() {
    let seat = EmptySeat::new("s2r1s", 0);
    *seat.later.lock().unwrap() = Some(failed_read());
    let (rc, out, err) = run_out(&seat.s, &seat.sock, &seat.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert_eq!(seat.launches(), 0, "in-seat way: the seat got the launch line after a failed read under the lock\n{all}");
    assert_eq!(seat.windows(), 0, "in-seat way: a window was asked for after a failed read under the lock\n{all}");
    assert_eq!(said(&out, SEAT_ROLE, "unreadable"), 1, "in-seat way: no line `outcome=unreadable`\n{all}");
    assert_eq!(rc, 1, "in-seat way: nothing was started after a failed read: exit 1\n{all}");
}

/// Review 2, codex M0, the fresh way: the same failed read under the lock, no window, exit 1, `outcome=unreadable`. 1a7a6f58: a window is
/// asked for.
#[test]
fn a4578_s2_r2_fresh_a_failed_read_under_the_lock_asks_for_no_window() {
    let l = Lane::new("s2r1f", json!([{"role": "overseer", "agent": "claude", "cwd": "@HOME@", "session_id": "o"}]), "@HOME@", false);
    *l.later.lock().unwrap() = Some(failed_read());
    let (rc, out, err) = run_out(&l.s, &l.sock, &l.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert_eq!(l.asked("overseer"), Vec::<String>::new(), "fresh way: a window was asked for after a failed read under the lock\n{all}");
    assert_eq!(said(&out, "overseer", "unreadable"), 1, "fresh way: no line `outcome=unreadable`\n{all}");
    assert_eq!(rc, 1, "fresh way: nothing was started after a failed read: exit 1\n{all}");
}

/// Review 2, codex M0, the in-seat way. Under the lock the seat (surface 7) is no longer the role's empty seat (another role holds it now):
/// nothing is typed, no window, exit 1 (a later restore reads again), `outcome=absent`. 1a7a6f58: the role's launch line goes into the
/// other role's pane.
#[test]
fn a4578_s2_r2_in_seat_a_seat_that_is_no_longer_the_roles_is_not_typed_into() {
    let seat = EmptySeat::new("s2r1a", 0);
    *seat.later.lock().unwrap() = Some(read_with(json!([{"role": "worker-x", "surface_id": 7, "seat": "agent"}]), json!([])));
    let (rc, out, err) = run_out(&seat.s, &seat.sock, &seat.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert_eq!(seat.launches(), 0, "in-seat way: the launch line went into a seat that is no longer the role's\n{all}");
    assert_eq!(seat.windows(), 0, "in-seat way: a window was asked for\n{all}");
    assert_eq!(said(&out, SEAT_ROLE, "absent"), 1, "in-seat way: no line `outcome=absent`\n{all}");
    assert_eq!(rc, 1, "in-seat way: the role was not started: exit 1\n{all}");
}

/// Review 2, head D2, the in-seat way. The role was closed on purpose (a tombstone) while the restore waited for the lock: it is not started,
/// exit 0 (nothing failed), `outcome=closed`. 1a7a6f58: the re-check under the lock does not read tombstones; the launch line is typed.
#[test]
fn a4578_s2_r2_in_seat_a_role_closed_during_the_wait_is_not_started() {
    let seat = EmptySeat::new("s2r1c", 0);
    *seat.later.lock().unwrap() = Some(read_with(json!([{"role": SEAT_ROLE, "surface_id": 7, "seat": "empty"}]), json!([SEAT_ROLE])));
    let (rc, out, err) = run_out(&seat.s, &seat.sock, &seat.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert_eq!(seat.launches(), 0, "in-seat way: a role closed on purpose during the wait got the launch line\n{all}");
    assert_eq!(seat.windows(), 0, "in-seat way: a window was asked for a role closed on purpose\n{all}");
    assert_eq!(said(&out, SEAT_ROLE, "closed"), 1, "in-seat way: no line `outcome=closed`\n{all}");
    assert_eq!(rc, 0, "in-seat way: a role closed on purpose is no failure: exit 0\n{all}");
}

/// Review 2, head D2, the fresh way: a tombstone written while the restore waited for the lock: no window, exit 0, `outcome=closed`.
/// 1a7a6f58: a window is asked for.
#[test]
fn a4578_s2_r2_fresh_a_role_closed_during_the_wait_is_not_started() {
    let l = Lane::new("s2r1g", json!([{"role": "overseer", "agent": "claude", "cwd": "@HOME@", "session_id": "o"}]), "@HOME@", false);
    *l.later.lock().unwrap() = Some(read_with(json!([]), json!(["overseer"])));
    let (rc, out, err) = run_out(&l.s, &l.sock, &l.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert_eq!(l.asked("overseer"), Vec::<String>::new(), "fresh way: a window was asked for a role closed on purpose during the wait\n{all}");
    assert_eq!(said(&out, "overseer", "closed"), 1, "fresh way: no line `outcome=closed`\n{all}");
    assert_eq!(rc, 0, "fresh way: a role closed on purpose is no failure: exit 0\n{all}");
}

/// Review 2, codex M1. Two restores at once, the fresh way; the one that loses the race learns under the lock that the role is taken. That
/// is no restart: it marks no surface (reinject.mark), no summary counts a restart (the winner's window is refused by this daemon), and it
/// says `outcome=taken`. 1a7a6f58: it returns 0 from run_launch_agent_opts, counts a restart and marks the winner's surface with its own
/// saved pack version.
#[test]
fn a4578_s2_r2_a_start_taken_meanwhile_is_not_a_restart() {
    let saved = json!([{"role": "overseer", "agent": "claude", "cwd": "@HOME@", "session_id": "o", "pack_reinject": {"pack_version": "s2r2-v", "directive_hash": "s2r2-h"}}]);
    let l = Lane::new("s2r2t", saved, "@HOME@", true);
    let outs: Vec<(i32, String, String)> = std::thread::scope(|t| {
        let a = t.spawn(|| run_out(&l.s, &l.sock, &l.pack, &["cys", "restore"]));
        l.wait_first_create(); // the second reads the live roles before the first has any (the first create waits for that read)
        let b = t.spawn(|| run_out(&l.s, &l.sock, &l.pack, &["cys", "restore"]));
        vec![a.join().unwrap(), b.join().unwrap()]
    });
    let all = outs.iter().map(|(rc, o, e)| format!("exit {rc}\n{o}\n{e}")).collect::<Vec<_>>().join("\n---\n");
    assert_eq!(l.asked("overseer").len(), 1, "CONTROL: the role was not asked for exactly once\n{all}");
    let marks = l.calls.lock().unwrap().iter().filter(|m| *m == "reinject.mark").count();
    assert_eq!(marks, 0, "the restore that lost the race marked a surface it did not start\n{all}");
    let credited = outs.iter().filter(|(_, o, _)| o.contains("restore 완료: 재기동 1 ")).count();
    assert_eq!(credited, 0, "a restore counted a restart it did not make\n{all}");
    let taken: usize = outs.iter().map(|(_, o, _)| said(o, "overseer", "taken")).sum();
    assert_eq!(taken, 1, "no line `outcome=taken` from the restore that lost the race\n{all}");
}

/// K1-2 (CEO A5955: the first start was in truth ALIVE). The in-seat start is judged failed on a text its shell printed, but its Claude
/// lives; the daemon looks at a seat once per tick, so its first answer after the start still says "empty". No second window is asked for
/// and no second launch line is typed; the restore says `outcome=taken`. 494dfa125: the old look is believed and a second window is asked
/// for, with the same conversation.
#[test]
fn a5816_k1_a_start_judged_failed_that_is_alive_gets_no_second_claude() {
    let seat = EmptySeat::new("k1alive", 0);
    *seat.old_look.lock().unwrap() = Some(0);
    let (rc, out, err) = run_out(&seat.s, &seat.sock, &seat.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert_eq!(seat.launches(), 1, "CONTROL: the in-seat start typed its launch line once\n{all}");
    assert!(out.contains("좌석 내 재연결 실패"), "CONTROL: the in-seat start was not judged failed\n{all}");
    assert_eq!(seat.windows(), 0, "a second window was asked for over a living Claude\n{all}");
    assert_eq!(said(&out, SEAT_ROLE, "taken"), 1, "no line `outcome=taken`\n{all}");
    assert_eq!(rc, 0, "the seat is there: nothing failed\n{all}");
}

/// A5816 24-hour split (CEO A5955): two saved seats, one without a window for 48 hours of Javis running. An automatic restore starts the
/// other one only and prints the one line that brings the old one back, with the word phoenix reads; the same command typed by a person
/// brings both back; `cys status` names the waiting seat, and counts the seats that started empty over an older conversation.
/// 87da6644a: every start brings back everything, and no list says so.
#[test]
fn a5816_split_an_automatic_restore_leaves_a_seat_gone_for_a_day_and_says_how_it_comes_back() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let seat = |role: &str, sid: &str| json!({"role": role, "agent": "claude", "cwd": "@HOME@/work", "session_id": sid});
    let (mut gone, mut short, mut empty) = (seat("worker-1", "w1"), seat("worker-2", "w2"), seat("worker-3", "w3"));
    gone["waiting_since"] = json!(now - 48.0 * 3600.0);
    short["waiting_since"] = json!(now - 2.0 * 3600.0);
    empty["older"] = seat("worker-3", "w3-old");
    empty["older"]["claude_config_dir"] = json!("@HOME@/login");
    let saved = json!([gone, short, empty]);
    let back = "cys launch-agent --role worker-1 --agent claude";
    for (tag, env, want) in [("auto", vec![("CYS_RESTORE_AUTO", "1")], 0), ("typed", vec![], 1)] {
        let l = Lane::new(&format!("split{tag}"), saved.clone(), "@HOME@", false);
        let (rc, out, err) = run_out_env(&l.s, &l.sock, &l.pack, &["cys", "restore"], &env);
        let all = format!("{tag}: exit {rc}\n{out}\n---\n{err}");
        assert_eq!(l.asked("worker-2").len(), 1, "CONTROL: a seat gone for two hours comes back\n{all}");
        assert_eq!(l.asked("worker-1").len(), want, "the seat gone for two days\n{all}");
        assert_eq!(said(&out, "worker-1", "waiting"), 1 - want, "the word phoenix reads\n{all}");
        assert_eq!(out.lines().filter(|t| t.contains(back)).count(), 1 - want, "the one line that brings it back\n{all}");
    }
    // the status list: the waiting seat, and one standing seat that started empty (its older conversation is there)
    let s = A5Scratch::new("splitlist");
    let (home, pack) = (s.home.display().to_string(), s.home.join(".cys/pack-dept-d1"));
    let project = s.home.join("login/projects").join(cys::claude_project_component(&format!("{home}/work")));
    for d in [&pack, &project] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(project.join("w3-old.jsonl"), "{}\n").unwrap();
    let rows: Value = serde_json::from_str(&saved.to_string().replace("@HOME@", &home)).unwrap();
    let daemon = crate::b360_tests::R2cDaemon::start(move |method, _| {
        let live = json!([{"role": "worker-3", "surface_id": 5, "seat": "agent"}]);
        let r = if method == "system.topology" { json!({"live": live, "saved": rows, "tombstones": []}) } else { json!({}) };
        json!({"ok": true, "result": r})
    });
    let (_, out, err) = run_out(&s, &daemon.sock, &pack, &["cys", "status"]);
    assert_eq!(out.lines().filter(|t| t.contains(back)).count(), 1, "`cys status` does not list the waiting seat\n{out}\n---\n{err}");
    assert_eq!(out.lines().filter(|t| t.contains("started empty") && t.contains("1 seat")).count(), 1, "`cys status` does not count the empty seat\n{out}\n---\n{err}");
    assert_eq!(out.lines().filter(|t| t.contains("w3-old") && t.contains("cys close-surface surface:5 --reap --socket ")).count(), 1, "no line brings the older conversation back\n{out}\n---\n{err}");
}

/// W4 (CEO A5955, WAYS-BACK row 11): the printed command of a held seat starts it with the profile words it ran with. The record still names
/// the OLD conversation; the recorded start names the one the command asks for. 3a5a0e616: the command passes no words.
/// The second case: the recorded start is another conversation's - its words are not used, and one line says so.
#[test]
fn a5816_w4_the_held_seats_command_types_the_words_of_that_start() {
    for (tag, started, own) in [("own", "S-NEW", true), ("other", "S-OLD", false)] {
        let s = A5Scratch::new(&format!("w4{tag}"));
        let pack = s.home.join(".cys/pack-dept-d1");
        for d in ["round", "directives"] {
            std::fs::create_dir_all(pack.join(d)).unwrap();
        }
        std::fs::write(pack.join("directives/REVIEWER_DIRECTIVE.md"), "W4-DIRECTIVE\n").unwrap();
        std::fs::write(pack.join("agents.json"), json!({"claude": {"cmd": "claude", "env": {}}}).to_string()).unwrap();
        let (set, home) = (s.home.join("own set.json"), s.home.display().to_string());
        std::fs::write(&set, "{}").unwrap();
        let saved = json!([{"role": SEAT_ROLE, "agent": "claude", "cwd": home, "session_id": "S-OLD", "claude_config_dir": home,
            "launch_witness": {"folder": home, "session_id": started, "cwd": home, "args": ["--settings", set], "at": 1.0}}]);
        let typed: Arc<Mutex<Vec<String>>> = Default::default();
        let (t, mut made) = (typed.clone(), false);
        let daemon = crate::b360_tests::R2cDaemon::start(move |method, p| {
            let result = match method {
                // as the real daemon: the row goes when the create has ended the hold
                "system.topology" => json!({"live": [], "saved": if made { json!([]) } else { saved.clone() }, "tombstones": []}),
                "surface.create" => {
                    made = true;
                    json!({"surface_id": 7, "surface_ref": "surface:7"})
                }
                "surface.send_text" => {
                    t.lock().unwrap().push(p["text"].as_str().unwrap_or("").to_string());
                    json!({})
                }
                // the line is all this test needs: the start ends at the first look
                "surface.read_text" if !t.lock().unwrap().is_empty() => json!({"text": "zsh: command not found: claude", "next_cursor": 1, "line_count": 1}),
                _ => json!({}),
            };
            json!({"ok": true, "result": result})
        });
        let (rc, out, err) = run_out(&s, &daemon.sock, &pack, &["cys", "launch-agent", "--role", SEAT_ROLE, "--agent", "claude", "--resolve-hold",
            "--config-dir", &home, "--cwd", &home, "--session", "S-NEW"]);
        let (line, all) = (typed.lock().unwrap().first().cloned().unwrap_or_default(), format!("exit {rc}\n{out}\n---\n{err}"));
        assert!(line.contains("claude"), "CONTROL: no launch line was typed\n{all}");
        assert_eq!(line.contains("--settings") && line.contains("own set.json"), own, "{tag}: {line:?}\n{all}");
        assert_eq!(err.contains("no recorded start on S-NEW"), !own, "{tag}: the line that says the options are not known\n{all}");
    }
}

/// K2 (CEO A5955, 12-17): a resumed conversation is reprinted; the reprint pushes Claude's banner out of the text the start reads and
/// holds an old "command not found". Once the banner was seen, the words belong to the agent: the start is not judged failed.
/// 3a5a0e616: the second look has no banner, the old words count as a fresh failure and a living Claude's start is called failed.
#[test]
fn a5816_k2_old_words_after_the_banner_scrolled_away_are_no_failed_start() {
    let seat = EmptySeat::new("k2", 0);
    seat.play.lock().unwrap().extend(["│ Welcome to Claude │\n│ Code v2.1.300 │\n", "$ foo\nzsh: command not found: foo\n"]); // a narrow pane: the banner stands folded in a box
    let (rc, out, err) = run_out(&seat.s, &seat.sock, &seat.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert!(*seat.played.lock().unwrap() && seat.play.lock().unwrap().is_empty(), "CONTROL: the start did not read both texts\n{all}");
    assert!(!all.contains("command error in new output"), "old words after the banner were taken for a failed start\n{all}");
    assert!(all.contains("k2: the play is over"), "CONTROL: the start did not look a third time\n{all}");
}

/// K2, the other side (guard): no banner yet = the words are the shell's own; the start is judged failed at the first look, as before.
#[test]
fn a5816_k2_a_command_that_is_not_found_is_still_a_failed_start() {
    let seat = EmptySeat::new("k2g", 0);
    seat.play.lock().unwrap().extend(["zsh: command not found: claude\n", "Claude Code v2.1.0\n"]);
    let (rc, out, err) = run_out(&seat.s, &seat.sock, &seat.pack, &["cys", "restore"]);
    let all = format!("exit {rc}\n{out}\n---\n{err}");
    assert!(all.contains("command error in new output"), "a program that is not there was not called a failed start\n{all}");
    assert_eq!(seat.play.lock().unwrap().len(), 1, "judged at the first look\n{all}");
}
