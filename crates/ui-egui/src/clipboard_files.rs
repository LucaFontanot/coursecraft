//! The files that copied triggers open. A trigger names an entry of its course's resources by
//! an id that means something else in another course, so the entries travel with the copy and
//! are matched again on paste by their file and its content.

use std::collections::BTreeSet;

use coursecraft_course::{Action, Course, Resource, ResourceTarget, Slide, Trigger, TriggerOrigin};
use serde_json::Value as Json;

use crate::Editor;
use crate::clipboard::{Clipboard, ClipboardKind};
use crate::clipboard_media::{self, ClipMedia, Imported};

/// The file of a resource that has one.
fn file_of(resource: &Resource) -> Option<&str> {
    match &resource.target {
        ResourceTarget::File { src } => Some(src),
        ResourceTarget::Url { .. } => None,
    }
}

/// The resources of `course` whose file one of `triggers` opens.
pub(crate) fn opened_by<'a>(
    course: &Course,
    triggers: impl IntoIterator<Item = &'a Trigger>,
) -> Vec<Resource> {
    let ids: BTreeSet<&str> = triggers
        .into_iter()
        .filter_map(|trigger| match &trigger.action {
            Action::OpenFile { resource, .. } => Some(resource.as_str()),
            _ => None,
        })
        .collect();
    course
        .resources
        .iter()
        .filter(|r| ids.contains(r.id.as_str()) && file_of(r).is_some())
        .cloned()
        .collect()
}

/// [`opened_by`] for every trigger of `slides`.
pub(crate) fn opened_by_slides(course: &Course, slides: &[Slide]) -> Vec<Resource> {
    let on_layers = slides.iter().flat_map(|s| &s.layers);
    opened_by(
        course,
        slides
            .iter()
            .flat_map(|s| &s.triggers)
            .chain(on_layers.flat_map(|l| &l.triggers)),
    )
}

/// Add the files of `resources` to the media of a copy.
pub(crate) fn carry(editor: &Editor, resources: &[Resource], media: &mut Vec<ClipMedia>) {
    let held: BTreeSet<String> = media.iter().map(|m| m.src.clone()).collect();
    let keys = resources
        .iter()
        .filter_map(file_of)
        .filter(|src| !held.contains(*src))
        .map(str::to_owned)
        .collect();
    media.extend(clipboard_media::for_keys(editor, &keys));
}

/// Bring the files of the copied `resources` into this project. Returns those whose very file
/// is here now, with the name it has here; the others must not be matched by their name.
pub(crate) fn bring_in(
    editor: &mut Editor,
    media: &[ClipMedia],
    resources: &[Resource],
) -> (Vec<Resource>, Imported) {
    let keys = resources
        .iter()
        .filter_map(file_of)
        .map(str::to_owned)
        .collect();
    let imported = clipboard_media::bring_in_keys(editor, media, &keys);
    let here = resources
        .iter()
        .filter_map(|resource| {
            let src = file_of(resource)?;
            let Some(item) = media.iter().find(|m| m.src == src) else {
                return known(editor, resource);
            };
            let name = imported.renames.get(src).map_or(src, String::as_str);
            let same = editor
                .media
                .get(name)
                .is_some_and(|bytes| item.matches(bytes));
            same.then(|| Resource {
                target: ResourceTarget::File {
                    src: name.to_owned(),
                },
                ..resource.clone()
            })
        })
        .collect();
    (here, imported)
}

/// A resource whose file did not travel counts only when this course has the same entry.
fn known(editor: &Editor, resource: &Resource) -> Option<Resource> {
    let course = &editor.session.course;
    course
        .resources
        .contains(resource)
        .then(|| resource.clone())
}

/// The resources copied with layers, `(entry, content hash)`, whose very file this project has.
/// Layers bring no files along.
pub(crate) fn still_here(editor: &Editor, copied: &[(Resource, Option<String>)]) -> Vec<Resource> {
    copied
        .iter()
        .filter_map(|(resource, hash)| {
            let Some(hash) = hash else {
                return known(editor, resource);
            };
            let bytes = editor.media.get(file_of(resource)?)?;
            (clipboard_media::content_hash(bytes) == *hash).then(|| resource.clone())
        })
        .collect()
}

/// `resources` with the hash of each file, for [`still_here`].
pub(crate) fn with_hashes(
    editor: &Editor,
    resources: Vec<Resource>,
) -> Vec<(Resource, Option<String>)> {
    resources
        .into_iter()
        .map(|resource| {
            let hash = file_of(&resource)
                .and_then(|src| editor.media.get(src))
                .map(|bytes| clipboard_media::content_hash(bytes));
            (resource, hash)
        })
        .collect()
}

