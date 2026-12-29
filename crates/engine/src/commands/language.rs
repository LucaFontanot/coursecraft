//! Further languages of a course: add, rename and remove them, and set their
//! translated texts and files. See `docs/spec/course-model.md` › Several
//! languages.

use std::collections::BTreeSet;

use coursecraft_course::{
    Course, CourseLanguage, LanguagePart, MAX_COURSE_LANGUAGES, MAX_LANGUAGE_NAME_CHARS,
    is_language_tag_valid, media_slot_role,
};
use coursecraft_format::languages::{
    LanguageError, can_add_language, language_media, language_problem, language_status,
    language_texts, remove_unused, set_language_file, set_translation,
};
use serde_json::{Value as Json, json};

use super::{bad, keep_valid, obj, opt, req};
use crate::{EngineError, Result, Session};

/// Commands on one slide that give texts new ids: copies, and lists whose
/// ids are positions. In a course with further languages their translations
/// move along, so these commands take in the whole course.
const MOVES_TEXTS: &[&str] = &[
    "chart.paste",
    "chart.set_data",
    "layer.duplicate",
    "layer.paste",
    "object.duplicate",
    "object.duplicate_state",
    "object.paste",
    "object.rename_state",
    "object.set_input",
    "question.convert_slide",
    "question.remove_accepted",
    "question.remove_word_bank_distractor",
    "question.set",
    "table.delete_column",
    "table.delete_row",
    "table.insert_column",
    "table.insert_row",
];

/// Whether translations may have to move along with what `command` does to one
/// slide. In a course with components that is any command: a part of a copy
/// that no longer reads as its component gets texts of its own.
pub(crate) fn moves_translations(course: &Course, command: &str, params: &Json) -> bool {
    !course.languages.is_empty()
        && (renumbers_texts(command, params) || course.has_component_data())
}

/// Whether `command` can put a text under an id that had another text.
pub(crate) fn renumbers_texts(command: &str, params: &Json) -> bool {
    MOVES_TEXTS.contains(&command)
        // A new kind can have the rows of a table in another order.
        || (command == "object.update" && params.get("kind").is_some())
}

/// Every language's texts go where their items went. Each move is the end of a
/// text's id before and after (`None`: the item is gone, and its texts with it).
/// Commands that shift the items of a list call this: the words alone cannot
/// say which of two equal items a translation belongs to.
pub(super) fn move_texts(course: &mut Course, moves: &[(String, Option<String>)]) {
    for language in &mut course.languages {
        let held: Vec<_> = moves
            .iter()
            .filter_map(|(from, to)| {
                let id = language.texts.keys().find(|id| id.ends_with(from))?.clone();
                let owner = id.strip_suffix(from)?.to_owned();
                Some((owner, to, language.texts.remove(&id)?))
            })
            .collect();
        for (owner, to, text) in held {
            if let Some(to) = to {
                language.texts.insert(format!("{owner}{to}"), text);
            }
        }
    }
}

/// The moves of a list of `len` items when the one at `index` is removed, or,
/// with `added`, when one is put in before it. `end` is the end of an item's id.
pub(super) fn shifted(
    len: usize,
    index: usize,
    added: bool,
    end: impl Fn(usize) -> String,
) -> Vec<(String, Option<String>)> {
    (index..len)
        .map(|i| {
            let to = if added {
                Some(i.saturating_add(1))
            } else {
                (i != index).then(|| i.saturating_sub(1))
            };
            (end(i), to.map(&end))
        })
        .collect()
}

/// A rule saying that two items of a list, before and after, are one.
pub(super) type SameItem<T> = fn(&T, &T) -> bool;

/// Where each of the `new` items was among the `old` ones: by each rule of
/// `passes` in turn, then the one in its place when that one is left over.
/// `None` for a new one.
pub(super) fn item_origins<T>(old: &[T], new: &[T], passes: &[SameItem<T>]) -> Vec<Option<usize>> {
    let mut origins = vec![None; new.len()];
    let mut taken = vec![false; old.len()];
    for same in passes {
        for (origin, item) in origins.iter_mut().zip(new) {
            if origin.is_none()
                && let Some((index, used)) = old
                    .iter()
                    .zip(taken.iter_mut())
                    .enumerate()
                    .find_map(|(i, (o, used))| (!*used && same(o, item)).then_some((i, used)))
            {
                *origin = Some(index);
                *used = true;
            }
        }
    }
    for (index, (origin, used)) in origins.iter_mut().zip(taken.iter_mut()).enumerate() {
        if origin.is_none() && !*used {
            *origin = Some(index);
            *used = true;
        }
    }
    origins
}

