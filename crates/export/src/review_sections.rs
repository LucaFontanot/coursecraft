//! The optional parts of a review page: triggers in words, the question's
//! answers with its feedback, alternative texts and what the slide's clips say.

use std::collections::HashMap;

use coursecraft_course::{
    Choice, ClipMap, Course, Layer, Object, ObjectKind, Question, QuestionKind, Slide, Trigger,
    condition_sentence, navigation_sentences, retime_webvtt, sentence_spans,
    transcript_sidecar_src, trigger_sentence,
};
use coursecraft_render::{MediaFetch, MediaSource};

use crate::pages::ReviewOptions;

/// A titled block of lines under a review page's picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSection {
    /// `"Triggers"`, `"Answers"`, `"Alternative text"` or `"Narration"`; on the first page
    /// also `"Player menu"` and `"Player buttons"`.
    pub title: String,
    /// One line per entry.
    pub lines: Vec<String>,
}

/// Ends the last section of a page whose text did not all fit.
pub(crate) const LEFT_OUT: &str = "(More text was left out.)";

/// Longest object name repeated on a drag and drop line.
const MAX_NAME_CHARS: usize = 200;

/// Most different clips read for one page, so a slide that cuts one long
/// caption file a thousand ways does not parse it a thousand times.
const MAX_CLIPS_PER_PAGE: usize = 64;

/// The lines being built, against what is left of the page's text budget.
/// Nothing longer than what is left is ever put together.
struct Sink {
    lines: Vec<String>,
    left: usize,
    cut: bool,
}

impl Sink {
    /// Whether another line may be built. A `false` marks text as left out.
    fn room(&mut self) -> bool {
        self.cut |= self.left == 0;
        self.left > 0
    }

    /// One line made of `parts`, each cut to what is left before it is added.
    fn add(&mut self, parts: &[&str]) {
        if !self.room() {
            return;
        }
        let mut line = String::new();
        for part in parts {
            let (kept, used) = clip(part, self.left);
            self.cut |= kept.len() < part.len();
            self.left = self.left.saturating_sub(used);
            line.push_str(kept);
        }
        self.lines.push(line);
    }
}

/// The first `max` characters of `text`, and how many they are.
fn clip(text: &str, max: usize) -> (&str, usize) {
    let mut count = 0;
    for (at, _) in text.char_indices() {
        if count == max {
            return (&text[..at], count);
        }
        count += 1;
    }
    (text, count)
}

/// `items` joined by `separator`, no longer than `max` characters. Items past
/// that are not taken from the iterator.
fn join_clipped<T: AsRef<str>>(
    items: impl Iterator<Item = T>,
    separator: &str,
    max: usize,
) -> String {
    let mut out = String::new();
    let mut left = max;
    for item in items {
        let separator = if out.is_empty() { "" } else { separator };
        for part in [separator, item.as_ref()] {
            let (kept, used) = clip(part, left);
            out.push_str(kept);
            left = left.saturating_sub(used);
        }
        if left == 0 {
            break;
        }
    }
    out
}

/// Ends a line that comes from the slide master, not from the slide itself.
const FROM_MASTER: &str = " (from the slide master)";

/// The base slide, one layer, or what a slide master adds.
struct Scope<'a> {
    layer: Option<&'a str>,
    master: bool,
    /// The slide the ids in `triggers` are looked up on.
    owner: &'a Slide,
    objects: Vec<&'a Object>,
    triggers: Vec<&'a Trigger>,
}

impl Scope<'_> {
    fn add(&self, sink: &mut Sink, parts: &[&str]) {
        let mut all = match self.layer {
            Some(name) => vec!["Layer ", name, ": "],
            None => Vec::new(),
        };
        all.extend_from_slice(parts);
        if self.master {
            all.push(FROM_MASTER);
        }
        sink.add(&all);
    }
}

fn layer_scope<'a>(slide: &'a Slide, layer: &'a Layer, named: bool) -> Scope<'a> {
    Scope {
        layer: named.then_some(layer.name.as_str()),
        master: false,
        owner: slide,
        objects: layer.objects.iter().collect(),
        triggers: layer.triggers.iter().collect(),
    }
}

/// What each master of `slide` puts on it, as the player does: the triggers it
/// keeps here and, unless the master's graphics are hidden, its objects.
/// Placeholders never show or play.
fn master_scopes<'a>(course: &'a Course, slide: &Slide) -> impl Iterator<Item = Scope<'a>> {
    let id = slide.id.clone();
    course
        .master_layers(slide)
        .into_iter()
        .map(move |(master, hidden)| Scope {
            layer: None,
            master: true,
            owner: master,
            objects: master
                .objects
                .iter()
                .filter(|o| !hidden && !o.is_placeholder())
                .collect(),
            triggers: master
                .master_triggers_kept(&id, hidden)
                .into_iter()
                .filter_map(|i| master.triggers.get(i))
                .filter(|t| !master.master_trigger_names_placeholder(t))
                .collect(),
        })
}

