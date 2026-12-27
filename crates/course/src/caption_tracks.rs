//! Several caption files for one sound or video, one per language, and the learner's
//! choice among them (see "Captions" in `docs/spec/course-model.md`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    Course, CourseLanguage, LanguagePart, MAX_LANGUAGE_TAG_BYTES, Object, ObjectKind, Slide,
    is_language_tag_valid, language_media::replacement, language_own_name, same_language_tag,
};

/// The most caption tracks a clip may have beside its first one.
pub const MAX_CAPTION_TRACKS: usize = 15;

/// The longest name an author can give a caption track, in characters.
pub const MAX_CAPTION_TRACK_NAME_CHARS: usize = 60;

/// One more caption file of a sound or video, in another language than the course's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptionTrack {
    /// A WebVTT file under `media/`.
    pub src: String,
    /// The language of its words, as a BCP 47 tag.
    pub language: String,
    /// What the learner reads in the player; the language's own name when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// A language tag small enough to copy: the captions a learner chose.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CaptionLanguage {
    bytes: [u8; MAX_LANGUAGE_TAG_BYTES],
    len: usize,
}

impl CaptionLanguage {
    /// The language `tag`, unless it is no language tag.
    #[must_use]
    pub fn new(tag: &str) -> Option<Self> {
        if !is_language_tag_valid(tag) {
            return None;
        }
        let mut bytes = [0; MAX_LANGUAGE_TAG_BYTES];
        bytes.get_mut(..tag.len())?.copy_from_slice(tag.as_bytes());
        Some(Self {
            bytes,
            len: tag.len(),
        })
    }

    /// The tag.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .unwrap_or_default()
    }
}

impl std::fmt::Debug for CaptionLanguage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CaptionLanguage({:?})", self.as_str())
    }
}

impl Serialize for CaptionLanguage {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Read a stored caption language; anything that is no tag is no choice.
pub(crate) fn stored_language<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<CaptionLanguage>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(CaptionLanguage::new))
}

/// One language the learner can pick for the captions of a slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptionLanguageOption {
    /// The choice to store: `None` is each clip's first track.
    pub language: Option<CaptionLanguage>,
    /// What the player calls it.
    pub name: String,
}

impl ObjectKind {
    /// The caption tracks beside the first one; none for anything but a sound or video.
    #[must_use]
    pub fn caption_tracks(&self) -> &[CaptionTrack] {
        match self {
            Self::Audio { caption_tracks, .. } | Self::Video { caption_tracks, .. } => {
                caption_tracks
            }
            _ => &[],
        }
    }

    /// The first caption file of a sound or video, in the course's language
    /// ([`Course::captions_language`]).
    #[must_use]
    pub fn captions(&self) -> Option<&str> {
        match self {
            Self::Audio { captions, .. } | Self::Video { captions, .. } => captions.as_deref(),
            _ => None,
        }
    }

    /// Every caption file of a sound or video, the first one first.
    pub fn caption_files(&self) -> impl Iterator<Item = &str> {
        self.captions()
            .into_iter()
            .chain(self.caption_tracks().iter().map(|track| track.src.as_str()))
    }

    /// The caption file a learner who chose `language` reads: the track in that language
    /// (or in another form of it), else the first one the clip has.
    #[must_use]
    pub fn captions_in(&self, language: Option<CaptionLanguage>) -> Option<&str> {
        language
            .and_then(|language| track_in(self.caption_tracks(), language.as_str()))
            .map(|track| track.src.as_str())
            .or_else(|| self.caption_files().next())
    }

    /// The caption file a video or a document in `language` takes
    /// ([`Course::captions_language`]): the clip's own, else the track in that
    /// language (or in another form of it), else none. It has no captions menu,
    /// so another language's track is never put in its place. A course that
    /// names no language takes the first one the clip has.
    #[must_use]
    pub fn file_captions(&self, language: Option<&str>) -> Option<&str> {
        let Some(language) = language else {
            return self.caption_files().next();
        };
        let base = |tag: &str| tag.split(['-', '_']).next().unwrap_or_default().to_owned();
        let tracks = self.caption_tracks();
        let track = || {
            tracks
                .iter()
                .find(|track| same_language_tag(&track.language, language))
                .or_else(|| {
                    tracks
                        .iter()
                        .find(|track| base(&track.language).eq_ignore_ascii_case(&base(language)))
                })
        };
        self.captions()
            .or_else(|| track().map(|track| track.src.as_str()))
    }
}

