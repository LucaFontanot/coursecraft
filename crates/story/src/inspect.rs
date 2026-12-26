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
//! - personal data and credentials read [`HIDDEN`]. In the document properties and the
//!   publish settings that is every value except the few known to be harmless. Elsewhere it
//!   is author and account names, passwords, and every file path and file name, of which only
//!   a known extension is kept: a path names a machine and its user, a file name can name a
//!   client.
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
/// Characters of one step of an output path (file systems take 255 bytes).
const MAX_STEP: usize = 100;
/// Document properties that say nothing about a person, a company or a course.
const PLAIN_PROPERTIES: [&str; 5] = [
    "Properties",
    "coreProperties",
    "AppVersion",
    "Application",
    "version",
];
/// Publish settings whose words are the format's own.
const PLAIN_PUBLISH: [&str; 6] = [
    "type",
    "edition",
    "reporting",
    "trackingmode",
    "resumereporting",
    "encoding",
];
/// Extensions kept from a hidden path or file name.
const EXTENSIONS: [&str; 35] = [
    "avi", "bmp", "csv", "doc", "docx", "emf", "gif", "htm", "html", "jpeg", "jpg", "js", "json",
    "m4a", "mov", "mp3", "mp4", "ogg", "otf", "pdf", "png", "ppt", "pptx", "srt", "story", "svg",
    "ttf", "txt", "vtt", "wav", "webp", "wmf", "wmv", "xls", "xlsx",
];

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
        let name = if core && !out.contains_key(CORE_PART) {
            CORE_PART.to_string()
        } else {
            pkg.canonical(&key).unwrap_or_else(|| key.clone())
        };
        let place = Place {
            properties: core || key.starts_with("docprops/"),
            ..Place::default()
        };
        let part = match pkg.read_optional_limited(&key, limit) {
            Ok(Some(data)) if xml => crate::xml::parse(&data)
                .map_or(Part::Unreadable, |root| Part::Xml(clean(root, place))),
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
/// `parts.txt` lists the others. A path never climbs out of the folder it is written to, and
/// no two are the same, whatever the letter case.
#[must_use]
pub fn files(parts: &BTreeMap<String, Part>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut list = String::new();
    let mut used = Used::default();
    // Taken first, so that no part gets the name of the list.
    let list_name = used.path("parts.txt");
    for (name, part) in parts {
        match part {
            Part::Xml(root) => out.push((used.path(name), root.to_xml_pretty("  "))),
            Part::Binary { size, hash } => {
                list.push_str(&format!("{size} bytes  {hash}  {}\n", safe_path(name)));
            }
            Part::Unreadable => list.push_str(&format!("not readable  {}\n", safe_path(name))),
        }
    }
    if !list.is_empty() {
        out.push((list_name, list));
    }
    out
}

/// What changed from one save to the next, one line per change: `+` added, `-` removed, `~`
/// changed. A line names the part and the path of elements to the change; an element is known
/// by its `g`, `id` or `name` where it has one, so a new sibling before it changes nothing.
/// A line holds no control character, so it is safe to print.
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
    out.iter().map(|line| printable(line)).collect()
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
    /// Inside the document properties.
    properties: bool,
    /// Inside a list of the package's own parts, whose names stay as they are.
    package: bool,
}

