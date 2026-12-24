//! 0.15.6, CEO A5977 and A5978: what a shell script named on a command line sends outside, and `ssh` with a command for the other
//! computer. The guard (hooks/guard.sh) judges the words of a command; what stood inside `sh x.sh` was not seen.
//!
//! - Only COMMAND words count: not data, quotes, comments, case patterns or the text of a heredoc (what stands in its `$( )` runs, so it
//!   counts). `sh -n` is a syntax check.
//! - Outside = git push (and a changed remote), gh release / pr / gist / repo, scp, sftp, rsync to another computer, npm / pnpm / yarn /
//!   cargo publish, twine upload, an upload by curl or wget, ssh with a remote command. `--dry-run` passes. Typed as they are, the guard
//!   knows most of them itself; ssh, sftp and the publishing words are asked here too (CEO A6026, a closed list). Beside them: deleting or moving away a shared store, a whole project of ~/dev or a whole
//!   piece of work in ~/Desktop/cysjavis.
//! - `ssh` passes when every link of the remote command only reads, is on the exact list ([`link_reads`]) and writes nothing there (CEO A6010).
//! - The owner's signed yes binds a script to its path AND the sum of its bytes: changed after the yes = asked again. A yes for a host
//!   (`ssh <host>`) covers one job: everything sent to that host until its end time.
//! - A script that cannot be read (a path only the shell knows, over 256 KB, not there yet) runs; it is counted by name as `unread`.
//!
//! Limits, said in the release note: programs that send by themselves and Python scripts are not seen, nor is a script called by a
//! script. The rule closes the everyday way, it is no wall.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::refusing_checks::{count, SCRIPT_OUTSIDE};

const READ_CAP: u64 = 256 * 1024;
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];
/// Words in front of a command that are not the command.
const BEFORE: &[&str] = &[
    "then", "do", "else", "elif", "if", "while", "until", "!", "{", "time", "exec", "command", "nohup", "env", "sudo", "nice", "timeout", "caffeinate", "xargs", "builtin",
];

/// One command of a shell text: the line it starts on, its words without their quotes, and whether something is fed into it.
#[derive(Debug, Default)]
struct Cmd {
    line: usize,
    fed: bool,
    words: Vec<String>,
}

