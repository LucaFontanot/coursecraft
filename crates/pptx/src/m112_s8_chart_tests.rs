//! M112 step s8 tests: PowerPoint `c:chart` cached-value import.
//!
//! All fixture `.pptx` archives are synthesized in memory with neutral names.
//! None contain embedded `.xlsx` workbooks; only cached OOXML values are read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write as _;

use coursecraft_course::{ChartKind, ChartLegendPosition, ChartNumberFormat, ObjectKind};

use crate::{SkipKind, import_pptx};

const STD_16_9_CX: u64 = 12_192_000;
const STD_16_9_CY: u64 = 6_858_000;

struct ChartPart<'a> {
    name: &'a str,
    r_id: &'a str,
    rel_target: &'a str,
    zip_path: Option<&'a str>,
    xml: Option<&'a str>,
    external: bool,
    x_emu: i64,
    y_emu: i64,
    cx_emu: i64,
    cy_emu: i64,
}

impl<'a> ChartPart<'a> {
    fn inline(name: &'a str, r_id: &'a str, zip_path: &'a str, xml: &'a str) -> Self {
        let rel_target = zip_path
            .strip_prefix("ppt/")
            .map(|rest| format!("../{rest}"))
            .unwrap_or_else(|| zip_path.to_owned());
        // Leaks avoided by returning owned? Use helper below with explicit rel_target.
        let _ = rel_target;
        Self {
            name,
            r_id,
            rel_target: "",
            zip_path: Some(zip_path),
            xml: Some(xml),
            external: false,
            x_emu: 914_400,
            y_emu: 914_400,
            cx_emu: 6_858_000,
            cy_emu: 3_657_600,
        }
    }
}

fn build_pptx_with_charts(charts: &[ChartPart<'_>], theme_xml: Option<&str>) -> Vec<u8> {
    let mut graphic_frames = String::new();
    let mut rels_entries = String::new();
    for (idx, c) in charts.iter().enumerate() {
        let id_num = idx + 2;
        let rid_attr = if c.r_id.is_empty() {
            String::new()
        } else {
            format!(r#" r:id="{}""#, c.r_id)
        };
        graphic_frames.push_str(&format!(
            r#"
      <p:graphicFrame>
        <p:nvGraphicFramePr>
          <p:cNvPr id="{id_num}" name="{name}"/>
          <p:cNvGraphicFramePr/>
          <p:nvPr/>
        </p:nvGraphicFramePr>
        <p:xfrm>
          <a:off x="{x}" y="{y}"/>
          <a:ext cx="{cx}" cy="{cy}"/>
        </p:xfrm>
        <a:graphic>
          <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
            <c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
                     xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"{rid_attr}/>
          </a:graphicData>
        </a:graphic>
      </p:graphicFrame>"#,
            name = c.name,
            x = c.x_emu,
            y = c.y_emu,
            cx = c.cx_emu,
            cy = c.cy_emu,
        ));
        if !c.r_id.is_empty() {
            let computed_target = if !c.rel_target.is_empty() {
                c.rel_target.to_owned()
            } else if let Some(zp) = c.zip_path {
                if let Some(rest) = zp.strip_prefix("ppt/") {
                    format!("../{rest}")
                } else {
                    zp.to_owned()
                }
            } else {
                String::new()
            };
            if !computed_target.is_empty() {
                let mode = if c.external {
                    r#" TargetMode="External""#
                } else {
                    ""
                };
                rels_entries.push_str(&format!(
                    r#"<Relationship Id="{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="{computed_target}"{mode}/>"#,
                    c.r_id
                ));
            }
        }
    }

    let slide_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>{graphic_frames}
    </p:spTree>
  </p:cSld>
</p:sld>"#
    );

    let slide_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels_entries}</Relationships>"#
    );

    let pres_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst>
  <p:sldSz cx="{STD_16_9_CX}" cy="{STD_16_9_CY}"/>
