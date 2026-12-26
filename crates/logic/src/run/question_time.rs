//! The time limit of one question. See "Time limit of a question" in
//! `docs/spec/triggers.md`.

use coursecraft_course::{Question, Slide};

use super::Queue;
use super::questions::Submission;
use crate::{Effect, Player, QuestionClock, QuizTimeLeft};

/// The time limit of the slide's question, in milliseconds.
fn limit_ms(slide: &Slide) -> Option<u64> {
    let seconds = slide.question.as_ref()?.time_limit_s?;
    Some(u64::from(seconds).saturating_mul(1000))
}

impl<'c> Player<'c> {
    /// The slide on screen and the one under an open lightbox, when their question has a
    /// time limit.
    fn timed_questions_in_view(&self) -> Vec<(&'c Slide, u64)> {
        let under = self
            .st
            .lightbox
            .as_ref()
            .and_then(|lightbox| self.slides.get(lightbox.base_slide))
            .copied();
        [self.slide(), under]
            .into_iter()
            .flatten()
            .filter_map(|slide| Some((slide, limit_ms(slide)?)))
            .collect()
    }

    /// The clocks in view that run: started, not over, their question still open.
    fn running_question_clocks(&self) -> Vec<(&'c Slide, u64, QuestionClock)> {
        self.timed_questions_in_view()
            .into_iter()
            .filter(|(slide, _)| !self.question_locked_on(slide))
            .filter_map(|(slide, limit)| {
                let clock = self.st.question_clocks.get(&slide.id)?;
                Some((slide, limit, *clock))
            })
            .collect()
    }

    /// Start the clock of the question on screen once its answers show. Coming back to a
    /// question goes on with the time that was left.
    pub(super) fn start_question_clock(&mut self, out: &mut Vec<Effect>) {
        let Some(slide) = self.slide() else { return };
        let (Some(limit), Some(question)) = (limit_ms(slide), &slide.question) else {
            return;
        };
        if self.question_locked_on(slide) {
            return;
        }
        if let Some(clock) = self.st.question_clocks.get_mut(&slide.id) {
            // An update of the course may have shortened the limit.
            clock.remaining_ms = clock.remaining_ms.min(limit);
            return;
        }
        if !self.question_on_screen(question) {
            return;
        }
        self.st.question_clocks.insert(
            slide.id.clone(),
            QuestionClock {
                remaining_ms: limit,
                expired: false,
            },
        );
        out.push(question_time(slide, limit));
    }

    /// Run the clocks in view by `ms` of real time and close the questions whose time is
    /// up. Runs after the quiz clocks, so a quiz that ends on the same tick has closed its
    /// questions already.
    pub(super) fn tick_question_clocks(&mut self, ms: u32, q: &mut Queue, out: &mut Vec<Effect>) {
        if self.quiz_clocks_held() {
            return;
        }
        for (slide, _, clock) in self.running_question_clocks() {
            let left = clock.remaining_ms.saturating_sub(u64::from(ms));
            if left == 0 {
                self.end_question_time(slide, q, out);
                continue;
            }
            if let Some(clock) = self.st.question_clocks.get_mut(&slide.id) {
                clock.remaining_ms = left;
            }
            if left.div_ceil(60_000) != clock.remaining_ms.div_ceil(60_000) {
                out.push(question_time(slide, left));
            }
        }
        // A question whose answers show later in the timeline starts here.
        self.start_question_clock(out);
    }

    /// Submit the answer as it stands and close the question.
    fn end_question_time(&mut self, slide: &'c Slide, q: &mut Queue, out: &mut Vec<Effect>) {
        // The answer of a question under a lightbox is kept with that slide: close the box.
        if self.st.lightbox.is_some() && self.slide().is_none_or(|here| here.id != slide.id) {
            self.close_lightbox(true, out);
        }
        if self.slide().is_some_and(|here| here.id == slide.id) && self.has_unsent_answer(slide) {
            self.grade_question(Submission::QuestionTime, q, out);
        }
        self.time_closed_question |= slide
            .question
            .as_ref()
            .is_some_and(Question::counts_toward_score)
            && !self.question_locked_on(slide);
        self.st.question_clocks.insert(
            slide.id.clone(),
            QuestionClock {
                remaining_ms: 0,
                expired: true,
            },
        );
        out.push(question_time(slide, 0));
    }

    /// Whether the time of the slide's question ran out.
    pub(crate) fn question_time_over_on(&self, slide: &Slide) -> bool {
        limit_ms(slide).is_some()
            && self
                .st
                .question_clocks
                .get(&slide.id)
                .is_some_and(|clock| clock.expired)
    }

    /// Whether the clock of a question in view would run if the player were not paused.
    pub(super) fn question_clock_waits(&self) -> bool {
        !self.running_question_clocks().is_empty()
    }

    /// The time to show for the question on screen: what is left of it, or that it is up.
    #[must_use]
    pub fn question_time_left(&self) -> Option<QuizTimeLeft> {
        if self.st.question_clocks.is_empty() || self.st.reviewing_from.is_some() {
            return None;
        }
        let slide = self.current_slide()?;
        let limit = limit_ms(slide)?;
        let clock = self.st.question_clocks.get(&slide.id)?;
        // The end of the quiz speaks for its questions, and an answer stops the clock.
        if self.quiz_time_over_on(slide) || (!clock.expired && self.question_locked_on(slide)) {
            return None;
        }
        Some(QuizTimeLeft {
            remaining_s: clock.remaining_ms.div_ceil(1000),
            limit_s: limit / 1000,
            up: clock.expired,
        })
    }

    /// Real milliseconds until the time shown for a question changes.
    pub(super) fn question_clock_next_wake(&self) -> Option<u32> {
        if self.st.question_clocks.is_empty() || self.quiz_clocks_held() {
            return None;
        }
        self.running_question_clocks()
            .into_iter()
            .map(|(_, _, clock)| {
                let into_second = clock.remaining_ms.saturating_sub(1) % 1000;
                u32::try_from(into_second.saturating_add(1)).unwrap_or(1000)
            })
            .min()
    }
}

fn question_time(slide: &Slide, remaining_ms: u64) -> Effect {
    Effect::QuestionTime {
        slide: slide.id.clone(),
        remaining_s: remaining_ms.div_ceil(1000),
    }
}
