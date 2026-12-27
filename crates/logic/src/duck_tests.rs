//! The background audio's level under a voice.

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Input, Player};

fn course(duck_to: Json) -> Course {
    let clip = |id: &str, kind: &str, autoplay: bool| {
        json!({
            "id": id,
            "kind": { "type": kind, "src": format!("{id}.mp4"), "autoplay": autoplay },
            "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
        })
    };
    let mut background = json!({ "src": "music.mp3" });
    if !duck_to.is_null() {
        background["duck_to"] = duck_to;
    }
    let raw = json!({
        "schema_version": 1, "id": "duck", "title": "Duck",
        "background_audio": background,
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            {
                "id": "s1", "title": "One", "duration_ms": 60000,
                "objects": [clip("voice", "audio", true), clip("film", "video", false)]
            },
            { "id": "s2", "title": "Two", "duration_ms": 60000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn wait(player: &mut Player<'_>, ms: u32) {
    for _ in 0..ms / 20 {
        player.handle(&Input::Tick { ms: 20 });
    }
}

fn ended(player: &mut Player<'_>, id: &str) {
    player.handle(&Input::MediaEnded {
        object: id.into(),
        since_ms: None,
        duration_ms: None,
    });
}

#[test]
fn the_level_goes_down_under_a_voice_and_comes_back() {
    let course = course(json!(0.25));
    let mut player = started(&course);
    assert!((player.background_level() - 1.0).abs() < 0.001);
    assert!(player.next_wake_ms().is_some_and(|ms| ms <= 33));
    wait(&mut player, 100);
    let on_the_way = player.background_level();
    assert!(on_the_way < 1.0 && on_the_way > 0.25, "{on_the_way}");
    wait(&mut player, 1000);
    assert!((player.background_level() - 0.25).abs() < 0.001);
    ended(&mut player, "voice");
    wait(&mut player, 1500);
    assert!((player.background_level() - 1.0).abs() < 0.001);
}

#[test]
fn it_stays_down_until_the_last_of_several_clips_stops() {
    let course = course(json!(0.0));
    let mut player = started(&course);
    player.handle(&Input::VideoPlayPause {
        object: "film".into(),
    });
    wait(&mut player, 1000);
    ended(&mut player, "voice");
    wait(&mut player, 2000);
    assert!(player.background_level() < 0.001, "the video still plays");
    player.handle(&Input::VideoToggleMute {
        object: "film".into(),
    });
    wait(&mut player, 2000);
    assert!((player.background_level() - 1.0).abs() < 0.001, "muted");
}

#[test]
fn a_pause_and_another_slide_bring_it_back() {
    let course = course(json!(0.5));
    let mut player = started(&course);
    wait(&mut player, 1000);
    player.handle(&Input::PlayerPause);
    wait(&mut player, 2000);
    assert!((player.background_level() - 1.0).abs() < 0.001);
    player.handle(&Input::PlayerResume);
    wait(&mut player, 1000);
    assert!((player.background_level() - 0.5).abs() < 0.001);
    player.handle(&Input::Next);
    wait(&mut player, 2000);
    assert!((player.background_level() - 1.0).abs() < 0.001);
}

#[test]
fn without_the_setting_it_never_moves() {
    let course = course(Json::Null);
    let mut player = started(&course);
    wait(&mut player, 1000);
    assert!((player.background_level() - 1.0).abs() < f32::EPSILON);
    assert_eq!(player.background_level_wake_ms(), None);
}

#[test]
fn a_clip_that_could_not_be_loaded_does_not_hold_it_down() {
    // A sound on the slide, a video on a layer, and a sound on a lightbox.
    let clip = |id: &str, kind: &str| {
        json!({
            "id": id, "kind": { "type": kind, "src": format!("{id}.mp4"), "autoplay": true },
            "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
        })
    };
    let raw = json!({
        "schema_version": 1, "id": "duck", "title": "Duck",
        "background_audio": { "src": "music.mp3", "duck_to": 0.25 },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            {
                "id": "s1", "title": "One", "duration_ms": 60000,
                "objects": [clip("voice", "audio")],
                "layers": [{ "id": "l1", "name": "L", "objects": [clip("film", "video")] }],
                "triggers": [
                    { "when": { "event": "timeline_starts" },
                      "action": { "action": "show_layer", "layer": "l1" } },
                    { "when": { "event": "key_pressed", "key": "a" },
                      "action": { "action": "lightbox_slide", "slide": "s2" } }
                ]
            },
            { "id": "s2", "title": "Two", "duration_ms": 60000,
              "objects": [clip("late", "audio")] }
        ] }]
    });
    let course = Course::from_json(&raw.to_string()).expect("course");
    let mut player = started(&course);
    let fail = |player: &mut Player<'_>, id: &str| {
        player.handle(&Input::MediaFailed { object: id.into() });
        assert!(player.media_failed(id), "{id}");
        wait(player, 2000);
    };
    assert!(player.is_media_playing("voice") && player.is_media_playing("film"));
    fail(&mut player, "voice");
    assert!((player.background_level() - 0.25).abs() < 0.001, "the film");
    fail(&mut player, "film");
    assert!((player.background_level() - 1.0).abs() < 0.001);

    player.handle(&Input::KeyPressed { key: "a".into() });
    assert!(player.lightbox_open() && player.is_media_playing("late"));
    wait(&mut player, 1000);
    assert!((player.background_level() - 0.25).abs() < 0.001);
    fail(&mut player, "late");
    assert!((player.background_level() - 1.0).abs() < 0.001);

    // It plays after all.
    player.handle(&Input::MediaTime {
        object: "late".into(),
        at_ms: 100.0,
        since_ms: None,
        duration_ms: None,
    });
    assert!(!player.media_failed("late"));
    wait(&mut player, 1000);
    assert!((player.background_level() - 0.25).abs() < 0.001);
}
