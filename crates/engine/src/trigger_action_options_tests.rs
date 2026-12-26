//! Trigger actions with options of their own, through the commands that change what they name.

use coursecraft_course::{Action, TimelineTarget, Trigger};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

/// A slide with a button, a layer, a cue on each of the two timelines, and a click trigger for
/// each action.
fn session(actions: &[Json]) -> Session {
    let mut s = Session::blank("Options");
    ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "id": "go",
            "kind": { "type": "button", "label": "Go" },
            "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
        }),
    );
    ok(
        &mut s,
        "layer.add",
        json!({ "slide": "slide1", "id": "help", "name": "Help" }),
    );
    ok(
        &mut s,
        "slide.add_cue",
        json!({ "slide": "slide1", "id": "beat", "at_ms": 100 }),
    );
    ok(
        &mut s,
        "slide.add_cue",
        json!({ "slide": "slide1", "layer": "help", "id": "tip", "at_ms": 100 }),
    );
    for action in actions {
        ok(
            &mut s,
            "trigger.add",
            json!({
                "slide": "slide1",
                "trigger": { "when": { "event": "click", "object": "go" }, "action": action }
            }),
        );
    }
    s
}

fn triggers(s: &Session) -> &[Trigger] {
    &s.course.slide("slide1").unwrap().triggers
}

/// The time, the cue and the timeline of a seek.
fn seek(trigger: &Trigger) -> (u32, Option<&str>, Option<&TimelineTarget>) {
    match &trigger.action {
        Action::SeekTimeline {
            ms, cue, timeline, ..
        } => (*ms, cue.as_deref(), timeline.as_ref()),
        other => panic!("not a seek: {other:?}"),
    }
}

#[test]
fn a_seek_follows_its_cue_and_goes_with_it() {
    let mut s = session(&[
        json!({ "action": "seek_timeline", "ms": 100, "cue": "beat" }),
        json!({
            "action": "seek_timeline", "ms": 100, "cue": "tip", "timeline": { "layer": "help" }
        }),
    ]);
    let playback = s.playback_revision;
    ok(
        &mut s,
        "slide.set_cue",
        json!({ "slide": "slide1", "cue": "beat", "patch": { "at_ms": 250, "name": "Verse" } }),
    );
    assert_eq!(seek(&triggers(&s)[0]).0, 250);
    assert_eq!(seek(&triggers(&s)[0]).1, Some("beat"));
    assert_eq!(seek(&triggers(&s)[1]).0, 100, "the layer's cue stayed");
    ok(
        &mut s,
        "slide.remove_cue",
        json!({ "slide": "slide1", "cue": "beat" }),
    );
    assert_eq!(triggers(&s).len(), 1);
    assert_eq!(seek(&triggers(&s)[0]).1, Some("tip"));
    assert_eq!(
        s.playback_revision, playback,
        "cue edits leave the authoring timeline playing"
    );
    s.undo().unwrap();
    assert_eq!(triggers(&s).len(), 2);
}

#[test]
fn a_moved_or_pasted_seek_still_goes_somewhere() {
    let mut s = session(&[json!({ "action": "seek_timeline", "ms": 100, "cue": "beat" })]);
    let copied = triggers(&s)[0].clone();
    let button = s
        .course
        .slide("slide1")
        .and_then(|slide| slide.object("go"))
        .map(|(o, _)| o.clone())
        .unwrap();
    ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "object": "go", "layer": "help" }),
    );
    let layer = s.course.slide("slide1").unwrap().layer("help").unwrap();
    assert_eq!(
        seek(&layer.triggers[0]),
        (100, Some("beat"), Some(&TimelineTarget::Slide))
    );

    let other = ok(&mut s, "slide.add", json!({ "title": "Other" }))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        &mut s,
        "object.paste",
        json!({
            "slide": other, "source_slide": "slide1", "objects": [button], "triggers": [copied]
        }),
    );
    let slide = s.course.slide(&other).unwrap();
    assert_eq!(seek(&slide.triggers[0]), (100, None, None));
}

#[test]
fn a_file_that_a_trigger_opens_cannot_be_removed() {
    let mut s = session(&[]);
    let id = ok(
        &mut s,
        "resource.add",
        json!({ "title": "Guide", "target": { "kind": "file", "src": "guide.pdf" } }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        &mut s,
        "trigger.add",
        json!({
            "slide": "slide1",
            "trigger": {
                "when": { "event": "click", "object": "go" },
                "action": { "action": "open_file", "resource": id }
            }
        }),
    );
    let refused = s.execute("resource.remove", &json!({ "id": id }));
    assert!(refused.unwrap_err().to_string().contains("1 trigger(s)"));
    ok(
        &mut s,
        "trigger.delete",
        json!({ "slide": "slide1", "index": 0 }),
    );
    ok(&mut s, "resource.remove", json!({ "id": id }));
    assert!(s.course.resources.is_empty());
}

/// A new slide whose base timeline has a cue `beat`, at another time than that of `slide1`.
fn slide_with_a_namesake_cue(s: &mut Session) -> String {
    let id = ok(s, "slide.add", json!({ "title": "Other" }))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        s,
        "slide.add_cue",
        json!({ "slide": id, "id": "beat", "at_ms": 900 }),
    );
    id
}

