//! Planted losses. A plain install or update puts nothing back (asserted here and in living_rules/update_tests.rs).
use super::*;
use crate::living_rules::is_rule;
use crate::repair::tombstones::{Tombstone, TombstoneKind};
use std::fs;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SOUL: &str = "soul.md";
const WORKER: &str = "directives/WORKER_DIRECTIVE.md";
const NEW_RULE: &str = "directives/ABSOLUTE_RULES.md";
const AGENTS: &str = "agents.json";

fn scratch(case: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let pack = std::env::temp_dir().join(format!("whole-{case}-{}-{nanos}", std::process::id())).join("pack");
    fs::create_dir_all(pack.parent().unwrap()).unwrap();
    pack
}

fn with_env<T>(pack: &Path, f: impl FnOnce() -> T) -> T {
    let base = pack.parent().unwrap();
    let _pack = EnvGuard::set(ENV_PACK_DIR, pack);
    let _config = EnvGuard::set(ENV_CONFIG_DIR, base.join("claude"));
    let _captures = EnvGuard::set("CYS_PACK_CAPTURES_DIR", base.join("captures"));
    let _local = EnvGuard::remove("CYS_LOCAL_DIR");
    f()
}

fn init_pack(pack: &Path) -> Result<(usize, usize), String> {
    seam::take_back();
    with_env(pack, || install_staged(false, None, false))
}

fn shipped(rel: &str) -> &'static str {
    PACK_ALL.iter().find(|(p, _)| *p == rel).unwrap().1
}

fn text(pack: &Path, rel: &str) -> String {
    fs::read_to_string(pack.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Ordinary shipped files: owned by the system, on no list.
fn ordinary() -> Vec<&'static str> {
    let v: Vec<&str> = PACK_ALL
        .iter()
        .filter(|(rel, content)| {
            rel.starts_with("bin/")
                && !content.is_empty()
                && ownership_scoped(rel, PackScope::Base) == Ownership::System
                && !system_locked(rel)
                && !listed_in_compiled_lists(rel)
        })
        .map(|(rel, _)| *rel)
        .collect();
    assert!(v.len() > 10, "premise: ordinary files ({})", v.len());
    v
}

/// Files the seats need to start: on the boot list, owned by the system.
fn boot_files() -> Vec<&'static str> {
    let v: Vec<&str> = PACK_ALL
        .iter()
        .filter(|(rel, _)| {
            rel.starts_with("bin/")
                && ownership_scoped(rel, PackScope::Base) == Ownership::System
                && !system_locked(rel)
                && listed_in_compiled_lists(rel)
        })
        .map(|(rel, _)| *rel)
        .collect();
    assert!(v.len() > 1, "premise: boot files ({})", v.len());
    v
}

fn older(pack: &Path) {
    fs::write(pack.join(PACK_VERSION_FILE), "0.15.1").unwrap();
}

/// An unedited file as an older release shipped it, with its install record: the update rewrites it.
fn older_vendor_file(pack: &Path, rel: &str) -> String {
    let old = format!("# the older release's text of {rel}\n");
    let path = pack.join(INSTALL_MANIFEST);
    let mut record: BTreeMap<String, String> = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    record.insert(rel.into(), content_hash(&old));
    fs::write(&path, serde_json::to_string(&record).unwrap()).unwrap();
    fs::write(pack.join(rel), &old).unwrap();
    fs::write(pack.join(PRISTINE_DIR).join(rel), &old).unwrap();
    old
}

