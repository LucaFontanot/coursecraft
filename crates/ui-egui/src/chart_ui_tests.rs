//! Insert › Chart, Properties › Object › Chart and Chart Tools.

use crate::dock::Panel;
use crate::panels::{self, Section};
use crate::ribbon::spec::{Action, ContextOp, UiAction};
use crate::test_harness::TestHarness;
use coursecraft_course::{Chart, ChartType, Course, ObjectKind};

const HELLO_COURSE: &str = include_str!("../../../examples/hello-course/course.json");

fn frames(h: &mut TestHarness, n: usize) {
    for _ in 0..n {
        h.idle_frame();
    }
}

fn dispatch(h: &mut TestHarness, action: UiAction) {
    let mut requests = Vec::new();
    crate::ribbon::dispatch_action(&mut h.editor, Action::Ui(action), &h.ctx, &mut requests);
    frames(h, 4);
}

/// A harness with a column chart just inserted from the ribbon.
fn with_chart() -> TestHarness {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    h.editor.ui.dock.enabled = true;
    h.editor.ui.ribbon.visible = true;
    frames(&mut h, 3);
    h.inspectors_take_the_right_column();
    h.editor.selection = crate::Selection::new("s-intro");
    dispatch(&mut h, UiAction::Chart(ChartType::Column));
    h
}

fn chart(h: &TestHarness) -> Chart {
    let id = h.editor.selection.object.clone().expect("chart selected");
    let slide = h.editor.session.course.slide("s-intro").expect("slide");
    match &slide.object(&id).expect("object").0.kind {
        ObjectKind::Chart { chart } => chart.clone(),
        other => panic!("expected a chart, got {other:?}"),
    }
}

#[test]
fn insert_adds_a_playable_chart_and_shows_its_data() {
    let h = with_chart();
    let chart = chart(&h);
    assert_eq!(chart.chart, ChartType::Column);
    assert_eq!((chart.categories.len(), chart.series.len()), (4, 2));
    assert!(chart.series.iter().all(|series| series.color.is_none()));
    assert!(h.editor.session.course.is_playable());
    assert!(
        !h.editor
            .ui
            .panels
            .sections
            .is_collapsed(Section::ObjectChart)
    );
    assert_eq!(h.editor.ui.properties.chart.cells.len(), 5);
}

#[test]
fn chart_tools_change_the_type_and_undo_brings_it_back() {
    let mut h = with_chart();
    let tabs = crate::ribbon::contextual::visible_tabs(&h.editor);
    assert!(tabs.iter().any(|tab| tab.tab.id == "chart_design"));
    let pie = ContextOp::ChartType(ChartType::Pie);
    dispatch(&mut h, UiAction::Context(pie));
    assert_eq!(chart(&h).chart, ChartType::Pie);
    assert!(crate::ribbon::contextual::selected(&h.editor, pie));
    h.editor.session.undo().expect("undo");
    assert_eq!(chart(&h).chart, ChartType::Column);
}

#[test]
fn the_section_draws_its_rows_and_adds_a_category() {
    let mut h = with_chart();
    panels::open_at(&mut h.editor, Panel::Properties, Some(Section::ObjectChart));
    h.collapse_sections_except(&[Section::ObjectChart]);
    for label in ["Type", "Legend", "Labels", "Text colour", "Add series"] {
        assert!(h.scroll_right_panel_to(label).is_some(), "{label}");
    }
    let add = h.scroll_right_panel_to("Add category").expect("button");
    h.click_at(add);
    frames(&mut h, 2);
    let now = chart(&h);
    assert_eq!(now.categories.len(), 5);
    assert_eq!(now.categories[4], "Category 5");
    assert_eq!(now.series[0].values.get(4).copied().flatten(), None);
}

#[test]
fn cells_pasted_into_a_field_fill_the_grid_from_there() {
    let mut h = with_chart();
    h.collapse_sections_except(&[Section::ObjectChart]);
    let first = h.scroll_right_panel_to("Category 1").expect("first name");
    h.click_at(first);
    h.idle_frame();
    h.paste_text("North\t10\nSouth\t20\n");
    frames(&mut h, 2);
    let now = chart(&h);
    assert_eq!(now.categories[..3], ["North", "South", "Category 3"]);
    assert_eq!(
        now.series[0].values[..3],
        [Some(10.0), Some(20.0), Some(3.5)]
    );
    assert_eq!(now.series[1].values[0], Some(2.5), "the next column stays");
}

#[test]
fn a_whole_table_pasted_into_the_corner_replaces_the_data() {
    let mut h = with_chart();
    h.collapse_sections_except(&[Section::ObjectChart]);
    let corner = h.scroll_right_panel_to("Paste cells").expect("corner");
    h.click_at(corner);
    h.idle_frame();
    h.paste_text("\t2025\nNorth\t1\nSouth\t2\n");
    frames(&mut h, 2);
    let now = chart(&h);
    assert_eq!(now.categories, ["North", "South"]);
    assert_eq!(now.series.len(), 1);
    assert_eq!(now.series[0].name, "2025");
}

#[test]
fn the_canvas_and_the_chart_data_follow_the_language_of_the_slides() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.language = Some("en".to_owned());
    course.shown = Some(coursecraft_course::ShownLanguage {
        tag: "it".to_owned(),
        slides: "it".to_owned(),
        captions: "it".to_owned(),
    });
    assert!(crate::properties::decimal_comma(&course));
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    frames(&mut h, 2);
    assert_eq!(
        coursecraft_render::text_language(&h.ctx).as_deref(),
        Some("it")
    );
}
