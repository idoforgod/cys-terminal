//! 0156 codex-channel, slice 1: hand a queued body to a Codex seat through `codex queue` when the pane holds the typed path.
//!
//! Design page: round/_evidence/0156-channel/SCOPE-SLICE1.md (sha16 030858ad881f9f0c); rulings D1-D5, R6-R10 of the head.
#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `codex --version` values the channel is allowed to run against (measured: 0.174.0 and 0.175.0).
pub(crate) const ALLOWED_VERSIONS: &[&str] = &["0.174.0", "0.175.0"];
/// The `codex queue` child gets this long, then it is killed and the outcome is UNKNOWN (ruling R6: 20 s, not 5).
pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest body handed over (rig 1g measured 256 KB).
pub(crate) const MAX_BODY_BYTES: usize = 256 * 1024;
/// `via` of the `queue.handed_over` event and of the handed-over list rows.
pub(crate) const VIA: &str = "codex-queue";
/// Rows kept per seat in the handed-over list.
pub(crate) const HANDED_LIST_MAX: usize = 20;
const HANDOVER_ENABLED_BY_DEFAULT: bool = false;

/// Why the channel stays off for one attempt. Always shown to the sender side as `codex_channel: "off:<code>"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Off {
    NotMacos,
    NoAgentProcess,
    AmbiguousAgent,
    VersionUnreadable,
    VersionNotAllowed(String),
    BodyEmpty,
    BodyTooLarge,
    BodyHasNul,
    NoThread,
    ThreadAmbiguous(usize),
    ForeignHome,
    LookupFailed,
    /// `codex queue` answered rc 1 with its own no-rollout text: proven not queued.
    NotQueued,
    IntentWriteFailed,
    IdentityChanged,
}

impl Off {
    /// The wire code: `not_macos`, `no_agent_process`, `codex_version_unreadable`, `codex_version_not_allowed(<v>)`,
    /// `body_empty`, `body_too_large`, `body_has_nul`, `codex_no_thread`, `codex_thread_ambiguous(<n>)`,
    /// `codex_home_foreign`, `codex_lookup_failed`, `codex_not_queued`.
    pub(crate) fn code(&self) -> String {
        match self {
            Self::NotMacos => "not_macos",
            Self::NoAgentProcess => "no_agent_process",
            Self::AmbiguousAgent => "codex_agent_ambiguous",
            Self::VersionUnreadable => "codex_version_unreadable",
            Self::VersionNotAllowed(v) => return format!("codex_version_not_allowed({v})"),
            Self::BodyEmpty => "body_empty",
            Self::BodyTooLarge => "body_too_large",
            Self::BodyHasNul => "body_has_nul",
            Self::NoThread => "codex_no_thread",
            Self::ThreadAmbiguous(n) => return format!("codex_thread_ambiguous({n})"),
            Self::ForeignHome => "codex_home_foreign",
            Self::LookupFailed => "codex_lookup_failed",
            Self::NotQueued => "codex_not_queued",
            Self::IntentWriteFailed => "codex_intent_write_failed",
            Self::IdentityChanged => "codex_identity_changed",
        }.into()
    }
}

/// One Codex thread: the `CODEX_HOME` it lives in and its uuid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Thread {
    pub home: PathBuf,
    pub uuid: String,
}

/// What `lsof -p <pid> -Fn` shows of one process: open `<HOME>/thread-writer-locks/<uuid>.lock` files and open
/// `<HOME>/sessions/.../rollout-<ts>-<uuid>.jsonl` files, each as (HOME, uuid), duplicates removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LockScan {
    pub locks: Vec<(PathBuf, String)>,
    pub rollouts: Vec<(PathBuf, String)>,
}

/// Facts about a Codex home that only the file system can answer (injected so the pure decision stays testable).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HomeFacts {
    pub sessions_dir: bool,
    pub owned_by_daemon: bool,
}

impl Default for HomeFacts {
    fn default() -> Self {
        HomeFacts { sessions_dir: true, owned_by_daemon: true }
    }
}

/// The seat's agent process, read fresh for every attempt (never cached).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AgentProc {
    pub pid: u32,
    /// The pid's own executable path; the child is this binary, never `codex` from PATH.
    pub exe: PathBuf,
}

/// What the `codex queue` child did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CliRun {
    pub rc: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub spawn_error: Option<String>,
}

/// The only three things the daemon concludes from a `codex queue` run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// rc 0 and stdout exactly `Queued message <uuid> for thread <the requested thread>.`: in Codex's own queue (NOT arrival).
    Accepted,
    /// rc 1 with Codex's no-rollout text for the requested thread: proven not queued, the row stays.
    NotQueued(String),
    /// Anything else (timeout, kill, spawn error, other rc, other text): it may be queued. Never re-handed, never typed.
    Unknown(String),
}

/// Everything the channel needs from the machine. Production = [`RealEnv`]; tests install a fake with [`install_env`].
pub(crate) trait Env: Send + Sync {
    #[cfg(test)]
    fn handover_enabled(&self) -> bool { true }
    #[cfg(all(test, windows))]
    fn simulate_mac_persistence(&self) -> bool { false }

    fn is_macos(&self) -> bool;
    fn now(&self) -> Instant;
    fn agent_proc(&self, s: &crate::state::Surface) -> Option<AgentProc>;
    fn select_agent(&self, s: &crate::state::Surface) -> Result<AgentProc, Off> {
        self.agent_proc(s).ok_or(Off::NoAgentProcess)
    }
    fn lsof(&self, pid: u32) -> Result<String, String>;
    fn home_facts(&self, home: &Path) -> HomeFacts;
    /// Raw stdout of `<exe> --version`.
    fn version(&self, exe: &Path) -> Result<String, String>;
    /// Run `<exe> <argv>` with `CODEX_HOME=<codex_home>` in the child's environment, kill it after `timeout`.
    fn run_cli(&self, exe: &Path, codex_home: &Path, argv: &[String], timeout: Duration) -> CliRun;
}

/// Production environment; process discovery and child I/O are off the queue tick.
pub(crate) struct RealEnv;

impl Env for RealEnv {
    fn is_macos(&self) -> bool {
        cfg!(target_os = "macos")
    }
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn agent_proc(&self, s: &crate::state::Surface) -> Option<AgentProc> {
        self.select_agent(s).ok()
    }
    fn select_agent(&self, s: &crate::state::Surface) -> Result<AgentProc, Off> {
        let (agent, bin) = s.agent_meta.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or(Off::NoAgentProcess)?;
        if agent != "codex" {
            return Err(Off::NoAgentProcess);
        }
        let mut sys = sysinfo::System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let observed = crate::governance::collect_descendants(&sys, s.pid);
        #[cfg(test)]
        let observed = tests::order_fixture_descendants(s.pid, observed);
        let mut matches = observed.into_iter().filter(|(_, cmd)| crate::governance::cmdline_matches_agent(cmd, &bin));
        let (pid, _) = matches.next().ok_or(Off::NoAgentProcess)?;
        if matches.next().is_some() {
            // The seat records an agent kind and binary, not a descendant PID.
            return Err(Off::AmbiguousAgent);
        }
        let exe = sys.process(sysinfo::Pid::from_u32(pid)).and_then(|process| process.exe())
            .filter(|exe| exe.is_absolute()).ok_or(Off::NoAgentProcess)?.to_path_buf();
        Ok(AgentProc { pid, exe })
    }
    fn lsof(&self, pid: u32) -> Result<String, String> {
        probe_output(Path::new("/usr/sbin/lsof"), &["-p".into(), pid.to_string(), "-Fn".into()])
    }
    fn home_facts(&self, home: &Path) -> HomeFacts {
        #[cfg(unix)]
        let owned_by_daemon = {
            use std::os::unix::fs::MetadataExt;
            std::fs::symlink_metadata(home).is_ok_and(|m| m.is_dir() && m.uid() == unsafe { libc::geteuid() })
        };
        #[cfg(not(unix))]
        let owned_by_daemon = false;
        HomeFacts { sessions_dir: home.join("sessions").is_dir(), owned_by_daemon }
    }
    fn version(&self, exe: &Path) -> Result<String, String> {
        probe_output(exe, &["--version".into()])
    }
    fn run_cli(&self, exe: &Path, codex_home: &Path, argv: &[String], timeout: Duration) -> CliRun {
        command_output(exe, argv, &child_env(codex_home), timeout)
    }
}

fn command_output(exe: &Path, argv: &[String], vars: &[(String, String)], limit: Duration) -> CliRun {
    use crate::state::HideConsole;
    use tokio::io::AsyncReadExt;
    use std::process::Stdio;

    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(err) => return CliRun { spawn_error: Some(err.to_string()), ..CliRun::default() },
    };
    rt.block_on(async {
        let mut command = tokio::process::Command::new(exe);
        command.args(argv).envs(vars.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .kill_on_drop(true).hide_console();
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => return CliRun { spawn_error: Some(err.to_string()), ..CliRun::default() },
        };
        const OUTPUT_LIMIT: u64 = 1024 * 1024;
        let mut stdout = child.stdout.take().expect("piped stdout").take(OUTPUT_LIMIT + 1);
        let mut stderr = child.stderr.take().expect("piped stderr").take(OUTPUT_LIMIT + 1);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let waited = tokio::time::timeout(limit, async {
            tokio::try_join!(child.wait(), stdout.read_to_end(&mut out), stderr.read_to_end(&mut err))
        }).await;
        match waited {
            Ok(Ok((status, a, b))) if a as u64 <= OUTPUT_LIMIT && b as u64 <= OUTPUT_LIMIT => CliRun {
                rc: status.code(),
                stdout: String::from_utf8_lossy(&out).into_owned(),
                stderr: String::from_utf8_lossy(&err).into_owned(),
                ..CliRun::default()
            },
            Ok(_) => {
                let _ = child.kill().await;
                CliRun { spawn_error: Some("child output unavailable or oversized".into()), ..CliRun::default() }
            }
            Err(_) => {
                let _ = child.kill().await;
                CliRun { timed_out: true, ..CliRun::default() }
            }
        }
    })
}

