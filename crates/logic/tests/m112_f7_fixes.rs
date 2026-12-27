use coursecraft_course::{
    CompletionStatus, Course, NextRequirement, QuizSettings, QuizTracking, SlidesViewedTracking,
    TrackingMode, TrackingSettings,
};
use coursecraft_logic::{Effect, Input, Player, decode_suspend, encode_suspend};

fn base_all_quiz_course(
    build_id: Option<&str>,
    passing_percent: u8,
    slides: serde_json::Value,
) -> Course {
    let mut json = serde_json::json!({
        "schema_version": 1,
        "id": "f7-quiz-course",
        "title": "Quiz Course",
        "quiz": { "passing_percent": passing_percent },
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
            "quiz": { "slide": "results" }
        },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": slides
        }]
    });
    if let Some(id) = build_id {
        json["build_id"] = serde_json::json!(id);
    }
    Course::from_json(&json.to_string()).expect("course")
}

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

fn end_slide() -> serde_json::Value {
    serde_json::json!({
        "id": "end",
        "uid": "00000000-0000-4000-8000-0000000000f2",
        "title": "End",
        "objects": []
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
        "id": "f7-vg-course",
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

// ---------------------------------------------------------------------------
// Finding 1: same-build resume must still recompute held_quiz.status
// ---------------------------------------------------------------------------

#[test]
fn m112_f7_1_same_build_recomputes_held_quiz_status() {
    let build = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let slides = serde_json::json!([
        mc_question("q1", "00000000-0000-4000-8000-000000000001", 10, false),
        mc_question("q2", "00000000-0000-4000-8000-000000000002", 10, false),
        results_slide(),
        end_slide()
    ]);
    let c1 = base_all_quiz_course(Some(build), 40, slides.clone());
    let mut p = Player::new(&c1).expect("player");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a"); // 10/10
    p.handle(&Input::Next);
    answer_mc(&mut p, "b"); // 0/10
    p.handle(&Input::Next); // enters results -> submits 50% >= 40% -> held Passed
    assert_eq!(
        p.state().held_quiz.map(|h| (h.percent, h.status)),
        Some((50, CompletionStatus::Passed))
    );
    let saved = encode_suspend(&c1, p.state());
    assert!(saved.starts_with(coursecraft_logic::SUSPEND_PREFIX_V3));

    // Same pinned build_id, raised passing_percent to 80.
    let c2 = base_all_quiz_course(Some(build), 80, slides);
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert_eq!(
        decoded.held_quiz.map(|h| (h.percent, h.status)),
        Some((50, CompletionStatus::Failed)),
        "held status must be recomputed against the new passing_percent even on the same build"
    );
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    p2.handle(&Input::Start);
    let fx = p2.handle(&Input::Next); // visit end -> release held quiz
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Score {
                percent: 50,
                status: CompletionStatus::Failed,
                ..
            }
        )),
        "expected Score(50%, Failed), got {fx:?}"
    );
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Failed
            }
        )),
        "expected Completion(Failed), got {fx:?}"
    );
}

// ---------------------------------------------------------------------------
// Finding 2: section 11 quiz_key invalidates held_quiz while keeping answers
// ---------------------------------------------------------------------------

#[test]
fn m112_f7_2a_swapping_unanswered_graded_question_drops_held_quiz() {
    let c1 = base_all_quiz_course(
        Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
        50,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000011", 10, false),
            mc_question("q2", "00000000-0000-4000-8000-000000000012", 10, false),
            results_slide(),
            end_slide()
        ]),
    );
    let mut p = Player::new(&c1).expect("player");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a"); // Q1: 10/10
    p.handle(&Input::Next); // skip Q2 (unanswered)
    p.handle(&Input::Next); // enter results -> 50% >= 50% -> held Passed
    assert_eq!(
        p.state().held_quiz.map(|h| (h.percent, h.status)),
        Some((50, CompletionStatus::Passed))
    );
    let saved = encode_suspend(&c1, p.state());

    // Republish: replace Q2 with a different 10-pt graded question Q2'.
    let c2 = base_all_quiz_course(
        Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
        50,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000011", 10, false),
            mc_question("q2_new", "00000000-0000-4000-8000-000000000099", 10, false),
            results_slide(),
            end_slide()
        ]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(
        decoded.held_quiz.is_none(),
        "swapping an unanswered graded question must drop held_quiz"
    );
    assert!(
        decoded.answers.contains_key("q1"),
        "learner's answer to Q1 must be kept"
    );
}

