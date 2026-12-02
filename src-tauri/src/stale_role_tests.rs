//! 0.15.3 ROTATE-STALE-ROLE — census and scrub pins for the app (test-only module).
//!
//! The defect: an app started from a seat's shell keeps that seat's CYS_ROLE / CYS_SURFACE_ID / CYS_SURFACE_REF /
//! CYS_SEAT_TOKEN, and every `cys-dept` / `javis_org` child it spawns is judged as that seat by the single-owner
//! gate (exit 7 on rotate, create, close and purge). The fix has two parts that these tests pin:
//!   1. ONE assembly point (`gui_lifecycle_command`) builds every GUI-spawned lifecycle child and strips the identity;
//!      a census over the production source fails when such a child is built anywhere else.
//!   2. The app strips the identity from its own process at start (a NEW app re-executed by an OLD app at update
//!      starts with the stale four) and keeps the one fact the factory-reset guard needs.
//! The `#[ignore]` tests at the end are the rig runs the head asked for; they need `CYS_ROT_RIG=<rig dir>` and never
//! touch a live lane (see `rig_guard`).

#![cfg(test)] // test-only file: the spawn-policy census reads this gate (same convention as src/bin/cysd/*_tests.rs)

use super::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

const MAIN_RS: &str = include_str!("main.rs");
const UI_MAIN_TS: &str = include_str!("../../ui/src/main.ts");

fn production() -> &'static str {
    MAIN_RS.split("#[cfg(test)]\nmod tests {").next().expect("production part")
}

/// Top-level `fn` items of the production source: (name, text from the signature to the closing `}` in column 0).
fn top_level_fns(src: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut cur: Option<(String, String)> = None;
    for line in src.lines() {
        if cur.is_none() {
            let rest = line
                .strip_prefix("pub fn ")
                .or_else(|| line.strip_prefix("pub async fn "))
                .or_else(|| line.strip_prefix("async fn "))
                .or_else(|| line.strip_prefix("fn "));
            if let Some(rest) = rest {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                cur = Some((name, String::new()));
            }
        }
        if let Some((_, body)) = cur.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
        if line == "}" {
            if let Some(done) = cur.take() {
                out.push(done);
            }
        }
    }
    out
}

fn fn_text(name: &str) -> String {
    top_level_fns(production())
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("fn {name} not found in the production source"))
        .1
}

/// The seven GUI paths that spawn `cys-dept` or `javis_org.py` (the five of the cause report plus the two CEO-promotion
/// buttons, which also run `cys-dept`). A new one must be added here AND built by `gui_lifecycle_command`.
const COVERED_SITES: [&str; 7] = [
    "launch_dept_daemon",
    "allocate_dept_daemon",
    "run_dept_teardown",
    "rotate_dept_daemon",
    "purge_dept_daemon_by_socket",
    "promote_pending_ceo",
    "approve_ceo_promotion",
];

fn removed_keys(cmd: &std::process::Command) -> Vec<String> {
    cmd.get_envs()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect()
}

fn assert_identity_removed(cmd: &std::process::Command, what: &str) {
    let removed = removed_keys(cmd);
    for key in cys::SEAT_IDENTITY_ENV_KEYS {
        assert!(removed.iter().any(|k| k == key), "{what}: {key} is not stripped from the child");
    }
}

// ───────────────────────── (a) census: one assembly point ─────────────────────────

#[test]
fn every_gui_spawned_lifecycle_child_is_built_by_the_assembly_point() {
    let fns = top_level_fns(production());
    for site in COVERED_SITES {
        let (_, body) = fns.iter().find(|(n, _)| n == site).unwrap_or_else(|| panic!("covered site {site} is gone"));
        assert!(body.contains("gui_lifecycle_command("), "{site} builds its child without gui_lifecycle_command");
        assert!(
            // needles built from pieces: lib.rs's python spawn-site census scans this file line by line
            !body.contains(concat!("Command", "::new(\"bash\")")) && !body.contains(concat!("Command", "::new(\"py", "thon3\")")),
            "{site} still builds a bash/python3 child by hand"
        );
    }
    // any OTHER production fn that names the lifecycle tools and builds a process must be listed above
    for (name, body) in &fns {
        let names_tool = body.contains("dept_tool()") || body.contains("\"javis_org.py\"");
        if names_tool && body.contains("Command::new(") && !COVERED_SITES.contains(&name.as_str()) {
            panic!("{name} spawns cys-dept / javis_org but is not in COVERED_SITES (add it and use gui_lifecycle_command)");
        }
    }
}

