use coursecraft_course::{CompletionStatus, Course};
use coursecraft_logic::{Effect, Input, Player, decode_suspend, encode_suspend};

fn mc_question(id: &str, uid: &str, points: u32, practice: bool) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "uid": uid,
        "title": id,
        "objects": [{
            "id": "submit_btn",
            "kind": { "type": "button", "label": "Submit" },
            "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
        }],
        "triggers": [{
            "when": { "event": "click", "object": "submit_btn" },
            "action": { "action": "submit_question" }
        }],
        "question": {
            "kind": "multiple_choice",
            "prompt": format!("Prompt {id}"),
            "points": points,
            "practice": practice,
            "attempts": 1,
            "choices": [
                { "id": "a", "text": "Right", "correct": true },
                { "id": "b", "text": "Wrong", "correct": false }
            ]
        }
    })
}

fn end_slide() -> serde_json::Value {
    serde_json::json!({
        "id": "end",
        "uid": "00000000-0000-4000-8000-0000000000f2",
        "title": "End",
        "objects": []
    })
}

fn results_slide() -> serde_json::Value {
    serde_json::json!({
        "id": "results",
        "uid": "00000000-0000-4000-8000-0000000000f1",
        "title": "Results",
        "objects": [],
        "triggers": [{
            "when": { "event": "timeline_starts" },
            "action": { "action": "submit_results" }
        }]
    })
}

fn answer_mc(p: &mut Player<'_>, choice: &str) {
    p.handle(&Input::SelectChoice {
        choice: choice.into(),
    });
    p.handle(&Input::Click {
        object: "submit_btn".into(),
    });
}

fn guarded_course(slide0: serde_json::Value, player_json: serde_json::Value) -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f9-vg-course",
        "title": "Video Guard Course",
        "player": player_json,
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                slide0,
                { "id": "s2", "title": "After", "duration_ms": 5000, "objects": [] }
            ]
        }]
    });
    Course::from_json(&json.to_string()).expect("course")
}

fn base_video_obj() -> serde_json::Value {
    serde_json::json!({
        "id": "v1",
        "timing": { "start_ms": 0, "end_ms": 4000 },
        "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
        "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
    })
}

// ---------------------------------------------------------------------------
// Finding 1: mode: "all" stuck after republish drops held_quiz with locked answers
// ---------------------------------------------------------------------------

