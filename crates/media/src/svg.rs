//! Safe SVG parsing and rasterisation (L2).
//!
//! SVGs come from authors and PowerPoint decks, so every input is hostile:
//! bytes, element count and output pixels are capped, and `<image>` references
//! may only be data URLs whose raster images state a size within the decode
//! limits. Text is drawn with the bundled Inter faces only, whatever family it
//! names: no system font is ever loaded, so the result is the same everywhere.

use resvg::tiny_skia::Pixmap;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use resvg::usvg::{self, ImageHrefResolver, ImageKind, Options, Tree, fontdb};

use crate::text_metrics::{INTER_BOLD, INTER_BOLD_ITALIC, INTER_ITALIC, INTER_REGULAR};
use crate::{Limits, MediaError, Rgba8Image};

/// Largest SVG file accepted, in bytes (5 MiB).
pub const MAX_SVG_BYTES: usize = 5 * 1024 * 1024;

/// Largest number of elements/nodes accepted in one SVG.
pub const MAX_SVG_ELEMENTS: usize = 20_000;

/// Most characters of text drawn in one SVG. Text is shaped into glyph
/// outlines while the file is parsed, so it is counted before parsing; an SVG
/// over the cap, or whose text could be repeated in ways the count does not
/// follow, loads with its text left undrawn.
pub const MAX_SVG_TEXT_CHARS: usize = 10_000;

/// Parse options that forbid external file and network references, cap
/// cumulative embedded raster bytes, and reject nested SVG data URLs. Without
/// `draw_text` no font is offered, so usvg shapes no text.
fn options(limits: &Limits, draw_text: bool) -> Options<'static> {
    let used_bytes = Arc::new(AtomicU64::new(0));
    let limits = Limits {
        max_width: limits.max_width,
        max_height: limits.max_height,
        max_decoded_bytes: limits.max_decoded_bytes,
    };
    Options {
        resources_dir: None,
        image_href_resolver: ImageHrefResolver {
            // Data URLs (inline raster images) are decoded in memory, and
            // only when their stated size fits within the per-image and
            // cumulative decode limits. Nested SVGs are rejected before
            // usvg's default resolver can parse them.
            resolve_data: Box::new(move |mime, data, _options| {
                if mime.eq_ignore_ascii_case("image/svg+xml") {
                    return None;
                }
                let (format, decoded) = raster_format_and_bytes(data.as_slice(), &limits)?;
                let within_budget = used_bytes
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                        let next = current.checked_add(decoded)?;
                        (next <= limits.max_decoded_bytes).then_some(next)
                    })
                    .is_ok();
                if !within_budget {
                    return None;
                }
                match format {
                    image::ImageFormat::Png => Some(ImageKind::PNG(data)),
                    image::ImageFormat::Jpeg => Some(ImageKind::JPEG(data)),
                    image::ImageFormat::Gif => Some(ImageKind::GIF(data)),
                    image::ImageFormat::WebP => Some(ImageKind::WEBP(data)),
                    _ => None,
                }
            }),
            // Any path or URL is refused: usvg never reads a file or the network.
            resolve_string: Box::new(|_href, _options| None),
        },
        font_family: BUNDLED_FAMILY.to_string(),
        fontdb: if draw_text {
            bundled_fonts()
        } else {
            Arc::new(fontdb::Database::new())
        },
        ..Options::default()
    }
}

/// Inspect an embedded raster image's header and return its format and decoded
/// RGBA byte size when within `limits`. Unreadable or non-raster inputs return
/// `None`.
fn raster_format_and_bytes(bytes: &[u8], limits: &Limits) -> Option<(image::ImageFormat, u64)> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format()?;
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Gif
            | image::ImageFormat::WebP
    ) {
        return None;
    }
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 || width > limits.max_width || height > limits.max_height {
        return None;
    }
    let decoded = u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)?;
    (decoded > 0 && decoded <= limits.max_decoded_bytes).then_some((format, decoded))
}

/// The family of the bundled faces SVG text is drawn with.
const BUNDLED_FAMILY: &str = "Inter";

