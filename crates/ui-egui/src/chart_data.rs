//! Chart Data Grid modal editor.
//!
//! Opens from Chart Tools › Edit Data…, Properties › Object › Chart › Edit data…,
//! right-clicking a chart, or double-clicking a chart on the canvas. Holds editable
//! plain labels and numbers (empty cell = gap, never `0`) and commits in one
//! `chart.set_data` undo step when the author clicks Apply.

use crate::Editor;
use crate::dialog::{Action, Actions, Dialog};
use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES, CHART_MAX_SERIES, ChartKind, ChartNumberFormat,
    ChartSeries, Color, ObjectKind, Theme, chart_default_series_color,
};
use coursecraft_render::{CONTROL_COMPACT, Icon, RADIUS_SM, SIZE_SMALL, palette};
use egui::{CornerRadius, ScrollArea, Stroke, StrokeKind, TextEdit, vec2};
use serde_json::json;

const MIN_CAT_COL_W: f32 = 180.0;
const MIN_VAL_COL_W: f32 = 136.0;
const ROW_CTRL_W: f32 = 96.0;
const COL_GAP: f32 = 8.0;

/// One editable series column in the Chart Data Grid.
#[derive(Debug, Clone, PartialEq)]
pub struct EditableSeries {
    pub name: String,
    pub color: Option<Color>,
    /// Per-category slice colours preserved across reorder/delete/add (pie/doughnut).
    pub point_colors: Vec<Option<Color>>,
    /// Cell text per category; empty string represents `None` (a gap, never `0`).
    pub cells: Vec<String>,
    /// Per-cell paste rejection flag (kept verbatim until the author edits the cell).
    pub rejected: Vec<bool>,
}

/// Result of parsing spreadsheet TSV, CSV, or semicolon-separated text.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedGrid {
    pub has_header: bool,
    pub series_names: Vec<String>,
    pub categories: Vec<String>,
    /// Column-major: `columns[series_idx][cat_idx]`, `""` for gaps.
    pub columns: Vec<Vec<String>>,
    /// Column-major paste rejection flags matching `columns`.
    pub rejected: Vec<Vec<bool>>,
    pub truncated_rows: bool,
    pub truncated_cols: bool,
}

/// Open Chart Data Grid modal state stored on [`crate::ui_state::UiState`].
#[derive(Debug, Clone, PartialEq)]
pub struct ChartDataEditor {
    /// Open-course generation when this grid was opened ([`Editor::course_epoch`]).
    pub course_epoch: u64,
    /// Session revision this grid was last synced against.
    pub last_revision: u64,
    /// Whether the author has edited labels, cells, or layout since opening or syncing.
    pub dirty: bool,
    /// Course theme used to fill default colours when adding/moving/deleting categories.
    pub theme: Theme,
    /// Whether the cells are written and read with a decimal comma, as the slides were
    /// when the window opened.
    pub decimal_comma: bool,
    pub slide_id: String,
    pub object_id: String,
    pub chart_kind: ChartKind,
    pub number_format: ChartNumberFormat,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub categories: Vec<String>,
    pub series: Vec<EditableSeries>,
    pub paste_box_open: bool,
    pub paste_text: String,
    pub status_note: Option<String>,
}

/// Error returned when a chart grid cell contains non-numeric or non-finite text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidNumber;

