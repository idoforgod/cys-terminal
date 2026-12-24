//! AUTOINSTALL-B (0.15.3) - the orchestration that ties the pieces together, behind a small [`Host`] so it can be
//! tested without an app, a daemon or a terminal. The Tauri command in `src-tauri` is a thin `Host` over the daemon.
//!
//! One call of [`run`] does, in this order, and never fails the caller (every problem becomes a line in the report):
//! 1. read the engine's result file and the consent record (SEAM.md); either missing or unreadable = nothing happens
//!    (FIX1 bar 1: no record is no yes);
//! 2. the type-once marker exists = nothing happens at all (no setting is re-added);
//! 3. for every CLI the engine reports usable and the user said yes to: the PATH step runs once per install run
//!    ([`PATH_MARKER`]). FIX6 (CEO A1718): it writes NO shell profile and NO Windows user Path - nothing but its marker.
//!    The step is per CLI (FIX2 F1, ruled intended): a yes naming only Codex runs it for the Codex folder, with no Claude
//!    setting, no typing and no Claude marker;
//! 4. if Claude is usable and the user said yes to it: write `skipDangerousModePermissionPrompt` BEFORE the first
//!    start, pick the first plain terminal, and only if it is idle and empty claim the marker and type the line ONCE,
//!    directly (never queued: a queued line could be typed hours later) and only after the daemon's pane writer proves,
//!    immediately before its write, that the pane has no role or agent and its shell itself is in the foreground (Windows,
//!    0.15.6 CEO A5899: that its shell has no living child), and answers that it WROTE the line (FIX1 bar 2, FIX2 F2); a
//!    missing binary gets one plain failure line. A refused proof types nothing: one notice names the manual command.

use std::path::PathBuf;

use crate::claude_launch::{
    claim_typed, decide, parse_consent, parse_install, plan, plausible_claude_path, record_failure, shell_kind_for, Action,
    ConsentFile, Decision, InstallFile, PaneState, PlanInput, SkipReason,
};

/// Files under `<home>` written by this unit (all registered for factory reset).
pub const TYPED_MARKER: &str = ".cys/.claude-autostart.json";
pub const FAILURE_MARKER: &str = ".cys/.claude-autostart-failure.json";
pub const PATH_MARKER: &str = ".cys/.claude-autostart-path.json";
/// Files written by unit A (SEAM.md).
pub const INSTALL_FILE: &str = ".cys/agent-cli-install.json";
pub const CONSENT_FILE: &str = ".cys/agent-cli-consent.json";
/// A terminal that printed something less than this many seconds ago is not called idle.
pub const MIN_IDLE_SECS: u64 = 2;

/// What `surface.list` says about one terminal (only the fields this unit needs).
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceInfo {
    pub surface_id: u64,
    pub role: Option<String>,
    pub agent: Option<String>,
    pub exited: bool,
    pub pending_input_bytes: u64,
    pub pending_input_human_bytes: u64,
    pub input_paste_open: bool,
    pub idle_secs: u64,
}

/// Everything the orchestration needs from the outside world.
pub trait Host {
    fn home(&self) -> PathBuf;
    /// The product's Claude config folder (`resolve_claude_config_dir()`).
    fn config_dir(&self) -> PathBuf;
    /// The user's login shell (`$SHELL`). Not read since FIX9 (the notice is the same for every shell); kept so the
    /// app's Host implementation stays unchanged.
    fn login_shell(&self) -> String;
    /// The shell the panes run (`CYS_SHELL` or the default) - decides the quoting of the typed line.
    fn pane_shell(&self) -> String;
    fn is_windows(&self) -> bool;
    fn now_stamp(&self) -> String;
    fn surfaces(&self) -> Result<Vec<SurfaceInfo>, String>;
    /// Type `text` into the terminal DIRECTLY (not queued), and ONLY if the daemon proves at that moment that the pane's
    /// shell itself is in the terminal's foreground (`surface.send_text_to_idle_shell`; FIX2: the proof runs in the pane
    /// writer right before the write). `Ok` = the daemon answered `outcome: "written"` ([`idle_shell_reply`]);
    /// `Err` = nothing was typed (or the outcome is unknown) - never reported as started.
    fn send_text(&self, surface_id: u64, text: &str) -> Result<(), String>;
    fn check_binary(&self, path: &str) -> Result<(), String>;
    /// FIX6: the PATH this app process was started with - the only PATH the notice is decided from (no profile is read).
    fn env_path(&self) -> String;
}

/// What happened (one plain line per step) and the two facts a caller may care about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunReport {
    pub lines: Vec<String>,
    pub typed: bool,
    pub failure_line_shown: bool,
    /// Claude is wanted and usable but no idle, empty plain terminal was found now: the caller may try again shortly.
    pub waiting_for_terminal: bool,
    /// One plain sentence for the user (shown by the app, never typed): Claude was not started and how to start it.
    pub notice: Option<String>,
    /// Once-per-run notice with recorded CLI paths when a selected folder is missing from the app's PATH.
    pub path_notice: Option<String>,
}

/// The lowest-numbered live terminal that is a plain shell (no role, no agent).
pub fn pick_first_plain_pane(surfaces: &[SurfaceInfo]) -> Option<&SurfaceInfo> {
    surfaces
        .iter()
        .filter(|s| !s.exited && s.role.is_none() && s.agent.is_none())
        .min_by_key(|s| s.surface_id)
}

/// Idle and empty = nothing typed through the daemon, no paste open, and quiet for [`MIN_IDLE_SECS`].
/// This view cannot see a silent foreground command (cat, a REPL); the daemon's shell proof at write time refuses
/// that case (`surface.send_text_to_idle_shell`, FIX1 bar 2).
pub fn pane_state(s: &SurfaceInfo) -> PaneState {
    if s.pending_input_bytes == 0 && s.pending_input_human_bytes == 0 && !s.input_paste_open && s.idle_secs >= MIN_IDLE_SECS {
        PaneState::IdleEmpty
    } else {
        PaneState::Busy
    }
}

/// The daemon's answer to `surface.send_text_to_idle_shell` as the [`Host::send_text`] result. FIX2 F2: only an answer
/// that says the pane writer WROTE the line (`outcome: "written"`) is `Ok`; any other `ok` (an older daemon, another
/// outcome) is not a start.
pub fn idle_shell_reply(resp: &serde_json::Value) -> Result<(), String> {
    if resp["ok"].as_bool() == Some(true) {
        if resp["result"]["outcome"].as_str() == Some("written") {
            Ok(())
        } else {
            Err("the daemon did not say the line was written - not counted as a start".into())
        }
    } else {
        Err(format!(
            "{}: {}",
            resp["error"]["code"].as_str().unwrap_or("error"),
            resp["error"]["message"].as_str().unwrap_or("unknown error")
        ))
    }
}

