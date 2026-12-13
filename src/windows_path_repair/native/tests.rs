use super::*;
use crate::{ChildLifetime, SpawnPolicy};
use windows_sys::Win32::System::Registry::{
    RegCreateKeyExW, RegDeleteKeyW, HKEY_CURRENT_USER, REG_OPTION_NON_VOLATILE,
};

struct RegistryFixture {
    key: Key,
    name: Vec<u16>,
}

impl RegistryFixture {
    fn new(tag: &str) -> Self {
        let name = wide(format!(
            r"Software\CysPathRepairFixture-{}-{tag}",
            std::process::id()
        ));
        let mut raw = null_mut();
        win(unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                name.as_ptr(),
                0,
                null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_SET_VALUE | windows_sys::Win32::Storage::FileSystem::WRITE_DAC,
                null(),
                &mut raw,
                null_mut(),
            )
        })
        .unwrap();
        Self {
            key: Key(raw),
            name,
        }
    }
}

impl Drop for RegistryFixture {
    fn drop(&mut self) {
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, self.name.as_ptr()) };
    }
}

fn fixture_path(kind: u32, value: &str) -> Image {
    Some(RawPath::from_units(kind, value.encode_utf16().chain([0])))
}

#[test]
fn windows_path_native_contract() {
    let mut fixture = RegistryFixture::new("raw");
    assert_eq!(fixture.key.read().unwrap(), None);
    for kind in [SZ, EXPAND_SZ] {
        for value in [
            "",
            ";",
            " ; ; ",
            r"C:\Cys",
            r"C:\Cys;C:\Cys",
            "%USERPROFILE%\\tools",
        ] {
            let before = fixture_path(kind, value);
            fixture.key.write(&before).unwrap();
            assert_eq!(fixture.key.read().unwrap(), before);
            let Some(next) = plan_append(&before, &[r"C:\Cys"]).unwrap() else {
                assert_eq!(fixture.key.read().unwrap(), before);
                continue;
            };
            assert_eq!(
                compare_write(&mut fixture.key, &before, &Some(next.clone())),
                WriteResult::Verified
            );
            assert_eq!(
                compare_write(&mut fixture.key, &Some(next), &before),
                WriteResult::Verified
            );
            assert_eq!(fixture.key.read().unwrap(), before);
        }
    }
    fixture.key.write(&None).unwrap();
    assert_eq!(fixture.key.read().unwrap(), None);
}

#[test]
fn native_surrogates_and_utf16_limits_are_raw() {
    let mut fixture = RegistryFixture::new("units");
    let raw = Some(RawPath::from_units(EXPAND_SZ, [0xd800, 0]));
    fixture.key.write(&raw).unwrap();
    assert_eq!(
        plan_append(&fixture.key.read().unwrap(), &[r"C:\Cys"]),
        Err(Problem::Malformed)
    );
    assert_eq!(fixture.key.read().unwrap(), raw);
    for units in [2046, 2047, 2048, 32766, 32767, 32768] {
        let value = format!("{}🐈", "x".repeat(units - 3));
        let expected = fixture_path(SZ, &value);
        fixture.key.write(&expected).unwrap();
        let read = fixture.key.read();
        if units > ABSOLUTE_LIMIT {
            assert!(read.is_err(), "oversize raw value was read");
        } else {
            assert_eq!(read.unwrap(), expected);
            assert_eq!(expected.as_ref().unwrap().bytes.len() / 2, units);
            let plan = plan_append(&expected, &[r"C:\Cys"]);
            let outcome = if units + 7 > ABSOLUTE_LIMIT {
                Problem::SizeLimit
            } else {
                Problem::PolicyLimit
            };
            assert_eq!(plan, Err(outcome));
        }
    }
}

