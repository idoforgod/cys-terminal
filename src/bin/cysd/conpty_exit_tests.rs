use super::*;
use std::collections::VecDeque;

#[test]
fn u229_fix7_refused_worker_hands_blocking_close_to_daemon_closer() {
    use std::{sync::mpsc, thread, time::Duration};
    static BACKUP: Closer = Closer::new(|_| panic!("unexpected leak"));
    BACKUP.start();
    BACKUP.start();
    let (release, blocked) = mpsc::channel();
    let (entered, started) = mpsc::channel();
    let (returned, done) = mpsc::channel();
    let (closed, finished) = mpsc::channel();
    let console = Console::new((entered, blocked, closed), |(tx, rx, closed)| {
        tx.send(thread::current()).unwrap();
        let _ = rx.recv();
        let _ = closed.send(());
    });
    let caller = thread::spawn(move || {
        // Refusing spawn discards the captured guard on this very thread.
        console.teardown_with(&BACKUP, drop);
        assert!(!console.finish());
        returned.send(()).unwrap();
    });
    let bound = Duration::from_secs(2);
    let owner = started.recv_timeout(bound).expect("no close started");
    let result = done.recv_timeout(bound);
    release.send(()).unwrap();
    finished.recv_timeout(bound).unwrap();
    caller.join().unwrap();
    result.expect("teardown waited for provider flush");
    assert_eq!(owner.name(), Some("conpty-closer"));
    assert!(BACKUP.first.get().is_none());
}

#[test]
fn u229_fix7_unavailable_or_full_never_drops_on_caller_and_records_once() {
    use std::{sync::{Arc, mpsc}, thread, time::Duration};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static RECORDS: AtomicUsize = AtomicUsize::new(0);
    static BACKUP: Closer = Closer::new(|_| { RECORDS.fetch_add(1, Relaxed); });
    let (returned, done) = mpsc::channel();
    let caller = thread::spawn(move || {
        let token = Arc::new(());
        let (tx, _rx) = mpsc::sync_channel(1);
        tx.try_send(Box::new(|| {}) as CloseTask).unwrap();
        for i in 0..2 {
            let console = Console::new(token.clone(), |_| panic!("inline close"));
            console.teardown_with(&BACKUP, drop);
            assert_eq!(Arc::strong_count(&token), i + 2, "handle dropped");
            assert_eq!(BACKUP.first.get(), Some(&"ConPTY closer unavailable"));
            if i == 0 { assert!(BACKUP.queue.set(Some(tx.clone())).is_ok()); }
        }
        returned.send(()).unwrap();
    });
    done.recv_timeout(Duration::from_secs(2)).expect("fallback blocked");
    caller.join().unwrap();
    assert_eq!(RECORDS.load(Relaxed), 1);
}

// The provider keeps a client attached after the root exits. Only closing
// the console unblocks the reader. The observer must never publish for it.
#[test]
fn u229_fix6_deliberate_stop_interrupts_live_client_wait() {
    use std::sync::{mpsc, Arc};
    use std::time::Duration;
    struct Lingering {
        export: bool,
        console: Arc<Console<mpsc::Sender<()>>>,
        waiting: mpsc::Sender<()>,
        drained: mpsc::Receiver<()>,
    }
    impl Provider for Lingering {
        fn wait_for_root(&mut self) -> bool { true }
        fn fence(&mut self) {}
        fn release(&mut self) -> bool { self.export }
        fn drained(&mut self) -> bool {
            self.waiting.send(()).unwrap();
            self.drained.recv().is_ok()
        }
        fn tree_empty(&mut self) -> bool {
            self.waiting.send(()).unwrap();
            self.drained.recv().unwrap();
            false
        }
        fn close(&mut self) { self.console.finish(); }
    }
    for export in [true, false] { // wallclock: guard each wait ends at the message of the other thread; the 5 s only end a wait for a stuck one
        let (closed, eof) = mpsc::channel();
        let console = Console::new(closed, |tx| tx.send(()).unwrap());
        let (waiting, ready) = mpsc::channel();
        let (drain, drained) = mpsc::channel();
        let (publish, event) = mpsc::channel();
        let mut observer = Lingering { export, console: Arc::clone(&console), waiting, drained };
        let reader = std::thread::spawn(move || {
            eof.recv().unwrap();
            drain.send(()).unwrap();
            publish.send(()).unwrap();
            assert_eq!(eof.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected));
        });
        let worker = std::thread::spawn(move || drive(&mut observer));
        let bound = Duration::from_secs(5);
        ready.recv_timeout(bound).unwrap();
        assert!(console.present(), "natural exit closed a live descendant");
        assert!(event.try_recv().is_err());
        console.teardown();
        console.teardown();
        event.recv_timeout(bound).expect("reader exit publication after explicit stop");
        assert!(!console.present());
        reader.join().unwrap();
        worker.join().unwrap();
    }
}

