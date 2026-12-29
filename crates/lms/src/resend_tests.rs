//! Tests for sending SCORM data again after a lost connection.

use super::*;
use crate::LmsBridge;
use coursecraft_course::Course;
use coursecraft_logic::{Answer, Effect, LearnerResponse, PlayerState};

/// An LMS whose connection can go down: `saved` is what reached it.
#[derive(Debug, Default)]
struct Lms {
    down: bool,
    /// While down: answers "true" to a commit that went nowhere.
    lies: bool,
    /// While down: refuses values too, with this error.
    refuses_while_down: Option<&'static str>,
    /// Always refuses this element, with this error.
    refuses: Option<(&'static str, &'static str)>,
    /// Saves, but answers a commit with something that is neither true nor false.
    vague: bool,
    /// What it answers to a commit or finish that fails.
    throws: bool,
    /// Saves only when the session ends.
    only_at_finish: bool,
    answer: Option<CallAnswer>,
    error: String,
    cache: Vec<(String, String)>,
    saved: Vec<(String, String)>,
    calls: Vec<String>,
}

impl Lms {
    fn say(&mut self, answer: CallAnswer, error: &str) -> bool {
        self.answer = Some(answer);
        error.clone_into(&mut self.error);
        answer == CallAnswer::True
    }

    fn count(&self, call: &str) -> usize {
        self.calls.iter().filter(|c| c.as_str() == call).count()
    }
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
        self.calls.push(format!("set {key}"));
        if let (true, Some(error)) = (self.down, self.refuses_while_down) {
            return self.say(CallAnswer::False, error);
        }
        if let Some((_, error)) = self.refuses.filter(|(refused, _)| *refused == key) {
            return self.say(CallAnswer::False, error);
        }
        self.cache.push((key.to_owned(), value.to_owned()));
        self.say(CallAnswer::True, "0")
    }
    fn commit(&mut self) -> bool {
        self.calls.push("commit".to_owned());
        if self.only_at_finish {
            return self.say(CallAnswer::False, "101: General Exception");
        }
        // The worst case: what a failed commit held is gone.
        let sent = std::mem::take(&mut self.cache);
        if self.down {
            return match (self.lies, self.throws) {
                (true, _) => self.say(CallAnswer::True, "0"),
                (false, true) => self.say(CallAnswer::Threw, "0"),
                (false, false) => self.say(CallAnswer::False, "101: General Exception"),
            };
        }
        self.saved.extend(sent);
        if self.vague {
            return self.say(CallAnswer::Other, "0: No error");
        }
        self.say(CallAnswer::True, "0")
    }
    fn finish(&mut self) -> bool {
        self.calls.push("finish".to_owned());
        if self.down {
            return self.say(CallAnswer::False, "101: General Exception");
        }
        let sent = std::mem::take(&mut self.cache);
        self.saved.extend(sent);
        self.say(CallAnswer::True, "0")
    }
    fn last_error(&mut self) -> String {
        self.error.clone()
    }
    fn last_answer(&self) -> CallAnswer {
        self.answer.unwrap_or(CallAnswer::False)
    }
}

const QUIZ: &str = "s-quiz";
const NOT_SAVED: Option<ResendNews> = Some(ResendNews::NotSaved { offline: false });

fn wrap(lms: Lms) -> Resend<Lms> {
    Resend::new(lms, Standard::Scorm12)
}

fn down() -> Resend<Lms> {
    wrap(Lms {
        down: true,
        ..Lms::default()
    })
}

fn keys(writes: &[(String, String)]) -> Vec<&str> {
    writes.iter().map(|(key, _)| key.as_str()).collect()
}

#[test]
fn an_lms_that_answers_sees_the_same_calls() {
    let mut api = wrap(Lms::default());
    assert!(api.set_value("a", "1"));
    assert!(api.commit());
    assert!(api.set_value("b", "2"));
    assert!(api.set_value("b", "3"));
    assert!(api.commit());
    assert!(api.finish());
    assert_eq!(
        api.inner().calls,
        ["set a", "commit", "set b", "set b", "commit", "finish"]
    );
    assert_eq!(api.poll(100_000), None);
    assert!(api.take_warnings().is_empty());
}

