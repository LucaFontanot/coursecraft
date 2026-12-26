//! Is a published zip ready to upload? The standard is found from the package
//! itself; the manifest, the launch page, the listed files and every path are
//! checked. A zip is hostile input: the entry count, each entry's size and the
//! total unpacked size are bounded on the bytes actually read, never on what
//! the headers claim.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek};
use std::path::Path;

use coursecraft_course::{Course, referenced_media_keys};
use coursecraft_publish::{PACKAGE_MARKER, REVIEW_MARKER};
use coursecraft_strict_lms::manifest::{
    PackageStandardKind, declared_launch_pages, validate_package,
};
use serde::Serialize;

const COURSE_JSON: &str = "course.json";
const LAUNCH_PAGE: &str = "index.html";
const REVIEW_PAGE: &str = "review.html";
const SCORM_MANIFEST: &str = "imsmanifest.xml";
const CMI5_MANIFEST: &str = "cmi5.xml";
const XAPI_MANIFEST: &str = "tincan.xml";
/// The files whose content is checked; of every other file only the path counts.
const READ_FILES: [&str; 7] = [
    COURSE_JSON,
    LAUNCH_PAGE,
    SCORM_MANIFEST,
    CMI5_MANIFEST,
    XAPI_MANIFEST,
    PACKAGE_MARKER,
    REVIEW_MARKER,
];
/// Most bytes of one checked file that are held in memory.
const MAX_HELD_BYTES: u64 = 32 * 1024 * 1024;
/// Most findings one report lists, and most characters of a path in one.
const MAX_FINDINGS: usize = 100;
const MAX_ELEMENT_CHARS: usize = 300;

/// Bounds on what is unpacked.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 20_000,
            max_entry_bytes: 2 << 30,
            max_total_bytes: 4 << 30,
        }
    }
}

/// One reason the package is not ready.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// Stable rule id, such as `PKG-LAUNCH` or `MANIFEST-MISSING-FILE`.
    pub rule: String,
    /// The file or manifest element concerned.
    pub element: String,
    pub message: String,
}

/// The result of checking one zip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageReport {
    /// True when there is no finding.
    pub ready: bool,
    /// `scorm12`, `scorm2004`, `cmi5`, `xapi`, `lti`, `web` or `review`.
    pub standard: Option<String>,
    pub files: usize,
    pub unpacked_bytes: u64,
    pub findings: Vec<Finding>,
}

impl PackageReport {
    /// The report as plain text, one finding per line.
    #[must_use]
    pub fn to_text(&self) -> String {
        let standard = self.standard.as_deref().unwrap_or("unknown standard");
        let verdict = if self.ready { "ready" } else { "not ready" };
        let mut out = format!(
            "{verdict}: {standard}, {} files, {} bytes unpacked\n",
            self.files, self.unpacked_bytes
        );
        for f in &self.findings {
            out.push_str(&format!("{} {}: {}\n", f.rule, f.element, f.message));
        }
        out
    }
}

#[derive(Default)]
struct Findings(Vec<Finding>);

impl Findings {
    fn add(&mut self, rule: &str, element: &str, message: impl Into<String>) {
        self.0.push(Finding {
            rule: rule.to_owned(),
            element: element.chars().take(MAX_ELEMENT_CHARS).collect(),
            message: message.into().chars().take(MAX_ELEMENT_CHARS * 2).collect(),
        });
    }

    fn report(mut self, standard: Option<&str>, files: usize, bytes: u64) -> PackageReport {
        let total = self.0.len();
        if total > MAX_FINDINGS {
            self.0.truncate(MAX_FINDINGS);
            self.add(
                "PKG-MORE-FINDINGS",
                "",
                format!("{} more findings are not listed", total - MAX_FINDINGS),
            );
        }
        PackageReport {
            ready: self.0.is_empty(),
            standard: standard.map(str::to_owned),
            files,
            unpacked_bytes: bytes,
            findings: self.0,
        }
    }
}

struct Unpacked {
    /// Every safe file path, with its bytes when it is one of [`READ_FILES`].
    files: BTreeMap<String, Vec<u8>>,
    bytes: u64,
}

/// Check the zip at `path`.
#[must_use]
pub fn check_package_file(path: &Path) -> PackageReport {
    let opened = std::fs::metadata(path).and_then(|meta| {
        if meta.is_file() {
            std::fs::File::open(path)
        } else {
            Err(std::io::Error::other("not a file"))
        }
    });
    match opened {
        Ok(file) => check_package(std::io::BufReader::new(file), &Limits::default()),
        Err(e) => {
            let mut findings = Findings::default();
            findings.add(
                "PKG-NOT-READABLE",
                &path.to_string_lossy(),
                format!("cannot read the file: {e}"),
            );
            findings.report(None, 0, 0)
        }
    }
}

