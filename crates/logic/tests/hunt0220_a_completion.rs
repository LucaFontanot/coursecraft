//! Break-it hunt M112 area A: completion rules and suspend imports.

use coursecraft_course::{
    CompletionStatus, Course, QuizSettings, SlidesViewedTracking, TrackingMode, TrackingSettings,
};
use coursecraft_logic::{Effect, Input, Player, decode_suspend, encode_suspend};

fn plain(n: usize) -> Course {
    let slides: Vec<serde_json::Value> = (1..=n)
        .map(|i| {
            serde_json::json!({
                "id": format!("s{i}"),
                "title": format!("S{i}"),
                "duration_ms": 1000
            })
        })
        .collect();
    Course::from_json(
        &serde_json::json!({
            "schema_version": 1,
            "id": "hunt0220-a",
            "title": "Hunt A",
            "scenes": [{ "id": "sc", "title": "Scene", "slides": slides }]
        })
        .to_string(),
    )
    .expect("course")
}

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
        "id": "hunt0220-quiz",
        "title": "Hunt Quiz",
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

#[test]
fn hunt0220_a_pinned_build_looser_any_rule_resume_completes() {
    let mut old = plain(3);
    old.build_id = Some("pinned-build-0001".into());
    old.tracking = TrackingSettings {
        mode: TrackingMode::All,
        slides_viewed: Some(SlidesViewedTracking::All),
        quiz: None,
        variable: None,
    };
    let mut p = Player::new(&old).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Next); // visited s1, s2
    let saved = encode_suspend(&old, p.state());
    assert!(saved.starts_with("cc3:"), "{saved}");

    // Republished with the same pinned build id: Any mode, 2 slides now suffice.
    let mut new = old.clone();
    new.tracking = TrackingSettings {
        mode: TrackingMode::Any,
        slides_viewed: Some(SlidesViewedTracking::AtLeast { count: 2 }),
        quiz: None,
        variable: None,
    };
    let decoded = decode_suspend(&new, &saved).expect("decode");
    let mut pn = Player::resume(&new, decoded).expect("resume");
    let fx = pn.handle(&Input::Start);
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Completion { .. })),
        "looser Any rule already met on resume must report completion: {fx:?}"
    );
}

#[test]
fn hunt0220_a_held_quiz_recomputed_after_passing_percent_change() {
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
    p.handle(&Input::SelectChoice { choice: "a".into() }); // q1 10/10
    p.handle(&click("sub-q1"));
    p.handle(&Input::Next);
    p.handle(&Input::SelectChoice { choice: "b".into() }); // q2 0/10 => 50%
    p.handle(&click("sub-q2"));
    assert!(
        p.state().held_quiz.is_some(),
        "quiz held while end unvisited"
    );
    let saved = encode_suspend(&old, p.state());

    // Republish raises the passing score to 80%; 50% is now a fail.
    let mut new = old.clone();
    new.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    new.quiz = Some(QuizSettings {
        passing_percent: 80,
        ..Default::default()
    });
    let decoded = decode_suspend(&new, &saved).expect("import");
    let mut pn = Player::resume(&new, decoded).expect("resume");
    pn.handle(&Input::Start);
    let fx = pn.handle(&Input::Next);
    let scores: Vec<_> = fx
        .iter()
        .filter_map(|e| match e {
            Effect::Score {
                percent, status, ..
            } => Some((*percent, *status)),
            _ => None,
        })
        .collect();
    assert_eq!(
        scores,
        vec![(50, CompletionStatus::Failed)],
        "held quiz status must be recomputed against the new passing percentage"
    );
}