fn primary(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

fn track_in<'a>(tracks: &'a [CaptionTrack], language: &str) -> Option<&'a CaptionTrack> {
    tracks
        .iter()
        .find(|track| track.language.eq_ignore_ascii_case(language))
        .or_else(|| {
            tracks
                .iter()
                .find(|track| primary(&track.language).eq_ignore_ascii_case(primary(language)))
        })
}

fn objects(slide: &Slide) -> impl Iterator<Item = &Object> {
    slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.objects.iter()))
}

/// The languages a learner can choose for the captions on `slide`: the clips' first
/// tracks ([`Course::captions_language`]), then every other language once, in slide order.
/// Empty when there is no choice.
#[must_use]
pub fn caption_languages(course: &Course, slide: &Slide) -> Vec<CaptionLanguageOption> {
    let mut options: Vec<CaptionLanguageOption> = Vec::new();
    for track in objects(slide).flat_map(|object| object.kind.caption_tracks()) {
        let Some(language) = CaptionLanguage::new(&track.language) else {
            continue;
        };
        let known = options.iter().any(|option| {
            option
                .language
                .is_some_and(|known| known.as_str().eq_ignore_ascii_case(&track.language))
        });
        if !known && options.len() < MAX_CAPTION_TRACKS {
            let name = match track.name.trim() {
                "" => language_own_name(&track.language).unwrap_or(&track.language),
                name => name,
            };
            options.push(CaptionLanguageOption {
                language: Some(language),
                name: name.to_owned(),
            });
        }
    }
    if !options.is_empty() && objects(slide).any(|object| object.kind.captions().is_some()) {
        let name = match course.captions_language() {
            Some(tag) if !tag.trim().is_empty() => language_own_name(tag).unwrap_or(tag),
            _ => course.chrome_string("captionBackgroundAuthor"),
        };
        options.insert(
            0,
            CaptionLanguageOption {
                language: None,
                name: name.to_owned(),
            },
        );
    }
    if options.len() < 2 {
        options.clear();
    }
    options
}

/// Which of `options` a learner who chose `language` reads, as [`ObjectKind::captions_in`]
/// picks the file.
#[must_use]
pub fn caption_language_index(
    options: &[CaptionLanguageOption],
    language: Option<CaptionLanguage>,
) -> usize {
    let Some(wanted) = language else {
        return 0;
    };
    let find = |same: &dyn Fn(&str) -> bool| {
        options
            .iter()
            .position(|option| option.language.is_some_and(|tag| same(tag.as_str())))
    };
    let wanted = wanted.as_str();
    find(&|tag| tag.eq_ignore_ascii_case(wanted))
        .or_else(|| find(&|tag| primary(tag).eq_ignore_ascii_case(primary(wanted))))
        .unwrap_or(0)
}

/// Bring the caption tracks of every clip in line with the parts the further
/// languages translate. A language without captions loses its tracks
/// ([`remove_captions_off`]). The caption files of one that translates nothing
/// else become tracks, unless the clip has one in that language or is full:
/// learners choose it in the captions menu only. Doing it twice changes nothing
/// more.
pub fn apply_caption_parts(course: &mut Course) {
    remove_captions_off(course);
    if course.languages.iter().all(CourseLanguage::is_offered) {
        return;
    }
    for_each_clip(course, |slot, current, tracks, languages| {
        add_caption_only_tracks(slot, current, tracks, languages);
    });
}

/// Take away the caption tracks of the further languages that have captions
/// off, and add none. A file in one language, a video or a document, takes this
/// and not [`apply_caption_parts`]: it has no captions menu, so an added track
/// could become the captions it shows.
pub fn remove_captions_off(course: &mut Course) {
    if course
        .languages
        .iter()
        .all(|language| language.translates(LanguagePart::Captions))
    {
        return;
    }
    for_each_clip(course, |_, _, tracks, languages| {
        remove_tracks_off(tracks, languages);
    });
}

