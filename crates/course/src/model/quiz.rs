//! Quizzes with their own results slide, the quiz that reports to the LMS and the
//! course's defaults for new questions. See `docs/spec/course-model.md`, "Quiz options".

use serde::{Deserialize, Serialize};

use super::questions::Question;
use super::types::{Course, QuizSettings, QuizTracking, Slide};

/// The largest pass mark in points.
pub const MAX_PASSING_POINTS: u32 = 1_000_000;

/// The most times a quiz can be allowed to be taken.
pub const MAX_QUIZ_ATTEMPTS: u32 = 100;

/// Longest time limit of a quiz, in seconds (one day).
pub const MAX_QUIZ_TIME_LIMIT_S: u32 = 86_400;
/// Shortest time limit of a quiz, in seconds.
pub const MIN_QUIZ_TIME_LIMIT_S: u32 = 10;
/// Most points a wrong answer may take off.
pub const MAX_QUESTION_PENALTY: u32 = 1000;
/// Most quizzes with their own results slide in one course.
pub const MAX_QUIZ_SETS: usize = 100;

/// A quiz with its own results slide: the questions it scores, its pass mark and its
/// options. A course without any keeps the one course-wide quiz (`Course::quiz`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuizSet {
    pub id: String,
    pub title: String,
    /// The results slide: `submit_results`, `retry_quiz` and `review_quiz` on it act on
    /// this quiz only.
    pub slide: String,
    /// The question slides this quiz scores. A draw slide's id stands for every question
    /// it draws.
    pub questions: Vec<String>,
    pub settings: QuizSettings,
}

/// What a new question starts with, in place of the built-in values. An unset field
/// keeps the built-in value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub penalty: Option<u32>,
    /// Attempts allowed; 0 = unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shuffle: Option<bool>,
}

impl QuestionDefaults {
    /// Whether nothing is set: omitted from `course.json`.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Give a newly made question these values. Points, penalty and attempts apply to
    /// graded kinds only.
    pub fn apply(&self, question: &mut Question) {
        if !question.is_survey() {
            if let Some(points) = self.points {
                question.points = points;
            }
            if let Some(penalty) = self.penalty {
                question.penalty = penalty;
            }
            if let Some(attempts) = self.attempts {
                question.attempts = attempts;
            }
        }
        if let Some(shuffle) = self.shuffle
            && question.takes_shuffle()
        {
            question.shuffle = shuffle;
        }
    }
}

impl Course {
    /// The quiz called `id`, among those with their own results slide.
    #[must_use]
    pub fn quiz_set(&self, id: &str) -> Option<&QuizSet> {
        self.quizzes.iter().find(|quiz| quiz.id == id)
    }

    /// The quiz whose results slide is `slide`. `None` is the course-wide quiz.
    #[must_use]
    pub fn quiz_set_of_results_slide(&self, slide: &str) -> Option<&QuizSet> {
        self.quizzes.iter().find(|quiz| quiz.slide == slide)
    }

    /// The quiz that sends its score and pass or fail to the LMS; `None` is the
    /// course-wide quiz.
    ///
    /// 1. With quiz-result tracking on, the quiz of the slide it names, or the
    ///    course-wide quiz when it names none or a slide of no quiz.
    /// 2. Otherwise the course-wide quiz when a results slide belongs to no quiz.
    /// 3. Otherwise the quiz whose results slide comes last in the course.
    #[must_use]
    pub fn reporting_quiz_set(&self) -> Option<&QuizSet> {
        if self.quizzes.is_empty() {
            return None;
        }
        if let Some(QuizTracking { slide }) = &self.tracking.quiz {
            return slide
                .as_deref()
                .and_then(|id| self.quiz_set_of_results_slide(id));
        }
        if self
            .results_slides()
            .any(|slide| self.quiz_set_of_results_slide(&slide.id).is_none())
        {
            return None;
        }
        self.slides()
            .filter_map(|slide| self.quiz_set_of_results_slide(&slide.id))
            .last()
    }

    /// The settings of the quiz that reports to the LMS (see
    /// [`Course::reporting_quiz_set`]).
    #[must_use]
    pub fn reporting_quiz(&self) -> Option<QuizSettings> {
        match self.reporting_quiz_set() {
            Some(quiz) => Some(quiz.settings),
            None => self.quiz,
        }
    }

    /// Forget slides that are gone: a quiz without its results slide or without any
    /// question goes, the others lose the missing questions, and draws lose the bank
    /// questions they always or never include.
    pub fn drop_quiz_references(&mut self, gone: impl Fn(&str) -> bool) {
        self.quizzes.retain_mut(|quiz| {
            quiz.questions.retain(|id| !gone(id));
            !gone(&quiz.slide) && !quiz.questions.is_empty()
        });
        for slide in self
            .scenes
            .iter_mut()
            .flat_map(|scene| scene.slides.iter_mut())
        {
            if let Some(draw) = &mut slide.draw {
                draw.always.retain(|id| !gone(id));
                draw.never.retain(|id| !gone(id));
            }
        }
    }
}

/// The parts of a bank a draw takes whole: a question on its own, or the questions that
/// share a `draw_group`, as indices into `slides`. Parts are listed by first question,
/// and the questions of a part keep the bank's order.
#[must_use]
pub fn draw_units(slides: &[Slide]) -> Vec<Vec<usize>> {
    let mut units: Vec<Vec<usize>> = Vec::new();
    let mut by_group: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for (i, slide) in slides.iter().enumerate() {
        let group = slide
            .question
            .as_ref()
            .map_or("", |q| q.draw_group.as_str());
        if group.is_empty() {
            units.push(vec![i]);
            continue;
        }
        if let Some(unit) = by_group.get(group).and_then(|at| units.get_mut(*at)) {
            unit.push(i);
        } else {
            by_group.insert(group, units.len());
            units.push(vec![i]);
        }
    }
    units
}

/// The largest total of `sizes`, each used at most once, that is not above `target`.
#[must_use]
pub fn best_draw_total(sizes: &[usize], target: usize) -> usize {
    let target = target.min(sizes.iter().fold(0usize, |sum, n| sum.saturating_add(*n)));
    let mut reach = vec![false; target.saturating_add(1)];
    if let Some(first) = reach.first_mut() {
        *first = true;
    }
    for &size in sizes {
        for total in (size..=target).rev() {
            let from = total
                .checked_sub(size)
                .and_then(|i| reach.get(i).copied())
                .unwrap_or(false);
            if from && let Some(slot) = reach.get_mut(total) {
                *slot = true;
            }
        }
    }
    reach.iter().rposition(|ok| *ok).unwrap_or(0)
}
