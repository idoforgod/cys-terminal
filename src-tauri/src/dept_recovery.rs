//! Mac only. An omitted live department can be restored from one checked
//! historical registry row. Neither notices nor renderer metadata are authority.
use cys::pack::sha256_hex;
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const HOLD: &str = "registration_unavailable";
const STALE: &str = "registration_changed";
type Check<T> = Result<T, String>;

pub(super) struct Layout {
    pub registry: PathBuf,
    pub generations: PathBuf,
    pub history: PathBuf,
    pub socket: PathBuf,
    pub pack: PathBuf,
}
#[derive(PartialEq)]
pub(super) struct Proposal {
    revision: String,
    removal_revision: String,
    name: String,
    row: Value,
    previous: Value,
    original: Vec<u8>,
}

fn directory(p: &Path) -> Check<()> {
    let m = fs::symlink_metadata(p).map_err(|_| HOLD)?;
    if !m.is_dir()
        || m.uid() != unsafe { libc::geteuid() }
        || p.canonicalize().map_err(|_| HOLD)? != p
    {
        return Err(HOLD.into());
    }
    Ok(())
}
fn regular(f: &File) -> Check<fs::Metadata> {
    let m = f.metadata().map_err(|_| HOLD)?;
    if !m.is_file() || m.uid() != unsafe { libc::geteuid() } || m.nlink() != 1 {
        return Err(HOLD.into());
    }
    Ok(m)
}
fn read(p: &Path) -> Check<Vec<u8>> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(p)
        .map_err(|_| HOLD)?;
    let m = regular(&f)?;
    if m.len() > LIMIT {
        return Err(HOLD.into());
    }
    let mut b = Vec::new();
    f.take(LIMIT + 1).read_to_end(&mut b).map_err(|_| HOLD)?;
    if b.len() as u64 != m.len() {
        return Err(HOLD.into());
    }
    Ok(b)
}
fn parse(b: &[u8]) -> Check<Value> {
    serde_json::from_slice(b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(b))
        .map_err(|_| HOLD.into())
}
fn labels(v: &Value) -> Check<Vec<String>> {
    removal_names(&v["dept_tombstones"])
}

fn removal_names(raw: &Value) -> Check<Vec<String>> {
    let mut names: Vec<String> = serde_json::from_value(raw.clone()).map_err(|_| HOLD)?;
    names.sort();
    if names.iter().any(|s| s.trim().is_empty() || s.trim() != s)
        || names.windows(2).any(|w| w[0] == w[1])
    {
        return Err(HOLD.into());
    }
    Ok(names)
}

fn phoenix(path: &Path) -> Check<(Vec<String>, String)> {
    directory(path.parent().ok_or(HOLD)?)?;
    let raw = read(path)?;
    let record = parse(&raw)?;
    if !record["roster"].is_object() || record.get("recovered_from").is_some() {
        return Err(HOLD.into());
    }
    Ok((removal_names(&record["tombstones"])?, sha256_hex(&raw)))
}

