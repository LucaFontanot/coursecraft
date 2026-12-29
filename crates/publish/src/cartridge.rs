//! A Common Cartridge (IMS, version 1.1): the course as content an LMS holds itself, not a
//! package it plays. Each scene becomes a module, each slide a web page with its text,
//! pictures, sound, video and transcript, and the questions of a scene one quiz (QTI 1.2, as
//! the cartridge profile narrows it).
//!
//! The profile has no matching, ordering or dragging, so those become one multiple-choice
//! question per pair, step or item, and it cannot draw questions at random, so every question
//! of a bank is asked. What cannot be kept is listed by [`cartridge_notes`].
//!
//! Pages and quizzes are HTML made from course text: all text is escaped, and a link is
//! written only when [`is_valid_link_url`] allows it (`http`, `https` and `mailto`).
//!
//! Parts are adapted from SCORMCraft (MIT, Copyright (c) 2026 Jason Sutter and SCORMCraft
//! contributors); see `ATTRIBUTION.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use coursecraft_course::{
    Action, BankDraw, Baseline, CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES, CHART_MAX_SERIES,
    ChartNumberMarks, Choice, Course, Event, Layer, Link, ListKind, NumericCondition, Object,
    ObjectKind, Paragraph, Question, QuestionBank, QuestionKind, ResourceTarget, Scoring, Slide,
    TextRun, Trigger, Value, WebSource, WordBankSegment, draw_units, format_chart_share_in,
    format_chart_value_in, format_numeric_value, is_valid_link_url, language_is_right_to_left,
    language_own_name, language_uses_decimal_comma, media_url, normalize_language_tag,
    parse_transcript, parse_variable_reference_at, pie_slice_weights, same_language_tag,
    table_cell_owners, transcript_sidecar_src, video_watch_url, word_bank_segments,
};

use crate::progress::Tracker;
use crate::{PackageFile, PackageInput, PackageStandard, PublishError, WebFolderFiles};

/// Stands before a path inside a quiz: the folder the quiz file is in.
const FILE_BASE: &str = "$IMS-CC-FILEBASE$../";
/// From a page, in a folder of its own, to the root.
const PAGE_BASE: &str = "../";
/// The most a question can weigh in a cartridge, which takes whole numbers.
const MAX_WEIGHT: f64 = 99.0;
/// About what the format needs around one answer, in bytes.
const AROUND_CHOICE: usize = 400;
/// The most bytes of questions in a cartridge. One question can become many, each with every
/// answer and the slide's text, so a course far from large could make a file no LMS takes.
const MAX_QUIZ_BYTES: usize = 32 * 1024 * 1024;
/// The profile's type for a quiz.
const QUIZ_TYPE: &str = "imsqti_xmlv1p2/imscc_xmlv1p1/assessment";

// ------------------------------------------------------------------ what is left out

/// One kind of thing a Common Cartridge cannot hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CartridgeLoss {
    /// Triggers, slide links and layers that open and close.
    Interaction,
    /// Entrances, exits, emphasis and motion paths.
    Animation,
    /// A question kind the quiz format has no form for.
    Question,
    /// A question asked as several, one per pair, step, blank or item.
    SplitQuestion,
    /// Points that differ from answer to answer, partial credit, or wrong-answer deductions.
    Scoring,
    /// A random draw from a question bank.
    RandomDraw,
    /// Text fields, sliders, dials, checkboxes and other inputs.
    Input,
    /// Web pages kept in the course, and Lottie animations.
    Embedded,
    /// An audio or video clip trimmed at its start or end.
    Trim,
    /// Text that shows a variable.
    Variable,
    /// Background music.
    Music,
    /// Text, pictures and media of the slide master.
    Master,
    /// Labels of buttons that open no web page.
    ButtonLabel,
    /// Shapes without text, icons and spotlights.
    Drawing,
    /// Answers shown in a new order each time.
    Shuffle,
    /// A limit on the attempts at a question.
    Attempts,
    /// A time limit on a question or the quiz.
    TimeLimit,
    /// What a question says before another attempt.
    TryAgain,
    /// Layers of a question's slide that are not its feedback.
    QuestionLayer,
}

impl CartridgeLoss {
    /// What happens to it, in English (the editor translates it).
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Interaction => {
                "Triggers and links between slides are left out. Layers are written out under the slide."
            }
            Self::Animation => "Animations and slide transitions are left out.",
            Self::Question => {
                "These questions can't be asked in a cartridge quiz, so they become plain pages."
            }
            Self::SplitQuestion => {
                "Matching, sequence, drag and drop and word bank questions become one multiple-choice question for each part."
            }
            Self::Scoring => {
                "Partial credit, points per answer and points off for wrong answers are left out: a question is right or wrong."
            }
            Self::RandomDraw => {
                "Random draws are left out: every question of the bank is asked once."
            }
            Self::Input => "Text fields, sliders and other inputs are left out.",
            Self::Embedded => {
                "Web pages kept in the course and Lottie animations are left out. A web page from the internet becomes a link."
            }
            Self::Trim => "Trimmed clips play from start to end.",
            Self::Variable => "Text that shows a variable keeps the variable's starting value.",
            Self::Music => "Background music is left out.",
            Self::Master => "Text, pictures and media of the slide master are left out.",
            Self::ButtonLabel => "Buttons that open no web page are left out, with their labels.",
            Self::Drawing => "Shapes without text, icons and spotlights are left out.",
            Self::Shuffle => "Answers are not shuffled: they keep one order.",
            Self::Attempts => {
                "Limits on attempts are left out: the LMS sets how often a quiz can be taken."
            }
            Self::TimeLimit => "Time limits are left out: the LMS sets how long a quiz can take.",
            Self::TryAgain => "Try again layers are left out.",
            Self::QuestionLayer => {
                "Other layers of a question's slide, such as a hint or a solution, are left out, because they could give the answer away."
            }
        }
    }
}

/// One entry of [`cartridge_notes`]: what is lost, and on which slides (by title, in course
/// order; empty for the whole course).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartridgeNote {
    pub loss: CartridgeLoss,
    pub slides: Vec<String>,
}

impl CartridgeNote {
    /// The most slide titles named in [`CartridgeNote::slide_list`].
    const MAX_NAMED: usize = 5;

    /// The first few slide titles, quoted, and `…` when there are more. Empty for the whole
    /// course.
    #[must_use]
    pub fn slide_list(&self) -> String {
        let mut out = self
            .slides
            .iter()
            .take(Self::MAX_NAMED)
            .map(|title| format!("“{title}”"))
            .collect::<Vec<_>>()
            .join(", ");
        if self.slides.len() > Self::MAX_NAMED {
            out.push_str(", …");
        }
        out
    }
}

impl std::fmt::Display for CartridgeNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.loss.message())?;
        if self.slides.is_empty() {
            Ok(())
        } else {
            write!(f, " ({})", self.slide_list())
        }
    }
}

/// What a Common Cartridge of `course` leaves out or changes, for the author to read before
/// publishing. Empty when everything is kept.
#[must_use]
pub fn cartridge_notes(course: &Course) -> Vec<CartridgeNote> {
    let mut found: BTreeMap<CartridgeLoss, Vec<String>> = BTreeMap::new();
    for slide in every_slide(course) {
        for loss in slide_losses(course, slide) {
            found.entry(loss).or_default().push(slide.title.clone());
        }
    }
    if let Some(quiz) = &course.quiz {
        if quiz.attempts != 0 {
            found.insert(CartridgeLoss::Attempts, Vec::new());
        }
        if quiz.time_limit_s.is_some() {
            found.insert(CartridgeLoss::TimeLimit, Vec::new());
        }
    }
    if course.background_audio.is_some() {
        found.insert(CartridgeLoss::Music, Vec::new());
    }
    found
        .into_iter()
        .map(|(loss, slides)| CartridgeNote { loss, slides })
        .collect()
}

fn every_slide(course: &Course) -> impl Iterator<Item = &Slide> {
    course
        .scenes
        .iter()
        .flat_map(|scene| &scene.slides)
        .chain(course.banks.iter().flat_map(|bank| &bank.slides))
}

/// The layers a question shows as an answer to the learner.
fn answering_layers(question: &Question) -> HashSet<&str> {
    [
        &question.correct_layer,
        &question.incorrect_layer,
        &question.try_again_layer,
    ]
    .into_iter()
    .flatten()
    .map(String::as_str)
    .chain(
        question
            .choices
            .iter()
            .filter_map(|c| c.feedback_layer.as_deref()),
    )
    .chain(question.object_feedback.iter().map(|f| f.layer.as_str()))
    .collect()
}

/// Whether a button's label is asked as part of the question.
fn is_asked(question: Option<&Question>, id: &str) -> bool {
    question.is_some_and(|q| {
        q.prompt_object.as_deref() == Some(id)
            || q.choices.iter().any(|c| c.object.as_deref() == Some(id))
            || q.drop_targets.iter().any(|t| t == id)
            || q.drag_items.iter().any(|d| d.item == id)
    })
}

fn question_losses(slide: &Slide, question: &Question, lost: &mut BTreeSet<CartridgeLoss>) {
    if question.shuffle {
        lost.insert(CartridgeLoss::Shuffle);
    }
    // 0 is no limit.
    if question.attempts != 0 {
        lost.insert(CartridgeLoss::Attempts);
    }
    if question.time_limit_s.is_some() {
        lost.insert(CartridgeLoss::TimeLimit);
    }
    let answering = answering_layers(question);
    for layer in &slide.layers {
        if !layer.objects.iter().any(is_shown) {
            continue;
        }
        if question.try_again_layer.as_ref() == Some(&layer.id) {
            lost.insert(CartridgeLoss::TryAgain);
        } else if !answering.contains(layer.id.as_str()) {
            lost.insert(CartridgeLoss::QuestionLayer);
        }
    }
}

