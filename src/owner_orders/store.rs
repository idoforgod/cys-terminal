//! SQLite sees only memory. Even journal and temp files cannot reopen a
//! pathname. The rooted publication of the committed image is the durable D cut.
use super::{encode, head, next, root::LIMIT, Binding, Entry, Hold, Request, Result, View};
use rusqlite::{ffi, params, Connection};

fn memory() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;")?;
    Ok(db)
}

// The bundled ABI provides these two operations without adding a dependency
// feature. Never pass SQLite a borrowed allocation it might free or resize.
pub(super) fn open(bytes: &[u8]) -> Result<Connection> {
    if bytes.len() > LIMIT
        || !bytes.starts_with(b"SQLite format 3\0")
        || bytes.get(18..20) != Some(&[1, 1])
    {
        return Err(Hold::Corrupt);
    }
    let db = memory()?;
    let n = bytes.len() as i64;
    // SAFETY: bounded copy to a fresh SQLite allocation. FREEONCLOSE transfers
    // ownership even on deserialize failure. No live statement or other user.
    unsafe {
        let raw = ffi::sqlite3_malloc64(n as u64).cast::<u8>();
        if raw.is_null() {
            return Err(Hold::Limit);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), raw, bytes.len());
        let rc = ffi::sqlite3_deserialize(
            db.handle(),
            c"main".as_ptr(),
            raw,
            n,
            n,
            ffi::SQLITE_DESERIALIZE_FREEONCLOSE | ffi::SQLITE_DESERIALIZE_RESIZEABLE,
        );
        if rc != ffi::SQLITE_OK {
            return Err(Hold::Corrupt);
        }
    }
    db.execute_batch("PRAGMA journal_mode=MEMORY;")?;
    Ok(db)
}

pub(super) fn image(db: &Connection) -> Result<Vec<u8>> {
    let mut n = 0;
    // SAFETY: flags zero gives a separate SQLite-owned allocation. Copy
    // the reported extent before freeing it once with the matching allocator.
    unsafe {
        let raw = ffi::sqlite3_serialize(db.handle(), c"main".as_ptr(), &mut n, 0);
        if raw.is_null() {
            return Err(Hold::Limit);
        }
        let result = if (1..=LIMIT as i64).contains(&n) {
            Ok(std::slice::from_raw_parts(raw, n as usize).to_vec())
        } else {
            Err(Hold::Limit)
        };
        ffi::sqlite3_free(raw.cast());
        result
    }
}

pub(super) fn initial(b: &Binding) -> Result<Vec<u8>> {
    let db = memory()?;
    db.execute_batch("
        CREATE TABLE cursor (binding BLOB PRIMARY KEY, position INTEGER, head TEXT) STRICT;
        CREATE TABLE inputs (seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, body TEXT NOT NULL) STRICT;
        CREATE TABLE events (seq INTEGER PRIMARY KEY, oid TEXT UNIQUE NOT NULL, digest TEXT NOT NULL) STRICT;
        CREATE TABLE audit (seq INTEGER PRIMARY KEY, request TEXT NOT NULL, digest TEXT NOT NULL) STRICT;
        CREATE TABLE orders (oid TEXT PRIMARY KEY, seq INTEGER UNIQUE, body TEXT NOT NULL) STRICT;
        CREATE TABLE receipts (seq INTEGER PRIMARY KEY, value BLOB NOT NULL) STRICT;")?;
    db.execute(
        "INSERT INTO cursor VALUES (?, 0, ?)",
        params![encode(b)?, head(b, &[])?],
    )?;
    image(&db)
}

pub(super) fn append(bytes: &[u8], work: &Entry, during: impl FnOnce()) -> Result<Vec<u8>> {
    let mut db = open(bytes)?;
    let tx = db.transaction()?;
    let (i, r) = (&work.input, &work.receipt);
    tx.execute(
        "INSERT INTO inputs VALUES (?, ?, ?)",
        params![r.seq, i.id, i.text],
    )?;
    tx.execute(
        "INSERT INTO events VALUES (?, ?, ?)",
        params![r.seq, r.oid, r.digest],
    )?;
    during();
    tx.execute(
        "INSERT INTO audit VALUES (?, ?, ?)",
        params![r.seq, i.id, r.digest],
    )?;
    tx.execute(
        "INSERT INTO orders VALUES (?, ?, ?)",
        params![r.oid, r.seq, i.text],
    )?;
    tx.execute(
        "INSERT INTO receipts VALUES (?, ?)",
        params![r.seq, encode(r)?],
    )?;
    if tx.execute(
        "UPDATE cursor SET position=?,head=? WHERE position=?",
        params![r.seq, r.digest, r.seq - 1],
    )? != 1
    {
        return Err(Hold::Corrupt);
    }
    tx.commit()?;
    image(&db)
}

pub(super) fn checked(b: &Binding, bytes: &[u8]) -> Result<View> {
    let db = open(bytes)?;
    let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err(Hold::Corrupt);
    }
    let mut stmt = db.prepare(
        "
        SELECT i.seq,i.id,i.body,e.oid,e.digest,r.value
        FROM inputs i JOIN events e USING(seq)
        JOIN audit a USING(seq) JOIN orders o USING(seq) JOIN receipts r USING(seq)
        WHERE a.request=i.id AND a.digest=e.digest AND o.oid=e.oid AND o.body=i.body
        ORDER BY i.seq",
    )?;
    let mut rows = stmt.query([])?;
    let mut view = vec![];
    while let Some(row) = rows.next()? {
        let input = Request {
            id: row.get(1)?,
            text: row.get(2)?,
        };
        let e = next(b, &view, input)?;
        let r = &e.receipt;
        if row.get::<_, u64>(0)? != r.seq
            || row.get::<_, String>(3)? != r.oid
            || row.get::<_, String>(4)? != r.digest
            || row.get::<_, Vec<u8>>(5)? != encode(r)?
        {
            return Err(Hold::Corrupt);
        }
        view.push(e);
    }
    // A successful join alone can silently omit an incomplete transition.
    for table in ["inputs", "events", "audit", "orders", "receipts", "cursor"] {
        let expected = if table == "cursor" { 1 } else { view.len() };
        let count: usize =
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        if count != expected {
            return Err(Hold::Corrupt);
        }
    }
    let valid: bool = db.query_row(
        "SELECT binding=? AND position=? AND head=? FROM cursor",
        params![encode(b)?, view.len(), head(b, &view)?],
        |r| r.get(0),
    )?;
    if !valid {
        return Err(Hold::Corrupt);
    }
    Ok(view)
}
