//! Which questions a quiz covers, what it scores, its time limit and its submission.
//! See "Quizzes with their own results slide" and "Time limit" in
//! `docs/spec/triggers.md`.
//!
//! A quiz is written `Option<&QuizSet>`: `None` is the course-wide quiz, which covers
//! every question in the play order.

use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{
    Action, CompletionStatus, Event, ObjectKind, Question, QuestionKind, QuizSet, QuizSettings,
    Slide, TrackingMode, Value,
};

use super::Queue;
use super::questions::{
    TEXT_CAP, cap_chars, freeform_units, seed_for, sequence_order, start_state,
};
use crate::{Effect, HeldQuiz, Input, Player, PlayerState, QuizClock, QuizTimeLeft};

/// The questions a quiz covers.
pub(super) struct QuizScope {
    /// Play-order slide ids; `None` for the course-wide quiz.
    ids: Option<BTreeSet<String>>,
    /// Practice questions stay out unless the quiz has nothing else.
    graded: bool,
    /// Questions a kept quiz holds on to (see [`KeptQuizzes`]).
    left_out: BTreeSet<String>,
}

impl QuizScope {
    /// Whether `slide` holds a question of the quiz.
    pub(super) fn has(&self, slide: &Slide) -> bool {
        slide
            .question
            .as_ref()
            .is_some_and(|q| !self.graded || !q.practice)
            && self.ids.as_ref().is_none_or(|ids| ids.contains(&slide.id))
            && !self.left_out.contains(&slide.id)
    }

    /// Whether a kept quiz holds on to the question of `slide`.
    pub(super) fn leaves_out(&self, slide: &Slide) -> bool {
        self.left_out.contains(&slide.id)
    }

    /// The same questions without those `kept` holds on to.
    pub(super) fn without(mut self, kept: &KeptQuizzes) -> Self {
        self.left_out.clone_from(&kept.slides);
        self
    }
}

/// What starting the course over and a retry leave as it is: the quizzes with no attempts
/// left and their questions. See "The attempts are a real limit" in
/// `docs/spec/triggers.md`.
#[derive(Debug, Default)]
pub(crate) struct KeptQuizzes {
    /// Their keys in `PlayerState::quiz_tries`.
    quizzes: BTreeSet<String>,
    /// The play-order slides of their questions.
    slides: BTreeSet<String>,
}

impl KeptQuizzes {
    pub(super) fn has(&self, quiz: Option<&QuizSet>) -> bool {
        self.has_key(clock_key(quiz))
    }

    /// [`Self::has`] by the key of the quiz.
    pub(super) fn has_key(&self, key: &str) -> bool {
        self.quizzes.contains(key)
    }
}

/// Clear what the learner did in quizzes: the answers of the slides `keep_slide` turns
/// down, the clocks of the quizzes `keep_clock` turns down, and begin the next attempt of
/// the quizzes `begins` names. A retry and starting the course over both clear with this.
pub(super) fn clear_quizzes(
    st: &mut PlayerState,
    keep_slide: impl Fn(&str) -> bool,
    keep_clock: impl Fn(&str) -> bool,
    begins: impl Fn(&str) -> bool,
) {
    st.answers.retain(|id, _| keep_slide(id));
    st.review_answers.retain(|id, _| keep_slide(id));
    st.question_clocks.retain(|id, _| keep_slide(id));
    st.quiz_clocks.retain(|id, _| keep_clock(id));
    for (id, submitted) in &mut st.quiz_submissions {
        if begins(id) {
            *submitted = false;
        }
    }
    for (id, tries) in &mut st.quiz_tries {
        if begins(id) {
            tries.taken = false;
        }
    }
}

/// How a quiz is named in `PlayerState::quiz_clocks`.
pub(super) fn clock_key(quiz: Option<&QuizSet>) -> &str {
    quiz.map_or("", |quiz| quiz.id.as_str())
}

impl<'c> Player<'c> {
    /// The settings of `quiz`; `None` for the course-wide quiz of a course without any.
    pub(crate) fn quiz_settings(&self, quiz: Option<&QuizSet>) -> Option<QuizSettings> {
        match quiz {
            Some(quiz) => Some(quiz.settings),
            None => self.course.quiz,
        }
    }

    /// Ids of the play-order slides `quiz` names, drawn questions included.
    fn quiz_slide_ids(&self, quiz: &QuizSet) -> BTreeSet<String> {
        let mut ids: BTreeSet<String> = quiz.questions.iter().cloned().collect();
        ids.extend(
            self.drawn
                .iter()
                .filter(|(_, draw)| quiz.questions.contains(draw))
                .map(|(slide, _)| slide.clone()),
        );
        ids
    }

