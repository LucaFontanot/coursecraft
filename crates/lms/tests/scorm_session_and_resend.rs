//! Regression tests for SCORM 1.2 & 2004 exit semantics (fail/pass, with/without Retry)
//! and `Resend` queue behavior (offline calls, two-tab conflict guard, interaction alignment
//! after refusal or give-up, and atomic interaction cap).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use coursecraft_course::Course;
use coursecraft_lms::strict_adapters::{StrictScorm12Adapter, StrictScorm2004Adapter};
use coursecraft_lms::{CallAnswer, CmiApi, LmsBridge, Resend, Standard};
use coursecraft_logic::{Input, Player};
use coursecraft_strict_lms::{Scorm12Config, Scorm2004Config, StrictScorm12, StrictScorm2004};
use serde_json::json;

fn hello_course() -> Course {
    Course::from_json(include_str!("../../../examples/hello-course/course.json"))
        .expect("hello course")
}

fn quiz_course(with_retry: bool, attempts: u32) -> Course {
    let mut triggers = vec![json!({
        "when": { "event": "timeline_starts" },
        "action": { "action": "submit_results" }
    })];
    let mut objects = Vec::new();
    if with_retry {
        objects.push(json!({
            "id": "retry",
            "kind": { "type": "button", "label": "Retry" },
            "frame": { "x": 0, "y": 0, "w": 100, "h": 40 }
        }));
        triggers.push(json!({
            "when": { "event": "click", "object": "retry" },
            "action": { "action": "retry_quiz" }
        }));
    }
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "exit-rule-quiz",
            "title": "Exit Rule Quiz",
            "quiz": { "passing_percent": 80, "attempts": attempts },
            "player": { "show_submit": true },
            "scenes": [{
                "id": "sc1", "title": "S",
                "slides": [
                    {
                        "id": "q1", "title": "Q1", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Q1", "points": 10,
                            "choices": [
                                { "id": "a", "text": "A", "correct": true },
                                { "id": "b", "text": "B", "correct": false }
                            ]
                        }
                    },
                    {
                        "id": "res", "title": "Results", "duration_ms": 5000,
                        "objects": objects,
                        "triggers": triggers
                    }
                ]
            }]
        })
        .to_string(),
    )
    .expect("quiz course")
}

fn run_inputs<A: CmiApi>(
    course: &Course,
    api: &mut A,
    standard: Standard,
    inputs: &[Input],
) -> Vec<String> {
    let mut bridge = LmsBridge::for_standard(standard);
    let (plan, mut warnings) = bridge.start(api, course);
    let mut player = match plan.resume {
        Some(st) => Player::resume(course, st).expect("resume"),
        None => Player::new(course).expect("fresh"),
    };
    for input in inputs {
        let fx = player.handle(input);
        warnings.extend(bridge.after_input(api, course, player.state(), &fx, 1000));
    }
    warnings.extend(bridge.finish_session(api, 2000));
    warnings
}

fn strict12_clear_on_normal() -> StrictScorm12Adapter {
    StrictScorm12Adapter::from_strict(StrictScorm12::with_config(Scorm12Config {
        clear_on_normal_exit: true,
        ..Scorm12Config::default()
    }))
}

fn strict2004_clear_on_normal() -> StrictScorm2004Adapter {
    StrictScorm2004Adapter::from_strict(StrictScorm2004::with_config(Scorm2004Config {
        clear_on_normal_exit: true,
        ..Scorm2004Config::default()
    }))
}

