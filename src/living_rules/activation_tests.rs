//! Real files under an isolated pack. No live daemon or real seat is started.
use super::*;

/// The number of this build: the status looks an attempt up under it, so a fixed one fails with the next release.
const V: &str = env!("CARGO_PKG_VERSION");

fn pack_at(case: &str) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("living-{case}-{}", std::process::id()))
        .join("pack");
    fs::create_dir_all(root.join("directives")).unwrap();
    for &(rel, text) in pack::PACK_ALL.iter().filter(|(p, _)| is_rule(p)) {
        fs::write(root.join(rel), text).unwrap();
    }
    fs::write(root.join(".pack-version"), V).unwrap();
    root
}

fn first_start(root: &Path) {
    activation::after_install(root, V);
}

#[test]
fn first_start_after_install_needs_no_input() {
    let root = pack_at("fresh");
    let before = active(&root).unwrap();
    first_start(&root);
    let (_, _, r) = current(&root).expect("no automatic activation at first start");
    assert_eq!(restore_source(&root, &r.previous.unwrap()).unwrap(), before);
    let files = for_delivery(&root).unwrap();
    for role in ["worker", "master", "cso", "reviewer", "overseer"] {
        let n = deliver::start_text(&files, role, "base")
            .unwrap()
            .chars()
            .count();
        println!("fresh {role} {n} characters");
        assert!(n <= deliver::START_MAX);
    }
    let first = read(&root, APPROVED).unwrap();
    first_start(&root);
    assert_eq!(read(&root, APPROVED).unwrap(), first);
}

#[test]
fn upgrade_keeps_unknown_user_words_and_archives_old_bytes() {
    let root = pack_at("upgrade");
    let old = std::env::var_os("RULE_TEST_OLD_PACK").map(PathBuf::from);
    if let Some(old) = old {
        for (p, _) in active(&old).unwrap() {
            fs::copy(old.join(&p), root.join(&p)).unwrap();
        }
    }
    let own = "개인 문장".repeat(4000);
    assert_eq!(own.chars().count(), 20_000);
    let body = format!("{}\n{}\r\n", read(&root, "soul.md").unwrap(), own);
    fs::write(root.join("soul.md"), body.as_bytes()).unwrap();
    let before = active(&root).unwrap();
    first_start(&root);
    let (_, _, r) = current(&root).expect("no activation on upgrade");
    assert_eq!(restore_source(&root, &r.previous.unwrap()).unwrap(), before);
    let files = for_delivery(&root).unwrap();
    for role in ["worker", "master", "cso", "reviewer", "overseer"] {
        let start = deliver::start_text(&files, role, "base").unwrap();
        println!("upgrade {role} {} characters", start.chars().count());
        assert!(start.contains(&own));
    }
    assert!(r
        .personal
        .values()
        .any(|p| p.digest == pack::content_hash_pub(&own)));
}

#[test]
fn fault_preserves_old_files_and_stops_on_second_failure() {
    let root = pack_at("fault");
    fs::write(root.join("directives/WORKER_DIRECTIVE.md"), "").unwrap();
    let before = active(&root).unwrap();
    for _ in 0..3 {
        first_start(&root);
    }
    assert!(!root.join(APPROVED).exists());
    assert_eq!(active(&root).unwrap(), before);
    let row = read(&root, "round/_archive/rules-activation.json").expect("no failure ledger");
    assert!(row.contains("\"attempts\":2"));
}

#[test]
fn off_before_upgrade_blocks_every_rule_write() {
    let root = pack_at("off");
    fs::write(root.join(".living-rules"), "off\n").unwrap();
    let before = active(&root).unwrap();
    stage_defaults(
        &root,
        pack::PackScope::Base,
        V,
        &[("soul.md", "different")],
    )
    .unwrap();
    first_start(&root);
    assert_eq!(active(&root).unwrap(), before);
    assert!(!root.join(APPROVED).exists());
    assert!(!root.join(format!("round/_incoming/rules-{V}.json")).exists());
    assert_eq!(read(&root, ".living-rules").unwrap(), "off\n");
}

#[test]
fn damaged_setting_is_off_with_a_ledger_entry() {
    let root = pack_at("bad-setting");
    fs::write(root.join(".living-rules"), b"o\xffn").unwrap();
    let before = active(&root).unwrap();
    first_start(&root);
    assert_eq!(active(&root).unwrap(), before);
    assert!(!root.join(APPROVED).exists());
    assert!(read(&root, "round/_archive/rules-activation.json")
        .unwrap()
        .contains("invalid-setting"));
}

