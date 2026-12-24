//! Silent first-start enrollment. Only release files supply defaults. The
//! settings, archive, and retry record are never delivery sources on success.
use super::*;
const SWITCH: &str = ".living-rules";
const MACHINE: &str = "living-rules";
const LEDGER: &str = "round/_archive/rules-activation.json";
pub(super) const GOOD: &str = "round/_archive/rules-last-good.json";

fn machine_dir() -> PathBuf {
    crate::home_dir().join(".cys")
}
fn word(root: &Path, name: &str) -> Result<Option<bool>, String> {
    match fs::symlink_metadata(root.join(name)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => match read(root, name)?.as_str() {
            "on" | "on\n" | "on\r\n" => Ok(Some(true)),
            "off" | "off\n" | "off\r\n" => Ok(Some(false)),
            _ => Err("invalid-setting".into()),
        },
    }
}
pub(super) fn settings_at(pack: &Path, dir: &Path) -> Result<bool, String> {
    match word(pack, SWITCH)? {
        Some(local) => Ok(local),
        None => Ok(word(dir, MACHINE)?.unwrap_or(true)),
    }
}
pub fn enabled(pack: &Path) -> bool {
    settings_at(pack, &machine_dir()).unwrap_or(false)
}
pub fn status(pack: &Path) -> String {
    let label = |x| match x {
        Ok(Some(true)) => "on",
        Ok(Some(false)) => "off",
        Ok(None) => "unset",
        Err(_) => "damaged",
    };
    // what the start of a seat asks: the set it reads, and whether that one has switched over
    let root = shared_root(pack);
    let dept = pack::dept_scope_of(pack);
    let lane = dept.as_ref().map_or("본부".into(), |id| format!("부서 {id}"));
    let sealed = |files: Files| release::seal(&files, if root == pack && dept.is_some() { "department" } else { "base" }).is_ok();
    // the files carry the new text, and `off` has something to bring back or says why it cannot
    let living = || active(&root).is_ok_and(sealed) && own::approved(&root).map_or(true, |(files, ..)| sealed(files));
    let (state, told) = match (enabled(pack), enrolled(&root)) {
        // a department without a whole set of its own reads the base's as it stands, whatever its own word says
        (_, listed) if borrows(pack) && (listed || living()) => (if listed { "on" } else { "off" }, BORROWED.into()),
        (false, _) if living() => ("off", LEFT.into()),
        (false, _) => ("off", String::new()),
        (true, false) => ("not in force yet", not_yet(pack, &root)),
        (true, true) => ("on", read(&root, older::LIST).unwrap_or_default()),
    };
    let first = format!(
        "Living rules {state} (machine {}, pack {}), {lane}",
        label(word(&machine_dir(), MACHINE)),
        label(word(pack, SWITCH))
    );
    let apart = match enabled(pack) && dept.is_some() {
        true if root == pack && older::own_rules(pack) => APART,
        // one with a list of its own is named by `waiting`
        true if root != pack && !enrolled(pack) && older::his_alone(pack) == Some(true) => UNREAD,
        _ => "",
    };
    format!("{first}\n{apart}{told}").trim_end().to_owned()
}
const APART: &str = "이 부서는 규칙 파일에 직접 적어 두신 줄이 있어 자기 규칙 파일을 씁니다. 본부에서 고친 규칙은 이 부서에 전달되지 않습니다.\n";
const UNREAD: &str = "이 부서 폴더의 규칙 파일에는 아무 직원에게도 전달되지 않는 줄이 있습니다. 이 부서는 본부의 규칙을 함께 쓰니, 그 줄은 본부의 규칙 파일에 적어 주세요.\n";
const BORROWED: &str = "이 부서에는 자기 규칙 파일이 다 있지 않아 직원들이 본부의 새 규칙으로 시작합니다. 끄시려면 본부에서 `cys rules off` 를 실행해 주세요.";
const LEFT: &str = "규칙 파일에 새 규칙의 글이 남아 있어 직원들이 그 글로 시작합니다. 여기에서 `cys rules off` 를 실행하시면 옛 파일로 돌아갑니다.";
/// The switch is on and the seats still get the old start: why, and what brings the living rules.
fn not_yet(pack: &Path, root: &Path) -> String {
    // a department that cannot start its seats from its own folder waits for the base
    let root = &base_of(pack).filter(|_| !starts_every_seat(pack)).unwrap_or_else(|| root.to_owned());
    if root != pack {
        let why = if enabled(root) { not_yet(root, root) } else { "본부의 새 규칙이 꺼져 있습니다.".into() };
        return format!("이 부서는 본부의 규칙 파일로 시작합니다. {why}");
    }
    let (files, key) = before_switch(root, env!("CARGO_PKG_VERSION"));
    let (tries, why) = tried(root, &files, &key);
    let why = if why == release::UNKNOWN_HEAD {
        format!("MASTER_DIRECTIVE.md 에서 CEO 부분이 어디까지인지 알 수 없습니다 ({why}). 자비스에게 「마스터 지침 파일을 고쳐라」라고 말씀하시면 됩니다.")
    } else {
        why
    };
    let button = match pack::dept_scope_of(root) {
        Some(_) => "부서 목록에서 이 부서 줄의 「다시 시작」 버튼을",
        None => "앱 위쪽의 「↻ 재시작」 버튼(모든 부서가 함께 다시 시작합니다)을",
    };
    match tries {
        0 => format!("새 규칙은 다음 시작부터 적용됩니다. {button} 누르시면 바로 적용됩니다. 그때까지 직원들은 지금까지의 규칙으로 일합니다."),
        1 => format!("새 규칙으로 바꾸지 못해 직원들이 지금까지의 규칙으로 일합니다. 다음 시작 때 한 번 더 바꿉니다. 이유: {why}"),
        _ => format!("새 규칙으로 두 번 바꾸지 못해 직원들이 지금까지의 규칙으로 일합니다. 규칙 파일이 바뀌면 다시 바꿉니다. 이유: {why}"),
    }
}
pub(super) fn has_own_word(pack: &Path) -> bool {
    word(pack, SWITCH) != Ok(None)
}
pub fn set(pack: &Path, machine: bool, on: bool) -> Result<(), String> {
    if !on {
        return off(pack, machine);
    }
    // what he typed into a department while its rules or the head office's were off; one that lacks a sheet stays with the head office
    of_this_machine(pack).iter().filter(|one| starts_every_seat(one)).for_each(|one| older::settle_whose(one));
    if on && !machine && !enabled(pack) {
        bring_back(pack)?;
    }
    if on && machine {
        // every pack that has no word of its own goes on with it
        for one in of_this_machine(pack).iter().filter(|p| word(p, SWITCH) == Ok(None) && !enabled(p)) {
            bring_back(one).map_err(|e| format!("{e} ({})", one.display()))?;
        }
    }
    set_word(pack, machine, Word::On)
}

