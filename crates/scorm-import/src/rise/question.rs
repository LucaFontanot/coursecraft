//! Multiple-choice and multiple-response questions become question slides, with the feedback of
//! their answers on the feedback layers. Other kinds, and questions with more answers than the slide
//! holds, become text; which answers are right, and the feedback, go in a comment for the author.

use coursecraft_course::question_layout::question_layout;
use coursecraft_course::{
    FeedbackKind, ListKind, ObjectKind, QuestionKind, Rect, Size, Slide, feedback_body_object_id,
    scaffold,
};
use coursecraft_media::text_metrics::{
    MeasuredRun, bundled_fonts_can_draw, measure_wrapped_text_height,
};
use serde_json::Value;

use super::layout::{Para, paras};
use super::lesson::{Lesson, line_of};
use super::{list_of, plain, text_of};
use crate::html::{Piece, Run, shorten};
use crate::qti;

/// Longest text put on one feedback layer, in characters.
const MAX_FEEDBACK: usize = 2_000;
/// Longest comment written, in bytes, under what the course takes (32 KiB).
const MAX_COMMENT: usize = 30_000;
/// Most comments written for one question.
const MAX_QUESTION_COMMENTS: usize = 10;
/// Text size of an answer row without a style of its own, as the player draws it.
const ROW_TEXT: f32 = 22.0;
/// Where the text of an answer row starts, from the row's left edge.
const ROW_TEXT_X: f32 = 44.0;
/// Part of a row's text width counted on, because the font drawn can be wider than the measured one.
const ROW_TEXT_SHARE: f32 = 0.92;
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
    /// `false` when nothing of it was kept.
    pub(super) fn question(&mut self, item: &Value, practice: bool) -> bool {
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
                text: answer_text(a),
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
        let misfit = if answers.len() > qti::MAX_CHOICES {
            Some(TOO_MANY)
        } else {
            made.as_ref().and_then(|s| misfit(s, size))
        };
        let Some(mut slide) = made.filter(|_| misfit.is_none()) else {
            let choice = matches!(kind, "MULTIPLE_CHOICE" | "MULTIPLE_RESPONSE");
            let why = if !choice {
                "this kind cannot be imported as a question, and what it holds besides its prompt and answers was left out"
                    .to_owned()
            } else if !whole {
                "the import reached its limit inside it".to_owned()
            } else if let Some(misfit) = misfit {
                misfit.to_owned()
            } else {
                format!(
                    "a question needs a prompt, two answers with text and a right one, none over {} characters",
                    qti::MAX_TEXT
                )
            };
            // The question gets slides of its own, so that the comment is on its first one.
            self.write_out();
            if self.full() {
                return false;
            }
            // Answers shown without a wrong one among them are the solution. When none is marked
            // right, any of them may be.
            let options = answers.iter().any(|a| a.correct)
                && answers.iter().any(|a| !a.correct && !a.text.is_empty());
            let shown = answers.iter().filter(|_| options).map(|a| a.text.as_str());
            let text = as_text(&prompt, shown);
            let kept = !text.is_empty();
            if kept {
                let slide = self.next_slide();
                let mut comments = for_the_author(&why, &answers);
                if comments.len() > MAX_QUESTION_COMMENTS {
                    comments.truncate(MAX_QUESTION_COMMENTS);
                    self.solutions_cut += 1;
                }
                self.comments
                    .extend(comments.into_iter().map(|text| (slide, text)));
            }
            self.not_asked(kind, why, kept);
            self.content(text, Vec::new());
            self.write_out();
            return kept;
        };
        if let Some(name) = self.take_heading() {
            slide.title = name;
        }
        if self.full() {
            return false;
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
                true
            }
            Err(e) => {
                self.lose(format!("A question was left out: {e}."));
                false
            }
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
/// its feedback and whether it is right, the right ones first. Cut into comments of at most [`MAX_COMMENT`] bytes.
fn for_the_author(why: &str, answers: &[Answer]) -> Vec<String> {
    let mut text = format!(
        "This question was kept as text, because {why}. Its answers, which are right, and their feedback:"
    );
    if !answers.iter().any(|a| a.correct) {
        text.push_str("\n(The package marks none as right.)");
    }
    let numbered = || answers.iter().enumerate();
    let right_first = numbered()
        .filter(|(_, a)| a.correct)
        .chain(numbered().filter(|(_, a)| !a.correct));
    for (i, a) in right_first {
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

const TOO_MANY: &str = "it has more answers than fit on a slide";
const TOO_LONG: &str = "an answer is too long for its row on the slide";

/// Why the answers of the question on `slide` cannot be asked there: a row leaves the place the
/// question layout gives the rows, which already makes them lower when there are many, or a text
/// is taller than its row.
fn misfit(slide: &Slide, size: Size) -> Option<&'static str> {
    let question = slide.question.as_ref()?;
    let Some(layout) = question_layout(slide, size.w as f32, size.h as f32, &[]) else {
        return Some(TOO_MANY);
    };
    if layout
        .choices
        .iter()
        .any(|row| row.rect.y + row.rect.h > layout.grid.bottom + 0.5)
    {
        return Some(TOO_MANY);
    }
    let holds = |id: &str, row: &Rect| {
        question
            .choices
            .iter()
            .find(|c| c.id == id)
            .is_none_or(|c| row_holds(&c.text, row))
    };
    (!layout.choices.iter().all(|row| holds(&row.id, &row.rect))).then_some(TOO_LONG)
}

/// Whether `text`, wrapped as the player does, is no taller than the answer row `row`. The
/// estimate is on the tall side.
fn row_holds(text: &str, row: &Rect) -> bool {
    let mut known = true;
    let text: String = text
        .chars()
        .map(|c| {
            if c.is_ascii() || bundled_fonts_can_draw(c) {
                c
            } else {
                // Drawn by a font that is not measured here: count a wide letter.
                known = false;
                'W'
            }
        })
        .collect();
    let run = MeasuredRun {
        text: &text,
        size: ROW_TEXT,
        ..MeasuredRun::default()
    };
    let width = (row.w - ROW_TEXT_X).max(1.0) * ROW_TEXT_SHARE;
    let height = measure_wrapped_text_height(&[run], &[], ROW_TEXT, width);
    // Other fonts can have taller lines.
    let height = if known { height } else { height * 1.25 };
    height <= row.h + 0.5
}

/// The text of an answer: a record with a title, or with another text field, or the text alone.
fn answer_text(answer: &Value) -> String {
    if let Some(text) = answer.as_str() {
        return plain(text);
    }
    ["title", "heading", "paragraph", "description", "caption"]
        .into_iter()
        .map(|key| line_of(answer, key))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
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
