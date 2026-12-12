use super::*;

fn raw(kind: u32, text: &str) -> RawPath {
    RawPath::from_units(kind, text.encode_utf16().chain([0]))
}

#[test]
fn path_append_preserves_raw_prefix_and_type() {
    for kind in [SZ, EXPAND_SZ] {
        for prior in [";", " ; ; ", "C:\\Some Folder ", "C:\\A;C:\\A", ""] {
            let original = raw(kind, prior);
            let plan = plan_append(&Some(original.clone()), &[r"C:\Cys"])
                .unwrap()
                .unwrap();
            assert_eq!(plan.kind, kind);
            assert!(plan
                .bytes
                .starts_with(&original.bytes[..original.bytes.len() - 2]));
            assert_eq!(
                plan.text().unwrap(),
                format!(
                    "{prior}{}C:\\Cys",
                    if prior.is_empty() || prior.ends_with(';') {
                        ""
                    } else {
                        ";"
                    }
                )
            );
        }
    }
    assert_eq!(plan_append(&None, &[r"C:\Cys"]).unwrap().unwrap().kind, SZ);
    for prior in [r"c:\cys\", r"C:\A;C:\Cys;C:\Cys"] {
        assert_eq!(
            plan_append(&Some(raw(SZ, prior)), &[r"C:\Cys"]).unwrap(),
            None
        );
    }
}

#[test]
fn repair_refuses_malformed_raw_path() {
    for original in [
        RawPath::from_units(SZ, [0xd800, 0]),
        RawPath::from_units(EXPAND_SZ, [0xdc00, 0]),
        RawPath::from_units(SZ, [65]),
        RawPath::from_units(SZ, [65, 0, 0]),
        RawPath {
            kind: SZ,
            bytes: vec![65, 0, 0],
        },
        RawPath {
            kind: SZ,
            bytes: vec![],
        },
        raw(7, "x"),
    ] {
        assert_eq!(
            plan_append(&Some(original), &[r"C:\Cys"]),
            Err(Problem::Malformed)
        );
    }
    assert!(plan_append(&Some(raw(SZ, "🐈")), &[r"C:\Cys"])
        .unwrap()
        .is_some());
}

#[test]
fn path_limits_count_utf16_units_with_nul() {
    let tail = r"C:\Cys";
    let prior = format!("{}🐈", "a".repeat(POLICY_LIMIT - tail.len() - 4));
    let at = plan_append(&Some(raw(SZ, &prior)), &[tail])
        .unwrap()
        .unwrap();
    assert_eq!(at.bytes.len() / 2, POLICY_LIMIT);
    assert_eq!(
        plan_append(&Some(raw(SZ, &(prior + "a"))), &[tail]),
        Err(Problem::PolicyLimit)
    );
    for n in [ABSOLUTE_LIMIT - 1, ABSOLUTE_LIMIT, ABSOLUTE_LIMIT + 1] {
        assert_eq!(
            plan_append(&Some(raw(SZ, &"a".repeat(n - 1))), &[tail]),
            Err(Problem::SizeLimit)
        );
    }
}

struct Fixture {
    value: Image,
    setters: usize,
    on_set: Option<Image>,
    after_set: Option<Image>,
    unreadable: bool,
}
impl Fixture {
    fn new(value: Image) -> Self {
        Self {
            value,
            setters: 0,
            on_set: None,
            after_set: None,
            unreadable: false,
        }
    }
}
impl Registry for Fixture {
    fn read(&mut self) -> std::io::Result<Image> {
        if self.unreadable {
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        }
        Ok(self.value.clone())
    }
    fn write(&mut self, value: &Image) -> std::io::Result<()> {
        if let Some(interleaved) = self.on_set.take() {
            self.value = interleaved;
        }
        self.setters += 1;
        self.value = value.clone();
        if let Some(interleaved) = self.after_set.take() {
            self.value = interleaved;
        }
        Ok(())
    }
}

#[test]
fn repair_refuses_drift_after_backup() {
    let old = Some(raw(SZ, "old"));
    let new = Some(raw(SZ, "old;new"));
    for drift in [
        None,
        Some(raw(EXPAND_SZ, "old")),
        Some(raw(SZ, "old;vendor")),
    ] {
        let mut registry = Fixture::new(drift.clone());
        assert_eq!(compare_write(&mut registry, &old, &new), WriteResult::Drift);
        assert_eq!((registry.value, registry.setters), (drift, 0));
    }
}

