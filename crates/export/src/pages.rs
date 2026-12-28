//! Shared page model for the review exports (PDF and Word).
//!
//! One [`ReviewPage`] is a slide picture plus the words that belong with it:
//! the heading, the speaker notes and the slide's visible text. Both document
//! writers consume the same list, so they always agree on what a reviewer sees.

use std::cmp::Ordering;
use std::sync::Arc;

use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES, CHART_MAX_SERIES, ChartNumberMarks, Course,
    Object, ObjectKind, Slide, TextRun, format_chart_share_in, format_chart_value_in,
    pie_slice_weights,
};
use coursecraft_render::{
    MediaSource, RenderMode, RenderOptions, SystemFontProvider, render_slide_rgba_with_provider,
};

use crate::player_sections::player_sections;
use crate::review_sections::{ReviewSection, review_sections};

/// The installed-font provider of this machine (desktop only), so review
/// pictures draw the faces the editor shows. Absent on wasm, where no
/// installed fonts exist. Only faces the course's text asks for are loaded.
#[cfg(not(target_arch = "wasm32"))]
fn desktop_font_provider() -> Option<Arc<dyn SystemFontProvider>> {
    Some(Arc::new(
        coursecraft_render::IndexFontProvider::desktop().clone(),
    ))
}

#[cfg(target_arch = "wasm32")]
fn desktop_font_provider() -> Option<Arc<dyn SystemFontProvider>> {
    None
}

/// Longest text kept for one page, in characters.
const MAX_TEXT_CHARS: usize = 20_000;

/// Width limits for the rendered slide picture, in pixels.
const MIN_IMAGE_WIDTH: u32 = 320;
const MAX_IMAGE_WIDTH: u32 = 2400;

/// Why a review export could not be produced.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// A slide could not be drawn.
    #[error("render failed: {0}")]
    Render(String),
    /// A picture could not be encoded.
    #[error("image encoding failed: {0}")]
    Encoding(String),
}

/// What to put in a review document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewOptions {
    /// Include the slide notes.
    pub include_notes: bool,
    /// Include the slide's text.
    pub include_text: bool,
    /// Add a page for every slide layer.
    pub include_layers: bool,
    /// Append the question-bank slides.
    pub include_banks: bool,
    /// Width of the rendered slide picture, in pixels (clamped to 320..=2400).
    pub image_width: u32,
    /// List the slide's triggers as sentences.
    pub include_triggers: bool,
    /// List the question's answers, which are right, and its feedback.
    pub include_answers: bool,
    /// List the alternative text of pictures and other described objects.
    pub include_alt_text: bool,
    /// List what the slide's audio and video say, from captions or transcript.
    pub include_narration: bool,
}

impl Default for ReviewOptions {
    fn default() -> Self {
        Self {
            include_notes: true,
            include_text: true,
            include_layers: false,
            include_banks: true,
            image_width: 1600,
            include_triggers: false,
            include_answers: false,
            include_alt_text: false,
            include_narration: false,
        }
    }
}

/// One page of a review document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewPage {
    /// Heading, such as `"3. Check your knowledge"`.
    pub heading: String,
    /// The slide drawn as a JPEG.
    pub jpeg: Vec<u8>,
    /// Picture width in pixels.
    pub width: u32,
    /// Picture height in pixels.
    pub height: u32,
    /// Speaker notes, empty when excluded.
    pub notes: String,
    /// The slide's plain text, top to bottom.
    pub text: Vec<String>,
    /// The optional blocks chosen in [`ReviewOptions`], empty ones left out.
    pub sections: Vec<ReviewSection>,
}

/// Build the review pages for `course`, following play order.
///
/// Bank slides are appended after the scene slides when
/// [`ReviewOptions::include_banks`] is set. Each page is drawn in authoring
/// mode at [`ReviewOptions::image_width`], clamped to 320..=2400 pixels.
///
/// # Errors
/// Returns [`ExportError::Render`] when a slide cannot be drawn and
/// [`ExportError::Encoding`] when its picture cannot be encoded.
pub fn review_pages(
    course: &Course,
    media: &dyn MediaSource,
    options: &ReviewOptions,
) -> Result<Vec<ReviewPage>, ExportError> {
    review_pages_with_provider(course, media, options, desktop_font_provider())
}