fn slide_losses(course: &Course, slide: &Slide) -> BTreeSet<CartridgeLoss> {
    let mut lost = BTreeSet::new();
    let triggers = slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| &layer.triggers));
    if triggers
        .filter(|t| !t.disabled)
        .any(|t| opened(course, t).is_none())
    {
        lost.insert(CartridgeLoss::Interaction);
    }
    if slide.transition.is_some() {
        lost.insert(CartridgeLoss::Animation);
    }
    let graphics = course
        .slide_masters(slide)
        .into_iter()
        .flat_map(|master| &master.objects)
        .filter(|object| is_shown(object));
    for object in graphics {
        lost.insert(if is_drawing(object) {
            CartridgeLoss::Drawing
        } else {
            CartridgeLoss::Master
        });
    }
    if let Some(question) = slide.question.as_ref().filter(|q| can_ask(q)) {
        question_losses(slide, question, &mut lost);
    }
    if let Some(question) = &slide.question {
        if !can_ask(question) {
            lost.insert(CartridgeLoss::Question);
        } else {
            if matches!(
                question.kind,
                QuestionKind::Matching
                    | QuestionKind::Sequence
                    | QuestionKind::DragDrop
                    | QuestionKind::WordBank
            ) {
                lost.insert(CartridgeLoss::SplitQuestion);
            } else if question.scoring != Scoring::AllOrNothing {
                lost.insert(CartridgeLoss::Scoring);
            }
            if question.penalty > 0 {
                lost.insert(CartridgeLoss::Scoring);
            }
        }
        if question_shows_variable(question) {
            lost.insert(CartridgeLoss::Variable);
        }
    }
    if slide.draw.is_some() {
        lost.insert(CartridgeLoss::RandomDraw);
    }
    let objects = slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| &layer.objects))
        .filter(|object| is_shown(object));
    for object in objects {
        if object.entrance.is_some()
            || object.exit.is_some()
            || !object.emphasis.is_empty()
            || !object.motion_paths.is_empty()
        {
            lost.insert(CartridgeLoss::Animation);
        }
        if is_drawing(object) && !object.decorative {
            lost.insert(CartridgeLoss::Drawing);
        }
        match &object.kind {
            ObjectKind::Button { .. }
                if !is_asked(slide.question.as_ref(), &object.id)
                    && !opens_page(course, slide, &object.id) =>
            {
                lost.insert(CartridgeLoss::ButtonLabel);
            }
            ObjectKind::TextEntry { .. }
                if slide
                    .question
                    .as_ref()
                    .filter(|q| can_ask(q))
                    .and_then(|q| q.input_object.as_deref())
                    == Some(object.id.as_str()) => {}
            ObjectKind::TextEntry { .. }
            | ObjectKind::Slider { .. }
            | ObjectKind::Dial { .. }
            | ObjectKind::Checkbox { .. }
            | ObjectKind::RadioGroup { .. }
            | ObjectKind::Timer { .. }
            | ObjectKind::ProgressMeter { .. } => {
                lost.insert(CartridgeLoss::Input);
            }
            ObjectKind::Web { .. } | ObjectKind::Lottie { .. } => {
                lost.insert(CartridgeLoss::Embedded);
            }
            ObjectKind::Audio { trim: Some(_), .. } | ObjectKind::Video { trim: Some(_), .. } => {
                lost.insert(CartridgeLoss::Trim);
            }
            _ => {}
        }
        if object_has_slide_link(object) {
            lost.insert(CartridgeLoss::Interaction);
        }
        if object_shows_variable(object) {
            lost.insert(CartridgeLoss::Variable);
        }
    }
    lost
}

/// Whether an object says nothing a page could hold.
fn is_drawing(object: &Object) -> bool {
    match &object.kind {
        ObjectKind::Shape { .. } | ObjectKind::Path { .. } => object_text(object).trim().is_empty(),
        ObjectKind::Icon { .. } | ObjectKind::Spotlight { .. } => true,
        _ => false,
    }
}

/// Whether a click on an object opens a web page or a file, which stays as a link.
fn opens_page(course: &Course, slide: &Slide, id: &str) -> bool {
    slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| &layer.triggers))
        .filter(|t| !t.disabled)
        .filter_map(|t| opened(course, t))
        .any(|(of, _)| of == id)
}

fn shows_variable(text: &str) -> bool {
    text.match_indices('%')
        .any(|(at, _)| parse_variable_reference_at(text, at).is_some())
}

fn plain_text(text: &str, runs: &[TextRun]) -> String {
    if runs.is_empty() {
        text.to_owned()
    } else {
        runs.iter().map(|run| run.text.as_str()).collect()
    }
}

fn object_has_slide_link(object: &Object) -> bool {
    if object_runs(object)
        .iter()
        .any(|run| matches!(run.link, Some(Link::Slide { .. })))
    {
        return true;
    }
    if let ObjectKind::Table { rows, .. } = &object.kind {
        return rows.iter().any(|row| {
            row.cells.iter().any(|cell| {
                cell.runs
                    .iter()
                    .any(|run| matches!(run.link, Some(Link::Slide { .. })))
            })
        });
    }
    false
}

fn object_shows_variable(object: &Object) -> bool {
    if shows_variable(&object_text(object)) {
        return true;
    }
    if let ObjectKind::Table { rows, .. } = &object.kind {
        return rows.iter().any(|row| {
            row.cells
                .iter()
                .any(|cell| shows_variable(&plain_text(&cell.text, &cell.runs)))
        });
    }
    false
}

