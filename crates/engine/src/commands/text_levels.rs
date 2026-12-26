//! `master.set_text_levels`, and the look a paragraph takes when its level changes.

use coursecraft_course::{
    Course, LevelLooks, Object, Slide, TEXT_LEVELS, TextLevel, has_levels, level_looks, move_looks,
};
use serde_json::{Value as Json, json};

use super::{bad, keep_valid, req};
use crate::{EngineError, Result, Session};

/// Text to move from one set of looks to another: the slide, the object, before and after.
type Move = (String, String, Box<LevelLooks>, Box<LevelLooks>);

pub(super) fn master_set_text_levels(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "master.set_text_levels";
    let was_valid = s.is_playable();
    let mid: String = req(C, p, "master")?;
    let mut levels: Vec<TextLevel> = req(C, p, "levels")?;
    if levels.len() > TEXT_LEVELS {
        return Err(bad(C, "`levels` has more than 5 entries"));
    }
    if let Some((_, message)) = levels.iter().find_map(TextLevel::problem) {
        return Err(bad(C, message));
    }
    while levels
        .last()
        .is_some_and(|level| *level == TextLevel::default())
    {
        levels.pop();
    }
    let missing = || EngineError::NotFound(format!("master {mid:?} does not exist"));
    let before = s.course.master(&mid).ok_or_else(missing)?;
    // The masters whose text the change reaches: this one, and its layouts with no own levels.
    let reached: Vec<String> = std::iter::once(before)
        .chain(
            s.course
                .layouts_of(&mid)
                .filter(|layout| layout.text_levels.is_empty()),
        )
        .map(|master| master.id.clone())
        .collect();
    // A layout that gives up its own levels takes those of its master.
    let effective = if levels.is_empty() {
        s.course
            .layout_parent(before)
            .map_or_else(Vec::new, |parent| parent.text_levels.clone())
    } else {
        levels.clone()
    };
    let moves = moves(&s.course, before, &reached, &effective);
    for (slide, object, from, to) in &moves {
        let Some(object) = slide_of(&mut s.course, slide)
            .and_then(|slide| slide.objects.iter_mut().find(|o| o.id == *object))
        else {
            continue;
        };
        if !move_looks(&mut object.kind, Some((&from[0], &to[0])), |_, level| {
            let level = usize::from(level);
            Some((from.get(level)?, to.get(level)?))
        }) {
            return Err(bad(C, "exceeded 1000 text runs"));
        }
        super::text::refit_text_frame(object);
    }
    if let Some(master) = s.course.masters.iter_mut().find(|m| m.id == mid) {
        master.text_levels = levels;
    }
    keep_valid(s, was_valid)?;
    Ok(json!({ "master": mid, "texts": moves.len() }))
}

fn slide_of<'a>(course: &'a mut Course, id: &str) -> Option<&'a mut Slide> {
    if let Some(at) = course.masters.iter().position(|m| m.id == id) {
        return course.masters.get_mut(at);
    }
    if let Some(at) = course.templates.iter().position(|t| t.id == id) {
        return course.templates.get_mut(at);
    }
    course.play_slide_mut(id)
}

fn moves(course: &Course, master: &Slide, reached: &[String], levels: &[TextLevel]) -> Vec<Move> {
    let old = course.text_levels(master);
    let looks = |place: &Object| {
        let from = level_looks(place, old)?;
        let to = level_looks(place, levels)?;
        Some((Box::new(from), Box::new(to)))
    };
    let mut out: Vec<Move> = Vec::new();
    for master in course.masters.iter().filter(|m| reached.contains(&m.id)) {
        for place in master.objects.iter().filter(|o| has_levels(o)) {
            if let Some((from, to)) = looks(place) {
                out.push((master.id.clone(), place.id.clone(), from, to));
            }
        }
    }
    let slides = course
        .slides()
        .chain(course.banks.iter().flat_map(|bank| &bank.slides))
        .chain(&course.templates)
        .filter(|slide| slide.master.as_ref().is_some_and(|id| reached.contains(id)));
    for slide in slides {
        for place in course.all_slide_placeholders(slide) {
            if has_levels(place)
                && let Some(kind) = place.placeholder
                && let Some(object) = slide.place_filler(&place.id, kind)
                && matches!(object.kind, coursecraft_course::ObjectKind::Text { .. })
                && let Some((from, to)) = looks(place)
            {
                out.push((slide.id.clone(), object.id.clone(), from, to));
            }
        }
    }
    out
}

/// Before the paragraphs `start..end` of a text go to `level`, give them the look of that level
/// where they still have the look of their own. Nothing happens without levels on the master.
pub(super) fn follow_level(
    s: &mut Session,
    (slide, object): (&str, &str),
    (start, end): (Option<usize>, Option<usize>),
    level: Option<u8>,
) -> Result<()> {
    let Some(level) = level else {
        return Ok(());
    };
    let looks = s.course.slide(slide).and_then(|slide| {
        let object = slide.objects.iter().find(|o| o.id == object)?;
        s.course.text_level_looks(slide, object)
    });
    let Some(looks) = looks else {
        return Ok(());
    };
    let (start, end) = (start.unwrap_or(0), end.unwrap_or(usize::MAX));
    let object = super::find_object_mut(super::slide_mut(s, slide)?, object)?;
    if matches!(object.kind, coursecraft_course::ObjectKind::Text { .. })
        && !move_looks(&mut object.kind, None, |at, old| {
            if !(start..end).contains(&at) {
                return None;
            }
            Some((looks.get(usize::from(old))?, looks.get(usize::from(level))?))
        })
    {
        return Err(bad("text.set_paragraphs", "exceeded 1000 text runs"));
    }
    Ok(())
}