#[test]
fn pack_switch_precedes_machine_and_new_lanes_follow_machine() {
    let root = pack_at("machine");
    let dir = root.parent().unwrap();
    let new_lane = root.with_file_name("pack-dept-next");
    fs::create_dir_all(&new_lane).unwrap();
    let machine = dir.join("living-rules");
    let local = root.join(".living-rules");
    let on = |p: &Path| matches!(activation::settings_at(p, dir), Ok(true));
    assert!(on(&root));
    fs::write(&machine, "off").unwrap();
    assert!(!on(&root));
    fs::write(&local, "on").unwrap();
    assert!(on(&root));
    assert!(!on(&new_lane));
    fs::write(&machine, "damaged").unwrap();
    assert!(on(&root));
    assert!(!on(&new_lane));
    fs::write(&machine, "on").unwrap();
    fs::write(&local, "damaged").unwrap();
    assert!(!on(&root));
    assert!(on(&new_lane));
}
#[test]
fn department_uses_local_until_shared_is_on() {
    let base = pack_at("base");
    let lane = pack_at("lane");
    let dept = base.with_file_name("pack-dept-test");
    fs::rename(&lane, &dept).unwrap();
    fs::write(base.join(".living-rules"), "off").unwrap();
    let before = active(&base).unwrap();
    first_start(&dept);
    assert!(for_delivery(&dept).is_ok());
    assert_eq!(active(&base).unwrap(), before);
    fs::write(base.join(".living-rules"), "on").unwrap();
    first_start(&base);
    first_start(&dept);
    assert_eq!(shared_root(&dept), base);
    assert!(dept.join("round/_archive").is_dir());
    fs::write(dept.join(".living-rules"), "off").unwrap();
    assert_eq!(shared_root(&dept), dept);
    assert!(for_delivery(&dept).is_err());
}
#[test]
fn corrupt_set_uses_verified_copy_then_shipped() {
    let root = pack_at("damage");
    first_start(&root);
    let original = active(&root).unwrap();
    fs::write(root.join("soul.md"), "damaged").unwrap();
    assert_eq!(for_delivery(&root).unwrap()["soul.md"], original["soul.md"]);
    fs::remove_file(root.join("soul.md")).unwrap();
    fs::write(root.join(APPROVED), "broken").unwrap();
    assert_eq!(for_delivery(&root).unwrap()["soul.md"], original["soul.md"]);
    for d in fs::read_dir(root.join("round/_archive")).unwrap().flatten() {
        if d.path().join("soul.md").exists() {
            fs::write(d.path().join("soul.md"), "broken").unwrap();
        }
    }
    assert_eq!(for_delivery(&root).unwrap()["soul.md"], original["soul.md"]);
}

#[test]
fn local_undo_turns_only_that_department_off() {
    let base = pack_at("undo-base");
    let lane = pack_at("undo-lane");
    let dept = base.with_file_name("pack-dept-alone");
    fs::rename(&lane, &dept).unwrap();
    fs::write(base.join(".living-rules"), "off").unwrap();
    fs::write(dept.join(".living-rules"), "on").unwrap();
    let before = active(&base).unwrap();
    let other = base.with_file_name("pack-dept-other");
    fs::rename(pack_at("undo-other"), &other).unwrap();
    let sibling = active(&other).unwrap();
    let ours = format!("local words\r\n{}", read(&dept, "soul.md").unwrap());
    fs::write(dept.join("soul.md"), ours).unwrap();
    let old = active(&dept).unwrap();
    first_start(&dept);
    assert!(for_delivery(&dept).is_ok());
    undo(&dept).unwrap();
    assert_eq!(active(&dept).unwrap(), old);
    assert!(!activation::enabled(&dept));
    assert_eq!(active(&base).unwrap(), before);
    assert_eq!(active(&other).unwrap(), sibling);
}

#[test]
fn local_record_must_contain_the_whole_start() {
    let root = pack_at("proof");
    let lane = root.with_file_name("pack-dept-proof");
    fs::rename(&root, &lane).unwrap();
    first_start(&lane);
    let files = for_delivery(&lane).unwrap();
    let report = lane.join("record.fixture");
    let write = |body: &[String]| {
        fs::write(
            &report,
            serde_json::json!({"type":"user","message":{"content":body}}).to_string(),
        )
        .unwrap()
    };
    let check = || deliver::prove(&report, &files, "worker", "department");
    let text = deliver::start_text(&files, "worker", "department").unwrap();
    let parts = deliver::parts("worker", &text);
    write(&parts[1..]);
    assert!(check().is_err());
    write(&parts);
    check().unwrap();
}