#[test]
fn m112_f9_1_reordered_questions_report_once_when_all_locked() {
    let mk_course = |build: &str, slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-reordered",
            "build_id": build,
            "title": "All Reordered",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c1 = mk_course(
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        serde_json::json!([q1, q2, end_slide()]),
    );
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a"); // 100%, held_quiz = Some(Passed), both locked (attempts: 1)
    let saved = encode_suspend(&c1, p.state());

    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c2 = mk_course(
        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        serde_json::json!([q2, q1, end_slide()]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(decoded.held_quiz.is_none());
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    let fx = p2.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert_eq!(
        fx.iter()
            .filter(|e| matches!(
                e,
                Effect::Completion {
                    status: CompletionStatus::Passed
                }
            ))
            .count(),
        1,
        "expected one Completion(Passed): {fx:?}"
    );
    assert_eq!(
        fx.iter()
            .filter(|e| matches!(
                e,
                Effect::Score {
                    status: CompletionStatus::Passed,
                    percent: 100,
                    ..
                }
            ))
            .count(),
        1,
        "expected one Score(Passed, 100): {fx:?}"
    );
    // Going back and returning must not report a second time.
    let fx2 = p2.handle(&Input::Previous);
    let fx3 = p2.handle(&Input::Next);
    assert!(
        !fx2.iter()
            .chain(fx3.iter())
            .any(|e| matches!(e, Effect::Score { .. } | Effect::Completion { .. })),
        "must only report once: {fx2:?} {fx3:?}"
    );
}

#[test]
fn m112_f9_1_deleted_question_reports_once_when_remaining_locked() {
    let mk_course = |build: &str, slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-deleted",
            "build_id": build,
            "title": "All Deleted",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c1 = mk_course(
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        serde_json::json!([q1, q2, end_slide()]),
    );
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a");
    let saved = encode_suspend(&c1, p.state());

    // Delete q2; q1 remains locked.
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let c2 = mk_course(
        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        serde_json::json!([q1, end_slide()]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(decoded.held_quiz.is_none());
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    let fx = p2.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "deleted question with remaining locked must report Passed: {fx:?}"
    );
}

#[test]
fn m112_f9_1_question_target_reports_once_when_locked() {
    let mk_course = |build: &str, slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-qtarget",
            "build_id": build,
            "title": "All QTarget",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": { "slide": "q2" }
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c1 = mk_course(
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        serde_json::json!([q1, q2, end_slide()]),
    );
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a");
    let saved = encode_suspend(&c1, p.state());

    // Reorder so held_quiz is dropped while q2 stays locked.
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c2 = mk_course(
        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        serde_json::json!([q2, q1, end_slide()]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(decoded.held_quiz.is_none());
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    let fx = p2.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "question target with locked answer must report Passed: {fx:?}"
    );
}

#[test]
fn m112_f9_1_draw_target_reports_once_when_all_drawn_graded_locked() {
    let mk_course = |build: &str, bank_slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-draw",
            "build_id": build,
            "title": "All Draw",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": { "slide": "draw1" }
            },
            "banks": [{
                "id": "b1",
                "title": "Bank",
                "slides": bank_slides
            }],
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [
                    {
                        "id": "draw1",
                        "title": "Draw",
                        "objects": [],
                        "draw": { "bank": "b1", "count": 2 }
                    },
                    end_slide()
                ]
            }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000101", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000102", 10, false);
    let c1 = mk_course(
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        serde_json::json!([q1, q2]),
    );
    let mut p = Player::with_draw_seed(&c1, 7).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a");
    let saved = encode_suspend(&c1, p.state());

    // Reorder the bank (both still drawn with count: 2) -> held_quiz dropped, both answers locked.
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000101", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000102", 10, false);
    let c2 = mk_course(
        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        serde_json::json!([q2, q1]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(decoded.held_quiz.is_none());
    assert_eq!(decoded.answers.len(), 2);
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    let fx = p2.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "draw target with all drawn graded questions locked must report Passed: {fx:?}"
    );
}

#[test]
fn m112_f9_1_nothing_reported_while_one_graded_question_is_open() {
    let mk_course = |build: &str, slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-open",
            "build_id": build,
            "title": "All Open",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c1 = mk_course(
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        serde_json::json!([q1, q2, end_slide()]),
    );
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a");
    let saved = encode_suspend(&c1, p.state());

    // Add a new unanswered graded question q3.
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let q3 = mc_question("q3", "00000000-0000-4000-8000-000000000003", 10, false);
    let c2 = mk_course(
        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        serde_json::json!([q1, q2, q3, end_slide()]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(decoded.held_quiz.is_none());
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    let fx1 = p2.handle(&Input::GoTo { slide: "q3".into() });
    let fx2 = p2.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert!(
        !fx1.iter()
            .chain(fx2.iter())
            .any(|e| matches!(e, Effect::Score { .. } | Effect::Completion { .. })),
        "must not report while q3 is still open: {fx1:?} {fx2:?}"
    );
}

#[test]
fn m112_f9_1_submit_results_slide_still_owns_submission() {
    let mk_course = |build: &str, slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-results-owns",
            "build_id": build,
            "title": "All Results Owns",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": { "slide": "results" }
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c1 = mk_course(
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        serde_json::json!([q1, q2, end_slide(), results_slide()]),
    );
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a");
    // Visit results then leave it so `results` is visited in `c1` without being the resume slide.
    p.handle(&Input::GoTo {
        slide: "results".into(),
    });
    p.handle(&Input::GoTo { slide: "q1".into() });
    let saved = encode_suspend(&c1, p.state());

    // Reorder so held_quiz is dropped (and save was not on results).
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let c2 = mk_course(
        "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        serde_json::json!([q2, q1, end_slide(), results_slide()]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(decoded.held_quiz.is_none());
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    // Visiting end satisfies slides_viewed if results were visited, NOT submit_results.
    let fx = p2.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::Score { .. } | Effect::Completion { .. })),
        "results slide with submit_results must still own submission: {fx:?}"
    );
    // Entering results runs submit_results and reports Passed.
    let fx2 = p2.handle(&Input::GoTo {
        slide: "results".into(),
    });
    assert!(
        fx2.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "entering results slide must report Passed: {fx2:?}"
    );
}

// ---------------------------------------------------------------------------
// Finding 2: first_clickable_ms recorded on state change, cleared on hide/disable/reset
// ---------------------------------------------------------------------------

#[test]
fn m112_f9_2_first_clickable_ms_recorded_when_video_enabled_and_cleared() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "revisit": "reset",
            "objects": [{
                "id": "v1",
                "initial_state": "disabled",
                "states": [{ "name": "disabled" }],
                "timing": { "start_ms": 0, "end_ms": 6000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }],
            "triggers": [
                {
                    "when": { "event": "timeline_reaches", "ms": 100 },
                    "action": { "action": "change_state", "object": "v1", "state": "disabled" }
                },
                {
                    "when": { "event": "timeline_reaches", "ms": 2000 },
                    "action": { "action": "change_state", "object": "v1", "state": "normal" }
                }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 2000 });
    assert_eq!(
        p.state()
            .video_watch_progress
            .get("s1")
            .and_then(|m| m.get("v1"))
            .and_then(|e| e.first_clickable_ms),
        Some(2000)
    );
    p.handle(&Input::Click {
        object: "v1".into(),
    }); // 0 ms after becoming clickable
    for step in 1..=8 {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: f64::from(step * 500),
            duration_ms: Some(20_000),
            since_ms: Some(500),
        });
        p.handle(&Input::Tick { ms: 500 });
    }
    assert!(
        p.can_next(),
        "watching from first_clickable_ms to window end must unlock Next"
    );

    // Leaving and revisiting a `reset` slide clears first_clickable_ms.
    p.handle(&Input::Next);
    p.handle(&Input::Previous);
    assert_eq!(
        p.state()
            .video_watch_progress
            .get("s1")
            .and_then(|m| m.get("v1"))
            .and_then(|e| e.first_clickable_ms),
        None
    );
}

