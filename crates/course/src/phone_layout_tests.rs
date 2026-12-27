#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

const PHONE: f32 = 390.0;

fn course(slide: Value) -> Course {
    let mut slide = slide;
    slide["id"] = json!("s");
    slide["title"] = json!("A slide");
    serde_json::from_value(json!({
        "schema_version": crate::SCHEMA_VERSION, "id": "c", "title": "C",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "sc", "title": "S", "slides": [slide] }]
    }))
    .unwrap()
}

fn object(id: &str, kind: Value, (x, y, w, h): (f32, f32, f32, f32)) -> Value {
    json!({ "id": id, "kind": kind, "frame": { "x": x, "y": y, "w": w, "h": h } })
}

fn words(id: &str, frame: (f32, f32, f32, f32)) -> Value {
    sized(id, 24.0, frame)
}

fn sized(id: &str, size: f32, frame: (f32, f32, f32, f32)) -> Value {
    object(
        id,
        json!({ "type": "text", "text": "Words", "style": { "size": size } }),
        frame,
    )
}

fn picture(id: &str, frame: (f32, f32, f32, f32)) -> Value {
    object(id, json!({ "type": "image", "src": "media/a.png" }), frame)
}

fn rectangle(id: &str, frame: (f32, f32, f32, f32)) -> Value {
    object(
        id,
        json!({ "type": "shape", "shape": "rectangle", "fill": "#336699" }),
        frame,
    )
}

fn plan_of(course: &Course, layers: &[&str]) -> PhonePlan {
    let slide = course.slide("s").unwrap();
    phone_plan(course, slide, layers, &|o| shows_at_start(slide, o))
}

fn ids(blocks: &[PhoneBlock]) -> Vec<Vec<&str>> {
    blocks
        .iter()
        .map(|b| b.objects.iter().map(String::as_str).collect())
        .collect()
}

fn placed(blocks: &[PhoneBlock]) -> (Vec<PhonePlaced<'_>>, f32, PhoneMetrics) {
    let metrics = PhoneMetrics::new(1280.0, PHONE);
    let (out, end) = place_blocks(
        blocks,
        (metrics.margin, metrics.margin, metrics.column()),
        &metrics,
        &mut |_, _| 100.0,
    );
    (out, end, metrics)
}

#[test]
fn only_a_narrow_upright_window_is_a_phone() {
    assert!(is_phone_window(390.0, 844.0));
    assert!(!is_phone_window(844.0, 390.0), "turned");
    assert!(!is_phone_window(600.0, 900.0), "a tablet");
    for (w, h) in [
        (0.0, 800.0),
        (-5.0, 800.0),
        (f32::NAN, 800.0),
        (390.0, f32::INFINITY),
    ] {
        assert!(!is_phone_window(w, h), "{w} {h}");
    }
}

#[test]
fn separate_objects_follow_the_rows_of_the_slide() {
    let c = course(json!({ "objects": [
        words("right", (700.0, 200.0, 400.0, 200.0)),
        words("title", (100.0, 40.0, 1000.0, 80.0)),
        picture("left", (100.0, 210.0, 400.0, 200.0)),
    ]}));
    let plan = plan_of(&c, &[]);
    assert_eq!(ids(&plan.blocks), [["title"], ["left"], ["right"]]);
    assert_eq!(plan.blocks[0].kind, PhoneBlockKind::Text);
    assert_eq!(
        plan.blocks[1].kind,
        PhoneBlockKind::Whole(PhoneWhy::Together)
    );

    let mut arabic = c.clone();
    arabic.language = Some("ar".to_owned());
    let plan = plan_of(&arabic, &[]);
    assert_eq!(ids(&plan.blocks), [["title"], ["right"], ["left"]]);

    // The slides decide, not a player in another language.
    arabic.shown = Some(crate::ShownLanguage {
        tag: "ar".to_owned(),
        slides: "en".to_owned(),
        captions: "en".to_owned(),
    });
    let plan = plan_of(&arabic, &[]);
    assert_eq!(ids(&plan.blocks), [["title"], ["left"], ["right"]]);
}

#[test]
fn text_takes_the_width_and_a_wide_picture_keeps_its_proportions() {
    let c = course(json!({ "objects": [
        words("text", (100.0, 40.0, 300.0, 80.0)),
        picture("wide", (100.0, 200.0, 1000.0, 500.0)),
        picture("small", (100.0, 710.0, 90.0, 9.0)),
    ]}));
    let plan = plan_of(&c, &[]);
    let (out, end, metrics) = placed(&plan.blocks);
    assert_eq!(out[0].frame.w, metrics.column());
    assert_eq!(out[0].frame.h, 100.0, "as tall as it is measured");
    let wide = &out[1];
    assert!((wide.frame.w - metrics.column()).abs() < 0.01);
    assert!((wide.frame.w / wide.frame.h - 2.0).abs() < 0.01);
    assert_eq!(out[2].scale, 1.0, "a small picture does not grow");
    for pair in out.windows(2) {
        assert!(pair[1].frame.y >= pair[0].frame.y + pair[0].frame.h);
    }
    assert!(end >= out[2].frame.y + out[2].frame.h - 0.01);
}

