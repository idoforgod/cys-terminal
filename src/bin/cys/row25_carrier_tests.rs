use super::*;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};

const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
const SOUL: &str = "soul.md";
const SOUL_CORE: &str = "## owner authority\n## reporting and storage\n";
const MASTER_CORE: &str = "# master verify\n## role, execution, scope, stop and restore\n";
const SOUL_DETAIL: &str = "SOUL-DETAIL-OMITTED\n";
const MASTER_DETAIL: &str = "MASTER-DETAIL-OMITTED\n";

struct Fixture {
    root: PathBuf,
    source: PathBuf,
    pack: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("cys-row25-fixture-{}-{id}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let source = root.join("verified-source");
        let pack = root.join("scratch-pack");
        for dir in [&source, &pack] {
            std::fs::create_dir_all(dir.join("directives")).unwrap();
            std::fs::write(dir.join(SOUL), format!("{SOUL_CORE}{SOUL_DETAIL}")).unwrap();
            std::fs::write(dir.join(MASTER), format!("{MASTER_CORE}{MASTER_DETAIL}")).unwrap();
            for (file, body) in [
                ("RSI_LEARNING_DIRECTIVE.md", "RSI-UNCHANGED\n"),
                ("ABSOLUTE_RULES.md", "CORE-UNCHANGED\n"),
                ("MASTER_13B_DETAIL.md", "13B-UNCHANGED\n"),
                ("WORKER_DIRECTIVE.md", "WORKER-UNCHANGED\n"),
                ("CSO_DIRECTIVE.md", "CSO-UNCHANGED\n"),
                ("REVIEWER_DIRECTIVE.md", "REVIEWER-UNCHANGED\n"),
                ("OVERSEER_DIRECTIVE.md", "OVERSEER-UNCHANGED\n"),
            ] {
                std::fs::write(dir.join("directives").join(file), body).unwrap();
            }
        }
        std::fs::create_dir_all(pack.join("resources")).unwrap();
        std::fs::write(pack.join("resources/mgrloop_brief.md"), "BRIEF-UNCHANGED\n").unwrap();
        Self { root, source, pack }
    }

    fn manifest(&self, lane: &str, role: &str, soul_end: usize) -> Value {
        let soul = std::fs::read_to_string(self.source.join(SOUL)).unwrap();
        let master = std::fs::read_to_string(self.source.join(MASTER)).unwrap();
        json!({"version": 1, "entries": [{
            "lane": lane, "role": role,
            "soul": {"sha256": sha256_hex(&soul), "ranges": [[0, soul_end]]},
            "master": {"sha256": sha256_hex(&master),
                       "ranges": if role == "master" { vec![[0, MASTER_CORE.len()]] } else { vec![] }}
        }]})
    }

    fn request(&self, lane: &str, role: &str, manifest: Option<&Value>) -> Value {
        let text = manifest.map(Value::to_string);
        let frame = json!({
            "lane": lane, "role": role, "provider": "fixture", "profile": "sealed-profile",
            "model": "fixture-model", "pack_shape": "f".repeat(64),
            "generation": "fresh-42", "seat": 42,
        });
        json!({
            "source": self.source,
            "registration": {"frame": frame, "source": self.source,
                             "manifest_sha256": text.as_deref().map(sha256_hex)},
            "request": frame,
            "manifest": text,
        })
    }

    // Compiled only inside `#[cfg(test)] mod tests` (cys.rs); the spawn census reads this file
    // alone, so the gate is stated here as well (TestOnly), not hidden behind a `Command` alias.
    #[cfg(test)]
    fn resolve(&self, request: &Value) -> Value {
        use std::io::Write;
        let program =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/tests/test_p16b_fix_pass.py");
        let mut child = std::process::Command::new("python3")
            .args(["-I", "-B"])
            .arg(program)
            .arg("--native-carrier-fixture")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.root)
            .env("TMPDIR", &self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice(&result.stdout).unwrap()
    }

    fn stage(&self, selection: &Value) {
        for file in [SOUL, MASTER] {
            std::fs::write(
                self.pack.join(file),
                selection["documents"][file].as_str().unwrap(),
            )
            .unwrap();
        }
    }

