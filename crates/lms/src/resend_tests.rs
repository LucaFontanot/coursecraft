//! Tests for sending SCORM data again after a lost connection.

use super::*;
use crate::{LmsBridge, Standard};

/// An LMS whose connection can go down: `saved` is what reached it.
#[derive(Debug, Default)]
struct Lms {
    down: bool,
    /// Answers "true" to a commit that went nowhere.
    lies: bool,
    refuses: Option<&'static str>,
    cache: Vec<(String, String)>,
    saved: Vec<(String, String)>,
    commits: usize,
    finished: usize,
}

impl CmiApi for Lms {
    fn initialize(&mut self) -> bool {
        true
    }
    fn get_value(&mut self, key: &str) -> String {
        if key.ends_with("_count") {
            "0".to_owned()
        } else {
            String::new()
        }
    }
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        if self.refuses == Some(key) {
            return false;
        }
        self.cache.push((key.to_owned(), value.to_owned()));
        true
    }
    fn commit(&mut self) -> bool {
        self.commits += 1;
        // The worst case: what a failed commit held is gone.
        let sent = std::mem::take(&mut self.cache);
        if self.down {
            return self.lies;
        }
        self.saved.extend(sent);
        true
    }
    fn finish(&mut self) -> bool {
        self.finished += 1;
        !self.down
    }
    fn last_error(&mut self) -> String {
        "101: General Exception".to_owned()
    }
}

fn keys(writes: &[(String, String)]) -> Vec<&str> {
    writes.iter().map(|(key, _)| key.as_str()).collect()
}

#[test]
fn nothing_is_sent_twice_while_commits_work() {
    let mut api = Resend::new(Lms::default());
    assert!(api.set_value("a", "1"));
    assert!(api.commit());
    assert!(api.set_value("b", "2"));
    assert!(api.commit());
    assert_eq!(keys(&api.inner().saved), ["a", "b"]);
    assert_eq!(api.poll(100_000), None);
    assert_eq!(api.inner().commits, 2);
}

#[test]
fn a_failed_commit_is_sent_again_in_order_with_growing_waits() {
    let mut api = Resend::new(Lms::default());
    api.inner.down = true;
    api.set_value("status", "incomplete");
    api.set_value("score", "80");
    assert!(!api.commit());
    api.set_value("status", "passed");
    assert!(!api.commit());
    assert_eq!(api.poll(0), Some(ResendNews::NotSaved));
    assert_eq!(api.poll(4_999), None);
    assert_eq!(api.inner().commits, 2);
    // Tries after 5 s, then 10 s and 20 s later.
    api.poll(5_000);
    assert_eq!(api.inner().commits, 3);
    api.poll(14_999);
    assert_eq!(api.inner().commits, 3);
    api.poll(15_000);
    assert_eq!(api.inner().commits, 4);
    api.poll(34_999);
    assert_eq!(api.inner().commits, 4);
    api.inner.down = false;
    assert_eq!(api.poll(35_000), Some(ResendNews::Saved));
    assert_eq!(
        api.inner().saved,
        [
            ("score".to_owned(), "80".to_owned()),
            ("status".to_owned(), "passed".to_owned())
        ]
    );
    assert!(!api.is_unsent());
    assert_eq!(api.poll(u64::MAX), None);
}

#[test]
fn an_interaction_keeps_its_id_first() {
    let mut api = Resend::new(Lms::default());
    api.inner.down = true;
    api.set_value("cmi.interactions.0.id", "q1");
    api.set_value("cmi.interactions.0.type", "choice");
    api.set_value("cmi.interactions.0.id", "q1");
    assert!(!api.commit());
    api.inner.down = false;
    assert!(api.commit());
    assert_eq!(
        keys(&api.inner().saved),
        ["cmi.interactions.0.id", "cmi.interactions.0.type"]
    );
}

#[test]
fn a_commit_without_a_connection_is_never_called_saved() {
    let mut api = Resend::new(Lms::default());
    api.inner.down = true;
    api.inner.lies = true;
    api.set_online(false);
    api.set_value("a", "1");
    assert!(!api.commit());
    assert_eq!(api.poll(0), Some(ResendNews::NotSaved));
    // No try is made while there is no connection.
    assert_eq!(api.poll(500_000), None);
    assert_eq!(api.inner().commits, 1);
    api.inner.down = false;
    api.set_online(true);
    assert_eq!(api.poll(500_001), Some(ResendNews::Saved));
    assert_eq!(keys(&api.inner().saved), ["a"]);
}

#[test]
fn a_value_the_lms_does_not_want_is_not_retried_for_ever() {
    let mut api = Resend::new(Lms {
        refuses: Some("odd"),
        down: true,
        ..Lms::default()
    });
    api.set_online(false);
    assert!(!api.set_value("odd", "1"));
    assert!(api.set_value("a", "1"));
    assert!(!api.commit());
    api.inner.down = false;
    api.set_online(true);
    assert!(api.commit());
    assert_eq!(keys(&api.inner().saved), ["a"]);
}

#[test]
fn a_course_that_ends_unsent_finishes_after_the_data_is_through() {
    let mut api = Resend::new(Lms::default());
    api.inner.down = true;
    api.set_value("a", "1");
    assert!(!api.commit());
    assert!(!api.finish());
    assert_eq!(api.inner().finished, 0);
    api.poll(0);
    api.inner.down = false;
    assert_eq!(api.poll(5_000), Some(ResendNews::Saved));
    assert_eq!(api.inner().finished, 1);
    assert_eq!(keys(&api.inner().saved), ["a"]);
    // The page closing later does not finish a second time.
    api.page_closing();
    assert_eq!(api.inner().finished, 1);
}

#[test]
fn a_closing_page_ends_the_session_at_once() {
    let mut waiting = Resend::new(Lms::default());
    waiting.inner.down = true;
    assert!(!waiting.commit());
    assert!(!waiting.finish());
    waiting.page_closing();
    assert_eq!(waiting.inner().finished, 1);

    let mut open = Resend::new(Lms::default());
    open.inner.down = true;
    assert!(!open.commit());
    open.page_closing();
    open.finish();
    assert_eq!(open.inner().finished, 1);
}

#[test]
fn the_bridge_reports_through_it_unchanged() {
    let json = include_str!("../../../examples/hello-course/course.json");
    let course = coursecraft_course::Course::from_json(json).expect("hello course");
    let mut api = Resend::new(Lms::default());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm12);
    bridge.start(&mut api, &course);
    api.inner.down = true;
    bridge.checkpoint(&mut api, 1_000);
    assert!(api.is_unsent());
    api.inner.down = false;
    bridge.finish_session(&mut api, 2_000);
    assert!(!api.is_unsent());
    let saved = keys(&api.inner().saved);
    assert!(saved.contains(&"cmi.core.lesson_status"));
    assert!(saved.contains(&"cmi.core.session_time"));
    assert_eq!(api.inner().finished, 1);
}
