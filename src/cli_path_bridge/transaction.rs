//! The Unix PATH repair transaction. All public-name changes are no-replace
//! moves between held directories. The state directory is installer-owned and
//! must be retained across repair, recovery and undo.

use super::{
    absolute_clean, check_directory, has_safe_acl, observe, open_at, open_directory, Identity,
    ObservedEntry, Plan, Tier, VerifiedExecutable, DIR_FLAGS,
};
use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const COMMAND: &CStr = c"cys";
const ACTIVE: &CStr = c"active";
const INTENT: &CStr = c"intent.json";
const STAGED: &CStr = c"staged";
const ANCHOR: &CStr = c"installed-anchor";
const PRIOR: &CStr = c"prior";
const REMOVED: &CStr = c"undo-capture";
const APPLIED: &CStr = c"applied";
const UNDO_INTENT: &CStr = c"undo-intent";
const CLOSED: &CStr = c"closed";
const MAX_INTENT_BYTES: u64 = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt(ReceiptKind);

#[derive(Clone, Debug, PartialEq, Eq)]
enum ReceiptKind {
    Adopted {
        generation: String,
        tier: Tier,
        directory: PathBuf,
        entry: ObservedEntry,
    },
    Installed(Intent),
}

impl Receipt {
    pub(super) fn directory(&self) -> PathBuf {
        match &self.0 {
            ReceiptKind::Adopted { directory, .. } => directory.clone(),
            ReceiptKind::Installed(intent) => path_from_bytes(&intent.directory),
        }
    }

    pub fn origin(&self) -> &'static str {
        match &self.0 {
            ReceiptKind::Adopted { .. } => "adopted_existing",
            ReceiptKind::Installed(intent) if intent.previous != ObservedEntry::Vacant => {
                "replaced_prior"
            }
            ReceiptKind::Installed(_) => "installed_new",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    AdoptedUnchanged,
    Installed { receipt: Receipt },
    Restored,
    RecoveryHeld { path: PathBuf },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Boundary {
    AfterIntent,
    BeforeCapture,
    AfterCapture,
    BeforePublish,
    AfterPublish,
    BeforeUndoCapture,
    AfterUndoCapture,
    BeforeRestore,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u8,
    generation: String,
    state_id: Identity,
    slot_id: Identity,
    directory: Vec<u8>,
    directory_id: Identity,
    tier: Tier,
    executable_id: Identity,
    previous: ObservedEntry,
    staged: ObservedEntry,
}

struct Journal<'a> {
    state_path: &'a Path,
    root: &'a File,
    slot: File,
    live: File,
    intent: Intent,
}

fn refused(detail: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, detail)
}

fn identity(file: &File) -> io::Result<Identity> {
    Ok(Identity::from_metadata(&file.metadata()?))
}

fn slot_name(generation: &str) -> io::Result<CString> {
    if generation.is_empty()
        || generation.len() > 64
        || !generation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid PATH repair generation",
        ));
    }
    Ok(CString::new(format!("generation-{generation}"))?)
}

fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsString::from_vec(bytes.to_vec()))
}

pub(super) fn private_directory(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o777 != 0o700 {
        return Err(refused("PATH repair state must be owned and private"));
    }
    check_directory(file, metadata.uid())
}

