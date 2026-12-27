//! Cells copied from a spreadsheet, read as chart data.

use crate::{
    CHART_MAX_AXIS_BOUND, CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES, CHART_MAX_SERIES,
    ChartSeries,
};

/// One series read from pasted cells. It has no colour: who takes the data keeps
/// those of the chart or picks new ones.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartDataSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

/// Chart data read from pasted cells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartData {
    pub categories: Vec<String>,
    pub series: Vec<ChartDataSeries>,
    /// Cells that hold text where a number belongs. They became gaps.
    pub not_numbers: usize,
    /// Whether rows or columns past the chart limits were left out.
    pub truncated: bool,
}

/// Copied text that is one column of numbers, with or without a name on top. Its
/// commas belong to the numbers: `12,5` over `13,7` is no table of two columns. The
/// lines that hold digits decide: most of them must read as one number each, so a
/// stray `n/a` or a name with a comma changes nothing. In a language with a decimal
/// point, commas belong to the numbers only when all of them part thousands.
fn single_column(text: &str, decimal_comma: bool) -> Option<Vec<Vec<String>>> {
    if text.contains('\t') {
        return None;
    }
    let number = |text: &str| parse_chart_number(text, decimal_comma).is_some();
    // One row for the name, and one more to notice that the paste is too long.
    let lines: Vec<&str> = text
        .lines()
        .map(unquoted)
        .filter(|line| !line.is_empty())
        .take(CHART_MAX_CATEGORIES.saturating_add(2))
        .collect();
    let separates = |line: &&str| {
        line.contains(',')
            && !parts_thousands(line)
            && (number(line)
                || line
                    .split(',')
                    .all(|cell| cell.trim().is_empty() || number(cell)))
    };
    if !decimal_comma && lines.iter().any(separates) {
        return None;
    }
    // A first line that is no number is the name; it has no say.
    let named = lines.len() > 1 && lines.first().is_some_and(|line| !number(line));
    let (mut numbers, mut others) = (0usize, 0usize);
    for line in lines.iter().skip(usize::from(named)) {
        if number(line) {
            numbers = numbers.saturating_add(1);
        } else if line.contains(|c: char| c.is_ascii_digit()) {
            others = others.saturating_add(1);
        }
    }
    (numbers > others).then(|| lines.iter().map(|line| vec![(*line).to_owned()]).collect())
}

/// A copied line without the quotes around it, when it is one quoted cell.
fn unquoted(line: &str) -> &str {
    let line = line.trim();
    line.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .filter(|inner| !inner.contains('"'))
        .map_or(line, str::trim)
}

/// Whether the commas of a number part its thousands, as in `$1,234.50`.
fn parts_thousands(number: &str) -> bool {
    let whole: String = number
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',')
        .collect();
    is_grouped(&whole, ',') && parse_chart_number(number, false).is_some()
}

/// Split copied text into cells. Spreadsheets copy tab-separated rows; without a
/// tab, semicolons or commas separate. Quoted cells may hold separators and lines.
fn split_cells(text: &str, decimal_comma: bool) -> (Vec<Vec<String>>, bool) {
    if let Some(column) = single_column(text, decimal_comma) {
        return (column, false);
    }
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
    let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.truncate(text.floor_char_boundary(CHART_MAX_LABEL_BYTES));
    text
}

/// Whether `text` is digits in groups of three parted by `mark`: `1.234.567`. The
/// first group has one to three digits and does not start with 0, so neither a
/// date (`01.02.2025`) nor a small decimal (`0.125`) passes.
fn is_grouped(text: &str, mark: char) -> bool {
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let mut parts = text.split(mark);
    let first = parts.next().unwrap_or_default();
    let mut rest = parts.peekable();
    (1..=3).contains(&first.len())
        && !first.starts_with('0')
        && digits(first)
        && rest.peek().is_some()
        && rest.all(|part| part.len() == 3 && digits(part))
}

