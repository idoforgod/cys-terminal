//! A5838, receipts piece R1: an order typed at a seat without a hook reaches the order list, and a message that does not
//! is said. Real owner keys through the real `dispatch`, real panes, the pack's real intake; only the conversation rows that
//! Claude would write are written by the test. `tick` gets its clock from the test, a seat's quiet is set on `last_output`.
use crate::agent_queue_tests::{d9_received, fx, recorder_file_ready, Fx};
use crate::receipts::Receipts;
use crate::state::{now_epoch, Surface};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ORDER: &str = "릴리스 노트의 첫 문장을 오늘 안에 고쳐라";
const ORDER_2: &str = "부서 이름표를 화면 위쪽으로 옮겨라";

struct Seat {
    s: Arc<Surface>,
    rx: PathBuf,
    login: PathBuf,
    sent: std::cell::Cell<usize>,
}

/// A pane that records what it gets and echoes nothing, marked as an agent seat with its own login folder.
fn seat(f: &Fx, agent: &str, role: &str, login: &str) -> Seat {
    let rx = f.dir.join(format!("rx-{role}.bin"));
    let cmd = format!("stty raw -echo; exec cat > '{}'", rx.display());
    let s = f.daemon.create_surface(None, Some(cmd), None, Some(role.into()), 24, 80).unwrap();
    f.daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
    recorder_file_ready(&rx);
    *s.agent_meta.lock().unwrap() = Some((agent.into(), agent.into()));
    let login = f.dir.join(login);
    std::fs::create_dir_all(&login).unwrap();
    *s.claude_config_dir.lock().unwrap() = Some(login.display().to_string());
    silent(&s, 900);
    Seat { s, rx, login, sent: Default::default() }
}

impl Seat {
    /// The conversation file `<session>` of this seat's login and working folder.
    fn file(&self, session: &str) -> PathBuf {
        let dir = self.login.join("projects").join(crate::usage::claude_project_component(&self.s.cwd));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(format!("{session}.jsonl"))
    }
}

fn silent(s: &Surface, secs: u64) {
    *s.last_output.lock().unwrap() = Instant::now() - Duration::from_secs(secs);
}

/// The intake of this tree as the lane's pack.
fn intake(f: &Fx) {
    std::os::unix::fs::symlink(Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/bin"), f.dir.join("bin")).unwrap();
}

fn send(f: &Fx, t: &Seat, text: &str, params: Value) {
    let mut p = json!({"surface_id": t.s.id, "text": text, "quiet": true});
    p.as_object_mut().unwrap().extend(params.as_object().unwrap().clone());
    let request = cys::Request { id: json!(1), method: "surface.send_text".into(), params: p };
    match crate::handlers::dispatch(&f.daemon, request, None) {
        crate::handlers::Reply::Single(r) => assert_eq!(r["ok"], true, "refused: {r}"),
        _ => panic!("unexpected stream"),
    }
    t.sent.set(t.sent.get() + text.len());
    d9_received(&t.rx, t.sent.get());
}

/// What the app sends for the owner's keys. Returns the time of the Return.
fn types(f: &Fx, t: &Seat, text: &str) -> f64 {
    let app = json!({"human": true, "machine_origin": false, "operator_token": f.daemon.operator_token.as_ref().unwrap()});
    send(f, t, text, app.clone());
    let at = now_epoch();
    send(f, t, "\r", app);
    silent(&t.s, 900);
    at
}

/// The row Claude writes for a message it took; `queued` = typed while it was working.
fn row(file: &Path, at: f64, text: &str, queued: bool) {
    use std::io::Write;
    let stamp = chrono::DateTime::from_timestamp_millis((at * 1000.0) as i64).unwrap();
    let stamp = stamp.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let id = format!("{:x}", (at * 1000.0) as u64);
    let session = file.file_stem().unwrap().to_str().unwrap();
    let line = if queued {
        json!({"type": "attachment", "timestamp": stamp, "uuid": id, "sessionId": session,
               "attachment": {"type": "queued_command", "prompt": text}})
    } else {
        json!({"type": "user", "timestamp": stamp, "uuid": id, "promptId": id, "sessionId": session, "isSidechain": false,
               "message": {"role": "user", "content": text}})
    };
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
    writeln!(f, "{line}").unwrap();
}

/// A conversation that began before: one machine-made row, an hour old.
fn old_conversation(file: &Path) {
    row(file, now_epoch() - 3600.0, "<command-name>/status</command-name>", false);
}

fn rows_of_receipts() -> Vec<Value> {
    let dir = crate::delivery::pack_state_dir();
    let mut all = Vec::new();
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.starts_with("receipts-") && name.ends_with(".jsonl") {
            let text = std::fs::read_to_string(f.path()).unwrap();
            all.extend(text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()));
        }
    }
    all
}

fn receipts() -> Vec<Value> {
    rows_of_receipts().into_iter().filter(|r| r["kind"] == "human").collect()
}

