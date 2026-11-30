//! Text body, paragraph, list, hyperlink, and speaker notes extraction for PPTX.

use std::collections::{HashMap, HashSet};

use coursecraft_course::{
    Align, Autofit, Baseline, Color, FillStyle, Glow, Link, ListKind, NumberScheme, Object,
    ObjectKind, Outline, Paragraph, Shadow, ShapeKind, Slide, TextRun, TextStyle, VAlign,
    is_valid_link_url,
};

use crate::archive::Relationship;
use crate::master_layout::SlideLayout;
use crate::theme::{ThemePalette, resolve_first_color_child, resolve_solid_fill};
use crate::xml_tree::XmlNode;
use crate::{ReportItem, SkipKind};

/// Extracted text information from `<p:txBody>`.
pub(crate) struct ExtractedText {
    pub(crate) text: String,
    pub(crate) style: TextStyle,
    pub(crate) runs: Vec<TextRun>,
    pub(crate) paragraphs: Vec<Paragraph>,
    pub(crate) autofit: Autofit,
    pub(crate) has_text: bool,
}

/// What link resolution needs while reading one slide's text.
#[derive(Clone, Copy)]
pub(crate) struct TextLinkContext<'a> {
    pub(crate) slide_rels: &'a HashMap<String, Relationship>,
    pub(crate) slide_parts: &'a HashMap<String, String>,
}

/// Inherited `bodyPr` and `lstStyle`/`txStyles` nodes for text extraction.
#[derive(Default)]
pub(crate) struct TextInheritance {
    pub(crate) body_pr: Vec<XmlNode>,
    pub(crate) lst_styles: Vec<XmlNode>,
}

/// Extracted shape geometry, fill and outline information.
pub(crate) struct ExtractedShape {
    pub(crate) kind: Option<ShapeKind>,
    pub(crate) fill: Option<Color>,
    pub(crate) fill_style: Option<FillStyle>,
    pub(crate) outline: Option<Outline>,
    pub(crate) adjust: Vec<f32>,
    pub(crate) is_custom: bool,
    pub(crate) shadow: Option<Shadow>,
    pub(crate) glow: Option<Glow>,
}

