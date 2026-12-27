//! Hunt M112 area B: Next locked until videos are watched.
//! Each test proves one bug found by adversarial probing.

use coursecraft_course::Course;
use coursecraft_logic::{Effect, Input, MediaOp, Player};

fn guarded_two_slide_course(video: serde_json::Value, player: serde_json::Value) -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "hunt0220-b-course",
        "title": "Hunt B Course",
        "player": player,
        "scenes": [{
            "id": "sc1",
            "title": "Scene",
            "slides": [
                {
                    "id": "s1",
                    "title": "Video",
                    "duration_ms": 10000,
                    "objects": [video]
                },
                {
                    "id": "s2",
                    "title": "Next",
                    "duration_ms": 5000,
                    "objects": []
                }
            ]
        }]
    });
    Course::from_json(&json.to_string()).expect("course")
}

#[test]
fn hunt0220_b_timing_window_traps_next() {
    // A 10 s video whose timing window ends at 4 s with a free seekbar.
    let c = guarded_two_slide_course(
        serde_json::json!({
            "id": "v1",
            "timing": { "start_ms": 0, "end_ms": 4000 },
            "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
            "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    assert!(!p.can_next(), "locked before the video is watched");

    // The learner watches the whole visible window.
    for t in (0..=3500).step_by(500) {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: t as f64,
            duration_ms: Some(10000),
            since_ms: Some(500),
        });
    }
    // The timeline passes the window end; the runtime stops the video there.
    p.handle(&Input::Tick { ms: 4000 });
    // The video cannot be played past its timing window (not live, stopped).
    let fx = p.handle(&Input::Click {
        object: "v1".into(),
    });
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Warning { .. })),
        "video past its timing window must not be clickable: {fx:?}"
    );

    // Seeking back and watching the window again cannot reach 10 s either.
    p.handle(&Input::PlayerSeek { ms: 1000 });
    for t in (0..=3500).step_by(500) {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: t as f64,
            duration_ms: Some(10000),
            since_ms: Some(500),
        });
    }
    p.handle(&Input::Tick { ms: 6000 });

    assert!(
        p.can_next(),
        "a video longer than its timing window can never be watched, so Next is trapped forever: {:?}",
        p.next_locked_reason()
    );
}

#[test]
fn hunt0220_b_exit_window_traps_next() {
    // A 10 s video with a fade-out exit on a 5 s slide and a free seekbar.
    let c = guarded_two_slide_course(
        serde_json::json!({
            "id": "v1",
            "exit": { "effect": { "type": "fade" }, "duration_ms": 500 },
            "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
            "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
        }),
        serde_json::json!({
            "seekbar": "free",
            "next_requires": { "kind": "videos_watched" }
        }),
    );
    // Make the slide 5 s long, shorter than the 10 s video.
    let mut json = serde_json::to_value(&c).expect("serialize");
    json["scenes"][0]["slides"][0]["duration_ms"] = serde_json::json!(5000);
    let c = Course::from_json(&json.to_string()).expect("short slide course");
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    for t in (0..=4500).step_by(500) {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: t as f64,
            duration_ms: Some(10000),
            since_ms: Some(500),
        });
    }
    p.handle(&Input::Tick { ms: 5000 });
    // The video stopped at the slide end before its own end; seek back and replay.
    p.handle(&Input::PlayerSeek { ms: 1000 });
    for t in (0..=4500).step_by(500) {
        p.handle(&Input::MediaTime {
            object: "v1".into(),
            at_ms: t as f64,
            duration_ms: Some(10000),
            since_ms: Some(500),
        });
    }
    p.handle(&Input::Tick { ms: 4000 });
    assert!(
        p.can_next(),
        "a video longer than the slide's exit window can never finish, trapping Next forever: {:?}",
        p.next_locked_reason()
    );
}

#[test]
fn hunt0220_b_seek_blocked_layer_traps_next() {
    // A visible layer disables the seekbar while a timed base video is missed.
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "hunt0220-b-layer-seek",
        "title": "Layer Blocks Seek",
        "player": { "seekbar": "free", "next_requires": { "kind": "videos_watched" } },
        "scenes": [{
            "id": "sc1",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Video",
                "duration_ms": 10000,
                "objects": [{
                    "id": "v1",
                    "timing": { "start_ms": 0, "end_ms": 4000 },
                    "kind": { "type": "video", "src": "assets/v1.mp4", "controls": "always" },
                    "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
                }],
                "layers": [{
                    "id": "lay",
                    "name": "Sheet",
                    "duration_ms": 10000,
                    "allow_seek": "no",
                    "objects": []
                }],
                "triggers": [{
                    "when": { "event": "timeline_starts" },
                    "action": { "action": "show_layer", "layer": "lay" }
                }]
            }, {
                "id": "s2",
                "title": "Next",
                "duration_ms": 5000,
                "objects": []
            }]
        }]
    });
    let c = Course::from_json(&json.to_string()).expect("course");
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    assert!(p.state().visible_layers.iter().any(|l| l == "lay"));

    // The 4 s video window passes without a click; the learner now tries to seek back.
    p.handle(&Input::Tick { ms: 5000 });
    let seek = p.handle(&Input::PlayerSeek { ms: 1000 });
    assert!(
        seek.iter().any(|e| matches!(e, Effect::Warning { .. })),
        "the layer refuses the seek: {seek:?}"
    );
    let click = p.handle(&Input::Click {
        object: "v1".into(),
    });
    assert!(
        click.iter().any(|e| matches!(e, Effect::Warning { .. })),
        "the video is off screen after its timing window: {click:?}"
    );
    assert!(
        p.can_next(),
        "Next holds because the runtime thinks the seekbar can seek back, but seeking is refused and the video can no longer be played: {:?}",
        p.next_locked_reason()
    );
}

