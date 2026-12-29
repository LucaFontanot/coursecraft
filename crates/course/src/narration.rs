//! What a narration made from text remembers, so that it can be made again (see
//! "Narration from text" in `docs/spec/course-model.md`).

use serde::{Deserialize, Serialize};

use crate::{ComponentAspect, Course, Object, ObjectKind, Slide};

/// The longest text a narration keeps, in characters.
pub const MAX_NARRATION_CHARS: usize = 100_000;

/// The longest voice id or name a narration keeps, in characters.
pub const MAX_NARRATION_VOICE_CHARS: usize = 200;

/// Valid speaking speed multiplier for a saved narration.
pub const NARRATION_SPEED_RANGE: std::ops::RangeInclusive<f32> = 0.25..=4.0;

/// What spoke a narration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechEngine {
    /// The text-to-speech model of the author's AI provider.
    #[default]
    AiProvider,
    /// The author's ElevenLabs account.
    ElevenLabs,
    /// A voice of the operating system.
    ThisComputer,
    /// The Kokoro voice that runs on the author's computer.
    Kokoro,
}

fn normal_speed() -> f32 {
    1.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_normal_speed(speed: &f32) -> bool {
    (*speed - 1.0).abs() < 0.001
}

/// The words, the voice and the engine an audio file was made with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Narration {
    /// The words that were spoken.
    pub text: String,
    /// What spoke them.
    pub engine: SpeechEngine,
    /// The engine's id of the voice; empty means its default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub voice: String,
    /// What the editor calls the voice; the id when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub voice_name: String,
    /// How fast it was spoken, for an engine that takes it.
    #[serde(default = "normal_speed", skip_serializing_if = "is_normal_speed")]
    pub speed: f32,
    /// The words were the notes of the slide.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_notes: bool,
}

impl Narration {
    /// Whether the words it was made from are other ones now. Only a narration of the slide's
    /// notes follows a text; notes that are empty leave nothing to say.
    #[must_use]
    pub fn is_outdated(&self, notes: &str) -> bool {
        let notes = notes.trim();
        self.from_notes && !notes.is_empty() && notes != self.text.trim()
    }

    /// The words to speak when it is made again.
    #[must_use]
    pub fn words<'a>(&'a self, notes: &'a str) -> &'a str {
        if self.is_outdated(notes) {
            notes
        } else {
            &self.text
        }
    }

    /// The name of the voice, or its id.
    #[must_use]
    pub fn voice_label(&self) -> &str {
        if self.voice_name.trim().is_empty() {
            &self.voice
        } else {
            &self.voice_name
        }
    }
}

impl ObjectKind {
    /// What this sound was made from, when it is a narration made from text.
    #[must_use]
    pub fn narration(&self) -> Option<&Narration> {
        match self {
            Self::Audio { narration, .. } => narration.as_deref(),
            _ => None,
        }
    }
}

/// Whether `object` is a part of a component's copy and its sound is still the component's. It
/// says what the component says, whatever the notes of the slide it stands on.
#[must_use]
pub fn narration_follows_component(course: &Course, slide: &Slide, object: &str) -> bool {
    slide.component_copy_of(object).is_some()
        && !course
            .component_differences(slide, object)
            .contains(&ComponentAspect::Picture)
}

/// The slide and the object of every narration whose words changed since it was made.
#[must_use]
pub fn outdated_narrations(course: &Course) -> Vec<(String, String)> {
    course
        .slides()
        .flat_map(|slide| {
            let layers = slide.layers.iter().flat_map(|layer| layer.objects.iter());
            slide
                .objects
                .iter()
                .chain(layers)
                .filter(|object| {
                    object
                        .kind
                        .narration()
                        .is_some_and(|narration| narration.is_outdated(&slide.notes))
                        && !narration_follows_component(course, slide, &object.id)
                })
                .map(|object| (slide.id.clone(), object.id.clone()))
        })
        .collect()
}

/// The objects of a slide, its layers' included.
fn objects_mut(slide: &mut Slide) -> impl Iterator<Item = &mut Object> {
    slide.objects.iter_mut().chain(
        slide
            .layers
            .iter_mut()
            .flat_map(|layer| layer.objects.iter_mut()),
    )
}

