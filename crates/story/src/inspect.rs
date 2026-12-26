//! The inspector: read a `.story` package for study, and say what changed between two saves.
//!
//! It is the tool behind the differential samples of `docs/formats/story/README.md`: save a
//! project, change one thing, save again, compare. `cargo xtask story-inspect` runs it on
//! local files. Nothing here maps the format to a course; that is the importer.
//!
//! Every XML part is read into a tree in which
//!
//! - an escaped document, in text or in an attribute, is an `escaped` element that holds the
//!   document itself;
//! - what every save changes by itself is gone: `verG`, the save dates and revision, and the
//!   random name of the core properties part;
//! - personal data and credentials read [`HIDDEN`]: author and account names, and in the
//!   publish settings every server, address, account, password and key.
//!
//! Like the importer, it reads hostile input with bounded package and XML limits and no
//! filesystem access: the caller passes the bytes in.

use std::collections::{BTreeMap, BTreeSet};

use craft_opc::{LazyPackage, Limits, Oversized};
use craft_xml::{El, Node};

/// What stands in place of a value that is not shown.
pub const HIDDEN: &str = "(hidden)";
/// The name every core properties part gets: a save gives it a new random one.
const CORE_PART: &str = "core-properties.psmdcp";
/// Escaped documents inside escaped documents followed this deep.
const MAX_INNER_DEPTH: usize = 3;
/// Largest XML part read (bytes).
const MAX_XML_PART: u64 = 64 * 1024 * 1024;
/// Characters of one value shown in a list of changes.
const MAX_SHOWN: usize = 200;

/// One part of a package.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// An XML part, cleaned as the module says.
    Xml(El),
    /// Any other part: its size and the SHA-256 of its bytes.
    Binary {
        /// Bytes.
        size: usize,
        /// Lower-case hex SHA-256.
        hash: String,
    },
    /// A part that could not be read.
    Unreadable,
}

/// The parts of a `.story` package by name.
///
/// # Errors
/// When the bytes are not a package, or it is over the limits.
pub fn parts(bytes: &[u8]) -> Result<BTreeMap<String, Part>, String> {
    let limits = Limits {
        max_entries: crate::MAX_ENTRIES,
        max_part: crate::MAX_PART_BYTES,
        max_total: crate::MAX_TOTAL_BYTES,
        max_work: crate::MAX_TOTAL_BYTES,
        oversized: Oversized::Skip,
    };
    let mut pkg = LazyPackage::open(bytes, &limits).map_err(|e| e.to_string())?;
    let names: Vec<String> = pkg.names().into_iter().map(str::to_string).collect();
    let mut out = BTreeMap::new();
    for key in names {
        let core = key.ends_with(".psmdcp");
        let xml = core || key.ends_with(".xml") || key.ends_with(".rels");
        let limit = if xml { MAX_XML_PART } else { limits.max_part };
        let name = if core {
            CORE_PART.to_string()
        } else {
            pkg.canonical(&key).unwrap_or_else(|| key.clone())
        };
        let part = match pkg.read_optional_limited(&key, limit) {
            Ok(Some(data)) if xml => crate::xml::parse(&data).map_or(Part::Unreadable, |root| {
                Part::Xml(clean(root, Place::default()))
            }),
            Ok(Some(data)) => Part::Binary {
                size: data.len(),
                hash: crate::hash::sha256_hex(&data),
            },
            _ => Part::Unreadable,
        };
        out.insert(name, part);
    }
    Ok(out)
}

/// The files of an unpacked project: a relative path and its text. XML parts are indented, and
/// `parts.txt` lists the others. A path never climbs out of the folder it is written to.
#[must_use]
pub fn files(parts: &BTreeMap<String, Part>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut list = String::new();
    for (name, part) in parts {
        match part {
            Part::Xml(root) => out.push((safe_path(name), root.to_xml_pretty("  "))),
            Part::Binary { size, hash } => {
                list.push_str(&format!("{size} bytes  {hash}  {}\n", safe_path(name)));
            }
            Part::Unreadable => list.push_str(&format!("not readable  {}\n", safe_path(name))),
        }
    }
    if !list.is_empty() {
        out.push(("parts.txt".to_string(), list));
    }
    out
}