/// Every pack that this switch turns off gets its first rule files back, and the word comes last: a stop in between leaves the word as it
/// was, and the same command finishes. A lane whose machine says off already goes back too, as long as the living version is listed there.
fn off(pack: &Path, machine: bool) -> Result<(), String> {
    // one lane asks for his line when nothing else can refuse any more (`go_back`); for all packs it is asked before the first one
    let mut leave = if machine { Some(off_gate::pass()?) } else { None };
    let mut stuck = Vec::new();
    for one in if machine { of_this_machine(pack) } else { vec![pack.to_owned()] } {
        match has_to_go_back(&one, machine).and_then(|has| if has { back_to_first(&one, leave).map(Some) } else { Ok(leave) }) {
            Ok(pass) => leave = pass,
            Err(e) if machine => stuck.push(format!("{}: {e}", one.display())),
            Err(e) if enabled(&one) => return Err(format!("{e}\n규칙은 그대로 켜져 있습니다.")),
            Err(e) => return Err(e),
        }
    }
    // also with a pack that is stuck: under the word "on" the others would start on the living rules again
    set_word(pack, machine, Word::Off(leave.map_or_else(off_gate::pass, Ok)?))?;
    if stuck.is_empty() {
        return Ok(());
    }
    Err(format!(
        "규칙은 꺼졌지만 다음 팩은 규칙 파일을 옛것으로 되돌리지 못했습니다. 아래 까닭이 풀린 뒤 그 팩의 창에서 `cys rules off` 를 실행하면 마저 되돌립니다.\n{}",
        stuck.join("\n")
    ))
}

/// A pack that never went over has no list, and one with a word of its own keeps it. Where nobody can tell, the way back says why.
/// What a stop left half done goes back at once.
fn has_to_go_back(pack: &Path, machine: bool) -> Result<bool, String> {
    if machine && word(pack, SWITCH).map_err(|e| format!("이 팩이 따로 켜져 있는지({SWITCH}) 읽을 수 없습니다: {e}"))?.is_some() {
        return Ok(false);
    }
    if older::half_done(pack).is_some() {
        // whoever holds the lock is at work, and takes it back himself when he reads the word
        if let Ok(_lock) = lock(pack) {
            older::take_back(pack)?;
        }
    }
    Ok(if has_snapshot(pack) { enabled(pack) || living_listed(pack) } else { fs::symlink_metadata(pack.join(APPROVED)).is_ok() && living_listed(pack) })
}