/// Read a number as a spreadsheet shows it: `1,234.5`, `1.234,5`, `(12)`, `€ 9`,
/// `12%`, `1.5e3`. `decimal_comma` settles a single separator before three digits,
/// such as `1,234`. `None` when it is not a finite number.
#[must_use]
pub fn parse_chart_number(text: &str, decimal_comma: bool) -> Option<f64> {
    let kept: String = text
        .chars()
        .filter(|c| !matches!(c, '%' | '$' | '€' | '£' | '¥'))
        .map(|c| match c {
            '\u{2212}' => '-',
            '\'' | '\u{2019}' => ' ',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect();
    let mut kept = kept.trim();
    let mut negative = false;
    if let Some(inner) = kept.strip_prefix('(').and_then(|k| k.strip_suffix(')')) {
        negative = true;
        kept = inner.trim();
    }
    if let Some(rest) = kept.strip_prefix('-') {
        negative = true;
        kept = rest.trim_start();
    } else if let Some(rest) = kept.strip_prefix('+') {
        kept = rest.trim_start();
    }
    let (mantissa, exponent) = match kept.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (kept, None),
    };
    let power = match exponent {
        Some(exponent) => exponent.parse::<i32>().ok()?,
        None => 0,
    };
    if !mantissa
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' '))
    {
        return None;
    }
    let dots = mantissa.matches('.').count();
    let commas = mantissa.matches(',').count();
    // The decimal separator, if any: with both kinds, the one further right.
    let decimal = match (mantissa.rfind('.'), mantissa.rfind(',')) {
        (Some(dot), Some(comma)) => Some(if dot > comma { '.' } else { ',' }),
        (None, None) => None,
        (dot, _) => {
            let mark = if dot.is_some() { '.' } else { ',' };
            let own = mark == if decimal_comma { ',' } else { '.' };
            let once = dots.saturating_add(commas) == 1;
            (once && (own || exponent.is_some() || !is_grouped(mantissa, mark))).then_some(mark)
        }
    };
    let (whole, fraction) = decimal
        .and_then(|mark| mantissa.rsplit_once(mark))
        .unwrap_or((mantissa, ""));
    // What is left in the whole part can only part thousands.
    let whole = match whole.chars().find(|c| !c.is_ascii_digit()) {
        Some(mark) if is_grouped(whole, mark) => whole.replace(mark, ""),
        Some(_) => return None,
        None => whole.to_owned(),
    };
    if (whole.is_empty() && fraction.is_empty()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = format!("{whole}.{fraction}e{power}")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())?;
    let value = if negative { -value } else { value };
    Some(value.clamp(-CHART_MAX_AXIS_BOUND, CHART_MAX_AXIS_BOUND))
}

/// Whether a cell holds a year as people write it, `1900` to `2100`.
fn is_year(cell: &str) -> bool {
    let cell = cell.trim();
    cell.len() == 4
        && cell
            .parse::<u16>()
            .is_ok_and(|year| (1900..=2100).contains(&year))
}

/// Whether cells are a run of years: two or more, each later than the one before, or
/// each earlier. Other numbers of that size are values.
fn are_years<'a>(cells: impl Iterator<Item = &'a String>) -> bool {
    let cells: Vec<&str> = cells.map(|cell| cell.trim()).collect();
    // All have four digits, so their order as text is their order as numbers.
    cells.len() > 1
        && cells.iter().all(|cell| is_year(cell))
        && (cells.windows(2).all(|pair| pair.first() < pair.last())
            || cells.windows(2).all(|pair| pair.first() > pair.last()))
}

/// Read copied cells as chart data. The first row names the series and the first
/// column names the categories, when they hold words or years rather than numbers.
/// `None` when there is no number at all.
#[must_use]
pub fn parse_chart_cells(text: &str, decimal_comma: bool) -> Option<ChartData> {
    let (rows, mut truncated) = split_cells(text, decimal_comma);
    let number = |cell: &str| parse_chart_number(cell, decimal_comma);
    let width = rows.iter().map(Vec::len).max()?;
    // The rows below the first; the first one when there is no other.
    let below = || {
        rows.iter()
            .skip(1)
            .chain(rows.first().filter(|_| rows.len() == 1))
            .filter_map(|row| row.first())
    };
    // The first cell of the first row may be a year too, or a word over the years.
    let side = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| row.first().map(|cell| (index, cell)))
        .filter(|(index, cell)| *index > 0 || number(cell).is_some())
        .map(|(_, cell)| cell);
    // A single column holds numbers only, so it names nothing. Years down the side
    // are names although they are numbers.
    let names_column = width > 1
        && (below().any(|cell| !cell.trim().is_empty() && number(cell).is_none())
            || are_years(side));
    // Years over the columns are names too: numbers beside an empty corner.
    let corner_empty = rows
        .first()
        .and_then(|row| row.first())
        .is_some_and(|cell| cell.trim().is_empty());
    let first_value = usize::from(names_column || (width > 1 && corner_empty));
    // Years beside a filled corner are names, unless the rows below hold nothing but
    // years as well. Other numbers there are data: `North, 1, 2` may well be the first
    // row of a table without names on top.
    let year_names = rows.first().is_some_and(|row| {
        row.len() > 1
            && row.first().is_some_and(|cell| number(cell).is_none())
            && are_years(row.iter().skip(1))
    }) && rows
        .iter()
        .skip(1)
        .flat_map(|row| row.iter().skip(1))
        .any(|cell| !cell.trim().is_empty() && !is_year(cell));
    let names_row = rows.len() > 1
        && (corner_empty
            || year_names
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
            ChartDataSeries {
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
pub fn chart_data_to_tsv(
    categories: &[String],
    series: &[ChartSeries],
    decimal_comma: bool,
) -> String {
    let cell = |text: &str| label(text);
    let mut out = String::new();
    for item in series {
        out.push('\t');
        out.push_str(&cell(&item.name));
    }
    for (index, category) in categories.iter().enumerate() {
        out.push('\n');
        out.push_str(&cell(category));
        for item in series {
            out.push('\t');
            if let Some(value) = item.values.get(index).copied().flatten()
                && value.is_finite()
            {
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
