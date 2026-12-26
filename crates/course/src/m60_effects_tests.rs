//! The M60 effects in the model: defaults stay out of the file, limits hold on load.

use crate::{Course, MAX_SHADOWS_PER_OBJECT, Severity};
use serde_json::{Value, json};

/// A course whose object is an outlined rectangle.
fn outlined(outline: Value) -> Course {
    course_with(json!({
        "kind": {
            "type": "shape", "shape": "rectangle", "fill": "#336699", "outline": outline
        }
    }))
}

fn outline_json(course: &Course) -> Value {
    serde_json::to_value(&object(course).kind).expect("saves")["outline"].clone()
}

fn course_with(extra: Value) -> Course {
    let mut object = json!({
        "id": "o",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 50 }
    });
    if let Some(map) = extra.as_object() {
        for (key, value) in map {
            object[key] = value.clone();
        }
    }
    let text = json!({
        "schema_version": 1, "id": "c-m60", "title": "M60",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [{
            "id": "slide1", "title": "Slide", "background": "#FFFFFF", "duration_ms": 3000,
            "objects": [object]
        }] }]
    });
    Course::from_json(&text.to_string()).expect("loads")
}

fn object(course: &Course) -> &crate::Object {
    course
        .slide("slide1")
        .and_then(|slide| slide.object("o"))
        .expect("object")
        .0
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.message)
        .collect()
}

#[test]
fn one_plain_shadow_saves_as_it_always_did() {
    let plain = json!({ "color": "#00000080", "offset_x": 2.0, "offset_y": 4.0, "blur": 8.0 });
    let course = course_with(json!({ "shadow": plain }));
    let saved = serde_json::to_value(object(&course).shadow.as_ref()).expect("saves");
    assert_eq!(saved, plain);
}

#[test]
fn several_shadows_round_trip_and_the_extra_ones_are_dropped() {
    let more: Vec<Value> = (0..20)
        .map(|i| json!({ "color": "#FF0000", "offset_x": i, "blur": 1e9, "inner": i == 0 }))
        .collect();
    let course = course_with(json!({
        "shadow": { "color": "#000000", "inner": true, "more": more }
    }));
    let shadow = object(&course).shadow.clone().expect("shadow");
    assert!(shadow.inner);
    assert_eq!(shadow.layers().len(), MAX_SHADOWS_PER_OBJECT);
    assert_eq!(shadow.more.len(), MAX_SHADOWS_PER_OBJECT - 1);
    assert!(shadow.more[0].inner && !shadow.more[1].inner);
    assert_eq!(shadow.more[0].blur, 100.0, "clamped like the first one");
    assert!(errors(&course).is_empty(), "{:?}", errors(&course));
    let again = Course::from_json(&course.to_json().expect("saves")).expect("reloads");
    assert_eq!(again, course);
}

#[test]
fn a_bad_colour_in_a_further_shadow_is_reported() {
    let course = course_with(json!({
        "shadow": { "color": "#000000", "more": [{ "color": "nope" }] }
    }));
    assert!(
        errors(&course).iter().any(|m| m.contains("nope")),
        "{:?}",
        errors(&course)
    );
}

#[test]
fn line_ends_and_gradients_stay_out_of_a_plain_outline() {
    let plain = outline_json(&outlined(json!({ "color": "#000000", "width": 2.0 })));
    assert!(plain.get("cap").is_none() && plain.get("gradient").is_none());

    let styled = outlined(json!({
        "color": "#000000", "width": 2.0, "cap": "round",
        "gradient": { "type": "linear", "angle": 45.0, "stops": [
            { "color": "#FF0000", "position": 0.0 }, { "color": "#0000FF", "position": 1.0 }
        ] }
    }));
    assert_eq!(outline_json(&styled)["cap"], "round");
    assert!(errors(&styled).is_empty(), "{:?}", errors(&styled));
    let again = Course::from_json(&styled.to_json().expect("saves")).expect("reloads");
    assert_eq!(again, styled);
}

#[test]
fn an_outline_takes_no_picture() {
    let course = outlined(json!({
        "color": "#000000", "width": 2.0,
        "gradient": { "type": "picture", "src": "media/a.png" }
    }));
    assert!(
        errors(&course).iter().any(|m| m.contains("gradient only")),
        "{:?}",
        errors(&course)
    );
}

/// A course whose slide holds `slide` and whose master holds `master`.
fn with_backgrounds(slide: Value, master: Value) -> Course {
    let mut own = json!({ "id": "slide1", "title": "Slide", "master": "m", "duration_ms": 3000 });
    let mut below = json!({ "id": "m", "title": "Master", "duration_ms": 3000 });
    for (target, extra) in [(&mut own, slide), (&mut below, master)] {
        if let Some(map) = extra.as_object() {
            for (key, value) in map {
                target[key] = value.clone();
            }
        }
    }
    let text = json!({
        "schema_version": 1, "id": "c-m60", "title": "M60",
        "slide_size": { "w": 1280, "h": 720 },
        "masters": [below],
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [own] }]
    });
    Course::from_json(&text.to_string()).expect("loads")
}

