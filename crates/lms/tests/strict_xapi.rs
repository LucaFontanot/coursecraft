//! Strict xAPI 1.0.3 / cmi5 bridge integration tests (`XapiBridge` -> `StrictLrs`).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use coursecraft_course::{CompletionStatus, Course, QuestionKind, Value as VarValue, VariableDef};
use coursecraft_lms::strict_adapters::StrictLrsAdapter;
use coursecraft_lms::{
    HANDSHAKE_TIMEOUT_MS, LrsApi, LrsMethod, LrsRequest, LrsResponse, XapiBridge,
};
use coursecraft_logic::{Answer, Effect, LearnerResponse, Player, PlayerState};
use coursecraft_strict_lms::{Flavor, LaunchSpec, StrictLrs, build_cmi5_launch_data};
use coursecraft_xapi::LaunchParams;
use serde_json::{Value, json};

fn make_lrs_adapter(lrs: StrictLrs) -> StrictLrsAdapter {
    StrictLrsAdapter::new(lrs).with_now_iso("2026-11-21T10:00:00Z")
}

fn hello_course() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    Course::from_json(json).expect("hello-course parses")
}

fn cmi5_actor() -> Value {
    json!({
        "objectType": "Agent",
        "account": { "homePage": "https://lms.example", "name": "alice" },
        "name": "Alice"
    })
}

fn register_cmi5(
    lrs: &mut StrictLrs,
    launch_mode: &str,
    mastery_score: Option<f64>,
) -> LaunchParams {
    let fetch_id = "f1";
    let activity_id = "https://lms.example/activities/hello";
    let registration = "11111111-1111-4111-8111-111111111111";
    let launch_doc =
        build_cmi5_launch_data(activity_id, "sess-1", launch_mode, mastery_score, None);
    lrs.register_launch(
        LaunchSpec {
            flavor: Flavor::Cmi5,
            activity_id: activity_id.to_owned(),
            actor: cmi5_actor(),
            registration: Some(registration.to_owned()),
            launch_mode: launch_mode.to_owned(),
            mastery_score,
            session_id: "sess-1".to_owned(),
            grouping_ids: vec![activity_id.to_owned()],
            fetch_id: Some(fetch_id.to_owned()),
            auth_token: Some("tok-1".to_owned()),
        },
        Some(launch_doc),
    );
    let query = format!(
        "endpoint=https://lrs.example/xapi&fetch=https://lrs.example/fetch/{fetch_id}&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%2C%22name%22%3A%22Alice%22%7D&registration={registration}&activityId=https%3A%2F%2Flms.example%2Factivities%2Fhello"
    );
    LaunchParams::parse(&query, Flavor::Cmi5).expect("cmi5 launch params")
}

fn pump_ready(bridge: &mut XapiBridge, api: &mut StrictLrsAdapter, course: &Course) -> Vec<String> {
    bridge.start(api);
    let mut warnings = Vec::new();
    for step in 1..=5 {
        let tick = bridge.tick(api, course, step * 100);
        warnings.extend(tick.warnings);
        if tick.plan.is_some() {
            break;
        }
    }
    warnings
}

