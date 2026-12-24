//! Daemon-owned admission to registered Claude runtime slots.

#[path = "claude_slot_create.rs"]
mod create;
#[cfg(test)]
#[path = "claude_slot_create_tests.rs"]
mod create_tests;
#[path = "claude_slot_delivery.rs"]
pub(crate) mod delivery;
#[cfg(test)]
#[path = "claude_slot_delivery_tests.rs"]
mod delivery_tests;
#[path = "claude_slot_identity.rs"]
mod identity;
#[path = "claude_slot_observer.rs"]
mod observer;
#[cfg(test)]
#[path = "claude_slot_observer_tests.rs"]
mod observer_tests;
#[path = "claude_slot_profile.rs"]
mod profile;
#[path = "claude_slot_readiness.rs"]
pub(crate) mod readiness;
#[cfg(test)]
#[path = "claude_slot_readiness_tests.rs"]
mod readiness_tests;
#[path = "claude_slot_recovery.rs"]
mod recovery;
#[cfg(windows)]
#[path = "claude_slot_windows_registry_acl.rs"]
mod windows_registry_acl;
#[path = "claude_slot_wire.rs"]
mod wire;

use crate::state::{peer_start_time, state_dir, Daemon, GovernedPty};
use identity::OpenDirectory;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::io::{self, Read};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use wire::{is_id, Slot, Snapshot};

const RESERVATION_TTL: Duration = Duration::from_secs(30);
const MAX_RESERVATIONS: usize = 128;
const MAX_REGISTRY_BYTES: u64 = 1024 * 1024;

pub(crate) struct Refusal(pub &'static str, pub &'static str);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Caller {
    pid: u32,
    start: u64,
}

impl Caller {
    fn from_peer(pid: Option<u32>) -> Result<Self, Refusal> {
        let resolved = pid.and_then(|pid| {
            peer_start_time(pid)
                .filter(|start| *start != 0)
                .map(|start| Self { pid, start })
        });
        resolved.ok_or(Refusal(
            "slot_operator_denied",
            "Claude slot launch requires a verified local operator.",
        ))
    }
}

struct Reservation {
    caller: Caller,
    operator: Operator,
    expires: Instant,
    plan: Value,
    registration: Slot,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operator {
    LaneHead(u64),
    Local,
}

impl Operator {
    fn is_current(self, daemon: &Daemon, in_pane: Option<u64>) -> bool {
        match self {
            Self::LaneHead(id) => {
                in_pane == Some(id)
                    && daemon
                        .roles
                        .lock()
                        .ok()
                        .is_some_and(|roles| roles.get("master") == Some(&id))
            }
            Self::Local => in_pane.is_none(),
        }
    }
}

#[derive(Clone)]
struct GovernedLaunchPlan {
    plan: Value,
    registration: Slot,
    creator: Caller,
    operator: Operator,
}

impl PartialEq for GovernedLaunchPlan {
    fn eq(&self, other: &Self) -> bool {
        self.plan == other.plan && self.registration == other.registration
    }
}

impl Eq for GovernedLaunchPlan {}

struct BootstrapReceipt {
    surface: u64,
    boot: u64,
    nonce: String,
    reservation: String,
    operator: Operator,
    activation: Mutex<create::Activation>,
    child: Caller,
    handoff: Mutex<Option<Box<dyn FnOnce() -> Result<(), Refusal> + Send>>>,
    lifecycle: Option<NativeLifecycle>,
}

struct NativeLifecycle {
    slot: delivery::SurfaceSlot,
    path: PathBuf,
    deadline: Instant,
    executable: PathBuf,
    hook: PathBuf,
    registration: Slot,
    settings_sha256: String,
    startup: Arc<Mutex<observer::Startup>>,
}

#[derive(Default)]
pub(crate) struct Launches {
    records: create::CreateGuard<GovernedLaunchPlan, Arc<BootstrapReceipt>>,
    recovery_notices: std::collections::BTreeMap<String, recovery::RecoveryNotice>,
    #[cfg(test)]
    fixture: Option<PaneFactoryFixture>,
}

pub(crate) use recovery::{
    fence_automatic_recovery, fence_startup_recovery, flush_recovery_notices, ordinary_spawn_fences, Dispositions,
};

#[cfg(test)]
#[derive(Clone, Default)]
struct PaneFactoryFixture {
    publications: Arc<std::sync::atomic::AtomicUsize>,
    handoffs: Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(all(test, unix))]
pub(crate) fn install_pane_factory_fixture(
    daemon: &Daemon,
) -> (
    Arc<std::sync::atomic::AtomicUsize>,
    Arc<std::sync::atomic::AtomicUsize>,
) {
    let fixture = PaneFactoryFixture::default();
    let counters = (fixture.publications.clone(), fixture.handoffs.clone());
    daemon.claude_slot_launches.lock().unwrap().fixture = Some(fixture);
    counters
}

/// The verified claim is held across pending publication and receipt creation.
/// A tagged request has no path into the legacy surface factory.
pub(crate) fn create_governed(
    daemon: &Arc<Daemon>,
    params: &Value,
    pid: Option<u32>,
    in_pane: Option<u64>,
) -> Result<Value, Refusal> {
    let claim = claim_create(daemon, params, pid, in_pane)?;
    let role = claim.launch.plan["role"].as_str().ok_or(Refusal(
        "slot_role_denied",
        "Claude slot role is missing from the launch plan.",
    ))?;
    if matches!(role, "owner" | "creator") {
        return Err(Refusal(
            "slot_role_denied",
            "This is a daemon-reserved role.",
        ));
    }
    let key = create::LaunchKey {
        role: role.into(),
        slot: claim.launch.registration.slot_id.clone(),
        lease: NonZeroU64::new(claim.launch.registration.lease_generation).ok_or(Refusal(
            "slot_registration_changed",
            "The Claude slot lease is invalid.",
        ))?,
    };
    let mut launches = daemon.claude_slot_launches.lock().map_err(|_| {
        Refusal(
            "slot_busy",
            "Claude slot publication is currently unavailable.",
        )
    })?;
    // A verified explicit launch may replace a closed incarnation. Its disk
    // receipt and the old WAL entries still belong to the original scope.
    launches.records.retire_receipt(|receipt| {
        receipt.lifecycle.is_some() && daemon.get_surface(receipt.surface).is_none()
    });
    #[cfg(test)]
    let fixture = launches.fixture.clone();
    let outcome = launches
        .records
        .create(&key, &claim.launch, || {
            claim.recheck().map_err(|err| err.0)?;
            let roles = daemon.roles.lock().map_err(|_| "slot_busy")?;
            if roles.contains_key(role) {
                return Err("slot_in_use");
            }
            drop(roles);
            #[cfg(test)]
            if let Some(fixture) = fixture {
                use std::sync::atomic::Ordering;
                let nonce = crate::channels::random_token_hex().map_err(|_| "slot_busy")?;
                let surface = 42;
                let boot = 7;
                let child = Caller {
                    pid: u32::MAX,
                    start: 1,
                };
                fixture.publications.fetch_add(1, Ordering::SeqCst);
                return Ok(Arc::new(BootstrapReceipt {
                    surface,
                    boot,
                    nonce: nonce.clone(),
                    reservation: claim.reservation.clone(),
                    operator: claim.launch.operator,
                    activation: Mutex::new(create::Activation::new(
                        surface,
                        boot,
                        nonce,
                        claim.launch.creator,
                        child,
                        Instant::now() + Duration::from_secs(120),
                    )),
                    child,
                    handoff: Mutex::new(Some(Box::new(move || {
                        fixture.handoffs.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }))),
                    lifecycle: None,
                }));
            }
            publish_native_pane(daemon, &claim, params, pid, in_pane).map_err(|failure| failure.0)
        })
        .map_err(|code| Refusal(code, "The governed Claude pane could not be published."))?;
    let (receipt, reused) = match outcome {
        create::CreateOutcome::Created(receipt) => (receipt, false),
        create::CreateOutcome::Reused(receipt) => (receipt, true),
    };
    let state = receipt
        .lifecycle
        .as_ref()
        .map(|launch| launch.slot.status_wire())
        .and_then(|status| status["state"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "pending".into());
    Ok(json!({
        "surface_id": receipt.surface, "boot_generation": receipt.boot,
        "boot_nonce": receipt.nonce, "state": state, "idempotent_reuse": reused,
        "plan": with_reservation(claim.launch.plan, claim.reservation),
    }))
}

fn native_claude() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    std::env::split_paths(&path)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(name))
        .find_map(|candidate| {
            let metadata = candidate.metadata().ok()?;
            if !metadata.is_file() {
                return None;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    return None;
                }
            }
            candidate.canonicalize().ok()
        })
}

