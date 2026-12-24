//! A7372-1, R7: a pack takes the text its owner approved as its OWN approved set.
//!
//! The receipt says which set is in force and its archive holds the text (ruling G4). The disk is where a change waits for his word, and
//! nobody reads the approved set from there. Placing the receipt is the one commit point: before it the seats get the old set, after it
//! the new one, whole in both cases. WHO approved is not asked here: the daemon does that, by the line he typed and entered, and hands
//! over the digest of the text that stood there at that moment.
use super::*;

const MASTER: &str = pack::MASTER_DIRECTIVE_REL;
const CORE: &str = "directives/ABSOLUTE_RULES.md";
/// Which version is being put in place, written before the first rule file is replaced.
const NEXT: &str = "round/_archive/rules-next.json";

/// Where the approval of a file came from. It shows whose word it was; a program of the same user can still edit it.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub token_sha256: String,
    pub prompt_digest: String,
    pub seat: u64,
    pub at: u64,
    pub by: String,
}

const BY_HIM: &str = "Approved by the owner: ";

/// His word for one file.
pub struct Word {
    pub file: String,
    /// of the text that stood there when he pressed Enter
    pub text_sha256: String,
    pub origin: Origin,
}

/// What an approval did: the new version, the files it took in, the ones that still wait.
#[derive(Debug)]
pub struct Taken {
    pub version: String,
    pub files: Vec<String>,
    pub waiting: Vec<String>,
}

/// A rule file that is not as approved: its new lines and the ones that are gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub file: String,
    pub new: Vec<String>,
    pub gone: Vec<String>,
}

impl Change {
    pub fn count(&self) -> String {
        format!("{}: {}줄 추가, {}줄 빠짐", self.file, self.new.len(), self.gone.len())
    }

    /// At most `n` of these lines, the new ones first, and how many are left out.
    pub fn first(&self, n: usize) -> (&[String], &[String], usize) {
        let new = &self.new[..self.new.len().min(n)];
        let gone = &self.gone[..self.gone.len().min(n - new.len())];
        (new, gone, self.new.len() + self.gone.len() - new.len() - gone.len())
    }
}

/// The set in force as its archive holds it. `saved` = that archive; without one the disk stands in, as long as it is byte for byte what
/// the receipt says.
struct Kept {
    files: Files,
    raw: String,
    now: Receipt,
    saved: Option<Previous>,
}

fn kept(root: &Path) -> Result<Kept, String> {
    let raw = read(root, APPROVED)?;
    let now = receipt(&raw)?;
    let dir = archive_path(&now.version)?;
    let from_archive = read(root, &format!("{dir}/{APPROVED}")).and_then(|stored| {
        if receipt(&stored)? != now {
            return Err("Archive receipt changed".into());
        }
        let saved = Previous {
            version: now.version.clone(),
            receipt_sha256: pack::content_hash_pub(&stored),
        };
        Ok((restore_source(root, &saved)?, saved))
    });
    let (files, saved) = match from_archive {
        Ok((files, saved)) => (files, Some(saved)),
        Err(why) => {
            let disk = current(root)
                .map_err(|_| format!("지금 승인된 규칙의 보관본({dir})이 없거나 깨져 있어 무엇이 승인된 글인지 알 수 없습니다. 아무것도 바꾸지 않았습니다 ({why})"))?
                .0;
            (as_listed(disk, &now.files)?, None)
        }
    };
    Ok(Kept { files, raw, now, saved })
}

/// The files in the form the receipt lists them: the master file plain, or with the CEO's head.
fn as_listed(files: Files, list: &Files) -> Result<Files, String> {
    if sums(&files) == *list {
        return Ok(files);
    }
    let plain = release::plain(&files)?;
    if sums(&plain) == *list {
        return Ok(plain);
    }
    let mut ceo = plain;
    release::compose(&mut ceo)?;
    if sums(&ceo) == *list {
        return Ok(ceo);
    }
    Err("Rules changed since approval".into())
}

