//! Strict package & XML manifest conformance validators for SCORM 1.2,
//! SCORM 2004 4th Edition, cmi5 (`cmi5.xml`), Tin Can (`tincan.xml`), LTI, and Web.

use std::collections::{BTreeMap, HashSet};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde_json::Value;

use crate::{Violation, parse_plain_decimal};

/// Most elements of one manifest that are read.
const MAX_ELEMENTS: usize = 100_000;
/// Most attributes of one element.
const MAX_ATTRIBUTES: usize = 1_000;
/// Most violations of one rule that are collected.
const MAX_PER_RULE: usize = 20;
/// Most characters of a manifest's own text quoted in a message.
const MAX_QUOTED_CHARS: usize = 200;

/// Text from a manifest, cut to what a message may quote.
fn quoted(text: &str) -> &str {
    text.char_indices()
        .nth(MAX_QUOTED_CHARS)
        .and_then(|(end, _)| text.get(..end))
        .unwrap_or(text)
}

/// Collect `violation` unless its rule already has [`MAX_PER_RULE`]; past that,
/// one `MANIFEST-MORE` entry per rule says how many are not listed.
fn add(violations: &mut Vec<Violation>, violation: Violation) {
    let rule = violation.rule;
    if violations.iter().filter(|v| v.rule == rule).count() < MAX_PER_RULE {
        violations.push(violation);
        return;
    }
    let found = violations
        .iter()
        .position(|v| v.rule == "MANIFEST-MORE" && v.element == rule);
    let at = found.unwrap_or_else(|| {
        violations.push(manifest_violation("MANIFEST-MORE", rule, String::new()));
        violations.len() - 1
    });
    if let Some(more) = violations.get_mut(at) {
        // `call_index` holds the count of what is left out.
        more.call_index = more.call_index.saturating_add(1);
        more.message = format!("{} more {rule} findings are not listed", more.call_index);
    }
}

/// Why a manifest was not read.
#[derive(Debug, PartialEq, Eq)]
enum XmlError {
    Malformed,
    TooLarge,
}

impl XmlError {
    fn violation(&self, rule: &'static str, file: &str) -> Violation {
        match self {
            Self::Malformed => {
                manifest_violation(rule, "/", format!("{file} is not well-formed XML"))
            }
            Self::TooLarge => manifest_violation(
                "MANIFEST-TOO-MANY-ELEMENTS",
                "/",
                format!(
                    "{file} has more than {MAX_ELEMENTS} elements, or {MAX_ATTRIBUTES} attributes on one"
                ),
            ),
        }
    }
}

/// Package standard being validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageStandardKind {
    Scorm12,
    Scorm2004,
    Cmi5,
    Xapi,
    Lti,
    Web,
    Cartridge,
}

impl PackageStandardKind {
    fn marker_id(self) -> &'static str {
        match self {
            Self::Scorm12 => "scorm12",
            Self::Scorm2004 => "scorm2004",
            Self::Cmi5 => "cmi5",
            Self::Xapi => "xapi",
            Self::Lti => "lti",
            Self::Web => "web",
            Self::Cartridge => "cartridge",
        }
    }
}

/// Validate a SCORM 1.2 `imsmanifest.xml` document.
///
/// If `package_files` is `Some`, also verifies every `<file href>` exists in
/// `package_files`, every file in `package_files` except `imsmanifest.xml` is
/// listed, and `imsmanifest.xml` does NOT list itself.
#[must_use]
pub fn validate_scorm12_manifest(xml: &str, package_files: Option<&[&str]>) -> Vec<Violation> {
    validate_scorm_manifest(xml, package_files, false)
}

/// Validate a SCORM 2004 4th Edition `imsmanifest.xml` document.
#[must_use]
pub fn validate_scorm2004_manifest(xml: &str, package_files: Option<&[&str]>) -> Vec<Violation> {
    validate_scorm_manifest(xml, package_files, true)
}

/// Validate a `cmi5.xml` course structure document.
#[must_use]
pub fn validate_cmi5_xml(xml: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let parsed = match parse_xml(xml) {
        Ok(parsed) => parsed,
        Err(e) => {
            violations.push(e.violation("MANIFEST-CMI5-XML", "cmi5.xml"));
            return violations;
        }
    };

    let Some(root) = parsed.first() else {
        violations.push(manifest_violation(
            "MANIFEST-CMI5-EMPTY",
            "/",
            "cmi5.xml has no root element",
        ));
        return violations;
    };
    if local_name(&root.name) != "courseStructure" {
        violations.push(manifest_violation(
            "MANIFEST-CMI5-ROOT",
            "/",
            format!("expected <courseStructure>, got <{}>", quoted(&root.name)),
        ));
    }
    if root.attrs.get("xmlns").map(String::as_str)
        != Some("https://w3id.org/xapi/profiles/cmi5/v1/CourseStructure.xsd")
    {
        violations.push(manifest_violation(
            "MANIFEST-CMI5-XMLNS",
            "/courseStructure/@xmlns",
            "cmi5.xml missing standard xmlns",
        ));
    }

    let course = parsed.iter().find(|e| local_name(&e.name) == "course");
    match course {
        Some(c) => {
            let id = c.attrs.get("id").map(String::as_str).unwrap_or("");
            if !is_iri(id) {
                violations.push(manifest_violation(
                    "MANIFEST-CMI5-COURSE-ID",
                    "/courseStructure/course/@id",
                    format!("course id `{}` is not a valid IRI", quoted(id)),
                ));
            }
        }
        None => violations.push(manifest_violation(
            "MANIFEST-CMI5-NO-COURSE",
            "/courseStructure/course",
            "cmi5.xml missing <course>",
        )),
    }

    let aus: Vec<&XmlElem> = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "au")
        .collect();
    if aus.is_empty() {
        violations.push(manifest_violation(
            "MANIFEST-CMI5-NO-AU",
            "/courseStructure/course/au",
            "cmi5.xml must contain at least one <au>",
        ));
    }
    for au in aus {
        validate_cmi5_au(au, &mut violations);
    }
    validate_cmi5_urls(&parsed, &mut violations);

    violations
}