#[test]
fn scorm12_and_2004_fail_without_retry_exits_normally_and_pass_stays_suspended() {
    let fail_once = [
        Input::Start,
        Input::SelectChoice { choice: "b".into() },
        Input::Submit,
        Input::Next,
    ];
    let pass_once = [
        Input::Start,
        Input::SelectChoice { choice: "a".into() },
        Input::Submit,
        Input::Next,
    ];
    let no_retry = quiz_course(false, 0);

    // SCORM 1.2
    let mut api12 = strict12_clear_on_normal();
    assert!(run_inputs(&no_retry, &mut api12, Standard::Scorm12, &fail_once).is_empty());
    assert_eq!(api12.borrow().snapshot()["lesson_status"], "failed");
    api12.borrow_mut().relaunch();
    let mut b2 = LmsBridge::for_standard(Standard::Scorm12);
    let (plan2, _) = b2.start(&mut api12, &no_retry);
    assert!(
        plan2.resume.is_none(),
        "SCORM 1.2 failed without Retry must exit normally"
    );
    let mut p2 = Player::new(&no_retry).expect("fresh");
    for input in &pass_once {
        let fx = p2.handle(input);
        assert!(
            b2.after_input(&mut api12, &no_retry, p2.state(), &fx, 1000)
                .is_empty()
        );
    }
    assert!(b2.finish_session(&mut api12, 2000).is_empty());
    assert_eq!(api12.borrow().snapshot()["lesson_status"], "passed");
    api12.borrow_mut().relaunch();
    let mut b3 = LmsBridge::for_standard(Standard::Scorm12);
    let (plan3, _) = b3.start(&mut api12, &no_retry);
    assert!(
        plan3.resume.is_some(),
        "SCORM 1.2 passed session must stay suspended"
    );
    assert!(api12.borrow().violations().is_empty());

    // SCORM 2004
    let mut api2004 = strict2004_clear_on_normal();
    assert!(run_inputs(&no_retry, &mut api2004, Standard::Scorm2004, &fail_once).is_empty());
    assert_eq!(api2004.borrow().snapshot()["success_status"], "failed");
    api2004.borrow_mut().relaunch();
    let mut b2 = LmsBridge::for_standard(Standard::Scorm2004);
    let (plan2, _) = b2.start(&mut api2004, &no_retry);
    assert!(
        plan2.resume.is_none(),
        "SCORM 2004 failed without Retry must exit normally"
    );
    let mut p2 = Player::new(&no_retry).expect("fresh");
    for input in &pass_once {
        let fx = p2.handle(input);
        assert!(
            b2.after_input(&mut api2004, &no_retry, p2.state(), &fx, 1000)
                .is_empty()
        );
    }
    assert!(b2.finish_session(&mut api2004, 2000).is_empty());
    assert_eq!(api2004.borrow().snapshot()["success_status"], "passed");
    api2004.borrow_mut().relaunch();
    let mut b3 = LmsBridge::for_standard(Standard::Scorm2004);
    let (plan3, _) = b3.start(&mut api2004, &no_retry);
    assert!(
        plan3.resume.is_some(),
        "SCORM 2004 passed session must stay suspended"
    );
    assert!(api2004.borrow().violations().is_empty());

    // Example course without Retry: failed session exits normally so learner can retake and pass.
    let hello = hello_course();
    let fail_hello: Vec<Input> = serde_json::from_value(json!([
        { "input": "start" },
        { "input": "tick", "ms": 1000 },
        { "input": "click", "object": "btn-start" },
        { "input": "click", "object": "tab1" },
        { "input": "click", "object": "tab2" },
        { "input": "click", "object": "tab3" },
        { "input": "click", "object": "btn-next" },
        { "input": "select_choice", "choice": "a" },
        { "input": "click", "object": "btn-submit" },
        { "input": "jump", "slide": "s-results" }
    ]))
    .expect("fail inputs");
    let mut api = strict12_clear_on_normal();
    assert!(run_inputs(&hello, &mut api, Standard::Scorm12, &fail_hello).is_empty());
    api.borrow_mut().relaunch();
    let mut b2 = LmsBridge::for_standard(Standard::Scorm12);
    let (plan2, _) = b2.start(&mut api, &hello);
    assert!(plan2.resume.is_none());
    let mut p2 = Player::new(&hello).expect("fresh");
    p2.handle(&Input::Start);
    p2.handle(&Input::Jump {
        slide: "s-quiz".into(),
    });
    p2.handle(&Input::SelectChoice { choice: "b".into() });
    p2.handle(&Input::Click {
        object: "btn-submit".into(),
    });
    assert!(p2.state().answers.get("s-quiz").is_some_and(|a| a.correct));
}

