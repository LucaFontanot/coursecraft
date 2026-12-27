//! Slides, captions and player in different languages in one frame.

use coursecraft_course::{Course, ShownLanguage};
use coursecraft_logic::{Input, Player};
use egui::{Rect, pos2, vec2};
use serde_json::json;

use crate::media::{MediaFetch, MediaSource};
use crate::player_frame::PlayerFrame;
use crate::{OffscreenRenderer, SlideView};

struct NoMedia;
impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

/// A course whose player is in `player`, its slides in `slides` and its captions in
/// `captions`.
fn course(player: &str, slides: &str, captions: &str) -> Course {
    let mut course: Course = serde_json::from_value(json!({
        "schema_version": coursecraft_course::SCHEMA_VERSION, "id": "c", "title": "Course",
        "player": { "show_transcript": true },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "notes": "Spoken words",
              "objects": [{ "id": "t", "frame": { "x": 100, "y": 100, "w": 600, "h": 80 },
                "kind": { "type": "text", "text": "Words of the slide" } }] },
            { "id": "s2", "title": "Two", "objects": [] }
        ] }]
    }))
    .unwrap();
    course.language = Some(player.to_owned());
    course.shown = Some(ShownLanguage {
        tag: "it".to_owned(),
        slides: slides.to_owned(),
        captions: captions.to_owned(),
    });
    course
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).unwrap();
    player.handle(&Input::Start);
    player
}

fn texts(shape: &egui::Shape, out: &mut Vec<(String, Option<String>)>) {
    match shape {
        egui::Shape::Text(text) => {
            out.push((
                text.galley.job.text.clone(),
                text.galley.job.language.clone(),
            ));
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
        _ => {}
    }
}

/// The texts of one frame of the player with the language each was laid out in, and the
/// language the context is left in.
fn frame_texts(
    course: &Course,
    frame: &mut PlayerFrame,
) -> (Vec<(String, Option<String>)>, Option<String>) {
    let player = started(course);
    let ctx = egui::Context::default();
    crate::install_fonts(&ctx);
    let mut view = SlideView::new();
    let mut out = Vec::new();
    for step in 0..8 {
        out.clear();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            time: Some(f64::from(step) * 0.2),
            ..Default::default()
        };
        let output = ctx.run_ui(raw, |ui| {
            // As the hosts do before the frame.
            crate::set_text_language(ui.ctx(), course.language.as_deref());
            let _ = frame.show(ui, &player, &mut view, None);
        });
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut out);
        }
        output.drop_without_applying_deltas();
    }
    let left = crate::text_language(&ctx);
    (out, left)
}

fn language_of(texts: &[(String, Option<String>)], wanted: &str) -> Option<String> {
    texts
        .iter()
        .find(|(text, _)| text.contains(wanted))
        .unwrap_or_else(|| panic!("no {wanted:?} in {texts:?}"))
        .1
        .clone()
}

#[test]
fn a_frame_draws_the_slide_and_the_player_each_in_its_language() {
    let mut course = course("it", "en", "en");
    let (texts, left) = frame_texts(&course, &mut PlayerFrame::new());
    assert_eq!(language_of(&texts, "Words").as_deref(), Some("en"));
    let title = language_of(&texts, "One");
    assert_eq!(title.as_deref(), Some("it"), "the title in the bar");
    assert_eq!(left.as_deref(), Some("it"));

    course.shown = None;
    let (texts, _) = frame_texts(&course, &mut PlayerFrame::new());
    assert_eq!(language_of(&texts, "Words").as_deref(), Some("it"));
}

#[test]
fn the_transcript_runs_in_the_direction_of_the_captions() {
    let notes = |player: &str, captions: &str| {
        let course = course(player, "en", captions);
        let mut frame = PlayerFrame::new();
        frame.open_drawer_at(crate::drawer::DrawerTab::Transcript);
        let (texts, _) = frame_texts(&course, &mut frame);
        language_of(&texts, "Spoken")
    };
    // Only right-to-left text is laid out by the player itself, with its language.
    assert_eq!(notes("en", "ar").as_deref(), Some("ar"));
    assert_eq!(notes("ar", "en"), None);
}

#[test]
fn a_rendered_slide_is_in_the_language_of_the_slides() {
    let course = course("it", "ja", "ja");
    let mut renderer = OffscreenRenderer::new();
    renderer
        .render_player(&started(&course), 320, &[], &NoMedia, None)
        .unwrap();
    assert_eq!(renderer.text_language().as_deref(), Some("ja"));
}