#[test]
fn the_assembly_point_strips_the_identity_and_keeps_the_runtime_env() {
    let cmd = gui_lifecycle_command("bash");
    assert_identity_removed(&cmd, "gui_lifecycle_command");
    let set: Vec<String> = cmd
        .get_envs()
        .filter(|(_, v)| v.is_some())
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    assert!(set.iter().any(|k| k == "PATH"), "the runtime PATH injection must stay (RC-5)");
}

#[test]
fn an_explicit_env_of_a_call_site_survives_the_assembly_point() {
    // purge_dept_daemon_by_socket sets CYS_ROLE=cso AFTER building the child
    let mut cmd = gui_lifecycle_command("python3");
    cmd.env("CYS_ROLE", "cso");
    let role = cmd.get_envs().find(|(k, _)| k.to_string_lossy() == "CYS_ROLE").and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
    assert_eq!(role.as_deref(), Some("cso"));
    assert!(fn_text("purge_dept_daemon_by_socket").find("gui_lifecycle_command(").unwrap()
        < fn_text("purge_dept_daemon_by_socket").find("cmd.env(\"CYS_ROLE\", \"cso\")").unwrap(),
        "the explicit CYS_ROLE=cso must come after the scrub");
}

#[test]
fn the_ui_reaches_the_covered_commands_by_name_and_never_spawns_a_process_itself() {
    // rotate: the three UI call paths (wrapper, restart-all after update, manual rotate) — a fourth must be added here.
    assert_eq!(UI_MAIN_TS.matches("invoke(\"rotate_dept_daemon\"").count(), 3, "rotate_dept_daemon UI call paths changed");
    // every lifecycle command the UI invokes ends in a covered Rust site
    let routes: [(&str, &str); 8] = [
        ("launch_dept_daemon", "launch_dept_daemon"),
        ("allocate_dept_daemon", "allocate_dept_daemon"),
        ("stop_dept_daemon", "run_dept_teardown"),
        ("stop_dept_daemon_by_socket", "run_dept_teardown"),
        ("rotate_dept_daemon", "rotate_dept_daemon"),
        ("purge_dept_daemon_by_socket", "purge_dept_daemon_by_socket"),
        ("promote_pending_ceo", "promote_pending_ceo"),
        ("approve_ceo_promotion", "approve_ceo_promotion"),
    ];
    for (command, site) in routes {
        assert!(COVERED_SITES.contains(&site), "{command} routes to {site}, which is not covered");
        let body = fn_text(command);
        assert!(body.contains(&format!("{site}(")) || command == site, "{command} no longer reaches {site}");
    }
    assert!(!UI_MAIN_TS.contains("plugin-shell") && !UI_MAIN_TS.contains("Command.create("), "the UI must not spawn processes itself");
}

#[test]
fn the_daemon_the_app_starts_is_built_with_the_identity_stripped() {
    let cmd = bundled_cysd_command(Path::new("/x/cysd"));
    assert_identity_removed(&cmd, "bundled_cysd_command");
    assert!(fn_text("spawn_bundled_cysd").contains("bundled_cysd_command("), "spawn_bundled_cysd must build through bundled_cysd_command");
}

// ───────────────────────── (b) the app's own process ─────────────────────────

#[test]
fn main_strips_the_process_identity_right_after_the_bytecode_seal_and_before_any_thread() {
    let main = fn_text("main");
    let seal = main.find("cys::seal_python_bytecode_in_process();").expect("seal");
    let scrub = main.find("cys::scrub_seat_identity_in_process()").expect("main must strip the inherited seat identity");
    let note = main.find("note_launch_identity(").expect("main must keep the captured launch fact");
    let builder = main.find("tauri::Builder::default()").expect("builder");
    assert!(seal < scrub && scrub < note && note < builder, "order: seal, scrub, note, then tauri::Builder (threads)");
}

#[test]
fn factory_reset_guard_fires_from_the_captured_value_when_the_env_is_already_clean() {
    // an app started inside a pane: the start-up scrub removed CYS_SURFACE_ID, the captured value remembers it
    assert!(launched_inside_surface_from(Some(true), None), "captured inside-a-pane must still refuse the reset");
    assert!(launched_inside_surface_from(Some(true), Some("")));
    // a clean launch (Dock / Finder) stays allowed
    assert!(!launched_inside_surface_from(Some(false), None));
    assert!(!launched_inside_surface_from(None, None));
    // nothing captured yet (tests, early calls): the environment decides, an empty value is not a pane
    assert!(launched_inside_surface_from(None, Some("5")));
    assert!(!launched_inside_surface_from(None, Some("")));
}

