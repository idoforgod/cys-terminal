//! A6682: the second door. `cys pack-update` with a signed package of the whole shipped pack must not report success
//! while a rule file is missing. The real command on scratch packs, a test key, no daemon.
use super::tests::{po1_sign_fixture, po1_test_keyring, ENV_LOCK};
use super::*;
use cys::pack::{EnvGuard, PACK_ALL};
use std::fs;
use std::path::{Path, PathBuf};

const OWN: &str = "\nMy own line, keep it.\r\n";
const EDITED: [&str; 2] = ["soul.md", "directives/WORKER_DIRECTIVE.md"];
/// The rule files that no release up to 0.15.1 shipped.
const NEW: [&str; 4] = [
    "directives/ABSOLUTE_RULES.md",
    "directives/ABSOLUTE_RULES_FULL.md",
    "directives/MASTER_13B_DETAIL.md",
    "directives/OVERSEER_DIRECTIVE.md",
];

/// A pack of an older release in a home of its own: without the files named, with the user's lines in two rule files.
fn older(case: &str, without: &[&str]) -> (PathBuf, Vec<EnvGuard>) {
    let base = std::env::temp_dir().join(format!("cys-a6682-{case}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let pack = base.join("pack");
    fs::create_dir_all(&pack).unwrap();
    let env = vec![
        EnvGuard::set(cys::pack::ENV_PACK_DIR, &pack),
        EnvGuard::set(cys::pack::ENV_CONFIG_DIR, base.join("config")),
        EnvGuard::set("CYS_LOCAL_DIR", base.join("local")),
        EnvGuard::set("CYS_PACK_CAPTURES_DIR", base.join("captures")),
        EnvGuard::set(cys::ENV_SOCKET, base.join("absent.sock")),
        EnvGuard::set("CYS_NO_AUTOSTART", "1"),
    ];
    for (rel, text) in PACK_ALL.iter().filter(|(rel, _)| !without.contains(rel)) {
        let path = pack.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let own = if EDITED.contains(rel) { OWN } else { "" };
        fs::write(path, format!("{text}{own}")).unwrap();
    }
    fs::write(pack.join(".pack-version"), "0.15.1").unwrap();
    (base, env)
}

fn update(base: &Path) -> (i32, String) {
    let from = base.join("from");
    fs::create_dir_all(&from).unwrap();
    let key = po1_sign_fixture(&from, PACK_ALL); // version 2.0.0
    let mut out = Vec::new();
    let rc = run_pack_update(
        Some(from.to_string_lossy().into_owned()),
        None,
        false,
        &|| Ok(po1_test_keyring(&key)),
        &consume_reinject_pending,
        &mut out,
    );
    (rc, String::from_utf8_lossy(&out).into_owned())
}

/// Every shipped file is there as shipped, the user's lines in the edited ones.
fn assert_whole(case: &str, base: &Path) {
    for (rel, text) in PACK_ALL {
        let own = if EDITED.contains(rel) { OWN } else { "" };
        let now = fs::read_to_string(base.join("pack").join(rel)).unwrap_or_else(|e| panic!("{case}: {rel}: {e}"));
        assert!(now == format!("{text}{own}"), "{case}: {rel} is not as it should be");
    }
}

fn version(base: &Path) -> String {
    fs::read_to_string(base.join("pack/.pack-version")).unwrap()
}

#[test]
fn a6682_a_signed_update_brings_every_missing_rule_file() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (case, without) in [("plain", &NEW[..0]), ("older", &NEW[..]), ("single", &["directives/RADIO_CONTRACT.md"][..])] {
        let (base, _guards) = older(case, without);
        let (rc, out) = update(&base);
        assert_eq!(rc, 0, "{case}: {out}");
        assert_whole(case, &base);
        assert_eq!(version(&base), "2.0.0", "{case}");
    }
}

#[cfg(unix)]
#[test]
fn a6682_a_signed_update_that_cannot_write_a_rule_file_is_no_success() {
    use std::os::unix::fs::PermissionsExt;
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("refused", &NEW);
    let rules = base.join("pack/directives");
    fs::set_permissions(&rules, fs::Permissions::from_mode(0o555)).unwrap();
    let (rc, out) = update(&base);
    fs::set_permissions(&rules, fs::Permissions::from_mode(0o755)).unwrap();
    assert_ne!(rc, 0, "{out}");
    assert_eq!(version(&base), "0.15.1", "the old number: {out}");
    for rel in EDITED {
        assert!(fs::read_to_string(base.join("pack").join(rel)).unwrap().ends_with(OWN), "{rel}");
    }
}

#[test]
#[ignore = "child of a6682_the_run_after_the_failed_one_..."]
fn a6682_init_pack_child() {
    if std::env::var_os("CYS_A6682_CHILD").is_some() {
        std::process::exit(run_init_pack(false, true, None));
    }
}

/// The real `cys init-pack --no-install-hook` in a process of its own: exit code and stdout.
fn init_pack() -> (i32, String) {
    use cys::SpawnPolicy;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .spawn_policy(cys::ChildLifetime::Attached)
        .no_autostart()
        .args(["--exact", "a6682_update_tests::a6682_init_pack_child", "--ignored", "--nocapture"])
        .env("CYS_A6682_CHILD", "1")
        .output()
        .expect("init-pack child");
    (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned())
}

/// What the user hears about the rule files.
fn said(out: &str) -> Vec<&str> {
    out.lines().filter(|l| l.contains("규칙 파일")).collect()
}
const FILLED: &str = "자비스 규칙 파일 4개가 없어서 채워 넣었습니다.";
const KEPT: &str = "직접 고치신 규칙 파일 2개는 그대로 두었습니다.";

/// The failed update left the new version number and no rule files (owner order 2026-12-21, CEO A6744).
#[test]
fn a6682_the_run_after_the_failed_one_makes_the_pack_whole_and_says_so_once() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("marked", &NEW);
    fs::write(base.join("pack/.pack-version"), env!("CARGO_PKG_VERSION")).unwrap();

    let (rc, out) = init_pack();
    assert_eq!(rc, 0, "{out}");
    assert_whole("marked", &base);
    assert_eq!(said(&out), [FILLED, KEPT], "{out}");

    let (rc, out) = init_pack();
    assert_eq!((rc, said(&out)), (0, vec![KEPT]), "nothing was missing the second time: {out}");
}

