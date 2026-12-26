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
use crate::published::{brief, decode::jsonp};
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
/// The folder at the package's root that holds the course when the launch page is elsewhere.
const CONTENT_FOLDER: &str = "scormcontent";
/// Largest data file read, in bytes (it holds the course JSON as base64).
const MAX_DATA_BYTES: usize = 32 * 1024 * 1024;
/// Most comments for the author written in one import.
const MAX_COMMENTS: usize = 500;
/// Most lessons, blocks and block items looked at in one import.
const MAX_WORK: usize = 200_000;

/// Rebuild the course of a package published from Rise. On an error the caller converts the
/// package as any other; the error holds a note that says why when the package has Rise data, and
/// nothing when it has none.
pub(crate) fn import(
    pkg: &mut Package,
    manifest: &Manifest,
    limits: &Limits,
    title: &str,
    version: Option<ScormVersion>,
    carried: &[Note],
) -> Result<Imported, Option<Note>> {
    let Some(found) = detect(pkg, manifest) else {
        return Err(None);
    };
    let (path, data) = found.map_err(|why| Some(not_used(&why)))?;
    let mut cx = Ctx::new(pkg, manifest, limits, carried.to_vec());
    let doc = rebuild(&mut cx, manifest, &path, &data, title)
        .ok_or_else(|| Some(not_used("no lesson in it gives a slide")))?;
    drop(data);
    let pending = finish(cx, &doc, version).map_err(|e| Some(not_used(&brief(&e))))?;
    Ok(pending.into_imported(pkg))
}

/// The note that the package's Rise data was not used.
fn not_used(why: &str) -> Note {
    Note {
        slide: None,
        detail: format!(
            "The Rise content of this package was not rebuilt as editable slides, so the package was converted like any other: {}.",
            why.trim_end_matches('.')
        ),
    }
}

/// The package's one data file and the course data in it, or why it is not used. `None` when the
/// package has no such file.
fn detect(pkg: &Package, manifest: &Manifest) -> Option<Result<(String, Value), String>> {
    let mut found = pkg.paths().filter(|p| {
        p.rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case(DATA_FILE))
    });
    let path = found.next()?;
    let more = found.count();
    Some(if more > 0 {
        Err(format!(
            "it has {} files named {DATA_FILE}, and only one course can be read",
            more + 1
        ))
    } else {
        placed(pkg, manifest, path)
            .and_then(|()| read(pkg, path))
            .map(|data| (path.to_owned(), data))
    })
}

/// Whether the data file at `path` holds the course the package launches. A package of another
/// tool can carry a Rise export as one of its parts.
fn placed(pkg: &Package, manifest: &Manifest, path: &str) -> Result<(), String> {
    let launched = launched(manifest);
    if launched.len() > 1 {
        return Err("it launches several pages, and the Rise content is only one of them".into());
    }
    let folder = |p: &str| {
        p.rsplit_once('/')
            .map_or("", |(f, _)| f)
            .to_ascii_lowercase()
    };
    let here = folder(path);
    let beside_launch = launched
        .iter()
        .filter_map(|id| manifest.resource(id)?.href.as_deref())
        .filter_map(|href| pkg.find(href))
        .any(|page| folder(page) == here);
    if beside_launch || here == CONTENT_FOLDER {
        return Ok(());
    }
    Err(format!(
        "{} is not in the folder of the page the package launches, so it may be only a part of the course; if that Rise export is the course, import it on its own",
        html::shorten(path, 120)
    ))
}