/// What changed from one save to the next, one line per change: `+` added, `-` removed, `~`
/// changed. A line names the part and the path of elements to the change; an element is known
/// by its `g`, `id` or `name` where it has one, so a new sibling before it changes nothing.
#[must_use]
pub fn changes(before: &BTreeMap<String, Part>, after: &BTreeMap<String, Part>) -> Vec<String> {
    let mut out = Vec::new();
    let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for name in names {
        match (before.get(name), after.get(name)) {
            (Some(Part::Xml(a)), Some(Part::Xml(b))) if a.name == b.name => {
                compare(a, b, &format!("{name}: {}", a.name), &mut out);
            }
            (Some(a), Some(b)) if a != b => out.push(format!("~ {name}")),
            (Some(_), None) => out.push(format!("- {name}")),
            (None, Some(_)) => out.push(format!("+ {name}")),
            _ => {}
        }
    }
    out
}

/// Where in the package an element sits, as far as hiding goes.
#[derive(Clone, Copy, Default)]
struct Place {
    /// Escaped documents entered so far.
    depth: usize,
    /// Inside the publish settings.
    publish: bool,
    /// Inside an element whose content is private as a whole.
    private: bool,
}

/// `el` with escaped documents opened, the churn of a save removed and private values hidden.
fn clean(el: El, place: Place) -> El {
    let El {
        name,
        attrs,
        children,
    } = el;
    let id = attrs
        .iter()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.as_str());
    let prop = |wanted: &str| name == "prop" && id == Some(wanted);
    let mut place = Place {
        publish: place.publish || prop("3"),
        ..place
    };
    // The author's name is the text of property 18; its number stays in view.
    let author = prop("18");
    place.private |= is_private(&name, place.publish);
    let core_rel = name == "Relationship"
        && attrs
            .iter()
            .any(|(k, v)| k == "Target" && v.ends_with(".psmdcp"));

    let mut out = El::new(name);
    for (key, value) in attrs {
        if key == "verG" || (core_rel && key == "Id") {
            continue;
        }
        if core_rel && key == "Target" {
            out.attrs.push((key, CORE_PART.to_string()));
        } else if value.trim_start().starts_with('<') {
            out.push(escaped(&format!("@{key}"), &value, place));
        } else {
            let hide = place.private || is_private(&key, place.publish);
            out.attrs.push((key, shown(value, hide)));
        }
    }
    place.private |= author;
    let core = out.name == "coreProperties";
    for child in children {
        match child {
            Node::El(c) if core && is_save_stamp(&c.name) => {}
            Node::El(c) => out.push(clean(c, place)),
            Node::Text(t) | Node::CData(t) => {
                if t.trim_start().starts_with('<') {
                    out.push(escaped("text", &t, place));
                } else {
                    out.push(shown(t, place.private));
                }
            }
            Node::Pi { .. } | Node::Comment(_) => {}
        }
    }
    out
}

/// An escaped document as an element. One that cannot be read is not shown: what it holds is
/// not known, so nothing in it could be hidden.
fn escaped(of: &str, text: &str, place: Place) -> El {
    let out = El::new("escaped").with_attr("of", of);
    let inner = Place {
        depth: place.depth.saturating_add(1),
        ..place
    };
    match crate::xml::parse(text.trim().as_bytes()) {
        Ok(doc) if inner.depth <= MAX_INNER_DEPTH => out.with_child(clean(doc, inner)),
        _ => out.with_attr("unreadable", "true"),
    }
}

/// What each save writes anew in the core properties.
fn is_save_stamp(name: &str) -> bool {
    matches!(name, "created" | "modified" | "revision" | "lastPrinted")
}

