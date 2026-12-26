// Stand-in for Claude Code (A9421, trial only): no network, no account. It runs the SessionStart hook and the status line by the very commands the service
// registered (got/cmd-hook, got/cmd-status), through the shell Claude uses: CLAUDE_CODE_GIT_BASH_PATH -c on Windows, /bin/sh -c elsewhere; one JSON line on stdin.
// Each running stand-in writes that line into a file of its OWN, got/in-<pid>.json. Only where got/shared exists do all write into the ONE got/in.json, as they did up to run 6 (the control of run 7).
// got/log, times in ms: START, BEGIN (the input is written, the command starts now), READ (the hook has read its input, seen by the place in the file both hold), RAN (it has ended); each names the conversation the input named then.
// /clear = a new conversation whose file is not there yet when the hook runs. /compact = the hook with source compact. /elsewhere = a new conversation in another project's folder. /report = one more answer with its status line. /probe = the probe script. /exit ends.
use std::{env, fs, io::{Read, Seek, Write}, path::{Path, PathBuf}, process::{Command, Stdio}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
struct C { got: PathBuf, dir: PathBuf, cwd: String, id: String, n: u32 }
fn now() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() }
fn named(p: &Path) -> String { fs::read_to_string(p).ok().and_then(|s| s.split("\"session_id\":\"").nth(1).and_then(|r| r.split('"').next()).map(String::from)).unwrap_or("NOTHING".into()) }
fn put(p: &Path, s: &str) { fs::OpenOptions::new().create(true).append(true).open(p).unwrap().write_all(s.as_bytes()).unwrap() }
fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }
impl C {
    fn note(&self, k: &str, v: &str) { put(&self.got.join("log"), &format!("{}|{}|surface:{}|{}|{}\n", now(), std::process::id(), env::var("CYS_SURFACE_ID").unwrap_or("?".into()), k, v)) }
    fn file(&self) -> PathBuf { self.dir.join(format!("{}.jsonl", self.id)) }
    fn fresh(&mut self) { self.n += 1; self.id = format!("c1ea{:04}-0000-4000-8000-{:012}", self.n, std::process::id()) }
    fn run(&self, what: &str, src: &str) {
        let cmd = fs::read_to_string(self.got.join(format!("cmd-{what}"))).unwrap_or_default();
        let f = self.file(); let input = self.got.join(if self.got.join("shared").exists() { "in.json".into() } else { format!("in-{}.json", std::process::id()) });
        fs::write(&input, format!("{{\"session_id\":\"{}\",\"transcript_path\":\"{}\",\"cwd\":\"{}\",\"hook_event_name\":\"SessionStart\",\"source\":\"{}\",\"model\":{{\"id\":\"claude-haiku-5-5\",\"display_name\":\"Haiku\"}},\"workspace\":{{\"current_dir\":\"{}\"}},\"context_window\":{{\"used_percentage\":3}}}}\n", self.id, esc(&f.to_string_lossy()), esc(&self.cwd), src, esc(&self.cwd))).unwrap();
        let shell = if cfg!(windows) { env::var("CLAUDE_CODE_GIT_BASH_PATH").unwrap_or("NO-GIT-BASH-PATH".into()) } else { "/bin/sh".into() };
        let out = fs::OpenOptions::new().create(true).append(true).open(self.got.join(format!("{what}.out"))).unwrap();
        let there = f.exists(); let t = Instant::now(); let place = input.file_name().unwrap().to_string_lossy().into_owned();
        let mut eye = fs::File::open(&input).unwrap(); // the command gets a second handle of the same open file: when it reads, the place moves for both
        let mut p = Command::new(&shell); p.arg("-c").arg(cmd.trim()).stdin(Stdio::from(eye.try_clone().unwrap()));
        self.note("BEGIN", &format!("{what} source={src} input={place} names={}", self.id));
        let r = if what == "probe" { // through a pipe: on Windows the shell and a native program overwrite each other in one open file (run 51948170104)
            p.stderr(Stdio::inherit()).output().map(|o| { (&out).write_all(&o.stdout).unwrap(); o.status })
        } else {
            p.stdout(out.try_clone().unwrap()).stderr(out).spawn().and_then(|mut child| {
                let mut unread = what == "hook";
                loop {
                    let end = child.try_wait()?;
                    if unread && eye.stream_position()? > 0 { unread = false; self.note("READ", &format!("{what} source={src} input={place} names={}", named(&input))) }
                    if let Some(s) = end { break Ok(s) }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        self.note("RAN", &format!("{what} source={src} conversation={} file there={there} rc={:?} {:.1}s input={place} names={} shell={shell}", self.id, r.map(|s| s.code()), t.elapsed().as_secs_f32(), named(&input)));
    }
    fn talk(&self, what: &str) {
        let c = esc(&self.cwd); let ts = "2026-12-26T12:00:00.000Z";
        put(&self.file(), &format!("{{\"type\":\"user\",\"sessionId\":\"{0}\",\"cwd\":\"{c}\",\"timestamp\":\"{ts}\",\"message\":{{\"role\":\"user\",\"content\":\"{what}\"}}}}\n{{\"type\":\"assistant\",\"sessionId\":\"{0}\",\"cwd\":\"{c}\",\"timestamp\":\"{ts}\",\"message\":{{\"role\":\"assistant\",\"content\":\"made up\",\"model\":\"claude-haiku-5-5\"}}}}\n", self.id));
    }
}
fn ready() { print!("\r\n────\r\n❯ \r\n────\r\n  ⏵⏵ bypass permissions on (shift+tab to cycle)\r\n"); std::io::stdout().flush().unwrap() }
fn main() {
    let a: Vec<String> = env::args().skip(1).collect();
    if a.first().is_some_and(|x| x == "--version" || x == "-v") { println!("2.1.282 (Claude Code)"); return }
    raw();
    let home = PathBuf::from(env::var("A9421_HOME").or(env::var("HOME")).or(env::var("USERPROFILE")).unwrap());
    let cwd = env::current_dir().unwrap().to_string_lossy().into_owned();
    let cfg = env::var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or(home.join(".claude"));
    let comp: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let dir = cfg.join("projects").join(comp); fs::create_dir_all(&dir).unwrap(); fs::create_dir_all(home.join("got")).unwrap();
    let mut c = C { got: home.join("got"), dir, cwd, id: String::new(), n: 0 };
    c.note("START", &a.join(" "));
    let resume = a.iter().position(|x| x == "--resume").and_then(|i| a.get(i + 1)).cloned();
    match &resume { Some(i) => c.id = i.clone(), None => c.fresh() }
    if resume.is_some() && !c.file().exists() { println!("No conversation found with session ID: {}", c.id); c.note("REFUSED", &c.id.clone()); std::process::exit(1) }
    ready(); // the prompt stands first, as with the real one: a slow start hook must not look like a program that never came up
    c.run("hook", if resume.is_some() { "resume" } else { "startup" });
    if resume.is_none() { c.talk("made up") }
    c.run("status", "status"); c.note("READY", &c.id.clone()); ready();
    let (mut b, mut k, mut paste) = ([0u8; 4096], Vec::<u8>::new(), false); let mut inp = std::io::stdin().lock();
    while let Ok(n) = inp.read(&mut b) {
        if n == 0 { break }
        for &x in &b[..n] {
            k.push(x);
            if k.ends_with(b"\x1b[200~") { paste = true; k.truncate(k.len() - 6) }
            if k.ends_with(b"\x1b[201~") { paste = false; k.truncate(k.len() - 6) }
            if x != b'\r' || paste { continue }
            k.pop(); let line = String::from_utf8_lossy(&k).trim().to_string(); k.clear();
            match line.as_str() {
                "/exit" => { c.note("EXIT", &c.id.clone()); return }
                "/clear" => { c.fresh(); c.note("CLEAR", &c.id.clone()); c.note("FILE", &c.file().to_string_lossy()); c.run("hook", "clear"); c.talk("after the clear"); c.run("status", "status"); c.note("CLEARED", &c.id.clone()) }
                "/compact" => { c.run("hook", "compact"); c.run("status", "status"); c.note("COMPACTED", &c.id.clone()) } // the conversation stays the same one
                "/elsewhere" => { let mut d = c.dir.clone().into_os_string(); d.push("-elsewhere"); c.dir = d.into(); fs::create_dir_all(&c.dir).unwrap(); c.fresh(); c.talk("in another project"); c.run("status", "status"); c.note("ELSEWHERE", &c.id.clone()) } // a conversation that lies in ANOTHER project's folder; the working folder stays
                "/report" => { c.talk("more"); c.run("status", "status") }
                "/probe" => { c.run("probe", "probe"); c.note("PROBED", "") }
                "" => continue,
                t => { c.note("TYPED", &format!("{} bytes", t.len())); c.talk(&t.chars().map(|x| match x { '\\' => "\\\\".into(), '"' => "\\\"".into(), '\n' | '\r' => "\\n".into(), '\t' => "\\t".into(), x if x < ' ' => String::new(), x => x.to_string() }).collect::<String>()) }
            }
            ready();
        }
    }
    c.note("END-OF-INPUT", &c.id.clone());
}
#[cfg(windows)]
fn raw() { // key by key, as the real one reads: no line input, no echo, no processed input; terminal sequences on
    unsafe extern "system" { fn GetStdHandle(n: u32) -> *mut std::ffi::c_void; fn GetConsoleMode(h: *mut std::ffi::c_void, m: *mut u32) -> i32; fn SetConsoleMode(h: *mut std::ffi::c_void, m: u32) -> i32; fn SetConsoleOutputCP(n: u32) -> i32; }
    unsafe { SetConsoleOutputCP(65001); let h = GetStdHandle(-10i32 as u32); let mut m = 0; if GetConsoleMode(h, &mut m) != 0 { SetConsoleMode(h, (m & !7) | 0x200); } }
}
#[cfg(not(windows))]
fn raw() { let _ = Command::new("/bin/stty").args(["raw", "-echo", "opost", "onlcr"]).status(); }