#[test]
fn windows_repair_refuses_unreadable_path_without_launching_shell() {
    let mut registry = Fixture::new(None);
    registry.unreadable = true;
    assert_eq!(
        compare_write(&mut registry, &None, &Some(raw(SZ, "new"))),
        WriteResult::Unreadable
    );
    assert_eq!(registry.setters, 0);
}

#[test]
fn late_external_write_is_an_open_race() {
    let original = Some(raw(SZ, "old"));
    let mut registry = Fixture::new(original.clone());
    registry.on_set = Some(Some(raw(SZ, "old;vendor")));
    let new = Some(raw(SZ, "old;new"));
    assert_eq!(
        compare_write(&mut registry, &original, &new),
        WriteResult::Verified
    );
    assert_eq!(registry.value, new);
}

#[test]
fn post_set_drift_is_never_rolled_back() {
    let original = Some(raw(SZ, "old"));
    let mut registry = Fixture::new(original.clone());
    let external = Some(raw(SZ, "old;new;vendor"));
    registry.after_set = Some(external.clone());
    assert_eq!(
        compare_write(&mut registry, &original, &Some(raw(SZ, "old;new"))),
        WriteResult::Unknown
    );
    assert_eq!((registry.value, registry.setters), (external, 1));
}

#[test]
fn windows_path_undo_restores_exact_preimage() {
    for original in [
        None,
        Some(raw(EXPAND_SZ, "; %USERPROFILE%\\tools ;")),
        Some(raw(SZ, "")),
    ] {
        let staged = plan_append(&original, &[r"C:\Cys"]).unwrap();
        let mut registry = Fixture::new(original.clone());
        assert_eq!(
            compare_write(&mut registry, &original, &staged),
            WriteResult::Verified
        );
        assert_eq!(
            compare_write(&mut registry, &staged, &original),
            WriteResult::Verified
        );
        assert_eq!((registry.value, registry.setters), (original, 2));
    }
}

#[test]
fn vendor_type_correction_preserves_raw_bytes() {
    let before = Some(raw(EXPAND_SZ, "%USERPROFILE%\\tools"));
    let vendor = Some(raw(SZ, "changed;%USERPROFILE%\\tools;"));
    let fixed = plan_type_correction(&before, &vendor).unwrap().unwrap();
    assert_eq!(fixed.kind, EXPAND_SZ);
    assert_eq!(fixed.bytes, vendor.unwrap().bytes);
    assert_eq!(
        plan_type_correction(&before, &Some(RawPath::from_units(SZ, [0xd800, 0]))),
        Err(Problem::Malformed)
    );
}

fn bind(ledger: &mut Ledger, run: &str) {
    ledger.record(Event::Claim { run: run.into() }).unwrap();
}

#[test]
fn receipt_requires_claim_and_pending_receipt_blocks_new_claims() {
    let mut ledger = Ledger::default();
    let change = Change {
        run: "install".into(),
        operation: Operation::Append,
        before: None,
        after: Some(raw(SZ, r"C:\Cys")),
    };
    assert!(ledger
        .record(Event::Intent {
            change: change.clone()
        })
        .is_err());
    bind(&mut ledger, "install");
    ledger.record(Event::Intent { change }).unwrap();
    assert!(ledger
        .record(Event::Claim {
            run: "second".into()
        })
        .is_err());
    ledger.record(Event::Applied).unwrap();
    assert!(ledger
        .record(Event::Claim {
            run: "install".into()
        })
        .is_err());
}

