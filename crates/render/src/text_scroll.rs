//! Scrolling text boxes (see "Scrolling text" in `docs/spec/triggers.md`).
//!
//! The runtime keeps how far a box is scrolled; how tall its text is depends on the fonts, so it
//! is measured here, once for the painter, the pointer, the keyboard and the link regions.

use coursecraft_course::{Autofit, Object, ScrollBar, VAlign, clamp_panel_offset};
use coursecraft_logic::Player;
use egui::{Context, Rect, pos2, vec2};

use crate::compose::{DrawItem, Hit, Visual, scroll_panel_thumb};
use crate::text_layout::{LaidLink, box_links, text_box_layout};

/// Room kept free for the scrollbar at the right of text that scrolls, in slide pixels.
const GUTTER: f32 = 14.0;

/// Space below the last line, in slide pixels: a line laid out at another size may be a little
/// taller than it was measured.
const SLACK: f32 = 2.0;

/// The scrolling of one text box, as the composer and the measurement fill it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextScroll {
    /// How far the text is scrolled, in slide pixels, as the runtime keeps it.
    pub offset: f32,
    /// Whether this item draws the scrollbar.
    pub bar: bool,
    /// The height of the whole text; `None` before it is measured.
    pub content_height: Option<f32>,
}

impl Default for TextScroll {
    fn default() -> Self {
        Self {
            offset: 0.0,
            bar: true,
            content_height: None,
        }
    }
}

/// Text that is taller than its box, measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrolledText {
    pub content_height: f32,
    pub offset: f32,
    /// The scrollbar thumb in slide coordinates.
    pub thumb: Option<Rect>,
}

impl ScrolledText {
    /// The rect the text is laid out in, for a box drawn at `frame` with `scale` screen points
    /// for each slide pixel.
    #[must_use]
    pub fn content_rect(&self, frame: Rect, scale: f32) -> Rect {
        Rect::from_min_size(
            pos2(frame.min.x, frame.min.y - self.offset * scale),
            vec2(
                text_width(frame.width(), scale),
                self.content_height * scale,
            ),
        )
    }
}

fn text_width(width: f32, scale: f32) -> f32 {
    width - (GUTTER * scale).min(width * 0.25)
}

/// Measure the text of `item`, when it is a scrolling text box, and remember the height.
pub(crate) fn measure(ctx: &Context, item: &mut DrawItem) {
    let height = content_height(ctx, item);
    if let Visual::Text {
        scroll: Some(scroll),
        ..
    } = &mut item.visual
    {
        scroll.content_height = height;
    }
}

/// The height of the whole text of a scrolling box, insets included; 0 when it fits.
fn content_height(ctx: &Context, item: &DrawItem) -> Option<f32> {
    let Visual::Text {
        runs,
        paragraphs,
        align,
        autofit,
        insets,
        direction,
        scroll: Some(scroll),
        ..
    } = &item.visual
    else {
        return None;
    };
    if scroll.content_height.is_some() {
        return scroll.content_height;
    }
    let frame = item.rect;
    if !frame.is_positive() || !frame.is_finite() {
        return Some(0.0);
    }
    let height = |width: f32| {
        // Tall enough that the insets are never cut, as they are in a small box.
        let area = Rect::from_min_size(
            frame.min,
            vec2(width, coursecraft_course::MAX_TEXT_SCROLL_HEIGHT),
        );
        let (text_rect, layout_rect, _) = text_box_layout(area, 1.0, *insets, *direction)?;
        let laid = crate::stacked_text::layout_directed(
            ctx,
            layout_rect,
            1.0,
            runs,
            paragraphs,
            *align,
            VAlign::Top,
            *autofit,
            true,
            (1, 0.0),
            *direction,
        );
        Some(laid.height + area.height() - text_rect.height())
    };
    if height(frame.width())? <= frame.height() + 0.5 {
        return Some(0.0);
    }
    let whole = height(text_width(frame.width(), 1.0))? + SLACK;
    Some(whole.min(coursecraft_course::MAX_TEXT_SCROLL_HEIGHT))
}

/// How the text of `item` scrolls, when it is taller than its box.
#[must_use]
pub fn scrolled(ctx: &Context, item: &DrawItem) -> Option<ScrolledText> {
    let height = content_height(ctx, item)?;
    scrolled_by(item, height)
}

