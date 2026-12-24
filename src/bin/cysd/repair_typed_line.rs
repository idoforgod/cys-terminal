//! 0156-OWNERMARK (row 83): what the owner's own keys said. Before, any key of his left a bare time, and the next message record counted
//! as his whoever sent it. Now his Enter closes the line he typed, and a record counts only for what stood in that line.
//!
//! Kept, in memory only: the word under the cursor, and of the finished words the rule files, the numbers and whether every word was a
//! yes. Never the line, and nothing after his Enter but those flags. What the reader cannot follow (an arrow, a line from the history, a
//! completed name) drops what stood before it: not sure is not his, and he types it once more.

use super::{in_doc_name, named_rule_docs};
use cys::repair::owner_origin as oo;

/// The longest word that is read, in bytes (a path of a rule file is shorter).
const WORD_MAX: usize = 256;
/// A longer piece without paste marks is a paste: a key gives one character, an input method a syllable or two.
const PIECE_MAX: usize = 8;

/// What the lines held that he entered since the last message record.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Entered {
    pub at: f64,
    /// rule documents, as [`named_rule_docs`] gives them
    pub names: Vec<String>,
    /// the same of a line that was an approval and nothing else (「soul.md 승인」): no order to repair them
    pub approved: Vec<String>,
    /// an approval: the digest of each file it names, at his Enter; his word is for that text
    pub texts: std::collections::BTreeMap<String, String>,
    pub numbers: Vec<u32>,
    /// the last of these lines was a yes and nothing else
    pub yes: bool,
    /// the last of these lines was one of [`oo::HIS_LINES`] and nothing else
    pub decides: Option<oo::HisLine>,
    /// the lines before it, each with its own time
    earlier: Vec<Entered>,
}

impl Entered {
    /// Two lines before one record (the seat was busy): it may be the record of either.
    pub(crate) fn after(mut self, mut older: Entered) -> Entered {
        self.earlier = std::mem::take(&mut older.earlier);
        self.earlier.push(older);
        let at = self.at;
        self.earlier.retain(|e| e.stands(at));
        self
    }

    /// What of these lines is good for a record at `now`: each for half an hour after its own Enter.
    pub(crate) fn good_at(mut self, now: f64) -> Option<Entered> {
        // the oldest last: of a file that changed between two of his lines the text of the first one counts
        for e in std::mem::take(&mut self.earlier).into_iter().rev().filter(|e| e.stands(now)) {
            self.names.extend(e.names);
            self.approved.extend(e.approved);
            self.texts.extend(e.texts);
            self.numbers.extend(e.numbers);
        }
        self.stands(now).then_some(self)
    }

    fn stands(&self, now: f64) -> bool {
        now >= self.at && now - self.at <= oo::TYPING_MARK_SECS as f64
    }
}

/// The line he is typing now.
#[derive(Debug, Default, Clone)]
pub(crate) struct TypedLine {
    word: String,
    /// characters in the line
    len: usize,
    /// up to here one Backspace may take more than one character (a paste, a sign made of several)
    lump: usize,
    /// what the finished words held, each with the length of the line at its end
    names: Vec<(String, usize)>,
    numbers: Vec<(u32, usize)>,
    /// every finished word is a yes; `None` = no finished word
    yes: Option<bool>,
    /// a finished word was an approval word; one was neither that nor the name of a rule document
    approves: bool,
    other: bool,
    /// finished words, and one bit for each of [`oo::HIS_LINES`] that they do not follow from the first word on
    words: usize,
    differs: u8,
    /// between the marks of a paste: an Enter in it is a line break
    pasting: bool,
    /// Backspace went back into a finished word: the word under the cursor is not known
    torn: bool,
    /// something moved or replaced the line; only Enter ends this
    lost: bool,
}

