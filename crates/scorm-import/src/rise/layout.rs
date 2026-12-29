//! Where the parts of a rebuilt slide go: text pages, text beside a picture, and a row or column
//! of buttons that show one layer each.

use coursecraft_course::{ListKind, ObjectKind, Size, Theme, default_selected_state};
use serde_json::{Value, json};

use crate::html::{Piece, as_like, chunks, run_chars, runs_of};
use crate::slides::{BOTTOM, HEADING_GAP, HEADING_H, MARGIN, frame, text_box};

/// Estimated height of one line of body text, in pixels.
const LINE: f64 = 33.0;
/// Estimated width of one character of body text, on the wide side so that text fits.
const CHAR: f64 = 11.5;
/// Space between a text and the picture beside it, and around rows of buttons.
const GAP: f64 = 24.0;
/// Space between two buttons.
const BUTTON_GAP: f64 = 8.0;
/// Height of an audio player.
const AUDIO_H: f64 = 64.0;
/// Most items one tabs slide holds; more go on a next slide.
pub(super) const MAX_TABS: usize = 8;
/// Longest button label, in characters.
const MAX_LABEL: usize = 50;
/// Tallest text a scroll panel holds here, under what the course takes (20 000 px).
const MAX_PANEL_TEXT: f64 = 19_000.0;
/// Longest text of one tab in bytes, under what a text object takes (32 KiB).
const MAX_TAB_BYTES: usize = 30_000;
/// Most runs a text object takes.
pub(super) const MAX_RUNS: usize = crate::html::MAX_RUNS;
/// Most pictures and videos beside the text of one tab.
const MAX_TAB_PICTURES: usize = 3;
/// Fill of a tab button that is not chosen.
const TAB_FILL: &str = "#E6EAF0";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
}

/// A paragraph with its place in a numbered list, when it is in one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Para {
    pub(super) piece: Piece,
    pub(super) number: Option<u32>,
}

