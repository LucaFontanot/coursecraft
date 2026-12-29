//! Regression tests for PowerPoint charts, animation timeline clamping, fidelity fixture,
//! and hostile archives.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Cursor, Write as _};
use std::path::Path;

use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, Course, Event, MAX_TIMELINE_DURATION_MS,
    ObjectKind, Severity,
};
use coursecraft_pptx::{Limits, PptxError, SkipKind, import_pptx, import_pptx_with_limits};

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    buf.into_inner()
}

const CONTENT_TYPES_MIN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
</Types>"#;

const ROOT_RELS_MIN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const PRES_ONE_SLIDE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

const PRES_RELS_ONE_SLIDE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
</Relationships>"#;

const THEME_XML: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme">
  <a:themeElements>
    <a:clrScheme name="Custom">
      <a:dk1><a:srgbClr val="111111"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="333333"/></a:dk2>
      <a:lt2><a:srgbClr val="EEEEEE"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Custom">
      <a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/></a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>"##;

fn assert_course_valid(course: &Course) {
    let errs: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "validation errors: {errs:#?}");
}

fn single_chart_pptx(chart_xml: &str) -> Vec<u8> {
    let slide_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
       xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:graphicFrame>
        <p:nvGraphicFramePr><p:cNvPr id="2" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
        <p:xfrm><a:off x="457200" y="457200"/><a:ext cx="6000000" cy="4000000"/></p:xfrm>
        <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart r:id="rId1"/>
        </a:graphicData></a:graphic>
      </p:graphicFrame>
    </p:spTree>
  </p:cSld>
</p:sld>"#;
    let slide_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/>
</Relationships>"#;
    build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", slide_rels.as_bytes()),
        ("ppt/charts/chart1.xml", chart_xml.as_bytes()),
    ])
}

#[test]
fn repeating_motion_paths_past_timeline_limit_clamp_validly() {
    let slide_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Box A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="914400" y="914400"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:solidFill><a:srgbClr val="336699"/></a:solidFill>
        </p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Box B"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="3657600" y="914400"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:solidFill><a:srgbClr val="993366"/></a:solidFill>
        </p:spPr>
      </p:sp>
      <p:grpSp>
        <p:nvGrpSpPr><p:cNvPr id="4" name="Group C"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
        <p:grpSpPr>
          <a:xfrm><a:off x="914400" y="2743200"/><a:ext cx="1828800" cy="914400"/>
                  <a:chOff x="914400" y="2743200"/><a:chExt cx="1828800" cy="914400"/></a:xfrm>
        </p:grpSpPr>
        <p:sp>
          <p:nvSpPr><p:cNvPr id="5" name="Member"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
          <p:spPr>
            <a:xfrm><a:off x="914400" y="2743200"/><a:ext cx="914400" cy="914400"/></a:xfrm>
            <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
            <a:solidFill><a:srgbClr val="339966"/></a:solidFill>
          </p:spPr>
        </p:sp>
      </p:grpSp>
    </p:spTree>
  </p:cSld>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" nodeType="tmRoot">
          <p:childTnLst>
            <p:seq>
              <p:cTn id="2" dur="indefinite" nodeType="mainSeq">
                <p:childTnLst>
                  <p:par>
                    <p:cTn id="3" fill="hold">
                      <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                      <p:childTnLst>
                        <p:par>
                          <p:cTn id="4" presetID="1" presetClass="path" presetSubtype="0" nodeType="afterEffect" repeatCount="1000000">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animMotion origin="layout" path="M 0 0 L 0.2 0 E" pathEditMode="relative">
                                <p:cBhvr>
                                  <p:cTn id="5" dur="60000" fill="hold"/>
                                  <p:tgtEl><p:spTgt spid="2"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animMotion>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                        <p:par>
                          <p:cTn id="6" presetID="1" presetClass="path" presetSubtype="0" nodeType="afterEffect" repeatCount="1000000">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animMotion origin="layout" path="M 0 0 L 0 0.2 E" pathEditMode="relative">
                                <p:cBhvr>
                                  <p:cTn id="7" dur="60000" fill="hold"/>
                                  <p:tgtEl><p:spTgt spid="2"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animMotion>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                        <p:par>
                          <p:cTn id="8" presetID="10" presetClass="entr" presetSubtype="0" nodeType="afterEffect">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animEffect transition="in" filter="fade">
                                <p:cBhvr>
                                  <p:cTn id="9" dur="500"/>
                                  <p:tgtEl><p:spTgt spid="3"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animEffect>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                        <p:par>
                          <p:cTn id="10" presetID="10" presetClass="exit" presetSubtype="0" nodeType="afterEffect">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animEffect transition="out" filter="fade">
                                <p:cBhvr>
                                  <p:cTn id="11" dur="500"/>
                                  <p:tgtEl><p:spTgt spid="3"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animEffect>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                        <p:par>
                          <p:cTn id="12" presetID="10" presetClass="entr" presetSubtype="0" nodeType="afterEffect">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animEffect transition="in" filter="fade">
                                <p:cBhvr>
                                  <p:cTn id="13" dur="500"/>
                                  <p:tgtEl><p:spTgt spid="4"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animEffect>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                        <p:par>
                          <p:cTn id="14" presetID="10" presetClass="exit" presetSubtype="0" nodeType="afterEffect">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animEffect transition="out" filter="fade">
                                <p:cBhvr>
                                  <p:cTn id="15" dur="500"/>
                                  <p:tgtEl><p:spTgt spid="4"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animEffect>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                        <p:par>
                          <p:cTn id="16" presetID="1" presetClass="path" presetSubtype="0" nodeType="afterEffect">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              <p:animMotion origin="layout" path="M 0 0 L 0.1 0 E" pathEditMode="relative">
                                <p:cBhvr>
                                  <p:cTn id="17" dur="500" fill="hold"/>
                                  <p:tgtEl><p:spTgt spid="2"/></p:tgtEl>
                                </p:cBhvr>
                              </p:animMotion>
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                      </p:childTnLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
            </p:seq>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:tnLst>
  </p:timing>
</p:sld>"#;
    let bytes = build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/theme/theme1.xml", THEME_XML.as_bytes()),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
    ]);
    let imported = import_pptx(&bytes, "RepeatingPaths").unwrap();
    assert_course_valid(&imported.course);
    let slide = &imported.course.scenes[0].slides[0];
    for obj in &slide.objects {
        assert!(obj.timing.start_ms <= MAX_TIMELINE_DURATION_MS);
        if let Some(end) = obj.timing.end_ms {
            assert!(end > obj.timing.start_ms && end <= MAX_TIMELINE_DURATION_MS);
        }
    }
    for trig in &slide.triggers {
        if let Event::TimelineReaches { ms, .. } = trig.when {
            assert!(ms <= MAX_TIMELINE_DURATION_MS);
        }
    }
}