/// The bundled Inter faces, loaded once; every generic family resolves to them,
/// and so does any named family (usvg falls back to the serif family).
fn bundled_fonts() -> Arc<fontdb::Database> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            for face in [INTER_REGULAR, INTER_BOLD, INTER_ITALIC, INTER_BOLD_ITALIC] {
                db.load_font_data(face.to_vec());
            }
            db.set_serif_family(BUNDLED_FAMILY);
            db.set_sans_serif_family(BUNDLED_FAMILY);
            db.set_monospace_family(BUNDLED_FAMILY);
            db.set_cursive_family(BUNDLED_FAMILY);
            db.set_fantasy_family(BUNDLED_FAMILY);
            Arc::new(db)
        })
        .clone()
}

#[cfg(test)]
fn raster_within_limits(bytes: &[u8]) -> bool {
    raster_format_and_bytes(bytes, &Limits::default()).is_some()
}

fn parse(bytes: &[u8], limits: &Limits) -> Result<Tree, MediaError> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(MediaError::SvgTooLarge {
            bytes: bytes.len(),
            max: MAX_SVG_BYTES,
        });
    }
    if bytes.is_empty() {
        return Err(MediaError::Unsupported);
    }
    let draw_text = text_chars(bytes) <= MAX_SVG_TEXT_CHARS;
    let tree = Tree::from_data(bytes, &options(limits, draw_text)).map_err(map_parse_error)?;
    let count = count_nodes(&tree);
    if count > MAX_SVG_ELEMENTS {
        return Err(MediaError::SvgTooComplex {
            count,
            max: MAX_SVG_ELEMENTS,
        });
    }
    Ok(tree)
}

fn map_parse_error(error: usvg::Error) -> MediaError {
    match error {
        usvg::Error::ElementsLimitReached => MediaError::SvgTooComplex {
            count: MAX_SVG_ELEMENTS.saturating_add(1),
            max: MAX_SVG_ELEMENTS,
        },
        other => MediaError::Corrupt(format!("invalid SVG: {other}")),
    }
}

/// The characters of text under `<text>` elements, read without shaping them,
/// counted as drawn: a `<use>` adds its target's text once per reference, so
/// nested references cannot multiply text past the cap unseen. Anything the
/// count cannot bound (an unreadable file, `tref`, text inside an element
/// usvg may draw many times, a reference it cannot resolve, deep nesting)
/// counts as over the cap.
fn text_chars(bytes: &[u8]) -> usize {
    const UNBOUNDED: usize = MAX_SVG_TEXT_CHARS.saturating_add(1);
    let Ok(source) = std::str::from_utf8(bytes) else {
        return UNBOUNDED;
    };
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: u32::try_from(MAX_SVG_ELEMENTS.saturating_mul(4)).unwrap_or(u32::MAX),
        ..roxmltree::ParsingOptions::default()
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(source, options) else {
        return UNBOUNDED;
    };
    // No text, nothing to shape.
    if !doc.descendants().any(|n| n.has_tag_name("text")) {
        return 0;
    }
    // `tref` copies another element's text, and patterns, markers, clip paths
    // and masks may be drawn once per element that uses them.
    let repeated = |n: &roxmltree::Node<'_, '_>| {
        ["pattern", "marker", "clipPath", "mask"]
            .iter()
            .any(|t| n.has_tag_name(*t))
    };
    if doc.descendants().any(|n| {
        n.has_tag_name("tref")
            || (n.has_tag_name("text") && n.ancestors().skip(1).any(|a| repeated(&a)))
    }) {
        return UNBOUNDED;
    }
    // The first element with an id wins, as usvg looks it up.
    let mut ids: HashMap<&str, roxmltree::Node<'_, '_>> = HashMap::new();
    for n in doc.descendants() {
        if let Some(id) = n.attribute("id") {
            ids.entry(id).or_insert(n);
        }
    }
    let mut counter = TextCounter {
        ids,
        done: HashMap::new(),
        busy: HashSet::new(),
        has_text: doc.descendants().any(|n| n.has_tag_name("text")),
        exceeded: false,
    };
    let total = counter.count(doc.root(), false, 0);
    if counter.exceeded { UNBOUNDED } else { total }
}

/// Deepest nesting the count follows, child elements and `<use>` hops alike.
const MAX_TEXT_COUNT_DEPTH: usize = 256;

/// The id a `href` names, read as usvg reads it: surrounding whitespace
/// trimmed, then `#`, then the id up to the first whitespace.
fn href_id(href: &str) -> Option<&str> {
    let id = href.trim().strip_prefix('#')?;
    id.split(char::is_whitespace)
        .next()
        .filter(|id| !id.is_empty())
}

