// Read raw ustar headers. Listing tools may silently consume AppleDouble files.
// Keep this reader dependency-free for the standalone release checks.
use std::collections::HashSet;
use std::io::{self, Read};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "expected a single unambiguous cys.app archive")
}

fn field(bytes: &[u8]) -> io::Result<&str> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    if bytes[end..].iter().any(|&b| b != 0) {
        return Err(invalid());
    }
    std::str::from_utf8(&bytes[..end]).map_err(|_| invalid())
}

fn octal(bytes: &[u8]) -> io::Result<u64> {
    let value = std::str::from_utf8(bytes).map_err(|_| invalid())?.trim_matches([' ', '\0']);
    u64::from_str_radix(value, 8).map_err(|_| invalid())
}

pub fn validate(mut input: impl Read) -> io::Result<usize> {
    let mut entries = HashSet::new();
    let mut directories = HashSet::new();
    let mut header = [0u8; 512];
    let mut payload = false;
    loop {
        input.read_exact(&mut header)?;
        if header == [0; 512] {
            input.read_exact(&mut header)?;
            if header != [0; 512] || !payload {
                return Err(invalid());
            }
            let mut tail = [0; 8192];
            loop {
                let n = input.read(&mut tail)?;
                if n == 0 { return Ok(entries.len()); }
                if tail[..n].iter().any(|&b| b != 0) { return Err(invalid()); }
            }
        }
        let expected = octal(&header[148..156])?;
        header[148..156].fill(b' ');
        if &header[257..263] != b"ustar\0" || header.iter().map(|&b| u64::from(b)).sum::<u64>() != expected {
            return Err(invalid());
        }
        let kind = header[156];
        let size = octal(&header[124..136])?;
        let prefix = field(&header[345..500])?;
        let leaf = field(&header[..100])?;
        let raw = if prefix.is_empty() { leaf.to_owned() } else { format!("{prefix}/{leaf}") };
        let path = if kind == b'5' { raw.strip_suffix('/').unwrap_or(&raw) } else { &raw };
        if path.split('/').any(|part| matches!(part, "" | "." | "..") || part.starts_with("._"))
            || path.contains('\\') || !entries.insert(path.to_owned()) {
            return Err(invalid());
        }
        // Require an explicit root and directory parents, never a symlink parent.
        if let Some((parent, _)) = path.rsplit_once('/') {
            if !directories.contains(parent) { return Err(invalid()); }
        } else if path != "cys.app" || kind != b'5' {
            return Err(invalid());
        }
        match kind {
            b'5' if size == 0 => { directories.insert(path.to_owned()); }
            b'2' if size == 0 => {
                let target = field(&header[157..257])?;
                if target.is_empty() || target.starts_with('/') || target.contains('\\') { return Err(invalid()); }
                let mut depth = path.split('/').count() - 2;
                for part in target.split('/') {
                    match part {
                        "" | "." => (),
                        ".." => depth = depth.checked_sub(1).ok_or_else(invalid)?,
                        _ => depth += 1,
                    }
                }
            }
            b'0' | 0 => {
                payload |= path == "cys.app/Contents/MacOS/cys" && size > 0;
                let padded = size.div_ceil(512) * 512;
                if io::copy(&mut input.by_ref().take(padded), &mut io::sink())? != padded {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
}