fn read_opt(file: &std::path::Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", file.display())),
    }
}

/// (CLI name, folder, recorded path) for each usable CLI the user selected.
fn usable_clis(install: &InstallFile, consent: &ConsentFile) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for (name, c) in &install.clis {
        if !c.selected || !matches!(c.verdict.as_str(), "present" | "installed") {
            continue;
        }
        if !consent.selected.iter().any(|s| s == name) {
            continue;
        }
        if let Some(d) = c.bin_dir.as_deref().filter(|d| !d.is_empty()) {
            out.push((name.clone(), d.to_string(), c.path.clone().unwrap_or_default()));
        }
    }
    out
}

/// The PATH step for this install run, once (the run id is kept in [`PATH_MARKER`] whatever the outcome). FIX6 (CEO
/// A1718): it writes NO shell profile and NO Windows user Path; when a folder is not on the app's PATH it only fills
/// [`RunReport::path_notice`] with a recorded-path notice. The marker suppresses another notice within the same run.
fn path_notice_once(host: &dyn Host, install: &InstallFile, consent: &ConsentFile, r: &mut RunReport) {
    let marker = host.home().join(PATH_MARKER);
    if crate::claude_launch::failure_run_recorded(&marker).as_deref() == Some(install.run_id.as_str()) {
        return;
    }
    let clis = usable_clis(install, consent);
    if clis.is_empty() {
        return;
    }
    r.path_notice = crate::path_repair::path_notice(&clis, &host.env_path(), host.is_windows());
    let shown = r.path_notice.is_some();
    let body = serde_json::json!({"schema": 1, "state": "path-notice", "shown": shown, "run_id": install.run_id, "at": host.now_stamp()});
    if crate::pack::write_atomic(&marker, format!("{body}\n").as_bytes()).is_err() {
        r.lines.push("cys could not record that the PATH notice was prepared for this install run.".into());
    }
}

