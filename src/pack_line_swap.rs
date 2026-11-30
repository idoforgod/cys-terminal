//! ★S1-BUG1 M47 (RULING-S1-BUG1-11 · -12) — a ONE-release, line-exact swap for EDITED installs of the user-class directives.
//!
//! Why: CSO_DIRECTIVE.md / MASTER_DIRECTIVE.md are user-owned. An update replaces a never-edited copy whole (rule 바), but an
//! edited copy is kept and the new text is only parked as `<rel>.new` - so the 0.15.2 command-line change (the owner's
//! `; echo "rc=$?"` form) never reaches an edited install. Measured on the owner's machine (FIX2-M46): 11 of 15 lanes edited.
//!
//! Rule (RULING-11 A, A+ NO): a whole line that is byte-equal to a shipped OLD line of the fixed table is replaced by the shipped
//! NEW line; nothing else in the file is touched; a line the user edited is never changed, also not inside its command span.
//! The table is DATA (`pack_line_swaps.json`, generated from git diff v0.15.1..road-B tip), not code, and not a pack file.
//! This module holds the table and the PURE decision; the install side effects (backup, write, ledger) live in `pack.rs`
//! (`apply_line_swap`) next to the other install writes. CARRY: the table is emptied in the release after 0.15.2.

use std::collections::HashSet;
use std::sync::OnceLock;

/// The table, embedded at build time (not installed into packs).
pub const TABLE_JSON: &str = include_str!("pack_line_swaps.json");

/// One table entry: in `rel`, a whole line byte-equal to `old` becomes `new`. `key` = the command span of `old` - used only to
/// tell an edited line (key present) from an absent one in the notice; it never selects a line for replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub rel: String,
    pub old: String,
    pub new: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    /// The release the table belongs to ("0.15.2") - written into every ledger line.
    pub tag: String,
    pub entries: Vec<Entry>,
}

/// Strict parse: a table with a missing field is refused whole (no partial table).
pub fn parse(json: &str) -> Result<Table, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not JSON: {e}"))?;
    let tag = v.get("table").and_then(|t| t.as_str()).ok_or("no `table` tag")?.to_string();
    let arr = v.get("entries").and_then(|e| e.as_array()).ok_or("no `entries` array")?;
    let mut entries = Vec::with_capacity(arr.len());
    for (i, e) in arr.iter().enumerate() {
        let f = |k: &str| -> Result<String, String> {
            match e.get(k).and_then(|x| x.as_str()) {
                Some(s) if !s.is_empty() && !s.contains('\n') => Ok(s.to_string()),
                _ => Err(format!("entry {i}: `{k}` missing, empty or multi-line")),
            }
        };
        entries.push(Entry { rel: f("rel")?, old: f("old")?, new: f("new")?, key: f("key")? });
    }
    Ok(Table { tag, entries })
}

/// The embedded table. An unreadable table means NO swap this run (fail-safe: the file stays as it is, `.new` as today).
pub fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        parse(TABLE_JSON).unwrap_or_else(|e| {
            eprintln!("[init-pack] ⚠ line-swap table unreadable ({e}) - no line swap this run");
            Table::default()
        })
    })
}

/// Does the table have entries for this pack-relative path?
pub fn applies_to(rel: &str) -> bool {
    table().entries.iter().any(|e| e.rel == rel)
}

/// One line of the result: `line` = 1-based line number in the file (None = the line is absent), `new` = the shipped new line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub line: Option<usize>,
    pub new: String,
}

/// The pure result for one file. Line numbers are the same before and after (one line for one line).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Swap {
    /// The file text with every byte-equal OLD line replaced (equal to the input when nothing matched).
    pub text: String,
    /// Lines replaced (line number, the new line), in line order.
    pub replaced: Vec<Left>,
    /// Entries whose command is in a line that differs from OLD (the user's line - left alone).
    pub left_edited: Vec<Left>,
    /// Entries with no such line at all (an older text).
    pub left_absent: Vec<Left>,
}