fn question_shows_variable(question: &Question) -> bool {
    if shows_variable(&question.prompt)
        || question.choices.iter().any(|c| shows_variable(&c.text))
        || question
            .pairs
            .iter()
            .any(|p| shows_variable(&p.left) || shows_variable(&p.right))
    {
        return true;
    }
    if !question.word_bank_text.is_empty() {
        match word_bank_segments(&question.word_bank_text) {
            Ok(segments) => {
                if segments.iter().any(|seg| match seg {
                    WordBankSegment::Text(text) => shows_variable(text),
                    WordBankSegment::Blank(_) => false,
                }) {
                    return true;
                }
            }
            Err(_) => {
                if shows_variable(&question.word_bank_text) {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether the learner can ever see `object`.
fn is_shown(object: &Object) -> bool {
    !object.is_placeholder() && !object.editor_hidden
}

/// What a click opens.
#[derive(Clone, Copy)]
enum Opened<'a> {
    Page(&'a str),
    /// A file of the course's resources.
    File {
        title: &'a str,
        src: &'a str,
    },
}

/// What a trigger opens, when a plain click on an object does nothing else.
fn opened<'a>(course: &'a Course, trigger: &'a Trigger) -> Option<(&'a str, Opened<'a>)> {
    let Event::Click { object } = &trigger.when else {
        return None;
    };
    if trigger.condition.is_some() {
        return None;
    }
    let opened = match &trigger.action {
        Action::OpenUrl { url, .. } if is_valid_link_url(url) => Opened::Page(url),
        Action::OpenFile { resource, .. } => {
            let (resource, src) = course.file_resource(resource)?;
            Opened::File {
                title: &resource.title,
                src,
            }
        }
        _ => return None,
    };
    Some((object.as_str(), opened))
}

/// Whether the cartridge's quiz format has a way to ask `question`.
fn can_ask(question: &Question) -> bool {
    match question.kind {
        QuestionKind::MultipleChoice | QuestionKind::MultipleResponse | QuestionKind::TrueFalse => {
            question.choices.iter().any(|c| c.correct)
        }
        QuestionKind::FillIn => question.accepted.iter().any(|a| !a.trim().is_empty()),
        QuestionKind::Numeric => {
            !question.numeric_answers.is_empty()
                && question.numeric_answers.iter().all(|a| {
                    a.condition == NumericCondition::EqualTo
                        && a.tolerance.is_none()
                        && a.value.is_finite()
                })
        }
        QuestionKind::WordBank => !question.word_bank_blanks().is_empty(),
        QuestionKind::Sequence => question.choices.len() > 1,
        QuestionKind::Matching => !question.pairs.is_empty(),
        QuestionKind::DragDrop => question.drag_items.iter().any(|d| d.target.is_some()),
        QuestionKind::Hotspot
        | QuestionKind::Likert
        | QuestionKind::ShortAnswer
        | QuestionKind::Essay
        | QuestionKind::Freeform => false,
    }
}

// ------------------------------------------------------------------ building

/// Build the cartridge's files, `imsmanifest.xml` first, then the rest by path.
///
/// Media is prepared exactly as for a Web package (re-encoded, with removed parts rendered
/// out), and only the files a page or a quiz shows are kept. The web player is not needed.
pub(super) fn build(
    input: &PackageInput<'_>,
    web_folder: &WebFolderFiles<'_>,
    tracker: &Tracker<'_>,
    zip_follows: bool,
) -> Result<Vec<PackageFile>, PublishError> {
    // Pages use the LMS's own fonts, so none is prepared.
    let mut plain = input.course.clone();
    plain.fonts.clear();
    if let Some(publish) = plain.editor.last_publish.as_mut() {
        publish.offline = false;
    }
    let json = plain
        .to_json_compact()
        .map_err(|e| PublishError::CourseJson(e.to_string()))?;
    let page = [PackageFile {
        path: "index.html".to_owned(),
        bytes: Arc::from(b"<html><head></head></html>".as_slice()),
    }];
    let package = crate::build_package_entries(
        &PackageInput {
            course: &plain,
            course_json: &json,
            player_files: &page,
            media: input.media,
            transcoder: input.transcoder,
            progress: input.progress,
            cancel: input.cancel,
        },
        PackageStandard::Web,
        web_folder,
        tracker,
        zip_follows,
        false,
    )?;
    let published = package
        .iter()
        .find(|f| f.path == "course.json")
        .ok_or_else(|| PublishError::CourseJson("the package has none".to_owned()))?;
    let published = std::str::from_utf8(&published.bytes)
        .map_err(|e| PublishError::CourseJson(e.to_string()))?;
    let course =
        Course::from_json(published).map_err(|e| PublishError::CourseJson(e.to_string()))?;
    let source: HashMap<&str, &Arc<[u8]>> = package
        .iter()
        .filter(|f| f.path.starts_with("media/"))
        .map(|f| (f.path.as_str(), &f.bytes))
        .collect();
    let spoken = spoken_words(input);
    write(&course, &source, &spoken, tracker)
}

/// What is said in each clip that has a saved transcript, by slide and object. A clip with
/// parts trimmed or removed is left out: its transcript would tell what was taken away.
fn spoken_words(input: &PackageInput<'_>) -> HashMap<(String, String), String> {
    let mut out = HashMap::new();
    for slide in every_slide(input.course) {
        let objects = slide
            .objects
            .iter()
            .chain(slide.layers.iter().flat_map(|layer| &layer.objects));
        for object in objects {
            let src = match &object.kind {
                ObjectKind::Audio {
                    src, trim, cuts, ..
                }
                | ObjectKind::Video {
                    src, trim, cuts, ..
                } if trim.is_none() && cuts.is_empty() => src,
                _ => continue,
            };
            let words = transcript_sidecar_src(src)
                .and_then(|sidecar| (input.media)(&sidecar))
                .and_then(|bytes| parse_transcript(&bytes).ok())
                .map(|t| {
                    t.words
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|words| !words.trim().is_empty());
            if let Some(words) = words {
                out.insert((slide.id.clone(), object.id.clone()), words);
            }
        }
    }
    out
}

fn write(
    course: &Course,
    source: &HashMap<&str, &Arc<[u8]>>,
    spoken: &HashMap<(String, String), String>,
    tracker: &Tracker<'_>,
) -> Result<Vec<PackageFile>, PublishError> {
    let language = course
        .language
        .as_deref()
        .and_then(normalize_language_tag)
        .unwrap_or_else(|| "en".to_owned());
    let mut c = Cartridge {
        course,
        source,
        spoken,
        language,
        files: Vec::new(),
        packed: HashMap::new(),
        resources: String::new(),
        pages: 0,
        asked: 0,
        written: 0,
    };
    let title = or_else_name(&course.title, "Course");
    let mut modules = String::new();
    let mut quizzes = 0_usize;
    let mut drawn_slides: HashSet<(&str, &str)> = HashSet::new();
    for (n, scene) in course.scenes.iter().enumerate() {
        tracker.check()?;
        // The quiz goes where the scene first asks something.
        let mut quiz_at = None;
        let mut items: Vec<String> = Vec::new();
        let mut quiz = Quiz::default();
        for slide in &scene.slides {
            c.add_slide(slide, &mut items, &mut quiz, &mut quiz_at);
            // Several slides can draw from one bank; each eligible slide is asked once.
            if let Some(draw) = &slide.draw
                && draw.count > 0
                && let Some(bank) = course.banks.iter().find(|b| b.id == draw.bank)
            {
                for drawn in bank_slides_for_draw(bank, draw) {
                    if drawn_slides.insert((bank.id.as_str(), drawn.id.as_str())) {
                        c.add_slide(drawn, &mut items, &mut quiz, &mut quiz_at);
                    }
                }
            }
            if c.asked > MAX_QUIZ_BYTES {
                return Err(too_large());
            }
        }
        let name = or_else_name(&scene.title, &title);
        if let Some(at) = quiz_at {
            quizzes += 1;
            let line = c.quiz(quizzes, &format!("{name} – Quiz"), &quiz)?;
            items.insert(at.min(items.len()), line);
        }
        push_module(&mut modules, n + 1, &name, &items);
    }
    let extras = c.extras();
    push_module(&mut modules, course.scenes.len() + 1, &title, &extras);
    if modules.is_empty() {
        return Err(PublishError::Cartridge(
            "the course has no text, media or questions a page or a quiz can hold".to_owned(),
        ));
    }

    let manifest = manifest_xml(&course.id, &title, &c.language, &modules, &c.resources);
    let mut files = c.files;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    // First in the zip, where readers look for it.
    files.insert(
        0,
        PackageFile {
            path: "imsmanifest.xml".to_owned(),
            bytes: Arc::from(manifest.into_bytes()),
        },
    );
    Ok(files)
}

/// Slides in `bank` that `draw` does not exclude via `draw.never` (or via a
/// `draw_group` shared with an excluded slide).
fn bank_slides_for_draw<'a>(
    bank: &'a QuestionBank,
    draw: &BankDraw,
) -> impl Iterator<Item = &'a Slide> {
    let never: HashSet<&str> = draw.never.iter().map(String::as_str).collect();
    let mut excluded: HashSet<&str> = HashSet::new();
    if !never.is_empty() {
        for unit in draw_units(&bank.slides) {
            let refused = unit.iter().any(|&i| {
                bank.slides
                    .get(i)
                    .is_some_and(|s| never.contains(s.id.as_str()))
            });
            if refused {
                for i in unit {
                    if let Some(slide) = bank.slides.get(i) {
                        excluded.insert(slide.id.as_str());
                    }
                }
            }
        }
    }
    bank.slides
        .iter()
        .filter(move |slide| !excluded.contains(slide.id.as_str()))
}

fn too_large() -> PublishError {
    PublishError::Cartridge(format!(
        "the questions take more than {} MB; publish fewer scenes at a time",
        MAX_QUIZ_BYTES / (1024 * 1024)
    ))
}

fn or_else_name(name: &str, other: &str) -> String {
    let name = clean(name);
    let name = name.trim();
    let chosen = if name.is_empty() { other } else { name };
    chosen.to_owned()
}

fn push_module(modules: &mut String, number: usize, name: &str, items: &[String]) {
    if !items.is_empty() {
        let _ = write!(
            modules,
            "        <item identifier=\"module_{number}\">\n          <title>{}</title>\n{}        </item>\n",
            escape(name),
            items.concat()
        );
    }
}

fn manifest_xml(id: &str, title: &str, language: &str, modules: &str, resources: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest identifier="cartridge_{id}" xmlns="http://www.imsglobal.org/xsd/imsccv1p1/imscp_v1p1" xmlns:lomimscc="http://ltsc.ieee.org/xsd/imsccv1p1/LOM/manifest" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.imsglobal.org/xsd/imsccv1p1/imscp_v1p1 http://www.imsglobal.org/profile/cc/ccv1p1/ccv1p1_imscp_v1p2_v1p0.xsd http://ltsc.ieee.org/xsd/imsccv1p1/LOM/manifest http://www.imsglobal.org/profile/cc/ccv1p1/LOM/ccv1p1_lommanifest_v1p0.xsd">
  <metadata>
    <schema>IMS Common Cartridge</schema>
    <schemaversion>1.1.0</schemaversion>
    <lomimscc:lom><lomimscc:general><lomimscc:title><lomimscc:string language="{}">{}</lomimscc:string></lomimscc:title></lomimscc:general></lomimscc:lom>
  </metadata>
  <organizations>
    <organization identifier="organization" structure="rooted-hierarchy">
      <item identifier="root">
{modules}      </item>
    </organization>
  </organizations>
  <resources>
{resources}  </resources>
</manifest>
"#,
        escape(language),
        escape(title),
    )
}

struct Cartridge<'a> {
    course: &'a Course,
    /// The prepared media, by package path.
    source: &'a HashMap<&'a str, &'a Arc<[u8]>>,
    /// Saved transcripts, by slide and object.
    spoken: &'a HashMap<(String, String), String>,
    language: String,
    files: Vec<PackageFile>,
    /// The number of each media file already packed, by its path in `media/`.
    packed: HashMap<String, usize>,
    resources: String,
    pages: usize,
    /// Bytes of questions so far: about, before they are made, and as written.
    asked: usize,
    written: usize,
}

/// HTML, and the numbers of the files it shows.
#[derive(Default)]
struct Html {
    out: String,
    uses: BTreeSet<usize>,
}

impl Html {
    fn append(&mut self, mut other: Self) {
        self.out.push_str(&other.out);
        self.uses.append(&mut other.uses);
    }
}

/// `html` marked as being in the language `tag`.
fn in_language(html: &str, tag: &str) -> String {
    let dir = if language_is_right_to_left(tag) {
        "rtl"
    } else {
        "ltr"
    };
    format!(
        "<div lang=\"{}\" dir=\"{dir}\">\n{html}</div>\n",
        escape(tag)
    )
}

#[derive(Default)]
struct Quiz {
    items: Vec<Item>,
    uses: BTreeSet<usize>,
}

/// One question of a quiz, as the profile has it.
struct Item {
    title: String,
    /// `cc.<profile>.v0p1`.
    profile: &'static str,
    prompt: String,
    /// What to pick from; none when the answer is typed.
    choices: Vec<Answer>,
    /// What is right when it is typed.
    accepted: Vec<String>,
    case_sensitive: bool,
    points: f64,
    right: Option<String>,
    wrong: Option<String>,
}

struct Answer {
    text: String,
    correct: bool,
    feedback: Option<String>,
}

/// The part of a slide being written.
struct Place<'a> {
    slide: &'a Slide,
    /// [`PAGE_BASE`] or [`FILE_BASE`].
    base: &'static str,
    /// Objects left out: they are the question's own.
    without: HashSet<&'a str>,
    /// Text already said elsewhere, such as the page's title.
    said: Vec<String>,
}

