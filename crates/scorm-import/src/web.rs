//! Interactive SCO pages: the resource's files are copied as a web folder, with a local SCORM
//! API inserted in every page, and one slide plays the launch page in a `web` object.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use coursecraft_course::{
    WEB_MAX_BYTES, WEB_MAX_FILES, is_safe_media_path, is_valid_web_entry, is_valid_web_folder_path,
    web_folder_within_caps,
};
use craft_html::{Lexer, Token, escape_dq};
use serde_json::Value;

use crate::build::Ctx;
use crate::html::decode;
use crate::manifest::Resource;
use crate::package::resolve;
use crate::report::Note;
use crate::slides::{self, web_object};

/// The local SCORM API, plain ES5.
const API_STUB: &str = include_str!("api_stub.js");

/// Name of the page that forwards to a launch address that has a query or fragment.
const LAUNCH_PAGE: &str = "coursecraft-launch.html";

/// Longest folder name made from a resource identifier, in characters.
const MAX_FOLDER_ID: usize = 60;

/// Longest reference read from a page, in bytes.
const MAX_REFERENCE: usize = 2048;

/// What the import knows about the web folders made so far.
#[derive(Default)]
pub(crate) struct WebState {
    /// Resource id to `(folder, entry)`, or `None` when the resource went over the caps.
    folders: HashMap<String, Option<(String, String)>>,
    taken: BTreeSet<String>,
    /// Bytes copied into all web folders, against the package's total limit.
    bytes: u64,
    placeholder_noted: bool,
}

/// The folder name for a resource: `sco-` and the identifier with every character outside
/// `[A-Za-z0-9_-]` as `-`, then `-2`, `-3` on a clash. The name is added to `taken`.
pub(crate) fn folder_name(resource_id: &str, taken: &mut BTreeSet<String>) -> String {
    let id: String = resource_id
        .chars()
        .take(MAX_FOLDER_ID)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let base = format!("sco-{id}");
    let mut name = base.clone();
    let mut n = 2u32;
    while !taken.insert(name.clone()) {
        name = format!("{base}-{n}");
        n += 1;
    }
    name
}

/// `html` with the local SCORM API inserted after the first `<head …>`, else at the start.
#[cfg(test)]
pub(crate) fn inject_api(html: &str) -> String {
    let out = inject_api_bytes(html.as_bytes());
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Page bytes with the local SCORM API inserted after the first `<head …>` start tag, else
/// at the start (after a byte-order mark). The page's own bytes are kept as they are, so a
/// page in another character set is not re-encoded.
pub(crate) fn inject_api_bytes(raw: &[u8]) -> Vec<u8> {
    let script = format!("<script>{API_STUB}</script>");
    let (insert, bytes): (usize, Vec<u8>) = match raw {
        [0xFF, 0xFE, ..] => (
            2,
            script.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ),
        [0xFE, 0xFF, ..] => (
            2,
            script.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ),
        _ => {
            let start = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
                3
            } else {
                0
            };
            let at = if raw.len() >= 2 && (raw[0] == 0 || raw[1] == 0) {
                start
            } else {
                after_head(raw, start).unwrap_or(start)
            };
            (at, script.into_bytes())
        }
    };
    let mut out = Vec::with_capacity(raw.len() + bytes.len());
    out.extend_from_slice(raw.get(..insert).unwrap_or(&[]));
    out.extend_from_slice(&bytes);
    out.extend_from_slice(raw.get(insert..).unwrap_or(&[]));
    out
}

/// The offset just after the first `<head …>` start tag at or past `from`.
fn after_head(raw: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while let Some(rel) = raw.get(i..)?.iter().position(|b| *b == b'<') {
        let at = i + rel;
        let name = raw.get(at + 1..at + 5);
        let next = raw.get(at + 5).copied();
        if name.is_some_and(|n| n.eq_ignore_ascii_case(b"head"))
            && next.is_none_or(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/')
        {
            let close = raw.get(at + 5..)?.iter().position(|b| *b == b'>')?;
            return Some(at + 5 + close + 1);
        }
        i = at + 1;
    }
    None
}

fn extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

fn is_html(name: &str) -> bool {
    matches!(extension(name).as_deref(), Some("html" | "htm"))
}

fn is_scanned(name: &str) -> bool {
    matches!(
        extension(name).as_deref(),
        Some("html" | "htm" | "xhtml" | "css")
    )
}

/// Relative references of an HTML page: `src`, `href`, `data`, `poster` and `background`
/// attributes, `<style>` blocks and `style` attributes.
fn html_references(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lexer = Lexer::new(text);
    while let Some(token) = lexer.next() {
        let Token::Start(tag) = token else { continue };
        for (name, value) in tag.attributes() {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "src" | "href" | "data" | "poster" | "background" => out.push(value),
                "style" => out.extend(css_references(&value)),
                _ => {}
            }
        }
        if !tag.self_close && matches!(tag.name.as_str(), "script" | "style") {
            let body = lexer.raw_content(&tag.name);
            if tag.name == "style" {
                out.extend(css_references(body));
            }
        }
    }
    out
}

