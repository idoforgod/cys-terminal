//! 0156-SAVECHECK, FINDS 2.11: `javis_task.py` never writes a task record without its write lock. Before, it waited 5 s and then went on
//! without the lock: of two writers one lost its write, and both had said 0. The real tool runs here, in a private folder.
#![cfg(unix)]
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};
use std::{fs, thread};

struct Rig(PathBuf);

impl Drop for Rig {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("private folder of the task lock test: {e}");
        }
    }
}

impl Rig {
    fn new(name: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("tl-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("_round/tasks")).unwrap();
        Rig(root)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join("_round/tasks").join(name)
    }

    /// The tool's exit code and everything it said. No `cys` on its path: it can reach no live seat.
    fn run(&self, args: &[&str]) -> (i32, String) {
        let python = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|d| d.join("python3")).find(|p| p.is_file()).expect("python3");
        let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/bin/javis_task.py");
        let out = Command::new(python)
            .arg("-B")
            .arg(tool)
            .args(args)
            .current_dir(&self.0)
            .env_clear()
            .envs([("PATH", "/usr/bin:/bin"), ("CYS_NO_AUTOSTART", "1"), ("JAVIS_VERIFY_GATE", "warn"), ("LC_ALL", "en_US.UTF-8")])
            .envs([("HOME", &self.0), ("JAVIS_ROOT", &self.0), ("CYS_PACK_DIR", &self.0.join("pack"))])
            .output()
            .unwrap();
        (out.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    }

    fn ok(&self, args: &[&str]) {
        let (rc, said) = self.run(args);
        assert_eq!(rc, 0, "{args:?}: {said}");
    }

    fn record(&self, id: &str) -> Option<String> {
        fs::read_to_string(self.at(&format!("{id}.json"))).ok()
    }

    /// Another writer is at work on this record.
    fn hold(&self, id: &str) -> PathBuf {
        let lock = self.at(&format!("{id}.wlock"));
        fs::create_dir(&lock).unwrap();
        lock
    }
}

const SPEC: &str = r#"{"mode":"command","cmd":"python3 -c 0","pass_rule":{"kind":"exit_map","pass_exits":[0]}}"#;

#[test]
fn a_writer_without_the_lock_changes_nothing_and_says_so() {
    let r = Rig::new("busy");
    for id in ["status", "spec", "out", "back"] {
        r.ok(&["create", "first", "--id", id]);
    }
    r.ok(&["checkout", "back", "--owner", "w1"]);
    let verbs: [(&str, &[&str]); 5] = [
        ("new", &["create", "first", "--id", "new"]),
        ("status", &["set-status", "status", "in_review"]),
        ("spec", &["set-verify-spec", "spec", "--json", SPEC]),
        ("out", &["checkout", "out", "--owner", "w1"]),
        ("back", &["release", "back", "--owner", "w1"]),
    ];
    thread::scope(|s| {
        for (id, args) in verbs {
            let r = &r;
            s.spawn(move || {
                let (before, lock) = (r.record(id), r.hold(id));
                let owned = r.at(&format!("{id}.lock/owner.json")).is_file();
                let (rc, said) = r.run(args);
                assert_eq!((rc, r.record(id) == before), (7, true), "{id}: refused with its own code, the record as it was: {said}");
                assert_eq!(r.at(&format!("{id}.lock/owner.json")).is_file(), owned, "{id}: nor has the task changed hands: {said}");
                assert!(said.contains("busy(7)") && said.contains(id), "{id}: it says so and names the task: {said}");
                fs::remove_dir(lock).unwrap();
                r.ok(args); // nothing is shut for ever: the same command again goes through
                assert_ne!(r.record(id), before, "{id}");
            });
        }
    });
}

#[test]
fn of_two_writers_none_loses_its_write_after_a_zero() {
    let r = Rig::new("two");
    r.ok(&["create", "first", "--id", "both"]);
    let (mine, lock) = (r.record("both").unwrap(), r.hold("both")); // the other writer has read the record
    let (rc, said) = r.run(&["set-status", "both", "in_review"]);
    fs::write(r.at("both.json"), mine.replace("\"first\"", "\"second\"")).unwrap(); // and now writes it
    fs::remove_dir(lock).unwrap();
    let now = r.record("both").unwrap();
    assert!(now.contains("\"second\""), "{now}");
    assert!(rc != 0 || now.contains("in_review"), "the tool said 0 and its write is gone: {said}{now}");
}

#[test]
fn control_a_short_wait_and_a_dead_writers_lock_still_go_through() {
    let r = Rig::new("free");
    for id in ["wait", "dead"] {
        r.ok(&["create", "first", "--id", id]);
    }
    let (short, dead) = (r.hold("wait"), r.hold("dead"));
    fs::File::open(&dead).unwrap().set_modified(SystemTime::now() - Duration::from_secs(60)).unwrap();
    thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_secs(1));
            fs::remove_dir(&short).unwrap();
        });
        for id in ["wait", "dead"] {
            let r = &r;
            s.spawn(move || {
                r.ok(&["set-status", id, "in_review"]);
                assert!(r.record(id).unwrap().contains("in_review"), "{id}");
                assert!(!r.at(&format!("{id}.wlock")).exists(), "{id}: the lock is given back");
            });
        }
    });
}
