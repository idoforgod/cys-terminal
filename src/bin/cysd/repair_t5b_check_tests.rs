//! RULINGS CM3 — `production_check` hands T5b's runner the PACK root, so a target with a folder is
//! checked at `<pack>/<rel>` (before CM3: `<pack>/hooks/hooks/x.sh`, never found).

use std::path::PathBuf;
use cys::repair::rehearsal::{CheckRequest, CheckResult};
use cys::repair::types::RepairError;

// Windows has no hook replay child. Script its effects on real scratch files
// while retaining the caller's snapshots, repeat, filing and refusal logic.
pub(crate) enum Effect {
    Write,
    WriteOnce,
    Remove,
    FailRepeat,
    FailFourthEvent,
}

struct Replay {
    pack: PathBuf,
    effect: Effect,
    calls: usize,
}

thread_local! {
    static REPLAY: std::cell::RefCell<Option<Replay>> = const { std::cell::RefCell::new(None) };
    static SCRIPTED: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(windows)) };
}

pub(crate) struct HookScope;

impl Drop for HookScope {
    fn drop(&mut self) {
        REPLAY.with(|slot| slot.borrow_mut().take());
    }
}

pub(crate) fn hooks(pack: &std::path::Path, effect: Effect) -> HookScope {
    if SCRIPTED.get() {
        REPLAY.with(|slot| {
            let replay = Replay { pack: pack.to_owned(), effect, calls: 0 };
            assert!(slot.borrow_mut().replace(replay).is_none());
        });
    }
    HookScope
}

#[cfg(unix)]
pub(crate) fn exercise_windows_fixture(run: impl FnOnce()) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            SCRIPTED.set(false);
        }
    }
    let _reset = Reset;
    SCRIPTED.set(true);
    run();
}

pub(crate) fn run_check_observed(req: &CheckRequest) -> (Result<CheckResult, RepairError>, bool) {
    use std::io::Write;
    REPLAY.with(|slot| {
        let mut script = slot.borrow_mut();
        let target = req.scratch_root.join(&req.entry_rel);
        // Keep the real execution plan on the repeat after a target vanishes.
        let Some(run) = script.as_mut().filter(|_| target.is_file()) else {
            return cys::repair::rehearsal::run_check_observed(req);
        };
        let live = run.pack.join("hooks/guard.sh");
        let write = || {
            let mut f = std::fs::OpenOptions::new().append(true).open(&live).unwrap();
            writeln!(f, "x").unwrap();
        };
        run.calls += 1;
        match run.effect {
            Effect::Remove => std::fs::remove_file(target).unwrap(),
            Effect::Write => write(),
            Effect::WriteOnce if run.calls == 1 => write(),
            Effect::WriteOnce => {}
            Effect::FailRepeat => match req.entry_rel.as_str() {
                "hooks/grill-arm.sh" => write(),
                "hooks/appbuild-gate.sh" if run.calls > 1 => {
                    return (Ok(CheckResult::Fail("repeat failed".into())), false);
                }
                "hooks/appbuild-gate.sh" => {}
                other => panic!("unexpected target {other}"),
            },
            Effect::FailFourthEvent => {
                let events = cys::repair::rehearsal::check_for(&req.entry_rel).1;
                let plan = cys::repair::replay::PassPlan::default();
                plan.plan(events.split(',').count());
                let count = run.pack.parent().unwrap().join("runs");
                let mut n: usize = std::fs::read_to_string(&count).map_or(0, |v| v.parse().unwrap());
                for _ in events.split(',') {
                    n += 1;
                    std::fs::write(&count, n.to_string()).unwrap();
                    plan.record(true);
                    if n == 4 {
                        return (Ok(CheckResult::Fail("fourth event failed".into())), plan.complete());
                    }
                    if n == 3 {
                        write();
                    }
                }
                return (Ok(CheckResult::Pass), plan.complete());
            }
        }
        (Ok(CheckResult::Pass), true)
    })
}

fn pack(name: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // RULINGS DE6: inside the replay's own scratch base, never HOME
    let p = cys::repair::rehearsal::scratch_base()
        .join("tests.nosync")
        .join(format!("cm3-{name}-{n}-{}", std::process::id()))
        .join("pack");
    std::fs::create_dir_all(p.join("hooks")).unwrap();
    p
}