/// [`text_chars`]'s walk: per element (and whether it sits in a `<text>`), the
/// text it draws, cached; an element already being counted (a reference
/// cycle, which usvg drops) counts nothing.
struct TextCounter<'a, 'input> {
    ids: HashMap<&'a str, roxmltree::Node<'a, 'input>>,
    done: HashMap<(roxmltree::NodeId, bool), usize>,
    busy: HashSet<(roxmltree::NodeId, bool)>,
    /// Whether the document has any `<text>`.
    has_text: bool,
    /// Set when the walk cannot count safely (too deep, or a reference to text
    /// it cannot resolve); the SVG is then refused.
    exceeded: bool,
}

impl<'a, 'input> TextCounter<'a, 'input> {
    fn count(&mut self, node: roxmltree::Node<'a, 'input>, in_text: bool, depth: usize) -> usize {
        if self.exceeded {
            return 0;
        }
        if depth > MAX_TEXT_COUNT_DEPTH {
            self.exceeded = true;
            return 0;
        }
        if node.is_text() {
            return if in_text {
                node.text().map_or(0, |t| t.chars().count())
            } else {
                0
            };
        }
        let key = (node.id(), in_text);
        if let Some(n) = self.done.get(&key) {
            return *n;
        }
        if !self.busy.insert(key) {
            return 0;
        }
        let in_text = in_text || node.has_tag_name("text");
        let mut total = 0usize;
        if node.has_tag_name("use") {
            let href = node
                .attribute("href")
                .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")));
            match href
                .and_then(href_id)
                .and_then(|id| self.ids.get(id).copied())
            {
                Some(target) => {
                    total =
                        total.saturating_add(self.count(target, false, depth.saturating_add(1)));
                }
                // A reference this count cannot follow may still draw text.
                None if href.is_some() && self.has_text => self.exceeded = true,
                None => {}
            }
        }
        for child in node.children() {
            if total > MAX_SVG_TEXT_CHARS {
                break;
            }
            total = total.saturating_add(self.count(child, in_text, depth.saturating_add(1)));
        }
        self.busy.remove(&key);
        if self.exceeded {
            return 0;
        }
        self.done.insert(key, total);
        total
    }
}

/// Count every group, shape, image and text node, stopping at the cap.
fn count_nodes(tree: &Tree) -> usize {
    let mut count = 0usize;
    let mut stack = vec![tree.root()];
    while let Some(group) = stack.pop() {
        for node in group.children() {
            count = count.saturating_add(1);
            if count > MAX_SVG_ELEMENTS {
                return count;
            }
            match node {
                usvg::Node::Group(child) => stack.push(child),
                // Shaped text counts its glyph outlines too.
                usvg::Node::Text(text) => stack.push(text.flattened()),
                _ => {}
            }
        }
    }
    count
}

/// The SVG's natural size from its `width`, `height` and `viewBox`.
///
/// Returns `None` for oversized, malformed or dimensionless SVGs.
#[must_use]
pub fn svg_natural_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let tree = parse(bytes, &Limits::default()).ok()?;
    let size = tree.size();
    let (width, height) = (size.width(), size.height());
    if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
        Some((width, height))
    } else {
        None
    }
}

