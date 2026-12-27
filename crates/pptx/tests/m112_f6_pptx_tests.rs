//! M112 f6 regression tests: PowerPoint date categories/series names and scale commas.

use std::io::Write as _;

use coursecraft_course::{ChartNumberFormat, ObjectKind};
use coursecraft_pptx::import_pptx;

fn build_pptx(chart_xml: &str) -> Vec<u8> {
    let slide_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    <p:graphicFrame>
      <p:nvGraphicFramePr><p:cNvPr id="2" name="Test Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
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
fn m112_f6_pptx_date_1900_quirk_time_and_hostile_serials() {
    let chart_xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      <c:lineChart>
        <c:grouping val="standard"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:numRef><c:numCache>
            <c:formatCode>mmmm yyyy</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>44927</c:v></c:pt>
          </c:numCache></c:numRef></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>dd/mm/yyyy</c:formatCode>
            <c:ptCount val="7"/>
            <c:pt idx="0"><c:v>59</c:v></c:pt>
            <c:pt idx="1"><c:v>60</c:v></c:pt>
            <c:pt idx="2"><c:v>61</c:v></c:pt>
            <c:pt idx="3"><c:v>44927.5</c:v></c:pt>
            <c:pt idx="4"><c:v>0.5</c:v></c:pt>
            <c:pt idx="5"><c:v>-5</c:v></c:pt>
            <c:pt idx="6"><c:v>999999999</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>yyyy-mm-dd</c:formatCode>
            <c:ptCount val="7"/>
            <c:pt idx="0"><c:v>44927</c:v></c:pt>
            <c:pt idx="1"><c:v>44928</c:v></c:pt>
            <c:pt idx="2"><c:v>44929</c:v></c:pt>
            <c:pt idx="3"><c:v>44930</c:v></c:pt>
            <c:pt idx="4"><c:v>44931</c:v></c:pt>
            <c:pt idx="5"><c:v>44932</c:v></c:pt>
            <c:pt idx="6"><c:v>44933</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:lineChart>
      <c:dateAx><c:numFmt formatCode="dd/mm/yyyy" sourceLinked="1"/></c:dateAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##;
    let imported = import_pptx(&build_pptx(chart_xml), "Dates1900").expect("import");
    let ObjectKind::Chart {
        categories, series, ..
    } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(series[0].name, "January 2023");
    assert_eq!(
        categories,
        &vec![
            "28/02/1900",
            "29/02/1900",
            "01/03/1900",
            "01/01/2023",
            "12:00",
            "-5",
            "999999999"
        ]
    );
    // Date-formatted values stay numeric.
    assert_eq!(series[0].values[0], Some(44927.0));
}

#[test]
fn m112_f6_pptx_date_1904_and_uncommon_format_fallback() {
    let chart_xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:date1904 val="1"/>
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>S</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>ddd, mmm d, yyyy</c:formatCode>
            <c:ptCount val="2"/>
            <c:pt idx="0"><c:v>0</c:v></c:pt>
            <c:pt idx="1"><c:v>43465</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0</c:formatCode>
            <c:ptCount val="2"/>
            <c:pt idx="0"><c:v>1</c:v></c:pt>
            <c:pt idx="1"><c:v>2</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:dateAx><c:numFmt formatCode="ddd, mmm d, yyyy" sourceLinked="1"/></c:dateAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##;
    let imported = import_pptx(&build_pptx(chart_xml), "Dates1904").expect("import");
    let ObjectKind::Chart { categories, .. } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(categories, &vec!["1904-01-01", "2023-01-01"]);
}

#[test]
fn m112_f6_pptx_scale_commas_scale_values_bounds_and_report() {
    let chart_xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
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
      <c:valAx>
        <c:scaling><c:min val="0"/><c:max val="200000000"/></c:scaling>
      </c:valAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##;
    let imported = import_pptx(&build_pptx(chart_xml), "Scale").expect("import");
    let ObjectKind::Chart {
        number_format,
        suffix,
        series,
        min,
        max,
        ..
    } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(*number_format, ChartNumberFormat::Decimal);
    assert_eq!(suffix.as_deref(), Some("M"));
    let v = series[0].values[0].expect("value");
    assert!((v - 123.456_789).abs() < 1e-6, "got {v}");
    assert_eq!(
        coursecraft_course::format_chart_value(v, *number_format, None, suffix.as_deref()),
        "123.46M"
    );
    assert_eq!(*min, Some(0.0));
    assert_eq!(*max, Some(200.0));
    assert!(
        imported
            .report
            .items
            .iter()
            .any(|i| i.note.contains("values were scaled as shown in PowerPoint")),
        "report should explain scaling: {:?}",
        imported.report.items
    );
}