fn validate_cmi5_au(au: &XmlElem, violations: &mut Vec<Violation>) {
    let id = au.attrs.get("id").map(String::as_str).unwrap_or("");
    if !is_iri(id) {
        add(
            violations,
            manifest_violation(
                "MANIFEST-CMI5-AU-ID",
                "/courseStructure/course/au/@id",
                format!("au id `{}` is not a valid IRI", quoted(id)),
            ),
        );
    }
    // cmi5 gives `moveOn` and `launchMethod` defaults; we always write both.
    for (name, rule) in [
        ("moveOn", "MANIFEST-CMI5-MOVEON-DEFAULT"),
        ("launchMethod", "MANIFEST-CMI5-LAUNCH-METHOD-DEFAULT"),
    ] {
        if !au.attrs.contains_key(name) {
            add(
                violations,
                manifest_violation(
                    rule,
                    "/courseStructure/course/au",
                    format!("au has no {name}"),
                ),
            );
        }
    }
    if let Some(move_on) = au.attrs.get("moveOn")
        && !matches!(
            move_on.as_str(),
            "Passed" | "Completed" | "CompletedAndPassed" | "CompletedOrPassed" | "NotApplicable"
        )
    {
        add(
            violations,
            manifest_violation(
                "MANIFEST-CMI5-MOVEON",
                "/courseStructure/course/au/@moveOn",
                format!("invalid moveOn `{}`", quoted(move_on)),
            ),
        );
    }
    if let Some(launch_method) = au.attrs.get("launchMethod")
        && !matches!(launch_method.as_str(), "AnyWindow" | "OwnWindow")
    {
        add(
            violations,
            manifest_violation(
                "MANIFEST-CMI5-LAUNCH-METHOD",
                "/courseStructure/course/au/@launchMethod",
                format!("invalid launchMethod `{}`", quoted(launch_method)),
            ),
        );
    }
    if let Some(ms) = au.attrs.get("masteryScore") {
        let ok = parse_plain_decimal(ms).is_some_and(|v| (0.0..=1.0).contains(&v));
        if !ok {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-CMI5-MASTERY",
                    "/courseStructure/course/au/@masteryScore",
                    format!("masteryScore `{}` must be in 0..=1", quoted(ms)),
                ),
            );
        }
    }
}

/// Every `<url>` once, however many `<au>`s the structure has.
fn validate_cmi5_urls(parsed: &[XmlElem], violations: &mut Vec<Violation>) {
    let mut urls = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "url")
        .map(|e| e.text.trim())
        .peekable();
    let none = urls.peek().is_none().then_some("");
    for url in none.into_iter().chain(urls) {
        if !is_relative_package_path(url) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-CMI5-URL",
                    "/courseStructure/course/au/url",
                    format!("au <url> `{}` must be a relative path", quoted(url)),
                ),
            );
        }
    }
}

/// Validate a Tin Can `tincan.xml` manifest document.
#[must_use]
pub fn validate_tincan_xml(xml: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let parsed = match parse_xml(xml) {
        Ok(parsed) => parsed,
        Err(e) => {
            violations.push(e.violation("MANIFEST-TINCAN-XML", "tincan.xml"));
            return violations;
        }
    };

    let Some(root) = parsed.first() else {
        violations.push(manifest_violation(
            "MANIFEST-TINCAN-EMPTY",
            "/",
            "tincan.xml has no root element",
        ));
        return violations;
    };
    if local_name(&root.name) != "tincan" {
        violations.push(manifest_violation(
            "MANIFEST-TINCAN-ROOT",
            "/",
            format!("expected <tincan>, got <{}>", quoted(&root.name)),
        ));
    }
    if root.attrs.get("xmlns").map(String::as_str) != Some("http://projecttincan.com/tincan.xsd") {
        violations.push(manifest_violation(
            "MANIFEST-TINCAN-XMLNS",
            "/tincan/@xmlns",
            "tincan.xml missing standard xmlns",
        ));
    }

    let activities: Vec<&XmlElem> = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "activity")
        .collect();
    if activities.is_empty() {
        violations.push(manifest_violation(
            "MANIFEST-TINCAN-NO-ACTIVITY",
            "/tincan/activities/activity",
            "tincan.xml must contain at least one <activity>",
        ));
    }
    for act in activities {
        let id = act.attrs.get("id").map(String::as_str).unwrap_or("");
        if !is_iri(id) {
            add(
                &mut violations,
                manifest_violation(
                    "MANIFEST-TINCAN-ACTIVITY-ID",
                    "/tincan/activities/activity/@id",
                    format!("activity id `{}` is not a valid IRI", quoted(id)),
                ),
            );
        }
    }
    let launch = parsed
        .iter()
        .find(|e| local_name(&e.name) == "launch")
        .map(|e| e.text.trim())
        .unwrap_or("");
    if !is_relative_package_path(launch) {
        violations.push(manifest_violation(
            "MANIFEST-TINCAN-LAUNCH",
            "/tincan/activities/activity/launch",
            format!("launch `{}` must be a relative path", quoted(launch)),
        ));
    }

    violations
}

