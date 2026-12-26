//! The Properties rows for an object's blend mode and backdrop blur.

use coursecraft_course::{
    Backdrop, BlendMode, MAX_BACKDROP_BLUR, MAX_BACKDROPS_PER_SLIDE, Object, ObjectKind, Slide,
};
use egui::Ui;
use serde_json::{Value as Json, json};

use super::inspector_row;

fn mode_label(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Normal => tl!("Normal"),
        BlendMode::Multiply => tl!("Multiply"),
        BlendMode::Screen => tl!("Screen"),
        BlendMode::Overlay => tl!("Overlay"),
        BlendMode::Darken => tl!("Darken"),
        BlendMode::Lighten => tl!("Lighten"),
        BlendMode::SoftLight => tl!("Soft light"),
        BlendMode::Difference => tl!("Difference"),
    }
}

/// Blend mode for every object that takes one; Backdrop blur for those with a body.
pub(super) fn show_backdrop_rows(
    ui: &mut Ui,
    slide: &Slide,
    obj: &Object,
    actions: &mut Vec<(&'static str, Json)>,
) {
    if !Backdrop::blends(&obj.kind) {
        return;
    }
    let slide_id = slide.id.as_str();
    let current = obj.backdrop.unwrap_or_default();
    let command = |next: Backdrop| backdrop_command(slide_id, &obj.id, next);
    inspector_row(ui, "Blend mode", |ui| {
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, "prop_blend_mode", width)
            .selected_text(mode_label(current.blend))
            .show_ui(ui, |ui| {
                for blend in BlendMode::ALL {
                    let chosen = blend == current.blend;
                    if ui.selectable_label(chosen, mode_label(blend)).clicked() && !chosen {
                        actions.push(command(Backdrop { blend, ..current }));
                    }
                }
            });
    });
    if Backdrop::blurs(&obj.kind) {
        show_blur_row(ui, slide_id, obj, current, command, actions);
    }
    let layered = coursecraft_render::paint_quality(ui.ctx()).layered_effects;
    if let Some(note) = plain_reason(slide, obj, layered) {
        let p = coursecraft_render::palette(ui.ctx());
        ui.add(
            egui::Label::new(
                egui::RichText::new(note)
                    .size(coursecraft_render::SIZE_CAPTION)
                    .color(p.text_secondary),
            )
            .wrap(),
        );
    }
}

/// The command that gives an object the look `next`, or takes its look away when it is plain.
fn backdrop_command(slide_id: &str, object_id: &str, next: Backdrop) -> (&'static str, Json) {
    let value = if next.is_none() {
        Json::Null
    } else {
        json!(next)
    };
    (
        "object.set_backdrop",
        json!({ "slide": slide_id, "object": object_id, "backdrop": value }),
    )
}

/// Why the object draws plain although it has a blend mode or a blur.
fn plain_reason(slide: &Slide, obj: &Object, layered: bool) -> Option<String> {
    if !Backdrop::mixes(obj) {
        return None;
    }
    if !layered {
        return Some(tl!("In Lite performance mode this object draws plain.").to_owned());
    }
    // What is drawn before the object: a layer comes over the slide's own objects.
    let layer = slide
        .layers
        .iter()
        .find(|layer| layer.objects.iter().any(|o| o.id == obj.id));
    let beneath: Vec<&Object> = slide
        .objects
        .iter()
        .chain(layer.into_iter().flat_map(|layer| &layer.objects))
        .take_while(|o| o.id != obj.id)
        .collect();
    if beneath.iter().filter(|o| Backdrop::mixes(o)).count() >= MAX_BACKDROPS_PER_SLIDE {
        return Some(craft_i18n::fmt(
            tl!(
                "Only the first {n} objects with a blend mode or a backdrop blur on a slide draw it. This one draws plain."
            ),
            &[("n", &MAX_BACKDROPS_PER_SLIDE.to_string())],
        ));
    }
    let overlaps = |o: &Object| {
        let (a, b) = (&o.frame, &obj.frame);
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    };
    let mut reached = beneath.iter().filter(|o| overlaps(o));
    if reached
        .clone()
        .any(|o| matches!(o.kind, ObjectKind::Web { .. }))
    {
        return Some(tl!("Over a web object this object draws plain.").to_owned());
    }
    reached
        .any(|o| matches!(o.kind, ObjectKind::Video { .. }))
        .then(|| tl!("Over a video that plays or has played, this object draws plain.").to_owned())
}

fn show_blur_row(
    ui: &mut Ui,
    slide_id: &str,
    obj: &Object,
    current: Backdrop,
    command: impl Fn(Backdrop) -> (&'static str, Json),
    actions: &mut Vec<(&'static str, Json)>,
) {
    inspector_row(ui, "Backdrop blur", |ui| {
        let id = egui::Id::unique(("backdrop_blur", obj.id.as_str()));
        if let Some(cmd) = crate::drag_preview::live_committed_number(
            ui,
            id,
            current.blur,
            0.0..=MAX_BACKDROP_BLUR,
            " px",
            slide_id,
            |blur| command(Backdrop { blur, ..current }),
        ) {
            actions.push(cmd);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slide(objects: Json) -> Slide {
        let course = json!({
            "schema_version": 1, "id": "c", "title": "C",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{ "id": "s", "title": "S", "slides": [{
                "id": "one", "title": "One", "duration_ms": 1000, "objects": objects
            }] }]
        });
        let course = coursecraft_course::Course::from_json(&course.to_string()).expect("course");
        course.slide("one").expect("slide").clone()
    }

    fn glass(id: &str) -> Json {
        json!({
            "id": id, "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFFFF80" },
            "frame": { "x": 0, "y": 0, "w": 100, "h": 100 }, "backdrop": { "blur": 8 }
        })
    }

    #[test]
    fn a_plain_look_is_sent_as_null() {
        let mut look = Backdrop {
            blend: BlendMode::Multiply,
            blur: 0.0,
        };
        assert_eq!(
            backdrop_command("one", "a", look),
            (
                "object.set_backdrop",
                json!({ "slide": "one", "object": "a", "backdrop": { "blend": "multiply" } })
            )
        );
        look.blend = BlendMode::Normal;
        assert!(backdrop_command("one", "a", look).1["backdrop"].is_null());
    }

    #[test]
    fn the_author_is_told_why_an_object_draws_plain() {
        let five: Vec<Json> = ["a", "b", "c", "d", "e"].map(glass).into();
        let s = slide(json!(five));
        assert_eq!(plain_reason(&s, &s.objects[3], true), None);
        assert!(plain_reason(&s, &s.objects[4], true).is_some_and(|m| m.contains('4')));
        assert!(plain_reason(&s, &s.objects[0], false).is_some());

        let web = |x: i32| {
            json!({
                "id": "web",
                "kind": { "type": "web", "source": { "type": "url", "url": "https://example.com" } },
                "frame": { "x": x, "y": 0, "w": 50, "h": 50 }
            })
        };
        let over = slide(json!([web(10), glass("a")]));
        assert!(plain_reason(&over, &over.objects[1], true).is_some());
        let beside = slide(json!([web(400), glass("a")]));
        assert_eq!(plain_reason(&beside, &beside.objects[1], true), None);
        let plain = slide(json!([web(10)]));
        assert_eq!(plain_reason(&plain, &plain.objects[0], false), None);
    }
}
