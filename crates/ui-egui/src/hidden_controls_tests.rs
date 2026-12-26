//! About, the course audio options and playing one clip in the editor.

use crate::course_settings::CourseSettingsTab;
use crate::ribbon::spec;
use crate::test_harness::TestHarness;
use crate::timeline_playback::{TimelineMedia, TimelinePlayback, tests::FakeTimelineMedia};
use crate::{Editor, EditorRequest};
use coursecraft_course::Course;
use coursecraft_playback::{MediaKind, VideoFrame};
use std::sync::Arc;

fn course() -> Course {
    serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "id": "clip-play",
        "title": "Clip play",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "scene1", "title": "Scene 1", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 2000, "objects": [
                {
                    "id": "aud",
                    "name": "Aud",
                    "kind": {
                        "type": "audio",
                        "src": "a.mp3",
                        "volume": 0.5,
                        "trim": { "start_ms": 1000, "end_ms": 9000 },
                        "cuts": [{ "start_ms": 3000, "end_ms": 5000 }]
                    },
                    "frame": { "x": 0, "y": 400, "w": 640, "h": 36 },
                    "timing": { "start_ms": 1500 }
                },
                {
                    "id": "vid",
                    "name": "Vid",
                    "kind": { "type": "video", "src": "v.mp4", "autoplay": false },
                    "frame": { "x": 0, "y": 0, "w": 640, "h": 360 }
                }
            ]},
            { "id": "s2", "title": "Two", "objects": [] }
        ]}]
    }))
    .expect("valid course")
}

fn harness() -> TestHarness {
    let mut h = TestHarness::new(course());
    for (src, bytes) in [("a.mp3", b"audio"), ("v.mp4", b"video")] {
        h.editor
            .media
            .push(src.to_owned(), std::sync::Arc::from(&bytes[..]));
    }
    h.editor
        .set_clip_player(TimelinePlayback::with_backend(Box::new(
            FakeTimelineMedia::new(),
        )));
    h.editor.selection.object = Some("aud".to_owned());
    h.idle_frame();
    h
}

/// Click the ribbon control `id`, as the ribbon and Command Search do.
fn click(h: &mut TestHarness, id: &str) -> Vec<EditorRequest> {
    let item = spec::all_items()
        .find(|item| item.id == id)
        .expect("the control is in the spec");
    let mut requests = Vec::new();
    crate::ribbon::dispatch_action(&mut h.editor, item.action, &h.ctx.clone(), &mut requests);
    requests
}

fn available(editor: &Editor, id: &str) -> Result<(), String> {
    let item = spec::all_items()
        .find(|item| item.id == id)
        .expect("the control is in the spec");
    crate::ribbon::availability(editor, item.action, None)
}

fn calls(h: &mut TestHarness) -> Vec<String> {
    h.editor
        .clip_play
        .player_for_test()
        .map(|player| player.backend_calls_for_test())
        .unwrap_or_default()
}

#[test]
fn the_four_controls_are_in_view() {
    for id in [
        "help.about",
        "audio.options",
        "video_opt.play",
        "audio_opt.play",
    ] {
        let item = spec::all_items().find(|item| item.id == id);
        assert!(item.is_some_and(|item| !item.action.is_hidden()), "{id}");
    }
}

#[test]
fn about_shows_version_and_licence_and_copies_system_info() {
    let mut h = TestHarness::new(course());
    h.editor.automation_available = true;
    click(&mut h, "help.about");
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text_containing(env!("CARGO_PKG_VERSION")).is_some());
    assert!(h.find_text_containing("MIT OR Apache-2.0").is_some());
    assert!(h.find_text("Credits and source code").is_some());
    let copy = h.find_text_last("Copy System Info").expect("the button");
    let requests = h.click_at_requests(copy);
    assert!(requests.contains(&EditorRequest::CopySystemInfo));
    let close = h.find_text_last("Close").expect("the button");
    h.click_at(close);
    assert!(!h.editor.ui.show_about);
}

#[test]
fn audio_options_opens_course_info_at_cover_and_sound() {
    let mut h = TestHarness::new(course());
    click(&mut h, "audio.options");
    assert!(h.editor.ui.show_course_settings_window);
    assert_eq!(h.editor.ui.course_settings.tab, CourseSettingsTab::Media);
}

#[test]
fn play_starts_the_clip_at_its_trim_and_volume_without_editing() {
    let mut h = harness();
    let before = h.editor.session.course.clone();
    let revision = h.editor.session.playback_revision;
    assert_eq!(available(&h.editor, "audio_opt.play"), Ok(()));
    click(&mut h, "audio_opt.play");
    assert_eq!(h.editor.playing_clip(), Some("aud"));
    // The bar starts at 1500 ms on the slide; the clip on its own starts at once.
    assert_eq!(
        calls(&mut h),
        [
            "stop_all",
            "volume:aud:0.5",
            "play:aud:a.mp3",
            "seek:aud:1000"
        ]
    );
    h.idle_frame();
    assert_eq!(h.editor.playing_clip(), Some("aud"));
    assert_eq!(h.editor.ui.timeline.playhead_ms, 0);
    assert!(h.editor.session.course == before);
    assert_eq!(h.editor.session.playback_revision, revision);
}

