//! Isolated files only. Never use the app's default registry here.
use super::dept_recovery::*;
use serde_json::{json, Value};
use std::os::unix::fs::symlink;
use std::{fs, path::PathBuf};

#[test]
fn row9_same_path_rebound_while_feed_was_read_changes_scope() {
    let rig = Rig::new();
    ROOT.set(Some(rig.root.clone()));
    let path = rig.root.join("s");
    let scope = || super::approval_scope_rows(&[("dev".into(), path.clone(), None)], &rig.root);
    let _first = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let before = scope();
    assert_eq!(before, scope());
    fs::rename(&path, rig.root.join("old")).unwrap();
    let _next = std::os::unix::net::UnixListener::bind(&path).unwrap();
    assert_ne!(before, scope());
    ROOT.set(None);
}

// Overrides are private to the current-thread fixture runtime. No credentials,
// installed daemons, real sockets or application data are used.
thread_local! {
    static ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    static DISPATCH: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    static INSTALLED: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    static LOOKS: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) };
}
/// The registry lock was taken by someone else and is tried again.
#[allow(dead_code)] // no caller before the cure
pub(super) fn lock_missed() {
    LOOKS.with_borrow_mut(|f| f.iter_mut().for_each(|f| f()));
}
pub(super) fn rig_root() -> Option<PathBuf> {
    ROOT.with_borrow(Clone::clone)
}
pub(super) fn at_dispatch() {
    if let Some(f) = DISPATCH.take() {
        f();
    }
}
pub(super) fn after_install() {
    if let Some(f) = INSTALLED.take() {
        f();
    }
}

#[test]
fn row9_fix1_m3_both_history_directions_and_unreadable() {
    for (management, base, readable) in [
        (true, false, true),
        (false, true, true),
        (false, false, false),
    ] {
        let r = Rig::new();
        let path = r.root.join("phoenix/dept_roster.json");
        let names = |removed| {
            if removed {
                vec!["dev".to_owned(), "old".to_owned()]
            } else {
                vec!["old".to_owned()]
            }
        };
        fs::write(
            &path,
            if readable {
                json!({"roster":{"dev":{}},"tombstones":names(management)}).to_string()
            } else {
                "{".into()
            },
        )
        .unwrap();
        fs::write(
            &r.paths.history,
            json!({"dept_tombstones":names(base)}).to_string(),
        )
        .unwrap();
        let before = r.bytes();
        let p = plan(&r.paths, "dev", 100, "daemon-A", &names(base));
        assert_eq!(r.bytes(), before);
        assert!(
            p.is_err(),
            "management={management} base={base} readable={readable}"
        );
    }
}

#[test]
fn row9_fix1_m3_management_revision_invalidates_preview() {
    let r = Rig::new();
    let p = r.proposal().unwrap();
    fs::write(
        r.root.join("phoenix/dept_roster.json"),
        br#"{"roster":{"dev":{}},"tombstones":["old"],"updated_at":2}"#,
    )
    .unwrap();
    assert!(publish(&r.paths, &p, || r.proposal(), || Ok(())).is_err());
}