/// Where the ASCII `needle` first occurs in `hay` at or after `from`, ignoring case.
fn find_ci(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let last = hay.len().checked_sub(needle.len())?;
    (from..=last).find(|&i| {
        hay.get(i..i + needle.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(needle))
    })
}

/// References of a stylesheet: `url(...)` and `@import "..."`.
fn css_references(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = find_ci(b, b"url(", at) {
        at = i + 4;
        if let Some((value, end)) = css_value(b, at, true) {
            out.push(value);
            at = end;
        }
    }
    at = 0;
    while let Some(i) = find_ci(b, b"@import", at) {
        at = i + 7;
        let mut j = at;
        while b.get(j).is_some_and(u8::is_ascii_whitespace) {
            j += 1;
        }
        if matches!(b.get(j), Some(b'"' | b'\''))
            && let Some((value, end)) = css_value(b, j, false)
        {
            out.push(value);
            at = end;
        }
    }
    out
}

/// A CSS value from `from`: quoted, or bare up to `)` when `paren`. Returns it and where
/// reading stopped.
fn css_value(b: &[u8], from: usize, paren: bool) -> Option<(String, usize)> {
    let mut i = from;
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    let (start, end, stop) = match b.get(i) {
        Some(&q @ (b'"' | b'\'')) => {
            let start = i + 1;
            let len = b.get(start..)?.iter().position(|c| *c == q)?;
            (start, start + len, start + len + 1)
        }
        _ if paren => {
            let len = b.get(i..)?.iter().position(|c| *c == b')')?;
            (i, i + len, i + len + 1)
        }
        _ => return None,
    };
    let value = String::from_utf8_lossy(b.get(start..end)?);
    let value = value.trim();
    if value.is_empty() || value.len() > MAX_REFERENCE {
        return None;
    }
    Some((value.to_owned(), stop))
}

/// The files of one interactive resource.
enum Gathered {
    Files(Vec<String>),
    OverCaps,
}

/// The files collected so far, against the web caps.
struct Collector<'a> {
    pkg: &'a crate::package::Package,
    order: Vec<String>,
    seen: HashSet<String>,
    scan: VecDeque<String>,
    total: u64,
    room: u64,
    /// Files kept free for the generated launch page.
    reserve: usize,
}

impl Collector<'_> {
    /// Add the stored file `name` once; `false` when a cap is passed.
    fn admit(&mut self, name: &str) -> bool {
        if !self.seen.insert(name.to_owned()) {
            return true;
        }
        let mut size = self.pkg.get(name).map_or(0, |b| b.len() as u64);
        if is_html(name) {
            size = size.saturating_add(API_STUB.len() as u64 + 17);
        }
        self.total = self.total.saturating_add(size);
        self.order.push(name.to_owned());
        if is_scanned(name) {
            self.scan.push_back(name.to_owned());
        }
        web_folder_within_caps(self.order.len() + self.reserve, self.total)
            && self.total <= self.room
    }
}

/// The stored names of every file the resource needs, launch file first. Bounded by the web
/// caps: `OverCaps` as soon as either is passed.
fn gather(cx: &Ctx<'_>, res: &Resource, launch: &str, redirect: bool) -> Gathered {
    let pkg = cx.pkg;
    let mut c = Collector {
        pkg,
        order: Vec::new(),
        seen: HashSet::new(),
        scan: VecDeque::new(),
        total: 0,
        room: cx.limits.max_total_bytes.saturating_sub(cx.web.bytes),
        reserve: usize::from(redirect),
    };
    if !c.admit(launch) {
        return Gathered::OverCaps;
    }
    // The resource, then its dependencies (and theirs), each once.
    let mut resources: VecDeque<&Resource> = VecDeque::from([res]);
    let mut visited: HashSet<&str> = HashSet::from([res.id.as_str()]);
    while let Some(r) = resources.pop_front() {
        for path in r.href.iter().chain(r.files.iter()) {
            if let Some(name) = pkg.find(path)
                && !c.admit(name)
            {
                return Gathered::OverCaps;
            }
        }
        for dep in &r.dependencies {
            if let Some(d) = cx.manifest.resource(dep)
                && visited.insert(d.id.as_str())
            {
                resources.push_back(d);
            }
        }
    }
    while let Some(file) = c.scan.pop_front() {
        let Some(bytes) = pkg.get(&file) else {
            continue;
        };
        let text = decode(bytes);
        let refs = if extension(&file).as_deref() == Some("css") {
            css_references(&text)
        } else {
            html_references(&text)
        };
        for reference in refs {
            if let Some(path) = resolve(&file, &reference)
                && let Some(name) = pkg.find(&path)
                && !c.admit(name)
            {
                return Gathered::OverCaps;
            }
        }
    }
    Gathered::Files(c.order)
}