#[test]
fn a_failed_commit_is_sent_again_in_order_with_growing_waits() {
    let mut api = down();
    api.set_value("status", "incomplete");
    api.set_value("score", "80");
    assert!(!api.commit());
    assert_eq!(api.last_error(), "101: General Exception");
    assert_eq!(api.poll(0), None, "one failure can be a hiccup");
    api.set_value("status", "passed");
    assert!(!api.commit());
    assert_eq!(api.poll(0), NOT_SAVED);
    assert_eq!(api.poll(4_999), None, "said once");
    // Tries after 5 s, then 10 s and 20 s later.
    for (before, at, commits) in [(4_999, 5_000, 3), (14_999, 15_000, 4)] {
        api.poll(before);
        assert_eq!(api.inner().count("commit"), commits - 1);
        api.poll(at);
        assert_eq!(api.inner().count("commit"), commits);
    }
    api.poll(34_999);
    assert_eq!(api.inner().count("commit"), 4);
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
fn each_unsent_value_is_sent_once_and_in_order() {
    let mut api = down();
    api.set_value("cmi.interactions.0.id", "q1");
    assert!(!api.commit());
    api.set_value("cmi.interactions.0.type", "choice");
    api.set_value("cmi.interactions.0.id", "q1");
    api.inner.down = false;
    api.inner.calls.clear();
    assert!(api.commit());
    assert_eq!(
        api.inner().calls,
        [
            "set cmi.interactions.0.id",
            "set cmi.interactions.0.type",
            "commit"
        ]
    );
}

#[test]
fn a_commit_without_a_connection_is_never_called_saved() {
    let mut api = down();
    api.inner.lies = true;
    api.set_online(false);
    api.set_value("a", "1");
    assert!(!api.commit());
    assert_eq!(api.poll(0), None);
    // No call is made without a connection, but the learner hears about it.
    assert_eq!(
        api.poll(5_000),
        Some(ResendNews::NotSaved { offline: true })
    );
    assert_eq!(api.inner().count("commit"), 0);
    api.inner.down = false;
    api.set_online(true);
    assert_eq!(api.poll(5_001), Some(ResendNews::Saved));
    assert_eq!(keys(&api.inner().saved), ["a"]);
}

#[test]
fn a_call_that_throws_has_failed() {
    let mut api = down();
    api.inner.throws = true;
    api.set_value("a", "1");
    assert!(!api.commit());
    assert!(api.is_unsent());
}

#[test]
fn an_lms_that_does_not_say_is_logged_once_and_left_alone() {
    let mut api = wrap(Lms {
        vague: true,
        ..Lms::default()
    });
    for value in ["1", "2", "3"] {
        api.set_value("a", value);
        assert!(api.commit());
        assert!(!api.is_unsent());
    }
    assert_eq!(api.poll(1_000_000), None);
    assert_eq!(api.take_warnings().len(), 1);
    assert_eq!(api.inner().count("commit"), 3);
}

#[test]
fn only_an_error_about_the_value_drops_it() {
    for (standard, code, dropped) in [
        (Standard::Scorm12, "405: Incorrect Data Type", true),
        (Standard::Scorm12, "201", true),
        (Standard::Scorm12, "101: General Exception", false),
        (Standard::Scorm12, "351", false),
        (Standard::Scorm12, "unknown error", false),
        (Standard::Scorm2004, "351: General Set Failure", true),
        (Standard::Scorm2004, "408", true),
        (Standard::Scorm2004, "201", false),
    ] {
        let mut api = Resend::new(
            Lms {
                refuses: Some(("a", code)),
                ..Lms::default()
            },
            standard,
        );
        assert_eq!(api.set_value("a", "1"), !dropped, "{code}");
        assert_eq!(api.last_error(), code);
        assert_eq!(api.is_unsent(), !dropped, "{code}");
    }
}

#[test]
fn a_value_the_lms_never_takes_is_given_up_and_not_called_saved() {
    let mut api = wrap(Lms {
        refuses: Some(("odd", "101: General Exception")),
        ..Lms::default()
    });
    assert!(api.set_value("odd", "1"));
    api.set_value("a", "1");
    assert!(!api.commit());
    let mut news = Vec::new();
    for minute in 0..30 {
        news.extend(api.poll(minute * 60_000));
    }
    assert_eq!(news, [ResendNews::NotSaved { offline: false }]);
    assert!(!api.is_unsent());
    assert_eq!(keys(&api.inner().saved), ["a"], "the rest got through");
    assert!(
        api.take_warnings()
            .iter()
            .any(|w| w.contains("set_value odd failed: 101"))
    );
}

#[test]
fn a_refused_answer_does_not_hold_up_the_score_and_the_status() {
    let answer = "cmi.interactions.0.id";
    let mut api = wrap(Lms {
        refuses: Some((answer, "101: General Exception")),
        ..Lms::default()
    });
    for key in [
        answer,
        "cmi.interactions.0.result",
        "cmi.interactions.1.id",
        "cmi.core.score.raw",
        "cmi.core.lesson_status",
    ] {
        assert!(api.set_value(key, "x"));
    }
    assert!(!api.commit(), "the answers are still missing");
    let core = ["cmi.core.score.raw", "cmi.core.lesson_status"];
    assert_eq!(keys(&api.inner().saved), core);
    assert_eq!(api.inner().count("set cmi.interactions.1.id"), 0);

    // In the end the answers are given up together, not one after the other.
    let mut now = 0;
    for _ in 0..=WRITE_TRIES {
        api.poll(now);
        now += LONGEST_WAIT_MS;
    }
    assert!(!api.is_unsent());
    assert_eq!(keys(&api.inner().saved), core);
}

#[test]
fn an_lms_that_takes_nothing_is_not_asked_for_every_value() {
    let mut api = wrap(Lms {
        down: true,
        refuses_while_down: Some("101: General Exception"),
        ..Lms::default()
    });
    for key in ["a", "b", "c", "d", "e"] {
        assert!(api.set_value(key, "1"));
    }
    assert!(!api.commit());
    assert_eq!(api.inner().count("set c"), 1);
    assert_eq!(api.inner().count("set d"), 0);
}

#[test]
fn what_is_kept_has_a_limit() {
    let mut api = down();
    assert!(!api.commit());
    let taken = (0..MAX_KEPT + 10)
        .filter(|n| api.set_value(&format!("cmi.interactions.{n}.id"), "q"))
        .count();
    assert_eq!(taken, MAX_KEPT);
    assert!(
        api.set_value("cmi.suspend_data", "x"),
        "progress still fits"
    );
}

#[test]
fn a_course_that_ends_unsent_finishes_after_the_data_is_through() {
    let mut api = down();
    api.set_value("a", "1");
    assert!(!api.commit());
    assert!(api.finish());
    assert_eq!(api.inner().count("finish"), 0);
    api.poll(0);
    api.inner.down = false;
    api.poll(5_000);
    assert!(!api.is_unsent());
    assert_eq!(api.inner().count("finish"), 1);
    assert_eq!(keys(&api.inner().saved), ["a"]);
    // The page closing later does not finish a second time.
    api.page_closing();
    assert_eq!(api.inner().count("finish"), 1);
}

#[test]
fn an_lms_that_saves_at_the_end_is_not_kept_waiting() {
    let mut api = wrap(Lms {
        only_at_finish: true,
        ..Lms::default()
    });
    api.set_value("a", "1");
    assert!(!api.commit());
    api.finish();
    let mut news = Vec::new();
    for at in [0, 5_000, 15_000] {
        news.extend(api.poll(at));
        assert_eq!(api.inner().count("finish"), 0);
    }
    news.extend(api.poll(35_000));
    assert_eq!(api.inner().count("finish"), 1);
    assert_eq!(
        news,
        [ResendNews::NotSaved { offline: false }, ResendNews::Saved]
    );
    assert!(!api.needs_poll());
}

#[test]
fn a_finish_that_fails_is_logged_and_tried_a_few_times() {
    let mut api = down();
    api.set_value("a", "1");
    api.commit();
    api.finish();
    for minute in 0..60 {
        api.poll(minute * 60_000);
    }
    assert_eq!(api.inner().count("finish"), FINISH_TRIES as usize);
    assert!(
        api.take_warnings()
            .iter()
            .any(|w| w == "finish failed: 101: General Exception")
    );
    // The closing page makes the last one.
    api.page_closing();
    assert_eq!(api.inner().count("finish"), FINISH_TRIES as usize + 1);
}

#[test]
fn a_closing_page_ends_the_session_at_once() {
    let mut open = down();
    assert!(!open.commit());
    open.page_closing();
    open.finish();
    assert_eq!(open.inner().count("finish"), 1);
}

fn hello() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    Course::from_json(json).expect("hello course")
}

