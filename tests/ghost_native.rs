//! macOS field replay. Run explicitly: the Codex this Mac uses, the app's xterm.js in bun, a fresh private cysd. No browser, no
//! window, no login; everything that runs here runs in the cage of `daemon.sb`.
#![cfg(target_os = "macos")]
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::{
    fs::{DirBuilderExt, PermissionsExt},
    net::UnixStream,
};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Private {
    root: PathBuf,
    daemon: Option<Child>,
    out: PathBuf,
}
impl Drop for Private {
    fn drop(&mut self) {
        if let Some(mut child) = self.daemon.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
impl Private {
    fn sandbox(&self, exe: &Path) -> Command {
        let mut c = Command::new("/usr/bin/sandbox-exec");
        c.arg("-f")
            .arg(self.root.join("daemon.sb"))
            .arg(exe)
            .current_dir(self.root.join("work"))
            .env_clear();
        let r = &self.root;
        for (key, value) in [
            ("HOME", "home"),
            ("CFFIXED_USER_HOME", "home"),
            ("TMPDIR", "tmp"),
            ("CYS_STATE_DIR", "state"),
            ("CYS_SOCKET", "state/cys.sock"),
            ("CYS_PACK_DIR", "pack"),
            ("CYS_CONFIG_DIR", "config"),
            ("CYS_LOCAL_DIR", "local"),
            ("CLAUDE_CONFIG_DIR", "claude"),
            ("CODEX_HOME", "home/.codex"),
        ] {
            c.env(key, r.join(value));
        }
        c.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("USER", "scratch")
            .env("LOGNAME", "scratch")
            .env("TERM", "xterm-256color")
            .env("SHELL", "/bin/sh")
            .env("LANG", "en_US.UTF-8")
            .env("GHOST_FIXTURE_KEY", "offline")
            .env("CYS_NO_AUTOSTART", "1")
            .env("CYS_NO_OFFICE_BRIDGE", "1")
            .env("CYS_NO_AUTORESTORE", "1")
            .env("CYS_WORK_FOLDER_ENSURE", "0")
            .env("CYS_NO_PERSONAL_HOOK_MERGE", "1");
        c
    }
    fn call(&self, method: &str, params: Value) -> Value {
        let mut sock = UnixStream::connect(self.root.join("state/cys.sock")).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        writeln!(sock, "{}", json!({"id":1,"method":method,"params":params})).unwrap();
        let mut line = String::new();
        BufReader::new(sock).read_line(&mut line).unwrap();
        serde_json::from_str(&line).expect("daemon RPC reply")
    }
    fn ok(&self, method: &str, params: Value) -> Value {
        let v = self.call(method, params);
        assert_eq!(v["ok"], true, "{method}: {}", v["error"]["code"]);
        v["result"].clone()
    }
    fn state(&self, sid: u64) -> Value {
        self.ok(
            "surface.read_text",
            json!({"surface_id":sid,"composer":true}),
        )["composer"]
            .clone()
    }
    fn append(&self, name: &str, value: Value) {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.out.join(name))
            .unwrap();
        writeln!(f, "{value}").unwrap();
    }
}
fn until(what: &str, seconds: u64, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready() {
        assert!(Instant::now() < deadline, "unmeasured: {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}
fn executable(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}
fn records(file: &Path, kind: u8) -> Vec<u8> {
    // Darwin script -r stamp: length, seconds, microseconds, direction. Ignore
    // an unfinished tail; a completed record follows the PTY read of these bytes.
    let all = fs::read(file).unwrap_or_default();
    let mut pos = 0;
    let mut bytes = vec![];
    while all.len() - pos >= 24 {
        let len = u64::from_le_bytes(all[pos..pos + 8].try_into().unwrap()) as usize;
        if len > all.len() - pos - 24 {
            break;
        }
        if all[pos + 20] == kind {
            bytes.extend_from_slice(&all[pos + 24..pos + 24 + len]);
        }
        pos += 24 + len;
    }
    bytes
}
const TERMINAL: &str = r#"// The app's terminal without a window: what xterm.js answers to a client's real output, on focus and on a new size.
// Every byte is written by xterm's own code. A window would give it three things, and here they are plain objects:
// the colours, the element that remembers the focus, and the text field.
const [, , lib, raw] = process.argv;
const { Terminal } = require(lib);
const t = new Terminal({ rows: 40, cols: 100, allowProposedApi: true });
const core = t._core, marks = new Set(), rgba = (v) => ({ css: "", rgba: v });
core._themeService = { colors: { foreground: rgba(0xffffffff), background: rgba(0x000000ff), cursor: rgba(0xffffffff), ansi: [] } };
core.element = { classList: { add: (c) => marks.add(c), remove: (c) => marks.delete(c), contains: (c) => marks.has(c) } };
core.textarea = { value: "" };
const events = [];
let stage = "rendered vendor output";
t.onData((data) => events.push({ stage, bytes: Array.from(new TextEncoder().encode(data)) }));
t.onResize((size) => events.push({ stage, rows: size.rows, cols: size.cols }));
t.write(new Uint8Array(require("fs").readFileSync(raw)), () => {
  stage = "focus-in"; core._handleTextAreaFocus({});
  stage = "focus-out"; core._handleTextAreaBlur();
  stage = "focus-in"; core._handleTextAreaFocus({});
  stage = "resize"; t.resize(107, 43);
  console.log(JSON.stringify(events));
  process.exit(0);
});
"#;
fn terminal_events(rig: &Private, tag: &str, output: &[u8]) -> Vec<Value> {
    // What the app's terminal answers to these bytes. The driver never invents reply bytes from an escape table.
    let raw = rig.root.join(format!("{tag}.out"));
    fs::write(&raw, output).unwrap();
    let answers = rig.root.join(format!("{tag}.answers"));
    let mut xterm = rig
        .sandbox(&rig.root.join("bin/bun"))
        .arg(rig.root.join("terminal.js"))
        .arg(rig.root.join("xterm.js"))
        .arg(&raw)
        .stdin(Stdio::null())
        .stdout(File::create(&answers).unwrap())
        .stderr(File::create(rig.out.join(format!("{tag}-xterm.log"))).unwrap())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = xterm.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > end {
            let _ = xterm.kill();
            let _ = xterm.wait();
            panic!("unmeasured: xterm.js did not end");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "xterm.js failed: {status}");
    serde_json::from_str(&fs::read_to_string(&answers).unwrap()).expect("real xterm callback rows")
}
fn field(rig: &Private, tag: &str, cmd: &str) -> Option<Value> {
    let record = rig.root.join(format!("{tag}.raw"));
    let entry = rig.root.join(format!("{tag}.sh"));
    let go = rig.root.join(format!("{tag}.go"));
    executable(&entry,&format!("#!/bin/sh\nwhile [ ! -f '{}' ]; do /bin/sleep .05; done\nexec /usr/bin/script -qFr '{}' {cmd}\n",go.display(),record.display()));
    let seat = rig.ok(
        "surface.create",
        json!({"cwd":rig.root.join("work"),"cmd":entry,"title":tag,"rows":40,"cols":100}),
    );
    let sid = seat["surface_id"].as_u64().expect("created private seat");
    let case = (|| {
        if tag == "codex" {
            rig.ok(
                "surface.set_meta",
                json!({"surface_id":sid,"agent":"codex","agent_bin":"codex"}),
            );
        }
        let initial = rig.state(sid);
        rig.append(
            "field.jsonl",
            json!({"case":tag,"surface":sid,"phase":"before launch","state":initial}),
        );
        assert_eq!(initial["human_bytes"], 0);
        fs::write(&go, b"go").unwrap();
        until(
            "real child enabled focus reporting and queried terminal",
            35,
            || {
                let buf = records(&record, b'o');
                buf.windows(8).any(|x| x == b"\x1b[?1004h")
                    && buf.windows(3).any(|x| x == b"\x1b[c")
            },
        );
        // a client asks all its questions in one burst; the daemon knows an answer as asked for only 15 s
        std::thread::sleep(Duration::from_millis(500));
        let output = records(&record, b'o');
        let events = terminal_events(rig, tag, &output);
        assert!(
            events.iter().any(|x| x["stage"] == "focus-in")
                && events.iter().any(|x| x["stage"] == "focus-out")
        );
        assert!(events
            .iter()
            .any(|x| x["stage"] == "rendered vendor output" && x["bytes"].is_array()));
        assert!(events.iter().any(|x| x["stage"] == "resize"));
        let token = fs::read_to_string(rig.root.join("state/operator.token")).unwrap();
        let mut first = None;
        let mut geometry = json!({"observed_resize_seq":0,"rows":40,"cols":100});
        let pre_replay = rig.state(sid);
        rig.append(
            "field.jsonl",
            json!({"case":tag,"phase":"startup output before the terminal answers","state":pre_replay,
            "pty_input_hex":hex(&records(&record,b'i')),"output_bytes":output.len()}),
        );
        assert_eq!(
            pre_replay["human_bytes"], 0,
            "unattributed transition before adapter replay"
        );
        let control = if tag == "shell" {
            "shell-oracle"
        } else {
            "owner-draft-positive"
        };
        let mut events = events;
        events.push(json!({"stage":"deliberate positive","bytes":control.as_bytes()}));
        for event in events {
            let before = rig.state(sid);
            let mut native = Value::Null;
            let reply;
            if let Some(arr) = event["bytes"].as_array() {
                let bytes: Vec<u8> = arr.iter().map(|n| n.as_u64().unwrap() as u8).collect();
                let prev = records(&record, b'i').len();
                reply = rig.ok(
                    "surface.send_text",
                    json!({"surface_id":sid,"human":true,"machine_origin":false,"quiet":true,
                    "operator_token":token.trim(),"text":std::str::from_utf8(&bytes).unwrap()}),
                );
                if !bytes.is_empty() {
                    until(
                        "outer PTY write witnessed by script input record",
                        5,
                        || {
                            records(&record, b'i')
                                .get(prev..)
                                .is_some_and(|v| v.windows(bytes.len()).any(|part| part == bytes))
                        },
                    );
                }
                native = json!({"accepted_hex":hex(&bytes),"accepted_len":bytes.len(),"witness":"reader across outer native PTY", "rpc":reply});
            } else {
                reply = rig.ok(
                    "surface.resize",
                    json!({"surface_id":sid,"rows":event["rows"],"cols":event["cols"]}),
                );
                geometry =
                    json!({"observed_resize_seq":1,"rows":reply["rows"],"cols":reply["cols"]});
            }
            let after = rig.state(sid);
            let row = json!({"case":tag,"surface":sid,"phase":event["stage"],"before":before,"after":after,
                "geometry":geometry,"native":native,"rpc":reply});
            if first.is_none()
                && before["human_bytes"] == 0
                && after["human_bytes"].as_u64().unwrap() > 0
            {
                first = Some(row.clone());
            }
            rig.append("field.jsonl", row);
            if event["stage"] == "deliberate positive" && tag == "shell" {
                until("independent plain-shell input oracle", 4, || {
                    fs::read(rig.root.join("shell-input"))
                        .unwrap_or_default()
                        .ends_with(control.as_bytes())
                });
            }
        }
        if tag == "codex" {
            let wrap = |text: &str| {
                rig.ok(
                    "surface.send_text",
                    json!({"surface_id":sid,"text":text,"queued":true}),
                )
            };
            let entry = wrap("fixture-one");
            let id = entry["queue_entry_id"].clone();
            let deliver = rig.call("queue.deliver", json!({"surface_id":sid}));
            let drop = rig.call("queue.drop", json!({"surface_id":sid,"entry_id":id}));
            let _ = wrap("fixture-two");
            let clear = rig.call("queue.clear", json!({"surface_id":sid}));
            rig.append("field.jsonl",json!({"case":tag,"phase":"actual queue RPCs with deliberate draft","deliver":deliver,"drop":drop,"clear":clear,"after":rig.state(sid)}));
        }
        rig.append("field.jsonl", json!({"case":tag,"first_zero_to_n":first}));
        first
    })();
    rig.ok("surface.close", json!({"surface_id":sid}));

    case
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}

#[test]
#[ignore = "explicit macOS field diagnostic with the local Codex, xterm.js, bun and a private evidence directory"]
fn ghost_g1_capture_first_transition_on_fresh_launch() {
    let out =
        PathBuf::from(std::env::var_os("GHOST_NATIVE_OUT").expect("private evidence destination"));
    fs::create_dir_all(&out).unwrap();
    assert!(
        !out.join("field.jsonl").exists(),
        "one diagnostic per output directory"
    );
    let root =
        PathBuf::from(std::env::var_os("GHOST_SCRATCH_PARENT").expect("local scratch parent"))
            .join(format!(
                "ghost-field-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
            ));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let mut rig = Private {
        root: root.clone(),
        daemon: None,
        out,
    };
    for d in [
        "home/.codex",
        "state",
        "pack",
        "work",
        "tmp",
        "claude",
        "local",
        "config",
        "bin",
    ] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    fs::write(root.join("state/any-app"), "").unwrap(); // this test shows the app's token itself (cys::app_only)
    let home = PathBuf::from(std::env::var_os("GHOST_RESOURCE_HOME").expect("resource home"));
    fs::copy(env!("CARGO_BIN_EXE_cysd"), root.join("bin/cysd")).unwrap();
    // the Codex this Mac uses, so what users get today
    let package = fs::canonicalize(home.join(".codex/packages/standalone/current"))
        .expect("a Codex on this Mac");
    let release = package.file_name().unwrap().to_string_lossy().into_owned();
    let release = release.split('-').next().unwrap();
    assert!(Command::new("/bin/cp")
        .args(["-cR"])
        .arg(&package)
        .arg(root.join("codex"))
        .status()
        .unwrap()
        .success());
    fs::copy(
        home.join(".bun/install/cache/@xterm/xterm@5.5.0@@@1/lib/xterm.js"),
        root.join("xterm.js"),
    )
    .unwrap();
    fs::write(root.join("terminal.js"), TERMINAL).unwrap();
    fs::copy(home.join(".bun/bin/bun"), root.join("bin/bun")).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/agents.json"),
        root.join("pack/agents.json"),
    )
    .unwrap();
    fs::write(
        root.join("pack/acl.json"),
        r#"{"default":"allow","rules":[]}"#,
    )
    .unwrap();
    fs::write(root.join("home/.codex/config.toml"),format!("model=\"gpt-5\"\nmodel_provider=\"scratch\"\napproval_policy=\"never\"\nsandbox_mode=\"read-only\"\ncheck_for_update_on_startup=false\n[model_providers.scratch]\nname=\"offline\"\nbase_url=\"http://127.0.0.1:9/v1\"\nenv_key=\"GHOST_FIXTURE_KEY\"\nwire_api=\"responses\"\n[tui]\nscreen_reader_detection_done=true\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",root.join("work").display())).unwrap();
    fs::write(root.join("daemon.sb"),format!(r#"(version 1)(allow default)
(deny file-write*)(allow file-write* (subpath "{r}") (subpath "/dev"))
(deny file-read-data (subpath {owner_home}))(deny process-exec (subpath {owner_home}) (subpath "/Applications") (literal "/usr/bin/open") (literal "/bin/launchctl") (literal "/usr/bin/security"))
(deny signal)(allow signal (target same-sandbox))
(deny mach-lookup (global-name "com.apple.SecurityServer") (global-name "com.apple.securityd"))
(deny network*)(allow network* (local unix-socket (subpath "{r}")))(allow network-outbound (remote unix-socket (subpath "{r}")))
"#,r=root.display(),owner_home=serde_json::to_string(&home).unwrap())).unwrap();
    let bin = root.join("bin/cysd");
    let codex = root.join("codex/bin/codex");
    let version = rig.sandbox(&codex).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("codex-cli {release}")
    );
    rig.append("rig.jsonl",json!({"rig":root,"daemon":env!("CARGO_BIN_EXE_cysd"),"codex":release,"xterm":"5.5.0","home":root.join("home"),"socket":root.join("state/cys.sock")}));
    let log = File::create(rig.out.join("daemon.log")).unwrap();
    rig.daemon = Some(
        rig.sandbox(&bin)
            .stdin(Stdio::null())
            .stderr(log.try_clone().unwrap())
            .stdout(log)
            .spawn()
            .unwrap(),
    );
    // a brand-new home: the daemon puts its pack in place before it listens (26 s and more on a busy Mac)
    until("private daemon listening", 120, || {
        root.join("state/cys.sock").exists()
    });
    let shell = root.join("plain-editor.sh");
    executable(&shell,&format!("#!/bin/sh\nstty raw -echo\nprintf '\\033[?1004h\\033[8$p\\033[c\\033[6n'\nexec /bin/cat > '{}'\n",root.join("shell-input").display()));
    field(&rig, "shell", shell.to_str().unwrap());
    let first = field(&rig, "codex", &format!("{} --no-daemon", codex.display()))
        .expect("deliberate human positive must cause a transition");
    assert_eq!(
        first["phase"], "deliberate positive",
        "a non-editing callback charged a fresh composer: {first}"
    );
}
