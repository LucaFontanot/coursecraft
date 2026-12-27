//! Cells copied from a spreadsheet, read as chart data. The one reader of the data window
//! and of `chart.paste`.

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
    /// Cells that hold something else where a number belongs, `n/a` included. They became gaps.
    pub not_numbers: usize,
    /// Whether rows or columns past the chart limits were left out.
    pub truncated: bool,
}

/// Copied cells as they are read, before a name or a number is refused: what the data
/// window shows, wrong cells included.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartCells {
    pub has_header: bool,
    /// `None` for a series without a name in the text.
    pub series_names: Vec<Option<String>>,
    /// `None` for every row when no column holds their names.
    pub categories: Vec<Option<String>>,
    /// `columns[series][category]`, `""` for gaps. A number that [`parse_chart_cell`] reads
    /// with a decimal point, or the text as it was.
    pub columns: Vec<Vec<String>>,
    /// The cells of `columns` that are no number in this text although they look like one.
    pub rejected: Vec<Vec<bool>>,
    /// Cells that hold something else where a number belongs, `n/a` included.
    pub not_numbers: usize,
    pub truncated_rows: bool,
    pub truncated_cols: bool,
}

/// Error returned when a chart grid cell contains non-numeric or non-finite text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidChartNumber;

fn is_group_space(ch: char) -> bool {
    matches!(ch, ' ' | '\u{00A0}' | '\u{2009}' | '\u{202F}' | '\u{2007}')
}

/// What may part thousands besides points and commas: spaces and apostrophes.
fn is_group_mark(ch: char) -> bool {
    is_group_space(ch) || matches!(ch, '\'' | '\u{2019}')
}

fn trim_num_ws(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || is_group_space(c))
}

fn is_currency_symbol(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x0024 // $
            | 0x00A2 // cent
            | 0x00A3 // pound
            | 0x00A5 // yen
            | 0x0E3F // baht
            | 0x20A1 // colon
            | 0x20A6 // naira
            | 0x20A9 // won
            | 0x20AA // shekel
            | 0x20AB // dong
            | 0x20AC // euro
            | 0x20B1 // peso
            | 0x20B2 // guarani
            | 0x20B4 // hryvnia
            | 0x20B5 // cedi
            | 0x20B8 // tenge
            | 0x20B9 // rupee
            | 0x20BA // lira
            | 0x20BB // nordic mark
            | 0x20BC // manat
            | 0x20BD // ruble
            | 0x20BE // lari
            | 0x20BF // bitcoin
    )
}

fn is_sign_char(ch: char) -> Option<bool> {
    match ch {
        '+' => Some(false),
        '-' | '\u{2212}' => Some(true),
        _ => None,
    }
}

