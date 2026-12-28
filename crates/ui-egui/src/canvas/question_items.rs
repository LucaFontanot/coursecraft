//! The prompt and the answers of a question as canvas items: each answer row of a choice
//! question, or the whole answer block of the other kinds that draw their answers.
//!
//! Each is selectable and has the normal move and resize handles. A drag runs on the hotspot
//! region drag ops (`RegionMove`, `RegionResize`) with the item's key as the drag's id, and
//! its end dispatches `question.set_prompt_frame`, `question.set_choice_frame` or
//! `question.set_rows_frame`, one undo step. Positions come from `coursecraft_course::question_layout`, the same function the
//! player draws with. An answer drawn by its own text box is not an item: the text box is an
//! ordinary object.

use super::drag_handles::{CanvasDrag, DragOp, ResizeHandle, compute_drag_frame};
use super::hit_test::{HANDLE_HIT_PX, get_handle_centers, handle_cursor, pick_object};
use super::overlays::draw_dashed_rect;
use crate::Editor;
use coursecraft_course::question_layout::{
    QuestionGrid, has_own_prompt, kind_has_answer_block, placed_rows, question_layout,
};
use coursecraft_render::{DrawItem, Hit, SlideTransform, Visual};
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

/// Key of the drawn prompt.
pub(crate) const PROMPT_KEY: &str = "qi:prompt";
/// Key of the answer block.
pub(crate) const ROWS_KEY: &str = "qi:rows";
const CHOICE_PREFIX: &str = "qi:choice:";
const REGION_PREFIX: &str = "qi:region:";

/// Key of the answer `id`.
pub(crate) fn choice_key(id: &str) -> String {
    format!("{CHOICE_PREFIX}{id}")
}

/// Key of the hotspot region `id`, which has its own drag ids and is only picked by it.
pub(crate) fn region_key(id: &str) -> String {
    format!("{REGION_PREFIX}{id}")
}

/// The hotspot region picked on the canvas.
pub(crate) fn picked_region(editor: &Editor) -> Option<&str> {
    if editor.selection.object.is_some() {
        return None;
    }
    editor
        .ui
        .question
        .selected_item
        .as_deref()?
        .strip_prefix(REGION_PREFIX)
}

/// Drop the pick when another slide is shown, and carry out an arrow-key nudge of it as one
/// undo step. Runs on every canvas frame, which knows where the items are drawn.
pub(crate) fn update(editor: &mut Editor, composed: &[DrawItem]) {
    let question = &mut editor.ui.question;
    if question.item_slide != editor.selection.slide {
        question.item_slide.clone_from(&editor.selection.slide);
        question.selected_item = None;
    }
    let Some(by) = question.pending_nudge.take() else {
        return;
    };
    if editor.selection.object.is_some() || editor.selection.layer.is_some() {
        return;
    }
    if let Some(id) = picked_region(editor).map(str::to_owned) {
        let region = editor
            .session
            .course
            .slide(&editor.selection.slide)
            .and_then(|slide| slide.question.as_ref())
            .and_then(|q| q.regions.iter().find(|r| r.id == id));
        if let Some(r) = region {
            let params = serde_json::json!({
                "slide": editor.selection.slide,
                "id": id,
                "x": r.x + by.x,
                "y": r.y + by.y,
                "w": r.w,
                "h": r.h,
            });
            editor.run("question.update_region", params);
        }
        return;
    }
    let all = items(editor, composed);
    if let Some((key, rect)) = selected(editor, &all) {
        commit(editor, &key, rect.translate(by));
    }
}

/// Whether a drag id names a question item (and not a hotspot region).
pub(crate) fn is_item_key(key: &str) -> bool {
    key == PROMPT_KEY || key == ROWS_KEY || key.starts_with(CHOICE_PREFIX)
}

fn to_rect(r: coursecraft_course::Rect) -> Rect {
    Rect::from_min_size(pos2(r.x, r.y), vec2(r.w, r.h))
}