fn probe_output(exe: &Path, argv: &[String]) -> Result<String, String> {
    let run = command_output(exe, argv, &[], Duration::from_secs(5));
    if run.rc == Some(0) && !run.timed_out && run.spawn_error.is_none() {
        Ok(run.stdout)
    } else {
        Err("Codex identity probe did not complete successfully".into())
    }
}

#[cfg(test)]
type TestEnvs = std::collections::BTreeMap<PathBuf, Arc<dyn Env>>;
#[cfg(test)]
static TEST_ENVS: std::sync::Mutex<TestEnvs> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The production machine.
pub(crate) fn env() -> Arc<dyn Env> {
    Arc::new(RealEnv)
}

#[cfg(test)]
pub(crate) fn env_for(daemon: &crate::state::Daemon) -> Arc<dyn Env> {
    if let Some(env) = TEST_ENVS.lock().unwrap_or_else(|e| e.into_inner())
        .get(&daemon.socket_path).cloned()
    {
        return env;
    }
    env()
}

#[cfg(test)]
pub(crate) fn install_env(daemon: &Arc<crate::state::Daemon>, env: Arc<dyn Env>) -> EnvGuard {
    #[cfg(all(test, windows))]
    let simulate = env.simulate_mac_persistence();
    let guard = install_real_writers(daemon, env);
    #[cfg(all(test, windows))]
    let guard = {
        let mut guard = guard;
        guard.1 = simulate.then(|| mac_sync::enable(daemon));
        guard
    };
    guard
}

