//! Row 33: the build id is the commit that was built, and a build without a change does nothing.
//! A tiny program is built by this repository's own build.rs in a scratch repository. cys itself is not built, so this file
//! can be run alone: `rustc --edition 2021 --test tests/build_id_watch.rs`, started in the root of the repository.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// what build.rs reads beside the pack
const READS: [&str; 11] = [
    "build.rs", ".gitattributes", "Cargo.lock", "revoked-licenses.json", "src-tauri/tauri.conf.json", "src-tauri/icons/icon.ico",
    "src/edit_kinds.rs", "src/repair/boot_critical_derive.rs", "src/pack.rs", "src/agy_statusline.rs", "src/bin/cys.rs",
];
const MANIFEST: &str = "[package]\nname = \"tiny\"\nversion = \"0.0.0\"\nedition = \"2021\"\nbuild = \"build.rs\"\nautobins = false\n\n[[bin]]\nname = \"tiny\"\npath = \"tiny.rs\"\n\n\
    [build-dependencies]\nserde_json = \"1\"\n\n[target.'cfg(windows)'.build-dependencies]\nwinresource = \"0.1\"\n\n[workspace]\n";

struct Scratch {
    top: PathBuf,
    repo: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

fn said(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=none", "-c", "gc.auto=0"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git starts");
    assert!(o.status.success(), "git {args:?}: {}", said(&o));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(from, to).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
}

impl Scratch {
    fn new(case: &str) -> Scratch {
        let here = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::env::current_dir().unwrap(), PathBuf::from);
        let top = std::env::temp_dir().join(format!("cys-build-id-{case}-{}", std::process::id()));
        let repo = top.join("repo");
        let pack = git(&here, &["ls-files", "cysjavis-pack", "src/bin/cysd", "src/repair"]);
        for f in pack.lines().chain(READS) {
            copy(&here.join(f), &repo.join(f));
        }
        std::fs::write(repo.join("Cargo.toml"), MANIFEST).unwrap();
        std::fs::write(repo.join("tiny.rs"), "fn main() {\n    println!(\"{}\", env!(\"CYS_BUILD_ID\"));\n}\n").unwrap();
        std::fs::write(repo.join("note"), "0").unwrap();
        git(&top, &["init", "-q", "-b", "main", "repo"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "first"]);
        Scratch { top, repo }
    }

    /// One build. Says whether the program was compiled, and the id it carries.
    fn build(&self, dir: &Path) -> (bool, String) {
        let o = self.cargo(dir);
        assert!(o.status.success(), "{}", said(&o));
        let exe = self.target(dir).join("debug").join(format!("tiny{}", std::env::consts::EXE_SUFFIX));
        let id = Command::new(exe).output().expect("tiny starts");
        (said(&o).contains("Compiling tiny"), String::from_utf8_lossy(&id.stdout).trim().to_string())
    }

    fn target(&self, dir: &Path) -> PathBuf {
        self.top.join(format!("target-{}", dir.file_name().unwrap().to_string_lossy()))
    }

    fn cargo(&self, dir: &Path) -> Output {
        let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        c.args(["build", "--offline", "-j1"]).current_dir(dir).env("CARGO_TARGET_DIR", self.target(dir));
        // an outer cargo hands its own words down; they are not for this small build
        for k in ["CYS_BUILD_ID", "OUT_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "CARGO_BUILD_TARGET"] {
            c.env_remove(k);
        }
        c.output().expect("cargo starts")
    }

    fn commit(&self, dir: &Path, word: &str) {
        std::fs::write(dir.join("note"), word).unwrap();
        git(dir, &["commit", "-q", "-a", "-m", word]);
    }

    /// The id is the commit that stands here, and the build after it has nothing to do.
    fn right_then_quiet(&self, dir: &Path, when: &str) {
        let (_, id) = self.build(dir);
        assert_eq!(id, git(dir, &["rev-parse", "--short=12", "HEAD"]), "{when}: the program carries the id of another commit");
        let (again, _) = self.build(dir);
        assert!(!again, "{when}: a build without a change compiled again");
    }
}

#[test]
fn a_a_new_commit_on_the_same_branch_is_in_the_id() {
    let s = Scratch::new("a");
    s.right_then_quiet(&s.repo, "first build");
    s.commit(&s.repo, "second");
    s.right_then_quiet(&s.repo, "after a second commit");
}

#[test]
fn b_a_linked_worktree_builds_once_and_sees_its_own_commits() {
    let s = Scratch::new("b");
    let linked = s.top.join("linked");
    git(&s.repo, &["worktree", "add", "-q", "-b", "side", linked.to_str().unwrap()]);
    s.right_then_quiet(&linked, "first build in the linked worktree");
    s.commit(&s.repo, "elsewhere");
    let (again, _) = s.build(&linked);
    assert!(!again, "a commit on another branch, in another worktree, compiled this one again");
    s.commit(&linked, "here");
    s.right_then_quiet(&linked, "after a commit in the linked worktree");
}

/// A packed branch has no file of its own. The next commit makes one, and touches neither HEAD nor packed-refs.
#[test]
fn c_packed_refs_hide_no_commit() {
    let s = Scratch::new("c");
    git(&s.repo, &["pack-refs", "--all"]);
    assert!(!s.repo.join(".git/refs/heads/main").exists(), "the branch is not packed: this case tests nothing");
    s.right_then_quiet(&s.repo, "packed");
    s.commit(&s.repo, "second");
    s.right_then_quiet(&s.repo, "a commit on a packed branch");
    git(&s.repo, &["pack-refs", "--all"]);
    s.right_then_quiet(&s.repo, "packed again");
}

#[test]
fn d_a_detached_head_is_followed() {
    let s = Scratch::new("d");
    git(&s.repo, &["checkout", "-q", "--detach"]);
    s.right_then_quiet(&s.repo, "detached");
    s.commit(&s.repo, "second");
    s.right_then_quiet(&s.repo, "a commit on a detached head");
}

/// Without git there is no list of the pack: the build stops and says so, as before.
#[test]
fn e_outside_a_git_tree_the_build_stops_as_before() {
    let s = Scratch::new("e");
    std::fs::rename(s.repo.join(".git"), s.top.join("git-away")).unwrap();
    let o = s.cargo(&s.repo);
    assert!(!o.status.success() && said(&o).contains("git 인덱스 부재"), "{}", said(&o));
}
