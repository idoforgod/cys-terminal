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
            warn(reason);
            plain().map(|child| (child, Route::Natural))
        }
    }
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

#[cfg(windows)]
pub(crate) mod native {
    //! One worker owns the wait, lifetime release and final close for one Windows PTY.
    //! No PID lookup. No reader, queue or daemon locks are held across a wait or close.
    use super::{drive, launch, poll_until, Provider, Route};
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

    pub(crate) struct Pending {
        route: Route<OwnedHandle>,
        control: ConPtyMasterPty,
        #[cfg(test)]
        probe: Option<Arc<Probe>>,
    }

    fn warn_once(reason: &'static str) {
        static WARN: std::sync::Once = std::sync::Once::new();
        WARN.call_once(|| eprintln!("cysd: {reason}, waiting for natural ConPTY EOF"));
    }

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
            control,
            #[cfg(test)]
            probe,
        });
        Ok((child, pending))
    }

    impl Pending {
        pub(crate) fn start(self, seat: &Arc<Surface>, drained: mpsc::Receiver<()>) {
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
                control: Some(self.control),
                gate: seat.write_tx.gate(),
                root,
                drained,
                id: seat.id,
                #[cfg(test)]
                probe: self.probe,
            };
            if std::thread::Builder::new()
                .name("conpty-exit".into())
                .spawn(move || drive(&mut observer))
                .is_err()
            {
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
        route: Route<OwnedHandle>,
        control: Option<ConPtyMasterPty>,
        gate: WriterGate,
        root: Root,
        drained: mpsc::Receiver<()>,
        id: u64,
        #[cfg(test)]
        probe: Option<Arc<Probe>>,
    }

    impl Provider for Observer {
        fn wait_for_root(&mut self) -> bool {
            let proved = poll_until(
                || match self.root.wait() {
                    Some(WAIT_OBJECT_0) => Some(true),
                    Some(WAIT_TIMEOUT) => Some(false),
                    _ => None,
                },
                || std::thread::sleep(BACKOFF),
            );
            if !proved {
                eprintln!(
                    "cysd: surface {} repeated ConPTY wait errors, retiring observer",
                    self.id
                );
            }
            proved
        }

        fn fence(&mut self) {
            self.gate.fence_agent();
        }

        fn release(&mut self) -> bool {
            if !matches!(self.route, Route::Release) {
                return false;
            }
            let released = self.control.as_ref().unwrap().release_console();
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
                        return None;
                    }
                    let empty = super::proved_empty(Some(info.ActiveProcesses));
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
            empty
        }

        fn close(&mut self) {
            self.control.take().unwrap().close_console();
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
mod tests;
