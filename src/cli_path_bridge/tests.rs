use crate::cli_path_bridge::{plan, Entry, Refusal, Request, Tier, VerifiedExecutable};
use std::ffi::OsStr;
use std::fs::{self, File, Permissions};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Rig {
    root: PathBuf,
    first: PathBuf,
    second: PathBuf,
    current: PathBuf,
    previous: PathBuf,
}

impl Rig {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .expect("canonical scratch root")
            .join(format!(
                "cys-cli-path-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir(&root).expect("create private fixture");
        fs::set_permissions(&root, Permissions::from_mode(0o700)).unwrap();
        let first = root.join("first");
        let second = root.join("second");
        for directory in [&first, &second] {
            fs::create_dir(directory).unwrap();
            fs::set_permissions(directory, Permissions::from_mode(0o755)).unwrap();
        }
        let current = root.join("current-cys");
        fs::write(&current, b"synthetic installer executable").unwrap();
        fs::set_permissions(&current, Permissions::from_mode(0o755)).unwrap();
        let previous = root.join("previous-cys");
        Self { root, first, second, current, previous }
    }

    fn run(&self, dirs: &[&Path], exclusive: bool, protection: bool) -> Result<crate::cli_path_bridge::Plan, Refusal> {
        let search = std::env::join_paths(dirs).unwrap();
        self.run_path(&search, exclusive, protection)
    }

    fn run_path(&self, search: &OsStr, exclusive: bool, protection: bool) -> Result<crate::cli_path_bridge::Plan, Refusal> {
        let executable = VerifiedExecutable::from_open_file(
            &self.current, &File::open(&self.current).unwrap(),
        ).expect("bind verified fixture");
        plan(Request {
            search,
            executable: &executable,
            prior_installer_targets: std::slice::from_ref(&self.previous),
            protected_authorized: protection,
        }, |_| exclusive)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn user_directory_wins_in_observed_order_and_changes_nothing() {
    let rig = Rig::new();
    let profile = rig.root.join(".zshrc");
    fs::write(&profile, b"readonly PATH\n").unwrap();
    let found = rig.run(&[&rig.second, &rig.first], true, true).unwrap();
    assert_eq!(found.directory_path(), rig.second);
    assert_eq!(found.tier(), Tier::User);
    assert_eq!(found.entry(), &Entry::Vacant);
    assert_eq!(fs::read(&profile).unwrap(), b"readonly PATH\n");
    assert_eq!(fs::read_dir(&rig.second).unwrap().count(), 0);
}

#[test]
fn absent_insecure_and_symlink_directories_never_qualify() {
    let rig = Rig::new();
    fs::set_permissions(&rig.first, Permissions::from_mode(0o775)).unwrap();
    let alias = rig.root.join("alias");
    symlink(&rig.second, &alias).unwrap();
    let absent = rig.root.join("absent");
    let unsafe_ancestor = rig.first.join("leaf");
    fs::create_dir(&unsafe_ancestor).unwrap();
    assert!(matches!(
        rig.run(&[&absent, &unsafe_ancestor, &alias], true, false),
        Err(Refusal::NoEligibleDirectory)
    ));
    assert!(!absent.exists());
    assert!(matches!(
        rig.run(&[&rig.second], false, true),
        Err(Refusal::NoEligibleDirectory)
    ));
}

#[test]
fn a_relative_or_empty_search_entry_cannot_prove_selection() {
    let rig = Rig::new();
    for invalid in [Path::new(""), Path::new("."), Path::new("relative")] {
        assert!(matches!(
            rig.run(&[invalid, &rig.first], true, true),
            Err(Refusal::UnqualifiedSearchPath)
        ));
    }
}

#[test]
fn current_link_is_adopted_without_touching_it() {
    let rig = Rig::new();
    let entry = rig.first.join("cys");
    symlink(&rig.current, &entry).unwrap();
    let before = fs::symlink_metadata(&entry).unwrap().ino();
    let found = rig.run(&[&rig.first], true, false).unwrap();
    assert_eq!(found.entry(), &Entry::AdoptExisting);
    assert_eq!(fs::symlink_metadata(&entry).unwrap().ino(), before);
    assert_eq!(fs::read_link(&entry).unwrap(), rig.current);
}

#[test]
fn only_a_recorded_prior_target_can_be_planned_for_replacement() {
    let rig = Rig::new();
    let entry = rig.first.join("cys");
    symlink(&rig.previous, &entry).unwrap();
    for old_target_exists in [false, true] {
        if old_target_exists {
            fs::write(&rig.previous, b"prior executable").unwrap();
        }
        let found = rig.run(&[&rig.first], true, false).unwrap();
        assert_eq!(found.entry(), &Entry::ReplacePrior(rig.previous.clone()));
        assert_eq!(fs::read_link(&entry).unwrap(), rig.previous);
    }
    fs::remove_file(&entry).unwrap();
    let lookalike = rig.root.join("Other.app/Contents/MacOS/cys");
    symlink(&lookalike, &entry).unwrap();
    assert!(matches!(rig.run(&[&rig.first], true, false), Err(Refusal::ConflictingEntry)));
    assert_eq!(fs::read_link(&entry).unwrap(), lookalike);
}

#[test]
fn an_earlier_regular_file_is_neither_adopted_nor_shadowed() {
    let rig = Rig::new();
    let entry = rig.first.join("cys");
    fs::write(&entry, b"user executable").unwrap();
    assert!(matches!(rig.run(&[&rig.first, &rig.second], true, false), Err(Refusal::ConflictingEntry)));
    assert_eq!(fs::read(&entry).unwrap(), b"user executable");
    assert_eq!(fs::read_dir(&rig.second).unwrap().count(), 0);
}

#[test]
fn a_replaced_or_writable_executable_cannot_be_enrolled() {
    let rig = Rig::new();
    let recorded = File::open(&rig.current).unwrap();
    let verified = VerifiedExecutable::from_open_file(&rig.current, &recorded).unwrap();
    fs::rename(&rig.current, rig.root.join("moved-current")).unwrap();
    fs::write(&rig.current, b"changed executable").unwrap();
    fs::set_permissions(&rig.current, Permissions::from_mode(0o755)).unwrap();
    let search = rig.first.as_os_str();
    assert!(matches!(plan(Request {
        search,
        executable: &verified,
        prior_installer_targets: &[],
        protected_authorized: false,
    }, |_| true), Err(Refusal::UnverifiedExecutable)));

    fs::set_permissions(&rig.current, Permissions::from_mode(0o775)).unwrap();
    assert!(VerifiedExecutable::from_open_file(&rig.current, &File::open(&rig.current).unwrap()).is_err());
}
