//! Moving the selected objects between the base layer and a layer.

use coursecraft_engine::Session;
use serde_json::json;

use crate::test_harness::TestHarness;

#[test]
fn the_selection_goes_along_to_the_layer_and_back() {
    let mut s = Session::blank("Layers");
    s.execute("layer.add", &json!({ "slide": "slide1", "id": "one" }))
        .expect("layer");
    s.execute(
        "object.add",
        &json!({
            "slide": "slide1",
            "id": "box",
            "kind": { "type": "text", "text": "Words" },
            "frame": { "x": 40.0, "y": 40.0, "w": 200.0, "h": 60.0 },
        }),
    )
    .expect("object");
    let mut h = TestHarness::new(s.course);
    h.editor.selection.slide = "slide1".to_owned();
    h.editor.selection.layer = None;
    h.editor.selection.set_many(["box"]);
    h.idle_frame();

    crate::menu::move_selection_to_layer(&mut h.editor, Some("one".to_owned()));
    h.idle_frame();
    assert_eq!(h.editor.selection.layer.as_deref(), Some("one"));
    assert_eq!(h.editor.selection.ids(), ["box"]);
    let slide = h.editor.session.course.slide("slide1").expect("slide1");
    assert!(slide.objects.iter().all(|o| o.id != "box"));

    crate::menu::move_selection_to_layer(&mut h.editor, None);
    h.idle_frame();
    assert_eq!(h.editor.selection.layer, None);
    assert_eq!(h.editor.selection.ids(), ["box"]);
}