fn publish_native_pane(
    daemon: &Arc<Daemon>,
    claim: &ValidatedClaim,
    params: &Value,
    pid: Option<u32>,
    creator_pane: Option<u64>,
) -> Result<Arc<BootstrapReceipt>, Refusal> {
    let unavailable = || {
        Refusal(
            "slot_child_unavailable",
            "The approved native Claude launch could not be verified.",
        )
    };
    let failed = || {
        Refusal(
            "slot_publication_failed",
            "The governed pane could not be published safely.",
        )
    };
    let role = claim.launch.plan["role"].as_str().ok_or_else(failed)?;
    let lane = claim.launch.plan["lane"].as_str().ok_or_else(failed)?;
    let cwd = claim.launch.plan["cwd"].as_str().ok_or_else(failed)?;
    let profile = &claim.launch.registration.canonical_directory;
    let settings_sha256 = claim.launch.plan["slot_settings_sha256"]
        .as_str()
        .ok_or_else(failed)?
        .to_owned();
    let claude = native_claude().ok_or_else(unavailable)?;
    let bootstrap = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.parent()
                .map(|dir| dir.join(format!("cys{}", std::env::consts::EXE_SUFFIX)))
        })
        .filter(|path| path.is_absolute() && path.is_file())
        .and_then(|path| path.canonicalize().ok())
        .ok_or_else(unavailable)?;
    let directive = match cys::living_rules::launch::launch_text_for(role, &cys::pack::pack_dir(), std::path::Path::new(profile)) {
        Some(living) => living, // R3; None = rules off or not switched on yet
        None if cys::living_rules::no_whole_set(&cys::pack::pack_dir(), role).is_some() => return Err(unavailable()),
        None => {
            let directive_path = cys::pack::role_directive_path(role).ok_or_else(unavailable)?;
            std::fs::read_to_string(directive_path).map_err(|_| unavailable())?
        }
    };
    let mut arguments = create::governed_args(role);
    let release = crate::channels::random_token_hex().map_err(|_| failed())?;
    let nonce = crate::channels::random_token_hex().map_err(|_| failed())?;
    let directive_nonce = crate::channels::random_token_hex().map_err(|_| failed())?;
    let vendor_seed = crate::channels::random_token_hex().map_err(|_| failed())?;
    let session = format!(
        "{}-{}-4{}-8{}-{}",
        &vendor_seed[..8],
        &vendor_seed[8..12],
        &vendor_seed[13..16],
        &vendor_seed[17..20],
        &vendor_seed[20..32]
    );
    arguments.extend(["--session-id".into(), session.clone()]);
    let directive = format!(
        "{}\n\nBoot receipt: {directive_nonce}",
        directive.replace("\r\n", "\n").trim_end()
    );
    let directive_digest = {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(directive.as_bytes()))
    };
    let pending_deadline = Instant::now() + Duration::from_secs(readiness::PENDING_SECONDS);
    let id = daemon.next_id.fetch_add(1, Ordering::SeqCst);
    let boot = id;
    let scope = readiness::LaunchScope {
        lane: lane.into(),
        role: role.into(),
        slot: claim.launch.registration.slot_id.clone(),
        lease: claim.launch.registration.lease_generation,
        surface: id,
        boot,
        nonce_hash: crate::delivery::digest_text(&nonce),
    };
    let pending = readiness::Gate::new(
        readiness::Receipt {
            scope,
            plan: claim.launch.plan.clone(),
            directory: claim.launch.registration.directory_fingerprint.clone(),
            account: claim
                .launch
                .registration
                .expected_account
                .account_id
                .clone(),
            organization: claim
                .launch
                .registration
                .expected_account
                .organization_id
                .clone(),
            directive_digest: directive_digest.clone(),
        },
        None,
        crate::state::now_epoch() as u64,
    );
    let path = Path::new(&claim.registry_root.identity.canonical_directory).join(format!(
        "claude-slot-launch-{}.json",
        pending.receipt().scope.nonce_hash,
    ));
    let bytes = pending.recovery_record().map_err(|_| failed())?;
    cys::pack::write_atomic_durable(&path, &bytes).map_err(|_| failed())?;
    let slot =
        delivery::SurfaceSlot::with_deadline(Arc::new(Mutex::new(pending)), Some(pending_deadline));
    let mut command = create::governed_command(
        &bootstrap,
        &claude,
        profile,
        &release,
        &arguments,
        std::env::vars_os(),
    );
    command.env(cys::ENV_BOOT_NONCE, &directive_nonce);
    command.env("CYS_CLAUDE_SLOT_SESSION", &session);
    command.env("CYS_CLAUDE_SLOT_DIRECTIVE_SHA256", &directive_digest);
    let publication_slot = slot.clone();
    let pending_file = path.clone();
    let prepare_receipt =
        |surface: &Arc<crate::state::Surface>| -> Result<Arc<BootstrapReceipt>, Refusal> {
            let child = Caller::from_peer(Some(surface.pid)).map_err(|_| failed())?;
            let observer = observer::Startup::new(session, directive_nonce, directive);
            slot.install_root_check(observer.root_check(surface, child));
            let startup = Arc::new(Mutex::new(observer));
            let startup_at_write = startup.clone();
            let pane_at_write = Arc::downgrade(surface);
            let socket_at_write = daemon.socket_path.clone();
            let registration_at_write = claim.launch.registration.clone();
            let settings_at_write = settings_sha256.clone();
            let role_at_write = role.to_owned();
            if !slot.install_live_check(Box::new(move || {
                use readiness::HoldReason;
                let pane = pane_at_write.upgrade().ok_or(HoldReason::WitnessLost)?;
                let (registry_root, _, directories) =
                    live_registration(&socket_at_write, &registration_at_write)?;
                verify_live_settings(&directories, &settings_at_write)?;
                if pane
                    .role
                    .lock()
                    .ok()
                    .as_deref()
                    .and_then(|role| role.as_deref())
                    != Some(role_at_write.as_str())
                {
                    return Err(HoldReason::WitnessLost);
                }
                if !startup_at_write
                    .lock()
                    .ok()
                    .is_some_and(|startup| startup.live_at_write(&pane, child))
                {
                    return Err(HoldReason::ProcessMismatch);
                }
                registry_root
                    .recheck()
                    .map_err(|_| HoldReason::DirectoryChanged)?;
                directories
                    .recheck()
                    .map_err(|_| HoldReason::DirectoryChanged)
            })) {
                return Err(failed());
            }
            if let Some(notice) = claim.launch.plan["profile_notice"].as_str() {
                surface.record_create_notice(notice.to_owned());
            }
            let weak_daemon = Arc::downgrade(daemon);
            let weak_surface = Arc::downgrade(surface);
            let release_slot = slot.clone();
            let params = params.clone();
            let mut frame = [0u8; 65];
            frame[..64].copy_from_slice(release.as_bytes());
            frame[64] = b'\r';
            let handoff = Box::new(move || {
                let daemon = weak_daemon.upgrade().ok_or_else(failed)?;
                let surface = weak_surface.upgrade().ok_or_else(failed)?;
                let claim = claim_create(&daemon, &params, pid, creator_pane)?;
                let deadline = Instant::now() + Duration::from_secs(4);
                loop {
                    if Caller::from_peer(Some(surface.pid)).ok() != Some(child)
                        || Instant::now() >= deadline
                    {
                        return Err(Refusal(
                            "slot_child_unavailable",
                            "The published Claude child did not reach its private release point.",
                        ));
                    }
                    let waiting = surface.parser.try_lock().ok().is_some_and(|parser| {
                        parser
                            .screen()
                            .contents()
                            .lines()
                            .any(|line| line.trim() == "CYS_GOVERNED_CLAUDE_RELEASE_READY")
                    });
                    if waiting {
                        claim.recheck()?;
                        return surface
                            .write_tx
                            .try_send_slot_release(&release_slot, frame, move || {
                                claim.recheck().is_ok()
                                    && Caller::from_peer(Some(child.pid)).ok() == Some(child)
                            })
                            .map_err(|_| failed());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            Ok(Arc::new(BootstrapReceipt {
                surface: id,
                boot,
                nonce: nonce.clone(),
                reservation: claim.reservation.clone(),
                operator: claim.launch.operator,
                activation: Mutex::new(create::Activation::new(
                    id,
                    boot,
                    nonce,
                    claim.launch.creator,
                    child,
                    pending_deadline,
                )),
                child,
                handoff: Mutex::new(Some(handoff)),
                lifecycle: Some(NativeLifecycle {
                    slot,
                    path,
                    deadline: pending_deadline,
                    executable: claude,
                    hook: bootstrap,
                    registration: claim.launch.registration.clone(),
                    settings_sha256,
                    startup,
                }),
            }))
        };
    let mut prepared = None;
    let created = daemon.create_surface_using(
        Some(cwd.into()),
        Some("governed Claude".into()),
        params["title"].as_str().map(str::to_owned),
        Some(role.into()),
        40,
        140,
        &[],
        Some(profile.clone()),
        Some(GovernedPty {
            id,
            command,
            slot: publication_slot,
            prepare: Box::new(|surface| {
                prepared = Some(
                    prepare_receipt(surface).map_err(|refusal: Refusal| refusal.1.to_owned())?,
                );
                Ok(())
            }),
        }),
    );

    if created.is_err() {
        let _ = std::fs::remove_file(&pending_file);
        return Err(failed());
    }
    prepared.ok_or_else(failed)
}

#[cfg(all(test, unix))]
pub(crate) fn publish_bootstrap_fixture(daemon: &Daemon, registration: Value, creator_pid: u32) {
    use std::num::NonZeroU64;

    let registration: Slot = serde_json::from_value(registration).unwrap();
    let creator = Caller::from_peer(Some(creator_pid)).ok().unwrap();
    let key = create::LaunchKey {
        role: registration.allowed_roles[0].clone(),
        slot: registration.slot_id.clone(),
        lease: NonZeroU64::new(registration.lease_generation).unwrap(),
    };
    let plan = GovernedLaunchPlan {
        plan: Value::Null,
        registration,
        creator,
        operator: Operator::Local,
    };
    let child = Caller {
        pid: u32::MAX,
        start: 1,
    };
    let runtime = Arc::new(BootstrapReceipt {
        surface: 42,
        boot: 7,
        nonce: "fixture-issued-nonce".into(),
        reservation: "fixture-issued-reservation".into(),
        operator: plan.operator,
        activation: Mutex::new(create::Activation::new(
            42,
            7,
            "fixture-issued-nonce".into(),
            creator,
            child,
            Instant::now() + Duration::from_secs(120),
        )),
        child,
        handoff: Mutex::new(Some(Box::new(|| Ok(())))),
        lifecycle: None,
    });
    assert!(daemon
        .claude_slot_launches
        .lock()
        .unwrap()
        .records
        .create(&key, &plan, || Ok(runtime))
        .is_ok());
}

/// Approve only a previously published governed create. This endpoint does not
/// accept environment, command, or process identity claims from the client.
pub(crate) fn bootstrap(
    daemon: &Daemon,
    params: &Value,
    pid: Option<u32>,
    in_pane: Option<u64>,
) -> Result<Value, Refusal> {
    let refused = || {
        Refusal(
            "slot_bootstrap_unissued",
            "Claude slot bootstrap has no matching daemon-issued launch receipt.",
        )
    };
    let surface = params["surface_id"]
        .as_u64()
        .filter(|id| *id != 0)
        .ok_or_else(refused)?;
    let boot = params["boot_generation"]
        .as_u64()
        .filter(|id| *id != 0)
        .ok_or_else(refused)?;
    let reservation = params["reservation"].as_str().ok_or_else(refused)?;
    let nonce = params["boot_nonce"].as_str().ok_or_else(refused)?;
    let caller = Caller::from_peer(pid).map_err(|_| refused())?;
    let receipt = daemon
        .claude_slot_launches
        .lock()
        .map_err(|_| refused())?
        .records
        .find_receipt(|entry| entry.surface == surface && entry.reservation == reservation)
        .cloned()
        .ok_or_else(refused)?;
    if !receipt.operator.is_current(daemon, in_pane) {
        return Err(refused());
    }
    {
        let mut activation = receipt.activation.lock().map_err(|_| refused())?;
        let now = Instant::now();
        if !activation.approve(now, caller, surface, boot, nonce)
            || !activation.take(now, receipt.child, surface, boot)
        {
            return Err(refused());
        }
    }
    let handoff = receipt
        .handoff
        .lock()
        .map_err(|_| refused())?
        .take()
        .ok_or_else(refused)?;
    handoff()?;
    Ok(json!({"surface_id": surface, "boot_generation": boot, "state": "pending"}))
}

#[derive(Default)]
pub(crate) struct Reservations(HashMap<String, Reservation>);

impl Reservations {
    fn issue(
        &mut self,
        caller: Caller,
        operator: Operator,
        plan: Value,
        registration: &Slot,
    ) -> Result<Value, Refusal> {
        let now = Instant::now();
        self.0.retain(|_, entry| entry.expires > now);
        if let Some((reservation, _)) = self.0.iter().find(|(_, entry)| {
            entry.caller == caller
                && entry.operator == operator
                && entry.plan == plan
                && &entry.registration == registration
        }) {
            return Ok(with_reservation(plan, reservation.clone()));
        }
        if self.0.len() >= MAX_RESERVATIONS {
            return Err(Refusal(
                "slot_busy",
                "Claude slot admission is busy. Retry after the current reservations expire.",
            ));
        }
        let token = crate::channels::random_token_hex().map_err(|_| {
            Refusal(
                "slot_busy",
                "Claude slot admission could not allocate a reservation.",
            )
        })?;
        if self.0.contains_key(&token) {
            return Err(Refusal(
                "slot_busy",
                "Claude slot admission could not allocate a reservation.",
            ));
        }
        self.0.insert(
            token.clone(),
            Reservation {
                caller,
                operator,
                expires: now + RESERVATION_TTL,
                plan: plan.clone(),
                registration: registration.clone(),
            },
        );
        Ok(with_reservation(plan, token))
    }
}

fn with_reservation(mut plan: Value, token: String) -> Value {
    plan["reservation"] = Value::String(token);
    plan
}

fn daemon_lane(socket: &Path) -> String {
    socket
        .to_string_lossy()
        .split(['/', '\\'])
        .rev()
        .find_map(|component| {
            let name = component.strip_suffix(".sock").unwrap_or(component);
            name.strip_prefix("cys-dept-").filter(|lane| is_id(lane))
        })
        .unwrap_or("base")
        .to_owned()
}

fn read_snapshot(socket: &Path) -> io::Result<Snapshot> {
    // The configured daemon state root is authoritative. The registry name is
    // fixed, and the file is read without following links relative to that root.
    let root = open_registry_root(socket)?;
    read_snapshot_at(socket, &root)
}

fn open_registry_root(socket: &Path) -> io::Result<OpenDirectory> {
    OpenDirectory::open(&state_dir(socket).canonicalize()?)
}

fn read_snapshot_at(socket: &Path, root: &OpenDirectory) -> io::Result<Snapshot> {
    let file = identity::open_registry(root, wire::FILE_NAME)?;
    let mut bytes = Vec::new();
    file.take(MAX_REGISTRY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(wire::invalid("oversized Claude slot registry"));
    }
    let registry = wire::decode(&bytes)?;
    if registry.lane != daemon_lane(socket) {
        return Err(wire::invalid("Claude slot registry has the wrong lane"));
    }
    Ok(registry)
}

struct OpenLaunchDirectories {
    runtime: OpenDirectory,
    working: OpenDirectory,
}

fn directory_mismatch() -> Refusal {
    Refusal(
        "slot_directory_mismatch",
        "Claude slot directory identity could not be verified.",
    )
}

fn unprepared_cwd() -> Refusal {
    Refusal(
        "slot_trust_unprepared",
        "Claude slot trust is unprepared for this folder. Ask the lane head to prepare it.",
    )
}

impl OpenLaunchDirectories {
    fn open(slot: &Slot, cwd: &str) -> Result<Self, Refusal> {
        let runtime = OpenDirectory::open(Path::new(&slot.canonical_directory))
            .map_err(|_| directory_mismatch())?;
        let working = OpenDirectory::open(Path::new(cwd)).map_err(|_| unprepared_cwd())?;
        if working.identity != slot.trusted_cwd {
            return Err(unprepared_cwd());
        }
        if runtime.identity.canonical_directory != slot.canonical_directory
            || runtime.identity.directory_fingerprint != slot.directory_fingerprint
        {
            return Err(directory_mismatch());
        }
        let opened = Self { runtime, working };
        opened.recheck()?;
        Ok(opened)
    }

    fn recheck(&self) -> Result<(), Refusal> {
        self.runtime
            .recheck()
            .and_then(|()| self.working.recheck())
            .map_err(|_| directory_mismatch())
    }
}

pub(crate) struct ValidatedClaim {
    directories: OpenLaunchDirectories,
    registry_root: OpenDirectory,
    _publication_lock: File,
    expires: Instant,
    launch: GovernedLaunchPlan,
    reservation: String,
}

impl ValidatedClaim {
    pub(crate) fn recheck(&self) -> Result<(), Refusal> {
        if self.expires <= Instant::now() {
            return Err(Refusal(
                "slot_reservation_mismatch",
                "The Claude slot reservation expired before handoff.",
            ));
        }
        self.registry_root
            .recheck()
            .map_err(|_| coordination_unavailable())?;
        self.directories.recheck()?;
        let settings = profile::settings_bytes(&self.directories.runtime)?;
        if self.launch.plan["slot_settings_sha256"] != profile::digest(&settings) {
            return Err(Refusal(
                "slot_hooks_changed",
                "Claude slot settings changed after prepare. Prepare the launch again.",
            ));
        }
        Ok(())
    }
}

fn coordination_unavailable() -> Refusal {
    Refusal(
        "slot_registry_coordination_unavailable",
        "Claude slot handoff cannot verify the registry publisher's coordination lock.",
    )
}

fn slot_plan(slot: &Slot, lane: &str, role: &str, cwd: &str) -> Result<Value, Refusal> {
    slot_plan_with_directories(slot, lane, role, cwd).map(|(plan, _)| plan)
}

fn slot_plan_with_directories(
    slot: &Slot,
    lane: &str,
    role: &str,
    cwd: &str,
) -> Result<(Value, OpenLaunchDirectories), Refusal> {
    if !slot.allowed_roles.iter().any(|allowed| allowed == role) {
        return Err(Refusal(
            "slot_role_denied",
            "This role has no grant for the requested Claude slot.",
        ));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| {
            Refusal(
                "slot_account_unavailable",
                "Claude slot enrollment validity could not be checked.",
            )
        })?
        .as_secs();
    if now >= slot.account_binding.valid_until_unix_seconds {
        return Err(Refusal(
            "slot_account_unavailable",
            "Claude slot enrollment is unavailable or expired.",
        ));
    }
    if !slot.trust_prepared {
        return Err(unprepared_cwd());
    }
    let directories = OpenLaunchDirectories::open(slot, cwd)?;
    let plan = json!({
        "lane": lane, "role": role, "slot_id": slot.slot_id,
        "lease_generation": slot.lease_generation,
        "canonical_directory": slot.canonical_directory,
        "directory_fingerprint": slot.directory_fingerprint,
        "expected_account_id": slot.expected_account.account_id,
        "expected_organization_id": slot.expected_account.organization_id,
        "cwd": directories.working.identity.canonical_directory, "adapter": "claude",
    });
    Ok((plan, directories))
}

fn prepared_plan(
    slot: &Slot,
    lane: &str,
    role: &str,
    cwd: &str,
) -> Result<(Value, OpenLaunchDirectories), Refusal> {
    let (mut plan, directories) = slot_plan_with_directories(slot, lane, role, cwd)?;
    let pack = cys::pack::pack_dir();
    plan["slot_settings_sha256"] = json!(profile::verified_settings(&directories.runtime, &pack)?);
    plan["profile_notice"] = json!(profile::lane_notice(&pack)?);
    plan["model"] = json!(create::governed_model(role));
    Ok((plan, directories))
}

pub(crate) fn prepare(
    daemon: &Daemon,
    params: &Value,
    pid: Option<u32>,
    operator: Option<Operator>,
) -> Result<Value, Refusal> {
    let Some(operator) = operator else {
        return Err(Refusal(
            "slot_operator_denied",
            "Claude slot launch requires a verified local operator.",
        ));
    };
    let caller = Caller::from_peer(pid)?;
    let bad_params = || {
        Refusal("invalid_params", "Claude slot admission needs a slot, role, approved folder, and the built-in Claude adapter.")
    };
    let slot_id = params["slot_id"]
        .as_str()
        .filter(|value| is_id(value))
        .ok_or_else(bad_params)?;
    let role = params["role"]
        .as_str()
        .filter(|value| is_id(value))
        .ok_or_else(bad_params)?;
    let cwd = params["cwd"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(bad_params)?;
    if params["adapter"] != "claude" {
        return Err(bad_params());
    }
    let registry = read_snapshot(&daemon.socket_path).map_err(|_| {
        Refusal(
            "slot_registry_unavailable",
            "The trusted Claude slot registry could not be verified.",
        )
    })?;
    let slot = registry
        .slots
        .iter()
        .find(|row| row.slot_id == slot_id)
        .ok_or(Refusal(
            "slot_unknown",
            "Claude slot is not registered in this lane.",
        ))?;
    let (plan, _) = prepared_plan(slot, &registry.lane, role, cwd)?;
    let mut reservations = daemon.claude_slot_reservations.lock().map_err(|_| {
        Refusal(
            "slot_busy",
            "Claude slot admission is currently unavailable.",
        )
    })?;
    reservations.issue(caller, operator, plan, slot)
}

/// Validate the claim without allocating a pane. The eventual allocation must
/// still consume the reservation atomically before publishing the role.
pub(crate) fn claim_create(
    daemon: &Daemon,
    params: &Value,
    pid: Option<u32>,
    in_pane: Option<u64>,
) -> Result<ValidatedClaim, Refusal> {
    if [
        "cmd",
        "claude_config_dir",
        "config_dir_trusted",
        "claude_slot_provenance",
        "idempotency_key",
    ]
    .iter()
    .any(|field| params.get(field).is_some())
        || params
            .get("env")
            .is_some_and(|env| !env.as_object().is_some_and(|entries| entries.is_empty()))
    {
        return Err(Refusal(
            "slot_create_override",
            "A governed Claude launch cannot override its command, profile or environment.",
        ));
    }
    let caller = Caller::from_peer(pid)?;
    let mismatch = || {
        Refusal(
            "slot_reservation_mismatch",
            "The Claude slot reservation does not match this launch.",
        )
    };
    let token = params["claude_slot_reservation"]
        .as_str()
        .ok_or_else(mismatch)?;
    let (expected, plan, expires, operator) = {
        let reservations = daemon
            .claude_slot_reservations
            .lock()
            .map_err(|_| mismatch())?;
        let held = reservations.0.get(token).ok_or_else(mismatch)?;
        if held.caller != caller
            || held.expires <= Instant::now()
            || params["claude_slot_id"] != held.plan["slot_id"]
            || params["role"] != held.plan["role"]
            || params["expected_lease_generation"].as_u64()
                != Some(held.registration.lease_generation)
        {
            return Err(mismatch());
        }
        (
            held.registration.clone(),
            held.plan.clone(),
            held.expires,
            held.operator,
        )
    };
    if !operator.is_current(daemon, in_pane) {
        return Err(mismatch());
    }
    let changed = || {
        Refusal(
            "slot_registration_changed",
            "The Claude slot registration changed after prepare. Prepare the launch again.",
        )
    };
    let registry_root =
        open_registry_root(&daemon.socket_path).map_err(|_| coordination_unavailable())?;
    let publication_lock =
        identity::open_publication_lock(&registry_root).map_err(|_| coordination_unavailable())?;
    match publication_lock.try_lock_shared() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(Refusal(
                "slot_registry_busy",
                "Claude slot publication is in progress. Prepare the launch again after it completes.",
            ));
        }
        Err(TryLockError::Error(_)) => return Err(coordination_unavailable()),
    }
    let current = read_snapshot_at(&daemon.socket_path, &registry_root).map_err(|_| changed())?;
    let row = current
        .slots
        .iter()
        .find(|row| row.slot_id == expected.slot_id)
        .ok_or_else(changed)?;
    if row != &expected {
        return Err(changed());
    }
    let role = plan["role"].as_str().ok_or_else(mismatch)?;
    let cwd = params["cwd"].as_str().ok_or_else(mismatch)?;
    let (live_plan, directories) = prepared_plan(row, &current.lane, role, cwd)?;
    if live_plan != plan {
        return Err(mismatch());
    }
    let claim = ValidatedClaim {
        directories,
        registry_root,
        _publication_lock: publication_lock,
        expires,
        launch: GovernedLaunchPlan {
            plan,
            registration: expected,
            creator: caller,
            operator,
        },
        reservation: token.to_owned(),
    };
    claim.recheck()?;
    Ok(claim)
}

/// A daemon must never let an offered tagged launch fall back to a legacy pane.
pub(crate) fn is_governed_create(params: &Value) -> bool {
    [
        "claude_slot_id",
        "expected_lease_generation",
        "claude_slot_reservation",
        "claude_slot_provenance",
    ]
    .iter()
    .any(|field| params.get(field).is_some())
}

pub(crate) fn observe_launches(daemon: &Daemon, processes: &sysinfo::System) {
    let now = Instant::now();
    let receipts: Vec<_> = match daemon.claude_slot_launches.try_lock() {
        Ok(launches) => launches.records.receipts().cloned().collect(),
        Err(_) => return,
    };
    for receipt in receipts {
        let Some(launch) = &receipt.lifecycle else {
            continue;
        };
        let elapsed = now >= launch.deadline;
        if !elapsed || launch.slot.allows_delivery() {
            if let Err(reason) = observe_launch(daemon, processes, &receipt, launch) {
                launch.slot.hold(reason);
            }
        }
        publish_hold(daemon, &launch.slot, &launch.path, elapsed);
    }
}

fn observe_launch(
    daemon: &Daemon,
    processes: &sysinfo::System,
    receipt: &BootstrapReceipt,
    launch: &NativeLifecycle,
) -> Result<(), readiness::HoldReason> {
    use readiness::HoldReason;
    if !launch.slot.allows_release() && !launch.slot.allows_delivery() {
        return Ok(());
    }
    let pane = daemon
        .get_surface(receipt.surface)
        .ok_or(HoldReason::WitnessLost)?;
    let pending = launch.slot.receipt().ok_or(HoldReason::ReceiptMismatch)?;
    let (registry_root, lane, directories) =
        live_registration(&daemon.socket_path, &launch.registration)?;
    verify_live_settings(&directories, &launch.settings_sha256)?;
    if pane
        .role
        .lock()
        .ok()
        .as_deref()
        .and_then(|role| role.as_deref())
        != Some(pending.scope.role.as_str())
    {
        return Err(HoldReason::WitnessLost);
    }
    let now = crate::state::now_epoch() as u64;
    let name = launch
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(HoldReason::ReceiptMismatch)?;
    let stored =
        identity::open_registry(&registry_root, name).map_err(|_| HoldReason::ReceiptMismatch)?;
    let mut bytes = Vec::new();
    stored
        .take(MAX_REGISTRY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| HoldReason::ReceiptMismatch)?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(HoldReason::ReceiptMismatch);
    }
    let observed =
        recover_gate(&bytes, &lane, name, now).map_err(|_| HoldReason::ReceiptMismatch)?;
    if observed.receipt() != &pending {
        return Err(HoldReason::ReceiptMismatch);
    }
    let mut startup = launch.startup.lock().map_err(|_| HoldReason::WitnessLost)?;
    startup.tick(
        &pane,
        &launch.slot,
        receipt.child,
        &launch.executable,
        processes,
        &launch.registration,
    )?;
    if let Some(proofs) = startup.proofs(pending, observed.receipt().clone()) {
        registry_root
            .recheck()
            .map_err(|_| HoldReason::DirectoryChanged)?;
        directories
            .recheck()
            .map_err(|_| HoldReason::DirectoryChanged)?;
        let _ = launch.slot.observe_durably(&launch.path, now, &proofs);
    }
    Ok(())
}

fn live_registration(
    socket: &Path,
    registration: &Slot,
) -> Result<(OpenDirectory, String, OpenLaunchDirectories), readiness::HoldReason> {
    use readiness::HoldReason;
    let root = open_registry_root(socket).map_err(|_| HoldReason::DirectoryChanged)?;
    let snapshot = read_snapshot_at(socket, &root).map_err(|_| HoldReason::LeaseChanged)?;
    if !snapshot.slots.contains(registration)
        || crate::state::now_epoch() as u64 >= registration.account_binding.valid_until_unix_seconds
    {
        return Err(HoldReason::LeaseChanged);
    }
    let directories =
        OpenLaunchDirectories::open(registration, &registration.trusted_cwd.canonical_directory)
            .map_err(|_| HoldReason::DirectoryChanged)?;
    root.recheck().map_err(|_| HoldReason::DirectoryChanged)?;
    Ok((root, snapshot.lane, directories))
}

fn verify_live_settings(
    directories: &OpenLaunchDirectories,
    expected: &str,
) -> Result<(), readiness::HoldReason> {
    let settings = profile::settings_bytes(&directories.runtime)
        .map_err(|_| readiness::HoldReason::DirectiveMismatch)?;
    if profile::digest(&settings) != expected {
        return Err(readiness::HoldReason::DirectiveMismatch);
    }
    Ok(())
}

pub(crate) fn record_directive_ack(
    daemon: &Daemon,
    pane: &crate::state::Surface,
    peer: Option<u32>,
    nonce: &str,
    source: &crate::state::AckSource,
) -> bool {
    let Some(slot) = pane.claude_slot.get() else {
        return false;
    };
    if let Ok(launches) = daemon.claude_slot_launches.lock() {
        if let Some(receipt) = launches
            .records
            .receipts()
            .find(|receipt| receipt.surface == pane.id)
        {
            if let Some(launch) = &receipt.lifecycle {
                if launch.slot.same_launch(slot) {
                    if let Ok(mut startup) = launch.startup.lock() {
                        startup.acknowledge(pane, receipt.child, peer, &launch.hook, nonce, source);
                    }
                }
            }
        }
    }
    true
}

fn recover_gate(bytes: &[u8], lane: &str, file: &str, now: u64) -> io::Result<readiness::Gate> {
    let gate = readiness::Gate::restore(bytes, now)?;
    let scope = &gate.receipt().scope;
    if scope.lane != lane || file != format!("claude-slot-launch-{}.json", scope.nonce_hash) {
        return Err(wire::invalid(
            "Claude launch receipt has the wrong lane or filename",
        ));
    }
    Ok(gate)
}

/// Load prior notices once at startup. Never attach a recovered gate to a new
/// surface: its readiness proof belonged to a different daemon incarnation.
#[derive(Default)]
pub(crate) struct RecoveredLaunches(Vec<(PathBuf, delivery::SurfaceSlot, Instant)>);

fn read_launch_records(daemon: &Daemon, accept: impl Fn(&readiness::LaunchScope) -> bool) -> Vec<(PathBuf, readiness::Gate)> {
    let Ok(root) = open_registry_root(&daemon.socket_path) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&root.identity.canonical_directory) else {
        return Vec::new();
    };
    let lane = daemon_lane(&daemon.socket_path);
    let wall = crate::state::now_epoch() as u64;
    let mut launches = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(digest) = name
            .strip_prefix("claude-slot-launch-")
            .and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(file) = identity::open_registry(&root, name) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file
            .take(MAX_REGISTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > MAX_REGISTRY_BYTES
        {
            continue;
        }
        let Ok(gate) = recover_gate(&bytes, &lane, name, wall) else {
            continue;
        };
        let scope = &gate.receipt().scope;
        if !accept(scope) {
            continue;
        }
        launches.push((
            Path::new(&root.identity.canonical_directory).join(name),
            gate,
        ));
    }
    launches
}

