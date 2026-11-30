//! S1-QUIET (owner rule ① "wake less, report less"; RULING-S1-QUIET-01): a machine line for a head or CEO seat (role
//! `master`) that needs no ruling goes to the lane's seat-line ledger instead of waking the seat.
//!
//! - ONE table, keyed by the SENDER - never by the text label (any seat can type "[heartbeat] ..."). A sender passes its key in
//!   code (daemon senders) or with `cys send --class <key>` (pack senders).
//! - Fail toward delivery: no key, an unknown key, a corrupt table row, or an unwritable ledger -> the line is DELIVERED as
//!   today, never lost and never silent. Seat-written lines carry no key, so they are never routed.
//! - Outcome rows stay up: a sender reports its own outcome (`rc`, `missing`), never parsed from the text; a row may go to the
//!   ledger only while that outcome is clean, and an outcome the sender did not report counts as not clean.
//! - Measurement and records are unchanged: the ledger keeps every line that was not delivered; `cys lines` reads it on demand.

use std::path::Path;

/// The lane's ledger of the lines that were not delivered (one JSON object per line), in the daemon's state dir.
pub const LEDGER_FILE: &str = "seat-lines.jsonl";

/// One row of the class table - data, not prose. `route` grammar (parsed by [`parse_route`]):
/// `ledger` | `own` | `up <WHY>` | `ledger; up <WHY> if <COND>[ or <COND>]`, COND = `rc!=0` | `missing>0`.
#[derive(Debug, Clone, Copy)]
pub struct ClassRow {
    pub key: &'static str,
    pub sender: &'static str,
    pub route: &'static str,
}

/// The class table (RULING-S1-QUIET-01; rows from the phase-1 measure, NOTE-S1-QUIET-P1.md 3.1). Every always-up row names
/// what it protects: the owner's (1) four escalations, an approval (owner order 2026-11-19), or a stop F1b..F4.
pub const CLASS_TABLE: &[ClassRow] = &[
    ClassRow { key: "schedule.phoenix-snapshot-6h", sender: "daemon scheduler: built-in job phoenix-snapshot-6h", route: "ledger; up F3 if missing>0 or rc!=0" },
    ClassRow { key: "schedule.phoenix-drill-weekly", sender: "daemon scheduler: built-in job phoenix-drill-weekly", route: "ledger; up F3 if rc!=0" },
    ClassRow { key: "schedule.learn-ttl-audit", sender: "daemon scheduler: built-in job learn-ttl-audit", route: "ledger; up Ruling if rc!=0" },
    ClassRow { key: "supervisor.no-spawn", sender: "daemon boot supervisor: a declared team did not start (rc 0 = why=expired only)", route: "ledger; up Ruling if rc!=0" },
    ClassRow { key: "alert.context-threshold", sender: "daemon alert route: the CSO's own context threshold (the CSO cannot clear itself - master clears it)", route: "up F2" },
    ClassRow { key: "alert.exhaustion-guard", sender: "account exhaustion guard: an unsustainable-burn alarm (quota toward a fleet stop)", route: "up FleetStop" },
    // ★REFL F3: `own` - the head / CEO seat that ordered the job waits for this ONE line before it touches the target
    //   (MASTER_DIRECTIVE / CEO_TEMPLATE); quieting a clean one left the seat waiting and the target idle.
    ClassRow { key: "cycle.result", sender: "cycle jobs: cys cycle-agent --detach result", route: "own" },
    ClassRow { key: "queue.expired", sender: "daemon queue: an item expired undelivered (revive / drop is a ruling)", route: "up Ruling" },
    ClassRow { key: "queue.block", sender: "head-queue-guard / queue.starved / input_pending at a master", route: "up F1b" },
    ClassRow { key: "seat.dead", sender: "surface.exited / a dead or blank seat", route: "up F4" },
    ClassRow { key: "fleet.stop", sender: "quota 100% on a master's account / kill-switch pause", route: "up FleetStop" },
    ClassRow { key: "guard.disk", sender: "disk guard", route: "ledger; up FleetStop if rc!=0" },
    ClassRow { key: "approval", sender: "feed approval relay / approval scanners", route: "up Approval" },
    ClassRow { key: "cso.status", sender: "CSO seat: status, relaunch, watchdog and load reports", route: "ledger" },
    ClassRow { key: "job.audit", sender: "scheduled audit jobs (intake / owner-order audits)", route: "ledger; up Ruling if rc!=0" },
    ClassRow { key: "own.procedure", sender: "the seat's own cycle / restore procedure", route: "own" },
    ClassRow { key: "own.wakeup", sender: "the seat's own scheduled wakeup", route: "own" },
];

