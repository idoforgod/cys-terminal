// These tests compile on the baseline and fail at the missing production boundaries.
const HOOK: &str = include_str!("../src-tauri/nsis-hooks.nsh");
const APP: &str = include_str!("../src-tauri/src/main.rs");
const CLI: &str = include_str!("../src/bin/cys.rs");
const INSTALLER: &str = include_str!("../src/agent_install.rs");
const WINDOWS_JOB: &str = include_str!("../.github/workflows/windows-build.yml");

fn nonfatal_hook(body: &str) -> bool {
    let lines: Vec<_> = body.lines().map(str::trim).collect();
    lines.windows(3).any(|w| {
        w[0] == r#"nsExec::ExecToLog '"$INSTDIR\cys.exe" path-repair install'"#
            && w[1] == "Pop $R0"
            && w[2] == "ClearErrors"
    })
}

#[test]
fn windows_path_repair_cannot_fail_the_installer() {
    let success = HOOK
        .split_once("cys_post_ok:")
        .unwrap()
        .1
        .split_once("!macroend")
        .unwrap()
        .0;
    assert!(
        nonfatal_hook(success),
        "the verified installer exit lacks the nonfatal PATH step"
    );
    for removed in ["Pop $R0", "ClearErrors"] {
        let mut lines: Vec<_> = success.lines().collect();
        let i = lines
            .iter()
            .position(|l| l.contains("path-repair install"))
            .unwrap();
        let offset = if removed == "Pop $R0" { 1 } else { 2 };
        lines.remove(i + offset);
        assert!(!nonfatal_hook(&lines.join("\n")), "{removed} was optional");
    }
}

#[test]
fn windows_path_repair_guided_windows_install_calls_the_raw_transaction() {
    let worker = APP
        .split_once("fn agent_install_start(")
        .unwrap()
        .1
        .split_once("fn record_install_identity(")
        .unwrap()
        .0;
    assert!(
        worker.contains("windows_path_repair::finish_guided")
            && !worker.contains("&ai::user_path_write"),
        "the Windows worker still uses the lossy type guard without the PATH transaction"
    );
}

#[test]
fn windows_path_repair_windows_undo_dispatches_before_the_daemon() {
    let start = CLI
        .split_once("fn main() {")
        .unwrap()
        .1
        .split_once("initialize_lane_identity")
        .unwrap()
        .0;
    assert!(
        start.contains("run_windows_path_repair"),
        "Windows PATH undo has no daemon-independent command route"
    );
}

#[test]
fn windows_path_repair_legacy_writer_no_longer_serializes_a_lossy_path() {
    assert!(
        !INSTALLER.contains("RegSetKeyValueW")
            && !INSTALLER.contains("String::from_utf16_lossy(&buf[..n])"),
        "baseline agent_install.rs:1398-1439 conflates failed reads and serializes decoded text"
    );
}

#[test]
fn windows_path_repair_native_cells_are_bound_to_the_windows_build() {
    assert!(
        WINDOWS_JOB.contains("win-path-repair-native.ps1")
            && WINDOWS_JOB.contains("windows_path_repair_guard"),
        "existing Windows workflow does not execute the row 6 native cells"
    );
}
