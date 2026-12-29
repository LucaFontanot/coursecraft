//! One lesson: its blocks in order, gathered into slides.

use std::collections::BTreeMap;

use coursecraft_course::{ListKind, Theme};
use serde_json::Value;

use super::layout::{self, Media, Para, Tab, What, paras};
use super::{list_of, plain, text_of};
use crate::build::{Ctx, cut_title};
use crate::html::{self, MediaKind, Piece, numbered, shorten};
use crate::package::resolve;
use crate::slides;

/// Longest heading that names a slide, in characters; a longer one stays in the text.
const MAX_HEADING: usize = 120;
/// Deepest nesting followed in a block with no counterpart.
const MAX_DEPTH: usize = 8;
/// Most kinds of block without a counterpart named for one lesson.
const MAX_KINDS: usize = 20;
/// Most left-out files named for one lesson; the rest are counted.
const MAX_LOST: usize = 5;

/// What one block item says and shows.
#[derive(Default)]
struct Part {
    heading: Option<Piece>,
    text: Vec<Piece>,
    media: Vec<Media>,
}

impl Part {
    fn is_empty(&self) -> bool {
        self.heading.is_none() && self.text.is_empty() && self.media.is_empty()
    }

    /// The heading and the text, and the media.
    fn split(self) -> (Vec<Para>, Vec<Media>) {
        let pieces = self.heading.into_iter().chain(self.text).collect();
        (paras(pieces), self.media)
    }
}

/// The blocks of one kind that has no counterpart and met the same end.
struct Unmatched {
    count: usize,
    slide: usize,
}

/// What a lesson gave.
pub(super) struct Outcome {
    pub(super) slides: Vec<Value>,
    /// Tabs and accordion blocks that became buttons and layers.
    pub(super) tabs: usize,
    /// Questions asked without a score, and scored ones.
    pub(super) practice: usize,
    pub(super) scored: usize,
    /// Comments for the author: the number of the slide, and the text.
    pub(super) comments: Vec<(usize, String)>,
}

pub(super) struct Lesson<'c, 'a> {
    pub(super) cx: &'c mut Ctx<'a>,
    /// The data file, which media paths are relative to.
    path: &'c str,
    pub(super) theme: &'c Theme,
    /// Lessons, blocks and items the import may still look at.
    work: &'c mut usize,
    title: String,
    pub(super) slides: Vec<Value>,
    /// Slides this lesson's scene may hold in all.
    room: usize,
    /// Title of the slides being made: the lesson's, or the last heading.
    section: String,
    /// Slides made under `section`.
    part: usize,
    /// `section` is a heading that no slide shows yet.
    fresh: bool,
    text: Vec<Para>,
    /// By kind, and whether their content was kept.
    unmatched: BTreeMap<(String, bool), Unmatched>,
    /// Questions not asked, by kind, reason, and whether they were kept as text.
    not_asked: BTreeMap<(String, String, bool), Unmatched>,
    lost: Vec<String>,
    lost_count: usize,
    tabs: usize,
    pub(super) practice: usize,
    pub(super) scored: usize,
    /// Comments for the author: the number of the slide, and the text.
    pub(super) comments: Vec<(usize, String)>,
    /// Questions whose solution was too long for the comments of one question.
    pub(super) solutions_cut: usize,
    /// Feedback texts that were cut.
    pub(super) feedback_cut: usize,
    /// Parts nested too deep to be read.
    deep: usize,
    /// Something was left out for want of room.
    cut: bool,
}

impl<'c, 'a> Lesson<'c, 'a> {
    /// A lesson named `title` whose slides follow `slides`.
    pub(super) fn new(
        cx: &'c mut Ctx<'a>,
        path: &'c str,
        theme: &'c Theme,
        work: &'c mut usize,
        title: String,
        slides: Vec<Value>,
    ) -> Lesson<'c, 'a> {
        let room = cx.limits.max_slides.saturating_sub(cx.slides_made);
        Lesson {
            cx,
            path,
            theme,
            work,
            section: title.clone(),
            title,
            slides,
            room,
            part: 0,
            fresh: false,
            text: Vec::new(),
            unmatched: BTreeMap::new(),
            not_asked: BTreeMap::new(),
            lost: Vec::new(),
            lost_count: 0,
            tabs: 0,
            practice: 0,
            scored: 0,
            comments: Vec::new(),
            solutions_cut: 0,
            feedback_cut: 0,
            deep: 0,
            cut: false,
        }
    }

