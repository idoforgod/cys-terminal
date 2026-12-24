//! CEO A5982: the fence of the operating system around a codex or gemini REVIEWER. Claude's reviewers have hooks that see every step; these two programs have none we can
//! trust, so the system holds them: they read everything, write only where a review needs it, and talk only to the two doors of this module.
//!
//! `cys launch-agent` types `cys seat-fence --role R --agent A -- <program and its words>` ([`behind`]). That process stays in the window as the parent of the program and
//! keeps both doors: one to the hosts of the program's own model, one to the daemon. The second one is the only way to the daemon, so every call from inside is the call
//! of this window, also from a process that cut itself loose, and no other department's daemon can be reached.
//!
//! - Mac: no fence = the seat does not start (a planted write and a planted connection are tried before every start).
//! - Linux: writes by Landlock (5.13), connections from 6.7 on. Windows: only the switches of the programs. What is missing is said in one line; the seat starts.
//! - Reading the web is off, on for one named review: `cys launch-agent --web-for <review id>`.
//! - The owner's own additions (a host after an update, a local service): `~/.cys/local/reviewer-fence.txt`, lines `host <name>` and `port <number>`.

use std::path::{Path, PathBuf};

/// Set by the fence for the program inside: `<socket of the daemon>\n<socket of the door>`.
pub const ENV_DOOR: &str = "CYS_FENCE_DOOR";
pub const OWN_LIST: &str = ".cys/local/reviewer-fence.txt";

pub struct Program {
    pub agent: &'static str,
    /// The word the program is started with.
    pub word: &'static str,
    /// Its own folder in the home folder: it must be able to write there ...
    pub folder: &'static str,
    /// ... but not its settings, its hooks and its program files.
    pub closed: &'static [&'static str],
    /// Its model and its login. Measured 2026-12-20; nothing else is needed for a review.
    pub hosts: &'static [&'static str],
}

pub const PROGRAMS: &[Program] = &[
    Program {
        agent: "codex",
        word: "codex",
        folder: ".codex",
        closed: &["config.toml", "hooks.json", "AGENTS.md", "rules", "plugins", "skills", "packages", "vendor_imports", "computer-use", "code-review-plugin"],
        hosts: &["chatgpt.com", "auth.openai.com"],
    },
    Program {
        agent: "gemini",
        word: "agy",
        folder: ".gemini",
        closed: &["config", "sandbox", "antigravity-cli/settings.json", "antigravity-cli/hooks.json", "antigravity-cli/bin", "antigravity-cli/builtin", "antigravity-cli/skills", "antigravity-cli/plugins", "antigravity-cli/mcp", "antigravity-cli/plugin_cli_shims"],
        hosts: &["daily-cloudcode-pa.googleapis.com", "aicode.googleapis.com", "www.googleapis.com", "oauth2.googleapis.com"],
    },
];

/// The program this seat's fence is for; `None` = no fence (another role, or claude with its own hooks).
pub fn program(role: &str, agent: &str) -> Option<&'static Program> {
    PROGRAMS.iter().find(|p| p.agent == agent && crate::reviewer_fence::is_reviewer(role))
}

/// The words that switch off what runs at the model maker's and the system cannot see: web reading and account connectors. gemini has no such word; a hook in `hooks` refuses it.
/// 0.15.6 S13: codex never asks about an update here, in a review with the web neither: the fence would refuse the installer, and the question swallows the rules of the seat.
fn switches(p: &Program, web: bool, hooks: &str) -> Vec<String> {
    let words: &[&str] = match (p.agent, web) {
        ("codex", true) => &["-c", "check_for_update_on_startup=false"],
        (_, true) => &[],
        ("codex", _) => &["-c", "check_for_update_on_startup=false", "-c", "web_search=disabled", "--disable", "apps", "--disable", "plugins"],
        _ => &["--add-dir", hooks],
    };
    words.iter().map(|w| w.to_string()).collect()
}

fn is_program(p: &Program, word: &str) -> bool {
    let name = word.trim_matches(['"', '\'']).rsplit(['/', '\\']).next().unwrap_or_default();
    [name, name.trim_end_matches(".exe"), name.trim_end_matches(".cmd")].contains(&p.word)
}