#[cfg(test)]
pub(crate) fn install_real_writers(daemon: &crate::state::Daemon, env: Arc<dyn Env>) -> EnvGuard {
    let key = daemon.socket_path.clone();
    let mut envs = TEST_ENVS.lock().unwrap_or_else(|e| e.into_inner());
    assert!(!envs.contains_key(&key), "duplicate fixture environment: {key:?}");
    envs.insert(key.clone(), env);
    EnvGuard(key, #[cfg(all(test, windows))] None)
}

#[cfg(test)]
pub(crate) struct EnvGuard(PathBuf, #[cfg(all(test, windows))] Option<mac_sync::Guard>);

#[cfg(test)]
impl Drop for EnvGuard {
    fn drop(&mut self) {
        TEST_ENVS.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// Is `why` (a `BLOCKED_*` text) one of the two pane-size holds the channel may take over? (alt_screen, prompt_unknown)
pub(crate) fn candidate_reason(why: &str) -> bool {
    matches!(why, crate::governance::BLOCKED_ALT_SCREEN | crate::governance::BLOCKED_PROMPT_UNKNOWN)
}

/// Body gate: empty, over [`MAX_BODY_BYTES`] and NUL-carrying bodies stay on the old path. A leading `-`, `/` or `!` is fine.
pub(crate) fn check_body(body: &str) -> Result<(), Off> {
    if body.is_empty() {
        return Err(Off::BodyEmpty);
    }
    if body.len() > MAX_BODY_BYTES {
        return Err(Off::BodyTooLarge);
    }
    if body.as_bytes().contains(&0) {
        return Err(Off::BodyHasNul);
    }
    Ok(())
}

/// The `codex queue` arguments for one body. The `--message=<body>` form is mandatory: `--message <body>` with a body that
/// starts with `-` fails in clap (rc 2, measured in check 0).
pub(crate) fn cli_argv(thread: &str, body: &str) -> Vec<String> {
    vec!["queue".into(), "--thread".into(), thread.into(), format!("--message={body}")]
}

/// The environment of the child: `CODEX_HOME` set explicitly to the thread's own home, nothing else added.
pub(crate) fn child_env(home: &Path) -> Vec<(String, String)> {
    vec![("CODEX_HOME".into(), home.to_string_lossy().into_owned())]
}

/// `codex --version` stdout (`codex-cli X.Y.Z` on the first line) -> `X.Y.Z`.
pub(crate) fn parse_version(stdout: &str) -> Option<String> {
    let version = stdout.lines().next()?.strip_prefix("codex-cli ")?;
    let mut fields = version.split('.');
    for _ in 0..3 {
        let part = fields.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    fields.next().is_none().then(|| version.to_owned())
}

pub(crate) fn version_allowed(version: &str) -> bool {
    ALLOWED_VERSIONS.contains(&version)
}

fn valid_uuid(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| {
        if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() }
    })
}

/// Parse `lsof -p <pid> -Fn` output.
pub(crate) fn scan_lsof(out: &str) -> LockScan {
    let mut scan = LockScan::default();
    for path in out.lines().filter_map(|line| line.strip_prefix('n')) {
        let path = Path::new(path);
        let Some(parent) = path.parent() else { continue };
        let Some(file) = path.file_name().and_then(|v| v.to_str()) else { continue };
        if parent.ends_with("thread-writer-locks") {
            if let (Some(home), Some(id)) = (parent.parent(), file.strip_suffix(".lock").filter(|id| valid_uuid(id))) {
                let lock = (home.to_path_buf(), id.to_owned());
                if !scan.locks.contains(&lock) {
                    scan.locks.push(lock);
                }
            }
        } else if file.starts_with("rollout-") {
            let Some(stem) = file.strip_suffix(".jsonl") else { continue };
            let Some(id) = stem.get(stem.len().saturating_sub(36)..).filter(|id| valid_uuid(id)) else { continue };
            let Some(sessions) = parent.ancestors().nth(3).filter(|p| p.ends_with("sessions")) else { continue };
            let Some(home) = sessions.parent() else { continue };
            let rollout = (home.to_path_buf(), id.to_owned());
            if !scan.rollouts.contains(&rollout) {
                scan.rollouts.push(rollout);
            }
        }
    }
    scan
}

/// Exactly ONE open thread lock with a matching open rollout of the same home and uuid, in an absolute, `..`-free home that
/// has a `sessions/` folder and belongs to the daemon's user. 0 locks / no rollout = `NoThread`; 2+ = `ThreadAmbiguous`.
pub(crate) fn pick_thread(scan: &LockScan, facts: &dyn Fn(&Path) -> HomeFacts) -> Result<Thread, Off> {
    let [(home, uuid)] = scan.locks.as_slice() else {
        return Err(if scan.locks.is_empty() { Off::NoThread } else { Off::ThreadAmbiguous(scan.locks.len()) });
    };
    if scan.rollouts.is_empty() {
        return Err(Off::NoThread);
    }
    if !home.is_absolute()
        || home.to_str().is_none()
        || home.components().any(|p| p == std::path::Component::ParentDir)
        || scan.rollouts.as_slice() != [(home.clone(), uuid.clone())]
    {
        return Err(Off::ForeignHome);
    }
    let info = facts(home);
    if !info.owned_by_daemon || !info.sessions_dir {
        return Err(Off::ForeignHome);
    }
    Ok(Thread { home: home.clone(), uuid: uuid.clone() })
}

/// What a finished (or failed) `codex queue` run proves. Evidence of acceptance is rc 0 plus the exact stdout line, nothing else.
pub(crate) fn classify(run: &CliRun, thread: &str) -> Outcome {
    if run.timed_out {
        return Outcome::Unknown("timeout".into());
    }
    if run.spawn_error.is_some() {
        return Outcome::Unknown("spawn_error".into());
    }
    let success = run.stdout.strip_suffix('\n').unwrap_or(&run.stdout);
    if run.rc == Some(0) && success.strip_prefix("Queued message ")
        .and_then(|s| s.split_once(" for thread "))
        .is_some_and(|(id, target)| valid_uuid(id) && target.strip_suffix('.') == Some(thread))
    {
        return Outcome::Accepted;
    }
    let refusal = format!("Error: failed to queue session message: thread/queue/add failed: failed to read thread: invalid thread-store request: no rollout found for thread id {thread} (code -32603)");
    if run.rc == Some(1) && run.stdout.is_empty() && run.stderr.strip_suffix('\n').unwrap_or(&run.stderr) == refusal {
        return Outcome::NotQueued("no_rollout".into());
    }
    Outcome::Unknown("unrecognized_cli_outcome".into())
}

use crate::state::{Daemon, InjectGuard, InjectReservation, PersistedWriteHold, QueueHold, QueueHoldKind, Surface};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

const WORKERS: usize = 4;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub(crate) const IN_FLIGHT: &str = "handover_in_flight(codex queue)";

#[derive(Default)]
pub(crate) struct Seat {
    busy: bool,
    off: Option<(String, Off, Instant, usize)>,
    history: VecDeque<Value>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
enum HandoverPhase {
    Preparing,
    Armed,
    RollingBack,
    Outcome { terminal: Value },
    TerminalRecorded { terminal: Value },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct HandoverCheckpoint {
    surface_id: Option<u64>,
    members: std::collections::BTreeMap<String, String>,
    #[serde(flatten)]
    phase: HandoverPhase,
}

impl HandoverCheckpoint {
    pub(crate) fn is_preparing(&self) -> bool {
        matches!(self.phase, HandoverPhase::Preparing)
    }
}

struct LiveHandover {
    surface: Arc<Surface>,
    guard: Arc<InjectGuard>,
    outstanding_wal_rows: Vec<Value>,
    launched: bool,
}

enum HandoverOwner {
    Live(LiveHandover),
    Recovered { before_seq: u64, conflict: bool },
}

pub(crate) struct OwnedHandover {
    owner: HandoverOwner,
    pending: Option<Settlement>,
    retrying: bool,
    failures: u32,
    retry_at: Option<Instant>,
}

impl OwnedHandover {
    fn live(&self) -> Option<&LiveHandover> {
        match &self.owner {
            HandoverOwner::Live(live) => Some(live),
            HandoverOwner::Recovered { .. } => None,
        }
    }
}

struct Settlement {
    record: PersistedWriteHold,
    terminal: Option<Value>,
    terminal_saved: bool,
    checkpointed: bool,
    recovered: bool,
    retry_off: Option<Off>,
}

fn member_seq(id: &str) -> Option<u64> {
    let (second, sequence) = id.strip_prefix('q')?.split_once('.')?;
    u64::from_str_radix(second, 16).ok()?;
    sequence.parse().ok()
}

pub(crate) fn protected_sequences(
    holds: &std::collections::HashMap<String, PersistedWriteHold>,
) -> impl Iterator<Item = u64> + '_ {
    holds.values().filter(|h| h.kind == "handover")
        .flat_map(|h| h.entry_ids.iter().filter_map(|id| member_seq(id)))
}

fn member_digest(row: &Value) -> String {
    crate::delivery::digest_text(&json!([
        row["id"], row["seq"], row["text"], row["from"], row["origin"]
    ]).to_string())
}

pub(crate) fn boot_wal_conflicts(
    holds: &std::collections::HashMap<String, PersistedWriteHold>,
    active: &[Value],
    expired: &[Value],
) -> std::collections::BTreeSet<String> {
    let mut seen = std::collections::HashMap::new();
    let mut conflicts = std::collections::BTreeSet::new();
    for row in active.iter().chain(expired) {
        let Some(id) = row["id"].as_str() else { continue };
        if holds.get(id).is_some_and(|h| h.kind == "handover") {
            let digest = member_digest(row);
            if seen.insert(id, digest.clone()).is_some_and(|prior| prior != digest) {
                conflicts.insert(id.to_string());
            }
        }
    }
    conflicts
}

pub(crate) fn recover_work(
    holds: &std::collections::HashMap<String, PersistedWriteHold>,
    active: &[Value],
    expired: &[Value],
    conflicts: &std::collections::BTreeSet<String>,
    seq_seed: u64,
) -> std::collections::BTreeMap<String, OwnedHandover> {
    let mut work = std::collections::BTreeMap::new();
    for hold in holds.values().filter(|h| h.kind == "handover") {
        work.entry(hold.request_id.clone()).or_insert_with(|| {
            let mut record = hold.clone();
            let legacy = record.handover.is_none();
            let matching = active.iter().chain(expired).filter(|row| {
                row["id"].as_str().is_some_and(|id| record.entry_ids.iter().any(|member| member == id))
            });
            if legacy {
                let rows: Vec<_> = matching.collect();
                record.handover = Some(HandoverCheckpoint {
                    surface_id: rows.first().and_then(|row| row["surface_id"].as_u64()),
                    members: rows.iter().filter_map(|row| {
                        Some((row["id"].as_str()?.to_string(), member_digest(row)))
                    }).collect(),
                    phase: HandoverPhase::Armed,
                });
            }
            let phase = &record.handover.as_ref().unwrap().phase;
            let (terminal, terminal_saved, checkpointed, recovered) = match phase {
                HandoverPhase::Outcome { terminal } => (Some(terminal.clone()), false, true, false),
                HandoverPhase::TerminalRecorded { terminal } => (Some(terminal.clone()), true, true, false),
                HandoverPhase::RollingBack => (None, false, true, false),
                HandoverPhase::Preparing | HandoverPhase::Armed => (None, false, false, true),
            };
            let conflict = record.entry_ids.is_empty()
                || record.entry_ids.iter().any(|id| conflicts.contains(id) || holds.get(id) != Some(hold));
            let mut settlement = Settlement { record, terminal, terminal_saved, checkpointed, recovered, retry_off: None };
            if legacy {
                settlement.record.reason = "handover:legacy_recovery".into();
            }
            OwnedHandover {
                owner: HandoverOwner::Recovered { before_seq: seq_seed, conflict },
                pending: Some(settlement),
                retrying: false,
                failures: 0,
                retry_at: None,
            }
        });
    }
    work
}

fn machine(daemon: &Daemon) -> Arc<dyn Env> {
    #[cfg(test)]
    {
        env_for(daemon)
    }
    #[cfg(not(test))]
    {
        let _ = daemon;
        env()
    }
}

pub(crate) fn handover_enabled(daemon: &Daemon) -> bool {
    #[cfg(test)]
    if let Some(env) = TEST_ENVS.lock().unwrap_or_else(|e| e.into_inner())
        .get(&daemon.socket_path).cloned()
    {
        return env.handover_enabled();
    }
    let _ = daemon;
    HANDOVER_ENABLED_BY_DEFAULT
}

pub(crate) fn off_for(s: &Surface, id: &str) -> Option<String> {
    s.codex_channel.lock().unwrap_or_else(|e| e.into_inner()).off.as_ref()
        .filter(|(head, _, _, _)| head == id)
        .map(|(_, why, _, _)| format!("off:{}", why.code()))
}

pub(crate) fn history(s: &Surface) -> Vec<Value> {
    s.codex_channel.lock().unwrap_or_else(|e| e.into_inner()).history.iter().cloned().collect()
}

fn mark_off(daemon: &Daemon, s: &Surface, id: &str, reason: Off, now: Instant) {
    let mut state = s.codex_channel.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(all(test, windows))]
    eprintln!("channel off={}", reason.code());
    let next = state.off.as_ref().filter(|(old, why, _, _)| old == id && why == &reason);
    if let Some((_, _, until, _)) = next {
        if now < *until {
            return;
        }
    }
    let count = next.map_or(0, |(_, _, _, n)| (n + 1).min(2));
    let changed = next.is_none();
    let code = reason.code();
    state.off = Some((id.into(), reason, now + Duration::from_secs([5, 10, 30][count]), count));
    drop(state);
    if changed {
        daemon.queue_blocked_dirty.store(true, Ordering::Release);
        daemon.bus.publish("queue.codex_channel_skipped", "queue", Some(s.id),
            json!({"surface_ref": cys::surface_ref(s.id), "reason": code}));
    }
}

struct Permit {
    daemon: Arc<Daemon>,
    surface: Option<Arc<Surface>>,
    announce: Option<(Option<u64>, Value)>,
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some((surface_id, row)) = self.announce.take() {
            if let Some(surface) = &self.surface {
                let mut state = surface.codex_channel.lock().unwrap_or_else(|e| e.into_inner());
                if state.history.len() >= HANDED_LIST_MAX {
                    state.history.pop_front();
                }
                state.history.push_back(row.clone());
            }
            let event = if row["state"] == "handed_over" { "queue.handed_over" } else { "queue.handover_unknown" };
            self.daemon.bus.publish(event, "queue", surface_id, row);
        }
        if let Some(surface) = &self.surface {
            surface.codex_channel.lock().unwrap_or_else(|e| e.into_inner()).busy = false;
        }
        ACTIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

fn permit(daemon: &Arc<Daemon>, s: Option<&Arc<Surface>>) -> Option<Permit> {
    let mut state = s.map(|surface| surface.codex_channel.lock().unwrap_or_else(|e| e.into_inner()));
    if state.as_ref().is_some_and(|state| state.busy) {
        return None;
    }
    ACTIVE.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < WORKERS).then_some(n + 1)).ok()?;
    if let Some(state) = &mut state {
        state.busy = true;
    }
    Some(Permit { daemon: daemon.clone(), surface: s.cloned(), announce: None })
}

fn find_thread(env: &dyn Env, process: &AgentProc) -> Result<Thread, Off> {
    let raw = env.lsof(process.pid).map_err(|_| Off::LookupFailed)?;
    pick_thread(&scan_lsof(&raw), &|home| env.home_facts(home))
}

fn terminal_row(record: &PersistedWriteHold, thread: Option<&str>, sha: Option<&str>, unknown: bool, reason: Option<&str>) -> Value {
    json!({"entry_ids": record.entry_ids, "request_id": record.request_id,
        "state": if unknown { "unknown" } else { "handed_over" },
        "thread": thread, "via": VIA, "confirmed": false, "body_sha256": sha, "reason": reason})
}

fn queue_hold(record: &PersistedWriteHold) -> QueueHold {
    QueueHold {
        kind: QueueHoldKind::Handover, reason: record.reason.clone(),
        request_id: record.request_id.clone(), entry_ids: record.entry_ids.clone(),
        since: Instant::now(), attempts: 0, next_retry: None,
        envelope: None, notified: true, resume: None, resuming: false,
    }
}

fn release_hold(s: &Surface, record: &PersistedWriteHold, guard: &Arc<InjectGuard>) {
    let mut reservation = s.inject_reservation.lock().unwrap_or_else(|e| e.into_inner());
    if reservation.as_ref().is_some_and(|r| Arc::ptr_eq(&r.guard, guard)) {
        *reservation = None;
    }
    let mut hold = s.queue_hold.lock().unwrap_or_else(|e| e.into_inner());
    if hold.as_ref().is_some_and(|h| h.request_id == record.request_id) {
        *hold = None;
    }
}

fn retain_claim(
    daemon: &Daemon, s: &Arc<Surface>, guard: &Arc<InjectGuard>, record: &PersistedWriteHold, rows: Vec<Value>,
) {
    daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner()).insert(
        record.request_id.clone(),
        OwnedHandover {
            owner: HandoverOwner::Live(LiveHandover {
                surface: s.clone(),
                guard: guard.clone(),
                outstanding_wal_rows: rows,
                launched: false,
            }),
            pending: None, retrying: false, failures: 0, retry_at: None,
        },
    );
}

pub(crate) fn append_outstanding_wal(
    daemon: &Daemon, rows: &mut Vec<Value>, seen: &mut std::collections::HashSet<String>,
) {
    let work = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner());
    for row in work.values().filter_map(OwnedHandover::live).flat_map(|live| &live.outstanding_wal_rows) {
        if row["id"].as_str().is_some_and(|id| seen.insert(id.to_owned())) {
            rows.push(row.clone());
        }
    }
}

