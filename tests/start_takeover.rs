//! 0156-QHOLDSTART. Two real daemons, one after the other, on one private state folder: the second one meets the start lock of the first
//! and a live queue file that is damaged.
#![cfg(unix)]
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const QUEUE: &str = "queue-state.json";
const BAD: &[u8] = b"[{unfinished";
const LIMIT: Duration = Duration::from_secs(180);

struct Rig {
    root: PathBuf,
    daemons: Vec<Child>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for daemon in &mut self.daemons {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}
impl Rig {
    fn new(tag: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("cys-{tag}-{}", std::process::id()));
        for dir in ["s", "home", "pack", "config", "captures", "local", "tmp"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        Rig { root, daemons: vec![] }
    }
    fn state(&self, name: &str) -> PathBuf {
        self.root.join("s").join(name)
    }
    fn start(&mut self) -> usize {
        let n = self.daemons.len();
        let log = File::create(self.root.join(format!("{n}.log"))).unwrap();
        let mut c = Command::new(env!("CARGO_BIN_EXE_cysd"));
        c.env_clear().current_dir(&self.root).stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log);
        for (key, dir) in [
            ("HOME", "home"),
            ("CYS_PACK_DIR", "pack"),
            ("CYS_STATE_DIR", "s"),
            ("CYS_SOCKET", "s/a.sock"),
            ("CYS_CONFIG_DIR", "config"),
            ("CYS_PACK_CAPTURES_DIR", "captures"),
            ("CYS_LOCAL_DIR", "local"),
            ("TMPDIR", "tmp"),
        ] {
            c.env(key, self.root.join(dir));
        }
        for key in ["CYS_NO_AUTOSTART", "CYS_NO_OFFICE_BRIDGE", "CYS_NO_AUTORESTORE", "CYS_NO_PERSONAL_HOOK_MERGE"] {
            c.env(key, "1");
        }
        c.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin").env("CYS_DISPLAY_ACTIVITY", "0").env("CYS_WORK_FOLDER_ENSURE", "0");
        self.daemons.push(c.spawn().unwrap());
        n
    }
    /// None = no daemon answers within two seconds.
    fn ask(&self, method: &str, params: Value) -> Option<Value> {
        let mut socket = UnixStream::connect(self.state("a.sock")).ok()?;
        socket.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        writeln!(socket, "{}", json!({"id": 1, "method": method, "params": params})).ok()?;
        let mut line = String::new();
        BufReader::new(socket).read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }
    fn answers(&mut self, n: usize) {
        let end = Instant::now() + LIMIT;
        while self.ask("system.ping", json!({})).is_none() {
            let log = fs::read_to_string(self.root.join(format!("{n}.log"))).unwrap_or_default();
            if let Some(code) = self.daemons[n].try_wait().unwrap() {
                panic!("daemon {n} ended, {code}: {log}");
            }
            assert!(Instant::now() < end, "daemon {n} gives no answer: {log}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn signal(&self, n: usize, signal: i32) {
        assert_eq!(unsafe { libc::kill(self.daemons[n].id() as i32, signal) }, 0);
    }
    fn heartbeat(&self, age: Duration) {
        File::options().write(true).open(self.state("heartbeat")).unwrap().set_modified(SystemTime::now() - age).unwrap();
    }
    /// The first daemon has the start lock and gives no answer, its last heartbeat is this old, and the live queue file is damaged.
    fn stands_still(&mut self, age: Duration) -> usize {
        let first = self.start();
        self.answers(first);
        self.signal(first, libc::SIGSTOP);
        let mut status = 0;
        let pid = self.daemons[first].id() as i32;
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, libc::WUNTRACED) }, pid);
        assert!(libc::WIFSTOPPED(status), "premise: the first daemon stands still");
        fs::write(self.state(QUEUE), BAD).unwrap();
        self.heartbeat(age);
        first
    }
}

/// Before the cure every later start ended here, until somebody ended the hung process by hand.
#[test]
fn qholdstart_a_hung_daemon_is_taken_over_beside_a_damaged_queue_too() {
    let mut rig = Rig::new("hung");
    let first = rig.stands_still(Duration::from_secs(120));
    let second = rig.start();
    rig.answers(second);
    assert!(rig.daemons[first].try_wait().unwrap().is_some(), "the hung daemon still runs");
    // the queue goes again: an unknown entry is unknown, and no longer "the queue is held"
    let end = Instant::now() + LIMIT;
    loop {
        let said = rig.ask("queue.drop", json!({"entry_id": "q1.1"})).unwrap_or_default();
        if said["error"]["code"] == "not_found" {
            break;
        }
        assert!(Instant::now() < end, "the queue is still held: {said}");
        std::thread::sleep(Duration::from_millis(100));
    }
    // and the damaged file lies whole in the quarantine
    let folders = fs::read_dir(rig.root.join("s")).unwrap().map(|e| e.unwrap().path());
    let kept = folders.filter(|p| p.is_dir() && fs::read(p.join(QUEUE)).is_ok_and(|bytes| bytes == BAD)).count();
    assert_eq!(kept, 1, "the damaged file is gone");
}

/// Control: a daemon that is at work, with its quarantine for example, may give no answer for a while, but its heartbeat goes on.
#[test]
fn qholdstart_a_daemon_whose_heartbeat_goes_on_is_not_ended() {
    let mut rig = Rig::new("busy");
    let first = rig.stands_still(Duration::ZERO);
    let second = rig.start();
    let end = Instant::now() + LIMIT;
    let code = loop {
        rig.heartbeat(Duration::ZERO);
        if let Some(code) = rig.daemons[second].try_wait().unwrap() {
            break code;
        }
        assert!(Instant::now() < end, "the second daemon neither ended nor said why");
        std::thread::sleep(Duration::from_millis(500));
    };
    assert_eq!(code.code(), Some(1), "the second daemon has to give way");
    assert!(rig.daemons[first].try_wait().unwrap().is_none(), "the daemon at work was ended");
    assert_eq!(fs::read(rig.state(QUEUE)).unwrap(), BAD, "the queue file of the daemon at work was moved");
    rig.signal(first, libc::SIGCONT);
    rig.answers(first);
}