/// Call `change` with the captions slot, the first captions and the tracks of
/// every sound and video.
fn for_each_clip(
    course: &mut Course,
    mut change: impl FnMut(&str, &str, &mut Vec<CaptionTrack>, &[CourseLanguage]),
) {
    let languages = std::mem::take(&mut course.languages);
    let slides = course
        .scenes
        .iter_mut()
        .flat_map(|scene| scene.slides.iter_mut())
        .chain(
            course
                .banks
                .iter_mut()
                .flat_map(|bank| bank.slides.iter_mut()),
        )
        .map(|slide| ("slide", slide))
        .chain(course.masters.iter_mut().map(|master| ("master", master)));
    for (owner, slide) in slides {
        let objects = slide.objects.iter_mut().chain(
            slide
                .layers
                .iter_mut()
                .flat_map(|layer| layer.objects.iter_mut()),
        );
        for object in objects.filter(|object| !object.is_placeholder()) {
            if let ObjectKind::Audio {
                captions,
                caption_tracks,
                ..
            }
            | ObjectKind::Video {
                captions,
                caption_tracks,
                ..
            } = &mut object.kind
            {
                let slot = format!("{owner}/{}/object/{}/captions", slide.id, object.id);
                let current = captions.as_deref().unwrap_or_default();
                change(&slot, current, caption_tracks, &languages);
            }
        }
    }
    course.languages = languages;
}

fn remove_tracks_off(tracks: &mut Vec<CaptionTrack>, languages: &[CourseLanguage]) {
    tracks.retain(|track| {
        !languages.iter().any(|language| {
            !language.translates(LanguagePart::Captions)
                && same_language_tag(&language.tag, &track.language)
        })
    });
}

/// Give the clip whose captions are in `slot`, `current` now, the tracks of the
/// languages with only captions. Returns those it has no room for.
fn add_caption_only_tracks<'a>(
    slot: &str,
    current: &str,
    tracks: &mut Vec<CaptionTrack>,
    languages: &'a [CourseLanguage],
) -> Vec<&'a CourseLanguage> {
    let mut no_room = Vec::new();
    for language in languages.iter().filter(|language| !language.is_offered()) {
        if language.uses_slot(slot)
            && let Some(src) = replacement(&language.media, slot, current)
            && !tracks
                .iter()
                .any(|track| same_language_tag(&track.language, &language.tag))
        {
            if tracks.len() >= MAX_CAPTION_TRACKS {
                no_room.push(language);
                continue;
            }
            tracks.push(CaptionTrack {
                src: src.to_owned(),
                language: language.tag.clone(),
                name: language.name.clone().unwrap_or_default(),
            });
        }
    }
    no_room
}

/// A clip that cannot take the captions of every language with only captions.
pub(crate) struct FullClip<'a> {
    pub(crate) slide: &'a str,
    pub(crate) object: &'a str,
    /// The languages learners do not get for it.
    pub(crate) languages: Vec<&'a CourseLanguage>,
}

/// The clips [`apply_caption_parts`] leaves captions out of, because they have
/// [`MAX_CAPTION_TRACKS`] already.
pub(crate) fn full_clips(course: &Course) -> Vec<FullClip<'_>> {
    if course.languages.iter().all(CourseLanguage::is_offered) {
        return Vec::new();
    }
    let slides = course
        .slides()
        .chain(course.banks.iter().flat_map(|bank| bank.slides.iter()))
        .map(|slide| ("slide", slide))
        .chain(course.masters.iter().map(|master| ("master", master)));
    let clips = slides.flat_map(|(owner, slide)| objects(slide).map(move |o| (owner, slide, o)));
    clips
        .filter(|(_, _, object)| {
            matches!(
                object.kind,
                ObjectKind::Audio { .. } | ObjectKind::Video { .. }
            ) && !object.is_placeholder()
        })
        .filter_map(|(owner, slide, object)| {
            let slot = format!("{owner}/{}/object/{}/captions", slide.id, object.id);
            let mut tracks = object.kind.caption_tracks().to_vec();
            let current = object.kind.captions().unwrap_or_default();
            remove_tracks_off(&mut tracks, &course.languages);
            let languages = add_caption_only_tracks(&slot, current, &mut tracks, &course.languages);
            (!languages.is_empty()).then_some(FullClip {
                slide: &slide.id,
                object: &object.id,
                languages,
            })
        })
        .collect()
}

