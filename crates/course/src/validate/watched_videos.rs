//! Videos that Next waits for (`next_requires: media_ends`) but nobody can start.

use super::Ctx;
use crate::{Action, Course, Event, NextRequirement, Object, ObjectKind, Slide, Trigger};

/// Warn about a video that must be watched and that nothing plays. Layer videos
/// and hidden ones do not hold Next.
pub(super) fn check_unplayable_videos(course: &Course, cx: &mut Ctx<'_>, slide: &Slide) {
    let rule = slide
        .player
        .as_ref()
        .and_then(|overrides| overrides.next_requires.as_ref())
        .unwrap_or(&course.player.next_requires);
    if *rule != NextRequirement::MediaEnds {
        return;
    }
    let triggers: Vec<&Trigger> = slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.triggers.iter()))
        .chain(course.kept_master_triggers(slide))
        .filter(|trigger| !trigger.disabled)
        .collect();
    for (oi, obj) in slide.objects.iter().enumerate() {
        if obj.start_state() != "hidden" && nothing_plays(obj, &triggers) {
            cx.with_field_index("objects", oi, |cx| {
                cx.warn(
                    "Next waits for this video, but nothing plays it: turn on autoplay or the \
                     video controls, or add a trigger that plays it",
                );
            });
        }
    }
}

/// A click starts a video by itself, unless the author's own click trigger on it
/// takes the click. A disabled video takes neither a click nor its control bar.
fn nothing_plays(obj: &Object, triggers: &[&Trigger]) -> bool {
    let ObjectKind::Video {
        autoplay,
        controls,
        new_window,
        ..
    } = &obj.kind
    else {
        return false;
    };
    let click_is_taken = triggers
        .iter()
        .any(|t| matches!(&t.when, Event::Click { object } if *object == obj.id));
    let played = triggers.iter().any(|t| {
        matches!(
            &t.action,
            Action::PlayMedia { object } | Action::ToggleMedia { object } if *object == obj.id
        )
    });
    let stays_disabled = obj.start_state() == "disabled"
        && !triggers
            .iter()
            .any(|t| matches!(&t.action, Action::ChangeState { object, .. } if *object == obj.id));
    let learner_cannot = stays_disabled || (controls.is_none() && !*new_window && click_is_taken);
    !*autoplay && !played && learner_cannot
}
