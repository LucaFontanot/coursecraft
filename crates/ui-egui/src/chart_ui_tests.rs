//! Insert › Chart, Properties › Object › Chart and Chart Tools.

use crate::chart_data::parse_spreadsheet_paste_in;
use crate::dock::Panel;
use crate::panels::{self, Section};
use crate::ribbon::spec::{Action, ContextOp, UiAction};
use crate::test_harness::TestHarness;
use coursecraft_course::{ChartKind, ChartSeries, Course, ObjectKind};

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
    dispatch(&mut h, UiAction::ChartKind(ChartKind::Column));
    h
}

/// The chart's type, categories and series.
fn chart(h: &TestHarness) -> (ChartKind, Vec<String>, Vec<ChartSeries>) {
    let id = h.editor.selection.object.clone().expect("chart selected");
    let slide = h.editor.session.course.slide("s-intro").expect("slide");
    match &slide.object(&id).expect("object").0.kind {
        ObjectKind::Chart {
            chart_kind,
            categories,
            series,
            ..
        } => (*chart_kind, categories.clone(), series.clone()),
        other => panic!("expected a chart, got {other:?}"),
    }
}

/// Open the data window and put the focus into one of its fields.
fn open_grid(h: &mut TestHarness, field: egui::Id) {
    crate::chart_data::open_selected(&mut h.editor);
    frames(h, 2);
    h.ctx.memory_mut(|m| m.request_focus(field));
    h.idle_frame();
}

fn grid(h: &TestHarness) -> &crate::chart_data::ChartDataEditor {
    h.editor.ui.chart_data.as_ref().expect("the data window")
}

#[test]
fn insert_adds_a_playable_chart_and_shows_its_section() {
    let h = with_chart();
    let (kind, categories, series) = chart(&h);
    assert_eq!(kind, ChartKind::Column);
    assert!(!categories.is_empty() && !series.is_empty());
    assert!(h.editor.session.course.is_playable());
    assert!(
        !h.editor
            .ui
            .panels
            .sections
            .is_collapsed(Section::ObjectChart)
    );
}

#[test]
fn chart_tools_change_the_type_and_undo_brings_it_back() {
    let mut h = with_chart();
    let tabs = crate::ribbon::contextual::visible_tabs(&h.editor);
    assert!(tabs.iter().any(|tab| tab.tab.id == "chart_design"));
    dispatch(
        &mut h,
        UiAction::Context(ContextOp::ChartType(ChartKind::Pie)),
    );
    assert_eq!(chart(&h).0, ChartKind::Pie);
    h.editor.session.undo().expect("undo");
    assert_eq!(chart(&h).0, ChartKind::Column);
}

#[test]
fn the_section_draws_its_rows_and_opens_the_data_window() {
    let mut h = with_chart();
    panels::open_at(&mut h.editor, Panel::Properties, Some(Section::ObjectChart));
    h.collapse_sections_except(&[Section::ObjectChart]);
    for label in ["Chart type", "Legend", "Value labels", "Text size"] {
        assert!(h.scroll_right_panel_to(label).is_some(), "{label}");
    }
    h.scroll_right_panel_to("Chart type");
    let edit = h.find_text_last("Edit data…").expect("button");
    h.click_at(edit);
    frames(&mut h, 2);
    let before = chart(&h).1.len();
    let add = h.find_text_last("Add category").expect("button");
    h.click_at(add);
    frames(&mut h, 2);
    let apply = h.find_text_last("Apply").expect("button");
    h.click_at(apply);
    frames(&mut h, 2);
    let (_, categories, series) = chart(&h);
    assert_eq!(categories.len(), before + 1);
    assert_eq!(series[0].values[before], None, "a new row has no numbers");
}

#[test]
fn cells_pasted_into_a_field_fill_the_grid_from_there() {
    let mut h = with_chart();
    open_grid(&mut h, egui::Id::unique(("chart_cat_name", 0_usize)));
    let before = grid(&h).clone();
    h.paste_text("North\t10\nSouth\t20\n");
    frames(&mut h, 2);
    let now = grid(&h);
    assert_eq!(now.categories[..2], ["North", "South"]);
    assert_eq!(now.categories[2..], before.categories[2..]);
    assert_eq!(now.series[0].cells[..2], ["10", "20"]);
    assert_eq!(now.series[0].cells[2..], before.series[0].cells[2..]);
    assert_eq!(
        now.series[1..],
        before.series[1..],
        "the next columns stay as they were"
    );
}

