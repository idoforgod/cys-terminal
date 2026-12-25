//! 0157-CYSEXE, Windows: `cys.exe` beside the app is gone or empty (a virus scanner took it, or an installation broke off).
//! Then no pack, no seat and no button works, and all the user was told was "program not found".
//! Here the loss is seen, a good copy beside it is put back once, and if there is none the user gets the steps in plain words.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub(crate) const CYS: &str = "cys.exe";
/// Smaller is a torn copy: the floor of the installer and of cysd's start guard (`MIN_PROMOTABLE_BYTES`).
const FLOOR: u64 = 64 * 1024;

fn whole(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() >= FLOOR)
}

/// An installed Windows copy (`runtime\` lies beside the app, the rule of `windows_runtime_missing_for`) without a whole cys.exe.
pub(crate) fn gone(dir: &Path, os: &str) -> bool {
    os == "windows" && dir.join("runtime").is_dir() && !whole(&dir.join(CYS))
}

/// What a broken-off installation leaves beside it: `cys.new.exe`, `cys.prev<digits>.exe`; whole ones, newest first.
fn copies(dir: &Path) -> Vec<PathBuf> {
    let ours = |name: &str| {
        name == "cys.new.exe"
            || name.strip_prefix("cys.prev").and_then(|n| n.strip_suffix(".exe")).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(ours))
        .map(|e| e.path())
        .filter(|p| whole(p))
        .collect();
    found.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).and_then(|m| m.modified()).ok()));
    found
}

/// `None`: cys.exe is there, or was put back just now, or this is no installed Windows copy. Else what the user is told.
/// `tried` holds the one try of this run of the app. The copy is moved, not copied: it is used up, so this never goes round.
pub(crate) fn look(dir: &Path, os: &str, tried: &Mutex<bool>, is_this_version: impl Fn(&Path) -> bool) -> Option<String> {
    if !gone(dir, os) {
        return None;
    }
    let mut tried = tried.lock().unwrap_or_else(|e| e.into_inner());
    if !std::mem::replace(&mut *tried, true) {
        if let Some(good) = copies(dir).into_iter().find(|c| is_this_version(c)) {
            let _ = std::fs::rename(good, dir.join(CYS));
        }
    }
    gone(dir, os).then(|| words(dir)) // looked at again: a second caller may have waited for the first one's try
}

fn words(dir: &Path) -> String {
    format!(
        "자비스에 꼭 필요한 파일 cys.exe 가 없거나 비어 있습니다. 그래서 새 팩을 반영하지 못하고 좌석도 되살리지 못합니다.\n\
         백신이 이 파일을 잘못 알고 가져갔거나 설치가 중간에 끊겼을 수 있습니다. 설정과 대화 기록은 다른 폴더(%USERPROFILE%\\.cys)에 있어 아래 순서로 지워지지 않습니다.\n\
         폴더: {}\n\n\
         되살리는 순서:\n\
         \u{2003}1) Windows 보안 → 바이러스 및 위협 방지 → 보호 기록에서 cys.exe 가 적힌 항목을 찾습니다(다른 백신이면 그 백신의 검역소).\n\
         \u{2003}2) 있으면 그 항목의 '작업'에서 '복원'을 고릅니다. 다시 위협으로 나오면 '장치에서 허용'을 골라야 파일이 남습니다. \
         허용은 이 파일을 믿는다는 뜻이니 직접 결정하세요.\n\
         \u{2003}3) 항목이 없거나 복원되지 않으면 www.cysinsight.com 에서 설치 파일을 받아 다시 설치합니다. \
         설치 창에서는 \"Add/Reinstall components\" 를 고르고, \"Uninstall\" 로 시작하는 것은 고르지 마세요.\n\n\
         파일이 돌아오면 새 팩은 저절로 반영됩니다. 1분이 지나도 그대로면 업데이트 단추를 한 번 더 누르거나 앱을 닫고 다시 켜 주세요.",
        dir.display()
    )
}