/// The block the answers are drawn in: the author's frame, else as wide as the grid and as
/// tall as what is drawn. `None` when the question draws no answers of its own.
fn answer_block(
    composed: &[DrawItem],
    question: &coursecraft_course::Question,
    grid: &QuestionGrid,
) -> Option<Rect> {
    let drawn = composed
        .iter()
        .filter(|it| {
            matches!(
                it.visual,
                Visual::FillIn { .. }
                    | Visual::SequenceRow { .. }
                    | Visual::MatchRow { .. }
                    | Visual::WordBankText { .. }
                    | Visual::WordBankBlank { .. }
                    | Visual::WordBankWord { .. }
            )
        })
        .map(|it| it.rect)
        .reduce(|a, b| a.union(b))?;
    if let Some(placed) = placed_rows(question) {
        let mut block = to_rect(placed);
        // The words flow at their own size, so a block made too low still holds them.
        if question.kind == coursecraft_course::QuestionKind::WordBank {
            block.max.y = block.max.y.max(drawn.max.y);
        }
        return Some(block);
    }
    Some(Rect::from_min_max(
        pos2(grid.row_x, drawn.min.y),
        pos2(grid.row_x + grid.row_w, drawn.max.y),
    ))
}

/// The items of the current slide's question, in slide coordinates, back to front.
pub(crate) fn items(editor: &Editor, composed: &[DrawItem]) -> Vec<(String, Rect)> {
    if editor.selection.layer.is_some() {
        return Vec::new();
    }
    let course = &editor.session.course;
    let Some(slide) = course.slide(&editor.selection.slide) else {
        return Vec::new();
    };
    let Some(question) = slide.question.as_ref() else {
        return Vec::new();
    };
    let order: Vec<String> = question.choices.iter().map(|c| c.id.clone()).collect();
    let Some(layout) = question_layout(
        slide,
        course.slide_size.w as f32,
        course.slide_size.h as f32,
        &order,
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !has_own_prompt(question) {
        let prompt_rect = composed
            .iter()
            .find(|it| matches!(it.visual, Visual::Prompt { .. }))
            .map_or_else(|| to_rect(layout.prompt), |it| it.rect);
        out.push((PROMPT_KEY.to_owned(), prompt_rect));
    }
    if kind_has_answer_block(question.kind)
        && let Some(rect) = answer_block(composed, question, &layout.grid)
    {
        out.push((ROWS_KEY.to_owned(), rect));
    }
    for slot in &layout.choices {
        if slot.object.is_none() {
            let rect = if !slot.placed {
                composed
                    .iter()
                    .find(|it| {
                        matches!(it.visual, Visual::ChoiceRow { .. })
                            && matches!(
                                &it.hit,
                                Hit::Choice(id) | Hit::QuestionChrome(id) if id == &slot.id
                            )
                    })
                    .map_or_else(|| to_rect(slot.rect), |it| it.rect)
            } else {
                to_rect(slot.rect)
            };
            out.push((choice_key(&slot.id), rect));
        }
    }
    out
}

/// The picked item, when it still exists and no object is selected.
fn selected(editor: &Editor, all: &[(String, Rect)]) -> Option<(String, Rect)> {
    if editor.selection.object.is_some() {
        return None;
    }
    let key = editor.ui.question.selected_item.as_deref()?;
    all.iter().find(|(k, _)| k == key).cloned()
}

/// The top-most item under `slide_pos`. An object there that is smaller than the item keeps
/// the click: the prompt is as wide as the slide, and what the author put over it must stay
/// in reach. A larger one, such as a background picture, does not.
pub(crate) fn hit(
    editor: &Editor,
    composed: &[DrawItem],
    slide_pos: Pos2,
    scale: f32,
) -> Option<(String, Rect)> {
    let found = items(editor, composed)
        .into_iter()
        .rev()
        .find(|(_, rect)| rect.contains(slide_pos))?;
    let object = pick_object(
        &editor.session.course,
        &editor.selection,
        slide_pos,
        composed,
        scale,
        1.0,
    );
    object
        .is_none_or(|(_, rect)| rect.area() >= found.1.area())
        .then_some(found)
}

/// A handle of the picked item, and an item's body.
pub(crate) type PressTargets = (Option<(ResizeHandle, String, Rect)>, Option<(String, Rect)>);

/// What a press at `start` grabs: a handle of the selected item, else an item's body.
pub(crate) fn press_targets(
    editor: &Editor,
    composed: &[DrawItem],
    t: &SlideTransform,
    start: Pos2,
) -> PressTargets {
    let all = items(editor, composed);
    if let Some((key, rect)) = selected(editor, &all) {
        for (h, c) in get_handle_centers(t.to_screen_rect(rect)) {
            if Rect::from_center_size(c, vec2(HANDLE_HIT_PX, HANDLE_HIT_PX)).contains(start) {
                return (Some((h, key, rect)), None);
            }
        }
    }
    if editor.ui.prefs.show_off_slide_objects || t.slide_rect().contains(start) {
        let slide_pos = t.to_slide_pos(start);
        if let Some(found) = hit(editor, composed, slide_pos, t.scale()) {
            return (None, Some(found));
        }
    }
    (None, None)
}

/// Dispatch the frame an item was dragged to.
pub(crate) fn commit(editor: &mut Editor, key: &str, frame: Rect) {
    let frame_json = serde_json::json!({
        "x": frame.min.x.round(),
        "y": frame.min.y.round(),
        "w": frame.width().round().max(4.0),
        "h": frame.height().round().max(4.0),
    });
    let slide = editor.selection.slide.clone();
    if key == PROMPT_KEY {
        editor.run(
            "question.set_prompt_frame",
            serde_json::json!({ "slide": slide, "frame": frame_json }),
        );
    } else if key == ROWS_KEY {
        editor.run(
            "question.set_rows_frame",
            serde_json::json!({ "slide": slide, "frame": frame_json }),
        );
    } else if let Some(choice) = key.strip_prefix(CHOICE_PREFIX) {
        editor.run(
            "question.set_choice_frame",
            serde_json::json!({ "slide": slide, "choice": choice, "frame": frame_json }),
        );
    }
}

/// Start a drag on a picked item.
pub(crate) fn begin_drag(
    editor: &mut Editor,
    op: DragOp,
    key: String,
    orig_frame: Rect,
    start_screen: Pos2,
) {
    editor.ui.question.selected_item = Some(key.clone());
    editor.selection.clear_objects();
    editor.ui.canvas_drag = Some(CanvasDrag {
        op,
        object_id: key,
        orig_frame,
        start_screen,
        frames: Vec::new(),
        alt_duplicate: false,
    });
}

/// Outline every item while no object is selected; the picked item gets handles.
pub(crate) fn draw(
    editor: &Editor,
    composed: &[DrawItem],
    painter: &Painter,
    t: &SlideTransform,
    ui: &Ui,
    current_pointer: Option<Pos2>,
) {
    let all = items(editor, composed);
    if all.is_empty() {
        return;
    }
    let p = coursecraft_render::palette(ui.ctx());
    let picked = selected(editor, &all).map(|(k, _)| k);
    let none_selected = editor.selection.object.is_none();
    let shift = ui.input(|i| i.modifiers.shift);
    for (key, rect) in &all {
        let is_picked = picked.as_deref() == Some(key.as_str());
        if !none_selected && !is_picked {
            continue;
        }
        let mut shown = *rect;
        if let Some(drag) = editor.ui.canvas_drag.as_ref()
            && drag.object_id == *key
            && matches!(drag.op, DragOp::RegionMove | DragOp::RegionResize(_))
        {
            let curr = current_pointer.unwrap_or(drag.start_screen);
            if (curr - drag.start_screen).length() >= 3.0 {
                shown = compute_drag_frame(drag, curr, shift, t.scale());
            }
        }
        let screen = t.to_screen_rect(shown);
        let stroke = if is_picked {
            Stroke::new(2.0, p.accent)
        } else {
            Stroke::new(1.0, p.text_tertiary.gamma_multiply(0.7))
        };
        draw_dashed_rect(painter, screen, stroke);
        if is_picked {
            if editor.ui.canvas_drag.is_none()
                && let Some(pos) = current_pointer
                && let Some((h, _)) = get_handle_centers(screen).into_iter().find(|(_, c)| {
                    Rect::from_center_size(*c, vec2(HANDLE_HIT_PX, HANDLE_HIT_PX)).contains(pos)
                })
            {
                ui.ctx().set_cursor_icon(handle_cursor(h, 0.0));
            }
            for (_, c) in get_handle_centers(screen) {
                let handle = Rect::from_center_size(c, vec2(8.0, 8.0));
                painter.rect_filled(handle, CornerRadius::ZERO, Color32::WHITE);
                painter.rect_stroke(
                    handle,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, p.accent),
                    StrokeKind::Middle,
                );
            }
        }
    }
}