#[test]
fn native_acl_denies_the_setter_without_changing_the_value() {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetSecurityInfo, SDDL_REVISION_1,
        SE_REGISTRY_KEY,
    };
    use windows_sys::Win32::Security::{GetSecurityDescriptorDacl, DACL_SECURITY_INFORMATION};

    let mut fixture = RegistryFixture::new("deny");
    let before = fixture_path(SZ, "unchanged");
    fixture.key.write(&before).unwrap();

    let mut token = null_mut();
    assert_ne!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) },
        0
    );
    let sid = token_sid(&unsafe { OwnedHandle::from_raw_handle(token) }).unwrap();
    let policy = wide(format!(
        "D:P(D;;0x2;;;{sid})(A;;KA;;;{sid})(A;;KA;;;SY)(A;;KA;;;BA)"
    ));
    let mut descriptor = null_mut();
    assert_ne!(
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                policy.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        },
        0
    );
    let mut present = 0;
    let mut defaulted = 0;
    let mut acl = null_mut();
    let valid =
        unsafe { GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted) };
    assert_ne!(valid, 0);
    assert_ne!(present, 0);
    let result = unsafe {
        SetSecurityInfo(
            fixture.key.0.cast(),
            SE_REGISTRY_KEY,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null_mut(),
        )
    };
    unsafe { LocalFree(descriptor) };
    win(result).unwrap();
    let mut raw = null_mut();
    assert_eq!(
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                fixture.name.as_ptr(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                &mut raw,
            )
        },
        ERROR_ACCESS_DENIED
    );
    assert_eq!(fixture.key.read().unwrap(), before);
}

const CHILD_KEY: &str = "CYS_TEST_WINDOWS_PATH_FIXTURE_KEY";

#[test]
fn windows_path_native_test_writer_child() {
    let Ok(name) = std::env::var(CHILD_KEY) else {
        return;
    };
    let token = name
        .strip_prefix(r"Software\CysPathRepairFixture-")
        .and_then(|suffix| suffix.strip_suffix("-interleave"))
        .unwrap();
    assert!(token.bytes().all(|byte| byte.is_ascii_digit()));
    let mut raw = null_mut();
    win(unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(name).as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut raw,
        )
    })
    .unwrap();
    Key(raw).write(&fixture_path(SZ, "external")).unwrap();
}

fn competing_process(key: &[u16]) {
    let name = String::from_utf16(&key[..key.len() - 1]).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .spawn_policy(ChildLifetime::Attached)
        .args([
            "--exact",
            "windows_path_repair::native::tests::windows_path_native_test_writer_child",
            "--nocapture",
        ])
        .env(CHILD_KEY, name)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "native second writer: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

#[test]
fn native_two_process_drift_barriers() {
    struct Probe<'a> {
        key: &'a mut Key,
        name: &'a [u16],
        during_set: bool,
        after_set: bool,
    }

    impl Registry for Probe<'_> {
        fn read(&mut self) -> io::Result<Image> {
            self.key.read()
        }
        fn write(&mut self, desired: &Image) -> io::Result<()> {
            if self.during_set {
                competing_process(self.name);
            }
            let result = self.key.write(desired);
            if self.after_set {
                competing_process(self.name);
            }
            result
        }
    }

    let mut fixture = RegistryFixture::new("interleave");
    let original = fixture_path(SZ, "original");
    let external = fixture_path(SZ, "external");
    let chosen = fixture_path(SZ, "original;C:\\Cys");
    fixture.key.write(&original).unwrap();
    competing_process(&fixture.name);
    assert_eq!(
        compare_write(&mut fixture.key, &original, &chosen),
        WriteResult::Drift
    );
    assert_eq!(fixture.key.read().unwrap(), external);

    fixture.key.write(&original).unwrap();
    let mut probe = Probe {
        key: &mut fixture.key,
        name: &fixture.name,
        during_set: true,
        after_set: false,
    };
    assert_eq!(
        compare_write(&mut probe, &original, &chosen),
        WriteResult::Verified
    );
    assert_eq!(
        probe.key.read().unwrap(),
        chosen,
        "open last-query/set race"
    );

    probe.key.write(&original).unwrap();
    probe.during_set = false;
    probe.after_set = true;
    assert_eq!(
        compare_write(&mut probe, &original, &chosen),
        WriteResult::Unknown
    );
    assert_eq!(probe.key.read().unwrap(), external);
}

