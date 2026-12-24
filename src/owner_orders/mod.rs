//! Dormant ledger core. No startup hook, public entry, client or lane discovery.
//! Only the tests provision lanes. A later broker supplies trusted bindings and
//! authorized operations. A request ID by itself conveys no permission.
mod root;
mod store;
#[cfg(test)]
mod tests;

use root::{Binding, Permit, D, W};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
enum Hold {
    Busy,
    Identity,
    Corrupt,
    Pending,
    Conflict,
    Limit,
    Unconfirmed,
    Io(std::io::ErrorKind),
}
type Result<T> = std::result::Result<T, Hold>;
impl From<std::io::Error> for Hold {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.kind())
    }
}
impl From<rusqlite::Error> for Hold {
    fn from(_: rusqlite::Error) -> Self {
        Self::Corrupt
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Request {
    id: String,
    text: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Receipt {
    seq: u64,
    oid: String,
    digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    input: Request,
    receipt: Receipt,
}
type View = Vec<Entry>;

fn encode(v: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| Hold::Corrupt)
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn head(binding: &Binding, view: &[Entry]) -> Result<String> {
    match view.last() {
        Some(e) => Ok(e.receipt.digest.clone()),
        None => Ok(hash(&encode(&("owner-orders-v1", binding))?)),
    }
}
fn next(binding: &Binding, view: &[Entry], input: Request) -> Result<Entry> {
    if input.id.is_empty() {
        return Err(Hold::Conflict);
    }
    let seq = view.len() as u64 + 1;
    let oid = format!("{}-{seq}", binding.generation);
    let digest = hash(&encode(&(head(binding, view)?, seq, &oid, &input))?);
    Ok(Entry {
        input,
        receipt: Receipt { seq, oid, digest },
    })
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Seal {
    image: String,
    seq: u64,
    head: String,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Prep {
    work: Entry,
    successor: String,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Witness {
    sealed: Seal,
    prep: Option<Prep>,
}

impl Witness {
    fn bytes(&self, b: &Binding) -> Result<Vec<u8>> {
        encode(&(self, hash(&encode(&(b, self))?)))
    }
    fn load(p: &Permit<'_>) -> Result<Self> {
        let bytes = p.read(W)?;
        let (w, _): (Self, String) = serde_json::from_slice(&bytes).map_err(|_| Hold::Corrupt)?;
        if bytes != w.bytes(p.binding)? {
            return Err(Hold::Corrupt);
        }
        Ok(w)
    }
    fn seal(b: &Binding, image: &[u8], view: &View) -> Result<Self> {
        Ok(Self {
            sealed: Seal {
                image: hash(image),
                seq: view.len() as u64,
                head: head(b, view)?,
            },
            prep: None,
        })
    }
}

// Process stops are injected only by the unit-test build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    Locked,
    Prepared,
    InTransaction,
    Armed,
    Installed,
    Verified,
    Sealed,
}
#[inline]
fn checkpoint(_cut: Cut) {
    #[cfg(test)]
    tests::checkpoint(_cut);
}

impl Binding {
    fn provision(path: &Path, lane: String, generation: u64) -> Result<Self> {
        let b = Self::enroll(path, lane, generation)?;
        let p = b.acquire()?;
        let image = store::initial(&b)?;
        p.publish(D, &image, None)?;
        let w = Witness::seal(&b, &image, &vec![])?;
        p.publish(W, &w.bytes(&b)?, None)?;
        p.checked(&w)?;
        drop(p);
        Ok(b)
    }

    fn snapshot(&self) -> Result<View> {
        let p = self.acquire()?;
        checkpoint(Cut::Locked);
        let w = Witness::load(&p)?;
        if w.prep.is_some() {
            return Err(Hold::Pending);
        }
        Ok(p.checked(&w)?.1)
    }

    fn apply(&self, input: Request) -> Result<Receipt> {
        self.apply_with_capacity(input, root::LIMIT)
    }

    fn apply_with_capacity(&self, input: Request, capacity: usize) -> Result<Receipt> {
        let p = self.acquire()?;
        checkpoint(Cut::Locked);
        let mut w = Witness::load(&p)?;
        if w.prep.is_some() {
            w = p.resolve(w)?;
        }
        let (image, view) = p.checked(&w)?;
        if let Some(e) = view.iter().find(|e| e.input.id == input.id) {
            return if e.input == input {
                Ok(e.receipt.clone())
            } else {
                Err(Hold::Conflict)
            };
        }
        let work = next(self, &view, input)?;
        let receipt = work.receipt.clone();
        let prior = w.bytes(self)?;
        // A retained operation must be publishable even at the size boundary.
        // Preview only on an isolated copy. No external effects or acknowledgments.
        let candidate = store::append(&image, &work, || {})?;
        if candidate.len() > capacity {
            return Err(Hold::Limit);
        }
        w.prep = Some(Prep {
            work,
            successor: hash(&candidate),
        });
        drop(candidate);
        p.publish(W, &w.bytes(self)?, Some(&prior))?;
        checkpoint(Cut::Prepared);
        p.resolve(w)?;
        Ok(receipt)
    }
}

impl Permit<'_> {
    fn unchanged(&self, image: &[u8], w: &Witness) -> Result<()> {
        if self.read(D)? != image || Witness::load(self)? != *w {
            return Err(Hold::Corrupt);
        }
        self.confirm().map_err(|_| Hold::Unconfirmed)
    }

    fn checked(&self, w: &Witness) -> Result<(Vec<u8>, View)> {
        let image = self.read(D)?;
        if hash(&image) != w.sealed.image {
            return Err(Hold::Corrupt);
        }
        let view = store::checked(self.binding, &image)?;
        if Witness::seal(self.binding, &image, &view)?.sealed != w.sealed {
            return Err(Hold::Corrupt);
        }
        self.unchanged(&image, w)?;
        Ok((image, view))
    }

    fn resolve(&self, w: Witness) -> Result<Witness> {
        let b = self.binding;
        let prep = w.prep.as_ref().ok_or(Hold::Corrupt)?;
        let image = self.read(D)?;
        let digest = hash(&image);
        if digest == w.sealed.image {
            let (_, view) = self.checked(&w)?;
            if next(b, &view, prep.work.input.clone())? != prep.work {
                return Err(Hold::Corrupt);
            }
            let candidate = store::append(&image, &prep.work, || checkpoint(Cut::InTransaction))?;
            if hash(&candidate) != prep.successor {
                return Err(Hold::Corrupt);
            }
            checkpoint(Cut::Armed);
            self.unchanged(&image, &w)?;
            self.publish(D, &candidate, Some(&image))?;
            checkpoint(Cut::Installed);
        } else if prep.successor != digest {
            return Err(Hold::Corrupt);
        }

        let installed = self.read(D)?;
        if prep.successor != hash(&installed) {
            return Err(Hold::Corrupt);
        }
        let view = store::checked(b, &installed)?;
        let (last, prefix) = view.split_last().ok_or(Hold::Corrupt)?;
        if last != &prep.work
            || prefix.len() as u64 != w.sealed.seq
            || head(b, prefix)? != w.sealed.head
        {
            return Err(Hold::Corrupt);
        }
        checkpoint(Cut::Verified);
        self.unchanged(&installed, &w)?;
        let sealed = Witness::seal(b, &installed, &view)?;
        self.publish(W, &sealed.bytes(b)?, Some(&w.bytes(b)?))?;
        checkpoint(Cut::Sealed);
        self.unchanged(&installed, &sealed)?;
        Ok(sealed)
    }
}
