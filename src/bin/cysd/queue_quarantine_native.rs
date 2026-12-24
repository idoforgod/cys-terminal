//! Native filesystem operations for the custody worker's single I/O seam.
use super::{
    invalid, Budget, Cause, CustodyFs, FileIdentity, Intent, RootIdentity, Witness, INTENT_FILE,
};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct NativeFs {
    staged: RefCell<Option<PathBuf>>,
}

impl NativeFs {
    pub(super) fn new() -> Self {
        Self {
            staged: RefCell::new(None),
        }
    }

    pub(super) fn capture_queue_file(
        &self,
        path: &Path,
        budget: &Budget<'_>,
    ) -> io::Result<Option<(Witness, io::Result<Vec<u8>>)>> {
        let Some(identity) = identity_at(path, budget)? else {
            return Ok(None);
        };
        let mut digest = Sha256::new();
        let mut bytes = Vec::new();
        let read = self.read_bound(path, &identity, budget, |part| {
            bytes.try_reserve(part.len()).map_err(io::Error::other)?;
            digest.update(part);
            bytes.extend_from_slice(part);
            Ok(())
        });
        let sha256 = if read.is_ok() {
            Some(format!("{:x}", digest.finalize()))
        } else {
            budget.check()?;
            if identity_at(path, budget)?.as_ref() != Some(&identity) {
                return Err(invalid(format!(
                    "queue quarantine file changed: {}",
                    path.display()
                )));
            }
            None
        };
        Ok(Some((Witness { identity, sha256 }, read.map(|_| bytes))))
    }

    fn read_bound(
        &self,
        path: &Path,
        start: &FileIdentity,
        budget: &Budget<'_>,
        mut accept: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut file = open_regular(path, true, budget)?;
        let opened = handle_identity(&file, budget)?;
        if opened != *start {
            return Err(invalid("queue quarantine document changed before open"));
        }
        let mut bytes = 0_u64;
        let mut buffer = [0_u8; 32 * 1024];
        loop {
            let n = budget.call(|| file.read(&mut buffer))?;
            if n == 0 {
                break;
            }
            bytes = bytes
                .checked_add(n as u64)
                .ok_or_else(|| invalid("file size overflow"))?;
            if bytes > opened.size {
                return Err(invalid("queue quarantine document grew during read"));
            }
            accept(&buffer[..n])?;
        }
        if bytes != opened.size
            || handle_identity(&file, budget)? != opened
            || identity_at(path, budget)?.as_ref() != Some(&opened)
        {
            return Err(invalid("queue quarantine document changed during read"));
        }
        Ok(())
    }
}

impl CustodyFs for NativeFs {
    fn stage_intent(&self, archive: &Path, intent: &Intent, budget: &Budget<'_>) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(intent).map_err(invalid)?;
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);
        let stage = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
        let staged = archive.join(format!(".intent-{}-{stage}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        configure_leaf(&mut options);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = budget.call(|| options.open(&staged))?;
        let mut remaining = bytes.as_slice();
        while !remaining.is_empty() {
            let n = budget.call(|| file.write(remaining))?;
            if n == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            remaining = &remaining[n..];
        }
        budget.call(|| file.sync_all())?;
        self.staged.replace(Some(staged));
        Ok(())
    }

    fn publish_intent(&self, archive: &Path) -> io::Result<()> {
        let staged = self
            .staged
            .take()
            .ok_or_else(|| invalid("queue quarantine intent was not staged"))?;
        fs::rename(staged, archive.join(INTENT_FILE))
    }

    fn root_identity(&self, root: &Path, budget: &Budget<'_>) -> io::Result<RootIdentity> {
        root_identity(root, budget)
    }

    fn read_document(&self, path: &Path, budget: &Budget<'_>) -> io::Result<Vec<u8>> {
        let stamp = identity_at(path, budget)?.ok_or(io::ErrorKind::NotFound)?;
        let mut bytes = Vec::new();
        self.read_bound(path, &stamp, budget, |part| {
            bytes.try_reserve(part.len()).map_err(io::Error::other)?;
            bytes.extend_from_slice(part);
            Ok(())
        })?;
        Ok(bytes)
    }

    fn observe(&self, path: &Path, budget: &Budget<'_>) -> io::Result<Option<Witness>> {
        let Some(identity) = identity_at(path, budget)? else {
            return Ok(None);
        };
        let mut hasher = Sha256::new();
        let digest = match self.read_bound(path, &identity, budget, |part| {
            hasher.update(part);
            Ok(())
        }) {
            Ok(()) => Some(format!("{:x}", hasher.finalize())),
            Err(error)
                if error.kind() == io::ErrorKind::PermissionDenied
                    && identity_at(path, budget)?.as_ref() == Some(&identity) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        Ok(Some(Witness {
            identity,
            sha256: digest,
        }))
    }

    fn rename_no_replace(&self, source: &Path, dest: &Path) -> io::Result<()> {
        rename_no_replace(source, dest)
    }

    fn rename_cause(&self, source: &Path, error: &io::Error, budget: &Budget<'_>) -> Cause {
        rename_cause(source, error, budget)
    }

    fn sync_directory(&self, path: &Path, budget: &Budget<'_>) -> io::Result<()> {
        let directory = budget.call(|| open_directory(path))?;
        folder_synced(budget.call(|| directory.sync_all()), cfg!(windows))
    }
}

/// Windows flushes a folder that is open for writing; where a disk there refuses it, the files themselves are flushed already, and the
/// queue may not stand still for it (`delivery::sync_dir` and `pending_requests::sync_directory` go on without it too).
pub(super) fn folder_synced(done: io::Result<()>, windows: bool) -> io::Result<()> {
    match done {
        Err(e) if windows && matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported) => Ok(()),
        done => done,
    }
}

fn time_parts(time: SystemTime) -> io::Result<(i64, u32)> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(offset) => {
            let seconds = offset.as_secs().try_into().map_err(invalid)?;
            Ok((seconds, offset.subsec_nanos()))
        }
        Err(error) => {
            let before = error.duration();
            let seconds = i64::try_from(before.as_secs()).map_err(invalid)?;
            let nanos = before.subsec_nanos();
            if nanos == 0 {
                Ok((-seconds, 0))
            } else {
                Ok((-seconds - 1, 1_000_000_000 - nanos))
            }
        }
    }
}

