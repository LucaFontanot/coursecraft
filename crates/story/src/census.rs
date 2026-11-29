//! Schema census: walk `.story` packages and record every element, attribute,
//! parent and child seen, with the kind of each value and, for enum-like
//! fields, the values themselves and what else appears with each value.
//!
//! It is the measuring tool behind the format catalog
//! (`docs/formats/story/schema/`): `cargo xtask story-schema <folder>` runs it
//! over a local sample folder. Samples never enter the repository, so the
//! output is built to be safe to commit:
//!
//! - no part names, file names, text content or media;
//! - a value is printed only when it is a short token (no spaces), its field
//!   has few distinct values, and it was seen in at least `min_files`
//!   different projects (content one author typed rarely repeats across
//!   projects; the format's own enum values do);
//! - fields whose name says they hold names, titles, text, paths, addresses or
//!   credentials never print values.
//!
//! Like the importer, it reads hostile input with bounded package and XML
//! limits and no filesystem access: the caller passes the bytes in.

use std::collections::BTreeMap;

use craft_opc::{LazyPackage, Limits as OpcLimits};
use craft_xml::El;
use serde_json::{Map, Value, json};

use crate::xml::parse;

/// Distinct values tracked per field before it counts as open (coordinates, ids).
const MAX_VALUES: usize = 48;
/// Longest value that can count as a token.
const MAX_TOKEN_LEN: usize = 40;
/// Escaped documents inside escaped documents followed this deep.
const MAX_INNER_DEPTH: usize = 3;
/// Largest XML part read (bytes).
const MAX_XML_PART: u64 = 64 * 1024 * 1024;

/// The kind of one attribute value or text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Empty,
    Bool,
    Int,
    Float,
    /// A "not set" number: `±3.4028235E+38`, `-2147483648`, `NaN`.
    Sentinel,
    Guid,
    Color,
    Duration,
    Token,
    Base64,
    Path,
    Xml,
    Text,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Float => "float",
            Self::Sentinel => "unset",
            Self::Guid => "guid",
            Self::Color => "color",
            Self::Duration => "duration",
            Self::Token => "token",
            Self::Base64 => "base64",
            Self::Path => "path",
            Self::Xml => "xml",
            Self::Text => "text",
        }
    }

    /// Kinds whose values may be listed (subject to the privacy rules).
    fn listable(self) -> bool {
        matches!(
            self,
            Self::Empty | Self::Bool | Self::Int | Self::Float | Self::Sentinel | Self::Token
        )
    }
}

fn is_guid(v: &str) -> bool {
    let b = v.as_bytes();
    let v = v.trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = v.split('-').collect();
    b.len() >= 36
        && parts.len() == 5
        && parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn classify(raw: &str) -> Kind {
    let v = raw.trim();
    if v.is_empty() {
        return Kind::Empty;
    }
    if v.starts_with('<') {
        return Kind::Xml;
    }
    if matches!(v, "true" | "false" | "True" | "False") {
        return Kind::Bool;
    }
    if matches!(
        v,
        "NaN" | "3.4028235E+38" | "-3.4028235E+38" | "-2147483648"
    ) {
        return Kind::Sentinel;
    }
    if v.parse::<i64>().is_ok() {
        return Kind::Int;
    }
    if v.parse::<f64>().is_ok_and(f64::is_finite) {
        return Kind::Float;
    }
    if is_guid(v) {
        return Kind::Guid;
    }
    if let Some(hex) = v.strip_prefix('#')
        && matches!(hex.len(), 6 | 8)
        && hex.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Kind::Color;
    }
    if v.starts_with("PT") && crate::xml::iso_duration_ms(v).is_some() {
        return Kind::Duration;
    }
    if v.contains('\\') || v.contains(":/") || v.starts_with('/') {
        return Kind::Path;
    }
    let token = |c: char| c.is_ascii_alphanumeric() || "_.,+-:#()".contains(c);
    if v.len() <= MAX_TOKEN_LEN && v.chars().all(token) {
        return Kind::Token;
    }
    if v.len() > MAX_TOKEN_LEN
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
    {
        return Kind::Base64;
    }
    Kind::Text
}

