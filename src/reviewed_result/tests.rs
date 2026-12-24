use super::*;
use std::fs;
use std::os::unix::fs::symlink;

const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
fn select() -> Request<'static> {
    Request {
        task: "A-b_9",
        version: "1",
        digest: Some(HASH),
    }
}

fn line(path: &str) -> String {
    format!("reviewed-v1\tA-b_9\t1\t{path}\tapplication/a.+_0-x\t{HASH}\n")
}

#[test]
fn reference_grammar() {
    let args = |task: &str, v: &str| ["--reviewed-result".into(), task.into(), v.into()];
    assert!(request(&args(&"a".repeat(64), "4294967295")).is_ok());
    for bad in ["", "_a", "-b", ".", "a.b", "a/b", "é", &"A".repeat(65)] {
        assert_eq!(request(&args(bad, "1")).unwrap_err(), Refusal::Reference);
    }
    for bad in ["", "0", "+1", "01", "1 ", "4294967296", "-1"] {
        assert_eq!(request(&args("A", bad)).unwrap_err(), Refusal::Reference);
    }
    for bad in [
        "",
        "Javis-reviewed:A/1/x",
        &format!("javis-reviewed:A/1/{HASH}/"),
        &format!("javis-reviewed:A/1/{}", HASH.to_uppercase()),
    ] {
        assert_eq!(
            request(&["--resolve-reviewed".into(), bad.into()]).unwrap_err(),
            Refusal::Reference
        );
    }
}

#[test]
fn record_before_path() {
    let bad_path = line("../a");
    for bad in [
        line(""),
        line("a\tb"),
        line("a\nb"),
        format!("\u{feff}{bad_path}"),
        bad_path.trim_end().into(),
        format!("{bad_path}\n"),
        bad_path.replace("A-b", "a-b"),
        bad_path.replace("\t1\t", "\t2\t"),
        bad_path.replace(HASH, &HASH.to_uppercase()),
        bad_path.replace("application", "Text"),
        bad_path.replace("application", ""),
        bad_path.replace("/a.", "/."),
        bad_path.replace("/a.", "/a/b."),
        bad_path.replace("/a.", "/a;"),
        bad_path.replace("/a.", "/"),
    ] {
        assert_eq!(
            parse(&bad, &select()).unwrap_err(),
            Refusal::Record,
            "{bad:?}"
        );
    }
    for bad in [
        "/root", "D:file", "a\\b", "x/", "a//b", ".", "a/./b", "..", "a/../b", "a\0b", "a\rb",
        "b\u{7f}", "a\u{85}",
    ] {
        assert_eq!(
            parse(&line(bad), &select()).unwrap_err(),
            Refusal::Path,
            "{bad:?}"
        );
    }
    let path = " %2e%2e/텍스트  ";
    assert_eq!(parse(&line(path), &select()).unwrap().path, path);
}

#[test]
fn locations_and_order() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("reviewed-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("round/reviewed-results/A-b_9");
    let record = dir.join("1.tsv");
    let data = root.join("data");
    assert_eq!(
        render(Path::new("."), select()).unwrap_err(),
        Refusal::Reference
    );
    assert_eq!(render(&root, select()).unwrap_err(), Refusal::Record);
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir(&data).unwrap();
    fs::write(&record, [0xff]).unwrap();
    assert_eq!(render(&root, select()).unwrap_err(), Refusal::Record);
    let literal = "data/ 안녕 %2f ";
    fs::write(root.join(literal), b"abc").unwrap();
    fs::write(&record, line(literal)).unwrap();
    assert_eq!(render(&root, select()).unwrap().0, 0);
    for (path, code) in [("absent/name", 11), ("data", 12)] {
        fs::write(&record, line(path)).unwrap();
        assert_eq!(render(&root, select()).unwrap().0, code);
    }
    symlink(&data, root.join("alias")).unwrap();
    fs::write(&record, line("alias/x")).unwrap();
    assert_eq!(render(&root, select()).unwrap_err(), Refusal::Path);
    fs::rename(&record, dir.join("prior")).unwrap();
    symlink("prior", &record).unwrap();
    assert_eq!(render(&root, select()).unwrap_err(), Refusal::Path);
    fs::rename(&dir, root.join("saved")).unwrap();
    symlink(root.join("saved"), &dir).unwrap();
    assert_eq!(
        files::record(&dir.join("prior")).unwrap_err(),
        Failure::Unsafe
    );
    fs::remove_dir_all(root).unwrap();
}