fn is_group_space(ch: char) -> bool {
    matches!(ch, ' ' | '\u{00A0}' | '\u{2009}' | '\u{202F}' | '\u{2007}')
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
fn strip_number_affixes(raw: &str) -> Result<(bool, &str), InvalidNumber> {
    let mut s = trim_num_ws(raw);
    if s.is_empty() || s.starts_with('=') {
        return Err(InvalidNumber);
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
            return Err(InvalidNumber);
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
            return Err(InvalidNumber);
        }
        had_parens = true;
        negative = true;
        s = trim_num_ws(inner);
    }
    if s.contains('(') || s.contains(')') {
        return Err(InvalidNumber);
    }

    // Optional trailing `%` inside parens (e.g. "(50%)").
    if !had_percent && let Some(rest) = s.strip_suffix('%') {
        had_percent = true;
        s = trim_num_ws(rest);
    }
    if s.ends_with('%') || s.contains('%') {
        return Err(InvalidNumber);
    }

    // Optional sign inside parens is rejected (unclear double negation like "(-50)").
    if let Some(ch) = s.chars().next()
        && let Some(is_neg) = is_sign_char(ch)
    {
        if had_sign || had_parens {
            return Err(InvalidNumber);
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
            return Err(InvalidNumber);
        }
        had_currency = true;
        s = trim_num_ws(s.get(ch.len_utf8()..).unwrap_or(""));
        // Allow sign directly after leading currency (e.g. "$-50").
        if let Some(sc) = s.chars().next()
            && let Some(is_neg) = is_sign_char(sc)
        {
            if had_sign || had_parens {
                return Err(InvalidNumber);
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
            return Err(InvalidNumber);
        }
        let end = s.len().saturating_sub(ch.len_utf8());
        s = trim_num_ws(s.get(..end).unwrap_or(""));
    }

    let _ = had_percent;
    if s.is_empty() || s.chars().any(is_currency_symbol) {
        return Err(InvalidNumber);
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

fn split_exponent(core: &str) -> Result<(&str, Option<&str>), InvalidNumber> {
    let mut e_pos = None;
    for (i, ch) in core.char_indices() {
        if ch == 'e' || ch == 'E' {
            if e_pos.is_some() {
                return Err(InvalidNumber);
            }
            e_pos = Some(i);
        }
    }
    let Some(idx) = e_pos else {
        return Ok((core, None));
    };
    let mantissa = core.get(..idx).ok_or(InvalidNumber)?;
    let exp = core.get(idx + 1..).ok_or(InvalidNumber)?;
    if mantissa.is_empty() || exp.is_empty() {
        return Err(InvalidNumber);
    }
    let exp_digits = exp
        .strip_prefix('+')
        .or_else(|| exp.strip_prefix('-'))
        .or_else(|| exp.strip_prefix('\u{2212}'))
        .unwrap_or(exp);
    if exp_digits.is_empty() || !exp_digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(InvalidNumber);
    }
    Ok((mantissa, Some(exp)))
}

fn parse_unsigned_mantissa(
    mantissa: &str,
    decimal_comma_mode: bool,
) -> Result<String, InvalidNumber> {
    if mantissa.is_empty() {
        return Err(InvalidNumber);
    }
    if !mantissa
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',' || is_group_space(c))
    {
        return Err(InvalidNumber);
    }

    let dot_count = mantissa.chars().filter(|&c| c == '.').count();
    let comma_count = mantissa.chars().filter(|&c| c == ',').count();
    let has_space = mantissa.chars().any(is_group_space);

    let (int_part, frac_part, group_kind) = match (dot_count, comma_count) {
        // Both comma and point present: the last one is the decimal sign.
        (d, c) if d > 0 && c > 0 => {
            if has_space {
                return Err(InvalidNumber);
            }
            let last_dot = mantissa.rfind('.').unwrap_or(0);
            let last_comma = mantissa.rfind(',').unwrap_or(0);
            let (dec_ch, dec_pos, grp_ch) = if last_comma > last_dot {
                (',', last_comma, '.')
            } else {
                ('.', last_dot, ',')
            };
            if decimal_comma_mode && dec_ch != ',' {
                return Err(InvalidNumber);
            }
            let int_s = mantissa.get(..dec_pos).ok_or(InvalidNumber)?;
            let frac_s = mantissa.get(dec_pos + 1..).ok_or(InvalidNumber)?;
            if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                return Err(InvalidNumber);
            }
            if int_s.contains(dec_ch) {
                return Err(InvalidNumber);
            }
            if !is_valid_grouped_int(int_s, |ch| ch == grp_ch) {
                return Err(InvalidNumber);
            }
            (int_s, frac_s, Some(grp_ch))
        }
        // Only comma(s).
        (0, c) if c > 0 => {
            if decimal_comma_mode {
                if c > 1 {
                    return Err(InvalidNumber);
                }
                let (int_s, frac_s) = mantissa.split_once(',').ok_or(InvalidNumber)?;
                if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                    return Err(InvalidNumber);
                }
                if has_space {
                    if !is_valid_grouped_int(int_s, is_group_space) {
                        return Err(InvalidNumber);
                    }
                    (int_s, frac_s, Some(' '))
                } else if is_valid_plain_int(int_s) {
                    (int_s, frac_s, None)
                } else {
                    return Err(InvalidNumber);
                }
            } else if c > 1 {
                if has_space || !is_valid_grouped_int(mantissa, |ch| ch == ',') {
                    return Err(InvalidNumber);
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
                let (int_s, frac_s) = mantissa.split_once(',').ok_or(InvalidNumber)?;
                if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                    return Err(InvalidNumber);
                }
                if has_space {
                    if !is_valid_grouped_int(int_s, is_group_space) {
                        return Err(InvalidNumber);
                    }
                    (int_s, frac_s, Some(' '))
                } else if frac_s.len() == 3 {
                    if is_valid_grouped_int(mantissa, |ch| ch == ',') {
                        (mantissa, "", Some(','))
                    } else if int_s.is_empty() || int_s == "0" {
                        (int_s, frac_s, None)
                    } else {
                        return Err(InvalidNumber);
                    }
                } else if is_valid_plain_int(int_s) {
                    (int_s, frac_s, None)
                } else {
                    return Err(InvalidNumber);
                }
            }
        }
        // Only point(s).
        (d, 0) if d > 0 => {
            if decimal_comma_mode {
                // In a decimal-comma paste, points are strictly thousands grouping.
                if has_space || !is_valid_grouped_int(mantissa, |ch| ch == '.') {
                    return Err(InvalidNumber);
                }
                (mantissa, "", Some('.'))
            } else if d == 1 {
                // A single point is always decimal.
                let (int_s, frac_s) = mantissa.split_once('.').ok_or(InvalidNumber)?;
                if frac_s.is_empty() || !frac_s.chars().all(|ch| ch.is_ascii_digit()) {
                    return Err(InvalidNumber);
                }
                if has_space {
                    if !is_valid_grouped_int(int_s, is_group_space) {
                        return Err(InvalidNumber);
                    }
                    (int_s, frac_s, Some(' '))
                } else if is_valid_plain_int(int_s) {
                    (int_s, frac_s, None)
                } else {
                    return Err(InvalidNumber);
                }
            } else {
                // Multiple points: only valid as strict thousands grouping.
                if has_space || !is_valid_grouped_int(mantissa, |ch| ch == '.') {
                    return Err(InvalidNumber);
                }
                (mantissa, "", Some('.'))
            }
        }
        // No point or comma.
        _ => {
            if has_space {
                if !is_valid_grouped_int(mantissa, is_group_space) {
                    return Err(InvalidNumber);
                }
                (mantissa, "", Some(' '))
            } else if is_valid_plain_int(mantissa) {
                (mantissa, "", None)
            } else {
                return Err(InvalidNumber);
            }
        }
    };

    let int_digits: String = match group_kind {
        Some(' ') => int_part.chars().filter(|c| !is_group_space(*c)).collect(),
        Some(sep) => int_part.chars().filter(|c| *c != sep).collect(),
        None => int_part.to_owned(),
    };
    if int_digits.is_empty() && frac_part.is_empty() {
        return Err(InvalidNumber);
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
/// strings return `Err(InvalidNumber)`.
pub fn parse_chart_number_with_mode(
    raw: &str,
    decimal_comma_mode: bool,
) -> Result<Option<f64>, InvalidNumber> {
    if trim_num_ws(raw).is_empty() {
        return Ok(None);
    }
    let (negative, core) = strip_number_affixes(raw)?;
    let (mantissa, exp) = split_exponent(core)?;
    let mut normalized = parse_unsigned_mantissa(mantissa, decimal_comma_mode)?;
    if let Some(e) = exp {
        normalized.push('e');
        for ch in e.chars() {
            normalized.push(if ch == '\u{2212}' { '-' } else { ch });
        }
    }
    let parsed = normalized.parse::<f64>().map_err(|_| InvalidNumber)?;
    if !parsed.is_finite() {
        return Err(InvalidNumber);
    }
    let value = if negative && parsed != 0.0 {
        -parsed
    } else {
        parsed
    };
    Ok(Some(value))
}

/// Parse one editable cell string (or Min/Max bound) into an optional finite `f64`.
///
/// Blank/whitespace returns `Ok(None)` (gap, never `0`). Non-finite values,
/// formulas, leading-zero identifiers, dates, and unclear strings return
/// `Err(InvalidNumber)`.
pub fn parse_cell(raw: &str) -> Result<Option<f64>, InvalidNumber> {
    parse_chart_number_with_mode(raw, false)
}

/// [`parse_cell`] for slides that write a decimal comma when `decimal_comma` is set:
/// `1.234` is then a thousand. A decimal point that cannot part thousands still counts.
fn read_cell(raw: &str, decimal_comma: bool) -> Result<Option<f64>, InvalidNumber> {
    if !decimal_comma {
        return parse_cell(raw);
    }
    parse_chart_number_with_mode(raw, true).or_else(|_| parse_cell(raw))
}

/// A number as a cell shows it, which [`read_cell`] reads back exactly.
fn write_cell(value: f64, decimal_comma: bool) -> String {
    let text = format_num_for_cell(Some(value));
    if decimal_comma {
        text.replace('.', ",")
    } else {
        text
    }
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
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',' || is_group_space(c))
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
    int_s.chars().any(is_group_space) || frac_s.len() != 3 || int_s == "0"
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
                    if !row.is_empty() {
                        row.push(String::new());
                        rows.push(std::mem::take(&mut row));
                    }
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

    // Drop completely blank rows (e.g. trailing newlines).
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

fn default_series_name(index_zero_based: usize) -> String {
    crate::i18n::translate_with("Series {n}", &[("n", &(index_zero_based + 1).to_string())])
}

fn default_category_name(index_zero_based: usize) -> String {
    crate::i18n::translate_with(
        "Category {n}",
        &[("n", &(index_zero_based + 1).to_string())],
    )
}

/// Whether copied text without tabs or semicolons is one column of numbers, with or
/// without a name on top. A comma belongs to its number when it parts thousands, or
/// when the slides are in a language with a decimal comma; otherwise it separates cells.
fn is_number_column(text: &str, decimal_comma: bool) -> bool {
    if text.contains(['\t', ';']) {
        return false;
    }
    let lines: Vec<&str> = text
        .lines()
        .map(|line| {
            let line = line.trim();
            line.strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
                .filter(|inner| !inner.contains('"'))
                .map_or(line, str::trim)
        })
        .filter(|line| !line.is_empty())
        .collect();
    let number = |line: &str| {
        let parsed = parse_chart_number_with_mode(line, false).is_ok()
            || (decimal_comma && parse_chart_number_with_mode(line, true).is_ok());
        parsed && (decimal_comma || !line.contains(',') || !has_clear_decimal_comma(line))
    };
    let named = lines.len() > 1
        && lines
            .first()
            .is_some_and(|line| !number(line) && !line.contains(','));
    let mut numbers = 0_usize;
    for line in lines.iter().skip(usize::from(named)) {
        if is_gap_token(line) {
            continue;
        }
        if !number(line) {
            return false;
        }
        numbers = numbers.saturating_add(1);
    }
    numbers > 0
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

/// Whether the first row holds years over the columns: a run of years with numbers
/// that are no years below, or years beside an empty corner.
fn names_years(rows: &[Vec<String>]) -> bool {
    let Some((first, below)) = rows.split_first().filter(|(_, below)| !below.is_empty()) else {
        return false;
    };
    let year = |cell: &str| {
        let cell = cell.trim();
        cell.len() == 4
            && cell
                .parse::<u16>()
                .is_ok_and(|year| (1900..=2100).contains(&year))
    };
    let corner = first.first().map_or("", |cell| cell.trim());
    let years: Vec<&str> = first.iter().skip(1).map(|cell| cell.trim()).collect();
    if years.is_empty() || !years.iter().all(|cell| year(cell)) {
        return false;
    }
    // All have four digits, so their order as text is their order as numbers.
    let run = years.len() > 1
        && (years.windows(2).all(|pair| pair.first() < pair.last())
            || years.windows(2).all(|pair| pair.first() > pair.last()));
    corner.is_empty()
        || (run
            && parse_cell(corner).is_err()
            && below
                .iter()
                .flat_map(|row| row.iter().skip(1))
                .any(|cell| !cell.trim().is_empty() && !year(cell)))
}

/// A pasted value as the grid keeps it, and whether it was refused: a refused one stays
/// as the author wrote it, marked in red until it is edited.
fn pasted_value(raw: &str, decimal_comma_mode: bool) -> (String, bool) {
    if is_gap_token(raw) {
        (String::new(), false)
    } else if decimal_comma_mode && (raw.contains(',') || raw.contains('.')) {
        if let Ok(Some(v)) = parse_chart_number_with_mode(raw, true) {
            // Normalize decimal-comma cells and dot-grouped integers so
            // `parse_cell` always reads the exact value.
            (format_num_for_cell(Some(v)), false)
        } else {
            // Keep the author's text verbatim and flag it as rejected so it
            // stays marked invalid and blocks Apply until edited.
            (raw.trim().to_owned(), !trim_num_ws(raw).starts_with('='))
        }
    } else {
        (raw.trim().to_owned(), false)
    }
}

/// Whether pasted text is more than one cell.
fn is_block(text: &str) -> bool {
    text.trim_end_matches(['\r', '\n']).contains(['\t', '\n'])
}

/// Parse pasted TSV (Excel, Google Sheets, Calc), CSV, or semicolon-separated text
/// into a bounded grid.
///
/// Automatically detects a header row when row 0's value columns are non-numeric
/// labels (formulas starting with `=` are kept as invalid data cells, not headers).
/// Blank cells and `"-"`, `"N/A"`, `"#N/A"` become `""` (`None` gap).
/// Clamps to [`CHART_MAX_CATEGORIES`] rows and [`CHART_MAX_SERIES`] series.
#[must_use]
pub fn parse_spreadsheet_paste(text: &str) -> ParsedGrid {
    parse_spreadsheet_paste_in(text, false)
}

/// [`parse_spreadsheet_paste`] for a course whose slides write numbers with a decimal
/// comma when `decimal_comma` is set. One column of numbers is read as values, and
/// years over the columns as series names.
#[must_use]
pub fn parse_spreadsheet_paste_in(text: &str, decimal_comma: bool) -> ParsedGrid {
    let without_bom = match text.chars().next() {
        Some(ch) if u32::from(ch) == 0xFEFF => text.get(ch.len_utf8()..).unwrap_or(text),
        _ => text,
    };
    let cleaned = without_bom.replace("\r\n", "\n").replace('\r', "\n");
    if cleaned.trim().is_empty() {
        return ParsedGrid {
            has_header: false,
            series_names: Vec::new(),
            categories: Vec::new(),
            columns: Vec::new(),
            rejected: Vec::new(),
            truncated_rows: false,
            truncated_cols: false,
        };
    }

    let single_column = is_number_column(&cleaned, decimal_comma);
    let delim = detect_delimiter(&cleaned).filter(|_| !single_column);
    let mut rows = parse_delimited_records(&cleaned, delim);
    if single_column {
        // The numbers have no names beside them: the rows get the usual ones.
        for row in &mut rows {
            row.insert(0, String::new());
        }
    }
    let max_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if rows.is_empty() || max_cols == 0 {
        return ParsedGrid {
            has_header: false,
            series_names: Vec::new(),
            categories: Vec::new(),
            columns: Vec::new(),
            rejected: Vec::new(),
            truncated_rows: false,
            truncated_cols: false,
        };
    }

    // Paste-wide decimal-comma mode: if any value cell clearly uses decimal comma,
    // every comma in numeric cells of this paste is decimal.
    let decimal_comma_mode =
        reads_decimal_comma(rows.iter().flat_map(|r| r.iter().skip(1)), decimal_comma);

    // Header row: row 0 has value columns, none of its non-gap value cells parse as
    // numbers under these rules, and none are formulas (`=...`).
    let has_header = rows.first().is_some_and(|r| {
        if r.len() < 2 {
            return false;
        }
        let val_cells: Vec<&str> = r.iter().skip(1).map(String::as_str).collect();
        let any_non_gap = val_cells.iter().any(|c| !is_gap_token(c));
        if !single_column && names_years(&rows) {
            return true;
        }
        any_non_gap
            && val_cells.iter().all(|c| {
                is_gap_token(c)
                    || (!trim_num_ws(c).starts_with('=')
                        && parse_chart_number_with_mode(c, decimal_comma_mode).is_err())
            })
    });

    let total_val_cols = max_cols.saturating_sub(1).max(1);
    let truncated_cols = total_val_cols > CHART_MAX_SERIES;
    let series_count = total_val_cols.min(CHART_MAX_SERIES);

    let data_start = usize::from(has_header);
    let total_data_rows = rows.len().saturating_sub(data_start);
    let truncated_rows = total_data_rows > CHART_MAX_CATEGORIES;
    let cat_count = total_data_rows.min(CHART_MAX_CATEGORIES);

    let mut series_names = Vec::with_capacity(series_count);
    for s in 0..series_count {
        let name = if has_header {
            rows.first()
                .and_then(|r| r.get(s + 1))
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default_series_name(s))
        } else {
            default_series_name(s)
        };
        series_names.push(name);
    }

    let mut categories = Vec::with_capacity(cat_count);
    let mut columns: Vec<Vec<String>> = vec![Vec::with_capacity(cat_count); series_count];
    let mut rejected: Vec<Vec<bool>> = vec![Vec::with_capacity(cat_count); series_count];
    for r_idx in 0..cat_count {
        let row = rows.get(data_start + r_idx);
        let cat = row
            .and_then(|r| r.first())
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        categories.push(if single_column {
            default_category_name(r_idx)
        } else {
            cat
        });
        for (s, col) in columns.iter_mut().enumerate() {
            let raw = row
                .and_then(|r| r.get(s + 1))
                .map(String::as_str)
                .unwrap_or("");
            let (cell, is_rejected) = pasted_value(raw, decimal_comma_mode);
            col.push(cell);
            if let Some(rej_col) = rejected.get_mut(s) {
                rej_col.push(is_rejected);
            }
        }
    }

    ParsedGrid {
        has_header,
        series_names,
        categories,
        columns,
        rejected,
        truncated_rows,
        truncated_cols,
    }
}

/// Format a finite `f64` for a chart cell or axis-bound field, using compact
/// exact round-trip exponent form for very large or very small magnitudes.
pub(crate) fn format_chart_f64(v: f64) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else if v.abs() >= 1e15 || v.abs() < 1e-4 {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

/// Format a finite `f32` for a chart number field, using compact exact
/// round-trip exponent form for very large or very small magnitudes.
pub(crate) fn format_chart_f32(v: f32) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else if v.abs() >= 1e7 || v.abs() < 1e-4 {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

fn format_num_for_cell(value: Option<f64>) -> String {
    let Some(v) = value else {
        return String::new();
    };
    if !v.is_finite() {
        return String::new();
    }
    format_chart_f64(v)
}

/// Write out the colours of the slices up to `target_len` before they move: those of a
/// series with a colour of its own go on round the accents, the others are automatic.
fn fill_point_colors(
    point_colors: &mut Vec<Option<Color>>,
    color: Option<&Color>,
    target_len: usize,
    theme: &Theme,
) {
    for idx in point_colors.len()..target_len {
        point_colors.push(color.map(|own| {
            if idx == 0 {
                own.clone()
            } else {
                chart_default_series_color(theme, idx)
            }
        }));
    }
}

/// What a paste left out because the chart has no room for it.
fn trimmed_note(rows: bool, cols: bool) -> Option<String> {
    if rows && cols {
        Some(crate::i18n::translate_with(
            "Pasted grid was trimmed to {rows} categories and {cols} series.",
            &[
                ("rows", &CHART_MAX_CATEGORIES.to_string()),
                ("cols", &CHART_MAX_SERIES.to_string()),
            ],
        ))
    } else if rows {
        Some(crate::i18n::translate_with(
            "Pasted grid was trimmed to {rows} categories.",
            &[("rows", &CHART_MAX_CATEGORIES.to_string())],
        ))
    } else if cols {
        Some(crate::i18n::translate_with(
            "Pasted grid was trimmed to {cols} series.",
            &[("cols", &CHART_MAX_SERIES.to_string())],
        ))
    } else {
        None
    }
}

impl ChartDataEditor {
    /// Build an editor snapshot from a slide chart object.
    #[must_use]
    pub fn from_object(slide_id: String, object_id: String, kind: &ObjectKind) -> Option<Self> {
        let ObjectKind::Chart {
            chart_kind,
            categories,
            series,
            number_format,
            prefix,
            suffix,
            ..
        } = kind
        else {
            return None;
        };
        let cat_len = categories.len().min(CHART_MAX_CATEGORIES);
        let editable_series = series
            .iter()
            .take(CHART_MAX_SERIES)
            .map(|s: &ChartSeries| {
                let mut cells: Vec<String> = s
                    .values
                    .iter()
                    .take(cat_len)
                    .copied()
                    .map(format_num_for_cell)
                    .collect();
                cells.resize(cat_len, String::new());
                EditableSeries {
                    name: s.name.clone(),
                    color: s.color.clone(),
                    point_colors: s.point_colors.iter().take(cat_len).cloned().collect(),
                    cells,
                    rejected: vec![false; cat_len],
                }
            })
            .collect();
        Some(Self {
            course_epoch: 0,
            last_revision: 0,
            dirty: false,
            theme: Theme::default(),
            decimal_comma: false,
            slide_id,
            object_id,
            chart_kind: *chart_kind,
            number_format: *number_format,
            prefix: prefix.clone(),
            suffix: suffix.clone(),
            categories: categories.iter().take(cat_len).cloned().collect(),
            series: editable_series,
            paste_box_open: false,
            paste_text: String::new(),
            status_note: None,
        })
    }

    /// Write the numbers of the cells with a decimal comma, or with a point. Text that is
    /// no number stays as it is.
    fn write_numbers(&mut self, decimal_comma: bool) {
        let before = std::mem::replace(&mut self.decimal_comma, decimal_comma);
        for series in &mut self.series {
            for (index, cell) in series.cells.iter_mut().enumerate() {
                let refused = series.rejected.get(index).copied().unwrap_or(false);
                if !refused && let Ok(Some(value)) = read_cell(cell, before) {
                    *cell = write_cell(value, decimal_comma);
                }
            }
        }
    }

    /// True if a category or series label exceeds [`CHART_MAX_LABEL_BYTES`].
    #[must_use]
    pub fn label_too_long(label: &str) -> bool {
        label.len() > CHART_MAX_LABEL_BYTES
    }

    /// Count of category and series labels exceeding [`CHART_MAX_LABEL_BYTES`].
    #[must_use]
    pub fn too_long_label_count(&self) -> usize {
        self.categories
            .iter()
            .filter(|c| Self::label_too_long(c))
            .count()
            + self
                .series
                .iter()
                .filter(|s| Self::label_too_long(&s.name))
                .count()
    }

    /// True if every category and series label fits within [`CHART_MAX_LABEL_BYTES`].
    #[must_use]
    pub fn all_labels_valid(&self) -> bool {
        self.too_long_label_count() == 0
    }

    /// True if cell `(row, series_idx)` is invalid (rejected on paste or fails [`parse_cell`]).
    #[must_use]
    pub fn cell_is_invalid(&self, row: usize, series_idx: usize) -> bool {
        let Some(ser) = self.series.get(series_idx) else {
            return false;
        };
        if ser.rejected.get(row).copied().unwrap_or(false) {
            return true;
        }
        ser.cells
            .get(row)
            .is_some_and(|c| read_cell(c, self.decimal_comma).is_err())
    }

    /// True if every value cell parses as either blank (`None`) or a finite `f64`
    /// and is not flagged as rejected on paste.
    #[must_use]
    pub fn all_cells_valid(&self) -> bool {
        self.series
            .iter()
            .enumerate()
            .all(|(s_idx, s)| (0..s.cells.len()).all(|r_idx| !self.cell_is_invalid(r_idx, s_idx)))
    }

    /// True if both all value cells and all labels are valid for `chart.set_data`.
    #[must_use]
    pub fn can_apply(&self) -> bool {
        self.all_cells_valid() && self.all_labels_valid()
    }

    /// Count of invalid numeric cells currently in the grid.
    #[must_use]
    pub fn invalid_cell_count(&self) -> usize {
        self.series
            .iter()
            .enumerate()
            .flat_map(|(s_idx, s)| (0..s.cells.len()).map(move |r_idx| (r_idx, s_idx)))
            .filter(|&(r_idx, s_idx)| self.cell_is_invalid(r_idx, s_idx))
            .count()
    }

    /// Take updated chart metadata and colours from the model while keeping the
    /// author's edited categories, series names, and cell values.
    fn sync_colors_and_meta(&mut self, kind: &ObjectKind, theme: &Theme) {
        let ObjectKind::Chart {
            chart_kind,
            series,
            number_format,
            prefix,
            suffix,
            ..
        } = kind
        else {
            return;
        };
        self.theme = theme.clone();
        self.chart_kind = *chart_kind;
        self.number_format = *number_format;
        self.prefix = prefix.clone();
        self.suffix = suffix.clone();
        let cat_len = self.categories.len();
        for (i, dst) in self.series.iter_mut().enumerate() {
            if let Some(src) = series.get(i) {
                dst.color = src.color.clone();
                if !src.point_colors.is_empty() {
                    let mut pts: Vec<Option<Color>> =
                        src.point_colors.iter().take(cat_len).cloned().collect();
                    fill_point_colors(&mut pts, src.color.as_ref(), cat_len, theme);
                    dst.point_colors = pts;
                }
            }
        }
    }

    /// Apply a parsed spreadsheet grid, preserving existing series colours.
    pub fn apply_paste(&mut self, parsed: ParsedGrid, theme: &Theme) -> bool {
        if parsed.categories.is_empty() || parsed.series_names.is_empty() {
            self.status_note = Some(tl!("No rows found to paste").to_owned());
            return false;
        }
        self.theme = theme.clone();
        self.dirty = true;
        let cat_len = parsed.categories.len();
        let old_colors: Vec<Option<Color>> = self.series.iter().map(|s| s.color.clone()).collect();
        let old_points: Vec<Vec<Option<Color>>> =
            self.series.iter().map(|s| s.point_colors.clone()).collect();
        self.categories = parsed.categories;
        self.series = parsed
            .series_names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let mut cells = parsed.columns.get(i).cloned().unwrap_or_default();
                cells.resize(cat_len, String::new());
                let mut rejected = parsed.rejected.get(i).cloned().unwrap_or_default();
                rejected.resize(cat_len, false);
                // A new series takes its colour from the theme.
                let color = old_colors.get(i).cloned().flatten();
                let mut point_colors = old_points.get(i).cloned().unwrap_or_default();
                if !point_colors.is_empty() {
                    fill_point_colors(&mut point_colors, color.as_ref(), cat_len, theme);
                    point_colors.truncate(cat_len);
                }
                EditableSeries {
                    name,
                    color,
                    point_colors,
                    cells,
                    rejected,
                }
            })
            .collect();
        let decimal_comma = std::mem::take(&mut self.decimal_comma);
        self.write_numbers(decimal_comma);
        self.status_note = trimmed_note(parsed.truncated_rows, parsed.truncated_cols);
        true
    }

    /// Write copied cells into the grid from (`row`, `column`) on, where row 0 holds the
    /// series names and column 0 the category names. The grid grows up to the chart's
    /// limits; cells past them are left out and named in the note.
    pub fn paste_block(
        &mut self,
        row: usize,
        column: usize,
        text: &str,
        decimal_comma: bool,
        theme: &Theme,
    ) {
        let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
        // Blank rows keep their place, so only the line ends at the bottom go.
        let mut lines: Vec<Vec<String>> = Vec::new();
        if cleaned.contains('"') {
            lines = parse_delimited_records(&cleaned, Some('\t'));
        } else {
            for line in cleaned.trim_end_matches('\n').split('\n') {
                lines.push(line.split('\t').map(|c| c.trim().to_owned()).collect());
            }
        }
        let width = lines.iter().map(Vec::len).max().unwrap_or(0);
        let rows_wanted = row.saturating_add(lines.len()).saturating_sub(1);
        let series_wanted = column.saturating_add(width).saturating_sub(1);
        while self.categories.len() < rows_wanted && self.add_category(theme) {}
        while self.series.len() < series_wanted && self.add_series(theme) {}
        self.dirty = true;
        let values = lines.iter().enumerate().flat_map(|(r, line)| {
            line.iter()
                .enumerate()
                .filter(move |(c, _)| row + r > 0 && column + c > 0)
                .map(|(_, cell)| cell)
        });
        let decimal_comma_mode = reads_decimal_comma(values, decimal_comma);
        for (r, line) in lines.iter().enumerate() {
            for (c, cell) in line.iter().enumerate() {
                let at_row = row.saturating_add(r).checked_sub(1);
                let at_series = column.saturating_add(c).checked_sub(1);
                match (at_row, at_series) {
                    (None, None) => {}
                    (Some(at), None) => {
                        if let Some(name) = self.categories.get_mut(at) {
                            cell.clone_into(name);
                        }
                    }
                    (None, Some(at)) => {
                        if let Some(series) = self.series.get_mut(at) {
                            cell.clone_into(&mut series.name);
                        }
                    }
                    (Some(at), Some(in_series)) => {
                        let Some(series) = self.series.get_mut(in_series) else {
                            continue;
                        };
                        let (value, refused) = pasted_value(cell, decimal_comma_mode);
                        if let Some(slot) = series.cells.get_mut(at) {
                            *slot = match parse_cell(&value) {
                                Ok(Some(number)) if !refused && self.decimal_comma => {
                                    write_cell(number, true)
                                }
                                _ => value,
                            };
                        }
                        if let Some(flag) = series.rejected.get_mut(at) {
                            *flag = refused;
                        }
                    }
                }
            }
        }
        self.status_note = trimmed_note(
            rows_wanted > CHART_MAX_CATEGORIES,
            series_wanted > CHART_MAX_SERIES,
        );
    }

    /// The grid as tab-separated cells, to paste into a spreadsheet.
    fn to_tsv(&self, decimal_comma: bool) -> String {
        let series: Vec<ChartSeries> = self
            .series
            .iter()
            .map(|s| ChartSeries {
                name: s.name.clone(),
                values: s
                    .cells
                    .iter()
                    .map(|cell| read_cell(cell, self.decimal_comma).ok().flatten())
                    .collect(),
                color: s.color.clone(),
                point_colors: Vec::new(),
            })
            .collect();
        coursecraft_course::chart_data_to_tsv(&self.categories, &series, decimal_comma)
    }

    /// The field with the keyboard focus, as a row and a column with the names in row 0
    /// and column 0.
    fn focused_cell(&self, focused: egui::Id) -> Option<(usize, usize)> {
        let series = 0..self.series.len();
        if let Some(at) = series
            .clone()
            .find(|s| egui::Id::unique(("chart_ser_name", *s)) == focused)
        {
            return Some((0, at.saturating_add(1)));
        }
        (0..self.categories.len()).find_map(|row| {
            if egui::Id::unique(("chart_cat_name", row)) == focused {
                return Some((row.saturating_add(1), 0));
            }
            series
                .clone()
                .find(|s| egui::Id::unique(("chart_cell", row, *s)) == focused)
                .map(|s| (row.saturating_add(1), s.saturating_add(1)))
        })
    }

    /// Add one category row at the end (clamped at [`CHART_MAX_CATEGORIES`]).
    pub fn add_category(&mut self, theme: &Theme) -> bool {
        if self.categories.len() >= CHART_MAX_CATEGORIES {
            return false;
        }
        self.theme = theme.clone();
        self.dirty = true;
        let next_idx = self.categories.len();
        self.categories.push(default_category_name(next_idx));
        for s in &mut self.series {
            s.cells.push(String::new());
            s.rejected.resize(next_idx, false);
            s.rejected.push(false);
            if !s.point_colors.is_empty() || (s.color.is_some() && self.chart_kind.is_pie_like()) {
                fill_point_colors(&mut s.point_colors, s.color.as_ref(), next_idx, theme);
                s.point_colors.push(None);
            }
        }
        true
    }

    /// Delete category row `idx` (refuses when only 1 category remains).
    pub fn delete_category(&mut self, idx: usize) -> bool {
        let theme = self.theme.clone();
        self.delete_category_with_theme(idx, &theme)
    }

    /// Delete category row `idx`, filling partial slice colour lists with `theme` first.
    pub fn delete_category_with_theme(&mut self, idx: usize, theme: &Theme) -> bool {
        if self.categories.len() <= 1 || idx >= self.categories.len() {
            return false;
        }
        let old_len = self.categories.len();
        self.theme = theme.clone();
        self.dirty = true;
        self.categories.remove(idx);
        for s in &mut self.series {
            if idx < s.cells.len() {
                s.cells.remove(idx);
            }
            s.rejected.resize(old_len, false);
            if idx < s.rejected.len() {
                s.rejected.remove(idx);
            }
            if !s.point_colors.is_empty() {
                fill_point_colors(&mut s.point_colors, s.color.as_ref(), old_len, theme);
                if idx < s.point_colors.len() {
                    s.point_colors.remove(idx);
                }
            }
        }
        true
    }

    /// Move category row `idx` by `delta` (-1 = up, +1 = down), carrying slice colours along.
    pub fn move_category(&mut self, idx: usize, delta: isize) -> bool {
        let theme = self.theme.clone();
        self.move_category_with_theme(idx, delta, &theme)
    }

    /// Move category row `idx` by `delta`, filling partial slice colour lists with `theme` first.
    pub fn move_category_with_theme(&mut self, idx: usize, delta: isize, theme: &Theme) -> bool {
        let len = self.categories.len();
        let Ok(target) = usize::try_from(idx as isize + delta) else {
            return false;
        };
        if idx >= len || target >= len || idx == target {
            return false;
        }
        self.theme = theme.clone();
        self.dirty = true;
        self.categories.swap(idx, target);
        for s in &mut self.series {
            if idx < s.cells.len() && target < s.cells.len() {
                s.cells.swap(idx, target);
            }
            s.rejected.resize(len, false);
            if idx < s.rejected.len() && target < s.rejected.len() {
                s.rejected.swap(idx, target);
            }
            if !s.point_colors.is_empty() {
                fill_point_colors(&mut s.point_colors, s.color.as_ref(), len, theme);
                s.point_colors.swap(idx, target);
            }
        }
        true
    }

    /// Add one series column at the end (clamped at [`CHART_MAX_SERIES`]).
    pub fn add_series(&mut self, theme: &Theme) -> bool {
        if self.series.len() >= CHART_MAX_SERIES {
            return false;
        }
        self.theme = theme.clone();
        self.dirty = true;
        let next_idx = self.series.len();
        let cat_len = self.categories.len();
        self.series.push(EditableSeries {
            name: default_series_name(next_idx),
            color: None,
            point_colors: Vec::new(),
            cells: vec![String::new(); cat_len],
            rejected: vec![false; cat_len],
        });
        true
    }

    /// Delete series column `idx` (refuses when only 1 series remains).
    pub fn delete_series(&mut self, idx: usize) -> bool {
        if self.series.len() <= 1 || idx >= self.series.len() {
            return false;
        }
        self.dirty = true;
        self.series.remove(idx);
        true
    }

    /// Move series column `idx` by `delta` (-1 = left, +1 = right).
    pub fn move_series(&mut self, idx: usize, delta: isize) -> bool {
        let len = self.series.len();
        let Ok(target) = usize::try_from(idx as isize + delta) else {
            return false;
        };
        if idx >= len || target >= len || idx == target {
            return false;
        }
        self.dirty = true;
        self.series.swap(idx, target);
        true
    }

    /// Build the `chart.set_data` JSON payload if every cell and label is valid.
    #[must_use]
    pub fn to_command_params(&self) -> Option<serde_json::Value> {
        if !self.can_apply() {
            return None;
        }
        let cat_len = self.categories.len();
        let mut series_json = Vec::with_capacity(self.series.len());
        for s in &self.series {
            let mut values = Vec::with_capacity(cat_len);
            for i in 0..cat_len {
                let raw = s.cells.get(i).map(String::as_str).unwrap_or("");
                let v = read_cell(raw, self.decimal_comma).ok()?;
                values.push(v);
            }
            let mut obj = serde_json::Map::new();
            obj.insert("name".to_owned(), json!(s.name));
            obj.insert("values".to_owned(), json!(values));
            obj.insert("color".to_owned(), json!(color_param(s.color.as_ref())));
            if !s.point_colors.is_empty() {
                let mut pts = s.point_colors.clone();
                pts.truncate(cat_len);
                obj.insert("point_colors".to_owned(), json!(pts));
            }
            series_json.push(serde_json::Value::Object(obj));
        }
        Some(json!({
            "slide": self.slide_id,
            "object": self.object_id,
            "categories": self.categories,
            "series": series_json,
        }))
    }
}

/// Build an open [`ChartDataEditor`] for `object`, enforcing state-edit and lock gates.
pub(crate) fn open_state(
    course_epoch: u64,
    revision: u64,
    course: &coursecraft_course::Course,
    state_edit_locked: bool,
    slide_id: String,
    object: &coursecraft_course::Object,
) -> Result<Option<ChartDataEditor>, &'static str> {
    if state_edit_locked {
        return Err(crate::STATE_LOCK_TOOLTIP);
    }
    if object.locked {
        return Err("Unlock the object first");
    }
    Ok(
        ChartDataEditor::from_object(slide_id, object.id.clone(), &object.kind).map(|mut state| {
            state.course_epoch = course_epoch;
            state.last_revision = revision;
            state.theme = course.theme.clone();
            state.write_numbers(crate::properties::decimal_comma(course));
            state
        }),
    )
}

