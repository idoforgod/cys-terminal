#[path = "../src/mac_update_archive.rs"]
mod archive;
use std::io::Cursor;

fn raw(entries: &[(&str, u8, &str)]) -> Vec<u8> {
    let mut tar = Vec::new();
    for (name, kind, target) in entries {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[156] = *kind;
        h[157..157 + target.len()].copy_from_slice(target.as_bytes());
        h[257..263].copy_from_slice(b"ustar\0");
        h[124..135].copy_from_slice(if *kind == b'0' { b"00000000001" } else { b"00000000000" });
        h[148..156].fill(b' ');
        let checksum: usize = h.iter().map(|b| usize::from(*b)).sum();
        h[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
        tar.extend(h);
        if *kind == b'0' { tar.extend([0; 512]); }
    }
    tar.extend([0; 1024]);
    tar
}

#[test]
fn reject_ambiguous_update_paths_before_extraction() {
    let mut items = vec![
        ("cys.app/", b'5', ""), ("cys.app/Contents/", b'5', ""),
        ("cys.app/Contents/MacOS/", b'5', ""), ("cys.app/Contents/MacOS/cys", b'0', ""),
        ("cys.app/alias", b'2', "Contents/MacOS/cys"),
    ];
    let ok = raw(&items);
    assert!(archive::validate(Cursor::new(&ok)).is_ok());
    for bad in [
        ("other.app/", b'5', ""), ("/cys.app/extra", b'0', ""),
        ("cys.app/../out", b'0', ""), ("cys.app/alias/file", b'0', ""),
        ("cys.app/escape", b'2', "../outside"), ("cys.app/sneak", b'x', ""),
        ("cys.app/duplicate", b'1', "cys.app/Contents/MacOS/cys"),
    ] {
        items.push(bad);
        assert!(archive::validate(Cursor::new(raw(&items))).is_err(), "{bad:?}");
        items.pop();
    }
    let mut appended = ok.clone();
    appended.extend(&ok);
    assert!(archive::validate(Cursor::new(appended)).is_err());
    assert!(archive::validate(Cursor::new(&ok[..ok.len() - 1])).is_err());
    let mut corrupt = ok;
    corrupt[151] ^= 1;
    assert!(archive::validate(Cursor::new(corrupt)).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn rejection_leaves_destination_bytes_and_staging_untouched() {
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("cys-archive-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let dest = root.join("cys.app");
    std::fs::create_dir(&dest).unwrap();
    let old = dest.join("original");
    std::fs::write(&old, b"old").unwrap();
    for other in ["second.app/", "/absolute", "loose", "cys.app/../out"] {
        let raw = raw(&[
            ("cys.app/", b'5', ""), ("cys.app/Contents/", b'5', ""),
            ("cys.app/Contents/MacOS/", b'5', ""), ("cys.app/Contents/MacOS/cys", b'0', ""),
            (other, b'5', ""),
        ]);
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(&raw).unwrap();
        let result = cys::app_bundle::stage_mac_update(&gzip.finish().unwrap(), &root.join("stage"));
        assert!(result.is_err());
        assert!(!root.join("stage").exists());
        assert_eq!(std::fs::read(&old).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn cancel_then_retry_in_the_same_process() {
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("retry-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let raw = raw(&[
        ("cys.app/", b'5', ""), ("cys.app/Contents/", b'5', ""),
        ("cys.app/Contents/MacOS/", b'5', ""), ("cys.app/Contents/MacOS/cys", b'0', ""),
    ]);
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&raw).unwrap();
    let bytes = gzip.finish().unwrap();
    for _ in 0..2 {
        let staged = cys::app_bundle::stage_mac_update(&bytes, &root.join("stage")).unwrap();
        drop(staged); // cancelled before swap
        assert!(!root.join("stage").exists());
    }
    std::fs::remove_dir(root).unwrap();
}
