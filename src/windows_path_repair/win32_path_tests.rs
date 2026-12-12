use super::extended_win32_path;

fn assert_path(path: &str, expected: &str) {
    let units: Vec<u16> = path.encode_utf16().collect();
    let expected: Vec<u16> = expected.encode_utf16().chain([0]).collect();
    assert_eq!(extended_win32_path(&units).unwrap(), expected);
}

#[test]
fn windows_path_repair_extends_drive_and_unc_paths() {
    assert_path(r"C:\Fixture\commands\猫", r"\\?\C:\Fixture\commands\猫");
    assert_path(r"\\server\share\receipt", r"\\?\UNC\server\share\receipt");
    assert_path("D:/Fixture/commands/receipt", r"\\?\D:\Fixture\commands\receipt");
}

#[test]
fn windows_path_repair_extends_a_long_stage_below_a_shorter_parent() {
    let parent = format!(r"C:\{}", "p".repeat(234));
    let staged = format!(r"{parent}\000001.json.0123456789abcdef.tmp");
    assert!(parent.encode_utf16().count() < 248);
    assert!(staged.encode_utf16().count() > 260);
    assert_path(&staged, &format!(r"\\?\{staged}"));
}

#[test]
fn windows_path_repair_preserves_verbatim_paths_and_raw_wide_units() {
    assert_path(r"\\?\C:\user\lock", r"\\?\C:\user\lock");
    assert_path(
        r"\\?\UNC\server\share\receipt",
        r"\\?\UNC\server\share\receipt",
    );
    let mut units = [r"C:\".encode_utf16().collect::<Vec<_>>(), vec![0xd800]].concat();
    let expected = [
        r"\\?\".encode_utf16().collect::<Vec<_>>(),
        units.clone(),
        vec![0],
    ]
    .concat();
    assert_eq!(extended_win32_path(&units).unwrap(), expected);
    units.push(0);
    assert!(extended_win32_path(&units).is_err());
}

#[test]
fn windows_path_repair_refuses_ambiguous_or_nonabsolute_inputs() {
    for path in [
        "",
        "lock",
        r"C:lock",
        r"\lock",
        r"\\server",
        r"\\.\C:\lock",
        r"C:\a\..\lock",
    ] {
        let units: Vec<u16> = path.encode_utf16().collect();
        assert_eq!(
            extended_win32_path(&units).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput,
            "{path:?}"
        );
    }
}
