//! R1: rule text is read from the current pack, never from a history, staging or vendor tree.
#[path = "living_rules/activation.rs"]
pub mod activation;
#[path = "living_rules/deliver.rs"]
pub mod deliver;
#[path = "living_rules/give.rs"]
pub mod give;
#[path = "living_rules/exam.rs"]
pub mod exam;
#[cfg(all(test, unix))]
#[path = "living_rules/hook_tests.rs"]
mod hook_tests;
#[cfg(test)]
#[path = "living_rules/door_tests.rs"]
mod door_tests;
#[path = "living_rules/launch.rs"]
pub mod launch;
#[path = "living_rules/off_gate.rs"]
pub mod off_gate;
#[path = "living_rules/own.rs"]
pub mod own;
#[path = "living_rules/older.rs"]
mod older;
#[path = "living_rules/lock.rs"]
pub mod permanent;
#[path = "living_rules/release.rs"]
pub(crate) mod release;
#[path = "living_rules/renewal.rs"]
pub mod renewal;
use crate::pack::{self, StartRead};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub const APPROVED: &str = ".rules-approved.json";
pub const LANE_RULE: &str = "directives/LANE_DIRECTIVE.md";
/// not a rule file: the lines the renewal wrote, handed to delivery beside the set (see `personal_lines`)
pub const RENEWED: &str = "round/_archive/rules-renewed";
pub type Files = BTreeMap<String, String>;

/// Where the rules of this pack stand: the one answer for a seat's start, the start check and the installer's words.
/// Before the first approved rollout, leave existing departments on their own rules.
/// A department cannot select a different source by editing its own receipt.
/// While a switch is off, a department reads its own folder only when every seat can start from it, else the base's: one whole set,
/// never a mix. Half a set of its own is no rare case: a department that comes from 0.15.1 has no absolute rules and no overseer's sheet.
pub fn shared_root(pack: &Path) -> PathBuf {
    root_in(pack, pack::pack_scope_of(pack))
}

/// The same for a folder that does not have the department's name yet: a first install is put together beside it.
fn root_in(pack: &Path, scope: pack::PackScope) -> PathBuf {
    let Some(base) = pack.parent().filter(|_| scope == pack::PackScope::Dept).map(|p| p.join("pack")) else { return pack.to_owned() };
    let on = activation::enabled(pack);
    let not_whole = || {
        !(on && activation::enabled(&base))
            && !starts_every_seat(pack)
            && (starts_every_seat(&base) || (has_rule_files(&base) && !has_rule_files(pack)))
    };
    if linked(pack, scope) || not_whole() { base } else { pack.to_owned() }
}

/// The one question of the installer, of every check of a pack and of the start of a seat (row 76, F1): does this pack read its rule
/// files from the base? Then none is ever made here, whatever a switch says: one copy more, and the owner's lines in the base are lost to it.
/// A department with lines of his own lacks one here only until the installer has brought it.
fn reads_base(pack: &Path, scope: pack::PackScope) -> bool {
    root_in(pack, scope) != pack && !(may_link(pack, scope) && older::own_rules(pack))
}

/// What the starts of the seats read from a pack while the living rules are off.
const START: [&str; 8] = [
    "soul.md",
    "directives/ABSOLUTE_RULES.md",
    "directives/CSO_DIRECTIVE.md",
    "directives/MASTER_DIRECTIVE.md",
    "directives/OVERSEER_DIRECTIVE.md",
    "directives/REVIEWER_DIRECTIVE.md",
    "directives/RSI_LEARNING_DIRECTIVE.md",
    "directives/WORKER_DIRECTIVE.md",
];

fn not_there(pack: &Path) -> Vec<&'static str> {
    START.into_iter().filter(|rel| !fs::metadata(pack.join(rel)).is_ok_and(|m| m.is_file() && m.len() > 0)).collect()
}

fn starts_every_seat(pack: &Path) -> bool {
    not_there(pack).is_empty()
}

fn base_of(pack: &Path) -> Option<PathBuf> {
    pack::dept_scope_of(pack)?;
    Some(pack.parent()?.join("pack"))
}

fn rule_files_of(pack: &Path) -> Vec<&'static str> {
    let mut all: Vec<&str> = pack::PACK_ALL.iter().map(|(rel, _)| *rel).filter(|rel| is_rule(rel)).collect();
    all.retain(|rel| fs::symlink_metadata(pack.join(rel)).is_ok());
    all.sort();
    all
}

fn has_rule_files(pack: &Path) -> bool {
    !rule_files_of(pack).is_empty()
}

/// For a department that has some rule files of its own while its seats start on the base's, because a switch is off: which of them are
/// not in use and what is missing. None = no such department.
pub fn own_not_in_use(pack: &Path) -> Option<String> {
    let own = rule_files_of(pack);
    (borrows(pack) && !own.is_empty()).then(|| {
        format!(
            "이 부서의 규칙 파일이 다 있지 않아 본부의 규칙으로 시작합니다. 이 부서에 있는 규칙 파일은 지금 쓰이지 않습니다: {}. 없거나 비어 있는 파일: {}. 이대로 두셔도 직원은 모두 켜집니다. 이 부서의 규칙을 다시 쓰시려면 없는 파일을 모두 {} 폴더에 넣으세요. 다음에 켜지는 직원부터 이 부서의 규칙을 받습니다.",
            own.join(", "),
            not_there(pack).join(", "),
            pack.display()
        )
    })
}

/// For a department that reads the base's rules: the rule files that are gone there, all in one line. None = nothing is gone, or this
/// pack reads its own files. One that a repair removed on purpose is not gone.
pub fn base_lacks(pack: &Path, scope: pack::PackScope) -> Option<String> {
    let root = root_in(pack, scope);
    if root == pack {
        return None;
    }
    // only what a repair removed on purpose: the whole set of sources also speaks of repair records, and a new home has none yet
    let removed = pack::lane_for_install(&root).and_then(|lane| crate::repair::tombstones::load(&lane).ok()).unwrap_or_default();
    let sources = pack::UpdateSources::none().with_tombstones(removed);
    let mut gone: Vec<&str> = pack::PACK_ALL.iter().map(|(rel, _)| *rel).filter(|rel| is_rule(rel)).collect();
    gone.retain(|rel| fs::symlink_metadata(root.join(rel)).is_err() && sources.tombstone_for(rel).is_none());
    gone.sort();
    (!gone.is_empty()).then(|| {
        format!(
            "본부에 규칙 파일 {} 이 없습니다. 이 부서는 본부의 규칙을 함께 씁니다. 본부 탭에서 새 창을 열고 cys init-pack 을 실행하면 다시 생깁니다.",
            gone.join(", ")
        )
    })
}

/// A switch is off, and neither this department nor the base holds all that this role reads: its seat does not start on a part of it.
pub fn no_whole_set(pack: &Path, role: &str) -> Option<String> {
    let (base, root) = (base_of(pack)?, shared_root(pack));
    let sheet = pack::role_directive_path(role).or_else(|| pack::role_directive_path("worker"))?;
    let all_on = activation::enabled(pack) && activation::enabled(&base);
    let gone: Vec<&str> = not_there(&root).into_iter().filter(|rel| START[..2].contains(rel) || sheet.ends_with(rel)).collect();
    (!all_on && !enrolled(&root) && !gone.is_empty()).then(|| {
        let (at, here, there) = (root.display(), gone.join(", "), not_there(&base).join(", "));
        format!("규칙 파일이 없어 시작하지 않았습니다. {at} 에 없는 파일: {here}. 본부에 없는 파일: {there}. 본부 탭에서 새 창을 열고 cys init-pack 을 실행한 뒤 다시 시작해 주세요.")
    })
}

