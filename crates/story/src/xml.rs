//! Small helpers over `craft_xml` for the `.story` vocabulary: bounded parsing,
//! sentinel-aware numbers and GUID references.

use craft_xml::{El, Options};

/// The all-zero GUID: "no reference".
pub(crate) const NIL_GUID: &str = "00000000-0000-0000-0000-000000000000";

/// Parse one XML document (a part or an escaped inner document) by local names,
/// with craft-xml's default node, depth and attribute limits.
pub(crate) fn parse(bytes: &[u8]) -> Result<El, String> {
    Options::local().parse(bytes).map_err(|e| e.to_string())
}

/// A GUID-valued attribute that names something: absent, empty and the nil GUID are `None`.
pub(crate) fn guid<'a>(el: &'a El, name: &str) -> Option<&'a str> {
    el.attr(name).filter(|g| !g.is_empty() && *g != NIL_GUID)
}

/// A finite number attribute, treating the format's "not set" sentinels as absent:
/// `±3.4028235E+38` (f32 max), `-2147483648` (i32 min) and `NaN`.
pub(crate) fn num(el: &El, name: &str) -> Option<f64> {
    let v: f64 = el.attr(name)?.trim().parse().ok()?;
    if !v.is_finite() || v.abs() >= 3.0e38 || v <= -2_147_483_648.0 {
        return None;
    }
    Some(v)
}

/// [`num`] as `f32`, clamped to a sane drawing range.
pub(crate) fn num_f32(el: &El, name: &str) -> Option<f32> {
    num(el, name).map(|v| v.clamp(-1.0e6, 1.0e6) as f32)
}

/// A `True`/`False` or `true`/`false` attribute.
pub(crate) fn flag(el: &El, name: &str) -> Option<bool> {
    match el.attr(name)? {
        "true" | "True" | "1" => Some(true),
        "false" | "False" | "0" => Some(false),
        _ => None,
    }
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

/// Milliseconds from a plain millisecond attribute (`start`, `dur`, `min`).
pub(crate) fn ms(el: &El, name: &str) -> Option<u32> {
    let v = num(el, name)?;
    (v >= 0.0).then(|| v.min(f64::from(u32::MAX)).round() as u32)
}

/// The first element child, if any.
pub(crate) fn first_child(el: &El) -> Option<&El> {
    el.elements().next()
}

/// A text-content field that holds an escaped XML document (rich text, notes),
/// parsed. `None` when the field is empty or not a document.
pub(crate) fn inner_document(field: &El) -> Option<El> {
    let text = field.text();
    let trimmed = text.trim();
    if !trimmed.starts_with('<') {
        return None;
    }
    parse(trimmed.as_bytes()).ok()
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