    /// Count one thing looked at; `false` when the import has looked at all it may.
    pub(super) fn spend(&mut self) -> bool {
        if *self.work == 0 {
            self.cut = true;
            return false;
        }
        *self.work -= 1;
        true
    }

    /// Whether the lesson has all the slides it may; more content is then left out.
    pub(super) fn full(&mut self) -> bool {
        let full = self.slides.len() >= self.room;
        self.cut |= full;
        full
    }

    /// The course's number of the next slide made.
    pub(super) fn next_slide(&self) -> usize {
        self.cx.slides_made + self.slides.len() + 1
    }

    /// Read the lesson's items: blocks, or the questions of a quiz lesson.
    pub(super) fn read(&mut self, lesson: &Value) {
        let kind = text_of(lesson, "type");
        for item in list_of(lesson, "items") {
            if self.full() || !self.spend() {
                break;
            }
            if kind == "blocks" {
                self.block(item);
            } else if !list_of(item, "answers").is_empty() {
                self.question(item, false);
            } else {
                let kept = self.harvest(item, 0, false);
                self.no_match(&format!("{kind} lesson item"), kept);
            }
        }
    }

    /// Close the lesson: its last slide, and the notes on what changed.
    pub(super) fn finish(mut self) -> Outcome {
        self.flush();
        let name = shorten(&self.title, 80);
        for ((kind, kept), u) in std::mem::take(&mut self.unmatched) {
            let Unmatched { count, slide } = u;
            let detail = if kept {
                format!(
                    "\"{name}\": {count} blocks of the kind \"{kind}\" have no counterpart; their text and media were kept as plain content."
                )
            } else {
                format!(
                    "\"{name}\": {count} blocks of the kind \"{kind}\" had nothing that can be imported and were left out."
                )
            };
            self.cx.note(kept.then_some(slide), detail);
        }
        for ((kind, why, kept), u) in std::mem::take(&mut self.not_asked) {
            let Unmatched { count, slide } = u;
            let name = shorten(&name, 40);
            let detail = if kept {
                format!(
                    "\"{name}\": {count} of the kind \"question {kind}\" were kept as text and are not asked or scored, because {why}. Which answers are right, and the feedback, are in a comment on the question's first slide (View › Comments). Publishing leaves comments out, except in a review copy."
                )
            } else {
                format!(
                    "\"{name}\": {count} of the kind \"question {kind}\" had no text that can be shown without giving the answer away and were left out."
                )
            };
            self.cx.note(kept.then_some(slide), detail);
        }
        if self.solutions_cut > 0 {
            let detail = format!(
                "\"{name}\": the answers and feedback of {} questions kept as text were too long for their comments and were cut.",
                self.solutions_cut
            );
            self.cx.note(None, detail);
        }
        if self.feedback_cut > 0 {
            let detail = format!(
                "\"{name}\": {} feedback texts were too long for a feedback layer and were cut.",
                self.feedback_cut
            );
            self.cx.note(None, detail);
        }
        if self.deep > 0 {
            let detail = format!(
                "\"{name}\": {} parts nested more than {MAX_DEPTH} levels deep were not read, so any text or media in them was left out.",
                self.deep
            );
            self.cx.note(None, detail);
        }
        for detail in std::mem::take(&mut self.lost) {
            self.cx.note(None, detail);
        }
        if self.lost_count > MAX_LOST {
            let more = self.lost_count - MAX_LOST;
            self.cx.note(
                None,
                format!(
                    "\"{name}\": {more} more pictures, media files or questions were left out."
                ),
            );
        }
        if self.cut {
            self.cx.note(
                None,
                format!(
                    "\"{name}\" is too long to import whole: what comes after its first {} slides was left out.",
                    self.slides.len()
                ),
            );
        }
        Outcome {
            slides: self.slides,
            tabs: self.tabs,
            practice: self.practice,
            scored: self.scored,
            comments: self.comments,
        }
    }

    // ---- blocks