#[test]
fn m112_f9_2_first_clickable_ms_cleared_when_disabled_again() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "initial_state": "disabled",
                "states": [{ "name": "disabled" }],
                "timing": { "start_ms": 0, "end_ms": 8000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }],
            "triggers": [
                {
                    "when": { "event": "timeline_reaches", "ms": 2000 },
                    "action": { "action": "change_state", "object": "v1", "state": "normal" }
                },
                {
                    "when": { "event": "timeline_reaches", "ms": 3000 },
                    "action": { "action": "change_state", "object": "v1", "state": "disabled" }
                },
                {
                    "when": { "event": "timeline_reaches", "ms": 5000 },
                    "action": { "action": "change_state", "object": "v1", "state": "normal" }
                }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 2000 });
    assert_eq!(
        p.state().video_watch_progress["s1"]["v1"].first_clickable_ms,
        Some(2000)
    );
    p.handle(&Input::Tick { ms: 1000 });
    assert_eq!(
        p.state().video_watch_progress["s1"]["v1"].first_clickable_ms,
        None
    );
    p.handle(&Input::Tick { ms: 2000 });
    assert_eq!(
        p.state().video_watch_progress["s1"]["v1"].first_clickable_ms,
        Some(5000)
    );
}

// ---------------------------------------------------------------------------
// Finding 3: upper allow_seek:auto + pause_base_timeline layer traps L1 video
// ---------------------------------------------------------------------------

