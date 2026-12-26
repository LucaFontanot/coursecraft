//! Stacked text (`TextDirection::Stacked`): upright letters, one under the other. Each
//! paragraph is a column, a column that is higher than the box goes on in the next one, and
//! columns run from left to right.
//!
//! As for the turned directions, `align` places the text along its own direction (here down
//! the column: left is the top) and `valign` across it (top is the left edge).

use coursecraft_course::{
    Align, Autofit, Paragraph, ParagraphDirection, TextDirection, VAlign, clamp_letter_spacing,
};
use egui::{Context, Rect, Vec2, pos2, vec2};

use crate::ResolvedTextRun;
use crate::text_layout::{
    AUTOFIT_MIN_SCALE, LaidLink, LaidParagraph, LaidText, grapheme_boundaries,
    layout_text_with_columns, layout_text_with_wrap,
};

/// Letters past this many are left out, as runs past the layout's own limit are.
const MAX_LETTERS: usize = 4000;

/// Lay out a text box in its direction. `rect` is the layout rect of `text_box_layout`, so
/// turned text is laid out like horizontal text and turned when it is painted.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub(crate) fn layout_directed(
    ctx: &Context,
    rect: Rect,
    scale: f32,
    runs: &[ResolvedTextRun],
    paragraphs: &[Paragraph],
    align: Align,
    valign: VAlign,
    autofit: Autofit,
    wrap: bool,
    (columns, column_gap): (u8, f32),
    direction: TextDirection,
) -> LaidText {
    if direction == TextDirection::Stacked {
        layout_stacked_text(
            ctx, rect, scale, runs, paragraphs, align, valign, autofit, wrap,
        )
    } else {
        layout_text_with_columns(
            ctx, rect, scale, runs, paragraphs, align, valign, autofit, wrap, columns, column_gap,
        )
    }
}

/// Lay out `runs` as stacked text inside `rect`. Without `wrap` every paragraph is one column
/// however high it gets. Bullets, indents and tab stops do not apply.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn layout_stacked_text(
    ctx: &Context,
    rect: Rect,
    scale: f32,
    runs: &[ResolvedTextRun],
    paragraphs: &[Paragraph],
    align: Align,
    valign: VAlign,
    autofit: Autofit,
    wrap: bool,
) -> LaidText {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let rect = if rect.is_finite() && rect.is_positive() {
        rect
    } else {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0))
    };
    let source = split_letters(runs);
    let at = |shrink: f32| {
        place(
            ctx,
            rect,
            scale,
            &source,
            paragraphs,
            (align, valign),
            wrap,
            shrink,
        )
    };
    let full = at(1.0);
    if autofit != Autofit::Shrink || full.fits(rect) {
        return full;
    }
    let mut best = at(AUTOFIT_MIN_SCALE);
    if !best.fits(rect) {
        return best;
    }
    // Largest scale that fits.
    let (mut low, mut high) = (AUTOFIT_MIN_SCALE, 1.0f32);
    for _ in 0..10 {
        let mid = (low + high) * 0.5;
        let candidate = at(mid);
        if candidate.fits(rect) {
            low = mid;
            best = candidate;
        } else {
            high = mid;
        }
    }
    best
}

/// One paragraph of the text, with a line break after each letter.
#[derive(Default)]
struct StackedParagraph {
    runs: Vec<ResolvedTextRun>,
    letters: Vec<Letter>,
}

/// What a letter keeps from the run it is in.
struct Letter {
    /// The run's own text in this paragraph, for the link's name.
    text: std::sync::Arc<str>,
    /// Space after the letter, in slide pixels.
    spacing: f32,
}

