//! SCORM data the LMS missed while the connection was down, sent again when it is back.
//!
//! [`Resend`] wraps the LMS API. It keeps every write since the last commit that worked, in
//! order. When a commit fails, or is made without a connection, the writes stay; the next
//! commit sends them again first. [`Resend::poll`] tries by itself, and says when the
//! learner should hear that progress is not saved yet, and that it now is.

use crate::CmiApi;

/// The first wait between two tries, in milliseconds. Each failed try doubles it.
pub const FIRST_WAIT_MS: u64 = 5_000;
/// The longest wait between two tries, in milliseconds.
pub const LONGEST_WAIT_MS: u64 = 60_000;

/// What the learner should be told, once each time it changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResendNews {
    /// The LMS did not take the last progress. It is kept and will be sent again.
    NotSaved,
    /// Everything that was kept has been committed.
    Saved,
}

#[derive(Debug)]
struct Write {
    key: String,
    value: String,
    /// The LMS took it when it was written, so it can take it again.
    accepted: bool,
}

/// An LMS API that remembers what is not committed yet.
#[derive(Debug)]
pub struct Resend<A> {
    inner: A,
    /// Writes since the last commit that worked, oldest first.
    writes: Vec<Write>,
    /// The last commit did not work, so `writes` must be sent again.
    unsent: bool,
    online: bool,
    /// The course ended while something was unsent: finish once it is through.
    finish_waits: bool,
    /// The page is going away: there is no later try.
    closing: bool,
    finished: bool,
    told: bool,
    wait_ms: u64,
    next_try_ms: Option<u64>,
}

impl<A: CmiApi> Resend<A> {
    /// Wrap `inner`. The connection is taken to be up until [`Resend::poll`] says otherwise.
    #[must_use]
    pub const fn new(inner: A) -> Self {
        Self {
            inner,
            writes: Vec::new(),
            unsent: false,
            online: true,
            finish_waits: false,
            closing: false,
            finished: false,
            told: false,
            wait_ms: FIRST_WAIT_MS,
            next_try_ms: None,
        }
    }

    /// The wrapped API.
    #[must_use]
    pub const fn inner(&self) -> &A {
        &self.inner
    }

    /// Whether the LMS has missed something that is still kept here.
    #[must_use]
    pub const fn is_unsent(&self) -> bool {
        self.unsent
    }

    /// Say whether there is a connection. Coming back makes the next try due at once.
    pub fn set_online(&mut self, online: bool) {
        if online && !self.online {
            self.wait_ms = FIRST_WAIT_MS;
            self.next_try_ms = Some(0);
        }
        self.online = online;
    }

    /// Send what is unsent again when it is time to. `now_ms` is any clock that only goes
    /// forward. Call it often, at least once a second while [`Resend::is_unsent`].
    pub fn poll(&mut self, now_ms: u64) -> Option<ResendNews> {
        if self.unsent && self.online && !self.finished {
            match self.next_try_ms {
                None => self.next_try_ms = Some(now_ms.saturating_add(self.wait_ms)),
                Some(due) if now_ms >= due => {
                    if !self.commit() {
                        self.wait_ms = self.wait_ms.saturating_mul(2).min(LONGEST_WAIT_MS);
                        self.next_try_ms = Some(now_ms.saturating_add(self.wait_ms));
                    } else if self.finish_waits {
                        self.finish_waits = false;
                        self.finished = self.inner.finish();
                    }
                }
                Some(_) => {}
            }
        }
        if self.unsent == self.told {
            return None;
        }
        self.told = self.unsent;
        Some(if self.unsent {
            ResendNews::NotSaved
        } else {
            ResendNews::Saved
        })
    }

    /// The page is going away for good: a session kept open for a later try ends now, with
    /// one last commit, and nothing is put off after this.
    pub fn page_closing(&mut self) {
        self.closing = true;
        if self.finish_waits {
            self.finish_waits = false;
            self.commit();
            self.finished = self.inner.finish();
        }
    }

    fn remember(&mut self, key: &str, value: &str, accepted: bool) {
        let write = Write {
            key: key.to_owned(),
            value: value.to_owned(),
            accepted,
        };
        // The parts of an interaction must stay behind its id.
        if key.contains(".interactions.")
            && let Some(old) = self.writes.iter_mut().find(|w| w.key == key)
        {
            *old = write;
            return;
        }
        // Only the last value counts, at the place it was written last.
        self.writes.retain(|w| w.key != key);
        self.writes.push(write);
    }

    /// Set every kept value again, in order. What the LMS never took, and refuses with a
    /// connection too, is dropped: it was refused, not lost.
    fn replay(&mut self) -> bool {
        let mut all = true;
        let (inner, online) = (&mut self.inner, self.online);
        self.writes.retain_mut(|write| {
            if inner.set_value(&write.key, &write.value) {
                write.accepted = true;
                return true;
            }
            let keep = write.accepted || !online;
            all &= !keep;
            keep
        });
        all
    }
}

impl<A: CmiApi> CmiApi for Resend<A> {
    fn initialize(&mut self) -> bool {
        self.inner.initialize()
    }

    fn get_value(&mut self, key: &str) -> String {
        self.inner.get_value(key)
    }

    fn set_value(&mut self, key: &str, value: &str) -> bool {
        let accepted = self.inner.set_value(key, value);
        // Refused with a connection means the LMS does not want it.
        if accepted || !self.online {
            self.remember(key, value, accepted);
        }
        accepted
    }

    fn commit(&mut self) -> bool {
        let replayed = !self.unsent || self.replay();
        // An API can answer "true" from its own memory while nothing reaches the LMS.
        let saved = self.inner.commit() && self.online && replayed;
        if saved {
            self.writes.clear();
            self.wait_ms = FIRST_WAIT_MS;
            self.next_try_ms = None;
        }
        self.unsent = !saved;
        saved
    }

    fn finish(&mut self) -> bool {
        // Ending the session now would lose what is kept: it cannot be written afterwards.
        if self.unsent && !self.closing {
            self.finish_waits = true;
            return false;
        }
        self.finished = self.inner.finish();
        self.finished
    }

    fn last_error(&mut self) -> String {
        self.inner.last_error()
    }
}

#[cfg(test)]
#[path = "resend_tests.rs"]
mod tests;
