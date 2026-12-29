//! Translation as a CSV file, for a translator who works in a spreadsheet.
//!
//! Columns: `id`, `format`, `source`, `target`. `format` is `runs` when the
//! text has styled runs, written `<g id="r0">…</g>` with `&`, `<` and `>`
//! escaped; other texts are written as they are.
//!
//! A spreadsheet runs a cell that starts with `=`, `+`, `-` or `@` as a
//! formula. Where the list separator is `;`, it also splits this file's cells
//! at `;` (and, for some, at tab), whatever the quoting. So a `'` is put before
//! each of those four characters (or their full-width forms) when it starts a cell, or follows `;`, a tab
//! or a line break, with only spaces or `"` between. A cell that starts with a
//! tab or a carriage return gets one too. Import removes exactly one `'` at
//! each of those places, so every text comes back as it was.
//!
//! The file starts with a byte order mark so that spreadsheets read it as
//! UTF-8. Import also takes `;` and tab as separators.

use std::collections::BTreeMap;

use coursecraft_course::Course;

use crate::review_csv::{
    RecordParser, ReviewCsvError, ReviewCsvLimits, append_row, detect_delimiter, unguard,
};
use crate::xliff::{
    MAX_UNIT_BYTES, MAX_UNITS, MAX_XLIFF_BYTES, ParsedText, XliffDocument, XliffError, XliffUnit,
    check_export_unit_size, parse_marked_text, reject_control_chars, translation_units,
    units_for_file, xml_safe_text,
};

const RUNS: &str = "runs";

/// Export every learner-visible string as CSV with an empty `target` column.
///
/// # Errors
/// Returns [`XliffError::ExportUnitTooLarge`] naming a unit the importer would
/// refuse.
pub fn export_translation_csv(course: &Course) -> Result<String, XliffError> {
    fill_translation_csv(course, "", &BTreeMap::new())
}

/// [`export_translation_csv`] with the targets in `targets` (unit id to text in
/// marker form) filled in.
///
/// # Errors
/// As [`export_translation_csv`], and [`XliffError::Xml`] for a target whose
/// markers do not parse.
pub fn fill_translation_csv(
    course: &Course,
    target_language: &str,
    targets: &BTreeMap<String, String>,
) -> Result<String, XliffError> {
    let mut out = String::from('\u{feff}');
    append_row(
        &mut out,
        &["id", "format", "source", "target"].map(str::to_owned),
    );
    let marked = translation_units(course, target_language);
    for (unit, marked) in units_for_file(course, target_language).iter().zip(marked) {
        let (format, source) = if unit.runs.is_some() {
            (RUNS, marked.source)
        } else {
            ("", xml_safe_text(unit.text))
        };
        let target = match targets.get(&unit.id) {
            Some(target) if unit.runs.is_some() => {
                parse_marked_text(target)?;
                target.clone()
            }
            Some(target) => parse_marked_text(target)?.text(),
            None => String::new(),
        };
        // The markers count: import measures the cell as written.
        check_export_unit_size(&unit.id, source.len().saturating_add(target.len()))?;
        append_row(&mut out, &[marked.id, format.to_owned(), source, target]);
    }
    Ok(out)
}

/// Where the known columns sit.
struct Columns {
    id: usize,
    format: Option<usize>,
    source: usize,
    target: usize,
}

impl Columns {
    fn from_header(fields: &[String]) -> Result<Self, XliffError> {
        let find = |name: &str| {
            fields
                .iter()
                .position(|field| field.trim().eq_ignore_ascii_case(name))
        };
        let need = |name: &str| {
            find(name).ok_or_else(|| XliffError::Csv(format!("the {name} column is missing")))
        };
        Ok(Self {
            id: need("id")?,
            format: find("format"),
            source: need("source")?,
            target: need("target")?,
        })
    }

    fn unit(&self, fields: &[String]) -> Result<XliffUnit, XliffError> {
        let cell = |index: usize| unguard(fields.get(index).map_or("", String::as_str));
        let id = cell(self.id).trim().to_owned();
        if id.is_empty() {
            return Err(XliffError::Csv("a row has no id".to_owned()));
        }
        // A file of an earlier build may name chart words otherwise.
        let id = coursecraft_course::present_text_id(&id).into_owned();
        let (source, target) = (cell(self.source), cell(self.target));
        if source.len().saturating_add(target.len()) > MAX_UNIT_BYTES {
            return Err(XliffError::UnitTooLarge);
        }
        reject_control_chars(&source)?;
        reject_control_chars(&target)?;
        let marked = self
            .format
            .is_some_and(|index| cell(index).trim().eq_ignore_ascii_case(RUNS));
        let text = |value: &str| -> Result<ParsedText, XliffError> {
            if marked {
                parse_marked_text(value).map_err(|e| XliffError::Csv(format!("unit {id}: {e}")))
            } else {
                let mut parsed = ParsedText::default();
                parsed.push(value, None);
                Ok(parsed)
            }
        };
        let source = text(&source)?;
        let target = if target.trim().is_empty() {
            None
        } else {
            Some(text(&target)?)
        };
        Ok(XliffUnit { id, source, target })
    }
}

/// Read a translation CSV.
///
/// # Errors
/// Returns [`XliffError`] for a missing column, broken quoting, or a file,
/// row count or cell over the XLIFF limits.
pub fn parse_translation_csv(text: &str) -> Result<XliffDocument, XliffError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let limits = ReviewCsvLimits {
        max_bytes: MAX_XLIFF_BYTES,
        max_rows: MAX_UNITS,
        max_cell_bytes: MAX_UNIT_BYTES,
        max_columns: 64,
    };
    if text.len() > limits.max_bytes {
        return Err(XliffError::TooLarge);
    }
    let mut columns: Option<Columns> = None;
    let mut units = Vec::new();
    let mut failure = None;
    let read = RecordParser::parse(text, detect_delimiter(text), &limits, |row, record| {
        let result = (|| -> Result<(), XliffError> {
            if let Some(broken) = &record.broken {
                if broken == "a cell is too large" {
                    return Err(XliffError::UnitTooLarge);
                }
                return Err(XliffError::Csv(format!("row {row}: {broken}")));
            }
            match &columns {
                None => columns = Some(Columns::from_header(&record.fields)?),
                Some(_) if record.is_blank() => {}
                Some(_) if units.len() >= MAX_UNITS => return Err(XliffError::TooManyUnits),
                Some(columns) => units.push(columns.unit(&record.fields)?),
            }
            Ok(())
        })();
        result.map_err(|error| {
            failure = Some(error);
            // Only stops the reader: `failure` is what is returned.
            ReviewCsvError::TooManyRows
        })
    });
    if let Some(error) = failure {
        return Err(error);
    }
    read.map_err(|e| XliffError::Csv(e.to_string()))?;
    if columns.is_none() {
        return Err(XliffError::Csv("the header row is missing".to_owned()));
    }
    Ok(XliffDocument {
        source_language: "en".to_owned(),
        target_language: String::new(),
        units,
    })
}