/// The place of the `)` that closes the bracket opened just before `i`; the end of the text when there is none.
fn closing(c: &[char], mut i: usize) -> usize {
    let (mut depth, mut quote) = (1, None);
    while i < c.len() {
        match (quote, c[i]) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (Some('\''), _) => {}
            (_, '\\') => i += 1,
            (Some(_), _) => {}
            (None, q @ ('\'' | '"')) => quote = Some(q),
            (None, '(') => depth += 1,
            (None, ')') => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    c.len()
}

struct Cutter {
    out: Vec<Cmd>,
    cmd: Cmd,
    word: Option<String>,
    target: bool,
    /// open `case` commands, and whether a pattern of the innermost one is being read: its words are no command
    cases: usize,
    pattern: bool,
}

impl Cutter {
    fn push(&mut self, ch: char) {
        self.word.get_or_insert_with(String::new).push(ch);
    }
    fn end_word(&mut self) {
        if let Some(w) = self.word.take() {
            // the target of a redirection is no word of the command
            if !std::mem::take(&mut self.target) {
                self.cmd.words.push(w);
            }
            let words = &self.cmd.words;
            let at = words.iter().take_while(|w| BEFORE.contains(&w.as_str())).count();
            if self.cases > 0 && words[at..] == ["esac"] {
                (self.cases, self.pattern) = (self.cases - 1, false);
            } else if words.len() == at + 3 && words[at] == "case" && words[at + 2] == "in" {
                (self.cases, self.pattern) = (self.cases + 1, true);
                self.cmd.words.clear();
            }
        }
    }
    fn end_cmd(&mut self, line: usize, fed: bool) {
        self.end_word();
        self.target = false;
        let done = std::mem::replace(&mut self.cmd, Cmd { line, fed, words: Vec::new() });
        if !done.words.is_empty() && !self.pattern {
            self.out.push(done);
        }
    }
    /// Text the shell fills in, up to `stop` or to its end: a word in double quotes or the body of a heredoc. Only `$( )` and back quotes run.
    fn filled(&mut self, c: &[char], mut i: usize, stop: Option<char>, line: usize) -> usize {
        let at = |i: usize| c.get(i).copied().unwrap_or('\0');
        let start = i;
        while i < c.len() && Some(c[i]) != stop {
            let here = line + c[start..i].iter().filter(|x| **x == '\n').count();
            if c[i] == '\\' && matches!(at(i + 1), '"' | '\\' | '$' | '`' | '\n') {
                if at(i + 1) != '\n' {
                    self.push(at(i + 1));
                }
                i += 2;
            } else if c[i] == '$' && at(i + 1) == '(' && at(i + 2) != '(' {
                let end = closing(c, i + 2);
                self.inner(&c[i + 2..end], here);
                i = end + 1;
            } else if c[i] == '`' {
                let end = (i + 1..c.len()).find(|j| c[*j] == '`').unwrap_or(c.len());
                self.inner(&c[i + 1..end], here);
                i = end + 1;
            } else {
                self.push(c[i]);
                i += 1;
            }
        }
        i.min(c.len())
    }
    /// `$( )`, `<( )` or back quotes: the commands inside are commands of the text; the word outside keeps a `$`.
    fn inner(&mut self, inside: &[char], line: usize) {
        self.out.extend(commands(&inside.iter().collect::<String>(), line));
        self.push('$');
    }
}

/// The commands of a shell text, cut at `;` `&` `|` brackets and line ends outside quotes.
fn commands(text: &str, first: usize) -> Vec<Cmd> {
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let lines = |a: usize, b: usize| c[a.min(c.len())..b.min(c.len())].iter().filter(|x| **x == '\n').count();
    let (mut i, mut line) = (0, first);
    let mut k = Cutter { out: Vec::new(), cmd: Cmd { line, ..Cmd::default() }, word: None, target: false, cases: 0, pattern: false };
    let mut bodies: Vec<(String, bool)> = Vec::new(); // heredocs whose bodies start at the next line: the end word, and whether `$( )` runs in it
    while i < c.len() {
        match at(i) {
            '\\' => {
                match at(i + 1) {
                    '\n' => line += 1,
                    '\0' => {}
                    n => k.push(n),
                }
                i += 2;
            }
            '\'' => {
                let end = (i + 1..c.len()).find(|j| c[*j] == '\'').unwrap_or(c.len());
                k.word.get_or_insert_with(String::new).extend(&c[(i + 1).min(end)..end]);
                line += lines(i, end);
                i = end + 1;
            }
            '"' => {
                k.word.get_or_insert_with(String::new);
                let end = k.filled(&c, i + 1, Some('"'), line);
                line += lines(i, end);
                i = end + 1;
            }
            '$' if at(i + 1) == '(' && at(i + 2) == '(' => {
                let end = closing(&c, i + 2); // arithmetic: no command
                line += lines(i, end);
                k.push('0');
                i = end + 1;
            }
            '$' | '<' | '>' if at(i + 1) == '(' => {
                let end = closing(&c, i + 2);
                k.inner(&c[i + 2..end], line);
                line += lines(i, end);
                i = end + 1;
            }
            '`' => {
                let end = (i + 1..c.len()).find(|j| c[*j] == '`').unwrap_or(c.len());
                k.inner(&c[i + 1..end], line);
                line += lines(i, end);
                i = end + 1;
            }
            '#' if k.word.is_none() => i = (i..c.len()).find(|j| c[*j] == '\n').unwrap_or(c.len()),
            '<' => {
                k.end_word();
                k.cmd.fed = true;
                if at(i + 1) == '<' && at(i + 2) != '<' {
                    i += if at(i + 2) == '-' { 3 } else { 2 };
                    while matches!(at(i), ' ' | '\t') {
                        i += 1;
                    }
                    let from = i;
                    while i < c.len() && !matches!(c[i], ' ' | '\t' | '\n' | ';' | '|' | '&' | ')' | '>' | '<') {
                        i += 1;
                    }
                    let end: String = c[from..i].iter().filter(|x| !matches!(x, '\'' | '"' | '\\' | '\r')).collect();
                    let filled = !c[from..i].iter().any(|x| matches!(x, '\'' | '"' | '\\'));
                    bodies.push((end, filled));
                } else {
                    i += if at(i + 1) == '<' { 3 } else { 1 };
                    k.target = true;
                }
            }
            '>' => {
                // `2>` : the number belongs to the redirection
                if k.word.as_ref().is_some_and(|w| w.chars().all(|x| x.is_ascii_digit())) {
                    k.word = None;
                }
                k.end_word();
                i += 1;
                while matches!(at(i), '>' | '&' | '|') {
                    i += 1;
                }
                k.target = true;
            }
            '&' if at(i + 1) == '>' => i += 1,
            '\n' => {
                i += 1;
                line += 1;
                for (end, filled) in std::mem::take(&mut bodies) {
                    let (from, start) = (i, line);
                    let mut to = i;
                    while i < c.len() {
                        let stop = (i..c.len()).find(|j| c[*j] == '\n').unwrap_or(c.len());
                        let body: String = c[i..stop].iter().collect();
                        i = (stop + 1).min(c.len());
                        line += 1;
                        if body.trim_end_matches('\r').trim_start_matches('\t') == end {
                            break;
                        }
                        to = i;
                    }
                    if filled {
                        // its text is data, no word of the command
                        let word = k.word.take();
                        k.filled(&c[from..to], 0, None, start);
                        k.word = word;
                    }
                }
                k.end_cmd(line, false);
            }
            sep @ (';' | '&' | '|' | '(' | ')') => {
                let fed = sep == '|' && at(i + 1) != '|' && (i == 0 || c[i - 1] != '|');
                k.end_cmd(line, fed);
                // the `)` behind a pattern starts its commands, `;;` the next pattern
                if sep == ')' {
                    k.pattern = false;
                } else if sep == ';' && k.cases > 0 && matches!(at(i + 1), ';' | '&') {
                    k.pattern = true;
                    i += 1;
                }
                i += 1;
            }
            ' ' | '\t' | '\r' => {
                k.end_word();
                i += 1;
            }
            x => {
                k.push(x);
                i += 1;
            }
        }
    }
    k.end_cmd(line, false);
    k.out
}

/// `$NAME` and `${NAME}` filled in from what the text itself set; an unknown name stays as written.
fn fill(word: &str, vars: &BTreeMap<String, String>) -> String {
    let (mut out, mut rest) = (String::new(), word);
    while let Some(p) = rest.find('$') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        let (name, used) = match after.strip_prefix('{') {
            Some(b) => b.find('}').map_or(("", 0), |e| (&b[..e], e + 2)),
            None => {
                let e = after.find(|x: char| !x.is_ascii_alphanumeric() && x != '_').unwrap_or(after.len());
                (&after[..e], e)
            }
        };
        match vars.get(name) {
            Some(v) => out.push_str(v),
            None => out.push_str(&rest[p..p + 1 + used]),
        }
        rest = &after[used..];
    }
    out + rest
}

fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let ok = !name.is_empty() && !name.starts_with(|x: char| x.is_ascii_digit()) && name.chars().all(|x| x.is_ascii_alphanumeric() || x == '_');
    ok.then_some((name, value))
}

/// The program and its arguments, after the words that only stand in front; assignments on the way are kept.
fn program(cmd: &Cmd, vars: &mut BTreeMap<String, String>) -> Option<(String, Vec<String>)> {
    let mut w = cmd.words.as_slice();
    loop {
        let head = w.first()?;
        if let Some((name, value)) = assignment(head) {
            let value = fill(value, vars);
            vars.insert(name.to_string(), value);
            w = &w[1..];
            continue;
        }
        let name = head.rsplit('/').next().unwrap_or(head);
        if !BEFORE.contains(&name) {
            break;
        }
        w = &w[1..];
        while let Some(flag) = w.first().filter(|x| x.starts_with('-') && name != "!") {
            let takes = match name {
                "nice" => flag == "-n",
                "timeout" => flag == "-k" || flag == "-s",
                "sudo" | "env" => flag == "-u",
                "xargs" => matches!(flag.as_str(), "-I" | "-n" | "-P" | "-L"),
                _ => false,
            };
            w = w.get(1 + usize::from(takes)..)?;
        }
        if name == "timeout" {
            w = w.get(1..)?;
        }
    }
    let args: Vec<String> = w[1..].iter().map(|x| fill(x, vars)).collect();
    if matches!(w[0].as_str(), "export" | "local" | "readonly" | "declare" | "typeset") {
        for (name, value) in args.iter().filter_map(|a| assignment(a)) {
            vars.insert(name.to_string(), value.to_string());
        }
    }
    Some((fill(&w[0], vars), args))
}

