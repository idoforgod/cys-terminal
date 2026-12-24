//! Row 82: the file with his answer and the calls, by itself. The runs are in `renewal_tests.rs`, the card and his line in the daemon.
use super::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rules-usage-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Ticket 5: below an agent a yes is refused, and he reads where it counts. A no from there takes a yes back and answers nothing for him.
#[test]
fn ub_red_a_seat_gives_no_yes_and_answers_nothing_for_him() {
    let home = dir("seat");
    let why = command_from(&home, Some(true), false).expect_err("a seat gave the yes");
    assert!(why.contains(LATER), "{why}");
    command_from(&home, Some(false), false).unwrap();
    assert_eq!(word(&home), None, "a seat's no took the question away from him");
    assert!(ask_once(&home, || true).unwrap());
    command_from(&home, Some(true), true).unwrap();
    assert_eq!(word(&home), Some(true), "his own terminal");
    assert!(command_from(&home, Some(true), false).is_ok(), "a yes that stands already is only shown");
    command_from(&home, Some(false), false).unwrap();
    assert_eq!(word(&home), Some(false));
}

/// Two daemons at the same moment: one card, and not one call more than the ceiling.
#[test]
fn ub_red_two_at_the_same_time_keep_one_count() {
    let home = dir("two");
    let shown = std::sync::atomic::AtomicUsize::new(0);
    let out = std::thread::scope(|s| {
        let both: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    let asked = ask_once(&home, || {
                        shown.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        true
                    });
                    answer(&home, true, "card").unwrap();
                    let l = leave(&home, "the same run", 1).unwrap();
                    asked.unwrap();
                    (0..20).filter(|_| l.call().is_ok()).count()
                })
            })
            .collect();
        both.into_iter().map(|t| t.join().unwrap()).sum::<usize>()
    });
    assert_eq!((out, shown.into_inner()), (RUN, 1));
}

/// What cannot be written down does not go out.
#[test]
fn ub_red_a_call_that_cannot_be_written_is_refused() {
    let home = dir("unwritten");
    answer(&home, true, "card").unwrap();
    let l = leave(&home, "a run", 3).unwrap();
    l.call().unwrap();
    std::fs::rename(home.join(FILE), home.join("away")).unwrap();
    std::fs::create_dir(home.join(FILE)).unwrap();
    assert!(l.call().is_err());
    assert!(matches!(l.refused(), Some(Refused::File(_))), "{:?}", l.refused());
    assert_eq!(word(&home), None);
    assert!(leave(&home, "a run", 3).is_err() && ask_once(&home, || true).is_err());
}

#[test]
fn ub_red_a_call_older_than_seven_days_makes_room() {
    let home = dir("days");
    let now = crate::living_rules::renewal::now();
    let calls = |at: u64| vec![Call { at, run: "a run".into() }; RUN];
    let book = |calls| Book { answer: Some(Answer { yes: true, at: 1, by: "card".into() }), asked: Some(1), calls };
    for (at, free) in [(now - SEVEN_DAYS - 5, true), (now - SEVEN_DAYS + 3600, false), (now + 3600, false)] {
        store(&home, FILE, &serde_json::to_string(&book(calls(at))).unwrap(), crate::pack::Place::Replace).unwrap();
        assert_eq!(leave(&home, "a run", 1).is_ok(), free, "{at} at {now}");
    }
}

/// The words he says yes to hold the figures that are kept, and name the one place.
#[test]
fn ub_ctl_the_question_says_what_is_kept() {
    let said = limits();
    assert!(said.contains(&format!("{RUN}번")) && said.contains(&format!("{WEEK}번")) && said.contains("60%") && said.ends_with(LATER), "{said}");
    assert!(LATER.contains("마스터의 창") && LATER.contains("규칙 다듬기 허락") && LATER.contains("규칙 다듬기 중지"));
}
