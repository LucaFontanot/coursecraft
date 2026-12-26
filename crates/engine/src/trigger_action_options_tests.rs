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
            "object": {
                "id": "go",
                "kind": { "type": "button", "label": "Go" },
                "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
            }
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