    fn block(&mut self, block: &Value) {
        let (kind, variant) = (text_of(block, "type"), text_of(block, "variant"));
        let items = list_of(block, "items");
        match kind {
            "divider" => {
                // A "continue" divider ends a page; the others are only lines.
                if variant == "continue" {
                    self.flush();
                }
                return;
            }
            "knowledgeCheck" => {
                for item in items {
                    if self.full() || !self.spend() {
                        break;
                    }
                    self.question(item, true);
                }
                return;
            }
            "list" => {
                if self.list(items, variant) {
                    return;
                }
            }
            "interactive" if matches!(variant, "tabs" | "accordion") => {
                if self.tabs(items, variant == "accordion") {
                    return;
                }
            }
            "text" | "multimedia" | "quote" | "image" => {
                let mut got = false;
                for (i, item) in items.iter().enumerate() {
                    if self.full() || !self.spend() {
                        break;
                    }
                    let mut part = self.item(item);
                    got |= !part.is_empty();
                    if kind == "text" && i == 0 {
                        part.heading = part.heading.and_then(|h| self.section(h));
                    }
                    let (text, media) = part.split();
                    self.content(text, media);
                }
                if got {
                    return;
                }
            }
            _ => {
                let mut kept = false;
                for item in items {
                    if self.full() {
                        break;
                    }
                    kept |= self.harvest(item, 0, true);
                }
                self.no_match(&format!("{kind}/{variant}"), kept);
                return;
            }
        }
        self.no_match(&format!("{kind}/{variant}"), false);
    }

    /// Count a block that has no counterpart, for the report.
    fn no_match(&mut self, kind: &str, kept: bool) {
        let slide = self
            .next_slide()
            .saturating_sub(usize::from(self.text.is_empty() && !self.slides.is_empty()));
        let key = (shorten(kind, 60), kept);
        let key = if self.unmatched.len() < MAX_KINDS || self.unmatched.contains_key(&key) {
            key
        } else {
            ("other".to_owned(), kept)
        };
        self.unmatched
            .entry(key)
            .or_insert(Unmatched { count: 0, slide })
            .count += 1;
    }

    /// Count a question of `kind` that cannot be asked, and `why`, for the report. `kept`: it is
    /// on a slide as text.
    pub(super) fn not_asked(&mut self, kind: &str, why: String, kept: bool) {
        let slide = self.next_slide();
        let key = (shorten(kind, 40), why, kept);
        let key = if self.not_asked.len() < MAX_KINDS || self.not_asked.contains_key(&key) {
            key
        } else {
            ("other".to_owned(), "of several reasons".to_owned(), kept)
        };
        self.not_asked
            .entry(key)
            .or_insert(Unmatched { count: 0, slide })
            .count += 1;
    }

    /// Start a section named by `heading`. Gives the heading back when it stays in the text: it
    /// is too long for a title, or follows a heading that has no text yet.
    fn section(&mut self, heading: Piece) -> Option<Piece> {
        let name: String = html::runs_of(&heading)
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        if (self.fresh && self.text.is_empty()) || name.chars().count() > MAX_HEADING {
            return Some(heading);
        }
        self.flush();
        self.section = name;
        self.part = 0;
        self.fresh = true;
        None
    }

    fn list(&mut self, items: &[Value], variant: &str) -> bool {
        let numbers = variant.contains("number");
        let mut count = 0u32;
        let mut got = false;
        for item in items {
            if self.full() || !self.spend() {
                break;
            }
            let part = self.item(item);
            got |= !part.is_empty();
            let (mut text, media) = part.split();
            let first = text.iter_mut().find_map(|p| match &mut p.piece {
                Piece::Paragraph { list, .. } if list.is_none() => Some((list, &mut p.number)),
                _ => None,
            });
            if let Some((list, number)) = first {
                if numbers {
                    count = count.saturating_add(1);
                    *list = Some(ListKind::Number);
                    *number = Some(count);
                } else {
                    *list = Some(ListKind::Bullet);
                }
            }
            self.content(text, media);
        }
        got
    }