#[test]
fn percent_stacked_charts_keep_raw_values_and_omit_percent_axis() {
    let cases = [
        (
            "column",
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="percentStacked"/>"#,
            "</c:barChart>",
            "General",
            ChartNumberFormat::Auto,
            None,
        ),
        (
            "bar",
            r#"<c:barChart><c:barDir val="bar"/><c:grouping val="percentStacked"/>"#,
            "</c:barChart>",
            "$#,##0",
            ChartNumberFormat::Integer,
            Some("$"),
        ),
        (
            "line",
            r#"<c:lineChart><c:grouping val="percentStacked"/>"#,
            "</c:lineChart>",
            "General",
            ChartNumberFormat::Auto,
            None,
        ),
        (
            "area",
            r#"<c:areaChart><c:grouping val="percentStacked"/>"#,
            "</c:areaChart>",
            "General",
            ChartNumberFormat::Auto,
            None,
        ),
    ];

    for (label, open, close, ser_fmt, expected_fmt, expected_prefix) in cases {
        let chart_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      {open}
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Series A</c:v></c:tx>
          <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numLit><c:formatCode>{ser_fmt}</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt></c:numLit></c:val>
        </c:ser>
        <c:ser>
          <c:idx val="1"/><c:order val="1"/>
          <c:tx><c:v>Series B</c:v></c:tx>
          <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numLit><c:formatCode>{ser_fmt}</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>30</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt></c:numLit></c:val>
        </c:ser>
        <c:axId val="1"/><c:axId val="2"/>
      {close}
      <c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling></c:catAx>
      <c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/><c:min val="0"/><c:max val="1"/></c:scaling><c:numFmt formatCode="0%" sourceLinked="0"/></c:valAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"#
        );
        let imported = import_pptx(&single_chart_pptx(&chart_xml), "PctStacked").unwrap();
        assert_course_valid(&imported.course);
        match &imported.course.scenes[0].slides[0].objects[0].kind {
            ObjectKind::Chart {
                chart_kind,
                series,
                number_format,
                prefix,
                min,
                max,
                ..
            } => {
                assert_eq!(*number_format, expected_fmt, "{label}");
                assert_eq!(prefix.as_deref(), expected_prefix, "{label}");
                assert_eq!((*min, *max), (None, None), "{label}");
                let expected = if *chart_kind == ChartKind::BarStacked {
                    vec![Some(20.0), Some(10.0)]
                } else {
                    vec![Some(10.0), Some(20.0)]
                };
                assert_eq!(series[0].values, expected, "{label}");
            }
            other => panic!("expected chart for {label}, got {other:?}"),
        }
    }
}

