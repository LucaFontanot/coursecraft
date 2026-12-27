//! `next_requires: videos_watched` with what a video can do beside playing: another speed,
//! loops, another file per language, a file that is missing, a layer closed halfway. The
//! learner has to watch, and is never stuck.

use coursecraft_course::{Course, CourseLanguage, ObjectKind};
use coursecraft_logic::{Input, Player, decode_suspend, encode_suspend};
use serde_json::{Value as Json, json};

const LENGTH: f64 = 10_000.0;

fn film(id: &str, more: &Json) -> Json {
    let mut kind = json!({ "type": "video", "src": "video/en.mp4", "autoplay": true,
        "controls": "always" });
    for (key, value) in more.as_object().expect("fields") {
        kind[key] = value.clone();
    }
    json!({ "id": id, "kind": kind, "frame": { "x": 0, "y": 0, "w": 320, "h": 180 } })
}

fn button(id: &str) -> Json {
    json!({ "id": id, "kind": { "type": "button", "label": id },
        "frame": { "x": 400, "y": 0, "w": 100, "h": 40 } })
}

fn course(slide: Json) -> Course {
    let mut first = json!({ "id": "s1", "title": "One", "duration_ms": 60_000 });
    for (key, value) in slide.as_object().expect("fields") {
        first[key] = value.clone();
    }
    let json = json!({ "schema_version": 1, "id": "watch", "title": "Watch", "language": "en",
        "player": { "next_requires": { "kind": "videos_watched" } },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            first, { "id": "s2", "title": "Two", "duration_ms": 1000 } ] }] });
    Course::from_json(&json.to_string()).expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

/// The host plays the clip from `from` to `to` (times in the file) with `rate` file
/// milliseconds in one of the clock, and reports twice a second.
fn plays(player: &mut Player<'_>, id: &str, from: f64, to: f64, rate: f64) {
    let mut at_ms = from;
    loop {
        player.handle(&Input::MediaTime {
            object: id.into(),
            at_ms,
            duration_ms: Some(LENGTH as u64),
            since_ms: Some(500),
        });
        if at_ms >= to {
            return;
        }
        player.handle(&Input::Tick { ms: 500 });
        at_ms = (at_ms + 500.0 * rate).min(to);
    }
}

fn ends(player: &mut Player<'_>, id: &str) {
    player.handle(&Input::MediaEnded {
        object: id.into(),
        duration_ms: Some(LENGTH as u64),
        since_ms: Some(0),
    });
}

fn seeks(player: &mut Player<'_>, id: &str, ms: u64) {
    player.handle(&Input::VideoSeek {
        object: id.into(),
        ms,
        duration_ms: Some(LENGTH as u64),
    });
}

#[test]
fn a_video_the_author_plays_faster_is_watched_in_less_time() {
    for rate in [0.5, 2.0] {
        let course = course(json!({ "objects": [film("v", &json!({ "rate": rate }))] }));
        let mut player = started(&course);
        plays(&mut player, "v", 0.0, LENGTH * 0.8, rate);
        assert!(!player.can_next(), "{rate}");
        plays(&mut player, "v", LENGTH * 0.8, LENGTH, rate);
        ends(&mut player, "v");
        assert!(player.can_next(), "{rate}");
    }
}

#[test]
fn a_skip_does_not_count_at_another_speed() {
    let course = course(json!({ "objects": [film("v", &json!({ "rate": 2.0 }))] }));
    let mut player = started(&course);
    plays(&mut player, "v", 0.0, 2000.0, 2.0);
    seeks(&mut player, "v", 4500);
    plays(&mut player, "v", 9000.0, LENGTH, 2.0);
    ends(&mut player, "v");
    assert!(!player.can_next());
}