    /// Keep the text and media anywhere inside `v`, a value of a block whose layout is not
    /// known: the same fields a known block has are read at every level. `practice`: questions in
    /// it are not scored.
    fn harvest(&mut self, v: &Value, depth: usize, practice: bool) -> bool {
        if depth > MAX_DEPTH {
            let holds = v.as_object().is_some_and(|o| !o.is_empty())
                || v.as_array().is_some_and(|a| !a.is_empty());
            self.deep += usize::from(holds);
            return false;
        }
        if self.full() || !self.spend() {
            return false;
        }
        let mut got = false;
        match v {
            Value::Array(list) => {
                for x in list {
                    got |= self.harvest(x, depth + 1, practice);
                }
            }
            // A question: read as plain text, its answers could show the solution.
            Value::Object(_) if !list_of(v, "answers").is_empty() => {
                got = self.question(v, practice);
            }
            Value::Object(map) => {
                let part = self.item(v);
                got = !part.is_empty();
                let (text, media) = part.split();
                self.content(text, media);
                for (key, x) in map {
                    if key != "media" && (x.is_object() || x.is_array()) {
                        got |= self.harvest(x, depth + 1, practice);
                    }
                }
            }
            _ => {}
        }
        got
    }

    /// Tabs and accordions: slides with a button for each item and a layer that it shows, at
    /// most [`layout::MAX_TABS`] items a slide. An item that does not fit a layer makes the whole
    /// block plain content under its items' titles. `false` when the items hold nothing.
    fn tabs(&mut self, items: &[Value], accordion: bool) -> bool {
        let mut tabs: Vec<Tab> = Vec::new();
        for item in items {
            if !self.spend() {
                break;
            }
            let part = self.item(item);
            if part.is_empty() {
                continue;
            }
            let label = part.heading.as_ref().map_or_else(
                || (tabs.len() + 1).to_string(),
                |h| {
                    let text: String = html::runs_of(h).iter().map(|r| r.text.as_str()).collect();
                    cut_title(&text)
                },
            );
            let (text, media) = part.split();
            tabs.push(Tab { label, text, media });
        }
        if tabs.is_empty() {
            return false;
        }
        let size = self.cx.size;
        if !tabs.iter().all(|t| t.fits(size)) {
            let had_room = !self.full();
            for tab in tabs {
                if self.full() {
                    break;
                }
                self.content(tab.text, tab.media);
            }
            if had_room {
                let kind = if accordion { "accordion" } else { "tabs" };
                self.no_match(&format!("{kind} with an item too long for a layer"), true);
            }
            return true;
        }
        self.write_out();
        let mut made = false;
        for chunk in tabs.chunks(layout::MAX_TABS) {
            if !self.emit(Vec::new()) {
                break;
            }
            if let Some(slide) = self.slides.last_mut() {
                layout::add_tabs(slide, size, self.theme, chunk, accordion);
                made = true;
            }
        }
        if made {
            self.tabs += 1;
        }
        true
    }

    // ---- reading

    /// The text and media of one item, from the fields every block shares.
    fn item(&mut self, item: &Value) -> Part {
        let mut part = Part {
            media: item.get("media").map(|m| self.media(m)).unwrap_or_default(),
            ..Part::default()
        };
        for key in ["heading", "title"] {
            let (text, media) = self.html(text_of(item, key));
            part.media.extend(media);
            let mut runs = Vec::new();
            for piece in &text {
                if !runs.is_empty() {
                    runs.push(html::Run {
                        text: " ".to_owned(),
                        ..html::Run::default()
                    });
                }
                runs.extend(html::runs_of(piece).iter().cloned());
            }
            if runs.is_empty() {
                continue;
            }
            let heading = Piece::Heading { level: 3, runs };
            if part.heading.is_none() {
                part.heading = Some(heading);
            } else {
                part.text.push(heading);
            }
        }
        for key in ["paragraph", "quote", "description", "caption", "author"] {
            let (text, media) = self.html(text_of(item, key));
            part.text.extend(text);
            part.media.extend(media);
        }
        part
    }