</p:presentation>"#
    );

    let pres_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;

    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("ppt/presentation.xml", opts).unwrap();
        zip.write_all(pres_xml.as_bytes()).unwrap();
        zip.start_file("ppt/_rels/presentation.xml.rels", opts)
            .unwrap();
        zip.write_all(pres_rels.as_bytes()).unwrap();
        zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
        zip.write_all(slide_xml.as_bytes()).unwrap();
        zip.start_file("ppt/slides/_rels/slide1.xml.rels", opts)
            .unwrap();
        zip.write_all(slide_rels.as_bytes()).unwrap();
        if let Some(theme) = theme_xml {
            zip.start_file("ppt/theme/theme1.xml", opts).unwrap();
            zip.write_all(theme.as_bytes()).unwrap();
        }
        for c in charts {
            if let (Some(zp), Some(xml)) = (c.zip_path, c.xml) {
                zip.start_file(zp, opts).unwrap();
                zip.write_all(xml.as_bytes()).unwrap();
            }
        }
        zip.finish().unwrap();
    }
    buffer.into_inner()
}

fn chart_space(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    {body}
  </c:chart>
</c:chartSpace>"#
    )
}

fn sample_theme_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Neutral">
  <a:themeElements>
    <a:clrScheme name="Neutral">
      <a:dk1><a:srgbClr val="111111"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="333333"/></a:dk2>
      <a:lt2><a:srgbClr val="EEEEEE"/></a:lt2>
      <a:accent1><a:srgbClr val="2255AA"/></a:accent1>
      <a:accent2><a:srgbClr val="CC4422"/></a:accent2>
      <a:accent3><a:srgbClr val="228855"/></a:accent3>
      <a:accent4><a:srgbClr val="AA7722"/></a:accent4>
      <a:accent5><a:srgbClr val="6644AA"/></a:accent5>
      <a:accent6><a:srgbClr val="228899"/></a:accent6>
      <a:hlink><a:srgbClr val="0055CC"/></a:hlink>
      <a:folHlink><a:srgbClr val="552288"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#
}

fn bar_series_xml(idx: usize, name: &str, vals: &[f64], color_hex: Option<&str>) -> String {
    let sp = color_hex
        .map(|hex| {
            format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></c:spPr>"#)
        })
        .unwrap_or_default();
    let pts: String = vals
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:ser>
      <c:idx val="{idx}"/><c:order val="{idx}"/>
      <c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>
      {sp}
      <c:cat><c:strRef><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat>
      <c:val><c:numRef><c:numCache><c:formatCode>#,##0</c:formatCode><c:ptCount val="{n}"/>{pts}</c:numCache></c:numRef></c:val>
    </c:ser>"#,
        n = vals.len()
    )
}

fn assert_chart_kind_and_legend(
    obj: &coursecraft_course::Object,
    exp_kind: ChartKind,
    exp_legend: ChartLegendPosition,
    idx: usize,
) {
    match &obj.kind {
        ObjectKind::Chart {
            chart_kind, legend, ..
        } => {
            assert_eq!(*chart_kind, exp_kind, "chart {idx}");
            assert_eq!(*legend, exp_legend, "chart {idx}");
        }
        other => panic!("expected chart at {idx}, got {other:?}"),
    }
}

