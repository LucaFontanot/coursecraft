//! The released example with charts and completion rules opens, is valid and saves
//! as it was written.

use coursecraft_course::{Course, ObjectKind, Severity, TrackingMode};

const EXAMPLE: &str = include_str!("../../../examples/completion-and-charts/course.json");

#[test]
fn the_example_opens_validates_and_saves_unchanged() {
    let course = Course::from_json(EXAMPLE).expect("the example opens");
    let errors: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");

    assert_eq!(course.tracking.mode, TrackingMode::All);
    assert!(course.tracking.variable.is_some());
    let charts = course
        .slides()
        .flat_map(|slide| &slide.objects)
        .filter(|object| matches!(object.kind, ObjectKind::Chart { .. }))
        .count();
    assert_eq!(charts, 4);

    let saved = course.to_json().expect("the example saves");
    assert!(saved.trim_end() == EXAMPLE.trim_end(), "the text changed");

    // And through a course file.
    let media: Vec<(String, Vec<u8>)> = Vec::new();
    let file = coursecraft_format::save_project(&course, &media).expect("a course file");
    let opened = coursecraft_format::read_course(std::io::Cursor::new(file)).expect("it opens");
    assert_eq!(opened, course);
}