    fn compose(&self, role: &str) -> String {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _pack = cys::pack::EnvGuard::set(cys::pack::ENV_PACK_DIR, &self.pack);
        let _local = cys::pack::EnvGuard::set("CYS_LOCAL_DIR", self.root.join("local"));
        compose_directive(role).unwrap()
    }

    #[cfg(unix)]
    fn hook(&self, name: &str, role: &str) -> String {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let stub = self.root.join("bin");
        std::fs::create_dir_all(&stub).unwrap();
        let cys = stub.join("cys");
        std::fs::write(
            &cys,
            "#!/bin/sh\ncase \"$1\" in surface-role) echo master;; esac\n",
        )
        .unwrap();
        std::fs::set_permissions(&cys, std::fs::Permissions::from_mode(0o700)).unwrap();
        let hook = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("cysjavis-pack/hooks")
            .join(name);
        let mut child = std::process::Command::new("/bin/bash")
            .arg(hook)
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", stub.display()))
            .env("HOME", &self.root)
            .env("TMPDIR", &self.root)
            .env("CYS_PACK_DIR", &self.pack)
            .env("CYS_SOCKET", self.root.join("fixture.sock"))
            .env("CYS_ROLE", role)
            .env("CYS_SURFACE_ID", "42")
            .env("CYS_NO_AUTOSTART", "1")
            .env("CYS_SOUL", self.source.join(SOUL))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(br#"{"source":"startup"}"#)
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }
}

#[cfg(unix)]
mod recorder {
    include!("row25_recorder.rs");
}

#[cfg(unix)]
fn record_submissions<T>(
    ambiguous: bool,
    followup: &str,
    run: impl FnOnce(&Path) -> T,
) -> (T, Vec<Value>) {
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let base = if cfg!(target_os = "macos") {
        PathBuf::from("/private/tmp")
    } else {
        std::env::temp_dir()
    };
    let root = base.join(format!(
        "r25-rpc-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    struct SocketDir(PathBuf);
    impl Drop for SocketDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = SocketDir(root);
    let socket = root.0.join("s");
    let listener = UnixListener::bind(&socket).unwrap();
    let done = AtomicBool::new(false);
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut calls = Vec::new();
            let recording = recorder::record(
                listener, Instant::now() + Duration::from_secs(45), &done,
                |frame| {
                    let req: Value = serde_json::from_slice(frame)
                        .map_err(|error| format!("fixture recorder RPC: {error}"))?;
                    let method = req["method"].as_str().ok_or("fixture RPC has no method")?;
                    let result = match method {
                        "surface.list" => json!({"surfaces":[{
                            "surface_id":42, "surface_ref":"surface:42", "role":"master", "agent":"claude",
                            "exited":false, "agent_alive":true, "line_count":2,
                            "awakened_at": if ambiguous { Value::Null } else { json!(1.0) },
                            "gate_pending":{"gate":"fixture","followup":followup}
                        }]}),
                        "surface.read_text" => json!({"text":cys::first_run_gates::fixtures::LIVE_TUI_AT_PROMPT,
                                                       "quiet_secs":5.0, "line_count":2}),
                        _ => json!({}),
                    };
                    let response = if method == "surface.send_text" && ambiguous {
                        json!({"id":req["id"],"ok":false,
                               "error":{"code":cys::ERR_WRITE_OUTCOME_UNKNOWN,"message":"fixture"}})
                    } else {
                        json!({"id":req["id"],"ok":true,"result":result})
                    };
                    calls.push(req);
                    Ok(format!("{response}\n").into_bytes())
                },
            )?;
            for event in recording.peer_events {
                eprintln!("Row 25 fixture recorder: {event}");
            }
            let frames = recording.connections.iter()
                .map(|connection| connection.iter().filter(|byte| **byte == b'\n').count())
                .sum::<usize>();
            if frames != calls.len() {
                return Err(format!("fixture recorded {frames} frames but parsed {}", calls.len()));
            }
            Ok(calls)
        });
        let stop = Stop(&done);
        let result = run(&socket);
        drop(stop);
        let calls = match server.join() {
            Ok(Ok(calls)) => calls,
            Ok(Err(error)) => panic!("Row 25 fixture recorder failed: {error}"),
            Err(error) => {
                let message = error
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| error.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown panic");
                panic!("Row 25 fixture recorder panicked: {message}");
            }
        };
        (result, calls)
    })
}

