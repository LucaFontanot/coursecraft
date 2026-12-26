//! The look of a master's text by list level (see "Text by list level" in
//! `docs/spec/course-model.md`).
//!
//! The levels are for the author only. Text carries its own look, as with named text styles, and
//! the commands that change a level or a paragraph's level write the new look into the text that
//! still had the old one. The renderer and the player read none of this.

use serde::{Deserialize, Serialize};

use crate::text::{normalize_runs, paragraphs_for};
use crate::{
    Color, Course, ListKind, Object, ObjectKind, Paragraph, PlaceholderKind, Slide, TextRun,
    TextStyle,
};

/// How many list levels a paragraph can have.
pub const TEXT_LEVELS: usize = 5;

/// The most runs one text may have.
const MAX_RUNS: usize = 1000;

/// What one list level sets. A field left out is as on the first level, and on the first level
/// as the placeholder has it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextLevel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Font size in slide pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<ListKind>,
    /// The bullet glyph; read only with `list`. Left out, it is the level's usual one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet_color: Option<Color>,
    /// As [`Paragraph::margin_left`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_left: Option<f32>,
    /// As [`Paragraph::indent`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<f32>,
}

impl TextLevel {
    /// What is wrong with the level, as the field and a sentence.
    #[must_use]
    pub fn problem(&self) -> Option<(&'static str, &'static str)> {
        let outside = |value: Option<f32>, low: f32, high: f32| {
            value.is_some_and(|v| !v.is_finite() || !(low..=high).contains(&v))
        };
        let margin = crate::PARAGRAPH_MARGIN_MAX;
        if self
            .font
            .as_ref()
            .is_some_and(|f| f.trim().is_empty() || f.len() > 256)
        {
            return Some(("font", "font must be a family name"));
        }
        if outside(self.size, 1.0, crate::MAX_TEXT_SIZE) {
            return Some(("size", "size must be finite and within 1..=400"));
        }
        if self.color.as_ref().is_some_and(|c| !c.is_valid()) {
            return Some(("color", "color must be a valid hex colour"));
        }
        if self
            .bullet
            .as_ref()
            .is_some_and(|b| b.is_empty() || b.len() > crate::BULLET_MAX_BYTES)
        {
            return Some(("bullet", "bullet must be one character of at most 8 bytes"));
        }
        if self.bullet_color.as_ref().is_some_and(|c| !c.is_valid()) {
            return Some(("bullet_color", "bullet_color must be a valid hex colour"));
        }
        if outside(self.margin_left, 0.0, margin) {
            return Some((
                "margin_left",
                "margin_left must be finite and within 0..=2000",
            ));
        }
        if outside(self.indent, -margin, margin) {
            return Some(("indent", "indent must be finite and within -2000..=2000"));
        }
        None
    }
}

/// Everything a level decides about a paragraph, worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelLook {
    pub font: String,
    pub size: f32,
    pub color: Color,
    pub list: ListKind,
    pub bullet: Option<String>,
    pub bullet_color: Option<Color>,
    pub margin_left: Option<f32>,
    pub indent: Option<f32>,
}

/// The look of each level.
pub type LevelLooks = [LevelLook; TEXT_LEVELS];

impl LevelLook {
    fn of(style: &TextStyle, first: Option<&Paragraph>) -> Self {
        let plain = Paragraph::default();
        let first = first.unwrap_or(&plain);
        Self {
            font: style.font.clone(),
            size: style.size,
            color: style.color.clone(),
            list: first.list,
            bullet: first.bullet.clone(),
            bullet_color: first.bullet_color.clone(),
            margin_left: first.margin_left,
            indent: first.indent,
        }
    }

    fn with(&self, level: Option<&TextLevel>) -> Self {
        let mut look = self.clone();
        let Some(level) = level else {
            return look;
        };
        if let Some(font) = &level.font {
            look.font.clone_from(font);
        }
        if let Some(size) = level.size {
            look.size = size;
        }
        if let Some(color) = &level.color {
            look.color = color.clone();
        }
        if let Some(list) = level.list {
            look.list = list;
            look.bullet.clone_from(&level.bullet);
        }
        if level.bullet_color.is_some() {
            look.bullet_color.clone_from(&level.bullet_color);
        }
        look.margin_left = level.margin_left.or(look.margin_left);
        look.indent = level.indent.or(look.indent);
        look
    }
}

/// The looks `levels` give to the text in `place`. `None` when it is not a text box.
#[must_use]
pub fn level_looks(place: &Object, levels: &[TextLevel]) -> Option<LevelLooks> {
    let ObjectKind::Text {
        style, paragraphs, ..
    } = &place.kind
    else {
        return None;
    };
    let first = LevelLook::of(style, paragraphs.first()).with(levels.first());
    Some(std::array::from_fn(|i| {
        if i == 0 {
            first.clone()
        } else {
            first.with(levels.get(i))
        }
    }))
}

/// Whether the text of a placeholder follows the levels: titles do not.
#[must_use]
pub fn has_levels(place: &Object) -> bool {
    matches!(
        place.placeholder,
        Some(PlaceholderKind::Text | PlaceholderKind::Content)
    )
}