#[test]
fn hunt0220_a_held_quiz_dropped_after_graded_question_added() {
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
    assert!(
        p.state().held_quiz.is_some(),
        "quiz held while end unvisited"
    );
    let saved = encode_suspend(&old, p.state());

    // Republish adds a graded question. The old held Passed has no answer for it.
    let mut new = old.clone();
    new.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    let q2: coursecraft_course::Slide = serde_json::from_value(quiz_slide("q2", 10)).expect("q2");
    new.scenes[0].slides.insert(1, q2);
    let (decoded, report) = coursecraft_logic::decode_suspend_report(&new, &saved).expect("import");
    assert_eq!(report.expect("import report").answers_dropped, 0);
    let mut pn = Player::resume(&new, decoded).expect("resume");
    pn.handle(&Input::Start);
    pn.handle(&Input::Next); // enters q2, leaves it unanswered
    let fx = pn.handle(&Input::Next); // enters end: all slides visited
    let scores: Vec<_> = fx
        .iter()
        .filter_map(|e| match e {
            Effect::Score {
                raw,
                max,
                percent,
                status,
            } => Some((*raw, *max, *percent, *status)),
            _ => None,
        })
        .collect();
    assert!(
        !scores
            .iter()
            .any(|(_, _, _, status)| *status == CompletionStatus::Passed),
        "an added, unanswered graded question must not be reported Passed from the old held quiz: {scores:?}"
    );
}

#[test]
fn hunt0220_a_quiz_tracking_draw_placeholder_reports() {
    let c = Course::from_json(
        r#"{
        "schema_version": 1,
        "id": "hunt0220-bank-target",
        "title": "Bank Target",
        "quiz": { "passing_percent": 80 },
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
            "quiz": { "slide": "draw1" }
        },
        "banks": [{
            "id": "b1", "title": "B1",
            "slides": [
                { "id": "q1", "title": "Q1", "question": { "kind": "multiple_choice", "prompt": "Pick a", "choices": [
                    { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }
                ], "points": 10, "attempts": 1 }, "objects": [{
                    "id": "sub", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 1, "y": 1, "w": 50, "h": 20 }
                }], "triggers": [{ "when": { "event": "click", "object": "sub" }, "action": { "action": "submit_question" } }] }
            ]
        }],
        "scenes": [{
            "id": "sc1", "title": "S1",
            "slides": [
                { "id": "intro", "title": "Intro" },
                { "id": "draw1", "title": "Draw", "draw": { "bank": "b1", "count": 1 } }
            ]
        }]
    }"#,
    )
    .expect("course");
    let mut p = Player::new(&c).expect("player");
    let mut fx = p.handle(&Input::Start);
    fx.extend(p.handle(&Input::Next));
    fx.extend(p.handle(&Input::SelectChoice { choice: "a".into() }));
    fx.extend(p.handle(&Input::Click {
        object: "sub".into(),
    }));
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Score { .. } | Effect::Completion { .. })),
        "quiz tracking on a draw placeholder must report the quiz result"
    );
    let issues = c.validate();
    assert!(
        !issues.iter().any(|i| i.path == "/tracking/quiz/slide"),
        "validation warns that quiz score will be reported on slide entry: {issues:?}"
    );
}

#[test]
fn hunt0220_a_partial_preview_tracking_required_not_zero() {
    let mut c = plain(2);
    c.tracking = TrackingSettings {
        mode: TrackingMode::Any,
        slides_viewed: Some(SlidesViewedTracking::All),
        quiz: None,
        variable: None,
    };
    let subset = vec!["s1".to_string()];
    let mut p = Player::with_preview_subset(&c, 0, &subset).expect("preview");
    p.handle(&Input::Start);
    let (_, required, _) = p.tracking_status().slides_viewed.expect("rule shown");
    assert_ne!(
        required, 0,
        "partial preview must not show a required slide count of 0"
    );
}

#[test]
fn m112_f5_a1_cc2_without_section_11_keeps_seeding() {
    let mut c = plain(3);
    c.build_id = Some("pinned-cc2-0001".into());
    c.tracking = TrackingSettings {
        mode: TrackingMode::Any,
        slides_viewed: Some(SlidesViewedTracking::AtLeast { count: 2 }),
        quiz: None,
        variable: None,
    };
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Next); // visited s1, s2
    let saved = encode_suspend(&c, p.state());
    assert!(
        saved.starts_with("cc2:"),
        "mode: any with no tracking state stays cc2: {saved}"
    );
    let decoded = decode_suspend(&c, &saved).expect("decode");
    assert!(!decoded.suspend_has_tracking_flags);
    let mut pn = Player::resume(&c, decoded).expect("resume");
    let fx = pn.handle(&Input::Start);
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::Completion { .. })),
        "legacy cc2 same-build resume keeps existing seeding: {fx:?}"
    );
}