#[test]
fn a_label_on_a_picture_and_the_members_of_a_group_stay_together() {
    let mut a = words("a", (100.0, 500.0, 100.0, 40.0));
    let mut b = words("b", (900.0, 500.0, 100.0, 40.0));
    a["group"] = json!("g");
    b["group"] = json!("g");
    let c = course(json!({
        "objects": [
            picture("map", (100.0, 100.0, 500.0, 300.0)),
            words("label", (200.0, 200.0, 100.0, 40.0)),
            a, b
        ],
        "groups": [{ "id": "g" }]
    }));
    assert_eq!(
        ids(&plan_of(&c, &[]).blocks),
        [vec!["map", "label"], vec!["a", "b"]]
    );
}

#[test]
fn a_connector_stays_with_what_it_joins() {
    let line = object(
        "line",
        json!({
            "type": "path",
            "points": [{ "x": 0.0, "y": 0.0 }, { "x": 1.0, "y": 1.0 }],
            "outline": { "color": "#000000", "width": 2.0 },
            "connector": "straight",
            "start_glue": { "object": "one", "site": 1 },
            "end_glue": { "object": "two", "site": 3 }
        }),
        (300.0, 140.0, 500.0, 1.0),
    );
    let c = course(json!({ "objects": [
        picture("one", (100.0, 100.0, 200.0, 80.0)),
        picture("two", (800.0, 100.0, 200.0, 80.0)),
        line,
        words("far", (100.0, 500.0, 200.0, 80.0)),
    ]}));
    assert_eq!(
        ids(&plan_of(&c, &[]).blocks),
        [vec!["one", "two", "line"], vec!["far"]]
    );
}

#[test]
fn a_card_holds_its_blocks_and_the_question_too() {
    let c = course(json!({ "objects": [
        rectangle("card", (100.0, 100.0, 900.0, 500.0)),
        words("one", (120.0, 120.0, 300.0, 100.0)),
        words("two", (120.0, 300.0, 300.0, 100.0)),
    ]}));
    let plan = plan_of(&c, &[]);
    assert_eq!(ids(&plan.blocks), [["card"]]);
    assert_eq!(plan.blocks[0].kind, PhoneBlockKind::Card);
    assert_eq!(ids(&plan.blocks[0].inner), [["one"], ["two"]]);
    let (out, end, _) = placed(&plan.blocks);
    let card = out[0].frame;
    for inner in &out[1..] {
        assert!(inner.frame.y > card.y && inner.frame.x > card.x);
        assert!(inner.frame.y + inner.frame.h < card.y + card.h);
        assert!(inner.frame.x + inner.frame.w < card.x + card.w);
    }
    assert!((end - (card.y + card.h)).abs() < 0.01);

    // A small shape with one text on it is a label, drawn as one.
    let c = course(json!({ "objects": [
        rectangle("card", (100.0, 100.0, 200.0, 80.0)),
        words("one", (120.0, 120.0, 100.0, 40.0)),
        words("two", (120.0, 300.0, 300.0, 100.0)),
    ]}));
    assert_eq!(
        ids(&plan_of(&c, &[]).blocks),
        [vec!["card", "one"], vec!["two"]]
    );
}

#[test]
fn a_full_picture_is_the_background_and_takes_no_room() {
    let c = course(json!({ "objects": [
        picture("back", (0.0, 0.0, 1280.0, 720.0)),
        words("one", (120.0, 120.0, 300.0, 100.0)),
        words("two", (120.0, 300.0, 300.0, 100.0)),
    ]}));
    let plan = plan_of(&c, &[]);
    assert_eq!(plan.background, ["back"]);
    assert_eq!(ids(&plan.blocks), [["one"], ["two"]]);
}

#[test]
fn a_masters_band_goes_behind_the_text_on_it_and_the_rest_takes_no_room() {
    let mut c = course(json!({ "master": "m", "objects": [
        words("title", (100.0, 20.0, 600.0, 60.0)),
        words("body", (100.0, 300.0, 600.0, 60.0)),
    ]}));
    c.masters = vec![
        serde_json::from_value(json!({ "id": "m", "title": "M", "objects": [
            picture("paper", (0.0, 0.0, 1280.0, 720.0)),
            rectangle("band", (0.0, 0.0, 1280.0, 100.0)),
            words("footer", (100.0, 680.0, 600.0, 30.0)),
        ]}))
        .unwrap(),
    ];
    let plan = plan_of(&c, &[]);
    assert_eq!(plan.master_background, ["paper"]);
    assert_eq!(ids(&plan.blocks), [["title"], ["body"]]);
    assert_eq!(plan.blocks[0].ground.as_deref(), Some("band"));
    assert_eq!(plan.blocks[1].ground, None);
}