impl<'a> Cartridge<'a> {
    /// Add a slide: to the quiz when its question can be asked, as a page otherwise.
    fn add_slide(
        &mut self,
        slide: &'a Slide,
        items: &mut Vec<String>,
        quiz: &mut Quiz,
        quiz_at: &mut Option<usize>,
    ) {
        match &slide.question {
            Some(question) if can_ask(question) => {
                self.question(quiz, slide, question);
                if !quiz.items.is_empty() && quiz_at.is_none() {
                    *quiz_at = Some(items.len());
                }
            }
            question => items.extend(self.page(slide, question.as_ref())),
        }
    }

    /// Pack a media file, once, and give its address from a page or a quiz. `None` when the
    /// package has no such file.
    fn file(&mut self, src: &str, base: &str, uses: &mut BTreeSet<usize>) -> Option<String> {
        let path = format!("media/{src}");
        let bytes = Arc::clone(self.source.get(path.as_str()).copied()?);
        let number = match self.packed.get(src).copied() {
            Some(number) => number,
            None => {
                let number = self.packed.len() + 1;
                self.packed.insert(src.to_owned(), number);
                self.files.push(PackageFile { path, bytes });
                self.resource(
                    &format!("file_{number}"),
                    "webcontent",
                    &media_url(src),
                    &BTreeSet::new(),
                );
                number
            }
        };
        uses.insert(number);
        Some(format!("{base}{}", media_url(src)))
    }

    /// Name a file in the manifest. `path` is already percent-encoded.
    fn resource(&mut self, id: &str, kind: &str, path: &str, uses: &BTreeSet<usize>) {
        let path = escape(path);
        // Only web content has an address of its own; a quiz's file is read.
        let at = if kind == "webcontent" {
            format!(" href=\"{path}\"")
        } else {
            String::new()
        };
        let _ = write!(
            self.resources,
            "    <resource identifier=\"{id}\" type=\"{kind}\"{at}>\n      <file href=\"{path}\"/>\n"
        );
        for number in uses {
            let _ = writeln!(
                self.resources,
                "      <dependency identifierref=\"file_{number}\"/>"
            );
        }
        self.resources.push_str("    </resource>\n");
    }

    /// Write a page and give its line in the module, or `None` when it is empty.
    fn write_page(&mut self, title: &str, body: &Html) -> Option<String> {
        if body.out.is_empty() {
            return None;
        }
        self.pages += 1;
        let id = format!("page_{}", self.pages);
        let path = format!("pages/{:03}.html", self.pages);
        let shown = escape(title);
        let dir = if language_is_right_to_left(&self.language) {
            "rtl"
        } else {
            "ltr"
        };
        let page = format!(
            "<!DOCTYPE html>\n<html lang=\"{}\" dir=\"{dir}\">\n<head><meta charset=\"utf-8\"><title>{shown}</title></head>\n<body>\n<h1>{shown}</h1>\n{}</body>\n</html>\n",
            escape(&self.language),
            body.out
        );
        self.resource(&id, "webcontent", &path, &body.uses);
        self.files.push(PackageFile {
            path,
            bytes: Arc::from(page.into_bytes()),
        });
        Some(leaf(&id, title))
    }

    fn page(&mut self, slide: &'a Slide, question: Option<&Question>) -> Option<String> {
        let title = or_else_name(&slide.title, "Page");
        let place = Place {
            slide,
            base: PAGE_BASE,
            without: HashSet::new(),
            said: vec![title.clone()],
        };
        let mut html = Html::default();
        self.objects(&mut html, &place, &slide.objects);
        if let Some(question) = question {
            // The question can't be asked, but what it says is still worth reading.
            let prompt_already_shown = question.prompt_object.as_deref().is_some_and(|id| {
                slide
                    .objects
                    .iter()
                    .any(|o| o.id == id && is_shown(o) && !object_text(o).trim().is_empty())
            });
            if !prompt_already_shown {
                let shown = slide.objects.iter().map(object_text).collect::<Vec<_>>();
                let prompt = self.said(&question.prompt);
                if !shown.iter().any(|t| t.trim() == question.prompt.trim())
                    && prompt.trim() != title
                {
                    html.out.push_str(&paragraphs(&prompt));
                }
            }
            for (i, choice) in question.choices.iter().enumerate() {
                let picture = self.choice_picture(&mut html, place.base, choice);
                if choice.object.is_none() && !picture {
                    html.out
                        .push_str(&paragraphs(&self.choice_text(slide, choice, i)));
                }
            }
        }
        for layer in &slide.layers {
            let mut inside = Html::default();
            self.objects(&mut inside, &place, &layer.objects);
            if !inside.out.is_empty() {
                let _ = writeln!(html.out, "<h2>{}</h2>", escape(&layer.name));
                html.append(inside);
            }
        }
        let slides = self
            .course
            .slides_language()
            .and_then(normalize_language_tag);
        if let Some(tag) = slides.filter(|tag| !same_language_tag(tag, &self.language))
            && !html.out.is_empty()
        {
            // The page is the player's, as the title of the slide is.
            html.out = in_language(&html.out, &tag);
        }
        self.notes(&mut html, slide);
        self.write_page(&title, &html)
    }

    fn captions_language(&self) -> Option<String> {
        self.course
            .captions_language()
            .and_then(normalize_language_tag)
    }

    fn notes(&self, html: &mut Html, slide: &Slide) {
        self.transcript(html, &slide.notes);
    }

    fn transcript(&self, html: &mut Html, words: &str) {
        let mut words = paragraphs(words);
        if !words.is_empty() {
            if self.course.shown.is_some()
                && let Some(tag) = self.captions_language()
            {
                words = in_language(&words, &tag);
            }
            let _ = write!(
                html.out,
                "<details><summary>{}</summary>\n{words}</details>\n",
                escape(self.course.chrome_string("tabTranscript"))
            );
        }
    }

    /// The pages after the last scene: the player's Resources and Glossary tabs.
    fn extras(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        let course = self.course;
        let mut html = Html::default();
        for resource in &course.resources {
            let at = match &resource.target {
                ResourceTarget::Url { url } => is_valid_link_url(url).then(|| url.clone()),
                ResourceTarget::File { src } => self.file(src, PAGE_BASE, &mut html.uses),
            };
            if let Some(at) = at {
                html.out.push_str(&link_line(&at, &resource.title));
            }
        }
        let title = course.chrome_string("tabResources").to_owned();
        out.extend(self.write_page(&title, &html));

        let mut html = Html::default();
        for entry in &course.glossary {
            let _ = writeln!(
                html.out,
                "<h2>{}</h2>\n{}",
                escape(&entry.term),
                paragraphs(&entry.definition)
            );
        }
        let title = course.chrome_string("tabGlossary").to_owned();
        out.extend(self.write_page(&title, &html));
        out
    }

    /// `text` with its variables at their starting value, as `%%` and `%Name%` are shown.
    fn said(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while let Some(rest) = text.get(at..) {
            let Some(found) = rest.find('%') else {
                out.push_str(rest);
                break;
            };
            out.push_str(rest.get(..found).unwrap_or_default());
            let here = at + found;
            if text.as_bytes().get(here + 1) == Some(&b'%') {
                out.push('%');
                at = here + 2;
            } else if let Some((name, next)) = parse_variable_reference_at(text, here)
                && let Some(value) = self.starting_value(name)
            {
                out.push_str(&value);
                at = next.max(here + 1);
            } else {
                out.push('%');
                at = here + 1;
            }
        }
        out
    }

    /// A variable's starting value as text. A built-in one has none here.
    fn starting_value(&self, name: &str) -> Option<String> {
        match self.course.variables.iter().find(|v| v.name == name) {
            Some(variable) => Some(match &variable.value {
                Value::Bool(b) => b.to_string(),
                Value::Text(text) => text.clone(),
                Value::Number(n) if n.is_finite() => {
                    format_numeric_value((n * 100.0).round() / 100.0)
                }
                Value::Number(_) => "0".to_owned(),
            }),
            None => coursecraft_course::builtin_variable_kind(name).map(|_| String::new()),
        }
    }

