use crate::cli_path_bridge::{
    candidate_tier, plan, Entry, Refusal, Request, Tier, VerifiedExecutable,
};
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
        let scratch = std::env::var_os("CYS_ROW5_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = scratch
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
        Self {
            root,
            first,
            second,
            current,
            previous,
        }
    }

    fn run(
        &self,
        dirs: &[&Path],
        exclusive: bool,
        protection: bool,
    ) -> Result<crate::cli_path_bridge::Plan, Refusal> {
        let search = std::env::join_paths(dirs).unwrap();
        self.run_path(&search, exclusive, protection)
    }

    fn run_path(
        &self,
        search: &OsStr,
        exclusive: bool,
        protection: bool,
    ) -> Result<crate::cli_path_bridge::Plan, Refusal> {
        let executable =
            VerifiedExecutable::from_open_file(&self.current, &File::open(&self.current).unwrap())
                .expect("bind verified fixture");
        plan(
            Request {
                search,
                executable: &executable,
                prior_installer_targets: std::slice::from_ref(&self.previous),
                protected_authorized: protection,
            },
            |_| exclusive,
        )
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
    assert!(matches!(
        rig.run(&[&rig.first], true, false),
        Err(Refusal::ConflictingEntry)
    ));
    assert_eq!(fs::read_link(&entry).unwrap(), lookalike);
}

#[test]
fn an_earlier_regular_file_is_neither_adopted_nor_shadowed() {
    let rig = Rig::new();
    let entry = rig.first.join("cys");
    fs::write(&entry, b"user executable").unwrap();
    assert!(matches!(
        rig.run(&[&rig.first, &rig.second], true, false),
        Err(Refusal::ConflictingEntry)
    ));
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
    assert!(matches!(
        plan(
            Request {
                search,
                executable: &verified,
                prior_installer_targets: &[],
                protected_authorized: false,
            },
            |_| true
        ),
        Err(Refusal::UnverifiedExecutable)
    ));

    fs::set_permissions(&rig.current, Permissions::from_mode(0o775)).unwrap();
    assert!(
        VerifiedExecutable::from_open_file(&rig.current, &File::open(&rig.current).unwrap())
            .is_err()
    );
}

#[test]
fn protected_tier_requires_a_root_owned_fixed_location_and_authority() {
    assert_eq!(candidate_tier(501, 501, false, false), Some(Tier::User));
    assert_eq!(candidate_tier(501, 502, false, true), None);
    assert_eq!(candidate_tier(501, 0, false, true), None);
    assert_eq!(candidate_tier(501, 501, true, true), Some(Tier::User));
    assert_eq!(candidate_tier(501, 0, true, false), None);
    assert_eq!(candidate_tier(501, 0, true, true), Some(Tier::Protected));
}

#[cfg(target_os = "macos")]
#[test]
fn an_extended_acl_disqualifies_a_mode_safe_user_directory() {
    let rig = Rig::new();
    let result = std::process::Command::new("/bin/chmod")
        .args(["+a", "everyone allow add_file"])
        .arg(&rig.first)
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(fs::metadata(&rig.first).unwrap().mode() & 0o022, 0);
    let found = rig.run(&[&rig.first, &rig.second], true, false).unwrap();
    assert_eq!(found.directory_path(), rig.second);
}

#[test]
fn a_prior_command_that_cannot_be_replaced_prevents_a_shadowed_plan() {
    let rig = Rig::new();
    symlink(&rig.previous, rig.first.join("cys")).unwrap();
    let second_inode = fs::metadata(&rig.second).unwrap().ino();
    let executable =
        VerifiedExecutable::from_open_file(&rig.current, &File::open(&rig.current).unwrap())
            .unwrap();
    let search = std::env::join_paths([&rig.first, &rig.second]).unwrap();
    let result = plan(
        Request {
            search: &search,
            executable: &executable,
            prior_installer_targets: std::slice::from_ref(&rig.previous),
            protected_authorized: false,
        },
        |dir| dir.metadata().unwrap().ino() == second_inode,
    );
    assert!(matches!(result, Err(Refusal::NoEligibleDirectory)));
}

#[cfg(target_os = "macos")]
#[test]
fn deny_only_ancestor_acl_preserves_the_user_tier() {
    let rig = Rig::new();
    let child = rig.first.join("command-bin");
    fs::create_dir(&child).unwrap();
    let install = |acl: &str| {
        let output = std::process::Command::new("/bin/chmod")
            .args(["+a", acl])
            .arg(&rig.first)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    install("everyone deny delete");
    let restricted = rig.run(&[&child], true, false);
    install("everyone allow add_file");
    let grants = rig.run(&[&child], true, false);
    assert!(std::process::Command::new("/bin/chmod")
        .arg("-N")
        .arg(&rig.first)
        .status()
        .unwrap()
        .success());

    assert_eq!(restricted.unwrap().directory_path(), child);
    assert!(matches!(grants, Err(Refusal::NoEligibleDirectory)));
}

#[test]
fn the_first_exact_current_hit_is_adopted_without_a_second_link() {
    let rig = Rig::new();
    let occupied = rig.first.join("cys");
    symlink(&rig.current, &occupied).unwrap();
    let first_before = fs::symlink_metadata(&occupied).unwrap().ino();
    let second_inode = fs::metadata(&rig.second).unwrap().ino();
    let executable =
        VerifiedExecutable::from_open_file(&rig.current, &File::open(&rig.current).unwrap())
            .unwrap();
    let search = std::env::join_paths([&rig.first, &rig.second]).unwrap();
    let selected = plan(
        Request {
            search: &search,
            executable: &executable,
            prior_installer_targets: &[],
            protected_authorized: false,
        },
        // The first filesystem cannot perform an exclusive rename. The
        // installed command already resolves there, so adoption needs none.
        |directory| directory.metadata().unwrap().ino() == second_inode,
    )
    .unwrap();
    assert_eq!(selected.directory_path(), rig.first);
    assert_eq!(selected.entry(), &Entry::AdoptExisting);
    assert_eq!(fs::symlink_metadata(&occupied).unwrap().ino(), first_before);
    assert_eq!(fs::read_link(&occupied).unwrap(), rig.current);
    assert!(!rig.second.join("cys").exists());
}
