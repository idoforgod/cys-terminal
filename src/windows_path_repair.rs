//! Per-user Windows PATH repair. The planner and transaction checks have no OS I/O.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io;

const SZ: u32 = 1;
const EXPAND_SZ: u32 = 2;
const POLICY_LIMIT: usize = 2047;
const ABSOLUTE_LIMIT: usize = 32767;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPath {
    kind: u32,
    bytes: Vec<u8>,
}

type Image = Option<RawPath>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    Malformed,
    SizeLimit,
    PolicyLimit,
    Target,
}

impl RawPath {
    fn from_units(kind: u32, units: impl IntoIterator<Item = u16>) -> Self {
        Self {
            kind,
            bytes: units.into_iter().flat_map(u16::to_le_bytes).collect(),
        }
    }

    fn text(&self) -> Result<String, Problem> {
        if !matches!(self.kind, SZ | EXPAND_SZ)
            || self.bytes.len() < 2
            || self.bytes.len() % 2 != 0
            || !self.bytes.ends_with(&[0, 0])
        {
            return Err(Problem::Malformed);
        }
        if self.bytes.len() / 2 > ABSOLUTE_LIMIT {
            return Err(Problem::SizeLimit);
        }
        let units: Vec<_> = self.bytes[..self.bytes.len() - 2]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        if units.contains(&0) {
            return Err(Problem::Malformed);
        }
        String::from_utf16(&units).map_err(|_| Problem::Malformed)
    }
}

fn segment(value: &str) -> String {
    let unquoted = value
        .strip_prefix('"')
        .and_then(|part| part.strip_suffix('"'))
        .unwrap_or(value);
    unquoted.trim_end_matches(['\\', '/']).replace('/', "\\")
}

fn same_directory(a: &str, b: &str) -> bool {
    let (a, b) = (segment(a), segment(b));
    #[cfg(windows)]
    {
        native::ordinal_eq(&a, &b)
    }
    #[cfg(not(windows))]
    {
        a.eq_ignore_ascii_case(&b)
    }
}

fn plan_append(before: &Image, directories: &[&str]) -> Result<Image, Problem> {
    let text = before
        .as_ref()
        .map(RawPath::text)
        .transpose()?
        .unwrap_or_default();
    let mut additions = Vec::new();
    for &dir in directories {
        if dir.is_empty() || dir.contains([';', '\0', '"', '%', '\r', '\n']) {
            return Err(Problem::Target);
        }
        if !text
            .split(';')
            .chain(additions.iter().copied())
            .any(|entry| same_directory(entry, dir))
        {
            additions.push(dir);
        }
    }
    if additions.is_empty() {
        return Ok(None);
    }
    let old_units = before.as_ref().map_or(0, |value| value.bytes.len() / 2 - 1);
    let separator = !text.is_empty() && !text.ends_with(';');
    let added_units = additions
        .iter()
        .map(|dir| dir.encode_utf16().count())
        .sum::<usize>();
    let units = old_units + usize::from(separator) + added_units + additions.len();
    if units > ABSOLUTE_LIMIT {
        return Err(Problem::SizeLimit);
    }
    if units > POLICY_LIMIT {
        return Err(Problem::PolicyLimit);
    }
    let mut bytes = Vec::with_capacity(units * 2);
    if let Some(original) = before {
        bytes.extend_from_slice(&original.bytes[..original.bytes.len() - 2]);
    }
    if separator {
        bytes.extend_from_slice(&u16::from(b';').to_le_bytes());
    }
    bytes.extend(
        additions
            .join(";")
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes),
    );
    Ok(Some(RawPath {
        kind: before.as_ref().map_or(SZ, |value| value.kind),
        bytes,
    }))
}

fn plan_type_correction(before_vendor: &Image, after_vendor: &Image) -> Result<Image, Problem> {
    let (Some(before), Some(after)) = (before_vendor, after_vendor) else {
        return Ok(None);
    };
    before.text()?;
    after.text()?;
    if (before.kind, after.kind) != (EXPAND_SZ, SZ) {
        return Ok(None);
    }
    Ok(Some(RawPath {
        kind: EXPAND_SZ,
        bytes: after.bytes.clone(),
    }))
}

trait Registry {
    fn read(&mut self) -> io::Result<Image>;
    fn write(&mut self, desired: &Image) -> io::Result<()>;
}