    /// Formatted text as HTML: paragraphs, lists, emphasis and safe links. Looks are left to
    /// the LMS.
    fn rich(&self, text: &str, runs: &[TextRun], paras: &[Paragraph]) -> String {
        let mut lines: Vec<String> = vec![String::new()];
        let mut push = |text: &str, run: Option<&TextRun>| {
            let text = self.said(text).replace("\r\n", "\n").replace('\r', "\n");
            for (i, part) in text.split('\n').enumerate() {
                if i > 0 {
                    lines.push(String::new());
                }
                if let (false, Some(line)) = (part.is_empty(), lines.last_mut()) {
                    line.push_str(&run.map_or_else(|| escape(part), |run| styled(part, run)));
                }
            }
        };
        if runs.is_empty() {
            push(text, None);
        } else {
            for run in runs {
                push(&run.text, Some(run));
            }
        }
        let mut out = String::new();
        let mut open: Option<&str> = None;
        for (i, line) in lines.iter().enumerate() {
            let list = match paras.get(i).map(|p| p.list) {
                Some(ListKind::Bullet) => Some("ul"),
                Some(ListKind::Number) => Some("ol"),
                _ => None,
            };
            if line.trim().is_empty() {
                continue;
            }
            if list != open {
                if let Some(tag) = open {
                    let _ = writeln!(out, "</{tag}>");
                }
                if let Some(tag) = list {
                    let _ = writeln!(out, "<{tag}>");
                }
                open = list;
            }
            let tag = if list.is_some() { "li" } else { "p" };
            let _ = writeln!(out, "<{tag}>{line}</{tag}>");
        }
        if let Some(tag) = open {
            let _ = writeln!(out, "</{tag}>");
        }
        out
    }

    /// Objects in the order a screen reader takes them.
    fn objects(&mut self, html: &mut Html, place: &Place<'a>, objects: &'a [Object]) {
        let mut ordered: Vec<&Object> = objects
            .iter()
            .filter(|o| is_shown(o) && !place.without.contains(o.id.as_str()))
            .collect();
        ordered.sort_by_key(|o| o.focus_order.unwrap_or(u32::MAX));
        for object in ordered {
            self.object(html, place, object);
        }
    }

    fn object(&mut self, html: &mut Html, place: &Place<'a>, object: &'a Object) {
        let own = object_text(object);
        let words = self.said(&own);
        let repeated = place.said.iter().any(|s| s.trim() == words.trim());
        let mut linked = false;
        match &object.kind {
            ObjectKind::Text {
                text,
                runs,
                paragraphs,
                ..
            } if !repeated => html.out.push_str(&self.rich(text, runs, paragraphs)),
            ObjectKind::Shape {
                text: Some(text), ..
            } if !repeated => {
                html.out
                    .push_str(&self.rich(&text.text, &text.runs, &text.paragraphs));
            }
            ObjectKind::Path { path } if !repeated => {
                if let Some(text) = &path.text {
                    html.out
                        .push_str(&self.rich(&text.text, &text.runs, &text.paragraphs));
                }
            }
            ObjectKind::Marker {
                title,
                body,
                runs,
                paragraphs,
                ..
            } => {
                let title = self.said(title);
                if !title.trim().is_empty() {
                    let _ = writeln!(html.out, "<h3>{}</h3>", escape(&title));
                }
                html.out.push_str(&self.rich(body, runs, paragraphs));
            }
            ObjectKind::Table {
                rows,
                columns,
                header_row,
                first_column,
                ..
            } => self.table(html, rows, columns.len(), *header_row, *first_column),
            ObjectKind::Chart { .. } => self.chart(html, &object.kind),
            ObjectKind::Image { src, alt, .. } => {
                let described = object.description.as_deref().unwrap_or_default();
                let alt = match (object.decorative, described.trim().is_empty()) {
                    (true, _) => "",
                    (false, true) => alt.as_str(),
                    (false, false) => described,
                };
                self.picture(html, place.base, src, alt);
            }
            ObjectKind::Audio { src, .. } => {
                if let Some(at) = self.file(src, place.base, &mut html.uses) {
                    let tracks = self.pack_captions(object, place.base, &mut html.uses);
                    self.playable(html, place.base, &at, None, &tracks, None);
                    self.said_in(html, place, object, object.kind.caption_files().next());
                }
            }
            ObjectKind::Video { src, poster, .. } => {
                if let Some(at) = self.file(src, place.base, &mut html.uses) {
                    let poster = poster
                        .as_deref()
                        .and_then(|p| self.file(p, place.base, &mut html.uses));
                    let tracks = self.pack_captions(object, place.base, &mut html.uses);
                    self.playable(
                        html,
                        place.base,
                        &at,
                        Some(poster.as_deref()),
                        &tracks,
                        Some(&object.name),
                    );
                    self.said_in(html, place, object, object.kind.caption_files().next());
                }
            }
            // An LMS may drop a frame from another site; a link stays.
            ObjectKind::Web {
                source: WebSource::Url { url },
                ..
            } => {
                let at = video_watch_url(url).unwrap_or_else(|| url.clone());
                if is_valid_link_url(&at) {
                    let label = object.description.as_deref().unwrap_or(&at);
                    html.out.push_str(&link_line(&at, label));
                }
            }
            _ => {}
        }
        let slide = place.slide;
        let triggers = slide
            .triggers
            .iter()
            .chain(slide.layers.iter().flat_map(|layer| &layer.triggers));
        for trigger in triggers.filter(|t| !t.disabled) {
            let Some((_, target)) =
                opened(self.course, trigger).filter(|(of, _)| !linked && *of == object.id)
            else {
                continue;
            };
            let (at, name) = match target {
                Opened::Page(url) => (Some(url.to_owned()), url),
                Opened::File { title, src } => (self.file(src, place.base, &mut html.uses), title),
            };
            if let Some(at) = at {
                let label = if words.trim().is_empty() {
                    name
                } else {
                    words.as_str()
                };
                html.out.push_str(&link_line(&at, label));
                linked = true;
            }
        }
    }

    fn table(
        &self,
        html: &mut Html,
        rows: &[coursecraft_course::TableRow],
        columns: usize,
        header_row: bool,
        first_column: bool,
    ) {
        let owners = table_cell_owners(rows, columns);
        html.out.push_str("<table border=\"1\">\n");
        for (r, row) in rows.iter().enumerate() {
            html.out.push_str("<tr>");
            for (c, cell) in row.cells.iter().enumerate().take(columns) {
                let owner = owners.get(r).and_then(|line| line.get(c)).copied();
                // Covered by a merged cell.
                if owner.flatten() != Some((r, c)) {
                    continue;
                }
                let (tag, scope) = match (header_row && r == 0, first_column && c == 0) {
                    (true, _) => ("th", " scope=\"col\""),
                    (false, true) => ("th", " scope=\"row\""),
                    (false, false) => ("td", ""),
                };
                let mut spans = String::new();
                if cell.row_span > 1 {
                    let _ = write!(spans, " rowspan=\"{}\"", cell.row_span);
                }
                if cell.col_span > 1 {
                    let _ = write!(spans, " colspan=\"{}\"", cell.col_span);
                }
                let _ = write!(
                    html.out,
                    "<{tag}{scope}{spans}>{}</{tag}>",
                    self.rich(&cell.text, &cell.runs, &cell.paragraphs)
                );
            }
            html.out.push_str("</tr>\n");
        }
        html.out.push_str("</table>\n");
    }

    /// A chart's title, axes and formatted data as an accessible HTML table.
    fn chart(&self, html: &mut Html, kind: &ObjectKind) {
        let ObjectKind::Chart {
            chart_kind,
            title,
            category_axis_title,
            value_axis_title,
            categories,
            series,
            number_format,
            prefix,
            suffix,
            ..
        } = kind
        else {
            return;
        };
        let marks = ChartNumberMarks::of(self.course.slides_language());
        let label = |text: &str| -> String {
            let end = text.floor_char_boundary(CHART_MAX_LABEL_BYTES);
            text.get(..end).unwrap_or_default().trim().to_owned()
        };
        let format_value = |value: f64| {
            format_chart_value_in(
                value,
                *number_format,
                prefix.as_deref(),
                suffix.as_deref(),
                marks,
            )
        };
        let title = title.as_deref().map(label).filter(|t| !t.is_empty());
        let categories: Vec<String> = categories
            .iter()
            .take(CHART_MAX_CATEGORIES)
            .map(|c| label(c))
            .collect();
        if chart_kind.is_pie_like() {
            if let Some(first) = series.first() {
                let (slices, total) = pie_slice_weights(&first.values, categories.len());
                if !slices.is_empty() {
                    let series_name = label(&first.name);
                    html.out.push_str("<table border=\"1\">\n");
                    if let Some(t) = &title {
                        let _ = writeln!(html.out, "<caption>{}</caption>", escape(t));
                    }
                    let _ = writeln!(
                        html.out,
                        "<tr><th scope=\"col\"></th><th scope=\"col\">{}</th><th scope=\"col\">%</th></tr>",
                        escape(&series_name)
                    );
                    for (index, value, weight) in slices {
                        let cat = categories.get(index).map_or("", String::as_str);
                        let _ = writeln!(
                            html.out,
                            "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td></tr>",
                            escape(cat),
                            escape(&format_value(value)),
                            escape(&format_chart_share_in(weight, total, marks))
                        );
                    }
                    html.out.push_str("</table>\n");
                    return;
                }
            }
            if let Some(t) = &title {
                let _ = writeln!(html.out, "<h3>{}</h3>", escape(t));
            }
            return;
        }
        let series_slice = series
            .get(..series.len().min(CHART_MAX_SERIES))
            .unwrap_or_default();
        let value_axis = value_axis_title
            .as_deref()
            .map(label)
            .filter(|t| !t.is_empty());
        let caption = match (title.as_deref(), value_axis.as_deref()) {
            (Some(t), Some(v)) => Some(format!("{t} ({v})")),
            (Some(t), None) => Some(t.to_owned()),
            (None, Some(v)) => Some(v.to_owned()),
            (None, None) => None,
        };
        if categories.is_empty() && series_slice.is_empty() {
            if let Some(cap) = &caption {
                let _ = writeln!(html.out, "<h3>{}</h3>", escape(cap));
            }
            return;
        }
        let cat_head = category_axis_title
            .as_deref()
            .map(label)
            .unwrap_or_default();
        html.out.push_str("<table border=\"1\">\n");
        if let Some(cap) = &caption {
            let _ = writeln!(html.out, "<caption>{}</caption>", escape(cap));
        }
        let _ = write!(html.out, "<tr><th scope=\"col\">{}</th>", escape(&cat_head));
        for s in series_slice {
            let _ = write!(
                html.out,
                "<th scope=\"col\">{}</th>",
                escape(&label(&s.name))
            );
        }
        html.out.push_str("</tr>\n");
        for (index, category) in categories.iter().enumerate() {
            let _ = write!(html.out, "<tr><th scope=\"row\">{}</th>", escape(category));
            for s in series_slice {
                let cell = s
                    .values
                    .get(index)
                    .copied()
                    .flatten()
                    .filter(|v| v.is_finite())
                    .map(format_value)
                    .unwrap_or_default();
                let _ = write!(html.out, "<td>{}</td>", escape(&cell));
            }
            html.out.push_str("</tr>\n");
        }
        html.out.push_str("</table>\n");
    }