fn all_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut open = vec![root.to_owned()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[test]
fn a_planted_loss_is_put_back_and_counted_rule_files_first() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("planted");
    init_pack(&pack).unwrap();
    assert_eq!(seam::take_back(), Some(vec![]), "a first install loses nothing");
    let files = ordinary();
    let (gone, edited) = (files[0], files[files.len() - 1]);
    let (kept, replaced) = (boot_files()[0], boot_files()[1]);
    let own: Vec<(&str, String)> = [SOUL, edited, kept]
        .into_iter()
        .map(|rel| (rel, format!("{}\n# my own line\n", shipped(rel))))
        .chain([(AGENTS, "{\"mine\": true}\n".to_string())])
        .collect();
    for (rel, body) in &own {
        fs::write(pack.join(rel), body).unwrap();
    }
    older(&pack);
    init_pack(&pack).unwrap();
    assert_eq!(seam::take_back(), Some(vec![]), "a plain update loses nothing");

    // An edited boot file that the new release changed: the installer puts the shipped one there, the edit beside it.
    let edit = format!("{}# my own line\n", older_vendor_file(&pack, replaced));
    fs::write(pack.join(replaced), &edit).unwrap();
    older(&pack);
    seam::plant(move |pack| {
        for rel in [gone, edited, kept, replaced, AGENTS, WORKER, SOUL] {
            fs::remove_file(pack.join(rel)).unwrap();
        }
    });
    init_pack(&pack).expect("the losses are made good");
    for (rel, body) in &own {
        assert_eq!(&text(&pack, rel), body, "{rel}: the user's text, byte for byte");
    }
    for rel in [gone, replaced, WORKER] {
        assert_eq!(text(&pack, rel), shipped(rel), "{rel}: as shipped");
    }
    assert_eq!(text(&pack, &format!("{replaced}.user")), edit, "the edit stands beside it");
    let back = seam::take_back().expect("the check ran");
    assert!(back.len() == 7 && is_rule(&back[0]) && is_rule(&back[1]), "seven files, the two rule files first: {back:?}");
    assert_eq!(text(&pack, PACK_VERSION_FILE).trim(), VERSION);
    assert!(told(&back).starts_with("팩 검사: 되돌려 놓은 파일 7개: "), "{}", told(&back));
}

#[test]
fn an_empty_rule_file_is_filled_and_a_list_the_user_emptied_is_not() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("empty");
    init_pack(&pack).unwrap();
    fs::write(pack.join(WORKER), "").unwrap();
    fs::write(pack.join(AGENTS), "").unwrap();
    older(&pack);
    init_pack(&pack).unwrap();
    assert_eq!(seam::take_back(), Some(vec![WORKER.to_string()]));
    assert_eq!(text(&pack, WORKER), shipped(WORKER));
    assert_eq!(text(&pack, AGENTS), "", "emptied by the user before the update");

    let boot = boot_files()[0];
    fs::write(pack.join(boot), "").unwrap();
    older(&pack);
    init_pack(&pack).unwrap();
    assert_eq!(text(&pack, boot), shipped(boot), "an empty file of the system, empty since before the update");
}

#[test]
fn a_file_that_cannot_be_put_back_loses_no_other_file() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("refused");
    init_pack(&pack).unwrap();
    fs::remove_file(pack.join(NEW_RULE)).unwrap();
    let rewritten = ordinary()[3];
    older_vendor_file(&pack, rewritten);
    older(&pack);
    let old = all_files(&pack);
    // A folder stands where the file belongs: no write can bring the file back.
    seam::plant(|pack| {
        fs::remove_file(pack.join(NEW_RULE)).unwrap();
        fs::create_dir(pack.join(NEW_RULE)).unwrap();
    });
    let line = init_pack(&pack).expect_err("a pack that is not whole is no success");
    assert!(line.contains(NEW_RULE) && line.contains("고치신 파일은 그대로입니다"), "{line}");
    assert!(!line.contains('\n'), "one sentence: {line}");
    for (path, bytes) in &old {
        let now = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let rel = path.strip_prefix(&pack).unwrap().to_string_lossy().replace('\\', "/");
        let new = [rewritten.to_string(), format!("{PRISTINE_DIR}/{rewritten}")].contains(&rel) && now == shipped(rewritten).as_bytes();
        assert!(&now == bytes || new, "{rel} is neither the old file nor the new one");
    }
    assert_eq!(text(&pack, PACK_VERSION_FILE), "0.15.1", "the old number, so the next start tries again");

    fs::remove_dir(pack.join(NEW_RULE)).unwrap();
    init_pack(&pack).expect("the next run finishes");
    assert_eq!(seam::take_back(), Some(vec![]));
    assert_eq!(text(&pack, NEW_RULE), shipped(NEW_RULE));
    assert_eq!(text(&pack, rewritten), shipped(rewritten));
}

