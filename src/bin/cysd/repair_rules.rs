//! A7372-1, R7: the verb behind `cys rules approve`. The master's seat hands over the tokens the owner's own typed lines gave (one for each
//! file); the daemon looks at them, and `living_rules::own` takes the text in. Nothing here writes into the pack. And the question of
//! `cys rules off` below an agent: has he typed 「규칙 끄기」 to this seat? (`living_rules::off_gate`) Then the other way in, a repair of
//! a rule file that he ordered: it reaches the seats with its commit. And the one notice of a change that waits.

use super::{Caller, Ctx, VerbError};
use cys::living_rules::{is_rule, own};
use cys::repair::ledger::{self, RepairRecord};
use cys::repair::owner_origin as oo;
use cys::repair::types::{RepairState, TargetState, ERR_PRECONDITION};
use serde_json::{json, Value};
use std::path::Path;

/// `rules_approve {owner_tokens: [..]}` -> `{version, files, waiting}`. All the files or none. The words are spent when every check has
/// passed and before anything is in force: a refusal costs him nothing, and no word is good for two sets.
pub(crate) fn rules_approve(ctx: &Ctx<'_>, _caller: &Caller, p: &Value) -> Result<Value, VerbError> {
    let refuse = |why: String| VerbError::new(ERR_PRECONDITION, why);
    own::of_this_pack(&ctx.pack_dir).map_err(refuse)?;
    let given: Option<Vec<&str>> = p.get("owner_tokens").and_then(Value::as_array).and_then(|a| a.iter().map(Value::as_str).collect());
    let mut given = given.unwrap_or_default();
    given.sort_unstable();
    given.dedup();
    if given.is_empty() {
        return Err(refuse(
            "승인에는 주인 지시 표가 필요합니다 — 주인이 '<파일> 승인'이라고 말하면 `cys repair owner-token --path <파일>` 로 받습니다".into(),
        ));
    }
    let held = |token: &str| -> Result<oo::OwnerToken, VerbError> {
        let t = oo::read_token_in(&ctx.root, &oo::token_sha256(token))?
            .ok_or_else(|| refuse("이 주인 지시 표는 이 설치에서 발급된 적이 없습니다".into()))?;
        oo::check_token_for_approval(&t, &ctx.lane, ctx.now).map_err(refuse)?;
        Ok(t)
    };
    let mut words = Vec::new();
    for token in &given {
        let t = held(token)?;
        let origin = own::Origin {
            token_sha256: t.token_sha256,
            prompt_digest: t.prompt_digest,
            seat: t.issued_to_seat,
            at: ctx.now as u64,
            by: "rules approve".into(),
        };
        let text_sha256 = t.text_sha256.unwrap_or_default();
        words.extend(t.paths.into_iter().map(|file| own::Word { file, text_sha256: text_sha256.clone(), origin: origin.clone() }));
    }
    // called under the lock of the rule files: of two calls with one word the second finds it spent
    let spend = || -> Result<(), String> {
        for token in &given {
            let mut t = held(token).map_err(|e| e.message)?;
            t.used_at = Some(ctx.now);
            oo::write_token_in(&ctx.root, &t).map_err(|e| VerbError::from(e).message)?;
        }
        Ok(())
    };
    let done = own::take_in(&ctx.pack_dir, &words, &spend).map_err(refuse)?;
    Ok(json!({"version": done.version, "files": done.files, "waiting": done.waiting}))
}

/// His line 「규칙 끄기」, the latest he typed to the seat that asks and not older than half an hour. Asking takes it: one line, one `off`.
pub(crate) fn rules_off(ctx: &Ctx<'_>, caller: &Caller) -> Result<Value, VerbError> {
    let seat = caller.seat().ok_or_else(|| VerbError::refused("좌석이 없습니다"))?;
    let mut seats = ctx.prompts.lock().unwrap_or_else(|e| e.into_inner());
    let his = seats.get_mut(&seat).is_some_and(|r| {
        let fresh = r.last_typed.as_ref().is_some_and(|(_, at)| ctx.now - at <= oo::TYPING_MARK_SECS as f64);
        r.decides.take() == Some(oo::HisLine::RulesOff) && fresh
    });
    if his {
        Ok(json!({"off": "once"}))
    } else {
        Err(VerbError::new(ERR_PRECONDITION, "주인이 방금 이 창에 '규칙 끄기'라고 친 줄이 없습니다"))
    }
}

