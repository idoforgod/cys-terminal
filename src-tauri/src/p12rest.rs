// P12REST macOS: diagnostic socket observation and palette-bound revert.
// Diagnostic candidates never become RPC targets or registry members.

#[cfg(target_os = "macos")]
mod mac {
    use super::super::{check_approval_socket, default_socket, depts_registry_path, read_approval_registry, read_operator_token_for, ApprovalSocket};
    use cys::process_observation::{observe, Identity};
    use serde_json::{json, Value};
    use std::collections::BTreeSet;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;

    const SCAN_INTERVAL: Duration = Duration::from_secs(5);
    const SCAN_BUDGET: Duration = Duration::from_millis(650);
    const CONNECT_BUDGET: Duration = Duration::from_millis(100);
    const RPC_BUDGET: Duration = Duration::from_secs(3);
    const PREVIEW_TTL: Duration = Duration::from_secs(120);
    const SOL_LOCAL: libc::c_int = 0;
    const LOCAL_PEERPID: libc::c_int = 2;

    #[derive(Default)]
    struct Notice {
        last_start: Option<Instant>,
        labels: BTreeSet<String>,
        unknown: bool,
    }
    static NOTICE: std::sync::LazyLock<Mutex<Notice>> =
        std::sync::LazyLock::new(|| Mutex::new(Notice::default()));
    static SCAN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Probe { Live, Absent, Unknown }