/// The switch is off somewhere, and this department has no whole set of its own to go back to: its seats get the base's as it stands.
fn borrows(pack: &Path) -> bool {
    let root = shared_root(pack);
    root != pack && !(activation::enabled(pack) && enrolled(&root))
}

/// Do the seats of this pack get their rules from here (and not the old start text out of its own files)?
pub fn delivers(pack: &Path) -> bool {
    activation::enabled(pack) || borrows(pack)
}

fn enrolled(root: &Path) -> bool {
    activation::enabled(root)
        && (read(root, APPROVED).and_then(|raw| receipt(&raw)).is_ok()
            || activation::has_snapshot(root))
}

pub fn is_rule(rel: &str) -> bool {
    if rel == "soul.md" {
        return true;
    }
    let Some(name) = rel
        .strip_prefix("directives/")
        .and_then(|s| s.strip_suffix(".md"))
    else {
        return false;
    };
    rel != LANE_RULE
        && !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}

fn read(root: &Path, rel: &str) -> Result<String, String> {
    let meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("Expected a physical rule directory".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("The rule directory is a reparse point".into());
        }
    }
    if root
        .components()
        .any(|p| p.as_os_str().eq_ignore_ascii_case("_archive"))
    {
        return Err("Archived rules cannot be active".into());
    }
    pack::sidecar_path_gate(root, rel)?;
    match pack::read_start_meta(&root.join(rel)) {
        StartRead::Bytes(bytes) => {
            String::from_utf8(bytes).map_err(|_| format!("{rel} is not UTF-8"))
        }
        StartRead::Unreadable(why) => Err(format!("Cannot read {rel}: {why}")),
        StartRead::Missing => Err(format!("Missing {rel}")),
    }
}

fn project(lane: &Path, root: &Path, rel: &str, text: String) -> Result<String, String> {
    if rel == pack::MASTER_DIRECTIVE_REL && pack::dept_scope_of(lane).is_some() {
        if let Some((_, body)) = pack::split_ceo(&text) {
            if body.trim().is_empty() || pack::split_ceo(body).is_some() {
                return Err("Ambiguous department directive".into());
            }
            return Ok(body.to_owned());
        }
        if pack::ceo_pre_ceo_present_in(root) {
            return Err("Cannot isolate the department directive".into());
        }
    }
    Ok(text)
}

/// Only immediate rule files, in stable order. No recursive traversal or fallback to .new.
/// Keep CRLF, BOM and the final newline intact so the receipt covers the actual bytes.
pub fn active(pack: &Path) -> Result<Files, String> {
    let root = shared_root(pack);
    read_files(pack, &root)
}

fn read_files(pack: &Path, root: &Path) -> Result<Files, String> {
    if root
        .components()
        .any(|p| p.as_os_str().eq_ignore_ascii_case("_archive"))
    {
        return Err("Archived rules cannot be active".into());
    }
    let mut files = Files::new();
    files.insert("soul.md".into(), read(&root, "soul.md")?);
    pack::sidecar_path_gate(&root, "directives/.check")?;
    for entry in fs::read_dir(root.join("directives")).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        let Some(name) = name.to_str() else { continue };
        let rel = format!("directives/{name}");
        if is_rule(&rel) {
            files.insert(rel.clone(), project(pack, &root, &rel, read(&root, &rel)?)?);
        }
    }
    Ok(files)
}

/// R3 reads a single snapshot. Never pass half a publication to a seat.
/// Check the full byte hashes before projecting the role-specific view.
pub fn for_delivery(lane: &Path) -> Result<Files, String> {
    if !delivers(lane) {
        return Err("Living rules are off".into());
    }
    let root = shared_root(lane);
    // the switch of the pack that is READ decides: a base that is on gives its approved text, whatever the borrower's own switch says
    let listed = enrolled(&root);
    let (mut files, raw) = if borrows(lane) && !listed {
        (active(&root)?, None)
    } else {
        match current(&root) {
            Ok((files, raw, _)) => (files, Some(raw)),
            // a file waits for his word, or a stop cut a publication off: the set of the receipt, whole, from its archive
            Err(e) => match own::approved(&root) {
                Ok((files, raw, _)) => (files, Some(raw)),
                Err(_) => (release::as_the_pack_has_it(&root, activation::fallback(&root, e)?), None),
            },
        }
    };
    if pack::dept_scope_of(lane).is_some() {
        files.remove("directives/CEO_TEMPLATE.md");
        if let Some(master) = files.remove(pack::MASTER_DIRECTIVE_REL) {
            files.insert(
                pack::MASTER_DIRECTIVE_REL.into(),
                project(lane, &root, pack::MASTER_DIRECTIVE_REL, master)?,
            );
        }
    }
    if raw.is_some_and(|r| read(&root, APPROVED).as_ref() != Ok(&r))
        || root != shared_root(lane)
        || listed != enrolled(&root)
        || !delivers(lane)
    {
        return Err("Rule version changed during assembly".into());
    }
    if let Some(ours) = renewal::renewed_text(&root) {
        files.insert(RENEWED.into(), ours);
    }
    Ok(files)
}

/// What a start is put together from right now, as one word to compare: the version of the approved list or, while nobody has approved what
/// the seats read, `give::UNAPPROVED` and the sums of the files; and whose files they are.
pub fn in_force(lane: &Path) -> Result<String, String> {
    let root = shared_root(lane);
    let what = if enrolled(&root) {
        match read(&root, APPROVED).and_then(|raw| receipt(&raw)) {
            Ok(listed) => listed.version,
            Err(_) => activation::last_good(&root)?,
        }
    } else {
        let files = serde_json::to_string(&sums(&active(&root)?)).map_err(|e| e.to_string())?;
        format!("{}{}", give::UNAPPROVED, pack::content_hash_pub(&files))
    };
    Ok(format!("{what} {}", root.display()))
}

