//! AUTOINSTALL-B (0.15.3) bar item 3 - help the user's OWN later typing of `claude` / `codex` / `agy` find the CLI.
//!
//! The product's own start line uses the full path (see `claude_launch`), so "command not found" cannot come from it.
//! 0.15.3 WRITES NOTHING into a shell profile or the Windows user Path (CEO ruling A1718, 2026-12-03, option A; FIX6).
//! The notice shows the installer-recorded paths and can suggest using them if a terminal cannot find a CLI by name.
//! It never reads a startup file or generates a shell command.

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
    let mut parts = vec!["cys recorded these CLIs at install:".to_string()];
    let mut has_full_path = false;
    for (_, mut entries) in missing {
        entries.sort_unstable();
        entries.dedup_by(|a, b| a.0 == b.0);
        for (name, path) in entries {
            if usable_recorded_path(path, windows) {
                parts.push(format!("{name}: {path}"));
                has_full_path = true;
            } else {
                parts.push(format!("The installer did not record a usable full path for {name}."));
            }
        }
    }
    if has_full_path {
        parts.push("If a terminal cannot find one of these commands by name, use its full path shown above. cys skipped automatic terminal PATH setup.".into());
    } else {
        parts.push("cys skipped automatic terminal PATH setup.".into());
    }
    Some(parts.join("\n"))
}

