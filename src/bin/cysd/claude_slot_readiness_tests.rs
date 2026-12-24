use super::readiness::{
    AccountProof, DirectiveProof, Gate, HoldReason, LaunchScope, LiveProcess, Proofs, Readiness,
    Receipt, StartedProof,
};
use super::wire::Fingerprint;

const CREATED: u64 = 1_000;
const NOW: u64 = 1_018;

pub(super) fn receipt() -> Receipt {
    Receipt {
        scope: LaunchScope {
            lane: "dept-5".into(),
            role: "worker-3".into(),
            slot: "fixture-slot".into(),
            lease: 7,
            surface: 42,
            boot: 3,
            nonce_hash: "fixture-nonce".into(),
        },
        plan: serde_json::json!({"adapter":"claude","cwd":"/fixture/work"}),
        directory: Fingerprint::Unix { dev: 3, ino: 4 },
        account: "fixture-account".into(),
        organization: "fixture-organization".into(),
        directive_digest: "fixture-directive".into(),
    }
}

pub(super) fn matching() -> Proofs {
    let receipt = receipt();
    let process = LiveProcess {
        pid: 4321,
        birth: 99,
        session: "fixture-session".into(),
    };
    Proofs {
        receipt: Some(receipt.clone()),
        live_lease: Some(receipt.scope.lease),
        live_directory: Some(receipt.directory.clone()),
        current_process: Some(process.clone()),
        started: Some(StartedProof {
            scope: receipt.scope.clone(),
            process: process.clone(),
            output_generation: 5,
        }),
        account: Some(AccountProof {
            scope: receipt.scope.clone(),
            process: process.clone(),
            output_generation: 6,
            observed_at: NOW - 1,
            account: receipt.account.clone(),
            organization: receipt.organization.clone(),
            observation_digest: "fixture-observation".into(),
        }),
        directive: Some(DirectiveProof {
            scope: receipt.scope,
            process,
            output_generation: 7,
            directive_digest: receipt.directive_digest,
        }),
    }
}

pub(super) fn gate() -> Gate {
    Gate::new(receipt(), Some("previous-checkpoint".into()), CREATED)
}

#[test]
fn a4094_readiness_requires_every_proof_before_allowing_delivery() {
    for missing in ["receipt", "started", "account", "directive"] {
        let mut proofs = matching();
        match missing {
            "receipt" => proofs.receipt = None,
            "started" => proofs.started = None,
            "account" => proofs.account = None,
            "directive" => proofs.directive = None,
            _ => unreachable!(),
        }
        let mut gate = gate();
        assert_eq!(gate.observe(NOW, &proofs), Readiness::Pending, "{missing}");
        assert!(!gate.can_deliver(), "{missing}");
    }
    let mut gate = gate();
    assert_eq!(gate.observe(NOW, &matching()), Readiness::Ready);
    assert!(gate.can_deliver());
    assert_eq!(gate.verified_observation(), Some("fixture-observation"));
}

#[test]
fn a4094_pending_deadline_uses_elapsed_time_and_exposes_the_original_wall_deadline() {
    let mut gate = gate();
    assert_eq!(gate.status(), ("pending", None, CREATED + 120));
    assert!(!gate.expire_pending(false));
    assert!(gate.expire_pending(true));
    assert_eq!(
        gate.status(),
        ("held", Some(HoldReason::Deadline), CREATED + 120)
    );
    assert_eq!(gate.receipt(), &receipt());
    assert_eq!(gate.checkpoint(), Some("previous-checkpoint"));
    assert!(!gate.expire_pending(true));
    let restored = Gate::restore(&gate.recovery_record().unwrap(), CREATED + 240).unwrap();
    assert_eq!(restored.status(), gate.status());
    assert_eq!(restored.pending_notice(), gate.pending_notice());
}

