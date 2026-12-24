//! Keep the legacy automatic recovery paths away from an account-bound seat.

use super::readiness::LaunchScope;
use crate::state::{state_dir, Daemon};
use serde_json::{Map, Value};
use std::{io, path::Path};

pub(super) struct RecoveryNotice {
    role: String,
    slot: Option<String>,
}

pub(super) fn notice_recipient(daemon: &Daemon) -> Option<u64> {
    let roles = daemon.roles.lock().ok()?;
    roles.get("master").or_else(|| roles.get("cso")).copied()
}

fn fence(daemon: &Daemon, role: &str, slot: Option<&str>, notice_id: String) {
    daemon.tombstones.lock().unwrap().insert(role.to_owned());
    daemon
        .claude_slot_launches
        .lock()
        .unwrap()
        .recovery_notices
        .entry(notice_id)
        .or_insert_with(|| RecoveryNotice {
            role: role.into(),
            slot: slot.map(str::to_owned),
        });
}

pub(crate) fn fence_automatic_recovery(daemon: &Daemon, scope: Option<&LaunchScope>) -> bool {
    let Some(scope) = scope else {
        return false;
    };
    fence(
        daemon,
        &scope.role,
        Some(&scope.slot),
        scope.nonce_hash.clone(),
    );
    true
}

pub(crate) fn flush_recovery_notices(daemon: &Daemon) {
    let Some(recipient) = notice_recipient(daemon) else {
        return;
    };
    let pending = std::mem::take(&mut daemon.claude_slot_launches.lock().unwrap().recovery_notices);
    for (id, notice) in pending {
        let text = match notice.slot.as_deref() {
            Some(slot) => format!("Automatic recovery skipped {} on Claude slot {slot}. Ask the lane head to relaunch with --claude-slot {slot}.", notice.role),
            None => format!("Automatic recovery skipped {} because its Claude slot provenance was unreadable. Ask the lane head to verify the slot and relaunch with --claude-slot <slot>.", notice.role),
        };
        if daemon
            .persist_claude_slot_notice(&id, recipient, &text)
            .is_err()
        {
            daemon
                .claude_slot_launches
                .lock()
                .unwrap()
                .recovery_notices
                .entry(id)
                .or_insert(notice);
        }
    }
}

fn topology(daemon: &Daemon) -> Option<Value> {
    let raw = cys::pack::read_start_live(&state_dir(&daemon.socket_path).join("topology.json"));
    serde_json::from_slice(&raw.bytes()?).ok()
}