/// Strip surrounding accounting parentheses, one optional sign, one optional leading
/// or trailing currency symbol, and one optional trailing `%`.
fn strip_number_affixes(raw: &str) -> Result<(bool, &str), InvalidChartNumber> {
    let mut s = trim_num_ws(raw);
    if s.is_empty() || s.starts_with('=') {
        return Err(InvalidChartNumber);
    }

    let mut negative = false;
    let mut had_sign = false;
    let mut had_currency = false;
    let mut had_percent = false;
    let mut had_parens = false;

    // Optional trailing `%` before checking outer accounting parens (e.g. "(50)%").
    if let Some(rest) = s.strip_suffix('%') {
        had_percent = true;
        s = trim_num_ws(rest);
        if s.ends_with('%') {
            return Err(InvalidChartNumber);
        }
    }

    // Optional leading currency before accounting parens (e.g. "$(50)").
    if let Some(ch) = s.chars().next()
        && is_currency_symbol(ch)
    {
        had_currency = true;
        s = trim_num_ws(s.get(ch.len_utf8()..).unwrap_or(""));
    }

    // Optional leading sign before accounting parens is invalid (e.g. "-(50)").
    if let Some(ch) = s.chars().next()
        && let Some(is_neg) = is_sign_char(ch)
    {
        had_sign = true;
        negative = is_neg;
        s = trim_num_ws(s.get(ch.len_utf8()..).unwrap_or(""));
    }

    // Accounting negative: `(50)`, `($50)`, `(50%)`.
    if let Some(inner) = s.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        if had_sign {
            return Err(InvalidChartNumber);
        }
        had_parens = true;
        negative = true;
        s = trim_num_ws(inner);
    }
    if s.contains('(') || s.contains(')') {
        return Err(InvalidChartNumber);
    }

    // Optional trailing `%` inside parens (e.g. "(50%)").
    if !had_percent && let Some(rest) = s.strip_suffix('%') {
        had_percent = true;
        s = trim_num_ws(rest);
    }
    if s.ends_with('%') || s.contains('%') {
        return Err(InvalidChartNumber);
    }

    // Optional sign inside parens is rejected (unclear double negation like "(-50)").
    if let Some(ch) = s.chars().next()
        && let Some(is_neg) = is_sign_char(ch)
    {
        if had_sign || had_parens {
            return Err(InvalidChartNumber);
        }
        had_sign = true;
        negative = is_neg;
        s = trim_num_ws(s.get(ch.len_utf8()..).unwrap_or(""));
    }

    // Optional leading currency (e.g. "-$50", "($50)").
    if let Some(ch) = s.chars().next()
        && is_currency_symbol(ch)
    {
        if had_currency {
            return Err(InvalidChartNumber);
        }
        had_currency = true;
        s = trim_num_ws(s.get(ch.len_utf8()..).unwrap_or(""));
        // Allow sign directly after leading currency (e.g. "$-50").
        if let Some(sc) = s.chars().next()
            && let Some(is_neg) = is_sign_char(sc)
        {
            if had_sign || had_parens {
                return Err(InvalidChartNumber);
            }
            negative = is_neg;
            s = trim_num_ws(s.get(sc.len_utf8()..).unwrap_or(""));
        }
    }

    // Optional trailing currency (e.g. "50 €", "-12,5 €").
    if let Some(ch) = s.chars().next_back()
        && is_currency_symbol(ch)
    {
        if had_currency {
            return Err(InvalidChartNumber);
        }
        let end = s.len().saturating_sub(ch.len_utf8());
        s = trim_num_ws(s.get(..end).unwrap_or(""));
    }

    let _ = had_percent;
    if s.is_empty() || s.chars().any(is_currency_symbol) {
        return Err(InvalidChartNumber);
    }
    // Reject extra signs inside the core (exponent signs are split later).
    Ok((negative, s))
}

fn is_valid_grouped_int(s: &str, sep: impl Fn(char) -> bool) -> bool {
    let mut parts = s.split(sep);
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty()
        || first.len() > 3
        || first.starts_with('0')
        || !first.chars().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    let mut count = 1usize;
    for part in parts {
        if part.len() != 3 || !part.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    count >= 2
}

fn is_valid_plain_int(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    if !s.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    // Reject leading zeros on multi-digit integers ("01", "007", "00").
    !(s.len() > 1 && s.starts_with('0'))
}

fn split_exponent(core: &str) -> Result<(&str, Option<&str>), InvalidChartNumber> {
    let mut e_pos = None;
    for (i, ch) in core.char_indices() {
        if ch == 'e' || ch == 'E' {
            if e_pos.is_some() {
                return Err(InvalidChartNumber);
            }
            e_pos = Some(i);
        }
    }
    let Some(idx) = e_pos else {
        return Ok((core, None));
    };
    let mantissa = core.get(..idx).ok_or(InvalidChartNumber)?;
    let exp = core.get(idx + 1..).ok_or(InvalidChartNumber)?;
    if mantissa.is_empty() || exp.is_empty() {
        return Err(InvalidChartNumber);
    }
    let exp_digits = exp
        .strip_prefix('+')
        .or_else(|| exp.strip_prefix('-'))
        .or_else(|| exp.strip_prefix('\u{2212}'))
        .unwrap_or(exp);
    if exp_digits.is_empty() || !exp_digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(InvalidChartNumber);
    }
    Ok((mantissa, Some(exp)))
}

