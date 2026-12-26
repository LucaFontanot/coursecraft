//! The optional parts of a review page: triggers in words, the question's
//! answers with its feedback, alternative texts and what the slide's clips say.

use coursecraft_course::{
    ClipMap, Course, Layer, Object, ObjectKind, Question, QuestionKind, Slide, condition_sentence,
    retime_webvtt, sentence_spans, transcript_sidecar_src, trigger_sentence,
};
use coursecraft_render::{MediaFetch, MediaSource};

use crate::pages::ReviewOptions;

/// A titled block of lines under a review page's picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSection {
    /// `"Triggers"`, `"Answers"`, `"Alternative text"` or `"Narration"`.
    pub title: String,
    /// One line per entry.
    pub lines: Vec<String>,
}

/// The base slide or one layer, with the name lines are prefixed with.
struct Scope<'a> {
    layer: Option<&'a str>,
    objects: &'a [Object],
    triggers: &'a [coursecraft_course::Trigger],
}

impl Scope<'_> {
    fn line(&self, text: String) -> String {
        match self.layer {
            Some(name) => format!("Layer {name}: {text}"),
            None => text,
        }
    }
}

fn layer_scope(layer: &Layer, named: bool) -> Scope<'_> {
    Scope {
        layer: named.then_some(layer.name.as_str()),
        objects: &layer.objects,
        triggers: &layer.triggers,
    }
}

/// What a page covers. A layer page is its layer. A slide page is the base and,
/// when layers get no pages of their own, every layer too, so nothing is lost.
fn scopes<'a>(slide: &'a Slide, layer: Option<&str>, layer_pages: bool) -> Vec<Scope<'a>> {
    if let Some(id) = layer {
        return slide
            .layer(id)
            .map(|layer| layer_scope(layer, false))
            .into_iter()
            .collect();
    }
    let mut out = vec![Scope {
        layer: None,
        objects: &slide.objects,
        triggers: &slide.triggers,
    }];
    if !layer_pages {
        out.extend(slide.layers.iter().map(|layer| layer_scope(layer, true)));
    }
    out
}

/// The sections `options` asks for on the page of `slide` (or of its `layer`).
/// Empty sections are left out.
pub(crate) fn review_sections(
    course: &Course,
    media: &dyn MediaSource,
    slide: &Slide,
    layer: Option<&str>,
    options: &ReviewOptions,
) -> Vec<ReviewSection> {
    let scopes = scopes(slide, layer, options.include_layers);
    let mut out = Vec::new();
    let mut add = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push(ReviewSection {
                title: title.to_owned(),
                lines,
            });
        }
    };
    if options.include_triggers {
        let lines = scopes
            .iter()
            .flat_map(|scope| {
                scope
                    .triggers
                    .iter()
                    .map(|t| scope.line(trigger_sentence(course, slide, t)))
            })
            .collect();
        add("Triggers", lines);
    }
    if options.include_answers
        && layer.is_none()
        && let Some(question) = &slide.question
    {
        add("Answers", answer_lines(slide, question));
    }
    if options.include_alt_text {
        let mut lines: Vec<String> = scopes
            .iter()
            .flat_map(|scope| {
                scope
                    .objects
                    .iter()
                    .filter_map(|object| alt_line(object).map(|line| scope.line(line)))
            })
            .collect();
        if layer.is_none()
            && let Some(question) = &slide.question
        {
            lines.extend(question.choices.iter().filter_map(|choice| {
                let picture = choice.picture.as_ref()?;
                let alt = non_blank(&picture.alt).unwrap_or("(missing)");
                Some(format!("Picture of answer \"{}\": {alt}", choice.text))
            }));
        }
        add("Alternative text", lines);
    }
    if options.include_narration {
        let lines = scopes
            .iter()
            .flat_map(|scope| {
                scope
                    .objects
                    .iter()
                    .filter_map(|object| narration_line(object, media).map(|l| scope.line(l)))
            })
            .collect();
        add("Narration", lines);
    }
    out
}

fn non_blank(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty()).then_some(text)
}

fn name_of(object: &Object) -> &str {
    non_blank(&object.name).unwrap_or(&object.id)
}

/// The object's text alternative. A picture without one says so; anything else
/// without one has no line, and decorative objects never do.
fn alt_line(object: &Object) -> Option<String> {
    if object.decorative {
        return None;
    }
    let description = object.description.as_deref().and_then(non_blank);
    let alt = match &object.kind {
        ObjectKind::Image { alt, .. } => description
            .or_else(|| non_blank(alt))
            .unwrap_or("(missing)"),
        _ => description?,
    };
    Some(format!("{}: {alt}", name_of(object)))
}

