use super::*;
use std::ffi::c_void;
use std::fs::{self, File};
use std::mem::{size_of, MaybeUninit};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf, Prefix};
use std::ptr::{null, null_mut};
use std::time::Duration;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{
    LocalFree, ERROR_FILE_NOT_FOUND, ERROR_NO_TOKEN, ERROR_SUCCESS,
};
use windows_sys::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TokenUser, TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetFullPathNameW};
use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenCurrentUser, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT, WM_SETTINGCHANGE,
};

mod store;
use store::{input_file, StateStore};

const PATH: [u16; 5] = [80, 97, 116, 104, 0];

fn error(text: &'static str) -> io::Error {
    io::Error::other(text)
}

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub(super) fn ordinal_eq(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return a.is_empty() && b.is_empty();
    }
    let a: Vec<_> = a.encode_utf16().collect();
    let b: Vec<_> = b.encode_utf16().collect();
    // Both input buffers are live for the duration of the comparison.
    unsafe {
        CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1)
            == CSTR_EQUAL
    }
}

fn win(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

struct User {
    token: OwnedHandle,
    sid: String,
    local: PathBuf,
    #[cfg(test)]
    effective_path_fixture: Option<String>,
}

impl User {
    fn current() -> io::Result<Self> {
        let mut thread_token = null_mut();
        // The process profile and all subsequent HKCU access must identify
        // the same principal. Decline an impersonated caller.
        if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut thread_token) } != 0 {
            drop(unsafe { OwnedHandle::from_raw_handle(thread_token) });
            return Err(error("an impersonated user cannot repair PATH"));
        }
        let failed = io::Error::last_os_error();
        if failed.raw_os_error() != Some(ERROR_NO_TOKEN as i32) {
            return Err(failed);
        }
        let mut token = null_mut();
        if unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_DUPLICATE,
                &mut token,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut elevation = MaybeUninit::<TOKEN_ELEVATION>::uninit();
        let mut size = 0;
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                elevation.as_mut_ptr().cast(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut size,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if unsafe { elevation.assume_init() }.TokenIsElevated != 0 {
            return Err(error("an elevated process cannot repair the user's PATH"));
        }
        let sid = token_sid(&token)?;

        let home = dirs::home_dir().ok_or_else(|| error("the Windows profile is unavailable"))?;
        let local = dirs::data_local_dir()
            .ok_or_else(|| error("the user's local data directory is unavailable"))?;
        if !local.starts_with(&home) || local == home {
            return Err(error("local data is outside the verified profile"));
        }
        Ok(Self {
            token,
            sid,
            local,
            #[cfg(test)]
            effective_path_fixture: None,
        })
    }

    fn effective_path(&self) -> io::Result<String> {
        #[cfg(test)]
        if let Some(path) = &self.effective_path_fixture {
            return Ok(path.clone());
        }
        let mut environment = null_mut();
        if unsafe { CreateEnvironmentBlock(&mut environment, self.token.as_raw_handle(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            // Userenv returns a double-NUL terminated environment block.
            let mut entry = environment.cast::<u16>();
            loop {
                if unsafe { *entry } == 0 {
                    return Ok(String::new());
                }
                let mut len = 0;
                while unsafe { *entry.add(len) } != 0 {
                    len += 1;
                }
                let data = unsafe { std::slice::from_raw_parts(entry, len) };
                if let Some((key, value)) = String::from_utf16(data).ok().and_then(|s| {
                    let (key, value) = s.split_once('=')?;
                    Some((key.to_owned(), value.to_owned()))
                }) {
                    if key.eq_ignore_ascii_case("Path") {
                        return Ok(value);
                    }
                } else if data.starts_with(&[80, 65, 84, 72, 61])
                    || data.starts_with(&[80, 97, 116, 104, 61])
                {
                    return Err(error("the effective Windows PATH could not be read"));
                }
                entry = unsafe { entry.add(len + 1) };
            }
        })();
        unsafe { DestroyEnvironmentBlock(environment) };
        result
    }
}

fn token_sid(token: &OwnedHandle) -> io::Result<String> {
    let mut bytes = 0;
    let mut size = 0;
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut bytes) };
    if bytes < size_of::<TOKEN_USER>() as u32 || bytes > 1024 {
        return Err(error("the process user could not be verified"));
    }
    let mut data = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            data.as_mut_ptr().cast(),
            bytes,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let user = unsafe { &*data.as_ptr().cast::<TOKEN_USER>() };
    sid_text(user.User.Sid)
}

