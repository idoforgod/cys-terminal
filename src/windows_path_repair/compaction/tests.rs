use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone)]
struct MemoryFiles {
    folders: BTreeSet<String>,
    files: BTreeMap<String, String>,
    fail_at: Option<(usize, bool)>,
    writes: usize,
}

impl MemoryFiles {
    fn gate(&mut self) -> io::Result<bool> {
        self.writes += 1;
        match self.fail_at {
            Some((at, false)) if at == self.writes => {
                Err(io::Error::other("interrupted before publication"))
            }
            Some((at, true)) if at == self.writes => Ok(true),
            _ => Ok(false),
        }
    }
}
impl ReceiptFiles for MemoryFiles {
    fn names(&self, dir: &str) -> io::Result<Vec<String>> {
        if !dir.is_empty() && !self.folders.contains(dir) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        Ok(self
            .files
            .keys()
            .chain(&self.folders)
            .filter_map(|key| key.strip_prefix(&prefix))
            .filter(|name| !name.is_empty() && !name.contains('/'))
            .map(str::to_owned)
            .collect())
    }
    fn read(&self, dir: &str, name: &str) -> io::Result<String> {
        self.files
            .get(&file_key(dir, name))
            .cloned()
            .ok_or(io::ErrorKind::NotFound.into())
    }
    fn mkdir(&mut self, dir: &str) -> io::Result<()> {
        let interrupted = self.gate()?;
        self.folders.insert(dir.into());
        if interrupted {
            return Err(io::Error::other("interrupted after mkdir"));
        }
        Ok(())
    }
    fn publish(&mut self, dir: &str, name: &str, body: &str) -> io::Result<()> {
        let staged = file_key(dir, &format!("{name}.staged.tmp"));
        for (bytes, step) in [
            ("", "create"),
            ("{", "partial write"),
            (body, "complete write"),
            (body, "file sync"),
            (body, "verification"),
        ] {
            let interrupted = self.gate()?;
            self.files.insert(staged.clone(), bytes.into());
            if interrupted {
                return Err(io::Error::other(format!("interrupted after {step}")));
            }
        }
        let interrupted = self.gate()?;
        let key = file_key(dir, name);
        if self.files.contains_key(&key) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let complete = self.files.remove(&staged).unwrap();
        self.files.insert(key, complete);
        if interrupted || self.gate()? {
            return Err(io::Error::other("interrupted after rename"));
        }
        Ok(())
    }
    fn nonce(&self) -> u64 {
        self.writes as u64 + 1
    }
}

fn file_key(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.into()
    } else {
        format!("{dir}/{name}")
    }
}

fn identity() -> Identity {
    Identity {
        sid: "S-fixture".into(),
        installation: "C:\\Fixture\\AppData\\Local\\cys".into(),
    }
}

fn original() -> Image {
    Some(RawPath::from_units(
        EXPAND_SZ,
        "; ; ".encode_utf16().chain([0]),
    ))
}

fn saved() -> Change {
    let before = original();
    Change {
        operation: Operation::Append,
        run: "fixture-append".into(),
        after: plan_append(&before, &[r"C:\Cys"]).unwrap(),
        before,
    }
}

fn old_file(files: &mut MemoryFiles, sequence: usize, event: Event) {
    let body = serde_json::to_string(&Record {
        schema: 1,
        sid: identity().sid,
        value: SUBJECT.into(),
        event,
    })
    .unwrap();
    files.files.insert(format!("{sequence:06}.json"), body);
}

fn legacy(cut: usize) -> MemoryFiles {
    let mut files = MemoryFiles::default();
    old_file(
        &mut files,
        1,
        Event::Bind {
            generation: "a".repeat(64),
        },
    );
    old_file(&mut files, 2, Event::Claim { run: saved().run });
    old_file(&mut files, 3, Event::Intent { change: saved() });
    old_file(&mut files, 4, Event::Applied);
    for n in 5..=cut {
        old_file(
            &mut files,
            n,
            Event::Claim {
                run: format!("prior-{n}"),
            },
        );
    }
    files
}

#[test]
fn windows_path_repair_numeric_ordinals_cross_the_legacy_digit_width() {
    assert_eq!(
        numeric_files(vec!["1000000.json".into(), "999999.json".into()], false)
            .unwrap()
            .iter()
            .map(|row| row.0)
            .collect::<Vec<_>>(),
        [999999, 1000000]
    );
    assert_eq!(
        numeric_files(
            vec![
                "0000000000000010.json".into(),
                "000000000000000f.json".into()
            ],
            true
        )
        .unwrap()
        .iter()
        .map(|row| row.0)
        .collect::<Vec<_>>(),
        [15, 16]
    );
}

#[test]
fn windows_path_repair_compacts_at_2046_and_keeps_archived_claims() {
    let mut files = legacy(2046);
    let mut journal = Journal::open(&files, identity()).unwrap();
    assert_eq!(journal.tail_count(), 2046);
    journal.compact(&mut files).unwrap();
    let mut opened = Journal::open(&files, identity()).unwrap();
    assert_eq!(opened.sequence, 2046);
    assert_eq!(opened.tail_count(), 0);
    assert!(opened.claimed(&files, "prior-2046").unwrap());
    assert_eq!(
        opened.ledger.undo_change("restore".into()).unwrap().after,
        original()
    );
    opened
        .record(&mut files, Event::Claim { run: "new".into() })
        .unwrap();
    let mut next = saved();
    next.run = "new".into();
    next.before = next.after.clone();
    next.after = plan_append(&next.before, &[r"C:\Second"]).unwrap();
    opened
        .record(
            &mut files,
            Event::Intent {
                change: next.clone(),
            },
        )
        .unwrap();
    opened.record(&mut files, Event::Applied).unwrap();
    let latest = Journal::open(&files, identity()).unwrap();
    let undo = latest.ledger.undo_change("restore".into()).unwrap();
    assert_eq!(undo.before, next.after);
    assert_eq!(undo.after, original());
    assert!(files.files.contains_key("000004.json"));
}