/// Rasterise an SVG to exactly `target_px`, limited by `limits`.
///
/// The target is clamped to the pixel cap rather than rejected: a huge drawn
/// size still produces the largest safe image. Bytes, element count and output
/// size are capped; external `<image>` references are dropped.
///
/// # Errors
/// Returns [`MediaError`] when the file is too large, malformed, has too many
/// elements, or the requested output cannot be allocated.
pub fn decode_svg(
    bytes: &[u8],
    target_px: (u32, u32),
    limits: &Limits,
) -> Result<Rgba8Image, MediaError> {
    let tree = parse(bytes, limits)?;
    let size = tree.size();
    let natural_w = size.width();
    let natural_h = size.height();
    if !natural_w.is_finite() || !natural_h.is_finite() || natural_w <= 0.0 || natural_h <= 0.0 {
        return Err(MediaError::Corrupt("SVG has an invalid size".to_string()));
    }

    let (width, height) = clamp_target(target_px, limits)?;

    let mut pixmap = Pixmap::new(width, height).ok_or(MediaError::TooLarge { width, height })?;
    let transform = resvg::tiny_skia::Transform::from_scale(
        width as f32 / natural_w,
        height as f32 / natural_h,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let pixels = pixmap.take_demultiplied();
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if pixels.len() != expected {
        return Err(MediaError::Corrupt(
            "SVG rasteriser returned an unexpected buffer size".to_string(),
        ));
    }

    Ok(Rgba8Image {
        width,
        height,
        pixels,
    })
}

/// Clamp a requested raster size to the configured pixel limits.
fn clamp_target(target: (u32, u32), limits: &Limits) -> Result<(u32, u32), MediaError> {
    let max_width = limits.max_width.max(1);
    let max_height = limits.max_height.max(1);
    let mut width = target.0.max(1).min(max_width);
    let mut height = target.1.max(1).min(max_height);

    let max_bytes = limits.max_decoded_bytes.max(4);
    let mut bytes = (width as u64)
        .saturating_mul(height as u64)
        .saturating_mul(4);
    if bytes > max_bytes {
        // Walk down proportionally until the buffer fits. Integer division is
        // enough: at most a few dozen steps for realistic limits.
        let ratio = (max_bytes as f64 / bytes as f64).sqrt();
        width = ((width as f64 * ratio).floor() as u32).max(1);
        height = ((height as f64 * ratio).floor() as u32).max(1);
        bytes = (width as u64)
            .saturating_mul(height as u64)
            .saturating_mul(4);
        while bytes > max_bytes {
            if width >= height && width > 1 {
                width -= 1;
            } else if height > 1 {
                height -= 1;
            } else {
                return Err(MediaError::TooLarge { width, height });
            }
            bytes = (width as u64)
                .saturating_mul(height as u64)
                .saturating_mul(4);
        }
    }

    Ok((width, height))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba([0, 200, 0, 255]));
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    /// A PNG whose header claims `width` × `height` (the CRC is fixed up).
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = png(1, 1);
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for byte in data {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn embedded_raster_images_draw_within_limits_only() {
        assert!(raster_within_limits(&png(4, 4)));
        assert!(!raster_within_limits(&png_claiming(100_000, 100_000)));
        assert!(!raster_within_limits(b"not an image"));

        use base64::Engine as _;
        let svg = |png: &[u8]| {
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><image width=\"4\" height=\"4\" href=\"data:image/png;base64,{}\"/></svg>",
                base64::engine::general_purpose::STANDARD.encode(png)
            )
        };
        let shown = decode_svg(svg(&png(4, 4)).as_bytes(), (4, 4), &Limits::default()).unwrap();
        assert_eq!(&shown.pixels[0..4], &[0, 200, 0, 255]);
        let refused = decode_svg(
            svg(&png_claiming(100_000, 100_000)).as_bytes(),
            (4, 4),
            &Limits::default(),
        )
        .unwrap();
        assert_eq!(refused.pixels[3], 0, "the oversized image is not drawn");
    }

    #[test]
    fn m53_b22_svg_cumulative_raster_budget_caps_repeated_data_urls() {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(png(4, 4));
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"4\">\
             <image x=\"0\" y=\"0\" width=\"4\" height=\"4\" href=\"data:image/png;base64,{encoded}\"/>\
             <image x=\"4\" y=\"0\" width=\"4\" height=\"4\" href=\"data:image/png;base64,{encoded}\"/>\
             </svg>"
        );
        // Each 4x4 RGBA image is 64 bytes: one fits in 100 bytes, two (128 bytes) exceed it.
        let limits = Limits {
            max_width: 100,
            max_height: 100,
            max_decoded_bytes: 100,
        };
        let decoded = decode_svg(svg.as_bytes(), (8, 4), &limits).unwrap();
        assert_eq!(&decoded.pixels[0..4], &[0, 200, 0, 255]);
        assert_eq!(
            decoded.pixels[4 * 4 + 3],
            0,
            "second image exceeding cumulative budget must not draw"
        );
    }

    #[test]
    fn m53_b22_svg_rejects_nested_svg_data_url() {
        use base64::Engine as _;
        let inner = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><rect width=\"4\" height=\"4\" fill=\"#ff0000\"/></svg>";
        let encoded = base64::engine::general_purpose::STANDARD.encode(inner);
        let outer = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\">\
             <image width=\"4\" height=\"4\" href=\"data:image/svg+xml;base64,{encoded}\"/>\
             </svg>"
        );
        let decoded = decode_svg(outer.as_bytes(), (4, 4), &Limits::default()).unwrap();
        assert_eq!(decoded.pixels[3], 0, "nested SVG data URL must not render");
    }

    #[test]
    fn m53_b22_raster_format_and_bytes_rejects_u64_overflow() {
        let huge = Limits {
            max_width: u32::MAX,
            max_height: u32::MAX,
            max_decoded_bytes: u64::MAX,
        };
        assert_eq!(
            raster_format_and_bytes(&png_claiming(u32::MAX, u32::MAX), &huge),
            None
        );
    }

    #[test]
    fn text_draws_with_the_bundled_faces_whatever_family_it_names() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30"><text x="2" y="24" font-family="ArialMT, Arial" font-size="24" fill="#000">45</text></svg>"##;
        let img = decode_svg(svg, (60, 30), &Limits::default()).unwrap();
        let inked = img.pixels.chunks(4).filter(|p| p[3] > 128).count();
        assert!(inked > 30, "the digits are drawn: {inked} pixels");

        let long = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><text>{}</text></svg>",
            "x".repeat(MAX_SVG_TEXT_CHARS + 1)
        );
        assert!(text_chars(long.as_bytes()) > MAX_SVG_TEXT_CHARS);
        // Over the cap the SVG still loads, its text undrawn.
        let undrawn = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"30\"><rect width=\"1\" height=\"1\"/><text x=\"2\" y=\"24\" font-size=\"24\">{}</text></svg>",
            "4".repeat(MAX_SVG_TEXT_CHARS + 1)
        );
        let img = decode_svg(undrawn.as_bytes(), (60, 30), &Limits::default()).unwrap();
        let inked = img.pixels.chunks(4).filter(|p| p[3] > 128).count();
        assert!(inked <= 1, "only the 1 px rect is drawn: {inked}");
        // References multiply the text they draw: 4^8 uses of 1 character.
        let mut nested = String::from("<defs><text id=\"l0\">x</text>");
        for level in 1..=8 {
            let prev = level - 1;
            nested.push_str(&format!("<g id=\"l{level}\">"));
            for _ in 0..4 {
                nested.push_str(&format!("<use href=\"#l{prev}\"/>"));
            }
            nested.push_str("</g>");
        }
        nested.push_str("</defs><use href=\"#l8\"/>");
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\">{nested}</svg>"
        );
        assert!(text_chars(svg.as_bytes()) > MAX_SVG_TEXT_CHARS);
        // A reference cycle counts once and ends.
        let cycle = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><g id="a"><text>hi</text><use href="#a"/></g></svg>"##;
        assert_eq!(text_chars(cycle.as_bytes()), 2);
        // Hrefs read as usvg reads them; tref, text that patterns, markers,
        // clip paths or masks may repeat, unresolvable references and deep
        // nesting leave the text undrawn.
        assert_eq!(href_id("  #a b "), Some("a"));
        let tref = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><text id="t">x<tref href="#t"/></text></svg>"##;
        assert!(text_chars(tref.as_bytes()) > MAX_SVG_TEXT_CHARS);
        let odd = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><text>x</text><use href="url(#t)"/></svg>"##;
        assert!(text_chars(odd.as_bytes()) > MAX_SVG_TEXT_CHARS);
        let deep = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\">{}<text>x</text>{}</svg>",
            "<g>".repeat(300),
            "</g>".repeat(300)
        );
        assert!(text_chars(deep.as_bytes()) > MAX_SVG_TEXT_CHARS);
        // Text in a nested SVG image is never drawn.
        {
            use base64::Engine as _;
            let inner = br##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30"><text x="2" y="24" font-size="24">45</text></svg>"##;
            let outer = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"30\"><image width=\"60\" height=\"30\" href=\"data:image/svg+xml;base64,{}\"/></svg>",
                base64::engine::general_purpose::STANDARD.encode(inner)
            );
            let img = decode_svg(outer.as_bytes(), (60, 30), &Limits::default()).unwrap();
            assert_eq!(img.pixels.chunks(4).filter(|p| p[3] > 128).count(), 0);
        }
        for wrap in ["pattern", "marker", "clipPath", "mask"] {
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><{wrap} id=\"p\"><text>x</text></{wrap}></svg>"
            );
            assert!(text_chars(svg.as_bytes()) > MAX_SVG_TEXT_CHARS, "{wrap}");
        }
    }
}