#[test]
fn row9_fix1_m2_remove_after_last_sample_preserves_others() {
    for management in [false, true] {
        let r = Rig::new();
        let p = r.proposal().unwrap();
        let n = std::cell::Cell::new(0);
        let after_sample = || {
            let value = r.proposal();
            n.set(n.get() + 1);
            if n.get() == 2 {
                if management {
                    fs::write(
                        r.root.join("phoenix/dept_roster.json"),
                        br#"{"roster":{"dev":{}},"tombstones":["dev","old"]}"#,
                    )
                    .unwrap();
                } else {
                    fs::write(&r.paths.history, br#"{"dept_tombstones":["dev","old"]}"#).unwrap();
                }
            }
            value
        };
        let reg = r.paths.registry.clone();
        INSTALLED.set(Some(Box::new(move || {
            let mut reader: Value = serde_json::from_slice(&fs::read(&reg).unwrap()).unwrap();
            assert!(reader["depts"]["dev"].is_object());
            reader["depts"]["keep"]["new"] = json!(42);
            fs::write(&reg, reader.to_string()).unwrap();
        })));
        let result = publish(&r.paths, &p, after_sample, || Ok(()));
        let live: Value = serde_json::from_slice(&r.bytes()).unwrap();
        assert_eq!(live["depts"]["keep"]["new"], 42);
        assert!(
            live["depts"].get("dev").is_none(),
            "insert survived removal"
        );
        assert!(result.is_err());
    }
}

#[test]
fn row9_fix1_m2_base_only_removal_and_replaced_row() {
    for replaced in [false, true] {
        let r = Rig::new();
        let p = r.proposal().unwrap();
        let original = r.bytes();
        let result = publish_checked(
            &r.paths,
            &p,
            || r.proposal(),
            || Ok(()),
            || {
                let mut rows: Value = serde_json::from_slice(&r.bytes()).unwrap();
                assert!(rows["depts"]["dev"].is_object());
                let view = local_removals(&r.root.join("hq"), &r.paths.registry);
                assert!(view.is_err(), "unverified registration admitted");
                if replaced {
                    rows["depts"]["dev"] = json!({"revision":"replacement"});
                    fs::write(&r.paths.registry, rows.to_string()).unwrap();
                }
                Ok(vec!["dev".into(), "old".into()])
            },
        );
        assert!(result.is_err());
        if replaced {
            let rows: Value = serde_json::from_slice(&r.bytes()).unwrap();
            assert_eq!(rows["depts"]["dev"]["revision"], "replacement");
        } else {
            assert_eq!(original, r.bytes());
        }
    }
}

fn approval_fixture(r: &Rig) {
    ROOT.set(Some(r.root.clone()));
    fs::write(
        &r.paths.registry,
        json!({"depts":{"dev":{"socket":r.paths.socket}}}).to_string(),
    )
    .unwrap();
}
async fn fixture_hq(r: &Rig) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let listener = tokio::net::UnixListener::bind(r.root.join("hq")).unwrap();
    let history = r.paths.history.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut reader = tokio::io::BufReader::new(stream);
            let mut request = String::new();
            if reader.read_line(&mut request).await.unwrap_or(0) > 0 {
                let record: Value = serde_json::from_slice(&fs::read(&history).unwrap()).unwrap();
                let reply = json!({"ok":true,"result":record}).to_string() + "\n";
                reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
            }
        }
    });
}

#[test]
fn row9_fix1_m2_failed_teardown_row_cannot_reply() {
    let r = Rig::new();
    approval_fixture(&r);
    fs::write(
        r.root.join("phoenix/dept_roster.json"),
        br#"{"roster":{"dev":{}},"tombstones":["dev","old"]}"#,
    )
    .unwrap();
    let rows = super::read_approval_registry(&r.paths.registry).unwrap();
    let view = super::approval_scope_rows(&rows, &super::default_socket());
    ROOT.set(None);
    assert_eq!(view[0]["replyable"], false);
}

#[test]
fn row9_fix1_m2_live_base_only_removal_denies_scope_and_decision() {
    let r = Rig::new();
    approval_fixture(&r);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
            let listener = tokio::net::UnixListener::bind(r.root.join("hq")).unwrap();
            let replies = tokio::spawn(async move {
                for _ in 0..2 {
                    let mut c = BufReader::new(listener.accept().await.unwrap().0);
                    let mut line = String::new();
                    c.read_line(&mut line).await.unwrap();
                    assert_eq!(
                        serde_json::from_str::<Value>(&line).unwrap()["method"],
                        "dept_tombstone.list"
                    );
                    c.get_mut()
                        .write_all(
                            b"{\"ok\":true,\"result\":{\"dept_tombstones\":[\"dev\",\"old\"]}}\n",
                        )
                        .await
                        .unwrap();
                }
            });
            let _socket = tokio::net::UnixListener::bind(&r.paths.socket).unwrap();
            let v = super::approval_scope().await;
            assert_eq!(v["lanes"][0]["replyable"], false);
            let e = approval_epoch(&r.paths.socket).await.unwrap_err();
            assert!(e.contains("socket_not_allowed"), "{e}");
            tokio::time::timeout(std::time::Duration::from_secs(1), replies)
                .await
                .unwrap()
                .unwrap();
        });
    ROOT.set(None);
}