impl Swap {
    /// What the notice carries when the swap ran: the edited and the absent lines.
    pub fn left(&self) -> Vec<Left> {
        self.left_edited.iter().chain(self.left_absent.iter()).cloned().collect()
    }
    /// What the notice carries when the file was NOT changed (CEO-promoted, read-only, backup failed): every table line.
    pub fn left_all(&self) -> Vec<Left> {
        let mut v: Vec<Left> = self.replaced.iter().chain(self.left_edited.iter()).cloned().collect();
        v.sort_by_key(|l| l.line);
        v.extend(self.left_absent.iter().cloned());
        v
    }
}

/// [`line_swap_with`] on the embedded table. None = the table has no entry for `rel`.
pub fn line_swap(rel: &str, disk: &str) -> Option<Swap> {
    line_swap_with(table(), rel, disk)
}

/// The pure decision (no IO). None = no entry for `rel`.
///
/// Per entry: every whole line byte-equal to `old` -> `new` (replaced); else a line byte-equal to `new` -> nothing (already
/// new); else the entry is left: EDITED when a line still holds its command (`key`), ABSENT when none does. A line that is
/// another entry's `old`/`new` line is that entry's line, never an edit of this one. Entries sharing one command (CSO :269 and
/// :321) take the remaining command lines in order (file order to table order), so two leftovers never point at one line.
pub fn line_swap_with(t: &Table, rel: &str, disk: &str) -> Option<Swap> {
    let es: Vec<&Entry> = t.entries.iter().filter(|e| e.rel == rel).collect();
    if es.is_empty() {
        return None;
    }
    let lines: Vec<&str> = disk.split('\n').collect();
    let own: HashSet<&str> = es.iter().flat_map(|e| [e.old.as_str(), e.new.as_str()]).collect();
    let mut out: Vec<&str> = lines.clone();
    let mut swap = Swap::default();
    let mut unresolved: Vec<&Entry> = Vec::new();
    for e in &es {
        let hits: Vec<usize> = (0..lines.len()).filter(|&i| lines[i] == e.old).collect();
        if !hits.is_empty() {
            for i in hits {
                out[i] = e.new.as_str();
                swap.replaced.push(Left { line: Some(i + 1), new: e.new.clone() });
            }
        } else if !lines.contains(&e.new.as_str()) {
            unresolved.push(e);
        }
    }
    // Leftovers, grouped by command: the n-th unresolved entry of a command takes the n-th remaining line holding it.
    let mut taken: HashSet<usize> = HashSet::new();
    for e in &unresolved {
        let at = (0..lines.len())
            .find(|&i| !taken.contains(&i) && !own.contains(lines[i]) && lines[i].contains(e.key.as_str()));
        match at {
            Some(i) => {
                taken.insert(i);
                swap.left_edited.push(Left { line: Some(i + 1), new: e.new.clone() });
            }
            None => swap.left_absent.push(Left { line: None, new: e.new.clone() }),
        }
    }
    swap.replaced.sort_by_key(|l| l.line);
    swap.left_edited.sort_by_key(|l| l.line);
    swap.text = out.join("\n");
    Some(swap)
}