/// [`scrolled`] for an item that is measured already.
#[must_use]
pub fn scrolled_measured(item: &DrawItem) -> Option<ScrolledText> {
    let Visual::Text {
        scroll: Some(scroll),
        ..
    } = &item.visual
    else {
        return None;
    };
    scrolled_by(item, scroll.content_height?)
}

fn scrolled_by(item: &DrawItem, height: f32) -> Option<ScrolledText> {
    let Visual::Text {
        scroll: Some(scroll),
        ..
    } = &item.visual
    else {
        return None;
    };
    let frame = item.rect;
    if !height.is_finite() || height <= frame.height() + 0.5 {
        return None;
    }
    let offset = clamp_panel_offset(height, frame.height(), scroll.offset);
    let thumb = if scroll.bar {
        scroll_panel_thumb(frame, height, offset, ScrollBar::Visible)
    } else {
        None
    };
    Some(ScrolledText {
        content_height: height,
        offset,
        thumb,
    })
}

/// Show the text of every scrolling box whole: smaller, as with shrink-to-fit.
pub(crate) fn fit_whole_text(items: &mut [DrawItem]) {
    for item in items {
        if let Visual::Text {
            scroll, autofit, ..
        } = &mut item.visual
            && scroll.take().is_some()
        {
            *autofit = Autofit::Shrink;
        }
    }
}

/// The link regions of a scrolled text at `offset`, not cut at the box.
pub(crate) fn links(ctx: &Context, item: &DrawItem, text: &ScrolledText) -> Vec<LaidLink> {
    let Visual::Text {
        runs,
        paragraphs,
        align,
        autofit,
        insets,
        direction,
        ..
    } = &item.visual
    else {
        return Vec::new();
    };
    box_links(
        ctx,
        text.content_rect(item.rect, 1.0),
        runs,
        paragraphs,
        (*align, VAlign::Top, *autofit),
        (true, *insets, *direction, 1, 0.0),
    )
}

/// The link regions of a scrolled text that show in its box.
pub(crate) fn links_in_sight(ctx: &Context, item: &DrawItem, text: &ScrolledText) -> Vec<LaidLink> {
    let mut links = links(ctx, item, text);
    links.retain_mut(|link| {
        link.rect = link.rect.intersect(item.rect);
        link.rect.is_positive()
    });
    links
}

/// The scrolling text box `object` as it is on screen now, measured.
fn live(ctx: &Context, player: &Player<'_>, object: &str) -> Option<(DrawItem, ScrolledText)> {
    let item = crate::compose::compose(player).into_iter().find(|item| {
        !item.is_state_extra
            && matches!(&item.hit, Hit::Object(id) | Hit::DragItem(id) if id == object)
            && matches!(
                item.visual,
                Visual::Text {
                    scroll: Some(_),
                    ..
                }
            )
    })?;
    let text = scrolled(ctx, &item)?;
    Some((item, text))
}

/// The height of the whole text and of the box of a scrolling text; `None` when it all fits.
pub(crate) fn extent(ctx: &Context, player: &Player<'_>, object: &Object) -> Option<(f32, f32)> {
    let (item, text) = live(ctx, player, &object.id)?;
    Some((text.content_height, item.rect.height()))
}

/// Where a scrolling text must be scrolled to so that its link `index` shows; `None` when it
/// shows already.
pub(crate) fn offset_for_link(
    ctx: &Context,
    player: &Player<'_>,
    object: &str,
    index: usize,
) -> Option<f32> {
    let (item, text) = live(ctx, player, object)?;
    let link = links(ctx, &item, &text)
        .into_iter()
        .filter(|link| link.group == index)
        .map(|link| link.rect)
        .reduce(|all, rect| all.union(rect))?;
    let offset = if link.min.y < item.rect.min.y {
        text.offset - (item.rect.min.y - link.min.y)
    } else if link.max.y > item.rect.max.y {
        text.offset + (link.max.y - item.rect.max.y)
    } else {
        return None;
    };
    Some(clamp_panel_offset(
        text.content_height,
        item.rect.height(),
        offset,
    ))
}

#[cfg(test)]
#[path = "text_scroll_tests.rs"]
mod tests;
