//! Readiness for one governed launch. Witnesses originate in daemon-owned
//! observers; clients cannot submit these records through the launch RPC.

use super::wire::Fingerprint;
use serde::{Deserialize, Serialize};
use std::io;

pub(super) const PENDING_SECONDS: u64 = 120;
const ACCOUNT_FRESH_SECONDS: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchScope {
    pub lane: String,
    pub role: String,
    pub slot: String,
    pub lease: u64,
    pub surface: u64,
    pub boot: u64,
    pub nonce_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub scope: LaunchScope,
    pub plan: serde_json::Value,
    pub directory: Fingerprint,
    pub account: String,
    pub organization: String,
    pub directive_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LiveProcess {
    pub pid: u32,
    pub birth: u64,
    pub session: String,
}

pub(super) struct StartedProof {
    pub scope: LaunchScope,
    pub process: LiveProcess,
    pub output_generation: u64,
}

pub(super) struct AccountProof {
    pub scope: LaunchScope,
    pub process: LiveProcess,
    pub output_generation: u64,
    pub observed_at: u64,
    pub account: String,
    pub organization: String,
    pub observation_digest: String,
}

pub(super) struct DirectiveProof {
    pub scope: LaunchScope,
    pub process: LiveProcess,
    pub output_generation: u64,
    pub directive_digest: String,
}

#[derive(Default)]
pub(super) struct Proofs {
    pub receipt: Option<Receipt>,
    pub live_lease: Option<u64>,
    pub live_directory: Option<Fingerprint>,
    pub current_process: Option<LiveProcess>,
    pub started: Option<StartedProof>,
    pub account: Option<AccountProof>,
    pub directive: Option<DirectiveProof>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum HoldReason {
    Deadline,
    ReceiptMismatch,
    LeaseChanged,
    DirectoryChanged,
    ProcessMismatch,
    AccountMismatch,
    StaleAccount,
    DirectiveMismatch,
    WitnessLost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Readiness {
    Pending,
    Ready,
    Held(HoldReason),
}

/// Keeps the original receipt and checkpoint even after a terminal refusal.
/// A held generation can be superseded only through a new authorized launch.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gate {
    state: Readiness,
    receipt: Receipt,
    checkpoint: Option<String>,
    created_at: u64,
    verified_observation: Option<String>,
    bound_process: Option<LiveProcess>,
    notice_acknowledged: bool,
    #[serde(skip)]
    needs_persist: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HoldNotice {
    pub scope: LaunchScope,
    pub reason: HoldReason,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoveryRecord {
    schema_version: u32,
    gate: Gate,
}

impl Gate {
    pub(super) fn new(receipt: Receipt, checkpoint: Option<String>, created_at: u64) -> Self {
        Self {
            state: Readiness::Pending,
            receipt,
            checkpoint,
            created_at,
            verified_observation: None,
            bound_process: None,
            notice_acknowledged: false,
            needs_persist: true,
        }
    }

    pub(super) fn can_deliver(&self) -> bool {
        self.state == Readiness::Ready
    }

    pub(super) fn awaiting_readiness(&self, now: u64) -> bool {
        self.is_pending() && !self.deadline_elapsed(now)
    }

    pub(super) fn is_pending(&self) -> bool {
        self.state == Readiness::Pending
    }

    pub(super) fn status(&self) -> (&'static str, Option<HoldReason>, u64) {
        let (state, reason) = match self.state {
            Readiness::Pending => ("pending", None),
            Readiness::Ready => ("ready", None),
            Readiness::Held(reason) => ("held", Some(reason)),
        };
        (
            state,
            reason,
            self.created_at.saturating_add(PENDING_SECONDS),
        )
    }

    pub(super) fn expire_pending(&mut self, elapsed: bool) -> bool {
        if elapsed && self.state == Readiness::Pending {
            self.hold(HoldReason::Deadline);
            true
        } else {
            false
        }
    }

    pub(super) fn persist_dirty(
        &mut self,
        persist: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.needs_persist {
            persist(&self.recovery_record()?)?;
            self.needs_persist = false;
        }
        Ok(())
    }

    pub(super) fn receipt(&self) -> &Receipt {
        &self.receipt
    }

    pub(super) fn checkpoint(&self) -> Option<&str> {
        self.checkpoint.as_deref()
    }

    pub(super) fn verified_observation(&self) -> Option<&str> {
        self.verified_observation.as_deref()
    }

    /// The hold and its notice marker travel in the same persisted record.
    pub(super) fn recovery_record(&self) -> io::Result<Vec<u8>> {
        serde_json::to_vec(&RecoveryRecord {
            schema_version: 1,
            gate: self.clone(),
        })
        .map_err(io::Error::other)
    }

    pub(super) fn restore(bytes: &[u8], now: u64) -> io::Result<Self> {
        let record: RecoveryRecord = serde_json::from_slice(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if record.schema_version != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown Claude launch recovery schema",
            ));
        }
        let mut gate = record.gate;
        // An old Ready result cannot grant write authority in a new daemon.
        match gate.state {
            Readiness::Ready => {
                gate.hold(HoldReason::WitnessLost);
            }
            Readiness::Pending if gate.deadline_elapsed(now) => {
                gate.hold(HoldReason::Deadline);
            }
            _ => {}
        }
        Ok(gate)
    }

    pub(super) fn pending_notice(&self) -> Option<HoldNotice> {
        match self.state {
            Readiness::Held(reason) if !self.notice_acknowledged => Some(HoldNotice {
                scope: self.receipt.scope.clone(),
                reason,
            }),
            _ => None,
        }
    }

    pub(super) fn acknowledge_notice(&mut self, notice: &HoldNotice) -> bool {
        if self.pending_notice().as_ref() != Some(notice) {
            return false;
        }
        self.notice_acknowledged = true;
        self.needs_persist = true;
        true
    }

    /// Publish write authority only after the corresponding record is durable.
    /// Revocation takes effect in memory even when the record cannot be saved.
    #[cfg(test)]
    pub(super) fn observe_durably(
        &mut self,
        now: u64,
        proofs: &Proofs,
        persist: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<Readiness> {
        self.observe_until(now, self.deadline_elapsed(now), proofs, persist)
    }

    pub(super) fn observe_until(
        &mut self,
        now: u64,
        elapsed: bool,
        proofs: &Proofs,
        persist: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<Readiness> {
        let mut observed = self.clone();
        let state = observed.observe_inner(now, elapsed, proofs);
        if !observed.needs_persist {
            return Ok(state);
        }
        if let Err(error) = observed.recovery_record().and_then(|bytes| persist(&bytes)) {
            if matches!(state, Readiness::Held(_)) {
                *self = observed;
            }
            return Err(error);
        }
        observed.needs_persist = false;
        *self = observed;
        Ok(state)
    }

    #[cfg(test)]
    pub(super) fn observe(&mut self, now: u64, proofs: &Proofs) -> Readiness {
        self.observe_inner(now, self.deadline_elapsed(now), proofs)
    }

    fn observe_inner(&mut self, now: u64, elapsed: bool, proofs: &Proofs) -> Readiness {
        if matches!(self.state, Readiness::Held(_)) {
            return self.state;
        }
        if let Some(reason) = self.mismatch(now, proofs) {
            return self.hold(reason);
        }
        if self.state == Readiness::Pending && elapsed {
            return self.hold(HoldReason::Deadline);
        }
        let (started, observation) = match (
            &proofs.receipt,
            proofs.live_lease,
            &proofs.live_directory,
            &proofs.current_process,
            &proofs.started,
            &proofs.account,
            &proofs.directive,
        ) {
            (Some(_), Some(_), Some(_), Some(_), Some(started), Some(account), Some(_)) => {
                (started, account)
            }
            _ if self.can_deliver() => return self.hold(HoldReason::WitnessLost),
            _ => return Readiness::Pending,
        };
        if !self.can_deliver() {
            self.bound_process = Some(started.process.clone());
            self.verified_observation = Some(observation.observation_digest.clone());
            self.state = Readiness::Ready;
            self.needs_persist = true;
        }
        self.state
    }

    pub(super) fn hold(&mut self, reason: HoldReason) -> Readiness {
        if matches!(self.state, Readiness::Held(_)) {
            return self.state;
        }
        self.state = Readiness::Held(reason);
        self.notice_acknowledged = false;
        self.needs_persist = true;
        self.state
    }

    fn deadline_elapsed(&self, now: u64) -> bool {
        now >= self.created_at.saturating_add(PENDING_SECONDS)
    }

    fn mismatch(&self, now: u64, proofs: &Proofs) -> Option<HoldReason> {
        let expected = &self.receipt;
        if proofs
            .receipt
            .as_ref()
            .is_some_and(|actual| actual != expected)
        {
            return Some(HoldReason::ReceiptMismatch);
        }
        if proofs
            .live_lease
            .is_some_and(|lease| lease != expected.scope.lease)
        {
            return Some(HoldReason::LeaseChanged);
        }
        if proofs
            .live_directory
            .as_ref()
            .is_some_and(|actual| actual != &expected.directory)
        {
            return Some(HoldReason::DirectoryChanged);
        }
        let started = proofs.started.as_ref();
        if started.is_some_and(|proof| {
            proof.scope != expected.scope
                || proof.process.pid == 0
                || proof.process.birth == 0
                || proof.process.session.is_empty()
                || self
                    .bound_process
                    .as_ref()
                    .is_some_and(|bound| bound != &proof.process)
                || proofs
                    .current_process
                    .as_ref()
                    .is_some_and(|actual| actual != &proof.process)
        }) {
            return Some(HoldReason::ProcessMismatch);
        }
        if let Some(proof) = &proofs.account {
            if proof.scope != expected.scope
                || proof.account != expected.account
                || proof.organization != expected.organization
                || proof.observation_digest.is_empty()
                || started.is_some_and(|start| {
                    proof.process != start.process
                        || proof.output_generation <= start.output_generation
                })
            {
                return Some(HoldReason::AccountMismatch);
            }
            if proof.observed_at < self.created_at
                || proof.observed_at > now
                || (self.state == Readiness::Pending
                    && now - proof.observed_at > ACCOUNT_FRESH_SECONDS)
            {
                return Some(HoldReason::StaleAccount);
            }
        }
        if proofs.directive.as_ref().is_some_and(|proof| {
            proof.scope != expected.scope
                || proof.directive_digest != expected.directive_digest
                || started.is_some_and(|start| {
                    proof.process != start.process
                        || proof.output_generation <= start.output_generation
                })
        }) {
            return Some(HoldReason::DirectiveMismatch);
        }
        None
    }
}
