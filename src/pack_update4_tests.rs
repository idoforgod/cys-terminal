// UPDATE4-1 (CEO A6172; head 712, ruling on BO1): an update does not take a repair in force away. Included into `m11_tests` (its rig).

const OO: &str = "bin/javis_open_orders.py";

/// The three real files of R-50: 0.15.5's, the one R-50 left in the base pack, and 0.15.6's. Their hashes are those of the record and of the release.
fn r50() -> (String, String, String) {
    let base = include_str!("../tests/fixtures/update4/open_orders.0-15-5.txt").to_string();
    let patched = |p: &str| diffy::apply(&base, &diffy::Patch::from_str(p).expect("patch")).expect("applies");
    let ours = patched(include_str!("../tests/fixtures/update4/open_orders.r50.patch"));
    let theirs = patched(include_str!("../tests/fixtures/update4/open_orders.0-15-6.patch"));
    for (text, sha) in [(&base, "d4adab8b4063a73a"), (&ours, "13814790320f9511"), (&theirs, "43307daf3adcb9f3")] {
        assert!(content_hash(text).starts_with(sha), "fixture: not the real file {sha}");
    }
    (base, ours, theirs)
}

/// A pack of 0.15.5 in which repair `R-50` left `ours` in `rel`, updated to `theirs`.
fn update_over_a_repair(rig: &Rig, rel: &str, base: &str, ours: &str, theirs: &str, sources: UpdateSources) {
    rig.manifest(&[(rel, base)]);
    rig.pristine(rel, base);
    rig.write(rel, ours.as_bytes());
    rig.install(&[(rel, theirs)], false, &sources.with_repaired(rel, "R-50", &content_hash(ours)));
}

/// What the entry of a file says: (kind, the repair it names, reason).
fn says(rig: &Rig, rel: &str) -> (String, String, String) {
    let e = rig.entry(rel).unwrap_or_default();
    let t = |k: &str| e[k].as_str().unwrap_or("-").to_string();
    (t("kind"), t("repair"), t("reason"))
}

/// (a) with the real files: needed for the start, a clean join, its own check green. The joined file is live with both changes, the note says
/// so, the next update starts from 0.15.6, and R-50 still does its work: a torn last line is closed before the next one is written.
#[cfg(unix)]
#[test]
fn update4_r50_is_still_in_the_file_and_works_after_the_update() {
    let rig = Rig::new("u4r50");
    let (base, ours, theirs) = r50();
    assert!(boot_critical_rel(OO), "fixture: the file is needed for the start");
    update_over_a_repair(&rig, OO, &base, &ours, &theirs, UpdateSources::none());
    let live = rig.read(OO).expect("the file");
    let crate::merge3::Merge3Outcome::Clean(want) = crate::merge3::merge3(&base, &ours, &theirs) else { panic!("fixture: no clean join") };
    assert!(live == want, "the live file is {}", if live == theirs { "0.15.6's: the repair is lost" } else { "neither 0.15.6's nor the join" });
    assert_eq!(says(&rig, OO).0, "merged");
    assert_eq!(says(&rig, OO).1, "R-50", "the note does not name the repair");
    assert_eq!(rig.read(&format!("{PRISTINE_DIR}/{OO}")).as_deref(), Some(theirs.as_str()), "the next update joins from another original");
    let torn = rig.base.join("torn.jsonl");
    std::fs::write(&torn, "{\"cut\": 1").expect("torn");
    let run = "import importlib.util, sys\ns = importlib.util.spec_from_file_location('oo', sys.argv[1])\nm = importlib.util.module_from_spec(s)\ns.loader.exec_module(m)\nm._append_line(sys.argv[2], {'next': 2})\n";
    let py = crate::repair::replay::bundled_interpreter().expect("NOT MEASURED, no Python");
    let o = std::process::Command::new(py).args(["-I", "-B", "-c", run]).arg(rig.pack.join(OO)).arg(&torn).output().expect("run");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(&torn).expect("lines"), "{\"cut\": 1\n{\"next\": 2}\n", "the fix does not work");
    // the same version once more: nothing changes
    rig.install(&[(OO, &theirs)], false, &UpdateSources::none().with_repaired(OO, "R-50", &content_hash(&ours)));
    assert_eq!((rig.read(OO).as_deref(), says(&rig, OO).0.as_str()), (Some(want.as_str()), "merged"), "the second start took it back");
}

/// The next update (0.15.6 -> 0.15.7) starts from the joined file: that file is the repair's file again and is joined anew, so the repair is
/// not lost on the second update either.
#[cfg(unix)]
#[test]
fn update4_the_next_update_joins_the_joined_file_again() {
    let rig = Rig::new("u4next");
    let (base, ours, theirs) = r50();
    update_over_a_repair(&rig, OO, &base, &ours, &theirs, UpdateSources::none());
    let joined = rig.read(OO).expect("the file");
    assert!(joined != theirs, "the first update lost the repair");
    let line2 = "# -*- coding: utf-8 -*-\n";
    let next = theirs.replacen(line2, &format!("{line2}# 0.15.7\n"), 1);
    assert!(next != theirs, "fixture: 0.15.7 is 0.15.6");
    let crate::merge3::Merge3Outcome::Clean(want) = crate::merge3::merge3(&theirs, &joined, &next) else { panic!("fixture: no clean join") };
    rig.install(&[(OO, &next)], false, &UpdateSources::none().with_repaired(OO, "R-50", &content_hash(&ours)));
    let live = rig.read(OO).expect("the file");
    assert!(live == want, "the second update {}", if live == next { "lost the repair" } else { "wrote neither 0.15.7 nor the join" });
    assert_eq!((says(&rig, OO).0.as_str(), says(&rig, OO).1.as_str()), ("merged", "R-50"));
    assert_eq!(rig.read(&format!("{PRISTINE_DIR}/{OO}")).as_deref(), Some(next.as_str()), "the third update joins from another original");
}

