//! 0156-USAGEASK (row 82): the renewal asks a model on the user's Claude login only after his yes, and never more often than the
//! question says. One file for the machine, because there is one user and one login: `~/.cys/rules-usage.json` holds his answer and the
//! calls of the last seven days. Every call is written there BEFORE it goes out; what cannot be written does not go out.

use super::super::{lock, off_gate, read, store};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// The two figures he says yes to: calls of one run, all its starts together, and calls of the whole machine in seven days.
pub const RUN: usize = 30;
pub const WEEK: usize = 60;
/// A run whose model cannot be reached starts this often in all, then it rests.
pub const STARTS: u8 = 3;
/// A figure of his used week that is older (seconds) says nothing about what was used since.
pub const FRESH_SECS: f64 = 900.0;

/// The kind of the card in the app (ui/src/usageask.ts has the same word).
pub const KIND: &str = "rules-usage";
pub const QUESTION: &str = "직원의 AI 모델이 바뀌면, 자비스가 Claude 사용량을 써서 규칙 글을 새 모델에 맞게 다듬어도 될까요?";
/// The one place where he changes his answer later.
pub const LATER: &str = "마스터의 창에 다른 말 없이 \"규칙 다듬기 허락\" 또는 \"규칙 다듬기 중지\" 라고만 치시면 언제든 바꿀 수 있습니다.";
const ONLY_HE: &str = "Claude 사용량을 써도 되는지는 주인만 허락할 수 있습니다.";

const FILE: &str = "rules-usage.json";
const SEVEN_DAYS: u64 = 7 * 24 * 3600;

pub fn limits() -> String {
    format!(
        "Claude 에게 묻는 횟수는 한 번 다듬을 때 {RUN}번, 7일 동안 모두 {WEEK}번까지입니다.\n\
         자비스가 볼 수 있는 한, 한 주 사용량의 60%를 넘긴 주에는 묻지 않습니다.\n\
         허락하지 않으셔도 규칙은 지금처럼 쓰이고, 이 다듬기만 쉽니다.\n\
         답하지 않으시면 이 일에는 조금도 쓰지 않습니다.\n{LATER}"
    )
}

pub fn only_he() -> String {
    format!("{ONLY_HE} 앱의 승인 카드에서 답하거나, {LATER} 자비스 밖의 터미널에서는 `cys rules usage yes` 또는 `no` 를 쓰시면 됩니다.")
}