fn receipt_profile() -> (User, std::path::PathBuf) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let local = std::env::temp_dir().join(format!(
        "CysReceiptFixture-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir(&local).unwrap();
    let mut token = null_mut();
    assert_ne!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) },
        0
    );
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let sid = token_sid(&token).unwrap();
    (
        User {
            token,
            sid,
            local: local.clone(),
            effective_path_fixture: None,
        },
        local,
    )
}

#[test]
fn native_space_only_search_entries_reach_append_and_preserve_raw_prefix() {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;

    let (mut user, local) = receipt_profile();
    let mut registry = RegistryFixture::new("space-search");
    let before = fixture_path(EXPAND_SZ, "; ; ");
    registry.key.write(&before).unwrap();

    let source = wide("; ; ");
    let mut expanded = [0_u16; 64];
    let size = unsafe {
        ExpandEnvironmentStringsW(source.as_ptr(), expanded.as_mut_ptr(), expanded.len() as u32)
    } as usize;
    assert_eq!(size, source.len());
    assert_eq!(&expanded[..size], source.as_slice());
    user.effective_path_fixture = Some(String::from_utf16(&expanded[..size - 1]).unwrap());

    let installation = fixture_installation(&user, b"Cys space-only PATH fixture");
    let executable = installation.verified.executable.clone();
    let pinned_directory = executable.parent().unwrap().to_path_buf();
    let mut transaction = fixture_transaction(&user, &registry, installation);
    transaction.bind().unwrap();
    let append = transaction.append(&user, "ascii-space-search", &[executable]);
    let written = transaction.key.read().unwrap();
    let undo = transaction.undo();
    let restored = transaction.key.read().unwrap();
    drop(transaction);

    assert!(
        matches!(append, WindowsPathResult::Changed { directories: 1, .. }),
        "{append:?}"
    );
    let raw_text = written.as_ref().unwrap().text().unwrap();
    let dir = raw_text.strip_prefix("; ; ;").expect("the exact seed and separator");
    let path = Path::new(dir);
    assert!(
        matches!(path.components().next(), Some(std::path::Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(_, _))),
        "the appended directory must have ordinary DOS/UNC spelling: {dir}"
    );
    assert_eq!(path.canonicalize().unwrap(), pinned_directory);
    assert_eq!(written, fixture_path(EXPAND_SZ, &format!("; ; ;{dir}")));
    assert!(matches!(undo, WindowsPathResult::Undone(_)), "{undo:?}");
    assert_eq!(restored, before, "undo must restore the exact raw value");
    fs::remove_dir_all(local).unwrap();
}

#[test]
fn native_space_only_search_does_not_admit_genuine_relative_entries() {
    let (mut user, local) = receipt_profile();
    let installation = fixture_installation(&user, b"Cys relative directory fixture");
    let targets = [installation.verified.executable];
    let mut observed = Vec::new();
    for entry in [r".\relative-tools", "\u{3000}"] {
        user.effective_path_fixture = Some(format!(";{entry};"));
        observed.push(
            missing_directories(&user, &targets)
                .map(|_| ())
                .map_err(|failure| failure.to_string()),
        );
    }
    fs::remove_dir_all(local).unwrap();

    for result in observed {
        assert_eq!(
            result.unwrap_err(),
            "an earlier PATH entry could not be verified"
        );
    }
}

#[test]
fn native_space_only_search_does_not_admit_a_shadowing_command() {
    let (mut user, local) = receipt_profile();
    let installation = fixture_installation(&user, b"Cys shadow directory fixture");
    let shadow = local.join("earlier");
    fs::create_dir(&shadow).unwrap();
    fs::write(shadow.join("cys.cmd"), b"fixture marker; never executed").unwrap();
    user.effective_path_fixture = Some(shadow.to_str().unwrap().to_owned());
    let result = missing_directories(&user, &[installation.verified.executable])
        .map(|_| ())
        .map_err(|failure| failure.to_string());
    fs::remove_dir_all(local).unwrap();

    assert_eq!(
        result.unwrap_err(),
        "an earlier command shadows the installed command"
    );
}