#[test]
fn a4094_restart_receipt_requires_its_own_lane_and_basename() {
    let original = gate();
    let bytes = original.recovery_record().unwrap();
    let scope = &original.receipt().scope;
    let own_name = format!("claude-slot-launch-{}.json", scope.nonce_hash);
    assert!(super::recover_gate(&bytes, &scope.lane, &own_name, CREATED + 120).is_ok());
    assert!(super::recover_gate(&bytes, "elsewhere", &own_name, CREATED + 120).is_err());
    assert!(super::recover_gate(&bytes, &scope.lane, "another.json", CREATED + 120).is_err());
}

#[test]
fn a4094_readiness_mismatch_holds_and_keeps_the_original_record() {
    for (changed, reason) in [
        ("old receipt", HoldReason::ReceiptMismatch),
        ("reused pid", HoldReason::ProcessMismatch),
        ("another account", HoldReason::AccountMismatch),
        ("another organization", HoldReason::AccountMismatch),
        ("unrelated output", HoldReason::AccountMismatch),
        ("stale directive", HoldReason::DirectiveMismatch),
        ("swapped directory", HoldReason::DirectoryChanged),
    ] {
        let mut proofs = matching();
        match changed {
            "old receipt" => proofs.receipt.as_mut().unwrap().scope.boot -= 1,
            "reused pid" => proofs.current_process.as_mut().unwrap().birth += 1,
            "another account" => proofs.account.as_mut().unwrap().account = "other".into(),
            "another organization" => {
                proofs.account.as_mut().unwrap().organization = "other".into()
            }
            "unrelated output" => proofs.account.as_mut().unwrap().output_generation = 5,
            "stale directive" => {
                proofs.directive.as_mut().unwrap().scope.nonce_hash = "older".into()
            }
            "swapped directory" => {
                proofs.live_directory = Some(Fingerprint::Unix { dev: 3, ino: 5 })
            }
            _ => unreachable!(),
        }
        let mut gate = gate();
        assert_eq!(
            gate.observe(NOW, &proofs),
            Readiness::Held(reason),
            "{changed}"
        );
        assert!(!gate.can_deliver(), "{changed}");
        assert_eq!(gate.receipt(), &receipt());
        assert_eq!(gate.checkpoint(), Some("previous-checkpoint"));
        assert_eq!(gate.observe(NOW + 1, &matching()), Readiness::Held(reason));
    }
}

#[test]
fn a4094_readiness_enforces_deadline_account_freshness_and_revocation() {
    let mut absent = matching();
    absent.account = None;
    let mut pending = gate();
    assert_eq!(pending.observe(CREATED + 119, &absent), Readiness::Pending);
    assert_eq!(
        pending.observe(CREATED + 120, &absent),
        Readiness::Held(HoldReason::Deadline)
    );
    assert!(!pending.can_deliver());

    let mut stale = matching();
    stale.account.as_mut().unwrap().observed_at = NOW - 61;
    let mut pending = gate();
    assert_eq!(
        pending.observe(NOW, &stale),
        Readiness::Held(HoldReason::StaleAccount)
    );

    let mut ready = gate();
    let mut proofs = matching();
    assert_eq!(ready.observe(NOW, &proofs), Readiness::Ready);
    proofs.live_lease = Some(receipt().scope.lease + 1);
    assert_eq!(
        ready.observe(NOW + 1, &proofs),
        Readiness::Held(HoldReason::LeaseChanged)
    );
    assert_eq!(ready.receipt(), &receipt());
    assert_eq!(ready.verified_observation(), Some("fixture-observation"));
    assert!(!ready.can_deliver());
}

#[test]
fn a4094_readiness_never_rebinds_a_ready_receipt_to_a_restarted_process() {
    let mut gate = gate();
    let mut proofs = matching();
    assert_eq!(gate.observe(NOW, &proofs), Readiness::Ready);
    let replacement = LiveProcess {
        pid: 4321,
        birth: 100,
        session: "replacement-session".into(),
    };
    proofs.current_process = Some(replacement.clone());
    proofs.started.as_mut().unwrap().process = replacement.clone();
    proofs.account.as_mut().unwrap().process = replacement.clone();
    proofs.directive.as_mut().unwrap().process = replacement;
    assert_eq!(
        gate.observe(NOW + 1, &proofs),
        Readiness::Held(HoldReason::ProcessMismatch)
    );
    assert_eq!(gate.receipt(), &receipt());
    assert!(!gate.can_deliver());
}

