//! JSON builders for the slides and objects the conversion makes. Everything is plain
//! `serde_json` so the finished course goes through `Course::from_json` and `validate`.

use coursecraft_course::Size;
use serde_json::{Value, json};

/// Outer margin of a built slide, in pixels.
pub(crate) const MARGIN: f64 = 48.0;

/// A slide with the given objects. The caller gives it its id.
pub(crate) fn slide(title: &str, objects: Vec<Value>) -> Value {
    json!({ "id": "", "title": title, "objects": objects })
}

fn frame(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({ "x": x, "y": y, "w": w, "h": h })
}

/// A frame of `w` by `h` centred on the slide and kept inside it.
fn centred(size: Size, w: f64, h: f64) -> Value {
    let sw = f64::from(size.w);
    let sh = f64::from(size.h);
    let w = w.min(sw);
    let h = h.min(sh);
    frame((sw - w) / 2.0, (sh - h) / 2.0, w, h)
}

/// A text object. `style` is one of the built-in text styles (`h1`, `h2`, `h3`, `normal`).
pub(crate) fn text_object(
    id: &str,
    text: &str,
    frame_at: (f64, f64, f64, f64),
    style: &str,
) -> Value {
    let (x, y, w, h) = frame_at;
    let size = match style {
        "h1" => 40,
        "h2" => 32,
        "h3" => 26,
        _ => 22,
    };
    json!({
        "id": id,
        "kind": {
            "type": "text",
            "text": text,
            "style": { "size": size, "bold": style != "normal" },
            "text_style": style,
        },
        "frame": frame(x, y, w, h),
    })
}

/// The title slide: one centred text object holding `title`.
pub(crate) fn title_slide(size: Size, title: &str) -> Value {
    let sw = f64::from(size.w);
    let sh = f64::from(size.h);
    let h = 120.0_f64.min(sh);
    let object = json!({
        "id": "title",
        "kind": {
            "type": "text",
            "text": title,
            "style": { "size": 48, "bold": true, "align": "center", "valign": "middle" },
        },
        "frame": frame(MARGIN.min(sw / 4.0), (sh - h) / 2.0, sw - 2.0 * MARGIN.min(sw / 4.0), h),
    });
    slide(title, vec![object])
}

/// A slide that shows `title` at the top and `message` under it.
pub(crate) fn message_slide(size: Size, title: &str, message: &str) -> Value {
    let sw = f64::from(size.w);
    let sh = f64::from(size.h);
    let m = MARGIN.min(sw / 4.0).min(sh / 4.0);
    let head_h = 80.0_f64.min(sh / 3.0);
    let objects = vec![
        text_object("title", title, (m, m, sw - 2.0 * m, head_h), "h1"),
        text_object(
            "message",
            message,
            (
                m,
                m + head_h + 16.0,
                sw - 2.0 * m,
                (sh - 2.0 * m - head_h - 16.0).max(40.0),
            ),
            "normal",
        ),
    ];
    slide(title, objects)
}

/// A picture centred on the slide, 640 by 360.
pub(crate) fn picture_object(size: Size, src: &str, alt: &str) -> Value {
    json!({
        "id": "picture",
        "kind": { "type": "image", "src": src, "alt": alt },
        "frame": centred(size, 640.0, 360.0),
    })
}

/// An audio player centred on the slide, 560 by 64.
pub(crate) fn audio_object(size: Size, src: &str) -> Value {
    json!({
        "id": "audio",
        "kind": { "type": "audio", "src": src },
        "frame": centred(size, 560.0, 64.0),
    })
}

/// A video centred on the slide, 720 by 405.
pub(crate) fn video_object(size: Size, src: &str) -> Value {
    json!({
        "id": "video",
        "kind": { "type": "video", "src": src },
        "frame": centred(size, 720.0, 405.0),
    })
}

/// A web object over the whole slide, playing the folder `path` from `entry`.
// Task 7 builds interactive pages with it.
#[allow(dead_code)]
pub(crate) fn web_object(size: Size, path: &str, entry: &str) -> Value {
    json!({
        "id": "web",
        "kind": { "type": "web", "source": { "type": "folder", "path": path, "entry": entry } },
        "frame": frame(0.0, 0.0, f64::from(size.w), f64::from(size.h)),
    })
}
