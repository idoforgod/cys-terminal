//! Delivery policy for the original enqueue time of a governed launch.

use super::readiness::{Gate, LaunchScope, Readiness};
use crate::agent_write::{Phase, Proof, ProofContext};
use crate::receiver::ProofLoss;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

const MAX_GOVERNED_TTL: u64 = 6 * 60 * 60;

/// Stored with a governed WAL row so role reuse or daemon recovery cannot
/// turn an old account-bound delivery into ordinary unscoped work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum QueueStamp {
    Scoped { scope: LaunchScope, deadline: u64 },
    Malformed,
}

impl QueueStamp {
    pub(crate) fn new(
        scope: LaunchScope,
        enqueued_at: u64,
        ttl: Option<u64>,
        default_ttl: u64,
    ) -> Self {
        Self::Scoped {
            scope,
            deadline: Deadline::governed(enqueued_at, ttl, default_ttl).at(),
        }
    }

    pub(crate) fn expired_at(&self, now: f64) -> bool {
        match self {
            Self::Scoped { deadline, .. } => now >= *deadline as f64,
            Self::Malformed => true,
        }
    }

    pub(crate) fn compatible(left: Option<&Self>, right: Option<&Self>) -> bool {
        match (left, right) {
            (None, None) => true,
            (Some(Self::Scoped { scope: a, .. }), Some(Self::Scoped { scope: b, .. })) => a == b,
            _ => false,
        }
    }

