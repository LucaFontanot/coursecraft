//! A course in several languages: the learner changes the one shown, and what
//! is reported stays in the main one. See "Several languages" in
//! `docs/spec/triggers.md`.

use coursecraft_course::{
    Builtin, Course, Issue, Object, ObjectKind, Question, QuestionKind, Severity, Slide, Value,
    format_numeric_value, language_uses_decimal_comma,
};

use super::parse_numeric_entry;
use crate::{Effect, MediaPlaybackState, Player};

/// The file a media object plays.
fn media_file(object: &Object) -> Option<&str> {
    match &object.kind {
        ObjectKind::Audio { src, .. } | ObjectKind::Video { src, .. } => Some(src),
        _ => None,
    }
}

fn refused(message: &str) -> Vec<Issue> {
    vec![Issue {
        severity: Severity::Error,
        path: "/languages".into(),
        message: message.into(),
        font: None,
        objects: Vec::new(),
    }]
}

/// Whether `b` is `a` in another language: the same slides, objects, layers
/// and answers under the same ids, so saved progress means the same in both.
fn same_structure(a: &Slide, b: &Slide) -> bool {
    let same_objects = |a: &[Object], b: &[Object]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.id == b.id)
    };
    a.id == b.id
        && same_objects(&a.objects, &b.objects)
        && a.layers.len() == b.layers.len()
        && a.layers
            .iter()
            .zip(&b.layers)
            .all(|(a, b)| a.id == b.id && same_objects(&a.objects, &b.objects))
        && match (&a.question, &b.question) {
            (None, None) => true,
            (Some(a), Some(b)) => same_answers(a, b),
            _ => false,
        }
}

fn same_answers(a: &Question, b: &Question) -> bool {
    a.kind == b.kind
        && a.choices.len() == b.choices.len()
        && a.choices.iter().zip(&b.choices).all(|(a, b)| a.id == b.id)
        && a.pairs.len() == b.pairs.len()
        && a.accepted.len() == b.accepted.len()
        // Word bank answers are kept by blank and word number.
        && a.word_bank_blanks().len() == b.word_bank_blanks().len()
        && a.word_bank_distractors.len() == b.word_bank_distractors.len()
}