#[test]
fn scorm12_and_2004_fail_with_retry_suspends_while_tries_remain_and_exits_normally_when_exhausted()
{
    let fail_once = [
        Input::Start,
        Input::SelectChoice { choice: "b".into() },
        Input::Submit,
        Input::Next,
    ];
    let retry_fail = [
        Input::Start,
        Input::Click {
            object: "retry".into(),
        },
        Input::SelectChoice { choice: "b".into() },
        Input::Submit,
        Input::Next,
    ];
    let retry_pass = [
        Input::Start,
        Input::Click {
            object: "retry".into(),
        },
        Input::SelectChoice { choice: "a".into() },
        Input::Submit,
        Input::Next,
    ];

    // 2 attempts with Retry: 1st fail suspends (1 try left), 2nd fail exits normally (0 tries left).
    let two_tries = quiz_course(true, 2);
    let mut api12 = strict12_clear_on_normal();
    assert!(run_inputs(&two_tries, &mut api12, Standard::Scorm12, &fail_once).is_empty());
    api12.borrow_mut().relaunch();
    assert!(run_inputs(&two_tries, &mut api12, Standard::Scorm12, &retry_fail).is_empty());
    api12.borrow_mut().relaunch();
    let mut b12 = LmsBridge::for_standard(Standard::Scorm12);
    let (plan12, _) = b12.start(&mut api12, &two_tries);
    assert!(
        plan12.resume.is_none(),
        "SCORM 1.2 failed with 0 tries left must exit normally"
    );
    assert!(api12.borrow().violations().is_empty());

    let mut api2004 = strict2004_clear_on_normal();
    assert!(run_inputs(&two_tries, &mut api2004, Standard::Scorm2004, &fail_once).is_empty());
    api2004.borrow_mut().relaunch();
    assert!(run_inputs(&two_tries, &mut api2004, Standard::Scorm2004, &retry_fail).is_empty());
    api2004.borrow_mut().relaunch();
    let mut b2004 = LmsBridge::for_standard(Standard::Scorm2004);
    let (plan2004, _) = b2004.start(&mut api2004, &two_tries);
    assert!(
        plan2004.resume.is_none(),
        "SCORM 2004 failed with 0 tries left must exit normally"
    );
    assert!(api2004.borrow().violations().is_empty());

    // Unlimited Retry: failed attempt stays suspended and in-course Retry passes.
    let unlimited_retry = quiz_course(true, 0);
    let mut api = strict2004_clear_on_normal();
    assert!(run_inputs(&unlimited_retry, &mut api, Standard::Scorm2004, &fail_once).is_empty());
    api.borrow_mut().relaunch();
    assert!(run_inputs(&unlimited_retry, &mut api, Standard::Scorm2004, &retry_pass).is_empty());
    assert_eq!(api.borrow().snapshot()["success_status"], "passed");
    assert!(api.borrow().violations().is_empty());
}

#[derive(Debug)]
struct ControlledApi {
    store: BTreeMap<String, String>,
    calls: Vec<(String, String, String)>,
    last_err: String,
    last_ans: CallAnswer,
}

impl ControlledApi {
    fn new() -> Self {
        let mut store = BTreeMap::new();
        store.insert("cmi.interactions._count".into(), "0".into());
        Self {
            store,
            calls: Vec::new(),
            last_err: String::new(),
            last_ans: CallAnswer::True,
        }
    }
}

impl CmiApi for ControlledApi {
    fn initialize(&mut self) -> bool {
        self.last_ans = CallAnswer::True;
        true
    }
    fn get_value(&mut self, key: &str) -> String {
        self.store.get(key).cloned().unwrap_or_default()
    }
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        self.calls
            .push(("set".into(), key.to_owned(), value.to_owned()));
        self.store.insert(key.to_owned(), value.to_owned());
        self.last_err = "0".into();
        self.last_ans = CallAnswer::True;
        true
    }
    fn commit(&mut self) -> bool {
        self.calls
            .push(("commit".into(), String::new(), String::new()));
        self.last_err = "0".into();
        self.last_ans = CallAnswer::True;
        true
    }
    fn finish(&mut self) -> bool {
        self.calls
            .push(("finish".into(), String::new(), String::new()));
        self.last_ans = CallAnswer::True;
        true
    }
    fn last_error(&mut self) -> String {
        self.last_err.clone()
    }
    fn last_answer(&self) -> CallAnswer {
        self.last_ans
    }
}