fn parse_unsigned_mantissa(
    mantissa: &str,
    decimal_comma_mode: bool,
) -> Result<String, InvalidChartNumber> {
    if mantissa.is_empty() {
        return Err(InvalidChartNumber);
    }
    if !mantissa
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',' || is_group_mark(c))
    {
        return Err(InvalidChartNumber);
    }

    let dot_count = mantissa.chars().filter(|&c| c == '.').count();
    let comma_count = mantissa.chars().filter(|&c| c == ',').count();
    let has_space = mantissa.chars().any(is_group_mark);

    let (int_part, frac_part, group_kind) = match (dot_count, comma_count) {
        // Both comma and point present: the last one is the decimal sign.
        (d, c) if d > 0 && c > 0 => {
            if has_space {
                return Err(InvalidChartNumber);
            }
            let last_dot = mantissa.rfind('.').unwrap_or(0);
            let last_comma = mantissa.rfind(',').unwrap_or(0);
            let (dec_ch, dec_pos, grp_ch) = if last_comma > last_dot {
                (',', last_comma, '.')
            } else {
                ('.', last_dot, ',')
            };
            if decimal_comma_mode && dec_ch != ',' {
                return Err(InvalidChartNumber);
            }
            let int_s = mantissa.get(..dec_pos).ok_or(InvalidChartNumber)?;
            let frac_s = mantissa.get(dec_pos + 1..).ok_or(InvalidChartNumber)?;
            if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                return Err(InvalidChartNumber);
            }
            if int_s.contains(dec_ch) {
                return Err(InvalidChartNumber);
            }
            if !is_valid_grouped_int(int_s, |ch| ch == grp_ch) {
                return Err(InvalidChartNumber);
            }
            (int_s, frac_s, Some(grp_ch))
        }
        // Only comma(s).
        (0, c) if c > 0 => {
            if decimal_comma_mode {
                if c > 1 {
                    return Err(InvalidChartNumber);
                }
                let (int_s, frac_s) = mantissa.split_once(',').ok_or(InvalidChartNumber)?;
                if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                    return Err(InvalidChartNumber);
                }
                if has_space {
                    if !is_valid_grouped_int(int_s, is_group_mark) {
                        return Err(InvalidChartNumber);
                    }
                    (int_s, frac_s, Some(' '))
                } else if is_valid_plain_int(int_s) {
                    (int_s, frac_s, None)
                } else {
                    return Err(InvalidChartNumber);
                }
            } else if c > 1 {
                if has_space || !is_valid_grouped_int(mantissa, |ch| ch == ',') {
                    return Err(InvalidChartNumber);
                }
                (mantissa, "", Some(','))
            } else {
                // Single comma, no point:
                // - if spaces already group thousands, comma is decimal.
                // - else if comma followed by exactly 3 digits:
                //     1..=3 non-zero int digits -> thousands grouping;
                //     "0" or "" int digits -> decimal;
                //     >= 4 int digits -> unclear (invalid).
                // - otherwise comma is the decimal sign.
                let (int_s, frac_s) = mantissa.split_once(',').ok_or(InvalidChartNumber)?;
                if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                    return Err(InvalidChartNumber);
                }
                if has_space {
                    if !is_valid_grouped_int(int_s, is_group_mark) {
                        return Err(InvalidChartNumber);
                    }
                    (int_s, frac_s, Some(' '))
                } else if frac_s.len() == 3 {
                    if is_valid_grouped_int(mantissa, |ch| ch == ',') {
                        (mantissa, "", Some(','))
                    } else if int_s.is_empty() || int_s == "0" {
                        (int_s, frac_s, None)
                    } else {
                        return Err(InvalidChartNumber);
                    }
                } else if is_valid_plain_int(int_s) {
                    (int_s, frac_s, None)
                } else {
                    return Err(InvalidChartNumber);
                }
            }
        }
        // Only point(s).
        (d, 0) if d > 0 => {
            if decimal_comma_mode {
                // In a decimal-comma paste, points are strictly thousands grouping.
                if has_space || !is_valid_grouped_int(mantissa, |ch| ch == '.') {
                    return Err(InvalidChartNumber);
                }
                (mantissa, "", Some('.'))
            } else if d == 1 {
                // A single point is always decimal.
                let (int_s, frac_s) = mantissa.split_once('.').ok_or(InvalidChartNumber)?;
                if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                    return Err(InvalidChartNumber);
                }
                if has_space {
                    if !is_valid_grouped_int(int_s, is_group_mark) {
                        return Err(InvalidChartNumber);
                    }
                    (int_s, frac_s, Some(' '))
                } else if is_valid_plain_int(int_s) {
                    (int_s, frac_s, None)
                } else {
                    return Err(InvalidChartNumber);
                }
            } else {
                // Multiple points: only valid as strict thousands grouping.
                if has_space || !is_valid_grouped_int(mantissa, |ch| ch == '.') {
                    return Err(InvalidChartNumber);
                }
                (mantissa, "", Some('.'))
            }
        }
        // No point or comma.
        _ => {
            if has_space {
                if !is_valid_grouped_int(mantissa, is_group_mark) {
                    return Err(InvalidChartNumber);
                }
                (mantissa, "", Some(' '))
            } else if is_valid_plain_int(mantissa) {
                (mantissa, "", None)
            } else {
                return Err(InvalidChartNumber);
            }
        }
    };

    let int_digits: String = match group_kind {
        Some(' ') => int_part.chars().filter(|c| !is_group_mark(*c)).collect(),
        Some(sep) => int_part.chars().filter(|c| *c != sep).collect(),
        None => int_part.to_owned(),
    };
    if int_digits.is_empty() && frac_part.is_empty() {
        return Err(InvalidChartNumber);
    }
    let mut out = if int_digits.is_empty() {
        "0".to_owned()
    } else {
        int_digits
    };
    if !frac_part.is_empty() {
        out.push('.');
        out.push_str(frac_part);
    }
    Ok(out)
}