/// Like [`review_pages`], with an installed-font provider (desktop only) for
/// the slide pictures, so they draw the faces the editor shows.
///
/// # Errors
/// Returns [`ExportError::Render`] when a slide cannot be drawn and
/// [`ExportError::Encoding`] when its picture cannot be encoded.
pub fn review_pages_with_provider(
    course: &Course,
    media: &dyn MediaSource,
    options: &ReviewOptions,
    provider: Option<Arc<dyn SystemFontProvider>>,
) -> Result<Vec<ReviewPage>, ExportError> {
    let width = options.image_width.clamp(MIN_IMAGE_WIDTH, MAX_IMAGE_WIDTH);
    let mut pages: Vec<ReviewPage> = Vec::new();
    for (index, slide) in course.slides().enumerate() {
        let number = index.saturating_add(1);
        let heading = format!("{number}. {}", slide.title);
        pages.push(build_page(
            course, media, slide, heading, width, None, options, &provider,
        )?);
        if index == 0
            && let Some(page) = pages.last_mut()
        {
            page.sections.extend(player_sections(course, options));
        }
        if options.include_layers {
            for layer in &slide.layers {
                let heading = format!("{number}. {} ▸ {}", slide.title, layer.name);
                pages.push(build_page(
                    course,
                    media,
                    slide,
                    heading,
                    width,
                    Some(layer.id.as_str()),
                    options,
                    &provider,
                )?);
            }
        }
    }
    if options.include_banks {
        for bank in &course.banks {
            for slide in &bank.slides {
                let heading = format!("Bank {}: {}", bank.title, slide.title);
                pages.push(build_page(
                    course,
                    media,
                    slide,
                    heading.clone(),
                    width,
                    None,
                    options,
                    &provider,
                )?);
                if options.include_layers {
                    for layer in &slide.layers {
                        let heading = format!("{heading} ▸ {}", layer.name);
                        pages.push(build_page(
                            course,
                            media,
                            slide,
                            heading,
                            width,
                            Some(layer.id.as_str()),
                            options,
                            &provider,
                        )?);
                    }
                }
            }
        }
    }
    Ok(pages)
}

#[allow(clippy::too_many_arguments)]
fn build_page(
    course: &Course,
    media: &dyn MediaSource,
    slide: &Slide,
    heading: String,
    width: u32,
    layer: Option<&str>,
    options: &ReviewOptions,
    provider: &Option<Arc<dyn SystemFontProvider>>,
) -> Result<ReviewPage, ExportError> {
    let render = RenderOptions {
        width,
        mode: RenderMode::Authoring,
        layers: layer.map(|id| vec![id.to_owned()]).unwrap_or_default(),
        at_ms: None,
    };
    let image =
        render_slide_rgba_with_provider(course, &slide.id, &render, media, provider.clone())
            .map_err(|error| ExportError::Render(error.to_string()))?;
    let jpeg = encode_jpeg(&image.pixels, image.width, image.height)?;

    let notes = if options.include_notes {
        capped(&slide.notes)
    } else {
        String::new()
    };
    let marks = ChartNumberMarks::of(course.slides_language());
    let text = if options.include_text {
        let mut texts = match layer {
            Some(id) => slide
                .layer(id)
                .map(|layer| layer_texts(layer, marks))
                .unwrap_or_default(),
            None => slide_texts(slide, marks),
        };
        let budget = MAX_TEXT_CHARS.saturating_sub(notes.chars().count());
        cap_texts(&mut texts, budget);
        texts
    } else {
        let budget = MAX_TEXT_CHARS.saturating_sub(notes.chars().count());
        let mut texts = scrolling_texts(slide, layer, marks);
        cap_texts(&mut texts, budget);
        texts
    };

    let used = notes
        .chars()
        .count()
        .saturating_add(text.iter().map(|t| t.chars().count()).sum());
    let budget = MAX_TEXT_CHARS.saturating_sub(used);
    let sections = review_sections(course, media, slide, layer, options, budget);

    Ok(ReviewPage {
        heading,
        jpeg,
        width: image.width,
        height: image.height,
        notes,
        text,
        sections,
    })
}