#[test]
fn production_check_finds_a_rel_with_a_folder() {
    let p = pack("cm3");
    // JSON exercises the nested path without a bundled shell next to the test exe.
    let check = |rel: &str, good: &str, bad: &str| {
        let file = p.join(rel);
        let run = |text: &str| {
            std::fs::write(&file, text).unwrap();
            super::production_check(rel, &file, std::time::Duration::from_secs(30))
                .expect("the runner answers")
        };
        let ok = run(good);
        assert!(ok.passed, "valid {rel} failed its check: {}", ok.failure);
        let broken = run(bad);
        assert!(!broken.passed && !broken.timed_out, "broken {rel} must fail its check");
    };
    check("hooks/x.json", "{}", "{");
    #[cfg(unix)]
    check("hooks/x.sh", "#!/bin/sh\nif true; then echo ok; fi\n", "#!/bin/sh\nif true; then echo ok\n");
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// RULINGS CZ3 / DE1: the worker's `check` runs inside the scoped after-run comparison too — a hook
/// whose replay writes another live listed file of the pack on every run fails the check with the
/// comparison's sentence.
#[test]
fn production_check_finds_a_check_writing_the_live_pack() {
    let p = pack("cz3");
    let _hooks = hooks(&p, Effect::Write);
    let live = p.join("hooks/guard.sh");
    std::fs::write(&live, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::write(
        p.join("hooks/appbuild-gate.sh"),
        format!("#!/bin/sh\nprintf 'x\\n' >> '{}'\nexit 0\n", live.display()),
    )
    .unwrap();
    let r = super::production_check(
        "hooks/appbuild-gate.sh",
        &p.join("hooks/appbuild-gate.sh"),
        std::time::Duration::from_secs(30),
    )
    .expect("the runner answers");
    assert!(!r.passed);
    assert!(r.failure.contains("다시 썼습니다"), "{}", r.failure);
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// RULINGS GR6 — through the production wrapper: a one-off finding (the check's replay writes a live
/// listed file in its first run only — the repeat does not write it again → "noted") whose intake row
/// could not be written is NOT passed; the answer says the finding could not be recorded and carries
/// the finding. The same finding with its row written (new, or the existing row of its signature)
/// passes. (The old wrapper discarded the intake's answer and answered "passed".)
#[test]
fn a_finding_that_could_not_be_recorded_is_not_passed() {
    use super::Filed;
    let one_off = |name: &str| {
        let p = pack(name);
        let live = p.join("hooks/guard.sh");
        std::fs::write(&live, "#!/bin/sh\nexit 0\n").unwrap();
        let marker = p.parent().unwrap().join("wrote-once");
        std::fs::write(
            p.join("hooks/appbuild-gate.sh"),
            format!(
                "#!/bin/sh\nif [ ! -f '{m}' ]; then : > '{m}'; printf 'x\\n' >> '{l}'; fi\nexit 0\n",
                m = marker.display(),
                l = live.display()
            ),
        )
        .unwrap();
        p
    };
    let check = |p: &std::path::Path, answer: Filed| {
        let _hooks = hooks(p, Effect::WriteOnce);
        super::production_check_with(
            "hooks/appbuild-gate.sh",
            &p.join("hooks/appbuild-gate.sh"),
            std::time::Duration::from_secs(30),
            &|_| Some(answer.clone()),
        )
        .expect("the runner answers")
    };
    let p = one_off("gr6-failed");
    let r = check(&p, Filed::Failed("injected: the ledger cannot be written".into()));
    assert!(!r.passed, "a finding that could not be recorded passed");
    assert!(r.failure.contains(super::UNRECORDED_FINDING), "{}", r.failure);
    assert!(r.failure.contains("바뀌었으나"), "the finding travels in the answer: {}", r.failure);
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
    for (name, answer) in [("gr6-new", Filed::New), ("gr6-exists", Filed::Exists)] {
        let p = one_off(name);
        let r = check(&p, answer);
        assert!(r.passed, "{name}: a recorded finding refused: {}", r.failure);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}

/// RULINGS HU1 — through the production wrapper: the first run of the check passes, and the target
/// hook is gone right after it (here the replay itself removes the live file by its absolute path —
/// "another ordinary operation moves or removes the target"). The comparison sees the live change and
/// repeats; the repeat returns at the file check without running anything. The execution plan was fixed
/// before that return, so the repeat is INCOMPLETE and the pass is refused. (The old plan was made
/// after the file check: the repeat read (0, 0) units = "complete", nothing written again → noted, and
/// the first pass's "passed" was kept.)
#[test]
fn a_target_gone_after_the_first_success_refuses_the_pass() {
    let p = pack("hu1");
    let _hooks = hooks(&p, Effect::Remove);
    let target = p.join("hooks/appbuild-gate.sh");
    std::fs::write(
        &target,
        format!("#!/bin/sh\ncat >/dev/null\nrm -f '{}'\nexit 0\n", target.display()),
    )
    .unwrap();
    let r = super::production_check_with(
        "hooks/appbuild-gate.sh",
        &target,
        std::time::Duration::from_secs(30),
        &|_| Some(super::Filed::New),
    )
    .expect("the runner answers");
    assert!(!target.exists(), "target survived the first run: {}", r.failure);
    assert!(!r.passed, "a repeat that never ran kept the first pass");
    assert!(r.failure.contains("끝나지 않아"), "{}", r.failure);
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

#[cfg(unix)]
#[test]
fn windows_hook_fixture_exercises_the_same_check_assertions() {
    exercise_windows_fixture(|| {
        production_check_finds_a_check_writing_the_live_pack();
        a_finding_that_could_not_be_recorded_is_not_passed();
        a_target_gone_after_the_first_success_refuses_the_pass();
    });
}