fn open_state(path: &Path) -> io::Result<File> {
    if !absolute_clean(path) {
        return Err(refused("PATH repair state must have an absolute directory"));
    }
    let state = open_directory(path, unsafe { libc::geteuid() })?;
    private_directory(&state)?;
    if unsafe { libc::flock(state.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(state)
}

fn open_slot(root: &File, name: &CStr) -> io::Result<File> {
    let slot = open_at(root.as_raw_fd(), name, DIR_FLAGS)?;
    private_directory(&slot)?;
    if identity(root)?.device != identity(&slot)?.device {
        return Err(refused(
            "PATH repair recovery directory is on a different filesystem",
        ));
    }
    Ok(slot)
}

fn create_slot(root: &File, name: &CStr) -> io::Result<File> {
    if unsafe { libc::mkdirat(root.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(io::Error::last_os_error());
    }
    root.sync_all()?;
    open_slot(root, name)
}

fn open_live(path: &Path, tier: Tier, expected: Identity) -> io::Result<File> {
    let caller = unsafe { libc::geteuid() };
    if !absolute_clean(path)
        || (tier == Tier::Protected && (caller != 0 || path != Path::new(super::PROTECTED)))
    {
        return Err(refused(
            "PATH repair destination is outside its authorized directory",
        ));
    }
    let live = open_directory(path, caller)?;
    if live.metadata()?.uid() != caller || identity(&live)? != expected {
        return Err(refused("PATH repair destination changed"));
    }
    Ok(live)
}

pub(super) fn open_private_record(parent: &File, name: &CStr) -> io::Result<File> {
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    let file = open_at(parent.as_raw_fd(), name, flags)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o777 != 0o600
        || !has_safe_acl(&file)
    {
        return Err(refused("PATH repair journal file is not private"));
    }
    Ok(file)
}

pub(super) fn write_record(parent: &File, name: &CStr, bytes: &[u8]) -> io::Result<()> {
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags,
            0o600 as libc::c_int,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes)?;
    file.sync_all()?;
    parent.sync_all()
}

fn marker(parent: &File, name: &CStr) -> io::Result<bool> {
    match open_private_record(parent, name) {
        Ok(file) if file.metadata()?.len() == 0 => Ok(true),
        Ok(_) => Err(refused("PATH repair marker content is invalid")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn mark(parent: &File, name: &CStr) -> io::Result<()> {
    if !marker(parent, name)? {
        write_record(parent, name, b"")?;
    }
    Ok(())
}

fn same_record(parent: &File, name: &CStr, intent_directory: &File) -> io::Result<bool> {
    let found = match open_private_record(parent, name) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let intent = open_private_record(intent_directory, INTENT)?;
    Ok(identity(&found)? == identity(&intent)?)
}

fn read_intent(slot: &File) -> io::Result<Intent> {
    read_intent_file(open_private_record(slot, INTENT)?)
}

fn read_intent_file(file: File) -> io::Result<Intent> {
    let mut bytes = Vec::new();
    file.take(MAX_INTENT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INTENT_BYTES {
        return Err(refused("PATH repair journal is too large"));
    }
    let intent: Intent = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    if intent.version != 1
        || !matches!(
            &intent.previous,
            ObservedEntry::Vacant | ObservedEntry::Symlink { .. }
        )
        || !matches!(&intent.staged, ObservedEntry::Symlink { .. })
    {
        return Err(refused("PATH repair journal schema is invalid"));
    }
    Ok(intent)
}

fn move_exclusive(from: &File, name: &CStr, to: &File, destination: &CStr) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let rc = unsafe {
        libc::renameatx_np(
            from.as_raw_fd(),
            name.as_ptr(),
            to.as_raw_fd(),
            destination.as_ptr(),
            libc::RENAME_EXCL,
        ) as libc::c_long
    };
    #[cfg(target_os = "linux")]
    let rc = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            from.as_raw_fd(),
            name.as_ptr(),
            to.as_raw_fd(),
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    to.sync_all()?;
    from.sync_all()
}

pub(super) fn link_record(from: &File, name: &CStr, to: &File, destination: &CStr) -> io::Result<()> {
    // flags=0 links the directory entry itself, including a staged symlink.
    if unsafe {
        libc::linkat(
            from.as_raw_fd(),
            name.as_ptr(),
            to.as_raw_fd(),
            destination.as_ptr(),
            0,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    to.sync_all()
}

fn write_stage(slot: &File, target: &Path) -> io::Result<ObservedEntry> {
    let target = CString::new(target.as_os_str().as_bytes())?;
    if unsafe { libc::symlinkat(target.as_ptr(), slot.as_raw_fd(), c"stage-pending".as_ptr()) } != 0
    {
        return Err(io::Error::last_os_error());
    }
    slot.sync_all()?;
    // Exercise no-replace on this filesystem before moving any live name.
    move_exclusive(slot, c"stage-pending", slot, STAGED)?;
    // Keep the staged inode live even if an editor removes the public name.
    // A later link to the same target cannot acquire this inode.
    link_record(slot, STAGED, slot, ANCHOR)?;
    let stage = observe(slot, STAGED)?;
    if observe(slot, ANCHOR)? != stage {
        return Err(refused("PATH repair installed inode is not anchored"));
    }
    match &stage {
        ObservedEntry::Symlink { target: actual, .. } if actual.as_slice() == target.as_bytes() => {
            Ok(stage)
        }
        _ => Err(refused("PATH repair staged link changed")),
    }
}

impl<'a> Journal<'a> {
    fn reopen(state_path: &'a Path, root: &'a File, generation: &str) -> io::Result<Self> {
        let slot = open_slot(root, &slot_name(generation)?)?;
        let intent = read_intent(&slot)?;
        if intent.generation != generation
            || intent.state_id != identity(root)?
            || intent.slot_id != identity(&slot)?
        {
            return Err(refused("PATH repair state or generation changed"));
        }
        let live = open_live(
            &path_from_bytes(&intent.directory),
            intent.tier,
            intent.directory_id,
        )?;
        Ok(Self {
            state_path,
            root,
            slot,
            live,
            intent,
        })
    }

    fn revalidate(&self) -> io::Result<()> {
        open_live(
            &path_from_bytes(&self.intent.directory),
            self.intent.tier,
            self.intent.directory_id,
        )?;
        let root = open_directory(self.state_path, unsafe { libc::geteuid() })?;
        private_directory(&root)?;
        let slot = open_slot(&root, &slot_name(&self.intent.generation)?)?;
        if identity(&root)? != self.intent.state_id || identity(&slot)? != self.intent.slot_id {
            return Err(refused("PATH repair recovery path changed"));
        }
        Ok(())
    }

    fn require_active(&self) -> io::Result<()> {
        self.revalidate()?;
        if !same_record(self.root, ACTIVE, &self.slot)? {
            return Err(refused(
                "PATH repair receipt is no longer the active generation",
            ));
        }
        if observe(&self.slot, ANCHOR)? != self.intent.staged {
            return Err(refused("PATH repair installed inode anchor changed"));
        }
        Ok(())
    }

    fn finish(&self) -> io::Result<Outcome> {
        self.require_active()?;
        move_exclusive(self.root, ACTIVE, &self.slot, CLOSED)?;
        if observe(&self.live, COMMAND)? != self.intent.previous {
            return Err(refused(
                "PATH repair state changed before undo confirmation",
            ));
        }
        Ok(Outcome::Restored)
    }

    fn recovery_held(&self, name: &CStr) -> io::Result<Outcome> {
        self.require_active()?;
        let path = self
            .state_path
            .join(OsString::from_vec(
                slot_name(&self.intent.generation)?.into_bytes(),
            ))
            .join(OsString::from_vec(name.to_bytes().to_vec()));
        Ok(Outcome::RecoveryHeld { path })
    }

    fn restore_previous(
        &self,
        hook: &mut impl FnMut(Boundary) -> io::Result<()>,
    ) -> io::Result<Outcome> {
        let visible = observe(&self.live, COMMAND)?;
        let stored = observe(&self.slot, PRIOR)?;
        if visible == self.intent.previous && stored == ObservedEntry::Vacant {
            return self.finish();
        }
        if self.intent.previous == ObservedEntry::Vacant || stored != self.intent.previous {
            return Err(refused("PATH repair cannot prove the prior command state"));
        }
        if visible != ObservedEntry::Vacant {
            return self.recovery_held(PRIOR);
        }
        hook(Boundary::BeforeRestore)?;
        self.require_active()?;
        if observe(&self.slot, PRIOR)? != self.intent.previous {
            return Err(refused("PATH repair recovery entry changed"));
        }
        match move_exclusive(&self.slot, PRIOR, &self.live, COMMAND) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return self.recovery_held(PRIOR)
            }
            other => other?,
        }
        if observe(&self.live, COMMAND)? != self.intent.previous {
            return Err(refused(
                "PATH repair restored entry changed before confirmation",
            ));
        }
        self.finish()
    }

    fn return_capture(&self, name: &CStr, detail: &'static str) -> io::Result<Outcome> {
        self.require_active()?;
        match move_exclusive(&self.slot, name, &self.live, COMMAND) {
            Ok(()) => Err(refused(detail)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => self.recovery_held(name),
            Err(error) => Err(error),
        }
    }

    fn capture_installed(
        &self,
        hook: &mut impl FnMut(Boundary) -> io::Result<()>,
    ) -> io::Result<Option<Outcome>> {
        let captured = observe(&self.slot, REMOVED)?;
        if captured == self.intent.staged {
            return Ok(None);
        }
        if captured != ObservedEntry::Vacant {
            return self
                .return_capture(REMOVED, "PATH repair returned a substitute from undo")
                .map(Some);
        }
        if observe(&self.live, COMMAND)? != self.intent.staged {
            return Err(refused(
                "PATH repair installed entry no longer matches its receipt",
            ));
        }
        hook(Boundary::BeforeUndoCapture)?;
        self.require_active()?;
        move_exclusive(&self.live, COMMAND, &self.slot, REMOVED)?;
        if observe(&self.slot, REMOVED)? != self.intent.staged {
            return self
                .return_capture(REMOVED, "PATH repair refused a substitute during undo")
                .map(Some);
        }
        hook(Boundary::AfterUndoCapture)?;
        Ok(None)
    }

    fn execute_undo(
        &self,
        hook: &mut impl FnMut(Boundary) -> io::Result<()>,
    ) -> io::Result<Outcome> {
        if !marker(&self.slot, UNDO_INTENT)? {
            if observe(&self.live, COMMAND)? != self.intent.staged {
                return Err(refused("PATH repair installed entry changed before undo"));
            }
            mark(&self.slot, UNDO_INTENT)?;
        }
        if let Some(outcome) = self.capture_installed(hook)? {
            return Ok(outcome);
        }
        self.restore_previous(hook)
    }

    fn target_still_named(&self) -> io::Result<bool> {
        let ObservedEntry::Symlink { target, .. } = &self.intent.staged else {
            return Err(refused("PATH repair staged target is invalid"));
        };
        let target = path_from_bytes(target);
        if !absolute_clean(&target) {
            return Err(refused("PATH repair staged target is invalid"));
        }
        let directory = open_directory(target.parent().unwrap(), unsafe { libc::geteuid() })?;
        let name = CString::new(target.file_name().unwrap().as_bytes())?;
        let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
        let file = open_at(directory.as_raw_fd(), &name, flags)?;
        let executable = VerifiedExecutable::from_open_file(&target, &file)?;
        Ok(identity(&executable.file)? == self.intent.executable_id)
    }

    fn installed_receipt(&self) -> Receipt {
        Receipt(ReceiptKind::Installed(self.intent.clone()))
    }
}

pub fn apply(plan: &Plan, state: &Path, generation: &str) -> io::Result<Receipt> {
    apply_with_boundary(plan, state, generation, |_| Ok(()))
}

pub(crate) fn apply_with_boundary(
    plan: &Plan,
    state: &Path,
    generation: &str,
    mut hook: impl FnMut(Boundary) -> io::Result<()>,
) -> io::Result<Receipt> {
    let name = slot_name(generation)?;
    let directory_id = identity(&plan.directory)?;
    if !plan.executable.still_named()? || observe(&plan.directory, COMMAND)? != plan.observed {
        return Err(refused("PATH repair selection changed before apply"));
    }
    if plan.entry == super::Entry::AdoptExisting {
        // This path is already correct. The adoption receipt is returned to
        // the caller without touching either the live directory or state.
        let verified = open_directory(&plan.directory_path, unsafe { libc::geteuid() })?;
        if identity(&verified)? != directory_id || observe(&verified, COMMAND)? != plan.observed {
            return Err(refused("PATH repair adoption changed before confirmation"));
        }
        return Ok(Receipt(ReceiptKind::Adopted {
            generation: generation.to_owned(),
            tier: plan.tier,
            directory: plan.directory_path.clone(),
            entry: plan.observed.clone(),
        }));
    }
    if plan.tier == Tier::Protected && unsafe { libc::geteuid() } != 0 {
        return Err(refused(
            "protected PATH repair requires the authorized installer",
        ));
    }
    let live = open_live(&plan.directory_path, plan.tier, directory_id)?;
    let root = open_state(state)?;
    let state_id = identity(&root)?;
    if state_id == directory_id
        || state_id.device != directory_id.device
        || observe(&root, ACTIVE)? != ObservedEntry::Vacant
    {
        return Err(refused(
            "PATH repair needs local recovery space and no active generation",
        ));
    }
    let slot = create_slot(&root, &name)?;
    let staged = write_stage(&slot, &plan.executable.path)?;
    let intent = Intent {
        version: 1,
        generation: generation.to_owned(),
        state_id,
        slot_id: identity(&slot)?,
        directory: plan.directory_path.as_os_str().as_bytes().to_vec(),
        directory_id,
        tier: plan.tier,
        executable_id: identity(&plan.executable.file)?,
        previous: plan.observed.clone(),
        staged,
    };
    let journal = Journal {
        state_path: state,
        root: &root,
        slot,
        live,
        intent,
    };
    let encoded = serde_json::to_vec(&journal.intent).map_err(io::Error::other)?;
    if encoded.len() as u64 > MAX_INTENT_BYTES {
        return Err(refused("PATH repair journal would be too large"));
    }
    write_record(&journal.slot, INTENT, &encoded)?;
    // Publish the reservation only after the staged identity and intent are
    // durable. linkat cannot replace another generation's reservation.
    link_record(&journal.slot, INTENT, &root, ACTIVE)?;
    hook(Boundary::AfterIntent)?;

    if journal.intent.previous != ObservedEntry::Vacant {
        hook(Boundary::BeforeCapture)?;
        journal.require_active()?;
        move_exclusive(&journal.live, COMMAND, &journal.slot, PRIOR)?;
        if observe(&journal.slot, PRIOR)? != journal.intent.previous {
            return match journal
                .return_capture(PRIOR, "PATH repair refused a substitute during capture")?
            {
                Outcome::RecoveryHeld { path } => Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "PATH repair retained the captured substitute at {}",
                        path.display()
                    ),
                )),
                _ => Err(refused("PATH repair refused a substitute during capture")),
            };
        }
        hook(Boundary::AfterCapture)?;
    }
    hook(Boundary::BeforePublish)?;
    journal.require_active()?;
    if !plan.executable.still_named()?
        || observe(&journal.slot, STAGED)? != journal.intent.staged
        || observe(&journal.slot, PRIOR)? != journal.intent.previous
    {
        return Err(refused("PATH repair executable or staged link changed"));
    }
    move_exclusive(&journal.slot, STAGED, &journal.live, COMMAND)?;
    hook(Boundary::AfterPublish)?;
    journal.require_active()?;
    if observe(&journal.live, COMMAND)? != journal.intent.staged {
        return Err(refused(
            "PATH repair published link changed before confirmation",
        ));
    }
    if !matches!(plan.executable.still_named(), Ok(true)) {
        return match journal.execute_undo(&mut |_| Ok(()))? {
            Outcome::RecoveryHeld { path } => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "PATH repair target changed; prior entry retained at {}",
                    path.display()
                ),
            )),
            _ => Err(refused(
                "PATH repair target changed and the published link was withdrawn",
            )),
        };
    }
    mark(&journal.slot, APPLIED)?;
    Ok(journal.installed_receipt())
}