#[cfg(unix)]
#[test]
fn a_pack_update_puts_back_or_rolls_back() {
    use std::os::unix::fs::PermissionsExt;
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("transaction");
    let update = |version: &str, items: &[(&str, &str)]| {
        let state = PackState { channel: "free".into(), base_version: version.into(), pro_revision: 0 };
        seam::take_back();
        with_env(&pack, || apply_pack_transactional(items, version, &state, None, || Ok(())))
    };
    fs::create_dir_all(&pack).unwrap();
    let first = [(WORKER, "rules 1\n"), ("bin/a.py", "a 1\n"), ("bin/b.py", "b 1\n")];
    update("1.0.0", &first).unwrap();
    assert_eq!(seam::take_back(), Some(vec![]), "a plain update loses nothing");

    seam::plant(|pack| {
        for rel in [WORKER, "bin/b.py"] {
            fs::remove_file(pack.join(rel)).unwrap();
        }
    });
    let second = [(WORKER, "rules 1\n"), ("bin/a.py", "a 2\n"), ("bin/b.py", "b 2\n")];
    update("2.0.0", &second).expect("the losses are made good inside the transaction");
    assert_eq!(seam::take_back(), Some(vec![WORKER.to_string(), "bin/b.py".to_string()]));
    for (rel, body) in second {
        assert_eq!(text(&pack, rel), body, "{rel}");
    }

    seam::plant(|pack| {
        fs::remove_file(pack.join("new/c.py")).unwrap();
        fs::set_permissions(pack.join("new"), fs::Permissions::from_mode(0o555)).unwrap();
    });
    let line = update("3.0.0", &[(WORKER, "rules 1\n"), ("bin/a.py", "a 3\n"), ("bin/b.py", "b 3\n"), ("new/c.py", "c 3\n")])
        .expect_err("a pack that is not whole is not committed");
    fs::set_permissions(pack.join("new"), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(line.contains("new/c.py") && line.contains("rollback 완료"), "{line}");
    for (rel, body) in second {
        assert_eq!(text(&pack, rel), body, "{rel}: the pack from before the update");
    }
    assert_eq!(text(&pack, PACK_VERSION_FILE), "2.0.0");
}

#[test]
fn a_command_on_single_files_ends_with_a_look_at_the_pack() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("command");
    init_pack(&pack).unwrap();
    let file = ordinary()[1];
    let none = UpdateSources::none();
    let lose = |rel: &str| {
        fs::remove_file(pack.join(rel)).unwrap();
        0
    };
    assert_eq!(around(&pack, &none, || 0), 0, "a whole pack: the command's own answer");
    assert_eq!(around(&pack, &none, || 3), 3);
    for rel in [SOUL, file] {
        assert_eq!(around(&pack, &none, || lose(rel)), 1, "{rel}: a command that leaves the pack not whole is no success");
        assert!(!pack.join(rel).exists(), "{rel}: said, not written");
        let said = lacking(&pack, PACK_ALL, &none).unwrap();
        assert!(said.contains(rel) && said.contains("1개") && said.contains("cys init-pack"), "{said}");
        fs::write(pack.join(rel), shipped(rel)).unwrap();
    }

    let deleted = UpdateSources::none().with_tombstones(vec![Tombstone {
        rel: file.into(),
        kind: TombstoneKind::File,
        repair: crate::repair::types::RepairId::parse("R-1").unwrap(),
    }]);
    assert_eq!(around(&pack, &deleted, || lose(file)), 0, "a deletion that a repair recorded is no loss");

    older(&pack);
    assert_eq!(around(&pack, &none, || lose(SOUL)), 0, "a pack of another version has another list");
}

// Addition 15 A (codex round 1, finding 4): the check may touch only what it wrote itself. The user works on while it runs.

const NEWER: &str = "The user's newest text, saved while the program was running.\n";
const NEWER_LIST: &str = "{\"mine\": \"newest\"}\n";

/// A folder stands where the rule file belongs: no write can bring the file back.
fn block(pack: &Path, rel: &str) {
    let path = pack.join(rel);
    if path.is_file() {
        fs::remove_file(&path).unwrap();
    }
    fs::create_dir(&path).unwrap();
}

