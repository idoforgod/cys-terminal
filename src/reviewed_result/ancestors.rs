#![cfg(target_os = "macos")]
use super::{render, request};
use std::fs;

#[test]
fn regular_ancestor_is_unreadable_even_for_a_resource_fork() {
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
            // In the library the binary's main() is not reachable: call request + render,
            // which give main() its exit code and stdout row (Ok = empty stderr).
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let out = request(&args).and_then(|req| render(&root, req));
            let exact = matches!(&out, Ok((12, row)) if *row == expected);
            println!("{} {path} exact={exact} out={out:?}", args[0]);
            if !exact {
                failures += 1;
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
    assert_eq!(failures, 0);
}
