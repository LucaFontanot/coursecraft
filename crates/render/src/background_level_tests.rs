//! The background audio's level reaches the backend at every start of the track.

use std::sync::Arc;

use coursecraft_course::{BACKGROUND_AUDIO_ID, Course};
use coursecraft_logic::{Input, Player};
use coursecraft_playback::{MediaFailure, NullBackend};

use crate::media::{MediaFetch, MediaSource};
use crate::media_driver::MediaDriver;

const COURSE: &str = r#"{
  "schema_version": 1, "id": "level", "title": "Level",
  "background_audio": { "src": "music.mp3", "duck_to": 0.25 },
  "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
    "id": "s1", "title": "One", "duration_ms": 60000,
    "objects": [{
      "id": "voice",
      "kind": { "type": "audio", "src": "voice.mp3", "autoplay": true },
      "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
    }]
  }] }]
}"#;

struct Files;

impl MediaSource for Files {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Ready(Arc::from([1u8, 2, 3].as_slice()))
    }
}

fn wait(player: &mut Player<'_>, driver: &mut MediaDriver, ms: u32) {
    for _ in 0..ms / 20 {
        player.handle(&Input::Tick { ms: 20 });
        for input in driver.media_time_inputs(player, 20) {
            player.handle(&input);
        }
    }
}

fn near(gain: Option<f32>, level: f32) -> bool {
    gain.is_some_and(|gain| (gain - level).abs() < 0.001)
}

#[test]
fn the_track_loops_at_the_lowered_level() {
    let course = Course::from_json(COURSE).expect("course");
    let mut player = Player::new(&course).expect("player");
    let backend = NullBackend::new();
    let mut driver = MediaDriver::new().with_backend(Box::new(backend.clone()));
    let effects = player.handle(&Input::Start);
    driver.apply(&player, &effects, Some(&Files));
    assert!(near(backend.fade_gain(BACKGROUND_AUDIO_ID), 1.0));
    wait(&mut player, &mut driver, 1000);
    assert!(near(backend.fade_gain(BACKGROUND_AUDIO_ID), 0.25));

    let effects = player.handle(&Input::MediaEnded {
        object: BACKGROUND_AUDIO_ID.to_owned(),
        since_ms: None,
        duration_ms: None,
    });
    assert!(!effects.is_empty(), "it plays again");
    driver.apply(&player, &effects, Some(&Files));
    assert!(near(backend.fade_gain(BACKGROUND_AUDIO_ID), 0.25));
}

#[test]
fn a_sound_that_plays_after_a_retry_lowers_the_track_again() {
    let course = Course::from_json(COURSE).expect("course");
    let mut player = Player::new(&course).expect("player");
    let backend = NullBackend::new();
    let mut driver = MediaDriver::new().with_backend(Box::new(backend.clone()));
    driver.set_hold_failures(true);
    let effects = player.handle(&Input::Start);
    driver.apply(&player, &effects, Some(&Files));
    backend.mark_failed("voice", MediaFailure::LoadFailed);
    for signal in driver.poll(Some(&Files)) {
        if let Some(input) = driver.current_input(signal) {
            player.handle(&input);
        }
    }
    assert!(player.media_failed("voice"));
    wait(&mut player, &mut driver, 1000);
    assert!(near(backend.fade_gain(BACKGROUND_AUDIO_ID), 1.0));

    driver.retry(&player, "voice", Some(&Files));
    wait(&mut player, &mut driver, 1000);
    assert!(!player.media_failed("voice"));
    assert!(near(backend.fade_gain(BACKGROUND_AUDIO_ID), 0.25));
}
