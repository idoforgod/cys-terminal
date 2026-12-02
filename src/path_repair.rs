//! AUTOINSTALL-B (0.15.3) bar item 3 - help the user's OWN later typing of `claude` / `codex` / `agy` find the CLI.
//!
//! The product's own start line uses the full path (see `claude_launch`), so "command not found" cannot come from it.
//! 0.15.3 WRITES NOTHING into a shell profile or the Windows user Path (CEO ruling A1718, 2026-12-03, option A; FIX6).
//! FIX9 (codex r9, head ruling): the notice ([`path_notice`]) only informs - where the CLI is, the condition, that the
//! automatic start is not affected, that nothing was changed. It offers no line, names no startup file and touches no
//! file; the offered line and the shell-flavor logic were deleted.

/// FIX6 (CEO A1718, ticket bar 2-3): the text shown to the user when a consented, installed CLI's folder is not on the
/// PATH the app process was started with (`env_path`; the only PATH this code reads - no profile text is read). `clis` =
/// (CLI name, its folder, its full path as the install record has it - "" when absent). `None` = every folder is already
/// there (or no CLI).
pub fn path_notice(clis: &[(String, String, String)], env_path: &str, windows: bool) -> Option<String> {
    // One entry per missing folder, in the order first seen, with the CLI names it holds (sorted).
    let mut missing: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for (name, dir, path) in clis {
        if on_path(dir, env_path, windows) {
            continue;
        }
        match missing.iter_mut().find(|(d, _)| *d == dir.as_str()) {
            Some((_, entries)) => entries.push((name, path)),
            None => missing.push((dir, vec![(name, path)])),
        }
    }
    if missing.is_empty() {
        return None;
    }
    // FIX9 (codex r9): inform, instruct nothing. FIX10 (codex r10, the reviewer's remedy): the paths are labelled as the
    // install record's values, and nothing is asserted about a terminal ("may be missing"). Same text for every shell
    // and for Windows. CEO A1725: each full path as the record has it - not wrapped in a command, no flags; no line
    // when the record has no path.
    let mut parts: Vec<String> = vec!["cys recorded these CLIs at install:".to_string()];
    let mut dirs: Vec<&str> = Vec::new();
    for (dir, mut entries) in missing {
        entries.sort_unstable();
        entries.dedup_by(|a, b| a.0 == b.0);
        for (name, path) in entries.iter().filter(|(_, p)| !p.is_empty()) {
            parts.push(format!("{name}: {path}"));
        }
        dirs.push(dir);
    }
    parts.push(format!(
        "If a new terminal does not find one by name, its folder ({}) may be missing from that terminal's PATH.",
        dirs.join(" or ")
    ));
    parts.push("cys starts these CLIs by their full path, so the automatic start is not affected. cys changed no file for this.".into());
    Some(parts.join("\n"))
}