pub fn home() -> PathBuf {
    crate::home_dir().join(".cys")
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Book {
    #[serde(default)]
    answer: Option<Answer>,
    /// when the card was shown: it comes once
    #[serde(default)]
    asked: Option<u64>,
    #[serde(default)]
    calls: Vec<Call>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Answer {
    yes: bool,
    at: u64,
    /// card, line, terminal or seat
    by: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Call {
    at: u64,
    run: String,
}

/// Why no call may go out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    NoYes,
    /// the run has had its calls: it rests until the model changes again
    Run,
    /// the seven days are full: it waits
    Week,
    File(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::NoYes => write!(f, "there is no yes of the user to use his Claude login"),
            Refused::Run => write!(f, "this run has had its {RUN} calls: it rests until the model changes again"),
            Refused::Week => write!(f, "{WEEK} calls in seven days: the run waits for room"),
            Refused::File(e) => write!(f, "the calls cannot be counted, so none goes out: {e}"),
        }
    }
}

impl Book {
    /// `need` more calls of this run
    fn room(&self, run: &str, need: usize, now: u64) -> Result<(), Refused> {
        if self.answer.as_ref().is_none_or(|a| !a.yes) {
            return Err(Refused::NoYes);
        }
        let of_run = self.week(now).filter(|c| c.run == run).count();
        if of_run + need > RUN {
            return Err(Refused::Run);
        }
        if self.week(now).count() + need > WEEK {
            return Err(Refused::Week);
        }
        Ok(())
    }

    /// a time that lies ahead (the clock was set back) counts too
    fn week(&self, now: u64) -> impl Iterator<Item = &Call> {
        self.calls.iter().filter(move |c| now < c.at.saturating_add(SEVEN_DAYS))
    }
}

/// A file that can be read and is no book: his answer is gone, and nobody knows what was called, so the seven days count as full.
fn load(home: &Path) -> Result<Book, String> {
    match std::fs::symlink_metadata(home.join(FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Book::default()),
        _ => {}
    }
    let raw = read(home, FILE)?;
    Ok(serde_json::from_str(&raw).unwrap_or_else(|_| Book {
        calls: vec![Call { at: super::now(), run: "not known".into() }; WEEK],
        ..Book::default()
    }))
}

/// One writer at a time on the whole machine. The lock is held for a moment only, so it is waited for.
fn change<T>(home: &Path, f: impl FnOnce(&mut Book) -> Result<T, Refused>) -> Result<T, Refused> {
    let mut tries = 0;
    let _one = loop {
        match lock(home) {
            Ok(l) => break l,
            Err(e) if tries == 200 => return Err(Refused::File(e)),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
        tries += 1;
    };
    let mut book = load(home).map_err(Refused::File)?;
    let out = f(&mut book)?;
    let now = super::now();
    book.calls = book.week(now).cloned().collect();
    let text = serde_json::to_string(&book).map_err(|e| Refused::File(e.to_string()))?;
    store(home, FILE, &text, crate::pack::Place::Replace).map_err(Refused::File)?;
    Ok(out)
}

/// His answer. None = he has not answered, or it cannot be read.
pub fn word(home: &Path) -> Option<bool> {
    load(home).ok()?.answer.map(|a| a.yes)
}

pub fn answer(home: &Path, yes: bool, by: &str) -> Result<(), String> {
    change(home, |b| {
        let at = super::now();
        b.answer = Some(Answer { yes, at, by: by.into() });
        b.asked.get_or_insert(at);
        Ok(())
    })
    .map_err(|e| e.to_string())
}

/// A no that is not from him takes a yes back, since that spends nothing. It does not answer the question for him.
fn withdraw(home: &Path) -> Result<(), String> {
    if word(home) != Some(true) {
        return Ok(());
    }
    answer(home, false, "seat")
}

/// Once for the machine: `card` shows him the question. True = it was shown now.
pub fn ask_once(home: &Path, card: impl FnOnce() -> bool) -> Result<bool, String> {
    let settled = |b: &Book| b.asked.is_some() || b.answer.is_some();
    if settled(&load(home)?) {
        return Ok(false);
    }
    change(home, |b| {
        let shown = !settled(b) && card();
        if shown {
            b.asked = Some(super::now());
        }
        Ok(shown)
    })
    .map_err(|e| e.to_string())
}

/// The leave to call for one run. A call takes it as a parameter, and only [`leave`] makes one.
#[derive(Debug)]
pub struct Leave {
    home: PathBuf,
    run: String,
    refused: RefCell<Option<Refused>>,
}

/// `need` = the calls a run with a mended line makes at least: one that would stop halfway is not begun.
pub fn leave(home: &Path, run: &str, need: usize) -> Result<Leave, Refused> {
    load(home).map_err(Refused::File)?.room(run, need, super::now())?;
    Ok(Leave { home: home.into(), run: run.into(), refused: RefCell::new(None) })
}

impl Leave {
    /// Right before each call. His answer is read again, so a no counts from the next call on.
    pub fn call(&self) -> Result<(), String> {
        let now = super::now();
        let written = change(&self.home, |b| {
            b.room(&self.run, 1, now)?;
            b.calls.push(Call { at: now, run: self.run.clone() });
            Ok(())
        });
        written.map_err(|why| {
            let text = why.to_string();
            *self.refused.borrow_mut() = Some(why);
            text
        })
    }

    pub fn refused(&self) -> Option<Refused> {
        self.refused.borrow().clone()
    }
}

/// `cys rules usage [yes|no]`. A yes counts in his own terminal; below an agent it is his line in the head's window that counts, and the
/// daemon has written that down already.
pub fn command(home: &Path, said: Option<bool>) -> Result<String, String> {
    command_from(home, said, said.is_some() && off_gate::in_his_terminal())
}

fn command_from(home: &Path, said: Option<bool>, his: bool) -> Result<String, String> {
    match said {
        Some(yes) if his => answer(home, yes, "terminal")?,
        Some(true) if word(home) != Some(true) => return Err(only_he()),
        Some(false) => withdraw(home)?,
        _ => {}
    }
    status(home)
}

fn status(home: &Path) -> Result<String, String> {
    let b = load(home)?;
    let said = match &b.answer {
        Some(a) => format!("{} (by {})", if a.yes { "yes" } else { "no" }, a.by),
        None => "not answered".into(),
    };
    Ok(format!("Claude usage for fitting the rules: {said}; {} of {WEEK} calls in seven days, at most {RUN} in one run", b.week(super::now()).count()))
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