pub fn undo(state: &Path, receipt: &Receipt) -> io::Result<Outcome> {
    undo_with_boundary(state, receipt, |_| Ok(()))
}

pub(crate) fn undo_with_boundary(
    state: &Path,
    receipt: &Receipt,
    mut hook: impl FnMut(Boundary) -> io::Result<()>,
) -> io::Result<Outcome> {
    let ReceiptKind::Installed(expected) = &receipt.0 else {
        return Ok(Outcome::AdoptedUnchanged);
    };
    let root = open_state(state)?;
    let journal = Journal::reopen(state, &root, &expected.generation)?;
    journal.require_active()?;
    if journal.intent != *expected || !marker(&journal.slot, APPLIED)? {
        return Err(refused(
            "PATH repair receipt does not match the active installation",
        ));
    }
    journal.execute_undo(&mut hook)
}

/// Reopen the operation identified by the installer-owned active record.
/// A caller cannot select a stale generation or supply a destination here.
pub fn undo_active(state: &Path) -> io::Result<Outcome> {
    let root = match open_state(state) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Outcome::AdoptedUnchanged),
        Err(error) => return Err(error),
    };
    let Some(intent) = active_intent(&root)? else {
        return Ok(Outcome::AdoptedUnchanged);
    };
    let journal = Journal::reopen(state, &root, &intent.generation)?;
    journal.require_active()?;
    if journal.intent != intent || !marker(&journal.slot, APPLIED)? {
        return Err(refused("PATH repair has an incomplete operation; recover it before undo"));
    }
    journal.execute_undo(&mut |_| Ok(()))
}

