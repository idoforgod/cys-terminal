//! 0.15.3 ROTATE-STALE-ROLE — pins for the seat-identity scrub (`scrub_seat_identity`,
//! `scrub_seat_identity_in_process`, `SEAT_IDENTITY_ENV_KEYS`).
//!
//! What they guard: the owner's app must not be judged as a seat. An app started from a seat's shell keeps the seat's
//! `CYS_ROLE` / `CYS_SURFACE_ID` / `CYS_SURFACE_REF` / `CYS_SEAT_TOKEN`; every `cys-dept` / `javis_org` child it spawns
//! then hits the single-owner gate with a seat that no daemon lists (exit 7). Test-only module, no production line.
//! Env is process-global: every test that touches it holds `ENV_LOCK` and restores what it found.

#![cfg(test)] // test-only file: the spawn-policy census reads this gate (same convention as src/bin/cysd/*_tests.rs)

use super::{
    scrub_seat_identity, scrub_seat_identity_in_process, ENV_ROLE, ENV_SEAT_TOKEN, ENV_SOCKET, ENV_SURFACE_ID,
    ENV_SURFACE_REF, SEAT_IDENTITY_ENV_KEYS,
};
use std::ffi::OsString;
use std::process::Command;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Sets the given env pairs for the duration of a closure and restores every key it touched (also the ones it removed).
fn with_env<R>(pairs: &[(&str, &str)], f: impl FnOnce() -> R) -> R {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut saved: Vec<(&str, Option<OsString>)> = Vec::new();
    for key in SEAT_IDENTITY_ENV_KEYS {
        saved.push((key, std::env::var_os(key)));
        std::env::remove_var(key);
    }
    for (k, v) in pairs {
        std::env::set_var(k, v);
    }
    let out = f();
    for (k, old) in saved {
        match old {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
    out
}

#[test]
fn keys_are_the_four_identity_variables_under_the_three_prefixes() {
    assert_eq!(SEAT_IDENTITY_ENV_KEYS.len(), 12);
    for base in ["ROLE", "SURFACE_ID", "SURFACE_REF", "SEAT_TOKEN"] {
        for prefix in ["CYS_", "JAVIS_", "AITERM_"] {
            let key = format!("{prefix}{base}");
            assert!(SEAT_IDENTITY_ENV_KEYS.contains(&key.as_str()), "{key} is missing from the scrub list");
        }
    }
    for constant in [ENV_ROLE, ENV_SURFACE_ID, ENV_SURFACE_REF, ENV_SEAT_TOKEN] {
        assert!(SEAT_IDENTITY_ENV_KEYS.contains(&constant), "{constant} (a lib constant) is not scrubbed");
    }
    let mut sorted = SEAT_IDENTITY_ENV_KEYS.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 12, "duplicate key in the scrub list");
    // lane addressing is not identity: the app keeps talking to the lane it was told to talk to
    assert!(!SEAT_IDENTITY_ENV_KEYS.contains(&ENV_SOCKET));
    assert!(!SEAT_IDENTITY_ENV_KEYS.contains(&"CYS_PACK_DIR"));
}

#[test]
fn command_scrub_marks_every_identity_key_for_removal_and_touches_nothing_else() {
    let mut cmd = Command::new("true");
    cmd.env(ENV_SOCKET, "/lane/cys.sock");
    scrub_seat_identity(&mut cmd);
    let envs: Vec<(String, Option<String>)> = cmd
        .get_envs()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned())))
        .collect();
    for key in SEAT_IDENTITY_ENV_KEYS {
        assert!(
            envs.iter().any(|(k, v)| k == key && v.is_none()),
            "{key} is not marked for removal on the child"
        );
    }
    assert!(
        envs.iter().any(|(k, v)| k == ENV_SOCKET && v.as_deref() == Some("/lane/cys.sock")),
        "the explicit lane socket must survive the scrub"
    );
    assert_eq!(envs.len(), 13, "only the 12 identity keys and the one explicit key may appear");
}

#[test]
fn an_explicit_env_set_after_the_scrub_wins() {
    // purge_dept_daemon_by_socket sets CYS_ROLE=cso on purpose; spawn_orchestra_boot sets CYS_SURFACE_ID on purpose.
    let mut cmd = Command::new("true");
    scrub_seat_identity(&mut cmd);
    cmd.env(ENV_ROLE, "cso");
    cmd.env(ENV_SURFACE_ID, "surface:7");
    let get = |name: &str| {
        cmd.get_envs()
            .find(|(k, _)| k.to_string_lossy() == name)
            .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    };
    assert_eq!(get(ENV_ROLE).as_deref(), Some("cso"));
    assert_eq!(get(ENV_SURFACE_ID).as_deref(), Some("surface:7"));
    assert_eq!(get(ENV_SEAT_TOKEN), None, "the other identity keys stay removed");
}

#[cfg(unix)]
#[test]
fn a_scrubbed_child_really_receives_no_identity_and_an_unscrubbed_one_does() {
    let stale = [
        (ENV_ROLE, "master"),
        (ENV_SURFACE_ID, "153"),
        (ENV_SURFACE_REF, "surface:153"),
        (ENV_SEAT_TOKEN, "stale-token"),
        ("AITERM_SURFACE_ID", "153"),
    ];
    with_env(&stale, || {
        let run = |scrub: bool| {
            let mut cmd = Command::new("/usr/bin/env");
            if scrub {
                scrub_seat_identity(&mut cmd);
            }
            let out = cmd.output().expect("env runs");
            assert!(out.status.success());
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let control = run(false);
        assert!(control.contains("CYS_ROLE=master"), "control: the stale env must reach an unscrubbed child");
        assert!(control.contains("CYS_SURFACE_ID=153"));
        let scrubbed = run(true);
        for key in SEAT_IDENTITY_ENV_KEYS {
            assert!(
                !scrubbed.lines().any(|l| l.starts_with(&format!("{key}="))),
                "{key} reached a scrubbed child"
            );
        }
    });
}

#[test]
fn process_scrub_removes_the_keys_and_reports_what_it_found() {
    let stale = [(ENV_ROLE, "master"), (ENV_SURFACE_ID, "153"), (ENV_SEAT_TOKEN, "t"), ("JAVIS_SURFACE_ID", "153")];
    with_env(&stale, || {
        let found = scrub_seat_identity_in_process();
        assert!(found.surface_id_was_set, "the factory-reset guard needs to know the app was started inside a pane");
        assert_eq!(found.removed, 4);
        for key in SEAT_IDENTITY_ENV_KEYS {
            assert!(std::env::var_os(key).is_none(), "{key} survived the process scrub");
        }
        let again = scrub_seat_identity_in_process();
        assert_eq!((again.surface_id_was_set, again.removed), (false, 0), "second call finds nothing (idempotent)");
    });
}

#[test]
fn process_scrub_of_a_clean_environment_changes_nothing() {
    with_env(&[], || {
        let found = scrub_seat_identity_in_process();
        assert_eq!((found.surface_id_was_set, found.removed), (false, 0));
    });
}

#[test]
fn an_empty_surface_id_does_not_count_as_started_inside_a_pane() {
    // same reading as the guard it feeds: `CYS_SURFACE_ID` set but empty = not inside a pane
    with_env(&[(ENV_SURFACE_ID, "")], || {
        let found = scrub_seat_identity_in_process();
        assert!(!found.surface_id_was_set);
        assert_eq!(found.removed, 1, "the empty variable is still removed");
    });
}
