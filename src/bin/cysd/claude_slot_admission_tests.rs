// Tests for the daemon's governed prepare request. No pane or vendor process is
// needed: even the accepted case stops at the reservation.
#[cfg(unix)]
mod a4094_admission {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    fn identity(path: &Path) -> Value {
        let path = fs::canonicalize(path).unwrap();
        let metadata = fs::metadata(&path).unwrap();
        json!({
            "canonical_directory": path.to_str().unwrap(),
            "directory_fingerprint": {"unix": {"dev": metadata.dev(), "ino": metadata.ino()}},
        })
    }

    fn fixture_slot(runtime: &Path, cwd: &Path) -> Value {
        let runtime = identity(runtime);
        json!({
            "slot_id": "pilot-1",
            "canonical_directory": runtime["canonical_directory"],
            "directory_fingerprint": runtime["directory_fingerprint"],
            "lease_generation": 2,
            "allowed_roles": ["worker-3"],
            "expected_account": {
                "account_id": "fixture-account", "organization_id": "fixture-org",
                "status_identity": {"email": "fixture@example.invalid", "organization": "Fixture"}
            },
            "account_binding": {
                "enrollment_ref": "fixture-enrollment", "auth_artifact_generation": 3,
                "valid_until_unix_seconds": crate::state::now_epoch() as u64 + 3600
            },
            "trust_prepared": true,
            "trusted_cwd": identity(cwd),
            "trust_policy_fingerprint": {"generation": 1, "sha256": "a".repeat(64)}
        })
    }

    fn fixture_slot_hooks(pack: &Path, runtime: &Path) {
        fs::create_dir_all(pack.join("bin")).unwrap();
        fs::create_dir_all(pack.join("hooks")).unwrap();
        let source = include_str!("../../../cysjavis-pack/bin/javis_preflight.py");
        fs::write(pack.join("bin/javis_preflight.py"), source).unwrap();
        let mut hooks = serde_json::Map::new();
        for hook in cys::repair::boot_critical::governed_slot_hooks(source).unwrap() {
            fs::write(pack.join("hooks").join(&hook.script), "#!/bin/sh\nexit 0\n").unwrap();
            let mut entry = json!({"type":"command", "command":cys::pack::hook_command_for(pack, &hook.script)});
            if let Some(timeout) = hook.timeout {
                entry["timeout"] = json!(timeout);
            }
            hooks
                .entry(hook.event)
                .or_insert(json!([]))
                .as_array_mut()
                .unwrap()
                .push(json!({"matcher":hook.matcher, "hooks":[entry]}));
        }
        assert!(
            hooks.contains_key("PreToolUse")
                && hooks.contains_key("SessionStart")
                && hooks.contains_key("UserPromptSubmit")
        );
        fs::write(
            runtime.join("settings.json"),
            json!({"hooks": hooks}).to_string(),
        )
        .unwrap();
    }

