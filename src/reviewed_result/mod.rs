#![forbid(unsafe_code)]
mod files;
mod sha256;

use files::Failure;
use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
enum Refusal {
    Reference,
    Path,
    Record,
}

#[derive(Debug)]
struct Request<'a> {
    task: &'a str,
    version: &'a str,
    digest: Option<&'a str>,
}

fn valid_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn request(args: &[String]) -> Result<Request<'_>, Refusal> {
    let (task, version, digest) = match args {
        [op, task, version] if op == "--reviewed-result" => (task.as_str(), version.as_str(), None),
        [op, link] if op == "--resolve-reviewed" => {
            let reference = link
                .strip_prefix("javis-reviewed:")
                .ok_or(Refusal::Reference)?;
            let (task, rest) = reference.split_once('/').ok_or(Refusal::Reference)?;
            let (version, digest) = rest.split_once('/').ok_or(Refusal::Reference)?;
            (task, version, Some(digest))
        }
        _ => return Err(Refusal::Reference),
    };
    if task.len() > 64
        || !task.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !task
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || !matches!(version.as_bytes().first(), Some(b'1'..=b'9'))
        || version.parse::<u32>().is_err()
        || digest.is_some_and(|s| !valid_digest(s))
    {
        return Err(Refusal::Reference);
    }
    Ok(Request {
        task,
        version,
        digest,
    })
}

fn media_token(s: &str) -> bool {
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    s.bytes().next().is_some_and(alnum) && s.bytes().all(|b| alnum(b) || b".+_-".contains(&b))
}

#[derive(Debug)]
struct Record<'a> {
    path: &'a str,
    media: &'a str,
    reviewed: &'a str,
}

fn parse<'a>(line: &'a str, req: &Request) -> Result<Record<'a>, Refusal> {
    let line = line.strip_suffix('\n').ok_or(Refusal::Record)?;
    let mut fields = line.split('\t');
    let [Some("reviewed-v1"), Some(task), Some(version), Some(path), Some(media), Some(reviewed)] =
        std::array::from_fn(|_| fields.next())
    else {
        return Err(Refusal::Record);
    };
    if fields.next().is_some()
        || line.contains('\n')
        || task != req.task
        || version != req.version
        || path.is_empty()
        || !media
            .split_once('/')
            .is_some_and(|(a, b)| media_token(a) && media_token(b))
        || !valid_digest(reviewed)
        || req.digest.is_some_and(|d| d != reviewed)
    {
        return Err(Refusal::Record);
    }
    // Only after structural validation and identity binding do path rules apply.
    if path.contains('\\')
        || path.chars().any(char::is_control)
        || matches!(path.as_bytes(), [c, b':', ..] if c.is_ascii_alphabetic())
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(Refusal::Path);
    }
    Ok(Record {
        path,
        media,
        reviewed,
    })
}

fn render(root: &Path, req: Request) -> Result<(u8, String), Refusal> {
    files::pack_root(root).map_err(|e| match e {
        Failure::Unsafe => Refusal::Path,
        _ => Refusal::Reference,
    })?;
    let Request { task, version, .. } = req;
    let location = root
        .join("round/reviewed-results")
        .join(task)
        .join(format!("{version}.tsv"));
    let text = files::record(&location).map_err(|e| match e {
        Failure::Unsafe => Refusal::Path,
        _ => Refusal::Record,
    })?;
    let Record {
        path,
        media,
        reviewed,
    } = parse(&text, &req)?;
    let mut link = String::from("-");
    let (state, code, current, message) = match files::current(&root.join(path)) {
        Ok(hash) if hash == reviewed => {
            link = format!("javis-reviewed:{task}/{version}/{reviewed}");
            ("MATCH", 0, hash, "Reviewed file matches.")
        }
        Ok(hash) => ("CHANGED", 10, hash, "File changed since review."),
        Err(Failure::Missing) => ("MISSING", 11, "-".into(), "Reviewed file is missing."),
        Err(Failure::Unreadable) => (
            "UNREADABLE",
            12,
            "-".into(),
            "Reviewed file cannot be read.",
        ),
        Err(Failure::Unsafe) => return Err(Refusal::Path),
    };
    Ok((code, format!("{state}\t{task}\t{version}\t{path}\t{media}\t{reviewed}\t{current}\t{link}\t{message}\n")))
}

fn run(args: Vec<OsString>) -> Result<(u8, String), Refusal> {
    let args = args
        .into_iter()
        .map(|s| s.into_string().map_err(|_| Refusal::Reference))
        .collect::<Result<Vec<_>, _>>()?;
    let req = request(&args)?;
    let root = env::var_os("CYS_PACK_DIR").ok_or(Refusal::Reference)?;
    render(&PathBuf::from(root), req)
}

/// The reader's entry (A4264 W2): `args` are the arguments after `cys reviewed-result`. Writes the one row to stdout,
/// flushed (the caller ends with `std::process::exit`, which flushes nothing), or the one `REFUSED` line to stderr, and
/// returns the exit code: the crate binary's `main`, with its arguments passed in instead of read after argv[0].
pub fn main(args: Vec<OsString>) -> u8 {
    match run(args) {
        Ok((code, row)) => match io::stdout()
            .write_all(row.as_bytes())
            .and_then(|()| io::stdout().flush())
        {
            Ok(()) => code,
            Err(_) => 1,
        },
        Err(reason) => {
            let message = match reason {
                Refusal::Reference => "Invalid review reference.",
                Refusal::Path => "Unsafe result path.",
                Refusal::Record => "Invalid review record.",
            };
            let _ = writeln!(io::stderr(), "REFUSED\t{message}");
            64
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ancestors;
