//! One hidden child: a model call the user never sees (R4; row 13: a hanging claude call on Windows left its children running).
//! One at a time; no window on Windows; what it reads is given and closed. At its limit it is asked to end, after the grace the
//! whole tree ends; a normal end also ends what it left behind.

use crate::{ChildLifetime, SpawnPolicy};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub run: Duration,
    pub grace: Duration,
}

impl Limits {
    /// a model call: three minutes, then thirty seconds to end by itself
    pub const MODEL: Limits = Limits { run: Duration::from_secs(180), grace: Duration::from_secs(30) };
}

/// one hidden call at a time in this program
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// runs `cmd` hidden; Ok = what it printed, when it ended well within its limit and printed something
pub fn run(mut cmd: Command, input: Option<&str>, limits: Limits) -> Result<String, String> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    cmd.spawn_policy(ChildLifetime::GroupScoped)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("it could not start: {e}"))?;
    let tree = tree::Tree::of(&child);
    let feed = match (input, child.stdin.take()) {
        (Some(text), Some(mut w)) => {
            let text = text.to_owned();
            // dropping the pipe at the end of the thread closes what the child reads
            Some(std::thread::spawn(move || {
                let _ = w.write_all(text.as_bytes());
            }))
        }
        _ => None,
    };
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let mut over = None;
    let status = match wait(&mut child, limits.run) {
        Some(s) => Some(s),
        None => {
            over = Some(format!("it ran over its limit of {} s and was asked to end", limits.run.as_secs_f32()));
            tree.ask_to_end();
            let s = wait(&mut child, limits.grace);
            if s.is_none() {
                tree.end();
                let _ = child.kill();
                let _ = child.wait();
            }
            s
        }
    };
    // what the call left behind: asked to end, ended after the grace
    if tree.alive() {
        tree.ask_to_end();
        let until = Instant::now() + limits.grace;
        while tree.alive() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        if tree.alive() {
            tree.end();
        }
    }
    drop(tree);
    if let Some(f) = feed {
        let _ = f.join();
    }
    let out = out.and_then(|h| h.join().ok()).unwrap_or_default();
    let err = err.and_then(|h| h.join().ok()).unwrap_or_default();
    if let Some(why) = over {
        return Err(why);
    }
    match status {
        Some(s) if s.success() && !out.trim().is_empty() => Ok(out.trim_end().to_string()),
        Some(s) if s.success() => Err("it ended well but said nothing".into()),
        Some(s) => Err(format!("it ended with {s}: {}", tail(&err))),
        None => Err("its end could not be read".into()),
    }
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Option<std::thread::JoinHandle<String>> {
    pipe.map(|mut p| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = p.read_to_end(&mut b);
            String::from_utf8_lossy(&b).into_owned()
        })
    })
}

fn wait(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Some(s),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => return None,
        }
    }
}

fn tail(text: &str) -> String {
    let t = text.trim();
    let from = t.char_indices().rev().nth(299).map_or(0, |(i, _)| i);
    t[from..].to_string()
}

/// unix: the child leads its own process group (GroupScoped = setsid), so the group is the whole tree
#[cfg(unix)]
mod tree {
    pub struct Tree {
        group: i32,
    }
    impl Tree {
        pub fn of(child: &std::process::Child) -> Tree {
            Tree { group: child.id() as i32 }
        }
        fn signal(&self, sig: i32) -> bool {
            // never our own group (0) or init's
            // SAFETY: a signal to the group of a child this program started; no memory is touched
            self.group > 1 && unsafe { libc::killpg(self.group, sig) } == 0
        }
        pub fn ask_to_end(&self) {
            self.signal(libc::SIGTERM);
        }
        pub fn alive(&self) -> bool {
            self.signal(0)
        }
        pub fn end(&self) {
            if !self.signal(libc::SIGKILL) && self.alive() {
                eprintln!("[hidden] the group {} could not be ended", self.group);
            }
        }
    }
}

/// Windows: a job object holds the whole tree (KILL_ON_JOB_CLOSE: also when this program ends). A windowless process has no
/// gentle word, so the closed input and the grace are its chance to end by itself.
#[cfg(windows)]
mod tree {
    use crate::{ChildLifetime, SpawnPolicy};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

    pub struct Tree {
        job: usize,
        pid: u32,
    }
    impl Tree {
        pub fn of(child: &std::process::Child) -> Tree {
            let pid = child.id();
            // SAFETY: plain Win32 calls on handles this function owns; every handle opened here is closed here or in drop
            let job = unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    0
                } else {
                    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    let set = SetInformationJobObject(
                        h,
                        JobObjectExtendedLimitInformation,
                        (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                        std::mem::size_of_val(&info) as u32,
                    ) != 0;
                    let p = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                    let ok = set && !p.is_null() && AssignProcessToJobObject(h, p) != 0;
                    if !p.is_null() {
                        CloseHandle(p);
                    }
                    if ok {
                        h as usize
                    } else {
                        CloseHandle(h);
                        0
                    }
                }
            };
            Tree { job, pid }
        }
        pub fn ask_to_end(&self) {}
        pub fn alive(&self) -> bool {
            if self.job == 0 {
                return false;
            }
            // SAFETY: a query into a struct this function owns
            unsafe {
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
                QueryInformationJobObject(
                    self.job as HANDLE,
                    JobObjectBasicAccountingInformation,
                    (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                    std::mem::size_of_val(&info) as u32,
                    std::ptr::null_mut(),
                ) != 0
                    && info.ActiveProcesses > 0
            }
        }
        pub fn end(&self) {
            // SAFETY: the job handle this tree owns
            if self.job != 0 && unsafe { TerminateJobObject(self.job as HANDLE, 1) } != 0 {
                return;
            }
            match std::process::Command::new("taskkill")
                .args(["/PID", &self.pid.to_string(), "/T", "/F"])
                .spawn_policy(ChildLifetime::Attached)
                .output()
            {
                Ok(o) if o.status.success() => {}
                other => eprintln!("[hidden] the tree of {} could not be ended: {other:?}", self.pid),
            }
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            if self.job != 0 {
                // SAFETY: closes the handle this tree owns; KILL_ON_JOB_CLOSE ends what is still in it
                unsafe {
                    CloseHandle(self.job as HANDLE);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "hidden_tests.rs"]
mod tests;
