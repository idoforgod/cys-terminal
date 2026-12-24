//! What earlier releases shipped. Asked at the switch-over and nowhere else: there a line of a rule file that is not in today's text is the
//! user's word, unless one of our releases carried it in the same file (0156-OLDLINES). Afterwards a line he approves is his, whoever
//! wrote it first.
use super::*;
use std::collections::BTreeSet;

/// Per rule file the lines of every release, each as the first 16 hex digits of the sha256 of the line without blanks at its end.
const TABLE: &str = include_str!("older.txt");
/// These lines, for the user. His whole files stand in the archive of the switch-over.
pub(super) const LIST: &str = "round/_archive/rules-older-lines.txt";
/// An old line of ours that stays above a line of his says so wherever it is read: in the file, in the start text and in the list.
pub(super) const MARK: &str = " (예전 버전의 문장입니다. 지금 규칙과 다르면 지금 규칙을 따릅니다)";

fn shipped_once(files: &[&str]) -> BTreeSet<&'static str> {
    let parts = TABLE.split('@').filter_map(|part| part.split_once('\n'));
    parts.filter(|(file, _)| files.contains(&file.trim_end())).flat_map(|(_, rows)| rows.lines()).collect()
}

/// The same for one rule file. The first department puts the CEO's part into the head's sheet.
fn shipped_in(file: &str) -> BTreeSet<&'static str> {
    let head: &[&str] = if file == pack::MASTER_DIRECTIVE_REL { &[release::CEO, "directives/CEO_OVERLAY.md"] } else { &[] };
    shipped_once(&[head, &[file]].concat())
}

/// The word he chose for the address: what stands behind `오너 호칭:` in a line of his old file. A sentence that a release of ours carried
/// there is not his, though one of them looks like a filled field.
fn address(soul: &str) -> Option<String> {
    let ours = shipped_once(&["soul.md"]);
    let his = soul.lines().filter(|line| !line.trim_end().ends_with(MARK) && !ours.contains(&pack::content_hash_pub(line.trim_end())[..16]));
    let field = his.filter_map(|line| line.trim_start_matches(['-', '*', ' ']).strip_prefix("오너 호칭")?.split_once(':'));
    // 44 releases have "(제품 출하 기본값)" before the colon, and told him to change the word in that line
    let named = |gap: &str| gap.is_empty() || gap.starts_with('(') && gap.ends_with(')');
    let mut words = field.filter(|(gap, _)| named(gap.trim_matches(['*', ' ']))).map(|(_, word)| word.replace("**", ""));
    words.find(|word| !word.trim().is_empty()).map(|word| word.trim().to_owned())
}
/// It goes into the field of the new sheet, which says that no other line counts (0156-ADDRESS). A department that has rules of its own
/// and no word in them takes the word of the base: it is the same user.
pub(super) fn fill_address(root: &Path, old: &Files, next: &mut Files) {
    let base = || address(&read(&base_of(root)?, "soul.md").ok()?);
    if let (Some(word), Some(sheet)) = (old.get("soul.md").and_then(|text| address(text)).or_else(base), next.get_mut("soul.md")) {
        *sheet = sheet.replacen("Preferred address [ ].", &format!("Preferred address [{word}]."), 1);
    }
}

