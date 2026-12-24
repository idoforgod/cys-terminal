//! A4578 A5 P2: what a starting cysd does on a department lane socket (addendum-2 A3, A4, 1.1/1.7; rulings 4, 5 B1, P2
//! C1-C4, R1-R6; table cys::launchd::start_move). The sync main calls it before the tokio runtime (R6), the startup lock
//! (the launchd job must win it) and Daemon::new (nothing replayed). Lanes roll back with CYS_LANE_LAUNCHD=0 (in place).
use std::path::{Path, PathBuf};

/// Exit code of a cysd on a department socket that is not in the registry, or whose owner intent is `deleted` (1.1/1.7).
pub(crate) const EXIT_LANE_NOT_REGISTERED: i32 = 78;

/// The outcome for one start.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LaneGate {
    /// Not a department socket, or the launchd job itself: listen as today.
    Listen,
    /// launchctl failed or no GUI session (A4): listen in place; the line goes to the log.
    ListenWithNotice(String),
    /// Handed off, joined or refused: print the line and exit with the code (0 = the socket answered within B(N)).
    Exit { code: i32, line: String },
}

/// The gate for `socket` (reads the registry, the owner intent, `launchctl print`, the handoff marker).
pub(crate) fn lane_gate(socket: &Path) -> LaneGate {
    let text = socket.to_string_lossy();
    let dept = cys::lane::socket_dept(&text);
    if dept.is_none() && !cys::lane::socket_is_base(&text) {
        return LaneGate::Listen; // a person's own socket or a test rig: as today
    }
    let reg = cys::lane::registry_path();
    let read = || read_json(&reg).and_then(|v| v.get("depts")?.as_object().cloned());
    let mut rows = read();
    let mut row = None;
    if let Some(name) = dept.as_deref() {
        let intent = read_json(&cys::home_dir().join(".cys/lane-intent.json"));
        if intent.as_ref().and_then(|v| v["lanes"][name]["intent"].as_str()) == Some("deleted") {
            return refuse(socket, "its owner deleted it");
        }
        if rows.is_none() && reg.exists() {
            std::thread::sleep(std::time::Duration::from_secs(1)); // R4: one retry before it counts as unreadable
            rows = read();
        }
        let Some(rows) = rows.as_ref() else {
            let why = "the department list cannot be read"; // R4: a damaged list keeps no lane down, a missing one is 78
            #[cfg(target_os = "macos")]
            {
                let job = own_job(std::env::var("XPC_SERVICE_NAME").ok().as_deref(), unsafe { libc::getppid() }, &cys::launchd::lane_label(name));
                if reg.exists() && job {
                    return LaneGate::ListenWithNotice(format!("lane {name}: {why}")); // R8: the job says only what is true for it
                }
            }
            return if reg.exists() { in_place(&format!("lane {name}"), true, None, why) } else { refuse(socket, "the department list is missing") };
        };
        let same_socket = |r: &&serde_json::Value| r.get("socket").and_then(|s| s.as_str()).map(Path::new) == Some(socket);
        let Some(r) = rows.get(name).or_else(|| rows.values().find(same_socket)) else { return refuse(socket, "it is not in the department list") };
        row = Some(r.clone());
    }
    #[cfg(target_os = "macos")]
    {
        mac::gate(socket, dept.as_deref(), row.as_ref(), rows.map(|r| r.len()))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (row, rows);
        LaneGate::Listen
    }
}

/// P2 F1: a debug build's rig (CYS_A5_TEST_RIG=1) may reach launchctl from a start under another HOME; never a release build.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn rig_opt_in(value: Option<&str>, release_build: bool) -> bool {
    !release_build && value == Some("1")
}

/// R2: launchd names its job in XPC_SERVICE_NAME and is the job's parent; seats and children inherit only the variable.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn own_job(service: Option<&str>, parent: i32, label: &str) -> bool {
    parent == 1 && service == Some(label)
}

/// F1 + R1: launchd gives the job the account's own HOME and that home's ~/.cys/depts.json; only such a start hands off
/// (and only such a base runs the lane watcher, P3).
pub(crate) fn account_start(home: &Path, registry: &Path, account_home: Option<&Path>) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    account_home.is_some_and(|a| c(home) == c(a) && c(registry) == c(&a.join(".cys/depts.json")))
}

