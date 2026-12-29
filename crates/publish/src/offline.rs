//! "Works offline": a service worker beside the launch page keeps the package's own files in
//! the learner's browser, so the course plays on when the connection drops.
//!
//! The worker (`offline.js`) carries the list of files and a hash of the whole build. The
//! launch page names that hash in a meta tag; the player's `loading_guard.js` registers the
//! worker when the tag is there, and removes one an earlier publish left when it is not. A
//! worker serves only the copy of its own build, and drops it as soon as the host sends the
//! launch page of another.

use std::collections::BTreeMap;
use std::sync::Arc;

use coursecraft_course::Course;

use crate::{PackageFile, PackageStandard, PublishError};

/// Where the worker sits: at the package's root, because a worker looks after its own folder.
pub(crate) const WORKER_PATH: &str = "coursecraft-offline.js";
/// The launch page's meta tag naming the build the worker belongs to.
const META_NAME: &str = "coursecraft-offline";
const WORKER: &str = include_str!("offline.js");
/// Read by an LMS, a server or the next publish, never by the page, which names its standard
/// itself. A publish into a folder also writes the marker anew, with the list of its files.
const NOT_KEPT: [&str; 3] = ["cmi5.xml", "tincan.xml", crate::PACKAGE_MARKER];

/// Whether a package of `course` for `standard` works offline.
pub(crate) fn wanted(course: &Course, standard: PackageStandard, for_review: bool) -> bool {
    !for_review
        && !matches!(
            standard,
            PackageStandard::Review | PackageStandard::Cartridge
        )
        && course
            .editor
            .last_publish
            .as_ref()
            .is_some_and(|p| p.offline)
}

/// Add the worker to a finished package (all but its SCORM manifest, which lists it) and name
/// its build in the launch page.
pub(crate) fn add(
    course: &Course,
    standard: PackageStandard,
    files: &mut Vec<PackageFile>,
) -> Result<(), PublishError> {
    files.retain(|f| f.path != WORKER_PATH);
    let version = build_hash(files);
    let page = files
        .iter_mut()
        .find(|f| f.path == "index.html")
        .ok_or(PublishError::MissingIndexHtml)?;
    let html = crate::inject_meta(&page.bytes, META_NAME, &version).ok_or_else(|| {
        PublishError::Offline("the launch page has no </head> to name the build in".to_owned())
    })?;
    page.bytes = Arc::from(html);
    let sizes: BTreeMap<&str, usize> = files
        .iter()
        .filter(|f| !NOT_KEPT.contains(&f.path.as_str()))
        .map(|f| (f.path.as_str(), f.bytes.len()))
        .collect();
    let text = |value: Result<String, serde_json::Error>| {
        value.map_err(|e| PublishError::Offline(e.to_string()))
    };
    let by_folder = if matches!(standard, PackageStandard::Web) {
        "true"
    } else {
        "false"
    };
    // The list goes in last: a file name can then never be taken for a place to fill.
    let worker = WORKER
        .replacen(
            "/*COURSE*/ \"\"",
            &text(serde_json::to_string(&course_key(course)))?,
            1,
        )
        .replacen(
            "/*VERSION*/ \"\"",
            &text(serde_json::to_string(&version))?,
            1,
        )
        .replacen("/*BY_FOLDER*/ true", by_folder, 1)
        .replacen(
            "/*IDENTITY*/ \"\"",
            &text(serde_json::to_string(&course_identity(course)))?,
            1,
        )
        .replacen("/*FILES*/ {}", &text(serde_json::to_string(&sizes))?, 1);
    files.push(PackageFile {
        path: WORKER_PATH.to_owned(),
        bytes: Arc::from(worker.into_bytes()),
    });
    Ok(())
}

/// Names the course among others on the same site. A duplicated or translated course can keep
/// every id, so its title and language count too. (A course that gets a new title replaces its
/// older copy by the folder it is in; where an LMS serves it from a new folder, see
/// [`course_identity`].)
fn course_key(course: &Course) -> String {
    let mut hash = identity_hash(course);
    hash.part(course.title.as_bytes());
    hash.part(course.language.as_deref().unwrap_or_default().as_bytes());
    hash.hex()
}

/// Names the course whatever its title: its copies may make room for one another when there is
/// not enough for this build.
fn course_identity(course: &Course) -> String {
    let mut hash = identity_hash(course);
    hash.part(course.language.as_deref().unwrap_or_default().as_bytes());
    hash.hex()
}

fn identity_hash(course: &Course) -> Fnv {
    let first = course
        .scenes
        .iter()
        .flat_map(|scene| &scene.slides)
        .next()
        .map_or("", |slide| slide.uid.as_str());
    let mut hash = Fnv::new();
    hash.part(course.id.as_bytes());
    hash.part(first.as_bytes());
    hash
}

/// A hash of every path and byte of the package: the same files give the same build, and any
/// change gives another.
fn build_hash(files: &[PackageFile]) -> String {
    let mut sorted: Vec<&PackageFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut hash = Fnv::new();
    for file in sorted {
        hash.part(file.path.as_bytes());
        hash.part(&file.bytes);
    }
    hash.hex()
}

/// FNV-1a, 64 bits: stable between builds and platforms, the browser included. It tells builds
/// apart; it protects nothing.
struct Fnv(u64);

impl Fnv {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    /// Add one part, with its length so that parts cannot run together.
    fn part(&mut self, bytes: &[u8]) {
        for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn hex(&self) -> String {
        format!("{:016x}", self.0)
    }
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
