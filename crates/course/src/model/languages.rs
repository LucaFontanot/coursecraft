//! Further languages of a course: translated texts by unit id and replacement
//! files by media slot. See `docs/spec/course-model.md` › Several languages.
//!
//! This module holds the data. The texts are found and set by unit id in
//! `coursecraft-format` (one list for translation files and for this), and
//! the files in [`crate::language_media`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::types::Course;
use crate::MediaRole;

/// Most further languages one course may hold.
pub const MAX_COURSE_LANGUAGES: usize = 40;
/// Most translated texts one language may hold.
pub const MAX_LANGUAGE_TEXTS: usize = 100_000;
/// Most replacement files one language may hold.
pub const MAX_LANGUAGE_MEDIA: usize = 20_000;
/// Largest translated text or source, in bytes (the limit of a unit in a
/// translation file).
pub const MAX_TRANSLATION_BYTES: usize = 256 * 1024;
/// Most bytes of ids, sources and texts all languages may hold together.
pub const MAX_LANGUAGES_BYTES: usize = 64 * 1024 * 1024;
/// Longest unit id or media slot, in bytes.
pub const MAX_UNIT_ID_BYTES: usize = 1024;
/// Longest course id, in characters. The id of a package in one further
/// language is cut to it.
pub const MAX_COURSE_ID_CHARS: usize = 128;
/// Longest name of a language, in characters.
pub const MAX_LANGUAGE_NAME_CHARS: usize = 60;

/// One translated text.
///
/// Both texts are in marker form: a text with formatted runs is
/// `<g id="r0">…</g><g id="r1">…</g>`, and `&`, `<` and `>` are written
/// `&amp;`, `&lt;` and `&gt;`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    /// The main language's text this was translated from. When the course says
    /// something else now, the translation is out of date and not shown.
    pub source: String,
    pub text: String,
}

/// Another file for one media slot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageFile {
    /// The main language's file when this one was chosen (empty when the slot
    /// had none). When the slot holds another file now, this one is out of
    /// date and not used. Unset means it always applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub src: String,
}

/// One of the four things a further language can translate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePart {
    /// Texts on the slides, alternative texts included.
    Slides,
    /// Pictures, sound and video.
    Media,
    /// Slide and scene titles, menu, labels, glossary and resources.
    Player,
    /// Caption files and slide notes.
    Captions,
}

impl LanguagePart {
    /// Every part, in the order they are listed.
    pub const ALL: [Self; 4] = [Self::Slides, Self::Media, Self::Player, Self::Captions];

    /// The id used in the course file and by commands.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Slides => "slides",
            Self::Media => "media",
            Self::Player => "player",
            Self::Captions => "captions",
        }
    }
}

/// The part a text id or media slot belongs to.
#[must_use]
pub fn language_part(id: &str) -> LanguagePart {
    if let Some(role) = crate::media_slot_role(id) {
        return match role {
            MediaRole::Caption => LanguagePart::Captions,
            MediaRole::ResourceFile => LanguagePart::Player,
            _ => LanguagePart::Media,
        };
    }
    let mut segments = id.split('/');
    match (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) {
        (
            Some(
                "course" | "scene" | "chrome" | "menu" | "player_button" | "glossary" | "resource",
            ),
            ..,
        ) => LanguagePart::Player,
        (Some("slide" | "master"), Some(_), Some("title"), None) => LanguagePart::Player,
        (Some("slide" | "master"), Some(_), Some("notes"), None) => LanguagePart::Captions,
        _ => LanguagePart::Slides,
    }
}

/// A further language of the course.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CourseLanguage {
    /// BCP 47 language tag, such as `fr-CA`.
    pub tag: String,
    /// The name learners see. Unset means the language's own name
    /// ([`crate::language_own_name`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Translated texts by unit id, such as `slide/s1/title`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub texts: BTreeMap<String, Translation>,
    /// Replacement files by media slot, such as `slide/s1/object/o1/image`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media: BTreeMap<String, LanguageFile>,
    /// The parts this language does not translate. What it holds for them
    /// is kept.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub off: BTreeSet<LanguagePart>,
    /// Set by publish, never by the editor: the fonts in the package do not
    /// draw this language's player labels, so they are in English.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub english_labels: bool,
}