#[test]
fn a3_1_full_cmi5_launch_pass_terminate() {
    let mut course = hello_course();
    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", Some(0.8));
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, Flavor::Cmi5, &course);

    let w = pump_ready(&mut bridge, &mut api, &course);
    assert!(w.is_empty(), "{w:?}");

    let kinds: &[(&str, Value, LearnerResponse)] = &[
        (
            "q-tf",
            json!({"kind":"true_false","prompt":"TF","choices":[{"id":"true","text":"T","correct":true},{"id":"false","text":"F","correct":false}],"points":10}),
            LearnerResponse::Choices(vec!["true".into()]),
        ),
        (
            "q-mc",
            json!({"kind":"multiple_choice","prompt":"MC","choices":[{"id":"a","text":"A","correct":true}],"points":10}),
            LearnerResponse::Choices(vec!["a".into()]),
        ),
        (
            "q-mr",
            json!({"kind":"multiple_response","prompt":"MR","choices":[{"id":"a","text":"A","correct":true},{"id":"b","text":"B","correct":true}],"points":10}),
            LearnerResponse::Choices(vec!["a".into(), "b".into()]),
        ),
        (
            "q-fill",
            json!({"kind":"fill_in","prompt":"Fill","choices":[],"accepted":["Rust"],"points":10}),
            LearnerResponse::Text("Rust".into()),
        ),
        (
            "q-num",
            json!({"kind":"numeric","prompt":"Num","choices":[],"numeric_answers":[{"condition":"between","value":10,"upper":20},{"condition":"equal_to","value":42.5}],"points":10}),
            LearnerResponse::Text("15".into()),
        ),
        (
            "q-wb",
            json!({"kind":"word_bank","prompt":"Fill","choices":[],"word_bank_text":"{one} {two} {three} {four} {five} {six} {seven} {eight} {nine} {ten} {eleven} {twelve}","word_bank_distractors":["other"],"points":10}),
            LearnerResponse::Words(vec![
                "one".into(),
                "two".into(),
                "three".into(),
                "four".into(),
                "five".into(),
                "six".into(),
                "seven".into(),
                "eight".into(),
                "nine".into(),
                "ten".into(),
                "eleven".into(),
                "twelve".into(),
            ]),
        ),
        (
            "q-seq",
            json!({"kind":"sequence","prompt":"Seq","choices":[{"id":"s1","text":"1"},{"id":"s2","text":"2"}],"points":10}),
            LearnerResponse::Sequence(vec!["s1".into(), "s2".into()]),
        ),
        (
            "q-match",
            json!({"kind":"matching","prompt":"Match","choices":[],"pairs":[{"id":"p1","left":"L","right":"R"}],"points":10}),
            LearnerResponse::Pairs(vec![("p1".into(), "p1".into())]),
        ),
        (
            "q-hotspot",
            json!({"kind":"hotspot","prompt":"Hot","choices":[],"regions":[{"id":"r1","shape":"rect","x":0.0,"y":0.0,"w":5.0,"h":5.0,"correct":true}],"points":10}),
            LearnerResponse::Regions(vec!["r1".into()]),
        ),
        (
            "q-drag",
            json!({"kind":"drag_drop","prompt":"Drag","choices":[],"drag_items":[{"item":"d1","target":"t1"}],"points":10}),
            LearnerResponse::Pairs(vec![("d1".into(), "t1".into())]),
        ),
        (
            "q-freeform",
            json!({"kind":"freeform","prompt":"Free","choices":[],"points":10,"correct_when":{"compare":{"variable":"tabs_seen","op":"ge","value":0}}}),
            LearnerResponse::Text("correct".into()),
        ),
        (
            "q-likert",
            json!({"kind":"likert","prompt":"Likert","choices":[{"id":"1","text":"1"}]}),
            LearnerResponse::Choices(vec!["1".into()]),
        ),
        (
            "q-short",
            json!({"kind":"short_answer","prompt":"Short","choices":[]}),
            LearnerResponse::Text("ok".into()),
        ),
        (
            "q-essay",
            json!({"kind":"essay","prompt":"Essay","choices":[]}),
            LearnerResponse::Text("essay".into()),
        ),
    ];

    let mut state = PlayerState::default();
    for (idx, (id, q_json, resp)) in kinds.iter().enumerate() {
        let mut slide = course.scenes[0].slides[0].clone();
        slide.id = (*id).to_owned();
        slide.question = Some(serde_json::from_value(q_json.clone()).expect("q"));
        course.scenes[0].slides.push(slide);
        state.last_response = Some(resp.clone());
        let is_survey = matches!(
            course
                .play_slide(id)
                .and_then(|s| s.question.as_ref())
                .map(|q| q.kind),
            Some(QuestionKind::Likert | QuestionKind::ShortAnswer | QuestionKind::Essay)
        );
        state.answers.insert(
            (*id).to_owned(),
            Answer {
                attempts: 1,
                correct: !is_survey,
                points: if is_survey { 0 } else { 10 },
            },
        );
        let w = bridge.after_input(
            &mut api,
            &course,
            &state,
            &[Effect::QuestionAnswered {
                slide: (*id).to_owned(),
                correct: !is_survey,
                points: if is_survey { 0 } else { 10 },
                attempts_left: None,
            }],
            1000 + idx as u64 * 100,
            1000 + idx as u64 * 100,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[
            Effect::Score {
                raw: 100,
                max: 100,
                percent: 100,
                status: CompletionStatus::Passed,
            },
            Effect::Exit,
        ],
        3000,
        3000,
    );
    assert!(w.is_empty(), "{w:?}");

    let lrs_ref = api.borrow();
    let verbs: Vec<&str> = lrs_ref
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next())
        .collect();
    assert_eq!(verbs.first().copied(), Some("initialized"));
    assert_eq!(verbs.iter().filter(|&&v| v == "answered").count(), 14);
    let numeric = lrs_ref
        .statements()
        .iter()
        .find(|s| {
            s["object"]["id"]
                .as_str()
                .is_some_and(|id| id.contains("q-num"))
        })
        .expect("numeric answered statement");
    let rendered = serde_json::to_string(numeric).expect("statement renders");
    assert!(
        rendered.contains("\"interactionType\":\"numeric\""),
        "{rendered}"
    );
    assert!(rendered.contains("10[:]20"), "{rendered}");
    assert!(
        rendered.contains("42.5[:]42.5"),
        "an exact numeric answer is a collapsed range in xAPI too: {rendered}"
    );
    // A 12-blank word bank follows the fill-in SPM in xAPI too (patterns
    // follow the SCORM 2004 formats): its pattern and response carry the
    // first ten blanks only.
    let word_bank = lrs_ref
        .statements()
        .iter()
        .find(|s| {
            s["object"]["id"]
                .as_str()
                .is_some_and(|id| id.contains("q-wb"))
        })
        .expect("word bank answered statement");
    let rendered = serde_json::to_string(word_bank).expect("statement renders");
    assert!(
        rendered.contains("\"interactionType\":\"fill-in\""),
        "{rendered}"
    );
    assert!(rendered.contains("one[,]two"), "{rendered}");
    assert!(
        !rendered.contains("eleven"),
        "blanks past the fill-in SPM of 10 are not reported: {rendered}"
    );
    assert_eq!(
        verbs[verbs.len() - 3..],
        ["passed", "completed", "terminated"]
    );
    assert!(
        lrs_ref.violations().is_empty(),
        "{:?}",
        lrs_ref.violations()
    );
}

#[test]
fn a3_1_word_bank_duplicates_and_phrases_report_verbatim() {
    let mut course = hello_course();
    let mut slide = course.scenes[0].slides[0].clone();
    slide.id = "q-wb-dup".to_owned();
    slide.question = Some(
        serde_json::from_value(json!({
            "kind": "word_bank",
            "prompt": "Fill?",
            "choices": [],
            "word_bank_text": "To {be} or not to {be} in {New York}.",
            "word_bank_reuse": true,
            "word_bank_distractors": ["café"],
            "points": 10
        }))
        .expect("word_bank"),
    );
    course.scenes[0].slides.push(slide);

    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", Some(0.8));
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, Flavor::Cmi5, &course);
    let w = pump_ready(&mut bridge, &mut api, &course);
    assert!(w.is_empty(), "{w:?}");

    let mut state = PlayerState {
        last_response: Some(LearnerResponse::Words(vec![
            "be".into(),
            "be".into(),
            "café".into(),
        ])),
        ..PlayerState::default()
    };
    state.answers.insert(
        "q-wb-dup".to_owned(),
        Answer {
            attempts: 1,
            correct: false,
            points: 0,
        },
    );
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::QuestionAnswered {
            slide: "q-wb-dup".to_owned(),
            correct: false,
            points: 0,
            attempts_left: None,
        }],
        1000,
        1000,
    );
    assert!(w.is_empty(), "{w:?}");

    let lrs_ref = api.borrow();
    let statement = lrs_ref
        .statements()
        .iter()
        .find(|s| {
            s["object"]["id"]
                .as_str()
                .is_some_and(|id| id.contains("q-wb-dup"))
        })
        .expect("word bank answered statement");
    let rendered = serde_json::to_string(statement).expect("statement renders");
    assert!(
        rendered.contains("\"interactionType\":\"fill-in\""),
        "{rendered}"
    );
    assert!(
        rendered.contains("be[,]be[,]New York"),
        "repeated words and the phrase survive in the correct pattern: {rendered}"
    );
    assert!(
        rendered.contains("be[,]be[,]café"),
        "the learner response keeps duplicates and non-ASCII text: {rendered}"
    );
    assert!(
        lrs_ref.violations().is_empty(),
        "{:?}",
        lrs_ref.violations()
    );
}