#[test]
fn m112_s8_imports_column_bar_stacked_line_pie_doughnut_from_cached_xml() {
    let col_xml = chart_space(&format!(
        r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Sales Summary</a:t></a:r></a:p></c:rich></c:tx></c:title>
        <c:plotArea>
          <c:barChart>
            <c:barDir val="col"/><c:grouping val="clustered"/>
            <c:dLbls><c:showVal val="1"/></c:dLbls>
            {s0}{s1}
          </c:barChart>
          <c:catAx><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Quarter</a:t></a:r></a:p></c:rich></c:tx></c:title></c:catAx>
          <c:valAx><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Units</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx>
        </c:plotArea>
        <c:legend><c:legendPos val="t"/></c:legend>"#,
        s0 = bar_series_xml(0, "Alpha", &[10.0, 20.0], None),
        s1 = bar_series_xml(1, "Beta", &[15.0, 25.0], Some("FF5500")),
    ));
    let col_stack_xml = chart_space(&format!(
        r#"<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="stacked"/>{}</c:barChart></c:plotArea>"#,
        bar_series_xml(0, "S1", &[5.0, 8.0], None)
    ));
    let bar_xml = chart_space(&format!(
        r#"<c:plotArea><c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/>{}</c:barChart></c:plotArea>
        <c:legend/>"#,
        bar_series_xml(0, "S1", &[3.0, 6.0], None)
    ));
    let bar_stack_xml = chart_space(&format!(
        r#"<c:plotArea><c:barChart><c:barDir val="bar"/><c:grouping val="stacked"/>{}</c:barChart></c:plotArea>"#,
        bar_series_xml(0, "S1", &[4.0, 9.0], None)
    ));
    let line_xml = chart_space(
        r#"<c:plotArea>
          <c:lineChart>
            <c:grouping val="standard"/>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Trend</c:v></c:tx>
              <c:spPr><a:ln><a:solidFill><a:schemeClr val="accent3"/></a:solidFill></a:ln></c:spPr>
              <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt></c:strLit></c:cat>
              <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>3.5</c:v></c:pt></c:numLit></c:val>
            </c:ser>
          </c:lineChart>
        </c:plotArea>
        <c:legend><c:legendPos val="b"/></c:legend>"#,
    );
    let pie_xml = chart_space(
        r#"<c:plotArea>
          <c:pieChart>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Share</c:v></c:tx>
              <c:dPt><c:idx val="0"/><c:spPr><a:solidFill><a:srgbClr val="123456"/></a:solidFill></c:spPr></c:dPt>
              <c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:schemeClr val="accent4"/></a:solidFill></c:spPr></c:dPt>
              <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>X</c:v></c:pt><c:pt idx="1"><c:v>Y</c:v></c:pt></c:strLit></c:cat>
              <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>40</c:v></c:pt><c:pt idx="1"><c:v>60</c:v></c:pt></c:numLit></c:val>
            </c:ser>
          </c:pieChart>
        </c:plotArea>
        <c:legend><c:legendPos val="l"/></c:legend>"#,
    );
    let doughnut_xml = chart_space(
        r#"<c:plotArea>
          <c:doughnutChart>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Ring</c:v></c:tx>
              <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>M</c:v></c:pt><c:pt idx="1"><c:v>N</c:v></c:pt></c:strLit></c:cat>
              <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>30</c:v></c:pt><c:pt idx="1"><c:v>70</c:v></c:pt></c:numLit></c:val>
            </c:ser>
          </c:doughnutChart>
        </c:plotArea>"#,
    );

    let parts = [
        ChartPart::inline("Col", "rIdC1", "ppt/charts/chart1.xml", &col_xml),
        ChartPart::inline("ColS", "rIdC2", "ppt/charts/chart2.xml", &col_stack_xml),
        ChartPart::inline("Bar", "rIdC3", "ppt/charts/chart3.xml", &bar_xml),
        ChartPart::inline("BarS", "rIdC4", "ppt/charts/chart4.xml", &bar_stack_xml),
        ChartPart::inline("Line", "rIdC5", "ppt/charts/chart5.xml", &line_xml),
        ChartPart::inline("Pie", "rIdC6", "ppt/charts/chart6.xml", &pie_xml),
        ChartPart::inline("Ring", "rIdC7", "ppt/charts/chart7.xml", &doughnut_xml),
    ];

    let bytes = build_pptx_with_charts(&parts, Some(sample_theme_xml()));
    let res = import_pptx(&bytes, "All Charts").expect("import succeeds");
    assert!(res.course.is_playable(), "{:?}", res.course.validate());
    assert!(
        !res.report.items.iter().any(|i| i.kind == SkipKind::Chart),
        "unexpected chart skips: {:?}",
        res.report.items
    );

    let objs = &res.course.scenes[0].slides[0].objects;
    assert_eq!(objs.len(), 7);

    // Check Column details thoroughly.
    match &objs[0].kind {
        ObjectKind::Chart {
            chart_kind,
            title,
            categories,
            series,
            legend,
            category_axis_title,
            value_axis_title,
            show_values,
            number_format,
            ..
        } => {
            assert_eq!(*chart_kind, ChartKind::Column);
            assert_eq!(title.as_deref(), Some("Sales Summary"));
            assert_eq!(categories, &vec!["Q1".to_owned(), "Q2".to_owned()]);
            assert_eq!(series.len(), 2);
            assert_eq!(series[0].color, None); // accent1, which the first series gets anyway
            assert_eq!(series[1].color.as_ref().unwrap().0, "#FF5500"); // explicit srgbClr
            assert_eq!(*legend, ChartLegendPosition::Top);
            assert_eq!(category_axis_title.as_deref(), Some("Quarter"));
            assert_eq!(value_axis_title.as_deref(), Some("Units"));
            assert!(*show_values);
            assert_eq!(*number_format, ChartNumberFormat::Integer);
        }
        other => panic!("expected Chart, got {other:?}"),
    }

    let expected_kinds = [
        (ChartKind::Column, ChartLegendPosition::Top),
        (ChartKind::ColumnStacked, ChartLegendPosition::None),
        (ChartKind::Bar, ChartLegendPosition::Right),
        (ChartKind::BarStacked, ChartLegendPosition::None),
        (ChartKind::Line, ChartLegendPosition::Bottom),
        (ChartKind::Pie, ChartLegendPosition::Left),
        (ChartKind::Doughnut, ChartLegendPosition::None),
    ];
    for (idx, (exp_kind, exp_legend)) in expected_kinds.iter().enumerate() {
        assert_chart_kind_and_legend(&objs[idx], *exp_kind, *exp_legend, idx);
    }

    // Line picks up <a:ln><a:solidFill><a:schemeClr val="accent3"/>
    if let ObjectKind::Chart { series, .. } = &objs[4].kind {
        assert_eq!(series[0].color.as_ref().unwrap().0, "#228855");
    }
    // Pie reads <c:dPt> slice fills and resolves scheme colours.
    if let ObjectKind::Chart { series, .. } = &objs[5].kind {
        assert_eq!(series[0].point_colors.len(), 2);
        assert_eq!(series[0].point_colors[0].as_ref().unwrap().0, "#123456");
        assert_eq!(series[0].point_colors[1].as_ref().unwrap().0, "#AA7722");
    }
}