/// A set in the form this pack stands in: the program puts the CEO's master file together with the first department and takes it apart with
/// the last one, and neither is a change of the text.
fn standing(root: &Path, files: &Files) -> Result<Files, String> {
    let ceo = pack::ceo_promoted_in(root);
    let Some(mut view) = release::plain(files).ok().filter(|_| !ceo || release::head(files).is_none()) else {
        // it stands in that form already: his bytes. Or it is the set from before the switch-over, proven by its archive, with a head of an
        // earlier release: as it stood
        return release::bare(files).map(|_| files.clone());
    };
    if ceo {
        release::compose(&mut view)?;
    }
    Ok(view)
}

/// The approved set in force, whole, with the receipt it belongs to. Never the text of a file that waits.
pub(super) fn approved(root: &Path) -> Result<(Files, String, Receipt), String> {
    let k = kept(root)?;
    Ok((standing(root, &k.files)?, k.raw, k.now))
}

fn changes(approved: &Files, disk: &Files) -> Vec<Change> {
    let whole = |t: &str| if t.is_empty() || t.ends_with('\n') { t.to_owned() } else { format!("{t}\n") };
    let lines = |t: String| t.lines().map(str::to_owned).collect::<Vec<_>>();
    let mut all = Vec::new();
    for (file, now) in disk {
        let then = approved.get(file).map_or("", String::as_str);
        if then != now {
            let (then, now) = (whole(then), whole(now));
            all.push(Change {
                file: file.clone(),
                new: lines(lines_beyond(&then, &now)),
                gone: lines(lines_beyond(&now, &then)),
            });
        }
    }
    all
}

/// Every rule file of this pack that waits for his word. Empty = nothing is changed.
pub fn waiting(root: &Path) -> Result<Vec<Change>, String> {
    Ok(changes(&approved(root)?.0, &read_files(root, root)?))
}

/// A linked department reads the base's rules: a rule file changed there would reach no seat.
pub fn of_this_pack(pack: &Path) -> Result<(), String> {
    if shared_root(pack) != pack {
        return Err("이 부서는 본부의 규칙을 함께 씁니다. 규칙은 본부에서 고치고 본부에서 승인해 주세요.".into());
    }
    Ok(())
}

/// The rules are on, this pack reads its own, and a set is in force: what is approved here reaches the seats.
pub fn in_use(pack: &Path) -> bool {
    activation::enabled(pack) && of_this_pack(pack).is_ok() && read(pack, APPROVED).is_ok()
}

/// Is this the digest of the file's approved text?
pub fn is_approved(root: &Path, file: &str, sha256: &str) -> bool {
    approved(root).is_ok_and(|(set, ..)| set.get(file).is_some_and(|text| pack::content_hash_pub(text) == sha256))
}

/// The digest of every rule file as it stands now; empty when they cannot be read whole.
pub fn digests(pack: &Path) -> Files {
    read_files(pack, pack).map(|files| sums(&files)).unwrap_or_default()
}

