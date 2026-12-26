//! Random draw from question banks at play time.
//!
//! A scene slide carrying `draw` is replaced by `count` slides from its bank.
//! The expansion is a pure function of the course and a draw seed, so preview,
//! published packages and resume all show the same questions.

use std::collections::BTreeMap;

use coursecraft_course::{BankDraw, Course, QuestionBank, Slide, best_draw_total, draw_units};

use crate::run;

/// Play order with every draw slide expanded.
///
/// Slides without `draw` are kept in course order. Each bank is shuffled once
/// with a seed mixed from `seed` and the bank id; draws take from the front of
/// that shuffled list in course order, so two draws from one bank never pick
/// the same question. A missing or short bank draws what exists and never panics.
pub(crate) fn play_order(course: &Course, seed: u32) -> Vec<&Slide> {
    play_order_with_origin(course, seed)
        .into_iter()
        .map(|(slide, _)| slide)
        .collect()
}

/// The draw slide that put bank slide `id` in the play order for `seed`, or
/// `None` when `id` was not drawn (a scene slide, or not picked).
pub(crate) fn draw_origin<'c>(course: &'c Course, seed: u32, id: &str) -> Option<&'c Slide> {
    play_order_with_origin(course, seed)
        .into_iter()
        .find(|(slide, _)| slide.id == id)
        .and_then(|(_, origin)| origin)
}

/// [`play_order`], each slide paired with the draw slide that drew it.
///
/// A draw takes first what it always includes, then the first free questions of the
/// shuffled bank, and shows them in the shuffled order. Questions sharing a
/// `draw_group` are taken whole, in the bank's order, at the place of their first
/// question. A bank without groups and a draw without `always` or `never` take the
/// front of the shuffled list.
pub(crate) fn play_order_with_origin(course: &Course, seed: u32) -> Vec<(&Slide, Option<&Slide>)> {
    let mut out: Vec<(&Slide, Option<&Slide>)> = Vec::new();
    // Per bank: the parts a draw takes whole, shuffled, taken ones left out.
    let mut per_bank: BTreeMap<&str, Vec<Vec<&Slide>>> = BTreeMap::new();

    for slide in course.slides() {
        let Some(draw) = &slide.draw else {
            out.push((slide, None));
            continue;
        };
        let Some(bank) = course.bank(&draw.bank) else {
            continue;
        };
        let left = per_bank
            .entry(bank.id.as_str())
            .or_insert_with(|| shuffled_units(bank, seed));
        // What another draw from this bank always includes is kept for it.
        let reserved: Vec<&String> = course
            .slides()
            .filter(|s| s.id != slide.id)
            .filter_map(|s| s.draw.as_ref())
            .filter(|d| d.bank == draw.bank)
            .flat_map(|d| d.always.iter())
            .collect();
        let picked = pick_units(left, draw, &reserved);
        let mut kept = Vec::with_capacity(left.len());
        for (unit, take) in std::mem::take(left).into_iter().zip(picked) {
            if take {
                out.extend(unit.into_iter().map(|drawn| (drawn, Some(slide))));
            } else {
                kept.push(unit);
            }
        }
        *left = kept;
    }
    out
}

/// The bank's questions and groups in this session's order: every question shuffled
/// with a seed mixed from `seed` and the bank id, each group at its first one.
fn shuffled_units(bank: &QuestionBank, seed: u32) -> Vec<Vec<&Slide>> {
    let ids: Vec<String> = bank.slides.iter().map(|s| s.id.clone()).collect();
    let shuffled = run::shuffled_ids(&ids, run::seed_for(&bank.id, seed));
    let place: BTreeMap<&str, usize> = shuffled
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut units: Vec<(usize, Vec<&Slide>)> = draw_units(&bank.slides)
        .into_iter()
        .map(|unit| {
            let slides: Vec<&Slide> = unit.iter().filter_map(|i| bank.slides.get(*i)).collect();
            let first = slides
                .iter()
                .filter_map(|s| place.get(s.id.as_str()).copied())
                .min()
                .unwrap_or(usize::MAX);
            (first, slides)
        })
        .collect();
    units.sort_by_key(|(first, _)| *first);
    units.into_iter().map(|(_, slides)| slides).collect()
}

