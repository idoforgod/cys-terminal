//! R3, the start check of the rule files (owner's prompt v10, chapter 5): are soul.md and the directives, byte for byte, the approved
//! version? `living_rules` (R1) writes the list when it puts a version in place and reads the files; here they are only compared. A
//! difference is one plain line. It never stops a start.
use crate::living_rules::{active, own, shared_root, sums, Files, APPROVED};
use crate::pack::{content_hash_pub, CEO_SEPARATOR};
use serde_json::Value;
use std::path::Path;

const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
const CEO: &str = "directives/CEO_TEMPLATE.md";

/// `state`: "approved", "differs", or not compared at all: "no-list", "unreadable". `line` says it in plain words.
pub struct Check {
    pub state: &'static str,
    pub line: String,
    pub template_sha256: Option<String>,
    /// the rule files that wait for the owner's word, with their new and gone lines
    pub waiting: Vec<own::Change>,
}

/// His sentence is short, so the names stand in it as he has to type them. How long a change waits is the age of the changed file: the
/// check keeps no record of its own.
fn waits(root: &Path, waiting: &[own::Change]) -> String {
    let day = std::time::Duration::from_secs(86_400);
    let old = |c: &own::Change| {
        std::fs::metadata(root.join(&c.file)).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > day))
    };
    let (counts, names): (Vec<String>, Vec<&str>) = waiting.iter().map(|c| (c.count(), c.file.as_str())).unzip();
    let later = if waiting.iter().any(old) { " 그동안 자비스의 새 규칙도 들어오지 않습니다." } else { "" };
    format!(
        "규칙 파일이 바뀌어 주인의 승인을 기다립니다. {}. 승인하기 전까지 창들은 바뀌기 전 내용으로 일합니다.{later} 새 내용으로 일하게 하려면 자비스에게 이렇게 말해 주세요: {} 승인",
        counts.join(" · "),
        names.join(", ")
    )
}

/// For the master, behind the line for the user: the two commands that follow his word. No rule text names them, so they stand where a
/// file waits. Empty while nothing waits.
pub fn road(pack: &Path, waiting: &[own::Change]) -> String {
    if waiting.is_empty() {
        return String::new();
    }
    if shared_root(pack) != *pack {
        return "[마스터에게] 이 부서는 본부의 규칙을 함께 씁니다. 승인은 본부의 마스터가 받습니다.".into();
    }
    let tokens: Vec<String> = waiting.iter().map(|c| format!("`cys repair owner-token --path {}`", c.file)).collect();
    format!(
        "[마스터에게] 주인이 그 말을 창에 직접 친 다음: {} 로 표를 받고, `cys rules approve --owner-token <표>` 로 승인합니다(표가 여럿이면 --owner-token 을 표마다 하나씩, 한 명령으로).",
        tokens.join(" · ")
    )
}

pub fn check(pack: &Path) -> Check {
    let root = shared_root(pack);
    let not = |state, why: String| Check {
        state,
        template_sha256: None,
        waiting: Vec::new(),
        line: format!("규칙 파일을 승인된 판과 비교하지 않았다(통과가 아니다): {why}"),
    };
    // the pack that is read decides, as in `for_delivery`: switched off, what stands there is no approved version
    if !crate::living_rules::activation::enabled(&root) {
        return not("no-list", "꺼져 있음".into());
    }
    let (version, list) = match std::fs::read(root.join(APPROVED)) {
        Ok(b) => match read_list(&b) {
            Some(l) => l,
            None => {
                return not(
                    "unreadable",
                    format!("승인된 판의 목록 {APPROVED} 을 읽을 수 없다"),
                )
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return not("no-list", "승인된 판이 아직 적혀 있지 않다".into())
        }
        Err(e) => {
            return not(
                "unreadable",
                format!("승인된 판의 목록 {APPROVED} 을 열 수 없다({e})"),
            )
        }
    };
    let texts = match active(&root) {
        Ok(t) => t,
        Err(e) => return not("unreadable", e),
    };
    let live = sums(&texts);
    let same = |f: &String, sum: &String| {
        live.get(f) == Some(sum) || (f == MASTER && composed(&texts, sum))
    };
    let names = |v: Vec<&String>| {
        v.into_iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let changed = names(
        list.iter()
            .filter(|(f, sum)| live.contains_key(*f) && !same(f, sum))
            .map(|(f, _)| f)
            .collect(),
    );
    let gone = names(list.keys().filter(|f| !live.contains_key(*f)).collect());
    let extra = names(live.keys().filter(|f| !list.contains_key(*f)).collect());
    let said: Vec<String> = [("바뀜", changed), ("없음", gone), ("승인된 적 없음", extra)]
        .into_iter()
        .filter(|(_, f)| !f.is_empty())
        .map(|(what, f)| format!("{what}: {f}"))
        .collect();
    if said.is_empty() {
        let lane = if crate::pack::dept_scope_of(&root).is_some() {
            "department"
        } else {
            "base"
        };
        if crate::living_rules::release::seal(&texts, lane).is_err() {
            return Check {
                state: "differs",
                template_sha256: None,
                waiting: Vec::new(),
                line: "영구 규칙이 바뀌었습니다. 원래 문구를 확인해 주세요.".into(),
            };
        }
        return Check {
            state: "approved",
            template_sha256: list.get(CEO).cloned(),
            waiting: Vec::new(),
            line: format!("규칙 파일 {}개가 승인된 판({version})과 같다", list.len()),
        };
    }
    let waiting = own::waiting(&root).unwrap_or_default();
    if !waiting.is_empty() {
        let lost: Vec<&str> = list.keys().filter(|f| !live.contains_key(*f)).map(String::as_str).collect();
        let lost = if lost.is_empty() { String::new() } else { format!(". 없는 규칙 파일: {}", lost.join(", ")) };
        return Check {
            state: "differs",
            template_sha256: None,
            line: waits(&root, &waiting) + &lost,
            waiting,
        };
    }
    Check {
        state: "differs",
        template_sha256: None,
        waiting,
        line: format!(
            "규칙 파일이 승인된 판({version})과 다르다. {}. 시작은 그대로 계속한다",
            said.join("; ")
        ),
    }
}

/// The version and the sums of a list of form 1; None = not such a list (an empty one counts as none: it would approve nothing).
fn read_list(bytes: &[u8]) -> Option<(String, Files)> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let files: Option<Files> = v["files"]
        .as_object()?
        .iter()
        .map(|(f, s)| Some((f.clone(), s.as_str()?.to_lowercase())))
        .collect();
    Some((
        v["version"].as_str()?.to_string(),
        files.filter(|f| v["v"] == 1 && !f.is_empty())?,
    ))
}

/// The CEO's directive is put together by the program, with the first department and back with the last one: the head of the CEO
/// template, the separator, the master directive. The approved one counts in both forms, whichever of the two the list holds.
pub(crate) fn matches_files(texts: &Files, list: &Files) -> bool {
    let live = sums(texts);
    live.len() == list.len()
        && list
            .iter()
            .all(|(f, sum)| live.get(f) == Some(sum) || (f == MASTER && composed(texts, sum)))
}

fn composed(texts: &Files, approved: &str) -> bool {
    let (Some(live), Some((own, _))) = (
        texts.get(MASTER),
        texts.get(CEO).and_then(|t| crate::pack::split_ceo(t)),
    ) else {
        return false;
    };
    match crate::pack::split_ceo(live) {
        Some((head, body)) => head.lines().eq(own.lines()) && content_hash_pub(body) == approved,
        None => content_hash_pub(&format!("{own}{CEO_SEPARATOR}{live}")) == approved,
    }
}
