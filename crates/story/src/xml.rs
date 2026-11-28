//! Small helpers over `craft_xml` for the census and the model: bounded parsing, the nil
//! GUID and ISO 8601 durations. The importer reads through the model (`import::values`).

use craft_xml::{El, Options};

/// The all-zero GUID: "no reference".
pub(crate) const NIL_GUID: &str = "00000000-0000-0000-0000-000000000000";

/// Parse one XML document (a part or an escaped inner document) by local names,
/// with craft-xml's default node, depth and attribute limits.
pub(crate) fn parse(bytes: &[u8]) -> Result<El, String> {
    Options::local().parse(bytes).map_err(|e| e.to_string())
}

/// Milliseconds from an ISO 8601 duration such as `PT0.75S`, `PT1M30S` or `PT1H`.
pub(crate) fn iso_duration_ms(text: &str) -> Option<u32> {
    let rest = text.trim().strip_prefix("PT")?;
    let mut total = 0.0f64;
    let mut number = String::new();
    for c in rest.chars() {
        match c {
            '0'..='9' | '.' => number.push(c),
            'H' | 'M' | 'S' => {
                let v: f64 = number.parse().ok()?;
                number.clear();
                let unit = match c {
                    'H' => 3_600_000.0,
                    'M' => 60_000.0,
                    _ => 1_000.0,
                };
                total += v * unit;
            }
            _ => return None,
        }
    }
    if !number.is_empty() || !total.is_finite() || total < 0.0 {
        return None;
    }
    Some(total.min(f64::from(u32::MAX)).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::iso_duration_ms;

    #[test]
    fn iso_durations_read_as_milliseconds() {
        assert_eq!(iso_duration_ms("PT0.75S"), Some(750));
        assert_eq!(iso_duration_ms("PT1H"), Some(3_600_000));
        assert_eq!(iso_duration_ms("PT1M30S"), Some(90_000));
        assert_eq!(iso_duration_ms("PT0S"), Some(0));
        assert_eq!(iso_duration_ms("5s"), None);
        assert_eq!(iso_duration_ms("PT1.2.3S"), None);
    }
}
