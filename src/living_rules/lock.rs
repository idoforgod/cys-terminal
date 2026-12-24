//! Permanent rules. The lock reads the same format for every role and lane.
//! A release always uses this compiled list. No environment or runtime override.
use crate::pack::sha256_hex;
use serde_json::Value;
use std::collections::BTreeMap;

const LIST: &str = include_str!("permanent.jsonl");
const EXPECTED: &str = "7bcae6d004ae257a75b4de6cb4c7aabc729e30b59ed7faa9d7b1f6b88e9c7edc";
const _: () = assert!(!LIST.is_empty());

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str()
}

pub struct Item {
    id: String,
    roles: Vec<String>,
    lanes: Vec<String>,
    files: Vec<String>,
    from: String,
    text: String,
    say: Vec<String>,
    max: Option<u64>,
    min: Option<u64>,
    raw: String,
    same_as: Vec<String>,
}

/// sum of the list this program was made with
pub fn sum() -> String {
    sha256_hex(LIST.as_bytes())
}

/// without quote marks at a line start; every run of blanks and line breaks is one blank
pub fn norm(t: &str) -> String {
    t.lines()
        .flat_map(|l| {
            l.trim_start_matches(|c: char| c == '>' || c.is_whitespace())
                .split_whitespace()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn items() -> Result<Vec<Item>, String> {
    if sum() != EXPECTED {
        return Err("Permanent rule seal mismatch".into());
    }
    let mut out: Vec<Item> = vec![];
    for (i, l) in LIST
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let bad = |w: &str| format!("the built-in list is damaged: line {}: {w}", i + 1);
        let v: Value = serde_json::from_str(l).map_err(|e| bad(&e.to_string()))?;
        let list = |k: &str| {
            v[k].as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .map(String::from)
                .collect::<Vec<_>>()
        };
        let it = Item {
            id: s(&v, "id").ok_or(bad("no id"))?.into(),
            roles: list("roles"),
            lanes: list("lanes"),
            files: list("files"),
            from: s(&v, "from").unwrap_or("?").into(),
            text: norm(s(&v, "text").unwrap_or("")),
            say: list("say"),
            max: v["max"].as_u64(),
            min: v["min"].as_u64(),
            raw: s(&v, "text").unwrap_or("").into(),
            same_as: list("same_as"),
        };
        match s(&v, "kind") {
            Some("words") => {
                if it.text.is_empty()
                    || s(&v, "sha256")
                        != Some(&sha256_hex(v["text"].as_str().unwrap_or("").as_bytes()))
                {
                    return Err(bad("the text has another sum"));
                }
            }
            Some("limit") => {
                if it.say.is_empty()
                    || it
                        .say
                        .iter()
                        .any(|p| p.matches("{n}").count() != 1 || p.trim() == "{n}")
                    || it.max.is_none() && it.min.is_none()
                {
                    return Err(bad("a limit needs say with one {n} each, and max or min"));
                }
            }
            _ => return Err(bad("kind is words or limit")),
        }
        if !it.same_as.is_empty() {
            if let Some(w) = if it.say.is_empty() {
                same_fault(&it, &out)
            } else {
                Some("same_as is for words only".into())
            } {
                return Err(bad(&w));
            }
        }
        if it.roles.is_empty() || it.lanes.is_empty() || out.iter().any(|o| o.id == it.id) {
            return Err(bad("roles or lanes missing, or the id stands twice"));
        }
        out.push(it);
    }
    Ok(out)
}

/// a passage that a seat regrouped from his original message: the original goes to the seats, so every line of the passage has to stand in it,
/// letter for letter (a "- " before a line is no letter), for every role and lane of the passage. None = true.
fn same_fault(i: &Item, all: &[Item]) -> Option<String> {
    let mut o: Vec<&Item> = vec![];
    for w in &i.same_as {
        let Some(a) = all.iter().find(|a| a.id == *w) else {
            return Some(format!(
                "same_as names {w}, which is not in the list before it"
            ));
        };
        if a.text.is_empty() || !a.say.is_empty() || !a.same_as.is_empty() {
            return Some(format!("same_as names {w}, which is no original text"));
        }
        if i.roles.iter().any(|r| !a.role(r)) || i.lanes.iter().any(|l| !a.lane(l)) {
            return Some(format!("{w} does not reach every role and lane of it"));
        }
        o.push(a);
    }
    let bare = |l: &str| {
        let n = norm(l);
        n.strip_prefix("-")
            .map(|x| x.trim_start().to_string())
            .unwrap_or(n)
    };
    let lines: Vec<String> = i.raw.lines().map(bare).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return Some("same_as without a text".into());
    }
    lines
        .iter()
        .find(|l| !o.iter().any(|a| a.text.contains(l.as_str())))
        .map(|l| format!("this line does not stand in {}: {l}", i.same_as.join(", ")))
}

/// every number that stands at {n} of this pattern; `t` and the pattern in small letters
fn numbers(t: &str, pattern: &str) -> Vec<u64> {
    let p = pattern.to_lowercase();
    let (a, b) = p.split_once("{n}").unwrap();
    let digit = |c: char| c.is_ascii_digit() || c == ',';
    let mut out = vec![];
    let mut i = 0;
    while let Some(k) = t[i..].find(|c: char| c.is_ascii_digit()) {
        let at = i + k;
        let end = t[at..]
            .find(|c: char| !digit(c))
            .map_or(t.len(), |x| at + x);
        if t[..at].ends_with(a) && t[end..].starts_with(b) {
            out.push(t[at..end].replace(',', "").parse().unwrap_or(u64::MAX));
        }
        i = end;
    }
    out
}

impl Item {
    fn role(&self, r: &str) -> bool {
        self.roles.iter().any(|x| x == "*" || x == r)
    }
    fn lane(&self, l: &str) -> bool {
        self.lanes.iter().any(|x| x == "*" || x == l)
    }
    /// what is wrong with this item in a text (already through `norm`)
    fn fault(&self, t: &str) -> Option<String> {
        if self.say.is_empty() {
            if t.contains(&self.text) {
                return None;
            }
            let all: Vec<char> = self.text.chars().collect();
            // the longest beginning that is still there says whether the line was changed or left out
            let (mut lo, mut hi) = (0, all.len());
            while lo < hi {
                let mid = (lo + hi + 1) / 2;
                if t.contains(&all[..mid].iter().collect::<String>()) {
                    lo = mid
                } else {
                    hi = mid - 1
                }
            }
            return Some(if lo * 5 >= all.len() && lo > 5 {
                format!("changed or cut after letter {lo} of {}", all.len())
            } else {
                "not there".into()
            });
        }
        let low = t.to_lowercase();
        let n: Vec<u64> = self.say.iter().flat_map(|p| numbers(&low, p)).collect();
        if let Some(x) = n.iter().find(|x| self.max.map_or(false, |m| **x > m)) {
            return Some(format!("loosened: {x}, at most {}", self.max.unwrap()));
        }
        if let Some(x) = n.iter().find(|x| self.min.map_or(false, |m| **x < m)) {
            return Some(format!("loosened: {x}, at least {}", self.min.unwrap()));
        }
        if n.is_empty() {
            Some(format!(
                "no number where the list looks for it ({})",
                self.say.join(" | ")
            ))
        } else {
            None
        }
    }
}

/// item -> (what, the roles it happened to)
pub type Faults = BTreeMap<(String, String), Vec<String>>;

/// what the text one role gets lacks
pub fn role(lane: &str, role: &str, text: &str, out: &mut Faults) -> Result<(), String> {
    let t = norm(text);
    for i in items()?
        .iter()
        .filter(|i| i.same_as.is_empty() && i.role(role) && i.lane(lane))
    {
        if let Some(w) = i.fault(&t) {
            let r = out
                .entry((format!("{} ({})", i.id, i.from), w))
                .or_default();
            if !r.iter().any(|x| x == role) {
                r.push(role.into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn it(id: &str, text: &str, roles: &[&str], lanes: &[&str], same: &[&str]) -> Item {
        let l = |x: &[&str]| x.iter().map(|y| y.to_string()).collect::<Vec<_>>();
        Item {
            id: id.into(),
            roles: l(roles),
            lanes: l(lanes),
            files: vec![],
            from: "t".into(),
            text: norm(text),
            raw: text.into(),
            say: vec![],
            max: None,
            min: None,
            same_as: l(same),
        }
    }
    /// a passage may lean on another one only when each of its lines stands there, for every seat that needs it
    #[test]
    fn same_as_must_be_true() {
        let a = || {
            it(
                "A",
                "Never lie. Say it at once.\nAsk him first.",
                &["*"],
                &["*"],
                &[],
            )
        };
        let bad = |t: &str, roles: &[&str], lanes: &[&str], same: &[&str], a: Item| {
            same_fault(&it("B", t, roles, lanes, same), &[a])
        };
        assert_eq!(
            bad(
                "- Ask him first.\n- Never lie.",
                &["*"],
                &["*"],
                &["A"],
                a()
            ),
            None
        );
        assert!(bad(
            "- Ask him first.\n- Never lie!",
            &["*"],
            &["*"],
            &["A"],
            a()
        )
        .unwrap()
        .contains("Never lie!"));
        assert!(bad("- Ask him.", &["*"], &["*"], &["C"], a())
            .unwrap()
            .contains("C"));
        assert!(bad(
            "- Never lie.",
            &["*"],
            &["*"],
            &["A"],
            it("A", "Never lie.", &["cso"], &["*"], &[])
        )
        .is_some());
        assert!(bad(
            "- Never lie.",
            &["*"],
            &["*"],
            &["A"],
            it("A", "Never lie.", &["*"], &["base"], &[])
        )
        .is_some());
        assert!(bad(
            "- Never lie.",
            &["*"],
            &["*"],
            &["A"],
            it("A", "Never lie.", &["*"], &["*"], &["D"])
        )
        .is_some());
        assert!(bad("- ", &["*"], &["*"], &["A"], a()).is_some());
    }
}

/// Non-duplicate original text. The receiver must still check role and lane.
pub fn required(lane: &str, role: &str) -> Result<Vec<(String, String)>, String> {
    Ok(items()?
        .into_iter()
        .filter(|i| i.same_as.is_empty() && i.role(role) && i.lane(lane))
        .map(|i| (i.id, i.raw))
        .collect())
}

#[cfg(test)]
#[test]
fn product_seal_and_roles() {
    let list = items().unwrap();
    assert_eq!(list.len(), 52);
    assert_eq!(list.iter().filter(|i| !i.same_as.is_empty()).count(), 2);
    for role in [
        "master",
        "cso",
        "worker",
        "supervisor",
        "reviewer-1",
        "reviewer-2",
    ] {
        let selected = required("department", role).unwrap();
        for id in ["P-055", "P-307", "P-309"] {
            assert_eq!(selected.iter().filter(|(k, _)| k == id).count(), 1);
        }
        assert!(!selected
            .iter()
            .any(|(id, _)| matches!(id.as_str(), "P-095a" | "P-095b" | "P-116" | "P-118")));
    }
    assert!(required("base", "master")
        .unwrap()
        .iter()
        .any(|(id, _)| id == "P-116"));
}

#[cfg(test)]
#[test]
fn ordinary_product_defaults_stay_outside_the_seal() {
    let entries = items().unwrap();
    for id in [
        "P-011", "P-053", "P-057", "P-063", "P-019", "P-021", "P-024a", "P-024b", "P-037", "P-047",
        "P-049", "P-050", "P-051", "P-099", "P-106", "P-107", "P-158", "P-229",
    ] {
        assert!(!entries.iter().any(|e| e.id == id), "{id} entered the seal");
    }
}