#[test]
fn windows_path_repair_compaction_failure_keeps_active_rebind_and_undo_available() {
    let mut files = legacy(2048);
    let mut journal = Journal::open(&files, identity()).unwrap();
    files.fail_at = Some((1, false));
    assert!(journal.compact(&mut files).is_err());
    journal
        .record(
            &mut files,
            Event::Rebind {
                from: "a".repeat(64),
                generation: "b".repeat(64),
            },
        )
        .unwrap();
    journal
        .record(
            &mut files,
            Event::Claim {
                run: "upgrade-noop".into(),
            },
        )
        .unwrap();
    let mut reopened = Journal::open(&files, identity()).unwrap();
    assert_eq!(
        reopened.ledger.generation.as_deref(),
        Some("b".repeat(64).as_str())
    );
    let undo = reopened.ledger.undo_change("undo".into()).unwrap();
    assert_eq!(undo.after, original());
    reopened
        .record(&mut files, Event::Claim { run: "undo".into() })
        .unwrap();
    reopened
        .record(&mut files, Event::Intent { change: undo })
        .unwrap();
    reopened.record(&mut files, Event::Applied).unwrap();
    assert!(Journal::open(&files, identity())
        .unwrap()
        .ledger
        .active
        .is_empty());
}

#[test]
fn windows_path_repair_reopens_each_compaction_publication_boundary() {
    let initial = legacy(2042);
    let mut complete = initial.clone();
    Journal::open(&complete, identity())
        .unwrap()
        .compact(&mut complete)
        .unwrap();
    for at in 1..=complete.writes {
        for after in [false, true] {
            let mut files = initial.clone();
            files.fail_at = Some((at, after));
            let mut journal = Journal::open(&files, identity()).unwrap();
            let _ = journal.compact(&mut files);
            let opened = Journal::open(&files, identity()).unwrap();
            let undo = opened.ledger.undo_change("restore".into()).unwrap();
            assert_eq!((undo.before, undo.after), (saved().after, original()));
            assert!(opened.claimed(&files, "prior-2042").unwrap());
            assert_eq!(opened.sequence, 2042);
        }
    }
}

#[test]
fn windows_path_repair_rejects_wrong_subject_or_populated_orphan_tail() {
    let mut files = legacy(2042);
    Journal::open(&files, identity())
        .unwrap()
        .compact(&mut files)
        .unwrap();
    let mut other = identity();
    other.installation.push_str("-other");
    assert!(Journal::open(&files, other).is_err());
    files.folders.insert("v2/tails/ffffffffffffffff".into());
    files.files.insert(
        "v2/tails/ffffffffffffffff/0000000000000800.json".into(),
        "foreign".into(),
    );
    assert!(Journal::open(&files, identity()).is_err());
}

#[test]
fn windows_path_repair_rebinds_at_2042_and_undoes_from_the_checkpoint() {
    let mut files = legacy(2042);
    let mut journal = Journal::open(&files, identity()).unwrap();
    journal
        .record(
            &mut files,
            Event::Rebind {
                from: "a".repeat(64),
                generation: "b".repeat(64),
            },
        )
        .unwrap();
    journal
        .record(
            &mut files,
            Event::Claim {
                run: "verified-upgrade-noop".into(),
            },
        )
        .unwrap();
    assert_eq!(journal.sequence, 2044);
    journal.compact(&mut files).unwrap();
    let mut journal = Journal::open(&files, identity()).unwrap();
    assert!(journal.claimed(&files, "verified-upgrade-noop").unwrap());
    assert_eq!(
        journal.ledger.generation.as_deref(),
        Some("b".repeat(64).as_str())
    );
    assert!(journal
        .record(
            &mut files,
            Event::Rebind {
                from: "b".repeat(64),
                generation: "a".repeat(64),
            }
        )
        .is_err());
    let undo = journal.ledger.undo_change("undo-b".into()).unwrap();
    let mut registry = TestPath(undo.before.clone());
    journal
        .record(
            &mut files,
            Event::Claim {
                run: undo.run.clone(),
            },
        )
        .unwrap();
    journal
        .record(
            &mut files,
            Event::Intent {
                change: undo.clone(),
            },
        )
        .unwrap();
    assert_eq!(
        compare_write(&mut registry, &undo.before, &undo.after),
        WriteResult::Verified
    );
    journal.record(&mut files, Event::Applied).unwrap();
    assert_eq!(registry.0, original());

    journal.compact(&mut files).unwrap();
    let reopened = Journal::open(&files, identity()).unwrap();
    assert!(reopened.ledger.active.is_empty());
    assert!(reopened.claimed(&files, "prior-2042").unwrap());
    assert!(reopened.claimed(&files, "undo-b").unwrap());
}

struct TestPath(Image);
impl Registry for TestPath {
    fn read(&mut self) -> io::Result<Image> {
        Ok(self.0.clone())
    }
    fn write(&mut self, value: &Image) -> io::Result<()> {
        self.0 = value.clone();
        Ok(())
    }
}