#[test]
fn small_text_in_a_block_is_drawn_larger_as_far_as_the_column_goes() {
    let c = course(json!({ "objects": [
        picture("p", (100.0, 100.0, 200.0, 100.0)),
        sized("tiny", 10.0, (110.0, 110.0, 100.0, 20.0)),
        picture("q", (100.0, 300.0, 1000.0, 300.0)),
        sized("lost", 12.0, (110.0, 310.0, 100.0, 20.0)),
    ]}));
    let plan = plan_of(&c, &[]);
    let (out, _, metrics) = placed(&plan.blocks);
    assert!(10.0 * out[0].scale >= metrics.min_text - 0.01);
    assert!(out[1].scale < 1.0);
    let slide = c.slide("s").unwrap();
    assert_eq!(phone_small_text(&c, slide, PHONE), ["q", "lost"]);
}

#[test]
fn a_wide_control_gets_narrower_and_keeps_its_height() {
    let c = course(json!({ "objects": [
        object("go", json!({ "type": "button", "label": "Go on" }), (100.0, 100.0, 1000.0, 60.0)),
        object("ok", json!({ "type": "button", "label": "OK" }), (100.0, 300.0, 120.0, 60.0)),
    ]}));
    let plan = plan_of(&c, &[]);
    let (out, _, metrics) = placed(&plan.blocks);
    assert_eq!((out[0].frame.w, out[0].frame.h), (metrics.column(), 60.0));
    assert_eq!(out[0].scale, 1.0);
    assert!((out[1].frame.w / out[1].frame.h - 2.0).abs() < 0.01);
}

#[test]
fn dragged_compared_and_travelling_objects_stay_as_they_are() {
    let mut coin = picture("coin", (100.0, 100.0, 80.0, 80.0));
    coin["drag"] = json!({ "targets": ["box"] });
    let mut car = picture("car", (100.0, 500.0, 80.0, 40.0));
    car["motion_paths"] =
        json!([{ "id": "m", "points": [{ "x": 0, "y": 0 }, { "x": 600, "y": 0 }] }]);
    let c = course(json!({
        "objects": [
            coin,
            words("between", (400.0, 110.0, 100.0, 40.0)),
            picture("box", (900.0, 100.0, 200.0, 200.0)),
            car,
            picture("a", (100.0, 600.0, 50.0, 50.0)),
            picture("b", (900.0, 600.0, 50.0, 50.0)),
        ],
        "triggers": [{
            "when": { "event": "objects_intersect", "a": "a", "b": "b" },
            "action": { "action": "stop_all_media" }
        }]
    }));
    let plan = plan_of(&c, &[]);
    let find = |id: &str| {
        plan.blocks
            .iter()
            .find(|b| b.objects.iter().any(|o| o == id))
            .unwrap()
    };
    assert_eq!(find("coin").objects, ["coin", "box"]);
    assert_eq!(find("coin").kind, PhoneBlockKind::Whole(PhoneWhy::Dragged));
    assert_eq!(
        find("car").kind,
        PhoneBlockKind::Whole(PhoneWhy::MotionPath)
    );
    assert_eq!(find("car").frame.w, 680.0, "with the whole way");
    assert_eq!(find("a").kind, PhoneBlockKind::Whole(PhoneWhy::Compared));
    assert_eq!(phone_fallback(&c, c.slide("s").unwrap()), None);
}

#[test]
fn the_author_orders_keeps_together_and_leaves_out() {
    let mut a = words("a", (100.0, 0.0, 300.0, 60.0));
    let mut b = picture("b", (100.0, 100.0, 300.0, 60.0));
    let mut d = words("d", (100.0, 300.0, 300.0, 60.0));
    let mut e = words("e", (100.0, 400.0, 300.0, 60.0));
    a["phone"] = json!({ "hide": true });
    b["phone"] = json!({ "keep_with_next": true });
    d["phone"] = json!({ "keep_with_next": true });
    e["phone"] = json!({ "order": 1 });
    let c = course(json!({ "objects": [
        a, b, words("c", (100.0, 200.0, 300.0, 60.0)), d, e
    ]}));
    assert_eq!(
        ids(&plan_of(&c, &[]).blocks),
        [vec!["e"], vec!["b", "c"], vec!["d"]]
    );
}

