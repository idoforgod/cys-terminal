// These tests compile on the baseline and fail at the missing production boundaries.
const HOOK: &str = include_str!("../src-tauri/nsis-hooks.nsh");
const APP: &str = include_str!("../src-tauri/src/main.rs");
const CLI: &str = include_str!("../src/bin/cys.rs");
const INSTALLER: &str = include_str!("../src/agent_install.rs");
const WINDOWS_JOB: &str = include_str!("../.github/workflows/windows-build.yml");

const INSTALL_PATH_HOOK: &str = "!insertmacro CYS_PATH_REPAIR_HOOK install";
const UNDO_PATH_HOOK: &str = "!insertmacro CYS_PATH_REPAIR_HOOK undo";

fn hook_lines(source: &str) -> impl Iterator<Item = &str> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with([';', '#']))
}

fn hook_macro<'a>(source: &'a str, declaration: &str) -> Vec<&'a str> {
    hook_lines(source)
        .skip_while(|line| *line != declaration)
        .skip(1)
        .take_while(|line| *line != "!macroend")
        .collect()
}

fn install_hook_follows_verified_gate(source: &str) -> bool {
    let postinstall = hook_macro(source, "!macro NSIS_HOOK_POSTINSTALL");
    let verified = postinstall.iter().position(|line| *line == "cys_post_ok:");
    let placement = postinstall
        .iter()
        .position(|line| *line == INSTALL_PATH_HOOK);
    let calls = hook_lines(source).filter(|line| *line == INSTALL_PATH_HOOK);
    calls.count() == 1 && matches!((verified, placement), (Some(gate), Some(call)) if gate < call)
}

fn nonfatal_path_hook(source: &str) -> bool {
    let body = hook_macro(source, "!macro CYS_PATH_REPAIR_HOOK ACTION");
    let instructions: Vec<_> = body
        .iter()
        .copied()
        .filter(|line| !line.starts_with('!'))
        .collect();
    if instructions.first() != Some(&"System::Store 's'")
        || !instructions.ends_with(&["System::Store 'l'", "ClearErrors"])
    {
        return false;
    }
    instructions.iter().all(|line| {
        let mut words = line.split_ascii_whitespace();
        let command = words.next().unwrap().to_ascii_lowercase();
        let operands = match command.as_str() {
            "abort" | "quit" | "seterrorlevel" | "return" | "call" => return false,
            "goto" | "iferrors" => 0,
            "strcmp" => 2,
            _ => return true,
        };
        words
            .skip(operands)
            .take_while(|word| !word.starts_with(';'))
            .all(|target| {
                target == "0"
                    || body
                        .iter()
                        .any(|line| line.strip_suffix(':') == Some(target))
            })
    })
}

fn no_piped_path_repair(source: &str) -> bool {
    !hook_lines(source).any(|line| {
        let line = line.to_ascii_lowercase();
        line.starts_with("nsexec::") && line.contains("path-repair")
    })
}

fn uses_creation_flag<'a>(lines: impl Iterator<Item = &'a str>, expected: &str) -> bool {
    let mut calls = lines.filter_map(|line| line.split_once("kernel32::CreateProcessW("));
    let Some((_, arguments)) = calls.next() else {
        return false;
    };
    calls.next().is_none() && arguments.split(',').nth(5).map(str::trim) == Some(expected)
}

fn undo_hook_skips_update(source: &str) -> bool {
    let uninstall = hook_macro(source, "!macro NSIS_HOOK_PREUNINSTALL");
    let branch = [
        "StrCmp $UpdateMode 1 cys_un_path_done",
        UNDO_PATH_HOOK,
        "cys_un_path_done:",
        "ClearErrors",
    ];
    let calls = hook_lines(source).filter(|line| *line == UNDO_PATH_HOOK);
    calls.count() == 1 && uninstall.windows(branch.len()).any(|lines| lines == branch)
}

#[test]
fn windows_path_repair_cannot_fail_the_installer() {
    assert!(
        install_hook_follows_verified_gate(HOOK),
        "PATH install must follow verification"
    );
    assert!(
        nonfatal_path_hook(HOOK),
        "PATH hook must return without changing outcome or registers"
    );
    assert!(
        no_piped_path_repair(HOOK),
        "PATH repair must not use nsExec pipes"
    );
    let detached = "i 0x00000008";
    let old = "i 0x08000000";
    let is_detached = |source| {
        uses_creation_flag(
            hook_macro(source, "!macro CYS_PATH_REPAIR_HOOK ACTION").into_iter(),
            detached,
        )
    };
    assert!(
        is_detached(HOOK),
        "the installed PATH hook must use DETACHED_PROCESS"
    );
    let old_hook = HOOK.replacen(detached, old, 1);
    assert!(!is_detached(&old_hook));
    let control = include_str!("../scripts/tests/row6-old-flag-control.nsi");
    assert!(
        uses_creation_flag(hook_lines(control), old),
        "the test-only control must use CREATE_NO_WINDOW"
    );
    let detached_control = control.replacen(old, detached, 1);
    assert!(!uses_creation_flag(hook_lines(&detached_control), old));

    let moved = HOOK.replacen(INSTALL_PATH_HOOK, "", 1).replacen(
        "cys_post_ok:",
        &format!("{INSTALL_PATH_HOOK}\ncys_post_ok:"),
        1,
    );
    assert!(
        !install_hook_follows_verified_gate(&moved),
        "install before verification was allowed"
    );
    for instruction in ["Abort", "Quit", "SetErrorLevel 7", "Goto cys_post_end"] {
        let mutated = HOOK.replacen(
            "System::Store 's'",
            &format!("System::Store 's'\n  {instruction}"),
            1,
        );
        assert!(
            !nonfatal_path_hook(&mutated),
            "{instruction} could leave the hook early"
        );
    }
    let no_restore = HOOK.replacen("System::Store 'l'", "", 1);
    assert!(!nonfatal_path_hook(&no_restore), "missing restore passed");
    let legacy = r#"nsExec::ExecToLog '"$INSTDIR\cys.exe" path-repair install'"#;
    let piped = HOOK.replacen(
        INSTALL_PATH_HOOK,
        &format!("{INSTALL_PATH_HOOK}\n{legacy}"),
        1,
    );
    assert!(!no_piped_path_repair(&piped));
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

    assert!(
        undo_hook_skips_update(HOOK),
        "updates must bypass undo and explicit uninstall must call the shared hook"
    );
    let update_runs_undo = HOOK.replacen("StrCmp $UpdateMode 1 cys_un_path_done", "", 1);
    assert!(
        !undo_hook_skips_update(&update_runs_undo),
        "updates could run undo"
    );
    let legacy = r#"nsExec::ExecToLog '"$INSTDIR\cys.exe" path-repair undo'"#;
    let piped = HOOK.replacen(UNDO_PATH_HOOK, &format!("{UNDO_PATH_HOOK}\n{legacy}"), 1);
    assert!(!no_piped_path_repair(&piped));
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
        undo.contains("self.bind()"),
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