#[test]
fn u229_fix6_close_flush_never_waits_on_the_stop_caller() {
    use std::sync::mpsc;
    use std::time::Duration;
    let (unblock, flush) = mpsc::channel();
    let (returned, done) = mpsc::channel();
    let (closed, observed) = mpsc::channel();
    let console = Console::new((flush, closed), |(flush, closed)| {
        flush.recv().unwrap();
        closed.send(()).unwrap();
    });
    let stop = std::thread::spawn(move || {
        console.teardown();
        assert!(!console.finish(), "observer retained a second close");
        returned.send(()).unwrap();
    });
    let bound = Duration::from_secs(5);
    let result = done.recv_timeout(bound);
    unblock.send(()).unwrap();
    result.expect("stop caller waited for console flush");
    observed.recv_timeout(bound).unwrap();
    stop.join().unwrap();
}

#[test]
fn u229_fix6_natural_live_client_never_authorizes_close() {
    for export in [true, false] {
        let events = observe(true, export, false, &[Some(1), Some(2)]);
        assert!(events.contains(&"live") && !events.contains(&"close"), "{events:?}");
    }
}

#[test]
fn u229_fix6_stop_sites_and_reader_fixture() {
    let state = include_str!("state.rs");
    let gov = include_str!("governance.rs");
    let swap = state.split_once("fn test_release_conpty_on(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(swap.contains("s.teardown_console()"));
    let close = gov.split_once("fn close_surface_effect(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(close.contains("surface.teardown_console()"));
    let stop = include_str!("main.rs").split_once("fn shutdown_cleanup(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(stop.contains("seat.teardown_console()"));
    let rig = gov.split_once("fn r13c_rig(").unwrap().1.split_once("\n    }").unwrap().0;
    assert!(rig.contains("R13C_READER") && rig.contains("WAIT_TIMEOUT"));
}

#[test]
fn u229_fix4_failed_private_job_does_not_refuse_launch() {
    let (child, route) = launch(
        false,
        || Err::<(u32, ()), _>("create"),
        || Ok::<_, ()>(7),
        |why| assert_eq!(why, "create"),
    )
    .unwrap();
    assert_eq!((child, route), (7, Route::Natural));
}

#[test]
fn u229_fix4_nesting_denied_falls_back_once_or_bypasses_jobs() {
    use std::cell::Cell;
    for release in [false, true] {
        let grouped = Cell::new(0);
        let plain = Cell::new(0);
        let warnings = Cell::new(0);
        let (child, route) = launch(
            release,
            || {
                grouped.set(grouped.get() + 1);
                Err::<(u32, ()), _>("nesting")
            },
            || {
                plain.set(plain.get() + 1);
                Ok::<_, ()>(17)
            },
            |_| warnings.set(warnings.get() + 1),
        )
        .unwrap();
        assert_eq!(child, 17);
        assert_eq!(plain.get(), 1);
        assert_eq!(grouped.get(), u32::from(!release));
        assert_eq!(warnings.get(), u32::from(!release));
        assert_eq!(
            route,
            if release {
                Route::Release
            } else {
                Route::Natural
            }
        );
    }
}

#[test]
fn u229_fix4_daemon_job_failure_is_not_sticky() {
    let slot = std::sync::OnceLock::new();
    for (index, parent) in [None, Some(8), None].into_iter().enumerate() {
        let (child, route) = launch(
            false,
            || {
                let handle = once_ready(&slot, || parent).ok_or("parent")?;
                Ok((23, *handle))
            },
            || Ok::<_, ()>(19),
            |_| {},
        )
        .unwrap();
        if index != 0 {
            assert_eq!((child, route), (23, Route::Tracked(8)));
        } else {
            assert_eq!((child, route), (19, Route::Natural));
        }
    }
    assert_eq!(once_ready(&slot, || panic!("cached parent lost")), Some(&8));
}

#[test]
fn u229_fix4_plain_failure_propagates_and_grouped_success_never_retries() {
    assert_eq!(
        launch(
            false,
            || Err::<((), ()), _>("nested"),
            || Err("plain"),
            |_| {}
        ),
        Err("plain")
    );
    assert_eq!(
        launch(
            false,
            || Ok((11, 5)),
            || -> Result<_, ()> { panic!("duplicate") },
            |_| panic!()
        ),
        Ok((11, Route::Tracked(5)))
    );
}

#[test]
fn u229_fix4_persistent_observation_error_retires() {
    let mut calls = 0;
    assert!(!poll_until(
        || {
            calls += 1;
            assert!(calls <= 3, "unbounded retry");
            None
        },
        || {}
    ));
    assert_eq!(calls, 3);
    let mut samples = [None, None, Some(false), None, None, Some(true)].into_iter();
    assert!(poll_until(|| samples.next().unwrap(), || {}));
}

#[test]
fn u229_fix4_reader_has_sole_output_handle_on_error() {
    let state = include_str!("state.rs");
    let reader = &state[state.find("let reader_writer_stop =").unwrap()..];
    let error = &reader[reader.find("Err(e) =>").unwrap()..];
    assert!(state.contains("control.take_output()"));
    assert!(error[..error.find("break;").unwrap()].contains("drop(reader)"));
}

struct Fake {
    signaled: bool,
    export: bool,
    drain: bool,
    active: VecDeque<Option<u32>>,
    log: Vec<&'static str>,
}

impl Provider for Fake {
    fn wait_for_root(&mut self) -> bool {
        self.log.push("wait");
        self.signaled
    }
    fn fence(&mut self) {
        self.log.push("fenced");
    }
    fn release(&mut self) -> bool {
        self.log.push("release");
        self.export
    }
    fn drained(&mut self) -> bool {
        self.log.push("drain");
        self.drain
    }
    fn tree_empty(&mut self) -> bool {
        while let Some(n) = self.active.pop_front() {
            match n {
                None => self.log.push("unknown"),
                Some(0) => {
                    self.log.push("empty");
                    return true;
                }
                _ => self.log.push("live"),
            }
        }
        false
    }
    fn close(&mut self) {
        self.log.push("close");
    }
}

fn observe(signaled: bool, export: bool, drain: bool, active: &[Option<u32>]) -> Vec<&'static str> {
    let mut fake = Fake {
        signaled,
        export,
        drain,
        active: active.iter().copied().collect(),
        log: vec![],
    };
    drive(&mut fake);
    fake.log
}

#[test]
fn u229_fix3_no_exit_proof_even_if_pipe_ended() {
    for export in [true, false] {
        assert_eq!(observe(false, export, true, &[Some(0)]), ["wait"]);
    }
}

#[test]
fn u229_fix3_export_waits_for_final_frame() {
    assert_eq!(
        observe(true, true, true, &[]),
        ["wait", "fenced", "release", "drain", "close"]
    );
    assert_eq!(
        observe(true, true, false, &[Some(1)]),
        ["wait", "fenced", "release", "drain", "live"]
    );
}

#[test]
fn u229_fix3_missing_export_requires_empty_tree() {
    assert!(!proved_empty(None));
    assert!(!proved_empty(Some(1)));
    assert!(proved_empty(Some(0)));
    assert_eq!(
        observe(true, false, false, &[Some(2), None, Some(1)]),
        ["wait", "fenced", "release", "live", "unknown", "live"]
    );
    assert_eq!(
        observe(true, false, false, &[Some(1), None, Some(0)]),
        ["wait", "fenced", "release", "live", "unknown", "empty", "close"]
    );
    assert_eq!(
        observe(true, false, true, &[Some(0)]),
        ["wait", "fenced", "release", "empty", "close"]
    );
}

#[test]
fn u229_fix3_reader_alone_publishes_after_final_chunk() {
    let state = include_str!("state.rs");
    let reader = &state[state.find("let reader_writer_stop =").unwrap()..];
    let reader = &reader[..reader.find("Ok(surface)").unwrap()];
    assert_eq!(reader.matches("surf.exited.store(true").count(), 1);
    assert_eq!(reader.matches("\"surface.exited\"").count(), 1);
    assert!(
        reader.find("daemon.ingest_output(&surf, chunk)").unwrap()
            < reader.find("surf.exited.store(true").unwrap()
    );
    let observer = include_str!("conpty_exit.rs");
    for forbidden in [
        ".exited.store(",
        ".publish(",
        ".kill(",
        "TerminateJobObject",
        "OpenProcess(",
    ] {
        assert!(!observer.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn u229_fix3_old_provider_can_block_in_close_while_reader_drains() {
    use std::sync::mpsc::{self, Receiver, SyncSender};
    use std::time::Duration;
    struct Pipe(SyncSender<Vec<u8>>, Receiver<usize>);
    impl Provider for Pipe {
        fn wait_for_root(&mut self) -> bool {
            true
        }
        fn fence(&mut self) {}
        fn release(&mut self) -> bool {
            false
        }
        fn drained(&mut self) -> bool {
            panic!("old provider needs close to generate EOF")
        }
        fn tree_empty(&mut self) -> bool {
            true
        }
        fn close(&mut self) {
            self.0.send(vec![7; 32769]).unwrap();
            assert_eq!(self.1.recv_timeout(Duration::from_secs(2)).unwrap(), 32769);
        }
    }
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(0);
    let (ack, done) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let frame = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(frame.iter().all(|x| *x == 7));
        ack.send(frame.len()).unwrap();
    });
    drive(&mut Pipe(tx, done));
    reader.join().unwrap();
}

#[cfg(windows)]
#[test]
fn pane_client() {
    use std::io::Write;
    let Some(dir) = std::env::var_os("FIX3_TEST_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::write(dir.join("attached"), b"ready").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !dir.join("go").exists() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut out = std::io::stdout().lock();
    for i in 0..900 {
        writeln!(out, "{i:04} 0123456789abcdefghijklmnopqrstuvwxyz").unwrap();
    }
    write!(out, "\r\nFIX3-LAST-FRAME\r\n").unwrap();
    out.flush().unwrap();
}

#[cfg(windows)]
#[test]
fn u229_fix3_live_descendant_and_final_frame() {
    use crate::state::{test_stop_daemon, Daemon};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    let until = |mut f: Box<dyn FnMut() -> bool + '_>| {
        let end = Instant::now() + Duration::from_secs(12);
        while !f() {
            assert!(Instant::now() < end, "ConPTY observation deadline");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    for legacy in [false, true] {
        let dir = std::env::temp_dir().join(format!(
            "cys-fix3-{}-{legacy}-{}",
            std::process::id(),
            crate::state::now_epoch().to_bits()
        ));
        std::fs::create_dir(&dir).unwrap();
        let daemon = Daemon::new(dir.join("fixture.sock"));
        let other = daemon
            .create_surface(None, Some("sleep 60".into()), None, None, 24, 80)
            .unwrap();
        let exe = std::env::current_exe().unwrap();
        let cmd = format!(
            "& '{}' --exact conpty_exit::tests::pane_client --nocapture",
            exe.display().to_string().replace('\'', "''")
        );
        let observation = native::probe(legacy);
        let seat = daemon
            .create_surface_with_env(
                None,
                Some(cmd),
                None,
                None,
                24,
                80,
                &[("FIX3_TEST_DIR".to_string(), dir.display().to_string())],
                None,
            )
            .unwrap();
        // The channel keeps 256 pieces: a thread of its own takes out each one as it comes (a look every 10 ms lost some on a quick machine).
        const END: &[u8] = b"FIX3-NO-MORE-FRAMES";
        let mut frames = seat.out_tx.subscribe();
        let taker = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            loop {
                match frames.blocking_recv() {
                    Ok(b) if b == END => return bytes,
                    Ok(b) => bytes.extend(b),
                    Err(e) => panic!("lost PTY data: {e}"),
                }
            }
        });
        until(Box::new(|| dir.join("attached").exists()));
        assert!(!seat.write_tx.gate().agent_fenced());
        seat.child.lock().unwrap().kill().unwrap();
        until(Box::new(|| seat.write_tx.gate().agent_fenced()));
        until(Box::new(|| observation.saw_live_branch()));
        assert!(!seat.exited.load(Ordering::Acquire));
        assert!(!other.write_tx.gate().agent_fenced());
        let master = seat.master.lock().unwrap();
        master
            .resize(portable_pty::PtySize {
                rows: 25,
                cols: 85,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        drop(master);
        std::fs::write(dir.join("go"), b"go").unwrap();
        until(Box::new(|| {
            observation.finished()
                && daemon
                    .bus
                    .replay_after(0)
                    .iter()
                    .any(|e| e["name"] == "surface.exited" && e["surface_id"] == seat.id)
        }));
        // The exit is told after the last piece, so this mark comes behind all of them.
        let _ = seat.out_tx.send(END.to_vec()); // nobody there = the thread ended red, the next line says so
        let bytes = taker.join().expect("lost PTY data");
        assert!(
            bytes
                .windows(b"FIX3-LAST-FRAME".len())
                .any(|w| w == b"FIX3-LAST-FRAME"),
            "missing tail, {observation:?}"
        );
        assert_eq!(
            daemon
                .bus
                .replay_after(0)
                .iter()
                .filter(|e| e["name"] == "surface.exited" && e["surface_id"] == seat.id)
                .count(),
            1
        );
        assert!(seat.exited.load(Ordering::Acquire));
        assert!(!other.exited.load(Ordering::Acquire));
        assert_eq!(observation.closed.load(Ordering::Acquire), 1);
        if legacy {
            assert!(observation.empty.load(Ordering::Acquire));
        }
        test_stop_daemon(&daemon);
    }
}