/// Whether an element or attribute of this name holds a person, an account or a credential.
/// The publish settings also hold the servers and folders a course is sent to.
fn is_private(name: &str, publish: bool) -> bool {
    const ANYWHERE: [&str; 11] = [
        "password",
        "passwd",
        "pwd",
        "secret",
        "credential",
        "username",
        "login",
        "email",
        "author",
        "creator",
        "lastmodifiedby",
    ];
    const PUBLISH: [&str; 15] = [
        "user", "pass", "server", "host", "url", "uri", "ftp", "account", "tenant", "token",
        "auth", "key", "endpoint", "path", "folder",
    ];
    let name = name.to_ascii_lowercase();
    ANYWHERE.iter().any(|p| name.contains(p))
        || (publish && PUBLISH.iter().any(|p| name.contains(p)))
}

/// A value as it may be shown. Hidden ones keep only whether they are empty or a yes or no.
fn shown(value: String, hide: bool) -> String {
    let plain = matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "" | "true" | "false"
    );
    if hide && !plain {
        return HIDDEN.to_string();
    }
    without_account(value)
}

/// A Windows path without the account name in it (`C:\Users\…\file`).
fn without_account(value: String) -> String {
    const USERS: &str = "\\users\\";
    let Some(at) = value.to_ascii_lowercase().find(USERS) else {
        return value;
    };
    let start = at.saturating_add(USERS.len());
    let (Some(head), Some(tail)) = (value.get(..start), value.get(start..)) else {
        return value;
    };
    let rest = tail.find('\\').and_then(|i| tail.get(i..)).unwrap_or("");
    // One value can hold a list of paths.
    format!("{head}{HIDDEN}{}", without_account(rest.to_string()))
}

/// A part name as a relative path: no empty, `.` or `..` step, and only plain characters.
fn safe_path(name: &str) -> String {
    let steps: Vec<String> = name
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.chars().all(|c| c == '.') {
                return "_".repeat(s.len());
            }
            s.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._-[]".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect()
        })
        .collect();
    steps.join("/")
}