#[test]
fn m112_f7_2b_adding_zero_point_graded_question_drops_held_quiz() {
    let c1 = base_all_quiz_course(
        Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
        50,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000021", 0, false),
            results_slide(),
            end_slide()
        ]),
    );
    let mut p = Player::new(&c1).expect("player");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next); // results -> held Passed (100%)
    assert_eq!(
        p.state().held_quiz.map(|h| (h.percent, h.status)),
        Some((100, CompletionStatus::Passed))
    );
    let saved = encode_suspend(&c1, p.state());

    let c2 = base_all_quiz_course(
        Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
        50,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000021", 0, false),
            mc_question("q2", "00000000-0000-4000-8000-000000000022", 0, false),
            results_slide(),
            end_slide()
        ]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(
        decoded.held_quiz.is_none(),
        "adding a 0-point graded question must drop held_quiz"
    );
    assert!(
        decoded.answers.contains_key("q1"),
        "learner's answer to Q1 must be kept"
    );
}

#[test]
fn m112_f7_2c_shifting_points_between_unanswered_questions_drops_held_quiz() {
    let c1 = base_all_quiz_course(
        Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
        20,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000031", 10, false),
            mc_question("q2", "00000000-0000-4000-8000-000000000032", 10, false),
            mc_question("q3", "00000000-0000-4000-8000-000000000033", 20, false),
            results_slide(),
            end_slide()
        ]),
    );
    let mut p = Player::new(&c1).expect("player");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    p.handle(&Input::Next);
    p.handle(&Input::Next); // results -> 25% >= 20% -> held Passed
    assert!(p.state().held_quiz.is_some());
    let saved = encode_suspend(&c1, p.state());

    // Shift points between unanswered Q2 and Q3 (max stays 40).
    let c2 = base_all_quiz_course(
        Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
        20,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000031", 10, false),
            mc_question("q2", "00000000-0000-4000-8000-000000000032", 20, false),
            mc_question("q3", "00000000-0000-4000-8000-000000000033", 10, false),
            results_slide(),
            end_slide()
        ]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(
        decoded.held_quiz.is_none(),
        "shifting points between unanswered graded questions must drop held_quiz"
    );
    assert!(decoded.answers.contains_key("q1"));
}

#[test]
fn m112_f7_2d_reordering_graded_questions_drops_held_quiz() {
    let c1 = base_all_quiz_course(
        Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
        50,
        serde_json::json!([
            mc_question("q1", "00000000-0000-4000-8000-000000000041", 10, false),
            mc_question("q2", "00000000-0000-4000-8000-000000000042", 10, false),
            results_slide(),
            end_slide()
        ]),
    );
    let mut p = Player::new(&c1).expect("player");
    p.handle(&Input::Start);
    answer_mc(&mut p, "a");
    p.handle(&Input::Next);
    p.handle(&Input::Next); // results -> held Passed
    assert!(p.state().held_quiz.is_some());
    let saved = encode_suspend(&c1, p.state());

    // Swap Q1 and Q2 play order.
    let c2 = base_all_quiz_course(
        Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
        50,
        serde_json::json!([
            mc_question("q2", "00000000-0000-4000-8000-000000000042", 10, false),
            mc_question("q1", "00000000-0000-4000-8000-000000000041", 10, false),
            results_slide(),
            end_slide()
        ]),
    );
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(
        decoded.held_quiz.is_none(),
        "changing graded question play order must drop held_quiz"
    );
    assert!(decoded.answers.contains_key("q1"));
}

// ---------------------------------------------------------------------------
// Finding 3: timing window end required clip time
// ---------------------------------------------------------------------------

#[test]
fn m112_f7_3_half_speed_window_end_credits_full_watch() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 5000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "show_speed": true,
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::SetSpeed { rate: 0.5 });
    // At 0.5x, 10 s wall time advances the slide clock 5 s (window end) and plays 5 s clip time.
    for step in 1..=10 {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: (step * 500) as f64,
            duration_ms: Some(20_000),
            since_ms: Some(1000),
        });
        p.handle(&Input::Tick { ms: 1000 });
    }
    assert!(
        p.can_next(),
        "watching the whole 5 s window at 0.5x must unlock Next: {:?}",
        p.next_locked_reason()
    );
}