#[test]
fn update_keeps_existing_approved_source_and_queues_new_defaults() {
    let root = pack_at("already-approved");
    let mut files = active(&root).unwrap();
    files
        .get_mut("soul.md")
        .unwrap()
        .push_str("\nA local instruction.\n");
    fs::write(root.join("soul.md"), &files["soul.md"]).unwrap();
    let proof = serde_json::json!({"v":1,"version":"prior","approved_at":1,"files":sums(&files)})
        .to_string();
    fs::write(root.join(APPROVED), &proof).unwrap();
    stage_defaults(
        &root,
        pack::PackScope::Base,
        V,
        &[("soul.md", "next")],
    )
    .unwrap();
    first_start(&root);
    assert_eq!(read(&root, APPROVED).unwrap(), proof);
    assert_eq!(for_delivery(&root).unwrap(), files);
    assert_eq!(incoming(&root, V).unwrap()["soul.md"], "next");
    fs::write(root.join("soul.md"), "damaged").unwrap();
    assert_eq!(
        for_delivery(&root).unwrap()["soul.md"],
        files["soul.md"],
        "missing local snapshot"
    );
}

#[test]
fn first_hook_waits_for_stock_activation_only() {
    let root = pack_at("first-hook");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            first_start(&root);
        });
        let clock = std::time::Instant::now();
        activation::first_seat(&root);
        assert!(for_delivery(&root).is_ok());
        println!("stock first seat {} ms", clock.elapsed().as_millis());
    });
}

fn off_case(tag: &str, renew: bool, word: bool) {
    let base = pack_at(tag);
    fs::write(base.join(".living-rules"), "off").unwrap();
    let lane = base.with_file_name("pack-dept-example");
    fs::rename(pack_at(&format!("{tag}-local")), &lane).unwrap();
    let original = active(&base).unwrap();
    fs::write(
        lane.join("soul.md"),
        format!("Local first\r\n{}", original["soul.md"]),
    )
    .unwrap();
    let old = active(&lane).unwrap();
    first_start(&lane);
    let mut files = active(&lane).unwrap();
    if renew {
        let prior = files.clone();
        files
            .get_mut("soul.md")
            .unwrap()
            .push_str("\nLater default\n");
        transition(&lane, &prior, &files, "test renewal", |_, _, _| Ok(())).unwrap();
    }
    if word {
        let (_, _, r) = current(&lane).unwrap();
        let mut changed = files.clone();
        changed
            .get_mut("soul.md")
            .unwrap()
            .push_str("Personal line\n");
        commit_version(
            &lane,
            &files,
            &changed,
            "test personal word",
            |_, _, _| Ok(()),
            Some(Revision {
                base: &r.version,
                key: "personal",
                personal: Personal {
                    file: "soul.md".into(),
                    digest: pack::content_hash_pub("Personal line"),
                    order: "test".into(),
                },
            }),
        )
        .unwrap();
    }
    activation::set(&lane, false, false).unwrap();
    assert!(!activation::enabled(&lane));
    let restored = active(&lane).unwrap();
    if word {
        assert!(restored["soul.md"].contains("Personal line"));
        assert!(!restored["soul.md"].contains("Later default"));
    } else {
        assert!(
            sums(&old) == sums(&restored),
            "did not restore first archive"
        );
    }
    assert_eq!(active(&base).unwrap(), original);
}
#[test]
fn local_off_first() {
    off_case("off-first", false, false)
}
#[test]
fn local_off_after_renewal() {
    off_case("off-renew", true, false)
}
#[test]
fn local_off_after_owner_line() {
    off_case("off-own", true, true)
}

