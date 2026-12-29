//! Media slots a further language may give another file: pictures, those of
//! states, their extra items and picture fills included, sounds, videos, their captions and
//! posters, answer pictures and resource files.
//!
//! A slot is named like a text unit, with its kind as the last part:
//! `slide/<slide>/object/<object>/video`. The kind can be read from the name
//! alone, so a file is listed and packaged even when its slot is gone.
//!
//! The further caption tracks of a clip have no slot: each says its language
//! itself, and they change places when the course is shown in a further one.

use std::collections::BTreeMap;

use crate::{
    ClipMap, Course, FillStyle, LanguageFile, MAX_TRIM_MS, MediaRole, Object, ObjectKind,
    ResourceTarget, Slide, StateExtraKind, caption_tracks::CaptionsShown,
};

/// One slot of the course with the main language's file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSlot<'a> {
    pub id: String,
    pub role: MediaRole,
    /// Empty when the slot holds no file (a clip without captions).
    pub src: &'a str,
}

/// The kind of media a slot name stands for. `None` for a name no slot has.
#[must_use]
pub fn media_slot_role(slot: &str) -> Option<MediaRole> {
    let (owner, kind) = slot.rsplit_once('/')?;
    let on_slide = owner.starts_with("slide/") || owner.starts_with("master/");
    let object = on_slide && owner.contains("/object/");
    let of_state = object && owner.split('/').nth(4) == Some("state");
    let of_extra = of_state && owner.rsplit('/').nth(1) == Some("extra");
    match kind {
        "image" if of_extra => Some(MediaRole::StateExtraImage),
        "image" if of_state => Some(MediaRole::StateImage),
        "fill" if object => Some(MediaRole::PictureFill),
        "image" if object => Some(MediaRole::Image),
        "audio" if object => Some(MediaRole::Audio),
        "video" if object => Some(MediaRole::Video),
        "captions" if object => Some(MediaRole::Caption),
        "poster" if object => Some(MediaRole::VideoPoster),
        "picture" if on_slide && owner.contains("/question/choice/") => {
            Some(MediaRole::ChoicePicture)
        }
        "file" if owner.starts_with("resource/") => Some(MediaRole::ResourceFile),
        _ => None,
    }
}

fn object_slots(object: &Object) -> Vec<(&'static str, MediaRole, &str)> {
    if object.is_placeholder() {
        return Vec::new();
    }
    match &object.kind {
        ObjectKind::Image { src, .. } => vec![("image", MediaRole::Image, src.as_str())],
        ObjectKind::Audio { src, captions, .. } => vec![
            ("audio", MediaRole::Audio, src.as_str()),
            (
                "captions",
                MediaRole::Caption,
                captions.as_deref().unwrap_or_default(),
            ),
        ],
        ObjectKind::Video {
            src,
            captions,
            poster,
            ..
        } => vec![
            ("video", MediaRole::Video, src.as_str()),
            (
                "captions",
                MediaRole::Caption,
                captions.as_deref().unwrap_or_default(),
            ),
            (
                "poster",
                MediaRole::VideoPoster,
                poster.as_deref().unwrap_or_default(),
            ),
        ],
        _ => Vec::new(),
    }
}

/// The pictures an object is filled with and its states show.
fn look_slots(object: &Object) -> Vec<(String, MediaRole, &str)> {
    if object.is_placeholder() {
        return Vec::new();
    }
    let fill = object_fill(&object.kind).and_then(FillStyle::picture_src);
    let mut out: Vec<(String, MediaRole, &str)> = fill
        .map(|src| ("fill".to_owned(), MediaRole::PictureFill, src))
        .into_iter()
        .collect();
    for state in &object.states {
        let name = &state.name;
        if let Some(src) = state.fill_style.as_ref().and_then(FillStyle::picture_src) {
            out.push((format!("state/{name}/fill"), MediaRole::PictureFill, src));
        }
        if let Some(src) = &state.src {
            let kind = format!("state/{name}/image");
            out.push((kind, MediaRole::StateImage, src.trim()));
        }
        for extra in &state.extras {
            let at = format!("state/{name}/extra/{}", extra.id);
            let (image, style) = match &extra.kind {
                StateExtraKind::Image { src, .. } => (Some(src.as_str()), None),
                StateExtraKind::Shape { fill_style, .. } => (None, fill_style.as_ref()),
                StateExtraKind::Path { path } => (None, path.fill_style.as_ref()),
                StateExtraKind::Text { .. } => (None, None),
            };
            if let Some(src) = image {
                out.push((format!("{at}/image"), MediaRole::StateExtraImage, src));
            }
            if let Some(src) = style.and_then(FillStyle::picture_src) {
                out.push((format!("{at}/fill"), MediaRole::PictureFill, src));
            }
        }
    }
    out
}