fn back_to_first(pack: &Path, leave: Option<off_gate::Pass>) -> Result<off_gate::Pass, String> {
    if shared_root(pack) != pack {
        let pass = leave.map_or_else(off_gate::pass, Ok)?;
        return restore_first(pack).map(|()| pass);
    }
    // the word may say off already: only the text is checked, not the switch
    let pass = own::go_back(pack, |root, _, after| check(root, after).map(|_| ()), true, leave)?.ok_or("No leave to switch off")?;
    record(pack, "off", 0, "Restored original rules and kept later personal lines").map(|()| pass)
}

/// Is the version listed here still a living one? After the way back it is the first. Where nobody can tell, the way back says why.
fn living_listed(pack: &Path) -> bool {
    let lane = if pack::dept_scope_of(pack).is_some() { "department" } else { "base" };
    own::approved(pack).map_or(true, |(files, ..)| release::seal(&files, lane).is_ok())
}

/// The packs whose own word keeps them on, whatever the machine's says.
pub fn still_on(pack: &Path) -> Vec<PathBuf> {
    of_this_machine(pack).into_iter().filter(|p| enabled(p) && has_own_word(p)).collect()
}

pub(super) fn of_this_machine(pack: &Path) -> Vec<PathBuf> {
    let base = base_of(pack).unwrap_or_else(|| pack.to_owned());
    let beside = base.parent().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<PathBuf> = beside.filter(|p| p.is_dir() && pack::dept_scope_of(p).is_some()).collect();
    all.sort();
    all.insert(0, base);
    all
}

pub(super) const ON_AGAIN: &str = "On again";
pub(super) const OFF: &str = "Off, back to the first rule files";