/// One thing a text does outside. `host` = the other computer when the whole act is one `ssh`.
#[derive(Debug, Clone, PartialEq)]
pub struct Act {
    pub line: usize,
    pub what: String,
    pub host: Option<String>,
}

/// The links of a remote command, each as its words; None when the text holds more than words, quotes, `;`, `&&`, `||`, `|` and an output to
/// `/dev/null`, `/dev/stderr` or `&1`. `$?` and `$HOME` are the only variables: any other may hold a command by the time it arrives there.
fn links(remote: &str) -> Option<Vec<Vec<String>>> {
    let c: Vec<char> = remote.chars().collect();
    if c.iter().any(|x| x.is_control()) {
        return None;
    }
    let starts = |i: usize, t: &str| t.chars().enumerate().all(|(k, x)| c.get(i + k) == Some(&x));
    let name = |i: usize| c.get(i).is_some_and(|x| x.is_ascii_alphanumeric() || *x == '_');
    let variable = |i: usize| ["$?", "$HOME"].into_iter().find(|v| starts(i, v) && (*v == "$?" || !name(i + v.len())));
    let (mut out, mut link, mut word, mut open, mut i) = (Vec::new(), Vec::new(), None::<String>, false, 0);
    while i < c.len() {
        match c[i] {
            '\'' => {
                let end = (i + 1..c.len()).find(|j| c[*j] == '\'')?;
                word.get_or_insert_with(String::new).extend(&c[i + 1..end]);
                i = end + 1;
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                i += 1;
                while *c.get(i)? != '"' {
                    let step = match c[i] {
                        '$' => variable(i)?.len(),
                        '`' | '\\' => return None,
                        _ => 1,
                    };
                    w.extend(&c[i..i + step]);
                    i += step;
                }
                i += 1;
            }
            '$' => {
                let v = variable(i)?;
                word.get_or_insert_with(String::new).push_str(v);
                i += v.len();
            }
            ' ' => {
                link.extend(word.take());
                i += 1;
            }
            '>' => {
                // `2>` : the number belongs to the redirection
                link.extend(word.take().filter(|w| w != "1" && w != "2"));
                i += 1;
                while c.get(i) == Some(&' ') {
                    i += 1;
                }
                let to = ["/dev/null", "/dev/stderr", "&1", "&2"].into_iter().find(|t| starts(i, t))?;
                i += to.len();
                if c.get(i).is_some_and(|x| !matches!(x, ' ' | ';' | '|' | '&')) {
                    return None;
                }
            }
            ';' | '&' | '|' => {
                let two = c.get(i + 1) == Some(&c[i]);
                link.extend(word.take());
                if link.is_empty() || (c[i] == '&' && !two) || (c[i] == ';' && two) {
                    return None;
                }
                open = c[i] != ';';
                out.push(std::mem::take(&mut link));
                i += if two { 2 } else { 1 };
                continue;
            }
            '{' if word.is_none() && starts(i, "{} ") => {
                link.push("{}".to_string());
                i += 2;
            }
            x if x.is_ascii_alphanumeric() || "_./:=@%+,~*?-!".contains(x) => {
                word.get_or_insert_with(String::new).push(x);
                i += 1;
            }
            _ => return None,
        }
    }
    link.extend(word);
    if !link.is_empty() {
        out.push(link);
    } else if open {
        return None;
    }
    Some(out)
}

