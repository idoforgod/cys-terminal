#![cfg(any(target_os = "macos", target_os = "linux"))]

use serde_json::Value;
use std::fs::{self, Permissions};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch {
    home: PathBuf,
    executable: PathBuf,
    bin: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        let root = std::env::var_os("CYS_ROW5_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .canonicalize()
            .unwrap();
        let home = root.join(format!("cys-path-wiring-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&home).unwrap();
        fs::set_permissions(&home, Permissions::from_mode(0o700)).unwrap();
        let bundle = home.join("bundle");
        let bin = home.join("bin");
        fs::create_dir(&bundle).unwrap();
        fs::create_dir(&bin).unwrap();
        let executable = bundle.join("cys");
        fs::copy(env!("CARGO_BIN_EXE_cys"), &executable).unwrap();
        fs::set_permissions(&executable, Permissions::from_mode(0o755)).unwrap();
        fs::write(home.join(".zshrc"), b"readonly PATH\nreturn 0\n").unwrap();
        fs::write(home.join(".zshrc.zwc"), b"a pre-existing compiled profile").unwrap();
        Self { home, executable, bin }
    }

    fn run(&self, arguments: &[&str], path: &Path) -> Output {
        Command::new(&self.executable)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", path)
            .env("CYS_SOCKET", self.home.join("no-daemon.sock"))
            .arg("path-repair")
            .args(arguments)
            .output()
            .unwrap()
    }

    fn json(&self, arguments: &[&str], path: &Path) -> Value {
        let result = self.run(arguments, path);
        assert!(result.status.success(), "{arguments:?}: {}", String::from_utf8_lossy(&result.stderr));
        serde_json::from_slice(&result.stdout).unwrap()
    }

    fn link(&self) -> PathBuf { self.bin.join("cys") }

    fn assert_profiles(&self) {
        assert_eq!(fs::read(self.home.join(".zshrc")).unwrap(), b"readonly PATH\nreturn 0\n");
        assert_eq!(fs::read(self.home.join(".zshrc.zwc")).unwrap(), b"a pre-existing compiled profile");
        assert!(!self.home.join("no-daemon.sock").exists());
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { fs::remove_dir_all(&self.home).unwrap(); }
}

#[test]
fn install_publishes_once_and_acknowledges_the_same_notice_across_processes() {
    let fixture = Scratch::new();
    let installed = fixture.json(&["install", "--json"], &fixture.bin);
    assert_eq!(installed["origin"], "installed_new");
    let text = installed["message"].as_str().unwrap();
    assert!(text.contains(fixture.link().to_str().unwrap()));
    assert!(text.contains("cys path-repair undo"));
    assert!(!text.contains("standard system PATH"));
    assert_eq!(fs::read_link(fixture.link()).unwrap(), fixture.executable);
    let inode = fs::symlink_metadata(fixture.link()).unwrap().ino();
    assert_eq!(fixture.json(&["notice"], &fixture.bin), installed);
    assert_eq!(fixture.json(&["install", "--json"], &fixture.bin), installed);
    assert_eq!(fs::symlink_metadata(fixture.link()).unwrap().ino(), inode);
    let id = installed["id"].as_str().unwrap();
    assert!(fixture.run(&["ack", id], &fixture.bin).status.success());
    assert_eq!(fixture.json(&["notice"], &fixture.bin), Value::Null);
    assert_eq!(fixture.json(&["install", "--json"], &fixture.bin), Value::Null);
    assert!(fixture.run(&["undo"], &fixture.bin).status.success());
    assert!(fs::symlink_metadata(fixture.link()).is_err());
    assert_eq!(fixture.json(&["install", "--json"], &fixture.bin), Value::Null);
    assert!(fs::symlink_metadata(fixture.link()).is_err());
    fixture.assert_profiles();
}

#[test]
fn adopting_a_current_link_and_undoing_preserve_its_inode() {
    let fixture = Scratch::new();
    symlink(&fixture.executable, fixture.link()).unwrap();
    let inode = fs::symlink_metadata(fixture.link()).unwrap().ino();
    let notice = fixture.json(&["install", "--json"], &fixture.bin);
    assert_eq!(notice["origin"], "adopted_existing");
    assert!(!notice["message"].as_str().unwrap().contains("added"));
    assert!(fixture.run(&["undo"], &fixture.bin).status.success());
    assert_eq!(fs::symlink_metadata(fixture.link()).unwrap().ino(), inode);
    fixture.assert_profiles();
}

#[test]
fn refusing_a_foreign_entry_leaves_a_reference_notice_without_a_success_claim() {
    let fixture = Scratch::new();
    fs::write(fixture.link(), b"a user's command").unwrap();
    let notice = fixture.json(&["install", "--json"], &fixture.bin);
    assert_eq!(notice["origin"], "unavailable");
    let text = notice["message"].as_str().unwrap();
    assert!(text.contains("for reference only"));
    assert!(!text.contains("cys path-repair undo"));
    assert_eq!(fs::read(fixture.link()).unwrap(), b"a user's command");
    fixture.assert_profiles();
}

#[test]
fn undo_keeps_a_replacement_left_by_the_user() {
    let fixture = Scratch::new();
    assert_eq!(fixture.json(&["install", "--json"], &fixture.bin)["origin"], "installed_new");
    fs::remove_file(fixture.link()).unwrap();
    fs::write(fixture.link(), b"a later user replacement").unwrap();
    assert!(!fixture.run(&["undo"], &fixture.bin).status.success());
    assert_eq!(fs::read(fixture.link()).unwrap(), b"a later user replacement");
    fixture.assert_profiles();
}

/// 0156-PATHSTEP: on a Mac the installer's step for the command could never work and ended every first installation with a failure sentence.
/// The first release goes without it; the command `cys path-repair` stays.
#[test]
fn the_mac_installer_neither_offers_nor_mentions_the_command() {
    let script = include_str!("../scripts/installer-app/installer.applescript");
    for word in ["path-repair", "splitPathNotice", "터미널 명령", "시스템 경로"] {
        assert!(!script.contains(word), "the installer still says {word}");
    }
}
