//! A5824 (CEO) - the public release tree holds no private text: every hit is explained, or this test fails.
//!
//! What it reads: every file `git ls-files` lists in this checkout (its NAME and, for a text file, its lines; a file with a NUL
//! byte in its first 8,000 bytes is binary and only its name is read - git's own rule).
//! What it looks for (the release scan's four tree classes, A5812 count-only, per OCCURRENCE): `mail` (an address shape),
//! `home` (the builder's home folder), `token_like` (credential shapes), `session` (a hosted session link). The fifth class
//! of that scan, `local`, reads a private pattern file outside the repository; it stays with scripts/secret-scan.sh.
//! What explains a hit, and nothing else does (head 712, A5824 Q1: "by a fixed list in the check, not by feeling"):
//!   1. the FIXED LIST - an address under RFC 2606 / RFC 6761 reserved names (example.com, example.net, example.org and their
//!      sub-names; any name under .example, .test, .invalid, .localhost) or GitHub's no-reply form;
//!   2. a row of EXPLAINED below: (path, class, SHA-256 prefix of the matched text, why). A row that explains nothing fails too.
//! The report never prints a matched text: only path:line, class and the SHA-256 prefix.

use regex::bytes::Regex;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

const MAIL: &str = r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z][A-Za-z]+";
/// A home folder - `/Users/<name>`, `/home/<name>`, `<drive>:\Users\<name>\` - is a hit only when <name> is the builder's
/// account (the release scan names it; this file holds only the SHA-256 prefix of the name, so it never carries the name).
const HOME: &str = r"/Users/([^/ \t]+)(?:[/ \t]|$)|/home/([^/ \t]+)(?:[/ \t]|$)|[A-Za-z]:[\\/]Users[\\/]([^\\/ \t]+)[\\/]";
const BUILDERS: &[&str] = &["896d956d2a965ce2"];
const TOKEN: &str = r"gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{50,}|sk-(ant-)?[A-Za-z0-9_-]{24,}|AKIA[A-Z0-9]{16}|xox[baprs]-[A-Za-z0-9-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----";
const SESSION: &str = r"claude\.ai/code/session_";

/// (path - or "*" for a file NAME anywhere in the tree -, class, first 16 hex digits of SHA-256 of the matched text, why).
const EXPLAINED: &[(&str, &str, &str, &str)] = &[
    ("LICENSE", "mail", "62710dd541de50bd", "G5 the published security contact, on purpose (CEO A5836)"),
    ("README.md", "mail", "62710dd541de50bd", "G5 the published security contact, on purpose (CEO A5836)"),
    ("README.en.md", "mail", "62710dd541de50bd", "G5 the published security contact, on purpose (CEO A5836)"),
    ("SECURITY.md", "mail", "62710dd541de50bd", "G5 the published security contact, on purpose (CEO A5836)"),
    ("cysjavis-pack/bin/tests/test_orchestra_todo_path.py", "token_like", "6046a37b0cacd534", "G6 a made-up token-shaped file-name fixture"),
    ("cysjavis-pack/bin/tests/test_u9_task_frame_en.py", "token_like", "6046a37b0cacd534", "G6 a made-up token-shaped file-name fixture"),
    ("cysjavis-pack/bin/tests/test_u9_task_frame_en.py", "token_like", "49cc80972c2d818a", "G6 a made-up token-shaped file-name fixture"),
    ("*", "path-token_like", "6046a37b0cacd534", "G7 the file name of that fixture"),
    ("*", "path-token_like", "49cc80972c2d818a", "G7 the file name of that fixture"),
    ("*", "path-mail", "289853425b2d5882", "G7 a platform icon file name (a scale suffix after @), not an address"),
];

#[derive(Debug, Clone, PartialEq)]
struct Hit {
    path: String,
    line: usize,
    class: String,
    sha16: String,
    fixed_list: bool,
}

struct Rules {
    any: Regex,
    mail: Regex,
    home: Regex,
    token: Regex,
    session: Regex,
    builders: Vec<String>,
}

