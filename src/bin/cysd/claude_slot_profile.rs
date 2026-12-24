//! Read-only validation of the profile which the direct Claude argv will load.

use super::{create, identity, OpenDirectory, Refusal, MAX_REGISTRY_BYTES};
use cys::pack::{
    hook_command_for, hook_entry_timeout, hook_timeout_satisfied, read_start_live, StartRead,
};
use cys::repair::boot_critical::{governed_slot_hooks, SlotHook};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

fn missing_hooks() -> Refusal {
    Refusal("slot_hooks_unprepared", "Claude slot profile is missing required lane hooks. Ask the lane head to prepare its settings before launch.")
}

pub(super) fn settings_bytes(runtime: &OpenDirectory) -> Result<Vec<u8>, Refusal> {
    let file = identity::open_registry(runtime, "settings.json").map_err(|_| missing_hooks())?;
    let mut bytes = Vec::new();
    file.take(MAX_REGISTRY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| missing_hooks())?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(missing_hooks());
    }
    runtime.recheck().map_err(|_| missing_hooks())?;
    Ok(bytes)
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn requirements(pack: &Path) -> Result<Vec<SlotHook>, Refusal> {
    let source = read_start_live(&pack.join("bin/javis_preflight.py"));
    governed_slot_hooks(&source.text().ok_or_else(missing_hooks)?).map_err(|_| missing_hooks())
}

pub(super) fn verified_settings(runtime: &OpenDirectory, pack: &Path) -> Result<String, Refusal> {
    let bytes = settings_bytes(runtime)?;
    let settings: Value = serde_json::from_slice(&bytes).map_err(|_| missing_hooks())?;
    if !settings.is_object()
        || ["disableAllHooks", "allowManagedHooksOnly"]
            .iter()
            .any(|key| settings.get(key).is_some_and(|value| value != false))
    {
        return Err(missing_hooks());
    }
    for requirement in requirements(pack)? {
        if !pack.join("hooks").join(&requirement.script).is_file()
            || !registered(&settings, pack, &requirement)
        {
            return Err(missing_hooks());
        }
    }
    Ok(digest(&bytes))
}

fn registered(settings: &Value, pack: &Path, requirement: &SlotHook) -> bool {
    let command = hook_command_for(pack, &requirement.script);
    settings["hooks"][&requirement.event]
        .as_array()
        .is_some_and(|groups| {
            groups.iter().any(|group| {
                let matcher = match group.get("matcher") {
                    None => "",
                    Some(value) => match value.as_str() {
                        Some(matcher) => matcher,
                        None => return false,
                    },
                };
                matcher == requirement.matcher
                    && group["hooks"].as_array().is_some_and(|entries| {
                        entries.iter().any(|entry| {
                            entry["type"] == "command"
                                && entry["command"] == command
                                && entry.get("if").is_none()
                                && entry.get("async").is_none_or(|value| value == false)
                                && hook_timeout_satisfied(
                                    hook_entry_timeout(entry),
                                    requirement.timeout,
                                )
                        })
                    })
            })
        })
}

pub(super) fn lane_notice(pack: &Path) -> Result<Option<String>, Refusal> {
    let invalid = || {
        Refusal("slot_lane_adapter_unreadable", "The lane Claude adapter options could not be read. Ask the lane head to check agents.json.")
    };
    match read_start_live(&pack.join("agents.json")) {
        StartRead::Missing => Ok(None),
        StartRead::Bytes(bytes) => {
            let adapter: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            let command = adapter["claude"]["cmd"].as_str().unwrap_or_default();
            cys::approval_tokenize(command).ok_or_else(invalid)?;
            Ok(create::lane_options_notice(command))
        }
        StartRead::Unreadable(_) => Err(invalid()),
    }
}
