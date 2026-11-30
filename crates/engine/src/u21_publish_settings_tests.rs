use coursecraft_course::{Course, LmsStatus};
use serde_json::json;

use crate::Session;

fn hello_course() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    Course::from_json(json).expect("hello course")
}

#[test]
fn course_set_publish_settings_updates_lms_status_and_is_undoable() {
    let mut session = Session::new(hello_course());
    assert!(session.course.editor.last_publish.is_none());

    session
        .execute(
            "course.set_publish_settings",
            &json!({ "lms_status": "passed_failed" }),
        )
        .expect("set lms_status");

    let lp = session
        .course
        .editor
        .last_publish
        .as_ref()
        .expect("last_publish populated");
    assert_eq!(lp.lms_status, LmsStatus::PassedFailed);
    assert_eq!(lp.standard, "scorm12");

    session.undo().expect("undo set_publish_settings");
    assert!(session.course.editor.last_publish.is_none());

    session.redo().expect("redo set_publish_settings");
    assert_eq!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .map(|p| p.lms_status),
        Some(LmsStatus::PassedFailed)
    );
}

#[test]
fn course_set_publish_settings_rejects_empty_params() {
    let mut session = Session::new(hello_course());
    let err = session
        .execute("course.set_publish_settings", &json!({}))
        .expect_err("empty params must fail");
    assert!(!err.to_string().is_empty());
}

#[test]
fn course_set_publish_settings_sets_and_clears_image_quality() {
    let mut session = Session::new(hello_course());
    session
        .execute(
            "course.set_publish_settings",
            &json!({ "image_quality": 60 }),
        )
        .expect("set quality");
    let saved = session.course.editor.last_publish.clone().expect("saved");
    assert_eq!(saved.image_quality, Some(60));
    assert_eq!(saved.standard, "scorm12", "the standard keeps its default");

    for bad in [json!(5), json!(101), json!("high"), json!(-1)] {
        assert!(
            session
                .execute(
                    "course.set_publish_settings",
                    &json!({ "image_quality": bad })
                )
                .is_err(),
            "{bad} must be refused"
        );
    }
    assert_eq!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .and_then(|p| p.image_quality),
        Some(60)
    );

    session
        .execute(
            "course.set_publish_settings",
            &json!({ "image_quality": null }),
        )
        .expect("clear quality");
    assert_eq!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .and_then(|p| p.image_quality),
        None
    );
    session.undo().expect("undo");
    assert_eq!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .and_then(|p| p.image_quality),
        Some(60)
    );
}

#[test]
fn course_set_player_sets_the_course_image_and_layout() {
    let mut session = Session::new(hello_course());
    session
        .execute(
            "course.set_player",
            &json!({ "cover": "cover.jpg", "layout": "sidebar" }),
        )
        .expect("set cover and layout");
    assert_eq!(session.course.player.cover.as_deref(), Some("cover.jpg"));
    assert_eq!(
        session.course.player.layout,
        coursecraft_course::PlayerLayout::Sidebar
    );
    let saved = session.course.to_json().expect("json");
    assert!(
        saved.contains("\"cover\": \"cover.jpg\"") && saved.contains("\"layout\": \"sidebar\"")
    );

    for bad in [
        json!({ "cover": "../escape.png" }),
        json!({ "cover": "notes.txt" }),
        json!({ "cover": 3 }),
        json!({ "layout": "floating" }),
    ] {
        assert!(
            session.execute("course.set_player", &bad).is_err(),
            "{bad} must be refused"
        );
    }

    session
        .execute(
            "course.set_player",
            &json!({ "cover": null, "layout": "classic" }),
        )
        .expect("clear");
    assert!(session.course.player.cover.is_none());
    let saved = session.course.to_json().expect("json");
    assert!(
        !saved.contains("\"layout\"") && !saved.contains("\"cover\""),
        "defaults are omitted"
    );
    session.undo().expect("undo");
    assert_eq!(session.course.player.cover.as_deref(), Some("cover.jpg"));
}

#[test]
fn course_set_theme_sets_the_player_mode_and_rejects_unknown_ones() {
    let mut session = Session::new(hello_course());
    session
        .execute("course.set_theme", &json!({ "player_mode": "light" }))
        .expect("light");
    assert_eq!(
        session.course.theme.player.mode,
        coursecraft_course::ChromeMode::Light
    );
    assert!(
        session
            .execute("course.set_theme", &json!({ "player_mode": "sepia" }))
            .is_err()
    );
    assert_eq!(
        session.course.theme.player.mode,
        coursecraft_course::ChromeMode::Light
    );
}