/// What an always-up line protects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// An approval the CEO answers (owner order 2026-11-19).
    Approval,
    /// Owner (1): a fleet stop (quota 100% on a master's account, disk hard floor, kill-switch pause).
    FleetStop,
    /// The sender's own outcome asks for a ruling (an audit or check that failed).
    Ruling,
    /// Stop F1b: a queue block at a master.
    F1b,
    /// Stop F2: a cycle that did not clear.
    F2,
    /// Stop F3: a periodic heal / snapshot wipe-out.
    F3,
    /// Stop F4: a dead pane.
    F4,
}

/// The route of one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Needs no ruling: to the ledger, not delivered.
    Ledger,
    /// Always delivered: needs a ruling or is a stop.
    Up(Why),
    /// The seat's own procedure or wakeup: delivered by design (not an alert).
    Own,
    /// Not routed (no key, unknown key, corrupt row, not a head/CEO seat): delivered as today. The reason is kept.
    Unrouted(String),
}

impl Route {
    /// True when the line is delivered to the seat.
    pub fn delivers(&self) -> bool {
        !matches!(self, Route::Ledger)
    }
}

/// The outcome a sender reports with its line (its own numbers - never parsed from the text).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub rc: Option<i64>,
    pub missing: Option<u64>,
}

/// A parsed route spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spec {
    Ledger,
    Own,
    Up(Why),
    /// Ledger while every condition is false; up with `Why` when any is true or cannot be told.
    LedgerUnless(Why, Vec<Cond>),
}

/// A condition on the sender's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cond {
    RcNonZero,
    MissingPositive,
}

/// Parses a route spec (the table's `route` column). Anything else is an error = a corrupt row.
pub fn parse_route(spec: &str) -> Result<Spec, String> {
    fn why(w: &str) -> Result<Why, String> {
        match w.trim() {
            "Approval" => Ok(Why::Approval),
            "FleetStop" => Ok(Why::FleetStop),
            "Ruling" => Ok(Why::Ruling),
            "F1b" => Ok(Why::F1b),
            "F2" => Ok(Why::F2),
            "F3" => Ok(Why::F3),
            "F4" => Ok(Why::F4),
            other => Err(format!("unknown reason {other:?}")),
        }
    }
    let s = spec.trim();
    if s == "ledger" {
        return Ok(Spec::Ledger);
    }
    if s == "own" {
        return Ok(Spec::Own);
    }
    if let Some(rest) = s.strip_prefix("ledger; up ") {
        let (w, conds) = rest.split_once(" if ").ok_or_else(|| format!("{s:?}: 'ledger; up <WHY>' needs ' if <COND>'"))?;
        let mut cs = Vec::new();
        for c in conds.split(" or ") {
            cs.push(match c.trim() {
                "rc!=0" => Cond::RcNonZero,
                "missing>0" => Cond::MissingPositive,
                other => return Err(format!("unknown condition {other:?}")),
            });
        }
        return Ok(Spec::LedgerUnless(why(w)?, cs));
    }
    if let Some(w) = s.strip_prefix("up ") {
        return Ok(Spec::Up(why(w)?));
    }
    Err(format!("unknown route {s:?}"))
}

/// The route of a line for a seat of `role`, sent with `key` and `outcome` (the built-in table).
pub fn route(role: &str, key: Option<&str>, outcome: &Outcome) -> Route {
    route_in(CLASS_TABLE, role, key, outcome)
}

