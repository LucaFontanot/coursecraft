//! Slide text that goes to another master or layout, or back to its own: it takes the levels
//! it finds there (see "Text by list level" in `docs/spec/course-model.md`).

use std::collections::BTreeMap;

use coursecraft_course::{
    Course, LevelLook, LevelLooks, ListKind, Object, ObjectKind, Slide, TextLevel, has_levels,
    level_looks, move_looks, paragraphs_for,
};

use crate::{EngineError, Result};

/// The looks the texts of one slide follow, by object id.
#[derive(Default)]
pub(super) struct Followed {
    /// The master has levels. Without, the looks are those of the places alone.
    leveled: bool,
    looks: BTreeMap<String, Box<LevelLooks>>,
}

impl Followed {
    /// What the texts of `slide` follow in `course`: nothing on a slide that hides the
    /// master's graphics.
    pub(super) fn on(course: &Course, slide: &Slide) -> Self {
        if slide.hide_master_graphics {
            return Self::default();
        }
        let Some(master) = slide.master.as_deref().and_then(|id| course.master(id)) else {
            return Self::default();
        };
        let places = course.design_places(&master.id);
        Self::of(slide, course.text_levels(master), places)
    }

    /// What the texts of `slide` followed where it comes from: `layouts` holds its layout and
    /// the layout's slide master.
    pub(super) fn brought(slide: &Slide, layouts: &[Slide]) -> Self {
        if slide.hide_master_graphics {
            return Self::default();
        }
        let find = |id: Option<&str>| layouts.iter().find(|m| Some(m.id.as_str()) == id);
        let Some(layout) = find(slide.master.as_deref()) else {
            return Self::default();
        };
        let parent = find(layout.master.as_deref());
        let levels = match parent {
            Some(parent) if layout.text_levels.is_empty() => &parent.text_levels,
            _ => &layout.text_levels,
        };
        let own = layout.objects.iter().filter(|o| o.is_placeholder());
        let above = parent
            .filter(|_| !layout.hide_master_graphics)
            .into_iter()
            .flat_map(|parent| &parent.objects)
            .filter(|place| place.is_placeholder())
            .filter(|place| !layout.objects.iter().any(|o| o.id == place.id));
        Self::of(slide, levels, own.chain(above))
    }

    fn of<'a>(
        slide: &Slide,
        levels: &[TextLevel],
        places: impl IntoIterator<Item = &'a Object>,
    ) -> Self {
        let looks = places
            .into_iter()
            .filter(|place| has_levels(place))
            .filter_map(|place| {
                let filler = slide
                    .place_filler(&place.id, place.placeholder?)
                    .filter(|filler| matches!(filler.kind, ObjectKind::Text { .. }))?;
                let looks = level_looks(place, levels)?;
                Some((filler.id.clone(), Box::new(looks)))
            })
            .collect();
        Self {
            leveled: !levels.is_empty(),
            looks,
        }
    }
}

fn too_many_runs() -> EngineError {
    EngineError::Invalid("the text would need more than 1000 runs".to_owned())
}

/// Move `object` from the looks `from` to `to` where it still has the first.
fn move_text(object: &mut Object, from: &LevelLooks, to: &LevelLooks) -> Result<()> {
    let moved = move_looks(&mut object.kind, Some((&from[0], &to[0])), |_, level| {
        let level = usize::from(level);
        Some((from.get(level)?, to.get(level)?))
    });
    if moved { Ok(()) } else { Err(too_many_runs()) }
}

/// The texts of `slide` go from the levels they followed `before` to those they follow
/// `after`. `originals` are the objects as they were before they took the style of their new
/// place, when they did: text the author changed keeps its change.
pub(super) fn go_to(
    slide: &mut Slide,
    before: &Followed,
    originals: Option<&[Object]>,
    after: &Followed,
) -> Result<()> {
    if !before.leveled && !after.leveled {
        return Ok(());
    }
    for object in &mut slide.objects {
        let Some(to) = after.looks.get(&object.id) else {
            continue;
        };
        let mut text = match originals {
            Some(originals) => match originals.iter().find(|o| o.id == object.id) {
                Some(original) => original.clone(),
                None => continue,
            },
            None => object.clone(),
        };
        // A text that filled no place, and took the style of its new one, goes from its own look.
        let own = || level_looks(&text, &[]).filter(|_| originals.is_some());
        let from = before.looks.get(&object.id).cloned();
        let Some(from) = from.or_else(|| own().map(Box::new)) else {
            continue;
        };
        if originals.is_none() && from == *to {
            continue;
        }
        move_text(&mut text, &from, to)?;
        take_characters_and_lists(object, text.kind);
        super::text::refit_text_frame(object);
    }
    Ok(())
}

/// Give a text box the fonts, sizes, colours, runs and lists of `from`, and nothing else.
fn take_characters_and_lists(object: &mut Object, from: ObjectKind) {
    if let (
        ObjectKind::Text {
            style,
            runs,
            paragraphs,
            ..
        },
        ObjectKind::Text {
            style: new_style,
            runs: new_runs,
            paragraphs: new_paragraphs,
            ..
        },
    ) = (&mut object.kind, from)
    {
        style.font = new_style.font;
        style.size = new_style.size;
        style.color = new_style.color;
        *runs = new_runs;
        *paragraphs = new_paragraphs;
    }
}