/// Extract notes body text from a notes slide XML document.
pub(crate) fn extract_notes_body(tree: &XmlNode, layout: SlideLayout) -> Option<String> {
    for sp in tree.children_named("sp").chain(
        tree.find_descendant("spTree")
            .into_iter()
            .flat_map(|t| t.children_named("sp")),
    ) {
        if let Some(nv) = sp.child("nvSpPr")
            && let Some(nv_pr) = nv.child("nvPr")
            && let Some(ph) = nv_pr.child("ph")
            && ph.attr("type").is_some_and(|t| t == "body")
            && let Some(tx_body) = sp.child("txBody")
        {
            let default_theme = ThemePalette::default();
            let text_info = extract_text_runs(tx_body, layout, None, &default_theme, None);
            let trimmed = text_info.text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

#[derive(Default)]
struct RunDefaults {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strikethrough: Option<bool>,
    baseline: Option<Baseline>,
    size: Option<f32>,
    color: Option<Color>,
    font: Option<String>,
    highlight: Option<Color>,
    shadow: Option<bool>,
}

fn parse_run_props(
    r_pr: &XmlNode,
    layout: SlideLayout,
    theme: &ThemePalette,
    out: &mut RunDefaults,
) {
    if out.font.is_none()
        && let Some(typeface) = r_pr
            .child("latin")
            .and_then(|latin| latin.attr("typeface"))
            .map(str::trim)
            .filter(|name| !name.is_empty())
    {
        out.font = Some(typeface.to_string());
    }
    if out.bold.is_none()
        && let Some(b) = r_pr.attr("b")
    {
        out.bold = Some(b == "1" || b == "true");
    }
    if out.italic.is_none()
        && let Some(i) = r_pr.attr("i")
    {
        out.italic = Some(i == "1" || i == "true");
    }
    if out.underline.is_none()
        && let Some(u) = r_pr.attr("u")
    {
        out.underline = Some(u != "none");
    }
    if out.strikethrough.is_none()
        && let Some(strike) = r_pr.attr("strike")
    {
        out.strikethrough = Some(strike != "noStrike");
    }
    if out.baseline.is_none()
        && let Some(base_str) = r_pr.attr("baseline")
        && let Ok(val) = base_str.trim().parse::<f64>()
        && val.is_finite()
    {
        out.baseline = Some(if val > 0.0 {
            Baseline::Superscript
        } else if val < 0.0 {
            Baseline::Subscript
        } else {
            Baseline::Normal
        });
    }
    if out.size.is_none()
        && let Some(sz_str) = r_pr.attr("sz")
        && let Ok(sz_val) = sz_str.trim().parse::<f64>()
    {
        let pt = sz_val / 100.0;
        let px = (pt * (4.0 / 3.0) * layout.font_scale()).clamp(1.0, 400.0);
        if pt > 0.0 && px.is_finite() {
            out.size = Some(px as f32);
        }
    }
    if out.color.is_none()
        && let Some(col) = resolve_solid_fill(r_pr, theme)
    {
        out.color = Some(col);
    }
    if out.highlight.is_none()
        && let Some(highlight) = r_pr.child("highlight")
        && let Some(col) = resolve_first_color_child(highlight, theme)
    {
        out.highlight = Some(col);
    }
    if out.shadow.is_none()
        && r_pr
            .child("effectLst")
            .is_some_and(|effects| effects.child("outerShdw").is_some())
    {
        out.shadow = Some(true);
    }
}

fn lvl_p_pr_name(level: u8) -> &'static str {
    match level {
        0 => "lvl1pPr",
        1 => "lvl2pPr",
        2 => "lvl3pPr",
        3 => "lvl4pPr",
        4 => "lvl5pPr",
        5 => "lvl6pPr",
        6 => "lvl7pPr",
        7 => "lvl8pPr",
        _ => "lvl9pPr",
    }
}

/// Extract text runs and styling from `<p:txBody>`.
fn extract_body_props(
    tx_body: &XmlNode,
    layout: SlideLayout,
    inheritance: Option<&TextInheritance>,
) -> (
    VAlign,
    Autofit,
    bool,
    Option<coursecraft_course::TextInsets>,
    coursecraft_course::TextDirection,
) {
    let mut valign = VAlign::Top;
    let mut autofit = Autofit::None;
    let mut wrap = true;
    let mut insets: Option<coursecraft_course::TextInsets> = None;
    let mut direction = coursecraft_course::TextDirection::Horizontal;
    let mut found_anchor = false;
    let mut found_autofit = false;
    let mut found_wrap = false;
    let mut found_insets = false;
    let mut found_dir = false;
    for body_pr in tx_body
        .child("bodyPr")
        .into_iter()
        .chain(inheritance.into_iter().flat_map(|inh| inh.body_pr.iter()))
    {
        if !found_anchor && let Some(anchor) = body_pr.attr("anchor") {
            valign = match anchor {
                "ctr" => VAlign::Middle,
                "b" => VAlign::Bottom,
                _ => VAlign::Top,
            };
            found_anchor = true;
        }
        if !found_autofit && body_pr.child("normAutofit").is_some() {
            autofit = Autofit::Shrink;
            found_autofit = true;
        }
        if !found_wrap && let Some(w) = body_pr.attr("wrap") {
            wrap = w != "none";
            found_wrap = true;
        }
        if !found_insets
            && (body_pr.attr("lIns").is_some()
                || body_pr.attr("tIns").is_some()
                || body_pr.attr("rIns").is_some()
                || body_pr.attr("bIns").is_some())
        {
            let emu_to_px = |attr_name: &str, default_emu: f64| -> f32 {
                let emu = body_pr
                    .attr(attr_name)
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(default_emu);
                (emu * layout.scale) as f32
            };
            insets = Some(coursecraft_course::TextInsets {
                left: emu_to_px("lIns", 91440.0),
                top: emu_to_px("tIns", 45720.0),
                right: emu_to_px("rIns", 91440.0),
                bottom: emu_to_px("bIns", 45720.0),
            });
            found_insets = true;
        }
        if !found_dir && let Some(vert) = body_pr.attr("vert") {
            direction = match vert {
                "vert" | "eaVert" => coursecraft_course::TextDirection::Vertical,
                "vert270" => coursecraft_course::TextDirection::Vertical270,
                _ => coursecraft_course::TextDirection::Horizontal,
            };
            found_dir = true;
        }
    }
    if !found_insets && tx_body.child("bodyPr").is_some() {
        insets = Some(coursecraft_course::TextInsets {
            left: (91_440.0 * layout.scale) as f32,
            top: (45_720.0 * layout.scale) as f32,
            right: (91_440.0 * layout.scale) as f32,
            bottom: (45_720.0 * layout.scale) as f32,
        });
    }
    (valign, autofit, wrap, insets, direction)
}

pub(crate) fn extract_text_runs(
    tx_body: &XmlNode,
    layout: SlideLayout,
    links: Option<TextLinkContext<'_>>,
    theme: &ThemePalette,
    inheritance: Option<&TextInheritance>,
) -> ExtractedText {
    let (valign, autofit, wrap, insets, direction) =
        extract_body_props(tx_body, layout, inheritance);

    let mut align = Align::Left;
    let mut first_paragraph = true;
    let mut runs: Vec<TextRun> = Vec::new();
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let default_18pt_px = (18.0 * (4.0 / 3.0) * layout.font_scale()).clamp(1.0, 400.0) as f32;

    for p in tx_body.children_named("p") {
        let p_pr = p.child("pPr");
        let raw_level = p_pr
            .and_then(|pr| pr.attr("lvl"))
            .and_then(|v| v.trim().parse::<u8>().ok())
            .unwrap_or(0)
            .min(8);
        let lvl_tag = lvl_p_pr_name(raw_level);

        // Build priority chain of pPr nodes for this paragraph.
        let mut p_pr_chain: Vec<&XmlNode> = Vec::new();
        if let Some(pr) = p_pr {
            p_pr_chain.push(pr);
        }
        if let Some(ls) = tx_body.child("lstStyle") {
            if let Some(lvl_pr) = ls.child(lvl_tag) {
                p_pr_chain.push(lvl_pr);
            } else if raw_level == 0
                && let Some(def_pr) = ls.child("defPPr")
            {
                p_pr_chain.push(def_pr);
            }
        }
        if let Some(inh) = inheritance {
            for ls in &inh.lst_styles {
                if let Some(lvl_pr) = ls.child(lvl_tag) {
                    p_pr_chain.push(lvl_pr);
                } else if raw_level == 0
                    && let Some(def_pr) = ls.child("defPPr")
                {
                    p_pr_chain.push(def_pr);
                }
            }
        }

        if first_paragraph {
            if let Some(algn) = p_pr_chain.iter().find_map(|pr| pr.attr("algn")) {
                align = match algn {
                    "ctr" => Align::Center,
                    "r" => Align::Right,
                    "just" | "justLow" | "dist" => Align::Justify,
                    _ => Align::Left,
                };
            }
            first_paragraph = false;
        } else {
            // Join paragraphs with \n
            if let Some(last) = runs.last_mut() {
                last.text.push('\n');
            } else {
                runs.push(TextRun {
                    weight: None,
                    text: "\n".to_string(),
                    bold: None,
                    italic: None,
                    underline: None,
                    size: None,
                    color: None,
                    link: None,
                    font: None,
                    strikethrough: None,
                    baseline: None,
                    letter_spacing: None,
                    highlight: None,
                    shadow: None,
                });
            }
        }

        let mut para_defaults = RunDefaults::default();
        for pr in &p_pr_chain {
            if let Some(def_r_pr) = pr.child("defRPr") {
                parse_run_props(def_r_pr, layout, theme, &mut para_defaults);
            }
        }

        let para_base_px = para_defaults.size.unwrap_or(default_18pt_px);
        paragraphs.push(paragraph_from(
            &p_pr_chain,
            raw_level.min(4),
            layout,
            theme,
            para_base_px,
        ));

        for child in &p.children {
            match child.name.as_str() {
                "r" => {
                    let mut run_props = RunDefaults::default();
                    let mut link = None;

                    if let Some(r_pr) = child.child("rPr") {
                        parse_run_props(r_pr, layout, theme, &mut run_props);
                        link = links.and_then(|links| resolve_run_link(r_pr, links));
                    }

                    let t_text = child.child("t").map(|t| t.text.as_str()).unwrap_or("");
                    if !t_text.is_empty() {
                        runs.push(TextRun {
                            weight: None,
                            text: t_text.to_string(),
                            bold: run_props.bold.or(para_defaults.bold),
                            italic: run_props.italic.or(para_defaults.italic),
                            underline: run_props.underline.or(para_defaults.underline),
                            size: run_props.size.or(para_defaults.size),
                            color: run_props.color.or_else(|| para_defaults.color.clone()),
                            link,
                            font: run_props.font.or_else(|| para_defaults.font.clone()),
                            strikethrough: run_props.strikethrough.or(para_defaults.strikethrough),
                            baseline: run_props.baseline.or(para_defaults.baseline),
                            letter_spacing: None,
                            highlight: run_props
                                .highlight
                                .or_else(|| para_defaults.highlight.clone()),
                            shadow: run_props.shadow.or(para_defaults.shadow),
                        });
                    }
                }
                "br" => {
                    if let Some(last) = runs.last_mut() {
                        last.text.push('\n');
                    } else {
                        runs.push(TextRun {
                            weight: None,
                            text: "\n".to_string(),
                            bold: None,
                            italic: None,
                            underline: None,
                            size: None,
                            color: None,
                            link: None,
                            font: None,
                            strikethrough: None,
                            baseline: None,
                            letter_spacing: None,
                            highlight: None,
                            shadow: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    let concat_text: String = runs.iter().map(|r| r.text.as_str()).collect();
    let has_text = !concat_text.trim().is_empty();

    // Paragraph default: the first explicit/inherited run size, else 18pt default.
    let default_size = runs.iter().find_map(|r| r.size).unwrap_or(default_18pt_px);
    let style = TextStyle {
        weight: None,
        font: "Inter".to_string(),
        size: default_size,
        color: Color("#1F1F1F".to_string()),
        bold: false,
        italic: false,
        underline: false,
        align,
        valign,
        wrap,
        insets,
        direction,
        strikethrough: false,
        baseline: Baseline::Normal,
        letter_spacing: 0.0,
    };

    ExtractedText {
        text: concat_text,
        style,
        runs,
        paragraphs,
        autofit,
        has_text,
    }
}

fn map_number_scheme(val: Option<&str>) -> Option<NumberScheme> {
    match val? {
        "arabicPeriod" => Some(NumberScheme::ArabicPeriod),
        "arabicParenR" => Some(NumberScheme::ArabicParenR),
        "alphaLcPeriod" => Some(NumberScheme::AlphaLcPeriod),
        "alphaLcParenR" => Some(NumberScheme::AlphaLcParenR),
        "alphaUcPeriod" => Some(NumberScheme::AlphaUcPeriod),
        "romanLcPeriod" => Some(NumberScheme::RomanLcPeriod),
        "romanUcPeriod" => Some(NumberScheme::RomanUcPeriod),
        _ => None,
    }
}

/// Read one paragraph's list, level, bullet/numbering and spacing from its `pPr` chain.
fn paragraph_from(
    p_pr_chain: &[&XmlNode],
    level: u8,
    layout: SlideLayout,
    theme: &ThemePalette,
    para_base_px: f32,
) -> Paragraph {
    if p_pr_chain.is_empty() {
        return Paragraph::default();
    }
    let mut list = ListKind::None;
    let mut bullet = None;
    let mut number_scheme = None;
    let mut start_at = None;
    for pr in p_pr_chain {
        if pr.child("buNone").is_some() {
            list = ListKind::None;
            break;
        } else if let Some(bu_char) = pr.child("buChar") {
            list = ListKind::Bullet;
            bullet = bu_char.attr("char").map(str::to_owned);
            break;
        } else if let Some(bu_num) = pr.child("buAutoNum") {
            list = ListKind::Number;
            number_scheme = map_number_scheme(bu_num.attr("type"));
            start_at = bu_num
                .attr("startAt")
                .and_then(|v| v.trim().parse::<u32>().ok())
                .filter(|&v| v >= 1);
            break;
        }
    }

    let bullet_color = p_pr_chain
        .iter()
        .find_map(|pr| pr.child("buClr"))
        .and_then(|clr| resolve_first_color_child(clr, theme));

    let bullet_size = p_pr_chain.iter().find_map(|pr| {
        if let Some(pct) = pr
            .child("buSzPct")
            .and_then(|n| n.attr("val"))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
        {
            let px = (f64::from(para_base_px) * (pct / 100_000.0)).clamp(1.0, 400.0);
            Some(px as f32)
        } else if let Some(pts) = pr
            .child("buSzPts")
            .and_then(|n| n.attr("val"))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
        {
            let px = (pts / 100.0 * (4.0 / 3.0) * layout.font_scale()).clamp(1.0, 400.0);
            Some(px as f32)
        } else {
            None
        }
    });

    // `spcPct` is a multiple; `spcPts` is PowerPoint's exact line height.
    enum Spacing {
        Multiple(f32),
        Exactly(f32),
    }
    let spacing = p_pr_chain.iter().find_map(|pr| {
        let spc = pr.child("lnSpc")?;
        if let Some(val) = spc
            .child("spcPct")
            .and_then(|pct| pct.attr("val"))
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
        {
            return Some(Spacing::Multiple(
                ((val / 100_000.0) as f32).clamp(0.8, 3.0),
            ));
        }
        spc.child("spcPts")
            .and_then(|p| p.attr("val"))
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|pts| {
                let px = (pts / 100.0) * (4.0 / 3.0) * layout.font_scale();
                Spacing::Exactly((px as f32).clamp(1.0, coursecraft_course::LineHeight::MAX))
            })
    });
    let (line_spacing, line_height) = match spacing {
        Some(Spacing::Multiple(m)) if m.is_finite() => (m, None),
        Some(Spacing::Exactly(px)) => (1.0, Some(coursecraft_course::LineHeight::Exactly(px))),
        _ => (1.0, None),
    };
    let space = |name: &str| -> f32 {
        p_pr_chain
            .iter()
            .find_map(|pr| {
                pr.child(name)
                    .and_then(|spc| spc.child("spcPts"))
                    .and_then(|pts| pts.attr("val"))
                    .and_then(|value| value.trim().parse::<f64>().ok())
            })
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|value| (value / 100.0 * (4.0 / 3.0) * layout.font_scale()) as f32)
            .map(|value| value.clamp(0.0, 200.0))
            .unwrap_or(0.0)
    };
    Paragraph {
        list,
        level,
        line_spacing,
        line_height,
        space_before: space("spcBef"),
        space_after: space("spcAft"),
        bullet,
        bullet_color,
        bullet_size,
        number_scheme,
        start_at,
    }
}

/// Resolve a run's `a:hlinkClick` to a URL or a slide in this import.
fn resolve_run_link(r_pr: &XmlNode, links: TextLinkContext<'_>) -> Option<Link> {
    let hlink = r_pr.child("hlinkClick")?;
    let action = hlink.attr("action").unwrap_or_default();
    let rid = hlink.attr("r:id").or_else(|| hlink.attr("id"));
    let rel = rid.and_then(|id| links.slide_rels.get(id));
    if action == "ppaction://hlinksldjump"
        && let Some(rel) = rel
        && let Some(target) = rel.target.as_deref()
        && let Some(slide) = links.slide_parts.get(target)
    {
        return Some(Link::Slide {
            slide: slide.clone(),
        });
    }
    if let Some(url) = rel.and_then(|rel| rel.external_target.clone())
        && is_valid_link_url(&url)
    {
        return Some(Link::Url { url });
    }
    None
}

/// Drop `Link::Slide` values whose target slide was not imported (for example,
/// a hidden slide with `<p:sld show="0">`) and record one report line per link.
pub(crate) fn drop_links_to_unimported_slides(
    slides: &mut [Slide],
    report_items: &mut Vec<ReportItem>,
) {
    let imported_ids: HashSet<String> = slides.iter().map(|s| s.id.clone()).collect();
    let mut check_runs = |slide_num: usize, runs: &mut [TextRun]| {
        for run in runs {
            if let Some(Link::Slide { slide: target }) = &run.link
                && !imported_ids.contains(target)
            {
                report_items.push(ReportItem {
                    slide: slide_num,
                    kind: SkipKind::HiddenSlide,
                    note: format!("Dropped link to skipped hidden slide {target}"),
                });
                run.link = None;
            }
        }
    };
    let mut check_objects = |slide_num: usize, objects: &mut [Object]| {
        for object in objects {
            match &mut object.kind {
                ObjectKind::Text { runs, .. } => check_runs(slide_num, runs),
                ObjectKind::Shape {
                    text: Some(text), ..
                } => check_runs(slide_num, &mut text.runs),
                ObjectKind::Table { rows, .. } => {
                    for row in rows {
                        for cell in &mut row.cells {
                            check_runs(slide_num, &mut cell.runs);
                        }
                    }
                }
                _ => {}
            }
        }
    };
    for slide in slides {
        let slide_num = slide
            .id
            .strip_prefix("slide")
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1);
        check_objects(slide_num, &mut slide.objects);
        for layer in &mut slide.layers {
            check_objects(slide_num, &mut layer.objects);
        }
    }
}
