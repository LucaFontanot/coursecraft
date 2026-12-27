use coursecraft_course::{Course, Severity};

#[test]
fn m112_f7_15_drawn_question_master_video_uses_bank_slide_triggers() {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "f7-15-course",
        "title": "Master Bank Video",
        "masters": [{
            "id": "m1",
            "title": "Video Master",
            "objects": [{
                "id": "mv",
                "initial_state": "disabled",
                "kind": { "type": "video", "src": "assets/mv.mp4", "autoplay": false },
                "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
            }],
            "triggers": []
        }],
        "banks": [{
            "id": "b1",
            "title": "Bank",
            "slides": [{
                "id": "bs1",
                "title": "Bank Slide",
                "master": "m1",
                "objects": [],
                "triggers": [{
                    "when": { "event": "timeline_starts" },
                    "action": { "action": "play_media", "object": "mv" }
                }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Q?",
                    "points": 10,
                    "attempts": 1,
                    "choices": [
                        { "id": "a", "text": "Yes", "correct": true },
                        { "id": "b", "text": "No", "correct": false }
                    ]
                }
            }]
        }],
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [{
                "id": "draw1",
                "title": "Draw",
                "player": { "next_requires": { "kind": "videos_watched" } },
                "objects": [],
                "draw": { "bank": "b1", "count": 1 }
            }]
        }]
    });
    let course = Course::from_json(&json.to_string()).expect("course");
    let draw_slide = &course.scenes[0].slides[0];
    let gvs = course.guard_videos_for_slide(draw_slide);
    assert_eq!(gvs.len(), 1);
    assert_eq!(gvs[0].owner.id, "m1");
    assert_eq!(
        gvs[0].trigger_owner.id, "bs1",
        "master video on a bank slide must use the bank slide as trigger_owner"
    );
    let warnings: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Warning && i.message.contains("mv"))
        .collect();
    assert!(
        warnings.is_empty(),
        "PlayMedia trigger on bs1 must suppress the unstartable warning: {warnings:?}"
    );
}
