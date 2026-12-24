use super::*;
use std::{
    cell::RefCell,
    env, fs,
    path::PathBuf,
    process::{Child, Command},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant, SystemTime},
};

type Probe = Box<dyn FnMut(Cut)>;
thread_local! { static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) }; }
fn probe(f: impl FnMut(Cut) + 'static) {
    PROBE.set(Some(Box::new(f)));
}
pub(super) fn checkpoint(cut: Cut) {
    // Nested operations must take their own permit, without recursive probes.
    if let Some(mut f) = PROBE.take() {
        f(cut);
        PROBE.set(Some(f));
    }
}

struct Rig {
    home: PathBuf,
    b: Binding,
}
impl Rig {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let home = env::temp_dir().canonicalize().unwrap().join(format!(
            "s1-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        let path = home.join("parent/lane");
        fs::create_dir_all(&path).unwrap();
        let b = Binding::provision(&path, "fixture".into(), 7).unwrap();
        Self { home, b }
    }
    fn pair(&self) -> [Vec<u8>; 2] {
        [D, W].map(|name| fs::read(self.b.path.join(name)).unwrap())
    }
    fn seed(&self) {
        self.b.apply(request("seed")).unwrap();
    }
    // Compiled only as `#[cfg(test)] mod tests;` (mod.rs); the spawn census reads this file alone,
    // so the gate is stated here as well (TestOnly).
    #[cfg(test)]
    fn child(&self, at: &str) -> Writer {
        let namespace = module_path!().split_once("::").unwrap().1;
        let child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("{namespace}::dormant_and_legacy_entry"),
                "--nocapture",
            ])
            .env("S1_TEST_BINDING", serde_json::to_string(&self.b).unwrap())
            .env("S1_TEST_CUT", at)
            .current_dir(&self.home)
            .spawn()
            .unwrap();
        let mut w = Writer(child);
        until(|| {
            assert!(
                w.0.try_wait().unwrap().is_none(),
                "child exited before {at}"
            );
            self.home.join("ready").exists()
        });
        w
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.home).unwrap();
    }
}
struct Writer(Child);
impl Writer {
    fn close(mut self, home: &Path) {
        fs::write(home.join("resume"), []).unwrap();
        until(|| self.0.try_wait().unwrap().is_some());
        assert!(self.0.wait().unwrap().success());
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        if self.0.try_wait().unwrap().is_none() {
            self.0.kill().unwrap();
            self.0.wait().unwrap();
        }
    }
}
fn until(mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < deadline, "checkpoint deadline");
        thread::sleep(Duration::from_millis(10));
    }
}
fn request(id: &str) -> Request {
    Request {
        id: id.into(),
        text: "같은 text\r\n\0".into(),
    }
}

#[test]
fn dormant_and_legacy_entry() {
    if let Ok(s) = env::var("S1_TEST_BINDING") {
        let b: Binding = serde_json::from_str(&s).unwrap();
        let at = env::var("S1_TEST_CUT").unwrap();
        let wait = || {
            fs::write("ready", []).unwrap();
            until(|| Path::new("resume").exists());
        };
        if at == "idle" {
            return wait();
        }
        probe(move |cut| {
            if format!("{cut:?}") == at {
                wait();
            }
        });
        b.apply(request("first")).unwrap();
        return;
    }
    let r = Rig::new();
    assert!(r.b.snapshot().unwrap().is_empty());
    let input = request("first");
    let one = r.b.apply(input.clone()).unwrap();
    assert_eq!(r.b.apply(input.clone()).unwrap(), one);
    assert_eq!(
        r.b.apply(Request {
            text: "other".into(),
            ..input.clone()
        }),
        Err(Hold::Conflict)
    );
    assert_eq!(
        r.b.snapshot().unwrap(),
        [Entry {
            input,
            receipt: one
        }]
    );
    assert!(Binding::provision(&r.b.path, "reset".into(), 8).is_err());
    // The separate integration test runs the unmodified CLI and legacy writer.
}

