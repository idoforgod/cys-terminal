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
                .write(true)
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
        let mut staged_count = 0;
        let mut partial_count = 0;
        for item in fs::read_dir(&self.root)? {
            let item = item?;
            if item.file_name() == "lock" {
                continue;
            }
            // Temporary names confer no authority. Do not follow or read
            // them, even if they look like complete receipts.
            if item
                .path()
                .extension()
                .and_then(|kind| kind.to_str())
                .is_some_and(|kind| kind.eq_ignore_ascii_case("tmp"))
            {
                staged_count += 1;
                continue;
            }
            records.push(item.path());
        }
        // Ordinals have a minimum width, so sort longer names after
        // shorter ones before comparing every name to its actual ordinal.
        records.sort_unstable_by(|a, b| {
            a.as_os_str()
                .len()
                .cmp(&b.as_os_str().len())
                .then_with(|| a.cmp(b))
        });
        for (index, path) in records.into_iter().enumerate() {
            let sequence = index + 1;
            if path != self.file(sequence) {
                return Err(error("the Windows PATH receipt inventory changed"));
            }
            let file = input_file(&path)?;
            check_security(&file, &self.sid)?;
            let text = read_text(file, MAX_RECEIPT_BYTES)?;
            // Reserve even a torn legacy filename. The intact intent
            // stays pending and recovery appends its decision after that name.
            self.sequence = sequence;
            let Some(event) = receipt_event(&text, &self.sid)? else {
                partial_count += 1;
                continue;
            };
            if matches!(&event, Event::Intent { .. }) {
                self.backup = Some(path);
            }
            self.ledger.record(event)?;
        }
        if staged_count != 0 || partial_count != 0 {
            eprintln!("Cys PATH recovery ignored {staged_count} staging file(s) and {partial_count} incomplete legacy receipt(s); the files were retained.");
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

    fn publish_receipt(&self, staged: &str, final_name: &str) -> io::Result<()> {
        // The shared no-replace move uses MoveFileExW with WRITE_THROUGH
        // on Windows. Both names are in the held private directory.
        crate::pack::beneath_move_no_replace(&self.root, staged, final_name)?;
        let parent = self
            ._directories
            .last()
            .ok_or_else(|| error("missing held receipt directory"))?;
        match parent.sync_all() {
            // Directory flush is not supported on every Windows filesystem.
            // Keep the write-through move mandatory and report that limit.
            Err(err) if matches!(err.raw_os_error(), Some(1 | 5 | 6 | 50 | 87)) => {
                eprintln!("Cys PATH receipt used a write-through move; the directory flush was unavailable.");
                Ok(())
            }
            result => result,
        }
    }

    pub(super) fn record(&mut self, event: Event) -> io::Result<()> {
        // The admission ceiling is for new repairs. Recovery and undo
        // must be able to add receipts even to an already-full old history.
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| error("the Windows PATH receipt ordinal overflowed"))?;
        let final_name = format!("{sequence:06}.json");
        let nonce = RandomState::new().build_hasher().finish();
        let staged_name = format!("{sequence:06}.{nonce:016x}.tmp");
        let staged = self.root.join(&staged_name);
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
                .open(&staged)?,
            false,
        )?;
        check_security(&file, &self.sid)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        drop(file);
        let verified = input_file(&staged)?;
        check_security(&verified, &self.sid)?;
        if read_text(verified, MAX_RECEIPT_BYTES)? != body {
            return Err(error("the Windows PATH receipt could not be verified"));
        }
        let event = serde_json::from_str::<Record>(&body)?.event;
        self.publish_receipt(&staged_name, &final_name)?;
        self.ledger.record(event)?;
        self.sequence = sequence;
        if is_backup {
            self.backup = Some(self.file(sequence));
        }
        Ok(())
    }
}
