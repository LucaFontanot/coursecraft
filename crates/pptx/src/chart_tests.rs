//! Office charts read as chart objects, simplified or skipped with a report.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write as _;

use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, ChartSliceLabels, Object,
    ObjectKind,
};

use crate::{Imported, SkipKind, import_pptx};

const SLIDE_FRAME: &str = r#"<p:graphicFrame>
  <p:nvGraphicFramePr><p:cNvPr id="4" name="Results" descr="Results by quarter"/></p:nvGraphicFramePr>
  <p:xfrm><a:off x="914400" y="914400"/><a:ext cx="4572000" cy="2743200"/></p:xfrm>
  <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
    <c:chart r:id="rId9"/>
  </a:graphicData></a:graphic>
</p:graphicFrame>"#;

/// A one-slide deck whose slide shows the chart part `chart_xml`.
fn import(chart_xml: &str) -> Imported {
    let slide = format!(
        r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:r="r" xmlns:c="c"><p:cSld><p:spTree>{SLIDE_FRAME}</p:spTree></p:cSld></p:sld>"#
    );
    let parts = [
        (
            "ppt/presentation.xml",
            r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldSz cx="9144000" cy="5143500"/><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships><Relationship Id="rId1" Target="slides/slide1.xml"/></Relationships>"#,
        ),
        ("ppt/slides/slide1.xml", slide.as_str()),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            r#"<Relationships><Relationship Id="rId9" Target="../charts/chart1.xml"/></Relationships>"#,
        ),
        ("ppt/charts/chart1.xml", chart_xml),
        (
            "ppt/theme/theme1.xml",
            r#"<a:theme xmlns:a="a" name="T"><a:themeElements><a:clrScheme name="C"><a:accent1><a:srgbClr val="2255AA"/></a:accent1></a:clrScheme></a:themeElements></a:theme>"#,
        ),
    ];
    import_parts(&parts)
}

fn import_parts(parts: &[(&str, &str)]) -> Imported {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (path, text) in parts {
        zip.start_file(*path, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    import_pptx(&bytes, "Deck").expect("import success")
}

/// Wrap plot groups in a chart part. `after` follows the plot area.
fn part(plots: &str, after: &str) -> String {
    format!(
        r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:plotArea>{plots}</c:plotArea>{after}</c:chart></c:chartSpace>"#
    )
}

fn points(values: &[&str]) -> String {
    let mut out = format!(r#"<c:ptCount val="{}"/>"#, values.len());
    for (index, value) in values.iter().enumerate() {
        if !value.is_empty() {
            out.push_str(&format!(r#"<c:pt idx="{index}"><c:v>{value}</c:v></c:pt>"#));
        }
    }
    out
}

fn series(name: &str, values: &[&str], extra: &str) -> String {
    let names = points(&["North", "South", "East"]);
    let values = points(values);
    format!(
        r#"<c:ser><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>{extra}<c:cat><c:strRef><c:strCache>{names}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:formatCode>General</c:formatCode>{values}</c:numCache></c:numRef></c:val></c:ser>"#
    )
}

fn object(imported: &Imported) -> &Object {
    let slide = &imported.course.scenes[0].slides[0];
    slide.object("chart1").expect("imported chart").0
}

/// What the tests look at in an imported chart.
struct Shown<'a> {
    chart: ChartKind,
    title: Option<&'a str>,
    categories: &'a [String],
    series: &'a [ChartSeries],
    legend: ChartLegendPosition,
    show_values: bool,
    number_format: ChartNumberFormat,
    bounds: (Option<f64>, Option<f64>),
    font: Option<&'a str>,
    text_size: Option<f32>,
    text_color: Option<&'a str>,
}

fn chart(imported: &Imported) -> Shown<'_> {
    match &object(imported).kind {
        ObjectKind::Chart {
            chart_kind,
            title,
            categories,
            series,
            legend,
            show_values,
            number_format,
            min,
            max,
            font,
            text_size,
            text_color,
            ..
        } => Shown {
            chart: *chart_kind,
            title: title.as_deref(),
            categories,
            series,
            legend: *legend,
            show_values: *show_values,
            number_format: *number_format,
            bounds: (*min, *max),
            font: font.as_deref(),
            text_size: *text_size,
            text_color: text_color.as_ref().map(|color| color.0.as_str()),
        },
        other => panic!("expected a chart, got {other:?}"),
    }
}

fn notes(imported: &Imported, kind: SkipKind) -> Vec<&str> {
    imported
        .report
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| item.note.as_str())
        .collect()
}

#[test]
fn a_column_chart_keeps_its_data_and_words() {
    let red = r#"<c:spPr><a:solidFill><a:srgbClr val="AA2211"/></a:solidFill></c:spPr>"#;
    let plots = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}{}<c:dLbls><c:showVal val="1"/><c:showPercent val="0"/></c:dLbls></c:barChart>"#,
        series("2025", &["1.5", "", "-3"], red),
        series("2026", &["2", "#N/A", "4e2"], ""),
    );
    let after = r#"<c:legend><c:legendPos val="t"/></c:legend><c:title><c:tx><c:rich><a:p><a:r><a:t>Sales </a:t></a:r><a:r><a:t>by region</a:t></a:r></a:p></c:rich></c:tx></c:title>"#;
    let imported = import(&part(&plots, after));
    let chart = chart(&imported);
    assert_eq!(chart.chart, ChartKind::Column);
    assert_eq!(chart.title, Some("Sales by region"));
    assert_eq!(chart.categories, ["North", "South", "East"]);
    assert_eq!(chart.series[0].name, "2025");
    assert_eq!(chart.series[0].values, [Some(1.5), None, Some(-3.0)]);
    assert_eq!(chart.series[1].values, [Some(2.0), None, Some(400.0)]);
    assert_eq!(chart.series[0].color.as_ref().unwrap().0, "#AA2211");
    assert_eq!(chart.legend, ChartLegendPosition::Top);
    assert!(chart.show_values);
    let object = object(&imported);
    assert_eq!(object.name, "Results");
    assert_eq!(object.description.as_deref(), Some("Results by quarter"));
    assert!(imported.report.items.is_empty(), "{:?}", imported.report);
    assert!(imported.course.is_playable());
}