/// [`route`] over a given table (tests use a corrupt one).
pub fn route_in(table: &[ClassRow], role: &str, key: Option<&str>, outcome: &Outcome) -> Route {
    if role != "master" {
        return Route::Unrouted(format!("role {role:?} is not a head / CEO seat"));
    }
    let Some(key) = key.filter(|k| !k.is_empty()) else {
        return Route::Unrouted("no sender key (a seat-written line is never routed)".into());
    };
    let rows: Vec<&ClassRow> = table.iter().filter(|r| r.key == key).collect();
    let row = match rows.as_slice() {
        [] => return Route::Unrouted(format!("unknown sender key {key:?}")),
        [r] => *r,
        _ => return Route::Unrouted(format!("sender key {key:?} appears {} times in the table", rows.len())),
    };
    match parse_route(row.route) {
        Err(e) => Route::Unrouted(format!("corrupt table row {key:?}: {e}")),
        Ok(Spec::Ledger) => Route::Ledger,
        Ok(Spec::Own) => Route::Own,
        Ok(Spec::Up(w)) => Route::Up(w),
        Ok(Spec::LedgerUnless(w, conds)) => {
            // An outcome the sender did not report counts as not clean (up).
            let hit = conds.iter().any(|c| match c {
                Cond::RcNonZero => outcome.rc.is_none_or(|rc| rc != 0),
                Cond::MissingPositive => outcome.missing.is_none_or(|m| m > 0),
            });
            if hit {
                Route::Up(w)
            } else {
                Route::Ledger
            }
        }
    }
}

/// One ledger line.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LedgerRec {
    pub ts: f64,
    pub key: String,
    pub sender: String,
    pub seat: String,
    pub digest: String,
    pub bytes: usize,
    pub text: String,
}

/// What happened to one line.
#[derive(Debug, Clone, PartialEq)]
pub enum Routed {
    /// Written to the ledger, not delivered.
    Ledgered,
    /// Deliver it (the route, and the ledger error when a ledger-bound line could not be written).
    Deliver(Route, Option<String>),
}

/// Routes one line for a seat: a ledger-bound line is appended to `<state_dir>/seat-lines.jsonl` and NOT delivered; every other
/// line - and a ledger-bound line the ledger cannot take - is delivered.
#[allow(clippy::too_many_arguments)]
pub fn ledger_or_deliver(
    state_dir: &Path,
    role: &str,
    key: Option<&str>,
    outcome: &Outcome,
    text: &str,
    seat: &str,
    now: f64,
) -> Routed {
    let r = route(role, key, outcome);
    if r != Route::Ledger {
        return Routed::Deliver(r, None);
    }
    let key = key.unwrap_or_default();
    let sender = CLASS_TABLE.iter().find(|row| row.key == key).map(|row| row.sender).unwrap_or_default();
    let rec = LedgerRec {
        ts: now,
        key: key.to_string(),
        sender: sender.to_string(),
        seat: seat.to_string(),
        digest: {
            use sha2::{Digest, Sha256};
            format!("{:x}", Sha256::digest(text.as_bytes()))
        },
        bytes: text.len(),
        text: text.to_string(),
    };
    match append(state_dir, &rec) {
        Ok(()) => Routed::Ledgered,
        Err(e) => Routed::Deliver(Route::Ledger, Some(format!("{}: {e}", state_dir.join(LEDGER_FILE).display()))),
    }
}

/// Appends one ledger line: one write to an O_APPEND regular file with one name (lines of concurrent writers do not interleave);
/// a link, a hard link, a folder or a FIFO in its place is an error (the caller then delivers the line).
fn append(state_dir: &Path, rec: &LedgerRec) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    // one append at a time in this process: the last-byte check below and the write must not interleave with another append
    static APPEND_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = APPEND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut line = serde_json::to_string(rec).map_err(std::io::Error::other)?;
    line.push('\n');
    let mut f = open_ledger(&state_dir.join(LEDGER_FILE), true)?;
    let m = f.metadata()?;
    // ★FIX 1 Q3 (codex r1 M2): a torn last row (a record cut before its newline) would swallow this record into one unparsable
    //   line; start on a fresh line instead - the torn bytes stay, as their own row, which `read` reports.
    if m.len() > 0 {
        f.seek(SeekFrom::End(-1))?;
        let mut last = [0u8; 1];
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            line.insert(0, '\n');
        }
    }
    f.write_all(line.as_bytes())
}