#[test]
fn m112_s8_preserves_missing_cached_points_as_none_gaps() {
    let xml = chart_space(
        r#"<c:plotArea>
          <c:barChart>
            <c:barDir val="col"/><c:grouping val="clustered"/>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Gaps</c:v></c:tx>
              <c:cat><c:strRef><c:strCache>
                <c:ptCount val="4"/>
                <c:pt idx="0"><c:v>A</c:v></c:pt>
                <c:pt idx="1"><c:v>B</c:v></c:pt>
                <c:pt idx="2"><c:v>C</c:v></c:pt>
                <c:pt idx="3"><c:v>D</c:v></c:pt>
              </c:strCache></c:strRef></c:cat>
              <c:val><c:numRef><c:numCache>
                <c:ptCount val="4"/>
                <c:pt idx="0"><c:v>10</c:v></c:pt>
                <c:pt idx="2"><c:v>30</c:v></c:pt>
                <c:pt idx="3"><c:v>#N/A</c:v></c:pt>
              </c:numCache></c:numRef></c:val>
            </c:ser>
          </c:barChart>
        </c:plotArea>"#,
    );
    let bytes = build_pptx_with_charts(
        &[ChartPart::inline(
            "GapChart",
            "rIdC1",
            "ppt/charts/chart1.xml",
            &xml,
        )],
        None,
    );
    let res = import_pptx(&bytes, "Gaps").expect("import succeeds");
    assert!(res.course.is_playable(), "{:?}", res.course.validate());
    match &res.course.scenes[0].slides[0].objects[0].kind {
        ObjectKind::Chart { series, .. } => {
            assert_eq!(series[0].values, vec![Some(10.0), None, Some(30.0), None]);
        }
        other => panic!("expected Chart, got {other:?}"),
    }
}

