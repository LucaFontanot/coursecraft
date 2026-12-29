//! What a printed result of a quiz says. See "Printing" in `docs/spec/triggers.md`.

use coursecraft_course::{Choice, CompletionStatus, Question, QuestionKind, Slide};

use crate::{AnswerSnapshot, Player};

/// The result of a quiz, for a host to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultsReport {
    /// The quiz's title, or the course's for the course-wide quiz.
    pub title: String,
    pub points: u32,
    pub max: u32,
    pub percent: u8,
    /// `None` when the quiz has no pass mark.
    pub passed: Option<bool>,
    pub questions: Vec<ReportedQuestion>,
}

/// One question of a [`ResultsReport`], in play order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedQuestion {
    /// What the question asks, or the title of its slide when it says nothing.
    pub prompt: String,
    /// `prompt` is the title of the slide, which is in the player's language.
    pub prompt_is_title: bool,
    pub answered: bool,
    /// `None` for a survey question.
    pub correct: Option<bool>,
    pub points: u32,
    pub max: u32,
    /// The learner's answer in words. `None` when the kind has none (a place on a picture,
    /// dragged objects) or when the course was reopened since, which keeps only the result.
    pub answer: Option<String>,
    /// The right answer in words, for a wrong or missing one that can no longer be changed,
    /// unless the options of the quiz or the slide keep it out of the review.
    pub right_answer: Option<String>,
}