#[test]
fn a3_4_fetch_single_use_and_empty_auth_token() {
    let course = hello_course();
    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", None);
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params.clone(), Flavor::Cmi5, &course);
    let _ = pump_ready(&mut bridge, &mut api, &course);

    // Fetch request had zero Authorization header.
    let fetch_req = api
        .requests()
        .iter()
        .find(|r| r.url.contains("/fetch/"))
        .expect("fetch request");
    assert!(
        !fetch_req
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("Authorization"))
    );

    // Reusing the same fetch URL returns error-code "1" -> reporting_lost() == true.
    let mut bridge2 = XapiBridge::new(params, Flavor::Cmi5, &course);
    let w2 = pump_ready(&mut bridge2, &mut api, &course);
    assert!(!w2.is_empty());
    assert!(bridge2.reporting_lost());

    // Empty auth-token in fetch response turns off reporting (BUG-A10).
    struct EmptyTokenApi {
        inbox: VecDeque<LrsResponse>,
    }
    impl LrsApi for EmptyTokenApi {
        fn send(&mut self, request: LrsRequest) {
            self.inbox.push_back(LrsResponse {
                id: request.id,
                status: 200,
                body: r#"{"auth-token":""}"#.to_owned(),
            });
        }
        fn poll(&mut self) -> Vec<LrsResponse> {
            self.inbox.drain(..).collect()
        }
        fn now_iso(&mut self) -> String {
            "2026-11-21T10:00:00Z".to_owned()
        }
        fn new_uuid(&mut self) -> String {
            "00000000-0000-4000-8000-000000000099".to_owned()
        }
    }
    let params_empty = LaunchParams::parse(
        "endpoint=https://lrs.example/xapi&fetch=https://lrs.example/fetch/f-empty&actor=%7B%22mbox%22%3A%22mailto%3Aa%40b.c%22%7D&registration=22222222-2222-4222-8222-222222222222&activityId=https%3A%2F%2Flms.example%2Factivities%2Fhello",
        Flavor::Cmi5,
    )
    .expect("params");
    let mut bridge_empty = XapiBridge::new(params_empty, Flavor::Cmi5, &course);
    let mut api_empty = EmptyTokenApi {
        inbox: VecDeque::new(),
    };
    bridge_empty.start(&mut api_empty);
    let tick = bridge_empty.tick(&mut api_empty, &course, 100);
    assert!(!tick.warnings.is_empty());
    assert!(bridge_empty.reporting_lost());
}

#[test]
fn a3_5_browse_and_review_modes() {
    let course = hello_course();
    let state = PlayerState::default();
    for mode in ["Browse", "Review"] {
        let mut lrs = StrictLrs::new();
        let params = register_cmi5(&mut lrs, mode, Some(0.8));
        let mut api = make_lrs_adapter(lrs);
        let mut bridge = XapiBridge::new(params, Flavor::Cmi5, &course);
        let w = pump_ready(&mut bridge, &mut api, &course);
        assert!(w.is_empty(), "{w:?}");
        let w = bridge.after_input(
            &mut api,
            &course,
            &state,
            &[
                Effect::QuestionAnswered {
                    slide: "s-quiz".into(),
                    correct: true,
                    points: 100,
                    attempts_left: None,
                },
                Effect::Score {
                    raw: 100,
                    max: 100,
                    percent: 100,
                    status: CompletionStatus::Passed,
                },
                Effect::Exit,
            ],
            1000,
            1000,
        );
        assert!(w.is_empty(), "{w:?}");
        assert!(!bridge.reporting_lost());
        let lrs_ref = api.borrow();
        let verbs: Vec<&str> = lrs_ref
            .statements()
            .iter()
            .filter_map(|s| s["verb"]["id"].as_str())
            .filter_map(|v| v.rsplit('/').next())
            .collect();
        assert_eq!(verbs, ["initialized", "terminated"]);
        assert!(
            lrs_ref.violations().is_empty(),
            "{:?}",
            lrs_ref.violations()
        );
    }
}

#[test]
fn a3_6_hostile_launch_data_and_404() {
    let course = hello_course();
    let mut lrs = StrictLrs::new();
    let _params = register_cmi5(&mut lrs, "Normal", None);
    let api = make_lrs_adapter(lrs);
    api.borrow_mut().add_token("Basic dG9rLTE=".to_owned());
    let put_resp = api.borrow_mut().handle_state(
        "PUT",
        "stateId=LMS.LaunchData&activityId=https://lms.example/activities/hello&agent=%7B%22mbox%22%3A%22mailto%3Aa%40b.c%22%7D",
        &[
            ("X-Experience-API-Version".into(), "1.0.3".into()),
            ("Authorization".into(), "Basic dG9rLTE=".into()),
        ],
        b"{}",
    );
    assert_eq!(put_resp.status, 403);

    let mut lrs2 = StrictLrs::new();
    lrs2.register_launch(
        LaunchSpec {
            flavor: Flavor::Cmi5,
            activity_id: "https://lms.example/activities/hello".into(),
            actor: cmi5_actor(),
            registration: Some("33333333-3333-4333-8333-333333333333".into()),
            launch_mode: "Normal".into(),
            mastery_score: None,
            session_id: "sess-hostile".into(),
            grouping_ids: vec![],
            fetch_id: Some("f-hostile".into()),
            auth_token: Some("tok-h".into()),
        },
        Some(json!({
            "masteryScore": 1.5,
            "returnURL": "javascript:alert(1)",
            "contextTemplate": {
                "extensions": {
                    "https://w3id.org/xapi/cmi5/context/extensions/sessionid": "sess-hostile"
                }
            }
        })),
    );
    let mut api2 = make_lrs_adapter(lrs2);
    let p2 = LaunchParams::parse(
        "endpoint=https://lrs.example/xapi&fetch=https://lrs.example/fetch/f-hostile&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%7D&registration=33333333-3333-4333-8333-333333333333&activityId=https%3A%2F%2Flms.example%2Factivities%2Fhello",
        Flavor::Cmi5,
    )
    .expect("p2");
    let mut bridge2 = XapiBridge::new(p2, Flavor::Cmi5, &course);
    let w2 = pump_ready(&mut bridge2, &mut api2, &course);
    assert!(w2.iter().any(|m| m.contains("masteryScore")), "{w2:?}");
    assert!(w2.iter().any(|m| m.contains("returnURL")), "{w2:?}");
    assert!(bridge2.return_url().is_none());
}

