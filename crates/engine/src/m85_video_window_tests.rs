//! M85 step s7: `object.set_media` `new_window` parameter, audio refusal, and undo/redo.

use coursecraft_course::ObjectKind;
use serde_json::json;

use crate::{EngineError, Session};

fn ok(s: &mut Session, cmd: &str, params: serde_json::Value) -> serde_json::Value {
    s.execute(cmd, &params)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn video_new_window(s: &Session, id: &str) -> bool {
    let slide = s.course.slide("slide1").expect("slide1");
    match &slide.object(id).expect("video object").0.kind {
        ObjectKind::Video { new_window, .. } => *new_window,
        other => panic!("expected video, got {other:?}"),
    }
}

#[test]
fn m85_s7_set_media_new_window_video_ok_audio_err_and_undo() {
    let reg_entry = crate::registry()
        .iter()
        .find(|c| c.id == "object.set_media")
        .expect("object.set_media in registry");
    assert!(
        reg_entry.params.contains("\"new_window\"?: bool"),
        "registry params must document new_window: {}",
        reg_entry.params
    );

    let mut s = Session::blank("M85 s7");
    let vid = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "video", "src": "clip.mp4", "autoplay": false },
            "frame": { "x": 10, "y": 10, "w": 320, "h": 180 }
        }),
    )["id"]
        .as_str()
        .expect("vid id")
        .to_owned();
    let aud = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "audio", "src": "voice.wav", "autoplay": false },
            "frame": { "x": 10, "y": 220, "w": 48, "h": 48 }
        }),
    )["id"]
        .as_str()
        .expect("aud id")
        .to_owned();

    assert!(!video_new_window(&s, &vid));

    let res = ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": vid, "new_window": true }),
    );
    assert_eq!(res["changed"], 1);
    assert!(video_new_window(&s, &vid));

    // Repeating the same value skips undo and reports changed == 0.
    let no_op = ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": vid, "new_window": true }),
    );
    assert_eq!(no_op["changed"], 0);

    // Undo restores `false` in one step (no-op didn't add an undo entry).
    ok(&mut s, "edit.undo", json!({}));
    assert!(!video_new_window(&s, &vid));

    // Redo restores `true`.
    ok(&mut s, "edit.redo", json!({}));
    assert!(video_new_window(&s, &vid));

    // Explicit false clears it back to false.
    let res = ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": vid, "new_window": false }),
    );
    assert_eq!(res["changed"], 1);
    assert!(!video_new_window(&s, &vid));

    // Audio refuses `new_window`.
    let err = s
        .execute(
            "object.set_media",
            &json!({ "slide": "slide1", "object": aud, "new_window": true }),
        )
        .expect_err("audio must refuse new_window");
    assert!(
        matches!(err, EngineError::BadParams { ref message, .. } if message.contains("new_window") && message.contains("video")),
        "unexpected error: {err}"
    );
}

#[test]
fn m91_t2_set_media_fades_loop_and_undo() {
    let mut s = Session::blank("M91 T2");
    let aud = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "audio", "src": "voice.wav", "autoplay": false },
            "frame": { "x": 10, "y": 10, "w": 48, "h": 48 }
        }),
    )["id"]
        .as_str()
        .expect("aud id")
        .to_owned();
    let vid = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "video", "src": "clip.mp4", "autoplay": false },
            "frame": { "x": 80, "y": 10, "w": 320, "h": 180 }
        }),
    )["id"]
        .as_str()
        .expect("vid id")
        .to_owned();

    // Set fade_in_ms, fade_out_ms, loop, and autoplay on Audio in one step.
    let res = ok(
        &mut s,
        "object.set_media",
        json!({
            "slide": "slide1",
            "object": aud,
            "fade_in_ms": 500,
            "fade_out_ms": 800,
            "loop": true,
            "autoplay": true
        }),
    );
    assert_eq!(res["changed"], 4);
    let slide = s.course.slide("slide1").expect("slide1");
    let ObjectKind::Audio {
        fade_in_ms,
        fade_out_ms,
        loop_playback,
        autoplay,
        ..
    } = &slide.object(&aud).expect("aud").0.kind
    else {
        panic!("expected audio");
    };
    assert_eq!(
        (*fade_in_ms, *fade_out_ms, *loop_playback, *autoplay),
        (500, 800, true, true)
    );

    // Undo restores all four fields in one step.
    ok(&mut s, "edit.undo", json!({}));
    let slide = s.course.slide("slide1").expect("slide1");
    let ObjectKind::Audio {
        fade_in_ms,
        fade_out_ms,
        loop_playback,
        autoplay,
        ..
    } = &slide.object(&aud).expect("aud").0.kind
    else {
        panic!("expected audio");
    };
    assert_eq!(
        (*fade_in_ms, *fade_out_ms, *loop_playback, *autoplay),
        (0, 0, false, false)
    );

    // Video accepts fade_in_ms, fade_out_ms, autoplay and loop.
    let res = ok(
        &mut s,
        "object.set_media",
        json!({
            "slide": "slide1",
            "object": vid,
            "fade_in_ms": 300,
            "fade_out_ms": 400,
            "loop": true,
            "autoplay": true
        }),
    );
    assert_eq!(res["changed"], 4);
}