fn usable_recorded_path(path: &str, windows: bool) -> bool {
    if path != path.trim() || path.chars().any(char::is_control) {
        return false;
    }
    if !windows {
        return path.starts_with('/') && !path.trim_matches('/').is_empty();
    }
    if !crate::windows_path_is_fully_qualified(path) {
        return false;
    }

    let separators = ['\\', '/'];
    let mut parts = path.split(separators).filter(|part| !part.is_empty());
    if !path.starts_with(separators) {
        return parts.nth(1).is_some(); // Drive, then a component beyond its root.
    }
    // A share root uses server + share. A device UNC prefix adds two components ahead of those.
    match (parts.next(), parts.next()) {
        (Some("?" | "."), Some(kind)) if kind.eq_ignore_ascii_case("UNC") => parts.nth(2).is_some(),
        (Some(_), Some(_)) => parts.next().is_some(),
        _ => false,
    }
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

    const HELP: &str = "If a terminal cannot find one of these commands by name, use its full path shown above.";
    const SKIPPED: &str = "cys skipped automatic terminal PATH setup.";

    /// The recorded path is shown verbatim, without a command wrapper, flags or a terminal lookup claim.
    #[test]
    fn missing_folder_shows_the_recorded_path_and_conditional_help() {
        for dir in ["/Users/user/.local/bin", "/Users/user/my tools'$bin/bin"] {
            let n = path_notice(&clis(&[("claude", dir)]), "/usr/bin:/bin", false).expect("a notice");
            assert_eq!(n, format!("cys recorded these CLIs at install:\nclaude: {dir}/claude\n{HELP} {SKIPPED}"));
        }
    }

    #[test]
    fn windows_gets_the_same_notice() {
        let n = path_notice(
            &clis(&[("claude", "C:\\Users\\user\\.local\\bin")]),
            "C:\\Windows\\system32;C:\\Windows",
            true,
        )
        .expect("a notice");
        assert_eq!(
            n,
            format!("cys recorded these CLIs at install:\nclaude: C:\\Users\\user\\.local\\bin\\claude.exe\n{HELP} {SKIPPED}")
        );
    }

    #[test]
    fn a_folder_already_on_the_app_path_gets_no_notice() {
        let c = clis(&[("claude", "/Users/user/.local/bin")]);
        assert_eq!(path_notice(&c, "/usr/bin:/Users/user/.local/bin/:/bin", false), None);
        assert_eq!(path_notice(&c, "/Users/user/.local/bin", false), None);
        assert_eq!(path_notice(&[], "/usr/bin", false), None);
        let w = clis(&[("claude", "C:\\Users\\user\\.local\\bin")]);
        assert_eq!(path_notice(&w, "C:\\Windows;c:\\users\\USER\\.local\\bin\\", true), None);
        assert!(path_notice(&c, "/usr/bin;/Users/user/.local/bin", false).is_some());
        assert!(path_notice(&c, "/USERS/user/.local/bin", false).is_some());
    }

    #[test]
    fn lists_the_clis_in_missing_folders_only() {
        let c = clis(&[
            ("claude", "/Users/user/.local/bin"),
            ("codex", "/Users/user/.local/bin"),
            ("agy", "/Users/user/my tools/agy/bin"),
        ]);
        let n = path_notice(&c, "/usr/bin", false).unwrap();
        assert_eq!(
            n,
            format!(
                "cys recorded these CLIs at install:\n\
                 claude: /Users/user/.local/bin/claude\n\
                 codex: /Users/user/.local/bin/codex\n\
                 agy: /Users/user/my tools/agy/bin/agy\n\
                 {HELP} {SKIPPED}"
            )
        );
        let n = path_notice(&c, "/usr/bin:/Users/user/my tools/agy/bin", false).unwrap();
        assert!(!n.contains("agy"), "{n}");
    }

    #[test]
    fn a_missing_path_is_named_even_when_another_path_is_known() {
        let mut c = clis(&[("claude", "/Users/user/a b/bin"), ("codex", "/Users/user/a b/bin")]);
        c[1].2.clear();
        let n = path_notice(&c, "/usr/bin", false).unwrap();
        assert_eq!(
            n,
            format!("cys recorded these CLIs at install:\n\
                     claude: /Users/user/a b/bin/claude\n\
                     The installer did not record a usable full path for codex.\n\
                     {HELP} {SKIPPED}")
        );
    }

    #[test]
    fn no_usable_recorded_path_omits_the_pointer_to_a_path() {
        let mut c = clis(&[
            ("claude", "/Users/user/a b/bin"),
            ("codex", "/Users/user/a b/bin"),
            ("agy", "/Users/user/a b/bin"),
        ]);
        c[0].2.clear();
        c[1].2 = "relative/codex".into();
        c[2].2 = "/record/agy\nunexpected line".into();
        let n = path_notice(&c, "/usr/bin", false).unwrap();
        assert_eq!(
            n,
            format!("cys recorded these CLIs at install:\n\
                     The installer did not record a usable full path for agy.\n\
                     The installer did not record a usable full path for claude.\n\
                     The installer did not record a usable full path for codex.\n\
                     {SKIPPED}")
        );
    }

    #[test]
    fn unusable_recorded_paths_get_no_full_path_help() {
        for (windows, recorded) in [
            (false, "/"),
            (false, "//"),
            (false, " /record/claude"),
            (false, "/record/claude "),
            (false, "/record/claude\x1b[31m"),
            (true, "C:\\"),
            (true, "C:/"),
            (true, r"\\server\share"),
            (true, r"\\?\C:\"),
            (true, r"\\?\UNC\server\share\"),
            (true, r"C:codex.exe"),
            (true, r"\codex.exe"),
            (true, r" C:\record\codex.exe"),
            (true, r"C:\record\codex.exe "),
        ] {
            let c = [("codex".into(), "unused".into(), recorded.into())];
            let n = path_notice(&c, "", windows).expect("a notice");
            assert_eq!(
                n,
                format!("cys recorded these CLIs at install:\nThe installer did not record a usable full path for codex.\n{SKIPPED}"),
                "recorded path {recorded:?}"
            );
        }
    }

    #[test]
    fn windows_share_and_device_paths_with_a_file_are_shown() {
        for recorded in [
            r"\\server\share\codex.exe",
            r"\\?\C:\codex.exe",
            r"\\?\UNC\server\share\codex.exe",
        ] {
            let c = [("codex".into(), "unused".into(), recorded.into())];
            let n = path_notice(&c, "", true).expect("a notice");
            assert_eq!(n, format!("cys recorded these CLIs at install:\ncodex: {recorded}\n{HELP} {SKIPPED}"));
        }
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
            "exists", "metadata", "std::process", "Command::", "pick_profile", "guard_line", "flavor_from_shell", "Flavor", "LINE_TAG", "export PATH",
        ] {
            assert!(!prod.contains(bad), "path_repair.rs production code contains {bad:?}");
        }
    }
}