#[test]
fn receipt_undo_chain_keeps_exact_earliest_preimage() {
    let mut ledger = Ledger::default();
    let original = Some(raw(EXPAND_SZ, "; ; "));
    let first = plan_append(&original, &[r"C:\Cys"]).unwrap();
    let second = plan_append(&first, &[r"C:\Agent"]).unwrap();

    bind(&mut ledger, "one");
    ledger
        .record(Event::Intent {
            change: Change {
                run: "one".into(),
                operation: Operation::Append,
                before: original.clone(),
                after: first.clone(),
            },
        })
        .unwrap();
    ledger.record(Event::Applied).unwrap();
    bind(&mut ledger, "two");
    let broken = Change {
        run: "two".into(),
        operation: Operation::Append,
        before: original.clone(),
        after: second.clone(),
    };
    assert!(ledger.record(Event::Intent { change: broken }).is_err());
    ledger
        .record(Event::Intent {
            change: Change {
                run: "two".into(),
                operation: Operation::Append,
                before: first,
                after: second.clone(),
            },
        })
        .unwrap();
    ledger.record(Event::Applied).unwrap();

    bind(&mut ledger, "undo");
    let undo = ledger.undo_change("undo".into()).unwrap();
    assert_eq!(
        (undo.before.clone(), undo.after.clone()),
        (second, original)
    );
    ledger.record(Event::Intent { change: undo }).unwrap();
    ledger.record(Event::Applied).unwrap();
    assert!(ledger.undo_change("again".into()).is_none());
    assert!(ledger.record(Event::Claim { run: "one".into() }).is_err());
}

#[test]
fn legacy_receipt_prefix_cannot_hide_a_complete_invalid_record() {
    let sid = "fixture-user";
    let known = |event| {
        serde_json::to_string(&Record {
            schema: 1,
            sid: sid.into(),
            value: SUBJECT.into(),
            event,
        })
        .unwrap()
    };
    let committed = known(Event::Applied);
    for length in 0..committed.len() {
        assert!(
            receipt_event(&committed[..length], sid).unwrap().is_none(),
            "truncated terminal receipt at byte {length}"
        );
    }
    assert!(matches!(
        receipt_event(&committed, sid).unwrap(),
        Some(Event::Applied)
    ));
    assert!(receipt_event(&committed, "other-user").is_err());
    assert!(receipt_event("{}", sid).is_err());
    assert!(receipt_event(&format!("{committed}junk"), sid).is_err());
}

#[test]
fn legacy_partial_completion_preserves_the_pending_preimage() {
    let sid = "fixture-user";
    let before = Some(raw(EXPAND_SZ, "; ; "));
    let after = plan_append(&before, &[r"C:\Cys"]).unwrap();
    let run = "install".to_owned();
    let change = Change {
        operation: Operation::Append,
        run: run.clone(),
        before: before.clone(),
        after: after.clone(),
    };
    let mut ledger = Ledger::default();
    ledger.record(Event::Claim { run }).unwrap();
    ledger.record(Event::Intent { change }).unwrap();
    assert!(receipt_event(r#"{"schema":1,"sid":"fixture-user","#, sid)
        .unwrap()
        .is_none());
    assert_eq!(ledger.pending.as_ref().unwrap().after, after);

    ledger.record(Event::Applied).unwrap();
    assert!(receipt_event("", sid).unwrap().is_none());
    let undo = ledger.undo_change("undo".into()).unwrap();
    assert_eq!(undo.before, after);
    assert_eq!(undo.after, before);
}

#[test]
fn windows_path_repair_guard_refuses_a_superseded_generation_at_checked_write() {
    let current = Some(raw(EXPAND_SZ, "old;C:\\Cys"));
    let mut registry = Fixture::new(current.clone());
    let retired = compare_authorized_write(&mut registry, &current, &None, || {
        Err::<(), _>(std::io::Error::other("installation changed"))
    });
    assert_eq!(retired, WriteResult::Unauthorized);
    assert_eq!(
        (registry.value.clone(), registry.setters),
        (current.clone(), 0)
    );
    assert_eq!(
        compare_authorized_write(&mut registry, &current, &None, || Ok(())),
        WriteResult::Verified
    );
    assert_eq!((registry.value, registry.setters), (None, 1));
}

#[test]
fn windows_path_repair_only_restores_a_kind_that_matches_the_active_postimage() {
    let before = Some(raw(EXPAND_SZ, "old"));
    let after = plan_append(&before, &[r"C:\Cys"]).unwrap();
    let active = Change {
        operation: Operation::Append,
        run: "active".into(),
        before,
        after: after.clone(),
    };
    let observed = Some(raw(SZ, "old;C:\\Cys"));
    let correction = plan_type_correction(&after, &observed).unwrap().unwrap();
    assert_eq!(
        active_type_restoration(Some(&active), &correction),
        Ok(true)
    );
    assert_eq!(active_type_restoration(None, &correction), Ok(false));
    for incompatible in [raw(EXPAND_SZ, "old;other"), raw(SZ, "old;C:\\Cys")] {
        assert!(active_type_restoration(Some(&active), &incompatible).is_err());
    }
}