#[test]
fn m112_s8_percent_and_currency_prefix_suffix_formats() {
    let pct_xml = chart_space(
        r#"<c:plotArea>
          <c:barChart>
            <c:barDir val="col"/><c:grouping val="clustered"/>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Rate</c:v></c:tx>
              <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt></c:strLit></c:cat>
              <c:val><c:numRef><c:numCache>
                <c:formatCode>0%</c:formatCode>
                <c:ptCount val="2"/>
                <c:pt idx="0"><c:v>0.75</c:v></c:pt>
                <c:pt idx="1"><c:v>0.2</c:v></c:pt>
              </c:numCache></c:numRef></c:val>
            </c:ser>
          </c:barChart>
        </c:plotArea>"#,
    );
    let curr_xml = chart_space(
        r#"<c:plotArea>
          <c:barChart>
            <c:barDir val="col"/><c:grouping val="clustered"/>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Cost</c:v></c:tx>
              <c:cat><c:strLit><c:ptCount val="1"/><c:pt idx="0"><c:v>Item</c:v></c:pt></c:strLit></c:cat>
              <c:val><c:numRef><c:numCache>
                <c:formatCode>[$₹-4009]#,##0.00</c:formatCode>
                <c:ptCount val="1"/>
                <c:pt idx="0"><c:v>1234.5</c:v></c:pt>
              </c:numCache></c:numRef></c:val>
            </c:ser>
          </c:barChart>
        </c:plotArea>"#,
    );
    let unit_xml = chart_space(
        r#"<c:plotArea>
          <c:barChart>
            <c:barDir val="col"/><c:grouping val="clustered"/>
            <c:ser>
              <c:idx val="0"/><c:order val="0"/>
              <c:tx><c:v>Weight</c:v></c:tx>
              <c:cat><c:strLit><c:ptCount val="1"/><c:pt idx="0"><c:v>Box</c:v></c:pt></c:strLit></c:cat>
              <c:val><c:numRef><c:numCache>
                <c:formatCode>#,##0 "kg"</c:formatCode>
                <c:ptCount val="1"/>
                <c:pt idx="0"><c:v>42</c:v></c:pt>
              </c:numCache></c:numRef></c:val>
            </c:ser>
          </c:barChart>
        </c:plotArea>"#,
    );
    let bytes = build_pptx_with_charts(
        &[
            ChartPart::inline("Pct", "rIdC1", "ppt/charts/chart1.xml", &pct_xml),
            ChartPart::inline("Curr", "rIdC2", "ppt/charts/chart2.xml", &curr_xml),
            ChartPart::inline("Unit", "rIdC3", "ppt/charts/chart3.xml", &unit_xml),
        ],
        None,
    );
    let res = import_pptx(&bytes, "Formats").expect("import succeeds");
    assert!(res.course.is_playable(), "{:?}", res.course.validate());
    let objs = &res.course.scenes[0].slides[0].objects;
    match &objs[0].kind {
        ObjectKind::Chart {
            number_format,
            prefix,
            suffix,
            series,
            ..
        } => {
            assert_eq!(*number_format, ChartNumberFormat::Percent);
            assert_eq!(*prefix, None);
            assert_eq!(*suffix, None);
            assert_eq!(series[0].values, vec![Some(75.0), Some(20.0)]);
        }
        other => panic!("expected Chart, got {other:?}"),
    }
    match &objs[1].kind {
        ObjectKind::Chart {
            number_format,
            prefix,
            suffix,
            ..
        } => {
            assert_eq!(*number_format, ChartNumberFormat::Decimal);
            assert_eq!(prefix.as_deref(), Some("₹"));
            assert_eq!(*suffix, None);
        }
        other => panic!("expected Chart, got {other:?}"),
    }
    match &objs[2].kind {
        ObjectKind::Chart {
            number_format,
            prefix,
            suffix,
            ..
        } => {
            assert_eq!(*number_format, ChartNumberFormat::Integer);
            assert_eq!(*prefix, None);
            assert_eq!(suffix.as_deref(), Some(" kg"));
        }
        other => panic!("expected Chart, got {other:?}"),
    }
}

