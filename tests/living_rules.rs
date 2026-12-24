//! Rule installation must be testable without launching a seat or touching a real pack.
use cys::pack::{install_into, PackScope};
use std::{fs, path::Path};

fn install(pack: &Path, version: &str, directive: &str, core: &str) {
    let rules = [
        ("soul.md", "Team\n"),
        ("directives/WORKER_DIRECTIVE.md", directive),
        ("directives/ABSOLUTE_RULES.md", core),
    ];
    install_into(
        pack.to_owned(),
        rules,
        false,
        version,
        false,
        false,
        PackScope::Base,
        None,
        None,
    )
    .unwrap();
}

#[test]
fn install_then_upgrade_keeps_one_live_rule_source() {
    let root = std::env::temp_dir().join(format!("rules-更新-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let pack = root.join("pack");
    let role = pack.join("directives/WORKER_DIRECTIVE.md");
    let core = pack.join("directives/ABSOLUTE_RULES.md");
    install(&pack, "1.0.0", "Default\n", "Keep this exact.\r\n");
    assert_eq!(fs::read(&role).unwrap(), b"Default\n");
    fs::write(&role, "Default\nLocal choice\n").unwrap();
    install(&pack, "1.0.1", "Better default\n", "Changed by vendor\n");
    // The installer alone has neither the permanent-list check nor the renewal verdict.
    assert_eq!(
        fs::read_to_string(&role).unwrap(),
        "Default\nLocal choice\n"
    );
    assert!(
        !role.with_extension("md.new").exists(),
        "second rule file beside the active version"
    );
    assert_eq!(fs::read(&core).unwrap(), b"Keep this exact.\r\n");
    assert!(!core.with_extension("md.new").exists());
    assert!(!cys::pack::load_merge_pending(&pack).contains_key("directives/WORKER_DIRECTIVE.md"));
}

#[test]
fn preactivation_upgrade_keeps_local_bytes_and_a_verified_incoming_version() {
    let root = std::env::temp_dir().join(format!("local-rules-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let pack = root.join("pack");
    install(&pack, "1.0.0", "Old\r\n", "Owner\n");
    let role = "directives/WORKER_DIRECTIVE.md";
    fs::write(pack.join(role), "Local\r\n").unwrap();
    install(&pack, "1.0.1", "Revised\r\n", "New core\n");
    assert_eq!(fs::read(pack.join(role)).unwrap(), b"Local\r\n");
    let pending = fs::read(pack.join("round/_incoming/rules-1.0.1.json"))
        .expect("upgrade must retain incoming defaults outside active rule folders");
    let doc: serde_json::Value = serde_json::from_slice(&pending).unwrap();
    assert_eq!(doc["version"], "1.0.1");
    assert_eq!(doc["text"][role], "Revised\r\n");
    assert_eq!(
        doc["files"][role],
        cys::pack::content_hash_pub("Revised\r\n")
    );
    assert_eq!(
        fs::read(pack.join("directives/ABSOLUTE_RULES.md")).unwrap(),
        b"Owner\n"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn a_department_update_must_not_follow_a_link_into_the_shared_directives() {
    let root = std::env::temp_dir().join(format!("dept-link-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let shared = root.join("pack/directives");
    let dept = root.join("pack-dept-test");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir(&dept).unwrap();
    let link = dept.join("directives");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&shared, &link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&shared, &link).unwrap();
    let existing = shared.join("ABSOLUTE_RULES.md");
    fs::write(&existing, b"Shared original\r\n").unwrap();
    let _result = install_into(
        dept,
        [
            ("directives/ABSOLUTE_RULES.md", "Department overwrite\n"),
            ("directives/ABSOLUTE_RULES_FULL.md", "Department addition\n"),
        ],
        false,
        "1.0.1",
        false,
        false,
        PackScope::Dept,
        None,
        None,
    );
    assert_eq!(fs::read(&existing).unwrap(), b"Shared original\r\n");
    assert_eq!(
        fs::read_dir(&shared).unwrap().count(),
        1,
        "installer wrote through the department link"
    );
}
