//! Windows ConPTY lifetime. The deterministic decision is also exercised on Unix hosts.

#[derive(Debug, PartialEq)]
enum Route<J> {
    Release,
    Tracked(J),
    Natural,
}

// A grouped error means no child was created. Never start a second child
// after a successful CreateProcessW, including on parent attachment failure.
fn launch<T, J, E>(
    release: bool,
    grouped: impl FnOnce() -> Result<(T, J), &'static str>,
    plain: impl FnOnce() -> Result<T, E>,
    warn: impl FnOnce(&'static str),
) -> Result<(T, Route<J>), E> {
    if release {
        return plain().map(|child| (child, Route::Release));
    }
    match grouped() {
        Ok((child, job)) => Ok((child, Route::Tracked(job))),
        Err(reason) => {
            let spawned = plain();
            warn(reason);
            spawned.map(|child| (child, Route::Natural))
        }
    }
}

fn warn_once(reason: &'static str) {
    // Atomically claim and retain the first reason. Contenders never wait.
    static FIRST: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);
    let Ok(mut first) = FIRST.try_lock() else {
        return;
    };
    if first.is_some() {
        return;
    }
    *first = Some(reason);
    drop(first);
    emit_warning(reason, "waiting for natural ConPTY EOF");
}

fn emit_warning(reason: &'static str, action: &'static str) {
    // At most one detached writer. Even a permanently full sink must not
    // monopolize Rust's shared stderr lock. Never retry inline on failure.
    let _ = std::thread::Builder::new()
        .name("conpty-warning".into())
        .spawn(move || {
            use std::io::Write;
            #[cfg(unix)]
            use std::os::fd::AsFd;
            #[cfg(windows)]
            use std::os::windows::io::AsHandle;
            #[cfg(windows)]
            let duplicate = std::io::stderr().as_handle().try_clone_to_owned();
            #[cfg(unix)]
            let duplicate = std::io::stderr().as_fd().try_clone_to_owned();
            if let Ok(handle) = duplicate {
                let mut sink = std::fs::File::from(handle);
                let _ = writeln!(sink, "cysd: {reason}, {action}");
            }
        });
}
#[cfg(all(test, unix))]
#[test]
fn u229_fix5_blocked_stderr_does_not_delay_fallback() {
    use std::io::{Read, Write};
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    const CHILD: &str = "CYS_TEST_U229_WARN_CHILD";
    if std::env::var_os(CHILD).is_some() {
        // Separate duplex control socket. Neither libtest nor diagnostics use it.
        let control = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
        (&control).write_all(b"S").unwrap();
        for _ in 0..2 {
            launch(
                false,
                || Err::<((), ()), _>("degraded"),
                || {
                    (&control).write_all(b"P").unwrap();
                    Ok::<_, ()>(())
                },
                |reason| {
                    (&control).write_all(b"W").unwrap();
                    warn_once(reason);
                },
            )
            .unwrap();
            (&control).write_all(b"D").unwrap();
        }
        (&control).read_exact(&mut [0]).unwrap();
        return;
    }

    let (mut control, peer) = UnixStream::pair().unwrap();
    let (mut sink, mut err) = UnixStream::pair().unwrap();
    err.set_nonblocking(true).unwrap();
    let mut filled = 0;
    for chunk in [&[0u8; 4096][..], &[0u8][..]] {
        loop {
            match err.write(chunk) {
                Ok(n) if n > 0 => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                other => panic!("filling stderr: {other:?}"),
            }
        }
    }
    assert!(filled > 0);
    err.set_nonblocking(false).unwrap();
    let timeout = Some(Duration::from_secs(3));
    sink.set_read_timeout(timeout).unwrap();
    control.set_read_timeout(timeout).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "conpty_exit::u229_fix5_blocked_stderr_does_not_delay_fallback",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::from(OwnedFd::from(peer)))
        .stderr(Stdio::from(OwnedFd::from(err)))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut seen = [0; 7];
    let result = control.read_exact(&mut seen);
    // Always drain and reap before asserting, including the blocked RED case.
    let expected = b"cysd: degraded, waiting for natural ConPTY EOF\n";
    let mut bytes = vec![0; filled + expected.len()];
    let drained = sink.read_exact(&mut bytes);
    let _ = control.write_all(b"Q");
    let out = child.wait_with_output().unwrap();
    println!(
        "full={filled} before_drain={seen:?} read={result:?} child={}",
        out.status
    );
    assert!(out.status.success(), "{:?}", out.stdout);
    assert_eq!(&seen, b"SPWDPWD", "S=start P=plain W=warn D=done");
    drained.unwrap();
    assert_eq!(&bytes[filled..], expected);
    assert_eq!(sink.read(&mut [0]).unwrap(), 0);
}

