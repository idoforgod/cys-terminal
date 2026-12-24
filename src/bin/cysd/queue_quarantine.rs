//! Versioned, locally readable custody record for an uncertain queue restore.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) const SCHEMA: &str = "cys.queue-quarantine-intent.v1";
pub(crate) const INTENT_FILE: &str = "intent.json";
pub(crate) const ALERT_ATTRIBUTION_FILE: &str = "alert-attribution.json";
pub(crate) const ALERT_GENERATION_FIELD: &str = "queue_quarantine_generation";
pub(crate) const MEMBERS: [&str; 3] = [
    "queue-state.json",
    "queue-expired.json",
    "queue-write-holds.json",
];
const DIGEST_UNAVAILABLE: &str = "digest unavailable";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RootIdentity {
    pub(crate) canonical_path: PathBuf,
    pub(crate) device: u64,
    pub(crate) inode: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileIdentity {
    pub(crate) device: u64,
    pub(crate) inode: u64,
    pub(crate) size: u64,
    pub(crate) mtime_seconds: i64,
    pub(crate) mtime_nanos: u32,
    pub(crate) ctime_seconds: i64,
    pub(crate) ctime_nanos: u32,
}

impl FileIdentity {
    pub(crate) fn same_contents_identity(&self, other: &Self) -> bool {
        self.device == other.device
            && self.inode == other.inode
            && self.size == other.size
            && self.mtime_seconds == other.mtime_seconds
            && self.mtime_nanos == other.mtime_nanos
    }

    fn valid_on(&self, root: &RootIdentity) -> bool {
        self.device == root.device
            && self.inode != 0
            && self.mtime_nanos < 1_000_000_000
            && self.ctime_nanos < 1_000_000_000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Observation {
    Absent,
    Present,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    pub(crate) name: String,
    pub(crate) observed: Observation,
    pub(crate) identity: Option<FileIdentity>,
    pub(crate) sha256: Option<String>,
}

impl Member {
    fn valid(&self, name: &str, root: &RootIdentity) -> bool {
        if self.name != name {
            return false;
        }
        match (&self.observed, &self.identity, self.sha256.as_deref()) {
            (Observation::Absent, None, None) => true,
            (Observation::Present, Some(identity), Some(digest)) => {
                identity.valid_on(root) && (hex(digest, 64) || digest == DIGEST_UNAVAILABLE)
            }
            // The name exists, but no reliable identity can be recovered. A
            // record can explain this standing obstacle without authorizing a move.
            (Observation::Present, None, Some(DIGEST_UNAVAILABLE)) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UnknownCount {
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum Count {
    Known(u64),
    Unknown(UnknownCount),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counts {
    pub(crate) active: Count,
    pub(crate) expired: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Intent,
    Partial,
    Incomplete,
    Complete,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Notice {
    pub(crate) id: String,
    pub(crate) revision: u64,
    pub(crate) acknowledged_revision: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AlertAttribution {
    pub(crate) path: String,
    pub(crate) sha256: String,
}

const ALERT_ATTRIBUTION_SCHEMA: &str = "cys.queue-quarantine-alert-attribution.v1";

#[derive(Default, Serialize)]
struct AlertTally {
    records: u64,
    observations: u64,
}

impl AlertTally {
    fn add(&mut self, row: &Value) -> Option<()> {
        row.get("name")?.as_str().filter(|name| !name.is_empty())?;
        let count = row.get("count")?.as_u64()?;
        self.observations = self.observations.checked_add(count)?;
        self.records += 1;
        Some(())
    }
}

#[derive(Default, Serialize)]
struct AlertDispositions {
    linked_durable: AlertTally,
    linked_non_durable: AlertTally,
    pre_marker: AlertTally,
    folded: AlertTally,
    unclassified_sources: Option<u64>,
}

impl AlertDispositions {
    fn from_archive(bytes: &[u8]) -> Self {
        let mut dispositions = Self::default();
        let Ok(document) = serde_json::from_slice::<Value>(bytes) else {
            return dispositions;
        };
        let (Some(pending), Some(folded)) = (
            document["pending"].as_array(),
            document["folded"].as_array(),
        ) else {
            return dispositions;
        };
        if document["schema"].as_str() != Some(ALERT_ATTRIBUTION_SCHEMA) {
            return dispositions;
        }

        let mut unclassified = 0;
        for source in pending {
            let classified = source["content"]["utf8"]
                .as_str()
                .and_then(|raw| dispositions.classify_pending(raw));
            unclassified += u64::from(classified != Some(true));
        }
        let mut seen = std::collections::HashSet::new();
        for source in folded {
            let Some(raw) = source["content"]["utf8"].as_str() else {
                unclassified += 1;
                continue;
            };
            let mut complete = true;
            for line in raw.lines().map(str::trim).filter(|line| !line.is_empty()) {
                if seen.contains(line) {
                    continue;
                }
                let classified = serde_json::from_str::<Value>(line)
                    .ok()
                    .and_then(|row| dispositions.folded.add(&row));
                if classified.is_some() {
                    seen.insert(line);
                } else {
                    complete = false;
                }
            }
            unclassified += u64::from(!complete);
        }
        dispositions.unclassified_sources = Some(unclassified);
        dispositions
    }

    fn classify_pending(&mut self, raw: &str) -> Option<bool> {
        let document: Value = serde_json::from_str(raw).ok()?;
        if document["v"].as_u64()? > crate::alert_route::PENDING_SCHEMA {
            return None;
        }
        let Some(rows) = document.get("pending") else {
            return Some(true);
        };
        let mut complete = true;
        for row in rows.as_array()? {
            // A recorded link classifies the archived alert, regardless of
            // whether an incomplete WAL can establish the queue outcome.
            let tally = match (row.get("admitted_as"), row.get("admit_durable")) {
                (Some(Value::String(id)), durability) if !id.trim().is_empty() => {
                    match durability {
                        Some(Value::Bool(true)) => Some(&mut self.linked_durable),
                        Some(Value::Bool(false)) | None => Some(&mut self.linked_non_durable),
                        _ => None,
                    }
                }
                (None | Some(Value::Null), None | Some(Value::Bool(false))) => {
                    Some(&mut self.pre_marker)
                }
                _ => None,
            };
            complete &= tally.and_then(|tally| tally.add(row)).is_some();
        }
        Some(complete)
    }

    fn append_to(&self, line: &mut String) {
        use std::fmt::Write as _;
        for (label, tally) in [
            ("Recorded durable links", &self.linked_durable),
            ("Recorded non-durable links", &self.linked_non_durable),
            ("Pre-marker alerts", &self.pre_marker),
            ("Folded alerts", &self.folded),
        ] {
            if tally.records > 0 {
                let _ = write!(
                    line,
                    " {label} held: {} record(s), {} observation(s).",
                    tally.records, tally.observations
                );
            }
        }
        match self.unclassified_sources {
            Some(0) => {}
            Some(count) => {
                let _ = write!(line, " Alert counts are incomplete: {count} archived source(s) could not be fully classified.");
            }
            None => line.push_str(
                " Alert counts are incomplete: archived sources could not be enumerated.",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cause {
    ImmutableFlag,
    DeleteDenyingHandle,
    Unknown,
    NoOsResult,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fault {
    pub(crate) file: String,
    pub(crate) error: String,
    pub(crate) cause: Cause,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.file, self.error)
    }
}

impl std::error::Error for Fault {}

impl Fault {
    pub(crate) fn clearing_action(&self) -> &'static str {
        match self.cause {
            Cause::ImmutableFlag => "Clear the uchg or schg flag that prevents changes to this file.",
            Cause::DeleteDenyingHandle => "Close the application or process holding the file open.",
            Cause::Unknown => "Cause unknown. No clearing action verified.",
            Cause::NoOsResult => "No OS result before the response deadline.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CustodyWitness {
    pub(crate) generation: String,
    pub(crate) boot_incarnation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intent {
    pub(crate) schema: String,
    pub(crate) quarantine_id: String,
    pub(crate) boot_generation: String,
    pub(crate) root: RootIdentity,
    pub(crate) reason: String,
    pub(crate) members: [Member; 3],
    pub(crate) counts: Counts,
    pub(crate) state: State,
    pub(crate) notice: Notice,
    pub(crate) alert_attribution: AlertAttribution,
    pub(crate) fault: Option<Fault>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) custody_witness: Option<CustodyWitness>,
}

fn hex(value: &str, digits: usize) -> bool {
    value.len() == digits
        && value
            .bytes()
            .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
}

impl Intent {
    pub(crate) fn decode(bytes: &[u8]) -> io::Result<Self> {
        let parsed: Self = serde_json::from_slice(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if !parsed.valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid queue quarantine intent",
            ));
        }
        Ok(parsed)
    }

    fn valid(&self) -> bool {
        self.schema == SCHEMA
            && hex(&self.quarantine_id, 32)
            && hex(&self.boot_generation, 32)
            // Accept the literal rooted Unix spelling on either platform.
            // The startup path must still bind it to a local canonical root.
            && (self.root.canonical_path.is_absolute()
                || self.root.canonical_path.to_str().is_some_and(|path| path.starts_with('/')))
            && self.root.inode != 0
            && !self.reason.trim().is_empty()
            && self
                .members
                .iter()
                .zip(MEMBERS)
                .all(|(member, name)| member.valid(name, &self.root))
            && self.notice.id == format!("queue-quarantine:{}", self.quarantine_id)
            && self.notice.revision > 0
            && self
                .notice
                .acknowledged_revision
                .is_none_or(|ack| ack > 0 && ack <= self.notice.revision)
            && self.alert_attribution.path == ALERT_ATTRIBUTION_FILE
            && hex(&self.alert_attribution.sha256, 64)
            && self
                .fault
                .as_ref()
                .is_none_or(|fault| !fault.error.trim().is_empty())
            && self.custody_witness.as_ref().is_none_or(|witness| {
                self.state == State::Complete
                    && witness.generation == self.boot_generation
                    && hex(&witness.boot_incarnation, 32)
            })
            && self.completion_facts_valid()
    }

    pub(crate) fn acknowledge_revision(&mut self, id: &str, revision: u64) -> io::Result<bool> {
        if self.notice.id != id {
            return Err(invalid("queue quarantine notice ID differs"));
        }
        if self.notice.revision != revision {
            return Err(invalid(format!(
                "queue quarantine notice revision {revision} is stale; current revision is {}",
                self.notice.revision
            )));
        }
        if self.notice.acknowledged_revision == Some(revision) {
            return Ok(false);
        }
        self.notice.acknowledged_revision = Some(revision);
        Ok(true)
    }

    pub(crate) fn status(&self, folder: &Path, admission: Admission) -> Option<Value> {
        if admission != Admission::TimedOut
            && self.notice.acknowledged_revision == Some(self.notice.revision)
        {
            return None;
        }
        let how = "Read the archived queue JSON for recoverable messages. Quarantined messages are not sent automatically.";
        let state = match self.state {
            State::Intent => "intent",
            State::Partial => "partial",
            State::Incomplete => "incomplete",
            State::Complete => "complete",
        };
        let fault = self.fault.as_ref();
        let line = if admission == Admission::TimedOut {
            Admission::TimedOut.refusal().unwrap().to_owned()
        } else if let Some(fault) = fault {
            format!(
                "Queue quarantine {state}: {} ({}) {}",
                fault.file,
                fault.error,
                fault.clearing_action()
            )
        } else {
            format!(
                "Queue quarantine {} is {state}. {} Originals: {}. {how}",
                self.notice.id,
                self.reason,
                folder.display()
            )
        };
        Some(json!({
            "id": self.notice.id,
            "revision": self.notice.revision,
            "state": if admission == Admission::TimedOut { "undetermined" } else { state },
            "counts": self.counts,
            "reason": self.reason,
            "folder": folder,
            "how_to_read": how,
            "file": fault.map(|fault| fault.file.as_str()),
            "error": fault.map(|fault| fault.error.as_str()),
            "clearing_action": fault.map(Fault::clearing_action),
            "line": line
        }))
    }

    fn completion_facts_valid(&self) -> bool {
        if self.state != State::Complete {
            return true;
        }
        self.fault.is_none()
            && self
                .members
                .iter()
                .all(|member| member.observed == Observation::Absent || member.identity.is_some())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Witness {
    pub(crate) identity: FileIdentity,
    pub(crate) sha256: Option<String>,
}

impl Witness {
    fn matches(&self, member: &Member) -> bool {
        member
            .identity
            .as_ref()
            .is_some_and(|identity| identity.same_contents_identity(&self.identity))
            && match member.sha256.as_deref() {
                Some(DIGEST_UNAVAILABLE) => true,
                Some(digest) => self.sha256.as_deref() == Some(digest),
                None => false,
            }
    }
}

/// The custody worker is the single owner of these operations. Tests provide
/// the same interface in-process. There is no CLI or IPC injection surface.
pub(crate) trait CustodyFs {
    // Stage bytes and sync the temporary file without publishing a name.
    // Multi-call implementations check the same budget between operations.
    fn stage_intent(&self, archive: &Path, intent: &Intent, budget: &Budget<'_>) -> io::Result<()>;
    // One native replace operation publishes the staged intent.
    fn publish_intent(&self, archive: &Path) -> io::Result<()>;
    fn root_identity(&self, root: &Path, budget: &Budget<'_>) -> io::Result<RootIdentity>;
    fn read_document(&self, path: &Path, budget: &Budget<'_>) -> io::Result<Vec<u8>>;
    fn observe(&self, path: &Path, budget: &Budget<'_>) -> io::Result<Option<Witness>>;
    fn rename_no_replace(&self, source: &Path, destination: &Path) -> io::Result<()>;
    fn rename_cause(&self, _source: &Path, _error: &io::Error, _budget: &Budget<'_>) -> Cause {
        Cause::Unknown
    }
    fn sync_directory(&self, path: &Path, budget: &Budget<'_>) -> io::Result<()>;
}

pub(crate) struct Budget<'a> {
    deadline: Instant,
    now: &'a dyn Fn() -> Instant,
}

impl Budget<'_> {
    pub(crate) fn call<T>(&self, operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        self.check()?;
        let result = operation();
        self.check()?;
        result
    }

    fn check(&self) -> io::Result<()> {
        if (self.now)() >= self.deadline {
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "filesystem operation did not return before deadline",
            ))
        } else {
            Ok(())
        }
    }
}

/// The in-memory gate belongs to one boot. A late durable write cannot
/// change the timed-out boot into Ready. A new boot must prove custody again.
pub(crate) struct BootAttempt {
    deadline: Instant,
    admission: AtomicU8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Admission {
    Working,
    Ready,
    Refused,
    TimedOut,
}

impl Admission {
    pub(crate) fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::Working => Some("Queue quarantine in progress. Nothing was queued."),
            Self::Refused => Some("Queue quarantine incomplete. Nothing was queued."),
            Self::TimedOut => Some(
                "Queue quarantine timed out. Outcome undetermined, restart re-checks. Nothing was queued.",
            ),
        }
    }
}

impl BootAttempt {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            deadline: now + Duration::from_secs(30),
            admission: AtomicU8::new(Admission::Working as u8),
        }
    }

    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }

    pub(crate) fn admission(&self, now: Instant) -> Admission {
        if now >= self.deadline {
            self.finish(Admission::TimedOut);
        }
        match self.admission.load(Ordering::Acquire) {
            n if n == Admission::Working as u8 => Admission::Working,
            n if n == Admission::Ready as u8 => Admission::Ready,
            n if n == Admission::TimedOut as u8 => Admission::TimedOut,
            _ => Admission::Refused,
        }
    }

    pub(crate) fn record_result(&self, verified: bool, now: Instant) {
        self.finish(if now >= self.deadline {
            Admission::TimedOut
        } else if verified {
            Admission::Ready
        } else {
            Admission::Refused
        });
    }

    fn finish(&self, outcome: Admission) {
        let _ = self.admission.compare_exchange(
            Admission::Working as u8,
            outcome as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

pub(crate) fn prepare_intent(
    fs: &impl CustodyFs,
    intent: &Intent,
    archive: &Path,
    deadline: Instant,
    now: impl Fn() -> Instant,
) -> io::Result<()> {
    if !intent.valid() || intent.state != State::Intent {
        return Err(invalid("invalid initial queue quarantine intent"));
    }
    let budget = Budget {
        deadline,
        now: &now,
    };
    store_intent(fs, intent, archive, &budget)?;
    budget.call(|| fs.sync_directory(&intent.root.canonical_path, &budget))
}

fn store_intent(
    fs: &impl CustodyFs,
    intent: &Intent,
    archive: &Path,
    budget: &Budget<'_>,
) -> io::Result<()> {
    budget.call(|| fs.stage_intent(archive, intent, budget))?;
    budget.call(|| fs.publish_intent(archive))?;
    budget.call(|| fs.sync_directory(archive, budget))
}

#[derive(Debug)]
pub(crate) struct VerifiedMembers<'a> {
    intent: &'a Intent,
    archive: &'a Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CustodyLocation {
    Unverified,
    Absent,
    Original,
    ArchiveVisible,
    Archived,
}

type CustodyLocations = [CustodyLocation; MEMBERS.len()];

#[cfg(test)]
pub(crate) fn recover_members<'a>(
    fs: &impl CustodyFs,
    intent: &'a Intent,
    archive: &'a Path,
    deadline: Instant,
    now: impl Fn() -> Instant,
) -> io::Result<VerifiedMembers<'a>> {
    recover_members_reporting(fs, intent, archive, deadline, now, |_, _, _| Ok(()))
}

/// Recover the original cohort in file order. Both directory witnesses
/// are required again when the original is already at its archive name.
fn recover_members_reporting<'a>(
    fs: &impl CustodyFs,
    intent: &'a Intent,
    archive: &'a Path,
    deadline: Instant,
    now: impl Fn() -> Instant,
    mut report: impl FnMut(usize, CustodyLocation, &Budget<'_>) -> io::Result<()>,
) -> io::Result<VerifiedMembers<'a>> {
    if !intent.valid() || intent.state == State::Complete {
        return Err(invalid("queue quarantine cannot resume this intent"));
    }
    let budget = Budget {
        deadline,
        now: &now,
    };
    let root = &intent.root.canonical_path;
    for (index, member) in intent.members.iter().enumerate() {
        let source = root.join(&member.name);
        let destination = archive.join(&member.name);
        let live = budget
            .call(|| fs.observe(&source, &budget))
            .map_err(|error| member_error(member, error))?;
        let held = budget
            .call(|| fs.observe(&destination, &budget))
            .map_err(|error| member_error(member, error))?;
        match (member.observed, live, held) {
            (Observation::Absent, None, None) => continue,
            (Observation::Present, Some(witness), None) if witness.matches(member) => {
                rename_member(fs, &source, &destination, member, &budget)?;
            }
            (Observation::Present, None, Some(witness)) if witness.matches(member) => {}
            _ => {
                return Err(member_error(
                    member,
                    invalid("could not verify source and archive custody"),
                ))
            }
        }
        report(index, CustodyLocation::ArchiveVisible, &budget)?;
        budget
            .call(|| fs.sync_directory(root, &budget))
            .map_err(|error| member_error(member, error))?;
        budget
            .call(|| fs.sync_directory(archive, &budget))
            .map_err(|error| member_error(member, error))?;
        verify_archived_member(fs, member, &source, &destination, &budget)?;
        report(index, CustodyLocation::Archived, &budget)?;
    }
    Ok(VerifiedMembers { intent, archive })
}

fn member_error(member: &Member, error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::TimedOut {
        return error;
    }
    io::Error::new(
        error.kind(),
        Fault {
            file: member.name.clone(),
            error: error.to_string(),
            cause: Cause::Unknown,
        },
    )
}

fn rename_member(
    fs: &impl CustodyFs,
    source: &Path,
    destination: &Path,
    member: &Member,
    budget: &Budget<'_>,
) -> io::Result<()> {
    let mut retries = [Duration::from_secs(1), Duration::from_secs(4)].into_iter();
    loop {
        let error = match budget.call(|| fs.rename_no_replace(source, destination)) {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        budget.check()?;
        let cause = fs.rename_cause(source, &error, budget);
        budget.check()?;
        let transient = matches!(
            error.kind(),
            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
        ) || cause == Cause::DeleteDenyingHandle;
        match transient.then(|| retries.next()).flatten() {
            Some(delay) if delay < budget.deadline.saturating_duration_since((budget.now)()) => {
                std::thread::sleep(delay);
                let original = fs.observe(source, budget)?;
                let archived = fs.observe(destination, budget)?;
                match (original, archived) {
                    (None, Some(witness)) if witness.matches(member) => return Ok(()),
                    (Some(witness), None) if witness.matches(member) => {}
                    _ => {
                        return Err(invalid(format!(
                            "queue quarantine original changed before retry: {}",
                            member.name
                        )))
                    }
                }
            }
            _ => {
                return Err(io::Error::new(
                    error.kind(),
                    Fault {
                        file: member.name.clone(),
                        error: error.to_string(),
                        cause,
                    },
                ));
            }
        }
    }
}

fn verify_archived_member(
    fs: &impl CustodyFs,
    member: &Member,
    source: &Path,
    destination: &Path,
    budget: &Budget<'_>,
) -> io::Result<()> {
    let live = budget
        .call(|| fs.observe(source, budget))
        .map_err(|error| member_error(member, error))?;
    let archive = budget
        .call(|| fs.observe(destination, budget))
        .map_err(|error| member_error(member, error))?;
    let exact = match (member.observed, live, archive) {
        (Observation::Absent, None, None) => true,
        (Observation::Present, None, Some(witness)) => witness.matches(member),
        _ => false,
    };
    if !exact {
        return Err(member_error(
            member,
            invalid("could not revalidate custody"),
        ));
    }
    Ok(())
}

pub(crate) fn publish_complete(
    fs: &impl CustodyFs,
    proof: VerifiedMembers<'_>,
    deadline: Instant,
    now: impl Fn() -> Instant,
) -> io::Result<Intent> {
    let budget = Budget {
        deadline,
        now: &now,
    };
    let mut complete = proof.intent.clone();
    complete.state = State::Complete;
    complete.fault = None;
    complete.notice.revision = complete
        .notice
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid("queue quarantine notice revision exhausted"))?;
    store_intent(fs, &complete, proof.archive, &budget)?;
    Ok(complete)
}

struct ReobservedCustody {
    intent: Intent,
    restore: LegacyRestore,
    empty_files: Vec<String>,
    attribution: Vec<u8>,
}

const EMPTY_CUSTODY_NOTE: &str =
    "An empty queue file appeared after the quarantine; it held no work.";

fn reobserve_custody(
    fs: &impl CustodyFs,
    root: &RootIdentity,
    archive: &Path,
    budget: &Budget<'_>,
) -> io::Result<ReobservedCustody> {
    if budget.call(|| fs.root_identity(&root.canonical_path, budget))? != *root {
        return Err(invalid("queue quarantine root identity changed"));
    }
    let path = archive.join(INTENT_FILE);
    let bytes = budget.call(|| fs.read_document(&path, budget))?;
    let digest = Sha256::digest(&bytes);
    let intent = Intent::decode(&bytes)?;
    if intent.root != *root || intent.state != State::Complete {
        return Err(invalid(
            "queue quarantine does not attest completed custody",
        ));
    }
    let attribution_path = archive.join(ALERT_ATTRIBUTION_FILE);
    let attribution = budget.call(|| fs.read_document(&attribution_path, budget))?;
    if format!("{:x}", Sha256::digest(&attribution)) != intent.alert_attribution.sha256 {
        return Err(invalid("queue quarantine alert attribution changed"));
    }

    let mut empty_files = Vec::new();
    let mut live = Vec::new();
    for member in &intent.members {
        let archived = budget
            .call(|| fs.observe(&archive.join(&member.name), budget))
            .map_err(|error| member_error(member, error))?;
        let matches = match (member.observed, archived) {
            (Observation::Absent, None) => true,
            (Observation::Present, Some(witness)) => witness.matches(member),
            _ => false,
        };
        if !matches {
            return Err(member_error(
                member,
                invalid("could not revalidate archived custody"),
            ));
        }
        let source = root.canonical_path.join(&member.name);
        let observed = budget
            .call(|| fs.observe(&source, budget))
            .map_err(|error| member_error(member, error))?;
        let bytes = if let Some(observed) = observed {
            let bytes = budget
                .call(|| fs.read_document(&source, budget))
                .map_err(|error| member_error(member, error))?;
            if observed.sha256.as_deref() != Some(&format!("{:x}", Sha256::digest(&bytes))) {
                return Err(member_error(
                    member,
                    invalid("queue file changed during re-observation"),
                ));
            }
            if intent.custody_witness.is_none() {
                if bytes != b"[]" {
                    return Err(member_error(
                        member,
                        invalid("original name reappeared before custody was witnessed"),
                    ));
                }
                empty_files.push(member.name.clone());
            }
            bytes
        } else {
            b"[]".to_vec()
        };
        live.push(bytes);
    }
    let restore = decode_witnessed_restore(&intent, live)?;
    budget.call(|| fs.sync_directory(&root.canonical_path, budget))?;
    budget.call(|| fs.sync_directory(archive, budget))?;
    let checked = budget.call(|| fs.read_document(&path, budget))?;
    if Sha256::digest(checked) != digest
        || budget.call(|| fs.root_identity(&root.canonical_path, budget))? != *root
    {
        return Err(invalid(
            "queue quarantine record changed during startup re-check",
        ));
    }
    Ok(ReobservedCustody {
        intent,
        restore,
        empty_files,
        attribution,
    })
}

fn decode_witnessed_restore(intent: &Intent, live: Vec<Vec<u8>>) -> io::Result<LegacyRestore> {
    let belongs = |id: &str| generation_contains(&intent.boot_generation, id);
    let wal = |index: usize| {
        let member = &intent.members[index];
        let decoded = (|| {
            let bytes = &live[index];
            let text = std::str::from_utf8(bytes).map_err(invalid)?;
            // Validate every row before the ordinary decoder deduplicates it.
            let rows: Vec<Value> = serde_json::from_str(text)?;
            if rows.is_empty() && bytes != b"[]" {
                return Err(invalid("queue WAL does not use the exact empty form"));
            }
            if !rows
                .iter()
                .all(|row| row.get("id").and_then(Value::as_str).is_some_and(belongs))
            {
                return Err(invalid(
                    "queue WAL has an ID outside the reserved generation",
                ));
            }
            Ok(crate::state::decode_queue_wal(text, &member.name))
        })();
        decoded.map_err(|error| member_error(member, error))
    };
    let active = wal(0)?;
    let expired = wal(1)?;
    let holds = (|| {
        let bytes = &live[2];
        let rows: Vec<crate::state::PersistedWriteHold> = serde_json::from_slice(bytes)?;
        if rows.is_empty() && bytes != b"[]" {
            return Err(invalid("queue holds do not use the exact empty form"));
        }
        if !rows
            .iter()
            .all(|row| !row.entry_ids.is_empty() && row.entry_ids.iter().all(|id| belongs(id)))
        {
            return Err(invalid(
                "queue holds have an ID outside the reserved generation",
            ));
        }
        crate::state::decode_write_holds(bytes.as_slice())
    })()
    .map_err(|error| member_error(&intent.members[2], error))?;
    Ok(LegacyRestore {
        active,
        expired,
        holds,
    })
}

fn generation_contains(generation: &str, id: &str) -> bool {
    id.strip_prefix("qQ")
        .and_then(|rest| rest.split_once('.'))
        .is_some_and(|(prefix, serial)| {
            prefix == generation
                && !serial.is_empty()
                && serial
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        })
}

fn witness_custody(
    fs: &impl CustodyFs,
    root: &RootIdentity,
    archive: &Path,
    boot_incarnation: &str,
    budget: &Budget<'_>,
) -> io::Result<Intent> {
    let ReobservedCustody {
        mut intent,
        empty_files,
        ..
    } = reobserve_custody(fs, root, archive, budget)?;
    if intent.custody_witness.is_none() {
        if !empty_files.is_empty() {
            intent.reason.push_str(&format!(
                " {EMPTY_CUSTODY_NOTE} ({})",
                empty_files.join(", ")
            ));
            intent.notice.revision = intent
                .notice
                .revision
                .checked_add(1)
                .ok_or_else(|| invalid("queue quarantine notice revision exhausted"))?;
        }
        intent.custody_witness = Some(CustodyWitness {
            generation: intent.boot_generation.clone(),
            boot_incarnation: boot_incarnation.to_owned(),
        });
        // Stage and sync first. The atomic replace is the one publication call
        // that may land late; the spent budget forbids the next directory sync.
        store_intent(fs, &intent, archive, budget)?;
        // A lock-less writer may have passed its intent check before custody.
        // Verify what it left before this worker permits the first live write.
        let current = reobserve_custody(fs, root, archive, budget)?;
        if current.intent != intent {
            return Err(invalid("queue quarantine witness changed before admission"));
        }
    }
    Ok(intent)
}

/// Complete one verified startup attempt. Ready is an in-memory decision
/// after the worker has returned, and belongs only to this boot's gate.
pub(crate) fn finish_startup_custody(
    fs: &impl CustodyFs,
    attempt: &BootAttempt,
    root: &RootIdentity,
    intent: &Intent,
    archive: &Path,
    now: impl Fn() -> Instant,
) -> io::Result<Intent> {
    if attempt.admission(now()) != Admission::Working {
        return Err(invalid("queue quarantine startup attempt is closed"));
    }
    let result = carry_out_custody(
        fs,
        root,
        intent,
        archive,
        "33333333333333333333333333333333",
        attempt.deadline(),
        &now,
        None,
    );
    attempt.record_result(result.is_ok(), now());
    match (attempt.admission(now()), result) {
        (Admission::TimedOut, _) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            Admission::TimedOut.refusal().unwrap(),
        )),
        (_, result) => result,
    }
}

fn carry_out_custody(
    fs: &impl CustodyFs,
    root: &RootIdentity,
    intent: &Intent,
    archive: &Path,
    boot_incarnation: &str,
    deadline: Instant,
    now: impl Fn() -> Instant,
    runtime: Option<&Runtime>,
) -> io::Result<Intent> {
    if intent.root != *root {
        return Err(invalid("queue quarantine is bound to another state root"));
    }
    if intent.state != State::Complete {
        let budget = Budget {
            deadline,
            now: &now,
        };
        if let Some(runtime) = runtime {
            runtime.reobserve_partial(fs, intent, &budget)?;
        }
        let proof = recover_members_reporting(
            fs,
            intent,
            archive,
            deadline,
            &now,
            |index, location, budget| {
                if let Some(runtime) = runtime {
                    runtime.record_location(fs, index, location, budget)?;
                }
                Ok(())
            },
        )?;
        if let Some(runtime) = runtime {
            let latest = runtime
                .notice
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .intent
                .clone();
            publish_complete(
                fs,
                VerifiedMembers {
                    intent: &latest,
                    archive: proof.archive,
                },
                deadline,
                &now,
            )?;
        } else {
            publish_complete(fs, proof, deadline, &now)?;
        }
    }
    witness_custody(
        fs,
        root,
        archive,
        boot_incarnation,
        &Budget {
            deadline,
            now: &now,
        },
    )
}

pub(crate) struct LegacyRestore {
    pub(crate) active: crate::state::QueueWalRead,
    pub(crate) expired: crate::state::QueueWalRead,
    pub(crate) holds: std::collections::HashMap<String, crate::state::PersistedWriteHold>,
}

struct CapturedQueue {
    restore: LegacyRestore,
    members: [Member; 3],
    fault: Option<Fault>,
}

fn capture_queue(
    fs: &native::NativeFs,
    root: &Path,
    budget: &Budget<'_>,
) -> io::Result<CapturedQueue> {
    let mut fault = None;
    let capture = |name: &str| {
        let path = root.join(name);
        let mut member = Member {
            name: name.to_owned(),
            observed: Observation::Absent,
            identity: None,
            sha256: None,
        };
        let bytes = match fs.capture_queue_file(&path, budget) {
            Ok(None) => Ok(None),
            Ok(Some((witness, content))) => {
                member.observed = Observation::Present;
                member.identity = Some(witness.identity);
                member.sha256 = Some(witness.sha256.unwrap_or_else(|| DIGEST_UNAVAILABLE.into()));
                content.map(Some)
            }
            Err(error) if error.kind() == io::ErrorKind::TimedOut => return Err(error),
            Err(error) => {
                // An uncertain name is recorded for diagnosis. It never
                // authorizes moving a source with unknown identity.
                member.observed = Observation::Present;
                member.sha256 = Some(DIGEST_UNAVAILABLE.into());
                Err(error)
            }
        };
        Ok((member, bytes))
    };
    let mut record_fault = |file: String, error: String| {
        if fault.is_none() {
            fault = Some(Fault {
                file,
                error,
                cause: Cause::Unknown,
            });
        }
    };
    let (active_member, active_raw) = capture(MEMBERS[0])?;
    let (expired_member, expired_raw) = capture(MEMBERS[1])?;
    let (holds_member, holds_raw) = capture(MEMBERS[2])?;

    let mut wal = |member: &Member, raw: io::Result<Option<Vec<u8>>>| {
        let read = raw.and_then(|bytes| {
            let Some(bytes) = bytes else {
                return Ok(crate::state::QueueWalRead::default());
            };
            let source = std::str::from_utf8(&bytes).map_err(invalid)?;
            let decoded = crate::state::decode_queue_wal(source, &member.name);
            if decoded.incomplete {
                Err(invalid("queue WAL has invalid or unidentifiable rows"))
            } else {
                Ok(decoded)
            }
        });
        match read {
            Ok(decoded) => decoded,
            Err(error) => {
                record_fault(member.name.clone(), error.to_string());
                crate::state::QueueWalRead {
                    incomplete: true,
                    ..Default::default()
                }
            }
        }
    };
    let active = wal(&active_member, active_raw);
    let expired = wal(&expired_member, expired_raw);
    let holds = match holds_raw.and_then(|raw| {
        raw.as_deref()
            .map(crate::state::decode_write_holds)
            .transpose()
    }) {
        Ok(holds) => holds.unwrap_or_default(),
        Err(error) => {
            record_fault(holds_member.name.clone(), error.to_string());
            Default::default()
        }
    };
    Ok(CapturedQueue {
        restore: LegacyRestore {
            active,
            expired,
            holds,
        },
        members: [active_member, expired_member, holds_member],
        fault,
    })
}

fn capture_alert_attribution(
    fs: &native::NativeFs,
    root: &Path,
    budget: &Budget<'_>,
) -> io::Result<Vec<u8>> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    let capture = |name: &str| -> io::Result<Option<Value>> {
        match fs.capture_queue_file(&root.join(name), budget) {
            Ok(None) => Ok(None),
            Ok(Some((witness, Ok(bytes)))) => {
                let content = match std::str::from_utf8(&bytes) {
                    Ok(text) => json!({ "utf8": text }),
                    Err(_) => json!({ "base64": STANDARD.encode(bytes) }),
                };
                Ok(Some(
                    json!({"source": name, "sha256": witness.sha256, "content": content}),
                ))
            }
            // Recorded without its content, it counts as unclassified. It does not keep a damaged queue from its quarantine.
            Ok(Some((_, Err(error)))) | Err(error) => match error.kind() {
                io::ErrorKind::TimedOut => Err(error),
                _ => Ok(Some(json!({"source": name, "unreadable": error.to_string()}))),
            },
        }
    };
    let pending = capture(crate::alert_route::PENDING_FILE)?
        .into_iter()
        .collect::<Vec<_>>();
    let mut folded = Vec::new();
    for name in [
        crate::alert_route::FOLDED_FILE.to_owned(),
        format!("{}.1", crate::alert_route::FOLDED_FILE),
    ] {
        if let Some(document) = capture(&name)? {
            folded.push(document);
        }
    }
    let mut bytes = serde_json::to_vec(&json!({
        "schema": ALERT_ATTRIBUTION_SCHEMA,
        "pending": pending,
        "folded": folded,
    }))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn create_intent(
    fs: &native::NativeFs,
    root: RootIdentity,
    captured: CapturedQueue,
    attempt: &BootAttempt,
) -> io::Result<(PathBuf, Intent)> {
    let clock = Instant::now;
    let budget = Budget {
        deadline: attempt.deadline(),
        now: &clock,
    };
    let fault = captured
        .fault
        .as_ref()
        .ok_or_else(|| invalid("queue quarantine requires a custody fault"))?;
    let quarantine_id = native::new_quarantine_id(&budget)?;
    let boot_generation = native::new_quarantine_id(&budget)?;
    let archive = root.canonical_path.join(format!(
        "{ARCHIVE_PREFIX}{}-{quarantine_id}",
        crate::state::now_epoch() as u64
    ));
    let attribution = capture_alert_attribution(fs, &root.canonical_path, &budget)?;
    let count = |wal: &crate::state::QueueWalRead| {
        if wal.incomplete {
            Count::Unknown(UnknownCount::Unknown)
        } else {
            Count::Known(wal.rows.len() as u64)
        }
    };
    let intent = Intent {
        schema: SCHEMA.to_owned(),
        notice: Notice {
            id: format!("queue-quarantine:{quarantine_id}"),
            revision: 1,
            acknowledged_revision: None,
        },
        quarantine_id,
        boot_generation,
        root,
        reason: format!("{}: {}", fault.file, fault.error),
        members: captured.members,
        counts: Counts {
            active: count(&captured.restore.active),
            expired: count(&captured.restore.expired),
        },
        state: State::Intent,
        alert_attribution: AlertAttribution {
            path: ALERT_ATTRIBUTION_FILE.to_owned(),
            sha256: format!("{:x}", Sha256::digest(&attribution)),
        },
        fault: None,
        custody_witness: None,
    };
    native::create_archive(&archive, &budget)?;
    native::write_new_document(&archive.join(ALERT_ATTRIBUTION_FILE), &attribution, &budget)?;
    prepare_intent(fs, &intent, &archive, attempt.deadline(), clock)?;
    Ok((archive, intent))
}

pub(crate) const ARCHIVE_PREFIX: &str = "queue-quarantine-";

pub(crate) enum Startup {
    Ordinary(LegacyRestore),
    VerifiedHistory {
        runtime: Arc<Runtime>,
        restore: LegacyRestore,
    },
    Quarantined {
        runtime: Arc<Runtime>,
        worker: std::thread::JoinHandle<()>,
    },
}

fn read_intents(
    fs: &native::NativeFs,
    root: &Path,
    budget: &Budget<'_>,
) -> io::Result<Vec<(PathBuf, Intent)>> {
    let mut intents = Vec::new();
    let mut entries = budget.call(|| std::fs::read_dir(root))?;
    while let Some(entry) = budget.call(|| entries.next().transpose())? {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(ARCHIVE_PREFIX)
        {
            continue;
        }
        let folder = entry.path();
        if !budget.call(|| entry.file_type())?.is_dir() {
            return Err(invalid(format!(
                "queue quarantine archive is not a directory: {}",
                folder.display()
            )));
        }
        let document = fs
            .read_document(&folder.join(INTENT_FILE), budget)
            .map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", folder.display()))
            })?;
        intents.push((folder, Intent::decode(&document)?));
    }
    Ok(intents)
}

fn verified_history(
    fs: &native::NativeFs,
    root: &Path,
    archive: &Path,
    attempt: BootAttempt,
) -> io::Result<Startup> {
    let clock = Instant::now;
    let budget = Budget {
        deadline: attempt.deadline(),
        now: &clock,
    };
    let root = native::root_identity(root, &budget)?;
    let ReobservedCustody {
        intent,
        restore,
        attribution,
        ..
    } = reobserve_custody(fs, &root, archive, &budget)?;
    if intent.custody_witness.is_none() {
        return Err(invalid(
            "queue quarantine witness changed during clean startup",
        ));
    }
    let boot_incarnation = native::new_quarantine_id(&budget)?;
    let alert_dispositions = AlertDispositions::from_archive(&attribution);
    attempt.record_result(true, clock());
    if attempt.admission(clock()) != Admission::Ready {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "queue quarantine startup re-check timed out",
        ));
    }
    let runtime = Arc::new(Runtime::new(
        attempt,
        archive.to_owned(),
        intent,
        alert_dispositions,
        boot_incarnation,
        false,
    ));
    Ok(Startup::VerifiedHistory { runtime, restore })
}

pub(crate) fn prepare_lockless_history(root: &Path) -> io::Result<Option<Startup>> {
    let clock = Instant::now;
    let attempt = BootAttempt::new(clock());
    let budget = Budget {
        deadline: attempt.deadline(),
        now: &clock,
    };
    let fs = native::NativeFs::new();
    match read_intents(&fs, root, &budget)?.as_slice() {
        [(archive, intent)] if intent.custody_witness.is_some() => {
            verified_history(&fs, root, archive, attempt).map(Some)
        }
        _ => Ok(None),
    }
}

/// A daemon never ends because of its queue history. A record that cannot be proven is set aside whole, and the start is tried once more.
/// After a timeout or beside a foreign lock the record itself is sound and stays. `told` gets what the owner has to know.
pub(crate) fn startup(root: &Path, endpoint: &Path, lock: Option<&std::fs::File>, told: &mut Vec<String>) -> io::Result<Startup> {
    started(root, told, || prepare_startup(root, endpoint, lock))
}

/// A lock can be only passing: a child that is just being started holds a copy of it for a moment. So it is asked once more, and what
/// the second try finds is treated like any first find.
fn started(root: &Path, told: &mut Vec<String>, mut prepare: impl FnMut() -> io::Result<Startup>) -> io::Result<Startup> {
    let passing = |error: &io::Error| matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock);
    let mut selected = prepare();
    if selected.as_ref().is_err_and(passing) {
        std::thread::sleep(Duration::from_millis(200));
        selected = prepare();
    }
    if let Err(error) = &selected {
        eprintln!("queue quarantine, first try for {}: {error}", root.display());
        if !passing(error) {
            set_aside(root, told)?;
            selected = prepare();
        }
    }
    selected
}

/// Every archive gets another name in the same folder. Nothing is deleted, overwritten or put back: whether its rows were delivered is unknown.
fn set_aside(root: &Path, told: &mut Vec<String>) -> io::Result<()> {
    let budget = Budget { deadline: Instant::now() + Duration::from_secs(30), now: &Instant::now };
    let identity = native::root_identity(root, &budget)?;
    let _root_guard = native::lock_root(&identity, &budget)?;
    let names = std::fs::read_dir(root)?.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect::<io::Result<Vec<_>>>()?;
    for name in names.iter().filter(|name| name.starts_with(ARCHIVE_PREFIX)) {
        let aside = root.join(format!("queue-set-aside-{}-{name}", crate::state::now_epoch() as u64));
        native::rename_no_replace(&root.join(name), &aside)?;
        let read = [MEMBERS[0], MEMBERS[1]].map(|file| crate::state::load_queue_file(&aside, file));
        let rows: usize = read.iter().map(|wal| wal.rows.len()).sum();
        let more = if read.iter().any(|wal| wal.incomplete) { " 이상" } else { "" };
        told.push(format!("배달되었는지 알 수 없는 메시지 {rows}건{more}을 따로 보관했습니다. 지운 것은 없습니다. 폴더: {}", aside.display()));
    }
    Ok(())
}

pub(crate) fn prepare_startup(
    root: &Path,
    endpoint: &Path,
    endpoint_lock: Option<&std::fs::File>,
) -> io::Result<Startup> {
    let fs = native::NativeFs::new();
    let clock = Instant::now;
    let attempt = BootAttempt::new(clock());
    let budget = Budget {
        deadline: attempt.deadline(),
        now: &clock,
    };
    let intents = read_intents(&fs, root, &budget)?;
    if let [(archive, intent)] = intents.as_slice() {
        if intent.custody_witness.is_some() {
            return verified_history(&fs, root, archive, attempt);
        }
    }
    if intents.is_empty() {
        let captured = capture_queue(&fs, root, &budget)?;
        if captured.fault.is_none() {
            return Ok(Startup::Ordinary(captured.restore));
        }
    }
    let identity = native::root_identity(root, &budget)?;
    let root_guard = native::lock_root(&identity, &budget)?;
    // A prior writer could have finished custody while this start was
    // observing legacy names. Decide from fresh observations under the
    // canonical root gate.
    let intents = read_intents(&fs, &identity.canonical_path, &budget)?;
    let mut active = intents
        .iter()
        .filter(|(_, intent)| intent.state != State::Complete);
    let first = active.next();
    if active.next().is_some() {
        return Err(invalid("more than one unresolved queue quarantine intent"));
    }
    let (archive, intent) = match (first, intents.as_slice()) {
        (Some((archive, intent)), _) => (archive.clone(), intent.clone()),
        (None, [(archive, intent)]) => (archive.clone(), intent.clone()),
        (None, []) => {
            let captured = capture_queue(&fs, &identity.canonical_path, &budget)?;
            if captured.fault.is_none() {
                return Ok(Startup::Ordinary(captured.restore));
            }
            create_intent(&fs, identity.clone(), captured, &attempt)?
        }
        (None, _) => return Err(invalid("ambiguous queue quarantine history")),
    };
    // It failed at an earlier start, and no cause is known that could have gone away since.
    if let Some(fault) = intent.fault.as_ref().filter(|fault| fault.cause == Cause::Unknown) {
        return Err(invalid(format!("queue quarantine failed before: {}: {}", fault.file, fault.error)));
    }
    if intent.root != identity {
        return Err(invalid(format!(
            "queue quarantine records a different state root: {}",
            archive.display()
        )));
    }
    let attribution = fs.read_document(&archive.join(ALERT_ATTRIBUTION_FILE), &budget)?;
    if format!("{:x}", Sha256::digest(&attribution)) != intent.alert_attribution.sha256 {
        return Err(invalid(format!(
            "alert attribution changed: {}",
            archive.display()
        )));
    }
    #[cfg(unix)]
    native::probe_legacy_writers(
        &identity,
        endpoint,
        endpoint_lock.ok_or_else(|| invalid("queue quarantine cannot prove endpoint ownership"))?,
        &budget,
    )?;
    #[cfg(not(unix))]
    let _ = (endpoint, endpoint_lock);

    let alert_dispositions = AlertDispositions::from_archive(&attribution);
    let boot_incarnation = native::new_quarantine_id(&budget)?;
    let runtime = Arc::new(Runtime::new(
        attempt,
        archive.clone(),
        intent.clone(),
        alert_dispositions,
        boot_incarnation,
        true,
    ));
    let worker = Arc::clone(&runtime);
    let worker = std::thread::Builder::new()
        .name("queue-quarantine".to_owned())
        .spawn(move || {
            let _root_guard = root_guard;
            let fs = native::NativeFs::new();
            let clock = Instant::now;
            let result = carry_out_custody(
                &fs,
                &identity,
                &intent,
                &archive,
                &worker.boot_incarnation,
                worker.attempt.deadline(),
                clock,
                Some(&worker),
            );
            match &result {
                Ok(complete) => worker.update_notice(complete.clone(), true),
                Err(error) => {
                    eprintln!("queue quarantine {}: {error}", archive.display());
                    worker.record_custody_fault(&fs, &intent, error, clock);
                }
            }
            worker.attempt.record_result(result.is_ok(), clock());
        })?;
    Ok(Startup::Quarantined { runtime, worker })
}

/// A lock-less daemon may only keep its loaded generation while the same
/// completed custody set stays visible, with no unresolved intent.
pub(crate) fn completed_intents(
    root: &Path,
) -> io::Result<Option<std::collections::BTreeSet<(PathBuf, String)>>> {
    let clock = Instant::now;
    let budget = Budget {
        deadline: clock() + Duration::from_secs(30),
        now: &clock,
    };
    let intents = read_intents(&native::NativeFs::new(), root, &budget)?;
    let mut completed = std::collections::BTreeSet::new();
    for (folder, intent) in intents {
        if intent.custody_witness.is_none() {
            return Ok(None);
        }
        completed.insert((folder, intent.quarantine_id));
    }
    Ok(Some(completed))
}

struct NoticeSnapshot {
    intent: Intent,
    locations: CustodyLocations,
    published: bool,
    durable: bool,
}

/// An owned quarantine startup carries its admission gate into the normal
/// daemon. A closed attempt never falls back to ordinary queue restoration.
pub(crate) struct Runtime {
    attempt: BootAttempt,
    folder: PathBuf,
    alert_dispositions: AlertDispositions,
    notice: Mutex<NoticeSnapshot>,
    notice_transition: Mutex<()>,
    boot_generation: String,
    boot_incarnation: String,
    alert_generation: String,
    pub(crate) skip_legacy_restore: bool,
}

impl Runtime {
    fn new(
        attempt: BootAttempt,
        folder: PathBuf,
        intent: Intent,
        alert_dispositions: AlertDispositions,
        boot_incarnation: String,
        skip_legacy_restore: bool,
    ) -> Self {
        let verified_history = !skip_legacy_restore;
        let locations = if verified_history {
            Self::complete_locations(&intent)
        } else {
            [CustodyLocation::Unverified; MEMBERS.len()]
        };
        Self {
            attempt,
            folder,
            alert_dispositions,
            boot_generation: intent.boot_generation.clone(),
            boot_incarnation,
            alert_generation: intent.quarantine_id.clone(),
            notice: Mutex::new(NoticeSnapshot {
                intent,
                locations,
                published: verified_history,
                durable: verified_history,
            }),
            notice_transition: Mutex::new(()),
            skip_legacy_restore,
        }
    }

    fn namespaced_id(&self, label: &[u8], value: &[u8]) -> String {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let mut digest = Sha256::new();
        digest.update(label);
        digest.update(value);
        let serial = URL_SAFE_NO_PAD.encode(&digest.finalize()[..15]);
        format!("qQ{}.{serial}", self.boot_generation)
    }

    pub(crate) fn queue_id(&self, sequence: u64) -> String {
        let mut identity = self.boot_incarnation.as_bytes().to_vec();
        identity.extend_from_slice(&sequence.to_be_bytes());
        self.namespaced_id(b"entry", &identity)
    }

    pub(crate) fn expired_notice_id(&self, notice: &str) -> String {
        self.namespaced_id(b"expiry notice", notice.as_bytes())
    }

    pub(crate) fn alert_generation(&self) -> &str {
        &self.alert_generation
    }

    fn update_notice(&self, intent: Intent, durable: bool) {
        if self.attempt.admission(Instant::now()) != Admission::TimedOut {
            let mut view = self.notice.lock().unwrap_or_else(|p| p.into_inner());
            if intent.state == State::Complete {
                view.locations = Self::complete_locations(&intent);
            }
            view.intent = intent;
            view.durable = durable;
            view.published = true;
        }
    }

    fn complete_locations(intent: &Intent) -> CustodyLocations {
        std::array::from_fn(|index| match intent.members[index].observed {
            Observation::Absent => CustodyLocation::Absent,
            Observation::Present => CustodyLocation::Archived,
        })
    }

    fn reobserve_partial(
        &self,
        fs: &impl CustodyFs,
        intent: &Intent,
        budget: &Budget<'_>,
    ) -> io::Result<()> {
        let mut locations = [CustodyLocation::Unverified; MEMBERS.len()];
        for (index, member) in intent.members.iter().enumerate() {
            let original =
                budget.call(|| fs.observe(&intent.root.canonical_path.join(&member.name), budget));
            let archived = budget.call(|| fs.observe(&self.folder.join(&member.name), budget));
            budget.check()?;
            locations[index] = match (member.observed, original, archived) {
                (Observation::Absent, Ok(None), Ok(None)) => CustodyLocation::Absent,
                (Observation::Present, Ok(Some(file)), Ok(None)) if file.matches(member) => {
                    CustodyLocation::Original
                }
                (Observation::Present, Ok(None), Ok(Some(file))) if file.matches(member) => {
                    CustodyLocation::ArchiveVisible
                }
                _ => CustodyLocation::Unverified,
            };
        }
        if intent.state != State::Intent || locations.contains(&CustodyLocation::ArchiveVisible) {
            // This is a new boot even when the same failure and locations recur.
            self.publish_progress(fs, locations, budget)?;
        } else {
            self.notice
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .locations = locations;
        }
        Ok(())
    }

    fn record_location(
        &self,
        fs: &impl CustodyFs,
        index: usize,
        location: CustodyLocation,
        budget: &Budget<'_>,
    ) -> io::Result<()> {
        let mut locations = self
            .notice
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .locations;
        if locations[index] == location {
            return Ok(());
        }
        locations[index] = location;
        self.publish_progress(fs, locations, budget)
    }

    fn publish_progress(
        &self,
        fs: &impl CustodyFs,
        locations: CustodyLocations,
        budget: &Budget<'_>,
    ) -> io::Result<()> {
        let mut intent = self
            .notice
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .intent
            .clone();
        intent.notice.revision = next_notice_revision(intent.notice.revision)?;
        intent.state = State::Partial;
        intent.fault = None;
        let saved = store_intent(fs, &intent, &self.folder, budget);
        let mut view = self.notice.lock().unwrap_or_else(|p| p.into_inner());
        view.intent = intent;
        view.locations = locations;
        view.published = true;
        view.durable = saved.is_ok();
        saved
    }

    fn record_custody_fault(
        &self,
        fs: &impl CustodyFs,
        prior: &Intent,
        error: &io::Error,
        now: impl Fn() -> Instant,
    ) {
        let Some(fault) = error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<Fault>())
        else {
            return;
        };
        let budget = Budget {
            deadline: self.attempt.deadline(),
            now: &now,
        };
        let path = self.folder.join(INTENT_FILE);
        let durable_intent = budget
            .call(|| fs.read_document(&path, &budget))
            .and_then(|bytes| Intent::decode(&bytes))
            .ok()
            .filter(|intent| {
                intent.quarantine_id == prior.quarantine_id && intent.root == prior.root
            });
        let reference = durable_intent.as_ref().unwrap_or(prior);
        let view = self.notice.lock().unwrap_or_else(|p| p.into_inner());
        let mut current = reference.clone();
        let latest = current.notice.revision.max(view.intent.notice.revision);
        let published = view.published;
        drop(view);
        if !published || current.state != State::Incomplete || current.fault.as_ref() != Some(fault)
        {
            let Ok(revision) = next_notice_revision(latest) else {
                return;
            };
            current.notice.revision = revision;
            current.state = State::Incomplete;
            current.fault = Some(fault.clone());
        }
        // A mismatching witnessed archive is a refusal, not a rewrite of
        // custody history. An uncommitted notice remains visible but its
        // later ACK must match the durable document byte for byte.
        // Without a witness the fault is stored, also for a completed
        // archive: else every later start would choose it and fail again.
        let mut durable = durable_intent.as_ref() == Some(&current);
        if durable_intent.is_some() && reference.custody_witness.is_none() && !durable {
            match store_intent(fs, &current, &self.folder, &budget) {
                Ok(()) => durable = true,
                Err(error) => eprintln!(
                    "queue quarantine notice {} was not durably updated: {error}",
                    current.notice.id
                ),
            }
        }
        // A fault on the complete archive is a projection for this boot.
        // The durable witness still describes the earlier custody observation.
        current.custody_witness = None;
        self.update_notice(current, durable);
    }

    pub(crate) fn acknowledge(
        &self,
        notice_id: &str,
        revision: u64,
        authorized: impl FnOnce() -> bool,
    ) -> io::Result<()> {
        let _transition = self
            .notice_transition
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if !authorized() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "a verified live lane head must acknowledge this notice",
            ));
        }
        let original = {
            let view = self.notice.lock().unwrap_or_else(|p| p.into_inner());
            if !view.published || !view.durable || view.intent.state == State::Intent {
                return Err(invalid("queue quarantine notice facts are not durable"));
            }
            view.intent.clone()
        };
        let mut next = original.clone();
        let changed = next.acknowledge_revision(notice_id, revision)?;
        if matches!(
            self.attempt.admission(Instant::now()),
            Admission::Working | Admission::TimedOut
        ) {
            return Err(invalid(
                "queue quarantine notice is not settled; refresh status",
            ));
        }
        let clock = Instant::now;
        let budget = Budget {
            deadline: clock() + Duration::from_secs(30),
            now: &clock,
        };
        let fs = native::NativeFs::new();
        let _root_guard = native::lock_root(&original.root, &budget)?;
        let raw = fs.read_document(&self.folder.join(INTENT_FILE), &budget)?;
        if Intent::decode(&raw)? != original {
            return Err(invalid("queue quarantine notice changed; refresh status"));
        }
        if changed {
            store_intent(&fs, &next, &self.folder, &budget).map_err(|error| {
                io::Error::new(error.kind(), format!(
                    "could not verify that notice acknowledgement was saved ({error}); refresh status"
                ))
            })?;
            self.notice.lock().unwrap_or_else(|p| p.into_inner()).intent = next;
        }
        Ok(())
    }

    pub(crate) fn refusal(&self) -> Option<String> {
        let admission = self.attempt.admission(Instant::now());
        if admission == Admission::Refused {
            let notice = self
                .notice
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(fault) = notice.intent.fault.as_ref() {
                return Some(format!(
                    "Queue quarantine incomplete: {} could not be moved ({}). {} Nothing was queued.",
                    fault.file, fault.error, fault.clearing_action(),
                ));
            }
        }
        admission.refusal().map(str::to_owned)
    }

    pub(crate) fn status(&self) -> Option<Value> {
        let admission = self.attempt.admission(Instant::now());
        let view = self.notice.lock().unwrap_or_else(|p| p.into_inner());
        if !view.published && admission == Admission::Working && view.intent.state != State::Intent
        {
            return None;
        }
        let mut status = view.intent.status(&self.folder, admission)?;
        let names = |matches: fn(CustodyLocation) -> bool| {
            MEMBERS
                .iter()
                .zip(view.locations)
                .filter_map(|(name, location)| matches(location).then_some(*name))
                .collect::<Vec<_>>()
        };
        let archived = names(|location| {
            matches!(
                location,
                CustodyLocation::ArchiveVisible | CustodyLocation::Archived
            )
        });
        let identity_only: Vec<_> = view
            .intent
            .members
            .iter()
            .zip(view.locations)
            .filter(|(member, location)| {
                matches!(
                    location,
                    CustodyLocation::ArchiveVisible | CustodyLocation::Archived
                ) && member.identity.is_some()
                    && member.sha256.as_deref() == Some(DIGEST_UNAVAILABLE)
            })
            .map(|(member, _)| member.name.as_str())
            .collect();
        let mut line = status["line"].as_str().unwrap_or_default().to_owned();
        if !archived.is_empty() {
            line.push_str(&format!(" Archived members: {}.", archived.join(", ")));
        }
        if !identity_only.is_empty() {
            line.push_str(&format!(
                " Identity-only custody (digest unavailable): {}.",
                identity_only.join(", ")
            ));
        }
        self.alert_dispositions.append_to(&mut line);
        status["line"] = json!(line);
        status["alert_dispositions"] = json!(self.alert_dispositions);
        status["identity_only_members"] = json!(identity_only);
        status["archived_members"] = json!(archived);
        status["durably_archived_members"] =
            json!(names(|location| location == CustodyLocation::Archived));
        status["original_members"] = json!(names(|location| location == CustodyLocation::Original));
        status["unverified_members"] =
            json!(names(|location| location == CustodyLocation::Unverified));
        if !view.durable || admission == Admission::TimedOut {
            // Do not expose an acknowledgement token that a later boot could reuse.
            status["revision"] = Value::Null;
        }
        Some(status)
    }
}

fn next_notice_revision(revision: u64) -> io::Result<u64> {
    revision
        .checked_add(1)
        .ok_or_else(|| invalid("queue quarantine notice revision exhausted"))
}

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[path = "queue_quarantine_native.rs"]
mod native;

#[cfg(test)]
#[path = "queue_quarantine_tests.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "queue_start_tests.rs"]
mod start_tests;
