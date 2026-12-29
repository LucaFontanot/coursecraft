#![recursion_limit = "256"]
//! Regression tests for suspend encoding/decoding: `cc4:` round-trips, cross-build quiz-try
//! refunds, `cc2:` trailing-byte rejection, and Freeform selection preservation under limits.

use coursecraft_course::Course;
use coursecraft_logic::{
    Input, Player, SuspendError, decode_suspend, decode_suspend_report, encode_suspend,
    encode_suspend_within,
};
use serde_json::json;

const BUILD_1: &str = "11111111-1111-4111-8111-111111111111";
const BUILD_2: &str = "22222222-2222-4222-8222-222222222222";

fn all_question_kinds_course(build_id: &str) -> Course {
    let json = json!({
        "schema_version": 1,
        "id": "suspend-all-kinds",
        "title": "All Question Kinds",
        "build_id": build_id,
        "variables": [
            { "name": "flag", "value": false },
            { "name": "score_bonus", "value": 0 },
            { "name": "note", "value": "" },
            { "name": "ff_ok", "value": false }
        ],
        "quiz": { "passing_percent": 50, "attempts": 2, "time_limit_s": 300 },
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
            "quiz": { "slide": "res" }
        },
        "player": {
            "show_submit": true,
            "next_requires": { "kind": "videos_watched" }
        },
        "languages": [
            { "tag": "fr", "name": "Français", "texts": {}, "media": {} }
        ],
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [
                {
                    "id": "q_mc", "title": "MC", "duration_ms": 5000,
                    "objects": [
                        { "id": "vid", "kind": { "type": "video", "src": "clip.mp4", "autoplay": true },
                          "frame": { "x": 0, "y": 0, "w": 200, "h": 120 } },
                        { "id": "b1", "kind": { "type": "button", "label": "Tip" },
                          "frame": { "x": 0, "y": 140, "w": 80, "h": 30 },
                          "states": [{ "name": "visited" }] }
                    ],
                    "triggers": [
                        { "when": { "event": "submit" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "b1" },
                          "action": { "action": "set_variable", "variable": "flag", "value": true },
                          "condition": { "object_visited": { "object": "b1", "is": false } } }
                    ],
                    "question": {
                        "kind": "multiple_choice", "prompt": "MC", "points": 10, "time_limit_s": 60,
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B", "correct": false }
                        ]
                    }
                },
                {
                    "id": "q_mr", "title": "MR", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "multiple_response", "prompt": "MR", "points": 10, "time_limit_s": 90,
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B", "correct": true },
                            { "id": "c", "text": "C", "correct": false }
                        ]
                    }
                },
                {
                    "id": "q_tf", "title": "TF", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "true_false", "prompt": "TF", "points": 10,
                        "choices": [
                            { "id": "true", "text": "True", "correct": true },
                            { "id": "false", "text": "False", "correct": false }
                        ]
                    }
                },
                {
                    "id": "q_fi", "title": "FI", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in", "prompt": "FI", "points": 10, "choices": [],
                        "accepted": ["hello"]
                    }
                },
                {
                    "id": "q_num", "title": "NUM", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "numeric", "prompt": "NUM", "points": 10, "choices": [],
                        "numeric_answers": [{ "condition": "equal_to", "value": 42.0 }]
                    }
                },
                {
                    "id": "q_wb", "title": "WB", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "word_bank", "prompt": "WB", "points": 10, "choices": [],
                        "word_bank_text": "The {sky} is {blue}."
                    }
                },
                {
                    "id": "q_seq", "title": "SEQ", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "sequence", "prompt": "SEQ", "points": 10,
                        "choices": [
                            { "id": "c1", "text": "First" },
                            { "id": "c2", "text": "Second" }
                        ]
                    }
                },
                {
                    "id": "q_mat", "title": "MAT", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "matching", "prompt": "MAT", "points": 10, "choices": [],
                        "pairs": [
                            { "id": "p1", "left": "One", "right": "1" },
                            { "id": "p2", "left": "Two", "right": "2" }
                        ]
                    }
                },
                {
                    "id": "q_hs", "title": "HS", "duration_ms": 5000,
                    "objects": [
                        { "id": "pic", "kind": { "type": "image", "src": "map.png", "alt": "Map" },
                          "frame": { "x": 100, "y": 100, "w": 400, "h": 300 } }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "hotspot", "prompt": "HS", "points": 10, "choices": [],
                        "hotspot_image": "pic",
                        "regions": [{ "id": "r1", "shape": "rect", "x": 150, "y": 150, "w": 100, "h": 100, "correct": true }]
                    }
                },
                {
                    "id": "q_dd", "title": "DD", "duration_ms": 5000,
                    "objects": [
                        { "id": "d1", "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233" },
                          "frame": { "x": 10, "y": 10, "w": 60, "h": 40 } },
                        { "id": "t1", "kind": { "type": "shape", "shape": "rectangle", "fill": "#445566" },
                          "frame": { "x": 200, "y": 10, "w": 100, "h": 60 } }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop", "prompt": "DD", "points": 10, "choices": [],
                        "drag_items": [{ "item": "d1", "target": "t1" }],
                        "drop_targets": ["t1"]
                    }
                },
                {
                    "id": "q_lik", "title": "LIK", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "likert", "prompt": "LIK", "practice": true,
                        "choices": [
                            { "id": "l1", "text": "Low" },
                            { "id": "l2", "text": "High" }
                        ]
                    }
                },
                {
                    "id": "q_sa", "title": "SA", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": { "kind": "short_answer", "prompt": "SA", "practice": true, "choices": [] }
                },
                {
                    "id": "q_es", "title": "ES", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": { "kind": "essay", "prompt": "ES", "practice": true, "choices": [] }
                },
                {
                    "id": "q_ff", "title": "FF", "duration_ms": 5000,
                    "objects": [
                        { "id": "ff_pick", "kind": { "type": "button", "label": "Pick" },
                          "frame": { "x": 10, "y": 10, "w": 100, "h": 40 },
                          "states": [{ "name": "selected" }] }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "freeform", "prompt": "FF", "points": 10, "choices": [],
                        "correct_when": { "object_state": { "object": "ff_pick", "state": "selected", "is": true } },
                        "object_feedback": [{ "object": "ff_pick", "layer": "fb_pick" }]
                    },
                    "layers": [{ "id": "fb_pick", "name": "Picked" }]
                },
                {
                    "id": "draw_slot", "title": "Draw", "duration_ms": 5000,
                    "draw": { "bank": "bk1", "count": 2 }
                },
                {
                    "id": "res", "title": "Results", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                }
            ]
        }],
        "banks": [{
            "id": "bk1", "title": "Bank 1",
            "slides": [
                {
                    "id": "b_q1", "title": "BQ1", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "multiple_choice", "prompt": "BQ1", "points": 10,
                        "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]
                    }
                },
                {
                    "id": "b_q2", "title": "BQ2", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "true_false", "prompt": "BQ2", "points": 10,
                        "choices": [{ "id": "true", "text": "T", "correct": true }, { "id": "false", "text": "F" }]
                    }
                },
                {
                    "id": "b_q3", "title": "BQ3", "duration_ms": 5000,
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in", "prompt": "BQ3", "points": 10, "choices": [],
                        "accepted": ["yes"]
                    }
                }
            ]
        }]
    });
    Course::from_json(&json.to_string()).expect("valid course")
}

