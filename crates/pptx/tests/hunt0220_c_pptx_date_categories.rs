//! Hunt 0220 area C: PowerPoint date-axis chart categories imported as serial numbers.

use std::io::Write as _;

use coursecraft_course::ObjectKind;
use coursecraft_pptx::{SkipKind, import_pptx};

fn build_pptx(chart_xml: &str) -> Vec<u8> {
    let slide_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    <p:graphicFrame>
      <p:nvGraphicFramePr><p:cNvPr id="2" name="Monthly Visits"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
      <p:xfrm><a:off x="914400" y="914400"/><a:ext cx="6858000" cy="3657600"/></p:xfrm>
      <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
        <c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
                 xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rIdC1"/>
      </a:graphicData></a:graphic>
    </p:graphicFrame>
  </p:spTree></p:cSld>
</p:sld>"#;
    let slide_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdC1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/>
</Relationships>"#;
    let pres_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;
    let pres_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;

    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (path, bytes) in [
            ("ppt/presentation.xml", pres_xml.as_bytes()),
            ("ppt/_rels/presentation.xml.rels", pres_rels.as_bytes()),
            ("ppt/slides/slide1.xml", slide_xml.as_bytes()),
            ("ppt/slides/_rels/slide1.xml.rels", slide_rels.as_bytes()),
            ("ppt/charts/chart1.xml", chart_xml.as_bytes()),
        ] {
            zip.start_file(path, opts).expect("zip");
            zip.write_all(bytes).expect("write");
        }
        zip.finish().expect("finish");
    }
    buf.into_inner()
}

#[test]
fn hunt0220_c_pptx_date_categories_imported_as_serial_numbers() {
    let chart_xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Visits</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>mmm-yy</c:formatCode>
            <c:ptCount val="2"/>
            <c:pt idx="0"><c:v>44927</c:v></c:pt>
            <c:pt idx="1"><c:v>44958</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0</c:formatCode>
            <c:ptCount val="2"/>
            <c:pt idx="0"><c:v>10</c:v></c:pt>
            <c:pt idx="1"><c:v>20</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:dateAx><c:numFmt formatCode="mmm-yy" sourceLinked="0"/></c:dateAx>
      <c:valAx><c:numFmt formatCode="#,##0" sourceLinked="0"/></c:valAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##;
    let bytes = build_pptx(chart_xml);
    let imported = import_pptx(&bytes, "Dates").expect("import");
    let skipped = imported
        .report
        .items
        .iter()
        .any(|i| i.kind == SkipKind::Chart);
    if let Some(chart) = imported.course.scenes[0].slides[0]
        .objects
        .iter()
        .find(|o| matches!(o.kind, ObjectKind::Chart { .. }))
    {
        let ObjectKind::Chart { categories, .. } = &chart.kind else {
            unreachable!()
        };
        assert!(
            !categories.iter().any(|c| c == "44927" || c == "44958"),
            "date-axis categories imported as Excel serial numbers: {categories:?}"
        );
    } else {
        assert!(
            skipped,
            "a chart whose date categories cannot be represented must be reported as skipped"
        );
    }
}

#[test]
fn hunt0220_c_pptx_millions_format_code_scales_wrongly() {
    let chart_xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Revenue</c:v></c:tx>
          <c:cat><c:strLit><c:ptCount val="1"/><c:pt idx="0"><c:v>FY26</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0.0,,"M"</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>123456789</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##;
    let bytes = build_pptx(chart_xml);
    let imported = import_pptx(&bytes, "Millions").expect("import");
    let ObjectKind::Chart {
        number_format,
        prefix,
        suffix,
        series,
        ..
    } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        return; // skipping the scaled format is an acceptable fix too
    };
    let value = series[0].values[0].expect("value");
    let shown = coursecraft_course::format_chart_value(
        value,
        *number_format,
        prefix.as_deref(),
        suffix.as_deref(),
    );
    assert!(
        !(shown.contains("123,456,789") && suffix.as_deref() == Some("M")),
        "formatCode #,##0.0,,\"M\" (millions) displays the raw value with an M suffix: {shown}"
    );
}