#[test]
fn start_step_then_guard_end_to_end() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved: Vec<(&str, Option<std::ffi::OsString>)> =
        cys::SEAT_IDENTITY_ENV_KEYS.iter().map(|k| (*k, std::env::var_os(k))).collect();
    std::env::set_var("CYS_ROLE", "master");
    std::env::set_var("CYS_SURFACE_ID", "153");
    let found = cys::scrub_seat_identity_in_process();
    note_launch_identity(found);
    assert!(std::env::var_os("CYS_ROLE").is_none() && std::env::var_os("CYS_SURFACE_ID").is_none(), "start step must strip the process");
    assert!(launched_inside_surface(), "the guard must still know the app was started inside a pane");
    for (k, v) in saved {
        match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
}

// ───────────────────────── rig runs (ignored; `CYS_ROT_RIG=<rig dir>`) ─────────────────────────

fn rig_dir() -> PathBuf {
    PathBuf::from(std::env::var("CYS_ROT_RIG").expect("set CYS_ROT_RIG=<rig dir> (the isolated rig, never a live lane)"))
}

/// Refuses to run outside a rig dir (it must hold the file RIG-MARKER) and when anything the child would inherit points outside it.
fn rig_guard(rig: &Path, vars: &[&str]) {
    assert!(rig.join("home").is_dir() && rig.join("RIG-MARKER").is_file(), "not a rig dir (no RIG-MARKER): {}", rig.display());
    for v in vars {
        let val = std::env::var(v).unwrap_or_default();
        assert!(val.starts_with(rig.to_string_lossy().as_ref()), "{v}={val} points outside the rig");
    }
}

/// The environment an app started from a seat's shell has (what pid 29128 had), pointed at the rig.
fn stale_app_env(rig: &Path, sock: &Path) {
    let home = rig.join("home");
    std::env::set_var("HOME", &home);
    std::env::set_var("CYS_ROLE", "master");
    std::env::set_var("CYS_SURFACE_ID", "153");
    std::env::set_var("CYS_SURFACE_REF", "surface:153");
    std::env::set_var("CYS_SEAT_TOKEN", "stale-seat-token");
    std::env::set_var("CYS_SOCKET", sock);
    std::env::set_var("CYS_PACK_DIR", home.join(".cys/pack"));
    for v in ["CYS_DEPTS_JSON", "CYS_STATE_DIR", "XDG_STATE_HOME", "CYS_ACCOUNT_DIR"] {
        std::env::remove_var(v);
    }
}

/// An app opened from the Dock / Finder: no seat identity at all, the lane addressing the rig needs.
fn clean_app_env(rig: &Path, sock: &Path) {
    stale_app_env(rig, sock);
    for k in cys::SEAT_IDENTITY_ENV_KEYS {
        std::env::remove_var(k);
    }
}

/// condition c: a process that starts with the stale four -> the `cys-dept rotate` child it spawns has none -> rc 0.
/// (RED at the base: the child carries the four and the gate answers exit 7.) The start step is the production one.
#[test]
#[ignore = "rig run: CYS_ROT_RIG=<rig dir> cargo test -p cys-app --bins rig_c -- --ignored --nocapture"]
fn rig_c_rotate_child_of_an_app_that_started_with_the_stale_four_rotates() {
    let rig = rig_dir();
    let home = rig.join("home");
    let sock = home.join(".local/state/cys-dept-rigdept/cys.sock");
    stale_app_env(&rig, &sock);
    rig_guard(&rig, &["HOME", "CYS_SOCKET", "CYS_PACK_DIR"]);
    note_launch_identity(cys::scrub_seat_identity_in_process()); // what fn main does first
    let target = std::env::var("CYS_ROT_TARGET").unwrap_or_else(|_| "rigold".into());
    let mut cmd = gui_lifecycle_command("bash");
    cmd.arg(home.join(".cys/pack/bin/cys-dept")).arg("rotate").arg(&target);
    let out = cmd.output().expect("spawn bash");
    let code = out.status.code();
    println!("ROTATE-CHILD exit={code:?}");
    println!("stdout-tail: {}", String::from_utf8_lossy(&out.stdout).lines().rev().take(3).collect::<Vec<_>>().join(" | "));
    println!("stderr-head: {}", String::from_utf8_lossy(&out.stderr).chars().take(240).collect::<String>());
    assert_eq!(code, Some(0), "the rotate child of a scrubbed app must pass the gate");
}

