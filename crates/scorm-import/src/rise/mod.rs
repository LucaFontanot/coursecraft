//! Packages published from Rise. The published pages hold nothing to convert, because the
//! player draws them; the content ships as one data file, `runtime-data.js`:
//! `__jsonp("runtime-data.js", "<base64 of JSON>")`. This module reads that file (never the
//! player) and builds slides: a lesson becomes a scene and its blocks become slides.
//!
//! The data layout and parts of the reading order are adapted from SCORMCraft
//! (`crates/scorm/src/rise.rs`), MIT License, Copyright (c) 2026 Jason Sutter and SCORMCraft
//! contributors; see `ATTRIBUTION.md`.
//!
//! The data is hostile input: the file size, JSON nesting, blocks and items looked at, slides
//! and scenes are all bounded, and files come only through the package's own path checks.

use std::collections::HashSet;

use base64::Engine as _;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use coursecraft_course::{Color, Theme, is_image_src, is_language_tag_valid};
use serde_json::{Value, json};

use crate::build::{Ctx, cut_title, finish, manifest_language, manifest_mastery};
use crate::manifest::{Item, Manifest};
use crate::package::Package;
use crate::published::decode::jsonp;
use crate::report::Note;
use crate::{Imported, Limits, ScormVersion, html, slides};

mod layout;
mod lesson;
mod question;
#[cfg(test)]
mod tests;

use lesson::Lesson;

/// The data file's name.
const DATA_FILE: &str = "runtime-data.js";
/// Largest data file read, in bytes (it holds the course JSON as base64).
const MAX_DATA_BYTES: usize = 32 * 1024 * 1024;
/// Most lessons, blocks and block items looked at in one import.
const MAX_WORK: usize = 200_000;

/// Rebuild the course of a package published from Rise. `None` when the package is not one, its
/// data cannot be read, it holds nothing to build, or the built course is not valid: the caller
/// then converts the package as any other.
pub(crate) fn import(
    pkg: &mut Package,
    manifest: &Manifest,
    limits: &Limits,
    title: &str,
    version: Option<ScormVersion>,
    carried: &[Note],
) -> Option<Imported> {
    let (path, data) = detect(pkg, manifest)?;
    let mut cx = Ctx::new(pkg, manifest, limits, carried.to_vec());
    let doc = rebuild(&mut cx, manifest, &path, &data, title)?;
    drop(data);
    let pending = finish(cx, &doc, version).ok()?;
    Some(pending.into_imported(pkg))
}

/// The package's one data file and the course data in it. A package that launches several
/// resources holds more than this one course, so it is not taken here.
fn detect(pkg: &Package, manifest: &Manifest) -> Option<(String, Value)> {
    let mut found = pkg.paths().filter(|p| {
        p.rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case(DATA_FILE))
    });
    let path = found.next()?;
    if found.next().is_some() || launched(manifest) > 1 {
        return None;
    }
    let bytes = pkg.get(path).filter(|b| b.len() <= MAX_DATA_BYTES)?;
    let encoded = jsonp(std::str::from_utf8(bytes).ok()?)?;
    let json = decode_base64(&encoded)?;
    // `serde_json` refuses nesting past 128 levels.
    let data: Value = serde_json::from_slice(&json).ok()?;
    let lessons = data.get("course")?.get("lessons")?.as_array()?;
    if lessons.is_empty() {
        return None;
    }
    Some((path.to_owned(), data))
}

/// How many different resources the outline launches.
fn launched(manifest: &Manifest) -> usize {
    let mut ids: HashSet<&str> = HashSet::new();
    let mut stack: Vec<&Item> = manifest.items.iter().collect();
    while let Some(item) = stack.pop() {
        ids.extend(item.resource.as_deref());
        stack.extend(item.children.iter());
    }
    ids.len()
}

/// Standard base64, ignoring whitespace, with or without padding.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let config =
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    GeneralPurpose::new(&base64::alphabet::STANDARD, config)
        .decode(&clean)
        .ok()
}