#[test]
fn native_receipt_store_reopens_its_user_owned_exclusive_lock() {
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

    let (user, local) = receipt_profile();
    let mut fixture = RegistryFixture::new("lock-owner");
    let before = fixture_path(EXPAND_SZ, "unchanged;;");
    fixture.key.write(&before).unwrap();

    let held = StateStore::open(&user).expect("create the private state and user-owned lock");
    let refused = StateStore::open(&user).err().expect("the lock is exclusive");
    assert_eq!(refused.raw_os_error(), Some(ERROR_SHARING_VIOLATION as i32));
    assert_eq!(fixture.key.read().unwrap(), before);
    drop(held);

    let lock = local.join("cys-path-repair").join("lock");
    let mut permissions = fs::metadata(&lock).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&lock, permissions).unwrap();
    let readonly = StateStore::open(&user);
    let mut permissions = fs::metadata(&lock).unwrap().permissions();
    permissions.set_readonly(false);
    fs::set_permissions(&lock, permissions).unwrap();
    assert!(readonly.is_err(), "read-only state must be refused");
    assert_eq!(fixture.key.read().unwrap(), before);

    drop(StateStore::open(&user).expect("reopen the same private lock"));
    assert_eq!(fixture.key.read().unwrap(), before);
    fs::remove_dir_all(local).unwrap();
}

// Model journal payloads separately from filesystem ownership. A hosted test
// process can default bare fs::write files to Administrators, which would
// reject these fixtures before their intended recovery and capacity cells.
fn write_fixture_receipt(user: &User, path: &Path, bytes: &[u8]) {
    use std::io::Write;
    use windows_sys::Win32::Storage::FileSystem::CREATE_NEW;

    let mut file = store::private_file(path, &user.sid, 0, CREATE_NEW).unwrap();
    file.write_all(bytes).unwrap();
}

#[test]
fn native_receipt_stage_exceeds_max_path_under_a_shorter_directory() {
    let (mut user, local) = receipt_profile();
    let used = local.as_os_str().encode_wide().count() + 2 + "cys-path-repair".len();
    assert!(used < 239, "the disposable profile must start with a short path");
    user.local = local.join("p".repeat(239 - used));
    fs::create_dir(&user.local).unwrap();
    let root = user.local.join("cys-path-repair");
    assert!(root.as_os_str().encode_wide().count() < 248);
    let staged = root.join("000001.json.0123456789abcdef.tmp");
    assert!(staged.as_os_str().encode_wide().count() > 260);

    let mut store = StateStore::open(&user).unwrap();
    write_fixture_receipt(&user, &staged, b"left over from an interrupted stage");
    store.record(Event::Claim { run: "long-stage".into() }).unwrap();
    drop(store);

    let reopened = StateStore::open(&user).unwrap();
    assert!(reopened.claimed("long-stage").unwrap());
    assert_eq!(fs::read(&staged).unwrap(), b"left over from an interrupted stage");
    drop(reopened);
    fs::remove_dir_all(local).unwrap();
}