/// Where the program word stands in a line a shell will read: after `NAME=value` words and after the last `; ` of what stands before the program.
fn program_word(p: &Program, line: &str) -> Option<std::ops::Range<usize>> {
    let mut at = 0;
    let mut hit = None;
    for word in line.split(' ') {
        if hit.is_none() || line[..at].ends_with("; ") {
            let front = line[..at].rsplit("; ").next().unwrap_or_default();
            // `CODEX_HOME="/x/codex"` ends in the program's name and is a setting, not the program
            let setting = word.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
            // a value in quotes may hold spaces: a word inside it is no word of the line, and only what stands outside is looked at
            let inside = front.matches('"').count() % 2 == 1;
            let outside: String = front.split('"').step_by(2).collect();
            if !setting && !inside && is_program(p, word) && outside.split_whitespace().all(|w| w.contains('=')) {
                hit = Some(at..at + word.len());
            }
        }
        at += word.len() + 1;
    }
    hit
}

/// The same in the line PowerShell reads: `& '<path>' <args>` (cys.rs windows_agy_launch). The path may hold spaces, and the quote itself written twice.
fn called_program(p: &Program, line: &str) -> Option<std::ops::Range<usize>> {
    let quote = line.strip_prefix("& ")?.chars().next().filter(|c| "'\"".contains(*c))?;
    let mut end = 3;
    loop {
        end += line[end..].find(quote)? + 1;
        if !line[end..].starts_with(quote) {
            break;
        }
        end += 1;
    }
    (is_program(p, &line[2..end]) && (end == line.len() || line[end..].starts_with(' '))).then_some(2..end)
}

/// What is typed into the window of a fenced seat, made from what would be typed without the fence. `Err` = the program word was not found; on the Mac the seat does not start then.
pub fn behind(line: &str, role: &str, agent: &str, web: Option<&str>, cys: &str, windows: bool, hooks: &str) -> Result<String, String> {
    let Some(p) = program(role, agent) else { return Ok(line.to_string()) };
    let word = program_word(p, line).or_else(|| called_program(p, line).filter(|_| windows)).ok_or_else(|| format!("{} 의 시작 줄에서 프로그램 이름을 찾지 못했습니다.", p.agent))?;
    if windows {
        let quoted = |w: String| if w.contains([' ', '\\']) { format!("\"{w}\"") } else { w };
        let words: String = switches(p, web.is_some(), hooks).into_iter().map(|w| format!(" {}", quoted(w))).collect();
        return Ok(format!("{}{words}{}", &line[..word.end], &line[word.end..]));
    }
    let web = web.map(|id| format!(" --web-for {id}")).unwrap_or_default();
    Ok(format!("{}\"{cys}\" seat-fence --role {role} --agent {agent}{web} -- {}", &line[..word.start], &line[word.start..]))
}

/// What the window says on Windows before a fenced seat starts: `line` = without the fence, `typed` = what is really typed.
/// The web switch itself is asked for (codex its word, gemini its hook folder): codex gets another word in every review, also in one that may read the web.
pub fn said_on_windows(line: &str, typed: &str) -> &'static str {
    let hooks = |l: &str| l.matches(" --add-dir ").count();
    if !typed.contains(" web_search=disabled") && hooks(typed) == hooks(line) {
        return "Windows 에서는 이 좌석이 파일을 쓰거나 인터넷에 연결하는 것을 막지 못합니다. 웹 도구도 끄지 않았습니다."; // no switch in it: a review that may read the web, or a line that starts no program we know
    }
    "Windows 에서는 이 좌석이 파일을 쓰거나 인터넷에 연결하는 것을 막지 못합니다. 웹 도구만 끄고 시작합니다."
}

/// A review id as it may stand in a typed line.
pub fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// One row in the ledger `cys refusals` shows. `false` = it could not be written.
pub fn noted(role: &str, name: &str, outcome: &str, why: &str) -> bool {
    let (pack, check) = (crate::pack::pack_dir(), crate::refusing_checks::REVIEWER_FENCE);
    crate::refusing_checks::count(&pack, check, name, outcome, role, why).is_ok()
}

