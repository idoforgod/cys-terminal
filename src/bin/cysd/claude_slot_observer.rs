//! The authenticated status tab of a governed Claude terminal observation.

use super::readiness::{
    AccountProof, DirectiveProof, HoldReason, LiveProcess, Proofs, Receipt, StartedProof,
};
use super::{delivery::SurfaceSlot, wire::StatusIdentity, Caller};
use crate::governance::{composer_verdict, observe_claude_startup, PromptObs};
use crate::state::{AckSource, Surface};
use crate::writer_gate::{SlotStartupWrite, StartupWriteReceipt, StartupWriteState};
use cys::process_observation::{observe, Identity};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

/// A probe is pinned to the exact provider process and the output generation
/// preceding the daemon's private `/status` write.
#[derive(Clone)]
pub(super) struct Probe {
    process: LiveProcess,
    generation: u64,
}

impl Probe {
    pub(super) fn new(process: LiveProcess, generation: u64) -> Self {
        Self {
            process,
            generation,
        }
    }

    pub(super) fn accepts(
        &self,
        process: &LiveProcess,
        output: u64,
        frame: &StatusFrame,
        cwd: &str,
    ) -> bool {
        self.process == *process
            && output.is_multiple_of(2)
            && output > self.generation
            && frame.session == process.session
            && (frame.cwd == cwd
                || super::wire::windows_directory_spelling(frame.cwd).as_deref() == Some(cwd))
    }
}

pub(super) struct StatusFrame<'a> {
    pub session: &'a str,
    pub cwd: &'a str,
    pub identity: StatusIdentity,
}

impl<'a> StatusFrame<'a> {
    /// Decode a single complete Status tab. The caller separately binds the
    /// frame to its own probe and verifies the executable and process birth.
    pub(super) fn parse(text: &'a str) -> Option<Self> {
        let is_header = |line: &str| {
            line.split_whitespace()
                .eq(["Settings", "Status", "Config", "Usage"])
        };
        let mut lines = text.lines();
        if !lines.any(is_header) {
            return None;
        }
        let mut fields = [None; 5];
        let labels = [
            "Session ID:",
            "cwd:",
            "Login method:",
            "Organization:",
            "Email:",
        ];
        for line in lines {
            if is_header(line) {
                return None;
            }
            for (field, label) in fields.iter_mut().zip(labels) {
                if let Some(value) = line.trim().strip_prefix(label).map(str::trim) {
                    if value.is_empty()
                        || value.chars().any(char::is_control)
                        || field.replace(value).is_some()
                    {
                        return None;
                    }
                }
            }
        }
        let [Some(session), Some(cwd), Some(login), Some(organization), Some(email)] = fields
        else {
            return None;
        };
        if !login.starts_with("Claude ") || !login.ends_with(" account") || !session_uuid(session) {
            return None;
        }
        Some(Self {
            session,
            cwd,
            identity: StatusIdentity {
                organization: organization.into(),
                email: email.into(),
            },
        })
    }
}