/// Field names whose values are never printed: they hold what people typed or
/// where their machine and accounts are.
fn private_field(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "name", "title", "alt", "text", "author", "user", "path", "url", "uri", "file", "pwd",
        "pass", "email", "mail", "server", "login", "host", "desc", "note", "caption", "label",
        "tooltip", "value", "str", "font", "family", "lang", "key", "secret", "token", "auth",
        "account", "tenant", "actor", "endpoint", "cred", "sign",
    ]
    .iter()
    .any(|p| n.contains(p))
}

/// One project's count is bumped once however often it repeats a thing.
#[derive(Debug, Default, Clone)]
struct Seen {
    count: u64,
    files: u32,
    last_file: Option<u32>,
}

impl Seen {
    fn hit(&mut self, file: u32) {
        self.count = self.count.saturating_add(1);
        if self.last_file != Some(file) {
            self.last_file = Some(file);
            self.files = self.files.saturating_add(1);
        }
    }
}

/// What appears on an element when one of its fields holds one value.
#[derive(Debug, Default, Clone)]
struct ValueStats {
    seen: Seen,
    /// `@attr` and `<child>` items seen with this value.
    with: BTreeMap<String, u64>,
}

#[derive(Debug, Default, Clone)]
struct FieldStats {
    seen: Seen,
    kinds: BTreeMap<Kind, u64>,
    min: Option<f64>,
    max: Option<f64>,
    values: BTreeMap<String, ValueStats>,
    /// More distinct values than [`MAX_VALUES`], or a value that is not listable.
    open: bool,
}

impl FieldStats {
    fn add(&mut self, raw: &str, file: u32, items: &[String]) {
        self.seen.hit(file);
        let kind = classify(raw);
        *self.kinds.entry(kind).or_default() += 1;
        let v = raw.trim();
        if matches!(kind, Kind::Int | Kind::Float)
            && let Ok(n) = v.parse::<f64>()
        {
            self.min = Some(self.min.map_or(n, |m| m.min(n)));
            self.max = Some(self.max.map_or(n, |m| m.max(n)));
        }
        if self.open {
            return;
        }
        if !kind.listable() {
            self.open = true;
            self.values.clear();
            return;
        }
        if !self.values.contains_key(v) && self.values.len() >= MAX_VALUES {
            self.open = true;
            self.values.clear();
            return;
        }
        let stats = self.values.entry(v.to_string()).or_default();
        stats.seen.hit(file);
        for item in items {
            *stats.with.entry(item.clone()).or_default() += 1;
        }
    }
}

#[derive(Debug, Default, Clone)]
struct ElementStats {
    seen: Seen,
    /// Root element of the document it was found in (`story`, `sld`, `Document`, …).
    roots: BTreeMap<String, u64>,
    parents: BTreeMap<String, u64>,
    children: BTreeMap<String, u64>,
    /// `@attr` and `<child>` presence, once per occurrence.
    items: BTreeMap<String, u64>,
    attrs: BTreeMap<String, FieldStats>,
    text: FieldStats,
    has_text: bool,
    /// Escaped documents found in this element's text or attributes, by root name.
    inner: BTreeMap<String, u64>,
}

/// The census over every project added so far.
#[derive(Debug, Default, Clone)]
pub struct Census {
    files: u32,
    unreadable: u32,
    parts: u64,
    part_errors: u64,
    inner_docs: u64,
    elements: BTreeMap<String, ElementStats>,
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// A value that says something: not empty, not a "not set" sentinel, not the nil GUID.
fn is_set(v: &str) -> bool {
    let v = v.trim();
    !(v.is_empty() || v == crate::xml::NIL_GUID || classify(v) == Kind::Sentinel)
}

fn is_namespace_attr(name: &str) -> bool {
    name == "xmlns" || name.starts_with("xmlns:")
}

impl Census {
    /// An empty census.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Projects added (readable or not).
    #[must_use]
    pub fn files(&self) -> u32 {
        self.files
    }

    /// Distinct element names seen.
    #[must_use]
    pub fn element_count(&self) -> usize {
        self.elements.len()
    }

