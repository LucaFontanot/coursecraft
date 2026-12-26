//! Editing motion paths: bending segments on the canvas, ready-made shapes, freehand drawing
//! and the path card's options.

use crate::test_harness::TestHarness;
use coursecraft_course::{Course, MotionPath, Point};
use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use serde_json::json;

fn hello() -> Course {
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/hello-course/course.json"
    ))
    .expect("hello course");
    Course::from_json(&json).expect("valid course")
}

/// The intro slide with a small square `mover` selected, in the open area of the slide.
fn harness() -> TestHarness {
    let mut course = hello();
    let slide = course.slide_mut("s-intro").expect("s-intro");
    slide.objects.retain(|o| o.id == "title");
    slide.triggers.clear();
    let mut mover = slide.objects[0].clone();
    mover.id = "mover".into();
    mover.name = "Mover".into();
    mover.frame = coursecraft_course::Rect {
        x: 200.0,
        y: 300.0,
        w: 60.0,
        h: 60.0,
    };
    mover.motion_paths.clear();
    slide.objects.push(mover);
    let mut h = TestHarness::new(course);
    h.editor.ui.snap_to_guides = false;
    h.editor.selection.slide = "s-intro".into();
    h.editor.selection.set_many(["mover"]);
    h.idle_frame();
    h.idle_frame();
    h
}

fn paths(h: &TestHarness) -> Vec<MotionPath> {
    h.editor
        .session
        .course
        .slide("s-intro")
        .and_then(|s| s.object("mover"))
        .map(|(o, _)| o.motion_paths.clone())
        .expect("mover")
}

fn add(h: &mut TestHarness, params: serde_json::Value) {
    let mut all = json!({ "slide": "s-intro", "object": "mover" });
    for (key, value) in params.as_object().expect("object") {
        all[key] = value.clone();
    }
    h.editor.run("object.add_motion_path", all);
    h.idle_frame();
}

/// Screen position of a slide point.
fn at(h: &TestHarness, x: f32, y: f32) -> Pos2 {
    let rect = h.editor.ui.last_slide_rect.expect("slide rect");
    let scale = rect.width() / h.editor.session.course.slide_size.w as f32;
    rect.min + vec2(x * scale, y * scale)
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Press, move through `points` and release at the last one.
fn stroke(h: &mut TestHarness, points: &[Pos2]) {
    let (first, last) = (points[0], points[points.len() - 1]);
    h.frame(vec![Event::PointerMoved(first)]);
    h.frame(vec![button(first, true)]);
    for p in points {
        h.frame(vec![Event::PointerMoved(*p)]);
    }
    h.frame(vec![button(last, false)]);
    h.idle_frame();
}

fn straight(h: &mut TestHarness) {
    add(
        h,
        json!({ "points": [{ "x": 0, "y": 0 }, { "x": 400, "y": 0 }] }),
    );
}

#[test]
fn dragging_the_middle_of_a_segment_bends_it_in_one_step() {
    let mut h = harness();
    straight(&mut h);
    let undo = h.editor.session.undo_len();
    let (from, to) = (at(&h, 400.0, 300.0), at(&h, 400.0, 200.0));
    stroke(&mut h, &[from, to]);
    let path = paths(&h).remove(0);
    assert_eq!(h.editor.session.undo_len(), undo + 1);
    assert_eq!(path.points.len(), 2, "the anchors stay");
    let top = path.segment_point(0, 0.5).expect("middle");
    assert!(
        (top.x - 200.0).abs() <= 2.0 && (top.y + 100.0).abs() <= 2.0,
        "{top:?}"
    );
}

#[test]
fn a_curved_segment_has_controls_to_drag() {
    let mut h = harness();
    add(
        &mut h,
        json!({
            "points": [{ "x": 0, "y": 0 }, { "x": 400, "y": 0 }],
            "controls": [[{ "x": 100, "y": -120 }, { "x": 300, "y": -120 }]],
        }),
    );
    let (from, to) = (at(&h, 300.0, 180.0), at(&h, 340.0, 240.0));
    stroke(&mut h, &[from, to]);
    let [c0, c1] = paths(&h)[0].controls[0].expect("curved");
    assert_eq!(c0, Point { x: 140.0, y: -60.0 });
    assert_eq!(
        c1,
        Point {
            x: 300.0,
            y: -120.0
        }
    );
}

#[test]
fn a_press_without_a_move_on_a_bend_handle_changes_nothing() {
    let mut h = harness();
    straight(&mut h);
    let before = (h.editor.session.undo_len(), h.editor.session.revision);
    let p = at(&h, 400.0, 300.0);
    stroke(&mut h, &[p]);
    assert_eq!(
        (h.editor.session.undo_len(), h.editor.session.revision),
        before
    );
    assert_eq!(h.editor.selection.object.as_deref(), Some("mover"));
}

#[test]
fn bend_handles_keep_clear_of_the_frame_and_of_tiny_segments() {
    use crate::canvas::motion_handles::{handles, path_origin};
    use coursecraft_course::BendHandle;
    use coursecraft_render::SlideTransform;

    let mut h = harness();
    // The path runs along the object's top edge, its middle on the top resize handle.
    add(
        &mut h,
        json!({ "points": [{ "x": 0, "y": 0 }, { "x": 200, "y": 0 }] }),
    );
    add(
        &mut h,
        json!({ "points": [{ "x": 0, "y": 0 }, { "x": 2, "y": 0 }, { "x": 2, "y": 0 }] }),
    );
    let slide = h.editor.session.course.slide("s-intro").expect("slide");
    let mut obj = slide.object("mover").expect("mover").0.clone();
    obj.frame.w = 200.0;
    let obj = &obj;
    let size = h.editor.session.course.slide_size;
    let t = SlideTransform::fit(
        egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(size.w as f32, size.h as f32)),
        size,
    )
    .expect("transform");
    let found = handles(obj, &obj.motion_paths[0], path_origin(obj, 0), &t);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].handle, BendHandle::On { t: 0.35 });
    assert!(handles(obj, &obj.motion_paths[1], path_origin(obj, 1), &t).is_empty());
}