    /// Pack the primary and additional caption tracks of a sound or video clip.
    fn pack_captions(
        &mut self,
        object: &Object,
        base: &str,
        uses: &mut BTreeSet<usize>,
    ) -> Vec<CaptionEntry> {
        let mut out = Vec::new();
        if let Some(src) = object.kind.captions()
            && let Some(at) = self.file(src, base, uses)
        {
            let lang = self.captions_language().unwrap_or_else(|| "en".to_owned());
            out.push(CaptionEntry {
                src: at,
                srclang: lang.clone(),
                label: lang,
            });
        }
        for track in object.kind.caption_tracks() {
            if let Some(at) = self.file(&track.src, base, uses) {
                let lang = normalize_language_tag(&track.language)
                    .unwrap_or_else(|| track.language.clone());
                let label = if !track.name.trim().is_empty() {
                    track.name.trim().to_owned()
                } else {
                    language_own_name(&lang).map_or_else(|| lang.clone(), str::to_owned)
                };
                out.push(CaptionEntry {
                    src: at,
                    srclang: lang,
                    label,
                });
            }
        }
        out
    }

    /// Whether the picture was found and written.
    fn picture(&mut self, html: &mut Html, base: &str, src: &str, alt: &str) -> bool {
        let Some(at) = self.file(src, base, &mut html.uses) else {
            return false;
        };
        let _ = writeln!(
            html.out,
            "<p><img src=\"{}\" alt=\"{}\" style=\"max-width:100%\"></p>",
            escape(&at),
            escape(alt)
        );
        true
    }

    /// Sound, or video with its optional poster, its caption tracks and controls.
    fn playable(
        &self,
        html: &mut Html,
        base: &str,
        at: &str,
        poster: Option<Option<&str>>,
        tracks: &[CaptionEntry],
        name: Option<&str>,
    ) {
        let at = escape(at);
        let (tag, extra) = match poster {
            Some(poster) => (
                "video",
                poster
                    .map(|p| format!(" poster=\"{}\"", escape(p)))
                    .unwrap_or_default(),
            ),
            None => ("audio", String::new()),
        };
        let mut track_html = String::new();
        for track in tracks {
            let _ = write!(
                track_html,
                "<track kind=\"captions\" src=\"{}\" srclang=\"{}\" label=\"{}\">",
                escape(&track.src),
                escape(&track.srclang),
                escape(&track.label)
            );
        }
        let label = name
            .map(|n| format!(" aria-label=\"{}\"", escape(n)))
            .unwrap_or_default();
        let player = format!(
            "<{tag} controls src=\"{at}\"{extra}{label} style=\"max-width:100%\">{track_html}</{tag}>"
        );
        let link = format!(
            "<a href=\"{at}\" target=\"_blank\">{}</a>",
            escape(self.course.chrome_string("play"))
        );
        // In a quiz, some systems find the files of links and pictures only, and make a player
        // of a link themselves. A video keeps its player too, for the captions.
        let _ = match (base == FILE_BASE, tag) {
            (true, "audio") => writeln!(html.out, "<p>{link}</p>"),
            (true, _) => writeln!(html.out, "<p>{player}<br>{link}</p>"),
            _ => writeln!(html.out, "<p>{player}</p>"),
        };
    }

    /// What is said in a clip: its captions, else its saved transcript.
    fn said_in(&self, html: &mut Html, place: &Place<'_>, object: &Object, captions: Option<&str>) {
        let captions = captions
            .and_then(|src| self.source.get(format!("media/{src}").as_str()))
            .and_then(|bytes| coursecraft_media::parse_webvtt(bytes).ok())
            .map(|cues| {
                cues.iter()
                    .map(|cue| cue.text.trim())
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|text| !text.is_empty());
        let key = (place.slide.id.clone(), object.id.clone());
        if let Some(words) = captions.or_else(|| self.spoken.get(&key).cloned()) {
            self.transcript(html, &words);
        }
    }

    // -------------------------------------------------------------- questions

    /// What a layer shows, as feedback.
    fn feedback(
        &mut self,
        quiz: &mut Quiz,
        slide: &'a Slide,
        layer: Option<&String>,
    ) -> Option<String> {
        let id = layer?;
        let layer: &Layer = slide.layers.iter().find(|l| &l.id == id)?;
        let place = Place {
            slide,
            base: FILE_BASE,
            without: HashSet::new(),
            said: Vec::new(),
        };
        let mut html = Html::default();
        self.objects(&mut html, &place, &layer.objects);
        quiz.uses.append(&mut html.uses);
        Some(html.out).filter(|h| !h.is_empty())
    }

    /// The text of an object on `slide`, with variables expanded, when non-empty.
    fn object_words(&self, slide: &Slide, id: &str) -> Option<String> {
        let object = slide.objects.iter().find(|o| o.id == id)?;
        let text = self.said(&object_text(object));
        (!text.trim().is_empty()).then_some(text)
    }

    /// The words of an answer: its object's text, else its own text, its object's label,
    /// its picture's alt, or a number.
    fn choice_text(&self, slide: &Slide, choice: &Choice, index: usize) -> String {
        if let Some(text) = choice
            .object
            .as_deref()
            .and_then(|id| self.object_words(slide, id))
        {
            return text;
        }
        let own = self.said(&choice.text);
        if !own.trim().is_empty() {
            return own;
        }
        let object = choice.object.as_deref().map(|id| self.label(slide, id));
        let picture = choice.picture.as_ref().map(|p| p.alt.clone());
        object
            .into_iter()
            .chain(picture)
            .find(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("{}.", index + 1))
    }

    /// Show an answer's picture beside the question, named as the answer is.
    fn choice_picture(&mut self, html: &mut Html, base: &str, choice: &Choice) -> bool {
        match &choice.picture {
            Some(picture) => self.picture(html, base, &picture.src, &picture.alt),
            None => false,
        }
    }

    /// What an object is called in a question: its text, its description, or its name.
    fn label(&self, slide: &Slide, id: &str) -> String {
        let Some(object) = slide.objects.iter().find(|o| o.id == id) else {
            return id.to_owned();
        };
        let alt = match &object.kind {
            ObjectKind::Image { alt, .. } => alt.clone(),
            _ => String::new(),
        };
        [
            self.said(&object_text(object)),
            object.description.clone().unwrap_or_default(),
            alt,
            object.name.clone(),
        ]
        .into_iter()
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| id.to_owned())
    }