fn outcomes() -> Vec<String> {
    rows_of_receipts().iter().filter_map(|r| r["outcome"].as_str().map(String::from)).collect()
}

fn lines() -> Vec<String> {
    rows_of_receipts().iter().filter_map(|r| r["line"].as_str().map(String::from)).collect()
}

/// The order list: (role, text) of every order the intake wrote.
fn orders(f: &Fx) -> Vec<(String, String)> {
    let Ok(dir) = std::fs::read_dir(f.dir.join("round/_open_orders/orders")) else { return Vec::new() };
    let mut all: Vec<(String, String)> = dir
        .flatten()
        .map(|o| serde_json::from_str::<Value>(&std::fs::read_to_string(o.path()).unwrap()).unwrap())
        .map(|o| (o["role"].as_str().unwrap().into(), o["text"].as_str().unwrap().into()))
        .collect();
    all.sort();
    all
}

fn order(role: &str, text: &str) -> (String, String) {
    (role.into(), text.into())
}

#[test]
fn rc1_a_typed_return_gives_one_receipt_and_nothing_else_does() {
    let f = fx("rc1");
    let mut r = Receipts::open(&f.daemon);
    // A Claude seat and one whose Return is not kept as text - the path every seat takes on Windows.
    for (agent, role) in [("claude", "worker"), ("gemini", "reviewer-gemini")] {
        let t = seat(&f, agent, role, role);
        let app = json!({"human": true, "machine_origin": false, "operator_token": f.daemon.operator_token.as_ref().unwrap()});
        let mine = || receipts().into_iter().filter(|x| x["to"]["role"] == role).collect::<Vec<_>>();
        send(&f, &t, "\u{1b}[200~one\rtwo\u{1b}[201~", app.clone());
        r.tick(&f.daemon, now_epoch());
        assert_eq!(mine().len(), 0, "{role}: a Return inside a paste is text");
        send(&f, &t, "\r", app);
        r.tick(&f.daemon, now_epoch());
        assert_eq!(mine().len(), 1, "{role}: a typed Return gives exactly one receipt");
        let got = &mine()[0];
        assert_eq!((got["v"].as_u64(), got["kind"].as_str(), got["lane"].is_string()), (Some(1), Some("human"), true), "{got}");
        assert_eq!((got["to"]["surface"].as_u64(), got["sender"]["proof"].as_str()), (Some(t.s.id), Some("app")), "{got}");
        assert!(!got.to_string().contains("one"), "a receipt never holds the text: {got}");
    }
    let t = seat(&f, "claude", "cso", "cso");
    send(&f, &t, "machine\r", json!({}));
    send(&f, &t, "claims to be a person\r", json!({"human": true}));
    r.tick(&f.daemon, now_epoch());
    assert_eq!(receipts().len(), 2, "a program's Return, also one that only claims to be a person, gives none");
}

#[test]
fn rc2_orders_typed_at_a_seat_without_a_hook_reach_the_list_also_the_first_of_a_lane() {
    let f = fx("rc2");
    intake(&f);
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("11111111-0000-0000-0000-000000000001");
    old_conversation(&file);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    assert!(f.dir.join("round/_open_orders/store.json").is_file(), "the order list exists before the first message of a lane");
    let at = types(&f, &t, ORDER);
    row(&file, at, ORDER, false);
    r.tick(&f.daemon, at + 1.0);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(orders(&f), [order("worker", ORDER)], "the first message of the lane is in the list");
    // /clear: the next message stands in a new file.
    let at = types(&f, &t, ORDER_2);
    row(&t.file("11111111-0000-0000-0000-000000000002"), at, ORDER_2, false);
    r.tick(&f.daemon, at + 1.0);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(orders(&f), [order("worker", ORDER), order("worker", ORDER_2)], "also after the conversation file changed");
    assert_eq!((outcomes(), lines()), (vec!["swept".to_string(); 2], vec![]), "each receipt has one outcome, no line");
}

#[test]
fn rc3_a_message_typed_during_a_running_turn_is_listed_without_any_further_typing() {
    let f = fx("rc3");
    intake(&f);
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("22222222-0000-0000-0000-000000000001");
    old_conversation(&file);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    let at = types(&f, &t, ORDER);
    silent(&t.s, 0); // Claude works
    r.tick(&f.daemon, at + 4.0);
    assert_eq!((receipts().len(), outcomes().len()), (1, 0), "the receipt stays open while the seat works");
    silent(&t.s, 0);
    r.tick(&f.daemon, at + 700.0);
    assert_eq!(outcomes().len(), 0, "also past ten minutes: a long turn is no lost message");
    row(&file, at, ORDER, true); // now the turn took it
    old_conversation(&t.file("22222222-0000-0000-0000-000000000002")); // a newer file without this message
    silent(&t.s, 30);
    r.tick(&f.daemon, at + 720.0);
    assert_eq!((orders(&f), outcomes()), (vec![order("worker", ORDER)], vec!["swept".to_string()]));
}