/// ★FIX 1 Q4 (codex r1 M3, gemini r1 m1): the ledger is opened ONE way for writing and for reading - no link followed (Unix
/// O_NOFOLLOW; Windows FILE_FLAG_OPEN_REPARSE_POINT and the reparse attribute refused), never waiting on a FIFO (O_NONBLOCK),
/// and the OPENED handle must be a regular file. Anything else is an error: a writer then delivers the line, a reader reports it.
fn open_ledger(path: &Path, write: bool) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    if write {
        opts.create(true).append(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts.open(path)?;
    let m = f.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other("the seat-line ledger is a reparse point (a link) - not used"));
        }
    }
    if !m.is_file() {
        return Err(std::io::Error::other("the seat-line ledger is not a regular file - not used"));
    }
    // ★FIX 1 Q5 (codex r1 M4): one name only - a hard link would write (and read) another file under the ledger's name. The count
    //   is the OPENED handle's fact; on Windows a failed query also refuses.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err(std::io::Error::other(format!("the seat-line ledger has {} names (a hard link) - not used", m.nlink())));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) } == 0 {
            return Err(std::io::Error::other(format!(
                "the seat-line ledger's link count cannot be read ({}) - not used",
                std::io::Error::last_os_error()
            )));
        }
        if info.nNumberOfLinks != 1 {
            return Err(std::io::Error::other(format!("the seat-line ledger has {} names (a hard link) - not used", info.nNumberOfLinks)));
        }
    }
    Ok(f)
}

/// The reader reads at most the newest `READ_CAP` bytes of the ledger (the cut is reported in [`ReadOut::cut_bytes`]).
pub const READ_CAP: u64 = 16 << 20;
/// A ledger read that has not finished by then is an error (a reader never hangs).
const READ_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// A filter for [`read`].
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub key: Option<String>,
    pub since: Option<f64>,
}

/// What [`read`] found: the matching lines (oldest first), the line numbers of rows that do not parse (a torn or corrupt row is
/// REPORTED, never dropped as if there were nothing - FIX 1 Q3), and how many leading bytes were not read (the byte cap).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadOut {
    pub rows: Vec<LedgerRec>,
    pub torn: Vec<usize>,
    pub cut_bytes: u64,
}

/// The ledger's lines matching `filter`, oldest first (no ledger = none).
pub fn read(state_dir: &Path, filter: &Filter) -> std::io::Result<ReadOut> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = match open_ledger(&state_dir.join(LEDGER_FILE), false) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ReadOut::default()),
        Err(e) => return Err(e),
    };
    let cut = f.metadata()?.len().saturating_sub(READ_CAP);
    if cut > 0 {
        f.seek(SeekFrom::Start(cut))?;
    }
    let started = std::time::Instant::now();
    let (mut buf, mut chunk) = (Vec::new(), vec![0u8; 64 * 1024]);
    while (buf.len() as u64) < READ_CAP {
        if started.elapsed() > READ_DEADLINE {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the seat-line ledger read passed its deadline"));
        }
        let n = f.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let t = String::from_utf8_lossy(&buf);
    let mut out = ReadOut { cut_bytes: cut, ..Default::default() };
    // after a cut the first line is the tail of a row that starts in the unread part - not a row of its own
    for (i, l) in t.lines().enumerate().skip(usize::from(cut > 0)) {
        if l.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<LedgerRec>(l) {
            Ok(r) => {
                if filter.key.as_deref().is_none_or(|k| r.key == k) && filter.since.is_none_or(|s| r.ts >= s) {
                    out.rows.push(r);
                }
            }
            // ★FIX 1 Q3: a row that does not parse (torn / corrupt) is reported by its line number, never dropped silently
            Err(_) => out.torn.push(i + 1),
        }
    }
    Ok(out)
}