#[test]
fn m112_f5_a2_a3_held_quiz_upgrades_and_drops_when_max_changes() {
    let old = all_quiz_course(
        80,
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
    assert_eq!(
        p.state().held_quiz.expect("held").status,
        CompletionStatus::Failed
    );
    let saved = encode_suspend(&old, p.state());

    // Lower pass mark from 80% to 40%: held Failed becomes Passed.
    let mut lower_pass = old.clone();
    lower_pass.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    lower_pass.quiz = Some(QuizSettings {
        passing_percent: 40,
        ..Default::default()
    });
    let decoded = decode_suspend(&lower_pass, &saved).expect("import");
    assert_eq!(
        decoded.held_quiz.expect("kept").status,
        CompletionStatus::Passed
    );

    // Changing question points (max changes) drops held quiz and keeps answers.
    let mut different_max = old.clone();
    different_max.build_id = Some("33333333-3333-4333-8333-333333333333".into());
    let q3: coursecraft_course::Slide = serde_json::from_value(quiz_slide("q3", 5)).expect("q3");
    different_max.scenes[0].slides.insert(2, q3);
    let decoded = decode_suspend(&different_max, &saved).expect("import");
    assert!(decoded.held_quiz.is_none());
    assert!(decoded.answers.contains_key("q1"));
    assert!(decoded.answers.contains_key("q2"));
}

#[test]
fn m112_f5_a4_draw_placeholder_reports_after_all_drawn_submitted() {
    let c = Course::from_json(
        r#"{
        "schema_version": 1,
        "id": "m112-f5-a4",
        "title": "Draw Multi",
        "quiz": { "passing_percent": 50 },
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
            "quiz": { "slide": "draw1" }
        },
        "banks": [{
            "id": "b1", "title": "B1",
            "slides": [
                { "id": "q1", "title": "Q1", "question": { "kind": "multiple_choice", "prompt": "P1", "choices": [
                    { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }
                ], "points": 10, "attempts": 1 }, "objects": [{
                    "id": "sub1", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 1, "y": 1, "w": 50, "h": 20 }
                }], "triggers": [{ "when": { "event": "click", "object": "sub1" }, "action": { "action": "submit_question" } }] },
                { "id": "q2", "title": "Q2", "question": { "kind": "multiple_choice", "prompt": "P2", "choices": [
                    { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }
                ], "points": 10, "attempts": 1 }, "objects": [{
                    "id": "sub2", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 1, "y": 1, "w": 50, "h": 20 }
                }], "triggers": [{ "when": { "event": "click", "object": "sub2" }, "action": { "action": "submit_question" } }] }
            ]
        }],
        "scenes": [{
            "id": "sc1", "title": "S1",
            "slides": [
                { "id": "draw1", "title": "Draw", "draw": { "bank": "b1", "count": 2 } }
            ]
        }]
    }"#,
    )
    .expect("course");
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    let first_sub = if p.current_slide().expect("cur").id == "q1" {
        "sub1"
    } else {
        "sub2"
    };
    let mut fx1 = p.handle(&Input::SelectChoice { choice: "a".into() });
    fx1.extend(p.handle(&click(first_sub)));
    assert!(
        !fx1.iter().any(|e| matches!(e, Effect::Score { .. })),
        "must wait until every drawn question is submitted: {fx1:?}"
    );
    p.handle(&Input::Next);
    let second_sub = if p.current_slide().expect("cur").id == "q1" {
        "sub1"
    } else {
        "sub2"
    };
    let mut fx2 = p.handle(&Input::SelectChoice { choice: "a".into() });
    fx2.extend(p.handle(&click(second_sub)));
    assert!(
        fx2.iter().any(|e| matches!(
            e,
            Effect::Score {
                status: CompletionStatus::Passed,
                ..
            }
        )),
        "must report once every drawn question is submitted: {fx2:?}"
    );
}