/// The learner's `attempt` at the question of the hello course.
fn answered(attempt: u32) -> PlayerState {
    let mut state = PlayerState {
        last_response: Some(LearnerResponse::Choices(vec!["b".to_owned()])),
        ..PlayerState::default()
    };
    state.answers.insert(
        QUIZ.to_owned(),
        Answer {
            correct: true,
            attempts: attempt,
            points: 10,
        },
    );
    state
}

#[test]
fn answers_given_offline_keep_their_own_numbers_through_the_bridge() {
    let course = hello();
    for error in ["101: General Exception", "0: No error"] {
        let mut api = wrap(Lms {
            refuses_while_down: Some(error),
            ..Lms::default()
        });
        let mut bridge = LmsBridge::for_standard(Standard::Scorm12);
        bridge.start(&mut api, &course);
        api.inner.down = true;
        api.set_online(false);
        for attempt in [1, 2] {
            let effect = Effect::QuestionAnswered {
                slide: QUIZ.to_owned(),
                correct: true,
                points: 10,
                attempts_left: None,
            };
            bridge.after_input(&mut api, &course, &answered(attempt), &[effect], 1_000);
        }
        api.inner.down = false;
        api.set_online(true);
        api.poll(1_000);
        assert!(!api.is_unsent());
        let saved = keys(&api.inner().saved);
        for key in [
            "cmi.interactions.0.id",
            "cmi.interactions.0.result",
            "cmi.interactions.1.id",
            "cmi.interactions.1.result",
        ] {
            assert_eq!(
                saved.iter().filter(|k| **k == key).count(),
                1,
                "{key} in {saved:?}"
            );
        }
    }
}

