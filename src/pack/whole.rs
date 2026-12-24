//! The last step of every change to a pack (A6682, owner order 2026-12-21): no shipped file is missing or empty.
//! In an install it runs before the new version number is written, so a pack that is not whole never carries it and the
//! next start tries again. A lost file is a fault of the step before: the number is printed, and the tests of a plain
//! update demand 0.
//! The user works on while it runs. So it fills a place that is empty and takes nothing back: what stands there and cannot
//! be used is said, not replaced.
//! The rule files are checked before the first write as well. So a run that is stopped on the way leaves the old pack as it
//! was, or a pack in which a seat finds every rule file.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Items<'a> = [(&'a str, &'a str)];

/// The end of a name under which `Before::fill` moves an empty file aside. The rest of the name is that of a kept copy
/// (`<rel>.user.prev-<time>`), so every tool of the pack knows the file for what it is.
const ASIDE: &str = "-aside";

/// The shipped files this pack is meant to be without: tombstones of accepted repairs and the rule files that
/// `living_rules::wanted_absent` names. The installer's own checks ask here as well.
pub(super) fn absences(
    dir: &Path,
    items: &Items<'_>,
    scope: PackScope,
    sources: &UpdateSources,
) -> BTreeSet<String> {
    let mut absent = sources.authorised_absent();
    absent.extend(crate::living_rules::wanted_absent(dir, scope, items));
    absent
}

/// What the pack held before the work began.
pub(super) struct Before {
    dir: PathBuf,
    files: BTreeMap<String, (Vec<u8>, Option<u32>)>,
    manifest: BTreeMap<String, String>,
    /// The rule files that were not there. Empty in a first install: there everything is still to come.
    lacked: Vec<String>,
}

/// Why a shipped file does not do.
enum Fault {
    Missing,
    Empty,
    /// Something of the user's stands there.
    Unusable(String),
}

/// The shipped files that do not do, rule files first. An empty file of the user's own kind (a list, a memory) and any link
/// that leads to a file are fine.
fn faults<'a>(dir: &Path, items: &Items<'a>, absent: &BTreeSet<String>, scope: PackScope) -> Vec<(&'a str, &'a str, Fault)> {
    let mut found: Vec<(&str, &str, Fault)> = items
        .iter()
        .copied()
        .filter(|(rel, _)| !absent.contains(*rel))
        .filter_map(|(rel, shipped)| fault(dir, rel, shipped, scope).map(|f| (rel, shipped, f)))
        .collect();
    found.sort_by_key(|(rel, ..)| !crate::living_rules::is_rule(rel));
    found
}

fn fault(dir: &Path, rel: &str, shipped: &str, scope: PackScope) -> Option<Fault> {
    let (path, rule) = (dir.join(rel), crate::living_rules::is_rule(rel));
    match stands(&path, rule) {
        Some(Fault::Empty) if shipped.is_empty() || !(rule || ownership_scoped(rel, scope) == Ownership::System) => None,
        None if rule && !path.is_symlink() => crate::living_rules::shortened(dir, scope, rel).filter(|s| s.broken).map(|s| {
            Fault::Unusable(format!(
                "승인하신 글이 중간에서 끊겨 있습니다({}바이트 중 {}바이트). 이 파일을 다른 곳으로 옮기면 승인하신 글로 채웁니다",
                s.whole, s.now
            ))
        }),
        fault => fault,
    }
}

/// What stands in one place: the one judgement for every run and for the start of the daemon. None = a file that is not
/// empty, or a link. The link in the place of a rule file has to lead to a file with a text.
fn stands(path: &Path, rule: bool) -> Option<Fault> {
    let unusable = |why: &str| Some(Fault::Unusable(why.into()));
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Fault::Missing),
        Err(e) => unusable(&e.to_string()),
        Ok(m) if m.file_type().is_symlink() => match std::fs::metadata(path) {
            _ if !rule => None,
            Ok(m) if m.is_file() && m.len() > 0 => None,
            Ok(m) if m.is_file() => unusable("빈 파일을 가리키는 링크입니다"),
            _ => unusable("파일이 없는 곳을 가리키는 링크입니다"),
        },
        Ok(m) if !m.is_file() => unusable("그 자리에 파일이 아닌 것이 있습니다"),
        Ok(m) => (m.len() == 0).then_some(Fault::Empty),
    }
}

fn is_empty(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0)
}