#[test]
fn a3_9_plain_xapi_relaunch_same_registration_and_none() {
    let course = hello_course();
    let state = PlayerState::default();
    let mut lrs = StrictLrs::new();
    lrs.add_token("Basic dXNlcjpwYXNz".to_owned());
    let lrs = Rc::new(RefCell::new(lrs));
    let seq = Rc::new(Cell::new(0));

    for (reg, sid) in [
        (Some("44444444-4444-4444-8444-444444444444"), "s1"),
        (Some("44444444-4444-4444-8444-444444444444"), "s2"),
        (None, "s3"),
    ] {
        let auth_hdr = format!("Basic tok-{sid}");
        lrs.borrow_mut().register_launch(
            LaunchSpec {
                flavor: Flavor::Xapi,
                activity_id: "urn:coursecraft:activity:hello-course".to_owned(),
                actor: json!({"mbox": "mailto:a@b.c"}),
                registration: reg.map(str::to_owned),
                launch_mode: "Normal".to_owned(),
                mastery_score: None,
                session_id: sid.to_owned(),
                grouping_ids: vec![],
                fetch_id: None,
                auth_token: Some(auth_hdr.clone()),
            },
            None,
        );
        let mut q = format!(
            "endpoint=https://lrs.example/xapi&auth=Basic%20tok-{sid}&actor=%7B%22mbox%22%3A%22mailto%3Aa%40b.c%22%7D"
        );
        if let Some(r) = reg {
            q.push_str(&format!("&registration={r}"));
        }
        let params = LaunchParams::parse(&q, Flavor::Xapi).expect("xapi params");
        let mut api = StrictLrsAdapter::from_shared(Rc::clone(&lrs), Rc::clone(&seq))
            .with_now_iso("2026-11-21T10:00:00Z");
        let mut bridge = XapiBridge::new(params, Flavor::Xapi, &course);
        let w = pump_ready(&mut bridge, &mut api, &course);
        assert!(w.is_empty(), "{sid}: {w:?}");
        let w = bridge.after_input(&mut api, &course, &state, &[Effect::Exit], 500, 500);
        assert!(w.is_empty(), "{sid}: {w:?}");
        assert!(
            api.borrow().violations().is_empty(),
            "{sid}: {:?}",
            api.borrow().violations()
        );
    }
}

#[test]
fn a3_10_keepalive_progress_cap_and_401_stop() {
    let mut course = hello_course();
    let var_def: VariableDef = serde_json::from_value(serde_json::json!({
        "name": "big",
        "value": ""
    }))
    .expect("var def");
    course.variables.push(var_def);
    let mut state = Player::new(&course).expect("player").state().clone();
    state
        .variables
        .insert("big".to_owned(), VarValue::Text("x".repeat(70_000)));

    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", None);
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, Flavor::Cmi5, &course);
    let _ = pump_ready(&mut bridge, &mut api, &course);

    // Oversized keepalive progress is skipped with a warning (BUG-A9).
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[
            Effect::VariableChanged {
                variable: "big".to_owned(),
                value: VarValue::Text("x".repeat(70_000)),
            },
            Effect::Exit,
        ],
        1000,
        1000,
    );
    assert!(w.iter().any(|m| m.contains("keepalive progress")), "{w:?}");
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );

    // Handshake timeout turns off reporting cleanly.
    let mut lrs2 = StrictLrs::new();
    let params2 = register_cmi5(&mut lrs2, "Normal", None);
    let mut bridge2 = XapiBridge::new(params2, Flavor::Cmi5, &course);
    struct DropApi;
    impl LrsApi for DropApi {
        fn send(&mut self, _: LrsRequest) {}
        fn poll(&mut self) -> Vec<LrsResponse> {
            Vec::new()
        }
        fn now_iso(&mut self) -> String {
            "2026-11-21T10:00:00Z".into()
        }
        fn new_uuid(&mut self) -> String {
            "00000000-0000-4000-8000-000000000001".into()
        }
    }
    let mut drop_api = DropApi;
    bridge2.start(&mut drop_api);
    let _ = bridge2.tick(&mut drop_api, &course, 0);
    let tick = bridge2.tick(&mut drop_api, &course, HANDSHAKE_TIMEOUT_MS + 1);
    assert!(tick.plan.is_some());
    assert!(bridge2.reporting_lost());
}

#[test]
fn a3_11_launch_params_hostless_url_and_redaction() {
    for bad_endpoint in ["http://", "https://", "https:///path"] {
        let q = format!(
            "endpoint={bad_endpoint}&auth=secret-tok&actor=%7B%22mbox%22%3A%22mailto%3Aa%40b.c%22%7D"
        );
        assert!(
            LaunchParams::parse(&q, Flavor::Xapi).is_err(),
            "should reject {bad_endpoint}"
        );
    }
    let q_bad_fetch = "endpoint=https://lrs.example/xapi&fetch=https://&actor=%7B%22mbox%22%3A%22mailto%3Aa%40b.c%22%7D&registration=r1&activityId=a1";
    assert!(LaunchParams::parse(q_bad_fetch, Flavor::Cmi5).is_err());

    let q_ok = "endpoint=https://lrs.example/xapi&auth=super-secret-auth&actor=%7B%22mbox%22%3A%5B%22mailto%3Aa%40b.c%22%5D%7D";
    let params = LaunchParams::parse(q_ok, Flavor::Xapi).expect("ok");
    let dbg = format!("{params:?}");
    assert!(!dbg.contains("super-secret-auth"));
}

#[test]
fn a3_12_lightbox_durability_parity() {
    let course = hello_course();
    let mut state = Player::new(&course).expect("player").state().clone();
    state.visited.insert("s-quiz".to_owned());

    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", None);
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, Flavor::Cmi5, &course);
    let _ = pump_ready(&mut bridge, &mut api, &course);

    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[
            Effect::LightboxOpened {
                slide: "s-quiz".to_owned(),
            },
            Effect::LightboxClosed {
                slide: "s-quiz".to_owned(),
            },
            Effect::Exit,
        ],
        1000,
        1000,
    );
    assert!(w.is_empty(), "{w:?}");
    let lrs_ref = api.borrow();
    let saved = lrs_ref
        .get_state(
            "coursecraft.progress",
            "https://lms.example/activities/hello",
            &cmi5_actor(),
            Some("11111111-1111-4111-8111-111111111111"),
        )
        .expect("progress saved");
    let doc: Value = serde_json::from_slice(saved).expect("json");
    let suspend = doc["suspend"].as_str().expect("suspend str");
    let decoded = coursecraft_logic::decode_suspend(&course, suspend).expect("decode");
    assert!(decoded.visited.contains("s-quiz"));
    assert!(
        lrs_ref.violations().is_empty(),
        "{:?}",
        lrs_ref.violations()
    );
}