impl Rules {
    fn new(builders: &[&str]) -> Rules {
        let any = format!("(?m)(?:{MAIL})|(?:{HOME})|(?:{TOKEN})|(?:{SESSION})");
        Rules {
            any: Regex::new(&any).unwrap(),
            mail: Regex::new(MAIL).unwrap(),
            home: Regex::new(HOME).unwrap(),
            token: Regex::new(TOKEN).unwrap(),
            session: Regex::new(SESSION).unwrap(),
            builders: builders.iter().map(|s| s.to_string()).collect(),
        }
    }
}

fn sha16(text: &[u8]) -> String {
    Sha256::digest(text)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The fixed list: RFC 2606 / RFC 6761 reserved names and GitHub's no-reply form.
fn reserved(address: &[u8]) -> bool {
    let text = String::from_utf8_lossy(address).to_ascii_lowercase();
    let domain = text.split_once('@').map(|(_, d)| d).unwrap_or("");
    ["example.com", "example.net", "example.org"]
        .iter()
        .any(|r| domain == *r || domain.ends_with(&format!(".{r}")))
        || [".example", ".test", ".invalid", ".localhost"].iter().any(|t| domain.ends_with(t))
        || domain == "noreply.github.com"
        || domain == "users.noreply.github.com"
}

/// Every occurrence of the four classes in one line (`line` 0 = the file name; its classes are `path-<class>`).
fn scan_line(rules: &Rules, path: &str, line_no: usize, text: &[u8], out: &mut Vec<Hit>) {
    let prefix = if line_no == 0 { "path-" } else { "" };
    for (class, rx) in [("mail", &rules.mail), ("home", &rules.home), ("token_like", &rules.token), ("session", &rules.session)] {
        for c in rx.captures_iter(text) {
            let m = c.get(0).unwrap();
            if class == "home" && !c.iter().skip(1).flatten().any(|n| rules.builders.contains(&sha16(n.as_bytes()))) {
                continue;
            }
            out.push(Hit {
                path: path.to_string(),
                line: line_no,
                class: format!("{prefix}{class}"),
                sha16: sha16(m.as_bytes()),
                fixed_list: class == "mail" && reserved(m.as_bytes()),
            });
        }
    }
}

fn scan_file(rules: &Rules, path: &str, bytes: &[u8], out: &mut Vec<Hit>) -> bool {
    scan_line(rules, path, 0, path.as_bytes(), out);
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return false;
    }
    if rules.any.is_match(bytes) {
        for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
            scan_line(rules, path, i + 1, line, out);
        }
    }
    true
}

/// Splits hits into the unexplained ones and counts how often each EXPLAINED row was used.
fn judge(hits: &[Hit], table: &[(&str, &str, &str, &str)]) -> (Vec<Hit>, Vec<usize>, usize) {
    let mut used = vec![0usize; table.len()];
    let mut unexplained = Vec::new();
    let mut fixed = 0;
    for h in hits {
        if h.fixed_list {
            fixed += 1;
            continue;
        }
        let row = table.iter().position(|(p, c, s, _)| {
            *c == h.class && *s == h.sha16 && (*p == h.path || (*p == "*" && h.line == 0))
        });
        match row {
            Some(r) => used[r] += 1,
            None => unexplained.push(h.clone()),
        }
    }
    (unexplained, used, fixed)
}

fn report(unexplained: &[Hit], used: &[usize], table: &[(&str, &str, &str, &str)]) -> String {
    let mut s = String::new();
    for h in unexplained {
        s.push_str(&format!("UNEXPLAINED {}:{} {} {}\n", h.path, h.line, h.class, h.sha16));
    }
    for (i, n) in used.iter().enumerate() {
        if *n == 0 {
            let (p, c, sha, _) = table[i];
            s.push_str(&format!("STALE ROW {p} {c} {sha} explains nothing\n"));
        }
    }
    s
}