#[test]
fn a_block_grows_the_grid_and_says_what_it_left_out() {
    let mut h = with_chart();
    open_grid(&mut h, egui::Id::unique(("chart_cell", 0_usize, 0_usize)));
    let (rows, columns) = (grid(&h).categories.len(), grid(&h).series.len());
    let line = vec!["7"; columns + 1].join("\t");
    h.paste_text(&vec![line.as_str(); rows + 2].join("\n"));
    frames(&mut h, 2);
    let now = grid(&h);
    assert_eq!(now.categories.len(), rows + 2);
    assert_eq!(now.series.len(), columns + 1);
    assert_eq!(now.series[columns].cells[rows + 1], "7");
    assert_eq!(now.status_note, None);

    h.paste_text(&vec!["1"; 120].join("\n"));
    frames(&mut h, 2);
    let now = grid(&h);
    assert_eq!(
        now.categories.len(),
        coursecraft_course::CHART_MAX_CATEGORIES
    );
    assert!(now.status_note.is_some());
    assert!(now.can_apply());
}

#[test]
fn a_pasted_cell_that_is_no_number_stays_and_is_marked() {
    let mut h = with_chart();
    open_grid(&mut h, egui::Id::unique(("chart_cell", 0_usize, 0_usize)));
    h.paste_text("12\nmany\n\n4");
    frames(&mut h, 2);
    let now = grid(&h);
    assert_eq!(now.series[0].cells[..4], ["12", "many", "", "4"]);
    assert_eq!(now.invalid_cell_count(), 1);
    assert!(!now.can_apply());
}

#[test]
fn one_column_and_years_on_top_are_read_as_people_mean_them() {
    let read = parse_spreadsheet_paste_in;
    let one = read("12\n14\n9\n", false);
    assert_eq!(one.columns, [["12", "14", "9"]]);
    assert!(!one.has_header);
    assert!(one.categories.iter().all(|name| !name.is_empty()));

    let named = read("Sales\n12,5\n13,7\n", true);
    assert_eq!(named.series_names, ["Sales"]);
    assert_eq!(named.columns, [["12.5", "13.7"]]);
    // With a decimal point the comma separates the cells.
    assert_eq!(read("1,10\n2,20\n", false).categories, ["1", "2"]);
    // A thousands dot is no decimal point where numbers have a decimal comma.
    assert_eq!(read("A\t1.234\nB\t5\n", true).columns, [["1234", "5"]]);
    assert_eq!(read("A\t1.5\nB\t5\n", true).columns, [["1.5", "5"]]);

    for (text, names) in [
        ("\t2025\nNorth\t1\nSouth\t2\n", vec!["2025"]),
        ("Region\t2024\t2025\nNorth\t1\t2\n", vec!["2024", "2025"]),
    ] {
        let parsed = read(text, false);
        assert!(parsed.has_header, "{text:?}");
        assert_eq!(parsed.series_names, names);
        assert_eq!(parsed.categories[0], "North");
    }
    assert!(!read("North\t12\t25\nSouth\t1\t2\n", false).has_header);
}