#[test]
fn m112_f7_3_trigger_start_at_2s_credits_watch_to_window_end() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 6000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }],
            "triggers": [{
                "when": { "event": "timeline_reaches", "ms": 2000 },
                "action": { "action": "play_media", "object": "v1" }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 2000 }); // trigger starts v1 at t = 2000
    for step in 1..=8 {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: (step * 500) as f64,
            duration_ms: Some(20_000),
            since_ms: Some(500),
        });
        p.handle(&Input::Tick { ms: 500 });
    }
    assert!(
        p.can_next(),
        "trigger start at 2 s watched honestly until window end (6 s) must unlock Next"
    );
}

#[test]
fn m112_f7_3_pause_until_window_end_not_watched() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 6000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::MediaTime {
        object: "v1".into(),
        at_ms: 1000.0,
        duration_ms: Some(20_000),
        since_ms: Some(1000),
    });
    p.handle(&Input::Tick { ms: 1000 });
    // Pause video, let slide window run to end at 6 s.
    p.handle(&Input::Click {
        object: "v1".into(),
    });
    p.handle(&Input::Tick { ms: 5000 });
    assert!(
        !p.can_next(),
        "pausing after 1 s and letting the window end must NOT mark the video watched"
    );
}

#[test]
fn m112_f7_3_late_click_not_watched() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 6000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 3000 }); // wait past 1 s before clicking
    p.handle(&Input::Click {
        object: "v1".into(),
    });
    for step in 1..=6 {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: (step * 500) as f64,
            duration_ms: Some(20_000),
            since_ms: Some(500),
        });
        p.handle(&Input::Tick { ms: 500 });
    }
    assert!(
        !p.can_next(),
        "late manual click at 3 s watching only 3 s of a 6 s window must NOT mark watched"
    );
}

#[test]
fn m112_f7_3_late_click_then_seek_back_and_watch_unlocks_next() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 6000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 3000 });
    p.handle(&Input::Click {
        object: "v1".into(),
    });
    for step in 1..=6 {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: (step * 500) as f64,
            duration_ms: Some(20_000),
            since_ms: Some(500),
        });
        p.handle(&Input::Tick { ms: 500 });
    }
    assert!(!p.can_next());

    // Seek back to 0 and watch the whole 6 s window.
    p.handle(&Input::PlayerSeek { ms: 0 });
    p.handle(&Input::Click {
        object: "v1".into(),
    });
    for step in 1..=12 {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: (step * 500) as f64,
            duration_ms: Some(20_000),
            since_ms: Some(500),
        });
        p.handle(&Input::Tick { ms: 500 });
    }
    assert!(
        p.can_next(),
        "seeking back after a late click and watching the full window must unlock Next"
    );
}

#[test]
fn m112_f7_3_early_click_within_1s_credits_watch_to_window_end() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 6000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 800 }); // within 1 s
    p.handle(&Input::Click {
        object: "v1".into(),
    });
    for step in 1..=11 {
        let dt = if step == 11 { 200 } else { 500 };
        let at_ms = if step == 11 {
            5200.0
        } else {
            (step * 500) as f64
        };
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms,
            duration_ms: Some(20_000),
            since_ms: Some(dt as u64),
        });
        p.handle(&Input::Tick { ms: dt });
    }
    assert!(
        p.can_next(),
        "clicking within 1 s and watching until window end must unlock Next"
    );
}

// ---------------------------------------------------------------------------
// Finding 4: layer_can_close must not return true for unclosable layers
// ---------------------------------------------------------------------------

fn layer_guard_course(
    base_objects: serde_json::Value,
    base_triggers: serde_json::Value,
    layers: serde_json::Value,
) -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f7-layer-course",
        "title": "Layer Guard",
        "player": {
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 10000,
                    "objects": base_objects,
                    "triggers": base_triggers,
                    "layers": layers
                },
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
        "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
        "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
    })
}

