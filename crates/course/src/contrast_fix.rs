//! Readable colours for text the accessibility check finds hard to read.
//!
//! [`Course::contrast_pairs`] groups the check's contrast errors by text colour and
//! background; [`fix_contrast`] writes new text colours for the pairs it is given. Text
//! over a picture, a gradient or anything else whose colour is not known is in no pair, so
//! it is never changed. Neither is text whose background can become another one: text that
//! starts hidden, or that lies over something hidden at first. Theme link colours are not in a pair either: they colour links on
//! every background, so only the Theme colours window changes them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::audit::{
    Audit, UsePart, WHITE, at_start, button_default_style, contrast_ratio, passes_minimum,
    resolve_theme_text, resolved_text_colors,
};
use crate::{Color, Course, Object, ObjectKind, Question, Rgba, TextRun, TextStyle, parse_color};

/// Where a pair is used. `object` is empty for the prompt and answers a question draws.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ContrastPlace {
    pub slide: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
}

/// One text colour that is hard to read on one background.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContrastPair {
    /// The text colour as written, `#RRGGBB` or `#RRGGBBAA`.
    pub text: Color,
    pub background: Color,
    pub ratio: f64,
    /// The contrast the pair needs: the strictest of its places.
    pub minimum: f64,
    /// The readable shade closest to `text`.
    pub nearest: Color,
    pub places: Vec<ContrastPlace>,
}

/// Write `color` wherever `text` is hard to read on `background`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContrastFix {
    pub text: Color,
    pub background: Color,
    pub color: Color,
}

const BLACK: Rgba = Rgba {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};

/// `#RRGGBB`, or `#RRGGBBAA` for a translucent colour.
fn hex(c: Rgba) -> Color {
    if c.a == 255 {
        Color(format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b))
    } else {
        Color(format!("#{:02X}{:02X}{:02X}{:02X}", c.r, c.g, c.b, c.a))
    }
}

/// `color` moved `step` 255ths of the way to `target`.
fn toward(color: Rgba, target: Rgba, step: u8) -> Rgba {
    Rgba { a: step, ..target }.over(color)
}

fn distance(a: Rgba, b: Rgba) -> u32 {
    let channel = |x: u8, y: u8| u32::from(x.abs_diff(y)).pow(2);
    channel(a.r, b.r) + channel(a.g, b.g) + channel(a.b, b.b)
}

/// The shade of `color` closest to it that has at least `minimum` contrast on `background`:
/// `color` itself when it already has, else the first readable step towards black or white,
/// whichever changes it less. Black or white, whichever reads better, when no shade reaches
/// `minimum`. A translucent colour is judged as it is drawn, and its new shade is opaque.
#[must_use]
pub fn nearest_readable(color: Rgba, background: Rgba, minimum: f64) -> Rgba {
    let background = background.over(WHITE);
    let drawn = color.over(background);
    let reads = |c: Rgba| passes_minimum(contrast_ratio(c, background), minimum);
    if reads(drawn) {
        return color;
    }
    let first_readable = |target: Rgba| {
        (1..=u8::MAX)
            .map(|step| toward(drawn, target, step))
            .find(|shade| reads(*shade))
    };
    let darker = first_readable(BLACK);
    let lighter = first_readable(WHITE);
    match (darker, lighter) {
        (Some(d), Some(l)) if distance(l, drawn) < distance(d, drawn) => l,
        (Some(d), _) => d,
        (None, Some(l)) => l,
        (None, None) => {
            if contrast_ratio(BLACK, background) >= contrast_ratio(WHITE, background) {
                BLACK
            } else {
                WHITE
            }
        }
    }
}

/// Text drawn on a known background, as the accessibility check measured it.
struct Use {
    slide: String,
    object: Option<String>,
    part: UsePart,
    text: Rgba,
    background: Rgba,
    minimum: f64,
}

impl Use {
    fn reads(&self) -> bool {
        let drawn = self.text.over(self.background);
        passes_minimum(contrast_ratio(drawn, self.background), self.minimum)
    }

    fn same_owner(&self, other: &Self) -> bool {
        self.slide == other.slide && self.object == other.object && self.part == other.part
    }
}