/// Takes the text that stands in the named files into the approved set. All of them or none; a refusal writes nothing, and no rule file is
/// ever written. The caller holds the owner's word for each of them; `spend` marks these words as used, after every check and before the
/// new set is in force. A pack without any set yet gets its first one here, also while the rules are off (`put_first`).
pub fn take_in(root: &Path, words: &[Word], spend: &dyn Fn() -> Result<(), String>) -> Result<Taken, String> {
    of_this_pack(root)?;
    let first = fs::symlink_metadata(root.join(APPROVED)).is_err() && !activation::has_snapshot(root);
    if !first && !activation::enabled(root) {
        return Err("규칙 기능이 꺼져 있습니다. 꺼져 있는 동안 창들은 파일에 적힌 글을 그대로 읽으므로 승인할 것이 없습니다.".into());
    }
    let _lock = lock(root)?;
    let in_force = if first { None } else { Some(kept(root)?) };
    let set = match &in_force {
        Some(k) => standing(root, &k.files)?,
        None => standing(root, &activation::shipped())?,
    };
    // read once: the bytes that are compared with his word are the ones that are checked and archived
    let disk = read_files(root, root)?;
    let all = changes(&set, &disk);
    let mut next = release::plain(&set)?;
    let (mut personal, mut origin) = in_force.as_ref().map(|k| (k.now.personal.clone(), k.now.origin.clone())).unwrap_or_default();
    for word in words {
        let (Some(change), Some(text)) = (all.iter().find(|c| c.file == word.file), disk.get(&word.file)) else {
            let others: Vec<String> = all.iter().map(Change::count).collect();
            let others = if others.is_empty() { "없습니다".to_owned() } else { others.join(" · ") };
            return Err(format!("{} 은 승인된 글과 같아서 승인할 것이 없습니다. 바뀐 규칙 파일: {others}", word.file));
        };
        if pack::content_hash_pub(text) != word.text_sha256 {
            return Err(format!(
                "주인이 승인한다고 말한 뒤에 글이 바뀌었습니다. 지금은 {} 입니다. 바뀐 줄을 보여 드리고, 주인이 다시 '{} 승인'이라고 말해야 합니다.",
                change.count(),
                word.file
            ));
        }
        if text.trim().is_empty() {
            return Err(format!("{} 이 비어 있습니다. 빈 규칙 파일은 승인할 수 없습니다.", word.file));
        }
        next.insert(word.file.clone(), own_part(&word.file, text, &set, &disk)?);
        origin.insert(word.file.clone(), word.origin.clone());
    }
    if first {
        whole(&set, &disk, &all, words)?;
    }
    permanent_lines(root, &next)?;
    // a personal line he took out himself: this word of his is the later one
    personal.retain(|_, p| {
        next.get(&p.file).is_some_and(|text| text.lines().any(|l| pack::content_hash_pub(l) == p.digest))
    });
    let mut files: Vec<String> = words.iter().map(|w| w.file.clone()).collect();
    files.sort();
    files.dedup();
    let reason = format!("{BY_HIM}{}", files.join(", "));
    spend()?;
    let version = match &in_force {
        Some(k) => put_in_force(root, k, &next, personal, origin, &reason, &[])?,
        None => put_first(root, &next, origin)?,
    };
    // a department that has settled for the head office's rules has a line of his now
    older::settle_whose(root);
    let waiting = changes(&standing(root, &next)?, &disk).into_iter().map(|c| c.file).collect();
    Ok(Taken { version, files, waiting })
}

/// Would `take_in` take these texts? Every check of it, and nothing is written or spent.
pub fn could_take_in(root: &Path, words: &[Word]) -> Result<(), String> {
    if words.is_empty() {
        return Ok(());
    }
    let passed = std::cell::Cell::new(false);
    let stop = || {
        passed.set(true);
        Err(String::new())
    };
    match take_in(root, words, &stop) {
        Err(why) if !passed.get() => Err(why),
        _ => Ok(()),
    }
}

/// The first set is the whole set: there is no approved text yet that a file could wait beside, so each file that is not our text needs
/// his word, and none may be missing.
fn whole(ours: &Files, disk: &Files, all: &[Change], words: &[Word]) -> Result<(), String> {
    let unsaid: Vec<String> = all.iter().filter(|c| !words.iter().any(|w| w.file == c.file)).map(Change::count).collect();
    if !unsaid.is_empty() {
        let names: Vec<&str> = all.iter().map(|c| c.file.as_str()).collect();
        return Err(format!(
            "이 자비스에는 승인된 규칙이 아직 없습니다. 처음에는 자비스의 글과 다른 규칙 파일을 한 번에 모두 승인해야 합니다. 빠진 파일: {}. 자비스에게 이렇게 말해 주세요: {} 승인",
            unsaid.join(" · "),
            names.join(", ")
        ));
    }
    match ours.keys().find(|file| !disk.contains_key(*file)) {
        Some(lost) => Err(format!("규칙 파일 {lost} 이 없어서 승인하지 않았습니다. cys init-pack 을 실행한 뒤 다시 승인해 주세요.")),
        None => Ok(()),
    }
}