impl CourseLanguage {
    /// An empty language with this tag.
    #[must_use]
    pub fn new(tag: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            ..Self::default()
        }
    }

    /// Whether this language translates `part`.
    #[must_use]
    pub fn translates(&self, part: LanguagePart) -> bool {
        !self.off.contains(&part)
    }

    /// Whether learners can pick it for the course: any part but captions is
    /// on.
    #[must_use]
    pub fn is_offered(&self) -> bool {
        LanguagePart::ALL
            .into_iter()
            .any(|part| part != LanguagePart::Captions && self.translates(part))
    }

    /// Whether it changes the caption tracks of the clips: see
    /// [`crate::apply_caption_parts`].
    #[must_use]
    pub fn changes_tracks(&self) -> bool {
        !self.translates(LanguagePart::Captions) || !self.is_offered()
    }

    /// Whether the file it holds for a media slot is one learners may get: its
    /// part is on. Captions made for a recording of the language's own go with
    /// that recording, because their times are of no other.
    #[must_use]
    pub fn uses_slot(&self, slot: &str) -> bool {
        let part = language_part(slot);
        self.translates(part)
            && !(part == LanguagePart::Captions
                && !self.translates(LanguagePart::Media)
                && self.has_recording_for(slot))
    }

    /// Whether it holds a sound or video for the clip of a captions slot.
    fn has_recording_for(&self, captions_slot: &str) -> bool {
        captions_slot.strip_suffix("/captions").is_some_and(|clip| {
            ["audio", "video"].iter().any(|kind| {
                self.media
                    .get(&format!("{clip}/{kind}"))
                    .is_some_and(|file| !file.src.trim().is_empty())
            })
        })
    }

    /// The name learners see: the author's, else the language's own name,
    /// else the tag.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| crate::language_own_name(&self.tag))
            .unwrap_or(&self.tag)
    }

    /// Bytes of ids, sources, texts and file names.
    #[must_use]
    pub fn content_bytes(&self) -> usize {
        let texts = self.texts.iter().map(|(id, t)| {
            id.len()
                .saturating_add(t.source.len())
                .saturating_add(t.text.len())
        });
        let media = self.media.iter().map(|(slot, file)| {
            slot.len()
                .saturating_add(file.src.len())
                .saturating_add(file.source.as_ref().map_or(0, String::len))
        });
        texts.chain(media).fold(0, usize::saturating_add)
    }
}

/// The languages a resolved course is in, when a part of the one the learner
/// picked stays in the main one. [`Course::language`] is the player's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShownLanguage {
    /// The language picked.
    pub tag: String,
    /// The language of the texts on the slides.
    pub slides: String,
    /// The language of the captions a clip starts with.
    pub captions: String,
}

/// Whether two language tags are the same: case and `_` for `-` do not count.
#[must_use]
pub fn same_language_tag(a: &str, b: &str) -> bool {
    let mut left = a.trim().split(['-', '_']);
    let mut right = b.trim().split(['-', '_']);
    loop {
        match (left.next(), right.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x.eq_ignore_ascii_case(y) => {}
            _ => return false,
        }
    }
}

/// The writing system that sets apart two languages with one base tag:
/// Traditional and Simplified Chinese, or an explicit script subtag.
fn script_of(tag: &str) -> Option<String> {
    let mut parts = tag.trim().split(['-', '_']);
    let base = parts.next().unwrap_or_default().to_ascii_lowercase();
    let rest: Vec<String> = parts.map(str::to_ascii_lowercase).collect();
    if let Some(script) = rest
        .iter()
        .find(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic()))
    {
        return Some(script.clone());
    }
    if base != "zh" {
        return None;
    }
    let traditional = rest
        .iter()
        .any(|part| matches!(part.as_str(), "tw" | "hk" | "mo"));
    Some(if traditional { "hant" } else { "hans" }.to_owned())
}

/// The tag of `offered` that suits `wanted` best: the same tag, else one of
/// the same base language in the same script.
#[must_use]
pub fn match_language<'a>(offered: &[&'a str], wanted: &str) -> Option<&'a str> {
    if wanted.len() > super::types::MAX_LANGUAGE_TAG_BYTES || wanted.trim().is_empty() {
        return None;
    }
    let same = offered
        .iter()
        .copied()
        .find(|tag| same_language_tag(tag, wanted));
    if same.is_some() {
        return same;
    }
    let base = |tag: &str| {
        tag.trim()
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let (wanted_base, wanted_script) = (base(wanted), script_of(wanted));
    offered.iter().copied().find(|tag| {
        base(tag) == wanted_base
            && match (script_of(tag), &wanted_script) {
                (Some(a), Some(b)) => a == *b,
                _ => true,
            }
    })
}

impl Course {
    /// The main language's tag; `en` when the course names none.
    #[must_use]
    pub fn main_language(&self) -> &str {
        self.language.as_deref().unwrap_or("en")
    }

    /// The further language with this tag. The main language is not one.
    #[must_use]
    pub fn course_language(&self, tag: &str) -> Option<&CourseLanguage> {
        self.languages
            .iter()
            .find(|language| same_language_tag(&language.tag, tag))
    }

    /// Mutable counterpart to [`Course::course_language`].
    #[must_use]
    pub fn course_language_mut(&mut self, tag: &str) -> Option<&mut CourseLanguage> {
        self.languages
            .iter_mut()
            .find(|language| same_language_tag(&language.tag, tag))
    }