/// `off`, or an undo to the first rule files, listed those as the version in force. Before the word says "on" again, the living version
/// from before is listed again. What was typed since then nobody has approved, and any seat could have typed it: it goes behind the
/// living text in the files and waits there (`waiting`); the seats get the version listed. The files as they were left are archived first.
/// A word written by hand leaves the living version listed and on the disk: nothing to write. Nor where the base's is read.
fn bring_back(pack: &Path) -> Result<(), String> {
    if shared_root(pack) != pack || base_of(pack).is_some_and(|base| enrolled(&base)) && !older::own_rules(pack) {
        return Ok(());
    }
    let listed = read(pack, APPROVED).ok().and_then(|raw| {
        let now = receipt(&raw).ok()?;
        Some((raw, now))
    });
    let Some((raw, now)) = listed else { return Ok(()) };
    let lane = if pack::dept_scope_of(pack).is_some() { "department" } else { "base" };
    let disk = read_files(pack, pack);
    let left = match &disk {
        Ok(files) if sums(files) == now.files => files.clone(),
        _ => restore_source(pack, &Previous { version: now.version.clone(), receipt_sha256: pack::content_hash_pub(&raw) })?,
    };
    let shipped = |file: &str| pack::PACK_ALL.iter().any(|(rel, _)| *rel == file);
    let missing = |file: &str| fs::symlink_metadata(pack.join(file)).is_err();
    let gone: Vec<&str> = left.keys().map(String::as_str).filter(|f| shipped(f) && missing(f)).collect();
    if !gone.is_empty() {
        let names = gone.join(", ");
        return Err(format!("규칙 파일 {names} 이 없어 켜지 않았습니다. 바뀐 것은 없습니다. cys init-pack 을 실행한 뒤 다시 켜 주세요."));
    }
    let disk = disk?;
    // `off` leaves a file that waits as it stands: a set of that command can pass for the living one and is none
    let living_set = |files: &Files, by: &Receipt| by.reason != OFF && release::seal(files, lane).is_ok();
    if living_set(&left, &now) {
        return Ok(());
    }
    let (mut at, mut seen) = (now.previous, std::collections::BTreeSet::new());
    let (living, kept) = loop {
        let Some(version) = at else { return Ok(()) };
        if !seen.insert(version.version.clone()) {
            return Err("Circular archive".into());
        }
        let files = restore_source(pack, &version)?;
        let proof = receipt(&read(pack, &format!("{}/{APPROVED}", archive_path(&version.version)?))?)?;
        if living_set(&files, &proof) {
            break (files, proof);
        }
        at = proof.previous;
    };

    // the CEO's part as it stood when the rules went off, also one of an earlier release: nobody changed it
    let as_left = release::head(&disk).unwrap_or("").lines().eq(release::head(&left).unwrap_or("").lines());
    let typed = if as_left { release::bare(&disk)? } else { release::plain(&disk)? };
    let (was, mut next) = (release::bare(&left)?, release::plain(&living)?);
    // a file of his own that he took away stays away
    next.retain(|file, _| disk.contains_key(file));
    let same = |line: &str, word: &Personal| pack::content_hash_pub(line.trim_end_matches(['\r', '\n'])) == word.digest;
    let holds = |files: &Files, word: &Personal| files.get(&word.file).is_some_and(|t| t.split_inclusive('\n').any(|l| same(l, word)));
    // a line of his that he changed or took out while it was off does not stand beside the new one
    let mut his = now.personal;
    his.extend(kept.personal.clone());
    for word in his.values().filter(|word| holds(&was, word) && !holds(&typed, word)) {
        if let Some(text) = next.get_mut(&word.file) {
            let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
            if let Some(i) = lines.iter().rposition(|l| same(l, word)) {
                lines.remove(i);
            }
            *text = lines.concat();
        }
    }
    for (file, body) in &typed {
        let new = lines_beyond(was.get(file).map_or("", String::as_str), body);
        // a file that `cys init-pack` has written again holds nothing of his
        let as_shipped = pack::PACK_ALL.iter().any(|(rel, text)| rel == file && text == body);
        if new.is_empty() || as_shipped {
            continue;
        }
        let text = next.entry(file.clone()).or_default();
        // an `on` that broke off has written this file already
        if body.starts_with(text.as_str()) {
            text.clone_from(body);
            continue;
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n')
        }
        text.push_str(&new);
    }
    if disk.get(pack::MASTER_DIRECTIVE_REL).is_some_and(|s| pack::split_ceo(s).is_some()) {
        release::compose(&mut next)?;
    }

    let _lock = lock(pack)?;
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    let proof = Receipt {
        v: 1,
        version: when.as_nanos().to_string(),
        approved_at: kept.approved_at,
        files: sums(&living),
        previous: Some(archive(pack, &left, &raw, &now.version)?),
        reason: ON_AGAIN.into(),
        undo: "cys rules undo".into(),
        personal: kept.personal,
        origin: kept.origin,
    };
    let encoded = serde_json::to_string(&proof).map_err(|e| e.to_string())?;
    let saved = archive(pack, &living, &encoded, &proof.version)?;
    // no list beside them: a set nobody approved is no version to go back to
    let aside = archive_path(&format!("typed-{}", proof.version))?;
    for (file, text) in disk.iter().filter(|(file, text)| left.get(*file) != Some(*text)) {
        keep_exact(pack, &format!("{aside}/{file}"), text)?;
    }
    let put = next.iter().try_for_each(|(file, text)| replace_if(pack, file, &disk[file], text));
    if let Err(e) = put.and_then(|_| remember(pack, &saved)).and_then(|_| replace_if(pack, APPROVED, &raw, &encoded)) {
        for (file, text) in &next {
            if read(pack, file).as_ref() == Ok(text) {
                replace_if(pack, file, text, &disk[file])?;
            }
        }
        return Err(e);
    }
    record(pack, "on", 0, "Brought the living rules back")
}

/// The rule files that are not as approved while the rules are on, each with its lines more and less. The seats get the approved text.
/// Also the files of a department that ran its own rules once and reads the base's now: a line typed there reaches nobody.
pub fn waiting(pack: &Path, machine: bool) -> Vec<String> {
    let sets = |one: &Path| {
        let good: Previous = if shared_root(one) == *one {
            serde_json::from_str(&read(one, GOOD).ok()?).ok()?
        } else {
            let raw = read(one, APPROVED).ok()?;
            Previous { version: receipt(&raw).ok()?.version, receipt_sha256: pack::content_hash_pub(&raw) }
        };
        Some((release::plain(&restore_source(one, &good).ok()?).ok()?, release::plain(&read_files(one, one).ok()?).ok()?))
    };
    let mut packs = if machine { of_this_machine(pack) } else { vec![shared_root(pack), pack.to_owned()] };
    packs.dedup();
    let mut said = Vec::new();
    for one in packs.iter().filter(|p| enabled(p) || shared_root(p) != **p) {
        let Some((approved, disk)) = sets(one) else { continue };
        let what = if shared_root(one) == *one { "승인 대기" } else { "지금 쓰이지 않는 파일" };
        for file in approved.keys().chain(disk.keys().filter(|f| !approved.contains_key(*f))) {
            let (then, now) = (approved.get(file).cloned().unwrap_or_default(), disk.get(file).cloned().unwrap_or_default());
            let (more, less) = (lines_beyond(&then, &now).lines().count(), lines_beyond(&now, &then).lines().count());
            if more + less > 0 {
                said.push(format!("{what} {}: {more}줄 추가, {less}줄 빠짐", one.join(file).display()));
            }
        }
    }
    said
}