#[test]
fn cc4_round_trips_all_question_kinds_draws_clocks_tries_visited_language_and_held() {
    let course = all_question_kinds_course(BUILD_1);
    let mut p = Player::with_draw_seed(&course, 42).expect("player");
    p.handle(&Input::Start);
    let mut fr_course = course.clone();
    fr_course.language = Some("fr".into());
    fr_course.shown = Some(coursecraft_course::ShownLanguage {
        tag: "fr".into(),
        slides: "fr".into(),
        captions: "fr".into(),
    });
    fr_course.languages.clear();
    let _ = p.change_language(&fr_course);
    p.handle(&Input::Click {
        object: "b1".into(),
    });
    p.handle(&Input::MediaEnded {
        object: "vid".into(),
        since_ms: Some(5000),
        duration_ms: Some(5000),
    });
    p.handle(&Input::Tick { ms: 10_000 });
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);

    p.handle(&Input::Jump {
        slide: "q_mr".into(),
    });
    p.handle(&Input::Tick { ms: 5_000 });
    let open_clock_encoded = encode_suspend(&course, p.state());
    assert!(open_clock_encoded.starts_with("cc4:"));
    let open_clock_decoded =
        decode_suspend(&course, &open_clock_encoded).expect("decode open clock");
    assert_eq!(
        open_clock_decoded.question_clocks.get("q_mr"),
        p.state().question_clocks.get("q_mr"),
    );

    let answers: Vec<(&str, Vec<Input>)> = vec![
        (
            "q_mr",
            vec![
                Input::SelectChoice { choice: "a".into() },
                Input::SelectChoice { choice: "b".into() },
                Input::Submit,
            ],
        ),
        (
            "q_tf",
            vec![
                Input::SelectChoice {
                    choice: "true".into(),
                },
                Input::Submit,
            ],
        ),
        (
            "q_fi",
            vec![
                Input::TextEntered {
                    text: "hello".into(),
                },
                Input::Submit,
            ],
        ),
        (
            "q_num",
            vec![Input::TextEntered { text: "42".into() }, Input::Submit],
        ),
        (
            "q_wb",
            vec![
                Input::WordBankPlaced {
                    blank: 0,
                    word: Some(0),
                },
                Input::WordBankPlaced {
                    blank: 1,
                    word: Some(1),
                },
                Input::Submit,
            ],
        ),
        ("q_seq", vec![Input::Submit]),
        (
            "q_mat",
            vec![
                Input::MatchSelected {
                    left: "p1".into(),
                    right: Some("p1".into()),
                },
                Input::MatchSelected {
                    left: "p2".into(),
                    right: Some("p2".into()),
                },
                Input::Submit,
            ],
        ),
        (
            "q_hs",
            vec![Input::HotspotClicked { x: 200.0, y: 200.0 }, Input::Submit],
        ),
        (
            "q_dd",
            vec![
                Input::DragDropped {
                    item: "d1".into(),
                    target: Some("t1".into()),
                    x: 220.0,
                    y: 25.0,
                },
                Input::Submit,
            ],
        ),
        (
            "q_lik",
            vec![
                Input::SelectChoice {
                    choice: "l2".into(),
                },
                Input::Submit,
            ],
        ),
        (
            "q_sa",
            vec![
                Input::TextEntered {
                    text: "short".into(),
                },
                Input::Submit,
            ],
        ),
        (
            "q_es",
            vec![
                Input::TextEntered {
                    text: "long essay text".into(),
                },
                Input::Submit,
            ],
        ),
        (
            "q_ff",
            vec![
                Input::Click {
                    object: "ff_pick".into(),
                },
                Input::Submit,
            ],
        ),
    ];
    for (slide, inputs) in answers {
        p.handle(&Input::Jump {
            slide: slide.into(),
        });
        for input in inputs {
            p.handle(&input);
        }
    }
    p.handle(&Input::Jump {
        slide: "res".into(),
    });
    assert!(p.state().held_quiz.is_some());

    let encoded = encode_suspend(&course, p.state());
    assert!(encoded.starts_with("cc4:"));
    assert!(encoded.len() < 4096);

    let (decoded, report) = decode_suspend_report(&course, &encoded).expect("decode cc4");
    assert!(report.is_none());
    assert_eq!(decoded.draw_seed, 42);
    assert_eq!(decoded.answers, p.state().answers);
    assert_eq!(decoded.variables, p.state().variables);
    assert_eq!(decoded.visited, p.state().visited);
    assert_eq!(decoded.videos_watched, p.state().videos_watched);
    assert_eq!(decoded.held_quiz, p.state().held_quiz);
    assert_eq!(decoded.visited_objects, p.state().visited_objects);
    assert_eq!(decoded.language.as_deref(), Some("fr"));
    assert_eq!(decoded.quiz_tries, p.state().quiz_tries);
    assert_eq!(decoded.quiz_clocks, p.state().quiz_clocks);
    assert!(decoded.question_clocks.is_empty());

    for cut in 0..encoded.len() {
        assert!(decode_suspend(&course, &encoded[..cut]).is_err());
    }
}