#[test]
fn m112_f7_4_paused_auto_close_layer_releases_next() {
    let c = layer_guard_course(
        serde_json::json!([base_video_obj()]),
        serde_json::json!([{
            "when": { "event": "timeline_starts" },
            "action": { "action": "show_layer", "layer": "lay" }
        }]),
        serde_json::json!([{
            "id": "lay",
            "name": "Paused Auto",
            "duration_ms": 8000,
            "allow_seek": "no",
            "hide_when_timeline_ends": true,
            "objects": [],
            "triggers": [{
                "when": { "event": "timeline_starts", "layer": "lay" },
                "action": { "action": "pause_timeline", "timeline": { "layer": "lay" } }
            }]
        }]),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(
        p.can_next(),
        "a paused hide_when_timeline_ends layer cannot close on its own; Next must open"
    );
}

#[test]
fn m112_f7_4_hidden_or_disabled_close_button_releases_next() {
    for init_state in ["hidden", "disabled"] {
        let c = layer_guard_course(
            serde_json::json!([base_video_obj()]),
            serde_json::json!([{
                "when": { "event": "timeline_starts" },
                "action": { "action": "show_layer", "layer": "lay" }
            }]),
            serde_json::json!([{
                "id": "lay",
                "name": "Bad Button",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": [{
                    "id": "close_btn",
                    "initial_state": init_state,
                    "states": [{ "name": "disabled" }, { "name": "hidden" }],
                    "kind": { "type": "button", "label": "Close" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "close_btn" },
                    "action": { "action": "hide_layer" }
                }]
            }]),
        );
        let mut p = Player::new(&c).expect("player");
        p.handle(&Input::Start);
        p.handle(&Input::Tick { ms: 5000 });
        assert!(
            p.can_next(),
            "layer whose close button starts {init_state} cannot close; Next must open"
        );
    }
}

#[test]
fn m112_f7_4_passed_one_shot_and_false_condition_release_next() {
    // Passed TimelineReaches on unseekable layer.
    let c_past = layer_guard_course(
        serde_json::json!([base_video_obj()]),
        serde_json::json!([{
            "when": { "event": "timeline_starts" },
            "action": { "action": "show_layer", "layer": "lay" }
        }]),
        serde_json::json!([{
            "id": "lay",
            "name": "Past Reach",
            "duration_ms": 10000,
            "allow_seek": "no",
            "objects": [],
            "triggers": [
                {
                    "when": { "event": "timeline_reaches", "ms": 1000, "layer": "lay" },
                    "condition": {
                        "compare": { "variable": "ok", "op": "eq", "value": true }
                    },
                    "action": { "action": "hide_layer" }
                },
                {
                    "when": { "event": "timeline_reaches", "ms": 2000, "layer": "lay" },
                    "action": { "action": "set_variable", "variable": "ok", "op": "assign", "value": true }
                }
            ]
        }]),
    );
    let mut json = serde_json::to_value(&c_past).expect("val");
    json["variables"] = serde_json::json!([{ "name": "ok", "value": false }]);
    let c_past = Course::from_json(&json.to_string()).expect("course");
    let mut p = Player::new(&c_past).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(
        p.can_next(),
        "passed timeline_reaches on unseekable layer cannot close layer; Next must open"
    );

    // Click close button whose condition is false.
    let c_cond = layer_guard_course(
        serde_json::json!([base_video_obj()]),
        serde_json::json!([{
            "when": { "event": "timeline_starts" },
            "action": { "action": "show_layer", "layer": "lay" }
        }]),
        serde_json::json!([{
            "id": "lay",
            "name": "False Cond",
            "duration_ms": 10000,
            "allow_seek": "no",
            "objects": [{
                "id": "close_btn",
                "kind": { "type": "button", "label": "Close" },
                "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
            }],
            "triggers": [{
                "when": { "event": "click", "object": "close_btn" },
                "condition": {
                    "compare": {
                        "variable": "ok",
                        "op": "eq",
                        "value": true
                    }
                },
                "action": { "action": "hide_layer" }
            }]
        }]),
    );
    let mut json = serde_json::to_value(&c_cond).expect("val");
    json["variables"] = serde_json::json!([{ "name": "ok", "value": false }]);
    let c_cond = Course::from_json(&json.to_string()).expect("course");
    let mut p2 = Player::new(&c_cond).expect("player");
    p2.handle(&Input::Start);
    p2.handle(&Input::Tick { ms: 5000 });
    assert!(
        p2.can_next(),
        "close button with false condition cannot close layer; Next must open"
    );
}

