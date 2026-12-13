//! Windows ConPTY lifetime. The deterministic decision is also exercised on Unix hosts.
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
    use super::{drive, Provider};
    use crate::state::{winjob, Surface};
    use crate::writer_gate::WriterGate;
    use portable_pty::{win::conpty::ConPtyMasterPty, MasterPty};
    use std::io;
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
        tree: OwnedHandle,
        control: ConPtyMasterPty,
        sender: mpsc::Sender<Observer>,
    }

    impl Pending {
        pub(crate) fn prepare(master: &dyn MasterPty) -> Result<Self, String> {
            let control = master
                .conpty_control()
                .ok_or("missing ConPTY lifetime control")?;
            // Unnamed, non-inheritable and accounting-only. The daemon owns the outer kill job.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(format!("create seat job: {}", io::Error::last_os_error()));
            }
            let tree = unsafe { OwnedHandle::from_raw_handle(raw) };
            let (sender, rx) = mpsc::channel::<Observer>();
            std::thread::Builder::new()
                .name("conpty-exit".into())
                .spawn(move || {
                    if let Ok(mut observer) = rx.recv() {
                        drive(&mut observer);
                    }
                })
                .map_err(|e| format!("start ConPTY observer: {e}"))?;
            Ok(Self {
                tree,
                control,
                sender,
            })
        }

        pub(crate) fn jobs(&self) -> Result<[BorrowedHandle<'_>; 2], String> {
            Ok([winjob::parent()?, self.tree.as_handle()])
        }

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
            let observer = Observer {
                tree: self.tree,
                control: Some(self.control),
                gate: seat.write_tx.gate(),
                root,
                drained,
                id: seat.id,
                #[cfg(test)]
                probe: PROBE.take(),
            };
            // The only receiver waits unconditionally before the OS child is created.
            assert!(
                self.sender.send(observer).is_ok(),
                "ConPTY observer disappeared"
            );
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
        tree: OwnedHandle,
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
            let mut warned = false;
            loop {
                match self.root.wait() {
                    Some(WAIT_OBJECT_0) => return true,
                    Some(WAIT_TIMEOUT) => (),
                    status if !warned => {
                        eprintln!("cysd: surface {} ConPTY wait failed {status:?}", self.id);
                        warned = true;
                    }
                    _ => (),
                }
                std::thread::sleep(BACKOFF);
            }
        }

        fn fence(&mut self) {
            self.gate.fence_agent();
        }

        fn release(&mut self) -> bool {
            #[cfg(test)]
            if self.probe.as_ref().is_some_and(|p| p.legacy) {
                return false;
            }
            let released = self.control.as_ref().unwrap().release_console();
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
            let mut warned = false;
            loop {
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                    unsafe { std::mem::zeroed() };
                let ok = unsafe {
                    QueryInformationJobObject(
                        self.tree.as_raw_handle(),
                        JobObjectBasicAccountingInformation,
                        (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                        std::mem::size_of_val(&info) as u32,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    if !warned {
                        eprintln!(
                            "cysd: surface {} job query: {}",
                            self.id,
                            io::Error::last_os_error()
                        );
                        warned = true;
                    }
                } else if super::proved_empty(Some(info.ActiveProcesses)) {
                    #[cfg(test)]
                    if let Some(p) = &self.probe {
                        p.empty.store(true, Ordering::Release);
                    }
                    return true;
                } else {
                    #[cfg(test)]
                    if let Some(p) = &self.probe {
                        p.live.store(true, Ordering::Release);
                    }
                }
                std::thread::sleep(BACKOFF);
            }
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