/// The home folder of this account (getpwuid_r), whatever $HOME says. Windows has no HOME to differ: the profile folder.
#[cfg(unix)]
pub(crate) fn account_home() -> Option<PathBuf> {
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let (mut buf, mut out) = (vec![0 as libc::c_char; 4096], std::ptr::null_mut::<libc::passwd>());
    let rc = unsafe { libc::getpwuid_r(libc::getuid(), &mut pwd, buf.as_mut_ptr(), buf.len(), &mut out) };
    (rc == 0 && !out.is_null() && !pwd.pw_dir.is_null())
        .then(|| PathBuf::from(unsafe { std::ffi::CStr::from_ptr(pwd.pw_dir) }.to_string_lossy().into_owned()))
}
#[cfg(windows)]
pub(crate) fn account_home() -> Option<PathBuf> {
    Some(cys::home_dir())
}

/// In place (A4): on macOS a lane runs in HOME with its login folder (C1), as its service would; the line says why.
fn in_place(who: &str, lane: bool, account: Option<&Path>, why: &str) -> LaneGate {
    if lane && cfg!(target_os = "macos") {
        let _ = std::env::set_current_dir(cys::home_dir());
        if let Some(a) = account {
            std::env::set_var("CYS_ACCOUNT_DIR", a); // R6: from the sync main, before the tokio runtime has a thread
        }
    }
    LaneGate::ListenWithNotice(if cfg!(target_os = "macos") {
        format!("{who} runs without its own macOS service ({why}); external disks and protected folders may be refused")
    } else {
        format!("{who} starts in place ({why})")
    })
}

static START_NOTICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// A4 place ruling (HEAD-RULING-A4578-A4-NOTICE-PLACE-684.md): the line of a start in place, kept for the daemon's life
/// and answered by system.identify as `start_notice`; a daemon run as its service answers null.
pub(crate) fn note_start(gate: &LaneGate) {
    let line = match gate {
        LaneGate::ListenWithNotice(l) => Some(l.clone()),
        _ => None,
    };
    *START_NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = line;
}

pub(crate) fn start_notice() -> Option<String> {
    START_NOTICE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(cys::strip_utf8_bom(&std::fs::read_to_string(path).ok()?)).ok()
}