#[test]
fn m112_f9_3_upper_auto_pause_layer_traps_seekable_layer_video() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Layers",
            "duration_ms": 10000,
            "objects": [],
            "layers": [
                {
                    "id": "l1",
                    "name": "L1",
                    "duration_ms": 10000,
                    "allow_seek": "yes",
                    "hide_other_layers": false,
                    "objects": [base_video_obj()]
                },
                {
                    "id": "l2",
                    "name": "L2",
                    "duration_ms": 10000,
                    "allow_seek": "auto",
                    "pause_base_timeline": true,
                    "hide_other_layers": false,
                    "objects": []
                }
            ],
            "triggers": [
                { "when": { "event": "timeline_starts" }, "action": { "action": "show_layer", "layer": "l1" } },
                { "when": { "event": "timeline_starts" }, "action": { "action": "show_layer", "layer": "l2" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::PlayerSeek { ms: 0 }); // seeks l2, NOT l1
    assert_eq!(p.state().layer_clocks.get("l1").map(|c| c.ms), Some(5000));
    assert!(p.can_next());
}

// ---------------------------------------------------------------------------
// Finding 4: frozen base, unshown layer timeline, at_ms > duration, TimelineStarts
// ---------------------------------------------------------------------------

#[test]
fn m112_f9_4a_pause_base_layer_closed_by_base_timeline_opens_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Frozen Base",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [{
                "id": "l1",
                "name": "L1",
                "duration_ms": 5000,
                "pause_base_timeline": true,
                "allow_seek": "no",
                "objects": []
            }],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } },
                { "when": { "event": "timeline_reaches", "ms": 8000 }, "action": { "action": "hide_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Tick { ms: 10000 });
    assert_eq!(p.state().base.ms, 5000);
    assert!(p.can_next());
}

#[test]
fn m112_f9_4a_pause_base_layer_with_future_base_button_opens_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Frozen Base Button",
            "duration_ms": 10000,
            "objects": [
                base_video_obj(),
                {
                    "id": "late_close",
                    "timing": { "start_ms": 6000, "end_ms": 10000 },
                    "kind": { "type": "button", "label": "Close" },
                    "frame": { "x": 0.0, "y": 200.0, "w": 80.0, "h": 30.0 }
                }
            ],
            "layers": [{
                "id": "l1",
                "name": "L1",
                "duration_ms": 5000,
                "pause_base_timeline": true,
                "allow_seek": "no",
                "objects": []
            }],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } },
                { "when": { "event": "click", "object": "late_close" }, "action": { "action": "hide_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next());
}

#[test]
fn m112_f9_4b_unshown_layer_timeline_trigger_opens_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Unshown Layer Trigger",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [
                { "id": "l1", "name": "L1", "duration_ms": 10000, "allow_seek": "no", "objects": [] },
                { "id": "l2", "name": "L2", "duration_ms": 10000, "allow_seek": "auto", "objects": [] }
            ],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } },
                { "when": { "event": "timeline_reaches", "ms": 1000, "layer": "l2" }, "action": { "action": "hide_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next());
}

#[test]
fn m112_f9_4c_timeline_reaches_past_duration_opens_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Past Duration",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [{
                "id": "l1",
                "name": "L1",
                "duration_ms": 3000,
                "allow_seek": "no",
                "objects": [],
                "triggers": [{
                    "when": { "event": "timeline_reaches", "ms": 5000, "layer": "l1" },
                    "action": { "action": "hide_layer", "layer": "l1" }
                }]
            }],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Tick { ms: 3000 });
    assert!(p.can_next());
}