pub(crate) fn detached_launches(daemon: &Daemon, surfaces: &[Arc<Surface>]) -> usize {
    let work = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner());
    work.values().filter_map(OwnedHandover::live).filter(|owner| owner.launched
        && !surfaces.iter().any(|seat| Arc::ptr_eq(seat, &owner.surface))).count()
}

fn defer_settlement(daemon: &Daemon, result: Settlement) {
    if let Some(work) = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner())
        .get_mut(&result.record.request_id)
    {
        work.retrying = false;
        work.failures = work.failures.saturating_add(1);
        work.retry_at = Some(Instant::now() + crate::state::queue_hold_backoff(work.failures));
        work.pending = Some(result);
    }
}

fn set_phase(daemon: &Daemon, record: &mut PersistedWriteHold, phase: HandoverPhase) -> std::io::Result<()> {
    let mut holds = daemon.write_holds.lock().unwrap_or_else(|e| e.into_inner());
    if record.entry_ids.is_empty() || !record.entry_ids.iter().all(|id| holds.get(id).is_some_and(|current|
        current.kind == "handover" && current.request_id == record.request_id && current.entry_ids == record.entry_ids))
    {
        return Err(std::io::Error::other("handover no longer owns its exact member set"));
    }
    record.handover.as_mut().expect("channel checkpoint").phase = phase;
    for id in &record.entry_ids {
        holds.insert(id.clone(), record.clone());
    }
    Ok(())
}

fn validate_member(record: &PersistedWriteHold, row: &Value, recovered_before: Option<u64>) -> bool {
    let Some(id) = row["id"].as_str() else { return true };
    if !record.entry_ids.iter().any(|member| member == id) {
        return true;
    }
    let Some(seq) = row["seq"].as_u64() else { return false };
    if recovered_before.is_some_and(|seed| seq >= seed) || member_seq(id).is_some_and(|n| n != seq) {
        return false;
    }
    record.handover.as_ref().unwrap().members.get(id)
        .is_none_or(|digest| *digest == member_digest(row))
}

/// Own the queue snapshot boundary while validating/removing exactly this batch.
/// The hold survives until the subsequent checked WAL write proves both files absent.
fn queue_members(
    daemon: &Daemon, seat: Option<&Arc<Surface>>, record: &PersistedWriteHold,
    recovered_before: Option<u64>, remove: bool,
) -> std::io::Result<usize> {
    let mut restored = daemon.restored_queue.lock().unwrap_or_else(|e| e.into_inner());
    let mut restored_expired = daemon.restored_expired.lock().unwrap_or_else(|e| e.into_inner());
    let surfaces = daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner());
    let mut targets: Vec<_> = surfaces.values().cloned().collect();
    if let Some(seat) = seat.filter(|s| !targets.iter().any(|t| Arc::ptr_eq(t, s))) {
        targets.push(seat.clone());
    }
    let owns_id = |id: &str| record.entry_ids.iter().any(|member| member == id);
    let is_member = |row: &Value| row["id"].as_str().is_some_and(owns_id);
    let valid = |row: &Value| validate_member(record, row, recovered_before);
    if !restored.iter().chain(restored_expired.iter()).all(valid) {
        return Err(std::io::Error::other("handover member identity conflicts with a restored WAL row"));
    }
    let mut seen = std::collections::HashSet::new();
    seen.extend(restored.iter().chain(restored_expired.iter()).filter(|row| is_member(row))
        .filter_map(|row| row["id"].as_str().map(str::to_owned)));
    for target in &targets {
        let q = target.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
        let expired = target.expired_queue.lock().unwrap_or_else(|e| e.into_inner());
        if !q.iter().chain(expired.iter()).filter(|entry| owns_id(&entry.id))
            .all(|entry| valid(&crate::state::queue_entry_row(target.id, &None, entry)))
        {
            return Err(std::io::Error::other("handover member identity conflicts with a live queue row"));
        }
        seen.extend(q.iter().chain(expired.iter()).filter(|entry| owns_id(&entry.id)).map(|entry| entry.id.clone()));
    }
    if !remove {
        return Ok(seen.len());
    }
    restored.retain(|row| !is_member(row));
    restored_expired.retain(|row| !is_member(row));
    for target in targets {
        target.pending_queue.lock().unwrap_or_else(|e| e.into_inner()).retain(|entry| !owns_id(&entry.id));
        target.expired_queue.lock().unwrap_or_else(|e| e.into_inner()).retain(|entry| !owns_id(&entry.id));
    }
    if let Some(OwnedHandover { owner: HandoverOwner::Live(live), .. }) = daemon.codex_handover_work
        .lock().unwrap_or_else(|e| e.into_inner()).get_mut(&record.request_id)
    {
        live.outstanding_wal_rows.clear();
    }
    Ok(seen.len())
}

fn park_rollback(
    daemon: &Daemon, seat: Option<&Arc<Surface>>, record: &PersistedWriteHold, recovered_before: Option<u64>,
) -> std::io::Result<()> {
    let mut restored = daemon.restored_queue.lock().unwrap_or_else(|e| e.into_inner());
    let mut restored_expired = daemon.restored_expired.lock().unwrap_or_else(|e| e.into_inner());
    let surfaces = daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner());
    let is_member = |row: &Value| row["id"].as_str().is_some_and(|id| record.entry_ids.iter().any(|m| m == id));
    if !restored.iter().chain(restored_expired.iter()).all(|row| validate_member(record, row, recovered_before)) {
        return Err(std::io::Error::other("handover rollback has conflicting restored rows"));
    }
    if let Some(seat) = seat {
        let role = seat.role.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut q = seat.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
        let work = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner());
        let owned = work.get(&record.request_id).and_then(OwnedHandover::live).expect("live rollback owner");
        let live = !seat.exited.load(Ordering::Acquire)
            && surfaces.get(&seat.id).is_some_and(|s| Arc::ptr_eq(s, seat));
        if !live || owned.outstanding_wal_rows.iter().any(|row| row["role"].as_str() != role.as_deref()) {
            for row in &owned.outstanding_wal_rows {
                if !restored.iter().any(|existing| existing["id"] == row["id"]) {
                    restored.push(row.clone());
                }
            }
            q.retain(|entry| !record.entry_ids.contains(&entry.id));
        }
    } else {
        let mut moved = Vec::new();
        restored_expired.retain(|row| {
            if is_member(row) {
                let mut row = row.clone();
                row["expired_at"] = Value::Null;
                moved.push(row);
                false
            } else {
                true
            }
        });
        for row in moved {
            if !restored.iter().any(|existing| existing["id"] == row["id"]) {
                restored.push(row);
            }
        }
    }
    Ok(())
}

fn settle_request(worker: &mut Permit, result: &mut Settlement) -> std::io::Result<()> {
    let daemon = &worker.daemon;
    let (seed, conflict) = {
        let work = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner());
        let work = work.get(&result.record.request_id).ok_or_else(|| std::io::Error::other("handover work is absent"))?;
        match work.owner {
            HandoverOwner::Live(_) => (None, false),
            HandoverOwner::Recovered { before_seq, conflict } => (Some(before_seq), conflict),
        }
    };
    if conflict {
        return Err(std::io::Error::other("handover boot snapshot has conflicting members"));
    }
    let present = if result.recovered || result.terminal.is_some() {
        queue_members(daemon, worker.surface.as_ref(), &result.record, seed, false)?
    } else {
        0
    };
    if result.recovered {
        match crate::delivery::handover_terminal(daemon, &result.record)? {
            Some((surface, row)) => {
                result.record.handover.as_mut().unwrap().surface_id = surface;
                result.terminal = Some(row);
            }
            None => {
                let legacy = result.record.reason == "handover:legacy_recovery";
                if !legacy && present != result.record.entry_ids.len() {
                    return Err(std::io::Error::other("handover recovery has incomplete member identity"));
                }
                let reason = if legacy { "legacy_result_unavailable" } else { "restart_unknown" };
                result.terminal = Some(terminal_row(&result.record, None, None, true, Some(reason)));
            }
        }
        result.recovered = false;
    }
    if let Some(row) = &result.terminal {
        if !result.checkpointed {
            set_phase(daemon, &mut result.record, HandoverPhase::Outcome { terminal: row.clone() })?;
            persist_intent(daemon)?;
            result.checkpointed = true;
        }
        if !result.terminal_saved {
            let surface = result.record.handover.as_ref().unwrap().surface_id.unwrap_or(0);
            #[cfg(all(test, windows))]
            let _scope = mac_sync::terminal_scope(daemon);
            if !crate::delivery::record_handover_terminal(daemon, surface, row, true) {
                return Err(std::io::Error::other("terminal ledger write or sync failed"));
            }
            set_phase(daemon, &mut result.record, HandoverPhase::TerminalRecorded { terminal: row.clone() })?;
            persist_intent(daemon)?;
            result.terminal_saved = true;
        }
        queue_members(daemon, worker.surface.as_ref(), &result.record, seed, true)?;
        persist_queue(daemon, &result.record.entry_ids, false)?;
    } else {
        if !result.checkpointed {
            set_phase(daemon, &mut result.record, HandoverPhase::RollingBack)?;
            persist_intent(daemon)?;
            result.checkpointed = true;
        }
        park_rollback(daemon, worker.surface.as_ref(), &result.record, seed)?;
        persist_queue(daemon, &result.record.entry_ids, true)?;
    }
    daemon.try_clear_handover_intent_durable(&result.record.request_id)
}

