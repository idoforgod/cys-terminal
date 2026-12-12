//! Entry point and display acknowledgement for an installer-owned PATH link.
//! Public link mutations stay in `transaction`; the state here only tracks
//! which verified outcome the installer has shown to the user.

use super::{
    absolute_clean, open_at, open_directory, plan, transaction, Refusal, Request,
    VerifiedExecutable, DIR_FLAGS,
};
use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const LIMIT: u64 = 8192;
static NEXT_RECORD: AtomicU64 = AtomicU64::new(0);
const PROTECTED_STATE: &str = "/usr/local/bin/.cys-path-repair";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchBasis {
    InvokingShell,
    StandardSystem,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Notice {
    pub id: String,
    pub origin: String,
    pub message: String,
    pub can_request_protected: bool,
}

pub struct Installer {
    executable: VerifiedExecutable,
    state: PathBuf,
    generation: String,
    protected: bool,
}

impl Installer {
    pub fn user(home: &Path, executable: &Path) -> io::Result<Self> {
        if unsafe { libc::geteuid() } == 0 || !absolute_clean(home) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Self::new(home.join(".cys/path-repair"), executable, false)
    }

    pub fn protected(executable: &Path) -> io::Result<Self> {
        if unsafe { libc::geteuid() } != 0 {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Self::new(PROTECTED_STATE.into(), executable, true)
    }

    fn new(state: PathBuf, path: &Path, protected: bool) -> io::Result<Self> {
        if !absolute_clean(path)
            || path
                .to_str()
                .is_none_or(|text| text.chars().any(char::is_control))
            || path.file_name() != Some(OsStr::new("cys"))
        {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let parent = open_directory(path.parent().unwrap(), unsafe { libc::geteuid() })?;
        let file = open_at(
            parent.as_raw_fd(),
            c"cys",
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )?;
        let executable = VerifiedExecutable::from_open_file(path, &file)?;
        let metadata = file.metadata()?;
        let generation = format!(
            "{:x}-{:x}-{:x}",
            metadata.dev(),
            metadata.ino(),
            metadata.mtime()
        );
        Ok(Self {
            executable,
            state,
            generation,
            protected,
        })
    }

    pub fn install(&self, search: &OsStr, basis: SearchBasis) -> io::Result<Option<Notice>> {
        if let Some(state) = self.open_state()? {
            if let Some(notice) = self.previous_notice(&state)? {
                return Ok(notice);
            }
            let generation = transaction::current_generation(&self.state)?;
            if generation.as_deref() == Some(&self.generation) {
                return match transaction::recover(&self.state, &self.generation)? {
                    transaction::Outcome::Installed { receipt } => {
                        let directory = receipt.directory();
                        self.record_notice(&state, receipt.origin(), &directory, basis)
                            .map(Some)
                    }
                    transaction::Outcome::Restored => Ok(Some(self.unavailable())),
                    transaction::Outcome::RecoveryHeld { path } => Err(io::Error::other(format!(
                        "Cys kept the PATH recovery copy at {}.",
                        path.display()
                    ))),
                    transaction::Outcome::AdoptedUnchanged => Ok(None),
                };
            }
        }
        let prior = self.prior_target()?;
        let search = if self.protected {
            OsStr::new("/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
        } else {
            search
        };
        let selection = plan(
            Request {
                search,
                executable: &self.executable,
                prior_installer_targets: prior.as_slice(),
                protected_authorized: self.protected,
            },
            |_| true,
        );
        let selection = match selection {
            Ok(selection) => selection,
            Err(refusal) => {
                let mut notice = self.unavailable();
                notice.can_request_protected =
                    !self.protected && refusal == Refusal::NoEligibleDirectory;
                return Ok(Some(notice));
            }
        };
        if selection
            .directory_path()
            .to_str()
            .is_none_or(|dir| dir.chars().any(char::is_control))
        {
            return Ok(Some(self.unavailable()));
        }
        let state = self.create_state()?;
        let receipt = transaction::apply(&selection, &self.state, &self.generation)?;
        self.record_notice(&state, receipt.origin(), selection.directory_path(), basis)
            .map(Some)
    }

    pub fn notice(&self) -> io::Result<Option<Notice>> {
        match self.open_state()? {
            Some(state) => Ok(self.previous_notice(&state)?.flatten()),
            None => Ok(None),
        }
    }

    pub fn display_pending(&self, id: &str) -> io::Result<bool> {
        if id.strip_prefix("p-") == Some(&self.generation) && !self.protected {
            return match self.open_state()? {
                Some(state) => Ok(read_record(
                    &state,
                    &record_name("displayed-system", &self.generation),
                )?
                .is_none()),
                None => Ok(true),
            };
        }
        Ok(self.notice()?.is_some_and(|notice| notice.id == id))
    }

    pub fn acknowledge(&self, id: &str) -> io::Result<()> {
        if id.strip_prefix("p-") == Some(&self.generation) && !self.protected {
            // Per-user presentation acknowledgement; no authority over the protected receipt.
            let state = self.create_state()?;
            return mark_displayed(&state, &record_name("displayed-system", &self.generation));
        }
        if id != self.generation {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let state = self.open_state()?.ok_or(io::ErrorKind::NotFound)?;
        if self.previous_notice(&state)?.is_none() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        mark_displayed(&state, &record_name("ack", id))
    }

    pub fn managed_user_command(home: &Path) -> io::Result<Option<PathBuf>> {
        if !absolute_clean(home) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        transaction::managed_command(&home.join(".cys/path-repair"))
    }

    pub fn undo(&self) -> io::Result<transaction::Outcome> {
        let outcome = transaction::undo_active(&self.state)?;
        if matches!(
            outcome,
            transaction::Outcome::Restored | transaction::Outcome::AdoptedUnchanged
        ) && self.notice()?.is_some()
        {
            self.acknowledge(&self.generation)?;
        }
        Ok(outcome)
    }

    pub fn undo_message(&self) -> io::Result<String> {
        let outcome = self.undo()?;
        match outcome {
            transaction::Outcome::AdoptedUnchanged => {
                #[cfg(target_os = "macos")]
                if !self.protected && protected_install_record_present()? {
                    return authorize_protected_undo();
                }
                Ok("There was no installer-added command to undo.".into())
            }
            transaction::Outcome::Restored => {
                Ok("Cys restored the previous command location.".into())
            }
            transaction::Outcome::RecoveryHeld { path } => Err(io::Error::other(format!(
                "The command location changed. Cys kept the recoverable entry at {}.",
                path.display()
            ))),
            transaction::Outcome::Installed { .. } => {
                Err(io::Error::other("The PATH undo could not be confirmed."))
            }
        }
    }

    fn unavailable(&self) -> Notice {
        Notice {
            id: String::new(), origin: "unavailable".into(), can_request_protected: false,
            message: format!("Cys skipped automatic terminal PATH setup. The recorded install location is shown for reference only: {}", self.executable.path.display()),
        }
    }

    fn open_state(&self) -> io::Result<Option<File>> {
        match open_directory(&self.state, unsafe { libc::geteuid() }) {
            Ok(directory) => {
                transaction::private_directory(&directory)?;
                Ok(Some(directory))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn create_state(&self) -> io::Result<File> {
        if let Some(state) = self.open_state()? {
            return Ok(state);
        }
        let uid = unsafe { libc::geteuid() };
        let parent = self.state.parent().unwrap();
        let directory = if self.protected {
            open_directory(parent, uid)?
        } else {
            let home = open_directory(parent.parent().unwrap(), uid)?;
            create_private_child(&home, c".cys")?
        };
        let state_name = if self.protected {
            c".cys-path-repair"
        } else {
            c"path-repair"
        };
        let state = create_private_child(&directory, state_name)?;
        transaction::private_directory(&state)?;
        Ok(state)
    }

    fn previous_notice(&self, state: &File) -> io::Result<Option<Option<Notice>>> {
        let Some(payload) = read_record(state, &record_name("notice", &self.generation))? else {
            return Ok(None);
        };
        let stored: Notice = serde_json::from_slice(&payload).map_err(io::Error::other)?;
        if stored.id != self.generation {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        let acknowledged = read_record(state, &record_name("ack", &self.generation))?.is_some();
        Ok(Some((!acknowledged).then_some(stored)))
    }

    fn prior_target(&self) -> io::Result<Vec<PathBuf>> {
        let Some(state) = self.open_state()? else {
            return Ok(Vec::new());
        };
        let previous = read_record(&state, c"verified-target")?;
        Ok(previous
            .map(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::other))
            .transpose()?
            .into_iter()
            .collect())
    }

    fn record_notice(
        &self,
        state: &File,
        origin: &str,
        directory: &Path,
        basis: SearchBasis,
    ) -> io::Result<Notice> {
        let path = directory.join("cys");
        let lead = match origin {
            "adopted_existing" => format!("Cys kept the existing command at {}", path.display()),
            "replaced_prior" => format!(
                "Cys updated the command at {} and kept its previous link for undo",
                path.display()
            ),
            _ => format!("Cys added the command at {}", path.display()),
        };
        let qualification = match basis {
            SearchBasis::InvokingShell => ".".to_owned(),
            SearchBasis::StandardSystem => format!(
                " (standard system PATH). If your shell customizes PATH, make sure {} is included.",
                directory.display()
            ),
        };
        let notice = Notice {
            id: self.generation.clone(),
            origin: origin.into(),
            can_request_protected: false,
            message: format!("{lead}{qualification} To undo, run cys path-repair undo."),
        };
        let payload = serde_json::to_vec(&notice).map_err(io::Error::other)?;
        let target = serde_json::to_vec(&self.executable.path).map_err(io::Error::other)?;
        match publish_record(state, c"verified-target", &target) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
        let name = record_name("notice", &self.generation);
        match publish_record(state, &name, &payload) {
            Ok(()) => Ok(notice),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let existing = read_record(state, &name)?.ok_or(io::ErrorKind::NotFound)?;
                serde_json::from_slice(&existing).map_err(io::Error::other)
            }
            Err(error) => Err(error),
        }
    }
}

fn record_name(prefix: &str, generation: &str) -> CString {
    CString::new(format!("{prefix}-{generation}")).expect("ASCII PATH repair generation")
}

fn create_private_child(parent: &File, name: &CStr) -> io::Result<File> {
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
    } else {
        parent.sync_all()?;
    }
    let directory = open_at(parent.as_raw_fd(), name, DIR_FLAGS)?;
    super::check_directory(&directory, unsafe { libc::geteuid() })?;
    Ok(directory)
}

fn read_record(parent: &File, name: &CStr) -> io::Result<Option<Vec<u8>>> {
    let file = match transaction::open_private_record(parent, name) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(Some(bytes))
}

fn publish_record(directory: &File, destination: &CStr, bytes: &[u8]) -> io::Result<()> {
    let temp = CString::new(format!(
        ".notice-stage-{}-{}",
        std::process::id(),
        NEXT_RECORD.fetch_add(1, Ordering::Relaxed)
    ))
    .expect("ASCII PATH notice staging name");
    transaction::write_record(directory, &temp, bytes)?;
    let result = transaction::link_record(directory, &temp, directory, destination);
    let removed = unsafe { libc::unlinkat(directory.as_raw_fd(), temp.as_ptr(), 0) };
    result?;
    if removed != 0 {
        return Err(io::Error::last_os_error());
    }
    directory.sync_all()
}

fn mark_displayed(directory: &File, name: &CStr) -> io::Result<()> {
    match transaction::write_record(directory, name, b"") {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        other => other,
    }
}

#[cfg(target_os = "macos")]
pub fn protected_install_record_present() -> io::Result<bool> {
    let path = Path::new(PROTECTED_STATE);
    let entry = match std::fs::symlink_metadata(path) {
        Ok(entry) => entry,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    open_directory(path.parent().unwrap(), 0)?;
    if entry.is_dir() && entry.uid() == 0 && entry.mode() & 0o777 == 0o700 {
        Ok(true)
    } else {
        Err(io::Error::other(
            "Cys could not verify the protected PATH record.",
        ))
    }
}

#[cfg(target_os = "macos")]
fn authorize_protected_undo() -> io::Result<String> {
    let parent = open_directory(Path::new("/Applications/cys.app/Contents/MacOS"), 0)?;
    let binary = open_at(
        parent.as_raw_fd(),
        c"cys",
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
    )?;
    let metadata = binary.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != 0
        || metadata.mode() & 0o022 != 0
        || !super::has_safe_acl(&binary)
    {
        return Err(io::Error::other(
            "The protected Cys helper is not a trusted root-owned executable.",
        ));
    }
    let output = std::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(r#"do shell script "/Applications/cys.app/Contents/MacOS/cys path-repair --system undo" with administrator privileges"#)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            "Cys could not confirm protected PATH undo. The recovery record is retained.",
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