#[test]
fn blocks_with_a_focus_order_change_places_among_themselves() {
    let mut a = words("a", (100.0, 0.0, 300.0, 60.0));
    let mut c3 = words("c", (100.0, 200.0, 300.0, 60.0));
    a["focus_order"] = json!(9);
    c3["focus_order"] = json!(2);
    let c = course(json!({ "objects": [a, words("b", (100.0, 100.0, 300.0, 60.0)), c3] }));
    assert_eq!(ids(&plan_of(&c, &[]).blocks), [["c"], ["b"], ["a"]]);
}

#[test]
fn hidden_objects_take_no_room_and_timed_ones_do() {
    let mut hidden = words("hidden", (100.0, 0.0, 300.0, 60.0));
    hidden["initial_state"] = json!("hidden");
    let mut late = words("late", (100.0, 100.0, 300.0, 60.0));
    late["timing"] = json!({ "start_ms": 3000 });
    let c = course(json!({ "objects": [hidden, late, words("b", (100.0, 200.0, 300.0, 60.0))] }));
    assert_eq!(ids(&plan_of(&c, &[]).blocks), [["late"], ["b"]]);
}

#[test]
fn the_question_takes_its_place_among_the_objects() {
    let c = course(json!({
        "objects": [
            words("above", (80.0, 0.0, 500.0, 40.0)),
            words("below", (80.0, 640.0, 500.0, 40.0)),
        ],
        "question": { "kind": "multiple_choice", "prompt": "Which one?", "choices": [
            { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B", "correct": false }
        ]}
    }));
    let plan = plan_of(&c, &[]);
    assert_eq!(plan.blocks[1].kind, PhoneBlockKind::Question);
    assert_eq!(plan.blocks.len(), 3);
}

#[test]
fn a_layer_joins_the_column_or_stands_over_it() {
    let c = course(json!({
        "objects": [
            words("a", (100.0, 100.0, 500.0, 60.0)),
            picture("b", (100.0, 400.0, 500.0, 200.0)),
        ],
        "layers": [
            { "id": "more", "name": "More", "objects": [words("m", (100.0, 250.0, 500.0, 60.0))] },
            { "id": "card", "name": "Card", "objects": [
                rectangle("sheet", (80.0, 80.0, 800.0, 560.0)),
                words("t", (120.0, 120.0, 500.0, 60.0)),
            ]},
            { "id": "ask", "name": "Ask", "presentation": "dialog",
              "objects": [words("q", (900.0, 20.0, 100.0, 60.0))] },
            { "id": "whole", "name": "Whole", "hide_base_objects": true,
              "objects": [words("w", (100.0, 20.0, 500.0, 60.0))] },
        ]
    }));
    let plan = plan_of(&c, &["more"]);
    assert_eq!(ids(&plan.blocks), [["a"], ["m"], ["b"]]);
    assert!(plan.sheets.is_empty());

    let plan = plan_of(&c, &["card", "ask"]);
    assert_eq!(ids(&plan.blocks), [["a"], ["b"]]);
    let layers: Vec<&str> = plan.sheets.iter().map(|s| s.layer.as_str()).collect();
    assert_eq!(layers, ["card", "ask"]);
    assert_eq!(ids(&plan.sheets[0].blocks[0].inner), [["t"]]);
    let modal: Vec<bool> = plan.sheets.iter().map(|s| s.modal).collect();
    assert_eq!(modal, [false, true], "a dialog keeps the column still");

    // A layer that hides the base objects is the column.
    let slide = c.slide("s").unwrap();
    let plan = phone_plan(&c, slide, &["whole"], &|o| o.id == "w");
    assert_eq!(ids(&plan.blocks), [["w"]]);
    assert!(plan.sheets.is_empty());
}

#[test]
fn slides_that_cannot_reflow_say_why() {
    let why = |slide: Value| {
        let c = course(slide);
        phone_fallback(&c, c.slide("s").unwrap())
    };
    let mut free = picture("free", (100.0, 100.0, 80.0, 80.0));
    free["drag"] = json!({});
    assert_eq!(
        why(json!({ "objects": [free] })),
        Some(PhoneFallback::FreeDrag)
    );
    assert_eq!(
        why(json!({ "objects": [
            words("a", (0.0, 0.0, 100.0, 50.0)),
            object("spot", json!({ "type": "spotlight", "targets": ["a"] }), (0.0, 0.0, 100.0, 50.0)),
        ]})),
        Some(PhoneFallback::Spotlight)
    );
    assert_eq!(why(json!({ "objects": [] })), Some(PhoneFallback::Empty));
    assert_eq!(
        why(json!({ "objects": [
            picture("map", (50.0, 100.0, 1100.0, 500.0)),
            words("label", (200.0, 200.0, 100.0, 40.0)),
        ]})),
        Some(PhoneFallback::OneBlock)
    );
    assert_eq!(
        why(json!({ "objects": [words("a", (0.0, 0.0, 1200.0, 500.0))] })),
        None,
        "one long text still reads better in a column"
    );
}

#[test]
fn a_turned_frame_counts_with_its_corners() {
    let mut turned = picture("turned", (400.0, 300.0, 400.0, 20.0));
    turned["rotation"] = json!(90.0);
    let c = course(json!({ "objects": [turned, words("a", (100.0, 20.0, 100.0, 40.0))] }));
    let plan = plan_of(&c, &[]);
    let block = plan
        .blocks
        .iter()
        .find(|b| b.objects == ["turned"])
        .unwrap();
    assert!((block.frame.w - 20.0).abs() < 0.1, "{:?}", block.frame);
    assert!((block.frame.h - 400.0).abs() < 0.1, "{:?}", block.frame);
}

#[test]
fn hostile_numbers_give_finite_frames() {
    let mut c = course(json!({ "objects": [
        words("a", (0.0, 0.0, 100.0, 40.0)),
        words("b", (0.0, 100.0, 100.0, 40.0)),
        picture("c", (0.0, 200.0, 100.0, 40.0)),
        picture("d", (0.0, 300.0, 100.0, 40.0)),
        picture("e", (0.0, 400.0, 100.0, 40.0)),
    ]}));
    let frames = [
        (f32::NAN, 0.0, 10.0, 10.0),
        (0.0, 0.0, 0.0, 0.0),
        (0.0, 0.0, -50.0, 40.0),
        (0.0, 0.0, f32::INFINITY, 40.0),
        (-1.0e30, -1.0e30, 2.0e30, 2.0e30),
    ];
    let objects = &mut c.scenes[0].slides[0].objects;
    for (object, (x, y, w, h)) in objects.iter_mut().zip(frames) {
        object.frame = Rect { x, y, w, h };
        object.rotation = f32::NAN;
    }
    let plan = plan_of(&c, &[]);
    assert!(plan.blocks.is_empty(), "{:?}", plan.blocks);

    c.scenes[0].slides[0].objects[0].frame = Rect {
        x: 0.0,
        y: 0.0,
        w: 0.001,
        h: 9.0e5,
    };
    let plan = plan_of(&c, &[]);
    for window in [0.0, -10.0, 1.0, 390.0, 1.0e30, f32::NAN, f32::INFINITY] {
        for slide_width in [0.0, -1.0, 1280.0, 1.0e30, f32::NAN] {
            let metrics = PhoneMetrics::new(slide_width, window);
            for height in [f32::NAN, -5.0, 1.0e30, f32::INFINITY] {
                let (out, end) = place_blocks(
                    &plan.blocks,
                    (metrics.margin, 0.0, metrics.column()),
                    &metrics,
                    &mut |_, _| height,
                );
                assert!(end.is_finite());
                for placed in out {
                    let f = placed.frame;
                    assert!(
                        [f.x, f.y, f.w, f.h, placed.scale]
                            .iter()
                            .all(|v| v.is_finite())
                    );
                    assert!(f.w > 0.0 && f.h > 0.0);
                }
            }
        }
    }
}

#[test]
fn hundreds_of_objects_take_no_time() {
    let mut objects = vec![rectangle("card", (0.0, 0.0, 1200.0, 640.0))];
    for i in 0..800 {
        let (x, y) = ((i % 40) as f32 * 30.0, (i / 40) as f32 * 32.0);
        objects.push(words(&format!("o{i}"), (x, y, 28.0, 30.0)));
    }
    // And as many on top of each other.
    for i in 0..400 {
        objects.push(rectangle(&format!("p{i}"), (10.0, 10.0, 600.0, 300.0)));
    }
    let c = course(json!({ "objects": objects }));
    let begin = std::time::Instant::now();
    let plan = plan_of(&c, &[]);
    assert!(!plan.blocks.is_empty());
    // Generous: a debug build on a busy machine still ends well before this.
    assert!(begin.elapsed().as_secs_f32() < 2.0, "{:?}", begin.elapsed());
}

#[test]
fn the_checker_names_slides_that_show_whole_and_text_that_stays_small() {
    let found = |course: &Course| -> Vec<(&'static str, Vec<String>)> {
        course
            .audit()
            .findings
            .into_iter()
            .filter(|f| f.check.starts_with("phone-"))
            .map(|f| (f.check, f.objects))
            .collect()
    };
    let mut spot = course(json!({ "objects": [
        object("s", json!({ "type": "spotlight", "targets": ["w"] }), (100.0, 100.0, 200.0, 200.0)),
        words("w", (100.0, 500.0, 400.0, 60.0)),
    ]}));
    assert!(found(&spot).is_empty(), "the phone layout is off");
    spot.player.phone_layout = crate::PhoneLayout::Column;
    assert_eq!(found(&spot), [("phone-layout", vec![])]);

    // A tiny text on a picture keeps to it, and the pair cannot grow any more.
    let mut small = course(json!({ "objects": [
        picture("p", (40.0, 40.0, 1100.0, 300.0)),
        sized("t", 10.0, (60.0, 60.0, 200.0, 30.0)),
        words("w", (100.0, 500.0, 400.0, 60.0)),
    ]}));
    small.player.phone_layout = crate::PhoneLayout::Column;
    let findings = found(&small);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "phone-text-size");
    assert!(findings[0].1.contains(&"t".to_owned()));
}