pub(super) enum Word {
    On,
    Off(off_gate::Pass),
}

/// The only writer of the switch. "off" needs the leave of `off_gate` (ruling D6).
pub(super) fn set_word(pack: &Path, machine: bool, to: Word) -> Result<(), String> {
    let dir = machine_dir();
    let (root, name) = if machine {
        (dir.as_path(), MACHINE)
    } else {
        (pack, SWITCH)
    };
    store(
        root,
        name,
        if matches!(to, Word::On) { "on\n" } else { "off\n" },
        pack::Place::Replace,
    )
}

// Stable UTF-8 encoding. The version and relative paths exclude separators.
pub(super) fn activation_key(release: &str, files: &Files) -> String {
    let mut canonical = format!("rules-v1\n{release}\n");
    for (path, digest) in files {
        canonical.push_str(path);
        canonical.push('\t');
        canonical.push_str(digest);
        canonical.push('\n');
    }
    pack::content_hash_pub(&canonical)
}

// The reserved label alone is not evidence of first activation. Bind the
// predecessor to the archived start receipt, release and original file map.
pub(super) fn is_initial(root: &Path, start: &Receipt, old: &Receipt) -> Result<bool, String> {
    let Some(key) = old.version.strip_prefix("old-") else {
        return Ok(false);
    };
    let release = start
        .reason
        .strip_prefix("Installed ")
        .ok_or("Missing activation origin")?;
    valid_version(release)?;
    let expected = activation_key(release, &old.files);
    if key != expected
        || start.version != format!("start-{key}")
        || old.approved_at != 0
        || old.previous.is_some()
        || old.reason != "Before activation"
        || start.approved_at == 0
        || receipt(&read(
            root,
            &format!("{}/{APPROVED}", archive_path(&start.version)?),
        )?)? != *start
    {
        return Err("Invalid activation history".into());
    }
    Ok(true)
}

// Of a department that reads the base's rules: its own files, dormant until now. (`own::go_back` for every other pack.)
// Follow authenticated archive references only, never directory dates.
fn restore_first(pack: &Path) -> Result<(), String> {
    let raw = read(pack, APPROVED)?;
    let current = receipt(&raw)?;
    let mut cursor = current.clone();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(previous) = cursor.previous.clone() {
        if !seen.insert(previous.version.clone()) {
            return Err("Circular archive".into());
        }
        let mut restored = restore_source(pack, &previous)?;
        let prior = receipt(&read(
            pack,
            &format!("{}/{APPROVED}", archive_path(&previous.version)?),
        )?)?;
        if !is_initial(pack, &cursor, &prior)? {
            cursor = prior;
            continue;
        }
        let before = read_files(pack, pack)?;
        restored = release::as_the_pack_has_it(pack, restored);
        let listed = if sums(&before) == current.files { before.clone() } else { own::approved(pack)?.0 };
        // a rule file of the user's own that came in with an `on`: the first set does not know it, and it stays
        for (file, text) in &listed {
            restored.entry(file.clone()).or_insert_with(|| text.clone());
        }
        keep_words(&current, &prior, &listed, &mut restored)?;
        // what he typed into a file stays there and is in force; the list keeps the approved text, by which the next `on` finds it
        let his = |file: &String| before.get(file) != listed.get(file);
        for (file, text) in listed.iter().filter(|(file, _)| his(file)) {
            restored.insert(file.clone(), text.clone());
        }
        {
            // A shared department may restore its dormant local files only.
            // It must not take the shared source as its before-image.
            let _lock = lock(pack)?;
            if read(pack, APPROVED)? != raw {
                return Err("Local approval changed".into());
            }
            let mut proof = current.clone();
            // under this version stands the approved text; what he typed stays in the file itself
            proof.previous = Some(archive(pack, &listed, &raw, &current.version)?);
            proof.version = format!("off-{}", pack::content_hash_pub(&raw));
            proof.files = sums(&restored);
            proof.reason = "Off, restored local rules with later personal lines".into();
            let encoded = serde_json::to_string(&proof).map_err(|e| e.to_string())?;
            let result = (|| {
                archive(pack, &restored, &encoded, &proof.version)?;
                // Each of these is in `before`. No later set drops a file of the first one (`own::take_in` starts from every name and
                // refuses a file that is gone; `commit_version` wants the same names): one that is gone is in `listed`, and so his.
                for (path, text) in restored.iter().filter(|(path, _)| !his(path)) {
                    replace_if(pack, path, &before[path], text)?
                }
                replace_if(pack, APPROVED, &raw, &encoded)
            })();
            if let Err(e) = result {
                for (path, text) in restored.iter().filter(|(path, _)| !his(path)) {
                    if read(pack, path).as_ref() == Ok(text) {
                        replace_if(pack, path, text, &before[path])?;
                    }
                }
                return Err(e);
            }
        }
        return record(
            pack,
            "off",
            0,
            "Restored original rules and kept later personal lines",
        );
    }
    Ok(())
}