#[test]
fn rc4_seats_in_the_same_folders_the_right_one_or_none() {
    let f = fx("rc4");
    intake(&f);
    let (a, b) = (seat(&f, "claude", "worker", "shared"), seat(&f, "claude", "worker-2", "shared"));
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    // A types a message, B has been silent since long before: the one file that gained a row is A's.
    let of_a = a.file("33333333-0000-0000-0000-00000000000a");
    let at = types(&f, &a, ORDER);
    row(&of_a, at, ORDER, false);
    r.tick(&f.daemon, at + 1.0);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(orders(&f), [order("worker", ORDER)], "the message belongs to the seat that typed it");
    // A's window closes. B runs /model in the same seconds: A's file stays A's.
    a.s.exited.store(true, std::sync::atomic::Ordering::Relaxed);
    let at = types(&f, &b, "/model");
    r.tick(&f.daemon, at + 1.0);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(outcomes(), ["swept"], "a file proven to be another seat's is never given away");
    // A moment after that /model a machine's message goes into a third such seat. B must not be given that file either.
    let c = seat(&f, "claude", "worker-3", "shared");
    let of_c = c.file("33333333-0000-0000-0000-00000000000c");
    row(&of_c, at + 2.0, ORDER_2, false);
    silent(&c.s, 1);
    r.tick(&f.daemon, at + 15.0);
    assert_eq!(orders(&f).len(), 1, "no guess: {:?}", orders(&f));
    silent(&b.s, 0);
    r.tick(&f.daemon, at + 605.0);
    assert_eq!(outcomes(), ["swept"], "nothing is given up while the seat works");
    silent(&b.s, 700);
    r.tick(&f.daemon, at + 620.0);
    assert_eq!(outcomes(), ["swept", "undecided"]);
    assert_eq!(lines().len(), 1, "{:?}", lines());
    assert!(lines()[0].contains("seat worker-2") && lines()[0].contains("worker-3"), "the line names both seats: {}", lines()[0]);
}

#[test]
fn rc5_what_the_list_cannot_read_gives_one_line_per_seat_and_a_menu_gives_none() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("rc5");
    intake(&f);
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("44444444-0000-0000-0000-000000000001");
    old_conversation(&file);
    let codex = seat(&f, "codex", "reviewer-codex", "codex-login");
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    let at = types(&f, &t, "/model");
    r.tick(&f.daemon, at + 4.0);
    assert_eq!((outcomes(), lines().len()), (vec!["swept".to_string()], 0), "a command or a menu choice is no lost message");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    types(&f, &t, ORDER);
    types(&f, &t, ORDER_2);
    let at = types(&f, &codex, ORDER);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(lines().len(), 0, "ten minutes first");
    r.tick(&f.daemon, at + 610.0);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(outcomes(), ["swept", "unreadable", "unreadable", "unreadable"]);
    let said = lines();
    assert_eq!(said.len(), 2, "one line per seat, not per message: {said:?}");
    assert!(said[0].contains("seat worker:") && said[0].contains(&t.login.display().to_string()), "{said:?}");
    assert!(said[1].contains("seat reviewer-codex:") && said[1].contains("Claude seats only"), "{said:?}");
}

/// The hook's own door, as the seat's hook runs it: the spool and the list are made by the message itself.
fn hook_brings(f: &Fx, t: &Seat, file: &Path, at: f64, text: &str) {
    use cys::SpawnPolicy;
    use std::io::Write;
    let id = format!("{:x}", (at * 1000.0) as u64);
    for step in ["capture", "ingest"] {
        let mut c = cys::python_command("python3");
        c.spawn_policy(cys::ChildLifetime::Attached);
        c.arg(f.dir.join("bin/javis_open_orders.py")).arg(step);
        c.env("CYS_PACK_DIR", &f.dir).env("CYS_STATE_DIR", crate::delivery::pack_state_dir());
        c.env("CYS_SURFACE_ID", t.s.id.to_string()).env("CYS_ROLE", "worker").env_remove("CYS_SOCKET");
        let mut p = c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let payload = json!({"session_id": file.file_stem().unwrap().to_str(), "transcript_path": file, "prompt": text, "prompt_id": id});
        p.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
        let out = p.wait_with_output().unwrap();
        assert!(out.status.success(), "{step}: {out:?}");
    }
}

#[test]
fn rc6_a_seat_with_the_hook_gets_no_line_and_no_second_order() {
    let f = fx("rc6");
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("55555555-0000-0000-0000-000000000001");
    old_conversation(&file);
    *t.s.registered_transcript.lock().unwrap() = Some(file.display().to_string());
    let mut r = Receipts::open(&f.daemon);
    let at = types(&f, &t, ORDER);
    intake(&f);
    row(&file, at, ORDER, false);
    hook_brings(&f, &t, &file, at, ORDER); // the list is born with this message, so it is younger than the Return
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(outcomes(), ["swept"], "the hook brought it: {:?}", lines());
    assert_eq!((orders(&f), lines().len()), (vec![order("worker", ORDER)], 0));
}