    /// Add one `.story` package. A package that cannot be opened counts as
    /// unreadable; a part that does not parse counts as a part error.
    pub fn add_story(&mut self, bytes: &[u8]) {
        let file = self.files;
        self.files = self.files.saturating_add(1);
        let limits = OpcLimits {
            max_entries: crate::MAX_ENTRIES,
            max_part: MAX_XML_PART,
            max_total: crate::MAX_TOTAL_BYTES,
            max_work: crate::MAX_TOTAL_BYTES,
            oversized: craft_opc::Oversized::Skip,
        };
        let Ok(mut pkg) = LazyPackage::open(bytes, &limits) else {
            self.unreadable = self.unreadable.saturating_add(1);
            return;
        };
        let names: Vec<String> = pkg
            .names()
            .into_iter()
            .filter(|n| {
                let n = n.to_ascii_lowercase();
                n.ends_with(".xml") || n.ends_with(".rels")
            })
            .map(str::to_string)
            .collect();
        for name in names {
            self.parts = self.parts.saturating_add(1);
            match pkg.read_limited(&name, MAX_XML_PART) {
                Ok(Some(data)) => match parse(&data) {
                    Ok(root) => {
                        let root_name = local(&root.name).to_string();
                        self.walk(&root, None, &root_name, file, 0);
                    }
                    Err(_) => self.part_errors = self.part_errors.saturating_add(1),
                },
                _ => self.part_errors = self.part_errors.saturating_add(1),
            }
        }
    }

    /// Add one XML document directly (tests and tools that already unpacked a part).
    pub fn add_document(&mut self, root: &El) {
        let file = self.files;
        self.files = self.files.saturating_add(1);
        let root_name = local(&root.name).to_string();
        self.walk(root, None, &root_name, file, 0);
    }

    fn inner(&mut self, raw: &str, host: &str, file: u32, depth: usize) -> Option<String> {
        if depth >= MAX_INNER_DEPTH {
            return None;
        }
        let doc = parse(raw.trim().as_bytes()).ok()?;
        self.inner_docs = self.inner_docs.saturating_add(1);
        let root_name = local(&doc.name).to_string();
        let parent = format!("{host}#xml");
        self.walk(&doc, Some(&parent), &root_name, file, depth + 1);
        Some(root_name)
    }

    fn walk(&mut self, el: &El, parent: Option<&str>, root: &str, file: u32, depth: usize) {
        let name = local(&el.name).to_string();
        let attrs: Vec<(&str, &str)> = el
            .attrs
            .iter()
            .filter(|(k, _)| !is_namespace_attr(k))
            .map(|(k, v)| (local(k), v.as_str()))
            .collect();
        let child_names: Vec<String> = el.elements().map(|c| local(&c.name).to_string()).collect();
        let mut distinct_children = child_names.clone();
        distinct_children.sort();
        distinct_children.dedup();
        // What this occurrence carries: its attributes that hold a value, its
        // children, and its children's attributes that hold a value. Comparing
        // these per value of a field shows which parameters each value uses.
        let mut items: Vec<String> = attrs
            .iter()
            .filter(|(_, v)| is_set(v))
            .map(|(k, _)| format!("@{k}"))
            .collect();
        items.extend(distinct_children.iter().map(|c| format!("<{c}>")));
        for child in el.elements() {
            let c = local(&child.name);
            for (k, v) in &child.attrs {
                if !is_namespace_attr(k) && is_set(v) {
                    items.push(format!("<{c}>@{}", local(k)));
                }
            }
        }
        items.sort();
        items.dedup();
        let text = el.text();
        let text = text.trim().to_string();

        // Escaped documents first, so their walk does not hold a borrow of this element.
        let mut inner = Vec::new();
        for (k, v) in &attrs {
            if classify(v) == Kind::Xml
                && let Some(r) = self.inner(v, &format!("{name}@{k}"), file, depth)
            {
                inner.push(r);
            }
        }
        if classify(&text) == Kind::Xml
            && let Some(r) = self.inner(&text, &name, file, depth)
        {
            inner.push(r);
        }

        let stats = self.elements.entry(name.clone()).or_default();
        stats.seen.hit(file);
        *stats.roots.entry(root.to_string()).or_default() += 1;
        if let Some(p) = parent {
            *stats.parents.entry(p.to_string()).or_default() += 1;
        }
        for c in &distinct_children {
            *stats.children.entry(c.clone()).or_default() += 1;
        }
        for item in &items {
            *stats.items.entry(item.clone()).or_default() += 1;
        }
        for (k, v) in &attrs {
            let own = format!("@{k}");
            let others: Vec<String> = items.iter().filter(|i| **i != own).cloned().collect();
            stats
                .attrs
                .entry((*k).to_string())
                .or_default()
                .add(v, file, &others);
        }
        if !text.is_empty() {
            stats.has_text = true;
            stats.text.add(&text, file, &items);
        }
        for r in inner {
            *stats.inner.entry(r).or_default() += 1;
        }

        for child in el.elements() {
            self.walk(child, Some(&name), root, file, depth);
        }
    }