/// The words of an audio or video clip as the learner hears them: its captions,
/// else its transcript, with removed parts left out.
fn narration_line(object: &Object, media: &dyn MediaSource) -> Option<String> {
    let (src, captions, trim, cuts) = match &object.kind {
        ObjectKind::Audio {
            src,
            captions,
            trim,
            cuts,
            ..
        }
        | ObjectKind::Video {
            src,
            captions,
            trim,
            cuts,
            ..
        } => (src, captions, *trim, cuts),
        _ => return None,
    };
    let map = ClipMap::new(trim, cuts, None);
    let ready = |path: &str| match media.get(path) {
        MediaFetch::Ready(bytes) => Some(bytes),
        _ => None,
    };
    let from_captions = captions.as_deref().and_then(ready).and_then(|bytes| {
        let cues = coursecraft_media::parse_webvtt(&retime_webvtt(&bytes, &map)).ok()?;
        Some(
            cues.iter()
                .map(|cue| cue.text.replace('\n', " "))
                .collect::<Vec<_>>()
                .join(" "),
        )
    });
    let words = from_captions.filter(|w| !w.trim().is_empty()).or_else(|| {
        let bytes = ready(&transcript_sidecar_src(src)?)?;
        let transcript = coursecraft_course::parse_transcript(&bytes).ok()?;
        let kept: Vec<_> = transcript
            .words
            .into_iter()
            .filter(|w| map.file_to_clip_ms(w.start_ms).is_some())
            .collect();
        Some(
            sentence_spans(&kept)
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
                .join(" "),
        )
    })?;
    non_blank(&words).map(|words| format!("{}: {words}", name_of(object)))
}

fn answer_lines(slide: &Slide, question: &Question) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(prompt) = non_blank(&question.prompt) {
        out.push(format!("Question: {prompt}"));
    }
    let object = |id: &str| {
        slide
            .object(id)
            .map_or_else(|| id.to_owned(), |(o, _)| name_of(o).to_owned())
    };
    let mark = |correct: bool| if correct { "[correct]" } else { "[  ]" };
    match question.kind {
        QuestionKind::MultipleChoice | QuestionKind::MultipleResponse | QuestionKind::TrueFalse => {
            out.extend(
                question
                    .choices
                    .iter()
                    .map(|c| format!("{} {}", mark(c.correct), c.text)),
            );
        }
        QuestionKind::Sequence => {
            out.push("Correct order:".to_owned());
            out.extend(
                question
                    .choices
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{}. {}", i.saturating_add(1), c.text)),
            );
        }
        QuestionKind::Likert => {
            out.extend(question.choices.iter().map(|c| format!("- {}", c.text)));
        }
        QuestionKind::FillIn => {
            out.push(format!("Accepted: {}", question.accepted.join("; ")));
        }
        QuestionKind::Numeric => {
            out.extend(question.numeric_answers.iter().map(numeric_words));
        }
        QuestionKind::WordBank => {
            out.push(format!(
                "Blanks (in braces): {}",
                question.word_bank_text.trim()
            ));
            if !question.word_bank_distractors.is_empty() {
                out.push(format!(
                    "Extra words: {}",
                    question.word_bank_distractors.join("; ")
                ));
            }
        }
        QuestionKind::Matching => {
            out.extend(
                question
                    .pairs
                    .iter()
                    .map(|p| format!("{} -> {}", p.left, p.right)),
            );
        }
        QuestionKind::Hotspot => {
            out.extend(question.regions.iter().map(|region| {
                let name = non_blank(&region.label).unwrap_or(&region.id);
                format!("{} {name}", mark(region.correct))
            }));
        }
        QuestionKind::DragDrop => {
            out.extend(question.drag_items.iter().map(|drag| {
                let target = drag
                    .target
                    .as_deref()
                    .map_or_else(|| "no target".to_owned(), object);
                format!("{} -> {target}", object(&drag.item))
            }));
        }
        QuestionKind::Freeform => {
            if let Some(condition) = &question.correct_when {
                out.push(format!(
                    "Correct when: {}",
                    condition_sentence(slide, condition)
                ));
            }
        }
        QuestionKind::ShortAnswer | QuestionKind::Essay => out.push("Not graded.".to_owned()),
    }
    feedback_lines(slide, question, &mut out);
    out
}

fn numeric_words(answer: &coursecraft_course::NumericAnswer) -> String {
    use coursecraft_course::NumericCondition as C;
    let value = answer.value;
    match answer.condition {
        C::EqualTo => format!("Accepted: equal to {value}"),
        C::Between => format!(
            "Accepted: between {value} and {}",
            answer.upper.unwrap_or(value)
        ),
        C::GreaterThan => format!("Accepted: greater than {value}"),
        C::GreaterThanOrEqual => format!("Accepted: at least {value}"),
        C::LessThan => format!("Accepted: less than {value}"),
        C::LessThanOrEqual => format!("Accepted: at most {value}"),
        C::NotEqualTo => format!("Accepted: anything but {value}"),
    }
}

/// The words on each feedback layer the question shows. Buttons are left out.
fn feedback_lines(slide: &Slide, question: &Question, out: &mut Vec<String>) {
    let mut add = |label: String, id: &str| {
        let Some(layer) = slide.layer(id) else {
            return;
        };
        let words: Vec<String> = layer
            .objects
            .iter()
            .filter(|o| !matches!(o.kind, ObjectKind::Button { .. }))
            .flat_map(crate::pages::object_texts)
            .collect();
        if !words.is_empty() {
            out.push(format!("{label}: {}", words.join(" / ")));
        }
    };
    let named = [
        ("Correct feedback", &question.correct_layer),
        ("Incorrect feedback", &question.incorrect_layer),
        ("Try again feedback", &question.try_again_layer),
    ];
    for (label, id) in named {
        if let Some(id) = id {
            add(label.to_owned(), id);
        }
    }
    for choice in &question.choices {
        if let Some(id) = &choice.feedback_layer {
            add(format!("Feedback for \"{}\"", choice.text), id);
        }
    }
    for feedback in &question.object_feedback {
        let name = slide
            .object(&feedback.object)
            .map_or(feedback.object.as_str(), |(o, _)| name_of(o));
        add(format!("Feedback for \"{name}\""), &feedback.layer);
    }
}
