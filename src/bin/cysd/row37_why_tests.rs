// Included only by handlers::tests::row37_floor, as its child, so that it reaches the group's own helpers.
// A measure, no repair: for each seat of the group it keeps in memory what every attempt saw, and writes the
// lines when the attempt is over (or the test ends, also by a panic). Nothing is written between arming and
// the end of an attempt. Unless WHY37=1 is set nothing is kept and the product's own lines run.
use super::*;
use crate::state::{FirstCall, InjectGuard, WriteReq};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write as _;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("WHY37").is_ok_and(|v| v == "1"))
}
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn ms(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.0
}
/// One write for all lines; the first newline ends the test runner's own open line.
fn write_out(lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let text = format!("\n{}\n", lines.join("\n"));
    let mut out = std::io::stderr().lock();
    if out.write_all(text.as_bytes()).and_then(|_| out.flush()).is_err() && on() {
        std::process::exit(37); // a lost line must never look like a complete measure
    }
}

// ---- one test seat and its lines ----

#[derive(Clone)]
struct Closing {
    word: u64,
    no: &'static str,
    at: Instant,
    text: String,
}
pub(crate) struct Pane {
    test: String,
    seat: usize,
    made: Instant,
    /// Held weakly only so that the address, which is the key below, is not given to another seat.
    _latch: Weak<FirstCall>,
    attempts: AtomicUsize,
    tries: Mutex<Vec<Arc<Try>>>,
    closings: Mutex<Vec<Closing>>,
    waiting: Mutex<Vec<String>>,
    kept: Mutex<Vec<String>>,
    over: AtomicBool,
}
static PANES: Mutex<Vec<Arc<Pane>>> = Mutex::new(Vec::new());
static BY_LATCH: Mutex<Option<HashMap<usize, Arc<Pane>>>> = Mutex::new(None);
/// Attempts between arming and their end, in the whole process.
static LIVE: AtomicUsize = AtomicUsize::new(0);
/// Threads that still wait for a killed process (kind B).
static HELPERS: AtomicUsize = AtomicUsize::new(0);

struct AtTestEnd(RefCell<Option<String>>);
impl Drop for AtTestEnd {
    fn drop(&mut self) {
        let Some(test) = self.0.borrow_mut().take() else { return };
        let panes: Vec<Arc<Pane>> = locked(&PANES).iter().filter(|p| p.test == test).cloned().collect();
        for p in panes {
            p.over.store(true, Ordering::Release);
            let tries = locked(&p.tries).clone();
            for t in tries {
                t.end("open");
            }
            p.write();
        }
    }
}
thread_local! {
    static AT_TEST_END: AtTestEnd = const { AtTestEnd(RefCell::new(None)) };
    /// Length, first 16 bytes and output generation of what the reader of this thread has just read.
    static OUTPUT: Cell<Option<(usize, [u8; 16], u64)>> = const { Cell::new(None) };
    static SCOPE: RefCell<Option<Arc<Try>>> = const { RefCell::new(None) };
}

