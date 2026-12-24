use super::wire::{invalid, DirectoryIdentity, Fingerprint};
use std::fs::File;
use std::io;
use std::path::Path;

pub(crate) struct OpenDirectory {
    pub identity: DirectoryIdentity,
    #[cfg(unix)]
    pub file: File,
    #[cfg(windows)]
    handles: Vec<File>,
}

impl OpenDirectory {
    pub(crate) fn recheck(&self) -> io::Result<()> {
        #[cfg(unix)]
        let canonical = unix_final_path(&self.file, Path::new(&self.identity.canonical_directory))?;
        #[cfg(windows)]
        let canonical = {
            let file = self
                .handles
                .last()
                .ok_or_else(|| invalid("no opened directory handle"))?;
            if windows_identity(file)? != self.identity.directory_fingerprint {
                return Err(invalid(
                    "opened directory fingerprint changed before publication",
                ));
            }
            windows_final_path(file)?
        };
        if canonical != self.identity.canonical_directory {
            return Err(invalid("opened directory moved before publication"));
        }
        Ok(())
    }
}

fn utf8(path: &Path) -> io::Result<&str> {
    path.to_str()
        .ok_or_else(|| invalid("directory path is not UTF-8"))
}

#[cfg(unix)]
impl OpenDirectory {
    pub fn open(path: &Path) -> io::Result<Self> {
        use super::wire::unix_path_shape;

        let path_text = utf8(path)?;
        if !unix_path_shape(path_text) {
            return Err(invalid(
                "directory path is not absolute and canonical in form",
            ));
        }
        let mut file = File::open("/")?;
        if path_text != "/" {
            for segment in path_text[1..].split('/') {
                file = unix_open_at(&file, segment, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
            }
        }
        Self::from_unix_file(file, path)
    }

    fn from_unix_file(file: File, path: &Path) -> io::Result<Self> {
        use super::wire::unix_path_shape;
        use std::os::unix::fs::MetadataExt;

        let meta = file.metadata()?;
        if !meta.is_dir() {
            return Err(invalid("opened path is not a directory"));
        }
        let canonical_directory = unix_final_path(&file, path)?;
        if !unix_path_shape(&canonical_directory) {
            return Err(invalid("unverifiable canonical path for opened directory"));
        }
        Ok(Self {
            identity: DirectoryIdentity {
                canonical_directory,
                directory_fingerprint: Fingerprint::Unix {
                    dev: meta.dev(),
                    ino: meta.ino(),
                },
            },
            file,
        })
    }
}

#[cfg(unix)]
pub(crate) fn unix_open_at(
    parent: &File,
    name: &str,
    flags: libc::c_int,
    mode: libc::mode_t,
) -> io::Result<File> {
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd};

    if name.is_empty() || name.contains('/') || matches!(name, "." | "..") {
        return Err(invalid("unsafe relative directory entry"));
    }
    let component = CString::new(name).map_err(|_| invalid("NUL in directory entry"))?;
    // The C variadic argument is promoted even on platforms with a narrow mode_t.
    #[allow(clippy::unnecessary_cast)]
    let mode = mode as libc::c_uint;
    // SAFETY: parent is a live directory handle, component is terminated, and the
    // successful openat result is an owned file descriptor.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            component.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            mode,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat just returned this descriptor and no other owner exists.
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(target_os = "macos")]
fn unix_final_path(file: &File, _: &Path) -> io::Result<String> {
    use std::ffi::CStr;
    use std::os::fd::AsRawFd;

    let mut buffer = [0 as libc::c_char; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH accepts a writable MAXPATHLEN buffer and the handle is live.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if !buffer.contains(&0) {
        return Err(invalid("unterminated handle path"));
    }
    // SAFETY: buffer is initialized and contains a NUL terminator.
    let result = unsafe { CStr::from_ptr(buffer.as_ptr()) };
    result
        .to_str()
        .map(str::to_owned)
        .map_err(|_| invalid("handle path is not UTF-8"))
}

#[cfg(target_os = "linux")]
fn unix_final_path(file: &File, _: &Path) -> io::Result<String> {
    use std::os::fd::AsRawFd;
    let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
    let text = utf8(&path)?;
    if text.ends_with(" (deleted)") {
        return Err(invalid("directory handle no longer has a verifiable path"));
    }
    Ok(text.to_owned())
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn unix_final_path(file: &File, path: &Path) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    let canonical = std::fs::canonicalize(path)?;
    let expected = file.metadata()?;
    let observed = canonical.metadata()?;
    if (observed.dev(), observed.ino()) != (expected.dev(), expected.ino()) {
        return Err(invalid(
            "canonical path does not identify the opened directory",
        ));
    }
    Ok(utf8(&canonical)?.to_owned())
}

#[cfg(windows)]
impl OpenDirectory {
    pub fn open(path: &Path) -> io::Result<Self> {
        use super::wire::windows_path_shape;
        use std::fs::OpenOptions;
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use std::path::{Component, PathBuf};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        };

        let text = utf8(path)?;
        let full = super::wire::windows_directory_spelling(text)
            .ok_or_else(|| invalid("directory path is not normalized DOS form"))?;

        let mut current = PathBuf::new();
        let mut handles = Vec::new();
        for part in Path::new(full.as_ref()).components() {
            current.push(part.as_os_str());
            if matches!(part, Component::Prefix(_)) {
                continue;
            }
            // Hold ancestor handles without write/delete sharing to keep the
            // inspected path from being replaced or rewritten as a reparse point.
            let file = OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&current)?;
            let meta = file.metadata()?;
            if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(invalid("non-directory or reparse-point path component"));
            }
            handles.push(file);
        }

        let file = handles
            .last()
            .ok_or_else(|| invalid("no opened directory handle"))?;
        let canonical_directory = windows_final_path(file)?;
        if !windows_path_shape(&canonical_directory) {
            return Err(invalid(
                "opened handle did not supply a normalized DOS path",
            ));
        }
        let directory_fingerprint = windows_identity(file)?;

        Ok(Self {
            identity: DirectoryIdentity {
                canonical_directory,
                directory_fingerprint,
            },
            handles,
        })
    }
}