pub(super) fn keep_words(
    current: &Receipt,
    prior: &Receipt,
    before: &Files,
    restored: &mut Files,
) -> Result<(), String> {
    for (key, word) in &current.personal {
        if prior.personal.get(key) == Some(word) {
            continue;
        }
        let src = before.get(&word.file).ok_or("Missing personal rule file")?;
        let dst = restored
            .get_mut(&word.file)
            .ok_or("Missing original rule file")?;
        let line = src
            .split_inclusive('\n')
            .find(|s| pack::content_hash_pub(s.trim_end_matches(['\r', '\n'])) == word.digest)
            .ok_or("Missing latest personal line")?;
        if let Some(old) = prior.personal.get(key) {
            let old_line = dst
                .split_inclusive('\n')
                .find(|s| pack::content_hash_pub(s.trim_end_matches(['\r', '\n'])) == old.digest)
                .ok_or("Missing earlier personal line")?;
            *dst = dst.replacen(old_line, line, 1);
        } else {
            if !dst.ends_with('\n') {
                dst.push('\n')
            }
            dst.push_str(line);
        }
    }
    Ok(())
}
// SHA-256 of compact JSON of the sorted relative path -> raw SHA-256 map,
// from the unmodified 0.15.5 release. No individual or partial matches.
pub(super) fn stock(files: &Files) -> bool {
    let Ok(plain) = release::plain(files) else {
        return false;
    };
    let files = &plain;
    files == &release::original()
        || files == &shipped()
        || serde_json::to_string(&sums(files)).is_ok_and(|s| {
            pack::content_hash_pub(&s)
                == "2d1f6c2833a464b8554ebcdcc9672b183f89fe3306e8c925b0df57b091d2a499"
        })
}
pub fn first_seat(root: &Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    if !enabled(root) || enrolled(&shared_root(root)) || borrows(root) || !active(root).is_ok_and(|f| stock(&f)) {
        return;
    }
    while enabled(root) && !enrolled(&shared_root(root)) {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        std::thread::sleep(remaining.min(std::time::Duration::from_millis(25)));
    }
}
pub(super) fn shipped() -> Files {
    release::defaults()
}
pub(super) fn check(root: &Path, files: &Files) -> Result<bool, String> {
    let local = pack::dept_scope_of(root).is_some();
    let own = personal_lines(files);
    let mut over = false;
    for lane in ["base", "department"] {
        if local && lane == "base" {
            continue;
        }
        let mut view = files.clone();
        if lane == "department" {
            view.remove("directives/CEO_TEMPLATE.md");
            if let Some(master) = view.get_mut(pack::MASTER_DIRECTIVE_REL) {
                *master = project(
                    &root.with_file_name("pack-dept-view"),
                    root,
                    pack::MASTER_DIRECTIVE_REL,
                    master.clone(),
                )?;
            }
        }
        for role in ["master", "cso", "worker", "reviewer", "overseer"] {
            let text = deliver::start_text(&view, role, lane)?;
            let mut faults = permanent::Faults::new();
            permanent::role(lane, role, &text, &mut faults)?;
            if !faults.is_empty() {
                return Err(format!("Missing permanent text for {role}"));
            }
            let count = text.chars().count();
            if count > deliver::START_MAX {
                if own.is_empty()
                    || deliver::start_text(&shipped(), role, lane)?.chars().count()
                        > deliver::START_MAX
                {
                    return Err(format!("Start too large for {role}"));
                }
                over = true;
            }
        }
    }
    Ok(over)
}

