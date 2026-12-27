//! What the checker looks for on a slide that becomes a column.

use std::collections::{HashMap, HashSet};

use super::uses::{Uses, pointed_at};
use super::{
    PhoneBlock, PhoneBlockKind, PhoneMetrics, PhonePlan, is_background, is_picture, phone_plan,
    shows_at_start,
};
use crate::{Course, Object, ObjectKind, Slide, Trigger};

/// The phone a slide is judged for, in points: a common one held upright.
const JUDGED_WINDOW: f32 = 390.0;
/// Something to touch must not be narrower or lower than this, in points.
const TOUCH_POINTS: f32 = 24.0;
/// The size of a label beside a box or circle, the room before it, and how much of its size
/// a letter and a line take at least.
const LABEL_SIZE: f32 = 22.0;
const LABEL_X: f32 = 34.0;
const LETTER: f32 = 0.45;
const LINE: f32 = 1.2;

/// How much larger the block with `object` is drawn, in a column of `width`.
fn scale_in(
    blocks: &[PhoneBlock],
    object: &str,
    width: f32,
    metrics: &PhoneMetrics,
) -> Option<f32> {
    blocks.iter().find_map(|block| {
        if block.kind == PhoneBlockKind::Card {
            let inner = (width - 2.0 * metrics.gap).max(1.0);
            return scale_in(&block.inner, object, inner, metrics);
        }
        (matches!(block.kind, PhoneBlockKind::Whole(_))
            && block.objects.iter().any(|id| id == object))
        .then(|| block.scale(width, metrics))
    })
}

/// Whether something to touch on a picture that covers the slide gets too small in a column.
pub(super) fn touch_gets_too_small(course: &Course, slide: &Slide) -> bool {
    let size = (
        course.slide_size.w.max(1) as f32,
        course.slide_size.h.max(1) as f32,
    );
    let uses = Uses::of(slide);
    let metrics = PhoneMetrics::new(size.0, JUDGED_WINDOW);
    let small = |w: f32, h: f32, scale: f32| w.min(h) * scale / metrics.unit < TOUCH_POINTS;
    let too_small = |picture: &Object, things: &[&Object], plan: &PhonePlan| {
        let width = metrics.column();
        let scale = scale_in(&plan.blocks, &picture.id, width, &metrics).or_else(|| {
            plan.sheets
                .iter()
                .find_map(|sheet| scale_in(&sheet.blocks, &picture.id, width, &metrics))
        });
        let Some(scale) = scale else {
            return false;
        };
        let regions = slide
            .question
            .iter()
            .filter(|question| question.hotspot_image.as_ref() == Some(&picture.id))
            .flat_map(|question| &question.regions);
        things
            .iter()
            // A marker keeps its size.
            .filter(|o| !matches!(o.kind, ObjectKind::Marker { .. } | ObjectKind::Path { .. }))
            .any(|o| small(o.frame.w, o.frame.h, scale))
            || regions.into_iter().any(|r| small(r.w, r.h, scale))
    };
    let covers = |o: &&Object| {
        is_picture(o) && is_background(o, size) && !o.phone.is_some_and(|phone| phone.hide)
    };
    let shown = |o: &Object| shows_at_start(slide, o);
    let mut base: Option<PhonePlan> = None;
    for picture in slide.objects.iter().filter(covers) {
        let things = uses.things_on(picture, &slide.objects, &slide.layers, size);
        let plan = base.get_or_insert_with(|| phone_plan(course, slide, &[], &shown));
        if too_small(picture, &things, plan) {
            return true;
        }
    }
    slide.layers.iter().any(|layer| {
        layer.objects.iter().filter(covers).any(|picture| {
            let things = uses.things_on(picture, &layer.objects, &[], size);
            !things.is_empty()
                && too_small(
                    picture,
                    &things,
                    &phone_plan(course, slide, &[layer.id.as_str()], &shown),
                )
        })
    })
}

