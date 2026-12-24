//! v1 registry wire contract shared with the staged A4269 registrar.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

pub const FILE_NAME: &str = "claude-slots.v1.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub schema_version: u64,
    pub lane: String,
    pub slots: Vec<Slot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub slot_id: String,
    pub canonical_directory: String,
    pub directory_fingerprint: Fingerprint,
    pub lease_generation: u64,
    pub allowed_roles: Vec<String>,
    pub expected_account: ExpectedAccount,
    pub account_binding: AccountBinding,
    pub trust_prepared: bool,
    pub trusted_cwd: DirectoryIdentity,
    pub trust_policy_fingerprint: TrustPolicyFingerprint,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Fingerprint {
    Unix { dev: u64, ino: u64 },
    Windows { volume_serial: u64, file_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryIdentity {
    pub canonical_directory: String,
    pub directory_fingerprint: Fingerprint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedAccount {
    pub account_id: String,
    pub organization_id: String,
    pub status_identity: StatusIdentity,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusIdentity {
    pub email: String,
    pub organization: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountBinding {
    pub enrollment_ref: String,
    pub auth_artifact_generation: u64,
    pub valid_until_unix_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustPolicyFingerprint {
    pub generation: u64,
    pub sha256: String,
}

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(crate) fn is_lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, b'a'..=b'f'))
}

pub(crate) fn is_id(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && !value.chars().any(char::is_control)
}

fn path_parts_valid(parts: &str, separator: char) -> bool {
    parts
        .split(separator)
        .all(|part| !matches!(part, "" | "." | "..") && !part.contains('\0'))
}

pub(crate) fn unix_path_shape(path: &str) -> bool {
    path == "/"
        || path
            .strip_prefix('/')
            .is_some_and(|tail| path_parts_valid(tail, '/'))
}

/// The same rooted spelling is used for the handle walk and the vendor status frame.
pub(crate) fn windows_directory_spelling(path: &str) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    let normalized = if path.starts_with(r"\\?\") {
        Cow::Borrowed(path)
    } else if let Some(unc) = path.strip_prefix(r"\\") {
        Cow::Owned(format!(r"\\?\UNC\{unc}"))
    } else {
        Cow::Owned(format!(r"\\?\{path}"))
    };
    windows_path_shape(&normalized).then_some(normalized)
}

pub(crate) fn windows_path_shape(path: &str) -> bool {
    let Some(body) = path.strip_prefix(r"\\?\") else {
        return false;
    };
    if body.contains('/') || body.contains('\0') {
        return false;
    }
    if let Some(unc) = body.strip_prefix(r"UNC\") {
        let unc = unc.strip_suffix('\\').unwrap_or(unc);
        return unc.split('\\').count() >= 2 && path_parts_valid(unc, '\\');
    }
    match body.as_bytes() {
        [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic() => {
            body.len() == 3 || path_parts_valid(&body[3..], '\\')
        }
        _ => false,
    }
}

impl Fingerprint {
    fn same_platform(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    fn valid_for(&self, path: &str) -> bool {
        match self {
            Self::Unix { .. } => unix_path_shape(path),
            Self::Windows { file_id, .. } => windows_path_shape(path) && is_lower_hex(file_id, 32),
        }
    }
}

impl Snapshot {
    pub(crate) fn validate(&self) -> io::Result<()> {
        if self.schema_version != 1 || !is_id(&self.lane) {
            return Err(invalid("invalid registry version or lane"));
        }
        let mut ids = BTreeSet::new();
        let mut account_ids = BTreeMap::new();
        for slot in &self.slots {
            if !ids.insert(slot.slot_id.as_str()) || !is_id(&slot.slot_id) {
                return Err(invalid("invalid or duplicate slot ID"));
            }
            slot.validate()
                .map_err(|error| invalid(format!("slot {}: {error}", slot.slot_id)))?;
            if !slot
                .directory_fingerprint
                .same_platform(&self.slots[0].directory_fingerprint)
            {
                return Err(invalid("mixed registry platforms"));
            }
            let account = &slot.expected_account;
            let enrolled = (&account.account_id, &account.organization_id);
            if let Some(prior) = account_ids.insert(&account.status_identity, enrolled) {
                if prior != enrolled {
                    return Err(invalid("ambiguous authenticated status identity"));
                }
            }
        }
        Ok(())
    }
}

impl Slot {
    fn validate(&self) -> io::Result<()> {
        let roles: BTreeSet<_> = self.allowed_roles.iter().collect();
        if roles.is_empty()
            || roles.len() != self.allowed_roles.len()
            || roles.iter().any(|r| !is_id(r))
        {
            return Err(invalid("allowed roles must be nonempty, unique IDs"));
        }
        if !self
            .directory_fingerprint
            .valid_for(&self.canonical_directory)
            || !self
                .trusted_cwd
                .directory_fingerprint
                .valid_for(&self.trusted_cwd.canonical_directory)
            || !self
                .directory_fingerprint
                .same_platform(&self.trusted_cwd.directory_fingerprint)
        {
            return Err(invalid(
                "invalid directory path, fingerprint or mixed platform",
            ));
        }
        let a = &self.expected_account;
        let observed = &a.status_identity;
        if [
            &a.account_id,
            &a.organization_id,
            &observed.email,
            &observed.organization,
        ]
        .iter()
        .any(|id| !is_id(id))
        {
            return Err(invalid(
                "missing or invalid enrolled or observed account identity",
            ));
        }
        let binding = &self.account_binding;
        let policy = &self.trust_policy_fingerprint;
        if self.lease_generation == 0
            || !is_id(&binding.enrollment_ref)
            || binding.auth_artifact_generation == 0
            || binding.valid_until_unix_seconds == 0
            || policy.generation == 0
            || !is_lower_hex(&policy.sha256, 64)
        {
            return Err(invalid(
                "invalid lease, enrollment binding or trust fingerprint",
            ));
        }
        Ok(())
    }
}

/// Decode the v1 wire shape on any host. Publication separately measures local handles.
pub fn decode(bytes: &[u8]) -> io::Result<Snapshot> {
    let record: Snapshot = serde_json::from_slice(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    record.validate()?;
    Ok(record)
}
