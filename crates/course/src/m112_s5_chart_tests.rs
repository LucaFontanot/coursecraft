use crate::{
    AuditSeverity, ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Color, Course,
    Location, Object, ObjectKind, Severity, Theme, ThemeColorSlot, apply_theme,
    chart_default_series_color, check_selection_contrast, find_in_course, format_chart_value,
    is_disallowed_interactive_group_member, object_text_plain, replace_in_target, string_mut,
    used_font_weights,
};

fn sample_chart(chart_kind: ChartKind) -> Object {
    let json = serde_json::json!({
        "id": "chart_1",
        "name": "Quarterly Sales",
        "kind": {
            "type": "chart",
            "chart_kind": chart_kind,
            "title": "Quarterly Sales",
            "categories": ["Q1", "Q2", "Q3", "Q4"],
            "series": [
                { "name": "North", "values": [42.0, null, 68.0, 91.0], "color": "#2F6FEB" },
                { "name": "South", "values": [31.0, 45.0, 52.0, 60.0], "color": "#4F46E5" }
            ],
            "legend": "bottom",
            "category_axis_title": "Quarter",
            "value_axis_title": "Units",
            "show_values": true,
            "number_format": "integer"
        },
        "frame": { "x": 320.0, "y": 170.0, "w": 640.0, "h": 380.0 }
    });
    serde_json::from_value(json).expect("valid chart object")
}

fn course_with_object(obj: Object) -> Course {
    let mut course = Course::from_json(
        &serde_json::json!({
            "schema_version": 1,
            "id": "chart-test",
            "title": "Chart Test",
            "scenes": [{
                "id": "sc1",
                "title": "Scene 1",
                "slides": [{
                    "id": "s1",
                    "title": "Slide 1",
                    "objects": []
                }]
            }]
        })
        .to_string(),
    )
    .expect("valid base course");
    course.scenes[0].slides[0].objects.push(obj);
    course
}

#[test]
fn m112_s5_chart_json_roundtrip_preserves_null_gaps() {
    let course = course_with_object(sample_chart(ChartKind::Column));
    let json = serde_json::to_string(&course).expect("serialize");
    let raw: serde_json::Value = serde_json::from_str(&json).expect("parse json");
    let values = &raw["scenes"][0]["slides"][0]["objects"][0]["kind"]["series"][0]["values"];
    assert_eq!(values, &serde_json::json!([42.0, null, 68.0, 91.0]));

    // Default optional fields are omitted.
    let kind = &raw["scenes"][0]["slides"][0]["objects"][0]["kind"];
    assert!(kind.get("patterns").is_none());
    assert!(kind.get("prefix").is_none());
    assert!(kind.get("suffix").is_none());
    assert!(kind.get("text_size").is_none());
    assert!(kind["series"][0].get("point_colors").is_none());

    let reloaded = Course::from_json(&json).expect("reload");
    let ObjectKind::Chart { series, .. } = &reloaded.scenes[0].slides[0].objects[0].kind else {
        panic!("expected chart");
    };
    assert_eq!(
        series[0].values,
        vec![Some(42.0), None, Some(68.0), Some(91.0)]
    );
    assert_eq!(
        object_text_plain(&reloaded.scenes[0].slides[0].objects[0].kind).as_deref(),
        Some("Quarterly Sales")
    );
}

#[test]
fn m112_s5_chart_format_value_edge_cases() {
    assert_eq!(
        format_chart_value(1250.0, ChartNumberFormat::Integer, Some("$"), None),
        "$1,250"
    );
    assert_eq!(
        format_chart_value(-1250.0, ChartNumberFormat::Integer, Some("₹"), None),
        "-₹1,250"
    );
    assert_eq!(
        format_chart_value(42.5, ChartNumberFormat::Decimal, None, Some(" kg")),
        "42.50 kg"
    );
    assert_eq!(
        format_chart_value(75.0, ChartNumberFormat::Percent, None, None),
        "75%"
    );
    assert_eq!(
        format_chart_value(-0.0, ChartNumberFormat::Integer, Some("€"), None),
        "€0"
    );
    assert_eq!(
        format_chart_value(0.0, ChartNumberFormat::Auto, None, None),
        "0"
    );
    assert_eq!(
        format_chart_value(f64::NAN, ChartNumberFormat::Auto, None, None),
        "\u{2014}"
    );
    assert_eq!(
        format_chart_value(f64::INFINITY, ChartNumberFormat::Auto, None, None),
        "\u{2014}"
    );
    assert_eq!(
        format_chart_value(f64::NEG_INFINITY, ChartNumberFormat::Integer, None, None),
        "\u{2014}"
    );

    let tiny = format_chart_value(0.0000123, ChartNumberFormat::Auto, None, None);
    assert!(
        tiny.contains("e-"),
        "expected scientific notation, got {tiny}"
    );

    let huge = format_chart_value(1.5e12, ChartNumberFormat::Auto, None, None);
    assert!(huge.contains("e12") && huge.len() < 16, "got {huge}");

    let huge_int = format_chart_value(2.5e12, ChartNumberFormat::Integer, None, None);
    assert!(
        huge_int.contains("e12") && huge_int.len() < 16,
        "got {huge_int}"
    );

    let billion_auto = format_chart_value(1.2e9, ChartNumberFormat::Auto, None, None);
    assert!(
        billion_auto.contains("e9") && billion_auto.len() < 16,
        "got {billion_auto}"
    );
}

