//! M112 step s7 tests: chart authoring UI (Insert › Chart, Chart Tools,
//! Properties › Chart, Chart Data Grid, double-click, RTL, review PNGs).

use crate::chart_data::{ChartDataEditor, InvalidNumber, parse_cell, parse_spreadsheet_paste};
use crate::ribbon::spec::{Context, ContextOp};
use crate::test_harness::TestHarness;
use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_SERIES, ChartKind, ChartLegendPosition, ChartNumberFormat,
    Color, Course, ObjectKind, Theme,
};

fn base_course() -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "m112-s7-test",
        "title": "Chart UI Test",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "sl1",
                "title": "Quarterly Report",
                "duration_ms": 5000,
                "objects": []
            }]
        }]
    });
    Course::from_json(&json.to_string()).expect("valid base course")
}

fn harness_with_chart(chart_kind: ChartKind) -> (TestHarness, String) {
    let mut h = TestHarness::new_with_size(base_course(), (1440.0, 900.0));
    h.editor.ui.ribbon.visible = true;
    h.editor.ui.show_welcome = false;
    h.editor.ui.has_loaded_course = true;
    h.editor.selection = crate::Selection::new("sl1");
    crate::toolbar::insert_chart(&mut h.editor, chart_kind);
    let id = h
        .editor
        .selection
        .object
        .clone()
        .expect("chart should be selected after insert");
    h.idle_frame();
    (h, id)
}

#[test]
fn m112_s7_insert_chart_and_activate_chart_tools_context() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    let slide = h.editor.session.course.slide("sl1").expect("slide");
    let (obj, _) = slide.object(&chart_id).expect("chart object");
    assert!(matches!(
        obj.kind,
        ObjectKind::Chart {
            chart_kind: ChartKind::Column,
            ..
        }
    ));

    let tabs = crate::ribbon::contextual::visible_tabs(&h.editor);
    assert!(
        tabs.iter().any(|t| t.context == Context::Chart),
        "expected Chart Tools contextual tab to appear when chart is selected"
    );
    assert!(crate::ribbon::contextual::available(&h.editor, ContextOp::ChartEditData).is_ok());
    assert!(crate::ribbon::contextual::available(&h.editor, ContextOp::ChartShowValues).is_ok());
    assert!(crate::ribbon::contextual::available(&h.editor, ContextOp::ChartPatterns).is_ok());

    // Ensure Currency format does not appear in Chart Tools menu spec.
    let chart_tab = crate::ribbon::spec::CONTEXT_TABS
        .iter()
        .find(|t| t.context == Context::Chart)
        .expect("chart tab");
    let format_item = chart_tab
        .tab
        .groups
        .iter()
        .flat_map(|g| g.items)
        .find(|i| i.id == "chart_design.number_format")
        .expect("number_format item");
    if let crate::ribbon::spec::Menu::Items(entries) = format_item.menu {
        assert_eq!(entries.len(), 4);
        assert!(entries.iter().all(|e| e.label != "Currency"));
    } else {
        panic!("chart_design.number_format should have Menu::Items");
    }

    // Toggling Value Labels and Patterns via Chart Tools mutates the model.
    crate::ribbon::contextual::run(&mut h.editor, ContextOp::ChartShowValues, &mut Vec::new());
    crate::ribbon::contextual::run(&mut h.editor, ContextOp::ChartPatterns, &mut Vec::new());
    assert!(crate::ribbon::contextual::selected(
        &h.editor,
        ContextOp::ChartShowValues
    ));
    assert!(crate::ribbon::contextual::selected(
        &h.editor,
        ContextOp::ChartPatterns
    ));
}

