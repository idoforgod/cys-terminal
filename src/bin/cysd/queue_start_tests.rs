//! 0156-QHOLDSTART. A daemon never ends because of its queue history. Every start here is a process of its own and takes the way of `main`
//! (`daemon_with_queue_startup`): before the cure that way ends the process.
use super::*;
use crate::state::HideConsole;
use std::fs::{self, File};
use std::os::unix::io::AsRawFd;

const ROOT: &str = "CYS_TEST_QHOLDSTART_ROOT";
const BAD: &[u8] = b"[{unfinished";

fn lock(root: &Path, name: &str) -> File {
    let file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(root.join(name)).unwrap();
    assert_eq!(unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    file
}

/// The start itself. Without the variable it is no test and says nothing.
#[test]
fn qholdstart_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else { return };
    let owned = lock(&root, "test.lock");
    let daemon = crate::daemon_with_queue_startup(&root.join("test.sock"), Some(&owned));
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(25) && daemon.queue_quarantine_refusal().is_some_and(|why| why.contains("in progress")) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let ids: Vec<Value> = daemon.restored_queue.lock().unwrap().iter().map(|row| row["id"].clone()).collect();
    let feed: Vec<String> = daemon.feed_items.lock().unwrap().iter().map(|item| format!("{} {}", item.title, item.body)).collect();
    let held = daemon.queue_quarantine_refusal();
    let takes = daemon.try_next_queue_entry("new".into(), None, "send").is_some();
    println!("\nQHOLDSTART {}", json!({"held": held, "rows": ids, "takes": takes, "feed": feed}));
}

/// One start: what the daemon says, or the test ends with the word that the daemon gave.
fn start(root: &Path) -> Value {
    let name = format!("{}::qholdstart_child", module_path!().split_once("::").unwrap().1);
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture"])
        .env(ROOT, root)
        .env("CYS_LOCK_RETRY_MS", "0")
        .hide_console()
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let line = said.lines().find_map(|line| line.strip_prefix("QHOLDSTART "));
    let why = String::from_utf8_lossy(&out.stderr).lines().filter(|l| l.contains("queue")).collect::<Vec<_>>().join(" / ");
    let line = line.unwrap_or_else(|| panic!("the start ended, exit {:?}: {why}", out.status.code()));
    serde_json::from_str(line).unwrap()
}

/// Every queue file under the state folder, wherever it lies.
fn kept(root: &Path) -> Vec<Vec<u8>> {
    let folders = fs::read_dir(root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir());
    let mut all: Vec<_> = folders.chain([root.to_owned()]).flat_map(|dir| MEMBERS.map(|name| fs::read(dir.join(name)).ok())).flatten().collect();
    all.sort();
    all
}
fn archives(root: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(root).unwrap().map(|e| e.unwrap().path());
    all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(ARCHIVE_PREFIX)).collect()
}
fn row(id: &str) -> Vec<u8> {
    let row = json!([{"id": id, "seq": 9, "surface_id": 661, "role": "master", "text": "not delivered yet", "enqueued_at": crate::state::now_epoch()}]);
    serde_json::to_vec(&row).unwrap()
}
/// The start did not end, the queue takes new rows, and no byte of an earlier queue file is gone.
fn goes(root: &Path, rows: &[&str]) -> Value {
    let before = kept(root);
    let said = start(root);
    assert!(said["held"].is_null() && said["takes"] == true, "the queue is held: {said}");
    assert_eq!(said["rows"], json!(rows), "{said}");
    let after = kept(root);
    for bytes in before {
        assert!(after.contains(&bytes), "a queue file is gone: {}", String::from_utf8_lossy(&bytes));
    }
    said
}
/// A lane whose queue was damaged once: one row and a hold file that cannot be read lie in the archive.
fn after_one(case: &str) -> (crate::delivery::tests::StateDirGuard, PathBuf, String) {
    let guard = crate::delivery::tests::isolate_state_dir(case);
    let root = guard.path().to_owned();
    fs::write(root.join(MEMBERS[0]), row("q100.1")).unwrap();
    fs::write(root.join(MEMBERS[2]), BAD).unwrap();
    let said = goes(&root, &[]);
    assert_eq!((archives(&root).len(), said["feed"].clone()), (1, json!([])), "control: one quarantine is as before");
    let intent = Intent::decode(&fs::read(archives(&root)[0].join(INTENT_FILE)).unwrap()).unwrap();
    (guard, root, format!("qQ{}.7", intent.boot_generation))
}
/// The Feed names the folder that was set aside and how many rows lie in it.
fn told(said: &Value, root: &Path, rows: &str) {
    let aside: Vec<_> = fs::read_dir(root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("queue-set-aside-")).collect();
    let feed = said["feed"].as_array().unwrap();
    assert!(!aside.is_empty(), "nothing was set aside");
    for name in aside {
        assert_eq!(feed.iter().filter(|r| r.as_str().unwrap().contains(&name) && r.as_str().unwrap().contains(&format!("메시지 {rows}건"))).count(), 1, "{name}, {rows}: {said}");
    }
}

