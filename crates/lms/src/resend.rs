//! SCORM data the LMS missed while the connection was down, sent again when it is back.
//!
//! [`Resend`] wraps the LMS API. It keeps every write since the last commit that worked, in
//! order. When a commit fails, or is made without a connection, the writes stay; the next
//! commit sends them again first. [`Resend::poll`] tries by itself, and says when the
//! learner should hear that progress is not saved yet, and that it now is.
//!
//! An LMS that answers as it should sees the same calls, in the same order, as without it.

use coursecraft_scorm::Standard;

use crate::CmiApi;
use crate::api::CallAnswer;

/// The first wait between two tries, in milliseconds. Each failed try doubles it.
pub const FIRST_WAIT_MS: u64 = 5_000;
/// The longest wait between two tries, in milliseconds.
pub const LONGEST_WAIT_MS: u64 = 60_000;
/// Timed tries, with a connection, before a value the LMS keeps refusing is given up.
const WRITE_TRIES: u32 = 10;
/// Failed commits, with a connection, before an ended course calls Finish all the same, and
/// failed calls of that Finish before it is left to the closing page.
const FINISH_TRIES: u32 = 3;
/// Values refused one after the other before the LMS is taken not to answer at all, and the
/// rest waits for the next try. A closing page has no next try and offers them all.
const REFUSED_IN_A_ROW: u32 = 3;
/// The most values kept. A longer list takes no more answers; the few other elements, of
/// which only the last value is kept, always fit.
const MAX_KEPT: usize = 2_000;

/// What the learner should be told, once each time it changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResendNews {
    /// The LMS did not take the last progress, twice. It is kept and will be sent again.
    /// `offline` when the browser has no connection.
    NotSaved { offline: bool },
    /// Everything that was kept has been committed.
    Saved,
}

#[derive(Debug)]
struct Write {
    key: String,
    value: String,
    /// The LMS has it, and no commit has failed since.
    sent: bool,
    /// Timed tries the LMS refused.
    tries: u32,
}

/// What came of handing one value to the LMS.
enum Taken {
    Yes,
    /// The LMS does not want this value: sending it again changes nothing.
    Refused(String),
    /// Refused for another reason, such as a server that does not answer.
    NotNow(String),
}

/// What came of a commit or a finish.
enum Outcome {
    Done,
    /// The LMS neither confirmed it nor said what went wrong.
    Unknown,
    Failed(String),
}

/// An LMS API that remembers what is not committed yet.
#[derive(Debug)]
pub struct Resend<A> {
    inner: A,
    standard: Standard,
    /// Writes since the last commit that worked, oldest first.
    writes: Vec<Write>,
    /// Failed commits in a row.
    failures: u32,
    online: bool,
    /// The course ended while something was unsent: finish once it is through.
    finish_waits: bool,
    /// Failed commits with a connection, and failed finishes, since the course ended.
    exit_commits: u32,
    exit_finishes: u32,
    /// The page is going away: there is no later try.
    closing: bool,
    finished: bool,
    /// A kept value was given up, so "saved" would not be true.
    gave_up: bool,
    told: bool,
    /// A timed try is running; only those count towards [`WRITE_TRIES`].
    timed: bool,
    wait_ms: u64,
    next_try_ms: Option<u64>,
    /// The error of the last call, when it was read already.
    error: Option<String>,
    unknown_logged: bool,
    warnings: Vec<String>,
}

impl<A: CmiApi> Resend<A> {
    /// Wrap `inner`. The connection is taken to be up until [`Resend::set_online`] says
    /// otherwise.
    #[must_use]
    pub const fn new(inner: A, standard: Standard) -> Self {
        Self {
            inner,
            standard,
            writes: Vec::new(),
            failures: 0,
            online: true,
            finish_waits: false,
            exit_commits: 0,
            exit_finishes: 0,
            closing: false,
            finished: false,
            gave_up: false,
            told: false,
            timed: false,
            wait_ms: FIRST_WAIT_MS,
            next_try_ms: None,
            error: None,
            unknown_logged: false,
            warnings: Vec::new(),
        }
    }

    /// The wrapped API.
    #[must_use]
    pub const fn inner(&self) -> &A {
        &self.inner
    }

    /// Whether the LMS has missed something that is still kept here.
    #[must_use]
    pub fn is_unsent(&self) -> bool {
        self.failures > 0 || self.writes.iter().any(|w| !w.sent)
    }

    /// Whether [`Resend::poll`] still has something to do by itself.
    #[must_use]
    pub fn needs_poll(&self) -> bool {
        !self.finished
            && self.exit_finishes < FINISH_TRIES
            && (self.finish_waits || self.is_unsent())
    }

    /// What should go to the log since the last call.
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// Say whether there is a connection. Coming back makes the next try due at once.
    pub fn set_online(&mut self, online: bool) {
        if online && !self.online && self.needs_poll() {
            self.wait_ms = FIRST_WAIT_MS;
            self.next_try_ms = Some(0);
        }
        self.online = online;
    }

