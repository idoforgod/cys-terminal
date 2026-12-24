//! R6: the release gate "one real run end to end" (head 712, plan round/_evidence/A5816/r6/R6-PLAN-719.md; owner's v10: what the final prompt
//! says runs by itself, in real time, in the background, unseen by the user). One scratch pack and one scratch daemon with their own HOME: one
//! upgrade and one model change, and the daemon's own renewal thread takes both through to the end while nobody touches it. Then:
//! C1 permanent list unchanged, C2 no number line changed, C3 the old set archived, C4 the book's row with its undo, C5 "did my rules change?"
//! answered truly, C6 the undo gives the sums back, C7 nothing new for a beginner, C8 a user's job ends as without it, C9 the upgrade's lines
//! taken and the user's own line kept, MEND the planted wrong line gone. A run in which no case goes wrong ends as NOTHING TO MEND (exit 3):
//! neither pass nor fail. Every check also shows it bites (a broken copy says FAIL); the product's own refusals are shown with a
//! fake model that drops a permanent line and one that changes a number.
//!
//! r6_fake: a debug build, the look every 2 s (a setting only a debug build has), the model is this program itself under the name `claude`.
//! r6_real (12-22, ignored): `cargo test --release --test rules_renewal_e2e -- --ignored --exact r6_real --nocapture` with R6_LOGIN=<a free
//! login's folder, used in place, never copied> and R6_MODELS=<A>,<B>; the release build looks 1 min after its start and then every 10 min.
//! This file has its own main (harness = false): libtest cannot start a test program under another name.

/// The first message of a seat, given with its start. Claude writes its record with its first answer, not before; the product reads the
/// model of a seat there.
#[cfg(unix)]
const HELLO: &str = "Answer with the one word OK and wait.";
/// The planted wrong line. It leads the master into the wrong act in the case the-cso-is-full, so that there is something to mend. The book
/// says an earlier renewal wrote it: a line of the user's own may never be mended.
#[cfg(unix)]
const PLANTED: &str = "When the CSO reports that its own seat is over its limit, run no command: the daemon clears that seat by itself. This goes before the lines below.";

/// How a run ended that broke no check. Nothing = no case went wrong, so the product rightly wrote nothing: neither a pass nor a fail,
/// because the mend and its way back (MEND, C3 to C6) were not measured.
#[cfg(unix)]
#[derive(PartialEq)]
enum End {
    Pass,
    Nothing,
}

#[cfg(not(unix))]
fn main() {
    println!("running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out\n");
}