#[test]
fn rc7_three_failed_ingests_give_one_line_with_the_reason() {
    let f = fx("rc7");
    std::fs::create_dir_all(f.dir.join("bin")).unwrap();
    std::fs::write(f.dir.join("bin/javis_open_orders.py"), "import sys\nprint('planted')\nsys.exit(3)\n").unwrap();
    let t = seat(&f, "claude", "worker", "login");
    old_conversation(&t.file("66666666-0000-0000-0000-000000000001"));
    let mut r = Receipts::open(&f.daemon);
    let at = types(&f, &t, ORDER);
    for s in 4..7 {
        assert_eq!(outcomes().len(), 0, "not before the third try");
        r.tick(&f.daemon, at + f64::from(s));
    }
    assert_eq!(outcomes(), ["ingest-failed"], "at once, not after ten minutes");
    assert_eq!(lines().len(), 1);
    assert!(lines()[0].contains("exit status: 3"), "the reason is named: {}", lines()[0]);
}

#[test]
fn rc8_a_message_older_than_the_list_is_named_never_called_swept() {
    let f = fx("rc8");
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("77777777-0000-0000-0000-000000000001");
    old_conversation(&file);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch()); // no intake yet: the first run of the lane fails
    let at = types(&f, &t, ORDER);
    row(&file, at, ORDER, false);
    intake(&f);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!((outcomes(), orders(&f)), (vec!["before-store".to_string()], vec![]), "named, not called swept");
    assert!(lines()[0].contains("seat worker:") && lines()[0].contains("type it again"), "{:?}", lines());
    let at = types(&f, &t, ORDER_2);
    row(&file, at, ORDER_2, false);
    r.tick(&f.daemon, at + 1.0);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(orders(&f), [order("worker", ORDER_2)], "from then on the list takes them");
}

#[test]
fn rc9_an_open_receipt_is_settled_after_a_restart_of_the_daemon() {
    let f = fx("rc9");
    intake(&f);
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("88888888-0000-0000-0000-000000000001");
    old_conversation(&file);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    let at = types(&f, &t, ORDER);
    r.tick(&f.daemon, at + 1.0);
    assert_eq!((receipts().len(), outcomes().len()), (1, 0), "written down, not settled yet");
    drop(r);
    f.daemon.surfaces.lock().unwrap().clear(); // the windows of before are gone, the numbers begin again
    let other = seat(&f, "claude", "cso", "elsewhere");
    let path = std::fs::read_dir(crate::delivery::pack_state_dir()).unwrap().flatten().map(|e| e.path());
    let path = path.into_iter().find(|p| p.extension().is_some_and(|x| x == "jsonl")).unwrap();
    let was = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, was.replace(&format!("\"surface\":{}", t.s.id), &format!("\"surface\":{}", other.s.id))).unwrap();
    row(&file, at, ORDER, false);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, at + 5.0);
    assert_eq!((orders(&f), outcomes()), (vec![order("worker", ORDER)], vec!["swept".to_string()]));
    Receipts::open(&f.daemon).tick(&f.daemon, at + 900.0);
    assert_eq!((receipts().len(), outcomes().len()), (1, 1), "one receipt, one outcome, for good");
}

// ---- Piece R2: machine messages, who sent them, the stated order, and the seat that reaches no list ----

const STATED: &str = "O-20261212T110727Z-238206c4ec";

/// A program's request; `pid` = the process the kernel names at the other end of the connection.
fn call(f: &Fx, method: &str, params: Value, pid: Option<u32>) -> Value {
    let request = cys::Request { id: json!(1), method: method.into(), params };
    match crate::handlers::dispatch(&f.daemon, request, pid) {
        crate::handlers::Reply::Single(r) => r,
        _ => panic!("unexpected stream"),
    }
}

/// `surface.send_text` with more parameters.
fn says(f: &Fx, t: &Seat, text: &str, more: Value, pid: Option<u32>) -> Value {
    let mut p = json!({"surface_id": t.s.id, "text": text, "quiet": true});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    call(f, "surface.send_text", p, pid)
}

fn presses_return(f: &Fx, t: &Seat, pid: Option<u32>) -> Value {
    call(f, "surface.send_key", json!({"surface_id": t.s.id, "key": "Return", "quiet": true}), pid)
}

/// The machine receipts after a tick of the receipts thread.
fn machine(f: &Fx, r: &mut Receipts) -> Vec<Value> {
    r.tick(&f.daemon, now_epoch());
    machine_rows(f)
}

