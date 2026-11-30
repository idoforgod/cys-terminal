//! S1-HOME action A1 (stage-1 item 17): the daemon holds an AC-only "no idle system sleep" assertion while it runs -
//! ONLY when the owner chose it (`javis_home.py apply A1 --yes` writes `<state>/home/power-assertion.json`; `undo`
//! removes it). Nothing is held by default; no sleep SETTING of the machine is changed (owner-timed only, RULING-S1-HOME-01).
//!
//! Mechanism: macOS `caffeinate -s -w <this daemon's pid>` - `-s` is valid only on AC power (on battery nothing changes),
//! `-w` ends the assertion when this daemon ends, so a crash cannot leave the Mac awake. A watcher thread looks at the
//! choice file every 30 s: present and no child -> start one; absent and a child -> stop it. Other platforms: not built
//! (not measured).
// Off macOS only the shared names stay (the watcher is not built there): no dead-code warning for them.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]
use std::path::{Path, PathBuf};

pub const MARKER: &str = "power-assertion.json";
#[cfg(target_os = "macos")]
const EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// `<state>/home/power-assertion.json` - `state` is the pack contract root (`CYS_STATE_DIR` or ~/.cys/state).
pub fn marker_in(state: &Path) -> PathBuf {
    state.join("home").join(MARKER)
}

/// What the watcher must do now. Pure - the tests drive it.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Start,
    Stop,
    Keep,
}

pub fn decide(chosen: bool, holding: bool) -> Step {
    match (chosen, holding) {
        (true, false) => Step::Start,
        (false, true) => Step::Stop,
        _ => Step::Keep,
    }
}

/// Starts the watcher thread (macOS only). The child is ours: started with our pid as its `-w` target, stopped by us.
#[cfg(target_os = "macos")]
pub fn spawn_watcher(state: PathBuf) {
    let _ = std::thread::Builder::new().name("power-a1".into()).spawn(move || {
        let me = std::process::id().to_string();
        let marker = marker_in(&state);
        let mut child: Option<std::process::Child> = None;
        loop {
            if let Some(c) = child.as_mut() {
                if let Ok(Some(_)) = c.try_wait() {
                    child = None; // it ended on its own; the next look starts a new one if still chosen
                }
            }
            match decide(marker.is_file(), child.is_some()) {
                Step::Start => match std::process::Command::new("/usr/bin/caffeinate").args(["-s", "-w", &me]).spawn() {
                    Ok(c) => {
                        eprintln!("[power] A1 chosen by the owner: holding an AC-only assertion (caffeinate pid {})", c.id());
                        child = Some(c);
                    }
                    Err(e) => eprintln!("[power] A1 chosen but caffeinate did not start: {e}"),
                },
                Step::Stop => {
                    if let Some(mut c) = child.take() {
                        let _ = c.kill();
                        let _ = c.wait();
                        eprintln!("[power] A1 undone by the owner: assertion released");
                    }
                }
                Step::Keep => {}
            }
            std::thread::sleep(EVERY);
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub fn spawn_watcher(_state: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_a1_holds_only_while_the_owner_chose_it() {
        assert_eq!(decide(true, false), Step::Start);
        assert_eq!(decide(true, true), Step::Keep);
        assert_eq!(decide(false, true), Step::Stop);
        assert_eq!(decide(false, false), Step::Keep, "nothing is held by default");
    }

    #[test]
    fn power_a1_marker_is_where_javis_home_writes_it() {
        // javis_home.py: os.path.join(state_dir(), "home", "power-assertion.json")
        assert_eq!(marker_in(Path::new("/s")), PathBuf::from("/s/home/power-assertion.json"));
        let py = include_str!("../../../cysjavis-pack/bin/javis_home.py");
        assert!(py.contains("\"home\", \"power-assertion.json\""), "the Python twin names the same file");
    }
}