fn session_uuid(session: &str) -> bool {
    session.len() == 36
        && session.bytes().enumerate().all(|(i, byte)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

#[derive(Clone)]
struct Provider {
    caller: Caller,
    image: Identity,
}

impl Provider {
    fn detect(
        pane: &Surface,
        root: Caller,
        executable: &Path,
        processes: &sysinfo::System,
    ) -> Option<Self> {
        if Caller::from_peer(Some(root.pid)).ok()? != root {
            return None;
        }
        #[cfg(unix)]
        let pid = {
            let _ = processes;
            root.pid
        };
        #[cfg(windows)]
        let pid = {
            let root_pid = sysinfo::Pid::from_u32(root.pid);
            let mut children = processes.processes().values().filter(|child| {
                child.parent() == Some(root_pid)
                    && child
                        .exe()
                        .and_then(|path| path.canonicalize().ok())
                        .as_deref()
                        == Some(executable)
            });
            let pid = children.next()?.pid().as_u32();
            if children.next().is_some() {
                return None;
            }
            pid
        };
        let caller = Caller::from_peer(Some(pid)).ok()?;
        let image = observe(pid).ok()?.identity;
        let observed_path = Path::new(std::str::from_utf8(&image.executable).ok()?)
            .canonicalize()
            .ok()?;
        let found = Self { caller, image };
        (observed_path == executable && found.current(pane, root, true)).then_some(found)
    }

    fn current(&self, pane: &Surface, root: Caller, need_foreground: bool) -> bool {
        if Caller::from_peer(Some(root.pid)).ok() != Some(root)
            || Caller::from_peer(Some(self.caller.pid)).ok() != Some(self.caller)
            || !observe(self.caller.pid).is_ok_and(|process| process.identity == self.image)
        {
            return false;
        }
        #[cfg(unix)]
        if need_foreground {
            let master = pane.pty_master_fd.load(Ordering::Acquire);
            // The pane retains the PTY until close. Invalid or closed descriptors fail closed.
            return master >= 0
                && unsafe { libc::tcgetpgrp(master) } == self.image.process_group as i32;
        }
        let _ = (pane, need_foreground);
        true
    }

    fn caller_is_directive_hook(&self, peer: Option<u32>, cys: &Path) -> bool {
        let Some(mut pid) = peer else {
            return false;
        };
        let Ok(hook) = observe(pid) else {
            return false;
        };
        let Ok(path) = std::str::from_utf8(&hook.identity.executable) else {
            return false;
        };
        if Path::new(path).canonicalize().ok().as_deref() != Some(cys)
            || !matches!(hook.invocation.argv.get(1..), Some([hook, event, flag, _input])
                if hook == b"hook" && event == b"user-prompt-submit" && flag == b"--input")
        {
            return false;
        }
        for _ in 0..8 {
            if pid == self.caller.pid {
                return Caller::from_peer(Some(pid)).ok() == Some(self.caller);
            }
            let Ok(process) = observe(pid) else {
                return false;
            };
            let parent = process.identity.parent;
            if parent == 0 || parent == pid {
                return false;
            }
            pid = parent;
        }
        false
    }
}

#[derive(Clone)]
enum Stage {
    Composer,
    Status(Probe),
    CloseStatus,
    Paste,
    Submit { after: u64 },
    Acknowledge { after: u64 },
    Complete,
}

pub(super) struct Startup {
    pub session: String,
    pub nonce: String,
    pub directive: String,
    stage: Stage,
    pending_write: Option<(StartupWriteReceipt, Stage)>,
    provider: Arc<OnceLock<Provider>>,
    started: Option<(LiveProcess, u64)>,
    account: Option<(u64, u64, String)>,
    acknowledged: Option<u64>,
}

impl Startup {
    pub(super) fn new(session: String, nonce: String, directive: String) -> Self {
        Self {
            session,
            nonce,
            directive,
            stage: Stage::Composer,
            pending_write: None,
            provider: Arc::default(),
            started: None,
            account: None,
            acknowledged: None,
        }
    }

    /// Only a refusal before the first byte may repeat. A failed write may
    /// already have reached the child and holds this launch immediately.
    fn settle_write(&mut self) -> Result<bool, HoldReason> {
        let Some((ticket, previous)) = &self.pending_write else {
            return Ok(true);
        };
        match ticket.state() {
            StartupWriteState::Queued | StartupWriteState::Writing => return Ok(false),
            StartupWriteState::Uncertain => return Err(HoldReason::WitnessLost),
            StartupWriteState::Refused => {
                self.stage = previous.clone();
                self.acknowledged = None;
            }
            StartupWriteState::Written
                if self.acknowledged.is_some()
                    && matches!(self.stage, Stage::Acknowledge { .. }) =>
            {
                self.stage = Stage::Complete;
            }
            StartupWriteState::Written => {}
        }
        self.pending_write = None;
        Ok(true)
    }

    pub(super) fn root_check(
        &self,
        pane: &Arc<Surface>,
        root: Caller,
    ) -> impl Fn() -> bool + Send + Sync + 'static {
        let provider = self.provider.clone();
        let pane = Arc::downgrade(pane);
        move || {
            pane.upgrade().is_some_and(|pane| {
                provider
                    .get()
                    .is_some_and(|p| p.caller == root && p.current(&pane, root, false))
            })
        }
    }

    pub(super) fn observe_provider(
        &self,
        pane: &Surface,
        root: Caller,
        executable: &Path,
        processes: &sysinfo::System,
    ) {
        if self.provider.get().is_none() {
            if let Some(provider) = Provider::detect(pane, root, executable, processes) {
                let _ = self.provider.set(provider);
            }
        }
    }

    pub(super) fn live_at_write(&self, pane: &Surface, root: Caller) -> bool {
        matches!(self.stage, Stage::Complete)
            && self
                .provider
                .get()
                .is_some_and(|provider| provider.current(pane, root, false))
    }

    pub(super) fn tick(
        &mut self,
        pane: &Arc<Surface>,
        slot: &SurfaceSlot,
        root: Caller,
        executable: &Path,
        processes: &sysinfo::System,
        registration: &super::Slot,
    ) -> Result<(), HoldReason> {
        if !self.settle_write()? {
            return Ok(());
        }
        self.observe_provider(pane, root, executable, processes);
        let Some(provider) = self.provider.get() else {
            return Ok(());
        };
        if !provider.current(pane, root, false) {
            return Err(HoldReason::ProcessMismatch);
        }
        if matches!(self.stage, Stage::Complete | Stage::Acknowledge { .. }) {
            return Ok(());
        }
        if !provider.current(pane, root, true) {
            return Ok(());
        }
        let input = pane.input_gen.load(Ordering::Acquire);
        let obs = observe_claude_startup(pane);
        if !obs.frame_consistent()
            || pane.parser.is_poisoned()
            || pane.input_gen.load(Ordering::Acquire) != input
        {
            return Ok(());
        }
        let output = obs.output_gen;
        let mut issued = None;
        let previous = self.stage.clone();
        let mut send = |request| {
            issued = send_startup(pane, slot, root, provider, input, output, request);
            issued.is_some()
        };
        let composer = || at_startup_composer(pane, &obs);
        let empty = || composer() && composer_verdict(&obs, None).reads_empty() == Some(true);
        let process = LiveProcess {
            pid: provider.caller.pid,
            birth: provider.caller.start,
            session: self.session.clone(),
        };
        match &self.stage {
            Stage::Composer if empty() && send(SlotStartupWrite::Status) => {
                self.started = Some((process.clone(), output));
                self.stage = Stage::Status(Probe::new(process, output));
            }
            Stage::Status(probe) => {
                let Some(status) = StatusFrame::parse(&obs.screen) else {
                    return Ok(());
                };
                if !probe.accepts(
                    &process,
                    output,
                    &status,
                    &registration.trusted_cwd.canonical_directory,
                ) {
                    if output > probe.generation {
                        return Err(HoldReason::ProcessMismatch);
                    }
                    return Ok(());
                }
                if status.identity != registration.expected_account.status_identity {
                    return Err(HoldReason::AccountMismatch);
                }
                self.account = Some((
                    output,
                    crate::state::now_epoch() as u64,
                    crate::delivery::digest_text(&obs.screen),
                ));
                self.stage = Stage::CloseStatus;
            }
            Stage::CloseStatus
                if StatusFrame::parse(&obs.screen)
                    .is_some_and(|status| status.session == self.session)
                    && send(SlotStartupWrite::CloseStatus) =>
            {
                self.stage = Stage::Paste;
            }
            Stage::Paste
                if empty() && send(SlotStartupWrite::Directive(self.directive.clone())) =>
            {
                self.stage = Stage::Submit { after: output };
            }
            Stage::Submit { after }
                if output > *after
                    && composer()
                    && composer_verdict(&obs, None).reads_empty() == Some(false) =>
            {
                if send(SlotStartupWrite::SubmitDirective) {
                    self.stage = Stage::Acknowledge { after: output };
                }
            }
            _ => {}
        }
        if let Some(ticket) = issued {
            self.pending_write = Some((ticket, previous));
        }
        Ok(())
    }

    pub(super) fn acknowledge(
        &mut self,
        pane: &Surface,
        root: Caller,
        peer: Option<u32>,
        cys: &Path,
        nonce: &str,
        source: &AckSource,
    ) {
        if self.settle_write().is_err() {
            return;
        }
        if self.pending_write.as_ref().is_some_and(|(ticket, _)| {
            !matches!(
                ticket.state(),
                StartupWriteState::Written | StartupWriteState::Writing
            )
        }) {
            return;
        }
        let Stage::Acknowledge { after } = self.stage else {
            return;
        };
        if source != &AckSource::Hook || nonce != self.nonce {
            return;
        }
        let Some(provider) = self.provider.get() else {
            return;
        };
        if !provider.current(pane, root, false) || !provider.caller_is_directive_hook(peer, cys) {
            return;
        }
        let output = pane.output_gen.load(Ordering::Acquire);
        if output.is_multiple_of(2) && output >= after {
            self.acknowledged = Some(output);
            if self.pending_write.is_none() {
                self.stage = Stage::Complete;
            }
        }
    }

    pub(super) fn proofs(&self, receipt: Receipt, observed: Receipt) -> Option<Proofs> {
        if !matches!(self.stage, Stage::Complete) {
            return None;
        }
        let (process, start) = self.started.as_ref()?;
        let (frame, time, digest) = self.account.as_ref()?;
        let ack = self.acknowledged?;
        let scope = receipt.scope.clone();
        Some(Proofs {
            receipt: Some(observed),
            live_lease: Some(scope.lease),
            live_directory: Some(receipt.directory),
            current_process: Some(process.clone()),
            started: Some(StartedProof {
                scope: scope.clone(),
                process: process.clone(),
                output_generation: *start,
            }),
            account: Some(AccountProof {
                scope: scope.clone(),
                process: process.clone(),
                output_generation: *frame,
                observed_at: *time,
                account: receipt.account,
                organization: receipt.organization,
                observation_digest: digest.clone(),
            }),
            directive: Some(DirectiveProof {
                scope,
                process: process.clone(),
                output_generation: ack,
                directive_digest: receipt.directive_digest,
            }),
        })
    }
}

fn at_startup_composer(pane: &Surface, obs: &PromptObs) -> bool {
    obs.marker_seen
        && !obs.selector_row
        && !obs.busy_near_cursor
        && obs.line.is_some()
        && cys::readiness::modal_foreground(&obs.screen, Some(&obs.marker)).is_none()
        && pane.pending_view().count == 0 // Ghost g3: settled + in flight (head ruling D1)
}

fn send_startup(
    pane: &Arc<Surface>,
    slot: &SurfaceSlot,
    root: Caller,
    provider: &Provider,
    input: u64,
    output: u64,
    request: SlotStartupWrite,
) -> Option<StartupWriteReceipt> {
    let weak_pane = Arc::downgrade(pane);
    let provider = provider.clone();
    pane.write_tx
        .try_send_slot_startup(slot, request, move || {
            weak_pane.upgrade().is_some_and(|pane| {
                pane.input_gen.load(Ordering::Acquire) == input
                    && pane.output_gen.load(Ordering::Acquire) == output
                    && provider.current(&pane, root, true)
            })
        })
        .ok()
}