/// The text an element holds itself, without the space between its children.
fn own_text(el: &El) -> String {
    let text: String = el
        .children
        .iter()
        .filter_map(|n| match n {
            Node::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    text.trim().to_string()
}

/// A value for one line of a report.
fn quoted(value: &str) -> String {
    let short: String = value.chars().take(MAX_SHOWN).collect();
    let more = if short.len() < value.len() { "…" } else { "" };
    format!("{short:?}{more}")
}

/// The child elements with what each is known by: its name and its `g`, `id` or `name`, a
/// relationship by its target. Siblings known by the same thing are numbered.
fn keyed(el: &El) -> Vec<(String, &El)> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    el.elements()
        .map(|c| {
            let by = ["Target", "g", "id", "Id", "name", "of"]
                .into_iter()
                .find_map(|k| c.attr(k).filter(|v| !v.is_empty()).map(|v| (k, v)));
            let key = by.map_or_else(
                || c.name.clone(),
                |(k, v)| format!("{}[{k}={}]", c.name, quoted(v)),
            );
            let n = seen.entry(key.clone()).or_default();
            *n = n.saturating_add(1);
            let key = if *n > 1 { format!("{key}#{n}") } else { key };
            (key, c)
        })
        .collect()
}

fn compare(a: &El, b: &El, path: &str, out: &mut Vec<String>) {
    for (k, v) in &a.attrs {
        match b.attr(k) {
            None => out.push(format!("- {path} @{k} = {}", quoted(v))),
            Some(w) if w != v => {
                out.push(format!("~ {path} @{k}: {} → {}", quoted(v), quoted(w)));
            }
            Some(_) => {}
        }
    }
    for (k, v) in &b.attrs {
        if a.attr(k).is_none() {
            out.push(format!("+ {path} @{k} = {}", quoted(v)));
        }
    }
    let (x, y) = (own_text(a), own_text(b));
    if x != y {
        out.push(format!("~ {path} text: {} → {}", quoted(&x), quoted(&y)));
    }

    let (old, new) = (keyed(a), keyed(b));
    let old_by: BTreeMap<&str, &El> = old.iter().map(|(k, e)| (k.as_str(), *e)).collect();
    let new_by: BTreeMap<&str, &El> = new.iter().map(|(k, e)| (k.as_str(), *e)).collect();
    let stayed = |list: &[(String, &El)]| -> Vec<String> {
        list.iter()
            .map(|(k, _)| k)
            .filter(|k| old_by.contains_key(k.as_str()) && new_by.contains_key(k.as_str()))
            .cloned()
            .collect()
    };
    if stayed(&old) != stayed(&new) {
        out.push(format!("~ {path}: children in another order"));
    }
    for (key, child) in &old {
        let path = format!("{path} › {key}");
        match new_by.get(key.as_str()) {
            Some(other) => compare(child, other, &path, out),
            None => whole(child, '-', &path, out),
        }
    }
    for (key, child) in &new {
        if !old_by.contains_key(key.as_str()) {
            whole(child, '+', &format!("{path} › {key}"), out);
        }
    }
}

/// An element that is only in one of the two saves, with everything inside it.
fn whole(el: &El, sign: char, path: &str, out: &mut Vec<String>) {
    let mut line = format!("{sign} {path}");
    for (k, v) in &el.attrs {
        line.push_str(&format!(" {k}={}", quoted(v)));
    }
    let text = own_text(el);
    if !text.is_empty() {
        line.push_str(&format!(" text={}", quoted(&text)));
    }
    out.push(line);
    for (key, child) in keyed(el) {
        whole(child, sign, &format!("{path} › {key}"), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{esc, zip};

    const A: &str = "aaaaaaaa-0000-0000-0000-000000000001";
    const B: &str = "aaaaaaaa-0000-0000-0000-000000000002";

    fn slide(shapes: &str) -> BTreeMap<String, Part> {
        let xml = format!("<sld><shapeLst>{shapes}</shapeLst></sld>");
        parts(&zip(&[("story/slides/slide1.xml", xml.into_bytes())])).unwrap()
    }

    #[test]
    fn a_save_that_changes_nothing_shows_nothing() {
        let save = |version: &str, date: &str, core: &str| {
            let core_part = format!("meta/{core}.psmdcp");
            parts(&zip(&[
                (
                    "_rels/.rels",
                    format!(r#"<Relationships><Relationship Id="R{version}" Type="core-properties" Target="/meta/{core}.psmdcp" /></Relationships>"#).into_bytes(),
                ),
                (
                    core_part.as_str(),
                    format!("<coreProperties><title>One</title><modified>{date}</modified><revision>{version}</revision></coreProperties>").into_bytes(),
                ),
                (
                    "story/slides/slide1.xml",
                    format!(r#"<sld g="{A}" verG="{version}" />"#).into_bytes(),
                ),
            ]))
            .unwrap()
        };
        let before = save("1", "2001-01-01", "0a0a");
        let after = save("2", "2002-02-02", "0b0b");
        assert_eq!(changes(&before, &after), Vec::<String>::new());
    }

    #[test]
    fn a_change_is_named_by_the_object_it_is_in() {
        let one = format!(r#"<rect g="{A}" rot="0" />"#);
        let before = slide(&one);
        let after = slide(&format!(
            r#"<rect g="{B}" rot="5" /><rect g="{A}" rot="90" />"#
        ));
        assert_eq!(
            changes(&before, &after),
            [
                format!(
                    r#"~ story/slides/slide1.xml: sld › shapeLst › rect[g="{A}"] @rot: "0" → "90""#
                ),
                format!(
                    r#"+ story/slides/slide1.xml: sld › shapeLst › rect[g="{B}"] g="{B}" rot="5""#
                ),
            ]
        );
        let gone = changes(&before, &slide(""));
        assert_eq!(gone.len(), 1);
        assert!(gone.iter().all(|l| l.starts_with("- ")), "{gone:?}");
    }

    #[test]
    fn a_new_order_is_a_change() {
        let (a, b) = (
            format!(r#"<rect g="{A}" />"#),
            format!(r#"<rect g="{B}" />"#),
        );
        assert_eq!(
            changes(&slide(&format!("{a}{b}")), &slide(&format!("{b}{a}"))),
            ["~ story/slides/slide1.xml: sld › shapeLst: children in another order"]
        );
    }

    #[test]
    fn escaped_documents_are_opened_in_text_and_attributes() {
        let shape = |size: u32| {
            let doc = esc(&format!(
                r#"<Document><Span FontSize="{size}" /></Document>"#
            ));
            format!(r#"<textBox g="{A}" data="{doc}"><text>{doc}</text></textBox>"#)
        };
        let (before, after) = (slide(&shape(10)), slide(&shape(12)));
        let lines = changes(&before, &after);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines
                .iter()
                .all(|l| l.ends_with(r#"@FontSize: "10" → "12""#))
        );
        let files = files(&before);
        let (_, xml) = files.first().unwrap();
        assert!(xml.contains(r#"<escaped of="@data">"#), "{xml}");
        assert!(xml.contains(r#"<Span FontSize="10"/>"#), "{xml}");
    }

    #[test]
    fn people_accounts_and_credentials_are_hidden() {
        let state = esc(
            r#"<state><lms type="Scorm1_2" url="PRIVATE" /><ftp name="PRIVATE"><port>PRIVATE</port></ftp><lrs encodedPassword="PRIVATE" savePassword="true" /></state>"#,
        );
        let broken = esc(r#"<state password="PRIVATE">"#);
        let story = format!(
            r#"<story><propLst><prop id="3">{state}</prop><prop id="18">PRIVATE</prop></propLst><other>{broken}</other><media src="C:\Users\PRIVATE\one.png" /></story>"#
        );
        let core = "<coreProperties><creator>PRIVATE</creator><lastModifiedBy>PRIVATE</lastModifiedBy></coreProperties>";
        let parts = parts(&zip(&[
            ("story/story.xml", story.into_bytes()),
            ("meta/0a.psmdcp", core.as_bytes().to_vec()),
        ]))
        .unwrap();
        let text: String = files(&parts).into_iter().map(|(_, t)| t).collect();
        assert!(!text.contains("PRIVATE"), "{text}");
        assert!(text.contains(r#"type="Scorm1_2""#), "{text}");
        assert!(text.contains(r#"<prop id="18">(hidden)</prop>"#), "{text}");
        assert!(text.contains(r#"savePassword="true""#), "{text}");
        assert!(text.contains("one.png"), "{text}");
    }

    #[test]
    fn a_part_name_cannot_leave_the_folder() {
        assert_eq!(safe_path("../../a/b.xml"), "__/__/a/b.xml");
        assert_eq!(safe_path("/story\\..\\c:d.xml"), "story/__/c_d.xml");
        assert_eq!(safe_path("[Content_Types].xml"), "[Content_Types].xml");
    }

    #[test]
    fn other_parts_are_listed_and_compared_by_content() {
        let save = |bytes: &[u8]| {
            parts(&zip(&[
                ("story/media/one.png", bytes.to_vec()),
                ("story/broken.xml", b"nothing".to_vec()),
            ]))
            .unwrap()
        };
        assert_eq!(
            changes(&save(b"one"), &save(b"two")),
            ["~ story/media/one.png"]
        );
        let files = files(&save(b"one"));
        let (name, list) = files.first().unwrap();
        assert_eq!(name, "parts.txt");
        assert!(list.contains("3 bytes") && list.contains("not readable  story/broken.xml"));
    }

    #[test]
    fn bytes_that_are_not_a_package_are_an_error() {
        assert!(parts(b"nothing").is_err());
    }
}