/// The name of the generated launch page: [`LAUNCH_PAGE`], else `-2`, `-3`... before the
/// extension, the first that no copied file has (ignoring case).
fn launch_page_name(files: &[String]) -> String {
    let taken: HashSet<String> = files.iter().map(|f| f.to_lowercase()).collect();
    let mut name = LAUNCH_PAGE.to_owned();
    let mut n = 2u32;
    while taken.contains(&name.to_lowercase()) {
        name = format!("coursecraft-launch-{n}.html");
        n += 1;
    }
    name
}

/// The slide that plays an interactive resource, or `None` when it is over the web caps or
/// its launch file cannot be used (the caller makes a title slide; a note says why).
pub(crate) fn web_slide(cx: &mut Ctx<'_>, title: &str, res: &Resource) -> Option<Value> {
    let at = cx.slides_made + 1;
    let size = cx.size;
    let object = |folder: &str, entry: &str| {
        slides::slide(
            title,
            vec![web_object(size, &format!("web/{folder}"), entry)],
        )
    };
    if let Some(known) = cx.web.folders.get(&res.id) {
        return known.as_ref().map(|(folder, entry)| object(folder, entry));
    }
    let href = res.href.as_deref()?;
    let launch = cx.pkg.find(href)?.to_owned();
    let suffix = href
        .find(['?', '#'])
        .map_or("", |i| href.get(i..).unwrap_or(""));

    let over = |cx: &mut Ctx<'_>, why: String| {
        cx.notes.push(Note {
            slide: Some(at),
            detail: format!("{title}: {why}, so only a title slide was made."),
        });
        cx.web.folders.insert(res.id.clone(), None);
    };
    let files = match gather(cx, res, &launch, !suffix.is_empty()) {
        Gathered::Files(f) => f,
        Gathered::OverCaps => {
            let mib = WEB_MAX_BYTES / (1024 * 1024);
            over(
                cx,
                format!(
                    "the page's files go over the limit for interactive pages ({WEB_MAX_FILES} files or {mib} MiB)"
                ),
            );
            return None;
        }
    };
    let launch_page = (!suffix.is_empty()).then(|| launch_page_name(&files));
    let entry = launch_page.clone().unwrap_or_else(|| launch.clone());
    let folder = folder_name(&res.id, &mut cx.web.taken);
    if !is_valid_web_folder_path(&format!("web/{folder}"))
        || !is_valid_web_entry(&entry)
        || !is_safe_media_path(&launch)
    {
        over(cx, "its address cannot be used as a web page".to_owned());
        return None;
    }
    let mut copied: u64 = 0;
    for name in &files {
        let Some(bytes) = cx.pkg.get(name) else {
            continue;
        };
        if !is_safe_media_path(&format!("web/{folder}/{name}")) {
            cx.notes.push(Note {
                slide: Some(at),
                detail: format!("{title}: the file name {name} cannot be used and was left out."),
            });
            continue;
        }
        let data = if is_html(name) {
            inject_api_bytes(bytes)
        } else {
            bytes.to_vec()
        };
        copied = copied.saturating_add(data.len() as u64);
        cx.media.add_web_file(&folder, name, data);
    }
    if let Some(page_name) = &launch_page {
        let page = format!(
            "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0; url={}\"><title></title>",
            escape_dq(&format!("{launch}{suffix}"))
        );
        cx.media.add_web_file(&folder, page_name, page.into_bytes());
    }
    cx.web.bytes = cx.web.bytes.saturating_add(copied);
    if !cx.web.placeholder_noted {
        cx.web.placeholder_noted = true;
        cx.notes.push(Note {
            slide: None,
            detail: "Interactive pages play in the published course and the browser preview; the desktop editor shows a placeholder for them.".to_owned(),
        });
    }
    cx.web
        .folders
        .insert(res.id.clone(), Some((folder.clone(), entry.clone())));
    Some(object(&folder, &entry))
}