#[test]
fn a_chart_shown_in_another_language_opens_its_translations() {
    let mut h = with_chart();
    let id = h.editor.selection.object.clone().expect("chart");
    h.editor
        .run("language.add", serde_json::json!({ "language": "it" }))
        .expect("adds");
    let prefix = format!("slide/s-intro/object/{id}/");
    let category = format!("{prefix}categories/0");
    let main = chart(&h).1;
    h.editor
        .run(
            "language.set_text",
            serde_json::json!({ "language": "it", "id": category, "text": "Primo" }),
        )
        .expect("translates");
    h.editor.show_canvas_language(Some("it"));
    frames(&mut h, 2);

    let shown = h.editor.shown_course();
    let (object, _) = shown
        .slide("s-intro")
        .and_then(|slide| slide.object(&id))
        .expect("the chart");
    assert!(
        matches!(&object.kind, ObjectKind::Chart { categories, .. } if categories[0] == "Primo")
    );
    drop(shown);
    assert_eq!(chart(&h).1, main, "the main texts stay");

    assert!(crate::languages::translate_in_place(
        &mut h.editor,
        &id,
        None
    ));
    frames(&mut h, 2);
    assert!(h.find_text("Primo").is_some(), "its field is open");
    assert!(h.editor.ui.chart_data.is_none());

    h.editor
        .open_translations_at(crate::languages::TranslationsCategory::Texts, Some("it"));
    frames(&mut h, 2);
    let listed = coursecraft_format::languages::language_texts(&h.editor.session.course, "it")
        .expect("the language");
    assert!(listed.iter().any(|text| text.id == category));
    let place = crate::translate_ai::unit_location(&h.editor.session.course, &category);
    assert!(place.ends_with("Category 1"), "{place}");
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

#[test]
fn a_new_chart_names_its_series_in_the_language_of_the_interface() {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    crate::i18n::set_current(crate::i18n::Lang::PSEUDO);
    h.editor.selection = crate::Selection::new("s-intro");
    crate::toolbar::insert_chart(&mut h.editor, ChartKind::Column);
    let expected = crate::i18n::translate_with("Series {n}", &[("n", "1")]);
    let (_, _, series) = chart(&h);
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert_ne!(expected, "Series 1", "the text is translated");
    assert_eq!(series[0].name, expected);
    assert_eq!(series.len(), 2);
}

#[test]
fn a_title_being_typed_is_stored_when_the_editor_moves_on() {
    let mut h = with_chart();
    panels::open_at(&mut h.editor, Panel::Properties, Some(Section::ObjectChart));
    h.collapse_sections_except(&[Section::ObjectChart]);
    let field = h
        .scroll_right_panel_to("No title")
        .expect("the title field");
    h.click_at(field);
    h.type_text("Sales");
    let undo = h.editor.session.undo_len();
    h.editor.flush_pending_edits();
    assert_eq!(h.editor.session.undo_len(), undo + 1);
    let id = h.editor.selection.object.clone().expect("chart");
    let slide = h.editor.session.course.slide("s-intro").expect("slide");
    let ObjectKind::Chart { title, .. } = &slide.object(&id).expect("object").0.kind else {
        panic!("a chart");
    };
    assert_eq!(title.as_deref(), Some("Sales"));
}

#[test]
fn the_data_window_writes_and_reads_numbers_as_the_slides_do() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.language = Some("it".to_owned());
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    crate::toolbar::insert_chart(&mut h.editor, ChartKind::Column);
    let (slide, id) = {
        let selection = &h.editor.selection;
        (
            selection.slide.clone(),
            selection.object.clone().expect("chart"),
        )
    };
    h.editor.run(
        "chart.set_data",
        serde_json::json!({
            "slide": slide, "object": id, "categories": ["A", "B"],
            "series": [{ "name": "S", "values": [1.5, 1234.25] }]
        }),
    );
    crate::chart_data::open(&mut h.editor, &slide, &id);
    let mut state = h.editor.ui.chart_data.take().expect("window");
    assert_eq!(state.series[0].cells, ["1,5", "1234,25"]);
    assert!(state.can_apply());

    // Written by hand, and pasted in either way.
    state.series[0].cells[0] = "2,75".to_owned();
    state.series[0].cells[1] = "2.75".to_owned();
    let values = |state: &crate::chart_data::ChartDataEditor| {
        state.to_command_params().expect("valid")["series"][0]["values"].clone()
    };
    assert_eq!(values(&state), serde_json::json!([2.75, 2.75]));
    let theme = h.editor.session.course.theme.clone();
    state.paste_block(1, 1, "1.234,5\n7", true, &theme);
    assert_eq!(state.series[0].cells, ["1234,5", "7"]);
    assert_eq!(values(&state), serde_json::json!([1234.5, 7.0]));
    let parsed = crate::chart_data::parse_spreadsheet_paste_in("\tS\nA\t0,5\nB\tx\n", true);
    assert!(state.apply_paste(parsed, &theme));
    assert_eq!(state.series[0].cells, ["0,5", "x"]);
    assert!(state.cell_is_invalid(1, 0));
}