pub(crate) fn once_ready<T>(
    slot: &std::sync::OnceLock<T>,
    init: impl FnOnce() -> Option<T>,
) -> Option<&T> {
    if slot.get().is_none() {
        if let Some(value) = init() {
            let _ = slot.set(value);
        }
    }
    slot.get()
}

// Some(false) is a healthy observation of a still-live process or job.
fn poll_until(mut sample: impl FnMut() -> Option<bool>, mut pause: impl FnMut()) -> bool {
    let mut failures = 0;
    loop {
        match sample() {
            Some(true) => return true,
            Some(false) => failures = 0,
            None => {
                failures += 1;
                if failures == 3 {
                    return false;
                }
            }
        }
        pause();
    }
}

fn proved_empty(active: Option<u32>) -> bool {
    active == Some(0)
}

trait Provider {
    fn wait_for_root(&mut self) -> bool;
    fn fence(&mut self);
    fn release(&mut self) -> bool;
    fn drained(&mut self) -> bool;
    fn tree_empty(&mut self) -> bool;
    fn close(&mut self);
}

fn drive(provider: &mut impl Provider) {
    if !provider.wait_for_root() {
        return;
    }
    provider.fence();
    // Release permits drain without disturbing other attached clients. Older
    // providers need close to generate the terminal read in the first place.
    if (provider.release() && provider.drained()) || provider.tree_empty() {
        provider.close();
    }
}

type CloseTask = Box<dyn FnOnce() + Send>;
pub(crate) static CLOSER: Closer =
    Closer::new(|reason| emit_warning(reason, "retaining console until process exit"));

pub(crate) struct Closer {
    queue: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<CloseTask>>>,
    first: std::sync::OnceLock<&'static str>,
    notify: fn(&'static str),
}

impl Closer {
    const fn new(notify: fn(&'static str)) -> Self {
        Self {
            queue: std::sync::OnceLock::new(),
            first: std::sync::OnceLock::new(),
            notify,
        }
    }

    pub(crate) fn start(&self) {
        self.queue.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<CloseTask>(64);
            std::thread::Builder::new().name("conpty-closer".into()).spawn(move || {
                for close in rx { close(); }
            }).ok().map(|_| tx)
        });
    }

    fn defer(&self, task: CloseTask) {
        use std::sync::mpsc::TrySendError;
        let (task, reason) = match self.queue.get() {
            Some(Some(tx)) => match tx.try_send(task) {
                Ok(()) => return,
                Err(TrySendError::Full(t)) => (t, "ConPTY closer full"),
                Err(TrySendError::Disconnected(t)) => (t, "ConPTY closer stopped"),
            },
            _ => (task, "ConPTY closer unavailable"),
        };
        // Even destroying the capture can drop the last HPCON on this caller.
        std::mem::forget(task);
        if self.first.set(reason).is_ok() {
            (self.notify)(reason);
        }
    }
}

struct Closing(Option<CloseTask>, &'static Closer);

impl Closing {
    fn run(mut self) { self.0.take().unwrap()(); }
}

impl Drop for Closing {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() { self.1.defer(task); }
    }
}

// A seat and its observer share one revocable close right. Neither a blocked
// root wait nor a blocked reader holds a private copy of the console.
pub(crate) struct Console<T> {
    slot: std::sync::Mutex<Option<T>>,
    close: fn(T),
}