#[test]
fn release_tree_has_no_unexplained_private_text() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let listed = Command::new("git")
        .args(["-c", "core.quotepath=off", "ls-files", "-z"])
        .current_dir(root)
        .output()
        .expect("git ls-files could not run: the tree is NOT checked");
    assert!(listed.status.success(), "git ls-files failed: the tree is NOT checked");
    let rules = Rules::new(BUILDERS);
    let mut hits = Vec::new();
    let (mut names, mut text_files) = (0usize, 0usize);
    for name in listed.stdout.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let name = String::from_utf8_lossy(name).to_string();
        let full = root.join(&name);
        let meta = std::fs::symlink_metadata(&full).unwrap_or_else(|e| panic!("{name}: {e}"));
        let bytes = if meta.file_type().is_symlink() {
            std::fs::read_link(&full).unwrap().to_string_lossy().as_bytes().to_vec()
        } else {
            std::fs::read(&full).unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        names += 1;
        if scan_file(&rules, &name, &bytes, &mut hits) {
            text_files += 1;
        }
    }
    let (unexplained, used, fixed) = judge(&hits, EXPLAINED);
    let explained_by_rows: usize = used.iter().sum();
    eprintln!(
        "release_privacy: names {names} text_files {text_files} hits {} fixed_list {fixed} table {explained_by_rows} unexplained {}",
        hits.len(),
        unexplained.len()
    );
    let text = report(&unexplained, &used, EXPLAINED);
    assert!(text.is_empty(), "the release tree holds private text no rule explains:\n{text}");
}

#[test]
fn a_made_up_address_is_reported_by_hash_only() {
    let rules = Rules::new(BUILDERS);
    let line = format!("write to {}@{}.{} today", "someone", "made-up-shop", "org");
    let mut hits = Vec::new();
    scan_line(&rules, "docs/x.md", 7, line.as_bytes(), &mut hits);
    let (unexplained, used, _) = judge(&hits, EXPLAINED);
    assert_eq!(unexplained.len(), 1, "{hits:?}");
    assert_eq!(unexplained[0].class, "mail");
    assert_eq!(unexplained[0].sha16, sha16(format!("{}@{}.{}", "someone", "made-up-shop", "org").as_bytes()));
    let text = report(&unexplained, &vec![1; used.len()], EXPLAINED);
    assert!(text.starts_with("UNEXPLAINED docs/x.md:7 mail "), "{text}");
    assert!(!text.contains("someone") && !text.contains("made-up-shop"), "the report must not carry the matched text: {text}");
}

#[test]
fn reserved_names_are_explained_by_the_fixed_list() {
    for a in ["a@example.com", "b@mail.example.org", "c@shop.example", "d@x.test", "e@y.invalid", "f@z.localhost",
              "1+g@users.noreply.github.com", "h@noreply.github.com"] {
        assert!(reserved(a.as_bytes()), "{a} is reserved");
    }
    for a in [format!("a@{}.com", "examples"), format!("b@{}.{}", "example", "co"), format!("c@{}.testing", "x")] {
        assert!(!reserved(a.as_bytes()), "{a} is not reserved");
    }
}

#[test]
fn every_class_is_found_and_binary_files_only_by_name() {
    // a made-up builder name: its home path is a hit, another account's home path is not
    let builder = sha16(b"someone-else");
    let rules = Rules::new(&[builder.as_str()]);
    let lines = [
        format!("home {}/{}/work and {}/{}/work", "/Users", "someone-else", "/home", "other"),
        format!("key {}{}", "ghp_", "a".repeat(36)),
        format!("link https://{}/code/{}abc", "claude.ai", "session_"),
    ];
    let mut hits = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        scan_line(&rules, "f.txt", i + 1, l.as_bytes(), &mut hits);
    }
    let classes: Vec<&str> = hits.iter().map(|h| h.class.as_str()).collect();
    assert_eq!(classes, ["home", "token_like", "session"]);
    let mut bin = format!("x {}@{}.{}", "someone", "made-up-shop", "org").into_bytes();
    bin.insert(0, 0);
    let mut hits = Vec::new();
    assert!(!scan_file(&rules, "a.bin", &bin, &mut hits), "a NUL in the first 8,000 bytes = binary");
    assert!(hits.is_empty(), "a binary file's bytes are not read: {hits:?}");
}

#[test]
fn a_row_that_explains_nothing_fails() {
    let table: &[(&str, &str, &str, &str)] = &[("docs/gone.md", "mail", "0000000000000000", "a row with no hit")];
    let (unexplained, used, _) = judge(&[], table);
    assert!(unexplained.is_empty());
    assert_eq!(report(&unexplained, &used, table), "STALE ROW docs/gone.md mail 0000000000000000 explains nothing\n");
}