/// Validate a complete published package (represented as `(relative_path, bytes)`).
#[must_use]
pub fn validate_package(standard: PackageStandardKind, files: &[(&str, &[u8])]) -> Vec<Violation> {
    let mut violations = Vec::new();
    let by_path: BTreeMap<&str, &[u8]> = files.iter().copied().collect();
    let file_paths: Vec<&str> = files.iter().map(|(p, _)| *p).collect();

    if !matches!(
        standard,
        PackageStandardKind::Scorm12 | PackageStandardKind::Cartridge
    ) {
        match by_path.get("coursecraft-package.json") {
            Some(bytes) => {
                if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
                    let got = val.get("standard").and_then(Value::as_str).unwrap_or("");
                    if got != standard.marker_id() {
                        violations.push(manifest_violation(
                            "PKG-MARKER-STANDARD",
                            "coursecraft-package.json",
                            format!(
                                "expected standard `{}`, got `{}`",
                                standard.marker_id(),
                                quoted(got)
                            ),
                        ));
                    }
                } else {
                    violations.push(manifest_violation(
                        "PKG-MARKER-JSON",
                        "coursecraft-package.json",
                        "coursecraft-package.json is not valid JSON",
                    ));
                }
            }
            None => violations.push(manifest_violation(
                "PKG-MARKER-MISSING",
                "coursecraft-package.json",
                "missing coursecraft-package.json",
            )),
        }
    }

    match standard {
        PackageStandardKind::Scorm12 | PackageStandardKind::Scorm2004 => {
            if let Some(bytes) = by_path.get("imsmanifest.xml") {
                if let Ok(xml) = std::str::from_utf8(bytes) {
                    let mut v = if standard == PackageStandardKind::Scorm12 {
                        validate_scorm12_manifest(xml, Some(&file_paths))
                    } else {
                        validate_scorm2004_manifest(xml, Some(&file_paths))
                    };
                    violations.append(&mut v);
                } else {
                    violations.push(manifest_violation(
                        "MANIFEST-UTF8",
                        "imsmanifest.xml",
                        "imsmanifest.xml is not valid UTF-8",
                    ));
                }
            } else {
                violations.push(manifest_violation(
                    "MANIFEST-MISSING",
                    "imsmanifest.xml",
                    "missing imsmanifest.xml",
                ));
            }
        }
        PackageStandardKind::Cmi5 => {
            if by_path.contains_key("imsmanifest.xml") {
                violations.push(manifest_violation(
                    "PKG-UNEXPECTED-IMSMANIFEST",
                    "imsmanifest.xml",
                    "cmi5 package must not contain imsmanifest.xml",
                ));
            }
            match by_path
                .get("cmi5.xml")
                .and_then(|b| std::str::from_utf8(b).ok())
            {
                Some(xml) => violations.extend(validate_cmi5_xml(xml)),
                None => violations.push(manifest_violation(
                    "MANIFEST-CMI5-MISSING",
                    "cmi5.xml",
                    "missing or invalid UTF-8 cmi5.xml",
                )),
            }
        }
        PackageStandardKind::Xapi => {
            if by_path.contains_key("imsmanifest.xml") {
                violations.push(manifest_violation(
                    "PKG-UNEXPECTED-IMSMANIFEST",
                    "imsmanifest.xml",
                    "xAPI package must not contain imsmanifest.xml",
                ));
            }
            match by_path
                .get("tincan.xml")
                .and_then(|b| std::str::from_utf8(b).ok())
            {
                Some(xml) => violations.extend(validate_tincan_xml(xml)),
                None => violations.push(manifest_violation(
                    "MANIFEST-TINCAN-MISSING",
                    "tincan.xml",
                    "missing or invalid UTF-8 tincan.xml",
                )),
            }
        }
        PackageStandardKind::Lti | PackageStandardKind::Web => {
            for forbidden in ["imsmanifest.xml", "cmi5.xml", "tincan.xml"] {
                if by_path.contains_key(forbidden) {
                    violations.push(manifest_violation(
                        "PKG-UNEXPECTED-MANIFEST",
                        forbidden,
                        format!(
                            "{} package must not contain {forbidden}",
                            standard.marker_id()
                        ),
                    ));
                }
            }
        }
        PackageStandardKind::Cartridge => {
            if let Some(bytes) = by_path.get("imsmanifest.xml") {
                if let Ok(xml) = std::str::from_utf8(bytes) {
                    violations.extend(validate_cartridge_manifest(xml, &by_path, &file_paths));
                } else {
                    violations.push(manifest_violation(
                        "MANIFEST-UTF8",
                        "imsmanifest.xml",
                        "imsmanifest.xml is not valid UTF-8",
                    ));
                }
            } else {
                violations.push(manifest_violation(
                    "MANIFEST-MISSING",
                    "imsmanifest.xml",
                    "missing imsmanifest.xml",
                ));
            }
        }
    }

    if let Some(course_bytes) = by_path.get("course.json")
        && let Ok(course_val) = serde_json::from_slice::<Value>(course_bytes)
        && course_val
            .get("templates")
            .and_then(Value::as_array)
            .is_some_and(|arr| !arr.is_empty())
    {
        violations.push(manifest_violation(
            "PKG-TEMPLATES-NOT-STRIPPED",
            "course.json",
            "published course.json must strip templates",
        ));
    }

    violations
}

/// What a manifest says learners open.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LaunchPages {
    /// Paths inside the package, query and fragment cut off.
    pub pages: Vec<String>,
    /// Addresses that name no file a package can hold, as written (cut short).
    pub invalid: Vec<String>,
    /// Whether a page is on the web.
    pub remote: bool,
}