    /// The census as JSON: every element with its counts, roots, parents,
    /// children, attributes (kinds, numeric range, printable values and what
    /// appears with each) and escaped documents.
    #[must_use]
    pub fn to_json(&self, min_files: u32) -> Value {
        let mut elements = Map::new();
        for (name, e) in &self.elements {
            let mut attrs = Map::new();
            for (a, f) in &e.attrs {
                attrs.insert(a.clone(), field_json(a, f, e, min_files));
            }
            let mut el = json!({
                "count": e.seen.count,
                "files": e.seen.files,
                "roots": counts(&e.roots),
                "parents": counts(&e.parents),
                "children": counts(&e.children),
                "attributes": attrs,
            });
            if e.has_text {
                el["text"] = field_json(name, &e.text, e, min_files);
            }
            if !e.inner.is_empty() {
                el["documents"] = counts(&e.inner);
            }
            elements.insert(name.clone(), el);
        }
        json!({
            "files": self.files,
            "unreadable_files": self.unreadable,
            "xml_parts": self.parts,
            "xml_part_errors": self.part_errors,
            "escaped_documents": self.inner_docs,
            "min_files_for_values": min_files,
            "elements": elements,
        })
    }

    /// The census as a Markdown catalog, one section per element.
    #[must_use]
    pub fn to_markdown(&self, min_files: u32) -> String {
        let mut out = String::new();
        out.push_str("# `.story` schema census\n\n");
        out.push_str(
            "Generated by `cargo xtask story-schema` from a local sample folder; do not edit by \
             hand. Counts say how often a thing was seen and in how many projects. Values are \
             listed only for short tokens seen in at least ",
        );
        out.push_str(&format!(
            "{min_files} projects, on fields that do not hold names, text, paths or addresses; \
             on enum-shaped fields (common values cover 90 % of uses) rarer values are listed \
             too, with their project count. `open` means the field has too many distinct \
             values to list. \"With\" lists, for one value, what sets its occurrences apart: \
             attributes that hold a value (`@a`), children (`<c>`) and children's attributes \
             that hold a value (`<c>@a`), with their share when they appear in at least half \
             of that value's occurrences and 25 points more often than overall. It shows \
             which parameters each value uses.\n\n"
        ));
        out.push_str(&format!(
            "Projects: {} ({} unreadable). XML parts: {} ({} not parsed). Escaped documents: \
             {}. Elements: {}.\n",
            self.files,
            self.unreadable,
            self.parts,
            self.part_errors,
            self.inner_docs,
            self.elements.len()
        ));
        for (name, e) in &self.elements {
            out.push_str(&format!(
                "\n## `{name}`\n\nSeen {} times in {} projects. Documents: {}.\n",
                e.seen.count,
                e.seen.files,
                list(&e.roots, 8)
            ));
            if !e.parents.is_empty() {
                out.push_str(&format!("Parents: {}.\n", list(&e.parents, 12)));
            }
            if !e.children.is_empty() {
                out.push_str(&format!("Children: {}.\n", list(&e.children, 40)));
            }
            if !e.inner.is_empty() {
                out.push_str(&format!("Escaped documents: {}.\n", list(&e.inner, 8)));
            }
            let mut fields: Vec<(String, &FieldStats)> =
                e.attrs.iter().map(|(a, f)| (format!("@{a}"), f)).collect();
            if e.has_text {
                fields.push(("text".to_string(), &e.text));
            }
            if fields.is_empty() {
                continue;
            }
            out.push_str("\n| Field | Seen | Kinds | Values |\n|---|---|---|---|\n");
            let mut variants = String::new();
            for (field, f) in &fields {
                // Element text follows the same rule as a field named after its element.
                let key = if field == "text" {
                    name.as_str()
                } else {
                    field.trim_start_matches('@')
                };
                let shown = shown_values(key, f, min_files);
                out.push_str(&format!(
                    "| `{field}` | {} ({} proj.) | {} | {} |\n",
                    f.seen.count,
                    f.seen.files,
                    kinds(f),
                    values_cell(f, &shown)
                ));
                variants.push_str(&variant_lines(field, &shown, e));
            }
            if !variants.is_empty() {
                out.push_str("\nWith:\n\n");
                out.push_str(&variants);
            }
        }
        out
    }
}

fn counts(map: &BTreeMap<String, u64>) -> Value {
    Value::Object(map.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
}

fn list(map: &BTreeMap<String, u64>, max: usize) -> String {
    let mut v: Vec<(&String, &u64)> = map.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut parts: Vec<String> = v
        .iter()
        .take(max)
        .map(|(k, n)| format!("`{}` {n}", k.replace('`', "")))
        .collect();
    if v.len() > max {
        parts.push(format!("… {} more", v.len() - max));
    }
    parts.join(", ")
}

/// Values that may be printed, in order of frequency, and whether each is rare
/// (seen in fewer than `min_files` projects). Rare values print only on
/// enum-shaped fields: ones where the common values cover at least 90 % of
/// occurrences, so the rare ones are more of the same vocabulary.
fn shown_values<'a>(
    key: &str,
    f: &'a FieldStats,
    min_files: u32,
) -> Vec<(&'a String, &'a ValueStats, bool)> {
    if f.open || private_field(key) {
        return Vec::new();
    }
    let common: u64 = f
        .values
        .values()
        .filter(|s| s.seen.files >= min_files)
        .map(|s| s.seen.count)
        .sum();
    let enum_shaped = common.saturating_mul(10) >= f.seen.count.saturating_mul(9);
    let mut v: Vec<(&String, &ValueStats, bool)> = f
        .values
        .iter()
        .map(|(k, s)| (k, s, s.seen.files < min_files))
        .filter(|(v, _, rare)| !identifying(v) && (!rare || (enum_shaped && vocabulary(v))))
        .collect();
    v.sort_by(|a, b| b.1.seen.count.cmp(&a.1.seen.count).then(a.0.cmp(b.0)));
    v
}

/// A value that points at one project however often it is seen, so it never
/// prints: a date and time (when a sample was saved, with its time zone), or an
/// id the application generated for one object (`5…` / `6…` of 11 characters,
/// `R` and a digit then 10 more).
fn identifying(v: &str) -> bool {
    let b = v.as_bytes();
    let date_time = b.len() >= 19
        && b.get(4) == Some(&b'-')
        && b.get(7) == Some(&b'-')
        && b.get(10) == Some(&b'T')
        && b.get(..4).is_some_and(|y| y.iter().all(u8::is_ascii_digit));
    let alnum = b.iter().all(u8::is_ascii_alphanumeric);
    let object_id = alnum
        && ((b.len() == 11 && b.first().is_some_and(u8::is_ascii_digit))
            || (b.len() == 12
                && b.first() == Some(&b'R')
                && b.get(1).is_some_and(u8::is_ascii_digit)));
    date_time || object_id
}

/// A rare value may print only if it looks like format vocabulary: a number,
/// a boolean or a short identifier (letters first, then letters, digits, `_`
/// or `-`). Anything else seen in few projects could be one author's content.
fn vocabulary(v: &str) -> bool {
    match classify(v) {
        Kind::Empty | Kind::Bool | Kind::Int | Kind::Float | Kind::Sentinel => true,
        Kind::Token => {
            v.len() <= 32
                && v.starts_with(|c: char| c.is_ascii_alphabetic())
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        }
        _ => false,
    }
}

fn kinds(f: &FieldStats) -> String {
    let mut k: Vec<String> = f.kinds.keys().map(|k| k.label().to_string()).collect();
    k.dedup();
    let mut s = k.join(", ");
    if let (Some(lo), Some(hi)) = (f.min, f.max) {
        s.push_str(&format!(" [{lo} … {hi}]"));
    }
    s
}

fn values_cell(f: &FieldStats, shown: &[(&String, &ValueStats, bool)]) -> String {
    if f.open {
        return "open".to_string();
    }
    let hidden = f.values.len().saturating_sub(shown.len());
    let mut parts: Vec<String> = shown
        .iter()
        .map(|(v, s, rare)| {
            let v = if v.is_empty() { "\"\"" } else { v.as_str() };
            if *rare {
                format!("`{v}` {} ({} proj.)", s.seen.count, s.seen.files)
            } else {
                format!("`{v}` {}", s.seen.count)
            }
        })
        .collect();
    if hidden > 0 {
        parts.push(format!("{hidden} not listed"));
    }
    parts.join(", ")
}

/// The items that set one value apart: present in at least half of its
/// occurrences and at least 25 points more often than across the element.
fn distinctive(s: &ValueStats, e: &ElementStats) -> Vec<(String, u64)> {
    let n = s.seen.count.max(1);
    let total = e.seen.count.max(1);
    let mut with: Vec<(String, u64)> = s
        .with
        .iter()
        .filter_map(|(item, c)| {
            let here = c.saturating_mul(100) / n;
            let overall = e.items.get(item).copied().unwrap_or(0).saturating_mul(100) / total;
            (here >= 50 && here >= overall.saturating_add(25)).then(|| (item.clone(), here))
        })
        .collect();
    with.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    with
}

/// For each listed value of a field with at least two listed values: the items
/// that set it apart.
fn variant_lines(field: &str, shown: &[(&String, &ValueStats, bool)], e: &ElementStats) -> String {
    if shown.len() < 2 {
        return String::new();
    }
    let mut out = String::new();
    for (v, s, _) in shown {
        let with = distinctive(s, e);
        if with.is_empty() {
            continue;
        }
        let items: Vec<String> = with
            .iter()
            .take(20)
            .map(|(i, p)| format!("`{i}` {p}%"))
            .collect();
        let shown_v = if v.is_empty() { "\"\"" } else { v.as_str() };
        out.push_str(&format!(
            "- `{field}` = `{shown_v}`: {}\n",
            items.join(", ")
        ));
    }
    out
}

fn field_json(key: &str, f: &FieldStats, e: &ElementStats, min_files: u32) -> Value {
    let key = key.trim_start_matches('@');
    let shown = shown_values(key, f, min_files);
    let mut o = json!({
        "count": f.seen.count,
        "files": f.seen.files,
        "kinds": Value::Object(f.kinds.iter().map(|(k, n)| (k.label().to_string(), json!(n))).collect()),
    });
    if let (Some(lo), Some(hi)) = (f.min, f.max) {
        o["min"] = json!(lo);
        o["max"] = json!(hi);
    }
    if f.open {
        o["open"] = json!(true);
    } else {
        let mut values = Map::new();
        for (v, s, _) in &shown {
            let with: Map<String, Value> = distinctive(s, e)
                .into_iter()
                .map(|(item, p)| (item, json!(p)))
                .collect();
            values.insert(
                (*v).clone(),
                json!({ "count": s.seen.count, "files": s.seen.files, "with": with }),
            );
        }
        o["values"] = Value::Object(values);
        let hidden = f.values.len().saturating_sub(shown.len());
        if hidden > 0 {
            o["values_not_listed"] = json!(hidden);
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::{Census, Kind, classify, identifying, private_field, vocabulary};
    use crate::xml::parse;

    fn add(c: &mut Census, xml: &str) {
        c.add_document(&parse(xml.as_bytes()).unwrap());
    }

    #[test]
    fn save_times_and_generated_ids_never_print() {
        assert!(identifying("2024-08-12T14:07:13.6864487+10:00"));
        assert!(identifying("5n5OXN6F6cy"));
        assert!(identifying("R5oK2ty7AzJ3"));
        assert!(!identifying("ArrowRight1"));
        assert!(!identifying("ModifiedBuiltIn"));
        assert!(!identifying("0001"));
    }

    #[test]
    fn rare_values_must_look_like_vocabulary_and_secrets_stay_private() {
        assert!(vocabulary("jumpToScene"));
        assert!(vocabulary("12"));
        assert!(!vocabulary("acme.example"));
        assert!(!vocabulary("2024Client"));
        assert!(!vocabulary("0a1b2c3d-0000-0000-0000-000000000000"));
        for f in [
            "apiKey",
            "secret",
            "authToken",
            "tenantG",
            "endpoint",
            "accountRef",
        ] {
            assert!(private_field(f), "{f}");
        }
        // Element text follows its element's name, in JSON as in Markdown.
        let mut c = Census::new();
        for _ in 0..3 {
            add(&mut c, "<r><note>hello</note><mode>free</mode></r>");
        }
        let j = c.to_json(1);
        assert_eq!(
            j["elements"]["note"]["text"]["values"],
            serde_json::json!({})
        );
        assert!(j["elements"]["mode"]["text"]["values"]["free"].is_object());
        let md = c.to_markdown(1);
        assert!(!md.contains("`hello`"));
        assert!(md.contains("`free`"));
    }

    #[test]
    fn values_are_classified_by_kind() {
        assert_eq!(classify("12"), Kind::Int);
        assert_eq!(classify("1.5"), Kind::Float);
        assert_eq!(classify("True"), Kind::Bool);
        assert_eq!(classify("3.4028235E+38"), Kind::Sentinel);
        assert_eq!(classify("0a1b2c3d-0000-0000-0000-000000000000"), Kind::Guid);
        assert_eq!(classify("#FFAA00"), Kind::Color);
        assert_eq!(classify("PT0.5S"), Kind::Duration);
        assert_eq!(classify("OnClick"), Kind::Token);
        assert_eq!(classify("C:\\Users\\someone"), Kind::Path);
        assert_eq!(classify("Hello there"), Kind::Text);
        assert_eq!(
            classify(
                "&lt;x/&gt;"
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .as_str()
            ),
            Kind::Xml
        );
    }

    #[test]
    fn enum_values_need_several_projects_and_names_never_print() {
        let mut c = Census::new();
        for i in 0..3 {
            add(
                &mut c,
                &format!(
                    r#"<sld><trig evt="click" name="Button{i}"><act kind="jump" target="x"/></trig><trig evt="hover" name="Same"><act kind="show"/></trig></sld>"#
                ),
            );
        }
        add(&mut c, r#"<sld><trig evt="drop" name="Same"/></sld>"#);
        let md = c.to_markdown(3);
        assert!(md.contains("`click` 3"), "{md}");
        assert!(md.contains("`hover` 3"), "{md}");
        // Seen in one project only: counted, not printed.
        assert!(!md.contains("`drop`"), "{md}");
        assert!(md.contains("1 not listed"), "{md}");
        // A name field never prints its values, even when repeated.
        assert!(!md.contains("Same"), "{md}");
        assert!(!md.contains("Button"), "{md}");
        // What changes with the value: the jump action carries a target.
        assert!(md.contains("- `@kind` = `jump`: `@target` 100%"), "{md}");
    }

    #[test]
    fn escaped_documents_are_walked_and_many_values_are_open() {
        let mut c = Census::new();
        for i in 0..60 {
            add(
                &mut c,
                &format!(
                    r#"<sld><shape x="{i}"><text>&lt;Document&gt;&lt;Span Text="secret words"/&gt;&lt;/Document&gt;</text></shape></sld>"#
                ),
            );
        }
        let j = c.to_json(3);
        assert_eq!(j["elements"]["shape"]["attributes"]["x"]["open"], true);
        assert_eq!(j["elements"]["shape"]["attributes"]["x"]["max"], 59.0);
        assert_eq!(j["elements"]["text"]["documents"]["Document"], 60);
        assert_eq!(j["elements"]["Document"]["parents"]["text#xml"], 60);
        assert!(j["elements"]["Span"]["attributes"]["Text"]["kinds"]["text"] == 60);
        let all = j.to_string() + &c.to_markdown(3);
        assert!(!all.contains("secret"), "{all}");
    }
}