/// Open the Chart Data Grid modal for a specific chart object.
pub fn open(editor: &mut Editor, slide_id: &str, object_id: &str) {
    let state_edit_locked = editor.editing_custom_state().is_some();
    if state_edit_locked {
        editor.set_status(tl!(crate::STATE_LOCK_TOOLTIP));
        return;
    }
    let Some(slide) = editor.session.course.slide(slide_id) else {
        return;
    };
    let Some((object, _)) = slide.object(object_id) else {
        return;
    };
    match open_state(
        editor.course_epoch(),
        editor.session.revision,
        &editor.session.course,
        state_edit_locked,
        slide_id.to_owned(),
        object,
    ) {
        Ok(Some(state)) => editor.ui.chart_data = Some(state),
        Ok(None) => {}
        Err(reason) => editor.set_status(tl!(reason)),
    }
}

/// Open the Chart Data Grid modal for the currently selected chart object.
pub fn open_selected(editor: &mut Editor) {
    let slide_id = editor.selection.slide.clone();
    let Some(object_id) = editor.selection.object.clone() else {
        return;
    };
    if editor.selection.is_multi() {
        return;
    }
    open(editor, &slide_id, &object_id);
}

fn format_affix_badge(
    number_format: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
    marks: coursecraft_course::ChartNumberMarks,
) -> String {
    let sample = match number_format {
        ChartNumberFormat::Auto => 1234.5,
        ChartNumberFormat::Integer => 1234.0,
        ChartNumberFormat::Decimal => 1234.5,
        ChartNumberFormat::Percent => 75.0,
    };
    coursecraft_course::format_chart_value_in(sample, number_format, prefix, suffix, marks)
}

