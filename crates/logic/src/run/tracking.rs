//! How the result of the quiz that reports joins the other completion rules.
//! See "Tracking" in `docs/spec/triggers.md`.

use coursecraft_course::TrackingMode;

use crate::{CompletionStatus, Effect, HeldQuiz, Player};

/// Whether `held` stands against a later `result`: a pass is never lowered by a failed or
/// lower-scoring attempt.
fn stands_against(held: &HeldQuiz, result: &HeldQuiz) -> bool {
    held.status == CompletionStatus::Passed
        && (result.status != CompletionStatus::Passed || result.percent < held.percent)
}

impl Player<'_> {
    /// Report the submitted `result` of the quiz that reports. Under `mode: all` its status
    /// is held while another rule is not met yet; the score goes out at once either way.
    pub(super) fn report_quiz_result(&mut self, result: HeldQuiz, out: &mut Vec<Effect>) {
        if self.course.tracking.mode == TrackingMode::All && !self.non_quiz_all_rules_met() {
            if self
                .st
                .held_quiz
                .is_some_and(|held| stands_against(&held, &result))
            {
                return;
            }
            self.st.held_quiz = Some(result);
            out.push(Effect::Score {
                raw: result.raw,
                max: result.max,
                percent: result.percent,
                status: CompletionStatus::Incomplete,
            });
            return;
        }
        let result = match self.st.held_quiz.take() {
            Some(held) if stands_against(&held, &result) => held,
            _ => result,
        };
        self.send_quiz_result(result, out);
    }

    /// Send a held result, now that nothing holds it. Returns whether it completed the course.
    pub(super) fn release_held_quiz(&mut self, out: &mut Vec<Effect>) -> bool {
        let Some(held) = self.st.held_quiz.take() else {
            return false;
        };
        self.send_quiz_result(held, out);
        matches!(
            held.status,
            CompletionStatus::Passed | CompletionStatus::Completed
        )
    }

    fn send_quiz_result(&mut self, result: HeldQuiz, out: &mut Vec<Effect>) {
        if self.course.tracking.mode == TrackingMode::All && self.course.tracking.quiz.is_some() {
            self.st.all_tracking_reported = true;
        }
        if self.st.last_reported_quiz_status != Some(CompletionStatus::Passed)
            || result.status == CompletionStatus::Passed
        {
            self.st.last_reported_quiz_status = Some(result.status);
        }
        out.push(Effect::Score {
            raw: result.raw,
            max: result.max,
            percent: result.percent,
            status: result.status,
        });
        out.push(Effect::Completion {
            status: result.status,
        });
    }

    /// Rule `all`, every other rule met, and nothing held or reported: the learner may have
    /// finished the quiz before the course asked for all rules. Submit it when its questions
    /// are all closed. One whose time ran out takes no new submission, so what it scored is
    /// reported as it is.
    pub(super) fn report_finished_quiz(&mut self, out: &mut Vec<Effect>) {
        let quiz = self.course.reporting_quiz_set();
        if self.quiz_closed_by_time(quiz) {
            self.report_quiz_result(self.quiz_result(quiz), out);
        } else if self.quiz_tracking_all_questions_locked() {
            self.submit_quiz(quiz, out);
        }
    }

    /// The quiz that reports is taken again: a held result that did not pass is forgotten,
    /// and a failed one that was reported does not end the course.
    pub(crate) fn reopen_quiz_report(&mut self) {
        self.st.held_quiz = self
            .st
            .held_quiz
            .filter(|held| held.status == CompletionStatus::Passed);
        if self.course.tracking.quiz.is_some()
            && self.st.last_reported_quiz_status == Some(CompletionStatus::Failed)
        {
            self.st.all_tracking_reported = false;
        }
    }
}
