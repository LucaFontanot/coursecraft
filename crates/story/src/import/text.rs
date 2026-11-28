//! Rich text: the escaped `Document › Content › Block › Span` documents stored
//! in text, `fmtText` and note fields, turned into CourseCraft text, style,
//! runs and paragraphs (see `docs/formats/story/slides.md`, "Text").

use serde_json::{Map, Value, json};

use super::colors::{Palette, resolve, text_color, to_hex};
use super::values::{elements, inner_document, n, num};
use crate::model::{self, Block, Element, FmtText, Item, ListStyle, P, Span, StyleUpper, raw};

/// Font size unit. Slide coordinates are pixels but font sizes, letter spacing and
/// paragraph spacing are points, drawn at 96 per inch: one point is 4/3 slide px
/// (a 20 pt line has an em of 26.7 px in the published player).
const PT_TO_PX: f64 = 4.0 / 3.0;
/// The model's letter-spacing range.
const MAX_LETTER_SPACING: f64 = 50.0;
/// Most runs kept per text object (the model's own limit is 1000).
const MAX_RUNS: usize = 900;
/// Most characters kept per text object.
const MAX_CHARS: usize = 100_000;

/// Theme fonts a `+minor` / `+major` family resolves to.
#[derive(Debug, Clone)]
pub(crate) struct Fonts {
    pub(crate) minor: String,
    pub(crate) major: String,
    /// Factor applied to sizes read from an object's whole-text document (see
    /// [`size_scale`]). Per-paragraph documents are read unscaled.
    pub(crate) scale: f64,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            minor: "Open Sans".to_string(),
            major: "Open Sans".to_string(),
            scale: 1.0,
        }
    }
}

impl Fonts {
    pub(crate) fn from_master(master: &Item) -> Self {
        let mut fonts = Self::default();
        if let Some(f) = master.first::<model::Fonts>() {
            if let Some(minor) = raw(&f.minor).filter(|s| !s.is_empty()) {
                minor.clone_into(&mut fonts.minor);
            }
            if let Some(major) = raw(&f.major).filter(|s| !s.is_empty()) {
                major.clone_into(&mut fonts.major);
            }
        }
        fonts
    }

    fn resolve(&self, family: &str) -> String {
        match family {
            "+minor" | "+mn-lt" => self.minor.clone(),
            "+major" | "+mj-lt" => self.major.clone(),
            other => other.to_string(),
        }
    }
}

/// Text converted for one object.
#[derive(Debug, Clone, Default)]
pub(crate) struct RichText {
    pub(crate) text: String,
    /// The object's base `TextStyle` as JSON fields (font, size, color, bold, align…).
    pub(crate) style: Map<String, Value>,
    pub(crate) runs: Vec<Value>,
    pub(crate) paragraphs: Vec<Value>,
}