fn split_letters(runs: &[ResolvedTextRun]) -> Vec<StackedParagraph> {
    let mut out = vec![StackedParagraph::default()];
    let mut left = MAX_LETTERS;
    for run in runs {
        for (index, piece) in run.text.split('\n').enumerate() {
            if index > 0 {
                out.push(StackedParagraph::default());
            }
            let Some(paragraph) = out.last_mut() else {
                continue;
            };
            if piece.is_empty() || left == 0 {
                continue;
            }
            let name: std::sync::Arc<str> = piece.into();
            let bounds = grapheme_boundaries(piece);
            let mut text = String::with_capacity(piece.len().saturating_mul(2));
            // The run before ended without a line break after its last letter.
            if !paragraph.letters.is_empty() {
                text.push('\n');
            }
            let mut first = true;
            for (start, end) in bounds.iter().zip(bounds.iter().skip(1)) {
                let Some(letter) = piece.get(*start..*end).filter(|l| !l.is_empty()) else {
                    continue;
                };
                if left == 0 {
                    break;
                }
                left -= 1;
                if !first {
                    text.push('\n');
                }
                first = false;
                text.push_str(letter);
                paragraph.letters.push(Letter {
                    text: name.clone(),
                    spacing: clamp_letter_spacing(run.letter_spacing),
                });
            }
            paragraph.runs.push(ResolvedTextRun {
                text,
                // It would push the letter off the middle of its column.
                letter_spacing: 0.0,
                ..run.clone()
            });
        }
    }
    // An empty paragraph is an empty column as wide as the text before it.
    let mut last = runs.first().cloned();
    for paragraph in &mut out {
        if let Some(run) = paragraph.runs.last() {
            last = Some(run.clone());
        } else if let Some(run) = &last {
            paragraph.runs.push(ResolvedTextRun {
                text: " ".to_owned(),
                letter_spacing: 0.0,
                underline: false,
                strikethrough: false,
                highlight: None,
                link: None,
                ..run.clone()
            });
        }
    }
    out
}

/// A run of letters in one column.
#[derive(Default)]
struct Column {
    /// Its left edge from the left edge of the first column.
    x: f32,
    width: f32,
    height: f32,
    letters: Vec<LaidParagraph>,
    links: Vec<LaidLink>,
}

