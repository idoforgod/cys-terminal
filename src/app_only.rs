//! CEO A5990 A: the app's token counts only when the app itself shows it. The token stands in a file that every program of the user can read; whoever held it could press
//! "Allow", type as the owner, delete for good. So the daemon looks at the program that asks, before any command sees the request.
//!
//! - Mac, a signed daemon: the connection names the process (audit token, taken when the connection is made), and the system says whether it is the app signed by the same
//!   maker as this daemon.
//! - Windows, Linux, and a daemon without a maker's signature (a build of one's own): the program must be the app's file beside this daemon. That raises the bar and is no wall:
//!   a program of the same user can replace a file.
//!
//! Whoever cannot be read is refused, with a line that says what to do: start the app again, or the switch `any-app` in the daemon's folder, read once at the start and recorded.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The process behind a connection, as the Mac names it: number 5 is the process, number 7 changes when the process becomes another program.
pub type Peer = [u32; 8];
pub const CODE: &str = "app_only";
pub const SWITCH: &str = "any-app";
/// The app's file (`src-tauri/Cargo.toml`).
const PROGRAM: &str = "cys-app";
/// The three names the token travels under.
const KEYS: [&str; 3] = ["operator_token", "owner_token", "slot_operator_token"];

/// Does the request show a token at all? Right or wrong is not said here: the answer would tell a guesser how close he is.
pub fn shown(params: &Value) -> bool {
    KEYS.iter().any(|k| params.get(k).is_some_and(Value::is_string))
}

pub fn refusal(what: &str, state_dir: &Path) -> String {
    format!(
        "하지 않았습니다. 자비스 앱만 쓰는 확인값을 앱이 아닌 프로그램이 보냈습니다: {what}\n방금 앱을 업데이트했다면 앱을 다시 시작하세요. 직접 만든 앱이라면 빈 파일 {} 을 만들고 데몬을 다시 시작하세요(기록에 남습니다).",
        state_dir.join(SWITCH).display()
    )
}

static ANY_APP: OnceLock<bool> = OnceLock::new();

/// Read once, when the daemon starts. A switch that is on is written down at every start.
pub fn read_switch(state_dir: &Path, pack: &Path) -> bool {
    *ANY_APP.get_or_init(|| {
        let on = state_dir.join(SWITCH).exists();
        if on {
            note(pack, 0, "switch", "allowed", "daemon", &format!("{} is there", state_dir.join(SWITCH).display()));
        }
        on
    })
}

pub fn any_app() -> bool {
    ANY_APP.get().copied().unwrap_or(false)
}

/// One row in the ledger of `cys refusals` per process, name and outcome in a minute: a key held down is one act.
pub fn note(pack: &Path, pid: u32, name: &str, outcome: &str, by: &str, why: &str) {
    static LAST: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());
    let key = format!("{pid} {name} {outcome}");
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.retain(|(_, at)| at.elapsed().as_secs() < 60);
    if !last.iter().any(|(k, _)| *k == key) {
        if let Err(e) = crate::refusing_checks::count(pack, crate::refusing_checks::APP_TOKEN, name, outcome, by, why) {
            eprintln!("app_only: the row for {name} could not be written: {e}");
        }
        last.push((key, std::time::Instant::now()));
    }
}

/// `Err` = not the app, with the name of the program (or why it could not be read).
pub fn is_the_app(pid: Option<u32>, peer: Option<Peer>) -> Result<(), String> {
    let pid = pid.ok_or("프로그램을 알 수 없음")?;
    #[cfg(target_os = "macos")]
    if let Some(team) = mac::own_team() {
        return mac::signed(peer.ok_or("연결의 프로그램을 알 수 없음")?, team).map_err(|e| format!("{} ({e})", name(pid)));
    }
    let _ = peer;
    beside(program_of(pid), std::env::current_exe().ok()).map_err(|()| name(pid))
}

fn name(pid: u32) -> String {
    let file = program_of(pid).and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    format!("{} ({pid})", file.unwrap_or_else(|| "이름을 알 수 없음".into()))
}

/// The app's file in the folder of the daemon. On Linux the folder is not compared: an AppImage has a new one at every start.
fn beside(program: Option<PathBuf>, daemon: Option<PathBuf>) -> Result<(), ()> {
    let (Some(p), Some(d)) = (program, daemon) else { return Err(()) };
    let named = p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(PROGRAM));
    let folder = |x: &Path| x.parent().map(|f| std::fs::canonicalize(f).unwrap_or_else(|_| f.to_path_buf()));
    (named && (cfg!(target_os = "linux") || folder(&p) == folder(&d))).then_some(()).ok_or(())
}

#[cfg(target_os = "macos")]
fn program_of(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..n as usize])))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn program_of(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(windows)]
fn program_of(pid: u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        ok
    };
    (ok != 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])))
}