#[test]
fn row9_fix2_live_only_removal_after_preflight_sends_nothing() {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixListener;
    let r = Rig::new();
    approval_fixture(&r);
    let phoenix = r.root.join("phoenix/dept_roster.json");
    let records = || (fs::read(&r.paths.history).unwrap(), fs::read(&phoenix).unwrap());
    let before = records();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let base = UnixListener::bind(r.root.join("hq")).unwrap();
            let department = UnixListener::bind(&r.paths.socket).unwrap();
            let history = tokio::spawn(async move {
                let mut removed = vec!["old"];
                for sample in 1..=3 {
                    let mut client = BufReader::new(base.accept().await.unwrap().0);
                    let mut request = String::new();
                    client.read_line(&mut request).await.unwrap();
                    assert_eq!(serde_json::from_str::<Value>(&request).unwrap()["method"],
                               "dept_tombstone.list");
                    let reply = json!({"ok":true,"result":{"dept_tombstones":removed}}).to_string() + "\n";
                    // #1 gets the card epoch. After snapshotting #2 (decision
                    // preflight), remove only in memory before returning it.
                    if sample == 2 {
                        removed.push("dev");
                    }
                    client.get_mut().write_all(reply.as_bytes()).await.unwrap();
                }
            });
            let epoch = approval_epoch(&r.paths.socket).await.unwrap();
            drop(department.accept().await.unwrap());
            let witness = tokio::spawn(async move {
                let mut stream = department.accept().await.unwrap().0;
                let count = stream.read(&mut [0; 1]).await.unwrap();
                if count > 0 {
                    let _ = stream.write_all(b"{\"ok\":true,\"result\":{}}\n").await;
                }
                count
            });
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                let result = super::repair_approval_decide(
                    "fixture".into(),
                    "reject".into(),
                    Some(r.paths.socket.to_string_lossy().into_owned()),
                    Some(binding(&epoch, "fixture")),
                ).await;
                assert_eq!(witness.await.unwrap(), 0, "unexpected application bytes");
                assert!(result.unwrap_err().contains("socket_not_allowed"));
                history.await.unwrap();
            }).await.unwrap();
        });
    ROOT.set(None);
    assert_eq!(records(), before);
}