/// The launch pages a package's manifest declares: SCORM resource `href`s (an
/// asset's only when an item opens it), cmi5 `<url>`s and Tin Can `<launch>`es. All empty for an
/// unreadable manifest, and for LTI and Web packages, which have none.
#[must_use]
pub fn declared_launch_pages(standard: PackageStandardKind, manifest: &str) -> LaunchPages {
    let mut out = LaunchPages::default();
    let Ok(parsed) = parse_xml(manifest) else {
        return out;
    };
    let named = |name: &'static str| parsed.iter().filter(move |e| local_name(&e.name) == name);
    let opened: HashSet<&str> = named("item")
        .filter_map(|e| e.attrs.get("identifierref").map(String::as_str))
        .collect();
    let launchable = |e: &&XmlElem| {
        !is_asset(e)
            || e.attrs
                .get("identifier")
                .is_some_and(|id| opened.contains(id.as_str()))
    };
    let raw: Vec<&str> = match standard {
        PackageStandardKind::Scorm12 | PackageStandardKind::Scorm2004 => named("resource")
            .filter(launchable)
            .filter_map(|e| e.attrs.get("href").map(String::as_str))
            .collect(),
        PackageStandardKind::Cmi5 => named("url").map(|e| e.text.as_str()).collect(),
        PackageStandardKind::Xapi => named("launch").map(|e| e.text.as_str()).collect(),
        PackageStandardKind::Lti | PackageStandardKind::Web | PackageStandardKind::Cartridge => {
            Vec::new()
        }
    };
    for href in raw {
        // A query may hold an address; only the page's own says where it is.
        let page = without_query(href);
        if page.contains("://") {
            out.remote = true;
        } else if let Ok(page) = decode_scorm_href(page) {
            out.pages.push(page);
        } else if out.invalid.len() < MAX_PER_RULE {
            out.invalid.push(quoted(href).to_owned());
        }
    }
    out
}

fn without_query(href: &str) -> &str {
    href.split(['?', '#']).next().unwrap_or(href)
}

/// A SCORM resource that is only files other resources use.
fn is_asset(resource: &XmlElem) -> bool {
    ["adlcp:scormType", "adlcp:scormtype"]
        .iter()
        .any(|name| resource.attrs.get(*name).map(String::as_str) == Some("asset"))
}

/// Validate an IMS Common Cartridge `imsmanifest.xml` and any held QTI XML files.
fn validate_cartridge_manifest(
    xml: &str,
    by_path: &BTreeMap<&str, &[u8]>,
    package_files: &[&str],
) -> Vec<Violation> {
    let mut violations = Vec::new();
    let parsed = match parse_xml(xml) {
        Ok(parsed) => parsed,
        Err(e) => {
            violations.push(e.violation("MANIFEST-CARTRIDGE-XML", "imsmanifest.xml"));
            return violations;
        }
    };

    let Some(root) = parsed.first() else {
        violations.push(manifest_violation(
            "MANIFEST-CARTRIDGE-EMPTY",
            "/",
            "imsmanifest.xml has no root element",
        ));
        return violations;
    };

    if local_name(&root.name) != "manifest" {
        violations.push(manifest_violation(
            "MANIFEST-CARTRIDGE-ROOT",
            "/",
            format!("expected <manifest>, got <{}>", quoted(&root.name)),
        ));
    }

    let xmlns = root.attrs.get("xmlns").map(String::as_str).unwrap_or("");
    if !xmlns.starts_with("http://www.imsglobal.org/xsd/imscc") {
        violations.push(manifest_violation(
            "MANIFEST-CARTRIDGE-XMLNS",
            "/manifest/@xmlns",
            "expected an IMS Common Cartridge xmlns",
        ));
    }

    let root_id = root
        .attrs
        .get("identifier")
        .map(String::as_str)
        .unwrap_or("");
    if !is_xml_ncname(root_id) {
        violations.push(manifest_violation(
            "MANIFEST-NCNAME",
            "/manifest/@identifier",
            format!(
                "manifest identifier `{}` is not a valid XML NCName",
                quoted(root_id)
            ),
        ));
    }

    let res_ids: HashSet<&str> = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "resource")
        .filter_map(|e| e.attrs.get("identifier").map(String::as_str))
        .collect();

    for item in parsed.iter().filter(|e| local_name(&e.name) == "item") {
        let item_id = item
            .attrs
            .get("identifier")
            .map(String::as_str)
            .unwrap_or("");
        if !is_xml_ncname(item_id) {
            add(
                &mut violations,
                manifest_violation(
                    "MANIFEST-NCNAME",
                    "/manifest/organizations/organization/item/@identifier",
                    format!(
                        "item identifier `{}` is not a valid XML NCName",
                        quoted(item_id)
                    ),
                ),
            );
        }
        let iref = item
            .attrs
            .get("identifierref")
            .map(String::as_str)
            .unwrap_or("");
        if !iref.is_empty() && !res_ids.contains(iref) {
            add(
                &mut violations,
                manifest_violation(
                    "MANIFEST-ITEM-REF",
                    "/manifest/organizations/organization/item/@identifierref",
                    format!(
                        "item identifierref `{}` does not match any <resource>",
                        quoted(iref)
                    ),
                ),
            );
        }
    }

    let pkg_set: HashSet<&str> = package_files.iter().copied().collect();
    for res in parsed.iter().filter(|e| local_name(&e.name) == "resource") {
        let res_id = res
            .attrs
            .get("identifier")
            .map(String::as_str)
            .unwrap_or("");
        if !is_xml_ncname(res_id) {
            add(
                &mut violations,
                manifest_violation(
                    "MANIFEST-NCNAME",
                    "/manifest/resources/resource/@identifier",
                    format!(
                        "resource identifier `{}` is not a valid XML NCName",
                        quoted(res_id)
                    ),
                ),
            );
        }
        let res_type = res.attrs.get("type").map(String::as_str).unwrap_or("");
        if res_type.is_empty() {
            add(
                &mut violations,
                manifest_violation(
                    "MANIFEST-CARTRIDGE-RESOURCE-TYPE",
                    "/manifest/resources/resource/@type",
                    "resource has no type attribute",
                ),
            );
        }
        let href = res.attrs.get("href").map(String::as_str).unwrap_or("");
        if !href.is_empty() {
            match decode_scorm_href(href) {
                Ok(decoded) => {
                    if !pkg_set.contains(decoded.as_str()) {
                        add(
                            &mut violations,
                            manifest_violation(
                                "MANIFEST-MISSING-FILE",
                                "/manifest/resources/resource/@href",
                                format!("resource href `{}` is not in the package", quoted(href)),
                            ),
                        );
                    }
                }
                Err(reason) => {
                    add(
                        &mut violations,
                        manifest_violation(
                            "MANIFEST-RESOURCE-HREF",
                            "/manifest/resources/resource/@href",
                            format!("resource href `{}` is invalid: {reason}", quoted(href)),
                        ),
                    );
                }
            }
        }
    }

    validate_scorm_file_hrefs(&parsed, &mut violations);
    validate_scorm_file_list(&parsed, package_files, &mut violations);

    // Check held XML files referenced by the manifest (such as QTI assessments).
    for file_elem in parsed.iter().filter(|e| local_name(&e.name) == "file") {
        let Some(href) = file_elem.attrs.get("href").map(String::as_str) else {
            continue;
        };
        let Ok(decoded) = decode_scorm_href(href) else {
            continue;
        };
        if !decoded.to_ascii_lowercase().ends_with(".xml") {
            continue;
        }
        let Some(&bytes) = by_path.get(decoded.as_str()) else {
            continue;
        };
        if bytes.is_empty() {
            // Either a 0-byte XML file or one too large to hold; the caller knows
            // the unpacked size and reports the empty ones.
            continue;
        }
        match std::str::from_utf8(bytes) {
            Ok(text) => {
                if let Err(e) = parse_xml(text) {
                    add(
                        &mut violations,
                        e.violation("MANIFEST-CARTRIDGE-QTI-XML", &decoded),
                    );
                }
            }
            Err(_) => {
                add(
                    &mut violations,
                    manifest_violation(
                        "MANIFEST-CARTRIDGE-QTI-XML",
                        &decoded,
                        format!("{} is not valid UTF-8 XML", quoted(&decoded)),
                    ),
                );
            }
        }
    }

    violations
}

