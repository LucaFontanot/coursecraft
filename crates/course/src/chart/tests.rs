use super::*;
use crate::{
    CHART_MAX_CATEGORIES, CHART_MAX_SERIES, ChartSeries, Color, Condition, Course, Severity, Theme,
    TrackingMode,
};
use serde_json::{Value as Json, json};

fn series(name: &str, values: &[f64]) -> ChartSeries {
    ChartSeries {
        name: name.into(),
        values: values.iter().copied().map(Some).collect(),
        color: Some(Color("#2F6FEB".into())),
        point_colors: Vec::new(),
    }
}

#[test]
fn cell_numbers_accept_what_spreadsheets_copy() {
    for (text, comma, expected) in [
        ("1,234.5", false, Some(1234.5)),
        ("1.234,5", true, Some(1234.5)),
        ("1.234,5", false, Some(1234.5)),
        ("1,234", false, Some(1234.0)),
        ("1,234", true, Some(1.234)),
        ("1.234", true, Some(1234.0)),
        ("1.234", false, Some(1.234)),
        ("0,5", false, Some(0.5)),
        ("1.234.567", true, Some(1_234_567.0)),
        ("(12)", false, Some(-12.0)),
        ("€ 9,90", true, Some(9.9)),
        ("12%", false, Some(12.0)),
        ("1e3", false, Some(1000.0)),
        ("\u{2212}4", false, Some(-4.0)),
        ("", false, None),
        ("North", false, None),
        ("NaN", false, None),
        ("inf", false, None),
        ("1e999", false, None),
        ("0.125", true, Some(0.125)),
        ("0,125", false, Some(0.125)),
        ("1.5e3", true, Some(1500.0)),
        ("1.234e3", true, Some(1234.0)),
        ("1,5E-2", true, Some(0.015)),
        ("01.02.2025", true, None),
        ("1.2.2025", false, None),
        ("01.234", true, None),
        ("1.23.456", true, None),
        ("1,234.567,8", false, None),
        ("1 234 567,5", true, Some(1_234_567.5)),
        ("1'234", false, Some(1234.0)),
        ("01 02 2025", false, None),
        ("2025-01-02", false, None),
        ("-$1,250.50", false, Some(-1250.5)),
        (".5", false, Some(0.5)),
        (".", false, None),
        ("(12", false, None),
    ] {
        assert_eq!(
            parse_chart_number(text, comma),
            expected,
            "{text:?} {comma}"
        );
    }
}

#[test]
fn pasted_cells_name_the_series_and_categories() {
    let data = parse_chart_cells("\tA\tB\r\nNorth\t1\t2\r\nSouth\t\t4\r\n", false).expect("data");
    assert_eq!(data.categories, ["North", "South"]);
    assert_eq!(data.series.len(), 2);
    assert_eq!(data.series[0].name, "A");
    assert_eq!(data.series[0].values, [Some(1.0), None]);
    assert_eq!(data.series[1].values, [Some(2.0), Some(4.0)]);
    assert_eq!(data.not_numbers, 0);
}

#[test]
fn years_beside_an_empty_corner_are_names() {
    let data = parse_chart_cells("\t2020\t2021\nNorth\t1\t2", false).expect("data");
    assert_eq!(data.series[0].name, "2020");
    assert_eq!(data.categories, ["North"]);
}

#[test]
fn years_are_names_beside_a_filled_corner_and_down_the_side() {
    let data = parse_chart_cells("Region\t2024\t2025\nNorth\t1\t2", false).expect("data");
    assert_eq!(data.series.len(), 2);
    assert_eq!(data.series[1].name, "2025");
    assert_eq!(data.categories, ["North"]);
    let data = parse_chart_cells("Year\tSales\n2024\t5\n2025\t6", false).expect("data");
    assert_eq!(data.categories, ["2024", "2025"]);
    assert_eq!(data.series.len(), 1);
    assert_eq!(data.series[0].name, "Sales");
    assert_eq!(data.series[0].values, [Some(5.0), Some(6.0)]);
    // Without names on top the first row is data.
    let data = parse_chart_cells("North\t1\t2\nSouth\t3\t4", false).expect("data");
    assert_eq!(data.categories, ["North", "South"]);
    let data = parse_chart_cells("2024\t5\n2025\t6", false).expect("data");
    assert_eq!(data.categories, ["2024", "2025"]);
}