#[test]
fn resend_refused_interaction_id_drops_record_and_shifts_following_interactions() {
    struct RefuseValueStrict {
        inner: StrictScorm2004Adapter,
        refuse_val: &'static str,
        last_err: String,
        last_ans: CallAnswer,
    }
    impl CmiApi for RefuseValueStrict {
        fn initialize(&mut self) -> bool {
            let ok = self.inner.initialize();
            self.last_ans = if ok {
                CallAnswer::True
            } else {
                CallAnswer::False
            };
            ok
        }
        fn get_value(&mut self, key: &str) -> String {
            self.inner.get_value(key)
        }
        fn set_value(&mut self, key: &str, value: &str) -> bool {
            if key.ends_with(".id") && value == self.refuse_val {
                self.last_err = "351: General Set Failure".into();
                self.last_ans = CallAnswer::False;
                return false;
            }
            let ok = self.inner.set_value(key, value);
            self.last_err = self.inner.last_error();
            self.last_ans = if ok {
                CallAnswer::True
            } else {
                CallAnswer::False
            };
            ok
        }
        fn commit(&mut self) -> bool {
            let ok = self.inner.commit();
            self.last_err = self.inner.last_error();
            self.last_ans = if ok {
                CallAnswer::True
            } else {
                CallAnswer::False
            };
            ok
        }
        fn finish(&mut self) -> bool {
            let ok = self.inner.finish();
            self.last_err = self.inner.last_error();
            self.last_ans = if ok {
                CallAnswer::True
            } else {
                CallAnswer::False
            };
            ok
        }
        fn last_error(&mut self) -> String {
            self.last_err.clone()
        }
        fn last_answer(&self) -> CallAnswer {
            self.last_ans
        }
    }

    let inner = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut resend = Resend::new(
        RefuseValueStrict {
            inner: inner.clone(),
            refuse_val: "q1_a1",
            last_err: String::new(),
            last_ans: CallAnswer::True,
        },
        Standard::Scorm2004,
    );
    assert!(resend.initialize());
    resend.set_online(false);
    resend.set_value("cmi.location", "s1");
    assert!(!resend.commit());

    assert!(resend.set_value("cmi.interactions.0.id", "q1_a1"));
    assert!(resend.set_value("cmi.interactions.0.type", "choice"));
    assert!(resend.set_value("cmi.interactions.0.result", "correct"));
    assert!(resend.set_value("cmi.interactions.1.id", "q2_a1"));
    assert!(resend.set_value("cmi.interactions.1.type", "choice"));
    assert!(resend.set_value("cmi.interactions.1.result", "correct"));

    resend.set_online(true);
    assert!(resend.commit());
    assert!(
        inner.borrow().violations().is_empty(),
        "{:?}",
        inner.borrow().violations()
    );
    // Interaction 1 shifted down cleanly to index 0.
    let interactions = inner.borrow().snapshot()["interactions"]
        .as_array()
        .expect("array")
        .clone();
    assert_eq!(interactions.len(), 1);
    assert_eq!(interactions[0]["id"], "q2_a1");
}