impl<'c> Player<'c> {
    /// The course in its main language: what an LMS is told about, whatever
    /// language is shown.
    #[must_use]
    pub fn report_course(&self) -> &'c Course {
        self.report
    }

    /// Keep reporting in the main language. For a host that builds a player
    /// again from its state with [`Player::resume_trusted`] while another
    /// language is shown.
    pub fn set_report_course(&mut self, course: &'c Course) {
        self.report = course;
    }

    /// Show `course`, the same course in another language (or the main one
    /// again, [`Player::report_course`]). Slide, answers, score, variables and
    /// clocks stay. A sound or video with another file starts over if it was
    /// playing. The effects are for the host, like those of an input.
    ///
    /// # Errors
    /// `course` has errors or is not the same course; nothing changes then.
    pub fn change_language(&mut self, course: &'c Course) -> Result<Vec<Effect>, Vec<Issue>> {
        if std::ptr::eq(self.course, course) {
            return Ok(Vec::new());
        }
        Self::refuse_unresolved_masters(course)?;
        if let Some(issue) = course.first_error() {
            return Err(vec![issue]);
        }
        let slides = self
            .slides
            .iter()
            .map(|shown| {
                course
                    .play_slide(&shown.id)
                    .filter(|slide| same_structure(shown, slide))
            })
            .collect::<Option<Vec<&'c Slide>>>()
            .ok_or_else(|| refused("this is not the same course in another language"))?;
        let mut out = Vec::new();
        let replaced = self.media_with_other_files(&slides);
        let playing = self.stop_replaced(&replaced, &mut out);

        let seen = std::mem::take(&mut self.slide_cache.builtins);
        self.reach_buf = Vec::new();
        self.course = course;
        self.slides = slides;
        self.st.language = (!std::ptr::eq(course, self.report))
            .then(|| course.language.clone())
            .flatten();
        self.refresh_slide_cache();
        self.keep_watched_builtins(&seen);

        for object in playing {
            self.play_media(&object, &mut out);
        }
        out.push(Effect::LanguageChanged {
            language: course.main_language().to_owned(),
        });
        Ok(out)
    }

    /// Titles that read otherwise now are no change a trigger should see; the
    /// language itself is.
    fn keep_watched_builtins(&mut self, seen: &[(Builtin, Option<Value>)]) {
        for (builtin, value) in &mut self.slide_cache.builtins {
            if !is_title(*builtin)
                && let Some((_, old)) = seen.iter().find(|(b, _)| b == builtin)
            {
                value.clone_from(old);
            }
        }
    }

    /// The media of the current slide that is playing or paused and has
    /// another file in `slides`.
    fn media_with_other_files(&self, slides: &[&'c Slide]) -> Vec<String> {
        let index = self.st.slide;
        let (Some(old), Some(new)) = (self.slides.get(index), slides.get(index)) else {
            return Vec::new();
        };
        self.st
            .media_playback
            .keys()
            .filter(|id| {
                let file = |slide: &'c Slide| slide.object(id).and_then(|(o, _)| media_file(o));
                file(old) != file(new)
            })
            .cloned()
            .collect()
    }

    /// Stop `objects`; the ones the learner or the author had not paused are
    /// to start again.
    fn stop_replaced(&mut self, objects: &[String], out: &mut Vec<Effect>) -> Vec<String> {
        let mut playing = Vec::new();
        for object in objects {
            let paused = self.st.media_playback.get(object) == Some(&MediaPlaybackState::Paused);
            self.stop_media(object, out);
            if !paused {
                playing.push(object.clone());
            }
        }
        playing
    }

    /// The value a condition compares. Titles are those of the main language,
    /// so a course branches the same way in every language.
    pub(super) fn condition_value(&self, name: &str) -> Option<Value> {
        if std::ptr::eq(self.course, self.report) {
            return self.value(name);
        }
        let main = |title: Option<&str>| Some(Value::Text(title.unwrap_or_default().to_owned()));
        match Builtin::from_name(name) {
            Some(Builtin::CourseTitle) => main(Some(&self.report.title)),
            Some(Builtin::SceneTitle) => main(
                self.slide_cache
                    .scene
                    .filter(|_| self.st.started)
                    .and_then(|scene| self.report.scenes.get(scene))
                    .map(|scene| scene.title.as_str()),
            ),
            Some(Builtin::SlideTitle) => main(
                self.slide()
                    .filter(|_| self.st.started)
                    .and_then(|slide| self.report.play_slide(&slide.id))
                    .map(|slide| slide.title.as_str()),
            ),
            _ => self.value(name),
        }
    }

    /// `question` as an LMS is told about it: the main language's.
    pub(super) fn reported_question<'q>(&self, slide: &str, question: &'q Question) -> &'q Question
    where
        'c: 'q,
    {
        if std::ptr::eq(self.course, self.report) {
            return question;
        }
        self.report
            .play_slide(slide)
            .and_then(|slide| slide.question.as_ref())
            .unwrap_or(question)
    }

    /// A typed answer as it is reported. An answer the shown language accepts
    /// is reported as the same answer in the main language, and a number with
    /// a decimal comma with a point; anything else as it was typed.
    pub(super) fn reported_entry(&self, shown: &Question, main: &Question) -> String {
        let entry = self.st.text_entry.trim();
        if std::ptr::eq(self.course, self.report) {
            return entry.to_owned();
        }
        match shown.kind {
            QuestionKind::FillIn => shown
                .accepted
                .iter()
                .position(|answer| {
                    super::questions::answers_equal(entry, answer.trim(), shown.case_sensitive)
                })
                .filter(|index| shown.accepted.get(*index) != main.accepted.get(*index))
                .and_then(|index| main.accepted.get(index))
                .map_or_else(|| entry.to_owned(), |answer| answer.trim().to_owned()),
            QuestionKind::Numeric
                if language_uses_decimal_comma(self.course.language.as_deref()) =>
            {
                parse_numeric_entry(entry, true)
                    .map_or_else(|| entry.to_owned(), format_numeric_value)
            }
            _ => entry.to_owned(),
        }
    }
}

fn is_title(builtin: Builtin) -> bool {
    matches!(
        builtin,
        Builtin::CourseTitle | Builtin::SceneTitle | Builtin::SlideTitle
    )
}