#[test]
#[ignore = "chart numbers do not follow the language of the slides yet"]
fn a_chart_is_read_with_the_numbers_of_the_slides() {
    let mut course = course("it", "en", "en");
    course.scenes[0].slides[0].objects = serde_json::from_value(json!([{
        "id": "c1", "frame": { "x": 0, "y": 0, "w": 400, "h": 200 },
        "kind": { "type": "chart", "chart_kind": "column", "title": "Sales",
                  "categories": ["North"], "series": [{ "name": "Now", "values": [1.5], "color": "#2F6FEB" }] }
    }]))
    .unwrap();
    let cells = |course: &Course| -> Vec<String> {
        let player = started(course);
        let items = crate::compose(&player);
        crate::build_access_tree(&player, &PlayerFrame::new(), &items, false, false)
            .nodes
            .into_iter()
            .filter(|node| node.role == crate::AccessRole::Cell)
            .map(|node| node.label)
            .collect()
    };
    assert_eq!(cells(&course), ["1.5"]);
    course.shown = None;
    assert_eq!(cells(&course), ["1,5"]);
}

#[test]
fn a_printed_result_marks_the_words_of_the_slides() {
    let mut course = course("it", "en", "en");
    let slide = &mut course.scenes[0].slides[0];
    slide.question = serde_json::from_value(json!({
        "kind": "multiple_choice", "prompt": "Which one?",
        "choices": [{ "id": "a", "text": "This one", "correct": true },
                    { "id": "b", "text": "That one" }]
    }))
    .unwrap();
    slide.player = serde_json::from_value(json!({ "show_submit": true })).unwrap();
    let page = |course: &Course| {
        let mut player = started(course);
        player.handle(&Input::SelectChoice { choice: "a".into() });
        player.handle(&Input::Submit);
        crate::results_page(&player, None, "5/1/2026")
    };
    let two = page(&course);
    for text in [
        "<html lang=\"it\" dir=\"ltr\">",
        "<p class=\"q\" lang=\"en\">Which one?</p>",
        "<span lang=\"en\">This one</span>",
        "<p lang=\"en\">5/1/2026</p>",
    ] {
        assert!(two.contains(text), "{text}: {two}");
    }
    course.shown = None;
    let one = page(&course);
    assert_eq!(one.matches("lang=").count(), 1, "{one}");
    assert!(!one.contains("<span"), "{one}");
}

#[test]
fn the_notes_are_read_in_the_language_of_the_captions() {
    let mut course = course("it", "it", "en");
    let transcript = |course: &Course| {
        let mut frame = PlayerFrame::new();
        frame.open_drawer_at(crate::drawer::DrawerTab::Transcript);
        let _ = frame_texts(course, &mut frame);
        let player = started(course);
        let items = crate::compose(&player);
        crate::build_access_tree(&player, &frame, &items, true, true)
            .nodes
            .into_iter()
            .find(|node| node.key == "chrome:transcript")
            .map(|node| (node.label, node.lang))
            .expect("the transcript")
    };
    assert_eq!(
        transcript(&course),
        ("Spoken words".to_owned(), Some("en".to_owned()))
    );
    // The player says that a slide has none.
    course.scenes[0].slides[0].notes = String::new();
    assert_eq!(transcript(&course).1, None);
}

/// Where a video of the authoring render stands.
#[derive(Clone, Copy, Debug)]
enum VideoOn {
    Slide,
    Master,
    Layer,
}

#[test]
fn the_bar_of_a_video_on_the_canvas_mirrors_with_the_player() {
    let picture = |on: VideoOn, player: &str, slides: Option<&str>| {
        let mut course = course(player, slides.unwrap_or(player), "en");
        if slides.is_none() {
            course.shown = None;
        }
        let video = json!([{
            "id": "v", "frame": { "x": 0, "y": 0, "w": 1280, "h": 720 },
            "kind": { "type": "video", "src": "clip.mp4", "controls": "always" }
        }]);
        let slide = &mut course.scenes[0].slides[0];
        slide.objects.clear();
        let mut layers = Vec::new();
        match on {
            VideoOn::Slide => slide.objects = serde_json::from_value(video).unwrap(),
            VideoOn::Master => {
                slide.master = Some("m".to_owned());
                course.masters = serde_json::from_value(json!([
                    { "id": "m", "title": "Master", "objects": video }
                ]))
                .unwrap();
            }
            VideoOn::Layer => {
                slide.layers = serde_json::from_value(json!([
                    { "id": "l", "name": "Layer", "objects": video }
                ]))
                .unwrap();
                layers.push("l".to_owned());
            }
        }
        let options = crate::RenderOptions {
            width: 640,
            mode: crate::RenderMode::Authoring,
            layers,
            ..Default::default()
        };
        crate::render_slide_rgba(&course, "s1", &options, &NoMedia)
            .unwrap()
            .pixels
    };
    let mut wrong = Vec::new();
    for on in [VideoOn::Slide, VideoOn::Master, VideoOn::Layer] {
        let plain = picture(on, "en", Some("en"));
        for (player, slides, mirrored) in [
            ("ar", Some("en"), true),
            ("en", Some("ar"), false),
            ("ar", None, true),
            ("en", None, false),
        ] {
            if (picture(on, player, slides) != plain) != mirrored {
                wrong.push((on, player, slides));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