#[cfg(unix)]
fn unix_identity(metadata: &fs::Metadata) -> io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let (mtime_seconds, mtime_nanos) = time_parts(metadata.modified()?)?;
    Ok(FileIdentity {
        device: metadata.dev(),
        inode: metadata.ino(),
        size: metadata.len(),
        mtime_seconds,
        mtime_nanos,
        ctime_seconds: metadata.ctime(),
        ctime_nanos: metadata.ctime_nsec().try_into().map_err(invalid)?,
    })
}

#[cfg(unix)]
fn handle_identity(file: &File, budget: &Budget<'_>) -> io::Result<FileIdentity> {
    unix_identity(&budget.call(|| file.metadata())?)
}

#[cfg(windows)]
fn handle_identity(file: &File, budget: &Budget<'_>) -> io::Result<FileIdentity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // The opened handle, rather than a lossy path spelling, owns this claim.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    budget.call(|| {
        if unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })?;
    let meta = budget.call(|| file.metadata())?;
    let (mtime_seconds, mtime_nanos) = time_parts(meta.modified()?)?;
    // Creation time is the available stable diagnostic time on this API.
    let (ctime_seconds, ctime_nanos) = time_parts(meta.created()?)?;
    Ok(FileIdentity {
        device: u64::from(info.dwVolumeSerialNumber),
        inode: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        size: meta.len(),
        mtime_seconds,
        mtime_nanos,
        ctime_seconds,
        ctime_nanos,
    })
}

fn identity_at(path: &Path, budget: &Budget<'_>) -> io::Result<Option<FileIdentity>> {
    let metadata = match budget.call(|| fs::symlink_metadata(path)) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !regular(&metadata) {
        return Err(invalid(format!(
            "queue quarantine refuses non-regular {}",
            path.display()
        )));
    }
    #[cfg(unix)]
    return unix_identity(&metadata).map(Some);
    #[cfg(windows)]
    {
        let file = open_regular(path, false, budget)?;
        handle_identity(&file, budget).map(Some)
    }
}

fn regular(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    metadata.is_file()
}

#[cfg(unix)]
fn configure_leaf(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
}

#[cfg(windows)]
fn configure_leaf(options: &mut OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
}

fn open_regular(path: &Path, content: bool, budget: &Budget<'_>) -> io::Result<File> {
    let mut options = OpenOptions::new();
    configure_leaf(&mut options);
    if content {
        options.read(true);
    } else {
        #[cfg(unix)]
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;
            options.access_mode(FILE_READ_ATTRIBUTES);
        }
    }
    let file = budget.call(|| options.open(path))?;
    if !regular(&budget.call(|| file.metadata())?) {
        return Err(invalid(
            "queue quarantine refused to open a non-regular file",
        ));
    }
    Ok(file)
}