fn decision_fixture(retained: bool) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
    let r = Rig::new();
    approval_fixture(&r);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            fixture_hq(&r).await;
            let path = r.paths.socket.clone();
            let original = tokio::net::UnixListener::bind(&path).unwrap();
            let epoch = approval_epoch(&path).await.unwrap();
            let expected = binding(&epoch, "fixture");
            let (tx, rx) = tokio::sync::oneshot::channel();
            if retained {
                let (client, old) = tokio::net::UnixStream::pair().unwrap();
                *super::conn_cell(&path).lock().await = Some(BufReader::new(Box::new(client)));
                tx.send(old).unwrap();
            } else {
                let path = path.clone();
                DISPATCH.set(Some(Box::new(move || {
                    fs::rename(&path, path.with_file_name("old")).unwrap();
                    let new = tokio::net::UnixListener::bind(path).unwrap();
                    tokio::spawn(async move {
                        if let Ok((stream, _)) = new.accept().await {
                            let _ = tx.send(stream);
                        }
                    });
                })));
            }
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = original.accept().await {
                    let mut byte = [0; 1];
                    if stream.read(&mut byte).await.unwrap_or(0) > 0 {
                        let _ = stream.write_all(b"{\"ok\":true,\"result\":{}}\n").await;
                    }
                }
            });
            let witness = tokio::spawn(async move {
                let Ok(mut other) = rx.await else { return 0 };
                let mut byte = [0; 1];
                let n = other.read(&mut byte).await.unwrap();
                if n > 0 {
                    let _ = other.write_all(b"{\"ok\":true,\"result\":{}}\n").await;
                }
                n
            });
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                super::repair_approval_decide(
                    "fixture".into(),
                    "reject".into(),
                    Some(path.to_string_lossy().into_owned()),
                    Some(expected),
                ),
            )
            .await
            .unwrap();
            super::conn_cell(&path).lock().await.take();
            let n = tokio::time::timeout(std::time::Duration::from_millis(500), witness).await;
            assert_eq!(
                n.expect("missing stream observation").unwrap(),
                0,
                "unexpected application bytes"
            );
            assert_eq!(result.is_ok(), retained, "{result:?}");
        });
    ROOT.set(None);
}

#[test]
fn row9_fix1_m1_rebound_before_dispatch() {
    decision_fixture(false);
}
#[test]
fn row9_fix1_m1_retained_pool_is_unused() {
    decision_fixture(true);
}

/// C-R9-1 and C-R9-2, the owner's click on an ordinary request of a department. The department at its path answers every request; `keep`
/// lays a connection to somebody else into the pool of path names. Back: the answer of the click, the requests the department got, and
/// how many bytes that somebody else got.
fn ordinary_click(r: &Rig, hq: bool, keep: bool) -> (Result<(), String>, Vec<Value>, usize) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    approval_fixture(r);
    fs::write(r.paths.socket.with_file_name("operator.token"), "word of dev").unwrap();
    let all = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        if hq {
            fixture_hq(r).await;
        }
        let path = r.paths.socket.clone();
        let department = tokio::net::UnixListener::bind(&path).unwrap();
        let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = got.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = department.accept().await {
                let mut c = BufReader::new(stream);
                let mut line = String::new();
                if c.read_line(&mut line).await.unwrap_or(0) > 0 {
                    seen.lock().unwrap().push(serde_json::from_str::<Value>(&line).unwrap());
                    let _ = c.get_mut().write_all(b"{\"ok\":true,\"result\":{}}\n").await;
                }
            }
        });
        let (client, mut old) = tokio::net::UnixStream::pair().unwrap();
        if keep {
            *super::conn_cell(&path).lock().await = Some(BufReader::new(Box::new(client)));
        }
        let other = tokio::spawn(async move {
            let n = old.read(&mut [0; 1]).await.unwrap_or(0);
            if n > 0 {
                let _ = old.write_all(b"{\"ok\":true,\"result\":{}}\n").await;
            }
            n
        });
        let click = super::feed_reply("fixture".into(), "allow".into(), Some(path.to_string_lossy().into_owned()));
        let answer = tokio::time::timeout(std::time::Duration::from_secs(5), click).await.expect("the click hangs");
        super::conn_cell(&path).lock().await.take();
        let bytes = tokio::time::timeout(std::time::Duration::from_millis(500), other).await.map_or(0, |n| n.unwrap());
        let got = got.lock().unwrap().clone();
        (answer, got, bytes)
    });
    ROOT.set(None);
    all
}

#[test]
fn r9click_1_a_click_goes_to_the_department_that_runs_now() {
    let (answer, got, bytes) = ordinary_click(&Rig::new(), true, true);
    assert_eq!(bytes, 0, "the click went to a connection that was kept from before");
    assert_eq!(answer, Ok(()));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!((got[0]["method"].as_str(), got[0]["params"]["request_id"].as_str()), (Some("feed.reply"), Some("fixture")));
    assert_eq!(got[0]["params"]["operator_token"], "word of dev", "the word of that department itself");
}