fn validate_scorm_manifest(
    xml: &str,
    package_files: Option<&[&str]>,
    is_2004: bool,
) -> Vec<Violation> {
    let mut violations = Vec::new();
    let parsed = match parse_xml(xml) {
        Ok(parsed) => parsed,
        Err(e) => {
            violations.push(e.violation("MANIFEST-SCORM-XML", "imsmanifest.xml"));
            return violations;
        }
    };

    let Some(root) = parsed.first() else {
        violations.push(manifest_violation(
            "MANIFEST-SCORM-EMPTY",
            "/",
            "imsmanifest.xml has no root element",
        ));
        return violations;
    };

    if local_name(&root.name) != "manifest" {
        violations.push(manifest_violation(
            "MANIFEST-SCORM-ROOT",
            "/",
            format!("expected <manifest>, got <{}>", quoted(&root.name)),
        ));
    }

    let expected_xmlns = if is_2004 {
        "http://www.imsglobal.org/xsd/imscp_v1p1"
    } else {
        "http://www.imsproject.org/xsd/imscp_rootv1p1p2"
    };
    let expected_adlcp = if is_2004 {
        "http://www.adlnet.org/xsd/adlcp_v1p3"
    } else {
        "http://www.adlnet.org/xsd/adlcp_rootv1p2"
    };
    if root.attrs.get("xmlns").map(String::as_str) != Some(expected_xmlns) {
        violations.push(manifest_violation(
            "MANIFEST-SCORM-XMLNS",
            "/manifest/@xmlns",
            format!("expected xmlns `{expected_xmlns}`"),
        ));
    }
    if root.attrs.get("xmlns:adlcp").map(String::as_str) != Some(expected_adlcp) {
        violations.push(manifest_violation(
            "MANIFEST-SCORM-ADLCP-XMLNS",
            "/manifest/@xmlns:adlcp",
            format!("expected xmlns:adlcp `{expected_adlcp}`"),
        ));
    }

    let root_id = root
        .attrs
        .get("identifier")
        .map(String::as_str)
        .unwrap_or("");
    if !is_xml_ncname(root_id) {
        violations.push(manifest_violation(
            "MANIFEST-NCNAME",
            "/manifest/@identifier",
            format!(
                "manifest identifier `{}` is not a valid XML NCName",
                quoted(root_id)
            ),
        ));
    }

    let schema_ver = parsed
        .iter()
        .find(|e| local_name(&e.name) == "schemaversion")
        .map(|e| e.text.trim())
        .unwrap_or("");
    let expected_ver = if is_2004 { "2004 4th Edition" } else { "1.2" };
    if schema_ver != expected_ver {
        violations.push(manifest_violation(
            "MANIFEST-SCHEMAVERSION",
            "/manifest/metadata/schemaversion",
            format!(
                "expected schemaversion `{expected_ver}`, got `{}`",
                quoted(schema_ver)
            ),
        ));
    }

    if is_2004 {
        if parsed.iter().any(|e| local_name(&e.name) == "masteryscore") {
            violations.push(manifest_violation(
                "MANIFEST-2004-MASTERYSCORE",
                "/manifest//adlcp:masteryscore",
                "SCORM 2004 manifest must not contain adlcp:masteryscore",
            ));
        }
        if parsed.iter().any(|e| local_name(&e.name) == "sequencing") {
            violations.push(manifest_violation(
                "MANIFEST-2004-SEQUENCING",
                "/manifest//imsss:sequencing",
                "CourseCraft SCORM 2004 manifest must not contain imsss:sequencing",
            ));
        }
    }

    validate_scorm_orgs_and_resources(&parsed, is_2004, &mut violations);
    validate_scorm_file_hrefs(&parsed, &mut violations);
    if let Some(pkg_files) = package_files {
        validate_scorm_file_list(&parsed, pkg_files, &mut violations);
    }

    violations
}