/// (c) the head's case: the join is clean and parses, but the hook breaks in the repair path's own check (the new version renamed the function
/// the repair calls). 0.15.6's file is live, ours is kept, the note names the repair that was laid aside.
#[cfg(unix)]
#[test]
fn update4_a_clean_join_that_breaks_the_files_own_check_is_laid_aside() {
    let rig = Rig::new("u4breaks");
    let rel = "hooks/commit-memory-nudge.sh";
    // `set -e`: the call of the renamed function ends the joined hook with 127, which the hook replay counts as broken
    let body = |name: &str, extra: &str| format!("#!/bin/bash\nset -e\n{name}() {{ :; }}\n# one\n# two\n# three\n# four\n{extra}# five\n# six\n# seven\n{name} end\nexit 0\n");
    let (base, ours, theirs) = (body("note", ""), body("note", "note repaired\n"), body("remember", ""));
    let crate::merge3::Merge3Outcome::Clean(joined) = crate::merge3::merge3(&base, &ours, &theirs) else { panic!("fixture: no clean join") };
    assert!(joined.contains("note repaired") && joined.contains("remember()"), "fixture: {joined}");
    update_over_a_repair(&rig, rel, &base, &ours, &theirs, UpdateSources::none());
    assert_eq!(rig.read(rel).as_deref(), Some(theirs.as_str()), "not 0.15.6's file");
    assert_eq!(rig.read(&format!("{rel}.user")).as_deref(), Some(ours.as_str()), "the repaired file is not kept");
    let (kind, repair, reason) = says(&rig, rel);
    assert_eq!((kind.as_str(), repair.as_str()), ("vendor-first", "R-50"), "{reason}");
    assert!(reason.starts_with("join-check: "), "the note does not say why: {reason}");
}

/// (c) no clean join: the same line changed on both sides.
#[test]
fn update4_no_clean_join_lays_the_repair_aside_by_name() {
    let rig = Rig::new("u4clash");
    update_over_a_repair(&rig, OO, "A = 1\n", "A = 2\n", "A = 3\n", UpdateSources::none());
    assert_eq!((rig.read(OO).as_deref(), rig.read(&format!("{OO}.user")).as_deref()), (Some("A = 3\n"), Some("A = 2\n")));
    assert_eq!(says(&rig, OO), ("vendor-first".into(), "R-50".into(), "merge-conflict".into()));
}

/// Guards: BO1 stays for everything else. A start file changed by hand, and one changed again after its repair, are not joined.
#[test]
fn update4_only_the_exact_bytes_of_a_repair_are_joined() {
    let (base, theirs) = ("A = 1\nB = 1\nC = 1\nD = 1\nE = 1\n", "A = 9\nB = 1\nC = 1\nD = 1\nE = 1\n");
    for (tag, mine, repaired) in [("u4hand", "A = 1\nB = 1\nC = 1\nD = 1\nE = 5\n", None), ("u4again", "A = 1\nB = 1\nC = 1\nD = 1\nE = 6\n", Some("E = 5"))] {
        let rig = Rig::new(tag);
        rig.manifest(&[(OO, base)]);
        rig.pristine(OO, base);
        rig.write(OO, mine.as_bytes());
        let src = UpdateSources::none();
        rig.install(&[(OO, theirs)], false, &match repaired { Some(b) => src.with_repaired(OO, "R-50", &content_hash(b)), None => src });
        assert_eq!((rig.read(OO).as_deref(), says(&rig, OO).0.as_str(), says(&rig, OO).1.as_str()), (Some(theirs), "vendor-first", "-"), "{tag}");
    }
}

/// (b), a guard: a file the start does not need stays the repaired one when no clean join exists; 0.15.6's lies beside it.
#[test]
fn update4_a_repaired_file_the_start_does_not_need_stays_live() {
    let rig = Rig::new("u4keep");
    let rel = "skills/x/SKILL.md";
    update_over_a_repair(&rig, rel, "a\n", "ours\n", "theirs\n", UpdateSources::none());
    assert_eq!((rig.read(rel).as_deref(), rig.read(&format!("{rel}.new")).as_deref()), (Some("ours\n"), Some("theirs\n")));
    assert_eq!(says(&rig, rel).0, "user-kept");
}

/// The real update of this Mac: the shipped file carries R-50's lines itself (row 15). The join of 0.15.5, R-50's file and the
/// shipped file is the shipped file; it is live and the note says joined with R-50 — never laid aside.
#[cfg(unix)]
#[test]
fn update4_the_shipped_file_that_carries_the_repair_is_the_join() {
    let rig = Rig::new("u4shipped");
    let (base, ours, _) = r50();
    let shipped = include_str!("../cysjavis-pack/bin/javis_open_orders.py");
    assert!(shipped.contains("torn = os.read(fd, 1) != b\"\\n\""), "fixture: the shipped file lacks R-50's lines");
    update_over_a_repair(&rig, OO, &base, &ours, shipped, UpdateSources::none());
    assert_eq!(rig.read(OO).as_deref(), Some(shipped), "the live file is not the shipped one");
    assert_eq!((says(&rig, OO).0.as_str(), says(&rig, OO).1.as_str()), ("merged", "R-50"), "{:?}", says(&rig, OO));
}