/// Parse one chart number string using explicit decimal-comma mode.
///
/// Blank/whitespace returns `Ok(None)` (gap, never `0`). Formulas (`=...`),
/// leading-zero identifiers (`007`), dates, non-finite values, and ambiguous
/// strings return `Err(InvalidChartNumber)`.
fn parse_chart_number_with_mode(
    raw: &str,
    decimal_comma_mode: bool,
) -> Result<Option<f64>, InvalidChartNumber> {
    if trim_num_ws(raw).is_empty() {
        return Ok(None);
    }
    let (negative, core) = strip_number_affixes(raw)?;
    let (mantissa, exp) = split_exponent(core)?;
    // Nobody groups the thousands of a number with an exponent: its one point is decimal.
    let point_mode = exp.is_some() && !mantissa.contains(',') && mantissa.matches('.').count() == 1;
    let mut normalized = parse_unsigned_mantissa(mantissa, decimal_comma_mode && !point_mode)?;
    if let Some(e) = exp {
        normalized.push('e');
        for ch in e.chars() {
            normalized.push(if ch == '\u{2212}' { '-' } else { ch });
        }
    }
    let parsed = normalized.parse::<f64>().map_err(|_| InvalidChartNumber)?;
    if !parsed.is_finite() {
        return Err(InvalidChartNumber);
    }
    let value = if negative && parsed != 0.0 {
        -parsed
    } else {
        parsed
    };
    Ok(Some(value))
}

/// Read one cell as a spreadsheet shows a number: `1,234.5`, `(12)`, `€ 9`, `12%`, `1.5e3`.
/// With `decimal_comma`, `1.234` is a thousand and `1,234` is not; a point that cannot part
/// thousands is still a decimal one. A blank cell is `None`; formulas, dates, numbers that
/// start with a needless 0 and unclear text are errors.
pub fn parse_chart_cell(raw: &str, decimal_comma: bool) -> Result<Option<f64>, InvalidChartNumber> {
    let read = parse_chart_number_with_mode(raw, decimal_comma);
    if decimal_comma && read.is_err() {
        return parse_chart_number_with_mode(raw, false);
    }
    read
}

/// [`parse_chart_cell`] within the numbers a chart may hold. `None` when there is none.
#[must_use]
pub fn parse_chart_number(text: &str, decimal_comma: bool) -> Option<f64> {
    let value = parse_chart_cell(text, decimal_comma).ok().flatten()?;
    Some(value.clamp(-CHART_MAX_AXIS_BOUND, CHART_MAX_AXIS_BOUND))
}