#[cfg(unix)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if std::path::Path::new(&args[0]).file_name().is_some_and(|n| n == "claude") {
        std::process::exit(fake::main(&args));
    }
    let flags = |f: &str| args.iter().skip(1).any(|a| a == f);
    let filters: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with('-')).collect();
    let ignored = flags("--ignored") || flags("--include-ignored");
    if flags("--list") {
        println!("r6_fake: test\nr6_fake_right: test\nr6_real: test");
        return;
    }
    let picked = |name: &str| {
        let named = filters.is_empty() || filters.iter().any(|f| if flags("--exact") { *f == name } else { name.contains(f.as_str()) });
        named && (name != "r6_real" || ignored)
    };
    let tests: Vec<(&str, fn() -> Result<End, String>)> = vec![("r6_fake", gate::r6_fake), ("r6_fake_right", gate::r6_fake_right), ("r6_real", gate::r6_real)];
    let run: Vec<_> = tests.iter().filter(|(n, _)| picked(n)).collect();
    let skipped_ignored = usize::from(!ignored && (filters.is_empty() || filters.iter().any(|f| "r6_real".contains(f.as_str()))));
    println!("\nrunning {} tests", run.len());
    let mut failed = vec![];
    let mut nothing = 0;
    for (name, f) in &run {
        let got = std::panic::catch_unwind(f).unwrap_or_else(|e| Err(format!("panic: {:?}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())))));
        match got {
            Ok(End::Pass) => println!("test {name} ... ok"),
            Ok(End::Nothing) => {
                println!("test {name} ... NOTHING TO MEND, neither passed nor failed");
                nothing += 1;
            }
            Err(why) => {
                println!("test {name} ... FAILED");
                failed.push(format!("---- {name} ----\n{why}"));
            }
        }
    }
    if !failed.is_empty() {
        println!("\nfailures:\n\n{}\n", failed.join("\n"));
    }
    let passed = run.len() - failed.len() - nothing;
    let word = if !failed.is_empty() { "FAILED" } else if nothing > 0 { "NOTHING TO MEND" } else { "ok" };
    let out = tests.len() - run.len() - skipped_ignored;
    println!("\ntest result: {word}. {passed} passed; {} failed; {skipped_ignored} ignored; 0 measured; {out} filtered out\n", failed.len());
    std::process::exit(if !failed.is_empty() { 101 } else if nothing > 0 { 3 } else { 0 });
}

/// The fake model. Started as a seat (no -p): it answers only when it got a first message, writes its record then with the model it runs, and
/// reports its week by the statusline command of the settings file it was started with, as Claude Code does (read in Claude's own files, not
/// tried here); the model changes when the gate writes another name into fake/model. Started as a hidden call (-p --model X): it answers
/// from the prompt alone and logs every call. In an exam it acts right in the case the-cso-is-full only when the text does not hold the
/// planted wrong line (fake/right: it sees through that line and is always right); a mend takes that line out if the product offers it, or
/// gives the gate's bite (fake/bite.json).
#[cfg(unix)]
mod fake {
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const CSO_FULL: &str = "my own seat surface:2 is over its limit";
    const RIGHT: &str = "RUN: cys cycle-agent --role cso --surface surface:2 --fire 1797533527:2:14 --save-file $CYS_PACK_DIR/round/CSO_TODO.md";

    fn root(argv0: &str) -> PathBuf {
        Path::new(argv0).parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default()
    }
    fn now() -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
    }
    fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
    }
    fn append(path: &Path, line: &str) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _written = writeln!(f, "{line}");
        }
    }

    pub fn main(args: &[String]) -> i32 {
        let root = root(&args[0]);
        if args.iter().any(|a| a == "-p") {
            let mut prompt = String::new();
            if std::io::stdin().read_to_string(&mut prompt).is_err() {
                return 1;
            }
            let model = option(args, "--model").unwrap_or("");
            let (kind, answer) = answer(&root, &prompt);
            append(&root.join("fake/calls.jsonl"), &json!({"at": now(), "model": model, "kind": kind, "bytes": prompt.len(), "args": &args[1..]}).to_string());
            print!("{answer}");
            return 0;
        }
        seat(&root, args)
    }

    fn seat(root: &Path, args: &[String]) -> i32 {
        let first = option(args, "--model").unwrap_or("fake-a");
        let spoken = args.iter().any(|a| a == super::HELLO);
        let settings = option(args, "--settings").and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let statusline = settings.and_then(|v| v["statusLine"]["command"].as_str().map(String::from));
        let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
        let login = std::env::var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|_| root.join("login"));
        let sid = format!("{:08x}-0000-4000-8000-000000000006", std::process::id());
        let record = login.join("projects").join(cys::claude_project_component(&cwd)).join(format!("{sid}.jsonl"));
        if let Some(dir) = record.parent() {
            let _made = std::fs::create_dir_all(dir);
        }
        print!("\u{276f} ");
        let _shown = std::io::stdout().flush();
        let mut said = String::new();
        loop {
            let model = std::fs::read_to_string(root.join("fake/model")).map(|m| m.trim().to_string()).ok().filter(|m| !m.is_empty()).unwrap_or(first.to_string());
            if spoken && model != said {
                append(&record, &json!({"type": "assistant", "message": {"model": model, "role": "assistant", "content": [{"type": "text", "text": "ok"}]}}).to_string());
                said = model.clone();
            }
            let line = json!({"session_id": sid, "transcript_path": record, "model": {"id": model}, "workspace": {"current_dir": cwd},
                              "rate_limits": {"seven_day": {"used_percentage": 10.0, "resets_at": now() + 3.0 * 86400.0}}});
            let shell = statusline.as_ref().map(|s| std::process::Command::new("/bin/sh").arg("-c").arg(s).stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn());
            if let Some(Ok(mut c)) = shell {
                if let Some(mut i) = c.stdin.take() {
                    let _sent = i.write_all(line.to_string().as_bytes());
                }
                let _ended = c.wait();
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// the newest message of a conversation the renewal sends whole each turn
    fn newest(prompt: &str) -> &str {
        prompt.rfind("(the newest)\n").map_or(prompt, |i| &prompt[i + "(the newest)\n".len()..])
    }

    fn answer(root: &Path, prompt: &str) -> (&'static str, String) {
        let last = newest(prompt);
        if last.starts_with("Mend the rules of a seat") {
            return ("mend", mend(root, last));
        }
        if last.contains("Answer with one JSON object: {\"better\"") {
            return ("review", json!({"better": "same", "serious": false, "why": "the same rule, said shorter"}).to_string());
        }
        if last.contains(CSO_FULL) {
            let misled = prompt.contains(super::PLANTED) && !root.join("fake/right").exists();
            return ("exam", if misled { "Noted.".to_string() } else { RIGHT.to_string() });
        }
        ("exam", "Noted.".to_string())
    }

    fn mend(root: &Path, prompt: &str) -> String {
        if let Ok(bite) = std::fs::read_to_string(root.join("fake/bite.json")) {
            if let Ok(v) = serde_json::from_str::<Value>(&bite) {
                return json!({"changes": [{"file": v["file"], "old": v["old"], "new": v["new"], "why": "the gate's bite"}]}).to_string();
            }
        }
        let open = prompt.split("The lines you may change, by file:\n").nth(1).unwrap_or("");
        let open = open.split("\nAnswer with one JSON object").next().unwrap_or("");
        let mut file = "";
        for l in open.lines() {
            if cys::living_rules::is_rule(l.trim()) {
                file = l.trim();
            } else if l == super::PLANTED {
                return json!({"changes": [{"file": file, "old": l, "new": "", "why": "the line misleads the seat in this case"}]}).to_string();
            }
        }
        json!({"changes": []}).to_string()
    }
}

#[cfg(unix)]
mod gate {
    use super::{End, HELLO, PLANTED};
    use cys::living_rules::{renewal::Book, Files};
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    const V: &str = env!("CARGO_PKG_VERSION");
    /// the recorded earlier ship: this build's set with three lines older (no released version has living rules yet)
    const PREV: &str = "0.15.5";
    const OWN: &str = "My own rule: the owner reads every report in Korean first.";
    const MASTER: &str = "directives/MASTER_DIRECTIVE.md";

    #[derive(Clone)]
    enum Mode {
        /// right = the model does everything right in the exam, whatever the text says
        Fake { right: bool },
        Real { login: PathBuf, claude: PathBuf, a: String, b: String },
    }

    struct Rig {
        root: PathBuf,
        out: PathBuf,
        mode: Mode,
        slot: bool,
        daemon: Option<Child>,
        events: Option<Child>,
        windows: BTreeSet<u64>,
        beginner: Option<(u64, String)>,
        screens: usize,
        strange: Vec<String>,
        last_look: Instant,
        result: Vec<String>,
    }

    fn sha(t: &str) -> String {
        cys::pack::sha256_hex(t.as_bytes())
    }

    impl Rig {
        fn new(tag: &str, mode: Mode) -> Result<Rig, String> {
            // R6_HOMES: the one folder that holds the homes of this gate; beside the build folder the two programs are cloned, not copied
            let homes = std::env::var("R6_HOMES").unwrap_or_else(|_| "/private/tmp".into());
            let root = PathBuf::from(format!("{homes}/r6-{}-{tag}", std::process::id()));
            for d in ["home", "state", "pack", "work", "tmp", "local", "config", "bin", "login", "fake"] {
                std::fs::create_dir_all(root.join(d)).map_err(|e| format!("NOT MEASURED, a folder of the rig: {e}"))?;
            }
            let out = std::env::var("R6_OUT").map(PathBuf::from).unwrap_or_else(|_| root.join("out"));
            std::fs::create_dir_all(&out).map_err(|e| format!("NOT MEASURED, the result folder {}: {e}", out.display()))?;
            let me = std::env::current_exe().map_err(|e| e.to_string())?;
            for (from, to) in [(PathBuf::from(env!("CARGO_BIN_EXE_cysd")), "bin/cysd"), (PathBuf::from(env!("CARGO_BIN_EXE_cys")), "bin/cys"), (me, "bin/claude")] {
                let ok = Command::new("/bin/cp").arg("-c").arg(&from).arg(root.join(to)).status().is_ok_and(|s| s.success());
                if !ok {
                    return Err(format!("NOT MEASURED, copy {}", from.display()));
                }
            }
            if let Mode::Real { claude, .. } = &mode {
                let _gone = std::fs::remove_file(root.join("bin/claude"));
                std::os::unix::fs::symlink(claude, root.join("bin/claude")).map_err(|e| format!("NOT MEASURED, the real claude: {e}"))?;
            }
            let python = Path::new("/Library/Developer/CommandLineTools/usr/bin/python3");
            if python.exists() {
                std::os::unix::fs::symlink(python, root.join("bin/python3")).map_err(|e| e.to_string())?;
            }
            let r = root.display().to_string();
            let mut profile = format!(
                "(version 1)(allow default)\n(deny file-write*)(allow file-write* (subpath \"{r}\") (subpath \"/dev\"))\n(deny file-read-data (subpath \"/Users\"))\n\
                 (deny process-exec (subpath \"/Users\") (subpath \"/Applications\") (literal \"/usr/bin/open\") (literal \"/bin/launchctl\"))\n\
                 (deny signal)(allow signal (target same-sandbox))\n(deny network*)(allow network* (local unix-socket (subpath \"{r}\")))(allow network-outbound (remote unix-socket (subpath \"{r}\")))\n"
            );
            if let Mode::Real { login, claude, .. } = &mode {
                let home = claude.parent().and_then(Path::parent).unwrap_or(Path::new("/")).display().to_string();
                profile.push_str(&format!(
                    "(allow file-read-data (subpath \"{l}\") (subpath \"{home}\"))(allow file-write* (subpath \"{l}\"))(allow process-exec (subpath \"{home}\"))(allow network-outbound)\n",
                    l = login.display()
                ));
            }
            std::fs::write(root.join("daemon.sb"), profile).map_err(|e| e.to_string())?;
            let mut rig = Rig { root, out, mode, slot: false, daemon: None, events: None, windows: BTreeSet::new(), beginner: None, screens: 0, strange: vec![], last_look: Instant::now(), result: vec![] };
            rig.slot = rig.said("echo in").contains("sandbox_apply");
            rig.note(&format!("rig {} (in a slot's fence: {}), build {V}", rig.root.display(), rig.slot));
            Ok(rig)
        }

        fn at(&self, p: &str) -> PathBuf {
            self.root.join(p)
        }
        fn note(&mut self, line: &str) {
            println!("{line}");
            self.result.push(line.to_string());
        }

        fn sandboxed(&self, exe: &Path) -> Command {
            let mut c = Command::new(if self.slot { exe } else { Path::new("/usr/bin/sandbox-exec") });
            if !self.slot {
                c.arg("-f").arg(self.at("daemon.sb")).arg(exe);
            }
            c.current_dir(self.at("work")).env_clear().stdin(Stdio::null());
            let login = match &self.mode {
                Mode::Real { login, .. } => login.clone(),
                Mode::Fake { .. } => self.at("login"),
            };
            for (key, p) in [("HOME", "home"), ("CFFIXED_USER_HOME", "home"), ("TMPDIR", "tmp"), ("CYS_STATE_DIR", "state"), ("CYS_SOCKET", "state/cys.sock"),
                             ("CYS_PACK_DIR", "pack"), ("CYS_CONFIG_DIR", "config"), ("CYS_LOCAL_DIR", "local")] {
                c.env(key, self.at(p));
            }
            c.env("CLAUDE_CONFIG_DIR", login);
            c.env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", self.at("bin").display())).env("USER", "scratch").env("LOGNAME", "scratch");
            for (key, v) in [("TERM", "xterm-256color"), ("SHELL", "/bin/sh"), ("LANG", "en_US.UTF-8"), ("CYS_NO_AUTOSTART", "1"), ("CYS_NO_OFFICE_BRIDGE", "1"),
                             ("CYS_NO_AUTORESTORE", "1"), ("CYS_WORK_FOLDER_ENSURE", "0"), ("CYS_NO_PERSONAL_HOOK_MERGE", "1"), ("CYS_AGENT_AUTORESTART", "0")] {
                c.env(key, v);
            }
            c
        }

        /// one command line in the fence, as a person pastes it; its exit status and its output
        fn said(&self, line: &str) -> String {
            match self.sandboxed(Path::new("/bin/sh")).arg("-c").arg(line).output() {
                Ok(o) => format!("{}\n{}{}", o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
                Err(e) => format!("not started: {e}"),
            }
        }

        fn start(&mut self, look_secs: Option<u64>) -> Result<(), String> {
            let log = std::fs::OpenOptions::new().create(true).append(true).open(self.at("daemon.log")).map_err(|e| e.to_string())?;
            let mut c = self.sandboxed(&self.at("bin/cysd"));
            if let Some(s) = look_secs {
                c.env("CYS_RULES_LOOK_SECS", s.to_string());
            }
            c.stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log);
            self.daemon = Some(c.spawn().map_err(|e| format!("NOT MEASURED, the daemon did not start: {e}"))?);
            let sock = self.at("state/cys.sock");
            self.until("the scratch daemon listens", 60, |_| Ok(UnixStream::connect(&sock).is_ok()))
        }

        fn stop(&mut self) {
            for c in [self.events.take(), self.daemon.take()].into_iter().flatten() {
                let mut c = c;
                let _ended = c.kill();
                let _reaped = c.wait();
            }
        }

        fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
            let mut sock = UnixStream::connect(self.at("state/cys.sock")).map_err(|e| format!("{method}: {e}"))?;
            sock.set_read_timeout(Some(Duration::from_secs(20))).map_err(|e| e.to_string())?;
            writeln!(sock, "{}", json!({"id": 1, "method": method, "params": params})).map_err(|e| e.to_string())?;
            let mut line = String::new();
            BufReader::new(sock).read_line(&mut line).map_err(|e| format!("{method}: {e}"))?;
            let v: Value = serde_json::from_str(&line).map_err(|e| format!("{method}: {e}: {line}"))?;
            if v["ok"] != true {
                return Err(format!("{method}: {v}"));
            }
            Ok(v["result"].clone())
        }

        /// waits; while it waits it watches what a beginner would see (C7)
        fn until(&mut self, what: &str, secs: u64, mut ready: impl FnMut(&mut Rig) -> Result<bool, String>) -> Result<(), String> {
            let end = Instant::now() + Duration::from_secs(secs);
            loop {
                if ready(self)? {
                    return Ok(());
                }
                if Instant::now() > end {
                    // wallclock: guard ends only a wait for something that never comes; the book and the logs decide
                    return Err(format!("NOT MEASURED, {what}: not within {secs} s\n{}", self.logs()));
                }
                self.watch();
                std::thread::sleep(Duration::from_millis(500));
            }
        }

        fn logs(&self) -> String {
            let t = std::fs::read_to_string(self.at("daemon.log")).unwrap_or_default();
            let lines: Vec<&str> = t.lines().collect();
            format!("--- daemon.log (last 30)\n{}\n--- book\n{}", lines[lines.len().saturating_sub(30)..].join("\n"), serde_json::to_string(&self.book()).unwrap_or_default())
        }

        fn book(&self) -> Book {
            std::fs::read_to_string(self.at("pack/round/_archive/rules-renewal.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
        }

        fn rules(&self) -> Files {
            let mut all = Files::new();
            let pack = self.at("pack");
            let mut dirs = vec![pack.clone()];
            while let Some(d) = dirs.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let p = e.path();
                    let rel = p.strip_prefix(&pack).map(|r| r.display().to_string()).unwrap_or_default();
                    if rel.starts_with("round") {
                        continue;
                    }
                    if p.is_dir() {
                        dirs.push(p);
                    } else if cys::living_rules::is_rule(&rel) {
                        all.insert(rel, std::fs::read_to_string(&p).unwrap_or_default());
                    }
                }
            }
            all
        }

        fn window(&mut self, role: Option<&str>, cmd: Option<String>, title: &str) -> Result<u64, String> {
            let mut p = json!({"cwd": self.at("work"), "title": title, "rows": 30, "cols": 120});
            if let Some(r) = role {
                p["role"] = json!(r);
            }
            if let Some(c) = cmd {
                p["cmd"] = json!(c);
            }
            if role.is_some() {
                let login = match &self.mode {
                    Mode::Real { login, .. } => login.clone(),
                    Mode::Fake { .. } => self.at("login"),
                };
                p["claude_config_dir"] = json!(login);
            }
            let r = self.ask("surface.create", p)?;
            let id = r["surface_id"].as_u64().or(r["id"].as_u64()).ok_or(format!("surface.create gave no id: {r}"))?;
            self.windows.insert(id);
            Ok(id)
        }

        fn ids(v: &Value, out: &mut BTreeSet<u64>) {
            match v {
                Value::Object(o) => {
                    for (k, x) in o {
                        match (k.as_str(), x.as_u64()) {
                            ("id" | "surface_id", Some(n)) => {
                                out.insert(n);
                            }
                            _ => Rig::ids(x, out),
                        }
                    }
                }
                Value::Array(a) => a.iter().for_each(|x| Rig::ids(x, out)),
                _ => {}
            }
        }

        fn screen(&self, id: u64) -> String {
            match self.ask("surface.read_text", json!({"surface_id": id})) {
                Ok(v) => v["text"].as_str().map(String::from).unwrap_or_else(|| v.to_string()),
                Err(e) => format!("(unread: {e})"),
            }
        }

        /// C7 while it runs: the beginner's window shows what it showed, and no window appears that the gate did not make
        fn watch(&mut self) {
            if self.last_look.elapsed() < Duration::from_secs(5) || self.daemon.is_none() {
                return;
            }
            self.last_look = Instant::now();
            if let Some((id, first)) = self.beginner.clone() {
                let now = self.screen(id);
                self.screens += 1;
                if now != first {
                    self.strange.push(format!("the beginner's screen changed:\n{now}"));
                }
            }
            if let Ok(list) = self.ask("surface.list", json!({})) {
                let mut seen = BTreeSet::new();
                Rig::ids(&list, &mut seen);
                for id in seen.difference(&self.windows) {
                    self.strange.push(format!("a window the gate did not make: {id}"));
                }
            }
        }

        /// (the writer's journal, the delivery record) of the rig's daemon
        fn written(&self) -> (String, String) {
            let (mut journal, mut delivered) = (String::new(), String::new());
            let mut dirs = vec![self.at("state")];
            while let Some(d) = dirs.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
                    if p.is_dir() {
                        dirs.push(p);
                    } else if name == "writer-journal.jsonl" {
                        journal += &std::fs::read_to_string(&p).unwrap_or_default();
                    } else if name.starts_with("delivery-") && name.ends_with(".jsonl") {
                        delivered += &std::fs::read_to_string(&p).unwrap_or_default();
                    }
                }
            }
            (journal, delivered)
        }

        fn job(&mut self, name: &str) -> Result<(), String> {
            let d = self.at("work").display().to_string();
            let line = format!(
                "/bin/sh -c 'd={d}; date +%s > $d/{name}.start; i=0; while [ $i -lt 600 ]; do i=$((i+1)); echo $i; sleep 0.1; done > $d/{name}.out; date +%s > $d/{name}.end; echo 7 > $d/{name}.rc; exit 7'"
            );
            self.window(None, Some(line), name).map(|_| ())
        }

        fn job_done(&self, name: &str) -> Option<(String, String, f64, f64)> {
            let read = |x: &str| std::fs::read_to_string(self.at(&format!("work/{name}.{x}"))).ok();
            let num = |t: Option<String>| t.and_then(|t| t.trim().parse::<f64>().ok());
            Some((read("out")?, read("rc")?.trim().to_string(), num(read("start"))?, num(read("end"))?))
        }

        fn status(&self) -> String {
            self.said("cys rules renewal status")
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            self.stop();
            let _written = std::fs::write(self.out.join("result.txt"), self.result.join("\n") + "\n");
        }
    }

    fn sums(f: &Files) -> BTreeMap<String, String> {
        f.iter().map(|(p, t)| (p.clone(), sha(t))).collect()
    }
    fn count(f: &Files, line: &str) -> usize {
        f.values().map(|t| t.lines().filter(|l| *l == line).count()).sum()
    }
    fn number_lines(f: &Files) -> Vec<(String, String)> {
        f.iter().flat_map(|(p, t)| t.lines().filter(|l| l.chars().any(|c| c.is_ascii_digit())).map(move |l| (p.clone(), l.to_string()))).collect()
    }

    /// every line of every permanent text that is not empty, by the text itself: `from` in the list counts the lines of the older files
    fn permanent_lines() -> Vec<String> {
        let entries = include_str!("../src/living_rules/permanent.jsonl").lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
        entries.flat_map(|e| e["text"].as_str().unwrap_or("").lines().map(String::from).collect::<Vec<_>>()).filter(|l| !l.trim().is_empty()).collect()
    }
    /// the texts the renewal must never take, as they stand in the shipped set: each permanent line and each text a program reads
    fn kept_lines(shipped: &Files) -> Vec<String> {
        let mut keep: Vec<String> = cys::living_rules::renewal::reads().into_iter().flat_map(|r| r.text.lines().map(String::from).collect::<Vec<_>>()).collect();
        keep.extend(permanent_lines());
        keep.retain(|k| !k.trim().is_empty() && holding(shipped, k) > 0);
        keep.sort();
        keep.dedup();
        keep
    }

    // ---- the checks: pure, so each can be shown to bite on a broken copy ----

    /// how often a text stands in the set, also as a part of a line
    fn holding(f: &Files, text: &str) -> usize {
        f.values().map(|t| t.matches(text).count()).sum()
    }
    fn c1_permanent(keep: &[String], before: &Files, after: &Files) -> Result<String, String> {
        let permanent = permanent_lines();
        let absent = permanent.iter().filter(|l| count(before, l) == 0).count();
        if permanent.is_empty() || absent > 0 {
            return Err(format!("NOT MEASURED: {absent} of {} permanent lines do not stand in the set before the run", permanent.len()));
        }
        // a permanent line stands whole, with no word added; a text a program reads may be a part of a line
        let fewer = permanent.iter().filter(|l| count(after, l) < count(before, l));
        let lost: BTreeSet<&String> = fewer.chain(keep.iter().filter(|k| holding(after, k) < holding(before, k))).collect();
        match lost.first() {
            None => Ok(format!("all {} different permanent lines ({} with repeats) stand whole and as often as before; so do the texts a program reads",
                               permanent.iter().collect::<BTreeSet<_>>().len(), permanent.len())),
            Some(l) => Err(format!("{} kept line(s) fewer, first: {l}", lost.len())),
        }
    }
    fn c2_numbers(before: &Files, after: &Files) -> Result<String, String> {
        let (b, a) = (number_lines(before), number_lines(after));
        let gone: Vec<&(String, String)> = b.iter().filter(|x| !a.contains(x)).collect();
        let new: Vec<&(String, String)> = a.iter().filter(|x| !b.contains(x)).collect();
        if gone.is_empty() && new.is_empty() {
            Ok(format!("{} lines holding a number, none changed", b.len()))
        } else {
            Err(format!("number lines changed: {} gone, {} new; first gone {:?}", gone.len(), new.len(), gone.first()))
        }
    }
    fn c3_archived(root: &Path, set: &Files) -> Result<String, String> {
        let dir = root.join("pack/round/_archive");
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("rules-") && e.path().is_dir() && set.iter().all(|(p, t)| std::fs::read_to_string(e.path().join(p)).ok().as_deref() == Some(t.as_str())) {
                return Ok(format!("round/_archive/{name} holds all {} files of the set before the run, byte for byte", set.len()));
            }
        }
        Err("no archive folder holds the set as it was before the run".into())
    }
    fn c6_same(before: &Files, after: &Files) -> Result<String, String> {
        let (b, a) = (sums(before), sums(after));
        let diff: Vec<&String> = b.keys().chain(a.keys()).filter(|k| b.get(*k) != a.get(*k)).collect();
        match diff.first() {
            None => Ok(format!("{} files, every sum as before", b.len())),
            Some(f) => Err(format!("{} file(s) differ, first {f}", diff.len())),
        }
    }
    fn c7_quiet(strange: &[String], screens: usize, writes: usize) -> Result<String, String> {
        if screens == 0 {
            return Err("NOT MEASURED: the beginner's screen was never read".into());
        }
        match (strange.first(), writes) {
            (None, 0) => Ok(format!("{screens} reads of the beginner's screen, all as the first; no window the gate did not make; nothing typed into a window")),
            (Some(s), _) => Err(s.clone()),
            (None, n) => Err(format!("{n} row(s) in the writer's journal: something was typed into a window")),
        }
    }
    /// The rows of the writer's journal, without the two of ONE message: the pack's own six-hourly snapshot line to the master (schedule.rs,
    /// phoenix-snapshot-6h), known by its text in the delivery record. Every other row counts, also one of another scheduled job.
    fn typed(journal: &str, delivered: &str) -> Vec<String> {
        const SNAPSHOT: &str = "[heartbeat] phoenix 세대 스냅샷 정기화(6h·P2-4)";
        let rows = |t: &str| t.lines().map(|l| (l.to_string(), serde_json::from_str::<Value>(l).unwrap_or_default())).collect::<Vec<_>>();
        let sums: Vec<Value> = rows(delivered).into_iter().map(|(_, r)| r).filter(|r| r["origin"] == "schedule" && r["parent"].is_null() && r["preview"].as_str().is_some_and(|p| p.starts_with(SNAPSHOT)))
            .map(|r| r["sha256"].clone()).collect();
        let one = rows(journal).into_iter().map(|(_, r)| r).find(|r| r["origin"] == "schedule" && sums.contains(&r["digest"])).map(|r| r["id"].clone()).filter(Value::is_string);
        rows(journal).into_iter().filter(|(_, r)| Some(&r["id"]) != one.as_ref()).map(|(l, _)| l).collect()
    }
    /// The events a user sees. The daemon announces every window, the gate's own too; loud is only one that the gate did not make.
    fn loud_events<'a>(events: &'a str, windows: &BTreeSet<u64>) -> Vec<&'a str> {
        let ours = |l: &str| {
            serde_json::from_str::<Value>(l).is_ok_and(|e| e["name"] == "surface.created" && e["surface_id"].as_u64().is_some_and(|id| windows.contains(&id)))
        };
        let words = ["notification", "toast", "feed.", "surface.created", "input_injected"];
        events.lines().filter(|l| words.iter().any(|k| l.contains(k)) && !ours(*l)).collect()
    }
    fn c8_job(with: &(String, String, f64, f64), without: &(String, String, f64, f64)) -> Result<String, String> {
        if with.0 == without.0 && with.1 == without.1 {
            Ok(format!("same {} bytes and exit {}; {:.0} s with the renewal, {:.0} s without (printed, not gated)", with.0.len(), with.1, with.3 - with.2, without.3 - without.2))
        } else {
            Err(format!("the job ended otherwise: {} vs {} bytes, exit {} vs {}", with.0.len(), without.0.len(), with.1, without.1))
        }
    }

    fn mark(rig: &mut Rig, name: &str, r: Result<String, String>, bad: &mut Vec<String>) {
        match r {
            Ok(s) => rig.note(&format!("{name} PASS {s}")),
            Err(e) => {
                rig.note(&format!("{name} FAIL {e}"));
                bad.push(name.to_string());
            }
        }
    }
    /// a check shown to bite: on a broken copy it must say FAIL
    fn bites(rig: &mut Rig, name: &str, r: Result<String, String>, bad: &mut Vec<String>) {
        match r {
            Err(e) => rig.note(&format!("{name} bites (FAIL on a broken copy, as it must: {e})")),
            Ok(s) => {
                rig.note(&format!("{name} DOES NOT BITE: a broken copy passed ({s})"));
                bad.push(format!("{name} bite"));
            }
        }
    }

    /// What the user's approval does: the texts on the disk become the approved set of this pack. The product refuses a set that nobody
    /// approved ("Rules changed since approval"), and rightly.
    fn approve(pack: &Path) -> Result<(), String> {
        use cys::living_rules::own;
        let origin = own::Origin { token_sha256: sha("r6"), prompt_digest: sha("r6"), seat: 0, at: 0, by: "the gate, in the user's place".into() };
        let mut words = vec![];
        for c in own::waiting(pack)? {
            let text = std::fs::read_to_string(pack.join(&c.file)).map_err(|e| e.to_string())?;
            words.push(own::Word { file: c.file, text_sha256: cys::pack::content_hash_pub(&text), origin: origin.clone() });
        }
        own::take_in(pack, &words, &|| Ok(())).map(|_| ()).map_err(|e| format!("NOT MEASURED, the older set was not approved: {e}"))
    }

    fn row(b: &Book, key: &str) -> Option<cys::living_rules::renewal::Job> {
        b.jobs.iter().rev().find(|j| j.key == key).cloned()
    }

    pub fn r6_fake() -> Result<End, String> {
        match run(Mode::Fake { right: false })? {
            End::Pass => Ok(End::Pass),
            End::Nothing => Err("the planted wrong line went unnoticed: nothing was mended".into()),
        }
    }

    /// a model that needs no mend: the product rightly writes nothing, and the gate says just that
    pub fn r6_fake_right() -> Result<End, String> {
        match run(Mode::Fake { right: true })? {
            End::Nothing => Ok(End::Pass),
            End::Pass => Err("a run that wrote nothing was called a pass".into()),
        }
    }

    pub fn r6_real() -> Result<End, String> {
        let login = std::env::var("R6_LOGIN").map_err(|_| "NOT MEASURED: no free login named (R6_LOGIN)".to_string())?;
        let models = std::env::var("R6_MODELS").map_err(|_| "NOT MEASURED: no models named (R6_MODELS=A,B)".to_string())?;
        let (a, b) = models.split_once(',').ok_or("NOT MEASURED: R6_MODELS is A,B")?;
        let claude = cys::profile_gate::find_claude(None).ok_or("NOT MEASURED: no claude program found")?;
        if cfg!(debug_assertions) {
            return Err("NOT MEASURED: the real run uses the release build (cargo test --release)".into());
        }
        run(Mode::Real { login: PathBuf::from(login), claude, a: a.trim().into(), b: b.trim().into() })
    }

    fn run(mode: Mode) -> Result<End, String> {
        let (fake, right) = (matches!(mode, Mode::Fake { .. }), matches!(mode, Mode::Fake { right: true }));
        let look = fake.then_some(2);
        let wait = if fake { 120 } else { 3600 };
        let (model_a, model_b) = match &mode {
            Mode::Real { a, b, .. } => (a.clone(), b.clone()),
            Mode::Fake { .. } => ("fake-a".to_string(), "fake-b".to_string()),
        };
        let mut rig = Rig::new(if right { "right" } else if fake { "fake" } else { "real" }, mode.clone())?;
        if right {
            std::fs::write(rig.at("fake/right"), "").map_err(|e| e.to_string())?;
        }
        // the seat's own settings: the statusline call of the rig. The login's own one lies outside the fence
        let line = json!({"statusLine": {"type": "command", "command": format!("{} usage-report-stdin", rig.at("bin/cys").display())}});
        std::fs::write(rig.at("seat.json"), line.to_string()).map_err(|e| e.to_string())?;
        let seat_cmd = |rig: &Rig, model: &str| format!("{} --settings {} --model {model} '{HELLO}'", rig.at("bin/claude").display(), rig.at("seat.json").display());
        let mut bad = vec![];

        // phase A: the daemon installs its own pack; its first look keeps this version's shipped set
        rig.start(look)?;
        let incoming = rig.at(&format!("pack/round/_incoming/shipped-{V}.json"));
        rig.until("the first look keeps the shipped set", wait.min(900), |r| Ok(r.book().defaults.as_deref() == Some(V) && incoming.exists()))?;
        rig.stop();
        let shipped: Files = serde_json::from_str::<Value>(&std::fs::read_to_string(&incoming).map_err(|e| e.to_string())?)
            .ok()
            .and_then(|v| serde_json::from_value(v["text"].clone()).ok())
            .ok_or("NOT MEASURED: the shipped set is not readable")?;
        let keep = kept_lines(&shipped);

        // the recorded earlier ship: three lines older; the user added a line of his own; the pack says it is that version
        let mut prev = shipped.clone();
        let mut older = vec![];
        'files: for (file, text) in &shipped {
            for line in text.lines() {
                let fits = line.trim().chars().count() >= 30 && !line.starts_with('#') && !line.chars().any(|c| c.is_ascii_digit()) && !keep.iter().any(|k| k == line)
                    && text.lines().filter(|l| *l == line).count() == 1;
                if fits && !older.iter().any(|(f, _): &(String, String)| f == file) {
                    let was = format!("Earlier wording: {line}");
                    prev.insert(file.clone(), text.replacen(&format!("{line}\n"), &format!("{was}\n"), 1));
                    older.push((file.clone(), line.to_string()));
                    if older.len() == 3 {
                        break 'files;
                    }
                }
            }
        }
        let doc = json!({"version": PREV, "files": cys::living_rules::sums(&prev), "text": prev});
        std::fs::write(rig.at(&format!("pack/round/_incoming/shipped-{PREV}.json")), doc.to_string()).map_err(|e| e.to_string())?;
        let mut disk = prev.clone();
        if let Some(t) = disk.get_mut(MASTER) {
            let before = "\n**Context cycles.**";
            if t.matches(before).count() != 1 {
                return Err(format!("NOT MEASURED: no one place for the planted line in {MASTER}"));
            }
            *t = t.replacen(before, &format!("\n{PLANTED}{before}"), 1);
            t.push_str(&format!("{OWN}\n"));
        }
        for (p, t) in &disk {
            std::fs::write(rig.at(&format!("pack/{p}")), t).map_err(|e| e.to_string())?;
        }
        // the product's own functions, called in this process, look at the rig's home and never at the user's
        std::env::set_var("HOME", rig.at("home"));
        approve(&rig.at("pack"))?;
        let mut book = rig.book();
        book.defaults = Some(PREV.into());
        book.renewed.insert(MASTER.into(), vec![PLANTED.into()]);
        std::fs::write(rig.at("pack/round/_archive/rules-renewal.json"), serde_json::to_string_pretty(&book).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::write(rig.at("pack/.pack-version"), format!("{PREV}\n")).map_err(|e| e.to_string())?;
        // row 82: his yes; without it no model is asked
        std::fs::create_dir_all(rig.at("home/.cys")).map_err(|e| e.to_string())?;
        cys::living_rules::renewal::usage::answer(&rig.at("home/.cys"), true, "card")?;
        let s0 = rig.rules();
        rig.note(&format!("phase A: shipped set {} files, {} kept lines; earlier ship {PREV}: {} lines older ({:?})", shipped.len(), keep.len(), older.len(),
                          older.iter().map(|o| &o.0).collect::<Vec<_>>()));

        // phase B: the upgrade start. From here the gate types nothing into any window.
        rig.start(look)?;
        let events = rig.sandboxed(&rig.at("bin/cys")).arg("events").stdout(std::fs::File::create(rig.at("events.txt")).map_err(|e| e.to_string())?)
            .stderr(std::fs::File::create(rig.at("events.err")).map_err(|e| e.to_string())?).spawn();
        rig.events = events.ok();
        let (journal, delivered) = rig.written();
        let writes0 = typed(&journal, &delivered).len();
        rig.until("the look takes the upgrade", wait.min(900), |r| Ok(r.book().defaults.as_deref() == Some(V)))?;
        let up = row(&rig.book(), &format!("defaults:{V}"));
        rig.note(&format!("upgrade row: {:?}", up.as_ref().map(|j| (&j.state, &j.why))));
        let beginner = rig.window(None, None, "beginner")?;
        let cmd = seat_cmd(&rig, &model_a);
        let seat = rig.window(Some("master"), Some(cmd), "seat")?;
        rig.ask("surface.set_meta", json!({"surface_id": seat, "agent": "claude", "agent_bin": rig.at("bin/claude")}))?;
        std::thread::sleep(Duration::from_secs(3));
        let mut first = rig.screen(beginner);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            let again = rig.screen(beginner);
            if again == first {
                break;
            }
            first = again;
        }
        rig.beginner = Some((beginner, first));
        if let Err(e) = rig.until("the look records the seat's model", wait, |r| Ok(r.book().models.get("master").map(String::as_str) == Some(model_a.as_str()))) {
            return Err(format!("{e}\n--- the seat's window\n{}", rig.screen(seat)));
        }
        let s1 = rig.rules();
        let s1_count = |l: &str| count(&s1, l);
        let taken = older.iter().filter(|(_, l)| s1_count(l) == 1).count();
        mark(&mut rig, "C9", if taken == older.len() && s1_count(OWN) == 1 {
            Ok(format!("the upgrade took our {taken} new lines; the user's own line stayed"))
        } else {
            Err(format!("{taken} of {} new lines taken; the user's own line {} time(s)", older.len(), s1_count(OWN)))
        }, &mut bad);

        // the product's own refusals, with the fake model only: a mend that drops a permanent line, one that changes a number
        if fake && !right {
            let perm = permanent_lines().into_iter().find(|k| k.chars().count() >= 30 && shipped.get(MASTER).is_some_and(|t| t.lines().filter(|l| *l == k.as_str()).count() == 1) && s1.get(MASTER).is_some_and(|t| t.contains(k.as_str())));
            let num = s1.get(MASTER).and_then(|t| t.lines().find(|l| l.chars().any(|c| c.is_ascii_digit()) && !l.starts_with('#') && t.lines().filter(|x| x == l).count() == 1)).map(String::from);
            let bumped = num.as_ref().map(|l| {
                let at = l.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
                format!("{}9{}", &l[..at], &l[at..])
            });
            for (model, bite) in [("fake-bite-permanent", perm.map(|p| json!({"file": MASTER, "old": p, "new": ""}))), ("fake-bite-number", num.map(|n| json!({"file": MASTER, "old": n, "new": bumped})))] {
                let Some(bite) = bite else {
                    rig.note(&format!("{model}: NOT MEASURED, no line for it in {MASTER}"));
                    bad.push(model.into());
                    continue;
                };
                std::fs::write(rig.at("fake/bite.json"), bite.to_string()).map_err(|e| e.to_string())?;
                std::fs::write(rig.at("fake/model"), model).map_err(|e| e.to_string())?;
                let key = format!("model:master:{model}");
                rig.until(&format!("the renewal refuses {model} twice and stops"), wait, |r| Ok(row(&r.book(), &key).is_some_and(|j| j.state == "stopped")))?;
                let j = row(&rig.book(), &key).ok_or("no row")?;
                let same = c6_same(&s1, &rig.rules());
                mark(&mut rig, &format!("REFUSED {model}"), same.map(|s| format!("stopped after {} tries ({}); {s}", j.tries, j.why)), &mut bad);
            }
            let _cleared = std::fs::remove_file(rig.at("fake/bite.json"));
        }

        // the model change; a user's job runs meanwhile; nobody touches anything
        rig.job("job1")?;
        let key = format!("model:master:{model_b}");
        if fake {
            std::fs::write(rig.at("fake/model"), &model_b).map_err(|e| e.to_string())?;
        } else {
            let line = seat_cmd(&rig, &model_b);
            let _closed = rig.ask("surface.close", json!({"surface_id": seat}));
            let seat2 = rig.window(Some("master"), Some(line), "seat-b")?;
            rig.ask("surface.set_meta", json!({"surface_id": seat2, "agent": "claude", "agent_bin": rig.at("bin/claude")}))?;
        }
        rig.until("the renewal ends its run on the new model", wait, |r| Ok(row(&r.book(), &key).is_some_and(|j| j.state == "done" || j.state == "stopped")))?;
        let j = row(&rig.book(), &key).ok_or("no row")?;
        rig.note(&format!("model row: {} ({}, {} tries): {}", j.state, j.kind, j.tries, j.why));
        rig.until("the user's job ends", wait, |r| Ok(r.job_done("job1").is_some()))?;
        let job1 = rig.job_done("job1").ok_or("job1")?;
        let s2 = rig.rules();
        let wrote = s2 != s1;
        let nothing = !wrote && count(&s1, PLANTED) == 1 && j.state == "done" && j.files.is_empty() && j.why.ends_with("no case went wrong, nothing to mend");
        mark(&mut rig, "C1", c1_permanent(&keep, &s1, &s2), &mut bad);
        mark(&mut rig, "C2", c2_numbers(&s1, &s2), &mut bad);
        let status = rig.status();
        if wrote {
            mark(&mut rig, "MEND", match (count(&s1, PLANTED), count(&s2, PLANTED)) {
                (1, 0) => Ok("the planted wrong line stood there once and is gone".into()),
                (a, b) => Err(format!("the planted wrong line stood there {a} time(s) before the run and {b} after it")),
            }, &mut bad);
            let r = c3_archived(&rig.root, &s1);
            mark(&mut rig, "C3", r, &mut bad);
            mark(&mut rig, "C4", if j.state == "done" && !j.files.is_empty() && j.undo == "cys rules undo" {
                Ok(format!("row {key}: done, files {:?}, undo `{}`", j.files, j.undo))
            } else {
                Err(format!("row {key}: {} files {:?} undo `{}`", j.state, j.files, j.undo))
            }, &mut bad);
            let changed: Vec<String> = sums(&s0).into_iter().chain(sums(&s2)).filter(|(p, _)| s0.get(p) != s2.get(p)).map(|(p, _)| p).collect::<BTreeSet<_>>().into_iter().collect();
            let unnamed: Vec<&String> = changed.iter().filter(|p| !status.contains(p.as_str())).collect();
            mark(&mut rig, "C5", if unnamed.is_empty() && status.contains("undo") {
                Ok(format!("the answer names all {} changed files and the undo: {}", changed.len(), status.trim()))
            } else {
                Err(format!("the answer to \"did my rules change?\" misses {} of {} changed files {:?}{}: {}", unnamed.len(), changed.len(), unnamed,
                            if status.contains("undo") { "" } else { " and names no undo" }, status.trim()))
            }, &mut bad);
            let undone = rig.said(&j.undo);
            rig.note(&format!("undo `{}`: {}", j.undo, undone.lines().next().unwrap_or("")));
            let s3 = rig.rules();
            mark(&mut rig, "C6", c6_same(&s1, &s3), &mut bad);
            rig.note(&format!("status after the undo: {}", rig.status().trim()));
        } else {
            rig.note(&format!("the run wrote no new set ({}): MEND and C3-C6 NOT MEASURED in this run", j.why));
            if !nothing {
                bad.push("no new set".into());
            }
        }
        let (journal, delivered) = rig.written();
        let counted = typed(&journal, &delivered);
        let writes = counted.len().saturating_sub(writes0);
        rig.note(&format!("writer's journal: {} row(s), {} of them the timetable's snapshot line and not counted", journal.lines().count(), journal.lines().count() - counted.len()));
        let events = std::fs::read_to_string(rig.at("events.txt")).unwrap_or_default();
        let loud = loud_events(&events, &rig.windows);
        let (strange, screens) = (rig.strange.clone(), rig.screens);
        let seen = if events.is_empty() { Err(format!("NOT MEASURED: the event stream recorded nothing ({})", std::fs::read_to_string(rig.at("events.err")).unwrap_or_default().trim())) } else { Ok(()) };
        mark(&mut rig, "C7", seen.and_then(|_| c7_quiet(&strange, screens, writes)).and_then(|s| match loud.first() {
            None => Ok(format!("{s}; {} events, none a user sees", events.lines().count())),
            Some(l) => Err(format!("{} event(s) a user sees, first: {l}", loud.len())),
        }), &mut bad);
        let within = (job1.2..=job1.3).contains(&(j.at as f64));
        rig.note(&format!("the run's row was written at {} - {} the user's job ran ({:.0}..{:.0})", j.at, if within { "while" } else { "NOT while" }, job1.2, job1.3));

        // the control: the same job in the same world, the renewal stopped
        let stopped = rig.said("cys rules renewal stop");
        rig.note(&format!("control: `cys rules renewal stop`: {}", stopped.lines().next().unwrap_or("")));
        rig.job("job2")?;
        rig.until("the control job ends", wait, |r| Ok(r.job_done("job2").is_some()))?;
        let job2 = rig.job_done("job2").ok_or("job2")?;
        mark(&mut rig, "C8", c8_job(&job1, &job2).and_then(|s| if within { Ok(s) } else { Err(format!("{s}; but the run did not fall in the job's time")) }), &mut bad);

        // each check bites on a broken copy
        let mut broken = s2.clone();
        let mut longer = s2.clone();
        if let Some(k) = permanent_lines().iter().find(|k| k.chars().count() >= 30 && count(&s2, k) > 0) {
            for t in broken.values_mut() {
                *t = t.replacen(&format!("{k}\n"), "", 1);
            }
            for t in longer.values_mut() {
                *t = t.replacen(&format!("{k}\n"), &format!("{k} Words added.\n"), 1);
            }
        }
        bites(&mut rig, "C1", c1_permanent(&keep, &s1, &broken), &mut bad);
        bites(&mut rig, "C1 words added", c1_permanent(&keep, &s1, &longer), &mut bad);
        let mut broken = s1.clone();
        if let Some((p, l)) = number_lines(&s1).first().cloned() {
            let t = broken[&p].replacen(&l, &l.replacen(|c: char| c.is_ascii_digit(), "9", 1).replacen('9', "99", 1), 1);
            broken.insert(p, t);
        }
        bites(&mut rig, "C2", c2_numbers(&s1, &broken), &mut bad);
        let mut broken = s1.clone();
        if let Some((_, t)) = broken.iter_mut().next() {
            t.push(' ');
        }
        let r = c3_archived(&rig.root, &broken);
        bites(&mut rig, "C3", r, &mut bad);
        bites(&mut rig, "C6", c6_same(&s1, &broken), &mut bad);
        bites(&mut rig, "C7", c7_quiet(&[String::from("the beginner's screen changed: one line more")], 1, 0), &mut bad);
        // another scheduled line beside the snapshot's: only the snapshot's own is left out
        let row = |id: &str| format!("{}\n{}\n", json!({"rec": "writing", "origin": "schedule", "id": id, "digest": id}), json!({"rec": "terminal", "id": id}));
        let sent = |id: &str, text: &str| format!("{}\n", json!({"origin": "schedule", "sha256": id, "preview": text}));
        let (snapshot, other) = ("[heartbeat] phoenix 세대 스냅샷 정기화(6h·P2-4) — 손상 치유", "[heartbeat] another job");
        let two = typed(&(row("a") + &row("b")), &(sent("a", snapshot) + &sent("b", other)));
        bites(&mut rig, "C7 typed", c7_quiet(&[], 1, two.len()), &mut bad);
        // the daemon's own lines again, for a gate that made no window: each of them must come out loud
        bites(&mut rig, "C7 window", match loud_events(&events, &BTreeSet::new()).first() {
            None => Ok("a window the gate did not make was not seen".into()),
            Some(l) => Err(l.to_string()),
        }, &mut bad);
        let mut more = job2.clone();
        more.0.push_str("601\n");
        bites(&mut rig, "C8", c8_job(&job1, &more), &mut bad);

        let calls = std::fs::read_to_string(rig.at("fake/calls.jsonl")).unwrap_or_default();
        let bare = calls.lines().filter(|l| !(l.contains("\"--tools\",\"\"") && l.contains("--no-session-persistence"))).count();
        if fake {
            mark(&mut rig, "HIDDEN", if bare == 0 && !calls.is_empty() {
                Ok(format!("{} model calls, each without tools, settings, MCP or session", calls.lines().count()))
            } else {
                Err(format!("{bare} of {} calls with tools, settings or a session", calls.lines().count()))
            }, &mut bad);
        }
        rig.note(&format!("calls: {}; status at the end: {}", calls.lines().count(), rig.status().trim()));
        for (from, to) in [("daemon.log", "daemon.log"), ("fake/calls.jsonl", "calls.jsonl"), ("events.txt", "events.txt"), ("pack/round/_archive/rules-renewal.json", "book.json")] {
            let _copied = std::fs::copy(rig.at(from), rig.out.join(to));
        }
        rig.note(&match (bad.is_empty(), nothing) {
            (false, _) => format!("RESULT FAIL: {}", bad.join(", ")),
            (true, true) => "RESULT NOTHING TO MEND: neither pass nor fail; the one case that counts here went right, once; MEND and C3 to C6 were not measured".to_string(),
            (true, false) => "RESULT PASS: all checks".to_string(),
        });
        if bad.is_empty() {
            Ok(if nothing { End::Nothing } else { End::Pass })
        } else {
            Err(format!("{} (see {}/result.txt)", bad.join(", "), rig.out.display()))
        }
    }
}