#[test]
fn permit_live_holder_recovery() {
    for kill in [false, true] {
        let r = Rig::new();
        let child = r.child("Prepared");
        let before = r.pair();
        let mut alias = r.b.clone();
        alias.path = r.b.path.parent().unwrap().join("./lane");
        for aged in [false, true] {
            if aged {
                fs::OpenOptions::new()
                    .write(true)
                    .open(r.b.path.join("writer.lock"))
                    .unwrap()
                    .set_modified(SystemTime::now() - Duration::from_secs(65))
                    .unwrap();
            }
            for b in [&r.b, &alias] {
                assert_eq!(b.apply(request("second")), Err(Hold::Busy));
                assert_eq!(b.snapshot(), Err(Hold::Busy));
                assert_eq!(before, r.pair());
            }
        }
        Rig::new().seed();
        if kill {
            drop(child);
        } else {
            child.close(&r.home);
        }
        assert_eq!(r.b.apply(request("second")).unwrap().seq, 2);
        assert_eq!(
            r.b.snapshot()
                .unwrap()
                .iter()
                .map(|e| e.input.id.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
    }
}

#[test]
fn permit_handle_and_reentrance() {
    let r = Rig::new();
    let b = r.b.clone();
    let locks = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = locks.clone();
    probe(move |cut| {
        if cut == Cut::Locked {
            count.set(count.get() + 1);
            assert_eq!(b.apply(request("nested")), Err(Hold::Busy));
            assert_eq!(b.snapshot(), Err(Hold::Busy));
        }
    });
    r.seed();
    assert_eq!(locks.get(), 1);
    r.b.snapshot().unwrap();
    assert_eq!(locks.get(), 2);
    PROBE.take();
    let p = r.b.acquire().unwrap();
    let mut child = r.child("idle");
    drop(p);
    assert_eq!(r.b.apply(request("fresh")).unwrap().seq, 2);
    assert!(child.0.try_wait().unwrap().is_none());
    child.close(&r.home);
}

#[test]
fn windows_stage_and_publish_spelling() {
    // Mac-runnable tripwire on the actual Windows child base. Both the open
    // and the two rename names used to retain the caller's drive spelling.
    let source = include_str!("root.rs");
    let init = source
        .split_once("let mut dir = Self {")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    assert!(
        !init.contains("path: path.into()"),
        "Dir retained the mutable drive alias for stage creation and replacement"
    );
    let guid = r"\\?\Volume{12345678-1111-2222-3333-123456789abc}\";
    let path = root::volume_child(guid, r"parent\lane").unwrap();
    assert_eq!(path, PathBuf::from(format!(r"{guid}parent\lane")));
    for alias in [
        r"C:\",
        r"\\?\C:\",
        r"\\host\share\",
        &format!(r"{guid}other\"),
    ] {
        assert_eq!(root::volume_child(alias, "lane"), Err(Hold::Identity));
    }
    for escape in [r"D:\lane", r"..\lane", r"\lane", "lane:stream"] {
        assert_eq!(root::volume_child(guid, escape), Err(Hold::Identity));
    }
}

#[test]
#[cfg(windows)]
fn windows_held_root_uses_volume_names() {
    let r = Rig::new();
    let saved = serde_json::to_value(&r.b).unwrap();
    assert!(saved["volume_path"]
        .as_str()
        .is_some_and(|p| p.starts_with(r"\\?\Volume{")));
    let decoy = Rig::new();
    let before = decoy.pair();
    // Even a matching serial/file-index chain needs the enrolled GUID name.
    let mut wrong = saved.clone();
    wrong["volume_path"] = serde_json::to_value(&decoy.b).unwrap()["volume_path"].clone();
    let mismatched: Binding = serde_json::from_value(wrong).unwrap();
    assert_eq!(mismatched.acquire().err(), Some(Hold::Identity));
    let mut redirected = r.b.clone();
    redirected.path = decoy.b.path.clone();
    assert!(redirected.apply(request("diverted")).is_err());
    assert_eq!(before, decoy.pair());
    assert_eq!(fs::read_dir(&decoy.b.path).unwrap().count(), 3);
    r.seed();
    assert_eq!(r.b.snapshot().unwrap().len(), 1);
}

#[test]
fn root_identity_during_open_and_publication() {
    for at in [
        None,
        Some(Cut::Locked),
        Some(Cut::Prepared),
        Some(Cut::Armed),
        Some(Cut::Installed),
        Some(Cut::Verified),
        Some(Cut::Sealed),
    ] {
        let r = Rig::new();
        let parent = r.home.join("parent");
        let away = r.home.join("away");
        let decoy = r.home.join("decoy");
        fs::create_dir_all(decoy.join("lane")).unwrap();
        let names = [
            D,
            W,
            "orders.db-wal",
            "orders.db-shm",
            "orders.db-journal",
            "writer.lock",
        ];
        for name in names {
            fs::write(decoy.join("lane").join(name), b"decoy").unwrap();
        }
        let swap = move || {
            let result = fs::rename(&parent, &away);
            #[cfg(windows)]
            if at.is_some() {
                assert!(result.is_err());
                return;
            }
            result.unwrap();
            fs::rename(&decoy, &parent).unwrap();
        };
        if let Some(point) = at {
            probe(move |c| {
                if c == point {
                    swap();
                }
            });
        } else {
            swap();
        }
        let result = r.b.apply(request("first"));
        PROBE.take();
        let swapped = r.home.join("away").exists();
        assert_eq!(swapped, !cfg!(windows) || at.is_none());
        if swapped {
            assert!(result.is_err(), "{at:?}");
            if at == Some(Cut::Sealed) {
                assert_eq!(result, Err(Hold::Unconfirmed));
            }
        } else {
            result.unwrap();
        }
        let dir = if swapped {
            r.b.path.clone()
        } else {
            r.home.join("decoy/lane")
        };
        for name in names {
            assert_eq!(fs::read(dir.join(name)).unwrap(), b"decoy");
        }
        assert_eq!(fs::read_dir(dir).unwrap().count(), names.len());
    }
    for component in [
        "parent",
        "parent/lane",
        "parent/lane/writer.lock",
        "parent/lane/orders.db",
        "parent/lane/witness",
        "parent/lane/orders.db-journal",
        "parent/lane/orders.db-wal",
        "parent/lane/orders.db-shm",
    ] {
        let r = Rig::new();
        let path = r.home.join(component);
        let real = r.home.join("target");
        if path.exists() {
            fs::rename(&path, &real).unwrap();
        } else {
            fs::write(&real, b"keep").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &path).unwrap();
        #[cfg(windows)]
        if real.is_dir() {
            std::os::windows::fs::symlink_dir(&real, &path).unwrap();
        } else {
            std::os::windows::fs::symlink_file(&real, &path).unwrap();
        }
        let before = r.pair();
        assert!(r.b.snapshot().is_err(), "{component}");
        assert!(r.b.apply(request("first")).is_err(), "{component}");
        assert_eq!(r.pair(), before);
        if component.contains("db-") {
            assert_eq!(fs::read(real).unwrap(), b"keep");
        }
    }
    Rig::new().seed();
}

#[test]
fn d_commit_w_seal_cut_matrix() {
    for cut in [
        "Prepared",
        "InTransaction",
        "Armed",
        "Installed",
        "Verified",
        "Sealed",
    ] {
        let r = Rig::new();
        r.seed();
        let prior = r.pair();
        let child = r.child(cut);
        assert_eq!(r.b.snapshot(), Err(Hold::Busy));
        let stopped = r.pair();
        drop(child);
        assert_eq!(stopped, r.pair());
        let installed = matches!(cut, "Installed" | "Verified" | "Sealed");
        assert_eq!(prior[0] != stopped[0], installed, "{cut}");
        assert_ne!(prior[1], stopped[1]);
        let w = Witness::load(&r.b.acquire().unwrap()).unwrap();
        let receipt = if cut == "Sealed" {
            assert!(w.prep.is_none());
            assert_eq!(w.sealed.seq, 2);
            r.b.snapshot().unwrap()[1].receipt.clone()
        } else {
            assert_eq!(w.sealed.seq, 1);
            assert_eq!(r.b.snapshot(), Err(Hold::Pending));
            assert_eq!(r.pair(), stopped);
            w.prep.unwrap().work.receipt
        };
        let first = r.b.apply(request("first")).unwrap();
        assert_eq!(first, receipt);
        let sealed = r.pair();
        if installed {
            assert_eq!(sealed[0], stopped[0]);
        }
        if cut == "Sealed" {
            assert_eq!(sealed, stopped);
        }
        assert_eq!(r.b.apply(request("first")).unwrap(), first);
        assert_eq!(r.pair(), sealed);
        assert_eq!(r.b.snapshot().unwrap().len(), 2);
        eprintln!(
            "cut={cut} installed={installed} sealed={} seq={} exact-retry=true",
            cut == "Sealed",
            first.seq
        );
    }
    let r = Rig::new();
    let old = r.pair();
    r.seed();
    drop(r.child("Armed"));
    fs::write(r.b.path.join(D), &old[0]).unwrap();
    reject(&r);
    let positive = Rig::new();
    positive.seed();
    let before = positive.pair();
    let big = Request {
        id: "full".into(),
        text: "x".repeat(before[0].len()),
    };
    assert_eq!(
        positive.b.apply_with_capacity(big, before[0].len()),
        Err(Hold::Limit)
    );
    assert_eq!(before, positive.pair(), "unpublishable PREP retained");
    assert_eq!(positive.b.apply(request("first")).unwrap().seq, 2);
}

fn reject(r: &Rig) {
    let damaged = r.pair();
    assert!(r.b.snapshot().is_err());
    for id in ["seed", "fresh"] {
        assert!(r.b.apply(request(id)).is_err());
    }
    assert_eq!(r.pair(), damaged);
}

#[test]
fn checked_snapshot_rejects_partial_authority() {
    for damage in [
        "DELETE FROM inputs; DELETE FROM events; DELETE FROM audit; DELETE FROM orders",
        "DELETE FROM events",
        "DELETE FROM audit",
        "UPDATE cursor SET binding=x'00'",
        "UPDATE events SET digest='wrong'",
        "UPDATE orders SET body='stale'",
        "UPDATE receipts SET value=x'00'",
        "UPDATE cursor SET position=0",
        "UPDATE inputs SET body='changed'",
        "DELETE FROM receipts",
    ] {
        let r = Rig::new();
        r.seed();
        let p = r.b.acquire().unwrap();
        let mut w = Witness::load(&p).unwrap();
        let db = store::open(&p.read(D).unwrap()).unwrap();
        db.execute_batch(damage).unwrap();
        let damaged = store::image(&db).unwrap();
        // Even a matching physical checksum cannot excuse a broken logical join.
        w.sealed.image = hash(&damaged);
        fs::write(r.b.path.join(D), damaged).unwrap();
        fs::write(r.b.path.join(W), w.bytes(&r.b).unwrap()).unwrap();
        drop(p);
        reject(&r);
        eprintln!("held {damage}");
    }
    for name in [D, W] {
        let r = Rig::new();
        let initial = r.pair();
        r.seed();
        fs::write(r.b.path.join(name), b"truncated").unwrap();
        reject(&r);
        fs::write(r.b.path.join(name), &initial[usize::from(name == W)]).unwrap();
        reject(&r);
    }
    let r = Rig::new();
    r.seed();
    assert_eq!(r.b.snapshot().unwrap().len(), 1);
    assert_eq!(r.b.apply(request("fresh")).unwrap().seq, 2);
}
