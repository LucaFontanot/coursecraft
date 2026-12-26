//! The courses this server serves, and the addresses that lead to them.
//!
//! Every course sits one folder below the tool's address, so the player's
//! `../lti/score` reaches the server from each of them.

use std::io::{BufReader, Read as _};
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The path segment of the course an older configuration serves.
const FIRST_SEGMENT: &str = "course";
/// What stands before the id of a listed course in its path segment.
const LISTED_PREFIX: &str = "course-";
const MAX_COURSE_JSON_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ID_LEN: usize = 64;

/// One published course.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedCourse {
    segment: String,
    title: String,
    dir: PathBuf,
}

impl ServedCourse {
    /// The course at `/course/`, titled as the package says.
    #[must_use]
    pub fn single(dir: PathBuf) -> Self {
        Self {
            segment: FIRST_SEGMENT.into(),
            title: package_title(&dir).unwrap_or_else(|| "Course".into()),
            dir,
        }
    }

    /// A course at `/course-<id>/`, or `None` when `id` is not 1 to 64
    /// lowercase letters, digits and hyphens.
    #[must_use]
    pub fn listed(id: &str, title: Option<&str>, dir: PathBuf) -> Option<Self> {
        let valid = !id.is_empty()
            && id.len() <= MAX_ID_LEN
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        valid.then(|| Self {
            segment: format!("{LISTED_PREFIX}{id}"),
            title: title
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_string)
                .or_else(|| package_title(&dir))
                .unwrap_or_else(|| id.to_string()),
            dir,
        })
    }

    /// The path segment, which also names the course in stored results.
    #[must_use]
    pub fn segment(&self) -> &str {
        &self.segment
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The public address of the course's first page.
    #[must_use]
    pub fn url(&self, tool_url: &str) -> String {
        format!(
            "{}/{}/index.html",
            tool_url.trim_end_matches('/'),
            self.segment
        )
    }

    /// The session cookie of this course. Each course has its own, so two
    /// courses open in one browser keep their own launches.
    #[must_use]
    pub fn cookie_name(&self) -> String {
        let suffix = self.segment.strip_prefix(FIRST_SEGMENT).unwrap_or_default();
        format!("cc_lti{suffix}")
    }
}

/// Split `/course-x/file` into its course and the path inside it.
pub(crate) fn course_for_path<'a>(
    courses: &'a [ServedCourse],
    path: &'a str,
) -> Option<(&'a ServedCourse, &'a str)> {
    let path = path.strip_prefix('/')?;
    let (segment, file) = path.split_once('/').unwrap_or((path, ""));
    Some((by_segment(courses, segment)?, file))
}

pub(crate) fn by_segment<'a>(
    courses: &'a [ServedCourse],
    segment: &str,
) -> Option<&'a ServedCourse> {
    courses.iter().find(|course| course.segment == segment)
}

/// The course a signed launch asks for.
///
/// An address that names no course opens the first one, as a server with one
/// course always did. An address of a course that is not served gives `None`.
pub(crate) fn course_for_target<'a>(
    courses: &'a [ServedCourse],
    tool_url: &str,
    target: &str,
) -> Option<&'a ServedCourse> {
    let segment = target
        .strip_prefix(tool_url.trim_end_matches('/'))
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or_default();
    match by_segment(courses, segment) {
        Some(course) => Some(course),
        None if segment.starts_with(LISTED_PREFIX) => None,
        None => courses.first(),
    }
}

/// The title inside a published package.
fn package_title(dir: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Titled {
        title: String,
    }
    let file = std::fs::File::open(dir.join("course.json")).ok()?;
    let reader = BufReader::new(file.take(MAX_COURSE_JSON_BYTES));
    let title = serde_json::from_reader::<_, Titled>(reader).ok()?.title;
    let title = title.trim();
    (!title.is_empty()).then(|| title.to_string())
}