#[test]
fn a_command_that_the_user_declined_writes_nothing_at_all() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("declined");
    init_pack(&pack).unwrap();
    block(&pack, NEW_RULE);
    let gone = ordinary()[2];
    fs::remove_file(pack.join(gone)).unwrap();
    let mut want = all_files(&pack);
    let rc = around(&pack, &UpdateSources::none(), || {
        fs::write(pack.join(SOUL), NEWER).unwrap();
        fs::write(pack.join(AGENTS), NEWER_LIST).unwrap();
        0 // the answer was no
    });
    want.insert(pack.join(SOUL), NEWER.into());
    want.insert(pack.join(AGENTS), NEWER_LIST.into());
    let now = all_files(&pack);
    let other: Vec<_> = now.keys().chain(want.keys()).filter(|p| now.get(*p) != want.get(*p)).collect();
    assert!(other.is_empty(), "the check wrote or took away: {other:?}");
    assert_eq!(rc, 1, "the pack is not whole, and that is said");
}

#[test]
fn an_update_that_fails_keeps_what_the_user_saved_meanwhile() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("newer");
    init_pack(&pack).unwrap();
    let rewritten = ordinary()[3];
    older_vendor_file(&pack, rewritten);
    older(&pack);
    seam::plant(move |pack| {
        block(pack, NEW_RULE);
        fs::write(pack.join(SOUL), NEWER).unwrap();
        fs::write(pack.join(AGENTS), NEWER_LIST).unwrap();
        fs::write(pack.join(rewritten), NEWER).unwrap();
    });
    let line = init_pack(&pack).expect_err("a pack that is not whole is no success");
    assert!(line.contains(NEW_RULE), "{line}");
    for (rel, body) in [(SOUL, NEWER), (AGENTS, NEWER_LIST), (rewritten, NEWER)] {
        assert_eq!(text(&pack, rel), body, "{rel}: older bytes were written over the user's newer text");
    }
    assert_eq!(text(&pack, PACK_VERSION_FILE), "0.15.1", "the old number, so the next start tries again");
}

#[test]
fn a_file_that_appeared_meanwhile_is_not_replaced() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("appeared");
    init_pack(&pack).unwrap();
    older(&pack);
    seam::plant(|pack| fs::remove_file(pack.join(SOUL)).unwrap());
    seam::plant_late(|pack| fs::write(pack.join(SOUL), NEWER).unwrap());
    init_pack(&pack).expect("nothing is missing any more");
    assert_eq!(text(&pack, SOUL), NEWER, "the user's file that came meanwhile");
}

/// The other door goes back by its journal, which leaves a write it does not know. A control: it held before the cure as well.
#[cfg(unix)]
#[test]
fn a_pack_update_that_fails_keeps_what_the_user_saved_meanwhile() {
    use std::os::unix::fs::PermissionsExt;
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("newer-transaction");
    let update = |version: &str, items: &[(&str, &str)]| {
        let state = PackState { channel: "free".into(), base_version: version.into(), pro_revision: 0 };
        with_env(&pack, || apply_pack_transactional(items, version, &state, None, || Ok(())))
    };
    fs::create_dir_all(&pack).unwrap();
    update("1.0.0", &[(SOUL, "soul 1\n"), ("bin/a.py", "a 1\n"), ("bin/b.py", "b 1\n")]).unwrap();
    seam::plant(|pack| {
        fs::write(pack.join(SOUL), NEWER).unwrap();
        fs::write(pack.join("bin/a.py"), NEWER).unwrap();
        fs::remove_file(pack.join("new/c.py")).unwrap();
        fs::set_permissions(pack.join("new"), fs::Permissions::from_mode(0o555)).unwrap();
    });
    let line = update("2.0.0", &[(SOUL, "soul 1\n"), ("bin/a.py", "a 2\n"), ("bin/b.py", "b 2\n"), ("new/c.py", "c 2\n")])
        .expect_err("a pack that is not whole is not committed");
    fs::set_permissions(pack.join("new"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!((text(&pack, SOUL).as_str(), text(&pack, "bin/a.py").as_str()), (NEWER, NEWER), "{line}");
    assert_eq!(text(&pack, PACK_VERSION_FILE), "1.0.0", "{line}");
}

/// An editor empties a file and then writes it. Seen in between it is empty, and it is the user's.
#[test]
fn a_file_emptied_while_the_update_ran_is_reported_and_not_written() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("emptied");
    init_pack(&pack).unwrap();
    older(&pack);
    seam::plant(|pack| fs::write(pack.join(SOUL), "").unwrap());
    let line = init_pack(&pack).expect_err("an empty rule file is no success");
    assert!(line.contains(SOUL), "{line}");
    assert_eq!(text(&pack, SOUL), "", "the check wrote into a file it had not made");
    assert_eq!(text(&pack, PACK_VERSION_FILE), "0.15.1");
    fs::write(pack.join(SOUL), NEWER).unwrap();
    init_pack(&pack).expect("the next run finishes");
    assert_eq!(text(&pack, SOUL), NEWER);
}

/// The files that were moved aside for `rel`, with their texts.
fn aside(pack: &Path, rel: &str) -> Vec<(String, String)> {
    let path = pack.join(rel);
    let head = format!("{}.user.prev-", path.file_name().unwrap().to_string_lossy());
    let mut found: Vec<(String, String)> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_name().to_string_lossy().starts_with(&head) && e.file_name().to_string_lossy().ends_with("-aside"))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), fs::read_to_string(e.path()).unwrap()))
        .collect();
    found.sort();
    found
}