#[test]
fn m53_b37_cmi5_keepalive_budget_and_order_pass_strict_lrs() {
    let mut course = hello_course();
    course.variables.push(VariableDef {
        name: "pad".to_owned(),
        value: VarValue::Text(String::new()),
        random_start: None,
        empty_when_zero: false,
    });
    let mut state = Player::new(&course).expect("player").state().clone();
    state
        .variables
        .insert("pad".to_owned(), VarValue::Text("z".repeat(12_000)));
    state.answers.insert(
        "s-quiz".to_owned(),
        Answer {
            attempts: 1,
            correct: true,
            points: 10,
        },
    );
    state.last_response = Some(LearnerResponse::Choices(vec!["b".into()]));

    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", None);
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, Flavor::Cmi5, &course);
    let _ = pump_ready(&mut bridge, &mut api, &course);

    let mut effects: Vec<Effect> = (0..150)
        .map(|_| Effect::QuestionAnswered {
            slide: "s-quiz".to_owned(),
            correct: true,
            points: 10,
            attempts_left: None,
        })
        .collect();
    effects.push(Effect::Score {
        raw: 10,
        max: 10,
        percent: 100,
        status: CompletionStatus::Passed,
    });
    effects.push(Effect::Completion {
        status: CompletionStatus::Passed,
    });
    effects.push(Effect::VariableChanged {
        variable: "pad".to_owned(),
        value: VarValue::Text("z".repeat(12_000)),
    });
    effects.push(Effect::Exit);

    let warnings = bridge.after_input(&mut api, &course, &state, &effects, 1500, 1500);
    assert!(
        warnings.iter().any(|w| w.contains("dropped")),
        "expected drop warning: {warnings:?}"
    );
    let keepalive: Vec<&LrsRequest> = api.requests().iter().filter(|r| r.keepalive).collect();
    assert_eq!(
        keepalive
            .iter()
            .filter(|r| r.method == LrsMethod::Post)
            .count(),
        1,
        "expected one keepalive statement POST"
    );
    assert_eq!(
        keepalive
            .iter()
            .filter(|r| r.method == LrsMethod::Put)
            .count(),
        1,
        "expected one keepalive progress PUT"
    );
    let total_keepalive_bytes: usize = keepalive
        .iter()
        .map(|r| r.body.as_ref().map_or(0, String::len))
        .sum();
    assert!(total_keepalive_bytes <= coursecraft_lms::MAX_KEEPALIVE_BODY);

    let lrs_ref = api.borrow();
    let verbs: Vec<&str> = lrs_ref
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next())
        .collect();
    assert_eq!(verbs.first().copied(), Some("initialized"));
    assert_eq!(verbs.last().copied(), Some("terminated"));
    assert!(verbs.contains(&"passed"), "missing passed verb: {verbs:?}");
    assert!(
        verbs.contains(&"completed"),
        "missing completed verb: {verbs:?}"
    );
    assert!(
        lrs_ref.violations().is_empty(),
        "strict cmi5 violations: {:?}",
        lrs_ref.violations()
    );
}

#[test]
fn m112_s2_cmi5_all_uses_completed_and_passed_and_holds_statements() {
    use coursecraft_course::{
        QuizSettings, QuizTracking, SlidesViewedTracking, TrackingMode, TrackingSettings,
    };
    use coursecraft_logic::{HeldQuiz, decode_suspend};
    use coursecraft_xapi::{MoveOn, PackageSpec, cmi5_xml};

    let mut course = hello_course();
    course.quiz = Some(QuizSettings {
        passing_percent: 80,
        ..Default::default()
    });
    course.tracking = TrackingSettings {
        mode: TrackingMode::All,
        slides_viewed: Some(SlidesViewedTracking::All),
        quiz: Some(QuizTracking {
            slide: Some("s-results".into()),
        }),
        variable: None,
    };
    let (move_on_name, mastery) = course.cmi5_move_on_and_mastery();
    assert_eq!(move_on_name, "CompletedAndPassed");
    assert_eq!(mastery, Some(80));
    let xml = cmi5_xml(&PackageSpec {
        course_id: course.id.clone(),
        title: course.title.clone(),
        mastery_score: mastery,
        move_on: MoveOn::CompletedAndPassed,
        language: course.language.clone(),
    });
    assert!(xml.contains("moveOn=\"CompletedAndPassed\""), "{xml}");

    let mut lrs = StrictLrs::new();
    let params = register_cmi5(&mut lrs, "Normal", Some(0.8));
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, coursecraft_xapi::Flavor::Cmi5, &course);
    let w = pump_ready(&mut bridge, &mut api, &course);
    assert!(w.is_empty(), "{w:?}");

    let mut state = PlayerState {
        held_quiz: Some(HeldQuiz {
            raw: 10,
            max: 10,
            percent: 100,
            status: CompletionStatus::Passed,
        }),
        ..PlayerState::default()
    };
    let w_hold = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::Score {
            raw: 10,
            max: 10,
            percent: 100,
            status: CompletionStatus::Incomplete,
        }],
        100,
        1_000,
    );
    assert!(w_hold.is_empty(), "{w_hold:?}");
    let _ = bridge.tick(&mut api, &course, 10_000);
    let _ = bridge.finish_session(&mut api, &course, Some(&state), 200);

    let verbs_held: Vec<String> = api
        .borrow()
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next().map(str::to_owned))
        .collect();
    assert!(!verbs_held.contains(&"passed".to_owned()), "{verbs_held:?}");
    assert!(!verbs_held.contains(&"failed".to_owned()), "{verbs_held:?}");
    assert!(
        !verbs_held.contains(&"completed".to_owned()),
        "{verbs_held:?}"
    );

    // Check progress document persisted cc3: held_quiz.
    let progress_bytes = api
        .borrow()
        .get_state(
            "coursecraft.progress",
            "https://lms.example/activities/hello",
            &cmi5_actor(),
            Some("11111111-1111-4111-8111-111111111111"),
        )
        .expect("progress state saved")
        .to_vec();
    let progress: Value = serde_json::from_slice(&progress_bytes).expect("progress json");
    let suspend = progress["suspend"].as_str().expect("suspend str");
    assert!(suspend.starts_with("cc3:"), "{suspend}");
    assert_eq!(
        decode_suspend(&course, suspend).expect("decode").held_quiz,
        state.held_quiz
    );

    // Release on a new session.
    let mut lrs2 = StrictLrs::new();
    let params2 = register_cmi5(&mut lrs2, "Normal", Some(0.8));
    let mut api2 = make_lrs_adapter(lrs2);
    let mut bridge2 = XapiBridge::new(params2, coursecraft_xapi::Flavor::Cmi5, &course);
    let _ = pump_ready(&mut bridge2, &mut api2, &course);
    state.held_quiz = None;
    state.all_tracking_reported = true;
    let _ = bridge2.after_input(
        &mut api2,
        &course,
        &state,
        &[
            Effect::Score {
                raw: 10,
                max: 10,
                percent: 100,
                status: CompletionStatus::Passed,
            },
            Effect::Completion {
                status: CompletionStatus::Passed,
            },
        ],
        300,
        2_000,
    );
    let _ = bridge2.finish_session(&mut api2, &course, Some(&state), 400);
    let lrs2_ref = api2.borrow();
    let verbs_rel: Vec<&str> = lrs2_ref
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next())
        .collect();
    assert!(verbs_rel.contains(&"passed"), "{verbs_rel:?}");
    assert!(verbs_rel.contains(&"completed"), "{verbs_rel:?}");
    assert!(
        lrs2_ref.violations().is_empty(),
        "{:?}",
        lrs2_ref.violations()
    );
}

