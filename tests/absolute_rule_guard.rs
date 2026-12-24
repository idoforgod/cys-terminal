// The checked-in hook must use the Rust-owned decision even without Python.
//! Synthetic guard inputs only. No command from a payload is executed.
#![cfg(unix)]
use serde_json::json;
use std::{
    fs,
    io::Write,
    os::unix::fs::symlink,
    process::{Command, Stdio},
};

#[test]
fn absolute_rules_are_protected_by_name_and_destination() {
    let base = std::env::temp_dir().join(format!("absolute-guard-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let pack = base.join("pack");
    let hooks = pack.join("hooks");
    let rules = pack.join("directives");
    fs::create_dir_all(&hooks).unwrap();
    fs::create_dir(&rules).unwrap();
    let hook = hooks.join("guard.sh");
    // Redirect only the hook's diagnostic scratch into this fixture, not /tmp.
    let source = include_str!("../cysjavis-pack/hooks/guard.sh");
    fs::write(
        &hook,
        source.replace("/tmp/.guard_py_err.$$", "\"$TMPDIR/.guard_py_err.$$\""),
    )
    .unwrap();
    fs::write(
        hooks.join("_lib.sh"),
        include_bytes!("../cysjavis-pack/hooks/_lib.sh"),
    )
    .unwrap();
    let core = rules.join("ABSOLUTE_RULES.md");
    let full = rules.join("ABSOLUTE_RULES_FULL.md");
    fs::write(&core, "fixture\n").unwrap();
    fs::write(&full, "fixture\n").unwrap();
    symlink("directives/ABSOLUTE_RULES_FULL.md", pack.join("alias")).unwrap();
    symlink("alias", pack.join("second")).unwrap();
    fs::hard_link(&core, pack.join("hard")).unwrap();
    symlink("directives", pack.join("linked-dir")).unwrap();
    let mut errors = Vec::new();
    let mut count = 0;
    for fallback in [false, true] {
        for (name, tool, path, deny) in [
            ("existing", "Edit", "soul.md", true),
            ("relative", "Write", "directives/ABSOLUTE_RULES.md", true),
            ("full", "Edit", "./directives//ABSOLUTE_RULES_FULL.md", true),
            ("mixed", "MultiEdit", "./DIRECTIVES/Absolute_Rules.MD", true),
            ("absolute", "Edit", full.to_str().unwrap(), true),
            (
                "windows",
                "Write",
                r"D:\fixture\directives\ABSOLUTE_RULES_FULL.md",
                true,
            ),
            ("alias", "Edit", "alias", true),
            (
                "family",
                "Write",
                "directives/ABSOLUTE_RULES_CUSTOM.md",
                true,
            ),
            ("notebook", "NotebookEdit", "second", true),
            (
                "shell path",
                "Bash",
                "echo fixture > directives/ABSOLUTE_RULES_FULL.md",
                true,
            ),
            ("shell alias", "Bash", "echo fixture > alias", true),
            ("shell hard link", "Bash", "echo fixture > hard", true),
            (
                "shell read",
                "Bash",
                "cat directives/ABSOLUTE_RULES.md",
                false,
            ),
            ("two links", "Write", "second", true),
            ("hard link", "Edit", "hard", true),
            (
                "linked parent",
                "Write",
                "linked-dir/ABSOLUTE_RULES.md",
                true,
            ),
            ("ordinary", "Write", "directives/notes.md", false),
            (
                "similar",
                "Edit",
                "directives/absolute_rules.md.example",
                false,
            ),
            ("read", "Read", "directives/ABSOLUTE_RULES.md", false),
        ] {
            let key = match tool {
                "Bash" => "command",
                "NotebookEdit" => "notebook_path",
                _ => "file_path",
            };
            let input = json!({"tool_name":tool,"tool_input":{(key):path},"cwd":pack});
            let mut child = Command::new("/bin/bash")
                .arg(&hook)
                .current_dir(&pack)
                .env_clear()
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("HOME", &base)
                .env("TMPDIR", &base)
                .env("CYS_PACK_DIR", &pack)
                .env("CYS_NO_AUTOSTART", "1")
                .env("GUARD_TEST_MODE", "1")
                .env("GUARD_FORCE_NOPY", if fallback { "1" } else { "0" })
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.to_string().as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            let code = out.status.code();
            let reason = String::from_utf8_lossy(&out.stderr);
            let result = serde_json::from_slice::<serde_json::Value>(&out.stdout).ok();
            let denied = result
                .as_ref()
                .is_some_and(|v| v["hookSpecificOutput"]["permissionDecision"] == "deny");
            let backstop = reason.contains("백스톱(LOOSE degraded)");
            count += 1;
            if code != Some(if deny { 2 } else { 0 }) || denied != deny || fallback != backstop {
                errors.push(format!(
                    "{name} fallback={fallback} code={code:?} denied={denied} degraded={backstop}"
                ));
            }
        }
    }
    assert_eq!(fs::read_to_string(core).unwrap(), "fixture\n");
    assert_eq!(fs::read_to_string(full).unwrap(), "fixture\n");
    assert!(
        errors.is_empty(),
        "{} of {count} failed: {errors:#?}",
        errors.len()
    );
}

#[path = "../scripts/absolute_rule_policy.rs"]
mod policy;

#[test]
fn both_guard_modes_use_the_same_rule_name_policy() {
    let hook = include_str!("../cysjavis-pack/hooks/guard.sh");
    assert_eq!(
        hook.lines().filter(|l| *l == policy::assignment()).count(),
        1
    );
    assert!(hook.contains("=~ $GUARD_ABSOLUTE_RULE_NAME"));
    assert!(hook.contains("os.environ[\"GUARD_ABSOLUTE_RULE_NAME\"]"));
}

#[test]
fn without_jq_only_the_protected_writes_are_refused() {
    let base = std::env::temp_dir().join(format!("no-jq-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let bin = base.join("bin");
    let pack = base.join("pack");
    let hooks = pack.join("hooks");
    fs::create_dir(&bin).unwrap();
    fs::create_dir_all(&hooks).unwrap();
    fs::create_dir(pack.join("directives")).unwrap();
    for name in [
        "sh", "tr", "sed", "grep", "mktemp", "cat", "rm", "dirname", "basename", "head", "uname",
        "readlink",
    ] {
        let p = ["/usr/bin", "/bin"]
            .iter()
            .map(|dir| std::path::Path::new(dir).join(name))
            .find(|p| p.is_file())
            .unwrap();
        symlink(p, bin.join(name)).unwrap();
    }
    let core = pack.join("directives/ABSOLUTE_RULES.md");
    fs::write(&core, "fixture").unwrap();
    fs::hard_link(&core, pack.join("alias")).unwrap();
    let hook = hooks.join("guard.sh");
    fs::write(
        &hook,
        include_str!("../cysjavis-pack/hooks/guard.sh")
            .replace("/tmp/.guard_py_err.$$", "\"$TMPDIR/.guard_py_err.$$\""),
    )
    .unwrap();
    fs::write(
        hooks.join("_lib.sh"),
        include_bytes!("../cysjavis-pack/hooks/_lib.sh"),
    )
    .unwrap();
    let mut failed = vec![];
    let mut count = 0;
    for fallback in [false, true] {
        for (tool, key, value, deny) in [
            ("Write", "file_path", "soul.md", true),
            ("Edit", "file_path", "./CLAUDE.md", true),
            (
                "MultiEdit",
                "file_path",
                "../foo//directives/wOrKeR_DIRECTIVE.MD",
                true,
            ),
            (
                "Write",
                "file_path",
                r"D:\example\ABSOLUTE_RULES_FULL.md",
                true,
            ),
            ("Write", "file_path", "./directives/ABSOLUTE_RULES.md", true),
            (
                "Edit",
                "file_path",
                "../local/repairs/owner-tokens/a.json",
                true,
            ),
            ("Write", "file_path", "../local/repairs/grant.json", true),
            (
                "Write",
                "file_path",
                "../local/repairs/R-1/staging/x.md",
                false,
            ),
            (
                "Read",
                "file_path",
                "../local/repairs/owner-tokens/a.json",
                false,
            ),
            ("Read", "file_path", "soul.md", false),
            ("Bash", "command", "cat directives/ABSOLUTE_RULES.md", false),
            (
                "Bash",
                "command",
                "echo test > directives/ABSOLUTE_RULES_FULL.md",
                true,
            ),
            ("Bash", "command", "echo OK > file.txt", false),
            ("Write", "file_path", "notes.md", false),
            (
                "Edit",
                "file_path",
                "directives/ABSOLUTE_RULES_EXTRA.md",
                true,
            ),
            (
                "Edit",
                "file_path",
                "directives/ABSOLUTE_RULES_ESC.md",
                true,
            ),
            (
                "Write",
                "file_path",
                "../local//repairs/./R-1/record.json",
                true,
            ),
            ("Bash", "command", "cat ../local/repairs/grant.json", false),
            (
                "Bash",
                "command",
                "echo test > ../local/repairs/grant.json",
                true,
            ),
            ("Edit", "file_path", "alias", true),
            ("Bash", "command", "echo test > alias", true),
        ] {
            if fallback && value.ends_with("alias") {
                continue;
            } // No name in the raw payload.
            let input = json!({"tool_name":tool,"cwd":pack,"tool_input":{(key):value}});
            let mut child = Command::new("/bin/bash")
                .arg(&hook)
                .current_dir(&pack)
                .env_clear()
                .env("PATH", &bin)
                .env("HOME", &base)
                .env("TMPDIR", &base)
                .env("CYS_PACK_DIR", &pack)
                .env("CYS_NO_AUTOSTART", "1")
                .env("GUARD_TEST_MODE", "1")
                .env("GUARD_FORCE_NOPY", if fallback { "1" } else { "0" })
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(
                    input
                        .to_string()
                        .replace("ABSOLUTE_RULES_ESC", r"\u0041BSOLUTE_RULES_ESC")
                        .as_bytes(),
                )
                .unwrap();
            let output = child.wait_with_output().unwrap();
            let err = String::from_utf8_lossy(&output.stderr);
            let decision = serde_json::from_slice::<serde_json::Value>(&output.stdout)
                .ok()
                .is_some_and(|o| o["hookSpecificOutput"]["permissionDecision"] == "deny");
            count += 1;
            if decision != deny
                || output.status.code() != Some(if deny { 2 } else { 0 })
                || fallback != err.contains("백스톱(LOOSE degraded)")
            {
                failed.push(format!(
                    "{tool} {value} fallback={fallback} rc={:?}",
                    output.status.code()
                ));
            }
        }
    }
    assert_eq!(count, 40);
    assert!(
        failed.is_empty(),
        "{} of {count} wrong: {failed:#?}",
        failed.len()
    );
}