#[test]
fn m112_s5_chart_validation_caps_finiteness_and_pie_warnings() {
    let base = course_with_object(sample_chart(ChartKind::Column));
    assert!(
        base.validate()
            .iter()
            .all(|i| i.severity != Severity::Error),
        "expected valid chart: {:?}",
        base.validate()
    );

    // 0 categories
    let mut bad = base.clone();
    if let ObjectKind::Chart {
        categories, series, ..
    } = &mut bad.scenes[0].slides[0].objects[0].kind
    {
        categories.clear();
        for s in series {
            s.values.clear();
        }
    }
    assert!(
        bad.validate()
            .iter()
            .any(|i| i.severity == Severity::Error && i.path.contains("categories"))
    );

    // 65 categories
    let mut bad = base.clone();
    if let ObjectKind::Chart {
        categories, series, ..
    } = &mut bad.scenes[0].slides[0].objects[0].kind
    {
        *categories = (0..65).map(|i| format!("C{i}")).collect();
        for s in series {
            s.values = vec![Some(1.0); 65];
        }
    }
    assert!(
        bad.validate()
            .iter()
            .any(|i| i.severity == Severity::Error && i.path.contains("categories"))
    );

    // 0 series
    let mut bad = base.clone();
    if let ObjectKind::Chart { series, .. } = &mut bad.scenes[0].slides[0].objects[0].kind {
        series.clear();
    }
    assert!(
        bad.validate()
            .iter()
            .any(|i| i.severity == Severity::Error && i.path.contains("series"))
    );

    // 13 series
    let mut bad = base.clone();
    if let ObjectKind::Chart { series, .. } = &mut bad.scenes[0].slides[0].objects[0].kind {
        *series = (0..13)
            .map(|i| ChartSeries {
                name: format!("S{i}"),
                values: vec![Some(1.0); 4],
                color: Color("#2F6FEB".into()),
                point_colors: Vec::new(),
            })
            .collect();
    }
    assert!(
        bad.validate()
            .iter()
            .any(|i| i.severity == Severity::Error && i.path.contains("series"))
    );

    // Mismatched value length
    let mut bad = base.clone();
    if let ObjectKind::Chart { series, .. } = &mut bad.scenes[0].slides[0].objects[0].kind {
        series[0].values.pop();
    }
    assert!(
        bad.validate()
            .iter()
            .any(|i| i.severity == Severity::Error && i.path.contains("values"))
    );

    // NaN / Inf values
    let mut bad = base.clone();
    if let ObjectKind::Chart { series, .. } = &mut bad.scenes[0].slides[0].objects[0].kind {
        series[0].values[0] = Some(f64::NAN);
        series[1].values[0] = Some(f64::INFINITY);
    }
    let errs: Vec<_> = bad
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.len() >= 2, "expected NaN and Inf errors: {errs:?}");

    // min >= max
    let mut bad = base.clone();
    if let ObjectKind::Chart { min, max, .. } = &mut bad.scenes[0].slides[0].objects[0].kind {
        *min = Some(100.0);
        *max = Some(50.0);
    }
    assert!(
        bad.validate()
            .iter()
            .any(|i| i.severity == Severity::Error && i.path.contains("max"))
    );

    // Bad color, oversized label, oversized affix, invalid text_size, too many point_colors
    let mut bad = base.clone();
    if let ObjectKind::Chart {
        title,
        prefix,
        suffix,
        text_size,
        text_color,
        background,
        series,
        ..
    } = &mut bad.scenes[0].slides[0].objects[0].kind
    {
        *title = Some("x".repeat(257));
        *prefix = Some("123456789".into());
        *suffix = Some("abcdefghi".into());
        *text_size = Some(-4.0);
        *text_color = Some(Color("not-a-color".into()));
        *background = Some(Color("#ZZZ".into()));
        series[0].point_colors = vec![Color("#112233".into()); 5];
    }
    let issues = bad.validate();
    for needle in [
        "title",
        "prefix",
        "suffix",
        "text_size",
        "text_color",
        "background",
        "point_colors",
    ] {
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.path.contains(needle)),
            "missing error for {needle}: {issues:?}"
        );
    }

    // Pie warnings: negative value and >1 series
    let mut pie = course_with_object(sample_chart(ChartKind::Pie));
    if let ObjectKind::Chart { series, .. } = &mut pie.scenes[0].slides[0].objects[0].kind {
        series[0].values[0] = Some(-5.0);
    }
    let issues = pie.validate();
    assert!(
        issues
            .iter()
            .any(|i| i.severity == Severity::Warning && i.message.contains("negative"))
    );
    assert!(
        issues
            .iter()
            .any(|i| i.severity == Severity::Warning && i.message.contains("first series"))
    );
}