#[test]
fn m112_s2_xapi_all_holds_until_all_rules_met() {
    use coursecraft_course::{Course, ExternalLrsSettings};
    use coursecraft_lms::ExternalLrsBridge;
    use coursecraft_logic::{Input, Player, decode_suspend};

    let course = Course::from_json(
        r#"{
            "schema_version": 1,
            "id": "xapi-all",
            "title": "xAPI ALL",
            "slide_size": { "w": 1280, "h": 720 },
            "quiz": { "passing_percent": 80 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [
                    {
                        "id": "q1",
                        "title": "Q1",
                        "duration_ms": 5000,
                        "question": {
                            "kind": "multiple_choice",
                            "prompt": "Pick a",
                            "choices": [
                                { "id": "a", "text": "A", "correct": true },
                                { "id": "b", "text": "B" }
                            ],
                            "points": 10,
                            "attempts": 1
                        },
                        "objects": [{
                            "id": "sub",
                            "kind": { "type": "button", "label": "Submit" },
                            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
                        }],
                        "triggers": [{
                            "when": { "event": "click", "object": "sub" },
                            "action": { "action": "submit_question" }
                        }]
                    },
                    { "id": "end", "title": "End", "duration_ms": 5000 }
                ]
            }]
        }"#,
    )
    .expect("course");

    // Drive a real Player in ALL mode into XapiBridge.
    let mut player = Player::new(&course).expect("player");
    let mut lrs = StrictLrs::new();
    let activity_id = "https://lms.example/activities/xapi-all";
    lrs.register_launch(
        LaunchSpec {
            flavor: Flavor::Xapi,
            activity_id: activity_id.to_owned(),
            actor: cmi5_actor(),
            registration: Some("11111111-1111-4111-8111-111111111111".to_owned()),
            launch_mode: "Normal".to_owned(),
            mastery_score: None,
            session_id: "sess-x".to_owned(),
            grouping_ids: vec![activity_id.to_owned()],
            fetch_id: None,
            auth_token: Some("Basic tok".to_owned()),
        },
        None,
    );
    let params = LaunchParams::parse(
        "endpoint=https://lrs.example/xapi&auth=Basic+tok&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%2C%22name%22%3A%22Alice%22%7D&registration=11111111-1111-4111-8111-111111111111&activity_id=https%3A%2F%2Flms.example%2Factivities%2Fxapi-all",
        coursecraft_xapi::Flavor::Xapi,
    )
    .expect("xapi params");
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params, coursecraft_xapi::Flavor::Xapi, &course);
    let _ = pump_ready(&mut bridge, &mut api, &course);

    let fx_start = player.handle(&Input::Start);
    let _ = bridge.after_input(&mut api, &course, player.state(), &fx_start, 50, 500);
    player.handle(&Input::SelectChoice { choice: "a".into() });
    let fx_hold = player.handle(&Input::Click {
        object: "sub".into(),
    });
    assert!(fx_hold.iter().any(|e| matches!(
        e,
        Effect::Score {
            status: CompletionStatus::Incomplete,
            ..
        }
    )));
    let _ = bridge.after_input(&mut api, &course, player.state(), &fx_hold, 100, 1_000);
    let _ = bridge.tick(&mut api, &course, 10_000);
    let _ = bridge.finish_session(&mut api, &course, Some(player.state()), 200);

    let xapi_verbs: Vec<String> = api
        .borrow()
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next().map(str::to_owned))
        .collect();
    assert!(!xapi_verbs.contains(&"passed".to_owned()), "{xapi_verbs:?}");
    assert!(
        !xapi_verbs.contains(&"completed".to_owned()),
        "{xapi_verbs:?}"
    );
    // Verify coursecraft.progress persisted cc3: with held_quiz.
    let progress_bytes = api
        .borrow()
        .get_state(
            "coursecraft.progress",
            activity_id,
            &cmi5_actor(),
            Some("11111111-1111-4111-8111-111111111111"),
        )
        .expect("progress state saved")
        .to_vec();
    let progress: Value = serde_json::from_slice(&progress_bytes).expect("progress json");
    let suspend = progress["suspend"].as_str().expect("suspend str");
    assert!(suspend.starts_with("cc3:"), "{suspend}");
    assert_eq!(
        decode_suspend(&course, suspend).expect("decode").held_quiz,
        player.state().held_quiz
    );

    // ExternalLrsBridge driven by the same real Player: ignores Score(Incomplete),
    // then emits passed + completed when end slide is visited.
    let mut player2 = Player::new(&course).expect("player2");
    let mut ext_lrs = StrictLrs::new();
    ext_lrs.register_launch(
        LaunchSpec {
            flavor: Flavor::Xapi,
            activity_id: activity_id.to_owned(),
            actor: cmi5_actor(),
            registration: Some("11111111-1111-4111-8111-111111111111".to_owned()),
            launch_mode: "Normal".to_owned(),
            mastery_score: None,
            session_id: "sess-ext".to_owned(),
            grouping_ids: vec![activity_id.to_owned()],
            fetch_id: None,
            auth_token: Some("Basic a2V5OnNlYw==".to_owned()),
        },
        None,
    );
    let mut ext_api = make_lrs_adapter(ext_lrs);
    let cfg = ExternalLrsSettings {
        enabled: true,
        endpoint: "https://lrs.example/xapi/".to_owned(),
        key: "key".to_owned(),
        secret: "sec".to_owned(),
        activity_id_base: activity_id.to_owned(),
    };
    let mut ext = ExternalLrsBridge::new(&cfg, &course, None, &mut ext_api)
        .expect("valid external lrs bridge");
    ext.start(&mut ext_api, 0);
    let fx2_start = player2.handle(&Input::Start);
    ext.after_input(&mut ext_api, &course, player2.state(), &fx2_start, 500, 50);
    player2.handle(&Input::SelectChoice { choice: "a".into() });
    let fx2_hold = player2.handle(&Input::Click {
        object: "sub".into(),
    });
    ext.after_input(
        &mut ext_api,
        &course,
        player2.state(),
        &fx2_hold,
        1_000,
        100,
    );
    let ext_verbs_held: Vec<String> = ext_api
        .borrow()
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next().map(str::to_owned))
        .collect();
    assert!(
        !ext_verbs_held.contains(&"passed".to_owned()),
        "{ext_verbs_held:?}"
    );
    assert!(
        !ext_verbs_held.contains(&"completed".to_owned()),
        "{ext_verbs_held:?}"
    );
    let fx2_rel = player2.handle(&Input::Next);
    ext.after_input(&mut ext_api, &course, player2.state(), &fx2_rel, 2_000, 200);
    ext.finish_session(&mut ext_api, 300);
    let ext_verbs_rel: Vec<String> = ext_api
        .borrow()
        .statements()
        .iter()
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next().map(str::to_owned))
        .collect();
    assert!(
        ext_verbs_rel.contains(&"passed".to_owned()),
        "{ext_verbs_rel:?}"
    );
    assert!(
        ext_verbs_rel.contains(&"completed".to_owned()),
        "{ext_verbs_rel:?}"
    );
}