#[test]
fn a_faint_colour_gives_way_on_a_slide_of_its_own_colour() {
    let theme = Theme::default();
    let ground = Color("#20242A".into());
    let dark = crate::parse_color(&ground).expect("colour");
    for color in chart_colors_on(&theme, &vec![None; 6], Some(&ground)) {
        let ink = crate::parse_color(&color).expect("colour");
        assert!(crate::contrast_ratio(ink, dark) >= 2.95, "{}", color.0);
    }
    let same = chart_colors_on(&theme, &vec![None; 6], None);
    assert_eq!(same, chart_colors(&theme, &vec![None; 6]));
}

#[test]
fn bare_numbers_get_counted_categories() {
    let data = parse_chart_cells("5\n6\n7", false).expect("data");
    assert_eq!(data.categories, ["1", "2", "3"]);
    assert_eq!(data.series[0].values, [Some(5.0), Some(6.0), Some(7.0)]);
}

#[test]
fn a_column_of_decimal_commas_is_one_series() {
    for (text, name, first) in [
        ("12,5\n13,7", "", 12.5),
        ("12,5\r\n\r\n13,7\r\n", "", 12.5),
        ("Sales\n0,125\n13,7", "Sales", 0.125),
    ] {
        let data = parse_chart_cells(text, true).expect("data");
        assert_eq!(data.series.len(), 1, "{text:?}");
        assert_eq!(data.series[0].name, name);
        assert_eq!(data.series[0].values, [Some(first), Some(13.7)]);
    }
    let table = parse_chart_cells("North,1\nSouth,2", false).expect("data");
    assert_eq!(table.categories, ["North", "South"]);
    let long = parse_chart_cells(&"1,5\n".repeat(500), true).expect("data");
    assert!(long.truncated && long.categories.len() == CHART_MAX_CATEGORIES);
}

#[test]
fn the_lines_with_numbers_decide_whether_commas_separate() {
    for text in [
        "Sales, EU\n12,5\n13,7",
        "\"Sales, EU\"\n\"12,5\"\n13,7",
        "Sales, EU\n12,5\nn/a\n13,7",
    ] {
        let data = parse_chart_cells(text, true).expect("data");
        assert_eq!(data.series.len(), 1, "{text:?}");
        assert_eq!(data.series[0].name, "Sales, EU");
        let numbers: Vec<f64> = data.series[0].values.iter().flatten().copied().collect();
        assert_eq!(numbers, [12.5, 13.7]);
        assert_eq!(data.not_numbers, usize::from(text.contains("n/a")));
    }
    let table = parse_chart_cells("North,1\nSouth,2", true).expect("data");
    assert_eq!(table.categories, ["North", "South"]);
}

#[test]
fn a_point_language_reads_commas_as_thousands_only_when_all_are() {
    for text in ["1,234\n5,678", "Sales\n$1,234.50\n5,678\n12"] {
        let data = parse_chart_cells(text, false).expect("data");
        assert_eq!(data.series.len(), 1, "{text:?}");
        assert!(data.series[0].values.contains(&Some(5678.0)));
    }
    let data = parse_chart_cells("2024,500\n2025,600", false).expect("data");
    assert_eq!(data.categories, ["2024", "2025"]);
    assert_eq!(data.series[0].values, [Some(500.0), Some(600.0)]);
    for text in ["1,2\n5,4", "1,234\n5,67", "1,234\n5,678\n9,10,11"] {
        let data = parse_chart_cells(text, false).expect("data");
        assert_eq!(data.categories[..2], ["1", "5"], "{text:?}");
    }
}