    fn peer(stream: &UnixStream) -> Result<Option<Identity>, ()> {
        let fd = stream.as_raw_fd();
        let mut uid = 0;
        let mut gid = 0;
        // Kernel metadata only. No read or write on this stream.
        if unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } != 0 {
            return Err(());
        }
        if uid != unsafe { libc::geteuid() } {
            return Ok(None);
        }
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of_val(&pid) as libc::socklen_t;
        if unsafe {
            libc::getsockopt(fd, SOL_LOCAL, LOCAL_PEERPID,
                (&mut pid as *mut libc::pid_t).cast(), &mut len)
        } != 0 || pid <= 0 || len as usize != std::mem::size_of_val(&pid) {
            return Err(());
        }
        let found = observe(pid as u32).map_err(|_| ())?;
        Ok(Some(found.identity))
    }

    fn is_daemon(identity: &Identity) -> bool {
        Path::new(std::ffi::OsStr::from_bytes(&identity.executable))
            .file_name().is_some_and(|name| name == "cysd")
    }

    fn local_socket(path: &Path) -> Result<bool, std::io::Error> {
        let Some(parent) = path.parent() else { return Ok(false); };
        let dir = match std::fs::symlink_metadata(parent) {
            Ok(dir) => dir,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        if !dir.is_dir() || dir.uid() != unsafe { libc::geteuid() } {
            return Ok(false);
        }
        match std::fs::symlink_metadata(path) {
            Ok(m) => Ok(m.file_type().is_socket() && m.uid() == unsafe { libc::geteuid() }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn probe_with(path: &Path, identify: impl FnOnce(&UnixStream) -> Result<Option<bool>, ()>) -> Probe {
        match local_socket(path) {
            Ok(false) => return Probe::Absent,
            Err(_) => return Probe::Unknown,
            Ok(true) => {}
        }
        let Ok(Ok(stream)) = tokio::time::timeout(CONNECT_BUDGET, UnixStream::connect(path)).await else {
            // A busy socket and a leftover socket can both refuse a connection.
            return Probe::Unknown;
        };
        match identify(&stream) {
            Ok(Some(true)) => Probe::Live,
            Ok(None) => Probe::Absent,
            _ => Probe::Unknown,
        }
    }

    async fn scan(root: &Path, registered: &BTreeSet<PathBuf>) -> (BTreeSet<String>, bool) {
        let mut labels = BTreeSet::new();
        if !std::fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && m.uid() == unsafe { libc::geteuid() }) {
            return (labels, false);
        }
        let Ok(entries) = std::fs::read_dir(root) else { return (labels, false); };
        let mut complete = true;
        for (index, entry) in entries.enumerate() {
            if index >= 256 { return (labels, false); }
            let Ok(entry) = entry else { complete = false; continue; };
            let name = entry.file_name();
            let Some(slug) = name.to_str().and_then(|s| s.strip_prefix("cys-dept-")) else { continue; };
            if slug.is_empty() || slug.len() > 40 ||
                !slug.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric()) ||
                !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                continue;
            }
            let socket = entry.path().join("cys.sock");
            if registered.contains(&socket) { continue; }
            match probe_with(&socket, |stream| peer(stream).map(|identity| identity.as_ref().map(is_daemon))).await {
                Probe::Live => { labels.insert(slug.to_owned()); }
                Probe::Unknown => complete = false,
                Probe::Absent => {}
            }
        }
        (labels, complete)
    }

    fn notice_json(notice: &Notice) -> Value {
        // No socket, PID, credential or RPC routing data leaves this diagnostic.
        json!({"labels": notice.labels, "unknown": notice.unknown})
    }

    pub async fn registration_notice() -> Value {
        let Ok(_guard) = SCAN.try_lock() else { return notice_json(&NOTICE.lock().unwrap()); };
        {
            let mut cache = NOTICE.lock().unwrap();
            if cache.last_start.is_some_and(|time| time.elapsed() < SCAN_INTERVAL) {
                return notice_json(&cache);
            }
            cache.last_start = Some(Instant::now());
        }
        let Ok(registry) = read_approval_registry(&depts_registry_path()) else {
            let mut cache = NOTICE.lock().unwrap();
            cache.unknown = true;
            return notice_json(&cache);
        };
        let registered = registry.into_iter().map(|(_, socket, _)| socket).collect::<BTreeSet<_>>();
        let example = cys::dept_socket_path("p12rest");
        let root = example.parent().and_then(Path::parent).unwrap_or(Path::new(""));
        let completed = tokio::time::timeout(SCAN_BUDGET, scan(root, &registered)).await;
        let mut cache = NOTICE.lock().unwrap();
        // Confirmed membership can clear its own notice independently of a partial scan.
        cache.labels.retain(|label| !registered.contains(&cys::dept_socket_path(label)));
        cache.unknown = match completed {
            Ok((labels, true)) => { cache.labels = labels; false }
            Ok((labels, false)) => { cache.labels.extend(labels); true }
            Err(_) => true,
        };
        notice_json(&cache)
    }

    struct RevertPreview {
        handle: String,
        expires: Instant,
        socket: PathBuf,
        peer: Identity,
        repair: String,
        proof: Value,
    }
    static REVERT: Mutex<Option<RevertPreview>> = Mutex::new(None);

    #[cfg(test)]
    static TOKEN_READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    #[cfg(test)]
    static REVERT_WRITE_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    async fn checked_revert_connection(path: &Path) -> Option<(UnixStream, Identity)> {
        if check_approval_socket(path) != ApprovalSocket::Allowed || !local_socket(path).ok()? {
            return None;
        }
        let stream = tokio::time::timeout(CONNECT_BUDGET, UnixStream::connect(path)).await.ok()?.ok()?;
        let identity = peer(&stream).ok().flatten().filter(is_daemon)?;
        Some((stream, identity))
    }

    async fn roundtrip(mut stream: UnixStream, line: &[u8]) -> Option<Value> {
        // A failed write may have sent a prefix. Never retry this stream or open a new one.
        tokio::time::timeout(RPC_BUDGET, async {
            #[cfg(test)]
            if line.starts_with(b"{") && serde_json::from_slice::<Value>(line).is_ok_and(|frame| frame["method"] == "repair.revert") {
                REVERT_WRITE_BYTES.fetch_add(line.len(), std::sync::atomic::Ordering::Relaxed);
            }
            stream.write_all(line).await.ok()?;
            let mut reply = String::new();
            let bytes = BufReader::new(stream).read_line(&mut reply).await.ok()?;
            if bytes == 0 { return None; }
            serde_json::from_str(&reply).ok()
        }).await.ok().flatten()
    }

    fn frame(method: &str, params: Value) -> Vec<u8> {
        let mut bytes = json!({"id": 1, "method": method, "params": params}).to_string().into_bytes();
        bytes.push(b'\n');
        bytes
    }

    pub async fn revert_preview(socket: Option<String>) -> Value {
        let path = socket.map(PathBuf::from).unwrap_or_else(default_socket);
        let lane_name = if path == default_socket() {
            "본부".to_owned()
        } else {
            let entry = read_approval_registry(&depts_registry_path()).ok().and_then(|entries|
                entries.into_iter().find(|(_, socket, _)| *socket == path));
            let Some((name, _, label)) = entry else { return json!({"kind":"refused"}); };
            label.map(|label| format!("{label} ({name})")).unwrap_or(name)
        };
        let Some((stream, peer)) = checked_revert_connection(&path).await else { return json!({"kind":"refused"}); };
        let Some(response) = roundtrip(stream, &frame("repair.list", json!({"revert_preview":true}))).await else {
            return json!({"kind":"refused"});
        };
        if response["ok"] != true { return json!({"kind":"refused"}); }
        let result = &response["result"];
        if result["kind"] == "empty" { return json!({"kind":"empty"}); }
        let (Some(repair), Some(stamp), Some(lane), Some(incarnation)) = (
            result["repair"].as_str(), result["stamp"].as_str(), result["lane"].as_str(), result["incarnation"].as_str()
        ) else { return json!({"kind":"refused"}); };
        if result["kind"] != "ready" { return json!({"kind":"refused"}); }
        let handle = cys::repair::replay::random_hex(16);
        *REVERT.lock().unwrap() = Some(RevertPreview {
            handle: handle.clone(), expires: Instant::now() + PREVIEW_TTL, socket: path, peer,
            repair: repair.to_owned(), proof: json!({"stamp": stamp, "lane": lane, "incarnation": incarnation}),
        });
        json!({"kind":"ready", "handle":handle, "lane":lane_name, "repair":repair})
    }

    pub async fn revert_confirm(handle: String) -> Value {
        let selected = {
            let mut slot = REVERT.lock().unwrap();
            if slot.as_ref().is_some_and(|preview| preview.handle == handle && Instant::now() < preview.expires) {
                slot.take()
            } else {
                None
            }
        };
        let Some(selected) = selected else { return json!({"kind":"refused"}); };
        let Some((stream, peer)) = checked_revert_connection(&selected.socket).await else { return json!({"kind":"refused"}); };
        if (peer.pid, peer.birth_seconds, peer.birth_microseconds, &peer.executable) !=
           (selected.peer.pid, selected.peer.birth_seconds, selected.peer.birth_microseconds, &selected.peer.executable)
           || check_approval_socket(&selected.socket) != ApprovalSocket::Allowed {
            return json!({"kind":"refused"});
        }
        #[cfg(test)]
        TOKEN_READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(token) = read_operator_token_for(&selected.socket) else { return json!({"kind":"refused"}); };
        let line = frame("repair.revert", json!({"repair":selected.repair, "preview":selected.proof, "operator_token":token}));
        match roundtrip(stream, &line).await {
            Some(value) if value["ok"] == true && value["result"]["reverted"] == true => json!({"kind":"reverted"}),
            Some(value) if value["ok"] == true && value["result"]["reverted"] == false =>
                json!({"kind":"declined","reason":value["result"]["result"]["why"].as_str().unwrap_or("")}),
            Some(value) if value["ok"] == false && value["error"]["code"] == "revert_preview_changed" => json!({"kind":"changed"}),
            // A daemon error can be reported after a filesystem operation. Only a
            // successful negative result or checked preview mismatch proves refusal.
            _ => json!({"kind":"uncertain"}),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use tokio::io::AsyncReadExt;

        use std::process::{Child, Command, Stdio};
        use std::sync::atomic::Ordering;

        struct FixtureProcess(Child);
        impl Drop for FixtureProcess {
            fn drop(&mut self) {
                if self.0.try_wait().is_ok_and(|status| status.is_none()) {
                    let _ = self.0.kill();
                }
                let _ = self.0.wait();
            }
        }

        // The child runs only under the isolated fixture. Its listener accepts a single
        // connection, counts incoming bytes and never responds or parses an RPC.
        #[test]
        #[ignore = "child of the isolated peer regression"]
        fn inert_listener_child() {
            use std::io::Read;
            let root = PathBuf::from(std::env::var_os("P12REST_PEER_FIXTURE").unwrap());
            let listener = std::os::unix::net::UnixListener::bind(root.join("cys-dept-selected/cys.sock")).unwrap();
            let (mut client, _) = listener.accept().unwrap();
            client.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
            let mut bytes = 0;
            let mut buffer = [0; 1024];
            loop {
                let n = client.read(&mut buffer).unwrap();
                if n == 0 { break; }
                bytes += n;
            }
            std::fs::write(root.join("received-bytes"), bytes.to_string()).unwrap();
        }

        async fn wait_for_socket(path: &Path, child: &mut FixtureProcess) {
            tokio::time::timeout(Duration::from_secs(15), async {
                loop {
                    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
                        return;
                    }
                    assert!(child.0.try_wait().unwrap().is_none(), "fixture stopped before binding");
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }).await.expect("fixture socket watchdog");
        }

        #[test]
        #[ignore = "requires P12REST_TEST_CYSD set to the same revision's native daemon"]
        fn p12rest_mutation_refuses_real_wrong_peers_before_credentials() {
            let fixture = PathBuf::from("/tmp").join(format!("p12rm-{}", cys::repair::replay::random_hex(5)));
            std::fs::create_dir(&fixture).unwrap();
            let log = std::fs::File::create(fixture.join("test.log")).unwrap();
            let daemon = std::env::var_os("P12REST_TEST_CYSD").expect("pin the test daemon path");
            let status = Command::new(std::env::current_exe().unwrap())
                .env_clear()
                .env("P12REST_TEST_CYSD", daemon)
                .current_dir(&fixture)
                .args(["--ignored", "--exact", "p12rest::mac::tests::peer_cases_child", "--nocapture"])
                .env("P12REST_PEER_FIXTURE", &fixture)
                .env("HOME", &fixture)
                .env("CYS_DEPTS_JSON", fixture.join("depts.json"))
                .stdout(log.try_clone().unwrap()).stderr(log)
                .status().unwrap();
            let output = std::fs::read_to_string(fixture.join("test.log")).unwrap();
            assert!(output.contains("running 1 test") && status.success(), "fixture {}\n{output}", fixture.display());
            print!("{output}");
            std::fs::remove_dir_all(&fixture).unwrap();
        }

        #[test]
        #[ignore = "subprocess with a private HOME/registry"]
        fn peer_cases_child() {
            let fixture = PathBuf::from(std::env::var_os("P12REST_PEER_FIXTURE").unwrap());
            let daemon = PathBuf::from(std::env::var_os("P12REST_TEST_CYSD").unwrap());
            let selected = fixture.join("cys-dept-selected/cys.sock");
            let actual = fixture.join("cys-dept-actual/cys.sock");
            std::fs::create_dir_all(selected.parent().unwrap()).unwrap();
            std::fs::create_dir_all(default_socket().parent().unwrap()).unwrap();
            std::fs::write(depts_registry_path(), json!({"depts":{"selected":{"socket":selected}}}).to_string()).unwrap();
            assert_eq!(check_approval_socket(&selected), ApprovalSocket::Allowed);
            let fake_dir = fixture.join("untrusted");
            std::fs::create_dir(&fake_dir).unwrap();
            let inert = fake_dir.join("cysd");
            std::fs::copy(std::env::current_exe().unwrap(), &inert).unwrap();
            let mut fake = FixtureProcess(Command::new(&inert)
                .args(["--ignored", "--exact", "p12rest::mac::tests::inert_listener_child"])
                .spawn().unwrap());
            let (fake_kind, fake_bytes, wrong_kind) = tauri::async_runtime::block_on(async {
                wait_for_socket(&selected, &mut fake).await;
                let result = revert_preview(Some(selected.to_string_lossy().into_owned())).await;
                assert!(fake.0.wait().unwrap().success(), "inert listener did not measure EOF");
                let fake_bytes: usize = std::fs::read_to_string(fixture.join("received-bytes")).unwrap().parse().unwrap();
                std::fs::remove_file(&selected).unwrap();

                let log = std::fs::File::create(fixture.join("daemon.log")).unwrap();
                let mut real = FixtureProcess(Command::new(&daemon)
                    .env_clear()
                    .env("HOME", &fixture)
                    .env("CYS_SOCKET", &actual)
                    .env("CYS_PACK_DIR", fixture.join("pack"))
                    .env("CYS_STATE_DIR", fixture.join("state"))
                    .env("CYS_DEPTS_JSON", fixture.join("depts.json"))
                    .env("CYS_NO_AUTORESTORE", "1")
                    .env("CYS_NO_OFFICE_BRIDGE", "1")
                    .stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log)
                    .spawn().unwrap());
                wait_for_socket(&actual, &mut real).await;
                let mut identify_stream = BufReader::new(UnixStream::connect(&actual).await.unwrap());
                identify_stream.get_mut().write_all(&frame("system.identify", json!({}))).await.unwrap();
                let mut line = String::new();
                identify_stream.read_line(&mut line).await.unwrap();
                let identified: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(identified["result"]["daemon_pid"], real.0.id());
                assert_eq!(identified["result"]["socket_path"], actual.to_string_lossy().as_ref());
                drop(identify_stream);
                std::fs::rename(&actual, &selected).unwrap();
                let wrong = revert_preview(Some(selected.to_string_lossy().into_owned())).await;
                let refused_handle = wrong["handle"].as_str().unwrap_or("no-preview");
                assert_eq!(revert_confirm(refused_handle.to_owned()).await["kind"], "refused");
                (result["kind"].clone(), fake_bytes, wrong["kind"].clone())
            });
            let token_reads = TOKEN_READS.load(Ordering::Relaxed);
            let revert_bytes = REVERT_WRITE_BYTES.load(Ordering::Relaxed);
            println!("named listener: {fake_kind}, received bytes={fake_bytes}; other real lane: {wrong_kind}; token reads={token_reads}, revert bytes={revert_bytes}");
            assert_eq!((fake_kind, fake_bytes, wrong_kind, token_reads, revert_bytes),
                (json!("refused"), 0, json!("refused"), 0, 0));
        }

        #[test]
        fn p12rest_probe_is_bounded_and_sends_zero_application_bytes() {
            tauri::async_runtime::block_on(async {
                let dir = PathBuf::from("/tmp").join(format!("p12r-{}-{}", std::process::id(), cys::repair::replay::random_hex(4)));
                std::fs::create_dir(&dir).unwrap();
                let socket = dir.join("lane.sock");
                let listener = tokio::net::UnixListener::bind(&socket).unwrap();
                let link = dir.join("link.sock");
                std::os::unix::fs::symlink(&socket, &link).unwrap();
                let linked_dir = dir.join("linked-dir");
                std::os::unix::fs::symlink(&dir, &linked_dir).unwrap();
                let stale = dir.join("stale.sock");
                drop(tokio::net::UnixListener::bind(&stale).unwrap());
                std::fs::write(dir.join("file"), b"not a socket").unwrap();
                assert_eq!(probe_with(&link, |_| panic!("symlink rejected before connect")).await, Probe::Absent);
                assert_eq!(probe_with(&linked_dir.join("lane.sock"), |_| panic!("symlinked parent rejected before connect")).await, Probe::Absent);
                assert_eq!(probe_with(&dir.join("file"), |_| panic!("non-socket rejected before connect")).await, Probe::Absent);
                assert_eq!(probe_with(&stale, |_| panic!("stale socket has no peer")).await, Probe::Unknown);
                let receive = tokio::spawn(async move {
                    for _ in 0..2 {
                        let (mut peer, _) = listener.accept().await.unwrap();
                        let mut content = Vec::new();
                        peer.read_to_end(&mut content).await.unwrap();
                        assert!(content.is_empty());
                    }
                });
                assert_eq!(probe_with(&socket, |stream| peer(stream).map(|value| value.map(|_| true))).await, Probe::Live);
                assert_eq!(probe_with(&socket, |_| Ok(None)).await, Probe::Absent);
                tokio::time::timeout(Duration::from_secs(2), receive).await.unwrap().unwrap();
                std::fs::remove_dir_all(&dir).unwrap();
            });
        }
    }
}

#[tauri::command]
pub async fn repair_registration_notice() -> Value {
    #[cfg(target_os = "macos")]
    return mac::registration_notice().await;
    #[cfg(not(target_os = "macos"))]
    json!({"labels": [], "unknown": false})
}

#[tauri::command]
pub async fn repair_revert_preview(socket: Option<String>) -> Value {
    #[cfg(target_os = "macos")]
    return mac::revert_preview(socket).await;
    #[cfg(not(target_os = "macos"))]
    { let _ = socket; json!({"kind":"refused"}) }
}

#[tauri::command]
pub async fn repair_revert_confirm(handle: String) -> Value {
    #[cfg(target_os = "macos")]
    return mac::revert_confirm(handle).await;
    #[cfg(not(target_os = "macos"))]
    { let _ = handle; json!({"kind":"refused"}) }
}

use serde_json::Value;
#[cfg(not(target_os = "macos"))]
use serde_json::json;