#[test]
fn a_pasted_seek_never_goes_to_another_cue_with_the_same_id() {
    let mut s = session(&[json!({ "action": "seek_timeline", "ms": 100, "cue": "beat" })]);
    let copied = triggers(&s)[0].clone();
    let button = s.course.slide("slide1").unwrap().objects[0].clone();
    let other = slide_with_a_namesake_cue(&mut s);
    let paste = |s: &mut Session, slide: &str, layer: Option<&str>| {
        let mut p = json!({
            "slide": slide, "source_slide": "slide1", "objects": [button], "triggers": [copied]
        });
        if let Some(layer) = layer {
            p["layer"] = json!(layer);
        }
        ok(s, "object.paste", p);
    };
    paste(&mut s, &other, None);
    let there = s.course.slide(&other).unwrap();
    assert_eq!(seek(&there.triggers[0]), (100, None, None));

    // On its own slide it follows the cue it meant, from a layer too.
    paste(&mut s, "slide1", None);
    assert_eq!(seek(&triggers(&s)[1]), (100, Some("beat"), None));
    paste(&mut s, "slide1", Some("help"));
    let layer = s.course.slide("slide1").unwrap().layer("help").unwrap();
    assert_eq!(
        seek(&layer.triggers[0]),
        (100, Some("beat"), Some(&TimelineTarget::Slide))
    );
}

#[test]
fn a_pasted_layer_brings_its_own_cues_and_no_others() {
    let mut s = session(&[]);
    for action in [
        json!({ "action": "seek_timeline", "ms": 100, "cue": "tip" }),
        json!({ "action": "seek_timeline", "ms": 100, "cue": "beat", "timeline": "slide" }),
    ] {
        ok(
            &mut s,
            "trigger.add",
            json!({
                "slide": "slide1",
                "layer": "help",
                "trigger": {
                    "when": { "event": "timeline_starts", "layer": "help" }, "action": action
                }
            }),
        );
    }
    let layer = s
        .course
        .slide("slide1")
        .unwrap()
        .layer("help")
        .unwrap()
        .clone();
    let other = slide_with_a_namesake_cue(&mut s);
    let id = ok(
        &mut s,
        "layer.paste",
        json!({ "slide": other, "layer": layer, "source_slide": "slide1" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let pasted = s.course.slide(&other).unwrap().layer(&id).unwrap();
    assert_eq!(seek(&pasted.triggers[0]).1, Some("tip"));
    assert_eq!(seek(&pasted.triggers[1]).0, 100);
    assert_eq!(seek(&pasted.triggers[1]).1, None);
}

/// The course's entry for `src`, added.
fn add_file(s: &mut Session, src: &str) -> String {
    ok(
        s,
        "resource.add",
        json!({ "title": "File", "target": { "kind": "file", "src": src } }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The file that the first trigger of `slide` opens.
fn opened<'a>(s: &'a Session, slide: &str) -> Option<&'a str> {
    match &s.course.slide(slide)?.triggers.first()?.action {
        Action::OpenFile { resource, .. } => s.course.file_resource(resource).map(|(_, src)| src),
        _ => None,
    }
}

/// A course whose button opens `guide.pdf`, and another whose first file is `other.pdf`: both
/// call their file by the same id.
fn two_courses() -> (Session, Session) {
    let mut from = session(&[]);
    let id = add_file(&mut from, "guide.pdf");
    ok(
        &mut from,
        "trigger.add",
        json!({
            "slide": "slide1",
            "trigger": {
                "when": { "event": "click", "object": "go" },
                "action": { "action": "open_file", "resource": id }
            }
        }),
    );
    let mut to = Session::blank("Other course");
    assert_eq!(add_file(&mut to, "other.pdf"), id);
    (from, to)
}

#[test]
fn a_pasted_slide_opens_the_same_file_and_brings_its_entry_once() {
    let (from, mut to) = two_courses();
    let p = json!({
        "slide": from.course.slide("slide1").unwrap(), "resources": from.course.resources
    });
    for _ in 0..2 {
        let id = ok(&mut to, "slide.paste", p.clone())["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(opened(&to, &id), Some("guide.pdf"));
        assert_eq!(to.course.resources.len(), 2);
    }
}

#[test]
fn a_pasted_object_never_opens_another_file_with_the_same_id() {
    let (from, mut to) = two_courses();
    let slide = from.course.slide("slide1").unwrap();
    let p = json!({
        "slide": "slide1", "source_slide": "elsewhere",
        "objects": slide.objects, "triggers": slide.triggers,
        "resources": from.course.resources
    });
    ok(&mut to, "object.paste", p.clone());
    assert_eq!(to.course.slide("slide1").unwrap().objects.len(), 1);
    assert!(triggers(&to).is_empty(), "its file is not in this course");

    add_file(&mut to, "guide.pdf");
    ok(&mut to, "object.paste", p);
    assert_eq!(opened(&to, "slide1"), Some("guide.pdf"));
}

#[test]
fn a_file_that_a_feedback_layout_opens_cannot_be_removed() {
    let mut s = session(&[]);
    let id = add_file(&mut s, "guide.pdf");
    ok(&mut s, "feedback_layouts.init", json!({}));
    ok(
        &mut s,
        "trigger.add",
        json!({
            "slide": coursecraft_course::FEEDBACK_LAYOUTS_ID,
            "layer": "correct",
            "trigger": {
                "when": { "event": "timeline_starts", "layer": "correct" },
                "action": { "action": "open_file", "resource": id }
            }
        }),
    );
    let refused = s.execute("resource.remove", &json!({ "id": id }));
    assert!(refused.unwrap_err().to_string().contains("1 trigger(s)"));
    assert_eq!(s.course.resources.len(), 1);
}