#[test]
fn native_receipt_restart_uses_intent_after_interrupted_applied() {
    for (tag, final_junk, temp) in [
        ("before-write", None, Some(&b""[..])),
        ("mid-write", None, Some(&b"{\"schema\":1,"[..])),
        ("after-sync", None, None),
        ("foreign-stage", None, None),
        ("legacy-empty-final", Some(&b""[..]), None),
        ("legacy-truncated-final", Some(&b"{\"schema\":1,"[..]), None),
        ("complete-final", None, None),
    ] {
        let (user, local) = receipt_profile();
        let folder = local.join("cys-path-repair");
        let installation = fixture_installation(&user, b"restart fixture command");
        let mut fixture = RegistryFixture::new(tag);
        let mut store = StateStore::open(&user).unwrap();
        let before = if tag == "legacy-empty-final" {
            None
        } else {
            fixture_path(EXPAND_SZ, "prefix;; ")
        };
        let after = plan_append(&before, &[r"C:\Cys"]).unwrap();
        if before.is_some() {
            fixture.key.write(&before).unwrap();
        }
        // RegDeleteValueW on a fresh, already absent value returns
        // FILE_NOT_FOUND. The fixture must prove absence without deleting.
        assert_eq!(fixture.key.read().unwrap(), before, "{tag}: preimage");
        let run = "install:fixture".to_owned();
        store.record(Event::Claim { run: run.clone() }).unwrap();
        store
            .record(Event::Intent {
                change: Change {
                    operation: Operation::Append,
                    run,
                    before: before.clone(),
                    after: after.clone(),
                },
            })
            .unwrap();
        assert_eq!(
            compare_write(&mut fixture.key, &before, &after),
            WriteResult::Verified
        );
        let next = store.journal.sequence + 1;
        if tag == "complete-final" {
            store.record(Event::Applied).unwrap();
        }
        drop(store);
        if let Some(bytes) = temp {
            write_fixture_receipt(&user, &folder.join(format!("{next:06}.0.tmp")), bytes);
        }
        if matches!(tag, "after-sync" | "foreign-stage") {
            let (sid, suffix) = if tag == "foreign-stage" {
                ("foreign", "TMP")
            } else {
                (user.sid.as_str(), "tmp")
            };
            let complete = serde_json::to_vec(&Record {
                schema: 1,
                sid: sid.into(),
                value: SUBJECT.into(),
                event: Event::Applied,
            })
            .unwrap();
            write_fixture_receipt(&user, &folder.join(format!("{next:06}.0.{suffix}")), &complete);
        }
        if let Some(bytes) = final_junk {
            write_fixture_receipt(&user, &folder.join(format!("{next:06}.json")), bytes);
        }
        let mut raw = null_mut();
        win(unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                fixture.name.as_ptr(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                &mut raw,
            )
        })
        .unwrap();
        let mut txn = Transaction {
            key: Key(raw),
            store: StateStore::open(&user).unwrap(),
            installation: installation.clone(),
        };
        assert_eq!(
            txn.key.read().unwrap(),
            after,
            "{tag}: postimage before recovery"
        );
        assert_eq!(
            txn.store.journal.ledger.pending.is_some(),
            tag != "complete-final",
            "{tag}: pending"
        );
        txn.recover().unwrap();
        let run = format!("undo:{tag}");
        let change = txn.store.journal.ledger.undo_change(run.clone()).unwrap();
        assert!(txn.claim(&run).unwrap());
        assert!(
            matches!(txn.change(change), WindowsPathResult::Undone(_)),
            "{tag}"
        );
        assert_eq!(txn.key.read().unwrap(), before);
        drop(txn);

        // Reopen again and run a second checked write with the old partial
        // receipt still on disk. This reaches the actual registry setter.
        let mut raw = null_mut();
        win(unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                fixture.name.as_ptr(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                &mut raw,
            )
        })
        .unwrap();
        let mut later = Transaction {
            key: Key(raw),
            store: StateStore::open(&user).unwrap(),
            installation: installation.clone(),
        };
        assert!(later.store.journal.ledger.active.is_empty());
        assert!(later.claim("later").unwrap());
        assert!(matches!(
            later.change(Change {
                operation: Operation::Append,
                run: "later".into(),
                before: before.clone(),
                after: after.clone(),
            }),
            WindowsPathResult::Changed { .. }
        ));
        assert_eq!(later.key.read().unwrap(), after);
        drop(later);
        fs::remove_dir_all(local).unwrap();
    }
}

fn fixture_event(user: &User, ordinal: usize, event: Event) {
    let path = user
        .local
        .join("cys-path-repair")
        .join(format!("{ordinal:06}.json"));
    let payload = serde_json::to_vec(&Record {
        schema: 1,
        sid: user.sid.clone(),
        value: SUBJECT.into(),
        event,
    })
    .unwrap();
    write_fixture_receipt(user, &path, &payload);
}