pub(super) fn sid_text(sid: *mut c_void) -> io::Result<String> {
    let mut out = null_mut();
    if sid.is_null() || unsafe { ConvertSidToStringSidW(sid, &mut out) } == 0 {
        return Err(error("the Windows SID could not be verified"));
    }
    let mut len = 0;
    while unsafe { *out.add(len) } != 0 {
        len += 1;
    }
    let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(out, len) });
    unsafe { LocalFree(out.cast()) };
    sid.map_err(|_| error("the Windows SID could not be decoded"))
}

struct Key(HKEY);

impl Key {
    fn environment(write: bool) -> io::Result<Self> {
        let mut current = null_mut();
        win(unsafe { RegOpenCurrentUser(KEY_READ, &mut current) })?;
        let current = Self(current);
        let mut environment = null_mut();
        let rights = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
        win(unsafe {
            RegOpenKeyExW(
                current.0,
                wide("Environment").as_ptr(),
                0,
                rights,
                &mut environment,
            )
        })?;
        Ok(Self(environment))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

impl Registry for Key {
    fn read(&mut self) -> io::Result<Image> {
        let mut bytes = vec![0u8; ABSOLUTE_LIMIT * 2];
        let mut count = bytes.len() as u32;
        let mut kind = 0;
        // The returned count and type describe this one data query. It does
        // not append a NUL or expand environment variables.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PATH.as_ptr(),
                null(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut count,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        win(status)?;
        if count as usize > bytes.len() {
            return Err(error("the Windows PATH read exceeded its bound"));
        }
        bytes.truncate(count as usize);
        Ok(Some(RawPath { kind, bytes }))
    }

    fn write(&mut self, desired: &Image) -> io::Result<()> {
        win(unsafe {
            if let Some(raw) = desired {
                RegSetValueExW(
                    self.0,
                    PATH.as_ptr(),
                    0,
                    raw.kind,
                    raw.bytes.as_ptr(),
                    raw.bytes.len() as u32,
                )
            } else {
                RegDeleteValueW(self.0, PATH.as_ptr())
            }
        })
    }
}

#[derive(Debug)]
pub enum WindowsPathResult {
    Quiet,
    Changed { directories: usize, backup: String },
    Corrected { backup: String, append: Box<Self> },
    Undone(String),
    Conflict,
    Refused(String),
    Unknown(String),
    NotificationUnverified(Box<Self>),
}

impl WindowsPathResult {
    pub fn message(&self) -> Option<String> {
        match self {
            Self::Quiet => None,
            Self::NotificationUnverified(result) => result.message().map(|message| format!(
                "{message} Windows did not confirm the refresh notification."
            )),
            Self::Changed { directories, backup } => {
                let added = if *directories == 1 { "one command folder".to_owned() }
                            else { format!("{directories} command folders") };
                Some(format!(
                    "Cys added {added} to your Windows PATH. Open a new terminal, or sign out and back in if needed. To undo, run cys path-repair undo. Saved PATH: {backup}. Run one installer at a time when changing PATH."
                ))
            }
            Self::Corrected { backup, append } => {
                let detail = match append.as_ref() {
                    Self::Quiet => "No command folder needed to be added.".into(),
                    Self::Refused(reason) => format!("Adding a command folder stopped. {reason}"),
                    outcome => outcome.message().unwrap_or_default(),
                };
                Some(format!("Cys restored the Windows PATH registry type and preserved its text. Saved PATH: {backup}. {detail}"))
            }
            Self::Undone(backup) => Some(format!(
                "Cys restored your saved Windows PATH. Open a new terminal, or sign out and back in if needed. Saved PATH: {backup}."
            )),
            Self::Conflict => Some("Your Windows PATH changed. Cys left it as it found it. Finish the other change before trying again.".into()),
            Self::Refused(reason) => Some(format!("Cys did not change your Windows PATH. {reason}")),
            Self::Unknown(backup) => Some(format!(
                "Cys could not verify the final Windows PATH. It will not retry automatically. Saved PATH backup: {backup}."
            )),
        }
    }

    pub fn refused(&self) -> bool {
        match self {
            Self::Corrected { append, .. } | Self::NotificationUnverified(append) => {
                append.refused()
            }
            _ => matches!(self, Self::Conflict | Self::Refused(_) | Self::Unknown(_)),
        }
    }
}

fn refused(reason: impl Into<String>) -> WindowsPathResult {
    WindowsPathResult::Refused(reason.into())
}

impl Problem {
    fn notice(self) -> WindowsPathResult {
        refused(match self {
            Self::Malformed => "Its type or raw UTF-16 data is unsupported.",
            Self::SizeLimit => "The value exceeds the Windows PATH size bound.",
            Self::PolicyLimit => "Adding a folder would exceed Cys's safe Windows PATH length.",
            Self::Target => "An installed command folder could not be verified.",
        })
    }
}

struct Transaction {
    key: Key,
    store: StateStore,
    installation: Installation,
}

impl Transaction {
    fn open(user: &User, installation: Installation) -> io::Result<Self> {
        if installation.sid != user.sid || installation.local != user.local {
            return Err(error(
                "the installation proof belongs to a different profile",
            ));
        }
        let key = Key::environment(true)?;
        let store = StateStore::open(user)?;
        Ok(Self {
            key,
            store,
            installation,
        })
    }

    fn recover(&mut self) -> Result<(), WindowsPathResult> {
        let Some(change) = self.store.journal.ledger.pending.as_ref() else {
            return Ok(());
        };
        let backup = self.store.latest_backup();
        let actual = self
            .key
            .read()
            .map_err(|_| WindowsPathResult::Unknown(backup.clone()))?;
        let event = if actual == change.after {
            Event::Applied
        } else if actual == change.before {
            Event::Cancelled
        } else {
            return Err(WindowsPathResult::Unknown(backup));
        };
        self.store
            .record(event)
            .map_err(|_| WindowsPathResult::Unknown(backup))
    }

    fn bind(&mut self) -> Result<(), WindowsPathResult> {
        let Ok(_current) = self.installation.verify_locked() else {
            return Err(installation_changed());
        };
        let generation = self.installation.verified.generation.as_str();
        let binding = match self.store.journal.ledger.generation.as_deref() {
            Some(current) if current == generation => return Ok(()),
            Some(current) => {
                if let Some(active) = self.store.journal.ledger.active.last() {
                    match self.key.read() {
                        Ok(value) if active.after == value => {}
                        Ok(_) => return Err(WindowsPathResult::Conflict),
                        Err(_) => {
                            return Err(refused("The current Windows PATH could not be verified."))
                        }
                    }
                }
                Event::Rebind {
                    from: current.into(),
                    generation: generation.into(),
                }
            }
            None => Event::Bind {
                generation: generation.into(),
            },
        };
        self.store
            .record(binding)
            .map_err(|_| refused("Cys could not verify the installation generation."))
    }

    fn claimed(&self, run: &str) -> Result<bool, WindowsPathResult> {
        self.store
            .claimed(run)
            .map_err(|_| refused("Cys could not verify the existing repair history."))
    }

    fn claim(&mut self, run: &str) -> Result<bool, WindowsPathResult> {
        if self.claimed(run)? {
            return Ok(false);
        }
        self.store
            .record(Event::Claim { run: run.into() })
            .map_err(|_| refused("Cys could not save the repair claim."))?;
        Ok(true)
    }

    fn prepare_new(&mut self) -> Result<(), WindowsPathResult> {
        self.store
            .prepare_new()
            .map_err(|_| refused("It could not verify the repair history."))
    }

    fn finish(&mut self, result: WindowsPathResult) -> WindowsPathResult {
        // Checkpoint maintenance cannot refuse a completed rebind, no-op,
        // or undo. A new write handles an unavailable checkpoint separately.
        if !result.refused() && self.store.journal.ledger.pending.is_none() {
            if self.store.prepare_new().is_err() {
                eprintln!("Cys retained the verified PATH history without compacting it.");
            }
        }
        result
    }

    fn change(&mut self, change: Change) -> WindowsPathResult {
        if self
            .store
            .record(Event::Intent {
                change: change.clone(),
            })
            .is_err()
        {
            return refused("Cys could not save and verify the PATH backup.");
        }
        let backup = self.store.latest_backup();
        let installation = &self.installation;
        let observed =
            compare_authorized_write(&mut self.key, &change.before, &change.after, || {
                installation.verify_locked()
            });
        if observed == WriteResult::Unknown {
            return WindowsPathResult::Unknown(backup);
        }
        let event = if observed == WriteResult::Verified {
            Event::Applied
        } else {
            Event::Cancelled
        };
        if self.store.record(event).is_err() && observed == WriteResult::Verified {
            return WindowsPathResult::Unknown(backup);
        }
        match observed {
            WriteResult::Verified => match change.operation {
                Operation::Undo => WindowsPathResult::Undone(backup),
                Operation::Append => {
                    let before = change.before.as_ref().map_or(0, |old| old.bytes.len() - 2);
                    let after = change
                        .after
                        .as_ref()
                        .expect("append receipt contains a value");
                    let added = after.bytes[before..after.bytes.len() - 2].chunks_exact(2);
                    let directories = added.filter(|unit| *unit == [b';', 0]).count() + 1
                        - usize::from(after.bytes[before..].starts_with(&[b';', 0]));
                    WindowsPathResult::Changed {
                        directories,
                        backup,
                    }
                }
                Operation::CorrectKind => WindowsPathResult::Quiet,
            },
            WriteResult::Drift => WindowsPathResult::Conflict,
            WriteResult::Unauthorized => installation_changed(),
            WriteResult::Unreadable | WriteResult::Unchanged => {
                refused("Cys could not safely update the registry.")
            }
            WriteResult::Unknown => unreachable!(),
        }
    }

    fn append(&mut self, user: &User, run: &str, targets: &[PathBuf]) -> WindowsPathResult {
        if targets.is_empty() {
            return WindowsPathResult::Quiet;
        }
        match self.claimed(run) {
            Ok(false) => {}
            Ok(true) => return WindowsPathResult::Quiet,
            Err(outcome) => return outcome,
        }
        let before = match self.key.read() {
            Ok(image) => image,
            Err(_) => return refused("The Windows PATH value could not be read."),
        };
        if self
            .store
            .journal
            .ledger
            .active
            .last()
            .is_some_and(|previous| previous.after != before)
        {
            return WindowsPathResult::Conflict;
        }
        if let Some(problem) = before.as_ref().and_then(|value| value.text().err()) {
            return problem.notice();
        }
        let (directories, _held_targets) = match missing_directories(user, targets) {
            Ok(found) => found,
            Err(_) => {
                return refused(
                    "Windows command discovery or the installed command could not be verified.",
                )
            }
        };
        let Some(ordinary) = directories
            .iter()
            .map(|directory| ordinary_path_directory(directory))
            .collect::<Option<Vec<_>>>()
        else {
            return refused(
                "The verified command directory has no equivalent ordinary Windows PATH spelling.",
            );
        };
        let dirs = ordinary.iter().map(String::as_str).collect::<Vec<_>>();
        let after = match plan_append(&before, &dirs) {
            Ok(after) => after,
            Err(problem) => return problem.notice(),
        };
        if after.is_some() {
            if let Err(outcome) = self.prepare_new() {
                return outcome;
            }
        }
        match self.claim(run) {
            Ok(true) => {}
            Ok(false) => return WindowsPathResult::Quiet,
            Err(outcome) => return outcome,
        }
        match after {
            Some(next) => self.change(Change {
                operation: Operation::Append,
                run: run.into(),
                before,
                after: Some(next),
            }),
            None => WindowsPathResult::Quiet,
        }
    }

    fn restore_kind(
        &mut self,
        run: &str,
        observed: Image,
        desired: RawPath,
    ) -> Result<String, WindowsPathResult> {
        let active = self.store.journal.ledger.active.last();
        let restores_active = active_type_restoration(active, &desired).map_err(|()| {
            refused(format!(
                "The vendor changed the recorded PATH image. Keep your current PATH, or restore the value and type recorded for the active repair before trying undo. Saved receipt: {}.",
                self.store.active_receipt()
            ))
        })?;
        if restores_active {
            // The vendor's type flip can temporarily hide the postimage.
            // Verify the installation now and restore the exact image
            // before the normal bind checks that image.
            let Ok(_current) = self.installation.verify_locked() else {
                return Err(installation_changed());
            };
        } else {
            self.bind()?;
            self.prepare_new()?;
        }

        let run = format!("{run}:kind");
        if !self.claim(&run)? {
            return Err(refused(
                "The vendor PATH type repair was already attempted.",
            ));
        }
        let result = self.change(Change {
            operation: Operation::CorrectKind,
            run,
            before: observed,
            after: Some(desired),
        });
        match result {
            WindowsPathResult::Quiet => Ok(self.store.latest_backup()),
            outcome => Err(outcome),
        }
    }

    fn undo(&mut self) -> WindowsPathResult {
        if let Err(outcome) = self.recover() {
            return outcome;
        }
        let run = format!(
            "undo:{}:{}",
            self.installation.verified.generation, self.store.journal.sequence
        );
        let Some(change) = self.store.journal.ledger.undo_change(run.clone()) else {
            return WindowsPathResult::Quiet;
        };
        if let Err(outcome) = self.bind() {
            return outcome;
        }
        match self.key.read() {
            Ok(image) if image == change.before => {}
            Ok(_) => return WindowsPathResult::Conflict,
            Err(_) => return refused("The current Windows PATH could not be verified."),
        }
        match self.claim(&run) {
            Ok(true) => self.change(change),
            Ok(false) => WindowsPathResult::Quiet,
            Err(outcome) => outcome,
        }
    }
}

fn local_disk(path: &Path) -> bool {
    let Some(std::path::Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return false,
    };
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    // DRIVE_FIXED = 3. Network, removable and relative paths confer no authority.
    path.is_absolute() && unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
}

// The discovery handles stay open in the caller. Publish an ordinary name
// only if Win32 leaves its spelling intact and it reaches the same directory.
fn ordinary_path_directory(directory: &Path) -> Option<String> {
    let ordinary = ordinary_win32_spelling(directory.to_str()?)?;
    let input = wide(&ordinary);
    let mut normalized = vec![0u16; input.len()];
    let copied = unsafe {
        GetFullPathNameW(
            input.as_ptr(),
            normalized.len() as u32,
            normalized.as_mut_ptr(),
            null_mut(),
        )
    } as usize;
    if copied != input.len() - 1 || normalized != input {
        return None;
    }
    let actual = Path::new(&ordinary).canonicalize().ok()?;
    (actual.as_os_str() == directory.as_os_str()).then_some(ordinary)
}

fn ordinary_win32_spelling(canonical: &str) -> Option<String> {
    let path = canonical.strip_prefix(r"\\?\")?;
    if let Some(unc) = path.strip_prefix(r"UNC\") {
        let mut parts = unc.split('\\');
        let server = parts.next()?;
        if !matches!(server, "" | "." | "?") && !parts.next()?.is_empty() {
            return Some(format!(r"\\{unc}"));
        }
        return None;
    }
    match path.as_bytes() {
        [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic() => Some(path.to_owned()),
        _ => None,
    }
}

fn missing_directories(user: &User, targets: &[PathBuf]) -> io::Result<(Vec<PathBuf>, Vec<File>)> {
    let search = user.effective_path()?;
    let mut missing = Vec::new();
    let mut held = Vec::new();
    for path in targets {
        let name = path
            .file_name()
            .ok_or_else(|| error("the command has no name"))?;
        let dir = path
            .parent()
            .ok_or_else(|| error("the command has no directory"))?;
        if !local_disk(path) {
            return Err(error("the command is outside a local fixed drive"));
        }
        held.extend(store::hold_directories(dir)?);
        held.push(input_file(path)?);
        let canonical = path.canonicalize()?;
        let mut visible = false;
        // An all-ASCII-space entry names no ordinary Win32 directory.
        // Preserve non-ASCII spaces and the spelling of every real entry.
        for entry in search
            .split(';')
            .filter(|entry| !entry.trim_matches(' ').is_empty())
        {
            let directory = Path::new(entry.trim_matches('"'));
            if !local_disk(directory) {
                return Err(error("an earlier PATH entry could not be verified"));
            }
            let _search_directory = match store::hold_directories(directory) {
                Ok(held) => held,
                Err(failure) if failure.kind() == io::ErrorKind::NotFound => continue,
                Err(failure) => return Err(failure),
            };
            let stem = path
                .file_stem()
                .ok_or_else(|| error("the command has no name"))?;
            let base = directory.join(stem);
            // A batch file, PowerShell script, or COM image with the same
            // bare name can win even when the expected .exe is absent.
            let mut candidates = [".com", ".exe", ".bat", ".cmd", ".ps1"]
                .map(|suffix| base.with_extension(&suffix[1..]))
                .to_vec();
            candidates.push(directory.join(name));
            for candidate in candidates {
                let _found = match input_file(&candidate) {
                    Ok(handle) => handle,
                    Err(failure) if failure.kind() == io::ErrorKind::NotFound => continue,
                    Err(failure) => return Err(failure),
                };
                if candidate.canonicalize()? != canonical {
                    return Err(error("an earlier command shadows the installed command"));
                }
                visible = true;
            }
            if visible {
                break;
            }
        }
        if !visible {
            let canonical_directory = canonical
                .parent()
                .ok_or_else(|| error("the verified command has no directory"))?;
            missing.push(canonical_directory.to_path_buf());
        }
    }
    Ok((missing, held))
}

// This runs after the transaction releases its key and state lock. The caller
// never waits for the sum of the per-window Win32 timeouts.
fn notified(result: WindowsPathResult) -> WindowsPathResult {
    if !matches!(
        result,
        WindowsPathResult::Changed { .. }
            | WindowsPathResult::Corrected { .. }
            | WindowsPathResult::Undone(_)
    ) {
        return result;
    }
    let (done, receipt) = std::sync::mpsc::sync_channel(1);
    let started = std::thread::Builder::new()
        .name("windows-path-notice".into())
        .spawn(move || {
            let setting = wide("Environment");
            let sent = unsafe {
                SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    0,
                    setting.as_ptr() as isize,
                    SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    100,
                    null_mut(),
                )
            };
            let _ = done.send(sent != 0);
        });
    if started.is_ok() && receipt.recv_timeout(Duration::from_secs(1)) == Ok(true) {
        result
    } else {
        WindowsPathResult::NotificationUnverified(Box::new(result))
    }
}

fn repair(user: &User, installation: Installation) -> WindowsPathResult {
    let run = format!("install:{}", installation.verified.generation);
    let executable = installation.verified.executable.clone();
    match Transaction::open(user, installation) {
        Ok(mut txn) => {
            let result = match txn.recover().and_then(|()| txn.bind()) {
                Ok(()) => txn.append(user, &run, &[executable]),
                Err(outcome) => outcome,
            };
            txn.finish(result)
        }
        Err(_) => refused("The Windows PATH or private repair state could not be opened safely."),
    }
}

#[derive(Clone, PartialEq, Eq)]
struct InstallationIdentity {
    root: PathBuf,
    executable: PathBuf,
    caller: PathBuf,
    caller_digest: String,
    generation: String,
}

// The initial observation is data, not write authority. Each time it grants
// authority, the transaction must hold both the receipt lock and fresh pins.
#[derive(Clone)]
struct Installation {
    local: PathBuf,
    sid: String,
    caller_name: &'static str,
    process: PathBuf,
    verified: InstallationIdentity,
}

struct InstalledPin {
    identity: InstallationIdentity,
    _directories: Vec<File>,
    _caller: File,
    _executable: File,
    _marker: File,
}

impl Installation {
    fn capture(user: &User, caller_name: &'static str, process: PathBuf) -> io::Result<Self> {
        let initial = Self::probe(&user.local, caller_name, &process)?;
        Ok(Self {
            local: user.local.clone(),
            sid: user.sid.clone(),
            caller_name,
            process,
            verified: initial.identity,
        })
    }

    fn probe(local: &Path, name: &str, process: &Path) -> io::Result<InstalledPin> {
        let install = local.join("cys");
        let expected = install.join("cys.exe");
        // The held files deny writes and deletes; the ancestor handles deny
        // renaming the directory while the observed installation is used.
        let directories = store::hold_directories(&install)?;
        let mut caller = input_file(process)?;
        let mut executable = input_file(&expected)?;
        let current = process.canonicalize()?;
        if current != install.join(name).canonicalize()? {
            return Err(error(
                "the Cys caller is outside the verified per-user installation",
            ));
        }
        let marker = input_file(&expected.with_file_name("cys-installed-version.txt"))?;
        if store::read_text(marker.try_clone()?, 128)?.trim() != env!("CARGO_PKG_VERSION") {
            return Err(error("the installed Cys version could not be verified"));
        }
        let generation = file_digest(&mut executable)?;
        let caller_digest = if name == "cys.exe" {
            generation.clone()
        } else {
            file_digest(&mut caller)?
        };
        Ok(InstalledPin {
            identity: InstallationIdentity {
                root: install.canonicalize()?,
                executable: expected.canonicalize()?,
                caller: current,
                caller_digest,
                generation,
            },
            _directories: directories,
            _caller: caller,
            _executable: executable,
            _marker: marker,
        })
    }

    fn verify_locked(&self) -> io::Result<InstalledPin> {
        let current = Self::probe(&self.local, self.caller_name, &self.process)?;
        if current.identity != self.verified {
            return Err(error("the installed Cys identity changed"));
        }
        Ok(current)
    }
}

fn file_digest(file: &mut File) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn installation_changed() -> WindowsPathResult {
    refused("The Cys installation changed or could not be verified. Try again from the currently installed Cys.")
}

fn installed_cys(user: &User, caller: &'static str) -> io::Result<Installation> {
    Installation::capture(user, caller, std::env::current_exe()?)
}

pub fn install() -> WindowsPathResult {
    let Ok(user) = User::current() else {
        return refused("The per-user Windows profile could not be verified.");
    };
    let Ok(installation) = installed_cys(&user, "cys.exe") else {
        return refused("The per-user Cys installation could not be verified.");
    };
    notified(repair(&user, installation))
}

pub struct VendorPath {
    sid: String,
    image: Image,
}

pub fn effective_path() -> Option<String> {
    User::current().ok()?.effective_path().ok()
}

pub fn read_before_vendor() -> Option<VendorPath> {
    let user = User::current().ok()?;
    let image = Key::environment(false).ok()?.read().ok()?;
    Some(VendorPath {
        sid: user.sid,
        image,
    })
}

pub fn finish_guided(
    before: Option<VendorPath>,
    run: &crate::agent_install::RunState,
) -> WindowsPathResult {
    use crate::agent_install::Verdict;
    let targets: Vec<_> = run
        .outcomes
        .iter()
        .filter(|item| {
            item.selected && matches!(item.verdict, Verdict::Installed | Verdict::Present)
        })
        .filter_map(|item| item.path.clone())
        .collect();
    if !run.done() || targets.is_empty() {
        return WindowsPathResult::Quiet;
    }
    let Ok(user) = User::current() else {
        return refused("The per-user Windows profile could not be verified.");
    };
    let Some(before) = before.filter(|capture| capture.sid == user.sid) else {
        return refused("The PATH before the vendor install could not be verified.");
    };
    let Ok(installation) = installed_cys(&user, "cys-app.exe") else {
        return refused("The per-user Cys installation could not be verified.");
    };
    let run_id = format!("guided:{}", run.run_id);
    let Ok(mut txn) = Transaction::open(&user, installation) else {
        return refused("The Windows PATH or private repair state could not be opened safely.");
    };
    notified(finish_guided_transaction(
        &mut txn,
        &user,
        &before.image,
        &run_id,
        &targets,
    ))
}

fn finish_guided_transaction(
    txn: &mut Transaction,
    user: &User,
    before: &Image,
    run: &str,
    targets: &[PathBuf],
) -> WindowsPathResult {
    if let Err(outcome) = txn.recover() {
        return outcome;
    }
    let after = match txn.key.read() {
        Ok(image) => image,
        Err(_) => return refused("The PATH after the vendor install could not be read."),
    };
    let correction = match plan_type_correction(before, &after) {
        Ok(correction) => correction,
        Err(problem) => return problem.notice(),
    };
    let corrected = if let Some(fixed) = correction {
        match txn.restore_kind(run, after, fixed) {
            Ok(backup) => Some(backup),
            Err(outcome) => return outcome,
        }
    } else {
        None
    };
    let result = match txn.bind() {
        Ok(()) => txn.append(user, run, targets),
        Err(outcome) => outcome,
    };
    let result = txn.finish(result);
    match corrected {
        Some(backup) => WindowsPathResult::Corrected {
            backup,
            append: Box::new(result),
        },
        None => result,
    }
}

pub fn undo() -> WindowsPathResult {
    let Ok(user) = User::current() else {
        return refused("The per-user Windows profile could not be verified.");
    };
    let Ok(installation) = installed_cys(&user, "cys.exe") else {
        return refused("The installed Cys command could not be verified.");
    };
    let result = (|| {
        let Ok(mut txn) = Transaction::open(&user, installation) else {
            return refused("The private PATH repair state could not be opened safely.");
        };
        let result = txn.undo();
        txn.finish(result)
    })();
    notified(result)
}

#[cfg(test)]
mod tests;