#[test]
fn qholdstart_a_healthy_queue_starts_as_before() {
    let guard = crate::delivery::tests::isolate_state_dir("qhold-healthy");
    fs::write(guard.path().join(MEMBERS[0]), row("q100.1")).unwrap();
    let said = goes(guard.path(), &["q100.1"]);
    assert_eq!((archives(guard.path()).len(), said["feed"].clone()), (0, json!([])));
}

#[test]
fn qholdstart_a_second_damage_is_a_second_quarantine() {
    let (_guard, root, _) = after_one("qhold-a");
    fs::write(root.join(MEMBERS[0]), BAD).unwrap();
    told(&goes(&root, &[]), &root, "1");
    assert_eq!(archives(&root).len(), 1);
    // and the next start is an ordinary one
    assert_eq!(goes(&root, &[])["feed"].as_array().unwrap().len(), 1);
}

#[test]
fn qholdstart_b_a_row_of_0_15_5_is_delivered() {
    let (_guard, root, _) = after_one("qhold-b");
    fs::write(root.join(MEMBERS[0]), row("q1900000000.9")).unwrap();
    told(&goes(&root, &["q1900000000.9"]), &root, "1");
}

#[test]
fn qholdstart_c_a_state_folder_from_a_copy_starts() {
    let (_guard, old, id) = after_one("qhold-c");
    fs::write(old.join(MEMBERS[0]), row(&id)).unwrap();
    let guard = crate::delivery::tests::isolate_state_dir("qhold-c-new");
    let root = guard.path();
    let folder = root.join(archives(&old)[0].file_name().unwrap());
    fs::create_dir(&folder).unwrap();
    for (from, to) in [(old.clone(), root.to_owned()), (archives(&old)[0].clone(), folder)] {
        for entry in fs::read_dir(from).unwrap().map(|e| e.unwrap()).filter(|e| e.path().is_file()) {
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
    told(&goes(root, &[&id]), root, "1");
}

#[test]
fn qholdstart_d_a_changed_archive_or_two_of_them_end_no_start() {
    let (_guard, root, id) = after_one("qhold-d");
    fs::write(root.join(MEMBERS[0]), row(&id)).unwrap();
    fs::write(archives(&root)[0].join(MEMBERS[2]), b"changed").unwrap();
    told(&goes(&root, &[&id]), &root, "1");

    let (_guard, root, id) = after_one("qhold-d-two");
    fs::write(root.join(MEMBERS[0]), row(&id)).unwrap();
    let (first, second) = (archives(&root)[0].clone(), root.join(format!("{ARCHIVE_PREFIX}second")));
    fs::create_dir(&second).unwrap();
    for entry in fs::read_dir(&first).unwrap().map(|e| e.unwrap()) {
        fs::copy(entry.path(), second.join(entry.file_name())).unwrap();
    }
    told(&goes(&root, &[&id]), &root, "1");
}

#[test]
fn qholdstart_e_an_archive_without_its_record_ends_no_start() {
    let guard = crate::delivery::tests::isolate_state_dir("qhold-e");
    let root = guard.path();
    fs::write(root.join(MEMBERS[0]), row("q100.1")).unwrap();
    fs::create_dir(root.join(format!("{ARCHIVE_PREFIX}cut-short"))).unwrap();
    told(&goes(root, &["q100.1"]), root, "0");
}

#[test]
fn qholdstart_f_an_alert_file_that_cannot_be_read_ends_no_start() {
    let guard = crate::delivery::tests::isolate_state_dir("qhold-f");
    let root = guard.path();
    fs::write(root.join(MEMBERS[0]), BAD).unwrap();
    fs::create_dir(root.join(crate::alert_route::PENDING_FILE)).unwrap();
    goes(root, &[]);
    assert_eq!(archives(root).len(), 1);
}

/// Another process holds a lock in the state folder: it may still write there, so nothing is moved. The lane runs, says why, and the next
/// start after the lock is free lets the queue go.
#[test]
fn qholdstart_g_a_foreign_lock_holds_the_queue_and_not_the_start() {
    let guard = crate::delivery::tests::isolate_state_dir("qhold-g");
    let root = guard.path();
    fs::write(root.join(MEMBERS[0]), BAD).unwrap();
    let other = lock(root, "other.lock");
    let said = start(root);
    assert!(said["held"].as_str().is_some_and(|why| why.contains("other.lock")), "the true reason is missing: {said}");
    assert_eq!((said["takes"].clone(), kept(root)), (json!(false), vec![BAD.to_vec()]), "{said}");
    let aside = fs::read_dir(root).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("queue-set-aside-"));
    assert!(!aside, "a sound folder was set aside beside a foreign lock");
    assert_eq!(said["feed"].as_array().unwrap().iter().filter(|r| r.as_str().unwrap().contains("other.lock")).count(), 1, "{said}");
    // let go by word: a child that another test is just starting may hold a copy of the open file for a moment
    assert_eq!(unsafe { libc::flock(other.as_raw_fd(), libc::LOCK_UN) }, 0);
    goes(root, &[]);
}

/// A quarantine that could not be finished, because a file came back under its old name: not the same failure at every start.
#[test]
fn qholdstart_h_a_failed_quarantine_does_not_hold_the_queue_for_ever() {
    let (_guard, root, _) = after_one("qhold-h");
    let file = archives(&root)[0].join(INTENT_FILE);
    let mut intent = Intent::decode(&fs::read(&file).unwrap()).unwrap();
    intent.state = State::Incomplete;
    intent.custody_witness = None;
    intent.fault = Some(Fault { file: MEMBERS[0].into(), error: "could not verify source and archive custody".into(), cause: Cause::Unknown });
    fs::write(&file, serde_json::to_vec(&intent).unwrap()).unwrap();
    fs::write(root.join(MEMBERS[0]), row("q1900000000.9")).unwrap();
    told(&goes(&root, &["q1900000000.9"]), &root, "1");
}

/// The daemon died between the last two writes of a quarantine: complete, but not yet witnessed. Then a file came back under its old name,
/// or one in the archive changed. The start that finds it holds the queue and says why; the next one is an ordinary one.
#[test]
fn qholdstart_i_a_quarantine_cut_before_its_witness_does_not_hold_the_queue_for_ever() {
    for changed in [false, true] {
        let (_guard, root, _) = after_one(if changed { "qhold-i-changed" } else { "qhold-i-back" });
        let folder = archives(&root)[0].clone();
        let mut intent = Intent::decode(&fs::read(folder.join(INTENT_FILE)).unwrap()).unwrap();
        assert!(intent.state == State::Complete && intent.custody_witness.take().is_some(), "premise: a finished quarantine");
        fs::write(folder.join(INTENT_FILE), serde_json::to_vec(&intent).unwrap()).unwrap();
        let rows: &[&str] = if changed { &[] } else { &["q1900000000.9"] };
        if changed {
            fs::write(folder.join(MEMBERS[2]), b"changed").unwrap();
        } else {
            fs::write(root.join(MEMBERS[0]), row(rows[0])).unwrap();
        }
        let first = start(&root);
        assert!(first["held"].is_string(), "premise, changed {changed}: the archive cannot be proven: {first}");
        told(&goes(&root, rows), &root, "1");
    }
}

/// Control: a witnessed record is history. What fails after the witness is told, and never written into it.
#[test]
fn qholdstart_i_a_witnessed_record_is_never_rewritten() {
    let (_guard, root, _) = after_one("qhold-i-witness");
    let folder = archives(&root)[0].clone();
    let before = fs::read(folder.join(INTENT_FILE)).unwrap();
    let intent = Intent::decode(&before).unwrap();
    assert!(intent.custody_witness.is_some(), "premise: witnessed");
    let runtime = Runtime::new(BootAttempt::new(Instant::now()), folder.clone(), intent.clone(), AlertDispositions::default(), "3".repeat(32), true);
    let fault = Fault { file: MEMBERS[0].into(), error: "a file came back".into(), cause: Cause::Unknown };
    runtime.record_custody_fault(&native::NativeFs::new(), &intent, &io::Error::new(io::ErrorKind::InvalidData, fault), Instant::now);
    assert_eq!(fs::read(folder.join(INTENT_FILE)).unwrap(), before, "the history was rewritten");
}

/// The first try meets a lock that is only passing, the second one the folder that failed before: this start sets it aside, not the next one.
#[test]
fn qholdstart_j_a_passing_lock_does_not_leave_the_failed_folder_to_the_next_start() {
    let (_guard, root, _) = after_one("qhold-j");
    let file = archives(&root)[0].join(INTENT_FILE);
    let mut intent = Intent::decode(&fs::read(&file).unwrap()).unwrap();
    intent.state = State::Incomplete;
    intent.custody_witness = None;
    intent.fault = Some(Fault { file: MEMBERS[0].into(), error: "could not verify source and archive custody".into(), cause: Cause::Unknown });
    fs::write(&file, serde_json::to_vec(&intent).unwrap()).unwrap();
    let (owned, mut tries, mut told) = (lock(&root, "test.lock"), 0, Vec::new());
    let selected = started(&root, &mut told, || {
        tries += 1;
        if tries == 1 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        prepare_startup(&root, &root.join("test.sock"), Some(&owned))
    });
    assert!(matches!(selected, Ok(Startup::Ordinary(_))), "the queue is held: {:?}", selected.err());
    assert_eq!((tries, told.len()), (3, 1), "{told:?}");
}
