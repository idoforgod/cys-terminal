//! AUTOINSTALL-B (0.15.3) - what the app does after unit A reports Claude installed and the user agreed.
//!
//! Bar item 1 (this commit series): the stored setting `skipDangerousModePermissionPrompt: true` is written into
//! `<product config dir>/settings.json` BEFORE the first start, so Claude's skip-permissions warning screen never
//! appears and no key press is ever needed (measured in round/_evidence/0153-autostart-onboarding/AUTOSTART.md s3:
//! a profile with the key written beforehand showed theme, notes, folder trust, prompt - no warning).
//!
//! Contract (same family as `claude_tui::ensure_classic`, whose text-surgery helpers this reuses):
//! - merge only: every other member keeps its bytes, order, indentation, line ends and BOM; the new member is
//!   appended as the last member of the root object;
//! - never a truncating rewrite: a backup of the original is written first, the write is atomic, the file is
//!   re-read right before the write (someone else changed it = no write) and read back after;
//! - an unreadable / invalid / symlinked / read-only / oversized / non-object file is left ALONE and reported
//!   (`Refused`), never replaced;
//! - a key that is already there is the user's (or Claude's) value and is never overwritten (`AlreadySet`);
//! - the result never blocks anything: callers log `describe()` and carry on.

use serde_json::Value;
use std::path::Path;
use std::sync::Mutex;

use crate::settings_surgery as surgery;

/// Claude Code's own setting key; Claude sets it to `true` itself when the user accepts the warning.
pub const SKIP_KEY: &str = "skipDangerousModePermissionPrompt";
/// Backup suffix - different from the hooks merge `.bak-cys` and from `claude_tui::BACKUP_SUFFIX`.
pub const BACKUP_SUFFIX: &str = ".bak-cys-autostart";

static MUTATION_LOCK: Mutex<()> = Mutex::new(());

/// Result of [`ensure_skip_prompt`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipOutcome {
    /// The key was added. `created` = the file did not exist before.
    Written { created: bool },
    /// The key is already there (JSON text of its value) - not touched.
    AlreadySet(String),
    /// Nothing written (reason). The file is exactly as it was.
    Refused(String),
}