impl RichText {
    pub(crate) fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// Span formatting as read, before it is split into a base style and run overrides.
#[derive(Debug, Clone, Default, PartialEq)]
struct SpanFmt {
    font: Option<String>,
    size: Option<f64>,
    color: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    /// Extra space after each letter, slide px.
    spacing: Option<f64>,
}

fn bool_attr(style: &Item, name: &str) -> Option<bool> {
    match style.attr(name)? {
        "True" | "true" => Some(true),
        "False" | "false" => Some(false),
        _ => None,
    }
}

/// A span's look: `Style` on a span, `BaseSpanStyle` in a block's style. Both carry the
/// same attributes, so they are read by name.
fn read_span_fmt(
    style: Option<&Item>,
    base: &SpanFmt,
    palette: &Palette,
    fonts: &Fonts,
    scale: f64,
) -> SpanFmt {
    let mut f = base.clone();
    let Some(style) = style else { return f };
    if let Some(family) = style.attr("FontFamily").filter(|s| !s.is_empty()) {
        f.font = Some(fonts.resolve(family));
    }
    if let Some(size) = num(style, "FontSize").filter(|s| *s > 0.0) {
        f.size = Some((size * PT_TO_PX * scale).clamp(1.0, 400.0));
    }
    if let Some(c) = style
        .attr("ForegroundColor")
        .and_then(|c| text_color(c, palette))
    {
        f.color = Some(to_hex(c));
    }
    f.bold = bool_attr(style, "FontIsBold").or(f.bold);
    f.italic = bool_attr(style, "FontIsItalic").or(f.italic);
    f.underline = bool_attr(style, "FontIsUnderline").or(f.underline);
    f.strike = bool_attr(style, "FontIsStrikeout").or(f.strike);
    if let Some(sp) = num(style, "Spacing").filter(|v| v.is_finite()) {
        let px = round1((sp * PT_TO_PX * scale).clamp(-5.0, MAX_LETTER_SPACING));
        f.spacing = (px != 0.0).then_some(px);
    }
    f
}

/// Read the escaped document held in a `text`, `fmtText` or `note` field's text.
/// `None` when the field holds no document.
pub(crate) fn read(field: &str, palette: &Palette, fonts: &Fonts) -> Option<RichText> {
    read_on(field, palette, fonts, &Map::new())
}

/// [`read`], with `base` (font, size, colour, bold) in place of the theme's
/// default look for text that sets none: the look a layout placeholder gives.
pub(crate) fn read_on(
    field: &str,
    palette: &Palette,
    fonts: &Fonts,
    base: &Map<String, Value>,
) -> Option<RichText> {
    let doc = inner_document(field)?;
    let content = content_of(&doc)?;
    Some(read_contents(
        &[content],
        palette,
        fonts,
        fonts.scale,
        false,
        base,
    ))
}

/// The text look a layout placeholder gives text typed into it (`defaults@font`,
/// `@sz` in points, `foreClr`), as base-style fields. Unset values are left out.
pub(crate) fn defaults_style(
    defaults: &Item,
    palette: &Palette,
    fonts: &Fonts,
) -> Map<String, Value> {
    let mut m = Map::new();
    if let Some(family) = defaults.attr("font").filter(|s| !s.is_empty()) {
        m.insert("font".into(), json!(fonts.resolve(family)));
    }
    if let Some(size) = num(defaults, "sz").filter(|s| *s > 0.0) {
        let px = (size * PT_TO_PX * fonts.scale).clamp(1.0, 400.0);
        m.insert("size".into(), json!(round1(px)));
    }
    if let Some(c) = defaults
        .child("foreClr")
        .and_then(|c| resolve(c.items(), palette))
    {
        m.insert("color".into(), json!(to_hex(c)));
    }
    m
}

/// Read an object's text from its paragraph list (`parLst › p › fmtText`), one
/// document per paragraph, on `base` as [`read_on`]. These carry the sizes the
/// published player uses; the whole-text document can lag behind them after a
/// slide resize. `None` unless every paragraph has a readable document.
pub(crate) fn read_paragraphs_on(
    par_lst: &Item,
    palette: &Palette,
    fonts: &Fonts,
    base: &Map<String, Value>,
) -> Option<RichText> {
    // The list is not always in reading order: `start` is the paragraph's first
    // character in the text.
    let mut ps: Vec<&P> = par_lst.all::<P>().take(2_000).collect();
    ps.sort_by_key(|p| {
        raw(&p.start)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    });
    let mut docs = Vec::new();
    for p in ps {
        docs.push(inner_document(&p.first::<FmtText>()?.text())?);
    }
    let contents: Vec<&Item> = docs.iter().map(content_of).collect::<Option<_>>()?;
    if contents.is_empty() {
        return None;
    }
    Some(read_contents(&contents, palette, fonts, 1.0, true, base))
}

/// How much bigger the paragraph documents' font sizes are than the whole-text
/// document's, read from the objects under `root` that carry both. Applied to
/// objects that have only the whole-text document. `None` when no object carries
/// both or the objects disagree.
pub(crate) fn size_scale<'a>(roots: impl IntoIterator<Item = &'a Item>) -> Option<f64> {
    let mut ratios: Vec<f64> = Vec::new();
    for root in roots {
        collect_ratios(root, 0, &mut ratios);
    }
    let first = *ratios.first()?;
    let agree = ratios.iter().filter(|r| (*r - first).abs() < 0.02).count();
    // Most objects must agree; a few hand-edited ones may differ.
    (agree.saturating_mul(10) >= ratios.len().saturating_mul(8) && (0.25..=8.0).contains(&first))
        .then_some(first)
}

