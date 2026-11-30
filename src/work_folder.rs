//! S1-HOME (stage-1 item 16): the owner's ONE work folder - `<Desktop>/cysjavis`.
//!
//! The owner's words: all work of Jarvis is kept in ONE folder on the Desktop named `cysjavis`, and the install makes it.
//! This is the Rust twin of `cysjavis-pack/bin/javis_home.py` (`resolve` / `ensure`). Both are tested against ONE case
//! table, `cysjavis-pack/bin/tests/fixtures/home_folder_cases.json`, so the two cannot drift.
//!
//! - `resolve`: `CYS_ROOT` (blank = unset), else the recorded path (`<state>/home.json`), else the first existing of
//!   `<Desktop>/cysjavis` and the old spelling `CYSjavis` (one stat each), else `<Desktop>/cysjavis`. Makes nothing,
//!   writes nothing, opens and lists nothing.
//! - `ensure` (first start, `cys init-pack`): makes at most ONE folder - `<Desktop>/cysjavis` - and only when no folder of
//!   that name exists in any spelling; never the Desktop itself, never a rename, never a second spelling. On this Mac the
//!   owner's `cysjavis` IS the existing `CYSjavis` (one inode): it is recorded under its stored spelling, nothing is made.
//! - The cloud state is OBSERVED only (owner rule 2026-09-30: the product does not change iCloud sync).
//! - The ONE READING (head ruling 2026-11-25): the owner's order of Desktop/cysjavis is his consent for THAT folder only.
//!   Inside a cloud root the product touches just that folder (each of its spellings) and the Desktop itself (its parent):
//!   one lstat of each, one O_NOFOLLOW open of the found folder - ONCE PER PROCESS (cached), no recursion, no file inside it
//!   opened (owner rule 2026-10-27: a single read, never a scan or a repeated stat).
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const OWNER_NAME: &str = "cysjavis";
pub const LEGACY_NAMES: &[&str] = &["CYSjavis"];
pub const RECORD: &str = "home.json";

/// The Desktop the OS gives this user (`dirs::desktop_dir`: macOS `~/Desktop`, Windows the Known Folder, Linux XDG).
pub fn desktop_dir_live() -> PathBuf {
    dirs::desktop_dir().unwrap_or_else(|| crate::home_dir().join("Desktop"))
}

/// FIX 1 H2: the record is a few hundred bytes; past this it is not read.
const RECORD_CAP: u64 = 64 * 1024;
/// FIX 1 H1: the roots that are ALWAYS cloud, by their PLACE - never by a setting (javis_home.py CLOUD_ROOTS).
const CLOUD_ROOTS: [&str; 4] = ["Desktop", "Documents", "Library/Mobile Documents", "Library/CloudStorage"];
const LINK_HOPS: usize = 40;

fn cys_root(v: Option<&str>) -> Option<PathBuf> {
    v.map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute())
}

