//! Which questions a quiz covers, what it scores, its time limit and its submission.
//! See "Quizzes with their own results slide" and "Time limit" in
//! `docs/spec/triggers.md`.
//!
//! A quiz is written `Option<&QuizSet>`: `None` is the course-wide quiz, which covers
//! every question in the play order.

use std::collections::BTreeSet;

use coursecraft_course::{
    CompletionStatus, QuestionKind, QuizSet, QuizSettings, Slide, SlideTarget,
};

use super::Queue;
use super::questions::{freeform_answer_objects, seed_for, sequence_order};
use crate::{Effect, Player, QuizClock, QuizTimeLeft};

/// The questions a quiz covers.
pub(super) struct QuizScope {
    /// Play-order slide ids; `None` for the course-wide quiz.
    ids: Option<BTreeSet<String>>,
    /// Practice questions stay out unless the quiz has nothing else.
    graded: bool,
}

impl QuizScope {
    /// Whether `slide` holds a question of the quiz.
    pub(super) fn has(&self, slide: &Slide) -> bool {
        slide
            .question
            .as_ref()
            .is_some_and(|q| !self.graded || !q.practice)
            && self.ids.as_ref().is_none_or(|ids| ids.contains(&slide.id))
    }
}

/// How a quiz is named in `PlayerState::quiz_clocks`.
fn clock_key(quiz: Option<&QuizSet>) -> &str {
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
        let draws = self
            .course
            .slides()
            .any(|slide| slide.draw.is_some() && quiz.questions.contains(&slide.id));
        if draws {
            for (slide, origin) in
                crate::draw::play_order_with_origin(self.course, self.st.draw_seed)
            {
                if origin.is_some_and(|draw| quiz.questions.contains(&draw.id)) {
                    ids.insert(slide.id.clone());
                }
            }
        }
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
            },
            Some(quiz) => {
                let ids = self.quiz_slide_ids(quiz);
                let graded = self.slides.iter().any(|s| {
                    ids.contains(&s.id) && s.question.as_ref().is_some_and(|q| !q.practice)
                });
                QuizScope {
                    ids: Some(ids),
                    graded,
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

    /// Submit `quiz`: count the attempt, stop its clock and send its result. Only the
    /// quiz that reports to the LMS sends `Score` and `Completion`.
    pub(super) fn submit_quiz(&mut self, quiz: Option<&'c QuizSet>, out: &mut Vec<Effect>) {
        self.st.quiz_attempts = self.st.quiz_attempts.saturating_add(1);
        if let Some(clock) = self.st.quiz_clocks.get_mut(clock_key(quiz)) {
            clock.running = false;
            clock.pending_submit = false;
        }
        let slides = self.quiz_slides(quiz);
        let (raw, max) = self.points_and_max(&slides);
        // `percent_of` is the one percent rule (points share, with the
        // BH-B5 graded-share fallback when graded questions total 0 points,
        // and 100 when there are no graded questions): `Course.ScorePercent`
        // and `Quiz.Passed` read the same value.
        let percent = u8::try_from(self.percent_of(&slides)).unwrap_or(100);
        let status = match self.quiz_settings(quiz) {
            Some(qz) if percent >= qz.passing_percent => CompletionStatus::Passed,
            Some(_) => CompletionStatus::Failed,
            None => CompletionStatus::Completed,
        };
        let clamp = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        if !self.course.quizzes.is_empty() {
            out.push(Effect::QuizResult {
                quiz: quiz.map(|quiz| quiz.id.clone()),
                raw: clamp(raw),
                max: clamp(max),
                percent,
                passed: status != CompletionStatus::Failed,
            });
        }
        let reporting = self.course.reporting_quiz_set().map(|quiz| &quiz.id);
        if reporting != quiz.map(|quiz| &quiz.id) {
            return;
        }
        out.push(Effect::Score {
            raw: clamp(raw),
            max: clamp(max),
            percent,
            status,
        });
        out.push(Effect::Completion { status });
    }

    /// Whether review visits `slide`: an answered question of the quiz under review, and
    /// a wrong one when the quiz shows only those.
    pub(super) fn review_visits(&self, scope: &QuizScope, only_wrong: bool, slide: &Slide) -> bool {
        scope.has(slide)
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
    pub(super) fn tick_quiz_clocks(&mut self, ms: u32, q: &mut Queue, out: &mut Vec<Effect>) {
        if self.st.quiz_clocks.is_empty() || self.quiz_clocks_held() {
            return;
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
        let mut jumped = false;
        for quiz in ended {
            self.end_quiz_time(quiz, &mut jumped, q, out);
        }
    }

    /// Whether the clocks stand still: the learner paused the player, or is reviewing.
    fn quiz_clocks_held(&self) -> bool {
        (self.st.player_paused && !self.dialog_layer_open()) || self.st.reviewing_from.is_some()
    }

    /// Time is up: submit the answer on screen, close the quiz's questions and go to its
    /// results slide. The quiz is submitted there, or here when it has no results slide.
    fn end_quiz_time(
        &mut self,
        quiz: Option<&'c QuizSet>,
        jumped: &mut bool,
        q: &mut Queue,
        out: &mut Vec<Effect>,
    ) {
        let scope = self.quiz_scope(quiz);
        if let Some(slide) = self.current_slide()
            && scope.has(slide)
            && self.has_unsent_answer(slide)
        {
            self.grade_at_time_limit(q, out);
        }
        let results = self.results_slide_of(quiz);
        if let Some(clock) = self.st.quiz_clocks.get_mut(clock_key(quiz)) {
            clock.expired = true;
            clock.pending_submit = true;
            out.push(quiz_time(quiz, clock));
        }
        if let Some(slide) = results
            && !*jumped
            && self.current_slide().is_none_or(|s| s.id != slide)
        {
            *jumped = true;
            self.jump(&SlideTarget::Id(slide), q, out);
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

    /// The results slide of `quiz` in the play order.
    fn results_slide_of(&self, quiz: Option<&QuizSet>) -> Option<String> {
        let in_play = |id: &str| self.slides.iter().any(|slide| slide.id == id);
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
                self.slides
                    .iter()
                    .find(|slide| course_wide(slide) && self.course.slide_submits_results(slide))
            })
            .map(|slide| slide.id.clone())
    }

    /// Whether the question on screen holds an answer the learner gave and did not
    /// submit. An answer Submit would refuse as incomplete is not one.
    fn has_unsent_answer(&self, slide: &Slide) -> bool {
        let Some(question) = &slide.question else {
            return false;
        };
        if self.question_locked_on(slide) {
            return false;
        }
        match question.kind {
            // These always grade, so look for a sign of the learner's hand.
            QuestionKind::Sequence => {
                let ids: Vec<String> = question.choices.iter().map(|c| c.id.clone()).collect();
                let attempt = self.st.answers.get(&slide.id).map_or(0, |a| a.attempts);
                self.st.sequence != sequence_order(&ids, seed_for(&slide.id, attempt))
            }
            QuestionKind::Freeform => {
                let touched = freeform_answer_objects(question).iter().any(|object| {
                    let start = slide
                        .object(object)
                        .map_or("normal", |(obj, _)| obj.start_state());
                    self.st
                        .object_states
                        .get(&slide.id)
                        .and_then(|states| states.get(object))
                        .is_some_and(|state| state != start)
                });
                touched
                    || question
                        .correct_when
                        .as_ref()
                        .is_some_and(|condition| self.eval(condition, 0))
            }
            // The others say themselves when the answer is missing.
            _ => true,
        }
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

    /// Whether the question on screen is closed because its quiz ran out of time.
    #[must_use]
    pub fn quiz_time_over(&self) -> bool {
        self.current_slide()
            .is_some_and(|slide| self.quiz_time_over_on(slide))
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
            .min()
    }

    /// Forget the clocks of the quiz being taken again: all of them for the course-wide quiz.
    pub(super) fn reset_quiz_clocks(&mut self, quiz: Option<&QuizSet>) {
        match quiz {
            None => self.st.quiz_clocks.clear(),
            Some(quiz) => {
                self.st.quiz_clocks.remove(&quiz.id);
            }
        }
    }
}

fn quiz_time(quiz: Option<&QuizSet>, clock: &QuizClock) -> Effect {
    Effect::QuizTime {
        quiz: quiz.map(|quiz| quiz.id.clone()),
        remaining_s: clock.remaining_ms.div_ceil(1000),
    }
}