/// The moves of a list of `old_len` items that now stand as `origins` says.
pub(super) fn reordered(
    old_len: usize,
    origins: &[Option<usize>],
    end: impl Fn(usize) -> String,
) -> Vec<(String, Option<String>)> {
    (0..old_len)
        .map(|old| {
            let new = origins.iter().position(|origin| *origin == Some(old));
            (end(old), new.map(&end))
        })
        .collect()
}

pub(super) fn refused(error: LanguageError) -> EngineError {
    match error {
        LanguageError::NoLanguage(_) | LanguageError::NoText(_) | LanguageError::NoSlot(_) => {
            EngineError::NotFound(error.to_string())
        }
        _ => EngineError::Invalid(error.to_string()),
    }
}

fn language_mut<'a>(s: &'a mut Session, tag: &str) -> Result<&'a mut CourseLanguage> {
    s.course
        .course_language_mut(tag)
        .ok_or_else(|| refused(LanguageError::NoLanguage(tag.chars().take(64).collect())))
}

fn free_tag(s: &Session, cmd: &str, tag: &str) -> Result<()> {
    if !is_language_tag_valid(tag) {
        return Err(bad(cmd, "a language is a tag such as fr or fr-CA"));
    }
    if !can_add_language(&s.course, tag) {
        return Err(EngineError::Invalid(format!(
            "the course already has the language {tag}"
        )));
    }
    Ok(())
}

/// A course that plays in its main language must play in `tag` too: a
/// translation can break a rule a text has (two answers that read the same).
pub(super) fn plays_in(s: &Session, was_valid: bool, tag: &str) -> Result<()> {
    if !was_valid {
        return Ok(());
    }
    match language_problem(&s.course, tag) {
        Some(problem) => Err(EngineError::Invalid(problem.to_string())),
        None => Ok(()),
    }
}

fn status_json(course: &Course, language: &CourseLanguage) -> Json {
    let status = language_status(course, &language.tag).unwrap_or_default();
    json!({
        "language": language.tag,
        "name": language.display_name(),
        "parts": LanguagePart::ALL
            .into_iter()
            .filter(|part| language.translates(*part))
            .map(LanguagePart::id)
            .collect::<Vec<_>>(),
        "part_status": status
            .parts
            .iter()
            .map(|(part, count)| {
                let count = json!({ "total": count.total, "done": count.done });
                (part.id().to_owned(), count)
            })
            .collect::<serde_json::Map<_, _>>(),
        "texts": status.texts,
        "translated": status.translated,
        "missing": status.missing,
        "out_of_date": status.out_of_date,
        "broken": status.broken,
        "files": status.files,
        "files_out_of_date": status.files_out_of_date,
        "unused": status.unused,
    })
}

/// Without `language`: how far every language is. With it: every text and
/// media slot of that language too.
pub(super) fn language_report(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "language.report";
    let course = &s.course;
    let Some(tag) = opt::<String>(C, p, "language")? else {
        let languages: Vec<Json> = course
            .languages
            .iter()
            .map(|language| status_json(course, language))
            .collect();
        return Ok(json!({ "main": course.main_language(), "languages": languages }));
    };
    let language = course
        .course_language(&tag)
        .ok_or_else(|| refused(LanguageError::NoLanguage(tag.chars().take(64).collect())))?;
    let mut report = status_json(course, language);
    let texts: Vec<Json> = language_texts(course, &tag)
        .unwrap_or_default()
        .into_iter()
        .map(|text| {
            json!({
                "id": text.id,
                "source": text.source,
                "text": text.text,
                "state": text.state.id(),
            })
        })
        .collect();
    let files: Vec<Json> = language_media(course, &tag)
        .unwrap_or_default()
        .into_iter()
        .map(|file| {
            json!({
                "slot": file.slot,
                "source": file.source,
                "src": file.src,
                "out_of_date": file.out_of_date,
            })
        })
        .collect();
    if let Some(map) = report.as_object_mut() {
        map.insert("text_list".to_owned(), Json::Array(texts));
        map.insert("file_list".to_owned(), Json::Array(files));
    }
    Ok(report)
}

/// The name learners see; `None` for the language's own.
fn name_param(cmd: &str, p: &Json) -> Result<Option<String>> {
    let name = opt::<String>(cmd, p, "name")?
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let too_long = |name: &String| {
        name.chars().count() > MAX_LANGUAGE_NAME_CHARS || name.chars().any(char::is_control)
    };
    if name.as_ref().is_some_and(too_long) {
        return Err(EngineError::Invalid(format!(
            "a language name has 1 to {MAX_LANGUAGE_NAME_CHARS} characters and no control characters"
        )));
    }
    Ok(name)
}

/// The parts to switch off for `parts`, the ones that are on; `None` when it
/// is left out.
fn parts_param(cmd: &str, p: &Json) -> Result<Option<BTreeSet<LanguagePart>>> {
    let Some(on) = opt::<Vec<LanguagePart>>(cmd, p, "parts")? else {
        return Ok(None);
    };
    if on.is_empty() {
        return Err(bad(cmd, "a language translates at least one part"));
    }
    Ok(Some(
        LanguagePart::ALL
            .into_iter()
            .filter(|part| !on.contains(part))
            .collect(),
    ))
}

