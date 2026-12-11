//! Read-only Unix CLI discovery. The installer transaction must revalidate the
//! selected directory and capture an existing link before it makes any change.

use std::env;
use std::ffi::{CString, OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

const DIR_FLAGS: libc::c_int =
    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
const PROTECTED: &str = "/usr/local/bin";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    User,
    Protected,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Entry {
    Vacant,
    AdoptExisting,
    ReplacePrior(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    UnqualifiedSearchPath,
    UnverifiedExecutable,
    ConflictingEntry,
    NoEligibleDirectory,
}

/// Holds the executable descriptor validated by the installer. Reopening its
/// name must still reach that inode through a trusted, symlink-free parent.
pub struct VerifiedExecutable {
    path: PathBuf,
    file: File,
}

impl VerifiedExecutable {
    pub fn from_open_file(path: &Path, file: &File) -> io::Result<Self> {
        let verified = Self {
            path: path.to_owned(),
            file: file.try_clone()?,
        };
        if !verified.still_named()? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "unverified executable",
            ));
        }
        Ok(verified)
    }

    fn still_named(&self) -> io::Result<bool> {
        if !absolute_clean(&self.path) {
            return Ok(false);
        }
        let uid = unsafe { libc::geteuid() };
        let parent = open_directory(self.path.parent().unwrap(), uid)?;
        let name = CString::new(self.path.file_name().unwrap().as_bytes())?;
        let named = stat_at(&parent, &name)?;
        let held = self.file.metadata()?;
        Ok(held.is_file()
            && held.mode() & 0o111 != 0
            && held.mode() & 0o022 == 0
            && (held.uid() == 0 || held.uid() == uid)
            && has_safe_acl(&self.file)
            && held.dev() == named.st_dev as u64
            && held.ino() == named.st_ino as u64)
    }
}

pub struct Request<'a> {
    pub search: &'a OsStr,
    pub executable: &'a VerifiedExecutable,
    /// Exact targets from installer custody evidence, including a recorded
    /// target whose old bundle has since been removed.
    pub prior_installer_targets: &'a [PathBuf],
    pub protected_authorized: bool,
}

pub struct Plan {
    directory_path: PathBuf,
    directory: File,
    tier: Tier,
    entry: Entry,
}

impl Plan {
    pub fn directory_path(&self) -> &Path {
        &self.directory_path
    }

    pub fn directory(&self) -> &File {
        &self.directory
    }

    pub fn tier(&self) -> Tier {
        self.tier
    }

    pub fn entry(&self) -> &Entry {
        &self.entry
    }
}

pub fn plan(
    request: Request<'_>,
    supports_exclusive_rename: impl Fn(&File) -> bool,
) -> Result<Plan, Refusal> {
    let directories: Vec<_> = env::split_paths(request.search).collect();
    if directories.is_empty() || directories.iter().any(|path| !absolute_clean(path)) {
        return Err(Refusal::UnqualifiedSearchPath);
    }
    if !matches!(request.executable.still_named(), Ok(true)) {
        return Err(Refusal::UnverifiedExecutable);
    }

    let uid = unsafe { libc::geteuid() };
    let mut user = Vec::new();
    let mut protected = Vec::new();
    let mut earlier_prior = false;
    for path in directories {
        let root_owned_protected = path == Path::new(PROTECTED) && request.protected_authorized;
        let protected_directory = root_owned_protected
            .then(|| open_directory(&path, 0).ok())
            .flatten();
        let (opened, root_owned_protected) = match protected_directory {
            Some(directory) => (Ok(directory), true),
            None => (open_directory(&path, uid), false),
        };
        let Ok(directory) = opened else {
            // An ineligible directory may still contain an authoritative
            // earlier command. Check only the directory entry, without
            // opening it or its payload. An unreadable result is uncertain.
            match fs::symlink_metadata(path.join("cys")) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                _ => return Err(Refusal::ConflictingEntry),
            }
        };
        let entry = classify(&directory, &request)?;
        let owner = directory
            .metadata()
            .map_err(|_| Refusal::UnqualifiedSearchPath)?
            .uid();
        let tier = candidate_tier(
            uid,
            owner,
            root_owned_protected,
            request.protected_authorized,
        );
        let shadowed = earlier_prior;
        earlier_prior |= matches!(&entry, Entry::ReplacePrior(_));
        if shadowed {
            continue;
        }
        if let Some(tier) = tier {
            let candidates = match tier {
                Tier::User => &mut user,
                Tier::Protected => &mut protected,
            };
            candidates.push(Plan {
                directory_path: path,
                directory,
                tier,
                entry,
            });
        }
    }
    user.into_iter()
        .chain(protected)
        .find(|candidate| supports_exclusive_rename(&candidate.directory))
        .ok_or(Refusal::NoEligibleDirectory)
}

pub(crate) fn candidate_tier(
    uid: libc::uid_t,
    owner: libc::uid_t,
    fixed_protected: bool,
    protected_authorized: bool,
) -> Option<Tier> {
    if uid != 0 && owner == uid {
        Some(Tier::User)
    } else if owner == 0 && fixed_protected && protected_authorized {
        Some(Tier::Protected)
    } else {
        None
    }
}