    /// Add a question, as as many as the cartridge needs to ask it.
    fn question(&mut self, quiz: &mut Quiz, slide: &'a Slide, q: &'a Question) {
        let title = or_else_name(&slide.title, "Question");
        let prompt = q
            .prompt_object
            .as_deref()
            .and_then(|id| self.object_words(slide, id))
            .unwrap_or_else(|| {
                let own = self.said(&q.prompt);
                if own.trim().is_empty()
                    && let Some(id) = &q.prompt_object
                {
                    self.label(slide, id)
                } else {
                    own
                }
            });
        let mut place = Place {
            slide,
            base: FILE_BASE,
            without: HashSet::new(),
            said: vec![title.clone(), prompt.clone()],
        };
        let is_image = |id: &str| {
            slide
                .objects
                .iter()
                .any(|o| o.id == id && matches!(o.kind, ObjectKind::Image { .. }))
        };
        // The question's own objects are asked, not shown: they would give the answer away.
        // Pictures stay in the stem because plain-text response labels cannot show them.
        place
            .without
            .extend(q.prompt_object.as_deref().filter(|id| !is_image(id)));
        place
            .without
            .extend(q.input_object.iter().map(String::as_str));
        place.without.extend(
            q.choices
                .iter()
                .filter_map(|c| c.object.as_deref())
                .filter(|id| !is_image(id)),
        );
        if q.kind == QuestionKind::DragDrop {
            // A picture to drag stays: its name alone may not say enough.
            let asked = q
                .drag_items
                .iter()
                .map(|d| d.item.as_str())
                .chain(q.drop_targets.iter().map(String::as_str))
                .filter(|id| !is_image(id));
            place.without.extend(asked);
        }
        let mut stem = Html::default();
        self.objects(&mut stem, &place, &slide.objects);
        // Layers that are not feedback stay out: a hint or a solution would be read with the
        // question.
        for choice in &q.choices {
            self.choice_picture(&mut stem, FILE_BASE, choice);
        }
        self.notes(&mut stem, slide);
        quiz.uses.append(&mut stem.uses);
        let right = self.feedback(quiz, slide, q.correct_layer.as_ref());
        let wrong = self.feedback(quiz, slide, q.incorrect_layer.as_ref());

        // Practice questions are asked, and count for nothing.
        let points = if q.practice {
            0.0
        } else {
            f64::from(q.max_points())
        };
        let parts = self.parts(slide, q);
        let answers: usize = parts.as_ref().map_or(0, |p| {
            p.answers.iter().map(|a| a.len() + AROUND_CHOICE).sum()
        });
        let count = parts.as_ref().map_or(1, |p| p.asks.len());
        let each = stem.out.len()
            + prompt.len()
            + answers
            + AROUND_CHOICE
            + right.as_ref().map_or(0, String::len)
            + wrong.as_ref().map_or(0, String::len);
        self.asked = self.asked.saturating_add(count.saturating_mul(each));
        if self.asked > MAX_QUIZ_BYTES {
            return;
        }
        let item = |title: String, profile, prompt: &str, points| Item {
            title,
            profile,
            prompt: format!("{}{}", stem.out, paragraphs(prompt)),
            choices: Vec::new(),
            accepted: Vec::new(),
            case_sensitive: false,
            points,
            right: right.clone(),
            wrong: wrong.clone(),
        };
        if let Some(parts) = parts {
            let of = parts.asks.len();
            for (i, (about, answer)) in parts.asks.iter().enumerate() {
                let words = [prompt.as_str(), about.as_str()]
                    .into_iter()
                    .filter(|p| !p.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let name = if of > 1 {
                    format!("{title} ({}/{of})", i + 1)
                } else {
                    title.clone()
                };
                let mut one = item(name, "multiple_choice", &words, points / of.max(1) as f64);
                one.choices = parts
                    .answers
                    .iter()
                    .map(|text| Answer {
                        text: text.clone(),
                        correct: text == answer,
                        feedback: None,
                    })
                    .collect();
                quiz.items.push(one);
            }
            return;
        }
        let one = match q.kind {
            QuestionKind::FillIn => {
                // The plain typed question never minds capitals.
                let profile = if q.case_sensitive {
                    "pattern_match"
                } else {
                    "fib"
                };
                let mut one = item(title, profile, &prompt, points);
                one.case_sensitive = q.case_sensitive;
                one.accepted = q
                    .accepted
                    .iter()
                    .map(|a| a.trim().to_owned())
                    .filter(|a| !a.is_empty())
                    .collect();
                one
            }
            QuestionKind::Numeric => {
                let mut one = item(title, "fib", &prompt, points);
                for answer in &q.numeric_answers {
                    let value = format_numeric_value(answer.value);
                    if value.contains('.')
                        && language_uses_decimal_comma(self.course.slides_language())
                    {
                        one.accepted.push(value.replace('.', ","));
                    }
                    one.accepted.push(value);
                }
                one
            }
            _ => {
                let mut choices = Vec::with_capacity(q.choices.len());
                for (i, choice) in q.choices.iter().enumerate() {
                    // Many answers can show the same layer, with all that is on it.
                    let feedback = self.feedback(quiz, slide, choice.feedback_layer.as_ref());
                    let text = self.choice_text(slide, choice, i);
                    let size = AROUND_CHOICE
                        .saturating_add(text.len())
                        .saturating_add(feedback.as_ref().map_or(0, String::len));
                    self.asked = self.asked.saturating_add(size);
                    if self.asked > MAX_QUIZ_BYTES {
                        return;
                    }
                    choices.push(Answer {
                        text,
                        correct: choice.correct,
                        feedback,
                    });
                }
                let profile = match q.kind {
                    QuestionKind::MultipleResponse => "multiple_response",
                    _ if is_true_false(&choices) => "true_false",
                    _ => "multiple_choice",
                };
                if profile == "true_false" {
                    // `true` first, as its fixed names go.
                    choices.sort_by_key(|c| !is_word(&c.text, "true"));
                }
                let mut one = item(title, profile, &prompt, points);
                one.choices = choices;
                one
            }
        };
        quiz.items.push(one);
    }

    /// How a question the profile has no form for is asked in parts, or `None` for the others.
    /// The answers are sorted and distinct, so neither their order nor a repeat gives any away.
    fn parts(&self, slide: &Slide, q: &Question) -> Option<Parts> {
        let mut answers = BTreeSet::new();
        let mut asks = Vec::new();
        match q.kind {
            QuestionKind::Matching => {
                for pair in &q.pairs {
                    let right = self.said(&pair.right);
                    answers.insert(right.clone());
                    asks.push((self.said(&pair.left), right));
                }
            }
            QuestionKind::Sequence => {
                for (i, choice) in q.choices.iter().enumerate() {
                    let text = self.choice_text(slide, choice, i);
                    answers.insert(text.clone());
                    asks.push((format!("{}.", i + 1), text));
                }
            }
            QuestionKind::DragDrop => {
                let targets = q
                    .drop_targets
                    .iter()
                    .chain(q.drag_items.iter().filter_map(|d| d.target.as_ref()));
                answers.extend(targets.map(|id| self.label(slide, id)));
                for item in &q.drag_items {
                    // An item that belongs nowhere has no right answer to pick.
                    if let Some(target) = &item.target {
                        asks.push((self.label(slide, &item.item), self.label(slide, target)));
                    }
                }
            }
            QuestionKind::WordBank => {
                let segments = word_bank_segments(&q.word_bank_text).unwrap_or_default();
                answers.extend(q.word_bank_words().into_iter().filter(|w| !w.is_empty()));
                let blanks = segments
                    .iter()
                    .filter(|s| matches!(s, WordBankSegment::Blank(_)))
                    .count();
                for asked in 0..blanks {
                    let mut text = String::new();
                    let mut answer = String::new();
                    let mut blank = 0;
                    for segment in &segments {
                        match segment {
                            WordBankSegment::Text(t) => text.push_str(&self.said(t)),
                            WordBankSegment::Blank(word) => {
                                if blank == asked {
                                    answer.clone_from(word);
                                    text.push_str("[ ? ]");
                                } else {
                                    text.push_str("_____");
                                }
                                blank += 1;
                            }
                        }
                    }
                    asks.push((text, answer));
                }
            }
            _ => return None,
        }
        Some(Parts {
            answers: answers.into_iter().collect(),
            asks,
        })
    }

    /// Write a quiz's file and give its line in the module.
    fn quiz(&mut self, n: usize, title: &str, quiz: &Quiz) -> Result<String, PublishError> {
        let points: Vec<f64> = quiz.items.iter().map(|i| i.points).collect();
        let mut out = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<questestinterop xmlns="http://www.imsglobal.org/xsd/ims_qtiasiv1p2" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.imsglobal.org/xsd/ims_qtiasiv1p2 http://www.imsglobal.org/profile/cc/ccv1p1/ccv1p1_qtiasiv1p2p1_v1p0.xsd">
  <assessment ident="quiz_{n}" title="{}">
    <qtimetadata>{}{}{}{}</qtimetadata>
    <section ident="section_{n}">
"#,
            escape(title),
            field("cc_profile", "cc.exam.v0p1"),
            field("qmd_assessmenttype", "Examination"),
            field("qmd_scoretype", "Percentage"),
            // A course counts attempts per question, a cartridge per quiz.
            field("cc_maxattempts", "unlimited"),
        );
        for (i, (item, weight)) in quiz.items.iter().zip(weights(&points)).enumerate() {
            item.write(&mut out, &format!("quiz_{n}_question_{}", i + 1), weight);
            if self.written.saturating_add(out.len()) > MAX_QUIZ_BYTES {
                return Err(too_large());
            }
        }
        out.push_str("    </section>\n  </assessment>\n</questestinterop>\n");
        self.written = self.written.saturating_add(out.len());
        let path = format!("quiz{n}/assessment.xml");
        let id = format!("quiz_{n}");
        self.resource(&id, QUIZ_TYPE, &path, &quiz.uses);
        self.files.push(PackageFile {
            path,
            bytes: Arc::from(out.into_bytes()),
        });
        Ok(leaf(&id, title))
    }
}

struct CaptionEntry {
    src: String,
    srclang: String,
    label: String,
}

struct Parts {
    answers: Vec<String>,
    /// What each part asks, and its answer.
    asks: Vec<(String, String)>,
}

fn is_word(text: &str, word: &str) -> bool {
    text.trim().eq_ignore_ascii_case(word)
}

/// Whether the answers are the plain words True and False. Others are asked as a choice of
/// two, because an LMS shows a true or false question in words of its own.
fn is_true_false(choices: &[Answer]) -> bool {
    let has = |word| choices.iter().any(|c| is_word(&c.text, word));
    choices.len() == 2
        && choices.iter().filter(|c| c.correct).count() == 1
        && has("true")
        && has("false")
}