/// A pack of an older release whose `rel` was empty before the update began.
fn with_an_empty(case: &str, rel: &str) -> PathBuf {
    let pack = scratch(case);
    init_pack(&pack).unwrap();
    older(&pack);
    fs::write(pack.join(rel), "").unwrap();
    pack
}

/// Addition 18, 1 (codex round 2, finding 1): the file was empty when it was looked at, and the user saves it before the text
/// is placed. No sleeping: the save lands exactly at the point.
#[test]
fn a_save_between_the_look_and_the_placement_is_not_replaced() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (n, at) in [seam::At::Looked, seam::At::Moved].into_iter().enumerate() {
        for (m, rel) in [SOUL, NEW_RULE].into_iter().enumerate() {
            let pack = with_an_empty(&format!("save-{n}{m}"), rel);
            seam::plant_in_fill(at, move |pack| fs::write(pack.join(rel), NEWER).unwrap());
            init_pack(&pack).unwrap_or_else(|e| panic!("{at:?} {rel}: {e}"));
            assert_eq!(seam::not_reached(), [], "{at:?} {rel}: the point is not on the way");
            assert_eq!(text(&pack, rel), NEWER, "{at:?} {rel}: the user's save was replaced");
            assert!(aside(&pack, rel).iter().all(|(_, t)| t.is_empty()), "{at:?} {rel}: a text is left beside it");
            assert_eq!(text(&pack, PACK_VERSION_FILE), VERSION, "{at:?} {rel}");
        }
    }
}

/// Two saves, one before the empty file was moved and one after: both texts stay, and the run names the one beside.
#[test]
fn two_saves_around_the_move_are_both_kept_and_named() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = with_an_empty("two-saves", SOUL);
    seam::plant_in_fill(seam::At::Looked, |pack| fs::write(pack.join(SOUL), "The first save.\n").unwrap());
    seam::plant_in_fill(seam::At::Moved, |pack| fs::write(pack.join(SOUL), NEWER).unwrap());
    init_pack(&pack).expect("the rule file holds a text of the user");
    assert_eq!(seam::not_reached(), []);
    assert_eq!(text(&pack, SOUL), NEWER, "the later save stands in its place");
    let beside: Vec<_> = aside(&pack, SOUL).into_iter().filter(|(_, t)| !t.is_empty()).collect();
    assert_eq!(beside.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), ["The first save.\n"], "the first save is lost");
    let said = with_env(&pack, || Before::read(&pack, PACK_ALL).said(PACK_ALL, PackScope::Base, &UpdateSources::none()));
    assert!(said.iter().any(|l| l.contains(&beside[0].0)), "nobody says where it is: {said:?}");
}

/// Addition 19 (codex round 3): a file of the user that is only called like one of ours stays, empty or with a text.
#[test]
fn a_file_of_the_user_beside_a_rule_file_is_never_removed() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("beside");
    init_pack(&pack).unwrap();
    for own in ["", "A note of the user.\n"] {
        fs::write(pack.join("soul.md.user.prev-notes-aside"), own).unwrap();
        init_pack(&pack).expect("the pack is whole");
        let beside = aside(&pack, SOUL);
        assert_eq!(beside, [("soul.md.user.prev-notes-aside".to_string(), own.to_string())], "the user's own file is gone");
    }
}