/// How a clip's captions change when the course is shown in a further language.
#[derive(Clone, Copy)]
pub(crate) struct CaptionsShown<'a> {
    /// The language of the course itself, which the clip's first file is in.
    pub(crate) main: &'a str,
    /// The language it is shown in.
    pub(crate) language: &'a str,
    /// That language has its own recording, so the times of the clip's captions do not fit.
    pub(crate) own_recording: bool,
}

impl CaptionsShown<'_> {
    /// Make the captions in the shown language the first ones and the main language's one of
    /// the further ones. `before` is the clip's first file in the main language; `captions`
    /// already holds the file the shown language gives the clip, if it `gives` one. A clip
    /// with one caption file is left as it is.
    pub(crate) fn apply(
        self,
        before: Option<String>,
        gives: bool,
        captions: &mut Option<String>,
        tracks: &mut Vec<CaptionTrack>,
    ) {
        if tracks.is_empty() {
            return;
        }
        if same_language_tag(self.main, self.language) {
            // The language has no captions: the main language's stay as they are.
            if self.own_recording {
                tracks.clear();
            }
            return;
        }
        let own = track_in(tracks, self.language).cloned();
        if let Some(own) = &own {
            tracks.retain(|track| track.language != own.language);
        }
        if !gives && let Some(own) = own {
            *captions = Some(own.src);
        } else if !gives && !self.own_recording && is_language_tag_valid(self.main) {
            // Its words are the main language's: they are listed as such, below.
            *captions = None;
        }
        if self.own_recording {
            tracks.clear();
        } else if let Some(src) = before
            && is_language_tag_valid(self.main)
        {
            tracks.retain(|track| !same_language_tag(&track.language, self.main));
            tracks.insert(
                0,
                CaptionTrack {
                    src,
                    language: self.main.to_owned(),
                    name: String::new(),
                },
            );
            tracks.truncate(MAX_CAPTION_TRACKS);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn course(tracks: &str) -> Course {
        let json = format!(
            r#"{{ "schema_version": 1, "id": "c", "title": "C", "language": "en",
                "scenes": [{{ "id": "sc", "title": "S", "slides": [{{
                    "id": "s1", "title": "One", "duration_ms": 1000,
                    "objects": [{{
                        "id": "voice",
                        "kind": {{ "type": "audio", "src": "voice.mp3",
                                   "captions": "voice.vtt"{tracks} }},
                        "frame": {{ "x": 0, "y": 0, "w": 40, "h": 40 }}
                    }}]
                }}] }}] }}"#
        );
        Course::from_json(&json).expect("course")
    }

    const TWO: &str = r#", "caption_tracks": [
        { "src": "it.vtt", "language": "it" },
        { "src": "br.vtt", "language": "pt-BR", "name": "Brasil" }
    ]"#;

    #[test]
    fn taking_away_the_tracks_of_captions_that_are_off_adds_none() {
        let mut course = course(TWO);
        let mut italian = CourseLanguage::new("it");
        italian.off = [LanguagePart::Captions].into();
        let mut french = CourseLanguage::new("fr");
        french.off = [
            LanguagePart::Slides,
            LanguagePart::Media,
            LanguagePart::Player,
        ]
        .into();
        french.media.insert(
            "slide/s1/object/voice/captions".to_owned(),
            crate::LanguageFile {
                source: None,
                src: "fr.vtt".to_owned(),
            },
        );
        course.languages = vec![italian, french];
        let tracks = |course: &Course| -> Vec<String> {
            course.scenes[0].slides[0].objects[0]
                .kind
                .caption_tracks()
                .iter()
                .map(|track| track.language.clone())
                .collect()
        };
        let mut file = course.clone();
        remove_captions_off(&mut file);
        assert_eq!(tracks(&file), ["pt-BR"]);
        apply_caption_parts(&mut course);
        assert_eq!(tracks(&course), ["pt-BR", "fr"]);
    }

    #[test]
    fn a_file_shows_the_captions_of_its_language_or_none() {
        let own = course(TWO);
        let kind = &own.scenes[0].slides[0].objects[0].kind;
        assert_eq!(kind.file_captions(Some("it")), Some("voice.vtt"));
        let mut bare = own.clone();
        if let ObjectKind::Audio { captions, .. } = &mut bare.scenes[0].slides[0].objects[0].kind {
            *captions = None;
        }
        let kind = &bare.scenes[0].slides[0].objects[0].kind;
        assert_eq!(kind.file_captions(Some("IT")), Some("it.vtt"));
        assert_eq!(kind.file_captions(Some("pt-PT")), Some("br.vtt"));
        assert_eq!(kind.file_captions(Some("pt_br")), Some("br.vtt"));
        assert_eq!(kind.file_captions(Some("fr")), None);
        assert_eq!(kind.file_captions(None), Some("it.vtt"));
    }

    #[test]
    fn a_clip_with_one_track_offers_no_choice_and_saves_as_before() {
        let course = course("");
        let slide = &course.scenes[0].slides[0];
        assert!(caption_languages(&course, slide).is_empty());
        let kind = &slide.objects[0].kind;
        assert_eq!(
            kind.captions_in(CaptionLanguage::new("it")),
            Some("voice.vtt")
        );
        assert!(!course.to_json().expect("json").contains("caption_tracks"));
    }

    #[test]
    fn the_first_captions_are_named_after_their_language() {
        let mut course = course(TWO);
        let first = |course: &Course| {
            caption_languages(course, &course.scenes[0].slides[0])[0]
                .name
                .clone()
        };
        assert_eq!(first(&course), "English");
        course.shown = Some(crate::ShownLanguage {
            tag: "de".to_owned(),
            slides: "en".to_owned(),
            captions: "de".to_owned(),
        });
        assert_eq!(first(&course), "Deutsch");
    }

    #[test]
    fn the_learners_language_picks_the_track() {
        let course = course(TWO);
        let slide = &course.scenes[0].slides[0];
        let names: Vec<String> = caption_languages(&course, slide)
            .into_iter()
            .map(|option| option.name)
            .collect();
        assert_eq!(names, ["English", "Italiano", "Brasil"]);
        let options = caption_languages(&course, slide);
        let index = |tag: &str| caption_language_index(&options, CaptionLanguage::new(tag));
        assert_eq!((index("it"), index("pt"), index("fr")), (1, 2, 0));
        let kind = &slide.objects[0].kind;
        let file = |tag: &str| kind.captions_in(CaptionLanguage::new(tag));
        assert_eq!(kind.captions_in(None), Some("voice.vtt"));
        assert_eq!(file("IT"), Some("it.vtt"));
        assert_eq!(
            file("pt-PT"),
            Some("br.vtt"),
            "another form of the language"
        );
        assert_eq!(file("fr"), Some("voice.vtt"));
        assert_eq!(
            kind.caption_files().collect::<Vec<_>>(),
            ["voice.vtt", "it.vtt", "br.vtt"]
        );
    }

    #[test]
    fn a_track_in_the_language_of_the_course_is_a_warning() {
        let warnings = |tracks: &str| {
            let issues = course(tracks).validate();
            assert!(
                !issues
                    .iter()
                    .any(|issue| issue.severity == crate::Severity::Error)
            );
            let about =
                |issue: &&crate::Issue| issue.message.contains("the language of the course");
            issues.iter().filter(about).count()
        };
        assert_eq!(warnings(TWO), 0);
        let english = r#", "caption_tracks": [{ "src": "en.vtt", "language": "EN" }]"#;
        assert_eq!(warnings(english), 1);
    }

    #[test]
    fn a_stored_choice_that_is_no_language_is_no_choice() {
        for text in [r#"{"language":"%%"}"#, r#"{"language":5}"#, "{}"] {
            assert_eq!(crate::CaptionPrefs::from_storage(text).language, None);
        }
        let prefs = crate::CaptionPrefs {
            language: CaptionLanguage::new("it"),
            ..Default::default()
        };
        let stored = prefs.to_storage().expect("stored");
        assert_eq!(crate::CaptionPrefs::from_storage(&stored), prefs);
        assert_eq!(CaptionLanguage::new(&"a".repeat(80)), None);
    }
}