fn active_intent(root: &File) -> io::Result<Option<Intent>> {
    match open_private_record(root, ACTIVE) {
        Ok(file) => read_intent_file(file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn managed_command(state: &Path) -> io::Result<Option<PathBuf>> {
    let root = match open_state(state) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let Some(intent) = active_intent(&root)? else { return Ok(None); };
    let journal = Journal::reopen(state, &root, &intent.generation)?;
    journal.require_active()?;
    Ok(Some(path_from_bytes(&journal.intent.directory).join("cys")))
}

pub(super) fn current_generation(state: &Path) -> io::Result<Option<String>> {
    let root = open_state(state)?;
    active_intent(&root).map(|intent| intent.map(|intent| intent.generation))
}

pub fn recover(state: &Path, generation: &str) -> io::Result<Outcome> {
    let root = open_state(state)?;
    let journal = Journal::reopen(state, &root, generation)?;
    if same_record(&journal.slot, CLOSED, &journal.slot)? {
        if observe(&journal.live, COMMAND)? == journal.intent.previous {
            return Ok(Outcome::Restored);
        }
        return Err(refused(
            "the command changed after this PATH repair generation closed",
        ));
    }
    journal.require_active()?;
    if marker(&journal.slot, UNDO_INTENT)? {
        return journal.execute_undo(&mut |_| Ok(()));
    }
    let prior = observe(&journal.slot, PRIOR)?;
    if prior != ObservedEntry::Vacant && prior != journal.intent.previous {
        return journal.return_capture(PRIOR, "PATH repair returned a substitute from capture");
    }
    if observe(&journal.live, COMMAND)? == journal.intent.staged
        && observe(&journal.slot, STAGED)? == ObservedEntry::Vacant
        && prior == journal.intent.previous
    {
        if !matches!(journal.target_still_named(), Ok(true)) {
            return journal.execute_undo(&mut |_| Ok(()));
        }
        mark(&journal.slot, APPLIED)?;
        return Ok(Outcome::Installed {
            receipt: journal.installed_receipt(),
        });
    }
    journal.restore_previous(&mut |_| Ok(()))
}