    /// The further languages learners can pick for the course.
    pub fn offered_languages(&self) -> impl Iterator<Item = &CourseLanguage> {
        self.languages
            .iter()
            .filter(|language| language.is_offered())
    }

    /// Whether learners can choose the language: a further one is offered.
    /// One that translates only captions is chosen in the captions menu.
    #[must_use]
    pub fn several_languages(&self) -> bool {
        self.offered_languages().next().is_some()
    }

    /// The language the learner picked, also when the player's own texts stay
    /// in the main one.
    #[must_use]
    pub fn picked_language(&self) -> &str {
        self.shown
            .as_ref()
            .map_or_else(|| self.main_language(), |shown| &shown.tag)
    }

    /// The language of the texts on the slides; `None` when the course names
    /// none.
    #[must_use]
    pub fn slides_language(&self) -> Option<&str> {
        self.shown
            .as_ref()
            .map(|shown| shown.slides.as_str())
            .or(self.language.as_deref())
    }

    /// The language of the captions a clip starts with; `None` when the course
    /// names none.
    #[must_use]
    pub fn captions_language(&self) -> Option<&str> {
        self.shown
            .as_ref()
            .map(|shown| shown.captions.as_str())
            .or(self.language.as_deref())
    }

    /// Every language a learner can pick, main language first, as
    /// `(tag, name)`. One entry when there is no choice. A language that
    /// translates only captions is not among them.
    #[must_use]
    pub fn language_choices(&self) -> Vec<(&str, &str)> {
        let main = self.main_language();
        std::iter::once((main, crate::language_own_name(main).unwrap_or(main)))
            .chain(
                self.offered_languages()
                    .map(|language| (language.tag.as_str(), language.display_name())),
            )
            .collect()
    }

    /// The language a learner starts in: the first of `wanted` (most wanted
    /// first) the course offers, else the main language.
    #[must_use]
    pub fn best_language<'a>(&'a self, wanted: &[String]) -> &'a str {
        let offered: Vec<&str> = std::iter::once(self.main_language())
            .chain(
                self.offered_languages()
                    .map(|language| language.tag.as_str()),
            )
            .collect();
        wanted
            .iter()
            .find_map(|tag| match_language(&offered, tag))
            .unwrap_or_else(|| self.main_language())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_and_file_belongs_to_one_part() {
        use LanguagePart::{Captions, Media, Player, Slides};
        for (id, part) in [
            ("course/title", Player),
            ("scene/a/title", Player),
            ("slide/s/title", Player),
            ("master/m/title", Player),
            ("chrome/next", Player),
            ("menu/m/title", Player),
            ("player_button/b/label", Player),
            ("glossary/g/term", Player),
            ("resource/r/title", Player),
            ("resource/r/file", Player),
            ("slide/s/notes", Captions),
            ("master/m/notes", Captions),
            ("slide/s/object/o/captions", Captions),
            ("slide/s/object/o/image", Media),
            ("slide/s/object/o/audio", Media),
            ("slide/s/object/o/video", Media),
            ("slide/s/object/o/poster", Media),
            ("slide/s/object/o/fill", Media),
            ("master/m/object/o/state/hover/image", Media),
            ("slide/s/question/choice/c/picture", Media),
            ("slide/s/question/choice/c/picture/alt", Slides),
            ("slide/s/question/choice/captions", Slides),
            ("slide/s/object/o/marker/title", Slides),
            ("slide/s/object/o/text", Slides),
            ("slide/s/object/o/alt", Slides),
            ("slide/s/question/prompt", Slides),
        ] {
            assert_eq!(language_part(id), part, "{id}");
        }
    }

    #[test]
    fn a_language_with_every_part_on_is_written_as_before() {
        let json = serde_json::to_string(&CourseLanguage::new("fr")).unwrap_or_default();
        assert_eq!(json, r#"{"tag":"fr"}"#);
    }

    #[test]
    fn parts_that_are_off_are_kept_and_an_unknown_one_is_refused() {
        let read = serde_json::from_str::<CourseLanguage>;
        let language = read(r#"{"tag":"fr","off":["media","slides"]}"#).unwrap_or_default();
        assert!(!language.translates(LanguagePart::Slides));
        assert!(language.translates(LanguagePart::Player));
        assert!(language.is_offered());
        assert_eq!(
            serde_json::to_string(&language).unwrap_or_default(),
            r#"{"tag":"fr","off":["slides","media"]}"#
        );
        let captions_only = read(r#"{"tag":"fr","off":["slides","media","player"]}"#);
        assert!(captions_only.is_ok_and(|l| !l.is_offered()));
        assert!(read(r#"{"tag":"fr","off":["sounds"]}"#).is_err());
    }
}
