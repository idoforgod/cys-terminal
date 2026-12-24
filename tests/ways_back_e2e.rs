//! A5816: the ways a seat comes back, end to end (CEO A5940/A5955). "Shown" = the REAL daemon and the REAL `cys` command together.
//! The built `cysd` runs behind a macOS sandbox with its own HOME, socket and pack: it writes nothing outside its folder, reaches no
//! network, no `launchctl` and no program of the owner. A stand-in `claude` writes down how it was started (working folder, login folder,
//! every word) and registers through a session-start hook, as the real one does. NOT shown here: that the real Claude then opens the
//! conversation, Windows, and the ways that start in the app.
//! FAIL FIRST (CEO A5986): on 8914abf9f, the tree before every piece of the cure, all come out red. So this file uses nothing the
//! pieces added: no recorded start, no list path. "NOT MEASURED" in a failure is neither red nor green.
#![cfg(target_os = "macos")]
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::{fs::PermissionsExt, net::UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const OLD: &str = "a5816e2e-0000-4000-8000-000000000001";
const NEW: &str = "a5816e2e-0000-4000-8000-000000000002";
const ROLE: &str = "worker-1";
/// One scratch daemon at a time, also without --test-threads=1.
static ONE: Mutex<()> = Mutex::new(());

/// A failure of the rig or of a control is neither red nor green: it says so, and the job counts it as no result.
trait Must<T> {
    fn must(self, what: &str) -> T;
}
impl<T, E: std::fmt::Debug> Must<T> for Result<T, E> {
    #[track_caller]
    fn must(self, what: &str) -> T {
        match self {
            Ok(v) => v,
            Err(e) => panic!("NOT MEASURED, {what}: {e:?}"),
        }
    }
}
impl<T> Must<T> for Option<T> {
    #[track_caller]
    fn must(self, what: &str) -> T {
        match self {
            Some(v) => v,
            None => panic!("NOT MEASURED, {what}: nothing there"),
        }
    }
}

/// The process ids `pgrep` names for these arguments.
fn make_fifo(at: &Path) -> Option<i32> {
    Command::new("/usr/bin/mkfifo").arg(at).status().must("make a pipe").code()
}

fn pids(args: &[&str]) -> Vec<String> {
    let o = Command::new("/usr/bin/pgrep").args(args).output().map(|o| o.stdout).unwrap_or_default();
    String::from_utf8_lossy(&o).lines().map(str::to_string).collect()
}

/// The stand-in. `@R@` = the rig's folder, `@P@` = the project folder's name of `work`. What is typed to it goes into its conversation file, as
/// with the real Claude (`HEAR`). It ends when the test puts `stop-<n>` there; by itself when its folder is gone, when its pane is closed, after 900 s.
const CLAUDE: &str = r#"#!/bin/sh
R='@R@'; n=1
while [ -e "$R/starts/$n" ]; do n=$((n+1)); done
mkdir "$R/starts/$n"
{ pwd -P; printf '%s\n' "$CLAUDE_CONFIG_DIR" "$@"; } > "$R/starts/$n/how"
[ -e "$R/fail-$n" ] && { echo 'Error: the stand-in does not start this time'; exit 1; }
[ -e "$R/mute-$n" ] && exec /usr/bin/perl -e 'my $t = time; sleep 1 while !-e "$ARGV[0]/stop-$ARGV[1]" && -d "$ARGV[0]/starts/$ARGV[1]" && time - $t < 900' "$R" "$n"
s="00000000-0000-4000-8000-00000000000$n"; last=
for a in "$@"; do [ "$last" = --resume ] && s=$a; last=$a; done
stty -icanon -echo min 1 time 0
t="$CLAUDE_CONFIG_DIR/projects/@P@/$s.jsonl"
/bin/sh "$R/hooks/session-start.sh" "$t" > "$R/starts/$n/register" 2>&1
: > "$R/starts/$n/up"
printf '\n Claude Code v2.1.300\n\n❯ \n'
/usr/bin/perl "$R/hooks/hear.pl" "$R" "$n" "$t"
stty icanon echo
: > "$R/starts/$n/ended"
exit 0
"#;
/// Each input, a paste or a line, up to its Return = one user line in the conversation file: launch-agent looks there for the rules (A6065). Not line by
/// line: the terminal's line mode drops a line of more than 1024 bytes. Control, a Claude that writes none: `a6065_rules_that_never_came_in_are_a_result_of_their_own`.
const HEAR: &str = r#"use strict; my ($r, $n, $file) = @ARGV; my ($t0, $buf) = (time, '');
while (!-e "$r/stop-$n" && -d "$r/starts/$n" && time - $t0 < 900) {
  my $in = ''; vec($in, 0, 1) = 1;
  if (select($in, undef, undef, 0.2) > 0) { last unless sysread(STDIN, my $x, 65536); $buf .= $x }
  while ($buf =~ s/\A((?:\e\[200~.*?\e\[201~|(?!\e\[200~)[^\r\n])*)[\r\n]//s) { my $t = $1; $t =~ s/\e\[20[01]~//g; next unless $t =~ /\S/;
    $t =~ s/([\\"])/\\$1/g; $t =~ s/([\x00-\x1f])/sprintf('\\u%04x', ord $1)/ge;
    open(my $h, '>>', $file) or die; print $h qq({"type":"user","message":{"role":"user","content":"$t"}}\n); close $h }
}
"#;
const HOOK: &str = "#!/bin/sh\n'@R@/bin/cys' usage-register --transcript \"$1\" --source startup\necho \"rc=$?\"\nexit 0\n";

struct Rig {
    root: PathBuf,
    project: String,
    daemon: Option<Child>,
    /// In a build slot macOS admits no second sandbox: the slot's own one is the fence (its lines: A5816 k2/slot-fence.add).
    slot: bool,
    _one: MutexGuard<'static, ()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        for n in 1..10 {
            let _ = std::fs::write(self.at(&format!("stop-{n}")), "");
        }
        let mut mine = self.started();
        if let Some(mut d) = self.daemon.take() {
            let _ = d.kill();
            let _ = d.wait();
        }
        for signal in ["-TERM", "-KILL"] {
            let end = Instant::now() + Duration::from_secs(5);
            let _ = Command::new("/bin/kill").arg(signal).args(&mine).stderr(Stdio::null()).status();
            while !mine.is_empty() && Instant::now() < end { // wallclock: guard 5 s, then the harder signal; what still lives is said below
                mine.retain(|p| Command::new("/bin/kill").args(["-0", p]).stderr(Stdio::null()).status().is_ok_and(|s| s.success()));
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        assert!(mine.is_empty() || std::thread::panicking(), "NOT MEASURED, still running after KILL: {mine:?}");
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

impl Rig {
    /// What this rig started and did not end yet: the daemon's children and theirs, and every program run from this rig's own bin folder.
    /// Nothing else: a viewer that only names the folder does not count.
    fn started(&self) -> Vec<String> {
        let daemon = self.daemon.as_ref().map(|d| d.id().to_string());
        let mut all = pids(&["-f", &format!("^(/bin/sh )?{}/bin/", self.root.display())]);
        all.extend(daemon.clone());
        let mut i = 0;
        while i < all.len() {
            let next: Vec<String> = pids(&["-P", &all[i]]).into_iter().filter(|p| !all.contains(p)).collect();
            all.extend(next);
            i += 1;
        }
        all.retain(|p| Some(p) != daemon.as_ref());
        all.dedup();
        all
    }

    fn new(tag: &str) -> Rig {
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // CYS_WB_ROOT: another disk for the rigs, a real path (the fence compares real paths) and a short one (a socket lies below it)
        let base = std::env::var("CYS_WB_ROOT").unwrap_or_else(|_| "/private/tmp".into());
        let root = PathBuf::from(format!("{base}/cys-wb-{}-{tag}", std::process::id()));
        for d in ["home", "state", "pack/round", "pack/directives", "work", "tmp", "claude-old", "claude-new", "local", "config", "bin", "hooks", "starts"] {
            std::fs::create_dir_all(root.join(d)).must("a folder of the rig");
        }
        let project = cys::claude_project_component(&root.join("work").to_string_lossy());
        let mut rig = Rig { root, project, daemon: None, slot: false, _one: one };
        for (from, to) in [(env!("CARGO_BIN_EXE_cysd"), "bin/cysd"), (env!("CARGO_BIN_EXE_cys"), "bin/cys")] {
            assert!(Command::new("/bin/cp").arg("-c").arg(from).arg(rig.at(to)).status().must("copy a program").success(), "NOT MEASURED, copy {from}");
        }
        let r = rig.root.to_string_lossy().into_owned();
        for (to, text) in [("bin/claude", CLAUDE), ("hooks/hear.pl", HEAR), ("hooks/session-start.sh", HOOK)] {
            std::fs::write(rig.at(to), text.replace("@R@", &r).replace("@P@", &rig.project)).must("a file of the rig");
            std::fs::set_permissions(rig.at(to), std::fs::Permissions::from_mode(0o700)).must("a file of the rig");
        }
        for (folder, sid) in [("claude-old", OLD), ("claude-new", NEW)] {
            std::fs::create_dir_all(rig.transcript(folder, sid).parent().must("a folder of the rig")).must("a folder of the rig");
            std::fs::write(rig.transcript(folder, sid), "{}\n").must("a file of the rig");
        }
        std::fs::write(rig.at("own set.json"), "{}").must("a file of the rig");
        std::fs::write(rig.at("pack/directives/WORKER_DIRECTIVE.md"), "E2E-DIRECTIVE\n").must("a file of the rig");
        std::fs::write(rig.at("pack/acl.json"), r#"{"default":"allow","rules":[]}"#).must("a file of the rig");
        let claude = json!({"cmd": format!("{r}/bin/claude --dangerously-skip-permissions"), "env": {"CLAUDE_CONFIG_DIR": format!("{r}/claude-old")},
            "inject_delay_secs": 1, "ready_marker": "❯", "prompt_marker": "❯", "resume_arg": "--resume {session_id}", "resume_arg_fallback": "--continue"});
        std::fs::write(rig.at("pack/agents.json"), json!({"claude": claude}).to_string()).must("a file of the rig");
        // the owner's home by name, not by HOME: a build slot sets its own HOME
        std::fs::write(rig.at("daemon.sb"), format!(r#"(version 1)(allow default)
(deny file-write*)(allow file-write* (subpath "{r}") (subpath "/dev"))
(deny file-read-data (subpath "/Users"))(deny process-exec (subpath "/Users") (subpath "/Applications") (literal "/usr/bin/open") (literal "/bin/launchctl") (literal "/usr/bin/security"))
(deny signal)(allow signal (target same-sandbox))
(deny mach-lookup (global-name "com.apple.SecurityServer") (global-name "com.apple.securityd"))
(deny network*)(allow network* (local unix-socket (subpath "{r}")))(allow network-outbound (remote unix-socket (subpath "{r}")))
"#)).must("a file of the rig");
        // the daemon's own restore is a Python script; the system's python3 calls a program in /Applications, which the fence refuses
        std::os::unix::fs::symlink("/Library/Developer/CommandLineTools/usr/bin/python3", rig.at("bin/python3")).must("a Python for the restore script");
        rig.slot = rig.said("echo in").contains("sandbox_apply");
        let python = rig.said("python3 -c 'import fcntl, json, subprocess; print(\"python runs\")'");
        assert!(python.contains("python runs"), "NOT MEASURED, no Python for the restore script\n{python}");
        // the fence is seen to refuse before any daemon starts: the launch service, the owner's state, the network, a process outside
        for line in ["/bin/launchctl version", "/bin/ls \"/Users/$(/usr/bin/id -un)/.cys\"", "/usr/bin/nc -v -z -w 1 127.0.0.1 9",
                     "/bin/kill -0 \"$(/usr/bin/pgrep -x Dock | /usr/bin/head -1)\""] {
            let got = rig.said(line);
            assert!(got.contains("Operation not permitted"), "NOT MEASURED, no daemon started: the sandbox lets `{line}` through\n{got}");
        }
        rig
    }

    fn said(&self, line: &str) -> String {
        let o = self.sandboxed(Path::new("/bin/sh")).arg("-c").arg(line).output().must("a line in the fence");
        String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned()
    }

    fn at(&self, p: &str) -> PathBuf {
        self.root.join(p)
    }

    fn transcript(&self, folder: &str, sid: &str) -> PathBuf {
        self.root.join(folder).join("projects").join(&self.project).join(format!("{sid}.jsonl"))
    }

    /// A program behind the sandbox, with nothing of the owner's environment.
    fn sandboxed(&self, exe: &Path) -> Command {
        let mut c = Command::new(if self.slot { exe } else { Path::new("/usr/bin/sandbox-exec") });
        if !self.slot {
            c.arg("-f").arg(self.at("daemon.sb")).arg(exe);
        }
        c.current_dir(self.at("work")).env_clear().stdin(Stdio::null());
        for (key, p) in [("HOME", "home"), ("CFFIXED_USER_HOME", "home"), ("TMPDIR", "tmp"), ("CYS_STATE_DIR", "state"), ("CYS_SOCKET", "state/cys.sock"),
                         ("CYS_PACK_DIR", "pack"), ("CYS_CONFIG_DIR", "config"), ("CYS_LOCAL_DIR", "local"), ("CLAUDE_CONFIG_DIR", "claude-old")] {
            c.env(key, self.at(p));
        }
        c.env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", self.at("bin").display())).env("USER", "scratch").env("LOGNAME", "scratch");
        for (key, v) in [("TERM", "xterm-256color"), ("SHELL", "/bin/sh"), ("LANG", "en_US.UTF-8"), ("CYS_NO_AUTOSTART", "1"), ("CYS_NO_OFFICE_BRIDGE", "1"),
                         ("CYS_NO_AUTORESTORE", "1"), ("CYS_WORK_FOLDER_ENSURE", "0"), ("CYS_NO_PERSONAL_HOOK_MERGE", "1")] {
            c.env(key, v);
        }
        c
    }

    /// Starts the daemon on the saved seats `saved`; `recovers` = its own recovery of a dead Claude is on (off in the product's default).
    fn boot(&mut self, saved: Value, recovers: bool) {
        self.save(saved);
        self.start_daemon(recovers, false);
    }

    fn save(&self, saved: Value) {
        let doc = json!({"schema_version": 1, "tombstones_rev": 0, "updated_at": 1_765_000_000.0, "entries": saved, "tombstones": []});
        std::fs::write(self.at("state/topology.json"), doc.to_string()).must("a file of the rig");
    }

    /// `restores` = the daemon's own restore at its start is left on, as in the product; the other tests switch it off.
    fn start_daemon(&mut self, recovers: bool, restores: bool) {
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.at("daemon.log")).must("start a program with its log");
        let mut c = self.sandboxed(&self.at("bin/cysd"));
        if restores {
            c.env_remove("CYS_NO_AUTORESTORE");
        }
        if self.at("no-witness").exists() {
            c.env("CYS_CLEAR_REPIN", "0"); // the product's own switch: a register leaves the pin and no witness
        }
        c.env("CYS_AGENT_AUTORESTART", if recovers { "1" } else { "0" }).stdout(log.try_clone().must("start a program with its log")).stderr(log);
        self.daemon = Some(c.spawn().must("start the daemon"));
        // first it writes its whole pack and syncs each file: 10 to 13 s on the SSD, over 60 s on a busy inner disk (91c11616d, 12-23)
        self.until("the scratch daemon listens", 300, || UnixStream::connect(self.at("state/cys.sock")).is_ok());
    }

    /// The daemon is killed at once, as in a crash; its panes and their Claude go with it.
    fn crashes(&mut self) {
        let mut d = self.daemon.take().must("a running daemon");
        d.kill().must("kill the daemon");
        d.wait().must("the daemon's end");
        self.until("the Claude went with its pane", 60, || self.started().is_empty());
    }

    /// The daemon's own restore is over, and it started the seat no second time (its fallback starts an empty conversation, row 15).
    fn restored_once(&self, n: u32, way: &str) {
        let said = || std::fs::read_to_string(self.at("daemon.log")).unwrap_or_default();
        self.until("the daemon's own restore is over", 240, || said().contains("auto-restore finished (exit=0)"));
        assert!(!self.at(&format!("starts/{}", n + 1)).exists(), "{way}: the seat was started a second time\n{}", self.logs());
    }

    fn until(&self, what: &str, secs: u64, mut ready: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        while !ready() {
            assert!(Instant::now() < end, "NOT MEASURED, {what}: not within {secs} s\n{}", self.logs()); // wallclock: guard ends only a wait for something that never comes; the recorded start decides
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// As `until`, but "not within the time" is the finding, not a failure of the rig.
    fn until_or(&self, what: &str, secs: u64, mut ready: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        while !ready() {
            assert!(Instant::now() < end, "{what}: not within {secs} s\n{}", self.logs()); // wallclock: guard
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    fn logs(&self) -> String {
        let tail = |p: &str| {
            let t = std::fs::read_to_string(self.at(p)).unwrap_or_else(|e| format!("({e})"));
            let lines: Vec<&str> = t.lines().collect();
            format!("--- {p}\n{}\n", lines[lines.len().saturating_sub(25)..].join("\n"))
        };
        ["daemon.log", "state/phoenix-restore.log", "cli.log", "starts/1/how", "starts/1/register", "starts/2/how"].map(tail).concat()
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        let mut sock = UnixStream::connect(self.at("state/cys.sock")).must("the daemon's socket");
        sock.set_read_timeout(Some(Duration::from_secs(20))).must("the daemon's socket");
        writeln!(sock, "{}", json!({"id": 1, "method": method, "params": params})).must("the daemon's socket");
        let mut line = String::new();
        BufReader::new(sock).read_line(&mut line).must("the daemon's socket");
        let v: Value = serde_json::from_str(&line).must("the daemon's answer");
        assert!(v["ok"] == true, "NOT MEASURED, {method}: {v}");
        v["result"].clone()
    }

    /// Runs a command line as a person would paste it and waits for its end; returns its exit code and output.
    fn shell(&self, line: &str) -> String {
        let log = std::fs::File::create(self.at("cli.log")).must("start a program with its log");
        let mut child = self.sandboxed(Path::new("/bin/sh")).arg("-c").arg(line).stdout(log.try_clone().must("start a program with its log")).stderr(log).spawn().must("start a program with its log");
        let end = Instant::now() + Duration::from_secs(300);
        let code = loop {
            if let Some(status) = child.try_wait().must("the command's end") {
                break status.to_string();
            }
            if Instant::now() > end { // wallclock: guard ends only a command that hangs; the recorded start decides
                let _ = child.kill();
                let _ = child.wait();
                break "ended by the test after 300 s".into();
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        format!("$ {line}\n{code}\n{}", std::fs::read_to_string(self.at("cli.log")).unwrap_or_default())
    }

    /// Runs a command line in the head's window, where a team start is typed, and waits for its end. There it is in the daemon's sandbox; a command of `shell` has one of
    /// its own, and the fence refuses its signal to every program of the daemon: boot could not take an old window back.
    fn in_the_heads_window(&self, line: &str) -> String {
        let sid = self.ask("surface.create", json!({"cwd": self.at("work"), "title": "master", "role": "master", "rows": 40, "cols": 140}))["surface_id"].as_u64().must("a window");
        let r = self.root.display();
        let typed = format!("PATH='{r}/bin':/usr/bin:/bin:/usr/sbin:/sbin; {line} > '{r}/cli.log' 2>&1; echo \"exit status: $?\" > '{r}/cli.end'");
        self.ask("surface.send_text", json!({"surface_id": sid, "text": typed, "quiet": true, "authoritative": true}));
        self.ask("surface.send_key", json!({"surface_id": sid, "key": "Return", "authoritative": true}));
        let end = || std::fs::read_to_string(self.at("cli.end")).unwrap_or_default();
        self.until(line, 300, || end().ends_with('\n'));
        format!("$ {line}\n{}{}", end(), std::fs::read_to_string(self.at("cli.log")).unwrap_or_default())
    }

    /// The pane of the seat with a Claude a person typed there: another login folder than the seat's, its own settings file, conversation NEW.
    fn typed_by_hand(&self) -> u64 {
        self.typed_by_hand_as(ROLE)
    }

    fn typed_by_hand_as(&self, role: &str) -> u64 {
        let sid = self.ask("surface.create", json!({"cwd": self.at("work"), "title": role, "role": role, "rows": 40, "cols": 140}))["surface_id"].as_u64().must("a pane");
        self.ask("surface.set_meta", json!({"surface_id": sid, "agent": "claude", "agent_bin": self.at("bin/claude")}));
        let r = self.root.display();
        let line = format!("CLAUDE_CONFIG_DIR='{r}/claude-new' '{r}/bin/claude' --settings '{r}/own set.json' --resume {NEW}");
        self.ask("surface.send_text", json!({"surface_id": sid, "text": line, "quiet": true, "authoritative": true}));
        self.ask("surface.send_key", json!({"surface_id": sid, "key": "Return", "authoritative": true}));
        self.came_back(1, "NOT MEASURED, the Claude typed by hand", "");
        let row = || self.ask("surface.list", json!({}))["surfaces"].as_array().into_iter().flatten().find(|s| s["surface_id"] == sid).cloned().unwrap_or_default();
        let register = std::fs::read_to_string(self.at("starts/1/register")).unwrap_or_default();
        assert!(register.contains("rc=0"), "NOT MEASURED, the typed Claude could not register\n{register}\n{}", self.logs());
        self.until("the daemon sees the Claude", 60, || row()["agent_alive"] == true);
        sid
    }

    /// Claude number `n` ends; the pane stays. Returns once the daemon sees the pane empty and its Claude gone.
    fn ends(&self, n: u32, sid: u64) {
        std::fs::write(self.at(&format!("stop-{n}")), "").must("a file of the rig");
        self.until("the stand-in ended", 30, || self.at(&format!("starts/{n}/ended")).exists());
        self.until("the daemon sees the pane empty", 60, || {
            let (top, list) = (self.ask("system.topology", json!({})), self.ask("surface.list", json!({})));
            top["live"].as_array().into_iter().flatten().any(|s| s["surface_id"] == sid && s["seat"] == "empty")
                && list["surfaces"].as_array().into_iter().flatten().any(|s| s["surface_id"] == sid && s["agent_alive"] != true)
        });
    }

    /// Returns once the window is older than `secs`.
    fn older(&self, sid: u64, secs: f64) {
        let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).must("the time").as_secs_f64();
        self.until(&format!("window {sid} is older than {secs} s"), secs as u64 + 30, || {
            let list = self.ask("surface.list", json!({}));
            let made = list["surfaces"].as_array().into_iter().flatten().find(|s| s["surface_id"] == sid).and_then(|s| s["created_at"].as_f64());
            made.is_some_and(|t| now() - t > secs)
        });
    }

    /// Start number `n` is the seat with everything: its working folder, its login folder, its conversation, its own words.
    fn came_back(&self, n: u32, way: &str, out: &str) {
        self.until(&format!("{way}: start {n}"), 120, || self.at(&format!("starts/{n}/up")).exists());
        let how = std::fs::read_to_string(self.at(&format!("starts/{n}/how"))).must("the recorded start");
        let lines: Vec<&str> = how.lines().collect();
        let has = |flag: &str, value: &str| lines[2..].windows(2).any(|w| w == [flag, value]);
        let set = self.at("own set.json").to_string_lossy().into_owned();
        let got = [("working folder", Path::new(lines[0]) == self.at("work")), ("login folder", Path::new(lines[1]) == self.at("claude-new")),
                   ("conversation", has("--resume", NEW)), ("own words", has("--settings", &set))];
        let lost: Vec<&str> = got.iter().filter(|(_, ok)| !ok).map(|(what, _)| *what).collect();
        assert!(lost.is_empty(), "{way}: came back without its {}\n{how}\n{out}\n{}", lost.join(", "), self.logs());
    }

    /// The saved seat: its record names the old login folder and `pin`, its recorded start the new ones and its own words.
    fn saved(&self, pin: Option<&str>) -> Value {
        self.saved_as(ROLE, pin)
    }

    fn saved_as(&self, role: &str, pin: Option<&str>) -> Value {
        json!([{"role": role, "agent": "claude", "agent_bin": self.at("bin/claude"), "cwd": self.at("work"), "title": role, "session_id": pin,
            "claude_config_dir": self.at("claude-old"), "pack_reinject": null, "awakened_at": null,
            "launch_witness": {"folder": self.at("claude-new"), "session_id": NEW, "cwd": self.at("work"), "args": ["--settings", self.at("own set.json")], "at": 1.0}}])
    }
}

/// W1 (row 1): `cys restore` into the pane that is still there.
#[test]
fn a5816_w1_restore_into_the_empty_pane_brings_the_whole_seat_back() {
    let mut rig = Rig::new("w1");
    rig.boot(json!([]), false);
    let sid = rig.typed_by_hand();
    rig.ends(1, sid);
    let out = rig.shell("cys restore");
    rig.came_back(2, "W1 restore into the empty pane", &out);
    let top = rig.ask("system.topology", json!({}));
    let panes: Vec<u64> = top["live"].as_array().into_iter().flatten().filter_map(|s| s["surface_id"].as_u64()).collect();
    assert_eq!(panes, [sid], "the same pane and no second one\n{out}");
}

/// W2 (row 2): after a daemon start no pane is there; `cys restore` opens one.
#[test]
fn a5816_w2_restore_into_a_new_pane_brings_the_whole_seat_back() {
    let mut rig = Rig::new("w2");
    let saved = rig.saved(None);
    rig.boot(saved, false);
    let out = rig.shell("cys restore");
    rig.came_back(1, "W2 restore into a new pane", &out);
}

/// W3 (row 7): `cys node-recover` by hand on the dead Claude of a living pane.
#[test]
fn a5816_w3_node_recover_by_hand_brings_the_whole_seat_back() {
    let mut rig = Rig::new("w3");
    rig.boot(json!([]), false);
    let sid = rig.typed_by_hand();
    rig.ends(1, sid);
    let out = rig.shell(&format!("cys node-recover --role {ROLE}"));
    rig.came_back(2, "W3 node-recover by hand", &out);
}

/// W3 (row 6): the daemon does it itself, where its own recovery is switched on (CYS_AGENT_AUTORESTART=1). No command is run here.
#[test]
fn a5816_w3_the_daemons_own_recovery_brings_the_whole_seat_back() {
    let mut rig = Rig::new("w3d");
    rig.boot(json!([]), true);
    rig.typed_by_hand();
    std::fs::write(rig.at("stop-1"), "").must("a file of the rig");
    rig.came_back(2, "W3 the daemon's own recovery", "");
}

/// W4 (row 11): a seat held after the update starts with the ONE command the daemon prints, run exactly as printed.
#[test]
fn a5816_w4_the_held_seats_printed_command_brings_the_whole_seat_back() {
    let mut rig = Rig::new("w4");
    let seat = json!({"role": ROLE, "pin": OLD, "file": rig.transcript("claude-new", NEW), "cwd": rig.at("work")});
    let list = rig.at(&format!("state/update-listed-{}.json", cys::lane::lane_key(&rig.at("state/cys.sock"))));
    std::fs::write(list, json!({"at": 1.0, "seats": [seat]}).to_string()).must("a file of the rig");
    let saved = rig.saved(Some(OLD));
    rig.boot(saved, false);
    let held = rig.ask("org.status", json!({}))["held_seats"].clone();
    let text = held[0]["text"].as_str().unwrap_or("").to_string();
    let at = text.find("cys launch-agent").unwrap_or_else(|| panic!("W4: the daemon prints no command that starts this seat: {held}\n{}", rig.logs()));
    let out = rig.shell(&text[at..]);
    rig.came_back(1, "W4 the held seat's command", &out);
}

/// Row 3: the daemon starts (after a crash, a computer restart, an app start) and brings the saved seat back itself. No command is run here.
#[test]
fn a5816_row3_the_daemons_start_brings_the_whole_seat_back() {
    let mut rig = Rig::new("row3");
    rig.save(rig.saved(None));
    rig.start_daemon(false, true);
    rig.came_back(1, "row 3 the daemon's start", "");
    rig.restored_once(1, "row 3 the daemon's start");
}

/// The one start 0.15.5 -> 0.15.6: the record names the old conversation and has no start of its own on it. The seat book's row puts it right.
#[test]
fn a5816_words_the_seat_books_row_brings_the_right_seat_back() {
    let mut rig = Rig::new("words");
    let mut saved = rig.saved(Some(OLD));
    saved[0].as_object_mut().must("the saved record").remove("launch_witness");
    std::fs::write(rig.transcript("claude-new", NEW), "{\"timestamp\":\"2026-12-20T10:00:00.000Z\"}\n").must("a file of the rig");
    std::fs::create_dir_all(rig.at("home/.cys")).must("a folder of the rig");
    std::fs::write(rig.at("home/.cys/depts.json"), json!({"depts": {"x": {"account_dir": rig.at("claude-new")}}}).to_string()).must("a file of the rig");
    let row = json!({"role": ROLE, "surface": "surface:7", "session_id": NEW, "folder": rig.at("claude-new"), "cwd": rig.at("work"), "at": 1.0,
                     "args": ["--settings", rig.at("own set.json")]});
    let book = format!("state/own-words-{}.json", cys::lane::lane_key(&rig.at("state/cys.sock")));
    std::fs::write(rig.at(&book), json!({"v": 1, "rows": [row]}).to_string()).must("a file of the rig");
    rig.save(saved);
    rig.start_daemon(false, true);
    rig.came_back(1, "the seat book's row", "");
    rig.restored_once(1, "the seat book's row");
    assert!(!rig.at(&book).exists(), "the seat book's row: the file is still in its place");
}

/// Row 14: a Claude typed by hand, then the daemon crashes and starts again. What was typed comes back, from what the daemon itself saved.
#[test]
fn a5816_row14_a_claude_typed_by_hand_comes_back_after_a_crash() {
    let mut rig = Rig::new("row14");
    rig.boot(json!([]), false);
    rig.typed_by_hand();
    rig.until("the seat and its conversation are on disk", 60, || { // a Claude typed by hand has no pin: its recorded start names it
        let saved: Value = std::fs::read_to_string(rig.at("state/topology.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        saved["entries"].as_array().into_iter().flatten().any(|e| e["role"] == ROLE && cys::restore_resume_target(e).0.as_deref() == Some(NEW))
    });
    rig.crashes();
    rig.start_daemon(false, true);
    rig.came_back(2, "row 14 typed by hand, then a crash", "");
    rig.restored_once(2, "row 14 typed by hand, then a crash");
}

/// Row 10: the refill of a department. javis_boot_node.py types exactly this command and looks at no record.
#[test]
fn a5816_row10_the_refills_start_brings_the_whole_seat_back() {
    let mut rig = Rig::new("row10");
    let saved = rig.saved(None);
    rig.boot(saved, false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    rig.came_back(1, "row 10 the refill's start", &out);
}

/// Row 10 again, with a conversation that cannot be started any more: the seat must not stay away for good. One empty start, and it says so.
#[test]
fn a5816_row10_a_conversation_that_cannot_start_does_not_keep_the_seat_away() {
    let mut rig = Rig::new("row10b");
    let saved = rig.saved(None);
    rig.boot(saved, false);
    std::fs::write(rig.at("fail-1"), "").must("a file of the rig");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    let how = |n: u32| std::fs::read_to_string(rig.at(&format!("starts/{n}/how"))).unwrap_or_default();
    assert!(how(1).contains(NEW), "row 10: the first start does not take the saved conversation\n{}\n{out}", how(1));
    assert!(rig.at("starts/2/up").exists() && !how(2).contains(NEW), "row 10: no empty start after the failed one\n{}\n{out}", how(2));
    assert!(out.lines().any(|l| l.contains("started empty") && l.contains(NEW)), "row 10: the empty start is silent\n{out}");
}

impl Rig {
    /// The recorded start number `n`: its login folder, and whether it was told to take the conversation NEW up again.
    fn start_of(&self, n: u32) -> Option<(PathBuf, bool)> {
        let how = std::fs::read_to_string(self.at(&format!("starts/{n}/how"))).ok()?;
        let lines: Vec<&str> = how.lines().collect();
        Some((PathBuf::from(lines.get(1)?), lines[2..].windows(2).any(|w| w == ["--resume", NEW])))
    }
}

/// A7135 B: the seat last ran on `claude-new`, the lane's line names `claude-old`. Its conversation file is gone: the empty start stays on
/// the seat's own login folder and says which conversation is missing.
#[test]
fn a7135_b_a_missing_conversation_file_keeps_the_recorded_folder() {
    let mut rig = Rig::new("b-file");
    std::fs::remove_file(rig.transcript("claude-new", NEW)).must("the conversation file goes");
    rig.boot(rig.saved(None), false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    assert_eq!(rig.start_of(1).must("a start"), (rig.at("claude-new"), false), "B, file missing: not an empty start on the seat's recorded folder\n{out}");
    assert!(out.lines().any(|l| l.contains(NEW) && l.contains("claude-new")), "B, file missing: it is not said\n{out}");
}

/// A7135 B: the conversation is there but does not start (rc 1): the one empty start stays on the recorded folder too.
#[test]
fn a7135_b_a_failed_resume_keeps_the_recorded_folder() {
    let mut rig = Rig::new("b-rc1");
    rig.boot(rig.saved(None), false);
    std::fs::write(rig.at("fail-1"), "").must("a file of the rig");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    assert_eq!(rig.start_of(1).must("a first start"), (rig.at("claude-new"), true), "NOT MEASURED, the first start is not the resume\n{out}");
    assert_eq!(rig.start_of(2).must("a second start"), (rig.at("claude-new"), false), "B, rc 1: not an empty start on the seat's recorded folder\n{out}");
}

/// A7135 B: the recorded folder is gone. Nothing starts, the command says why and how to go on (exit 92, held), and a folder given by hand
/// starts the seat there.
#[test]
fn a7135_b_a_recorded_folder_that_is_gone_holds_the_seat() {
    let mut rig = Rig::new("b-gone");
    std::fs::rename(rig.at("claude-new"), rig.at("claude-aside")).must("the login folder goes");
    rig.boot(rig.saved(None), false);
    let out = rig.shell("cys restore");
    assert_eq!(rig.start_of(1), None, "B, folder gone: the restore started the seat\n{out}");
    assert!(out.contains("outcome=held") && out.lines().any(|l| l.contains("hold") && l.contains("claude-new")), "B, folder gone: the restore does not say it\n{out}");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    assert_eq!(rig.start_of(1), None, "B, folder gone: the seat was started\n{out}");
    assert!(out.contains("exit status: 92"), "B, folder gone: not told as held\n{out}");
    assert!(out.lines().any(|l| l.contains("hold") && l.contains("claude-new") && l.contains("--config-dir")), "B, folder gone: it is not said\n{out}");
    assert!(!rig.at("claude-new").exists(), "B, folder gone: the folder was made again\n{out}");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude --config-dir '{}'", rig.at("claude-old").display()));
    assert_eq!(rig.start_of(1).must("a start"), (rig.at("claude-old"), false), "B, folder gone, one given by hand: it does not win\n{out}");
}

/// A7135 B: a login folder given by hand wins over the recorded one, with the conversation there or not. The old conversation is named.
#[test]
fn a7135_b_a_folder_given_by_hand_wins() {
    for (tag, copied) in [("b-given", false), ("b-copied", true)] {
        let mut rig = Rig::new(tag);
        let given = rig.at("claude-given");
        std::fs::create_dir_all(rig.transcript("claude-given", NEW).parent().must("a folder of the rig")).must("a folder of the rig");
        if copied {
            std::fs::write(rig.transcript("claude-given", NEW), "{}\n").must("a file of the rig");
        }
        rig.boot(rig.saved(None), false);
        let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude --config-dir '{}'", given.display()));
        assert_eq!(rig.start_of(1).must("a start"), (given, copied), "B, folder given, conversation there {copied}: the given folder does not win\n{out}");
        assert!(copied || out.lines().any(|l| l.contains("started empty") && l.contains(NEW)), "B, folder given: the empty start is silent\n{out}");
    }
}

/// A7135 B, control: a seat whose record names a folder but no conversation (it never spoke) is not held when that folder is not there yet.
#[test]
fn a7135_b_a_seat_without_a_conversation_is_never_held() {
    let mut rig = Rig::new("b-first");
    let mut saved = rig.saved(None);
    saved[0]["launch_witness"] = Value::Null;
    std::fs::remove_dir_all(rig.at("claude-old")).must("the folder goes");
    rig.boot(saved, false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    assert_eq!(rig.start_of(1).must("a start"), (rig.at("claude-old"), false), "B, no conversation: the seat did not come up\n{out}");
}

/// A7135 B: the recorded start belongs to ANOTHER conversation (an older one, on `claude-new`) than the one on record (OLD, on `claude-old`; its
/// file is gone). It names no folder for this one: the seat starts on its recorded folder.
#[test]
fn a7135_b_the_recorded_start_of_another_conversation_names_no_folder() {
    let mut rig = Rig::new("b-other");
    rig.boot(rig.saved(Some(OLD)), false);
    std::fs::remove_file(rig.transcript("claude-old", OLD)).must("the conversation file goes");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    assert_eq!(rig.start_of(1).must("a start"), (rig.at("claude-old"), false), "B: the folder of another conversation was taken\n{out}");
}

/// A7135 B: the conversation file is gone. `cys restore` and node-recover start the seat on the folder it last ran on, as a start by hand does.
#[test]
fn a7135_b_restore_and_recover_take_the_same_folder_as_a_start() {
    let mut rig = Rig::new("b-restore");
    rig.boot(rig.saved(None), false);
    std::fs::remove_file(rig.transcript("claude-new", NEW)).must("the conversation file goes");
    let out = rig.shell("cys restore");
    assert_eq!(rig.start_of(1).must("a start"), (rig.at("claude-new"), false), "B, restore: another login folder than a start takes\n{out}");
    drop(rig);
    let mut rig = Rig::new("b-recover");
    rig.boot(json!([]), false);
    let sid = rig.typed_by_hand();
    rig.ends(1, sid);
    std::fs::remove_file(rig.transcript("claude-new", NEW)).must("the conversation file goes");
    let out = rig.shell(&format!("cys node-recover --role {ROLE}"));
    assert_eq!(rig.start_of(2).must("a second start"), (rig.at("claude-new"), false), "B, node-recover: another login folder than a start takes\n{out}");
}

/// A7135 B: "the record cannot be read" is not "there is no record": held, no start on the lane's default. A folder given by hand starts the seat.
#[test]
fn a7135_b_a_record_that_cannot_be_read_holds_the_seat() {
    let mut rig = Rig::new("b-torn");
    rig.boot(rig.saved(None), false);
    std::fs::write(rig.at("state/topology.json"), "{torn").must("a file of the rig");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    assert_eq!(std::fs::read_to_string(rig.at("state/topology.json")).unwrap_or_default(), "{torn", "NOT MEASURED, the record was written meanwhile\n{out}");
    assert_eq!(rig.start_of(1), None, "B, record unreadable: the seat was started\n{out}");
    assert!(out.contains("exit status: 92") && out.lines().any(|l| l.contains("hold") && l.contains("--config-dir")), "B, record unreadable: not told as held\n{out}");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude --config-dir '{}'", rig.at("claude-new").display()));
    assert_eq!(rig.start_of(1).must("a start"), (rig.at("claude-new"), false), "B, record unreadable, folder given: it does not win\n{out}");
}

/// The stand-in for Antigravity's `agy`. It writes down its words; with its first input it makes its conversation and the file of it, and from
/// then on runs the pack's own status line script with that id, as the real one is documented to do ("empty before the first one starts").
/// `probe` there = it first reports another conversation past that script, as any program in the pane could. `quiet` = no report of its status line. `say` = it goes on in
/// that conversation. `late` = one report of the conversation it is on begins now and comes through only when `late-go` is there: straight to the
/// socket (`nc`), below a script of the same name, because the real reporter gives up after about a second.
const AGY: &str = r#"#!/bin/sh
R='@R@'; n=1; PATH="$R/bin:$PATH"
while [ -e "$R/starts/$n" ]; do n=$((n+1)); done
mkdir "$R/starts/$n"
{ pwd -P; printf '%s\n' "$@"; } > "$R/starts/$n/how"
[ -e "$R/fail" ] && { echo 'Error: the stand-in does not start'; exit 1; }
[ -e "$R/mute-$n" ] && exec /usr/bin/perl -e 'my $t = time; sleep 1 while !-e "$ARGV[0]/stop-$ARGV[1]" && -d "$ARGV[0]/starts/$ARGV[1]" && time - $t < 900' "$R" "$n"
s=; l=; last=
for a in "$@"; do [ "$last" = --conversation ] && s=$a; last=$a; done
says() { printf '{"product":"antigravity","conversation_id":"%s","session_id":"%s","email":"x@example.test"}' "$1" "$1"; }
stty -echo
[ -e "$R/probe" ] && says "$(cat "$R/probe")" | "$R/bin/cys" usage-report-stdin --agy > "$R/starts/$n/probe" 2>&1
: > "$R/starts/$n/up"
printf '\n Antigravity CLI 1.6.2\n\n> \n? for shortcuts\n'
f=0
while [ ! -e "$R/stop-$n" ] && [ -d "$R/starts/$n" ] && [ "$SECONDS" -lt 900 ] && [ "$f" -lt 20 ]; do
  t=$SECONDS; x=
  if IFS= read -r -t 1 x || [ "$SECONDS" != "$t" ]; then f=0; else f=$((f+1)); fi
  if [ -z "$s" ] && [ -n "$x" ]; then
    s="a7135e2e-0000-4000-8000-00000000000$n"; : > "$HOME/.gemini/antigravity-cli/conversations/$s.db"
  fi
  if [ -n "$s" ] && [ -e "$R/late" ] && [ -z "$l" ]; then
    l=1; { while [ ! -e "$R/late-go" ] && [ -d "$R/starts/$n" ]; do sleep 1; done
      printf '{"id":1,"method":"usage.report","params":{"surface_id":%s,"reporter":"agy","rate":[],"conversation":"%s"}}\n' "$CYS_SURFACE_ID" "$s"; sleep 5; } |
      sh -c "sh '$R/late-hooks/cys-agy-statusline.sh' --cys-autolink" > "$R/late-said" 2>&1 &
  fi
  [ -n "$s" ] && [ -e "$R/say" ] && s=$(cat "$R/say")
  [ -n "$s" ] && [ ! -e "$R/quiet" ] && says "$s" | sh -c "sh '$R/hooks/cys-agy-statusline.sh' --cys-autolink" >> "$R/starts/$n/line" 2>&1
done
stty echo
: > "$R/starts/$n/ended"
exit 0
"#;
const AGY_ONE: &str = "a7135e2e-1111-4111-8111-111111111111";
const AGY_TWO: &str = "a7135e2e-2222-4222-8222-222222222222";
/// The conversation the stand-in makes in its first start.
const AGY_FIRST: &str = "a7135e2e-0000-4000-8000-000000000001";
const AGY_WORD: &str = "--dangerously-skip-permissions";

impl Rig {
    /// The rig with agy seats: the stand-in, the pack's own status line script, and the adapter line an installed 0.15.5 pack has (`--continue`).
    fn with_agy(tag: &str) -> Rig {
        let rig = Rig::new(tag);
        let r = rig.root.display().to_string();
        std::fs::write(rig.at("bin/agy"), AGY.replace("@R@", &r)).must("a file of the rig");
        std::fs::set_permissions(rig.at("bin/agy"), std::fs::Permissions::from_mode(0o700)).must("a file of the rig");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/hooks/cys-agy-statusline.sh");
        std::fs::copy(script, rig.at("hooks/cys-agy-statusline.sh")).must("the pack's status line script");
        std::fs::create_dir_all(rig.agy_file("x").parent().must("a folder of the rig")).must("a folder of the rig");
        let agy = json!({"cmd": format!("{r}/bin/agy {AGY_WORD}"), "inject_delay_secs": 1, "ready_marker": "? for shortcuts", "prompt_marker": [">"],
            "clear_cmd": "/clear", "resume_arg": "--continue"});
        std::fs::write(rig.at("pack/agents.json"), json!({"gemini": agy}).to_string()).must("a file of the rig");
        // no list of lanes and no department's folder, as most users have it. The base has its record, as on every real machine; without it a job of the
        // daemon makes the base's folder after about 90 s, and a folder without a record is a lane nobody can read ("a lane without a record" below)
        rig.record("home/.local/state/cys/topology.json", json!({"entries": []}));
        rig
    }

    fn record(&self, at: &str, doc: Value) {
        std::fs::create_dir_all(self.at(at).parent().must("a folder of the rig")).must("a folder of the rig");
        std::fs::write(self.at(at), doc.to_string()).must("a file of the rig");
    }

    fn agy_file(&self, id: &str) -> PathBuf {
        self.at("home/.gemini/antigravity-cli/conversations").join(format!("{id}.db"))
    }

    /// A saved agy seat with the conversation `id` on record.
    fn agy_seat(&self, role: &str, id: Value) -> Value {
        json!({"role": role, "agent": "gemini", "agent_bin": self.at("bin/agy"), "cwd": self.at("work"), "title": role, "session_id": id,
            "claude_config_dir": self.at("claude-old"), "pack_reinject": null, "awakened_at": null, "launch_witness": null})
    }

    /// As soon as the agy start number `n` has begun, the base lane's record cannot be read any more. The answer: did it happen?
    fn lane_lost_at(&self, n: usize) -> std::thread::JoinHandle<bool> {
        let (began, base) = (self.at(&format!("starts/{n}/how")), self.at("home/.local/state/cys/topology.json"));
        std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(200);
            while !began.exists() && Instant::now() < end { // wallclock: guard
                std::thread::sleep(Duration::from_millis(100));
            }
            began.exists() && std::fs::write(base, "{torn").is_ok()
        })
    }

    /// The words of every agy start so far, in order.
    fn agy_starts(&self) -> Vec<Vec<String>> {
        let how = |n: u32| std::fs::read_to_string(self.at(&format!("starts/{n}/how"))).ok();
        (1..).map_while(how).map(|t| t.lines().skip(1).map(str::to_string).collect()).collect()
    }

    /// The conversation on the role's saved record.
    fn on_record(&self, role: &str) -> Value {
        let top = self.ask("system.topology", json!({}));
        top["saved"].as_array().into_iter().flatten().find(|e| e["role"] == role).map(|e| e["session_id"].clone()).unwrap_or_default()
    }
}

/// A7135 C, the whole way: a new agy seat starts without a resume word; after its first input the daemon knows its own conversation, and only
/// that one; the daemon crashes; `cys restore` starts the seat with exactly two more words, `--conversation` and the full id.
#[test]
fn a7135_c_an_agy_seat_comes_back_on_its_own_conversation() {
    let mut rig = Rig::with_agy("c-own");
    std::fs::write(rig.agy_file(AGY_TWO), "").must("a file of the rig");
    std::fs::write(rig.at("probe"), AGY_TWO).must("a file of the rig");
    rig.boot(json!([]), false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini"));
    assert_eq!(rig.agy_starts(), [[AGY_WORD]], "C, a new seat: not the plain start\n{out}");
    assert!(rig.at("starts/1/probe").exists(), "NOT MEASURED, the stand-in made no report past the status line script\n{out}");
    let own = AGY_FIRST;
    let end = Instant::now() + Duration::from_secs(60);
    let mut seen = Vec::new();
    while seen.last() != Some(&json!(own)) && Instant::now() < end { // wallclock: guard ends only a wait for a record that never comes
        let now = rig.on_record(ROLE);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(rig.agy_file(own).exists(), "NOT MEASURED, the stand-in got no input\n{out}\n{}", rig.logs());
    let alone = seen.last() == Some(&json!(own)) && seen.iter().all(|s| s.is_null() || *s == own); // null first, when the look comes before the report
    assert!(alone, "C: the record is not the seat's own conversation, alone: {seen:?}\n{out}\n{}", rig.logs());
    rig.crashes();
    rig.start_daemon(false, false);
    let out = rig.shell("cys restore");
    assert_eq!(rig.agy_starts()[1..], [[AGY_WORD, "--conversation", own]], "C: the seat did not come back on its own conversation\n{out}");
}

/// A7135 C: one of the proofs is missing = a new conversation, no resume word at all. The start and `cys status` say why, and how to open an old one
/// by hand. Two records of ONE role that name the same conversation are one seat (the daemon folds them when its window opens): it takes it up, once.
#[test]
fn a7135_c_without_a_checked_conversation_no_resume_word_is_used() {
    let one = json!(AGY_ONE);
    for (case, id, file) in [
        ("none", Value::Null, false), ("empty", json!(""), false), ("short", json!("a7135e2e"), true), ("no file", one.clone(), false),
        ("twice", one.clone(), true), ("twice in one role", one.clone(), true), ("twice in two lanes", one.clone(), true),
        ("a department but no list", one.clone(), true), ("a lane without a record", one.clone(), true), ("a record of another shape", one.clone(), true),
    ] {
        let mut rig = Rig::with_agy("c-none");
        if file {
            std::fs::write(rig.agy_file(id.as_str().unwrap_or("")), "").must("a file of the rig");
        }
        let seat = |role: &str| rig.agy_seat(role, id.clone());
        let mut seats = vec![seat(ROLE)];
        let lane = |rig: &Rig| rig.record("home/.cys/depts.json", json!({"depts": {"x": {"socket": rig.at("other/cys.sock")}}}));
        match case {
            "twice" => seats.push(seat("worker-2")),
            "twice in one role" => seats.push(seat(ROLE)),
            "twice in two lanes" => {
                rig.record("other/topology.json", json!({"schema_version": 1, "entries": [seat(ROLE)]}));
                lane(&rig);
            }
            "a department but no list" => std::fs::create_dir_all(rig.at("home/.cys/pack-dept-x")).must("a folder of the rig"),
            "a lane without a record" => {
                std::fs::create_dir_all(rig.at("other")).must("a folder of the rig");
                lane(&rig);
            }
            "a record of another shape" => rig.record("home/.local/state/cys/topology.json", json!({"rows": []})),
            _ => {}
        }
        let roles = if case == "twice" { vec![ROLE, "worker-2"] } else { vec![ROLE] };
        rig.boot(json!(seats), false);
        let out = rig.shell("cys restore");
        if case == "twice in one role" {
            assert_eq!(rig.agy_starts(), [[AGY_WORD, "--conversation", AGY_ONE]], "C, {case}: not its own conversation, once\n{out}");
            continue;
        }
        assert_eq!(rig.agy_starts(), vec![vec![AGY_WORD]; roles.len()], "C, {case}: a resume word was used\n{out}");
        let told = out.lines().filter(|l| l.contains("started new") && l.contains("agy --conversation")).count();
        assert!(id.as_str().unwrap_or("").is_empty() || told >= roles.len(), "C, {case}: a new conversation in silence\n{out}");
        let status = rig.shell("cys status");
        for role in roles {
            let line = status.lines().find(|l| l.contains(role) && l.contains("started new")).unwrap_or("");
            assert!(line.contains("agy --conversation") && (!file || case == "short" || line.contains(AGY_ONE)), "C, {case}: `cys status` does not say it: [{line}]\n{status}");
        }
    }
}

/// A7135 C: another start is taking the conversation up (its claim is held): this one starts new. A claim nobody holds any more does not count.
#[test]
fn a7135_c_a_conversation_another_start_takes_up_is_not_opened_twice() {
    let mut rig = Rig::with_agy("c-claim");
    for id in [AGY_ONE, AGY_TWO] {
        std::fs::write(rig.agy_file(id), "").must("a file of the rig");
    }
    std::fs::create_dir_all(rig.at("home/.cys/agy-claims")).must("a folder of the rig");
    let claim = |id: &str| std::fs::File::create(rig.at("home/.cys/agy-claims").join(id)).must("a file of the rig");
    let held = claim(AGY_ONE);
    held.try_lock().must("the claim of another start");
    drop(claim(AGY_TWO));
    rig.boot(json!([rig.agy_seat(ROLE, json!(AGY_ONE)), rig.agy_seat("worker-2", json!(AGY_TWO))]), false);
    let out = rig.shell("cys restore");
    assert_eq!(rig.agy_starts(), [vec![AGY_WORD], vec![AGY_WORD, "--conversation", AGY_TWO]], "C, a held claim and one that is left over\n{out}");
    drop(held);
}

/// A7135 C: a conversation given by hand is taken only when the seat's own record names it. Otherwise nothing starts, and it is said.
#[test]
fn a7135_c_a_conversation_given_by_hand_needs_the_seats_own_record() {
    let mut rig = Rig::with_agy("c-hand");
    for id in [AGY_ONE, AGY_TWO] {
        std::fs::write(rig.agy_file(id), "").must("a file of the rig");
    }
    rig.boot(json!([rig.agy_seat(ROLE, json!(AGY_ONE))]), false);
    let start = |id: &str| rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini --resolve-hold --config-dir '{}' --session {id}", rig.at("claude-old").display()));
    let out = start(AGY_TWO);
    assert!(rig.agy_starts().is_empty(), "C, by hand: a conversation that is on no record of the seat was opened\n{out}");
    assert!(out.contains("exit status: 2") && out.lines().any(|l| l.contains(AGY_TWO) && l.contains("not started")), "C, by hand: the refusal is not said\n{out}");
    let out = start(AGY_ONE);
    assert_eq!(rig.agy_starts(), [[AGY_WORD, "--conversation", AGY_ONE]], "C, by hand: the seat's own conversation is refused\n{out}");
}

/// A7135 C: the first start is over, its window stands and has not named its conversation yet: a second start by hand does not take it up. Once agy
/// has ended there, the seat's next start comes back on it, although the old window still has the role.
#[test]
fn a7135_c_a_window_that_has_not_reported_yet_keeps_its_conversation() {
    let mut rig = Rig::with_agy("c-window");
    std::fs::write(rig.agy_file(AGY_ONE), "").must("a file of the rig");
    std::fs::write(rig.at("quiet"), "").must("a file of the rig");
    rig.record("home/.cys/depts.json", json!({"depts": {}}));
    rig.record("home/.local/state/cys/topology.json", json!({"entries": []}));
    rig.boot(json!([rig.agy_seat(ROLE, json!(AGY_ONE))]), false);
    let by_hand = |folder: &str| {
        std::fs::create_dir_all(rig.at(folder)).must("a folder of the rig");
        let (login, cwd) = (rig.at("claude-old"), rig.at(folder));
        rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini --resolve-hold --session {AGY_ONE} --config-dir '{}' --cwd '{}'", login.display(), cwd.display()))
    };
    let own = vec![AGY_WORD, "--conversation", AGY_ONE];
    let out = by_hand("one");
    assert_eq!(rig.agy_starts(), [own.clone()], "NOT MEASURED, the first start\n{out}");
    assert!(!rig.at("starts/1/line").exists(), "NOT MEASURED, it has reported already\n{out}");
    let out = by_hand("two"); // another folder: else the daemon answers with the first window
    assert_eq!(rig.agy_starts(), [own.clone()], "C: one conversation in two windows\n{out}");
    assert!(out.contains("exit status: 2") && out.lines().any(|l| l.contains(AGY_ONE) && l.contains("not started")), "C: the refusal is not said\n{out}");
    std::fs::remove_file(rig.at("quiet")).must("a file of the rig");
    let live = |key: &str| rig.ask("system.topology", json!({}))["live"][0][key].clone();
    rig.until("the window has named its conversation", 60, || live("session_id") == AGY_ONE);
    std::fs::write(rig.at("stop-1"), "").must("a file of the rig");
    rig.until("the daemon sees that agy has ended there", 60, || live("agent_ended") == true && live("seat") == "empty");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini"));
    assert_eq!(rig.agy_starts(), [own.clone(), own], "C: the seat's next start did not come back on its conversation\n{out}");
}

/// A7135 C: the daemon's own restore, and another lane's record cannot be read any more while agy is starting. The seat is held all the same: phoenix opens
/// no empty conversation over it, neither with its retries nor as its last resort, and the record keeps the conversation.
#[test]
fn a7135_c_a_restore_opens_no_empty_conversation_when_a_lane_cannot_be_read_meanwhile() {
    let mut rig = Rig::with_agy("c-lane");
    std::fs::write(rig.agy_file(AGY_ONE), "").must("a file of the rig");
    std::fs::write(rig.at("fail"), "").must("a file of the rig");
    rig.save(json!([rig.agy_seat(ROLE, json!(AGY_ONE))]));
    let lost = rig.lane_lost_at(1);
    rig.start_daemon(false, true);
    rig.until("the daemon's own restore is over", 480, || std::fs::read_to_string(rig.at("daemon.log")).unwrap_or_default().contains("auto-restore finished"));
    assert!(lost.join().must("the other lane"), "NOT MEASURED, the restore started no agy\n{}", rig.logs());
    let (starts, log) = (rig.agy_starts(), std::fs::read_to_string(rig.at("state/phoenix-restore.log")).unwrap_or_default());
    assert!(starts.iter().all(|s| *s == [AGY_WORD, "--conversation", AGY_ONE]), "C, restore: another conversation was opened: {starts:?}\n{log}");
    assert!(log.contains(&format!("\"{ROLE}\": \"held\"")), "C, restore: phoenix does not list the seat as held\n{log}");
    assert_eq!(rig.on_record(ROLE), AGY_ONE, "C, restore: the record lost the conversation\n{log}");
}

/// A7135 C: the seat's own empty window is there, and its checked conversation does not start in it: held, and no new one in a second window.
#[test]
fn a7135_c_a_conversation_that_does_not_start_in_the_seats_own_window_is_held() {
    let mut rig = Rig::with_agy("c-seat");
    std::fs::write(rig.agy_file(AGY_ONE), "").must("a file of the rig");
    std::fs::write(rig.at("fail"), "").must("a file of the rig");
    rig.boot(json!([rig.agy_seat(ROLE, json!(AGY_ONE))]), false);
    rig.ask("surface.create", json!({"role": ROLE, "cwd": rig.at("work")}));
    rig.until("the daemon sees the empty window", 60, || rig.ask("system.topology", json!({}))["live"][0]["seat"] == "empty");
    let lost = rig.lane_lost_at(1);
    let out = rig.shell("cys restore");
    let starts = rig.agy_starts();
    assert!(lost.join().must("the other lane") && !starts.is_empty() && out.contains("surface:"), "NOT MEASURED, no start in the window\n{out}\n{}", rig.logs());
    assert!(starts.iter().all(|s| *s == [AGY_WORD, "--conversation", AGY_ONE]), "C, held: another conversation was opened: {starts:?}\n{out}");
    assert!(out.lines().any(|l| l.contains(ROLE) && l.contains("hold") && l.contains(AGY_ONE)), "C, held: not told as held\n{out}");
}

/// A7135: a program that lives and says nothing, under a name the daemon does not know, is not a failed start: its window stays, held, nothing is started
/// beside it. When it has ended, its dead window blocks nothing: a start by hand takes up the seat's own conversation.
#[test]
fn a7135_c_a_silent_program_stays_held_and_its_dead_window_blocks_nothing() {
    let mut rig = Rig::with_agy("c-silent");
    std::fs::write(rig.agy_file(AGY_ONE), "").must("a file of the rig");
    std::fs::write(rig.at("mute-1"), "").must("a file of the rig");
    rig.boot(json!([rig.agy_seat(ROLE, json!(AGY_ONE))]), false);
    let start = format!("cys launch-agent --role {ROLE} --agent gemini");
    let out = rig.shell(&start);
    let row = || rig.ask("surface.list", json!({}))["surfaces"].as_array().into_iter().flatten().find(|s| s["role"] == ROLE).cloned().unwrap_or_default();
    assert_eq!(rig.agy_starts(), [[AGY_WORD, "--conversation", AGY_ONE]], "NOT MEASURED, the silent program is not the first start\n{out}");
    assert!(out.contains("exit status: 78") && row()["seat"] == "occupied", "C, silent: a living program was taken for a failed start: {}\n{out}", row());
    assert!(row()["agent_alive"].is_null(), "NOT MEASURED, the daemon knows the silent program: {}", row());
    std::fs::write(rig.at("stop-1"), "").must("a file of the rig");
    rig.until("the daemon sees the window empty", 60, || row()["seat"] == "empty");
    rig.older(row()["surface_id"].as_u64().must("the window"), 122.0); // for 120 s the same launch gets the same window back and types nothing (A4929)
    let out = rig.shell(&start);
    assert_eq!(rig.agy_starts()[1..], [[AGY_WORD, "--conversation", AGY_ONE]], "C, silent, then dead: another conversation was opened\n{out}");
}

/// A7135 C: a report never takes a conversation from another record, not even one of a seat that is not running. Both records stay, one line in the log.
#[test]
fn a7135_c_a_report_never_takes_a_conversation_from_another_record() {
    let mut rig = Rig::with_agy("c-taken");
    std::fs::write(rig.agy_file(AGY_ONE), "").must("a file of the rig");
    std::fs::write(rig.at("say"), AGY_ONE).must("a file of the rig");
    rig.boot(json!([rig.agy_seat("worker-2", json!(AGY_ONE))]), false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini"));
    let reports = || std::fs::read_to_string(rig.at("starts/1/line")).unwrap_or_default().lines().count();
    rig.until("four reports of the stand-in", 60, || reports() >= 4);
    assert_eq!((rig.on_record("worker-2"), rig.on_record(ROLE)), (json!(AGY_ONE), Value::Null), "C: a report moved a conversation between two records\n{out}");
    let log = std::fs::read_to_string(rig.at("daemon.log")).unwrap_or_default();
    assert_eq!(log.lines().filter(|l| l.contains(AGY_ONE) && l.contains("refused")).count(), 1, "C: not one line in the log\n{log}");
}

/// A7135 C: a report that was begun before the last one and comes through after it changes nothing: the seat went on in another conversation.
#[test]
fn a7135_c_a_late_report_never_replaces_a_newer_one() {
    let mut rig = Rig::with_agy("c-late");
    std::fs::write(rig.agy_file(AGY_TWO), "").must("a file of the rig");
    let socket = rig.at("state/cys.sock").display().to_string();
    std::fs::create_dir_all(rig.at("late-hooks")).must("a folder of the rig");
    std::fs::write(rig.at("late-hooks/cys-agy-statusline.sh"), format!("/usr/bin/nc -U '{socket}'\n:\n")).must("a file of the rig");
    rig.boot(json!([]), false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini"));
    rig.until("the seat's first conversation is on record", 60, || rig.on_record(ROLE) == AGY_FIRST);
    std::fs::write(rig.at("late"), "").must("a file of the rig");
    rig.until("the late report has begun", 30, || !pids(&["-f", &format!("nc -U {socket}")]).is_empty());
    std::fs::write(rig.at("say"), AGY_TWO).must("a file of the rig");
    rig.until("the seat's second conversation is on record", 60, || rig.on_record(ROLE) == AGY_TWO);
    std::fs::write(rig.at("late-go"), "").must("a file of the rig");
    let said = || std::fs::read_to_string(rig.at("late-said")).unwrap_or_default();
    rig.until("the daemon answers the late report", 30, || said().contains("\"ok\""));
    assert!(said().contains("\"ok\":true"), "NOT MEASURED, the late report was not taken: {}\n{out}", said());
    assert_eq!(rig.on_record(ROLE), json!(AGY_TWO), "C: an older report replaced a newer one\n{out}");
}

/// A7135 C: the other lanes' records could not be read when the seat named its conversation: not recorded, and looked at again a minute later.
#[test]
fn a7135_c_records_that_could_not_be_read_are_looked_at_again() {
    let mut rig = Rig::with_agy("c-again");
    rig.record("home/.cys/depts.json", json!({"depts": {}}));
    rig.record("home/.local/state/cys/topology.json", json!({"rows": []}));
    rig.boot(json!([]), false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini"));
    let refused = || std::fs::read_to_string(rig.at("daemon.log")).unwrap_or_default().lines().filter(|l| l.contains(AGY_FIRST) && l.contains("refused")).count();
    rig.until("the refusal", 60, || refused() > 0);
    assert_eq!(rig.on_record(ROLE), Value::Null, "C: recorded although nobody could say whose it is\n{out}");
    rig.record("home/.local/state/cys/topology.json", json!({"entries": []}));
    let end = Instant::now() + Duration::from_secs(130);
    while rig.on_record(ROLE) != AGY_FIRST && Instant::now() < end { // wallclock: guard, two of the reporter's own minutes
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!((rig.on_record(ROLE), refused()), (json!(AGY_FIRST), 1), "C: refused for good, or not said once\n{out}");
}

/// A7135 C: two agy seats restored together get two different conversations, each its own.
#[test]
fn a7135_c_two_agy_seats_restored_together_get_their_two_conversations() {
    let mut rig = Rig::with_agy("c-two");
    for id in [AGY_ONE, AGY_TWO] {
        std::fs::write(rig.agy_file(id), "").must("a file of the rig");
    }
    rig.boot(json!([rig.agy_seat(ROLE, json!(AGY_ONE)), rig.agy_seat("worker-2", json!(AGY_TWO))]), false);
    let out = rig.shell("cys restore");
    assert_eq!(rig.agy_starts(), [[AGY_WORD, "--conversation", AGY_ONE], [AGY_WORD, "--conversation", AGY_TWO]], "C, two seats\n{out}");
}

/// A7135 C: a checked conversation that does not start. The daemon's own restore, with its retries and its last resort, and a start by hand open
/// no other conversation; the seat is held, and `cys status` names it, its conversation and the command.
#[test]
fn a7135_c_an_agy_seat_whose_conversation_does_not_start_is_held() {
    let mut rig = Rig::with_agy("c-held");
    std::fs::write(rig.agy_file(AGY_ONE), "").must("a file of the rig");
    std::fs::write(rig.at("fail"), "").must("a file of the rig");
    rig.save(json!([rig.agy_seat(ROLE, json!(AGY_ONE))]));
    rig.start_daemon(false, true);
    rig.until("the daemon's own restore is over", 240, || std::fs::read_to_string(rig.at("daemon.log")).unwrap_or_default().contains("auto-restore finished"));
    let lost = rig.lane_lost_at(rig.agy_starts().len() + 1); // what was proven when the start began still counts
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent gemini"));
    assert!(lost.join().must("the other lane"), "NOT MEASURED, the start by hand did not begin\n{out}");
    let starts = rig.agy_starts();
    assert!(starts.len() >= 2, "NOT MEASURED, {} starts: one by the restore and one by hand are due\n{out}\n{}", starts.len(), rig.logs());
    assert!(starts.iter().all(|s| *s == [AGY_WORD, "--conversation", AGY_ONE]), "C, held: another conversation was opened: {starts:?}\n{out}");
    assert!(out.contains("exit status: 92") && out.lines().any(|l| l.contains("hold") && l.contains(AGY_ONE)), "C, held: not told as held\n{out}");
    let status = rig.shell("cys status");
    let line = status.lines().find(|l| l.contains(ROLE) && l.contains(AGY_ONE) && l.contains("cys launch-agent"));
    assert!(line.is_some_and(|l| l.contains("held")), "C, held: `cys status` does not name the seat, its conversation and the command\n{status}");
}

/// Row 10, the other side: a program that lives and says nothing, under a name the daemon does not know, is not a failed start. Its window stays,
/// held, and no second start comes beside it.
#[test]
fn a5816_row10_a_silent_program_stays_held() {
    let mut rig = Rig::new("row10c");
    rig.boot(rig.saved(None), false);
    std::fs::write(rig.at("mute-1"), "").must("a file of the rig");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    let list = rig.ask("surface.list", json!({}));
    let row = list["surfaces"].as_array().into_iter().flatten().find(|s| s["role"] == ROLE).cloned().unwrap_or_default();
    assert!(rig.at("starts/1/how").exists() && row["agent_alive"].is_null(), "NOT MEASURED, the silent program did not start or the daemon knows it: {row}\n{out}");
    assert!(out.contains("exit status: 78") && row["seat"] == "occupied", "row 10: a living program was taken for a failed start: {row}\n{out}");
    assert!(!rig.at("starts/2").exists(), "row 10: a second start beside a living program\n{out}");
}

/// Row 10, a slow machine: the shell of the window is still in its start file when the wait of the launch ends. The start line is typed, not run:
/// that is no failed start. When the shell comes up late, that one start runs, and no second one stands beside it.
#[test]
fn a5816_row10_a_prompt_that_comes_late_is_no_failed_start() {
    let mut rig = Rig::new("row10d");
    rig.boot(rig.saved(None), false);
    std::fs::write(rig.at("slow"), "").must("a file of the rig");
    // Only words of the shell itself: a child process would show the window as occupied. The start file takes the typed line and shows it between two equal
    // lines of its own, as it stands when the first of them comes before the typing; then it goes on, and runs the line at last, as the late shell does.
    let wait = format!("exec 9<>'{0}/late'\nIFS= read -r line\necho loading\necho \"$line\"\nwhile [ -e '{0}/slow' ]; do echo loading; read -t 2 x <&9; done\neval \"$line\"\n", rig.root.display());
    assert_eq!(make_fifo(&rig.at("late")), Some(0), "a pipe of the rig");
    std::fs::write(rig.at("home/.profile"), wait).must("a file of the rig");
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
    let list = rig.ask("surface.list", json!({}));
    let row = list["surfaces"].as_array().into_iter().flatten().find(|s| s["role"] == ROLE).cloned().unwrap_or_default();
    assert!(!rig.at("starts/1").exists(), "NOT MEASURED, the shell was not slow\n{out}");
    assert!(out.contains("exit status: 78") && row["seat"] == "empty", "row 10: a start line that was not run yet was taken for a failed start: {row}\n{out}");
    std::fs::remove_file(rig.at("slow")).must("the shell goes on");
    let until = Instant::now() + Duration::from_secs(60);
    while !rig.at("starts/1/how").exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_secs(5));
    assert!(rig.at("starts/1/how").exists() && !rig.at("starts/2").exists(), "row 10: not exactly one start after the late prompt\n{out}");
}

/// Row 9: a team start, no pane for the role. The first role of the team is the CSO.
#[test]
fn a5816_row9_a_team_start_brings_the_whole_seat_back() {
    let mut rig = Rig::new("row9");
    let saved = rig.saved_as("cso", None);
    rig.boot(saved, false);
    let out = rig.shell("cys boot");
    rig.came_back(1, "row 9 the team start", &out);
}

/// Row 8: a team start over a dead Claude in a living pane. Its recovery fails (start 2), the pane is taken back, then comes a new start.
#[test]
fn a5816_row8_a_team_start_after_a_failed_recovery_brings_the_whole_seat_back() {
    let mut rig = Rig::new("row8");
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/bin");
    assert!(Command::new("/bin/cp").arg("-cR").arg(&scripts).arg(rig.at("pack/bin")).status().must("the pack's scripts").success(), "NOT MEASURED, the pack's scripts");
    rig.boot(json!([]), false);
    let sid = rig.typed_by_hand_as("cso");
    rig.ends(1, sid);
    rig.older(sid, 62.0); // a team start holds a seat of 60 s or less: it may still be starting (945b5aa7b)
    std::fs::write(rig.at("fail-2"), "").must("a file of the rig");
    let out = rig.in_the_heads_window("cys boot"); // it ends the shell of the old window
    assert!(rig.at("starts/2/how").exists() && !rig.at("starts/2/up").exists(), "NOT MEASURED, the recovery did not fail as planted\n{out}");
    rig.came_back(3, "row 8 the team start after a failed recovery", &out);
}

/// Row 15: the last resort starts empty on purpose (`--fresh`). The window, the head's list and the command's own output say so in one line,
/// and the command in that line, run exactly as printed, brings the conversation back.
#[test]
fn a5816_row15_an_empty_start_says_so_and_its_command_brings_the_seat_back() {
    let mut rig = Rig::new("row15");
    let saved = rig.saved(None);
    rig.boot(saved, false);
    let out = rig.shell(&format!("cys launch-agent --role {ROLE} --agent claude --fresh"));
    assert!(rig.at("starts/1/up").exists(), "row 15: there is no empty start on purpose\n{out}");
    let how = std::fs::read_to_string(rig.at("starts/1/how")).must("the recorded start");
    assert!(!how.contains(NEW), "row 15: `--fresh` took the old conversation\n{how}");
    let rows = rig.ask("surface.list", json!({}));
    let sid = rows["surfaces"].as_array().into_iter().flatten().find(|s| s["role"] == ROLE).and_then(|s| s["surface_id"].as_u64()).must("the seat's pane");
    let window = rig.ask("surface.read_text", json!({"surface_id": sid})).to_string();
    let head = rig.ask("feed.list", json!({})).to_string();
    let flat = |s: &str| s.replace("\\n", "").split_whitespace().collect::<String>(); // a pane breaks a long line
    for (place, text) in [("its own output", &out), ("the window", &window), ("the head's list", &head)] {
        assert!(flat(text).contains("startedempty") && flat(text).contains(NEW), "row 15: {place} does not say that the seat was started empty\n{text}");
    }
    let line = out.lines().find(|l| l.contains("started empty")).must("the line");
    let again = rig.shell(line.split_once("this brings it back: ").must("its command").1);
    rig.came_back(2, "row 15 the printed command", &again);
}

/// The rig itself (gemini M1): a stand-in whose stop file and folder are gone ends by itself, with a closed and with an open input.
#[test]
fn rig_a_stand_in_ends_when_its_folder_is_gone() {
    for (tag, open) in [("gone-eof", false), ("gone-open", true)] {
        let rig = Rig::new(tag);
        let mut start = rig.sandboxed(&rig.at("bin/claude"));
        start.stdin(if open { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = start.spawn().unwrap_or_else(|e| panic!("NOT MEASURED, the stand-in: {e}"));
        rig.until("the stand-in is up", 30, || rig.at("starts/1/up").exists());
        let _ = std::fs::remove_dir_all(&rig.root); // the race: the folder goes before the stand-in looks for its stop file
        let end = Instant::now() + Duration::from_secs(10);
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < end { // wallclock: guard 10 s against one look per second
            std::thread::sleep(Duration::from_millis(50));
        }
        let ended = !matches!(child.try_wait(), Ok(None));
        let _ = (child.kill(), child.wait());
        assert!(ended, "RIG: the stand-in outlives its folder ({tag})");
    }
}

/// The rig itself (head 712): its end leaves nothing running, also a pane's shell that ignores the hang-up and names no folder.
#[test]
fn rig_the_end_leaves_nothing_running() {
    let mut rig = Rig::new("end");
    let line = format!("trap '' HUP; '{0}/bin/claude' & /bin/sh -c 'trap \"\" HUP TERM; while :; do sleep 1; done' & echo $! > '{0}/shell.pid'; wait", rig.root.display());
    let daemon = rig.sandboxed(Path::new("/bin/sh")).arg("-c").arg(line).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    rig.daemon = Some(daemon.unwrap_or_else(|e| panic!("NOT MEASURED, in the daemon's place: {e}")));
    rig.until("the stand-in is up", 30, || rig.at("starts/1/up").exists() && std::fs::read_to_string(rig.at("shell.pid")).is_ok_and(|p| p.ends_with('\n')));
    let shell = std::fs::read_to_string(rig.at("shell.pid")).unwrap_or_default().trim().to_string();
    let lives = |pid: &str| Command::new("/bin/kill").args(["-0", pid]).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    assert!(lives(&shell), "NOT MEASURED, the shell was not there before the end");
    drop(rig);
    let left = lives(&shell);
    let _ = Command::new("/bin/kill").args(["-KILL", &shell]).stderr(Stdio::null()).status();
    assert!(!left, "RIG: the shell of a pane outlives the rig");
}

/// What the real Claude does with typed text, as measured on 12-20 (A5989 case-0901, A5816 rules/): the prompt stands before its start hooks
/// begin; text typed BEFORE they begin is lost, text typed WHILE they run is kept and taken at their end; the first input makes the conversation
/// file. Here the hooks begin 7 s after the prompt. `deaf` = takes nothing at all. Reads the terminal raw: a bracketed paste, then Return.
const EAR: &str = r#"use strict; use warnings; use POSIX ':sys_wait_h'; $| = 1;
my ($r, $n, $file) = @ARGV; my $d = "$r/starts/$n"; my ($t0, $buf, $pastes, $last) = (time, '', 0, time); my ($begun, $ended, %kid);
sub mark { open(my $h, '>', "$d/$_[0]") or die; print $h $_[1]; close $h }
while (!-e "$r/stop-$n" && -d $d && time - $t0 < 900) {
  my $in = ''; vec($in, 0, 1) = 1;
  if (select($in, undef, undef, 0.2) > 0) { my $got = sysread(STDIN, my $x, 65536); last unless $got; $last = time; $pastes += () = $x =~ /\e\[200~/g; mark('pastes', $pastes); $buf .= $x if $begun }
  if (!$begun && time - $t0 >= 7) { $begun = 1; for my $s ('session-start.sh', 'slow.sh') { my $p = fork(); if (!$p) { open(STDIN, '<', '/dev/null'); open(STDOUT, '>', "$d/$s.out"); open(STDERR, '>&', \*STDOUT); exec('/bin/sh', '-c', "sh $r/hooks/$s '$file'") } $kid{$p} = 1 } }
  while ((my $p = waitpid(-1, WNOHANG)) > 0) { delete $kid{$p} }
  if ($begun && !%kid && !$ended) { $ended = 1; $last = time }
  while ($ended && !-e "$r/deaf" && $buf =~ s/\e\[200~(.*?)\e\[201~\r//s) { my $t = $1; $t =~ s/([\\"])/\\$1/g; $t =~ s/([\x00-\x1f])/sprintf('\\u%04x', ord $1)/ge;
    open(my $h, '>>', $file) or die; print $h qq({"type":"user","message":{"role":"user","content":"<pasted_content id=\\"e2e\\">\\n$t\\n</pasted_content>"}}\n); close $h }
  mark('quiet', '') if $ended && time - $last >= 3;
}
"#;

impl Rig {
    /// The seat's Claude from now on: `EAR` behind the stand-in's name, its two start hooks in the login folder's settings; the second sleeps `secs`.
    fn measured_claude(&self, secs: u32, deaf: bool) {
        let r = self.root.to_string_lossy().into_owned();
        let claude = r#"#!/bin/sh
R='@R@'; n=1
while [ -e "$R/starts/$n" ]; do n=$((n+1)); done
mkdir "$R/starts/$n"
stty raw -echo
printf '\r\n Claude Code v2.1.300\r\n\r\n❯ \r\n'
/usr/bin/perl "$R/hooks/ear.pl" "$R" "$n" "$CLAUDE_CONFIG_DIR/projects/@P@/00000000-0000-4000-8000-00000000000$n.jsonl" 2> "$R/starts/$n/ear.err"
echo "rc=$?" >> "$R/starts/$n/ear.err"
stty sane
"#;
        std::fs::write(self.at("bin/claude"), claude.replace("@R@", &r).replace("@P@", &self.project)).must("a file of the rig");
        std::fs::write(self.at("hooks/ear.pl"), EAR).must("a file of the rig");
        std::fs::write(self.at("hooks/slow.sh"), format!("sleep {secs}\n")).must("a file of the rig");
        let hooks: Vec<Value> = ["session-start.sh", "slow.sh"].iter().map(|s| json!({"type": "command", "command": format!("sh {r}/hooks/{s}")})).collect();
        std::fs::write(self.at("claude-old/settings.json"), json!({"hooks": {"SessionStart": [{"hooks": hooks}]}}).to_string()).must("a file of the rig");
        if deaf {
            std::fs::write(self.at("deaf"), "").must("a file of the rig");
        }
    }

    /// A plain start of the seat. Returns the command's exit and output, how often its conversation file holds the rules, and how many pastes were typed.
    fn rules_after_a_start(&self) -> (String, usize, String) {
        let out = self.shell(&format!("cys launch-agent --role {ROLE} --agent claude"));
        self.until("the start hooks ended and no more input came", 90, || self.at("starts/1/quiet").exists());
        let register = std::fs::read_to_string(self.at("starts/1/session-start.sh.out")).unwrap_or_default();
        assert!(register.contains("rc=0"), "NOT MEASURED, the stand-in could not register\n{register}\n{}", self.logs());
        let text = std::fs::read_to_string(self.transcript("claude-old", "00000000-0000-4000-8000-000000000001")).unwrap_or_default();
        let held = text.lines().filter(|l| l.contains("\"type\":\"user\"") && l.contains("E2E-DIRECTIVE")).count();
        (out, held, std::fs::read_to_string(self.at("starts/1/pastes")).unwrap_or_default())
    }
}

/// A6065 (SERIOUS): a new seat's rules stand in its conversation exactly once, also when its start hooks begin after the prompt and take 6 s.
#[test]
fn a6065_the_rules_of_a_new_seat_stand_in_its_conversation_once() {
    let mut rig = Rig::new("rules");
    rig.measured_claude(6, false);
    rig.boot(json!([]), false);
    let (out, held, pastes) = rig.rules_after_a_start();
    assert_eq!(held, 1, "A6065: the conversation file holds the rules {held} times, typed {pastes} times\n{out}\n{}", rig.logs());
    assert!(out.contains("exit status: 0"), "A6065: the rules arrived, the start ended otherwise\n{out}");
}

/// A6065: rules that never came in are no success - a result of its own, the pane stays, nothing is typed twice.
#[test]
fn a6065_rules_that_never_came_in_are_a_result_of_their_own() {
    let mut rig = Rig::new("deaf");
    rig.measured_claude(6, true);
    rig.boot(json!([]), false);
    let (out, held, pastes) = rig.rules_after_a_start();
    assert_eq!((held, pastes.as_str()), (0, "1"), "NOT MEASURED, the stand-in is not deaf or was typed at {pastes} times\n{out}");
    assert!(out.contains("exit status: 100") && out.contains("RULES NOT DELIVERED"), "A6065: rules that never came in ended the start as a success\n{out}");
    let rows = rig.ask("surface.list", json!({}));
    assert!(rows["surfaces"].as_array().into_iter().flatten().any(|s| s["role"] == ROLE && s["exited"] == false), "A6065: the pane is gone\n{out}");
}

/// A6065: hooks that outlast the wait are no false alarm: the rules are typed while they run, the start says so, and they stand there once.
#[test]
fn a6065_hooks_that_outlast_the_wait_are_no_false_alarm() {
    let mut rig = Rig::new("long");
    rig.measured_claude(45, false);
    rig.boot(json!([]), false);
    let (out, held, pastes) = rig.rules_after_a_start();
    assert_eq!(held, 1, "A6065: the conversation file holds the rules {held} times, typed {pastes} times\n{out}\n{}", rig.logs());
    assert!(out.contains("exit status: 0") && !out.contains("RULES NOT DELIVERED"), "A6065: a false alarm\n{out}");
}

/// UPDATE4-2 (CEO A6172), dept-5's overseers: two records of one role, the working seat's and, inside the pack, the one of a seat that is
/// written to but has not answered for two days. In either order `cys restore` brings the working one back, starts nothing else, names the other
/// with its conversation, keeps it on record, and does not say afterwards that the seat started empty.
#[test]
fn update4_w2_of_two_records_the_seat_that_answered_last_comes_back_and_the_other_is_kept() {
    for back in [false, true] {
        let mut rig = Rig::new(if back { "u4b" } else { "u4a" });
        let said = |kind: &str, at: &str| json!({"type": kind, "timestamp": at, "message": {"content": "x"}}).to_string() + "\n";
        std::fs::write(rig.transcript("claude-new", NEW), said("assistant", "2026-12-20T11:00:00.000Z")).must("a file of the rig");
        let round = rig.at("pack/round");
        let silent = rig.at("claude-old/projects").join(cys::claude_project_component(&round.to_string_lossy())).join(format!("{OLD}.jsonl"));
        std::fs::create_dir_all(silent.parent().must("a folder of the rig")).must("a folder of the rig");
        std::fs::write(&silent, said("assistant", "2026-12-18T09:30:44.000Z") + &said("user", "2026-12-20T12:00:00.000Z")).must("a file of the rig");
        let mut two = vec![rig.saved(Some(NEW))[0].clone(), rig.saved(Some(OLD))[0].clone()];
        (two[1]["cwd"], two[1]["launch_witness"]) = (json!(round), Value::Null);
        if back {
            two.reverse();
        }
        rig.boot(json!(two), false);
        let out = rig.shell("cys restore");
        let way = format!("UPDATE4, two records, reversed {back}");
        rig.came_back(1, &way, &out);
        assert!(!rig.at("starts/2").exists(), "{way}: a second start\n{out}");
        let named = out.lines().any(|l| l.contains("second record of this role") && l.contains(OLD));
        assert!(named, "{way}: the other record is not named\n{out}");
        let row = || rig.ask("system.topology", json!({}))["saved"].as_array().into_iter().flatten().find(|e| e["role"] == ROLE).cloned().unwrap_or_default();
        // Cause (round/_evidence/UPDATE4/runs/u4p2-e2e-CAUSE-725.md, head 722 way 1): the row is saved once at the startup register, before the pin, and not again, so wait on what a restore resumes from it.
        rig.until("the seat's conversation is on record", 60, || cys::restore_resume_target(&row()).0.as_deref() == Some(NEW));
        assert_eq!(row()["older"]["session_id"], json!(OLD), "{way}: the other record is not kept: {}", row());
        let now = rig.shell("cys restore; cys status");
        assert!(!(out.clone() + &now).contains("started empty"), "{way}: the seat that came back is told as started empty\n{out}\n{now}");
    }
}

/// Read at the START LINE of the stand-in, never at a value in memory.
impl Rig {
    /// Start number `n` within `secs`: its login folder and the conversation it was told to take up. None = there was no such start.
    fn start_line(&self, n: u32, secs: u64) -> Option<(PathBuf, Option<String>)> {
        let end = Instant::now() + Duration::from_secs(secs);
        while !self.at(&format!("starts/{n}/up")).exists() && Instant::now() < end { // wallclock: guard, "no start" is the answer then
            std::thread::sleep(Duration::from_millis(200));
        }
        let how = std::fs::read_to_string(self.at(&format!("starts/{n}/how"))).ok()?;
        let lines: Vec<&str> = how.lines().collect();
        Some((PathBuf::from(lines.get(1)?), lines[2..].windows(2).find(|w| w[0] == "--resume").map(|w| w[1].to_string())))
    }

    /// The seat's window: (its number, its pin, the conversation of its witness).
    fn records(&self) -> (u64, Option<String>, Option<String>) {
        let (top, list) = (self.ask("system.topology", json!({})), self.ask("surface.list", json!({})));
        let of = |v: &Value| v.as_array().into_iter().flatten().find(|s| s["role"] == ROLE).cloned().unwrap_or_default();
        let (live, row) = (of(&top["live"]), of(&list["surfaces"]));
        let text = |v: &Value| v.as_str().map(str::to_string);
        (row["surface_id"].as_u64().unwrap_or_default(), text(&live["session_id"]), text(&row["launch_witness"]["session_id"]))
    }

    /// The seat runs on `claude-new` in the conversation NEW, brought up by cys, and the daemon has its pin (and its witness, unless the rig has the file `no-witness`).
    fn up_on_new(&mut self, recovers: bool) -> u64 {
        let witness = !self.at("no-witness").exists();
        self.boot(self.saved(None), recovers);
        let out = self.shell("cys restore");
        assert_eq!(self.start_line(1, 60), Some((self.at("claude-new"), Some(NEW.into()))), "NOT MEASURED, the first start\n{out}");
        self.until("the daemon has the seat's records", 60, || self.records().1.as_deref() == Some(NEW) && self.records().2.is_some() == witness);
        self.until("the daemon sees the Claude", 60, || {
            self.ask("surface.list", json!({}))["surfaces"].as_array().into_iter().flatten().any(|s| s["role"] == ROLE && s["agent_alive"] == true)
        });
        self.records().0
    }
}

/// F3 (ROW64-tip-codex.md). A Claude that crashes in a living pane, no login involved: the daemon's own recovery. Its pin is known, a witness is not. It comes back in its
/// conversation; when the file of it is gone it starts new, and `cys status` says so.
#[test]
fn loginpair_a_crashed_seat_with_a_pin_and_no_witness_keeps_its_conversation() {
    for (tag, there) in [("lp-crash", true), ("lp-gone", false)] {
        let mut rig = Rig::new(tag);
        std::fs::write(rig.at("no-witness"), "").must("a file of the rig");
        rig.up_on_new(true);
        if !there {
            std::fs::remove_file(rig.transcript("claude-new", NEW)).must("the conversation file goes");
        }
        std::fs::write(rig.at("stop-1"), "").must("a file of the rig");
        let want = (rig.at("claude-new"), there.then(|| NEW.to_string()));
        assert_eq!(rig.start_line(2, 120), Some(want), "file there {there}: (login folder, conversation) after the crash\n{}", rig.logs());
        let said = || rig.shell("cys status").contains("old conversation not found");
        if !there {
            rig.until_or("`cys status` says that the seat started new", 60, said);
        } else {
            assert!(!said(), "the seat came back whole and is told as started new");
        }
    }
}

/// The trap of the ticket, CONTROL: a pin that is older than the witness never beats it. The person typed another Claude into the seat's window; that one ran last.
#[test]
fn loginpair_control_a_stale_pin_does_not_beat_the_witness() {
    let mut rig = Rig::new("lp-stale");
    let mut saved = rig.saved(Some(OLD));
    saved[0]["launch_witness"] = Value::Null;
    rig.boot(saved, false);
    let out = rig.shell("cys restore");
    assert_eq!(rig.start_line(1, 60), Some((rig.at("claude-old"), Some(OLD.into()))), "NOT MEASURED, the first start\n{out}");
    rig.until("the pin", 60, || rig.records().1.as_deref() == Some(OLD));
    let sid = rig.records().0;
    rig.ends(1, sid);
    let r = rig.root.display();
    let line = format!("CLAUDE_CONFIG_DIR='{r}/claude-new' '{r}/bin/claude' --settings '{r}/own set.json' --resume {NEW}");
    rig.ask("surface.send_text", json!({"surface_id": sid, "text": line, "quiet": true, "authoritative": true}));
    rig.ask("surface.send_key", json!({"surface_id": sid, "key": "Return", "authoritative": true}));
    rig.until("the witness of the typed Claude", 60, || rig.records().2.as_deref() == Some(NEW));
    assert_eq!(rig.records().1.as_deref(), Some(OLD), "NOT MEASURED, the pin is not stale");
    rig.ends(2, sid);
    let out = rig.shell(&format!("cys node-recover --role {ROLE}"));
    rig.came_back(3, "a stale pin beside a witness", &out);
}