// ---------------------------------------------------------------------------
// Finding 5: layer_can_close / has_unwatched_guard_video must not unlock early
// ---------------------------------------------------------------------------

#[test]
fn m112_f7_5a_show_layer_with_hide_other_layers_keeps_next_locked() {
    let c = layer_guard_course(
        serde_json::json!([base_video_obj()]),
        serde_json::json!([{
            "when": { "event": "timeline_starts" },
            "action": { "action": "show_layer", "layer": "l1" }
        }]),
        serde_json::json!([
            {
                "id": "l1",
                "name": "L1",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": [{
                    "id": "to_l2",
                    "kind": { "type": "button", "label": "Next Layer" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "to_l2" },
                    "action": { "action": "show_layer", "layer": "l2" }
                }]
            },
            {
                "id": "l2",
                "name": "L2",
                "duration_ms": 8000,
                "hide_other_layers": true,
                "hide_when_timeline_ends": true,
                "objects": []
            }
        ]),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(
        !p.can_next(),
        "L1 can close via ShowLayer(L2) with hide_other_layers; Next must stay locked"
    );
    // Negative case: L2 blocks seeking and cannot close -> Next opens.
    let c_stuck = layer_guard_course(
        serde_json::json!([base_video_obj()]),
        serde_json::json!([{
            "when": { "event": "timeline_starts" },
            "action": { "action": "show_layer", "layer": "l1" }
        }]),
        serde_json::json!([
            {
                "id": "l1",
                "name": "L1",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": [{
                    "id": "to_l2",
                    "kind": { "type": "button", "label": "Next Layer" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "to_l2" },
                    "action": { "action": "show_layer", "layer": "l2" }
                }]
            },
            {
                "id": "l2",
                "name": "L2 Stuck",
                "duration_ms": 8000,
                "hide_other_layers": true,
                "allow_seek": "no",
                "objects": []
            }
        ]),
    );
    let mut p_stuck = Player::new(&c_stuck).expect("player");
    p_stuck.handle(&Input::Start);
    p_stuck.handle(&Input::Tick { ms: 5000 });
    assert!(
        p_stuck.can_next(),
        "ShowLayer(L2) where L2 permanently blocks seeking must NOT keep Next locked"
    );
}

#[test]
fn m112_f7_5b_closable_prevent_base_clicks_layer_keeps_next_locked() {
    let c = layer_guard_course(
        serde_json::json!([
            base_video_obj(),
            {
                "id": "base_close",
                "kind": { "type": "button", "label": "Close L1" },
                "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
            }
        ]),
        serde_json::json!([
            {
                "when": { "event": "timeline_starts" },
                "action": { "action": "show_layer", "layer": "l1" }
            },
            {
                "when": { "event": "timeline_starts" },
                "action": { "action": "show_layer", "layer": "l2" }
            },
            {
                "when": { "event": "click", "object": "base_close" },
                "action": { "action": "hide_layer", "layer": "l1" }
            }
        ]),
        serde_json::json!([
            {
                "id": "l1",
                "name": "L1",
                "duration_ms": 10000,
                "allow_seek": "no",
                "objects": []
            },
            {
                "id": "l2",
                "name": "L2",
                "duration_ms": 10000,
                "hide_other_layers": false,
                "prevent_base_clicks": true,
                "allow_seek": "auto",
                "objects": [{
                    "id": "close_l2",
                    "kind": { "type": "button", "label": "Close L2" },
                    "frame": { "x": 10.0, "y": 50.0, "w": 80.0, "h": 30.0 }
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "close_l2" },
                    "action": { "action": "hide_layer" }
                }]
            }
        ]),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(
        !p.can_next(),
        "L2 is closable so base_close will become clickable; Next must stay locked"
    );
}