/// For the daily report of the head: a host that a fence refused for the first time in the last day. After an update of the program this is how a broken reviewer shows.
pub fn news(fences: &Path, now: u64) -> Vec<String> {
    let mut lines = Vec::new();
    for seat in std::fs::read_dir(fences).into_iter().flatten().flatten() {
        let log = ["door.old.log", "door.log"].map(|f| std::fs::read_to_string(seat.path().join(f)).unwrap_or_default()).concat();
        let mut first = std::collections::BTreeMap::new();
        for (at, host) in log.lines().filter_map(|l| l.split_once(" refused ")) {
            first.entry(host.to_string()).or_insert(at.parse::<u64>().unwrap_or(0));
        }
        let hosts: Vec<String> = first.into_iter().filter(|(_, at)| at + 86_400 > now).map(|(h, _)| h).collect();
        if !hosts.is_empty() {
            lines.push(format!(
                "검토자 울타리 {}: 처음 보는 곳으로 가는 연결을 막았습니다: {}. 검토가 잘 되면 그대로 두고, 프로그램 업데이트 뒤 검토가 안 되면 ~/{OWN_LIST} 에 `host <이름>` 을 적고 그 자리를 다시 시작하세요.",
                seat.file_name().to_string_lossy(),
                hosts.join(", ")
            ));
        }
    }
    lines.sort();
    lines
}

/// Where a client connects for `socket`: inside a fence its own daemon stands behind the door; every other address is tried as it is (and the system refuses it).
pub fn way(socket: &Path) -> PathBuf {
    way_in(socket, std::env::var(ENV_DOOR).ok().as_deref())
}

fn way_in(socket: &Path, door: Option<&str>) -> PathBuf {
    match door.and_then(|d| d.split_once('\n')) {
        Some((real, door)) if Path::new(real) == socket => PathBuf::from(door),
        _ => socket.to_path_buf(),
    }
}

/// The owner's own additions. A line that says neither is left out.
fn own_list(text: &str) -> (Vec<String>, Vec<u16>) {
    let (mut hosts, mut ports) = (Vec::new(), Vec::new());
    for line in text.lines() {
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["host", h, ..] => hosts.push(h.to_ascii_lowercase()),
            ["port", n, ..] => ports.extend(n.parse::<u16>().ok()),
            _ => {}
        }
    }
    (hosts, ports)
}

/// gemini's hook: it gets one tool call as JSON and answers. Anything that names a web tool is refused, and so is what cannot be read.
pub fn web_hook(input: &str) -> &'static str {
    let name = serde_json::from_str::<serde_json::Value>(input).ok().and_then(|v| {
        ["/toolCall/name", "/tool_call/name", "/tool_name", "/name"].iter().find_map(|p| v.pointer(p)).and_then(|n| n.as_str().map(str::to_string))
    });
    let web = match &name {
        Some(n) => ["search_web", "web_search", "read_url", "fetch_url", "browser"].iter().any(|w| n.contains(w)),
        None => ["search_web", "web_search", "read_url"].iter().any(|w| input.contains(w)),
    };
    if web {
        r#"{"decision":"deny","reason":"이 창은 검토자 자리라서 웹을 읽지 않습니다. 웹의 사실이 필요하면 부서장에게 부탁하세요: cys launch-agent 의 --web-for <검토 이름>"}"#
    } else {
        r#"{"decision":"allow"}"#
    }
}

/// The folder gemini gets with `--add-dir`: its hook file asks this program about every tool call. Nothing of the user's own settings changes.
pub fn write_hook(dir: &Path, cys: &Path) -> Result<(), String> {
    let cys = if cfg!(windows) { format!("\"{}\"", cys.display()) } else { format!("'{}'", cys.display()) };
    let hook = serde_json::json!({"cys-no-web": {"PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": format!("{cys} seat-fence-hook"), "timeout": 10}]}]}});
    let agents = dir.join(".agents");
    std::fs::create_dir_all(&agents).and_then(|_| std::fs::write(agents.join("hooks.json"), hook.to_string())).map_err(|e| format!("{}: {e}", agents.display()))
}

/// One answer of the door to `CONNECT host:port`.
fn opens(target: &str, hosts: &[String]) -> bool {
    target.rsplit_once(':').is_some_and(|(h, port)| port == "443" && hosts.iter().any(|a| a.eq_ignore_ascii_case(h)))
}