#[cfg(windows)]
fn windows_final_path(file: &File) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, VOLUME_NAME_DOS,
    };

    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the handle is live and the UTF-16 buffer has writable capacity.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if length < buffer.len() {
            return String::from_utf16(&buffer[..length])
                .map_err(|_| invalid("handle path cannot be represented as UTF-8"));
        }
        if length > 32_768 {
            return Err(invalid("canonical Windows path exceeds the Win32 limit"));
        }
        buffer.resize(length + 1, 0);
    }
}

#[cfg(windows)]
fn windows_identity(file: &File) -> io::Result<Fingerprint> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };

    let mut info = std::mem::MaybeUninit::<FILE_ID_INFO>::uninit();
    // SAFETY: FileIdInfo fills the correctly sized FILE_ID_INFO on a live handle.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            info.as_mut_ptr().cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful FileIdInfo query initialized the entire structure.
    let info = unsafe { info.assume_init() };
    Ok(Fingerprint::Windows {
        volume_serial: info.VolumeSerialNumber,
        file_id: info
            .FileId
            .Identifier
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

#[cfg(unix)]
pub(super) fn open_registry(root: &OpenDirectory, name: &str) -> io::Result<File> {
    use std::os::unix::fs::MetadataExt;

    let uid = unsafe { libc::geteuid() };
    let dir = root.file.metadata()?;
    if dir.uid() != uid || dir.mode() & 0o022 != 0 {
        return Err(invalid("Claude registry root is not owner-controlled"));
    }
    let file = unix_open_at(&root.file, name, libc::O_RDONLY | libc::O_NONBLOCK, 0)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(invalid(
            "Claude registry is not an owner-controlled regular file",
        ));
    }
    Ok(file)
}

#[cfg(windows)]
pub(super) fn open_registry(root: &OpenDirectory, name: &str) -> io::Result<File> {
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    open_windows_state_entry(root, name, FILE_SHARE_READ)
}

pub(super) fn open_publication_lock(root: &OpenDirectory) -> io::Result<File> {
    // A4269's publisher owns creation and takes the exclusive lock on this file.
    const NAME: &str = ".claude-slots.v1.lock";
    #[cfg(unix)]
    {
        open_registry(root, NAME)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        // Share access to the file itself with the publisher. The OS byte-range
        // lock decides contention, and delete sharing remains disabled.
        open_windows_state_entry(root, NAME, FILE_SHARE_READ | FILE_SHARE_WRITE)
    }
}

#[cfg(windows)]
fn open_windows_state_entry(root: &OpenDirectory, name: &str, sharing: u32) -> io::Result<File> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ,
    };

    let directory = Path::new(&root.identity.canonical_directory);
    let owner_check = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(directory)?;
    super::windows_registry_acl::verify(&owner_check)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(sharing)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(directory.join(name))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(invalid("Claude registry is not a regular, unlinked file"));
    }
    super::windows_registry_acl::verify(&file)?;
    Ok(file)
}