#[cfg(unix)]
fn verify_submission(calls: &[Value], payload: &str, ambiguous: bool) -> Result<(), String> {
    let writes: Vec<_> = calls
        .iter()
        .filter(|e| e["method"] == "surface.send_text")
        .map(|event| event["params"]["text"].as_str().unwrap_or_default())
        .collect();
    let returns = calls
        .iter()
        .filter(|e| e["method"] == "surface.send_key" && e["params"]["key"] == "Return")
        .count();
    let clears = calls
        .iter()
        .filter(|e| e["method"] == "surface.gate_pending" && e["params"]["clear"] == true)
        .count();
    recorder::verify_submission(
        &writes,
        returns,
        clears,
        &cys::paste_fence::wrap(payload),
        ambiguous,
    )
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn row25_c01_full_arm_keeps_default_roles_and_brief() {
    let fixture = Fixture::new();
    let expected = [
        ("master", MASTER_DETAIL),
        ("cso", "CSO-UNCHANGED"),
        ("worker-2", "WORKER-UNCHANGED"),
        ("reviewer-gemini", "REVIEWER-UNCHANGED"),
        ("overseer", "OVERSEER-UNCHANGED"),
    ];
    for (role, anchor) in expected {
        let full = fixture.compose(role);
        assert!(full.contains(anchor) && full.contains(SOUL_DETAIL));
    }
    std::fs::write(fixture.pack.join(format!("{MASTER}.pre-ceo")), "").unwrap();
    let ceo = fixture.compose("master");
    assert!(ceo.contains(MASTER_DETAIL) && !ceo.contains("CORE-UNCHANGED"));
    assert_eq!(fixture.compose("mgrloop-run-42"), "BRIEF-UNCHANGED\n");
}

#[test]
fn row25_c02_reviewed_b_spans_preserve_boundaries_and_utf8() {
    let fixture = Fixture::new();
    for lane in ["base", "dept-5"] {
        let manifest = fixture.manifest(lane, "master", SOUL_CORE.len());
        let candidate = fixture.resolve(&fixture.request(lane, "master", Some(&manifest)));
        assert_eq!(candidate["mode"], "B");
        for (name, core) in [(SOUL, SOUL_CORE), (MASTER, MASTER_CORE)] {
            let body = candidate["documents"][name].as_str().unwrap();
            assert!(body.starts_with(core));
            assert!(body.contains(fixture.source.join(name).to_str().unwrap()));
        }
        fixture.stage(&candidate);
        let body = fixture.compose("master");
        assert!(body.contains(MASTER_CORE) && body.contains(SOUL_CORE));
        assert!(!body.contains(MASTER_DETAIL) && !body.contains(SOUL_DETAIL));
    }
    for (len, mode) in [(8_192, "B"), (8_193, "A")] {
        let prefix = format!("한{}", "x".repeat(len - 4));
        std::fs::write(
            fixture.source.join(SOUL),
            format!("{prefix}\n{SOUL_DETAIL}"),
        )
        .unwrap();
        let manifest = fixture.manifest("base", "master", len);
        assert_eq!(
            fixture.resolve(&fixture.request("base", "master", Some(&manifest)))["mode"],
            mode
        );
    }
    let manifest = fixture.manifest("base", "master", 1);
    assert_eq!(
        fixture.resolve(&fixture.request("base", "master", Some(&manifest)))["mode"],
        "A"
    );

    std::fs::write(
        fixture.source.join(SOUL),
        format!("{SOUL_CORE}{SOUL_DETAIL}"),
    )
    .unwrap();
    let manifest = fixture.manifest("base", "worker-2", SOUL_CORE.len());
    let worker = fixture.resolve(&fixture.request("base", "worker-2", Some(&manifest)));
    assert_eq!(worker["mode"], "A", "Stage 1 does not enroll workers");
    assert!(worker["documents"][MASTER]
        .as_str()
        .unwrap()
        .contains(MASTER_DETAIL));
    fixture.stage(&worker);
    assert!(fixture.compose("worker-2").contains("WORKER-UNCHANGED"));
}

#[test]
fn row25_c03_unknown_digest_or_tuple_replays_full() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest("dept-5", "master", SOUL_CORE.len());
    let mut request = fixture.request("dept-5", "master", Some(&manifest));
    for (key, value) in [
        ("lane", "base"),
        ("role", "worker-2"),
        ("profile", "other"),
        ("provider", "other"),
        ("model", "other"),
        ("pack_shape", "wrong"),
    ] {
        let original = request["request"][key].clone();
        request["request"][key] = json!(value);
        let selected = fixture.resolve(&request);
        assert_eq!(selected["mode"], "A");
        assert!(selected["documents"][MASTER]
            .as_str()
            .unwrap()
            .contains(MASTER_DETAIL));
        request["request"][key] = original;
    }
    for file in [MASTER, SOUL] {
        let before = std::fs::read_to_string(fixture.source.join(file)).unwrap();
        std::fs::write(fixture.source.join(file), format!("{before}changed\n")).unwrap();
        assert_eq!(fixture.resolve(&request)["mode"], "A");
        std::fs::write(fixture.source.join(file), before).unwrap();
    }
}