#[test]
fn values_the_size_of_a_year_stay_values() {
    // Neither rising nor falling.
    let data = parse_chart_cells("A\t1950\t2010\t1990\nB\t5\t6\t7", false).expect("data");
    assert_eq!(data.series[1].values, [Some(2010.0), Some(6.0)]);
    assert_eq!(data.categories, ["A", "B"]);
    let data = parse_chart_cells("North\t2010\t1990\t2050\nSouth\t3\t4\t5", false).expect("data");
    assert_eq!(data.categories, ["North", "South"]);
    // One alone is no run of years.
    let data = parse_chart_cells("North\t2000\nSouth\t30", false).expect("data");
    assert_eq!(data.series[0].values, [Some(2000.0), Some(30.0)]);
    // Rising, but the row below is no different.
    let data = parse_chart_cells("North\t1950\t2010\nSouth\t1960\t2020", false).expect("data");
    assert_eq!(data.categories, ["North", "South"]);
    // Falling years are names.
    let data = parse_chart_cells("Region\t2025\t2024\nNorth\t1\t2", false).expect("data");
    assert_eq!(data.series[1].name, "2024");
}

#[test]
fn text_where_a_number_belongs_is_a_counted_gap() {
    let data = parse_chart_cells("\tA\nNorth\tmany\nSouth\t3", false).expect("data");
    assert_eq!(data.not_numbers, 1);
    assert_eq!(data.series[0].values, [None, Some(3.0)]);
    assert_eq!(parse_chart_cells("just words", false), None);
    assert_eq!(parse_chart_cells("", false), None);
}

#[test]
fn quoted_cells_keep_separators() {
    let data = parse_chart_cells("name,\"A, \"\"b\"\"\"\nNorth,1", false).expect("data");
    assert_eq!(data.series[0].name, "A, \"b\"");
}

#[test]
fn a_huge_paste_is_cut_to_the_limits() {
    let row = vec!["1"; 40].join("\t");
    let text = vec![row; 5000].join("\n");
    let data = parse_chart_cells(&text, false).expect("data");
    assert!(data.truncated);
    assert_eq!(data.categories.len(), CHART_MAX_CATEGORIES);
    assert_eq!(data.series.len(), CHART_MAX_SERIES);
}

#[test]
fn copied_data_pastes_back() {
    let categories = ["North", "South", "West"].map(str::to_owned);
    let mut all = vec![
        series("First", &[4.0, 2.5, 7.0]),
        series("Second", &[0.5, -3.0, 1e6]),
    ];
    all[1].values[0] = None;
    for comma in [false, true] {
        let text = chart_data_to_tsv(&categories, &all, comma);
        let data = parse_chart_cells(&text, comma).expect("data");
        assert_eq!(data.categories, categories);
        for (read, written) in data.series.iter().zip(&all) {
            assert_eq!(read.name, written.name);
            assert_eq!(read.values, written.values);
        }
        assert_eq!(data.series.len(), all.len());
    }
}

#[test]
fn a_long_name_is_cut_to_what_a_chart_may_hold() {
    let data = parse_chart_cells(&format!("{}\t1", "\u{e8}".repeat(200)), false).expect("data");
    assert_eq!(data.categories[0].len(), crate::CHART_MAX_LABEL_BYTES);
}

fn theme(accent: &str, background: &str) -> Theme {
    Theme {
        accent: Color(accent.into()),
        background: Color(background.into()),
        ..Theme::default()
    }
}

#[test]
fn eight_automatic_colours_stay_apart_for_every_kind_of_sight() {
    for (accent, background) in [
        ("#2F6FEB", "#FFFFFF"),
        ("#0B7F72", "#FFFFFF"),
        ("#C0392B", "#FFFFFF"),
        ("#FFD60A", "#FFFFFF"),
        ("#777777", "#FFFFFF"),
        ("#3CCFBC", "#1C1C1E"),
    ] {
        let theme = theme(accent, background);
        let colors = chart_colors(&theme, &vec![None; 8]);
        let ground = crate::parse_color(&theme.background).expect("background");
        for (index, color) in colors.iter().enumerate() {
            let ink = crate::parse_color(color).expect("colour");
            assert!(
                crate::contrast_ratio(ink, ground) >= 2.95,
                "{accent}: {} is faint",
                color.0
            );
            for other in &colors[..index] {
                let distance = chart_color_distance(color, other).expect("colours");
                assert!(
                    distance >= 0.06,
                    "{accent}: {} and {} are {distance:.3} apart",
                    color.0,
                    other.0
                );
            }
        }
    }
}

