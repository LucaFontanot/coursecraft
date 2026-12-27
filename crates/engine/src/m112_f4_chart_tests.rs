//! M112 fix step f4 tests (engine): Format Painter with charts (5.3) and flip skipping charts.

use crate::Session;
use coursecraft_course::{ChartLegendPosition, ChartNumberFormat, Color, Course, ObjectKind};
use serde_json::json;

fn test_course() -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m112-f4-engine-test",
        "title": "Chart Engine F4 Test",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 5000,
                "objects": []
            }]
        }]
    });
    Course::from_json(&raw.to_string()).expect("valid course")
}

fn chart_id(s: &mut Session, kind: &str) -> String {
    s.execute(
        "chart.insert",
        &json!({ "slide": "s1", "chart_kind": kind }),
    )
    .expect("insert chart")["id"]
        .as_str()
        .expect("chart id")
        .to_owned()
}

fn assert_chart_preserved_and_styled(obj: &coursecraft_course::Object) {
    let ObjectKind::Chart {
        chart_kind,
        title,
        categories,
        series,
        legend,
        category_axis_title,
        value_axis_title,
        show_values,
        patterns,
        number_format,
        prefix,
        suffix,
        min,
        max,
        font,
        text_size,
        text_color,
        background,
        ..
    } = &obj.kind
    else {
        panic!("expected chart");
    };

    assert_eq!(*legend, ChartLegendPosition::Top);
    assert!(*show_values);
    assert!(*patterns);
    assert_eq!(*number_format, ChartNumberFormat::Integer);
    assert_eq!(font.as_deref(), Some("Georgia"));
    assert_eq!(*text_size, Some(16.0));
    assert_eq!(*text_color, Some(Color("#112233".to_owned())));
    assert_eq!(*background, Some(Color("#F0F4F8".to_owned())));
    assert_eq!(series[0].color, Some(Color("#AA1122".to_owned())));

    assert_eq!(*chart_kind, coursecraft_course::ChartKind::Pie);
    assert_eq!(title.as_deref(), Some("Target Title"));
    assert_eq!(categories, &vec!["North", "South", "East"]);
    assert_eq!(series.len(), 1);
    assert_eq!(series[0].name, "Dst S1");
    assert_eq!(series[0].values, vec![Some(5.0), Some(15.0), Some(25.0)]);
    assert_eq!(category_axis_title.as_deref(), Some("Dst Cat Axis"));
    assert_eq!(value_axis_title.as_deref(), Some("Dst Val Axis"));
    assert_eq!(prefix.as_deref(), Some("€"));
    assert_eq!(suffix.as_deref(), Some(" kg"));
    assert_eq!(*min, Some(-10.0));
    assert_eq!(*max, Some(50.0));
}

#[test]
fn m112_f4_5_3_format_painter_chart_to_chart_copies_settings_not_data() {
    let mut s = Session::new(test_course());
    let src = chart_id(&mut s, "column");
    let dst = chart_id(&mut s, "pie");

    s.execute(
        "chart.set_data",
        &json!({
            "slide": "s1",
            "object": src,
            "categories": ["Alpha", "Beta"],
            "series": [
                { "name": "Src S1", "values": [10.0, 20.0], "color": "#AA1122" },
                { "name": "Src S2", "values": [30.0, 40.0], "color": "#22AA33" }
            ]
        }),
    )
    .expect("set src data");
    s.execute(
        "chart.set_options",
        &json!({
            "slide": "s1",
            "object": src,
            "title": "Source Title",
            "legend": "top",
            "category_axis_title": "Src Cat Axis",
            "value_axis_title": "Src Val Axis",
            "show_values": true,
            "patterns": true,
            "number_format": "integer",
            "prefix": "$",
            "suffix": " units",
            "min": 0.0,
            "max": 100.0,
            "font": "Georgia",
            "text_size": 16.0,
            "text_color": "#112233",
            "background": "#F0F4F8"
        }),
    )
    .expect("set src options");

    s.execute(
        "chart.set_data",
        &json!({
            "slide": "s1",
            "object": dst,
            "categories": ["North", "South", "East"],
            "series": [
                { "name": "Dst S1", "values": [5.0, 15.0, 25.0], "color": "#123456" }
            ]
        }),
    )
    .expect("set dst data");
    s.execute(
        "chart.set_options",
        &json!({
            "slide": "s1",
            "object": dst,
            "title": "Target Title",
            "category_axis_title": "Dst Cat Axis",
            "value_axis_title": "Dst Val Axis",
            "prefix": "€",
            "suffix": " kg",
            "min": -10.0,
            "max": 50.0
        }),
    )
    .expect("set dst options");

    let undo_before = s.undo_len();
    let res = s
        .execute(
            "object.apply_style",
            &json!({
                "slide": "s1",
                "source_slide": "s1",
                "source": src,
                "object": dst
            }),
        )
        .expect("apply chart style");
    assert_eq!(res["changed"], 1);
    assert_eq!(s.undo_len(), undo_before + 1);

    let obj = s.course.slide("s1").unwrap().object(&dst).unwrap().0;
    assert_chart_preserved_and_styled(obj);

    // One undo reverts cleanly.
    s.undo().expect("undo");
    let undone = s.course.slide("s1").unwrap().object(&dst).unwrap().0;
    if let ObjectKind::Chart { font, legend, .. } = &undone.kind {
        assert_eq!(*font, None);
        assert_eq!(*legend, ChartLegendPosition::Bottom);
    }
}