pub fn run(host: &dyn Host) -> RunReport {
    let mut r = RunReport::default();
    let home = host.home();
    let typed_marker = home.join(TYPED_MARKER);
    if typed_marker.exists() {
        return r;
    }
    let install = match read_opt(&home.join(INSTALL_FILE)) {
        Ok(Some(t)) => match parse_install(&t) {
            Ok(f) => f,
            Err(e) => {
                r.lines.push(format!("{e} - nothing started"));
                return r;
            }
        },
        Ok(None) => return r,
        Err(e) => {
            r.lines.push(format!("{e} - nothing started"));
            return r;
        }
    };
    if install.state != "done" {
        return r;
    }
    // FIX1 bar 1: no consent record, or one that cannot be read, is no yes - nothing is typed, written or marked
    // (not even the PATH block). The user's answer is never guessed.
    let consent = match read_opt(&home.join(CONSENT_FILE)).and_then(|t| t.map(|t| parse_consent(&t)).transpose()) {
        Ok(Some(k)) => k,
        Ok(None) => {
            r.lines.push("no consent record (the install screen was never answered) - nothing started or written".into());
            return r;
        }
        Err(e) => {
            r.lines.push(format!("{e} - read as no yes; nothing started or written"));
            return r;
        }
    };
    if consent.decision == "install_selected" {
        path_notice_once(host, &install, &consent, &mut r);
    }
    let consent = Some(consent);
    // Is Claude wanted and usable at all (the terminal aside)? Only then is the setting written - BEFORE any start.
    let config_dir = host.config_dir();
    if let Decision::Type { path, .. } = decide(Some(&install), consent.as_ref(), false, PaneState::IdleEmpty) {
        if plausible_claude_path(&path).is_err() {
            r.lines.push("the Claude path in the install record is not a plain path - nothing typed".into());
            return r;
        }
        let o = crate::claude_autostart::ensure_skip_prompt(&config_dir);
        if let Some(l) = crate::claude_autostart::describe(&o, &config_dir) {
            r.lines.push(l);
        }
    }
    let (target, pane) = match host.surfaces() {
        Ok(list) => match pick_first_plain_pane(&list) {
            Some(s) => (Some(s.surface_id), pane_state(s)),
            None => (None, PaneState::Unknown),
        },
        Err(e) => {
            r.lines.push(format!("terminal list not readable ({e})"));
            (None, PaneState::Unknown)
        }
    };
    let failure_marker = home.join(FAILURE_MARKER);
    let failure_run = crate::claude_launch::failure_run_recorded(&failure_marker);
    let account_dir = config_dir.to_string_lossy().to_string();
    let preflight = |p: &str| host.check_binary(p);
    let action = plan(&PlanInput {
        install: Some(&install),
        consent: consent.as_ref(),
        typed_marker: false,
        failure_run: failure_run.as_deref(),
        pane,
        shell: shell_kind_for(&host.pane_shell(), host.is_windows()),
        account_dir: &account_dir,
        preflight: &preflight,
    });
    match action {
        Action::Nothing(reason) => {
            r.waiting_for_terminal = matches!(reason, SkipReason::PaneBusy | SkipReason::PaneUnknown);
            r.lines.push(format!("Claude not started now: {reason:?}"));
        }
        Action::Type { line, run_id } => {
            let Some(id) = target else {
                return r;
            };
            // Claim first, type second: the line is typed at most once, even if the app dies in between.
            match claim_typed(&typed_marker, &run_id, &host.now_stamp()) {
                // The daemon types only after proving that the pane's shell reads the keys; Ok means proof + write.
                Ok(true) => match host.send_text(id, &format!("{line}\r")) {
                    Ok(()) => {
                        r.typed = true;
                        r.lines.push(format!("started Claude in terminal {id}"));
                    }
                    Err(e) => {
                        r.lines.push(format!("the Claude line was not typed into terminal {id} ({e}); not retried"));
                        r.notice = Some(format!(
                            "Claude was not started automatically ({e}). Start it yourself in a terminal: {line}"
                        ));
                    }
                },
                Ok(false) => {}
                Err(e) => r.lines.push(format!("{e} - nothing typed")),
            }
        }
        Action::ShowFailure { line, text, run_id } => {
            let Some(id) = target else {
                return r;
            };
            if let Err(e) = record_failure(&failure_marker, &run_id, &host.now_stamp()) {
                r.lines.push(format!("{e} - the failure line is not shown (it would repeat)"));
                return r;
            }
            match host.send_text(id, &format!("{line}\r")) {
                Ok(()) => r.failure_line_shown = true,
                Err(e) => {
                    r.lines.push(format!("showing the failure line failed ({e})"));
                    r.notice = Some(text);
                }
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude_autostart::SKIP_KEY;
    use std::cell::RefCell;

    struct Fake {
        home: PathBuf,
        shell: String,
        pane_shell: String,
        windows: bool,
        surfaces: RefCell<Result<Vec<SurfaceInfo>, String>>,
        sent: RefCell<Vec<(u64, String)>>,
        send_result: RefCell<Result<(), String>>,
        binary: RefCell<Result<(), String>>,
        env_path: String,
    }

    impl Host for Fake {
        fn home(&self) -> PathBuf {
            self.home.clone()
        }
        fn config_dir(&self) -> PathBuf {
            self.home.join(".cys").join("claude")
        }
        fn login_shell(&self) -> String {
            self.shell.clone()
        }
        fn pane_shell(&self) -> String {
            self.pane_shell.clone()
        }
        fn is_windows(&self) -> bool {
            self.windows
        }
        fn now_stamp(&self) -> String {
            "2026-12-02T07:00:00Z".into()
        }
        fn surfaces(&self) -> Result<Vec<SurfaceInfo>, String> {
            self.surfaces.borrow().clone()
        }
        fn send_text(&self, surface_id: u64, text: &str) -> Result<(), String> {
            self.sent.borrow_mut().push((surface_id, text.to_string()));
            self.send_result.borrow().clone()
        }
        fn check_binary(&self, _path: &str) -> Result<(), String> {
            self.binary.borrow().clone()
        }
        fn env_path(&self) -> String {
            self.env_path.clone()
        }
    }

    fn sandbox(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "cys-autorun-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        std::fs::create_dir_all(d.join(".cys")).unwrap();
        d
    }

    fn plain(id: u64) -> SurfaceInfo {
        SurfaceInfo {
            surface_id: id,
            role: None,
            agent: None,
            exited: false,
            pending_input_bytes: 0,
            pending_input_human_bytes: 0,
            input_paste_open: false,
            idle_secs: 30,
        }
    }

    fn fake(tag: &str, surfaces: Vec<SurfaceInfo>) -> Fake {
        Fake {
            home: sandbox(tag),
            shell: "/bin/bash".into(),
            pane_shell: "/bin/zsh".into(),
            windows: false,
            surfaces: RefCell::new(Ok(surfaces)),
            sent: RefCell::new(vec![]),
            send_result: RefCell::new(Ok(())),
            binary: RefCell::new(Ok(())),
            env_path: "/usr/bin:/bin".into(),
        }
    }

    fn write_install(h: &Fake, state: &str, claude_verdict: &str, claude_selected: bool, run_id: &str) {
        let bin = format!("{}/.local/bin", h.home.display());
        let install = serde_json::json!({
            "schema": 1, "state": state, "run_id": run_id, "app_version": "0.15.3",
            "clis": {
                "claude": {"selected": claude_selected, "verdict": claude_verdict, "path": format!("{bin}/claude"), "bin_dir": bin},
                "codex": {"selected": true, "verdict": "installed", "path": format!("{bin}/codex"), "bin_dir": bin},
            }
        });
        std::fs::write(h.home.join(INSTALL_FILE), install.to_string()).unwrap();
    }

    fn write_consent(h: &Fake, decision: &str, selected: &[&str]) {
        let sel: Vec<String> = selected.iter().map(|s| format!("{s:?}")).collect();
        std::fs::write(
            h.home.join(CONSENT_FILE),
            format!(r#"{{"schema":1,"decision":"{decision}","decided_at":"2026-12-02T06:59:00Z","selected":[{}]}}"#, sel.join(",")),
        )
        .unwrap();
    }

    fn settings_text(h: &Fake) -> Option<String> {
        std::fs::read_to_string(h.config_dir().join("settings.json")).ok()
    }

    fn profile_text(h: &Fake) -> Option<String> {
        std::fs::read_to_string(h.home.join(".bash_profile")).ok()
    }

    // ---- pane choice -----------------------------------------------------------------------------------------

    #[test]
    fn first_plain_pane_is_the_lowest_live_shell_without_role_or_agent() {
        let mut seat = plain(2);
        seat.role = Some("master".into());
        let mut agent = plain(3);
        agent.agent = Some("claude".into());
        let mut dead = plain(1);
        dead.exited = true;
        let list = vec![seat, agent, dead, plain(9), plain(5)];
        assert_eq!(pick_first_plain_pane(&list).map(|s| s.surface_id), Some(5));
        assert!(pick_first_plain_pane(&[]).is_none());
        let only_seats = vec![{
            let mut s = plain(1);
            s.role = Some("worker".into());
            s
        }];
        assert!(pick_first_plain_pane(&only_seats).is_none());
    }

    #[test]
    fn pane_state_needs_empty_input_and_quiet_output() {
        assert_eq!(pane_state(&plain(1)), PaneState::IdleEmpty);
        let mut a = plain(1);
        a.pending_input_bytes = 3;
        assert_eq!(pane_state(&a), PaneState::Busy);
        let mut b = plain(1);
        b.pending_input_human_bytes = 1;
        assert_eq!(pane_state(&b), PaneState::Busy);
        let mut c = plain(1);
        c.input_paste_open = true;
        assert_eq!(pane_state(&c), PaneState::Busy);
        let mut d = plain(1);
        d.idle_secs = MIN_IDLE_SECS - 1;
        assert_eq!(pane_state(&d), PaneState::Busy, "printing a moment ago");
        let mut e = plain(1);
        e.idle_secs = MIN_IDLE_SECS;
        assert_eq!(pane_state(&e), PaneState::IdleEmpty);
    }

    // ---- the whole flow --------------------------------------------------------------------------------------

    #[test]
    fn first_start_after_install_writes_setting_and_types_once_and_writes_no_profile() {
        let h = fake("happy", vec![plain(4)]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        let r = run(&h);
        assert!(r.typed, "{:?}", r.lines);
        let sent = h.sent.borrow().clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, 4);
        let (dir, home) = (h.config_dir(), h.home.display());
        assert_eq!(
            sent[0].1,
            format!("CLAUDE_CONFIG_DIR='{}' '{home}/.local/bin/claude' --dangerously-skip-permissions\r", dir.display())
        );
        assert!(settings_text(&h).unwrap().contains(SKIP_KEY), "setting written BEFORE the line was typed");
        assert!(profile_text(&h).is_none(), "FIX6: no shell profile is written");
        assert!(h.home.join(TYPED_MARKER).exists());
        // second app start: nothing at all
        let before = (settings_text(&h), profile_text(&h));
        let r2 = run(&h);
        assert!(!r2.typed);
        assert_eq!(h.sent.borrow().len(), 1, "never a second time");
        assert_eq!((settings_text(&h), profile_text(&h)), before, "nothing is touched again once typed");
    }

    #[test]
    fn no_install_file_or_a_running_install_does_nothing() {
        let h = fake("nofile", vec![plain(1)]);
        let r = run(&h);
        assert!(!r.typed && h.sent.borrow().is_empty());
        assert!(settings_text(&h).is_none() && profile_text(&h).is_none());
        write_install(&h, "running", "installed", true, "run-1");
        run(&h);
        assert!(h.sent.borrow().is_empty() && settings_text(&h).is_none() && profile_text(&h).is_none());
    }

    #[test]
    fn declined_claude_types_nothing_and_writes_no_setting_and_no_profile() {
        let h = fake("declined", vec![plain(1)]);
        write_install(&h, "done", "declined", false, "run-1");
        write_consent(&h, "install_selected", &["codex"]);
        let r = run(&h);
        assert!(!r.typed && h.sent.borrow().is_empty());
        assert!(settings_text(&h).is_none(), "no setting for a Claude the user did not want");
        assert!(profile_text(&h).is_none(), "FIX6: no shell profile is written");
        assert!(h.home.join(PATH_MARKER).exists(), "the codex folder is handled once (run marker)");
        assert!(!h.home.join(TYPED_MARKER).exists());
    }

    /// FIX1 bar 1: without a recorded yes naming claude nothing is typed (not the launch line, not the failure line),
    /// no setting is written and no marker is made. Absent or unreadable consent also writes no PATH (no yes at all).
    #[test]
    fn without_a_recorded_yes_nothing_is_typed_written_or_marked() {
        let cases: [(&str, Option<&str>); 5] = [
            ("absent", None),
            ("invalid", Some("{not json")),
            ("closed", Some(r#"{"schema":1,"decision":"closed","selected":["claude"]}"#)),
            ("not-claude", Some(r#"{"schema":1,"decision":"install_selected","selected":["codex"]}"#)),
            ("old-schema", Some(r#"{"schema":2,"decision":"install_selected","selected":["claude"]}"#)),
        ];
        for (tag, body) in cases {
            for binary_ok in [true, false] {
                let h = fake(&format!("noyes-{tag}"), vec![plain(1)]);
                write_install(&h, "done", "present", true, "run-1");
                if let Some(b) = body {
                    std::fs::write(h.home.join(CONSENT_FILE), b).unwrap();
                }
                if !binary_ok {
                    *h.binary.borrow_mut() = Err("it cannot be read".into());
                }
                let r = run(&h);
                assert!(!r.typed && !r.failure_line_shown, "{tag}: {:?}", r.lines);
                assert!(h.sent.borrow().is_empty(), "{tag}/{binary_ok}: typed {:?}", h.sent.borrow());
                assert!(settings_text(&h).is_none(), "{tag}: setting written");
                assert!(!h.home.join(TYPED_MARKER).exists() && !h.home.join(FAILURE_MARKER).exists(), "{tag}: marker");
                assert!(!r.waiting_for_terminal, "{tag}: no yes is final, not a wait");
                if matches!(tag, "absent" | "invalid" | "old-schema") {
                    assert!(profile_text(&h).is_none() && !h.home.join(PATH_MARKER).exists(), "{tag}: PATH step ran");
                }
            }
        }
        // Control: the recorded yes still types.
        let h = fake("yes", vec![plain(1)]);
        write_install(&h, "done", "present", true, "run-1");
        write_consent(&h, "install_selected", &["claude"]);
        assert!(run(&h).typed);
    }

    /// A Windows machine after the installation, with the user's yes (CEO A5899).
    fn windows_ready(tag: &str, surfaces: Vec<SurfaceInfo>) -> Fake {
        let mut h = fake(tag, surfaces);
        h.windows = true;
        h.pane_shell = String::new();
        write_install(&h, "done", "present", true, "run-1");
        write_consent(&h, "install_selected", &["claude"]);
        h
    }

    /// CEO A5899 (owner order 2026-12-01): Windows takes the same path as the Mac - the daemon proves that the shell is
    /// alone in its terminal and types the line, once. (0.15.3 typed nothing there: it had no proof.)
    #[test]
    fn windows_types_the_line_once() {
        let h = windows_ready("win", vec![plain(1)]);
        let r = run(&h);
        assert_eq!(h.sent.borrow().len(), 1, "typed on Windows through the daemon's proof: {:?}", h.sent.borrow());
        let (id, line) = h.sent.borrow()[0].clone();
        assert!(id == 1 && line.contains("--dangerously-skip-permissions") && line.contains(".local") && line.ends_with('\r'), "{line}");
        assert!(r.typed && r.notice.is_none() && !r.waiting_for_terminal, "{r:?}");
        let r2 = run(&h);
        assert!(r2.notice.is_none() && h.sent.borrow().len() == 1, "once: {r2:?}");
        // A missing binary: the one failure line goes the same way, and is not called a start.
        let h = windows_ready("win-missing", vec![plain(1)]);
        *h.binary.borrow_mut() = Err("it cannot be read".into());
        let r = run(&h);
        assert!(h.sent.borrow().len() == 1 && r.failure_line_shown && !r.typed && r.notice.is_none(), "{r:?}");
    }

    /// CEO A5912 (owner order 2026-12-01): the ONE thing typed is the command that starts Claude, with one Enter. Nothing
    /// follows it - no second line, no "너는 마스터다", no login - however often the app starts again. Mac and Windows.
    #[test]
    fn only_the_claude_command_is_typed_on_mac_and_windows() {
        for (tag, windows, shell) in
            [("only-mac", false, "/bin/zsh"), ("only-ps", true, "powershell.exe"), ("only-win-default", true, ""), ("only-cmd", true, "cmd.exe")]
        {
            let mut h = fake(tag, vec![plain(1)]);
            h.windows = windows;
            h.pane_shell = shell.into();
            write_install(&h, "done", "installed", true, "run-1");
            write_consent(&h, "install_selected", &["claude", "codex"]);
            for _ in 0..3 {
                run(&h);
            }
            let (dir, exe) = (h.config_dir().display().to_string(), format!("{}/.local/bin/claude", h.home.display()));
            let want = match (windows, shell) {
                (false, _) => format!("CLAUDE_CONFIG_DIR='{dir}' '{exe}' --dangerously-skip-permissions\r"),
                (true, "cmd.exe") => format!("set \"CLAUDE_CONFIG_DIR={dir}\" && \"{exe}\" --dangerously-skip-permissions\r"),
                (true, _) => format!("$env:CLAUDE_CONFIG_DIR='{dir}'; & '{exe}' --dangerously-skip-permissions\r"),
            };
            assert_eq!(*h.sent.borrow(), vec![(1, want)], "{tag}: the whole of what was typed in three starts");
        }
    }

    /// CEO A5918: the install window says that Claude starts in the mode that skips every permission question, and its
    /// Claude box can be unticked (ui/src/agentinstall.test.ts pins the text). Only that window writes the answer. Window
    /// never answered, closed, "not now" or Claude unticked = NOTHING is typed, on the Mac and on Windows.
    #[test]
    fn without_the_notice_or_with_claude_unticked_nothing_is_typed_on_mac_and_windows() {
        use crate::agent_install::{record_consent, Cli, ConsentAction};
        const BOTH: &[Cli] = &[Cli::Claude, Cli::Codex];
        const CODEX: &[Cli] = &[Cli::Codex];
        type Answer = (ConsentAction, &'static [Cli]);
        // (case, the window's answers in order, Claude selected in the last install run, is the line typed)
        let cases: [(&str, &[Answer], bool, bool); 6] = [
            ("never answered", &[], true, false),
            ("closed", &[(ConsentAction::Closed, BOTH)], true, false),
            ("not now", &[(ConsentAction::NotNow, BOTH)], true, false),
            ("unticked", &[(ConsentAction::InstallSelected, CODEX)], true, false),
            ("unticked the second time", &[(ConsentAction::InstallSelected, BOTH), (ConsentAction::InstallSelected, CODEX)], false, false),
            ("ticked", &[(ConsentAction::InstallSelected, BOTH)], true, true),
        ];
        for windows in [false, true] {
            for (case, answers, selected, typed) in cases {
                let mut h = fake("untick", vec![plain(1)]);
                h.windows = windows;
                h.pane_shell = if windows { "powershell.exe" } else { "/bin/zsh" }.into();
                write_install(&h, "done", "present", selected, "run-1");
                for (action, ticked) in answers {
                    record_consent(&h.home, *action, ticked, "2026-12-20T00:00:00Z").unwrap();
                }
                let notices: Vec<_> = (0..3).filter_map(|_| run(&h).notice).collect();
                let at = format!("{case}, windows={windows}");
                assert_eq!(h.sent.borrow().len(), usize::from(typed), "{at}: {:?}", h.sent.borrow());
                assert!(notices.is_empty(), "{at}: {notices:?}");
                assert_eq!(h.home.join(TYPED_MARKER).exists(), typed, "{at}: the one start");
                assert_eq!(settings_text(&h).is_some(), typed, "{at}: the setting that accepts the mode's warning");
            }
        }
    }

    /// CEO A5899: whenever nothing is typed on Windows, the user still gets the one notice naming the manual command.
    #[test]
    fn windows_refused_proof_keeps_the_notice_and_is_not_retried() {
        let h = windows_ready("win-noproof", vec![plain(1)]);
        *h.send_result.borrow_mut() = Err("not_idle_shell: zero bytes written: another program runs in this terminal".into());
        let r = run(&h);
        assert_eq!(h.sent.borrow().len(), 1, "the daemon was asked once");
        assert!(!r.typed && !r.waiting_for_terminal, "{r:?}");
        let n = r.notice.expect("one notice");
        assert!(n.contains("another program runs in this terminal") && n.contains("--dangerously-skip-permissions") && !n.contains('\n'), "{n}");
        assert!(run(&h).notice.is_none() && h.sent.borrow().len() == 1, "not retried");
    }

    /// CEO A5899: a terminal that is still printing is waited for, and the one start is not used up meanwhile.
    #[test]
    fn windows_busy_terminal_waits_and_claims_nothing() {
        let mut busy = plain(1);
        busy.idle_secs = 0;
        let h = windows_ready("win-busy", vec![busy]);
        let r = run(&h);
        assert!(r.waiting_for_terminal && r.notice.is_none() && h.sent.borrow().is_empty(), "a busy terminal waits: {r:?}");
        assert!(!h.home.join(TYPED_MARKER).exists(), "the one start is kept");
        *h.surfaces.borrow_mut() = Ok(vec![plain(1)]);
        assert!(run(&h).typed, "typed when the terminal is quiet");
    }

    /// FIX1 bar 2, Unix: the daemon refuses the line unless the pane's shell is itself in the foreground (zero bytes).
    /// A refusal is never reported as started, ends in one notice and is not retried.
    #[test]
    fn a_refused_shell_proof_is_not_started_and_not_retried() {
        let h = fake("noproof", vec![plain(1)]);
        write_install(&h, "done", "present", true, "run-1");
        write_consent(&h, "install_selected", &["claude"]);
        *h.send_result.borrow_mut() = Err("not_idle_shell: zero bytes written: a program reads this terminal".into());
        let r = run(&h);
        assert!(!r.typed && !r.lines.iter().any(|l| l.contains("started Claude")), "{r:?}");
        assert!(r.notice.as_deref().is_some_and(|n| n.contains("--dangerously-skip-permissions")), "{r:?}");
        assert!(!r.waiting_for_terminal, "no retry loop");
        run(&h);
        assert_eq!(h.sent.borrow().len(), 1, "not retried");
    }

    #[test]
    fn not_now_in_the_consent_record_blocks_everything_for_claude() {
        let h = fake("notnow", vec![plain(1)]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "not_now", &[]);
        assert!(!run(&h).waiting_for_terminal, "a refusal is final, not a wait");
        assert!(h.sent.borrow().is_empty() && settings_text(&h).is_none());
    }

    #[test]
    fn busy_terminal_gets_nothing_now_but_the_setting_and_path_are_ready_and_a_later_idle_start_types() {
        let mut busy = plain(1);
        busy.pending_input_bytes = 5;
        let h = fake("busy", vec![busy]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        let r = run(&h);
        assert!(!r.typed && h.sent.borrow().is_empty());
        assert!(r.waiting_for_terminal, "the caller is told to try again shortly");
        assert!(settings_text(&h).unwrap().contains(SKIP_KEY));
        assert!(!h.home.join(TYPED_MARKER).exists(), "a busy terminal must not use up the one chance");
        *h.surfaces.borrow_mut() = Ok(vec![plain(1)]);
        assert!(run(&h).typed);
        assert_eq!(h.sent.borrow().len(), 1);
    }

    #[test]
    fn no_plain_terminal_or_an_unreadable_list_types_nothing_and_keeps_the_chance() {
        let mut seat = plain(1);
        seat.role = Some("master".into());
        let h = fake("noshell", vec![seat]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        run(&h);
        assert!(h.sent.borrow().is_empty() && !h.home.join(TYPED_MARKER).exists());
        *h.surfaces.borrow_mut() = Err("daemon not reachable".into());
        let r = run(&h);
        assert!(!r.typed && h.sent.borrow().is_empty() && !h.home.join(TYPED_MARKER).exists());
    }

    #[test]
    fn the_lowest_plain_terminal_is_the_target() {
        let h = fake("lowest", vec![plain(9), plain(3), plain(6)]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        run(&h);
        assert_eq!(h.sent.borrow()[0].0, 3);
    }

    #[test]
    fn a_failed_send_still_uses_up_the_marker_at_most_once() {
        let h = fake("sendfail", vec![plain(1)]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        *h.send_result.borrow_mut() = Err("typing_guard: human typed 1s ago".into());
        let r = run(&h);
        assert!(!r.typed && r.lines.iter().any(|l| l.contains("typing_guard")), "{:?}", r.lines);
        assert!(h.home.join(TYPED_MARKER).exists());
        *h.send_result.borrow_mut() = Ok(());
        run(&h);
        assert_eq!(h.sent.borrow().len(), 1, "no retry after the marker was claimed");
    }

    #[test]
    fn a_missing_binary_shows_one_plain_line_once_per_run_and_does_not_claim_the_marker() {
        let h = fake("nobin", vec![plain(1)]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        *h.binary.borrow_mut() = Err("it cannot be read (No such file)".into());
        let r = run(&h);
        assert!(r.failure_line_shown && !r.typed);
        let sent = h.sent.borrow().clone();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].1.starts_with("echo '") && sent[0].1.contains("--dangerously-skip-permissions") && sent[0].1.ends_with('\r'), "{:?}", sent[0].1);
        assert!(!h.home.join(TYPED_MARKER).exists());
        run(&h);
        assert_eq!(h.sent.borrow().len(), 1, "the same run shows its line once");
        write_install(&h, "done", "installed", true, "run-2");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        run(&h);
        assert_eq!(h.sent.borrow().len(), 2, "a new install run may show its own line");
    }

    #[test]
    fn an_unusable_settings_file_is_reported_and_the_line_is_still_typed() {
        let h = fake("badsettings", vec![plain(1)]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        std::fs::create_dir_all(h.config_dir()).unwrap();
        std::fs::write(h.config_dir().join("settings.json"), "{ not json").unwrap();
        let r = run(&h);
        assert!(r.typed, "{:?}", r.lines);
        assert_eq!(std::fs::read_to_string(h.config_dir().join("settings.json")).unwrap(), "{ not json");
        assert!(r.lines.iter().any(|l| l.contains("settings.json")), "{:?}", r.lines);
    }

    #[test]
    fn path_marker_is_kept_once_per_install_run_and_no_profile_is_written() {
        let h = fake("pathrun", vec![]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        run(&h);
        let marker = h.home.join(PATH_MARKER);
        assert_eq!(crate::claude_launch::failure_run_recorded(&marker).as_deref(), Some("run-1"));
        assert!(profile_text(&h).is_none(), "FIX6: no shell profile is written");
        write_install(&h, "done", "installed", true, "run-2");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        run(&h);
        assert_eq!(crate::claude_launch::failure_run_recorded(&marker).as_deref(), Some("run-2"), "a new run gets its own step");
        assert!(profile_text(&h).is_none(), "FIX6: no shell profile is written");
    }

    #[test]
    fn a_hostile_path_in_the_install_file_is_never_typed() {
        let h = fake("hostile", vec![plain(1)]);
        let bin = format!("{}/x", h.home.display());
        let install = serde_json::json!({
            "schema": 1, "state": "done", "run_id": "r",
            "clis": {"claude": {"selected": true, "verdict": "installed", "path": format!("{bin}/claude; rm -rf ~"), "bin_dir": bin}}
        });
        std::fs::write(h.home.join(INSTALL_FILE), install.to_string()).unwrap();
        // A recorded yes, so the refusal below comes from the path check and not from missing consent.
        write_consent(&h, "install_selected", &["claude"]);
        let r = run(&h);
        assert!(h.sent.borrow().is_empty());
        assert!(r.lines.iter().any(|l| l.contains("not a plain path")), "{:?}", r.lines);
    }

    #[test]
    fn windows_types_the_powershell_form_and_writes_no_path() {
        let mut h = fake("win", vec![plain(1)]);
        h.windows = true;
        h.pane_shell = "powershell.exe".into();
        let home = "C:\\Users\\user";
        std::fs::write(
            h.home.join(INSTALL_FILE),
            format!(
                r#"{{"schema":1,"state":"done","run_id":"r1","clis":{{"claude":{{"selected":true,"verdict":"installed","path":{p:?},"bin_dir":{b:?}}}}}}}"#,
                p = format!("{home}\\.local\\bin\\claude.exe"),
                b = format!("{home}\\.local\\bin")
            ),
        )
        .unwrap();
        write_consent(&h, "install_selected", &["claude"]);
        let r = run(&h);
        // CEO A5899: the PowerShell form is typed (0.15.3 only showed it).
        assert_eq!(h.sent.borrow().len(), 1, "typed on Windows through the daemon's proof: {:?}", h.sent.borrow());
        assert!(r.typed && r.notice.is_none(), "{r:?}");
        let line = h.sent.borrow()[0].1.clone();
        assert!(line.contains("$env:CLAUDE_CONFIG_DIR='") && line.contains("& 'C:\\Users\\user\\.local\\bin\\claude.exe' --dangerously-skip-permissions"), "{line}");
        assert!(h.home.join(PATH_MARKER).exists(), "the PATH step ran once (marker only)");
        assert!(profile_text(&h).is_none(), "no shell profile on Windows");
    }

    /// FIX2 F1 (review r2 finding 1, ruled INTENDED): the PATH step is per CLI. A consent naming only Codex, with Claude
    /// present and selected in the install record, runs it for the Codex folder (PATH marker; FIX6: no profile write) -
    /// and gets no Claude setting, no typing, no Claude launch marker and no Claude failure marker.
    #[test]
    fn a_codex_only_consent_writes_no_profile_and_does_nothing_for_claude() {
        let h = fake("codexonly", vec![plain(1)]);
        // FIX3 R-C: the two CLIs live in DISTINCT folders, so the profile shows which one the consent let through.
        let home = h.home.display();
        let install = serde_json::json!({
            "schema": 1, "state": "done", "run_id": "run-c", "app_version": "0.15.3",
            "clis": {
                "claude": {"selected": true, "verdict": "present", "path": format!("{home}/.local/bin/claude"), "bin_dir": format!("{home}/.local/bin")},
                "codex": {"selected": true, "verdict": "installed", "path": format!("{home}/.codex-cli/bin/codex"), "bin_dir": format!("{home}/.codex-cli/bin")},
            }
        });
        std::fs::write(h.home.join(INSTALL_FILE), install.to_string()).unwrap();
        write_consent(&h, "install_selected", &["codex"]);
        let r = run(&h);
        assert!(profile_text(&h).is_none(), "FIX6: no shell profile is written");
        assert!(h.home.join(PATH_MARKER).exists(), "the PATH run marker is written");
        assert!(settings_text(&h).is_none(), "no Claude setting");
        assert!(!r.typed && h.sent.borrow().is_empty(), "nothing typed");
        assert!(r.notice.is_none() && !r.failure_line_shown);
        assert!(!h.home.join(TYPED_MARKER).exists() && !h.home.join(FAILURE_MARKER).exists(), "no Claude marker");
    }

    /// FIX2 F2: only a daemon answer that says the line was WRITTEN counts as a start. An `ok` without that word (an
    /// older daemon, or any other outcome) is not a start; an error keeps its code and message.
    #[test]
    fn only_a_written_outcome_is_a_start() {
        use serde_json::json;
        assert_eq!(idle_shell_reply(&json!({"ok": true, "result": {"surface_id": 2, "sent": true, "outcome": "written"}})), Ok(()));
        for resp in [
            json!({"ok": true, "result": {"surface_id": 2, "sent": true}}),
            json!({"ok": true, "result": {"surface_id": 2, "sent": true, "outcome": "refused"}}),
            json!({"ok": true}),
        ] {
            assert!(idle_shell_reply(&resp).is_err(), "{resp}");
        }
        assert_eq!(
            idle_shell_reply(&json!({"ok": false, "error": {"code": "not_idle_shell", "message": "zero bytes written: x"}})),
            Err("not_idle_shell: zero bytes written: x".into())
        );
        assert_eq!(
            idle_shell_reply(&json!({"ok": false, "error": {"code": "pane_gone", "message": "y"}})),
            Err("pane_gone: y".into())
        );
    }

    /// FIX2 G-R1 case 3: two app starts on the same home race the type-once marker - the line is sent once in all,
    /// never twice, and the PATH block is in the profile once. 40 rounds, the two runs released together.
    #[test]
    fn two_app_starts_racing_the_marker_send_the_line_once() {
        for round in 0..40 {
            let first = fake(&format!("race{round}"), vec![plain(1)]);
            write_install(&first, "done", "installed", true, "run-1");
            write_consent(&first, "install_selected", &["claude", "codex"]);
            let mut second = fake(&format!("race{round}b"), vec![plain(1)]);
            second.home = first.home.clone();
            let home = first.home.clone();
            let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
            let starts: Vec<_> = [first, second]
                .into_iter()
                .map(|h| {
                    let gate = gate.clone();
                    std::thread::spawn(move || {
                        gate.wait();
                        let r = run(&h);
                        (r.typed, h.sent.borrow().len())
                    })
                })
                .collect();
            let out: Vec<(bool, usize)> = starts.into_iter().map(|t| t.join().unwrap()).collect();
            let sent: usize = out.iter().map(|o| o.1).sum();
            let typed = out.iter().filter(|o| o.0).count();
            assert_eq!((sent, typed), (1, 1), "round {round}: {out:?}");
            assert!(home.join(TYPED_MARKER).exists(), "round {round}");
            assert!(!home.join(".bash_profile").exists(), "round {round}: FIX6: no shell profile is written");
        }
    }

    /// The missing folder gives one recorded-path notice per install run.
    /// Startup files stay byte-identical on the second call and a new run.
    #[test]
    fn a_missing_folder_gives_one_notice_per_run_and_the_profile_stays_byte_identical() {
        let mut h = fake("notice", vec![]);
        h.windows = cfg!(windows); // the recorded path has the form of the system the test runs on
        h.shell = "/bin/zsh".into();
        let zshrc = h.home.join(".zshrc");
        let fixture = b"export A=1\n# owner text, no newline at end";
        std::fs::write(&zshrc, fixture).unwrap();
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        let r = run(&h);
        let n = r.path_notice.expect("one notice");
        let home = h.home.display().to_string();
        let dir = format!("{home}/.local/bin");
        assert_eq!(
            n,
            format!("cys recorded these CLIs at install:\n\
                     claude: {dir}/claude\ncodex: {dir}/codex\n\
                     These are the recorded install locations, shown for reference. \
                     cys skipped automatic terminal PATH setup.")
        );
        assert!(!r.typed && h.sent.borrow().is_empty());
        assert_eq!(std::fs::read(&zshrc).unwrap(), fixture, "profile byte-identical");
        let r2 = run(&h);
        assert!(r2.path_notice.is_none(), "same run: no repeat");
        write_install(&h, "done", "installed", true, "run-2");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        assert!(run(&h).path_notice.is_some(), "a new install run may show it again");
        assert_eq!(std::fs::read(&zshrc).unwrap(), fixture, "profile byte-identical after three runs");
        let names: Vec<String> = std::fs::read_dir(&h.home).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
        assert!(!names.iter().any(|n| n.starts_with(".zshrc") && n != ".zshrc"), "no backup or temp beside the profile: {names:?}");
    }

    /// FIX6 bar 3: the folder already on the app's PATH = no notice; no consent = no notice.
    #[test]
    fn a_folder_on_the_app_path_or_no_yes_gives_no_notice() {
        let mut h = fake("onpath", vec![]);
        h.windows = cfg!(windows);
        h.env_path = format!("/usr/bin{}{}/.local/bin", if h.windows { ';' } else { ':' }, h.home.display());
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["claude", "codex"]);
        assert!(run(&h).path_notice.is_none());
        let h = fake("noyes-notice", vec![]);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "not_now", &[]);
        assert!(run(&h).path_notice.is_none());
    }

    #[test]
    fn path_notice_survives_a_marker_write_error_without_starting_anything() {
        let mut h = fake("path-notice-unwritable", vec![plain(1)]);
        h.windows = cfg!(windows);
        write_install(&h, "done", "installed", true, "run-1");
        write_consent(&h, "install_selected", &["codex"]);
        // A directory at the marker name cannot be atomically replaced by a file.
        let marker = h.home.join(PATH_MARKER);
        std::fs::create_dir(&marker).unwrap();
        let r = run(&h);
        assert_eq!(
            r.path_notice,
            Some(format!(
                "cys recorded these CLIs at install:\ncodex: {}/.local/bin/codex\n\
                 These are the recorded install locations, shown for reference. \
                 cys skipped automatic terminal PATH setup.",
                h.home.display()
            ))
        );
        assert!(r.lines.iter().any(|line| line == "cys could not record that the PATH notice was prepared for this install run."));
        assert!(marker.is_dir() && h.sent.borrow().is_empty() && !r.typed && !r.waiting_for_terminal);
        assert!(settings_text(&h).is_none(), "the notice is independent of Claude autostart");
    }

    #[test]
    fn an_absent_recorded_path_reaches_the_autostart_notice() {
        let h = fake("path-notice-missing-record", vec![]);
        let install = serde_json::json!({
            "schema": 1, "state": "done", "run_id": "run-1",
            "clis": {
                "codex": {"selected": true, "verdict": "present", "bin_dir": h.home.join(".local/bin")},
                "agy": {"selected": true, "verdict": "installed", "bin_dir": h.home.join(".local/bin"),
                        "path": h.home.join(".local/bin/agy")},
            }
        });
        std::fs::write(h.home.join(INSTALL_FILE), install.to_string()).unwrap();
        write_consent(&h, "install_selected", &["codex"]);
        assert_eq!(
            run(&h).path_notice.as_deref(),
            Some("cys recorded these CLIs at install:\n\
                  The installer did not record a usable full path for codex.\n\
                  cys skipped automatic terminal PATH setup.")
        );
        assert!(h.sent.borrow().is_empty() && settings_text(&h).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn path_notice_preserves_startup_inodes_links_and_modes() {
        use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
        let h = fake("path-notice-profiles", vec![]);
        write_install(&h, "done", "installed", true, "run-1");
        let consent_file = h.home.join(CONSENT_FILE);

        let target = h.home.join("linked-profile");
        std::fs::write(&target, b"profile contents").unwrap();
        symlink(&target, h.home.join(".zshrc")).unwrap();
        let compiled = h.home.join(".zlogin.zwc");
        std::fs::write(&compiled, b"compiled fixture bytes").unwrap();
        std::fs::set_permissions(&compiled, std::fs::Permissions::from_mode(0o400)).unwrap();
        let bin_dir = h.home.join(".local/bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let command = bin_dir.join("codex");
        std::fs::write(&command, b"recorded CLI fixture").unwrap();
        let file_identity = |path: &std::path::Path| {
            let meta = std::fs::symlink_metadata(path).unwrap();
            (meta.dev(), meta.ino(), meta.mode())
        };
        let paths = [&target, &compiled, &h.home.join(".zshrc"), &command];
        let before = paths.map(|path| file_identity(path));

        // An absent or malformed consent record cannot consume the first notice.
        assert!(run(&h).path_notice.is_none());
        std::fs::write(consent_file, b"{ invalid json").unwrap();
        assert!(run(&h).path_notice.is_none());
        assert!(!h.home.join(PATH_MARKER).exists());
        write_consent(&h, "install_selected", &["codex"]);
        assert!(run(&h).path_notice.is_some());
        assert!(run(&h).path_notice.is_none());

        assert_eq!(before, paths.map(|path| file_identity(path)));
        assert_eq!(std::fs::read_link(h.home.join(".zshrc")).unwrap(), target);
        assert_eq!(std::fs::read(&target).unwrap(), b"profile contents");
        assert_eq!(std::fs::read(&compiled).unwrap(), b"compiled fixture bytes");
        assert_eq!(std::fs::read(&command).unwrap(), b"recorded CLI fixture");
        assert_eq!(std::fs::read_dir(&bin_dir).unwrap().count(), 1);
        assert!(!h.home.join(".zlogin").exists());
        assert!(h.sent.borrow().is_empty());
    }

    /// FIX6 SOURCE PIN: this file's production code reaches path_repair only through the pure helpers, and no caller
    /// names a profile writer.
    #[test]
    fn autostart_reaches_path_repair_only_through_pure_helpers() {
        let src = include_str!("autostart_run.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("tests module header")];
        assert!(prod.contains("pub fn run("), "the cut found the production part");
        let allowed = ["path_notice"];
        for (i, _) in prod.match_indices("path_repair::") {
            let rest = &prod[i + "path_repair::".len()..];
            assert!(allowed.iter().any(|a| rest.starts_with(a)), "unexpected path_repair use: {}", &rest[..rest.len().min(40)]);
        }
        for bad in ["repair_profile", "write_profile", "repair_user_path", "user_path::", "pick_profile"] {
            assert!(!prod.contains(bad), "{bad}");
        }
        // FIX7: the notice step probes no startup file - its only file call is the PATH marker (read, then write).
        let start = prod.find("fn path_notice_once(").expect("notice step");
        let body = &prod[start..start + prod[start..].find("\npub fn run(").expect("end of the notice step")];
        for bad in [
            ".exists()", "metadata", "fs::read", "symlink_metadata", "Command::", ".send_text(", ".check_binary(",
            ".login_shell(", ".pane_shell(", ".surfaces(",
        ] {
            assert!(!body.contains(bad), "path_notice_once contains {bad:?}");
        }
    }
}
