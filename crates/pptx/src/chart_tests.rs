//! Office charts read as chart objects, simplified or skipped with a report.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write as _;

use coursecraft_course::{Chart, ChartLabels, ChartLegend, ChartType, Object, ObjectKind};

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
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (path, text) in parts {
        zip.start_file(path, options).unwrap();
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

fn chart(imported: &Imported) -> &Chart {
    match &object(imported).kind {
        ObjectKind::Chart { chart } => chart,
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
    let slot = r#"<c:spPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></c:spPr>"#;
    let plots = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}{}<c:dLbls><c:showVal val="1"/><c:showPercent val="0"/></c:dLbls></c:barChart>"#,
        series("2025", &["1.5", "", "-3"], red),
        series("2026", &["2", "#N/A", "4e2"], slot),
    );
    let after = r#"<c:legend><c:legendPos val="t"/></c:legend><c:title><c:tx><c:rich><a:p><a:r><a:t>Sales </a:t></a:r><a:r><a:t>by region</a:t></a:r></a:p></c:rich></c:tx></c:title>"#;
    let imported = import(&part(&plots, after));
    let chart = chart(&imported);
    assert_eq!(chart.chart, ChartType::Column);
    assert_eq!(chart.title, "Sales by region");
    assert_eq!(chart.categories, ["North", "South", "East"]);
    assert_eq!(chart.series[0].name, "2025");
    assert_eq!(chart.series[0].values, [Some(1.5), None, Some(-3.0)]);
    assert_eq!(chart.series[1].values, [Some(2.0), None, Some(400.0)]);
    assert_eq!(chart.series[0].color.as_ref().unwrap().0, "#AA2211");
    assert_eq!(chart.series[1].color, None, "a theme slot stays automatic");
    assert_eq!(chart.legend, ChartLegend::Top);
    assert_eq!(chart.labels, ChartLabels::Value);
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
    assert_eq!(chart(&imported).chart, ChartType::Bar);
    assert_eq!(chart(&imported).categories, ["East", "South", "North"]);
    assert_eq!(
        chart(&imported).series[0].values,
        [None, Some(2.0), Some(1.0)]
    );
    assert_eq!(chart(&imported).legend, ChartLegend::None);

    let axis = r#"<c:catAx><c:scaling><c:orientation val="maxMin"/></c:scaling></c:catAx>"#;
    let imported = import(&part(&format!("{bars}{axis}"), ""));
    assert_eq!(chart(&imported).categories, ["North", "South", "East"]);
}

#[test]
fn stacked_3d_and_combined_charts_are_simplified_and_reported() {
    let plots = format!(
        r#"<c:bar3DChart><c:barDir val="col"/><c:grouping val="percentStacked"/>{}</c:bar3DChart><c:lineChart><c:grouping val="standard"/>{}</c:lineChart><c:scatterChart/><c:valAx/><c:valAx/>"#,
        series("A", &["1", "2", "3"], ""),
        series("B", &["4", "5", "6"], ""),
    );
    let imported = import(&part(&plots, ""));
    assert_eq!(chart(&imported).chart, ChartType::Column);
    assert_eq!(chart(&imported).series.len(), 2);
    let notes = notes(&imported, SkipKind::SimplifiedChart);
    assert_eq!(notes.len(), 1);
    for part in [
        "Results", "3-D", "stacked", "combined", "one axis", "left out",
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
fn a_ring_becomes_a_pie_of_its_first_series() {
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
    assert_eq!(chart.chart, ChartType::Pie);
    assert_eq!(chart.series.len(), 1);
    assert_eq!(
        chart.title, "Share",
        "an automatic title is the series name"
    );
    assert_eq!(chart.labels, ChartLabels::Percent);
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
        ["2024-01-01", "2024-02-29", "2024-03-01", "1900-03-01"]
    );
    // The same days counted from 1904.
    let plots = format!(
        r#"<c:lineChart><c:ser><c:cat><c:numRef><c:numCache><c:formatCode>yyyy</c:formatCode>{}</c:numCache></c:numRef></c:cat><c:val><c:numLit>{}</c:numLit></c:val></c:ser></c:lineChart>"#,
        points(&["43830", "0"]),
        points(&["1", "2"]),
    );
    let xml = part(&plots, "").replace("<c:chart>", r#"<c:date1904 val="1"/><c:chart>"#);
    assert_eq!(
        chart(&import(&xml)).categories,
        ["2024-01-01", "1904-01-01"]
    );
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
    let huge = r#"<c:ser><c:val><c:numRef><c:numCache><c:ptCount val="18446744073709551615"/><c:pt idx="0"><c:v>1e300</c:v></c:pt><c:pt idx="1"><c:v>inf</c:v></c:pt><c:pt idx="2"><c:v>7</c:v></c:pt><c:pt idx="18446744073709551615"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"#;
    let imported = import(&part(
        &format!("<c:lineChart>{huge}{many}</c:lineChart>"),
        "",
    ));
    let chart = chart(&imported);
    assert_eq!(chart.series.len(), 12);
    assert_eq!(chart.categories.len(), 100);
    assert_eq!(chart.categories[0], "North");
    assert_eq!(chart.categories[99], "100");
    assert_eq!(chart.series[0].values, [None, None, Some(7.0)]);
    let note = notes(&imported, SkipKind::SimplifiedChart)[0];
    for part in ["12 series", "100 categories", "too large"] {
        assert!(note.contains(part), "{part}: {note}");
    }
    assert!(imported.course.is_playable());
}

#[test]
fn percentages_are_scaled_and_reported() {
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
    assert!(notes(&imported, SkipKind::SimplifiedChart)[0].contains("percentages"));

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
        assert_eq!(chart(&imported).series[0].values, [Some(value)], "{format}");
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
    let legend = r#"<c:legend><c:legendPos val="l"/></c:legend>"#;
    let imported = import(&part(&plots, legend));
    let note = notes(&imported, SkipKind::SimplifiedChart)[0];
    for part in [
        "hidden",
        "its own colour",
        "logarithmic",
        "reversed",
        "legend",
    ] {
        assert!(note.contains(part), "{part}: {note}");
    }
}
