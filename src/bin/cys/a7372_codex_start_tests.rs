//! 0.15.6 S13: the second half of a start of Codex (its rules are typed) against a stand-in daemon. Played are the screen, the seat's row and
//! Codex's record; the start itself is the real one.
use super::*;
use super::tests::ENV_LOCK;
use cys::first_run_gates::fixtures as f;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RULES: &str = "# ABSOLUTE DIRECTIVE of a test\n- one rule\n- another rule\n";

/// What was asked of the stand-in, in order: the method and what came with it, or the screen it showed.
type Asked = Vec<(String, Value)>;

/// Types [`RULES`] into a Codex that shows `screens` one after the other (the last one stays). `row` says what the daemon knows of the seat
/// besides: its first word is how often it was asked since the Return behind the rules, None before that, its second a place for the record.
/// `spare` = seconds not used up.
fn start(tag: &str, screens: &[&str], spare: u64, row: impl Fn(Option<u64>, &Path) -> Value + Send + 'static) -> (Result<BootVerdict, String>, Asked) {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // a socket's path must be short
    let root = Path::new("/tmp").canonicalize().unwrap().join(format!("cys-a7372-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (socket, record) = (root.join("s"), root.join("rollout-2026-12-23T00-00-00-test.jsonl"));
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let asked: Arc<Mutex<Asked>> = Arc::default();
    let (notes, mut screens) = (asked.clone(), screens.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let server = std::thread::spawn(move || {
        let mut looks: Option<u64> = None;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            if BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).is_err() || line.trim().is_empty() {
                continue;
            }
            let ask: Value = serde_json::from_str(&line).unwrap();
            let method = ask["method"].as_str().unwrap_or_default().to_string();
            let (mut note, mut result) = (ask["params"].clone(), json!({}));
            match method.as_str() {
                "stop" => return,
                "surface.list" => {
                    looks = looks.map(|n| n + 1);
                    let mut seat = json!({"surface_id": 7, "surface_ref": "surface:7", "role": "reviewer-codex", "agent": "codex", "exited": false,
                                          "agent_alive": true, "line_count": 2, "awakened_at": null, "started_transcript": null});
                    for (k, v) in row(looks, &record).as_object().unwrap() {
                        seat[k] = v.clone();
                    }
                    result = json!({"surfaces": [seat]});
                }
                "surface.read_text" => {
                    let shown = if screens.len() > 1 { screens.remove(0) } else { screens[0].clone() };
                    note = json!(shown);
                    result = json!({"text": shown, "quiet_secs": 5.0, "line_count": 2});
                }
                "surface.send_key" => looks = Some(0),
                _ => {}
            }
            notes.lock().unwrap().push((method, note));
            let _ = writeln!(stream, "{}", json!({"id": ask["id"], "ok": true, "result": result}));
        }
    });
    let verdict = {
        let _pack = cys::pack::EnvGuard::set(cys::pack::ENV_PACK_DIR, root.join("pack"));
        let _local = cys::pack::EnvGuard::set("CYS_LOCAL_DIR", root.join("local"));
        let _socket = cys::pack::EnvGuard::set(cys::ENV_SOCKET, &socket);
        let _no_start = cys::pack::EnvGuard::set("CYS_NO_AUTOSTART", "1");
        inject_directive_after_ready(7, "codex", RULES, &cys::first_run_gates::builtin(), false, 0, None, false, Duration::from_secs(spare))
    };
    writeln!(std::os::unix::net::UnixStream::connect(&socket).unwrap(), "{}", json!({"id": 0, "method": "stop"})).unwrap();
    server.join().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    let asked = std::mem::take(&mut *asked.lock().unwrap());
    (verdict, asked)
}

fn at(asked: &Asked, method: &str) -> Option<usize> {
    asked.iter().position(|(m, _)| m == method)
}

/// Its first screen looks ready, but what is typed then can be lost.
#[test]
fn a7372_codex_is_typed_at_when_it_has_set_itself_up() {
    let (_, asked) = start("setup", &[f::CODEX_SETS_UP, f::CODEX_SETS_UP, f::CODEX_SETS_UP, f::CODEX_SET_UP], 0, |_, _| json!({"awakened_at": 1.0}));
    let typed = at(&asked, "surface.send_text").expect("nothing was typed");
    let seen: Vec<&Value> = asked[..typed].iter().filter(|(m, _)| m == "surface.read_text").map(|(_, s)| s).collect();
    assert_eq!(seen.last().copied(), Some(&json!(f::CODEX_SET_UP)), "typed after {} looks at a Codex that still set itself up", seen.len());
}

/// The question comes out of the screen that looks ready: the start waits for the user, nothing is typed and no key is sent.
#[test]
fn a7372_the_question_after_the_setup_holds_the_start() {
    let (verdict, asked) = start("question", &[f::CODEX_SETS_UP, f::CODEX_SETS_UP, f::CODEX_SETS_UP, f::CODEX_UPDATE_QUESTION], 0, |_, _| json!({}));
    assert_eq!((at(&asked, "surface.send_text"), at(&asked, "surface.send_key")), (None, None), "typed into a Codex that was about to ask");
    assert!(matches!(&verdict, Ok(BootVerdict::GatePending { gate, .. }) if gate == "codex-update-question"), "{verdict:?}");
}

/// The daemon's row once Codex has a record in which the user said `text`.
fn record(file: &Path, text: &str) -> Value {
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let said = json!({"timestamp": now, "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}});
    if !file.exists() {
        std::fs::write(file, format!("{}\n{said}\n", json!({"timestamp": now, "type": "session_meta", "payload": {"cwd": "/w"}}))).unwrap();
    }
    json!({"awakened_at": 1.0, "started_transcript": file})
}

/// What the start told the daemon about its rules: whether they arrived, and why it says so.
fn told(asked: &Asked) -> (bool, String) {
    let said = &asked[at(asked, "directive.verify").expect("nothing was told")].1;
    (said["verified"] == true, said["reason"].as_str().unwrap_or_default().to_string())
}

/// Good is a start whose record holds the rules, also when it comes later than the usual looks, and then at once. Counted in looks: there is a tick
/// before each, so on no machine does the usual wait have room for more than `usual` of them.
#[test]
fn a7372_a_start_of_codex_is_good_when_its_record_holds_the_rules() {
    let usual = (BUDGET_ACK_WAIT_SECS * 1000).div_ceil(BUDGET_TICK_MS);
    let (verdict, asked) = start("late", &[f::CODEX_SET_UP], 37, move |looks, file| match looks {
        Some(n) if n > usual => record(file, RULES), // the first look that the usual wait has no room for
        _ => json!({}),
    });
    assert!(matches!(verdict, Ok(BootVerdict::Ready)), "{verdict:?}");
    assert_eq!(told(&asked), (true, "the conversation file holds the typed text".to_string()));
    let (sent, end) = (at(&asked, "surface.send_key").unwrap(), at(&asked, "directive.verify").unwrap());
    let looks = asked[sent..end].iter().filter(|(m, _)| m == "surface.list").count() as u64;
    assert_eq!(looks, usual + 1, "the look that showed the record was not the last one");
}

/// A record with another message in it: the rules are lost, and the start says so.
#[test]
fn a7372_a_record_without_the_rules_is_not_good() {
    let (verdict, asked) = start("lost", &[f::CODEX_SET_UP], 0, |typed, file| if typed.is_some() { record(file, "hello") } else { json!({}) });
    assert!(matches!(&verdict, Err(e) if e.contains(RULES_NOT_DELIVERED)), "{verdict:?}");
    assert!(!told(&asked).0);
}

/// No record at all, and a seat that woke up: a Mac would show the record, so this is not good either. Elsewhere it is not measured, and says that.
#[test]
fn a7372_no_record_is_never_good() {
    let (verdict, asked) = start("none", &[f::CODEX_SET_UP], 0, |typed, _| if typed.is_some() { json!({"awakened_at": 1.0}) } else { json!({}) });
    let (good, why) = told(&asked);
    assert!(!good, "good without a record: {why}");
    if cfg!(target_os = "macos") {
        assert!(matches!(&verdict, Err(e) if is_write_outcome_unknown(e) && !e.contains(RULES_NOT_DELIVERED)), "{verdict:?}");
    } else {
        assert!(matches!(verdict, Ok(BootVerdict::Ready)) && why.starts_with("not measured"), "{verdict:?} {why}");
    }
}