fn collect_ratios(el: &Item, depth: usize, out: &mut Vec<f64>) {
    if depth > 64 || out.len() >= 500 {
        return;
    }
    if let (Some(t), Some(pl)) = (el.child("text"), el.child("parLst"))
        && let Some(a) = first_size(&t.text())
        && let Some(b) = pl
            .first::<P>()
            .and_then(|p| p.first::<FmtText>())
            .and_then(|f| first_size(&f.text()))
    {
        out.push(b / a);
    }
    for c in el.elements() {
        collect_ratios(c, depth.saturating_add(1), out);
    }
}

fn first_size(field: &str) -> Option<f64> {
    let doc = inner_document(field)?;
    let block = content_of(&doc)?.first::<Block>()?;
    block
        .all::<Span>()
        .find_map(|s| span_style(s).and_then(|st| num(st, "FontSize")))
        .filter(|s| *s > 0.0)
}

fn span_style(span: &Span) -> Option<&Item> {
    elements(&span.children).find(|e| e.local() == "Style")
}

fn content_of(doc: &Item) -> Option<&Item> {
    if doc.local() == "Content" {
        Some(doc)
    } else {
        doc.child("Content")
    }
}

/// `one_paragraph_each`: each content is one paragraph of a paragraph list, whose
/// document can end with the paragraph's own break (a trailing line break and an
/// empty block); those are dropped so paragraphs are not followed by blank lines.
fn read_contents(
    contents: &[&Item],
    palette: &Palette,
    fonts: &Fonts,
    scale: f64,
    one_paragraph_each: bool,
    base: &Map<String, Value>,
) -> RichText {
    let text = |key: &str| base.get(key).and_then(Value::as_str).map(str::to_string);
    let default_fmt = SpanFmt {
        font: text("font").or_else(|| Some(fonts.minor.clone())),
        size: base
            .get("size")
            .and_then(Value::as_f64)
            .or(Some((18.0 * PT_TO_PX).round())),
        color: text("color").or_else(|| Some(to_hex(palette.text()))),
        bold: base.get("bold").and_then(Value::as_bool),
        ..SpanFmt::default()
    };

    let mut pieces: Vec<(String, SpanFmt)> = Vec::new();
    let mut paragraphs: Vec<Value> = Vec::new();
    let mut align: Option<&'static str> = None;
    let mut chars = 0usize;
    let mut blocks: Vec<&Block> = Vec::new();
    let mut last_blocks: Vec<usize> = Vec::new();
    for c in contents {
        let mut own: Vec<&Block> = c.all::<Block>().collect();
        if one_paragraph_each {
            while own.len() > 1 && own.last().is_some_and(|b| is_empty_block(b)) {
                own.pop();
            }
        }
        blocks.extend(own);
        last_blocks.push(blocks.len().saturating_sub(1));
    }
    for (bi, block) in blocks.into_iter().enumerate() {
        if bi > 0 {
            pieces.push((
                "\n".to_string(),
                pieces.last().map(|p| p.1.clone()).unwrap_or_default(),
            ));
        }
        let bstyle = block.first::<StyleUpper>();
        let para_base = read_span_fmt(
            bstyle.and_then(|s| elements(&s.children).find(|e| e.local() == "BaseSpanStyle")),
            &default_fmt,
            palette,
            fonts,
            scale,
        );
        if bi == 0 {
            align = bstyle
                .and_then(|s| raw(&s.justification))
                .and_then(map_align);
        }
        paragraphs.push(read_paragraph(bstyle, scale));
        let ends_paragraph = one_paragraph_each && last_blocks.contains(&bi);
        let has_text = |s: &&Span| raw(&s.text).is_some_and(|t| !t.is_empty());
        let last_span = block.all::<Span>().filter(has_text).count();
        for (si, span) in block.all::<Span>().filter(has_text).enumerate() {
            let mut text = raw(&span.text).unwrap_or_default();
            if ends_paragraph && si + 1 == last_span {
                text = text.trim_end_matches(['\n', '\r', '\u{b}']);
            }
            if text.is_empty() || chars >= MAX_CHARS {
                continue;
            }
            chars = chars.saturating_add(text.chars().count());
            let fmt = read_span_fmt(span_style(span), &para_base, palette, fonts, scale);
            pieces.push((normalize_breaks(text), fmt));
        }
    }
    if pieces.is_empty() {
        return RichText::default();
    }
    assemble(pieces, paragraphs, align)
}