#[test]
fn m112_s7_chart_data_grid_paste_tsv_csv_with_gaps_and_caps() {
    // TSV with header, blank, "-", "N/A", "#N/A" gaps, negative & decimal values.
    let tsv = "\tNorth\tSouth\r\nQ1\t1,240.5\t\r\nQ2\t-35\t#N/A\r\nQ3\tN/A\t-\r\n";
    let parsed = parse_spreadsheet_paste(tsv);
    assert!(parsed.has_header);
    assert_eq!(parsed.series_names, vec!["North", "South"]);
    assert_eq!(parsed.categories, vec!["Q1", "Q2", "Q3"]);
    assert_eq!(parsed.columns[0], vec!["1,240.5", "-35", ""]);
    assert_eq!(parsed.columns[1], vec!["", "", ""]);
    assert!(!parsed.truncated_rows);
    assert!(!parsed.truncated_cols);
    assert_eq!(parse_cell(&parsed.columns[0][0]), Ok(Some(1240.5)));
    assert_eq!(parse_cell(&parsed.columns[0][1]), Ok(Some(-35.0)));
    assert_eq!(parse_cell(&parsed.columns[0][2]), Ok(None));
    assert_eq!(parse_cell("abc"), Err(InvalidNumber));
    assert_eq!(parse_cell("NaN"), Err(InvalidNumber));
    assert_eq!(parse_cell("inf"), Err(InvalidNumber));

    // CSV with quoted fields containing commas and escaped quotes.
    let csv = "\"Region\",\"FY \"\"26\"\"\",\"Target\"\n\"East, Coastal\",42,50\n\"West\",,60\n";
    let parsed_csv = parse_spreadsheet_paste(csv);
    assert!(parsed_csv.has_header);
    assert_eq!(parsed_csv.series_names, vec!["FY \"26\"", "Target"]);
    assert_eq!(parsed_csv.categories, vec!["East, Coastal", "West"]);
    assert_eq!(parsed_csv.columns[0], vec!["42", ""]);
    assert_eq!(parsed_csv.columns[1], vec!["50", "60"]);

    // Truncation at CHART_MAX_CATEGORIES (100) x CHART_MAX_SERIES (12).
    let capped = parse_spreadsheet_paste(&oversized_tsv(110, 16));
    assert!(capped.truncated_rows);
    assert!(capped.truncated_cols);
    assert_eq!(capped.categories.len(), CHART_MAX_CATEGORIES);
    assert_eq!(capped.series_names.len(), CHART_MAX_SERIES);
}

fn oversized_tsv(rows: usize, cols: usize) -> String {
    let mut big = String::from("Cat");
    for s in 0..cols {
        big.push('\t');
        big.push_str(&format!("S{s}"));
    }
    big.push('\n');
    for r in 0..rows {
        big.push_str(&format!("R{r}"));
        for s in 0..cols {
            big.push('\t');
            big.push_str(&format!("{}", r + s));
        }
        big.push('\n');
    }
    big
}