impl TypedLine {
    /// One piece from the app: a key, a syllable, a paste, or something the terminal says by itself. `Some` = he pressed Enter.
    pub(crate) fn feed(&mut self, piece: &str, at: f64) -> Option<Entered> {
        let bare_paste = !piece.contains('\u{1b}') && piece.chars().count() > PIECE_MAX;
        let mut rest = piece;
        while let Some(c) = rest.chars().next() {
            let (sign, after) = rest.split_at(if c == '\u{1b}' { escape_len(rest) } else { c.len_utf8() });
            rest = after;
            match c {
                '\u{1b}' if sign == oo::BRACKETED_PASTE_START => self.pasting = true,
                '\u{1b}' if sign == oo::BRACKETED_PASTE_END => {
                    self.pasting = false;
                    self.lump = self.len;
                }
                '\u{1b}' => self.escape(sign),
                // his Enter stands at the end of a piece and outside a paste (the app sends a paste whole, with both marks); any other
                // Enter is a line break in his text, and so is `\` + Enter
                '\r' if rest.is_empty() && !self.pasting && !self.word.ends_with('\\') => return self.enter(at),
                // a line break that is not his Enter: no approval and no yes comes of this line (ruling D7)
                '\r' | '\n' => {
                    self.space();
                    self.yes = Some(false);
                    self.other = true;
                    self.differs = u8::MAX;
                }
                '\t' if piece == "\t" => self.lose(),
                '\u{7f}' => self.backspace(),
                _ if c.is_whitespace() => self.space(),
                _ if c.is_control() => self.lose(),
                _ => self.push(c),
            }
        }
        if bare_paste {
            self.lump = self.len;
        }
        None
    }

    /// A question was registered: what he has begun before it is no answer to it.
    pub(crate) fn question_asked(&mut self) {
        if self.len > 0 {
            self.lose();
        }
    }

    fn enter(&mut self, at: f64) -> Option<Entered> {
        self.end_word();
        let line = std::mem::take(self);
        let names = line.names.into_iter().map(|(n, _)| n).collect();
        let approval = line.approves && !line.other && !line.lost;
        let (names, approved) = if approval { (Vec::new(), names) } else { (names, Vec::new()) };
        let decides = oo::HIS_LINES
            .iter()
            .enumerate()
            .find(|(i, (words, _))| words.len() == line.words && line.differs & (1u8 << i) == 0)
            .map(|(_, (_, what))| *what);
        (line.yes.is_some() || line.lost).then(|| Entered {
            at,
            names,
            approved,
            numbers: line.numbers.into_iter().map(|(n, _)| n).collect(),
            yes: line.yes == Some(true) && !line.lost,
            decides: decides.filter(|_| !line.lost),
            ..Default::default()
        })
    }

    fn push(&mut self, c: char) {
        self.len += 1;
        // Latin letters and whole Korean syllables go one by one; of any other sign nobody knows here
        if !(c.is_ascii() || matches!(c, '\u{ac00}'..='\u{d7a3}' | '\u{3131}'..='\u{318e}')) {
            self.lump = self.len;
        }
        if self.word.len() < WORD_MAX {
            self.word.push(c);
        } else {
            self.torn = true;
        }
    }

    fn space(&mut self) {
        self.end_word();
        self.len += 1;
    }

    fn end_word(&mut self) {
        let word = std::mem::take(&mut self.word);
        if self.torn || !word.is_empty() {
            let said = word.to_lowercase();
            for (i, (words, _)) in oo::HIS_LINES.iter().enumerate() {
                if self.torn || words.get(self.words) != Some(&said.as_str()) {
                    self.differs |= 1u8 << i;
                }
            }
            self.words += 1;
        }
        if std::mem::take(&mut self.torn) {
            self.yes = Some(false);
            self.other = true;
        } else if !word.is_empty() {
            self.yes = Some(self.yes.unwrap_or(true) && oo::is_affirmative(&word));
            let names = named_rule_docs(&word);
            let plain = word.trim_matches([',', '.', ':', '!', '~', '"', '\'', '`']);
            if oo::is_approval_word(plain) {
                self.approves = true;
            } else if names.is_empty() || !plain.chars().all(in_doc_name) {
                self.other = true;
            }
            self.names.extend(names.into_iter().map(|n| (n, self.len)));
            self.numbers.extend(oo::owner_numbers(&word).into_iter().map(|n| (n, self.len)));
        }
    }

    fn backspace(&mut self) {
        if self.len == 0 {
            return;
        }
        if self.len <= self.lump {
            return self.lose();
        }
        self.len -= 1;
        if self.word.pop().is_none() {
            self.torn = true;
        }
        if self.len == 0 && !self.lost {
            *self = TypedLine {
                pasting: self.pasting,
                ..Default::default()
            }; // all erased: a new line
            return;
        }
        // a word stands only while the sign behind it stands
        let len = self.len;
        self.names.retain(|(_, end)| *end < len);
        self.numbers.retain(|(_, end)| *end < len);
    }

    fn lose(&mut self) {
        *self = TypedLine {
            lost: true,
            pasting: self.pasting,
            ..Default::default()
        };
    }

    fn escape(&mut self, seq: &str) {
        match seq {
            "\u{1b}\r" => self.space(), // Shift+Enter: a line break in his text
            _ if from_the_terminal(seq) => {}
            // nothing is typed yet: a click into the window, or Esc to stop the seat
            _ if self.len == 0 && (seq == "\u{1b}" || is_mouse(seq)) => {}
            _ => self.lose(),
        }
    }
}

