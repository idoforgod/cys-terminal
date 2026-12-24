//! File access for the macOS pilot. Reject symlinks during lookup itself.
#[cfg(not(target_os = "macos"))]
compile_error!("This pilot requires macOS O_NOFOLLOW_ANY");

use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, BufReader, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::sha256;

// Darwin sys/fcntl.h and sys/errno.h.
const O_NOFOLLOW_ANY: i32 = 0x20000000;
const O_NONBLOCK: i32 = 4;
const O_DIRECTORY: i32 = 0x00100000;
const O_SEARCH: i32 = 0x40000000 | O_DIRECTORY;
const ELOOP: i32 = 62;

#[derive(Debug, PartialEq)]
pub enum Failure {
    Unsafe,
    Missing,
    Unreadable,
}

fn open(path: &Path, flags: i32) -> Result<File, Failure> {
    // Darwin may resolve a resource fork through a regular file. Require each
    // literal prefix to be a searchable directory, even on revalidation.
    let mut prefix = std::path::PathBuf::new();
    if let Some(parent) = path.parent() {
        for component in parent.components() {
            prefix.push(component);
            open_no_links(&prefix, O_SEARCH)?;
        }
    }
    open_no_links(path, flags)
}

fn open_no_links(path: &Path, flags: i32) -> Result<File, Failure> {
    OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW_ANY | O_NONBLOCK | flags)
        .open(path)
        .map_err(|e| match e.raw_os_error() {
            Some(ELOOP) => Failure::Unsafe,
            _ if e.kind() == io::ErrorKind::NotFound => Failure::Missing,
            _ => Failure::Unreadable,
        })
}

pub fn pack_root(path: &Path) -> Result<(), Failure> {
    if !path.is_absolute() {
        return Err(Failure::Unreadable);
    }
    open(path, O_SEARCH).map(drop)
}

fn unchanged(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}

fn stable(
    path: &Path,
    read: impl FnOnce(&File, u64) -> io::Result<String>,
) -> Result<String, Failure> {
    let file = open(path, 0)?;
    let before = file.metadata().map_err(|_| Failure::Unreadable)?;
    if !before.is_file() {
        return Err(Failure::Unreadable);
    }
    let value = read(&file, before.len()).map_err(|_| Failure::Unreadable)?;
    let after = file.metadata().map_err(|_| Failure::Unreadable)?;
    // The data came from one descriptor. Check that the name still denotes it,
    // even if a parent directory was replaced during the read.
    let named = open(path, 0)
        .map_err(|_| Failure::Unreadable)?
        .metadata()
        .map_err(|_| Failure::Unreadable)?;
    if !unchanged(&before, &after) || !unchanged(&before, &named) {
        return Err(Failure::Unreadable);
    }
    Ok(value)
}

pub fn record(path: &Path) -> Result<String, Failure> {
    stable(path, |file, len| {
        let mut text = String::new();
        let read = file.take(len.saturating_add(1)).read_to_string(&mut text)?;
        if read as u64 != len {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(text)
    })
}

pub fn current(path: &Path) -> Result<String, Failure> {
    stable(path, |file, len| sha256::digest(BufReader::new(file), len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    #[test]
    fn refuses_fifo_and_detects_replacement_during_read() {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("stable-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let pipe = dir.join("pipe");
        assert!(Command::new("/usr/bin/mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        assert_eq!(current(&pipe), Err(Failure::Unreadable));
        assert_eq!(record(&pipe), Err(Failure::Unreadable));
        let path = dir.join("file");
        fs::write(&path, b"abc").unwrap();
        let result = stable(&path, |file, len| {
            let digest = sha256::digest(file, len)?;
            fs::rename(&path, dir.join("prior"))?;
            fs::write(&path, b"xyz")?;
            Ok(digest)
        });
        assert_eq!(result, Err(Failure::Unreadable));
        fs::remove_dir_all(dir).unwrap();
    }
}