fn validate_scorm_orgs_and_resources(
    parsed: &[XmlElem],
    is_2004: bool,
    violations: &mut Vec<Violation>,
) {
    let org_ids: HashSet<&str> = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "organization")
        .filter_map(|e| e.attrs.get("identifier").map(String::as_str))
        .collect();
    if let Some(orgs) = parsed
        .iter()
        .find(|e| local_name(&e.name) == "organizations")
    {
        let def = orgs.attrs.get("default").map(String::as_str).unwrap_or("");
        if !org_ids.contains(def) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-ORG-DEFAULT",
                    "/manifest/organizations/@default",
                    format!(
                        "organizations default `{}` does not match any <organization>",
                        quoted(def)
                    ),
                ),
            );
        }
    }
    for org_id in &org_ids {
        if !is_xml_ncname(org_id) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-NCNAME",
                    "/manifest/organizations/organization/@identifier",
                    format!(
                        "organization identifier `{}` is not a valid XML NCName",
                        quoted(org_id)
                    ),
                ),
            );
        }
    }

    let res_ids: HashSet<&str> = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "resource")
        .filter_map(|e| e.attrs.get("identifier").map(String::as_str))
        .collect();
    for item in parsed.iter().filter(|e| local_name(&e.name) == "item") {
        let item_id = item
            .attrs
            .get("identifier")
            .map(String::as_str)
            .unwrap_or("");
        if !is_xml_ncname(item_id) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-NCNAME",
                    "/manifest/organizations/organization/item/@identifier",
                    format!(
                        "item identifier `{}` is not a valid XML NCName",
                        quoted(item_id)
                    ),
                ),
            );
        }
        let iref = item
            .attrs
            .get("identifierref")
            .map(String::as_str)
            .unwrap_or("");
        if !res_ids.contains(iref) {
            // An item with no reference at all is a heading over other items.
            let rule = if iref.is_empty() {
                "MANIFEST-ITEM-NO-REF"
            } else {
                "MANIFEST-ITEM-REF"
            };
            add(
                violations,
                manifest_violation(
                    rule,
                    "/manifest/organizations/organization/item/@identifierref",
                    format!(
                        "item identifierref `{}` does not match any <resource>",
                        quoted(iref)
                    ),
                ),
            );
        }
    }

    for res in parsed.iter().filter(|e| local_name(&e.name) == "resource") {
        let res_id = res
            .attrs
            .get("identifier")
            .map(String::as_str)
            .unwrap_or("");
        if !is_xml_ncname(res_id) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-NCNAME",
                    "/manifest/resources/resource/@identifier",
                    format!(
                        "resource identifier `{}` is not a valid XML NCName",
                        quoted(res_id)
                    ),
                ),
            );
        }
        let scorm_type_attr = if is_2004 {
            "adlcp:scormType"
        } else {
            "adlcp:scormtype"
        };
        let asset = is_asset(res);
        if res.attrs.get(scorm_type_attr).map(String::as_str) != Some("sco") {
            add(
                violations,
                manifest_violation(
                    if asset {
                        "MANIFEST-ASSET-RESOURCE"
                    } else {
                        "MANIFEST-SCORMTYPE"
                    },
                    "/manifest/resources/resource/@adlcp:scormtype",
                    format!("expected {scorm_type_attr}=\"sco\""),
                ),
            );
        }
        let href = res.attrs.get("href").map(String::as_str).unwrap_or("");
        // An asset need not be opened, so it need not name a page.
        if asset && href.is_empty() {
            continue;
        }
        if decode_scorm_href(href).is_ok() {
            note_unencoded(violations, "/manifest/resources/resource/@href", href);
        } else if let Err(reason) = decode_scorm_href(href) {
            let page = without_query(href);
            let rule = if page != href && decode_scorm_href(page).is_ok() {
                "MANIFEST-HREF-QUERY"
            } else {
                "MANIFEST-RESOURCE-HREF"
            };
            add(
                violations,
                manifest_violation(
                    rule,
                    "/manifest/resources/resource/@href",
                    format!("resource href `{}` is invalid: {reason}", quoted(href)),
                ),
            );
        }
    }
}