    /// The text pieces of some HTML, and the pictures and media in it that the package holds.
    fn html(&mut self, source: &str) -> (Vec<Piece>, Vec<Media>) {
        let mut text = Vec::new();
        let mut media = Vec::new();
        if source.trim().is_empty() {
            return (text, media);
        }
        for piece in html::read_fragment(source) {
            match piece {
                Piece::Picture { src, alt } => {
                    media.extend(self.file(&src, What::Picture, alt));
                }
                Piece::Media { kind, src } => {
                    let what = match kind {
                        MediaKind::Audio => What::Audio,
                        MediaKind::Video => What::Video,
                    };
                    media.extend(self.file(&src, what, String::new()));
                }
                other => text.push(other),
            }
        }
        (text, media)
    }

    /// Add the text and media of some HTML.
    pub(super) fn html_text(&mut self, source: &str) {
        let (text, media) = self.html(source);
        self.content(paras(text), media);
    }

    /// The picture, video and sound a `media` record names, kept as course media.
    pub(super) fn media(&mut self, media: &Value) -> Vec<Media> {
        let mut out = Vec::new();
        if let Some(image) = media.get("image") {
            let key = image_key(image);
            // A stock placeholder picture carries nothing.
            if !key.is_empty() && text_of(image, "sourcedFrom") != "DEFAULT" {
                out.extend(self.asset(key, What::Picture));
            }
        }
        for (field, what) in [("video", What::Video), ("audio", What::Audio)] {
            let key = media.get(field).map_or("", |m| text_of(m, "key"));
            if !key.is_empty() {
                out.extend(self.asset(key, what));
            }
        }
        if media.as_str().is_some_and(|m| !m.is_empty())
            || media.as_array().is_some_and(|m| !m.is_empty())
        {
            self.lose("Media written in a form that is not known was left out.".to_owned());
        }
        for (kind, other) in media.as_object().into_iter().flatten() {
            let text = other.as_str().unwrap_or("");
            let holds = match other {
                Value::String(_) => !text.is_empty(),
                Value::Array(list) => !list.is_empty(),
                // The records of these kinds are read above; one that names no file is empty.
                Value::Object(_) => !matches!(kind.as_str(), "image" | "video" | "audio"),
                _ => false,
            };
            if !holds {
                continue;
            }
            let called = ["title", "key", "src"]
                .into_iter()
                .map(|k| text_of(other, k))
                .chain([text])
                .find(|t| !t.is_empty())
                .map(|t| format!(" ({})", shorten(t, 80)))
                .unwrap_or_default();
            self.lose(format!(
                "Media of the kind \"{}\"{called} was left out: only the files of picture, video and sound records are imported.",
                shorten(kind, 40)
            ));
        }
        out
    }

    /// A file of the `assets/` folder next to the data file.
    fn asset(&mut self, key: &str, what: What) -> Option<Media> {
        let reference = format!("assets/{key}");
        let folder = match self.path.rfind('/') {
            Some(i) => format!("{}/assets/", self.path.get(..i).unwrap_or("")),
            None => "assets/".to_owned(),
        };
        if resolve(self.path, &reference).is_some_and(|p| p.starts_with(&folder)) {
            self.file(&reference, what, String::new())
        } else {
            self.lose_file(key, "it is not a file inside the package");
            None
        }
    }

    /// Keep the package file `reference` as media when its name and bytes are of the kind
    /// `what`; otherwise count it as left out.
    fn file(&mut self, reference: &str, what: What, alt: String) -> Option<Media> {
        let name = reference.split(['?', '#']).next().unwrap_or("");
        let extension = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        let (called, known): (&str, &[&str]) = match what {
            What::Picture => (
                "picture",
                &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"],
            ),
            What::Video => ("video", &["mp4", "m4v", "webm", "mov", "ogv"]),
            What::Audio => (
                "audio file",
                &["mp3", "m4a", "aac", "wav", "ogg", "oga", "webm", "mp4"],
            ),
        };
        let kept = if known.contains(&extension.as_str()) {
            self.cx.package_media(self.path, reference, called)
        } else {
            Err("its name is that of another kind of file")
        };
        match kept {
            Ok(src) => Some(Media { what, src, alt }),
            Err(why) => {
                self.lose_file(reference, why);
                None
            }
        }
    }

    fn lose_file(&mut self, file: &str, why: &str) {
        self.lose(format!(
            "The file {} was left out: {why}.",
            shorten(file, 80)
        ));
    }