#[test]
fn a_full_object_that_can_be_used_stays_behind_the_column_and_says_so() {
    let click = |object: &str| json!({ "action": { "action": "resume_timeline" }, "when": { "event": "click", "object": object } });
    let slide = |back: Value, triggers: Value| {
        course(json!({
            "objects": [back, words("one", (120.0, 120.0, 300.0, 100.0))],
            "triggers": triggers,
        }))
    };
    let full = (0.0, 0.0, 1280.0, 720.0);

    let plain = plan_of(&slide(picture("back", full), json!([])), &[]);
    assert!(plain.usable.is_empty());
    let clicked = plan_of(&slide(picture("back", full), json!([click("back")])), &[]);
    assert_eq!(
        (clicked.background, clicked.usable),
        (vec!["back".to_owned()], vec!["back".to_owned()])
    );
    let elsewhere = plan_of(&slide(picture("back", full), json!([click("one")])), &[]);
    assert!(elsewhere.usable.is_empty());

    let zoom = object(
        "back",
        json!({ "type": "image", "src": "a.png", "zoomable": true }),
        full,
    );
    assert_eq!(plan_of(&slide(zoom, json!([])), &[]).usable, ["back"]);
    let mut hover = rectangle("back", full);
    hover["states"] = json!([{ "name": "hover", "fill": "#000000" }]);
    assert_eq!(plan_of(&slide(hover, json!([])), &[]).usable, ["back"]);
}