#[test]
fn m112_f7_5c_closable_dialog_over_seekable_layer_video_keeps_next_locked() {
    let c = layer_guard_course(
        serde_json::json!([]),
        serde_json::json!([
            {
                "when": { "event": "timeline_starts" },
                "action": { "action": "show_layer", "layer": "l1" }
            },
            {
                "when": { "event": "timeline_reaches", "ms": 4500 },
                "action": { "action": "show_layer", "layer": "l2" }
            }
        ]),
        serde_json::json!([
            {
                "id": "l1",
                "name": "Video Layer",
                "duration_ms": 10000,
                "allow_seek": "yes",
                "objects": [base_video_obj()]
            },
            {
                "id": "l2",
                "name": "Closable Dialog",
                "hide_other_layers": false,
                "presentation": "dialog",
                "duration_ms": 10000,
                "objects": [{
                    "id": "close_dlg",
                    "kind": { "type": "button", "label": "OK" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "close_dlg" },
                    "action": { "action": "hide_layer" }
                }]
            }
        ]),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(
        !p.can_next(),
        "seekable layer video covered by a closable dialog must keep Next locked"
    );
    // Negative case: unclosable dialog over seekable layer video -> Next opens.
    let c_stuck = layer_guard_course(
        serde_json::json!([]),
        serde_json::json!([
            {
                "when": { "event": "timeline_starts" },
                "action": { "action": "show_layer", "layer": "l1" }
            },
            {
                "when": { "event": "timeline_reaches", "ms": 4500 },
                "action": { "action": "show_layer", "layer": "l2" }
            }
        ]),
        serde_json::json!([
            {
                "id": "l1",
                "name": "Video Layer",
                "duration_ms": 10000,
                "allow_seek": "yes",
                "objects": [base_video_obj()]
            },
            {
                "id": "l2",
                "name": "Unclosable Dialog",
                "hide_other_layers": false,
                "presentation": "dialog",
                "duration_ms": 10000,
                "objects": []
            }
        ]),
    );
    let mut p_stuck = Player::new(&c_stuck).expect("player");
    p_stuck.handle(&Input::Start);
    p_stuck.handle(&Input::Tick { ms: 5000 });
    assert!(
        p_stuck.can_next(),
        "seekable layer video covered by an unclosable dialog must release Next"
    );
}

// ---------------------------------------------------------------------------
// Finding 7: suspend_imported = !strict and cc3: for tracking.variable
// ---------------------------------------------------------------------------

#[test]
fn m112_f7_7a_cc2_without_build_id_imports_and_reports_loosened_rule() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f7-nobuild",
        "title": "No Build",
        "tracking": {
            "slides_viewed": { "mode": "all" }
        },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                { "id": "s1", "title": "S1", "objects": [] },
                { "id": "s2", "title": "S2", "objects": [] },
                { "id": "s3", "title": "S3", "objects": [] }
            ]
        }]
    });
    let c1 = Course::from_json(&json.to_string()).expect("c1");
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::Next); // visited s1, s2 (2 of 3)
    let saved = encode_suspend(&c1, p.state());
    assert!(saved.starts_with(coursecraft_logic::SUSPEND_PREFIX));

    // Loosen slides_viewed to AtLeast(2), still no build_id.
    let mut c2 = c1.clone();
    c2.tracking.slides_viewed = Some(SlidesViewedTracking::AtLeast { count: 2 });
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    assert!(
        decoded.suspend_imported,
        "without a build_id decode must always import"
    );
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    let fx = p2.handle(&Input::Start);
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Completion { .. })),
        "loosened rule without build_id must report Completion on Start: {fx:?}"
    );
}

#[test]
fn m112_f7_7b_cc3_without_build_id_sets_suspend_imported() {
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 5000,
            "objects": [{
                "id": "v1",
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }),
        serde_json::json!({ "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::MediaEnded {
        object: "v1".into(),
        since_ms: None,
        duration_ms: None,
    });
    let saved = encode_suspend(&c, p.state());
    assert!(saved.starts_with(coursecraft_logic::SUSPEND_PREFIX_V3));
    let decoded = decode_suspend(&c, &saved).expect("decode");
    assert!(
        decoded.suspend_imported,
        "cc3: without a build_id must set suspend_imported = !strict (true)"
    );
}