#[test]
fn native_receipt_capacity_preserves_exact_undo_across_reopen() {
    for legacy in [false, true] {
        let tag = if legacy {
            "capacity-legacy"
        } else {
            "capacity"
        };
        let (user, local) = receipt_profile();
        let mut fixture = RegistryFixture::new(tag);
        let initial_install = fixture_installation(&user, b"initial capacity fixture command");
        let generation = initial_install.verified.generation.clone();
        drop(StateStore::open(&user).unwrap());
        fixture_event(
            &user,
            1,
            Event::Bind {
                generation: generation.clone(),
            },
        );
        let initial = if legacy { 2045 } else { 2046 };
        for ordinal in 2..=initial {
            fixture_event(
                &user,
                ordinal,
                Event::Claim {
                    run: format!("noop:{ordinal}"),
                },
            );
        }

        let before = if legacy {
            None
        } else {
            fixture_path(EXPAND_SZ, "original;; ")
        };
        if before.is_some() {
            fixture.key.write(&before).unwrap();
        }
        assert_eq!(fixture.key.read().unwrap(), before);
        let after = plan_append(&before, &[r"C:\Cys"]).unwrap();
        let change = Change {
            operation: Operation::Append,
            run: "near-capacity".into(),
            before: before.clone(),
            after: after.clone(),
        };
        if legacy {
            fixture_event(
                &user,
                initial + 1,
                Event::Claim {
                    run: change.run.clone(),
                },
            );
            fixture_event(
                &user,
                initial + 2,
                Event::Intent {
                    change: change.clone(),
                },
            );
            write_fixture_receipt(
                &user,
                &local.join("cys-path-repair").join("002048.json"),
                b"{\"schema\":1,",
            );
            assert_eq!(
                compare_write(&mut fixture.key, &before, &after),
                WriteResult::Verified
            );
        }
        let reopen = |installation| {
            let mut raw = null_mut();
            win(unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    fixture.name.as_ptr(),
                    0,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    &mut raw,
                )
            })
            .unwrap();
            Transaction {
                key: Key(raw),
                store: StateStore::open(&user).unwrap(),
                installation,
            }
        };
        if !legacy {
            let mut txn = reopen(initial_install.clone());
            txn.prepare_new().unwrap();
            assert_eq!(txn.store.journal.tail_count(), 0);
            assert!(txn.claim(&change.run).unwrap());
            assert!(matches!(
                txn.change(change),
                WindowsPathResult::Changed { .. }
            ));
        }
        let installed_upgrade = fixture_installation(&user, b"upgraded capacity fixture command");
        let mut txn = reopen(installed_upgrade.clone());
        assert!(txn.store.journal.ledger.pending.is_some() == legacy);
        txn.recover().unwrap();
        let sequence = txn.store.journal.sequence;
        assert_eq!(sequence, 2049);
        assert_eq!(txn.key.read().unwrap(), after);
        assert!(matches!(txn.undo(), WindowsPathResult::Undone(_)));
        assert_eq!(
            txn.store.journal.ledger.generation.as_deref(),
            Some(installed_upgrade.verified.generation.as_str())
        );
        assert_eq!(txn.key.read().unwrap(), before);
        drop(txn);
        let mut txn = reopen(installed_upgrade);
        assert_eq!(txn.store.journal.sequence, sequence + 4);
        assert!(matches!(txn.undo(), WindowsPathResult::Quiet));
        assert_eq!(txn.key.read().unwrap(), before);
        drop(txn);
        fs::remove_dir_all(local).unwrap();
    }
}

fn fixture_installation(user: &User, contents: &[u8]) -> Installation {
    let directory = user.local.join("cys");
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("cys-installed-version.txt"),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap();
    let caller = directory.join("cys.exe");
    fs::write(&caller, contents).unwrap();
    Installation::capture(user, "cys.exe", caller).unwrap()
}

fn fixture_transaction(
    user: &User,
    fixture: &RegistryFixture,
    installation: Installation,
) -> Transaction {
    let mut raw = null_mut();
    win(unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            fixture.name.as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut raw,
        )
    })
    .unwrap();
    Transaction {
        key: Key(raw),
        store: StateStore::open(user).unwrap(),
        installation,
    }
}