#[test]
fn charts_theme_colors_slice_labels_and_hundred_categories() {
    let slide_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
       xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:graphicFrame>
        <p:nvGraphicFramePr><p:cNvPr id="2" name="Pie Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
        <p:xfrm><a:off x="457200" y="457200"/><a:ext cx="4572000" cy="3657600"/></p:xfrm>
        <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart r:id="rId1"/>
        </a:graphicData></a:graphic>
      </p:graphicFrame>
      <p:graphicFrame>
        <p:nvGraphicFramePr><p:cNvPr id="3" name="Big Column Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
        <p:xfrm><a:off x="5486400" y="457200"/><a:ext cx="6000000" cy="5000000"/></p:xfrm>
        <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart r:id="rId2"/>
        </a:graphicData></a:graphic>
      </p:graphicFrame>
    </p:spTree>
  </p:cSld>
</p:sld>"#;

    let slide_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart2.xml"/>
</Relationships>"#;

    let pie_chart = r##"<?xml version="1.0" encoding="UTF-8"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:txPr>
    <a:bodyPr/><a:lstStyle/>
    <a:p><a:pPr><a:defRPr b="1" i="1" sz="1200"><a:latin typeface="+mn-lt"/></a:defRPr></a:pPr></a:p>
  </c:txPr>
  <c:chart>
    <c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Market Share</a:t></a:r></a:p></c:rich></c:tx></c:title>
    <c:plotArea>
      <c:pieChart>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:dPt><c:idx val="0"/><c:spPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></c:spPr></c:dPt>
          <c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="FF00AA"/></a:solidFill></c:spPr></c:dPt>
          <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numLit><c:formatCode>0%</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>0.4</c:v></c:pt><c:pt idx="1"><c:v>0.6</c:v></c:pt></c:numLit></c:val>
        </c:ser>
        <c:dLbls><c:showVal val="1"/><c:showPercent val="1"/></c:dLbls>
      </c:pieChart>
    </c:plotArea>
    <c:legend><c:legendPos val="b"/></c:legend>
  </c:chart>
</c:chartSpace>"##;

    let mut cats = String::new();
    let mut vals = String::new();
    for i in 0..100 {
        cats.push_str(&format!("<c:pt idx=\"{i}\"><c:v>C{i}</c:v></c:pt>"));
        vals.push_str(&format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", i + 1));
    }
    let big_chart = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Revenue</c:v></c:tx>
          <c:spPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></c:spPr>
          <c:cat><c:strLit><c:ptCount val="100"/>{cats}</c:strLit></c:cat>
          <c:val><c:numLit><c:formatCode>$#,##0</c:formatCode><c:ptCount val="100"/>{vals}</c:numLit></c:val>
        </c:ser>
        <c:axId val="1"/><c:axId val="2"/>
      </c:barChart>
      <c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling></c:catAx>
      <c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/><c:min val="0"/><c:max val="120"/></c:scaling></c:valAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"#
    );

    let bytes = build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/theme/theme1.xml", THEME_XML.as_bytes()),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", slide_rels.as_bytes()),
        ("ppt/charts/chart1.xml", pie_chart.as_bytes()),
        ("ppt/charts/chart2.xml", big_chart.as_bytes()),
    ]);
    let imported = import_pptx(&bytes, "Charts").unwrap();
    assert_course_valid(&imported.course);
    let objects = &imported.course.scenes[0].slides[0].objects;
    assert_eq!(objects.len(), 2);

    match &objects[0].kind {
        ObjectKind::Chart {
            chart_kind,
            title,
            legend,
            show_values,
            slice_labels,
            number_format,
            bold,
            italic,
            font,
            series,
            ..
        } => {
            assert_eq!(*chart_kind, ChartKind::Pie);
            assert_eq!(title.as_deref(), Some("Market Share"));
            assert_eq!(*legend, ChartLegendPosition::Bottom);
            assert_eq!(*slice_labels, None);
            assert!(show_values);
            assert_eq!(*number_format, ChartNumberFormat::Percent);
            assert!(*bold && *italic);
            assert_eq!(font.as_deref(), Some("Calibri"));
            assert_eq!(series[0].point_colors.len(), 2);
            assert_eq!(series[0].point_colors[0], None);
            assert!(series[0].point_colors[1].is_some());
            assert_eq!(series[0].values, vec![Some(40.0), Some(60.0)]);
        }
        other => panic!("expected pie chart, got {other:?}"),
    }

    match &objects[1].kind {
        ObjectKind::Chart {
            chart_kind,
            categories,
            series,
            prefix,
            min,
            max,
            ..
        } => {
            assert_eq!(*chart_kind, ChartKind::Column);
            assert_eq!(categories.len(), 100);
            assert_eq!(series[0].color, None);
            assert_eq!(prefix.as_deref(), Some("$"));
            assert_eq!(*min, Some(0.0));
            assert_eq!(*max, Some(120.0));
        }
        other => panic!("expected column chart, got {other:?}"),
    }
}