// Treat an exact restoration of the owned postimage as maintenance
// of the active repair. A change to any other image would orphan undo.
fn active_type_restoration(active: Option<&Change>, desired: &RawPath) -> Result<bool, ()> {
    match active {
        None => Ok(false),
        Some(change) if change.after.as_ref() == Some(desired) => Ok(true),
        Some(_) => Err(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteResult {
    Verified,
    Drift,
    Unreadable,
    Unauthorized,
    Unchanged,
    Unknown,
}

#[cfg(test)]
fn compare_write(registry: &mut impl Registry, expected: &Image, desired: &Image) -> WriteResult {
    compare_authorized_write(registry, expected, desired, || Ok(()))
}

fn compare_authorized_write<H>(
    registry: &mut impl Registry,
    expected: &Image,
    desired: &Image,
    authorize: impl FnOnce() -> io::Result<H>,
) -> WriteResult {
    // Pin the authorization first. Keep the final raw query immediately
    // adjacent to the setter and hold the pin through the readback.
    let Ok(_authority) = authorize() else {
        return WriteResult::Unauthorized;
    };
    match registry.read() {
        Ok(current) if current == *expected => {}
        Ok(_) => return WriteResult::Drift,
        Err(_) => return WriteResult::Unreadable,
    }
    let wrote = registry.write(desired);
    match registry.read() {
        Ok(current) if current == *desired && wrote.is_ok() => WriteResult::Verified,
        Ok(current) if current == *expected && wrote.is_err() => WriteResult::Unchanged,
        _ => WriteResult::Unknown,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Append,
    CorrectKind,
    Undo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    operation: Operation,
    run: String,
    before: Image,
    after: Image,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Bind { generation: String },
    Rebind { from: String, generation: String },
    Claim { run: String },
    Intent { change: Change },
    Applied,
    Cancelled,
}

#[derive(Debug, Clone, Default)]
struct Ledger {
    generation: Option<String>,
    claims: BTreeSet<String>,
    pending: Option<Change>,
    active: Vec<Change>,
    last_claim: Option<String>,
}

impl Ledger {
    fn undo_change(&self, run: String) -> Option<Change> {
        let original = self.active.first()?;
        let latest = self.active.last()?;
        Some(Change {
            operation: Operation::Undo,
            run,
            before: latest.after.clone(),
            after: original.before.clone(),
        })
    }

    fn record(&mut self, event: Event) -> io::Result<()> {
        fn bad() -> io::Error {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid Windows PATH receipt sequence",
            )
        }
        match event {
            Event::Bind { generation } => {
                if self.pending.is_some() || !valid_generation(&generation) {
                    return Err(bad());
                }
                self.generation = Some(generation);
            }
            Event::Rebind { from, generation } => {
                if self.pending.is_some()
                    || self.generation.as_deref() != Some(from.as_str())
                    || from == generation
                    || !valid_generation(&generation)
                {
                    return Err(bad());
                }
                self.generation = Some(generation);
            }
            Event::Claim { run } => {
                if self.pending.is_some() || !self.claims.insert(run.clone()) {
                    return Err(bad());
                }
                self.last_claim = Some(run);
            }
            Event::Intent { change } => {
                if self.pending.is_some()
                    || self.last_claim.as_deref() != Some(change.run.as_str())
                    || change.before == change.after
                    || change
                        .before
                        .iter()
                        .chain(change.after.iter())
                        .any(|value| value.text().is_err())
                {
                    return Err(bad());
                }
                match change.operation {
                    Operation::Append => {
                        let Some(new) = &change.after else {
                            return Err(bad());
                        };
                        if new.bytes.len() / 2 > POLICY_LIMIT
                            || self
                                .active
                                .last()
                                .is_some_and(|old| old.after != change.before)
                            || match &change.before {
                                Some(old) => {
                                    new.kind != old.kind
                                        || new.bytes.len() <= old.bytes.len()
                                        || !new.bytes.starts_with(&old.bytes[..old.bytes.len() - 2])
                                }
                                None => new.kind != SZ,
                            }
                        {
                            return Err(bad());
                        }
                    }
                    Operation::Undo => {
                        if self.undo_change(change.run.clone()).as_ref() != Some(&change) {
                            return Err(bad());
                        }
                    }
                    Operation::CorrectKind => {
                        if !matches!((&change.before, &change.after),
                            (Some(old), Some(new)) if old.kind == SZ && new.kind == EXPAND_SZ
                                && old.bytes == new.bytes)
                        {
                            return Err(bad());
                        }
                    }
                }
                self.last_claim = None;
                self.pending = Some(change);
            }
            Event::Applied => {
                let change = self.pending.take().ok_or_else(bad)?;
                match change.operation {
                    Operation::Append => self.active.push(change),
                    Operation::Undo => self.active.clear(),
                    Operation::CorrectKind => {}
                }
            }
            Event::Cancelled => {
                self.pending.take().ok_or_else(bad)?;
            }
        }
        Ok(())
    }
}

fn valid_generation(generation: &str) -> bool {
    generation.len() == 64
        && generation
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u32,
    sid: String,
    value: String,
    event: Event,
}

const SUBJECT: &str = r"HKCU\Environment\Path";

// A legitimate event can only enter the ledger after subject validation.
// A syntactically incomplete legacy record has no effect on the replay.
fn receipt_event(text: &str, sid: &str) -> io::Result<Option<Event>> {
    let record: Record = match serde_json::from_str(text) {
        Ok(record) => record,
        Err(error) if error.is_eof() => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if record.schema != 1 || record.sid != sid || record.value != SUBJECT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the Windows PATH receipt belongs to a different subject",
        ));
    }
    Ok(Some(record.event))
}

mod compaction;

#[cfg(any(windows, test))]
mod win32_path;

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::{
    effective_path, finish_guided, install, read_before_vendor, undo, VendorPath, WindowsPathResult,
};

#[cfg(test)]
mod tests;