/// The course data in the data file at `path`, or why it cannot be read.
fn read(pkg: &Package, path: &str) -> Result<Value, String> {
    let unreadable = || format!("{DATA_FILE} could not be read");
    let bytes = pkg.get(path).ok_or_else(unreadable)?;
    if bytes.len() > MAX_DATA_BYTES {
        return Err(format!(
            "{DATA_FILE} is larger than {} MiB",
            MAX_DATA_BYTES / (1024 * 1024)
        ));
    }
    // `serde_json` refuses nesting past 128 levels.
    let data: Value = std::str::from_utf8(bytes)
        .ok()
        .and_then(jsonp)
        .and_then(|encoded| decode_base64(&encoded))
        .and_then(|json| serde_json::from_slice(&json).ok())
        .ok_or_else(unreadable)?;
    if data
        .get("course")
        .is_none_or(|c| list_of(c, "lessons").is_empty())
    {
        return Err(format!("{DATA_FILE} holds no lessons"));
    }
    Ok(data)
}

/// The different resources the outline launches.
fn launched(manifest: &Manifest) -> HashSet<&str> {
    let mut ids: HashSet<&str> = HashSet::new();
    let mut stack: Vec<&Item> = manifest.items.iter().collect();
    while let Some(item) = stack.pop() {
        ids.extend(item.resource.as_deref());
        stack.extend(item.children.iter());
    }
    ids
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
    let (mut tabs, mut practice, mut scored) = (0, 0, 0);
    let mut comments: Vec<Value> = Vec::new();
    let mut comments_left_out = 0usize;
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
        practice += done.practice;
        scored += done.scored;
        for (slide, text) in done.comments {
            if comments.len() >= MAX_COMMENTS {
                comments_left_out += 1;
                continue;
            }
            comments.push(json!({
                "id": format!("import-{}", comments.len() + 1),
                "slide_id": format!("slide-{slide}"),
                "reviewer": "Import from Rise",
                "text": text,
            }));
        }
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

    let bare = without_alt(&scenes);
    let mut doc = json!({
        "schema_version": 1,
        "id": "scorm-import",
        "title": title,
        "slide_size": { "w": size.w, "h": size.h },
        "theme": { "accent": theme.accent.0 },
        "scenes": scenes,
    });
    // Review comments are for the author: publishing leaves them out.
    if !comments.is_empty() {
        doc["comments"] = Value::from(comments);
    }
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
    let count = scenes_len(&doc);
    let mut summary = vec![format!(
        "Rebuilt from a package published from Rise: {} slides in {count} scenes. Check the course: \
         scrolling lessons became fixed slides, and fonts, block colours, animations and the rules \
         for continuing and completing were not carried over.",
        cx.slides_made
    )];
    if practice + scored > 0 {
        summary.push(format!(
            "Questions: {practice} inside lessons are practice and add nothing to the score, and {scored} in quiz \
             lessons are scored. Each has one attempt. To change this, open the question's slide and use \
             \"Practice (not scored)\" and \"Attempts\" in the Question panel."
        ));
    }
    if tabs > 0 {
        summary.push(format!(
            "{tabs} tabs or accordion blocks became slides with a button and a layer for each item."
        ));
    }
    if bare > 0 {
        summary.push(format!(
            "{bare} pictures have no text alternative: add one to each."
        ));
    }
    if comments_left_out > 0 {
        summary.push(format!(
            "An import writes at most {MAX_COMMENTS} comments, so {comments_left_out} more with the answers and feedback \
             of questions kept as text were left out."
        ));
    }
    let summary = summary.into_iter().map(|detail| Note {
        slide: None,
        detail,
    });
    drop(cx.notes.splice(first_note..first_note, summary));
    Some(doc)
}

/// Pictures on the slides of `scenes` and on their layers that have no text alternative.
fn without_alt(scenes: &[Value]) -> usize {
    let bare = |holder: &Value| {
        list_of(holder, "objects")
            .iter()
            .filter_map(|o| o.get("kind"))
            .filter(|k| text_of(k, "type") == "image" && text_of(k, "alt").trim().is_empty())
            .count()
    };
    scenes
        .iter()
        .flat_map(|s| list_of(s, "slides"))
        .map(|s| bare(s) + list_of(s, "layers").iter().map(bare).sum::<usize>())
        .sum()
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