/// Every measured use that may be changed, and where the others are. A question part that also
/// draws on an unknown background is left out: one colour serves the whole part.
fn uses(course: &Course) -> (Vec<Use>, Vec<ContrastPlace>) {
    let course = at_start(course);
    let mut audit = Audit::new(&course);
    audit.run();
    let (parts, objects) = (audit.unknown_question_parts, audit.unsure_objects);
    let uses = audit
        .uses
        .into_iter()
        .filter(|u| match &u.object {
            Some(object) => !objects.contains(&(u.slide.clone(), object.clone())),
            None => !parts.contains(&(u.slide.clone(), u.part)),
        })
        .map(|u| Use {
            slide: u.slide,
            object: u.object,
            part: u.part,
            text: u.text,
            background: u.background,
            minimum: u.minimum,
        })
        .collect();
    let unknown = objects
        .into_iter()
        .map(|(slide, object)| ContrastPlace {
            slide,
            object: Some(object),
        })
        .chain(parts.into_iter().map(|(slide, _)| ContrastPlace {
            slide,
            object: None,
        }))
        .collect();
    (uses, unknown)
}

/// What [`fix_contrast`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ContrastChange {
    /// How many texts have a new colour.
    pub changed: usize,
    /// Texts that kept their colour, because the new one would be hard to read in another
    /// state of the object or on another slide that draws it.
    pub skipped: Vec<ContrastPlace>,
}

/// Whether `new` reads worse than `old` on `background`, and too little for `minimum`.
fn spoils(old: Rgba, new: Rgba, background: Rgba, minimum: f64) -> bool {
    let ratio = |c: Rgba| contrast_ratio(c.over(background), background);
    !passes_minimum(ratio(new), minimum) && ratio(new) < ratio(old)
}

/// Whether a state of `object` with a fill of its own and no text look of its own would be
/// spoiled by `new`. A fill that is no solid colour cannot be judged, so it counts as spoiled.
/// A disabled object needs no contrast.
fn spoils_a_state(object: &Object, old: Rgba, new: Rgba, minimum: f64) -> bool {
    if !matches!(
        object.kind,
        ObjectKind::Shape { .. } | ObjectKind::Button { .. }
    ) {
        return false;
    }
    object
        .states
        .iter()
        .filter(|s| s.name != "disabled" && s.name != "hidden" && s.text_style.is_none())
        .any(|state| {
            if state.fill_style.is_some() {
                return true;
            }
            match state.fill.as_ref().map(parse_color) {
                None => false,
                Some(Some(fill)) if fill.a == 255 => spoils(old, new, fill, minimum),
                Some(_) => true,
            }
        })
}

impl Course {
    /// The text colours the accessibility check finds hard to read on a known background,
    /// the most used first.
    #[must_use]
    pub fn contrast_pairs(&self) -> Vec<ContrastPair> {
        let mut pairs: Vec<ContrastPair> = Vec::new();
        for u in uses(self).0.into_iter().filter(|u| !u.reads()) {
            let (text, background) = (hex(u.text), hex(u.background));
            let place = ContrastPlace {
                slide: u.slide,
                object: u.object,
            };
            match pairs
                .iter_mut()
                .find(|p| p.text == text && p.background == background)
            {
                Some(pair) => {
                    if u.minimum > pair.minimum {
                        pair.minimum = u.minimum;
                        pair.nearest = hex(nearest_readable(u.text, u.background, u.minimum));
                    }
                    if !pair.places.contains(&place) {
                        pair.places.push(place);
                    }
                }
                None => pairs.push(ContrastPair {
                    nearest: hex(nearest_readable(u.text, u.background, u.minimum)),
                    ratio: contrast_ratio(u.text.over(u.background), u.background),
                    minimum: u.minimum,
                    text,
                    background,
                    places: vec![place],
                }),
            }
        }
        pairs.sort_by(|a, b| {
            b.places
                .len()
                .cmp(&a.places.len())
                .then_with(|| a.text.0.cmp(&b.text.0))
                .then_with(|| a.background.0.cmp(&b.background.0))
        });
        pairs
    }

