//! AUTOINSTALL-B (0.15.3) bar items 2 and 4 - the Claude launch line: when it may be typed, what it says, how often.
//!
//! Inputs come from unit A through the seam (round/_evidence/0153-autoinstall-impl/SEAM.md):
//! `<home>/.cys/agent-cli-install.json` (the engine's verdicts) and `<home>/.cys/agent-cli-consent.json` (the user's yes:
//! required - FIX1 bar 1).
//! Nothing here touches a terminal: [`plan`] is pure (the caller passes the pane state and a preflight closure) and
//! returns what the caller should type, or why it must type nothing.
//!
//! Rules (ticket TICKET-0153-AUTOINSTALL-B-LAUNCH-PATH.md, bar 2 and 4):
//! - type the line ONCE, after the install file says `state: done` and Claude is `present` or `installed` with a path;
//! - only with a recorded yes (`install_selected` naming claude); never without a record, when the user chose
//!   "not now" / closed the screen / unticked Claude (FIX1 bar 1);
//! - never a second time on a later app start ([`claim_typed`] is an exclusive-create marker: at most once, even
//!   with two app instances);
//! - never into a terminal where something is running or typed ([`PaneState`]; unknown counts as busy);
//! - the line starts Claude by its FULL path, quoted for the pane's shell, so "claude: command not found" cannot come
//!   from the product's own line;
//! - if the binary is gone or not executable, type ONE plain line saying what was tried and the full path, once per
//!   install run - not a silent nothing.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// One CLI entry of the engine's result file (unknown fields are ignored).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct CliEntry {
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub verdict: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub bin_dir: Option<String>,
}

/// `<home>/.cys/agent-cli-install.json` (SEAM.md section 1).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct InstallFile {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub clis: BTreeMap<String, CliEntry>,
}

/// `<home>/.cys/agent-cli-consent.json` (SEAM.md section 3).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct ConsentFile {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub selected: Vec<String>,
}

/// What the caller knows about the target terminal. Only `IdleEmpty` allows typing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneState {
    /// A shell prompt with an empty input line and no foreground command.
    IdleEmpty,
    /// Something runs there or text is already typed.
    Busy,
    /// Could not be established - treated like busy.
    Unknown,
}

/// Why nothing is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    AlreadyTyped,
    NoInstallFile,
    InstallRunning,
    ClaudeNotListed,
    ClaudeNotSelected,
    /// No consent record: the user never said yes.
    ConsentMissing,
    ConsentVeto(String),
    ClaudeNotUsable(String),
    PaneBusy,
    PaneUnknown,
    FailureAlreadyShown,
    UnsafePath(String),
}

/// Result of [`decide`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Type { path: String, run_id: String },
    Skip(SkipReason),
}

/// The shell the pane runs - decides quoting and the environment prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Posix,
    PowerShell,
    Cmd,
}

/// What the caller should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Claim the marker, then type this line + Return.
    Type { line: String, run_id: String },
    /// Record the failure marker, then type this plain line + Return. `text` is the same sentence, not quoted for a
    /// shell (shown by the app where nothing may be typed).
    ShowFailure { line: String, text: String, run_id: String },
    Nothing(SkipReason),
}

/// Everything [`plan`] needs.
pub struct PlanInput<'a> {
    pub install: Option<&'a InstallFile>,
    pub consent: Option<&'a ConsentFile>,
    /// The type-once marker exists.
    pub typed_marker: bool,
    /// The run id for which the failure line was already shown, if any.
    pub failure_run: Option<&'a str>,
    pub pane: PaneState,
    pub shell: ShellKind,
    /// The product's Claude config folder (`resolve_claude_config_dir()`).
    pub account_dir: &'a str,
    /// Cheap check that the binary can still be started (exists, is a file, executable).
    pub preflight: &'a dyn Fn(&str) -> Result<(), String>,
}

/// Parse the engine's result file. An unknown schema is never acted on.
pub fn parse_install(text: &str) -> Result<InstallFile, String> {
    let f: InstallFile = serde_json::from_str(text).map_err(|e| format!("agent-cli-install.json: {e}"))?;
    if f.schema != 1 {
        return Err(format!("agent-cli-install.json: unknown schema {}", f.schema));
    }
    Ok(f)
}