// The two cys-dept writes can fail independently. Neither an empty fallback
// from the base daemon nor a retained Phoenix roster entry proves membership.
fn removal_revision(sidecar: &Path, name: &str, base: &[String]) -> Check<String> {
    let history = read(sidecar)?;
    let disk = labels(&parse(&history)?)?;
    let (management, digest) = phoenix(
        &sidecar
            .parent()
            .ok_or(HOLD)?
            .join("phoenix/dept_roster.json"),
    )?;
    if disk
        .iter()
        .chain(&management)
        .chain(base)
        .any(|s| s.eq_ignore_ascii_case(name))
    {
        return Err("removed".into());
    }
    if disk != base || management != base {
        return Err(HOLD.into());
    }
    Ok(format!("{}:{}", sha256_hex(&history), digest))
}
fn field<'a>(row: &'a Value, key: &str) -> Check<&'a str> {
    row[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or_else(|| HOLD.into())
}
fn check_roster(v: &Value, l: &Layout, name: &str, prior: bool) -> Check<()> {
    let rows = v["depts"].as_object().ok_or(HOLD)?;
    if rows.contains_key(name) != prior {
        return Err(STALE.into());
    }
    for (key, row) in rows {
        if key.is_empty() || !row.is_object() {
            return Err(HOLD.into());
        }
        if key == name {
            continue;
        }
        if key.eq_ignore_ascii_case(name) {
            return Err(HOLD.into());
        }
        for (field, want) in [("socket", &l.socket), ("pack_dir", &l.pack)] {
            if let Some(val) = row.get(field).filter(|v| !v.is_null()) {
                let raw = val.as_str().ok_or(HOLD)?;
                let path = Path::new(raw);
                if path == want
                    || raw.eq_ignore_ascii_case(want.to_str().ok_or(HOLD)?)
                    || path.canonicalize().is_ok_and(|p| p == *want)
                {
                    return Err(HOLD.into());
                }
            }
        }
    }
    Ok(())
}
fn generation(s: &str) -> Option<(&str, u64)> {
    let (stamp, n) = match s.split_once('-') {
        Some((a, b)) => (a, b.parse().ok()?),
        None => (s, 0),
    };
    (stamp.len() == 16
        && stamp.bytes().enumerate().all(|(i, c)| match i {
            8 => c == b'T',
            15 => c == b'Z',
            _ => c.is_ascii_digit(),
        }))
    .then_some((stamp, n))
}
fn snapshot(l: &Layout, name: &str, birth: u64) -> Check<(Value, String)> {
    directory(&l.generations)?;
    let mut gens = Vec::new();
    for e in fs::read_dir(&l.generations).map_err(|_| HOLD)? {
        let e = e.map_err(|_| HOLD)?;
        let s = e.file_name().into_string().map_err(|_| HOLD)?;
        if let Some((stamp, n)) = generation(&s) {
            gens.push((stamp.to_owned(), n, e.path()));
        }
    }
    gens.sort();
    for (_, _, dir) in gens.into_iter().rev().take(128) {
        directory(&dir)?;
        let manifest = read(&dir.join("manifest.json"))?;
        let m = parse(&manifest)?;
        if m["generator"] != "javis_state_snapshot.py"
            || m["created_at"].as_f64().ok_or(HOLD)? < birth as f64
        {
            return Err(HOLD.into());
        }
        let mut rows = m["files"]
            .as_array()
            .ok_or(HOLD)?
            .iter()
            .filter(|e| e["source"].as_str() == l.registry.to_str());
        let Some(entry) = rows.next() else { continue };
        if rows.next().is_some() {
            return Err(HOLD.into());
        }
        let stored = field(entry, "stored_as")?;
        if Path::new(stored).file_name().and_then(|s| s.to_str()) != Some(stored) {
            return Err(HOLD.into());
        }
        let bytes = read(&dir.join(stored))?;
        if entry["size"].as_u64() != Some(bytes.len() as u64)
            || entry["sha256"] != sha256_hex(&bytes)
        {
            return Err(HOLD.into());
        }
        let prior = parse(&bytes)?;
        if !prior["depts"].as_object().ok_or(HOLD)?.contains_key(name) {
            continue;
        }
        check_roster(&prior, l, name, true)?;
        let row = &prior["depts"][name];
        if field(row, "socket")? != l.socket.to_str().ok_or(HOLD)?
            || field(row, "pack_dir")? != l.pack.to_str().ok_or(HOLD)?
            || field(row, "role")? != "dept-master"
            || !Path::new(field(row, "cwd")?).is_absolute()
        {
            return Err(HOLD.into());
        }
        field(row, "account")?;
        field(row, "display_name")?;
        return Ok((row.clone(), sha256_hex(&manifest)));
    }
    Err(HOLD.into())
}
pub(super) fn plan(
    l: &Layout,
    name: &str,
    birth: u64,
    identity: &str,
    removed: &[String],
) -> Check<Proposal> {
    directory(l.registry.parent().ok_or(HOLD)?)?;
    directory(&l.pack)?;
    directory(l.socket.parent().ok_or(HOLD)?)?;
    directory(l.history.parent().ok_or(HOLD)?)?;
    let removal_revision = removal_revision(&l.history, name, removed)?;
    if birth == 0 || identity.is_empty() {
        return Err(HOLD.into());
    }
    let original = read(&l.registry)?;
    let previous = parse(&original)?;
    check_roster(&previous, l, name, false)?;
    let (row, manifest) = snapshot(l, name, birth)?;
    let revision = sha256_hex(
        &serde_json::to_vec(&(
            name,
            identity,
            birth,
            sha256_hex(&original),
            &removal_revision,
            manifest,
        ))
        .map_err(|_| HOLD)?,
    );
    Ok(Proposal {
        revision,
        removal_revision,
        name: name.into(),
        row,
        previous,
        original,
    })
}

