//! Drawing a motion path freehand: a drag on the slide becomes a path of the selected object,
//! smoothed into a few curves.

use super::drag_handles::finite_pos;
use super::path_edit::DrawSession;
use crate::{DrawTool, Editor};
use coursecraft_course::{MotionShape, Point, simplify_to_curves};
use coursecraft_render::SlideTransform;
use egui::{Pos2, Ui};

/// How closely the curves follow the drawn line, in screen pixels.
const TOLERANCE_PX: f32 = 2.0;
/// A line that ends this near its start closes, in screen pixels.
const CLOSE_PX: f32 = 8.0;
/// A stroke shorter than this on screen is a slip, not a path.
const MIN_STROKE_PX: f32 = 6.0;
/// Most points kept while drawing.
const MAX_SAMPLES: usize = 8_000;

/// The drawn line as the shape of a relative path: it starts at `{0, 0}`, closes when it ends
/// near its start, and is rounded to a tenth of a pixel. `None` for a stroke that goes nowhere.
/// `scale` is screen pixels per slide pixel.
pub(crate) fn drawn_shape(line: &[Pos2], scale: f32) -> Option<MotionShape> {
    let px = if scale.is_finite() && scale > 0.0 {
        1.0 / scale
    } else {
        1.0
    };
    let first = *line.first()?;
    let mut points: Vec<Point> = line
        .iter()
        .map(|p| Point {
            x: p.x - first.x,
            y: p.y - first.y,
        })
        .collect();
    let length: f32 = line.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    // Not `length < …`: a length that is not a number is refused too.
    if !(length.is_finite() && length >= MIN_STROKE_PX * px) {
        return None;
    }
    if length > 4.0 * CLOSE_PX * px
        && let Some(last) = points.last_mut()
        && last.x.hypot(last.y) <= CLOSE_PX * px
    {
        *last = Point::default();
    }
    let mut shape = simplify_to_curves(&points, TOLERANCE_PX * px)?;
    let round = |p: &mut Point| {
        p.x = (p.x * 10.0).round() / 10.0;
        p.y = (p.y * 10.0).round() / 10.0;
    };
    shape.points.iter_mut().for_each(round);
    shape
        .controls
        .iter_mut()
        .flatten()
        .flatten()
        .for_each(round);
    Some(shape)
}

fn disarm(editor: &mut Editor) {
    editor.ui.draw = None;
    editor.ui.placement_tool = None;
}

/// Input for the armed Draw Path tool.
pub(super) fn process(editor: &mut Editor, t: &SlideTransform, ui: &Ui) {
    let on_slide = editor.selection.object.as_deref().is_some_and(|id| {
        editor
            .session
            .course
            .slide(&editor.selection.slide)
            .is_some_and(|slide| slide.object(id).is_some())
    });
    if !on_slide || editor.selection.is_multi() {
        // The selection changed under the armed tool.
        disarm(editor);
        editor.set_status(crate::tl!("Select one object"));
        return;
    }
    let (pointer, pressed, released, down) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.primary_down(),
        )
    });
    let inside = pointer
        .is_some_and(|p| editor.ui.prefs.show_off_slide_objects || t.slide_rect().contains(p));
    let at = pointer
        .map(|p| t.to_slide_pos(p))
        .filter(|p| finite_pos(*p));
    if pressed
        && inside
        && let Some(start) = at
    {
        editor.ui.draw = Some(DrawSession {
            tool: DrawTool::MotionPath,
            points: vec![start],
            press: Some(start),
            dragging: true,
            moved: false,
            start_glue: None,
        });
    }
    let Some(session) = editor.ui.draw.as_mut() else {
        return;
    };
    if let Some(at) = at
        && session.points.len() < MAX_SAMPLES
        && session
            .points
            .last()
            .is_none_or(|last| (*last - at).length() >= 1.0)
    {
        session.points.push(at);
        session.moved = true;
    }
    if !released && down {
        ui.ctx().request_repaint();
        return;
    }
    let line = std::mem::take(&mut session.points);
    editor.ui.draw = None;
    // A click draws nothing and leaves the tool armed.
    if let Some(shape) = drawn_shape(&line, t.scale()) {
        disarm(editor);
        crate::ribbon::motion_presets::add(
            editor,
            serde_json::json!({
                "points": shape.points,
                "controls": shape.controls,
                "relative": true,
            }),
        );
    }
}