impl<T: Send + 'static> Console<T> {
    fn new(value: T, close: fn(T)) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self { slot: std::sync::Mutex::new(Some(value)), close })
    }

    fn present(&self) -> bool {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    fn finish(&self) -> bool {
        let value = self.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(value) = value else { return false };
        (self.close)(value);
        true
    }

    // Take ownership before dispatch. Older providers may flush synchronously.
    pub(crate) fn teardown(&self) {
        self.teardown_with(&CLOSER, |closing| {
            let _ = std::thread::Builder::new().name("conpty-close".into()).spawn(move || closing.run());
        });
    }

    fn teardown_with(&self, closer: &'static Closer, spawn: impl FnOnce(Closing)) {
        let value = self.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(value) = value {
            let close = self.close;
            spawn(Closing(Some(Box::new(move || close(value))), closer));
        }
    }
}

#[cfg(windows)]
pub(crate) mod native {
    //! The observer handles natural exit. Explicit seat teardown can claim close first.
    //! No PID lookup. No reader, queue or daemon locks are held across a wait or close.
    use super::{drive, launch, poll_until, Console, Provider, Route};
    use crate::state::{winjob, Surface};
    use crate::writer_gate::WriterGate;
    use portable_pty::{win::conpty::ConPtyMasterPty, Child, CommandBuilder, PtyPair};
    use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectBasicAccountingInformation, QueryInformationJobObject,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    const BACKOFF: Duration = Duration::from_millis(50);

    pub(crate) type Control = Arc<Console<ConPtyMasterPty>>;

    pub(crate) struct Pending {
        route: Route<OwnedHandle>,
        pub(crate) control: Control,
        #[cfg(test)]
        probe: Option<Arc<Probe>>,
    }

    use super::warn_once;

    type SeatChild = Box<dyn Child + Send + Sync>;

    pub(crate) fn spawn(
        pair: &PtyPair,
        builder: CommandBuilder,
    ) -> Result<(SeatChild, Option<Pending>), String> {
        let control = pair.master.conpty_control();
        let release = control
            .as_ref()
            .is_some_and(ConPtyMasterPty::supports_release);
        #[cfg(test)]
        let probe = PROBE.take();
        #[cfg(test)]
        let release = release && !probe.as_ref().is_some_and(|p| p.legacy);

        let (child, route) = launch(
            release,
            || {
                if control.is_none() {
                    return Err("missing ConPTY control");
                }
                let parent = winjob::parent().ok_or("daemon job unavailable")?;
                let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
                if raw.is_null() {
                    return Err("seat job creation failed");
                }
                let tree = unsafe { OwnedHandle::from_raw_handle(raw) };
                let child = pair
                    .slave
                    .spawn_command_in_jobs(builder.clone(), &[parent, tree.as_handle()])
                    .map_err(|_| "seat job list or grouped creation refused")?;
                Ok((child, tree))
            },
            || {
                let child = pair
                    .slave
                    .spawn_command(builder.clone())
                    .map_err(|e| format!("spawn failed: {e}"))?;
                // As before fix3, daemon containment on a plain spawn is best effort.
                // Use the original child handle, even if the child exited immediately.
                if let (Some(parent), Some(process)) = (winjob::parent(), child.as_raw_handle()) {
                    unsafe {
                        windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(
                            parent.as_raw_handle(),
                            process,
                        );
                    }
                }
                Ok::<_, String>(child)
            },
            warn_once,
        )?;
        let pending = control.map(|control| Pending {
            route,
            control: Console::new(control, ConPtyMasterPty::close_console),
            #[cfg(test)]
            probe,
        });
        Ok((child, pending))
    }

    impl Pending {
        pub(crate) fn start(self, seat: &Arc<Surface>, drained: mpsc::Receiver<()>) {
            #[cfg(all(test, windows))]
            if seat.push4.is_some() {
                super::measure::route(match &self.route {
                    Route::Release => "release",
                    Route::Tracked(_) => "job",
                    Route::Natural => "fallback",
                });
            }
            let duplicate = {
                let child = seat.child.lock().unwrap_or_else(|e| e.into_inner());
                child.as_raw_handle().and_then(|raw| {
                    // The child owns this handle throughout the borrow under its mutex.
                    unsafe { BorrowedHandle::borrow_raw(raw) }
                        .try_clone_to_owned()
                        .ok()
                })
            };
            let root = match duplicate {
                Some(handle) => Root::Duplicate(handle),
                None => Root::Original(Arc::clone(seat)),
            };
            let mut observer = Observer {
                route: self.route,
                control: self.control,
                gate: seat.write_tx.gate(),
                root,
                drained,
                id: seat.id,
                #[cfg(all(test, windows))]
                trace: seat.push4.clone(),
                #[cfg(test)]
                probe: self.probe,
            };
            if std::thread::Builder::new()
                .name("conpty-exit".into())
                .spawn(move || drive(&mut observer))
                .is_err()
            {
                #[cfg(all(test, windows))]
                if let Some(t) = &seat.push4 {
                    t.mark(&t.e.start_failed);
                }
                warn_once("ConPTY observer unavailable");
            }
        }
    }

