// Diagnostic candidates never become RPC targets or registry members.

#[cfg(target_os = "macos")]
pub(super) mod mac {
    use super::super::{depts_registry_path, read_approval_registry};
    use cys::process_observation::{observe, Identity};
    use serde_json::{json, Value};
    use std::collections::BTreeSet;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tokio::net::UnixStream;

    const SCAN_INTERVAL: Duration = Duration::from_secs(5);
    const SCAN_BUDGET: Duration = Duration::from_millis(650);
    const CONNECT_BUDGET: Duration = Duration::from_millis(100);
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

    // A cached notice is only a hint. Registration requires the actual daemon
    // installed alongside this app. Existing members retain their current gate.
    pub(crate) async fn fresh(path: &Path, installed: bool) -> Result<Identity, ()> {
        checked_stream(path, installed).await.map(|(_, id)| id)
    }

    pub(crate) async fn checked_stream(path: &Path, installed: bool) -> Result<(UnixStream, Identity), ()> {
        if !local_socket(path).map_err(|_| ())? { return Err(()); }
        let stream = tokio::time::timeout(CONNECT_BUDGET, UnixStream::connect(path))
            .await.map_err(|_| ())?.map_err(|_| ())?;
        let id = peer(&stream)?.ok_or(())?;
        if installed {
            let app = std::env::current_exe().map_err(|_| ())?;
            let expected = app.parent().ok_or(())?.join("cysd");
            if !is_daemon(&id) || expected.as_os_str().as_bytes() != id.executable ||
                !std::fs::symlink_metadata(expected).is_ok_and(|m| m.is_file()) {
                return Err(());
            }
        }
        Ok((stream, id))
    }

    pub(crate) fn invalidate() {
        *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Notice::default();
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

    #[cfg(test)]
    mod tests {
        use super::*;
        use tokio::io::AsyncReadExt;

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

use serde_json::Value;
#[cfg(not(target_os = "macos"))]
use serde_json::json;