#[test]
fn m112_f9_4d_timeline_starts_close_trigger_opens_next() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f9-tl-starts",
        "title": "TL Starts",
        "variables": [{ "name": "ready", "value": false }],
        "player": { "seekbar": "free", "next_requires": { "kind": "videos_watched" } },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 10000,
                    "objects": [base_video_obj()],
                    "layers": [{
                        "id": "l1",
                        "name": "L1",
                        "duration_ms": 10000,
                        "allow_seek": "yes",
                        "objects": [],
                        "triggers": [
                            {
                                "when": { "event": "timeline_reaches", "ms": 500, "layer": "l1" },
                                "action": { "action": "set_variable", "variable": "ready", "op": "assign", "value": true }
                            },
                            {
                                "when": { "event": "timeline_starts", "layer": "l1" },
                                "condition": { "compare": { "variable": "ready", "op": "eq", "value": true } },
                                "action": { "action": "hide_layer", "layer": "l1" }
                            }
                        ]
                    }],
                    "triggers": [
                        { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } }
                    ]
                },
                { "id": "s2", "title": "After", "duration_ms": 5000, "objects": [] }
            ]
        }]
    });
    let c = Course::from_json(&json.to_string()).expect("course");
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Tick { ms: 500 });
    assert!(p.can_next());
}

// ---------------------------------------------------------------------------
// Finding 5: ShowLayer already visible, ClickOutside hidden, KeyPressed/DroppedOn
// ---------------------------------------------------------------------------

#[test]
fn m112_f9_5a_show_already_visible_layer_is_noop_opens_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Already Visible",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [
                {
                    "id": "l2",
                    "name": "L2",
                    "duration_ms": 10000,
                    "allow_seek": "auto",
                    "hide_other_layers": true,
                    "objects": []
                },
                {
                    "id": "l1",
                    "name": "L1",
                    "duration_ms": 10000,
                    "allow_seek": "no",
                    "hide_other_layers": false,
                    "objects": [{
                        "id": "btn",
                        "kind": { "type": "button", "label": "Switch" },
                        "frame": { "x": 0.0, "y": 0.0, "w": 80.0, "h": 30.0 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "btn" },
                        "action": { "action": "show_layer", "layer": "l2" }
                    }]
                }
            ],
            "triggers": [
                { "when": { "event": "timeline_starts" }, "action": { "action": "show_layer", "layer": "l2" } },
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Click {
        object: "btn".into(),
    });
    assert!(p.state().visible_layers.iter().any(|l| l == "l1"));
    assert!(p.can_next());
}

#[test]
fn m112_f9_5b_click_outside_on_hidden_object_opens_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "ClickOutside Hidden",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [{
                "id": "l1",
                "name": "L1",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": [{
                    "id": "box1",
                    "initial_state": "hidden",
                    "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 40.0 }
                }],
                "triggers": [{
                    "when": { "event": "click_outside", "object": "box1" },
                    "action": { "action": "hide_layer", "layer": "l1" }
                }]
            }],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next());
}

#[test]
fn m112_f9_5c_key_and_dropped_on_triggers_open_next() {
    let c_key = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Key Hidden",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [{
                "id": "l1",
                "name": "L1",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": [{
                    "id": "hidden_btn",
                    "initial_state": "hidden",
                    "kind": { "type": "button", "label": "Hidden" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
                }],
                "triggers": [{
                    "when": { "event": "key_pressed", "key": "enter", "object": "hidden_btn" },
                    "action": { "action": "hide_layer", "layer": "l1" }
                }]
            }],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c_key).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next());

    let c_drop = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Drop Invalid",
            "duration_ms": 10000,
            "objects": [base_video_obj()],
            "layers": [{
                "id": "l1",
                "name": "L1",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": [
                    {
                        "id": "plain_rect",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 10.0, "y": 10.0, "w": 40.0, "h": 40.0 }
                    },
                    {
                        "id": "hidden_zone",
                        "initial_state": "hidden",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 100.0, "y": 10.0, "w": 80.0, "h": 80.0 }
                    }
                ],
                "triggers": [{
                    "when": { "event": "dropped_on", "object": "plain_rect", "target": "hidden_zone" },
                    "action": { "action": "hide_layer", "layer": "l1" }
                }]
            }],
            "triggers": [
                { "when": { "event": "timeline_reaches", "ms": 5000 }, "action": { "action": "show_layer", "layer": "l1" } }
            ]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p2 = Player::new(&c_drop).expect("p");
    p2.handle(&Input::Start);
    p2.handle(&Input::Tick { ms: 5000 });
    assert!(p2.can_next());
}