/// His lines per file, in his order and his bytes, and one row "file:line<TAB>text" for each old line of ours. Of these only the one
/// directly above a line of his stays, so that half a sentence keeps its other half; in a table its head and the row under it (CEO A7771).
/// A line without a word says nothing and stays beside his.
pub(super) fn apart(old: &Files) -> Result<(Files, String), String> {
    let mut today = release::original();
    if release::head(old).is_some() {
        release::compose(&mut today)?;
    }
    let (mut own, mut list) = (Files::new(), String::new());
    for (file, body) in old {
        // a rule file that this version does not ship stays as it is
        let Some(now) = today.get(file) else {
            own.insert(file.clone(), body.clone());
            continue;
        };
        let ours = shipped_in(file);
        let mut more = beyond(now, body);
        let blank = |line: &str| line.trim().is_empty();
        let is_his = |line: &str| !blank(line) && !ours.contains(&pack::content_hash_pub(line.trim_end())[..16]);
        let his: BTreeSet<usize> = more.iter().filter(|(_, line)| is_his(line)).map(|(at, _)| *at).collect();
        let row: Vec<bool> = body.lines().map(|line| line.trim_start().starts_with('|')).collect();
        let above = |at: usize| match (0..=at).rev().take_while(|&i| row[i]).last() {
            Some(top) => [top, at.min(top + 1)],
            None => [at.saturating_sub(1), at],
        };
        let beside: BTreeSet<usize> = his.iter().flat_map(|at| above(*at)).collect();
        // a code block with a line of his in it keeps both fences, and of any other none is left standing alone
        let fences: Vec<usize> = body.lines().enumerate().filter(|(_, line)| line.trim_start().starts_with("```")).map(|(at, _)| at).collect();
        let framed: BTreeSet<usize> = fences.chunks(2).filter(|ends| his.range(ends[0]..=ends[ends.len() - 1]).next().is_some()).flatten().copied().collect();
        more.extend(body.split_inclusive('\n').enumerate().filter(|(at, _)| framed.contains(at)));
        more.sort();
        more.dedup();
        let mut text = String::new();
        for (at, line) in more {
            let near = his.contains(&(at + 1)) || at > 0 && his.contains(&(at - 1));
            let (fence, above) = (fences.contains(&at), beside.contains(&at));
            let stays = above && !fence;
            if his.contains(&at) || framed.contains(&at) || !fence && (near || above) && !line.contains(char::is_alphanumeric) {
                text.push_str(line);
            } else if !blank(line) {
                let bare = line.trim_end_matches(['\r', '\n']);
                let told = format!("{bare}{}", if stays { MARK } else { "" });
                list.push_str(&format!("{file}:{}\t{told}\n", at + 1));
                if stays {
                    text.push_str(&(told + &line[bare.len()..]));
                }
            }
        }
        if !his.is_empty() {
            own.insert(file.clone(), text);
        }
    }
    Ok((own, list))
}

/// Written before the first rule file. The same set before the switch-over gives the same list, also at a second try.
pub(super) fn tell(root: &Path, archive: &str, list: &str) -> Result<(), String> {
    if list.is_empty() {
        return Ok(());
    }
    let head = format!(
        "예전 버전이 같은 파일에 넣었던 문장이라, 새 규칙으로 바꿀 때 주인님의 규칙으로 옮기지 않은 줄입니다(파일:줄 번호). 바꾸기 전 파일은 {archive} 폴더에 통째로 있습니다.\n\
         한 줄을 다시 쓰시려면 그 줄을 그 규칙 파일 끝에 적고, 자비스에게 '<파일> 승인'이라고 말씀하시면 됩니다.\n"
    );
    store(root, LIST, &(head + list), pack::Place::Replace)
}

/// A stop in the middle of the first switch-over leaves files of two sets. Then the set from before it counts: in this mixture the living
/// text itself would pass for the user's words.
pub(super) fn begun(root: &Path, disk: &Files) -> Option<Files> {
    switched(root).into_iter().find_map(|(old, next)| {
        let of_these = |(file, text): (&String, &String)| old.get(file) == Some(text) || next.get(file) == Some(text);
        (*disk != old && disk.len() == old.len() && disk.iter().all(of_these)).then_some(old)
    })
}

/// The same for a pack that will not finish it, because it reads the head office's by now or is switched off: the files from before it.
/// Beside them what stands there. None = nothing is half done.
pub(super) fn half_done(root: &Path) -> Option<(Files, Files)> {
    if fs::symlink_metadata(root.join(APPROVED)).is_ok() || activation::has_snapshot(root) {
        return None;
    }
    let disk = read_files(root, root).ok()?;
    Some((begun(root, &disk)?, disk))
}

/// Puts them back. The caller holds the lock.
pub(super) fn take_back(root: &Path) -> Result<(), String> {
    let Some((old, disk)) = half_done(root) else { return Ok(()) };
    old.iter().try_for_each(|(file, text)| replace_if(root, file, &disk[file], text))
}

/// Every switch-over that this pack began, out of its archives: the set from before it and the new one.
fn switched(root: &Path) -> Vec<(Files, Files)> {
    let set = |version: String| {
        let raw = read(root, &format!("{}/{APPROVED}", archive_path(&version).ok()?)).ok()?;
        restore_source(root, &Previous { version, receipt_sha256: pack::content_hash_pub(&raw) }).ok()
    };
    let dirs = fs::read_dir(root.join("round/_archive")).into_iter().flatten().flatten();
    dirs.filter_map(|dir| {
        let key = dir.file_name().to_str()?.strip_prefix("rules-old-")?.to_owned();
        Some((set(format!("old-{key}"))?, set(format!("start-{key}"))?))
    })
    .collect()
}

