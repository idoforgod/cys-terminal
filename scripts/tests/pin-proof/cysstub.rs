// Stand-in for `cys` (A9421, trial only): notes when it was called, with what, and which program started it; answers by STUB_MODE.
//   ok = 0; old = 2 when --source is given (an old cys does not know it); hang = sleeps 60 s on --source; norole, hangrole = the same two for reclaim-role. `exit N` and `sleep N` for the library alone.
use std::{env, fs, io::Write, time::{Duration, SystemTime, UNIX_EPOCH}};
#[cfg(windows)]
fn parent() -> String {
    #[repr(C)] struct E { size: u32, usage: u32, pid: u32, heap: usize, module: u32, threads: u32, parent: u32, prio: i32, flags: u32, exe: [u16; 260] }
    unsafe extern "system" { fn CreateToolhelp32Snapshot(f: u32, p: u32) -> *mut std::ffi::c_void; fn Process32FirstW(h: *mut std::ffi::c_void, e: *mut E) -> i32; fn Process32NextW(h: *mut std::ffi::c_void, e: *mut E) -> i32; }
    let mut rows = vec![];
    unsafe { let h = CreateToolhelp32Snapshot(2, 0); let mut e: E = std::mem::zeroed(); e.size = std::mem::size_of::<E>() as u32; let mut ok = Process32FirstW(h, &mut e);
        while ok != 0 { let n = e.exe.iter().position(|c| *c == 0).unwrap_or(260); rows.push((e.pid, e.parent, String::from_utf16_lossy(&e.exe[..n]))); ok = Process32NextW(h, &mut e) } }
    let me = rows.iter().find(|r| r.0 == std::process::id()).map(|r| r.1);
    rows.iter().find(|r| Some(r.0) == me).map(|r| r.2.clone()).unwrap_or("NO LIVING PARENT".into())
}
#[cfg(not(windows))]
fn parent() -> String { let p = std::os::unix::process::parent_id(); String::from_utf8_lossy(&std::process::Command::new("/bin/ps").args(["-o", "command=", "-p", &p.to_string()]).output().unwrap().stdout).trim().chars().take(60).collect() }
fn main() {
    let a: Vec<String> = env::args().skip(1).collect(); let v: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
    if let ["exit", n] = v[..] { std::process::exit(n.parse().unwrap()) }
    if let ["sleep", n] = v[..] { std::thread::sleep(Duration::from_secs(n.parse().unwrap())); return }
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    if let Ok(l) = env::var("STUB_LOG") { fs::OpenOptions::new().create(true).append(true).open(l).unwrap().write_all(format!("{t}|{}|{}|NA={}\n", parent(), a.join(" "), env::var("CYS_NO_AUTOSTART").unwrap_or_default()).as_bytes()).unwrap() }
    let mode = env::var("STUB_MODE").unwrap_or_default(); let source = v.contains(&"--source");
    match v.first() {
        Some(&"usage-register") if source && mode == "old" => { eprintln!("error: unexpected argument '--source' found"); std::process::exit(2) }
        Some(&"usage-register") if source && mode == "hang" => std::thread::sleep(Duration::from_secs(60)),
        Some(&"surface-role") => println!("worker"),
        Some(&"reclaim-role") if mode == "norole" => { eprintln!("error: unrecognized subcommand 'reclaim-role'"); std::process::exit(2) }
        Some(&"reclaim-role") if mode == "hangrole" => std::thread::sleep(Duration::from_secs(60)),
        Some(&"reclaim-role") => println!("role=worker\nreason=already_roled\nenv_role=unknown\ndetail="),
        Some(&"--version") => println!("cys 0.0.0-stub"),
        _ => {}
    }
}