#[test]
fn the_first_automatic_colour_is_the_accent() {
    assert_eq!(
        chart_colors(&theme("#0B7F72", "#FFFFFF"), &[None])[0].0,
        "#0B7F72"
    );
}

#[test]
fn another_series_keeps_the_colours_before_it() {
    let theme = Theme::default();
    let four = chart_colors(&theme, &vec![None; 4]);
    let five = chart_colors(&theme, &vec![None; 5]);
    assert_eq!(four[..], five[..4]);
}

#[test]
fn an_author_colour_is_kept_and_avoided() {
    let theme = theme("#0B7F72", "#FFFFFF");
    let own = Color("#0B7F72".into());
    let colors = chart_colors(&theme, &[None, Some(own.clone())]);
    assert_eq!(colors[1], own);
    assert!(chart_color_distance(&colors[0], &own).expect("colours") >= CHART_MIN_COLOR_DISTANCE);
}

#[test]
fn a_hundred_slices_reuse_the_colours() {
    let colors = chart_colors(&Theme::default(), &vec![None; 100]);
    assert_eq!(colors.len(), 100);
    assert_eq!(colors[CHART_MAX_SERIES], colors[0]);
}

fn chart_object(id: &str, more: &Json) -> Json {
    let mut kind = json!({
        "type": "chart", "chart_kind": "column", "title": "Visits to %site%",
        "categories": ["North"], "suffix": "%",
        "series": [{ "name": "First", "values": [4.0], "color": "#2F6FEB" }]
    });
    if let (Some(kind), Some(more)) = (kind.as_object_mut(), more.as_object()) {
        kind.extend(more.clone());
    }
    json!({ "id": id, "kind": kind, "frame": { "x": 0, "y": 0, "w": 640, "h": 360 } })
}

fn course(more: &Json) -> Course {
    let course = json!({
        "schema_version": 1, "id": "c", "title": "T",
        "variables": [{ "name": "site", "value": "Rome" }, { "name": "seen", "value": false }],
        "components": [{ "id": "card", "title": "Card", "objects": [chart_object("inner", more)] }],
        "scenes": [{ "id": "sc", "title": "S", "slides": [
            { "id": "s1", "title": "One", "objects": [chart_object("chart", more)] }
        ] }]
    });
    Course::from_json(&course.to_string()).expect("course")
}

/// What `visit_text_runs` finds for the chart: text, font, weight.
fn drawn(course: &Course) -> Vec<(String, String, u16)> {
    let mut found = Vec::new();
    crate::strings::visit_text_runs(course, |at, text, family, weight, _| {
        if at.object.as_deref() == Some("chart") {
            found.push((text.to_owned(), family.to_owned(), weight));
        }
    });
    found
}

#[test]
fn every_word_and_number_of_a_chart_is_looked_up_in_the_font_it_is_drawn_in() {
    let mut course = course(&json!({ "font": "Chart Sans" }));
    let empty = course.chrome_string("chartNoPositiveData").to_owned();
    let found = drawn(&course);
    for text in ["Visits to %site%", "North", "First", "%", &empty] {
        for weight in [400, 700] {
            let wanted = (text.to_owned(), "Chart Sans".to_owned(), weight);
            assert!(found.contains(&wanted), "{wanted:?} in {found:?}");
        }
    }
    assert!(found.iter().any(|(text, ..)| text.contains("0123456789")));
    // The numbers are no text to find or translate.
    let strings = crate::strings::course_strings(&course);
    assert!(strings.iter().all(|s| !s.text.contains("0123456789")));

    // A chart without a font of its own draws in the theme's.
    let crate::ObjectKind::Chart { font, .. } = &mut course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("not a chart");
    };
    *font = None;
    course.theme.font = "Theme Sans".into();
    assert!(
        drawn(&course)
            .iter()
            .all(|(_, family, _)| family == "Theme Sans")
    );
}