#[test]
fn republishing_changed_question_refunds_only_affected_quiz_try_and_same_build_never_refunds() {
    let make_single = |build_id: &str, attempts: u32, correct_a: bool| {
        let json = json!({
            "schema_version": 1,
            "id": "republish-single-quiz",
            "title": "Single Quiz",
            "build_id": build_id,
            "quiz": { "passing_percent": 80, "attempts": attempts },
            "player": { "show_submit": true },
            "scenes": [{
                "id": "sc1", "title": "S",
                "slides": [
                    {
                        "id": "q1", "title": "Q1", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Pick right", "points": 10, "attempts": 1,
                            "choices": [
                                { "id": "a", "text": "A", "correct": correct_a },
                                { "id": "b", "text": "B", "correct": !correct_a }
                            ]
                        }
                    },
                    {
                        "id": "res", "title": "Results", "duration_ms": 5000,
                        "objects": [{ "id": "retry", "kind": { "type": "button", "label": "Retry" },
                                      "frame": { "x": 0, "y": 0, "w": 100, "h": 40 } }],
                        "triggers": [
                            { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                            { "when": { "event": "click", "object": "retry" }, "action": { "action": "retry_quiz" } }
                        ]
                    }
                ]
            }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };

    // 1-attempt quiz: learner fails on build 1, author fixes q1 on build 2 -> try refunded.
    let build1 = make_single(BUILD_1, 1, false);
    let mut p1 = Player::new(&build1).expect("p1");
    p1.handle(&Input::Start);
    p1.handle(&Input::SelectChoice { choice: "a".into() });
    p1.handle(&Input::Submit);
    p1.handle(&Input::Next);
    let saved = encode_suspend(&build1, p1.state());
    assert!(saved.starts_with("cc4:"));

    // Reopening the same build never gives a try back.
    let (same, report) = decode_suspend_report(&build1, &saved).expect("same build");
    assert!(report.is_none());
    assert_eq!(
        same.quiz_tries.get("").map(|t| (t.used, t.taken)),
        Some((1, true))
    );
    let mut p_same = Player::resume(&build1, same).expect("resume same");
    p_same.handle(&Input::Start);
    assert!(p_same.no_quiz_attempts_left());

    // Republished build with fixed q1 refunds the 1 try and moves off `res` to `q1`.
    let build2 = make_single(BUILD_2, 1, true);
    let (imported, report) = decode_suspend_report(&build2, &saved).expect("import");
    let report = report.expect("import report");
    assert_eq!(report.answers_dropped, 1);
    assert!(report.moved_current);
    assert!(imported.quiz_tries.is_empty());

    let mut p2 = Player::resume(&build2, imported).expect("resume build2");
    p2.handle(&Input::Start);
    assert_eq!(p2.current_slide().map(|s| s.id.as_str()), Some("q1"));
    p2.handle(&Input::SelectChoice { choice: "a".into() });
    p2.handle(&Input::Submit);
    assert!(p2.state().answers.get("q1").is_some_and(|a| a.correct));
    p2.handle(&Input::Next);
    assert_eq!(
        p2.state().quiz_tries.get("").map(|t| (t.used, t.taken)),
        Some((1, true))
    );
    assert!(p2.no_quiz_attempts_left());

    // 2-attempt quiz: learner uses both tries (2/2), author fixes q1 -> gets back exactly 1 try (1/2).
    let two_b1 = make_single(BUILD_1, 2, false);
    let mut pt = Player::new(&two_b1).expect("pt");
    pt.handle(&Input::Start);
    pt.handle(&Input::SelectChoice { choice: "a".into() });
    pt.handle(&Input::Submit);
    pt.handle(&Input::Next);
    pt.handle(&Input::Click {
        object: "retry".into(),
    });
    // Before submitting attempt 2, `taken` is false: dropping q1 must NOT refund attempt 1!
    pt.handle(&Input::SelectChoice { choice: "a".into() });
    pt.handle(&Input::Submit);
    let mid_attempt = encode_suspend(&two_b1, pt.state());
    let two_b2 = make_single(BUILD_2, 2, true);
    let (mid_imported, _) = decode_suspend_report(&two_b2, &mid_attempt).expect("mid import");
    assert_eq!(
        mid_imported.quiz_tries.get("").map(|t| (t.used, t.taken)),
        Some((1, false)),
        "in-progress attempt must not refund an earlier finished try"
    );
    // Finish attempt 2 -> used=2, taken=true -> republishing refunds exactly 1 try -> used=1, taken=false.
    pt.handle(&Input::Next);
    let used_two = encode_suspend(&two_b1, pt.state());
    let (two_imported, _) = decode_suspend_report(&two_b2, &used_two).expect("used two import");
    assert_eq!(
        two_imported.quiz_tries.get("").map(|t| (t.used, t.taken)),
        Some((1, false)),
        "republishing refunds exactly the 1 try used by the dropped answer"
    );

    // Multi-quiz course: fixing a question in quiz1 refunds quiz1 only; quiz2 keeps its count.
    let make_multi = |build_id: &str, q1_correct_a: bool| {
        let json = json!({
            "schema_version": 1,
            "id": "republish-multi-quiz",
            "title": "Two Quizzes",
            "build_id": build_id,
            "player": { "show_submit": true },
            "quizzes": [
                { "id": "quiz1", "title": "Q1", "slide": "r1", "questions": ["q1"], "settings": { "passing_percent": 80, "attempts": 1 } },
                { "id": "quiz2", "title": "Q2", "slide": "r2", "questions": ["q2"], "settings": { "passing_percent": 80, "attempts": 1 } }
            ],
            "scenes": [{
                "id": "sc1", "title": "S",
                "slides": [
                    {
                        "id": "q1", "title": "Q1", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Q1", "points": 10, "attempts": 1,
                            "choices": [
                                { "id": "a", "text": "A", "correct": q1_correct_a },
                                { "id": "b", "text": "B", "correct": !q1_correct_a }
                            ]
                        }
                    },
                    {
                        "id": "r1", "title": "R1", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                    },
                    {
                        "id": "q2", "title": "Q2", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Q2", "points": 10, "attempts": 1,
                            "choices": [
                                { "id": "a", "text": "A", "correct": true },
                                { "id": "b", "text": "B", "correct": false }
                            ]
                        }
                    },
                    {
                        "id": "r2", "title": "R2", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                    }
                ]
            }]
        });
        Course::from_json(&json.to_string()).expect("multi quiz course")
    };
    let m1 = make_multi(BUILD_1, false);
    let mut pm = Player::new(&m1).expect("pm");
    pm.handle(&Input::Start);
    pm.handle(&Input::SelectChoice { choice: "a".into() });
    pm.handle(&Input::Submit);
    pm.handle(&Input::Next); // r1
    pm.handle(&Input::Next); // q2
    pm.handle(&Input::SelectChoice { choice: "b".into() });
    pm.handle(&Input::Submit);
    pm.handle(&Input::Next); // r2
    let saved_multi = encode_suspend(&m1, pm.state());

    let m2 = make_multi(BUILD_2, true);
    let (imp_multi, rep_multi) = decode_suspend_report(&m2, &saved_multi).expect("import multi");
    assert_eq!(rep_multi.expect("report").answers_dropped, 1);
    assert!(!imp_multi.quiz_tries.contains_key("quiz1"));
    assert_eq!(
        imp_multi.quiz_tries.get("quiz2").map(|t| (t.used, t.taken)),
        Some((1, true)),
        "untouched quiz2 must keep its attempt count"
    );
}

#[test]
fn cc2_trailing_zero_bytes_rejected_as_trailing_bytes() {
    let json = json!({
        "schema_version": 1,
        "id": "cc2-trailing",
        "title": "Trailing",
        "build_id": BUILD_1,
        "tracking": { "slides_viewed": { "mode": "all" } },
        "scenes": [{
            "id": "sc1", "title": "S",
            "slides": [
                { "id": "s1", "title": "One", "duration_ms": 1000 },
                { "id": "s2", "title": "Two", "duration_ms": 1000 }
            ]
        }]
    });
    let course = Course::from_json(&json.to_string()).expect("course");
    let mut p = Player::new(&course).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Next);
    let valid_cc2 = encode_suspend(&course, p.state());
    assert!(valid_cc2.starts_with("cc2:"));

    let mut corrupted = decode_b64url(valid_cc2.strip_prefix("cc2:").expect("prefix"));
    corrupted.extend_from_slice(&[0x00, 0x00, 0x00]);
    let bad_cc2 = format!("cc2:{}", encode_b64url(&corrupted));

    assert_eq!(
        decode_suspend(&course, &bad_cc2).err(),
        Some(SuspendError::TrailingBytes)
    );
}