/// row (i): a daemon the app starts gives a role-less terminal no CYS_ROLE.
#[test]
#[ignore = "rig run: CYS_ROT_RIG=<rig dir> CYS_ROT_MODE=stale|scrubbed cargo test -p cys-app --bins rig_i -- --ignored --nocapture"]
fn rig_i_daemon_started_by_the_app_gives_a_roleless_terminal_no_role() {
    let rig = rig_dir();
    let home = rig.join("home");
    let mode = std::env::var("CYS_ROT_MODE").unwrap_or_else(|_| "scrubbed".into());
    let name = format!("rigi-{mode}");
    let sock = home.join(format!(".local/state/cys-dept-{name}/cys.sock"));
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    stale_app_env(&rig, &sock);
    rig_guard(&rig, &["HOME", "CYS_SOCKET", "CYS_PACK_DIR"]);
    if mode == "scrubbed" {
        note_launch_identity(cys::scrub_seat_identity_in_process());
    }
    let cysd = std::env::var("CYS_ROT_CYSD").unwrap_or_else(|_| "/Applications/cys.app/Contents/MacOS/cysd".into());
    let cys_bin = std::env::var("CYS_ROT_CYS").unwrap_or_else(|_| "/Applications/cys.app/Contents/MacOS/cys".into());
    let log = std::fs::File::create(rig.join(format!("{name}.cysd.log"))).unwrap();
    let mut cmd = bundled_cysd_command(Path::new(&cysd));
    cmd.stdout(log.try_clone().unwrap()).stderr(log);
    let mut daemon = cmd.spawn().expect("start the rig daemon the way the app does");
    let cli = |args: &[&str]| {
        let mut c = std::process::Command::new(&cys_bin);
        for k in cys::SEAT_IDENTITY_ENV_KEYS {
            c.env_remove(k); // the helper CLI must not carry the stale identity itself
        }
        c.env("CYS_NO_AUTOSTART", "1").env("HOME", &home).env("CYS_SOCKET", &sock).args(args);
        no_console(&mut c);
        c.output().expect("cys cli")
    };
    let mut up = false;
    for _ in 0..80 {
        if cli(&["ping"]).status.success() {
            up = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert!(up, "the rig daemon did not come up");
    let dump = rig.join(format!("{name}.terminal-env.txt"));
    let _ = std::fs::remove_file(&dump);
    let cmdline = format!("/usr/bin/env > {}", dump.display());
    let made = cli(&["new-surface", "--cmd", &cmdline, "--cwd", home.to_str().unwrap()]);
    println!("new-surface (no role) -> {}", String::from_utf8_lossy(&made.stdout).trim());
    let mut seen = String::new();
    for _ in 0..40 {
        if let Ok(s) = std::fs::read_to_string(&dump) {
            if !s.is_empty() {
                seen = s;
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let _ = daemon.kill();
    let _ = daemon.wait();
    let has = |k: &str| seen.lines().any(|l| l.starts_with(&format!("{k}=")));
    println!("MODE={mode} terminal env: CYS_ROLE present={} (CYS_SURFACE_ID present={}, CYS_SEAT_TOKEN present={})", has("CYS_ROLE"), has("CYS_SURFACE_ID"), has("CYS_SEAT_TOKEN"));
    assert!(!seen.is_empty(), "the role-less terminal produced no env dump");
    assert!(!has("CYS_ROLE"), "a role-less terminal of a daemon started by this app carries CYS_ROLE");
}

/// row (ii): the team-boot chain the app spawns with surface_ref None. Modes: clean (Dock/Finder), stale, scrubbed.
#[test]
#[ignore = "rig run: CYS_ROT_RIG=<rig dir> CYS_ROT_MODE=clean|stale|scrubbed cargo test -p cys-app --bins rig_ii -- --ignored --nocapture"]
fn rig_ii_orchestra_boot_child_with_no_surface_ref() {
    let rig = rig_dir();
    let home = rig.join("home");
    let sock = home.join(".local/state/cys-dept-rigdept/cys.sock");
    let mode = std::env::var("CYS_ROT_MODE").unwrap_or_else(|_| "clean".into());
    match mode.as_str() {
        "clean" => clean_app_env(&rig, &sock),
        _ => stale_app_env(&rig, &sock),
    }
    rig_guard(&rig, &["HOME", "CYS_SOCKET", "CYS_PACK_DIR"]);
    if mode == "scrubbed" {
        note_launch_identity(cys::scrub_seat_identity_in_process());
    }
    // the app derives the lane pack from the socket (spawn_orchestra_boot: lane_pack_for_socket), HOME is the rig
    let lane_pack = cys::pack::lane_pack_for_socket(&sock).expect("the rig department has its own pack-dept-<name>");
    let mut cmd = std::process::Command::new("python3");
    apply_orchestra_boot_env(&mut cmd, Some(sock.to_str().unwrap()), Some(&lane_pack), None);
    no_console(&mut cmd); // same as the production apply_env closure
    cmd.arg(lane_pack.join("bin/javis_bootstrap.py")).arg("run");
    let out = cmd.output().expect("spawn python3");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    println!("MODE={mode} ORCHESTRA-BOOT exit={:?}", out.status.code());
    let tail: Vec<&str> = text.lines().rev().take(6).collect();
    for l in tail.iter().rev() {
        println!("  | {}", l.chars().take(200).collect::<String>());
    }
}
