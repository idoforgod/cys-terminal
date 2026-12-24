#![cfg(test)]

use super::*;
use serde_json::{json, Value};

const GOLDEN: &[u8] = include_bytes!("fixtures/queue-quarantine-intent-v1.json");
const GOLDEN_WITNESS: &[u8] = include_bytes!("fixtures/queue-quarantine-intent-v1-witness.json");

/// S6 of the reflection: a folder is flushed through the handle that we open. On Windows this test asks the real system; and where a disk
/// there refuses it, the quarantine goes on. Every other error, and every error on a Mac, still counts.
#[test]
fn reflect_s6_a_folder_that_cannot_be_flushed_on_windows_does_not_hold_the_queue() {
    use native::folder_synced;
    let refused = |kind: io::ErrorKind| Err::<(), _>(io::Error::from(kind));
    let root = std::env::temp_dir().join(format!("cys-reflect-s6-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let clock = Instant::now;
    let budget = Budget { deadline: clock() + Duration::from_secs(30), now: &clock };
    let real = native::NativeFs::new().sync_directory(&root, &budget);
    std::fs::remove_dir(&root).unwrap();
    real.expect("a folder of our own cannot be flushed the way we open it");
    for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::Unsupported] {
        assert!(folder_synced(refused(kind), true).is_ok() && folder_synced(refused(kind), false).is_err(), "{kind:?}");
    }
    assert!(folder_synced(refused(io::ErrorKind::TimedOut), true).is_err() && folder_synced(Ok(()), false).is_ok());
}

#[test]
fn q14_literal_intent_is_a_stable_versioned_document() {
    for literal in [GOLDEN, GOLDEN_WITNESS] {
        let intent = Intent::decode(literal).expect("the literal v1 fixture is valid");
        let fixture: Value = serde_json::from_slice(literal).unwrap();
        assert_eq!(serde_json::to_value(intent).unwrap(), fixture);
    }
    let mut invalid: Value = serde_json::from_slice(GOLDEN_WITNESS).unwrap();
    invalid["custody_witness"]["generation"] = json!("44444444444444444444444444444444");
    assert!(Intent::decode(&serde_json::to_vec(&invalid).unwrap()).is_err());
}

#[test]
fn q14_refuses_bad_identity_and_nonliteral_member_substitutions() {
    let golden: Value = serde_json::from_slice(GOLDEN).unwrap();
    for (pointer, bad) in [
        ("/schema", json!("cys.queue-quarantine-intent.v2")),
        ("/root/canonical_path", json!("relative-root")),
        ("/members/1/name", json!("queue-state.json")),
        ("/members/2/name", json!("../queue-write-holds.json")),
        ("/members/0/identity/device", json!(99)),
        ("/members/1/identity/mtime_nanos", json!(1_000_000_000)),
        ("/members/2/observed", json!("absent")),
        ("/members/2/sha256", json!("unknown")),
        (
            "/alert_attribution/path",
            json!("../alert-attribution.json"),
        ),
        ("/counts/expired", json!("unavailable")),
        ("/notice/revision", json!(0)),
        ("/notice/acknowledged_revision", json!(2)),
    ] {
        let mut altered = golden.clone();
        *altered.pointer_mut(pointer).expect("literal fixture path") = bad;
        assert!(
            Intent::decode(&serde_json::to_vec(&altered).unwrap()).is_err(),
            "mutated intent must fail closed: {pointer}",
        );
    }
}

#[test]
fn q19_cross_rename_identity_ignores_ctime_but_refuses_a_substitute() {
    let intent = Intent::decode(GOLDEN).unwrap();
    let original = intent.members[2].identity.as_ref().unwrap();
    let mut renamed = original.clone();
    renamed.ctime_seconds += 1;
    assert!(original.same_contents_identity(&renamed));

    let mut replacement = renamed;
    replacement.inode += 1;
    assert!(!original.same_contents_identity(&replacement));
}

#[test]
fn q38_only_verified_causes_name_a_clearing_action() {
    for (cause, expected) in [
        (
            Cause::ImmutableFlag,
            "Clear the uchg or schg flag that prevents changes to this file.",
        ),
        (
            Cause::DeleteDenyingHandle,
            "Close the application or process holding the file open.",
        ),
        (
            Cause::Unknown,
            "Cause unknown. No clearing action verified.",
        ),
        (
            Cause::NoOsResult,
            "No OS result before the response deadline.",
        ),
    ] {
        assert_eq!(
            Fault {
                file: MEMBERS[0].to_owned(),
                error: "native error".to_owned(),
                cause
            }
            .clearing_action(),
            expected,
        );
    }
}

mod custody {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct Specimen {
        files: RefCell<BTreeMap<PathBuf, Witness>>,
        calls: RefCell<Vec<(String, PathBuf)>>,
        fail_write: Cell<bool>,
        fail_next_sync: Cell<bool>,
        expire_after_move: Cell<bool>,
        expired: Cell<bool>,
        late_reads: Cell<usize>,
        late_completion: Cell<bool>,
        late_witness: Cell<bool>,
        live_bytes: RefCell<BTreeMap<PathBuf, Vec<u8>>>,
        recreate_at_completion: Cell<bool>,
        recreate_at_witness: Cell<bool>,
        staged: RefCell<Option<Intent>>,
        published: RefCell<Option<Intent>>,
        root: RefCell<Option<RootIdentity>>,
    }

    impl CustodyFs for Specimen {
        fn stage_intent(&self, folder: &Path, intent: &Intent, _: &Budget<'_>) -> io::Result<()> {
            self.calls
                .borrow_mut()
                .push(("intent".into(), folder.to_owned()));
            if self.fail_write.get() {
                return Err(io::Error::other("intent write"));
            }
            self.staged.replace(Some(intent.clone()));
            Ok(())
        }

        fn publish_intent(&self, folder: &Path) -> io::Result<()> {
            let staged = self.staged.take().expect("staged intent");
            self.calls
                .borrow_mut()
                .push(("publish".into(), folder.to_owned()));
            if (staged.state == State::Complete
                && staged.custody_witness.is_none()
                && self.late_completion.get())
                || (staged.custody_witness.is_some() && self.late_witness.get())
            {
                self.expired.set(true);
            }
            if staged.state == State::Complete && self.recreate_at_completion.get() {
                let mut files = self.files.borrow_mut();
                let old = files.get(&folder.join(MEMBERS[0])).unwrap().clone();
                files.insert(staged.root.canonical_path.join(MEMBERS[0]), old);
            }
            if staged.custody_witness.is_some() && self.recreate_at_witness.replace(false) {
                set_live(
                    self,
                    &staged,
                    MEMBERS[0],
                    br#"[{"id":"q661.1","text":"held"}]"#,
                );
            }
            self.published.replace(Some(staged));
            Ok(())
        }

        fn root_identity(&self, _: &Path, _: &Budget<'_>) -> io::Result<RootIdentity> {
            self.record_read();
            Ok(self.root.borrow().clone().expect("fixture root"))
        }

        fn read_document(&self, path: &Path, _: &Budget<'_>) -> io::Result<Vec<u8>> {
            self.record_read();
            if path.file_name().unwrap() == INTENT_FILE {
                return Ok(serde_json::to_vec(self.published.borrow().as_ref().unwrap()).unwrap());
            }
            if path.file_name().unwrap() != ALERT_ATTRIBUTION_FILE {
                return self
                    .live_bytes
                    .borrow()
                    .get(path)
                    .cloned()
                    .ok_or_else(|| io::ErrorKind::NotFound.into());
            }
            let mut bytes = br#"{"schema":"cys.queue-quarantine-alert-attribution.v1","pending":[],"folded":[]}"#.to_vec();
            bytes.push(b'\n');
            Ok(bytes)
        }

        fn observe(&self, path: &Path, _: &Budget<'_>) -> io::Result<Option<Witness>> {
            self.record_read();
            Ok(self.files.borrow().get(path).cloned())
        }

        fn rename_no_replace(&self, source: &Path, dest: &Path) -> io::Result<()> {
            let mut files = self.files.borrow_mut();
            if files.contains_key(dest) {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            let old = files.remove(source).ok_or(io::ErrorKind::NotFound)?;
            files.insert(dest.to_owned(), old);
            self.calls
                .borrow_mut()
                .push(("move".into(), dest.to_owned()));
            if self.expire_after_move.get() {
                self.expired.set(true);
            }
            Ok(())
        }

        fn sync_directory(&self, directory: &Path, _: &Budget<'_>) -> io::Result<()> {
            self.calls
                .borrow_mut()
                .push(("sync".into(), directory.to_owned()));
            if self.fail_next_sync.replace(false) {
                return Err(io::Error::other("directory sync"));
            }
            Ok(())
        }
    }

    impl Specimen {
        fn record_read(&self) {
            if self.expired.get() {
                self.late_reads.set(self.late_reads.get() + 1);
            }
        }
    }

    fn fixture() -> (Intent, PathBuf, Specimen) {
        let intent = Intent::decode(GOLDEN).unwrap();
        let archive = intent.root.canonical_path.join("archive");
        let fs = Specimen::default();
        fs.root.replace(Some(intent.root.clone()));
        for member in &intent.members {
            fs.files.borrow_mut().insert(
                intent.root.canonical_path.join(&member.name),
                Witness {
                    identity: member.identity.clone().unwrap(),
                    sha256: member
                        .sha256
                        .clone()
                        .filter(|digest| digest != DIGEST_UNAVAILABLE),
                },
            );
        }
        (intent, archive, fs)
    }

    #[test]
    fn q01_intent_and_parent_sync_must_precede_moves() {
        let (intent, archive, fs) = fixture();
        fs.fail_write.set(true);
        let now = Instant::now();
        assert!(prepare_intent(
            &fs,
            &intent,
            &archive,
            now + Duration::from_secs(30),
            || now
        )
        .is_err());
        assert_eq!(
            fs.calls.borrow().as_slice(),
            &[("intent".into(), archive.clone())]
        );
        assert!(fs
            .files
            .borrow()
            .contains_key(&intent.root.canonical_path.join(MEMBERS[0])));
    }

    #[test]
    fn q03_q30_resume_resyncs_both_names_after_a_visible_rename() {
        let (intent, archive, fs) = fixture();
        let now = Instant::now();
        let deadline = now + Duration::from_secs(30);
        prepare_intent(&fs, &intent, &archive, deadline, || now).unwrap();
        fs.fail_next_sync.set(true);

        assert!(recover_members(&fs, &intent, &archive, deadline, || now).is_err());
        let held = archive.join(MEMBERS[0]);
        assert!(fs.files.borrow().contains_key(&held));
        assert!(fs
            .files
            .borrow()
            .contains_key(&intent.root.canonical_path.join(MEMBERS[1])));

        let before_resume = fs.calls.borrow().len();
        recover_members(&fs, &intent, &archive, deadline, || now).unwrap();
        assert_eq!(
            &fs.calls.borrow()[before_resume..before_resume + 2],
            &[
                ("sync".into(), intent.root.canonical_path.clone()),
                ("sync".into(), archive.clone()),
            ]
        );
        assert_eq!(
            fs.calls
                .borrow()
                .iter()
                .filter(|(op, path)| op == "move" && *path == held)
                .count(),
            1
        );
    }

    #[test]
    fn q14_two_names_preserve_every_copy() {
        let (intent, archive, fs) = fixture();
        let live = intent.root.canonical_path.join(MEMBERS[0]);
        let copy = fs.files.borrow().get(&live).unwrap().clone();
        fs.files.borrow_mut().insert(archive.join(MEMBERS[0]), copy);
        let now = Instant::now();
        assert!(recover_members(
            &fs,
            &intent,
            &archive,
            now + Duration::from_secs(30),
            || now
        )
        .is_err());
        assert!(fs.calls.borrow().is_empty());
        assert_eq!(fs.files.borrow().len(), 4);
    }

    #[test]
    fn q31_late_rename_can_leave_one_visible_move_but_no_later_mutation() {
        let (intent, archive, fs) = fixture();
        let start = Instant::now();
        let deadline = start + Duration::from_secs(30);
        fs.expire_after_move.set(true);
        let error = recover_members(&fs, &intent, &archive, deadline, || {
            if fs.expired.get() {
                deadline
            } else {
                start
            }
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(
            fs.calls.borrow().as_slice(),
            &[("move".into(), archive.join(MEMBERS[0]))]
        );
        assert!(fs
            .files
            .borrow()
            .contains_key(&intent.root.canonical_path.join(MEMBERS[1])));
    }

    fn late_publication() -> (PathBuf, Specimen, BootAttempt, Instant, usize) {
        let (intent, archive, fs) = fixture();
        let start = Instant::now();
        let attempt = BootAttempt::new(start);
        let earlier = || start + Duration::from_millis(29_900);
        prepare_intent(&fs, &intent, &archive, attempt.deadline(), earlier).unwrap();
        fs.late_completion.set(true);
        let clock = || {
            if fs.expired.get() {
                start + Duration::from_millis(30_100)
            } else {
                earlier()
            }
        };
        let before_publication = fs.calls.borrow().len();
        let result = finish_startup_custody(&fs, &attempt, &intent.root, &intent, &archive, clock);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        (
            archive,
            fs,
            attempt,
            start + Duration::from_millis(30_100),
            before_publication,
        )
    }

    #[test]
    fn q39_late_publication_cannot_reopen_the_same_boot() {
        let (_, fs, attempt, later, _) = late_publication();
        assert_eq!(
            fs.published.borrow().as_ref().unwrap().state,
            State::Complete
        );
        assert_eq!(attempt.admission(later), Admission::TimedOut);
        assert!(attempt
            .admission(later)
            .refusal()
            .unwrap()
            .contains("undetermined"));
        assert!(attempt
            .admission(later)
            .refusal()
            .unwrap()
            .contains("restart re-checks"));
        attempt.record_result(true, later);
        assert_eq!(attempt.admission(later), Admission::TimedOut);
    }

    #[test]
    fn q40_next_boot_reads_custody_facts_after_late_publish() {
        let (archive, fs, old, later, _) = late_publication();
        assert_eq!(old.admission(later), Admission::TimedOut);
        let fresh = BootAttempt::new(later);
        let root = fs.root.borrow().clone().unwrap();
        let intent = fs.published.borrow().clone().unwrap();
        let reopening = finish_startup_custody(&fs, &fresh, &root, &intent, &archive, || later);
        assert_eq!(reopening.as_ref().unwrap().state, State::Complete);
        assert_eq!(fresh.admission(later), Admission::Ready);
    }

    #[test]
    fn q41_completed_word_cannot_excuse_an_altered_archive() {
        let (archive, fs, _, later, _) = late_publication();
        let old_file = archive.join(MEMBERS[0]);
        fs.files
            .borrow_mut()
            .get_mut(&old_file)
            .unwrap()
            .identity
            .inode += 1;
        let fresh = BootAttempt::new(later);
        let root = fs.root.borrow().clone().unwrap();
        let intent = fs.published.borrow().clone().unwrap();
        let reopening = finish_startup_custody(&fs, &fresh, &root, &intent, &archive, || later);
        assert_eq!(reopening.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fresh.admission(later), Admission::Refused);
    }

    #[test]
    fn q45_recreated_original_refuses_both_finalization_and_restart() {
        let (intent, archive, fs) = fixture();
        let now = Instant::now();
        let attempt = BootAttempt::new(now);
        prepare_intent(&fs, &intent, &archive, attempt.deadline(), || now).unwrap();
        fs.recreate_at_completion.set(true);
        let result = finish_startup_custody(&fs, &attempt, &intent.root, &intent, &archive, || now);
        assert!(result.unwrap_err().to_string().contains(MEMBERS[0]));
        assert_eq!(attempt.admission(now), Admission::Refused);
        assert!(fs.files.borrow().contains_key(&archive.join(MEMBERS[0])));
        assert!(fs
            .files
            .borrow()
            .contains_key(&intent.root.canonical_path.join(MEMBERS[0])));

        let next = BootAttempt::new(now);
        let published = fs.published.borrow().clone().unwrap();
        let result = finish_startup_custody(&fs, &next, &intent.root, &published, &archive, || now);
        assert!(result.unwrap_err().to_string().contains(MEMBERS[0]));
        assert_eq!(next.admission(now), Admission::Refused);
    }

    fn set_live(fs: &Specimen, intent: &Intent, name: &str, bytes: &[u8]) {
        let path = intent.root.canonical_path.join(name);
        let mut identity = intent.members[0].identity.clone().unwrap();
        identity.inode += 50;
        identity.size = bytes.len() as u64;
        fs.files.borrow_mut().insert(
            path.clone(),
            Witness {
                identity,
                sha256: Some(format!("{:x}", Sha256::digest(bytes))),
            },
        );
        fs.live_bytes.borrow_mut().insert(path, bytes.to_vec());
    }

    #[test]
    fn q48_q49_unwitnessed_boot_records_exact_empty_and_refuses_any_other_bytes() {
        for raw in [b"[]".as_slice(), b"[ ]", br#"[{"id":"q661.1"}]"#, b"{"] {
            let (archive, fs, _, later, _) = late_publication();
            fs.expired.set(false);
            fs.late_completion.set(false);
            let intent = fs.published.borrow().clone().unwrap();
            set_live(&fs, &intent, MEMBERS[0], raw);
            let fresh = BootAttempt::new(later);
            let result =
                finish_startup_custody(&fs, &fresh, &intent.root, &intent, &archive, || later);
            if raw == b"[]" {
                let confirmed = result.unwrap();
                assert!(confirmed.reason.contains(EMPTY_CUSTODY_NOTE));
                assert!(confirmed.reason.contains(MEMBERS[0]));
                assert!(confirmed.custody_witness.is_some());
                assert_eq!(fresh.admission(later), Admission::Ready);
            } else {
                assert!(result.unwrap_err().to_string().contains(MEMBERS[0]));
                assert!(fs
                    .published
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .custody_witness
                    .is_none());
                assert_eq!(fresh.admission(later), Admission::Refused);
            }
        }
    }

    #[test]
    fn q50_witnessed_boot_refuses_live_ids_from_another_generation() {
        let (intent, archive, fs) = fixture();
        let now = Instant::now();
        let boot = BootAttempt::new(now);
        prepare_intent(&fs, &intent, &archive, boot.deadline(), || now).unwrap();
        let complete =
            finish_startup_custody(&fs, &boot, &intent.root, &intent, &archive, || now).unwrap();
        set_live(
            &fs,
            &intent,
            MEMBERS[1],
            br#"[{"id":"q000.1","text":"outside"}]"#,
        );
        let next = BootAttempt::new(now);
        let rejected =
            finish_startup_custody(&fs, &next, &intent.root, &complete, &archive, || now);
        assert!(rejected.unwrap_err().to_string().contains(MEMBERS[1]));
        assert_eq!(next.admission(now), Admission::Refused);
    }

    #[test]
    fn q45_recreated_original_during_witness_publication_keeps_this_boot_closed() {
        let (intent, archive, fs) = fixture();
        let now = Instant::now();
        let boot = BootAttempt::new(now);
        prepare_intent(&fs, &intent, &archive, boot.deadline(), || now).unwrap();
        fs.recreate_at_witness.set(true);
        let result = finish_startup_custody(&fs, &boot, &intent.root, &intent, &archive, || now);
        assert!(result.unwrap_err().to_string().contains(MEMBERS[0]));
        assert_eq!(boot.admission(now), Admission::Refused);
        let published = fs.published.borrow().clone().unwrap();
        assert!(published.custody_witness.is_some());
        assert!(fs.files.borrow().contains_key(&archive.join(MEMBERS[0])));
        assert!(fs
            .files
            .borrow()
            .contains_key(&intent.root.canonical_path.join(MEMBERS[0])));
    }

    #[test]
    fn q51_late_witness_is_custody_proof_without_reopening_the_timed_out_boot() {
        let (archive, fs, _, later, _) = late_publication();
        fs.expired.set(false);
        fs.late_completion.set(false);
        fs.late_witness.set(true);
        fs.late_reads.set(0);
        let intent = fs.published.borrow().clone().unwrap();
        let boot = BootAttempt::new(later);
        let clock = || {
            if fs.expired.get() {
                later + Duration::from_millis(30_100)
            } else {
                later + Duration::from_millis(29_900)
            }
        };
        let result = finish_startup_custody(&fs, &boot, &intent.root, &intent, &archive, clock);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        let witnessed = fs.published.borrow().clone().unwrap();
        assert!(witnessed.custody_witness.is_some());
        assert_eq!(fs.late_reads.get(), 0);
        assert_eq!(fs.calls.borrow().last().unwrap().0, "publish");
        assert_eq!(boot.admission(clock()), Admission::TimedOut);
        fs.expired.set(false);
        let next_start = later + Duration::from_secs(31);
        let next = BootAttempt::new(next_start);
        finish_startup_custody(&fs, &next, &intent.root, &witnessed, &archive, || {
            next_start
        })
        .unwrap();
        assert_eq!(next.admission(next_start), Admission::Ready);
    }

    #[test]
    fn q42_no_further_calls_after_a_late_publication() {
        let (archive, fs, _, _, before) = late_publication();
        assert_eq!(fs.late_reads.get(), 0);
        let calls = fs.calls.borrow();
        assert!(calls[before..].iter().any(|(call, _)| call == "move"));
        assert_eq!(
            &calls[calls.len() - 2..],
            &[
                ("intent".into(), archive.clone()),
                ("publish".into(), archive),
            ]
        );
    }
}

#[test]
fn q08_projection_has_revision_counts_and_originals_without_body() {
    let intent = Intent::decode(GOLDEN).unwrap();
    let folder = intent.root.canonical_path.join("archive");
    let view = intent.status(&folder, Admission::Working).unwrap();
    assert_eq!(view["id"], intent.notice.id);
    assert_eq!(view["revision"], 1);
    assert_eq!(view["counts"], json!({"active":1,"expired":1}));
    assert_eq!(view["folder"], folder.to_str().unwrap());
    assert!(view["how_to_read"]
        .as_str()
        .unwrap()
        .contains("archived queue JSON"));
    assert!(!view.to_string().contains("archive control"));
}

#[test]
fn q22_only_the_exact_acknowledged_revision_hides_the_notice() {
    let mut intent = Intent::decode(GOLDEN).unwrap();
    let folder = intent.root.canonical_path.join("archive");
    let id = intent.notice.id.clone();
    assert!(intent
        .acknowledge_revision("another-quarantine", 1)
        .is_err());
    assert!(intent.acknowledge_revision(&id, 2).is_err());
    assert!(intent.acknowledge_revision(&id, 1).unwrap());
    assert!(!intent.acknowledge_revision(&id, 1).unwrap());
    assert!(intent.status(&folder, Admission::Refused).is_none());
    intent.notice.revision += 1;
    assert!(intent.acknowledge_revision(&id, 1).is_err());
    assert!(intent.status(&folder, Admission::Ready).is_some());
    assert!(intent.status(&folder, Admission::TimedOut).unwrap()["line"]
        .as_str()
        .unwrap()
        .contains("undetermined"));
}

#[cfg(unix)]
#[test]
fn q44_lockless_writer_rechecks_intent_before_rehome_and_every_queue_file() {
    let root = crate::delivery::tests::isolate_state_dir("quarantine-q44");
    let root = root.path();
    let active = br#"[{"id":"q100.1","surface_id":27,"role":"master","text":"before intent"}]"#;
    let expired = br#"[]"#;
    let holds = br#"[]"#;
    let originals = [
        (MEMBERS[0], active.as_slice()),
        (MEMBERS[1], expired.as_slice()),
        (MEMBERS[2], holds.as_slice()),
    ];
    for (name, bytes) in originals {
        std::fs::write(root.join(name), bytes).unwrap();
    }
    let daemon = crate::state::Daemon::new_without_endpoint_lock(
        root.join("test.sock"),
        "endpoint fixture error".into(),
    );
    assert!(daemon.queue_quarantine_refusal().is_none());
    assert_eq!(daemon.restored_queue.lock().unwrap().len(), 1);

    let folder = root.join(format!("{ARCHIVE_PREFIX}q44"));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join(INTENT_FILE), GOLDEN).unwrap();

    assert_eq!(daemon.rehome_restored_queue(), 0);
    assert_eq!(daemon.restored_queue.lock().unwrap().len(), 1);
    assert!(daemon
        .queue_quarantine_refusal()
        .unwrap()
        .contains("endpoint lock unavailable"));
    assert!(daemon
        .try_next_queue_entry("new".into(), None, "send")
        .is_none());
    daemon.persist_queue_state();
    daemon.persist_write_holds();
    assert!(daemon.try_persist_write_holds_durable().is_err());
    assert!(daemon.try_clear_handover_intent_durable("fixture").is_err());
    for (name, bytes) in originals {
        assert_eq!(std::fs::read(root.join(name)).unwrap(), bytes, "{name}");
    }
}

#[cfg(unix)]
#[test]
fn q46_lockless_writer_names_the_damaged_file_without_starting_custody() {
    let root = crate::delivery::tests::isolate_state_dir("quarantine-q46");
    let root = root.path();
    let damaged = b"[{broken";
    std::fs::write(root.join(MEMBERS[0]), damaged).unwrap();
    let daemon = crate::state::Daemon::new_without_endpoint_lock(
        root.join("test.sock"),
        "endpoint fixture error".into(),
    );
    let refusal = daemon.queue_quarantine_refusal().unwrap();
    assert!(
        refusal.contains(MEMBERS[0]) && refusal.contains("endpoint lock unavailable"),
        "{refusal}"
    );
    assert!(daemon.restored_queue.lock().unwrap().is_empty());
    daemon.persist_queue_state();
    daemon.persist_write_holds();
    assert_eq!(std::fs::read(root.join(MEMBERS[0])).unwrap(), damaged);
    assert!(!root.join(MEMBERS[1]).exists());
    assert!(!root.join(MEMBERS[2]).exists());
    assert!(std::fs::read_dir(root).unwrap().all(|entry| {
        let name = entry.unwrap().file_name();
        let name = name.to_string_lossy();
        !name.starts_with(ARCHIVE_PREFIX) && !name.starts_with("queue-state.json.")
    }));
}

#[cfg(unix)]
mod ownership {
    use super::*;
    use std::fs::{self, File, OpenOptions};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::io::AsRawFd;

    fn endpoint_lock(root: &Path, name: &str) -> File {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.join(name))
            .unwrap();
        // The lock is held by this open file description, just as it is in main.
        assert_eq!(
            unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        file
    }

    fn restart_after_ack_and_second_rename(
        root: &Path,
        owned: &File,
    ) -> (Arc<Runtime>, String, u64) {
        let fs = native::NativeFs::new();
        let clock = Instant::now;
        let attempt = BootAttempt::new(clock());
        let budget = Budget {
            deadline: attempt.deadline(),
            now: &clock,
        };
        std::fs::write(root.join(MEMBERS[0]), br#"[{"id":"q100.1"}]"#).unwrap();
        std::fs::write(root.join(MEMBERS[1]), br#"[{"id":"q100.2"}]"#).unwrap();
        std::fs::create_dir(root.join(MEMBERS[2])).unwrap();
        let identity = native::root_identity(root, &budget).unwrap();
        let captured = capture_queue(&fs, root, &budget).unwrap();
        let (archive, mut intent) = create_intent(&fs, identity, captured, &attempt).unwrap();

        std::fs::rename(root.join(MEMBERS[0]), archive.join(MEMBERS[0])).unwrap();
        fs.sync_directory(root, &budget).unwrap();
        fs.sync_directory(&archive, &budget).unwrap();
        intent.state = State::Partial;
        intent.notice.revision += 1;
        store_intent(&fs, &intent, &archive, &budget).unwrap();
        let id = intent.notice.id.clone();
        let old_revision = intent.notice.revision;
        assert!(intent.acknowledge_revision(&id, old_revision).unwrap());
        store_intent(&fs, &intent, &archive, &budget).unwrap();
        // The second rename remains visible across the crash, without a new ACK or directory sync.
        std::fs::rename(root.join(MEMBERS[1]), archive.join(MEMBERS[1])).unwrap();

        let Startup::Quarantined { runtime, worker } =
            prepare_startup(root, &root.join("test.sock"), Some(owned)).unwrap()
        else {
            panic!("partly archived custody must be resumed");
        };
        worker.join().unwrap();
        assert!(
            runtime.refusal().is_some(),
            "the nonregular third name still blocks custody"
        );
        (runtime, id, old_revision)
    }

    #[test]
    fn q53_partial_ack_reopens_after_restart_with_both_archived_members() {
        let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q53");
        let root = scratch.path();
        let owned = endpoint_lock(root, "test.lock");
        let (runtime, id, old_revision) = restart_after_ack_and_second_rename(root, &owned);
        let view = runtime.status().expect("the earlier ACK must be reopened");
        assert_eq!(view["id"], id);
        let revision = view["revision"].as_u64().unwrap();
        assert!(revision > old_revision);
        assert_eq!(view["archived_members"], json!([MEMBERS[0], MEMBERS[1]]));
        runtime.acknowledge(&id, revision, || true).unwrap();
        drop(runtime);

        // 0156-QHOLDSTART: this quarantine failed, so the next boot sets its folder aside whole and begins a new one. This test went on with
        // the old folder before. The reason for it stays: the earlier ACK does not silence the obstacle that is still there.
        let mut told = Vec::new();
        let Startup::Quarantined { runtime, worker } =
            startup(root, &root.join("test.sock"), Some(&owned), &mut told).unwrap()
        else {
            panic!("the same remaining obstacle must still require custody");
        };
        worker.join().unwrap();
        let reopened = runtime.status().expect("a second boot needs its own ACK");
        assert_ne!(reopened["id"], id);
        assert!(runtime.refusal().is_some(), "the nonregular third name still blocks custody");
        // and both archived members lie, byte for byte, in the folder that the owner is told of
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("메시지 2건"), "{told:?}");
        let aside = Path::new(told[0].split_once("폴더: ").unwrap().1);
        assert_eq!(fs::read(aside.join(MEMBERS[0])).unwrap(), br#"[{"id":"q100.1"}]"#);
        assert_eq!(fs::read(aside.join(MEMBERS[1])).unwrap(), br#"[{"id":"q100.2"}]"#);
    }

    #[test]
    fn q54_partial_ack_for_previous_boot_names_the_current_revision() {
        let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q54");
        let root = scratch.path();
        let owned = endpoint_lock(root, "test.lock");
        let (runtime, id, old_revision) = restart_after_ack_and_second_rename(root, &owned);
        let current = runtime.status().unwrap()["revision"].as_u64().unwrap();
        let error = runtime.acknowledge(&id, old_revision, || true).unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("current revision is {current}")),
            "{error}"
        );
        assert_eq!(runtime.status().unwrap()["revision"], current);
        runtime.acknowledge(&id, current, || true).unwrap();
        assert!(runtime.status().is_none());
    }

    #[test]
    fn q55_partial_ack_refresh_and_identical_ack_do_not_change_revision() {
        let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q55");
        let root = scratch.path();
        let owned = endpoint_lock(root, "test.lock");
        let (runtime, id, _) = restart_after_ack_and_second_rename(root, &owned);
        let view = runtime.status().unwrap();
        assert_eq!(runtime.status(), Some(view.clone()));
        let revision = view["revision"].as_u64().unwrap();
        let path = Path::new(view["folder"].as_str().unwrap()).join(INTENT_FILE);
        runtime.acknowledge(&id, revision, || true).unwrap();
        let first = std::fs::read(&path).unwrap();
        runtime.acknowledge(&id, revision, || true).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), first);
        assert!(runtime.status().is_none());
    }

    #[test]
    fn q32_ordinary_restore_leaves_other_endpoint_locks_alone() {
        let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q32");
        let root = scratch.path();
        let first = endpoint_lock(root, "first.lock");
        let second = endpoint_lock(root, "second.lock");
        fs::write(
            root.join(MEMBERS[0]),
            br#"[{"id":"q100.1","text":"clean"}]"#,
        )
        .unwrap();

        let Startup::Ordinary(restored) =
            prepare_startup(root, &root.join("second.sock"), Some(&second)).unwrap()
        else {
            panic!("a healthy queue did not use the ordinary restore");
        };
        assert_eq!(restored.active.rows[0]["text"], "clean");
        assert_eq!(fs::read_dir(root).unwrap().count(), 3);
        drop(first);
    }

    #[test]
    fn q36_native_move_does_not_reopen_or_release_the_endpoint_lock() {
        let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q36");
        let root = scratch.path();
        let owned = endpoint_lock(root, "test.lock");
        let active = br#"[{"id":"q100.1","text":"must stay archived"}]"#;
        fs::write(root.join(MEMBERS[0]), active).unwrap();
        fs::write(root.join(MEMBERS[2]), b"[{broken").unwrap();
        let Startup::Quarantined { runtime, worker } =
            prepare_startup(root, &root.join("test.sock"), Some(&owned)).unwrap()
        else {
            panic!("a damaged hold did not start custody");
        };

        worker.join().unwrap();
        assert!(runtime.refusal().is_none());
        let notice = runtime.status().unwrap();
        assert_eq!(notice["state"], "complete");
        let archive = Path::new(notice["folder"].as_str().unwrap());
        let intent_file = archive.join(INTENT_FILE);
        let complete = Intent::decode(&fs::read(&intent_file).unwrap()).unwrap();
        assert!(complete.custody_witness.is_some());
        // Q52: the same finished archive with the witness removed is still
        // unresolved for a fresh lock-less process.
        let mut unwitnessed = complete.clone();
        unwitnessed.custody_witness = None;
        fs::write(&intent_file, serde_json::to_vec(&unwitnessed).unwrap()).unwrap();
        let lockless = crate::state::Daemon::new_without_endpoint_lock(
            root.join("other.sock"),
            "fixture".into(),
        );
        assert!(lockless.queue_quarantine_refusal().is_some());
        drop(lockless);
        fs::write(&intent_file, serde_json::to_vec(&complete).unwrap()).unwrap();
        let lockless = crate::state::Daemon::new_without_endpoint_lock(
            root.join("other.sock"),
            "fixture".into(),
        );
        let first_id = runtime.queue_id(1);
        let second = lockless
            .try_next_queue_entry("fresh".into(), None, "send")
            .unwrap();
        assert_ne!(first_id, second.id);
        assert_eq!(second.id.len(), 55);
        assert!(generation_contains(&complete.boot_generation, &second.id));
        assert_eq!(fs::read(archive.join(MEMBERS[0])).unwrap(), active);
        assert!(!root.join(MEMBERS[0]).exists());
        assert!(!root.join(MEMBERS[2]).exists());

        let waiting = File::open(root.join("test.lock")).unwrap();
        let borrowed = unsafe { libc::flock(waiting.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        assert_eq!(borrowed, -1);
        assert_eq!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn q33_q34_probe_distinguishes_stale_and_unassociated_names_from_a_held_lock() {
        let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q33");
        let root = scratch.path();
        let own = endpoint_lock(root, "test.lock");
        File::create(root.join("stale.lock")).unwrap();
        let private = root.join("unassociated.lock");
        File::create(&private).unwrap();
        fs::set_permissions(private, fs::Permissions::from_mode(0o000)).unwrap();
        std::os::unix::fs::symlink(root.join("missing"), root.join(".dangling.lock")).unwrap();
        let clock = Instant::now;
        let budget = Budget {
            deadline: clock() + Duration::from_secs(5),
            now: &clock,
        };
        let identity = native::root_identity(root, &budget).unwrap();
        let _root_guard = native::lock_root(&identity, &budget).unwrap();
        let endpoint = root.join("test.sock");
        native::probe_legacy_writers(&identity, &endpoint, &own, &budget).unwrap();

        let competing = endpoint_lock(root, ".competing.lock");
        let error = native::probe_legacy_writers(&identity, &endpoint, &own, &budget).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert!(error.to_string().contains(".competing.lock"), "{error}");
        drop(competing);
        native::probe_legacy_writers(&identity, &endpoint, &own, &budget).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn q44_lockless_snapshot_cannot_rehome_after_an_unseen_completed_attempt() {
    let scratch = crate::delivery::tests::isolate_state_dir("quarantine-q44-completed");
    let root = scratch.path();
    let bytes = br#"[{"id":"q100.1","surface_id":27,"role":"master","text":"before intent"}]"#;
    std::fs::write(root.join(MEMBERS[0]), bytes).unwrap();
    let daemon = crate::state::Daemon::new_without_endpoint_lock(
        root.join("test.sock"),
        "endpoint fixture error".into(),
    );
    assert!(daemon.queue_quarantine_refusal().is_none());

    let intent = Intent::decode(GOLDEN_WITNESS).unwrap();
    let folder = root.join(format!("{ARCHIVE_PREFIX}q44-completed"));
    std::fs::create_dir(&folder).unwrap();
    std::fs::rename(root.join(MEMBERS[0]), folder.join(MEMBERS[0])).unwrap();
    std::fs::write(
        folder.join(INTENT_FILE),
        serde_json::to_vec(&intent).unwrap(),
    )
    .unwrap();

    assert_eq!(daemon.rehome_restored_queue(), 0);
    assert_eq!(daemon.restored_queue.lock().unwrap().len(), 1);
    daemon.persist_queue_state();
    assert!(!root.join(MEMBERS[0]).exists());
    assert_eq!(std::fs::read(folder.join(MEMBERS[0])).unwrap(), bytes);
}
