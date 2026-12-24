use super::observer::StatusFrame;

const STATUS_FRAME: &str = "  Settings  Status   Config   Usage\n\
  Version: 2.example\n\
  Session name: fixture\n\
  Session ID: 4ed986ab-7246-40a2-bc60-930ffcef7903\n\
  Session kind: interactive\n\
  cwd: /fixture/folder with spaces\n\
  Login method: Claude Team account\n\
  Organization: Fixture Organization\n\
  Email: claude-fixture@example.invalid\n";

#[test]
fn a4094_account_status_requires_one_unambiguous_authenticated_session_frame() {
    let frame = StatusFrame::parse(STATUS_FRAME).unwrap();
    assert_eq!(frame.session, "4ed986ab-7246-40a2-bc60-930ffcef7903");
    assert_eq!(frame.cwd, "/fixture/folder with spaces");
    assert_eq!(frame.identity.email, "claude-fixture@example.invalid");
    assert_eq!(frame.identity.organization, "Fixture Organization");

    for bad in [
        STATUS_FRAME.replace("Settings  Status   Config   Usage", "prompt output"),
        STATUS_FRAME.replace("Status   Config", "Help   Config"),
        STATUS_FRAME.replace("Claude Team account", "API key"),
        STATUS_FRAME.replace("claude-fixture@example.invalid", ""),
        STATUS_FRAME.replace("4ed986ab-7246-40a2-bc60-930ffcef7903", "truncated"),
        format!("{STATUS_FRAME}  Email: foreign@example.invalid\n"),
        format!("{STATUS_FRAME}\n{STATUS_FRAME}"),
    ] {
        assert!(StatusFrame::parse(&bad).is_none());
    }
}

#[test]
fn a4094_status_observation_needs_the_bound_process_and_post_probe_frame() {
    use super::observer::Probe;
    use super::readiness::LiveProcess;

    let parsed = StatusFrame::parse(STATUS_FRAME).unwrap();
    let process = LiveProcess {
        pid: 20,
        birth: 123,
        session: parsed.session.into(),
    };
    let foreign = LiveProcess {
        birth: 124,
        ..process.clone()
    };
    let probe = Probe::new(process.clone(), 10);
    assert!(!probe.accepts(&foreign, 12, &parsed, parsed.cwd));
    assert!(!probe.accepts(&process, 10, &parsed, parsed.cwd));
    assert!(!probe.accepts(&process, 11, &parsed, parsed.cwd));
    assert!(!probe.accepts(&process, 12, &parsed, "/fixture/other-cwd"));
    assert!(probe.accepts(&process, 12, &parsed, parsed.cwd));
}

#[test]
fn a4094_fix1_m4_status_accepts_ordinary_dos_and_unc_cwd() {
    use super::observer::Probe;
    use super::readiness::LiveProcess;
    for (ordinary, verbatim) in [
        (r"C:\lane\work", r"\\?\C:\lane\work"),
        (r"\\server\share\work", r"\\?\UNC\server\share\work"),
    ] {
        let text = STATUS_FRAME.replace("/fixture/folder with spaces", ordinary);
        let frame = StatusFrame::parse(&text).unwrap();
        let process = LiveProcess {
            pid: 1,
            birth: 1,
            session: frame.session.into(),
        };
        let probe = Probe::new(process.clone(), 2);
        assert!(probe.accepts(&process, 4, &frame, verbatim));
        assert!(!probe.accepts(&process, 4, &frame, r"\\?\D:\other"));
    }
}

#[cfg(windows)]
#[test]
fn a4094_fix1_m4_windows_directory_admission_uses_open_handles() {
    use super::{identity::OpenDirectory, wire::Slot};
    let root = std::env::temp_dir().join(format!(
        "cys-slot-win-dir-{}-{}",
        std::process::id(),
        crate::state::now_epoch().to_bits()
    ));
    std::fs::create_dir(&root).unwrap();
    let other = root.join("other");
    std::fs::create_dir(&other).unwrap();
    let identity = OpenDirectory::open(&root).unwrap().identity;
    let row:Slot=serde_json::from_value(serde_json::json!({"slot_id":"test", "lease_generation":1,
        "canonical_directory":identity.canonical_directory,"directory_fingerprint":identity.directory_fingerprint,
        "allowed_roles":["worker"],"expected_account":{"account_id":"acct","organization_id":"org","status_identity":{"email":"a@b.test","organization":"org"}},
        "account_binding":{"enrollment_ref":"ref","auth_artifact_generation":1,"valid_until_unix_seconds":u64::MAX},"trust_prepared":true,
        "trusted_cwd":identity,"trust_policy_fingerprint":{"generation":1,"sha256":"f".repeat(64)}})).unwrap();
    let plain = identity.canonical_directory.strip_prefix(r"\\?\").unwrap();
    for cwd in [plain, identity.canonical_directory.as_str()] {
        let plan = super::slot_plan(&row, "base", "worker", cwd).ok().unwrap();
        assert_eq!(plan["cwd"], identity.canonical_directory);
    }
    assert!(super::slot_plan(&row, "base", "worker", other.to_str().unwrap()).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