/// `dir` is one entry of `env_path` (Unix: ':' separated, exact, a trailing '/' ignored; Windows: ';' separated, case
/// and a trailing '\\' or '/' ignored). Empty entries never match.
fn on_path(dir: &str, env_path: &str, windows: bool) -> bool {
    let norm = |s: &str| -> String {
        if windows {
            s.trim_end_matches(['\\', '/']).to_lowercase()
        } else {
            s.trim_end_matches('/').to_string()
        }
    };
    let want = norm(dir);
    env_path.split(if windows { ';' } else { ':' }).any(|c| !c.is_empty() && norm(c) == want)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (name, folder) -> (name, folder, full path): `<folder>/<name>`, or `<folder>\\<name>.exe` for a Windows folder.
    fn clis(pairs: &[(&str, &str)]) -> Vec<(String, String, String)> {
        pairs
            .iter()
            .map(|(n, d)| {
                let p = if d.contains('\\') { format!("{d}\\{n}.exe") } else { format!("{d}/{n}") };
                (n.to_string(), d.to_string(), p)
            })
            .collect()
    }

    const REASON: &str = "the automatic start is not affected";

    const WHY: &str = "cys starts these CLIs by their full path, so the automatic start is not affected. cys changed no file for this.";
    /// FIX9 (codex r9, head ruling): the notice informs and instructs nothing - no line, no command, no file name.
    const FORBIDDEN: [&str; 11] = [
        "add this", "case ", "esac", "export PATH", "startup file", ".zshrc", ".bashrc", ".bash_profile", ".profile",
        ".bash_login", "# cys PATH repair",
    ];

    fn no_instruction(n: &str) {
        for f in FORBIDDEN {
            assert!(!n.contains(f), "FIX9: contains {f:?}: {n}");
        }
        // FIX10 (codex r10): values are labelled as recorded; nothing is asserted about a terminal.
        assert!(n.starts_with("cys recorded these CLIs at install:\n") && n.contains(" may be missing from that terminal's PATH."), "{n}");
        for f in ["is not on its PATH", " are in ", " is in "] {
            assert!(!n.contains(f), "FIX10: asserts {f:?}: {n}");
        }
    }

    /// FIX9: one text for every shell (zsh, bash, fish, unknown) and for a folder the old line could not quote: where
    /// the CLI is, the condition, that the automatic start is not affected, that nothing was changed.
    #[test]
    fn the_notice_states_where_and_the_condition_and_instructs_nothing() {
        // FIX9 deletion: the login shell is no input any more, so the text cannot differ by shell.
        for dir in ["/Users/user/.local/bin", "/Users/user/a$b/bin"] {
            let n = path_notice(&clis(&[("claude", dir)]), "/usr/bin:/bin", false).expect("a notice");
            assert_eq!(
                n,
                format!("cys recorded these CLIs at install:\nclaude: {dir}/claude\nIf a new terminal does not find one by name, its folder ({dir}) may be missing from that terminal's PATH.\n{WHY}")
            );
            no_instruction(&n);
            assert!(n.contains(REASON) && !n.to_lowercase().contains("error"), "{n}");
        }
    }

    /// FIX9 G-WIN: the same text on Windows (no PowerShell / user Path instruction).
    #[test]
    fn windows_gets_the_same_text() {
        let n = path_notice(
            &clis(&[("claude", "C:\\Users\\user\\.local\\bin")]),
            "C:\\Windows\\system32;C:\\Windows",
            true,
        )
        .expect("a notice");
        assert_eq!(
            n,
            format!("cys recorded these CLIs at install:\nclaude: C:\\Users\\user\\.local\\bin\\claude.exe\nIf a new terminal does not find one by name, its folder (C:\\Users\\user\\.local\\bin) may be missing from that terminal's PATH.\n{WHY}")
        );
        no_instruction(&n);
        assert!(!n.contains("user Path"), "{n}");
    }

    /// FIX6 bar 3: a folder already on the app's PATH gets nothing (trailing slash and, on Windows, case and backslash ignored).
    #[test]
    fn a_folder_already_on_the_app_path_gets_no_notice() {
        let c = clis(&[("claude", "/Users/user/.local/bin")]);
        assert_eq!(path_notice(&c, "/usr/bin:/Users/user/.local/bin/:/bin", false), None);
        assert_eq!(path_notice(&c, "/Users/user/.local/bin", false), None);
        assert_eq!(path_notice(&[], "/usr/bin", false), None);
        let w = clis(&[("claude", "C:\\Users\\user\\.local\\bin")]);
        assert_eq!(path_notice(&w, "C:\\Windows;c:\\users\\USER\\.local\\bin\\", true), None);
        // On Unix a ';' is no separator and case matters.
        assert!(path_notice(&c, "/usr/bin;/Users/user/.local/bin", false).is_some());
        assert!(path_notice(&c, "/USERS/user/.local/bin", false).is_some());
    }

    /// FIX9 G-R1: two CLIs in one folder, a third in a folder with a space - one sentence pair per folder, names joined;
    /// a folder on the app PATH is left out.
    #[test]
    fn one_entry_per_missing_folder_naming_its_clis() {
        let c = clis(&[("claude", "/Users/user/.local/bin"), ("codex", "/Users/user/.local/bin"), ("agy", "/Users/user/my tools/agy/bin")]);
        let n = path_notice(&c, "/usr/bin", false).unwrap();
        assert_eq!(
            n,
            format!(
                "cys recorded these CLIs at install:\n\
                 claude: /Users/user/.local/bin/claude\ncodex: /Users/user/.local/bin/codex\nagy: /Users/user/my tools/agy/bin/agy\n\
                 If a new terminal does not find one by name, its folder (/Users/user/.local/bin or /Users/user/my tools/agy/bin) may be missing from that terminal's PATH.\n{WHY}"
            )
        );
        no_instruction(&n);
        let n = path_notice(&c, "/usr/bin:/Users/user/my tools/agy/bin", false).unwrap();
        assert!(!n.contains("agy") && n.contains("its folder (/Users/user/.local/bin) may be missing"), "{n}");
    }

    /// FIX9 + CEO A1725: the full path is shown as it is (no quotes, no command wrapper, no flags); a CLI whose record
    /// has no path gets no path line, the folder sentence stays.
    #[test]
    fn the_full_path_is_shown_as_it_is_and_only_when_known() {
        let c = vec![
            ("claude".to_string(), "/Users/user/a b/bin".to_string(), "/Users/user/a b/bin/claude".to_string()),
            ("codex".to_string(), "/Users/user/a b/bin".to_string(), String::new()),
        ];
        let n = path_notice(&c, "/usr/bin", false).unwrap();
        assert!(n.contains("\nclaude: /Users/user/a b/bin/claude\n"), "{n}");
        assert!(!n.contains("codex:") && n.contains("its folder (/Users/user/a b/bin) may be missing"), "{n}");
        // (FIX10: the required text has an apostrophe in "terminal's", so the check names the quote shapes around a path.)
        assert!(!n.contains("'/") && !n.contains("\"") && !n.contains("--"), "no quoting, no flags: {n}");
        no_instruction(&n);
    }

    /// FIX6 + FIX7 SOURCE PIN (ticket CHECKS): the production part of this file writes nothing and touches no file at
    /// all (FIX7: no fs:: call, no existence/stat probe, no pick_profile).
    #[test]
    fn path_repair_production_code_touches_no_file() {
        let src = include_str!("path_repair.rs");
        let prod = &src[..src.find("#[cfg(test)]\nmod tests {").expect("tests module header")];
        assert!(prod.contains("pub fn path_notice("), "the cut found the production part");
        for bad in [
            "OpenOptions", "File::create", "fs::", "rename", "set_len", "write_atomic", "create_dir", "remove_file",
            "exists", "metadata", "pick_profile", "guard_line", "flavor_from_shell", "Flavor", "LINE_TAG", "export PATH",
        ] {
            assert!(!prod.contains(bad), "path_repair.rs production code contains {bad:?}");
        }
    }
}