/// `pieces` as paragraphs; numbered ones that follow each other count up.
pub(super) fn paras(pieces: Vec<Piece>) -> Vec<Para> {
    let mut last = 0u32;
    pieces
        .into_iter()
        .map(|piece| {
            let numbered = matches!(
                piece,
                Piece::Paragraph {
                    list: Some(ListKind::Number),
                    ..
                }
            );
            last = if numbered { last.saturating_add(1) } else { 0 };
            Para {
                piece,
                number: numbered.then_some(last),
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    Picture,
    Video,
    Audio,
}

/// A picture, video or sound kept as course media.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Media {
    pub(super) what: What,
    pub(super) src: String,
    pub(super) alt: String,
}

/// The area under the slide's title.
pub(super) fn body(size: Size) -> Area {
    let (sw, sh) = (f64::from(size.w), f64::from(size.h));
    let m = MARGIN.min(sw / 4.0).min(sh / 4.0);
    let y = m + HEADING_H + HEADING_GAP;
    Area {
        x: m,
        y,
        w: sw - 2.0 * m,
        h: (sh - y - BOTTOM).max(40.0),
    }
}

fn per_line(w: f64) -> usize {
    ((w / CHAR).floor() as usize).max(1)
}

/// Lines of text that fit in `h` pixels.
pub(super) fn capacity(h: f64) -> usize {
    ((h / LINE).floor() as usize).max(1)
}

fn lines_of(para: &Para, per_line: usize) -> usize {
    run_chars(runs_of(&para.piece)).div_ceil(per_line).max(1)
}

/// Estimated lines `paras` take at `w` pixels wide.
pub(super) fn lines(paras: &[Para], w: f64) -> usize {
    let per_line = per_line(w);
    paras.iter().map(|p| lines_of(p, per_line)).sum()
}

/// Where a text and the media beside it go in `area`: a sound goes under the text, a picture or
/// a video at its right.
pub(super) fn beside(area: Area, what: What) -> (Area, Area) {
    if what == What::Audio {
        let text = Area {
            h: (area.h - AUDIO_H - GAP).max(40.0),
            ..area
        };
        let sound = Area {
            y: text.y + text.h + GAP,
            h: AUDIO_H,
            ..area
        };
        return (text, sound);
    }
    let w = ((area.w - GAP) / 2.0).max(1.0);
    let right = Area {
        x: area.x + area.w - w,
        w,
        ..area
    };
    (Area { w, ..area }, right)
}

/// Runs a text object of `paras` has, the line ends between paragraphs included.
fn run_count(paras: &[Para]) -> usize {
    let runs: usize = paras.iter().map(|p| runs_of(&p.piece).len()).sum();
    runs + paras.len().saturating_sub(1)
}

/// Whether `parts`, one after the other, fit one text object of `cap` lines at `w` pixels wide.
pub(super) fn fits(parts: &[&[Para]], w: f64, cap: usize) -> bool {
    let runs: usize = parts.iter().map(|p| run_count(p)).sum();
    runs + parts.len().saturating_sub(1) <= MAX_RUNS
        && parts.iter().map(|p| lines(p, w)).sum::<usize>() <= cap
}

/// Cut `paras` into at most `max` pages of at most `cap` lines at `w` pixels wide and
/// [`MAX_RUNS`] runs. A paragraph longer than a page is cut at spaces; a heading is not left
/// alone at the end of a page. The flag says that text was left over after the last page.
pub(super) fn paginate(paras: Vec<Para>, w: f64, cap: usize, max: usize) -> (Vec<Vec<Para>>, bool) {
    let per_line = per_line(w);
    let mut pages: Vec<Vec<Para>> = Vec::new();
    let mut page: Vec<Para> = Vec::new();
    let mut used = 0usize;
    for para in paras {
        if pages.len() >= max {
            return (pages, true);
        }
        let need = lines_of(&para, per_line);
        let runs = runs_of(&para.piece);
        if need > cap || runs.len() > MAX_RUNS {
            for (i, runs) in chunks(runs, cap.saturating_mul(per_line), MAX_RUNS).enumerate() {
                if !page.is_empty() {
                    pages.push(std::mem::take(&mut page));
                }
                if pages.len() >= max {
                    return (pages, true);
                }
                let mut part = Para {
                    piece: as_like(&para.piece, runs),
                    number: para.number,
                };
                if i > 0 {
                    // The rest of a list item takes no marker of its own.
                    if let Piece::Paragraph { list, .. } = &mut part.piece {
                        *list = None;
                    }
                    part.number = None;
                }
                used = lines_of(&part, per_line);
                page.push(part);
            }
            continue;
        }
        let full = |page: &[Para], used: usize| {
            used + need > cap || run_count(page) + 1 + runs.len() > MAX_RUNS
        };
        if !page.is_empty() && full(&page, used) {
            let mut next = Vec::new();
            let mut carried = 0;
            if page.len() > 1
                && let Some(heading) = page.pop_if(|p| matches!(p.piece, Piece::Heading { .. }))
            {
                let lines = lines_of(&heading, per_line);
                if full(std::slice::from_ref(&heading), lines) {
                    page.push(heading);
                } else {
                    carried = lines;
                    next.push(heading);
                }
            }
            pages.push(std::mem::replace(&mut page, next));
            used = carried;
        }
        used += need;
        page.push(para);
    }
    if !page.is_empty() {
        if pages.len() >= max {
            return (pages, true);
        }
        pages.push(page);
    }
    (pages, false)
}

fn bare_text(id: &str, paras: &[Para], area: Area) -> Value {
    let pieces: Vec<Piece> = paras.iter().map(|p| p.piece.clone()).collect();
    let mut object = text_box(id, &pieces, (area.x, area.y, area.w, area.h));
    let mut before: Option<u32> = None;
    for (i, para) in paras.iter().enumerate() {
        if let Some(n) = para.number
            && before.map_or(1, |b| b.saturating_add(1)) != n
            && let Some(slot) = object.pointer_mut(&format!("/kind/paragraphs/{i}"))
        {
            slot["start_at"] = Value::from(n);
        }
        before = para.number;
    }
    object
}

/// A text object filling `area`; its text shrinks when the estimate was short.
pub(super) fn text(id: &str, paras: &[Para], area: Area) -> Value {
    let mut object = bare_text(id, paras, area);
    object["kind"]["autofit"] = Value::from("shrink");
    object
}

/// The object showing `media` in `area`.
pub(super) fn media(id: &str, media: &Media, area: Area) -> Value {
    let src = &media.src;
    let (kind, area) = match media.what {
        What::Picture => (
            json!({ "type": "image", "src": src, "alt": media.alt }),
            area,
        ),
        What::Video => (json!({ "type": "video", "src": src }), area),
        What::Audio => {
            let w = area.w.min(560.0);
            let at = Area {
                x: area.x + (area.w - w) / 2.0,
                w,
                h: AUDIO_H,
                ..area
            };
            (json!({ "type": "audio", "src": src }), at)
        }
    };
    json!({ "id": id, "kind": kind, "frame": frame(area.x, area.y, area.w, area.h) })
}

/// One item of a tabs or accordion block.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tab {
    pub(super) label: String,
    pub(super) text: Vec<Para>,
    pub(super) media: Vec<Media>,
}

impl Tab {
    /// Whether the item fits on one layer, scrolling its text when it is long.
    pub(super) fn fits(&self, size: Size) -> bool {
        let sounds = self.media.iter().filter(|m| m.what == What::Audio).count();
        let bytes: usize = self
            .text
            .iter()
            .flat_map(|p| runs_of(&p.piece))
            .map(|r| r.text.len())
            .sum();
        let (_, content) = tab_areas(size, MAX_TABS, true);
        let (area, _) = split(content, &self.media);
        sounds <= 1
            && self.media.len() - sounds <= MAX_TAB_PICTURES
            && bytes + self.text.len() <= MAX_TAB_BYTES
            && run_count(&self.text) <= MAX_RUNS
            && lines(&self.text, area.w - GAP) as f64 * LINE <= MAX_PANEL_TEXT
    }
}

/// The places of `n` buttons and of the content they show. `column`: buttons down the left side
/// instead of across the top.
fn tab_areas(size: Size, n: usize, column: bool) -> (Vec<Area>, Area) {
    let area = body(size);
    let count = n.max(1) as f64;
    if column {
        let w = 300.0_f64.min(area.w / 3.0);
        let h = ((area.h - BUTTON_GAP * (count - 1.0)) / count).clamp(1.0, 64.0);
        let buttons = (0..n)
            .map(|i| Area {
                y: area.y + (h + BUTTON_GAP) * i as f64,
                w,
                h,
                ..area
            })
            .collect();
        let content = Area {
            x: area.x + w + GAP,
            w: (area.w - w - GAP).max(1.0),
            ..area
        };
        return (buttons, content);
    }
    let w = ((area.w - BUTTON_GAP * (count - 1.0)) / count).max(1.0);
    let h = 52.0;
    let buttons = (0..n)
        .map(|i| Area {
            x: area.x + (w + BUTTON_GAP) * i as f64,
            w,
            h,
            ..area
        })
        .collect();
    let content = Area {
        y: area.y + h + GAP,
        h: (area.h - h - GAP).max(40.0),
        ..area
    };
    (buttons, content)
}

/// The text's place and each media's place in the content of a tab.
fn split(content: Area, media: &[Media]) -> (Area, Vec<Area>) {
    let mut text = content;
    let mut sound = content;
    if media.iter().any(|m| m.what == What::Audio) {
        (text, sound) = beside(content, What::Audio);
    }
    let pictures = media.iter().filter(|m| m.what != What::Audio).count();
    let mut right = text;
    if pictures > 0 {
        (text, right) = beside(text, What::Picture);
    }
    let count = pictures.max(1) as f64;
    let h = ((right.h - BUTTON_GAP * (count - 1.0)) / count).max(1.0);
    let mut row = 0.0;
    let places = media
        .iter()
        .map(|m| {
            if m.what == What::Audio {
                return sound;
            }
            let at = Area {
                y: right.y + (h + BUTTON_GAP) * row,
                h,
                ..right
            };
            row += 1.0;
            at
        })
        .collect();
    (text, places)
}

/// `label` cut to what a button shows.
fn button_label(label: &str) -> String {
    match label.char_indices().nth(MAX_LABEL) {
        Some((at, _)) => format!("{}…", label.get(..at).unwrap_or("").trim_end()),
        None => label.to_owned(),
    }
}

/// Add to `slide` a button for each of `tabs` and the layer it shows. The first item is shown
/// when the slide starts, and the buttons are one set, so the shown item's button is marked.
/// `column`: buttons down the left side; labels too long for a row go there too.
pub(super) fn add_tabs(slide: &mut Value, size: Size, theme: &Theme, tabs: &[Tab], column: bool) {
    let labels: Vec<String> = tabs.iter().map(|t| button_label(&t.label)).collect();
    let (row, _) = tab_areas(size, tabs.len(), false);
    let room = row.first().map_or(0, |b| per_line(b.w - 2.0 * BUTTON_GAP));
    let column = column || labels.iter().any(|l| l.chars().count() > room);
    let (buttons, content) = tab_areas(size, tabs.len(), column);

    let mut objects = Vec::new();
    let mut layers = Vec::new();
    let mut triggers = vec![json!({
        "action": { "action": "show_layer", "layer": "layer-1" },
        "when": { "event": "timeline_starts" },
    })];
    for (i, ((tab, label), at)) in tabs.iter().zip(&labels).zip(&buttons).enumerate() {
        let n = i + 1;
        let kind = json!({ "type": "button", "label": label, "fill": TAB_FILL });
        let mut selected = serde_json::from_value::<ObjectKind>(kind.clone())
            .ok()
            .and_then(|k| serde_json::to_value(default_selected_state(theme, &k)).ok())
            .unwrap_or_else(|| json!({ "name": "selected" }));
        selected["fill"] = Value::from(theme.accent.0.clone());
        let mut button = json!({
            "id": format!("tab-{n}"),
            "name": tab.label,
            "kind": kind,
            "frame": frame(at.x, at.y, at.w, at.h),
            "button_set": "tabs",
            "states": [selected],
        });
        if i == 0 {
            button["initial_state"] = Value::from("selected");
        }
        objects.push(button);
        triggers.push(json!({
            "action": { "action": "show_layer", "layer": format!("layer-{n}") },
            "when": { "event": "click", "object": format!("tab-{n}") },
        }));
        layers.push(json!({
            "id": format!("layer-{n}"),
            "name": tab.label,
            "objects": tab_objects(n, tab, content),
        }));
    }
    if let Some(list) = slide.get_mut("objects").and_then(Value::as_array_mut) {
        list.extend(objects);
    }
    slide["layers"] = Value::from(layers);
    slide["triggers"] = Value::from(triggers);
}

/// The objects of the layer of tab number `n`. Text taller than its place scrolls in a panel.
fn tab_objects(n: usize, tab: &Tab, content: Area) -> Vec<Value> {
    let (area, places) = split(content, &tab.media);
    let mut out = Vec::new();
    if !tab.text.is_empty() {
        let id = format!("tab-{n}-text");
        if lines(&tab.text, area.w) <= capacity(area.h) {
            out.push(text(&id, &tab.text, area));
        } else {
            let panel = format!("tab-{n}-panel");
            // Room for the scroll bar at the right, and a free line at the end.
            let w = (area.w - GAP).max(1.0);
            let tall = ((lines(&tab.text, w) + 1) as f64 * LINE).max(area.h);
            out.push(json!({
                "id": panel,
                "name": tab.label,
                "kind": { "type": "scroll_panel", "content_height": tall },
                "frame": frame(area.x, area.y, area.w, area.h),
            }));
            let mut object = bare_text(&id, &tab.text, Area { w, h: tall, ..area });
            object["panel"] = Value::from(panel);
            out.push(object);
        }
    }
    for (k, (m, at)) in tab.media.iter().zip(places).enumerate() {
        out.push(media(&format!("tab-{n}-media-{}", k + 1), m, at));
    }
    out
}