/// One word of his, changed between two switches: the later one counts on every way back, and no `off` is refused over the earlier one.
#[test]
fn local_off_carries_the_later_of_two_words_under_one_key() {
    let root = pack_at("one-key");
    first_start(&root);
    let say = |words: &str, earlier: &str| {
        let (files, _, r) = current(&root).unwrap();
        let mut changed = files.clone();
        let soul = changed.get_mut("soul.md").unwrap();
        *soul = if earlier.is_empty() { format!("{}\n{words}\n", soul.trim_end()) } else { soul.replace(earlier, words) };
        let personal = Personal { file: "soul.md".into(), digest: pack::content_hash_pub(words), order: "test".into() };
        let revision = Revision { base: &r.version, key: "personal", personal };
        commit_version(&root, &files, &changed, "test personal word", |_, _, _| Ok(()), Some(revision)).unwrap();
    };
    let stands = |at: &str| {
        let soul = active(&root).unwrap()["soul.md"].clone();
        let times = |word: &str| soul.lines().filter(|l| *l == word).count();
        assert_eq!((times("His first word"), times("His later word")), (0, 1), "{at}");
    };
    say("His first word", "");
    activation::set(&root, false, false).unwrap();
    activation::set(&root, false, true).unwrap();
    say("His later word", "His first word");
    for round in ["first", "second"] {
        activation::set(&root, false, false).unwrap();
        stands(&format!("{round} off"));
        activation::set(&root, false, true).unwrap();
        stands(&format!("{round} on"));
    }
    undo(&root).unwrap();
    stands("undo right after an on");
}

#[test]
fn untouched_prior_release_matches_only_by_whole_set() {
    let Some(old) = std::env::var_os("RULE_TEST_OLD_PACK").map(PathBuf::from) else {
        let mut files = activation::shipped();
        assert!(activation::stock(&files));
        files.get_mut("soul.md").unwrap().push('x');
        assert!(!activation::stock(&files));
        return;
    };
    let files = active(&old).unwrap();
    assert!(activation::stock(&files));
    let root = pack_at("plain-old");
    for (path, text) in &files {
        fs::write(root.join(path), text).unwrap();
    }
    let t = std::time::Instant::now();
    first_start(&root);
    println!("prior stock activation {} ms", t.elapsed().as_millis());
    assert_eq!(for_delivery(&root).unwrap(), activation::shipped());
    assert_eq!(
        restore_source(&root, &current(&root).unwrap().2.previous.unwrap()).unwrap(),
        files
    );
}

/// Switched off, a new department reads the base's whole set and gets no copy (row 76, F1). Where no base is there to read, it is
/// filled as ever.
#[test]
fn regression_off_fresh_department_reads_the_base_and_without_one_is_seeded() {
    let root = pack_at("hold");
    let beside = root.with_file_name(".pack-staging-init-test");
    let stage = root.join("no-base-here/.pack-staging-init-test");
    for stage in [&beside, &stage] {
        fs::create_dir_all(stage.join("directives")).unwrap();
        fs::write(stage.join(".living-rules"), "off").unwrap();
    }
    for (rel, _) in activation::shipped() {
        assert!(preserve(&beside, pack::PackScope::Dept, &rel), "{rel}: a copy beside the base's own");
    }
    for (rel, text) in activation::shipped() {
        assert!(
            !preserve(&stage, pack::PackScope::Dept, &rel),
            "missing {rel} never seeded"
        );
        fs::write(stage.join(&rel), text).unwrap();
        assert!(preserve(&stage, pack::PackScope::Dept, &rel));
    }
    assert_eq!(active(&stage).unwrap(), activation::shipped());
}

#[test]
fn regression_restore_previous_release_via_off_and_undo() {
    for cmd in ["undo", "off"] {
        let root = pack_at(&format!("prior-{cmd}"));
        if let Some(old) = std::env::var_os("RULE_TEST_OLD_PACK").map(PathBuf::from) {
            for (file, text) in active(&old).unwrap() {
                fs::write(root.join(file), text).unwrap();
            }
        } else {
            fs::write(root.join("soul.md"), "Earlier text\n").unwrap();
        }
        let old = active(&root).unwrap();
        first_start(&root);
        assert!(for_delivery(&root).is_ok());
        if cmd == "undo" {
            undo(&root).unwrap();
        } else {
            activation::set(&root, false, false).unwrap();
        }
        assert!(!activation::enabled(&root));
        assert!(sums(&active(&root).unwrap()) == sums(&old));
        println!("{cmd} restored original hashes");
    }
}

/// An editor on Windows saved the soul file with its own line ends: only the line he wrote is his, and it keeps its end.
#[test]
fn a_rule_file_with_windows_line_ends_has_no_personal_lines() {
    let root = pack_at("windows-line-ends");
    let own = "An own line, written on Windows.\r\n";
    let body = read(&root, "soul.md").unwrap().replace('\n', "\r\n") + own;
    fs::write(root.join("soul.md"), &body).unwrap();
    first_start(&root);
    let (files, _, list) = current(&root).expect("not switched on");
    assert_eq!(list.personal.len(), 1, "the product's own lines count as his");
    assert!(files["soul.md"] == format!("{}{own}", activation::shipped()["soul.md"]), "the old rules stand below the new ones");
    assert_eq!(personal_lines(&files)["soul.md"], own);
    assert!(restore_source(&root, &list.previous.unwrap()).unwrap()["soul.md"] == body, "his file is not kept as he left it");
    // saved again with other line ends while the rules are on: nothing new waits
    fs::write(root.join("soul.md"), files["soul.md"].replace("\r\n", "\n").replace('\n', "\r\n")).unwrap();
    assert_eq!(activation::waiting(&root, false), Vec::<String>::new());
}

