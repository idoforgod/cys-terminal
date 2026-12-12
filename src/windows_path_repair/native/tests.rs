use super::*;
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
                KEY_QUERY_VALUE | KEY_SET_VALUE,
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
fn native_query_only_handle_refuses_registry_write() {
    let mut fixture = RegistryFixture::new("deny");
    let before = fixture_path(SZ, "unchanged");
    fixture.key.write(&before).unwrap();
    let mut readonly = null_mut();
    win(unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            fixture.name.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut readonly,
        )
    })
    .unwrap();
    assert_eq!(
        compare_write(&mut Key(readonly), &before, &fixture_path(SZ, "wrong")),
        WriteResult::Unchanged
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
