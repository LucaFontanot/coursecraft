//! Is a published zip ready to upload? The standard is found from the package
//! itself; the manifest, the launch page, the listed files and every path are
//! checked. A zip is hostile input: the entry count, each entry's size and the
//! total unpacked size are bounded on the bytes actually read, never on what
//! the headers claim.
//!
//! A finding is an error, which makes the package not ready, or a note: a file
//! the manifest does not list, or something that holds only for CourseCraft's
//! own packages, met in another tool's.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use coursecraft_course::{
    Course, MediaOwner, MediaRole, MediaScope, SlideContainer, visit_course_media,
};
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
/// Most bytes of a manifest: it is parsed element by element.
const MAX_MANIFEST_BYTES: u64 = 2 * 1024 * 1024;
/// Prefix bytes held for `review.html` so we verify non-empty UTF-8 without capping self-contained
/// review pages that inline large media.
const MAX_REVIEW_PREFIX_BYTES: usize = 64 * 1024;
/// Rules that are notes in a package CourseCraft did not publish.
const NOTES_FOR_OTHERS: [&str; 10] = [
    "MANIFEST-CMI5-MOVEON-DEFAULT",
    "MANIFEST-CMI5-LAUNCH-METHOD-DEFAULT",
    "MANIFEST-HREF-UNENCODED",
    "PKG-MARKER-MISSING",
    "PKG-TEMPLATES-NOT-STRIPPED",
    "MANIFEST-SCHEMAVERSION",
    "MANIFEST-2004-SEQUENCING",
    "MANIFEST-ASSET-RESOURCE",
    "MANIFEST-ITEM-NO-REF",
    "MANIFEST-HREF-QUERY",
];
/// Most findings one report lists, and most characters of a path in one.
const MAX_FINDINGS: usize = 100;
const MAX_ELEMENT_CHARS: usize = 300;

/// Bounds on what is unpacked.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Size of the zip itself, checked before its directory is read.
    pub max_zip_bytes: u64,
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_zip_bytes: 4 << 30,
            max_entries: 20_000,
            max_entry_bytes: 2 << 30,
            max_total_bytes: 4 << 30,
        }
    }
}

/// Whether a finding stops the package from being ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    /// Worth knowing; an LMS accepts the package.
    Note,
}

/// One thing the check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub severity: Severity,
    /// Stable rule id, such as `PKG-LAUNCH` or `MANIFEST-MISSING-FILE`.
    pub rule: String,
    /// The file or manifest element concerned.
    pub element: String,
    pub message: String,
}

/// The result of checking one zip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageReport {
    /// True when no finding is an error.
    pub ready: bool,
    /// `scorm12`, `scorm2004`, `cmi5`, `xapi`, `lti`, `web`, `cartridge` or `review`.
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
            let severity = match f.severity {
                Severity::Error => "error",
                Severity::Note => "note",
            };
            out.push_str(&format!(
                "{severity} {} {}: {}\n",
                f.rule, f.element, f.message
            ));
        }
        out
    }
}

#[derive(Default)]
struct Findings(Vec<Finding>);