/// The state folder of a thread that has no test folder of its own. A machine message's receipt is written by the thread that wrote
/// the message into the window (DirectSettle on the window's writer thread, or the queue's), and only tests pin a folder per thread
/// (`isolate_state_dir_for_thread`, cfg(test)): in production every thread has the one state folder (R2 round 2, head 712).
fn writers_folder() -> PathBuf {
    std::thread::spawn(crate::delivery::pack_state_dir).join().unwrap()
}

/// The machine rows of THIS daemon's lane only (the lane is the test's own socket: unique per test), from this test's thread folder
/// and from where the writer's thread writes, and only rows written since this test's folder was made.
fn machine_rows(f: &Fx) -> Vec<Value> {
    let since = std::fs::metadata(&f.dir)
        .and_then(|m| m.created())
        .map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() - 1.0)
        .unwrap();
    let mut dirs = vec![crate::delivery::pack_state_dir(), writers_folder()];
    dirs.dedup();
    dirs.iter()
        .flat_map(|d| std::fs::read_to_string(d.join(format!("receipts-{}.jsonl", lane(f)))).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>())
        .map(|l| serde_json::from_str::<Value>(&l).unwrap())
        .filter(|r| r["kind"] == "machine" && r["at"].as_f64().is_some_and(|at| at >= since))
        .collect()
}

/// Head 712 (R2 round 2): a machine row counts only from this daemon's own lane file and from this test's time; another lane's row,
/// or an older row in the same file, never makes a test pass.
#[test]
fn rs0_a_receipt_of_another_lane_or_an_older_one_never_counts() {
    let f = fx("rs0");
    let mut r = Receipts::open(&f.daemon);
    let put = |file: PathBuf, at: f64| {
        use std::io::Write;
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut o = std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
        writeln!(o, "{}", json!({"v": 1, "id": "R-rs0", "kind": "machine", "at": at})).unwrap();
    };
    let (writers, own) = (writers_folder(), format!("receipts-{}.jsonl", lane(&f)));
    put(writers.join(format!("receipts-{}-another.jsonl", lane(&f))), now_epoch());
    put(crate::delivery::pack_state_dir().join("receipts-another-lane.jsonl"), now_epoch());
    put(writers.join(&own), now_epoch() - 3600.0);
    assert_eq!(machine(&f, &mut r), Vec::<Value>::new(), "another lane's rows and an older row of this lane do not count");
    put(writers.join(&own), now_epoch());
    assert_eq!(machine(&f, &mut r).len(), 1, "the control: a row of this lane, written during this test, counts");
}

fn lane(f: &Fx) -> String {
    cys::lane::lane_key(&f.daemon.socket_path)
}

fn unproven() -> Value {
    json!({"lane": null, "surface": null, "role": null, "proof": "none"})
}

#[test]
fn rs1_a_message_of_a_seat_of_this_lane_names_that_seat_and_never_holds_the_text() {
    let f = fx("rs1");
    let (head, t) = (seat(&f, "claude", "master", "a"), seat(&f, "claude", "worker", "b"));
    let mut r = Receipts::open(&f.daemon);
    let text = "do the next step";
    assert_eq!(says(&f, &t, &format!("{text}\r"), json!({"origin_order": STATED}), Some(head.s.pid))["ok"], true);
    d9_received(&t.rx, text.len() + 1);
    let all = machine(&f, &mut r);
    assert_eq!(all.len(), 1, "one message, one receipt: {all:?}");
    let got = &all[0];
    assert_eq!(got["sender"], json!({"lane": lane(&f), "surface": head.s.id, "role": "master", "proof": "pane"}), "{got}");
    assert_eq!((&got["to"]["surface"], &got["to"]["role"], &got["lane"]), (&json!(t.s.id), &json!("worker"), &json!(lane(&f))), "{got}");
    assert_eq!((&got["bytes"], &got["sha256"]), (&json!(text.len()), &json!(crate::delivery::digest_text(text))), "{got}");
    assert_eq!((&got["origin_order"], got["ref"].is_string(), got["at"].is_f64()), (&json!(STATED), true, true), "{got}");
    assert!(!got.to_string().contains(text), "a receipt never holds the text: {got}");
    assert_eq!(machine(&f, &mut r).len(), 1, "written once");
}

#[test]
fn rs2_a_held_text_gets_its_receipt_with_its_return_and_one_never_typed_gets_none() {
    let f = fx("rs2");
    let (head, t) = (seat(&f, "claude", "master", "a"), seat(&f, "claude", "worker", "b"));
    let mut r = Receipts::open(&f.daemon);
    let first = says(&f, &t, "replaced before its Return", json!({"origin_order": STATED}), Some(head.s.pid));
    assert_eq!(first["result"]["held"], "awaiting_submit", "premise: {first}");
    assert_eq!(says(&f, &t, "the one that is typed", json!({"origin_order": "none"}), Some(head.s.pid))["ok"], true);
    assert_eq!(machine(&f, &mut r).len(), 0, "nothing was typed yet");
    let bound = presses_return(&f, &t, Some(head.s.pid));
    assert!(bound["result"]["bound"].is_string(), "premise: the Return binds the held text: {bound}");
    d9_received(&t.rx, "the one that is typed".len());
    let all = machine(&f, &mut r);
    assert_eq!(all.len(), 1, "the replaced text has no receipt: {all:?}");
    assert_eq!(all[0]["sha256"], json!(crate::delivery::digest_text("the one that is typed")), "{}", all[0]);
    assert_eq!((&all[0]["origin_order"], &all[0]["sender"]["role"]), (&json!("none"), &json!("master")), "{}", all[0]);
}