#[test]
fn m112_f9_1_a_failed_result_is_worked_out_once_not_on_every_tick() {
    let course = |build: &str, slides: serde_json::Value| {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f9-all-failed",
            "build_id": build,
            "title": "All Failed",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let q1 = mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false);
    let q2 = mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false);
    let reports = |fx: &[Effect]| {
        fx.iter()
            .filter(|e| matches!(e, Effect::Score { .. } | Effect::Completion { .. }))
            .count()
    };
    let play_on = |p: &mut Player<'_>| {
        let mut n = 0;
        for _ in 0..5 {
            n += reports(&p.handle(&Input::Tick { ms: 100 }));
            n += reports(&p.handle(&Input::Previous));
            n += reports(&p.handle(&Input::Next));
        }
        n
    };
    let b1 = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let b2 = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

    // The usual way: fail both questions, then see the last slide.
    let c1 = course(b1, serde_json::json!([q1.clone(), q2.clone(), end_slide()]));
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "b");
    p.handle(&Input::Next);
    answer_mc(&mut p, "b");
    let held = encode_suspend(&c1, p.state());
    assert_eq!(reports(&p.handle(&Input::Next)), 2, "one score, one status");
    assert_eq!(play_on(&mut p), 0);

    // After a republish that dropped the held result.
    let c2 = course(b2, serde_json::json!([q2, q1, end_slide()]));
    let state = decode_suspend(&c2, &held).expect("decode");
    let mut p = Player::resume(&c2, state).expect("resume");
    p.handle(&Input::Start);
    assert_eq!(
        reports(&p.handle(&Input::GoTo {
            slide: "end".into()
        })),
        2
    );
    assert_eq!(play_on(&mut p), 0);
    let attempts = p.state().quiz_attempts;

    // And after closing and opening it again.
    let saved = encode_suspend(&c2, p.state());
    let state = decode_suspend(&c2, &saved).expect("decode");
    let mut p = Player::resume(&c2, state).expect("resume");
    assert_eq!(reports(&p.handle(&Input::Start)), 0);
    assert_eq!(play_on(&mut p), 0);
    assert_eq!(p.state().quiz_attempts, attempts);

    // The last question answered when everything else is already met.
    let c3 = course(
        b1,
        serde_json::json!([
            end_slide(),
            mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false)
        ]),
    );
    let mut p = Player::new(&c3).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Next);
    answer_mc(&mut p, "b");
    assert_eq!(p.state().quiz_attempts, 1);
    assert_eq!(play_on(&mut p), 0);
}

/// A 4 s video that waits for a click, under a layer that keeps clicks off the slide.
fn covered_video_course(via_button: bool, closable: bool) -> Course {
    let mut l2 = serde_json::json!({
        "id": "l2",
        "name": "Cover",
        "duration_ms": 10000,
        "hide_other_layers": true,
        "allow_seek": "auto",
        "prevent_base_clicks": true,
        "objects": [{
            "id": "close",
            "kind": { "type": "button", "label": "Close" },
            "frame": { "x": 0.0, "y": 0.0, "w": 80.0, "h": 30.0 }
        }]
    });
    if closable {
        l2["triggers"] = serde_json::json!([{
            "when": { "event": "click", "object": "close" },
            "action": { "action": "hide_layer", "layer": "l2" }
        }]);
    }
    let l1 = serde_json::json!({
        "id": "l1",
        "name": "First",
        "duration_ms": 10000,
        "allow_seek": "no",
        "objects": [{
            "id": "to_l2",
            "kind": { "type": "button", "label": "More" },
            "frame": { "x": 0.0, "y": 0.0, "w": 80.0, "h": 30.0 }
        }],
        "triggers": [{
            "when": { "event": "click", "object": "to_l2" },
            "action": { "action": "show_layer", "layer": "l2" }
        }]
    });
    let first = if via_button { "l1" } else { "l2" };
    guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Covered",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 4000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }],
            "layers": [l1, l2],
            "triggers": [{
                "when": { "event": "timeline_reaches", "ms": 5000 },
                "action": { "action": "show_layer", "layer": first }
            }]
        }),
        serde_json::json!({ "seekbar": "free", "next_requires": { "kind": "videos_watched" } }),
    )
}