    enum Root {
        Duplicate(OwnedHandle),
        Original(Arc<Surface>),
    }

    impl Root {
        fn wait(&self) -> Option<u32> {
            match self {
                Self::Duplicate(h) => {
                    Some(unsafe { WaitForSingleObject(h.as_raw_handle(), u32::MAX) })
                }
                Self::Original(s) => {
                    let child = s.child.lock().unwrap_or_else(|e| e.into_inner());
                    let raw = child.as_raw_handle()?;
                    // Zero timeout while borrowing. Never block a concurrent kill/wait.
                    Some(unsafe { WaitForSingleObject(raw, 0) })
                }
            }
        }
    }

    struct Observer {
        #[cfg(all(test, windows))]
        trace: Option<Arc<super::measure::Trace>>,
        route: Route<OwnedHandle>,
        control: Control,
        gate: WriterGate,
        root: Root,
        drained: mpsc::Receiver<()>,
        id: u64,
        #[cfg(test)]
        probe: Option<Arc<Probe>>,
    }

    impl Provider for Observer {
        fn wait_for_root(&mut self) -> bool {
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                t.mark(&t.e.observer);
            }
            let proved = poll_until(
                || match self.root.wait() {
                    Some(WAIT_OBJECT_0) => Some(true),
                    Some(WAIT_TIMEOUT) => Some(false),
                    _ => None,
                },
                || std::thread::sleep(BACKOFF),
            );
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                t.mark(if proved {
                    &t.e.root_exit
                } else {
                    &t.e.wait_failed
                });
            }
            if !proved {
                eprintln!(
                    "cysd: surface {} repeated ConPTY wait errors, retiring observer",
                    self.id
                );
            }
            proved
        }

        fn fence(&mut self) {
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                t.mark(&t.e.fencing);
            }
            self.gate.fence_agent();
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                t.mark(&t.e.fenced);
            }
        }

        fn release(&mut self) -> bool {
            if !matches!(self.route, Route::Release) {
                return false;
            }
            let control = self.control.slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some(control) = control else { return false };
            // The provider serializes release against taking HPCON. Do not
            // hold the seat's close right while entering the provider.
            let released = control.release_console();
            if !released && !self.control.present() {
                return false;
            }
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                t.mark(if released {
                    &t.e.released
                } else {
                    &t.e.refused
                });
            }
            if !released {
                warn_once("ConPTY release refused");
            }
            #[cfg(test)]
            if let Some(p) = &self.probe {
                p.released.store(released, Ordering::Release);
            }
            released
        }

        fn drained(&mut self) -> bool {
            self.drained.recv().is_ok()
        }

        fn tree_empty(&mut self) -> bool {
            let Route::Tracked(tree) = &self.route else {
                return false;
            };
            let empty = poll_until(
                || {
                    if !self.control.present() {
                        return Some(true); // deliberate close already took the right
                    }
                    let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                        unsafe { std::mem::zeroed() };
                    let ok = unsafe {
                        QueryInformationJobObject(
                            tree.as_raw_handle(),
                            JobObjectBasicAccountingInformation,
                            (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                            std::mem::size_of_val(&info) as u32,
                            std::ptr::null_mut(),
                        )
                    };
                    if ok == 0 {
                        #[cfg(all(test, windows))]
                        if let Some(t) = &self.trace {
                            t.mark(&t.e.query_error);
                        }
                        return None;
                    }
                    let empty = super::proved_empty(Some(info.ActiveProcesses));
                    #[cfg(all(test, windows))]
                    if let Some(t) = &self.trace {
                        if empty {
                            t.mark(&t.e.empty);
                        } else {
                            t.e.active
                                .store(info.ActiveProcesses as u64, Ordering::Relaxed);
                            t.mark(&t.e.active_at);
                        }
                    }
                    #[cfg(test)]
                    if let Some(p) = &self.probe {
                        let flag = if empty { &p.empty } else { &p.live };
                        flag.store(true, Ordering::Release);
                    }
                    Some(empty)
                },
                || std::thread::sleep(BACKOFF),
            );
            if !empty {
                eprintln!(
                    "cysd: surface {} repeated job query errors, retiring observer",
                    self.id
                );
            }
            empty && self.control.present()
        }

        fn close(&mut self) {
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                if matches!(self.route, Route::Release) {
                    t.mark(&t.e.drained);
                }
                t.mark(&t.e.closing);
            }
            if !self.control.finish() {
                return; // teardown owns close, do not report a second one
            }
            #[cfg(all(test, windows))]
            if let Some(t) = &self.trace {
                t.mark(&t.e.closed);
            }
            #[cfg(test)]
            if let Some(p) = &self.probe {
                p.closed.fetch_add(1, Ordering::Release);
            }
        }
    }

    #[cfg(test)]
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    #[cfg(test)]
    #[derive(Debug, Default)]
    pub(super) struct Probe {
        legacy: bool,
        live: AtomicBool,
        released: AtomicBool,
        pub(super) empty: AtomicBool,
        pub(super) closed: AtomicU32,
    }
    #[cfg(test)]
    impl Probe {
        pub(super) fn saw_live_branch(&self) -> bool {
            self.live.load(Ordering::Acquire) || self.released.load(Ordering::Acquire)
        }
        pub(super) fn finished(&self) -> bool {
            self.closed.load(Ordering::Acquire) > 0
        }
    }
    #[cfg(test)]
    thread_local! {
        static PROBE: std::cell::Cell<Option<Arc<Probe>>> = const { std::cell::Cell::new(None) };
    }
    #[cfg(test)]
    pub(super) fn probe(legacy: bool) -> Arc<Probe> {
        let p = Arc::new(Probe {
            legacy,
            ..Probe::default()
        });
        PROBE.set(Some(Arc::clone(&p)));
        p
    }
}