/// The exact list: does this one command only read, with options that neither write nor run anything?
fn link_reads(link: &[String]) -> bool {
    let Some((prog, args)) = link.split_first() else { return false };
    let flags = |known: &str| args.iter().filter_map(|a| a.strip_prefix('-')).all(|f| f.chars().all(|x| x.is_ascii_digit() || known.contains(x)));
    match prog.as_str() {
        "ls" | "cat" | "sha256sum" | "pwd" | "echo" => true,
        "cd" => args.len() < 2,
        "head" | "wc" => flags("nclwmq"),
        "grep" => flags("abceEFGhHilLmnoPqrsvwxABC"),
        "diff" => flags("abBiNqrsuUw"),
        "sort" => flags("bdfghikMnrRsuVz.,"),
        "find" => {
            const ASKS: &[&str] = &["-type", "-name", "-iname", "-path", "-maxdepth", "-mindepth", "-size", "-mtime", "-mmin", "-newer", "-not", "-print"];
            let sum = args.iter().position(|a| a == "-exec");
            let (tests, rest) = args.split_at(sum.unwrap_or(args.len()));
            (rest.is_empty() || rest == ["-exec", "sha256sum", "{}", "+"])
                && tests.iter().filter(|a| a.starts_with('-')).all(|a| ASKS.contains(&a.as_str()) || a[1..].starts_with(|x: char| x.is_ascii_digit()))
        }
        "curl" => {
            let page = |a: &str| a.starts_with("http://") || a.starts_with("https://");
            let flag = |a: &str| matches!(a, "--head" | "--silent" | "--fail") || a.strip_prefix('-').is_some_and(|f| !f.is_empty() && f.chars().all(|x| "sSfIL".contains(x)));
            args.iter().any(|a| page(a)) && args.iter().all(|a| page(a) || flag(a))
        }
        _ => false,
    }
}

/// May this remote command pass without a question? Only when every link of it reads.
fn reads_only(remote: &str) -> bool {
    links(remote).is_some_and(|l| !l.is_empty() && l.iter().all(|x| link_reads(x)))
}

/// The host of an `ssh` call that runs something there, else None (no host, a tunnel, a question to the local program, a reading one).
fn ssh(args: &[String], fed: bool) -> Option<String> {
    const VALUE: &str = "BbcDEeFIiJLlmOopQRSWwP";
    const QUIET: &[&str] = &["batchmode", "connecttimeout", "stricthostkeychecking", "serveraliveinterval", "serveralivecountmax", "loglevel", "controlmaster", "controlpath", "controlpersist", "identitiesonly"];
    let (mut host, mut remote, mut odd, mut own, mut i) = (None, Vec::new(), false, false, 0);
    while let Some(a) = args.get(i) {
        i += 1;
        if !remote.is_empty() {
            remote.push(a.as_str());
        } else if let Some(flags) = a.strip_prefix('-').filter(|f| !f.is_empty()) {
            for (p, f) in flags.char_indices() {
                if matches!(f, 'V' | 'G' | 'Q' | 'O') {
                    return None;
                }
                if VALUE.contains(f) {
                    let rest = &flags[p + f.len_utf8()..];
                    let value = if rest.is_empty() {
                        i += 1;
                        args.get(i - 1).map_or("", String::as_str)
                    } else {
                        rest
                    };
                    // `own`: an option that may run something here by itself; `odd`: one that opens a way
                    let key = value.split(['=', ' ']).next().unwrap_or("").to_ascii_lowercase();
                    own |= f == 'F' || (f == 'o' && !QUIET.contains(&key.as_str()));
                    odd |= matches!(f, 'D' | 'L' | 'R' | 'W' | 'w');
                    break;
                }
            }
        } else if host.is_none() {
            host = Some(a.clone());
        } else {
            remote.push(a.as_str());
        }
    }
    let host = host?;
    let runs = own || if remote.is_empty() { fed } else { odd || !reads_only(&remote.join(" ")) };
    runs.then_some(host)
}

/// The computer an `sftp` goes to, in the words of `ssh`: one yes covers the job with both.
fn sftp_host(args: &[String]) -> Option<String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.strip_prefix('-') {
            // the first flag that takes a value ends the cluster; its value is the rest of the word or the next word
            Some(f) => {
                if f.find(|x| "BbcDFiJloPRSsX".contains(x)).is_some_and(|p| p + 1 == f.len()) {
                    it.next();
                }
            }
            None => return a.strip_prefix("sftp://").unwrap_or(a).split([':', '/']).next().map(str::to_string),
        }
    }
    None
}

/// `name:place` of another computer; a web address and `a:-b` are none.
fn remote_place(word: &str) -> bool {
    word.starts_with("rsync://")
        || word.split_once(':').is_some_and(|(name, place)| {
            let computer = name.rsplit('@').next().unwrap_or(name);
            !computer.is_empty() && !name.contains('/') && computer.chars().all(|x| x.is_ascii_alphanumeric() || "._-$".contains(x)) && !place.starts_with(['-', '=']) && !place.starts_with("//")
        })
}