#[test]
fn m112_f4_5_3_format_painter_chart_to_text_and_text_to_chart() {
    let mut s = Session::new(test_course());
    let chart = chart_id(&mut s, "column");
    let text = s
        .execute(
            "object.add",
            &json!({
                "slide": "s1",
                "frame": { "x": 10.0, "y": 10.0, "w": 240.0, "h": 60.0 },
                "kind": {
                    "type": "text",
                    "text": "Hello",
                    "style": { "font": "Inter", "size": 22.0, "color": "#222222", "align": "center" }
                }
            }),
        )
        .expect("add text")["id"]
        .as_str()
        .expect("text id")
        .to_owned();

    s.execute(
        "chart.set_options",
        &json!({
            "slide": "s1",
            "object": chart,
            "font": "Georgia",
            "text_color": "#CC3344"
        }),
    )
    .expect("style chart");

    // Chart -> Text copies font and colour, preserving text size and alignment.
    s.execute(
        "object.apply_style",
        &json!({
            "slide": "s1",
            "source_slide": "s1",
            "source": chart,
            "object": text
        }),
    )
    .expect("chart -> text");
    if let ObjectKind::Text { style, .. } =
        &s.course.slide("s1").unwrap().object(&text).unwrap().0.kind
    {
        assert_eq!(style.font, "Georgia");
        assert_eq!(style.color, Color("#CC3344".to_owned()));
        assert_eq!(style.size, 22.0);
        assert_eq!(style.align, coursecraft_course::Align::Center);
    } else {
        panic!("expected text");
    }

    // Text -> Chart copies font and colour, leaving chart data intact.
    let text2 = s
        .execute(
            "object.add",
            &json!({
                "slide": "s1",
                "frame": { "x": 10.0, "y": 90.0, "w": 240.0, "h": 60.0 },
                "kind": {
                    "type": "text",
                    "text": "Styled",
                    "style": { "font": "Lora", "size": 18.0, "color": "#0055AA" }
                }
            }),
        )
        .expect("add text2")["id"]
        .as_str()
        .expect("text2 id")
        .to_owned();

    s.execute(
        "object.apply_style",
        &json!({
            "slide": "s1",
            "source_slide": "s1",
            "source": text2,
            "object": chart
        }),
    )
    .expect("text -> chart");
    if let ObjectKind::Chart {
        font,
        text_color,
        categories,
        ..
    } = &s.course.slide("s1").unwrap().object(&chart).unwrap().0.kind
    {
        assert_eq!(font.as_deref(), Some("Lora"));
        assert_eq!(*text_color, Some(Color("#0055AA".to_owned())));
        assert_eq!(categories.len(), 4);
    } else {
        panic!("expected chart");
    }
}

#[test]
fn m112_f4_flip_skips_chart_alone_and_flips_others_in_multi() {
    let mut s = Session::new(test_course());
    let chart = chart_id(&mut s, "column");
    let shape = s
        .execute(
            "object.add",
            &json!({
                "slide": "s1",
                "frame": { "x": 10.0, "y": 10.0, "w": 120.0, "h": 80.0 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" }
            }),
        )
        .expect("add shape")["id"]
        .as_str()
        .expect("shape id")
        .to_owned();

    let undo_before = s.undo_len();
    let res_chart = s
        .execute(
            "object.flip",
            &json!({ "slide": "s1", "object": chart, "axis": "horizontal" }),
        )
        .expect("flip chart no-op");
    assert_eq!(res_chart["changed"], 0);
    assert_eq!(s.undo_len(), undo_before);
    assert!(
        !s.course
            .slide("s1")
            .unwrap()
            .object(&chart)
            .unwrap()
            .0
            .flip_h
    );

    let res_multi = s
        .execute(
            "object.flip",
            &json!({ "slide": "s1", "objects": [chart, shape], "axis": "horizontal" }),
        )
        .expect("flip multi");
    assert_eq!(res_multi["changed"], 1);
    assert!(
        !s.course
            .slide("s1")
            .unwrap()
            .object(&chart)
            .unwrap()
            .0
            .flip_h
    );
    assert!(
        s.course
            .slide("s1")
            .unwrap()
            .object(&shape)
            .unwrap()
            .0
            .flip_h
    );
}

#[test]
fn hunt0220_c_format_painter_chart_to_shape_text_ignored() {
    let mut s = Session::new(test_course());
    let chart = chart_id(&mut s, "column");
    s.execute(
        "chart.set_options",
        &json!({
            "slide": "s1",
            "object": chart,
            "font": "Georgia",
            "text_color": "#CC3344"
        }),
    )
    .expect("style chart");
    let shape = s
        .execute(
            "object.add",
            &json!({
                "slide": "s1",
                "frame": { "x": 10.0, "y": 10.0, "w": 240.0, "h": 60.0 },
                "kind": {
                    "type": "shape",
                    "shape": "rectangle",
                    "fill": "#FFFFFF",
                    "text": {
                        "text": "Hello",
                        "style": { "font": "Inter", "size": 22.0, "color": "#222222" }
                    }
                }
            }),
        )
        .expect("add shape")["id"]
        .as_str()
        .expect("shape id")
        .to_owned();
    s.execute(
        "object.apply_style",
        &json!({
            "slide": "s1",
            "source_slide": "s1",
            "source": chart,
            "objects": [shape]
        }),
    )
    .expect("chart -> shape");
    let ObjectKind::Shape {
        text: Some(shape_text),
        ..
    } = &s.course.slide("s1").unwrap().object(&shape).unwrap().0.kind
    else {
        panic!("expected shape text");
    };
    assert_eq!(
        shape_text.style.font, "Georgia",
        "format painter chart -> shape must copy the chart font like it does for a text box"
    );
    assert_eq!(shape_text.style.color, Color("#CC3344".to_owned()));
}