impl RecoveredLaunches {
    pub(crate) fn load(daemon: &Daemon) -> Self {
        let now = Instant::now();
        let wall = crate::state::now_epoch() as u64;
        let mut launches = Vec::new();
        let (committed, _) = recovery::startup_markers(daemon);
        for (path, gate) in read_launch_records(daemon, |scope| committed.get(&scope.role) == Some(&json!(scope))) {
            let (state, _, deadline) = gate.status();
            if state == "pending" || gate.pending_notice().is_some() {
                let remaining = deadline
                    .saturating_sub(wall)
                    .min(readiness::PENDING_SECONDS);
                launches.push((
                    path,
                    delivery::SurfaceSlot::new(Arc::new(Mutex::new(gate))),
                    now + Duration::from_secs(remaining),
                ));
            }
        }
        Self(launches)
    }

    pub(crate) fn tick(&mut self, daemon: &Daemon) {
        let now = Instant::now();
        self.0
            .retain(|(path, slot, deadline)| !publish_hold(daemon, slot, path, now >= *deadline));
    }
}

/// True once the notice is durable and its receipt no longer needs replay.
fn publish_hold(daemon: &Daemon, slot: &delivery::SurfaceSlot, path: &Path, elapsed: bool) -> bool {
    let Ok(Some(notice)) = slot.expire_durably(path, elapsed) else {
        return false;
    };
    let head = recovery::notice_recipient(daemon);
    let Some(head) = head else {
        return false;
    };
    let text = format!(
        "Claude slot {} for {} is held ({:?}). Ask the lane head to relaunch with --claude-slot {}.",
        notice.scope.slot, notice.scope.role, notice.reason, notice.scope.slot,
    );
    daemon
        .persist_claude_slot_notice(&notice.scope.nonce_hash, head, &text)
        .is_ok()
        && slot.acknowledge_notice(path, &notice).is_ok()
}