#[test]
fn a_series_colour_goes_back_to_automatic_in_properties() {
    let mut h = with_chart();
    let id = h.editor.selection.object.clone().expect("chart");
    let slide = h.editor.selection.slide.clone();
    h.editor.run(
        "chart.set_series_color",
        serde_json::json!({ "slide": slide, "object": id, "series": 0, "color": "#AA0000" }),
    );
    panels::open_at(&mut h.editor, Panel::Properties, Some(Section::ObjectChart));
    h.collapse_sections_except(&[Section::ObjectChart]);
    let press_auto = |h: &mut TestHarness| {
        let head = h.scroll_right_panel_to("Series colours").expect("colours");
        let at = h
            .find_texts("Auto")
            .into_iter()
            .filter(|at| at.y > head.y)
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .expect("the switch of the first series");
        h.click_at(at);
        frames(h, 2);
        chart(h).2[0].color.clone()
    };
    assert_eq!(press_auto(&mut h), None);
    // Off, the author keeps the colour on the slide.
    let shown = press_auto(&mut h).expect("a stored colour");
    assert_eq!(shown, h.editor.session.course.theme.accent);
    h.editor.session.undo().expect("undo");
    assert_eq!(chart(&h).2[0].color, None);
}

#[test]
fn value_labels_of_a_pie_keep_its_shares() {
    use coursecraft_course::ChartSliceLabels as Labels;
    let mut h = with_chart();
    let id = h.editor.selection.object.clone().expect("chart");
    let slide = h.editor.selection.slide.clone();
    h.editor.run(
        "chart.set_options",
        serde_json::json!({ "slide": slide, "object": id, "chart_kind": "pie" }),
    );
    let labels = |h: &TestHarness| {
        let course = &h.editor.session.course;
        match &course
            .slide(&slide)
            .and_then(|s| s.object(&id))
            .expect("chart")
            .0
            .kind
        {
            ObjectKind::Chart {
                slice_labels,
                show_values,
                ..
            } => Labels::of(*slice_labels, *show_values),
            _ => panic!("not a chart"),
        }
    };
    assert_eq!(labels(&h), Labels::Percent);
    for wanted in [Labels::ValuePercent, Labels::Percent] {
        dispatch(&mut h, UiAction::Context(ContextOp::ChartShowValues));
        assert_eq!(labels(&h), wanted);
    }
}

#[test]
fn the_data_window_and_the_paste_command_read_the_same() {
    for (text, language) in [
        ("\tA\tB\nNorth\t1.234\t0,5\nSouth\tn/a\t7", "it"),
        ("Year\tSales\n2024\t5\n2025\t6", "en"),
        ("4\t5\n9\t7\n1\t2", "en"),
        ("Sales, EU\n12,5\n13,7", "it"),
    ] {
        let mut h = with_chart();
        h.editor.session.course.language = Some(language.to_owned());
        let id = h.editor.selection.object.clone().expect("chart");
        let theme = h.editor.session.course.theme.clone();
        crate::chart_data::open(&mut h.editor, "s-intro", &id);
        let mut state = h.editor.ui.chart_data.take().expect("window");
        assert!(state.apply_paste(parse_spreadsheet_paste_in(text, language == "it"), &theme));
        let window = state.to_command_params().expect("valid");
        h.editor
            .run(
                "chart.paste",
                serde_json::json!({ "slide": "s-intro", "object": id, "text": text }),
            )
            .expect("pastes");
        let (_, _, series) = chart(&h);
        let stored: Vec<_> = series
            .iter()
            .map(|series| serde_json::json!(series.values))
            .collect();
        let shown: Vec<_> = window["series"]
            .as_array()
            .expect("series")
            .iter()
            .map(|series| series["values"].clone())
            .collect();
        assert_eq!(stored, shown, "{text:?}");
    }
}

