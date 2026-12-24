//! CEO A6043: a text that starts with `!` is not read by the window that gets it. The prompt of claude, codex and gemini runs it as a shell command, and no hook of that window
//! sees it (measured on a scratch seat with claude 2.1.353: typed, queued and from a file). So the daemon delivers no such text, whoever sends it.
//! Not touched: what the owner types himself, a window that is only a shell, and a text with a word or a label before the sign.

pub const CODE: &str = "shell_sign";
/// What the sender reads: what was not done, and what to do.
pub const REFUSAL: &str = "보내지 않았습니다. 느낌표(!)로 시작하는 글은 받는 창이 읽지 않고 컴퓨터 명령으로 실행합니다.\n이렇게 하세요: 맨 앞의 느낌표를 빼거나 그 앞에 말을 붙여 다시 보내세요.";

/// The first sign that stands in the line: spaces, line breaks, invisible characters and terminal sequences show nothing.
fn first_sign(text: &str) -> Option<char> {
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        match c {
            '\u{1b}' => {
                if rest.clone().next() == Some('[') {
                    rest.next();
                    rest.by_ref().find(|c| ('@'..='~').contains(c));
                }
            }
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' => {}
            c if c.is_whitespace() || c.is_control() => {}
            c => return Some(c),
        }
    }
    None
}

/// A text that arrives in one piece (queued, or between paste marks).
pub fn runs(text: &str) -> bool {
    first_sign(text) == Some('!')
}

/// A text typed as it is: a Return in it submits what stands before it, and a key that empties the line starts a new one.
pub fn runs_typed(text: &str) -> bool {
    text.split(|c: char| c.is_control() && !matches!(c, '\n' | '\t' | '\u{1b}')).any(runs)
}

#[cfg(test)]
mod tests {
    use super::{runs, runs_typed};

    #[test]
    fn a_text_whose_first_visible_sign_is_the_exclamation_mark_runs() {
        for t in ["! echo X", "!ls", "  \n\t! echo X", "\u{200b}\u{feff}! echo X", "\u{1b}[200~! echo X\u{1b}[201~", "\u{1b}[A! echo X", "![a picture](x.png)"] {
            assert!(runs(t), "this text runs in the window that gets it: {t:?}");
            assert!(runs_typed(t), "typed, this text runs in the window that gets it: {t:?}");
        }
    }

    #[test]
    fn a_text_with_something_before_the_sign_is_read() {
        for t in ["", "  ", "[CEO] ! echo X", "done! next", "first line\n! second line", "/clear", "/Users/x/a.json ACCEPT", "\u{1b}[200~report\u{1b}[201~"] {
            assert!(!runs(t) && !runs_typed(t), "this text is only read: {t:?}");
        }
        assert!(!runs("report\r\n! a line of a Windows file"), "inside paste marks a Return submits nothing");
    }

    #[test]
    fn typed_text_is_looked_at_after_every_return_and_every_emptied_line() {
        for t in ["hello\r! echo X", "hello\r\n! echo X", "a\u{15}! echo X", "a\u{7f}! echo X", "\u{1b}[200~a\u{1b}[201~\r! echo X"] {
            assert!(runs_typed(t), "typed, the last part of this text runs: {t:?}");
        }
    }
}