#[test]
fn a_renamed_variable_follows_into_the_translations_of_a_chart_but_not_its_affixes() {
    let mut course = course(&json!({ "prefix": "%site%" }));
    let mut italian = crate::CourseLanguage::new("it");
    for (id, source, text) in [
        (
            "slide/s1/object/chart/title",
            "Visits to %site%",
            "Visite a %site%",
        ),
        ("slide/s1/object/chart/prefix", "%site%", "%site%!"),
    ] {
        let text = crate::Translation {
            source: source.into(),
            text: text.into(),
        };
        italian.texts.insert(id.into(), text);
    }
    course.languages.push(italian);
    crate::rename_variable(&mut course, "site", "place");
    let texts = &course.languages[0].texts;
    let title = &texts["slide/s1/object/chart/title"];
    assert_eq!(title.source, "Visits to %place%");
    assert_eq!(title.text, "Visite a %place%");
    // The chart shows these characters as they are.
    assert_eq!(texts["slide/s1/object/chart/prefix"].source, "%site%");
    assert_eq!(texts["slide/s1/object/chart/prefix"].text, "%site%!");
}

#[test]
fn a_chart_keeps_its_place_in_the_phone_layout() {
    for (more, size) in [
        (json!({ "text_size": 24.0 }), 24.0),
        // 4.7 percent of the height of the chart, as it is drawn.
        (json!({}), 360.0 * 0.047),
    ] {
        let course = course(&more);
        let plan = crate::phone_plan(&course, &course.scenes[0].slides[0], &[], &|_| true);
        let block = plan.blocks.first().expect("a block");
        let found = block.smallest_text.expect("a text size");
        assert!((found - size).abs() < 0.01, "{found} for {size}");
    }
}

#[test]
fn a_completion_condition_asks_only_what_the_whole_course_can_answer() {
    let mut course = course(&json!({}));
    course.tracking.mode = TrackingMode::All;
    let mut problem = |condition: Json| {
        course.tracking.variable =
            Some(serde_json::from_value::<Condition>(condition).expect("condition"));
        course.first_error().map(|issue| issue.message)
    };
    assert_eq!(
        problem(json!({ "compare": { "variable": "site", "op": "is_empty", "value": "" } })),
        None
    );
    assert_eq!(
        problem(json!({ "not":
            { "compare": { "variable": "site", "op": "starts_with", "value": "R" } } })),
        None
    );
    // Which objects were visited is kept slide by slide.
    let refused = problem(json!({ "object_visited": { "object": "chart" } })).expect("an error");
    assert!(refused.contains("visited"), "{refused}");
}

#[test]
fn a_pass_mark_in_points_is_no_percentage_in_a_package() {
    let mut course = course(&json!({}));
    let quiz = |json: Json| Some(serde_json::from_value(json).expect("quiz"));
    course.quiz = quiz(json!({ "passing_percent": 70 }));
    assert_eq!(course.cmi5_move_on_and_mastery(), ("Auto", Some(70)));
    assert_eq!(
        course.scorm12_mastery_score(crate::LmsStatus::Auto),
        Some(70)
    );
    course.quiz = quiz(json!({ "passing_percent": 70, "passing_points": 12 }));
    assert_eq!(course.cmi5_move_on_and_mastery(), ("Passed", None));
    assert_eq!(course.scorm12_mastery_score(crate::LmsStatus::Auto), None);
    assert!(
        course
            .validate()
            .iter()
            .all(|i| i.path != "/tracking" || i.severity != Severity::Error)
    );
}

fn stored_series(json: Json) -> ChartSeries {
    serde_json::from_value(json).unwrap()
}