    /// The play-order slides `quiz` covers.
    pub(crate) fn quiz_slides(&self, quiz: Option<&QuizSet>) -> Vec<&'c Slide> {
        match quiz {
            None => self.slides.clone(),
            Some(quiz) => {
                let ids = self.quiz_slide_ids(quiz);
                self.slides
                    .iter()
                    .copied()
                    .filter(|slide| ids.contains(&slide.id))
                    .collect()
            }
        }
    }

    pub(super) fn quiz_scope(&self, quiz: Option<&QuizSet>) -> QuizScope {
        match quiz {
            None => QuizScope {
                ids: None,
                graded: self
                    .course
                    .slides()
                    .chain(self.course.banks.iter().flat_map(|b| b.slides.iter()))
                    .any(|s| s.question.as_ref().is_some_and(|q| !q.practice)),
                left_out: BTreeSet::new(),
            },
            Some(quiz) => {
                let ids = self.quiz_slide_ids(quiz);
                let graded = self.slides.iter().any(|s| {
                    ids.contains(&s.id) && s.question.as_ref().is_some_and(|q| !q.practice)
                });
                QuizScope {
                    ids: Some(ids),
                    graded,
                    left_out: BTreeSet::new(),
                }
            }
        }
    }

    /// The quiz of the results slide the learner is on, or started the review from.
    pub(super) fn results_quiz(&self) -> Option<&'c QuizSet> {
        if self.course.quizzes.is_empty() {
            return None;
        }
        let slide = match &self.st.reviewing_from {
            Some(from) => from.as_str(),
            None => self.current_slide()?.id.as_str(),
        };
        self.course.quiz_set_of_results_slide(slide)
    }

    /// The quiz the `Quiz.*` variables speak about: the one of the results slide, or the
    /// first that covers the question on screen, or the course-wide quiz.
    pub(crate) fn active_quiz(&self) -> Option<&'c QuizSet> {
        if self.course.quizzes.is_empty() {
            return None;
        }
        self.results_quiz().or_else(|| {
            let slide = self.current_slide().filter(|s| s.question.is_some())?;
            self.course
                .quizzes
                .iter()
                .find(|quiz| self.quiz_slide_ids(quiz).contains(&slide.id))
        })
    }

    /// Submit `quiz`: count the submission and the attempt, stop its clock and send its result. Only the
    /// quiz that reports to the LMS sends `Score` and `Completion`, or waits for the other
    /// completion options (see [`Player::report_quiz_result`]). The end of its time
    /// submits a quiz for good: a later submission does nothing until a retry.
    pub(super) fn submit_quiz(&mut self, quiz: Option<&'c QuizSet>, out: &mut Vec<Effect>) {
        if self.quiz_closed_by_time(quiz) {
            return;
        }
        self.record_submissions();
        if let Some(submitted) = self.st.quiz_submissions.get_mut(clock_key(quiz)) {
            *submitted = true;
        }
        self.st.quiz_attempts = self.st.quiz_attempts.saturating_add(1);
        self.note_quiz_taken(quiz);
        if let Some(clock) = self.st.quiz_clocks.get_mut(clock_key(quiz)) {
            clock.running = false;
            clock.pending_submit = false;
        }
        let result = self.quiz_result(quiz);
        if !self.course.quizzes.is_empty() {
            out.push(Effect::QuizResult {
                quiz: quiz.map(|quiz| quiz.id.clone()),
                raw: result.raw,
                max: result.max,
                percent: result.percent,
                passed: result.status != CompletionStatus::Failed,
            });
        }
        let reporting = self.course.reporting_quiz_set().map(|quiz| &quiz.id);
        if reporting == quiz.map(|quiz| &quiz.id) {
            self.reporting_quiz_submitted = true;
            self.report_quiz_result(result, out);
        }
    }

    /// Whether the end of its time submitted `quiz` for good.
    pub(super) fn quiz_closed_by_time(&self, quiz: Option<&QuizSet>) -> bool {
        self.st
            .quiz_clocks
            .get(clock_key(quiz))
            .is_some_and(|clock| clock.expired && !clock.pending_submit)
    }

    /// The result the answers give `quiz` right now, without submitting it.
    pub(crate) fn quiz_result(&self, quiz: Option<&QuizSet>) -> HeldQuiz {
        let slides = self.quiz_slides(quiz);
        let (raw, max) = self.points_and_max(&slides);
        // `percent_of` is the one percent rule (points share, with the
        // BH-B5 graded-share fallback when graded questions total 0 points,
        // and 100 when there are no graded questions): `Course.ScorePercent`
        // and `Quiz.Passed` read the same value.
        let percent = u8::try_from(self.percent_of(&slides)).unwrap_or(100);
        let clamp = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        HeldQuiz {
            raw: clamp(raw),
            max: clamp(max),
            percent,
            status: match self.quiz_settings(quiz) {
                Some(qz) if qz.passes(raw, u64::from(percent)) => CompletionStatus::Passed,
                Some(_) => CompletionStatus::Failed,
                None => CompletionStatus::Completed,
            },
        }
    }

    /// In a course with several quizzes, give each quiz its entry in `quiz_submissions`,
    /// so saved progress says which were submitted.
    pub(crate) fn record_submissions(&mut self) {
        if self.course.quizzes.is_empty() {
            return;
        }
        for quiz in self.all_quizzes() {
            if !self.st.quiz_submissions.contains_key(clock_key(quiz)) {
                let submitted = self.quiz_was_submitted(quiz);
                self.st
                    .quiz_submissions
                    .insert(clock_key(quiz).to_owned(), submitted);
            }
        }
    }

    /// Whether `quiz`, the one that reports, has a submitted result in restored state.
    /// `quiz_attempts` counts the submissions of all quizzes, so in a course with several
    /// it is not enough. The attempts of the quiz, `quiz_submissions` and the end of its
    /// time tell for sure. Progress saved without them is judged: a report under
    /// `mode: all` on the same build includes the quiz that reports; else its questions
    /// must all be closed and its results slide visited.
    pub(crate) fn quiz_was_submitted(&self, quiz: Option<&QuizSet>) -> bool {
        let recorded = self
            .st
            .quiz_tries
            .get(clock_key(quiz))
            .map(|tries| tries.taken)
            .or_else(|| self.st.quiz_submissions.get(clock_key(quiz)).copied());
        // `quiz_attempts` is not saved for a course with neither a course-wide quiz nor
        // banks; the records are.
        if self.st.quiz_attempts == 0 && recorded != Some(true) {
            return false;
        }
        if self.course.quizzes.is_empty() || self.quiz_closed_by_time(quiz) {
            return true;
        }
        if let Some(submitted) = recorded {
            return submitted;
        }
        let scope = self.quiz_scope(quiz);
        let tracking = &self.course.tracking;
        if self.st.all_tracking_reported
            && !self.st.suspend_imported
            && tracking.mode == TrackingMode::All
            && tracking.quiz.is_some()
            && self.course.reporting_quiz_set().map(|set| &set.id) == quiz.map(|set| &set.id)
            // A passed quiz that was taken again keeps the flag. Without an answer yet it
            // would count as failed.
            && self
                .slides
                .iter()
                .any(|slide| scope.has(slide) && self.st.answers.contains_key(&slide.id))
        {
            return true;
        }
        if self.quiz_attempt_limit(quiz) != 0 && !self.st.suspend_imported {
            return false;
        }
        let results = match quiz {
            Some(quiz) => Some(quiz.slide.as_str()),
            None => self
                .course
                .tracking
                .quiz
                .as_ref()
                .and_then(|tracking| tracking.slide.as_deref()),
        };
        if results.is_some_and(|id| {
            self.slides.iter().any(|slide| slide.id == id) && !self.st.visited.contains(id)
        }) {
            return false;
        }
        let mut questions = self
            .slides
            .iter()
            .filter(|slide| scope.has(slide))
            .peekable();
        questions.peek().is_some() && questions.all(|slide| self.question_locked_on(slide))
    }

    /// Whether review visits `slide`: an answered question of the quiz under review, and
    /// a wrong one when the quiz shows only those.
    pub(super) fn review_visits(&self, scope: &QuizScope, only_wrong: bool, slide: &Slide) -> bool {
        scope.has(slide)
            && self.shown_in_review(slide)
            && self.st.answers.get(&slide.id).is_some_and(|answer| {
                !only_wrong
                    || (!answer.correct && slide.question.as_ref().is_some_and(|q| !q.is_survey()))
            })
    }

    /// Play-order positions of the questions the review visits.
    #[must_use]
    pub fn reviewed_slides(&self) -> Vec<usize> {
        let quiz = self.results_quiz();
        let scope = self.quiz_scope(quiz);
        let only_wrong = self
            .quiz_settings(quiz)
            .is_some_and(|settings| settings.review_only_wrong);
        self.slides
            .iter()
            .enumerate()
            .filter(|(_, slide)| self.review_visits(&scope, only_wrong, slide))
            .map(|(i, _)| i)
            .collect()
    }

    /// Whether answer review may point out the correct answers. Always true outside a
    /// review, where feedback decides what it shows.
    #[must_use]
    pub fn review_shows_correct(&self) -> bool {
        self.st.reviewing_from.is_none()
            || !self
                .quiz_settings(self.results_quiz())
                .is_some_and(|settings| settings.review_hide_correct)
    }

    // ------------------------------------------------------------ time limit

    /// The quizzes of the course that have a time limit, with it in milliseconds.
    fn timed_quizzes(&self) -> Vec<(Option<&'c QuizSet>, u64)> {
        let course = self.course;
        std::iter::once((None, course.quiz))
            .chain(
                course
                    .quizzes
                    .iter()
                    .map(|quiz| (Some(quiz), Some(quiz.settings))),
            )
            .filter_map(|(quiz, settings)| {
                let seconds = settings?.time_limit_s?;
                Some((quiz, u64::from(seconds).saturating_mul(1000)))
            })
            .collect()
    }

    /// Entering an open question of a timed quiz starts its clock, or starts it again
    /// after a submission.
    pub(super) fn start_quiz_clocks(&mut self, slide: &Slide, out: &mut Vec<Effect>) {
        if self.st.reviewing_from.is_some() || slide.question.is_none() {
            return;
        }
        let timed = self.timed_quizzes();
        if timed.is_empty() || self.question_locked_on(slide) {
            return;
        }
        for (quiz, limit_ms) in timed {
            if !self.quiz_scope(quiz).has(slide) {
                continue;
            }
            let clock = self
                .st
                .quiz_clocks
                .entry(clock_key(quiz).to_owned())
                .or_insert(QuizClock {
                    remaining_ms: limit_ms,
                    ..QuizClock::default()
                });
            // An update of the course may have shortened the limit.
            clock.remaining_ms = clock.remaining_ms.min(limit_ms);
            if !clock.running && !clock.expired {
                clock.running = true;
                out.push(quiz_time(quiz, clock));
            }
        }
    }

    /// Run the clocks by `ms` of real time and end the quizzes whose time is up.
    /// Returns the results slide of the first ended quiz to jump to once every
    /// ended quiz (and any question clock ending on the same tick) has graded.
    pub(super) fn tick_quiz_clocks(
        &mut self,
        ms: u32,
        q: &mut Queue,
        out: &mut Vec<Effect>,
    ) -> Option<String> {
        if self.st.quiz_clocks.is_empty() || self.quiz_clocks_held() {
            return None;
        }
        let mut ended = Vec::new();
        for (quiz, _) in self.timed_quizzes() {
            let Some(clock) = self.st.quiz_clocks.get_mut(clock_key(quiz)) else {
                continue;
            };
            if !clock.running || clock.expired {
                continue;
            }
            let before = clock.remaining_ms;
            clock.remaining_ms = before.saturating_sub(u64::from(ms));
            if clock.remaining_ms == 0 {
                clock.running = false;
                ended.push(quiz);
            } else if before.div_ceil(60_000) != clock.remaining_ms.div_ceil(60_000) {
                out.push(quiz_time(quiz, clock));
            }
        }
        if ended.is_empty() {
            return None;
        }
        self.end_quizzes_time(&ended, q, out)
    }

    /// Whether the clocks stand still: the learner paused the player, or is reviewing.
    pub(super) fn quiz_clocks_held(&self) -> bool {
        (self.st.player_paused && !self.dialog_layer_open()) || self.st.reviewing_from.is_some()
    }

    /// Time is up for `ended`: grade any unsent answer on screen (or under an open
    /// lightbox) across every ended quiz before closing their questions and returning
    /// the first results slide to jump to.
    fn end_quizzes_time(
        &mut self,
        ended: &[Option<&'c QuizSet>],
        q: &mut Queue,
        out: &mut Vec<Effect>,
    ) -> Option<String> {
        let entries: Vec<(Option<&'c QuizSet>, QuizScope, Option<String>)> = ended
            .iter()
            .map(|&quiz| (quiz, self.quiz_scope(quiz), self.results_slide_of(quiz)))
            .collect();
        for (_, scope, _) in &entries {
            self.grade_unsent_answer(scope, q, out);
        }
        // A lightbox over a question of an ended quiz holds that question's answer: close it.
        let under_box = self
            .st
            .lightbox
            .as_ref()
            .and_then(|lightbox| self.slides.get(lightbox.base_slide))
            .is_some_and(|slide| entries.iter().any(|(_, scope, _)| scope.has(slide)));
        if under_box {
            let resume_media = entries.iter().all(|(_, _, results)| results.is_none());
            self.close_lightbox(resume_media, out);
            for (_, scope, _) in &entries {
                self.grade_unsent_answer(scope, q, out);
            }
        }
        for (quiz, scope, _) in &entries {
            self.rule_closed_question |= self.slides.iter().any(|slide| {
                scope.has(slide)
                    && slide
                        .question
                        .as_ref()
                        .is_some_and(coursecraft_course::Question::counts_toward_score)
                    && !self.question_locked_on(slide)
            });
            if let Some(clock) = self.st.quiz_clocks.get_mut(clock_key(*quiz)) {
                clock.expired = true;
                clock.pending_submit = true;
                out.push(quiz_time(*quiz, clock));
            }
        }
        entries.into_iter().find_map(|(_, _, results)| {
            results.filter(|slide| self.current_slide().is_none_or(|s| s.id != *slide))
        })
    }

    fn grade_unsent_answer(&mut self, scope: &QuizScope, q: &mut Queue, out: &mut Vec<Effect>) {
        if let Some(slide) = self.current_slide()
            && scope.has(slide)
            && self.has_unsent_answer(slide)
        {
            self.grade_at_time_limit(q, out);
        }
    }

    /// Submit the quizzes whose time ended on this input and whose results slide did
    /// not submit them itself.
    pub(super) fn submit_ended_quizzes(&mut self, out: &mut Vec<Effect>) {
        if !self
            .st
            .quiz_clocks
            .values()
            .any(|clock| clock.pending_submit)
        {
            return;
        }
        for (quiz, _) in self.timed_quizzes() {
            if self
                .st
                .quiz_clocks
                .get(clock_key(quiz))
                .is_some_and(|clock| clock.pending_submit)
            {
                self.submit_quiz(quiz, out);
            }
        }
    }

    /// The results slide of `quiz` in the play order. A slide with a question is not one.
    fn results_slide_of(&self, quiz: Option<&QuizSet>) -> Option<String> {
        let in_play = |id: &str| {
            self.slides
                .iter()
                .any(|slide| slide.id == id && slide.question.is_none())
        };
        if let Some(quiz) = quiz {
            return in_play(&quiz.slide).then(|| quiz.slide.clone());
        }
        let course_wide =
            |slide: &Slide| self.course.quiz_set_of_results_slide(&slide.id).is_none();
        let tracked = self
            .course
            .tracking
            .quiz
            .as_ref()
            .and_then(|tracking| tracking.slide.as_deref())
            .and_then(|id| self.slides.iter().find(|slide| slide.id == id))
            .filter(|slide| slide.question.is_none() && course_wide(slide));
        tracked
            .or_else(|| {
                self.slides.iter().find(|slide| {
                    slide.question.is_none()
                        && course_wide(slide)
                        && self.course.slide_submits_results(slide)
                })
            })
            .map(|slide| slide.id.clone())
    }

    /// Whether the question on screen holds an answer the learner gave and did not
    /// submit. An answer Submit would refuse as incomplete is not one, nor is a wrong
    /// answer that was submitted and not changed since.
    pub(super) fn has_unsent_answer(&self, slide: &Slide) -> bool {
        let Some(question) = &slide.question else {
            return false;
        };
        if self.question_locked_on(slide) {
            return false;
        }
        let submitted = self
            .st
            .answers
            .get(&slide.id)
            .and_then(|_| self.st.review_answers.get(&slide.id));
        match question.kind {
            // These always grade, so look for a sign of the learner's hand.
            QuestionKind::Sequence if !question.drop_downs => {
                let ids: Vec<String> = question.choices.iter().map(|c| c.id.clone()).collect();
                let attempt = self.st.answers.get(&slide.id).map_or(0, |a| a.attempts);
                self.st.sequence != sequence_order(&ids, seed_for(&slide.id, attempt))
            }
            QuestionKind::Freeform => {
                let touched = freeform_units(slide, question).iter().any(|object| {
                    let start = start_state(slide, object);
                    self.st
                        .object_states
                        .get(&slide.id)
                        .and_then(|states| states.get(object))
                        .is_some_and(|state| state != start)
                });
                let now_correct = question
                    .correct_when
                    .as_ref()
                    .is_some_and(|condition| self.eval(condition, 0));
                let given = touched || now_correct;
                let prev_correct = self.st.answers.get(&slide.id).is_some_and(|a| a.correct);
                given
                    && submitted.is_none_or(|sent| {
                        sent.object_states != self.freeform_states(slide, question)
                            || now_correct != prev_correct
                    })
            }
            // The others say themselves when the answer is missing.
            QuestionKind::FillIn => {
                let bound = question
                    .input_object
                    .as_deref()
                    .and_then(|id| slide.object(id))
                    .and_then(|(object, _)| match &object.kind {
                        ObjectKind::TextEntry { variable, .. } => self.st.variables.get(variable),
                        _ => None,
                    });
                let text = match bound {
                    Some(Value::Text(text)) => cap_chars(text, TEXT_CAP),
                    _ => self.st.text_entry.clone(),
                };
                submitted.is_none_or(|sent| sent.text_entry != text)
            }
            _ => submitted.is_none_or(|sent| {
                sent.selected != self.st.selected
                    || sent.text_entry != self.st.text_entry
                    || sent.matches != self.st.matches
                    || sent.word_bank != self.st.word_bank
                    || sent.hotspot_markers != self.st.hotspot_markers
                    || sent.drops != self.st.drops
            }),
        }
    }

    /// The states of the objects a freeform answer reads.
    pub(super) fn freeform_states(
        &self,
        slide: &Slide,
        question: &Question,
    ) -> BTreeMap<String, String> {
        let states = self.st.object_states.get(&slide.id);
        freeform_units(slide, question)
            .into_iter()
            .filter_map(|object| {
                let state = states?.get(&object)?.clone();
                Some((object, state))
            })
            .collect()
    }

    /// Whether a retry of `quiz` would leave some of its questions closed, because the
    /// time of another quiz that covers them ran out. A retry of the course-wide quiz
    /// gives every quiz it clears its time back.
    pub(super) fn retry_stays_closed(&self, quiz: Option<&QuizSet>) -> bool {
        let Some(quiz) = quiz else { return false };
        if !self
            .st
            .quiz_clocks
            .iter()
            .any(|(id, clock)| clock.expired && *id != quiz.id)
        {
            return false;
        }
        let scope = self.quiz_scope(Some(quiz));
        self.timed_quizzes()
            .into_iter()
            .filter(|(other, _)| clock_key(*other) != quiz.id)
            .filter(|(other, _)| {
                self.st
                    .quiz_clocks
                    .get(clock_key(*other))
                    .is_some_and(|clock| clock.expired)
            })
            .any(|(other, _)| {
                let closed = self.quiz_scope(other);
                self.slides
                    .iter()
                    .any(|slide| scope.has(slide) && closed.has(slide))
            })
    }

    /// Every quiz of the course, the course-wide one first.
    fn all_quizzes(&self) -> impl Iterator<Item = Option<&'c QuizSet>> + use<'c> {
        std::iter::once(None).chain(self.course.quizzes.iter().map(Some))
    }

    /// How many times `quiz` can be taken; 0 is no limit.
    fn quiz_attempt_limit(&self, quiz: Option<&QuizSet>) -> u32 {
        self.quiz_settings(quiz)
            .map_or(0, |settings| settings.attempts)
    }

    /// Whether the result of the last attempt `quiz` allows was submitted.
    fn taken_for_good(&self, quiz: Option<&QuizSet>) -> bool {
        let limit = self.quiz_attempt_limit(quiz);
        limit != 0
            && self
                .st
                .quiz_tries
                .get(clock_key(quiz))
                .is_some_and(|tries| tries.taken && tries.used >= limit)
    }

    /// Whether `slide` holds a question of a quiz with no attempts left, which takes no more
    /// answers.
    pub(crate) fn quiz_attempts_over_on(&self, slide: &Slide) -> bool {
        !self.st.quiz_tries.is_empty()
            && slide.question.is_some()
            && self
                .all_quizzes()
                .any(|quiz| self.taken_for_good(quiz) && self.quiz_scope(quiz).has(slide))
    }

    /// Whether the question on screen takes no more answers because its quiz has no attempts
    /// left. False in an answer review.
    #[must_use]
    pub fn quiz_attempts_over(&self) -> bool {
        self.st.reviewing_from.is_none()
            && self
                .current_slide()
                .is_some_and(|slide| self.quiz_attempts_over_on(slide))
    }

    /// Whether the question on screen takes no more answers whatever was answered: its time
    /// or that of its quiz is up, or its quiz has no attempts left.
    #[must_use]
    pub fn question_closed(&self) -> bool {
        self.quiz_time_over()
            || self
                .current_slide()
                .is_some_and(|slide| self.quiz_attempts_over_on(slide))
    }

    /// The quizzes a retry or a new start leaves as they are, with their questions: those
    /// taken with their last attempt, and those of which such a quiz holds every question.
    pub(crate) fn kept_quizzes(&self) -> KeptQuizzes {
        let used_up: Vec<Option<&QuizSet>> = self
            .all_quizzes()
            .filter(|quiz| self.taken_for_good(*quiz))
            .collect();
        if used_up.is_empty() {
            return KeptQuizzes::default();
        }
        let scopes: Vec<QuizScope> = used_up.iter().map(|quiz| self.quiz_scope(*quiz)).collect();
        let slides: BTreeSet<String> = self
            .slides
            .iter()
            .filter(|slide| scopes.iter().any(|scope| scope.has(slide)))
            .map(|slide| slide.id.clone())
            .collect();
        let mut quizzes: BTreeSet<String> = used_up
            .iter()
            .map(|quiz| clock_key(*quiz).to_owned())
            .collect();
        for quiz in self.all_quizzes() {
            let scope = self.quiz_scope(quiz);
            let mut own = self
                .slides
                .iter()
                .filter(|slide| scope.has(slide))
                .peekable();
            if own.peek().is_some() && own.all(|slide| slides.contains(&slide.id)) {
                quizzes.insert(clock_key(quiz).to_owned());
            }
        }
        KeptQuizzes { quizzes, slides }
    }

    /// Whether a question of the kept quizzes was drawn from a bank: another draw would
    /// take it out of the course.
    pub(crate) fn keeps_drawn_question(&self, kept: &KeptQuizzes) -> bool {
        kept.slides.iter().any(|id| self.drawn.contains_key(id))
    }

    /// The quizzes that begin their next attempt when `quiz` is taken again and the
    /// questions of `cleared` lose their answers.
    pub(super) fn quizzes_begun_again(
        &self,
        quiz: Option<&QuizSet>,
        cleared: &QuizScope,
    ) -> BTreeSet<String> {
        self.all_quizzes()
            .filter(|other| {
                clock_key(*other) == clock_key(quiz) || {
                    let scope = self.quiz_scope(*other);
                    self.slides
                        .iter()
                        .any(|slide| cleared.has(slide) && scope.has(slide))
                }
            })
            .map(|other| clock_key(other).to_owned())
            .collect()
    }

    /// Go on in this new state with what `old` holds of the `kept` quizzes, and with the
    /// attempts used of the others.
    pub(crate) fn take_over_quizzes(&mut self, mut old: PlayerState, kept: &KeptQuizzes) {
        clear_quizzes(
            &mut old,
            |slide| kept.slides.contains(slide),
            |quiz| kept.quizzes.contains(quiz),
            |quiz| !kept.quizzes.contains(quiz),
        );
        self.st.quiz_tries = old.quiz_tries;
        // A new start of quizzes with nothing kept needs no record of submissions: none
        // was submitted. That is not so where `quiz_attempts` still counts, or where it
        // is not saved and only the records tell.
        let counted = self.course.quiz.is_some() || !self.course.banks.is_empty();
        if !self.course.quizzes.is_empty() && (!kept.quizzes.is_empty() || !counted) {
            self.st.quiz_submissions = old.quiz_submissions;
            if !counted {
                for quiz in self.all_quizzes() {
                    self.st
                        .quiz_submissions
                        .entry(clock_key(quiz).to_owned())
                        .or_insert(false);
                }
            }
        }
        if kept.quizzes.is_empty() {
            return;
        }
        self.st.answers = old.answers;
        self.st.review_answers = old.review_answers;
        self.st.question_clocks = old.question_clocks;
        self.st.quiz_clocks = old.quiz_clocks;
        self.st.quiz_attempts = old.quiz_attempts;
        old.object_states
            .retain(|slide, _| kept.slides.contains(slide));
        self.st.object_states = old.object_states;
        // The answer of a fill-in question can sit in a variable.
        for slide in self
            .slides
            .iter()
            .filter(|slide| kept.slides.contains(&slide.id))
        {
            if let Some(name) = fill_in_variable(slide)
                && let Some(value) = old.variables.remove(name)
            {
                self.st.variables.insert(name.to_owned(), value);
            }
        }
        if kept.has(self.course.reporting_quiz_set()) {
            self.st.held_quiz = old.held_quiz;
            self.st.last_reported_quiz_status = old.last_reported_quiz_status;
        }
    }

    /// Whether `quiz` can not be taken again: this attempt is its last, or a quiz with no
    /// attempts left holds all its questions.
    pub(super) fn quiz_attempts_used_up(&self, quiz: Option<&QuizSet>) -> bool {
        let limit = self.quiz_attempt_limit(quiz);
        if limit != 0 {
            let tries = self
                .st
                .quiz_tries
                .get(clock_key(quiz))
                .copied()
                .unwrap_or_default();
            // Taking the quiz again counts the current attempt, taken or not.
            if tries.used.saturating_add(u32::from(!tries.taken)) >= limit {
                return true;
            }
        }
        self.kept_quizzes().has(quiz)
    }

    /// Whether the quiz of the results slide on screen can not be taken again because its
    /// attempts are used up.
    #[must_use]
    pub fn no_quiz_attempts_left(&self) -> bool {
        self.quiz_attempts_used_up(self.results_quiz())
    }

    /// Count the current attempt of `quiz` as used, once, when its attempts are limited. The
    /// last one closes the questions of the quiz.
    pub(super) fn note_quiz_taken(&mut self, quiz: Option<&QuizSet>) {
        if self.quiz_attempt_limit(quiz) == 0 {
            return;
        }
        if self
            .st
            .quiz_tries
            .get(clock_key(quiz))
            .is_some_and(|tries| tries.taken)
        {
            return;
        }
        let open: Vec<&Slide> = self
            .slides
            .iter()
            .copied()
            .filter(|slide| {
                slide
                    .question
                    .as_ref()
                    .is_some_and(Question::counts_toward_score)
                    && !self.question_locked_on(slide)
            })
            .collect();
        let tries = self
            .st
            .quiz_tries
            .entry(clock_key(quiz).to_owned())
            .or_default();
        tries.taken = true;
        tries.used = tries.used.saturating_add(1);
        let closed = open.iter().any(|slide| self.quiz_attempts_over_on(slide));
        self.rule_closed_question |= closed;
    }

    /// Whether `object` is a button that takes the quiz again and that would be refused
    /// now. Hosts show it as unavailable.
    #[must_use]
    pub fn retry_unavailable(&self, object: &str) -> bool {
        let quiz = self.results_quiz();
        (self.quiz_attempts_used_up(quiz)
            || (self.st.quiz_clocks.values().any(|clock| clock.expired)
                && self.retry_stays_closed(quiz)))
            && self.current_slide().is_some_and(|slide| {
                slide
                    .triggers
                    .iter()
                    .chain(slide.layers.iter().flat_map(|layer| layer.triggers.iter()))
                    .any(|trigger| {
                        !trigger.disabled
                            && trigger.action == Action::RetryQuiz
                            && matches!(&trigger.when, Event::Click { object: id } if id == object)
                    })
            })
    }

    /// Whether the player is paused over a question whose clock, or that of its quiz, would
    /// run, on the slide or under the lightbox. Hosts cover it, and it takes no input.
    #[must_use]
    pub fn quiz_question_covered(&self) -> bool {
        if !self.st.player_paused || self.dialog_layer_open() || self.st.reviewing_from.is_some() {
            return false;
        }
        if self.question_clock_waits() {
            return true;
        }
        if !self.st.quiz_clocks.values().any(|clock| clock.running) {
            return false;
        }
        let under = self
            .st
            .lightbox
            .as_ref()
            .and_then(|lightbox| self.slides.get(lightbox.base_slide))
            .copied();
        self.timed_quizzes().into_iter().any(|(quiz, _)| {
            self.st
                .quiz_clocks
                .get(clock_key(quiz))
                .is_some_and(|clock| clock.running)
                && {
                    let scope = self.quiz_scope(quiz);
                    [self.current_slide(), under]
                        .into_iter()
                        .flatten()
                        .any(|slide| scope.has(slide))
                }
        })
    }

    /// Whether `slide` holds a question of a quiz whose time is up.
    pub(crate) fn quiz_time_over_on(&self, slide: &Slide) -> bool {
        self.st.quiz_clocks.values().any(|clock| clock.expired)
            && self.timed_quizzes().into_iter().any(|(quiz, _)| {
                self.st
                    .quiz_clocks
                    .get(clock_key(quiz))
                    .is_some_and(|clock| clock.expired)
                    && self.quiz_scope(quiz).has(slide)
            })
    }

    /// Whether the question on screen is closed because its quiz, or the question itself,
    /// ran out of time.
    #[must_use]
    pub fn quiz_time_over(&self) -> bool {
        self.current_slide()
            .is_some_and(|slide| self.quiz_time_over_on(slide) || self.question_time_over_on(slide))
    }

    /// The time to show: of the running clock that ends first, or, on the results slide
    /// and the questions of a quiz whose time is up, that it is up.
    #[must_use]
    pub fn quiz_time_left(&self) -> Option<QuizTimeLeft> {
        if self.st.quiz_clocks.is_empty() || self.st.reviewing_from.is_some() {
            return None;
        }
        let timed = self.timed_quizzes();
        let clock_of = |quiz: Option<&QuizSet>| self.st.quiz_clocks.get(clock_key(quiz));
        let running = timed
            .iter()
            .filter_map(|(quiz, limit_ms)| Some((clock_of(*quiz)?, *limit_ms)))
            .filter(|(clock, _)| clock.running)
            .min_by_key(|(clock, _)| clock.remaining_ms);
        if let Some((clock, limit_ms)) = running {
            return Some(QuizTimeLeft {
                remaining_s: clock.remaining_ms.div_ceil(1000),
                limit_s: limit_ms / 1000,
                up: false,
            });
        }
        let slide = self.current_slide()?;
        timed
            .iter()
            .find(|(quiz, _)| {
                clock_of(*quiz).is_some_and(|clock| clock.expired)
                    && (self.quiz_scope(*quiz).has(slide)
                        || self.results_slide_of(*quiz).as_deref() == Some(slide.id.as_str()))
            })
            .map(|(_, limit_ms)| QuizTimeLeft {
                remaining_s: 0,
                limit_s: limit_ms / 1000,
                up: true,
            })
    }

    /// Whole seconds left for `quiz`, rounded up: the whole limit before it starts,
    /// `None` without a limit.
    pub(crate) fn quiz_seconds_left(&self, quiz: Option<&QuizSet>) -> Option<u64> {
        let limit = self.quiz_settings(quiz)?.time_limit_s?;
        Some(
            self.st
                .quiz_clocks
                .get(clock_key(quiz))
                .map_or(u64::from(limit), |clock| clock.remaining_ms.div_ceil(1000)),
        )
    }

    /// Real milliseconds until the time shown changes; `None` when no clock runs.
    pub(crate) fn quiz_clock_next_wake(&self) -> Option<u32> {
        self.st
            .quiz_clocks
            .values()
            .filter(|clock| clock.running && !clock.expired)
            .map(|clock| {
                let into_second = clock.remaining_ms.saturating_sub(1) % 1000;
                u32::try_from(into_second.saturating_add(1)).unwrap_or(1000)
            })
            .chain(self.question_clock_next_wake())
            .min()
    }
}

/// The variable a fill-in question reads its answer from.
pub(super) fn fill_in_variable(slide: &Slide) -> Option<&str> {
    let question = slide.question.as_ref()?;
    if question.kind != QuestionKind::FillIn {
        return None;
    }
    let (object, _) = slide.object(question.input_object.as_deref()?)?;
    match &object.kind {
        ObjectKind::TextEntry { variable, .. } => Some(variable),
        _ => None,
    }
}

/// Whether `input` acts on what the slide shows. Leaving the slide, the player's own
/// controls, the keyboard focus and the passing of time do not.
pub(super) fn acts_on_slide(input: &Input) -> bool {
    matches!(
        input,
        Input::Click { .. }
            | Input::DoubleClick { .. }
            | Input::RightClick { .. }
            | Input::InputReleased { .. }
            | Input::SlideBackgroundClick
            | Input::LinkClicked { .. }
            | Input::HoverStart { .. }
            | Input::VideoPlayPause { .. }
            | Input::VideoSeek { .. }
            | Input::Key { .. }
            | Input::KeyPressed { .. }
            | Input::SelectChoice { .. }
            | Input::Submit
            | Input::TextEntered { .. }
            | Input::SequenceMoved { .. }
            | Input::MatchSelected { .. }
            | Input::WordBankPlaced { .. }
            | Input::HotspotClicked { .. }
            | Input::HotspotMarkerRemoved { .. }
            | Input::SetInputValue { .. }
            | Input::MarkerToggled { .. }
            | Input::PanelScrolled { .. }
            | Input::DragDropped { .. }
            | Input::ObjectDropped { .. }
    )
}

fn quiz_time(quiz: Option<&QuizSet>, clock: &QuizClock) -> Effect {
    Effect::QuizTime {
        quiz: quiz.map(|quiz| quiz.id.clone()),
        remaining_s: clock.remaining_ms.div_ceil(1000),
    }
}