impl Item {
    fn write(&self, out: &mut String, id: &str, weight: u32) {
        let _ = write!(
            out,
            "      <item ident=\"{id}\" title=\"{}\">\n        <itemmetadata><qtimetadata>{}{}</qtimetadata></itemmetadata>\n        <presentation>\n          {}\n",
            escape(&self.title),
            field("cc_profile", &format!("cc.{}.v0p1", self.profile)),
            field("cc_weighting", &weight.to_string()),
            material("text/html", &self.prompt),
        );
        // Some systems go by these names, and refuse the cartridge without them.
        let name = |i: usize| match (self.profile, i) {
            ("true_false", 0) => "true".to_owned(),
            ("true_false", _) => "false".to_owned(),
            _ => format!("answer_{}", i + 1),
        };
        if self.choices.is_empty() {
            out.push_str("          <response_str ident=\"response_1\" rcardinality=\"Single\"><render_fib/></response_str>\n");
        } else {
            let how = if self.profile == "multiple_response" {
                "Multiple"
            } else {
                "Single"
            };
            let _ = writeln!(
                out,
                "          <response_lid ident=\"response_1\" rcardinality=\"{how}\"><render_choice>"
            );
            for (i, choice) in self.choices.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "            <response_label ident=\"{}\">{}</response_label>",
                    name(i),
                    material("text/plain", &choice.text)
                );
            }
            out.push_str("          </render_choice></response_lid>\n");
        }
        out.push_str("        </presentation>\n        <resprocessing>\n          <outcomes><decvar varname=\"SCORE\" vartype=\"Decimal\" minvalue=\"0\" maxvalue=\"100\"/></outcomes>\n");
        self.write_rules(out, name);
        out.push_str("      </item>\n");
    }

    /// What each answer scores and is told, then the words of the feedback.
    fn write_rules(&self, out: &mut String, name: impl Fn(usize) -> String) {
        const RIGHT: &str = "<setvar action=\"Set\" varname=\"SCORE\">100</setvar>";
        let equal = |i: usize| format!("<varequal respident=\"response_1\">{}</varequal>", name(i));
        let several = self.profile == "multiple_response";
        let mut feedback = String::new();
        let mut say = |id: &str, html: &str| {
            // Some systems find the words only inside a `flow_mat`.
            let _ = writeln!(
                feedback,
                "        <itemfeedback ident=\"{id}\"><flow_mat>{}</flow_mat></itemfeedback>",
                material("text/html", html)
            );
            format!("<displayfeedback feedbacktype=\"Response\" linkrefid=\"{id}\"/>")
        };
        let mut rule = |goes_on: &str, when: &str, then: &str| {
            let _ = writeln!(
                out,
                "          <respcondition continue=\"{goes_on}\"><conditionvar>{when}</conditionvar>{then}</respcondition>"
            );
        };
        let praise = self
            .right
            .as_ref()
            .map(|f| say("correct_fb", f))
            .unwrap_or_default();
        let general = self
            .wrong
            .as_ref()
            .map(|f| say("general_incorrect_fb", f))
            .unwrap_or_default();
        if !self.choices.is_empty() && !several {
            // A rule for each answer with everything said to it: its own feedback, else the
            // question's. Some systems look no further than the rule that names the answer.
            for (i, choice) in self.choices.iter().enumerate() {
                let own = choice
                    .feedback
                    .as_ref()
                    .map(|f| say(&format!("answer_{}_fb", i + 1), f));
                match (choice.correct, own) {
                    (true, own) => rule(
                        "No",
                        &equal(i),
                        &format!("{RIGHT}{}", own.as_ref().unwrap_or(&praise)),
                    ),
                    (false, Some(own)) => rule("No", &equal(i), &own),
                    (false, None) if !general.is_empty() => rule("No", &equal(i), &general),
                    (false, None) => {}
                }
            }
        } else {
            // The order is the profile's: each answer's own feedback, then what is right.
            for (i, choice) in self.choices.iter().enumerate() {
                if let Some(f) = &choice.feedback {
                    let shown = say(&format!("answer_{}_fb", i + 1), f);
                    rule("Yes", &equal(i), &shown);
                }
            }
            let right = if several {
                // `case`, by which some systems know the right answers.
                let each = self.choices.iter().enumerate().map(|(i, c)| {
                    if c.correct {
                        format!(
                            "<varequal respident=\"response_1\" case=\"Yes\">{}</varequal>",
                            name(i)
                        )
                    } else {
                        format!("<not>{}</not>", equal(i))
                    }
                });
                format!("<and>{}</and>", each.collect::<String>())
            } else {
                let case = if self.case_sensitive { "Yes" } else { "No" };
                self.accepted
                    .iter()
                    .map(|a| {
                        format!(
                            "<varequal respident=\"response_1\" case=\"{case}\">{}</varequal>",
                            escape(a)
                        )
                    })
                    .collect::<String>()
            };
            rule("No", &right, &format!("{RIGHT}{praise}"));
        }
        if !general.is_empty() {
            rule("No", "<other/>", &general);
        }
        let _ = write!(out, "        </resprocessing>\n{feedback}");
    }
}

// ------------------------------------------------------------------ text

/// The plain text of an object, as authored.
fn object_text(object: &Object) -> String {
    match &object.kind {
        ObjectKind::Text { text, runs, .. } => plain_text(text, runs),
        ObjectKind::Shape {
            text: Some(text), ..
        } => plain_text(&text.text, &text.runs),
        ObjectKind::Path { path } => path
            .text
            .as_ref()
            .map(|text| plain_text(&text.text, &text.runs))
            .unwrap_or_default(),
        ObjectKind::Marker {
            title, body, runs, ..
        } => format!("{title}\n{}", plain_text(body, runs)),
        ObjectKind::Button { label, .. } => label.clone(),
        _ => String::new(),
    }
}

/// The formatted runs of an object.
fn object_runs(object: &Object) -> &[TextRun] {
    match &object.kind {
        ObjectKind::Text { runs, .. } | ObjectKind::Marker { runs, .. } => runs,
        ObjectKind::Shape {
            text: Some(text), ..
        } => &text.runs,
        ObjectKind::Path { path } => match &path.text {
            Some(text) => &text.runs,
            None => &[],
        },
        _ => &[],
    }
}

fn styled(text: &str, run: &TextRun) -> String {
    let mut out = escape(text);
    let bold = run.bold == Some(true) || run.weight.is_some_and(|w| w >= 600);
    let marks = [
        (bold, "strong"),
        (run.italic == Some(true), "em"),
        (run.underline == Some(true), "u"),
        (run.strikethrough == Some(true), "s"),
        (run.baseline == Some(Baseline::Superscript), "sup"),
        (run.baseline == Some(Baseline::Subscript), "sub"),
    ];
    for (_, tag) in marks.into_iter().filter(|(on, _)| *on) {
        out = format!("<{tag}>{out}</{tag}>");
    }
    match &run.link {
        Some(Link::Url { url }) if is_valid_link_url(url) => {
            format!(
                "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{out}</a>",
                escape(url)
            )
        }
        _ => out,
    }
}

/// A line with one link. `at` is a checked address or a file of the cartridge.
fn link_line(at: &str, label: &str) -> String {
    let label = if label.trim().is_empty() { at } else { label };
    format!(
        "<p><a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a></p>\n",
        escape(at),
        escape(label.trim())
    )
}

/// A line of a module.
fn leaf(id: &str, title: &str) -> String {
    format!(
        "          <item identifier=\"item_{id}\" identifierref=\"{id}\"><title>{}</title></item>\n",
        escape(title)
    )
}

fn field(label: &str, entry: &str) -> String {
    format!(
        "<qtimetadatafield><fieldlabel>{label}</fieldlabel><fieldentry>{}</fieldentry></qtimetadatafield>",
        escape(entry)
    )
}

fn material(kind: &str, text: &str) -> String {
    // The profile wants the words in CDATA, which `]]>` would end early.
    format!(
        "<material><mattext texttype=\"{kind}\"><![CDATA[{}]]></mattext></material>",
        clean(text).replace("]]>", "]]]]><![CDATA[>")
    )
}

/// Plain words as paragraphs, a blank line between two.
fn paragraphs(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p>{}</p>\n", escape(p).replace('\n', "<br>")))
        .collect()
}

/// `text` without the characters XML cannot hold.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| {
            matches!(*c, '\t' | '\n' | '\r')
                || (*c >= ' ' && !matches!(*c, '\u{7f}'..='\u{9f}' | '\u{fffe}' | '\u{ffff}'))
        })
        .collect()
}

/// `text` for the inside of an element or a quoted attribute, in HTML or XML.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in clean(text).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The points as the whole numbers a cartridge takes. A quiz is scored in percent, so what
/// counts is their proportion: it is kept exactly when some multiple of the points is whole,
/// else as closely as the numbers allow.
fn weights(points: &[f64]) -> Vec<u32> {
    let most = points.iter().copied().fold(0.0, f64::max);
    if most <= 0.0 {
        return vec![0; points.len()];
    }
    let whole = |by: f64| {
        points
            .iter()
            .all(|p| (p * by - (p * by).round()).abs() < 1e-6)
    };
    let by = (1..=99)
        .map(f64::from)
        .take_while(|by| most * by <= MAX_WEIGHT)
        .find(|by| whole(*by))
        .unwrap_or(MAX_WEIGHT / most);
    points
        .iter()
        .map(|p| {
            if *p > 0.0 {
                (p * by).round().clamp(1.0, MAX_WEIGHT) as u32
            } else {
                0
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "cartridge_tests.rs"]
mod tests;
