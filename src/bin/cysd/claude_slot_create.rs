use super::Caller;
use portable_pty::CommandBuilder;
use std::ffi::OsString;
use std::num::NonZeroU64;
use std::path::Path;
use std::time::Instant;

pub(super) fn governed_model(role: &str) -> Option<&'static str> {
    (role == "overseer" || role.starts_with("cso")).then_some("claude-haiku-5-5")
}

pub(super) fn governed_args(role: &str) -> Vec<String> {
    let mut args = vec![
        "--dangerously-skip-permissions".into(),
        "--setting-sources".into(),
        "user".into(),
    ];
    if let Some(model) = governed_model(role) {
        args.extend(["--model".into(), model.into()]);
    }
    args
}

pub(super) fn lane_options_notice(command: &str) -> Option<String> {
    let names: std::collections::BTreeSet<_> = cys::approval_tokenize(command)?
        .iter()
        .map(|word| word.split('=').next().unwrap_or(word))
        .filter(|name| {
            *name != "--dangerously-skip-permissions"
                && name.len() <= 64
                && name.strip_prefix('-').is_some_and(|part| {
                    !part.is_empty()
                        && part.bytes().any(|byte| byte.is_ascii_alphabetic())
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                })
        })
        .map(str::to_owned)
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "Claude slot uses its own profile. Lane command options omitted: {}.",
            names.into_iter().collect::<Vec<_>>().join(", ")
        )
    })
}

pub(super) fn governed_command(
    bootstrap: &Path,
    claude: &Path,
    profile: &str,
    release: &str,
    arguments: &[String],
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
) -> CommandBuilder {
    let mut builder = CommandBuilder::new(bootstrap);
    builder.env_clear();
    for (key, value) in inherited {
        if matches!(
            key.to_string_lossy().to_ascii_uppercase().as_str(),
            "PATH"
                | "HOME"
                | "USER"
                | "LOGNAME"
                | "USERPROFILE"
                | "LOCALAPPDATA"
                | "APPDATA"
                | "SYSTEMROOT"
                | "SYSTEMDRIVE"
                | "WINDIR"
                | "TEMP"
                | "TMP"
                | "TMPDIR"
                | "LANG"
                | "TZ"
                | "COMSPEC"
                | "PATHEXT"
        ) {
            builder.env(key, value);
        }
    }
    builder.arg("--internal-claude-slot-bootstrap");
    builder.arg(claude);
    builder.args(arguments);
    builder.env("CLAUDE_CONFIG_DIR", profile);
    builder.env("CYS_ACCOUNT_DIR", profile);
    builder.env("CYS_CLAUDE_SLOT_RELEASE", release);
    builder
}

#[derive(PartialEq, Eq)]
enum ActivationState {
    AwaitingEcho,
    Approved,
    Taken,
}

/// The authenticated creator acknowledges the exact returned receipt. The
/// daemon then permits exactly one activation by the child it actually spawned.
pub(super) struct Activation {
    surface: u64,
    boot: u64,
    nonce: String,
    creator: Caller,
    child: Caller,
    deadline: Instant,
    state: ActivationState,
}

impl Activation {
    pub(super) fn new(
        surface: u64,
        boot: u64,
        nonce: String,
        creator: Caller,
        child: Caller,
        deadline: Instant,
    ) -> Self {
        Self {
            surface,
            boot,
            nonce,
            creator,
            child,
            deadline,
            state: ActivationState::AwaitingEcho,
        }
    }

    pub(super) fn approve(
        &mut self,
        now: Instant,
        creator: Caller,
        surface: u64,
        boot: u64,
        nonce: &str,
    ) -> bool {
        if now >= self.deadline
            || self.state == ActivationState::Taken
            || self.creator != creator
            || self.surface != surface
            || self.boot != boot
            || self.nonce != nonce
        {
            return false;
        }
        self.state = ActivationState::Approved;
        true
    }

    pub(super) fn take(&mut self, now: Instant, child: Caller, surface: u64, boot: u64) -> bool {
        if now >= self.deadline
            || self.state != ActivationState::Approved
            || self.child != child
            || self.surface != surface
            || self.boot != boot
        {
            return false;
        }
        self.state = ActivationState::Taken;
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LaunchKey {
    pub role: String,
    pub slot: String,
    pub lease: NonZeroU64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CreateOutcome<Receipt> {
    Created(Receipt),
    Reused(Receipt),
}

struct Launch<Plan, Receipt> {
    key: LaunchKey,
    plan: Plan,
    receipt: Receipt,
}

/// Operates within one daemon lane. Its owner serializes create and holds the
/// role and the slot until explicit disposition, including across lease moves.
pub(super) struct CreateGuard<Plan, Receipt>(Vec<Launch<Plan, Receipt>>);

impl<Plan, Receipt> Default for CreateGuard<Plan, Receipt> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<Plan: Clone + Eq, Receipt: Clone> CreateGuard<Plan, Receipt> {
    pub(super) fn receipts(&self) -> impl Iterator<Item = &Receipt> {
        self.0.iter().map(|launch| &launch.receipt)
    }

    pub(super) fn retire_receipt(&mut self, closed: impl Fn(&Receipt) -> bool) {
        self.0.retain(|launch| !closed(&launch.receipt));
    }
    pub(super) fn find_receipt(
        &self,
        mut matches: impl FnMut(&Receipt) -> bool,
    ) -> Option<&Receipt> {
        self.0
            .iter()
            .find(|launch| matches(&launch.receipt))
            .map(|launch| &launch.receipt)
    }

    /// The factory must publish the pending record before returning a receipt.
    /// An error means it did not publish a pane or assume delivery authority.
    pub(super) fn create(
        &mut self,
        key: &LaunchKey,
        plan: &Plan,
        factory: impl FnOnce() -> Result<Receipt, &'static str>,
    ) -> Result<CreateOutcome<Receipt>, &'static str> {
        if let Some(active) = self
            .0
            .iter()
            .find(|launch| launch.key.role == key.role || launch.key.slot == key.slot)
        {
            return if &active.key == key && &active.plan == plan {
                Ok(CreateOutcome::Reused(active.receipt.clone()))
            } else {
                Err("slot_in_use")
            };
        }
        let receipt = factory()?;
        self.0.push(Launch {
            key: key.clone(),
            plan: plan.clone(),
            receipt: receipt.clone(),
        });
        Ok(CreateOutcome::Created(receipt))
    }
}