/// The name screen readers say for a field of the grid.
pub(crate) fn name_field(ui: &egui::Ui, field: &egui::Response, name: String) {
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(name));
}

fn mark_error_stroke(ui: &egui::Ui, rect: egui::Rect, p: &coursecraft_render::Palette) {
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM as u8),
        Stroke::new(1.5, p.danger),
        StrokeKind::Outside,
    );
}

/// Show the floating Chart Data Grid modal when open.
pub fn show_window(editor: &mut Editor, ctx: &egui::Context) {
    let Some(mut state) = editor.ui.chart_data.take() else {
        return;
    };

    // The grid belongs to one chart in one open course.
    if !editor.has_loaded_course() {
        editor.set_status(tl!(
            "The chart data grid was closed because the course was closed."
        ));
        return;
    }
    if state.course_epoch != editor.course_epoch() {
        editor.set_status(tl!(
            "The chart data grid was closed because the course changed."
        ));
        return;
    }

    let current_rev = editor.session.revision;
    let theme = editor.session.course.theme.clone();
    let target_info = editor
        .session
        .course
        .slide(&state.slide_id)
        .and_then(|slide| slide.object(&state.object_id))
        .and_then(|(obj, _)| {
            matches!(obj.kind, ObjectKind::Chart { .. }).then(|| (obj.locked, obj.kind.clone()))
        });

    let Some((object_locked, model_kind)) = target_info else {
        editor.set_status(tl!(
            "The chart data grid was closed because the chart is no longer there."
        ));
        return;
    };

    // Sync when the chart changed elsewhere (including undo/redo).
    if current_rev != state.last_revision {
        if !state.dirty {
            if let Some(mut refreshed) = ChartDataEditor::from_object(
                state.slide_id.clone(),
                state.object_id.clone(),
                &model_kind,
            ) {
                refreshed.course_epoch = state.course_epoch;
                refreshed.last_revision = current_rev;
                refreshed.theme = theme.clone();
                refreshed.paste_box_open = state.paste_box_open;
                refreshed.paste_text = state.paste_text;
                refreshed.write_numbers(state.decimal_comma);
                state = refreshed;
            }
        } else {
            state.sync_colors_and_meta(&model_kind, &theme);
            state.last_revision = current_rev;
        }
    }

    let state_edit_locked = editor.editing_custom_state().is_some();
    let edit_blocked = object_locked || state_edit_locked;
    let blocked_reason = if state_edit_locked {
        tl!(crate::STATE_LOCK_TOOLTIP)
    } else {
        tl!("Unlock the object first")
    };

    let mut keep_open = true;
    let mut apply_params: Option<serde_json::Value> = None;

    // Several cells pasted into one field of the grid spread from there on. The field
    // itself must not see them.
    let decimal_comma = state.decimal_comma;
    if !edit_blocked
        && let Some((row, column)) = ctx
            .memory(egui::Memory::focused)
            .and_then(|id| state.focused_cell(id))
        && let Some(text) = ctx.input_mut(|input| {
            let at = input
                .events
                .iter()
                .position(|ev| matches!(ev, egui::Event::Paste(text) if is_block(text)))?;
            match input.events.remove(at) {
                egui::Event::Paste(text) => Some(text),
                _ => None,
            }
        })
    {
        state.paste_block(row, column, &text, decimal_comma, &theme);
    }

    // Paste shortcut when no TextEdit inside the grid is holding focus.
    if !edit_blocked && !ctx.egui_wants_keyboard_input() {
        let pasted = ctx.input(|input| {
            input.events.iter().find_map(|ev| match ev {
                egui::Event::Paste(text) if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            let parsed = parse_spreadsheet_paste_in(&text, decimal_comma);
            state.apply_paste(parsed, &theme);
        }
    }

    // The colours on the slide, for automatic ones too.
    let own_colors: Vec<Option<Color>> = state.series.iter().map(|s| s.color.clone()).collect();
    let background = match &model_kind {
        ObjectKind::Chart { background, .. } => background.as_ref(),
        _ => None,
    };
    let course = &editor.session.course;
    let ground = course
        .slide(&state.slide_id)
        .and_then(|slide| coursecraft_render::chart_ground(course, slide, background));
    let swatches = coursecraft_course::chart_colors_on(&theme, &own_colors, ground);

    let p = palette(ctx);
    let rtl = crate::i18n::is_rtl();
    let focus_temp_id = egui::Id::unique("chart_data_pending_focus");
    let mut pending_focus: Option<egui::Id> =
        ctx.data_mut(|d| d.remove_temp::<Option<egui::Id>>(focus_temp_id).flatten());

    let mut dialog_open = true;
    let _ = Dialog::new(tl!("Chart data"), egui::Id::unique("chart_data_dialog"))
        .open(&mut dialog_open)
        .default_size(vec2(720.0, 700.0))
        .resizable(true)
        .fills()
        .show_with_footer(ctx, |d| {
            d.body(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if edit_blocked {
                    ui.label(
                        egui::RichText::new(blocked_reason)
                            .size(SIZE_SMALL)
                            .color(p.text_secondary),
                    );
                    ui.add_space(4.0);
                }

                ui.add_enabled_ui(!edit_blocked, |ui| {
                    // Toolbar row: add category, add series, paste, format hint.
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        let can_add_cat = state.categories.len() < CHART_MAX_CATEGORIES;
                        if ui
                            .add_enabled(can_add_cat, egui::Button::new(tl!("Add category")))
                            .on_disabled_hover_text(if edit_blocked {
                                blocked_reason
                            } else {
                                tl!("Maximum number of categories reached")
                            })
                            .clicked()
                        {
                            state.add_category(&theme);
                        }
                        let can_add_series = state.series.len() < CHART_MAX_SERIES;
                        if ui
                            .add_enabled(can_add_series, egui::Button::new(tl!("Add series")))
                            .on_disabled_hover_text(if edit_blocked {
                                blocked_reason
                            } else {
                                tl!("Maximum number of series reached")
                            })
                            .clicked()
                        {
                            state.add_series(&theme);
                        }
                        if ui
                            .button(tl!("Paste from spreadsheet"))
                            .on_hover_text(tl!(
                                "Paste tab- or comma-separated data from a spreadsheet"
                            ))
                            .clicked()
                        {
                            state.paste_box_open = !state.paste_box_open;
                        }
                        if ui
                            .add_enabled(
                                state.all_cells_valid(),
                                egui::Button::new(tl!("Copy data")),
                            )
                            .on_hover_text(tl!("Copy the table to paste it into a spreadsheet"))
                            .on_disabled_hover_text(tl!(
                                "The cells marked in red are not numbers. Leave a cell blank for a gap."
                            ))
                            .clicked()
                        {
                            ui.ctx().copy_text(state.to_tsv(decimal_comma));
                        }
                        let badge = format_affix_badge(
                            state.number_format,
                            state.prefix.as_deref(),
                            state.suffix.as_deref(),
                            coursecraft_course::ChartNumberMarks::of(
                                editor.session.course.slides_language(),
                            ),
                        );
                        ui.label(
                            egui::RichText::new(badge)
                                .size(SIZE_SMALL)
                                .color(p.text_secondary),
                        )
                        .on_hover_text(tl!("How values appear on the chart"));
                    });

                    if state.paste_box_open {
                        let compact = ui.available_height() < 380.0;
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(
                                egui::RichText::new(tl!(
                                    "Paste tab-separated or CSV rows below, then choose Replace grid"
                                ))
                                .size(SIZE_SMALL)
                                .color(p.text_secondary),
                            );
                            crate::widgets::text_field(
                                ui,
                                TextEdit::multiline(&mut state.paste_text)
                                    .desired_rows(if compact { 2 } else { 3 })
                                    .desired_width(f32::INFINITY)
                                    .id_salt("chart_data_paste_input"),
                            );
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), 0.0),
                                crate::i18n::row_layout().with_main_wrap(true),
                                |ui| {
                                    let can_replace = !state.paste_text.trim().is_empty();
                                    if ui
                                        .add_enabled(
                                            can_replace,
                                            egui::Button::new(tl!("Replace grid")),
                                        )
                                        .on_disabled_hover_text(tl!("Paste spreadsheet data first"))
                                        .clicked()
                                    {
                                        let parsed = parse_spreadsheet_paste_in(
                                            &state.paste_text,
                                            decimal_comma,
                                        );
                                        if state.apply_paste(parsed, &theme) {
                                            state.paste_text.clear();
                                            state.paste_box_open = false;
                                        }
                                    }
                                    if ui.button(tl!("Close")).clicked() {
                                        state.paste_box_open = false;
                                    }
                                },
                            );
                        });
                    }

                    // Keep inline errors and status messages above the scrolling grid so they
                    // remain visible even on small windows or when the paste box is open.
                    let small_lh = coursecraft_render::ui_line_height(ui.ctx(), SIZE_SMALL);
                    let invalid = state.invalid_cell_count();
                    let too_long = state.too_long_label_count();
                    if invalid > 0 {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(tl!(
                                    "The cells marked in red are not numbers. Leave a cell blank for a gap."
                                ))
                                .size(SIZE_SMALL)
                                .color(p.danger)
                                .line_height(small_lh),
                            )
                            .wrap(),
                        );
                    }
                    if too_long > 0 {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(tl!(
                                    "The labels marked in red are too long. Shorten them before applying."
                                ))
                                .size(SIZE_SMALL)
                                .color(p.danger)
                                .line_height(small_lh),
                            )
                            .wrap(),
                        );
                    }
                    if invalid == 0
                        && too_long == 0
                        && let Some(note) = &state.status_note
                    {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(note)
                                    .size(SIZE_SMALL)
                                    .color(p.text_secondary)
                                    .line_height(small_lh),
                            )
                            .wrap(),
                        );
                    }

                    // Grid rows (plain horizontal rows avoid egui::Grid's RTL panic).
                    let mut move_cat: Option<(usize, isize)> = None;
                    let mut del_cat: Option<usize> = None;
                    let mut move_ser: Option<(usize, isize)> = None;
                    let mut del_ser: Option<usize> = None;
                    let mut next_focus: Option<egui::Id> = None;
                    let can_del_cat = state.categories.len() > 1;
                    let can_del_ser = state.series.len() > 1;
                    let series_count = state.series.len();
                    let cat_count = state.categories.len();
                    let arrow_prev = crate::i18n::mirror_icon(Icon::ArrowLeft);
                    let arrow_next = crate::i18n::mirror_icon(Icon::ArrowRight);
                    let too_long_tip = tl!("This label is too long");

                    ScrollArea::both()
                        .id_salt("chart_data_grid_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // `add_space(4.0)` below supplies the row gap; drop Dialog's
                            // extra ROW_GAP so rows stay compact.
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let row_h = CONTROL_COMPACT;
                            let total_w = ROW_CTRL_W
                                + COL_GAP
                                + MIN_CAT_COL_W
                                + series_count as f32 * (COL_GAP + MIN_VAL_COL_W);

                            let cell_rect = |row_rect: egui::Rect, col_x: f32, col_w: f32| {
                                let x = if rtl {
                                    row_rect.right() - col_x - col_w
                                } else {
                                    row_rect.left() + col_x
                                };
                                egui::Rect::from_min_size(
                                    egui::pos2(x, row_rect.top()),
                                    vec2(col_w, row_h),
                                )
                            };
                            let series_x = |s_idx: usize| {
                                ROW_CTRL_W
                                    + COL_GAP
                                    + MIN_CAT_COL_W
                                    + COL_GAP
                                    + s_idx as f32 * (MIN_VAL_COL_W + COL_GAP)
                            };
                            let cat_x = ROW_CTRL_W + COL_GAP;
                            let ctrl_x = 0.0_f32;

                            // Pre-allocate all row rects so Tab visits all cells FIRST,
                            // and series/row action buttons come AFTER the cells.
                            let (ctrl_row, _) =
                                ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::hover());
                            ui.add_space(4.0);
                            let (hdr_row, _) =
                                ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::hover());
                            ui.add_space(4.0);
                            let mut data_rows = Vec::with_capacity(cat_count);
                            for _ in 0..cat_count {
                                let (data_row, _) = ui.allocate_exact_size(
                                    vec2(total_w, row_h),
                                    egui::Sense::hover(),
                                );
                                data_rows.push(data_row);
                                ui.add_space(4.0);
                            }

                            // 1. Series header name cells (first in Tab order).
                            let cat_hdr_rect = cell_rect(hdr_row, cat_x, MIN_CAT_COL_W);
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(cat_hdr_rect)
                                    .layout(crate::i18n::row_layout()),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(tl!("Category"))
                                            .strong()
                                            .color(p.text_secondary),
                                    );
                                },
                            );
                            for (s_idx, ser) in state.series.iter_mut().enumerate() {
                                let rect = cell_rect(hdr_row, series_x(s_idx), MIN_VAL_COL_W);
                                let too_long = ChartDataEditor::label_too_long(&ser.name);
                                let field_id = egui::Id::unique(("chart_ser_name", s_idx));
                                ui.scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(rect)
                                        .layout(crate::i18n::row_layout()),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let swatch = swatches
                                            .get(s_idx)
                                            .and_then(coursecraft_render::parse_color)
                                            .unwrap_or(p.accent);
                                        let (sr, _) = ui.allocate_exact_size(
                                            vec2(10.0, 10.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter()
                                            .rect_filled(sr, CornerRadius::same(2), swatch);
                                        let w = ui.available_width().max(40.0);
                                        let resp = crate::widgets::text_field_sized(
                                            ui,
                                            vec2(w, row_h),
                                            TextEdit::singleline(&mut ser.name)
                                                .id(field_id)
                                                .desired_width(w),
                                        );
                                        name_field(
                                            ui,
                                            &resp,
                                            crate::i18n::translate_with(
                                                "Name of series {number}",
                                                &[("number", &(s_idx + 1).to_string())],
                                            ),
                                        );
                                        if resp.changed() {
                                            state.dirty = true;
                                        }
                                        if resp.gained_focus() {
                                            resp.scroll_to_me(None);
                                        }
                                        if too_long {
                                            mark_error_stroke(ui, resp.rect, &p);
                                            resp.on_hover_text(too_long_tip);
                                        }
                                    },
                                );
                            }

                            // 2. Category name and value cells (next in Tab order).
                            for (r_idx, data_row) in data_rows.iter().copied().enumerate() {
                                if let Some(cat) = state.categories.get_mut(r_idx) {
                                    let rect = cell_rect(data_row, cat_x, MIN_CAT_COL_W);
                                    let too_long = ChartDataEditor::label_too_long(cat);
                                    let field_id = egui::Id::unique(("chart_cat_name", r_idx));
                                    ui.scope_builder(
                                        egui::UiBuilder::new().max_rect(rect),
                                        |ui| {
                                            let resp = crate::widgets::text_field_sized(
                                                ui,
                                                vec2(MIN_CAT_COL_W, row_h),
                                                TextEdit::singleline(cat)
                                                    .id(field_id)
                                                    .desired_width(MIN_CAT_COL_W),
                                            );
                                            name_field(
                                                ui,
                                                &resp,
                                                crate::i18n::translate_with(
                                                    "Name of category {number}",
                                                    &[("number", &(r_idx + 1).to_string())],
                                                ),
                                            );
                                            if resp.changed() {
                                                state.dirty = true;
                                            }
                                            if pending_focus == Some(field_id) {
                                                resp.request_focus();
                                                resp.scroll_to_me(None);
                                                pending_focus = None;
                                            } else if resp.gained_focus() {
                                                resp.scroll_to_me(None);
                                            }
                                            if resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                            {
                                                let shift = ui.input(|i| i.modifiers.shift);
                                                if shift && r_idx > 0 {
                                                    next_focus = Some(egui::Id::unique((
                                                        "chart_cat_name",
                                                        r_idx - 1,
                                                    )));
                                                } else if !shift && r_idx + 1 < cat_count {
                                                    next_focus = Some(egui::Id::unique((
                                                        "chart_cat_name",
                                                        r_idx + 1,
                                                    )));
                                                }
                                            }
                                            if too_long {
                                                mark_error_stroke(ui, resp.rect, &p);
                                                resp.on_hover_text(too_long_tip);
                                            }
                                        },
                                    );
                                }

                                for (s_idx, ser) in state.series.iter_mut().enumerate() {
                                    if let Some(cell) = ser.cells.get_mut(r_idx) {
                                        let rect =
                                            cell_rect(data_row, series_x(s_idx), MIN_VAL_COL_W);
                                        let rejected_flag =
                                            ser.rejected.get(r_idx).copied().unwrap_or(false);
                                        let valid = !rejected_flag && read_cell(cell.as_str(), decimal_comma).is_ok();
                                        let align = if rtl {
                                            egui::Align2::LEFT_CENTER
                                        } else {
                                            egui::Align2::RIGHT_CENTER
                                        };
                                        let field_id =
                                            egui::Id::unique(("chart_cell", r_idx, s_idx));
                                        ui.scope_builder(
                                            egui::UiBuilder::new().max_rect(rect),
                                            |ui| {
                                                let resp = crate::widgets::text_field_sized(
                                                    ui,
                                                    vec2(MIN_VAL_COL_W, row_h),
                                                    TextEdit::singleline(cell)
                                                        .align(align)
                                                        .hint_text(crate::widgets::hint_text(
                                                            ui, "—",
                                                        ))
                                                        .id(field_id)
                                                        .desired_width(MIN_VAL_COL_W),
                                                );
                                                name_field(
                                                    ui,
                                                    &resp,
                                                    crate::i18n::translate_with(
                                                        "Value of category {category}, series {series}",
                                                        &[
                                                            ("category", &(r_idx + 1).to_string()),
                                                            ("series", &(s_idx + 1).to_string()),
                                                        ],
                                                    ),
                                                );
                                                if resp.changed() {
                                                    state.dirty = true;
                                                    if let Some(flag) =
                                                        ser.rejected.get_mut(r_idx)
                                                    {
                                                        *flag = false;
                                                    }
                                                }
                                                if pending_focus == Some(field_id) {
                                                    resp.request_focus();
                                                    resp.scroll_to_me(None);
                                                    pending_focus = None;
                                                } else if resp.gained_focus() {
                                                    resp.scroll_to_me(None);
                                                }
                                                if resp.lost_focus()
                                                    && ui.input(|i| {
                                                        i.key_pressed(egui::Key::Enter)
                                                    })
                                                {
                                                    let shift = ui.input(|i| i.modifiers.shift);
                                                    if shift && r_idx > 0 {
                                                        next_focus = Some(egui::Id::unique((
                                                            "chart_cell",
                                                            r_idx - 1,
                                                            s_idx,
                                                        )));
                                                    } else if !shift && r_idx + 1 < cat_count {
                                                        next_focus = Some(egui::Id::unique((
                                                            "chart_cell",
                                                            r_idx + 1,
                                                            s_idx,
                                                        )));
                                                    }
                                                }
                                                if !valid {
                                                    mark_error_stroke(ui, resp.rect, &p);
                                                    resp.on_hover_text(tl!(
                                                        "Enter a number or leave blank for a gap"
                                                    ));
                                                }
                                            },
                                        );
                                    }
                                }
                            }

                            // 3. Series column buttons (visually above headers, after cells in Tab order).
                            for s_idx in 0..series_count {
                                let rect = cell_rect(ctrl_row, series_x(s_idx), MIN_VAL_COL_W);
                                ui.scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(rect)
                                        .layout(crate::i18n::row_layout()),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if crate::widgets::icon_button_enabled(
                                            ui,
                                            arrow_prev,
                                            s_idx > 0,
                                            tl!("Move series earlier"),
                                        )
                                        .clicked()
                                        {
                                            move_ser = Some((s_idx, -1));
                                        }
                                        if crate::widgets::icon_button_enabled(
                                            ui,
                                            arrow_next,
                                            s_idx + 1 < series_count,
                                            tl!("Move series later"),
                                        )
                                        .clicked()
                                        {
                                            move_ser = Some((s_idx, 1));
                                        }
                                        if crate::widgets::icon_button_enabled_reason(
                                            ui,
                                            Icon::Trash,
                                            can_del_ser,
                                            tl!("Delete series"),
                                            tl!("A chart must have at least one series"),
                                        )
                                        .clicked()
                                        {
                                            del_ser = Some(s_idx);
                                        }
                                    },
                                );
                            }

                            // 4. Category row buttons (visually beside each row, last in Tab order).
                            for (r_idx, data_row) in data_rows.iter().copied().enumerate() {
                                let r_ctrl_rect = cell_rect(data_row, ctrl_x, ROW_CTRL_W);
                                ui.scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(r_ctrl_rect)
                                        .layout(crate::i18n::row_layout()),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if crate::widgets::icon_button_enabled(
                                            ui,
                                            Icon::ArrowUp,
                                            r_idx > 0,
                                            tl!("Move category up"),
                                        )
                                        .clicked()
                                        {
                                            move_cat = Some((r_idx, -1));
                                        }
                                        if crate::widgets::icon_button_enabled(
                                            ui,
                                            Icon::ArrowDown,
                                            r_idx + 1 < cat_count,
                                            tl!("Move category down"),
                                        )
                                        .clicked()
                                        {
                                            move_cat = Some((r_idx, 1));
                                        }
                                        if crate::widgets::icon_button_enabled_reason(
                                            ui,
                                            Icon::Trash,
                                            can_del_cat,
                                            tl!("Delete category"),
                                            tl!("A chart must have at least one category"),
                                        )
                                        .clicked()
                                        {
                                            del_cat = Some(r_idx);
                                        }
                                    },
                                );
                            }
                        });

                    if let Some(target_id) = next_focus {
                        ctx.memory_mut(|m| m.request_focus(target_id));
                        ctx.data_mut(|d| d.insert_temp(focus_temp_id, Some(target_id)));
                    }

                    if let Some((idx, delta)) = move_cat {
                        state.move_category_with_theme(idx, delta, &theme);
                    } else if let Some(idx) = del_cat {
                        state.delete_category_with_theme(idx, &theme);
                    } else if let Some((idx, delta)) = move_ser {
                        state.move_series(idx, delta);
                    } else if let Some(idx) = del_ser {
                        state.delete_series(idx);
                    }
                });
            });

            let valid_cells = state.all_cells_valid();
            let valid_labels = state.all_labels_valid();
            let can_apply = !edit_blocked && valid_cells && valid_labels;
            let disabled_reason = if edit_blocked {
                blocked_reason
            } else if !valid_cells {
                tl!("Fix invalid numbers before applying")
            } else {
                tl!("Shorten labels that are too long before applying")
            };
            match d.actions(Actions::new().cancel(tl!("Cancel")).primary_enabled(
                tl!("Apply"),
                can_apply,
                disabled_reason,
            )) {
                Some(Action::Primary) if can_apply => {
                    apply_params = state.to_command_params();
                }
                Some(Action::Cancel) => keep_open = false,
                _ => {}
            }
        });

    if !dialog_open {
        keep_open = false;
    }
    if let Some(params) = apply_params {
        let unchanged = editor
            .session
            .course
            .slide(&state.slide_id)
            .and_then(|s| s.object(&state.object_id))
            .is_some_and(|(obj, _)| chart_data_matches_object(&obj.kind, &params));
        if unchanged || editor.run("chart.set_data", params).is_some() {
            editor.ui.chart_data = None;
        } else {
            state.status_note = Some(
                editor
                    .ui
                    .last_error
                    .as_ref()
                    .map(|(msg, _)| msg.clone())
                    .unwrap_or_else(|| tl!("Could not apply chart data.").to_owned()),
            );
            editor.ui.chart_data = Some(state);
        }
    } else if keep_open {
        editor.ui.chart_data = Some(state);
    } else {
        editor.ui.chart_data = None;
    }
}