fn record(root: &Path, item: &str, attempts: u8, reason: &str) -> Result<(), String> {
    let row=serde_json::json!({"item":item,"attempts":attempts,"reason":reason,"undo":"cys rules undo"}).to_string();
    if read(root, LEDGER).as_deref() != Ok(&row) {
        store(root, LEDGER, &row, pack::Place::Replace)?;
    }
    Ok(())
}
pub(super) fn has_snapshot(root: &Path) -> bool {
    read(root, GOOD).is_ok()
}
pub(super) fn fallback(root: &Path, err: String) -> Result<Files, String> {
    let pointer = read(root, GOOD)
        .and_then(|s| serde_json::from_str::<Previous>(&s).map_err(|e| e.to_string()));
    if pointer.is_err() && !has_snapshot(root) && !enrolled(root) {
        return Err(err);
    }
    if let Ok(saved) = pointer.and_then(|p| restore_source(root, &p)) {
        let _ = record(root, "damaged", 0, "Serving last verified archive");
        return Ok(saved);
    }
    let _ = record(root, "damaged", 0, "Serving shipped rules");
    Ok(shipped())
}

fn snapshot(root: &Path, files: &Files, proof: &Receipt) -> Result<Previous, String> {
    let raw = serde_json::to_string(proof).map_err(|e| e.to_string())?;
    archive(root, files, &raw, &proof.version)
}
/// The version of the last set that was checked and archived.
pub(super) fn last_good(root: &Path) -> Result<String, String> {
    serde_json::from_str::<Previous>(&read(root, GOOD)?).map(|p| p.version).map_err(|e| e.to_string())
}
pub(super) fn remember(root: &Path, p: &Previous) -> Result<(), String> {
    store(
        root,
        GOOD,
        &serde_json::to_string(p).map_err(|e| e.to_string())?,
        pack::Place::Replace,
    )
}

/// No fault of the files: the next start does it, so it is no try.
const MOVED: &str = "Rule source changed";

/// `old` = the set from before the switch-over, `disk` = what stands there now: the same, or partly new after a stop.
fn install(root: &Path, version: &str, old: &Files, disk: &Files, key: &str) -> Result<bool, String> {
    valid_version(version)?;
    if read(root, ".pack-version")?.trim() != version {
        return Err("Pack version mismatch".into());
    }
    if old.values().any(|x| x.trim().is_empty()) {
        return Err("Empty directive".into());
    }
    let mut next = shipped();
    older::fill_address(root, old, &mut next);
    let clean = stock(old);
    let (own, list) = if clean {
        Default::default()
    } else {
        release::bare(old)?;
        older::apart(old)?
    };
    let mut personal = BTreeMap::new();
    for (path, lines) in &own {
        let text = next.entry(path.clone()).or_default();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n')
        }
        text.push_str(lines);
        for (i, line) in lines
            .lines()
            .enumerate()
            .filter(|(_, x)| x.contains(char::is_alphanumeric) && !x.ends_with(older::MARK))
        {
            personal.insert(
                format!("{path}/{i}"),
                Personal {
                    file: path.clone(),
                    digest: pack::content_hash_pub(line),
                    order: "original".into(),
                },
            );
        }
    }
    if old
        .get(pack::MASTER_DIRECTIVE_REL)
        .is_some_and(|s| pack::split_ceo(s).is_some())
    {
        release::compose(&mut next)?;
    } else if pack::ceo_pre_ceo_present_in(root) {
        return Err("Cannot verify the previous master promotion".into());
    }
    if !old.keys().eq(next.keys()) {
        return Err("Incomplete installed set".into());
    }
    let over = if clean { false } else { check(root, &next)? };
    let mut proof = Receipt {
        v: 1,
        version: format!("old-{key}"),
        approved_at: 0,
        files: sums(old),
        previous: None,
        reason: "Before activation".into(),
        undo: String::new(),
        personal,
        origin: BTreeMap::new(),
    };
    let previous = snapshot(root, old, &proof)?;
    proof.previous = Some(previous);
    proof.version = format!("start-{key}");
    proof.files = sums(&next);
    proof.approved_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    proof.reason = format!("Installed {version}");
    proof.undo = "cys rules undo".into();
    // a try that was cut off left this very archive: go on with it, its time included
    if let Ok(earlier) = read(root, &format!("{}/{APPROVED}", archive_path(&proof.version)?)).and_then(|raw| receipt(&raw)) {
        proof.approved_at = earlier.approved_at;
    }
    let raw = serde_json::to_string(&proof).map_err(|e| e.to_string())?;
    // the archive before the receipt: a stop between them must not leave a receipt whose text stands nowhere
    let saved = snapshot(root, &next, &proof)?;
    older::tell(root, &archive_path(&format!("old-{key}"))?, &list)?;
    let mut changed = Vec::new();
    let result = (|| {
        for (path, text) in &next {
            if !enabled(root) || shared_root(root) != root {
                return Err(MOVED.to_string());
            }
            if old[path] != *text {
                changed.push(path);
            }
            replace_if(root, path, &disk[path], text)?;
        }
        if active(root)? != next || !enabled(root) {
            return Err("Rule verification failed".into());
        }
        store(root, APPROVED, &raw, pack::Place::NoReplace)
    })();
    if let Err(err) = result {
        for path in changed.into_iter().rev() {
            if read(root, path).as_ref() != Ok(&old[path]) {
                replace_if(root, path, &next[path], &old[path])?;
            }
        }
        return Err(err);
    }
    remember(root, &saved)?;
    Ok(over)
}

