use super::super::compaction::{Identity, Journal, ReceiptFiles, COMPACT_AT};
use super::*;
use std::collections::hash_map::RandomState;
use std::fs::OpenOptions;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    GetAce, IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE,
    ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

const MAX_RECEIPT_BYTES: u64 = 1 << 20;
const MAX_V2_RECEIPT_BYTES: u64 = 2 << 20;

fn checked_kind(file: File, directory: bool) -> io::Result<File> {
    let meta = file.metadata()?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !meta.is_dir()
        } else {
            !meta.is_file()
        }
    {
        return Err(error("an unsafe Windows PATH repair file was refused"));
    }
    Ok(file)
}

pub(super) fn hold_directories(path: &Path) -> io::Result<Vec<File>> {
    if !local_disk(path) {
        return Err(error("a Windows PATH repair directory was not local"));
    }
    let mut names: Vec<_> = path.ancestors().filter(|part| part.has_root()).collect();
    names.reverse();
    names
        .into_iter()
        .map(|name| {
            let fd = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(name)?;
            checked_kind(fd, true)
        })
        .collect()
}

pub(super) fn input_file(path: &Path) -> io::Result<File> {
    checked_kind(
        OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?,
        false,
    )
}

pub(super) fn read_text(file: File, limit: u64) -> io::Result<String> {
    let mut text = String::new();
    file.take(limit + 1).read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(error("a Windows PATH repair file exceeded its size bound"));
    }
    Ok(text)
}

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

fn private_directory(name: &Path, sid: &str) -> io::Result<()> {
    let descriptor = wide(format!(
        "O:{sid}D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"
    ));
    let mut security = LocalAllocation(null_mut());
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut security.0,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0,
        bInheritHandle: 0,
    };
    if unsafe { CreateDirectoryW(wide(name).as_ptr(), &attributes) } == 0 {
        let failure = io::Error::last_os_error();
        if failure.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(failure);
        }
    }
    Ok(())
}

fn check_security(file: &File, sid: &str) -> io::Result<()> {
    let mut owner = null_mut();
    let mut acl: *mut ACL = null_mut();
    let mut descriptor = LocalAllocation(null_mut());
    win(unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor.0,
        )
    })?;
    if sid_text(owner)? != sid || acl.is_null() {
        return Err(error(
            "Windows PATH repair state has an unexpected owner or permissions",
        ));
    }
    for index in 0..unsafe { (*acl).AceCount } {
        let mut entry = null_mut();
        if unsafe { GetAce(acl, u32::from(index), &mut entry) } == 0 || entry.is_null() {
            return Err(error("Windows PATH repair permissions could not be read"));
        }
        let header = unsafe { &*entry.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
        // Accept only ordinary ACCESS_ALLOWED_ACE entries for this user,
        // SYSTEM, and Administrators. An unrecognized ACL shape fails closed.
        if header.AceType != 0 || usize::from(header.AceSize) < size_of::<ACCESS_ALLOWED_ACE>() {
            return Err(error(
                "Windows PATH repair state has unexpected permissions",
            ));
        }
        let allow = unsafe { &*entry.cast::<ACCESS_ALLOWED_ACE>() };
        let found = (&allow.SidStart as *const u32).cast_mut().cast();
        if unsafe {
            IsWellKnownSid(found, WinLocalSystemSid) == 0
                && IsWellKnownSid(found, WinBuiltinAdministratorsSid) == 0
        } && sid_text(found)? != sid
        {
            return Err(error(
                "Windows PATH repair state is shared with an unexpected user",
            ));
        }
    }
    Ok(())
}

struct Disk {
    root: PathBuf,
    sid: String,
    _directories: Vec<File>,
    _lock: File,
}

fn private_part(name: &str) -> io::Result<&str> {
    if name.is_empty()
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err(error("invalid PATH journal pathname"));
    }
    Ok(name)
}

impl Disk {
    fn directory(&self, dir: &str) -> io::Result<(PathBuf, Vec<File>)> {
        let mut path = self.root.clone();
        let mut pins = Vec::new();
        for part in dir.split('/').filter(|part| !part.is_empty()) {
            path.push(private_part(part)?);
            let pin = checked_kind(
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(&path)?,
                true,
            )?;
            check_security(&pin, &self.sid)?;
            pins.push(pin);
        }
        Ok((path, pins))
    }

