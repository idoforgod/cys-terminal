//! One permanent permit. The lane registry supplies the binding on reopen.
//! No discovery, lock-file repair, stale timeout or environment fallback.
use super::{Hold, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) const D: &str = "orders.db";
pub(super) const W: &str = "witness";
const LOCK: &str = "writer.lock";
const COMPANIONS: [&str; 3] = ["orders.db-journal", "orders.db-shm", "orders.db-wal"];
pub(super) const LIMIT: usize = 64 * 1024 * 1024;
type Id = (u64, u64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Binding {
    pub path: PathBuf,
    #[cfg(windows)]
    volume_path: PathBuf,
    pub lane: String,
    pub generation: u64,
    chain: Vec<Id>,
    lock: Id,
}

struct Dir {
    #[cfg(windows)]
    path: PathBuf,
    chain: Vec<Id>,
    handles: Vec<File>,
}

impl Dir {
    fn open(path: &Path) -> Result<Self> {
        if !path.is_absolute()
            || path.parent().is_none()
            || path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(Hold::Identity);
        }
        #[cfg(windows)]
        let stable = native::volume_path(path)?;
        #[cfg(windows)]
        let path = stable.as_path();
        let mut dir = Self {
            #[cfg(windows)]
            path: stable.clone(),
            chain: vec![],
            handles: vec![],
        };
        for p in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
            let file = native::directory(p, dir.handles.last())?;
            dir.chain.push(native::identity(&file, true)?);
            dir.handles.push(file);
        }
        Ok(dir)
    }

    fn absent(&self, name: &str) -> Result<()> {
        match native::file(self, name, Access::Read) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            _ => Err(Hold::Identity),
        }
    }

    fn check(&self, binding: &Binding) -> Result<()> {
        if self.chain != binding.chain {
            return Err(Hold::Identity);
        }
        let named = Dir::open(&binding.path)?;
        #[cfg(windows)]
        if self.path != binding.volume_path || named.path != binding.volume_path {
            return Err(Hold::Identity);
        }
        if named.chain != binding.chain
            || native::identity(&native::file(self, LOCK, Access::Read)?, false)? != binding.lock
        {
            return Err(Hold::Identity);
        }
        for name in COMPANIONS {
            self.absent(name)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Read,
    Lock,
    New,
}

pub(super) struct Permit<'a> {
    _owner: File,
    dir: Dir,
    pub binding: &'a Binding,
}

impl Binding {
    // Explicit provisioning only. A failure never unlocks by removing the permit.
    pub fn enroll(path: &Path, lane: String, generation: u64) -> Result<Self> {
        let dir = Dir::open(path)?;
        for name in [D, W].into_iter().chain(COMPANIONS) {
            dir.absent(name)?;
        }
        let file = native::file(&dir, LOCK, Access::New)?;
        let lock = native::identity(&file, false)?;
        crate::repair::durable::full_flush_file(&file)?;
        native::sync(&dir)?;
        let binding = Self {
            path: path.into(),
            #[cfg(windows)]
            volume_path: dir.path.clone(),
            lane,
            generation,
            chain: dir.chain.clone(),
            lock,
        };
        dir.check(&binding)?;
        Ok(binding)
    }
    pub fn acquire(&self) -> Result<Permit<'_>> {
        let dir = Dir::open(&self.path)?;
        #[cfg(windows)]
        if dir.path != self.volume_path {
            return Err(Hold::Identity);
        }
        if dir.chain != self.chain {
            return Err(Hold::Identity);
        }
        let file = native::file(&dir, LOCK, Access::Lock)?;
        if native::identity(&file, false)? != self.lock {
            return Err(Hold::Identity);
        }
        native::lock(&file)?;
        dir.check(self)?;
        Ok(Permit {
            _owner: file,
            dir,
            binding: self,
        })
    }
}

