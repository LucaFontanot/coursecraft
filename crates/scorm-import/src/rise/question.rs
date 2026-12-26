//! Multiple-choice and multiple-response questions become question slides, with the feedback of
//! their answers on the feedback layers. Other kinds keep their prompt and answers as text.

use coursecraft_course::{
    FeedbackKind, ObjectKind, QuestionKind, Slide, feedback_body_object_id, scaffold,
};
use serde_json::Value;

use super::lesson::{Lesson, as_text, line_of};
use super::{list_of, text_of};
use crate::qti;

/// Most answers read of one question.
const MAX_ANSWERS: usize = 100;
/// Longest prompt used whole as a slide's name, in characters.
const MAX_NAME: usize = 80;

/// One answer: its text, whether it is right, and what the learner reads after picking it.
struct Answer {
    text: String,
    correct: bool,
    feedback: String,
}

impl Lesson<'_, '_> {
    /// Ask the question `item`. `practice`: it is a check inside a lesson, which is not scored.
    pub(super) fn question(&mut self, item: &Value, practice: bool) {
        let kind = text_of(item, "type");
        let prompt = line_of(item, "title");
        let answers: Vec<Answer> = list_of(item, "answers")
            .iter()
            .take(MAX_ANSWERS)
            .map(|a| Answer {
                text: line_of(a, "title"),
                correct: a.get("correct").and_then(Value::as_bool) == Some(true),
                feedback: line_of(a, "feedback"),
            })
            .collect();
        if let Some(media) = item.get("media") {
            let media = self.media(media);
            if !media.is_empty() {
                self.content(Vec::new(), media);
            }
        }
        let choices: Vec<(String, bool)> = answers
            .iter()
            .map(|a| (a.text.clone(), a.correct))
            .collect();
        let asked = match kind {
            "MULTIPLE_CHOICE" => qti::choice_item(&prompt, &choices, true),
            "MULTIPLE_RESPONSE" => qti::choice_item(&prompt, &choices, false),
            _ => None,
        };
        let size = self.cx.size;
        let made = asked.and_then(|q| {
            qti::question_slide_with(
                &q,
                &crate::html::shorten(&prompt, MAX_NAME),
                size,
                self.theme,
            )
            .ok()
        });
        let Some(mut slide) = made else {
            let texts: Vec<String> = answers.into_iter().map(|a| a.text).collect();
            let text = as_text(&prompt, &texts);
            let kept = !text.is_empty();
            self.content(text, Vec::new());
            self.no_match(&format!("question {kind}"), kept);
            return;
        };
        if let Some(name) = self.take_heading() {
            slide.title = name;
        }
        if self.full() {
            return;
        }
        self.feedback(&mut slide, &answers);
        if let Some(q) = slide.question.as_mut() {
            q.practice = practice;
        }
        if let Ok(slide) = serde_json::to_value(&slide) {
            self.slides.push(slide);
            self.cx.has_questions |= !practice;
        }
    }

    /// Put the answers' feedback on the slide's feedback layers. A pick-one question whose wrong
    /// answers say different things gets a layer for each of them.
    fn feedback(&self, slide: &mut Slide, answers: &[Answer]) {
        let texts = |correct: bool| {
            let mut out: Vec<&str> = Vec::new();
            for a in answers.iter().filter(|a| a.correct == correct) {
                if !a.feedback.is_empty() && !out.contains(&a.feedback.as_str()) {
                    out.push(&a.feedback);
                }
            }
            out
        };
        let Some(q) = slide.question.as_ref() else {
            return;
        };
        let pick_one = q.kind != QuestionKind::MultipleResponse;
        let true_false = q.kind == QuestionKind::TrueFalse;
        let (right_layer, wrong_layer) = (q.correct_layer.clone(), q.incorrect_layer.clone());
        let (right, wrong) = (texts(true), texts(false));
        if !right.is_empty() {
            set_feedback(slide, right_layer.as_deref(), &right.join("\n"));
        }
        let wrong_answers = answers.iter().filter(|a| !a.correct);
        let same_for_all =
            wrong.len() == 1 && wrong_answers.clone().all(|a| !a.feedback.is_empty());
        if wrong.is_empty() {
            return;
        }
        if same_for_all || !pick_one {
            set_feedback(slide, wrong_layer.as_deref(), &wrong.join("\n"));
            return;
        }
        for (i, answer) in answers.iter().enumerate() {
            if answer.correct || answer.feedback.is_empty() {
                continue;
            }
            // The ids `qti::question_slide_with` gives.
            let id = if true_false {
                answer.text.to_ascii_lowercase()
            } else {
                format!("c{}", i + 1)
            };
            let layer = scaffold::make_feedback_card_layer(
                slide,
                self.theme,
                self.cx.size,
                FeedbackKind::Incorrect,
            );
            if let Some(l) = slide.layers.iter_mut().find(|l| l.id == layer) {
                l.name = format!("Incorrect: answer {}", i + 1);
            }
            set_feedback(slide, Some(&layer), &answer.feedback);
            if let Some(choice) = slide
                .question
                .as_mut()
                .and_then(|q| q.choices.iter_mut().find(|c| c.id == id))
            {
                choice.feedback_layer = Some(layer);
            }
        }
    }
}

/// Make `message` the text of the feedback layer `layer`.
fn set_feedback(slide: &mut Slide, layer: Option<&str>, message: &str) {
    let Some(layer) = slide
        .layers
        .iter_mut()
        .find(|l| Some(l.id.as_str()) == layer)
    else {
        return;
    };
    let Some(body) = feedback_body_object_id(layer).map(str::to_owned) else {
        return;
    };
    if let Some(object) = layer.objects.iter_mut().find(|o| o.id == body)
        && let ObjectKind::Text { text, .. } = &mut object.kind
    {
        *text = message.to_owned();
    }
}
