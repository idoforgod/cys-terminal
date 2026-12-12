//! The private PATH receipt journal. The native adapter supplies one held
//! per-user lock and checked no-replace publication for every file operation.

use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const CHECKPOINTS: &str = "v2/checkpoints";
const TAILS: &str = "v2/tails";
const INDEX: &str = "v2/index";
const SHARD_TARGET_BYTES: usize = 128 * 1024;
pub(super) const COMPACT_AT: usize = 1024;

pub(super) trait ReceiptFiles {
    fn names(&self, dir: &str) -> io::Result<Vec<String>>;
    fn read(&self, dir: &str, name: &str) -> io::Result<String>;
    fn mkdir(&mut self, dir: &str) -> io::Result<()>;
    fn publish(&mut self, dir: &str, name: &str, body: &str) -> io::Result<()>;
    fn nonce(&self) -> u64;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    pub(super) sid: String,
    pub(super) installation: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptId {
    epoch: Option<usize>,
    ordinal: usize,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckpointId {
    cut: usize,
    digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    epoch: Option<usize>,
    through: usize,
    digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Active {
    change: Change,
    origin: ReceiptId,
    latest: ReceiptId,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    nonce: u64,
    parts: usize,
    digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    schema: u32,
    identity: Identity,
    value: String,
    cut: usize,
    epoch: usize,
    next: usize,
    previous: Option<CheckpointId>,
    source: Source,
    active: Option<Active>,
    generation: Option<String>,
    lineage: Option<ReceiptId>,
    last_claim: Option<String>,
    pending: Option<Change>,
    backup: Option<ReceiptId>,
    index: Index,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seal {
    payload: Checkpoint,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TailRecord {
    schema: u32,
    identity: Identity,
    value: String,
    epoch: usize,
    ordinal: usize,
    event: Event,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Seen {
    Claim(String),
    Generation(String),
}

fn bad(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn frame(digest: &mut Sha256, bytes: &[u8]) {
    digest.update((bytes.len() as u64).to_le_bytes());
    digest.update(bytes);
}

fn filename(ordinal: usize, v2: bool) -> String {
    if v2 {
        format!("{ordinal:016x}.json")
    } else {
        format!("{ordinal:06}.json")
    }
}

fn tail(epoch: usize) -> String {
    format!("{TAILS}/{epoch:016x}")
}

fn index(cut: usize, nonce: u64) -> String {
    format!("{INDEX}/{cut:016x}-{nonce:016x}")
}

fn temporary(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("tmp"))
}

fn numeric_files(names: Vec<String>, v2: bool) -> io::Result<Vec<(usize, String)>> {
    let mut ordered = Vec::new();
    for name in names.into_iter().filter(|name| !temporary(name)) {
        let digits = name
            .strip_suffix(".json")
            .ok_or_else(|| bad("invalid PATH receipt name"))?;
        let ordinal = usize::from_str_radix(digits, if v2 { 16 } else { 10 })
            .map_err(|_| bad("invalid PATH receipt ordinal"))?;
        if ordinal == 0 || filename(ordinal, v2) != name {
            return Err(bad("non-canonical PATH receipt name"));
        }
        ordered.push((ordinal, name));
    }
    ordered.sort_unstable_by_key(|(ordinal, _)| *ordinal);
    if ordered.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(bad("duplicate PATH receipt ordinal"));
    }
    Ok(ordered)
}

fn names_or_empty(files: &impl ReceiptFiles, dir: &str) -> io::Result<Vec<String>> {
    match files.names(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

fn checkpoint(
    files: &impl ReceiptFiles,
    identity: &Identity,
    cut: usize,
) -> io::Result<(Checkpoint, CheckpointId)> {
    let body = files.read(CHECKPOINTS, &filename(cut, true))?;
    let sealed: Seal = serde_json::from_str(&body)?;
    if body != serde_json::to_string(&sealed)?
        || sealed.sha256 != hash(&serde_json::to_vec(&sealed.payload)?)
    {
        return Err(bad("PATH checkpoint digest mismatch"));
    }
    let saved = sealed.payload;
    let next = cut
        .checked_add(1)
        .ok_or_else(|| bad("PATH receipt ordinal overflow"))?;
    let valid_reference = |id: ReceiptId| {
        id.ordinal > 0 && id.ordinal <= cut && id.epoch.is_none_or(|epoch| epoch < id.ordinal)
    };
    if saved.schema != 2
        || saved.value != SUBJECT
        || &saved.identity != identity
        || saved.pending.is_some()
        || saved.cut != cut
        || saved.epoch != cut
        || saved.next != next
        || saved.source.through != cut
        || saved.source.epoch != saved.previous.as_ref().map(|old| old.cut)
        || saved.previous.as_ref().is_some_and(|old| old.cut >= cut)
        || saved
            .generation
            .as_ref()
            .is_some_and(|value| !valid_generation(value))
        || saved.generation.is_some() != saved.lineage.is_some()
        || saved.lineage.is_some_and(|id| !valid_reference(id))
        || saved.backup.is_some_and(|id| !valid_reference(id))
    {
        return Err(bad("PATH checkpoint does not own this installation or cut"));
    }
    if let Some(active) = &saved.active {
        if !valid_reference(active.origin)
            || !valid_reference(active.latest)
            || active.origin.ordinal > active.latest.ordinal
            || saved.generation.is_none()
            || active.change.operation != Operation::Append
        {
            return Err(bad("invalid active PATH checkpoint receipt"));
        }
        let before = read_intent(files, identity, active.origin)?;
        let after = read_intent(files, identity, active.latest)?;
        if before.operation != Operation::Append
            || after.operation != Operation::Append
            || before.before != active.change.before
            || after.after != active.change.after
            || after.run != active.change.run
        {
            return Err(bad(
                "PATH checkpoint images differ from the retained receipts",
            ));
        }
    }
    if let (Some(lineage), Some(generation)) = (saved.lineage, &saved.generation) {
        let event = read_event(files, identity, lineage)?;
        if !matches!(event, Some(Event::Bind { generation: value } | Event::Rebind { generation: value, .. }) if &value == generation)
        {
            return Err(bad(
                "PATH checkpoint lineage differs from the retained receipt",
            ));
        }
    }
    Ok((
        saved,
        CheckpointId {
            cut,
            digest: hash(body.as_bytes()),
        },
    ))
}

fn decode_event(body: &str, identity: &Identity, id: ReceiptId) -> io::Result<Option<Event>> {
    let Some(epoch) = id.epoch else {
        return receipt_event(body, &identity.sid);
    };
    let record: TailRecord = serde_json::from_str(body)?;
    if record.schema != 2
        || &record.identity != identity
        || record.value != SUBJECT
        || record.epoch != epoch
        || record.ordinal != id.ordinal
    {
        return Err(bad("PATH tail event belongs to a different receipt stream"));
    }
    Ok(Some(record.event))
}

fn receipt_location(id: ReceiptId) -> (String, String) {
    (
        id.epoch.map(tail).unwrap_or_default(),
        filename(id.ordinal, id.epoch.is_some()),
    )
}

fn read_event(
    files: &impl ReceiptFiles,
    identity: &Identity,
    id: ReceiptId,
) -> io::Result<Option<Event>> {
    let dir = id.epoch.map(tail).unwrap_or_default();
    let file = filename(id.ordinal, id.epoch.is_some());
    decode_event(&files.read(&dir, &file)?, identity, id)
}

fn read_intent(
    files: &impl ReceiptFiles,
    identity: &Identity,
    id: ReceiptId,
) -> io::Result<Change> {
    match read_event(files, identity, id)? {
        Some(Event::Intent { change }) => Ok(change),
        _ => Err(bad("PATH checkpoint does not point to a retained intent")),
    }
}

pub(super) struct Journal {
    identity: Identity,
    pub(super) ledger: Ledger,
    pub(super) sequence: usize,
    selected: Option<CheckpointId>,
    archive: Option<Checkpoint>,
    source_digest: Sha256,
    generations: BTreeSet<String>,
    lineage: Option<ReceiptId>,
    active: Option<(ReceiptId, ReceiptId)>,
    pending: Option<ReceiptId>,
    backup: Option<ReceiptId>,
    uncertain: bool,
}

impl Journal {
    pub(super) fn open(files: &impl ReceiptFiles, identity: Identity) -> io::Result<Self> {
        let finalized = numeric_files(names_or_empty(files, CHECKPOINTS)?, true)?;
        for name in names_or_empty(files, TAILS)? {
            let ordinal =
                usize::from_str_radix(&name, 16).map_err(|_| bad("invalid PATH tail name"))?;
            if name != format!("{ordinal:016x}") {
                return Err(bad("non-canonical PATH tail name"));
            }
            if finalized
                .binary_search_by_key(&ordinal, |entry| entry.0)
                .is_err()
                && !files.names(&tail(ordinal))?.is_empty()
            {
                return Err(bad("populated PATH tail has no finalized checkpoint"));
            }
        }
        let (archive, selected) = match finalized.last() {
            Some((cut, _)) => {
                let (saved, id) = checkpoint(files, &identity, *cut)?;
                if let Some(previous) = &saved.previous {
                    let (_, actual) = checkpoint(files, &identity, previous.cut)?;
                    if &actual != previous {
                        return Err(bad("PATH checkpoint parent mismatch"));
                    }
                }
                (Some(saved), Some(id))
            }
            None => (None, None),
        };
        let mut journal = Self {
            identity,
            ledger: Ledger::default(),
            sequence: 0,
            selected,
            archive,
            source_digest: Sha256::new(),
            generations: BTreeSet::new(),
            lineage: None,
            active: None,
            pending: None,
            backup: None,
            uncertain: false,
        };
        if let Some(saved) = &journal.archive {
            journal.sequence = saved.cut;
            journal.ledger.generation = saved.generation.clone();
            journal.ledger.last_claim = saved.last_claim.clone();
            journal.lineage = saved.lineage;
            journal.backup = saved.backup;
            if let Some(active) = &saved.active {
                journal.ledger.active.push(active.change.clone());
                journal.active = Some((active.origin, active.latest));
            }
        }
        let epoch = journal.epoch();
        let dir = epoch.map(tail).unwrap_or_default();
        let mut names = files.names(&dir)?;
        if epoch.is_none() {
            names.retain(|name| name != "lock" && name != "v2");
        }
        let staged = names.iter().filter(|name| temporary(name)).count();
        let mut partial = 0;
        for (ordinal, name) in numeric_files(names, epoch.is_some())? {
            let next = journal
                .sequence
                .checked_add(1)
                .ok_or_else(|| bad("PATH ordinal overflow"))?;
            if ordinal != next {
                return Err(bad("non-contiguous PATH receipt ordinals"));
            }
            let body = files.read(&dir, &name)?;
            let id = ReceiptId { epoch, ordinal };
            let event = decode_event(&body, &journal.identity, id)?;
            if let Some(event) = event {
                journal.apply(files, id, event)?;
            } else {
                partial += 1;
            }
            journal.sequence = ordinal;
            frame(&mut journal.source_digest, body.as_bytes());
        }
        if staged != 0 || partial != 0 {
            eprintln!("Cys PATH recovery retained {staged} staging file(s) and {partial} incomplete legacy receipt(s).");
        }
        Ok(journal)
    }

    fn epoch(&self) -> Option<usize> {
        self.selected.as_ref().map(|id| id.cut)
    }

    pub(super) fn tail_count(&self) -> usize {
        self.sequence - self.epoch().unwrap_or(0)
    }

    pub(super) fn backup_location(&self) -> Option<(String, String)> {
        self.backup.map(receipt_location)
    }

    pub(super) fn active_postimage_location(&self) -> Option<(String, String)> {
        self.active.map(|(_, latest)| receipt_location(latest))
    }

    fn archived(&self, files: &impl ReceiptFiles, key: &Seen) -> io::Result<bool> {
        let mut current = self.archive.as_ref();
        let mut owned;
        while let Some(saved) = current {
            let mut digest = Sha256::new();
            let mut hit = false;
            for part in 1..=saved.index.parts {
                let body =
                    files.read(&index(saved.cut, saved.index.nonce), &filename(part, true))?;
                hit |= serde_json::from_str::<Vec<Seen>>(&body)?.contains(key);
                frame(&mut digest, body.as_bytes());
            }
            if format!("{:x}", digest.finalize()) != saved.index.digest {
                return Err(bad("PATH claim/lineage index digest mismatch"));
            }
            if hit {
                return Ok(true);
            }
            let Some(old) = &saved.previous else {
                break;
            };
            let (previous, actual) = checkpoint(files, &self.identity, old.cut)?;
            if old != &actual {
                return Err(bad("PATH archive lineage mismatch"));
            }
            owned = previous;
            current = Some(&owned);
        }
        Ok(false)
    }

    pub(super) fn claimed(&self, files: &impl ReceiptFiles, run: &str) -> io::Result<bool> {
        Ok(self.ledger.claims.contains(run) || self.archived(files, &Seen::Claim(run.into()))?)
    }

    fn validate_event(
        &self,
        files: &impl ReceiptFiles,
        id: ReceiptId,
        event: &Event,
    ) -> io::Result<()> {
        match event {
            Event::Claim { run } if self.claimed(files, run)? => {
                Err(bad("duplicate PATH run claim"))
            }
            Event::Bind { .. } if id.epoch.is_some() && self.ledger.generation.is_some() => {
                Err(bad("PATH tail generation must extend its lineage"))
            }
            Event::Rebind { generation, .. }
                if self.generations.contains(generation)
                    || self.archived(files, &Seen::Generation(generation.clone()))? =>
            {
                Err(bad(
                    "cannot rebind PATH to a retired installation generation",
                ))
            }
            _ => Ok(()),
        }
    }

    fn apply(&mut self, files: &impl ReceiptFiles, id: ReceiptId, event: Event) -> io::Result<()> {
        self.validate_event(files, id, &event)?;
        self.apply_valid(id, event)
    }

    fn apply_valid(&mut self, id: ReceiptId, event: Event) -> io::Result<()> {
        let operation = match &event {
            Event::Applied => self.ledger.pending.as_ref().map(|change| change.operation),
            _ => None,
        };
        let bound = matches!(&event, Event::Bind { .. } | Event::Rebind { .. });
        let intent = matches!(&event, Event::Intent { .. });
        self.ledger.record(event)?;
        if bound {
            self.lineage = Some(id);
            self.generations.extend(self.ledger.generation.clone());
        }
        if intent {
            self.pending = Some(id);
            self.backup = Some(id);
        }
        if let Some(operation) = operation {
            match operation {
                Operation::Append => {
                    let latest = self
                        .pending
                        .ok_or_else(|| bad("missing active PATH intent ordinal"))?;
                    self.active = Some((self.active.map_or(latest, |pair| pair.0), latest));
                }
                Operation::Undo => self.active = None,
                Operation::CorrectKind => {}
            }
        }
        if self.ledger.pending.is_none() {
            self.pending = None;
        }
        Ok(())
    }

    pub(super) fn record(&mut self, files: &mut impl ReceiptFiles, event: Event) -> io::Result<()> {
        if self.uncertain {
            return Err(bad(
                "reopen the PATH journal after an uncertain publication",
            ));
        }
        let epoch = self.epoch();
        let ordinal = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| bad("PATH ordinal overflow"))?;
        let id = ReceiptId { epoch, ordinal };
        self.validate_event(files, id, &event)?;
        self.ledger.clone().record(event.clone())?;
        let (dir, body) = if let Some(epoch) = epoch {
            (
                tail(epoch),
                serde_json::to_string(&TailRecord {
                    schema: 2,
                    identity: self.identity.clone(),
                    value: SUBJECT.into(),
                    epoch,
                    ordinal,
                    event: event.clone(),
                })?,
            )
        } else {
            (
                String::new(),
                serde_json::to_string(&Record {
                    schema: 1,
                    sid: self.identity.sid.clone(),
                    value: SUBJECT.into(),
                    event: event.clone(),
                })?,
            )
        };
        if let Err(error) = files.publish(&dir, &filename(ordinal, epoch.is_some()), &body) {
            self.uncertain = true;
            return Err(error);
        }
        self.apply_valid(id, event)?;
        self.sequence = ordinal;
        frame(&mut self.source_digest, body.as_bytes());
        Ok(())
    }

    fn stage_index(&self, files: &mut impl ReceiptFiles, nonce: u64) -> io::Result<Index> {
        let dir = index(self.sequence, nonce);
        files.mkdir(&dir)?;
        let keys = self
            .ledger
            .claims
            .iter()
            .cloned()
            .map(Seen::Claim)
            .chain(self.generations.iter().cloned().map(Seen::Generation));
        let mut digest = Sha256::new();
        let mut parts = 0;
        let mut bucket = Vec::new();
        let mut size = 0;
        let mut flush = |bucket: &mut Vec<Seen>| -> io::Result<()> {
            if bucket.is_empty() {
                return Ok(());
            }
            let body = serde_json::to_string(bucket)?;
            parts += 1;
            files.publish(&dir, &filename(parts, true), &body)?;
            frame(&mut digest, body.as_bytes());
            bucket.clear();
            Ok(())
        };
        for key in keys {
            let length = serde_json::to_vec(&key)?.len() + 1;
            if size + length > SHARD_TARGET_BYTES {
                flush(&mut bucket)?;
                size = 0;
            }
            size += length;
            bucket.push(key);
        }
        flush(&mut bucket)?;
        Ok(Index {
            nonce,
            parts,
            digest: format!("{:x}", digest.finalize()),
        })
    }

    fn publish_checkpoint(&self, files: &mut impl ReceiptFiles) -> io::Result<()> {
        let previous = Journal::open(files, self.identity.clone())?;
        if previous.selected != self.selected
            || previous.sequence != self.sequence
            || previous.source_digest.finalize() != self.source_digest.clone().finalize()
        {
            return Err(bad("PATH receipt stream changed before compaction"));
        }
        let cut = self.sequence;
        for dir in ["v2", CHECKPOINTS, TAILS, INDEX, &tail(cut)] {
            files.mkdir(dir)?;
        }
        if !files.names(&tail(cut))?.is_empty() {
            return Err(bad("new PATH tail is not empty"));
        }
        let nonce = files.nonce();
        let index = self.stage_index(files, nonce)?;
        let active = self.active.map(|(origin, latest)| {
            let first = self
                .ledger
                .active
                .first()
                .expect("active origin has a receipt");
            let last = self
                .ledger
                .active
                .last()
                .expect("active head has a receipt");
            Active {
                change: Change {
                    operation: Operation::Append,
                    run: last.run.clone(),
                    before: first.before.clone(),
                    after: last.after.clone(),
                },
                origin,
                latest,
            }
        });
        let payload = Checkpoint {
            schema: 2,
            identity: self.identity.clone(),
            value: SUBJECT.into(),
            cut,
            epoch: cut,
            next: cut
                .checked_add(1)
                .ok_or_else(|| bad("PATH ordinal overflow"))?,
            previous: self.selected.clone(),
            source: Source {
                epoch: self.epoch(),
                through: cut,
                digest: format!("{:x}", self.source_digest.clone().finalize()),
            },
            active,
            generation: self.ledger.generation.clone(),
            lineage: self.lineage,
            last_claim: self.ledger.last_claim.clone(),
            pending: None,
            backup: self.backup,
            index,
        };
        let sha256 = hash(&serde_json::to_vec(&payload)?);
        let body = serde_json::to_string(&Seal { payload, sha256 })?;
        files.publish(CHECKPOINTS, &filename(cut, true), &body)
    }

    pub(super) fn compact(&mut self, files: &mut impl ReceiptFiles) -> io::Result<()> {
        if self.uncertain || self.ledger.pending.is_some() {
            return Err(bad("settle PATH receipt publication before compaction"));
        }
        if self.tail_count() == 0 {
            return Ok(());
        }
        let cut = self.sequence;
        let result = self.publish_checkpoint(files);
        // Publication may have succeeded before an error was returned. Never
        // continue with the old in-memory selection until disk is classified.
        match Self::open(files, self.identity.clone()) {
            Ok(reopened) if reopened.epoch() == Some(cut) => {
                *self = reopened;
                Ok(())
            }
            Ok(reopened) if reopened.selected == self.selected && reopened.sequence == cut => {
                result.and_then(|()| Err(bad("PATH checkpoint was not visible after publication")))
            }
            Ok(_) => {
                self.uncertain = true;
                Err(bad("PATH checkpoint selection changed unexpectedly"))
            }
            Err(error) => {
                self.uncertain = true;
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests;