#[test]
fn row25_c04_missing_or_malformed_manifest_falls_back_and_unreadable_policy_holds() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.resolve(&fixture.request("base", "master", None))["mode"],
        "A"
    );
    let malformed = json!({"version": 999});
    let request = fixture.request("base", "master", Some(&malformed));
    assert_eq!(fixture.resolve(&request)["mode"], "A");
    std::fs::remove_file(fixture.source.join(MASTER)).unwrap();
    assert_eq!(fixture.resolve(&request)["mode"], "hold");
}

#[test]
fn row25_c05_optional_resource_has_no_effect_in_the_default_composer() {
    let fixture = Fixture::new();
    let before = fixture.compose("master");
    let path = fixture.pack.join("resources/boot-core");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("manifest.json"), b"future schema").unwrap();
    assert_eq!(fixture.compose("master"), before);
    let result = fixture.resolve(&fixture.request("base", "master", None));
    fixture.stage(&result);
    assert_eq!(fixture.compose("master"), before);
}

#[test]
fn row25_c06_candidate_requires_a_matching_registered_generation() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest("base", "master", SOUL_CORE.len());
    let request = fixture.request("base", "master", Some(&manifest));
    assert_eq!(fixture.resolve(&request)["mode"], "B");
    for (key, value) in [("seat", json!(43)), ("generation", json!("other"))] {
        let mut other = request.clone();
        other["request"][key] = value;
        assert_eq!(fixture.resolve(&other)["mode"], "A");
    }
    let mut no_registration = request.clone();
    no_registration["registration"] = Value::Null;
    no_registration["request"]["arm"] = json!("B");
    assert_eq!(fixture.resolve(&no_registration)["mode"], "A");
    let mut wrong_source = request.clone();
    wrong_source["source"] = json!(fixture.pack);
    assert_eq!(fixture.resolve(&wrong_source)["mode"], "hold");
}

#[cfg(unix)]
#[test]
fn row25_c07_hooks_on_the_same_scoped_carriers() {
    let fixture = Fixture::new();
    let a = fixture.hook("session-start.sh", "master");
    assert!(a.contains(MASTER_DETAIL) && a.contains(SOUL_DETAIL));
    let manifest = fixture.manifest("base", "master", SOUL_CORE.len());
    let mut request = fixture.request("base", "master", Some(&manifest));
    request["phase"] = json!("hook");
    let b = fixture.resolve(&request);
    assert_eq!(b["mode"], "B");
    fixture.stage(&b);
    let start = fixture.hook("session-start.sh", "master");
    let context = fixture.hook("inject-context.sh", "master");
    assert!(
        !context.trim().is_empty(),
        "the context hook did not deliver a carrier"
    );
    assert!(start.contains(SOUL_CORE) && start.contains(MASTER_CORE));
    assert!(!start.contains(SOUL_DETAIL) && !start.contains(MASTER_DETAIL));
    assert!(!context.contains(SOUL_DETAIL) && !context.contains(MASTER_DETAIL));
    assert!(context.contains(fixture.source.join(SOUL).to_str().unwrap()));
    assert!(!context.contains(fixture.pack.join(SOUL).to_str().unwrap()));
}