fn validate_scorm_file_hrefs(parsed: &[XmlElem], violations: &mut Vec<Violation>) {
    for file_elem in parsed.iter().filter(|e| local_name(&e.name) == "file") {
        let href = file_elem
            .attrs
            .get("href")
            .map(String::as_str)
            .unwrap_or("");
        if decode_scorm_href(href).is_ok() {
            note_unencoded(violations, "/manifest/resources/resource/file/@href", href);
        } else if let Err(reason) = decode_scorm_href(href) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-FILE-HREF",
                    "/manifest/resources/resource/file/@href",
                    format!("file href `{}` is invalid: {reason}", quoted(href)),
                ),
            );
        }
    }
}

/// A URL path may hold these as they are; our own manifests encode them.
fn is_literal_path_byte(b: u8) -> bool {
    is_unreserved_uri_byte(b) || b"!$&'()*+,;=@".contains(&b)
}

/// Report a readable href that is not encoded the way we write ours.
fn note_unencoded(violations: &mut Vec<Violation>, element: &str, href: &str) {
    if href
        .bytes()
        .any(|b| !is_unreserved_uri_byte(b) && b != b'%' && b != b'/')
    {
        add(
            violations,
            manifest_violation(
                "MANIFEST-HREF-UNENCODED",
                element,
                format!("href `{}` is not fully percent-encoded", quoted(href)),
            ),
        );
    }
}

fn validate_scorm_file_list(
    parsed: &[XmlElem],
    package_files: &[&str],
    violations: &mut Vec<Violation>,
) {
    let listed: Vec<String> = parsed
        .iter()
        .filter(|e| local_name(&e.name) == "file")
        .filter_map(|e| e.attrs.get("href").map(String::as_str))
        .filter_map(|href| decode_scorm_href(href).ok())
        .collect();

    if listed.iter().any(|p| p == "imsmanifest.xml") {
        add(
            violations,
            manifest_violation(
                "MANIFEST-SELF-LISTED",
                "/manifest/resources/resource/file/@href",
                "imsmanifest.xml must not list itself as a <file href>",
            ),
        );
    }

    let pkg_set: HashSet<&str> = package_files.iter().copied().collect();
    let listed_set: HashSet<&str> = listed.iter().map(String::as_str).collect();

    for href in &listed {
        if !pkg_set.contains(href.as_str()) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-MISSING-FILE",
                    "/manifest/resources/resource/file/@href",
                    format!(
                        "manifest lists `{}` which is missing from package",
                        quoted(href)
                    ),
                ),
            );
        }
    }
    for file in package_files {
        if *file != "imsmanifest.xml" && !listed_set.contains(file) {
            add(
                violations,
                manifest_violation(
                    "MANIFEST-UNLISTED-FILE",
                    "/manifest/resources/resource",
                    format!(
                        "package file `{}` is not listed in imsmanifest.xml",
                        quoted(file)
                    ),
                ),
            );
        }
    }
}

struct XmlElem {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
}

