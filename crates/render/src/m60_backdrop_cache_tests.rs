//! What a blend mode and a backdrop blur keep between frames, and when they draw plain.

use std::cell::RefCell;
use std::sync::Arc;

use coursecraft_course::{Course, Size};
use serde_json::{Value, json};

use crate::compose::DrawItem;
use crate::design::{PerfProfile, PerformanceMode, set_render_profile};
use crate::layout::SlideTransform;
use crate::media::{MediaCache, MediaFetch, MediaSource};
use crate::offscreen::{RgbaImage, encode_png};
use crate::paint::{Highlight, PaintClip, backdrop_work, paint_items_with_clip};

/// More passes than the content must rest before the full picture is made again.
const REST: usize = 10;

struct Source {
    picture: RefCell<MediaFetch>,
    /// A video object with a frame to show.
    filmed: Option<&'static str>,
    /// A video object that cannot be played.
    broken: Option<&'static str>,
}

impl Source {
    fn missing() -> Self {
        Self {
            picture: RefCell::new(MediaFetch::Missing),
            filmed: None,
            broken: None,
        }
    }
}

impl MediaSource for Source {
    fn get(&self, _src: &str) -> MediaFetch {
        self.picture.borrow().clone()
    }

    fn video_error(&self, object: &str) -> Option<&str> {
        (self.broken == Some(object)).then_some("decode failed")
    }

    fn video_frame(&self, object: &str) -> Option<Arc<coursecraft_playback::VideoFrame>> {
        (self.filmed == Some(object)).then(|| {
            Arc::new(coursecraft_playback::VideoFrame {
                pts_ms: 0,
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            })
        })
    }
}

/// `below` under a large multiplied shape.
fn items(below: Value) -> Vec<DrawItem> {
    let json = json!({
        "schema_version": 1, "id": "m60", "title": "Effects",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [{
            "id": "slide1", "title": "Slide", "background": "#FFFFFF", "duration_ms": 3000,
            "objects": [
                { "id": "below", "kind": below,
                  "frame": { "x": 100, "y": 100, "w": 200, "h": 100 } },
                { "id": "glass",
                  "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFF00" },
                  "frame": { "x": 40, "y": 40, "w": 1200, "h": 600 },
                  "backdrop": { "blend": "multiply" } }
            ]
        }] }]
    });
    let course = Course::from_json(&json.to_string()).expect("valid course");
    let slide = course.slide("slide1").expect("slide");
    crate::compose_authoring(&course, slide, None)
}

fn shape(extra: Value) -> Value {
    let mut kind = json!({ "type": "shape", "shape": "rectangle", "fill": "#00FFFF" });
    if let Some(map) = extra.as_object() {
        for (key, value) in map {
            kind[key] = value.clone();
        }
    }
    kind
}

struct Stage {
    ctx: egui::Context,
    media: MediaCache,
    /// The slide's corner on the screen.
    corner: egui::Pos2,
}

impl Stage {
    fn new() -> Self {
        Self {
            ctx: egui::Context::default(),
            media: MediaCache::new(),
            corner: egui::pos2(10.0, 10.0),
        }
    }

    /// Paint one pass. Returns how many images were drawn so far.
    fn paint(&mut self, items: &[DrawItem], source: &Source) -> usize {
        let area = egui::Rect::from_min_size(self.corner, egui::vec2(640.0, 360.0));
        let t = SlideTransform::fit(area, Size { w: 1280, h: 720 }).expect("transform");
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let media = &mut self.media;
        self.ctx
            .run_ui(input, |ui| {
                paint_items_with_clip(
                    ui.painter(),
                    &t,
                    items,
                    Highlight::default(),
                    Some((&mut *media, source)),
                    None,
                    None,
                    (0.0, 0.0),
                    PaintClip::Slide,
                );
            })
            .drop_without_applying_deltas();
        backdrop_work(&self.ctx).0
    }

    fn reduced(&self) -> Vec<bool> {
        backdrop_work(&self.ctx).1
    }
}

#[test]
fn an_unchanged_slide_is_mixed_once_also_while_it_pans() {
    let mut stage = Stage::new();
    let items = items(shape(json!({})));
    let source = Source::missing();
    let first = stage.paint(&items, &source);
    assert_eq!(first, 2, "what is beneath, and the object");
    assert_eq!(stage.paint(&items, &source), first);
    for step in 1..5 {
        stage.corner = egui::pos2(10.0 + 7.0 * step as f32, 10.0 - 3.0 * step as f32);
        assert_eq!(stage.paint(&items, &source), first, "pan {step}");
    }
    assert_eq!(stage.reduced(), [false]);
}