/// The program ends at one of the two points: no text is lost, the old number stays, and the next run fills the place.
#[test]
fn a_run_killed_between_the_look_and_the_placement_is_finished_by_the_next() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (n, (at, saved)) in [(seam::At::Looked, false), (seam::At::Moved, false), (seam::At::Moved, true)].into_iter().enumerate() {
        let pack = with_an_empty(&format!("killed-{n}"), SOUL);
        if saved {
            seam::plant_in_fill(seam::At::Looked, |pack| fs::write(pack.join(SOUL), NEWER).unwrap());
        }
        seam::plant_in_fill(at, |_| panic!("killed here"));
        let run = std::panic::catch_unwind(|| init_pack(&pack));
        assert!(run.is_err() && seam::not_reached().is_empty(), "{at:?}: the point is not on the way");
        assert_eq!(text(&pack, PACK_VERSION_FILE), "0.15.1", "{at:?}: the old number");
        init_pack(&pack).unwrap_or_else(|e| panic!("{at:?}: the next run: {e}"));
        assert!(!text(&pack, SOUL).is_empty(), "{at:?}: the next run fills the place");
        if saved {
            let texts: Vec<String> = aside(&pack, SOUL).into_iter().map(|(_, t)| t).chain([text(&pack, SOUL)]).collect();
            assert!(texts.iter().any(|t| t == NEWER), "{at:?}: the save is lost");
        }
    }
}

/// A disk that cannot move without replacing (exFAT, some network drives): the empty file stays, the run says how it goes on,
/// and once the user has deleted the empty file the next run fills the place.
#[cfg(unix)]
#[test]
fn a_disk_without_the_careful_move_is_told_the_way_out() {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            FAIL_NO_REPLACE_RENAME.with(|f| f.set(false));
        }
    }
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = with_an_empty("no-careful-move", NEW_RULE);
    FAIL_NO_REPLACE_RENAME.with(|f| f.set(true));
    let _off = Off;
    let line = init_pack(&pack).expect_err("the rule file is still empty");
    assert!(line.contains(NEW_RULE) && line.contains("이 빈 파일을 지우시면 다음에 채웁니다"), "{line}");
    assert_eq!((text(&pack, NEW_RULE).as_str(), text(&pack, PACK_VERSION_FILE).as_str()), ("", "0.15.1"));
    fs::remove_file(pack.join(NEW_RULE)).unwrap();
    init_pack(&pack).expect("the way out");
    assert_eq!(text(&pack, NEW_RULE), shipped(NEW_RULE));
}

/// Addition 15 F (codex round 1, finding 3): a link to nowhere in the place of a rule file. A link to the user's own file stays a success.
#[cfg(unix)]
#[test]
fn a_dangling_link_in_the_place_of_a_rule_file_stays_and_is_no_success() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("dangling");
    init_pack(&pack).unwrap();
    older(&pack);
    let (path, own) = (pack.join(NEW_RULE), pack.with_file_name("my-rules.md"));
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&own, &path).unwrap();
    let line = init_pack(&pack).expect_err("no rule can be read there");
    assert!(line.contains(NEW_RULE), "{line}");
    assert_eq!(fs::read_link(&path).unwrap(), own, "the link stays as it is");
    assert!(!own.exists(), "nothing was written through the link");
    assert_eq!(text(&pack, PACK_VERSION_FILE), "0.15.1");

    fs::write(&own, "my own rules\n").unwrap();
    init_pack(&pack).expect("the link leads to a file again");
    assert_eq!((fs::read_link(&path).unwrap(), fs::read_to_string(&own).unwrap().as_str()), (own.clone(), "my own rules\n"));
}