/// The version number and the channel this program ships: a pack of another release or channel has another list.
fn ours(dir: &Path) -> bool {
    read_start_meta(&dir.join(PACK_VERSION_FILE))
        .text()
        .is_some_and(|v| v.trim() == env!("CARGO_PKG_VERSION"))
        && match read_pack_state(dir) {
            PackStateRead::Absent => true,
            PackStateRead::Valid(state) => state.channel == "free",
            PackStateRead::Corrupt(_) => false,
        }
}

/// For the start of the daemon: does a pack of this very version lack a rule file, or can one of them not be used? One look
/// at each of them. What is meant to be absent is asked only if one is not there, the ledger of the repairs last.
pub(super) fn lacks_a_rule(dir: &Path) -> bool {
    let rules: Vec<(&str, &str)> =
        PACK_ALL.iter().copied().filter(|(rel, _)| crate::living_rules::is_rule(rel)).collect();
    let mut gone: Vec<&str> = rules
        .iter()
        .map(|(rel, _)| *rel)
        .filter(|rel| stands(&dir.join(rel), true).is_some())
        .collect();
    if gone.is_empty() || !ours(dir) {
        return false;
    }
    let wanted = crate::living_rules::wanted_absent(dir, pack_scope_of(dir), &rules);
    gone.retain(|rel| !wanted.contains(*rel));
    !gone.is_empty() && {
        let deleted = UpdateSources::for_live_pack(dir).authorised_absent();
        gone.iter().any(|rel| !deleted.contains(*rel))
    }
}

/// One sentence about the shipped files that this pack lacks or cannot use, None = it is whole. Reads only.
pub fn lacking(dir: &Path, items: &Items<'_>, sources: &UpdateSources) -> Option<String> {
    let scope = pack_scope_of(dir);
    let found = faults(dir, items, &absences(dir, items, scope, sources), scope);
    let (rel, _, first) = found.first()?;
    let why = match first {
        Fault::Missing => "없습니다",
        Fault::Empty => "비어 있습니다",
        Fault::Unusable(why) => why,
    };
    Some(format!("팩 파일 {}개가 없거나 쓸 수 없습니다. {rel}: {why} — cys init-pack 을 실행하면 채울 수 있는 것을 채웁니다", found.len()))
}