impl Permit<'_> {
    pub fn confirm(&self) -> Result<()> {
        self.dir.check(self.binding)
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let file = native::file(&self.dir, name, Access::Read)?;
        native::identity(&file, false)?;
        let mut bytes = vec![];
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > LIMIT {
            return Err(Hold::Limit);
        }
        Ok(bytes)
    }

    // Never truncate an existing name. Unpublished staging files have no authority.
    pub fn publish(&self, name: &str, bytes: &[u8], old: Option<&[u8]>) -> Result<()> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        if bytes.len() > LIMIT {
            return Err(Hold::Limit);
        }
        self.confirm()?;
        let (tmp, mut file) = loop {
            let tmp = format!(
                ".stage-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            );
            match native::file(&self.dir, &tmp, Access::New) {
                Ok(f) => break (tmp, f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let id = native::identity(&file, false)?;
        file.write_all(bytes)?;
        crate::repair::durable::full_flush_file(&file)?;
        drop(file);
        if native::identity(&native::file(&self.dir, &tmp, Access::Read)?, false)? != id {
            return Err(Hold::Identity);
        }
        match old {
            Some(expected) if self.read(name)? != expected => return Err(Hold::Corrupt),
            None => self.dir.absent(name)?,
            _ => {}
        }
        self.confirm()?;
        native::replace(&self.dir, &tmp, name)?;
        native::sync(&self.dir)?;
        if self.read(name)? != bytes {
            return Err(Hold::Unconfirmed);
        }
        self.confirm().map_err(|_| Hold::Unconfirmed)
    }
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::{
        ffi::CString,
        os::unix::{
            ffi::OsStrExt,
            fs::MetadataExt,
            io::{AsRawFd, FromRawFd},
        },
    };

    fn open(parent: Option<&File>, name: &Path, flags: i32) -> io::Result<File> {
        let name = CString::new(name.as_os_str().as_bytes())?;
        let dir = parent.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
        // SAFETY: live parent and terminated component. The returned fd is owned once.
        let fd = unsafe {
            libc::openat(
                dir,
                name.as_ptr(),
                flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                0o600 as libc::c_int,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    pub fn directory(p: &Path, parent: Option<&File>) -> Result<File> {
        let name = p.file_name().map(Path::new).unwrap_or(p);
        Ok(open(parent, name, libc::O_RDONLY | libc::O_DIRECTORY)?)
    }
    pub fn file(d: &Dir, name: &str, mode: Access) -> io::Result<File> {
        open(
            d.handles.last(),
            Path::new(name),
            match mode {
                Access::Read => libc::O_RDONLY,
                Access::New => libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
                Access::Lock => libc::O_RDWR,
            },
        )
    }
    pub fn identity(f: &File, dir: bool) -> Result<Id> {
        let m = f.metadata()?;
        if if dir {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        } {
            return Err(Hold::Identity);
        }
        Ok((m.dev() as u64, m.ino()))
    }
    pub fn lock(f: &File) -> Result<()> {
        // SAFETY: the open description stays owned until Permit drops.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = io::Error::last_os_error();
            return Err(if e.kind() == io::ErrorKind::WouldBlock {
                Hold::Busy
            } else {
                e.into()
            });
        }
        Ok(())
    }
    pub fn replace(d: &Dir, from: &str, to: &str) -> io::Result<()> {
        let fd = d.handles.last().unwrap().as_raw_fd();
        let (a, b) = (CString::new(from)?, CString::new(to)?);
        // SAFETY: both are internal single components relative to the same live fd.
        if unsafe { libc::renameat(fd, a.as_ptr(), fd, b.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn sync(d: &Dir) -> io::Result<()> {
        d.handles.last().unwrap().sync_all()
    }
}

// Accept only a volume root from the handle query. In particular, a drive
// mapping into a subdirectory must not introduce unpinned ancestors.
#[cfg(any(windows, test))]
pub(super) fn volume_child(volume: &str, relative: &str) -> Result<PathBuf> {
    let id = volume
        .strip_prefix(r"\\?\Volume{")
        .and_then(|s| s.strip_suffix(r"}\"))
        .ok_or(Hold::Identity)?;
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
        || relative
            .split('\\')
            .any(|s| s.is_empty() || s.ends_with(['.', ' ']) || s.contains([':', '/', '\0']))
    {
        return Err(Hold::Identity);
    }
    Ok(PathBuf::from(format!("{volume}{relative}")))
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        fs::OpenOptions,
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
        path::{Component, Prefix},
    };
    use windows_sys::Win32::{
        Foundation::ERROR_LOCK_VIOLATION, Storage::FileSystem::*, System::IO::OVERLAPPED,
    };

    // Only the drive root is opened by letter. Walk every directory, including
    // the volume root, again by GUID before any child can be opened or written.
    pub fn volume_path(p: &Path) -> Result<PathBuf> {
        if !matches!(p.components().next(), Some(Component::Prefix(c))
            if matches!(c.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(Hold::Identity);
        }
        let drive = p.ancestors().last().ok_or(Hold::Identity)?;
        let file = directory(drive, None)?;
        identity(&file, true)?;
        let mut buf = [0u16; 64];
        // SAFETY: live directory handle and output size in UTF-16 code units.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                VOLUME_NAME_GUID | FILE_NAME_NORMALIZED,
            )
        } as usize;
        if n == 0 || n >= buf.len() {
            return Err(Hold::Identity);
        }
        let volume = String::from_utf16(&buf[..n]).map_err(|_| Hold::Identity)?;
        let relative = p
            .strip_prefix(drive)
            .ok()
            .and_then(Path::to_str)
            .ok_or(Hold::Identity)?;
        volume_child(&volume, relative)
    }
    pub fn directory(p: &Path, _: Option<&File>) -> Result<File> {
        Ok(OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)?)
    }
    pub fn file(d: &Dir, name: &str, mode: Access) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(mode != Access::Read)
            .create_new(mode == Access::New)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(d.path.join(name))
    }
    pub fn identity(f: &File, dir: bool) -> Result<Id> {
        // SAFETY: writable output structure and live file handle.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
            || (!dir && info.nNumberOfLinks != 1)
        {
            return Err(Hold::Identity);
        }
        Ok((
            info.dwVolumeSerialNumber as u64,
            (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
        ))
    }
    pub fn lock(f: &File) -> Result<()> {
        // SAFETY: synchronous file, zero offset, no pending asynchronous operation.
        let mut offset: OVERLAPPED = unsafe { std::mem::zeroed() };
        if unsafe {
            LockFileEx(
                f.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut offset,
            )
        } == 0
        {
            let e = io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(ERROR_LOCK_VIOLATION as i32) {
                Hold::Busy
            } else {
                e.into()
            });
        }
        Ok(())
    }
    pub fn replace(d: &Dir, from: &str, to: &str) -> io::Result<()> {
        let wide = |n: &str| {
            d.path
                .join(n)
                .as_os_str()
                .encode_wide()
                .chain([0])
                .collect::<Vec<_>>()
        };
        let (a, b) = (wide(from), wide(to));
        // SAFETY: two terminated names under the held non-reparse directory.
        if unsafe {
            MoveFileExW(
                a.as_ptr(),
                b.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn sync(_: &Dir) -> io::Result<()> {
        Ok(())
    } // MOVEFILE_WRITE_THROUGH above
}