#[test]
fn hunt0220_b_free_menu_skips_locked_slide() {
    // Default free navigation with a guarded video slide.
    let c = guarded_two_slide_course(
        serde_json::json!({
            "id": "v1",
            "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
            "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
        }),
        serde_json::json!({ "next_requires": { "kind": "videos_watched" } }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    assert!(!p.can_next(), "Next is locked before the video is watched");
    let fx = p.handle(&Input::Next);
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Warning { .. })),
        "Next is refused: {fx:?}"
    );
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("s1"));

    // The free slide menu (default navigation) opens the next slide anyway.
    p.handle(&Input::GoTo { slide: "s2".into() });
    assert_eq!(
        p.current_slide().map(|s| s.id.as_str()),
        Some("s1"),
        "the free outline must not let a learner walk past a locked slide without watching its videos"
    );
}

#[test]
fn hunt0220_b_master_video_false_warning() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "hunt0220-b-master",
        "title": "Master Video",
        "masters": [{
            "id": "m1",
            "title": "Master",
            "duration_ms": 10000,
            "objects": [{
                "id": "mv1",
                "kind": { "type": "video", "src": "assets/m.mp4" },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }]
        }],
        "scenes": [{
            "id": "sc1",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "master": "m1",
                "duration_ms": 10000,
                "objects": [],
                "player": { "next_requires": { "kind": "videos_watched" } }
            }]
        }]
    });
    let c = Course::from_json(&json.to_string()).expect("course");
    let issues = c.validate();
    let played = c.for_play();
    let mut p = Player::new(&played).expect("player");
    p.handle(&Input::Start);
    assert_eq!(
        p.next_locked_reason(),
        Some(coursecraft_logic::NextLockedReason::VideosWatched),
        "the master video is copied to the slide and holds Next"
    );
    assert!(
        !issues
            .iter()
            .any(|i| i.message.contains("has no video objects")),
        "validation falsely tells the author the slide has no videos and Next unlocks immediately: {issues:?}"
    );
}

#[test]
fn hunt0220_b_draw_slide_video_false_warning() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "hunt0220-b-draw",
        "title": "Draw Video",
        "banks": [{
            "id": "b1",
            "title": "Bank",
            "slides": [{
                "id": "bs1",
                "title": "Bank Q",
                "duration_ms": 10000,
                "objects": [{
                    "id": "bv1",
                    "kind": { "type": "video", "src": "assets/b.mp4", "autoplay": true },
                    "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
                }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Pick",
                    "choices": [
                        { "id": "a", "text": "A", "correct": true },
                        { "id": "b", "text": "B" }
                    ]
                }
            }]
        }],
        "scenes": [{
            "id": "sc1",
            "title": "Scene",
            "slides": [{
                "id": "draw",
                "title": "Draw",
                "duration_ms": 5000,
                "draw": { "bank": "b1", "count": 1 },
                "player": { "next_requires": { "kind": "videos_watched" } }
            }]
        }]
    });
    let c = Course::from_json(&json.to_string()).expect("course");
    let issues = c.validate();
    let played = c.for_play();
    let mut p = Player::new(&played).expect("player");
    p.handle(&Input::Start);
    assert_eq!(
        p.next_locked_reason(),
        Some(coursecraft_logic::NextLockedReason::VideosWatched),
        "the draw slide's override applies to the drawn question and its video holds Next"
    );
    assert!(
        !issues
            .iter()
            .any(|i| i.message.contains("has no video objects")),
        "validation falsely tells the author the draw slide has no videos and Next unlocks immediately: {issues:?}"
    );
}

#[test]
fn hunt0220_b_plain_video_false_unstartable_warning() {
    let c = guarded_two_slide_course(
        serde_json::json!({
            "id": "v1",
            "name": "Intro Video",
            "kind": { "type": "video", "src": "assets/v1.mp4" },
            "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
        }),
        serde_json::json!({ "next_requires": { "kind": "videos_watched" } }),
    );
    // The learner clicks the video (the player draws its play button) and it starts.
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    let fx = p.handle(&Input::Click {
        object: "v1".into(),
    });
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Media { object, op: MediaOp::Play } if object == "v1")),
        "clicking a plain video starts it: {fx:?}"
    );
    let issues = c.validate();
    assert!(
        !issues.iter().any(|i| {
            i.message.contains("Intro Video") && i.message.contains("cannot be started")
        }),
        "validation falsely says a click-to-play video cannot be started: {issues:?}"
    );
}