fn parse_xml(xml: &str) -> Result<Vec<XmlElem>, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut elems: Vec<XmlElem> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut buf = Vec::new();

    loop {
        let event = reader
            .read_event_into(&mut buf)
            .map_err(|_| XmlError::Malformed)?;
        match event {
            Event::Start(e) => {
                push_elem(&mut elems, &e)?;
                stack.push(elems.len() - 1);
            }
            Event::Empty(e) => push_elem(&mut elems, &e)?,
            Event::Text(e) => {
                if let Some(&idx) = stack.last()
                    && let Ok(txt) = e.xml_content(quick_xml::XmlVersion::Implicit1_0)
                    && let Some(elem) = elems.get_mut(idx)
                {
                    elem.text.push_str(&txt);
                }
            }
            Event::End(_) => {
                stack.pop();
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if !stack.is_empty() {
        return Err(XmlError::Malformed);
    }
    Ok(elems)
}

fn push_elem(elems: &mut Vec<XmlElem>, e: &BytesStart<'_>) -> Result<(), XmlError> {
    if elems.len() >= MAX_ELEMENTS {
        return Err(XmlError::TooLarge);
    }
    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
    let mut attrs = BTreeMap::new();
    // The reader's own duplicate check compares each attribute with every
    // earlier one; the map below does the same work without that cost.
    for attr in e.attributes().with_checks(false) {
        let attr = attr.map_err(|_| XmlError::Malformed)?;
        if attrs.len() >= MAX_ATTRIBUTES {
            return Err(XmlError::TooLarge);
        }
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let val = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map(std::borrow::Cow::into_owned)
            .unwrap_or_default();
        if attrs.insert(key, val).is_some() {
            return Err(XmlError::Malformed);
        }
    }
    elems.push(XmlElem {
        name,
        attrs,
        text: String::new(),
    });
    Ok(())
}

fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

fn is_xml_ncname(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn is_iri(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && !rest.is_empty()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        && !s.chars().any(char::is_whitespace)
}

fn is_unreserved_uri_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn decode_scorm_href(href: &str) -> Result<String, &'static str> {
    if href.is_empty() || href.starts_with('/') || href.ends_with('/') {
        return Err("href must be a non-empty relative path without leading or trailing '/'");
    }
    let mut decoded_segments = Vec::new();
    for raw_seg in href.split('/') {
        if raw_seg.is_empty() {
            return Err("href must not contain empty path segments");
        }
        let bytes = raw_seg.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while let Some(&b) = bytes.get(i) {
            if is_literal_path_byte(b) {
                out.push(b);
                i += 1;
            } else if b == b'%' {
                let Some(&hi) = bytes.get(i + 1) else {
                    return Err("truncated percent-escape in href");
                };
                let Some(&lo) = bytes.get(i + 2) else {
                    return Err("truncated percent-escape in href");
                };
                let (Some(h), Some(l)) = (hex_val(hi), hex_val(lo)) else {
                    return Err("invalid hex digit in percent-escape");
                };
                out.push((h << 4) | l);
                i += 3;
            } else {
                return Err("unencoded unsafe character in href");
            }
        }
        let seg = String::from_utf8(out).map_err(|_| "invalid UTF-8 in percent-encoded href")?;
        if seg.is_empty()
            || seg == ".."
            || seg.contains('/')
            || seg.contains('\\')
            || seg.contains(':')
            || seg.chars().any(char::is_control)
        {
            return Err("unsafe decoded path segment in href");
        }
        decoded_segments.push(seg);
    }
    let decoded = decoded_segments.join("/");
    if !is_relative_package_path(&decoded) {
        return Err("href is not a valid relative package path");
    }
    Ok(decoded)
}

fn is_relative_package_path(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains(':')
        && !p.chars().any(char::is_control)
        && p.split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn manifest_violation(rule: &'static str, element: &str, message: impl Into<String>) -> Violation {
    Violation {
        standard: "manifest",
        rule,
        call_index: 0,
        element: element.to_owned(),
        message: message.into(),
        error_code: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_ELEMENTS, MAX_PER_RULE, PackageStandardKind, declared_launch_pages,
        is_relative_package_path, validate_cmi5_xml, validate_scorm12_manifest,
    };

    fn rules(violations: &[crate::Violation], rule: &str) -> usize {
        violations.iter().filter(|v| v.rule == rule).count()
    }

    #[test]
    fn what_is_left_out_is_counted() {
        let xml = format!("<manifest>{}</manifest>", "<item/>".repeat(25));
        let found = validate_scorm12_manifest(&xml, None);
        let more = found
            .iter()
            .find(|v| v.rule == "MANIFEST-MORE" && v.element == "MANIFEST-ITEM-NO-REF")
            .expect("count");
        assert_eq!(
            more.message,
            "5 more MANIFEST-ITEM-NO-REF findings are not listed"
        );
    }

    #[test]
    fn a_manifest_with_too_many_elements_is_not_read() {
        let xml = format!("<manifest>{}</manifest>", "<item/>".repeat(MAX_ELEMENTS));
        let found = validate_scorm12_manifest(&xml, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, "MANIFEST-TOO-MANY-ELEMENTS");
    }

    #[test]
    fn an_element_with_too_many_attributes_is_not_read() {
        let attrs: String = (0..2_000).map(|i| format!(" a{i}=\"\"")).collect();
        let found = validate_cmi5_xml(&format!("<courseStructure{attrs}/>"));
        assert_eq!(rules(&found, "MANIFEST-TOO-MANY-ELEMENTS"), 1);
    }

    #[test]
    fn many_units_without_a_url_are_checked_once() {
        let xml = format!(
            "<courseStructure>{}</courseStructure>",
            "<au/>".repeat(50_000)
        );
        let found = validate_cmi5_xml(&xml);
        assert_eq!(rules(&found, "MANIFEST-CMI5-URL"), 1);
        assert_eq!(rules(&found, "MANIFEST-CMI5-AU-ID"), MAX_PER_RULE);
    }

    #[test]
    fn violations_of_one_rule_stop_at_the_cap() {
        let xml = format!("<manifest>{}</manifest>", "<item/>".repeat(1_000));
        let found = validate_scorm12_manifest(&xml, None);
        assert_eq!(rules(&found, "MANIFEST-ITEM-NO-REF"), MAX_PER_RULE);
        assert_eq!(rules(&found, "MANIFEST-NCNAME"), MAX_PER_RULE);
    }

    #[test]
    fn manifest_text_is_cut_before_it_is_quoted() {
        let xml = format!(r#"<manifest identifier="1{}"/>"#, "x".repeat(10_000));
        let found = validate_scorm12_manifest(&xml, None);
        assert!(found.iter().all(|v| v.message.len() < 400), "{found:?}");
    }

    #[test]
    fn declared_launch_pages_reads_each_manifest_kind() {
        let scorm =
            r#"<manifest><resources><resource href="a%20b.html?x=1"/></resources></manifest>"#;
        assert_eq!(
            declared_launch_pages(PackageStandardKind::Scorm12, scorm).pages,
            ["a b.html"]
        );
        let bad = r#"<manifest><resources><resource href="a b.html"/></resources></manifest>"#;
        assert_eq!(
            declared_launch_pages(PackageStandardKind::Scorm12, bad).invalid,
            ["a b.html"]
        );
        let cmi5 = "<courseStructure><au><url>index.html#top</url></au></courseStructure>";
        assert_eq!(
            declared_launch_pages(PackageStandardKind::Cmi5, cmi5).pages,
            ["index.html"]
        );
        let tincan = r#"<tincan><activity><launch lang="en">https://example.test/x</launch></activity></tincan>"#;
        let remote = declared_launch_pages(PackageStandardKind::Xapi, tincan);
        assert!(remote.pages.is_empty() && remote.remote);
    }

    #[test]
    fn m55a_m03_manifest_rejects_drive_colon_and_dot_segments() {
        assert!(!is_relative_package_path("C:foo"));
        assert!(!is_relative_package_path("C:/foo"));
        assert!(!is_relative_package_path("./index.html"));
        assert!(!is_relative_package_path("a/./b"));
        assert!(!is_relative_package_path("a\tb"));
        assert!(!is_relative_package_path("../secret"));
        assert!(is_relative_package_path("media/pic.png"));
        assert!(is_relative_package_path("index.html"));
    }
}
