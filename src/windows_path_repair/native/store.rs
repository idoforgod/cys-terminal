use super::*;
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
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

const MAX_RECEIPTS: usize = 2048;
const MAX_RECEIPT_BYTES: u64 = 1 << 20;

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

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u32,
    sid: String,
    value: String,
    event: Event,
}

const SUBJECT: &str = r"HKCU\Environment\Path";

pub(super) struct StateStore {
    root: PathBuf,
    sid: String,
    _directories: Vec<File>,
    _lock: File,
    pub(super) ledger: Ledger,
    pub(super) sequence: usize,
    backup: Option<PathBuf>,
}

impl StateStore {
    pub(super) fn open(user: &User) -> io::Result<Self> {
        let parents = hold_directories(&user.local)?;
        let root = user.local.join("cys-path-repair");
        private_directory(&root, &user.sid)?;
        Self::open_root(root, parents, &user.sid)
    }

    fn open_root(root: PathBuf, mut parents: Vec<File>, sid: &str) -> io::Result<Self> {
        let held = checked_kind(
            OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&root)?,
            true,
        )?;
        check_security(&held, sid)?;
        parents.push(held);

        // The Windows sharing mode denies a second opener, across processes
        // and sessions, and releases the lock on close or process death.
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
        check_security(&lock, sid)?;
        let mut store = Self {
            root,
            sid: sid.into(),
            _directories: parents,
            _lock: lock,
            ledger: Ledger::default(),
            sequence: 0,
            backup: None,
        };
        store.load()?;
        Ok(store)
    }

    fn file(&self, sequence: usize) -> PathBuf {
        self.root.join(format!("{sequence:06}.json"))
    }

    fn load(&mut self) -> io::Result<()> {
        let mut records = Vec::new();
        for item in fs::read_dir(&self.root)? {
            let item = item?;
            if item.file_name() == "lock" {
                continue;
            }
            if records.len() == MAX_RECEIPTS {
                return Err(error("the Windows PATH receipt history is full"));
            }
            records.push(item.path());
        }
        records.sort();
        for (index, path) in records.into_iter().enumerate() {
            let sequence = index + 1;
            if path != self.file(sequence) {
                return Err(error("the Windows PATH receipt inventory changed"));
            }
            let file = input_file(&path)?;
            check_security(&file, &self.sid)?;
            let text = read_text(file, MAX_RECEIPT_BYTES)?;
            let record: Record = serde_json::from_str(&text)?;
            if record.schema != 1 || record.sid != self.sid || record.value != SUBJECT {
                return Err(error(
                    "the Windows PATH receipt belongs to a different subject",
                ));
            }
            if matches!(&record.event, Event::Intent { .. }) {
                self.backup = Some(path);
            }
            self.ledger.record(record.event)?;
            self.sequence = sequence;
        }
        Ok(())
    }

    pub(super) fn latest_backup(&self) -> String {
        self.backup
            .as_ref()
            .unwrap_or(&self.root)
            .display()
            .to_string()
    }

    pub(super) fn record(&mut self, event: Event) -> io::Result<()> {
        let sequence = self.sequence + 1;
        if sequence > MAX_RECEIPTS {
            return Err(error("the Windows PATH receipt history is full"));
        }
        let path = self.file(sequence);
        let is_backup = matches!(event, Event::Intent { .. });
        let body = serde_json::to_string(&Record {
            schema: 1,
            sid: self.sid.clone(),
            value: SUBJECT.into(),
            event,
        })?;
        let mut file = checked_kind(
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?,
            false,
        )?;
        check_security(&file, &self.sid)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        drop(file);
        let verified = input_file(&path)?;
        check_security(&verified, &self.sid)?;
        if read_text(verified, MAX_RECEIPT_BYTES)? != body {
            return Err(error("the Windows PATH receipt could not be verified"));
        }
        self.ledger
            .record(serde_json::from_str::<Record>(&body)?.event)?;
        self.sequence = sequence;
        if is_backup {
            self.backup = Some(path);
        }
        Ok(())
    }
}