fn is_empty_block(b: &Block) -> bool {
    b.all::<Span>()
        .all(|s| raw(&s.text).is_none_or(str::is_empty))
}

/// Vertical tabs and carriage returns inside spans become paragraph-internal breaks
/// the model can hold.
fn normalize_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace(['\r', '\u{b}'], "\n")
}

fn map_align(j: &str) -> Option<&'static str> {
    match j {
        "Center" => Some("center"),
        "Right" => Some("right"),
        "Justify" => Some("justify"),
        "Left" => Some("left"),
        _ => None,
    }
}

fn read_paragraph(style: Option<&StyleUpper>, scale: f64) -> Value {
    let mut p = Map::new();
    let Some(style) = style else {
        return Value::Object(p);
    };
    if let Some(list) = style.first::<ListStyle>() {
        match raw(&list.list_type).unwrap_or("None") {
            "None" => {}
            "Bullet" => {
                p.insert("list".into(), json!("bullet"));
            }
            _ => {
                p.insert("list".into(), json!("number"));
            }
        }
    }
    if p.contains_key("list")
        && let Some(level) = n(&style.list_level)
    {
        let level = level.clamp(0.0, 4.0) as u8;
        if level > 0 {
            p.insert("level".into(), json!(level));
        }
    }
    let line = match raw(&style.line_spacing_rule) {
        Some("SinglePt5") => Some(1.5),
        Some("Double") => Some(2.0),
        _ => None,
    };
    if let Some(l) = line {
        p.insert("line_spacing".into(), json!(l));
    }
    for (value, key) in [
        (n(&style.spacing_before), "space_before"),
        (n(&style.spacing_after), "space_after"),
    ] {
        if let Some(v) = value.filter(|v| *v > 0.0) {
            p.insert(
                key.into(),
                json!((v * PT_TO_PX * scale).clamp(0.0, 200.0).round()),
            );
        }
    }
    Value::Object(p)
}