/// Test helper (other modules' tests): the real v0.15.1 text of `rel` (a fixture), checked against the measured v0.15.1
/// sha256.
#[cfg(test)]
pub(crate) fn v0151_text_for_tests(rel: &str) -> String {
    tests::v0151(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSO: &str = "directives/CSO_DIRECTIVE.md";
    const MASTER: &str = "directives/MASTER_DIRECTIVE.md";
    /// sha256 of the v0.15.1 (67ff59c2) shipped files - measured with `git show 67ff59c2:cysjavis-pack/<rel> | shasum -a 256`.
    const V0151_SHA: [(&str, &str); 2] = [
        (CSO, "ebfc2a2fa1836cff4b454a0b2d07f7b0f063c4511b27f83e5a7e59dbad23ec16"),
        (MASTER, "33d2ab85a8773150b6ed0ef0ea6a3a972d9073a0b0fc2922d7f9c9779ba5eab2"),
    ];

    fn embedded(rel: &str) -> &'static str {
        crate::pack::PACK_ALL.iter().find(|(r, _)| *r == rel).map(|(_, c)| *c).expect("embedded file")
    }
    fn sha(s: &str) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(s.as_bytes()))
    }
    /// The real v0.15.1 text of `rel`, from a fixture holding the released bytes (`git show v0.15.1:cysjavis-pack/<rel>`);
    /// its sha256 must be the measured v0.15.1 hash, so the fixture is the real old file, not a circular construction.
    /// 0.15.2 units edit both shipped files also outside the table, so reversing the table swap of a shipped file no longer
    /// gives the old file (integration triage 2026-11-26: CSO; CI-GREEN 2026-11-30: MASTER).
    pub(super) fn v0151(rel: &str) -> String {
        let text = match rel {
            CSO => include_str!("pack_line_swap_fixtures/v0.15.1/CSO_DIRECTIVE.md"),
            MASTER => include_str!("pack_line_swap_fixtures/v0.15.1/MASTER_DIRECTIVE.md"),
            _ => panic!("{rel}: no v0.15.1 fixture"),
        }
        .to_string();
        let want = V0151_SHA.iter().find(|(r, _)| *r == rel).unwrap().1;
        assert_eq!(sha(&text), want, "{rel}: this text is not the v0.15.1 file");
        text
    }

    /// T11 - table honesty: 11 entries (CSO 5 + MASTER 6, the M41 user-class rows), each NEW once in the shipped file, each OLD
    /// absent from it, NEW = OLD with the owner's form inserted at the end of `key`, OLD unique per file.
    #[test]
    fn t11_table_is_the_m41_user_class_rows_and_matches_the_shipped_files() {
        let t = parse(TABLE_JSON).expect("table parses");
        assert_eq!(t.tag, "0.15.2");
        assert_eq!(t.entries.iter().filter(|e| e.rel == CSO).count(), 5);
        assert_eq!(t.entries.iter().filter(|e| e.rel == MASTER).count(), 6);
        assert_eq!(t.entries.len(), 11, "no other file in the table");
        let sfx = "; echo \"rc=$?\"";
        for e in &t.entries {
            let lines: Vec<&str> = embedded(&e.rel).split('\n').collect();
            assert_eq!(lines.iter().filter(|l| **l == e.new).count(), 1, "NEW once in the shipped {}: {}", e.rel, e.new);
            assert_eq!(lines.iter().filter(|l| **l == e.old).count(), 0, "OLD absent from the shipped {}", e.rel);
            let at = e.old.find(&e.key).expect("key inside OLD") + e.key.len();
            assert_eq!(format!("{}{}{}", &e.old[..at], sfx, &e.old[at..]), e.new, "NEW = OLD + form at the key end");
            assert!(e.key.starts_with("python3 ") || e.key.starts_with("cys "), "key is a command: {}", e.key);
        }
        let mut seen = HashSet::new();
        for e in &t.entries {
            assert!(seen.insert((e.rel.as_str(), e.old.as_str())), "OLD duplicated in {}", e.rel);
        }
        // a broken table is refused whole
        assert!(parse(r#"{"table":"x","entries":[{"rel":"a","old":"b","new":"c"}]}"#).is_err());
        assert!(parse("not json").is_err());
    }

    /// T1 - the swap of the real v0.15.1 files changes exactly the table lines and nothing else, and every line it writes is a
    /// line of the shipped file exactly once. (Not "= the shipped file byte for byte": other 0.15.2 units also edit the shipped
    /// CSO file; an edited install gets those edits only through `.new`, an unedited one gets the whole file - T8.)
    #[test]
    fn t1_swap_of_v0151_changes_only_the_table_lines_to_shipped_lines() {
        for (rel, n) in [(CSO, 5), (MASTER, 6)] {
            let old = v0151(rel);
            let s = line_swap(rel, &old).expect("table has the file");
            assert_eq!(s.replaced.len(), n, "{rel}");
            assert!(s.left_edited.is_empty() && s.left_absent.is_empty(), "{rel}");
            let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), s.text.split('\n').collect());
            assert_eq!(a.len(), b.len(), "{rel}: one line for one line");
            let changed: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
            let replaced: Vec<usize> = s.replaced.iter().map(|l| l.line.unwrap() - 1).collect();
            assert_eq!(changed, replaced, "{rel}: only the replaced lines change");
            let shipped: Vec<&str> = embedded(rel).split('\n').collect();
            for &i in &changed {
                assert_eq!(shipped.iter().filter(|l| **l == b[i]).count(), 1, "{rel}: line {} is a shipped line, once", i + 1);
            }
        }
        assert!(line_swap("soul.md", "x").is_none(), "no entry -> None");
    }

    /// T2 - idempotent: a second swap changes nothing and replaces 0.
    #[test]
    fn t2_second_swap_changes_nothing() {
        for rel in [CSO, MASTER] {
            let once = line_swap(rel, &v0151(rel)).unwrap();
            let twice = line_swap(rel, &once.text).unwrap();
            assert_eq!(twice.text, once.text, "{rel}");
            assert!(twice.replaced.is_empty() && twice.left().is_empty(), "{rel}: already new is neither replaced nor left");
        }
    }

    /// T3 - an edited line (trailing space · prose changed · CRLF) is never changed, and is listed with its line number;
    /// every other byte-equal line is still replaced.
    #[test]
    fn t3_edited_lines_are_untouched_and_listed() {
        let base = v0151(CSO);
        let es: Vec<&Entry> = table().entries.iter().filter(|e| e.rel == CSO).collect();
        let lines: Vec<&str> = base.split('\n').collect();
        let pos = |e: &Entry| lines.iter().position(|l| *l == e.old).unwrap();
        let edits: [(usize, Box<dyn Fn(&str) -> String>); 3] = [
            (0, Box::new(|l: &str| format!("{l} "))),
            (1, Box::new(|l: &str| l.replacen("|", "| (edited) ", 1))),
            (3, Box::new(|l: &str| format!("{l}\r"))),
        ];
        let mut m: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        for (k, f) in &edits {
            let i = pos(es[*k]);
            m[i] = f(&m[i]);
            assert_ne!(m[i], es[*k].old, "mutation applied");
        }
        let input = m.join("\n");
        let s = line_swap(CSO, &input).unwrap();
        assert_eq!(s.replaced.len(), 2, "the two unedited lines");
        assert_eq!(s.left_edited.len(), 3);
        for (k, _) in &edits {
            let i = pos(es[*k]);
            assert_eq!(s.text.split('\n').nth(i).unwrap(), m[i], "edited line byte-identical after the swap");
            assert!(s.left_edited.contains(&Left { line: Some(i + 1), new: es[*k].new.clone() }));
        }
        // everything outside the two replaced lines is byte-identical
        let out: Vec<&str> = s.text.split('\n').collect();
        assert_eq!(out.len(), m.len());
        let replaced_at: HashSet<usize> = s.replaced.iter().map(|l| l.line.unwrap() - 1).collect();
        for (i, l) in out.iter().enumerate() {
            if !replaced_at.contains(&i) {
                assert_eq!(*l, m[i], "line {} untouched", i + 1);
            }
        }
    }

    /// T4 - an absent line (an older text) is listed without a line number; two entries sharing one command (CSO :269 / :321)
    /// do not mistake each other's line for an edit.
    #[test]
    fn t4_absent_lines_are_listed_and_shared_commands_do_not_cross() {
        let base = v0151(CSO);
        let es: Vec<&Entry> = table().entries.iter().filter(|e| e.rel == CSO).collect();
        let (a, b) = (es[2], es[4]);
        assert_eq!(a.key, b.key, "fixture: the two entries share one command");
        let without_a: String = base.split('\n').filter(|l| *l != a.old).collect::<Vec<_>>().join("\n");
        let s = line_swap(CSO, &without_a).unwrap();
        assert!(s.left_absent.contains(&Left { line: None, new: a.new.clone() }), "a is absent, not edited by b's line");
        assert!(s.left_edited.is_empty());
        assert_eq!(s.replaced.len(), 4);
        assert_eq!(s.left_all().len(), 5, "left_all = every table line of the file");
    }
}