#[test]
fn a_full_picture_with_things_on_it_is_no_background() {
    let full = (0.0, 0.0, 1280.0, 720.0);
    let why = |objects: Value| {
        let c = course(json!({ "objects": objects }));
        let slide = c.slide("s").unwrap();
        (plan_of(&c, &[]).background, phone_fallback(&c, slide))
    };
    let hotspot = object(
        "spot",
        json!({ "type": "hotspot" }),
        (300.0, 300.0, 200.0, 100.0),
    );
    let marker = object(
        "mark",
        json!({ "type": "marker" }),
        (300.0, 300.0, 40.0, 40.0),
    );
    let field = object(
        "field",
        json!({ "type": "text_entry", "variable": "v" }),
        (300.0, 300.0, 300.0, 50.0),
    );
    for thing in [hotspot, marker, field.clone()] {
        assert_eq!(
            why(json!([picture("back", full), thing])),
            (vec![], Some(PhoneFallback::OneBlock))
        );
    }
    // On a card of its own a field does not mean the picture.
    let (background, fallback) = why(json!([
        picture("back", full),
        rectangle("card", (200.0, 200.0, 700.0, 300.0)),
        field,
        words("title", (220.0, 220.0, 400.0, 50.0)),
    ]));
    assert_eq!((background, fallback), (vec!["back".to_owned()], None));
}

#[test]
fn a_hotspot_question_on_a_full_picture_is_a_block_unless_its_places_get_too_small() {
    let why = |side: f32| {
        let mut c = course(json!({
            "objects": [picture("map", (0.0, 0.0, 1280.0, 700.0))],
            "question": {
                "kind": "hotspot", "prompt": "Where?", "choices": [], "hotspot_image": "map",
                "regions": [{ "id": "r", "shape": "rect", "x": 100.0, "y": 100.0, "w": side, "h": side, "correct": true }],
            },
        }));
        c.player.phone_layout = crate::PhoneLayout::Column;
        let plan = plan_of(&c, &[]);
        assert!(plan.background.is_empty());
        assert!(plan.blocks.iter().any(|b| b.objects == ["map"]));
        phone_fallback(&c, c.slide("s").unwrap())
    };
    assert_eq!(why(200.0), None);
    assert_eq!(why(40.0), Some(PhoneFallback::SmallTargets));
}