    /// Where the check cannot tell what is behind the text, so it is in no pair.
    #[must_use]
    pub fn contrast_unknown(&self) -> Vec<ContrastPlace> {
        uses(self).1
    }

    /// How many objects draw text the check does not measure: tables, markers, checkboxes,
    /// choice buttons, text entries, timers and progress meters.
    #[must_use]
    pub fn contrast_unchecked(&self) -> usize {
        self.slides()
            .chain(&self.masters)
            .chain(self.banks.iter().flat_map(|bank| &bank.slides))
            .flat_map(|slide| {
                slide
                    .objects
                    .iter()
                    .chain(slide.layers.iter().flat_map(|layer| &layer.objects))
            })
            .filter(|object| {
                matches!(
                    object.kind,
                    ObjectKind::Table { .. }
                        | ObjectKind::Marker { .. }
                        | ObjectKind::Checkbox { .. }
                        | ObjectKind::RadioGroup { .. }
                        | ObjectKind::TextEntry { .. }
                        | ObjectKind::Timer { .. }
                        | ObjectKind::ProgressMeter { .. }
                )
            })
            .count()
    }
}

/// Apply `fixes` to every place of their pairs.
///
/// All places are measured before anything is written, so one fix never feeds the next.
/// The answers of a question share one colour but can lie on several backgrounds: the new
/// colour is kept only when the worst of them reads better than before. An object keeps its
/// old colour when the new one would be harder to read in one of its states, or on another
/// slide that draws it.
pub fn fix_contrast(course: &mut Course, fixes: &[ContrastFix]) -> ContrastChange {
    let fixes: Vec<(Rgba, Rgba, Rgba)> = fixes
        .iter()
        .filter_map(|f| {
            Some((
                parse_color(&f.text)?,
                parse_color(&f.background)?,
                parse_color(&f.color)?,
            ))
        })
        .filter(|(old, _, new)| old != new)
        .collect();
    let (uses, _) = uses(course);
    let mut skipped: Vec<ContrastPlace> = Vec::new();
    // One entry for a text colour of an owner, with the colour to write.
    let mut planned: Vec<(&Use, Rgba)> = Vec::new();
    for u in uses.iter().filter(|u| !u.reads()) {
        if planned
            .iter()
            .any(|(done, _)| done.same_owner(u) && done.text == u.text)
        {
            continue;
        }
        let backgrounds: Vec<Rgba> = uses
            .iter()
            .filter(|other| other.same_owner(u) && other.text == u.text)
            .map(|other| other.background)
            .collect();
        let worst = |color: Rgba| {
            backgrounds
                .iter()
                .map(|bg| contrast_ratio(color.over(*bg), *bg))
                .fold(f64::INFINITY, f64::min)
        };
        // Whether a fix writes `new` on `bg`: the author has seen that pair.
        let named = |bg: &Rgba, new: Rgba| {
            fixes
                .iter()
                .any(|(old, on, to)| *old == u.text && on == bg && *to == new)
        };
        let candidates = fixes
            .iter()
            .filter(|(old, bg, _)| *old == u.text && backgrounds.contains(bg))
            .map(|(_, _, new)| *new);
        let best = if u.part == UsePart::Object {
            let object = u
                .object
                .as_deref()
                .and_then(|id| course.slide(&u.slide)?.object(id))
                .map(|(object, _)| object);
            // On the background of the fix the author has seen the new colour; anywhere else,
            // another fix's background too, it must not read worse than the old one.
            let best = candidates.max_by(|a, b| worst(*a).total_cmp(&worst(*b)));
            let spoiled = best.is_some_and(|new| {
                object.is_some_and(|o| spoils_a_state(o, u.text, new, u.minimum))
                    || backgrounds
                        .iter()
                        .any(|bg| !named(bg, new) && spoils(u.text, new, *bg, u.minimum))
            });
            if spoiled {
                let place = ContrastPlace {
                    slide: u.slide.clone(),
                    object: u.object.clone(),
                };
                if !skipped.contains(&place) {
                    skipped.push(place);
                }
                None
            } else {
                best
            }
        } else {
            candidates
                .filter(|new| worst(*new) > worst(u.text))
                .max_by(|a, b| worst(*a).total_cmp(&worst(*b)))
        };
        if let Some(new) = best {
            planned.push((u, new));
        }
    }
    let planned: Vec<(String, Option<String>, UsePart, Rgba, Color)> = planned
        .into_iter()
        .map(|(u, new)| (u.slide.clone(), u.object.clone(), u.part, u.text, hex(new)))
        .collect();

    let theme = course.theme.clone();
    let mut changed = 0usize;
    // An object with several colours is written once, from the colours it had.
    let mut done: BTreeSet<(String, String)> = BTreeSet::new();
    for (slide_id, object_id, part, _, new) in &planned {
        let Some(slide) = course.slide_mut(slide_id) else {
            continue;
        };
        let wrote = match object_id {
            Some(id) => {
                if !done.insert((slide_id.clone(), id.clone())) {
                    continue;
                }
                let colors: Vec<(Rgba, &Color)> = planned
                    .iter()
                    .filter(|(s, o, ..)| s == slide_id && o.as_ref() == Some(id))
                    .map(|(_, _, _, old, new)| (*old, new))
                    .collect();
                slide
                    .objects
                    .iter_mut()
                    .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
                    .find(|object| &object.id == id)
                    .is_some_and(|object| write_object(object, &theme, &colors))
            }
            None => slide
                .question
                .as_mut()
                .is_some_and(|question| write_question(question, *part, &theme, new)),
        };
        if wrote {
            changed = changed.saturating_add(1);
        }
    }
    ContrastChange { changed, skipped }
}

