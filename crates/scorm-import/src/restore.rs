//! Packages CourseCraft published carry the authored `course.json` and `media/`
//! at their root; restoring reads them back exactly.

use std::collections::HashSet;

use coursecraft_course::{Course, Severity, media_references};

use crate::Imported;
use crate::package::Package;
use crate::report::{ImportKind, ImportReport, Note};

/// What the root `course.json` gave.
pub(crate) enum Restore {
    /// No root `course.json`.
    Absent,
    /// The package's own course, restored.
    Course(Box<Imported>),
    /// A `course.json` that cannot be used; the reason is a note for the report.
    Unusable(String),
}

const COURSE_JSON: &str = "course.json";

pub(crate) fn restore(pkg: &Package) -> Restore {
    let Some(bytes) = pkg.get(COURSE_JSON) else {
        return Restore::Absent;
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Restore::Unusable(
            "course.json is not valid text, so the package was converted.".into(),
        );
    };
    let course = match Course::from_json(text) {
        Ok(c) => c,
        Err(e) => {
            return Restore::Unusable(format!(
                "course.json could not be read ({e}), so the package was converted."
            ));
        }
    };
    if course
        .validate()
        .iter()
        .any(|i| i.severity == Severity::Error)
    {
        return Restore::Unusable(
            "course.json is not a valid course, so the package was converted.".into(),
        );
    }

    let mut media: Vec<(String, Vec<u8>)> = Vec::new();
    let mut notes = Vec::new();
    let mut seen = HashSet::new();
    for r in media_references(&course) {
        if !seen.insert(r.src.clone()) {
            continue;
        }
        if r.src.ends_with('/') {
            let prefix = format!("media/{}", r.src);
            let mut found = false;
            for path in pkg.paths() {
                if let Some(rest) = path.strip_prefix("media/")
                    && path.starts_with(&prefix)
                    && let Some(data) = pkg.get(path)
                {
                    found = true;
                    media.push((rest.to_owned(), data.to_vec()));
                }
            }
            if !found {
                notes.push(missing(&r.src, &r.place));
            }
            continue;
        }
        let key = format!("media/{}", r.src);
        match pkg
            .get(&key)
            .or_else(|| pkg.find(&key).and_then(|p| pkg.get(p)))
        {
            Some(data) => media.push((r.src, data.to_vec())),
            None => notes.push(missing(&r.src, &r.place)),
        }
    }

    let report = ImportReport {
        kind: ImportKind::Restored,
        scorm_version: None,
        slides: course.slides().count(),
        scenes: course.scenes.len(),
        media: media.len(),
        notes,
    };
    Restore::Course(Box::new(Imported {
        course,
        media,
        report,
    }))
}

fn missing(src: &str, place: &str) -> Note {
    Note {
        slide: None,
        detail: format!(
            "{place}: the file {src} is missing from the package; the reference was kept."
        ),
    }
}
