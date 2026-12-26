//! Number formats of `%name:format%` text references (`docs/spec/triggers.md` › Text
//! references).

use coursecraft_course::{Value, round_decimals};

/// Most decimals, and most digits of zero padding, a format may ask for.
const MAX_FORMAT_DIGITS: usize = 10;

/// A parsed number pattern: `,` for thousands separators, then zeros for the fewest whole
/// digits, then `.` and one zero for each decimal.
struct Pattern {
    grouped: bool,
    /// `None` for `,` alone, which keeps the plain decimals.
    digits: Option<Digits>,
}

struct Digits {
    whole: usize,
    decimals: usize,
}

fn parse_pattern(format: &str) -> Option<Pattern> {
    let (grouped, rest) = match format.strip_prefix(',') {
        Some(rest) => (true, rest),
        None => (false, format),
    };
    if rest.is_empty() {
        return grouped.then_some(Pattern {
            grouped,
            digits: None,
        });
    }
    let (whole, decimals) = match rest.split_once('.') {
        Some((_, "")) => return None,
        Some((whole, decimals)) => (whole, decimals),
        None => (rest, ""),
    };
    let zeros = |s: &str| s.len() <= MAX_FORMAT_DIGITS && s.bytes().all(|b| b == b'0');
    (!whole.is_empty() && zeros(whole) && zeros(decimals)).then_some(Pattern {
        grouped,
        digits: Some(Digits {
            whole: whole.len(),
            decimals: decimals.len(),
        }),
    })
}

/// Put `,` between each group of three digits.
fn group_thousands(whole: &str) -> String {
    let mut out = String::with_capacity(whole.len().saturating_add(whole.len() / 3));
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && whole.len().saturating_sub(index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Milliseconds as minutes and seconds, whole seconds only. Minutes run past 59.
fn minutes_seconds(ms: f64) -> String {
    // 2^53 ms is far past any clock, and still exact.
    let limit = coursecraft_course::RANDOM_BOUND_LIMIT;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let seconds = ms.abs().min(limit) as u64 / 1000;
    let sign = if ms < 0.0 && seconds > 0 { "-" } else { "" };
    format!("{sign}{:02}:{:02}", seconds / 60, seconds % 60)
}

/// `value` as `format` asks, or `None` when the format is not one the player knows or the
/// value is not a finite number: the reference then shows the plain value.
pub(crate) fn format_number(value: &Value, format: &str) -> Option<String> {
    let Value::Number(n) = value else {
        return None;
    };
    if !n.is_finite() {
        return None;
    }
    if format == "mm:ss" {
        return Some(minutes_seconds(*n));
    }
    let pattern = parse_pattern(format)?;
    let text = match &pattern.digits {
        None => crate::format_display_value(value),
        Some(digits) => {
            let decimals = digits.decimals;
            let rounded = round_decimals(*n, u8::try_from(decimals).unwrap_or(u8::MAX));
            format!("{rounded:.decimals$}")
        }
    };
    let negative = text.starts_with('-') && text.bytes().any(|b| (b'1'..=b'9').contains(&b));
    let unsigned = text.trim_start_matches('-');
    let (whole, decimals) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let width = pattern.digits.as_ref().map_or(1, |digits| digits.whole);
    let mut whole = format!("{whole:0>width$}");
    if pattern.grouped {
        whole = group_thousands(&whole);
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&whole);
    if !decimals.is_empty() {
        out.push('.');
        out.push_str(decimals);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(n: f64, format: &str) -> Option<String> {
        format_number(&Value::Number(n), format)
    }

    #[test]
    fn known_formats() {
        for (n, format, expected) in [
            (3.0, "0.00", "3.00"),
            (0.125, "0.00", "0.13"),
            (-0.001, "0.00", "0.00"),
            (-1.5, "0.0", "-1.5"),
            (2.5, "0", "3"),
            (1_234_567.891, ",", "1,234,567.89"),
            (999.0, ",", "999"),
            (-1000.0, ",0.00", "-1,000.00"),
            (7.0, "000", "007"),
            (1234.0, "000", "1234"),
            (-7.0, "000", "-007"),
            (75_999.0, "mm:ss", "01:15"),
            (3_600_000.0, "mm:ss", "60:00"),
            (-5_000.0, "mm:ss", "-00:05"),
            (-500.0, "mm:ss", "00:00"),
        ] {
            assert_eq!(shown(n, format).as_deref(), Some(expected), "{n} {format}");
        }
    }

    #[test]
    fn unknown_formats_and_other_values_are_left_to_the_plain_form() {
        for format in ["", "0.", ".0", "0,0", "abc", "ss", "0.000000000000", "1"] {
            assert_eq!(shown(5.0, format), None, "{format}");
        }
        assert_eq!(shown(f64::NAN, "0.00"), None);
        assert_eq!(format_number(&Value::Text("5".into()), "0.00"), None);
        assert_eq!(format_number(&Value::Bool(true), ","), None);
        // The largest numbers format without failing.
        assert!(shown(f64::MAX, ",0.00").is_some());
        assert!(shown(f64::MAX, "mm:ss").is_some());
    }
}