#[test]
fn a_slice_given_back_to_the_theme_stays_so_after_the_open_data_window_applies() {
    let mut h = with_chart();
    let id = h.editor.selection.object.clone().expect("chart");
    let slide = h.editor.selection.slide.clone();
    let at = |more: serde_json::Value| {
        let mut params = serde_json::json!({ "slide": slide, "object": id });
        for (key, value) in more.as_object().expect("params") {
            params[key] = value.clone();
        }
        params
    };
    let all_automatic = at(serde_json::json!({ "series": 0, "color": "auto" }));
    let slice = |color: &str| at(serde_json::json!({ "series": 0, "point": 1, "color": color }));
    h.editor.run(
        "chart.set_options",
        at(serde_json::json!({ "chart_kind": "pie" })),
    );
    h.editor.run("chart.set_series_color", all_automatic);
    h.editor.run("chart.set_series_color", slice("#AA0000"));
    crate::chart_data::open(&mut h.editor, &slide, &id);
    frames(&mut h, 2);
    grid(&h);
    // Something typed keeps the window from being read anew.
    let state = h.editor.ui.chart_data.as_mut().expect("window");
    state.dirty = true;
    h.editor.run("chart.set_series_color", slice("auto"));
    frames(&mut h, 2);
    let params = grid(&h).to_command_params().expect("valid");
    assert_eq!(params["series"][0]["point_colors"], serde_json::json!([]));
    h.editor.run("chart.set_data", params);
    assert!(chart(&h).2[0].point_colors.is_empty());
}

/// A chart with two fully identical categories and series, each with its own
/// French name, and the data window open on it.
fn twin_grid() -> TestHarness {
    let mut h = with_chart();
    let id = h.editor.selection.object.clone().expect("chart");
    let series = serde_json::json!({ "name": "n", "values": [1, 1] });
    h.editor.run(
        "chart.set_data",
        serde_json::json!({ "slide": "s-intro", "object": id,
            "categories": ["a", "a"], "series": [series.clone(), series] }),
    );
    h.editor
        .run("language.add", serde_json::json!({ "language": "fr" }));
    for (part, text) in [
        ("categories/0", "A"),
        ("categories/1", "B"),
        ("series/0/name", "one"),
        ("series/1/name", "two"),
    ] {
        h.editor.run(
            "language.set_text",
            serde_json::json!({ "language": "fr", "text": text,
                "id": format!("slide/s-intro/object/{id}/{part}") }),
        );
    }
    assert_eq!(chart_french(&h), ["A", "B", "one", "two"]);
    crate::chart_data::open(&mut h.editor, "s-intro", &id);
    frames(&mut h, 2);
    h
}

/// The French of the two categories and series, `-` where there is none.
fn chart_french(h: &TestHarness) -> [String; 4] {
    let id = h.editor.selection.object.clone().expect("chart");
    let texts = &h.editor.session.course.languages[0].texts;
    [
        "categories/0",
        "categories/1",
        "series/0/name",
        "series/1/name",
    ]
    .map(|part| {
        texts
            .get(&format!("slide/s-intro/object/{id}/{part}"))
            .map_or_else(|| "-".to_owned(), |text| text.text.clone())
    })
}

fn edit_grid(h: &mut TestHarness, edit: impl FnOnce(&mut crate::chart_data::ChartDataEditor)) {
    edit(h.editor.ui.chart_data.as_mut().expect("the data window"));
    frames(h, 2);
}

fn apply_grid(h: &mut TestHarness) {
    let apply = h.find_text_last("Apply").expect("Apply");
    h.click_at(apply);
    frames(h, 2);
    assert!(h.editor.ui.chart_data.is_none(), "the window closes");
}

#[test]
fn moving_an_identical_row_in_the_data_window_takes_its_translation() {
    let mut h = twin_grid();
    let undo = h.editor.session.undo_len();
    let theme = h.editor.session.course.theme.clone();
    edit_grid(&mut h, |grid| {
        assert!(grid.move_category_with_theme(0, 1, &theme));
    });
    apply_grid(&mut h);
    assert_eq!(chart_french(&h), ["B", "A", "one", "two"]);
    assert_eq!(h.editor.session.undo_len(), undo + 1);
    h.editor.session.undo().expect("undo");
    assert_eq!(chart_french(&h), ["A", "B", "one", "two"]);
}

#[test]
fn moving_an_identical_series_in_the_data_window_takes_its_translation() {
    let mut h = twin_grid();
    edit_grid(&mut h, |grid| assert!(grid.move_series(1, -1)));
    apply_grid(&mut h);
    assert_eq!(chart_french(&h), ["A", "B", "two", "one"]);
}

