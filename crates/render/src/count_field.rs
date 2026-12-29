//! The buttons and keys that change the number of a "how many" question.

use coursecraft_logic::{Input, Player};
use egui::{Color32, Key, Modifiers, Rect, Sense, Stroke, Ui, vec2};

/// Whether the question on screen asks for a count.
pub(crate) fn asks(player: &Player<'_>) -> bool {
    player
        .current_slide()
        .and_then(|slide| slide.question.as_ref())
        .is_some_and(coursecraft_course::Question::asks_how_many)
}

/// The count one step from `entry`, or `None` at the end of the range. An empty field
/// steps to 1 or to 0.
pub(crate) fn step(entry: &str, up: bool) -> Option<String> {
    let max = coursecraft_course::MAX_COUNT;
    let next = match (entry.trim().parse::<u32>().ok(), up) {
        (None, true) => 1,
        (None, false) => 0,
        (Some(count), true) => count.checked_add(1).filter(|next| *next <= max)?,
        (Some(count), false) => count.checked_sub(1)?,
    };
    Some(next.to_string())
}

/// Up and Down in the field of a "how many" question.
pub(crate) fn keys(ui: &Ui, player: &Player<'_>, inputs: &mut Vec<Input>) {
    if !asks(player) || player.question_locked() || player.is_reviewing() {
        return;
    }
    let (up, down) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
        )
    });
    if up != down
        && let Some(text) = step(player.text_entry(), up)
    {
        inputs.push(Input::TextEntered { text });
    }
}

/// Where the minus (`up` false) or plus button stands in `field`. `None` in a field too
/// narrow for both buttons and a few digits, which is only typed in.
pub(crate) fn button_rect(field: Rect, up: bool) -> Option<Rect> {
    let side = field.height();
    let width = field.width();
    if !(side.is_finite() && side > 0.0 && width.is_finite()) || side * 3.5 > width {
        return None;
    }
    let from_end = if up { side } else { side * 2.0 };
    Some(Rect::from_min_size(
        egui::pos2(field.max.x - from_end, field.min.y),
        vec2(side, side),
    ))
}

/// Draw the minus and plus buttons at the end of `field` and return the room left for the
/// typed number; the whole field for any other question.
pub(crate) fn buttons(
    ui: &Ui,
    player: &Player<'_>,
    field: Rect,
    color: Color32,
    inputs: &mut Vec<Input>,
) -> Rect {
    let side = field.height();
    if !asks(player) {
        return field;
    }
    for up in [true, false] {
        let Some(rect) = button_rect(field, up) else {
            return field;
        };
        let next = step(player.text_entry(), up).filter(|_| !player.question_locked());
        let sense = if next.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, ui.scope_id().with(("count-step", up)), sense);
        let color = if next.is_some() {
            color
        } else {
            color.gamma_multiply(0.4)
        };
        let painter = ui.painter();
        if next.is_some() && response.hovered() {
            painter.rect_filled(rect.shrink(side * 0.12), 4.0, color.gamma_multiply(0.12));
        }
        let line = Stroke::new((side * 0.06).max(1.5), color);
        let arm = side * 0.18;
        let middle = rect.center();
        painter.hline(middle.x - arm..=middle.x + arm, middle.y, line);
        if up {
            painter.vline(middle.x, middle.y - arm..=middle.y + arm, line);
        }
        if response.clicked()
            && let Some(text) = next
        {
            inputs.push(Input::TextEntered { text });
        }
    }
    field.with_max_x(field.max.x - side * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn button_rect_rejects_zero_or_non_finite_height_fields() {
        let zero_h = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 0.0));
        assert!(button_rect(zero_h, true).is_none());
        assert!(button_rect(zero_h, false).is_none());

        let nan_h = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, f32::NAN));
        assert!(button_rect(nan_h, true).is_none());

        let normal = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 40.0));
        assert!(button_rect(normal, true).is_some());
        assert!(button_rect(normal, false).is_some());
    }
}