#[test]
fn m112_s8_axis_min_max_and_bad_bounds_handled_safely() {
    let good_xml = chart_space(&format!(
        r#"<c:plotArea>
          <c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}</c:barChart>
          <c:valAx><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx>
        </c:plotArea>"#,
        bar_series_xml(0, "S1", &[10.0, 20.0], None)
    ));
    let inverted_xml = chart_space(&format!(
        r#"<c:plotArea>
          <c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}</c:barChart>
          <c:valAx><c:scaling><c:min val="50"/><c:max val="10"/></c:scaling></c:valAx>
        </c:plotArea>"#,
        bar_series_xml(0, "S1", &[10.0, 20.0], None)
    ));
    let nan_xml = chart_space(&format!(
        r#"<c:plotArea>
          <c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}</c:barChart>
          <c:valAx><c:scaling><c:min val="NaN"/><c:max val="inf"/></c:scaling></c:valAx>
        </c:plotArea>"#,
        bar_series_xml(0, "S1", &[10.0, 20.0], None)
    ));
    let bytes = build_pptx_with_charts(
        &[
            ChartPart::inline("GoodBounds", "rIdC1", "ppt/charts/chart1.xml", &good_xml),
            ChartPart::inline("BadBounds", "rIdC2", "ppt/charts/chart2.xml", &inverted_xml),
            ChartPart::inline("NanBounds", "rIdC3", "ppt/charts/chart3.xml", &nan_xml),
        ],
        None,
    );
    let res = import_pptx(&bytes, "Bounds").expect("import succeeds");
    assert!(res.course.is_playable(), "{:?}", res.course.validate());
    let objs = &res.course.scenes[0].slides[0].objects;
    if let ObjectKind::Chart { min, max, .. } = &objs[0].kind {
        assert_eq!((*min, *max), (Some(0.0), Some(100.0)));
    }
    if let ObjectKind::Chart { min, max, .. } = &objs[1].kind {
        assert_eq!((*min, *max), (None, None));
    }
    if let ObjectKind::Chart { min, max, .. } = &objs[2].kind {
        assert_eq!((*min, *max), (None, None));
    }
}

#[test]
fn m112_s8_combined_charts_simplified_and_unsupported_charts_skipped_by_name() {
    let combined = chart_space(&format!(
        r#"<c:plotArea>
          <c:barChart><c:barDir val="col"/>{}</c:barChart>
          <c:lineChart><c:grouping val="standard"/></c:lineChart>
        </c:plotArea>"#,
        bar_series_xml(0, "S", &[1.0, 2.0], None)
    ));
    let bar3d = chart_space("<c:plotArea><c:bar3DChart/></c:plotArea>");
    let scatter = chart_space("<c:plotArea><c:scatterChart/></c:plotArea>");
    let radar = chart_space("<c:plotArea><c:radarChart/></c:plotArea>");
    let pct_stacked = chart_space(&format!(
        r#"<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="percentStacked"/>{}</c:barChart></c:plotArea>"#,
        bar_series_xml(0, "S", &[1.0, 2.0], None)
    ));

    let bytes = build_pptx_with_charts(
        &[
            ChartPart::inline("Combo One", "rIdC1", "ppt/charts/chart1.xml", &combined),
            ChartPart::inline("Depth Bars", "rIdC2", "ppt/charts/chart2.xml", &bar3d),
            ChartPart::inline("XY Plot", "rIdC3", "ppt/charts/chart3.xml", &scatter),
            ChartPart::inline("Web Plot", "rIdC4", "ppt/charts/chart4.xml", &radar),
            ChartPart::inline("Full Stack", "rIdC5", "ppt/charts/chart5.xml", &pct_stacked),
        ],
        None,
    );
    let res = import_pptx(&bytes, "Skipped").expect("import succeeds");
    assert!(res.course.is_playable(), "{:?}", res.course.validate());
    let names: Vec<&str> = res.course.scenes[0].slides[0]
        .objects
        .iter()
        .map(|o| o.name.as_str())
        .collect();
    assert_eq!(names, ["Combo One", "Full Stack"]);

    for (kind, expected) in [
        (SkipKind::SimplifiedChart, vec!["Combo One", "Full Stack"]),
        (SkipKind::Chart, vec!["Depth Bars", "XY Plot", "Web Plot"]),
    ] {
        let notes: Vec<&str> = res
            .report
            .items
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| i.note.as_str())
            .collect();
        assert_eq!(notes.len(), expected.len(), "{notes:?}");
        for name in expected {
            assert!(
                notes.iter().any(|n| n.contains(name)),
                "missing {kind} note for '{name}' in {notes:?}"
            );
        }
    }
}