pub(super) fn language_add(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "language.add";
    let was_valid = s.is_playable();
    let tag = req::<String>(C, p, "language")?.trim().to_owned();
    free_tag(s, C, &tag)?;
    if s.course.shown.is_some() {
        return Err(EngineError::Invalid(
            "this course shows one language of another course: change the course language first"
                .to_owned(),
        ));
    }
    // Checked here too: a course that already had errors is not validated.
    if s.course.languages.len() >= MAX_COURSE_LANGUAGES {
        return Err(EngineError::Invalid(format!(
            "a course holds at most {MAX_COURSE_LANGUAGES} further languages"
        )));
    }
    let mut language = CourseLanguage::new(tag.clone());
    language.name = name_param(C, p)?;
    language.off = parts_param(C, p)?.unwrap_or_default();
    s.course.languages.push(language);
    keep_valid(s, was_valid)?;
    Ok(json!({ "language": tag }))
}

pub(super) fn language_update(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "language.update";
    let was_valid = s.is_playable();
    let tag: String = req(C, p, "language")?;
    language_mut(s, &tag)?;
    // Read before anything changes.
    let mut switched_on = false;
    if let Some(off) = parts_param(C, p)? {
        let language = language_mut(s, &tag)?;
        switched_on = !language.off.is_subset(&off);
        language.off = off;
    }
    if let Some(new_tag) = opt::<String>(C, p, "tag")? {
        let new_tag = new_tag.trim().to_owned();
        // Its own tag in another spelling (`fr-ca` for `fr-CA`) is free.
        if !coursecraft_course::same_language_tag(&tag, &new_tag) {
            free_tag(s, C, &new_tag)?;
        } else if !is_language_tag_valid(&new_tag) {
            return Err(bad(C, "a language is a tag such as fr or fr-CA"));
        }
        language_mut(s, &tag)?.tag.clone_from(&new_tag);
        set_name(s, p, &new_tag)?;
        plays_in(s, was_valid, &new_tag)?;
    } else {
        set_name(s, p, &tag)?;
        // What was set while a part was off was not checked.
        if switched_on {
            plays_in(s, was_valid, &tag)?;
        }
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

fn set_name(s: &mut Session, p: &Json, tag: &str) -> Result<()> {
    const C: &str = "language.update";
    if obj(C, p)?.contains_key("name") {
        let name = name_param(C, p)?;
        language_mut(s, tag)?.name = name;
    }
    Ok(())
}

pub(super) fn language_remove(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "language.remove";
    let tag: String = req(C, p, "language")?;
    language_mut(s, &tag)?;
    s.course
        .languages
        .retain(|language| !coursecraft_course::same_language_tag(&language.tag, &tag));
    Ok(Json::Null)
}

/// The text is in the form the report gives: `<g id="r0">…</g>` around each
/// formatted part, with `&amp;`, `&lt;` and `&gt;`.
pub(super) fn language_set_text(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "language.set_text";
    let was_valid = s.is_playable();
    let tag: String = req(C, p, "language")?;
    let id: String = req(C, p, "id")?;
    if !obj(C, p)?.contains_key("text") {
        return Err(bad(C, "missing `text` (null removes the translation)"));
    }
    let text: Option<String> = opt(C, p, "text")?;
    set_translation(&mut s.course, &tag, &id, text.as_deref()).map_err(refused)?;
    keep_valid(s, was_valid)?;
    plays_in(s, was_valid, &tag)?;
    Ok(Json::Null)
}

pub(super) fn language_set_file(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "language.set_file";
    let was_valid = s.is_playable();
    let tag: String = req(C, p, "language")?;
    let slot: String = req(C, p, "slot")?;
    if !obj(C, p)?.contains_key("src") {
        return Err(bad(C, "missing `src` (null goes back to the main file)"));
    }
    if media_slot_role(&slot).is_none() {
        return Err(bad(
            C,
            "a slot is a name such as slide/<slide>/object/<object>/image",
        ));
    }
    let src: Option<String> = opt(C, p, "src")?;
    set_language_file(&mut s.course, &tag, &slot, src.as_deref()).map_err(refused)?;
    keep_valid(s, was_valid)?;
    plays_in(s, was_valid, &tag)?;
    Ok(Json::Null)
}

/// Drop texts and files of things the course does not have any more.
pub(super) fn language_remove_unused(s: &mut Session, _p: &Json) -> Result<Json> {
    let removed = remove_unused(&mut s.course);
    if removed.is_empty() {
        s.skip_undo = true;
    }
    Ok(json!({ "removed": removed }))
}