/// The first set of a pack, recorded as the first start of the rules records it ("old", then "start"), but with his text in both: going
/// back from it switches the rules off and changes no file. The switch stays as it is.
fn put_first(root: &Path, files: &Files, origin: BTreeMap<String, Origin>) -> Result<String, String> {
    let installed = read(root, ".pack-version")?;
    let installed = installed.trim();
    valid_version(installed)?;
    let key = activation::activation_key(installed, &sums(files));
    let save = |proof: &Receipt| -> Result<(String, Previous), String> {
        let raw = serde_json::to_string(proof).map_err(|e| e.to_string())?;
        let saved = archive(root, files, &raw, &proof.version)?;
        Ok((raw, saved))
    };
    let mut proof = Receipt {
        v: 1,
        version: format!("old-{key}"),
        approved_at: 0,
        files: sums(files),
        previous: None,
        reason: "Before activation".into(),
        undo: String::new(),
        personal: BTreeMap::new(),
        origin: BTreeMap::new(),
    };
    proof.previous = Some(save(&proof)?.1);
    proof.version = format!("start-{key}");
    proof.approved_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    proof.reason = format!("Installed {installed}");
    proof.undo = "cys rules undo".into();
    proof.origin = origin;
    // a stop right before the receipt left this archive, with his word for the very same text
    let earlier = read(root, &format!("{}/{APPROVED}", archive_path(&proof.version)?)).and_then(|raw| receipt(&raw));
    if let Some(earlier) = earlier.ok().filter(|e| e.files == proof.files && e.previous == proof.previous) {
        proof = earlier;
    }
    let (raw, saved) = save(&proof)?;
    store(root, APPROVED, &raw, pack::Place::NoReplace)?;
    let _ = activation::remember(root, &saved);
    Ok(proof.version)
}

/// A repair was taken back and these files stand again as before it. Where that text was approved before, it is in force again, with the
/// word it had then. No new word of his: this leads only to what was approved. Any other text waits, and the reply says so.
pub fn take_back(root: &Path, files: &[&str], by: &str) -> Result<(), String> {
    if !in_use(root) {
        return Ok(());
    }
    let _lock = lock(root)?;
    let k = kept(root)?;
    let set = standing(root, &k.files)?;
    let disk = read_files(root, root)?;
    let mut open: Vec<&str> = files.iter().copied().filter(|f| disk.contains_key(*f) && disk.get(*f) != set.get(*f)).collect();
    let (mut next, mut origin) = (release::plain(&set)?, k.now.origin.clone());
    let (mut found, mut at, mut seen) = (false, k.now.previous.clone(), std::collections::BTreeSet::new());
    while let (Some(version), false) = (at.take(), open.is_empty()) {
        if !seen.insert(version.version.clone()) {
            return Err("Circular archive".into());
        }
        let proof = receipt(&read(root, &format!("{}/{APPROVED}", archive_path(&version.version)?))?)?;
        if proof.approved_at == 0 {
            break; // the files from before the rules were on: nobody approved them
        }
        let plain = release::plain(&restore_source(root, &version)?)?;
        let older = standing(root, &plain)?;
        open.retain(|file| {
            let same = older.get(*file) == disk.get(*file);
            if let Some(text) = plain.get(*file).filter(|_| same) {
                found = true;
                next.insert(file.to_string(), text.clone());
                match proof.origin.get(*file) {
                    Some(word) => origin.insert(file.to_string(), word.clone()),
                    None => origin.remove(*file),
                };
            }
            !same
        });
        at = proof.previous;
    }
    if found {
        let kept_line = |p: &Personal| next.get(&p.file).is_some_and(|t| t.lines().any(|l| pack::content_hash_pub(l) == p.digest));
        if !k.now.personal.values().all(kept_line) {
            return Err("A newer owner instruction must be kept".into());
        }
        permanent_lines(root, &next)?;
        put_in_force(root, &k, &next, k.now.personal.clone(), origin, &format!("Taken back: {by}"), &[])?;
    }
    if open.is_empty() {
        Ok(())
    } else {
        Err(format!("{} 의 되돌린 글은 승인된 적이 없어서 주인의 승인을 기다립니다", open.join(", ")))
    }
}