#[test]
fn a_looping_video_skipped_in_one_round_is_watched_in_the_next() {
    let course = course(json!({ "objects": [film("v", &json!({ "loop": true }))] }));
    let mut player = started(&course);
    plays(&mut player, "v", 0.0, 1000.0, 1.0);
    seeks(&mut player, "v", 9000);
    plays(&mut player, "v", 9000.0, LENGTH, 1.0);
    ends(&mut player, "v");
    assert!(player.is_media_playing("v"));
    assert!(!player.can_next(), "most of it was skipped");
    plays(&mut player, "v", 0.0, LENGTH, 1.0);
    ends(&mut player, "v");
    assert!(player.can_next());
}

/// `course` in Italian, with a file of its own for each video.
fn italian(course: &Course) -> Course {
    let mut other = course.clone();
    other.language = Some("it".to_owned());
    other.languages.clear();
    for object in &mut other.scenes[0].slides[0].objects {
        if let ObjectKind::Video { src, .. } = &mut object.kind {
            *src = "video/it.mp4".to_owned();
        }
    }
    other
}

fn in_two_languages() -> Course {
    let mut course = course(json!({ "objects": [film("v", &json!({}))] }));
    course.languages = vec![CourseLanguage::new("it")];
    course
}

#[test]
fn the_clip_of_another_language_is_watched_from_its_beginning() {
    let main = in_two_languages();
    let other = italian(&main);
    let mut player = started(&main);
    plays(&mut player, "v", 0.0, 8000.0, 1.0);
    player.change_language(&other).expect("language");
    assert!(!player.can_next());
    plays(&mut player, "v", 0.0, 1000.0, 1.0);
    seeks(&mut player, "v", 9000);
    plays(&mut player, "v", 9000.0, LENGTH, 1.0);
    ends(&mut player, "v");
    assert!(
        !player.can_next(),
        "the other file does not count for this one"
    );
    seeks(&mut player, "v", 0);
    player.handle(&Input::VideoPlayPause { object: "v".into() });
    plays(&mut player, "v", 0.0, LENGTH, 1.0);
    ends(&mut player, "v");
    assert!(player.can_next());

    // Watched is watched, in the other language and after a break.
    player.change_language(&main).expect("language");
    assert!(player.can_next());
    let text = encode_suspend(&main, player.state());
    let state = decode_suspend(&main, &text).expect("progress");
    let mut player = Player::resume(&main, state).expect("resume");
    player.handle(&Input::Start);
    assert!(player.can_next());
}

#[test]
fn a_file_missing_in_one_language_locks_nobody_in_and_the_other_file_is_watched() {
    let main = in_two_languages();
    let other = italian(&main);
    let mut player = started(&main);
    player.handle(&Input::MediaFailed { object: "v".into() });
    assert!(player.can_next() && player.media_failed("v"));
    player.change_language(&other).expect("language");
    assert!(!player.can_next() && !player.media_failed("v"));
    player.handle(&Input::MediaFailed { object: "v".into() });
    assert!(player.can_next());
}

#[test]
fn a_layer_closed_halfway_frees_next_and_holds_it_again_when_it_opens() {
    let on_click = |object: &str, action: &str| {
        json!({ "when": { "event": "click", "object": object },
            "action": { "action": action, "layer": "more" } })
    };
    let course = course(json!({
        "objects": [button("open")],
        "triggers": [on_click("open", "show_layer"), on_click("close", "hide_layer")],
        "layers": [{ "id": "more", "name": "More", "duration_ms": 60_000,
            "objects": [film("v", &json!({})), button("close")] }]
    }));
    let mut player = started(&course);
    let click = |player: &mut Player<'_>, id: &str| {
        player.handle(&Input::Click { object: id.into() });
    };
    assert!(player.can_next());
    click(&mut player, "open");
    plays(&mut player, "v", 0.0, 5000.0, 1.0);
    assert!(!player.can_next());
    assert_eq!(
        player.video_to_watch().map(|video| video.id.as_str()),
        Some("v")
    );
    click(&mut player, "close");
    assert!(player.can_next());
    click(&mut player, "open");
    assert!(!player.can_next());
    plays(&mut player, "v", 0.0, LENGTH, 1.0);
    ends(&mut player, "v");
    assert!(player.can_next());
}
