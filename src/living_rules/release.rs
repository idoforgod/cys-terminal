//! Install input only. All delivery reads the verified files in the pack.
//! The ordinary installer still seeds the original files when disabled.
use super::*;

macro_rules! embedded {
    ($($path:literal),+) => { &[$(($path,include_str!(concat!("defaults/",$path)))),+] };
}
pub(super) const TEXT: &[(&str, &str)] = embedded!(
    "soul.md",
    "directives/ABSOLUTE_RULES.md",
    "directives/CEO_TEMPLATE.md",
    "directives/CSO_DIRECTIVE.md",
    "directives/MASTER_DIRECTIVE.md",
    "directives/OVERSEER_DIRECTIVE.md",
    "directives/REVIEWER_DIRECTIVE.md",
    "directives/WORKER_DIRECTIVE.md"
);

pub(super) fn original() -> Files {
    pack::PACK_ALL
        .iter()
        .filter(|(p, _)| is_rule(p))
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect()
}
pub(super) fn defaults() -> Files {
    let mut files = original();
    for &(path, text) in TEXT {
        files.insert(path.into(), text.into());
    }
    files
}

// The old supplements are already represented by the new sheets. Retain
// them on disk for OFF. Never inject their previous contents a second time.
pub(super) fn project_supplements(files: &mut Files) {
    let personal = personal_lines(files);
    for path in [
        "directives/MASTER_13B_DETAIL.md",
        "directives/RSI_LEARNING_DIRECTIVE.md",
    ] {
        if let Some(own) = personal.get(path) {
            files.insert(path.into(), own.clone());
        } else {
            files.remove(path);
        }
    }
}

#[test]
fn every_change_to_the_pre_activation_rules_requires_reconciliation() {
    let old = original();
    let mut count = 0;
    for line in include_str!("before.sha256").lines() {
        let (hash, path) = line.split_once("  ").unwrap();
        assert!(TEXT.iter().any(|(p, _)| *p == path));
        assert_eq!(pack::content_hash_pub(&old[path]),hash,
            "{path} changed. Carry the change into the living rules or document the exclusion with the updated hash.");
        count += 1;
    }
    assert_eq!(count, TEXT.len());
}

pub(super) const CEO: &str = "directives/CEO_TEMPLATE.md";
pub(super) const UNKNOWN_HEAD: &str = "Unrecognized master composition";
pub(super) fn plain(files: &Files) -> Result<Files, String> {
    if let Some(header) = head(files) {
        let template = files.get(CEO).and_then(|s| pack::split_ceo(s)).ok_or("Missing composition template")?;
        if !header.lines().eq(template.0.lines()) {
            return Err(UNKNOWN_HEAD.into());
        }
    }
    bare(files)
}
/// The CEO's part of the head's sheet, once a first department has put it there.
pub(super) fn head(files: &Files) -> Option<&str> {
    Some(pack::split_ceo(files.get(pack::MASTER_DIRECTIVE_REL)?)?.0)
}

/// The same whatever release the CEO's part is from: an update renews the template and leaves the head's sheet. Only for the set from
/// before the switch-over, whose lines are looked at one by one or whose bytes an archive has proven.
pub(super) fn bare(files: &Files) -> Result<Files, String> {
    let mut view = files.clone();
    if let Some((_, body)) = files.get(pack::MASTER_DIRECTIVE_REL).and_then(|s| pack::split_ceo(s)) {
        if body.trim().is_empty() || pack::split_ceo(body).is_some() {
            return Err(UNKNOWN_HEAD.into());
        }
        view.insert(pack::MASTER_DIRECTIVE_REL.into(), body.into());
    }
    Ok(view)
}

pub(super) fn compose(files: &mut Files) -> Result<(), String> {
    let (header, _) = files
        .get(CEO)
        .and_then(|s| pack::split_ceo(s))
        .ok_or("Missing composition template")?;
    let body = files
        .get(pack::MASTER_DIRECTIVE_REL)
        .ok_or("Missing master")?;
    files.insert(
        pack::MASTER_DIRECTIVE_REL.into(),
        format!("{header}{}{body}", pack::CEO_SEPARATOR),
    );
    Ok(())
}

/// CEO row 76, F7. The master directive has two forms, and the first department changes one into the other without a new approval. A
/// set out of an approval or an archive, in the form that this pack has now.
pub(super) fn as_the_pack_has_it(root: &Path, files: Files) -> Files {
    let Ok(mut now) = plain(&files) else { return files };
    if pack::ceo_promoted_in(root) && compose(&mut now).is_err() {
        return files;
    }
    now
}

/// The other way round: the files of the pack in the form that this list names, so that a version is archived once and as listed.
pub(super) fn as_listed(files: &Files, list: &Files) -> Files {
    let named = |set: &Files| list.get(pack::MASTER_DIRECTIVE_REL) == sums(set).get(pack::MASTER_DIRECTIVE_REL);
    if named(files) {
        return files.clone();
    }
    let Ok(bare) = plain(files) else { return files.clone() };
    let mut whole = bare.clone();
    let made = compose(&mut whole).is_ok();
    [Some(bare), made.then_some(whole)].into_iter().flatten().find(|set| named(set)).unwrap_or_else(|| files.clone())
}

// Examine the actual files, before the renderer can supply any missing text.
pub(crate) fn seal(files: &Files, lane: &str) -> Result<(), String> {
    let plain = plain(files)?;
    let core = plain
        .get("directives/ABSOLUTE_RULES.md")
        .ok_or("Missing absolute rules")?;
    let master = plain
        .get(pack::MASTER_DIRECTIVE_REL)
        .ok_or("Missing master")?;
    let mut faults = permanent::Faults::new();
    permanent::role(lane, "worker", core, &mut faults)?;
    permanent::role(lane, "master", &format!("{core}\n{master}"), &mut faults)?;
    if faults.is_empty() {
        Ok(())
    } else {
        Err("A permanent rule changed".into())
    }
}