/// A null disposition records a later ordinary launch of a previously governed role.
fn recovery_markers(snapshot: &Value) -> Map<String, Value> {
    let mut markers = snapshot["governed_recovery"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    for entry in snapshot["entries"].as_array().into_iter().flatten() {
        if let (Some(role), Some(marker)) = (entry["role"].as_str(), entry.get("claude_slot")) {
            // An explicitly present but unreadable slot must still fence Phoenix.
            let marker = if marker.is_null() {
                Value::Bool(false)
            } else {
                marker.clone()
            };
            markers.insert(role.to_owned(), marker);
        }
    }
    markers
}

// The final rename commits the topology and its recovery disposition together.
// Each update stages the other name so an interrupted update cannot change
// the meaning of the previously durable journal. Neither staging file is a launch receipt.
const JOURNAL: &str = "claude-slot-dispositions.json";
const STAGES: [&str; 2] = [".claude-slot-topology-a", ".claude-slot-topology-b"];

#[derive(serde::Deserialize)]
struct Transition {
    generation: u64,
    before: Map<String, Value>,
    after: Map<String, Value>,
}

pub(crate) struct Dispositions {
    pub(crate) current: Map<String, Value>,
    generation: Option<u64>, // Some(0) is absent; None forbids both bank writes.
}

impl Dispositions {
    pub(crate) fn load(dir: &Path, snapshot: &Value) -> Self {
        use cys::pack::StartRead;
        let fallback = |generation| Self { current: recovery_markers(snapshot), generation };
        let change = match cys::pack::read_start_meta(&dir.join(JOURNAL)) {
            StartRead::Missing => return fallback(Some(0)),
            StartRead::Bytes(bytes) => serde_json::from_slice::<Transition>(&bytes).ok(),
            StartRead::Unreadable(_) => None,
        };
        let Some(change) = change.filter(|c| c.generation != 0) else { return fallback(None) };
        let current =
            match std::fs::symlink_metadata(dir.join(STAGES[(change.generation % 2) as usize])) {
                Ok(_) => change.before,
                Err(e) if e.kind() == io::ErrorKind::NotFound => change.after,
                Err(_) => return fallback(None),
            };
        Self {
            current,
            generation: Some(change.generation),
        }
    }

    pub(crate) fn unknown(&self) -> bool {
        self.generation.is_none()
    }

    pub(crate) fn write(
        self,
        dir: &Path,
        next: &Map<String, Value>,
        topology: &str,
    ) -> io::Result<()> {
        let previous = self.generation.ok_or_else(|| io::Error::other("Claude slot disposition authority is unreadable"))?;
        if self.current == *next && (previous != 0 || next.is_empty()) {
            return crate::governance::write_json_atomic(dir, "topology.json", topology);
        }
        let generation = previous
            .checked_add(1)
            .ok_or_else(|| io::Error::other("topology generation exhausted"))?;
        let staged = dir.join(STAGES[(generation % 2) as usize]);
        cys::pack::write_atomic_durable(&staged, topology.as_bytes())?;
        let journal =
            serde_json::json!({"generation": generation, "before": self.current, "after": next});
        cys::pack::write_atomic_durable(&dir.join(JOURNAL), &serde_json::to_vec(&journal)?)?;
        // Never unlink a selected stage on an error: its presence preserves "before".
        std::fs::rename(staged, dir.join("topology.json"))?;
        // Match the existing topology writer’s directory-sync policy on this platform.
        if let Ok(parent) = std::fs::File::open(dir) {
            let _ = parent.sync_all();
        }
        Ok(())
    }
}

pub(super) fn startup_markers(daemon: &Daemon) -> (Map<String, Value>, bool) {
    observed_markers(daemon, true)
}

/// Manual creation requires governed evidence to refuse; a desired role name alone is insufficient.
pub(crate) fn ordinary_spawn_fences(daemon: &Daemon) -> std::collections::BTreeSet<String> {
    let (markers, unknown) = observed_markers(daemon, false);
    if !unknown { return Default::default(); }
    markers.into_iter().filter_map(|(role, value)| (!value.is_null()).then_some(role)).collect()
}

fn observed_markers(daemon: &Daemon, automatic: bool) -> (Map<String, Value>, bool) {
    let snapshot = topology(daemon).unwrap_or(Value::Null);
    let dir = state_dir(&daemon.socket_path);
    let mut observed = Dispositions::load(&dir, &snapshot);
    if !automatic && !observed.unknown() { return (Map::new(), false); }
    // Startup readers do not own the topology writer lock. If the stage name
    // was recycled during the read, the monotonically increasing generation changed.
    let (mut markers, unknown) = loop {
        let check = Dispositions::load(&dir, &snapshot);
        if check.generation == observed.generation {
            let unknown = observed.unknown();
            break (observed.current, unknown);
        }
        observed = check;
    };
    let lane = super::daemon_lane(&daemon.socket_path);
    let mut fallback = std::collections::BTreeMap::<String, LaunchScope>::new();
    let mut remember = |scope: &LaunchScope| {
        if scope.lane == lane
            && super::is_id(&scope.role)
            && fallback
                .get(&scope.role)
                .is_none_or(|old| (old.lease, old.boot) < (scope.lease, scope.boot))
        {
            fallback.insert(scope.role.clone(), scope.clone());
        }
    };
    for rows in [&daemon.restored_queue, &daemon.restored_expired] {
        for row in rows.lock().unwrap().iter() {
            if let Ok(super::delivery::QueueStamp::Scoped { scope, .. }) =
                serde_json::from_value(row["claude_slot"].clone())
            {
                if row["role"] == scope.role {
                    remember(&scope);
                }
            }
        }
    }
    for (role, scope) in fallback {
        let legacy = !unknown && snapshot["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["role"] == role && e.get("claude_slot").is_none());
        markers.entry(role).or_insert_with(|| {
            if legacy {
                Value::Null
            } else {
                serde_json::json!(scope)
            }
        });
    }
    if unknown {
        // With no checked disposition, a name is a reason to hold recovery, never a launch grant.
        let mut hold = |role: &str| { markers.entry(role).or_insert(Value::Bool(false)); };
        if automatic {
            let roster = match cys::pack::read_start_meta(&dir.join("phoenix/desired_roster.json")) {
                // 0156-ROSTER: the restore program reads the copy of a roster that is gone; the hold reads the same names.
                cys::pack::StartRead::Missing => cys::pack::read_start_meta(&dir.join("phoenix/desired_roster.json.bak")),
                read => read,
            }.bytes()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or(Value::Null);
            for (role, _) in roster["roster"].as_object().into_iter().flatten() { hold(role); }
            for entry in snapshot["entries"].as_array().into_iter().flatten() {
                if let Some(role) = entry["role"].as_str() { hold(role); }
            }
        } else {
            for seat in daemon.surfaces.lock().unwrap().values() {
                if let Some(slot) = seat.claude_slot.get() { hold(&slot.scope().role); }
            }
        }
        for (_, gate) in super::read_launch_records(daemon, |_| true) { hold(&gate.receipt().scope.role); }
    }
    (markers, unknown)
}

pub(crate) fn fence_startup_recovery(daemon: &Daemon) {
    let (markers, unknown) = startup_markers(daemon);
    let mut changed = false;
    for (role, marker) in &markers {
        if marker.is_null() || !super::is_id(role) {
            continue;
        }
        let role = role.as_str();
        if daemon
            .roles
            .lock()
            .ok()
            .is_some_and(|roles| roles.contains_key(role))
        {
            continue;
        }
        if let Ok(scope) = serde_json::from_value::<LaunchScope>(marker.clone()) {
            if scope.role == role
                && scope.lane == super::daemon_lane(&daemon.socket_path)
                && scope.lease > 0
                && scope.nonce_hash.len() == 64
                && scope
                    .nonce_hash
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                changed |= fence_automatic_recovery(daemon, Some(&scope));
                continue;
            }
        }
        let slot = marker["slot"].as_str().filter(|slot| super::is_id(slot));
        let id = crate::delivery::digest_text(&format!(
            "unreadable-governed-provenance:{role}:{marker}"
        ));
        fence(daemon, role, slot, id);
        changed = true;
    }
    if changed {
        if let Err(error) = crate::governance::persist_topology_tombstones(daemon, &markers, unknown) {
            eprintln!("cysd: could not save Claude slot recovery tombstones: {error}");
        }
    }
}
