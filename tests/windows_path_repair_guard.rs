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

#[test]
fn windows_path_repair_harness_declares_template_uninstall_mode() {
    let harness = include_str!("../scripts/tests/nsis-hook-compile/harness.nsi");
    let declaration = harness
        .lines()
        .position(|line| line.trim() == "Var UpdateMode");
    let expansion = harness
        .lines()
        .position(|line| line.trim() == "!insertmacro NSIS_HOOK_PREUNINSTALL");
    assert!(
        matches!((declaration, expansion), (Some(a), Some(b)) if a < b),
        "the harness expands PREUNINSTALL before declaring the template's UpdateMode"
    );

    let uninstall = HOOK
        .split_once("!macro NSIS_HOOK_PREUNINSTALL")
        .unwrap()
        .1
        .split_once("!macroend")
        .unwrap()
        .0;
    let lines: Vec<_> = uninstall.lines().map(str::trim).collect();
    assert!(
        lines.windows(5).any(|block| block
            == [
                "StrCmp $UpdateMode 1 cys_un_path_done",
                r#"nsExec::ExecToLog '"$INSTDIR\cys.exe" path-repair undo'"#,
                "Pop $R0",
                "cys_un_path_done:",
                "ClearErrors",
            ]),
        "updates bypass undo and explicit uninstall discards its status"
    );
}

#[test]
fn windows_path_repair_receipt_publishes_only_verified_complete_files() {
    let store = include_str!("../src/windows_path_repair/native/store.rs");
    let record = store
        .split_once("fn publish(&mut self, dir: &str, name: &str, body: &str)")
        .unwrap()
        .1;
    assert!(
        !record.contains(".open(&path)?"),
        "the numbered receipt is exposed by OpenOptions before its contents are written"
    );
    let wrote = record
        .find("file.write_all(")
        .expect("receipt buffer write");
    let synced = record
        .find("file.sync_all()?")
        .expect("staged receipt sync");
    let verified = record
        .find("!= body")
        .expect("independent staged byte comparison");
    let published = record
        .find("publish_receipt(")
        .expect("non-replacing receipt publication");
    assert!(wrote < synced && synced < verified && verified < published);
}

#[test]
fn windows_path_repair_upgrade_rebind_is_independent_of_new_mutation_admission() {
    let native = include_str!("../src/windows_path_repair/native.rs");
    let undo = native.split_once("fn undo(&mut self").unwrap().1;
    assert!(
        !native.contains("admit_repair("),
        "ordinal 2042 still refuses the verified upgrade before rebinding"
    );
    assert!(
        undo.contains("self.bind(generation)"),
        "installed undo cannot finish a verified upgrade interrupted before its callback"
    );
}

#[test]
fn windows_path_repair_uses_a_checkpoint_before_a_new_write_on_a_full_legacy_tail() {
    let store = include_str!("../src/windows_path_repair/native/store.rs");
    assert!(
        store.contains("Journal::open") && store.contains("self.journal.compact"),
        "ordinal 2046 has no checkpoint path and no fresh write tail"
    );
}

#[test]
fn windows_path_repair_recovery_and_undo_outlive_the_normal_admission_ceiling() {
    let store = include_str!("../src/windows_path_repair/native/store.rs");
    assert!(
        !store.contains("MAX_RECEIPTS"),
        "the per-event store limit can strand a durable intent or committed append"
    );
}

#[test]
fn windows_path_repair_rechecks_current_installation_under_the_receipt_lock() {
    let native = include_str!("../src/windows_path_repair/native.rs");
    let bind = native
        .split_once("fn bind(&mut self")
        .unwrap()
        .1
        .split_once("fn claimed(")
        .unwrap()
        .0;
    let change = native
        .split_once("fn change(&mut self")
        .unwrap()
        .1
        .split_once("fn append(")
        .unwrap()
        .0;
    assert!(
        bind.contains("self.installation.verify_locked()"),
        "rebind trusts a previously observed executable that another installation can supersede"
    );
    assert!(
        change.contains("compare_authorized_write(")
            && change.contains("installation.verify_locked()"),
        "the final checked mutation does not revalidate the installed generation"
    );
}

#[test]
fn windows_path_repair_guided_kind_restoration_can_preserve_active_undo() {
    let native = include_str!("../src/windows_path_repair/native.rs");
    let guided = native
        .split_once("pub fn finish_guided(")
        .unwrap()
        .1
        .split_once("pub fn undo()")
        .unwrap()
        .0;
    assert!(
        guided.contains("txn.restore_kind(")
            && !guided.contains("Undo the active PATH repair before correcting the registry type."),
        "guided repair refuses even a type correction that exactly restores the active postimage"
    );
}