fn object_fill(kind: &ObjectKind) -> Option<&FillStyle> {
    match kind {
        ObjectKind::Shape { fill_style, .. } | ObjectKind::Button { fill_style, .. } => {
            fill_style.as_ref()
        }
        ObjectKind::Path { path } => path.fill_style.as_ref(),
        _ => None,
    }
}

fn object_fill_mut(kind: &mut ObjectKind) -> Option<&mut FillStyle> {
    match kind {
        ObjectKind::Shape { fill_style, .. } | ObjectKind::Button { fill_style, .. } => {
            fill_style.as_mut()
        }
        ObjectKind::Path { path } => path.fill_style.as_mut(),
        _ => None,
    }
}

fn slide_slots<'a>(owner: &str, slide: &'a Slide, out: &mut Vec<MediaSlot<'a>>) {
    let objects = slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.objects.iter()));
    for object in objects {
        let files = object_slots(object)
            .into_iter()
            .map(|(kind, role, src)| (kind.to_owned(), role, src))
            .chain(look_slots(object));
        for (kind, role, src) in files {
            out.push(MediaSlot {
                id: format!("{owner}/{}/object/{}/{kind}", slide.id, object.id),
                role,
                src,
            });
        }
    }
    for choice in slide.question.iter().flat_map(|q| &q.choices) {
        if let Some(picture) = &choice.picture {
            out.push(MediaSlot {
                id: format!("{owner}/{}/question/choice/{}/picture", slide.id, choice.id),
                role: MediaRole::ChoicePicture,
                src: &picture.src,
            });
        }
    }
}

/// The slots of one slide of a scene or a bank.
#[must_use]
pub fn slide_media_slots(slide: &Slide) -> Vec<MediaSlot<'_>> {
    let mut out = Vec::new();
    slide_slots("slide", slide, &mut out);
    out
}

/// Every slot of the course, in play order, then banks, masters and resources.
#[must_use]
pub fn language_media_slots(course: &Course) -> Vec<MediaSlot<'_>> {
    let mut out = Vec::new();
    for slide in course
        .slides()
        .chain(course.banks.iter().flat_map(|bank| bank.slides.iter()))
    {
        slide_slots("slide", slide, &mut out);
    }
    for master in &course.masters {
        slide_slots("master", master, &mut out);
    }
    for resource in &course.resources {
        if let ResourceTarget::File { src } = &resource.target {
            out.push(MediaSlot {
                id: format!("resource/{}/file", resource.id),
                role: MediaRole::ResourceFile,
                src,
            });
        }
    }
    out
}

/// What became of one file of a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageFileState {
    /// The file replaces the main language's.
    Used,
    /// The slot holds another file than when this one was chosen.
    OutOfDate,
}

/// Whether `file` replaces what its slot holds now.
#[must_use]
pub fn language_file_state(file: &LanguageFile, current: &str) -> LanguageFileState {
    match &file.source {
        Some(source) if source != current => LanguageFileState::OutOfDate,
        _ => LanguageFileState::Used,
    }
}

/// The file to put in a slot that holds `current`, if there is one.
pub(crate) fn replacement<'a>(
    files: &'a BTreeMap<String, LanguageFile>,
    slot: &str,
    current: &str,
) -> Option<&'a str> {
    files
        .get(slot)
        .filter(|file| language_file_state(file, current) == LanguageFileState::Used)
        .map(|file| file.src.as_str())
        .filter(|src| !src.trim().is_empty())
}

/// Give every slot its replacement file. Files for slots the course does not
/// have, and out-of-date ones, change nothing.
///
/// A replaced sound or video is a finished clip: it plays whole, and the cue
/// points keep their time from the start of the clip as it is heard.
///
/// [`Course::captions_language`] is the language of the captions now and `main` the one the
/// course was in: the captions a clip has in several languages change places by them.
pub fn apply_language_media(
    course: &mut Course,
    main: &str,
    files: &BTreeMap<String, LanguageFile>,
) {
    let language = course.captions_language().unwrap_or("en").to_owned();
    let shown = CaptionsShown {
        main,
        language: &language,
        own_recording: false,
    };
    for slide in course
        .scenes
        .iter_mut()
        .flat_map(|scene| scene.slides.iter_mut())
        .chain(
            course
                .banks
                .iter_mut()
                .flat_map(|bank| bank.slides.iter_mut()),
        )
    {
        apply_to_slide("slide", slide, files, shown);
    }
    for master in &mut course.masters {
        apply_to_slide("master", master, files, shown);
    }
    for resource in &mut course.resources {
        if let ResourceTarget::File { src } = &mut resource.target
            && let Some(new) = replacement(files, &format!("resource/{}/file", resource.id), src)
        {
            new.clone_into(src);
        }
    }
}

