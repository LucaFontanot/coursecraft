//! Publishing from the editor: no egui, so the package logic stays testable.

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::Arc;

use coursecraft_course::Course;
#[cfg(not(target_arch = "wasm32"))]
use coursecraft_course::{FontFace, FontStyle};
#[cfg(not(target_arch = "wasm32"))]
use coursecraft_publish::{
    CachedTranscoder, PublishFontLookup, PublishFontProvider, auto_embed_fonts, default_cache_dir,
    write_package_file,
};
use coursecraft_publish::{
    MediaTranscoder, PackageFile, PackageInput, PackageStandard, PublishError, PublishProgress,
    WebFolderFiles, build_package_standard_with_folders, zip_package,
};
use coursecraft_scorm::Standard;
use coursecraft_ui_egui::PublishStandard;
#[cfg(not(target_arch = "wasm32"))]
use coursecraft_ui_egui::coursecraft_media::{
    FontFileStyle,
    system_fonts::{SystemFontFace, SystemFontIndex},
};
use coursecraft_xapi::Flavor;

/// Everything a background publish needs. It owns the course and media, so a
/// publish never borrows the live session while the window keeps drawing.
#[cfg(not(target_arch = "wasm32"))]
pub struct PublishJob {
    pub course: Course,
    pub media: Vec<(String, Arc<[u8]>)>,
    pub standard: PackageStandard,
    pub player: Vec<PackageFile>,
    pub out: PathBuf,
}

/// The written file, its size in bytes, and any auto-embedded font details.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcome {
    pub path: PathBuf,
    pub bytes: u64,
    pub embedded_fonts: Vec<String>,
    pub font_warnings: Vec<String>,
    pub pending_save_fonts: Vec<(FontFace, Arc<[u8]>)>,
}

/// Map the UI's small standard enum onto the publishing crate's type.
#[must_use]
pub fn package_standard(standard: PublishStandard) -> PackageStandard {
    match standard {
        PublishStandard::Scorm12 => PackageStandard::Scorm(Standard::Scorm12),
        PublishStandard::Scorm2004 => PackageStandard::Scorm(Standard::Scorm2004),
        PublishStandard::Cmi5 => PackageStandard::Xapi(Flavor::Cmi5),
        PublishStandard::Xapi => PackageStandard::Xapi(Flavor::Xapi),
        PublishStandard::Lti => PackageStandard::Lti,
        PublishStandard::Web => PackageStandard::Web,
    }
}

/// Build the package files using shared `Arc<[u8]>` media buffers without
/// copying media bytes, and compact published `course.json`.
///
/// # Errors
/// Returns a plain sentence naming the object and file when media is missing,
/// or describing another package problem.
pub(crate) fn package_files_from(
    course: &Course,
    media: &[(String, Arc<[u8]>)],
    standard: PackageStandard,
    player: &[PackageFile],
) -> Result<Vec<PackageFile>, String> {
    with_package_input(course, media, player, None, None, None, |input, folder| {
        build_package_standard_with_folders(input, standard, folder)
    })?
    .map_err(readable_error)
}

/// Hand `f` the package input for `course` and its media, with an optional transcoder,
/// progress callback and cancel flag.
fn with_package_input<R>(
    course: &Course,
    media: &[(String, Arc<[u8]>)],
    player: &[PackageFile],
    transcoder: Option<&dyn MediaTranscoder>,
    progress: Option<&dyn Fn(&PublishProgress)>,
    cancel: Option<&dyn Fn() -> bool>,
    f: impl FnOnce(&PackageInput<'_>, &WebFolderFiles<'_>) -> R,
) -> Result<R, String> {
    let course_json = course
        .to_json_compact()
        .map_err(|e| format!("Couldn't prepare the course for publishing: {e}"))?;

    let media_map: HashMap<&str, &Arc<[u8]>> = media
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes))
        .collect();
    let resolve = |src: &str| media_map.get(src).map(|bytes| Arc::clone(bytes));
    let folder = |path: &str| {
        let prefix = format!("{path}/");
        let files: Vec<(String, Arc<[u8]>)> = media
            .iter()
            .filter(|(name, _)| name.starts_with(&prefix))
            .map(|(name, bytes)| (name.clone(), Arc::clone(bytes)))
            .collect();
        (!files.is_empty()).then_some(files)
    };

    let input = PackageInput {
        course,
        course_json: &course_json,
        player_files: player,
        media: &resolve,
        transcoder,
        progress,
        cancel,
    };
    Ok(f(&input, &folder))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn package_files(job: &PublishJob) -> Result<Vec<PackageFile>, String> {
    package_files_from(&job.course, &job.media, job.standard, &job.player)
}