/// The texts of `slide` have just been given the plain style of their places: give each
/// paragraph the look of its level. Lists that still are those `before` gave go to the new
/// ones; with no `before`, all of them do.
pub(super) fn after_reset(
    slide: &mut Slide,
    before: Option<&Followed>,
    after: &Followed,
) -> Result<()> {
    if !after.leveled && !before.is_some_and(|before| before.leveled) {
        return Ok(());
    }
    for object in &mut slide.objects {
        let Some(to) = after.looks.get(&object.id) else {
            continue;
        };
        let ObjectKind::Text { style, .. } = &object.kind else {
            continue;
        };
        let place = LevelLook {
            font: style.font.clone(),
            size: style.size,
            color: style.color.clone(),
            list: ListKind::None,
            bullet: None,
            bullet_color: None,
            margin_left: None,
            indent: None,
        };
        let lists = match before {
            Some(before) => before.looks.get(&object.id),
            None => Some(to),
        };
        let from: LevelLooks = std::array::from_fn(|level| {
            let list = lists.and_then(|looks| looks.get(level)).unwrap_or(&place);
            LevelLook {
                font: place.font.clone(),
                size: place.size,
                color: place.color.clone(),
                ..list.clone()
            }
        });
        if before.is_none() {
            set_lists(&mut object.kind, to);
        }
        move_text(object, &from, to)?;
        super::text::refit_text_frame(object);
    }
    Ok(())
}

/// The slides of `followed` have just been given another master and the plain style of its
/// places: their texts take the looks of its levels.
pub(super) fn after_new_master(course: &mut Course, followed: &[(String, Followed)]) -> Result<()> {
    for (id, before) in followed {
        let Some(slide) = course.play_slide(id) else {
            continue;
        };
        let after = Followed::on(course, slide);
        if let Some(slide) = course.play_slide_mut(id) {
            after_reset(slide, Some(before), &after)?;
        }
    }
    Ok(())
}

/// Give every paragraph the list of its level, whatever it has.
fn set_lists(kind: &mut ObjectKind, looks: &LevelLooks) {
    let ObjectKind::Text {
        text, paragraphs, ..
    } = kind
    else {
        return;
    };
    let mut list = paragraphs_for(text, paragraphs);
    for paragraph in &mut list {
        if let Some(look) = looks.get(usize::from(paragraph.level)) {
            paragraph.list = look.list;
            paragraph.bullet.clone_from(&look.bullet);
            paragraph.bullet_color.clone_from(&look.bullet_color);
            paragraph.margin_left = look.margin_left;
            paragraph.indent = look.indent;
        }
    }
    *paragraphs = list;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    fn slide(id: &str, extra: serde_json::Value) -> Slide {
        let mut value = json!({ "id": id, "title": id });
        for (key, field) in extra.as_object().expect("fields") {
            value[key] = field.clone();
        }
        serde_json::from_value(value).expect("slide")
    }

    #[test]
    fn a_pasted_slide_goes_from_the_levels_it_had_to_those_it_finds() {
        let body = |place: bool| {
            let mut body = json!({
                "id": "body", "frame": { "x": 0, "y": 0, "w": 600, "h": 300 },
                "kind": { "type": "text", "text": "First\nSecond\nThird",
                    "paragraphs": [{}, { "level": 1 }, { "level": 1 }],
                    "style": { "font": "Inter", "size": 20, "color": "#000000" } }
            });
            if place {
                body["placeholder"] = json!("text");
            }
            body
        };
        let top = |levels: serde_json::Value| slide("top", json!({ "text_levels": levels }));
        let layout = slide(
            "layout",
            json!({ "master": "top", "objects": [body(true)] }),
        );
        let mut pasted = slide("s", json!({ "master": "layout", "objects": [body(false)] }));
        let there = [top(json!([{}, { "size": 16 }])), layout.clone()];
        let here = [top(json!([{ "size": 30 }, { "size": 24 }])), layout];
        // The text as it left: the second paragraph follows its level, the third has its own.
        if let ObjectKind::Text { runs, .. } = &mut pasted.objects[0].kind {
            *runs = serde_json::from_value(json!([
                { "text": "First\n" }, { "text": "Second\n", "size": 16 },
                { "text": "Third", "size": 44 }
            ]))
            .expect("runs");
        }
        let before = Followed::brought(&pasted, &there);
        let after = Followed::brought(&pasted, &here);
        go_to(&mut pasted, &before, None, &after).expect("moved");
        let ObjectKind::Text { style, runs, .. } = &pasted.objects[0].kind else {
            panic!("text");
        };
        assert!((style.size - 30.0).abs() < 0.01);
        let sizes: Vec<_> = runs.iter().map(|run| run.size).collect();
        assert_eq!(sizes, [None, Some(24.0), Some(44.0)]);
    }
}