impl Place {
    /// The value of the attribute `key` (`None`: text) as it may be shown here.
    fn shown(self, key: Option<&str>, value: &str) -> String {
        let word = value.trim();
        if word.is_empty() || matches!(word.to_ascii_lowercase().as_str(), "true" | "false") {
            return value.to_string();
        }
        // `media@source` is a path too, or what is left of one.
        let private = self.private || key.is_some_and(|k| k == "source" || is_private(k));
        let publish = self.publish
            && !key.is_some_and(|k| PLAIN_PUBLISH.contains(&k))
            && (key.is_some_and(is_account) || word.parse::<f64>().is_err());
        if private || publish {
            return HIDDEN.to_string();
        }
        if !self.package
            && let Some(name) = hidden_file_name(word)
        {
            return name;
        }
        without_paths(value)
    }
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
    let outside = attrs
        .iter()
        .any(|(k, v)| k == "TargetMode" && v == "External");
    let mut place = Place {
        publish: place.publish || (name == "prop" && id == Some("3")),
        // The feature list of `docProps` holds the format's own words.
        properties: place.properties && name != "features",
        package: (place.package || matches!(name.as_str(), "Relationships" | "Types")) && !outside,
        ..place
    };
    // A project setting is a number without a name. One holds the author's name and one the
    // project's version; text in any other is not known, so it is hidden too.
    let setting = name == "prop" && id.is_some() && id != Some("24");
    place.private |= is_private(&name)
        // The files an encoder read and wrote.
        || matches!(name.as_str(), "input" | "output")
        || (place.publish && is_account(&name))
        || (place.properties && !PLAIN_PROPERTIES.contains(&name.as_str()));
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
            let value = place.shown(Some(&key), &value);
            out.attrs.push((key, value));
        }
    }
    let core = out.name == "coreProperties";
    for child in children {
        match child {
            Node::El(c) if core && is_save_stamp(&c.name) => {}
            Node::El(c) => out.push(clean(c, place)),
            Node::Text(t) | Node::CData(t) => {
                if t.trim_start().starts_with('<') {
                    out.push(escaped("text", &t, place));
                } else {
                    let text = Place {
                        private: place.private || (setting && t.trim().parse::<f64>().is_err()),
                        ..place
                    };
                    out.push(text.shown(None, &t));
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

/// Whether an element or attribute of this name holds a person, a credential or a place on
/// the author's machine, wherever it is.
fn is_private(name: &str) -> bool {
    const NAMES: [&str; 17] = [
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
        "company",
        "backuppath",
        "origfile",
        "originalurl",
        "displayname",
        "reviewer",
    ];
    contains_any(name, &NAMES)
}

/// Whether a publish setting of this name holds an account or an address. There even a
/// number is hidden.
fn is_account(name: &str) -> bool {
    const NAMES: [&str; 16] = [
        "user",
        "pass",
        "server",
        "host",
        "url",
        "uri",
        "ftp",
        "account",
        "tenant",
        "token",
        "auth",
        "key",
        "endpoint",
        "path",
        "folder",
        "directory",
    ];
    contains_any(name, &NAMES)
}

fn contains_any(name: &str, parts: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    parts.iter().any(|p| name.contains(p))
}

/// The extension a hidden path or file name keeps, when it is a known one.
fn extension(path: &str) -> Option<&'static str> {
    let (_, end) = path.trim_end().rsplit_once('.')?;
    EXTENSIONS
        .iter()
        .copied()
        .find(|e| e.eq_ignore_ascii_case(end))
}

/// A value that is only a file name, or a relative path to one, without the name.
fn hidden_file_name(value: &str) -> Option<String> {
    if value.contains("://") || value.contains(['\n', '\r']) {
        return None;
    }
    extension(value).map(|e| format!("{HIDDEN}.{e}"))
}

/// `value` with every file path in it hidden: a drive letter, a network share, a home
/// folder or a `file:` address. A path may hold spaces, so where it ends in a longer text
/// is not known, and it is hidden up to a character no file name has.
fn without_paths(value: &str) -> String {
    let mut out = String::new();
    let mut before: Option<char> = None;
    let mut rest = value;
    while let Some(c) = rest.chars().next() {
        let len = if starts_path(before, rest) {
            let end = rest
                .find(['\n', '\r', '"', '<', '>', '|'])
                .unwrap_or(rest.len());
            let path = rest.get(..end).unwrap_or_default();
            out.push_str(HIDDEN);
            if let Some(e) = extension(path) {
                out.push('.');
                out.push_str(e);
            }
            before = path.chars().next_back();
            end
        } else {
            out.push(c);
            before = Some(c);
            c.len_utf8()
        };
        rest = rest.get(len..).unwrap_or_default();
    }
    out
}

/// Whether a file path starts at the start of `rest`, which follows `before`.
fn starts_path(before: Option<char>, rest: &str) -> bool {
    let at = |p: &str| {
        rest.get(..p.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(p))
    };
    if ["/home/", "/users/", "\\users\\", "\\home\\"]
        .into_iter()
        .any(at)
    {
        return true;
    }
    // `\\server\share`.
    if let Some(share) = rest.strip_prefix("\\\\") {
        return share
            .split_once('\\')
            .is_some_and(|(host, _)| !host.is_empty() && !host.contains(char::is_whitespace));
    }
    // `http:` has a letter before its `p:`, a drive does not.
    if before.is_some_and(char::is_alphanumeric) {
        return false;
    }
    let drive = matches!(
        rest.as_bytes(),
        [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic()
    );
    drive || (at("file:") && rest.chars().nth(5).is_some_and(|c| !c.is_whitespace()))
}

/// The output paths given out so far, in lower case.
#[derive(Default)]
struct Used {
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
    /// The last number given to a path that was taken.
    numbers: BTreeMap<String, usize>,
}

impl Used {
    /// A path for the part `name` that no other part has. A second one gets a number; one
    /// under a path that is already a file is written beside it, not in it.
    fn path(&mut self, name: &str) -> String {
        let mut wanted = safe_path(name);
        if folders(&wanted.to_ascii_lowercase()).any(|f| self.files.contains(f)) {
            wanted = wanted.replace('/', "_");
        }
        let mut path = wanted.clone();
        while self.taken(&path) {
            let n = self.numbers.entry(wanted.to_ascii_lowercase()).or_insert(1);
            *n = n.saturating_add(1);
            let (stem, end) = match wanted.rsplit_once('.') {
                Some((stem, end)) if !end.contains('/') => (stem, format!(".{end}")),
                _ => (wanted.as_str(), String::new()),
            };
            path = format!("{stem}-{n}{end}");
        }
        let key = path.to_ascii_lowercase();
        self.folders.extend(folders(&key).map(str::to_string));
        self.files.insert(key);
        path
    }

    fn taken(&self, path: &str) -> bool {
        let key = path.to_ascii_lowercase();
        self.files.contains(&key) || self.folders.contains(&key)
    }
}

/// The folders above a path: `a` and `a/b` for `a/b/c.xml`.
fn folders(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .filter_map(move |(i, _)| path.get(..i))
}

/// A part name as a relative path: no empty, `.` or `..` step, only plain characters, and no
/// step too long for a file system.
fn safe_path(name: &str) -> String {
    let steps: Vec<String> = name
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.chars().all(|c| c == '.') {
                return "_".to_string();
            }
            let plain: String = s
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._-[]".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            // One byte a character by now; the end holds the extension.
            let start = plain.len().saturating_sub(MAX_STEP);
            plain.get(start..).unwrap_or_default().to_string()
        })
        .collect();
    if steps.is_empty() {
        return "_".to_string();
    }
    steps.join("/")
}

/// A line without characters that move the cursor, colour the terminal or turn the text
/// around: a part or element name can hold any.
fn printable(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        let turns = matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}');
        if c.is_control() || turns {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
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

    fn written(list: &[(&str, &str)]) -> String {
        let list: Vec<(&str, Vec<u8>)> = list
            .iter()
            .map(|(name, xml)| (*name, xml.as_bytes().to_vec()))
            .collect();
        files(&parts(&zip(&list)).unwrap())
            .into_iter()
            .map(|(_, t)| t)
            .collect()
    }

    #[test]
    fn people_accounts_and_credentials_are_hidden() {
        let state = esc(
            r#"<state><lms type="Scorm1_2" url="PRIVATE" lessonId="PRIVATE" /><ftp name="PRIVATE" directory="PRIVATE" account="12345"><port>PRIVATE</port></ftp><lrs encodedPassword="PRIVATE" savePassword="true" /><other text="PRIVATE">PRIVATE</other></state>"#,
        );
        let broken = esc(r#"<state password="PRIVATE">"#);
        let story = format!(
            r#"<story><propLst><prop id="3">{state}</prop><prop id="18">PRIVATE</prop><prop id="99">PRIVATE</prop><prop id="24">1.2</prop></propLst><other>{broken}</other><media origFile="PRIVATE" source="PRIVATE" displayName="PRIVATE" /><encPkg><input>PRIVATE</input></encPkg></story>"#
        );
        let text = written(&[("story/story.xml", &story)]);
        assert!(
            !text.contains("PRIVATE") && !text.contains("12345"),
            "{text}"
        );
        assert!(text.contains(r#"type="Scorm1_2""#), "{text}");
        assert!(text.contains(r#"savePassword="true""#), "{text}");
        assert!(text.contains(r#"<prop id="18">(hidden)</prop>"#), "{text}");
        assert!(text.contains(r#"<prop id="24">1.2</prop>"#), "{text}");
    }

    #[test]
    fn document_properties_are_hidden_unless_they_are_known() {
        let app = "<Properties><Application>Tool</Application><AppVersion>3.1</AppVersion><Company>PRIVATE</Company><BackupPath>PRIVATE</BackupPath><Unknown kind=\"PRIVATE\"><Deeper>PRIVATE</Deeper></Unknown></Properties>";
        let core = "<coreProperties><title>PRIVATE</title><creator>PRIVATE</creator><lastModifiedBy>PRIVATE</lastModifiedBy></coreProperties>";
        let features = r#"<features><OneFeature description="Plain words" /></features>"#;
        let text = written(&[
            ("docProps/app.xml", app),
            ("docProps/featureManifest.xml", features),
            ("meta/0a.psmdcp", core),
        ]);
        assert!(!text.contains("PRIVATE"), "{text}");
        assert!(text.contains("<Application>Tool</Application>"), "{text}");
        assert!(text.contains("<AppVersion>3.1</AppVersion>"), "{text}");
        assert!(text.contains("Plain words"), "{text}");
    }

    #[test]
    fn a_file_path_keeps_only_its_extension() {
        for path in [
            r"C:\Users\someone\a client\one.png",
            "d:/work/a client/one.PNG",
            r"\\server\share\one.png",
            "/home/someone/one.png",
            "/Users/someone/one.png",
            r"\Users\someone\one.png",
            "file:///C:/work/one.png",
            "FILE:one.png",
            "a client/one.png",
            "one.png",
        ] {
            let shown = Place::default().shown(Some("src"), path);
            assert_eq!(shown, "(hidden).png", "{path}");
        }
        for (text, shown) in [
            (r"C:\work\a client", "(hidden)"),
            (r"C:\work\a client.unknown", "(hidden)"),
            (
                "saved to C:\\work\\one.png\nand sent",
                "saved to (hidden).png\nand sent",
            ),
            (r"see \\server\share\a client for more", "see (hidden)"),
            (
                r#"open("file:///home/someone/a.b") or "/home/x""#,
                r#"open("(hidden)") or "(hidden)""#,
            ),
        ] {
            assert_eq!(Place::default().shown(None, text), shown);
        }
        for plain in [
            "https://example.org/a",
            "Ratio 4:3 and/or 16:9",
            "profile: open",
            r"a \ b",
            "One. Two",
        ] {
            assert_eq!(Place::default().shown(None, plain), plain);
        }
    }

    #[test]
    fn a_long_list_of_paths_is_read_in_one_pass() {
        let value = "C:\\Users\\a\n".repeat(200_000);
        let shown = Place::default().shown(None, &value);
        assert_eq!(shown, "(hidden)\n".repeat(200_000));
        let value = r"\\a ".repeat(200_000);
        assert_eq!(Place::default().shown(None, &value), value);
    }

    #[test]
    fn parts_of_the_package_keep_their_names_but_outside_files_do_not() {
        let rels = r#"<Relationships><Relationship Id="a" Target="/story/media/one.png" /><Relationship Id="b" Target="PRIVATE.mp4" TargetMode="External" /></Relationships>"#;
        let text = written(&[("story/_rels/story.xml.rels", rels)]);
        assert!(text.contains("/story/media/one.png"), "{text}");
        assert!(!text.contains("PRIVATE"), "{text}");
    }

    #[test]
    fn a_part_name_cannot_leave_the_folder() {
        assert_eq!(safe_path("../../a/b.xml"), "_/_/a/b.xml");
        assert_eq!(safe_path("/story\\..\\c:d.xml"), "story/_/c_d.xml");
        assert_eq!(safe_path("[Content_Types].xml"), "[Content_Types].xml");
    }

    #[test]
    fn two_parts_never_share_an_output_path() {
        let mut used = Used::default();
        let paths: Vec<String> = [
            "a b.xml",
            "a_b.xml",
            "A?b.xml",
            "a_b-2.xml",
            "x.xml",
            "x.xml/y.xml",
            "d/e.xml",
            "d",
        ]
        .into_iter()
        .map(|n| used.path(n))
        .collect();
        assert_eq!(
            paths,
            [
                "a_b.xml",
                "a_b-2.xml",
                "A_b-3.xml",
                "a_b-2-2.xml",
                "x.xml",
                "x.xml_y.xml",
                "d/e.xml",
                "d-2",
            ]
        );
        assert!(safe_path(&format!("{}.xml", "é".repeat(300))).len() <= MAX_STEP);

        let both = parts(&zip(&[
            ("story/a b.xml", b"<one />".to_vec()),
            ("story/a_b.xml", b"<two />".to_vec()),
        ]))
        .unwrap();
        let text: String = files(&both).into_iter().map(|(_, t)| t).collect();
        assert!(text.contains("<one/>") && text.contains("<two/>"), "{text}");
    }

    #[test]
    fn a_line_never_carries_control_characters() {
        let odd = BTreeMap::from([("story/\u{1b}[2J\u{202e}.xml".to_string(), Part::Unreadable)]);
        let lines = changes(&BTreeMap::new(), &odd);
        assert_eq!(lines, ["+ story/\\u{1b}[2J\\u{202e}.xml"]);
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