/// Which of `units` the draw takes: the ones it always includes while they fit, then the
/// first others that still let it reach the largest possible total up to its count.
fn pick_units(units: &[Vec<&Slide>], draw: &BankDraw, reserved: &[&String]) -> Vec<bool> {
    let names = |unit: &[&Slide], id: &str| unit.iter().any(|s| s.id == id);
    let refused = |unit: &[&Slide]| draw.never.iter().any(|id| names(unit, id));
    let mut left = draw.count as usize;
    let mut taken = vec![false; units.len()];
    for (slot, unit) in taken.iter_mut().zip(units) {
        if unit.len() <= left && !refused(unit) && draw.always.iter().any(|id| names(unit, id)) {
            *slot = true;
            left = left.saturating_sub(unit.len());
        }
    }
    let free: Vec<usize> = units
        .iter()
        .enumerate()
        .filter(|(i, unit)| {
            !taken.get(*i).copied().unwrap_or(true)
                && !refused(unit)
                && !reserved.iter().any(|id| names(unit, id))
        })
        .map(|(i, _)| i)
        .collect();
    let sizes: Vec<usize> = free
        .iter()
        .filter_map(|i| units.get(*i).map(Vec::len))
        .collect();
    // Single questions always fill the draw, so only groups need a look ahead.
    let grouped = sizes.iter().any(|n| *n > 1);
    let mut goal = if grouped {
        best_draw_total(&sizes, left)
    } else {
        left.min(sizes.len())
    };
    for (k, (i, size)) in free.iter().zip(&sizes).enumerate() {
        if *size > goal {
            continue;
        }
        let after = goal.saturating_sub(*size);
        let rest = sizes.get(k.saturating_add(1)..).unwrap_or(&[]);
        if !grouped || best_draw_total(rest, after) == after {
            if let Some(slot) = taken.get_mut(*i) {
                *slot = true;
            }
            goal = after;
        }
    }
    taken
}

/// The expanded play order restricted to `ids`, in play order. A slide is
/// kept when its own id is in `ids`, or when the draw slide that drew it is
/// in `ids` (a drawn bank question carries its draw slide's id in a preview
/// subset, never its own).
pub(crate) fn filter_subset<'c>(
    course: &'c Course,
    seed: u32,
    ids: &[String],
) -> Vec<(&'c Slide, Option<&'c Slide>)> {
    play_order_with_origin(course, seed)
        .into_iter()
        .filter(|(slide, origin)| {
            ids.iter().any(|id| id == &slide.id)
                || origin.is_some_and(|o| ids.iter().any(|id| id == &o.id))
        })
        .collect()
}

/// Position of `id` in `slides` (the play order, which a partial preview may
/// narrow to a subset): the slide itself if present, else the first slide that
/// the draw slide `id` drew and that is also in `slides`, else `None`.
pub(crate) fn position_in_expanded(
    course: &Course,
    slides: &[&Slide],
    draw_seed: u32,
    id: &str,
) -> Option<usize> {
    if let Some(pos) = slides.iter().position(|s| s.id == id) {
        return Some(pos);
    }
    // Not in the play order. Only a draw slide has an indirect position.
    play_order_with_origin(course, draw_seed)
        .into_iter()
        .filter(|(_, origin)| origin.is_some_and(|o| o.id == id))
        .find_map(|(drawn, _)| slides.iter().position(|s| s.id == drawn.id))
}

/// Expanded start position: the course `start_slide` mapped through the
/// expansion when set; otherwise the first non-empty scene's start slide
/// (`Scene.start_slide`, or its first slide when unset) mapped through the
/// expansion; otherwise 0.
/// A course `start_slide` or a scene start naming a draw slide lands on its
/// first drawn question, exactly as a jump to that slide does.
pub(crate) fn expanded_start(course: &Course, slides: &[&Slide], draw_seed: u32) -> usize {
    match &course.start_slide {
        Some(id) => position_in_expanded(course, slides, draw_seed, id).unwrap_or(0),
        None => course
            .scenes
            .iter()
            .find_map(|scene| scene.start_slide_id())
            .and_then(|id| position_in_expanded(course, slides, draw_seed, id))
            .unwrap_or(0),
    }
}