    pub(crate) fn may_rehome(&self, target: Option<&LaunchScope>) -> bool {
        matches!(self, Self::Scoped { scope, .. } if target == Some(scope))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Deadline(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeliveryDecision {
    Hold,
    Expire,
    Allow,
}

impl Deadline {
    pub(super) fn governed(enqueued_at: u64, requested_ttl: Option<u64>, default_ttl: u64) -> Self {
        let ttl = match requested_ttl.unwrap_or(default_ttl) {
            0 => MAX_GOVERNED_TTL,
            positive => positive.min(MAX_GOVERNED_TTL),
        };
        Self(enqueued_at.saturating_add(ttl))
    }

    pub(super) fn at(self) -> u64 {
        self.0
    }

    pub(super) fn decision(self, now: u64, state: Readiness) -> DeliveryDecision {
        if now >= self.at() {
            return DeliveryDecision::Expire;
        }
        if state == Readiness::Ready {
            return DeliveryDecision::Allow;
        }
        DeliveryDecision::Hold
    }
}

/// One writer job's scope. The final writer must compare this judgment again
/// before writing either the body or the separately timed Return.
pub(super) struct Admission {
    scope: LaunchScope,
    deadline: Deadline,
}

/// Only an internally published governed launch may authorize work for its slot.
/// An old WAL row with no matching live publication remains held until expiry.
#[derive(Clone)]
pub(crate) struct SurfaceSlot(Arc<SlotState>);

type LiveCheck = dyn Fn() -> Result<(), super::readiness::HoldReason> + Send + Sync;

struct SlotState {
    gate: Arc<Mutex<Gate>>,
    scope: LaunchScope,
    live: OnceLock<Box<LiveCheck>>,
    root_provider: OnceLock<Box<dyn Fn() -> bool + Send + Sync>>,
    release_deadline: Option<Instant>,
}

impl SurfaceSlot {
    pub(super) fn new(gate: Arc<Mutex<Gate>>) -> Self {
        Self::with_deadline(gate, None)
    }

    pub(super) fn with_deadline(gate: Arc<Mutex<Gate>>, release_deadline: Option<Instant>) -> Self {
        let scope = gate
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .receipt()
            .scope
            .clone();
        Self(Arc::new(SlotState {
            gate,
            scope,
            live: OnceLock::new(),
            root_provider: OnceLock::new(),
            release_deadline,
        }))
    }

    pub(crate) fn scope(&self) -> &LaunchScope {
        &self.0.scope
    }

    pub(super) fn install_live_check(&self, live: Box<LiveCheck>) -> bool {
        self.0.live.set(live).is_ok()
    }

    pub(super) fn install_root_check(&self, check: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.0.root_provider.set(Box::new(check));
    }

    pub(crate) fn root_is_provider(&self) -> bool {
        self.0.root_provider.get().is_some_and(|check| check())
    }

    pub(crate) fn same_launch(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn allows_delivery(&self) -> bool {
        if !self
            .0
            .gate
            .lock()
            .ok()
            .is_some_and(|gate| gate.can_deliver())
        {
            return false;
        }
        self.recheck_live()
    }

    fn recheck_live(&self) -> bool {
        if let Some(check) = self.0.live.get() {
            if let Err(reason) = check() {
                self.hold(reason);
                return false;
            }
        }
        self.0
            .gate
            .lock()
            .ok()
            .is_some_and(|gate| gate.can_deliver())
    }

    pub(crate) fn allows_release(&self) -> bool {
        self.0
            .gate
            .lock()
            .ok()
            .is_some_and(|gate| match self.0.release_deadline {
                Some(deadline) => Instant::now() < deadline && gate.is_pending(),
                None => gate.awaiting_readiness(crate::state::now_epoch() as u64),
            })
    }

    pub(crate) fn status_wire(&self) -> serde_json::Value {
        self.0.gate.lock().ok().map_or_else(
            || serde_json::json!({"state": "held", "reason": "readiness_unavailable"}),
            |gate| {
                let (state, reason, deadline) = gate.status();
                let scope = &gate.receipt().scope;
                serde_json::json!({"state": state, "reason": reason, "deadline": deadline,
                    "slot_id": scope.slot, "lease_generation": scope.lease,
                    "boot_generation": scope.boot})
            },
        )
    }

    pub(super) fn receipt(&self) -> Option<super::readiness::Receipt> {
        self.0.gate.lock().ok().map(|gate| gate.receipt().clone())
    }

    pub(super) fn observe_durably(
        &self,
        path: &std::path::Path,
        now: u64,
        proofs: &super::readiness::Proofs,
    ) -> std::io::Result<Readiness> {
        let elapsed = self
            .0
            .release_deadline
            .is_some_and(|deadline| Instant::now() >= deadline);
        self.0
            .gate
            .lock()
            .map_err(|_| std::io::Error::other("slot readiness unavailable"))?
            .observe_until(now, elapsed, proofs, |bytes| {
                cys::pack::write_atomic_durable(path, bytes)
            })
    }

    pub(super) fn hold(&self, reason: super::readiness::HoldReason) {
        if let Ok(mut gate) = self.0.gate.lock() {
            gate.hold(reason);
        }
    }

    pub(super) fn expire_durably(
        &self,
        path: &std::path::Path,
        elapsed: bool,
    ) -> std::io::Result<Option<super::readiness::HoldNotice>> {
        let mut gate = self
            .0
            .gate
            .lock()
            .map_err(|_| std::io::Error::other("slot readiness unavailable"))?;
        gate.expire_pending(elapsed);
        gate.persist_dirty(|bytes| cys::pack::write_atomic_durable(path, bytes))?;
        Ok(gate.pending_notice())
    }

    pub(super) fn acknowledge_notice(
        &self,
        path: &std::path::Path,
        notice: &super::readiness::HoldNotice,
    ) -> std::io::Result<()> {
        let mut gate = self
            .0
            .gate
            .lock()
            .map_err(|_| std::io::Error::other("slot readiness unavailable"))?;
        let mut acknowledged = gate.clone();
        acknowledged.acknowledge_notice(notice);
        acknowledged.persist_dirty(|bytes| cys::pack::write_atomic_durable(path, bytes))?;
        *gate = acknowledged;
        Ok(())
    }

    pub(crate) fn bind_receiver(&self, receiver: Arc<dyn Proof>) -> Arc<dyn Proof> {
        Arc::new(DeliveryProof {
            receiver,
            slot: self.clone(),
            admission: None,
            now: || crate::state::now_epoch() as u64,
        })
    }

    pub(crate) fn stamp(&self, enqueued_at: u64, ttl: Option<u64>, default_ttl: u64) -> QueueStamp {
        match self.0.gate.lock() {
            Ok(gate) => {
                QueueStamp::new(gate.receipt().scope.clone(), enqueued_at, ttl, default_ttl)
            }
            Err(_) => QueueStamp::Malformed,
        }
    }

    #[cfg(test)]
    pub(crate) fn pending_fixture(surface: u64) -> (Self, LaunchScope) {
        let mut receipt = super::readiness_tests::receipt();
        receipt.scope.surface = surface;
        let scope = receipt.scope.clone();
        let gate = Gate::new(receipt, None, crate::state::now_epoch() as u64);
        (Self::new(Arc::new(Mutex::new(gate))), scope)
    }
}

pub(crate) struct QueueGrant {
    slot: SurfaceSlot,
    admission: Admission,
}

impl QueueGrant {
    pub(crate) fn constrain_deadline(&mut self, stamp: &QueueStamp) {
        if let QueueStamp::Scoped { deadline, .. } = stamp {
            self.admission.deadline.0 = self.admission.deadline.0.min(*deadline);
        }
    }

    pub(crate) fn wrap(self, receiver: Arc<dyn Proof>) -> Arc<dyn Proof> {
        Arc::new(DeliveryProof::new(
            receiver,
            self.slot,
            self.admission,
            || crate::state::now_epoch() as u64,
        ))
    }
}

pub(crate) fn admit_queued_write(
    receiver: Option<&SurfaceSlot>,
    stamp: Option<&QueueStamp>,
    now: u64,
) -> Result<Option<QueueGrant>, ()> {
    match (receiver, stamp) {
        (None, None) => Ok(None),
        (Some(receiver), Some(QueueStamp::Scoped { scope, deadline })) => {
            let gate = receiver.0.gate.lock().map_err(|_| ())?;
            if gate.receipt().scope != *scope || !gate.can_deliver() {
                return Err(());
            }
            let admission =
                Admission::new(scope, Deadline(*deadline), now, Readiness::Ready).ok_or(())?;
            Ok(Some(QueueGrant {
                slot: receiver.clone(),
                admission,
            }))
        }
        _ => Err(()),
    }
}

impl Admission {
    pub(super) fn new(
        scope: &LaunchScope,
        deadline: Deadline,
        now: u64,
        state: Readiness,
    ) -> Option<Self> {
        (deadline.decision(now, state) == DeliveryDecision::Allow).then(|| Self {
            scope: scope.clone(),
            deadline,
        })
    }

    pub(super) fn valid_now(&self, live: &LaunchScope, now: u64, state: Readiness) -> bool {
        live == &self.scope && self.deadline.decision(now, state) == DeliveryDecision::Allow
    }
}

/// Compose slot authorization with the writer's existing live receiver proof.
/// Every native boundary, including the delayed Return, checks both proofs.
pub(super) struct DeliveryProof {
    receiver: Arc<dyn Proof>,
    slot: SurfaceSlot,
    admission: Option<Admission>,
    now: fn() -> u64,
}

impl DeliveryProof {
    pub(super) fn new(
        receiver: Arc<dyn Proof>,
        slot: SurfaceSlot,
        admission: Admission,
        now: fn() -> u64,
    ) -> Self {
        Self {
            receiver,
            slot,
            admission: Some(admission),
            now,
        }
    }

    fn verify(&self) -> Result<(), ProofLoss> {
        if !self.slot.allows_delivery() {
            return Err(ProofLoss::EpochMoved);
        }
        let gate = self.slot.0.gate.lock().map_err(|_| ProofLoss::EpochMoved)?;
        if gate.can_deliver()
            && self.admission.as_ref().is_none_or(|admission| {
                admission.valid_now(&gate.receipt().scope, (self.now)(), Readiness::Ready)
            })
        {
            Ok(())
        } else {
            Err(ProofLoss::EpochMoved)
        }
    }
}

impl Proof for DeliveryProof {
    fn admit(&self) -> Result<(), ProofLoss> {
        self.receiver.admit()?;
        self.verify()
    }

    fn recheck(&self, phase: Phase) -> Result<(), ProofLoss> {
        self.receiver.recheck(phase)?;
        self.verify()
    }

    fn admit_context(&self, context: &ProofContext<'_>) -> Result<(), ProofLoss> {
        self.receiver.admit_context(context)?;
        self.verify()
    }

    fn recheck_context(&self, phase: Phase, context: &ProofContext<'_>) -> Result<(), ProofLoss> {
        self.receiver.recheck_context(phase, context)?;
        self.verify()
    }
}