fn layer_colours(course: &Course) -> Vec<String> {
    course
        .slide_background_layers(&course.scenes[0].slides[0])
        .iter()
        .map(|layer| layer.color.0.clone())
        .collect()
}

#[test]
fn background_layers_keep_their_order_and_a_plain_slide_saves_without_them() {
    let plain = course_with(json!({}));
    let saved = plain.to_json().expect("saves");
    assert!(!saved.contains("background_layers"));

    let many: Vec<Value> = (0..20)
        .map(|i| json!({ "color": format!("#0000{i:02}"), "opacity": 7.5 }))
        .collect();
    let course = with_backgrounds(json!({ "background_layers": many }), json!({}));
    let layers = &course.scenes[0].slides[0].background_layers;
    assert_eq!(
        layers.len(),
        crate::MAX_BACKGROUND_LAYERS,
        "the rest are dropped"
    );
    assert_eq!(layers[1].color.0, "#000001");
    assert!((layers[0].opacity - 1.0).abs() < f32::EPSILON, "clamped");
    assert!(errors(&course).is_empty(), "{:?}", errors(&course));
    let again = Course::from_json(&course.to_json().expect("saves")).expect("reloads");
    assert_eq!(again, course);
}

#[test]
fn a_slide_draws_its_masters_layers_until_it_has_a_background_of_its_own() {
    let master = json!({ "background_layers": [{ "color": "#AA0000" }] });
    assert_eq!(
        layer_colours(&with_backgrounds(json!({}), master.clone())),
        ["#AA0000"]
    );
    let coloured = with_backgrounds(json!({ "background": "#FFFFFF" }), master.clone());
    assert!(layer_colours(&coloured).is_empty());
    assert!(coloured.slide_background_is_plain(&coloured.scenes[0].slides[0]));
    let own = with_backgrounds(
        json!({ "background": "#FFFFFF", "background_layers": [{ "color": "#00BB00" }] }),
        master,
    );
    assert_eq!(layer_colours(&own), ["#00BB00"]);
    assert!(!own.slide_background_is_plain(&own.scenes[0].slides[0]));
}

#[test]
fn a_layer_picture_is_a_media_reference_and_a_bad_layer_is_reported() {
    let course = with_backgrounds(
        json!({ "background_layers": [
            { "color": "#FFFFFF", "fill_style": { "type": "picture", "src": "sky.png" } },
            { "color": "nope" }
        ] }),
        json!({}),
    );
    let mut seen = Vec::new();
    crate::visit_slide_media(&course.scenes[0].slides[0], &mut |r| {
        seen.push(r.src.to_owned())
    });
    assert_eq!(seen, ["sky.png"]);
    assert!(errors(&course).iter().any(|m| m.contains("nope")));
}

#[test]
fn a_backdrop_is_left_out_when_unset_and_its_blur_is_clamped() {
    let saved = |course: &Course| serde_json::to_value(object(course)).expect("saves");
    assert!(saved(&course_with(json!({}))).get("backdrop").is_none());
    let course = course_with(json!({ "backdrop": { "blend": "multiply", "blur": 1e9 } }));
    let backdrop = object(&course).backdrop.expect("backdrop");
    assert_eq!(backdrop.blend, crate::BlendMode::Multiply);
    assert!((backdrop.blur - crate::MAX_BACKDROP_BLUR).abs() < f32::EPSILON);
    assert!(errors(&course).is_empty(), "{:?}", errors(&course));
    let plain = course_with(json!({ "backdrop": { "blur": -4.0 } }));
    assert!(object(&plain).backdrop.expect("backdrop").is_none());
    assert_eq!(saved(&plain)["backdrop"], json!({}));
}

#[test]
fn more_backdrops_than_a_slide_draws_are_a_warning() {
    let warned = |mixing: usize, plain: usize| {
        let mut course = course_with(json!({}));
        let first = object(&course).clone();
        let objects = &mut course.scenes[0].slides[0].objects;
        objects.clear();
        for i in 0..mixing + plain {
            let mut next = first.clone();
            next.id = format!("o{i}");
            next.backdrop = Some(crate::Backdrop {
                blend: if i < mixing {
                    crate::BlendMode::Multiply
                } else {
                    crate::BlendMode::Normal
                },
                blur: 0.0,
            });
            objects.push(next);
        }
        course
            .validate()
            .iter()
            .any(|d| d.severity == Severity::Warning && d.message.contains("backdrop blur"))
    };
    assert!(!warned(crate::MAX_BACKDROPS_PER_SLIDE, 2));
    assert!(warned(crate::MAX_BACKDROPS_PER_SLIDE + 1, 0));
}
