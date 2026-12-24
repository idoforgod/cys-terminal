//! Legacy compatibility control. Native cuts live in owner_orders::tests.
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};
const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/cysjavis-pack/bin/javis_open_orders.py"
);
const TEXT: &str = "Create a local apple inventory report.";
type Snapshot = BTreeMap<PathBuf, Vec<u8>>;
fn snapshot(path: &Path) -> Snapshot {
    fn walk(base: &Path, p: &Path, out: &mut Snapshot) {
        for entry in fs::read_dir(p).unwrap() {
            let entry = entry.unwrap();
            let sub = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(base, &sub, out)
            } else {
                assert!(entry.file_type().unwrap().is_file());
                out.insert(
                    sub.strip_prefix(base).unwrap().to_owned(),
                    fs::read(sub).unwrap(),
                );
            }
        }
    }
    let mut result = Snapshot::new();
    walk(path, path, &mut result);
    result
}

struct Lane {
    home: PathBuf,
    pack: PathBuf,
    sd: PathBuf,
}
impl Drop for Lane {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.home).unwrap()
    }
}
impl Lane {
    fn empty() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let home = env::temp_dir().join(format!(
            "s1-orders-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        let pack = home.join("pack");
        fs::create_dir(&pack).unwrap();
        fs::write(home.join("status"), br#"{"surfaces":[]}"#).unwrap();
        fs::write(home.join("ledger"), b"").unwrap();
        let sd = pack.join("round/_open_orders");
        Self { home, pack, sd }
    }
    fn command(&self, exe: &str) -> Command {
        let mut c = Command::new(exe);
        c.current_dir(&self.home).env_clear();
        for k in ["PATH", "SYSTEMROOT", "WINDIR"] {
            if let Some(v) = env::var_os(k) {
                c.env(k, v);
            }
        }
        for k in [
            "HOME",
            "USERPROFILE",
            "TMPDIR",
            "TEMP",
            "TMP",
            "CYS_STATE_DIR",
            "CYS_ACCOUNT_DIR",
        ] {
            c.env(k, &self.home);
        }
        c.env("CYS_NO_AUTOSTART", "1")
            .env("CYS_PACK_DIR", &self.pack)
            .env("CYS_SOCKET", self.home.join("absent.sock"))
            .env("CYS_ROLE", "master")
            .env("CYS_SURFACE_ID", "12");
        c
    }
    fn cli(&self, pack: &Path) -> Command {
        let mut c = self.command(if cfg!(windows) { "python" } else { "python3" });
        c.args(["-I", "-B", "-u"]);
        c.args([SCRIPT, "--pack"]).arg(pack);
        c
    }
    fn capture(&self, id: &str, text: &str) {
        let mut child = self
            .cli(&self.pack)
            .arg("capture")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let input = json!({"prompt":text,"prompt_id":id,"session_id":"fixture"});
        writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        assert!(child.wait().unwrap().success());
        let spool = fs::read_to_string(self.sd.join("spool.jsonl")).unwrap();
        assert_eq!(
            parse(spool.lines().last().unwrap().as_bytes())["prompt_id"],
            id
        );
    }
    fn staged() -> Self {
        let lane = Self::empty();
        lane.capture("first", TEXT);
        lane
    }
    fn writer(&self, pack: &Path) -> Command {
        let mut c = self.cli(pack);
        c.args(["ingest", "--status-file"])
            .arg(self.home.join("status"))
            .arg("--ledger")
            .arg(self.home.join("ledger"));
        c
    }
    fn write_at(&self, pack: &Path) -> Value {
        let out = self.writer(pack).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        parse(&out.stdout)
    }
    fn write(&self) -> Value {
        self.write_at(&self.pack)
    }
    fn read(&self, args: &[&str]) -> Output {
        let out = self.cli(&self.pack).args(args).output().unwrap();
        assert!(matches!(out.status.code(), Some(0 | 1)), "{out:?}");
        out
    }
    fn files(&self) -> Vec<PathBuf> {
        fs::read_dir(self.sd.join("orders"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect()
    }
    fn healthy(&self) -> bool {
        let out = self.read(&["verify"]);
        out.status.success()
            && String::from_utf8(out.stdout).unwrap().trim() == "1 events, chain intact"
    }
    fn committed() -> Self {
        let lane = Self::staged();
        let result = lane.write();
        assert_eq!(result["state"], "ok", "{result}");
        assert_eq!(result["orders"], 1);
        assert!(lane.healthy());
        assert!(lane.complete());
        lane
    }
    fn complete(&self) -> bool {
        let files = self.files();
        if files.len() != 1 {
            return false;
        }
        let payload = parse(&fs::read(&files[0]).unwrap());
        if payload["text"] != TEXT
            || payload["oid"] != files[0].file_stem().unwrap().to_str().unwrap()
        {
            return false;
        }
        for name in ["events.jsonl", "log.jsonl"] {
            let Ok(rows) = fs::read_to_string(self.sd.join(name)) else {
                return false;
            };
            if rows.lines().count() != 1 {
                return false;
            }
            let row = parse(rows.trim().as_bytes());
            if row["oid"] != payload["oid"] || row["rid"] != payload["rid"] {
                return false;
            }
        }
        let Ok(seen) = fs::read(self.sd.join("seen.json")) else {
            return false;
        };
        let Ok(cursor) = fs::read(self.sd.join("cursor.json")) else {
            return false;
        };
        parse(&seen)["rids"]
            .get(payload["rid"].as_str().unwrap())
            .is_some()
            && parse(&cursor)["spool_off"]
                == fs::metadata(self.sd.join("spool.jsonl")).unwrap().len()
            && self.healthy()
    }
}
fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}
#[test]
fn dormant_and_legacy_entry() {
    let lane = Lane::empty();
    let before = snapshot(&lane.pack);
    let help = lane
        .command(env!("CARGO_BIN_EXE_cys"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success(), "{help:?}");
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(!text.contains("owner-orders") && !text.contains("owner_orders"));
    let empty = lane.read(&["verify"]);
    assert!(empty.status.success(), "{empty:?}");
    assert_eq!(String::from_utf8(empty.stdout).unwrap().trim(), "no events");
    assert_eq!(snapshot(&lane.pack), before);
    let positive = Lane::committed();
    let before = snapshot(&positive.sd);
    assert!(positive.healthy());
    assert_eq!(snapshot(&positive.sd), before);
}
