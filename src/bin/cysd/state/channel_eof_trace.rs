//! One-shot Windows channel fixture instrumentation. No reader-side I/O before timeout.
use super::Surface;
use std::cell::Cell;
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

thread_local! {
    static NEXT: Cell<Option<u8>> = const { Cell::new(None) };
}

pub(crate) struct Arm;
pub(crate) fn arm(row: u8) -> Arm {
    NEXT.set(Some(row));
    Arm
}
impl Drop for Arm {
    fn drop(&mut self) {
        NEXT.set(None);
    }
}

// The allocation belongs to this Surface alone, even if a later daemon reuses its ID.
pub(crate) fn take() -> Option<Box<Trace>> {
    static GENERATION: AtomicU64 = AtomicU64::new(1);
    NEXT.take().map(|row| {
        Box::new(Trace {
            row,
            generation: GENERATION.fetch_add(1, Ordering::Relaxed),
            start: Instant::now(),
            read: AtomicU64::new(0),
            data: AtomicU64::new(0),
            terminal: OnceLock::new(),
            published: OnceLock::new(),
            returned: OnceLock::new(),
            timed_out: AtomicBool::new(false),
        })
    })
}

pub(crate) struct Trace {
    row: u8,
    generation: u64,
    start: Instant,
    read: AtomicU64,
    data: AtomicU64,
    terminal: OnceLock<(u64, Terminal)>,
    published: OnceLock<u64>,
    returned: OnceLock<(u64, bool)>,
    timed_out: AtomicBool,
}

#[derive(Debug)]
enum Terminal {
    Eof,
    Error {
        kind: io::ErrorKind,
        os: Option<i32>,
    },
}

impl Trace {
    // One monotonic origin. Zero is reserved for "no sample".
    fn ns(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64 + 1
    }

    pub(super) fn read_started(&self) {
        self.read.store(self.ns(), Ordering::Release);
    }

    pub(super) fn data_returned(&self) {
        self.data.store(self.ns(), Ordering::Release);
    }

    pub(super) fn eof(&self) {
        let _ = self.terminal.set((self.ns(), Terminal::Eof));
    }

    pub(super) fn read_error(&self, e: &io::Error) {
        let _ = self.terminal.set((
            self.ns(),
            Terminal::Error {
                kind: e.kind(),
                os: e.raw_os_error(),
            },
        ));
    }

    pub(super) fn published(&self) {
        let _ = self.published.set(self.ns());
    }
}

impl fmt::Display for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "row={} gen={} ns={} read_enter={} last_data={} ",
            self.row,
            self.generation,
            self.ns(),
            self.read.load(Ordering::Acquire),
            self.data.load(Ordering::Acquire)
        )?;
        match self.terminal.get() {
            Some((t, Terminal::Eof)) => write!(f, "pty_eof={t} ")?,
            Some((t, Terminal::Error { kind, os })) => write!(f, "pty_error={t}:{kind:?}:{os:?} ")?,
            None => write!(f, "pty_terminal=unobserved ")?,
        }
        write!(
            f,
            "published={:?} reader_return_ns_panicking={:?}",
            self.published.get(),
            self.returned.get()
        )
    }
}

// Declared before the reader, so the return stamp follows the reader handle drop.
// A late completion can still be seen after a timeout without joining the reader.
pub(super) struct Reader<'a>(pub(super) &'a Trace);
impl Drop for Reader<'_> {
    fn drop(&mut self) {
        let t = self.0;
        let _ = t.returned.set((t.ns(), std::thread::panicking()));
        if t.timed_out.load(Ordering::Acquire) {
            use std::io::Write;
            let _ = writeln!(io::stderr(), "channel EOF TRACE1 late {t}");
        }
    }
}

pub(crate) struct Wait<'a> {
    label: &'a str,
    seat: &'a Surface,
    after_kill: Option<u64>,
    last_running: Cell<Option<u64>>,
    first_exit: Cell<Option<(u64, u32)>>,
    wait_error: Cell<Option<(u64, io::ErrorKind, Option<i32>)>>,
}

impl<'a> Wait<'a> {
    pub(crate) fn new(label: &'a str, seat: &'a Surface) -> Self {
        Self {
            label,
            seat,
            after_kill: seat.channel_eof.as_ref().map(|t| t.ns()),
            last_running: Cell::new(None),
            first_exit: Cell::new(None),
            wait_error: Cell::new(None),
        }
    }

    // WinChild::try_wait queries GetExitCodeProcess. Never wait on the child lock
    // and stop sampling as soon as the first exit is observed.
    pub(crate) fn observe_child(&self) {
        if self.first_exit.get().is_some() {
            return;
        }
        let Some(t) = &self.seat.channel_eof else {
            return;
        };
        let Ok(mut child) = self.seat.child.try_lock() else {
            return;
        };
        match child.try_wait() {
            Ok(Some(status)) => self.first_exit.set(Some((t.ns(), status.exit_code()))),
            Ok(None) => self.last_running.set(Some(t.ns())),
            Err(e) => self
                .wait_error
                .set(Some((t.ns(), e.kind(), e.raw_os_error()))),
        }
    }
}

// The existing final assert formats this argument only after the predicate failed.
impl fmt::Display for Wait<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(t) = &self.seat.channel_eof else {
            return write!(f, "{} TRACE1 unarmed", self.label);
        };
        t.timed_out.store(true, Ordering::Release);
        let line = format!(
            "channel EOF TRACE1 {} sid={} pid={} after_kill_ns={:?} last_running_ns={:?} try_wait_exit_ns_code={:?} wait_error={:?} output_gen={} exited_now={} {t}",
            self.label, self.seat.id, self.seat.pid, self.after_kill, self.last_running.get(),
            self.first_exit.get(), self.wait_error.get(), self.seat.output_gen.load(Ordering::Acquire),
            self.seat.exited.load(Ordering::Acquire),
        );
        eprintln!("{line}");
        f.write_str(&line)
    }
}