#[test]
fn encode_suspend_within_keeps_freeform_answer_selection() {
    let mut slides = vec![json!({
        "id": "q_ff", "title": "Freeform", "duration_ms": 5000,
        "objects": [
            { "id": "opt_a", "kind": { "type": "button", "label": "A" },
              "frame": { "x": 10, "y": 10, "w": 80, "h": 30 },
              "states": [{ "name": "selected" }] },
            { "id": "opt_b", "kind": { "type": "button", "label": "B" },
              "frame": { "x": 100, "y": 10, "w": 80, "h": 30 },
              "states": [{ "name": "selected" }] }
        ],
        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
        "question": {
            "kind": "freeform", "prompt": "Pick A", "points": 10, "attempts": 1, "choices": [],
            "correct_when": { "object_state": { "object": "opt_a", "state": "selected", "is": true } },
            "object_feedback": [
                { "object": "opt_a", "layer": "fb_a" },
                { "object": "opt_b", "layer": "fb_b" }
            ]
        },
        "layers": [
            { "id": "fb_a", "name": "Picked A" },
            { "id": "fb_b", "name": "Picked B" }
        ]
    })];
    for i in 0..220 {
        let objs: Vec<_> = (0..12)
            .map(|j| {
                json!({
                    "id": format!("o{j}"),
                    "kind": { "type": "button", "label": "B" },
                    "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
                    "states": [{ "name": "visited" }]
                })
            })
            .collect();
        slides.push(json!({
            "id": format!("s{i}"), "title": format!("S{i}"), "duration_ms": 1000,
            "objects": objs
        }));
    }
    let course = Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "freeform-limit",
            "title": "Freeform Limit",
            "build_id": BUILD_1,
            "player": { "show_submit": true },
            "scenes": [{ "id": "sc1", "title": "S", "slides": slides }]
        })
        .to_string(),
    )
    .expect("course");

    let mut p = Player::new(&course).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Click {
        object: "opt_b".into(),
    });
    p.handle(&Input::Submit);
    let mut st = p.state().clone();
    for i in 0..220 {
        let sid = format!("s{i}");
        st.visited.insert(sid.clone());
        let map = st.object_states.entry(sid).or_default();
        for j in 0..12 {
            map.insert(format!("o{j}"), "visited".into());
        }
    }
    assert!(encode_suspend(&course, &st).len() > 4096);

    let (short, shortened) =
        encode_suspend_within(&course, &st, 4096).expect("fits when shortened");
    assert!(shortened);
    assert!(short.len() <= 4096);

    let decoded = decode_suspend(&course, &short).expect("decode shortened");
    let mut resumed = Player::resume(&course, decoded).expect("resume");
    resumed.handle(&Input::Start);
    assert_eq!(resumed.object_state("opt_b"), Some("selected"));
}