#[test]
fn deleting_and_adding_in_the_data_window_keeps_each_translation_with_its_item() {
    let mut h = twin_grid();
    let theme = h.editor.session.course.theme.clone();
    edit_grid(&mut h, |grid| {
        assert!(grid.delete_category_with_theme(0, &theme));
        assert!(grid.add_category(&theme));
        assert!(grid.delete_series(0));
        assert!(grid.add_series(&theme));
    });
    apply_grid(&mut h);
    assert_eq!(chart_french(&h), ["B", "-", "two", "-"]);
}

#[test]
fn a_move_there_and_back_in_the_data_window_is_no_undo_step() {
    let mut h = twin_grid();
    let undo = h.editor.session.undo_len();
    edit_grid(&mut h, |grid| {
        assert!(grid.move_series(0, 1));
        assert!(grid.move_series(1, -1));
    });
    apply_grid(&mut h);
    assert_eq!(h.editor.session.undo_len(), undo);
}

#[test]
fn a_replaced_grid_is_still_matched_by_its_names_and_numbers() {
    let mut h = twin_grid();
    let theme = h.editor.session.course.theme.clone();
    edit_grid(&mut h, |grid| {
        assert!(grid.move_category_with_theme(0, 1, &theme));
        let parsed = parse_spreadsheet_paste_in("\tn\tn\na\t1\t1\na\t1\t1\n", false);
        assert!(grid.apply_paste(parsed, &theme));
        assert!(grid.move_category_with_theme(0, 1, &theme));
    });
    let params = grid(&h).to_command_params().expect("valid");
    assert!(params.get("categories_from").is_none(), "{params}");
    assert!(params.get("series_from").is_none(), "{params}");
    apply_grid(&mut h);
    assert_eq!(chart_french(&h), ["A", "B", "one", "two"]);
}

#[test]
fn a_block_pasted_over_every_name_drops_where_the_rows_were() {
    let mut h = twin_grid();
    let theme = h.editor.session.course.theme.clone();
    edit_grid(&mut h, |grid| grid.paste_block(1, 0, "x\ny", false, &theme));
    let params = grid(&h).to_command_params().expect("valid");
    assert!(params.get("categories_from").is_none(), "{params}");
    assert_eq!(params["series_from"], serde_json::json!([0, 1]));
    // Numbers alone, or one name, leave every row where it was.
    let mut h = twin_grid();
    edit_grid(&mut h, |grid| {
        grid.paste_block(1, 1, "5\n6", false, &theme);
        grid.paste_block(2, 0, "z", false, &theme);
    });
    let params = grid(&h).to_command_params().expect("valid");
    assert_eq!(params["categories_from"], serde_json::json!([0, 1]));
}

#[test]
fn rows_changed_elsewhere_under_an_edited_grid_still_apply() {
    let mut h = twin_grid();
    let id = h.editor.selection.object.clone().expect("chart");
    edit_grid(&mut h, |grid| {
        assert!(grid.move_series(0, 1));
        grid.categories[0] = "typed".to_owned();
    });
    h.editor.run(
        "chart.set_data",
        serde_json::json!({ "slide": "s-intro", "object": id,
            "categories": ["a"], "series": [{ "name": "n", "values": [1] }] }),
    );
    frames(&mut h, 2);
    let params = grid(&h).to_command_params().expect("valid");
    assert!(params.get("categories_from").is_none(), "{params}");
    assert!(params.get("series_from").is_none(), "{params}");
    apply_grid(&mut h);
}

/// A chart of two series and two categories with colours of their own, and the
/// data window open on it.
fn colored_grid() -> TestHarness {
    let mut h = with_chart();
    recolor(
        &mut h,
        ["#ff0000", "#0000ff"],
        [["#00ff00", ""], ["", "#ffff00"]],
    );
    let id = h.editor.selection.object.clone().expect("chart");
    crate::chart_data::open(&mut h.editor, "s-intro", &id);
    frames(&mut h, 2);
    h
}

/// Give series `one` and `two` these colours, leaving names and numbers alone.
/// An empty text is an automatic point colour.
fn recolor(h: &mut TestHarness, colors: [&str; 2], points: [[&str; 2]; 2]) {
    let id = h.editor.selection.object.clone().expect("chart");
    let point = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let series: Vec<_> = ["one", "two"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            serde_json::json!({ "name": name, "values": [i + 1, i + 3], "color": colors[i],
                "point_colors": points[i].map(point) })
        })
        .collect();
    h.editor.run(
        "chart.set_data",
        serde_json::json!({ "slide": "s-intro", "object": id,
            "categories": ["a", "b"], "series": series }),
    );
}

