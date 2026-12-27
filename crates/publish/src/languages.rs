//! A course in several languages as a package: the caption files of its
//! languages, the fonts every language needs, and one package per language.

use std::borrow::Cow;
use std::collections::HashMap;

use coursecraft_course::{
    Course, CourseLanguage, LanguagePart, ObjectKind, Slide, visit_language_media,
};
use coursecraft_format::languages::{
    course_for_language_package, course_in_language, keep_shown_only,
};

use crate::{CaptionNames, ClipKey, ClipUse, MediaRole};

/// One package to publish for a course in several languages.
#[derive(Debug, Clone, PartialEq)]
pub struct LanguagePackage {
    /// The language's tag.
    pub tag: String,
    /// The name learners see.
    pub name: String,
    /// The course in that language only. Its slides and objects have the ids
    /// of the whole course; a further language has a course id of its own.
    pub course: Course,
}

/// The course as one package per language learners can pick: the main one first.
/// A course in one language gives itself.
///
/// The main language keeps the course's id. A further one has the id with its
/// tag after it, so an LMS that holds several of the packages keeps their
/// results apart ([`course_for_language_package`]).
#[must_use]
pub fn language_packages(course: &Course) -> Vec<LanguagePackage> {
    course
        .language_choices()
        .into_iter()
        .filter_map(|(tag, name)| {
            Some(LanguagePackage {
                tag: tag.to_owned(),
                name: name.to_owned(),
                course: course_for_language_package(course, tag)?,
            })
        })
        .collect()
}

/// `course` without the translations and files a learner cannot see: those out
/// of date, those for something that is gone, and those of a part that is off.
pub(crate) fn shown_only(course: Cow<'_, Course>) -> Cow<'_, Course> {
    if course.languages.is_empty() {
        return course;
    }
    let mut course = course.into_owned();
    keep_shown_only(&mut course);
    Cow::Owned(course)
}

/// The caption files languages give the course's clips.
///
/// A clip with removed parts is rendered without them, so the captions of a
/// language move with it, unless the language has its own clip: that one plays
/// whole, and its captions are made for it.
#[derive(Default)]
pub(crate) struct LanguageCaptions {
    clips: HashMap<String, ClipKey>,
    files: HashMap<ClipKey, Vec<String>>,
}

impl LanguageCaptions {
    pub(crate) fn new(course: &Course) -> Self {
        let mut out = Self::default();
        if course.languages.is_empty() {
            return out;
        }
        for slide in course
            .slides()
            .chain(course.banks.iter().flat_map(|bank| &bank.slides))
        {
            out.add_clips("slide", slide);
        }
        for master in &course.masters {
            out.add_clips("master", master);
        }
        for language in &course.languages {
            visit_language_media(language, &mut |file| {
                if file.role == MediaRole::Caption
                    && let coursecraft_course::MediaOwner::Language { slot, .. } = file.owner
                    && let Some(key) = out.clip(language, slot).cloned()
                {
                    let files = out.files.entry(key).or_default();
                    if !files.iter().any(|known| known == file.src) {
                        files.push(file.src.to_owned());
                    }
                }
            });
        }
        out
    }

    fn add_clips(&mut self, owner: &str, slide: &Slide) {
        let base = slide.objects.iter().map(|object| (None, object));
        let layers = slide.layers.iter().flat_map(|layer| {
            layer
                .objects
                .iter()
                .map(|object| (Some(layer.id.clone()), object))
        });
        for (layer_id, object) in base.chain(layers) {
            let is_clip = matches!(
                object.kind,
                ObjectKind::Audio { .. } | ObjectKind::Video { .. }
            );
            if is_clip && !object.is_placeholder() {
                self.clips.insert(
                    format!("{owner}/{}/object/{}", slide.id, object.id),
                    ClipKey {
                        slide_id: slide.id.clone(),
                        layer_id,
                        object_id: object.id.clone(),
                    },
                );
            }
        }
    }

    /// The course's clip that the caption file in `slot` goes with, unless
    /// `language` has another clip there.
    pub(crate) fn clip(&self, language: &CourseLanguage, slot: &str) -> Option<&ClipKey> {
        let object = slot.strip_suffix("/captions")?;
        let replaced = ["audio", "video"]
            .iter()
            .any(|kind| language.media.contains_key(&format!("{object}/{kind}")));
        if replaced {
            None
        } else {
            self.clips.get(object)
        }
    }

    /// The caption files of the languages for one clip.
    pub(crate) fn files(&self, clip: &ClipKey) -> &[String] {
        self.files.get(clip).map_or(&[], Vec::as_slice)
    }
}

/// Point the caption files of the languages at the ones moved with their
/// rendered clips.
pub(crate) fn rename_captions(
    course: &mut Course,
    uses: &HashMap<ClipKey, ClipUse>,
    names: &CaptionNames,
) {
    if course.languages.is_empty() || names.is_empty() {
        return;
    }
    let captions = LanguageCaptions::new(course);
    for language in &mut course.languages {
        let renamed: Vec<(String, String)> = language
            .media
            .iter()
            .filter_map(|(slot, file)| {
                let clip = uses.get(captions.clip(language, slot)?)?;
                let name = names.get(&(file.src.clone(), clip.kept.clone()))?;
                clip.has_cuts.then(|| (slot.clone(), name.clone()))
            })
            .collect();
        for (slot, name) in renamed {
            if let Some(file) = language.media.get_mut(&slot) {
                file.src = name;
            }
        }
    }
}

/// `course` with the slides of every further language after its own, so one
/// walk over its texts meets all the characters a package has to draw. For
/// reading only: the ids repeat. Its languages stay, for [`shown_labels`].
pub(crate) fn all_texts(course: &Course) -> Cow<'_, Course> {
    if !course.several_languages() {
        return Cow::Borrowed(course);
    }
    let mut all = course.clone();
    for language in course.offered_languages() {
        let Some(shown) = course_in_language(course, &language.tag) else {
            continue;
        };
        all.scenes.extend(shown.scenes);
        all.banks.extend(shown.banks);
        all.masters.extend(shown.masters);
        all.glossary.extend(shown.glossary);
        if let (Some(all), Some(shown)) = (&mut all.menu, shown.menu) {
            all.entries.extend(shown.entries);
        }
        all.player.buttons.extend(shown.player.buttons);
        all.resources.extend(shown.resources);
        all.strings
            .insert(format!("title@{}", language.tag), shown.title);
        for (key, text) in shown.strings {
            all.strings.insert(format!("{key}@{}", language.tag), text);
        }
    }
    Cow::Owned(all)
}