#[test]
fn m112_f7_7c_tracking_variable_encodes_cc3_and_reports_when_loosened() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f7-var-track",
        "build_id": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
        "title": "Var Track",
        "variables": [{ "name": "done", "value": false }],
        "tracking": {
            "mode": "any",
            "variable": {
                "compare": {
                    "variable": "done",
                    "op": "eq",
                    "value": true
                }
            }
        },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                { "id": "s1", "title": "S1", "objects": [] },
                { "id": "s2", "title": "S2", "objects": [] }
            ]
        }]
    });
    let c1 = Course::from_json(&json.to_string()).expect("c1");
    let mut p = Player::new(&c1).expect("p");
    p.handle(&Input::Start);
    let saved = encode_suspend(&c1, p.state());
    assert!(
        saved.starts_with(coursecraft_logic::SUSPEND_PREFIX_V3),
        "course with tracking.variable must encode cc3:, got {saved}"
    );

    // Same pinned build_id, loosen tracking.variable to done == false.
    let mut c2 = c1.clone();
    c2.tracking.variable = Some(coursecraft_course::Condition::Compare {
        variable: "done".into(),
        op: coursecraft_course::CmpOp::Eq,
        value: coursecraft_course::ValueSource::Constant(coursecraft_course::Value::Bool(false)),
    });
    let decoded = decode_suspend(&c2, &saved).expect("decode");
    let mut p2 = Player::resume(&c2, decoded).expect("resume");
    let fx = p2.handle(&Input::Start);
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Completion { .. })),
        "loosened tracking.variable on same pinned build_id must emit Completion: {fx:?}"
    );
}

// ---------------------------------------------------------------------------
// Finding 9: retry_quiz on mixed graded + practice bank draw
// ---------------------------------------------------------------------------

#[test]
fn m112_f7_9_retry_mixed_graded_and_practice_draw_reports_passed() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f7-mixed-draw",
        "title": "Mixed Draw",
        "quiz": { "passing_percent": 100 },
        "tracking": {
            "mode": "all",
            "quiz": { "slide": "draw1" }
        },
        "banks": [{
            "id": "b1",
            "title": "Bank",
            "slides": [
                mc_question("q1", "00000000-0000-4000-8000-000000000101", 10, false),
                mc_question("p1", "00000000-0000-4000-8000-000000000102", 0, true),
                mc_question("p2", "00000000-0000-4000-8000-000000000103", 0, true)
            ]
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
                {
                    "id": "end",
                    "title": "End",
                    "objects": [],
                    "triggers": [{
                        "when": { "event": "click", "object": "retry" },
                        "action": { "action": "retry_quiz" }
                    }]
                }
            ]
        }]
    });
    let mut c = Course::from_json(&json.to_string()).expect("course");
    c.scenes[0].slides[1].objects.push(
        serde_json::from_value(serde_json::json!({
            "id": "retry",
            "kind": { "type": "button", "label": "Retry" },
            "frame": { "x": 10.0, "y": 10.0, "w": 80.0, "h": 30.0 }
        }))
        .expect("btn"),
    );

    // Find a draw seed where attempt 1 draws q1 + a practice question and retry
    // lands on q1 (with a practice question still in the draw).
    let mut picked = None;
    for seed in 0..200u32 {
        let mut p = Player::with_draw_seed(&c, seed).expect("p");
        p.handle(&Input::Start);
        let s0 = p.current_slide().expect("s0").id.clone();
        p.handle(&Input::Next);
        let s1 = p.current_slide().expect("s1").id.clone();
        if !((s0 == "q1" || s1 == "q1") && (s0 != "q1" || s1 != "q1")) {
            continue;
        }
        // Reset and actually play attempt 1 failing q1, then click retry.
        let mut p = Player::with_draw_seed(&c, seed).expect("p");
        p.handle(&Input::Start);
        for _ in 0..2 {
            let is_q1 = p.current_slide().is_some_and(|s| s.id == "q1");
            answer_mc(&mut p, if is_q1 { "b" } else { "a" });
            p.handle(&Input::Next);
        }
        assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("end"));
        p.handle(&Input::Click {
            object: "retry".into(),
        });
        if p.current_slide().map(|s| s.id.as_str()) == Some("q1") {
            picked = Some(p);
            break;
        }
    }
    let mut p = picked.expect("seed where both attempt 1 and retry draw q1 + practice");
    assert_eq!(
        p.current_slide().map(|s| s.id.as_str()),
        Some("q1"),
        "retry_quiz should land on the graded question q1, skipping practice questions"
    );
    let fx = p.handle(&Input::SelectChoice { choice: "a".into() });
    let _ = fx;
    let fx = p.handle(&Input::Click {
        object: "submit_btn".into(),
    });
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Score {
                status: CompletionStatus::Passed,
                ..
            }
        )),
        "passing q1 on retry of a mixed graded+practice draw must emit Score(Passed): {fx:?}"
    );
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "passing q1 on retry of a mixed graded+practice draw must emit Completion(Passed): {fx:?}"
    );

    // Silence unused imports when compiling before edit.
    let _ = (
        NextRequirement::VideosWatched,
        QuizSettings {
            passing_percent: 100,
            ..Default::default()
        },
        QuizTracking { slide: None },
        TrackingMode::All,
        TrackingSettings::default(),
    );
}