fn fixture_active_append(txn: &mut Transaction) -> Change {
    txn.bind().unwrap();
    let before = txn.key.read().unwrap();
    let after = plan_append(&before, &[r"C:\Cys"]).unwrap();
    let change = Change {
        operation: Operation::Append,
        run: "initial".into(),
        before,
        after,
    };
    assert!(txn.claim("initial").unwrap());
    assert!(matches!(
        txn.change(change.clone()),
        WindowsPathResult::Changed { .. }
    ));
    change
}

#[test]
fn native_superseded_unrecorded_installation_cannot_rebind_or_undo() {
    let (user, local) = receipt_profile();
    let fixture = RegistryFixture::new("superseded-install");
    let a = fixture_installation(&user, b"installed A");
    let mut first = fixture_transaction(&user, &fixture, a);
    let append = fixture_active_append(&mut first);
    drop(first);

    let b = fixture_installation(&user, b"installed B before its callback");
    {
        let mut b_authorized = fixture_transaction(&user, &fixture, b.clone());
        {
            let _held = b_authorized.installation.verify_locked().unwrap();
            assert!(fs::write(&b.verified.executable, b"cannot replace while pinned").is_err());
        }
        let sequence = b_authorized.store.journal.sequence;
        let undo = b_authorized
            .store
            .journal
            .ledger
            .undo_change("b-pending".into())
            .unwrap();
        // A replacement at the independently checked mutation boundary.
        let _c = fixture_installation(&user, b"installed C replaces B");
        assert!(b_authorized.claim(&undo.run).unwrap());
        assert!(b_authorized.change(undo).refused());
        assert_eq!(b_authorized.key.read().unwrap(), append.after);
        assert!(b_authorized.store.journal.sequence >= sequence);
    }
    let c = fixture_installation(&user, b"installed C replaces B");
    let mut current = fixture_transaction(&user, &fixture, c);
    current.recover().unwrap();
    current.bind().unwrap();
    let c_generation = current.store.journal.ledger.generation.clone();
    let settled = current.store.journal.sequence;
    drop(current);

    let mut resumed_b = fixture_transaction(&user, &fixture, b);
    let result = resumed_b.undo();
    assert!(result.refused());
    assert!(result.message().unwrap().contains("installation changed"));
    assert_eq!(resumed_b.key.read().unwrap(), append.after);
    assert_eq!(resumed_b.store.journal.ledger.generation, c_generation);
    assert_eq!(resumed_b.store.journal.sequence, settled);
    drop(resumed_b);
    fs::remove_dir_all(local).unwrap();
}

#[test]
fn native_guided_kind_restoration_restores_exact_undo() {
    let (user, local) = receipt_profile();
    let mut fixture = RegistryFixture::new("restore-active-kind");
    fixture
        .key
        .write(&fixture_path(EXPAND_SZ, "original;%TOOLS%"))
        .unwrap();
    let installation = fixture_installation(&user, b"verified installation");
    let mut install = fixture_transaction(&user, &fixture, installation.clone());
    let append = fixture_active_append(&mut install);
    drop(install);

    let mut flipped = append.after.clone().unwrap();
    flipped.kind = SZ;
    let flipped = Some(flipped);
    fixture.key.write(&flipped).unwrap();
    let mut guided = fixture_transaction(&user, &fixture, installation.clone());
    let result = finish_guided_transaction(&mut guided, &user, &append.after, "guided:flip", &[]);
    assert!(matches!(
        result, WindowsPathResult::Corrected { append, .. }
            if matches!(*append, WindowsPathResult::Quiet)
    ));
    assert_eq!(guided.key.read().unwrap(), append.after);
    drop(guided);

    let mut installed_undo = fixture_transaction(&user, &fixture, installation);
    assert!(matches!(
        installed_undo.undo(),
        WindowsPathResult::Undone(_)
    ));
    assert_eq!(installed_undo.key.read().unwrap(), append.before);
    drop(installed_undo);
    fs::remove_dir_all(local).unwrap();
}