/// Joins the parts of an answer; `None` when there are none.
fn joined(parts: Vec<String>) -> Option<String> {
    let parts: Vec<String> = parts
        .into_iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

impl Player<'_> {
    /// The result of the quiz with id `quiz`, or of the course-wide quiz, as it is now.
    #[must_use]
    pub fn results_report(&self, quiz: Option<&str>) -> ResultsReport {
        let quiz = quiz.and_then(|id| self.course.quizzes.iter().find(|quiz| quiz.id == id));
        let result = self.quiz_result(quiz);
        let settings = self.quiz_settings(quiz);
        let show_right = !settings.is_some_and(|settings| settings.review_hide_correct);
        let scope = self.quiz_scope(quiz);
        let questions = self
            .slides
            .iter()
            .filter(|slide| scope.has(slide))
            .filter_map(|slide| {
                let question = slide.question.as_ref()?;
                let answer = self.st.answers.get(&slide.id);
                let right = answer.is_some_and(|answer| answer.correct);
                let prompt = question
                    .prompt_object
                    .as_deref()
                    .and_then(|id| slide.object(id))
                    .and_then(|(object, _)| coursecraft_course::object_words(&object.kind))
                    .map(|words| self.display_text(&words))
                    .filter(|words| !words.trim().is_empty())
                    .unwrap_or_else(|| self.display_text(&question.prompt));
                let prompt_is_title = prompt.trim().is_empty();
                Some(ReportedQuestion {
                    prompt: if prompt_is_title {
                        self.display_text(&slide.title)
                    } else {
                        prompt
                    },
                    prompt_is_title,
                    answered: answer.is_some(),
                    correct: (!question.is_survey()).then_some(right),
                    points: answer.map_or(0, |answer| answer.points),
                    max: if question.is_survey() {
                        0
                    } else {
                        question.max_points()
                    },
                    answer: self
                        .st
                        .review_answers
                        .get(&slide.id)
                        .and_then(|given| self.answer_words(slide, question, given)),
                    right_answer: (show_right
                        && !right
                        && self.question_locked_on_slide(slide)
                        && self.shown_in_review(slide))
                    .then(|| self.right_answer_words(slide, question))
                    .flatten(),
                })
            })
            .collect();
        ResultsReport {
            title: quiz.map_or_else(|| self.course.title.clone(), |quiz| quiz.title.clone()),
            points: result.raw,
            max: result.max,
            percent: result.percent,
            passed: settings.map(|_| result.status == CompletionStatus::Passed),
            questions,
        }
    }

    fn choice_label(&self, slide: &Slide, choice: &Choice) -> String {
        choice
            .object
            .as_deref()
            .and_then(|id| slide.object(id))
            .and_then(|(object, _)| coursecraft_course::object_words(&object.kind))
            .map(|words| self.display_text(&words))
            .filter(|words| !words.trim().is_empty())
            .unwrap_or_else(|| self.display_text(&choice.text))
    }

    fn choice_words(&self, slide: &Slide, question: &Question, id: &str) -> String {
        question
            .choices
            .iter()
            .find(|choice| choice.id == id)
            .map_or_else(String::new, |choice| self.choice_label(slide, choice))
    }

    /// The items of a sequence in the order the learner gave them.
    fn ranked_words(
        &self,
        slide: &Slide,
        question: &Question,
        given: &AnswerSnapshot,
    ) -> Vec<String> {
        if !question.drop_downs {
            return given
                .sequence
                .iter()
                .map(|id| self.choice_words(slide, question, id))
                .collect();
        }
        question
            .choices
            .iter()
            .filter_map(|place| {
                let (item, _) = given
                    .matches
                    .iter()
                    .find(|(_, chosen)| **chosen == place.id)?;
                Some(self.choice_words(slide, question, item))
            })
            .collect()
    }

    fn answer_words(
        &self,
        slide: &Slide,
        question: &Question,
        given: &AnswerSnapshot,
    ) -> Option<String> {
        match question.kind {
            QuestionKind::MultipleChoice
            | QuestionKind::MultipleResponse
            | QuestionKind::TrueFalse => joined(
                question
                    .choices
                    .iter()
                    .filter(|choice| given.selected.contains(&choice.id))
                    .map(|choice| self.choice_label(slide, choice))
                    .collect(),
            ),
            QuestionKind::FillIn
            | QuestionKind::Numeric
            | QuestionKind::ShortAnswer
            | QuestionKind::Essay => joined(vec![given.text_entry.clone()]),
            QuestionKind::Sequence => joined(self.ranked_words(slide, question, given)),
            QuestionKind::Matching => joined(
                question
                    .pairs
                    .iter()
                    .filter_map(|pair| {
                        let chosen = given.matches.get(&pair.id)?;
                        let right = question.pairs.iter().find(|other| other.id == *chosen)?;
                        Some(self.pair_words(&pair.left, &right.right))
                    })
                    .collect(),
            ),
            QuestionKind::WordBank => {
                let words = question.word_bank_words();
                joined(
                    given
                        .word_bank
                        .iter()
                        .map(|word| {
                            word.and_then(|index| words.get(index).cloned())
                                .unwrap_or_else(|| "\u{2026}".to_owned())
                        })
                        .collect(),
                )
            }
            QuestionKind::Hotspot
            | QuestionKind::DragDrop
            | QuestionKind::Likert
            | QuestionKind::Freeform => None,
        }
    }

    fn right_answer_words(&self, slide: &Slide, question: &Question) -> Option<String> {
        match question.kind {
            QuestionKind::MultipleChoice
            | QuestionKind::MultipleResponse
            | QuestionKind::TrueFalse => joined(
                question
                    .choices
                    .iter()
                    .filter(|choice| choice.correct)
                    .map(|choice| self.choice_label(slide, choice))
                    .collect(),
            ),
            QuestionKind::FillIn => joined(question.accepted.iter().take(1).cloned().collect()),
            QuestionKind::Numeric => {
                let comma =
                    coursecraft_course::language_uses_decimal_comma(self.course.slides_language());
                joined(
                    question
                        .numeric_answers
                        .iter()
                        .take(1)
                        .map(|answer| answer.shown_in(comma))
                        .collect(),
                )
            }
            QuestionKind::Sequence => joined(
                question
                    .choices
                    .iter()
                    .map(|choice| self.choice_label(slide, choice))
                    .collect(),
            ),
            QuestionKind::Matching => joined(
                question
                    .pairs
                    .iter()
                    .map(|pair| self.pair_words(&pair.left, &pair.right))
                    .collect(),
            ),
            QuestionKind::WordBank => joined(question.word_bank_blanks()),
            QuestionKind::Hotspot
            | QuestionKind::DragDrop
            | QuestionKind::Likert
            | QuestionKind::ShortAnswer
            | QuestionKind::Essay
            | QuestionKind::Freeform => None,
        }
    }

    fn pair_words(&self, left: &str, right: &str) -> String {
        format!(
            "{} \u{2013} {}",
            self.display_text(left),
            self.display_text(right)
        )
    }
}