/// Whether the player's labels are in this language when it is picked.
pub(crate) fn has_labels(language: &CourseLanguage) -> bool {
    language.translates(LanguagePart::Player)
}

/// For each further language that [`has_labels`], a course with nothing but
/// its player labels.
pub(crate) fn shown_labels(course: &Course) -> Vec<Course> {
    if !course.several_languages() {
        return Vec::new();
    }
    let mut labels = course.clone();
    labels.scenes.clear();
    labels.banks.clear();
    labels.masters.clear();
    labels.templates.clear();
    labels.glossary.clear();
    labels.menu = None;
    labels.resources.clear();
    labels.player.buttons.clear();
    labels.drop_components();
    labels.strings.retain(|key, _| !key.contains('@'));
    for language in &mut labels.languages {
        language.texts.retain(|id, _| id.starts_with("chrome/"));
        language.media.clear();
    }
    course
        .languages
        .iter()
        .filter(|language| has_labels(language))
        .filter_map(|language| course_in_language(&labels, &language.tag))
        .collect()
}

/// One player label as every language of the course shows it.
pub(crate) fn label_in_all(course: &Course, labels: &[Course], key: &str) -> String {
    let mut out = course.chrome_string(key).to_owned();
    for shown in labels {
        out.push_str(shown.chrome_string(key));
    }
    out
}

/// The names the learner's list of languages shows, and those the captions menu
/// has for languages that translate only captions.
pub(crate) fn names(course: &Course) -> impl Iterator<Item = String> + '_ {
    let several = course.several_languages();
    let captions = course.languages.iter().filter(|l| !l.is_offered());
    course
        .language_choices()
        .into_iter()
        .filter(move |_| several)
        .map(|(_, name)| name.to_owned())
        .chain(captions.map(|language| language.display_name().to_owned()))
}