#[test]
fn a4094_restored_readiness_keeps_the_deadline_and_one_pending_hold_notice() {
    let pending = gate();
    let encoded = pending.recovery_record().unwrap();
    let restored = Gate::restore(&encoded, CREATED + 120).unwrap();
    assert!(!restored.can_deliver());
    let notice = restored.pending_notice().unwrap();
    assert_eq!(notice.reason, HoldReason::Deadline);
    assert_eq!(notice.scope, receipt().scope);
    assert_eq!(restored.receipt(), &receipt());
    assert_eq!(restored.checkpoint(), Some("previous-checkpoint"));

    let saved = restored.recovery_record().unwrap();
    let mut restarted = Gate::restore(&saved, CREATED + 240).unwrap();
    assert_eq!(restarted.pending_notice(), Some(notice.clone()));
    assert!(restarted.acknowledge_notice(&notice));
    let saved = restarted.recovery_record().unwrap();
    let mut restarted = Gate::restore(&saved, CREATED + 360).unwrap();
    assert!(restarted.pending_notice().is_none());
    assert!(!restarted.acknowledge_notice(&notice));
    assert!(!restarted.can_deliver());
}

#[test]
fn a4094_restarting_a_ready_generation_requires_new_launch_authority() {
    let mut ready = gate();
    assert_eq!(ready.observe(NOW, &matching()), Readiness::Ready);
    let saved = ready.recovery_record().unwrap();
    let mut restored = Gate::restore(&saved, NOW + 1).unwrap();
    assert_eq!(restored.verified_observation(), Some("fixture-observation"));
    assert_eq!(restored.receipt(), &receipt());
    assert_eq!(restored.checkpoint(), Some("previous-checkpoint"));
    assert_eq!(
        restored.pending_notice().unwrap().reason,
        HoldReason::WitnessLost
    );
    assert_eq!(
        restored.observe(NOW + 2, &matching()),
        Readiness::Held(HoldReason::WitnessLost)
    );
    assert!(!restored.can_deliver());
}

#[test]
fn a4094_ready_requires_a_durable_witness_but_revocation_cannot_wait_for_disk() {
    let mut gate = gate();
    let mut proofs = matching();
    let denied = gate.observe_durably(NOW, &proofs, |_| Err(std::io::Error::other("disk fault")));
    assert!(denied.is_err());
    assert!(!gate.can_deliver());
    assert_eq!(gate.verified_observation(), None);

    let mut ready_bytes = Vec::new();
    assert_eq!(
        gate.observe_durably(NOW, &proofs, |bytes| {
            ready_bytes.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap(),
        Readiness::Ready
    );
    assert!(gate.can_deliver());
    let recovered = Gate::restore(&ready_bytes, NOW + 1).unwrap();
    assert_eq!(
        recovered.verified_observation(),
        Some("fixture-observation")
    );

    proofs.live_lease = Some(receipt().scope.lease + 1);
    let denied = gate.observe_durably(NOW + 1, &proofs, |_| {
        Err(std::io::Error::other("disk fault"))
    });
    assert!(denied.is_err());
    assert!(!gate.can_deliver());
    assert_eq!(
        gate.pending_notice().unwrap().reason,
        HoldReason::LeaseChanged
    );
    assert_eq!(gate.receipt(), &receipt());
    assert_eq!(gate.checkpoint(), Some("previous-checkpoint"));

    let mut held_bytes = Vec::new();
    assert_eq!(
        gate.observe_durably(NOW + 2, &matching(), |bytes| {
            held_bytes.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap(),
        Readiness::Held(HoldReason::LeaseChanged)
    );
    let recovered = Gate::restore(&held_bytes, NOW + 3).unwrap();
    assert_eq!(recovered.pending_notice(), gate.pending_notice());
    assert!(!recovered.can_deliver());
}