/// Check a zip read from `source`.
#[must_use]
pub fn check_package<R: Read + Seek>(source: R, limits: &Limits) -> PackageReport {
    let mut findings = Findings::default();
    let Some(unpacked) = unpack(source, limits, &mut findings) else {
        return findings.report(None, 0, 0);
    };
    let standard = check_files(&unpacked.files, &mut findings);
    findings.report(standard, unpacked.files.len(), unpacked.bytes)
}

fn is_safe_path(path: &str) -> bool {
    !path.starts_with('/')
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `None` when the zip cannot be opened or breaks a limit: nothing more is
/// checked then.
fn unpack<R: Read + Seek>(source: R, limits: &Limits, findings: &mut Findings) -> Option<Unpacked> {
    let mut zip = match zip::ZipArchive::new(source) {
        Ok(zip) => zip,
        Err(e) => {
            findings.add("PKG-NOT-ZIP", "", format!("not a readable zip: {e}"));
            return None;
        }
    };
    if zip.len() > limits.max_entries {
        findings.add(
            "PKG-TOO-MANY-FILES",
            "",
            format!("{} entries, at most {}", zip.len(), limits.max_entries),
        );
        return None;
    }
    let mut out = Unpacked {
        files: BTreeMap::new(),
        bytes: 0,
    };
    for index in 0..zip.len() {
        let mut entry = match zip.by_index(index) {
            Ok(entry) => entry,
            Err(e) => {
                findings.add("PKG-BAD-ENTRY", &format!("entry {index}"), e.to_string());
                continue;
            }
        };
        let name = match entry.name() {
            Ok(name) => name.into_owned(),
            Err(e) => {
                findings.add("PKG-BAD-ENTRY", &format!("entry {index}"), e.to_string());
                continue;
            }
        };
        let is_dir = name.ends_with('/');
        let path = name.strip_suffix('/').unwrap_or(&name);
        if !is_safe_path(path) {
            findings.add(
                "PKG-UNSAFE-PATH",
                &name,
                "the path is not a plain relative path inside the package",
            );
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|m| m & 0o170_000 == 0o120_000)
        {
            findings.add("PKG-UNSAFE-PATH", &name, "the entry is a link");
            continue;
        }
        if is_dir {
            continue;
        }
        let hold = READ_FILES.contains(&path);
        let held = read_entry(&mut entry, &name, hold, limits, &mut out.bytes, findings)?;
        out.files.insert(path.to_owned(), held);
    }
    Some(out)
}

/// Unpack one entry, counting what comes out, and keep its bytes when `hold`.
/// `None` when a limit is broken. An entry that cannot be read is a finding
/// and the check goes on.
fn read_entry(
    entry: &mut impl Read,
    name: &str,
    hold: bool,
    limits: &Limits,
    total: &mut u64,
    findings: &mut Findings,
) -> Option<Vec<u8>> {
    let max_entry = if hold {
        limits.max_entry_bytes.min(MAX_HELD_BYTES)
    } else {
        limits.max_entry_bytes
    };
    let mut chunk = vec![0u8; 64 * 1024];
    let mut held = Vec::new();
    let mut size = 0u64;
    loop {
        let n = match entry.read(&mut chunk) {
            Ok(0) => return Some(held),
            Ok(n) => n,
            Err(e) => {
                findings.add("PKG-BAD-ENTRY", name, format!("cannot unpack: {e}"));
                return Some(held);
            }
        };
        size = size.saturating_add(n as u64);
        *total = total.saturating_add(n as u64);
        if size > max_entry {
            findings.add(
                "PKG-FILE-TOO-LARGE",
                name,
                format!("unpacks to more than {max_entry} bytes"),
            );
            return None;
        }
        if *total > limits.max_total_bytes {
            findings.add(
                "PKG-TOO-LARGE",
                name,
                format!("unpacks to more than {} bytes", limits.max_total_bytes),
            );
            return None;
        }
        if hold {
            held.extend_from_slice(chunk.get(..n).unwrap_or_default());
        }
    }
}

/// The package standard: what the marker names, else what the manifest is.
fn detect(
    files: &BTreeMap<String, Vec<u8>>,
    findings: &mut Findings,
) -> Option<(PackageStandardKind, &'static str)> {
    use PackageStandardKind as Kind;
    let kinds = [
        (Kind::Scorm12, "scorm12"),
        (Kind::Scorm2004, "scorm2004"),
        (Kind::Cmi5, "cmi5"),
        (Kind::Xapi, "xapi"),
        (Kind::Lti, "lti"),
        (Kind::Web, "web"),
    ];
    if let Some(bytes) = files.get(PACKAGE_MARKER) {
        let value = serde_json::from_slice::<serde_json::Value>(bytes).ok();
        let named = value
            .as_ref()
            .and_then(|v| v.get("standard"))
            .and_then(serde_json::Value::as_str);
        let found = kinds.into_iter().find(|(_, id)| Some(*id) == named);
        if found.is_none() {
            findings.add(
                "PKG-MARKER-STANDARD",
                PACKAGE_MARKER,
                "the marker names no known package standard",
            );
        }
        return found;
    }
    let id = if let Some(bytes) = files.get(SCORM_MANIFEST) {
        let text = String::from_utf8_lossy(bytes);
        let version = text
            .split_once("schemaversion>")
            .and_then(|(_, rest)| rest.split_once('<'))
            .map_or("", |(version, _)| version);
        if version.contains("2004") {
            "scorm2004"
        } else {
            "scorm12"
        }
    } else if files.contains_key(CMI5_MANIFEST) {
        "cmi5"
    } else if files.contains_key(XAPI_MANIFEST) {
        "xapi"
    } else {
        findings.add(
            "PKG-NO-STANDARD",
            "",
            "no manifest or package marker at the top of the zip",
        );
        return None;
    };
    kinds.into_iter().find(|(_, k)| *k == id)
}

fn check_files(files: &BTreeMap<String, Vec<u8>>, findings: &mut Findings) -> Option<&'static str> {
    if files.contains_key(REVIEW_MARKER) {
        if !files.contains_key(REVIEW_PAGE) {
            findings.add("PKG-LAUNCH", REVIEW_PAGE, "the review page is missing");
        }
        return Some("review");
    }
    let (kind, id) = detect(files, findings)?;

    let listed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
        .collect();
    for v in validate_package(kind, &listed) {
        findings.add(v.rule, &v.element, v.message);
    }

    let manifest = match kind {
        PackageStandardKind::Scorm12 | PackageStandardKind::Scorm2004 => Some(SCORM_MANIFEST),
        PackageStandardKind::Cmi5 => Some(CMI5_MANIFEST),
        PackageStandardKind::Xapi => Some(XAPI_MANIFEST),
        PackageStandardKind::Lti | PackageStandardKind::Web => None,
    };
    let pages: BTreeSet<String> = match manifest {
        Some(name) => files
            .get(name)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .map(|xml| declared_launch_pages(kind, xml))
            .unwrap_or_default()
            .into_iter()
            .collect(),
        None => BTreeSet::from([LAUNCH_PAGE.to_owned()]),
    };
    for page in pages {
        if !files.contains_key(&page) {
            findings.add("PKG-LAUNCH", &page, "the launch page is not in the package");
        }
    }

    check_course(files, manifest.is_none(), findings);
    Some(id)
}