/// The length in bytes of the escape sequence `s` starts with.
fn escape_len(s: &str) -> usize {
    let mut signs = s.char_indices().skip(1);
    let last = match signs.next() {
        Some((_, '[')) if matches!(signs.clone().next(), Some((_, 'M'))) => signs.nth(3), // the old mouse report: three signs behind it
        Some((_, '[')) => signs.find(|(_, c)| ('@'..='~').contains(c)),
        Some((_, 'O')) => signs.next(),
        Some((_, ']' | 'P' | '_')) => {
            let mut before = ' ';
            signs.find(|(_, c)| {
                let end = *c == '\u{7}' || (before == '\u{1b}' && *c == '\\');
                before = *c;
                end
            })
        }
        other => other,
    };
    last.map_or(s.len(), |(i, c)| i + c.len_utf8())
}

fn is_mouse(seq: &str) -> bool {
    seq.starts_with("\u{1b}[M") || (seq.starts_with("\u{1b}[<") && seq.ends_with(['M', 'm']))
}

/// Focus in and out, mouse movement and wheel, and the answers of the terminal to a program: no key of his, and his line stays as it is.
fn from_the_terminal(seq: &str) -> bool {
    if is_mouse(seq) {
        let button = seq.strip_prefix("\u{1b}[<").and_then(|s| s.split(';').next()).and_then(|b| b.parse::<u32>().ok());
        return button.is_some_and(|b| b & 0b110_0000 != 0); // 32 = moved, 64 = wheel
    }
    match seq.chars().nth(1) {
        Some('[') => seq.ends_with(['I', 'O', 'R', 'c', 'n', 'y', 't']),
        Some(']' | 'P' | '_') => seq.len() > 2,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEL: &str = "\u{7f}";

    fn typed(pieces: &[&str]) -> Option<Entered> {
        let mut line = TypedLine::default();
        let mut last = None;
        for p in pieces {
            last = line.feed(p, 7.0);
        }
        assert!(last.is_none() || line.len == 0 && !line.lost, "his Enter starts a new line");
        last
    }
    fn names(pieces: &[&str]) -> Vec<String> {
        typed(pieces).expect("an entered line").names
    }

    #[test]
    fn only_enter_closes_a_line_and_an_empty_one_is_nothing() {
        for open in ["예", "고쳐라 soul.md", "\u{1b}[200~고쳐라 soul.md\r\u{1b}[201~", "soul.md\\\r", "a\rsoul.md", "\n", "\u{1b}\r"] {
            assert_eq!(typed(&[open]), None, "{open:?}");
        }
        for empty in ["\r", "   \r", "\u{1b}[I\r", "\u{1b}\r\r"] {
            assert_eq!(typed(&[empty]), None, "{empty:?}");
        }
        assert_eq!(
            typed(&["고쳐라 soul.md 3건", "\r"]),
            Some(Entered { at: 7.0, names: vec!["soul.md".into()], numbers: vec![3], ..Default::default() })
        );
    }

    /// The Enter of a paste never closes his line, in however many pieces it comes; what stands behind it still counts as said.
    #[test]
    fn an_enter_inside_a_paste_is_a_line_break() {
        for paste in [&["\u{1b}[200~soul.md 승인\r이라고 쓰면 되나요?\u{1b}[201~"][..], &["\u{1b}[200~soul.md 승인\r", "이라고 쓰면 되나요?\u{1b}[201~"], &["\u{1b}[200~a\u{3}soul.md\r", "b\u{1b}[201~"], &["\u{1b}[200~예\r\u{1b}[201~"], &["\u{1b}[200~soul.md\r승인\u{1b}[201~"], &["soul.md 승인\r\n예"]] {
            assert_eq!(typed(paste), None, "{paste:?}");
            let e = typed(&[paste, &["\r"]].concat()).unwrap();
            assert!(e.approved.is_empty() && !e.yes, "{paste:?}: {e:?}");
        }
    }

    #[test]
    fn an_approval_is_a_line_of_names_and_approval_words_and_nothing_else() {
        for approval in ["soul.md 승인", "승인합니다: directives/x_directive.md", "approve `soul.md`!", "soul.md, claude.md 승인해.", "\u{1b}[200~soul.md 승인\u{1b}[201~"] {
            let e = typed(&[approval, "\r"]).unwrap();
            assert_eq!((e.names.len(), e.approved.is_empty()), (0, false), "{approval:?}: {e:?}");
        }
        for order in ["soul.md 고쳐줘", "soul.md 승인 하지 마", "soul.md말고 승인", "soul.md 진행해", "soul.md ok", "soul.md", "soul.md 승인?", "soul.md 승인 foo.md"] {
            let e = typed(&[order, "\r"]).unwrap();
            assert_eq!((e.names, e.approved.len()), (vec!["soul.md".to_string()], 0), "{order:?}");
        }
        for unsure in [&["안 ", "\u{1b}[D", "soul.md 승인", "\r"][..], &["soul.md 안 ", DEL, DEL, "승인", "\r"]] {
            assert!(typed(unsure).unwrap().approved.is_empty(), "{unsure:?}");
        }
    }

    /// Every rule file we ship has a name here, bare or with its path; a file he has added himself has one by its place, as the line that
    /// tells him prints it. Nothing else is a name, and a word that is no name makes no approval.
    #[test]
    fn every_rule_file_has_a_name_here() {
        for said in ["ABSOLUTE_RULES.md", "directives/RADIO_CONTRACT.md", "directives/My-Rules.md", "./directives/My-Rules.md", "/a/pack/directives/My-Rules.md", "directives\\My-Rules.md"] {
            let e = typed(&[said, " 승인", "\r"]).unwrap();
            assert_eq!((e.names.len(), e.approved), (0, vec![said.replace('\\', "/").to_lowercase()]), "{said}");
        }
        for none in ["My-Rules.md", "docs/notes.md", "directives/old/notes.md", "directives/notes.txt", "mydirectives/notes.md", "directives/.md"] {
            let e = typed(&[none, " 승인", "\r"]).unwrap();
            assert!(e.names.is_empty() && e.approved.is_empty(), "{none}: {e:?}");
            assert!(typed(&["soul.md 승인 ", none, "\r"]).unwrap().approved.is_empty(), "{none} beside a name");
        }
    }

    #[test]
    fn a_yes_is_a_line_of_nothing_but_yes() {
        for yes in ["예", "예, 켜줘", "네!", " ok ", "\u{1b}[200~예\u{1b}[201~"] {
            assert!(typed(&[yes, "\r"]).unwrap().yes, "{yes:?}");
        }
        for no in ["아니", "예 아니", "예?", "예 soul.md", "그건 예"] {
            assert!(!typed(&[no, "\r"]).unwrap().yes, "{no:?}");
        }
        assert!(typed(&["안", " ", DEL, DEL, "예", "\r"]).unwrap().yes, "all erased, then a yes");
        assert!(!typed(&["안 돼 ", DEL, DEL, "예", "\r"]).unwrap().yes, "a rest stands before it");
    }

    #[test]
    fn what_cannot_be_followed_drops_what_stood_before_it() {
        for lost in ["\u{1b}[D", "\u{1b}[A", "\u{1b}OA", "\u{1b}", "\u{1b}b", "\u{1b}[3~", "\u{1b}[<0;10;5M", "\u{1b}[M !!", "\t", "\u{1}", "\u{3}", "\u{15}", "\u{17}", "\u{8}"] {
            let e = typed(&["soul.md 3 ", lost, "\r"]).expect("still an entered line");
            assert!(e.names.is_empty() && e.numbers.is_empty() && !e.yes, "{lost:?}: {e:?}");
            assert!(!typed(&["안 ", lost, "예", "\r"]).unwrap().yes, "{lost:?} before a yes");
            assert_eq!(names(&["x ", lost, "soul.md", "\r"]), ["soul.md"], "{lost:?}: typed after it, it counts");
        }
        assert!(!typed(&["\u{1b}[A", "예", "\r"]).unwrap().yes, "a line from the history stands before the yes");
        assert!(!typed(&["\t", "예", "\r"]).unwrap().yes, "a completed text stands before the yes");
    }

    #[test]
    fn what_the_terminal_says_by_itself_changes_nothing() {
        for noise in [
            "\u{1b}[I", "\u{1b}[O", "\u{1b}[<35;10;5M", "\u{1b}[<65;10;5M", "\u{1b}[12;40R", "\u{1b}[?1;2c", "\u{1b}[>0;276;0c", "\u{1b}[0n",
            "\u{1b}]11;rgb:0000/0000/0000\u{7}", "\u{1b}]11;rgb:ffff/ffff/ffff\u{1b}\\", "\u{1b}P1$r0m\u{1b}\\",
        ] {
            assert_eq!(names(&["so", noise, "ul.md", noise, "\r"]), ["soul.md"], "{noise:?}");
            assert!(typed(&[noise, "예", noise, "\r"]).unwrap().yes, "{noise:?}");
        }
        for before in ["\u{1b}", "\u{1b}[<0;10;5M", "\u{1b}[<0;10;5m", "\u{1b}[M !!"] {
            assert!(typed(&[before, "예", "\r"]).unwrap().yes, "{before:?} on an empty line");
        }
    }

    #[test]
    fn backspace_takes_a_name_only_when_it_reaches_it() {
        assert_eq!(names(&["soul.md", " 고처 ", DEL, DEL, "쳐", "\r"]), ["soul.md"]);
        assert!(names(&["soul.md", " 고", DEL, DEL, "x", "\r"]).is_empty(), "the space behind it is gone: soul.mdx");
        assert!(names(&["my ", DEL, "soul.md", "\r"]).is_empty(), "mysoul.md");
        assert_eq!(names(&["my ", DEL, " soul.md", "\r"]), ["soul.md"]);
        assert_eq!(names(&["soul.mf", DEL, "d", "\r"]), ["soul.md"]);
        assert_eq!(names(&["my", " CLAUDE.", "md", " soul.md", " ", DEL, DEL, "\r"]), ["claude.md"]);
    }

    #[test]
    fn one_backspace_can_take_a_whole_paste() {
        for paste in ["\u{1b}[200~soul.md 고쳐\u{1b}[201~", "soul.md 고쳐"] {
            assert_eq!(names(&[paste, " 지금x", DEL, "\r"]), ["soul.md"], "{paste:?}: only what was typed behind it");
            assert!(names(&[paste, DEL, "\r"]).is_empty(), "{paste:?}");
        }
        assert!(names(&["soul.md", " ", "👍🏽", DEL, "\r"]).is_empty(), "a sign made of several");
        assert_eq!(typed(&["\u{1b}[200~soul.md", "\r"]), None, "an Enter before the end mark of a paste is not his");
        assert_eq!(names(&["\u{1b}[200~soul.md", "\r", "\u{1b}[201~", "\r"]), ["soul.md"]);
    }

    #[test]
    fn two_lines_before_one_record_are_kept_together_and_the_last_one_is_the_answer() {
        let (a, b) = (typed(&["고쳐라 soul.md 3", "\r"]).unwrap(), typed(&["예", "\r"]).unwrap());
        let both = b.after(a).good_at(7.0).unwrap();
        assert_eq!((both.names, both.numbers, both.yes), (vec!["soul.md".to_string()], vec![3], true));
    }

    #[test]
    fn a_line_that_decides_holds_its_words_and_nothing_else() {
        use oo::HisLine::{Fitting, RulesOff};
        for (line, what) in [("규칙 끄기", RulesOff), ("Rules  OFF ", RulesOff), ("규칙 다듬기 허락", Fitting(true)), ("rules fitting yes", Fitting(true)), ("규칙 다듬기 중지", Fitting(false)), ("Rules fitting NO", Fitting(false))] {
            assert_eq!(typed(&[line, "\r"]).unwrap().decides, Some(what), "{line}");
            assert_eq!(oo::his_line(line), Some(what), "{line}");
        }
        for line in ["규칙", "규칙 다듬기", "규칙 다듬기 끄기", "규칙 다듬기 허락 하지 마", "이 규칙 다듬기 허락", "규칙 다듬기 허락?", "rules yes", "rules fitting off", "허락"] {
            assert_eq!(typed(&[line, "\r"]).unwrap().decides, None, "{line}");
            assert_eq!(oo::his_line(line), None, "{line}");
        }
        for keys in [&["규칙 다듬기 허락", "\u{1b}[A", "\r"][..], &["규칙 다듬기\n", "허락", "\r"], &["규칙 다듬기 허락\n", "\r"], &["규칙 다듬기 안", DEL, DEL, " 허락", "\r"]] {
            assert_eq!(typed(keys).unwrap().decides, None, "{keys:?}");
        }
    }

    #[test]
    fn a_question_in_the_middle_of_a_line_and_a_word_without_end() {
        let mut line = TypedLine::default();
        line.question_asked();
        line.feed("예", 1.0);
        assert!(line.clone().feed("\r", 1.0).unwrap().yes, "a line begun after the question");
        line.question_asked();
        line.feed("예", 2.0);
        assert!(!line.feed("\r", 2.0).unwrap().yes);
        let long = "/a".repeat(200) + "/soul.md";
        assert!(names(&[long.as_str(), "\r"]).is_empty());
    }
}