/// The controls that get narrower on a phone while a label of theirs may need more lines than
/// they have room for. Letters are not measured, so this is a guess in the label's favour.
#[must_use]
pub fn phone_tight_labels(course: &Course, slide: &Slide, window_points: f32) -> Vec<String> {
    fn look(
        blocks: &[PhoneBlock],
        slide: &Slide,
        width: f32,
        metrics: &PhoneMetrics,
        out: &mut Vec<String>,
    ) {
        for block in blocks {
            if block.kind == PhoneBlockKind::Card {
                let inner = (width - 2.0 * metrics.gap).max(1.0);
                look(&block.inner, slide, inner, metrics, out);
            } else if block.kind == PhoneBlockKind::Control && block.frame.w > width {
                out.extend(
                    block
                        .objects
                        .iter()
                        .filter(|id| {
                            slide
                                .object(id)
                                .is_some_and(|(object, _)| is_tight(object, width))
                        })
                        .cloned(),
                );
            }
        }
    }
    let metrics = PhoneMetrics::new(course.slide_size.w as f32, window_points);
    let plan = phone_plan(course, slide, &[], &|object| shows_at_start(slide, object));
    let mut out = Vec::new();
    look(&plan.blocks, slide, metrics.column(), &metrics, &mut out);
    out
}

/// Whether a label of `object` needs more height than it has when the object is `width` wide.
fn is_tight(object: &Object, width: f32) -> bool {
    let needs = |label: &str, size: f32, before: f32| {
        let letters = label.trim().chars().count() as f32;
        let lines = (letters * size * LETTER / (width - before).max(1.0)).ceil();
        lines > 1.0 && lines * size * LINE > object.frame.h
    };
    match &object.kind {
        ObjectKind::Button { label, style, .. } => {
            let size = style.as_ref().map_or(20.0, |style| style.size);
            needs(label, size, 0.0)
        }
        ObjectKind::Checkbox { label, .. } => needs(label, LABEL_SIZE, LABEL_X),
        ObjectKind::RadioGroup { options, .. } => {
            let lines: f32 = options
                .iter()
                .map(|option| {
                    let letters = option.label.trim().chars().count() as f32;
                    (letters * LABEL_SIZE * LETTER / (width - LABEL_X).max(1.0))
                        .ceil()
                        .max(1.0)
                })
                .fold(0.0, f32::max);
            lines > 1.0 && lines * LABEL_SIZE * LINE * options.len().max(1) as f32 > object.frame.h
        }
        _ => false,
    }
}

/// The object of `hidden` that `trigger` waits for the learner to use.
fn gone<'t>(trigger: &'t Trigger, hidden: &HashSet<&str>) -> Option<&'t str> {
    pointed_at(&trigger.when).filter(|id| hidden.contains(id))
}

/// The objects of `slide` that are hidden on phones, and the groups all of whose members are.
fn hidden_on_phones(slide: &Slide) -> HashSet<&str> {
    let mut hidden: HashSet<&str> = HashSet::new();
    // A group is hidden when all its members are.
    let mut groups: HashMap<&str, bool> = HashMap::new();
    for object in slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| &layer.objects))
    {
        let hides = object.phone.is_some_and(|phone| phone.hide);
        if hides {
            hidden.insert(&object.id);
        }
        if let Some(group) = object.group.as_deref() {
            let all = groups.entry(group).or_insert(true);
            *all = *all && hides;
        }
    }
    hidden.extend(groups.into_iter().filter(|(_, all)| *all).map(|(id, _)| id));
    hidden
}