#[test]
fn resend_dropped_interactions_keep_subsequent_bridge_indices_aligned() {
    let course = Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "interaction-alignment",
            "title": "Alignment",
            "player": { "show_submit": true },
            "scenes": [{
                "id": "sc1", "title": "S",
                "slides": [
                    {
                        "id": "q1", "title": "Q1", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Q1", "points": 10,
                            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]
                        }
                    },
                    {
                        "id": "q2", "title": "Q2", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Q2", "points": 10,
                            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]
                        }
                    }
                ]
            }]
        })
        .to_string(),
    )
    .expect("course");

    struct ToggleApi {
        inner: StrictScorm12Adapter,
        block: Rc<Cell<bool>>,
        last_err: String,
        last_ans: CallAnswer,
    }
    impl CmiApi for ToggleApi {
        fn initialize(&mut self) -> bool {
            self.last_ans = CallAnswer::True;
            self.inner.initialize()
        }
        fn get_value(&mut self, key: &str) -> String {
            self.inner.get_value(key)
        }
        fn set_value(&mut self, key: &str, value: &str) -> bool {
            if self.block.get() && key.contains(".interactions.") {
                self.last_err = "101: temporary".into();
                self.last_ans = CallAnswer::False;
                return false;
            }
            let ok = self.inner.set_value(key, value);
            self.last_err = self.inner.last_error();
            self.last_ans = if ok {
                CallAnswer::True
            } else {
                CallAnswer::False
            };
            ok
        }
        fn commit(&mut self) -> bool {
            let ok = self.inner.commit();
            self.last_err = self.inner.last_error();
            self.last_ans = if ok {
                CallAnswer::True
            } else {
                CallAnswer::False
            };
            ok
        }
        fn finish(&mut self) -> bool {
            self.inner.finish()
        }
        fn last_error(&mut self) -> String {
            self.last_err.clone()
        }
        fn last_answer(&self) -> CallAnswer {
            self.last_ans
        }
    }

    let strict = StrictScorm12Adapter::from_strict(StrictScorm12::new());
    let block = Rc::new(Cell::new(true));
    let mut api = Resend::new(
        ToggleApi {
            inner: strict.clone(),
            block: Rc::clone(&block),
            last_err: String::new(),
            last_ans: CallAnswer::True,
        },
        Standard::Scorm12,
    );
    let mut bridge = LmsBridge::for_standard(Standard::Scorm12);
    let mut player = Player::new(&course).expect("p");
    let _ = bridge.start(&mut api, &course);
    let fx = player.handle(&Input::Start);
    let _ = bridge.after_input(&mut api, &course, player.state(), &fx, 100);
    player.handle(&Input::SelectChoice { choice: "a".into() });
    let fx = player.handle(&Input::Submit);
    let _ = bridge.after_input(&mut api, &course, player.state(), &fx, 200);

    let mut now = 0u64;
    for _ in 0..15 {
        now += 65_000;
        let _ = api.poll(now);
    }
    assert!(!api.is_unsent());
    block.set(false);

    let fx = player.handle(&Input::Next);
    let _ = bridge.after_input(&mut api, &course, player.state(), &fx, 300);
    player.handle(&Input::SelectChoice { choice: "a".into() });
    let fx = player.handle(&Input::Submit);
    let warnings = bridge.after_input(&mut api, &course, player.state(), &fx, 400);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(
        strict.borrow().violations().is_empty(),
        "{:?}",
        strict.borrow().violations()
    );
    assert_eq!(
        strict.borrow().snapshot()["interactions"]
            .as_array()
            .expect("array")
            .len(),
        1
    );
}

#[test]
fn resend_commit_and_set_value_skip_inner_api_while_offline() {
    let mut resend = Resend::new(ControlledApi::new(), Standard::Scorm12);
    assert!(resend.initialize());
    resend.set_online(false);
    let calls_before = resend.inner().calls.len();
    assert!(resend.set_value("cmi.core.lesson_location", "s1"));
    assert!(!resend.commit());
    assert!(resend.set_value("cmi.core.lesson_location", "s2"));
    assert!(!resend.commit());
    assert!(resend.inner().calls[calls_before..].is_empty());

    resend.set_online(true);
    assert!(resend.commit());
    assert_eq!(resend.inner().store["cmi.core.lesson_location"], "s2");
}

#[test]
fn resend_cap_never_splits_interaction_mid_record() {
    let mut resend = Resend::new(ControlledApi::new(), Standard::Scorm2004);
    assert!(resend.initialize());
    resend.set_online(false);
    resend.set_value("cmi.location", "s0");
    assert!(!resend.commit());
    for i in 0..1998 {
        assert!(resend.set_value(&format!("cmi.interactions.{i}.id"), &format!("i{i}")));
    }
    // Slot #2000 accepts `.id` and still keeps the rest of interaction 1998 intact.
    assert!(resend.set_value("cmi.interactions.1998.id", "i1998"));
    assert!(resend.set_value("cmi.interactions.1998.type", "choice"));
    assert!(resend.set_value("cmi.interactions.1998.result", "correct"));
    // Next interaction past the cap is refused atomically (id and fields alike).
    assert!(!resend.set_value("cmi.interactions.1999.id", "i1999"));
    assert!(!resend.set_value("cmi.interactions.1999.type", "choice"));
}