/// Change the text colours of one object by what they resolve to, all at once.
fn write_object(object: &mut Object, theme: &crate::Theme, colors: &[(Rgba, &Color)]) -> bool {
    let new_for = |old: Rgba| {
        colors
            .iter()
            .find(|(from, _)| *from == old)
            .map(|(_, new)| (*new).clone())
    };
    let (style, runs): (&mut TextStyle, &mut [TextRun]) = match &mut object.kind {
        ObjectKind::Text { style, runs, .. } => (style, runs.as_mut_slice()),
        ObjectKind::Shape {
            text: Some(text), ..
        } => (&mut text.style, text.runs.as_mut_slice()),
        ObjectKind::Button { fill, style, .. } => {
            // A button has one text colour, so there is only one new one.
            let Some((_, new)) = colors.first() else {
                return false;
            };
            let style = style.get_or_insert_with(|| button_default_style(fill, None));
            style.color = (*new).clone();
            return true;
        }
        _ => return false,
    };
    let (style_color, link_color) = resolved_text_colors(style, theme);
    let mut wrote = false;
    for run in runs {
        let own = run.color.as_ref().and_then(parse_color);
        // Text in the box's own colour follows the box.
        if own.is_none() && run.link.is_none() {
            continue;
        }
        let shown = own.unwrap_or(link_color);
        if let Some(new) = new_for(shown) {
            run.color = Some(new);
            wrote = true;
        }
    }
    if let Some(new) = new_for(style_color) {
        style.color = new;
        wrote = true;
    }
    wrote
}