/// Each series of the chart: its name, colour and point colours (empty: automatic).
fn colors(h: &TestHarness) -> Vec<(String, String, Vec<String>)> {
    let text = |color: &Option<coursecraft_course::Color>| {
        color.as_ref().map_or_else(String::new, |c| c.0.clone())
    };
    chart(h)
        .2
        .iter()
        .map(|s| {
            (
                s.name.clone(),
                text(&s.color),
                s.point_colors.iter().map(text).collect(),
            )
        })
        .collect()
}

fn series_colors(name: &str, color: &str, points: &[&str]) -> (String, String, Vec<String>) {
    let points = points.iter().map(|p| (*p).to_owned()).collect();
    (name.to_owned(), color.to_owned(), points)
}

/// A change to the course that leaves the chart alone.
fn change_something_else(h: &mut TestHarness) {
    h.editor
        .run("language.add", serde_json::json!({ "language": "fr" }));
    frames(h, 2);
}

fn move_a_row_and_a_series(h: &mut TestHarness) {
    let theme = h.editor.session.course.theme.clone();
    edit_grid(h, |grid| {
        assert!(grid.move_category_with_theme(0, 1, &theme));
        assert!(grid.move_series(1, -1));
    });
}

#[test]
fn moved_items_keep_their_colors_when_the_course_changes_under_the_data_window() {
    let mut h = colored_grid();
    move_a_row_and_a_series(&mut h);
    change_something_else(&mut h);
    apply_grid(&mut h);
    assert_eq!(
        colors(&h),
        [
            series_colors("two", "#0000ff", &["#ffff00", ""]),
            series_colors("one", "#ff0000", &["", "#00ff00"]),
        ]
    );
}

#[test]
fn a_color_changed_elsewhere_reaches_the_moved_series_and_row() {
    let mut h = colored_grid();
    move_a_row_and_a_series(&mut h);
    recolor(
        &mut h,
        ["#111111", "#0000ff"],
        [["#222222", ""], ["", "#ffff00"]],
    );
    frames(&mut h, 2);
    apply_grid(&mut h);
    assert_eq!(
        colors(&h),
        [
            series_colors("two", "#0000ff", &["#ffff00", ""]),
            series_colors("one", "#111111", &["", "#222222"]),
        ]
    );
}

#[test]
fn an_added_row_and_series_keep_what_the_data_window_gave_them() {
    let mut h = colored_grid();
    let theme = h.editor.session.course.theme.clone();
    edit_grid(&mut h, |grid| {
        assert!(grid.delete_series(0));
        assert!(grid.add_series(&theme));
        assert!(grid.delete_category_with_theme(0, &theme));
        assert!(grid.add_category(&theme));
    });
    change_something_else(&mut h);
    apply_grid(&mut h);
    let now = colors(&h);
    assert_eq!(now[0], series_colors("two", "#0000ff", &["#ffff00", ""]));
    assert_eq!((now[1].1.as_str(), now[1].2.len()), ("", 0), "{now:?}");
}

#[test]
fn a_slice_added_to_a_pie_stays_as_given_when_the_course_changes_under_the_data_window() {
    let mut h = with_chart();
    dispatch(
        &mut h,
        UiAction::Context(ContextOp::ChartType(ChartKind::Pie)),
    );
    let id = h.editor.selection.object.clone().expect("chart");
    h.editor.run(
        "chart.set_data",
        serde_json::json!({ "slide": "s-intro", "object": id, "categories": ["a", "b"],
            "series": [{ "name": "one", "values": [1, 2], "color": "#ff0000" }] }),
    );
    crate::chart_data::open(&mut h.editor, "s-intro", &id);
    frames(&mut h, 2);
    let theme = h.editor.session.course.theme.clone();
    edit_grid(&mut h, |grid| {
        assert!(grid.add_category(&theme));
        assert!(grid.move_category_with_theme(2, -1, &theme));
        assert!(grid.move_category_with_theme(1, -1, &theme));
    });
    let given = grid(&h).series[0].point_colors.clone();
    change_something_else(&mut h);
    assert_eq!(grid(&h).series[0].point_colors, given);
}