#[test]
fn playing_skips_removed_parts_and_stops_at_the_trim_end() {
    let mut h = harness();
    click(&mut h, "audio_opt.play");
    let player = h.editor.clip_play.player_for_test().expect("player");
    player.set_position_for_test("aud", 3500);
    h.idle_frame();
    assert!(calls(&mut h).contains(&"seek:aud:5000".to_owned()));
    let player = h.editor.clip_play.player_for_test().expect("player");
    player.set_position_for_test("aud", 9000);
    h.idle_frame();
    assert_eq!(h.editor.playing_clip(), None);
}

#[test]
fn a_second_click_stops_the_clip() {
    let mut h = harness();
    click(&mut h, "audio_opt.play");
    click(&mut h, "audio_opt.play");
    assert_eq!(h.editor.playing_clip(), None);
    assert_eq!(calls(&mut h).last().map(String::as_str), Some("stop_all"));
}

#[test]
fn the_clip_stops_on_deselect_slide_change_preview_and_timeline_play() {
    let stops: [fn(&mut Editor); 4] = [
        |e| e.selection.object = None,
        |e| e.selection = crate::Selection::new("s2".to_owned()),
        Editor::open_preview,
        |e| e.toggle_timeline_playback(2000),
    ];
    for (index, stop) in stops.into_iter().enumerate() {
        let mut h = harness();
        click(&mut h, "audio_opt.play");
        h.idle_frame();
        assert_eq!(h.editor.playing_clip(), Some("aud"), "case {index}");
        stop(&mut h.editor);
        h.idle_frame();
        assert_eq!(h.editor.playing_clip(), None, "case {index}");
    }
}

#[test]
fn video_play_needs_its_file() {
    let mut h = harness();
    h.editor.selection.object = Some("vid".to_owned());
    click(&mut h, "video_opt.play");
    assert_eq!(h.editor.playing_clip(), Some("vid"));
    assert!(calls(&mut h).contains(&"play:vid:v.mp4".to_owned()));

    let mut bare = TestHarness::new(course());
    bare.editor.selection.object = Some("vid".to_owned());
    assert_eq!(
        available(&bare.editor, "video_opt.play"),
        Err("Media file is missing from the project".to_owned())
    );
}

/// A backend that cannot play: like the real ones, it reports a file it cannot decode
/// as ended (with a reason for video). `Silent` never reports anything at all.
#[derive(Clone, Copy, PartialEq)]
enum Broken {
    Audio,
    Video,
    Silent,
}

impl TimelineMedia for Broken {
    fn play(&mut self, _object: &str, _src: &str, _kind: MediaKind, _bytes: Arc<[u8]>) {}
    fn pause(&mut self, _object: &str) {}
    fn seek(&mut self, _object: &str, _ms: u64) {}
    fn position_ms(&self, _object: &str) -> Option<u64> {
        None
    }
    fn video_frame(&self, _object: &str) -> Option<Arc<VideoFrame>> {
        None
    }
    fn video_error(&self, _object: &str) -> Option<String> {
        (*self == Broken::Video).then(|| "Could not decode video".to_owned())
    }
    fn take_ended(&mut self) -> Vec<String> {
        match self {
            Broken::Audio => vec!["aud".to_owned()],
            Broken::Video => vec!["vid".to_owned()],
            Broken::Silent => Vec::new(),
        }
    }
    fn stop_all(&mut self) {}
}

fn play_broken(backend: Broken, object: &str, id: &str) -> TestHarness {
    let mut h = harness();
    h.editor
        .set_clip_player(TimelinePlayback::with_backend(Box::new(backend)));
    h.editor.selection.object = Some(object.to_owned());
    click(&mut h, id);
    assert_eq!(h.editor.playing_clip(), Some(object));
    h.idle_frame();
    h
}

fn last_error(h: &TestHarness) -> Option<&str> {
    h.editor
        .ui
        .last_error
        .as_ref()
        .map(|(text, _)| text.as_str())
}

#[test]
fn a_failed_audio_clip_stops_and_says_so() {
    let h = play_broken(Broken::Audio, "aud", "audio_opt.play");
    assert_eq!(h.editor.playing_clip(), None);
    assert_eq!(last_error(&h), Some("Could not play this clip"));
}

#[test]
fn a_failed_video_clip_stops_and_says_so() {
    let h = play_broken(Broken::Video, "vid", "video_opt.play");
    assert_eq!(h.editor.playing_clip(), None);
    assert_eq!(last_error(&h), Some("Could not decode video"));
}

#[test]
fn a_clip_that_never_reports_a_position_times_out() {
    let mut h = play_broken(Broken::Silent, "vid", "video_opt.play");
    assert_eq!(h.editor.playing_clip(), Some("vid"));
    h.editor.timeline_mono_ms += 6_000;
    h.idle_frame();
    assert_eq!(h.editor.playing_clip(), None);
    assert_eq!(last_error(&h), Some("Could not play this clip"));
}