/// The rule-file case of `po1_init_pack_keeps_...`, in a test of its own (CEO A6766).
#[test]
fn a6682_an_edited_rule_file_stays_as_it_is_and_the_update_says_so() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("edited", &[]);
    // The older release's text of a rule file that nobody edited: it stays too, but it is not called an edit.
    let (rel, old) = ("directives/RADIO_CONTRACT.md", "# the text of the older release\n");
    fs::write(base.join("pack").join(rel), old).unwrap();
    fs::write(base.join("pack/.install-manifest.json"), json!({ rel: sha256_hex(old) }).to_string()).unwrap();
    let files = || [EDITED[0], EDITED[1], rel].map(|rel| fs::read(base.join("pack").join(rel)).unwrap());
    let before = files();

    let (rc, out) = init_pack();
    assert_eq!((rc, version(&base).as_str()), (0, env!("CARGO_PKG_VERSION")), "{out}");
    assert!(files() == before, "a rule file changed: {out}");
    assert_eq!(said(&out), [KEPT], "{out}");
}

/// Addition 15 C (codex round 1, finding 1): the same version once more on a pack that lacks rule files.
#[test]
fn a6682_the_same_signed_version_fills_a_pack_that_lacks_rule_files() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("same", &[]);
    let (rc, out) = update(&base);
    assert_eq!((rc, version(&base).as_str()), (0, "2.0.0"), "premise: {out}");
    for rel in NEW {
        fs::remove_file(base.join("pack").join(rel)).unwrap();
    }
    let (rc, out) = update(&base);
    assert_eq!(rc, 0, "{out}");
    assert_whole("same version", &base);
    let (rc, out) = update(&base);
    assert!(rc == 0 && out.contains(&cys::pack::pack_update_uptodate_line("2.0.0")), "whole again: up to date: {out}");
}

/// Addition 18, 3 (codex round 2, finding 3): the same pack has lost its install record as well.
#[test]
fn a6682_the_same_signed_version_looks_at_the_rule_files_without_an_install_record() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("unrecorded", &[]);
    let (rc, out) = update(&base);
    assert_eq!((rc, version(&base).as_str()), (0, "2.0.0"), "premise: {out}");
    fs::remove_file(base.join("pack/.install-manifest.json")).unwrap();
    for rel in NEW {
        fs::remove_file(base.join("pack").join(rel)).unwrap();
    }
    let (rc, out) = update(&base);
    assert!(!out.contains(&cys::pack::pack_update_uptodate_line("2.0.0")), "up to date, and four rule files are missing: {out}");
    assert_eq!(rc, 0, "{out}");
    assert_whole("without a record", &base);
}