/// True when a cell clearly uses a comma as its decimal separator.
fn has_clear_decimal_comma(raw: &str) -> bool {
    let Ok((_, core)) = strip_number_affixes(raw) else {
        return false;
    };
    let Ok((mantissa, _)) = split_exponent(core) else {
        return false;
    };
    if !mantissa
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',' || is_group_mark(c))
    {
        return false;
    }
    let dot_count = mantissa.chars().filter(|&c| c == '.').count();
    let comma_count = mantissa.chars().filter(|&c| c == ',').count();
    if comma_count == 0 {
        return false;
    }
    if dot_count > 0 {
        let last_dot = mantissa.rfind('.').unwrap_or(0);
        let last_comma = mantissa.rfind(',').unwrap_or(0);
        return comma_count == 1
            && last_comma > last_dot
            && parse_unsigned_mantissa(mantissa, true).is_ok();
    }
    if comma_count != 1 {
        return false;
    }
    if parse_unsigned_mantissa(mantissa, true).is_err() {
        return false;
    }
    let Some((int_s, frac_s)) = mantissa.split_once(',') else {
        return false;
    };
    int_s.chars().any(is_group_mark) || frac_s.len() != 3 || int_s == "0"
}

fn is_gap_token(raw: &str) -> bool {
    let t = raw.trim();
    t.is_empty() || t == "-" || t.eq_ignore_ascii_case("N/A") || t.eq_ignore_ascii_case("#N/A")
}

/// Detect the delimiter (`\t`, `;`, or `,`) outside quoted fields.
fn detect_delimiter(text: &str) -> Option<char> {
    let mut in_quotes = false;
    let mut field_start = true;
    let mut tabs = 0usize;
    let mut commas = 0usize;
    let mut semis = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                } else {
                    in_quotes = false;
                }
            }
            continue;
        }
        if field_start && ch == ' ' {
            continue;
        }
        if field_start && ch == '"' {
            in_quotes = true;
            field_start = false;
            continue;
        }
        match ch {
            '\t' => {
                tabs += 1;
                field_start = true;
            }
            ',' => {
                commas += 1;
                field_start = true;
            }
            ';' => {
                semis += 1;
                field_start = true;
            }
            '\n' => {
                field_start = true;
            }
            _ => {
                field_start = false;
            }
        }
    }
    if tabs > 0 {
        Some('\t')
    } else if semis > 0 && (commas == 0 || semis >= commas) {
        Some(';')
    } else if commas > 0 {
        Some(',')
    } else {
        None
    }
}