fn prior_set() -> Files {
    if let Some(source) = std::env::var_os("RULE_TEST_OLD_PACK") {
        let files = active(Path::new(&source)).unwrap();
        assert!(activation::stock(&files));
        files
    } else {
        let mut f = activation::shipped();
        f.insert("soul.md".into(), "Earlier text\n".into());
        f
    }
}
#[test]
fn actfix_first_seed_and_held_upgrade() {
    let old = prior_set();
    for scope in [pack::PackScope::Base, pack::PackScope::Dept] {
        let base = pack_at(if scope == pack::PackScope::Base {
            "seed-base"
        } else {
            "seed-dept"
        });
        let root = base.with_file_name(".pack-staging-init-held");
        fs::create_dir_all(root.join("directives")).unwrap();
        fs::write(root.join(".living-rules"), "off").unwrap();
        // a new department whose switch is off reads the base: nothing is seeded there (row 76, F1)
        for (p, s) in &old {
            assert_eq!(preserve(&root, scope, p), scope == pack::PackScope::Dept, "{p}");
            fs::write(root.join(p), s).unwrap();
        }
        fs::write(root.join(".pack-version"), "0.15.5").unwrap();
        for p in old.keys() {
            assert!(preserve(&root, scope, p));
        }
        stage_defaults(&root, scope, V, pack::PACK_ALL).unwrap();
        first_start(&root);
        assert_eq!(sums(&active(&root).unwrap()), sums(&old));
        assert!(!root.join(APPROVED).exists());
    }
}
#[test]
fn actfix_prefix_alone_never_authorizes_restoration() {
    let root = pack_at("prefix");
    let old = prior_set();
    for (p, s) in &old {
        fs::write(root.join(p), s).unwrap();
    }
    let fixture: Guard = |_, _, _| Ok(());
    activate_checked(&root, "old-label", &old, fixture).unwrap();
    let mut next = old.clone();
    next.get_mut("soul.md")
        .unwrap()
        .push_str("\nA different version.\n");
    transition(&root, &old, &next, "ordinary version", fixture).unwrap();
    let raw = read(&root, APPROVED).unwrap();
    assert!(undo(&root).is_err(), "label alone triggered off");
    assert_eq!(raw, read(&root, APPROVED).unwrap());
    assert!(activation::enabled(&root));
}
#[test]
fn actfix_changed_original_refuses_both_restores() {
    let root = pack_at("old-damage");
    let old = prior_set();
    for (p, s) in &old {
        fs::write(root.join(p), s).unwrap();
    }
    first_start(&root);
    let (files, raw, proof) = current(&root).unwrap();
    let mut bytes = old["soul.md"].as_bytes().to_vec();
    bytes[0] ^= 1;
    fs::write(
        root.join(archive_path(&proof.previous.unwrap().version).unwrap())
            .join("soul.md"),
        bytes,
    )
    .unwrap();
    assert!(undo(&root).is_err());
    assert!(activation::set(&root, false, false).is_err());
    assert!(activation::enabled(&root));
    assert_eq!(raw, read(&root, APPROVED).unwrap());
    assert_eq!(sums(&files), sums(&active(&root).unwrap()));
}

#[test]
fn old_label_compatibility() {
    for case in ["changed", "off", "undo"] {
        let root = pack_at(&format!("compat-{case}"));
        for (file, text) in prior_set() {
            fs::write(root.join(file), text).unwrap();
        }
        first_start(&root);
        let (files, raw, proof) = current(&root).unwrap();
        let file = root
            .join(archive_path(&proof.version).unwrap())
            .join(APPROVED);
        let mut row: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        row["future_field"] = serde_json::json!(true);
        if case == "changed" {
            row["files"]["soul.md"] = serde_json::json!("wrong");
        }
        fs::write(file, serde_json::to_vec_pretty(&row).unwrap()).unwrap();
        if case == "changed" {
            assert!(activation::set(&root, false, false).is_err());
            assert!(undo(&root).is_err());
            assert_eq!(read(&root, APPROVED).unwrap(), raw);
            assert_eq!(active(&root).unwrap(), files);
            assert!(activation::enabled(&root));
            continue;
        }
        if case == "off" {
            activation::set(&root, false, false).unwrap()
        } else {
            undo(&root).unwrap()
        }
        assert_eq!(sums(&active(&root).unwrap()), sums(&prior_set()));
        assert!(!activation::enabled(&root));
    }
}