impl Before {
    pub(super) fn read(dir: &Path, items: &Items<'_>) -> Before {
        let raw = read_start_meta(&dir.join(INSTALL_MANIFEST)).text();
        let mut files = BTreeMap::new();
        for (rel, _) in items {
            let path = dir.join(rel);
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                if let StartRead::Bytes(bytes) = read_start_live(&path) {
                    files.insert(rel.to_string(), (bytes, current_mode(&path)));
                }
            }
        }
        let lacked = items
            .iter()
            .filter(|(rel, _)| crate::living_rules::is_rule(rel) && std::fs::symlink_metadata(dir.join(rel)).is_err())
            .map(|(rel, _)| rel.to_string())
            .collect();
        Before {
            dir: dir.to_owned(),
            lacked: if files.is_empty() { Vec::new() } else { lacked },
            files,
            manifest: raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
        }
    }

    /// What the user hears about the rule files: how many were missing and are there now, and how many of the user's own
    /// texts stayed. A text of an older release that nobody edited is not called an edit. And which text ends earlier than
    /// the approved one: nobody can see from the file who took the rest out. And in a department that shares its rules, what the
    /// base has lost: the install there ends well, and only the base's own puts such a file back.
    pub(super) fn said(&self, items: &Items<'_>, scope: PackScope, sources: &UpdateSources) -> Vec<String> {
        let filled = self.lacked.iter().filter(|rel| self.dir.join(rel).is_file()).count();
        let kept = items
            .iter()
            .filter(|(rel, shipped)| {
                crate::living_rules::is_rule(rel)
                    && self.had(rel).is_some_and(|bytes| {
                        let sum = sha256_hex(bytes);
                        bytes != shipped.as_bytes()
                            && self.manifest.get(*rel) != Some(&sum)
                            && !sources.prev_vendor_for(rel).contains(&sum)
                            && read_start_live(&self.dir.join(rel)).bytes().as_ref() == Some(bytes)
                    })
            })
            .count();
        let mut lines = Vec::new();
        if filled > 0 {
            lines.push(format!("자비스 규칙 파일 {filled}개가 없어서 채워 넣었습니다."));
        }
        if kept > 0 {
            lines.push(format!("직접 고치신 규칙 파일 {kept}개는 그대로 두었습니다."));
        }
        for (rel, _) in items.iter().filter(|(rel, _)| crate::living_rules::is_rule(rel)) {
            if let Some(s) = crate::living_rules::shortened(&self.dir, scope, rel).filter(|s| !s.broken) {
                lines.push(format!(
                    "{rel}: 승인하신 글의 앞부분만 있습니다({}바이트 중 {}바이트). 직접 줄이신 것이면 그대로 두시면 됩니다.",
                    s.whole, s.now
                ));
            }
        }
        for (rel, aside) in self.asides(items) {
            if !is_empty(&self.dir.join(&aside)) {
                lines.push(format!("{rel}: 업데이트하는 동안 저장하신 글이 하나 더 있습니다. {aside} 에 따로 두었습니다."));
            }
        }
        lines.extend(crate::living_rules::base_lacks(&self.dir, scope));
        lines
    }

    fn had(&self, rel: &str) -> Option<&Vec<u8>> {
        self.files.get(rel).map(|(bytes, _)| bytes).filter(|b| !b.is_empty())
    }

    /// The user's text wherever it stood. A rule file: as it was, the installer never writes over one; without one the
    /// approved text, or the shipped one in a pack without an approval. Any other file: an edit stays, unless the installer
    /// had put the shipped file in its place, which it says by the copy of the edit beside it.
    fn right_text(&self, rel: &str, shipped: &str, scope: PackScope) -> Result<Vec<u8>, String> {
        let had = self.had(rel);
        if crate::living_rules::is_rule(rel) {
            return match had {
                Some(bytes) => Ok(bytes.clone()),
                None => Ok(crate::living_rules::approved_text(&self.dir, scope, rel)?.map_or_else(|| shipped.into(), String::into_bytes)),
            };
        }
        Ok(match had {
            Some(bytes)
                if self.manifest.get(rel) != Some(&sha256_hex(bytes))
                    && !(ownership_scoped(rel, scope) == Ownership::System && self.parked(rel, bytes)) =>
            {
                bytes.clone()
            }
            _ => shipped.into(),
        })
    }

    /// `<rel>.user` or one of its older generations (`<rel>.user.prev-<time>`) holds these bytes.
    fn parked(&self, rel: &str, bytes: &[u8]) -> bool {
        let path = self.dir.join(rel);
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else { return false };
        let side = format!("{}.user", name.to_string_lossy());
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&side))
            .any(|e| read_start_live(&e.path()).bytes().as_deref() == Some(bytes))
    }

    /// Fills one empty place and never replaces: a text only goes where nothing stands. Only a file that was empty before the
    /// work began and is so still gets its text: one that became empty meanwhile is being written by somebody. It is moved
    /// aside first and looked at there, so a save that came in between is seen and goes back to its place. The empty file stays
    /// aside: nothing beside a file of the pack is ever removed, a name does not say whose it is.
    fn fill(&self, rel: &str, shipped: &str, fault: &Fault, scope: PackScope) -> Result<bool, String> {
        let path = self.dir.join(rel);
        let empty = match fault {
            Fault::Missing => false,
            Fault::Empty if self.files.get(rel).is_some_and(|(b, _)| b.is_empty()) => true,
            Fault::Empty => return Err("도는 동안 비었습니다. 다른 프로그램이 쓰고 있을 수 있어 건드리지 않았습니다".into()),
            Fault::Unusable(why) => return Err(why.clone()),
        };
        let bytes = self.right_text(rel, shipped, scope)?;
        let prior = self.files.get(rel).and_then(|(_, mode)| *mode);
        let mut aside = None;
        if empty {
            if !is_empty(&path) {
                return Ok(false);
            }
            #[cfg(test)]
            seam::strike_in_fill(seam::At::Looked, &self.dir);
            aside = self.set_aside(rel)?;
            #[cfg(test)]
            seam::strike_in_fill(seam::At::Moved, &self.dir);
            if let Some(aside) = aside.as_ref().filter(|a| !is_empty(&self.dir.join(a))) {
                return self.put_back(rel, aside).map(|()| false);
            }
        }
        let done = announce_placement(&path, Some(&bytes)).and_then(|_| {
            if crate::living_rules::is_rule(rel) {
                beneath_write(&self.dir, rel, &bytes, prior.or(Some(0o600)), true, Place::NoReplace, true)
            } else {
                write_pack_file_beneath(&self.dir, rel, &bytes, prior, true, Place::NoReplace)
            }
        });
        match done {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => {
                if let Some(aside) = &aside {
                    self.put_back(rel, aside)?;
                }
                Err(format!("없어서 채우려 했으나 쓰지 못했습니다({e}). 디스크 공간과 폴더 권한을 확인해 주세요"))
            }
        }
    }

    /// Moves what stands in the place to a name that nobody has. None = nothing stands there any more.
    fn set_aside(&self, rel: &str) -> Result<Option<String>, String> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let failed = |e: std::io::Error| format!("비어 있어 채우려 했으나 빈 파일을 옆으로 옮기지 못했습니다({e}). 이 빈 파일을 지우시면 다음에 채웁니다");
        announce_placement(&self.dir.join(rel), None).map_err(failed)?;
        for n in 1u32..=10_000 {
            let aside = format!("{rel}.user.prev-{now}-{n}{ASIDE}");
            match beneath_move_no_replace(&self.dir, rel, &aside) {
                Ok(()) => return Ok(Some(aside)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(failed(e)),
            }
        }
        Err("비어 있어 채우려 했으나 빈 파일을 옮겨 둘 이름을 찾지 못했습니다".into())
    }

    /// The way back. Is the place taken meanwhile, both files stay, and `said` names the one beside. Not announced to the
    /// journal of an update: a roll-back would take the user's text for a text of the update.
    fn put_back(&self, rel: &str, aside: &str) -> Result<(), String> {
        match beneath_move_no_replace(&self.dir, aside, rel) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                Err(format!("저장하신 글을 제자리에 되돌리지 못했습니다({e}). 글은 {aside} 에 있습니다"))
            }
            _ => Ok(()),
        }
    }

    /// Every file that `fill` has moved aside, in this run or in one that was stopped: the shipped file, the name beside it.
    fn asides<'a>(&self, items: &Items<'a>) -> Vec<(&'a str, String)> {
        let mut folders: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (rel, _) in items.iter().copied() {
            folders.entry(rel.rsplit_once('/').map_or("", |(folder, _)| folder)).or_default().insert(rel);
        }
        let mut found = Vec::new();
        for (folder, rels) in folders {
            for entry in std::fs::read_dir(self.dir.join(folder)).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some((head, _)) = name.strip_suffix(ASIDE).and_then(|n| n.rsplit_once(".user.prev-")) else { continue };
                let beside = |name: &str| if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
                if let Some(rel) = rels.get(beside(head).as_str()) {
                    found.push((*rel, beside(&name)));
                }
            }
        }
        found.sort();
        found
    }

    /// The same check for the rule files alone, before anything else is written: Err = the pack is as it was. A first install
    /// has nothing to keep usable, and the soul of a new department comes from its base pack in the ordinary way.
    pub(super) fn rules_first(&self, items: &Items<'_>, scope: PackScope, sources: &UpdateSources) -> Result<Vec<String>, String> {
        if self.files.is_empty() {
            return Ok(Vec::new());
        }
        let own = |rel: &str| crate::living_rules::is_rule(rel) && !(scope == PackScope::Dept && rel == "soul.md");
        let rules: Vec<(&str, &str)> = items.iter().copied().filter(|(rel, _)| own(rel)).collect();
        self.finish(&rules, scope, sources)
    }

    /// Of the files the check filled: those that stood there empty. A file an older release never had is no loss.
    pub(super) fn emptied(&self, filled: &[String]) -> Vec<String> {
        filled.iter().filter(|rel| !self.lacked.contains(rel)).cloned().collect()
    }

    /// The check itself. Ok = the files put back. Err = one sentence for the user. Nothing is taken back: every file is the
    /// old one, the new one or the user's, the old version number stays, and the next run goes on from there.
    pub(super) fn finish(&self, items: &Items<'_>, scope: PackScope, sources: &UpdateSources) -> Result<Vec<String>, String> {
        let absent = absences(&self.dir, items, scope, sources);
        let found = faults(&self.dir, items, &absent, scope);
        #[cfg(test)]
        seam::strike_late(&self.dir);
        let (mut back, mut why) = (Vec::new(), BTreeMap::new());
        for (rel, shipped, fault) in &found {
            match self.fill(rel, shipped, fault, scope) {
                Ok(true) => back.push(rel.to_string()),
                Ok(false) => {}
                Err(e) => {
                    why.insert(*rel, e);
                }
            }
        }
        let left = faults(&self.dir, items, &absent, scope);
        let Some((rel, _, first)) = left.first() else { return Ok(back) };
        let why = why.remove(rel).unwrap_or_else(|| match first {
            Fault::Unusable(why) => why.clone(),
            _ => "쓴 뒤에 다시 사라졌습니다".into(),
        });
        let more = if left.len() > 1 { format!(" (그 밖에 {}개)", left.len() - 1) } else { String::new() };
        Err(format!(
            "{rel}: {why}{more}. 고치신 파일은 그대로입니다"
        ))
    }
}