/// Parse RFC-4180 records with support for quoted newlines, escaped quotes (`""`),
/// tabs/commas/semicolons, and spaces before opening quotes.
fn parse_delimited_records(text: &str, delim: Option<char>) -> Vec<Vec<String>> {
    let mut rows = delimited_records(text, delim);
    // Drop completely blank rows (e.g. trailing newlines).
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// The records of [`parse_delimited_records`] with the blank ones in their places.
fn delimited_records(text: &str, delim: Option<char>) -> Vec<Vec<String>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        FieldStart,
        InQuoted,
        AfterQuote,
        InUnquoted,
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut pending_ws = String::new();
    let mut state = State::FieldStart;
    let mut was_quoted = false;

    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        // One row for the names, and one more to notice that there are too many.
        if rows.len() > CHART_MAX_CATEGORIES.saturating_add(1) {
            return rows;
        }
        match state {
            State::FieldStart => {
                if ch == ' ' || (ch == '\t' && delim != Some('\t')) {
                    pending_ws.push(ch);
                } else if ch == '"' {
                    pending_ws.clear();
                    was_quoted = true;
                    state = State::InQuoted;
                } else if delim == Some(ch) {
                    pending_ws.clear();
                    row.push(String::new());
                    was_quoted = false;
                } else if ch == '\n' {
                    pending_ws.clear();
                    row.push(String::new());
                    rows.push(std::mem::take(&mut row));
                    was_quoted = false;
                } else {
                    cur.push_str(&pending_ws);
                    pending_ws.clear();
                    cur.push(ch);
                    state = State::InUnquoted;
                }
            }
            State::InQuoted => {
                if ch == '"' {
                    if chars.peek() == Some(&'"') {
                        let _ = chars.next();
                        cur.push('"');
                    } else {
                        state = State::AfterQuote;
                    }
                } else {
                    cur.push(ch);
                }
            }
            State::AfterQuote => {
                if ch == ' ' || (ch == '\t' && delim != Some('\t')) {
                    // Ignore trailing spaces after closing quote.
                } else if delim == Some(ch) {
                    row.push(std::mem::take(&mut cur));
                    was_quoted = false;
                    state = State::FieldStart;
                } else if ch == '\n' {
                    row.push(std::mem::take(&mut cur));
                    rows.push(std::mem::take(&mut row));
                    was_quoted = false;
                    state = State::FieldStart;
                } else {
                    cur.push(ch);
                    state = State::InUnquoted;
                }
            }
            State::InUnquoted => {
                if delim == Some(ch) {
                    row.push(if was_quoted {
                        std::mem::take(&mut cur)
                    } else {
                        cur.trim().to_owned()
                    });
                    cur.clear();
                    was_quoted = false;
                    state = State::FieldStart;
                } else if ch == '\n' {
                    row.push(if was_quoted {
                        std::mem::take(&mut cur)
                    } else {
                        cur.trim().to_owned()
                    });
                    cur.clear();
                    rows.push(std::mem::take(&mut row));
                    was_quoted = false;
                    state = State::FieldStart;
                } else {
                    cur.push(ch);
                }
            }
        }
    }

    if !cur.is_empty() || was_quoted || !row.is_empty() {
        row.push(if was_quoted {
            cur
        } else {
            cur.trim().to_owned()
        });
        rows.push(row);
    }

    rows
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
    let text = &name_on_one_line(text);
    if commas_name_columns(text) && text.lines().next().is_some_and(|line| !number(line)) {
        return None;
    }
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

/// Copied text whose first cell, when quoted, has no line break left in it.
fn name_on_one_line(text: &str) -> std::borrow::Cow<'_, str> {
    let text = text.trim_start();
    let mut inside = false;
    // A doubled quote closes the cell and opens it again.
    let end = text.char_indices().find_map(|(at, c)| {
        inside ^= c == '"';
        (!inside).then_some(at)
    });
    match end.map(|end| text.split_at(end)) {
        Some((name, rest)) if name.contains('\n') => (name.replace('\n', " ") + rest).into(),
        _ => text.into(),
    }
}

/// Whether the first line names columns: commas part it into two cells or more, and
/// every other line into as many. A quoted cell, or a comma before a space, belongs to
/// one name.
fn commas_name_columns(text: &str) -> bool {
    let cells = |line: &str| {
        let mut quoted = false;
        line.chars()
            .filter(|c| {
                quoted ^= *c == '"';
                *c == ',' && !quoted
            })
            .count()
    };
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(CHART_MAX_CATEGORIES.saturating_add(2));
    let Some(first) = lines.next() else {
        return false;
    };
    let parted = cells(first);
    let mut lines = lines.peekable();
    parted > 0
        && !first.contains(", ")
        && lines.peek().is_some()
        && lines.all(|line| cells(line) == parted)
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
    is_valid_grouped_int(&whole, |c| c == ',') && parse_chart_number(number, false).is_some()
}

/// Whether the commas of pasted numbers are decimal signs: one of them clearly is, or
/// the slides are in a language that writes them so and every number can be read so.
fn reads_decimal_comma<'a>(
    cells: impl Iterator<Item = &'a String> + Clone,
    decimal_comma: bool,
) -> bool {
    cells.clone().any(|cell| has_clear_decimal_comma(cell))
        || (decimal_comma
            && cells.into_iter().all(|cell| {
                parse_chart_number_with_mode(cell, false).is_err()
                    || parse_chart_number_with_mode(cell, true).is_ok()
            }))
}

/// A number with every digit it needs and a decimal point; far from 1 as `1e-7`.
fn plain_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_owned()
    } else if value.abs() >= 1e15 || value.abs() < 1e-4 {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}