fn finish_request(worker: &mut Permit, mut result: Settlement, now: Instant) {
    let daemon = &worker.daemon;
    let owned = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner())
        .remove(&result.record.request_id);
    if let Some(s) = &worker.surface {
        if let Some(why) = result.retry_off.take() {
            mark_off(daemon, s, &result.record.entry_ids[0], why, now);
        }
        if let Some(live) = owned.as_ref().and_then(OwnedHandover::live) {
            release_hold(s, &result.record, &live.guard);
        }
    }
    if let Some(row) = result.terminal {
        worker.announce = Some((result.record.handover.as_ref().and_then(|h| h.surface_id), row));
    }
}

fn settle(worker: &mut Permit, mut result: Settlement, now: Instant) {
    if let Err(error) = settle_request(worker, &mut result) {
        #[cfg(all(test, windows))]
        eprintln!("channel settlement failed, checkpointed={} terminal_saved={} error={error:?}",
            result.checkpointed, result.terminal_saved);
        if let Some(s) = &worker.surface {
            mark_off(&worker.daemon, s, &result.record.entry_ids[0], Off::IntentWriteFailed, now);
        }
        if worker.surface.is_none() {
            worker.daemon.bus.publish("queue.handover_settlement_failed", "queue", None,
                json!({"request_id": result.record.request_id, "error": error.to_string()}));
        }
        defer_settlement(&worker.daemon, result);
        return;
    }
    finish_request(worker, result, now);
}

pub(crate) fn retry_settlements(daemon: &Arc<Daemon>) {
    if !handover_enabled(daemon) {
        return;
    }
    let now = Instant::now();
    let candidates: Vec<_> = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner())
        .iter().filter(|(_, e)| !e.retrying && e.pending.is_some() && e.retry_at.is_none_or(|at| at <= now))
        .map(|(id, e)| (id.clone(), e.live().map(|live| live.surface.clone()))).collect();
    for (id, seat) in candidates {
        if ACTIVE.load(Ordering::Acquire) >= WORKERS {
            break;
        }
        let Some(mut worker) = permit(daemon, seat.as_ref()) else { continue };
        {
            let mut work = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner());
            let Some(current) = work.get_mut(&id) else { continue };
            if current.retrying || current.pending.is_none() || current.retry_at.is_some_and(|at| at > now) {
                continue;
            }
            current.retrying = true;
        }
        let run_id = id.clone();
        if let Err(err) = std::thread::Builder::new().name("codex-settle".into()).spawn(move || {
            let result = worker.daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner())
                .get_mut(&run_id).and_then(|entry| entry.pending.take());
            if let Some(result) = result {
                settle(&mut worker, result, Instant::now());
            }
        }) {
            if let Some(work) = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
                work.retrying = false;
                work.retry_at = Some(now + Duration::from_secs(1));
            }
            eprintln!("codex settlement worker could not start: {err}");
        }
    }
}

pub(crate) fn persisted_id(daemon: &Daemon, id: &str) -> bool {
    daemon.write_holds.lock().unwrap_or_else(|e| e.into_inner()).get(id)
        .is_some_and(|record| record.kind == "handover")
}

#[cfg(test)]
pub(crate) fn adopt_handover(daemon: &Arc<Daemon>, _s: &Arc<Surface>, snapshot: PersistedWriteHold) {
    let current = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner())
        .get(&snapshot.request_id).is_some_and(|work| matches!(work.owner, HandoverOwner::Recovered { .. })
            && work.pending.as_ref().is_some_and(|p| p.record.entry_ids == snapshot.entry_ids));
    if current {
        retry_settlements(daemon);
    }
}

fn check_identity(env: &dyn Env, s: &Surface) -> Result<(AgentProc, Thread), Off> {
    let agent = env.select_agent(s)?;
    let version = env.version(&agent.exe).ok().and_then(|out| parse_version(&out)).ok_or(Off::VersionUnreadable)?;
    if !version_allowed(&version) {
        return Err(Off::VersionNotAllowed(version));
    }
    let thread = find_thread(env, &agent)?;
    Ok((agent, thread))
}

fn claim_current(daemon: &Daemon, s: &Arc<Surface>, record: &PersistedWriteHold, epoch: u64) -> bool {
    #[cfg(windows)]
    if s.write_tx.gate().agent_fenced() { return false; }
    let surfaces = daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner());
    let q = s.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
    let _input = s.input_gate.lock().unwrap_or_else(|e| e.into_inner());
    if daemon.paused.load(Ordering::Acquire)
        || s.exited.load(Ordering::Acquire)
        || !surfaces.get(&s.id).is_some_and(|current| Arc::ptr_eq(current, s))
        || s.agent_epoch.load(Ordering::Acquire) != epoch
        || !crate::governance::codex_handover_quiet(s)
        || !q.front().is_some_and(|head| head.id == record.entry_ids[0])
        || !record.entry_ids.iter().all(|id| q.iter().any(|entry| &entry.id == id))
    {
        return false;
    }
    let reservation = s.inject_reservation.lock().unwrap_or_else(|e| e.into_inner());
    let Some(reservation) = reservation.as_ref().filter(|r| r.ids == record.entry_ids) else { return false };
    let holds = daemon.write_holds.lock().unwrap_or_else(|e| e.into_inner());
    if !record.entry_ids.iter().all(|id| holds.get(id) == Some(record)) {
        return false;
    }
    let mut work = daemon.codex_handover_work.lock().unwrap_or_else(|e| e.into_inner());
    let Some(OwnedHandover { owner: HandoverOwner::Live(live), .. }) = work.get_mut(&record.request_id)
        else { return false };
    if live.launched || !Arc::ptr_eq(&live.guard, &reservation.guard) || !live.guard.claim_for_write() {
        return false;
    }
    // The winning CAS ends cancellation before the native call. A changed
    // identity here is observed by the sole runner, which skips the call.
    live.launched = true;
    #[cfg(windows)]
    if s.write_tx.gate().agent_fenced() { return false; }
    s.agent_epoch.load(Ordering::Acquire) == epoch && !s.exited.load(Ordering::Acquire)
}

fn prepare(
    daemon: &Daemon, s: &Arc<Surface>, head_id: &str, epoch: u64,
) -> Result<Option<(PersistedWriteHold, String, Option<String>)>, Off> {
    let surfaces = daemon.surfaces.lock().unwrap_or_else(|e| e.into_inner());
    let role = s.role.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let q = s.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
    let _input = s.input_gate.lock().unwrap_or_else(|e| e.into_inner());
    let Some(head) = q.front().filter(|e| e.id == head_id) else { return Ok(None) };
    let mut reservation = s.inject_reservation.lock().unwrap_or_else(|e| e.into_inner());
    let mut seat_hold = s.queue_hold.lock().unwrap_or_else(|e| e.into_inner());
    if !surfaces.get(&s.id).is_some_and(|current| Arc::ptr_eq(current, s))
        || s.exited.load(Ordering::Acquire)
        || s.agent_epoch.load(Ordering::Acquire) != epoch
        || daemon.paused.load(Ordering::Acquire)
        || reservation.is_some()
        || seat_hold.is_some()
        || crate::governance::queued_slash_command(&head.text)
    {
        return Ok(None);
    }
    let (ids, body) = crate::governance::codex_handover_body(daemon, &q);
    if ids.first().map(String::as_str) != Some(head_id) {
        return Ok(None);
    }
    check_body(&body)?;
    let mut holds = daemon.write_holds.lock().unwrap_or_else(|e| e.into_inner());
    if ids.iter().any(|id| holds.contains_key(id)) {
        return Ok(None);
    }
    let mut members = std::collections::BTreeMap::new();
    let rows: Vec<_> = q.iter().filter(|e| ids.contains(&e.id)).map(|e| {
        let row = crate::state::queue_entry_row(s.id, &role, e);
        members.insert(e.id.clone(), member_digest(&row));
        row
    }).collect();
    let record = PersistedWriteHold {
        kind: "handover".into(), reason: "handover:in_flight".into(),
        request_id: format!("codex-handover:{}", crate::agent_write::new_request_id((daemon.started_at * 1000.0) as u64)),
        entry_ids: ids, body_offset: 0, held_at: crate::state::now_epoch(),
        handover: Some(HandoverCheckpoint { surface_id: Some(s.id), members, phase: HandoverPhase::Preparing }),
    };
    let guard = Arc::new(InjectGuard::new(None, s.output_gen.clone(), false, None));
    *reservation = Some(InjectReservation { ids: record.entry_ids.clone(), guard: guard.clone() });
    *seat_hold = Some(queue_hold(&record));
    for id in &record.entry_ids {
        holds.insert(id.clone(), record.clone());
    }
    retain_claim(daemon, s, &guard, &record, rows);
    Ok(Some((record, body, head.from.clone())))
}