fn fold(s: &str) -> String {
    if cfg!(any(target_os = "macos", windows)) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// `p` at or under `root`, by text (case folded where the volume ignores case).
fn under(p: &Path, root: &Path) -> bool {
    let (p, r) = (fold(&p.to_string_lossy()), fold(&root.to_string_lossy()));
    let r = r.trim_end_matches(std::path::MAIN_SEPARATOR);
    p == r || p.starts_with(&format!("{r}{}", std::path::MAIN_SEPARATOR))
}

/// The homes whose cloud roots are protected: the Desktop's parent and the account's home - a rig or a seat with another
/// HOME never unprotects the owner's real Desktop.
fn homes(desktop: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for h in [desktop.parent().map(Path::to_path_buf), Some(crate::home_dir())].into_iter().flatten() {
        if !v.contains(&h) {
            v.push(h);
        }
    }
    v
}

/// The cloud root (by place) that `p` is at or under. Lexical: no file system call.
fn cloud_root(p: &Path, homes: &[PathBuf]) -> Option<PathBuf> {
    homes.iter().flat_map(|h| CLOUD_ROOTS.iter().map(move |n| h.join(n))).find(|r| under(p, r))
}

/// Lexical normalisation (`.` and `..`), no file system call.
fn normal(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// FIX 1 H1 - the twin of javis_home.cloud_boundary: None = `p` may be touched, else why not. Lexical first (a cloud root
/// by its place is refused before any file system call), then component by component with lstat only: a link's target is
/// tested the same way BEFORE anything follows it; an evicted (dataless) component is refused.
fn cloud_boundary(p: &Path, homes: &[PathBuf]) -> Option<String> {
    let mut p = normal(p);
    if let Some(r) = cloud_root(&p, homes) {
        return Some(format!("inside the cloud root {} (owner rule 2026-10-27)", r.display()));
    }
    let mut hops = 0;
    'walk: loop {
        let mut cur = PathBuf::new();
        let comps: Vec<_> = p.components().collect();
        for (i, c) in comps.iter().enumerate() {
            cur.push(c.as_os_str());
            if !matches!(c, std::path::Component::Normal(_)) {
                continue;
            }
            let Ok(m) = std::fs::symlink_metadata(&cur) else {
                return None; // absent from here on: nothing below can be followed; the lexical test stands
            };
            if is_dataless(&cur) {
                return Some(format!("in the cloud, not on this disk (dataless): {}", cur.display()));
            }
            if m.file_type().is_symlink() {
                hops += 1;
                if hops > LINK_HOPS {
                    return Some(format!("more than {LINK_HOPS} links on the way to {}", p.display()));
                }
                let Ok(t) = std::fs::read_link(&cur) else {
                    return Some(format!("a link that cannot be read: {}", cur.display()));
                };
                let mut np = cur.parent().map(|d| d.join(&t)).unwrap_or(t);
                for rest in &comps[i + 1..] {
                    np.push(rest.as_os_str());
                }
                np = normal(&np);
                if let Some(r) = cloud_root(&np, homes) {
                    return Some(format!("a link ({}) leads inside the cloud root {}", cur.display(), r.display()));
                }
                p = np;
                continue 'walk;
            }
        }
        return None;
    }
}

/// FIX 1 H2 (codex-2 H-M2, gemini r1 major 4 (1)): `<state>/home.json` is read on the start path (init-pack, factory reset),
/// so as a REGULAR FILE ONLY: lstat first (a FIFO, socket, device, link or evicted file is refused before any open), opened
/// without blocking and without following a link, checked to be the same regular file, at most RECORD_CAP bytes. Any
/// failure is None - "no record" - and the start goes on.
fn read_record_value(state: &Path) -> Option<Value> {
    use std::io::Read;
    let p = state.join(RECORD);
    let m = std::fs::symlink_metadata(&p).ok()?;
    if !m.file_type().is_file() || m.len() > RECORD_CAP || is_dataless(&p) {
        return None;
    }
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let f = o.open(&p).ok()?;
    let fm = f.metadata().ok()?;
    if !fm.is_file() || !same_ident(&m, &fm) {
        return None;
    }
    let mut buf = Vec::new();
    f.take(RECORD_CAP + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > RECORD_CAP {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}

#[cfg(unix)]
fn same_ident(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_ident(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.len() == b.len() // not measured on Windows: no stable file id in std; the lstat type check above still holds
}

/// Head ruling 2026-11-25 (the ONE READING, approved): inside a cloud root the product touches only the folder the owner
/// named (each spelling) and the Desktop itself (its parent - to refuse an evicted Desktop and to tell no-desktop): one
/// lstat of each, a readlink of a link at the owner's place, one O_NOFOLLOW open of the found folder - each AT MOST ONCE
/// PER PROCESS. Every later question in the same process is answered from these tables; nothing inside the folder is
/// opened, listed or walked. A folder the product itself makes is forgotten (its cached "absent" is void).
#[derive(Default)]
struct Probes {
    lstat: std::collections::HashMap<PathBuf, Option<std::fs::Metadata>>,
    readlink: std::collections::HashMap<PathBuf, Option<PathBuf>>,
    stored: std::collections::HashMap<PathBuf, Option<PathBuf>>,
}

static PROBES: std::sync::Mutex<Option<Probes>> = std::sync::Mutex::new(None);

fn with_probes<T>(f: impl FnOnce(&mut Probes) -> T) -> T {
    let mut g = PROBES.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Probes::default))
}

#[cfg(test)]
static PROBE_CALLS: std::sync::Mutex<Vec<(&'static str, PathBuf)>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn note_call(kind: &'static str, p: &Path) {
    PROBE_CALLS.lock().unwrap_or_else(|e| e.into_inner()).push((kind, p.to_path_buf()));
}

#[cfg(not(test))]
fn note_call(_kind: &'static str, _p: &Path) {}

fn lstat_once(p: &Path) -> Option<std::fs::Metadata> {
    let k = normal(p);
    with_probes(|t| {
        t.lstat
            .entry(k.clone())
            .or_insert_with(|| {
                note_call("lstat", &k);
                std::fs::symlink_metadata(&k).ok()
            })
            .clone()
    })
}

fn readlink_once(p: &Path) -> Option<PathBuf> {
    let k = normal(p);
    with_probes(|t| {
        t.readlink
            .entry(k.clone())
            .or_insert_with(|| {
                note_call("readlink", &k);
                std::fs::read_link(&k).ok()
            })
            .clone()
    })
}

/// The ONE open of the found folder (macOS F_GETPATH, Windows canonicalize) - at most once per process.
fn kernel_path_once(p: &Path) -> Option<PathBuf> {
    let k = normal(p);
    with_probes(|t| {
        t.stored
            .entry(k.clone())
            .or_insert_with(|| {
                note_call("open", &k);
                kernel_path(&k)
            })
            .clone()
    })
}

fn forget(p: &Path) {
    let k = normal(p);
    with_probes(|t| {
        t.lstat.remove(&k);
        t.readlink.remove(&k);
        t.stored.remove(&k);
    });
}

/// Identity of an existing path, a link followed once to its target (the target is outside these tables).
fn follow_once(p: &Path) -> Option<std::fs::Metadata> {
    let m = lstat_once(p)?;
    if m.file_type().is_symlink() {
        let t = readlink_once(p)?;
        let tgt = normal(&p.parent().map(|d| d.join(&t)).unwrap_or(t));
        return std::fs::metadata(tgt).ok();
    }
    Some(m)
}

/// The Desktop itself: one lstat per process; a linked Desktop is followed once to its target.
fn is_dir_once(d: &Path) -> bool {
    follow_once(d).map(|m| m.is_dir()).unwrap_or(false)
}

/// FIX 1 H2 (gemini r1 major 4 (2)): a recorded path is used only when it can BE a work folder - absolute, not a root, not
/// a home, not the Desktop itself, not an existing non-folder (a regular file, a link: never followed here); inside a cloud
/// root only the folder the owner named. Absent is allowed (readers do not stat it).
fn usable_record_path(p: &Path, desktop: &Path, homes: &[PathBuf]) -> bool {
    if !p.is_absolute() || p.parent().is_none() {
        return false;
    }
    let same = |a: &Path, b: &Path| under(a, b) && under(b, a);
    if homes.iter().any(|h| same(p, h)) || same(p, desktop) {
        return false;
    }
    if cloud_root(p, homes).is_some() {
        let named = p.parent().map(|d| same(d, desktop)).unwrap_or(false)
            && p.file_name()
                .map(|n| {
                    let n = n.to_string_lossy().to_lowercase();
                    std::iter::once(OWNER_NAME).chain(LEGACY_NAMES.iter().copied()).any(|o| o.to_lowercase() == n)
                })
                .unwrap_or(false);
        if !named {
            return false;
        }
    }
    match lstat_once(p) {
        Some(m) => m.file_type().is_dir() && !dataless_meta(&m),
        None => true,
    }
}

fn read_record(state: &Path, desktop: &Path) -> Option<PathBuf> {
    let v = read_record_value(state)?;
    let p = PathBuf::from(v.get("path")?.as_str()?);
    usable_record_path(&p, desktop, &homes(desktop)).then_some(p)
}

fn record_made_by_product(state: &Path, desktop: &Path) -> Option<(PathBuf, bool)> {
    let v = read_record_value(state)?;
    let p = PathBuf::from(v.get("path")?.as_str()?);
    if !usable_record_path(&p, desktop, &homes(desktop)) {
        return None;
    }
    Some((p, v.get("created_by_product").and_then(Value::as_bool).unwrap_or(false)))
}

/// What sits at the owner's named place - lstat only (FIX 1 H1): the ONE place in a cloud root the product touches on its
/// own; never listed, never opened here. A link counts only when its target, checked by `cloud_boundary` BEFORE anything
/// follows it, lies outside every cloud root and is a folder.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Owner {
    Dir,
    LinkOk,
    LinkRefused,
    Other,
    Absent,
}

fn owner_folder(p: &Path, homes: &[PathBuf]) -> Owner {
    let Some(m) = lstat_once(p) else {
        return Owner::Absent;
    };
    if m.file_type().is_dir() {
        return Owner::Dir;
    }
    if m.file_type().is_symlink() {
        let Some(t) = readlink_once(p) else {
            return Owner::LinkRefused;
        };
        let tgt = normal(&p.parent().map(|d| d.join(&t)).unwrap_or(t));
        if cloud_root(&tgt, homes).is_some() || cloud_boundary(&tgt, homes).is_some() {
            return Owner::LinkRefused;
        }
        return if tgt.is_dir() { Owner::LinkOk } else { Owner::Other };
    }
    Owner::Other
}

/// `(path, source)` - the work folder every reader uses.
pub fn resolve(cys_root_env: Option<&str>, desktop: &Path, state: &Path) -> (PathBuf, &'static str) {
    if let Some(p) = cys_root(cys_root_env) {
        return (p, "env:CYS_ROOT");
    }
    if let Some(p) = read_record(state, desktop) {
        return (p, "recorded");
    }
    let hs = homes(desktop);
    for name in std::iter::once(OWNER_NAME).chain(LEGACY_NAMES.iter().copied()) {
        let p = desktop.join(name);
        if matches!(owner_folder(&p, &hs), Owner::Dir | Owner::LinkOk) {
            return (p, "found");
        }
    }
    (desktop.join(OWNER_NAME), "default")
}

/// The live resolver: `CYS_ROOT`, `crate::lane::state_dir()`, the OS Desktop.
pub fn resolve_live() -> PathBuf {
    let env = std::env::var("CYS_ROOT").ok();
    resolve(env.as_deref(), &desktop_dir_live(), &crate::lane::state_dir()).0
}

#[cfg(target_os = "macos")]
fn kernel_path(path: &Path) -> Option<PathBuf> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: a plain open(2) of a directory for reading - never through a link (O_NOFOLLOW, FIX 1 H1); the fd is closed
    // below on every path.
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes into buf.
    let rc = unsafe { libc::fcntl(fd, libc::F_GETPATH, buf.as_mut_ptr()) };
    // SAFETY: fd is ours and open.
    unsafe { libc::close(fd) };
    if rc < 0 {
        return None;
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    buf.truncate(end);
    (!buf.is_empty()).then(|| PathBuf::from(std::ffi::OsString::from_vec(buf)))
}

/// macOS `SF_DATALESS`: the content is in the cloud, not on this disk. Unreadable flags count as evicted (never opened).
#[cfg(target_os = "macos")]
fn is_dataless(p: &Path) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    std::fs::symlink_metadata(p).map(|m| m.st_flags() & SF_DATALESS != 0).unwrap_or(true)
}

#[cfg(not(target_os = "macos"))]
fn is_dataless(_p: &Path) -> bool {
    false
}

/// `is_dataless` from metadata already in hand (no second lstat).
#[cfg(target_os = "macos")]
fn dataless_meta(m: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    m.st_flags() & SF_DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn dataless_meta(_m: &std::fs::Metadata) -> bool {
    false
}

#[cfg(windows)]
fn kernel_path(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn kernel_path(_path: &Path) -> Option<PathBuf> {
    None
}

/// The last component of an existing folder as it is STORED on disk. Only a spelling of the SAME name is taken (case).
/// FIX 1 H1: the parent (the Desktop - a cloud root) is NEVER listed; a link is never followed (it keeps the name asked
/// for); an evicted folder or parent is never opened. Where the kernel cannot give the stored spelling, the name asked for
/// is kept - both name the same folder.
fn stored_name(path: &Path) -> String {
    let base = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let m = match lstat_once(path) {
        Some(m) if m.file_type().is_dir() => m,
        _ => return base, // a link (never followed), a file, or gone
    };
    let parent_evicted = normal(path).parent().map(|d| lstat_once(d).map(|pm| dataless_meta(&pm)).unwrap_or(true));
    if dataless_meta(&m) || parent_evicted.unwrap_or(false) {
        return base; // an evicted folder (or its parent) is never opened - lane rule: no dataless open
    }
    if let Some(got) = kernel_path_once(path) {
        if let Some(n) = got.file_name().map(|s| s.to_string_lossy().into_owned()) {
            if n.to_lowercase() == base.to_lowercase() {
                return n;
            }
        }
    }
    base
}

#[cfg(unix)]
fn same_file(_a: &Path, _b: &Path, am: &std::fs::Metadata, bm: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    am.dev() == bm.dev() && am.ino() == bm.ino()
}

#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path, _am: &std::fs::Metadata, _bm: &std::fs::Metadata) -> bool {
    match (kernel_path_once(a), kernel_path_once(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Identity, links followed - both paths from the per-process tables (the owner's folder is never stat'ed twice).
fn same_folder(a: &Path, b: &Path) -> bool {
    match (follow_once(a), follow_once(b)) {
        (Some(am), Some(bm)) => same_file(a, b, &am, &bm),
        (None, None) => a == b,
        _ => false,
    }
}

/// OBSERVATION ONLY (owner rule 2026-09-30): is the folder synced by iCloud? Reads one Finder setting; changes none.
pub fn cloud_state_live(path: Option<&Path>, home: &Path) -> Value {
    let Some(path) = path else {
        return json!({"verdict": "not-checked", "why": "no folder"});
    };
    let Ok(rel) = path.strip_prefix(home) else {
        return json!({"verdict": "none", "why": "not under the home folder"});
    };
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    if cfg!(target_os = "macos") {
        if rel.starts_with("Library/Mobile Documents") {
            return json!({"verdict": "icloud", "why": "inside iCloud Drive (Library/Mobile Documents)"});
        }
        if rel.starts_with("Library/CloudStorage") {
            return json!({"verdict": "cloud-folder", "why": "inside a File Provider cloud folder (Library/CloudStorage)"});
        }
        let key = match first.as_str() {
            "Desktop" => "FXICloudDriveDesktop",
            "Documents" => "FXICloudDriveDocuments",
            _ => return json!({"verdict": "none", "why": "not under Desktop, Documents or a cloud folder"}),
        };
        return match std::process::Command::new("defaults").args(["read", "com.apple.finder", key]).output() {
            Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "1" => {
                json!({"verdict": "icloud", "why": format!("Desktop & Documents are in iCloud Drive (com.apple.finder {key} = 1)")})
            }
            Ok(o) if o.status.success() => json!({"verdict": "none", "why": format!("com.apple.finder {key} = 0")}),
            Ok(o) if String::from_utf8_lossy(&o.stderr).contains("does not exist") => {
                json!({"verdict": "none", "why": format!("com.apple.finder {key} is not set")})
            }
            Ok(o) => json!({"verdict": "not-checked", "why": format!("defaults read gave {:?}", o.status.code())}),
            Err(e) => json!({"verdict": "not-checked", "why": format!("defaults: {e}")}),
        };
    }
    if cfg!(windows) {
        for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Ok(root) = std::env::var(var) {
                if !root.is_empty() && path.starts_with(&root) {
                    return json!({"verdict": "onedrive", "why": format!("inside %{var}% (not measured on a Windows machine)")});
                }
            }
        }
        return json!({"verdict": "none", "why": "not inside a OneDrive folder (not measured on a Windows machine)"});
    }
    json!({"verdict": "not-checked", "why": "no cloud check on this platform"})
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}.{}.{}.tmp",
        path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(text.as_bytes())?;
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn set(rec: &mut Value, path: Option<&Path>, st: &str, source: &str, made: bool) {
    rec["path"] = path.map(|p| json!(p.to_string_lossy())).unwrap_or(Value::Null);
    rec["state"] = json!(st);
    rec["source"] = json!(source);
    rec["created_by_product"] = json!(made);
}

/// First start. Returns the record it wrote to `<state>/home.json` (same keys as javis_home.py `ensure`).
pub fn ensure(
    cys_root_env: Option<&str>,
    desktop: &Path,
    state: &Path,
    now_iso: &str,
    cloud: &dyn Fn(Option<&Path>) -> Value,
) -> Value {
    let prev = record_made_by_product(state, desktop);
    let mut rec = json!({"v": 1, "name_asked": OWNER_NAME, "time": now_iso, "platform": std::env::consts::OS});
    let mut final_path: Option<PathBuf> = None;
    let hs = homes(desktop);
    if let Some(p) = cys_root(cys_root_env) {
        set(&mut rec, Some(p.as_path()), "override", "env:CYS_ROOT", false);
        final_path = Some(p);
    } else if !is_dir_once(desktop) {
        set(&mut rec, None, "no-desktop", "none", false);
        rec["desktop"] = json!(desktop.to_string_lossy());
    } else {
        let names: Vec<&str> = std::iter::once(OWNER_NAME).chain(LEGACY_NAMES.iter().copied()).collect();
        let kinds: Vec<Owner> = names.iter().map(|n| owner_folder(&desktop.join(n), &hs)).collect();
        let found: Vec<(&str, Owner)> =
            names.iter().copied().zip(kinds.iter().copied()).filter(|(_, k)| matches!(k, Owner::Dir | Owner::LinkOk)).collect();
        // dev/ino by lstat; a CHECKED link (LinkOk) by its target - nothing else is followed
        let ident = |n: &str, k: Owner| -> Option<std::fs::Metadata> {
            let p = desktop.join(n);
            if k == Owner::LinkOk {
                follow_once(&p)
            } else {
                lstat_once(&p)
            }
        };
        if let Some((first_name, first_kind)) = found.first().copied() {
            let first = desktop.join(first_name);
            let others: Vec<&str> = match ident(first_name, first_kind) {
                Some(fm) => found[1..]
                    .iter()
                    .filter(|(n, k)| ident(n, *k).map(|m| !same_ident(&m, &fm)).unwrap_or(false))
                    .map(|(n, _)| *n)
                    .collect(),
                None => vec![],
            };
            let path = desktop.join(stored_name(&first));
            let made_before = prev.as_ref().map(|(p, made)| *made && same_folder(p, &path)).unwrap_or(false);
            set(&mut rec, Some(path.as_path()), "exists", "found", made_before);
            if !others.is_empty() {
                rec["two_spellings"] = json!(true);
                rec["other_spellings"] = json!(others);
            }
            final_path = Some(path);
        } else {
            let target = desktop.join(OWNER_NAME);
            if kinds[0] == Owner::LinkRefused {
                set(&mut rec, None, "blocked-by-link", "none", false);
                rec["error"] = json!(format!(
                    "{} is a link into a cloud root (or to no folder); it is not followed and left untouched - owner rule 2026-10-27",
                    target.display()
                ));
            } else if kinds[0] != Owner::Absent {
                set(&mut rec, None, "blocked-by-file", "none", false);
                rec["error"] = json!(format!("{} exists and is not a folder; it is left untouched", target.display()));
            } else {
                match std::fs::create_dir(&target) {
                    Ok(()) => {
                        for n in &names {
                            forget(&desktop.join(n)); // the cached "absent" is void: the product made it
                        }
                        set(&mut rec, Some(target.as_path()), "made", "made", true);
                        final_path = Some(target);
                    }
                    Err(e) => {
                        set(&mut rec, None, "not-made", "none", false);
                        rec["error"] = json!(e.to_string());
                    }
                }
            }
        }
    }
    rec["cloud"] = cloud(final_path.as_deref());
    let text = serde_json::to_string_pretty(&rec).unwrap_or_default() + "\n";
    if let Err(e) = write_atomic(&state.join(RECORD), &text) {
        rec["record_error"] = json!(e.to_string());
    }
    rec
}

/// `cys init-pack`'s step: the live Desktop, `CYS_ROOT`, `crate::lane::state_dir()`, the live cloud observation.
pub fn ensure_live() -> Value {
    let env = std::env::var("CYS_ROOT").ok();
    let home = crate::home_dir();
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%z").to_string();
    ensure(env.as_deref(), &desktop_dir_live(), &crate::lane::state_dir(), &now, &|p| cloud_state_live(p, &home))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: &str = include_str!("../cysjavis-pack/bin/tests/fixtures/home_folder_cases.json");

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!(
            "wf-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }

    fn case_insensitive(dir: &Path) -> bool {
        let p = dir.join("CaseProbe");
        std::fs::create_dir(&p).unwrap();
        let ci = dir.join("caseprobe").is_dir();
        std::fs::remove_dir(&p).unwrap();
        ci
    }

    fn sub(s: &str, d: &Path, t: &Path) -> String {
        // <H> = the temporary home, always <T>/home in this harness (the Python harness says the same)
        s.replace("<D>", &d.to_string_lossy())
            .replace("<H>", &t.join("home").to_string_lossy())
            .replace("<T>", &t.to_string_lossy())
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> =
            std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// The shared case table: the same answers as javis_home.py, case by case.
    #[test]
    fn work_folder_case_table_matches_the_python_twin() {
        let table: Value = serde_json::from_str(CASES).unwrap();
        assert_eq!(table["owner_name"], OWNER_NAME);
        assert_eq!(table["legacy_names"], json!(LEGACY_NAMES));
        let mut ran = 0;
        for case in table["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let t = tmp(id);
            let fs = case["fs"].as_str().unwrap();
            if fs != "any" && (fs == "ci") != case_insensitive(&t.0) {
                continue;
            }
            let home = t.0.join("home");
            let desk = home.join("Desktop");
            let state = t.0.join("state");
            std::fs::create_dir_all(&home).unwrap();
            std::fs::create_dir_all(&state).unwrap();
            if case["desktop"].as_bool().unwrap() {
                std::fs::create_dir_all(&desk).unwrap();
            }
            for d in case["extra_dirs"].as_array().unwrap() {
                std::fs::create_dir_all(t.0.join(d.as_str().unwrap())).unwrap();
            }
            for d in case["dirs"].as_array().unwrap() {
                std::fs::create_dir_all(desk.join(d.as_str().unwrap())).unwrap();
            }
            for f in case["files"].as_array().unwrap() {
                std::fs::write(desk.join(f.as_str().unwrap()), "x").unwrap();
            }
            for (name, target) in case["links"].as_object().unwrap() {
                #[cfg(unix)]
                std::os::unix::fs::symlink(sub(target.as_str().unwrap(), &desk, &t.0), desk.join(name)).unwrap();
                #[cfg(windows)]
                std::os::windows::fs::symlink_dir(sub(target.as_str().unwrap(), &desk, &t.0), desk.join(name)).unwrap();
            }
            match &case["recorded"] {
                Value::Null => {}
                Value::String(s) => std::fs::write(state.join(RECORD), s).unwrap(),
                rec => std::fs::write(
                    state.join(RECORD),
                    json!({"v": 1, "path": sub(rec["path"].as_str().unwrap(), &desk, &t.0)}).to_string(),
                )
                .unwrap(),
            }
            let env = case["env"].get("CYS_ROOT").and_then(Value::as_str).map(|s| sub(s, &desk, &t.0));
            let (path, source) = resolve(env.as_deref(), &desk, &state);
            let want = &case["resolve"];
            assert_eq!(path.to_string_lossy(), sub(want["path"].as_str().unwrap(), &desk, &t.0), "{id} resolve");
            assert_eq!(source, want["source"].as_str().unwrap(), "{id} source");
            let rec = ensure(env.as_deref(), &desk, &state, "2026-11-24T00:00:00+0900", &|_| json!({"verdict": "not-checked"}));
            let want = &case["ensure"];
            let want_path = want["path"].as_str().map(|s| sub(s, &desk, &t.0));
            assert_eq!(rec["path"].as_str().map(str::to_string), want_path, "{id} ensure path");
            assert_eq!(rec["state"], want["state"], "{id} ensure state");
            assert_eq!(rec["created_by_product"], want["created"], "{id} created");
            if want.get("two_spellings").and_then(Value::as_bool) == Some(true) {
                assert_eq!(rec["two_spellings"], json!(true), "{id} two spellings");
            }
            match want["after"].as_array() {
                None => assert!(!desk.exists(), "{id}: the Desktop is never made"),
                Some(after) => {
                    let mut w: Vec<String> = after.iter().map(|v| v.as_str().unwrap().to_string()).collect();
                    w.sort();
                    assert_eq!(names(&desk), w, "{id} names after");
                }
            }
            let saved: Value = serde_json::from_str(&std::fs::read_to_string(state.join(RECORD)).unwrap()).unwrap();
            assert_eq!(saved["path"], rec["path"], "{id} record");
            assert_eq!(saved["name_asked"], OWNER_NAME);
            ran += 1;
        }
        assert!(ran >= 11, "cases run: {ran}");
    }

    #[test]
    fn work_folder_second_ensure_keeps_created_by_product() {
        let t = tmp("again");
        let desk = t.0.join("Desktop");
        let state = t.0.join("state");
        std::fs::create_dir_all(&desk).unwrap();
        let stub = |_: Option<&Path>| json!({"verdict": "not-checked"});
        let first = ensure(None, &desk, &state, "t1", &stub);
        assert_eq!(first["created_by_product"], json!(true));
        let second = ensure(None, &desk, &state, "t2", &stub);
        assert_eq!(second["state"], json!("exists"));
        assert_eq!(second["created_by_product"], json!(true));
        let left: Vec<String> = names(&state).into_iter().filter(|n| n != RECORD).collect();
        assert!(left.is_empty(), "no temporary file left: {left:?}");
    }

    /// Head ruling 2026-11-25 (the ONE READING): in one process the owner's folder (each spelling) and the Desktop are
    /// lstat'ed ONCE and the found folder opened ONCE, however often resolve / ensure / the record ask - and nothing else
    /// under the Desktop is probed. (The made-folder case - its cached "absent" forgotten - is
    /// work_folder_second_ensure_keeps_created_by_product above.)
    #[test]
    fn work_folder_cloud_paths_touched_once_per_process() {
        let t = tmp("once");
        let desk = t.0.join("Desktop");
        let state = t.0.join("state");
        let owner = desk.join(OWNER_NAME);
        std::fs::create_dir_all(&owner).unwrap();
        let stub = |_: Option<&Path>| json!({"verdict": "not-checked"});
        for round in 0..2 {
            let _ = resolve(None, &desk, &state);
            let rec = ensure(None, &desk, &state, "t", &stub);
            assert_eq!(rec["state"], json!("exists"), "round {round}: {rec}");
            let _ = resolve(None, &desk, &state);
        }
        let root = normal(&t.0);
        let calls: Vec<(&str, PathBuf)> = PROBE_CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, p)| p.starts_with(&root))
            .cloned()
            .collect();
        let count = |kind: &str, p: &Path| calls.iter().filter(|(k, q)| *k == kind && *q == normal(p)).count();
        assert_eq!(count("lstat", &owner), 1, "{calls:?}");
        assert_eq!(count("lstat", &desk), 1, "{calls:?}");
        assert_eq!(count("open", &owner), 1, "{calls:?}");
        let mut allowed = vec![normal(&owner), normal(&desk)];
        for n in LEGACY_NAMES {
            assert!(count("lstat", &desk.join(n)) <= 1, "{calls:?}");
            allowed.push(normal(&desk.join(n)));
        }
        assert!(calls.iter().all(|(k, p)| *k != "readlink" && allowed.contains(p)), "{calls:?}");
    }

    /// FIX 1 H2 (codex-2 H-M2, gemini r1 major 4 (1)): the record is read as a regular file only - a FIFO, a link or a file
    /// past the byte cap is "no record", at once, for `resolve` AND `ensure` (cys init-pack); a small regular record is used.
    #[cfg(unix)]
    #[test]
    fn work_folder_record_read_never_blocks_follows_or_swallows() {
        use std::os::unix::fs::OpenOptionsExt;
        let t = tmp("rec");
        let desk = t.0.join("home").join("Desktop");
        let state = t.0.join("state");
        std::fs::create_dir_all(desk.join("cysjavis")).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let rec = state.join(RECORD);
        let elsewhere = t.0.join("x");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let fifo = |p: &Path| {
            let c = std::ffi::CString::new(p.to_string_lossy().as_bytes()).unwrap();
            // SAFETY: mkfifo on a NUL-terminated path in a temporary folder of this test.
            assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        };
        let within = |what: &str, f: Box<dyn FnOnce() -> String + Send>| -> String {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(f());
            });
            match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(v) => v,
                Err(_) => {
                    // release the blocked reader so the test binary can go on, then fail
                    let _ = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&rec);
                    panic!("{what} blocked on a FIFO record");
                }
            }
        };
        fifo(&rec);
        let (d2, s2) = (desk.clone(), state.clone());
        let got = within("resolve", Box::new(move || format!("{:?}", resolve(None, &d2, &s2))));
        assert_eq!(got, format!("{:?}", (desk.join("cysjavis"), "found")));
        let (d3, s3) = (desk.clone(), state.clone());
        let st = within("ensure", Box::new(move || ensure(None, &d3, &s3, "t", &|_| json!({"verdict": "not-checked"}))["state"].to_string()));
        assert_eq!(st, "\"exists\"");
        std::fs::remove_file(&rec).unwrap();
        let other = t.0.join("other.json");
        std::fs::write(&other, json!({"v": 1, "path": elsewhere.to_string_lossy()}).to_string()).unwrap();
        std::os::unix::fs::symlink(&other, &rec).unwrap();
        assert_eq!(resolve(None, &desk, &state).1, "found", "a linked record is not followed");
        std::fs::remove_file(&rec).unwrap();
        let pad = "x".repeat(2 << 20);
        std::fs::write(&rec, json!({"v": 1, "path": elsewhere.to_string_lossy(), "pad": pad}).to_string()).unwrap();
        assert_eq!(resolve(None, &desk, &state).1, "found", "a record past the byte cap is not read");
        std::fs::write(&rec, json!({"v": 1, "path": elsewhere.to_string_lossy()}).to_string()).unwrap();
        assert_eq!(resolve(None, &desk, &state), (elsewhere.clone(), "recorded"), "control: a small regular record is used");
    }
}