#[test]
fn m112_s5_chart_retheme_contrast_strings_fonts_and_audit() {
    let mut obj = sample_chart(ChartKind::Column);
    if let ObjectKind::Chart {
        series,
        font,
        text_color,
        prefix,
        suffix,
        background,
        ..
    } = &mut obj.kind
    {
        let theme = Theme::default();
        series[0].color = chart_default_series_color(&theme, 0);
        series[0].point_colors = vec![
            chart_default_series_color(&theme, 0),
            chart_default_series_color(&theme, 1),
        ];
        *font = Some("ChartCustomSans".into());
        *text_color = Some(theme.effective_slot(ThemeColorSlot::Text));
        *prefix = Some("₹".into());
        *suffix = Some(" kg".into());
        *background = Some(Color("#FEFEFE".into()));
    }
    let mut course = course_with_object(obj);

    // Disallowed inside interactive groups.
    assert!(is_disallowed_interactive_group_member(
        &course.scenes[0].slides[0].objects[0],
        None
    ));

    // fonts_used picks up chart font.
    let fonts = used_font_weights(&course);
    assert!(
        fonts.iter().any(|(fam, _, _)| fam == "ChartCustomSans"),
        "expected ChartCustomSans in {fonts:?}"
    );

    // strings find & replace works across title, category, series name, prefix, suffix.
    for (needle, replacement) in [
        ("Quarterly", "Annual"),
        ("North", "East"),
        ("Q1", "Jan"),
        ("kg", "pts"),
    ] {
        let (hits, truncated) = find_in_course(&course, needle, false, false);
        assert!(!truncated);
        assert_eq!(hits.len(), 1, "expected 1 hit for {needle}, got {hits:?}");
        let h = &hits[0];
        let loc = Location {
            slide: h.slide.clone(),
            object: h.object.clone(),
            layer: h.layer.clone(),
            field: h.field.clone(),
        };
        let target = string_mut(&mut course, &loc).expect("string target");
        let outcome = replace_in_target(target, needle, replacement, false, false, 4096);
        assert_eq!(outcome.replaced, 1, "expected replacement for {needle}");
    }

    // Retheme recolours series accent, point_colors, and text_color (and contrast fixer keeps text readable on white chart background).
    let mut dark = course.theme.clone();
    dark.background = Color("#111111".into());
    dark.text = Color("#F5F5F5".into());
    dark.accent = Color("#FF6B00".into());
    dark.accent_2 = Some(Color("#00A896".into()));
    let (rethemed, _report) = apply_theme(&course, &dark).expect("apply theme");
    let ObjectKind::Chart {
        title,
        categories,
        series,
        suffix,
        text_color,
        ..
    } = &rethemed.scenes[0].slides[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(title.as_deref(), Some("Annual Sales"));
    assert_eq!(categories[0], "Jan");
    assert_eq!(series[0].name, "East");
    assert_eq!(suffix.as_deref(), Some(" pts"));
    assert_eq!(series[0].color.0, "#FF6B00");
    assert_eq!(series[0].point_colors[0].0, "#FF6B00");
    assert_eq!(series[0].point_colors[1].0, "#00A896");
    // White background on chart forces dark ink back for readability.
    assert_ne!(
        text_color.as_ref().map(|c| c.0.as_str()),
        Some("#F5F5F5"),
        "expected contrast fix on white chart background"
    );

    // Audit checks missing title/description and low contrast.
    let mut unnamed = sample_chart(ChartKind::Pie);
    if let ObjectKind::Chart {
        title,
        text_color,
        background,
        legend,
        ..
    } = &mut unnamed.kind
    {
        *title = None;
        *legend = ChartLegendPosition::None;
        *text_color = Some(Color("#CCCCCC".into()));
        *background = Some(Color("#FEFEFE".into()));
    }
    let audit_course = course_with_object(unnamed);
    let report = audit_course.audit();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.severity == AuditSeverity::Warning
                && f.message.contains("no title or description")),
        "expected missing label warning: {:?}",
        report.findings
    );
    let check =
        check_selection_contrast(&audit_course, &audit_course.scenes[0].slides[0], "chart_1");
    assert_eq!(check.status, crate::ContrastStatus::Fail);
}