    /// Send what is unsent again when it is time to. `now_ms` is any clock that only goes
    /// forward. Call it often, at least once a second while [`Resend::needs_poll`].
    pub fn poll(&mut self, now_ms: u64) -> Option<ResendNews> {
        if self.needs_poll() {
            match self.next_try_ms {
                None => self.next_try_ms = Some(now_ms.saturating_add(self.wait_ms)),
                Some(due) if now_ms >= due => {
                    self.try_again();
                    if self.needs_poll() {
                        self.wait_ms = self.wait_ms.saturating_mul(2).min(LONGEST_WAIT_MS);
                        self.next_try_ms = Some(now_ms.saturating_add(self.wait_ms));
                    }
                }
                Some(_) => {}
            }
        }
        if self.is_unsent() {
            // One failure can be a hiccup.
            if self.told || self.failures < 2 {
                return None;
            }
            self.told = true;
            return Some(ResendNews::NotSaved {
                offline: !self.online,
            });
        }
        let gave_up = std::mem::take(&mut self.gave_up);
        (std::mem::take(&mut self.told) && !gave_up).then_some(ResendNews::Saved)
    }

    /// The page is going away for good: a session kept open for a later try ends now, with
    /// one last commit, and nothing is put off after this.
    pub fn page_closing(&mut self) {
        self.closing = true;
        if self.finish_waits {
            self.commit();
            self.finish_late();
            self.finish_waits = false;
            self.finished = true;
        }
    }

    fn try_again(&mut self) {
        if !self.online {
            // Nothing is sent, but the time is up: a failed try like any other.
            self.failures = self.failures.saturating_add(1);
            return;
        }
        self.timed = true;
        let saved = self.commit();
        self.timed = false;
        if self.finish_waits {
            if !saved {
                self.exit_commits = self.exit_commits.saturating_add(1);
            }
            // Some systems save only when the session ends.
            if saved || self.exit_commits >= FINISH_TRIES {
                self.finish_late();
            }
        }
    }

    /// The finish that waited for unsent data.
    fn finish_late(&mut self) {
        let complete = self.writes.iter().all(|w| w.sent) || self.replay();
        self.error = None;
        let ok = self.inner.finish();
        match self.outcome(ok, "finish") {
            Outcome::Failed(error) => {
                self.exit_finishes = self.exit_finishes.saturating_add(1);
                self.warnings.push(format!("finish failed: {error}"));
            }
            outcome => {
                self.finish_waits = false;
                self.finished = true;
                // Ending a session saves it. Only a clear yes counts as saved.
                if complete && matches!(outcome, Outcome::Done) {
                    self.writes.clear();
                    self.failures = 0;
                }
            }
        }
    }

    fn remember(&mut self, key: &str, value: &str, sent: bool) -> bool {
        let write = Write {
            key: key.to_owned(),
            value: value.to_owned(),
            sent,
            tries: 0,
        };
        // The parts of an interaction must stay behind its id.
        if is_interaction(key) {
            if let Some(old) = self.writes.iter_mut().find(|w| w.key == key) {
                *old = write;
                return true;
            }
            if self.writes.len() >= MAX_KEPT {
                return false;
            }
        } else {
            // Only the last value counts, at the place it was written last.
            self.writes.retain(|w| w.key != key);
        }
        self.writes.push(write);
        true
    }

    /// Hand one value to the LMS.
    fn send(&mut self, key: &str, value: &str) -> Taken {
        self.error = None;
        if self.inner.set_value(key, value) {
            return Taken::Yes;
        }
        let answer = self.inner.last_answer();
        let error = self.inner.last_error();
        if answer == CallAnswer::Threw {
            return Taken::NotNow(error);
        }
        match error_code(&error) {
            Some(code) if is_about_the_value(self.standard, code) => Taken::Refused(error),
            None | Some(0) if answer == CallAnswer::Other => {
                self.log_unknown("SetValue");
                Taken::Yes
            }
            _ => Taken::NotNow(error),
        }
    }

    /// Send every value the LMS does not have, in order. One it cannot take now does not hold
    /// up the others, or a single answer could keep the score and the status from the LMS.
    /// Only the interactions after it wait, because they are numbered. `true` when the LMS has
    /// them all.
    fn replay(&mut self) -> bool {
        let mut at = 0;
        let mut first_error = None;
        let mut interactions_wait = false;
        let mut refused_in_a_row = 0;
        while let Some(write) = self.writes.get(at) {
            let interaction = is_interaction(&write.key);
            if write.sent || (interaction && interactions_wait) {
                at += 1;
                continue;
            }
            let (key, value) = (write.key.clone(), write.value.clone());
            match self.send(&key, &value) {
                Taken::Yes => {
                    if let Some(write) = self.writes.get_mut(at) {
                        write.sent = true;
                    }
                    refused_in_a_row = 0;
                    at += 1;
                }
                Taken::Refused(error) => {
                    self.writes.remove(at);
                    self.give_up(&key, &error);
                }
                Taken::NotNow(error) => {
                    let tries = self.writes.get_mut(at).map_or(0, |write| {
                        write.tries = write.tries.saturating_add(u32::from(self.timed));
                        write.tries
                    });
                    if tries >= WRITE_TRIES {
                        if interaction {
                            // The LMS takes other values but no interactions.
                            self.writes.retain(|w| w.sent || !is_interaction(&w.key));
                        } else {
                            self.writes.remove(at);
                        }
                        self.give_up(&key, &error);
                        continue;
                    }
                    interactions_wait |= interaction;
                    refused_in_a_row += 1;
                    first_error.get_or_insert(error);
                    at += 1;
                    if refused_in_a_row >= REFUSED_IN_A_ROW && !self.closing {
                        break;
                    }
                }
            }
        }
        let complete = first_error.is_none();
        self.error = first_error;
        complete
    }

