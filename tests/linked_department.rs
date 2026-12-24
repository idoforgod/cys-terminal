//! A department that reads its rule files from the base pack, as a user has it: the built `cys` and the shipped start check on a
//! scratch home. Its install names a rule file the base lacks, and its start check looks where its rules are. No live pack, no daemon.
use cys::living_rules::{activation, APPROVED};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RADIO: &str = "directives/RADIO_CONTRACT.md";
const WORKER: &str = "directives/WORKER_DIRECTIVE.md";

/// What the user reads, at an install in the department and at a start there: one line for all files.
fn told(files: &str) -> String {
    format!("본부에 규칙 파일 {files} 이 없습니다. 이 부서는 본부의 규칙을 함께 씁니다. 본부 탭에서 새 창을 열고 cys init-pack 을 실행하면 다시 생깁니다.")
}

fn home(case: &str) -> PathBuf {
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("linked-dept-{case}-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    home
}

fn pack(home: &Path, name: &str) -> PathBuf {
    home.join(".cys").join(name)
}

/// `program` in a window of this pack: exit code and all it said.
fn run(home: &Path, pack: &Path, program: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    run_with(home, pack, program, args, Path::new(env!("CARGO_BIN_EXE_cys")).parent().unwrap())
}

/// The same with the `cys` that this folder holds.
fn run_with(home: &Path, pack: &Path, program: &Path, args: &[&str], cys: &Path) -> (Option<i32>, String, String) {
    let out = command(home, pack, program, args, cys).output().expect("the program starts");
    assert!(!home.join("no-daemon.sock").exists(), "a daemon was started");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

fn command(home: &Path, pack: &Path, program: &Path, args: &[&str], cys: &Path) -> Command {
    let mut run = Command::new(program);
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy().into_owned();
        if ["CYS", "JAVIS", "AITERM", "CLAUDE"].iter().any(|p| name.starts_with(p)) {
            run.env_remove(name);
        }
    }
    let mut path = vec![cys.to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    run.args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LOCALAPPDATA", home.join("local"))
        .env("PATH", std::env::join_paths(path).unwrap())
        .env("CYS_PACK_DIR", pack)
        .env("CYS_SOCKET", home.join("no-daemon.sock"))
        .env("CYS_NO_AUTOSTART", "1")
        .env("CYS_WORK_FOLDER_ENSURE", "0")
        .env("PYTHONUTF8", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1");
    run
}

/// `cys init-pack` there: it must end well; the lines it said.
fn init_pack(home: &Path, pack: &Path) -> BTreeSet<String> {
    let (rc, out, err) = run(home, pack, Path::new(env!("CARGO_BIN_EXE_cys")), &["init-pack", "--no-install-hook"]);
    assert_eq!(rc, Some(0), "init-pack in {}: {out}{err}", pack.display());
    out.lines().chain(err.lines()).map(str::to_string).collect()
}

/// The start check there: id -> (status, words).
fn start_check(home: &Path, pack: &Path, more: &[&str]) -> BTreeMap<String, (String, String)> {
    start_check_with(home, pack, more, Path::new(env!("CARGO_BIN_EXE_cys")).parent().unwrap())
}

fn start_check_with(home: &Path, pack: &Path, more: &[&str], cys: &Path) -> BTreeMap<String, (String, String)> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("cysjavis-pack/bin/javis_preflight.py");
    let python = Path::new(if cfg!(windows) { "python" } else { "python3" });
    let mut args = vec![script.to_str().unwrap(), "--json", "--only", "C02", "--only", "C04", "--only", "C05"];
    args.extend(more);
    let (_, out, err) = run_with(home, pack, python, &args, cys);
    let said: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("no report: {e}; {out}{err}"));
    let word = |row: &Value, key: &str| row[key].as_str().unwrap().to_string();
    said["checks"].as_array().unwrap().iter().map(|r| (word(r, "id"), (word(r, "status"), word(r, "detail")))).collect()
}

/// The living rules are switched on in the base, by the call its daemon makes at its start: from here on every department reads its rules there.
fn switch_on(base: &Path) {
    activation::after_install(base, env!("CARGO_PKG_VERSION"));
    assert!(base.join(APPROVED).is_file(), "premise: the base is switched on");
}

/// The base loses the file; it is kept beside the scratch packs.
fn lose(home: &Path, pack: &Path, file: &str) {
    std::fs::rename(pack.join(file), home.join(file.replace('/', "-"))).unwrap();
}

fn every_file(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(every_file(&path));
        } else {
            all.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
    all
}

#[test]
fn an_install_in_a_linked_department_names_the_rule_file_the_base_lacks() {
    let home = home("install");
    let (base, dept, own) = (pack(&home, "pack"), pack(&home, "pack-dept-x"), pack(&home, "pack-dept-own"));
    init_pack(&home, &base);
    init_pack(&home, &own);
    let words_before = init_pack(&home, &own);

    // Not linked yet: such a department has its own rule files, so a loss in the base is not its business.
    lose(&home, &base, RADIO);
    assert_eq!(init_pack(&home, &own), words_before, "a department with its own rules hears nothing of the base");
    init_pack(&home, &base);

    // the user has changed one of the files before
    let own = "The user's own line.\n";
    let worker = std::fs::read_to_string(base.join(WORKER)).unwrap() + own;
    std::fs::write(base.join(WORKER), worker).unwrap();
    switch_on(&base);
    let approved = std::fs::read_to_string(base.join(WORKER)).unwrap();
    assert!(approved.ends_with(own), "premise: his line is part of the approved version");
    init_pack(&home, &dept);
    let whole = init_pack(&home, &dept);
    assert!(!dept.join(RADIO).exists(), "premise: the department is linked, it has no copy");
    assert!(whole.iter().all(|l| !l.contains(RADIO) && !l.contains("본부에")), "the base is whole, nothing is said of it: {whole:#?}");

    lose(&home, &base, RADIO);
    lose(&home, &base, WORKER);
    let before = every_file(&base);
    let said = init_pack(&home, &dept);
    let new: Vec<&String> = said.difference(&whole).collect();
    assert_eq!(new.len(), 1, "one line more for both files, and no other change: {new:#?}");
    assert!(new[0].ends_with(&told(&format!("{RADIO}, {WORKER}"))), "{}", new[0]);
    assert!(whole.is_subset(&said), "a line of today is gone: {:#?}", whole.difference(&said).collect::<Vec<_>>());
    assert!(every_file(&base) == before, "the department's run wrote in the base pack");
    assert!(!dept.join(RADIO).exists(), "a stray copy in the department");

    // What the line tells the user to do helps, and then it is gone.
    init_pack(&home, &base);
    assert!(base.join(RADIO).is_file(), "init-pack in the base brings the file back");
    assert_eq!(std::fs::read_to_string(base.join(WORKER)).unwrap(), approved, "his own line did not come back with the file");
    assert_eq!(init_pack(&home, &dept), whole, "the base is whole again");
}

#[test]
fn the_start_check_of_a_linked_department_looks_where_its_rules_are() {
    let home = home("start");
    let (base, dept, own) = (pack(&home, "pack"), pack(&home, "pack-dept-x"), pack(&home, "pack-dept-own"));
    init_pack(&home, &base);
    init_pack(&home, &own);
    let usual = start_check(&home, &own, &[]);
    assert!(usual.len() == 3 && usual.values().all(|r| r.0 != "FAIL"), "premise: a department with its own rules: {usual:#?}");

    // A department with its own rules that lost one is told so, as before.
    lose(&home, &own, WORKER);
    let rows = start_check(&home, &own, &[]);
    let c02 = &rows["C02.directives"];
    assert!(c02.0 == "FAIL" && c02.1.contains("WORKER_DIRECTIVE.md"), "{rows:#?}");

    switch_on(&base);
    init_pack(&home, &dept);
    assert!(!dept.join(WORKER).exists() && !dept.join("soul.md").exists(), "premise: the department is linked, it has no copies");
    let (report, repair): (&[&str], &[&str]) = (&[], &["--fix"]);
    for more in [report, repair] {
        let rows = start_check(&home, &dept, more);
        assert!(rows.len() == 3 && rows.values().all(|r| r.0 != "FAIL"), "{more:?}: its rules are in the base, nothing is missing: {rows:#?}");
        assert!(!dept.join(WORKER).exists(), "a stray copy in the department");
    }

    // Where the base has really lost one, the check still says so.
    lose(&home, &base, WORKER);
    let rows = start_check(&home, &dept, &[]);
    let c02 = &rows["C02.directives"];
    assert!(c02.0 == "FAIL" && c02.1.contains(&told(WORKER)), "a real loss is hidden, or told in other words: {rows:#?}");

    // A program that does not say where the rules are (0.15.5): the check looks where it always looked, and it ends.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let older = home.join("older");
        std::fs::create_dir_all(&older).unwrap();
        std::fs::write(older.join("cys"), "#!/bin/sh\necho \"error: unrecognized subcommand 'rules'\" >&2\nexit 2\n").unwrap();
        std::fs::set_permissions(older.join("cys"), std::fs::Permissions::from_mode(0o700)).unwrap();
        let rows = start_check_with(&home, &dept, &[], &older);
        assert!(rows["C02.directives"].0 == "FAIL" && rows["C02.directives"].1.contains("MASTER_DIRECTIVE.md"), "{rows:#?}");

        // A program that says nothing at all (0156-SILENTPASS): nobody told the check that the files are there, so it looks itself.
        let silent = home.join("silent");
        std::fs::create_dir_all(&silent).unwrap();
        std::fs::write(silent.join("cys"), "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(silent.join("cys"), std::fs::Permissions::from_mode(0o700)).unwrap();
        let rows = start_check_with(&home, &dept, &[], &silent);
        let c02 = &rows["C02.directives"];
        assert!(c02.0 == "FAIL" && c02.1.contains(&told(WORKER)) && !c02.1.contains("MASTER_DIRECTIVE.md"), "{rows:#?}");
        init_pack(&home, &base);
        let rows = start_check_with(&home, &dept, &[], &silent);
        assert!(rows.values().all(|r| r.0 != "FAIL"), "the base is whole again, a silent program is no loss: {rows:#?}");
    }
}

/// A department with only some rule files of its own, while a switch is off: its seats start on the base's whole set, and the check says
/// that his own files are not in use and what is missing. It names no command: whether `cys init-pack` may fill such a department is
/// decided on the joined tree.
#[test]
fn a_department_with_only_some_rule_files_is_told_that_they_are_not_in_use() {
    let home = home("some");
    let (base, dept) = (pack(&home, "pack"), pack(&home, "pack-dept-x"));
    init_pack(&home, &base);
    switch_on(&base);
    init_pack(&home, &dept);
    let own = std::fs::read_to_string(base.join(WORKER)).unwrap() + "A line in the department's own file.\n";
    std::fs::create_dir_all(dept.join("directives")).unwrap();
    std::fs::write(dept.join(WORKER), &own).unwrap();
    let words = "지금 쓰이지 않습니다";
    let rows = start_check(&home, &dept, &[]);
    assert!(rows["C02.directives"].0 == "PASS" && !rows["C02.directives"].1.contains(words), "all on, the base's rules are read as ever: {rows:#?}");

    cys::living_rules::off_gate::ask_with(|| Ok(())); // whoever runs this test stands for him
    activation::set(&base, false, false).unwrap();
    for more in [&[][..], &["--fix"]] {
        let rows = start_check(&home, &dept, more);
        let (state, said) = &rows["C02.directives"];
        assert!(state == "WARN" && said.contains(words) && said.contains(WORKER) && said.contains("soul.md") && !said.contains("init-pack"), "{rows:#?}");
        assert!(rows.values().all(|r| r.0 != "FAIL"), "its seats start: {rows:#?}");
        assert!(!dept.join("soul.md").exists(), "{more:?}: the check itself brought files into the department");
    }
    assert_eq!(std::fs::read_to_string(dept.join(WORKER)).unwrap(), own, "his own file was changed");
}

// CEO row 76, F4: a command shows the user a change and asks. What he saves while the question stands is his newest word.

const SOUL: &str = "soul.md";
const LATE: &str = "My line, saved while the question stood.\n";

/// Runs `cys <args>`, waits for its question, does `meanwhile`, answers yes. Exit code and all it said.
fn answered(home: &Path, pack: &Path, args: &[&str], meanwhile: impl FnOnce()) -> (Option<i32>, String) {
    let cys = Path::new(env!("CARGO_BIN_EXE_cys"));
    let mut child = command(home, pack, cys, args, cys.parent().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let (mut out, mut said, mut byte) = (child.stdout.take().unwrap(), Vec::new(), [0u8; 1]);
    while !said.ends_with(b"[y/N] ") {
        if out.read(&mut byte).unwrap() == 0 {
            let end = child.wait_with_output().unwrap();
            panic!("premise: no question came: {}{}", String::from_utf8_lossy(&said), String::from_utf8_lossy(&end.stderr));
        }
        said.push(byte[0]);
    }
    meanwhile();
    child.stdin.take().unwrap().write_all(b"y\n").unwrap();
    out.read_to_end(&mut said).unwrap();
    let end = child.wait_with_output().unwrap();
    said.extend(end.stderr);
    (end.status.code(), String::from_utf8_lossy(&said).into_owned())
}

/// A pack in which the user's `soul.md` waits for a merge with a newer shipped one.
fn waits_for_a_merge(case: &str) -> (PathBuf, PathBuf, String) {
    let home = home(case);
    let pack = pack(&home, "pack");
    init_pack(&home, &pack);
    let shipped = std::fs::read_to_string(pack.join(SOUL)).unwrap();
    let mine = format!("{shipped}\nMy line.\n");
    std::fs::write(pack.join(SOUL), &mine).unwrap();
    std::fs::write(pack.join(format!("{SOUL}.new")), format!("The newer first line.\n{shipped}")).unwrap();
    std::fs::create_dir_all(pack.join(cys::pack::PRISTINE_DIR)).unwrap();
    std::fs::write(pack.join(cys::pack::PRISTINE_DIR).join(SOUL), &shipped).unwrap();
    let entry = serde_json::json!({SOUL: {"kind": "user-kept", "side": format!("{SOUL}.new"), "version": "0.15.6", "ts": 0}});
    std::fs::write(pack.join(cys::pack::MERGE_PENDING_FILE), entry.to_string()).unwrap();
    (home, pack, mine)
}

#[test]
fn a_merge_does_not_write_over_what_was_saved_while_it_asked() {
    for (case, more) in [("merge", None), ("take-new", Some("--take-new"))] {
        let mut args = vec!["pack-merge", "--file", SOUL];
        args.extend(more);
        // the control: nobody saves, the yes is carried out
        let (home, pack, _) = waits_for_a_merge(&format!("{case}-quiet"));
        let (rc, said) = answered(&home, &pack, &args, || {});
        let now = std::fs::read_to_string(pack.join(SOUL)).unwrap();
        assert!(rc == Some(0) && now.starts_with("The newer first line.\n"), "premise, {case}: the yes was not carried out: {said}");

        let (home, pack, mine) = waits_for_a_merge(case);
        let saved = format!("{mine}{LATE}");
        let (rc, said) = answered(&home, &pack, &args, || std::fs::write(pack.join(SOUL), &saved).unwrap());
        assert!(std::fs::read_to_string(pack.join(SOUL)).unwrap() == saved, "{case}: the save was written over: {said}");
        assert_eq!(rc, Some(1), "{case}: {said}");
        assert!(said.contains(SOUL) && !said.contains('✅'), "{case}: it says that nothing was done: {said}");
        assert!(pack.join(format!("{SOUL}.new")).is_file(), "{case}: the newer text is still there to merge");
    }
}

#[test]
fn a_rollback_does_not_write_over_what_was_saved_while_it_asked() {
    for late in [false, true] {
        let home = home(if late { "rollback" } else { "rollback-quiet" });
        let pack = pack(&home, "pack");
        init_pack(&home, &pack);
        let shipped = std::fs::read_to_string(pack.join(SOUL)).unwrap();
        let before = format!("{shipped}\nFrom before the update.\n");
        std::fs::write(pack.join(SOUL), &before).unwrap();
        cys::pack::create_update_snapshot(
            &pack,
            &home.join(".cys/local/update-snapshots"),
            "base",
            "0.15.5",
            &BTreeMap::new(),
            &[SOUL.to_string()],
            cys::pack::PackScope::Base,
            &|_: &str| Vec::new(),
            (cys::pack::UPDATE_SNAPSHOT_FILE_CAP, cys::pack::UPDATE_SNAPSHOT_TOTAL_CAP),
        )
        .unwrap();
        let after = format!("{shipped}\nSince the update.\n");
        std::fs::write(pack.join(SOUL), &after).unwrap();
        let saved = format!("{after}{LATE}");
        let (rc, said) = answered(&home, &pack, &["pack-rollback", "--file", SOUL], || {
            if late {
                std::fs::write(pack.join(SOUL), &saved).unwrap()
            }
        });
        let now = std::fs::read_to_string(pack.join(SOUL)).unwrap();
        if late {
            assert!(now == saved, "the save was written over: {said}");
            assert_eq!(rc, Some(1), "{said}");
        } else {
            assert!(rc == Some(0) && now == before, "premise: the yes was not carried out: {said}");
        }
    }
}

#[test]
fn a_heal_does_not_lose_what_was_saved_while_it_asked() {
    for late in [false, true] {
        let home = home(if late { "heal" } else { "heal-quiet" });
        let pack = pack(&home, "pack");
        init_pack(&home, &pack);
        let ours = |rel: &str| {
            rel.ends_with(".md") && cys::pack::ownership_name_scoped(rel, &pack) == "system" && !cys::pack::listed_in_compiled_lists(rel)
        };
        let (rel, shipped) = cys::pack::PACK_ALL.iter().find(|(rel, text)| ours(rel) && !text.is_empty()).expect("premise: such a file");
        let mine = format!("{shipped}\nMy line.\n");
        std::fs::write(pack.join(rel), &mine).unwrap();
        let saved = format!("{mine}{LATE}");
        let (rc, said) = answered(&home, &pack, &["pack-heal", rel], || {
            if late {
                std::fs::write(pack.join(rel), &saved).unwrap()
            }
        });
        let (now, kept) = (std::fs::read_to_string(pack.join(rel)).unwrap(), std::fs::read_to_string(pack.join(format!("{rel}.user"))));
        if late {
            assert!(now == saved, "{rel}: the save is neither in its place nor kept: {said}");
            assert_eq!(rc, Some(1), "{said}");
        } else {
            assert!(rc == Some(0) && now == *shipped && kept.is_ok_and(|k| k == mine), "premise, {rel}: the yes was not carried out: {said}");
        }
    }
}