#[test]
fn m112_s8_hostile_chart_xml_caps_and_missing_rel_never_panic() {
    // Build >100 categories and >12 series to verify clamping + validation safety.
    let mut big_series = String::new();
    let cats: String = (0..110)
        .map(|i| format!(r#"<c:pt idx="{i}"><c:v>C{i}</c:v></c:pt>"#))
        .collect();
    let vals: String = (0..110)
        .map(|i| format!(r#"<c:pt idx="{i}"><c:v>{i}</c:v></c:pt>"#))
        .collect();
    for s in 0..15 {
        big_series.push_str(&format!(
            r#"<c:ser>
              <c:idx val="{s}"/><c:order val="{s}"/>
              <c:tx><c:v>S{s}</c:v></c:tx>
              <c:cat><c:strLit><c:ptCount val="110"/>{cats}</c:strLit></c:cat>
              <c:val><c:numLit><c:ptCount val="110"/>{vals}</c:numLit></c:val>
            </c:ser>"#
        ));
    }
    let big_xml = chart_space(&format!(
        r#"<c:plotArea><c:barChart><c:barDir val="col"/>{big_series}</c:barChart></c:plotArea>"#
    ));
    let empty_xml =
        chart_space("<c:plotArea><c:barChart><c:barDir val=\"col\"/></c:barChart></c:plotArea>");
    let malformed = "<c:chartSpace><broken";

    let parts = [
        ChartPart {
            name: "Missing Rel",
            r_id: "rIdMissing",
            rel_target: "",
            zip_path: None,
            xml: None,
            external: false,
            x_emu: 0,
            y_emu: 0,
            cx_emu: 1_000_000,
            cy_emu: 1_000_000,
        },
        ChartPart {
            name: "Traversal",
            r_id: "rIdTrav",
            rel_target: "../../../etc/passwd",
            zip_path: None,
            xml: None,
            external: false,
            x_emu: 0,
            y_emu: 0,
            cx_emu: 1_000_000,
            cy_emu: 1_000_000,
        },
        ChartPart::inline("Empty", "rIdEmpty", "ppt/charts/empty.xml", &empty_xml),
        ChartPart::inline("Broken", "rIdBroken", "ppt/charts/broken.xml", malformed),
        ChartPart::inline("Huge", "rIdHuge", "ppt/charts/huge.xml", &big_xml),
    ];

    let bytes = build_pptx_with_charts(&parts, None);
    let res = import_pptx(&bytes, "Hostile").expect("import succeeds");
    assert!(res.course.is_playable(), "{:?}", res.course.validate());

    let objs = &res.course.scenes[0].slides[0].objects;
    assert_eq!(objs.len(), 1);
    match &objs[0].kind {
        ObjectKind::Chart {
            categories, series, ..
        } => {
            assert_eq!(categories.len(), coursecraft_course::CHART_MAX_CATEGORIES);
            assert_eq!(series.len(), coursecraft_course::CHART_MAX_SERIES);
        }
        other => panic!("expected Chart, got {other:?}"),
    }

    let notes: Vec<&str> = res
        .report
        .items
        .iter()
        .filter(|i| matches!(i.kind, SkipKind::Chart | SkipKind::SimplifiedChart))
        .map(|i| i.note.as_str())
        .collect();
    for expected in ["Missing Rel", "Traversal", "Empty", "Broken", "Huge"] {
        assert!(
            notes.iter().any(|n| n.contains(expected)),
            "expected report note for '{expected}' in {notes:?}"
        );
    }
}