/// Returns when the file is there twice in a row: a scanner may take it again at once.
pub(crate) fn wait_until_back(mut there: impl FnMut() -> bool, mut pause: impl FnMut()) {
    let mut seen = 0;
    while seen < 2 {
        pause();
        seen = if there() { seen + 1 } else { 0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// An installed Windows copy in a folder of its own: `runtime\` and a whole cys.exe.
    struct Installed(PathBuf);
    impl Installed {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cys-gone-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("runtime")).unwrap();
            let me = Self(dir);
            me.put(CYS, "0.15.6", FLOOR, 0);
            me
        }
        /// A file that begins with its version, `size` bytes long, `age` seconds old.
        fn put(&self, name: &str, version: &str, size: u64, age: u64) {
            let mut bytes = version.as_bytes().to_vec();
            bytes.resize(size as usize, b' ');
            let p = self.0.join(name);
            std::fs::write(&p, bytes).unwrap();
            let when = SystemTime::now() - Duration::from_secs(age);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(when).unwrap();
        }
        fn take(&self) {
            std::fs::remove_file(self.0.join(CYS)).unwrap();
        }
        fn has(&self, name: &str) -> bool {
            self.0.join(name).exists()
        }
    }
    impl Drop for Installed {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn is_0156(p: &Path) -> bool {
        std::fs::read_to_string(p).is_ok_and(|t| t.starts_with("0.15.6"))
    }

    #[test]
    fn a_missing_or_empty_cys_is_seen_and_only_in_an_installed_windows_copy() {
        let i = Installed::new("seen");
        assert!(!gone(&i.0, "windows"), "a whole copy is no fault");
        i.put(CYS, "", 0, 0);
        assert!(gone(&i.0, "windows"), "empty");
        i.put(CYS, "0.15.6", FLOOR - 1, 0);
        assert!(gone(&i.0, "windows"), "torn");
        i.take();
        assert!(gone(&i.0, "windows"), "missing");
        for os in ["macos", "linux"] {
            assert!(!gone(&i.0, os), "{os}: not judged here");
        }
        std::fs::remove_dir(i.0.join("runtime")).unwrap();
        assert!(!gone(&i.0, "windows"), "a build folder is no installation");
    }

    #[test]
    fn a_good_copy_beside_it_is_put_back_and_no_other() {
        let i = Installed::new("back");
        i.take();
        i.put("cys.prev.exe", "0.15.5", FLOOR, 1); // the version before: whole, newest, and wrong
        i.put("cys.new.exe", "0.15.6", FLOOR - 1, 2); // torn
        i.put("cys.prev2.exe", "0.15.6", FLOOR, 3);
        i.put("cys.preview.exe", "0.15.6", FLOOR, 0); // not ours
        assert_eq!(look(&i.0, "windows", &Mutex::new(false), is_0156), None, "a good copy lies there");
        assert!(is_0156(&i.0.join(CYS)));
        assert!(!i.has("cys.prev2.exe"), "used up, so it can never go round");
        for left in ["cys.prev.exe", "cys.new.exe", "cys.preview.exe"] {
            assert!(i.has(left), "{left} is not touched");
        }
        i.take();
        assert!(look(&i.0, "windows", &Mutex::new(false), is_0156).is_some(), "only wrong copies are left");
        assert!(!i.has(CYS), "a wrong copy never takes the place");
    }

    #[test]
    fn it_is_tried_once_in_a_run_of_the_app() {
        let i = Installed::new("once");
        let tried = Mutex::new(false);
        i.take();
        i.put("cys.new.exe", "0.15.6", FLOOR, 0);
        assert_eq!(look(&i.0, "windows", &tried, is_0156), None);
        i.take(); // the scanner takes it again
        i.put("cys.prev.exe", "0.15.6", FLOOR, 0);
        assert!(look(&i.0, "windows", &tried, is_0156).is_some(), "the second time it is told, not tried");
        assert!(i.has("cys.prev.exe"));
        i.put(CYS, "0.15.6", FLOOR, 0);
        assert_eq!(look(&i.0, "windows", &tried, is_0156), None, "back by the user's hand: nothing more to say");
    }

    #[test]
    fn the_words_name_the_file_the_reason_and_the_steps() {
        let i = Installed::new("words");
        i.take();
        let said = look(&i.0, "windows", &Mutex::new(false), is_0156).expect("a missing cys.exe is told");
        let folder = i.0.display().to_string();
        let mut at = 0;
        for step in ["cys.exe", "백신", "수 있습니다", "보호 기록", "'복원'", "'장치에서 허용'", "www.cysinsight.com", "Add/Reinstall components", "저절로"] {
            at += said[at..].find(step).unwrap_or_else(|| panic!("not in its place: {step}\n{said}"));
        }
        assert!(said.contains(&folder), "the real folder is named: {said}");
        assert!(said.contains("직접 결정하세요"), "the user decides about the scanner: {said}");
        assert!(!said.contains("program not found"));
    }

    #[test]
    fn the_wait_ends_when_the_file_is_there_twice_in_a_row() {
        let mut looks = [false, true, false, true, true, true].into_iter();
        let mut pauses = 0;
        wait_until_back(|| looks.next().expect("it looks on after the file is back"), || pauses += 1);
        assert_eq!((pauses, looks.count()), (5, 1));
    }

    /// The places in main.rs that need a live window: read in the source.
    #[test]
    fn it_is_asked_at_the_start_at_the_button_and_before_an_update_is_applied() {
        let main = include_str!("main.rs");
        let of = |name: &str| {
            let f = &main[main.find(name).unwrap_or_else(|| panic!("{name} is gone"))..];
            &f[..f.find("\n}\n").unwrap()]
        };
        let before = |f: &str, first: &str, then: &str| {
            let a = f.find(first).unwrap_or_else(|| panic!("`{first}` is not there"));
            assert!(a < f.find(then).unwrap(), "`{first}` comes before `{then}`");
        };
        before(of("async fn install_pack_update("), "if let Some(said) = cys_exe_gone() {", "Command::new(&cys)");
        before(of("fn maybe_apply_pending_update("), "if let Some(said) = cys_exe_gone() {", "sealed_sidecar_cys(");
        before(of("fn maybe_apply_pending_update("), "ONE_AT_A_TIME.lock()", "decide_pending_update("); // the boot and the wait may both come here
        before(of("fn windows_runtime_integrity_guidance("), "cys_exe_gone()", "windows_runtime_missing_for(");
        let boot = &main[main.find(".setup(|app| {").unwrap()..];
        before(boot, "if let Some(said) = cys_exe_gone() {", "boot_first_daemon_step(");
        assert!(of("fn apply_when_cys_is_back(").contains("maybe_apply_pending_update(&app)"), "no button is needed");    }
}