#[test]
fn the_bridge_ends_a_session_through_it() {
    let course = hello();
    let mut api = wrap(Lms::default());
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
    assert_eq!(api.inner().count("finish"), 1);
}

/// An LMS whose `cmi.suspend_data` store can transform values on write/read.
struct RewritingLms {
    down: bool,
    suspend: String,
    rewrite: Box<dyn Fn(&str) -> String>,
    answer: CallAnswer,
    error: String,
    committed: Vec<(String, String)>,
    pending: Vec<(String, String)>,
}

impl RewritingLms {
    fn new(rewrite: impl Fn(&str) -> String + 'static) -> Self {
        Self {
            down: false,
            suspend: String::new(),
            rewrite: Box::new(rewrite),
            answer: CallAnswer::True,
            error: "0".to_owned(),
            committed: Vec::new(),
            pending: Vec::new(),
        }
    }
}

impl CmiApi for RewritingLms {
    fn initialize(&mut self) -> bool {
        true
    }
    fn get_value(&mut self, key: &str) -> String {
        if key == SUSPEND_KEY {
            self.suspend.clone()
        } else {
            String::new()
        }
    }
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        if self.down {
            self.answer = CallAnswer::False;
            self.error = "101: General Exception".to_owned();
            return false;
        }
        self.pending.push((key.to_owned(), value.to_owned()));
        self.answer = CallAnswer::True;
        self.error = "0".to_owned();
        true
    }
    fn commit(&mut self) -> bool {
        let sent = std::mem::take(&mut self.pending);
        if self.down {
            self.answer = CallAnswer::False;
            self.error = "101: General Exception".to_owned();
            return false;
        }
        for (k, v) in sent {
            if k == SUSPEND_KEY {
                self.suspend = (self.rewrite)(&v);
            }
            self.committed.push((k, v));
        }
        self.answer = CallAnswer::True;
        self.error = "0".to_owned();
        true
    }
    fn finish(&mut self) -> bool {
        true
    }
    fn last_error(&mut self) -> String {
        self.error.clone()
    }
    fn last_answer(&self) -> CallAnswer {
        self.answer
    }
}