#[test]
fn m112_s7_chart_data_grid_add_delete_reorder_apply_one_undo() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Pie);
    let theme = Theme::default();
    // The author's own colours; a new pie has none.
    for point in 0..4 {
        let params = serde_json::json!({
            "slide": "sl1", "object": chart_id, "series": 0, "point": point,
            "color": coursecraft_course::chart_default_series_color(&theme, point),
        });
        h.editor
            .run("chart.set_series_color", params)
            .expect("own colour");
    }
    crate::chart_data::open(&mut h.editor, "sl1", &chart_id);
    let mut state = h.editor.ui.chart_data.take().expect("chart data open");
    assert_eq!(state.categories.len(), 4);
    assert_eq!(state.series[0].point_colors.len(), 4);

    // Record slice colours for Q1 and Q2 so we verify they move together!
    let c0 = state.series[0].point_colors[0].clone();
    let c1 = state.series[0].point_colors[1].clone();

    assert!(state.move_category(0, 1));
    assert_eq!(state.categories[0], "Q2");
    assert_eq!(state.categories[1], "Q1");
    assert_eq!(state.series[0].point_colors[0], c1);
    assert_eq!(state.series[0].point_colors[1], c0);

    assert!(state.add_category(&theme));
    assert_eq!(state.categories.len(), 5);
    assert_eq!(state.series[0].point_colors.len(), 5);

    assert!(state.delete_category(4));
    assert_eq!(state.categories.len(), 4);
    assert_eq!(state.series[0].point_colors.len(), 4);

    // Invalid cell blocks Apply payload.
    state.series[0].cells[0] = "not-a-number".to_owned();
    assert!(!state.all_cells_valid());
    assert_eq!(state.invalid_cell_count(), 1);
    assert!(state.to_command_params().is_none());

    // Blank cell is valid and encodes None gap (never 0).
    state.series[0].cells[0] = "   ".to_owned();
    assert!(state.all_cells_valid());
    let params = state.to_command_params().expect("valid payload");

    let undo_before = h.editor.session.undo_len();
    let _ = h.editor.run("chart.set_data", params);
    assert_eq!(
        h.editor.session.undo_len(),
        undo_before + 1,
        "Apply must be a single undo step"
    );

    assert_pie_reordered(&h, &chart_id, &c1, &c0);

    // Cannot delete down to 0 categories or 0 series.
    let mut single = single_cell_editor(chart_id);
    assert!(!single.delete_category(0));
    assert!(!single.delete_series(0));
}

fn assert_pie_reordered(h: &TestHarness, chart_id: &str, c1: &Option<Color>, c0: &Option<Color>) {
    let slide = h.editor.session.course.slide("sl1").expect("slide");
    let (obj, _) = slide.object(chart_id).expect("chart");
    if let ObjectKind::Chart {
        categories, series, ..
    } = &obj.kind
    {
        assert_eq!(categories[0], "Q2");
        assert_eq!(series[0].values[0], None);
        assert_eq!(series[0].point_colors[0], *c1);
        assert_eq!(series[0].point_colors[1], *c0);
    } else {
        panic!("expected chart");
    }
}

fn single_cell_editor(object_id: String) -> ChartDataEditor {
    ChartDataEditor {
        decimal_comma: false,
        course_epoch: 0,
        last_revision: 0,
        dirty: false,
        theme: Theme::default(),
        slide_id: "sl1".to_owned(),
        object_id,
        chart_kind: ChartKind::Column,
        number_format: ChartNumberFormat::Auto,
        prefix: None,
        suffix: None,
        categories: vec!["Only".to_owned()],
        series: vec![crate::chart_data::EditableSeries {
            name: "S1".to_owned(),
            color: Some(Color("#112233".to_owned())),
            point_colors: Vec::new(),
            cells: vec!["10".to_owned()],
            rejected: Vec::new(),
        }],
        categories_from: None,
        series_from: None,
        read_from: Default::default(),
        paste_box_open: false,
        paste_text: String::new(),
        status_note: None,
    }
}

