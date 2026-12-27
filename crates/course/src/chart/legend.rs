//! Whether a legend has room for all its names.

use crate::{
    CHART_LEGEND_COLUMNS, CHART_LEGEND_SHARE, CHART_LEGEND_SIZES, CHART_MAX_CATEGORIES,
    CHART_MAX_SERIES, ChartLegendPosition, ObjectKind,
};

/// Whether a chart of this size may have no room for its whole legend, even with the
/// smallest text. Letters are taken to be half as wide as they are high, so this is an
/// estimate for the validator, with the sizes of the drawing; drawing measures the words.
#[must_use]
pub fn chart_legend_may_overflow(kind: &ObjectKind, width: f32, height: f32) -> bool {
    let ObjectKind::Chart {
        chart_kind,
        title,
        categories,
        series,
        legend,
        text_size,
        ..
    } = kind
    else {
        return false;
    };
    // Smaller charts are drawn without a legend.
    if *legend == ChartLegendPosition::None
        || !width.is_finite()
        || !height.is_finite()
        || width < 180.0
        || height < 130.0
    {
        return false;
    }
    let names: Vec<&str> = if chart_kind.is_pie_like() {
        categories
            .iter()
            .take(CHART_MAX_CATEGORIES)
            .map(String::as_str)
            .collect()
    } else {
        series
            .iter()
            .take(CHART_MAX_SERIES)
            .map(|series| series.name.as_str())
            .collect()
    };
    let base = match text_size {
        Some(size) if size.is_finite() && *size > 0.0 => size.clamp(1.0, 72.0),
        _ => (height.min(width * 0.65) * 0.047).clamp(8.5, 19.0),
    };
    let pad = (base * 1.2).clamp(8.0, 22.0) * 2.0;
    let width = width - pad;
    let mut height = height - pad;
    if title
        .as_deref()
        .is_some_and(|title| !title.trim().is_empty())
    {
        height -= base * 2.3;
    }
    let usual = (base * 0.9).clamp(7.0, 30.0);
    let size = (usual * CHART_LEGEND_SIZES.last().copied().unwrap_or(1.0)).max(7.0);
    let gap = (size * 0.42).clamp(3.0, 8.0);
    let row = size * 1.2 + gap;
    let key = (size * 1.45).max(13.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = |count: f32| count.floor().clamp(1.0, 1000.0) as usize;

    if matches!(
        legend,
        ChartLegendPosition::Left | ChartLegendPosition::Right
    ) {
        // A column keeps room for its key and about six letters.
        let column = key + size * 3.0 + size;
        let columns = whole((width * CHART_LEGEND_SHARE + size) / column).min(CHART_LEGEND_COLUMNS);
        return names.len() > whole((height + gap) / row).saturating_mul(columns);
    }
    let between = (size * 1.25).clamp(8.0, 22.0);
    let (mut rows, mut used) = (1_usize, 0.0_f32);
    for name in names {
        #[allow(clippy::cast_precision_loss)]
        let letters = name.chars().count() as f32;
        let entry = key + (size * letters * 0.5).min(width * 0.45);
        if used > 0.0 && used + between + entry > width {
            rows = rows.saturating_add(1);
            used = entry;
        } else {
            used += entry + if used > 0.0 { between } else { 0.0 };
        }
    }
    rows > whole((height * 0.28 + gap) / row)
}