#[test]
fn m112_f1_3_cmi5_and_xapi_republish_no_duplicate_or_lower_status() {
    use coursecraft_course::{Course, SlidesViewedTracking, TrackingMode, TrackingSettings};
    use coursecraft_logic::{Input, Player};

    let pump_plan = |bridge: &mut XapiBridge,
                     api: &mut StrictLrsAdapter,
                     course: &Course|
     -> coursecraft_lms::StartPlan {
        bridge.start(api);
        for step in 1..=5 {
            let tick = bridge.tick(api, course, step * 100);
            if let Some(plan) = tick.plan {
                return plan;
            }
        }
        panic!("bridge never became ready");
    };

    let mut course = Course::from_json(
        r#"{
            "schema_version": 1,
            "id": "xapi-rep",
            "title": "xAPI Republish",
            "build_id": "11111111-1111-4111-8111-111111111111",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [
                    { "id": "s1", "title": "S1", "duration_ms": 1000 },
                    { "id": "s2", "title": "S2", "duration_ms": 1000 },
                    { "id": "s3", "title": "S3", "duration_ms": 1000 }
                ]
            }]
        }"#,
    )
    .expect("course");
    course.tracking = TrackingSettings {
        mode: TrackingMode::Any,
        slides_viewed: Some(SlidesViewedTracking::All),
        quiz: None,
        variable: None,
    };

    // Republish removing s3 (new build_id).
    let mut course_v2 = course.clone();
    course_v2.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    course_v2.scenes[0].slides.pop();

    // cmi5: session 1 completes and writes coursecraft.progress; session 2 relaunches on course_v2.
    let mut lrs_cmi5 = StrictLrs::new();
    let params_cmi5 = register_cmi5(&mut lrs_cmi5, "Normal", None);
    let mut api_cmi5 = make_lrs_adapter(lrs_cmi5);
    let mut b_cmi5_1 = XapiBridge::new(params_cmi5, coursecraft_xapi::Flavor::Cmi5, &course);
    let _ = pump_plan(&mut b_cmi5_1, &mut api_cmi5, &course);
    let mut p_cmi5_1 = Player::new(&course).expect("p1");
    for inp in [Input::Start, Input::Next, Input::Next] {
        let fx = p_cmi5_1.handle(&inp);
        let _ = b_cmi5_1.after_input(&mut api_cmi5, &course, p_cmi5_1.state(), &fx, 100, 1_000);
    }
    let _ = b_cmi5_1.tick(&mut api_cmi5, &course, 10_000);
    let _ = b_cmi5_1.finish_session(&mut api_cmi5, &course, Some(p_cmi5_1.state()), 200);
    let stmts_before_cmi5 = api_cmi5.borrow().statements().len();

    // Relaunch with new session_id on same registration & activity.
    api_cmi5.borrow_mut().register_launch(
        LaunchSpec {
            flavor: Flavor::Cmi5,
            activity_id: "https://lms.example/activities/hello".into(),
            actor: cmi5_actor(),
            registration: Some("11111111-1111-4111-8111-111111111111".into()),
            launch_mode: "Normal".into(),
            mastery_score: None,
            session_id: "sess-cmi5-2".into(),
            grouping_ids: vec![],
            fetch_id: Some("fetch-cmi5-2".into()),
            auth_token: Some("tok-cmi5-2".into()),
        },
        Some(json!({
            "contextTemplate": {
                "extensions": {
                    "https://w3id.org/xapi/cmi5/context/extensions/sessionid": "sess-cmi5-2"
                }
            }
        })),
    );
    let params_cmi5_2 = LaunchParams::parse(
        "endpoint=https://lrs.example/xapi&fetch=https://lrs.example/fetch/fetch-cmi5-2&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%2C%22name%22%3A%22Alice%22%7D&registration=11111111-1111-4111-8111-111111111111&activityId=https%3A%2F%2Flms.example%2Factivities%2Fhello",
        Flavor::Cmi5,
    )
    .expect("cmi5 params 2");
    let mut b_cmi5_2 = XapiBridge::new(params_cmi5_2, coursecraft_xapi::Flavor::Cmi5, &course_v2);
    let plan_cmi5 = pump_plan(&mut b_cmi5_2, &mut api_cmi5, &course_v2);
    let mut p_cmi5_2 =
        Player::resume(&course_v2, plan_cmi5.resume.expect("resume")).expect("p_cmi5_2");
    let fx_cmi5 = p_cmi5_2.handle(&Input::Start);
    assert!(fx_cmi5.iter().any(|e| matches!(
        e,
        Effect::Completion {
            status: CompletionStatus::Completed
        }
    )));
    let _ = b_cmi5_2.after_input(
        &mut api_cmi5,
        &course_v2,
        p_cmi5_2.state(),
        &fx_cmi5,
        300,
        2_000,
    );
    let _ = b_cmi5_2.finish_session(&mut api_cmi5, &course_v2, Some(p_cmi5_2.state()), 400);
    let verbs_cmi5: Vec<String> = api_cmi5
        .borrow()
        .statements()
        .iter()
        .skip(stmts_before_cmi5)
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next().map(str::to_owned))
        .collect();
    assert!(
        !verbs_cmi5.contains(&"completed".to_owned()),
        "already-completed cmi5 must not emit a second completed statement: {verbs_cmi5:?}"
    );
    assert!(
        !verbs_cmi5.contains(&"failed".to_owned()),
        "already-completed cmi5 must not emit failed: {verbs_cmi5:?}"
    );

    // xAPI: session 1 completes and writes coursecraft.progress; session 2 relaunches on course_v2.
    let mut lrs_xapi = StrictLrs::new();
    let activity_id = "https://lms.example/activities/xapi-rep";
    lrs_xapi.register_launch(
        LaunchSpec {
            flavor: Flavor::Xapi,
            activity_id: activity_id.to_owned(),
            actor: cmi5_actor(),
            registration: Some("11111111-1111-4111-8111-111111111111".to_owned()),
            launch_mode: "Normal".to_owned(),
            mastery_score: None,
            session_id: "sess-xr-1".to_owned(),
            grouping_ids: vec![activity_id.to_owned()],
            fetch_id: None,
            auth_token: Some("Basic tok".to_owned()),
        },
        None,
    );
    let params_xapi = LaunchParams::parse(
        "endpoint=https://lrs.example/xapi&auth=Basic+tok&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%2C%22name%22%3A%22Alice%22%7D&registration=11111111-1111-4111-8111-111111111111&activity_id=https%3A%2F%2Flms.example%2Factivities%2Fxapi-rep",
        coursecraft_xapi::Flavor::Xapi,
    )
    .expect("xapi params");
    let mut api_xapi = make_lrs_adapter(lrs_xapi);
    let mut b_xapi_1 =
        XapiBridge::new(params_xapi.clone(), coursecraft_xapi::Flavor::Xapi, &course);
    let _ = pump_plan(&mut b_xapi_1, &mut api_xapi, &course);
    let mut p_xapi_1 = Player::new(&course).expect("px1");
    for inp in [Input::Start, Input::Next, Input::Next] {
        let fx = p_xapi_1.handle(&inp);
        let _ = b_xapi_1.after_input(&mut api_xapi, &course, p_xapi_1.state(), &fx, 100, 1_000);
    }
    let _ = b_xapi_1.tick(&mut api_xapi, &course, 10_000);
    let _ = b_xapi_1.finish_session(&mut api_xapi, &course, Some(p_xapi_1.state()), 200);
    let stmts_before_xapi = api_xapi.borrow().statements().len();

    let mut b_xapi_2 = XapiBridge::new(params_xapi, coursecraft_xapi::Flavor::Xapi, &course_v2);
    let plan_xapi = pump_plan(&mut b_xapi_2, &mut api_xapi, &course_v2);
    let mut p_xapi_2 =
        Player::resume(&course_v2, plan_xapi.resume.expect("resume")).expect("p_xapi_2");
    let fx_xapi = p_xapi_2.handle(&Input::Start);
    assert!(fx_xapi.iter().any(|e| matches!(
        e,
        Effect::Completion {
            status: CompletionStatus::Completed
        }
    )));
    let _ = b_xapi_2.after_input(
        &mut api_xapi,
        &course_v2,
        p_xapi_2.state(),
        &fx_xapi,
        300,
        2_000,
    );
    let _ = b_xapi_2.finish_session(&mut api_xapi, &course_v2, Some(p_xapi_2.state()), 400);
    let verbs_xapi: Vec<String> = api_xapi
        .borrow()
        .statements()
        .iter()
        .skip(stmts_before_xapi)
        .filter_map(|s| s["verb"]["id"].as_str())
        .filter_map(|v| v.rsplit('/').next().map(str::to_owned))
        .collect();
    assert!(
        !verbs_xapi.contains(&"completed".to_owned()),
        "already-completed xAPI must not emit a second completed statement: {verbs_xapi:?}"
    );
    assert!(
        !verbs_xapi.contains(&"failed".to_owned()),
        "already-completed xAPI must not emit failed: {verbs_xapi:?}"
    );
}