impl Course {
    /// The levels of a master: its own, or those of the master its layout belongs to.
    #[must_use]
    pub fn text_levels<'a>(&'a self, master: &'a Slide) -> &'a [TextLevel] {
        if master.text_levels.is_empty() {
            self.layout_parent(master)
                .map(|parent| parent.text_levels.as_slice())
                .unwrap_or_default()
        } else {
            &master.text_levels
        }
    }

    /// The looks the text box `object` on `slide` follows: it fills a text place of a master
    /// with levels, or is that place itself.
    #[must_use]
    pub fn text_level_looks(&self, slide: &Slide, object: &Object) -> Option<LevelLooks> {
        if let Some(master) = self.master(&slide.id) {
            let levels = self.text_levels(master);
            return (!levels.is_empty() && has_levels(object))
                .then(|| level_looks(object, levels))
                .flatten();
        }
        let levels = self.text_levels(self.master(slide.master.as_deref()?)?);
        if levels.is_empty() {
            return None;
        }
        let place = self
            .all_slide_placeholders(slide)
            .into_iter()
            .find(|place| has_levels(place) && place.id == object.place_id())?;
        level_looks(place, levels)
    }
}

fn follow<T: Clone + PartialEq>(value: &mut T, from: &T, to: &T) {
    if value == from {
        value.clone_from(to);
    }
}

/// `text` cut after each line break, with the paragraph each piece belongs to.
fn pieces(runs: &[TextRun]) -> Vec<(usize, TextRun)> {
    let mut out = Vec::new();
    let mut paragraph = 0;
    for run in runs {
        for piece in run.text.split_inclusive('\n') {
            out.push((
                paragraph,
                TextRun {
                    text: piece.to_owned(),
                    ..run.clone()
                },
            ));
            if piece.ends_with('\n') {
                paragraph += 1;
            }
        }
    }
    out
}

/// Move a text box from one look to another where it still has the first. `change` gives the
/// looks before and after for a paragraph (its index and level), or `None` to leave it; `base`
/// the ones for the style of the whole box. False, and nothing changes, for something else than
/// a text box or when the text would need too many runs.
#[must_use]
pub fn move_looks<'a>(
    kind: &mut ObjectKind,
    base: Option<(&LevelLook, &LevelLook)>,
    change: impl Fn(usize, u8) -> Option<(&'a LevelLook, &'a LevelLook)>,
) -> bool {
    let ObjectKind::Text {
        text,
        style,
        runs,
        paragraphs,
        ..
    } = kind
    else {
        return false;
    };
    let mut list = paragraphs_for(text, paragraphs);
    let moves: Vec<_> = list
        .iter()
        .enumerate()
        .map(|(i, paragraph)| change(i, paragraph.level))
        .collect();

    let mut new_style = style.clone();
    if let Some((from, to)) = base {
        follow(&mut new_style.font, &from.font, &to.font);
        follow(&mut new_style.size, &from.size, &to.size);
        follow(&mut new_style.color, &from.color, &to.color);
    }

    let whole = [TextRun {
        text: text.clone(),
        ..TextRun::default()
    }];
    let old_runs: &[TextRun] = if runs.is_empty() { &whole } else { runs };
    let mut new_runs = Vec::new();
    for (paragraph, mut run) in pieces(old_runs) {
        let mut font = run.font.take().unwrap_or_else(|| style.font.clone());
        let mut size = run.size.take().unwrap_or(style.size);
        let mut color = run.color.take().unwrap_or_else(|| style.color.clone());
        if let Some((from, to)) = moves.get(paragraph).copied().flatten() {
            follow(&mut font, &from.font, &to.font);
            follow(&mut size, &from.size, &to.size);
            follow(&mut color, &from.color, &to.color);
        }
        run.font = (font != new_style.font).then_some(font);
        run.size = (size != new_style.size).then_some(size);
        run.color = (color != new_style.color).then_some(color);
        new_runs.push(run);
    }
    let mut new_runs = normalize_runs(&new_runs);
    if new_runs.len() > MAX_RUNS {
        return false;
    }
    if new_runs.iter().all(TextRun::is_plain) {
        new_runs.clear();
    }

    for (paragraph, found) in list.iter_mut().zip(&moves) {
        let Some((from, to)) = found else {
            continue;
        };
        if paragraph.list == from.list && paragraph.bullet == from.bullet {
            paragraph.list = to.list;
            paragraph.bullet.clone_from(&to.bullet);
        }
        follow(
            &mut paragraph.bullet_color,
            &from.bullet_color,
            &to.bullet_color,
        );
        follow(
            &mut paragraph.margin_left,
            &from.margin_left,
            &to.margin_left,
        );
        follow(&mut paragraph.indent, &from.indent, &to.indent);
    }
    while list.last().is_some_and(|p| *p == Paragraph::default()) {
        list.pop();
    }
    *style = new_style;
    *runs = new_runs;
    *paragraphs = list;
    true
}

#[cfg(test)]
#[path = "text_levels_tests.rs"]
mod tests;