#[cfg(unix)]
#[test]
fn row25_c08_resume_and_adoption_preserve_one_followup() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest("base", "master", SOUL_CORE.len());
    let candidate = fixture.resolve(&fixture.request("base", "master", Some(&manifest)));
    fixture.stage(&candidate);
    let body = fixture.compose("master");
    let followup = "[RESTORE] verified prior state";
    let adopted = adoption_payload(&body, Some(followup));
    assert_eq!(adopted.matches(followup).count(), 1);
    assert!(!adopted.contains(SOUL_DETAIL));
    for (chars, expected_hook) in [
        (HOOK_DIRECTIVE_INLINE_MAX_CHARS, true),
        (HOOK_DIRECTIVE_INLINE_MAX_CHARS + 1, false),
    ] {
        let content = "한".repeat(chars);
        let hooked =
            effective_hooks_inject(true, Some(true), None) && hook_directive_fits_inline(&content);
        assert_eq!(hooked, expected_hook);
        let payload =
            cycle_reinject_payload(hooked, followup, &mut || Ok(content.clone())).unwrap();
        let (sent, calls) = record_submissions(false, followup, |socket| {
            inject_text_on(
                socket,
                42,
                &payload,
                std::time::Duration::from_secs(3),
                "inject",
            )
        });
        assert!(sent.is_ok(), "{sent:?}");
        verify_submission(&calls, &payload, false).unwrap();
        assert_eq!(payload.matches(followup).count(), 1);
    }
    let (result, calls) = record_submissions(true, followup, |socket| {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _pack = cys::pack::EnvGuard::set(cys::pack::ENV_PACK_DIR, &fixture.pack);
        let _local = cys::pack::EnvGuard::set("CYS_LOCAL_DIR", fixture.root.join("local"));
        let _socket = cys::pack::EnvGuard::set(cys::ENV_SOCKET, socket);
        let _no_start = cys::pack::EnvGuard::set("CYS_NO_AUTOSTART", "1");
        gate_pending_adopt(42, "master", "claude")
    });
    assert!(
        result.is_err(),
        "ambiguous delivery must not report a successful adoption"
    );
    verify_submission(&calls, &adopted, true).unwrap();
    assert_eq!(
        cycle_reinject_payload(true, followup, &mut || panic!("hook carries the rules")).unwrap(),
        followup
    );
    assert_eq!(
        cycle_reinject_payload(false, followup, &mut || Ok(body.clone())).unwrap(),
        adopted
    );
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _pack = cys::pack::EnvGuard::set(cys::pack::ENV_PACK_DIR, &fixture.pack);
    let precise = boot_directive_for("master", true, None).unwrap();
    assert!(precise.starts_with("[RESUME]"));
    assert!(!precise.contains(MASTER_CORE) && !precise.contains(SOUL_CORE));
}

#[test]
fn row25_c09_only_the_two_policy_carriers_change_at_the_same_pack_path() {
    let fixture = Fixture::new();
    std::fs::create_dir(fixture.pack.join("memory")).unwrap();
    std::fs::write(
        fixture.pack.join("memory/MEMORY.md"),
        "memory-매우\n".repeat(1800),
    )
    .unwrap();
    let a = fixture.compose("master");
    let manifest = fixture.manifest("base", "master", SOUL_CORE.len());
    let selected = fixture.resolve(&fixture.request("base", "master", Some(&manifest)));
    let a_master = std::fs::read_to_string(fixture.source.join(MASTER)).unwrap();
    let a_soul = std::fs::read_to_string(fixture.source.join(SOUL)).unwrap();
    let expected = a
        .replacen(
            &a_master,
            selected["documents"][MASTER].as_str().unwrap(),
            1,
        )
        .replacen(&a_soul, selected["documents"][SOUL].as_str().unwrap(), 1);
    fixture.stage(&selected);
    assert_eq!(fixture.compose("master"), expected);
}

#[test]
fn row25_c11_optional_resource_does_not_become_a_boot_prerequisite() {
    assert!(cys::pack::boot_critical_rel("hooks/session-start.sh"));
    assert!(cys::pack::boot_critical_rel("hooks/inject-context.sh"));
    assert!(!cys::pack::boot_critical_rel(
        "resources/boot-core/manifest.json"
    ));
    let fixture = Fixture::new();
    let before = fixture.compose("master");
    fixture.stage(&fixture.resolve(&fixture.request("base", "master", None)));
    assert_eq!(fixture.compose("master"), before);
}