    fn publish_receipt(
        &self,
        parent: &Path,
        pins: &[File],
        staged: &str,
        final_name: &str,
    ) -> io::Result<()> {
        crate::pack::beneath_move_no_replace(parent, staged, final_name)?;
        let held = pins
            .last()
            .or_else(|| self._directories.last())
            .ok_or_else(|| error("missing held receipt directory"))?;
        match held.sync_all() {
            Err(err) if matches!(err.raw_os_error(), Some(1 | 5 | 6 | 50 | 87)) => {
                eprintln!("Cys PATH receipt used a write-through move; the directory flush was unavailable.");
                Ok(())
            }
            result => result,
        }
    }
}

impl ReceiptFiles for Disk {
    fn names(&self, dir: &str) -> io::Result<Vec<String>> {
        let (path, _pins) = self.directory(dir)?;
        fs::read_dir(path)?
            .map(|entry| {
                entry?
                    .file_name()
                    .into_string()
                    .map_err(|_| error("invalid PATH journal pathname"))
            })
            .collect()
    }

    fn read(&self, dir: &str, name: &str) -> io::Result<String> {
        let (path, _pins) = self.directory(dir)?;
        let file = input_file(&path.join(private_part(name)?))?;
        check_security(&file, &self.sid)?;
        read_text(
            file,
            if dir.is_empty() {
                MAX_RECEIPT_BYTES
            } else {
                MAX_V2_RECEIPT_BYTES
            },
        )
    }

    fn mkdir(&mut self, dir: &str) -> io::Result<()> {
        let (parent, name) = dir.rsplit_once('/').unwrap_or(("", dir));
        let (path, _pins) = self.directory(parent)?;
        private_directory(&path.join(private_part(name)?), &self.sid)?;
        self.directory(dir)?;
        Ok(())
    }

    fn publish(&mut self, dir: &str, name: &str, body: &str) -> io::Result<()> {
        let (path, pins) = self.directory(dir)?;
        let limit = if dir.is_empty() {
            MAX_RECEIPT_BYTES
        } else {
            MAX_V2_RECEIPT_BYTES
        };
        private_part(name)?;
        if body.len() as u64 > limit {
            return Err(error("the PATH receipt exceeds its file size bound"));
        }
        let nonce = self.nonce();
        let staged_name = format!("{name}.{nonce:016x}.tmp");
        let staged = path.join(&staged_name);
        let mut file = checked_kind(
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&staged)?,
            false,
        )?;
        check_security(&file, &self.sid)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        drop(file);
        let verified = input_file(&staged)?;
        check_security(&verified, &self.sid)?;
        if read_text(verified, limit)? != body {
            return Err(error("the staged PATH receipt could not be verified"));
        }
        self.publish_receipt(&path, &pins, &staged_name, name)
    }

    fn nonce(&self) -> u64 {
        RandomState::new().build_hasher().finish()
    }
}

pub(super) struct StateStore {
    disk: Disk,
    pub(super) journal: Journal,
}

impl StateStore {
    pub(super) fn open(user: &User) -> io::Result<Self> {
        let mut parents = hold_directories(&user.local)?;
        let root = user.local.join("cys-path-repair");
        private_directory(&root, &user.sid)?;
        let held = checked_kind(
            OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&root)?,
            true,
        )?;
        check_security(&held, &user.sid)?;
        parents.push(held);
        let lock = checked_kind(
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(root.join("lock"))?,
            false,
        )?;
        check_security(&lock, &user.sid)?;
        let disk = Disk {
            root,
            sid: user.sid.clone(),
            _directories: parents,
            _lock: lock,
        };
        let installation = user.local.canonicalize()?.join("cys");
        let installation = installation
            .to_str()
            .ok_or_else(|| error("the installed Cys root cannot be recorded exactly"))?;
        let journal = Journal::open(
            &disk,
            Identity {
                sid: user.sid.clone(),
                installation: installation.into(),
            },
        )?;
        Ok(Self { disk, journal })
    }

    pub(super) fn latest_backup(&self) -> String {
        if let Some((dir, file)) = self.journal.backup_location() {
            return self.disk.root.join(dir).join(file).display().to_string();
        }
        self.disk.root.display().to_string()
    }

    pub(super) fn active_receipt(&self) -> String {
        if let Some((dir, file)) = self.journal.active_postimage_location() {
            return self.disk.root.join(dir).join(file).display().to_string();
        }
        self.disk.root.display().to_string()
    }

    pub(super) fn claimed(&self, run: &str) -> io::Result<bool> {
        self.journal.claimed(&self.disk, run)
    }

    pub(super) fn prepare_new(&mut self) -> io::Result<()> {
        if self.journal.tail_count() >= COMPACT_AT {
            self.journal.compact(&mut self.disk)?;
        }
        Ok(())
    }

    pub(super) fn record(&mut self, event: Event) -> io::Result<()> {
        self.journal.record(&mut self.disk, event)
    }
}