#[test]
fn m112_f10_1_a_video_under_a_layer_that_never_closes_releases_next() {
    for via_button in [false, true] {
        for closable in [false, true] {
            let c = covered_video_course(via_button, closable);
            let mut p = Player::new(&c).expect("p");
            p.handle(&Input::Start);
            assert!(!p.can_next(), "nothing covers the video yet");
            p.handle(&Input::Tick { ms: 5000 });
            // Under the first of two layers one click is still left, so Next may wait.
            if !via_button {
                assert_eq!(p.can_next(), !closable, "closable {closable}");
            }
            if via_button {
                p.handle(&Input::Click {
                    object: "to_l2".into(),
                });
                assert_eq!(p.can_next(), !closable, "after the button");
            }
            p.handle(&Input::PlayerSeek { ms: 0 });
            assert_eq!(p.can_next(), !closable, "after seeking back");
        }
    }
}

#[test]
fn m112_f10_2_a_new_try_after_a_failure_reports_after_a_republish() {
    let course = |build: &str, order: [&str; 2]| {
        let q = |id: &str| {
            let n = if id == "q1" { 1 } else { 2 };
            mc_question(
                id,
                &format!("00000000-0000-4000-8000-00000000000{n}"),
                10,
                false,
            )
        };
        let mut end = end_slide();
        end["objects"] = serde_json::json!([{
            "id": "again",
            "kind": { "type": "button", "label": "Again" },
            "frame": { "x": 0.0, "y": 0.0, "w": 80.0, "h": 30.0 }
        }, {
            "id": "retry",
            "kind": { "type": "button", "label": "Retry" },
            "frame": { "x": 100.0, "y": 0.0, "w": 80.0, "h": 30.0 }
        }]);
        end["triggers"] = serde_json::json!([{
            "when": { "event": "click", "object": "again" },
            "action": { "action": "restart_course" }
        }, {
            "when": { "event": "click", "object": "retry" },
            "action": { "action": "retry_quiz" }
        }]);
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "f10-again",
            "build_id": build,
            "title": "Again",
            "quiz": { "passing_percent": 50 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{ "id": "sc1", "title": "Main", "slides": [q(order[0]), q(order[1]), end] }]
        });
        Course::from_json(&json.to_string()).expect("course")
    };
    let passed = |fx: &[Effect]| {
        fx.iter()
            .filter(|e| {
                matches!(
                    e,
                    Effect::Completion {
                        status: CompletionStatus::Passed
                    }
                )
            })
            .count()
    };
    let c1 = course("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", ["q1", "q2"]);
    let c2 = course("cccccccc-cccc-4ccc-8ccc-cccccccccccc", ["q2", "q1"]);
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    answer_mc(&mut p, "b");
    p.handle(&Input::Next);
    answer_mc(&mut p, "b");
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "again".into(),
    });
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    answer_mc(&mut p, "a");
    let saved = encode_suspend(&c1, p.state());
    assert_eq!(passed(&p.handle(&Input::Next)), 1, "without a republish");

    let state = decode_suspend(&c2, &saved).expect("decode");
    assert!(state.held_quiz.is_none());
    let mut p = Player::resume(&c2, state).expect("resume");
    p.handle(&Input::Start);
    let fx = p.handle(&Input::GoTo {
        slide: "end".into(),
    });
    assert_eq!(passed(&fx), 1, "{fx:?}");
    let mut later = p.handle(&Input::Previous);
    later.extend(p.handle(&Input::Next));
    assert_eq!(passed(&later), 0, "reported once");
}