/// A pasted value as the grid keeps it, and whether it was refused: a refused one stays
/// as the author wrote it, marked in red until it is edited.
fn pasted_value(raw: &str, decimal_comma_mode: bool) -> (String, bool) {
    if is_gap_token(raw) {
        (String::new(), false)
    } else if decimal_comma_mode && (raw.contains(',') || raw.contains('.')) {
        if let Ok(Some(v)) = parse_chart_number_with_mode(raw, true) {
            // Written with a decimal point, so that `parse_chart_cell` reads the same.
            (plain_number(v), false)
        } else {
            // Keep the author's text verbatim and flag it as rejected so it
            // stays marked invalid and blocks Apply until edited.
            (raw.trim().to_owned(), !trim_num_ws(raw).starts_with('='))
        }
    } else {
        (raw.trim().to_owned(), false)
    }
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

/// Read copied cells (TSV, CSV or text parted by semicolons) as the data window shows
/// them. The first row names the series when it holds words, or years over other numbers.
/// The first of two or more columns names the categories, also when it holds numbers. One
/// column alone is a series, and nothing names the rows.
#[must_use]
pub fn read_chart_cells(text: &str, decimal_comma: bool) -> ChartCells {
    let cleaned = clean_lines(text);
    let column = single_column(&cleaned, decimal_comma);
    let names_column = column.is_none();
    let rows =
        column.unwrap_or_else(|| parse_delimited_records(&cleaned, detect_delimiter(&cleaned)));
    let Some(width) = rows.iter().map(Vec::len).max().filter(|width| *width > 0) else {
        return ChartCells::default();
    };
    let is_number = |cell: &str| parse_chart_number(cell, decimal_comma).is_some();

    // The rows below the first; the first one when there is no other.
    let below = || {
        rows.iter()
            .skip(1)
            .chain(rows.first().filter(|_| rows.len() == 1))
            .filter_map(|row| row.first())
    };
    let corner_empty = rows
        .first()
        .and_then(|row| row.first())
        .is_some_and(|cell| cell.trim().is_empty());
    let words_below = below().any(|cell| !cell.trim().is_empty() && !is_number(cell));
    let first_value = usize::from(names_column);

    let decimal_comma_mode = reads_decimal_comma(
        rows.iter().flat_map(|row| row.iter().skip(first_value)),
        decimal_comma,
    );
    let has_header = rows.first().is_some_and(|row| {
        let mut cells = row.iter().skip(first_value).peekable();
        if cells.peek().is_none() {
            return false;
        }
        if names_column && rows.len() > 1 && ((corner_empty && words_below) || names_years(&rows)) {
            // A formula is a wrong number, never a name.
            return !cells.any(|cell| trim_num_ws(cell).starts_with('='));
        }
        row.iter().skip(first_value).any(|cell| !is_gap_token(cell))
            && cells.all(|cell| {
                is_gap_token(cell)
                    || (!trim_num_ws(cell).starts_with('=')
                        && parse_chart_number_with_mode(cell, decimal_comma_mode).is_err())
            })
    });

    let body = rows.get(usize::from(has_header)..).unwrap_or_default();
    let width = width.saturating_sub(first_value).max(1);
    let shown = body.get(..CHART_MAX_CATEGORIES).unwrap_or(body);
    let mut out = ChartCells {
        has_header,
        truncated_rows: body.len() > CHART_MAX_CATEGORIES,
        truncated_cols: width > CHART_MAX_SERIES,
        ..ChartCells::default()
    };
    out.categories = shown
        .iter()
        .map(|row| names_column.then(|| row.first().map_or("", |cell| cell.trim()).to_owned()))
        .collect();
    for series in 0..width.min(CHART_MAX_SERIES) {
        let at = series.saturating_add(first_value);
        out.series_names.push(
            rows.first()
                .filter(|_| has_header)
                .and_then(|row| row.get(at))
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty()),
        );
        let mut column = Vec::with_capacity(shown.len());
        let mut refused = Vec::with_capacity(shown.len());
        for row in shown {
            let raw = row.get(at).map_or("", String::as_str);
            let (cell, rejected) = pasted_value(raw, decimal_comma_mode);
            if !raw.trim().is_empty()
                && (rejected || !matches!(parse_chart_cell(&cell, false), Ok(Some(_))))
            {
                out.not_numbers = out.not_numbers.saturating_add(1);
            }
            column.push(cell);
            refused.push(rejected);
        }
        out.columns.push(column);
        out.rejected.push(refused);
    }
    out
}