    fn give_up(&mut self, key: &str, error: &str) {
        self.gave_up = true;
        self.warnings
            .push(format!("set_value {key} failed: {error}"));
    }

    /// What a commit or a finish that answered `ok` came to.
    fn outcome(&mut self, ok: bool, call: &str) -> Outcome {
        if !self.online {
            // An API can answer "true" from its own memory while nothing reaches the LMS.
            return Outcome::Failed("no connection".to_owned());
        }
        if ok {
            return Outcome::Done;
        }
        let answer = self.inner.last_answer();
        let error = self.inner.last_error();
        let coded = error_code(&error).is_some_and(|code| code != 0);
        if answer == CallAnswer::Threw || (answer == CallAnswer::False && coded) {
            return Outcome::Failed(error);
        }
        self.log_unknown(call);
        Outcome::Unknown
    }

    fn log_unknown(&mut self, call: &str) {
        if !std::mem::replace(&mut self.unknown_logged, true) {
            self.warnings.push(format!(
                "the LMS does not say whether {call} worked; it is taken as done"
            ));
        }
    }
}

/// The number a [`CmiApi::last_error`] text starts with.
fn error_code(error: &str) -> Option<u32> {
    let error = error.trim_start();
    let end = error
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(error.len());
    error.get(..end)?.parse().ok()
}

fn is_interaction(key: &str) -> bool {
    key.contains(".interactions.")
}

/// Whether an error is about the element or its value, not about the LMS or the connection.
const fn is_about_the_value(standard: Standard, code: u32) -> bool {
    match standard {
        Standard::Scorm12 => matches!(code, 201..=203 | 401..=405),
        Standard::Scorm2004 => matches!(code, 351 | 401..=408),
    }
}

impl<A: CmiApi> CmiApi for Resend<A> {
    fn initialize(&mut self) -> bool {
        self.error = None;
        self.inner.initialize()
    }

    fn get_value(&mut self, key: &str) -> String {
        self.error = None;
        self.inner.get_value(key)
    }

    /// `true` also when the value is only kept: the caller goes on as if the LMS had it.
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        if self.is_unsent() {
            // Behind what is unsent already, so that the order stays.
            if self.remember(key, value, false) {
                return true;
            }
            self.error = Some("too much is waiting to be sent".to_owned());
            return false;
        }
        match self.send(key, value) {
            Taken::Yes => {
                self.remember(key, value, true);
                true
            }
            Taken::Refused(error) => {
                self.error = Some(error);
                false
            }
            Taken::NotNow(error) => {
                let kept = self.remember(key, value, false);
                self.error = Some(error);
                kept
            }
        }
    }

    fn commit(&mut self) -> bool {
        self.error = None;
        let complete = self.replay();
        let refused = self.error.take();
        let ok = self.inner.commit();
        let failed = match self.outcome(ok, "Commit") {
            Outcome::Failed(error) => {
                for write in &mut self.writes {
                    write.sent = false;
                }
                Some(error)
            }
            Outcome::Done | Outcome::Unknown => {
                self.writes.retain(|w| !w.sent);
                (!complete).then(|| refused.unwrap_or_default())
            }
        };
        if let Some(error) = failed {
            self.failures = self.failures.saturating_add(1);
            self.error = Some(error);
            return false;
        }
        self.failures = 0;
        self.wait_ms = FIRST_WAIT_MS;
        self.next_try_ms = None;
        true
    }

    fn finish(&mut self) -> bool {
        // Ending the session now would lose what is kept: it cannot be written afterwards.
        if self.is_unsent() && !self.closing {
            self.finish_waits = true;
            self.warnings
                .push("the session ends once the LMS has taken the progress".to_owned());
            return true;
        }
        self.error = None;
        self.finished = true;
        self.inner.finish()
    }

    fn last_error(&mut self) -> String {
        match &self.error {
            Some(error) => error.clone(),
            None => self.inner.last_error(),
        }
    }

    fn last_answer(&self) -> CallAnswer {
        self.inner.last_answer()
    }
}

#[cfg(test)]
#[path = "resend_tests.rs"]
mod tests;
