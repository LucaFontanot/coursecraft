//! `next_requires: media_ends`: Next is held until the slide's videos have played.

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player, decode_suspend, encode_suspend};

fn video(id: &str, autoplay: bool) -> Json {
    json!({
        "id": id,
        "kind": { "type": "video", "src": "clip.mp4", "autoplay": autoplay, "controls": "always" },
        "frame": { "x": 0, "y": 0, "w": 320, "h": 180 }
    })
}

/// s1 with `objects`, then a slide without a video, then a last slide.
fn course(objects: Json) -> Course {
    let course = json!({
        "schema_version": 1,
        "id": "watch",
        "title": "Watch",
        "player": { "next_requires": { "kind": "media_ends" } },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 10000, "objects": objects },
            { "id": "s2", "title": "Two", "duration_ms": 10000 },
            { "id": "s3", "title": "Three", "duration_ms": 10000 }
        ] }]
    });
    Course::from_json(&course.to_string()).expect("valid course")
}

fn started(c: &Course) -> Player<'_> {
    let mut p = Player::new(c).expect("player");
    p.handle(&Input::Start);
    p
}

fn play(p: &mut Player<'_>, id: &str) {
    p.handle(&Input::VideoPlayPause { object: id.into() });
}

fn at(p: &mut Player<'_>, id: &str, at_ms: f64) {
    p.handle(&Input::MediaTime {
        object: id.into(),
        at_ms,
    });
}

fn seek(p: &mut Player<'_>, id: &str, ms: u64) {
    p.handle(&Input::VideoSeek {
        object: id.into(),
        ms,
        duration_ms: Some(60_000),
    });
}

fn end(p: &mut Player<'_>, id: &str) {
    p.handle(&Input::MediaEnded { object: id.into() });
}

#[test]
fn next_waits_until_every_video_has_ended() {
    let c = course(json!([video("a", true), video("b", false)]));
    let mut p = started(&c);
    assert!(p.next_waits_for_videos());
    assert!(!p.can_next());
    let fx = p.handle(&Input::Next);
    assert!(
        fx.iter().any(|e| matches!(e, Effect::Warning { .. })),
        "{fx:?}"
    );
    end(&mut p, "a");
    assert!(!p.can_next(), "b has not played");
    play(&mut p, "b");
    end(&mut p, "b");
    assert!(p.can_next());
    p.handle(&Input::Next);
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("s2"));
}

#[test]
fn a_looping_video_counts_after_its_first_round() {
    let mut looping = video("a", true);
    looping["kind"]["loop"] = json!(true);
    let c = course(json!([looping]));
    let mut p = started(&c);
    assert!(!p.can_next());
    end(&mut p, "a");
    assert!(p.is_media_playing("a"), "the next round plays");
    assert!(p.can_next());
}

#[test]
fn a_slide_without_a_video_is_not_held() {
    let c = course(json!([{
        "id": "sound",
        "kind": { "type": "audio", "src": "voice.mp3", "autoplay": true }
        , "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
    }]));
    assert!(started(&c).can_next());
}

#[test]
fn a_seek_to_the_end_does_not_count_as_watched() {
    let c = course(json!([video("a", true)]));
    let mut p = started(&c);
    at(&mut p, "a", 3000.0);
    // To the known end: the runtime ends the clip itself.
    seek(&mut p, "a", 60_000);
    assert!(!p.can_next());

    // Close to the end, and the host ends it.
    let mut p = started(&c);
    at(&mut p, "a", 3000.0);
    seek(&mut p, "a", 55_000);
    at(&mut p, "a", 56_000.0);
    end(&mut p, "a");
    assert!(!p.can_next());

    // Playing it again from the start counts.
    play(&mut p, "a");
    end(&mut p, "a");
    assert!(p.can_next());
}

#[test]
fn seeking_back_into_the_played_part_keeps_the_run() {
    let c = course(json!([video("a", true)]));
    let mut p = started(&c);
    at(&mut p, "a", 20_000.0);
    seek(&mut p, "a", 5_000);
    at(&mut p, "a", 20_100.0); // sent before the seek landed
    at(&mut p, "a", 5_100.0);
    seek(&mut p, "a", 20_000);
    end(&mut p, "a");
    assert!(p.can_next());
}

#[test]
fn undoing_a_skip_counts_again() {
    let c = course(json!([video("a", true)]));
    let mut p = started(&c);
    at(&mut p, "a", 10_000.0);
    seek(&mut p, "a", 50_000);
    at(&mut p, "a", 50_500.0);
    seek(&mut p, "a", 10_000);
    at(&mut p, "a", 10_200.0);
    end(&mut p, "a");
    assert!(p.can_next());
}

#[test]
fn seeking_the_slide_past_the_video_does_not_count() {
    let mut timed = video("a", true);
    timed["timing"] = json!({ "start_ms": 1000, "end_ms": 6000 });
    let c = course(json!([timed]));

    let mut p = started(&c);
    p.handle(&Input::PlayerSeek { ms: 9000 });
    assert!(!p.can_next());

    // Left alone, the video plays for as long as the slide shows it.
    let mut p = started(&c);
    p.handle(&Input::Tick { ms: 2000 });
    assert!(!p.can_next());
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next());
}