#[cfg(test)]
#[path = "conpty_exit_tests.rs"]
mod tests;

// The recorder owns no Surface, daemon, PTY or job. Only the three fixture
// threads install a session. Observer and reader paths stamp fixed storage.
#[cfg(all(test, windows))]
pub(crate) mod measure {
    pub(crate) const R13C_READER: &str = "[Console]::OpenStandardInput().CopyTo([IO.Stream]::Null)";
    use crate::{state::Surface, writer_gate::WriterGate};
    use std::cell::RefCell;
    use std::fmt::Write;
    use std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::sync::Arc;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

    #[derive(Debug, Default)]
    pub(crate) struct Events {
        pub observer: AtomicU64,
        pub start_failed: AtomicU64,
        pub wait_failed: AtomicU64,
        pub root_exit: AtomicU64,
        pub fencing: AtomicU64,
        pub fenced: AtomicU64,
        pub released: AtomicU64,
        pub refused: AtomicU64,
        pub drained: AtomicU64,
        pub active: AtomicU64,
        pub active_at: AtomicU64,
        pub empty: AtomicU64,
        pub query_error: AtomicU64,
        pub closing: AtomicU64,
        pub closed: AtomicU64,
        pub read: AtomicU64,
        pub eof: AtomicU64,
        pub error: AtomicU64,
        pub os_error: AtomicU64,
        pub loop_end: AtomicU64,
        pub flag: AtomicU64,
        pub stop_writer: AtomicU64,
        pub checked: AtomicU64,
        pub settle: AtomicU64,
        pub settled: AtomicU64,
        pub queue_draining: AtomicU64,
        pub queue_drained: AtomicU64,
        pub publish: AtomicU64,
        pub published: AtomicU64,
        pub reader_return: AtomicU64,
        pub helper_bound: AtomicU64,
        pub helper_other: AtomicU64,
        pub kill_ok: AtomicU64,
        pub kill_err: AtomicU64,
        pub waited: AtomicU64,
        pub wait_err: AtomicU64,
        pub exit_code: AtomicU64,
        pub drop_master: AtomicU64,
        pub deadline: AtomicU64,
        pub replay_seen: AtomicU64,
        pub final_seen: AtomicU64,
        pub final_missing: AtomicU64,
    }

