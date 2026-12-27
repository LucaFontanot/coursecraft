use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, Color, Course, ObjectKind, ThemeColorSlot,
    chart_default_series_color,
};
use serde_json::json;

use crate::Session;

fn empty_session() -> Session {
    let course = Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "m112-s5-engine",
            "title": "Chart Commands",
            "scenes": [{
                "id": "sc1",
                "title": "Scene 1",
                "slides": [{
                    "id": "s1",
                    "title": "Slide 1",
                    "objects": [{
                        "id": "shape1",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" },
                        "frame": { "x": 20.0, "y": 20.0, "w": 100.0, "h": 60.0 }
                    }]
                }]
            }]
        })
        .to_string(),
    )
    .expect("valid course");
    Session::new(course)
}

fn chart_kind_of<'a>(s: &'a Session, id: &str) -> &'a ObjectKind {
    let (obj, _) = s.course.scenes[0].slides[0]
        .object(id)
        .expect("chart present");
    &obj.kind
}

fn assert_hostile_params_rejected(s: &mut Session, cid: &str, pie_id: &str) {
    assert!(
        s.execute(
            "chart.set_data",
            &json!({ "slide": "s1", "object": "shape1", "categories": ["A"], "series": [{"name": "S", "values": [1]}] })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "chart.set_options",
            &json!({ "slide": "s1", "object": cid, "min": 50.0, "max": 10.0 })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "chart.set_options",
            &json!({ "slide": "s1", "object": cid, "prefix": "123456789" })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "chart.set_options",
            &json!({ "slide": "s1", "object": cid, "text_size": 0.0 })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "chart.set_series_color",
            &json!({ "slide": "s1", "object": cid, "series": 9, "color": "#112233" })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "chart.set_series_color",
            &json!({ "slide": "s1", "object": pie_id, "series": 0, "point": 99, "color": "#112233" })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "chart.insert",
            &json!({ "slide": "s1", "categories": [], "series": [] })
        )
        .is_err()
    );
}

fn check_insert_and_undo(s: &mut Session) -> String {
    let res = s
        .execute("chart.insert", &json!({ "slide": "s1" }))
        .expect("insert column chart");
    let cid = res["id"].as_str().expect("id").to_owned();
    assert_eq!(cid, "chart1");
    let theme = s.course.theme.clone();
    let ObjectKind::Chart {
        chart_kind,
        categories,
        series,
        ..
    } = chart_kind_of(s, &cid)
    else {
        panic!("expected chart");
    };
    assert_eq!(*chart_kind, ChartKind::Column);
    assert_eq!(categories, &["Q1", "Q2", "Q3", "Q4"]);
    assert_eq!(series.len(), 2);
    assert_eq!(series[0].color, chart_default_series_color(&theme, 0));
    assert_eq!(series[1].color, chart_default_series_color(&theme, 1));

    s.execute("edit.undo", &json!({})).expect("undo insert");
    assert!(s.course.scenes[0].slides[0].object(&cid).is_none());
    s.execute("edit.redo", &json!({})).expect("redo insert");
    assert!(s.course.scenes[0].slides[0].object(&cid).is_some());
    cid
}

fn check_pie_data_and_colors(s: &mut Session, cid: &str) -> String {
    let theme = s.course.theme.clone();
    let pie_res = s
        .execute(
            "chart.insert",
            &json!({ "slide": "s1", "chart_kind": "pie" }),
        )
        .expect("insert pie");
    let pie_id = pie_res["id"].as_str().expect("pie id").to_owned();
    let ObjectKind::Chart { series, .. } = chart_kind_of(s, &pie_id) else {
        panic!("expected pie chart");
    };
    assert_eq!(series.len(), 1);
    assert_eq!(series[0].point_colors.len(), 4);
    assert_eq!(
        series[0].point_colors[0],
        theme.effective_slot(ThemeColorSlot::Accent)
    );

    s.execute(
        "chart.set_data",
        &json!({
            "slide": "s1",
            "object": pie_id,
            "categories": ["Alpha", "Beta", "Gamma"],
            "series": [{
                "name": "Mix",
                "values": [50.0, null, 25.0],
                "point_colors": ["#112233", "#445566", "#778899"]
            }]
        }),
    )
    .expect("set_data");
    let ObjectKind::Chart {
        categories, series, ..
    } = chart_kind_of(s, &pie_id)
    else {
        panic!("expected chart");
    };
    assert_eq!(categories, &["Alpha", "Beta", "Gamma"]);
    assert_eq!(series[0].values, vec![Some(50.0), None, Some(25.0)]);
    assert_eq!(series[0].point_colors[2], Color("#778899".into()));

    s.execute(
        "chart.set_series_color",
        &json!({ "slide": "s1", "object": cid, "series": 1, "color": "#AA3300" }),
    )
    .expect("set series color");
    s.execute(
        "chart.set_series_color",
        &json!({ "slide": "s1", "object": pie_id, "series": 0, "point": 1, "color": "#00AA33" }),
    )
    .expect("set slice color");
    let ObjectKind::Chart { series, .. } = chart_kind_of(s, &pie_id) else {
        panic!("expected chart");
    };
    assert_eq!(series[0].point_colors[1], Color("#00AA33".into()));
    pie_id
}