/// The CEO's daily one-screen from the decision ledger (markdown rows `| A<n> | YYYY-MM-DD HH:MM | text | ... |`): the rows of
/// `date`, one line each (`A<n> HH:MM text`, text cut at 150 chars), at most `max` lines, and the day's total.
pub fn decisions_day(md: &str, date: &str, max: usize) -> (Vec<String>, usize) {
    let (mut out, mut total) = (Vec::new(), 0usize);
    for line in md.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 5 {
            continue;
        }
        let (id, when, text) = (cells[1], cells[2], cells[3]);
        if !(id.len() > 1 && id.starts_with('A') && id[1..].chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        let Some((day, hm)) = when.split_once(' ') else { continue };
        if day != date {
            continue;
        }
        total += 1;
        if out.len() < max {
            let cut = if text.chars().count() > 150 {
                format!("{} [...]", text.chars().take(150).collect::<String>())
            } else {
                text.to_string()
            };
            out.push(format!("{id} {hm} {cut}"));
        }
    }
    (out, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLAY: &str = include_str!("seat_lines_replay_72h.tsv");

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cys-seatlines-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn class(r: &Route) -> &'static str {
        match r {
            Route::Ledger => "ledger",
            Route::Up(_) => "up",
            Route::Own => "own",
            Route::Unrouted(_) => "deliver",
        }
    }

    /// BAR 1, FIX 1 Q2 (gemini r1 M2): the expectation is the INDEPENDENT oracle - a labeller that saw only the owner / head rule
    /// text and the raw lines, never a class, a verdict or this classifier (round/_evidence/S1-QUIET/oracle/oracle-labels.tsv
    /// sha16 619df32639baf4b9). A line the oracle calls up / own / seat (`deliver`) must be DELIVERED - 0 false quiet; a line it
    /// calls ledger must be ledgered; `ledger:ruling` = a head ruling outranks the oracle (the seat-605 cell why=expired,
    /// RULING-S1-QUIET-01 bar 1). Sender columns the old fixture misdescribed are corrected and listed (q2-sender-corrections.tsv).
    #[test]
    fn bar1_the_72h_replay_routes_every_line_as_measured() {
        let mut got = std::collections::BTreeMap::<(String, &'static str), usize>::new();
        let (mut rows, mut false_quiet, mut not_ledgered, mut ruled, mut owned) = (0, Vec::new(), Vec::new(), 0, 0);
        for line in REPLAY.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let c: Vec<&str> = line.split('\t').collect();
            assert_eq!(c.len(), 5, "fixture row: {line:?}");
            let (seat, key, expect) = (c[0], c[1], c[4]);
            let outcome = Outcome { rc: c[2].parse().ok(), missing: c[3].parse().ok() };
            let r = route("master", if key.is_empty() { None } else { Some(key) }, &outcome);
            rows += 1;
            *got.entry((seat.to_string(), if r.delivers() { "delivered" } else { "ledger" })).or_default() += 1;
            match expect {
                "ledger" | "ledger:ruling" => {
                    ruled += usize::from(expect == "ledger:ruling");
                    if r != Route::Ledger {
                        not_ledgered.push(format!("row {rows} {seat} {key} {outcome:?} -> {} ({r:?})", class(&r)));
                    }
                }
                // ★REFL F3 (head ruling 2026-11-30): the oracle called a clean cycle result routine; the ordering seat's rules make
                //   it wait for that line, so the ruling outranks the oracle: the seat's own procedure, delivered.
                "own:ruling" => {
                    owned += 1;
                    assert_eq!((key, &r), ("cycle.result", &Route::Own), "row {rows} {seat}");
                }
                "up" | "own" | "deliver" => {
                    if !r.delivers() {
                        false_quiet.push(format!("row {rows} {seat} {key} {outcome:?} -> ledger, oracle {expect}"));
                    }
                }
                other => panic!("row {rows}: unknown expect {other:?}"),
            }
        }
        assert_eq!(rows, 202, "fixture rows");
        assert!(false_quiet.is_empty(), "{} lines the oracle needs delivered were quieted: {false_quiet:?}", false_quiet.len());
        assert!(not_ledgered.is_empty(), "{} routine lines were not ledgered: {not_ledgered:?}", not_ledgered.len());
        assert_eq!(ruled, 1, "the one head-ruled cell");
        assert_eq!(owned, 15, "REFL F3: the clean cycle results of the replay");
        let g = |s: &str, c: &'static str| got.get(&(s.to_string(), c)).copied().unwrap_or(0);
        assert_eq!((g("head", "ledger"), g("head", "delivered")), (9, 53), "head: 8 oracle-ledger + 1 ruled cell (14 cycle results own)");
        assert_eq!((g("CEO153", "ledger"), g("CEO153", "delivered")), (16, 124), "CEO (1 cycle result own)");
    }

    /// BAR 1 - the two cells of seat 605 go to the ledger; a phoenix run with missing > 0 (or a failed run, or no count
    /// reported) stays up as F3.
    #[test]
    fn bar1_the_two_cells_ledger_and_phoenix_missing_stays_up() {
        let clean = Outcome { rc: Some(0), missing: Some(0) };
        assert_eq!(route("master", Some("schedule.phoenix-snapshot-6h"), &clean), Route::Ledger);
        assert_eq!(route("master", Some("supervisor.no-spawn"), &Outcome { rc: Some(0), missing: None }), Route::Ledger, "why=expired (the sender's rc 0)");
        assert_eq!(route("master", Some("supervisor.no-spawn"), &Outcome { rc: Some(1), missing: None }), Route::Up(Why::Ruling), "any other why");
        assert_eq!(route("master", Some("supervisor.no-spawn"), &Outcome::default()), Route::Up(Why::Ruling), "no outcome");
        for o in [Outcome { rc: Some(0), missing: Some(3) }, Outcome { rc: Some(1), missing: Some(0) }, Outcome { rc: Some(0), missing: None }] {
            assert_eq!(route("master", Some("schedule.phoenix-snapshot-6h"), &o), Route::Up(Why::F3), "{o:?}");
        }
        // ★REFL F3: a cycle result is the ordering seat's own procedure - delivered whatever the rc.
        for rc in [Some(0), Some(2), None] {
            assert_eq!(route("master", Some("cycle.result"), &Outcome { rc, missing: None }), Route::Own, "rc {rc:?}");
        }
    }

    /// BAR 2 - fail toward delivery: no key, an unknown key, a corrupt row, a duplicated key -> delivered.
    #[test]
    fn bar2_unknown_or_corrupt_keys_are_delivered() {
        let o = Outcome::default();
        assert!(route("master", None, &o).delivers(), "no key = a seat-written line: never routed");
        assert!(route("master", Some("no.such.sender"), &o).delivers(), "unknown key");
        let corrupt = [ClassRow { key: "x", sender: "s", route: "ledgr" }];
        assert!(route_in(&corrupt, "master", Some("x"), &o).delivers(), "corrupt row");
        let dup = [ClassRow { key: "y", sender: "a", route: "ledger" }, ClassRow { key: "y", sender: "b", route: "ledger" }];
        assert!(route_in(&dup, "master", Some("y"), &o).delivers(), "a duplicated key is ambiguous");
        let good = [ClassRow { key: "z", sender: "s", route: "ledger" }];
        assert_eq!(route_in(&good, "master", Some("z"), &o), Route::Ledger, "control: a good row routes");
    }

    /// BAR 2 - an unwritable ledger: the line is delivered and the error is kept.
    #[test]
    fn bar2_an_unwritable_ledger_delivers_the_line() {
        let d = tmp("unwritable");
        std::fs::create_dir(d.join(LEDGER_FILE)).unwrap(); // the ledger path is a folder
        let r = ledger_or_deliver(&d, "master", Some("cso.status"), &Outcome::default(), "[CSO] status", "605", 1.0);
        match r {
            Routed::Deliver(Route::Ledger, Some(_)) => {}
            other => panic!("want Deliver(Ledger, Some(error)), got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Seats other than head / CEO are not routed (phase 2 changes only role `master`).
    /// S1-QUIET FIX 1 Q1 (gemini r1 M1(a), codex r1 C1): the CSO's OWN context threshold goes to master because "the CSO cannot
    /// clear itself - master clears it" (alert_route.rs route_cso_self_threshold, B-439); quieting it is F2. Always Up.
    #[test]
    fn fix1_the_csos_own_context_threshold_is_up() {
        assert_eq!(route("master", Some("alert.context-threshold"), &Outcome::default()), Route::Up(Why::F2));
        assert_eq!(route("master", Some("alert.context-threshold"), &Outcome { rc: Some(0), missing: Some(0) }), Route::Up(Why::F2));
    }

    /// FIX 1 Q3 (codex r1 M2, saved case ledger/torn: the last row cut mid-record, no newline): the next record must start on its
    /// own line and stay readable; the torn row is reported by `read` and its bytes are kept.
    #[test]
    fn fix1_q3_a_torn_last_row_never_hides_the_next_record() {
        let d = tmp("fix1-torn");
        std::fs::write(d.join(LEDGER_FILE), r#"{"ts":12,"key":"unfinished"#).unwrap();
        assert_eq!(ledger_or_deliver(&d, "master", Some("cso.status"), &Outcome::default(), "quiet status", "605", 20.0), Routed::Ledgered);
        let out = read(&d, &Filter::default()).unwrap();
        assert_eq!(out.rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), vec!["quiet status"], "codex M2: the record after a torn row vanished");
        assert_eq!(out.torn, vec![1], "the torn row is reported, not dropped");
        let raw = std::fs::read_to_string(d.join(LEDGER_FILE)).unwrap();
        assert!(raw.starts_with(r#"{"ts":12,"key":"unfinished"#), "the torn bytes are kept: {raw:?}");
    }

    /// FIX 1 Q4 (codex r1 M3, gemini r1 m1(1)): the reader opens like the writer - a FIFO in the ledger's place is refused AT ONCE
    /// (the old reader blocked forever) and a symlink to another lane's ledger is refused (it was followed and its rows returned).
    #[cfg(unix)]
    #[test]
    fn fix1_q4_the_reader_refuses_a_fifo_and_a_link() {
        use std::os::unix::ffi::OsStrExt;
        let d = tmp("fix1-read-fifo");
        let c = std::ffi::CString::new(d.join(LEDGER_FILE).as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0, "premise: a FIFO at the ledger path");
        let (tx, rx) = std::sync::mpsc::channel();
        let dd = d.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(&dd, &Filter::default()).map(|o| o.rows.len()));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(10)); // wallclock: guard - a hang guard only; the old reader never returns
        assert!(matches!(got, Ok(Err(_))), "codex M3: a FIFO ledger must be refused at once, got {got:?}");
        let other = tmp("fix1-read-other-lane");
        assert_eq!(ledger_or_deliver(&other, "master", Some("cso.status"), &Outcome::default(), "OTHER-LANE", "1", 1.0), Routed::Ledgered);
        let d2 = tmp("fix1-read-link");
        std::os::unix::fs::symlink(other.join(LEDGER_FILE), d2.join(LEDGER_FILE)).unwrap();
        let r = read(&d2, &Filter::default());
        assert!(r.is_err(), "codex M3: the reader followed a link to another lane's ledger: {r:?}");
    }

    /// FIX 1 Q5 (codex r1 M4, saved case ledger/hardlink): a ledger that is a second name of another file is refused - the line is
    /// DELIVERED and the other file is unchanged (it gained the private status before); the reader refuses it too.
    #[cfg(unix)]
    #[test]
    fn fix1_q5_the_writer_refuses_a_hard_linked_ledger() {
        let d = tmp("fix1-hardlink");
        let outside = d.join("outside.txt");
        std::fs::write(&outside, "outside bytes\n").unwrap();
        std::fs::hard_link(&outside, d.join(LEDGER_FILE)).unwrap();
        let r = ledger_or_deliver(&d, "master", Some("cso.status"), &Outcome::default(), "private status", "605", 1.0);
        assert!(matches!(r, Routed::Deliver(Route::Ledger, Some(_))), "codex M4: a hard-linked ledger must deliver the line, got {r:?}");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside bytes\n", "the other name's file is unchanged");
        assert!(read(&d, &Filter::default()).is_err(), "the reader refuses it too");
    }

    /// FIX 1 (head ruling 2026-11-25 on the report's question): the 37 CSO lines the independent oracle calls Up (a failed cycle,
    /// a queue block, a refusal by the CSO gate, a correction, a question - oracle/q2-sender-corrections.tsv "key cso.status ->
    /// (none)") are never cso.status: the shipped CSO directive says so in the head's words, and in the replay each is sent as
    /// its own line (no class) and is DELIVERED. The table cannot read a CSO line; this cell tests the directive + the fixture.
    #[test]
    fn fix1_the_37_cso_lines_that_need_a_ruling_are_never_cso_status() {
        const ROWS: [usize; 37] = [20, 24, 30, 36, 45, 58, 71, 72, 77, 78, 90, 94, 95, 102, 115, 119, 120, 121, 124, 126, 130, 131, 133, 134, 135, 136, 138, 139, 140, 141, 144, 148, 149, 176, 177, 178, 180];
        const SENTENCE: &str = "A refused, blocked or failed result, a correction of an earlier line, and a question are never cso.status - send them as their own Up line.";
        assert!(include_str!("../cysjavis-pack/directives/CSO_DIRECTIVE.md").contains(SENTENCE), "the shipped CSO directive lacks the head's sentence");
        let data: Vec<&str> = REPLAY.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).collect();
        for n in ROWS {
            let c: Vec<&str> = data[n - 1].split('\t').collect();
            assert_eq!((c[0] == "head" || c[0] == "CEO153", c[1], c[4]), (true, "", "up"), "row {n}: {:?}", data[n - 1]);
            let r = route("master", None, &Outcome { rc: c[2].parse().ok(), missing: c[3].parse().ok() });
            assert!(r.delivers(), "row {n} must reach the seat: {r:?}");
        }
    }

    #[test]
    fn only_a_master_seat_is_routed() {
        assert!(route("worker", Some("cso.status"), &Outcome::default()).delivers());
        assert!(route("cso", Some("cso.status"), &Outcome::default()).delivers());
        assert_eq!(route("master", Some("cso.status"), &Outcome::default()), Route::Ledger);
    }

    /// Every row of the built-in table parses and every key is unique.
    #[test]
    fn the_table_rows_all_parse_and_keys_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for r in CLASS_TABLE {
            assert!(parse_route(r.route).is_ok(), "{}: {:?}", r.key, parse_route(r.route));
            assert!(seen.insert(r.key), "duplicate key {}", r.key);
            assert!(!r.sender.is_empty());
        }
    }

    /// BAR 4 (and BAR 3's lib part) - a ledger-bound line is written, not delivered, and `read` shows it by key and since;
    /// a burst of 200 ledger-bound lines is all in the ledger.
    #[test]
    fn bar4_ledger_lines_are_read_back_by_key_and_since() {
        let d = tmp("roundtrip");
        let o = Outcome::default();
        assert_eq!(ledger_or_deliver(&d, "master", Some("cso.status"), &o, "[CSO] load fine", "605", 10.0), Routed::Ledgered);
        let expired = Outcome { rc: Some(0), missing: None }; // the no-spawn sender's outcome for why=expired (FIX 1 Q1)
        assert_eq!(ledger_or_deliver(&d, "master", Some("supervisor.no-spawn"), &expired, "[cys-supervisor] expired", "605", 20.0), Routed::Ledgered);
        let all = read(&d, &Filter::default()).unwrap().rows;
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].text, "[CSO] load fine");
        let by_key = read(&d, &Filter { key: Some("supervisor.no-spawn".into()), since: None }).unwrap().rows;
        assert_eq!(by_key.len(), 1);
        assert_eq!(read(&d, &Filter { key: None, since: Some(15.0) }).unwrap().rows.len(), 1);
        for i in 0..200 {
            assert_eq!(ledger_or_deliver(&d, "master", Some("cso.status"), &o, &format!("burst {i}"), "605", 30.0 + i as f64), Routed::Ledgered);
        }
        assert_eq!(read(&d, &Filter::default()).unwrap().rows.len(), 202);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// BAR 4 - the CEO's daily one-screen from the decision ledger: that day's rows only, one line each, cut, counted.
    #[test]
    fn bar4_the_decision_ledger_day_is_one_screen() {
        let long = "y".repeat(400);
        let md = format!(
            "| A1 | 2026-11-22 23:55 | before the day | (ledger only) |\n| A2 | 2026-11-23 00:10 | first of the day | (ledger only) |\n\
             | A3 | 2026-11-23 09:00 | {long} | x |\nnot a row\n| A4 | 2026-11-24 00:01 | next day | x |\n"
        );
        let (lines, total) = decisions_day(&md, "2026-11-23", 40);
        assert_eq!(total, 2);
        assert_eq!(lines[0], "A2 00:10 first of the day");
        assert!(lines[1].starts_with("A3 09:00 yyy") && lines[1].ends_with(" [...]") && lines[1].chars().count() <= 8 + 1 + 150 + 6);
        let (one, total1) = decisions_day(&md, "2026-11-23", 1);
        assert_eq!((one.len(), total1), (1, 2), "at most max lines; the total still counts the day");
    }
}