    pub(crate) struct Trace {
        start: Instant,
        generation: u64,
        gate: usize,
        root: Option<OwnedHandle>,
        info: String,
        pub e: Events,
    }

    impl Trace {
        pub fn now(&self) -> u64 {
            self.time(Instant::now())
        }

        pub fn time(&self, at: Instant) -> u64 {
            at.duration_since(self.start).as_nanos() as u64 + 1 // zero means unobserved
        }

        pub fn mark(&self, slot: &AtomicU64) {
            slot.store(self.now(), Relaxed);
        }

        fn sample(&self, s: &Surface) -> Sample {
            let mut p = Sample {
                ns: self.now(),
                ..Sample::default()
            };
            if let Some(handle) = &self.root {
                let raw = handle.as_raw_handle();
                p.root = match unsafe { WaitForSingleObject(raw, 0) } {
                    WAIT_TIMEOUT => "live",
                    WAIT_OBJECT_0 => {
                        let mut code = 0;
                        if unsafe { GetExitCodeProcess(raw, &mut code) } != 0 {
                            p.code = Some(code);
                        }
                        "exit"
                    }
                    _ => "error",
                };
            } else {
                p.root = "no-handle";
            }
            p.exited = s.exited.load(Relaxed);
            p.gate = s.write_tx.gate().trace_snapshot();
            if let Ok(q) = s.pending_queue.try_lock() {
                p.depth = Some(q.len());
                p.head = q.front().map(|h| h.id.clone());
            }
            p
        }
    }

