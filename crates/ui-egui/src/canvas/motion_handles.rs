//! Handles that bend the segments of the selected object's motion paths on the canvas.
//!
//! Every segment long enough to grab has one handle on the line itself; a curved segment also
//! shows its two curve controls, joined to their anchors. Dragging runs one
//! `object.update_motion_path` with the new `controls` on release.

use super::drag_handles::{CanvasDrag, DragOp, finite_pos};
use super::hit_test::rotated_handle_centers;
use crate::Editor;
use coursecraft_course::{BendHandle, MotionPath, Object, Point};
use coursecraft_render::SlideTransform;
use egui::{Color32, CursorIcon, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

/// Side of the square a press on a bend handle may land in, in screen pixels.
const HIT_PX: f32 = 10.0;
/// A segment shorter than this on screen has no handle on the line: its ends are too close.
const MIN_SEGMENT_PX: f32 = 28.0;
/// Where along a segment its handle may sit, best first: the others are for a line that runs
/// along the selected object's edge, where a resize handle would take the press.
const SPOTS: [f32; 3] = [0.5, 0.35, 0.65];

/// One bend handle as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Handle {
    pub segment: usize,
    pub handle: BendHandle,
    pub screen: Pos2,
}

/// Slide position of `{0, 0}` of the object's path number `index`: where the timeline paths
/// before it leave the object, or the slide's corner for a path in slide coordinates.
pub(crate) fn path_origin(obj: &Object, index: usize) -> Pos2 {
    if obj.motion_paths.get(index).is_some_and(|p| p.relative) {
        let from = coursecraft_logic::timeline_path_from(&obj.motion_paths, index, obj.frame);
        pos2(obj.frame.x + from.offset.0, obj.frame.y + from.offset.1)
    } else {
        Pos2::ZERO
    }
}

fn screen_of(t: &SlideTransform, origin: Pos2, p: Point) -> Pos2 {
    t.to_screen_pos(pos2(origin.x + p.x, origin.y + p.y))
}

/// The bend handles of `path`, whose `{0, 0}` is at `origin` on the slide.
pub(crate) fn handles(
    obj: &Object,
    path: &MotionPath,
    origin: Pos2,
    t: &SlideTransform,
) -> Vec<Handle> {
    let frame = Rect::from_min_size(
        pos2(obj.frame.x, obj.frame.y),
        vec2(obj.frame.w, obj.frame.h),
    );
    let taken = rotated_handle_centers(t.to_screen_rect(frame), obj.rotation);
    let mut out = Vec::new();
    for segment in 0..path.points.len().saturating_sub(1) {
        for (which, control) in path
            .segment_controls(segment)
            .into_iter()
            .flatten()
            .enumerate()
        {
            out.push(Handle {
                segment,
                handle: BendHandle::Control(which),
                screen: screen_of(t, origin, control),
            });
        }
        let at = |along: f32| {
            path.segment_point(segment, along)
                .map(|p| screen_of(t, origin, p))
        };
        let steps: Vec<Pos2> = [0.0, 0.25, 0.5, 0.75, 1.0]
            .into_iter()
            .filter_map(at)
            .collect();
        let length: f32 = steps.windows(2).map(|w| (w[1] - w[0]).length()).sum();
        if !(length.is_finite() && length >= MIN_SEGMENT_PX) {
            continue;
        }
        let free = |p: Pos2| taken.iter().all(|(_, c)| (*c - p).length() > HIT_PX);
        let spot = SPOTS
            .into_iter()
            .find(|along| at(*along).is_some_and(free))
            .unwrap_or(SPOTS[0]);
        if let Some(screen) = at(spot) {
            out.push(Handle {
                segment,
                handle: BendHandle::On { t: spot },
                screen,
            });
        }
    }
    out
}

