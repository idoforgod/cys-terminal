// Stand-in for Claude Code (A9421, trial only): no network, no account. It runs the SessionStart hook and the status line by the very commands the service
// registered (got/cmd-hook, got/cmd-status), through the shell Claude uses: CLAUDE_CODE_GIT_BASH_PATH -c on Windows, /bin/sh -c elsewhere; one JSON line on stdin.
// Each running stand-in writes that line into a file of its OWN, got/in-<pid>.json. Only where got/shared exists do all write into the ONE got/in.json, as they did up to run 6 (the control of run 7).
// got/log, times in ms: START, BEGIN (the input is written, the command starts now), READ (the hook has read its input, seen by the place in the file both hold), RAN (it has ended); each names the conversation the input named then.
// The hook's words come through a pipe, as the real one takes them, and are written in one piece: got/hook.out, a line "#WORDS <seat> ... bytes= whole=" and then the words; its error words the same way in got/hook.err.
// SCREEN = where the cursor stands after the prompt is drawn: the service types into a head's window only when the prompt mark stands in the cursor's row, and the real one leaves its cursor there (measured on three real seats, 12-26).
// got/hand-<seat number> = a line given by hand, when the service did not type it (noted as HAND): then the job can still measure what comes after it.
// /clear = a new conversation whose file is not there yet when the hook runs. /compact = the hook with source compact. /elsewhere = a new conversation in another project's folder. /report = one more answer with its status line. /probe = the probe script. /exit ends.
use std::{env, fs, io::{Read, Seek, Write}, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{Arc, Mutex, mpsc}, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
struct C { got: PathBuf, dir: PathBuf, cwd: String, id: String, n: u32 }
fn now() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() }
fn named(p: &Path) -> String { fs::read_to_string(p).ok().and_then(|s| s.split("\"session_id\":\"").nth(1).and_then(|r| r.split('"').next()).map(String::from)).unwrap_or("NOTHING".into()) }
fn put(p: &Path, s: &str) { fs::OpenOptions::new().create(true).append(true).open(p).unwrap().write_all(s.as_bytes()).unwrap() }
fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }
// reads a pipe to its end in a thread of its own; what has come so far can be taken at any time
fn drain(mut r: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, thread::JoinHandle<()>) {
    let all = Arc::new(Mutex::new(Vec::new())); let put = all.clone();
    (all, thread::spawn(move || { let mut b = [0u8; 8192]; while let Ok(n) = r.read(&mut b) { if n == 0 { break } put.lock().unwrap().extend_from_slice(&b[..n]) } }))
}
impl C {
    fn seat(&self) -> String { env::var("CYS_SURFACE_ID").unwrap_or("?".into()) }
    fn note(&self, k: &str, v: &str) { put(&self.got.join("log"), &format!("{}|{}|surface:{}|{}|{}\n", now(), std::process::id(), env::var("CYS_SURFACE_ID").unwrap_or("?".into()), k, v)) }
    fn file(&self) -> PathBuf { self.dir.join(format!("{}.jsonl", self.id)) }
    fn fresh(&mut self) { self.n += 1; self.id = format!("c1ea{:04}-0000-4000-8000-{:012}", self.n, std::process::id()) }
    fn run(&self, what: &str, src: &str) {
        let cmd = fs::read_to_string(self.got.join(format!("cmd-{what}"))).unwrap_or_default();
        let f = self.file(); let input = self.got.join(if self.got.join("shared").exists() { "in.json".into() } else { format!("in-{}.json", std::process::id()) });
        fs::write(&input, format!("{{\"session_id\":\"{}\",\"transcript_path\":\"{}\",\"cwd\":\"{}\",\"hook_event_name\":\"SessionStart\",\"source\":\"{}\",\"model\":{{\"id\":\"claude-haiku-5-5\",\"display_name\":\"Haiku\"}},\"workspace\":{{\"current_dir\":\"{}\"}},\"context_window\":{{\"used_percentage\":3}}}}\n", self.id, esc(&f.to_string_lossy()), esc(&self.cwd), src, esc(&self.cwd))).unwrap();
        let shell = if cfg!(windows) { env::var("CLAUDE_CODE_GIT_BASH_PATH").unwrap_or("NO-GIT-BASH-PATH".into()) } else { "/bin/sh".into() };
        let there = f.exists(); let t = Instant::now(); let place = input.file_name().unwrap().to_string_lossy().into_owned();
        let mut eye = fs::File::open(&input).unwrap(); // the command gets a second handle of the same open file: when it reads, the place moves for both
        let mut p = Command::new(&shell); p.arg("-c").arg(cmd.trim()).stdin(Stdio::from(eye.try_clone().unwrap()));
        self.note("BEGIN", &format!("{what} source={src} input={place} names={}", self.id));
        let r = if what == "probe" { // through a pipe: on Windows the shell and a native program overwrite each other in one open file (run 51948170104)
            p.stderr(Stdio::inherit()).output().map(|o| { fs::OpenOptions::new().create(true).append(true).open(self.got.join("probe.out")).unwrap().write_all(&o.stdout).unwrap(); o.status })
        } else {
            p.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().and_then(|mut child| {
                let (said, one) = drain(child.stdout.take().unwrap()); let (errors, two) = drain(child.stderr.take().unwrap());
                let mut unread = what == "hook";
                let end = loop {
                    let end = child.try_wait()?;
                    if unread && eye.stream_position()? > 0 { unread = false; self.note("READ", &format!("{what} source={src} input={place} names={}", named(&input))) }
                    if let Some(s) = end { break s }
                    thread::sleep(Duration::from_millis(5));
                };
                let after = Instant::now(); while !(one.is_finished() && two.is_finished()) && after.elapsed().as_secs() < 5 { thread::sleep(Duration::from_millis(5)) } // a child the hook left behind may still hold the pipe
                let whole = one.is_finished() && two.is_finished();
                for (words, file) in [(said, format!("{what}.out")), (errors, format!("{what}.err"))] {
                    let words = words.lock().unwrap().clone(); let mut block = format!("#WORDS surface:{} {} source={src} bytes={} whole={whole}\n", self.seat(), std::process::id(), words.len()).into_bytes();
                    block.extend_from_slice(&words); block.push(b'\n'); fs::OpenOptions::new().create(true).append(true).open(self.got.join(file))?.write_all(&block)?
                }
                Ok(end)
            })
        };
        self.note("RAN", &format!("{what} source={src} conversation={} file there={there} rc={:?} {:.1}s input={place} names={} shell={shell}", self.id, r.map(|s| s.code()), t.elapsed().as_secs_f32(), named(&input)));
    }
    fn talk(&self, what: &str) {
        let c = esc(&self.cwd); let ts = "2026-12-26T12:00:00.000Z";
        put(&self.file(), &format!("{{\"type\":\"user\",\"sessionId\":\"{0}\",\"cwd\":\"{c}\",\"timestamp\":\"{ts}\",\"message\":{{\"role\":\"user\",\"content\":\"{what}\"}}}}\n{{\"type\":\"assistant\",\"sessionId\":\"{0}\",\"cwd\":\"{c}\",\"timestamp\":\"{ts}\",\"message\":{{\"role\":\"assistant\",\"content\":\"made up\",\"model\":\"claude-haiku-5-5\"}}}}\n", self.id));
    }
}
const BOX: &str = "\r\x1b[J\r\n────────────────────────────────────────\r\n❯\u{a0}\r\n────────────────────────────────────────\r\n  a made-up stand-in, no model behind it\r\n  ⏵⏵ bypass permissions on (shift+tab to cycle)\r\x1b[3A\x1b[2C"; // the layout of the real one; the last two moves put the cursor behind the mark
impl C { fn ready(&self) { print!("{BOX}"); std::io::stdout().flush().unwrap(); self.note("SCREEN", &cursor()) } }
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
    c.ready(); // the prompt stands first, as with the real one: a slow start hook must not look like a program that never came up
    c.run("hook", if resume.is_some() { "resume" } else { "startup" });
    if resume.is_none() { c.talk("made up") }
    c.run("status", "status"); c.note("READY", &c.id.clone()); c.ready();
    let (ask, asked) = mpsc::channel::<()>(); let (tx, rx) = mpsc::channel::<Vec<u8>>(); // the keyboard is read only when this program waits for a line, as before; the thread is there so that the hand can be looked at meanwhile
    thread::spawn(move || { let mut inp = std::io::stdin().lock(); let mut b = [0u8; 4096]; while asked.recv().is_ok() { match inp.read(&mut b) { Ok(n) if n > 0 => if tx.send(b[..n].to_vec()).is_err() { break }, _ => break } } });
    let (mut k, mut paste, mut waiting) = (Vec::<u8>::new(), false, false); let hand = c.got.join(format!("hand-{}", c.seat()));
    loop {
        if !waiting { waiting = ask.send(()).is_ok() }
        let chunk = match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(v) => { waiting = false; v }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => match fs::read_to_string(&hand) { Ok(l) if l.ends_with('\n') => { fs::rename(&hand, c.got.join(format!("hand-taken-{}-{}", c.seat(), now()))).unwrap(); c.note("HAND", l.trim()); k.clear(); paste = false; format!("{}\r", l.trim()).into_bytes() } _ => continue },
        };
        for x in chunk {
            k.push(x);
            if k.ends_with(b"\x1b[200~") { paste = true; k.truncate(k.len() - 6) }
            if k.ends_with(b"\x1b[201~") { paste = false; k.truncate(k.len() - 6) }
            if x != b'\r' || paste { continue }
            k.pop(); let line = String::from_utf8_lossy(&k).trim().to_string(); k.clear();
            match line.as_str() {
                "/exit" => { c.note("EXIT", &c.id.clone()); print!("\r\x1b[J"); std::io::stdout().flush().unwrap(); return }
                "/clear" => { c.fresh(); c.note("CLEAR", &c.id.clone()); c.note("FILE", &c.file().to_string_lossy()); c.run("hook", "clear"); c.talk("after the clear"); c.run("status", "status"); c.note("CLEARED", &c.id.clone()) }
                "/compact" => { c.run("hook", "compact"); c.run("status", "status"); c.note("COMPACTED", &c.id.clone()) } // the conversation stays the same one
                "/elsewhere" => { let mut d = c.dir.clone().into_os_string(); d.push("-elsewhere"); c.dir = d.into(); fs::create_dir_all(&c.dir).unwrap(); c.fresh(); c.talk("in another project"); c.run("status", "status"); c.note("ELSEWHERE", &c.id.clone()) } // a conversation that lies in ANOTHER project's folder; the working folder stays
                "/report" => { c.talk("more"); c.run("status", "status") }
                "/probe" => { c.run("probe", "probe"); c.note("PROBED", "") }
                "" => continue,
                t => { let from = t.find("[test]").unwrap_or(0); c.note("TYPED", &format!("{} bytes: {}", t.len(), t[from..].chars().take(70).map(|x| if x < ' ' || x == '|' { ' ' } else { x }).collect::<String>())); c.talk(&t.chars().map(|x| match x { '\\' => "\\\\".into(), '"' => "\\\"".into(), '\n' | '\r' => "\\n".into(), '\t' => "\\t".into(), x if x < ' ' => String::new(), x => x.to_string() }).collect::<String>()) }
            }
            c.ready();
        }
    }
    c.note("END-OF-INPUT", &c.id.clone());
}
#[cfg(any(windows, look))] // --cfg look: only to have this part read by the compiler on a Mac too
unsafe extern "system" {
    fn GetStdHandle(n: u32) -> *mut std::ffi::c_void; fn GetConsoleMode(h: *mut std::ffi::c_void, m: *mut u32) -> i32; fn SetConsoleMode(h: *mut std::ffi::c_void, m: u32) -> i32; fn SetConsoleOutputCP(n: u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: *mut std::ffi::c_void, i: *mut [i16; 11]) -> i32; fn ReadConsoleOutputCharacterW(h: *mut std::ffi::c_void, t: *mut u16, n: u32, at: u32, read: *mut u32) -> i32;
}
#[cfg(any(windows, look))]
#[cfg_attr(look, allow(dead_code))]
mod win { // key by key, as the real one reads: no line input, no echo, no processed input; terminal sequences on, for what is read AND for what is written (without the second the cursor's moves would stand on the screen as text)
    use super::*;
    pub fn raw() { unsafe {
        SetConsoleOutputCP(65001); let mut m = 0; let h = GetStdHandle(-10i32 as u32); if GetConsoleMode(h, &mut m) != 0 { SetConsoleMode(h, (m & !7) | 0x200); }
        let h = GetStdHandle(-11i32 as u32); if GetConsoleMode(h, &mut m) != 0 { SetConsoleMode(h, m | 5); }
    } }
    pub fn cursor() -> String { unsafe { // CONSOLE_SCREEN_BUFFER_INFO: size, cursor (x, y), attributes, window, largest window: 11 numbers of 16 bits; a COORD goes by value as one number of 32 bits, x low
        let h = GetStdHandle(-11i32 as u32); let (mut m, mut i, mut t, mut n) = (0, [0i16; 11], [0u16; 1], 0);
        if GetConsoleMode(h, &mut m) == 0 || GetConsoleScreenBufferInfo(h, &mut i) == 0 { return "the console does not say".into() }
        ReadConsoleOutputCharacterW(h, t.as_mut_ptr(), 1, (i[3] as u16 as u32) << 16, &mut n);
        format!("sequences={} column={} row={} first in that row=U+{:04X}", m & 4 != 0, i[2], i[3], t[0])
    } }
}
#[cfg(windows)]
use win::{cursor, raw};
#[cfg(not(windows))]
fn cursor() -> String { "not asked here".into() }
#[cfg(not(windows))]
fn raw() { let _ = Command::new("/bin/stty").args(["raw", "-echo", "opost", "onlcr"]).status(); }