#[test]
fn the_checker_warns_when_the_only_way_on_is_hidden_on_phones() {
    let found = |hide: bool, nav: bool, order: u16| -> Vec<&'static str> {
        let mut c = course(json!({
            "objects": [
                words("a", (100.0, 100.0, 400.0, 60.0)),
                object("go", json!({ "type": "button", "label": "On", "style": { "size": 30.0 } }), (100.0, 300.0, 200.0, 60.0)),
            ],
            "triggers": [{ "action": { "action": "jump_to_slide", "target": "next" }, "when": { "event": "click", "object": "go" } }],
        }));
        c.player.phone_layout = crate::PhoneLayout::Column;
        c.player.show_nav = nav;
        c.player.show_menu = false;
        c.scenes[0].slides[0].objects[1].phone = Some(crate::PhoneObject {
            hide,
            order: Some(order),
            ..crate::PhoneObject::default()
        });
        c.audit()
            .findings
            .iter()
            .filter(|f| f.check.starts_with("phone-"))
            .map(|f| f.check)
            .collect()
    };
    assert!(found(false, false, 1).is_empty());
    assert_eq!(found(true, false, 1), ["phone-hidden-way-on"]);
    assert!(found(true, true, 1).is_empty(), "Next leads on");
    assert_eq!(found(false, true, 0), ["phone-order"]);
    assert_eq!(found(false, true, 1000), ["phone-order"]);
}

#[test]
fn a_control_made_narrower_reports_small_text_and_a_label_without_room() {
    let wide = |label: &str, size: f32| {
        let c = course(json!({ "objects": [
            words("a", (100.0, 100.0, 400.0, 60.0)),
            object("go", json!({ "type": "button", "label": label, "style": { "size": size } }), (100.0, 300.0, 1000.0, 50.0)),
        ]}));
        let slide = c.slide("s").unwrap();
        (
            phone_small_text(&c, slide, PHONE),
            phone_tight_labels(&c, slide, PHONE),
        )
    };
    assert_eq!(wide("On", 24.0), (vec![], vec![]));
    assert_eq!(wide("On", 16.0).0, ["go"]);
    assert_eq!(wide(&"a long label ".repeat(8), 24.0).1, ["go"]);
}

/// The slides and objects of the checker's finding for videos that cannot be started.
fn stuck_videos(course: &Course) -> Vec<(String, Vec<String>)> {
    course
        .audit()
        .findings
        .into_iter()
        .filter(|f| f.check == "phone-hidden-video")
        .map(|f| (f.slide.unwrap(), f.objects))
        .collect()
}

/// A slide with some text, a button and a video hidden on phones, that Next waits for.
fn waits_for_a_hidden_video() -> Course {
    let mut film = object(
        "film",
        json!({ "type": "video", "src": "media/a.mp4", "controls": "always" }),
        (100.0, 200.0, 320.0, 180.0),
    );
    film["phone"] = json!({ "hide": true });
    let mut c = course(json!({ "objects": [
        words("a", (100.0, 100.0, 400.0, 60.0)),
        film,
        object("go", json!({ "type": "button", "label": "On", "style": { "size": 30.0 } }), (100.0, 500.0, 200.0, 60.0)),
    ]}));
    c.player.phone_layout = crate::PhoneLayout::Column;
    c.player.next_requires = crate::NextRequirement::VideosWatched;
    c
}

#[test]
fn the_checker_warns_when_next_waits_for_a_video_hidden_on_phones() {
    let one = [("s".to_owned(), vec!["film".to_owned()])];
    let c = waits_for_a_hidden_video();
    assert_eq!(stuck_videos(&c), one);
    let finding = c
        .audit()
        .findings
        .into_iter()
        .find(|f| f.check == "phone-hidden-video")
        .unwrap();
    assert_eq!(finding.severity, crate::AuditSeverity::Warning);

    // Nothing to warn about.
    let without = |change: &dyn Fn(&mut Course)| {
        let mut c = waits_for_a_hidden_video();
        change(&mut c);
        assert!(stuck_videos(&c).is_empty());
    };
    without(&|c| c.player.phone_layout = crate::PhoneLayout::Scale);
    without(&|c| c.player.next_requires = crate::NextRequirement::TimelineEnds);
    without(&|c| c.player.show_nav = false);
    without(&|c| c.scenes[0].slides[0].objects[1].phone = None);
    without(&|c| {
        if let ObjectKind::Video { autoplay, .. } = &mut c.scenes[0].slides[0].objects[1].kind {
            *autoplay = true;
        }
    });

    // The slide's own setting decides, too.
    let mut c = waits_for_a_hidden_video();
    c.player.phone_layout = crate::PhoneLayout::Scale;
    c.scenes[0].slides[0].player =
        serde_json::from_value(json!({ "phone_layout": "column" })).unwrap();
    assert_eq!(stuck_videos(&c), one);
}

#[test]
fn a_button_that_shows_on_phones_starts_a_hidden_video() {
    let mut c = waits_for_a_hidden_video();
    c.scenes[0].slides[0].triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "click", "object": "go" },
            "action": { "action": "play_media", "object": "film" }
        }))
        .unwrap(),
    );
    assert!(stuck_videos(&c).is_empty());
    // The button is hidden as well.
    c.scenes[0].slides[0].objects[2].phone = Some(crate::PhoneObject {
        hide: true,
        ..crate::PhoneObject::default()
    });
    assert_eq!(stuck_videos(&c).len(), 1);
    // The timeline starts it.
    c.scenes[0].slides[0].triggers[0].when =
        serde_json::from_value(json!({ "event": "timeline_starts" })).unwrap();
    assert!(stuck_videos(&c).is_empty());
}