    pub(crate) struct ReaderReturn<'a>(pub &'a Trace);

    impl Drop for ReaderReturn<'_> {
        fn drop(&mut self) {
            self.0.mark(&self.0.e.reader_return);
        }
    }

    #[derive(Default)]
    struct Sample {
        ns: u64,
        root: &'static str,
        code: Option<u32>,
        exited: bool,
        gate: Option<(usize, bool)>,
        depth: Option<usize>,
        head: Option<String>,
    }

    impl std::fmt::Display for Sample {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(
                f,
                "{}/{}/{:?}/{}/{:?}/{:?}/{}",
                self.ns,
                self.root,
                self.code,
                self.exited as u8,
                self.gate,
                self.depth,
                self.head.as_deref().unwrap_or("-")
            )
        }
    }

    #[derive(Default)]
    struct Attempt {
        before: Sample,
        after: Sample,
        site: String,
        writer: &'static str,
        rollback: u64,
        decision: u64,
        returned: u64,
        success: bool,
        reason: Option<&'static str>,
    }

    struct Session {
        label: &'static str,
        start: Instant,
        trace: Option<Arc<Trace>>,
        route: &'static str,
        enqueue: Vec<Sample>,
        attempts: Vec<Attempt>,
        current: Option<Attempt>,
        omitted: usize,
    }

    thread_local! {
        static CASE: RefCell<Option<Session>> = const { RefCell::new(None) };
    }

    pub(crate) struct Arm;

    pub(crate) fn arm(label: &'static str) -> Arm {
        CASE.replace(Some(Session {
            label,
            start: Instant::now(),
            trace: None,
            route: "no-observer",
            enqueue: Vec::with_capacity(8),
            attempts: Vec::with_capacity(4096),
            current: None,
            omitted: 0,
        }));
        Arm
    }

    pub(crate) fn attach(
        cmd: Option<&str>,
        shell: &str,
        sid: u64,
        pid: u32,
        tx: &crate::writer_gate::WriterSender,
        child: &dyn portable_pty::Child,
    ) -> Option<Arc<Trace>> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        CASE.with_borrow_mut(|slot| {
            let case = slot.as_mut()?;
            let expected = if case.label == "C" {
                "cmd.exe /D /Q /C more"
            } else {
                R13C_READER
            };
            if case.trace.is_some() || cmd != Some(expected) {
                return None;
            }
            let root = child.as_raw_handle().and_then(|raw| {
                // The fixture still exclusively owns its newly spawned child.
                unsafe { BorrowedHandle::borrow_raw(raw) }
                    .try_clone_to_owned()
                    .ok()
            });
            let kind = shell
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let trace = Arc::new(Trace {
                generation: NEXT.fetch_add(1, Relaxed),
                start: case.start,
                root,
                gate: tx.gate().trace_key(),
                info: format!("sid={sid} pid={pid} shell={kind:?}"),
                e: Events::default(),
            });
            case.trace = Some(trace.clone());
            Some(trace)
        })
    }

    pub(crate) fn route(name: &'static str) {
        CASE.with_borrow_mut(|slot| {
            if let Some(c) = slot {
                c.route = name;
            }
        });
    }

    pub(crate) fn enqueue(s: &Surface) {
        if let Some(t) = &s.push4 {
            CASE.with_borrow_mut(|slot| {
                if let Some(c) = slot {
                    c.enqueue.push(t.sample(s));
                }
            });
        }
    }

    pub(crate) fn begin(s: &Surface) {
        if let Some(t) = &s.push4 {
            CASE.with_borrow_mut(|slot| {
                if let Some(c) = slot {
                    c.current = Some(Attempt {
                        before: t.sample(s),
                        writer: "not-submitted",
                        ..Attempt::default()
                    });
                }
            });
        }
    }

    pub(crate) fn site(name: &str) {
        CASE.with_borrow_mut(|slot| {
            if let Some(c) = slot {
                if let (Some(a), Some(t)) = (&mut c.current, &c.trace) {
                    if name == "queue.writer_busy_or_channel_send" {
                        a.rollback = t.now();
                    }
                    if !name.starts_with("queue.handoff_gate_") {
                        a.site.clear();
                    } else {
                        a.site.push('/');
                    }
                    a.site.push_str(name);
                }
            }
        });
    }

    pub(crate) fn writer(gate: &WriterGate, result: &'static str) {
        CASE.with_borrow_mut(|slot| {
            if let Some(c) = slot {
                if let (Some(a), Some(t)) = (&mut c.current, &c.trace) {
                    if gate.trace_key() == t.gate {
                        a.decision = t.now();
                        a.writer = result;
                    }
                }
            }
        });
    }

    pub(crate) fn finish(s: &Surface, success: bool, reason: Option<&'static str>) {
        if let Some(t) = &s.push4 {
            CASE.with_borrow_mut(|slot| {
                if let Some(c) = slot {
                    if let Some(mut a) = c.current.take() {
                        a.returned = t.now();
                        a.success = success;
                        a.reason = reason;
                        a.after = t.sample(s);
                        if c.attempts.len() < c.attempts.capacity() {
                            c.attempts.push(a);
                        } else {
                            c.omitted += 1;
                        }
                    }
                }
            });
        }
    }

    impl Drop for Arm {
        fn drop(&mut self) {
            let Some(mut c) = CASE.take() else {
                return;
            };
            let Some(t) = c.trace else {
                eprintln!("TRACE4 {} unbound", c.label);
                return;
            };
            let key = format!("TRACE4 {} gen={}", c.label, t.generation);
            eprintln!(
                "{key} {} route={} panic={} ns={} omitted={} partial={} events={:?}",
                t.info,
                c.route,
                std::thread::panicking(),
                t.now(),
                c.omitted,
                c.current.is_some(),
                t.e
            );
            for p in c.enqueue {
                eprintln!("{key} enqueue={p}");
            }
            if let Some(a) = c.current.take() {
                c.attempts.push(a);
            }
            for (i, chunk) in c.attempts.chunks(8).enumerate() {
                let mut line = String::new();
                for a in chunk {
                    let _ = write!(
                        line,
                        " | {} {} {}@{} rollback={} {}@{} {:?} {}",
                        a.before,
                        a.site,
                        a.writer,
                        a.decision,
                        a.rollback,
                        a.success as u8,
                        a.returned,
                        a.reason,
                        a.after
                    );
                }
                eprintln!("{key} first={}{}", i * 8, line);
            }
        }
    }
}