/// The rule files of a repair that he ordered and whose text is new, as verified, with the word it was begun on. `true` = the repair began
/// on the approved text. Where it did not, a change was waiting there already: the repair would carry that one in with it, and nobody has
/// asked him about it.
fn words_of(ctx: &Ctx<'_>, rec: &RepairRecord, states: &[(String, TargetState)]) -> Result<Vec<(own::Word, bool)>, VerbError> {
    let Some(sha) = rec.owner_token_sha256.as_ref().filter(|_| own::in_use(&ctx.pack_dir)) else { return Ok(Vec::new()) };
    let token = oo::read_token_in(&ctx.root, sha)?;
    let approved = |rel: &str, state: &TargetState| matches!(state, TargetState::File { sha256, .. } if own::is_approved(&ctx.pack_dir, rel, sha256));
    let mut words = Vec::new();
    for (rel, state) in states.iter().filter(|(rel, state)| is_rule(rel) && !approved(rel, state)) {
        let TargetState::File { sha256, .. } = state else { continue };
        let origin = own::Origin {
            token_sha256: sha.clone(),
            prompt_digest: token.as_ref().map(|t| t.prompt_digest.clone()).unwrap_or_default(),
            seat: token.as_ref().map(|t| t.issued_to_seat).unwrap_or_default(),
            at: ctx.now as u64,
            by: format!("repair {}", rec.id.as_str()),
        };
        let clean = token.is_some() && rec.files.iter().any(|f| f.rel == *rel && approved(rel, &f.pre.state()));
        words.push((own::Word { file: rel.clone(), text_sha256: sha256.clone(), origin }, clean));
    }
    Ok(words)
}

/// Before a commit: a rule text that could not reach the seats, a cut permanent line above all, is refused and nothing is committed.
pub(super) fn may_commit(ctx: &Ctx<'_>, rec: &RepairRecord, states: &[(String, TargetState)]) -> Result<(), VerbError> {
    let words: Vec<own::Word> = words_of(ctx, rec, states)?.into_iter().map(|(word, _)| word).collect();
    own::could_take_in(&ctx.pack_dir, &words).map_err(|why| VerbError::new(ERR_PRECONDITION, format!("{}: {why}", rec.id.as_str())))
}

/// After it: the text is in force for the seats. What stays back is said in the reply; the repair stands in any case.
pub(super) fn publish(ctx: &Ctx<'_>, rec: &RepairRecord, states: &[(String, TargetState)]) -> Vec<String> {
    let said = |why: String| format!("고친 규칙이 아직 창들에 전달되지 않았습니다 — {why}");
    let (ready, held): (Vec<_>, Vec<_>) = match words_of(ctx, rec, states) {
        Ok(words) => words.into_iter().partition(|(_, clean)| *clean),
        Err(e) => return vec![said(e.message)],
    };
    let mut left = Vec::new();
    let ready: Vec<own::Word> = ready.into_iter().map(|(word, _)| word).collect();
    if !ready.is_empty() {
        // his word was used when the repair began
        if let Err(why) = own::take_in(&ctx.pack_dir, &ready, &|| Ok(())) {
            left.push(said(why));
        }
    }
    left.extend(held.iter().map(|(word, _)| {
        said(format!("{0} 에는 이 수리 전부터 승인을 기다리던 글이 있습니다. 주인이 '{0} 승인'이라고 말하면 함께 전달됩니다", word.file))
    }));
    left
}

/// The line for the user on rule files that wait, once for each distinct change; `told` keeps what was said. Nothing while a repair has one
/// of these files in hand: its commit brings the text in, or says itself what is missing.
pub(crate) fn unsaid(ctx: &Ctx<'_>, told: &Path) -> Option<String> {
    if !own::in_use(&ctx.pack_dir) {
        return None;
    }
    let found = cys::rules_approved::check(&ctx.pack_dir);
    if found.waiting.is_empty() {
        return None;
    }
    let now = own::digests(&ctx.pack_dir);
    let mark: Vec<String> = found.waiting.iter().map(|c| format!("{}={}", c.file, now.get(&c.file).map_or("", String::as_str))).collect();
    let mark = mark.join(";");
    let said = match std::fs::read_to_string(told) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return None,
    };
    let in_hand = |r: &RepairRecord| {
        r.origin_lane == ctx.lane
            && r.state == RepairState::InProgress
            && r.files.iter().any(|f| found.waiting.iter().any(|c| c.file == f.rel))
    };
    if said.lines().any(|line| line == mark)
        || ledger::list_ids_in(&ctx.root).iter().any(|id| matches!(ledger::read_record_in(&ctx.root, id), Ok(Some(r)) if in_hand(&r)))
    {
        return None;
    }
    // written first: a notice that gets lost is better than one that comes every ten minutes
    let mut book = std::fs::OpenOptions::new().create(true).append(true).open(told).ok()?;
    std::io::Write::write_all(&mut book, format!("{mark}\n").as_bytes()).ok()?;
    let road = cys::rules_approved::road(&ctx.pack_dir, &found.waiting);
    Some(format!("[규칙] 주인에게 전해 주세요. {} {road}", found.line))
}