/// A shared store of the home folder, a whole project of ~/dev, or a whole piece of the user's work: a folder in ~/Desktop/cysjavis (a
/// single file there is none, so the disk is asked).
fn store(word: &str, home: &str) -> bool {
    let word = word.strip_prefix('~').map_or(word.to_string(), |r| format!("{home}{r}"));
    let Some(rest) = word.strip_prefix(home).and_then(|r| r.strip_prefix('/')) else { return false };
    let rest = rest.trim_end_matches('/');
    let work = rest.to_ascii_lowercase();
    matches!(rest, ".cache" | ".cargo" | ".rustup" | ".npm" | ".codex" | "dev")
        || rest.strip_prefix("dev/").is_some_and(|p| !p.is_empty() && !p.contains('/'))
        || work == "desktop/cysjavis"
        || work.strip_prefix("desktop/cysjavis/").is_some_and(|p| !p.is_empty() && !p.contains('/') && Path::new(&word).is_dir())
}

fn upload(prog: &str, args: &[String]) -> bool {
    let verb = |a: &str| matches!(a.to_ascii_uppercase().as_str(), "POST" | "PUT" | "DELETE" | "PATCH");
    // a cluster of short curl flags ends at the first one that takes a value: `-sSd{}`, `-Ffile=@a`
    let short = |wanted: &str| {
        prog == "curl"
            && args.iter().filter(|a| !a.starts_with("--")).filter_map(|a| a.strip_prefix('-')).any(|f| {
                let end = f.find(|x| "AbcCdDeEFhHKmoPQrtTuUwxXyYz".contains(x)).map_or(f.len(), |n| n + 1);
                f[..end].contains(|x| wanted.contains(x))
            })
    };
    let long = |a: &String| {
        let (name, value) = a.split_once('=').unwrap_or((a, ""));
        matches!(name, "--upload-file" | "--form" | "--json") || name.starts_with("--data") || name.starts_with("--post-") || name.starts_with("--body-") || (matches!(name, "--request" | "--method") && verb(value))
    };
    let sends = short("dFT") || args.iter().any(|a| long(a) || verb(a) || a.strip_prefix("-X").is_some_and(verb));
    let reads = prog == "curl" && (short("GI") || args.iter().any(|a| a == "--get" || a == "--head"));
    // this computer: the address itself, not a header or a name in front of `@`
    let own = |a: &String| {
        let a = a.split_once("://").map_or(a.as_str(), |x| x.1);
        !a.contains('@') && ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| a.strip_prefix(h).is_some_and(|r| r.is_empty() || r.starts_with([':', '/', '?'])))
    };
    let mut addresses = args.iter().filter(|a| a.contains("://")).peekable();
    let here = if addresses.peek().is_some() { addresses.all(own) } else { args.iter().any(own) };
    sends && !reads && !here
}