fn encode_jpeg(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, ExportError> {
    coursecraft_media::encode_jpeg_rgba(width, height, pixels, 85)
        .map_err(|error| ExportError::Encoding(error.to_string()))
}

/// The base layer's text, top to bottom, then the question.
fn slide_texts(slide: &Slide, marks: ChartNumberMarks) -> Vec<String> {
    let mut positioned: Vec<(f32, String)> = Vec::new();
    for object in &slide.objects {
        for text in object_texts(object, marks) {
            positioned.push((object.frame.y, text));
        }
    }
    positioned.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));

    let mut texts: Vec<String> = positioned.into_iter().map(|(_, text)| text).collect();
    if let Some(question) = &slide.question {
        if !question.prompt.trim().is_empty() {
            texts.push(question.prompt.clone());
        }
        for choice in &question.choices {
            if !choice.text.trim().is_empty() {
                texts.push(choice.text.clone());
            }
        }
        for pair in &question.pairs {
            texts.push(format!("{} – {}", pair.left.trim(), pair.right.trim()));
        }
        if !question.word_bank_text.trim().is_empty() {
            texts.push(coursecraft_course::word_bank_text_with_gaps(
                &question.word_bank_text,
            ));
            texts.push(question.word_bank_words().join(" / "));
        }
    }
    texts
}

/// The text of the boxes that scroll: the picture shows only its beginning, so it is listed even
/// when the slide's text is left out.
fn scrolling_texts(slide: &Slide, layer: Option<&str>, marks: ChartNumberMarks) -> Vec<String> {
    let objects = match layer {
        Some(id) => slide
            .layer(id)
            .map(|layer| layer.objects.as_slice())
            .unwrap_or_default(),
        None => slide.objects.as_slice(),
    };
    objects
        .iter()
        .filter(|object| object.scrolls_text())
        .flat_map(|object| object_texts(object, marks))
        .collect()
}

/// A layer's text, top to bottom.
fn layer_texts(layer: &coursecraft_course::Layer, marks: ChartNumberMarks) -> Vec<String> {
    let mut positioned: Vec<(f32, String)> = Vec::new();
    for object in &layer.objects {
        for text in object_texts(object, marks) {
            positioned.push((object.frame.y, text));
        }
    }
    positioned.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    positioned.into_iter().map(|(_, text)| text).collect()
}

fn runs_or_plain(text: &str, runs: &[TextRun]) -> String {
    if runs.is_empty() {
        text.to_owned()
    } else {
        runs.iter().map(|run| run.text.as_str()).collect()
    }
}

/// The object's words, a chart's numbers included, written with `marks`.
pub(crate) fn object_texts(object: &Object, marks: ChartNumberMarks) -> Vec<String> {
    match &object.kind {
        ObjectKind::Text { text, runs, .. } => non_empty(&runs_or_plain(text, runs)),
        ObjectKind::Shape {
            text: Some(text), ..
        } => non_empty(&runs_or_plain(&text.text, &text.runs)),
        ObjectKind::Button { label, .. } => non_empty(label),
        ObjectKind::Marker {
            title, body, runs, ..
        } => {
            let mut out = non_empty(title);
            out.extend(non_empty(&runs_or_plain(body, runs)));
            out
        }
        ObjectKind::Path { path } => path
            .text
            .as_ref()
            .map_or_else(Vec::new, |st| non_empty(&runs_or_plain(&st.text, &st.runs))),
        ObjectKind::Table { rows, .. } => rows
            .iter()
            .flat_map(|row| row.cells.iter())
            .flat_map(|cell| non_empty(&runs_or_plain(&cell.text, &cell.runs)))
            .collect(),
        ObjectKind::Chart { .. } => chart_lines(&object.kind, marks),
        _ => Vec::new(),
    }
}

