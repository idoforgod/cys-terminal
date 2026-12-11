//! Read-only access to the dormant channel's retained status. This is kept independent of cysd RPC.
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::{io, path::Path};

pub const STORE_NAME: &str = "codex-channel-v1.sqlite";
pub const STATUS_VERSION: i64 = 1;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct RetainedStatus {
    pub request_id: String,
    pub client_item_id: String,
    pub role: Option<String>,
    pub original_seat: String,
    pub admitted_at: i64,
    pub since: i64,
    pub state: String,
    pub reason: String,
}

/// Only a holder of the opaque receipt key can select a row through this reader.
pub fn read_status(root: &Path, receipt_key: &str) -> Result<Option<RetainedStatus>, String> {
    if receipt_key.len() != 64 || !receipt_key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let path = root.join(STORE_NAME);
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(metadata) if metadata.is_file() => {}
        _ => return Err("retained status is unavailable".into()),
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db = Connection::open_with_flags(path, flags).map_err(|error| error.to_string())?;
    db.busy_timeout(std::time::Duration::from_millis(250))
        .map_err(|error| error.to_string())?;
    check_lane(&db, &root).map_err(|error| error.to_string())?;
    db.query_row(
        "SELECT request_id, client_item_id, role, original_seat, admitted_at, since, state, reason
         FROM offers WHERE receipt_hash = ?1",
        [crate::pack::sha256_hex(receipt_key.as_bytes())],
        |row| {
            Ok(RetainedStatus {
                request_id: row.get(0)?,
                client_item_id: row.get(1)?,
                role: row.get(2)?,
                original_seat: row.get(3)?,
                admitted_at: row.get(4)?,
                since: row.get(5)?,
                state: row.get(6)?,
                reason: row.get(7)?,
            })
        },
    )
    .optional()
    .map_err(|error| error.to_string())
}

pub fn check_lane(db: &Connection, root: &Path) -> rusqlite::Result<String> {
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != STATUS_VERSION {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let (lane_id, root_on_disk): (String, String) = db.query_row(
        "SELECT lane_id, root FROM lane WHERE singleton = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if root.to_str() != Some(root_on_disk.as_str()) {
        return Err(rusqlite::Error::InvalidPath(root.to_path_buf()));
    }
    Ok(lane_id)
}