#[test]
fn suspend_data_cut_at_4096_is_not_treated_as_another_tab() {
    let first = format!("cc2:{}", "AbCd".repeat(1200));
    assert!(first.len() > 4096);
    let second = format!("cc2:{}", "XyZw".repeat(1200));

    let mut api = Resend::new(
        RewritingLms::new(|v| v.chars().take(4096).collect()),
        Standard::Scorm2004,
    );
    api.initialize();
    assert!(api.set_value(SUSPEND_KEY, &first));
    assert!(api.commit());
    assert_eq!(api.inner().suspend.len(), 4096);

    api.inner.down = true;
    assert!(api.set_value(SUSPEND_KEY, &second));
    assert!(!api.commit());

    api.inner.down = false;
    assert!(
        api.commit(),
        "truncated readback must not drop real progress"
    );
    assert_eq!(
        api.inner().committed.last().map(|(_, v)| v.as_str()),
        Some(second.as_str())
    );
    assert!(api.take_warnings().is_empty());
}

#[test]
fn xml_escaped_suspend_data_is_not_treated_as_another_tab() {
    let first = "cc2:AbCdEfGh";
    let second = "cc2:IjKlMnOp";

    let mut api = Resend::new(
        RewritingLms::new(|v| v.replace(':', "&#58;")),
        Standard::Scorm12,
    );
    api.initialize();
    assert!(api.set_value(SUSPEND_KEY, first));
    assert!(api.commit());

    // Even if an LMS switches to hex escaping after the commit, undoing XML escapes matches.
    api.inner.suspend = "cc2&#x3a;AbCdEfGh".to_owned();
    api.inner.down = true;
    assert!(api.set_value(SUSPEND_KEY, second));
    assert!(!api.commit());

    api.inner.down = false;
    assert!(
        api.commit(),
        "XML-escaped readback must not drop real progress"
    );
    assert_eq!(
        api.inner().committed.last().map(|(_, v)| v.as_str()),
        Some(second)
    );
    assert!(api.take_warnings().is_empty());
}

#[test]
fn case_rewritten_suspend_data_with_prefix_kept_is_not_treated_as_another_tab() {
    let first = "cc2:AbCdEfGh";
    let second = "cc2:IjKlMnOp";

    for rewrite in [
        (|v: &str| v.to_ascii_lowercase()) as fn(&str) -> String,
        |v: &str| {
            let (prefix, body) = v.split_once(':').unwrap_or(("", v));
            format!("{prefix}:{}", body.to_ascii_uppercase())
        },
        |v: &str| v.to_ascii_uppercase(),
    ] {
        let mut api = Resend::new(RewritingLms::new(rewrite), Standard::Scorm12);
        api.initialize();
        assert!(api.set_value(SUSPEND_KEY, first));
        assert!(api.commit());

        api.inner.down = true;
        assert!(api.set_value(SUSPEND_KEY, second));
        assert!(!api.commit());

        api.inner.down = false;
        assert!(api.commit(), "LMS case rewrite must not drop real progress");
        assert_eq!(
            api.inner().committed.last().map(|(_, v)| v.as_str()),
            Some(second)
        );
        assert!(api.take_warnings().is_empty());
    }
}

#[test]
fn true_second_tab_progress_still_stops_stale_replay() {
    let tab1_first = "cc2:Tab1Slide1";
    let tab1_offline = "cc2:Tab1Slide2";
    let tab2_newer = "cc2:Tab2Slide9";

    let mut api = Resend::new(RewritingLms::new(str::to_owned), Standard::Scorm12);
    api.initialize();
    assert!(api.set_value(SUSPEND_KEY, tab1_first));
    assert!(api.commit());

    api.inner.down = true;
    assert!(api.set_value(SUSPEND_KEY, tab1_offline));
    assert!(!api.commit());

    // Another tab commits newer progress while this tab is offline.
    api.inner.suspend = tab2_newer.to_owned();
    api.inner.down = false;
    assert!(
        !api.commit(),
        "stale offline writes must not overwrite second tab"
    );
    assert_eq!(api.inner().suspend, tab2_newer);
    assert!(
        api.take_warnings()
            .iter()
            .any(|w| w.contains("another tab saved newer progress"))
    );
}
