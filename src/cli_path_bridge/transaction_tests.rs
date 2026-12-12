use crate::cli_path_bridge::transaction::{
    apply, apply_with_boundary, recover, undo, undo_with_boundary, Boundary, Outcome,
};
use crate::cli_path_bridge::{plan, Plan, Request, VerifiedExecutable};
use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    bin: PathBuf,
    state: PathBuf,
    current: PathBuf,
    prior: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let scratch = std::env::var_os("CYS_ROW5_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = scratch.canonicalize().unwrap().join(format!(
            "cys-path-transaction-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, Permissions::from_mode(0o700)).unwrap();
        let bin = root.join("bin");
        let state = root.join("state");
        for directory in [&bin, &state] {
            fs::create_dir(directory).unwrap();
            fs::set_permissions(directory, Permissions::from_mode(0o700)).unwrap();
        }
        let current = root.join("current-cys");
        fs::write(&current, b"installer-owned file in scratch").unwrap();
        fs::set_permissions(&current, Permissions::from_mode(0o755)).unwrap();
        let prior = root.join("retired-cys");
        fs::write(
            root.join(".zshrc"),
            b"readonly PATH
return 0
",
        )
        .unwrap();
        fs::write(root.join(".zshrc.zwc"), b"fixture stale compiled profile").unwrap();
        Self {
            root,
            bin,
            state,
            current,
            prior,
        }
    }

    fn plan(&self) -> Plan {
        let file = File::open(&self.current).unwrap();
        let executable = VerifiedExecutable::from_open_file(&self.current, &file).unwrap();
        plan(
            Request {
                search: self.bin.as_os_str(),
                executable: &executable,
                prior_installer_targets: std::slice::from_ref(&self.prior),
                protected_authorized: false,
            },
            |_| true,
        )
        .unwrap()
    }

    fn link(&self) -> PathBuf {
        self.bin.join("cys")
    }

    fn profiles(&self) -> Vec<Vec<u8>> {
        [".zshrc", ".zshrc.zwc"]
            .into_iter()
            .map(|name| fs::read(self.root.join(name)).unwrap())
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn symlink_identity(path: &Path) -> (u64, u64, PathBuf) {
    let metadata = fs::symlink_metadata(path).unwrap();
    (metadata.dev(), metadata.ino(), fs::read_link(path).unwrap())
}

#[test]
fn a_vacant_repair_and_undo_leave_startup_files_and_search_path_unchanged() {
    let rig = Fixture::new();
    let profiles = rig.profiles();
    let search = std::env::var_os("PATH");
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    assert_eq!(fs::read_link(rig.link()).unwrap(), rig.current);
    assert_eq!(undo(&rig.state, &receipt).unwrap(), Outcome::Restored);
    assert!(fs::symlink_metadata(rig.link()).is_err());
    assert_eq!(rig.profiles(), profiles);
    assert_eq!(std::env::var_os("PATH"), search);
}

#[test]
fn adopting_the_current_link_never_unlinks_or_replaces_the_existing_inode() {
    let rig = Fixture::new();
    symlink(&rig.current, rig.link()).unwrap();
    let original = symlink_identity(&rig.link());
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    assert_eq!(receipt.origin(), "adopted_existing");
    assert_eq!(symlink_identity(&rig.link()), original);
    assert_eq!(
        undo(&rig.state, &receipt).unwrap(),
        Outcome::AdoptedUnchanged
    );
    assert_eq!(symlink_identity(&rig.link()), original);
    assert_eq!(fs::read_dir(&rig.state).unwrap().count(), 0);
}

#[test]
fn removing_the_live_link_keeps_its_inode_pinned_during_the_receipt_lifetime() {
    let rig = Fixture::new();
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    let installed = symlink_identity(&rig.link());
    fs::remove_file(rig.link()).unwrap();
    let held = rig
        .state
        .join("generation-generation-1")
        .join("installed-anchor");
    assert_eq!(symlink_identity(&held), installed);
    symlink(&rig.current, rig.link()).unwrap();
    let later = symlink_identity(&rig.link());
    assert_ne!(later.1, installed.1);
    assert!(undo(&rig.state, &receipt).is_err());
    assert_eq!(symlink_identity(&rig.link()), later);
}

#[test]
fn replacing_and_undoing_a_dangling_prior_link_restores_the_same_entry() {
    let rig = Fixture::new();
    symlink(&rig.prior, rig.link()).unwrap();
    let original = symlink_identity(&rig.link());
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    assert_eq!(fs::read_link(rig.link()).unwrap(), rig.current);
    assert_eq!(undo(&rig.state, &receipt).unwrap(), Outcome::Restored);
    assert_eq!(symlink_identity(&rig.link()), original);
    assert!(
        !rig.link().exists(),
        "the restored prior target is intentionally absent"
    );
}

#[test]
fn exclusive_publication_preserves_a_file_or_link_that_arrives_after_planning() {
    for use_symlink in [false, true] {
        let rig = Fixture::new();
        let plan = rig.plan();
        let outside = rig.root.join("foreign");
        let result = apply_with_boundary(&plan, &rig.state, "generation-1", |point| {
            if point == Boundary::BeforePublish {
                if use_symlink {
                    symlink(&outside, rig.link())?;
                } else {
                    fs::write(rig.link(), b"unrelated original bytes")?;
                }
            }
            Ok(())
        });
        assert!(result.is_err(), "an occupied publication must refuse");
        if use_symlink {
            assert_eq!(fs::read_link(rig.link()).unwrap(), outside);
        } else {
            assert_eq!(fs::read(rig.link()).unwrap(), b"unrelated original bytes");
        }
    }
}

#[test]
fn undo_retains_both_the_prior_link_and_an_unrelated_restoration_occupant() {
    let rig = Fixture::new();
    symlink(&rig.prior, rig.link()).unwrap();
    let previous = symlink_identity(&rig.link());
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    let outcome = undo_with_boundary(&rig.state, &receipt, |point| {
        if point == Boundary::BeforeRestore {
            fs::write(rig.link(), b"unrelated restoration occupant")?;
        }
        Ok(())
    })
    .unwrap();
    let Outcome::RecoveryHeld { path } = outcome else {
        panic!("undo must identify the preserved prior entry");
    };
    assert!(path.starts_with(&rig.state));
    assert_eq!(
        fs::read(rig.link()).unwrap(),
        b"unrelated restoration occupant"
    );
    assert_eq!(symlink_identity(&path), previous);
}

#[test]
fn a_stale_receipt_cannot_remove_the_next_installation() {
    let rig = Fixture::new();
    let first = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    assert_eq!(undo(&rig.state, &first).unwrap(), Outcome::Restored);
    let second = apply(&rig.plan(), &rig.state, "generation-2").unwrap();
    let installed = symlink_identity(&rig.link());
    assert!(undo(&rig.state, &first).is_err());
    assert_eq!(symlink_identity(&rig.link()), installed);
    assert_eq!(undo(&rig.state, &second).unwrap(), Outcome::Restored);
}

#[test]
fn interrupted_publication_can_recover_to_the_verified_current_or_prior_entry() {
    for interruption in [
        Boundary::AfterIntent,
        Boundary::AfterCapture,
        Boundary::AfterPublish,
    ] {
        let rig = Fixture::new();
        symlink(&rig.prior, rig.link()).unwrap();
        let previous = symlink_identity(&rig.link());
        let result = apply_with_boundary(&rig.plan(), &rig.state, "generation-1", |point| {
            if point == interruption {
                return Err(io::Error::other("fixture interruption"));
            }
            Ok(())
        });
        assert!(result.is_err());
        let state = recover(&rig.state, "generation-1").unwrap();
        match state {
            Outcome::Restored => assert_eq!(symlink_identity(&rig.link()), previous),
            Outcome::Installed { receipt } => {
                assert_eq!(fs::read_link(rig.link()).unwrap(), rig.current);
                assert_eq!(undo(&rig.state, &receipt).unwrap(), Outcome::Restored);
                assert_eq!(symlink_identity(&rig.link()), previous);
            }
            _ => panic!("unexpected final state for an isolated recoverable interruption"),
        }
    }
}

#[test]
fn replacing_a_prior_link_checks_the_capture_before_it_can_publish() {
    let rig = Fixture::new();
    symlink(&rig.prior, rig.link()).unwrap();
    let result = apply_with_boundary(&rig.plan(), &rig.state, "generation-1", |point| {
        if point == Boundary::BeforeCapture {
            fs::remove_file(rig.link())?;
            fs::write(rig.link(), b"replacement after planning")?;
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read(rig.link()).unwrap(), b"replacement after planning");
}

#[test]
fn undo_never_discards_a_foreign_link_captured_after_its_old_check() {
    let rig = Fixture::new();
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    let foreign = rig.root.join("foreign-cys");
    let result = undo_with_boundary(&rig.state, &receipt, |point| {
        if point == Boundary::BeforeUndoCapture {
            fs::remove_file(rig.link())?;
            symlink(&foreign, rig.link())?;
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_link(rig.link()).unwrap(), foreign);
}

#[test]
fn interrupted_undo_can_reopen_and_restore_the_original_entry() {
    let rig = Fixture::new();
    symlink(&rig.prior, rig.link()).unwrap();
    let previous = symlink_identity(&rig.link());
    let receipt = apply(&rig.plan(), &rig.state, "generation-1").unwrap();
    let interrupted = undo_with_boundary(&rig.state, &receipt, |point| {
        if point == Boundary::AfterUndoCapture {
            return Err(io::Error::other("fixture interruption after undo capture"));
        }
        Ok(())
    });
    assert!(interrupted.is_err());
    assert_eq!(
        recover(&rig.state, "generation-1").unwrap(),
        Outcome::Restored
    );
    assert_eq!(symlink_identity(&rig.link()), previous);
}

#[test]
fn a_replaced_executable_after_publication_restores_the_proven_prior_link() {
    let rig = Fixture::new();
    symlink(&rig.prior, rig.link()).unwrap();
    let original = symlink_identity(&rig.link());
    let result = apply_with_boundary(&rig.plan(), &rig.state, "generation-1", |point| {
        if point == Boundary::AfterPublish {
            fs::rename(&rig.current, rig.root.join("original-cys"))?;
            fs::write(&rig.current, b"unverified replacement")?;
            fs::set_permissions(&rig.current, Permissions::from_mode(0o755))?;
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(symlink_identity(&rig.link()), original);
    assert_eq!(fs::read(&rig.current).unwrap(), b"unverified replacement");
}