impl Course {
    /// Whether any sound says what it was made from.
    #[must_use]
    pub fn has_narrations(&self) -> bool {
        self.slides_with_copies().any(|slide| {
            let layers = slide.layers.iter().flat_map(|layer| layer.objects.iter());
            slide
                .objects
                .iter()
                .chain(layers)
                .any(|object| object.kind.narration().is_some())
        })
    }

    /// Forget what the sounds were made from. The words and the voice are the author's: a
    /// package and a pack others get hold only the recording.
    pub fn drop_narrations(&mut self) {
        for object in self.slides_with_copies_mut().flat_map(objects_mut) {
            if let ObjectKind::Audio { narration, .. } = &mut object.kind {
                *narration = None;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn course(notes: &str, narration: &str) -> Course {
        let json = format!(
            r#"{{ "schema_version": 1, "id": "c", "title": "C",
                "scenes": [{{ "id": "sc", "title": "S", "slides": [{{
                    "id": "s1", "title": "One", "duration_ms": 1000, "notes": "{notes}",
                    "objects": [{{
                        "id": "voice",
                        "kind": {{ "type": "audio", "src": "narration.mp3"{narration} }},
                        "frame": {{ "x": 0, "y": 0, "w": 40, "h": 40 }}
                    }}]
                }}] }}] }}"#
        );
        Course::from_json(&json).expect("course")
    }

    const FROM_NOTES: &str = r#", "narration": {
        "text": "Good morning.", "engine": "kokoro", "voice": "af", "from_notes": true
    }"#;

    #[test]
    fn a_narration_of_the_notes_is_out_of_date_when_they_change() {
        for (notes, outdated) in [
            ("Good morning.", false),
            (" Good morning. ", false),
            ("Good evening.", true),
            ("", false),
        ] {
            let found = outdated_narrations(&course(notes, FROM_NOTES));
            assert_eq!(!found.is_empty(), outdated, "{notes:?}");
        }
        let typed = r#", "narration": { "text": "Good morning.", "engine": "eleven_labs" }"#;
        assert!(outdated_narrations(&course("Good evening.", typed)).is_empty());
    }

    #[test]
    fn a_copy_says_what_its_component_says_on_every_slide() {
        let mut course = course("Good evening.", FROM_NOTES);
        let mut component = course.scenes[0].slides[0].clone();
        component.id = "component1".to_owned();
        course.components.push(component);
        let slide = &mut course.scenes[0].slides[0];
        slide.objects[0].group = Some("g".to_owned());
        slide.component_copies.push(
            serde_json::from_str(
                r#"{ "group": "g", "component": "component1", "parts": { "voice": "voice" } }"#,
            )
            .expect("copy"),
        );
        assert!(outdated_narrations(&course).is_empty());
        // Its own recording follows the notes of its slide.
        if let ObjectKind::Audio { src, .. } = &mut course.scenes[0].slides[0].objects[0].kind {
            *src = "narration-2.mp3".to_owned();
        }
        assert_eq!(outdated_narrations(&course).len(), 1);
    }

    #[test]
    fn a_sound_without_a_narration_saves_as_before() {
        let json = course("Notes", "").to_json().expect("json");
        assert!(!json.contains("\"narration\""));
        let course = course("New", FROM_NOTES);
        let again = Course::from_json(&course.to_json().expect("json")).expect("again");
        assert_eq!(again, course);
        let kind = &again.scenes[0].slides[0].objects[0].kind;
        assert_eq!(kind.narration().expect("narration").words("New"), "New");
    }

    #[test]
    fn too_much_text_is_refused() {
        let long = "a".repeat(MAX_NARRATION_CHARS + 1);
        let json = format!(r#", "narration": {{ "text": "{long}", "engine": "kokoro" }}"#);
        assert!(!course("", &json).validate().is_empty());
        assert!(
            course("", FROM_NOTES)
                .validate()
                .iter()
                .all(|issue| { !issue.message.contains("narration") })
        );
    }
}