fn check_options_and_noop(s: &mut Session, cid: &str) {
    s.execute(
        "chart.set_options",
        &json!({
            "slide": "s1",
            "object": cid,
            "chart_kind": "bar_stacked",
            "title": "Sales",
            "legend": "right",
            "show_values": true,
            "patterns": true,
            "number_format": "percent",
            "prefix": "₹",
            "suffix": "",
            "min": 0.0,
            "max": 100.0,
            "text_size": 16.0,
            "text_color": "#111111",
            "background": "#FFFFFF"
        }),
    )
    .expect("set_options");
    let rev_before_noop = s.revision;
    s.execute(
        "chart.set_options",
        &json!({ "slide": "s1", "object": cid, "title": "Sales", "show_values": true }),
    )
    .expect("noop set_options");
    assert_eq!(
        s.revision, rev_before_noop,
        "no-op must not record an undo step"
    );
    let ObjectKind::Chart {
        chart_kind,
        title,
        legend,
        show_values,
        patterns,
        number_format,
        prefix,
        suffix,
        min,
        max,
        text_size,
        ..
    } = chart_kind_of(s, cid)
    else {
        panic!("expected chart");
    };
    assert_eq!(*chart_kind, ChartKind::BarStacked);
    assert_eq!(title.as_deref(), Some("Sales"));
    assert_eq!(*legend, ChartLegendPosition::Right);
    assert!(*show_values);
    assert!(*patterns);
    assert_eq!(*number_format, ChartNumberFormat::Percent);
    assert_eq!(prefix.as_deref(), Some("₹"));
    assert!(suffix.is_none());
    assert_eq!(*min, Some(0.0));
    assert_eq!(*max, Some(100.0));
    assert_eq!(*text_size, Some(16.0));
}

#[test]
fn m112_s5_chart_commands_insert_data_options_color_undo() {
    let mut s = empty_session();
    let cid = check_insert_and_undo(&mut s);
    let pie_id = check_pie_data_and_colors(&mut s, &cid);
    check_options_and_noop(&mut s, &cid);
    assert_hostile_params_rejected(&mut s, &cid, &pie_id);
}

#[test]
fn m112_f3_2_6_replace_skips_overlong_chart_affix() {
    let mut s = empty_session();
    let ins = s
        .execute("chart.insert", &json!({ "slide": "s1", "suffix": " kg" }))
        .expect("insert chart");
    let cid = ins["id"].as_str().expect("id").to_owned();
    s.execute(
        "object.add",
        &json!({
            "slide": "s1",
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 40.0 },
            "kind": { "type": "text", "text": "Weight: 5 kg" }
        }),
    )
    .expect("add text");
    let reply = s
        .execute(
            "course.replace",
            &json!({ "query": "kg", "replacement": "kilograms" }),
        )
        .expect("replace should skip overlong chart suffix and keep going");
    assert_eq!(reply["replaced"], 1);
    assert_eq!(reply["skipped_too_long"], 1);
    let ObjectKind::Chart { suffix, .. } = chart_kind_of(&s, &cid) else {
        panic!("expected chart");
    };
    assert_eq!(suffix.as_deref(), Some(" kg"));
    assert!(s.is_playable());
}

#[test]
fn m112_f3_2_6_variable_rename_skips_overlong_chart_label() {
    let mut s = empty_session();
    s.execute("variable.add", &json!({ "name": "x", "value": "hello" }))
        .expect("var");
    let long_title = format!("{} %x%", "T".repeat(250));
    let ins = s
        .execute(
            "chart.insert",
            &json!({ "slide": "s1", "title": long_title, "prefix": "%x%" }),
        )
        .expect("insert chart");
    let cid = ins["id"].as_str().expect("id").to_owned();
    let reply = s
        .execute(
            "variable.rename",
            &json!({ "name": "x", "new_name": "very_long_variable" }),
        )
        .expect("rename");
    assert_eq!(reply["skipped_too_long"], 1);
    let ObjectKind::Chart { title, prefix, .. } = chart_kind_of(&s, &cid) else {
        panic!("expected chart");
    };
    assert_eq!(prefix.as_deref(), Some("%x%"));
    assert!(title.as_deref().is_some_and(|t| t.ends_with("%x%")));
    assert!(s.is_playable());
}

#[test]
fn m112_f3_6_4_refuse_chart_insert_paste_and_set_on_master() {
    let mut s = empty_session();
    let m = s
        .execute("master.add", &json!({ "title": "Main Master" }))
        .expect("master.add");
    let mid = m["id"].as_str().expect("master id").to_owned();
    let err_ins = s
        .execute("chart.insert", &json!({ "slide": mid }))
        .expect_err("chart.insert on master must fail");
    assert!(
        err_ins
            .to_string()
            .contains("Charts can't be placed on a slide master."),
        "{err_ins}"
    );

    let ins = s
        .execute("chart.insert", &json!({ "slide": "s1" }))
        .expect("insert on slide");
    let cid = ins["id"].as_str().expect("id").to_owned();
    let obj = s.course.scenes[0].slides[0]
        .object(&cid)
        .expect("chart obj")
        .0
        .clone();
    let err_paste = s
        .execute("object.paste", &json!({ "slide": mid, "objects": [obj] }))
        .expect_err("object.paste chart onto master must fail");
    assert!(
        err_paste
            .to_string()
            .contains("Charts can't be placed on a slide master."),
        "{err_paste}"
    );

    let txt = s
        .execute(
            "object.add",
            &json!({
                "slide": mid,
                "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 40.0 },
                "kind": { "type": "text", "text": "Hi" }
            }),
        )
        .expect("add text on master");
    let tid = txt["id"].as_str().expect("tid").to_owned();
    let err_set = s
        .execute(
            "object.update",
            &json!({ "slide": mid, "object": tid, "kind": obj.kind }),
        )
        .expect_err("object.update kind=chart on master must fail");
    assert!(
        err_set
            .to_string()
            .contains("Charts can't be placed on a slide master."),
        "{err_set}"
    );
}