    /// Report `detail`, about one thing left out; after the first few they are only counted.
    pub(super) fn lose(&mut self, detail: String) {
        self.lost_count += 1;
        if self.lost.len() < MAX_LOST {
            self.lost.push(detail);
        }
    }

    // ---- slides

    /// Add content: the first picture or media goes beside its text when both fit one slide,
    /// the others get slides of their own.
    pub(super) fn content(&mut self, text: Vec<Para>, media: Vec<Media>) {
        let mut media = media.into_iter();
        let Some(first) = media.next() else {
            self.write(text);
            return;
        };
        let (area, _) = layout::beside(layout::body(self.cx.size), first.what);
        let cap = layout::capacity(area.h);
        if layout::fits(&[&self.text, &text], area.w, cap) {
            let mut all = std::mem::take(&mut self.text);
            all.extend(text);
            self.show(&all, &first);
        } else if layout::fits(&[&text], area.w, cap) {
            self.write_out();
            self.show(&text, &first);
        } else {
            self.write(text);
            self.write_out();
            self.show(&[], &first);
        }
        for m in media {
            self.show(&[], &m);
        }
    }

    /// A slide with `media` and the text beside it.
    fn show(&mut self, text: &[Para], media: &Media) {
        let body = layout::body(self.cx.size);
        if text.is_empty() {
            self.emit(vec![layout::media("media", media, body)]);
            return;
        }
        let (left, right) = layout::beside(body, media.what);
        self.emit(vec![
            layout::text("body", text, left),
            layout::media("media", media, right),
        ]);
    }

    /// Add `text`, making a slide of every page it fills.
    fn write(&mut self, text: Vec<Para>) {
        let area = layout::body(self.cx.size);
        let cap = layout::capacity(area.h);
        self.text.extend(text);
        if layout::fits(&[&self.text], area.w, cap) {
            return;
        }
        // Only the pages there is room for are made: the text may be many megabytes.
        let room = self.room.saturating_sub(self.slides.len());
        let (mut pages, more) = layout::paginate(std::mem::take(&mut self.text), area.w, cap, room);
        self.cut |= more;
        if !more {
            self.text = pages.pop().unwrap_or_default();
        }
        for page in pages {
            if !self.emit(vec![layout::text("body", &page, area)]) {
                break;
            }
        }
    }

    /// Make a slide of the text waiting for one.
    pub(super) fn write_out(&mut self) {
        let text = std::mem::take(&mut self.text);
        if !text.is_empty() {
            let area = layout::body(self.cx.size);
            self.emit(vec![layout::text("body", &text, area)]);
        }
    }

    /// End the slide being filled. A heading with nothing under it gets a title slide.
    fn flush(&mut self) {
        self.write_out();
        if self.fresh && !self.full() {
            self.fresh = false;
            self.part += 1;
            self.slides
                .push(slides::title_slide(self.cx.size, &self.section));
        }
    }

    /// Add a slide with the section's title over `objects`; `false` when there is no room.
    fn emit(&mut self, mut objects: Vec<Value>) -> bool {
        if self.full() {
            return false;
        }
        self.part += 1;
        self.fresh = false;
        let title = numbered(&self.section, self.part);
        objects.insert(0, slides::heading_object(self.cx.size, &title, "h2"));
        self.slides.push(slides::slide(&title, objects));
        true
    }

    /// The heading waiting for a slide, taken as the name of the next one; when there is none,
    /// the text waiting gets its slide first.
    pub(super) fn take_heading(&mut self) -> Option<String> {
        if self.fresh && self.text.is_empty() {
            self.fresh = false;
            return Some(self.section.clone());
        }
        self.write_out();
        None
    }
}

/// The file name of a picture inside `assets/`. A key under `rise/` names the publisher's own
/// storage; the package then holds the smaller copy.
fn image_key(image: &Value) -> &str {
    ["src", "key"]
        .into_iter()
        .map(|k| text_of(image, k))
        .find(|k| !k.is_empty() && !k.starts_with("rise/"))
        .unwrap_or_else(|| text_of(image, "crushedKey"))
}

/// The text of `key` on one line.
pub(super) fn line_of(v: &Value, key: &str) -> String {
    plain(text_of(v, key))
}
