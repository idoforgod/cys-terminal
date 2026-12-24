use super::*;
use std::time::Instant;

fn short() -> Limits {
    Limits { run: Duration::from_millis(800), grace: Duration::from_millis(800) }
}
#[cfg(unix)]
fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("hidden-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[cfg(unix)]
fn sh(script: &str) -> Command {
    let mut c = Command::new("/bin/sh");
    c.args(["-c", script]);
    c
}
/// a process that is gone, or ended and waits to be reaped, counts as ended after two seconds at most
#[cfg(unix)]
fn ended(pid_file: &std::path::Path) -> bool {
    let pid: i32 = std::fs::read_to_string(pid_file).unwrap().trim().parse().unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        // SAFETY: signal 0 only asks whether the process is there
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[cfg(unix)]
#[test]
fn h1_what_it_reads_goes_in_and_its_answer_comes_back() {
    assert_eq!(run(sh("cat"), Some("hello"), short()), Ok("hello".into()));
    assert_eq!(run(sh("cat; echo end"), None, short()), Ok("end".into()), "stdin is closed when nothing is given");
}

#[cfg(unix)]
#[test]
fn h2_over_its_limit_the_whole_tree_ends() {
    let d = dir("h2");
    let kid = d.join("kid");
    // both ignore TERM: only the hard end after the grace ends them
    let start = Instant::now();
    let r = run(sh(&format!("trap '' TERM; sleep 300 & echo $! > {}; sleep 300", kid.display())), None, short());
    assert!(r.as_ref().is_err_and(|e| e.contains("limit")), "{r:?}");
    assert!(start.elapsed() < Duration::from_secs(120), "it waited {:?}", start.elapsed()); // wallclock: guard about 2 s when it works; a tree that is not ended lasts 300 s
    assert!(ended(&kid), "a child of the call is still running");
}

#[cfg(unix)]
#[test]
fn h3_it_is_asked_to_end_before_it_is_ended() {
    let d = dir("h3");
    let term = d.join("term");
    let r = run(sh(&format!("trap 'echo gentle > {}; exit 0' TERM; sleep 300 & wait", term.display())), None, short());
    assert!(r.is_err(), "{r:?}");
    assert_eq!(std::fs::read_to_string(&term).unwrap_or_default().trim(), "gentle", "it was not asked first");
}

#[cfg(unix)]
#[test]
fn h4_what_a_finished_call_leaves_behind_ends_too() {
    let d = dir("h4");
    let kid = d.join("kid");
    let r = run(sh(&format!("sleep 300 & echo $! > {}; echo done", kid.display())), None, short());
    assert_eq!(r, Ok("done".into()));
    assert!(ended(&kid), "the call left a child running");
}

#[cfg(unix)]
#[test]
fn h5_one_at_a_time() {
    let d = dir("h5");
    let log = d.join("log");
    let script = format!("echo s >> {0}; sleep 0.3; echo e >> {0}; echo ok", log.display());
    let two: Vec<_> = (0..2).map(|_| {
        let s = script.clone();
        std::thread::spawn(move || run(sh(&s), None, short()))
    }).collect();
    for t in two {
        assert_eq!(t.join().unwrap(), Ok("ok".into()));
    }
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "s\ne\ns\ne\n", "two hidden calls ran at the same time");
}

/// row 13: the pack merge reaches claude only through the hidden child, whose grade hides the window on Windows
#[test]
fn r13_the_pack_merge_calls_claude_only_hidden_and_without_a_window() {
    let cys = include_str!("bin/cys.rs");
    let at = cys.find("fn ai_three_way_merge(").expect("the merge function is gone");
    let body = &cys[at..at + cys[at..].find("\n}\n").unwrap()];
    assert!(body.contains("hidden::run("), "the merge does not go through the hidden child");
    assert!(!body.contains(".spawn()"), "the merge still starts claude itself");
    let hidden = include_str!("hidden.rs");
    let prod = &hidden[..hidden.find("#[cfg(test)]").unwrap()];
    assert!(prod.contains(".spawn_policy(ChildLifetime::GroupScoped)"), "the hidden child has no window grade");
    assert!(include_str!("lib.rs").contains("ChildLifetime::GroupScoped => WIN_CREATE_NEW_PROCESS_GROUP | WIN_CREATE_NO_WINDOW"));
}