/// Build a published package zip in memory (used by the web editor).
///
/// # Errors
/// Returns a plain sentence an author can act on.
pub fn run_publish_bytes(
    course: &Course,
    media: &[(String, Arc<[u8]>)],
    standard: PackageStandard,
    player: &[PackageFile],
) -> Result<Vec<u8>, String> {
    let files = package_files_from(course, media, standard, player)?;
    zip_package(&files).map_err(|e| format!("Couldn't create the zip file: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
struct DesktopFontProvider<'a>(&'a SystemFontIndex);

#[cfg(not(target_arch = "wasm32"))]
impl PublishFontProvider for DesktopFontProvider<'_> {
    fn lookup_font(&self, family: &str, style: FontStyle) -> PublishFontLookup {
        let media_style = match style {
            FontStyle::Regular => FontFileStyle::Regular,
            FontStyle::Bold => FontFileStyle::Bold,
            FontStyle::Italic => FontFileStyle::Italic,
            FontStyle::BoldItalic => FontFileStyle::BoldItalic,
        };
        let Some((_, face)) = self.0.resolve_face(family, media_style) else {
            return PublishFontLookup::Missing;
        };
        found_face(self.0, face)
    }

    fn lookup_font_weighted(&self, family: &str, weight: u16, italic: bool) -> PublishFontLookup {
        let Some((_, face)) = self.0.resolve_weighted(family, weight, italic) else {
            return PublishFontLookup::Missing;
        };
        found_face(self.0, face)
    }
}

/// The publish lookup result for one installed face.
#[cfg(not(target_arch = "wasm32"))]
fn found_face(index: &SystemFontIndex, face: &SystemFontFace) -> PublishFontLookup {
    if face.embedding_restricted {
        return PublishFontLookup::Restricted;
    }
    let Some(bytes) = index.load_face_bytes(face) else {
        return PublishFontLookup::Unreadable;
    };
    let actual_style = match face.style {
        FontFileStyle::Regular => FontStyle::Regular,
        FontFileStyle::Bold => FontStyle::Bold,
        FontFileStyle::Italic => FontStyle::Italic,
        FontFileStyle::BoldItalic => FontStyle::BoldItalic,
    };
    let extension = if bytes.starts_with(b"OTTO") {
        "otf"
    } else if bytes.starts_with(b"ttcf") {
        "ttc"
    } else {
        "ttf"
    };
    PublishFontLookup::Found {
        style: actual_style,
        weight: Some(face.weight),
        bytes: bytes.to_vec(),
        extension,
    }
}

/// Build the package and write it to the job's output path atomically.
///
/// # Errors
/// Returns a plain sentence an author can act on.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_publish_job(job: PublishJob) -> Result<PublishOutcome, String> {
    run_publish_job_with_fonts(job, None)
}

/// Build the package with optional system font auto-embedding and write it atomically.
///
/// # Errors
/// Returns a plain sentence an author can act on.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_publish_job_with_fonts(
    job: PublishJob,
    font_index: Option<&SystemFontIndex>,
) -> Result<PublishOutcome, String> {
    run_publish_job_with_progress(job, font_index, &|_| {}, &|| false)
}

/// [`run_publish_job_with_fonts`] reporting progress and polling `cancel`. Media is re-encoded
/// at the course's output quality, video included, through the user cache
/// (`<cache>/coursecraft/transcode`). The zip goes to a temporary file renamed into place, so a
/// failed or cancelled publish leaves nothing at `job.out`. Runs on the calling thread: the
/// editor calls it from its publish worker thread.
///
/// # Errors
/// Returns a plain sentence an author can act on.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_publish_job_with_progress(
    mut job: PublishJob,
    font_index: Option<&SystemFontIndex>,
    progress: &dyn Fn(&PublishProgress),
    cancel: &dyn Fn() -> bool,
) -> Result<PublishOutcome, String> {
    let provider = font_index.map(DesktopFontProvider);
    let auto = auto_embed_fonts(
        &job.course,
        provider.as_ref().map(|p| p as &dyn PublishFontProvider),
    );
    let mut pending_save_fonts = Vec::with_capacity(auto.embedded_files.len());
    if !auto.embedded_files.is_empty() {
        job.course = auto.course;
        for (face, bytes) in auto.embedded_files {
            let arc: Arc<[u8]> = Arc::from(bytes);
            if !job.media.iter().any(|(name, _)| name == &face.src) {
                job.media.push((face.src.clone(), Arc::clone(&arc)));
            }
            pending_save_fonts.push((face, arc));
        }
    }

    let cached = default_cache_dir().map(CachedTranscoder::new);
    let transcoder = cached.as_ref().map(|c| c as &dyn MediaTranscoder);
    let (_, bytes) = with_package_input(
        &job.course,
        &job.media,
        &job.player,
        transcoder,
        Some(progress),
        Some(cancel),
        |input, folder| write_package_file(input, job.standard, folder, &job.out),
    )?
    .map_err(|e| match e {
        PublishError::Zip(e) => format!("Couldn't write {}: {e}", job.out.display()),
        other => readable_error(other),
    })?;

    Ok(PublishOutcome {
        path: job.out,
        bytes,
        embedded_fonts: auto.embedded_families,
        font_warnings: auto.warnings,
        pending_save_fonts,
    })
}

fn readable_error(error: PublishError) -> String {
    match error {
        PublishError::MissingMedia { object, src } => format!(
            "Couldn't find the media file '{src}' used by object {object}. It may have been moved or deleted."
        ),
        PublishError::MissingIndexHtml => {
            "The bundled player is missing its index.html. Run `cargo xtask build-player` and rebuild the editor.".to_string()
        }
        PublishError::UnsafePath { object, src } => format!(
            "The path '{src}' used by object {object} can't be included in a published package."
        ),
        PublishError::Cancelled => "Publishing was cancelled.".to_string(),
        other => format!("Couldn't build the package: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_engine::Session;

    #[test]
    fn run_publish_bytes_builds_valid_scorm12_zip_in_memory() {
        let course = Session::blank("Web Publish Test").course;
        let player = vec![PackageFile {
            path: "index.html".to_string(),
            bytes: Arc::from(b"<!doctype html><html></html>".as_slice()),
        }];
        let files = package_files_from(
            &course,
            &[],
            PackageStandard::Scorm(Standard::Scorm12),
            &player,
        )
        .expect("package files succeed");
        let names: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert!(names.contains(&"imsmanifest.xml"));
        assert!(names.contains(&"course.json"));
        assert!(names.contains(&"index.html"));

        let zip_bytes = run_publish_bytes(
            &course,
            &[],
            PackageStandard::Scorm(Standard::Scorm12),
            &player,
        )
        .expect("in-memory publish succeeds");
        assert!(zip_bytes.starts_with(b"PK\x03\x04"));
        assert!(!zip_bytes.is_empty());
    }
}