/// What follows for the user after a run that failed: the old number means the next start goes on with the update.
pub fn goes_on(dir: &Path) -> &'static str {
    if read_start_meta(&dir.join(PACK_VERSION_FILE)).text().is_some_and(|v| v.trim() == env!("CARGO_PKG_VERSION")) {
        "그다음 cys init-pack 을 다시 실행해 주세요"
    } else {
        "업데이트가 아직 끝나지 않았습니다. 다음에 시작할 때 이어서 합니다"
    }
}

/// "put back N files", with their names.
pub(super) fn told(back: &[String]) -> String {
    let names = if back.is_empty() { String::new() } else { format!(": {}", back.join(", ")) };
    format!("팩 검사: 되돌려 놓은 파일 {}개{names}", back.len())
}

/// A command that changes single files (pack-merge, pack-rollback, pack-heal) ends with a look at the pack and no write: the
/// user may have said no, and may have saved something meanwhile. It keeps off a pack that is not this program's own.
pub fn around(dir: &Path, sources: &UpdateSources, command: impl FnOnce() -> i32) -> i32 {
    let rc = command();
    #[cfg(test)]
    seam::strike(dir);
    match ours(dir).then(|| lacking(dir, PACK_ALL, sources)).flatten() {
        None => rc,
        Some(line) => {
            eprintln!("error: {line}");
            rc.max(1)
        }
    }
}

