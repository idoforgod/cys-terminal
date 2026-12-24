//! The switch of the whole machine, `~/.cys/living-rules`. Windows gives a program the folder of its user, whatever HOME and USERPROFILE say
//! (`cys::home_dir`): there every case writes the one real switch. So these tests run one at a time there, and each starts without it.
use std::path::{Path, PathBuf};

pub fn at(home: &Path) -> PathBuf {
    let home = if cfg!(windows) { cys::home_dir() } else { home.to_owned() };
    home.join(".cys/living-rules")
}

/// A machine on which nobody has switched anything yet. On Windows only on a runner: on a user's own PC it would be his switch.
pub fn unset(home: &Path) {
    if cfg!(windows) {
        assert!(std::env::var_os("GITHUB_ACTIONS").is_some(), "on Windows this test writes the switch of the real user: only on a runner");
        std::fs::create_dir_all(at(home).parent().unwrap()).unwrap();
        if at(home).exists() {
            std::fs::remove_file(at(home)).unwrap();
        }
    }
}