#[test]
fn cc4_rejects_corrupt_and_oversized_inputs() {
    let course = all_question_kinds_course(BUILD_1);
    for bad in [
        "",
        "cc1z:AAAA",
        "cc5:AAAA",
        "cc4:",
        "cc4:A",
        "cc4:!!!!",
        "cc4:AAAA",
        "cc4:________________________________________________",
    ] {
        assert!(decode_suspend(&course, bad).is_err(), "{bad}");
    }
    let mut raw = vec![0u8; 16];
    raw.extend_from_slice(&[0xff; 20]);
    let huge = format!("cc4:{}", encode_b64url(&raw));
    assert!(decode_suspend(&course, &huge).is_err());

    let p = Player::with_draw_seed(&course, 0).expect("p");
    let base = encode_suspend(&course, p.state());
    let mut bytes = decode_b64url(
        base.strip_prefix("cc3:")
            .or_else(|| base.strip_prefix("cc4:"))
            .expect("prefix"),
    );
    bytes.extend_from_slice(&[0, 0, 2, 0xff, 0xfe, 0, 0]);
    let bad_lang = format!("cc4:{}", encode_b64url(&bytes));
    assert!(decode_suspend(&course, &bad_lang).is_err());
}

fn decode_b64url(s: &str) -> Vec<u8> {
    let val = |b: u8| match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'-' => 62,
        b'_' => 63,
        _ => panic!("bad b64"),
    };
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let (chunks, rem) = bytes.as_chunks::<4>();
    for &[a, b, c, d] in chunks {
        let (a, b, c, d) = (val(a), val(b), val(c), val(d));
        out.push((a << 2) | (b >> 4));
        out.push(((b & 0xf) << 4) | (c >> 2));
        out.push(((c & 0x3) << 6) | d);
    }
    if rem.len() == 2 {
        let (a, b) = (val(rem[0]), val(rem[1]));
        out.push((a << 2) | (b >> 4));
    } else if rem.len() == 3 {
        let (a, b, c) = (val(rem[0]), val(rem[1]), val(rem[2]));
        out.push((a << 2) | (b >> 4));
        out.push(((b & 0xf) << 4) | (c >> 2));
    }
    out
}

fn encode_b64url(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let (chunks, rem) = bytes.as_chunks::<3>();
    for &[b0, b1, b2] in chunks {
        out.push(T[(b0 >> 2) as usize] as char);
        out.push(T[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        out.push(T[(((b1 & 0xf) << 2) | (b2 >> 6)) as usize] as char);
        out.push(T[(b2 & 0x3f) as usize] as char);
    }
    if rem.len() == 1 {
        let b0 = rem[0];
        out.push(T[(b0 >> 2) as usize] as char);
        out.push(T[((b0 & 3) << 4) as usize] as char);
    } else if rem.len() == 2 {
        let (b0, b1) = (rem[0], rem[1]);
        out.push(T[(b0 >> 2) as usize] as char);
        out.push(T[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        out.push(T[((b1 & 0xf) << 2) as usize] as char);
    }
    out
}