fn write_question(
    question: &mut Question,
    part: UsePart,
    theme: &crate::Theme,
    new: &Color,
) -> bool {
    // The sizes the player draws an unstyled prompt and unstyled answers at. The other
    // defaults follow the theme's fonts as no style does.
    let (style, size) = match part {
        UsePart::Prompt => (&mut question.prompt_style, 28.0),
        UsePart::Answer => (&mut question.answer_style, 22.0),
        UsePart::Object => return false,
    };
    let style = style.get_or_insert_with(|| TextStyle {
        size,
        color: hex(resolve_theme_text(theme)),
        ..TextStyle::default()
    });
    style.color = new.clone();
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::NORMAL_CONTRAST;
    use serde_json::json;

    fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r, g, b, a: 255 }
    }

    fn text_object(id: &str, color: &str, y: f32) -> Object {
        serde_json::from_value(json!({
            "id": id,
            "kind": { "type": "text", "text": "Words", "style": { "size": 18.0, "color": color } },
            "frame": { "x": 40.0, "y": y, "w": 300.0, "h": 40.0 },
        }))
        .expect("object")
    }

    fn course() -> Course {
        let mut course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": "c",
            "title": "Readable",
            "scenes": [{ "id": "s", "title": "S", "slides": [{ "id": "one", "title": "One" }] }],
        }))
        .expect("course");
        course.theme.background = Color("#FFFFFF".to_owned());
        course
    }

    fn color_of(course: &Course, id: &str) -> String {
        let slide = course.slides().next().expect("slide");
        match &slide.object(id).expect("object").0.kind {
            ObjectKind::Text { style, .. } => style.color.0.clone(),
            _ => panic!("not text"),
        }
    }

    fn nearest_fixes(course: &Course) -> Vec<ContrastFix> {
        course
            .contrast_pairs()
            .into_iter()
            .map(|p| ContrastFix {
                text: p.text,
                background: p.background,
                color: p.nearest,
            })
            .collect()
    }

    #[test]
    fn a_readable_colour_stays_as_it_is() {
        let ink = rgb(0x1F, 0x1F, 0x1F);
        assert_eq!(nearest_readable(ink, WHITE, NORMAL_CONTRAST), ink);
    }

    #[test]
    fn the_nearest_shade_just_passes_and_goes_the_shorter_way() {
        let grey = rgb(0x99, 0x99, 0x99);
        let on_white = nearest_readable(grey, WHITE, NORMAL_CONTRAST);
        assert!(contrast_ratio(on_white, WHITE) >= NORMAL_CONTRAST - 1e-4);
        assert!(contrast_ratio(on_white, WHITE) < 4.7, "{on_white:?}");
        let on_black = nearest_readable(rgb(0x40, 0x40, 0x60), BLACK, NORMAL_CONTRAST);
        assert!(contrast_ratio(on_black, BLACK) >= NORMAL_CONTRAST - 1e-4);
        assert!(on_black.r > 0x40);
    }

    #[test]
    fn an_impossible_minimum_gives_black_or_white() {
        let light = rgb(0xEE, 0xEE, 0xEE);
        assert_eq!(nearest_readable(light, light, 21.0), BLACK);
        let dark = rgb(0x20, 0x20, 0x20);
        assert_eq!(nearest_readable(dark, dark, 21.0), WHITE);
    }

    #[test]
    fn places_of_one_pair_share_a_row_and_one_fix() {
        let mut course = course();
        let slide = &mut course.scenes[0].slides[0];
        slide.objects = vec![
            text_object("a", "#BBBBBB", 20.0),
            text_object("b", "#bbbbbb", 80.0),
            text_object("c", "#222222", 140.0),
        ];
        let pairs = course.contrast_pairs();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].places.len(), 2);
        let fixes = nearest_fixes(&course);
        assert_eq!(fix_contrast(&mut course, &fixes).changed, 2);
        assert_eq!(color_of(&course, "a"), color_of(&course, "b"));
        assert_eq!(color_of(&course, "c"), "#222222");
        assert!(course.contrast_pairs().is_empty());
    }

    #[test]
    fn text_over_an_unknown_background_is_never_changed() {
        let mut course = course();
        let picture: Object = serde_json::from_value(json!({
            "id": "photo",
            "kind": { "type": "image", "src": "photo.png", "alt": "A photo" },
            "frame": { "x": 0.0, "y": 0.0, "w": 600.0, "h": 200.0 },
        }))
        .expect("image");
        course.scenes[0].slides[0].objects = vec![picture, text_object("a", "#BBBBBB", 20.0)];
        assert!(course.contrast_pairs().is_empty());
        let fix = ContrastFix {
            text: Color("#BBBBBB".to_owned()),
            background: Color("#FFFFFF".to_owned()),
            color: Color("#000000".to_owned()),
        };
        assert_eq!(fix_contrast(&mut course, &[fix]).changed, 0);
        assert_eq!(color_of(&course, "a"), "#BBBBBB");
    }

    #[test]
    fn two_fixes_never_feed_each_other() {
        let mut course = course();
        course.scenes[0].slides[0].objects = vec![
            text_object("a", "#BBBBBB", 20.0),
            text_object("b", "#CCCCCC", 80.0),
        ];
        let fix = |text: &str, color: &str| ContrastFix {
            text: Color(text.to_owned()),
            background: Color("#FFFFFF".to_owned()),
            color: Color(color.to_owned()),
        };
        fix_contrast(
            &mut course,
            &[fix("#BBBBBB", "#CCCCCC"), fix("#CCCCCC", "#000000")],
        );
        assert_eq!(color_of(&course, "a"), "#CCCCCC");
        assert_eq!(color_of(&course, "b"), "#000000");
    }

    #[test]
    fn a_run_colour_changes_without_the_rest_of_the_text() {
        let mut course = course();
        let mut object = text_object("a", "#222222", 20.0);
        if let ObjectKind::Text { text, runs, .. } = &mut object.kind {
            *text = "Dark pale".to_owned();
            *runs = serde_json::from_value(
                json!([{ "text": "Dark " }, { "text": "pale", "color": "#DDDDDD" }]),
            )
            .expect("runs");
        }
        course.scenes[0].slides[0].objects = vec![object];
        let fixes = nearest_fixes(&course);
        assert_eq!(fix_contrast(&mut course, &fixes).changed, 1);
        assert_eq!(color_of(&course, "a"), "#222222");
        assert!(course.contrast_pairs().is_empty());
    }

    #[test]
    fn an_unstyled_question_prompt_gets_a_style_in_the_new_colour() {
        let mut course = course();
        course.theme.text = Color("#CCCCCC".to_owned());
        course.scenes[0].slides[0].question = Some(
            serde_json::from_value(json!({
                "kind": "true_false",
                "prompt": "Is it readable?",
                "choices": [
                    { "id": "t", "text": "True", "correct": true },
                    { "id": "f", "text": "False" },
                ],
            }))
            .expect("question"),
        );
        assert!(!course.contrast_pairs().is_empty());
        let fixes = nearest_fixes(&course);
        assert!(fix_contrast(&mut course, &fixes).changed >= 1);
        let question = course.scenes[0].slides[0]
            .question
            .as_ref()
            .expect("question");
        let style = question.prompt_style.as_ref().expect("prompt style");
        assert_eq!(style.size, 28.0);
        assert!(course.contrast_pairs().is_empty());
    }

    fn panel(id: &str, fill: &str, initial_state: &str) -> Object {
        serde_json::from_value(json!({
            "id": id,
            "kind": { "type": "shape", "shape": "rectangle", "fill": fill },
            "frame": { "x": 0.0, "y": 0.0, "w": 600.0, "h": 300.0 },
            "initial_state": initial_state,
        }))
        .expect("panel")
    }

    #[test]
    fn a_hidden_pop_up_is_never_changed() {
        let mut course = course();
        let mut words = text_object("a", "#FFFFFF", 20.0);
        words.initial_state = "hidden".to_owned();
        course.scenes[0].slides[0].objects =
            vec![panel("dark", "#101820", "hidden"), words.clone()];
        assert!(course.contrast_pairs().is_empty());
        assert_eq!(course.contrast_unknown().len(), 1);
        // The text alone is hidden, or the panel alone.
        course.scenes[0].slides[0].objects = vec![words];
        assert!(course.contrast_pairs().is_empty());
        course.scenes[0].slides[0].objects = vec![
            panel("dark", "#101820", "hidden"),
            text_object("a", "#FFFFFF", 20.0),
        ];
        assert!(course.contrast_pairs().is_empty());
        // A visible panel over the hidden one settles the background.
        course.scenes[0].slides[0].objects = vec![
            panel("dark", "#101820", "hidden"),
            panel("light", "#FFFFFF", "normal"),
            text_object("a", "#FFFFFF", 20.0),
        ];
        assert_eq!(course.contrast_pairs().len(), 1);
    }

    fn state_button(state: serde_json::Value) -> Object {
        serde_json::from_value(json!({
            "id": "b",
            "kind": {
                "type": "button",
                "label": "Go",
                "fill": "#FFFFFF",
                "style": { "size": 18.0, "color": "#DDDDDD" },
            },
            "frame": { "x": 40.0, "y": 40.0, "w": 160.0, "h": 48.0 },
            "states": [state],
        }))
        .expect("button")
    }

    #[test]
    fn a_colour_a_state_cannot_carry_is_skipped_and_reported() {
        for (state, skipped) in [
            (json!({ "name": "hover", "fill": "#101820" }), true),
            (json!({ "name": "selected", "fill": "#F0F0F0" }), false),
            (json!({ "name": "disabled", "fill": "#101820" }), false),
            (
                json!({ "name": "hover", "fill": "#101820", "text_style": { "color": "#FFFFFF" } }),
                false,
            ),
        ] {
            let mut course = course();
            course.scenes[0].slides[0].objects = vec![state_button(state.clone())];
            let fixes = nearest_fixes(&course);
            assert_eq!(fixes.len(), 1);
            let done = fix_contrast(&mut course, &fixes);
            assert_eq!(done.skipped.len(), usize::from(skipped), "{state}");
            assert_eq!(done.changed, usize::from(!skipped), "{state}");
        }
    }

    #[test]
    fn master_text_is_judged_on_every_slide_that_draws_it() {
        let mut course = course();
        let master: crate::Slide = serde_json::from_value(json!({
            "id": "m", "title": "Master", "background": "#FFFFFF",
        }))
        .expect("master");
        course.masters = vec![master];
        course.masters[0].objects = vec![text_object("a", "#DDDDDD", 20.0)];
        course.scenes[0].slides[0].master = Some("m".to_owned());
        course.scenes[0].slides[0].background = Some(Color("#101820".to_owned()));
        // Readable on the slide, not on the master: a dark shade would spoil the slide.
        let fixes = nearest_fixes(&course);
        assert_eq!(fixes.len(), 1);
        let done = fix_contrast(&mut course, &fixes);
        assert_eq!((done.changed, done.skipped.len()), (0, 1));

        course.scenes[0].slides[0].background = Some(Color("#F4F4F4".to_owned()));
        let fixes = nearest_fixes(&course);
        assert_eq!(fix_contrast(&mut course, &fixes).changed, 1);
    }

    #[test]
    fn only_objects_with_measured_text_count_as_unknown() {
        let mut course = course();
        let hidden = |id: &str, kind: serde_json::Value| -> Object {
            serde_json::from_value(json!({
                "id": id,
                "kind": kind,
                "frame": { "x": 0.0, "y": 0.0, "w": 600.0, "h": 300.0 },
                "initial_state": "hidden",
            }))
            .expect("object")
        };
        let objects = vec![
            hidden(
                "photo",
                json!({ "type": "image", "src": "p.png", "alt": "A photo" }),
            ),
            panel("empty", "", "hidden"),
            text_object("a", "#FFFFFF", 20.0),
        ];
        course.scenes[0].slides[0].objects = objects.clone();
        assert_eq!(course.contrast_unknown().len(), 1);
        // The same on a dialog layer.
        let mut layer: crate::Layer = serde_json::from_value(json!({
            "id": "layer", "name": "Layer", "duration_ms": 5000, "presentation": "dialog",
        }))
        .expect("layer");
        layer.objects = objects;
        let slide = &mut course.scenes[0].slides[0];
        slide.objects.clear();
        slide.layers = vec![layer];
        assert_eq!(course.contrast_unknown().len(), 1);
    }

    #[test]
    fn a_colour_is_judged_on_the_background_of_another_fix() {
        let mut course = course();
        let master: crate::Slide = serde_json::from_value(json!({
            "id": "m", "title": "Master", "background": "#FFFFFF",
        }))
        .expect("master");
        course.masters = vec![master];
        course.masters[0].objects = vec![text_object("a", "#808080", 20.0)];
        course.scenes[0].slides[0].master = Some("m".to_owned());
        course.scenes[0].slides[0].background = Some(Color("#707070".to_owned()));
        // Hard to read on both: each fix is right on its own background, and the dark one
        // on white would read worse on the slide.
        let fix = |background: &str, color: &str| ContrastFix {
            text: Color("#808080".to_owned()),
            background: Color(background.to_owned()),
            color: Color(color.to_owned()),
        };
        let fixes = [fix("#FFFFFF", "#6C6C6C"), fix("#707070", "#FFFFFF")];
        let done = fix_contrast(&mut course, &fixes);
        assert_eq!((done.changed, done.skipped.len()), (0, 1));
    }
}