#[test]
fn a_colour_left_out_stays_out_and_a_stored_one_is_written_as_before() {
    let released = json!({ "name": "A", "values": [1.0, null], "color": "#2F6FEB" });
    assert_eq!(
        serde_json::to_value(stored_series(released.clone())).unwrap(),
        released
    );
    let slices = json!({
        "name": "A", "values": [1.0, 2.0], "color": "#2F6FEB",
        "point_colors": ["#112233", "#445566"]
    });
    assert_eq!(
        serde_json::to_value(stored_series(slices.clone())).unwrap(),
        slices
    );

    let automatic = json!({ "name": "A", "values": [1.0, 2.0] });
    let read = stored_series(automatic.clone());
    assert_eq!(read.color, None);
    assert_eq!(serde_json::to_value(read).unwrap(), automatic);
    let mixed = json!({ "name": "A", "values": [1.0, 2.0], "point_colors": [null, "#445566"] });
    let read = stored_series(mixed.clone());
    assert_eq!(read.point_colors, [None, Some(Color("#445566".to_owned()))]);
    assert_eq!(serde_json::to_value(read).unwrap(), mixed);
}

#[test]
fn a_released_pie_keeps_the_colours_it_is_drawn_with() {
    let theme = Theme::default();
    // No colours for its slices: the first has that of the series, the others go round
    // the accents.
    let one = stored_series(json!({ "name": "A", "values": [1, 2, 3], "color": "#123456" }));
    let drawn = crate::chart_fill_colors(crate::ChartKind::Pie, &[one], 3, &theme, None);
    assert_eq!(
        drawn,
        [
            Color("#123456".to_owned()),
            crate::chart_default_series_color(&theme, 1),
            crate::chart_default_series_color(&theme, 2),
        ]
    );
}

#[test]
fn automatic_slices_and_series_stay_apart_from_stored_colours() {
    let theme = Theme::default();
    let pie = stored_series(json!({
        "name": "A", "values": [1, 2, 3], "point_colors": [null, "#D55E00", null]
    }));
    let bars = [
        stored_series(json!({ "name": "A", "values": [1] })),
        stored_series(json!({ "name": "B", "values": [1], "color": "#D55E00" })),
        stored_series(json!({ "name": "C", "values": [1] })),
    ];
    for drawn in [
        crate::chart_fill_colors(crate::ChartKind::Doughnut, &[pie], 3, &theme, None),
        crate::chart_fill_colors(crate::ChartKind::Line, &bars, 1, &theme, None),
    ] {
        assert_eq!(drawn[1].0, "#D55E00");
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let distance = chart_color_distance(&drawn[a], &drawn[b]).unwrap();
            assert!(distance >= CHART_MIN_COLOR_DISTANCE, "{drawn:?}");
        }
    }
}

#[test]
fn colours_of_a_damaged_chart_are_safe() {
    let theme = Theme::default();
    assert!(crate::chart_fill_colors(crate::ChartKind::Column, &[], 3, &theme, None).is_empty());
    let many = crate::chart_fill_colors(crate::ChartKind::Pie, &[], usize::MAX, &theme, None);
    assert_eq!(many.len(), CHART_MAX_CATEGORIES);
    let bad = stored_series(json!({ "name": "", "values": [], "color": "red" }));
    let ground = Color("nothing".to_owned());
    let drawn = crate::chart_fill_colors(crate::ChartKind::Bar, &[bad], 0, &theme, Some(&ground));
    assert!(drawn[0].is_valid());
}

#[test]
fn the_two_colours_of_a_new_chart_differ_at_a_glance() {
    for ground in ["#FFFFFF", "#14181F"] {
        let ground = Color(ground.to_owned());
        let colors = crate::chart_colors_on(&Theme::default(), &[None, None], Some(&ground));
        let distance = chart_color_distance(&colors[0], &colors[1]).unwrap();
        assert!(distance >= 0.18, "{colors:?}: {distance:.3}");
    }
}