#[test]
fn m112_f2_16_xapi_bridge_flushes_videos_watched_immediately() {
    use coursecraft_logic::{Input, Player};

    let pump_plan = |bridge: &mut XapiBridge,
                     api: &mut StrictLrsAdapter,
                     course: &Course|
     -> coursecraft_lms::StartPlan {
        bridge.start(api);
        for step in 1..=5 {
            let tick = bridge.tick(api, course, step * 100);
            if let Some(plan) = tick.plan {
                return plan;
            }
        }
        panic!("bridge never became ready");
    };

    let json = serde_json::json!({
        "schema_version": 1,
        "id": "m112-f2-16-xapi-flush",
        "title": "xAPI Video Flush",
        "player": { "next_requires": { "kind": "videos_watched" } },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [{
                "id": "s1",
                "title": "Watch",
                "duration_ms": 5000,
                "objects": [{
                    "id": "v1",
                    "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
                    "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
                }]
            }]
        }]
    });
    let course = Course::from_json(&json.to_string()).expect("course");
    let mut lrs = StrictLrs::new();
    let activity_id = "https://lms.example/activities/video-flush";
    let params = LaunchParams::parse(
        "endpoint=https://lrs.example/xapi&auth=Basic+tok&actor=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%2C%22name%22%3A%22Alice%22%7D&registration=22222222-2222-4222-8222-222222222222&activity_id=https%3A%2F%2Flms.example%2Factivities%2Fvideo-flush",
        coursecraft_xapi::Flavor::Xapi,
    )
    .expect("xapi params");
    lrs.register_launch(
        LaunchSpec {
            flavor: Flavor::Xapi,
            activity_id: activity_id.to_owned(),
            actor: cmi5_actor(),
            registration: Some("22222222-2222-4222-8222-222222222222".to_owned()),
            launch_mode: "Normal".to_owned(),
            mastery_score: None,
            session_id: "sess-vf-1".to_owned(),
            grouping_ids: vec![activity_id.to_owned()],
            fetch_id: None,
            auth_token: Some("Basic tok".to_owned()),
        },
        None,
    );
    let mut api = make_lrs_adapter(lrs);
    let mut bridge = XapiBridge::new(params.clone(), coursecraft_xapi::Flavor::Xapi, &course);
    let _ = pump_plan(&mut bridge, &mut api, &course);

    let mut player = Player::new(&course).expect("player");
    let fx = player.handle(&Input::Start);
    let _ = bridge.after_input(&mut api, &course, player.state(), &fx, 100, 1_000);
    let _ = bridge.tick(&mut api, &course, 10_000);

    // Watch through via MediaTime (no SlideEntered effect).
    for (step, t) in (1000..=5000).step_by(1000).enumerate() {
        let fx = player.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: t as f64,
            duration_ms: Some(5000),
            since_ms: Some(1000),
        });
        let _ = bridge.after_input(
            &mut api,
            &course,
            player.state(),
            &fx,
            200 + step as u64 * 1_000,
            2_000 + step as u64 * 1_000,
        );
    }
    let _ = bridge.tick(&mut api, &course, 20_000);

    // A fresh bridge resuming from the LRS must see the watched video.
    let mut bridge2 = XapiBridge::new(params, coursecraft_xapi::Flavor::Xapi, &course);
    let plan = pump_plan(&mut bridge2, &mut api, &course);
    let resumed = plan.resume.expect("resume state saved");
    let mut p2 = Player::resume(&course, resumed).expect("resume player");
    p2.handle(&Input::Start);
    assert!(
        p2.can_next(),
        "XapiBridge must flush videos_watched immediately"
    );
}