fn attempt(worker: &mut Permit, env: &dyn Env, head_id: &str, epoch: u64) {
    let daemon = &worker.daemon;
    let s = worker.surface.as_ref().expect("a live handover has a surface");
    let (process, thread) = match check_identity(env, s) {
        Ok(pair) => pair,
        Err(why) => { mark_off(daemon, s, head_id, why, env.now()); return }
    };
    if !crate::governance::codex_handover_eligible(daemon, s, epoch) {
        return;
    }
    let (record, body, from) = match prepare(daemon, s, head_id, epoch) {
        Ok(Some(prepared)) => prepared,
        Ok(None) => return,
        Err(why) => { mark_off(daemon, s, head_id, why, env.now()); return; }
    };
    let mut result = Settlement { record, terminal: None, terminal_saved: false, checkpointed: false, recovered: false, retry_off: None };
    if persist_queue(daemon, &result.record.entry_ids, true).is_err()
        || !crate::delivery::record_audited_with(daemon, s.id, &body, crate::delivery::Origin::Queue,
            crate::delivery::split_queue_from(from.as_deref()).0,
            &json!({"queue_entry_id": head_id, "entry_ids": result.record.entry_ids, "delivered_at": null}))
    {
        // Preparing is an in-memory claim only. Preserve its row, including
        // an already departed seat's copy, then return it to the ordinary queue.
        result.retry_off = Some(Off::IntentWriteFailed);
        if park_rollback(daemon, Some(s), &result.record, None).is_ok() {
            daemon.write_holds.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, hold|
                hold.request_id != result.record.request_id || hold.kind != "handover");
            finish_request(worker, result, env.now());
        } else {
            settle(worker, result, env.now());
        }
        return;
    }
    if set_phase(daemon, &mut result.record, HandoverPhase::Armed)
        .and_then(|()| persist_intent(daemon)).is_err()
    {
        result.retry_off = Some(Off::IntentWriteFailed);
        settle(worker, result, env.now());
        return;
    }
    let final_thread = env.select_agent(s)
        .map_err(|why| if why == Off::NoAgentProcess { Off::IdentityChanged } else { why })
        .and_then(|agent| if agent == process { Ok(agent) } else { Err(Off::IdentityChanged) })
        .and_then(|agent| find_thread(env, &agent))
        .and_then(|current| if current == thread { Ok(current) } else { Err(Off::IdentityChanged) });
    let current = match final_thread {
        Ok(current) if crate::governance::codex_handover_eligible(daemon, s, epoch)
            && claim_current(daemon, s, &result.record, epoch) => current,
        mismatch => {
            result.retry_off = Some(mismatch.err().unwrap_or(Off::IdentityChanged));
            settle(worker, result, env.now());
            return;
        }
    };
    let outcome = classify(&env.run_cli(&process.exe, &current.home, &cli_argv(&current.uuid, &body), CLI_TIMEOUT), &current.uuid);
    let sha = crate::delivery::digest_text(&body);
    match outcome {
        Outcome::NotQueued(_) => result.retry_off = Some(Off::NotQueued),
        Outcome::Accepted => result.terminal = Some(terminal_row(&result.record, Some(&current.uuid), Some(&sha), false, None)),
        Outcome::Unknown(why) => result.terminal = Some(terminal_row(&result.record, Some(&current.uuid), Some(&sha), true, Some(&why))),
    }
    settle(worker, result, env.now());
}

/// Only the existing blocked-arm hook can schedule new handovers.
pub(crate) fn try_handover(daemon: &Arc<Daemon>, s: &Arc<Surface>, why: &str) {
    if !handover_enabled(daemon) {
        return;
    }
    if !candidate_reason(why) || !s.agent_meta.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(agent, _)| agent == "codex") {
        return;
    }
    let epoch = s.agent_epoch.load(Ordering::Acquire);
    if !crate::governance::codex_handover_quiet(s) {
        return;
    }
    let (id, body) = {
        let q = s.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
        let Some(e) = q.front().filter(|entry| !crate::governance::queued_slash_command(&entry.text)) else { return };
        if persisted_id(daemon, &e.id) {
            return;
        }
        (e.id.clone(), e.text.clone())
    };
    let env = machine(daemon);
    if !env.is_macos() {
        mark_off(daemon, s, &id, Off::NotMacos, env.now());
        return;
    }
    if let Err(why) = check_body(&body) {
        mark_off(daemon, s, &id, why, env.now());
        return;
    }
    let now = env.now();
    if s.codex_channel.lock().unwrap_or_else(|e| e.into_inner()).off.as_ref()
        .is_some_and(|(head, _, due, _)| head == &id && now < *due)
    {
        return;
    }
    let Some(mut worker) = permit(daemon, Some(s)) else { return };
    if let Err(err) = std::thread::Builder::new().name("codex-handover".into()).spawn(move || {
        attempt(&mut worker, &*env, &id, epoch);
    }) {
        eprintln!("codex handover worker could not start: {err}");
    }
}

fn persist_intent(daemon: &crate::state::Daemon) -> std::io::Result<()> {
    let result = daemon.try_persist_write_holds_durable();
    #[cfg(all(test, windows))]
    eprintln!("channel hold stage={result:?}");
    result
}

fn persist_queue(daemon: &crate::state::Daemon, ids: &[String], present: bool) -> std::io::Result<()> {
    let result = daemon.try_persist_queue_state(ids, present);
    #[cfg(all(test, windows))]
    eprintln!("channel WAL present={present} stage={result:?}");
    result
}

#[cfg(test)]
pub(crate) fn test_persist_holds(daemon: &crate::state::Daemon) -> std::io::Result<()> {
    persist_intent(daemon)
}

#[cfg(test)]
pub(crate) fn test_seat_busy(s: &Surface) -> bool {
    s.codex_channel.lock().unwrap_or_else(|e| e.into_inner()).busy
}

#[cfg(test)]
pub(crate) fn test_recovery_waiting(daemon: &Daemon, request_id: &str) -> bool {
    daemon.codex_handover_work.lock().unwrap().get(request_id)
        .is_some_and(|work| work.pending.is_some() && !work.retrying)
}

// A simulated Mac fixture can exercise the real snapshot, replacement, parsing,
// locking and error paths. It cannot demonstrate power-loss durability on NTFS.
#[cfg(all(test, windows))]
pub(crate) mod mac_sync {
    use crate::state::Daemon;
    use std::cell::Cell;
    use std::io;
    use std::path::Path;
    use std::sync::{Arc, Mutex, Weak};

    // Object identity matters even when a reboot reuses the same socket.
    static OWNERS: Mutex<Vec<Weak<Daemon>>> = Mutex::new(Vec::new());
    pub(crate) struct Guard(Weak<Daemon>);

    pub(crate) fn enable(d: &Arc<Daemon>) -> Guard {
        let owner = Arc::downgrade(d);
        let mut owners = OWNERS.lock().unwrap();
        assert!(!owners.iter().any(|o| o.ptr_eq(&owner)));
        owners.push(owner.clone());
        Guard(owner)
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            OWNERS.lock().unwrap().retain(|o| !o.ptr_eq(&self.0));
        }
    }

    pub(crate) fn enabled(d: &Daemon) -> bool {
        OWNERS.lock().unwrap().iter().any(|o| std::ptr::eq(o.as_ptr(), d))
    }

    pub(crate) fn verify(path: &Path, expected: &[u8]) -> io::Result<()> {
        if std::fs::read(path)? != expected {
            return Err(io::Error::other("simulated Mac snapshot readback differs"));
        }
        Ok(())
    }

    // The ledger helper only receives a path. Carry the selected daemon through
    // this one synchronous call, including rotated ledger readback, then reset.
    thread_local! {
        static TERMINAL: Cell<bool> = const { Cell::new(false) };
    }
    pub(crate) struct Scope(bool);
    pub(crate) fn terminal_scope(d: &Daemon) -> Scope {
        Scope(TERMINAL.with(|v| v.replace(enabled(d))))
    }
    impl Drop for Scope {
        fn drop(&mut self) {
            TERMINAL.with(|v| v.set(self.0));
        }
    }
    pub(crate) fn terminal_enabled() -> bool {
        TERMINAL.with(Cell::get)
    }
}

