//! XLIFF 2.0 export and import for course text.
//!
//! The strings and the limits are those of [`crate::xliff`]. A unit id of
//! XLIFF 2.0 cannot hold `/`, so the course's stable id travels in the unit's
//! `name` and the `id` is a plain counter. A text with styled runs writes one
//! `<pc id="rN">` per run.
//!
//! Import joins the `<segment>` and `<ignorable>` parts of a unit, since a
//! translation tool may split one. A unit with an untranslated segment counts
//! as missing its target. Sources and targets of other modules (such as
//! translation matches) are ignored.
//!
//! A tool that splits a `<pc>` across segments writes `<sc>` and `<ec>`: the
//! run stays open from the one to the other. A unit whose pairs do not match
//! counts as missing its target.

use std::collections::BTreeMap;

use coursecraft_course::Course;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use crate::xliff::{
    MAX_DEPTH, MAX_UNITS, MAX_XLIFF_BYTES, ParsedText, Section, UnitBuilder, XliffDocument,
    XliffError, XliffUnit, attribute, check_export_unit_size, export_unit_bytes, local_name,
    parse_marked_text, reject_control_chars, reject_declarations, resolve_reference, run_index,
    units_for_file, xml_safe_text,
};

/// XLIFF 2.0 namespace.
pub const XLIFF2_NS: &str = "urn:oasis:names:tc:xliff:document:2.0";

/// Export every learner-visible string to XLIFF 2.0.
///
/// # Errors
/// Returns [`XliffError::ExportUnitTooLarge`] naming a unit the importer would
/// refuse.
pub fn export_xliff2(course: &Course, target_language: &str) -> Result<String, XliffError> {
    fill_xliff2(course, target_language, &BTreeMap::new())
}

/// [`export_xliff2`] with the targets in `targets` (unit id to text in marker
/// form) filled in; the other units have none.
///
/// # Errors
/// As [`export_xliff2`], and [`XliffError::Xml`] for a target whose markers do
/// not parse.
pub fn fill_xliff2(
    course: &Course,
    target_language: &str,
    targets: &BTreeMap<String, String>,
) -> Result<String, XliffError> {
    let source_language = escape(course.slides_language().unwrap_or("en"));
    let units = units_for_file(course, target_language);
    let target_language = escape(target_language);
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <xliff xmlns=\"{XLIFF2_NS}\" version=\"2.0\" srcLang=\"{source_language}\" trgLang=\"{target_language}\">\n  \
         <file id=\"f1\" original=\"course.json\">\n"
    );
    for (index, unit) in units.iter().enumerate() {
        let target = targets
            .get(&unit.id)
            .filter(|text| !text.trim().is_empty())
            .map(|text| parse_marked_text(text))
            .transpose()?;
        check_export_unit_size(&unit.id, export_unit_bytes(unit, target.as_ref()))?;
        let number = index.saturating_add(1);
        // Written by hand: white space inside <source> is part of the text, so
        // nothing may be indented there.
        let source: String = match unit.runs {
            Some(runs) => runs
                .iter()
                .enumerate()
                .map(|(run, text)| format!("<pc id=\"r{run}\">{}</pc>", escape(&text.text)))
                .collect(),
            None => escape(unit.text),
        };
        let target = target.map_or_else(String::new, |target| {
            format!(
                "\n        <target xml:space=\"preserve\">{}</target>",
                marked_as_pc(&target)
            )
        });
        out.push_str(&format!(
            "    <unit id=\"u{number}\" name=\"{}\">\n      <segment>\n        \
             <source xml:space=\"preserve\">{source}</source>{target}\n      </segment>\n    </unit>\n",
            escape(&unit.id)
        ));
    }
    out.push_str("  </file>\n</xliff>\n");
    Ok(out)
}

fn marked_as_pc(text: &ParsedText) -> String {
    text.segments
        .iter()
        .map(|segment| match segment.run {
            Some(run) => format!("<pc id=\"r{run}\">{}</pc>", escape(&segment.text)),
            None => escape(&segment.text),
        })
        .collect()
}