#[cfg(unix)]
fn open_directory(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)
}

#[cfg(windows)]
fn open_directory(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

pub(super) fn root_identity(path: &Path, budget: &Budget<'_>) -> io::Result<RootIdentity> {
    let canon = budget.call(|| fs::canonicalize(path))?;
    let directory = budget.call(|| open_directory(&canon))?;
    let identity = handle_identity(&directory, budget)?;
    Ok(RootIdentity {
        canonical_path: canon,
        device: identity.device,
        inode: identity.inode,
    })
}

#[cfg(unix)]
pub(super) fn rename_no_replace(source: &Path, dest: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let source = CString::new(source.as_os_str().as_bytes()).map_err(invalid)?;
    let dest = CString::new(dest.as_os_str().as_bytes()).map_err(invalid)?;
    #[cfg(target_os = "macos")]
    let rc = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            dest.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    #[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "android"))]
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            dest.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(not(any(
        target_os = "macos",
        all(target_os = "linux", target_env = "gnu"),
        target_os = "android"
    )))]
    let rc: i32 = {
        let _ = (source, dest);
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
pub(super) fn rename_no_replace(source: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let dest: Vec<u16> = dest.as_os_str().encode_wide().chain(Some(0)).collect();
    let success = unsafe { MoveFileExW(source.as_ptr(), dest.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if success != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// This lock belongs to the canonical directory, independent of the socket name.
pub(super) fn lock_root(root: &RootIdentity, budget: &Budget<'_>) -> io::Result<File> {
    let directory = budget.call(|| open_directory(&root.canonical_path))?;
    let stamp = handle_identity(&directory, budget)?;
    if (stamp.device, stamp.inode) != (root.device, root.inode) {
        return Err(invalid(format!(
            "queue quarantine state root changed: {}",
            root.canonical_path.display()
        )));
    }
    #[cfg(unix)]
    let lock = directory;
    #[cfg(windows)]
    let lock = {
        // Win32 byte range locking needs an ordinary file handle. The
        // directory handle above still proves where that lock belongs.
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        configure_leaf(&mut options);
        let lock_path = root.canonical_path.join(".queue-quarantine-writer");
        let lock = budget.call(|| options.open(&lock_path))?;
        if !regular(&budget.call(|| lock.metadata())?)
            || handle_identity(&lock, budget)?.device != root.device
            || root_identity(&root.canonical_path, budget)? != *root
        {
            return Err(invalid(
                "queue quarantine writer lock is outside its state root",
            ));
        }
        lock
    };
    if !try_exclusive(&lock, budget)? {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "queue quarantine writer already holds {}",
                root.canonical_path.display()
            ),
        ));
    }
    Ok(lock)
}

#[cfg(unix)]
fn try_exclusive(file: &File, budget: &Budget<'_>) -> io::Result<bool> {
    use std::os::unix::io::AsRawFd;
    budget.call(|| {
        // SAFETY: file owns this descriptor through the nonblocking call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::WouldBlock {
            Ok(false)
        } else {
            Err(error)
        }
    })
}

#[cfg(windows)]
fn try_exclusive(file: &File, budget: &Budget<'_>) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::ERROR_LOCK_VIOLATION;
    use windows_sys::Win32::Storage::FileSystem::{
        LockFileEx, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY,
    };
    budget.call(|| {
        // SAFETY: a zeroed OVERLAPPED specifies byte offset zero. File keeps
        // the handle live through this synchronous, nonblocking request.
        let mut offset = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            LockFileEx(
                file.as_raw_handle() as _,
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut offset,
            )
        };
        if ok != 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_LOCK_VIOLATION as i32) {
            Ok(false)
        } else {
            Err(error)
        }
    })
}

#[cfg(unix)]
pub(super) fn probe_legacy_writers(
    root: &RootIdentity,
    own_endpoint: &Path,
    endpoint_lock: &File,
    budget: &Budget<'_>,
) -> io::Result<()> {
    let endpoint_stamp = handle_identity(endpoint_lock, budget)?;
    let mut retries = crate::lock_retry_schedule().into_iter();
    loop {
        let Some(holder) = find_legacy_writer(root, own_endpoint, &endpoint_stamp, budget)? else {
            return Ok(());
        };
        let Some(delay) = retries.next() else {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, holder));
        };
        let delay = crate::jittered(delay);
        budget.check()?;
        let remaining = budget.deadline.saturating_duration_since((budget.now)());
        std::thread::sleep(delay.min(remaining));
    }
}

