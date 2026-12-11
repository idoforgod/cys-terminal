//! Durable custody for the channel while its transport is disabled.
use cys::cys_channel_receipt::{check_lane, STATUS_VERSION, STORE_NAME};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{fs, path::Path};

const MAX_ROWS: i64 = 16_384;
const MAX_BODY_BYTES: i64 = 64 * 1024 * 1024;
const MAX_ITEM_BYTES: usize = 10 * 1024 * 1024;

pub(crate) struct Mailbox {
    db: Connection,
    lane: String,
}

pub(crate) struct Offer<'a> {
    pub request_id: &'a str,
    pub lane: &'a str,
    pub sender: &'a str,
    pub role: Option<&'a str>,
    pub original_seat: &'a str,
    pub body: &'a [u8],
    pub admitted_at: i64,
    pub receipt_key: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Refused,
    AtCapacity,
    Unavailable,
    OutcomeUnknown,
}

impl From<rusqlite::Error> for Failure {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

/// This value exists only after reservation commit returned successfully. It is never persisted,
/// re-created on reopen or copied. Dropping it leaves the offer reserved and lookup-only.
pub(crate) struct Reservation {
    lane: String,
    request_id: String,
    attempt: String,
}

impl Mailbox {
    pub(crate) fn open(root: &Path) -> Result<Self, Failure> {
        let root = root.canonicalize().map_err(|_| Failure::Unavailable)?;
        let root_text = root.to_str().ok_or(Failure::Unavailable)?;
        let path = root.join(STORE_NAME);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(Failure::Unavailable),
        }
        let metadata = fs::symlink_metadata(&path).map_err(|_| Failure::Unavailable)?;
        if !metadata.is_file() {
            return Err(Failure::Unavailable);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.mode() & 0o077 != 0 {
                return Err(Failure::Unavailable);
            }
        }

        let mut db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(std::time::Duration::from_secs(1))?;
        db.pragma_update(None, "synchronous", "EXTRA")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version == 0 {
            let schema_rows: i64 =
                tx.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
            if schema_rows != 0 {
                return Err(Failure::Unavailable);
            }
            tx.execute_batch(
                "CREATE TABLE lane (singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                    lane_id TEXT NOT NULL, root TEXT NOT NULL);
                 CREATE TABLE offers (
                    request_id TEXT PRIMARY KEY NOT NULL,
                    client_item_id TEXT UNIQUE NOT NULL, receipt_hash TEXT UNIQUE NOT NULL,
                    sender TEXT NOT NULL, role TEXT, original_seat TEXT NOT NULL,
                    body BLOB NOT NULL, admitted_at INTEGER NOT NULL, since INTEGER NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('held', 'reserved', 'closed_unsent')),
                    reason TEXT NOT NULL, attempt TEXT);",
            )?;
            tx.execute(
                "INSERT INTO lane VALUES (1, ?1, ?2)",
                params![random_id()?, root_text],
            )?;
            tx.pragma_update(None, "user_version", STATUS_VERSION)?;
        }
        let lane = check_lane(&tx, &root)?;
        tx.commit().map_err(|_| Failure::OutcomeUnknown)?;
        Ok(Self { db, lane })
    }

    pub(crate) fn lane(&self) -> &str {
        &self.lane
    }

    pub(crate) fn admit(&mut self, offer: &Offer<'_>) -> Result<String, Failure> {
        if offer.lane != self.lane
            || offer.body.len() > MAX_ITEM_BYTES
            || [
                Some(offer.request_id),
                Some(offer.sender),
                Some(offer.original_seat),
                offer.role,
            ]
            .into_iter()
            .flatten()
            .any(|value| value.is_empty() || value.len() > 256)
            || offer.receipt_key.len() != 64
            || !offer
                .receipt_key
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(Failure::Refused);
        }
        let receipt_hash = cys::pack::sha256_hex(offer.receipt_key.as_bytes());
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = tx
            .query_row(
                "SELECT client_item_id, receipt_hash = ?2 AND sender = ?3 AND role IS ?4
                AND original_seat = ?5 AND body = ?6 FROM offers WHERE request_id = ?1",
                params![
                    offer.request_id,
                    receipt_hash,
                    offer.sender,
                    offer.role,
                    offer.original_seat,
                    offer.body
                ],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .optional()?;
        let item_id = match row {
            Some((item_id, true)) => item_id,
            Some((_, false)) => return Err(Failure::Refused),
            None => {
                let (count, bytes): (i64, i64) = tx.query_row(
                    "SELECT count(*), coalesce(sum(length(body)), 0) FROM offers",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                if count >= MAX_ROWS || bytes + offer.body.len() as i64 > MAX_BODY_BYTES {
                    return Err(Failure::AtCapacity);
                }
                let item_id = random_id()?;
                tx.execute(
                    "INSERT INTO offers VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, 'held', 'channel off', NULL)",
                    params![offer.request_id, item_id, receipt_hash, offer.sender, offer.role,
                        offer.original_seat, offer.body, offer.admitted_at],
                )?;
                item_id
            }
        };
        tx.commit().map_err(|_| Failure::OutcomeUnknown)?;
        Ok(item_id)
    }

    pub(crate) fn reserve(&mut self, request_id: &str, since: i64) -> Result<Reservation, Failure> {
        let attempt = random_id()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let updated = tx.execute(
            "UPDATE offers SET state = 'reserved', reason = 'outcome unknown', since = ?2, attempt = ?3
             WHERE request_id = ?1 AND state = 'held'",
            params![request_id, since, attempt],
        )?;
        if updated != 1 {
            return Err(Failure::Refused);
        }
        tx.commit().map_err(|_| Failure::OutcomeUnknown)?;
        Ok(Reservation {
            lane: self.lane.clone(),
            request_id: request_id.into(),
            attempt,
        })
    }

    /// The future writer must call this only after it has ruled out insertion and closed write authority.
    pub(crate) fn release_unused(
        &mut self,
        reservation: Reservation,
        since: i64,
    ) -> Result<(), Failure> {
        if reservation.lane != self.lane {
            return Err(Failure::Refused);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let updated = tx.execute(
            "UPDATE offers SET state = 'held', reason = 'channel off', since = ?3, attempt = NULL
             WHERE request_id = ?1 AND attempt = ?2 AND state = 'reserved'",
            params![reservation.request_id, reservation.attempt, since],
        )?;
        if updated != 1 {
            return Err(Failure::Refused);
        }
        tx.commit().map_err(|_| Failure::OutcomeUnknown)
    }

    pub(crate) fn close_unsent(&mut self, request_id: &str, since: i64) -> Result<(), Failure> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let updated = tx.execute(
            "UPDATE offers SET state = 'closed_unsent', reason = 'closed before offer', since = ?2
             WHERE request_id = ?1 AND state = 'held'",
            params![request_id, since],
        )?;
        if updated != 1 {
            return Err(Failure::Refused);
        }
        tx.commit().map_err(|_| Failure::OutcomeUnknown)
    }
}

fn random_id() -> Result<String, Failure> {
    crate::channels::random_token_hex().map_err(|_| Failure::Unavailable)
}