/// What one command does outside, in words for the refusal.
fn act(prog: &str, args: &[String], cmd: &Cmd, home: &str) -> Option<Act> {
    let prog = prog.rsplit('/').next().unwrap_or(prog);
    let found = |what: String, host: Option<String>| Some(Act { line: cmd.line, what, host });
    if prog == "ssh" {
        return ssh(args, cmd.fed).and_then(|h| found(format!("ssh {h}"), Some(h)));
    }
    if args.iter().any(|a| a == "--dry-run" || (prog == "cargo" && a == "-n")) {
        return None;
    }
    if prog == "sftp" {
        return found("sftp".to_string(), sftp_host(args));
    }
    if prog.starts_with("python") && args.len() > 2 && args[0] == "-m" && args[1] == "twine" {
        return act("twine", &args[2..], cmd, home);
    }
    let mut plain: Vec<&str> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-C" | "-c" if prog == "git" => drop(it.next()),
            "-R" | "--repo" if prog == "gh" => drop(it.next()),
            "-C" | "-F" | "-w" | "--cwd" | "--dir" | "--filter" | "--prefix" | "--workspace" if matches!(prog, "npm" | "pnpm" | "yarn") => drop(it.next()),
            a if prog == "cargo" && a.starts_with('+') => {}
            a if a.starts_with('-') => {}
            a => plain.push(a),
        }
    }
    let two = (plain.first().copied().unwrap_or(""), plain.get(1).copied().unwrap_or(""));
    let deep = args.iter().any(|a| !a.starts_with("--") && a.starts_with('-') && a.contains(['r', 'R']));
    let what = match (prog, two) {
        ("git", ("push", _)) => "git push".to_string(),
        ("git", ("remote", "set-url" | "add")) => format!("git remote {}", two.1),
        ("gh", ("release", "create" | "upload" | "edit" | "delete") | ("pr", "create" | "merge")) => format!("gh {} {}", two.0, two.1),
        ("scp", _) if plain.iter().any(|a| remote_place(a)) => "scp".to_string(),
        ("rsync", _) if plain.iter().any(|a| remote_place(a) || a.contains("::")) => "rsync".to_string(),
        ("npm" | "pnpm" | "yarn" | "cargo", ("publish", _)) | ("yarn", ("npm", "publish")) => format!("{prog} publish"),
        ("twine", ("upload", _)) => "twine upload".to_string(),
        ("gh", ("gist" | "repo", "create")) => format!("gh {} create", two.0),
        ("curl" | "wget", _) if upload(prog, args) => format!("{prog} (upload)"),
        ("rm", _) if deep && plain.iter().any(|a| store(a, home)) => "rm -r (공용 저장소 또는 프로젝트 폴더 전체)".to_string(),
        ("mv", _) if plain.split_last().is_some_and(|(_, from)| from.iter().any(|a| store(a, home))) => "mv (공용 저장소 또는 프로젝트 폴더 전체)".to_string(),
        ("uv" | "npm", ("cache", _)) if args.iter().any(|a| a == "--force") => format!("{prog} cache --force"),
        _ => return None,
    };
    found(what, None)
}

/// Everything a shell text does outside, in its order.
pub fn outside(text: &str, home: &str) -> Vec<Act> {
    let mut vars = BTreeMap::from([("HOME".to_string(), home.to_string())]);
    commands(text, 1).iter().filter_map(|cmd| program(cmd, &mut vars).and_then(|(prog, args)| act(&prog, &args, cmd, home))).collect()
}

/// A shell text a command line runs.
enum Runs {
    /// the words behind `sh -c`
    Words(String),
    File(String),
}

fn runs(prog: &str, args: &[String]) -> Option<Runs> {
    let name = prog.rsplit('/').next().unwrap_or(prog);
    if matches!(name, "source" | ".") {
        return args.first().map(|p| Runs::File(p.clone()));
    }
    if !SHELLS.contains(&name) {
        let shell_file = prog.contains('/') && [".sh", ".bash", ".zsh", ".command"].iter().any(|e| prog.ends_with(e));
        return shell_file.then(|| Runs::File(prog.to_string()));
    }
    let mut i = 0;
    let mut words = false;
    while let Some(a) = args.get(i) {
        i += 1;
        match a.strip_prefix(['-', '+']) {
            Some(f) if a.starts_with("--") => {
                if matches!(f, "-rcfile" | "-init-file") {
                    i += 1;
                }
            }
            Some(f) if !f.is_empty() => {
                if a.starts_with('-') && f.contains('n') {
                    return None; // a syntax check runs nothing
                }
                words |= a.starts_with('-') && f.contains('c');
                if f.ends_with(['o', 'O']) {
                    i += 1;
                }
            }
            _ if words => return Some(Runs::Words(a.clone())),
            _ => return Some(Runs::File(a.clone())),
        }
    }
    None
}

/// Reads the script, or says why not.
fn read(name: &str, dirs: &[PathBuf], home: &str) -> Result<(PathBuf, Vec<u8>), &'static str> {
    if name.contains('$') {
        return Err("a path only the shell knows");
    }
    let name = name.strip_prefix("~/").map_or(name.to_string(), |r| format!("{home}/{r}"));
    let path = dirs.iter().rev().map(|d| d.join(&name)).find(|p| p.is_file()).ok_or("not there")?;
    if std::fs::metadata(&path).map_err(|_| "unreadable")?.len() > READ_CAP {
        return Err("over 256 KB");
    }
    let bytes = std::fs::read(&path).map_err(|_| "unreadable")?;
    Ok((std::fs::canonicalize(&path).unwrap_or(path), bytes))
}