/// Test fixtures: byte-exact copies of rig raw files (src/testdata/codex_channel/README.txt names each source).
#[cfg(test)]
pub(crate) mod fixtures {
    /// `lsof -p <pid> -Fn` of the rig's Codex 0.174.0 seat: ONE thread lock (thread 01a25f69-81b9-7850-9c5b-c91291864dab).
    pub const LSOF_1_LOCK: &str = include_str!("../../testdata/codex_channel/lsof-Fn-1lock.txt");
    /// The same plus one more lock line (the shape right after /new: two locks, one pid).
    pub const LSOF_2_LOCKS: &str = include_str!("../../testdata/codex_channel/lsof-Fn-2locks.txt");
    /// rig raw/a1-q0.out: rc 0 stdout of an accepted `codex queue` (thread 01a25adc-beed-74a3-bfbf-11f3786e7ed6).
    pub const CLI_QUEUED_STDOUT: &str = include_str!("../../testdata/codex_channel/cli-queued.stdout");
    pub const CLI_QUEUED_THREAD: &str = "01a25adc-beed-74a3-bfbf-11f3786e7ed6";
    /// rig raw/J-q-foreign.err: rc 1 stderr, nothing queued (same thread).
    pub const CLI_NOROLLOUT_STDERR: &str = include_str!("../../testdata/codex_channel/cli-norollout.stderr");
    /// check 0: `codex --version` stdout.
    pub const VERSION_STDOUT: &str = include_str!("../../testdata/codex_channel/version.stdout");
    pub const LSOF_0175: &str = include_str!("../../testdata/codex_channel/lsof-Fn-0175.txt");
    pub const VERSION_0175: &str = include_str!("../../testdata/codex_channel/version-0175.stdout");
    pub const QUEUED_0175: &str = include_str!("../../testdata/codex_channel/cli-queued-0175.stdout");
    pub const THREAD_0175: &str = "01a2601e-fc11-7161-9e05-3086721b1897";
    pub const HOME_0175: &str = "/RIG/0175/codex";
    pub const EXE_0175: &str =
        "/Users/user/.codex/packages/standalone/releases/0.175.0-aarch64-apple-darwin/bin/codex";
    pub const LSOF_THREAD: &str = "01a25f69-81b9-7850-9c5b-c91291864dab";
    pub const LSOF_HOME: &str = "/RIG/codexhome-ch";
    // The raw macOS evidence stays byte-exact. Only simulated lsof name fields
    // need a drive prefix for Windows Path::is_absolute.
    pub fn selection_paths(raw: &str, windows: bool) -> String {
        if windows { raw.replace("n/RIG/", "nC:/RIG/") } else { raw.to_owned() }
    }
    pub fn selection_home(home: &str) -> std::path::PathBuf {
        if cfg!(windows) { format!("C:{home}").into() } else { home.into() }
    }
    /// The seat's real executable path in the lsof fixture (line 5).
    pub const SEAT_EXE: &str =
        "/Users/user/.codex/packages/standalone/releases/0.174.0-aarch64-apple-darwin/bin/codex";
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    std::thread_local! {
        static FIXTURE_PROCESS_ORDER: std::cell::Cell<Option<(u32, bool)>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn order_fixture_descendants(root: u32, mut observed: Vec<(u32, String)>) -> Vec<(u32, String)> {
        if let Some((_, reverse)) = FIXTURE_PROCESS_ORDER.get().filter(|(fixture, _)| *fixture == root) {
            observed.sort_by_key(|(pid, _)| *pid);
            if reverse {
                observed.reverse();
            }
        }
        observed
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn real_codex_selection_refuses_two_matching_descendants_in_either_order() {
        use crate::governance::{self, CloseCause};
        use crate::state::Daemon;
        use std::time::{SystemTime, UNIX_EPOCH};

        struct FixtureSeat(Arc<Daemon>, u64);
        impl Drop for FixtureSeat {
            fn drop(&mut self) {
                let _ = governance::close_surface(&self.0, self.1, CloseCause::Reap);
            }
        }
        fn word(path: &Path) -> String {
            format!("'{}'", path.to_str().expect("fixture path UTF-8").replace('\'', "'\\''"))
        }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("cc-two-descendants-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut jobs = Vec::new();
        for (label, id) in [
            ("one", "4b4d8168-7dd4-43c8-adef-e4b2fa4352ab"),
            ("two", "93897b1e-4d5d-4d77-bf8e-371a95a4d4f2"),
        ] {
            let home = root.join(label);
            let lock = home.join("thread-writer-locks").join(format!("{id}.lock"));
            let rollout = home.join("sessions/2026/12/10").join(format!("rollout-fixture-{id}.jsonl"));
            std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
            std::fs::create_dir_all(rollout.parent().unwrap()).unwrap();
            std::fs::write(&lock, b"").unwrap();
            std::fs::write(&rollout, b"{}\n").unwrap();
            let script = home.join("launcher.sh");
            let pid_file = home.join("fixture.pid");
            std::fs::write(&script, format!(
                "if [ \"$1\" = --version ]; then printf '%s\\n' 'codex-cli 0.175.0'; exit; fi\nexec 7<{} 8<{}\nprintf '%s\\n' \"$$\" > {}\n/bin/sleep 40\n:\n",
                word(&lock), word(&rollout), word(&pid_file),
            )).unwrap();
            let args = [script.to_str().unwrap().into(), "--version".into()];
            let version = probe_output(Path::new("/bin/sh"), &args).unwrap();
            assert!(parse_version(&version).is_some_and(|v| version_allowed(&v)));
            jobs.push((script, pid_file, Thread { home: home.canonicalize().unwrap(), uuid: id.into() }));
        }
        let daemon = Daemon::new(root.join("cysd.sock"));
        let command = format!("/bin/sh {} & /bin/sh {} & wait", word(&jobs[0].0), word(&jobs[1].0));
        let s = daemon.create_surface(None, Some(command), None, None, 24, 80).unwrap();
        daemon.surfaces.lock().unwrap().insert(s.id, s.clone());
        let _seat = FixtureSeat(daemon.clone(), s.id);
        let env = RealEnv;
        let deadline = Instant::now() + Duration::from_secs(6);
        let bin = loop {
            let mut sys = sysinfo::System::new();
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            let descendants = governance::collect_descendants(&sys, s.pid);
            let pids: Vec<u32> = jobs.iter().filter_map(|(_, file, _)|
                std::fs::read_to_string(file).ok()?.trim().parse().ok()).collect();
            let bin = ["sh", "bash", "launcher.sh"].into_iter().find(|bin| pids.len() == 2 && pids.iter().all(|pid|
                descendants.iter().any(|(candidate, argv)| candidate == pid && governance::cmdline_matches_agent(argv, bin))));
            if let Some(bin) = bin {
                for (pid, (_, _, expected)) in pids.iter().zip(&jobs) {
                    let raw = env.lsof(*pid).expect("fixture lsof must complete");
                    let actual = pick_thread(&scan_lsof(&raw), &|home| env.home_facts(home));
                    assert_eq!(actual.as_ref(), Ok(expected), "PID {pid} fixture must have matching open files");
                }
                break bin;
            }
            assert!(Instant::now() < deadline, "fixture child PIDs {pids:?}, observed descendants {descendants:?}");
            std::thread::sleep(Duration::from_millis(30));
        };
        *s.agent_meta.lock().unwrap() = Some(("codex".into(), bin.into()));
        let selected = [false, true].map(|reverse| {
            FIXTURE_PROCESS_ORDER.set(Some((s.pid, reverse)));
            let answer = env.agent_proc(&s);
            FIXTURE_PROCESS_ORDER.set(None);
            answer
        });
        assert_eq!(selected, [None, None], "production discovery must refuse both orders of ambiguous pane descendants");
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// Facts for a home that exists and is ours.
    fn ok_facts(_: &Path) -> HomeFacts {
        HomeFacts::default()
    }

    /// An `lsof -Fn` text built from (home, uuid) lock and rollout lists (the fixtures cover the measured shapes; this covers refusals).
    fn lsof_text(locks: &[(&str, &str)], rollouts: &[(&str, &str)]) -> String {
        let mut out = String::from("p4242\nn/RIG/work\n");
        for (home, uuid) in locks {
            out.push_str(&format!("n{home}/thread-writer-locks/{uuid}.lock\n"));
        }
        for (home, uuid) in rollouts {
            out.push_str(&format!("n{home}/sessions/2026/12/10/rollout-2026-12-10T19-04-39-{uuid}.jsonl\n"));
        }
        out
    }

    const U1: &str = "01a25f69-81b9-7850-9c5b-c91291864dab";
    const U2: &str = "01a25f6b-0000-7000-8000-00000000abcd";

    // G: pins values the head ruled (R6 20 s, allow-list, size, via). Green by design at the stub.
    #[test]
    fn constants_pin_the_ruled_values() {
        assert_eq!(ALLOWED_VERSIONS, &["0.174.0", "0.175.0"]);
        assert_eq!(CLI_TIMEOUT, Duration::from_secs(20), "R6: 20 s, not 5");
        assert_eq!(MAX_BODY_BYTES, 262_144);
        assert_eq!(VIA, "codex-queue");
        assert_eq!(HANDED_LIST_MAX, 20);
    }

    // G: the fixtures are what the rig printed (guards the fixtures themselves, so a red below is not a bad fixture).
    #[test]
    fn fixtures_are_the_rig_bytes() {
        assert_eq!(CLI_QUEUED_STDOUT, "Queued message 01a25adf-c749-7b50-aa2b-afb56e3abbf5 for thread 01a25adc-beed-74a3-bfbf-11f3786e7ed6.\n");
        assert!(CLI_NOROLLOUT_STDERR.starts_with("Error: failed to queue session message: "));
        assert!(CLI_NOROLLOUT_STDERR.contains(&format!("no rollout found for thread id {CLI_QUEUED_THREAD}")));
        assert_eq!(VERSION_STDOUT, "codex-cli 0.174.0\n");
        assert_eq!(LSOF_1_LOCK.matches("/thread-writer-locks/").count(), 1);
        assert_eq!(LSOF_2_LOCKS.matches("/thread-writer-locks/").count(), 2);
        assert!(LSOF_1_LOCK.contains(&format!("{LSOF_HOME}/thread-writer-locks/{LSOF_THREAD}.lock")));
        assert!(LSOF_1_LOCK.contains(SEAT_EXE));
    }

    // R: the leading-dash fix of check 0: `--message=<body>` for every body, never the two-argument form.
    #[test]
    fn argv_is_the_equals_form_for_every_body() {
        for body in ["plain", "-x", "--chk0", "- a b", "--message=x", "/clear", "!ls -la", "한글 😀", "line1\nline2", "a b  c "] {
            let want = vec!["queue".to_string(), "--thread".to_string(), U1.to_string(), format!("--message={body}")];
            assert_eq!(cli_argv(U1, body), want, "body {body:?}");
        }
    }

    // R (R9): the child's environment names CODEX_HOME explicitly and carries nothing else of ours.
    #[test]
    fn child_env_names_codex_home_explicitly() {
        assert_eq!(child_env(&p("/RIG/codexhome-ch")), vec![("CODEX_HOME".to_string(), "/RIG/codexhome-ch".to_string())]);
    }

    // R: body gate. 256 KB passes, one byte more does not; NUL and empty do not; a leading `-` `/` `!` passes.
    #[test]
    fn body_gate_edges() {
        assert_eq!(check_body(&"a".repeat(MAX_BODY_BYTES)), Ok(()));
        assert_eq!(check_body(&"a".repeat(MAX_BODY_BYTES + 1)), Err(Off::BodyTooLarge));
        assert_eq!(check_body("has\0nul"), Err(Off::BodyHasNul));
        assert_eq!(check_body(""), Err(Off::BodyEmpty));
        for ok in ["-x", "--y", "/clear", "!ls", "한글"] {
            assert_eq!(check_body(ok), Ok(()), "{ok:?}");
        }
        // bytes, not chars: 3-byte chars past the limit
        assert_eq!(check_body(&"한".repeat(MAX_BODY_BYTES / 3 + 1)), Err(Off::BodyTooLarge));
    }

    // R: the version parse and the allow-list.
    #[test]
    fn version_parse_and_allow_list() {
        assert_eq!(parse_version(VERSION_STDOUT), Some("0.174.0".to_string()));
        assert_eq!(parse_version("codex-cli 0.174.0"), Some("0.174.0".to_string()));
        for bad in ["", "\n", "codex 0.174.0\n", "codex-cli\n", "0.174.0\n", "codex-cli x.y.z\n", "garbage\ncodex-cli 0.174.0\n"] {
            assert_eq!(parse_version(bad), None, "{bad:?}");
        }
        assert!(version_allowed("0.174.0"));
        assert_eq!(parse_version(VERSION_0175).as_deref(), Some("0.175.0"));
        assert!(version_allowed("0.175.0"));
        for no in ["0.175.1", "0.175.0-alpha.1", "1.175.0", "0.174.1", "0.173.9", "0.174.0-alpha.1", "0.174", "1.174.0", ""] {
            assert!(!version_allowed(no), "{no:?}");
            assert!(!parse_version(&format!("codex-cli {no}\n")).is_some_and(|v| version_allowed(&v)));
        }
    }

    // R: the lsof parse on the rig capture (one lock) and on the two-lock shape.
    #[test]
    fn scan_lsof_reads_the_rig_capture() {
        let one = scan_lsof(LSOF_1_LOCK);
        assert_eq!(one.locks, vec![(p(LSOF_HOME), LSOF_THREAD.to_string())], "{one:?}");
        assert_eq!(one.rollouts, vec![(p(LSOF_HOME), LSOF_THREAD.to_string())], "{one:?}");
        let two = scan_lsof(LSOF_2_LOCKS);
        assert_eq!(two.locks.len(), 2, "{two:?}");
        assert_eq!(two.locks[0], (p(LSOF_HOME), LSOF_THREAD.to_string()));
        assert_eq!(two.locks[1], (p(LSOF_HOME), U2.to_string()));
        // the same path listed twice (two fds) counts once
        let dup = scan_lsof(&format!("{LSOF_1_LOCK}\nn{LSOF_HOME}/thread-writer-locks/{LSOF_THREAD}.lock\n"));
        assert_eq!(dup.locks.len(), 1, "{dup:?}");
        // other `n` lines (sqlite files, the exe, a lock-looking name in the wrong place) are not threads
        let noise = scan_lsof("p1\nn/x/queue_1.sqlite\nn/x/thread-writer-locks/not-a-uuid.lock\nn/x/other/01a25f69-81b9-7850-9c5b-c91291864dab.lock\n");
        assert!(noise.locks.is_empty() && noise.rollouts.is_empty(), "{noise:?}");
    }

    #[test]
    fn selection_fixture_has_an_absolute_home_for_both_hosts() {
        for (raw, home) in [(LSOF_1_LOCK, LSOF_HOME), (LSOF_0175, HOME_0175)] {
            for windows in [false, true] {
                let capture = selection_paths(raw, windows);
                let expected = if windows { format!("C:{home}") } else { home.to_owned() };
                assert_eq!(scan_lsof(&capture).locks[0].0, Path::new(&expected));
                if windows == cfg!(windows) {
                    assert_eq!(pick_thread(&scan_lsof(&capture), &ok_facts).unwrap().home, Path::new(&expected));
                }
            }
        }
    }

    // R: exactly one lock decides; 0 and 2+ do not (ruling D1).
    #[test]
    fn pick_thread_exactly_one_lock() {
        let capture = selection_paths(LSOF_1_LOCK, cfg!(windows));
        let ok = pick_thread(&scan_lsof(&capture), &ok_facts).expect("one lock on the rig capture");
        assert_eq!(ok, Thread { home: selection_home(LSOF_HOME), uuid: LSOF_THREAD.to_string() });
        assert_eq!(pick_thread(&scan_lsof(&lsof_text(&[], &[])), &ok_facts), Err(Off::NoThread));
        assert_eq!(pick_thread(&scan_lsof(LSOF_2_LOCKS), &ok_facts), Err(Off::ThreadAmbiguous(2)));
        let three = lsof_text(&[("/RIG/h", U1), ("/RIG/h", U2), ("/RIG/h", "01a25f6c-0000-7000-8000-00000000ffff")], &[("/RIG/h", U1)]);
        assert_eq!(pick_thread(&scan_lsof(&three), &ok_facts), Err(Off::ThreadAmbiguous(3)));
        // a lock without any open rollout = the thread has no first turn yet (rig 1d): not a thread to hand over to
        assert_eq!(pick_thread(&scan_lsof(&lsof_text(&[("/RIG/h", U1)], &[])), &ok_facts), Err(Off::NoThread));
    }

    // R: a home the daemon cannot vouch for is refused (SCOPE-SLICE1 test 6).
    #[test]
    fn pick_thread_refuses_foreign_homes() {
        let refuse = |locks: &[(&str, &str)], rollouts: &[(&str, &str)], facts: &dyn Fn(&Path) -> HomeFacts, why: &str| {
            let capture = selection_paths(&lsof_text(locks, rollouts), cfg!(windows));
            assert_eq!(pick_thread(&scan_lsof(&capture), facts), Err(Off::ForeignHome), "{why}");
        };
        refuse(&[("/RIG/a", U1)], &[("/RIG/b", U1)], &ok_facts, "lock home != rollout home");
        refuse(&[("/RIG/a", U1)], &[("/RIG/a", U2)], &ok_facts, "rollout of another uuid");
        refuse(&[("relative/home", U1)], &[("relative/home", U1)], &ok_facts, "relative home");
        refuse(&[("/RIG/a/../b", U1)], &[("/RIG/a/../b", U1)], &ok_facts, "dotdot in the home");
        refuse(&[("/RIG/a", U1)], &[("/RIG/a", U1)], &|_: &Path| HomeFacts { sessions_dir: false, owned_by_daemon: true }, "no sessions/ folder");
        refuse(&[("/RIG/a", U1)], &[("/RIG/a", U1)], &|_: &Path| HomeFacts { sessions_dir: true, owned_by_daemon: false }, "not owned by the daemon's uid");
        // control: the same lock/rollout pair with sound facts is a thread
        let capture = selection_paths(&lsof_text(&[("/RIG/a", U1)], &[("/RIG/a", U1)]), cfg!(windows));
        assert!(pick_thread(&scan_lsof(&capture), &ok_facts).is_ok());
    }

    fn run(rc: Option<i32>, stdout: &str, stderr: &str) -> CliRun {
        CliRun { rc, stdout: stdout.to_string(), stderr: stderr.to_string(), timed_out: false, spawn_error: None }
    }

    // R: rc 0 alone proves nothing (SCOPE-SLICE1 test 8); only the exact stdout for the requested thread is acceptance.
    #[test]
    fn classify_accepts_only_rc0_with_the_exact_line_for_this_thread() {
        let t = CLI_QUEUED_THREAD;
        assert_eq!(classify(&run(Some(0), CLI_QUEUED_STDOUT, ""), t), Outcome::Accepted);
        let unknown = |r: CliRun, why: &str| {
            let got = classify(&r, t);
            assert!(matches!(got, Outcome::Unknown(_)), "{why}: {got:?}");
        };
        unknown(run(Some(0), "", ""), "rc 0, empty stdout");
        unknown(run(Some(0), "ok\n", ""), "rc 0, other text");
        unknown(run(Some(0), &format!("{CLI_QUEUED_STDOUT}extra line\n"), ""), "rc 0, accepted line plus more output");
        unknown(
            run(Some(0), "Queued message 01a25adf-c749-7b50-aa2b-afb56e3abbf5 for thread 01a25aaa-0000-7000-8000-000000000001.\n", ""),
            "rc 0, the line names another thread",
        );
        unknown(run(Some(1), "", "Error: something else entirely\n"), "rc 1, other text");
        unknown(run(Some(1), "", &CLI_NOROLLOUT_STDERR.replace(CLI_QUEUED_THREAD, "01a25aaa-0000-7000-8000-000000000001")), "rc 1, no-rollout text of another thread");
        unknown(run(Some(2), "", "error: unexpected argument '-x' found\n"), "rc 2 (clap)");
        unknown(run(None, "", ""), "no rc (killed by a signal)");
        unknown(CliRun { timed_out: true, ..run(None, CLI_QUEUED_STDOUT, "") }, "timed out, even with the line on stdout");
        unknown(CliRun { timed_out: true, ..run(Some(0), CLI_QUEUED_STDOUT, "") }, "timed out flag wins over rc 0");
        unknown(CliRun { spawn_error: Some("No such file".into()), ..CliRun::default() }, "spawn error");
        // rc 1 with Codex's own no-rollout text for THIS thread: proven not queued (rig 1f: nothing reached the database)
        assert!(
            matches!(classify(&run(Some(1), "", CLI_NOROLLOUT_STDERR), t), Outcome::NotQueued(_)),
            "{:?}",
            classify(&run(Some(1), "", CLI_NOROLLOUT_STDERR), t)
        );
    }
}
