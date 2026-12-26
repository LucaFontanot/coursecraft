//! Cells copied from a spreadsheet, read as chart data.

use super::{
    CHART_MAX_CATEGORIES, CHART_MAX_LABEL_CHARS, CHART_MAX_SERIES, CHART_MAX_VALUE, Chart,
    ChartSeries,
};

/// Chart data read from pasted cells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartData {
    pub categories: Vec<String>,
    pub series: Vec<ChartSeries>,
    /// Cells that hold text where a number belongs. They became gaps.
    pub not_numbers: usize,
    /// Whether rows or columns past the chart limits were left out.
    pub truncated: bool,
}

/// Split copied text into cells. Spreadsheets copy tab-separated rows; without a
/// tab, semicolons or commas separate. Quoted cells may hold separators and lines.
fn split_cells(text: &str) -> (Vec<Vec<String>>, bool) {
    let separator = if text.contains('\t') {
        '\t'
    } else if text.contains(';') {
        ';'
    } else {
        ','
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut truncated = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        // One row for the names besides the categories.
        if rows.len() > CHART_MAX_CATEGORIES {
            truncated = !c.is_whitespace() || chars.any(|c| !c.is_whitespace());
            break;
        }
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c if c == separator => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    (rows, truncated)
}

fn label(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(CHART_MAX_LABEL_CHARS)
        .collect()
}

/// Read a number as a spreadsheet shows it: `1,234.5`, `1.234,5`, `(12)`, `€ 9`,
/// `12%`. `decimal_comma` settles a single separator before three digits, such as
/// `1,234`. `None` when it is not a finite number.
#[must_use]
pub fn parse_chart_number(text: &str, decimal_comma: bool) -> Option<f64> {
    let text = text.trim();
    // Plain and scientific notation first: `1e3`, `-0.5`.
    if !text.contains(',')
        && !(decimal_comma && text.contains('.'))
        && let Ok(value) = text.parse::<f64>()
    {
        return value
            .is_finite()
            .then(|| value.clamp(-CHART_MAX_VALUE, CHART_MAX_VALUE));
    }
    let negative = text.starts_with('(') && text.ends_with(')');
    let kept: String = text
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '(' | ')' | '%' | '\'' | '\u{2019}' | '$' | '€' | '£' | '¥'
                )
        })
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    let dots = kept.matches('.').count();
    let commas = kept.matches(',').count();
    // With both, the one further right is the decimal separator.
    let decimal = match (kept.rfind('.'), kept.rfind(',')) {
        (Some(dot), Some(comma)) => Some(if dot > comma { '.' } else { ',' }),
        (Some(at), None) | (None, Some(at)) => {
            let mark = if dots > 0 { '.' } else { ',' };
            let thousands =
                kept.len().saturating_sub(at) == 4 && mark != if decimal_comma { ',' } else { '.' };
            (dots.saturating_add(commas) == 1 && !thousands).then_some(mark)
        }
        (None, None) => None,
    };
    let mut plain = String::with_capacity(kept.len());
    for c in kept.chars() {
        match c {
            '.' | ',' if Some(c) == decimal => plain.push('.'),
            '.' | ',' => {}
            c => plain.push(c),
        }
    }
    let value = plain.parse::<f64>().ok().filter(|v| v.is_finite())?;
    let value = if negative { -value.abs() } else { value };
    Some(value.clamp(-CHART_MAX_VALUE, CHART_MAX_VALUE))
}

/// Read copied cells as chart data. The first row names the series and the first
/// column names the categories, when they hold words rather than numbers. `None`
/// when there is no number at all.
#[must_use]
pub fn parse_chart_cells(text: &str, decimal_comma: bool) -> Option<ChartData> {
    let (rows, mut truncated) = split_cells(text);
    let number = |cell: &str| parse_chart_number(cell, decimal_comma);
    let width = rows.iter().map(Vec::len).max()?;
    // A single column holds numbers only, so it names nothing.
    let names_column = width > 1
        && rows
            .iter()
            .skip(1)
            .chain(rows.first().filter(|_| rows.len() == 1))
            .any(|row| {
                row.first()
                    .is_some_and(|cell| !cell.trim().is_empty() && number(cell).is_none())
            });
    // Years over the columns are names too: numbers beside an empty corner.
    let corner_empty = rows
        .first()
        .and_then(|row| row.first())
        .is_some_and(|cell| cell.trim().is_empty());
    let first_value = usize::from(names_column || (width > 1 && corner_empty));
    let names_row = rows.len() > 1
        && (corner_empty
            || rows.first().is_some_and(|row| {
                row.iter()
                    .skip(first_value)
                    .any(|cell| !cell.trim().is_empty() && number(cell).is_none())
            }));
    let body = rows.get(usize::from(names_row)..).unwrap_or_default();
    if body.len() > CHART_MAX_CATEGORIES {
        truncated = true;
    }
    let body = body.get(..CHART_MAX_CATEGORIES).unwrap_or(body);
    let mut columns = width.saturating_sub(first_value);
    if columns > CHART_MAX_SERIES {
        columns = CHART_MAX_SERIES;
        truncated = true;
    }
    let mut not_numbers = 0usize;
    let mut found = false;
    let categories = body
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if first_value == 1 {
                label(row.first().map_or("", String::as_str))
            } else {
                index.saturating_add(1).to_string()
            }
        })
        .collect();
    let series = (0..columns)
        .map(|column| {
            let at = column.saturating_add(first_value);
            let values = body
                .iter()
                .map(|row| {
                    let cell = row.get(at).map_or("", |cell| cell.trim());
                    let value = number(cell);
                    if value.is_none() && !cell.is_empty() {
                        not_numbers = not_numbers.saturating_add(1);
                    }
                    found |= value.is_some();
                    value
                })
                .collect();
            ChartSeries {
                name: if names_row {
                    label(
                        rows.first()
                            .and_then(|row| row.get(at))
                            .map_or("", String::as_str),
                    )
                } else {
                    String::new()
                },
                values,
                color: None,
            }
        })
        .collect();
    found.then_some(ChartData {
        categories,
        series,
        not_numbers,
        truncated,
    })
}

/// A chart's data as tab-separated cells, to paste into a spreadsheet.
#[must_use]
pub fn chart_data_to_tsv(chart: &Chart, decimal_comma: bool) -> String {
    let cell = |text: &str| label(text);
    let mut out = String::new();
    for series in &chart.series {
        out.push('\t');
        out.push_str(&cell(&series.name));
    }
    for (index, category) in chart.categories.iter().enumerate() {
        out.push('\n');
        out.push_str(&cell(category));
        for series in 0..chart.series.len() {
            out.push('\t');
            if let Some(value) = chart.value(series, index) {
                let text = value.to_string();
                out.push_str(&if decimal_comma {
                    text.replace('.', ",")
                } else {
                    text
                });
            }
        }
    }
    out
}