#[cfg(unix)]
fn find_legacy_writer(
    root: &RootIdentity,
    own_endpoint: &Path,
    endpoint_stamp: &FileIdentity,
    budget: &Budget<'_>,
) -> io::Result<Option<String>> {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::net::UnixStream;

    let mut entries = budget.call(|| fs::read_dir(&root.canonical_path))?;
    while let Some(entry) = budget.call(|| entries.next().transpose())? {
        let path = entry.path();
        let file_type = budget.call(|| entry.file_type())?;
        if file_type.is_socket() {
            let stream = match budget.call(|| UnixStream::connect(&path)) {
                Ok(stream) => stream,
                Err(error) if error.kind() == io::ErrorKind::TimedOut => return Err(error),
                Err(_) => continue,
            };
            let peer = budget.call(|| Ok(crate::peer_pid(&stream)))?;
            let live_cysd = match peer {
                Some(pid) => budget.call(|| Ok(crate::deadman::pid_is_cysd(pid)))?,
                None => false,
            };
            if live_cysd || own_endpoint.file_name() == path.file_name() {
                return Ok(Some(format!(
                    "queue quarantine root {} has a live daemon at {}",
                    root.canonical_path.display(),
                    path.display()
                )));
            }
        } else if file_type.is_file() && entry.file_name().as_encoded_bytes().ends_with(b".lock") {
            let lock = match open_regular(&path, false, budget) {
                Ok(lock) => lock,
                // An unreadable or vanished unassociated name is not a
                // writer. The socket observations are independent of this.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
                    ) =>
                {
                    continue
                }
                Err(error) => return Err(error),
            };
            let stamp = handle_identity(&lock, budget)?;
            if (stamp.device, stamp.inode) == (endpoint_stamp.device, endpoint_stamp.inode) {
                continue;
            }
            if !try_exclusive(&lock, budget)? {
                return Ok(Some(format!(
                    "queue quarantine root {} has a held lock {} (device {}, inode {})",
                    root.canonical_path.display(),
                    path.display(),
                    stamp.device,
                    stamp.inode
                )));
            }
        }
    }
    Ok(None)
}

pub(super) fn new_quarantine_id(budget: &Budget<'_>) -> io::Result<String> {
    #[cfg(unix)]
    {
        let mut random = budget.call(|| File::open("/dev/urandom"))?;
        let mut bytes = [0u8; 16];
        let mut remaining = bytes.as_mut_slice();
        while !remaining.is_empty() {
            let count = budget.call(|| random.read(remaining))?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            remaining = &mut remaining[count..];
        }
        Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }
    #[cfg(windows)]
    {
        budget
            .call(|| crate::channels::random_token_hex().map_err(io::Error::other))
            .map(|value| value[..32].to_string())
    }
}

pub(super) fn create_archive(path: &Path, budget: &Budget<'_>) -> io::Result<()> {
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    budget.call(|| directory.create(path))
}

pub(super) fn write_new_document(path: &Path, body: &[u8], budget: &Budget<'_>) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    configure_leaf(&mut options);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = budget.call(|| options.open(path))?;
    let mut remaining = body;
    while !remaining.is_empty() {
        let n = budget.call(|| file.write(remaining))?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        remaining = &remaining[n..];
    }
    budget.call(|| file.sync_all())
}

#[cfg(target_os = "macos")]
fn rename_cause(source: &Path, error: &io::Error, budget: &Budget<'_>) -> Cause {
    use std::os::macos::fs::MetadataExt;
    if error.kind() == io::ErrorKind::PermissionDenied
        && budget
            .call(|| fs::symlink_metadata(source))
            .is_ok_and(|metadata| {
                metadata.st_flags() & (libc::UF_IMMUTABLE | libc::SF_IMMUTABLE) != 0
            })
    {
        Cause::ImmutableFlag
    } else {
        Cause::Unknown
    }
}

#[cfg(windows)]
fn rename_cause(source: &Path, error: &io::Error, budget: &Budget<'_>) -> Cause {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    if error.raw_os_error() != Some(ERROR_SHARING_VIOLATION as i32) {
        return Cause::Unknown;
    }
    const DELETE_ACCESS: u32 = 0x0001_0000;
    let mut options = OpenOptions::new();
    options
        .access_mode(DELETE_ACCESS)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE);
    configure_leaf(&mut options);
    match budget.call(|| options.open(source)) {
        Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
            Cause::DeleteDenyingHandle
        }
        _ => Cause::Unknown,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn rename_cause(_source: &Path, _error: &io::Error, _budget: &Budget<'_>) -> Cause {
    Cause::Unknown
}