/// Who is at the other end; asked right after the connection is made.
#[cfg(target_os = "macos")]
pub fn peer(socket: i32) -> Option<Peer> {
    let (mut token, mut len) = ([0u32; 8], 32 as libc::socklen_t);
    // SOL_LOCAL 0, LOCAL_PEERTOKEN 6
    let r = unsafe { libc::getsockopt(socket, 0, 6, token.as_mut_ptr().cast(), &mut len) };
    (r == 0 && len == 32).then_some(token)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn peer(_: i32) -> Option<Peer> {
    None
}

/// Apple's own check, opened at run time: no library is linked, and a missing one cannot stop the daemon's start.
#[cfg(target_os = "macos")]
pub(crate) mod mac {
    use super::*;
    use std::ffi::{c_char, c_void, CStr, CString};
    type Ref = *const c_void;

    unsafe extern "C" {
        fn csops(pid: libc::pid_t, what: u32, out: *mut c_void, size: usize) -> libc::c_int;
    }

    /// The maker in the signature of this daemon; `None` = a build without one.
    pub fn own_team() -> Option<&'static str> {
        static TEAM: OnceLock<Option<String>> = OnceLock::new();
        TEAM.get_or_init(|| {
            let mut buf = [0u8; 128]; // two numbers, then the text
            let r = unsafe { csops(std::process::id() as i32, 14, buf.as_mut_ptr().cast(), buf.len()) };
            let team = CStr::from_bytes_until_nul(&buf[8..]).ok()?.to_str().ok()?;
            (r == 0 && !team.is_empty() && team.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| team.to_string())
        })
        .as_deref()
    }

    pub(crate) fn symbol(name: &CStr) -> Result<*mut c_void, String> {
        static LIB: OnceLock<usize> = OnceLock::new();
        let lib = *LIB.get_or_init(|| unsafe { libc::dlopen(c"/System/Library/Frameworks/Security.framework/Security".as_ptr(), libc::RTLD_LAZY) as usize });
        let at = if lib == 0 { std::ptr::null_mut() } else { unsafe { libc::dlsym(lib as *mut c_void, name.as_ptr()) } };
        (!at.is_null()).then_some(at).ok_or_else(|| format!("{} is missing", name.to_string_lossy()))
    }

    /// Released when it goes out of use.
    pub(crate) struct Held(pub(crate) Ref, pub(crate) unsafe extern "C" fn(Ref));
    impl Drop for Held {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { self.1(self.0) }
            }
        }
    }

    /// The process is the app, and its signature is whole and made by `team`. A yes is remembered for this process: an update may change the file under a running app.
    pub fn signed(peer: Peer, team: &str) -> Result<(), String> {
        static KNOWN: Mutex<Vec<Peer>> = Mutex::new(Vec::new());
        if KNOWN.lock().unwrap_or_else(|e| e.into_inner()).contains(&peer) {
            return Ok(());
        }
        check(peer, &format!("anchor apple generic and identifier \"com.cysjavis.terminal\" and certificate leaf[subject.OU] = \"{team}\""))?;
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known.len() > 32 {
            known.clear();
        }
        known.push(peer);
        Ok(())
    }

    fn check(peer: Peer, rule: &str) -> Result<(), String> {
        type Data = unsafe extern "C" fn(Ref, *const u8, isize) -> Ref;
        type Text = unsafe extern "C" fn(Ref, *const c_char, u32) -> Ref;
        type Dict = unsafe extern "C" fn(Ref, *const Ref, *const Ref, isize, Ref, Ref) -> Ref;
        type Guest = unsafe extern "C" fn(Ref, Ref, u32, *mut Ref) -> i32;
        type Rule = unsafe extern "C" fn(Ref, u32, *mut Ref) -> i32;
        type Valid = unsafe extern "C" fn(Ref, u32, Ref) -> i32;
        let rule = CString::new(rule).map_err(|e| e.to_string())?;
        let said = |what: &str, code: i32| if code == 0 { Ok(()) } else { Err(format!("{what} {code}")) };
        // SAFETY: the types above are the ones of Apple's headers; every object is held and released once.
        unsafe {
            let free: unsafe extern "C" fn(Ref) = std::mem::transmute(symbol(c"CFRelease")?);
            let held = |r: Ref| Held(r, free);
            let data = held(std::mem::transmute::<*mut c_void, Data>(symbol(c"CFDataCreate")?)(std::ptr::null(), peer.as_ptr().cast(), 32));
            let text = held(std::mem::transmute::<*mut c_void, Text>(symbol(c"CFStringCreateWithCString")?)(std::ptr::null(), rule.as_ptr(), 0x0800_0100));
            let (key, value) = (*(symbol(c"kSecGuestAttributeAudit")? as *const Ref), data.0);
            let (keys, values) = (symbol(c"kCFTypeDictionaryKeyCallBacks")?, symbol(c"kCFTypeDictionaryValueCallBacks")?);
            let dict = held(std::mem::transmute::<*mut c_void, Dict>(symbol(c"CFDictionaryCreate")?)(std::ptr::null(), &key, &value, 1, keys, values));
            let (mut rule, mut guest) = (std::ptr::null(), std::ptr::null());
            let r = std::mem::transmute::<*mut c_void, Rule>(symbol(c"SecRequirementCreateWithString")?)(text.0, 0, &mut rule);
            let rule = held(rule);
            said("rule", r)?;
            let r = std::mem::transmute::<*mut c_void, Guest>(symbol(c"SecCodeCopyGuestWithAttributes")?)(std::ptr::null(), dict.0, 0, &mut guest);
            let guest = held(guest);
            said("process", r)?;
            said("signature", std::mem::transmute::<*mut c_void, Valid>(symbol(c"SecCodeCheckValidity")?)(guest.0, 0, rule.0))
        }
    }

    #[cfg(test)]
    pub fn checked(peer: Peer, rule: &str) -> Result<(), String> {
        check(peer, rule)
    }
}

#[cfg(test)]
#[path = "app_only_tests.rs"]
mod tests;
