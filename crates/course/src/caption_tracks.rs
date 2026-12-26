//! Several caption files for one sound or video, one per language, and the learner's
//! choice among them (see "Captions" in `docs/spec/course-model.md`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Course, MAX_LANGUAGE_TAG_BYTES, Object, ObjectKind, Slide, is_language_tag_valid};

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

    /// The first caption file of a sound or video, in the course's language.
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
/// tracks, then every other language once, in slide order. Empty when there is no choice.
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
                "" => language_own_name(&track.language),
                name => name,
            };
            options.push(CaptionLanguageOption {
                language: Some(language),
                name: name.to_owned(),
            });
        }
    }
    if !options.is_empty() && objects(slide).any(|object| object.kind.captions().is_some()) {
        let name = match course.language.as_deref() {
            Some(tag) if !tag.trim().is_empty() => language_own_name(tag),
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

/// The name a language has in that language, or the tag when CourseCraft knows none.
#[must_use]
pub fn language_own_name(tag: &str) -> &str {
    const NAMES: [(&str, &str); 34] = [
        ("ar", "العربية"),
        ("bg", "Български"),
        ("ca", "Català"),
        ("cs", "Čeština"),
        ("da", "Dansk"),
        ("de", "Deutsch"),
        ("el", "Ελληνικά"),
        ("en", "English"),
        ("es", "Español"),
        ("et", "Eesti"),
        ("fi", "Suomi"),
        ("fr", "Français"),
        ("he", "עברית"),
        ("hi", "हिन्दी"),
        ("hr", "Hrvatski"),
        ("hu", "Magyar"),
        ("id", "Bahasa Indonesia"),
        ("it", "Italiano"),
        ("ja", "日本語"),
        ("ko", "한국어"),
        ("lt", "Lietuvių"),
        ("lv", "Latviešu"),
        ("nl", "Nederlands"),
        ("no", "Norsk"),
        ("pl", "Polski"),
        ("pt", "Português"),
        ("ro", "Română"),
        ("ru", "Русский"),
        ("sk", "Slovenčina"),
        ("sv", "Svenska"),
        ("th", "ไทย"),
        ("tr", "Türkçe"),
        ("uk", "Українська"),
        ("zh", "中文"),
    ];
    NAMES
        .iter()
        .find(|(code, _)| *code == primary(tag).to_ascii_lowercase())
        .map_or(tag, |(_, name)| name)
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