/// Addition 18, 4 (codex round 2, finding 4): one judgement for the run and for the start of the daemon. No rule can be read
/// through a link to nowhere or to an empty file; the link is the user's and stays.
#[cfg(unix)]
#[test]
fn a_link_without_a_text_is_no_rule_file_at_both_doors() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for case in ["nowhere", "empty"] {
        let pack = scratch(&format!("link-{case}"));
        init_pack(&pack).unwrap();
        let (path, own) = (pack.join(NEW_RULE), pack.with_file_name("my-rules.md"));
        fs::remove_file(&path).unwrap();
        if case == "empty" {
            fs::write(&own, "").unwrap();
        }
        std::os::unix::fs::symlink(&own, &path).unwrap();
        let current = || with_env(&pack, || pack_current_for(VERSION));
        assert!(!current(), "{case}: the start of the daemon does not see it");
        let line = with_env(&pack, || install(false, None)).expect_err("what the daemon calls then, and says");
        assert!(line.contains(NEW_RULE), "{case}: {line}");
        let line = init_pack(&pack).expect_err("cys init-pack");
        assert!(line.contains(NEW_RULE), "{case}: {line}");
        assert_eq!(fs::read_link(&path).unwrap(), own, "{case}: the link stays");
        assert_eq!(fs::read(&own).ok(), (case == "empty").then(Vec::new), "{case}: nothing was written through it");
        fs::write(&own, "my own rules\n").unwrap();
        init_pack(&pack).unwrap_or_else(|e| panic!("{case}: the link leads to a text again: {e}"));
        assert!(current(), "{case}: and the start is content");
        assert_eq!((fs::read_link(&path).unwrap(), fs::read_to_string(&own).unwrap().as_str()), (own.clone(), "my own rules\n"));
    }
}

/// Addition 15 C (finding 1): the gate of the daemon's start. The number alone does not make a pack current.
#[test]
fn a_pack_with_the_right_number_and_a_missing_rule_file_is_not_current() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("current");
    init_pack(&pack).unwrap();
    let current = |version: &str| with_env(&pack, || pack_current_for(version));
    let time = |what: &dyn Fn() -> bool| {
        let start = std::time::Instant::now();
        assert!((0..1000).all(|_| what()));
        start.elapsed() / 1000
    };
    let (gate, before) = with_env(&pack, || (time(&|| pack_current_for(VERSION)), time(&|| pack_current_in(&pack, VERSION))));
    println!("the start's look at a whole pack: {gate:?}, without the rule files {before:?}");
    assert!(current(VERSION), "a whole pack: the start does not install");
    for loss in ["missing", "empty"] {
        fs::remove_file(pack.join(NEW_RULE)).unwrap();
        if loss == "empty" {
            fs::write(pack.join(NEW_RULE), "").unwrap();
        }
        assert!(!current(VERSION), "{loss}: the start does not see it");
        with_env(&pack, || install(false, None)).expect("what the daemon calls then");
        assert_eq!(text(&pack, NEW_RULE), shipped(NEW_RULE), "{loss}: filled at the start");
        assert!(current(VERSION), "{loss}: and only once");
    }
    // A pack that is ahead of this program has another list.
    fs::remove_file(pack.join(NEW_RULE)).unwrap();
    fs::write(pack.join(PACK_VERSION_FILE), "99.0.0").unwrap();
    assert!(current(VERSION), "a newer pack is not measured with this program's list");
}

// Addition 17: what holds in the place of a way back to the old pack.

/// Every rule file of this version is there and holds a text.
fn rules_ready(pack: &Path) -> Vec<&'static str> {
    PACK_ALL
        .iter()
        .map(|(rel, _)| *rel)
        .filter(|rel| is_rule(rel) && !fs::metadata(pack.join(rel)).is_ok_and(|m| m.is_file() && m.len() > 0))
        .collect()
}

/// 3: a run that stops on the way leaves every rule file for the seats that start then; one that cannot write the rule files
/// changes nothing else.
#[cfg(unix)]
#[test]
fn a_run_that_stops_on_the_way_leaves_a_pack_that_seats_can_use() {
    use std::os::unix::fs::PermissionsExt;
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("on-the-way");
    init_pack(&pack).unwrap();
    let (first, late) = (ordinary()[0], ordinary()[5]);
    older_vendor_file(&pack, first);
    fs::remove_file(pack.join(NEW_RULE)).unwrap();
    fs::remove_file(pack.join("directives/OVERSEER_DIRECTIVE.md")).unwrap();
    older(&pack);

    // no rule file can be written: the pack is as it was
    let folder = pack.join("directives");
    let old = all_files(&pack);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let line = init_pack(&pack).expect_err("the folder takes no file");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(line.contains("directives/"), "{line}");
    for (path, bytes) in &old {
        assert_eq!(&fs::read(path).unwrap(), bytes, "{}: changed although the rule files could not be written", path.display());
    }

    // it stops at an ordinary file
    block(&pack, late);
    init_pack(&pack).expect_err("a folder stands where the file belongs");
    assert_eq!(rules_ready(&pack), Vec::<&str>::new(), "a seat that starts now does not find these");
    assert_eq!(text(&pack, PACK_VERSION_FILE), "0.15.1");

    fs::remove_dir(pack.join(late)).unwrap();
    init_pack(&pack).expect("the next run finishes");
    assert_eq!((text(&pack, late).as_str(), text(&pack, first).as_str()), (shipped(late), shipped(first)));
    let record: BTreeMap<String, String> = serde_json::from_str(&text(&pack, INSTALL_MANIFEST)).unwrap();
    assert_eq!(record.get(NEW_RULE), Some(&content_hash(shipped(NEW_RULE))), "recorded as shipped, not taken for an edit later");
}