/// What a page covers. A layer page is its layer. A slide page is what its
/// masters add, the base and, when layers get no pages of their own, every
/// layer too, so nothing is lost.
fn scopes<'a>(
    course: &'a Course,
    slide: &'a Slide,
    layer: Option<&str>,
    layer_pages: bool,
) -> Vec<Scope<'a>> {
    if let Some(id) = layer {
        return slide
            .layer(id)
            .map(|layer| layer_scope(slide, layer, false))
            .into_iter()
            .collect();
    }
    let mut out: Vec<Scope<'a>> = master_scopes(course, slide).collect();
    out.push(Scope {
        layer: None,
        master: false,
        owner: slide,
        objects: slide.objects.iter().collect(),
        triggers: slide.triggers.iter().collect(),
    });
    if !layer_pages {
        out.extend(
            slide
                .layers
                .iter()
                .map(|layer| layer_scope(slide, layer, true)),
        );
    }
    out
}

/// The sections `options` asks for on the page of `slide` (or of its `layer`),
/// at most `budget` characters of lines. Empty sections are left out.
pub(crate) fn review_sections(
    course: &Course,
    media: &dyn MediaSource,
    slide: &Slide,
    layer: Option<&str>,
    options: &ReviewOptions,
    budget: usize,
) -> Vec<ReviewSection> {
    let scopes = scopes(course, slide, layer, options.include_layers);
    let mut sink = Sink {
        lines: Vec::new(),
        left: budget,
        cut: false,
    };
    let mut out: Vec<ReviewSection> = Vec::new();
    let mut close = |title: &str, sink: &mut Sink| {
        if !sink.lines.is_empty() {
            out.push(ReviewSection {
                title: title.to_owned(),
                lines: std::mem::take(&mut sink.lines),
            });
        }
    };
    if options.include_triggers {
        for scope in &scopes {
            for trigger in &scope.triggers {
                if !sink.room() {
                    break;
                }
                scope.add(
                    &mut sink,
                    &[&trigger_sentence(course, scope.owner, trigger)],
                );
            }
        }
        if layer.is_none() {
            for line in navigation_sentences(slide) {
                sink.add(&[&line]);
            }
        }
        close("Triggers", &mut sink);
    }
    if options.include_answers
        && layer.is_none()
        && let Some(question) = &slide.question
    {
        answer_lines(slide, question, course.slides_language(), &mut sink);
        close("Answers", &mut sink);
    }
    if options.include_alt_text {
        for scope in &scopes {
            for object in &scope.objects {
                if let Some(alt) = alt_text(object) {
                    scope.add(&mut sink, &[name_of(object), ": ", alt]);
                }
            }
        }
        if layer.is_none()
            && let Some(question) = &slide.question
        {
            let marks = coursecraft_course::ChartNumberMarks::of(course.slides_language());
            for choice in &question.choices {
                if let Some(picture) = &choice.picture {
                    let alt = non_blank(&picture.alt).unwrap_or("(missing)");
                    let label = choice_words(slide, choice, marks);
                    sink.add(&["Picture of answer \"", &label, "\": ", alt]);
                }
            }
        }
        close("Alternative text", &mut sink);
    }
    if options.include_narration {
        // The same clip on many objects is read once.
        let mut clips: HashMap<String, Option<String>> = HashMap::new();
        for scope in &scopes {
            for object in &scope.objects {
                let Some(key) = clip_key(object) else {
                    continue;
                };
                if !sink.room() {
                    break;
                }
                if clips.len() >= MAX_CLIPS_PER_PAGE && !clips.contains_key(&key) {
                    sink.cut = true;
                    continue;
                }
                let left = sink.left;
                let words = clips
                    .entry(key)
                    .or_insert_with(|| narration(object, media, left));
                if let Some(words) = words {
                    scope.add(&mut sink, &[name_of(object), ": ", words]);
                }
            }
        }
        close("Narration", &mut sink);
    }
    if sink.cut
        && let Some(last) = out.last_mut()
    {
        last.lines.push(LEFT_OUT.to_owned());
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
fn alt_text(object: &Object) -> Option<&str> {
    if object.decorative {
        return None;
    }
    let description = object.description.as_deref().and_then(non_blank);
    match &object.kind {
        ObjectKind::Image { alt, .. } => Some(
            description
                .or_else(|| non_blank(alt))
                .unwrap_or("(missing)"),
        ),
        _ => description,
    }
}

/// The caption file a learner reads who chose no language: the first one the clip has.
fn shown_captions(object: &Object) -> Option<&str> {
    object.kind.caption_files().next()
}

/// What makes two clips say the same words; `None` for anything but audio and
/// video.
fn clip_key(object: &Object) -> Option<String> {
    match &object.kind {
        ObjectKind::Audio {
            src, trim, cuts, ..
        }
        | ObjectKind::Video {
            src, trim, cuts, ..
        } => Some(format!("{:?}", (src, shown_captions(object), trim, cuts))),
        _ => None,
    }
}

/// The words of an audio or video clip as the learner hears them, at most `max`
/// characters: its captions, else its transcript, with removed parts left out.
fn narration(object: &Object, media: &dyn MediaSource, max: usize) -> Option<String> {
    let (src, trim, cuts) = match &object.kind {
        ObjectKind::Audio {
            src, trim, cuts, ..
        }
        | ObjectKind::Video {
            src, trim, cuts, ..
        } => (src, *trim, cuts),
        _ => return None,
    };
    let map = ClipMap::new(trim, cuts, None);
    let ready = |path: &str| match media.get(path) {
        MediaFetch::Ready(bytes) => Some(bytes),
        _ => None,
    };
    // One character more than fits, so a cut is noticed.
    let max = max.saturating_add(1);
    let from_captions = shown_captions(object).and_then(ready).and_then(|bytes| {
        if bytes.len() > coursecraft_media::webvtt::MAX_INPUT_BYTES {
            return None;
        }
        let cues = coursecraft_media::parse_webvtt(&retime_webvtt(&bytes, &map)).ok()?;
        Some(join_clipped(
            cues.iter().map(|cue| {
                let (text, _) = clip(&cue.text, max);
                text.replace('\n', " ")
            }),
            " ",
            max,
        ))
    });
    let words = from_captions.filter(|w| !w.trim().is_empty()).or_else(|| {
        let bytes = ready(&transcript_sidecar_src(src)?)?;
        let transcript = coursecraft_course::parse_transcript(&bytes).ok()?;
        let kept: Vec<_> = transcript
            .words
            .into_iter()
            .filter(|w| map.file_to_clip_ms(w.start_ms).is_some())
            .collect();
        Some(join_clipped(
            sentence_spans(&kept).iter().map(|s| s.text.as_str()),
            " ",
            max,
        ))
    })?;
    non_blank(&words).map(str::to_owned)
}

/// The visible text of a slide object, when it has any.
fn object_text_words(
    slide: &Slide,
    id: &str,
    marks: coursecraft_course::ChartNumberMarks,
) -> Option<String> {
    let (object, _) = slide.object(id)?;
    let joined = crate::pages::object_texts(object, marks)
        .into_iter()
        .filter_map(|t| non_blank(&t).map(str::to_owned))
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

/// Fallback name for an object without visible text: description, picture alt, or name.
fn object_fallback_words(slide: &Slide, id: &str) -> Option<String> {
    let (object, _) = slide.object(id)?;
    if let Some(desc) = object.description.as_deref().and_then(non_blank) {
        return Some(desc.to_owned());
    }
    if let ObjectKind::Image { alt, .. } = &object.kind
        && let Some(alt) = non_blank(alt)
    {
        return Some(alt.to_owned());
    }
    Some(name_of(object).to_owned())
}

/// The prompt of `question`: its placed prompt object's words, else its own prompt,
/// else the prompt object's description/alt/name.
fn prompt_words(
    slide: &Slide,
    question: &Question,
    marks: coursecraft_course::ChartNumberMarks,
) -> Option<String> {
    if let Some(id) = question.prompt_object.as_deref()
        && let Some(text) = object_text_words(slide, id, marks)
    {
        return Some(text);
    }
    if let Some(prompt) = non_blank(&question.prompt) {
        return Some(prompt.to_owned());
    }
    question
        .prompt_object
        .as_deref()
        .and_then(|id| object_fallback_words(slide, id))
}

/// What names an answer: its placed object's text, else its own text, else its placed
/// object's description/alt/name, else its picture's alternative text, else its id.
fn choice_words(
    slide: &Slide,
    choice: &Choice,
    marks: coursecraft_course::ChartNumberMarks,
) -> String {
    if let Some(id) = choice.object.as_deref()
        && let Some(text) = object_text_words(slide, id, marks)
    {
        return text;
    }
    if non_blank(&choice.text).is_some() {
        return choice.text.clone();
    }
    if let Some(id) = choice.object.as_deref()
        && let Some(label) = object_fallback_words(slide, id)
    {
        return label;
    }
    choice
        .picture
        .as_ref()
        .and_then(|p| non_blank(&p.alt))
        .unwrap_or(&choice.id)
        .to_owned()
}

fn answer_lines(slide: &Slide, question: &Question, language: Option<&str>, sink: &mut Sink) {
    let marks = coursecraft_course::ChartNumberMarks::of(language);
    if let Some(prompt) = prompt_words(slide, question, marks) {
        sink.add(&["Question: ", &prompt]);
    }
    let object = |id: &str| -> String {
        let name = slide.object(id).map_or(id, |(o, _)| name_of(o));
        clip(name, MAX_NAME_CHARS).0.to_owned()
    };
    let mark = |correct: bool| if correct { "[correct] " } else { "[  ] " };
    match question.kind {
        QuestionKind::MultipleChoice | QuestionKind::MultipleResponse | QuestionKind::TrueFalse => {
            for c in &question.choices {
                let label = choice_words(slide, c, marks);
                sink.add(&[mark(c.correct), &label]);
            }
        }
        QuestionKind::Sequence => {
            sink.add(&["Correct order:"]);
            for (i, c) in question.choices.iter().enumerate() {
                let label = choice_words(slide, c, marks);
                sink.add(&[&i.saturating_add(1).to_string(), ". ", &label]);
            }
        }
        QuestionKind::Likert => {
            for c in &question.choices {
                let label = choice_words(slide, c, marks);
                sink.add(&["- ", &label]);
            }
        }
        QuestionKind::FillIn => {
            let accepted = join_clipped(question.accepted.iter(), "; ", sink.left);
            sink.add(&["Accepted: ", &accepted]);
        }
        QuestionKind::Numeric => {
            for answer in &question.numeric_answers {
                sink.add(&[&numeric_words(answer)]);
            }
        }
        QuestionKind::WordBank => {
            sink.add(&["Blanks (in braces): ", question.word_bank_text.trim()]);
            if !question.word_bank_distractors.is_empty() {
                let words = join_clipped(question.word_bank_distractors.iter(), "; ", sink.left);
                sink.add(&["Extra words: ", &words]);
            }
        }
        QuestionKind::Matching => {
            for p in &question.pairs {
                sink.add(&[&p.left, " -> ", &p.right]);
            }
        }
        QuestionKind::Hotspot => {
            for region in &question.regions {
                let name = non_blank(&region.label).unwrap_or(&region.id);
                sink.add(&[mark(region.correct), name]);
            }
        }
        QuestionKind::DragDrop => {
            for drag in &question.drag_items {
                if !sink.room() {
                    break;
                }
                let target = drag
                    .target
                    .as_deref()
                    .map_or_else(|| "no target".to_owned(), object);
                sink.add(&[&object(&drag.item), " -> ", &target]);
            }
        }
        QuestionKind::Freeform => {
            if let Some(condition) = &question.correct_when {
                sink.add(&["Correct when: ", &condition_sentence(slide, condition)]);
            }
        }
        QuestionKind::ShortAnswer | QuestionKind::Essay => sink.add(&["Not graded."]),
    }
    feedback_lines(slide, question, language, sink);
}

fn numeric_words(answer: &coursecraft_course::NumericAnswer) -> String {
    use coursecraft_course::NumericCondition as C;
    let value = answer.value;
    match answer.condition {
        C::EqualTo => match answer.tolerance {
            Some(tolerance) => format!("Accepted: {value}, give or take {tolerance}"),
            None => format!("Accepted: equal to {value}"),
        },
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
/// A layer several answers share is read once.
fn feedback_lines(slide: &Slide, question: &Question, language: Option<&str>, sink: &mut Sink) {
    let marks = coursecraft_course::ChartNumberMarks::of(language);
    let mut layers: HashMap<&str, String> = HashMap::new();
    let mut add = |sink: &mut Sink, label: &[&str], id: &str| {
        if !sink.room() {
            return;
        }
        let Some(layer) = slide.layer(id) else {
            return;
        };
        let words = layers.entry(layer.id.as_str()).or_insert_with(|| {
            join_clipped(
                layer
                    .objects
                    .iter()
                    .filter(|o| !matches!(o.kind, ObjectKind::Button { .. }))
                    .flat_map(|o| crate::pages::object_texts(o, marks)),
                " / ",
                sink.left.saturating_add(1),
            )
        });
        if !words.is_empty() {
            let mut parts = label.to_vec();
            parts.extend_from_slice(&[": ", words]);
            sink.add(&parts);
        }
    };
    let named = [
        ("Correct feedback", &question.correct_layer),
        ("Incorrect feedback", &question.incorrect_layer),
        ("Try again feedback", &question.try_again_layer),
    ];
    for (label, id) in named {
        if let Some(id) = id {
            add(sink, &[label], id);
        }
    }
    for choice in &question.choices {
        if let Some(id) = &choice.feedback_layer {
            let label = choice_words(slide, choice, marks);
            add(sink, &["Feedback for \"", &label, "\""], id);
        }
    }
    for feedback in &question.object_feedback {
        let name = slide
            .object(&feedback.object)
            .map_or(feedback.object.as_str(), |(o, _)| name_of(o));
        add(sink, &["Feedback for \"", name, "\""], &feedback.layer);
    }
}
