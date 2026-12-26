use super::*;
use crate::{Course, Object, ObjectKind, Theme};
use serde_json::json;

fn series(name: &str, values: &[f64]) -> ChartSeries {
    ChartSeries {
        name: name.into(),
        values: values.iter().copied().map(Some).collect(),
        color: None,
    }
}

fn chart(kind: ChartType) -> Chart {
    Chart {
        chart: kind,
        title: "Visits".into(),
        categories: vec!["North".into(), "South".into(), "West".into()],
        series: vec![series("First", &[4.0, 2.5, 7.0])],
        ..Chart::default()
    }
}

fn course(chart: &Chart) -> Course {
    let mut course = Course::from_json(include_str!(
        "../../../../examples/hello-course/course.json"
    ))
    .expect("course");
    course.scenes[0].slides[0].objects[0].kind = ObjectKind::Chart {
        chart: chart.clone(),
    };
    course
}

fn messages(chart: &Chart) -> Vec<String> {
    course(chart)
        .validate()
        .into_iter()
        .map(|issue| issue.message)
        .collect()
}

#[test]
fn a_chart_reads_back_as_it_was_written() {
    let mut chart = chart(ChartType::Line);
    chart.series[0].values[1] = None;
    chart.series[0].color = Some(Color("#112233".into()));
    chart.legend = ChartLegend::Right;
    chart.labels = ChartLabels::Value;
    let kind = ObjectKind::Chart { chart };
    let value = serde_json::to_value(&kind).expect("json");
    assert_eq!(value["type"], "chart");
    assert_eq!(value["chart"], "line");
    assert_eq!(value["series"][0]["values"], json!([4.0, null, 7.0]));
    let back: ObjectKind = serde_json::from_value(value).expect("kind");
    assert_eq!(back, kind);
}

#[test]
fn defaults_are_left_out_of_the_file() {
    let value = serde_json::to_value(ObjectKind::Chart {
        chart: Chart {
            title: String::new(),
            ..chart(ChartType::Column)
        },
    })
    .expect("json");
    for key in ["title", "legend", "labels"] {
        assert!(value.get(key).is_none(), "{key} is written");
    }
    assert!(value["series"][0].get("color").is_none());
}

#[test]
fn values_that_cannot_be_drawn_are_gaps_or_clamped() {
    let mut c = chart(ChartType::Column);
    c.series[0].values = vec![Some(f64::NAN), Some(f64::INFINITY), Some(1e300)];
    assert_eq!(c.value(0, 0), None);
    assert_eq!(c.value(0, 1), None);
    assert_eq!(c.value(0, 2), Some(CHART_MAX_VALUE));
    assert_eq!(c.value(0, 3), None);
    assert_eq!(c.value(5, 0), None);
}

#[test]
fn a_pie_ignores_negatives_and_the_check_says_so() {
    let mut c = chart(ChartType::Pie);
    c.series = vec![series("First", &[3.0, -2.0, 1.0])];
    assert_eq!(c.slice(1), None);
    assert!((c.slice_total() - 4.0).abs() < 1e-9);
    assert!(messages(&c).iter().any(|m| m.contains("negative")));
    c.chart = ChartType::Column;
    assert!(!messages(&c).iter().any(|m| m.contains("negative")));
}

#[test]
fn a_pie_with_more_series_warns() {
    let mut c = chart(ChartType::Pie);
    c.series.push(series("Second", &[1.0]));
    assert!(messages(&c).iter().any(|m| m.contains("first series")));
}

#[test]
fn the_limits_are_errors() {
    let sound = chart(ChartType::Column);
    assert!(course(&sound).is_playable(), "{:?}", messages(&sound));
    let broken: [fn(&mut Chart); 7] = [
        |c| c.categories.clear(),
        |c| c.series.clear(),
        |c| c.categories = vec!["x".into(); CHART_MAX_CATEGORIES + 1],
        |c| c.series = vec![ChartSeries::default(); CHART_MAX_SERIES + 1],
        |c| c.title = "x".repeat(CHART_MAX_LABEL_CHARS + 1),
        |c| c.series[0].values[0] = Some(1e16),
        |c| c.series[0].color = Some(Color("red".into())),
    ];
    for (index, change) in broken.iter().enumerate() {
        let mut c = sound.clone();
        change(&mut c);
        assert!(!course(&c).is_playable(), "change {index} passed");
    }
}

#[test]
fn numbers_read_as_the_course_language_writes_them() {
    assert_eq!(format_chart_number(12.0, false), "12");
    assert_eq!(format_chart_number(12.345_678, false), "12.35");
    assert_eq!(format_chart_number(-1.5, true), "-1,5");
    assert_eq!(format_chart_number(0.0, false), "0");
    assert_eq!(format_chart_number(-0.0, false), "0");
    assert_eq!(format_chart_number(0.05, false), "0.05");
    assert_eq!(format_chart_number(f64::NAN, false), "");
    assert_eq!(format_chart_number(1.234e-12, false), "1.23e-12");
    assert_eq!(format_chart_number(-2.5e-10, true), "-2,5e-10");
    assert_eq!(format_chart_number(1e-300, false), "1e-300");
    assert_eq!(format_chart_number(1200.0, false), "1200");
    assert_eq!(format_chart_share(1.0, 8.0, true), "12,5%");
    assert_eq!(format_chart_share(1.0, 0.0, false), "");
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
        ("01.234", true, Some(1.234)),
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
fn a_legend_without_room_is_a_warning() {
    let crowded = |issues: Vec<String>| issues.iter().any(|m| m.contains("legend"));
    let mut c = chart(ChartType::Pie);
    assert!(!crowded(messages(&c)));
    c.categories = (0..100)
        .map(|i| format!("A rather long name {i}"))
        .collect();
    c.series = vec![series("First", &[1.0; 100])];
    for legend in [ChartLegend::Right, ChartLegend::Bottom] {
        c.legend = legend;
        assert!(crowded(messages(&c)), "{legend:?}");
    }
    c.legend = ChartLegend::None;
    assert!(!crowded(messages(&c)));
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
    for text in ["1,2\n3,4", "1,234\n5,67", "1,234\n5,678\n9,10,11"] {
        let data = parse_chart_cells(text, false).expect("data");
        assert!(data.series.len() > 1, "{text:?}");
    }
}

#[test]
fn values_the_size_of_a_year_stay_values() {
    // Neither rising nor falling.
    let data = parse_chart_cells("A\tB\n1950\t5\n2010\t6\n1990\t7", false).expect("data");
    assert_eq!(data.series.len(), 2);
    assert_eq!(data.categories, ["1", "2", "3"]);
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
    let mut c = chart(ChartType::Column);
    c.series.push(series("Second", &[0.5, -3.0, 1e6]));
    for comma in [false, true] {
        let data = parse_chart_cells(&chart_data_to_tsv(&c, comma), comma).expect("data");
        assert_eq!(data.categories, c.categories);
        assert_eq!(data.series, c.series);
    }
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

#[test]
fn chart_words_are_found_and_replaced() {
    let mut course = course(&chart(ChartType::Column));
    let found: Vec<String> = crate::strings::course_strings(&course)
        .into_iter()
        .filter(|s| s.location.object.as_deref() == Some("title"))
        .map(|s| s.text)
        .collect();
    assert_eq!(found, ["Visits", "North", "South", "West", "First"]);
    let object: &mut Object = &mut course.scenes[0].slides[0].objects[0];
    let ObjectKind::Chart { chart } = &mut object.kind else {
        panic!("not a chart");
    };
    chart.categories[0] = "East".into();
    assert!(chart.plain_text().contains("East"));
}