/// 2: the next run ends whole from every point on the way, with what the user edited between the two runs.
#[test]
fn the_next_run_finishes_from_every_point_and_keeps_what_was_edited_meanwhile() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("points");
    init_pack(&pack).unwrap();
    let files = &ordinary()[..4];
    for done in 0..=files.len() {
        // `done` of the files are the new ones already, the others are the older release's
        for rel in &files[done..] {
            older_vendor_file(&pack, rel);
        }
        if done == 0 {
            fs::remove_file(pack.join(NEW_RULE)).unwrap();
        }
        older(&pack);
        let (soul, list) = (format!("my rules after stop {done}\n"), format!("{{\"mine\": \"{done}\"}}\n"));
        fs::write(pack.join(SOUL), &soul).unwrap();
        fs::write(pack.join(AGENTS), &list).unwrap();
        init_pack(&pack).unwrap_or_else(|e| panic!("{done} files done: {e}"));
        assert_eq!(rules_ready(&pack), Vec::<&str>::new(), "{done} files done");
        assert!(files.iter().all(|rel| text(&pack, rel) == shipped(rel)), "{done} files done: an old file is left");
        assert_eq!((text(&pack, SOUL), text(&pack, AGENTS)), (soul, list), "{done} files done: the user's edit of the time between");
        assert_eq!(text(&pack, PACK_VERSION_FILE), VERSION);
    }
}

/// 1: without the new number the update is not finished, and that is no success.
#[test]
fn a_run_that_cannot_write_its_number_is_no_success() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("number");
    init_pack(&pack).unwrap();
    block(&pack, PACK_VERSION_FILE);
    let line = init_pack(&pack).expect_err("the number is not there");
    assert!(line.contains("버전 번호를 쓰지 못했습니다") && !line.contains('\n'), "{line}");
    let line = with_env(&pack, || crate::pack::install(false, None)).expect_err("the same call as the start of the daemon");
    assert!(line.contains("버전 번호를 쓰지 못했습니다"), "{line}");
    assert_eq!(rules_ready(&pack), Vec::<&str>::new());
    fs::remove_dir(pack.join(PACK_VERSION_FILE)).unwrap();
    init_pack(&pack).expect("the next run finishes");
    assert_eq!(text(&pack, PACK_VERSION_FILE), VERSION);
}

/// Who took the last lines out of an approved rule file did nothing wrong: the update goes through and says what it saw.
#[test]
fn a_user_who_took_the_last_lines_out_is_not_held_up() {
    let _env = PACK_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pack = scratch("shorter");
    init_pack(&pack).unwrap();
    with_env(&pack, || crate::living_rules::activation::after_install(&pack, VERSION));
    assert!(pack.join(crate::living_rules::APPROVED).is_file(), "premise: an approved set");
    let whole = text(&pack, WORKER);
    let end = whole.trim_end().rfind('\n').unwrap() + 1;
    for shorter in [&whole[..end], &whole[..end - 1]] {
        fs::write(pack.join(WORKER), shorter).unwrap();
        older(&pack);
        init_pack(&pack).expect("a shorter text of the user's own does not stop an update");
        assert_eq!(text(&pack, WORKER), shorter, "and stays as it is");
        let none = UpdateSources::none();
        let said = Before::read(&pack, PACK_ALL).said(PACK_ALL, PackScope::Base, &none);
        assert!(said.iter().any(|l| l.starts_with(WORKER) && l.contains(&shorter.len().to_string())), "it is said: {said:?}");
        assert_eq!(text(&pack, PACK_VERSION_FILE), VERSION);
    }
}
