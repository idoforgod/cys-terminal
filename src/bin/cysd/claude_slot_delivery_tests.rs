use super::delivery::{Admission, Deadline, DeliveryDecision};
use super::readiness::Readiness;

#[test]
fn a4094_governed_queue_has_a_wall_deadline_despite_default_or_unbounded_ttl() {
    let capped = Deadline::governed(1_000, Some(0), 3_600);
    assert_eq!(capped.at(), 1_000 + 21_600);
    assert_eq!(Deadline::governed(1_000, None, 0), capped);
    assert_eq!(Deadline::governed(1_000, Some(86_400), 600), capped);
    assert_eq!(Deadline::governed(1_000, Some(30), 0).at(), 1_030);
    assert_eq!(Deadline::governed(1_000, None, 30).at(), 1_030);
    assert_eq!(
        capped.decision(22_599, Readiness::Pending),
        DeliveryDecision::Hold
    );
    assert_eq!(
        capped.decision(22_600, Readiness::Pending),
        DeliveryDecision::Expire
    );
    assert_eq!(
        capped.decision(22_600, Readiness::Ready),
        DeliveryDecision::Expire
    );
}

#[test]
fn a4094_governed_delivery_grant_cannot_submit_after_lease_or_boot_changes() {
    let expected = super::readiness_tests::receipt().scope;
    let deadline = Deadline::governed(1_000, Some(60), 0);
    let issued = Admission::new(&expected, deadline, 1_010, Readiness::Ready).unwrap();
    assert!(issued.valid_now(&expected, 1_012, Readiness::Ready));
    assert!(!issued.valid_now(&expected, 1_012, Readiness::Pending));
    assert!(!issued.valid_now(&expected, 1_060, Readiness::Ready));

    let mut newer = expected.clone();
    newer.boot += 1;
    assert!(!issued.valid_now(&newer, 1_012, Readiness::Ready));
    let mut rotated = expected;
    rotated.lease += 1;
    assert!(!issued.valid_now(&rotated, 1_012, Readiness::Ready));
}

#[test]
fn a4094_wal_rehome_keeps_an_old_governed_incarnation_out_of_a_replacement_queue() {
    use super::delivery::QueueStamp;

    let scope = super::readiness_tests::receipt().scope;
    let older = QueueStamp::new(scope.clone(), 1_000, Some(30), 0);
    let mut new = scope.clone();
    new.boot += 1;
    assert!(older.may_rehome(Some(&scope)));
    assert!(!older.may_rehome(Some(&new)));
    assert!(!older.may_rehome(None));
    assert!(!QueueStamp::Malformed.may_rehome(Some(&scope)));
}

#[test]
fn a4094_writer_proof_blocks_return_when_ready_lease_is_revoked_after_body() {
    use super::delivery::{DeliveryProof, SurfaceSlot};
    use super::readiness_tests::{gate, matching};
    use crate::agent_write::{PassThrough, Phase, Proof};
    use crate::receiver::ProofLoss;
    use std::sync::{Arc, Mutex};

    let mut live = gate();
    let mut observations = matching();
    assert_eq!(live.observe(1_018, &observations), Readiness::Ready);
    let grant = Admission::new(
        &live.receipt().scope,
        Deadline::governed(1_000, Some(60), 0),
        1_018,
        Readiness::Ready,
    )
    .unwrap();
    let gate = Arc::new(Mutex::new(live));
    let writer = DeliveryProof::new(
        Arc::new(PassThrough),
        SurfaceSlot::new(gate.clone()),
        grant,
        || 1_019,
    );
    assert_eq!(writer.admit(), Ok(()));
    assert_eq!(writer.recheck(Phase::Body), Ok(()));

    observations.live_lease = Some(8);
    gate.lock().unwrap().observe(1_019, &observations);
    assert_eq!(writer.recheck(Phase::Submit), Err(ProofLoss::EpochMoved));
    assert!(!ProofLoss::EpochMoved.resumable());
}

#[test]
fn a4094_queue_admission_binds_merge_scope_and_the_earliest_deadline() {
    use super::delivery::{admit_queued_write, QueueStamp, SurfaceSlot};
    use super::readiness_tests::{gate, matching};
    use crate::agent_write::{PassThrough, Phase};
    use crate::receiver::ProofLoss;
    use std::sync::{Arc, Mutex};

    let gate = Arc::new(Mutex::new(gate()));
    let surface = SurfaceSlot::new(gate.clone());
    let scope = gate.lock().unwrap().receipt().scope.clone();
    let now = crate::state::now_epoch() as u64;
    let head = QueueStamp::new(scope.clone(), now, Some(60), 0);
    let mut other_scope = scope.clone();
    other_scope.lease += 1;
    let foreign = QueueStamp::new(other_scope, now, Some(60), 0);
    assert!(!QueueStamp::compatible(Some(&head), Some(&foreign)));
    assert!(!QueueStamp::compatible(None, Some(&head)));
    assert!(admit_queued_write(None, Some(&head), now).is_err());
    assert!(admit_queued_write(Some(&surface), None, now).is_err());
    assert!(admit_queued_write(Some(&surface), Some(&head), now).is_err());

    assert_eq!(
        gate.lock().unwrap().observe(1_018, &matching()),
        Readiness::Ready
    );
    assert!(admit_queued_write(Some(&surface), Some(&foreign), now).is_err());
    let mut grant = admit_queued_write(Some(&surface), Some(&head), now)
        .unwrap()
        .unwrap();
    let earlier = QueueStamp::new(scope, now - 1, Some(1), 0);
    assert!(QueueStamp::compatible(Some(&head), Some(&earlier)));
    grant.constrain_deadline(&earlier);
    let writer = grant.wrap(Arc::new(PassThrough));
    assert_eq!(writer.recheck(Phase::Submit), Err(ProofLoss::EpochMoved));
}