/// The master file without the head that the program puts before it in the CEO's pack. That head is no text of its own.
fn own_part(file: &str, text: &str, set: &Files, disk: &Files) -> Result<String, String> {
    // in the CEO's pack a text without the line in between would bring the head in as a text of his own
    let lost = || set.get(file).is_some_and(|t| pack::split_ceo(t).is_some()).then_some(("", ""));
    let Some((head, body)) = pack::split_ceo(text).or_else(lost).filter(|_| file == MASTER) else {
        return Ok(text.to_owned());
    };
    let known = |files: &Files| files.get(release::CEO).and_then(|t| pack::split_ceo(t)).is_some_and(|(h, _)| h.lines().eq(head.lines()));
    if body.trim().is_empty() || pack::split_ceo(body).is_some() || !(known(set) || known(disk)) {
        return Err(format!("{file} 의 앞부분은 자비스가 {} 에서 옮겨 적는 글입니다. 앞부분은 그 파일에서 고쳐 주세요.", release::CEO));
    }
    Ok(body.to_owned())
}

/// Both checks: the files themselves hold every permanent line, and every seat's start does. The start could supply a line that the file
/// lost, so one of them alone would let it pass. `files` = the plain form.
fn permanent_lines(root: &Path, files: &Files) -> Result<(), String> {
    let lane = if pack::dept_scope_of(root).is_some() { "department" } else { "base" };
    let core = files.get(CORE).ok_or("Missing absolute rules")?;
    let master = files.get(MASTER).ok_or("Missing master")?;
    let mut gone: Vec<String> = Vec::new();
    for (role, text) in [("worker", core.clone()), ("master", format!("{core}\n{master}"))] {
        let mut faults = permanent::Faults::new();
        permanent::role(lane, role, &text, &mut faults)?;
        let known = permanent::required(lane, role)?;
        for (id, _) in faults.keys() {
            let line = known.iter().find(|(i, _)| id.starts_with(&format!("{i} ("))).map_or(id.as_str(), |(_, line)| line.as_str());
            let first = line.lines().find(|l| !l.trim().is_empty()).unwrap_or(line);
            if !gone.iter().any(|g| g == first) {
                gone.push(first.to_owned());
            }
        }
    }
    if !gone.is_empty() {
        let shown: Vec<String> = gone.iter().take(3).map(|l| format!("「{l}」")).collect();
        return Err(format!(
            "영구 규칙 {}개가 빠지거나 바뀌어서 승인하지 않았습니다: {}. 이 줄을 원래대로 되돌린 뒤 다시 승인해 주세요.",
            gone.len(),
            shown.join(" · ")
        ));
    }
    activation::check(root, &standing(root, files)?)
        .map(|_| ())
        .map_err(|e| format!("이 글로는 창이 바르게 시작하지 못해서 승인하지 않았습니다 ({e})."))
}

/// Archive, files, receipt, pointer, in this order. `moves` = (file, the text that must stand there, the text to place).
fn put_in_force(
    root: &Path,
    k: &Kept,
    next: &Files,
    personal: BTreeMap<String, Personal>,
    origin: BTreeMap<String, Origin>,
    reason: &str,
    moves: &[(&String, &String, &String)],
) -> Result<String, String> {
    let prior = match &k.saved {
        Some(saved) => saved.clone(),
        None => archive(root, &k.files, &k.raw, &k.now.version)?,
    };
    let clock = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let proof = Receipt {
        v: 1,
        version: clock.as_nanos().to_string(),
        approved_at: clock.as_secs(),
        files: sums(next),
        previous: Some(prior),
        personal,
        origin,
        reason: reason.into(),
        undo: "cys rules undo".into(),
    };
    let encoded = serde_json::to_string(&proof).map_err(|e| e.to_string())?;
    let saved = archive(root, next, &encoded, &proof.version)?;
    if !moves.is_empty() {
        note_next(root, &saved)?;
    }
    let mut done = 0;
    let placed = moves
        .iter()
        .try_for_each(|(file, from, to)| replace_if(root, file, from, to).map(|()| done += 1))
        // the commit point
        .and_then(|()| replace_if(root, APPROVED, &k.raw, &encoded));
    if let Err(e) = placed {
        // the seats get the old set from its archive in any case; this only brings the files back to it
        let left: Vec<&str> = moves[..done]
            .iter()
            .filter(|(file, from, to)| replace_if(root, file, to, from).is_err())
            .map(|(file, _, _)| file.as_str())
            .collect();
        return Err(if left.is_empty() { e } else { format!("{e}. Restore incomplete: {}", left.join(", ")) });
    }
    // the set is in force; without this pointer the next `cys rules` command sets it (`finish`)
    let _ = activation::remember(root, &saved);
    Ok(proof.version)
}

