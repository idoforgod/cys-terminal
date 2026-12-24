//! A4264 W2: the reviewed-result reader through the shipped `cys reviewed-result` entry.
//! `regular_ancestor_is_unreadable_even_for_a_resource_fork` is the reviewed crate's binary-level test
//! (406a30a2 `tests/ancestors.rs`) with one change: it runs `cys reviewed-result` instead of the crate's own
//! binary (carry C-A4264-W1-1: exit 12, exact stdout, empty stderr, for both operations).
use std::process::Command;

#[cfg(target_os = "macos")]
#[test]
fn regular_ancestor_is_unreadable_even_for_a_resource_fork() {
    use std::fs;
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("reviewed-ancestor-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let records = root.join("round/reviewed-results/A");
    fs::create_dir_all(&records).unwrap();
    fs::write(root.join("ordinary"), b"data").unwrap();
    assert!(root.join("ordinary").is_file());
    let fork = "ordinary/..namedfork/rsrc";
    fs::write(root.join(fork), b"abc").unwrap();
    assert_eq!(fs::read(root.join(fork)).unwrap(), b"abc");
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let link = format!("javis-reviewed:A/1/{hash}");
    let mut failures = 0;
    for path in ["ordinary/child", fork] {
        fs::write(
            records.join("1.tsv"),
            format!("reviewed-v1\tA\t1\t{path}\ttext/plain\t{hash}\n"),
        )
        .unwrap();
        let expected = format!(
            "UNREADABLE\tA\t1\t{path}\ttext/plain\t{hash}\t-\t-\tReviewed file cannot be read.\n"
        );
        for args in [
            &["--reviewed-result", "A", "1"][..],
            &["--resolve-reviewed", link.as_str()],
        ] {
            let out = Command::new(env!("CARGO_BIN_EXE_cys"))
                .arg("reviewed-result")
                .env("CYS_PACK_DIR", &root)
                .args(args)
                .output()
                .unwrap();
            let exact = out.status.code() == Some(12)
                && out.stdout == expected.as_bytes()
                && out.stderr.is_empty();
            println!(
                "{} {path} exact={exact} exit={:?} stderr={} stdout={:?}",
                args[0],
                out.status.code(),
                out.stderr.len(),
                String::from_utf8_lossy(&out.stdout)
            );
            if !exact {
                failures += 1;
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
    assert_eq!(failures, 0);
}

/// Everything after `reviewed-result` reaches the reader unparsed: a help flag is not the CLI's help but a bad
/// reference, refused by the reader's own rule (exit 64, empty stdout, its one stderr line).
#[cfg(target_os = "macos")]
#[test]
fn arguments_after_the_entry_reach_the_reader_unparsed() {
    for args in [&["--help"][..], &["-h"], &[], &["--reviewed-result", "A"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_cys"))
            .arg("reviewed-result")
            .args(args)
            .env("CYS_PACK_DIR", std::env::temp_dir())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(64), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert_eq!(out.stderr, b"REFUSED\tInvalid review reference.\n", "{args:?}");
    }
}

/// FIX1 (head ruling on codex 97e48a1078ab6c9b): the argument vector after `reviewed-result` is the reader's, exactly as
/// given. A `--` before, inside or after the operation and the CLI's own global `--socket` after the entry are bad
/// references to the reviewed reader, so they are refused (exit 64) before any record is opened, through both entries.
#[cfg(target_os = "macos")]
#[test]
fn the_entries_refuse_exactly_where_the_reviewed_reader_refuses() {
    use std::fs;
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("reviewed-argv-{}", std::process::id()));
    let records = root.join("round/reviewed-results/A");
    fs::create_dir_all(&records).unwrap();
    fs::write(root.join("doc.txt"), b"abc").unwrap();
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    fs::write(
        records.join("1.tsv"),
        format!("reviewed-v1\tA\t1\tdoc.txt\ttext/plain\t{hash}\n"),
    )
    .unwrap();
    let link = format!("javis-reviewed:A/1/{hash}");
    let link = link.as_str();
    let row = format!(
        "MATCH\tA\t1\tdoc.txt\ttext/plain\t{hash}\t{hash}\t{link}\tReviewed file matches.\n"
    );
    let report = concat!(env!("CARGO_MANIFEST_DIR"), "/cysjavis-pack/bin/javis_report.py");
    let cys = env!("CARGO_BIN_EXE_cys");
    let run = |via_report: bool, before: &[&str], args: &[&str]| {
        let mut command = if via_report {
            let mut command = Command::new("python3");
            command.args(["-I", "-B", report]).env("CYS_BIN", cys);
            command
        } else {
            let mut command = Command::new(cys);
            command.args(before).arg("reviewed-result");
            command
        };
        let out = command.args(args).env("CYS_PACK_DIR", &root).output().unwrap();
        (
            out.status.code(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let matches = (Some(0), row.clone(), String::new());
    let refused = (Some(64), String::new(), "REFUSED\tInvalid review reference.\n".to_string());
    let mut wrong = Vec::new();
    let mut check = |label: String, got: (Option<i32>, String, String), want: Option<&(Option<i32>, String, String)>| {
        println!("{label}: exit={:?} stdout={:?} stderr={:?}", got.0, got.1, got.2);
        // No `want`: not one of the report's two operations, so its own argument parser refuses it (exit 2), with no row.
        let right = want.map_or(got.0 == Some(2) && got.1.is_empty(), |want| got == *want);
        if !right {
            wrong.push(label);
        }
    };
    let valid = [&["--reviewed-result", "A", "1"][..], &["--resolve-reviewed", link]];
    for args in valid {
        check(format!("cys {args:?}"), run(false, &[], args), Some(&matches));
        check(format!("report {args:?}"), run(true, &[], args), Some(&matches));
        check(format!("cys --socket before {args:?}"), run(false, &["--socket", "/nonexistent/sock"], args), Some(&matches));
    }
    let op_first = [
        &["--reviewed-result", "--", "A", "1"][..],
        &["--reviewed-result", "A", "1", "--"],
        &["--resolve-reviewed", "--", link],
        &["--resolve-reviewed", link, "--"],
        &["--reviewed-result", "A", "1", "--socket", "/nonexistent/sock"],
    ];
    for args in op_first {
        check(format!("cys {args:?}"), run(false, &[], args), Some(&refused));
        check(format!("report {args:?}"), run(true, &[], args), Some(&refused));
    }
    let op_later = [
        &["--", "--reviewed-result", "A", "1"][..],
        &["--", "--resolve-reviewed", link],
        &["--socket", "/nonexistent/sock", "--reviewed-result", "A", "1"],
        &["--socket=/nonexistent/sock", "--reviewed-result", "A", "1"],
        &["--socket", "/nonexistent/sock", "--resolve-reviewed", link],
        &["--socket"],
    ];
    for args in op_later {
        check(format!("cys {args:?}"), run(false, &[], args), Some(&refused));
        check(format!("report {args:?}"), run(true, &[], args), None);
    }
    fs::remove_dir_all(&root).unwrap();
    assert!(wrong.is_empty(), "answers that differ from the reviewed reader: {wrong:#?}");
}

/// Off macOS there is no reader (the module is macOS-only): the entry refuses before any file is read, never a row.
#[cfg(not(target_os = "macos"))]
#[test]
fn off_macos_the_entry_refuses() {
    let out = Command::new(env!("CARGO_BIN_EXE_cys"))
        .args(["reviewed-result", "--reviewed-result", "A", "1"])
        .env("CYS_PACK_DIR", std::env::temp_dir())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(64));
    assert!(out.stdout.is_empty());
    assert_eq!(out.stderr, b"REFUSED\tReviewed results can be read only on macOS.\n");
}