/// The videos hidden on phones that hold Next on `slide` under `next_requires:
/// videos_watched` and that nothing starts there, by the slide they play on: `slide`, or a
/// question it draws. The learner of the column cannot start them, so Next stays locked.
#[must_use]
pub fn phone_hidden_videos<'a>(
    course: &'a Course,
    slide: &'a Slide,
) -> Vec<(&'a Slide, Vec<String>)> {
    let mut out: Vec<(&Slide, Vec<String>)> = Vec::new();
    for guard in course.guard_videos_for_slide(slide) {
        let video = guard.object;
        let on = guard.trigger_owner;
        let ObjectKind::Video {
            autoplay,
            new_window,
            ..
        } = &video.kind
        else {
            continue;
        };
        // One that opens in a window of its own never starts by itself.
        if (*autoplay && !new_window)
            || video.editor_hidden
            || !video.phone.is_some_and(|phone| phone.hide)
        {
            continue;
        }
        let mut player = course.player_for(slide);
        if guard.source == crate::GuardVideoSource::DrawnQuestion {
            // The question's own settings go over those of the slide that draws it.
            player = player.for_slide(Some(on));
        }
        // Submit takes the place of Next until the question is closed; then the course's
        // setting decides.
        let next_comes =
            on.question.is_some() && player.submit_available() && course.player.show_nav;
        if player.next_requires != crate::NextRequirement::VideosWatched
            || !(player.nav_available() || next_comes)
            || player.phone_layout != crate::PhoneLayout::Column
            || super::phone_fallback(course, on).is_some()
            || started_on_phones(course, on, &video.id)
        {
            continue;
        }
        match out.iter_mut().find(|(known, _)| known.id == on.id) {
            Some((_, videos)) => videos.push(video.id.clone()),
            None => out.push((on, vec![video.id.clone()])),
        }
    }
    out
}

/// Whether a trigger plays `video` without an object that is hidden on phones.
fn started_on_phones(course: &Course, slide: &Slide, video: &str) -> bool {
    let plays = |trigger: &Trigger| {
        matches!(
            &trigger.action,
            crate::Action::PlayMedia { object } | crate::Action::ToggleMedia { object }
                if object == video
        )
    };
    let hidden = hidden_on_phones(slide);
    if super::uses::triggers(slide)
        .any(|trigger| plays(trigger) && gone(trigger, &hidden).is_none())
    {
        return true;
    }
    let of_masters: HashSet<&str> = course
        .master_layers(slide)
        .into_iter()
        .flat_map(|(master, _)| hidden_on_phones(master))
        .collect();
    course
        .kept_master_triggers(slide)
        .into_iter()
        .any(|trigger| !trigger.disabled && plays(trigger) && gone(trigger, &of_masters).is_none())
}

/// The objects hidden on phones that are the slide's only way on. Empty when something else
/// leads on, or when nothing does on the whole slide either.
#[must_use]
pub fn phone_hidden_way_on(course: &Course, slide: &Slide) -> Vec<String> {
    let hidden = hidden_on_phones(slide);
    if hidden.is_empty() {
        return Vec::new();
    }
    let mut rest = slide.clone();
    rest.triggers
        .retain(|trigger| gone(trigger, &hidden).is_none());
    for layer in &mut rest.layers {
        layer
            .triggers
            .retain(|trigger| gone(trigger, &hidden).is_none());
    }
    let ends = |slide: &Slide| crate::validate::player_buttons::dead_end(course, slide).is_some();
    if ends(slide) || !ends(&rest) {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for id in super::uses::triggers(slide)
        .filter(|trigger| crate::validate::leads_forward(trigger))
        .filter_map(|trigger| gone(trigger, &hidden))
    {
        if !out.iter().any(|known| known == id) {
            out.push(id.to_owned());
        }
    }
    out
}

/// The objects whose `phone.order` is no place in a column.
#[must_use]
pub fn phone_bad_orders(slide: &Slide) -> Vec<String> {
    slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| &layer.objects))
        .filter(|object| {
            object
                .phone
                .and_then(|phone| phone.order)
                .is_some_and(|order| order == 0 || order > crate::MAX_PHONE_ORDER)
        })
        .map(|object| object.id.clone())
        .collect()
}