// Compare files from the approved layout, not a chosen phrase or length.
fn expect_layout(root: &Path) {
    let files = for_delivery(root).expect("first seat got no active set");
    for line in include_str!("defaults.sha256").lines() {
        let (want, path) = line.split_once("  ").unwrap();
        assert_eq!(
            pack::content_hash_pub(&files[path]),
            want,
            "first seat {path}"
        );
        assert_eq!(read(root, path).unwrap(), files[path]);
    }
    assert!(
        personal_lines(&files).is_empty(),
        "a release line was classified as the user's"
    );
    assert!(!activation::check(root, &files).unwrap());
}
#[test]
fn neutral_first_fresh_seat() {
    first_during_activation("neutral-fresh", false);
}
#[test]
fn neutral_first_prior_release_seat() {
    first_during_activation("neutral-prior", true);
}
fn first_during_activation(case: &str, prior: bool) {
    let root = pack_at(case);
    if prior {
        let prior = if std::env::var_os("RULE_TEST_OLD_PACK").is_some() {
            prior_set()
        } else {
            let mut prior = release::original();
            let text = prior.get_mut("directives/CEO_TEMPLATE.md").unwrap();
            // Only this one line differs in the prior release. The entire
            // reconstructed pack must match its independently recorded sum.
            *text = text
                .split_inclusive('\n')
                .enumerate()
                .map(|(i, l)| {
                    if i == 81 {
                        include_str!("prior-ceo-line.txt")
                    } else {
                        l
                    }
                })
                .collect();
            prior
        };
        assert!(activation::stock(&prior));
        for (rel, text) in prior {
            fs::write(root.join(rel), text).unwrap();
        }
    }
    let old = active(&root).unwrap();
    std::thread::scope(|group| {
        group.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(25));
            first_start(&root);
        });
        activation::first_seat(&root);
        expect_layout(&root);
    });
    assert_eq!(
        restore_source(&root, &current(&root).unwrap().2.previous.unwrap()).unwrap(),
        old
    );
}

const CEO: &str = "directives/CEO_TEMPLATE.md";
const MASTER: &str = pack::MASTER_DIRECTIVE_REL;
fn promote_fixture(root: &Path) {
    let master = read(root, MASTER).unwrap();
    fs::write(root.join(format!("{MASTER}.pre-ceo")), master).unwrap();
    fs::write(root.join(MASTER), read(root, CEO).unwrap()).unwrap();
}

#[test]
fn ceoform_fresh_promote_then_demote() {
    let root = pack_at("first-dept");
    first_start(&root);
    let plain = active(&root).unwrap();
    let (header, body) = plain[CEO]
        .split_once(pack::CEO_SEPARATOR)
        .expect("no exact separator");
    assert_eq!(body, plain[MASTER]);
    for pin in ["master of master", "단일소유 강제", "exit 7"] {
        assert!(header.contains(pin))
    }
    promote_fixture(&root);
    assert_eq!(crate::rules_approved::check(&root).state, "approved");
    assert_eq!(&for_delivery(&root).unwrap()[MASTER], &plain[CEO]);
    let dept = root.with_file_name("pack-dept-check");
    assert_eq!(&for_delivery(&dept).unwrap()[MASTER], body);
    fs::write(root.join(MASTER), body).unwrap();
    assert_eq!(crate::rules_approved::check(&root).state, "approved");
    assert_eq!(for_delivery(&root).unwrap()[MASTER], body);
}

/// CEO row 76, F7. The list was approved in one form of the master directive, the base has the other one since.
fn lost_master_back(root: &Path) -> String {
    fs::remove_file(root.join(MASTER)).unwrap();
    let back = lost_text(root, pack::PackScope::Base, MASTER).expect("no approved text for the lost master");
    fs::write(root.join(MASTER), &back).unwrap();
    back
}

#[test]
fn ceoform_a_lost_master_comes_back_with_its_head_once_there_are_departments() {
    let root = pack_at("lost-promoted");
    first_start(&root);
    promote_fixture(&root);
    let whole = read(&root, MASTER).unwrap();
    assert!(lost_master_back(&root) == whole, "the master directive came back without the CEO head");
    let dept = root.with_file_name("pack-dept-check");
    for_delivery(&dept).expect("a department gets no rules from this base any more");
    assert_eq!(crate::rules_approved::check(&root).state, "approved");
}