fn absolute_clean(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && !path
            .as_os_str()
            .as_bytes()
            .split(|&byte| byte == b'/')
            .skip(1)
            .any(|part| part.is_empty() || part == b"." || part == b".." || part.contains(&0))
}

fn open_directory(path: &Path, uid: libc::uid_t) -> io::Result<File> {
    let mut directory = open_at(libc::AT_FDCWD, c"/", DIR_FLAGS)?;
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    check_directory(&directory, uid)?;
    for part in parts {
        let Component::Normal(part) = part else {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        };
        let name = CString::new(part.as_bytes())?;
        directory = open_at(directory.as_raw_fd(), &name, DIR_FLAGS)?;
        check_directory(&directory, uid)?;
    }
    Ok(directory)
}

fn open_at(parent: libc::c_int, name: &std::ffi::CStr, flags: libc::c_int) -> io::Result<File> {
    let fd = unsafe { libc::openat(parent, name.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn check_directory(directory: &File, uid: libc::uid_t) -> io::Result<()> {
    let metadata = directory.metadata()?;
    if (metadata.uid() == 0 || metadata.uid() == uid)
        && metadata.mode() & 0o022 == 0
        && has_safe_acl(directory)
    {
        return Ok(());
    }
    Err(io::Error::from(io::ErrorKind::PermissionDenied))
}

fn stat_at(parent: &File, name: &std::ffi::CStr) -> io::Result<libc::stat> {
    let mut stat = MaybeUninit::uninit();
    let rc = unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { stat.assume_init() })
}

fn classify(directory: &File, request: &Request<'_>) -> Result<Entry, Refusal> {
    let initial = match stat_at(directory, c"cys") {
        Ok(stat) if stat.st_mode & libc::S_IFMT == libc::S_IFLNK => stat,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Entry::Vacant),
        _ => return Err(Refusal::ConflictingEntry),
    };

    let mut bytes = vec![0_u8; libc::PATH_MAX as usize + 1];
    let count = unsafe {
        libc::readlinkat(
            directory.as_raw_fd(),
            c"cys".as_ptr(),
            bytes.as_mut_ptr().cast(),
            bytes.len(),
        )
    };
    if count <= 0 || count as usize == bytes.len() {
        return Err(Refusal::ConflictingEntry);
    }
    bytes.truncate(count as usize);
    let current = stat_at(directory, c"cys").map_err(|_| Refusal::ConflictingEntry)?;
    if (initial.st_dev, initial.st_ino, initial.st_mode)
        != (current.st_dev, current.st_ino, current.st_mode)
    {
        return Err(Refusal::ConflictingEntry);
    }

    let target = PathBuf::from(OsString::from_vec(bytes));
    if !absolute_clean(&target) {
        return Err(Refusal::ConflictingEntry);
    }
    if target == request.executable.path {
        return Ok(Entry::AdoptExisting);
    }
    if request
        .prior_installer_targets
        .iter()
        .any(|known| known.as_os_str() == target.as_os_str())
    {
        return Ok(Entry::ReplacePrior(target));
    }
    Err(Refusal::ConflictingEntry)
}

#[cfg(target_os = "macos")]
fn has_safe_acl(file: &File) -> bool {
    use libc::{c_int, c_uint, c_void};
    use std::ptr::null_mut;

    unsafe extern "C" {
        fn acl_get_fd_np(fd: c_int, acl_type: c_uint) -> *mut c_void;
        fn acl_get_entry(acl: *mut c_void, index: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag: *mut c_uint) -> c_int;
        fn acl_free(acl: *mut c_void) -> c_int;
    }

    // Values from Darwin sys/acl.h for descriptor ACLs.
    const EXTENDED: c_uint = 0x100;
    const DENY: c_uint = 2;
    const FIRST: c_int = 0;
    const NEXT: c_int = -1;
    const LAST: c_int = -2;

    let acl = unsafe { acl_get_fd_np(file.as_raw_fd(), EXTENDED) };
    if acl.is_null() {
        return io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT);
    }

    let permitted = (|| {
        let mut entry = null_mut();
        let mut last = null_mut();
        // Prove the list has an entry before asking for its last member.
        // Reset the iterator after LAST. An unexpected API failure refuses.
        if unsafe { acl_get_entry(acl, FIRST, &mut entry) } != 0
            || unsafe { acl_get_entry(acl, LAST, &mut last) } != 0
            || unsafe { acl_get_entry(acl, FIRST, &mut entry) } != 0
        {
            return false;
        }
        loop {
            let mut tag = 0;
            if unsafe { acl_get_tag_type(entry, &mut tag) } != 0 || tag != DENY {
                return false;
            }
            if entry == last {
                return true;
            }
            if unsafe { acl_get_entry(acl, NEXT, &mut entry) } != 0 {
                return false;
            }
        }
    })();
    unsafe { acl_free(acl) };
    permitted
}

#[cfg(target_os = "linux")]
fn has_safe_acl(file: &File) -> bool {
    [c"system.posix_acl_access", c"system.posix_acl_default"]
        .iter()
        .all(|name| {
            let result = unsafe {
                libc::fgetxattr(file.as_raw_fd(), name.as_ptr(), std::ptr::null_mut(), 0)
            };
            result < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENODATA)
        })
}