#[test]
fn fidelity_fixture_imports_validates_and_roundtrips() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fidelity/fidelity.pptx");
    let bytes = std::fs::read(&fixture).expect("fidelity.pptx exists");
    let imported = import_pptx(&bytes, "Fidelity").unwrap();
    assert_course_valid(&imported.course);
    assert_eq!(imported.course.scenes[0].slides.len(), 19);
    let saved = imported.course.to_json().unwrap();
    let reloaded = Course::from_json(&saved).unwrap();
    assert_course_valid(&reloaded);
}

#[test]
fn hostile_archive_traversal_and_deep_xml_handled_safely() {
    let bomb = build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/slides/slide1.xml", &vec![b' '; 2 * 1024 * 1024]),
    ]);
    let tight = Limits {
        max_total_bytes: 256 * 1024,
        ..Limits::default()
    };
    let err = import_pptx_with_limits(&bomb, "Bomb", tight).unwrap_err();
    assert!(matches!(err, PptxError::TooLarge), "{err:?}");

    let slide_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
       xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:graphicFrame>
        <p:nvGraphicFramePr><p:cNvPr id="2" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
        <p:xfrm><a:off x="0" y="0"/><a:ext cx="1000000" cy="1000000"/></p:xfrm>
        <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart r:id="rIdChart"/>
        </a:graphicData></a:graphic>
      </p:graphicFrame>
      <p:pic>
        <p:nvPicPr><p:cNvPr id="3" name="Pic"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>
        <p:blipFill><a:blip r:embed="rIdPic"/></p:blipFill>
        <p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1000000" cy="1000000"/></a:xfrm></p:spPr>
      </p:pic>
    </p:spTree>
  </p:cSld>
  <p:transition><p:fade/></p:transition>
</p:sld>"#;
    let evil_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdChart" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../../../etc/passwd"/>
  <Relationship Id="rIdPic" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../../outside.png"/>
</Relationships>"#;
    let trav = build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", evil_rels.as_bytes()),
        ("outside.png", b"\x89PNG\r\n\x1a\n"),
    ]);
    let imported = import_pptx(&trav, "Traversal").unwrap();
    assert_course_valid(&imported.course);
    assert!(imported.media.is_empty());
    assert!(
        imported
            .report
            .items
            .iter()
            .any(|i| i.kind == SkipKind::Chart)
    );
    assert!(
        imported
            .report
            .items
            .iter()
            .any(|i| i.kind == SkipKind::Transition)
    );

    let mut deep = String::from(
        r#"<?xml version="1.0"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree>"#,
    );
    for _ in 0..300 {
        deep.push_str("<p:grpSp>");
    }
    for _ in 0..300 {
        deep.push_str("</p:grpSp>");
    }
    deep.push_str("</p:spTree></p:cSld></p:sld>");
    let deep_zip = build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/slides/slide1.xml", deep.as_bytes()),
    ]);
    assert!(import_pptx(&deep_zip, "Deep").is_err());

    let bad_utf8 = build_zip(&[
        ("[Content_Types].xml", CONTENT_TYPES_MIN.as_bytes()),
        ("_rels/.rels", ROOT_RELS_MIN.as_bytes()),
        ("ppt/presentation.xml", PRES_ONE_SLIDE.as_bytes()),
        (
            "ppt/_rels/presentation.xml.rels",
            PRES_RELS_ONE_SLIDE.as_bytes(),
        ),
        ("ppt/slides/slide1.xml", &[0xFF, 0xFE, 0x80, 0xC0]),
    ]);
    assert!(import_pptx(&bad_utf8, "BadUtf8").is_err());
}