#[test]
fn numbers_take_the_marks_of_a_language() {
    use crate::{ChartNumberFormat as Format, ChartNumberMarks as Marks};
    let shown = |language: Option<&str>, value: f64| {
        crate::format_chart_value_in(
            value,
            Format::Auto,
            Some("v."),
            Some(",-"),
            Marks::of(language),
        )
    };
    // The author's own words around the number stay as they are.
    assert_eq!(shown(None, -1234.5), "-v.1,234.5,-");
    assert_eq!(shown(Some("en-GB"), 1234.5), "v.1,234.5,-");
    assert_eq!(shown(Some("it"), -1234.5), "-v.1.234,5,-");
    assert_eq!(shown(Some("de-AT"), 1_234_567.0), "v.1.234.567,-");
    assert_eq!(shown(Some("fr"), 1234.5), "v.1\u{a0}234,5,-");
    assert_eq!(shown(Some("it"), f64::NAN), "\u{2014}");
    let it = Marks::of(Some("it"));
    let tick = crate::format_chart_tick_in(0.5, 0.5, 2.0, Format::Auto, None, None, it);
    assert_eq!(tick, "0,5");
    assert_eq!(crate::format_chart_share_in(1.0, 3.0, it), "33,3%");
    assert_eq!(crate::format_chart_share(1.0, 3.0), "33.3%");
}

#[test]
fn slices_say_what_is_stored_and_store_only_what_is_needed() {
    use crate::ChartSliceLabels as Labels;
    // A pie of an earlier release.
    assert_eq!(Labels::of(None, false), Labels::Percent);
    assert_eq!(Labels::of(None, true), Labels::ValuePercent);
    for labels in [
        Labels::None,
        Labels::Value,
        Labels::Percent,
        Labels::ValuePercent,
    ] {
        let (slices, values) = labels.stored();
        assert_eq!(Labels::of(slices, values), labels);
        assert_eq!(values, labels.has_value());
        assert_eq!(
            slices.is_some(),
            matches!(labels, Labels::None | Labels::Value)
        );
    }
}