fn refuse(socket: &Path, why: &str) -> LaneGate {
    let line = format!("cysd on {} starts nothing: {why}; its saved seats are not restored", socket.display());
    LaneGate::Exit { code: EXIT_LANE_NOT_REGISTERED, line }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::LaneGate;
    use cys::launchd::{self as l, LabelReply, StartFacts, StartMove};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    pub(super) fn gate(socket: &Path, dept: Option<&str>, row: Option<&serde_json::Value>, n: Option<usize>) -> LaneGate {
        let label = dept.map_or_else(|| l::LAUNCHD_LABEL.to_string(), l::lane_label);
        // R2: the job itself listens before any launchctl call (a slow `launchctl print` must not make it wait for itself)
        if super::own_job(std::env::var("XPC_SERVICE_NAME").ok().as_deref(), unsafe { libc::getppid() }, &label) {
            return LaneGate::Listen;
        }
        // F1 + R1: another HOME or list (a rig, a scratch home) listens as before P2, asking no launchctl (the job knows neither)
        let rig = super::rig_opt_in(std::env::var("CYS_A5_TEST_RIG").ok().as_deref(), !cfg!(debug_assertions));
        if !rig && !super::account_start(&cys::home_dir(), &cys::lane::registry_path(), super::account_home().as_deref()) {
            return LaneGate::Listen;
        }
        let budget = cys::lane::ready_budget_secs(n, std::env::var("CYS_DEPT_READY_SECS").ok().as_deref());
        let end = Instant::now() + Duration::from_secs(budget);
        let who = dept.map_or_else(|| "cysd".to_string(), |d| format!("lane {d}"));
        // P2 ruling C1: the login folder is the row's, else this start's; both and different = the row, the line names both
        let folder = |v: Option<&str>| v.filter(|s| !s.is_empty()).map(PathBuf::from);
        let from_row = folder(row.and_then(|r| r.get("account_dir")?.as_str()));
        let from_env = folder(std::env::var("CYS_ACCOUNT_DIR").ok().as_deref());
        let both = match (&from_row, &from_env) {
            (Some(r), Some(e)) if r != e => format!("; login folder {} from the department list, not {} of this start", r.display(), e.display()),
            _ => String::new(),
        };
        let account = from_row.or(from_env);
        let here = |why: &str| super::in_place(&who, row.is_some(), account.as_deref(), &format!("{why}{both}"));
        if dept.is_some() && std::env::var("CYS_LANE_LAUNCHD").as_deref() == Ok("0") {
            return here("switched off by CYS_LANE_LAUNCHD=0");
        }
        let uid = unsafe { libc::getuid() };
        let target = format!("gui/{uid}/{label}");
        let marker = socket.with_file_name("launchd-handoff");
        let since = || std::fs::metadata(&marker).and_then(|m| m.modified()).ok().map(|t| t.elapsed().map_or(0, |d| d.as_secs()));
        loop {
            let reply = l::label_reply(l::launchctl(&["print", target.as_str()], 10));
            let gui = reply != LabelReply::Unreadable || l::launchctl(&["print", format!("gui/{uid}").as_str()], 10).is_some_and(|r| r.0 == 0);
            let mut age = since(); // F7: once per turn, after the slow questions: the decision and its waiting time agree
            let mut facts = StartFacts { base: dept.is_none(), label: reply, own_pid: std::process::id(), gui_session: gui,
                service_failed: dept.is_none() && std::env::var("CYS_DAEMON_DIRECT_START").as_deref() == Ok("1"),
                secs_since_handoff: dept.and(age) };
            let mut how = "joined its running service".to_string();
            match l::start_move(&facts) {
                StartMove::Listen => return LaneGate::Listen,
                StartMove::StartInPlaceWithNotice => return here(if facts.base { "the service could not start" } else { "no GUI session" }),
                StartMove::JoinWaitVerify => {}
                StartMove::HandOff => {
                    // one handoff per 60 s: the marker is claimed (created new, or taken over when older), the loser joins;
                    // F6: the takeover holds the lane's lock and looks at the age again inside it
                    let claimed = std::fs::OpenOptions::new().write(true).create_new(true).open(&marker).is_ok()
                        || crate::lane_watch::lock(&marker).is_some_and(|_held| since().is_some_and(|s| s >= 60) && std::fs::write(&marker, b"").is_ok());
                    age = Some(0);
                    how = "joined the start of its service".to_string();
                    match claimed.then(|| hand_off(&target, reply, dept.unwrap_or_default(), row, account.as_deref(), socket)) {
                        Some(Ok(())) => how = format!("handed to its own macOS service{both}"),
                        Some(Err((at_bootstrap, e))) => {
                            let _ = std::fs::remove_file(&marker); // a failed handoff leaves no 60 s join behind
                            age = None;
                            // C4: read the label once more; a running job, or a label another start loaded first, is joined
                            match l::label_reply(l::launchctl(&["print", target.as_str()], 10)) {
                                LabelReply::Loaded { pid: Some(_) } => {}
                                LabelReply::Loaded { .. } if at_bootstrap => {}
                                _ => {
                                    facts.service_failed = true;
                                    if l::start_move(&facts) == StartMove::StartInPlaceWithNotice {
                                        return here(e.as_str());
                                    }
                                }
                            }
                        }
                        None => {}
                    }
                }
            }
            // R3: the marker goes once the socket answers; a join resting only on a young marker decides again at its 60 s
            let only_marker = dept.is_some() && l::start_move(&StartFacts { secs_since_handoff: None, ..facts }) == StartMove::HandOff;
            let until = match age {
                Some(s) if only_marker && s < 60 => end.min(Instant::now() + Duration::from_secs(60 - s)),
                _ if reply == LabelReply::Unreadable => end.min(Instant::now() + Duration::from_secs(10)), // R7: ask again in 10 s
                _ => end,
            };
            if answers(socket, until) {
                let _ = std::fs::remove_file(&marker);
                return LaneGate::Exit { code: 0, line: format!("{who} {how}; it answers, this start ends") };
            }
            if until >= end {
                return LaneGate::Exit { code: 1, line: format!("{who} did not answer in {budget} s") };
            }
        }
    }

    /// Renders the lane plist; not loaded, or loaded from an older file (C3): write it, bootout when loaded, bootstrap;
    /// then kickstart. Err = (it was the bootstrap, the reason for the notice).
    fn hand_off(target: &str, reply: LabelReply, lane: &str, row: Option<&serde_json::Value>, account: Option<&Path>, socket: &Path) -> Result<(), (bool, String)> {
        let home = cys::home_dir();
        let (domain, _) = target.rsplit_once('/').unwrap_or((target, ""));
        let daemon = l::installed_daemon().ok_or((false, "no installed cysd".to_string()))?;
        let pack = row.and_then(|r| r.get("pack_dir")?.as_str()).filter(|p| !p.is_empty()).map(PathBuf::from)
            .or_else(|| std::env::var_os("CYS_PACK_DIR").filter(|p| !p.is_empty()).map(PathBuf::from))
            .ok_or((false, "no pack folder in the department list or in CYS_PACK_DIR".to_string()))?; // C2: never ""
        let log = socket.with_file_name("cysd.log");
        let text = l::render_lane_plist(&l::LanePlist { lane, daemon: &daemon, log: &log, home: &home, socket, pack: &pack, account });
        let file = home.join("Library/LaunchAgents").join(format!("{}.plist", l::lane_label(lane)));
        if reply == LabelReply::NotLoaded || std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            let fail = |e: std::io::Error| (false, format!("plist: {e}"));
            std::fs::create_dir_all(file.parent().unwrap_or(&home)).map_err(fail)?;
            place(&file, &text).map_err(fail)?;
            if reply != LabelReply::NotLoaded {
                run(&["bootout", target]).map_err(|e| (false, e))?;
            }
            run(&["bootstrap", domain, &*file.to_string_lossy()]).map_err(|e| (true, e))?;
        }
        run(&["kickstart", target]).map_err(|e| (false, e))
    }

    fn place(file: &Path, text: &str) -> std::io::Result<()> {
        cys::atomic_write_bytes(file, text.as_bytes()) // a new file renamed into place: launchd reads the old one or the new one, whole
    }

    #[cfg(test)]
    #[test]
    fn whole1_a_reader_of_the_old_lane_file_never_reads_a_half_new_one() {
        use std::io::Read;
        let dir = std::env::temp_dir().join(format!("cys-whole1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lane.plist");
        std::fs::write(&file, "old text").unwrap();
        let mut reader = std::fs::File::open(&file).unwrap();
        place(&file, "new").unwrap();
        let mut seen = String::new();
        reader.read_to_string(&mut seen).unwrap();
        let (now, names) = (std::fs::read_to_string(&file).unwrap(), std::fs::read_dir(&dir).unwrap().count());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((seen.as_str(), now.as_str(), names), ("old text", "new", 1));
    }

    fn run(args: &[&str]) -> Result<(), String> {
        match l::launchctl(args, 10) {
            Some((0, _)) => Ok(()),
            Some((code, _)) => Err(format!("launchctl {} exit {code}", args[0])),
            None => Err(format!("launchctl {} gave no answer", args[0])),
        }
    }

    /// Join: the socket answers a ping before `until`.
    fn answers(socket: &Path, until: Instant) -> bool {
        use std::io::{BufRead, BufReader, Write};
        while Instant::now() < until {
            if let Ok(mut s) = std::os::unix::net::UnixStream::connect(socket) {
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut line = String::new();
                if writeln!(s, r#"{{"id":1,"method":"system.ping","params":{{}}}}"#).is_ok()
                    && BufReader::new(&s).read_line(&mut line).is_ok()
                    && serde_json::from_str::<serde_json::Value>(&line).is_ok_and(|v| v["ok"] == true)
                {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}
