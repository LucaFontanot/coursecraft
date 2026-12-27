//! One door for translation files: XLIFF 1.2, XLIFF 2.0 and CSV.
//!
//! Every format reads into the same [`XliffDocument`], so
//! [`apply_xliff`](crate::xliff::apply_xliff) applies them all with one set of
//! rules. The format of a file is found from its content, never its name.

use std::collections::BTreeMap;

use coursecraft_course::Course;
use quick_xml::events::Event;
use quick_xml::reader::Reader;

use crate::languages::{TextState, language_texts};
use crate::review_csv::decode_text;
use crate::translation_csv::{fill_translation_csv, parse_translation_csv};
use crate::xliff::{
    MAX_XLIFF_BYTES, XliffDocument, XliffError, attribute, fill_xliff, local_name, parse_xliff,
};
use crate::xliff2::{fill_xliff2, parse_xliff2};

#[cfg(test)]
mod tests;

/// A translation file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TranslationFormat {
    #[default]
    Xliff12,
    Xliff2,
    Csv,
}

impl TranslationFormat {
    /// The id used by commands and the command line.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Xliff12 => "xliff",
            Self::Xliff2 => "xliff2",
            Self::Csv => "csv",
        }
    }

    /// The format with this id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [Self::Xliff12, Self::Xliff2, Self::Csv]
            .into_iter()
            .find(|format| format.id() == id)
    }

    /// The file name extension a new file gets.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Xliff12 | Self::Xliff2 => "xlf",
            Self::Csv => "csv",
        }
    }
}

/// Every learner-visible string of `course` in `format`, without those of the
/// parts the target language has off. CSV carries no language, so
/// `target_language` is not written there.
///
/// When `target_language` is a further language of the course, the texts that
/// are translated, and not out of date, have their translation as the target.
///
/// # Errors
/// As [`fill_xliff`].
pub fn export_translation(
    course: &Course,
    target_language: &str,
    format: TranslationFormat,
) -> Result<String, XliffError> {
    let done: BTreeMap<String, String> = language_texts(course, target_language)
        .unwrap_or_default()
        .into_iter()
        .filter(|text| text.state == TextState::Translated)
        .filter_map(|text| Some((text.id, text.text?)))
        .collect();
    match format {
        TranslationFormat::Xliff12 => fill_xliff(course, target_language, &done),
        TranslationFormat::Xliff2 => fill_xliff2(course, target_language, &done),
        TranslationFormat::Csv => fill_translation_csv(course, target_language, &done),
    }
}

/// The text of a translation file: UTF-8, or UTF-16 as spreadsheets save it,
/// without its byte order mark.
///
/// # Errors
/// Returns [`XliffError::TooLarge`] or [`XliffError::NotText`].
pub fn decode_translation_text(bytes: &[u8]) -> Result<String, XliffError> {
    if bytes.len() > MAX_XLIFF_BYTES {
        return Err(XliffError::TooLarge);
    }
    decode_text(bytes).map_err(|_| XliffError::NotText)
}

/// Read a translation file of any supported format.
///
/// # Errors
/// Returns the [`XliffError`] of the parser the content selects.
pub fn parse_translation(bytes: &[u8]) -> Result<XliffDocument, XliffError> {
    let text = decode_translation_text(bytes)?;
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with('<') {
        return parse_translation_csv(text);
    }
    if root_version(text).is_some_and(|version| version.starts_with("2.")) {
        parse_xliff2(text)
    } else {
        parse_xliff(text.as_bytes())
    }
}

/// The `version` of the `<xliff>` root, when there is one. Errors are left to
/// the parser that reads the whole file.
fn root_version(text: &str) -> Option<String> {
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) | Event::Empty(start) => {
                if local_name(start.name().into_inner()) != "xliff" {
                    return None;
                }
                return attribute(&reader, &start, "version").ok()?;
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}
