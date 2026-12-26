//! How the enabled completion options (slides viewed, quiz result, variable)
//! combine into one report. See "Tracking" in `docs/spec/triggers.md`.

use coursecraft_course::Value;

use crate::{CompletionStatus, Effect, Player};

/// One submitted quiz result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuizResult {
    pub raw: u32,
    pub max: u32,
    pub percent: u8,
    pub status: CompletionStatus,
}

/// What the completion options have reported, in this session and earlier ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackingReports {
    /// The variable option has reported completion.
    pub variable: bool,
    /// Every enabled option was met and the course was reported complete.
    pub all: bool,
    /// A submitted quiz result waiting for the other options.
    pub quiz: Option<QuizResult>,
    /// The fields above are up to date: they were read from suspend data, an
    /// older saved session was looked at once, or this session has handled its
    /// first input. Suspend data holds them only when this is set. Hosts rebuild the player
    /// every frame, and a later rebuild must not guess again.
    pub(crate) settled: bool,
}

impl TrackingReports {
    /// What a course restart keeps: a report made stays made, a waiting quiz
    /// result belongs to the answers the restart clears. That of a quiz with no attempts
    /// left is put back with them (`Player::take_over_quizzes`).
    pub(crate) fn after_restart(self) -> Self {
        Self { quiz: None, ..self }
    }

    /// A retry reopens a waiting result that did not pass.
    pub(crate) fn forget_unpassed_quiz(&mut self) {
        if self
            .quiz
            .is_some_and(|held| held.status != CompletionStatus::Passed)
        {
            self.quiz = None;
        }
    }
}

/// Whether `effects` already report the course completed or passed.
fn reports_completion(effects: &[Effect]) -> bool {
    effects.iter().any(|e| {
        matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed | CompletionStatus::Completed
            }
        )
    })
}

impl Player<'_> {
    fn slides_option_met(&self) -> bool {
        self.slides_viewed_threshold()
            .is_some_and(|threshold| self.visited_play_slides() >= threshold)
    }

    fn variable_option_met(&self) -> bool {
        self.course
            .tracking
            .variable
            .as_deref()
            .is_some_and(|name| self.value(name) == Some(Value::Bool(true)))
    }

    /// Whether at least one option is enabled and every enabled one is met.
    fn all_options_met(&self) -> bool {
        let tracking = &self.course.tracking;
        tracking.enabled_options() > 0
            && (tracking.slides_viewed.is_none() || self.slides_option_met())
            && (tracking.quiz.is_none() || self.st.tracking_reports.quiz.is_some())
            && (tracking.variable.is_none() || self.variable_option_met())
    }

    /// Report a submitted quiz result, or hold its status until the other
    /// options are met. The score goes out at once either way.
    pub(super) fn report_quiz_result(&mut self, result: QuizResult, out: &mut Vec<Effect>) {
        if self.course.tracking.rule == coursecraft_course::TrackingRule::All
            && self.course.tracking.quiz.is_some()
            && !self.st.tracking_reports.all
        {
            // A result that passed is never replaced by a later one that did not.
            let keep = self.st.tracking_reports.quiz.is_some_and(|held| {
                held.status == CompletionStatus::Passed
                    && (result.status != CompletionStatus::Passed || result.percent < held.percent)
            });
            if !keep {
                self.st.tracking_reports.quiz = Some(result);
            }
            if !self.all_options_met() {
                if !keep {
                    out.push(Effect::Score {
                        raw: result.raw,
                        max: result.max,
                        percent: result.percent,
                        status: CompletionStatus::Incomplete,
                    });
                }
                return;
            }
            self.report_all(out);
            return;
        }
        push_result(result, out);
    }

    /// Rule `all`: report once, when the last enabled option is met.
    pub(super) fn report_when_all_met(&mut self, out_start: usize, out: &mut Vec<Effect>) {
        if self.st.tracking_reports.all || !self.all_options_met() {
            return;
        }
        if self.course.tracking.quiz.is_none()
            && reports_completion(out.get(out_start..).unwrap_or(&[]))
        {
            self.st.tracking_reports.all = true;
            return;
        }
        self.report_all(out);
    }

    fn report_all(&mut self, out: &mut Vec<Effect>) {
        self.st.tracking_reports.all = true;
        match self.st.tracking_reports.quiz.take() {
            Some(result) => push_result(result, out),
            None => out.push(Effect::Completion {
                status: CompletionStatus::Completed,
            }),
        }
    }

    /// Rule `any`: slides viewed and the variable each report once.
    pub(super) fn report_when_any_met(&mut self, out_start: usize, out: &mut Vec<Effect>) {
        let mut met = false;
        if !self.st.slides_tracking_reported && self.slides_option_met() {
            self.st.slides_tracking_reported = true;
            met = true;
        }
        if !self.st.tracking_reports.variable && self.variable_option_met() {
            self.st.tracking_reports.variable = true;
            met = true;
        }
        if met && !reports_completion(out.get(out_start..).unwrap_or(&[])) {
            out.push(Effect::Completion {
                status: CompletionStatus::Completed,
            });
        }
    }

    /// Fill in after a resume what suspend data written before it held the reports does
    /// not say: a quiz submitted under rule `all` still waits for the other options.
    /// Nothing counts as reported: the versions that wrote such data knew neither the
    /// variable nor rule `all`, so an option already met reports on `Start`. A host takes
    /// a repeated report as no change.
    pub(crate) fn restore_tracking_reports(&mut self) {
        // Nothing visited: a new player that has not started yet.
        if self.st.tracking_reports.settled || self.st.visited.is_empty() {
            return;
        }
        self.st.tracking_reports.settled = true;
        if self.course.tracking.rule != coursecraft_course::TrackingRule::All {
            return;
        }
        let quiz = self.course.reporting_quiz_set();
        if self.course.tracking.quiz.is_some() && self.quiz_was_submitted(quiz) {
            self.st.tracking_reports.quiz = Some(self.quiz_result(quiz));
        }
    }
}

fn push_result(result: QuizResult, out: &mut Vec<Effect>) {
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
