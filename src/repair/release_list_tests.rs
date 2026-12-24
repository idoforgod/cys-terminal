//! The release list (A5808): at release time every repair in force on the machine that builds is explained, file by file:
//! `contained` (the release holds it), `local` (it belongs to that machine only) or `refused` (a person decided not to ship
//! it). A file that is none of these is UNEXPLAINED and the run fails. Test code only: nothing of it is in the product.
//!
//! The decisions stand in `scripts/repair-carry-0156.tsv`. The run of the release battery, on a COPY of the ledger:
//! `CYS_RELEASE_LEDGER=<copy of repairs/> cargo test --lib release_list -- --ignored --nocapture`

use std::collections::BTreeMap;
use std::path::Path;

use super::ledger::{self, ChangeKind};
use super::probation;
use super::types::TargetState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    Contained,
    Local,
    Refused,
    Unexplained,
}

#[derive(Debug)]
struct Row {
    id: String,
    rel: String,
    verdict: Verdict,
    reason: String,
}

/// One line of the table: repair, file, verdict, text the release file must hold (contained only, else `-`), reason.
struct Decision {
    verdict: Verdict,
    holds: String,
    reason: String,
}

type Table = BTreeMap<(String, String), Decision>;

fn table(text: &str) -> Result<Table, String> {
    let mut out = Table::new();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
        let wrong = |why: &str| format!("decision table, line {}: {why}", n + 1);
        let c: Vec<&str> = line.split('\t').collect();
        let [id, rel, verdict, holds, reason] = c[..] else {
            return Err(wrong("not five columns"));
        };
        let verdict = match verdict {
            "contained" => Verdict::Contained,
            "local" => Verdict::Local,
            "refused" => Verdict::Refused,
            _ => return Err(wrong("the verdict is none of contained, local, refused")),
        };
        if reason.trim().is_empty() || (verdict == Verdict::Contained) == (holds.trim().len() < 12) {
            return Err(wrong("no reason, or no text that proves a contained file"));
        }
        let d = Decision { verdict, holds: holds.into(), reason: reason.into() };
        if out.insert((id.into(), rel.into()), d).is_some() {
            return Err(wrong("a second decision for the same file"));
        }
    }
    Ok(out)
}

/// `end` = the state the repair left its file in; `None` = not a file (a hook line), or only the table is asked.
fn explain(id: &str, rel: &str, end: Option<&TargetState>, pack: &Path, decided: &Table) -> Result<(Verdict, String), String> {
    // a hook line is no path in the pack
    let shipped = if rel.starts_with("settings:") {
        TargetState::Absent
    } else {
        ledger::read_under_no_link(pack, rel).map_err(|e| format!("{id} {rel}: {e:?}"))?
    };
    let same = match (end, &shipped) {
        (Some(TargetState::File { sha256: a, .. }), TargetState::File { sha256: b, .. }) => a == b, // the mode is git's
        (Some(a), b) => a == b,
        (None, _) => false,
    };
    if same {
        return Ok((Verdict::Contained, "the release has the same content".into()));
    }
    let unexplained = |why: String| Ok((Verdict::Unexplained, why));
    let Some(d) = decided.get(&(id.to_string(), rel.to_string())) else {
        return if rel.starts_with("round/") && shipped == TargetState::Absent {
            Ok((Verdict::Local, "a department's own work folder, never part of a release".into()))
        } else {
            unexplained("no decision in the table, and the release has other content".into())
        };
    };
    match d.verdict {
        Verdict::Contained => {
            let text = std::fs::read_to_string(pack.join(rel)).map_err(|e| format!("{id} {rel}: {e}"))?;
            if !text.contains(&d.holds) {
                return unexplained(format!("the table says contained, but the release file does not hold: {}", d.holds));
            }
        }
        Verdict::Local if shipped != TargetState::Absent => {
            return unexplained("the table says local, but the release ships this file".into());
        }
        _ => {}
    }
    Ok((d.verdict, d.reason.clone()))
}