/// The words of the owner's yes for one script: its path and the sum of its bytes.
pub fn script_words(path: &Path, bytes: &[u8]) -> String {
    format!("script {} sha256 {}", path.display(), crate::pack::sha256_hex(bytes))
}

/// One word for the shell, as it is: a `$` in it must reach the record unfilled.
fn quoted(words: &str) -> String {
    format!("'{}'", words.replace('\'', r"'\''"))
}

fn ask(what: &str, acts: &[Act], words: &str, bound: &str) -> String {
    let named: Vec<String> = acts.iter().take(3).map(|a| format!("{}번째 줄 {}", a.line, a.what)).collect();
    format!(
        "{what} 은 이 컴퓨터 밖으로 보내거나 공용 폴더를 지우는 일이라 멈췄습니다 ({}). 이 일은 두고 다른 일을 계속하세요. 꼭 필요하면 부서장에게 한 줄로 알리고, 주인님이 허락하시면 부서장이 이 명령으로 적습니다(30분 동안 유효, {bound}): cys approval sign --prefix {} --ttl 1800 --cwd <이 자리의 폴더>",
        named.join(", "),
        quoted(words)
    )
}

/// The one question of the guard. `signed` = is there a yes with an end time for exactly these words?
pub fn judge(pack: &Path, home: &Path, cwd: &Path, role: &str, command: &str, signed: impl Fn(&str) -> bool) -> Result<(), String> {
    let home = home.to_string_lossy().into_owned();
    let mut vars = BTreeMap::from([("HOME".to_string(), home.clone())]);
    let mut dirs = vec![cwd.to_path_buf()];
    let note = |name: &str, outcome: &str, why: &str| drop(count(pack, SCRIPT_OUTSIDE, name, outcome, role, why));
    let host_yes = |acts: &[Act]| !acts.is_empty() && acts.iter().all(|a| a.host.as_ref().is_some_and(|h| signed(&format!("ssh {h}"))));
    for cmd in commands(command, 1) {
        let Some((prog, args)) = program(&cmd, &mut vars) else { continue };
        if matches!(prog.as_str(), "cd" | "pushd") {
            if let Some(to) = args.iter().find(|a| !a.starts_with('-')) {
                let to = to.strip_prefix('~').map_or(to.clone(), |r| format!("{home}{r}"));
                dirs.push(dirs[dirs.len() - 1].join(to));
            }
            continue;
        }
        let (name, acts, words, bound) = match runs(&prog, &args) {
            // a command typed as it is: guard.sh judges its words itself, all but ssh, sftp and these of CEO A6026
            None => match act(&prog, &args, &cmd, &home) {
                Some(a) if a.host.is_some() => {
                    let words = a.host.as_ref().map_or(String::new(), |h| format!("ssh {h}"));
                    (a.what.clone(), vec![a], words, "이 컴퓨터로 보내는 일 전부")
                }
                Some(a) if [" publish", "twine upload", "gist create", "repo create"].iter().any(|w| a.what.ends_with(w)) => (a.what.clone(), vec![a.clone()], a.what, "이 폴더의 이 명령 전부"),
                _ => continue,
            },
            Some(Runs::Words(text)) => {
                let acts = outside(&text, &home);
                let words = format!("script -c sha256 {}", crate::pack::sha256_hex(text.as_bytes()));
                (format!("{prog} -c"), acts, words, "이 글 그대로일 때만")
            }
            Some(Runs::File(file)) => match read(&file, &dirs, &home) {
                Err(why) => {
                    note(&file, "unread", why);
                    continue;
                }
                Ok((path, bytes)) => {
                    let acts = outside(&String::from_utf8_lossy(&bytes), &home);
                    (path.display().to_string(), acts, script_words(&path, &bytes), "스크립트를 고치면 다시 받습니다")
                }
            },
        };
        let Some(first) = acts.first() else { continue };
        if signed(&words) || host_yes(&acts) {
            note(&name, "allowed", &first.what);
            continue;
        }
        note(&name, "refused", &first.what);
        return Err(ask(&name, &acts, &words, bound));
    }
    Ok(())
}

#[cfg(test)]
#[path = "script_gate_tests.rs"]
mod tests;