/// Addition 15 D (finding 5): who owns a rule file is settled before a command writes.
#[test]
fn a6682_heal_gives_no_rule_file_to_a_pack_that_does_not_own_it() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (rel, radio) = (EDITED[1], "directives/RADIO_CONTRACT.md");
    let (base, _guards) = older("owner", &[radio]);
    let head = base.join("pack");
    // The user's approval of the set as it stands: with the own lines, without RADIO, which waits.
    let set = cys::living_rules::active(&head).unwrap();
    let approval = json!({"v": 1, "version": "1", "approved_at": 1, "files": cys::living_rules::sums(&set)}).to_string();
    fs::write(head.join(cys::living_rules::APPROVED), &approval).unwrap();
    let heal = |rel: &str| run_pack_heal_missing_only_with(rel, &cys::pack::UpdateSources::none());

    let rc = heal(radio);
    assert!(!head.join(radio).exists(), "a file outside the approved set was slipped in");
    assert_eq!(rc, 1, "and that is said");

    let lane = base.join("pack-dept-example");
    fs::create_dir_all(&lane).unwrap();
    let _lane = EnvGuard::set(cys::pack::ENV_PACK_DIR, &lane);
    let rc = heal(rel);
    assert!(!lane.join(rel).exists(), "a stray copy in a department that reads the base pack");
    assert_eq!(rc, 1, "and that is said");
}

/// The approved bytes, or none: a repair of one file is no way round the approval. The door serves the system's own files.
#[test]
fn a6682_heal_brings_a_lost_approved_file_back_as_approved() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("healed", &[]);
    let (pack, rel) = (base.join("pack"), "directives/RADIO_CONTRACT.md");
    let approved = format!("{}{OWN}", fs::read_to_string(pack.join(rel)).unwrap());
    fs::write(pack.join(rel), &approved).unwrap();
    fs::write(pack.join(".pack-version"), env!("CARGO_PKG_VERSION")).unwrap();
    cys::living_rules::activation::after_install(&pack, env!("CARGO_PKG_VERSION"));
    let record: serde_json::Value = serde_json::from_str(&fs::read_to_string(pack.join(cys::living_rules::APPROVED)).unwrap()).unwrap();
    assert_eq!(record["files"][rel], cys::pack::content_hash_pub(&approved), "premise: approved with the user's line");
    fs::remove_file(pack.join(rel)).unwrap();
    let rc = run_pack_heal_missing_only_with(rel, &cys::pack::UpdateSources::none());
    assert_eq!((rc, fs::read_to_string(pack.join(rel)).unwrap() == approved), (0, true), "not the approved bytes");
}

/// Addition 18, 2 (codex round 2, finding 2): the approved text is nowhere. Plain pack-heal says so and writes nothing, with the
/// question (here nobody answers it) and without.
#[test]
fn a6682_plain_heal_puts_no_shipped_text_in_the_place_of_a_lost_approved_one() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("nowhere", &[]);
    let (pack, rel) = (base.join("pack"), "directives/RADIO_CONTRACT.md");
    let approved = format!("{}{OWN}", fs::read_to_string(pack.join(rel)).unwrap());
    fs::write(pack.join(rel), &approved).unwrap();
    fs::write(pack.join(".pack-version"), env!("CARGO_PKG_VERSION")).unwrap();
    cys::living_rules::activation::after_install(&pack, env!("CARGO_PKG_VERSION"));
    let mut open = vec![pack.clone()];
    let mut lost = 0;
    while let Some(dir) = open.pop() {
        for path in fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if path.is_dir() {
                open.push(path);
            } else if fs::read(&path).unwrap() == approved.as_bytes() {
                fs::remove_file(&path).unwrap();
                lost += 1;
            }
        }
    }
    assert!(lost > 1, "premise: the file and its copy in the archive ({lost})");
    assert!(cys::living_rules::text_to_bring_back(&pack, rel).is_err(), "premise: approved, and its bytes are nowhere");
    let ledger = || fs::read(pack.join(".merge-pending.json")).ok();
    let before = ledger();
    for yes in [true, false] {
        assert_eq!(run_pack_heal(rel, yes), 1, "yes={yes}: reported as repaired");
        assert!(!pack.join(rel).exists(), "yes={yes}: a text that nobody approved was written");
        assert!(ledger() == before, "yes={yes}: the ledger says healed");
    }
}

/// Addition 17, 1: what follows is said in the same line, by the number that stands in the pack.
#[test]
fn a6682_a_failed_run_says_that_the_update_goes_on_later() {
    let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (base, _guards) = older("goes-on", &[]);
    let pack = base.join("pack");
    fs::remove_file(pack.join(EDITED[0])).unwrap();
    fs::create_dir(pack.join(EDITED[0])).unwrap();
    let number = fs::read_to_string(pack.join(".pack-version")).unwrap();
    assert_eq!(run_init_pack(false, true, None), 1, "no success");
    assert_eq!(fs::read_to_string(pack.join(".pack-version")).unwrap(), number, "the old number");
    assert_eq!(cys::pack::whole::goes_on(&pack), "업데이트가 아직 끝나지 않았습니다. 다음에 시작할 때 이어서 합니다");
    fs::write(pack.join(".pack-version"), env!("CARGO_PKG_VERSION")).unwrap();
    assert_eq!(cys::pack::whole::goes_on(&pack), "그다음 cys init-pack 을 다시 실행해 주세요", "no update is open");
}