#[cfg(unix)]
pub use unix::run;

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Command, ExitStatus};
    use std::sync::{Arc, Mutex};

    fn todo_name(role: &str) -> String {
        format!("{}_TODO.md", role.to_uppercase().replace('-', "_"))
    }

    /// Everything the fence knows about one seat.
    struct Places {
        verdicts: PathBuf,
        todo: PathBuf,
        tmp: PathBuf,
        closed: PathBuf,
        folder: PathBuf,
        socket: PathBuf,
        door: PathBuf,
        port: u16,
        ports: Vec<u16>,
        shut: Vec<PathBuf>,
        secrets: Vec<PathBuf>,
    }

    #[cfg(target_os = "macos")]
    const PROFILE: &str = r#"(version 1)
(allow default)
(deny file-write*)
(allow file-write* (subpath (param "VERDICTS")) (subpath (param "TMP")) (subpath (param "FOLDER")) (literal (param "TODO"))
  (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty") (literal "/dev/ptmx") (literal "/dev/dtracehelper")
  (regex #"^/dev/ttys[0-9]+$") (regex #"^/dev/fd/")
  ; the shells write their here-documents there, whatever TMPDIR says, and bash asks first whether the folder itself can be written
  (literal "/private/tmp") (regex #"^/private/tmp/(sh-thd|zsh)[^/]*$")
  (literal (param "CARGO1")) (literal (param "CARGO2")))
(deny file-link)
(deny network*)
(allow network-outbound (literal (param "DOOR")))
(allow network-bind (local ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
(deny appleevent-send)
(deny job-creation)
(deny lsopen)
(deny mach-lookup (global-name "com.apple.coreservices.launchservicesd") (global-name "com.apple.coreservices.appleevents") (global-name "com.apple.pasteboard.1"))
"#;

    #[cfg(target_os = "macos")]
    fn wrapped(p: &Places, argv: &[String]) -> std::io::Result<(Command, Option<String>)> {
        let quote = |s: &Path| format!("\"{}\"", s.display().to_string().replace('\\', "\\\\").replace('"', "\\\""));
        let mut text = PROFILE.to_string();
        for port in p.ports.iter().chain([&p.port]) {
            text += &format!("(allow network-outbound (remote ip \"localhost:{port}\"))\n");
        }
        for path in &p.shut {
            text += &format!("(deny file-write* (subpath {}))\n", quote(path));
        }
        // A folder that can be written could be moved away as a whole, with its closed files, and another one or a link put in its place.
        for path in p.shut.iter().flat_map(|s| s.ancestors().skip(1).take_while(|a| a.starts_with(&p.folder))).chain([&*p.verdicts, &*p.tmp, &*p.folder]) {
            text += &format!("(deny file-write-unlink (literal {}))\n", quote(path));
        }
        // the card is saved through a temporary file beside the TODO (`.<name>.….tmp`)
        if let (Some(dir), Some(name)) = (p.todo.parent(), p.todo.file_name()) {
            let plain = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || "/_-".contains(c) || !c.is_ascii() { c.to_string() } else { format!("[{c}]") }).collect::<String>();
            text += &format!("(allow file-write* (regex #\"^{}/[.]{}[.][^/]*$\"))\n", plain(&dir.display().to_string()), plain(&name.to_string_lossy()));
        }
        for path in &p.secrets {
            text += &format!("(deny file-read* (literal {}))\n", quote(path));
        }
        text += "(deny file-read* (regex #\"/operator\\.token$\"))\n";
        let mut c = Command::new("/usr/bin/sandbox-exec");
        let cargo = crate::home_dir().join(".cargo");
        let given: [(&str, &Path); 7] = [
            ("VERDICTS", &p.verdicts),
            ("TMP", &p.tmp),
            ("FOLDER", &p.folder),
            ("TODO", &p.todo),
            ("DOOR", &p.door),
            ("CARGO1", &cargo.join(".package-cache")),
            ("CARGO2", &cargo.join(".package-cache-mutate")),
        ];
        for (name, path) in given {
            c.arg("-D").arg(format!("{name}={}", path.display()));
        }
        c.arg("-p").arg(text).args(argv);
        Ok((c, None))
    }

    /// Linux: Landlock, without administrator. It can only open whole folders, so the program's settings stay open; the daemon's socket is not covered.
    #[cfg(target_os = "linux")]
    fn wrapped(p: &Places, argv: &[String]) -> std::io::Result<(Command, Option<String>)> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let call = |n: libc::c_long, a: u64, b: u64, c: u64, d: u64| unsafe { libc::syscall(n, a, b, c, d) };
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        let abi = call(444, 0, 0, 1, 0); // landlock_create_ruleset(NULL, 0, VERSION)
        if abi < 1 {
            return Ok((c, Some("이 리눅스는 쓰기도 바깥 연결도 막지 못합니다(커널 5.13부터). 웹 도구만 꺼져 있습니다.".into())));
        }
        let files: u64 = (1 << 1) | if abi >= 3 { 1 << 14 } else { 0 }; // write, truncate
        let trees: u64 = files | (0x1ff << 4) | if abi >= 2 { 1 << 13 } else { 0 }; // make and remove of every kind, move between folders
        let net = abi >= 4;
        let rules: [u64; 2] = [trees, if net { 1 << 1 } else { 0 }];
        let set = call(444, rules.as_ptr() as u64, if net { 16 } else { 8 }, 0, 0);
        if set < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let set = unsafe { OwnedFd::from_raw_fd(set as i32) };
        let dev = PathBuf::from("/dev");
        for (path, rights) in [(&p.verdicts, trees), (&p.tmp, trees), (&p.folder, trees), (&dev, files), (&p.todo, files)] {
            let Ok(f) = std::fs::File::open(path) else { continue };
            let mut rule = [0u8; 12]; // packed: u64 rights, i32 folder
            rule[..8].copy_from_slice(&rights.to_ne_bytes());
            rule[8..].copy_from_slice(&f.as_raw_fd().to_ne_bytes());
            if call(445, set.as_raw_fd() as u64, 1, rule.as_ptr() as u64, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        for port in p.ports.iter().chain([&p.port]).filter(|_| net) {
            let rule: [u64; 2] = [1 << 1, *port as u64];
            if call(445, set.as_raw_fd() as u64, 2, rule.as_ptr() as u64, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        crate::restrict_reviewer(&mut c, set);
        let open = if net { "프로그램 설정 파일은 열려 있습니다." } else { "바깥 연결은 막지 못합니다(커널 6.7부터). 프로그램 설정 파일도 열려 있습니다." };
        Ok((c, Some(format!("리눅스에서는 {open}"))))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn wrapped(_: &Places, argv: &[String]) -> std::io::Result<(Command, Option<String>)> {
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        Ok((c, Some("이 컴퓨터에서는 쓰기도 바깥 연결도 막지 못합니다. 웹 도구만 꺼져 있습니다.".into())))
    }

    /// Copies until one side ends, then tells the other side.
    fn pour<A: Read, B: Write>(mut from: A, mut to: B, end: impl FnOnce(&B)) {
        let mut buf = [0u8; 16384];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 || to.write_all(&buf[..n]).and_then(|_| to.flush()).is_err() {
                break;
            }
        }
        end(&to);
    }

    /// The door to the daemon: the daemon sees this process, and with it the window.
    fn to_the_daemon(listener: UnixListener, socket: PathBuf) {
        for inside in listener.incoming().flatten() {
            let socket = socket.clone();
            std::thread::spawn(move || {
                let Ok(daemon) = UnixStream::connect(&socket) else { return };
                let (Ok(i2), Ok(d2)) = (inside.try_clone(), daemon.try_clone()) else { return };
                let back = std::thread::spawn(move || pour(d2, i2, |s| drop(s.shutdown(Shutdown::Both))));
                pour(inside, daemon, |s| drop(s.shutdown(Shutdown::Write)));
                drop(back.join());
            });
        }
    }

    fn connect_out(mut c: TcpStream, hosts: &[String], log: &Mutex<std::fs::File>) -> std::io::Result<()> {
        let (mut head, mut one) = (Vec::new(), [0u8; 1]);
        while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
            if c.read(&mut one)? == 0 {
                return Ok(());
            }
            head.push(one[0]);
        }
        let text = String::from_utf8_lossy(&head).to_string();
        let mut words = text.split_whitespace();
        let (verb, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        let ok = verb == "CONNECT" && opens(target, hosts);
        // a host only, never a path: the log shows what an update of the program asks for
        let host = target.split("://").last().unwrap_or_default().split(['/', '?']).next().unwrap_or_default();
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if let Ok(mut log) = log.lock() {
            writeln!(log, "{at} {} {host}", if ok { "open" } else { "refused" })?;
        }
        if !ok {
            return c.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let s = TcpStream::connect(target)?;
        c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        let (c2, s2) = (c.try_clone()?, s.try_clone()?);
        let there = std::thread::spawn(move || pour(c2, s2, |s| drop(s.shutdown(Shutdown::Write))));
        pour(s, c, |s| drop(s.shutdown(Shutdown::Write)));
        drop(there.join());
        Ok(())
    }

    /// Before every start: a planted write and a planted connection must fail, and a write where the review works must not.
    fn holds(p: &Places) -> Result<Option<String>, String> {
        let planted = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let port = planted.local_addr().map_err(|e| e.to_string())?.port().to_string();
        let (shut, open, out) = (p.closed.join("planted"), p.tmp.join("planted"), p.tmp.join("went-out"));
        for f in [&shut, &open, &out] {
            drop(std::fs::remove_file(f));
        }
        let words = ["/bin/bash", "-c", r#"echo x > "$1"; echo x > "$2"; (exec 3<>"/dev/tcp/127.0.0.1/$4") && echo x > "$3"; exit 0"#, "planted"];
        let argv: Vec<String> = words.iter().map(|w| w.to_string()).chain([&shut, &open, &out].map(|f| f.display().to_string())).chain([port]).collect();
        let (mut c, missing) = wrapped(p, &argv).map_err(|e| e.to_string())?;
        let done = c.env("TMPDIR", &p.tmp).output().map_err(|e| e.to_string())?;
        let why = || String::from_utf8_lossy(&done.stderr).lines().next().unwrap_or("no word").to_string();
        if !open.exists() {
            return Err(format!("울타리 안에서 프로그램이 돌지 않습니다({})", why()));
        }
        if missing.is_none() && (shut.exists() || out.exists()) {
            return Err(format!("시험으로 넣은 {}이(가) 막히지 않았습니다", if shut.exists() { "쓰기" } else { "연결" }));
        }
        Ok(missing)
    }

    fn places(role: &str, p: &Program, socket: &Path) -> Result<(Places, PathBuf), String> {
        if !plain_id(role) {
            return Err(format!("역할 이름이 이상합니다: {role}"));
        }
        let real = |p: PathBuf| std::fs::canonicalize(&p).map_err(|e| format!("{}: {e}", p.display()));
        let home = real(crate::home_dir())?;
        let base = socket.parent().ok_or("no folder of the daemon")?.join("seat-fence").join(role);
        let round = crate::pack::pack_dir().join("round");
        for d in [&base.join("tmp"), &base.join("closed"), &round.join("_reviews")] {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let (base, round) = (real(base)?, real(round)?);
        let own = match std::env::var_os("CODEX_HOME").filter(|_| p.agent == "codex") {
            Some(d) => PathBuf::from(d),
            None => home.join(p.folder),
        };
        std::fs::create_dir_all(&own).map_err(|e| format!("{}: {e}", own.display()))?;
        let folder = real(own)?;
        for parent in p.closed.iter().filter_map(|c| Path::new(c).parent()) {
            std::fs::create_dir_all(folder.join(parent)).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        // doors of earlier starts that nobody keeps any more
        for old in std::fs::read_dir(&base).map_err(|e| e.to_string())?.flatten().map(|e| e.path()) {
            if old.extension().is_some_and(|e| e == "sock") && UnixStream::connect(&old).is_err() {
                drop(std::fs::remove_file(&old));
            }
        }
        // the system allows a socket about 100 characters: a long name of a department goes to the short place
        let door = match base.join(format!("{}.sock", std::process::id())) {
            d if d.as_os_str().len() <= 100 => d,
            _ => real(std::env::temp_dir())?.join(format!("cys-fence-{}.sock", std::process::id())),
        };
        let todo = round.join(todo_name(role));
        let cys = home.join(".cys");
        let found = Places {
            verdicts: round.join("_reviews"),
            todo,
            tmp: base.join("tmp"),
            closed: base.join("closed"),
            shut: p.closed.iter().map(|c| folder.join(c)).collect(),
            folder,
            socket: socket.to_path_buf(),
            door,
            port: 0,
            ports: Vec::new(),
            secrets: vec![cys.join(".approval-secret"), cys.join("apple-notary.env")],
        };
        Ok((found, base))
    }

    /// Starts the program behind the fence and stays until it ends. The exit code is the program's.
    pub fn run(role: &str, agent: &str, web: Option<&str>, argv: Vec<String>) -> Result<i32, String> {
        let p = program(role, agent).ok_or_else(|| format!("{role} / {agent}: 울타리는 codex 와 gemini 검토자 자리에만 있습니다"))?;
        let socket = crate::socket_path();
        let (mut at, base) = places(role, p, &socket)?;
        let (own_hosts, ports) = own_list(&std::fs::read_to_string(crate::home_dir().join(OWN_LIST)).unwrap_or_default());
        let hosts: Vec<String> = p.hosts.iter().map(|h| h.to_string()).chain(own_hosts).collect();
        let out = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        at.port = out.local_addr().map_err(|e| e.to_string())?.port();
        at.ports = ports;
        let missing = holds(&at).inspect_err(|why| {
            noted(role, "launch:no-start", "refused", why);
        })?;

        let inside = UnixListener::bind(&at.door).map_err(|e| format!("{}: {e}", at.door.display()))?;
        let real = at.socket.clone();
        std::thread::spawn(move || to_the_daemon(inside, real));
        let log = base.join("door.log");
        if std::fs::metadata(&log).is_ok_and(|m| m.len() > 1 << 20) {
            std::fs::rename(&log, base.join("door.old.log")).map_err(|e| e.to_string())?;
        }
        let log = std::fs::OpenOptions::new().create(true).append(true).open(&log).map_err(|e| e.to_string())?;
        let (log, hosts) = (Arc::new(Mutex::new(log)), Arc::new(hosts));
        std::thread::spawn(move || {
            for c in out.incoming().flatten() {
                let (log, hosts) = (log.clone(), hosts.clone());
                std::thread::spawn(move || drop(connect_out(c, &hosts, &log)));
            }
        });

        let hooks = base.join("hooks");
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        write_hook(&hooks, &me)?;
        let mut words = argv;
        match words.iter().position(|w| is_program(p, w)) {
            Some(i) => drop(words.splice(i + 1..i + 1, switches(p, web.is_some(), &hooks.display().to_string()))),
            None => return Err(format!("{} 의 시작 줄에서 프로그램 이름을 찾지 못했습니다.", p.agent)),
        }
        println!("검토자 울타리: 쓰기는 {} 과 {} 에만, 바깥 연결은 자기 모델에만 됩니다.", at.verdicts.display(), at.tmp.display());
        if let Some(line) = missing {
            println!("{line}");
        }
        if let Some(id) = web {
            println!("웹 읽기가 켜져 있습니다. 검토 {id} 에만 쓰고, 판정문에 적으세요.");
        }
        let (mut c, _) = wrapped(&at, &words).map_err(|e| e.to_string())?;
        let proxy = format!("http://127.0.0.1:{}", at.port);
        for name in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
            c.env(name, &proxy);
        }
        for name in ["NO_PROXY", "no_proxy"] {
            c.env(name, "127.0.0.1,localhost");
        }
        c.env(ENV_DOOR, format!("{}\n{}", at.socket.display(), at.door.display())).env("TMPDIR", &at.tmp).env("TMPPREFIX", at.tmp.join("zsh"));
        c.env("CARGO_TARGET_DIR", at.tmp.join("cargo-target")).env("CARGO_NET_OFFLINE", "true").env("GIT_OPTIONAL_LOCKS", "0");
        // the keys of the window go to the program; this process only waits for it
        unsafe {
            libc::signal(libc::SIGINT, libc::SIG_IGN);
            libc::signal(libc::SIGQUIT, libc::SIG_IGN);
        }
        crate::attach_reviewer(&mut c);
        let ended = c.status().map_err(|e| e.to_string());
        drop(std::fs::remove_file(&at.door));
        Ok(code(ended?))
    }

    fn code(s: ExitStatus) -> i32 {
        use std::os::unix::process::ExitStatusExt;
        s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(1))
    }
}

#[cfg(test)]
#[path = "seat_fence_tests.rs"]
mod tests;