/// A CourseCraft package plays `course.json`, so it and its media must be there.
fn check_course(files: &BTreeMap<String, Vec<u8>>, no_manifest: bool, findings: &mut Findings) {
    let ours = no_manifest
        || files.contains_key(PACKAGE_MARKER)
        || files.get(LAUNCH_PAGE).is_some_and(|page| {
            String::from_utf8_lossy(page).contains("name=\"coursecraft-standard\"")
        });
    if !ours {
        return;
    }
    let Some(bytes) = files.get(COURSE_JSON) else {
        findings.add(
            "PKG-MISSING-FILE",
            COURSE_JSON,
            "the course file is missing",
        );
        return;
    };
    let course = std::str::from_utf8(bytes)
        .ok()
        .and_then(|json| Course::from_json(json).ok());
    let Some(course) = course else {
        findings.add("PKG-COURSE", COURSE_JSON, "the course file cannot be read");
        return;
    };
    let (media, folders) = referenced_media_keys(&course);
    for src in media.iter().filter(|src| !src.contains(':')) {
        let path = format!("media/{src}");
        if !files.contains_key(&path) {
            findings.add("PKG-MISSING-FILE", &path, "the course uses this file");
        }
    }
    for folder in folders {
        let prefix = format!("media/{folder}");
        if !files.keys().any(|path| path.starts_with(&prefix)) {
            findings.add("PKG-MISSING-FILE", &prefix, "the course uses this folder");
        }
    }
}
