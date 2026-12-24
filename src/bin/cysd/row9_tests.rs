//! Row 9 (0.15.6, CEO A5851): the approval card's way through the daemon, over the connection a seat really uses - a named pipe made
//! by the product's own function on Windows, a kernel socket elsewhere. The card itself, drawn in the packaged app, is not seen here.
use super::{handle_connection, Stream};
use crate::state::Daemon;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const TITLE: &str = "파일 3개를 지워도 될까요?";
const BODY: &str = "지울 파일:\n  보고서 (초안).docx\n  \"old\" & <tmp>\n되돌릴 수 없습니다.";

fn scratch(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cys-row9-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn open(daemon: &Arc<Daemon>) -> BufReader<Stream> {
    #[cfg(unix)]
    let (client, server, caller) = {
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        (Box::new(client) as Stream, Box::new(server) as Stream, Some(std::process::id()))
    };
    #[cfg(windows)]
    let (client, server, caller) = {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!(r"\\.\pipe\cys-row9-{}-{n}", std::process::id());
        let server = super::create_pipe_instance(&name, true).expect("the product's pipe");
        let client = tokio::net::windows::named_pipe::ClientOptions::new().open(&name).expect("a client of the pipe");
        server.connect().await.unwrap();
        let caller = super::peer_pid(&server);
        assert_eq!(caller, Some(std::process::id()), "the pipe does not name its client");
        (Box::new(client) as Stream, Box::new(server) as Stream, caller)
    };
    tokio::spawn(handle_connection(Arc::clone(daemon), server, caller));
    BufReader::new(client)
}

async fn say(line: &mut BufReader<Stream>, method: &str, params: Value) {
    let mut bytes = serde_json::to_vec(&json!({"id": "1", "method": method, "params": params})).unwrap();
    bytes.push(b'\n');
    line.get_mut().write_all(&bytes).await.unwrap();
    line.get_mut().flush().await.unwrap();
}

async fn hear(line: &mut BufReader<Stream>) -> Value {
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(30), line.read_line(&mut text)).await.expect("no answer within 30 s").unwrap();
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text:?}"))
}

/// One request on a connection of its own, as one `cys` command or one click does.
async fn ask(daemon: &Arc<Daemon>, method: &str, params: Value) -> Value {
    let mut line = open(daemon).await;
    say(&mut line, method, params).await;
    hear(&mut line).await
}

/// The row as the app gets it. A request that waits is sent first and listed a moment later, so this looks until it is there.
async fn row(daemon: &Arc<Daemon>, id: &str) -> Value {
    for _ in 0..200 {
        let list = ask(daemon, "feed.list", json!({})).await;
        let found = list["result"]["items"].as_array().and_then(|a| a.iter().find(|i| i["request_id"] == id)).cloned();
        if let Some(found) = found {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{id} never reached the list");
}

/// Request, the owner's answer, and a second press - once with yes, once with no.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row9_a_waiting_request_gets_the_owners_answer_once_over_the_real_connection() {
    let dir = scratch("once");
    let daemon = Daemon::new(dir.join("cysd.sock"));
    let owner = daemon.operator_token.clone().expect("the owner's token");
    for (id, answer, other) in [("row9-yes", "allow", "deny"), ("row9-no", "deny", "allow")] {
        let mut worker = open(&daemon).await;
        say(&mut worker, "feed.push", json!({"request_id": id, "kind": "approval", "title": TITLE, "body": BODY, "wait": true, "timeout_secs": 600})).await;
        let shown = row(&daemon, id).await;
        assert_eq!((shown["title"].as_str(), shown["body"].as_str()), (Some(TITLE), Some(BODY)), "{id}: the words changed on the way");
        assert_eq!((&shown["status"], &shown["decision"], &shown["waiter"]), (&json!("pending"), &Value::Null, &json!(true)), "{id}");

        let own = ask(&daemon, "feed.reply", json!({"request_id": id, "decision": "allow"})).await;
        assert_eq!(own["error"]["code"], "self_approval_denied", "{id}: the asking process said yes to itself: {own}");
        assert_eq!(row(&daemon, id).await["status"], "pending", "{id}");

        let press = ask(&daemon, "feed.reply", json!({"request_id": id, "decision": answer, "operator_token": owner})).await;
        assert_eq!(press["ok"], true, "{id}: {press}");
        let heard = hear(&mut worker).await;
        assert_eq!((&heard["result"]["status"], &heard["result"]["decision"]), (&json!("resolved"), &json!(answer)), "{id}: {heard}");

        let again = ask(&daemon, "feed.reply", json!({"request_id": id, "decision": other, "operator_token": owner})).await;
        assert_eq!(again["error"]["message"], "item already resolved", "{id}: a second press did something: {again}");
        assert_eq!(row(&daemon, id).await["decision"], answer, "{id}: the second press changed the answer");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A request nobody has answered is still there, word for word, after the daemon starts again; an answered one stays answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn row9_a_request_still_waits_after_the_daemon_starts_again() {
    let dir = scratch("restart");
    let sock = dir.join("cysd.sock");
    let daemon = Daemon::new(sock.clone());
    let pushed = ask(&daemon, "feed.push", json!({"request_id": "row9-later", "kind": "approval", "title": TITLE, "body": BODY})).await;
    assert_eq!(pushed["ok"], true, "{pushed}");
    drop(daemon);

    let daemon = Daemon::new(sock.clone());
    let shown = row(&daemon, "row9-later").await;
    assert_eq!((shown["status"].as_str(), shown["title"].as_str(), shown["body"].as_str()), (Some("pending"), Some(TITLE), Some(BODY)));
    let owner = daemon.operator_token.clone().expect("the owner's token");
    let press = ask(&daemon, "feed.reply", json!({"request_id": "row9-later", "decision": "allow", "operator_token": owner})).await;
    assert_eq!(press["ok"], true, "the owner cannot answer after the start: {press}");
    drop(daemon);

    let daemon = Daemon::new(sock);
    let shown = row(&daemon, "row9-later").await;
    assert_eq!((shown["status"].as_str(), shown["decision"].as_str()), (Some("resolved"), Some("allow")), "the answer was lost");
    let owner = daemon.operator_token.clone().expect("the owner's token");
    let again = ask(&daemon, "feed.reply", json!({"request_id": "row9-later", "decision": "deny", "operator_token": owner})).await;
    assert_eq!(again["error"]["message"], "item already resolved", "{again}");
    let _ = std::fs::remove_dir_all(&dir);
}