#[allow(clippy::too_many_arguments)]
fn place(
    ctx: &Context,
    rect: Rect,
    scale: f32,
    source: &[StackedParagraph],
    paragraphs: &[Paragraph],
    (align, valign): (Align, VAlign),
    wrap: bool,
    shrink: f32,
) -> LaidText {
    let unit = scale * shrink;
    let space = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 200.0) * unit
        } else {
            0.0
        }
    };
    let mut columns: Vec<Column> = Vec::new();
    let mut x = 0.0f32;
    let mut group_base = 0usize;
    for (index, paragraph) in source.iter().enumerate() {
        let style = paragraphs.get(index).cloned().unwrap_or_default();
        let letter_style = Paragraph {
            direction: ParagraphDirection::Ltr,
            line_spacing: style.line_spacing,
            line_height: style.line_height,
            ..Paragraph::default()
        };
        // Every letter is a line of its own here; the lines are moved into columns below.
        let laid = layout_text_with_wrap(
            ctx,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 1000.0)),
            unit,
            &paragraph.runs,
            &vec![letter_style; paragraph.letters.len().max(1)],
            Align::Left,
            VAlign::Top,
            Autofit::None,
            false,
        );
        x += space(style.space_before);
        let mut links = laid.links.into_iter().peekable();
        let mut max_group = None;
        let mut column = Column {
            x,
            ..Column::default()
        };
        let mut line_top = 0.0f32;
        for (n, mut letter) in laid.paragraphs.into_iter().enumerate() {
            let size = letter.galley.size();
            let kept = paragraph.letters.get(n);
            if wrap && !column.letters.is_empty() && column.height + size.y > rect.height() + 0.5 {
                x += column.width;
                columns.push(std::mem::replace(
                    &mut column,
                    Column {
                        x,
                        ..Column::default()
                    },
                ));
            }
            let down = vec2(0.0, column.height - line_top);
            let line_bottom = line_top + letter.height;
            while let Some(mut link) = links.next_if(|link| link.rect.center().y < line_bottom) {
                link.rect = link.rect.translate(down);
                if let Some(kept) = kept {
                    link.text = kept.text.to_string();
                }
                max_group = max_group.max(Some(link.group));
                link.group = link.group.saturating_add(group_base);
                column.links.push(link);
            }
            letter.pos += down;
            // Columns are as far apart as lines are.
            column.width = column.width.max(size.x).max(size.y);
            let gap = kept.map_or(0.0, |letter| letter.spacing * unit);
            column.height = (column.height + size.y + gap).max(0.0);
            line_top = line_bottom;
            column.letters.push(letter);
        }
        x += column.width + space(style.space_after);
        columns.push(column);
        if let Some(group) = max_group {
            group_base = group_base.saturating_add(group).saturating_add(1);
        }
    }

    let height = columns.iter().map(|c| c.height).fold(0.0, f32::max);
    let left = match valign {
        VAlign::Top => 0.0,
        VAlign::Middle => (rect.width() - x) * 0.5,
        VAlign::Bottom => (rect.width() - x).max(0.0),
    };
    let mut out = LaidText {
        paragraphs: Vec::new(),
        links: Vec::new(),
        height,
        width: x,
        shrink,
    };
    for column in columns {
        let top = match align {
            Align::Left | Align::Justify => 0.0,
            Align::Center => (rect.height() - column.height) * 0.5,
            Align::Right => (rect.height() - column.height).max(0.0),
        };
        let offset = rect.min.to_vec2() + vec2(left + column.x, top);
        // Each letter in the middle of its column.
        let middle = |width: f32| -> Vec2 { offset + vec2((column.width - width) * 0.5, 0.0) };
        for mut link in column.links {
            link.rect = link.rect.translate(middle(link.rect.width()));
            out.links.push(link);
        }
        for mut letter in column.letters {
            letter.pos += middle(letter.galley.size().x);
            out.paragraphs.push(letter);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    fn run(text: &str) -> ResolvedTextRun {
        let style = coursecraft_course::TextStyle {
            size: 20.0,
            ..Default::default()
        };
        let mut runs = crate::resolve_text_runs(
            text,
            &style,
            &[],
            None,
            Color32::BLACK,
            Color32::BLACK,
            None,
        );
        runs.remove(0)
    }

    fn lay(runs: &[ResolvedTextRun], rect: Rect, align: Align, autofit: Autofit) -> LaidText {
        let ctx = Context::default();
        let mut laid = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            laid = Some(layout_stacked_text(
                ui.ctx(),
                rect,
                1.0,
                runs,
                &[],
                align,
                VAlign::Top,
                autofit,
                true,
            ));
        });
        laid.expect("laid out")
    }

    fn texts(laid: &LaidText) -> Vec<String> {
        laid.paragraphs
            .iter()
            .map(|letter| letter.galley.text().to_owned())
            .collect()
    }

    #[test]
    fn letters_go_down_and_paragraphs_go_right() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 300.0));
        let laid = lay(&[run("ab\nc")], rect, Align::Left, Autofit::None);
        assert_eq!(texts(&laid), ["a", "b", "c"]);
        let at: Vec<_> = laid.paragraphs.iter().map(|letter| letter.pos).collect();
        assert!((at[0].y - 20.0).abs() < 0.01 && at[1].y > at[0].y + 15.0);
        assert!((at[2].y - at[0].y).abs() < 0.01 && at[2].x > at[0].x + 10.0);
        let centre = |i: usize| at[i].x + laid.paragraphs[i].galley.size().x * 0.5;
        assert!((centre(0) - centre(1)).abs() < 0.01);
    }

    #[test]
    fn a_column_higher_than_the_box_goes_on_in_the_next() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 60.0));
        let laid = lay(&[run("abcd")], rect, Align::Left, Autofit::None);
        assert!(laid.height <= 60.5, "{}", laid.height);
        assert!(laid.paragraphs[3].pos.x > laid.paragraphs[0].pos.x + 10.0);
    }

    #[test]
    fn right_ends_at_the_bottom_and_shrink_fits() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        let laid = lay(&[run("ab")], rect, Align::Right, Autofit::None);
        let last = &laid.paragraphs[1];
        assert!((last.pos.y + last.galley.size().y - 100.0).abs() < 0.5);

        let small = Rect::from_min_size(pos2(0.0, 0.0), vec2(30.0, 60.0));
        let laid = lay(&[run("abcd")], small, Align::Left, Autofit::Shrink);
        assert!(laid.shrink < 1.0 && laid.fits(small));
    }

    #[test]
    fn a_link_covers_its_letters_and_keeps_its_text() {
        let mut linked = run("bc");
        linked.link = Some(coursecraft_course::Link::Url {
            url: "https://example.com".to_owned(),
        });
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 300.0));
        let laid = lay(&[run("a"), linked], rect, Align::Left, Autofit::None);
        assert_eq!(texts(&laid), ["a", "b", "c"]);
        assert_eq!(laid.links.len(), 2);
        assert_eq!(laid.links[0].group, laid.links[1].group);
        for (link, letter) in laid.links.iter().zip(&laid.paragraphs[1..]) {
            assert_eq!(link.text, "bc");
            assert!((link.rect.min.y - letter.pos.y).abs() < 1.0);
        }
    }
}