#[test]
fn hidden_and_layer_videos_do_not_hold_next() {
    let mut hidden = video("a", true);
    hidden["initial_state"] = json!("hidden");
    let mut c = course(json!([hidden]));
    assert!(started(&c).can_next());

    let layer: coursecraft_course::Layer = serde_json::from_value(json!({
        "id": "more", "name": "More", "objects": [video("b", false)]
    }))
    .expect("layer");
    c.scenes[0].slides[1].layers.push(layer);
    let mut p = started(&c);
    p.handle(&Input::Next);
    assert!(p.can_next());
}

#[test]
fn a_watched_video_stays_watched_on_return_and_after_a_resume() {
    let c = course(json!([video("a", true)]));
    let mut p = started(&c);
    let before = encode_suspend(&c, p.state());
    end(&mut p, "a");
    let saved = encode_suspend(&c, p.state());
    assert_ne!(before, saved);

    p.handle(&Input::Next);
    p.handle(&Input::Previous);
    assert!(p.can_next(), "watched on an earlier visit");

    let state = decode_suspend(&c, &saved).expect("decode");
    assert_eq!(state.videos_watched, p.state().videos_watched);
    let mut p = Player::resume(&c, state).expect("resume");
    p.handle(&Input::Start);
    assert!(p.can_next());

    let state = decode_suspend(&c, &before).expect("decode");
    let mut p = Player::resume(&c, state).expect("resume");
    p.handle(&Input::Start);
    assert!(!p.can_next());
}

#[test]
fn other_rules_record_nothing() {
    let mut c = course(json!([video("a", true)]));
    c.player.next_requires = coursecraft_course::NextRequirement::Nothing;
    let mut p = started(&c);
    let before = encode_suspend(&c, p.state());
    end(&mut p, "a");
    assert!(p.state().videos_watched.is_empty());
    assert_eq!(encode_suspend(&c, p.state()), before);
}

#[test]
fn a_video_that_cannot_be_loaded_does_not_hold_next() {
    let c = course(json!([video("a", true), video("b", true)]));
    let mut p = started(&c);
    let fx = p.handle(&Input::MediaFailed { object: "a".into() });
    assert!(fx.is_empty(), "{fx:?}");
    assert!(!p.can_next(), "b still has to play");
    end(&mut p, "b");
    assert!(p.can_next());
    assert!(
        !p.state().videos_watched["s1"].contains("a"),
        "it was not watched"
    );
    // Hosts rebuild the player every frame.
    let p = Player::resume(&c, p.into_state()).expect("same state");
    assert!(p.can_next());
}

#[test]
fn a_video_that_plays_after_a_retry_holds_next_again() {
    let c = course(json!([video("a", true)]));
    let mut p = started(&c);
    p.handle(&Input::MediaFailed { object: "a".into() });
    assert!(p.can_next());
    at(&mut p, "a", 200.0);
    assert!(!p.can_next());
    end(&mut p, "a");
    assert!(p.can_next());
}

#[test]
fn a_watched_video_is_an_effect_once() {
    let c = course(json!([video("a", true)]));
    let mut p = started(&c);
    let watched = |fx: &[Effect]| {
        fx.iter()
            .filter(|e| matches!(e, Effect::VideoWatched { slide, object } if slide == "s1" && object == "a"))
            .count()
    };
    let fx = p.handle(&Input::MediaEnded { object: "a".into() });
    assert_eq!(watched(&fx), 1);
    play(&mut p, "a");
    let fx = p.handle(&Input::MediaEnded { object: "a".into() });
    assert_eq!(watched(&fx), 0);
}

#[test]
fn a_skipped_video_that_cannot_be_played_again_does_not_hold_next() {
    let mut timed = video("a", true);
    timed["timing"] = json!({ "start_ms": 0, "end_ms": 6000 });
    for (locked, bar, free_after) in [
        (false, true, false),
        (true, true, true),
        (false, false, true),
    ] {
        let mut c = course(json!([timed.clone()]));
        if locked {
            c.player.seekbar = coursecraft_course::SeekbarBehaviour::Locked;
        }
        c.player.show_bar = bar;
        let mut p = started(&c);
        seek(&mut p, "a", 50_000);
        p.handle(&Input::Tick { ms: 2000 });
        assert!(!p.can_next(), "still on the slide");
        p.handle(&Input::Tick { ms: 5000 });
        assert_eq!(p.can_next(), free_after, "locked {locked}, bar {bar}");
    }
}

#[test]
fn an_action_that_moves_the_timeline_past_the_video_does_not_count() {
    let mut c = course(json!([video("a", true), {
        "id": "skip",
        "kind": { "type": "button", "label": "Skip" },
        "frame": { "x": 0, "y": 200, "w": 90, "h": 40 }
    }]));
    c.scenes[0].slides[0].triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "click", "object": "skip" },
            "action": { "action": "seek_timeline", "ms": 9000 }
        }))
        .expect("trigger"),
    );
    let mut p = started(&c);
    at(&mut p, "a", 1000.0);
    p.handle(&Input::Click {
        object: "skip".into(),
    });
    at(&mut p, "a", 9100.0);
    end(&mut p, "a");
    assert!(!p.can_next());
}