/// Start bending when `press` is on a bend handle of the one selected object. Returns whether
/// it did.
pub(super) fn start_bend(editor: &mut Editor, t: &SlideTransform, press: Pos2) -> bool {
    if editor.selection.is_multi() {
        return false;
    }
    let Some(object_id) = editor.selection.object.clone() else {
        return false;
    };
    let hit = editor
        .session
        .course
        .slide(&editor.selection.slide)
        .and_then(|slide| slide.object(&object_id))
        .and_then(|(obj, _)| {
            obj.motion_paths.iter().enumerate().find_map(|(i, path)| {
                let origin = path_origin(obj, i);
                handles(obj, path, origin, t)
                    .into_iter()
                    .find(|h| {
                        Rect::from_center_size(h.screen, vec2(HIT_PX, HIT_PX)).contains(press)
                    })
                    .map(|h| (path.id.clone(), origin, h))
            })
        });
    let Some((path_id, origin, hit)) = hit else {
        return false;
    };
    let (from, to) = (t.to_slide_pos(press), t.to_slide_pos(hit.screen));
    let press_offset = if finite_pos(from) && finite_pos(to) {
        to - from
    } else {
        egui::Vec2::ZERO
    };
    editor.ui.canvas_drag = Some(CanvasDrag {
        op: DragOp::MotionPathBend {
            path_id,
            segment: hit.segment,
            handle: hit.handle,
            origin,
            press_offset,
        },
        object_id,
        orig_frame: Rect::ZERO,
        start_screen: press,
        frames: Vec::new(),
        alt_duplicate: false,
    });
    true
}

/// `path`'s controls with the drag in progress at `pointer`, when that drag bends this path and
/// has moved.
pub(super) fn dragged_controls(
    drag: &CanvasDrag,
    path: &MotionPath,
    t: &SlideTransform,
    pointer: Pos2,
) -> Option<coursecraft_course::MotionControls> {
    let DragOp::MotionPathBend {
        ref path_id,
        segment,
        handle,
        origin,
        press_offset,
    } = drag.op
    else {
        return None;
    };
    if *path_id != path.id || (pointer - drag.start_screen).length() < 3.0 {
        return None;
    }
    let at = t.to_slide_pos(pointer) + press_offset;
    if !finite_pos(at) {
        return None;
    }
    let to = Point {
        x: (at.x - origin.x).round(),
        y: (at.y - origin.y).round(),
    };
    Some(path.bent_controls(segment, handle, to))
}

/// Release of a bend drag: write the new controls as one undo step.
pub(super) fn finish_bend(
    editor: &mut Editor,
    drag: &CanvasDrag,
    t: &SlideTransform,
    pointer: Pos2,
) {
    let DragOp::MotionPathBend { ref path_id, .. } = drag.op else {
        return;
    };
    let controls = editor
        .session
        .course
        .slide(&editor.selection.slide)
        .and_then(|slide| slide.object(&drag.object_id))
        .and_then(|(obj, _)| obj.motion_paths.iter().find(|p| p.id == *path_id))
        .and_then(|path| {
            dragged_controls(drag, path, t, pointer).filter(|controls| *controls != path.controls)
        });
    if let Some(controls) = controls {
        editor.run(
            "object.update_motion_path",
            serde_json::json!({
                "slide": editor.selection.slide,
                "object": drag.object_id,
                "path": path_id,
                "controls": controls,
            }),
        );
    }
}

/// Draw `path`'s bend handles under its anchors.
pub(super) fn draw(
    painter: &Painter,
    t: &SlideTransform,
    obj: &Object,
    path: &MotionPath,
    origin: Pos2,
    color: Color32,
    pointer: Option<Pos2>,
) {
    for h in handles(obj, path, origin, t) {
        if pointer
            .is_some_and(|p| Rect::from_center_size(h.screen, vec2(HIT_PX, HIT_PX)).contains(p))
        {
            painter.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        match h.handle {
            BendHandle::Control(which) => {
                if let Some(anchor) = path.points.get(h.segment.saturating_add(which)) {
                    painter.line_segment(
                        [screen_of(t, origin, *anchor), h.screen],
                        Stroke::new(1.0, color.gamma_multiply(0.6)),
                    );
                }
                let square = Rect::from_center_size(h.screen, vec2(6.0, 6.0));
                painter.rect(
                    square,
                    egui::CornerRadius::ZERO,
                    color,
                    Stroke::new(1.0, Color32::WHITE),
                    StrokeKind::Middle,
                );
            }
            BendHandle::On { .. } => {
                painter.circle_filled(h.screen, 3.0, color);
                painter.circle_stroke(h.screen, 3.0, Stroke::new(1.0, Color32::WHITE));
            }
        }
    }
}