fn apply_to_slide(
    owner: &str,
    slide: &mut Slide,
    files: &BTreeMap<String, LanguageFile>,
    shown: CaptionsShown<'_>,
) {
    let slide_id = slide.id.clone();
    for object in slide.objects.iter_mut().chain(
        slide
            .layers
            .iter_mut()
            .flat_map(|layer| layer.objects.iter_mut()),
    ) {
        if !object.is_placeholder() {
            let prefix = format!("{owner}/{slide_id}/object/{}", object.id);
            apply_to_object(&prefix, object, files, shown);
        }
    }
    for choice in slide.question.iter_mut().flat_map(|q| &mut q.choices) {
        let slot = format!("{owner}/{slide_id}/question/choice/{}/picture", choice.id);
        if let Some(picture) = &mut choice.picture
            && let Some(new) = replacement(files, &slot, &picture.src)
        {
            new.clone_into(&mut picture.src);
        }
    }
}

fn replace_optional(
    files: &BTreeMap<String, LanguageFile>,
    slot: &str,
    current: &mut Option<String>,
) -> bool {
    let new = replacement(files, slot, current.as_deref().unwrap_or_default());
    if let Some(new) = new {
        *current = Some(new.to_owned());
    }
    new.is_some()
}

fn replace_fill(files: &BTreeMap<String, LanguageFile>, slot: &str, fill: Option<&mut FillStyle>) {
    if let Some(FillStyle::Picture { src, .. }) = fill
        && let Some(new) = replacement(files, slot, src)
    {
        new.clone_into(src);
    }
}

fn apply_look(prefix: &str, object: &mut Object, files: &BTreeMap<String, LanguageFile>) {
    replace_fill(
        files,
        &format!("{prefix}/fill"),
        object_fill_mut(&mut object.kind),
    );
    for state in &mut object.states {
        let prefix = format!("{prefix}/state/{}", state.name);
        replace_fill(files, &format!("{prefix}/fill"), state.fill_style.as_mut());
        if let Some(src) = &mut state.src
            && let Some(new) = replacement(files, &format!("{prefix}/image"), src.trim())
        {
            new.clone_into(src);
        }
        for extra in &mut state.extras {
            let prefix = format!("{prefix}/extra/{}", extra.id);
            match &mut extra.kind {
                StateExtraKind::Image { src, .. } => {
                    if let Some(new) = replacement(files, &format!("{prefix}/image"), src) {
                        new.clone_into(src);
                    }
                }
                StateExtraKind::Shape { fill_style, .. } => {
                    replace_fill(files, &format!("{prefix}/fill"), fill_style.as_mut());
                }
                StateExtraKind::Path { path } => {
                    replace_fill(files, &format!("{prefix}/fill"), path.fill_style.as_mut());
                }
                StateExtraKind::Text { .. } => {}
            }
        }
    }
}

fn apply_to_object(
    prefix: &str,
    object: &mut Object,
    files: &BTreeMap<String, LanguageFile>,
    mut shown: CaptionsShown<'_>,
) {
    apply_look(prefix, object, files);
    match &mut object.kind {
        ObjectKind::Image { src, .. } => {
            if let Some(new) = replacement(files, &format!("{prefix}/image"), src) {
                new.clone_into(src);
            }
        }
        ObjectKind::Audio {
            src,
            captions,
            caption_tracks,
            narration,
            trim,
            cuts,
            splits,
            ..
        } => {
            if let Some(new) = replacement(files, &format!("{prefix}/audio"), src) {
                new.clone_into(src);
                shown.own_recording = true;
                // It says what the main language's recording says.
                *narration = None;
                *trim = None;
                cuts.clear();
                splits.clear();
            }
            let before = captions.clone();
            let gives = replace_optional(files, &format!("{prefix}/captions"), captions);
            shown.apply(before, gives, captions, caption_tracks);
        }
        ObjectKind::Video {
            src,
            captions,
            caption_tracks,
            poster,
            trim,
            cuts,
            splits,
            cues,
            ..
        } => {
            if let Some(new) = replacement(files, &format!("{prefix}/video"), src) {
                new.clone_into(src);
                shown.own_recording = true;
                let map = ClipMap::new(*trim, cuts, None);
                for cue in cues.iter_mut() {
                    cue.at_ms = clip_cue_ms(&map, cue.at_ms_u64());
                }
                cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
                *trim = None;
                cuts.clear();
                splits.clear();
            }
            let before = captions.clone();
            let gives = replace_optional(files, &format!("{prefix}/captions"), captions);
            shown.apply(before, gives, captions, caption_tracks);
            replace_optional(files, &format!("{prefix}/poster"), poster);
        }
        _ => {}
    }
}

/// A cue's time from the start of the clip as it is heard. A cue in a removed
/// part never fires, so it moves to the latest time a clip can have; the
/// triggers that name it stay valid.
fn clip_cue_ms(map: &ClipMap, at_ms: u64) -> f64 {
    if at_ms < map.effective_start_ms() {
        return 0.0;
    }
    map.file_to_clip_ms(at_ms).unwrap_or(MAX_TRIM_MS) as f64
}