// Pure file fixtures use the confirmed base set. Production must also sample
// the live base after publication, before releasing the registry lock.
#[cfg(test)]
pub(super) fn publish(
    l: &Layout,
    proposal: &Proposal,
    again: impl Fn() -> Check<Proposal>,
    before: impl FnOnce() -> Check<()>,
) -> Check<()> {
    publish_checked(l, proposal, again, before, || {
        labels(&parse(&read(&l.history)?)?)
    })
}

fn replace_if_current(
    registry: &Path,
    original: &[u8],
    data: &[u8],
    verify: impl FnOnce() -> Check<()>,
) -> Check<()> {
    let tmp = registry.with_file_name(format!(
        ".registration-{}",
        cys::repair::replay::random_hex(16)
    ));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|_| HOLD)?;
    let staged = (|| {
        output
            .write_all(data)
            .and_then(|_| output.sync_all())
            .map_err(|_| HOLD)?;
        verify()?;
        if read(&tmp)? != data || read(registry)? != original {
            return Err(STALE.into());
        }
        fs::rename(&tmp, registry).map_err(|_| HOLD.into())
    })();
    if staged.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    staged
}

/// CEO A5946: a child the app has just started keeps a closed lock alive for some ms. So a miss is tried again, 20 ms apart, `tries` times.
fn lock_taken(f: &File, how: i32, tries: u32) -> bool {
    (0..tries).any(|n| {
        if n > 0 {
            #[cfg(test)]
            super::dept_recovery_tests::lock_missed();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        unsafe { libc::flock(f.as_raw_fd(), how | libc::LOCK_NB) == 0 }
    })
}

pub(super) fn publish_checked(
    l: &Layout,
    proposal: &Proposal,
    again: impl Fn() -> Check<Proposal>,
    before: impl FnOnce() -> Check<()>,
    base_after: impl FnOnce() -> Check<Vec<String>>,
) -> Check<()> {
    let mut key = l.registry.as_os_str().to_owned();
    key.push(".lock");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .mode(0o600)
        .open(&key)
        .map_err(|_| HOLD)?;
    let lm = regular(&lock)?;
    if !lock_taken(&lock, libc::LOCK_EX, 50) {
        return Err("busy".into());
    }
    if again()? != *proposal {
        return Err(STALE.into());
    }
    let mut merged = proposal.previous.clone();
    merged["depts"][&proposal.name] = proposal.row.clone();
    let data = serde_json::to_vec_pretty(&merged).map_err(|_| HOLD)?;
    let dir = l.registry.parent().ok_or(HOLD)?;
    let handle = File::open(dir).map_err(|_| HOLD)?;
    let same_lock = || -> Check<()> {
        let m = fs::symlink_metadata(&key).map_err(|_| HOLD)?;
        if (m.dev(), m.ino()) != (lm.dev(), lm.ino()) {
            return Err(STALE.into());
        }
        Ok(())
    };
    replace_if_current(&l.registry, &proposal.original, &data, || {
        before()?;
        if again()? != *proposal {
            return Err(STALE.into());
        }
        same_lock()
    })?;
    #[cfg(test)]
    super::dept_recovery_tests::after_install();
    let synced = handle.sync_all();
    // The daemon and Phoenix do not acquire this lock. A negative or uncertain
    // result must undo only our row, even if another member has since changed.
    let authority =
        base_after().and_then(|names| removal_revision(&l.history, &proposal.name, &names));
    if authority.as_ref().ok() != Some(&proposal.removal_revision) {
        let current = read(&l.registry)?;
        let mut registry = parse(&current)?;
        let rows = registry["depts"].as_object_mut().ok_or(HOLD)?;
        if rows.get(&proposal.name) == Some(&proposal.row) {
            rows.remove(&proposal.name);
            let restored = if current == data {
                proposal.original.clone()
            } else {
                serde_json::to_vec_pretty(&registry).map_err(|_| HOLD)?
            };
            replace_if_current(&l.registry, &current, &restored, same_lock)?;
            handle.sync_all().map_err(|_| HOLD)?;
            if read(&l.registry)? != restored {
                return Err("verify_registration".into());
            }
        }
        return Err(authority.err().unwrap_or_else(|| STALE.into()));
    }
    if read(&l.registry)? != data || synced.is_err() {
        return Err("verify_registration".into());
    }
    Ok(())
}

// Metadata is sampled on both sides of a list read. Include the socket inode
// and the process birth so a restarted department cannot reuse an old card.
fn stamp(path: &Path) -> Check<(u64, u64, i64, i64)> {
    let m = fs::symlink_metadata(path).map_err(|_| HOLD)?;
    if m.file_type().is_symlink() {
        return Err(HOLD.into());
    }
    Ok((m.dev(), m.ino(), m.ctime(), m.ctime_nsec()))
}
pub(super) fn socket_stamp(path: &Path) -> Option<String> {
    Some(sha256_hex(format!("{:?}", stamp(path).ok()?).as_bytes()))
}

pub(super) fn roster(registry: &Path) -> Option<String> {
    let raw = read(registry).ok()?;
    let mut digest = sha256_hex(&raw);
    digest.push_str(&format!("{:?}", stamp(registry).ok()?));
    Some(sha256_hex(digest.as_bytes()))
}
// A registry reader may see the renamed image while its recovery writer
// still owns the lock. Do not admit that image until verification completes.
// Missing files can be normal before the first removal on an existing lane.
// Recovery itself always requires both files and the live base set.
pub(super) fn local_removals(head: &Path, registry: &Path) -> Check<Vec<String>> {
    let mut key = registry.as_os_str().to_owned();
    key.push(".lock");
    let _lock = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(key)
    {
        Ok(f) => {
            regular(&f)?;
            if !lock_taken(&f, libc::LOCK_SH, 10) {
                return Err(HOLD.into());
            }
            Some(f)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(HOLD.into()),
    };
    let dir = head.parent().ok_or(HOLD)?;
    let sidecar = dir.join("dept_tombstones.json");
    let mgmt = dir.join("phoenix/dept_roster.json");
    let mut names = Vec::new();
    if !matches!(fs::symlink_metadata(&sidecar),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        names.extend(labels(&parse(&read(&sidecar)?)?)?);
    }
    if !matches!(fs::symlink_metadata(&mgmt),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        names.extend(phoenix(&mgmt)?.0);
    }
    Ok(names)
}

pub(super) fn clear_for(names: &[String], name: &str, socket: &Path) -> bool {
    let Some(alias) = super::dept_name_from_socket(&socket.to_string_lossy()) else {
        return false;
    };
    !names
        .iter()
        .any(|s| s.eq_ignore_ascii_case(name) || s.eq_ignore_ascii_case(&alias))
}

fn current_member(registry: &Path, socket: &Path, base: &[String]) -> Check<()> {
    let rows = super::read_approval_registry(registry)?;
    let mut matches = rows.iter().filter(|(_, s, _)| s == socket);
    let (name, _, _) = matches.next().ok_or(HOLD)?;
    let local = local_removals(&super::default_socket(), registry)?;
    if matches.next().is_some()
        || !clear_for(&local, name, socket)
        || !clear_for(base, name, socket)
    {
        return Err("socket_not_allowed: 삭제한 부서이거나 현재 등록을 확인할 수 없습니다.".into());
    }
    Ok(())
}

pub(super) async fn approval_epoch(socket: &Path) -> Check<String> {
    approval_stream(socket, false).await.map(|(_, epoch)| epoch)
}

pub(super) async fn approval_stream(
    socket: &Path,
    decision: bool,
) -> Check<(tokio::net::UnixStream, String)> {
    let refused = "socket_not_allowed: registration changed".to_string();
    let registry = super::depts_registry_path();
    let revision = roster(&registry).ok_or("registry_unavailable: unreadable registration")?;
    if !super::feed_reply_socket_allowed(socket) {
        return Err(refused);
    }
    current_member(&registry, socket, &[])?;
    let removed = removals()
        .await
        .map_err(|_| "registry_unavailable: 삭제 기록을 확인할 수 없습니다.")?;
    let before = stamp(socket).map_err(|_| refused.clone())?;
    let (stream, identity) = super::p12rest::mac::checked_stream(socket, false)
        .await
        .map_err(|_| refused.clone())?;
    current_member(&registry, socket, &removed)?;
    if decision {
        // A removal may be visible only in base memory while we connect.
        // Read it again on the verified connection's side of that await,
        // then recheck local records and the original socket and roster.
        let latest = removals()
            .await
            .map_err(|_| "registry_unavailable: 삭제 기록을 확인할 수 없습니다.")?;
        current_member(&registry, socket, &latest)?;
    }
    if stamp(socket).ok() != Some(before) || roster(&registry).as_ref() != Some(&revision) {
        return Err(refused);
    }
    let key = (
        revision,
        socket,
        identity.pid,
        identity.birth_seconds,
        identity.birth_microseconds,
        before,
    );
    Ok((
        stream,
        sha256_hex(&serde_json::to_vec(&key).map_err(|_| refused)?),
    ))
}

// This boundary takes a connected stream and no pathname. It cannot retry.
pub(super) async fn on_checked_stream(
    mut stream: tokio::net::UnixStream,
    method: &str,
    params: Value,
) -> Check<Value> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut bytes =
        serde_json::to_vec(&json!({"id":1,"method":method,"params":params})).map_err(|_| HOLD)?;
    bytes.push(b'\n');
    stream.write_all(&bytes).await.map_err(|e| e.to_string())?;
    stream.flush().await.map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .await
        .map_err(|e| e.to_string())?;
    super::repair_rpc_result(serde_json::from_str(&line).map_err(|_| "invalid response")?)
}
pub(super) fn binding(epoch: &str, request: &str) -> String {
    sha256_hex(format!("{epoch}:{request}").as_bytes())
}

pub(super) async fn removals() -> Check<Vec<String>> {
    let base = super::default_socket();
    let v = tokio::time::timeout(
        std::time::Duration::from_millis(800),
        super::rpc_oneshot(&base, "dept_tombstone.list", json!({})),
    )
    .await
    .map_err(|_| HOLD)??;
    labels(&v)
}

pub(super) async fn review(name: String, expected: Option<String>) -> Check<Value> {
    if !name
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || name.len() > 40
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err(HOLD.into());
    }
    let base = super::default_socket();
    let sock = cys::dept_socket_path(&name);
    let root = cys::home_dir().join(".cys");
    let l = Layout {
        registry: super::depts_registry_path(),
        history: base.parent().ok_or(HOLD)?.join("dept_tombstones.json"),
        pack: root.join(format!("pack-dept-{name}")),
        socket: sock.clone(),
        generations: root.join("state-generations"),
    };
    if !super::feed_reply_socket_allowed_with(&sock, &base, std::slice::from_ref(&sock), &|p| {
        super::canonical_dir(super::operator_token_dir_for(p))
    }) {
        return Err(HOLD.into());
    }
    let removed = removals().await?;
    let socket_id = stamp(&sock)?;
    let peer = super::p12rest::mac::fresh(&sock, true)
        .await
        .map_err(|_| HOLD)?;
    let runtime = tokio::runtime::Handle::current();
    let result = tokio::task::spawn_blocking(move || -> Check<Value> {
        let identity = format!(
            "{}:{}:{}:{:?}",
            peer.pid, peer.birth_seconds, peer.birth_microseconds, socket_id
        );
        let again = || {
            if stamp(&l.socket)? != socket_id
                || cys::process_observation::observe(peer.pid)
                    .map_err(|_| HOLD)?
                    .identity
                    != peer
            {
                return Err(STALE.into());
            }
            plan(&l, &name, peer.birth_seconds, &identity, &removed)
        };
        let p = again()?;
        let Some(confirmed) = expected else {
            return Ok(json!({
                "revision": p.revision, "workspace": p.row["cwd"],
                "display": p.row["display_name"], "account": p.row["account"]
            }));
        };
        if confirmed != p.revision {
            return Err(STALE.into());
        }
        publish_checked(&l, &p, again, || Ok(()), || runtime.block_on(removals()))?;
        Ok(json!({"restored":true}))
    })
    .await
    .map_err(|_| HOLD)??;
    if result["restored"] == true {
        super::p12rest::mac::invalidate();
        if !super::feed_reply_socket_allowed(&sock) || stamp(&sock)? != socket_id {
            return Err(STALE.into());
        }
    }
    Ok(result)
}
