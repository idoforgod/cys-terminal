//! A4578 A5 P5, rows 34, 35 and the intent writer (M3) (HEAD-RULING-A5-P5-697.md, 33282e28), worker-5 703.
//! DANGER 1: `factory_reset::stop_daemons_and_unregister` collects every cysd of this machine and kills it - no test calls it.
//! DANGER 2: `launchctl` with a lane's real label reaches a live lane - row 34 runs in a child whose PATH holds a fake only.
#![cfg(all(test, unix))]
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("a5p5-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A lane plist in the file `com.cysjavis.cysd.<file>.plist`, with the Label of `lane` and `program`.
#[cfg(target_os = "macos")]
fn plist(dir: &Path, file: &str, lane: &str, program: &Path) -> PathBuf {
    let p = crate::launchd::LanePlist { lane, daemon: program, log: &dir.join("l"), home: dir, socket: &dir.join("s"), pack: dir, account: None };
    let path = dir.join(format!("com.cysjavis.cysd.{file}.plist"));
    std::fs::write(&path, crate::launchd::render_lane_plist(&p)).unwrap();
    path
}

const CHILD: &str = "CYS_A4578_P5_RESET_DIR";

/// The child of row 34: the label part of the factory reset on the folder in CHILD; its answer goes to <folder>/answer.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "child process of row 34; a no-op unless it starts it"]
fn a4578_c3_reset_child() {
    let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else { return };
    let answer = match std::env::var("CYS_A4578_P5_LANE") {
        Ok(lane) => format!("{:?}", crate::launchd::remove_lane_service(&lane)),
        _ => format!("{:?}", crate::launchd::boot_out_lane_services(&dir)),
    };
    std::fs::write(dir.join("answer"), answer).unwrap();
}

/// `remove_lane_service("dept-1")` in a child whose only launchctl is `fake` (sh; `$1` = the verb, `$l` = the label), at most `secs` s:
/// its answer ("" = it did not end) and the calls of the fake. No plist lies in its HOME.
#[cfg(target_os = "macos")]
fn service_off(tag: &str, fake: &str, secs: u64) -> (String, String) {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new(tag);
    let bin = d.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("launchctl"), format!("#!/bin/sh\necho \"$*\" >> '{0}/marks'\ncd '{0}'\nl=\"${{2##*/}}\"\n{fake}\n", d.0.display())).unwrap();
    std::fs::set_permissions(bin.join("launchctl"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["a4578_a5_p5_tests::a4578_c3_reset_child", "--exact", "--ignored", "--test-threads=1"])
        .env_clear()
        .env("PATH", &bin) // the fake only: no real launchctl can be found
        .env("HOME", &d.0)
        .env(CHILD, &d.0)
        .env("CYS_A4578_P5_LANE", "dept-1")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while c.try_wait().unwrap().is_none() && std::time::Instant::now() < end { // wallclock: guard the child ends by itself: f5a's fakes answer at once, f13's silent one meets the product's 60 s cap (f13 waits 85 s); the bound only ends a hang
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = (c.kill(), c.wait());
    let read = |n: &str| std::fs::read_to_string(d.0.join(n)).unwrap_or_default();
    (read("answer"), read("marks"))
}

/// F-5a (review round 1). The plist is gone, the job is still loaded: launchctl is asked; a cysd goes, another program stays and is
/// said, no answer is an error. 2f325234: without a plist nothing is asked and the answer is "there is none".
#[cfg(target_os = "macos")]
#[test]
fn a4578_p5r1_f5a_a_loaded_job_without_its_plist_is_asked_for() {
    let job = |program: &str| format!("case \"$1\" in bootout) : > gone; exit 0 ;; print) [ -e gone ] && exit 113; echo '\tprogram = {program}'; echo '\tpid = 7'; exit 0 ;; esac; exit 5");
    let (a, marks) = service_off("f5-ours", &job("/Applications/cys.app/Contents/MacOS/cysd"), 30);
    assert!(marks.contains("bootout gui/") && marks.contains("com.cysjavis.cysd.dept-1"), "a loaded job without a plist was never asked for: {a} {marks:?}");
    assert_eq!(a, "Ok(true)");
    let (a, marks) = service_off("f5-other", &job("/usr/bin/true"), 30);
    assert!(a.starts_with("Err") && a.contains("/usr/bin/true") && !marks.contains("bootout"), "a job of another program: {a} {marks:?}");
    let (a, _) = service_off("f5-none", "[ \"$1\" = print ] && exit 113; exit 5", 30);
    assert_eq!(a, "Ok(false)", "CONTROL: no plist and no job");
    let (a, _) = service_off("f5-mute", "exit 5", 30);
    assert!(a.starts_with("Err"), "no readable answer was taken for \"there is none\": {a}");
}

/// F-13 (review round 1). One deadline of 60 s for all questions about one service: a launchctl that says nothing holds the watcher no
/// longer. 2f325234: 200 questions of 10 s each.
#[cfg(target_os = "macos")]
#[test]
fn a4578_p5r1_f13_a_launchctl_that_says_nothing_ends_in_60_s() {
    let t = std::time::Instant::now();
    // the first question is answered (a cysd is loaded), then silence
    let (a, _) = service_off("f13", "if [ \"$1\" = print ] && [ ! -e asked ]; then : > asked; echo 'program = /x/cysd'; exit 0; fi; exec /bin/sleep 600", 85);
    assert!(a.contains("still in launchd"), "still asking after {} s: {a:?}", t.elapsed().as_secs());
    assert!(t.elapsed().as_secs() >= 50, "it gave up before a lane's own stop (44 s) can end: {:?}", t.elapsed()); // wallclock: guard a lower bound: a slow machine only makes it longer
}

/// F-6 (review round 1). Two writers of two lanes at once: both words are there. On this Mac that held before too (flock); the fault
/// was Windows, where nothing was locked: the second half pins that both writers take the same lock on every OS. Windows: not run.
#[test]
fn a4578_p5r1_f6_two_writers_of_two_lanes_lose_no_word() {
    let d = Dir::new("two");
    let f = d.0.join("lane-intent.json");
    let jobs: Vec<_> = ["a", "b"].into_iter().map(|l| { let f = f.clone(); std::thread::spawn(move || (0..25).for_each(|_| crate::lane::set_owner_intent(&f, l, "deleted").unwrap())) }).collect();
    jobs.into_iter().for_each(|j| j.join().unwrap());
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!((&v["lanes"]["a"]["generation"], &v["lanes"]["b"]["generation"]), (&json!(25), &json!(25)), "a word was lost: {v}");
    let part = |src: &str, from: &str| { let i = src.find(from).unwrap(); src[i..i + src[i..].find("\n}\n").unwrap()].to_string() };
    for (what, body) in [("lane.rs", part(include_str!("lane.rs"), "pub fn set_owner_intent(")), ("lane_watch.rs", part(include_str!("bin/cysd/lane_watch.rs"), "pub(crate) fn lock("))] {
        assert!(body.contains(".try_lock()") && !body.contains("cfg(unix)"), "{what}: the intent lock is taken on unix only");
        assert!(body.contains(".write(true)") && !body.contains(".append(true)"), "{what}: Windows cannot lock a file opened for append");
    }
}

/// Row 34 (condition 3, M5). The factory reset takes every lane label of ours out of launchd, measured as gone, before it kills any
/// cysd; the files stay for the end (a reset that fails keeps them). One label that stays loaded = an error with its name.
/// v0.15.5: only the base label goes.
#[cfg(target_os = "macos")]
#[test]
fn a4578_c3_factory_reset_boots_out_every_cysd_label() {
    use std::os::unix::fs::PermissionsExt;
    for stuck in [false, true] {
        let d = Dir::new(if stuck { "reset-s" } else { "reset" });
        let (cysd, bin) = (d.0.join("cysd"), d.0.join("bin"));
        std::fs::write(&cysd, "").unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let files = [plist(&d.0, "dept-1", "dept-1", &cysd), plist(&d.0, "dept-2", "dept-2", &cysd)];
        plist(&d.0, "foreign", "someone-else", &cysd);
        let fake = format!(
            "#!/bin/sh\necho \"$*\" >> '{0}/marks'\nl=\"${{2##*/}}\"\ncase \"$1\" in\n  bootout) [ \"$l\" = \"{1}\" ] || : > '{0}'/\"gone.$l\"; exit 0 ;;\n  \
             print) [ -e '{0}'/\"gone.$l\" ] && exit 113; echo 'state = running'; exit 0 ;;\nesac\nexit 5\n",
            d.0.display(),
            if stuck { "com.cysjavis.cysd.dept-2" } else { "none" }
        );
        std::fs::write(bin.join("launchctl"), fake).unwrap();
        std::fs::set_permissions(bin.join("launchctl"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let st = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["a4578_a5_p5_tests::a4578_c3_reset_child", "--exact", "--ignored", "--test-threads=1"])
            .env_clear()
            .env("PATH", &bin) // the fake only: no real launchctl can be found
            .env("HOME", &d.0)
            .env(CHILD, &d.0)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        let read = |n: &str| std::fs::read_to_string(d.0.join(n)).unwrap_or_default();
        let (marks, answer) = (read("marks"), read("answer"));
        assert!(st.success() && !answer.is_empty(), "CONTROL: the child did not run");
        let never: Vec<&str> = ["dept-1", "dept-2"].into_iter().filter(|l| !marks.lines().any(|m| m.starts_with("bootout") && m.ends_with(&format!("cysd.{l}")))).collect();
        assert!(never.is_empty(), "lane labels never booted out: {never:?}");
        assert!(!marks.contains("foreign") && !marks.contains("someone-else"), "a label that is not ours was touched:\n{marks}");
        assert!(files.iter().all(|f| f.exists()), "the files go at the end of the reset, not here");
        assert_eq!(answer.starts_with("Err"), stuck, "{answer}");
        assert!(!stuck || answer.contains("com.cysjavis.cysd.dept-2"), "{answer}");
    }
    let src = include_str!("factory_reset.rs"); // the wiring, by reading: the labels first, then the machine-wide scan
    let i = src.find("pub fn stop_daemons_and_unregister").unwrap();
    let (body, end) = (&src[i..], src[i..].find("\n}\n").unwrap());
    let at = |t: &str| body[..end].find(t);
    assert!(at("boot_out_lane_services(").is_some_and(|b| b < at("scan_cysd_pids()").unwrap()), "the labels do not go before the kill");
}

/// Row 35 (condition 3, M1; p5/M1-NSIS-703.md), a source pin; a real Windows uninstall is not run. The task `cysd` goes in a real
/// uninstall only: not in an update, and not when an installer started by hand runs the old uninstaller (no update flag then, but
/// it runs in place, beside cysd.exe). v0.15.5: the task stays behind.
#[test]
fn a4578_c3_nsis_uninstall_deletes_the_cysd_task() {
    let src = include_str!("../src-tauri/nsis-hooks.nsh");
    let i = src.find("!macro NSIS_HOOK_PREUNINSTALL").unwrap();
    let body: Vec<&str> = src[i..i + src[i..].find("!macroend").unwrap()].lines().map(str::trim).collect();
    let task = body.iter().position(|l| *l == "nsExec::Exec 'schtasks /Delete /TN cysd /F'").expect("the uninstaller leaves the task cysd behind");
    assert_eq!(body[task - 2], "${If} $UpdateMode <> 1", "an update loses the task");
    assert_eq!(body[task - 1], "${AndIfNot} ${FileExists} \"$EXEDIR\\cysd.exe\"", "an upgrade by hand loses the task");
    assert!(body[task..].iter().any(|l| l.starts_with("nsExec::Exec 'taskkill")), "the task goes before the kills, else it starts cysd again");
    assert_eq!(src.matches("schtasks").count(), 1, "one place only");
}

/// M3: the one writer of the owner's word. A missing file or record is normal and is made; generation + 1 each time; the other
/// keys and lanes stay; "rollback" is a delete by the tool itself; an unreadable file stays as it is and the error says what to do.
#[test]
fn a4578_c3_the_owners_word_is_written_under_the_lock_and_never_over_a_broken_file() {
    let d = Dir::new("intent");
    let f = d.0.join("lane-intent.json");
    let set = |lane: &str, word: &str| crate::lane::set_owner_intent(&f, lane, word);
    let rec = |lane: &str| serde_json::from_str::<Value>(&std::fs::read_to_string(&f).unwrap_or_default()).unwrap_or_default()["lanes"][lane].clone();
    set("a", "deleted").expect("a missing file is normal");
    assert_eq!((&rec("a")["intent"], &rec("a")["generation"], &rec("a")["by"]), (&json!("deleted"), &json!(1), &json!("owner")), "no record was made");
    let old = json!({"version": 1, "lanes": {"b": {"intent": "running", "generation": 4, "socket": "/s", "by": "base", "since": 1}, "c": {"intent": "stopped", "generation": 2}}});
    std::fs::write(&f, old.to_string()).unwrap();
    set("new", "deleted").expect("a missing record is normal");
    set("b", "deleted").unwrap();
    assert_eq!((&rec("b")["intent"], &rec("b")["generation"], &rec("b")["socket"]), (&json!("deleted"), &json!(5), &json!("/s")));
    assert!(rec("b")["since"].as_u64().is_some_and(|t| t > 1_700_000_000), "since: {}", rec("b"));
    assert_eq!(rec("c"), old["lanes"]["c"], "another lane was changed");
    set("b", "running").unwrap();
    assert_eq!((&rec("b")["intent"], &rec("b")["generation"]), (&json!("running"), &json!(6)));
    set("b", "rollback").unwrap();
    assert_eq!((&rec("b")["intent"], &rec("b")["by"]), (&json!("deleted"), &json!("rollback")));
    assert!(set("b", "sleeping").is_err(), "an unknown word was written");
    std::fs::write(&f, "{ broken").unwrap();
    let e = set("b", "deleted").expect_err("an unreadable file was taken for an empty one");
    assert!(e.contains("lane-intent.json") && e.contains("nothing was"), "the error does not say what to do: {e}");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ broken", "the broken file was written over");
}
