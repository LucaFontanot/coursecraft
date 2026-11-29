//! Library icon objects: JSON shape, defaults and validation (course-model.md › Icons).

use crate::{Course, IconBackground, IconBackgroundShape, IconStyle, ObjectKind, Severity};

const HELLO: &str = include_str!("../../../examples/hello-course/course.json");

fn course_with(kind: serde_json::Value) -> Course {
    let mut value: serde_json::Value = serde_json::from_str(HELLO).unwrap();
    value["scenes"][0]["slides"][0]["objects"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "icon1",
            "name": "Icon",
            "kind": kind,
            "frame": { "x": 10.0, "y": 10.0, "w": 48.0, "h": 48.0 }
        }));
    serde_json::from_value(value).unwrap()
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| format!("{}: {}", i.path, i.message))
        .collect()
}

#[test]
fn a_minimal_icon_loads_with_defaults_and_serialises_them_away() {
    let kind: ObjectKind = serde_json::from_value(serde_json::json!({
        "type": "icon", "name": "home", "path": "M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z"
    }))
    .unwrap();
    let ObjectKind::Icon {
        style,
        even_odd,
        fill,
        outline,
        background,
        ..
    } = &kind
    else {
        panic!("expected an icon");
    };
    assert_eq!(*style, IconStyle::Filled);
    assert!(!even_odd);
    assert_eq!(fill.0, "#1F1F1F");
    assert!(outline.is_none() && background.is_none());
    let value = serde_json::to_value(&kind).unwrap();
    assert!(value.get("style").is_none());
    assert!(value.get("even_odd").is_none());
    assert!(value.get("outline").is_none());
    assert!(value.get("background").is_none());
    assert_eq!(value["fill"], "#1F1F1F");
}

#[test]
fn a_full_icon_round_trips() {
    let json = serde_json::json!({
        "type": "icon",
        "name": "arrow_forward",
        "style": "round",
        "path": "M12 4l-1.41 1.41L16.17 11H4v2h12.17l-5.58 5.59L12 20l8-8z",
        "even_odd": true,
        "fill": "#FFFFFF",
        "outline": { "color": "#000000", "width": 1.0, "dash": "solid" },
        "background": { "shape": "rounded", "fill": "#0070C0", "padding": 0.25 }
    });
    let kind: ObjectKind = serde_json::from_value(json.clone()).unwrap();
    let ObjectKind::Icon { background, .. } = &kind else {
        panic!("expected an icon");
    };
    assert_eq!(
        background.as_ref().map(|b| b.shape),
        Some(IconBackgroundShape::Rounded)
    );
    assert_eq!(serde_json::to_value(&kind).unwrap(), json);
    let course = course_with(json);
    assert_eq!(errors(&course), Vec::<String>::new());
}

#[test]
fn background_defaults_to_a_circle_with_padding() {
    let background: IconBackground =
        serde_json::from_value(serde_json::json!({ "fill": "#FFFFFF" })).unwrap();
    assert_eq!(background.shape, IconBackgroundShape::Circle);
    assert!((background.padding - 0.2).abs() < f32::EPSILON);
}

#[test]
fn hostile_icon_fields_are_validation_errors() {
    let cases = [
        (
            serde_json::json!({"type": "icon", "name": "", "path": "M0 0h1z"}),
            "name",
        ),
        (
            serde_json::json!({"type": "icon", "name": "Home!", "path": "M0 0h1z"}),
            "name",
        ),
        (
            serde_json::json!({"type": "icon", "name": "home", "path": ""}),
            "path",
        ),
        (
            serde_json::json!({"type": "icon", "name": "home", "path": "M0 0<script>"}),
            "path",
        ),
        (
            serde_json::json!({"type": "icon", "name": "home", "path": "M0 0h1z", "fill": "red"}),
            "fill",
        ),
        (
            serde_json::json!({"type": "icon", "name": "home", "path": "M0 0h1z",
                "background": {"fill": "#FFFFFF", "padding": 0.9}}),
            "padding",
        ),
        (
            serde_json::json!({"type": "icon", "name": "home", "path": "M0 0h1z",
                "outline": {"color": "#000000", "width": 99.0}}),
            "width",
        ),
    ];
    for (kind, field) in cases {
        let course = course_with(kind.clone());
        let errors = errors(&course);
        assert!(
            errors.iter().any(|e| e.contains(field)),
            "{kind}: expected an error about {field}, got {errors:?}"
        );
    }
    let long = "M0 0".repeat(crate::ICON_MAX_PATH);
    let course = course_with(serde_json::json!({"type": "icon", "name": "home", "path": long}));
    assert!(errors(&course).iter().any(|e| e.contains("path")));
}

#[test]
fn unknown_icon_fields_are_rejected() {
    let parsed: Result<IconBackground, _> =
        serde_json::from_value(serde_json::json!({ "fill": "#FFFFFF", "colour": "#000000" }));
    assert!(parsed.is_err());
}