/// The department was removed, its row still stands and its daemon still runs (a teardown that has not ended, or never will).
#[test]
fn r9click_2_a_click_for_a_removed_department_is_refused_with_words() {
    for hq in [true, false] {
        let r = Rig::new();
        fs::write(&r.paths.history, br#"{"dept_tombstones":["dev","old"]}"#).unwrap();
        let (answer, got, _) = ordinary_click(&r, hq, false);
        assert!(got.is_empty(), "a removed department got the owner's decision, head office answers: {hq}");
        assert!(answer.unwrap_err().starts_with("department_removed: "), "head office answers: {hq}");
    }
}

/// The row has gone too: the refusal says why, and does not send the owner to a department that is no more.
#[test]
fn r9click_4_the_words_hold_when_the_row_has_gone() {
    let r = Rig::new();
    ROOT.set(Some(r.root.clone()));
    fs::write(&r.paths.history, br#"{"dept_tombstones":["dev","old"]}"#).unwrap();
    let click = |socket: PathBuf| {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
            .block_on(super::feed_reply("fixture".into(), "allow".into(), Some(socket.to_string_lossy().into_owned())))
            .unwrap_err()
    };
    let (removed, unknown) = (click(r.paths.socket.clone()), click(r.root.join("cys-dept-ghost/cys.sock")));
    ROOT.set(None);
    assert!(removed.starts_with("department_removed: "), "{removed}");
    assert!(unknown.starts_with("socket_not_allowed: "), "{unknown}");
}

/// The order that makes a removal of that very moment count: the connection, then the removals, then the owner's word.
#[test]
fn r9click_5_the_removals_are_read_behind_the_connection() {
    let src = include_str!("main.rs");
    let body = |start: &str| {
        let s = src.find(start).unwrap_or_else(|| panic!("no {start}"));
        &src[s..s + src[s..].find("\n}\n").unwrap()]
    };
    let place = |text: &str, what: &str| text.find(what).unwrap_or_else(|| panic!("no {what}"));
    let open = body("async fn department_stream(");
    for connect in ["checked_stream(sock, false)", "connect_to(sock)"] {
        assert!(place(open, connect) < place(open, "department_removed(sock)"), "{connect}");
    }
    let click = body("async fn feed_reply(");
    assert!(place(click, "department_stream(sock)") < place(click, "read_operator_token_for(sock)"));
}

/// Head ruling 2026-12-14: a record of removals that nobody can read must not stop the owner's answers to a department that runs.
#[test]
fn r9click_3_an_unreadable_record_stops_no_click() {
    let r = Rig::new();
    fs::write(&r.paths.history, b"{").unwrap();
    fs::write(r.root.join("phoenix/dept_roster.json"), b"{").unwrap();
    let (answer, got, _) = ordinary_click(&r, false, false);
    assert_eq!((answer, got.len()), (Ok(()), 1));
}

struct Rig {
    root: PathBuf,
    paths: Layout,
    snap: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}
impl Rig {
    fn new() -> Self {
        let root = std::path::Path::new("/private/tmp")
            .canonicalize()
            .unwrap()
            .join(format!("row9-{}", cys::repair::replay::random_hex(10)));
        fs::create_dir(&root).unwrap();
        let snap = root.join("state-generations/20261210T010101Z");
        let paths = Layout {
            registry: root.join("depts.json"),
            history: root.join("dept_tombstones.json"),
            socket: root.join("cys-dept-dev/cys.sock"),
            pack: root.join("pack-dept-dev"),
            generations: root.join("state-generations"),
        };
        for p in [&snap, &paths.pack, paths.socket.parent().unwrap()] {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(
            &paths.registry,
            br#"{"extra":7,"depts":{"keep":{"other":true}}}"#,
        )
        .unwrap();
        fs::write(&paths.history, br#"{"dept_tombstones":["old"]}"#).unwrap();
        fs::create_dir(root.join("phoenix")).unwrap();
        fs::write(
            root.join("phoenix/dept_roster.json"),
            br#"{"roster":{"dev":{}},"tombstones":["old"],"updated_at":1}"#,
        )
        .unwrap();
        let rig = Self { root, paths, snap };
        rig.save(json!({"role":"dept-master","pack_dir":rig.paths.pack,"socket":rig.paths.socket,"display_name":"Development",
            "account":"A","cwd":rig.root,"mission_key":"dev","extra":{"metadata":1}}));
        rig
    }
    fn save(&self, row: Value) {
        let data = serde_json::to_vec(&json!({"depts":{"dev":row}})).unwrap();
        fs::write(self.snap.join("depts.json"), &data).unwrap();
        fs::write(self.snap.join("manifest.json"),json!({"generator":"javis_state_snapshot.py","created_at":200.0,"files":[{
            "source":self.paths.registry,"stored_as":"depts.json","sha256":cys::pack::sha256_hex(&data),"size":data.len()}]}).to_string()).unwrap();
    }
    fn proposal(&self) -> Result<Proposal, String> {
        plan(&self.paths, "dev", 100, "daemon-A", &["old".to_string()])
    }
    fn bytes(&self) -> Vec<u8> {
        fs::read(&self.paths.registry).unwrap()
    }
}
#[test]
fn row9_one_confirmed_member_preserves_metadata_and_refuses_replay() {
    let r = Rig::new();
    let before = r.bytes();
    let p = r.proposal().unwrap();
    assert_eq!(before, r.bytes());
    publish(&r.paths, &p, || r.proposal(), || Ok(())).unwrap();
    let after: Value = serde_json::from_slice(&r.bytes()).unwrap();
    assert_eq!(after["extra"], 7);
    assert_eq!(after["depts"]["keep"]["other"], true);
    assert_eq!(after["depts"]["dev"]["extra"]["metadata"], 1);
    assert_eq!(after["depts"]["dev"]["account"], "A");
    assert!(r.proposal().is_err());
    assert!(publish(&r.paths, &p, || r.proposal(), || Ok(())).is_err());
}
#[test]
fn row9_label_snapshot_or_empty_removal_response_alone_never_confers_membership() {
    let r = Rig::new();
    assert!(plan(&r.paths, "dev", 100, "daemon-A", &[]).is_err());
    assert!(plan(&r.paths, "dev", 300, "daemon-A", &["old".into()]).is_err());
    assert!(plan(&r.paths, "unknown", 100, "daemon-A", &["old".into()]).is_err());
    fs::write(&r.paths.history, br#"{"dept_tombstones":["dev"]}"#).unwrap();
    assert!(plan(&r.paths, "dev", 100, "daemon-A", &["dev".into()]).is_err());
    for bytes in ["{}", "invalid"] {
        fs::write(&r.paths.history, bytes).unwrap();
        assert!(r.proposal().is_err());
    }
    fs::remove_file(&r.paths.history).unwrap();
    assert!(r.proposal().is_err());
}
#[test]
fn row9_corrupt_or_aliased_proof_and_alias_member_refuse() {
    let r = Rig::new();
    fs::write(r.snap.join("depts.json"), "{}").unwrap();
    assert!(r.proposal().is_err());
    let r = Rig::new();
    let other = r.root.join("other");
    fs::rename(&r.paths.registry, &other).unwrap();
    symlink(&other, &r.paths.registry).unwrap();
    assert!(r.proposal().is_err());
    let r = Rig::new();
    fs::write(
        &r.paths.registry,
        json!({"depts":{"other":{"socket":r.paths.socket}}}).to_string(),
    )
    .unwrap();
    assert!(r.proposal().is_err());
    fs::write(&r.paths.registry, b"{").unwrap();
    assert!(r.proposal().is_err());
    assert_eq!(r.bytes(), b"{");
}
#[test]
fn row9_recheck_inside_lock_and_before_replace_preserves_external_write() {
    let r = Rig::new();
    let p = r.proposal().unwrap();
    let old = r.bytes();
    assert!(publish(&r.paths, &p, || r.proposal(), || Err("interrupted".into())).is_err());
    assert_eq!(r.bytes(), old);
    let changed = || plan(&r.paths, "dev", 100, "daemon-B", &["old".into()]);
    assert!(publish(&r.paths, &p, changed, || Ok(())).is_err());
    assert_eq!(r.bytes(), old);
    let newer = br#"{"depts":{"keep":{"version":2}}}"#;
    assert!(publish(
        &r.paths,
        &p,
        || r.proposal(),
        || {
            fs::write(&r.paths.registry, newer).unwrap();
            Ok(())
        }
    )
    .is_err());
    assert_eq!(r.bytes(), newer);
    assert!(publish(&r.paths, &p, || r.proposal(), || Ok(())).is_err());
    assert_eq!(r.bytes(), newer);
}
#[test]
fn row9_busy_lock_and_concurrent_removal_do_not_publish() {
    use std::os::fd::AsRawFd;
    let r = Rig::new();
    let p = r.proposal().unwrap();
    let old = r.bytes();
    let lock = fs::File::create(r.root.join("depts.json.lock")).unwrap();
    assert_eq!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert!(publish(&r.paths, &p, || r.proposal(), || Ok(())).is_err());
    drop(lock);
    assert!(publish(
        &r.paths,
        &p,
        || r.proposal(),
        || {
            fs::write(&r.paths.history, br#"{"dept_tombstones":["old","dev"]}"#).unwrap();
            Ok(())
        }
    )
    .is_err());
    assert_eq!(r.bytes(), old);
}

fn held_lock(r: &Rig) -> fs::File {
    use std::os::fd::AsRawFd;
    let lock = fs::File::create(r.root.join("depts.json.lock")).unwrap();
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    lock
}

/// CEO A5946. A child that the app has just started keeps a closed lock alive for some ms (5.1 measured). A copy of the holder's file
/// stands for that child here; it goes away at the second miss. Before the cure both ways give up at the first miss.
#[test]
fn a5946_a_lock_that_is_free_a_moment_later_is_no_failure() {
    let r = Rig::new();
    let p = r.proposal().unwrap();
    let mut got = Vec::new();
    for way in ["the list", "the recovery"] {
        let holder = held_lock(&r);
        let (mut child, mut missed) = (Some(holder.try_clone().unwrap()), 0);
        drop(holder); // closed, not unlocked: the copy still holds it
        LOOKS.set(Some(Box::new(move || {
            missed += 1;
            if missed == 2 {
                drop(child.take());
            }
        })));
        let done = match way {
            "the list" => local_removals(&r.root.join("head.sock"), &r.paths.registry).map(|_| ()),
            _ => publish(&r.paths, &p, || r.proposal(), || Ok(())),
        };
        LOOKS.set(None);
        got.push((way, done));
    }
    assert_eq!(got, [("the list", Ok(())), ("the recovery", Ok(()))], "a lock that was free a moment later");
}

/// The other side (guard): a lock that stays taken ends after a bounded number of tries, with the word the window turns into its line.
#[test]
fn a5946_a_lock_that_stays_taken_ends_as_busy() {
    let r = Rig::new();
    let p = r.proposal().unwrap();
    let old = r.bytes();
    let _holder = held_lock(&r);
    let missed = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = missed.clone();
    LOOKS.set(Some(Box::new(move || count.set(count.get() + 1))));
    let done = publish(&r.paths, &p, || r.proposal(), || Ok(()));
    LOOKS.set(None);
    assert_eq!(done, Err("busy".to_string()));
    assert!(missed.get() <= 50, "{} tries", missed.get());
    assert_eq!(r.bytes(), old);
}