#[test]
fn ceoform_a_lost_master_comes_back_without_the_head_once_the_departments_are_gone() {
    let root = pack_at("lost-demoted");
    promote_fixture(&root);
    first_start(&root);
    let whole = read(&root, MASTER).unwrap();
    let (_, body) = whole.split_once(pack::CEO_SEPARATOR).expect("premise: approved with the CEO head");
    fs::write(root.join(MASTER), body).unwrap();
    fs::rename(root.join(format!("{MASTER}.pre-ceo")), root.join("kept-pre-ceo")).unwrap();
    assert_eq!(crate::rules_approved::check(&root).state, "approved", "premise");
    assert!(lost_master_back(&root) == body, "the master directive came back with the CEO head");
}

/// 0156-CEOHEAD (gemini, GAP1 S1). In the CEO's pack somebody edits the master file without the user's word, and the line that parts the
/// CEO's head from the master text is gone or changed. `.pre-ceo` still says whose pack it is.
fn ceohead_parted_by(case: &str, instead: &str) -> PathBuf {
    let root = pack_at(case);
    first_start(&root);
    promote_fixture(&root);
    let whole = read(&root, MASTER).unwrap();
    assert_eq!(whole.matches(pack::CEO_SEPARATOR).count(), 1, "premise");
    fs::write(root.join(MASTER), whole.replacen(pack::CEO_SEPARATOR, instead, 1)).unwrap();
    root
}

#[test]
fn ceohead_every_seat_keeps_the_approved_text_when_the_line_is_gone() {
    for (n, instead) in ["\n", "\n---\n\n# [본문]\n\n"].into_iter().enumerate() {
        let root = ceohead_parted_by(&format!("ceohead-seats-{n}"), instead);
        let whole = read(&root, CEO).unwrap();
        assert!(for_delivery(&root).unwrap()[MASTER] == whole, "the CEO seat lost its head ({instead:?})");
        let dept = root.with_file_name("pack-dept-check");
        let there = for_delivery(&dept).expect("a department gets no rules from this base any more");
        assert!(whole.ends_with(&there[MASTER]) && !there[MASTER].contains(pack::CEO_SEPARATOR), "a department got another text");
    }
}

#[test]
fn ceohead_the_user_is_asked_about_the_line_and_not_about_the_head() {
    let root = ceohead_parted_by("ceohead-asked", "\n");
    let asked = crate::rules_approved::check(&root).waiting;
    assert_eq!(asked.iter().map(|c| c.file.as_str()).collect::<Vec<_>>(), [MASTER]);
    let line = pack::CEO_SEPARATOR.lines().find(|l| l.starts_with('#')).unwrap();
    assert!(asked[0].gone.iter().any(|l| l == line), "the lost line is not shown: {:?}", asked[0].gone);
    assert!(asked[0].new.is_empty(), "{} lines of the head are shown as new", asked[0].new.len());
}

/// Else his yes to this file would take the head in as a text of his own, and the CEO seat would get it twice.
#[test]
fn ceohead_his_word_does_not_take_the_head_into_the_master_text() {
    let root = ceohead_parted_by("ceohead-word", "\n");
    let list = read(&root, APPROVED).unwrap();
    let origin = own::Origin { token_sha256: String::new(), prompt_digest: String::new(), seat: 0, at: 0, by: "test".into() };
    let word = own::Word { file: MASTER.into(), text_sha256: pack::content_hash_pub(&read(&root, MASTER).unwrap()), origin };
    let why = own::take_in(&root, &[word], &|| Ok(())).expect_err("the head was taken in as his text");
    assert!(why.contains(CEO), "he is not told where the head comes from: {why}");
    assert_eq!(read(&root, APPROVED).unwrap(), list);
}

#[test]
fn ceoform_a_rule_can_still_be_changed_after_the_first_department() {
    let root = pack_at("change-promoted");
    first_start(&root);
    promote_fixture(&root);
    let before = active(&root).unwrap();
    let mut after = before.clone();
    after.get_mut("directives/WORKER_DIRECTIVE.md").unwrap().push_str("\nA line of the user.\n");
    publish(&root, &before, &after, "a change after the first department").expect("the change was refused");
    assert_eq!(active(&root).unwrap(), after);
}

