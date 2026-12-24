// Signature verification remains in Update::download. The caller keeps the
// same capture, progress, error and handoff sequence on all three platforms.
#![cfg(target_os = "macos")]
use cys::app_bundle::{self as bundle, VerifySpec};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) struct Checked {
    pub version: String,
    plugin: tauri_plugin_updater::Update,
}

pub(super) fn begin() -> Result<tokio::sync::MutexGuard<'static, ()>, String> {
    static SESSION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    SESSION.try_lock().map_err(|_| "업데이트가 이미 진행 중입니다.".to_owned())
}

impl Checked {
    pub fn new(plugin: tauri_plugin_updater::Update) -> Self {
        Self { version: plugin.version.clone(), plugin }
    }

    pub async fn download_and_install<C: FnMut(usize, Option<u64>), D: FnOnce()>(
        &self, progress: C, done: D,
    ) -> Result<(), String> {
        let bytes = self.plugin.download(progress, done).await.map_err(|e| e.to_string())?;
        let to = self.version.clone();
        tokio::task::spawn_blocking(move || install(&bytes, &to)).await.map_err(|e| e.to_string())?
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Backup {
    to: String,
    dest: PathBuf,
    old: PathBuf,
    identity: (u64, u64),
    installed: (u64, u64),
    admin: bool,
    confirmed: bool,
}

fn receipt() -> PathBuf {
    super::update_attempt_path().with_file_name(".mac-update-backup.json")
}

fn identity(p: &Path) -> Option<(u64, u64)> {
    let m = p.symlink_metadata().ok()?;
    m.is_dir().then(|| (m.dev(), m.ino()))
}

fn read_backup() -> Option<Backup> {
    let path = receipt();
    let m = path.symlink_metadata().ok()?;
    if !m.is_file() || m.len() > 8192 { return None; }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn record(b: &Backup) -> Result<(), String> {
    cys::pack::write_atomic_durable(&receipt(), &serde_json::to_vec(b).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn same_copy(b: &Backup, dest: &Path) -> bool {
    b.dest == dest && identity(dest) == Some(b.installed) && identity(&b.old) == Some(b.identity)
        && b.identity != b.installed && b.old.canonicalize().ok().as_ref() == Some(&b.old)
}

fn idle(path: &Path) -> bool {
    Command::new("/usr/sbin/lsof").args(["-nP", "+D"]).arg(path).output()
        .is_ok_and(|o| o.status.code() == Some(1) && o.stdout.is_empty() && o.stderr.is_empty())
}

fn owned_location(b: &Backup) -> bool {
    let Some(parent) = b.dest.parent() else { return false };
    let Ok(rel) = b.old.strip_prefix(parent) else { return false };
    let Some(name) = rel.to_str() else { return false };
    if b.admin {
        let Some(tag) = name.strip_prefix(".cys-update.").and_then(|s| s.strip_suffix("/previous.app")) else { return false };
        return b.dest == Path::new("/Applications/cys.app") && tag.len() == 8 && tag.bytes().all(|c| c.is_ascii_alphanumeric());
    }
    let pid = name.strip_prefix(".cys.app.staging-").and_then(|s| s.strip_suffix("/cys.app"))
        .or_else(|| name.strip_prefix("cys.app.previous-"));
    pid.is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
}

// Called by the newly launched app, never by the process doing the swap.
pub(super) fn confirmed_launch(app: &tauri::AppHandle, dest: &Path) {
    let Ok(canonical) = dest.canonicalize() else { return };
    let dest = canonical.as_path();
    let Some(mut b) = read_backup() else { return };
    if b.to != env!("CARGO_PKG_VERSION") || !owned_location(&b) || !same_copy(&b, dest)
        || !bundle::verify(dest, &VerifySpec::release()).is_empty() { return; }
    if !b.confirmed {
        let Ok(size) = Command::new("/usr/bin/du").arg("-sk").arg(&b.old).output() else { return };
        if !size.status.success() { return; }
        let Some(kib) = String::from_utf8_lossy(&size.stdout).split_whitespace().next().and_then(|n| n.parse::<u64>().ok()) else { return };
        b.confirmed = true;
        if record(&b).is_err() { return; }
        if b.admin {
            super::push_onboard_notice(app, "update-backup", format!(
                "이전 앱 사본({:.1} MiB)을 {}에 보관했습니다. 사용 중이 아니면 다음 관리자 승인 업데이트 때 정리됩니다. 직접 지워도 됩니다.",
                kib as f64 / 1024.0, b.old.display()));
        }
    }
    if !b.admin && idle(&b.old) && same_copy(&b, dest)
        && bundle::verify(&b.old, &VerifySpec::release()).is_empty() && fs::remove_dir_all(&b.old).is_ok() {
        if b.old.file_name() == Some(std::ffi::OsStr::new("cys.app")) {
            if let Some(dir) = b.old.parent() { let _ = fs::remove_dir(dir); }
        }
        let _ = fs::remove_file(receipt());
    }
}

fn install(bytes: &[u8], to: &str) -> Result<(), String> {
    static INSTALL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = INSTALL.try_lock().map_err(|_| "업데이트가 이미 진행 중입니다.")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dest = bundle::enclosing_bundle(&exe).ok_or("앱 폴더를 찾을 수 없습니다.")?;
    let dest = dest.canonicalize().map_err(|e| e.to_string())?;
    let old_id = identity(&dest).ok_or("설치된 앱을 확인할 수 없습니다.")?;
    let mut name = bundle::staging_dir_for(&dest).into_os_string();
    name.push(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos().to_string());
    let stage = PathBuf::from(name);
    let (lease, admin) = match bundle::stage_mac_update(bytes, &stage) {
        Ok(new) => (new, false),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && dest == Path::new("/Applications/cys.app") => {
            let scratch = std::env::temp_dir().join(stage.file_name().unwrap());
            (bundle::stage_mac_update(bytes, &scratch).map_err(|e| e.to_string())?, true)
        }
        Err(e) => return Err(e.to_string()),
    };
    let new = lease.path.as_path();
    let spec = VerifySpec::release();
    let defects = bundle::verify(new, &spec);
    if !defects.is_empty() { return Err(bundle::describe_defects(&defects)); }
    if identity(&dest) != Some(old_id) { return Err("설치된 앱이 바뀌었습니다.".into()); }
    let old = if admin {
        elevated(new, old_id)?
    } else {
        bundle::install_bundle_atomically_verifying(new, &dest, &spec, &spec)
            .map_err(|e| e.describe())?.previous.ok_or("이전 사본을 확인할 수 없습니다.")?
    };
    let installed = identity(&dest).ok_or("새 앱을 확인할 수 없습니다.")?;
    let b = Backup { to: to.to_owned(), dest, old, identity: old_id, installed, admin, confirmed: false };
    if !same_copy(&b, &b.dest) { return Err(format!("이전 사본 위치를 확인하세요: {}", b.old.display())); }
    record(&b).map_err(|e| format!("앱 교체 후 이전 사본 위치를 기록하지 못했습니다: {} ({e})", b.old.display()))
}

// No elevated command accepts a destination or executable from an update.
// The privileged copy is private until it passes the publisher and structure checks.
fn elevated(source: &Path, old: (u64, u64)) -> Result<PathBuf, String> {
    let dest = Path::new("/Applications/cys.app");
    let prior = read_backup().filter(|b| b.admin && b.confirmed && owned_location(b)
        && same_copy(b, dest) && bundle::verify(dest, &VerifySpec::release()).is_empty());
    let cleanup = prior.map(|b| format!(r#"
prior={}
parent=${{prior%/*}}
if [ ! -L "$parent" ] && [ ! -L "$prior" ] &&
   [ "$(/usr/bin/stat -f '%u:%Lp' "$parent")" = 0:755 ] &&
   [ "$(/usr/bin/stat -f '%d:%i' "$prior")" = '{}:{}' ] &&
   [ "$(/bin/cat "$parent/original")" = '{}:{}' ] && check "$prior"; then
    busy=0
    /usr/sbin/lsof -nP +D "$prior" >"$work/users" 2>&1 || busy=$?
    if [ "$busy" = 1 ] && [ ! -s "$work/users" ]; then
        /bin/rm -R "$prior" || exit 75
        /bin/rm "$parent/original" || exit 75
        /bin/rmdir "$parent" || exit 75
    fi
fi
"#, super::sh_squote(b.old.to_str().unwrap()), b.identity.0, b.identity.1, b.identity.0, b.identity.1)).unwrap_or_default();
    let script = format!(r#"set -eu
dest=/Applications/cys.app
[ ! -L "$dest" ] && [ "$(/usr/bin/stat -f '%d:%i' "$dest")" = '{dev}:{ino}' ] || exit 70
work=$(/usr/bin/mktemp -d /Applications/.cys-update.XXXXXXXX)
next="$work/new.app"
parked="$work/previous.app"
discard_scratch() {{
    [ -e "$parked" ] || [ -L "$parked" ] || {{
        [ ! -e "$next" ] || /bin/rm -R "$next" || :
        [ ! -f "$work/original" ] || /bin/rm "$work/original" || :
        /bin/rmdir "$work" || :
    }}
}}
trap discard_scratch EXIT
check() {{
  /usr/bin/codesign --verify --deep --strict -R='anchor apple generic and identifier "com.cysjavis.terminal" and certificate leaf[subject.OU] = "Q43YA2NMF9"' "$1" || return 1
  for f in MacOS/cys-app MacOS/cys MacOS/cysd Resources/runtime/python/bin/python3; do
    [ -s "$1/Contents/$f" ] && [ -x "$1/Contents/$f" ] || return 1
  done
  [ -s "$1/Contents/Resources/pack.tar.gz" ] && [ -s "$1/Contents/Resources/pack-manifest.json" ]
}}
seat() {{ move_once "$1" "$2"; }}
/usr/bin/ditto {src} "$next"
[ ! -L "$next" ] && check "$next" || exit 70
echo '{dev}:{ino}' >"$work/original"
/bin/chmod 755 "$work"
{swap}
(:; {cleanup}
) || echo "previous backup cleanup deferred" >&2
if [ -f "$work/users" ]; then /bin/rm "$work/users" || :; fi
printf '%s' "$parked"
"#, dev=old.0, ino=old.1, src=super::sh_squote(source.to_str().ok_or("잘못된 임시 경로")?),
        swap=include_str!("mac_swap.sh"));
    let arg = format!("do shell script {} with administrator privileges", super::applescript_str(&script));
    let out = Command::new("/usr/bin/osascript").args(["-e", &arg]).output().map_err(|e| e.to_string())?;
    if !out.stderr.is_empty() { eprintln!("[cys-app] {}", String::from_utf8_lossy(&out.stderr)); }
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).into_owned()); }
    Ok(PathBuf::from(String::from_utf8(out.stdout).map_err(|e| e.to_string())?.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_update_is_rejected_until_the_session_guard_drops() {
        let first = begin().unwrap();
        assert!(begin().is_err());
        drop(first);
        assert!(begin().is_ok());
    }

    #[test]
    fn cleanup_only_recognizes_the_typed_previous_location() {
        let mut b = Backup {
            dest: "/Applications/cys.app".into(),
            old: "/Applications/.cys-update.abcdefgh/previous.app".into(),
            admin: true, confirmed: true, to: "1".into(), identity: (1,2), installed: (1,3),
        };
        assert!(owned_location(&b));
        for path in [
            "/Applications/cys.app",
            "/Applications/.cys-update.abcdefgh/../previous.app",
            "/Applications/.cys-update.abcdefgh/previous.app/Contents",
            "/Applications/.cys-update.abcdefghX/previous.app",
            "/Applications/.cys-update.a;bcdefg/previous.app",
            "/tmp/.cys-update.abcdefgh/previous.app",
        ] {
            b.old = path.into();
            assert!(!owned_location(&b), "{path}");
        }
        b.admin = false;
        for path in ["/Applications/.cys.app.staging-123/cys.app", "/Applications/cys.app.previous-123"] {
            b.old = path.into();
            assert!(owned_location(&b));
        }
        b.old = "/Applications/.cys.app.staging-123/other.app".into();
        assert!(!owned_location(&b));
    }

    #[test]
    fn backup_identity_is_required_for_the_installed_and_parked_copies() {
        let dir = std::env::temp_dir().join(format!("receipt-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dest = dir.join("cys.app");
        let old = dir.join("cys.app.previous-42");
        fs::create_dir(&old).unwrap();
        fs::create_dir(&dest).unwrap();
        let mut b = Backup { dest: dest.clone(), old: old.canonicalize().unwrap(),
            admin: false, confirmed: false, to: "1".into(), identity: identity(&old).unwrap(),
            installed: identity(&dest).unwrap() };
        assert!(same_copy(&b, &dest));
        b.installed = b.identity;
        assert!(!same_copy(&b, &dest));
        b.installed = identity(&dest).unwrap();
        fs::rename(&old,dir.join("moved")).unwrap();
        fs::create_dir(&old).unwrap();
        assert!(!same_copy(&b, &dest));
        fs::remove_dir_all(dir).unwrap();
    }
}
