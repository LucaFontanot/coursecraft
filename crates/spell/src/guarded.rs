//! A dictionary from outside the program, asked on its own thread.
//!
//! The affix and compound rules of a Hunspell file decide how long one check
//! takes, and some take for ever. Such a dictionary is asked with a time limit.
//! When it takes too long or panics it is dropped: every later word passes,
//! and the same files are refused for the rest of the run, so a thread that
//! cannot be stopped is never given company.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// What a dictionary is asked.
pub(crate) trait Words: Send + 'static {
    fn check(&self, word: &str) -> bool;
    fn suggest(&self, word: &str) -> Vec<String>;
}

impl Words for spellbook::Dictionary {
    fn check(&self, word: &str) -> bool {
        spellbook::Dictionary::check(self, word)
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        spellbook::Dictionary::suggest(self, word, &mut out);
        out
    }
}

/// How long the caller waits.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// One word check.
    pub check: Duration,
    /// One list of suggestions.
    pub suggest: Duration,
    /// A check at least this long counts against `slow_total`.
    pub slow: Duration,
    /// Slow checks added together.
    pub slow_total: Duration,
}

pub(crate) const LIMITS: Limits = Limits {
    check: Duration::from_secs(2),
    suggest: Duration::from_secs(8),
    slow: Duration::from_millis(100),
    slow_total: Duration::from_secs(5),
};

enum Question {
    Check(String),
    Suggest(String),
}

enum Answer {
    Check(bool),
    Suggest(Vec<String>),
}

struct Line {
    questions: Sender<Question>,
    answers: Receiver<Option<Answer>>,
    slow: Duration,
}

pub(crate) struct Guarded {
    /// `None` once the dictionary is dropped.
    line: Mutex<Option<Line>>,
    limits: Limits,
    files: u64,
}

/// The files that were dropped during this run.
static DROPPED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// A number for a pair of files.
pub(crate) fn fingerprint(aff: &str, dic: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    aff.hash(&mut hasher);
    dic.hash(&mut hasher);
    hasher.finish()
}

pub(crate) fn was_dropped(files: u64) -> bool {
    DROPPED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&files)
}

impl Guarded {
    /// Start the thread. `None` when the system gives none.
    pub(crate) fn start(words: impl Words, limits: Limits, files: u64) -> Option<Self> {
        let (questions, asked) = mpsc::channel::<Question>();
        let (reply, answers) = mpsc::channel();
        std::thread::Builder::new()
            .name("spelling".to_owned())
            .spawn(move || {
                // Ends when the other side is dropped.
                for question in asked {
                    let answer = catch_unwind(AssertUnwindSafe(|| match question {
                        Question::Check(word) => Answer::Check(words.check(&word)),
                        Question::Suggest(word) => Answer::Suggest(words.suggest(&word)),
                    }))
                    .ok();
                    let failed = answer.is_none();
                    if reply.send(answer).is_err() || failed {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            line: Mutex::new(Some(Line {
                questions,
                answers,
                slow: Duration::ZERO,
            })),
            limits,
            files,
        })
    }

    pub(crate) fn stopped(&self) -> bool {
        self.line
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none()
    }

    /// Whether `word` is in the dictionary. Every word passes once it is dropped.
    pub(crate) fn check(&self, word: &str) -> bool {
        match self.ask(Question::Check(word.to_owned()), self.limits.check, true) {
            Some(Answer::Check(found)) => found,
            _ => true,
        }
    }

    pub(crate) fn suggest(&self, word: &str) -> Vec<String> {
        match self.ask(
            Question::Suggest(word.to_owned()),
            self.limits.suggest,
            false,
        ) {
            Some(Answer::Suggest(list)) => list,
            _ => Vec::new(),
        }
    }

    fn ask(&self, question: Question, limit: Duration, counted: bool) -> Option<Answer> {
        let mut slot = self.line.lock().unwrap_or_else(PoisonError::into_inner);
        let line = slot.as_mut()?;
        let asked = Instant::now();
        let answer = line
            .questions
            .send(question)
            .ok()
            .and_then(|()| line.answers.recv_timeout(limit).ok())
            .flatten();
        let took = asked.elapsed();
        if counted && took >= self.limits.slow {
            line.slow = line.slow.saturating_add(took);
        }
        if answer.is_none() || line.slow > self.limits.slow_total {
            *slot = None;
            DROPPED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(self.files);
        }
        answer
    }
}
