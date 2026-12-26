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
fn legacy_image_quality_argument_is_not_accepted() {
    let mut session = Session::new(hello_course());
    assert!(
        session
            .execute(
                "course.set_publish_settings",
                &json!({ "image_quality": 60 }),
            )
            .is_err(),
        "picture quality is set through `output` now"
    );
    assert!(session.course.editor.last_publish.is_none());
}

#[test]
fn new_course_defaults_to_high() {
    use coursecraft_codecs::{OutputQuality, Preset};
    let session = Session::new_course("New");
    assert!(
        Session::blank("Fixture")
            .course
            .editor
            .last_publish
            .is_none(),
        "the blank fixture stays Original"
    );
    let lp = session
        .course
        .editor
        .last_publish
        .as_ref()
        .expect("new courses carry publish settings");
    assert_eq!(lp.output, Some(OutputQuality::preset(Preset::High)));
    assert_eq!(lp.image_quality, None);
    assert_eq!(lp.standard, "scorm12");
    let json = session.course.to_json().expect("json");
    let back = Course::from_json(&json).expect("reload");
    assert_eq!(
        back.editor
            .last_publish
            .map(|p| p.effective_output().preset),
        Some(Preset::High)
    );
    // A loaded course without settings stays Original.
    assert!(hello_course().editor.last_publish.is_none());
}

#[test]
fn set_publish_settings_output_round_trips_and_undoes() {
    use coursecraft_codecs::{OutputQuality, Preset};
    let mut session = Session::new(hello_course());
    let standard = serde_json::to_value(OutputQuality::preset(Preset::Standard)).expect("json");
    let res = session
        .execute(
            "course.set_publish_settings",
            &json!({ "output": standard }),
        )
        .expect("set output");
    assert_eq!(res["last_publish"]["output"], standard);
    let lp = session.course.editor.last_publish.clone().expect("saved");
    assert_eq!(lp.output, Some(OutputQuality::preset(Preset::Standard)));
    assert_eq!(lp.effective_output().matched_preset(), Preset::Standard);

    let reloaded = Course::from_json(&session.course.to_json().expect("json")).expect("reload");
    assert_eq!(reloaded.editor.last_publish, Some(lp));

    let pictures_q0 = json!({ "preset": "custom",
        "pictures": { "codec": "jpeg", "quality": 0, "max_side": "original" },
        "video": { "codec": "original", "quality": "high", "max_height": null },
        "audio": { "codec": "original", "bitrate_kbps": 160, "channels": "keep", "sample_rate": null } });
    let audio_0k = json!({ "preset": "custom",
        "pictures": { "codec": "jpeg", "quality": 80, "max_side": "original" },
        "video": { "codec": "original", "quality": "high", "max_height": null },
        "audio": { "codec": "aac", "bitrate_kbps": 0, "channels": "keep", "sample_rate": null } });
    for bad in [
        json!("high"),
        json!({ "preset": "high" }),
        pictures_q0,
        audio_0k,
    ] {
        assert!(
            session
                .execute("course.set_publish_settings", &json!({ "output": bad }))
                .is_err(),
            "{bad} must be refused"
        );
    }

    session.undo().expect("undo");
    assert!(session.course.editor.last_publish.is_none());
    session.redo().expect("redo");
    assert_eq!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .and_then(|p| p.output),
        Some(OutputQuality::preset(Preset::Standard))
    );

    session
        .execute("course.set_publish_settings", &json!({ "output": null }))
        .expect("clear output");
    assert_eq!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .map(coursecraft_course::PublishSettings::effective_output),
        Some(OutputQuality::default())
    );
}

#[test]
fn set_output_clears_legacy_image_quality() {
    use coursecraft_codecs::{OutputQuality, Preset};
    let mut session = Session::new(hello_course());
    // An older file may still carry the legacy field.
    session.course.editor.last_publish = Some(coursecraft_course::PublishSettings {
        standard: "scorm12".into(),
        image_quality: Some(60),
        ..Default::default()
    });
    let high = serde_json::to_value(OutputQuality::preset(Preset::High)).expect("json");
    session
        .execute("course.set_publish_settings", &json!({ "output": high }))
        .expect("set output");
    let lp = session.course.editor.last_publish.clone().expect("saved");
    assert_eq!(lp.image_quality, None);
    assert!(
        !session
            .course
            .to_json()
            .expect("json")
            .contains("image_quality"),
        "new files never write image_quality"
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

#[test]
fn works_offline_is_set_undone_and_kept_by_the_publish_button() {
    let mut session = Session::new(hello_course());
    session
        .execute("course.set_publish_settings", &json!({ "offline": true }))
        .expect("offline");
    session
        .execute(
            "view.set",
            &json!({ "last_publish": { "standard": "web" } }),
        )
        .expect("publish button");
    let settings = session.course.editor.last_publish.clone().expect("saved");
    assert!(settings.offline);
    assert_eq!(settings.standard, "web");
    assert!(
        session
            .execute("course.set_publish_settings", &json!({ "offline": "yes" }))
            .is_err()
    );
    session
        .execute("course.set_publish_settings", &json!({ "offline": false }))
        .expect("off");
    let saved = session.course.to_json().expect("json");
    assert!(!saved.contains("\"offline\""), "omitted when off");
    session.undo().expect("undo");
    assert!(
        session
            .course
            .editor
            .last_publish
            .as_ref()
            .is_some_and(|p| p.offline)
    );
}