#[test]
fn a_hidden_video_of_a_drawn_question_is_named_once_on_the_question() {
    let mut c = waits_for_a_hidden_video();
    let mut question = c.scenes[0].slides[0].clone();
    question.id = "asked".to_owned();
    let bank = json!({ "id": "b", "title": "Bank", "slides": [question] });
    c.banks = vec![serde_json::from_value(bank).unwrap()];
    let slide = &mut c.scenes[0].slides[0];
    slide.objects.clear();
    slide.draw = Some(serde_json::from_value(json!({ "bank": "b", "count": 1 })).unwrap());
    let one = [("asked".to_owned(), vec!["film".to_owned()])];
    assert_eq!(stuck_videos(&c), one);
    // Only the slide that draws it asks for the column and the videos.
    c.player.phone_layout = crate::PhoneLayout::Scale;
    c.player.next_requires = crate::NextRequirement::Nothing;
    c.scenes[0].slides[0].player = serde_json::from_value(json!({
        "phone_layout": "column", "next_requires": { "kind": "videos_watched" }
    }))
    .unwrap();
    assert_eq!(stuck_videos(&c), one);
    // The course asks for both, and the slide that draws it shows whole.
    let c = {
        let mut c = c;
        c.player.phone_layout = crate::PhoneLayout::Column;
        c.player.next_requires = crate::NextRequirement::VideosWatched;
        c.scenes[0].slides[0].player =
            serde_json::from_value(json!({ "phone_layout": "scale" })).unwrap();
        c
    };
    assert!(stuck_videos(&c).is_empty());
}

#[test]
fn a_video_in_a_window_of_its_own_never_starts_by_itself() {
    let mut c = waits_for_a_hidden_video();
    if let ObjectKind::Video {
        autoplay,
        new_window,
        ..
    } = &mut c.scenes[0].slides[0].objects[1].kind
    {
        *autoplay = true;
        *new_window = true;
    }
    assert_eq!(stuck_videos(&c).len(), 1);
}

#[test]
fn next_comes_back_on_a_question_that_submit_hid_it_from() {
    let mut c = waits_for_a_hidden_video();
    c.player.show_submit = true;
    c.scenes[0].slides[0].player =
        serde_json::from_value(json!({ "show_nav": false, "show_submit": true })).unwrap();
    assert!(stuck_videos(&c).is_empty(), "no question, no Next");
    c.scenes[0].slides[0].question = Some(
        serde_json::from_value(json!({
            "kind": "multiple_choice", "prompt": "Pick one",
            "choices": [{ "id": "x", "text": "X", "correct": true }, { "id": "y", "text": "Y" }]
        }))
        .unwrap(),
    );
    assert_eq!(stuck_videos(&c).len(), 1);
    // The course shows no Next, so none comes back.
    c.player.show_nav = false;
    assert!(stuck_videos(&c).is_empty());
}

#[test]
fn hidden_videos_on_a_layer_a_master_and_in_a_copy_of_a_component_are_found() {
    let one = [("s".to_owned(), vec!["film".to_owned()])];
    let without_film = || {
        let mut c = waits_for_a_hidden_video();
        let film = c.scenes[0].slides[0].objects.remove(1);
        (c, film)
    };

    let (mut c, film) = without_film();
    let mut layer: crate::Layer =
        serde_json::from_value(json!({ "id": "more", "name": "More" })).unwrap();
    layer.objects.push(film);
    c.scenes[0].slides[0].layers.push(layer);
    assert_eq!(stuck_videos(&c), one);

    // A trigger of the master names the video, so it plays on the slide.
    let (mut c, film) = without_film();
    let mut master: Slide = serde_json::from_value(json!({
        "id": "m", "title": "M",
        "triggers": [{ "when": { "event": "timeline_starts" },
            "action": { "action": "stop_media", "object": "film" } }]
    }))
    .unwrap();
    master.objects.push(film);
    c.masters.push(master);
    c.scenes[0].slides[0].master = Some("m".to_owned());
    assert_eq!(stuck_videos(&c), one);

    let (mut c, mut film) = without_film();
    film.group = Some("g".to_owned());
    let film = serde_json::to_value(film).unwrap();
    c.components = vec![
        serde_json::from_value(json!({ "id": "card", "title": "Card", "objects": [film] }))
            .unwrap(),
    ];
    c.place_component("card", "s", None, "copy", (0.0, 0.0), &Default::default())
        .unwrap();
    assert_eq!(stuck_videos(&c), one);
}