/// Test only: a loss planted between the work and the check, on this thread, and what the last check put back.
#[cfg(test)]
pub(crate) mod seam {
    use std::cell::RefCell;
    use std::path::Path;

    type Loss = Box<dyn FnOnce(&Path)>;
    thread_local! {
        static LOSS: RefCell<Option<Loss>> = const { RefCell::new(None) };
        static LATE: RefCell<Option<Loss>> = const { RefCell::new(None) };
        static IN_FILL: RefCell<Vec<(At, Loss)>> = const { RefCell::new(Vec::new()) };
        static BACK: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
        /// The work is over, the last check begins.
        static LAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Two points on the way of an empty file to its text: it was looked at, and it was moved aside.
    #[derive(Clone, Copy, PartialEq, Debug)]
    pub(crate) enum At {
        Looked,
        Moved,
    }

    pub(crate) fn plant_in_fill(at: At, change: impl FnOnce(&Path) + 'static) {
        IN_FILL.with(|l| l.borrow_mut().push((at, Box::new(change))));
    }

    pub(crate) fn strike_in_fill(at: At, dir: &Path) {
        let change = IN_FILL.with(|l| {
            let mut l = l.borrow_mut();
            l.iter().position(|(a, _)| *a == at).map(|i| l.remove(i).1)
        });
        if let Some(change) = change {
            change(dir);
        }
    }

    /// The points that the run did not come to; the list is empty afterwards.
    pub(crate) fn not_reached() -> Vec<At> {
        IN_FILL.with(|l| l.borrow_mut().drain(..).map(|(at, _)| at).collect())
    }

    pub(crate) fn plant(loss: impl FnOnce(&Path) + 'static) {
        LOSS.with(|l| *l.borrow_mut() = Some(Box::new(loss)));
    }

    pub(crate) fn strike(dir: &Path) {
        LAST.set(true);
        if let Some(loss) = LOSS.with(|l| l.borrow_mut().take()) {
            loss(dir);
        }
    }

    /// The same between the look at the pack and the first write of the last check.
    pub(crate) fn plant_late(change: impl FnOnce(&Path) + 'static) {
        LATE.with(|l| *l.borrow_mut() = Some(Box::new(change)));
    }

    pub(crate) fn strike_late(dir: &Path) {
        if let Some(change) = LAST.take().then(|| LATE.with(|l| l.borrow_mut().take())).flatten() {
            change(dir);
        }
    }

    pub(crate) fn note(back: &[String]) {
        BACK.with(|b| *b.borrow_mut() = Some(back.to_vec()));
    }

    /// What the last install on this thread put back; None = it did not come to the check.
    pub(crate) fn take_back() -> Option<Vec<String>> {
        BACK.with(|b| b.borrow_mut().take())
    }
}

#[cfg(test)]
#[path = "whole_tests.rs"]
mod whole_tests;