/// The text of `key` in `v`, empty when it has none.
fn text_of<'v>(v: &'v Value, key: &str) -> &'v str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The list `key` of `v`, empty when it has none.
fn list_of<'v>(v: &'v Value, key: &str) -> &'v [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The text of some HTML on one line.
fn plain(source: &str) -> String {
    let mut out = String::new();
    for piece in html::read_fragment(source) {
        for run in html::runs_of(&piece) {
            out.push_str(&run.text);
        }
        out.push(' ');
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The course's main colour as `#rrggbb`.
fn accent(course: &Value) -> Option<Color> {
    let theme = course.get("theme").unwrap_or(&Value::Null);
    [text_of(theme, "colorAccent"), text_of(course, "color")]
        .into_iter()
        .map(str::trim)
        .find(|c| {
            c.strip_prefix('#')
                .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        .map(|c| Color(c.to_owned()))
}

/// The course document built from the package's data, or `None` when no lesson gives a slide.
fn rebuild(
    cx: &mut Ctx<'_>,
    manifest: &Manifest,
    path: &str,
    data: &Value,
    fallback_title: &str,
) -> Option<Value> {
    let course = data.get("course")?;
    let first_note = cx.notes.len();
    for detail in &manifest.notes {
        cx.note(None, detail.clone());
    }
    let mut theme = Theme::default();
    if let Some(color) = accent(course) {
        theme.accent = color;
    }
    let title = Some(plain(text_of(course, "title")))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.to_owned());
    let title = cut_title(&title);
    let size = cx.size;
    let limits = cx.limits;
    let mut work = MAX_WORK;

    // Slides waiting for the next lesson's scene: the description, then section titles.
    let mut lead = {
        let mut intro = Lesson::new(cx, path, &theme, &mut work, title.clone(), Vec::new());
        intro.html_text(text_of(course, "description"));
        intro.finish().slides
    };
    let mut scenes: Vec<Value> = Vec::new();
    let mut tabs = 0;
    for lesson in list_of(course, "lessons") {
        if cx.slides_made + lead.len() >= limits.max_slides
            || scenes.len() >= limits.max_scenes
            || work == 0
        {
            let detail = format!(
                "Only the first {} slides and {} scenes were imported; the lessons after them were left out.",
                cx.slides_made,
                scenes.len()
            );
            cx.note(None, detail);
            break;
        }
        work -= 1;
        let name = cut_title(&plain(text_of(lesson, "title")));
        if text_of(lesson, "type") == "section" && list_of(lesson, "items").is_empty() {
            if !name.is_empty() {
                lead.push(slides::title_slide(size, &name));
            }
            continue;
        }
        let name = if name.is_empty() {
            format!("Lesson {}", scenes.len() + 1)
        } else {
            name
        };
        let before = lead.len();
        let waiting = std::mem::take(&mut lead);
        let mut reader = Lesson::new(cx, path, &theme, &mut work, name.clone(), waiting);
        reader.read(lesson);
        let done = reader.finish();
        tabs += done.tabs;
        if done.slides.len() == before {
            lead = done.slides;
            cx.note(
                None,
                format!(
                    "The lesson \"{}\" has nothing that can be imported, so it was left out.",
                    html::shorten(&name, 80)
                ),
            );
            continue;
        }
        scenes.push(scene(cx, scenes.len() + 1, &name, done.slides));
    }
    if scenes.is_empty() {
        return None;
    }
    if !lead.is_empty()
        && let Some(list) = scenes
            .last_mut()
            .and_then(|s| s.get_mut("slides"))
            .and_then(Value::as_array_mut)
    {
        list.extend(numbered_slides(cx, lead));
    }

    let mut doc = json!({
        "schema_version": 1,
        "id": "scorm-import",
        "title": title,
        "slide_size": { "w": size.w, "h": size.h },
        "theme": { "accent": theme.accent.0 },
        "scenes": scenes,
    });
    let label_language = data
        .get("labelSet")
        .map(|l| text_of(l, "iso639Code"))
        .filter(|l| is_language_tag_valid(l));
    if let Some(lang) = manifest_language(manifest).or(label_language) {
        doc["language"] = Value::from(lang);
    }
    match manifest_mastery(manifest) {
        Some(p) if cx.has_questions => {
            doc["quiz"] = json!({ "passing_percent": p.round().clamp(0.0, 100.0) as u8 });
        }
        Some(p) => cx.note(
            None,
            format!(
                "The package sets a pass mark of {}%, but no scored questions were imported, so the pass mark was not used.",
                p.round()
            ),
        ),
        None => {}
    }
    if let Some(player) = player(cx, path, &theme, &mut work, course) {
        doc["player"] = player;
    }
    if tabs > 0 {
        cx.note(
            None,
            format!("{tabs} tabs or accordion blocks became slides with a button and a layer for each item."),
        );
    }
    let count = scenes_len(&doc);
    cx.notes.insert(
        first_note,
        Note {
            slide: None,
            detail: format!(
                "Rebuilt from a package published from Rise: {} slides in {count} scenes. Check the course: \
                 scrolling lessons became fixed slides, and fonts, block colours, animations and the rules \
                 for continuing and completing were not carried over. Pictures come without a text alternative: \
                 add one to each.",
                cx.slides_made
            ),
        },
    );
    Some(doc)
}

fn scenes_len(doc: &Value) -> usize {
    list_of(doc, "scenes").len()
}

/// A scene holding `made`, with the next slide ids.
fn scene(cx: &mut Ctx<'_>, number: usize, title: &str, made: Vec<Value>) -> Value {
    json!({
        "id": format!("scene-{number}"),
        "title": title,
        "slides": numbered_slides(cx, made),
    })
}

/// `made` with the next slide ids.
fn numbered_slides(cx: &mut Ctx<'_>, made: Vec<Value>) -> Vec<Value> {
    made.into_iter()
        .map(|mut slide| {
            cx.slides_made += 1;
            slide["id"] = Value::from(format!("slide-{}", cx.slides_made));
            slide
        })
        .collect()
}

/// The course's cover picture and logo as player settings.
fn player(
    cx: &mut Ctx<'_>,
    path: &str,
    theme: &Theme,
    work: &mut usize,
    course: &Value,
) -> Option<Value> {
    let hidden = course
        .get("theme")
        .and_then(|t| t.get("hideCoverPage"))
        .and_then(Value::as_bool)
        == Some(true);
    if hidden {
        return None;
    }
    let mut reader = Lesson::new(cx, path, theme, work, String::new(), Vec::new());
    let mut picture = |media: Option<&Value>| {
        reader
            .media(media.unwrap_or(&Value::Null))
            .into_iter()
            .map(|m| m.src)
            .find(|src| is_image_src(src))
    };
    let cover = picture(course.get("coverImage").and_then(|c| c.get("media")));
    let logo = picture(course.get("media"));
    reader.finish();
    let mut out = json!({});
    if let Some(src) = cover {
        out["cover"] = Value::from(src);
    }
    if let Some(src) = logo {
        out["logo"] = Value::from(src);
    }
    out.as_object()
        .is_some_and(|o| !o.is_empty())
        .then_some(out)
}