/// This course's entry for the file of `resource`, the one with the same id first.
fn held_here<'a>(course: &'a Course, resource: &Resource) -> Option<&'a Resource> {
    let same = || {
        course
            .resources
            .iter()
            .filter(|r| r.target == resource.target)
    };
    same()
        .find(|r| r.id == resource.id)
        .or_else(|| same().next())
}

/// The commands that list the files of `resources` which this course does not list yet.
pub(crate) fn missing_steps(course: &Course, resources: &[Resource]) -> Vec<(String, Json)> {
    let mut added: Vec<&ResourceTarget> = Vec::new();
    resources
        .iter()
        .filter_map(|resource| {
            if held_here(course, resource).is_some() || added.contains(&&resource.target) {
                return None;
            }
            added.push(&resource.target);
            Some(add_step(resource))
        })
        .collect()
}

/// The commands that add `files`, in order.
pub(crate) fn add_steps(files: &[Resource]) -> Vec<(String, Json)> {
    files.iter().map(add_step).collect()
}

fn add_step(resource: &Resource) -> (String, Json) {
    (
        "resource.add".to_owned(),
        serde_json::json!({ "title": resource.title, "target": resource.target }),
    )
}

/// The `uid` of the slide or master `id`, when it has one.
pub(crate) fn uid_of(course: &Course, id: &str) -> Option<String> {
    let slide = course.slide(id).or_else(|| course.master(id))?;
    (!slide.uid.is_empty()).then(|| slide.uid.clone())
}

/// A clipboard payload of `triggers`, copied from the list that is shown.
pub(crate) fn of_triggers(editor: &Editor, triggers: Vec<Trigger>) -> Clipboard {
    let course = &editor.session.course;
    let slide = editor.selection.slide.clone();
    let resources = opened_by(course, &triggers);
    let mut media = Vec::new();
    carry(editor, &resources, &mut media);
    Clipboard {
        source_uid: uid_of(course, &slide),
        resources,
        media,
        ..Clipboard::for_triggers(Some(slide), editor.selection.layer.clone(), triggers)
    }
}

/// Paste a payload of triggers on `layer` of `slide_id`. A seek keeps its cue only where that
/// very cue is, and a file is the same file or the trigger does not come along.
pub(crate) fn paste_triggers(
    editor: &mut Editor,
    slide_id: &str,
    layer: Option<&str>,
    clipboard: &Clipboard,
) {
    if clipboard.kind != ClipboardKind::Triggers {
        return;
    }
    let mut triggers = clipboard.triggers.clone();
    let course = &editor.session.course;
    if let Some(slide) = course.slide(slide_id).or_else(|| course.master(slide_id)) {
        let from = TriggerOrigin {
            slide: clipboard.source_slide.as_deref(),
            uid: clipboard.source_uid.as_deref(),
            layer: clipboard.source_layer.as_deref(),
        };
        for trigger in &mut triggers {
            slide.settle_pasted_seek(&mut trigger.action, from, layer);
        }
    }
    let (here, imported) = bring_in(editor, &clipboard.media, &clipboard.resources);
    let added = point_at_files(&editor.session.course, &here, &mut triggers);
    let before = editor.session.revision;
    crate::triggers::paste_triggers_with(editor, slide_id, layer, &triggers, &added);
    if editor.session.revision == before {
        // Nothing was pasted, so nothing uses the files that came along.
        editor.media.truncate(imported.media_len_before);
        editor.clear_transcript_cache();
    }
}

/// Give the triggers that open a file the id of that file in `course`. Returns the entries
/// that must be added for it, with the ids they will get. A trigger whose file is not among
/// `here` names no entry.
fn point_at_files(course: &Course, here: &[Resource], triggers: &mut [Trigger]) -> Vec<Resource> {
    let mut course = std::borrow::Cow::Borrowed(course.resources.as_slice());
    let listed = course.len();
    for trigger in triggers {
        let Action::OpenFile { resource: id, .. } = &mut trigger.action else {
            continue;
        };
        let Some(wanted) = here.iter().find(|r| r.id == *id) else {
            id.clear();
            continue;
        };
        let fresh = coursecraft_engine::fresh_resource_id(&course);
        let same = || course.iter().filter(|r| r.target == wanted.target);
        let found = same()
            .find(|r| r.id == wanted.id)
            .or_else(|| same().next())
            .map(|r| r.id.clone());
        *id = found.unwrap_or_else(|| {
            let entry = Resource {
                id: fresh.clone(),
                ..wanted.clone()
            };
            course.to_mut().push(entry);
            fresh
        });
    }
    course.get(listed..).unwrap_or_default().to_vec()
}
