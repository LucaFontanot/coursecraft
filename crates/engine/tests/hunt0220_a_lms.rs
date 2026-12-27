//! Break-it hunt M112 area A: wrong results heard by the pretend LMS standards.

use coursecraft_course::{Course, QuizSettings};
use coursecraft_engine::pretend_lms::{LmsTestStandard, PretendLmsSession};
use coursecraft_logic::{Input, Player, decode_suspend, encode_suspend};

fn quiz_slide(id: &str, points: u32) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "title": id,
        "duration_ms": 1000,
        "question": {
            "kind": "multiple_choice",
            "prompt": "Pick a",
            "choices": [
                { "id": "a", "text": "A", "correct": true },
                { "id": "b", "text": "B" }
            ],
            "points": points,
            "attempts": 1
        },
        "objects": [{
            "id": format!("sub-{id}"),
            "kind": { "type": "button", "label": "Submit" },
            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
        }],
        "triggers": [{
            "when": { "event": "click", "object": format!("sub-{id}") },
            "action": { "action": "submit_question" }
        }]
    })
}

fn all_quiz_course(passing: u8, slides: Vec<serde_json::Value>) -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "hunt0220-lms",
        "title": "Hunt LMS",
        "build_id": "11111111-1111-4111-8111-111111111111",
        "quiz": { "passing_percent": passing },
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
            "quiz": {}
        },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": slides }]
    });
    Course::from_json(&json.to_string()).expect("course")
}

fn click(id: &str) -> Input {
    Input::Click { object: id.into() }
}

fn standards() -> [LmsTestStandard; 4] {
    [
        LmsTestStandard::Scorm12,
        LmsTestStandard::Scorm2004,
        LmsTestStandard::Cmi5,
        LmsTestStandard::Xapi,
    ]
}

#[test]
fn hunt0220_a_lms_held_quiz_wrong_after_passing_percent_change() {
    let old = all_quiz_course(
        40,
        vec![
            quiz_slide("q1", 10),
            quiz_slide("q2", 10),
            serde_json::json!({"id": "end", "title": "End", "duration_ms": 1000}),
        ],
    );
    let mut p = Player::new(&old).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&click("sub-q1"));
    p.handle(&Input::Next);
    p.handle(&Input::SelectChoice { choice: "b".into() });
    p.handle(&click("sub-q2"));
    let saved = encode_suspend(&old, p.state());

    let mut new = old.clone();
    new.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    new.quiz = Some(QuizSettings {
        passing_percent: 80,
        ..Default::default()
    });
    let decoded = decode_suspend(&new, &saved).expect("import");

    for std in standards() {
        let mut pn = Player::resume(&new, decoded.clone()).expect("resume");
        let mut session = PretendLmsSession::new(std, &new);
        for input in [Input::Start, Input::Next] {
            let fx = pn.handle(&input);
            session.on_effects(&new, &pn, &fx, 100);
        }
        let snap = session.snapshot(&new);
        assert_eq!(
            snap.outcome, "failed",
            "{std:?} must hear failed for a 50% score against 80% passing: {snap:?}"
        );
    }
}

#[test]
fn hunt0220_a_lms_held_quiz_wrong_after_graded_question_added() {
    let old = all_quiz_course(
        80,
        vec![
            quiz_slide("q1", 10),
            serde_json::json!({"id": "end", "title": "End", "duration_ms": 1000}),
        ],
    );
    let mut p = Player::new(&old).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&click("sub-q1"));
    let saved = encode_suspend(&old, p.state());

    let mut new = old.clone();
    new.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    let q2: coursecraft_course::Slide = serde_json::from_value(quiz_slide("q2", 10)).expect("q2");
    new.scenes[0].slides.insert(1, q2);
    let decoded = decode_suspend(&new, &saved).expect("import");

    for std in standards() {
        let mut pn = Player::resume(&new, decoded.clone()).expect("resume");
        let mut session = PretendLmsSession::new(std, &new);
        for input in [Input::Start, Input::Next, Input::Next] {
            let fx = pn.handle(&input);
            session.on_effects(&new, &pn, &fx, 100);
        }
        let snap = session.snapshot(&new);
        assert_ne!(
            snap.outcome, "passed",
            "{std:?} must not hear passed while the added graded question is unanswered: {snap:?}"
        );
    }
}
