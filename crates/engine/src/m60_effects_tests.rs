//! Alt text per state, and the M60 effects, through their commands.

use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn with_shape() -> Session {
    let mut s = Session::blank("Effects");
    ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "id": "box",
            "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
            "frame": { "x": 10, "y": 20, "w": 200, "h": 100 }
        }),
    );
    s
}

fn object(s: &Session) -> &coursecraft_course::Object {
    s.course
        .slide("slide1")
        .and_then(|slide| slide.object("box"))
        .expect("box")
        .0
}

#[test]
fn a_state_takes_and_loses_its_own_alt_text() {
    let mut s = with_shape();
    ok(
        &mut s,
        "object.add_state",
        json!({ "slide": "slide1", "object": "box", "state": { "name": "done" } }),
    );
    let patch = |text: Json| {
        json!({
            "slide": "slide1", "object": "box", "name": "done",
            "patch": { "description": text }
        })
    };
    ok(&mut s, "object.patch_state", patch(json!("Finished")));
    assert_eq!(object(&s).description_in("done"), Some("Finished"));
    assert_eq!(object(&s).description_in("normal"), None);

    ok(&mut s, "object.patch_state", patch(json!("   ")));
    assert_eq!(object(&s).states[0].description, None);
    s.undo().expect("undo");
    assert_eq!(object(&s).description_in("done"), Some("Finished"));
}