#[test]
fn a_playback_rate_moves_the_end_of_the_bar_and_refuses_bad_values() {
    let mut s = Session::blank("Rate");
    let aud = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "audio", "src": "voice.mp3" },
            "frame": { "x": 0.0, "y": 0.0, "w": 60.0, "h": 60.0 },
            "timing": { "start_ms": 1000, "end_ms": 5000 }
        }),
    )["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let set = json!({ "slide": "slide1", "object": aud, "rate": 2.0, "file_duration_ms": 4000 });
    assert_eq!(ok(&mut s, "object.set_media", set.clone())["changed"], 1);
    let object = |s: &Session| {
        let slide = s.course.slide("slide1").expect("slide");
        slide.object(&aud).expect("audio").0.clone()
    };
    assert_eq!(object(&s).timing.end_ms, Some(3000));
    assert!(matches!(object(&s).kind, ObjectKind::Audio { rate, .. } if rate == 2.0));
    assert_eq!(ok(&mut s, "object.set_media", set)["changed"], 0);
    // A bar the author gave another end keeps it.
    ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": aud, "rate": 0.5, "file_duration_ms": 9000 }),
    );
    assert_eq!(object(&s).timing.end_ms, Some(3000));
    for bad in [0.0, 0.4, 2.1, -1.0] {
        assert!(
            s.execute(
                "object.set_media",
                &json!({ "slide": "slide1", "object": aud, "rate": bad }),
            )
            .is_err(),
            "rate {bad}"
        );
    }
}

fn video_controls(s: &Session, id: &str) -> coursecraft_course::VideoControls {
    let slide = s.course.slide("slide1").expect("slide1");
    match &slide.object(id).expect("video object").0.kind {
        ObjectKind::Video { controls, .. } => *controls,
        other => panic!("expected video, got {other:?}"),
    }
}

#[test]
fn m92_t4_set_media_controls_video_ok_audio_image_err_and_undo() {
    let reg_entry = crate::registry()
        .iter()
        .find(|c| c.id == "object.set_media")
        .expect("object.set_media in registry");
    assert!(
        reg_entry.params.contains("\"controls\"?:"),
        "registry params must document controls: {}",
        reg_entry.params
    );

    let mut s = Session::blank("M92 T4");
    let vid = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "video", "src": "clip.mp4", "autoplay": false },
            "frame": { "x": 10, "y": 10, "w": 320, "h": 180 }
        }),
    )["id"]
        .as_str()
        .expect("vid id")
        .to_owned();
    let aud = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "audio", "src": "voice.wav", "autoplay": false },
            "frame": { "x": 10, "y": 220, "w": 48, "h": 48 }
        }),
    )["id"]
        .as_str()
        .expect("aud id")
        .to_owned();
    let img = ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "image", "src": "pic.png", "alt": "pic" },
            "frame": { "x": 350, "y": 10, "w": 100, "h": 100 }
        }),
    )["id"]
        .as_str()
        .expect("img id")
        .to_owned();

    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::None
    );

    let res = ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": vid, "controls": "on_hover" }),
    );
    assert_eq!(res["changed"], 1);
    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::OnHover
    );

    let res = ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": vid, "controls": "always" }),
    );
    assert_eq!(res["changed"], 1);
    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::Always
    );

    // Undo restores `on_hover` in one step; undo again restores `none`.
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::OnHover
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::None
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::OnHover
    );

    let res = ok(
        &mut s,
        "object.set_media",
        json!({ "slide": "slide1", "object": vid, "controls": "none" }),
    );
    assert_eq!(res["changed"], 1);
    assert_eq!(
        video_controls(&s, &vid),
        coursecraft_course::VideoControls::None
    );

    // Audio and Image refuse `controls`.
    for (id, label) in [(&aud, "audio"), (&img, "image")] {
        let err = s
            .execute(
                "object.set_media",
                &json!({ "slide": "slide1", "object": id, "controls": "always" }),
            )
            .err()
            .unwrap_or_else(|| panic!("{label} must return Err"));
        assert!(
            matches!(err, EngineError::BadParams { ref message, .. } if message.contains("controls") && message.contains("video")),
            "{label}: unexpected error: {err}"
        );
    }
}

#[test]
fn background_audio_can_go_down_under_a_voice() {
    let mut s = Session::blank("Duck");
    assert!(
        s.execute("course.set_background_audio", &json!({ "duck_to": 0.3 }))
            .is_err(),
        "no background audio yet"
    );
    ok(
        &mut s,
        "course.set_background_audio",
        json!({ "src": "music.mp3", "duck_to": 0.3 }),
    );
    let level = |s: &Session| s.course.background_audio.as_ref().and_then(|a| a.duck_to);
    assert_eq!(level(&s), Some(0.3));
    ok(
        &mut s,
        "course.set_background_audio",
        json!({ "volume": 0.4 }),
    );
    assert_eq!(level(&s), Some(0.3));
    assert!(
        s.execute("course.set_background_audio", &json!({ "duck_to": 1.5 }))
            .is_err()
    );
    ok(
        &mut s,
        "course.set_background_audio",
        json!({ "duck_to": null }),
    );
    assert_eq!(level(&s), None);
}