/// Called where a seat is made, before its reader starts. Only seats of this group are kept.
pub(crate) fn seat_made(s: &Surface) {
    if !on() {
        return;
    }
    let me = std::thread::current();
    let Some(test) = me.name().and_then(|n| n.split_once("row37_floor::")).map(|(_, t)| t.to_string()) else {
        return;
    };
    places();
    if LIVE.load(Ordering::Acquire) == 0 {
        write_all_waiting();
    }
    AT_TEST_END.with(|t| *t.0.borrow_mut() = Some(test.clone()));
    static SEAT: AtomicUsize = AtomicUsize::new(0);
    let latch = &s.clear_floor.first_call;
    let pane = Arc::new(Pane {
        test,
        seat: SEAT.fetch_add(1, Ordering::Relaxed) + 1,
        made: Instant::now(),
        _latch: Arc::downgrade(latch),
        attempts: AtomicUsize::new(0),
        tries: Mutex::new(Vec::new()),
        closings: Mutex::new(Vec::new()),
        waiting: Mutex::new(Vec::new()),
        kept: Mutex::new(Vec::new()),
        over: AtomicBool::new(false),
    });
    locked(&BY_LATCH).get_or_insert_with(HashMap::new).insert(Arc::as_ptr(latch) as usize, pane.clone());
    locked(&PANES).push(pane.clone());
    pane.row(0, "seat.made", "");
}
pub(crate) fn pane(latch: &FirstCall) -> Option<Arc<Pane>> {
    if !on() {
        return None;
    }
    locked(&BY_LATCH).as_ref()?.get(&(latch as *const FirstCall as usize)).cloned()
}
fn write_all_waiting() {
    let panes: Vec<Arc<Pane>> = locked(&PANES).clone();
    for p in panes {
        p.write();
    }
}
impl Pane {
    fn keep(&self, line: String) {
        locked(&self.kept).push(line.clone());
        locked(&self.waiting).push(line);
        // After its test nothing else would write it; but never while an attempt of a later test is open.
        if self.over.load(Ordering::Acquire) && LIVE.load(Ordering::Acquire) == 0 {
            self.write();
        }
    }
    fn row(&self, n: usize, point: &str, values: &str) {
        self.keep(format!("WHY37 test={} seat={} attempt={n} ms={:.3} point={point} {values}", self.test, self.seat, ms(self.made)));
    }
    fn write(&self) {
        let lines = std::mem::take(&mut *locked(&self.waiting));
        write_out(&lines);
    }
    /// The attempt whose permit has the generation of this latch word.
    fn holder(&self, word: u64) -> Option<Arc<Try>> {
        let of = |t: &Arc<Try>| t.word.load(Ordering::Acquire) >> 3;
        locked(&self.tries).iter().find(|t| of(t) != 0 && of(t) == word >> 3).cloned()
    }
}
/// Called right AFTER a step on a latch; `before` and `after` come out of that step. Only now is the seat looked up.
pub(crate) fn latch(latch: &FirstCall, how: &str, at: &Location<'_>, before: u64, after: u64) {
    let now = Instant::now();
    let output = OUTPUT.take();
    let Some(p) = pane(latch) else { return };
    let place = place(at);
    let closed = before & 7 == 1 && after != before;
    let no = match (&output, place.contains("(settled_zero)")) {
        (Some(_), _) => "A1",
        (None, true) => "own_end",
        (None, false) => "A2",
    };
    let output = output.map_or(String::new(), |(bytes, first, output_gen)| {
        let first: String = first.iter().take(bytes).map(|b| format!("{b:02x}")).collect();
        format!("bytes={bytes} first16={first} output_gen={output_gen}")
    });
    if closed {
        let text = format!("closed_by={place} closed_ms={:.3} {output}", now.duration_since(p.made).as_secs_f64() * 1000.0);
        locked(&p.closings).push(Closing { word: before, no, at: now, text });
    }
    let what = if closed { format!("CLOSED no={no}") } else { "unchanged".to_string() };
    let (n, owner) = p.holder(before).map_or((0, " owner=none"), |t| (t.n, ""));
    p.row(n, &format!("latch.{how}"), &format!("{what}{owner} place={place} before={} after={} {output}", phase(before), phase(after)));
}
pub(crate) fn phase(word: u64) -> String {
    let name = match word & 7 {
        0 => "none",
        1 => "open",
        2 => "zero",
        3 => "entered",
        4 => "effect",
        5 => "zero_entered",
        _ => "other",
    };
    format!("{name}/{}", word >> 3)
}
/// The seat's own output, noted by the reader just before it closes the permit; the closing step takes it.
/// Plain values into the thread's own cell: no lock, no look-up and no text before that step.
pub(crate) fn output(chunk: &[u8], output_gen: u64) {
    if on() {
        let mut first = [0; 16];
        let n = chunk.len().min(16);
        first[..n].copy_from_slice(&chunk[..n]);
        OUTPUT.set(Some((chunk.len(), first, output_gen)));
    }
}
/// File, line and function of every call that can close a permit, read once before the first seat is made.
fn places() -> &'static HashMap<(&'static str, u32), String> {
    static PLACES: OnceLock<HashMap<(&'static str, u32), String>> = OnceLock::new();
    PLACES.get_or_init(|| {
        let calls = [".invalidate()", ".revoke(", ".resolution()", ".reset()", "abort_if_pending()", "abort_writers(", "invalidate(&mut"];
        let mut found = HashMap::new();
        for (file, text) in [
            ("state.rs", include_str!("state.rs")),
            ("usage.rs", include_str!("usage.rs")),
            ("handlers.rs", include_str!("handlers.rs")),
            ("agent_write.rs", include_str!("agent_write.rs")),
        ] {
            let mut name = String::new();
            for (i, line) in text.lines().enumerate() {
                let t = line.trim_start();
                if let Some(p) = t.find("fn ") {
                    if t[..p].chars().all(|c| c.is_ascii_alphanumeric() || " ()_:".contains(c)) {
                        name = t[p + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    }
                }
                if calls.iter().any(|c| t.contains(c)) {
                    found.insert((file, i as u32 + 1), name.clone());
                }
            }
        }
        found
    })
}
fn base(path: &str) -> &str {
    path.rsplit(|c: char| c == '/' || c == '\\').next().unwrap_or(path)
}
pub(crate) fn place(at: &Location<'_>) -> String {
    let file = base(at.file());
    let name = places().iter().find(|((f, l), _)| *f == file && *l == at.line()).map(|(_, n)| n.as_str());
    format!("{file}:{}({})", at.line(), name.unwrap_or("-"))
}

// ---- one attempt ----

#[derive(Default)]
struct Seen {
    /// The first refusal: number, place, time. "closed" = the permit was found closed; `end` looks up by whom.
    refused: Option<(String, String, Instant)>,
    last: String,
    /// Was `spend` asked in this attempt?
    spend: bool,
    /// Was the native write called in this attempt?
    native: bool,
    generation: Option<(u64, u64)>,
}
impl Seen {
    fn at(&mut self, point: &str) {
        self.last = point.to_string();
        self.spend |= point.starts_with("spend.");
        self.native |= point == "native";
    }
}
pub(crate) struct Try {
    pane: Arc<Pane>,
    n: usize,
    /// The latch word of its permit; 0 before one is given.
    word: AtomicU64,
    seen: Mutex<Seen>,
    ended: AtomicBool,
}
/// The attempt a guard belongs to. Dropped with the guard: also a panic ends the attempt and writes its lines.
#[derive(Default)]
pub(crate) struct Attempt(OnceLock<Arc<Try>>);
impl Attempt {
    pub(crate) fn asked(&self) -> Option<&Arc<Try>> {
        self.0.get()
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(t) = self.0.get() {
            t.end("unused");
        }
    }
}
/// A new attempt begins where the permit is asked for.
pub(crate) fn begin(latch: &FirstCall, slot: &Attempt) -> Option<Arc<Try>> {
    let pane = pane(latch)?;
    if let Some(t) = slot.asked() {
        t.note("writer.again", "the same guard was used before");
        return Some(t.clone());
    }
    LIVE.fetch_add(1, Ordering::AcqRel);
    let n = pane.attempts.fetch_add(1, Ordering::AcqRel) + 1;
    let t = Arc::new(Try { pane: pane.clone(), n, word: AtomicU64::new(0), seen: Mutex::new(Seen::default()), ended: AtomicBool::new(false) });
    let _ = slot.0.set(t.clone());
    locked(&pane.tries).push(t.clone());
    Some(t)
}
impl Try {
    fn row(&self, point: &str, values: &str) {
        let p = &self.pane;
        p.keep(format!("WHY37 test={} seat={} attempt={} ms={:.3} point={point} {values}", p.test, p.seat, self.n, ms(p.made)));
    }
    /// The permit is given: from here on a closing step belongs to this attempt.
    pub(crate) fn armed(&self, word: u64) {
        self.word.store(word, Ordering::Release);
    }
    /// Who closed this permit. The closer writes its name after its step: `wait` gives it up to 1,000 ms.
    fn closer(&self, wait: bool) -> Option<Closing> {
        let (word, t0) = (self.word.load(Ordering::Acquire), Instant::now());
        loop {
            let c = locked(&self.pane.closings).iter().find(|c| c.word == word).cloned();
            if c.is_some() || !wait || t0.elapsed() > Duration::from_millis(1000) {
                return c;
            }
            std::thread::yield_now();
        }
    }
    pub(crate) fn refused(&self) -> bool {
        locked(&self.seen).refused.is_some()
    }
    pub(crate) fn native_reached(&self) -> &'static str {
        if locked(&self.seen).native { "native_reached=yes" } else { "native_reached=no" }
    }
    pub(crate) fn note(&self, point: &str, values: &str) {
        locked(&self.seen).at(point);
        self.row(point, values);
    }
    pub(crate) fn refuse(&self, no: &str, point: &str, values: &str) {
        let what = {
            let mut seen = locked(&self.seen);
            seen.at(point);
            // A9 means only: refused before `spend` was asked. Behind it a gate without a number of its own is N.
            let no = if no == "A9" && seen.spend { "N" } else { no };
            if seen.refused.is_none() {
                seen.refused = Some((no.to_string(), point.to_string(), Instant::now()));
                format!("REFUSED no={no}")
            } else {
                format!("then no={no}")
            }
        };
        self.row(point, &format!("{what} {values}"));
    }
    pub(crate) fn refuse_end(&self, no: &str, point: &str, values: &str) {
        self.refuse(no, point, values);
        self.end("refused");
    }
    pub(crate) fn step(&self, no: &str, point: &str, ok: bool) -> bool {
        if ok {
            self.note(point, "answer=ok");
        } else if self.refused() {
            self.note(point, "answer=no passed_on");
        } else {
            self.refuse(no, point, "answer=no");
        }
        ok
    }
    /// The permit `word` was asked for (still open? entered?); `now` is the latch after a "no". No waiting here: the
    /// caller may hold the product's locks. Who closed it is looked up in `end`.
    pub(crate) fn permit(&self, point: &str, word: u64, ok: bool, now: u64) -> bool {
        if ok {
            self.note(point, "answer=ok");
        } else {
            self.refuse("closed", point, &format!("answer=no permit={} latch={}", phase(word), phase(now)));
        }
        ok
    }
    pub(crate) fn deadline(&self, point: &str, now: Instant, at: Option<Instant>) -> bool {
        let left = at.map(|at| match at.checked_duration_since(now) {
            Some(d) => d.as_secs_f64() * 1000.0,
            None => -(now.duration_since(at).as_secs_f64() * 1000.0),
        });
        let ok = at.is_some_and(|at| now < at);
        let text = format!("answer={} left_ms={left:?}", if ok { "ok" } else { "no" });
        if ok {
            self.note(point, &text);
        } else {
            self.refuse("A5", point, &text);
        }
        ok
    }
    /// The output generation against the expected one. A wait loop asks this many times: only a new answer is kept.
    pub(crate) fn generation(&self, expected: u64, observed: u64) {
        if locked(&self.seen).generation.replace((expected, observed)) == Some((expected, observed)) {
            return;
        }
        let text = format!("expected={expected} observed={observed}");
        if expected == observed {
            self.note("output_moved", &text);
        } else {
            self.refuse("A3", "output_moved", &text);
        }
    }
    /// One step of the store: ok, or kind and OS error number, with its milliseconds.
    pub(crate) fn io<T>(&self, point: &str, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let t0 = Instant::now();
        let r = act();
        let took = ms(t0);
        match &r {
            Ok(_) => self.note(point, &format!("answer=ok took_ms={took:.3}")),
            Err(e) => self.refuse("A8", point, &io_error(e, took)),
        }
        r
    }
    /// The one end of an attempt. "written" and "refused" come from the writer; "unused" = its guard went away before
    /// a writer decided; "open" = the test ended while the guard still lived.
    pub(crate) fn end(&self, outcome: &str) {
        if self.ended.swap(true, Ordering::AcqRel) {
            return;
        }
        let (refused, last, spend) = {
            let seen = locked(&self.seen);
            (seen.refused.clone(), seen.last.clone(), seen.spend)
        };
        let found_closed = refused.as_ref().is_some_and(|r| r.0 == "closed");
        let closer = self.closer(outcome == "refused" && found_closed).filter(|c| c.no != "own_end");
        let text = match (outcome, refused, closer) {
            ("written", ..) => format!("outcome=written at={last}"),
            // A closed permit can never be used: the closing step is the refusal, if no other came before it.
            (_, r, Some(c)) if found_closed || r.as_ref().is_none_or(|r| c.at <= r.2) => {
                format!("outcome=refused no={} at=closed {}", c.no, c.text)
            }
            (_, Some((no, at, _)), _) if found_closed => format!("outcome=refused no={no} at={at} closer=unknown"),
            (_, Some((no, at, _)), _) => format!("outcome=refused no={no} at={at}"),
            // No line named a refusal: before `spend` it was a gate without a print, after it none of the listed causes.
            ("refused", ..) if !spend => format!("outcome=refused no=A9 at=after:{last} gate=unnamed"),
            ("refused", ..) => format!("outcome=refused no=N at=after:{last}"),
            (other, ..) => format!("outcome={other} at=after:{last}"),
        };
        let p = &self.pane;
        p.keep(format!("WHY37 END test={} seat={} attempt={} ms={:.3} {text}", p.test, p.seat, self.n, ms(p.made)));
        if LIVE.fetch_sub(1, Ordering::AcqRel) == 1 {
            write_all_waiting();
        }
    }
}
fn io_error(e: &std::io::Error, took: f64) -> String {
    let number = e.raw_os_error().map_or("none".to_string(), |n| n.to_string());
    format!("answer=no kind={:?} os_error={number} took_ms={took:.3}", e.kind())
}
/// The attempt that the current thread works for, while `spend` and the store run.
pub(crate) struct Scope(Option<Arc<Try>>);
impl Drop for Scope {
    fn drop(&mut self) {
        SCOPE.with(|s| *s.borrow_mut() = self.0.take());
    }
}
pub(crate) fn scope(t: Option<Arc<Try>>) -> Scope {
    Scope(SCOPE.with(|s| std::mem::replace(&mut *s.borrow_mut(), t)))
}
pub(crate) fn scoped() -> Option<Arc<Try>> {
    if !on() {
        return None;
    }
    SCOPE.with(|s| s.borrow().clone())
}
/// For `spend`: the attempt already in scope, else the one that holds this permit.
pub(crate) fn scope_of(latch: &FirstCall, permit: u64) -> Scope {
    let t = scoped().or_else(|| pane(latch).and_then(|p| p.holder(permit)));
    scope(t)
}

// ---- kind B: is the ended process still counted as living ----

struct Look {
    /// Before the first call: both watches count from here.
    at: Instant,
    alive: bool,
    text: String,
    /// Windows: the opened handle, kept only while the process still counts as living.
    #[cfg_attr(unix, allow(dead_code))]
    handle: usize,
}
// The calls are those of crate::state::pid_alive (its Windows variant, where they compile today), once each.
#[cfg(windows)]
fn look(pid: u32) -> Look {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    let at = Instant::now();
    if pid == 0 {
        return Look { at, alive: false, text: "pid=0".to_string(), handle: 0 };
    }
    let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if h.is_null() {
        let e = unsafe { GetLastError() };
        return Look { at, alive: e == ERROR_ACCESS_DENIED, text: format!("open=no os_error={e}"), handle: 0 };
    }
    let w = unsafe { WaitForSingleObject(h, 0) };
    let e = unsafe { GetLastError() };
    let alive = w != WAIT_OBJECT_0;
    if !alive {
        unsafe { CloseHandle(h) };
    }
    Look { at, alive, text: format!("open=ok wait={w} os_error={e}"), handle: if alive { h as usize } else { 0 } }
}
#[cfg(unix)]
fn look(pid: u32) -> Look {
    let at = Instant::now();
    let alive = pid != 0 && unsafe { libc::kill(pid as libc::pid_t, 0) == 0 };
    let e = if alive { 0 } else { std::io::Error::last_os_error().raw_os_error().unwrap_or(-1) };
    Look { at, alive, text: format!("kill0={alive} os_error={e}"), handle: 0 }
}
#[cfg(windows)]
fn close(l: &Look) {
    if l.handle != 0 {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(l.handle as windows_sys::Win32::Foundation::HANDLE) };
    }
}
#[cfg(unix)]
fn close(_: &Look) {}
/// At most so long is asked whether an ended process still counts as living.
const WATCH: Duration = Duration::from_secs(5);
/// Without an opened handle (always on a Mac; on Windows when opening was refused) the NUMBER is asked again every
/// millisecond, at most `most`; what a look opens is closed at once. On Windows a number alone does not prove that it
/// is the same process, so it gives no B number there.
fn until_ended_by_number(from: Instant, pid: u32, most: Duration) -> String {
    let no = |b: &'static str| if cfg!(windows) { "- inconclusive" } else { b };
    loop {
        let l = look(pid);
        close(&l);
        let t = from.elapsed();
        if !l.alive {
            return format!("no={} ended_after_ms={:.3} asked=number {}", ended(t, most, no("B1")), t.as_secs_f64() * 1000.0, l.text);
        }
        if t >= most {
            return format!("no={} still_living_after_ms={:.3} asked=number {}", no("B2"), t.as_secs_f64() * 1000.0, l.text);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
/// An answer that comes after the limit proves nothing about the time before it.
fn ended(t: Duration, most: Duration, no: &'static str) -> &'static str {
    if t <= most { no } else { "- inconclusive late" }
}
/// Asks the ONE opened handle every millisecond, at most `most`: a number given to another process cannot answer.
#[cfg(windows)]
fn until_ended(l: &Look, pid: u32, most: Duration) -> String {
    if l.handle == 0 {
        return until_ended_by_number(l.at, pid, most);
    }
    use windows_sys::Win32::Foundation::{GetLastError, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    loop {
        let w = unsafe { WaitForSingleObject(l.handle as windows_sys::Win32::Foundation::HANDLE, 0) };
        let (e, t) = (unsafe { GetLastError() }, l.at.elapsed());
        if w == WAIT_OBJECT_0 {
            return format!("no={} ended_after_ms={:.3} asked=handle", ended(t, most, "B1"), t.as_secs_f64() * 1000.0);
        }
        if t >= most {
            let no = if w == WAIT_TIMEOUT { "B2" } else { "- inconclusive failed" };
            return format!("no={no} still_living_after_ms={:.3} asked=handle wait={w} os_error={e}", t.as_secs_f64() * 1000.0);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[cfg(unix)]
fn until_ended(l: &Look, pid: u32, most: Duration) -> String {
    until_ended_by_number(l.at, pid, most)
}
/// Answers for crate::state::pid_alive when a test file of this group asks; `None` = not asked by the group.
#[track_caller]
pub(crate) fn pid_alive(pid: u32) -> Option<bool> {
    let at = Location::caller();
    if !on() || !base(at.file()).starts_with("row37_") {
        return None;
    }
    let l = look(pid);
    let test = AT_TEST_END.with(|t| t.0.borrow().clone());
    let pane = locked(&PANES).iter().rev().find(|p| Some(&p.test) == test.as_ref()).cloned();
    let Some(pane) = pane else {
        close(&l);
        return Some(l.alive);
    };
    let n = pane.attempts.load(Ordering::Acquire);
    pane.row(n, "pid_alive", &format!("answer={} pid={pid} {} asked_at={}:{}", l.alive, l.text, base(at.file()), at.line()));
    static ASKED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    let first = l.alive && pane.test.starts_with("row37_spend_live_orphan") && !locked(&ASKED).contains(&pid);
    if !first {
        close(&l);
        return Some(l.alive);
    }
    locked(&ASKED).push(pid);
    HELPERS.fetch_add(1, Ordering::AcqRel);
    std::thread::spawn(move || {
        let text = until_ended(&l, pid, WATCH);
        close(&l);
        pane.row(n, "pid_alive.after", &format!("pid={pid} {text}"));
        HELPERS.fetch_sub(1, Ordering::AcqRel);
    });
    Some(true)
}

// ---- the new tests: planted cases, kind B, the counter-trial. Each runs only when its own variable is set ----

fn skipped(test: &str, variable: &str) -> bool {
    if std::env::var(variable).is_ok_and(|v| !v.is_empty() && v != "0") {
        assert!(on(), "{variable} needs WHY37=1");
        return false;
    }
    // These tests are the last of the group: let the helper of kind B finish and write before the process ends.
    let t0 = Instant::now();
    while HELPERS.load(Ordering::Acquire) > 0 && t0.elapsed() < Duration::from_secs(6) {
        std::thread::sleep(Duration::from_millis(5));
    }
    write_all_waiting();
    write_out(&[format!("WHY37 SKIPPED {test}")]);
    true
}
fn rows(seat: &Seat) -> Vec<String> {
    let p = pane(&seat.target.clear_floor.first_call).expect("the seat is known to the measure");
    let rows = locked(&p.kept).clone();
    rows
}
/// Is a line with this word still held back? (The reader may add later lines, so the store need not be empty.)
fn held_back(seat: &Seat, word: &str) -> bool {
    let p = pane(&seat.target.clear_floor.first_call).expect("the seat is known to the measure");
    let held = locked(&p.waiting).iter().any(|r| r.contains(word));
    held
}
fn row_with(seat: &Seat, words: &[&str]) -> String {
    let all = rows(seat);
    all.iter()
        .find(|r| words.iter().all(|w| r.contains(w)))
        .cloned()
        .unwrap_or_else(|| panic!("no line holds {words:?}; the lines are\n{}", all.join("\n")))
}
/// Waits until the output generation has stood still for `still`; `None` after 30 s without such a pause.
fn quiet(s: &Surface, still: Duration) -> Option<f64> {
    let t0 = Instant::now();
    let (mut seen, mut since) = (s.output_gen.load(Ordering::Acquire), Instant::now());
    loop {
        std::thread::sleep(Duration::from_millis(5));
        let now = s.output_gen.load(Ordering::Acquire);
        if now != seen || now % 2 != 0 {
            (seen, since) = (now, Instant::now());
        } else if since.elapsed() >= still {
            return Some(ms(t0));
        }
        if t0.elapsed() > Duration::from_secs(30) {
            return None;
        }
    }
}
/// The first half of `fix1_writer_commit`: the same guard, the same call.
fn arm(seat: &Seat) -> Arc<InjectGuard> {
    let guard = Arc::new(InjectGuard::new(None, seat.target.output_gen.clone(), false, None));
    assert!(seat.target.clear_floor.writer(&seat.daemon, Some(seat.executor), &guard), "the permit is given");
    guard
}
/// Its second half: the same request through the same writer loop.
fn hand_over(guard: Arc<InjectGuard>) -> bool {
    let bytes = spend_run(WriteReq::Inject { text: "/clear".into(), cr_delay_ms: 0, clear_first: true, guard: Some(guard) });
    bytes.windows(6).any(|part| part == b"/clear")
}
const STILL: Duration = Duration::from_millis(3_000);

#[test]
fn why37_planted_p1_output_while_the_permit_is_open() {
    if skipped("why37_planted_p1_output_while_the_permit_is_open", "WHY37_PLANTED") {
        return;
    }
    // The seat of `Seat::new`, but its command writes one short line every second.
    let pack = crate::governance::HOutsidePack::new();
    let daemon = isolated_daemon();
    let command = ["sleep 1; echo why37"; 40].join("; ");
    let target = daemon.create_surface(None, Some(command), None, Some("worker".into()), 24, 80).expect("create surface");
    daemon.surfaces.lock().unwrap().insert(target.id, target.clone());
    let master = daemon.get_surface(make_surface(&daemon, Some("master"))).unwrap();
    bind_caller(&daemon, master.pid, master.id);
    bind_caller(&daemon, target.pid, target.id);
    *target.agent_meta.lock().unwrap() = Some(("claude".into(), "claude".into()));
    let transcript = crate::state::state_dir(&daemon.socket_path).join(format!("{NEW}.jsonl"));
    let seat = Seat { daemon, target, executor: master.pid, transcript, meter_window: METER_WINDOW, disclose_window: true, _pack: pack };
    let t = seat.first_turn(248_874, "confirmed");
    seat.grow(90, t + 1.0);
    let fire = seat.guard()["fire_id"].clone();
    assert_eq!(fix1_claim(&seat, &fire)["claim"], "claimed");
    let guard = arm(&seat);
    let permit = guard.cycle_spend.get().expect("a permit").generation;
    // A second writer is refused meanwhile: the closing below still belongs to the first, which holds the permit.
    let second = Arc::new(InjectGuard::new(None, seat.target.output_gen.clone(), false, None));
    assert!(!seat.target.clear_floor.writer(&seat.daemon, Some(seat.executor), &second), "one permit at a time");
    let t0 = Instant::now();
    while seat.target.clear_floor.first_call.still_open(permit) {
        assert!(t0.elapsed() < Duration::from_secs(20), "the seat wrote nothing in 20 s");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!hand_over(guard), "a closed permit writes nothing");
    row_with(&seat, &["CLOSED no=A1", " attempt=1 ", "before=open", "after=zero", "bytes=", "first16="]);
    row_with(&seat, &["WHY37 END", " attempt=1 ", "outcome=refused no=A1", "closed_by=", "bytes=", "first16="]);
    row_with(&seat, &["WHY37 END", " attempt=2 ", "outcome=refused no=A9 at=writer.holder_or_flags"]);
    assert!(!held_back(&seat, "WHY37 END"));
    write_out(&["WHY37 PLANTED P1 seen".to_string()]);
}

#[test]
fn why37_planted_p2_the_record_cannot_be_stored() {
    if skipped("why37_planted_p2_the_record_cannot_be_stored", "WHY37_PLANTED") {
        return;
    }
    let (seat, _) = spend_seat();
    let dir = crate::state::state_dir(&seat.daemon.socket_path).join("context-floors/v1");
    let file = std::fs::read_dir(&dir)
        .unwrap()
        .map(|r| r.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "json"))
        .expect("the record's file");
    quiet(&seat.target, STILL).expect("a quiet seat");
    // Windows: a second handle that shares nothing (the open call is the one of usage.rs, "Deny delete sharing").
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        // Another program may look at a new file for a moment: ask again for up to 5 s.
        let t0 = Instant::now();
        loop {
            match std::fs::OpenOptions::new().read(true).share_mode(0).open(&file) {
                Ok(f) => break f,
                Err(e) if t0.elapsed() > Duration::from_secs(5) => panic!("the record's file can not be held: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    };
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        assert!(file.exists());
        let mode = std::fs::metadata(&dir).unwrap().permissions();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        mode
    };
    let written = fix1_writer_commit(&seat);
    #[cfg(windows)]
    drop(held);
    #[cfg(unix)]
    std::fs::set_permissions(&dir, mode).unwrap();
    assert!(!written, "an unstored spend writes nothing");
    let row = row_with(&seat, &["point=store.", "REFUSED no=A8", "os_error="]);
    assert!(!row.contains("os_error=none"), "the error has no number: {row}");
    row_with(&seat, &["WHY37 END", "outcome=refused no=A8 at=store."]);
    assert_eq!(rows(&seat).iter().filter(|r| r.contains("REFUSED")).count(), 1, "one attempt names one first refusal");
    assert!(!held_back(&seat, "WHY37 END"));
    write_out(&["WHY37 PLANTED P2 seen".to_string()]);
}

#[test]
fn why37_planted_p3_the_offer_is_taken_away() {
    if skipped("why37_planted_p3_the_offer_is_taken_away", "WHY37_PLANTED") {
        return;
    }
    let (seat, _) = spend_seat();
    quiet(&seat.target, STILL).expect("a quiet seat");
    let guard = arm(&seat);
    seat.target.clear_floor.why37_take_offer();
    assert!(!hand_over(guard), "without its offer nothing is written");
    row_with(&seat, &["point=spend.look1", "REFUSED no=A6", "false=[offer]"]);
    row_with(&seat, &["WHY37 END", "outcome=refused no=A6 at=spend.look1"]);
    assert!(!held_back(&seat, "WHY37 END"));
    write_out(&["WHY37 PLANTED P3 seen".to_string()]);
}

#[test]
fn why37_planted_p4_a_clean_pass() {
    if skipped("why37_planted_p4_a_clean_pass", "WHY37_PLANTED") {
        return;
    }
    let (seat, _) = spend_seat();
    quiet(&seat.target, STILL).expect("a quiet seat");
    let written = fix1_writer_commit(&seat);
    let all = rows(&seat);
    let mut from = 0;
    for point in [
        "point=writer.look", "point=writer.armed", "point=claim.state", "point=prepare.permit", "point=spend.look1", "point=store.folder",
        "point=store.temp", "point=store.write", "point=store.rename", "point=store.open", "point=store.sync",
        "point=spend.stored", "point=spend.look2", "point=prepare.spend", "point=prepare.axes", "point=prepare.receiver",
        "point=prepare.output", "point=enter.deadline", "point=enter.permit", "point=native", "outcome=written",
    ] {
        let next = all[from..].iter().position(|r| r.contains(point));
        from += next.unwrap_or_else(|| panic!("{point} is missing after line {from}:\n{}", all.join("\n")));
    }
    assert!(written, "a quiet seat gets its clear");
    assert!(all.iter().all(|r| !r.contains("REFUSED")), "a clean pass names a refusal:\n{}", all.join("\n"));
    assert!(!held_back(&seat, "WHY37 END"));
    write_out(&["WHY37 PLANTED P4 seen".to_string()]);
}

#[test]
fn why37_planted_p5_a_panic_keeps_the_lines() {
    if skipped("why37_planted_p5_a_panic_keeps_the_lines", "WHY37_PLANTED") {
        return;
    }
    let (seat, _) = spend_seat();
    let before = rows(&seat).iter().filter(|r| r.starts_with("WHY37 END")).count();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = arm(&seat);
        assert!(held_back(&seat, "point=writer.armed"), "lines are held back while the attempt is open");
        panic!("planted: the test stops between arming and the end");
    }));
    assert!(caught.is_err());
    let ends = rows(&seat).iter().filter(|r| r.starts_with("WHY37 END")).count();
    assert_eq!(ends, before + 1, "the attempt has its end line");
    assert!(!held_back(&seat, "point=writer.armed") && !held_back(&seat, "WHY37 END"), "a panic loses no line");
    write_out(&["WHY37 PLANTED P5 seen".to_string()]);
}

/// Kind B with all its times: the steps of the red test, ten times, each on a seat of its own.
#[test]
fn why37_kind_b_ten_kills() {
    if skipped("why37_kind_b_ten_kills", "WHY37_KILLS") {
        return;
    }
    // Planted: the watch must be seen to work on a process that lives while it is asked and is ended 200 ms later.
    {
        let s = Seat::new("worker");
        let executor = s.daemon.surfaces.lock().unwrap().values().find(|x| x.pid == s.executor).unwrap().clone();
        let l = look(s.executor);
        assert!(l.alive, "the planted process lives when it is asked: {}", l.text);
        let living = until_ended(&l, s.executor, Duration::from_millis(100));
        assert!(living.starts_with("no=B2 "), "a living process counts as living: {living}");
        let ender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let mut child = executor.child.lock().unwrap();
            (child.kill().is_ok(), child.wait().is_ok())
        });
        let ended = until_ended(&l, s.executor, WATCH);
        close(&l);
        let done = ender.join().unwrap();
        write_out(&[format!("WHY37 KILL PLANTED {} living=[{living}] ended=[{ended}] kill,wait={done:?}", l.text)]);
        assert!(ended.starts_with("no=B1 "), "the end was not seen: {ended}");
    }
    for round in 1..=10 {
        let s = Seat::new("worker");
        let executor = s.daemon.surfaces.lock().unwrap().values().find(|x| x.pid == s.executor).unwrap().clone();
        let t0 = Instant::now();
        let text = {
            let mut child = executor.child.lock().unwrap();
            let same = child.process_id() == Some(s.executor);
            let kill = child.kill().map_err(|e| e.raw_os_error());
            let killed = ms(t0);
            let wait = child.wait().map(|x| x.exit_code()).map_err(|e| e.raw_os_error());
            format!("same_pid={same} kill={kill:?} kill_ms={killed:.3} wait={wait:?} wait_ms={:.3}", ms(t0))
        };
        // One look with the calls of pid_alive, and the watch goes on with ITS handle: a change right after it is seen.
        let l = look(s.executor);
        let asked = ms(t0);
        let after = if l.alive { until_ended(&l, s.executor, WATCH) } else { "no=- ended_when_asked".to_string() };
        close(&l);
        write_out(&[format!("WHY37 KILL round={round} {text} asked_ms={asked:.3} pid_alive={} {} {after}", l.alive, l.text)]);
    }
}

/// The counter-trial: by turns "as the tests do it" and "quiet first". WHY37_SEATS = how many seats in all.
#[test]
fn why37_counter_trial() {
    if skipped("why37_counter_trial", "WHY37_SEATS") {
        return;
    }
    let seats: usize = std::env::var("WHY37_SEATS").unwrap().parse().expect("a number of seats");
    let mut count: HashMap<(&str, String), usize> = HashMap::new();
    let silent = Cell::new(0);
    let quiet_armed = Cell::new(0);
    for i in 0..seats {
        let way = if i % 2 == 0 { "as_the_tests_do_it" } else { "quiet_first" };
        let (seat, _) = spend_seat();
        let waited = if i % 2 == 0 { Some(0.0) } else { quiet(&seat.target, STILL) };
        let mut why = String::new();
        let result = match waited {
            None => "never_quiet".to_string(),
            Some(_) => {
                quiet_armed.set(quiet_armed.get() + i % 2);
                let written = fix1_writer_commit(&seat);
                let ends: Vec<String> = rows(&seat).into_iter().filter(|r| r.starts_with("WHY37 END")).collect();
                if ends.len() != 1 {
                    silent.set(silent.get() + 1);
                }
                // The END line holds the first refusal, with the output (or the caller) that closed the permit and its ms.
                let end = ends.first().and_then(|r| r.split_once(" outcome="));
                why = end.map(|(_, x)| format!(" end=[{x}]")).filter(|_| !written).unwrap_or_default();
                let no = ends.first().and_then(|r| r.split(" no=").nth(1)).and_then(|r| r.split(' ').next()).unwrap_or("-").to_string();
                if written { "written".to_string() } else { format!("refused:{no}") }
            }
        };
        write_out(&[format!("WHY37 TRIAL seat={} way={way} waited_ms={waited:?} result={result}{why}", i + 1)]);
        *count.entry((way, result)).or_default() += 1;
    }
    let mut lines: Vec<String> = count.iter().map(|((way, r), n)| format!("WHY37 TRIAL SUM way={way} result={r} seats={n}")).collect();
    lines.sort();
    lines.push(format!("WHY37 TRIAL SUM all_seats={seats} quiet_first_armed={} without_one_end_line={}", quiet_armed.get(), silent.get()));
    write_out(&lines);
    assert_eq!(silent.get(), 0, "an attempt without its end line is no result");
}