#[test]
fn rs3_a_queued_message_keeps_its_sender_and_its_order_over_a_restart_of_the_daemon() {
    let mut f = fx("rs3");
    let (head, t) = (seat(&f, "claude", "master", "a"), seat(&f, "claude", "worker", "b"));
    f.daemon.roles.lock().unwrap().insert("worker".into(), t.s.id);
    let mut r = Receipts::open(&f.daemon);
    let queued = says(&f, &t, "a hand-down", json!({"queued": true, "origin_order": STATED}), Some(head.s.pid));
    assert_eq!(queued["result"]["queued"], true, "premise: {queued}");
    assert_eq!(machine(&f, &mut r).len(), 0, "queued is not delivered");
    f.daemon.persist_queue_state();
    f.daemon = crate::state::Daemon::new(f.dir.join("cysd.sock"));
    std::fs::remove_file(&t.rx).unwrap();
    let after = seat(&f, "claude", "worker", "b");
    f.daemon.roles.lock().unwrap().insert("worker".into(), after.s.id);
    assert_eq!(f.daemon.rehome_restored_queue(), 1, "premise: the entry came back");
    let handed = crate::governance::deliver_head_locked(&f.daemon, &after.s, true, false, None, None, None, None, None);
    assert!(handed.is_some(), "premise: the entry went to the writer");
    d9_received(&after.rx, "a hand-down".len() + 1);
    let mut r = Receipts::open(&f.daemon);
    let all = machine(&f, &mut r);
    assert_eq!(all.len(), 1, "{all:?}");
    let got = &all[0];
    assert_eq!((&got["origin_order"], &got["ref"]), (&json!(STATED), &queued["result"]["queue_entry_id"]), "{got}");
    assert_eq!((&got["sender"]["role"], &got["sender"]["surface"]), (&json!("master"), &json!(head.s.id)), "{got}");
    assert_eq!((&got["to"]["surface"], &got["sha256"]), (&json!(after.s.id), &json!(crate::delivery::digest_text("a hand-down"))), "{got}");
}

#[test]
fn rs4_a_wrong_order_is_refused_with_nothing_typed_and_none_or_nothing_is_delivered() {
    let f = fx("rs4");
    let t = seat(&f, "claude", "worker", "b");
    let mut r = Receipts::open(&f.daemon);
    let long = format!("O-{}", "a".repeat(65));
    for wrong in [json!("O-"), json!(long), json!("o-1"), json!("O-a b"), json!("NONE"), json!(""), json!(7), json!(["none"]), json!({"id": STATED})] {
        for way in [json!({}), json!({"queued": true})] {
            let mut more = way.clone();
            more["origin_order"] = wrong.clone();
            let said = says(&f, &t, "never typed\r", more, None);
            assert_eq!((&said["ok"], &said["error"]["code"]), (&json!(false), &json!("invalid_params")), "{wrong} {way}: {said}");
            assert!(said["error"]["message"].as_str().unwrap().contains("origin_order"), "the answer names the field: {said}");
        }
    }
    assert_eq!((t.s.pending_queue.lock().unwrap().len(), std::fs::metadata(&t.rx).unwrap().len()), (0, 0), "nothing typed or queued");
    let mut bytes = 0;
    for (stated, want) in [(json!({"origin_order": "none"}), json!("none")), (json!({"origin_order": null}), Value::Null), (json!({}), Value::Null)] {
        assert_eq!(says(&f, &t, "typed\r", stated.clone(), None)["ok"], true, "{stated}");
        bytes += 6;
        d9_received(&t.rx, bytes);
        assert_eq!(machine(&f, &mut r).last().unwrap()["origin_order"], want, "{stated}");
    }
    let app = json!({"human": true, "machine_origin": false, "operator_token": f.daemon.operator_token.as_ref().unwrap(), "origin_order": STATED});
    send(&f, &t, "\r", app);
    assert_eq!(machine(&f, &mut r).len(), 3, "a person's message is no machine message");
    assert_eq!((receipts().len(), &receipts()[0]["origin_order"]), (1, &Value::Null), "a person's message states no order");
}

/// The daemon of another lane as a stranger sees it: a socket held by this test process, in the list of lanes. It answers
/// `surface.list` with `seats`; `None` = it takes the connection and stays silent.
#[cfg(target_os = "macos")]
struct OtherLane(PathBuf);

