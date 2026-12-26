//! Multiple-choice and multiple-response questions become question slides, with the feedback of
//! their answers on the feedback layers. Other kinds, and questions with more answers than the slide
//! holds, become text; which answers are right, and the feedback, go in a comment for the author.

use coursecraft_course::question_layout::question_layout;
use coursecraft_course::{
    FeedbackKind, ListKind, ObjectKind, QuestionKind, Size, Slide, feedback_body_object_id,
    scaffold,
};
use serde_json::Value;

use super::layout::{Para, paras};
use super::lesson::{Lesson, line_of};
use super::{list_of, text_of};
use crate::html::{Piece, Run, shorten};
use crate::qti;

/// Longest text put on one feedback layer, in characters.
const MAX_FEEDBACK: usize = 2_000;
/// Longest comment written, in bytes, under what the course takes (32 KiB).
const MAX_COMMENT: usize = 30_000;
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
        let mut answers: Vec<Answer> = Vec::new();
        let mut whole = true;
        for a in list_of(item, "answers") {
            if !self.spend() {
                whole = false;
                break;
            }
            answers.push(Answer {
                text: line_of(a, "title"),
                correct: a.get("correct").and_then(Value::as_bool) == Some(true),
                feedback: line_of(a, "feedback"),
            });
        }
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
            "MULTIPLE_CHOICE" if whole => qti::choice_item(&prompt, &choices, true),
            "MULTIPLE_RESPONSE" if whole => qti::choice_item(&prompt, &choices, false),
            _ => None,
        };
        let size = self.cx.size;
        let made = asked.and_then(|q| {
            qti::question_slide_with(&q, &shorten(&prompt, MAX_NAME), size, self.theme).ok()
        });
        let crowded =
            answers.len() > qti::MAX_CHOICES || made.as_ref().is_some_and(|s| !rows_fit(s, size));
        let Some(mut slide) = made.filter(|_| !crowded) else {
            let choice = matches!(kind, "MULTIPLE_CHOICE" | "MULTIPLE_RESPONSE");
            let why = if !choice {
                "this kind cannot be imported as a question, and what it holds besides its prompt and answers was left out"
                    .to_owned()
            } else if !whole {
                "the import reached its limit inside it".to_owned()
            } else if crowded {
                "it has more answers than fit on a slide".to_owned()
            } else {
                format!(
                    "a question needs a prompt, two answers with text and a right one, none over {} characters",
                    qti::MAX_TEXT
                )
            };
            // The question gets slides of its own, so that the comment is on its first one.
            self.write_out();
            if self.full() {
                return;
            }
            // The answers of a question to fill in are the solution itself, so the learner sees
            // answers only where there are wrong ones among them to choose from.
            let options =
                choice || (answers.iter().any(|a| a.correct) && answers.iter().any(|a| !a.correct));
            let shown = answers.iter().filter(|_| options).map(|a| a.text.as_str());
            let text = as_text(&prompt, shown);
            let kept = !text.is_empty();
            if kept {
                let slide = self.next_slide();
                let comments = for_the_author(&why, &answers);
                self.comments
                    .extend(comments.into_iter().map(|text| (slide, text)));
            }
            self.not_asked(kind, why, kept);
            self.content(text, Vec::new());
            self.write_out();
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
        match serde_json::to_value(&slide) {
            Ok(slide) => {
                self.slides.push(slide);
                self.cx.has_questions |= !practice;
                if practice {
                    self.practice += 1;
                } else {
                    self.scored += 1;
                }
            }
            Err(e) => self.lose(format!("A question was left out: {e}.")),
        }
    }

    /// Put the answers' feedback on the slide's feedback layers. A pick-one question whose wrong
    /// answers say different things gets a layer for each of them.
    fn feedback(&mut self, slide: &mut Slide, answers: &[Answer]) {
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
            let text = self.cut_feedback(right.join("\n"));
            set_feedback(slide, right_layer.as_deref(), text);
        }
        let wrong_answers = answers.iter().filter(|a| !a.correct);
        let same_for_all =
            wrong.len() == 1 && wrong_answers.clone().all(|a| !a.feedback.is_empty());
        if wrong.is_empty() {
            return;
        }
        if same_for_all || !pick_one {
            let text = self.cut_feedback(wrong.join("\n"));
            set_feedback(slide, wrong_layer.as_deref(), text);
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
            let text = self.cut_feedback(answer.feedback.clone());
            set_feedback(slide, Some(&layer), text);
            if let Some(choice) = slide
                .question
                .as_mut()
                .and_then(|q| q.choices.iter_mut().find(|c| c.id == id))
            {
                choice.feedback_layer = Some(layer);
            }
        }
    }

    /// `text` cut to what one feedback layer takes; a cut is counted for the report.
    fn cut_feedback(&mut self, text: String) -> String {
        let Some((at, _)) = text.char_indices().nth(MAX_FEEDBACK) else {
            return text;
        };
        self.feedback_cut += 1;
        format!("{}…", text.get(..at).unwrap_or("").trim_end())
    }
}

/// The question as the learner reads it: the prompt, then `answers` as a bulleted list, without a
/// word on which are right.
fn as_text<'t>(prompt: &str, answers: impl Iterator<Item = &'t str>) -> Vec<Para> {
    let runs = |text: &str| {
        vec![Run {
            text: text.to_owned(),
            ..Run::default()
        }]
    };
    let mut pieces = Vec::new();
    if !prompt.is_empty() {
        pieces.push(Piece::Heading {
            level: 3,
            runs: runs(prompt),
        });
    }
    for answer in answers.filter(|a| !a.is_empty()) {
        pieces.push(Piece::Paragraph {
            runs: runs(answer),
            list: Some(ListKind::Bullet),
        });
    }
    paras(pieces)
}

/// What only the author reads about a question kept as text: `why` it was, and every answer with
/// its feedback and whether it is right. Cut into comments of at most [`MAX_COMMENT`] bytes.
fn for_the_author(why: &str, answers: &[Answer]) -> Vec<String> {
    let mut text = format!(
        "This question was kept as text, because {why}. Its answers, which are right, and their feedback:"
    );
    for (i, a) in answers.iter().enumerate() {
        text.push_str(&format!("\n{}. {}", i + 1, a.text));
        if a.correct {
            text.push_str(" (right)");
        }
        if !a.feedback.is_empty() {
            text.push_str(&format!("\nFeedback: {}", a.feedback));
        }
    }
    // A comment takes no control characters but line ends.
    text.retain(|c| c == '\n' || !c.is_control());
    let mut parts = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut cut = rest.len().min(MAX_COMMENT);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        if cut < rest.len()
            && let Some(line) = rest
                .get(..cut)
                .and_then(|t| t.rfind('\n'))
                .filter(|&at| at > 0)
        {
            cut = line;
        }
        let (part, after) = rest.split_at(cut);
        if !part.trim().is_empty() {
            parts.push(part.trim().to_owned());
        }
        rest = after;
    }
    parts
}

/// Whether every answer row of the question on `slide` stays inside the place the question layout
/// gives the rows, which already makes them lower when there are many.
fn rows_fit(slide: &Slide, size: Size) -> bool {
    question_layout(slide, size.w as f32, size.h as f32, &[]).is_some_and(|layout| {
        layout
            .choices
            .iter()
            .all(|row| row.rect.y + row.rect.h <= layout.grid.bottom + 0.5)
    })
}

/// Make `message` the text of the feedback layer `layer`.
fn set_feedback(slide: &mut Slide, layer: Option<&str>, message: String) {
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
        *text = message;
    }
}
