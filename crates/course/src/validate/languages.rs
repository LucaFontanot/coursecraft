//! Checks of a course's further languages: tags, bounds and file names. What
//! is untranslated or out of date is not a course problem; the language
//! report (`coursecraft-format`) lists it.

use super::Ctx;
use crate::{
    Course, CourseLanguage, LanguagePart, MAX_CAPTION_TRACKS, MAX_COURSE_LANGUAGES,
    MAX_LANGUAGE_MEDIA, MAX_LANGUAGE_NAME_CHARS, MAX_LANGUAGE_TEXTS, MAX_LANGUAGES_BYTES,
    MAX_TRANSLATION_BYTES, MAX_UNIT_ID_BYTES, is_language_tag_valid, is_safe_media_path,
    media_slot_role, same_language_tag,
};

pub(super) fn check_languages<'a>(course: &'a Course, cx: &mut Ctx<'a>) {
    if let Some(shown) = &course.shown {
        if !course.languages.is_empty() {
            cx.err_at(
                "shown",
                "the course was made from one with several languages, to show one of them: it has no further ones",
            );
        }
        for tag in [&shown.tag, &shown.slides, &shown.captions] {
            if !is_language_tag_valid(tag) {
                cx.err_at(
                    "shown",
                    format!("{tag:?} is not a language tag such as fr-CA"),
                );
            }
        }
    }
    if course.languages.is_empty() {
        return;
    }
    if course.languages.len() > MAX_COURSE_LANGUAGES {
        cx.err_at(
            "languages",
            format!(
                "a course holds at most {MAX_COURSE_LANGUAGES} further languages, found {}",
                course.languages.len()
            ),
        );
        return;
    }
    let bytes = course
        .languages
        .iter()
        .map(CourseLanguage::content_bytes)
        .fold(0, usize::saturating_add);
    if bytes > MAX_LANGUAGES_BYTES {
        cx.err_at(
            "languages",
            format!("translations hold at most {MAX_LANGUAGES_BYTES} bytes, found {bytes}"),
        );
    }
    for (index, language) in course.languages.iter().enumerate() {
        if cx.should_stop() {
            return;
        }
        cx.with_field_index("languages", index, |cx| {
            check_tag(course, index, language, cx);
            check_parts(language, cx);
            check_texts(language, cx);
            check_media(language, cx);
        });
    }
    if !cx.skip_warnings {
        warn_full_clips(course, cx);
    }
}

/// Captions of a language with nothing else on become tracks of their clips,
/// which hold only so many.
fn warn_full_clips(course: &Course, cx: &mut Ctx<'_>) {
    for clip in crate::caption_tracks::full_clips(course) {
        let left_out: Vec<&str> = clip
            .languages
            .iter()
            .map(|language| language.display_name())
            .collect();
        cx.warn_at(
            "languages",
            format!(
                "object {:?} on slide {:?} has more than {MAX_CAPTION_TRACKS} caption languages beside its first captions: learners do not get {}",
                clip.object,
                clip.slide,
                left_out.join(", ")
            ),
        );
    }
}

fn check_tag(course: &Course, index: usize, language: &CourseLanguage, cx: &mut Ctx<'_>) {
    let tag = &language.tag;
    if !is_language_tag_valid(tag) {
        cx.err_at(
            "tag",
            format!("{tag:?} is not a language tag such as fr-CA"),
        );
        return;
    }
    let earlier = course.languages.iter().take(index).map(|l| l.tag.as_str());
    if std::iter::once(course.main_language())
        .chain(earlier)
        .any(|other| same_language_tag(other, tag))
    {
        cx.err_at(
            "tag",
            format!("the course already has the language {tag:?}"),
        );
    }
    if let Some(name) = &language.name
        && (name.trim().is_empty()
            || name.chars().count() > MAX_LANGUAGE_NAME_CHARS
            || name.chars().any(char::is_control))
    {
        cx.err_at(
            "name",
            format!(
                "a language name has 1 to {MAX_LANGUAGE_NAME_CHARS} characters and no control characters"
            ),
        );
    }
}

fn check_parts(language: &CourseLanguage, cx: &mut Ctx<'_>) {
    if LanguagePart::ALL
        .into_iter()
        .all(|part| !language.translates(part))
    {
        cx.err_at("off", "the language translates nothing");
    }
}

fn check_texts(language: &CourseLanguage, cx: &mut Ctx<'_>) {
    if language.texts.len() > MAX_LANGUAGE_TEXTS {
        cx.err_at(
            "texts",
            format!(
                "a language holds at most {MAX_LANGUAGE_TEXTS} texts, found {}",
                language.texts.len()
            ),
        );
        return;
    }
    if language.texts.iter().any(|(id, t)| {
        id.len() > MAX_UNIT_ID_BYTES
            || t.source.len() > MAX_TRANSLATION_BYTES
            || t.text.len() > MAX_TRANSLATION_BYTES
    }) {
        cx.err_at(
            "texts",
            format!(
                "a translated text holds at most {MAX_TRANSLATION_BYTES} bytes, and its id {MAX_UNIT_ID_BYTES}"
            ),
        );
    }
}

fn check_media(language: &CourseLanguage, cx: &mut Ctx<'_>) {
    if language.media.len() > MAX_LANGUAGE_MEDIA {
        cx.err_at(
            "media",
            format!(
                "a language holds at most {MAX_LANGUAGE_MEDIA} files, found {}",
                language.media.len()
            ),
        );
        return;
    }
    for (slot, file) in &language.media {
        if slot.len() > MAX_UNIT_ID_BYTES || media_slot_role(slot).is_none() {
            let shown: String = slot.chars().take(120).collect();
            cx.err_at("media", format!("{shown:?} is not a media slot"));
        } else if !is_safe_media_path(&file.src) {
            cx.err_at(
                "media",
                format!("{slot}: {:?} is not a safe relative path", file.src),
            );
        }
        if cx.should_stop() {
            return;
        }
    }
}
