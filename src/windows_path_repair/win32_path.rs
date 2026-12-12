use std::io;

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;
const DOT: u16 = b'.' as u16;
const QUESTION: u16 = b'?' as u16;
const VERBATIM: [u16; 4] = [BACKSLASH, BACKSLASH, QUESTION, BACKSLASH];

/// Convert a normalized absolute Win32 path to NUL-terminated extended form.
/// Preserve the original UTF-16 units, including unpaired surrogates.
pub(super) fn extended_win32_path(path: &[u16]) -> io::Result<Vec<u16>> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an absolute Win32 path",
        )
    };
    if path.contains(&0) {
        return Err(invalid());
    }
    if path.starts_with(&VERBATIM) && path.len() > VERBATIM.len() {
        return Ok(path.iter().copied().chain([0]).collect());
    }

    let separator = |unit| matches!(unit, BACKSLASH | SLASH);
    let (prefix, body) = match path {
        [drive, COLON, slash, ..]
            if u8::try_from(*drive).is_ok_and(|letter| letter.is_ascii_alphabetic())
                && separator(*slash) =>
        {
            (r"\\?\", path)
        }
        [first, second, body @ ..] if separator(*first) && separator(*second) => {
            let mut components = body.split(|unit| separator(*unit));
            let server = components.next().unwrap_or_default();
            let share = components.next().unwrap_or_default();
            if server.is_empty() || server == [QUESTION] || share.is_empty() {
                return Err(invalid());
            }
            (r"\\?\UNC\", body)
        }
        _ => return Err(invalid()),
    };
    // Verbatim paths bypass Win32 dot-segment normalization. The receipt
    // store accepts the normalized paths from the verified profile and names.
    if body
        .split(|unit| separator(*unit))
        .any(|part| part == [DOT] || part == [DOT, DOT])
    {
        return Err(invalid());
    }
    Ok(prefix
        .encode_utf16()
        .chain(
            body.iter()
                .map(|&unit| if unit == SLASH { BACKSLASH } else { unit }),
        )
        .chain([0])
        .collect())
}

#[cfg(test)]
#[path = "win32_path_tests.rs"]
mod tests;