/// The set from before the switch-over, the files as they stand, and the name of this item in the ledger.
fn before_switch(root: &Path, version: &str) -> (Result<(Files, Files), String>, String) {
    let files = active(root).map(|disk| (older::begun(root, &disk).unwrap_or_else(|| disk.clone()), disk));
    let key = match &files {
        Ok((old, _)) => activation_key(version, &sums(old)),
        Err(reason) => pack::content_hash_pub(&format!("error\n{version}\n{reason}")),
    };
    (files, key)
}
/// How often this item was tried, and what the ledger says of it. One that broke off between two files is never given up: files of two sets
/// may not stay, and a full disk stops the way back as well.
fn tried(root: &Path, files: &Result<(Files, Files), String>, key: &str) -> (u64, String) {
    let most = if files.as_ref().is_ok_and(|(old, disk)| old != disk) { 1 } else { u64::MAX };
    let row = read(root, LEDGER).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).filter(|row| row["item"] == key);
    row.map_or_else(Default::default, |row| (row["attempts"].as_u64().unwrap_or(0).min(most), row["reason"].as_str().unwrap_or("").to_owned()))
}

pub fn after_install(root: &Path, version: &str) {
    match settings_at(root, &machine_dir()) {
        Err(_) => {
            let _ = record(root, "switch", 0, "invalid-setting");
            return;
        }
        Ok(true) => {}
        _ => return,
    }
    if word(&machine_dir(), MACHINE).is_err() {
        let _ = record(root, "switch", 0, "invalid-setting");
    }
    let Ok(_guard) = lock(root) else { return };
    older::settle_whose(root);
    if shared_root(root) != root {
        let _ = older::take_back(root);
        if let Ok(local) = read_files(root, root) {
            let key =
                pack::content_hash_pub(&serde_json::to_string(&sums(&local)).unwrap_or_default());
            let prior = Receipt {
                v: 1,
                version: format!("local-{key}"),
                files: sums(&local),
                approved_at: 0,
                previous: None,
                personal: BTreeMap::new(),
                origin: BTreeMap::new(),
                reason: "Local copy".into(),
                undo: String::new(),
            };
            if snapshot(root, &local, &prior).is_ok() {
                let _ = record(root, &key, 0, "Using shared rules");
            }
        }
        return;
    }
    if has_snapshot(root) || fs::symlink_metadata(root.join(APPROVED)).is_ok() {
        // the steps of a publication that a stop cut off
        let _ = own::settle(root);
        match current(root) {
            Ok((files, raw, proof)) if !has_snapshot(root) => {
                if check(root, &files).is_ok() {
                    if let Ok(saved) = archive(root, &files, &raw, &proof.version) {
                        let _ = remember(root, &saved);
                    }
                }
            }
            Err(e) => {
                let _ = fallback(root, e);
            }
            _ => {}
        }
        return;
    }
    let (files, key) = before_switch(root, version);
    let (attempts, _) = tried(root, &files, &key);
    if attempts >= 2 {
        return;
    }
    match files.and_then(|(old, disk)| install(root, version, &old, &disk, &key)) {
        Ok(over) => {
            let _ = record(
                root,
                &key,
                0,
                if over {
                    "Active, personal lines exceed start limit"
                } else {
                    "Active"
                },
            );
        }
        Err(e) => {
            let _ = record(root, &key, attempts as u8 + u8::from(e != MOVED), &e);
        }
    }
}