/// Character data or an attribute value, with `\r` as a reference: a parser turns
/// a written one into `\n`.
pub(crate) fn escape(text: &str) -> String {
    xml_safe_text(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\r', "&#13;")
}

/// One `<segment>` or `<ignorable>` being read.
#[derive(Default)]
struct Segment {
    source: ParsedText,
    target: Option<ParsedText>,
    translatable: bool,
    initial: bool,
    /// The `<sc>` and `<ec>` of the source, repeated on the target side when
    /// there is no `<target>`.
    source_codes: Vec<Code>,
}

/// `<sc id>` (with `opens`) or `<ec startRef>`.
struct Code {
    id: String,
    opens: bool,
}

/// The `<sc>` still open on one side of a unit, oldest first.
#[derive(Default)]
struct OpenCodes {
    open: Vec<(String, Option<usize>)>,
    broken: bool,
}

impl OpenCodes {
    fn apply(&mut self, code: &Code) {
        let at = self.open.iter().position(|(id, _)| *id == code.id);
        match (code.opens, at) {
            (true, None) if self.open.len() < MAX_DEPTH => {
                self.open.push((code.id.clone(), run_index(&code.id)));
            }
            (false, Some(at)) => {
                self.open.remove(at);
            }
            _ => self.broken = true,
        }
    }

    fn run(&self) -> Option<usize> {
        self.open.iter().find_map(|(_, run)| *run)
    }

    fn unmatched(&self) -> bool {
        self.broken || !self.open.is_empty()
    }
}

/// One `<unit>` being read. `built` counts the bytes and holds the source.
struct Unit {
    built: UnitBuilder,
    target: ParsedText,
    translated: bool,
    incomplete: bool,
    source_codes: OpenCodes,
    target_codes: OpenCodes,
}

impl Unit {
    fn close_segment(&mut self, mut segment: Segment) {
        if segment.target.is_none() {
            for code in &segment.source_codes {
                self.target_codes.apply(code);
            }
        }
        segment.source.drop_gutter();
        if let Some(target) = &mut segment.target {
            target.drop_gutter();
        }
        // A tool may copy the source into the target of a segment it has not
        // translated, and says so with the `initial` state.
        let copied = segment.initial
            && segment
                .target
                .as_ref()
                .is_some_and(|target| target.text() == segment.source.text());
        // Nothing in place of some text is no translation of it.
        let target = segment
            .target
            .filter(|target| !copied && (segment.source.is_blank() || !target.is_blank()));
        if segment.translatable {
            if target.is_some() {
                self.translated = true;
            } else if !segment.source.is_blank() {
                self.incomplete = true;
            }
        }
        // Text between segments stays as it was when no target is given.
        let target = target.unwrap_or_else(|| segment.source.clone());
        for part in &target.segments {
            self.target.push(&part.text, part.run);
        }
        for part in &segment.source.segments {
            self.built.source.push(&part.text, part.run);
        }
    }

    fn finish(self) -> XliffUnit {
        let unmatched = self.source_codes.unmatched() || self.target_codes.unmatched();
        XliffUnit {
            id: self.built.id,
            source: self.built.source,
            target: (self.translated && !self.incomplete && !unmatched).then_some(self.target),
        }
    }
}

#[derive(Default)]
struct Parser {
    /// Local names of the open elements.
    open: Vec<String>,
    source_language: Option<String>,
    target_language: String,
    seen_xliff: bool,
    seen_file: bool,
    unit: Option<Unit>,
    segment: Option<Segment>,
    section: Option<Section>,
    runs: Vec<Option<usize>>,
    units: Vec<XliffUnit>,
}

impl Parser {
    fn parent(&self) -> &str {
        self.open.last().map_or("", String::as_str)
    }

    fn start(&mut self, reader: &Reader<&[u8]>, start: &BytesStart<'_>) -> Result<(), XliffError> {
        if self.open.len() >= MAX_DEPTH {
            return Err(XliffError::TooDeep);
        }
        let name = local_name(start.name().into_inner()).to_owned();
        let in_part = matches!(self.parent(), "segment" | "ignorable");
        match name.as_str() {
            "xliff" if self.open.is_empty() => {
                let version = attribute(reader, start, "version")?.unwrap_or_default();
                if !version.starts_with("2.") {
                    return Err(XliffError::UnsupportedVersion(version));
                }
                self.seen_xliff = true;
                self.source_language = attribute(reader, start, "srcLang")?;
                self.target_language = attribute(reader, start, "trgLang")?.unwrap_or_default();
            }
            "file" => self.seen_file = true,
            "unit" => {
                if self.unit.is_some() {
                    return Err(XliffError::Xml("nested unit".to_owned()));
                }
                if self.units.len() >= MAX_UNITS {
                    return Err(XliffError::TooManyUnits);
                }
                let id = match attribute(reader, start, "name")? {
                    Some(name) => name,
                    None => attribute(reader, start, "id")?.ok_or(XliffError::MissingId)?,
                };
                // A file of an earlier build may name chart words otherwise.
                let id = coursecraft_course::present_text_id(&id).into_owned();
                self.unit = Some(Unit {
                    built: UnitBuilder::new(id),
                    target: ParsedText::default(),
                    translated: false,
                    incomplete: false,
                    source_codes: OpenCodes::default(),
                    target_codes: OpenCodes::default(),
                });
            }
            "segment" | "ignorable" if self.parent() == "unit" => {
                let state = attribute(reader, start, "state")?;
                self.segment = Some(Segment {
                    translatable: name == "segment",
                    initial: state.as_deref() == Some("initial"),
                    ..Segment::default()
                });
            }
            "source" if in_part => self.section = Some(Section::Source),
            "target" if in_part => {
                if attribute(reader, start, "order")?.is_some() {
                    return Err(XliffError::Xml(
                        "reordered segments (target order) are not supported".to_owned(),
                    ));
                }
                self.section = Some(Section::Target);
                if let Some(segment) = &mut self.segment {
                    segment.target.get_or_insert_with(ParsedText::default);
                }
            }
            "pc" if self.section.is_some() => {
                let id = attribute(reader, start, "id")?;
                self.runs.push(id.as_deref().and_then(run_index));
            }
            "sc" if self.section.is_some() => {
                let id = attribute(reader, start, "id")?.ok_or(XliffError::MissingId)?;
                self.code(Code { id, opens: true });
            }
            // An `<ec>` with no `startRef` is one half of a pair: it matches nothing.
            "ec" if self.section.is_some() => {
                let id = attribute(reader, start, "startRef")?.unwrap_or_default();
                self.code(Code { id, opens: false });
            }
            // A character XML cannot carry as text.
            "cp" if self.section.is_some() => {
                let hex = attribute(reader, start, "hex")?.unwrap_or_default();
                let character = u32::from_str_radix(&hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| XliffError::Xml("invalid cp element".to_owned()))?;
                let text = character.to_string();
                reject_control_chars(&text)?;
                self.text(&text)?;
            }
            _ => {}
        }
        self.open.push(name);
        Ok(())
    }

    fn code(&mut self, code: Code) {
        let (Some(section), Some(unit), Some(segment)) =
            (self.section, &mut self.unit, &mut self.segment)
        else {
            return;
        };
        match section {
            Section::Source => {
                unit.source_codes.apply(&code);
                segment.source_codes.push(code);
            }
            Section::Target => unit.target_codes.apply(&code),
            Section::None => {}
        }
    }

    fn end(&mut self) {
        let Some(name) = self.open.pop() else {
            return;
        };
        match name.as_str() {
            "source" | "target" if matches!(self.parent(), "segment" | "ignorable") => {
                self.section = None;
            }
            "pc" if self.section.is_some() => {
                let _ = self.runs.pop();
            }
            "segment" | "ignorable" if self.parent() == "unit" => {
                if let Some(segment) = self.segment.take()
                    && let Some(unit) = &mut self.unit
                {
                    unit.close_segment(segment);
                }
            }
            "unit" => {
                if let Some(unit) = self.unit.take() {
                    self.units.push(unit.finish());
                }
            }
            _ => {}
        }
    }

    fn text(&mut self, text: &str) -> Result<(), XliffError> {
        let (Some(section), Some(unit), Some(segment)) =
            (self.section, &mut self.unit, &mut self.segment)
        else {
            return Ok(());
        };
        unit.built.push(text)?;
        let codes = match section {
            Section::Target => &unit.target_codes,
            _ => &unit.source_codes,
        };
        let run = self.runs.first().copied().flatten().or_else(|| codes.run());
        match section {
            Section::Source => segment.source.push(text, run),
            Section::Target => segment
                .target
                .get_or_insert_with(ParsedText::default)
                .push(text, run),
            Section::None => {}
        }
        Ok(())
    }
}

/// Parse XLIFF 2.0 text.
///
/// # Errors
/// Rejects what [`crate::xliff::parse_xliff`] rejects, a version other than
/// 2.x and reordered target segments.
pub fn parse_xliff2(text: &str) -> Result<XliffDocument, XliffError> {
    if text.len() > MAX_XLIFF_BYTES {
        return Err(XliffError::TooLarge);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    reject_declarations(text)?;
    reject_control_chars(text)?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut parser = Parser::default();
    loop {
        match reader
            .read_event()
            .map_err(|e| XliffError::Xml(e.to_string()))?
        {
            Event::Start(start) => parser.start(&reader, &start)?,
            Event::Empty(start) => {
                parser.start(&reader, &start)?;
                parser.end();
            }
            Event::End(_) => parser.end(),
            Event::Text(text) => {
                let decoded = text.decode().map_err(|e| XliffError::Xml(e.to_string()))?;
                let unescaped = quick_xml::escape::unescape(&decoded)
                    .map_err(|e| XliffError::Xml(e.to_string()))?;
                reject_control_chars(&unescaped)?;
                parser.text(&unescaped)?;
            }
            Event::CData(text) => {
                let decoded = text.decode().map_err(|e| XliffError::Xml(e.to_string()))?;
                parser.text(&decoded)?;
            }
            Event::GeneralRef(reference) => parser.text(&resolve_reference(&reference)?)?,
            Event::DocType(_) => return Err(XliffError::Doctype),
            Event::Eof => break,
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
        }
    }
    if !parser.seen_xliff || !parser.seen_file {
        return Err(XliffError::MissingStructure);
    }
    if !parser.open.is_empty() {
        return Err(XliffError::Xml("unclosed element".to_owned()));
    }
    Ok(XliffDocument {
        source_language: parser.source_language.unwrap_or_else(|| "en".to_owned()),
        target_language: parser.target_language,
        units: parser.units,
    })
}