/// The colour of a series as `chart.set_data` takes it.
fn color_param(color: Option<&Color>) -> &str {
    color.map_or("auto", |color| color.0.as_str())
}

fn chart_data_matches_object(kind: &ObjectKind, params: &serde_json::Value) -> bool {
    let ObjectKind::Chart {
        categories, series, ..
    } = kind
    else {
        return false;
    };
    let Some(p_cats) = params
        .get("categories")
        .and_then(serde_json::Value::as_array)
    else {
        return false;
    };
    if p_cats.len() != categories.len()
        || p_cats
            .iter()
            .zip(categories)
            .any(|(v, c)| v.as_str() != Some(c.as_str()))
    {
        return false;
    }
    let Some(p_series) = params.get("series").and_then(serde_json::Value::as_array) else {
        return false;
    };
    if p_series.len() != series.len() {
        return false;
    }
    for (ps, s) in p_series.iter().zip(series) {
        if ps.get("name").and_then(serde_json::Value::as_str) != Some(s.name.as_str()) {
            return false;
        }
        if ps.get("color").and_then(serde_json::Value::as_str)
            != Some(color_param(s.color.as_ref()))
        {
            return false;
        }
        let Some(p_vals) = ps.get("values").and_then(serde_json::Value::as_array) else {
            return false;
        };
        if p_vals.len() != s.values.len() {
            return false;
        }
        for (pv, sv) in p_vals.iter().zip(&s.values) {
            let parsed = if pv.is_null() { None } else { pv.as_f64() };
            match (parsed, *sv) {
                (None, None) => {}
                (Some(a), Some(b)) if a == b => {}
                _ => return false,
            }
        }
        let p_pts: Vec<Option<&str>> = ps
            .get("point_colors")
            .and_then(serde_json::Value::as_array)
            .map(|arr| arr.iter().map(serde_json::Value::as_str).collect())
            .unwrap_or_default();
        if p_pts.len() != s.point_colors.len()
            || p_pts
                .iter()
                .zip(&s.point_colors)
                .any(|(a, b)| *a != b.as_ref().map(|c| c.0.as_str()))
        {
            return false;
        }
    }
    true
}