/// `text` with `"skipDangerousModePermissionPrompt": true` appended as the last root member (pure).
/// `text` is the body without BOM. Err when the key is already a root member or the root is not an object.
pub fn render_with_skip(text: &str) -> Result<String, String> {
    let scan = surgery::scan_root(text)?;
    if scan.members.iter().any(|m| m.key == SKIP_KEY) {
        return Err("the key is already a root member - not overwritten".into());
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let first = scan.members.first();
    let pretty = first.is_none() || text[scan.open..=scan.close].contains('\n');
    let unit: String = first
        .and_then(|m| surgery::line_indent(text, m.key_start))
        .map(str::to_string)
        .unwrap_or_else(|| "  ".to_string());
    let sep = match first {
        Some(m) => {
            let between = &text[m.key_start..m.val_start];
            let colon = between.rfind(':').unwrap_or(0);
            if between[colon + 1..].is_empty() {
                ":"
            } else {
                ": "
            }
        }
        None => ": ",
    };
    match scan.members.last() {
        None => Ok(format!(
            "{}{nl}{unit}\"{SKIP_KEY}\": true{nl}{}",
            &text[..scan.open + 1],
            &text[scan.close..]
        )),
        Some(last) => {
            let lead = if pretty { format!(",{nl}{unit}") } else { ",".to_string() };
            Ok(format!(
                "{}{lead}\"{SKIP_KEY}\"{sep}true{}",
                &text[..last.val_end],
                &text[last.val_end..]
            ))
        }
    }
}

/// Post-check of a surgery result (pure): every original member unchanged, exactly one new member, it is `true`.
pub fn verify_render(orig: &Value, new_text: &str) -> Result<(), String> {
    let new: Value = serde_json::from_str(new_text).map_err(|e| format!("surgery result is not JSON: {e}"))?;
    let (Some(o), Some(n)) = (orig.as_object(), new.as_object()) else {
        return Err("surgery result root is not an object".into());
    };
    for (k, v) in o {
        if n.get(k) != Some(v) {
            return Err(format!("another key changed: {k}"));
        }
    }
    if n.keys().any(|k| k != SKIP_KEY && !o.contains_key(k)) {
        return Err("an unexpected key appeared".into());
    }
    if n.get(SKIP_KEY) != Some(&Value::Bool(true)) {
        return Err("the key is not true".into());
    }
    Ok(())
}

/// Write the key into `<config_dir>/settings.json` (creating the folder and the file when absent).
pub fn ensure_skip_prompt(config_dir: &Path) -> SkipOutcome {
    if !config_dir.is_absolute() {
        return SkipOutcome::Refused("a relative config folder cannot be written safely".into());
    }
    let _serial = match MUTATION_LOCK.lock() {
        Ok(lock) => lock,
        Err(_) => return SkipOutcome::Refused("the in-process lock is poisoned".into()),
    };
    if config_dir.exists() {
        if !config_dir.is_dir() {
            return SkipOutcome::Refused("the config path is not a folder".into());
        }
    } else if let Err(e) = std::fs::create_dir_all(config_dir) {
        return SkipOutcome::Refused(format!("could not create the config folder: {e}"));
    }
    let settings = config_dir.join("settings.json");
    // Same lock file as the hooks merge and the python preflight (pack.rs acquire_settings_lock): the RMW is serialized.
    let _lock = crate::pack::acquire_settings_lock(&settings);
    let loaded = match surgery::load(&settings) {
        Ok(l) => l,
        Err(e) => return SkipOutcome::Refused(e),
    };
    if let Some((_, _, _, Some(v))) = &loaded {
        if let Some(cur) = v.get(SKIP_KEY) {
            return SkipOutcome::AlreadySet(cur.to_string());
        }
    }
    let (orig_raw, new_bytes, mode, created) = match &loaded {
        None => {
            let body = match render_with_skip("{}\n") {
                Ok(b) => b,
                Err(e) => return SkipOutcome::Refused(e),
            };
            if let Err(e) = verify_render(&serde_json::json!({}), &body) {
                return SkipOutcome::Refused(e);
            }
            (None, body.into_bytes(), None, true)
        }
        Some((raw, text, bom, v)) => {
            if let Err(e) = surgery::probe_writable(&settings) {
                return SkipOutcome::Refused(e);
            }
            let (src, orig) = match v {
                Some(v) => (text.as_str(), v.clone()),
                None => ("{}\n", serde_json::json!({})), // blank file: a fresh body
            };
            let body = match render_with_skip(src) {
                Ok(b) => b,
                Err(e) => return SkipOutcome::Refused(e),
            };
            if let Err(e) = verify_render(&orig, &body) {
                return SkipOutcome::Refused(e);
            }
            if let Err(e) = backup(&settings, raw) {
                return SkipOutcome::Refused(e);
            }
            let mut bytes = Vec::with_capacity(body.len() + 3);
            if *bom {
                bytes.extend_from_slice(b"\xef\xbb\xbf");
            }
            bytes.extend_from_slice(body.as_bytes());
            (Some(raw.clone()), bytes, surgery::file_mode(&settings), false)
        }
    };
    // Re-read right before the write: if Claude or another tool changed the file in between, write nothing.
    let current = match surgery::load(&settings) {
        Ok(loaded) => loaded.map(|(raw, _, _, _)| raw),
        Err(e) => return SkipOutcome::Refused(format!("re-read before the write failed: {e}")),
    };
    if current.as_deref() != orig_raw.as_deref() {
        return SkipOutcome::Refused("the file changed while we were working - nothing written this time".into());
    }
    if let Err(e) = crate::pack::write_atomic_mode(&settings, &new_bytes, mode) {
        return SkipOutcome::Refused(format!("atomic write failed: {e}"));
    }
    match surgery::load(&settings) {
        Ok(Some((_, _, _, Some(v)))) if v.get(SKIP_KEY) == Some(&Value::Bool(true)) => SkipOutcome::Written { created },
        Ok(_) => SkipOutcome::Refused("read-back: the key is not in the file".into()),
        Err(e) => SkipOutcome::Refused(format!("read-back failed: {e}")),
    }
}

fn backup(settings: &Path, raw: &[u8]) -> Result<(), String> {
    let dest = std::path::PathBuf::from(format!("{}{BACKUP_SUFFIX}", settings.display()));
    crate::pack::write_atomic_mode(&dest, raw, surgery::file_mode(settings))
        .map_err(|e| format!("backup failed ({}): {e}", dest.display()))
}

/// One plain log line; `None` = nothing worth saying.
pub fn describe(o: &SkipOutcome, config_dir: &Path) -> Option<String> {
    let p = config_dir.join("settings.json");
    let p = p.display();
    Some(match o {
        SkipOutcome::AlreadySet(v) if v == "true" => return None,
        SkipOutcome::AlreadySet(v) => format!(
            "{p} already has \"{SKIP_KEY}\": {v} - left as it is (Claude may show its permission warning)"
        ),
        SkipOutcome::Written { created } => format!(
            "added \"{SKIP_KEY}\": true to {p}{} so Claude starts without its permission warning screen",
            if *created { " (new file)" } else { "" }
        ),
        SkipOutcome::Refused(why) => format!("did not touch {p} - {why}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sandbox(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "cys-autostart-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn settings_of(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    fn put(dir: &Path, bytes: &[u8]) -> PathBuf {
        let p = settings_of(dir);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn parsed(p: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(p).unwrap()).expect("file must stay valid JSON")
    }

    fn backups_in(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(BACKUP_SUFFIX))
            .collect()
    }

    fn leftovers_in(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp"))
            .collect()
    }

    #[test]
    fn key_name_and_backup_suffix_are_pinned() {
        assert_eq!(SKIP_KEY, "skipDangerousModePermissionPrompt");
        assert_ne!(BACKUP_SUFFIX, ".bak-cys");
        assert_ne!(BACKUP_SUFFIX, crate::claude_tui::BACKUP_SUFFIX);
    }

    // ---- no file / no folder --------------------------------------------------------------------------------

    #[test]
    fn no_file_in_existing_folder_creates_it_with_only_the_key() {
        let d = sandbox("nofile");
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: true });
        let v = parsed(&settings_of(&d));
        assert_eq!(v, serde_json::json!({ SKIP_KEY: true }));
        assert!(backups_in(&d).is_empty(), "nothing to back up when there was no file");
        assert!(leftovers_in(&d).is_empty(), "{:?}", leftovers_in(&d));
    }

    #[test]
    fn no_folder_creates_folder_and_file() {
        let d = sandbox("nofolder").join("claude-account");
        assert!(!d.exists());
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: true });
        assert_eq!(parsed(&settings_of(&d)), serde_json::json!({ SKIP_KEY: true }));
    }

    #[test]
    fn relative_folder_is_refused() {
        match ensure_skip_prompt(Path::new("relative/claude")) {
            SkipOutcome::Refused(_) => {}
            other => panic!("relative path must be refused: {other:?}"),
        }
        assert!(!Path::new("relative/claude/settings.json").exists());
    }

    // ---- valid file with other keys -------------------------------------------------------------------------

    #[test]
    fn valid_file_keeps_every_other_key_and_byte_of_the_original_prefix() {
        let d = sandbox("merge");
        let orig = "{\n  \"theme\": \"dark\",\n  \"hooks\": {\"Stop\": [{\"command\": \"x\"}]},\n  \"n\": 3\n}\n";
        let p = put(&d, orig.as_bytes());
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false });
        let now = std::fs::read_to_string(&p).unwrap();
        assert!(now.starts_with("{\n  \"theme\": \"dark\",\n  \"hooks\": {\"Stop\": [{\"command\": \"x\"}]},\n  \"n\": 3"), "{now}");
        let v = parsed(&p);
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["n"], 3);
        assert_eq!(v["hooks"]["Stop"][0]["command"], "x");
        assert_eq!(v[SKIP_KEY], true);
        assert_eq!(v.as_object().unwrap().len(), 4);
        // a backup holds the ORIGINAL bytes
        let b = backups_in(&d);
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!(std::fs::read_to_string(d.join(&b[0])).unwrap(), orig);
        assert!(leftovers_in(&d).is_empty(), "{:?}", leftovers_in(&d));
    }

    #[test]
    fn compact_one_line_file_stays_one_line() {
        let d = sandbox("compact");
        let p = put(&d, br#"{"a":1,"b":[1,2]}"#);
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false });
        let now = std::fs::read_to_string(&p).unwrap();
        assert_eq!(now, format!(r#"{{"a":1,"b":[1,2],"{SKIP_KEY}":true}}"#));
    }

    #[test]
    fn empty_object_and_blank_file_get_the_key() {
        for (tag, body) in [("emptyobj", "{}"), ("blank", ""), ("spaces", "  \n")] {
            let d = sandbox(tag);
            let p = put(&d, body.as_bytes());
            assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false }, "{tag}");
            assert_eq!(parsed(&p), serde_json::json!({ SKIP_KEY: true }), "{tag}");
        }
    }

    #[test]
    fn bom_and_crlf_are_kept() {
        let d = sandbox("bomcrlf");
        let orig = "\u{feff}{\r\n  \"theme\": \"dark\"\r\n}\r\n";
        let p = put(&d, orig.as_bytes());
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false });
        let raw = std::fs::read(&p).unwrap();
        assert!(raw.starts_with(b"\xef\xbb\xbf"), "BOM lost");
        let text = String::from_utf8(raw[3..].to_vec()).unwrap();
        assert!(text.contains("\r\n") && !text.replace("\r\n", "").contains('\n'), "line ends changed: {text:?}");
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()[SKIP_KEY], true);
    }

    #[cfg(unix)]
    #[test]
    fn file_mode_is_kept() {
        use std::os::unix::fs::PermissionsExt;
        let d = sandbox("mode");
        let p = put(&d, b"{\"a\":1}\n");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false });
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o7777, 0o640);
    }

    #[test]
    fn same_name_nested_member_is_not_the_root_key() {
        let d = sandbox("nested");
        let p = put(&d, format!("{{\"x\": {{\"{SKIP_KEY}\": false}}}}").as_bytes());
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false });
        let v = parsed(&p);
        assert_eq!(v[SKIP_KEY], true);
        assert_eq!(v["x"][SKIP_KEY], false, "nested member must stay");
    }

    // ---- key already there ---------------------------------------------------------------------------------

    #[test]
    fn key_already_true_is_left_alone_and_idempotent() {
        let d = sandbox("already");
        let orig = format!("{{\n  \"{SKIP_KEY}\": true\n}}\n");
        let p = put(&d, orig.as_bytes());
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::AlreadySet("true".into()));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), orig);
        assert!(backups_in(&d).is_empty());
    }

    #[test]
    fn key_set_to_false_is_the_users_choice_and_kept() {
        let d = sandbox("false");
        let orig = format!("{{\"{SKIP_KEY}\": false}}");
        let p = put(&d, orig.as_bytes());
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::AlreadySet("false".into()));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), orig);
    }

    #[test]
    fn second_call_after_write_changes_nothing() {
        let d = sandbox("twice");
        let p = put(&d, b"{\"a\":1}\n");
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::Written { created: false });
        let after_first = std::fs::read(&p).unwrap();
        assert_eq!(ensure_skip_prompt(&d), SkipOutcome::AlreadySet("true".into()));
        assert_eq!(std::fs::read(&p).unwrap(), after_first);
        assert_eq!(String::from_utf8(after_first).unwrap().matches(SKIP_KEY).count(), 1);
    }

    // ---- files that must be left alone ----------------------------------------------------------------------

    #[test]
    fn invalid_json_is_left_byte_identical_and_reported() {
        for (tag, body) in [
            ("trunc", "{\"a\": 1,"),
            ("garbage", "not json at all"),
            ("trailing", "{\"a\":1,}"),
            ("array", "[1,2,3]"),
            ("scalar", "42"),
        ] {
            let d = sandbox(tag);
            let p = put(&d, body.as_bytes());
            match ensure_skip_prompt(&d) {
                SkipOutcome::Refused(why) => assert!(!why.is_empty(), "{tag}"),
                other => panic!("{tag}: must be refused, got {other:?}"),
            }
            assert_eq!(std::fs::read(&p).unwrap(), body.as_bytes(), "{tag}: bytes changed");
            assert!(backups_in(&d).is_empty(), "{tag}: a refusal must not leave a backup");
            assert!(leftovers_in(&d).is_empty(), "{tag}");
        }
    }

    #[test]
    fn non_utf8_file_is_left_alone() {
        let d = sandbox("latin1");
        let body = b"{\"a\":\"\xe9\"}".to_vec();
        let p = put(&d, &body);
        assert!(matches!(ensure_skip_prompt(&d), SkipOutcome::Refused(_)));
        assert_eq!(std::fs::read(&p).unwrap(), body);
    }

    #[test]
    fn oversized_file_is_left_alone() {
        let d = sandbox("big");
        let body = format!("{{\"a\":\"{}\"}}", "x".repeat(1024 * 1024 + 10));
        let p = put(&d, body.as_bytes());
        assert!(matches!(ensure_skip_prompt(&d), SkipOutcome::Refused(_)));
        assert_eq!(std::fs::read(&p).unwrap().len(), body.len());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_settings_is_left_alone() {
        let d = sandbox("symlink");
        let real = d.join("dotfiles-settings.json");
        std::fs::write(&real, b"{\"a\":1}\n").unwrap();
        std::os::unix::fs::symlink(&real, settings_of(&d)).unwrap();
        assert!(matches!(ensure_skip_prompt(&d), SkipOutcome::Refused(_)));
        assert_eq!(std::fs::read(&real).unwrap(), b"{\"a\":1}\n");
        assert!(std::fs::symlink_metadata(settings_of(&d)).unwrap().file_type().is_symlink(), "link must stay a link");
    }

    #[cfg(unix)]
    #[test]
    fn read_only_settings_is_left_alone() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return; // root ignores the mode bits; the case cannot be shown as root
        }
        let d = sandbox("readonly");
        let p = put(&d, b"{\"a\":1}\n");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(matches!(ensure_skip_prompt(&d), SkipOutcome::Refused(_)));
        assert_eq!(std::fs::read(&p).unwrap(), b"{\"a\":1}\n");
        assert!(backups_in(&d).is_empty());
    }

    // ---- pure helpers ---------------------------------------------------------------------------------------

    #[test]
    fn render_refuses_when_the_root_key_exists_or_root_is_not_an_object() {
        assert!(render_with_skip(&format!("{{\"{SKIP_KEY}\": false}}")).is_err());
        assert!(render_with_skip("[1]").is_err());
        let out = render_with_skip("{\"a\": 1}").unwrap();
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), serde_json::json!({"a": 1, SKIP_KEY: true}));
    }

    #[test]
    fn verify_catches_a_changed_or_extra_member() {
        let orig = serde_json::json!({"a": 1});
        assert!(verify_render(&orig, &format!("{{\"a\":1,\"{SKIP_KEY}\":true}}")).is_ok());
        assert!(verify_render(&orig, &format!("{{\"a\":2,\"{SKIP_KEY}\":true}}")).is_err(), "changed member");
        assert!(verify_render(&orig, &format!("{{\"a\":1,\"b\":1,\"{SKIP_KEY}\":true}}")).is_err(), "extra member");
        assert!(verify_render(&orig, &format!("{{\"a\":1,\"{SKIP_KEY}\":false}}")).is_err(), "wrong value");
        assert!(verify_render(&orig, "{\"a\":1}").is_err(), "key missing");
    }

    #[test]
    fn describe_is_quiet_for_already_set_true_and_plain_for_the_rest() {
        let d = Path::new("/x/claude");
        assert!(describe(&SkipOutcome::AlreadySet("true".into()), d).is_none());
        assert!(describe(&SkipOutcome::Written { created: true }, d).unwrap().contains("settings.json"));
        let r = describe(&SkipOutcome::Refused("symlink".into()), d).unwrap();
        assert!(r.contains("settings.json") && r.contains("symlink"), "{r}");
        let f = describe(&SkipOutcome::AlreadySet("false".into()), d).unwrap();
        assert!(f.contains("false"), "{f}");
    }
}