/// Merge neighbouring pieces with equal formatting, pick the base style from the
/// first piece, and write every difference from it as run overrides.
fn assemble(
    pieces: Vec<(String, SpanFmt)>,
    paragraphs: Vec<Value>,
    align: Option<&str>,
) -> RichText {
    let mut merged: Vec<(String, SpanFmt)> = Vec::new();
    for (text, fmt) in pieces {
        match merged.last_mut() {
            Some((t, f)) if *f == fmt => t.push_str(&text),
            _ => merged.push((text, fmt)),
        }
    }
    if merged.len() > MAX_RUNS {
        // Too many runs to keep: fold the tail into the last kept run.
        let tail: String = merged.drain(MAX_RUNS..).map(|(t, _)| t).collect();
        if let Some((t, _)) = merged.last_mut() {
            t.push_str(&tail);
        }
    }
    let base = merged
        .iter()
        .find(|(t, _)| !t.trim().is_empty())
        .or(merged.first())
        .map(|(_, f)| f.clone())
        .unwrap_or_default();

    let mut style = Map::new();
    if let Some(font) = &base.font {
        style.insert("font".into(), json!(font));
    }
    if let Some(size) = base.size {
        style.insert("size".into(), json!(round1(size)));
    }
    if let Some(color) = &base.color {
        style.insert("color".into(), json!(color));
    }
    if base.bold == Some(true) {
        style.insert("bold".into(), json!(true));
    }
    if base.italic == Some(true) {
        style.insert("italic".into(), json!(true));
    }
    if base.underline == Some(true) {
        style.insert("underline".into(), json!(true));
    }
    if let Some(sp) = base.spacing {
        style.insert("letter_spacing".into(), json!(sp));
    }
    if let Some(a) = align {
        style.insert("align".into(), json!(a));
    }

    let mut text = String::new();
    let mut runs = Vec::with_capacity(merged.len());
    let any_override = merged.iter().any(|(_, f)| *f != base);
    for (t, f) in &merged {
        text.push_str(t);
        if any_override {
            runs.push(run_json(t, f, &base));
        }
    }
    let paragraphs = if paragraphs
        .iter()
        .any(|p| p.as_object().is_some_and(|m| !m.is_empty()))
    {
        paragraphs
    } else {
        Vec::new()
    };
    RichText {
        text,
        style,
        runs,
        paragraphs,
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn run_json(text: &str, f: &SpanFmt, base: &SpanFmt) -> Value {
    let mut r = Map::new();
    r.insert("text".into(), json!(text));
    if f.size != base.size
        && let Some(s) = f.size
    {
        r.insert("size".into(), json!(round1(s)));
    }
    if f.color != base.color
        && let Some(c) = &f.color
    {
        r.insert("color".into(), json!(c));
    }
    if f.font != base.font
        && let Some(font) = &f.font
    {
        r.insert("font".into(), json!(font));
    }
    if f.spacing != base.spacing {
        r.insert("letter_spacing".into(), json!(f.spacing.unwrap_or(0.0)));
    }
    for (key, a, b) in [
        ("bold", f.bold, base.bold),
        ("italic", f.italic, base.italic),
        ("underline", f.underline, base.underline),
        ("strikethrough", f.strike, base.strike),
    ] {
        if a.unwrap_or(false) != b.unwrap_or(false) {
            r.insert(key.into(), json!(a.unwrap_or(false)));
        }
    }
    Value::Object(r)
}

/// The plain text of a notes document, paragraphs joined by newlines.
pub(crate) fn plain_notes(field: &str) -> String {
    let Some(doc) = inner_document(field) else {
        return field.trim().to_string();
    };
    let Some(content) = content_of(&doc) else {
        return String::new();
    };
    let mut out = String::new();
    for (i, block) in content.all::<Block>().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for span in block.all::<Span>() {
            out.push_str(raw(&span.text).unwrap_or_default());
        }
    }
    let trimmed = out.trim();
    trimmed.chars().take(MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::{Fonts, read, read_paragraphs_on, size_scale};
    use crate::import::colors::Palette;
    use crate::model::parse_document as parse;
    use serde_json::Map;

    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    fn span(text: &str, size: u32) -> String {
        format!(
            r#"<Block><Span Text="{text}"><Style FontFamily="Montserrat ExtraBold" FontSize="{size}" FontIsBold="False" /></Span></Block>"#
        )
    }

    /// A text box whose whole-text document is at half the paragraph sizes, as it is
    /// in projects whose slides were enlarged.
    fn text_box(with_paragraphs: bool) -> String {
        let whole = esc(&format!(
            "<Document><Content>{}{}</Content></Document>",
            span("One", 16),
            span("Two", 10)
        ));
        let paragraphs = if with_paragraphs {
            format!(
                "<parLst><p><fmtText>{}</fmtText></p><p><fmtText>{}</fmtText></p></parLst>",
                esc(&format!("<Content>{}</Content>", span("One", 32))),
                esc(&format!("<Content>{}</Content>", span("Two", 20)))
            )
        } else {
            "<parLst />".to_string()
        };
        format!("<textBox><text>{whole}</text>{paragraphs}</textBox>")
    }

    #[test]
    fn paragraph_documents_give_the_sizes_and_scale_the_rest() {
        let el = parse(text_box(true).as_bytes()).unwrap();
        let fonts = Fonts::default();
        let t = read_paragraphs_on(
            el.child("parLst").unwrap(),
            &Palette::default(),
            &fonts,
            &Map::new(),
        )
        .unwrap();
        assert_eq!(t.text, "One\nTwo");
        // Points drawn at 4/3 px each.
        assert_eq!(t.style["size"], 42.7);
        assert_eq!(t.runs[1]["size"], 26.7);

        let scale = size_scale([&el]).unwrap();
        assert!((scale - 2.0).abs() < 1e-9);
        let lone = parse(text_box(false).as_bytes()).unwrap();
        assert_eq!(
            size_scale([&lone]),
            None,
            "no object carries both documents"
        );
        let scaled = Fonts { scale, ..fonts };
        let t = read(
            &lone.child("text").unwrap().text(),
            &Palette::default(),
            &scaled,
        )
        .unwrap();
        assert_eq!(t.style["size"], 42.7);
    }
}
