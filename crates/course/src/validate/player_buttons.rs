//! Triggers on the player's own buttons, and slides the learner cannot go on from.

use super::{Ctx, slide_has_forward_trigger};
use crate::{Course, Event, NavMode, PlayerButton, Slide};

/// Warn about a trigger on a button this slide does not show. A master's triggers
/// run on slides with settings of their own, and a bank question takes those of its
/// draw slide, so neither is judged here.
pub(super) fn check_player_button_event(
    course: &Course,
    cx: &mut Ctx<'_>,
    slide: &Slide,
    button: PlayerButton,
) {
    if cx.skip_warnings
        || course.master(&slide.id).is_some()
        || course.bank_slide(&slide.id).is_some()
    {
        return;
    }
    let settings = course.player_for(slide);
    let shown = match button {
        // Submit gives way to Previous and Next once the question is answered.
        PlayerButton::Next | PlayerButton::Previous => {
            settings.nav_available() || (course.bar_submits(slide) && course.player.show_nav)
        }
        PlayerButton::Submit => course.bar_submits(slide),
        PlayerButton::Menu => settings.menu_available(),
    };
    if !shown {
        cx.warn(format!(
            "the player does not show its {} button on this slide; the trigger never fires",
            button.name()
        ));
    }
}

/// Why the learner cannot go on from `slide`, with the field to look at. The last
/// slide is not judged here.
pub(super) fn dead_end(course: &Course, slide: &Slide) -> Option<(&'static str, String)> {
    if slide_has_forward_trigger(course, slide) {
        return None;
    }
    let name = if slide.title.is_empty() {
        slide.id.as_str()
    } else {
        slide.title.as_str()
    };
    let settings = course.player_for(slide);
    if !settings.show_bar {
        return Some((
            "player/show_bar",
            format!(
                "Slide \u{201C}{name}\u{201D} has the player bar turned off and no Next, Jump, or Exit trigger to move forward."
            ),
        ));
    }
    let menu_leads_on = settings.menu_available() && settings.navigation == NavMode::Free;
    (!menu_leads_on && next_is_replaced(course, slide)).then(|| {
        (
            "triggers",
            format!(
                "Slide \u{201C}{name}\u{201D} replaces what the player's Next button does, and no trigger on it moves forward."
            ),
        )
    })
}

/// Whether a trigger that always runs takes the place of Next.
fn next_is_replaced(course: &Course, slide: &Slide) -> bool {
    slide
        .triggers
        .iter()
        .chain(course.kept_master_triggers(slide))
        .any(|t| {
            !t.disabled
                && t.condition.is_none()
                && t.when
                    == Event::PlayerButtonPressed {
                        button: PlayerButton::Next,
                        replace: true,
                    }
        })
}