/// A chart's title and axis titles, then one line per category with its numbers as the
/// chart writes them: `North: 12 (2025), 15 (2026)`. A pie or doughnut draws the
/// positive values of its first series, so only those are listed, with their share:
/// `North: 12 (2025), 40%`.
fn chart_lines(kind: &ObjectKind, marks: ChartNumberMarks) -> Vec<String> {
    let ObjectKind::Chart {
        chart_kind,
        title,
        category_axis_title,
        value_axis_title,
        categories,
        series,
        number_format,
        prefix,
        suffix,
        ..
    } = kind
    else {
        return Vec::new();
    };
    // A course that does not validate can hold more than a chart draws.
    let label = |text: &str| -> String {
        let end = text.floor_char_boundary(CHART_MAX_LABEL_BYTES);
        text.get(..end).unwrap_or_default().trim().to_owned()
    };
    let number = |value: f64, name: &str| {
        let text = format_chart_value_in(
            value,
            *number_format,
            prefix.as_deref(),
            suffix.as_deref(),
            marks,
        );
        if name.is_empty() {
            text
        } else {
            format!("{text} ({name})")
        }
    };
    let line = |name: &str, values: &[String]| match (name.is_empty(), values.is_empty()) {
        (_, true) => name.to_owned(),
        (true, false) => values.join(", "),
        (false, false) => format!("{name}: {}", values.join(", ")),
    };
    let pie = chart_kind.is_pie_like();
    let axis_titles = [category_axis_title, value_axis_title];
    let mut lines: Vec<String> = std::iter::once(title)
        .chain(axis_titles.into_iter().filter(|_| !pie))
        .flatten()
        .flat_map(|text| non_empty(&label(text)))
        .collect();
    let categories: Vec<String> = categories
        .iter()
        .take(CHART_MAX_CATEGORIES)
        .map(|text| label(text))
        .collect();
    if pie {
        let Some(first) = series.first() else {
            return lines;
        };
        let name = label(&first.name);
        let (slices, total) = pie_slice_weights(&first.values, categories.len());
        lines.extend(slices.into_iter().filter_map(|(index, value, weight)| {
            let values = [
                number(value, &name),
                format_chart_share_in(weight, total, marks),
            ];
            Some(line(categories.get(index)?, &values))
        }));
    } else {
        let names: Vec<String> = series
            .iter()
            .take(CHART_MAX_SERIES)
            .map(|item| label(&item.name))
            .collect();
        lines.extend(categories.iter().enumerate().flat_map(|(index, category)| {
            let values: Vec<String> = series
                .iter()
                .zip(&names)
                .filter_map(|(item, name)| {
                    let value = item.values.get(index).copied().flatten()?;
                    value.is_finite().then(|| number(value, name))
                })
                .collect();
            non_empty(&line(category, &values))
        }));
    }
    lines
}

fn non_empty(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        Vec::new()
    } else {
        vec![text.to_owned()]
    }
}