/// Back inside the approved set: one step (`undo`), or all the way to the first rule files (`off`). A file as approved goes back, one that
/// stands there already is done (a stop cut the last try off), and any other text is his: it stays as it is. Where this ends with the rules
/// switched off his text is in force from then on (ruling D2); the list keeps the approved text of that file, by which the next `on` finds
/// his lines again. `Some` = the leave to write "off": the one given, or one asked for here.
pub(super) fn go_back(root: &Path, guard: Guard, to_first: bool, leave: Option<off_gate::Pass>) -> Result<Option<off_gate::Pass>, String> {
    let _lock = lock(root)?;
    let k = kept(root)?;
    let mut at = k.now.clone();
    let mut seen = std::collections::BTreeSet::new();
    let plain = |set: &Files| release::plain(set).unwrap_or_else(|_| set.clone());
    let (mut newer, mut his) = (plain(&k.files), Vec::new());
    let (previous, older, prior, first) = loop {
        let Some(previous) = at.previous.clone() else {
            // no first rule files on record: the switch alone
            return if to_first { leave.map_or_else(off_gate::pass, Ok).map(Some) } else { Err("No previous approved version".into()) };
        };
        if !seen.insert(previous.version.clone()) {
            return Err("Circular archive".into());
        }
        let older = restore_source(root, &previous)?;
        let prior = receipt(&read(root, &format!("{}/{APPROVED}", archive_path(&previous.version)?))?)?;
        let first = activation::is_initial(root, &at, &prior)?;
        let then = plain(&older);
        if at.reason.starts_with(BY_HIM) {
            his.extend(changes(&then, &newer).into_iter().rev().map(|c| (c.file, c.new)));
        }
        if first || !to_first {
            break (previous, older, prior, first);
        }
        (at, newer) = (prior, then);
    };
    let to_off = first || k.now.reason == activation::ON_AGAIN;
    let before = standing(root, &k.files)?;
    let mut after = standing(root, &older)?;
    if to_off {
        // a rule file of his own that came in later: the first set does not know it, and it stays
        for (file, text) in &before {
            after.entry(file.clone()).or_insert_with(|| text.clone());
        }
    }
    activation::keep_words(&k.now, &prior, &before, &mut after)?;
    let disk = read_files(root, root)?;
    // the list of the off before an `on` names the lines carried over by it, and where both name a word the later one counts
    let mut personal = if to_off { prior.personal.clone() } else { Default::default() };
    personal.extend(k.now.personal.clone());
    if to_off {
        // a line that he approved while the rules were on is his as well, as long as it is still approved; one that came with the rules is not.
        // It is noted: taken out while the rules are off, it does not come back unsaid (`bring_back`)
        for (file, line) in his.iter().rev().flat_map(|(file, new)| new.iter().map(move |line| (file, line))) {
            let there = |t: &String| line.trim().is_empty() || t.lines().any(|l| l == line);
            let his = before.get(file).is_some_and(there) && !newer.get(file).is_some_and(there);
            if let Some(text) = after.get_mut(file).filter(|t| his && !there(t)) {
                let end = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
                text.push_str(&format!("{end}{line}\n"));
                let digest = pack::content_hash_pub(line);
                personal.insert(format!("{file}/approved/{digest}"), Personal { file: file.clone(), digest, order: "approved".into() });
            }
        }
        for (file, text) in &before {
            if disk.get(file) != Some(text) && disk.get(file) != after.get(file) {
                after.insert(file.clone(), text.clone());
            }
        }
    } else if before == after && k.now.personal != prior.personal {
        return Err("The owner's later instruction still applies".into());
    }
    guard(root, &before, &after)?;
    let pass = if to_off { Some(leave.map_or_else(off_gate::pass, Ok)?) } else { None };
    if before != after {
        let moves: Vec<(&String, &String, &String)> = after
            .iter()
            .filter_map(|(file, text)| Some((file, before.get(file).filter(|b| *b != text && disk.get(file) == Some(*b))?, text)))
            .collect();
        archive_sidecars(root, &before, &k.now.version)?;
        let reason = if to_off { activation::OFF.to_owned() } else { format!("Undo to {}", previous.version) };
        let next = release::plain(&after).unwrap_or(after.clone());
        put_in_force(root, &k, &next, personal, prior.origin.clone(), &reason, &moves)?;
    }
    Ok(pass)
}