pub fn sums(files: &Files) -> Files {
    files
        .iter()
        .map(|(rel, text)| (rel.clone(), pack::content_hash_pub(text)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn fixture(case: &str) -> PathBuf {
        let base = std::env::temp_dir()
            .join(format!("rules-{case}-{}", std::process::id()))
            .join("pack");
        fs::create_dir_all(base.join("directives")).unwrap();
        fs::write(base.join("soul.md"), "Shared\r\n").unwrap();
        fs::write(base.join("directives/WORKER_DIRECTIVE.md"), "Current\n").unwrap();
        base
    }

    #[test]
    fn linked_lane_reads_one_source_and_never_reads_history_or_pending_copies() {
        let base = fixture("source");
        let lane = base.with_file_name("pack-dept-sample");
        fs::create_dir_all(lane.join("directives")).unwrap();
        fs::write(lane.join("soul.md"), "Previous local text").unwrap();
        assert_eq!(shared_root(&lane), lane);
        let expected = active(&base).unwrap();
        let receipt =
            serde_json::json!({"v":1,"version":"1","approved_at":1,"files":sums(&expected)});
        fs::write(base.join(APPROVED), receipt.to_string()).unwrap();
        fs::write(
            base.join("directives/WORKER_DIRECTIVE.md.new"),
            "Not approved",
        )
        .unwrap();
        let old = base.join("round/_archive/rules-0");
        fs::create_dir_all(old.join("directives")).unwrap();
        fs::write(old.join("soul.md"), "Retired").unwrap();
        assert!(active(&old).is_err());
        assert_eq!(active(&lane).unwrap(), expected);
        assert_eq!(expected.len(), 2);
        assert_eq!(expected["soul.md"], "Shared\r\n");
    }

    #[test]
    fn department_never_inherits_the_promoted_master_header() {
        let base = fixture("authority");
        let lane = base.with_file_name("pack-dept-example");
        for delimiter in [
            pack::CEO_SEPARATOR.to_owned(),
            pack::CEO_SEPARATOR.replace('\n', "\r\n"),
        ] {
            let text = format!("Only at headquarters{delimiter}Standard master\r\n");
            fs::write(base.join(pack::MASTER_DIRECTIVE_REL), &text).unwrap();
            let receipt = serde_json::json!({"v":1,"version":"1","approved_at":1,"files":sums(&active(&base).unwrap())});
            fs::write(base.join(APPROVED), receipt.to_string()).unwrap();
            assert_eq!(active(&base).unwrap()[pack::MASTER_DIRECTIVE_REL], text);
            assert_eq!(
                active(&lane).unwrap()[pack::MASTER_DIRECTIVE_REL],
                "Standard master\r\n"
            );
            assert_eq!(
                for_delivery(&lane).unwrap()[pack::MASTER_DIRECTIVE_REL],
                "Standard master\r\n"
            );
        }
    }
}

fn valid_version(v: &str) -> Result<(), String> {
    if v.is_empty()
        || v.len() > 100
        || v.ends_with('.')
        || !v
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
    {
        return Err("Invalid rule version".into());
    }
    Ok(())
}

fn store(root: &Path, rel: &str, text: &str, place: pack::Place) -> Result<(), String> {
    pack::sidecar_path_gate(root, rel)?;
    pack::beneath_write(root, rel, text.as_bytes(), Some(0o600), true, place, true)
        .map_err(|e| format!("Cannot write {rel}: {e}"))?;
    if read(root, rel)? != text {
        return Err(format!("Read-back mismatch for {rel}"));
    }
    Ok(())
}

/// Immutable input to renewal, never a delivery source. A retried install may reuse
/// identical input, but cannot silently replace a different release of the same name.
#[derive(serde::Serialize, serde::Deserialize)]
struct Incoming {
    version: String,
    files: Files,
    text: Files,
}

/// the original rule texts of a version, as its install brought them
pub fn incoming(pack: &Path, version: &str) -> Result<Files, String> {
    kept_set(pack, "rules", version)
}
/// the rule set a version ships as living rules: the ancestor the next upgrade merges from. Never the same bytes as `incoming`,
/// so never the same name: one of the two writers would meet the other's file.
fn ancestor(pack: &Path, version: &str) -> Result<Files, String> {
    kept_set(pack, "shipped", version)
}
fn kept_set(pack: &Path, name: &str, version: &str) -> Result<Files, String> {
    valid_version(version)?;
    let raw = read(pack, &format!("round/_incoming/{name}-{version}.json"))?;
    let input: Incoming = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if input.version != version
        || input.text.is_empty()
        || !input.text.keys().all(|p| is_rule(p))
        || input.files != sums(&input.text)
    {
        return Err("Invalid incoming rule defaults".into());
    }
    Ok(input.text)
}

/// A department with a line of his in its own files keeps a set of its own (0156-DEPTLINE), as soon as that set is whole.
pub(crate) fn linked(pack: &Path, scope: pack::PackScope) -> bool {
    may_link(pack, scope) && !((starts_every_seat(pack) || enrolled(pack)) && older::own_rules(pack))
}

fn may_link(pack: &Path, scope: pack::PackScope) -> bool {
    // During staged installation the directory still has its temporary name.
    scope == pack::PackScope::Dept
        && activation::enabled(pack)
        && pack.parent().is_some_and(|p| enrolled(&p.join("pack")))
}

pub(crate) fn preserve(pack: &Path, scope: pack::PackScope, rel: &str) -> bool {
    is_rule(rel)
        // An existing file is the user's. A missing one gets the ordinary seed, also in a pack that is already
        // installed: an older release may not have had it (A6682). In a pack with an approved set the shipped text
        // would void the approval, so there `lost_text` answers.
        && (pack::sidecar_path_gate(pack, rel).is_err()
            || reads_base(pack, scope)
            || [rel, APPROVED].iter().any(|p| {
                fs::symlink_metadata(pack.join(p))
                    .map_or_else(|e| e.kind() != std::io::ErrorKind::NotFound, |_| true)
            }))
}

/// The approved text of a rule file that the disk has lost. None if the file is there, if the set does not know it (it
/// waits, see `wanted_absent`), or if its approved bytes are nowhere: then the check at the end says so.
pub(crate) fn lost_text(pack: &Path, scope: pack::PackScope, rel: &str) -> Option<String> {
    let lost = fs::symlink_metadata(pack.join(rel)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if !is_rule(rel) || !lost || pack::sidecar_path_gate(pack, rel).is_err() {
        return None;
    }
    approved_text(pack, scope, rel).ok().flatten()
}

/// The approved bytes of a rule file, told by the hash in the approval and by nothing else. They may lie in the archive of
/// this approval, of the last good set or of the one before, or be the shipped text. None = no approval speaks about this
/// file here. Err = one does, and its bytes are nowhere: a sentence for the user.
pub(crate) fn approved_text(pack: &Path, scope: pack::PackScope, rel: &str) -> Result<Option<String>, String> {
    let none = fs::symlink_metadata(pack.join(APPROVED)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if none || reads_base(pack, scope) {
        return Ok(None);
    }
    let proof = read(pack, APPROVED).and_then(|raw| receipt(&raw)).map_err(|e| {
        format!("없습니다. 규칙 승인 기록({APPROVED})도 읽을 수 없어({e}) 어떤 글이 승인된 것인지 모릅니다. 기본 글로 바꿔 넣지 않았으니 이 파일을 백업에서 되돌려 놓거나 직접 새로 만들어 주세요")
    })?;
    let Some(sum) = proof.files.get(rel) else { return Ok(None) };
    [Some(proof.version.clone()), activation::last_good(pack).ok(), proof.previous.map(|p| p.version)]
        .into_iter()
        .flatten()
        .filter_map(|version| read(pack, &format!("{}/{rel}", archive_path(&version).ok()?)).ok())
        .chain(activation::shipped().remove(rel))
        .find(|text| pack::content_hash_pub(text) == *sum)
        .map(|text| Some(if rel == pack::MASTER_DIRECTIVE_REL { master_now(pack, scope, text) } else { text }))
        .ok_or_else(|| {
            "승인하신 글이 없어졌고 보관된 사본에서도 찾지 못했습니다. 기본 글로 바꿔 넣지 않았으니 이 파일을 백업에서 되돌려 놓거나 직접 새로 만들어 주세요".into()
        })
}

/// The approved master directive in the form the pack has now (`release::as_the_pack_has_it`). The CEO head stands in the template.
fn master_now(pack: &Path, scope: pack::PackScope, text: String) -> String {
    let head = read(pack, release::CEO).ok().or_else(|| approved_text(pack, scope, release::CEO).ok().flatten());
    let mut set = Files::from([(pack::MASTER_DIRECTIVE_REL.to_string(), text.clone())]);
    set.extend(head.map(|head| (release::CEO.to_string(), head)));
    release::as_the_pack_has_it(pack, set).remove(pack::MASTER_DIRECTIVE_REL).unwrap_or(text)
}

/// A rule file that holds only the beginning of its approved text.
pub(crate) struct Shortened {
    pub(crate) now: usize,
    pub(crate) whole: usize,
    /// It ends inside a line: a write that broke off. After a whole line it may be the user who took the rest out.
    pub(crate) broken: bool,
}

pub(crate) fn shortened(pack: &Path, scope: pack::PackScope, rel: &str) -> Option<Shortened> {
    let whole = approved_text(pack, scope, rel).ok().flatten()?;
    let now = pack::read_start_live(&pack.join(rel)).bytes()?;
    let rest = whole.as_bytes().strip_prefix(now.as_slice()).filter(|rest| !rest.is_empty())?;
    let broken = !now.ends_with(b"\n") && !rest.starts_with(b"\n") && !rest.starts_with(b"\r");
    Some(Shortened { now: now.len(), whole: whole.len(), broken })
}

/// Why a command may not make this rule file here: a department reads it from the base pack, or it waits for the approval.
/// Asked before a command writes; it speaks only about a file that is not there.
pub fn not_ours(pack: &Path, rel: &str) -> Option<String> {
    if !is_rule(rel) || fs::symlink_metadata(pack.join(rel)).is_ok() {
        return None;
    }
    if reads_base(pack, pack::pack_scope_of(pack)) {
        return Some(format!("{rel} 은 이 부서가 본부 팩에서 읽는 규칙 파일이라 여기에 만들지 않습니다. 본부 팩에 없으면 그 팩에서 cys init-pack 을 실행하세요"));
    }
    waits(pack, rel).then(|| format!("{rel} 은 승인된 규칙에 아직 들어 있지 않아 승인을 기다립니다. 여기에 만들지 않습니다"))
}

/// For a command that brings one missing file back: the approved text, None where no approval speaks about it.
pub fn text_to_bring_back(pack: &Path, rel: &str) -> Result<Option<String>, String> {
    if is_rule(rel) { approved_text(pack, pack::pack_scope_of(pack), rel) } else { Ok(None) }
}

/// Shipped, but not in the approved set: it stays in round/_incoming until the set takes it in.
fn waits(root: &Path, rel: &str) -> bool {
    read(root, APPROVED)
        .and_then(|raw| receipt(&raw))
        .is_ok_and(|r| !r.files.contains_key(rel))
}

/// The shipped rule files that this pack is meant to be without. Every check of a pack asks here: a department that shares its
/// rules reads all of them from the base pack, whose own check answers for them, and a file outside the approved set waits.
pub(crate) fn wanted_absent(pack: &Path, scope: pack::PackScope, items: &[(&str, &str)]) -> std::collections::BTreeSet<String> {
    let shared = reads_base(pack, scope);
    items
        .iter()
        .filter(|(p, _)| is_rule(p) && (shared || waits(pack, p)))
        .map(|(p, _)| p.to_string())
        .collect()
}

/// A pre-upgrade sidecar can contain a user's draft. Retire a tracked sidecar
/// without overwriting either its bytes or a previous intake. A collision,
/// unreadable file or link leaves the original and its pending entry intact.
pub(crate) fn retire_pending(pack: &Path, rel: &str) -> bool {
    if !activation::enabled(pack) {
        return false;
    }
    if !is_rule(rel) {
        return false;
    }
    let from = format!("{rel}.new");
    let Ok(text) = read(pack, &from) else {
        return false;
    };
    let to = format!(
        "round/_incoming/legacy-{}-{}",
        pack::content_hash_pub(&text),
        rel.replace('/', "-")
    );
    if pack::sidecar_path_gate(pack, &to).is_err() {
        return false;
    }
    crate::repair::exchange::place_no_replace(&pack.join(from), &pack.join(&to)).is_ok()
        && read(pack, &to).as_ref() == Ok(&text)
}

const HANDOVER: &str = "round/_archive/rules-handover.json";

/// Keeps this version's original rule texts beside a pack whose own differ. What stands under the name is never written over, and
/// whatever goes wrong here is recorded once and never ends the install: the pack holds more than rules.
pub(crate) fn stage_defaults(
    pack: &Path,
    scope: pack::PackScope,
    version: &str,
    items: &[(&str, &str)],
) -> Result<(), String> {
    // asked before a missing rule file is filled up or left out
    if may_link(pack, scope) {
        older::settle_whose(pack);
    }
    let Err(why) = hand_over(pack, scope, version, items) else {
        return Ok(());
    };
    let name = format!("round/_incoming/rules-{version}.json");
    let stands = read(pack, &name).map_or_else(|e| e, |t| pack::content_hash_pub(&t));
    let row = serde_json::json!({"version": version, "file": name, "stands": stands, "why": why}).to_string();
    if read(pack, HANDOVER).as_deref() == Ok(row.as_str()) {
        return Ok(());
    }
    eprintln!("[init-pack] ⚠ 새 규칙 원문을 {name} 에 두지 못했습니다(설치는 계속 · 있던 파일은 그대로): {why}");
    if let Err(e) = store(pack, HANDOVER, &row, pack::Place::Replace) {
        eprintln!("[init-pack] ⚠ 위 사실을 {HANDOVER} 에 적지 못했습니다: {e}");
    }
    Ok(())
}

fn hand_over(pack: &Path, scope: pack::PackScope, version: &str, items: &[(&str, &str)]) -> Result<(), String> {
    if !activation::enabled(pack)
        || reads_base(pack, scope)
        || !items
            .iter()
            .any(|(p, text)| preserve(pack, scope, p) && read(pack, p).as_deref() != Ok(*text))
    {
        return Ok(());
    }
    valid_version(version)?;
    let text: Files = items
        .iter()
        .filter(|(p, _)| is_rule(p))
        .map(|(p, s)| (p.to_string(), s.to_string()))
        .collect();
    let input = Incoming {
        version: version.into(),
        files: sums(&text),
        text,
    };
    let rel = format!("round/_incoming/rules-{version}.json");
    let encoded = serde_json::to_string(&input).map_err(|e| e.to_string())?;
    if read(pack, &rel).as_deref() != Ok(encoded.as_str()) {
        store(pack, &rel, &encoded, pack::Place::NoReplace)?;
    }
    Ok(())
}

// A receipt is an integrity record, never permission to change rules. Only the
// renewal pipeline supplies a checked transition. No file, CLI option or env
// variable can stand in for the permanent-line guard.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq)]
struct Receipt {
    v: u8,
    version: String,
    approved_at: u64,
    files: Files,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<Previous>,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    undo: String,
    // Hashes of the latest personal instructions. Their only active text
    // remains in the rule files. Earlier text is kept in the previous archive.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    personal: BTreeMap<String, Personal>,
    // The files whose text the owner approved himself, and by which word of his.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    origin: BTreeMap<String, own::Origin>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq)]
struct Personal {
    file: String,
    digest: String,
    order: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq)]
struct Previous {
    version: String,
    receipt_sha256: String,
}

fn receipt(raw: &str) -> Result<Receipt, String> {
    let r: Receipt = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    valid_version(&r.version)?;
    if r.v != 1 || !r.files.contains_key("soul.md") || !r.files.keys().all(|p| is_rule(p)) {
        return Err("Invalid rule receipt".into());
    }
    Ok(r)
}

fn current(root: &Path) -> Result<(Files, String, Receipt), String> {
    let raw = read(root, APPROVED)?;
    let r = receipt(&raw)?;
    let files = active(root)?;
    if !crate::rules_approved::matches_files(&files,&r.files) {
        return Err("Rules changed since approval".into());
    }
    Ok((files, raw, r))
}

fn archive_path(version: &str) -> Result<String, String> {
    valid_version(version)?;
    Ok(format!("round/_archive/rules-{version}"))
}

fn restore_source(root: &Path, previous: &Previous) -> Result<Files, String> {
    let dir = archive_path(&previous.version)?;
    let raw = read(root, &format!("{dir}/{APPROVED}")).map_err(|e| format!("이전 규칙 파일이 보관함(round/_archive)에 없거나 읽히지 않습니다: {e}"))?;
    if pack::content_hash_pub(&raw) != previous.receipt_sha256 {
        return Err("Archive receipt changed".into());
    }
    let approved = receipt(&raw)?;
    let mut files = Files::new();
    for path in approved.files.keys() {
        files.insert(path.clone(), read(root, &format!("{dir}/{path}"))?);
    }
    if approved.version != previous.version || sums(&files) != approved.files {
        return Err("Archive does not match the previous approved version".into());
    }
    Ok(files)
}

fn keep_exact(root: &Path, path: &str, text: &str) -> Result<(), String> {
    if read(root, path).as_deref() == Ok(text) {
        return Ok(());
    }
    store(root, path, text, pack::Place::NoReplace)
}

fn archive(root: &Path, old: &Files, raw: &str, version: &str) -> Result<Previous, String> {
    let dir = archive_path(version)?;
    let old = &release::as_listed(old, &receipt(raw)?.files);
    for (path, text) in old {
        keep_exact(root, &format!("{dir}/{path}"), text)?;
    }
    let record = format!("{dir}/{APPROVED}");
    let stored = match read(root, &record) {
        Ok(existing) if receipt(&existing)? == receipt(raw)? => existing,
        _ => {
            keep_exact(root, &record, raw)?;
            raw.to_owned()
        }
    };
    let previous = Previous {
        version: version.into(),
        receipt_sha256: pack::content_hash_pub(&stored),
    };
    if restore_source(root, &previous)? != *old {
        return Err("Cannot verify the saved rule set".into());
    }
    Ok(previous)
}

fn lock(root: &Path) -> Result<fs::File, String> {
    let name = ".rules-write.lock";
    pack::sidecar_path_gate(root, name)?;
    if !root.join(name).try_exists().map_err(|e| e.to_string())? {
        store(root, name, "", pack::Place::NoReplace)?;
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = opts.open(root.join(name)).map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|_| "Rule update already in progress".to_string())?;
    Ok(file)
}

fn replace_if(root: &Path, p: &str, expected: &str, next: &str) -> Result<(), String> {
    if read(root, p)? != expected {
        return Err(format!("{p} changed during renewal"));
    }
    if next == expected {
        return Ok(());
    }
    store(root, p, next, pack::Place::Replace)
}

/// R2 records the first approved baseline without replacing any source file.
pub(crate) fn activate(root: &Path, version: &str, expected: &Files) -> Result<(), String> {
    activate_checked(root, version, expected, permanent_guard)
}

fn activate_checked(
    root: &Path,
    version: &str,
    expected: &Files,
    guard: Guard,
) -> Result<(), String> {
    valid_version(version)?;
    if shared_root(root) != root {
        return Err("Only the shared pack owns the rule set".into());
    }
    guard(root, expected, expected)?;
    let _lock = lock(root)?;
    if active(root)? != *expected {
        return Err("The initial rule selection changed".into());
    }
    let proof = Receipt {
        v: 1,
        version: version.into(),
        files: sums(expected),
        approved_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs(),
        reason: "Initial rule set".into(),
        previous: None,
        undo: String::new(),
        personal: BTreeMap::new(),
        origin: BTreeMap::new(),
    };
    store(
        root,
        APPROVED,
        &serde_json::to_string(&proof).map_err(|e| e.to_string())?,
        pack::Place::NoReplace,
    )
}

/// R4 calls this inside the library with a checked candidate. Bind the review to
/// both versions, so no later edit can be folded into an already reviewed change.
pub(crate) fn publish(
    root: &Path,
    before: &Files,
    after: &Files,
    reason: &str,
) -> Result<(), String> {
    transition(root, before, after, reason, permanent_guard)
}

fn permanent_guard(root: &Path, _before: &Files, after: &Files) -> Result<(), String> {
    if !activation::enabled(root) {
        return Err("Living rules are off".into());
    }
    activation::check(root, after).map(|_| ())
}

pub fn undo(root: &Path) -> Result<(), String> {
    undo_checked(root, permanent_guard)
}

type Guard = fn(&Path, &Files, &Files) -> Result<(), String>;

fn undo_checked(root: &Path, guard: Guard) -> Result<(), String> {
    if pack::dept_scope_of(root).is_some()
        && (shared_root(root) != root
            || read(root, APPROVED)
                .and_then(|r| receipt(&r))
                .is_ok_and(|r| r.files.keys().any(|p| root.join(p).is_symlink())))
    {
        return undo_department_links(root, guard);
    }
    // back to the first rule files, or to the text from before an `on`: both belong to the switch being off
    if let Some(pass) = own::go_back(root, guard, false, None)? {
        activation::set_word(root, false, activation::Word::Off(pass))?;
    }
    Ok(())
}

/// A legacy lane may have a leaf symlink instead of its local rule. Never
/// read through that link, and never use shared_root for a repair destination.
fn undo_department_links(root: &Path, guard: Guard) -> Result<(), String> {
    let raw = read(root, APPROVED)?;
    let now = receipt(&raw)?;
    let prior = now.previous.ok_or("No archived lane version")?;
    let files = restore_source(root, &prior)?;
    if !files.keys().eq(now.files.keys()) {
        return Err("Different lane rule inventory".into());
    }
    // Require the permanent check on the entire restored set before touching
    // even the first alias. There is no trusted current text at a link.
    guard(root, &files, &files)?;
    let _lock = lock(root)?;
    if read(root, APPROVED)? != raw {
        return Err("Lane version changed".into());
    }
    let mut aliases = Vec::new();
    for (path, text) in &files {
        let probe = format!("{path}.undo-check");
        pack::sidecar_path_gate(root, &probe)?;
        let dest = root.join(path);
        if dest.is_symlink() {
            aliases.push(path.clone());
        } else if read(root, path)? != *text {
            return Err(format!("Refusing to replace independent changes to {path}"));
        }
    }
    if aliases.is_empty() {
        return Err("No linked rule in this department".into());
    }
    let when = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let archived = read(
        root,
        &format!("{}/{APPROVED}", archive_path(&prior.version)?),
    )?;
    if pack::content_hash_pub(&archived) != prior.receipt_sha256 {
        return Err("Lane archive changed".into());
    }
    let mut restored = receipt(&archived)?;
    if restored.personal != now.personal {
        return Err("The archived lane predates the current owner instructions".into());
    }
    restored.version = when.as_nanos().to_string();
    restored.approved_at = when.as_secs();
    restored.reason = format!(
        "Restored {} over lane link(s): {}",
        prior.version,
        aliases.join(", ")
    );
    let record = serde_json::to_string(&restored).map_err(|e| e.to_string())?;
    for path in aliases {
        let dest = root.join(&path);
        let tmp = format!("{path}.undo-{}", restored.version);
        store(root, &tmp, &files[&path], pack::Place::NoReplace)?;
        pack::sidecar_path_gate(root, &tmp)?;
        if !dest.is_symlink() || read(root, &tmp)? != files[&path] {
            return Err(format!("Lane entry changed at {path}"));
        }
        // A rename over the directory entry replaces the link itself. A copy
        // or an open for writing at dest would instead change the other lane.
        fs::rename(root.join(&tmp), &dest).map_err(|e| e.to_string())?;
    }
    for (path, text) in &files {
        if read(root, path)? != *text {
            return Err(format!("Lane undo mismatch at {path}"));
        }
    }
    replace_if(root, APPROVED, &raw, &record)
}

fn transition(
    root: &Path,
    before: &Files,
    after: &Files,
    reason: &str,
    guard: Guard,
) -> Result<(), String> {
    commit_version(root, before, after, reason, guard, None)
}

// Constructed only in the authenticated owner path. A reason string, a
// writable record or a renewal cannot request this kind of transition.
struct Revision<'a> {
    base: &'a str,
    key: &'a str,
    personal: Personal,
}

/// The daemon supplies its in-memory prompt view, never caller-provided JSON.
/// The exact bytes are bound separately because prompt normalization folds spaces.
fn owner_change(
    root: &Path,
    key: &str,
    words: &str,
    prompt: &crate::repair::owner_origin::PromptView<'_>,
    now: f64,
    guard: Guard,
) -> Result<(), String> {
    if key.is_empty()
        || key.len() > 96
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        || words.trim().is_empty()
        || words.contains(['\n', '\r', '\0'])
    {
        return Err("Expected one personal rule".into());
    }
    let (before, _, approved) = current(root)?;
    let digest = pack::content_hash_pub(words);
    let expected = crate::mission_gate::digest_text(&format!(
        "rules personal {} {key} {digest} {words}",
        approved.version
    ));
    if prompt.origin != "human"
        || prompt.digest != expected
        || prompt.last_typed != Some((expected.as_str(), prompt.at))
        || !(0.0..=crate::repair::owner_origin::QUESTION_LAPSE_SECS as f64)
            .contains(&(now - prompt.at))
    {
        return Err("No matching current owner instruction".into());
    }
    let mut after = before.clone();
    let body = after.get_mut("soul.md").ok_or("Missing shared rules")?;
    let eol = if body.contains("\r\n") { "\r\n" } else { "\n" };
    if let Some(prior) = approved.personal.get(key) {
        if prior.file != "soul.md" {
            return Err("Unexpected personal rule location".into());
        }
        let mut offset = 0;
        let mut found = None;
        for line in body.split_inclusive('\n') {
            let literal = line.trim_end_matches(['\r', '\n']);
            if pack::content_hash_pub(literal) == prior.digest
                && found.replace(offset..offset + literal.len()).is_some()
            {
                return Err("Ambiguous personal instruction".into());
            }
            offset += line.len();
        }
        body.replace_range(found.ok_or("Missing previous personal instruction")?, words);
    } else {
        // An owner may add their own entry, never relabel an existing product
        // passage as personal and subsequently replace it.
        if !body.ends_with('\n') {
            body.push_str(eol);
        }
        body.push_str(words);
        body.push_str(eol);
    }
    commit_version(
        root,
        &before,
        &after,
        "Personal rule revised by its owner",
        guard,
        Some(Revision {
            base: &approved.version,
            key,
            personal: Personal {
                file: "soul.md".into(),
                digest,
                order: expected,
            },
        }),
    )
}

fn commit_version(
    root: &Path,
    before: &Files,
    after: &Files,
    reason: &str,
    guard: Guard,
    revision: Option<Revision<'_>>,
) -> Result<(), String> {
    if shared_root(root) != root
        || !activation::enabled(root)
        || !before.keys().eq(after.keys())
        || after.values().any(|s| s.trim().is_empty())
        || reason.trim().is_empty()
    {
        return Err("Expected the same rule files in the shared pack".into());
    }
    guard(root, before, after)?;
    let _lock = lock(root)?;
    let (disk, raw, old) = current(root)?;
    if disk != *before {
        return Err("Reviewed source is stale".into());
    }
    let mut personal = old.personal.clone();
    if let Some(rev) = revision {
        if rev.base != old.version {
            return Err("This instruction names an earlier version".into());
        }
        personal.insert(rev.key.to_owned(), rev.personal);
    }
    let mut occurrences = BTreeMap::new();
    for (file, body) in after {
        for line in body.lines() {
            *occurrences
                .entry((file, pack::content_hash_pub(line)))
                .or_insert(0usize) += 1;
        }
    }
    for line in personal.values() {
        let count = occurrences
            .entry((&line.file, line.digest.clone()))
            .or_default();
        if *count == 0 {
            return Err("A newer owner instruction must be kept".into());
        }
        *count -= 1;
    }
    if before == after {
        return Ok(());
    }
    let prior = archive(root, before, &raw, &old.version)?;
    archive_sidecars(root, before, &old.version)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let next = Receipt {
        v: 1,
        version: now.as_nanos().to_string(),
        approved_at: now.as_secs(),
        files: sums(after),
        previous: Some(prior),
        personal,
        origin: old.origin.clone(),
        reason: reason.into(),
        undo: "cys rules undo".into(),
    };
    let encoded = serde_json::to_string(&next).map_err(|e| e.to_string())?;
    let saved = archive(root, after, &encoded, &next.version)?;
    own::note_next(root, &saved)?;
    let attempt = (|| {
        for (path, text) in after {
            replace_if(root, path, &before[path], text)?;
        }
        if sums(&active(root)?) != next.files {
            return Err("Rule verification failed".to_owned());
        }
        // Commit point. Until this last placement readers see no new approved version.
        replace_if(root, APPROVED, &raw, &encoded)?;
        current(root)?;
        activation::remember(root, &saved)?;
        Ok(())
    })();
    if let Err(e) = attempt {
        let mut conflicts = Vec::new();
        for (path, text) in before {
            if text == &after[path] || read(root, path).as_ref() == Ok(text) {
                continue;
            }
            if replace_if(root, path, &after[path], text).is_err() {
                conflicts.push(path.clone());
            }
        }
        if read(root, APPROVED).as_ref() != Ok(&raw)
            && replace_if(root, APPROVED, &encoded, &raw).is_err()
        {
            conflicts.push(APPROVED.into());
        }
        if !conflicts.is_empty() {
            return Err(format!("{e}. Restore incomplete: {}", conflicts.join(", ")));
        }
        return Err(e);
    }
    Ok(())
}

/// A candidate only. R4 resolves conflicts, checks permanent lines, and reviews
/// the actual resulting bytes before passing them to publish.
pub fn merge_defaults(previous: &Files, local: &Files, incoming: &Files) -> Result<Files, String> {
    use crate::merge3::{merge3, Merge3Outcome};
    let mut next = local.clone();
    for (path, vendor) in incoming {
        if !is_rule(path) {
            return Err("Not a rule file".into());
        }
        let ours = local
            .get(path)
            .ok_or_else(|| format!("No active file for {path}"))?;
        if ours == vendor {
            continue;
        }
        let base = previous
            .get(path)
            .ok_or_else(|| format!("No verified ancestor for {path}"))?;
        let text = if base == ours {
            vendor.clone()
        } else if base == vendor {
            continue;
        } else {
            match merge3(base, ours, vendor) {
                Merge3Outcome::Clean(result) => result,
                Merge3Outcome::Conflict(_) => return Err(format!("Conflicting edits in {path}")),
            }
        };
        next.insert(path.clone(), text);
    }
    Ok(next)
}

fn archive_sidecars(root: &Path, originals: &Files, version: &str) -> Result<(), String> {
    let archive = archive_path(version)?;
    for path in originals.keys() {
        let name = format!("{path}.new");
        let dst = format!("{archive}/{name}");
        pack::sidecar_path_gate(root, &name)?;
        if !root.join(&name).try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        let bytes = read(root, &name)?;
        pack::sidecar_path_gate(root, &dst)?;
        crate::repair::exchange::place_no_replace(&root.join(&name), &root.join(&dst))
            .map_err(|e| format!("{e:?}"))?;
        if read(root, &dst)? != bytes {
            return Err(format!("Changed input {name}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod publication_tests {
    use super::*;

    const ROLE: &str = "directives/WORKER_DIRECTIVE.md";

    fn initial(case: &str) -> (PathBuf, Files) {
        let root = super::tests::fixture(case);
        let files = active(&root).unwrap();
        assert!(activate(&root, "1.0.0", &files).is_err());
        activate_checked(&root, "1.0.0", &files, fixture_guard).unwrap();
        (root, files)
    }
    // In-process test fixture only. There is no production route to this check.
    fn fixture_guard(_: &Path, before: &Files, after: &Files) -> Result<(), String> {
        if before["soul.md"] != after["soul.md"] {
            return Err("Protected line".into());
        }
        Ok(())
    }

    #[test]
    fn upgrade_input_is_separate_and_undo_verifies_the_original_bytes() {
        let (root, before) = initial("publish");
        let vendor = "Updated\r\n";
        let items = [(ROLE, vendor)];
        stage_defaults(&root, pack::PackScope::Base, "1.0.1", &items).unwrap();
        let input = incoming(&root, "1.0.1").unwrap();
        assert_eq!(input[ROLE], vendor);
        assert_eq!(active(&root).unwrap(), before);
        let after = merge_defaults(&before, &before, &input).unwrap();
        assert!(publish(&root, &before, &after, "upgrade").is_err());
        assert!(!root.join("round/_archive").exists());
        fs::write(root.join(format!("{ROLE}.new")), "Older input").unwrap();
        transition(&root, &before, &after, "upgrade", fixture_guard).unwrap();
        assert_eq!(active(&root).unwrap(), after);
        assert!(!root.join(format!("{ROLE}.new")).exists());
        let retired = root.join("round/_archive/rules-1.0.0");
        assert_eq!(
            fs::read_to_string(retired.join(ROLE)).unwrap(),
            before[ROLE]
        );
        assert_eq!(
            fs::read_to_string(retired.join(format!("{ROLE}.new"))).unwrap(),
            "Older input"
        );
        assert!(undo(&root).is_err());
        undo_checked(&root, fixture_guard).unwrap();
        let (restored, _, proof) = current(&root).unwrap();
        assert_eq!(restored, before);
        assert_eq!(proof.files, sums(&before));
        assert_eq!(proof.undo, "cys rules undo");
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn department_undo_replaces_the_link_and_never_changes_the_other_lane() {
        let (root, old) = initial("linked-undo");
        let mut revised = old.clone();
        revised.insert(ROLE.into(), "New version".into());
        transition(&root, &old, &revised, "renew", fixture_guard).unwrap();
        let lane = root.with_file_name("pack-dept-one");
        fs::rename(&root, &lane).unwrap();
        let other = lane.with_file_name("pack-dept-two");
        fs::create_dir_all(other.join("directives")).unwrap();
        let target = other.join(ROLE);
        let link = lane.join(ROLE);
        fs::rename(&link, &target).unwrap();
        let untouched = fs::read(&target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&target, &link).unwrap();
        undo_checked(&lane, fixture_guard).unwrap();
        assert!(!link.is_symlink());
        assert_eq!(fs::read(&target).unwrap(), untouched);
        assert_eq!(read(&lane, ROLE).unwrap(), old[ROLE]);
        let restored = receipt(&read(&lane, APPROVED).unwrap()).unwrap();
        assert_eq!(restored.files, sums(&old));
        assert!(restored.reason.contains("link"));
    }

    #[test]
    fn a_tampered_archive_or_changed_active_file_cannot_be_restored_over() {
        let (root, before) = initial("drift");
        let mut after = before.clone();
        after.insert(ROLE.into(), "Reviewed".into());
        transition(&root, &before, &after, "upgrade", fixture_guard).unwrap();
        let old = root.join("round/_archive/rules-1.0.0");
        fs::write(old.join(ROLE), "Changed").unwrap();
        assert!(undo_checked(&root, fixture_guard).is_err());
        assert_eq!(current(&root).unwrap().0, after);
        fs::write(old.join(ROLE), &before[ROLE]).unwrap();
        fs::write(root.join(ROLE), "New owner edit").unwrap();
        // ruling G4 (A7372): the approved set goes back, his edit stays as it is and waits
        undo_checked(&root, fixture_guard).unwrap();
        assert_eq!(own::approved(&root).unwrap().0, before);
        assert_eq!(active(&root).unwrap()[ROLE], "New owner edit");
    }

    #[test]
    fn conflicting_edits_and_protected_lines_leave_no_partial_version() {
        let (root, old) = initial("deny");
        let mut ours = old.clone();
        ours.insert(ROLE.into(), "My text\n".into());
        let mut next = old.clone();
        next.insert(ROLE.into(), "Other text\n".into());
        assert!(merge_defaults(&old, &ours, &next).is_err());
        next.insert("soul.md".into(), "Changed\r\n".into());
        assert!(transition(&root, &old, &next, "change", fixture_guard).is_err());
        assert_eq!(current(&root).unwrap().0, old);
        assert!(!root.join("round/_archive").exists());
    }

    #[test]
    fn approved_defaults_merge_without_erasing_a_local_edit() {
        let (root, old) = initial("merge");
        let mut base = old.clone();
        base.insert(ROLE.into(), "Old\nshared\nend\n".into());
        let mut ours = base.clone();
        ours.insert(ROLE.into(), "Old\nshared\nlocal\n".into());
        let mut new = base.clone();
        new.insert(ROLE.into(), "Revised\nshared\nend\n".into());
        assert_eq!(
            merge_defaults(&base, &ours, &new).unwrap()[ROLE],
            "Revised\nshared\nlocal\n"
        );
        assert!(transition(&root, &ours, &new, "stale", fixture_guard).is_err());
        assert_eq!(for_delivery(&root).unwrap(), old);
    }

    #[test]
    fn pending_draft_survives_retirement_and_tampered_input_is_refused() {
        let (root, old) = initial("pending");
        stage_defaults(&root, pack::PackScope::Base, "2", &[(ROLE, "release")]).unwrap();
        let draft = "edited draft";
        fs::write(root.join(format!("{ROLE}.new")), draft).unwrap();
        assert!(retire_pending(&root, ROLE));
        assert_eq!(
            read(
                &root,
                &format!(
                    "round/_incoming/legacy-{}-directives-WORKER_DIRECTIVE.md",
                    pack::content_hash_pub(draft)
                )
            )
            .unwrap(),
            draft
        );
        let path = root.join("round/_incoming/rules-2.json");
        fs::write(
            &path,
            fs::read_to_string(&path)
                .unwrap()
                .replace("release", "modified"),
        )
        .unwrap();
        assert!(incoming(&root, "2").is_err());
        assert_eq!(for_delivery(&root).unwrap(), old);
    }

    #[test]
    fn malformed_receipt_does_not_enrol_a_new_lane_or_authorize_delivery() {
        let root = super::tests::fixture("broken");
        fs::write(root.join(APPROVED), "not a receipt").unwrap();
        let lane = root.with_file_name("pack-dept-example");
        assert_eq!(shared_root(&lane), lane);
        assert!(!linked(&lane, pack::PackScope::Dept));
        assert!(for_delivery(&root).is_err());
        assert!(undo(&root).is_err());
        assert_eq!(active(&root).unwrap()[ROLE], "Current\n");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn link_cannot_redirect_seed_renewal_or_undo() {
        let (root, before) = initial("link");
        let lane = root.with_file_name("pack-dept-linked");
        fs::create_dir(&lane).unwrap();
        let shared = root.join("directives");
        let link = lane.join("directives");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&shared, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&shared, &link).unwrap();
        let missing = "directives/ABSOLUTE_RULES_FULL.md";
        assert!(preserve(&lane, pack::PackScope::Dept, missing));
        assert!(store(&lane, missing, "wrong", pack::Place::NoReplace).is_err());
        assert!(!root.join(missing).exists());
        let mut after = before.clone();
        after.insert(ROLE.into(), "New text".into());
        transition(&root, &before, &after, "upgrade", fixture_guard).unwrap();
        let file = root.join(ROLE);
        let outside = root.with_file_name("external.md");
        fs::rename(&file, &outside).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &file).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&outside, &file).unwrap();
        // A byte-identical destination must not make a link eligible for rollback.
        assert!(undo_checked(&root, fixture_guard).is_err());
        assert!(transition(&root, &after, &before, "renew", fixture_guard).is_err());
        assert_eq!(fs::read_to_string(outside).unwrap(), "New text");
        assert!(file.is_symlink());
    }
}

#[cfg(all(test, any(unix, windows)))]
#[test]
fn unapproved_lane_does_not_seed_through_a_linked_parent() {
    let base = std::env::temp_dir().join(format!("shared-fixture-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let head = base.join("pack");
    let lane = base.join("pack-dept-example");
    let common = head.join("directives");
    fs::create_dir_all(&common).unwrap();
    fs::create_dir(&lane).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&common, lane.join("directives")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&common, lane.join("directives")).unwrap();
    assert!(!linked(&lane, pack::PackScope::Dept));
    let rel = "directives/ABSOLUTE_RULES_FULL.md";
    assert!(
        preserve(&lane, pack::PackScope::Dept, rel),
        "unsafe path reached the factory seed writer"
    );
    assert_eq!(fs::read_dir(common).unwrap().count(), 0);
}

#[cfg(test)]
mod owner_history_tests {
    use super::*;

    // A disposable pack only. Authorization is supplied by the caller in this
    // fixture, never inferred from a sidecar, a username or a command-line flag.
    fn fixture_check(_: &Path, _: &Files, _: &Files) -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn last_owner_word_wins_and_ordinary_undo_cannot_restore_the_superseded_word() {
        let root = super::tests::fixture("owner-order");
        let first = active(&root).unwrap();
        activate_checked(&root, "owner-first", &first, fixture_check).unwrap();
        use crate::repair::owner_origin::PromptView;
        let say = |words: &str, origin: &str, version: &str| {
            let digest = crate::mission_gate::digest_text(&format!(
                "rules personal {version} reports {} {words}",
                pack::content_hash_pub(words)
            ));
            let p = PromptView {
                digest: &digest,
                origin,
                at: 90.0,
                question: None,
                named_docs: &[],
                last_human: Some((&digest, 90.0)),
                last_typed: Some((&digest, 90.0)),
                named_numbers: &[],
            };
            owner_change(&root, "reports", words, &p, 91.0, fixture_check)
        };
        say("Use short reports.", "human", "owner-first").unwrap();
        let (prior, _, r) = current(&root).unwrap();
        assert!(say("Use long reports.", "machine", &r.version).is_err());
        say("Use long reports.", "human", &r.version).unwrap();
        let mut last = first.clone();
        last.insert("soul.md".into(), "Shared\r\nUse long reports.\r\n".into());
        assert_eq!(for_delivery(&root).unwrap(), last);
        assert_eq!(
            read(
                &root,
                &format!("{}/soul.md", archive_path(&r.version).unwrap())
            )
            .unwrap(),
            prior["soul.md"]
        );
        assert!(say("Use short reports.", "human", &r.version).is_err());
        assert!(transition(
            &root,
            &last,
            &prior,
            "Owner changed a personal rule",
            fixture_check
        )
        .is_err());
        assert!(
            undo_checked(&root, fixture_check).is_err(),
            "ordinary undo restored an older owner instruction"
        );
        assert_eq!(for_delivery(&root).unwrap(), last);
        #[cfg(any(unix, windows))]
        {
            let lane = root.with_file_name("pack-dept-personal");
            fs::rename(&root, &lane).unwrap();
            let protected = lane.with_file_name("untouched-owner-file");
            let leaf = lane.join("soul.md");
            fs::rename(&leaf, &protected).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&protected, &leaf).unwrap();
            #[cfg(windows)]
            std::os::windows::fs::symlink_file(&protected, &leaf).unwrap();
            assert!(
                undo_checked(&lane, fixture_check).is_err(),
                "link recovery reverted a newer personal instruction"
            );
            assert_eq!(fs::read_to_string(&protected).unwrap(), last["soul.md"]);
        }
    }
}

#[cfg(test)]
#[path = "living_rules/activation_tests.rs"]
mod activation_tests;
#[cfg(test)]
#[path = "living_rules/handover_tests.rs"]
mod handover_tests;

#[cfg(test)]
#[path = "living_rules/update_tests.rs"]
mod update_tests;

/// Only a byte-identical occurrence in the shipped file can be counted as ours.
/// Consume each occurrence once. Preserve additional copies, endings and order.
/// The lines the renewal wrote (R4) come along under `RENEWED`, one "file<TAB>line" each: they are ours as well.
pub fn personal_lines(files: &Files) -> Files {
    let mut own = personal_against(&release::plain(files).unwrap_or_else(|_|files.clone()));
    own.remove(RENEWED);
    let ours: std::collections::BTreeSet<(&str, &str)> =
        files.get(RENEWED).map(|t| t.lines().filter_map(|l| l.split_once('\t')).collect()).unwrap_or_default();
    if !ours.is_empty() {
        for (file, text) in own.iter_mut() {
            *text = text.split_inclusive('\n').filter(|l| !ours.contains(&(file.as_str(), l.trim_end_matches(['\r', '\n'])))).collect();
        }
        own.retain(|_, t| !t.is_empty());
    }
    own
}
/// The lines of `body` that `known` does not hold, each as often as it stands there more. How a line ends makes no difference: an editor
/// on Windows writes its own line ends. The lines come back as they stand in `body`.
fn lines_beyond(known: &str, body: &str) -> String {
    beyond(known, body).into_iter().map(|(_, line)| line).collect()
}
/// The same, each with its place in `body`, counted from 0.
fn beyond<'a>(known: &str, body: &'a str) -> Vec<(usize, &'a str)> {
    let mut counts = BTreeMap::new();
    for line in known.split_inclusive('\n') {
        *counts.entry(line.trim_end_matches(['\r', '\n'])).or_insert(0usize) += 1;
    }
    let mut own = Vec::new();
    for (at, line) in body.split_inclusive('\n').enumerate() {
        match counts.get_mut(line.trim_end_matches(['\r', '\n'])) {
            Some(n) if *n > 0 => *n -= 1,
            _ => own.push((at, line)),
        }
    }
    own
}
fn personal_against(files: &Files) -> Files {
    let mut result = Files::new();
    for (path, body) in files {
        let vendor = pack::PACK_ALL
            .iter()
            .find(|(p, _)| *p == path.as_str())
            .map_or("", |(_, text)| *text);
        let vendor = if body != vendor {
            release::TEXT
                .iter()
                .find(|(p, _)| *p == path)
                .map_or(vendor, |(_, t)| *t)
        } else {
            vendor
        };
        if body == vendor {
            continue;
        }
        let own = lines_beyond(vendor, body);
        if !own.is_empty() {
            result.insert(path.clone(), own);
        }
    }
    result
}