#[test]
fn m112_s7_properties_chart_section_edits_options_and_series_color() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    // Open Properties › Object › Chart section.
    crate::panels::open_at(
        &mut h.editor,
        crate::dock::Panel::Properties,
        Some(crate::panels::Section::ObjectChart),
    );
    h.idle_frame();

    // Verify chart.set_options updates prefix/suffix/patterns/text_size/title/legend/bounds.
    let _ = h.editor.run(
        "chart.set_options",
        serde_json::json!({
            "slide": "sl1",
            "object": chart_id,
            "title": "Sales by %Region%",
            "legend": "top",
            "show_values": true,
            "patterns": true,
            "number_format": "integer",
            "prefix": "₹",
            "suffix": " kg",
            "min": 0.0,
            "max": 200.0,
            "text_size": 18.0
        }),
    );
    let _ = h.editor.run(
        "chart.set_series_color",
        serde_json::json!({
            "slide": "sl1",
            "object": chart_id,
            "series": 0,
            "color": "#1155AA"
        }),
    );

    // Switch to Pie and set slice colour.
    let _ = h.editor.run(
        "chart.set_options",
        serde_json::json!({
            "slide": "sl1",
            "object": chart_id,
            "chart_kind": "pie"
        }),
    );
    let _ = h.editor.run(
        "chart.set_series_color",
        serde_json::json!({
            "slide": "sl1",
            "object": chart_id,
            "series": 0,
            "point": 1,
            "color": "#CC4422"
        }),
    );
    h.idle_frame();

    let slide = h.editor.session.course.slide("sl1").expect("slide");
    let (obj, _) = slide.object(&chart_id).expect("chart");
    assert_eq!(crate::object_names::kind_name(&obj.kind), "Chart");
    assert_eq!(
        crate::timeline_bars::bar_preview_text(&obj.kind).as_deref(),
        Some("Sales by %Region%")
    );
    if let ObjectKind::Chart {
        chart_kind,
        legend,
        show_values,
        patterns,
        number_format,
        prefix,
        suffix,
        text_size,
        series,
        ..
    } = &obj.kind
    {
        assert_eq!(*chart_kind, ChartKind::Pie);
        assert_eq!(*legend, ChartLegendPosition::Top);
        assert!(*show_values);
        assert!(*patterns);
        assert_eq!(*number_format, ChartNumberFormat::Integer);
        assert_eq!(prefix.as_deref(), Some("₹"));
        assert_eq!(suffix.as_deref(), Some(" kg"));
        assert_eq!(*text_size, Some(18.0));
        assert_eq!(series[0].color.as_ref().unwrap().0, "#1155AA");
        assert_eq!(series[0].point_colors[1].as_ref().unwrap().0, "#CC4422");
    } else {
        panic!("expected chart");
    }
}

#[test]
fn m112_s7_double_click_chart_opens_data_grid_and_rtl_layout_clean() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    assert!(h.editor.ui.chart_data.is_none());

    // Simulate double-clicking via our direct canvas open helper & verifying modal state.
    crate::chart_data::open(&mut h.editor, "sl1", &chart_id);
    assert!(h.editor.ui.chart_data.is_some());
    assert!(h.editor.modal_dialog_open());

    // Render in English (LTR) and Arabic (RTL) without panic or assertion failure.
    for lang in ["en", "ar"] {
        h.editor.set_language(lang);
        h.idle_frame();
        h.idle_frame();
    }
    h.editor.ui.chart_data = None;
    h.editor.set_language("en");
}