#[cfg(target_os = "macos")]
impl OtherLane {
    fn new(f: &Fx, seats: Option<Value>) -> Self {
        use std::io::{BufRead, Write};
        let sock = f.dir.join(format!("l{}.sock", seats.is_some()));
        let door = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            for c in door.incoming().flatten() {
                let mut line = String::new();
                match &seats {
                    Some(seats) if std::io::BufReader::new(&c).read_line(&mut line).is_ok_and(|n| n > 0) => {
                        writeln!(&c, "{}", json!({"id": 1, "ok": true, "result": {"surfaces": seats}})).unwrap();
                    }
                    _ => kept.push(c),
                }
            }
        });
        std::fs::write(f.dir.join("depts.json"), json!({"depts": {"dept-7": {"socket": sock}}}).to_string()).unwrap();
        std::env::set_var("CYS_DEPTS_JSON", f.dir.join("depts.json")); // under the lock `fx` holds
        OtherLane(sock)
    }
}

#[cfg(target_os = "macos")]
impl Drop for OtherLane {
    fn drop(&mut self) {
        std::env::remove_var("CYS_DEPTS_JSON");
    }
}

/// A program under this test process: (its shell, the program the shell started), both alive until dropped.
#[cfg(target_os = "macos")]
struct Stranger(std::process::Child, u32);

#[cfg(target_os = "macos")]
impl Stranger {
    fn new() -> Self {
        use std::io::BufRead;
        let mut shell = std::process::Command::new("/bin/sh");
        shell.args(["-c", "sleep 60 & echo $!; wait"]).stdout(std::process::Stdio::piped());
        let mut shell = shell.spawn().unwrap();
        let mut line = String::new();
        std::io::BufReader::new(shell.stdout.take().unwrap()).read_line(&mut line).unwrap();
        Stranger(shell, line.trim().parse().unwrap())
    }
}

#[cfg(target_os = "macos")]
impl Drop for Stranger {
    fn drop(&mut self) {
        unsafe { libc::kill(self.1 as i32, libc::SIGKILL) };
        self.0.wait().unwrap();
    }
}

#[cfg(target_os = "macos")]
#[test]
fn rs5_a_message_from_another_lane_names_the_seat_the_process_belongs_to() {
    let f = fx("rs5");
    let t = seat(&f, "claude", "worker", "b");
    let mut r = Receipts::open(&f.daemon);
    let who = Stranger::new();
    let seats = json!([{"surface_id": 4, "role": "cso", "pid": 1}, {"surface_id": 31, "role": "master", "pid": who.0.id()}]);
    let other = OtherLane::new(&f, Some(seats));
    let said = says(&f, &t, "from above\r", json!({"from": "surface:4", "origin_order": STATED}), Some(who.1));
    assert_eq!(said["ok"], true, "{said}");
    d9_received(&t.rx, 11);
    let all = machine(&f, &mut r);
    assert_eq!(all.len(), 1, "{all:?}");
    let want = json!({"lane": cys::lane::lane_key(&other.0), "surface": 31, "role": "master", "proof": "other-lane"});
    assert_eq!(all[0]["sender"], want, "the process says who it is, not the name it gives: {}", all[0]);
}

#[cfg(target_os = "macos")]
#[test]
fn rs6_an_unproven_sender_is_none_and_the_message_is_delivered_without_waiting() {
    let f = fx("rs6");
    let t = seat(&f, "claude", "worker", "b");
    let mut r = Receipts::open(&f.daemon);
    let (who, mut n) = (Stranger::new(), 0);
    let mut typed = |why: &str| {
        let began = Instant::now();
        let said = says(&f, &t, "x\r", json!({"from": "surface:1"}), Some(who.1));
        let took = began.elapsed(); // the admission alone, not the typing
        assert_eq!(said["ok"], true, "{why}: {said}");
        assert!(took < Duration::from_secs(4), "{why}: the message waited {took:?}"); // wallclock: aging a silent lane is given up after 5 s, the message after 0.3 s; 4 s tells the two apart
        n += 1;
        d9_received(&t.rx, 2 * n);
        let all = machine(&f, &mut r);
        assert_eq!((all.len(), &all[n - 1]["sender"]), (n, &unproven()), "{why}: {all:?}");
    };
    {
        let _lane = OtherLane::new(&f, None);
        typed("the other lane takes the connection and says nothing");
        std::fs::write(f.dir.join("depts.json"), "{nope").unwrap();
        typed("the list of lanes cannot be read");
    }
    let _lane = OtherLane::new(&f, Some(json!([{"surface_id": 1, "role": "master", "pid": 1}])));
    typed("its lane is known, but no seat of it holds this process");
}