/// Whose rules a department reads while both switches are on (0156-DEPTLINE): "own" = a line of his stands in its files that the head office
/// does not deliver, "shared" = none does. The receipt is never asked, so an edit of it selects no other source.
const WHOSE: &str = "round/_archive/rules-whose";

/// No answer there, or a damaged one: asked again. Where nobody can tell, the department keeps its own files: no line of his is dropped.
pub(super) fn own_rules(pack: &Path) -> bool {
    match read(pack, WHOSE).as_deref() {
        Ok("own") => true,
        Ok("shared") => false,
        _ => his_alone(pack).unwrap_or(true),
    }
}

/// Keeps the answer before the first file changes, so it cannot turn while files of two sets stand there. "own" is for good. "shared" is
/// for as long as the department reads the head office's: a line that anybody types there later does not take it out.
pub(super) fn settle_whose(pack: &Path) {
    let said = read(pack, WHOSE).unwrap_or_default();
    if pack::dept_scope_of(pack).is_none() || said == "own" || said == "shared" && may_link(pack, pack::PackScope::Dept) {
        return;
    }
    let Some(own) = his_alone(pack) else { return };
    let word = if own { "own" } else { "shared" };
    if said != word {
        let _ = store(pack, WHOSE, word, pack::Place::Replace);
    }
}

/// Does a line of his stand in the rule files of this department that the head office does not deliver? Asked of the set from before the
/// switch-over: afterwards the living text itself would pass for his. None = a rule file or the list cannot be read.
pub(super) fn his_alone(pack: &Path) -> Option<bool> {
    if !has_rule_files(pack) {
        return Some(false);
    }
    let disk = read_files(pack, pack).ok()?;
    let before: Vec<Files> = if enrolled(pack) {
        let sets = switched(pack);
        // only the list: `own::approved` asks where this pack reads, and that is this question again
        let now = read(pack, APPROVED).and_then(|raw| receipt(&raw)).ok()?;
        // no proof of the first set, or a line that he approved since; an `off` lists the first files again, and they are no word of his
        if !sets.iter().any(|(old, next)| sums(next) == now.files || sums(old) == now.files) {
            return Some(true);
        }
        sets.into_iter().map(|(old, _)| old).collect()
    } else {
        vec![begun(pack, &disk).unwrap_or(disk)]
    };
    let delivered = |base: PathBuf| own::approved(&base).map(|(files, ..)| files).or_else(|_| read_files(&base, &base));
    let base = base_of(pack).and_then(|base| release::bare(&delivered(base).ok()?).ok()).unwrap_or_default();
    let sets = [release::original(), activation::shipped(), base];
    let stamp = pack::dept_identity_stamp(pack::dept_scope_of(pack).as_deref());
    Some(before.iter().flatten().any(|(file, text)| {
        // the CEO's template reaches no seat of a department
        if file == release::CEO || file == "soul.md" && as_seeded(pack, text) {
            return false;
        }
        let ours = shipped_in(file);
        let known: BTreeSet<&str> = sets.iter().filter_map(|set| set.get(file)).flat_map(|t| t.lines()).chain(stamp.lines()).map(str::trim_end).collect();
        let is_his = |line: &str| !line.is_empty() && !known.contains(line) && !ours.contains(&pack::content_hash_pub(line)[..16]);
        text.lines().any(|line| is_his(line.trim_end()))
    }))
}

/// The program makes the soul file of a department out of the head office's of that moment, his lines there included, and writes its sum
/// down. As long as nobody touched it since, nothing in it is his word for this department.
fn as_seeded(pack: &Path, soul: &str) -> bool {
    let rows = read(pack, pack::MERGE_AUDIT_FILE).unwrap_or_default();
    let mut rows = rows.lines().filter_map(|row| serde_json::from_str::<serde_json::Value>(row).ok());
    rows.any(|row| row["action"] == "seed-from-base" && row["file"] == "soul.md" && row["after_sha256"] == pack::content_hash_pub(soul))
}