    fn finish_fixture(daemon: &Arc<Daemon>, root: std::path::PathBuf) {
        crate::state::test_stop_daemon(daemon);
        // The recall sender has closed, but SQLite may still be finishing
        // its first WAL open as the recall thread receives that closure.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            match fs::remove_dir_all(&root) {
                Ok(()) => return,
                Err(error)
                    if error.kind() == std::io::ErrorKind::DirectoryNotEmpty
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                Err(error) => panic!("remove A4094 fixture {}: {error}", root.display()),
            }
        }
    }

    fn prepare(daemon: &Arc<Daemon>, args: Value) -> Value {
        let request = Request {
            id: json!(1),
            method: "claude_slot.prepare".into(),
            params: args,
        };
        let Reply::Single(response) = dispatch(daemon, request, Some(std::process::id())) else {
            panic!("prepare must be a single reply");
        };
        response
    }

    #[test]
    fn a4094_non_head_seat_cannot_elevate_by_supplying_the_operator_token() {
        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-seat-caller", r#"{"default":"allow"}"#);
        let pid = std::process::id();
        daemon.roles.lock().unwrap().insert("worker-3".into(), 42);
        daemon.caller_cache.lock().unwrap().insert(
            pid,
            crate::state::CallerCacheEntry {
                sid: Some(42),
                start_time: crate::state::peer_start_time(pid),
                ts: crate::state::now_epoch(),
                gen: daemon.caller_gen.load(Ordering::Relaxed),
            },
        );
        let answer = prepare(
            &daemon,
            json!({
                "slot_id":"pilot-1", "role":"worker-3", "cwd":root, "adapter":"claude",
                "slot_operator_token":daemon.operator_token.as_deref().unwrap(),
            }),
        );
        assert_eq!(answer["error"]["code"], "slot_operator_denied", "{answer}");
        assert!(daemon.surfaces.lock().unwrap().is_empty());
        finish_fixture(&daemon, root);
    }

    #[test]
    fn a4094_missing_slot_hooks_refuse_prepare_without_publishing_or_allocating() {
        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-unprepared-hooks", r#"{"default":"allow"}"#);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let registration = fixture_slot(&root, &root);
        let registry = root.join("claude-slots.v1.json");
        fs::write(
            &registry,
            json!({"schema_version": 1, "lane": "base", "slots": [registration]}).to_string(),
        )
        .unwrap();
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o600)).unwrap();
        let (publications, _) = crate::claude_slot::install_pane_factory_fixture(&daemon);
        let before = daemon.next_id.load(Ordering::SeqCst);
        let answer = prepare(
            &daemon,
            json!({
                "slot_id":"pilot-1", "role":"worker-3", "cwd":fs::canonicalize(&root).unwrap(), "adapter":"claude",
                "slot_operator_token":daemon.operator_token.as_deref().unwrap(),
            }),
        );
        assert_eq!(answer["error"]["code"], "slot_hooks_unprepared", "{answer}");
        assert_eq!(daemon.next_id.load(Ordering::SeqCst), before);
        assert_eq!(publications.load(Ordering::SeqCst), 0);
        assert!(daemon.surfaces.lock().unwrap().is_empty());
        finish_fixture(&daemon, root);
    }

    #[test]
    fn a4094_automatic_recovery_fences_only_governed_and_notifies_once() {
        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-governed-recovery", r#"{"default":"allow"}"#);
        let mut scope = crate::claude_slot::delivery::SurfaceSlot::pending_fixture(42).1;
        scope.lane = "base".into();
        scope.nonce_hash = "5".repeat(64);
        daemon.roles.lock().unwrap().insert("master".into(), 99);
        assert!(!crate::claude_slot::fence_automatic_recovery(&daemon, None));
        assert!(daemon.tombstones.lock().unwrap().is_empty());
        for _ in 0..2 {
            assert!(crate::claude_slot::fence_automatic_recovery(
                &daemon,
                Some(&scope)
            ));
            crate::claude_slot::flush_recovery_notices(&daemon);
        }
        assert!(daemon.tombstones.lock().unwrap().contains(&scope.role));
        let items = daemon.feed_items.lock().unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0]
            .body
            .contains(&format!("relaunch with --claude-slot {}", scope.slot)));
        drop(items);
        finish_fixture(&daemon, root);
    }

    #[test]
    fn a4094_restart_fences_a_slot_with_an_unreadable_receipt_and_preserves_legacy_roster() {
        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-phoenix-recovery", r#"{"default":"allow"}"#);
        let mut scope = crate::claude_slot::delivery::SurfaceSlot::pending_fixture(42).1;
        scope.lane = "base".into();
        scope.nonce_hash = "5".repeat(64);
        let path = root.join("topology.json");
        let entries = json!([
            {"role":"worker-plain", "agent":"claude"},
            {"role":scope.role, "agent":"claude", "claude_slot":scope},
        ]);
        fs::write(
            &path,
            json!({"schema_version": 1, "entries": entries, "tombstones": [], "tombstones_rev": 1})
                .to_string(),
        )
        .unwrap();
        fs::write(
            root.join(format!("claude-slot-launch-{}.json", scope.nonce_hash)),
            "unreadable receipt fixture",
        )
        .unwrap();
        daemon.roles.lock().unwrap().insert("cso".into(), 98);
        crate::claude_slot::fence_startup_recovery(&daemon);
        crate::claude_slot::flush_recovery_notices(&daemon);
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["entries"], entries);
        assert_eq!(saved["tombstones"], json!([scope.role]));
        assert_eq!(daemon.feed_items.lock().unwrap().len(), 1);
        assert_eq!(daemon.feed_items.lock().unwrap()[0].surface_id, Some(98));
        finish_fixture(&daemon, root);
    }

    #[tokio::test]
    async fn a4094_bootstrap_socket_refuses_a_receipt_the_daemon_never_issued() {
        use std::time::Duration;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::UnixStream;

        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-bootstrap-socket", r#"{"default":"allow"}"#);
        let (client, server) = UnixStream::pair().expect("isolated socket pair");
        let peer = crate::peer_pid(&server);
        assert_eq!(peer, Some(std::process::id()));
        let connection = tokio::spawn(crate::handle_connection_capped(
            daemon.clone(),
            Box::new(server) as crate::Stream,
            peer,
            Some(Duration::from_secs(5)),
            Some(Duration::from_secs(5)),
        ));
        async fn call(
            client: &mut BufReader<UnixStream>,
            id: u64,
            boot: u64,
            nonce: &str,
        ) -> Value {
            let request = json!({
                "id": id,
                "method": "claude_slot.bootstrap",
                "params": {
                    "surface_id": 42,
                    "boot_generation": boot,
                    "reservation": "fixture-issued-reservation",
                    "boot_nonce": nonce
                }
            });
            client
                .get_mut()
                .write_all(format!("{request}\n").as_bytes())
                .await
                .unwrap();
            let mut reply = String::new();
            tokio::time::timeout(Duration::from_secs(5), client.read_line(&mut reply))
                .await
                .expect("fixture reply deadline")
                .unwrap();
            serde_json::from_str(&reply).unwrap()
        }

        let mut client = BufReader::new(client);
        let unissued = call(&mut client, 1, 7, "fixture-issued-nonce").await;
        crate::claude_slot::publish_bootstrap_fixture(
            &daemon,
            fixture_slot(&root, &root),
            std::process::id(),
        );
        let bad_nonce = call(&mut client, 2, 7, "wrong-echo").await;
        let bad_boot = call(&mut client, 3, 6, "fixture-issued-nonce").await;
        let issued = call(&mut client, 4, 7, "fixture-issued-nonce").await;
        let panes = daemon.surfaces.lock().unwrap().len();
        drop(client);
        connection.await.unwrap();
        finish_fixture(&daemon, root);
        assert_eq!(panes, 0);
        for response in [unissued, bad_nonce, bad_boot] {
            assert_eq!(
                response["error"]["code"], "slot_bootstrap_unissued",
                "{response}"
            );
        }
        assert_eq!(
            issued["result"],
            json!({"surface_id": 42, "boot_generation": 7, "state": "pending"})
        );
    }

    #[tokio::test]
    async fn a4094_governed_create_publishes_once_and_hands_off_only_after_the_exact_echo() {
        use crate::claude_slot::install_pane_factory_fixture;
        use std::sync::atomic::Ordering;
        use std::time::Duration;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::UnixStream;

        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-publish-socket", r#"{"default":"allow"}"#);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        fixture_slot_hooks(&root, &root);
        fs::write(root.join("agents.json"), json!({"claude": {
            "cmd":"claude --dangerously-skip-permissions --settings /fixture/shared/settings.json --add-dir /fixture/shared"
        }}).to_string()).unwrap();
        for file in ["claude-slots.v1.json", ".claude-slots.v1.lock"] {
            let file = root.join(file);
            fs::write(&file, "").unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let registration = fixture_slot(&root, &root);
        fs::write(
            root.join("claude-slots.v1.json"),
            json!({
                "schema_version": 1, "lane": "base", "slots": [registration]
            })
            .to_string(),
        )
        .unwrap();
        let (publications, handoffs) = install_pane_factory_fixture(&daemon);
        let (client, server) = UnixStream::pair().expect("isolated socket pair");
        let peer = crate::peer_pid(&server);
        assert_eq!(peer, Some(std::process::id()));
        let connection = tokio::spawn(crate::handle_connection_capped(
            daemon.clone(),
            Box::new(server) as crate::Stream,
            peer,
            Some(Duration::from_secs(5)),
            Some(Duration::from_secs(5)),
        ));
        let mut client = BufReader::new(client);
        async fn rpc(
            client: &mut BufReader<UnixStream>,
            id: u64,
            method: &str,
            params: Value,
        ) -> Value {
            let request = json!({"id":id, "method":method, "params":params});
            client
                .get_mut()
                .write_all(format!("{request}\n").as_bytes())
                .await
                .unwrap();
            let mut response = String::new();
            tokio::time::timeout(Duration::from_secs(5), client.read_line(&mut response))
                .await
                .unwrap()
                .unwrap();
            serde_json::from_str(&response).unwrap()
        }
        let cwd = fs::canonicalize(&root).unwrap();
        let prepared = rpc(
            &mut client,
            1,
            "claude_slot.prepare",
            json!({
                "slot_id":"pilot-1", "role":"worker-3", "cwd":cwd, "adapter":"claude",
                "slot_operator_token":daemon.operator_token.as_deref().unwrap(),
            }),
        )
        .await;
        assert_eq!(prepared["ok"], true, "{prepared}");
        let plan = &prepared["result"];
        let params = json!({
            "claude_slot_id":"pilot-1", "role":"worker-3", "cwd":cwd,
            "expected_lease_generation":2, "claude_slot_reservation":plan["reservation"],
        });
        let created = rpc(&mut client, 2, "surface.create", params.clone()).await;
        assert_eq!(created["ok"], true, "{created}");
        assert_eq!(created["result"]["plan"], *plan);
        assert_eq!(created["result"]["plan"]["profile_notice"],
            "Claude slot uses its own profile. Lane command options omitted: --add-dir, --settings.");
        assert_eq!(created["result"]["state"], "pending");
        let retry = rpc(&mut client, 3, "surface.create", params).await;
        assert_eq!(
            retry["result"]["surface_id"],
            created["result"]["surface_id"]
        );
        assert_eq!(retry["result"]["idempotent_reuse"], true);
        assert_eq!(publications.load(Ordering::SeqCst), 1);
        assert_eq!(handoffs.load(Ordering::SeqCst), 0);

        let mut echo = json!({
            "surface_id":created["result"]["surface_id"],
            "boot_generation":created["result"]["boot_generation"],
            "boot_nonce":"wrong-echo", "reservation":plan["reservation"],
        });
        let bad = rpc(&mut client, 4, "claude_slot.bootstrap", echo.clone()).await;
        assert_eq!(bad["ok"], false);
        assert_eq!(handoffs.load(Ordering::SeqCst), 0);
        echo["boot_nonce"] = created["result"]["boot_nonce"].clone();
        let activated = rpc(&mut client, 5, "claude_slot.bootstrap", echo.clone()).await;
        assert_eq!(activated["ok"], true, "{activated}");
        let _ = rpc(&mut client, 6, "claude_slot.bootstrap", echo).await;
        assert_eq!(handoffs.load(Ordering::SeqCst), 1);
        assert!(daemon.surfaces.lock().unwrap().is_empty());
        drop(client);
        connection.await.unwrap();
        finish_fixture(&daemon, root);
    }

    #[test]
    fn a4094_prepare_refuses_invalid_scope_and_attestation_before_allocating_a_pane() {
        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-preflight", r#"{"default":"allow"}"#);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let runtime = root.join("runtime");
        let cwd = root.join("work");
        fs::create_dir(&runtime).unwrap();
        fs::create_dir(&cwd).unwrap();
        let cwd = fs::canonicalize(cwd).unwrap();
        let slot = fixture_slot(&runtime, &cwd);
        fixture_slot_hooks(&root, &runtime);
        let registry = root.join("claude-slots.v1.json");
        fs::write(&registry, "").unwrap();
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o600)).unwrap();

        let token = daemon
            .operator_token
            .as_deref()
            .expect("isolated daemon operator token");
        let args = json!({
            "slot_id": "pilot-1", "role": "worker-3", "cwd": cwd.to_str().unwrap(),
            "adapter": "claude", "slot_operator_token": token,
        });

        let mut cases = Vec::new();
        let mut bad_args = args.clone();
        bad_args
            .as_object_mut()
            .unwrap()
            .remove("slot_operator_token");
        bad_args["operator_role"] = json!("master");
        cases.push((
            "forged operator",
            slot.clone(),
            bad_args,
            "slot_operator_denied",
        ));

        let mut bad_args = args.clone();
        bad_args["slot_id"] = json!("missing");
        cases.push(("unknown slot", slot.clone(), bad_args, "slot_unknown"));

        let mut bad_args = args.clone();
        bad_args["role"] = json!("worker-4");
        cases.push((
            "role outside grant",
            slot.clone(),
            bad_args,
            "slot_role_denied",
        ));

        let mut bad_slot = slot.clone();
        bad_slot["directory_fingerprint"]["unix"]["ino"] = json!(0);
        cases.push((
            "fingerprint mismatch",
            bad_slot,
            args.clone(),
            "slot_directory_mismatch",
        ));

        let alias = root.join("alias");
        std::os::unix::fs::symlink(&runtime, &alias).unwrap();
        let mut bad_slot = slot.clone();
        bad_slot["canonical_directory"] = json!(fs::canonicalize(&root)
            .unwrap()
            .join("alias")
            .to_str()
            .unwrap());
        cases.push((
            "runtime symlink",
            bad_slot,
            args.clone(),
            "slot_directory_mismatch",
        ));

        let mut bad_slot = slot.clone();
        bad_slot["account_binding"]["valid_until_unix_seconds"] = json!(1);
        cases.push((
            "stale enrollment",
            bad_slot,
            args.clone(),
            "slot_account_unavailable",
        ));

        let mut bad_slot = slot.clone();
        bad_slot["trust_prepared"] = json!(false);
        cases.push((
            "unprepared trust",
            bad_slot,
            args.clone(),
            "slot_trust_unprepared",
        ));

        let mut bad_args = args.clone();
        bad_args["cwd"] = json!(slot["canonical_directory"]);
        cases.push((
            "unapproved working directory",
            slot.clone(),
            bad_args,
            "slot_trust_unprepared",
        ));

        let first_id = daemon.next_id.load(Ordering::SeqCst);
        let mut observed = Vec::with_capacity(cases.len());
        for (case, row, request, expected) in cases {
            let snapshot = json!({"schema_version": 1, "lane": "base", "slots": [row]});
            fs::write(&registry, serde_json::to_vec(&snapshot).unwrap()).unwrap();
            let response = prepare(&daemon, request);
            observed.push((case, response["error"]["code"].clone(), expected));
        }
        let snapshot = json!({"schema_version": 1, "lane": "base", "slots": [slot]});
        fs::write(&registry, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        let accepted = prepare(&daemon, args);
        let last_id = daemon.next_id.load(Ordering::SeqCst);
        let count = daemon.surfaces.lock().unwrap().len();

        finish_fixture(&daemon, root);

        assert_eq!(first_id, last_id, "prepare advanced the PTY allocator");
        assert_eq!(count, 0, "prepare created a pane");
        let bad: Vec<_> = observed
            .into_iter()
            .filter(|(_, actual, expected)| actual.as_str() != Some(*expected))
            .collect();
        assert!(bad.is_empty(), "unexpected refusal codes: {bad:?}");
        assert_eq!(accepted["ok"], true);
        assert_eq!(accepted["result"]["lease_generation"], 2);
        assert_eq!(
            accepted["result"]["canonical_directory"],
            snapshot["slots"][0]["canonical_directory"]
        );
        assert!(accepted["result"]["reservation"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
    }

    // To be added to the isolated admission fixture after the active readiness run.
    #[test]
    fn a4094_create_claim_revalidates_the_full_registration_before_pty_allocation() {
        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-create-claim", r#"{"default":"allow"}"#);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let runtime = root.join("runtime");
        let work = root.join("work");
        fs::create_dir(&runtime).unwrap();
        fs::create_dir(&work).unwrap();
        let cwd = fs::canonicalize(&work).unwrap();
        let slot = fixture_slot(&runtime, &cwd);
        fixture_slot_hooks(&root, &runtime);
        let registry = root.join("claude-slots.v1.json");
        let publish = |row: &Value| {
            let snapshot = json!({"schema_version": 1, "lane": "base", "slots": [row]});
            fs::write(&registry, serde_json::to_vec(&snapshot).unwrap()).unwrap();
            fs::set_permissions(&registry, fs::Permissions::from_mode(0o600)).unwrap();
        };
        publish(&slot);
        let token = daemon
            .operator_token
            .as_deref()
            .expect("test operator token");
        let prepared = prepare(
            &daemon,
            json!({
                "slot_id": "pilot-1", "role": "worker-3", "cwd": cwd.to_str().unwrap(),
                "adapter": "claude", "slot_operator_token": token
            }),
        );
        assert_eq!(prepared["ok"], true);
        let request = json!({
            "claude_slot_id": "pilot-1", "role": "worker-3", "cwd": cwd.to_str().unwrap(),
            "expected_lease_generation": 2,
            "claude_slot_reservation": prepared["result"]["reservation"],
            "env": {}
        });
        let pid = Some(std::process::id());
        let first_id = daemon.next_id.load(Ordering::SeqCst);
        let mut outcomes = Vec::new();
        for (field, value) in [
            ("claude_config_dir", json!(null)),
            ("cmd", json!("fixture-forbidden-command")),
            ("env", json!({"CLAUDE_CONFIG_DIR": "/fixture/foreign"})),
            ("role", json!("worker-4")),
            ("expected_lease_generation", json!(1)),
            (
                "claude_slot_reservation",
                json!("fixture-foreign-reservation"),
            ),
        ] {
            let mut forged = request.clone();
            forged[field] = value;
            let verdict = crate::claude_slot::claim_create(&daemon, &forged, pid, None).err();
            outcomes.push((field, verdict.map(|error| error.0)));
        }
        let missing_lock = crate::claude_slot::claim_create(&daemon, &request, pid, None)
            .err()
            .map(|failure| failure.0);
        let lock_path = root.join(".claude-slots.v1.lock");
        let writer = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .unwrap();
        fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600)).unwrap();
        writer.try_lock().unwrap();
        let busy = crate::claude_slot::claim_create(&daemon, &request, pid, None)
            .err()
            .map(|failure| failure.0);
        writer.unlock().unwrap();
        let mut changed = slot.clone();
        changed["trust_policy_fingerprint"]["sha256"] = json!("b".repeat(64));
        publish(&changed);
        let changed = crate::claude_slot::claim_create(&daemon, &request, pid, None).err();
        let changed_code = changed.map(|error| error.0);
        publish(&slot);
        let validated = crate::claude_slot::claim_create(&daemon, &request, pid, None)
            .ok()
            .expect("unchanged slot claim");
        assert!(validated.recheck().is_ok());
        let rotation_blocked = writer.try_lock().is_err();
        if !rotation_blocked {
            writer.unlock().unwrap();
        }
        fs::rename(&runtime, root.join("runtime-old")).unwrap();
        fs::create_dir(&runtime).unwrap();
        let moved_code = validated.recheck().err().map(|error| error.0);
        drop(validated);
        let rotation_released = writer.try_lock().is_ok();
        drop(writer);
        let last_id = daemon.next_id.load(Ordering::SeqCst);
        let count = daemon.surfaces.lock().unwrap().len();
        finish_fixture(&daemon, root);

        assert_eq!(
            first_id, last_id,
            "unsafe prepare/create advanced the allocator"
        );
        assert_eq!(count, 0, "unsafe prepare/create created a pane");
        assert_eq!(
            outcomes,
            vec![
                ("claude_config_dir", Some("slot_create_override")),
                ("cmd", Some("slot_create_override")),
                ("env", Some("slot_create_override")),
                ("role", Some("slot_reservation_mismatch")),
                (
                    "expected_lease_generation",
                    Some("slot_reservation_mismatch")
                ),
                ("claude_slot_reservation", Some("slot_reservation_mismatch")),
            ]
        );
        assert_eq!(changed_code, Some("slot_registration_changed"));
        assert_eq!(moved_code, Some("slot_directory_mismatch"));
        assert_eq!(missing_lock, Some("slot_registry_coordination_unavailable"));
        assert_eq!(busy, Some("slot_registry_busy"));
        assert!(
            rotation_blocked,
            "publisher wrote during the launch handoff"
        );
        assert!(
            rotation_released,
            "launch handoff blocked a later publisher"
        );
    }

    #[test]
    fn a4094_fresh_queued_send_persists_the_target_slot_and_its_original_deadline() {
        use crate::claude_slot::delivery::{QueueStamp, SurfaceSlot};

        let _lock = ACL_ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let (daemon, root, _pack_env) =
            daemon_with_acl("a4094-queue-admission", r#"{"default":"allow"}"#);
        let surface = daemon
            .create_surface(None, Some("sleep 30".into()), None, None, 24, 80)
            .expect("test shell");
        let (slot, scope) = SurfaceSlot::pending_fixture(surface.id);
        assert!(surface.claude_slot.set(slot).is_ok());
        let request = Request {
            id: json!(1),
            method: "surface.send_text".into(),
            params: json!({
                "surface_id": surface.id,
                "text": "governed test fixture",
                "queued": true,
                "claude_slot": { "boot": "client-forgery" }
            }),
        };
        let Reply::Single(response) = dispatch(&daemon, request, Some(std::process::id())) else {
            panic!("expected queued reply");
        };
        let pending = surface.pending_queue.lock().unwrap().front().cloned();
        let wal = fs::read_to_string(root.join("queue-state.json")).unwrap_or_default();
        finish_fixture(&daemon, root);

        assert_eq!(response["result"]["queued"], true, "{response}");
        assert_eq!(response["result"]["durable"], true, "{response}");
        let entry = pending.expect("queued entry");
        let expected = QueueStamp::new(
            scope,
            entry.enqueued_at as u64,
            entry.ttl_secs,
            crate::state::queue_ttl_default_secs(),
        );
        assert_eq!(entry.claude_slot, Some(expected));
        assert!(wal.contains("\"claude_slot\""));
        assert!(!wal.contains("client-forgery"));
    }
}
