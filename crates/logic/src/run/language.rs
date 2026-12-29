//! A course in several languages: the learner changes the one shown, and what
//! is reported stays in the main one. See "Several languages" in
//! `docs/spec/triggers.md`.

use coursecraft_course::{
    Builtin, Course, Issue, Object, ObjectKind, Question, QuestionKind, Severity, Slide, Value,
    format_numeric_value, language_uses_decimal_comma,
};

use super::parse_numeric_entry;
use crate::{CueProgress, Effect, LearnerResponse, MediaPlaybackState, Player};

/// The file a media object plays.
pub(super) fn media_file(object: &Object) -> Option<&str> {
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
            return Ok(self.language_already_shown());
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
        self.forget_replaced_videos(&slides);

        let seen = std::mem::take(&mut self.slide_cache.builtins);
        self.reach_buf = Vec::new();
        self.course = course;
        self.slides = slides;
        self.st.language = self.shown_language();
        self.refresh_slide_cache();
        self.keep_watched_builtins(&seen);

        for object in playing {
            self.play_media(&object, &mut out);
        }
        out.push(Effect::LanguageChanged {
            language: course.picked_language().to_owned(),
        });
        Ok(out)
    }

    /// The further language picked, also when its player stays in the main one;
    /// `None` for the main one.
    fn shown_language(&self) -> Option<String> {
        if std::ptr::eq(self.course, self.report) {
            return None;
        }
        match &self.course.shown {
            Some(shown) => Some(shown.tag.clone()),
            None => self.course.language.clone(),
        }
    }

    /// The learner picks the language that is shown. The progress may name
    /// another one, which could not be shown when it was read: from here on it
    /// names this one.
    fn language_already_shown(&mut self) -> Vec<Effect> {
        let shown = self.shown_language();
        if self.st.language == shown {
            return Vec::new();
        }
        self.st.language = shown;
        vec![Effect::LanguageChanged {
            language: self.course.picked_language().to_owned(),
        }]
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

    /// Stop `objects`; only the ones that were playing are to start again.
    /// The cues and times that fired already do not fire again when the new
    /// file passes them.
    fn stop_replaced(&mut self, objects: &[String], out: &mut Vec<Effect>) -> Vec<String> {
        let mut playing = Vec::new();
        for object in objects {
            if self.st.media_playback.get(object) == Some(&MediaPlaybackState::PausedAtCue) {
                self.hold_replaced_at_cue(object, out);
                continue;
            }
            let was_playing =
                self.st.media_playback.get(object) == Some(&MediaPlaybackState::Playing);
            let fired = self.st.cue_progress.remove(object).map(|p| p.fired);
            self.stop_media(object, out);
            if let Some(fired) = fired.filter(|fired| !fired.is_empty()) {
                let progress = CueProgress {
                    fired,
                    ..CueProgress::default()
                };
                self.st.cue_progress.insert(object.clone(), progress);
            }
            if was_playing {
                playing.push(object.clone());
            }
        }
        playing
    }

    /// A video held at a cue stays held there with its new file: the layer the
    /// cue opened is still in front of it, and it goes on from the cue.
    fn hold_replaced_at_cue(&mut self, object: &str, out: &mut Vec<Effect>) {
        let held = self.st.cue_held.get(object).cloned();
        let layers = self.st.cue_layers.get(object).cloned();
        let progress = self.st.cue_progress.get(object).cloned();
        let at_ms = held.as_ref().and_then(|held| {
            let cues = self.media_cues(object)?;
            Some(cues.iter().find(|cue| cue.id == *held)?.at_ms_u64())
        });
        self.stop_media(object, out);
        let object = object.to_owned();
        self.st
            .media_playback
            .insert(object.clone(), MediaPlaybackState::PausedAtCue);
        if let Some(held) = held {
            self.st.cue_held.insert(object.clone(), held);
        }
        if let Some(layers) = layers {
            self.st.cue_layers.insert(object.clone(), layers);
        }
        if let Some(progress) = progress {
            self.st.cue_progress.insert(object.clone(), progress);
        }
        if let Some(ms) = at_ms {
            // The new file stands at its beginning until it plays.
            self.st.media_pending_seek.insert(object.clone(), ms);
            out.push(Effect::MediaSeek { object, ms });
        }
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

    /// A word bank answer as it is reported: the main language's words, right
    /// in the blanks where the shown language's are. Two blanks may take the
    /// same word in one language only, so the words alone could say another
    /// thing than the grade; a wrong word that would read as right is reported
    /// as the learner saw it.
    pub(super) fn reported_response(
        &self,
        shown: &Question,
        main: &Question,
        response: LearnerResponse,
    ) -> LearnerResponse {
        let LearnerResponse::Words(words) = response else {
            return response;
        };
        if std::ptr::eq(self.course, self.report) {
            return LearnerResponse::Words(words);
        }
        let (blanks, bank) = (shown.word_bank_blanks(), shown.word_bank_words());
        let right = main.word_bank_blanks();
        let reported = words.into_iter().enumerate().map(|(i, word)| {
            let fill = self.st.word_bank.get(i).copied().flatten();
            let seen = fill.and_then(|index| bank.get(index));
            let Some(answer) = right.get(i) else {
                return word;
            };
            if seen.is_some() && seen == blanks.get(i) {
                answer.clone()
            } else if word == *answer {
                seen.cloned().unwrap_or(word)
            } else {
                word
            }
        });
        LearnerResponse::Words(reported.collect())
    }

    /// A typed answer as it is reported. A number is the one that was graded,
    /// read as the slides write numbers, as a plain decimal in a course of any
    /// language: no language is asked again. An answer the shown language accepts
    /// is reported as the same answer in the main language; anything else as
    /// it was typed.
    pub(super) fn reported_entry(&self, shown: &Question, main: &Question) -> String {
        let entry = self.st.text_entry.trim();
        if shown.kind == QuestionKind::Numeric {
            let comma = language_uses_decimal_comma(self.course.slides_language());
            return parse_numeric_entry(entry, comma)
                .map_or_else(|| entry.to_owned(), format_numeric_value);
        }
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