#[test]
fn a_bar_chart_keeps_its_order_from_top_to_bottom() {
    let bars = format!(
        r#"<c:barChart><c:barDir val="bar"/>{}</c:barChart>"#,
        series("A", &["1", "2"], "")
    );
    let imported = import(&part(&bars, ""));
    assert_eq!(chart(&imported).chart, ChartKind::Bar);
    assert_eq!(chart(&imported).categories, ["East", "South", "North"]);
    assert_eq!(
        chart(&imported).series[0].values,
        [None, Some(2.0), Some(1.0)]
    );
    assert_eq!(chart(&imported).legend, ChartLegendPosition::None);

    let axis = r#"<c:catAx><c:scaling><c:orientation val="maxMin"/></c:scaling></c:catAx>"#;
    let imported = import(&part(&format!("{bars}{axis}"), ""));
    assert_eq!(chart(&imported).categories, ["North", "South", "East"]);
}

#[test]
fn combined_and_3d_charts_are_simplified_and_reported() {
    let plots = format!(
        r#"<c:bar3DChart><c:barDir val="col"/><c:grouping val="percentStacked"/>{}</c:bar3DChart><c:lineChart><c:grouping val="standard"/>{}</c:lineChart><c:scatterChart/><c:valAx/><c:valAx/>"#,
        series("A", &["1", "2", "3"], ""),
        series("B", &["4", "5", "6"], ""),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(chart(&imported).chart, ChartKind::Column);
    assert_eq!(chart(&imported).series.len(), 2);
    let notes = notes(&imported, SkipKind::SimplifiedChart);
    assert_eq!(notes.len(), 1);
    for part in [
        "Results",
        "3-D",
        "side by side",
        "combined",
        "one axis",
        "left out (scatter chart)",
    ] {
        assert!(notes[0].contains(part), "{part}: {}", notes[0]);
    }
    let summary = imported.report.summary_window_text();
    assert!(
        summary.contains("1 simplified chart on slide 1"),
        "{summary}"
    );
}

#[test]
fn a_ring_keeps_its_first_series_and_an_automatic_title() {
    let plots = format!(
        r#"<c:doughnutChart>{}{}</c:doughnutChart>"#,
        series(
            "Share",
            &["5", "3", "2"],
            r#"<c:dLbls><c:showVal val="1"/><c:showPercent/></c:dLbls>"#
        ),
        series("Other", &["1", "1", "1"], ""),
    );
    let imported = import(&part(&plots, "<c:title/>"));
    let chart = chart(&imported);
    assert_eq!(chart.chart, ChartKind::Doughnut);
    assert_eq!(chart.series.len(), 1);
    assert_eq!(
        chart.title,
        Some("Share"),
        "an automatic title is the series name"
    );
    assert!(chart.show_values);
    assert!(notes(&imported, SkipKind::SimplifiedChart)[0].contains("first series"));
}

#[test]
fn stored_days_become_dates() {
    let plots = format!(
        r#"<c:lineChart><c:ser><c:cat><c:numRef><c:numCache><c:formatCode>d\-mmm</c:formatCode>{}</c:numCache></c:numRef></c:cat><c:val><c:numLit>{}</c:numLit></c:val></c:ser></c:lineChart>"#,
        points(&["45292", "45351", "45352.5", "61"]),
        points(&["1", "2", "3", "4"]),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(
        chart(&imported).categories,
        ["1-Jan", "29-Feb", "1-Mar", "1-Mar"]
    );
    // The same days counted from 1904.
    let plots = format!(
        r#"<c:lineChart><c:ser><c:cat><c:numRef><c:numCache><c:formatCode>yyyy</c:formatCode>{}</c:numCache></c:numRef></c:cat><c:val><c:numLit>{}</c:numLit></c:val></c:ser></c:lineChart>"#,
        points(&["43830", "0"]),
        points(&["1", "2"]),
    );
    let xml = part(&plots, "").replace("<c:chart>", r#"<c:date1904 val="1"/><c:chart>"#);
    assert_eq!(chart(&import(&xml)).categories, ["2024", "1904"]);
}

#[test]
fn a_chart_without_a_counterpart_or_data_is_skipped_and_reported() {
    let broken = "<c:chartSpace><c:chart>".to_owned();
    for xml in [
        part("<c:scatterChart/>", ""),
        part("<c:barChart/>", ""),
        part(
            &format!("<c:barChart>{}</c:barChart>", series("A", &["x"], "")),
            "",
        ),
        broken,
    ] {
        let imported = import(&xml);
        assert_eq!(notes(&imported, SkipKind::Chart).len(), 1, "{xml}");
        let slide = &imported.course.scenes[0].slides[0];
        assert!(slide.object("chart1").is_none(), "{xml}");
    }
}

#[test]
fn hostile_sizes_stay_within_the_limits() {
    let mut many = String::new();
    for index in 0..20 {
        many.push_str(&series(&format!("S{index}"), &["1", "2", "3"], ""));
    }
    let huge = r#"<c:ser><c:val><c:numRef><c:numCache><c:ptCount val="18446744073709551615"/><c:pt idx="0"><c:v>1e999</c:v></c:pt><c:pt idx="1"><c:v>inf</c:v></c:pt><c:pt idx="2"><c:v>7</c:v></c:pt><c:pt idx="18446744073709551615"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"#;
    let imported = import(&part(
        &format!("<c:lineChart>{huge}{many}</c:lineChart>"),
        "",
    ));
    let chart = chart(&imported);
    assert_eq!(chart.series.len(), 12);
    assert_eq!(chart.categories.len(), 100);
    assert_eq!(chart.categories[0], "North");
    assert_eq!(chart.categories[99], "100");
    assert_eq!(chart.series[0].values[..3], [None, None, Some(7.0)]);
    assert!(chart.series.iter().all(|one| one.values.len() == 100));
    let note = notes(&imported, SkipKind::SimplifiedChart)[0];
    for part in ["series trimmed to 12", "categories trimmed to 100"] {
        assert!(note.contains(part), "{part}: {note}");
    }
    assert!(imported.course.is_playable());
}

#[test]
fn percentages_are_scaled_without_rounding() {
    let plots = format!(
        r#"<c:barChart><c:barDir val="col"/>{}{}</c:barChart>"#,
        series("Share", &["0.25", "0.07", "1"], "").replace("General", "0.0%"),
        series("Count", &["0.25", "7", "1"], "").replace("General", r#"0"%""#),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(
        chart(&imported).series[0].values,
        [Some(25.0), Some(7.0), Some(100.0)]
    );
    assert_eq!(chart(&imported).series[1].values[0], Some(0.25));
    assert_eq!(chart(&imported).number_format, ChartNumberFormat::Percent);
    assert!(notes(&imported, SkipKind::SimplifiedChart)[0].contains("all numbers are written"));

    // An escaped, spacing or repeated sign does not scale; one after it does.
    for (format, value) in [
        (r"0\%", 25.0),
        ("0.0_%", 25.0),
        ("0*%", 25.0),
        (r"0\ %", 2500.0),
    ] {
        let plots = format!(
            r#"<c:barChart><c:barDir val="col"/>{}</c:barChart>"#,
            series("Share", &["25"], "").replace("General", format),
        );
        let imported = import(&part(&plots, ""));
        assert_eq!(
            chart(&imported).series[0].values[0],
            Some(value),
            "{format}"
        );
    }
}

#[test]
fn category_levels_are_joined_from_the_outside() {
    let plots = format!(
        r#"<c:barChart><c:ser><c:cat><c:multiLvlStrRef><c:multiLvlStrCache><c:ptCount val="4"/><c:lvl>{}</c:lvl><c:lvl><c:pt idx="0"><c:v>2025</c:v></c:pt><c:pt idx="2"><c:v>2026</c:v></c:pt></c:lvl></c:multiLvlStrCache></c:multiLvlStrRef></c:cat><c:val><c:numLit>{}</c:numLit></c:val></c:ser></c:barChart>"#,
        points(&["Q1", "Q2", "Q1", "Q2"]).replace(r#"<c:ptCount val="4"/>"#, ""),
        points(&["1", "2", "3", "4"]),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(
        chart(&imported).categories,
        ["2025 Q1", "2025 Q2", "2026 Q1", "2026 Q2"]
    );
}

#[test]
fn hidden_series_own_colours_and_unusual_axes_are_reported() {
    let hidden = "<c:spPr><a:noFill/></c:spPr>";
    let point = r#"<c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="AA2211"/></a:solidFill></c:spPr></c:dPt>"#;
    let plots = format!(
        r#"<c:barChart><c:barDir val="col"/>{}{}</c:barChart><c:catAx><c:scaling><c:orientation val="maxMin"/></c:scaling></c:catAx><c:valAx><c:scaling><c:logBase val="10"/></c:scaling></c:valAx>"#,
        series("Base", &["1", "2", "3"], hidden),
        series("Step", &["1", "2", "3"], point),
    );
    let imported = import(&part(&plots, ""));
    let note = notes(&imported, SkipKind::SimplifiedChart)[0];
    for part in ["hidden", "its own colour", "logarithmic", "reversed"] {
        assert!(note.contains(part), "{part}: {note}");
    }
}

#[test]
fn the_series_of_a_combined_chart_keep_their_order_colours_and_numbers() {
    let line =
        r#"<c:spPr><a:ln><a:solidFill><a:srgbClr val="225588"/></a:solidFill></a:ln></c:spPr>"#;
    let bars = series("Amount", &["10", "20", "30"], r#"<c:order val="1"/>"#);
    let rate = series(
        "Rate",
        &["0.1", "0.2", "0.3"],
        &format!(r#"<c:order val="0"/>{line}"#),
    )
    .replace("General", "0%");
    let axes = r##"<c:valAx><c:axId val="2"/><c:scaling><c:max val="40"/></c:scaling><c:numFmt formatCode="#,##0" sourceLinked="0"/></c:valAx><c:valAx><c:axId val="4"/><c:numFmt formatCode="0%" sourceLinked="0"/></c:valAx>"##;
    let plots = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="stacked"/>{bars}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:lineChart>{rate}<c:axId val="3"/><c:axId val="4"/></c:lineChart>{axes}"#
    );
    let imported = import(&part(&plots, ""));
    let chart = chart(&imported);
    assert_eq!(
        chart.chart,
        ChartKind::Column,
        "a line is no part of a stack"
    );
    assert_eq!(chart.series[0].name, "Rate");
    assert_eq!(chart.series[0].color.as_ref().unwrap().0, "#225588");
    assert_eq!(
        chart.series[0].values,
        [Some(10.0), Some(20.0), Some(30.0)],
        "read with the format of its own axis"
    );
    assert_eq!(chart.series[1].values, [Some(10.0), Some(20.0), Some(30.0)]);
    assert_eq!(chart.bounds, (None, None), "one axis cannot bound both");
    assert!(
        imported.course.is_playable(),
        "{:?}",
        imported.course.validate()
    );
}

#[test]
fn a_flat_counterpart_of_a_3d_chart_keeps_its_stack() {
    let plots = format!(
        r#"<c:bar3DChart><c:barDir val="col"/><c:grouping val="percentStacked"/>{}{}</c:bar3DChart>"#,
        series("A", &["1", "2", "3"], ""),
        series("B", &["4", "5", "6"], ""),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(chart(&imported).chart, ChartKind::ColumnStacked);
    let note = notes(&imported, SkipKind::SimplifiedChart)[0];
    for part in ["3-D", "100%"] {
        assert!(note.contains(part), "{part}: {note}");
    }
}

#[test]
fn the_ends_of_an_axis_in_percent_follow_the_values() {
    let plots = format!(
        r#"<c:barChart><c:barDir val="col"/>{}</c:barChart><c:valAx><c:scaling><c:max val="1"/><c:min val="0"/></c:scaling></c:valAx>"#,
        series("Share", &["0.25", "0.5", "1"], "").replace("General", "0%"),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(chart(&imported).bounds, (Some(0.0), Some(100.0)));
}

#[test]
fn text_settings_come_from_the_chart_and_else_from_the_deck() {
    let plots = format!("<c:barChart>{}</c:barChart>", series("A", &["1"], ""));
    let imported = import(&part(&plots, ""));
    assert_eq!(chart(&imported).font, None, "a deck without fonts");
    assert_eq!(chart(&imported).text_size, None);
    assert_eq!(chart(&imported).text_color, None);

    let text = r#"</c:chart><c:txPr><a:p><a:pPr><a:defRPr sz="1200"><a:solidFill><a:srgbClr val="334455"/></a:solidFill><a:latin typeface="Lora"/></a:defRPr></a:pPr></a:p></c:txPr>"#;
    let imported = import(&part(&plots, "").replace("</c:chart>", text));
    let chart = chart(&imported);
    assert_eq!(chart.font, Some("Lora"));
    assert_eq!(chart.text_color, Some("#334455"));
    assert!(chart.text_size.is_some_and(|size| size > 1.0));
    assert_eq!(imported.report.missing_fonts, ["Lora"]);
}

#[test]
fn a_deleted_label_is_not_shown_and_a_corner_legend_stands_at_the_side() {
    let labels = r#"<c:dLbls><c:delete val="1"/><c:showVal val="1"/></c:dLbls>"#;
    let plots = format!("<c:barChart>{}</c:barChart>", series("A", &["1"], labels));
    let imported = import(&part(
        &plots,
        r#"<c:legend><c:legendPos val="tr"/></c:legend>"#,
    ));
    assert!(!chart(&imported).show_values);
    assert_eq!(chart(&imported).legend, ChartLegendPosition::Right);
}

/// A course refuses a chart on a master, so one on a layout must not stop the import.
#[test]
fn a_chart_on_a_layout_is_left_out_and_reported() {
    let tree = format!(
        r#"<p:cSld xmlns:p="p" xmlns:a="a" xmlns:r="r" xmlns:c="c"><p:spTree>{SLIDE_FRAME}</p:spTree></p:cSld>"#
    );
    let xml = part(
        &format!("<c:barChart>{}</c:barChart>", series("A", &["1"], "")),
        "",
    );
    let layout_type =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
    let slide_rels = format!(
        r#"<Relationships><Relationship Id="rId1" Type="{layout_type}" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#
    );
    let imported = import_parts(&[
        (
            "ppt/presentation.xml",
            r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldSz cx="9144000" cy="5143500"/><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#,
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships><Relationship Id="rId1" Target="slides/slide1.xml"/></Relationships>"#,
        ),
        (
            "ppt/slides/slide1.xml",
            r#"<p:sld xmlns:p="p"><p:cSld><p:spTree/></p:cSld></p:sld>"#,
        ),
        ("ppt/slides/_rels/slide1.xml.rels", &slide_rels),
        (
            "ppt/slideLayouts/slideLayout1.xml",
            &format!(r#"<p:sldLayout xmlns:p="p">{tree}</p:sldLayout>"#),
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            r#"<Relationships><Relationship Id="rId9" Target="../charts/chart1.xml"/></Relationships>"#,
        ),
        ("ppt/charts/chart1.xml", &xml),
    ]);
    let notes = notes(&imported, SkipKind::Chart);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("layout"), "{notes:?}");
}

fn labels(imported: &Imported) -> (Option<ChartSliceLabels>, bool) {
    match &object(imported).kind {
        ObjectKind::Chart {
            slice_labels,
            show_values,
            ..
        } => (*slice_labels, *show_values),
        other => panic!("expected a chart, got {other:?}"),
    }
}

#[test]
fn a_pie_says_what_the_deck_shows_on_its_slices() {
    for (shown, wanted) in [
        ("", (Some(ChartSliceLabels::None), false)),
        (
            r#"<c:showVal val="1"/>"#,
            (Some(ChartSliceLabels::Value), true),
        ),
        (r#"<c:showPercent val="1"/>"#, (None, false)),
        (
            r#"<c:showVal val="1"/><c:showPercent val="1"/>"#,
            (None, true),
        ),
    ] {
        let extra = format!("<c:dLbls>{shown}</c:dLbls>");
        let plots = format!("<c:pieChart>{}</c:pieChart>", series("A", &["1"], &extra));
        assert_eq!(labels(&import(&part(&plots, ""))), wanted, "{shown}");
        // Other charts have no shares to show.
        let plots = plots.replace("pieChart", "barChart");
        let (slices, values) = labels(&import(&part(&plots, "")));
        assert_eq!((slices, values), (None, shown.contains("showVal")));
    }
}

#[test]
fn bold_and_italic_come_from_the_text_of_the_whole_chart() {
    let plots = format!("<c:barChart>{}</c:barChart>", series("A", &["1"], ""));
    let look = |attributes: &str| {
        let text = format!(
            r#"</c:chart><c:txPr><a:p><a:pPr><a:defRPr {attributes}/></a:pPr></a:p></c:txPr>"#
        );
        match &object(&import(&part(&plots, "").replace("</c:chart>", &text))).kind {
            ObjectKind::Chart { bold, italic, .. } => (*bold, *italic),
            other => panic!("expected a chart, got {other:?}"),
        }
    };
    assert_eq!(look(""), (false, false));
    assert_eq!(look(r#"b="1""#), (true, false));
    assert_eq!(look(r#"b="0" i="1""#), (false, true));
}

#[test]
fn only_the_shade_office_picks_itself_is_an_automatic_colour() {
    let fill = |accent: usize, changes: &str| {
        crate::xml_tree::parse_xml_tree(&format!(
            r#"<c:spPr xmlns:c="c" xmlns:a="a"><a:solidFill><a:schemeClr val="accent{accent}">{changes}</a:schemeClr></a:solidFill></c:spPr>"#
        ), "fill", 16)
        .expect("a fill")
    };
    let half = r#"<a:lumMod val="50000"/>"#;
    let seventh = r#"<a:lumMod val="60000"/>"#;
    let thirteenth = r#"<a:lumMod val="80000"/><a:lumOff val="20000"/>"#;
    for (index, accent, changes, automatic) in [
        (0, 1, "", true),
        (5, 6, "", true),
        (0, 1, half, false),
        (1, 1, "", false),
        (0, 1, seventh, false),
        (6, 1, seventh, true),
        (6, 1, half, false),
        (12, 1, thirteenth, true),
        (12, 1, seventh, false),
    ] {
        assert_eq!(
            crate::charts::is_default_color(&fill(accent, changes), index),
            automatic,
            "{index} accent{accent} {changes}"
        );
    }
}

#[test]
fn a_darker_accent_an_author_chose_stays_on_series_and_slices() {
    let darker = r#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="50000"/></a:schemeClr></a:solidFill>"#;
    let on_series = format!("<c:spPr>{darker}</c:spPr>");
    let on_slice = format!(r#"<c:dPt><c:idx val="0"/><c:spPr>{darker}</c:spPr></c:dPt>"#);
    let bars = import(&part(
        &format!(
            r#"<c:barChart><c:barDir val="col"/>{}</c:barChart>"#,
            series("A", &["1", "2", "3"], &on_series)
        ),
        "",
    ));
    assert!(chart(&bars).series[0].color.is_some());
    let pie = import(&part(
        &format!(
            "<c:pieChart>{}</c:pieChart>",
            series("A", &["1", "2", "3"], &on_slice)
        ),
        "",
    ));
    assert!(chart(&pie).series[0].point_colors[0].is_some());
}