/// One row per file of every repair in force. `Err` = not measured (an unreadable ledger, record or file, nothing in force).
fn rows(ledger_dir: &Path, pack: &Path, decided: &Table) -> Result<Vec<Row>, String> {
    if !pack.is_dir() {
        return Err(format!("no pack at {}", pack.display()));
    }
    let mut out = Vec::new();
    for id in ledger::list_ids_checked_in(ledger_dir).map_err(|e| format!("{e:?}"))? {
        let rec = ledger::read_record_in(ledger_dir, &id)
            .map_err(|e| format!("{e:?}"))?
            .ok_or_else(|| format!("{} has no record", id.as_str()))?;
        if !probation::in_force(&rec) {
            continue;
        }
        for f in &rec.files {
            let end = (!matches!(f.kind, ChangeKind::HookUnregister { .. })).then_some(&f.post);
            let (verdict, reason) = explain(id.as_str(), &f.rel, end, pack, decided)?;
            out.push(Row { id: id.as_str().into(), rel: f.rel.clone(), verdict, reason });
        }
    }
    if out.is_empty() {
        return Err(format!("no repair in force under {}: wrong folder?", ledger_dir.display()));
    }
    Ok(out)
}

mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    const TABLE: &str = include_str!("../../scripts/repair-carry-0156.tsv");

    fn release_pack() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack")
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("cys-release-list-{tag}-{}", std::process::id()));
            for sub in ["repairs", "pack/bin"] {
                std::fs::create_dir_all(d.join(sub)).unwrap();
            }
            Scratch(d)
        }
        fn ship(&self, rel: &str, text: &str) {
            let p = self.0.join("pack").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        fn repair(&self, id: &str, state: &str, rel: &str, post: serde_json::Value, kind: serde_json::Value) {
            let d = self.0.join("repairs").join(id);
            std::fs::create_dir_all(&d).unwrap();
            let rec = json!({"schema": 1, "id": id, "created_at": 1.0, "trigger": "owner_order", "symptom": "s", "cause": "",
                "classification": "general", "files": [{"rel": rel, "kind": kind, "pre": "absent", "post": post}], "attempt": 1,
                "methods": [], "resubmits": [], "state": state, "intake_signatures": [], "owner_original": false,
                "origin_lane": "base", "committed": []});
            std::fs::write(d.join("record.json"), rec.to_string()).unwrap();
        }
        fn text(&self, id: &str, state: &str, rel: &str, text: &str) {
            self.repair(id, state, rel, json!({"file": {"sha256": crate::pack::sha256_hex(text.as_bytes()), "mode": 420}}), json!("edit"));
        }
        fn rows(&self, decided: &str) -> Result<Vec<Row>, String> {
            rows(&self.0.join("repairs"), &self.0.join("pack"), &table(decided).unwrap())
        }
        fn one(&self, decided: &str) -> (Verdict, String) {
            let r = self.rows(decided).unwrap();
            assert_eq!(r.len(), 1, "{r:?}");
            (r[0].verdict, r[0].reason.clone())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn release_list_a_repair_nobody_decided_about_is_unexplained() {
        let s = Scratch::new("nobody");
        s.ship("bin/a.py", "released\n");
        s.text("R-1", "in_use", "bin/a.py", "repaired\n");
        let (v, why) = s.one("");
        assert_eq!(v, Verdict::Unexplained, "{why}");
        assert!(why.contains("no decision"), "{why}");
        // the same for a repair on probation and for a hook line (its end state is no file)
        s.text("R-1", "probation", "bin/a.py", "repaired\n");
        assert_eq!(s.one("").0, Verdict::Unexplained);
        s.repair("R-1", "in_use", "settings:Stop:x.sh", json!("absent"), json!({"hook_unregister": {"event": "Stop", "script": "x.sh"}}));
        assert_eq!(s.one("").0, Verdict::Unexplained);
    }

    #[test]
    fn release_list_the_same_bytes_or_the_same_absence_are_contained() {
        let s = Scratch::new("same");
        s.ship("bin/a.py", "repaired\n");
        s.text("R-1", "in_use", "bin/a.py", "repaired\n");
        assert_eq!(s.one("").0, Verdict::Contained);
        s.repair("R-1", "in_use", "bin/gone.py", json!("absent"), json!("delete"));
        assert_eq!(s.one("").0, Verdict::Contained);
        s.ship("bin/gone.py", "still shipped\n");
        assert_eq!(s.one("").0, Verdict::Unexplained);
    }

    #[test]
    fn release_list_a_carried_repair_counts_only_while_its_line_is_there() {
        let s = Scratch::new("carried");
        s.text("R-1", "in_use", "bin/a.py", "house text\ndef the_cure():\n");
        let t = "R-1\tbin/a.py\tcontained\tdef the_cure():\tcarried without house words\n";
        s.ship("bin/a.py", "neutral text\ndef the_cure():\n");
        assert_eq!(s.one(t), (Verdict::Contained, "carried without house words".into()));
        s.ship("bin/a.py", "a later change took it out\n");
        let (v, why) = s.one(t);
        assert_eq!(v, Verdict::Unexplained);
        assert!(why.contains("def the_cure():"), "{why}");
    }

    #[test]
    fn release_list_local_means_the_release_has_no_such_file() {
        let s = Scratch::new("local");
        s.text("R-1", "in_use", "hooks/own.py", "own\n");
        let t = "R-1\thooks/own.py\tlocal\t-\ta tool of that machine\n";
        assert_eq!(s.one(t).0, Verdict::Local);
        s.ship("hooks/own.py", "shipped after all\n");
        assert_eq!(s.one(t).0, Verdict::Unexplained);
        // a department's work folder is never part of a release and needs no line of its own
        s.text("R-1", "in_use", "round/projects/p/x.md", "project\n");
        assert_eq!(s.one("").0, Verdict::Local);
        s.ship("round/projects/p/x.md", "shipped by mistake\n");
        assert_eq!(s.one("").0, Verdict::Unexplained);
    }

    #[test]
    fn release_list_refused_needs_a_reason_and_a_bad_table_is_refused_whole() {
        let s = Scratch::new("refused");
        s.ship("directives/r.md", "shipped rules\n");
        s.text("R-1", "in_use", "directives/r.md", "own rules\n");
        assert_eq!(s.one("R-1\tdirectives/r.md\trefused\t-\tnot approved as product text\n").0, Verdict::Refused);
        for bad in ["R-1\ta\trefused\t-\t \n", "R-1\ta\tcontained\t-\tw\n", "R-1\ta\tmaybe\t-\tw\n", "R-1\ta\tlocal\tw\n",
            "R-1\ta\tlocal\t-\tw\nR-1\ta\trefused\t-\tw\n"] {
            assert!(table(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn release_list_nothing_read_is_not_nothing_to_explain() {
        let s = Scratch::new("nothing");
        assert!(s.rows("").is_err(), "an empty ledger");
        s.text("R-1", "reverted", "bin/a.py", "x\n");
        assert!(s.rows("").is_err(), "no repair in force");
        s.text("R-2", "in_use", "bin/a.py", "x\n");
        assert_eq!(s.rows("").unwrap().len(), 1, "a repair that is not in force has no row");
        std::fs::write(s.0.join("repairs/R-2/record.json"), "{").unwrap();
        assert!(s.rows("").is_err(), "an unreadable record");
        std::fs::remove_file(s.0.join("repairs/R-2/record.json")).unwrap();
        assert!(s.rows("").is_err(), "a repair folder without its record");
    }

    /// Runs in every build: the decisions fit the pack that is about to ship, also without a ledger.
    #[test]
    fn release_list_the_table_fits_this_pack() {
        let decided = table(TABLE).unwrap();
        assert!(decided.len() >= 20, "only {} decisions read", decided.len());
        let wrong: Vec<String> = decided
            .keys()
            .map(|(id, rel)| (id, rel, explain(id, rel, None, &release_pack(), &decided).unwrap()))
            .filter(|(_, _, (v, _))| *v == Verdict::Unexplained)
            .map(|(id, rel, (_, why))| format!("{id} {rel}: {why}"))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    #[ignore = "the release battery runs it on a copy of the real ledger (CYS_RELEASE_LEDGER)"]
    fn release_list_every_repair_in_force_is_explained() {
        let ledger = std::env::var_os("CYS_RELEASE_LEDGER").expect("CYS_RELEASE_LEDGER = a copy of the repairs folder");
        let all = rows(Path::new(&ledger), &release_pack(), &table(TABLE).unwrap()).unwrap();
        for r in &all {
            println!("{}\t{}\t{:?}\t{}", r.id, r.rel, r.verdict, r.reason);
        }
        let n = |v| all.iter().filter(|r| r.verdict == v).count();
        let open = n(Verdict::Unexplained);
        println!("files {} contained {} local {} refused {} UNEXPLAINED {open}", all.len(), n(Verdict::Contained), n(Verdict::Local), n(Verdict::Refused));
        assert_eq!(open, 0, "repairs in force that nobody explained");
    }
}
