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

#[test]
fn several_shadows_are_set_in_one_step_and_undone_in_one() {
    let mut s = with_shape();
    let shadow = json!({
        "color": "#00000080", "offset_y": 4.0, "blur": 8.0,
        "more": [{ "color": "#FFFFFF80", "offset_y": 2.0, "blur": 2.0, "inner": true }]
    });
    ok(
        &mut s,
        "object.set_shadow",
        json!({ "slide": "slide1", "object": "box", "shadow": shadow }),
    );
    let set = object(&s).shadow.clone().expect("shadow");
    assert_eq!(set.layers().len(), 2);
    assert!(set.more[0].inner);
    s.undo().expect("undo");
    assert!(object(&s).shadow.is_none());
}

#[test]
fn background_layers_are_set_reordered_and_undone_with_the_background_kept() {
    let mut s = with_shape();
    let set = |layers: Json| json!({ "slide": "slide1", "layers": layers });
    let colours = |s: &Session| -> Vec<String> {
        s.course
            .slide("slide1")
            .expect("slide")
            .background_layers
            .iter()
            .map(|layer| layer.color.0.clone())
            .collect()
    };
    let (red, blue) = (
        json!({ "color": "#FF0000", "opacity": 0.5 }),
        json!({ "color": "#0000FF" }),
    );
    ok(&mut s, "slide.set_background", set(json!([red, blue])));
    ok(&mut s, "slide.set_background", set(json!([blue, red])));
    assert_eq!(colours(&s), ["#0000FF", "#FF0000"]);
    s.undo().expect("undo");
    assert_eq!(colours(&s), ["#FF0000", "#0000FF"]);

    // A colour goes under the layers, and leaves them.
    ok(
        &mut s,
        "slide.set_background",
        json!({ "slide": "slide1", "background": "#00FF00" }),
    );
    assert_eq!(colours(&s).len(), 2);

    let too_many = vec![blue; coursecraft_course::MAX_BACKGROUND_LAYERS + 1];
    assert!(
        s.execute("slide.set_background", &set(json!(too_many)))
            .is_err()
    );
    ok(&mut s, "slide.set_background", set(Json::Null));
    assert!(colours(&s).is_empty());
}

#[test]
fn a_backdrop_is_set_cleared_and_refused_where_it_cannot_draw() {
    let mut s = with_shape();
    ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1", "id": "pic",
            "kind": { "type": "image", "src": "media/p.png", "alt": "Sky" },
            "frame": { "x": 10, "y": 200, "w": 200, "h": 100 }
        }),
    );
    let set = |object: &str, backdrop: Json| json!({ "slide": "slide1", "object": object, "backdrop": backdrop });
    let glass = json!({ "blend": "screen", "blur": 12.0 });
    ok(&mut s, "object.set_backdrop", set("box", glass.clone()));
    let backdrop = object(&s).backdrop.expect("backdrop");
    assert_eq!(backdrop.blend, coursecraft_course::BlendMode::Screen);
    // A picture blends, but nothing shows through it to blur.
    assert!(
        s.execute("object.set_backdrop", &set("pic", glass))
            .is_err()
    );
    ok(
        &mut s,
        "object.set_backdrop",
        set("pic", json!({ "blend": "darken" })),
    );
    ok(&mut s, "object.set_backdrop", set("box", json!({})));
    assert!(
        object(&s).backdrop.is_none(),
        "a backdrop that changes nothing is none"
    );
    s.undo().expect("undo");
    assert!(object(&s).backdrop.is_some());
}