/// Copied text without a byte order mark, its lines ended by `\n`.
fn clean_lines(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// Whether the first row holds years over the columns: a run of years with numbers
/// that are no years below, or years beside an empty corner.
fn names_years(rows: &[Vec<String>]) -> bool {
    let Some((first, below)) = rows.split_first().filter(|(_, below)| !below.is_empty()) else {
        return false;
    };
    let corner = first.first().map_or("", |cell| cell.trim());
    let mut years = first.iter().skip(1).peekable();
    if years.peek().is_none() || !years.all(|cell| is_year(cell)) {
        return false;
    }
    corner.is_empty()
        || (are_years(first.iter().skip(1))
            && parse_chart_cell(corner, false).is_err()
            && below
                .iter()
                .flat_map(|row| row.iter().skip(1))
                .any(|cell| !cell.trim().is_empty() && !is_year(cell)))
}

/// Read cells copied to a place inside the data: each with its text, as in
/// [`ChartCells::columns`], and whether it was refused. The first row or the first column
/// is kept as it was when it goes where names are.
#[must_use]
pub fn read_chart_block(
    text: &str,
    decimal_comma: bool,
    names_row: bool,
    names_column: bool,
) -> Vec<Vec<(String, bool)>> {
    let cleaned = clean_lines(text);
    let lines: Vec<Vec<String>> = if cleaned.contains('"') {
        delimited_records(cleaned.trim_end_matches('\n'), Some('\t'))
    } else {
        // Blank rows keep their place, so only the line ends at the bottom go.
        cleaned
            .trim_end_matches('\n')
            .split('\n')
            .take(CHART_MAX_CATEGORIES.saturating_add(2))
            .map(|line| line.split('\t').map(|c| c.trim().to_owned()).collect())
            .collect()
    };
    let is_name =
        |row: usize, column: usize| (names_row && row == 0) || (names_column && column == 0);
    let values = lines.iter().enumerate().flat_map(|(row, line)| {
        line.iter()
            .enumerate()
            .filter(move |(column, _)| !is_name(row, *column))
            .map(|(_, cell)| cell)
    });
    let decimal_comma_mode = reads_decimal_comma(values, decimal_comma);
    lines
        .iter()
        .enumerate()
        .map(|(row, line)| {
            line.iter()
                .enumerate()
                .map(|(column, cell)| {
                    if is_name(row, column) {
                        (cell.clone(), false)
                    } else {
                        pasted_value(cell, decimal_comma_mode)
                    }
                })
                .collect()
        })
        .collect()
}

fn label(text: &str) -> String {
    let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.truncate(text.floor_char_boundary(CHART_MAX_LABEL_BYTES));
    text
}

/// Read copied cells as chart data ([`read_chart_cells`]). Rows without names are counted,
/// and what is no number becomes a gap. `None` when there is no number at all.
#[must_use]
pub fn parse_chart_cells(text: &str, decimal_comma: bool) -> Option<ChartData> {
    let cells = read_chart_cells(text, decimal_comma);
    let series: Vec<ChartDataSeries> = cells
        .columns
        .iter()
        .zip(&cells.rejected)
        .zip(&cells.series_names)
        .map(|((column, rejected), name)| ChartDataSeries {
            name: label(name.as_deref().unwrap_or_default()),
            values: column
                .iter()
                .zip(rejected)
                .map(|(cell, refused)| parse_chart_number(cell, false).filter(|_| !refused))
                .collect(),
        })
        .collect();
    let found = series.iter().any(|s| s.values.iter().any(Option::is_some));
    found.then(|| ChartData {
        categories: cells
            .categories
            .iter()
            .enumerate()
            .map(|(index, name)| match name {
                Some(name) => label(name),
                None => index.saturating_add(1).to_string(),
            })
            .collect(),
        series,
        not_numbers: cells.not_numbers,
        truncated: cells.truncated_rows || cells.truncated_cols,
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