/// `text` with every character that could steer a terminal or reorder a line
/// written out as an escape. Package names and manifest values are hostile.
fn printable(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for c in text.chars().take(max_chars) {
        let steering = c.is_control()
            || matches!(c,
                '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if steering {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

impl Findings {
    fn push(&mut self, severity: Severity, rule: &str, element: &str, message: &str) {
        self.0.push(Finding {
            severity,
            rule: rule.to_owned(),
            element: printable(element, MAX_ELEMENT_CHARS),
            message: printable(message, MAX_ELEMENT_CHARS * 2),
        });
    }

    /// Add an error.
    fn add(&mut self, rule: &str, element: &str, message: impl AsRef<str>) {
        self.push(Severity::Error, rule, element, message.as_ref());
    }

    fn report(mut self, standard: Option<&str>, files: usize, bytes: u64) -> PackageReport {
        let ready = self.0.iter().all(|f| f.severity != Severity::Error);
        // Errors first, so the cut never drops one for a note.
        self.0.sort_by_key(|f| f.severity);
        let total = self.0.len();
        if total > MAX_FINDINGS {
            self.0.truncate(MAX_FINDINGS);
            self.push(
                Severity::Note,
                "PKG-MORE-FINDINGS",
                "",
                &format!("{} more findings are not listed", total - MAX_FINDINGS),
            );
        }
        PackageReport {
            ready,
            standard: standard.map(str::to_owned),
            files,
            unpacked_bytes: bytes,
            findings: self.0,
        }
    }
}

struct Unpacked {
    /// Every safe file path, with its bytes when held for inspection.
    files: BTreeMap<String, Vec<u8>>,
    /// Unpacked byte size of every safe file path.
    sizes: BTreeMap<String, u64>,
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
    let standard = check_files(&unpacked.files, &unpacked.sizes, &mut findings);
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
fn unpack<R: Read + Seek>(
    mut source: R,
    limits: &Limits,
    findings: &mut Findings,
) -> Option<Unpacked> {
    // The whole directory is loaded on opening, so the size is bounded first.
    let size = source
        .seek(SeekFrom::End(0))
        .and_then(|size| source.seek(SeekFrom::Start(0)).map(|_| size));
    match size {
        Ok(size) if size > limits.max_zip_bytes => {
            findings.add(
                "PKG-ZIP-TOO-LARGE",
                "",
                format!("{size} bytes, at most {}", limits.max_zip_bytes),
            );
            return None;
        }
        Ok(_) => {}
        Err(e) => {
            findings.add("PKG-NOT-READABLE", "", format!("cannot read the file: {e}"));
            return None;
        }
    }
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
    if zip.has_duplicate_names() {
        findings.add(
            "PKG-DUPLICATE-NAME",
            "",
            "two entries have the same name, so one replaces the other",
        );
    }
    let mut names = HashSet::new();
    let mut folded = HashSet::new();
    let mut out = Unpacked {
        files: BTreeMap::new(),
        sizes: BTreeMap::new(),
        bytes: 0,
    };
    let mut extra_xml_bytes = 0usize;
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
        let same = !names.insert(path.to_owned());
        let same_folded = !folded.insert(path.to_lowercase());
        if same {
            findings.add(
                "PKG-DUPLICATE-NAME",
                &name,
                "two entries have this name, so one replaces the other",
            );
        } else if same_folded {
            findings.push(
                Severity::Note,
                "PKG-NAME-CASE",
                &name,
                "differs from another entry only in upper and lower case, which some LMS servers ignore",
            );
        }
        if entry.is_symlink() {
            findings.add("PKG-UNSAFE-PATH", &name, "the entry is a link");
            continue;
        }
        if is_dir {
            continue;
        }
        let hold = if READ_FILES.contains(&path) {
            HoldMode::Full
        } else if path == REVIEW_PAGE {
            HoldMode::Prefix(MAX_REVIEW_PREFIX_BYTES)
        } else if path.to_ascii_lowercase().ends_with(".xml") {
            let budget = (MAX_HELD_BYTES as usize).saturating_sub(extra_xml_bytes);
            if budget > 0 {
                HoldMode::UpTo(budget.min(MAX_MANIFEST_BYTES as usize))
            } else {
                HoldMode::None
            }
        } else {
            HoldMode::None
        };
        let (held, entry_size) =
            read_entry(&mut entry, &name, hold, limits, &mut out.bytes, findings)?;
        if matches!(hold, HoldMode::UpTo(_)) {
            extra_xml_bytes = extra_xml_bytes.saturating_add(held.len());
        }
        out.sizes.insert(path.to_owned(), entry_size);
        out.files.insert(path.to_owned(), held);
    }
    Some(out)
}

#[derive(Clone, Copy)]
enum HoldMode {
    None,
    /// Hold every byte; exceeding the held cap is an error.
    Full,
    /// Hold up to `usize` prefix bytes without capping the file size.
    Prefix(usize),
    /// Hold the whole file if it fits within `usize`; otherwise drop the buffer without error.
    UpTo(usize),
}

/// Unpack one entry, counting what comes out, and keep its bytes as `hold` asks.
/// `None` when a limit is broken. An entry that cannot be read is a finding
/// and the check goes on.
fn read_entry(
    entry: &mut impl Read,
    name: &str,
    hold: HoldMode,
    limits: &Limits,
    total: &mut u64,
    findings: &mut Findings,
) -> Option<(Vec<u8>, u64)> {
    let manifest = [SCORM_MANIFEST, CMI5_MANIFEST, XAPI_MANIFEST].contains(&name);
    let max_entry = if manifest {
        limits.max_entry_bytes.min(MAX_MANIFEST_BYTES)
    } else if matches!(hold, HoldMode::Full) {
        limits.max_entry_bytes.min(MAX_HELD_BYTES)
    } else {
        limits.max_entry_bytes
    };
    let mut chunk = vec![0u8; 64 * 1024];
    let mut held = Vec::new();
    let mut dropped = false;
    let mut size = 0u64;
    loop {
        let n = match entry.read(&mut chunk) {
            Ok(0) => return Some((held, size)),
            Ok(n) => n,
            Err(e) => {
                findings.add("PKG-BAD-ENTRY", name, format!("cannot unpack: {e}"));
                return Some((held, size));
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
        let slice = chunk.get(..n).unwrap_or_default();
        match hold {
            HoldMode::None => {}
            HoldMode::Full => held.extend_from_slice(slice),
            HoldMode::Prefix(cap) => {
                let left = cap.saturating_sub(held.len());
                if left > 0 {
                    held.extend_from_slice(slice.get(..left.min(slice.len())).unwrap_or_default());
                }
            }
            HoldMode::UpTo(cap) => {
                if !dropped {
                    if held.len().saturating_add(slice.len()) <= cap {
                        held.extend_from_slice(slice);
                    } else {
                        held.clear();
                        dropped = true;
                    }
                }
            }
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
        (Kind::Cartridge, "cartridge"),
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
        let schema = text
            .split_once("schema>")
            .and_then(|(_, rest)| rest.split_once('<'))
            .map_or("", |(schema, _)| schema);
        if schema.trim().eq_ignore_ascii_case("IMS Common Cartridge")
            || text.contains("http://www.imsglobal.org/xsd/imscc")
        {
            "cartridge"
        } else {
            let version = text
                .split_once("schemaversion>")
                .and_then(|(_, rest)| rest.split_once('<'))
                .map_or("", |(version, _)| version);
            if version.contains("2004") || version.trim() == "CAM 1.3" {
                "scorm2004"
            } else {
                "scorm12"
            }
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

/// Whether `bytes` (possibly truncated to a prefix when `truncated` is true) is valid UTF-8
/// containing at least one non-whitespace character.
fn is_readable_non_empty_utf8(bytes: &[u8], truncated: bool) -> bool {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) if truncated && e.error_len().is_none() => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or("")
        }
        Err(_) => return false,
    };
    !text.trim().is_empty()
}

fn check_files(
    files: &BTreeMap<String, Vec<u8>>,
    sizes: &BTreeMap<String, u64>,
    findings: &mut Findings,
) -> Option<&'static str> {
    if let Some(marker) = files.get(REVIEW_MARKER) {
        match serde_json::from_slice::<serde_json::Value>(marker) {
            Ok(val) if val.is_object() => {
                if let Some(std_name) = val.get("standard").and_then(serde_json::Value::as_str)
                    && std_name != "review"
                {
                    findings.add(
                        "PKG-MARKER-STANDARD",
                        REVIEW_MARKER,
                        "the review marker names another package standard",
                    );
                }
            }
            _ => {
                findings.add(
                    "PKG-MARKER-JSON",
                    REVIEW_MARKER,
                    "the review marker is not valid JSON",
                );
            }
        }
        match (files.get(REVIEW_PAGE), sizes.get(REVIEW_PAGE)) {
            (Some(bytes), Some(&size)) => {
                let truncated = size > bytes.len() as u64;
                if size == 0 || !is_readable_non_empty_utf8(bytes, truncated) {
                    findings.add(
                        "PKG-LAUNCH",
                        REVIEW_PAGE,
                        "the review page is empty or unreadable",
                    );
                }
            }
            _ => findings.add("PKG-LAUNCH", REVIEW_PAGE, "the review page is missing"),
        }
        return Some("review");
    }
    let (kind, id) = detect(files, findings)?;

    // SCORM 1.2 packages of ours carry no marker; the launch page says so.
    let ours = files.contains_key(PACKAGE_MARKER)
        || files.get(LAUNCH_PAGE).is_some_and(|page| {
            String::from_utf8_lossy(page).contains("name=\"coursecraft-standard\"")
        });
    let listed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
        .collect();
    for v in validate_package(kind, &listed) {
        let note = matches!(v.rule, "MANIFEST-UNLISTED-FILE" | "MANIFEST-MORE")
            || (!ours && NOTES_FOR_OTHERS.contains(&v.rule));
        let severity = if note {
            Severity::Note
        } else {
            Severity::Error
        };
        findings.push(severity, v.rule, &v.element, &v.message);
    }

    if kind == PackageStandardKind::Cartridge {
        for (path, &size) in sizes {
            if size == 0 && path.to_ascii_lowercase().ends_with(".xml") {
                findings.add("MANIFEST-CARTRIDGE-QTI-XML", path, "the XML file is empty");
            }
        }
        return Some(id);
    }

    let manifest = match kind {
        PackageStandardKind::Scorm12 | PackageStandardKind::Scorm2004 => Some(SCORM_MANIFEST),
        PackageStandardKind::Cmi5 => Some(CMI5_MANIFEST),
        PackageStandardKind::Xapi => Some(XAPI_MANIFEST),
        PackageStandardKind::Lti | PackageStandardKind::Web | PackageStandardKind::Cartridge => {
            None
        }
    };
    check_launch((files, sizes), kind, manifest, ours, findings);
    if ours || manifest.is_none() {
        check_course(files, sizes, findings);
    }
    Some(id)
}

/// Every page the manifest opens, or `index.html` without one, must be there and non-empty.
/// CourseCraft writes UTF-8; a page of another tool (`ours` is false) may use any encoding.
fn check_launch(
    (files, sizes): (&BTreeMap<String, Vec<u8>>, &BTreeMap<String, u64>),
    kind: PackageStandardKind,
    manifest: Option<&str>,
    ours: bool,
    findings: &mut Findings,
) {
    let pages: BTreeSet<String> = match manifest {
        Some(name) => {
            // A missing or unreadable manifest is already reported.
            let Some(xml) = files
                .get(name)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
            else {
                return;
            };
            let declared = declared_launch_pages(kind, xml);
            for bad in &declared.invalid {
                findings.add(
                    "PKG-LAUNCH",
                    bad,
                    "the launch address cannot be read as a file of the package",
                );
            }
            if declared.pages.is_empty() && declared.invalid.is_empty() && !declared.remote {
                findings.add("PKG-LAUNCH", name, "the manifest declares no launch page");
            }
            declared.pages.into_iter().collect()
        }
        None => BTreeSet::from([LAUNCH_PAGE.to_owned()]),
    };
    for page in pages {
        match (files.get(&page), sizes.get(&page)) {
            (Some(bytes), Some(&size)) => {
                if size == 0
                    || (ours && !bytes.is_empty() && !is_readable_non_empty_utf8(bytes, false))
                {
                    findings.add(
                        "PKG-LAUNCH",
                        &page,
                        "the launch page is empty or unreadable",
                    );
                }
            }
            _ => findings.add("PKG-LAUNCH", &page, "the launch page is not in the package"),
        }
    }
}

/// The media publishing packs for `course`: `(files, web folders)`. The same
/// walk as publishing makes, so nothing it leaves out is asked for.
fn packed_media(course: &Course) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut media = BTreeSet::new();
    let mut folders = BTreeSet::new();
    visit_course_media(course, MediaScope::Publishable, &mut |r| {
        let on_master_layer = matches!(
            r.owner,
            MediaOwner::Object {
                container: SlideContainer::Master,
                layer: Some(_),
                ..
            }
        );
        if on_master_layer {
            return;
        }
        if r.role == MediaRole::WebFolder {
            folders.insert(format!("{}/", r.src));
        } else if !(r.src.is_empty()
            || r.src.starts_with("http://")
            || r.src.starts_with("https://"))
        {
            media.insert(r.src.to_owned());
        }
    });
    (media, folders)
}

/// A CourseCraft package plays `course.json` with the WebAssembly player, so the player
/// files, `course.json` and its media must be there.
fn check_course(
    files: &BTreeMap<String, Vec<u8>>,
    sizes: &BTreeMap<String, u64>,
    findings: &mut Findings,
) {
    let has_wasm = sizes
        .iter()
        .any(|(path, &size)| size > 0 && path.ends_with(".wasm"));
    if !has_wasm {
        findings.add(
            "PKG-MISSING-FILE",
            "*.wasm",
            "the player WebAssembly file is missing or empty",
        );
    }
    let has_player_js = sizes.iter().any(|(path, &size)| {
        size > 0
            && path.ends_with(".js")
            && !matches!(path.as_str(), "loading_guard.js" | "coursecraft-offline.js")
    });
    if !has_player_js {
        findings.add(
            "PKG-MISSING-FILE",
            "*.js",
            "the player script is missing or empty",
        );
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
    let (media, folders) = packed_media(&course);
    for src in media {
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