/// The lines that wait for his word in every pack that this switch turns off: with the rules off they are in force.
pub fn let_in_by_off(pack: &Path, machine: bool) -> Vec<(PathBuf, Vec<Change>)> {
    let mut packs = if machine { activation::of_this_machine(pack) } else { vec![pack.to_owned()] };
    packs.retain(|p| activation::enabled(p) && !(machine && activation::has_own_word(p)));
    packs.into_iter().filter_map(|p| waiting(&p).ok().filter(|w| !w.is_empty()).map(|w| (p, w))).collect()
}

/// Before the first rule file is replaced. A stop from here to the receipt leaves files of two versions; this says which one was coming.
pub(super) fn note_next(root: &Path, saved: &Previous) -> Result<(), String> {
    store(root, NEXT, &serde_json::to_string(saved).map_err(|e| e.to_string())?, pack::Place::Replace)
}

/// What a stop cut off between two files: the version that was coming and follows the one in force, its receipt, its text and the disk.
/// Every file must be the old or the new text to the byte. Any other text is the user's, and then nothing is finished over it.
fn half_placed(root: &Path, k: &Kept) -> Option<(Previous, String, Files, Files)> {
    let saved: Previous = serde_json::from_str(&read(root, NEXT).ok()?).ok()?;
    let raw = read(root, &format!("{}/{APPROVED}", archive_path(&saved.version).ok()?)).ok()?;
    let before = receipt(&raw).ok()?.previous?;
    if k.saved.as_ref() != Some(&before) {
        return None;
    }
    let old = standing(root, &k.files).ok()?;
    let new = standing(root, &restore_source(root, &saved).ok()?).ok()?;
    let disk = read_files(root, root).ok()?;
    let known = disk.iter().all(|(file, text)| old.get(file) == Some(text) || new.get(file) == Some(text));
    (known && disk != old && disk.keys().eq(new.keys())).then_some((saved, raw, new, disk))
}

/// Finishes what a stop cut off: the files that are left, the receipt, the pointer. The caller holds the lock. A version without a
/// permanent line is not finished: that is the way back to the first rule files, and it ends with the switch, by his command.
pub(super) fn settle(root: &Path) -> Result<(), String> {
    let k = kept(root)?;
    if let Some((saved, raw, new, disk)) = half_placed(root, &k) {
        permanent_lines(root, &release::plain(&new)?)?;
        for (file, text) in &new {
            replace_if(root, file, &disk[file], text)?;
        }
        replace_if(root, APPROVED, &k.raw, &raw)?;
        return activation::remember(root, &saved);
    }
    set_pointer(root)
}

/// The pointer to the last good set, when it is missing or names an older one: all that a stop can leave behind the receipt.
fn set_pointer(root: &Path) -> Result<(), String> {
    let Kept { files, saved: Some(saved), .. } = kept(root)? else { return Ok(()) };
    if points_to(root, &saved) {
        return Ok(());
    }
    activation::check(root, &standing(root, &files)?)?;
    activation::remember(root, &saved)
}

fn points_to(root: &Path, saved: &Previous) -> bool {
    read(root, activation::GOOD).is_ok_and(|s| serde_json::from_str::<Previous>(&s).is_ok_and(|p| p == *saved))
}

/// Every `cys rules` command finishes what a stop cut off. Whoever holds the lock is at work and needs no help.
pub fn finish(pack: &Path) {
    let root = shared_root(pack);
    let undone = || kept(&root).is_ok_and(|k| k.saved.as_ref().is_some_and(|s| !points_to(&root, s)) || half_placed(&root, &k).is_some());
    if activation::enabled(&root) && undone() {
        if let Ok(_lock) = lock(&root) {
            let _ = settle(&root);
        }
    }
}