#[test]
fn a_bold_or_italic_chart_asks_for_those_faces() {
    let faces = |more: &Json| {
        let course = course(more);
        let mut found = std::collections::BTreeSet::new();
        crate::strings::visit_text_runs(&course, |at, _, _, weight, italic| {
            if at.object.as_deref() == Some("chart") {
                found.insert((weight, italic));
            }
        });
        found.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(faces(&json!({})), [(400, false), (700, false)]);
    assert_eq!(faces(&json!({ "bold": true })), [(700, false)]);
    assert_eq!(
        faces(&json!({ "italic": true })),
        [(400, true), (700, true)]
    );
}

#[test]
fn unused_options_are_left_out_of_the_file() {
    let written = |more: &Json| {
        let course = course(more);
        serde_json::to_value(&course.scenes[0].slides[0].objects[0].kind).unwrap()
    };
    let plain = written(&json!({}));
    for key in ["slice_labels", "bold", "italic", "show_values"] {
        assert!(plain.get(key).is_none(), "{key}");
    }
    let set = json!({ "slice_labels": "none", "bold": true, "italic": true });
    let kept = written(&set);
    for key in ["slice_labels", "bold", "italic"] {
        assert_eq!(kept[key], set[key]);
    }
}

#[test]
fn a_legend_without_room_is_a_warning() {
    let warns = |more: &Json| {
        let course = course(more);
        course
            .validate()
            .iter()
            .any(|issue| issue.path.contains("scenes") && issue.message.contains("legend"))
    };
    let many: Vec<String> = (0..100)
        .map(|i| format!("A rather long name {i}"))
        .collect();
    let slices = |legend: &str| {
        json!({
            "chart_kind": "pie", "legend": legend, "categories": many,
            "series": [{ "name": "First", "values": vec![1.0; 100] }]
        })
    };
    assert!(!warns(&json!({})));
    for legend in ["left", "right", "top", "bottom"] {
        assert!(warns(&slices(legend)), "{legend}");
    }
    assert!(!warns(&slices("none")));
}

#[test]
fn the_first_of_two_columns_names_the_rows_also_when_it_holds_numbers() {
    for (text, categories) in [
        ("1\t5\n2\t7", ["1", "2"]),
        ("Age\tCount\n18\t5\n25\t7\n31\t9", ["18", "25"]),
        ("10\t5\n30\t7", ["10", "30"]),
        ("A\tB\n1950\t5\n2010\t6\n1990\t7", ["1950", "2010"]),
    ] {
        let data = parse_chart_cells(text, false).expect("data");
        assert_eq!(data.categories[..2], categories, "{text:?}");
        assert_eq!(data.series.len(), 1, "{text:?}");
    }
}

#[test]
fn names_parted_by_commas_make_a_table_in_every_language() {
    for (text, categories, name, values) in [
        (
            "Month,Sales\n1,100\n2,200\n3,300",
            ["1", "2"],
            "Sales",
            [100.0, 200.0],
        ),
        (
            "Year,Sales\n2023,100\n2024,120",
            ["2023", "2024"],
            "Sales",
            [100.0, 120.0],
        ),
        (
            "Year,Sales\r\n2023,\"1,5\"\r\n2024,2\r\n",
            ["2023", "2024"],
            "Sales",
            [1.5, 2.0],
        ),
    ] {
        for comma in [false, true] {
            if !comma && text.contains('"') {
                continue;
            }
            let data = parse_chart_cells(text, comma).expect("data");
            assert_eq!(data.series.len(), 1, "{text:?}");
            assert_eq!(data.categories[..2], categories, "{text:?}");
            assert_eq!(data.series[0].name, name);
            assert_eq!(data.series[0].values[..2], values.map(Some), "{text:?}");
        }
    }
}

#[test]
fn a_quoted_name_with_a_line_break_stays_over_its_column() {
    let data = parse_chart_cells("\"Sales\nEU\"\n12,5\n13,7", true).expect("data");
    assert_eq!(data.series.len(), 1);
    assert_eq!(data.series[0].name, "Sales EU");
    assert_eq!(data.series[0].values, [Some(12.5), Some(13.7)]);
}

#[test]
fn blank_rows_of_a_block_keep_their_place_beside_a_quoted_cell() {
    let block = crate::read_chart_block("1\n\n\"2\"\n\n", false, false, false);
    let cells: Vec<&str> = block.iter().map(|row| row[0].0.as_str()).collect();
    assert_eq!(cells, ["1", "", "2"]);
}

#[test]
fn what_is_no_number_stays_readable_in_the_cells() {
    let read =
        crate::read_chart_cells("\u{feff}\tA\tB\rNorth\t12,5\t=1+2\rSouth\t12.5\tn/a", false);
    assert!(read.has_header);
    assert_eq!(read.columns, [["12.5", "12.5"], ["=1+2", ""]]);
    assert_eq!(read.rejected, [[false, true], [false, false]]);
    assert_eq!(read.not_numbers, 3);
    // The same text as chart data: gaps instead.
    let data = parse_chart_cells("\tA\tB\nNorth\t12,5\t=1+2\nSouth\t12.5\tn/a", false);
    let data = data.expect("data");
    assert_eq!(data.series[0].values, [Some(12.5), None]);
    assert_eq!(data.series[1].values, [None, None]);
}

#[test]
fn copied_text_of_any_kind_is_read_without_a_panic() {
    for text in [
        "",
        "\n\n",
        "\t\t\t",
        "\"",
        "\"a\nb",
        ";;;1",
        ",,,",
        "1e",
        "%",
        "$",
        "(",
        "\u{feff}",
        "'",
        "=",
        "\u{0661}\t\u{0662}",
        "4294967296\t1\n1\t2",
    ] {
        for comma in [false, true] {
            let _ = parse_chart_cells(text, comma);
            let _ = crate::read_chart_block(text, comma, true, false);
            assert!(parse_chart_number(text, comma).is_none_or(f64::is_finite));
        }
    }
}

#[test]
fn the_last_slice_never_has_the_colour_of_the_first() {
    for count in [13, 25, 37] {
        let colors = chart_colors(&Theme::default(), &vec![None; count]);
        assert_ne!(colors[count - 1], colors[0], "{count}");
        assert_ne!(colors[count - 1], colors[count - 2], "{count}");
    }
}

#[test]
fn a_chart_without_a_font_asks_for_that_of_the_theme() {
    let mut course = course(&json!({ "italic": true }));
    course.theme.font = "Georgia".into();
    let faces = crate::used_font_weights(&course);
    for weight in [400, 700] {
        assert!(faces.contains(&("Georgia".to_owned(), weight, true)));
    }
}