#[test]
#[ignore = "writes s7 review PNGs to target/m112-s7-pictures/"]
fn m112_s7_write_review_pngs() {
    use coursecraft_render::ThemeMode;
    use coursecraft_render::offscreen::{encode_png, render_ui};

    let out_dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/m112-s7-pictures"
    ));
    std::fs::create_dir_all(out_dir).expect("create s7-pictures dir");

    let render_case =
        |name: &str, mode: ThemeMode, locale: &str, setup: &dyn Fn(&mut crate::Editor)| {
            let mut editor = crate::Editor::new(base_course());
            editor.ui.ribbon.visible = true;
            editor.ui.show_welcome = false;
            editor.ui.has_loaded_course = true;
            editor.set_theme_pref(match mode {
                ThemeMode::Light => coursecraft_render::ThemePref::Light,
                ThemeMode::Dark => coursecraft_render::ThemePref::Dark,
            });
            editor.set_language(locale);
            editor.selection = crate::Selection::new("sl1");
            setup(&mut editor);
            let img = render_ui(
                1440,
                900,
                1.0,
                |ctx| {
                    coursecraft_render::install_fonts(ctx);
                    coursecraft_render::apply_style(ctx, mode);
                    let _ = coursecraft_render::install_ui_locale_font(ctx, locale);
                },
                |ctx| {
                    let mut root = egui::Ui::new(
                        ctx.clone(),
                        egui::Id::unique(("m112_s7_pic_root", name)),
                        egui::UiBuilder::new()
                            .max_rect(ctx.content_rect())
                            .layer_id(egui::LayerId::background()),
                    );
                    let _ = editor.show(&mut root);
                },
            )
            .unwrap_or_else(|e| panic!("render {name} failed: {e}"));
            let png = encode_png(&img).expect("encode png");
            std::fs::write(out_dir.join(format!("{name}.png")), png).expect("write png");
        };

    for (mode, mode_name) in [(ThemeMode::Light, "light"), (ThemeMode::Dark, "dark")] {
        for locale in ["en", "ar"] {
            // 1. Grid with 2 series
            render_case(
                &format!("grid_2series_{mode_name}_{locale}"),
                mode,
                locale,
                &|ed| {
                    crate::toolbar::insert_chart(ed, ChartKind::Column);
                    if let Some(id) = ed.selection.object.clone() {
                        let _ = ed.run(
                            "chart.set_options",
                            serde_json::json!({
                                "slide": "sl1",
                                "object": id,
                                "title": "Quarterly revenue",
                                "prefix": "₹",
                                "number_format": "integer"
                            }),
                        );
                        crate::chart_data::open(ed, "sl1", &id);
                    }
                },
            );

            // 2. Grid with 6 series
            render_case(
                &format!("grid_6series_{mode_name}_{locale}"),
                mode,
                locale,
                &|ed| {
                    crate::toolbar::insert_chart(ed, ChartKind::ColumnStacked);
                    if let Some(id) = ed.selection.object.clone() {
                        let series: Vec<serde_json::Value> = (0..6)
                            .map(|i| {
                                serde_json::json!({
                                    "name": format!("Team {}", i + 1),
                                    "values": [12 + i, 18 + i, 15 + i, 21 + i]
                                })
                            })
                            .collect();
                        let _ = ed.run(
                            "chart.set_data",
                            serde_json::json!({
                                "slide": "sl1",
                                "object": id,
                                "categories": ["Q1", "Q2", "Q3", "Q4"],
                                "series": series
                            }),
                        );
                        crate::chart_data::open(ed, "sl1", &id);
                    }
                },
            );

            // 3. Grid with pasted long labels
            render_case(
                &format!("grid_long_labels_{mode_name}_{locale}"),
                mode,
                locale,
                &|ed| {
                    crate::toolbar::insert_chart(ed, ChartKind::Bar);
                    if let Some(id) = ed.selection.object.clone() {
                        crate::chart_data::open(ed, "sl1", &id);
                        if let Some(grid) = ed.ui.chart_data.as_mut() {
                            let pasted = "Region\tAnnual Onboarding Completion\tQuarterly Refresher Score\nNorthern Coastal Distribution Hub\t84.5\t91.2\nCentral Manufacturing Campus\t76.0\t88.4\nSouthern Regional Support Centre\t92.1\t95.0\n";
                            let parsed = parse_spreadsheet_paste(pasted);
                            let theme = ed.session.course.theme.clone();
                            grid.apply_paste(parsed, &theme);
                        }
                    }
                },
            );

            // 4. Chart Tools contextual tab with Properties › Chart
            render_case(
                &format!("chart_tools_props_{mode_name}_{locale}"),
                mode,
                locale,
                &|ed| {
                    crate::toolbar::insert_chart(ed, ChartKind::Column);
                    if let Some(id) = ed.selection.object.clone() {
                        let _ = ed.run(
                            "chart.set_options",
                            serde_json::json!({
                                "slide": "sl1",
                                "object": id,
                                "title": "Quarterly revenue",
                                "show_values": true,
                                "prefix": "₹",
                                "number_format": "integer"
                            }),
                        );
                    }
                    ed.ui.ribbon.tab = "chart_design";
                    crate::panels::open_at(
                        ed,
                        crate::dock::Panel::Properties,
                        Some(crate::panels::Section::ObjectChart),
                    );
                },
            );
        }
    }
}
