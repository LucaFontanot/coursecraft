//! M112 f8 regression tests: hostile PowerPoint chart scaling bounds (#12),
//! escaped/quoted date separators (#13), and catAx date/time formats + hostile formatCode (#14).

use std::io::Write as _;

use coursecraft_course::ObjectKind;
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

fn bar_chart_with_scaling(min: &str, max: &str, format_code: &str) -> String {
    format!(
        r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>S</c:v></c:tx>
          <c:cat><c:strLit><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>{format_code}</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>10</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:valAx>
        <c:scaling><c:min val="{min}"/><c:max val="{max}"/></c:scaling>
      </c:valAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##
    )
}

#[test]
fn m112_f8_12_hostile_scaling_bounds_stay_valid() {
    // (a) Out-of-range min/max beyond CHART_MAX_AXIS_BOUND are cleared.
    let huge = bar_chart_with_scaling("1e300", "2e300", "#,##0");
    let imported = import_pptx(&build_pptx(&huge), "HugeBounds").expect("import");
    let ObjectKind::Chart { min, max, .. } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(*min, None);
    assert_eq!(*max, None);
    let errors: Vec<_> = imported
        .course
        .validate()
        .into_iter()
        .filter(|i| i.severity == coursecraft_course::Severity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected validation errors: {errors:?}"
    );

    // (b) 110 scale commas underflow both min=1 and max=2 to 0.0 -> both cleared.
    let commas = ",".repeat(110);
    let underflow = bar_chart_with_scaling("1", "2", &format!("0{commas}"));
    let imported = import_pptx(&build_pptx(&underflow), "UnderflowBounds").expect("import");
    let ObjectKind::Chart { min, max, .. } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(*min, None);
    assert_eq!(*max, None);
    let errors: Vec<_> = imported
        .course
        .validate()
        .into_iter()
        .filter(|i| i.severity == coursecraft_course::Severity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected validation errors: {errors:?}"
    );
}

#[test]
fn m112_f8_13_escaped_and_quoted_date_separators_preserved() {
    for (fmt_xml, expected) in [
        (r#"mmm\-yy"#, "Jan-23"),
        (r#"d\-mmm\-yy"#, "1-Jan-23"),
        (r#"m\/d\/yyyy"#, "1/1/2023"),
        (r#"d&quot;-&quot;mmm&quot;-&quot;yy"#, "1-Jan-23"),
        (r#"d&quot; day &quot;mmm"#, "2023-01-01"),
    ] {
        let chart_xml = format!(
            r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      <c:lineChart>
        <c:grouping val="standard"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>S</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>{fmt_xml}</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>44927</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:lineChart>
      <c:dateAx><c:numFmt formatCode="{fmt_xml}" sourceLinked="0"/></c:dateAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##
        );
        let imported = import_pptx(&build_pptx(&chart_xml), "EscSep").expect("import");
        let ObjectKind::Chart { categories, .. } =
            &imported.course.scenes[0].slides[0].objects[0].kind
        else {
            panic!("expected chart");
        };
        assert_eq!(categories, &vec![expected], "format {fmt_xml}");
    }
}

#[test]
fn m112_f8_14_cat_ax_date_and_time_formats_and_long_format_code() {
    // (a) catAx/numFmt date format over General cache.
    let cat_date = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>S</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>General</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>44927</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:catAx><c:numFmt formatCode="mmm-yy" sourceLinked="0"/></c:catAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##;
    let imported = import_pptx(&build_pptx(cat_date), "CatAxDate").expect("import");
    let ObjectKind::Chart { categories, .. } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(categories, &vec!["Jan-23"]);

    // (b) Time-only formats hh:mm and h:mm:ss on catAx format 0.5 as "12:00".
    for time_fmt in ["hh:mm", "h:mm:ss"] {
        let cat_time = format!(
            r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/><c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>S</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>{time_fmt}</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>0.5</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:catAx><c:numFmt formatCode="{time_fmt}" sourceLinked="0"/></c:catAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##
        );
        let imported = import_pptx(&build_pptx(&cat_time), "CatAxTime").expect("import");
        let ObjectKind::Chart { categories, .. } =
            &imported.course.scenes[0].slides[0].objects[0].kind
        else {
            panic!("expected chart");
        };
        assert_eq!(categories, &vec!["12:00"], "time format {time_fmt}");
    }

    // (c) Hostile 100 KB formatCode falls back cleanly to yyyy-mm-dd without huge expansion.
    let long_fmt = "mmmm ".repeat(20_000);
    let huge_fmt_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <c:chart>
    <c:plotArea>
      <c:lineChart>
        <c:grouping val="standard"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>S</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>{long_fmt}</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>44927</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:formatCode>#,##0</c:formatCode>
            <c:ptCount val="1"/>
            <c:pt idx="0"><c:v>5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:lineChart>
      <c:dateAx><c:numFmt formatCode="{long_fmt}" sourceLinked="0"/></c:dateAx>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"##
    );
    let imported = import_pptx(&build_pptx(&huge_fmt_xml), "HugeFmt").expect("import");
    let ObjectKind::Chart { categories, .. } = &imported.course.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(categories, &vec!["2023-01-01"]);
}