/// Parse the consent record. An unknown schema is never acted on.
pub fn parse_consent(text: &str) -> Result<ConsentFile, String> {
    let c: ConsentFile = serde_json::from_str(text).map_err(|e| format!("agent-cli-consent.json: {e}"))?;
    if c.schema != 1 {
        return Err(format!("agent-cli-consent.json: unknown schema {}", c.schema));
    }
    Ok(c)
}

/// The type-once decision (pure). Order matters: the final marker first, then the engine's file, then the user's
/// veto, then whether Claude is usable, and the terminal last (a busy terminal is a "not now", not a refusal).
pub fn decide(
    install: Option<&InstallFile>,
    consent: Option<&ConsentFile>,
    typed_marker: bool,
    pane: PaneState,
) -> Decision {
    if typed_marker {
        return Decision::Skip(SkipReason::AlreadyTyped);
    }
    let Some(f) = install else {
        return Decision::Skip(SkipReason::NoInstallFile);
    };
    if f.state != "done" {
        return Decision::Skip(SkipReason::InstallRunning);
    }
    let Some(c) = f.clis.get("claude") else {
        return Decision::Skip(SkipReason::ClaudeNotListed);
    };
    if !c.selected {
        return Decision::Skip(SkipReason::ClaudeNotSelected);
    }
    // FIX1 bar 1: only a recorded yes that names claude starts Claude. No record (the screen was never answered, e.g.
    // an upgrader who already had Claude) is not a yes.
    let Some(k) = consent else {
        return Decision::Skip(SkipReason::ConsentMissing);
    };
    if k.decision != "install_selected" {
        return Decision::Skip(SkipReason::ConsentVeto(format!("decision {:?}", k.decision)));
    }
    if !k.selected.iter().any(|s| s == "claude") {
        return Decision::Skip(SkipReason::ConsentVeto("claude not in the selected list".into()));
    }
    let path = match (c.verdict.as_str(), c.path.as_deref()) {
        ("present" | "installed", Some(p)) if !p.is_empty() => p,
        (v, _) => return Decision::Skip(SkipReason::ClaudeNotUsable(v.to_string())),
    };
    match pane {
        PaneState::IdleEmpty => Decision::Type { path: path.to_string(), run_id: f.run_id.clone() },
        PaneState::Busy => Decision::Skip(SkipReason::PaneBusy),
        PaneState::Unknown => Decision::Skip(SkipReason::PaneUnknown),
    }
}

/// An absolute path in Unix, drive-letter or UNC shape (checked on every OS so Windows-shaped input is testable here).
fn is_absolute_any(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || p.starts_with("\\\\")
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

/// `Ok` when `path` may be put into a typed line: absolute (Unix or Windows shape), no control characters, file name
/// `claude` or `claude.exe`. The path comes from a file on disk, so it is validated before it is ever typed.
pub fn plausible_claude_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("empty path".into());
    }
    if path.chars().any(|c| c.is_control()) {
        return Err("the path contains a control character".into());
    }
    if !is_absolute_any(path) {
        return Err("the path is not absolute".into());
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
    if name != "claude" && name != "claude.exe" {
        return Err(format!("the file name {name:?} is not claude / claude.exe"));
    }
    Ok(())
}

/// Which quoting to use for a pane running `shell` (a path or a bare name; empty = the OS default shell).
pub fn shell_kind_for(shell: &str, windows: bool) -> ShellKind {
    let base = shell
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(shell)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();
    match base.as_str() {
        "cmd" => ShellKind::Cmd,
        "powershell" | "pwsh" => ShellKind::PowerShell,
        "" if windows => ShellKind::PowerShell, // the Windows pane default is powershell.exe (cysd default_shell)
        _ => ShellKind::Posix,
    }
}

pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn ps_quote(s: &str) -> String {
    // PowerShell also treats the typographic single quotes as quote characters: double every one of them.
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// A5816 gap 5: the options that make a Claude seat's own profile. A seat moved by hand carries them; its lane's line does not.
pub const OWN_PROFILE_FLAGS: [&str; 5] = ["--settings", "--setting-sources", "--add-dir", "--mcp-config", "--plugin-dir"];

/// A5816 gap 5: the profile words of a running Claude's argv, in its order - all of them or none (half a profile can start a
/// seat without its hooks). None = no such word, or a value that is not plain: inline JSON (it may hold a credential), a
/// relative path, an unknown source, nothing.
pub fn own_profile_words(argv: &[String]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = argv.iter().skip(1).peekable();
    while let Some(word) = rest.next() {
        let (flag, joined) = word.split_once('=').map_or((word.as_str(), None), |(f, v)| (f, Some(v.to_string())));
        if !OWN_PROFILE_FLAGS.contains(&flag) {
            continue;
        }
        let mut values: Vec<String> = joined.into_iter().collect();
        let many = matches!(flag, "--add-dir" | "--mcp-config");
        while !word.contains('=') && (values.is_empty() || many) {
            let Some(v) = rest.next_if(|v| !v.starts_with('-')) else { break };
            values.push(v.clone());
        }
        let plain = |v: &String| match flag {
            "--setting-sources" => v.split(',').all(|s| matches!(s, "user" | "project" | "local")),
            _ => Path::new(v).is_absolute() && !v.contains(char::is_control),
        };
        if values.is_empty() || !values.iter().all(plain) {
            return None;
        }
        out.push(flag.to_string());
        out.extend(values);
    }
    (!out.is_empty()).then_some(out)
}

/// The line to type: the product's own Claude launch form, with the FULL path, quoted for the pane's shell.
pub fn launch_line(kind: ShellKind, claude_path: &str, account_dir: &str) -> Result<String, String> {
    plausible_claude_path(claude_path)?;
    if account_dir.chars().any(|c| c.is_control()) {
        return Err("the config folder contains a control character".into());
    }
    if !is_absolute_any(account_dir) {
        return Err("the config folder is not absolute".into());
    }
    Ok(match kind {
        ShellKind::Posix => format!(
            "CLAUDE_CONFIG_DIR={} {} --dangerously-skip-permissions",
            sh_quote(account_dir),
            sh_quote(claude_path)
        ),
        ShellKind::PowerShell => format!(
            "$env:CLAUDE_CONFIG_DIR={}; & {} --dangerously-skip-permissions",
            ps_quote(account_dir),
            ps_quote(claude_path)
        ),
        ShellKind::Cmd => {
            if claude_path.contains(['"', '%']) || account_dir.contains(['"', '%']) {
                return Err("a quote or percent sign in the path cannot be quoted safely for cmd.exe".into());
            }
            format!("set \"CLAUDE_CONFIG_DIR={account_dir}\" && \"{claude_path}\" --dangerously-skip-permissions")
        }
    })
}

/// ONE plain line that shows (does not run) what was tried: the command and the full path, and why it was not started.
pub fn failure_line(kind: ShellKind, claude_path: &str, why: &str) -> String {
    let text = failure_text(claude_path, why);
    match kind {
        ShellKind::Posix => format!("echo {}", sh_quote(&text)),
        ShellKind::PowerShell => format!("Write-Host {}", ps_quote(&text)),
        ShellKind::Cmd => {
            let safe: String =
                text.chars().map(|c| if matches!(c, '&' | '|' | '<' | '>' | '^' | '%') { '?' } else { c }).collect();
            format!("echo {safe}")
        }
    }
}

/// The failure sentence itself (one line, control characters blanked) - [`failure_line`] quotes it for a shell.
pub fn failure_text(claude_path: &str, why: &str) -> String {
    format!(
        "cys: Claude was not started. Tried: {claude_path} --dangerously-skip-permissions - {why}. Start it yourself with that command, or reinstall Claude from the app."
    )
    .chars()
    .map(|c| if c.is_control() { ' ' } else { c })
    .collect()
}

/// What to do now (pure): nothing, the launch line, or the one failure line.
pub fn plan(inp: &PlanInput) -> Action {
    match decide(inp.install, inp.consent, inp.typed_marker, inp.pane) {
        Decision::Skip(r) => Action::Nothing(r),
        Decision::Type { path, run_id } => {
            if let Err(e) = plausible_claude_path(&path) {
                return Action::Nothing(SkipReason::UnsafePath(e));
            }
            if let Err(why) = (inp.preflight)(&path) {
                if inp.failure_run == Some(run_id.as_str()) {
                    return Action::Nothing(SkipReason::FailureAlreadyShown);
                }
                return Action::ShowFailure {
                    line: failure_line(inp.shell, &path, &why),
                    text: failure_text(&path, &why),
                    run_id,
                };
            }
            match launch_line(inp.shell, &path, inp.account_dir) {
                Ok(line) => Action::Type { line, run_id },
                Err(e) => Action::Nothing(SkipReason::UnsafePath(e)),
            }
        }
    }
}

/// Cheap start check used as the `preflight`: a regular file (a link is followed), executable on Unix.
pub fn check_binary(path: &Path) -> Result<(), String> {
    let m = std::fs::metadata(path).map_err(|e| format!("it cannot be read ({e})"))?;
    if !m.is_file() {
        return Err("it is not a regular file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if m.permissions().mode() & 0o111 == 0 {
            return Err("it is not executable".into());
        }
    }
    Ok(())
}

/// Exclusive-create marker: `Ok(true)` = we created it (we may type), `Ok(false)` = it was already there.
/// Once created it is never removed or re-armed by a later install run: the line is typed at most once.
pub fn claim_typed(marker: &Path, run_id: &str, stamp: &str) -> Result<bool, String> {
    use std::io::Write;
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(marker) {
        Ok(mut f) => {
            let body = serde_json::json!({"schema": 1, "state": "typed", "run_id": run_id, "at": stamp});
            // The claim is the file's existence; a failed body write must not undo it (at most once beats exactly once).
            let _ = writeln!(f, "{body}");
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(format!("cannot create {}: {e}", marker.display())),
    }
}

/// The run id recorded by [`record_failure`], if any (a broken file reads as none).
pub fn failure_run_recorded(marker: &Path) -> Option<String> {
    let text = std::fs::read_to_string(marker).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("run_id")?.as_str().map(str::to_string)
}

/// Remember that the failure line was shown for this install run (atomic replace).
pub fn record_failure(marker: &Path, run_id: &str, stamp: &str) -> Result<(), String> {
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let body = serde_json::json!({"schema": 1, "state": "failure-shown", "run_id": run_id, "at": stamp});
    crate::pack::write_atomic(marker, format!("{body}\n").as_bytes()).map_err(|e| format!("cannot write {}: {e}", marker.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sandbox(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "cys-launch-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const UNIX_PATH: &str = "/Users/user/.local/bin/claude";
    const WIN_PATH: &str = "C:\\Users\\user\\.local\\bin\\claude.exe";

    fn install_json(state: &str, verdict: &str, selected: bool, path: Option<&str>) -> String {
        let p = match path {
            Some(p) => format!("{:?}", p),
            None => "null".into(),
        };
        format!(
            r#"{{"schema":1,"state":"{state}","run_id":"20261202T061500Z-1","app_version":"0.15.3","started_at":"2026-12-02T06:15:00Z","finished_at":null,
"clis":{{"claude":{{"selected":{selected},"verdict":"{verdict}","path":{p},"bin_dir":"/Users/user/.local/bin","version":"2.1.333","detail":null,"seconds":12}},
"codex":{{"selected":true,"verdict":"installed","path":"/Users/user/.local/bin/codex","bin_dir":"/Users/user/.local/bin"}}}}}}"#
        )
    }

    fn install(state: &str, verdict: &str, selected: bool, path: Option<&str>) -> InstallFile {
        parse_install(&install_json(state, verdict, selected, path)).expect("fixture parses")
    }

    /// The recorded yes for claude (FIX1 bar 1: without it nothing is typed).
    static YES: std::sync::LazyLock<ConsentFile> =
        std::sync::LazyLock::new(|| ConsentFile { schema: 1, decision: "install_selected".into(), selected: vec!["claude".into()] });

    fn consent(decision: &str, selected: &[&str]) -> ConsentFile {
        let sel: Vec<String> = selected.iter().map(|s| format!("{s:?}")).collect();
        parse_consent(&format!(
            r#"{{"schema":1,"decision":"{decision}","decided_at":"2026-12-02T06:14:00Z","selected":[{}]}}"#,
            sel.join(",")
        ))
        .expect("fixture parses")
    }

    fn ok_pre(_: &str) -> Result<(), String> {
        Ok(())
    }

    // ---- parsing ------------------------------------------------------------------------------------------

    #[test]
    fn install_file_parses_and_ignores_unknown_fields() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        assert_eq!(f.state, "done");
        assert_eq!(f.run_id, "20261202T061500Z-1");
        let c = &f.clis["claude"];
        assert!(c.selected);
        assert_eq!(c.verdict, "installed");
        assert_eq!(c.path.as_deref(), Some(UNIX_PATH));
        assert_eq!(c.bin_dir.as_deref(), Some("/Users/user/.local/bin"));
        assert_eq!(f.clis["codex"].verdict, "installed");
    }

    #[test]
    fn broken_or_future_files_do_not_parse() {
        assert!(parse_install("").is_err());
        assert!(parse_install("{not json").is_err());
        assert!(parse_install("[]").is_err());
        assert!(parse_install(r#"{"schema":2,"state":"done","clis":{}}"#).is_err(), "unknown schema must not be acted on");
        assert!(parse_consent("").is_err());
        assert!(parse_consent(r#"{"schema":9,"decision":"install_selected","selected":["claude"]}"#).is_err());
    }

    // ---- decide: the type-once rule and the three "never" cases --------------------------------------------

    #[test]
    fn first_start_after_install_types() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        let c = consent("install_selected", &["claude", "codex"]);
        assert_eq!(
            decide(Some(&f), Some(&c), false, PaneState::IdleEmpty),
            Decision::Type { path: UNIX_PATH.into(), run_id: "20261202T061500Z-1".into() }
        );
    }

    #[test]
    fn present_before_the_run_also_types_when_selected() {
        let f = install("done", "present", true, Some(UNIX_PATH));
        let c = consent("install_selected", &["claude"]);
        assert!(matches!(decide(Some(&f), Some(&c), false, PaneState::IdleEmpty), Decision::Type { .. }));
    }

    /// FIX1 bar 1 (review r1 finding 1): only a recorded yes that names claude starts Claude. An upgrader who already
    /// had Claude and never saw the consent screen has no consent file: nothing is typed.
    #[test]
    fn no_recorded_yes_never_types() {
        for verdict in ["present", "installed"] {
            let f = install("done", verdict, true, Some(UNIX_PATH));
            // absent
            assert_eq!(decide(Some(&f), None, false, PaneState::IdleEmpty), Decision::Skip(SkipReason::ConsentMissing), "{verdict}: absent");
            // closed, not now, unknown word, selected without claude
            for (d, sel) in [("closed", vec!["claude"]), ("not_now", vec!["claude"]), ("unreadable", vec![]), ("install_selected", vec!["codex"])] {
                let c = consent(d, &sel);
                assert!(!matches!(decide(Some(&f), Some(&c), false, PaneState::IdleEmpty), Decision::Type { .. }), "{verdict}: {d} {sel:?}");
            }
            // selected with claude: the only yes
            let c = consent("install_selected", &["claude"]);
            assert!(matches!(decide(Some(&f), Some(&c), false, PaneState::IdleEmpty), Decision::Type { .. }), "{verdict}: yes");
        }
    }

    #[test]
    fn second_start_does_not_type() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        assert_eq!(decide(Some(&f), Some(&YES), true, PaneState::IdleEmpty), Decision::Skip(SkipReason::AlreadyTyped));
    }

    #[test]
    fn declined_in_any_form_never_types() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        for (d, sel) in [("not_now", vec![]), ("closed", vec![]), ("install_selected", vec!["codex", "agy"]), ("not_now", vec!["claude"])] {
            let c = consent(d, &sel);
            assert!(
                matches!(decide(Some(&f), Some(&c), false, PaneState::IdleEmpty), Decision::Skip(SkipReason::ConsentVeto(_))),
                "{d} {sel:?}"
            );
        }
        // unticked in the engine file itself, or verdict declined
        let unticked = install("done", "declined", false, None);
        assert!(matches!(decide(Some(&unticked), Some(&YES), false, PaneState::IdleEmpty), Decision::Skip(SkipReason::ClaudeNotSelected)));
        let sel_but_declined = install("done", "declined", true, None);
        assert!(matches!(
            decide(Some(&sel_but_declined), Some(&YES), false, PaneState::IdleEmpty),
            Decision::Skip(SkipReason::ClaudeNotUsable(_))
        ));
    }

    #[test]
    fn busy_or_unknown_terminal_never_types_and_is_not_a_marker_event() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        assert_eq!(decide(Some(&f), Some(&YES), false, PaneState::Busy), Decision::Skip(SkipReason::PaneBusy));
        assert_eq!(decide(Some(&f), Some(&YES), false, PaneState::Unknown), Decision::Skip(SkipReason::PaneUnknown));
    }

    #[test]
    fn no_file_or_running_or_unusable_verdicts_type_nothing() {
        assert_eq!(decide(None, None, false, PaneState::IdleEmpty), Decision::Skip(SkipReason::NoInstallFile));
        let running = install("running", "installed", true, Some(UNIX_PATH));
        assert_eq!(decide(Some(&running), Some(&YES), false, PaneState::IdleEmpty), Decision::Skip(SkipReason::InstallRunning));
        for v in ["failed", "timed_out", "pending", "running", "declined", "weird"] {
            let f = install("done", v, true, Some(UNIX_PATH));
            assert!(
                matches!(decide(Some(&f), Some(&YES), false, PaneState::IdleEmpty), Decision::Skip(SkipReason::ClaudeNotUsable(_))),
                "{v}"
            );
        }
        let no_path = install("done", "installed", true, None);
        assert!(matches!(decide(Some(&no_path), Some(&YES), false, PaneState::IdleEmpty), Decision::Skip(SkipReason::ClaudeNotUsable(_))));
        let mut no_claude = install("done", "installed", true, Some(UNIX_PATH));
        no_claude.clis.remove("claude");
        assert_eq!(decide(Some(&no_claude), Some(&YES), false, PaneState::IdleEmpty), Decision::Skip(SkipReason::ClaudeNotListed));
    }

    // ---- path plausibility ----------------------------------------------------------------------------------

    #[test]
    fn only_an_absolute_claude_binary_path_is_accepted() {
        for ok in [UNIX_PATH, WIN_PATH, "/Users/한글 이름/.local/bin/claude", "C:\\Users\\user name\\.local\\bin\\CLAUDE.EXE", "\\\\srv\\share\\claude.exe"] {
            assert!(plausible_claude_path(ok).is_ok(), "{ok}");
        }
        for bad in [
            "claude",
            "./claude",
            "~/.local/bin/claude",
            "/Users/user/.local/bin/claude; rm -rf ~",
            "/Users/user/.local/bin/claude\n/bin/sh",
            "/Users/user/.local/bin/notclaude",
            "/Users/user/.local/bin/",
            "",
            "C:\\x\\codex.exe",
        ] {
            assert!(plausible_claude_path(bad).is_err(), "{bad:?}");
        }
    }

    // ---- the typed line -------------------------------------------------------------------------------------

    #[test]
    fn posix_line_has_account_dir_prefix_and_quoted_full_path() {
        let l = launch_line(ShellKind::Posix, UNIX_PATH, "/Users/user/.cys/claude").unwrap();
        assert_eq!(l, "CLAUDE_CONFIG_DIR='/Users/user/.cys/claude' '/Users/user/.local/bin/claude' --dangerously-skip-permissions");
    }

    #[test]
    fn posix_quoting_survives_space_korean_and_single_quote() {
        let l = launch_line(ShellKind::Posix, "/Users/김 철수/it's/.local/bin/claude", "/Users/김 철수/.cys/claude").unwrap();
        assert_eq!(
            l,
            "CLAUDE_CONFIG_DIR='/Users/김 철수/.cys/claude' '/Users/김 철수/it'\\''s/.local/bin/claude' --dangerously-skip-permissions"
        );
    }

    #[test]
    fn powershell_line_sets_env_and_calls_with_ampersand() {
        let l = launch_line(ShellKind::PowerShell, WIN_PATH, "C:\\Users\\user\\.cys\\claude").unwrap();
        assert_eq!(
            l,
            "$env:CLAUDE_CONFIG_DIR='C:\\Users\\user\\.cys\\claude'; & 'C:\\Users\\user\\.local\\bin\\claude.exe' --dangerously-skip-permissions"
        );
        let q = launch_line(ShellKind::PowerShell, "C:\\Users\\user\\o'brien\\.local\\bin\\claude.exe", "C:\\Users\\user\\o'brien\\.cys\\claude").unwrap();
        assert!(q.contains("'C:\\Users\\user\\o''brien\\.local\\bin\\claude.exe'"), "{q}");
    }

    #[test]
    fn cmd_line_uses_set_and_double_quotes_and_refuses_percent_and_quote() {
        let l = launch_line(ShellKind::Cmd, WIN_PATH, "C:\\Users\\user\\.cys\\claude").unwrap();
        assert_eq!(
            l,
            "set \"CLAUDE_CONFIG_DIR=C:\\Users\\user\\.cys\\claude\" && \"C:\\Users\\user\\.local\\bin\\claude.exe\" --dangerously-skip-permissions"
        );
        assert!(launch_line(ShellKind::Cmd, "C:\\100%\\claude.exe", "C:\\a").is_err());
        assert!(launch_line(ShellKind::Cmd, "C:\\a\"b\\claude.exe", "C:\\a").is_err());
    }

    #[test]
    fn lines_refuse_control_characters_and_implausible_paths() {
        assert!(launch_line(ShellKind::Posix, UNIX_PATH, "/a\nb").is_err());
        assert!(launch_line(ShellKind::Posix, "/x/claude\n/bin/sh", "/a").is_err());
        assert!(launch_line(ShellKind::Posix, "/x/other", "/a").is_err());
        assert!(launch_line(ShellKind::Posix, UNIX_PATH, "relative/dir").is_err(), "account dir must be absolute");
    }

    #[test]
    fn shell_kind_follows_the_shell_name() {
        assert_eq!(shell_kind_for("C:\\Windows\\System32\\cmd.exe", true), ShellKind::Cmd);
        assert_eq!(shell_kind_for("cmd", false), ShellKind::Cmd);
        assert_eq!(shell_kind_for("powershell.exe", true), ShellKind::PowerShell);
        assert_eq!(shell_kind_for("C:\\Program Files\\PowerShell\\7\\pwsh.exe", true), ShellKind::PowerShell);
        assert_eq!(shell_kind_for("", true), ShellKind::PowerShell, "Windows default shell is powershell.exe");
        assert_eq!(shell_kind_for("/bin/zsh", false), ShellKind::Posix);
        assert_eq!(shell_kind_for("", false), ShellKind::Posix);
    }

    // ---- the failure line -----------------------------------------------------------------------------------

    #[test]
    fn failure_line_names_what_was_tried_and_the_full_path_on_one_line() {
        for kind in [ShellKind::Posix, ShellKind::PowerShell, ShellKind::Cmd] {
            let l = failure_line(kind, UNIX_PATH, "the file is not there");
            assert!(!l.contains('\n') && !l.contains('\r'), "{kind:?}: one line");
            assert!(l.contains(UNIX_PATH) && l.contains("--dangerously-skip-permissions") && l.contains("the file is not there"), "{kind:?}: {l}");
        }
        assert!(failure_line(ShellKind::Posix, UNIX_PATH, "x").starts_with("echo '"));
        assert!(failure_line(ShellKind::PowerShell, WIN_PATH, "x").starts_with("Write-Host '"));
        assert!(failure_line(ShellKind::Cmd, WIN_PATH, "x").starts_with("echo "));
    }

    #[test]
    fn failure_line_quotes_hostile_text() {
        let l = failure_line(ShellKind::Posix, "/Users/user/o'brien/.local/bin/claude", "it's \"gone\"; rm -rf ~\nnext");
        assert!(!l.contains('\n'));
        assert_eq!(l.matches('\'').count() % 2, 0, "balanced quotes: {l}");
        let c = failure_line(ShellKind::Cmd, "C:\\a&b\\claude.exe", "x | y > z");
        for bad in ['&', '|', '>', '<', '^'] {
            assert!(!c.contains(bad), "cmd metacharacter {bad} left in {c}");
        }
    }

    // ---- plan -----------------------------------------------------------------------------------------------

    fn input<'a>(
        f: Option<&'a InstallFile>,
        c: Option<&'a ConsentFile>,
        typed: bool,
        pane: PaneState,
        pre: &'a dyn Fn(&str) -> Result<(), String>,
    ) -> PlanInput<'a> {
        PlanInput { install: f, consent: c, typed_marker: typed, failure_run: None, pane, shell: ShellKind::Posix, account_dir: "/Users/user/.cys/claude", preflight: pre }
    }

    #[test]
    fn plan_types_the_full_path_line_when_everything_agrees() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        let c = consent("install_selected", &["claude"]);
        match plan(&input(Some(&f), Some(&c), false, PaneState::IdleEmpty, &ok_pre)) {
            Action::Type { line, run_id } => {
                assert!(line.starts_with("CLAUDE_CONFIG_DIR='/Users/user/.cys/claude' '/Users/user/.local/bin/claude'"), "{line}");
                assert_eq!(run_id, "20261202T061500Z-1");
            }
            other => panic!("expected Type, got {other:?}"),
        }
    }

    #[test]
    fn plan_types_nothing_for_every_skip_case() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        assert_eq!(plan(&input(Some(&f), Some(&YES), true, PaneState::IdleEmpty, &ok_pre)), Action::Nothing(SkipReason::AlreadyTyped));
        assert_eq!(plan(&input(Some(&f), Some(&YES), false, PaneState::Busy, &ok_pre)), Action::Nothing(SkipReason::PaneBusy));
        let c = consent("not_now", &[]);
        assert!(matches!(plan(&input(Some(&f), Some(&c), false, PaneState::IdleEmpty, &ok_pre)), Action::Nothing(SkipReason::ConsentVeto(_))));
        let hostile = install("done", "installed", true, Some("/x/claude; rm -rf ~"));
        assert!(matches!(plan(&input(Some(&hostile), Some(&YES), false, PaneState::IdleEmpty, &ok_pre)), Action::Nothing(SkipReason::UnsafePath(_))));
    }

    #[test]
    fn plan_shows_one_failure_line_per_run_when_the_binary_cannot_start() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        let gone = |_: &str| Err::<(), String>("the file is not there".to_string());
        match plan(&input(Some(&f), Some(&YES), false, PaneState::IdleEmpty, &gone)) {
            Action::ShowFailure { line, run_id, .. } => {
                assert!(line.contains(UNIX_PATH) && line.contains("not there"), "{line}");
                assert_eq!(run_id, "20261202T061500Z-1");
            }
            other => panic!("expected ShowFailure, got {other:?}"),
        }
        let mut again = input(Some(&f), Some(&YES), false, PaneState::IdleEmpty, &gone);
        again.failure_run = Some("20261202T061500Z-1");
        assert_eq!(plan(&again), Action::Nothing(SkipReason::FailureAlreadyShown));
        again.failure_run = Some("some-older-run");
        assert!(matches!(plan(&again), Action::ShowFailure { .. }), "a new run may show its own line");
    }

    #[test]
    fn plan_shows_nothing_into_a_busy_terminal_even_for_the_failure_line() {
        let f = install("done", "installed", true, Some(UNIX_PATH));
        let gone = |_: &str| Err::<(), String>("gone".to_string());
        assert_eq!(plan(&input(Some(&f), Some(&YES), false, PaneState::Busy, &gone)), Action::Nothing(SkipReason::PaneBusy));
    }

    // ---- check_binary and the markers ----------------------------------------------------------------------

    #[test]
    fn check_binary_accepts_only_an_existing_executable_file() {
        let d = sandbox("bin");
        assert!(check_binary(&d.join("missing")).is_err());
        assert!(check_binary(&d).is_err(), "a folder is not a binary");
        let f = d.join("claude");
        std::fs::write(&f, b"#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(check_binary(&f).is_err(), "not executable");
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(check_binary(&f).is_ok());
    }

    #[test]
    fn type_once_marker_is_exclusive_create() {
        let d = sandbox("marker");
        let m = d.join(".cys").join("claude-autostart.json");
        assert_eq!(claim_typed(&m, "run-1", "2026-12-02T06:15:41Z"), Ok(true), "first start claims");
        assert_eq!(claim_typed(&m, "run-1", "2026-12-02T06:16:00Z"), Ok(false), "second start does not");
        assert_eq!(claim_typed(&m, "run-2", "2026-12-02T07:00:00Z"), Ok(false), "a later install run does not re-arm it");
        let text = std::fs::read_to_string(&m).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["run_id"], "run-1");
        assert_eq!(v["state"], "typed");
    }

    #[test]
    fn failure_marker_is_remembered_per_run() {
        let d = sandbox("failmarker");
        let m = d.join("claude-autostart-failure.json");
        assert_eq!(failure_run_recorded(&m), None);
        record_failure(&m, "run-1", "2026-12-02T06:15:41Z").unwrap();
        assert_eq!(failure_run_recorded(&m).as_deref(), Some("run-1"));
        record_failure(&m, "run-2", "2026-12-02T07:00:00Z").unwrap();
        assert_eq!(failure_run_recorded(&m).as_deref(), Some("run-2"));
        std::fs::write(&m, b"garbage").unwrap();
        assert_eq!(failure_run_recorded(&m), None, "a broken marker reads as none");
    }
}