#[test]
fn m112_f7_3_late_click_on_a_play_button_is_not_watched() {
    // The author's own play button is still the learner's click: waiting until the window
    // is nearly over and pressing it must not count as watching.
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [
                {
                    "id": "v1",
                    "timing": { "start_ms": 0, "end_ms": 6000 },
                    "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": false },
                    "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
                },
                {
                    "id": "play",
                    "kind": { "type": "button", "label": "Play" },
                    "frame": { "x": 0.0, "y": 200.0, "w": 100.0, "h": 40.0 }
                }
            ],
            "triggers": [{
                "when": { "event": "click", "object": "play" },
                "action": { "action": "play_media", "object": "v1" }
            }]
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    for (wait_ms, watched) in [(5000, false), (0, true)] {
        let mut p = Player::new(&c).expect("player");
        p.handle(&Input::Start);
        p.handle(&Input::Tick { ms: wait_ms });
        let fx = p.handle(&Input::Click {
            object: "play".into(),
        });
        assert!(
            fx.iter()
                .any(|e| matches!(e, coursecraft_logic::Effect::Media { .. })),
            "the button plays the video: {fx:?}"
        );
        for step in 1..=((6000 - wait_ms) / 500) {
            p.handle(&Input::MediaTime {
                object: "v1".into(),
                at_ms: f64::from(step * 500),
                duration_ms: Some(20_000),
                since_ms: Some(500),
            });
            p.handle(&Input::Tick { ms: 500 });
        }
        assert_eq!(p.can_next(), watched, "clicked after {wait_ms} ms");
    }
}

#[test]
fn m112_f7_4_a_deep_stack_of_layers_stays_fast() {
    let n = 40;
    let layers: Vec<serde_json::Value> = (0..n)
        .map(|i| {
            // Every layer has two ways to close, both gone unless the learner can seek back,
            // which needs every layer above to close first. The top one never closes.
            let top = i == n - 1;
            let closer = serde_json::json!({
                "when": { "event": "click", "object": format!("b{i}") },
                "action": { "action": "hide_layer", "layer": format!("l{i}") }
            });
            let closers = if top {
                vec![]
            } else {
                vec![closer.clone(), closer]
            };
            serde_json::json!({
                "id": format!("l{i}"),
                "name": format!("Layer {i}"),
                "duration_ms": 10000,
                "allow_seek": if top { "no" } else { "yes" },
                "hide_other_layers": false,
                "objects": [{
                    "id": format!("b{i}"),
                    "kind": { "type": "button", "label": "Close" },
                    "timing": { "start_ms": 0, "end_ms": 500 },
                    "frame": { "x": 0.0, "y": 0.0, "w": 100.0, "h": 40.0 }
                }],
                "triggers": closers
            })
        })
        .collect();
    let show: Vec<serde_json::Value> = (0..n)
        .map(|i| {
            serde_json::json!({
                "when": { "event": "timeline_starts" },
                "action": { "action": "show_layer", "layer": format!("l{i}") }
            })
        })
        .collect();
    let c = guarded_course(
        serde_json::json!({
            "id": "s1",
            "title": "Video",
            "duration_ms": 10000,
            "objects": [{
                "id": "v1",
                "timing": { "start_ms": 0, "end_ms": 4000 },
                "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }],
            "layers": layers,
            "triggers": show
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    assert_eq!(p.state().visible_layers.len(), n);
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next(), "the video is gone for good, so Next opens");
    let started = std::time::Instant::now();
    for _ in 0..20 {
        let _ = p.can_next();
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "the search must stay small: {:?}",
        started.elapsed()
    );
}