#[test]
fn a_change_beneath_draws_only_what_is_beneath() {
    let mut stage = Stage::new();
    let mut items = items(shape(json!({})));
    let source = Source::missing();
    let mut before = 0;
    for _ in 0..REST {
        before = stage.paint(&items, &source);
    }
    items[0].rect = items[0].rect.translate(egui::vec2(20.0, 0.0));
    assert_eq!(stage.paint(&items, &source), before + 1);
    assert_eq!(stage.paint(&items, &source), before + 1);
}

#[test]
fn a_change_on_every_pass_is_drawn_small_until_it_rests() {
    let mut stage = Stage::new();
    let mut items = items(shape(json!({})));
    let source = Source::missing();
    for _ in 0..4 {
        items[0].rect = items[0].rect.translate(egui::vec2(20.0, 0.0));
        stage.paint(&items, &source);
    }
    assert!(stage.reduced().contains(&true), "{:?}", stage.reduced());
    let mut settled = 0;
    for _ in 0..REST {
        settled = stage.paint(&items, &source);
    }
    assert_eq!(stage.reduced(), [false], "the full picture came back");
    assert_eq!(stage.paint(&items, &source), settled);
}

#[test]
fn a_picture_that_arrives_is_mixed_in() {
    let fill = json!({ "type": "picture", "src": "media/pic.png", "mode": "stretch" });
    let below = [
        shape(json!({ "fill_style": fill })),
        json!({ "type": "image", "src": "media/pic.png" }),
    ];
    for below in below {
        let mut stage = Stage::new();
        let items = items(below);
        let source = Source {
            picture: RefCell::new(MediaFetch::Pending),
            filmed: None,
            broken: None,
        };
        let waiting = stage.paint(&items, &source);
        assert_eq!(stage.paint(&items, &source), waiting, "nothing new yet");
        let png = encode_png(&RgbaImage {
            width: 2,
            height: 1,
            pixels: vec![200, 40, 40, 255, 200, 40, 40, 255],
        })
        .expect("png");
        source.picture.replace(MediaFetch::Ready(png.into()));
        let arrived = stage.paint(&items, &source);
        assert!(arrived > waiting, "the kept picture is not reused");
        for _ in 0..REST {
            stage.paint(&items, &source);
        }
        let rested = stage.paint(&items, &source);
        assert_eq!(stage.paint(&items, &source), rested);
    }
}

#[test]
fn over_a_web_object_or_a_playing_video_the_object_draws_plain() {
    let web = json!({ "type": "web", "source": { "type": "url", "url": "https://example.com" } });
    let mut stage = Stage::new();
    assert_eq!(stage.paint(&items(web), &Source::missing()), 0);

    let video = json!({ "type": "video", "src": "media/clip.mp4" });
    let items = items(video);
    let mut source = Source::missing();
    let mut stage = Stage::new();
    assert!(stage.paint(&items, &source) > 0, "its poster is a picture");
    source.filmed = Some("below");
    let mut stage = Stage::new();
    assert_eq!(stage.paint(&items, &source), 0, "it has played here");
}

#[test]
fn a_video_that_fails_later_is_mixed_in() {
    let items = items(json!({ "type": "video", "src": "clip.mp4" }));
    let mut source = Source::missing();
    let mut stage = Stage::new();
    let drawn = stage.paint(&items, &source);
    assert_eq!(stage.paint(&items, &source), drawn, "nothing changed");
    source.broken = Some("below");
    assert!(stage.paint(&items, &source) > drawn);
}

#[test]
fn lite_performance_mode_draws_plain() {
    let mut stage = Stage::new();
    let lite = PerfProfile::for_editor(PerformanceMode::Lite, false, false, 1, 0);
    set_render_profile(&stage.ctx, &lite);
    assert_eq!(
        stage.paint(&items(shape(json!({}))), &Source::missing()),
        0,
        "nothing is mixed"
    );
    let standard = PerfProfile::for_editor(PerformanceMode::Standard, false, false, 1, 0);
    set_render_profile(&stage.ctx, &standard);
    assert!(stage.paint(&items(shape(json!({}))), &Source::missing()) > 0);
}