fn capped(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

fn cap_texts(texts: &mut Vec<String>, budget: usize) {
    let mut budget = budget;
    let mut kept = Vec::with_capacity(texts.len());
    for text in texts.drain(..) {
        if budget == 0 {
            break;
        }
        let length = text.chars().count();
        if length <= budget {
            kept.push(text);
            budget = budget.saturating_sub(length);
        } else {
            kept.push(text.chars().take(budget).collect());
            budget = 0;
        }
    }
    *texts = kept;
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_course::{
        ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Color, Rect, Timing,
    };

    #[test]
    fn m112_s5_chart_export_pages_text() {
        let obj = Object {
            id: "chart_1".to_owned(),
            name: "Sales by Quarter".to_owned(),
            kind: ObjectKind::Chart {
                chart_kind: ChartKind::Column,
                title: Some("Sales by Quarter".to_owned()),
                categories: vec!["Q1".to_owned(), "Q2".to_owned()],
                series: vec![ChartSeries {
                    name: "North".to_owned(),
                    values: vec![Some(40.0), None],
                    color: Some(Color("#2F6FEB".to_owned())),
                    point_colors: Vec::new(),
                }],
                legend: ChartLegendPosition::Bottom,
                category_axis_title: Some("Quarter".to_owned()),
                value_axis_title: Some("Revenue".to_owned()),
                show_values: false,
                slice_labels: None,
                bold: false,
                italic: false,
                patterns: false,
                number_format: ChartNumberFormat::Integer,
                prefix: Some("₹".to_owned()),
                suffix: Some("k".to_owned()),
                min: None,
                max: None,
                font: None,
                text_size: None,
                text_color: None,
                background: None,
            },
            frame: Rect {
                x: 100.0,
                y: 100.0,
                w: 600.0,
                h: 360.0,
            },
            timing: Timing::default(),
            states: Vec::new(),
            initial_state: "normal".to_owned(),
            state_transition_ms: 0,
            entrance: None,
            exit: None,
            motion_paths: Vec::new(),
            emphasis: Vec::new(),
            focus_order: None,
            decorative: false,
            description: None,
            group: None,
            former_group: None,
            panel: None,
            rotation: 0.0,
            flip_h: false,
            flip_v: false,
            opacity: 1.0,
            shadow: None,
            glow: None,
            drag: None,
            locked: false,
            editor_hidden: false,
            button_set: None,
            placeholder: None,
            stretch: false,
            place: None,
            phone: None,
            backdrop: None,
        };
        let texts = object_texts(&obj, ChartNumberMarks::default());
        assert_eq!(
            texts,
            [
                "Sales by Quarter",
                "Quarter",
                "Revenue",
                "Q1: ₹40k (North)",
                "Q2"
            ]
        );
    }

    #[test]
    fn m112_f3_1_12_pie_export_lists_only_drawn_positive_first_series() {
        let obj = Object {
            id: "pie1".to_owned(),
            name: "Mix".to_owned(),
            kind: ObjectKind::Chart {
                chart_kind: coursecraft_course::ChartKind::Pie,
                title: Some("Mix".to_owned()),
                categories: vec![
                    "Keep".to_owned(),
                    "DropNeg".to_owned(),
                    "DropZero".to_owned(),
                    "Keep2".to_owned(),
                ],
                series: vec![
                    coursecraft_course::ChartSeries {
                        name: "First".to_owned(),
                        values: vec![Some(1e308), Some(-10.0), Some(0.0), Some(1e308)],
                        color: Some(coursecraft_course::Color("#2F6FEB".to_owned())),
                        point_colors: Vec::new(),
                    },
                    coursecraft_course::ChartSeries {
                        name: "SecondIgnored".to_owned(),
                        values: vec![Some(99.0), Some(99.0), Some(99.0), Some(99.0)],
                        color: Some(coursecraft_course::Color("#E11D48".to_owned())),
                        point_colors: Vec::new(),
                    },
                ],
                legend: coursecraft_course::ChartLegendPosition::Bottom,
                category_axis_title: None,
                value_axis_title: None,
                show_values: true,
                slice_labels: None,
                bold: false,
                italic: false,
                patterns: false,
                number_format: coursecraft_course::ChartNumberFormat::Auto,
                prefix: None,
                suffix: None,
                min: None,
                max: None,
                font: None,
                text_size: None,
                text_color: None,
                background: None,
            },
            frame: Rect {
                x: 100.0,
                y: 100.0,
                w: 600.0,
                h: 360.0,
            },
            timing: Timing::default(),
            states: Vec::new(),
            initial_state: "normal".to_owned(),
            state_transition_ms: 0,
            entrance: None,
            exit: None,
            motion_paths: Vec::new(),
            emphasis: Vec::new(),
            focus_order: None,
            decorative: false,
            description: None,
            group: None,
            former_group: None,
            panel: None,
            rotation: 0.0,
            flip_h: false,
            flip_v: false,
            opacity: 1.0,
            shadow: None,
            glow: None,
            drag: None,
            locked: false,
            editor_hidden: false,
            button_set: None,
            placeholder: None,
            stretch: false,
            place: None,
            phone: None,
            backdrop: None,
        };
        let texts = object_texts(&obj, ChartNumberMarks::default());
        assert_eq!(texts.len(), 3, "{texts:?}");
        assert_eq!(texts[0], "Mix");
        for (line, name) in texts[1..].iter().zip(["Keep: ", "Keep2: "]) {
            assert!(line.starts_with(name), "{line}");
            assert!(line.ends_with(" (First), 50%"), "{line}");
        }
    }

    #[test]
    fn chart_numbers_follow_the_language_and_a_pie_lists_one_series() {
        let mut kind = serde_json::json!({
            "type": "chart", "chart_kind": "column", "categories": ["North"],
            "series": [{ "name": "A", "values": [1.5] }, { "name": "B", "values": [2] }]
        });
        let lines = |kind: &serde_json::Value, language: &str| {
            let kind: ObjectKind = serde_json::from_value(kind.clone()).unwrap();
            chart_lines(&kind, ChartNumberMarks::of(Some(language)))
        };
        assert_eq!(lines(&kind, "it"), ["North: 1,5 (A), 2 (B)"]);
        kind["chart_kind"] = "pie".into();
        assert_eq!(lines(&kind, "en"), ["North: 1.5 (A), 100%"]);
    }
}