#[test]
fn resend_protects_newer_tab_progress_and_tolerates_lms_whitespace_or_empty_reads() {
    #[derive(Default)]
    struct SharedLms {
        store: BTreeMap<String, String>,
        read_override: Option<String>,
    }
    struct TabApi {
        lms: Rc<RefCell<SharedLms>>,
        net: Rc<Cell<bool>>,
        last_err: String,
        last_ans: CallAnswer,
    }
    impl CmiApi for TabApi {
        fn initialize(&mut self) -> bool {
            self.last_ans = CallAnswer::True;
            true
        }
        fn get_value(&mut self, key: &str) -> String {
            let lms = self.lms.borrow();
            if key == "cmi.suspend_data"
                && let Some(over) = &lms.read_override
            {
                return over.clone();
            }
            lms.store.get(key).cloned().unwrap_or_default()
        }
        fn set_value(&mut self, key: &str, value: &str) -> bool {
            if !self.net.get() {
                self.last_err = "101: offline".into();
                self.last_ans = CallAnswer::False;
                return false;
            }
            self.lms
                .borrow_mut()
                .store
                .insert(key.to_owned(), value.to_owned());
            self.last_ans = CallAnswer::True;
            true
        }
        fn commit(&mut self) -> bool {
            if !self.net.get() {
                self.last_err = "101: offline".into();
                self.last_ans = CallAnswer::False;
                return false;
            }
            self.last_ans = CallAnswer::True;
            true
        }
        fn finish(&mut self) -> bool {
            self.last_ans = CallAnswer::True;
            true
        }
        fn last_error(&mut self) -> String {
            self.last_err.clone()
        }
        fn last_answer(&self) -> CallAnswer {
            self.last_ans
        }
    }

    // 1. Two tabs: offline Tab 1 must not overwrite newer Tab 2 progress on reconnect.
    let shared = Rc::new(RefCell::new(SharedLms::default()));
    let tab1_net = Rc::new(Cell::new(false));
    let mut tab1 = Resend::new(
        TabApi {
            lms: Rc::clone(&shared),
            net: Rc::clone(&tab1_net),
            last_err: String::new(),
            last_ans: CallAnswer::True,
        },
        Standard::Scorm12,
    );
    tab1.initialize();
    tab1.set_online(false);
    tab1.set_value("cmi.core.lesson_location", "s-intro");
    tab1.set_value("cmi.suspend_data", "cc2:OLD_TAB1_SLIDE1");
    assert!(!tab1.commit());

    let mut tab2 = Resend::new(
        TabApi {
            lms: Rc::clone(&shared),
            net: Rc::new(Cell::new(true)),
            last_err: String::new(),
            last_ans: CallAnswer::True,
        },
        Standard::Scorm12,
    );
    tab2.initialize();
    tab2.set_value("cmi.core.lesson_location", "s-results");
    tab2.set_value("cmi.suspend_data", "cc2:NEW_TAB2_FINISHED");
    assert!(tab2.commit());

    tab1_net.set(true);
    tab1.set_online(true);
    assert_eq!(
        tab1.poll(10_000),
        None,
        "must not claim Saved when discarded"
    );
    assert_eq!(
        shared.borrow().store["cmi.suspend_data"],
        "cc2:NEW_TAB2_FINISHED"
    );
    assert!(!tab1.take_warnings().is_empty());

    // 2. Single tab: an LMS returning empty or whitespace/CRLF-rewritten suspend_data still receives replay.
    for rewrite in ["", "  \r\n ", "cc2:PREV\r\n  VALUE "] {
        let lms = Rc::new(RefCell::new(SharedLms::default()));
        let net = Rc::new(Cell::new(true));
        let mut tab = Resend::new(
            TabApi {
                lms: Rc::clone(&lms),
                net: Rc::clone(&net),
                last_err: String::new(),
                last_ans: CallAnswer::True,
            },
            Standard::Scorm12,
        );
        tab.initialize();
        tab.set_value("cmi.suspend_data", "cc2:PREVVALUE");
        assert!(tab.commit());

        lms.borrow_mut().read_override = Some(rewrite.to_owned());
        net.set(false);
        tab.set_online(false);
        tab.set_value("cmi.suspend_data", "cc2:NEXTVALUE");
        assert!(!tab.commit());

        net.set(true);
        tab.set_online(true);
        assert!(tab.commit(), "rewrite={rewrite:?} must not block replay");
        assert_eq!(lms.borrow().store["cmi.suspend_data"], "cc2:NEXTVALUE");
    }
}