#[test]
fn ceoform_the_switch_still_goes_off_after_the_first_department() {
    let root = pack_at("off-promoted");
    first_start(&root);
    promote_fixture(&root);
    activation::set(&root, false, false).expect("off was refused");
    let now = read(&root, MASTER).unwrap();
    assert!(now.contains(pack::CEO_SEPARATOR), "a base with departments lost the CEO head with the switch");
    let dept = root.with_file_name("pack-dept-check");
    for_delivery(&dept).expect("a department gets no rules from this base any more");
}

#[test]
fn ceoform_a_line_that_waits_in_the_base_does_not_cut_off_the_departments() {
    let root = pack_at("waiting-promoted");
    first_start(&root);
    promote_fixture(&root);
    let dept = root.with_file_name("pack-dept-check");
    let (ceo, there) = (for_delivery(&root).unwrap(), for_delivery(&dept).expect("premise: a department reads the base"));
    let soul = read(&root, "soul.md").unwrap();
    fs::write(root.join("soul.md"), format!("{soul}\nA line that nobody has approved.\n")).unwrap();
    let now = for_delivery(&dept).expect("a department gets no rules while a line waits in the base");
    assert!(now == there, "a department gets other rules than the approved ones");
    assert!(for_delivery(&root).unwrap() == ceo, "the first seat lost the CEO head while a line waits");
}

#[test]
fn ceoform_promoted_upgrade_and_off() {
    let root = pack_at("prior-ceo");
    let mut files = release::original();
    if let Some(path) = std::env::var_os("RULE_TEST_OLD_PACK") {
        files = active(Path::new(&path)).unwrap();
    }
    for (p, s) in &files {
        fs::write(root.join(p), s).unwrap();
    }
    promote_fixture(&root);
    let old = active(&root).unwrap();
    assert!(
        activation::stock(&old),
        "promoted prior install classified as edited"
    );
    first_start(&root);
    let new = release::defaults();
    assert_eq!(for_delivery(&root).unwrap()[MASTER], new[CEO]);
    let dept = root.with_file_name("pack-dept-example");
    assert_eq!(for_delivery(&dept).unwrap()[MASTER], new[MASTER]);
    for (lane, pack) in [("base", &root), ("department", &dept)] {
        let view = for_delivery(pack).unwrap();
        let sections = deliver::cut(&view, "master", lane, &personal_lines(&view)).unwrap();
        let text = sections.start
            + &sections
                .sheets
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>();
        let expected = new[MASTER]
            .split(&format!("<!-- lane: {lane} -->\n"))
            .nth(1)
            .unwrap()
            .split("\n<!-- /lane -->")
            .next()
            .unwrap();
        assert_eq!(text.matches(expected).count(), 1);
        assert_eq!(text.matches("■ ROLE CARD").count(), 1);
    }
    assert_eq!(crate::rules_approved::check(&root).state, "approved");
    activation::set(&root, false, false).unwrap();
    assert_eq!(sums(&active(&root).unwrap()), sums(&old));
    assert_ne!(crate::rules_approved::check(&root).state, "approved");
}

#[test]
fn ceoform_guard_rejects_changed_permanent_line_even_if_receipt_matches() {
    let root = pack_at("seal");
    first_start(&root);
    let (mut files, _, mut proof) = current(&root).unwrap();
    let path = "directives/ABSOLUTE_RULES.md";
    let text = files.get_mut(path).unwrap();
    let raw = permanent::required("base", "worker")
        .unwrap()
        .into_iter()
        .map(|(_, s)| s)
        .find(|s| text.contains(s))
        .unwrap();
    *text = text.replace(
        &raw,
        &format!("X{}", &raw[raw.chars().next().unwrap().len_utf8()..]),
    );
    fs::write(root.join(path), text).unwrap();
    proof.files = sums(&files);
    fs::write(root.join(APPROVED), serde_json::to_vec(&proof).unwrap()).unwrap();
    assert_eq!(crate::rules_approved::check(&root).state, "differs");
}

/// 0156-ADDRESS: the word he chose for the address, in the field of the new sheet.
#[path = "address_tests.rs"]
mod address_tests;

/// A7372-1, R7: the unfinished publication (RED, NOT RUN).
#[path = "own_tests.rs"]
mod own_tests;

/// 0156-OLDLINES: old lines of ours at the switch-over, and what the status says before it.
#[path = "older_tests.rs"]
mod older_tests;

/// 0156-CRLFMARK: the mark in a sheet that was saved on Windows.
#[path = "crlf_tests.rs"]
mod crlf_tests;
