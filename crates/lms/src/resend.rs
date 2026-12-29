//! SCORM data the LMS missed while the connection was down, sent again when it is back.
//!
//! [`Resend`] wraps the LMS API. It keeps every write since the last commit that worked, in
//! order. When a commit fails, or is made without a connection, the writes stay; the next
//! commit sends them again first. [`Resend::poll`] tries by itself, and says when the
//! learner should hear that progress is not saved yet, and that it now is.
//!
//! An LMS that answers as it should sees the same calls, in the same order, as without it,
//! and one more: after a commit that stored progress, that progress is read back once, to
//! know how this LMS returns it.

use std::borrow::Cow;
use std::collections::VecDeque;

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
/// Maximum fields allowed for a single already-started interaction past [`MAX_KEPT`].
const MAX_INTERACTION_FIELDS: usize = 32;
/// Maximum distinct `cmi.suspend_data` values remembered as read or written by this tab.
const MAX_SEEN_SUSPENDS: usize = 64;
const SUSPEND_KEY: &str = "cmi.suspend_data";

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
    /// Normalized `cmi.suspend_data` last read from or committed to the LMS by this tab.
    known_suspend: String,
    /// Normalized `cmi.suspend_data` read back from the LMS right after this tab's last
    /// successful commit of `cmi.suspend_data`.
    committed_echo: String,
    /// Normalized `cmi.suspend_data` last accepted by `inner.set_value` before commit.
    last_sent_suspend: Option<String>,
    /// Recent normalized `cmi.suspend_data` values this tab read, sent or committed.
    seen_suspends: VecDeque<String>,
    /// Number of unsent interactions dropped by `Resend`, used to shift subsequent indices.
    interaction_shift: u64,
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
            known_suspend: String::new(),
            committed_echo: String::new(),
            last_sent_suspend: None,
            seen_suspends: VecDeque::new(),
            interaction_shift: 0,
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
        if self.writes.iter().any(|w| !w.sent) && self.another_tab_progressed() {
            self.drop_for_other_tab();
            self.error = None;
            let ok = self.inner.finish();
            if let Outcome::Failed(error) = self.outcome(ok, "finish") {
                self.exit_finishes = self.exit_finishes.saturating_add(1);
                self.warnings.push(format!("finish failed: {error}"));
            } else {
                self.finish_waits = false;
                self.finished = true;
            }
            return;
        }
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
                    self.record_committed_suspend(false);
                    self.writes.clear();
                    self.failures = 0;
                }
            }
        }
    }

    fn remember_seen_suspend(&mut self, value: String) {
        if value.is_empty() || self.seen_suspends.iter().any(|s| s == &value) {
            return;
        }
        if self.seen_suspends.len() >= MAX_SEEN_SUSPENDS {
            self.seen_suspends.pop_front();
        }
        self.seen_suspends.push_back(value);
    }

    fn record_committed_suspend(&mut self, read_back: bool) {
        let committed = self
            .writes
            .iter()
            .rev()
            .find(|w| w.sent && w.key == SUSPEND_KEY)
            .map(|w| normalize_suspend(&w.value));
        if let Some(norm) = committed {
            self.known_suspend.clone_from(&norm);
            self.remember_seen_suspend(norm);
            if read_back {
                let echo = normalize_suspend(&self.inner.get_value(SUSPEND_KEY));
                self.committed_echo.clone_from(&echo);
                self.remember_seen_suspend(echo);
            }
        }
        if self.writes.iter().all(|w| w.sent) {
            self.last_sent_suspend = None;
        }
    }

    /// Whether another tab wrote a whole CourseCraft progress text to `cmi.suspend_data`
    /// that this tab never read or wrote. LMS truncation, XML escaping, whitespace changes,
    /// or deterministic rewrites returned right after this tab's own commit never trigger this.
    fn another_tab_progressed(&mut self) -> bool {
        let raw = self.inner.get_value(SUSPEND_KEY);
        let current = normalize_suspend(&raw);
        if current.is_empty() {
            return false;
        }
        if !self.committed_echo.is_empty() && current == self.committed_echo {
            return false;
        }
        let unescaped = normalize_suspend(&unescape_xml(&raw));
        if unescaped.is_empty() {
            return false;
        }
        if !self.committed_echo.is_empty() && unescaped == self.committed_echo {
            return false;
        }
        let matches_ours = |ours: &str| {
            !ours.is_empty()
                && (ours == current
                    || ours == unescaped
                    || ours.starts_with(&current)
                    || ours.starts_with(&unescaped))
        };
        if matches_ours(&self.known_suspend)
            || self.last_sent_suspend.as_deref().is_some_and(matches_ours)
            || self.seen_suspends.iter().any(|s| matches_ours(s))
            || self
                .writes
                .iter()
                .filter(|w| w.key == SUSPEND_KEY)
                .any(|w| matches_ours(&normalize_suspend(&w.value)))
        {
            return false;
        }
        is_whole_coursecraft_progress(&unescaped)
    }

    fn drop_for_other_tab(&mut self) {
        self.writes.clear();
        self.failures = 0;
        self.wait_ms = FIRST_WAIT_MS;
        self.next_try_ms = None;
        self.gave_up = true;
        self.error = Some("another tab saved newer progress".to_owned());
        self.warnings
            .push("another tab saved newer progress; reload to keep it".to_owned());
    }

    fn shift_key<'a>(&self, key: &'a str) -> Cow<'a, str> {
        if self.interaction_shift > 0
            && let Some((index, rest)) = split_interaction_key(key)
            && let Some(shifted) = index.checked_sub(self.interaction_shift)
        {
            return Cow::Owned(format!("cmi.interactions.{shifted}.{rest}"));
        }
        Cow::Borrowed(key)
    }

    fn remember(&mut self, key: &str, value: &str, sent: bool) -> bool {
        let write = Write {
            key: key.to_owned(),
            value: value.to_owned(),
            sent,
            tries: 0,
        };
        // The parts of an interaction must stay behind its id.
        if let Some((idx, field)) = split_interaction_key(key) {
            if let Some(old) = self.writes.iter_mut().find(|w| w.key == key) {
                *old = write;
                return true;
            }
            if field == "id" {
                if self.writes.len() >= MAX_KEPT {
                    return false;
                }
            } else if self.writes.len() >= MAX_KEPT {
                let id_key = format!("cmi.interactions.{idx}.id");
                let started = self.writes.iter().any(|w| w.key == id_key);
                let fields_for_idx = self
                    .writes
                    .iter()
                    .filter(|w| matches!(split_interaction_key(&w.key), Some((k, _)) if k == idx))
                    .count();
                if !started || fields_for_idx >= MAX_INTERACTION_FIELDS {
                    return false;
                }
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
                    if key == SUSPEND_KEY {
                        let norm = normalize_suspend(&value);
                        self.remember_seen_suspend(norm.clone());
                        self.last_sent_suspend = Some(norm);
                    }
                    if let Some(write) = self.writes.get_mut(at) {
                        write.sent = true;
                    }
                    refused_in_a_row = 0;
                    at += 1;
                }
                Taken::Refused(error) => {
                    if let Some((idx, "id")) = split_interaction_key(&key) {
                        let removed_before = self
                            .writes
                            .iter()
                            .take(at)
                            .filter(|w| {
                                !w.sent
                                    && matches!(split_interaction_key(&w.key), Some((k, _)) if k == idx)
                            })
                            .count();
                        self.writes.retain(|w| {
                            w.sent
                                || !matches!(split_interaction_key(&w.key), Some((k, _)) if k == idx)
                        });
                        for w in &mut self.writes {
                            if !w.sent
                                && let Some((k, rest)) = split_interaction_key(&w.key)
                                && k > idx
                            {
                                w.key = format!("cmi.interactions.{}.{rest}", k - 1);
                            }
                        }
                        at = at.saturating_sub(removed_before).min(self.writes.len());
                        self.interaction_shift = self.interaction_shift.saturating_add(1);
                    } else {
                        self.writes.remove(at);
                    }
                    self.give_up(&key, &error);
                }
                Taken::NotNow(error) => {
                    let tries = self.writes.get_mut(at).map_or(0, |write| {
                        write.tries = write.tries.saturating_add(u32::from(self.timed));
                        write.tries
                    });
                    if tries >= WRITE_TRIES {
                        if interaction {
                            let removed_before = self
                                .writes
                                .iter()
                                .take(at)
                                .filter(|w| !w.sent && is_interaction(&w.key))
                                .count();
                            let dropped_ids = self
                                .writes
                                .iter()
                                .filter(|w| {
                                    !w.sent
                                        && matches!(split_interaction_key(&w.key), Some((_, "id")))
                                })
                                .count() as u64;
                            // The LMS takes other values but no interactions.
                            self.writes.retain(|w| w.sent || !is_interaction(&w.key));
                            at = at.saturating_sub(removed_before).min(self.writes.len());
                            self.interaction_shift =
                                self.interaction_shift.saturating_add(dropped_ids);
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

/// Parse `"cmi.interactions.<index>.<rest>"` into `(index, rest)`.
fn split_interaction_key(key: &str) -> Option<(u64, &str)> {
    let rest = key.strip_prefix("cmi.interactions.")?;
    let dot = rest.find('.')?;
    let index = rest[..dot].parse::<u64>().ok()?;
    Some((index, &rest[dot + 1..]))
}

fn is_interaction(key: &str) -> bool {
    split_interaction_key(key).is_some()
}

fn normalize_suspend(value: &str) -> String {
    value.chars().filter(|c| !c.is_ascii_whitespace()).collect()
}

/// Undo standard XML character references (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`,
/// `&#dec;`, `&#xhex;`). Unknown or incomplete sequences are left unchanged.
fn unescape_xml(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let decoded = after.find(';').and_then(|semi| {
            let entity = &after[..semi];
            let ch = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with('#') => {
                    let num = &entity[1..];
                    let code = if let Some(hex) =
                        num.strip_prefix('x').or_else(|| num.strip_prefix('X'))
                    {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        num.parse::<u32>().ok()
                    };
                    code.and_then(char::from_u32)
                }
                _ => None,
            }?;
            Some((ch, semi + 1))
        });
        if let Some((ch, consumed)) = decoded {
            out.push(ch);
            rest = &after[consumed..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Whether `text` (already stripped of ASCII whitespace) has the shape of a whole
/// CourseCraft progress text: `cc<digits>:<base64url>` with a non-empty payload.
fn is_whole_coursecraft_progress(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("cc") else {
        return false;
    };
    let Some((version, payload)) = rest.split_once(':') else {
        return false;
    };
    !version.is_empty()
        && version.len() <= 3
        && version.bytes().all(|b| b.is_ascii_digit())
        && !payload.is_empty()
        && payload
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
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
        let value = self.inner.get_value(key);
        if key == SUSPEND_KEY {
            let norm = normalize_suspend(&value);
            if !norm.is_empty() {
                self.known_suspend.clone_from(&norm);
                self.remember_seen_suspend(norm);
            }
        }
        value
    }

    /// `true` also when the value is only kept: the caller goes on as if the LMS had it.
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        let shifted = self.shift_key(key);
        let key = shifted.as_ref();
        if self.is_unsent() || (!self.online && !self.closing) {
            // Behind what is unsent already, so that the order stays.
            if self.remember(key, value, false) {
                return true;
            }
            self.error = Some("too much is waiting to be sent".to_owned());
            return false;
        }
        match self.send(key, value) {
            Taken::Yes => {
                if key == SUSPEND_KEY {
                    let norm = normalize_suspend(value);
                    self.remember_seen_suspend(norm.clone());
                    self.last_sent_suspend = Some(norm);
                }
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
        if !self.online && !self.closing {
            for write in &mut self.writes {
                write.sent = false;
            }
            self.failures = self.failures.saturating_add(1);
            self.error = Some("no connection".to_owned());
            return false;
        }
        if self.writes.iter().any(|w| !w.sent) && self.another_tab_progressed() {
            self.drop_for_other_tab();
            return false;
        }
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
            Outcome::Done => {
                self.record_committed_suspend(true);
                self.writes.retain(|w| !w.sent);
                (!complete).then(|| refused.unwrap_or_default())
            }
            Outcome::Unknown => {
                self.record_committed_suspend(false);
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