#[test]
fn rs7_a_message_that_did_not_arrive_whole_has_no_receipt() {
    let f = fx("rs7");
    let (head, t) = (seat(&f, "claude", "master", "a"), seat(&f, "claude", "worker", "b"));
    let mut r = Receipts::open(&f.daemon);
    assert_eq!(says(&f, &t, "its Return is lost", json!({}), Some(head.s.pid))["result"]["held"], "awaiting_submit");
    crate::direct_agent_tests::bind_with_return_lost(&f.daemon, t.s.id, Some(head.s.pid), None);
    assert_eq!(machine(&f, &mut r).len(), 0, "typed without its Return: the seat never got it as a message");
    let next = seat(&f, "claude", "cso", "c");
    assert_eq!(says(&f, &next, "whole\r", json!({}), Some(head.s.pid))["ok"], true);
    d9_received(&next.rx, 6);
    assert_eq!(machine(&f, &mut r).len(), 1, "the control: a whole message has one");
}

#[test]
fn rs8_the_seat_itself_shows_that_what_is_typed_there_reaches_no_order_list() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("rs8");
    intake(&f);
    let (t, codex) = (seat(&f, "claude", "worker", "login"), seat(&f, "codex", "reviewer-codex", "codex-login"));
    let file = t.file("99999999-0000-0000-0000-000000000001");
    old_conversation(&file);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    let mark = |s: &Seat| {
        let mut two = ["surface.list", "org.status"].map(|m| {
            let all = call(&f, m, json!({}), None);
            let row = all["result"]["surfaces"].as_array().unwrap().iter().find(|x| x["surface_id"] == s.s.id).unwrap().clone();
            row.get("order_list_gap").unwrap_or_else(|| panic!("{m} says nothing about it: {row}")).clone()
        });
        assert_eq!(two[0], two[1], "both lists say the same");
        two[0].take()
    };
    assert_eq!((mark(&t), mark(&codex)), (Value::Null, Value::Null), "nothing typed, nothing to say");
    let at = types(&f, &codex, ORDER);
    r.tick(&f.daemon, at + 1.0);
    assert!(mark(&codex).as_str().is_some_and(|m| m.contains("Claude seats only")), "at once, this can never change: {}", mark(&codex));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let at = types(&f, &t, ORDER);
    r.tick(&f.daemon, at + 4.0);
    assert_eq!(mark(&t), Value::Null, "still being looked for");
    r.tick(&f.daemon, at + 610.0);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(mark(&t).as_str().is_some_and(|m| m.contains("cannot be read")), "{}", mark(&t));
    let at = types(&f, &t, ORDER_2);
    row(&file, at, ORDER_2, false);
    r.tick(&f.daemon, at + 620.0);
    assert_eq!(outcomes().last().map(String::as_str), Some("swept"), "premise");
    assert_eq!(mark(&t), Value::Null, "the next message did arrive: the mark goes");
    assert!(include_str!("../cys.rs").contains("s[\"order_list_gap\"].as_str()"), "`cys status` names the seat too");
}

#[test]
fn rs9_the_file_of_receipts_stays_small_and_an_open_receipt_goes_with_it() {
    use std::io::Write;
    let f = fx("rs9");
    intake(&f);
    let t = seat(&f, "claude", "worker", "login");
    let file = t.file("aaaaaaaa-0000-0000-0000-000000000001");
    old_conversation(&file);
    let mut r = Receipts::open(&f.daemon);
    r.tick(&f.daemon, now_epoch());
    let first = types(&f, &t, ORDER);
    r.tick(&f.daemon, first + 1.0);
    assert_eq!((receipts().len(), outcomes().len()), (1, 0), "premise: one open receipt");
    let all = std::fs::read_dir(crate::delivery::pack_state_dir()).unwrap().flatten().map(|e| e.path());
    let path = all.into_iter().find(|p| p.extension().is_some_and(|x| x == "jsonl") && p.display().to_string().contains("/receipts-")).unwrap();
    let old = json!({"v": 1, "id": "R-1-1-1", "kind": "machine", "ref": "x".repeat(900)}).to_string() + "\n";
    let many = old.repeat(crate::delivery::LEDGER_MAX_BYTES as usize / old.len() + 1);
    std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(many.as_bytes()).unwrap();
    let second = types(&f, &t, ORDER_2);
    r.tick(&f.daemon, second + 1.0);
    assert!(std::fs::metadata(&path).unwrap().len() < 1_000_000, "the file begins anew");
    assert!(std::fs::metadata(path.with_extension("jsonl.1")).unwrap().len() > crate::delivery::LEDGER_MAX_BYTES, "the old one stays beside it");
    row(&file, first, ORDER, false);
    row(&file, second, ORDER_2, false);
    let mut r = Receipts::open(&f.daemon); // the daemon starts again
    r.tick(&f.daemon, second + 5.0);
    assert_eq!(orders(&f), {
        let mut both = vec![order("worker", ORDER), order("worker", ORDER_2)];
        both.sort();
        both
    });
    assert_eq!(outcomes(), ["swept", "swept"], "the receipt that was open before is settled too");
}
