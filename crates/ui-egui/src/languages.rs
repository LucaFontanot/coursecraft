//! The languages of a course: the Languages window, the language the canvas
//! shows, and translating the texts of an object on the canvas.

use std::collections::BTreeMap;
use std::sync::Arc;

use coursecraft_course::{
    Course, CourseLanguage, MediaRole, ObjectKind, Slide, apply_caption_parts,
    is_language_tag_valid, known_languages, language_own_name, same_language_tag,
};
use coursecraft_format::languages::{
    LanguageText, TextState, component_text_prefix, course_for_language_file,
    course_for_language_package, course_in_language, editable_text, first_language_problem,
    from_editable, language_media, language_problem, language_texts, plain_text,
};
use coursecraft_render::{CONTROL_COMPACT, SlideTransform};
use egui::{Button, Label, Rect, RichText, ScrollArea, TextEdit, Ui, pos2, vec2};
use serde_json::json;

use crate::dialog::{self, Actions, Dialog};
use crate::i18n::{format_integer, translate_with};
use crate::{Editor, EditorRequest};

/// Height of one text of the list: its place, the main text and the field.
const TEXT_ROW: f32 = 76.0;
const FIELD_HEIGHT: f32 = 44.0;
const FILE_ROW: f32 = 34.0;

/// What the window lists for the chosen language.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LanguagesList {
    /// Texts that show the main language.
    #[default]
    ToTranslate,
    AllTexts,
    Files,
}

/// The texts being translated on the canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanvasTranslation {
    slide: String,
    object: String,
    /// The texts whose ids start with this.
    prefix: String,
    /// The pass it opened in: the press that opened it does not close it.
    pass: u64,
}

#[derive(Debug)]
struct ShownCourse {
    revision: u64,
    tag: String,
    course: Arc<Course>,
}

#[derive(Debug)]
struct ShownTexts {
    revision: u64,
    tag: String,
    texts: Arc<Vec<LanguageText>>,
}

/// State of the languages of the open course.
#[derive(Debug, Default)]
pub struct LanguagesUi {
    /// Whether the Languages window is open.
    pub open: bool,
    /// The further language chosen in the window.
    pub chosen: Option<String>,
    /// What the window lists.
    pub list: LanguagesList,
    /// The further language the canvas shows; `None` for the main one.
    canvas: Option<String>,
    pub(crate) translating: Option<CanvasTranslation>,
    adding: bool,
    new_tag: String,
    name: Option<String>,
    confirm_remove: bool,
    /// Typed texts not stored yet, by text id.
    drafts: BTreeMap<String, String>,
    /// Why a typed text could not be stored, by text id.
    problems: BTreeMap<String, String>,
    /// A refused text already kept its field open once.
    warned: bool,
    shown_course: Option<ShownCourse>,
    shown_texts: Option<ShownTexts>,
}

impl LanguagesUi {
    /// The further language the canvas shows, while the course has it.
    #[must_use]
    pub fn canvas_language<'a>(&self, course: &'a Course) -> Option<&'a str> {
        let language = course.course_language(self.canvas.as_deref()?)?;
        Some(&language.tag)
    }

    /// The course as the canvas draws it, when that is not the main language.
    pub(crate) fn canvas_course(&mut self, course: &Course, revision: u64) -> Option<Arc<Course>> {
        let tag = self.canvas_language(course)?;
        if let Some(shown) = &self.shown_course
            && shown.revision == revision
            && shown.tag == tag
        {
            return Some(Arc::clone(&shown.course));
        }
        let shown = Arc::new(course_in_language(course, tag)?);
        self.shown_course = Some(ShownCourse {
            revision,
            tag: tag.to_owned(),
            course: Arc::clone(&shown),
        });
        Some(shown)
    }

    fn texts(&mut self, course: &Course, revision: u64, tag: &str) -> Arc<Vec<LanguageText>> {
        if let Some(shown) = &self.shown_texts
            && shown.revision == revision
            && shown.tag == tag
        {
            return Arc::clone(&shown.texts);
        }
        let texts = Arc::new(language_texts(course, tag).unwrap_or_default());
        self.shown_texts = Some(ShownTexts {
            revision,
            tag: tag.to_owned(),
            texts: Arc::clone(&texts),
        });
        texts
    }
}

/// The dragged slide (new frames, main texts) with the texts of `shown`.
pub(crate) fn dragged_with_texts(dragged: &Slide, shown: &Slide) -> Slide {
    let mut out = dragged.clone();
    let base = out.objects.iter_mut();
    let layers = out
        .layers
        .iter_mut()
        .flat_map(|layer| layer.objects.iter_mut());
    for object in base.chain(layers) {
        let Some((translated, _)) = shown.object(&object.id) else {
            continue;
        };
        match (&mut object.kind, &translated.kind) {
            (ObjectKind::Shape { text, .. }, ObjectKind::Shape { text: new, .. }) => {
                text.clone_from(new);
            }
            (
                kind @ (ObjectKind::Text { .. }
                | ObjectKind::Button { .. }
                | ObjectKind::Table { .. }),
                new,
            ) => kind.clone_from(new),
            _ => {}
        }
    }
    out
}

/// Something the window or the canvas asks for, done once the frame is drawn.
enum Edit {
    Text {
        id: String,
        typed: String,
    },
    /// Keep a translation whose main text changed.
    StillRight {
        id: String,
        text: String,
    },
    File {
        slot: String,
        src: Option<String>,
    },
    /// Show another language in the window, once what is typed is stored.
    Choose(String),
    Add(String),
    Rename(String),
    Remove,
    ShowOnCanvas(Option<String>),
}

/// Shown in the empty tag field; a tag is the same in every language.
const TAG_EXAMPLE: &str = "fr-CA";

impl Editor {
    /// Open the translations window.
    pub fn open_translations(&mut self) {
        self.flush_pending_edits();
        self.ui.languages.open = true;
    }

    /// Show the canvas, and Preview, in one of the course's further languages;
    /// `None` for the main one.
    pub fn show_canvas_language(&mut self, tag: Option<&str>) {
        self.flush_pending_edits();
        let tag = tag
            .and_then(|tag| self.session.course.course_language(tag))
            .map(|language| language.tag.clone());
        if self.ui.languages.canvas == tag {
            return;
        }
        close_translation(self);
        self.ui.languages.canvas = tag;
        // The revision is the same, and the texts are not.
        self.ui.canvas_compose_cache = crate::ui_state::CanvasComposeCache::default();
    }

    /// The course as the canvas and Preview show it.
    pub(crate) fn shown_course(&self) -> std::borrow::Cow<'_, Course> {
        let course = &self.session.course;
        self.ui
            .languages
            .canvas_language(course)
            .and_then(|tag| course_in_language(course, tag))
            .map_or_else(|| with_caption_parts(course), std::borrow::Cow::Owned)
    }
}

/// The course in its main language, with the caption tracks learners get.
fn with_caption_parts(course: &Course) -> std::borrow::Cow<'_, Course> {
    if !course.languages.iter().any(CourseLanguage::changes_tracks) {
        return std::borrow::Cow::Borrowed(course);
    }
    let mut shown = course.clone();
    apply_caption_parts(&mut shown);
    std::borrow::Cow::Owned(shown)
}

impl Editor {
    /// The part of the course to publish, in the language chosen in the
    /// Publish dialog, or in all of them. A further language by itself has a
    /// course id of its own.
    ///
    /// # Errors
    /// When the scene or slide is gone, or the course would not play in a
    /// language that goes into the package.
    pub fn course_to_publish(
        &self,
        scope: &coursecraft_course::PublishScope,
    ) -> Result<Course, String> {
        self.course_for(scope, true)
    }

    /// [`Editor::course_to_publish`] for a file in one language, a video or a
    /// document: the chosen language, else the main one.
    ///
    /// # Errors
    /// As for [`Editor::course_to_publish`], for that language alone.
    pub fn course_to_export(
        &self,
        scope: &coursecraft_course::PublishScope,
    ) -> Result<Course, String> {
        self.course_for(scope, false)
    }

    fn course_for(
        &self,
        scope: &coursecraft_course::PublishScope,
        holds_all: bool,
    ) -> Result<Course, String> {
        let course = self.session.course.scoped_for_publish(scope)?;
        let one = self.publish_language();
        // What is wrong in the main language is said by the publisher itself.
        if course.first_error().is_none() {
            let problem = match one {
                Some(tag) => language_problem(&course, tag),
                None if holds_all => first_language_problem(&course),
                None => None,
            };
            if let Some(problem) = problem {
                return Err(problem.to_string());
            }
        }
        if holds_all {
            let one = one.and_then(|tag| course_for_language_package(&course, tag));
            return Ok(one.unwrap_or(course));
        }
        // A video or a document is in one language: the chosen one, else the main.
        let tag = one.unwrap_or_else(|| self.session.course.main_language());
        Ok(course_for_language_file(&course, tag).unwrap_or(course))
    }

    /// The one language to publish, while the course has several.
    fn publish_language(&self) -> Option<&str> {
        let tag = self.ui.publish.language.as_deref()?;
        let choices = self.session.course.language_choices();
        let several = choices.len() > 1;
        choices
            .into_iter()
            .map(|(known, _)| known)
            .find(|known| several && same_language_tag(known, tag))
    }

    /// The name of the published file: the title, and the language when one was
    /// chosen, so the packages of a course do not replace each other.
    #[must_use]
    pub fn publish_file_title(&self, course: &Course) -> String {
        match self.publish_language() {
            Some(tag) => format!("{} {tag}", course.title),
            None => course.title.clone(),
        }
    }
}

/// The Publish dialog's language row. A course in one language has none.
pub(crate) fn publish_row(editor: &mut Editor, ui: &mut Ui, form: &dialog::Form, busy: bool) {
    use crate::publish::{PublishDestination, PublishStandard};
    let course = &editor.session.course;
    if !course.several_languages() {
        return;
    }
    let publish = &editor.ui.publish;
    let with_player = publish.standard != PublishStandard::Cartridge
        && matches!(
            publish.destination,
            PublishDestination::Lms | PublishDestination::Web | PublishDestination::Review
        );
    let choices = course.language_choices();
    let main = choices.first().map_or("", |(_, name)| *name);
    let all = if with_player {
        crate::tl!("All, learners choose")
    } else {
        main
    };
    let chosen = editor.publish_language();
    let shown = chosen
        .and_then(|tag| choices.iter().find(|(known, _)| *known == tag))
        .map_or(all, |(_, name)| *name);
    let mut picked = None;
    form.row(ui, crate::tl!("Language"), |ui, _| {
        ui.add_enabled_ui(!busy, |ui| {
            crate::widgets::styled_combo(
                ui,
                "publish_language_combo",
                crate::widgets::COMBO_MIN_WIDTH,
            )
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui.selectable_label(chosen.is_none(), all).clicked() {
                    picked = Some(None);
                }
                for (tag, name) in choices.iter().skip(usize::from(!with_player)) {
                    if ui.selectable_label(chosen == Some(*tag), *name).clicked() {
                        picked = Some(Some((*tag).to_owned()));
                    }
                }
            });
        })
        .response
        .on_disabled_hover_text(crate::tl!("Wait for publishing to finish"));
    });
    if let Some(language) = picked {
        editor.ui.publish.language = language;
    }
}

fn apply(editor: &mut Editor, tag: &str, edit: Edit) {
    match edit {
        Edit::Text { id, typed } => store_text(editor, tag, &id, &typed),
        Edit::StillRight { id, text } => {
            editor.run(
                "language.set_text",
                json!({ "language": tag, "id": id, "text": text }),
            );
        }
        Edit::File { slot, src } => {
            editor.run(
                "language.set_file",
                json!({ "language": tag, "slot": slot, "src": src }),
            );
        }
        Edit::Choose(other) => {
            if may_close(editor, tag) {
                choose(&mut editor.ui.languages, Some(other));
            }
        }
        Edit::Add(added) => {
            // A text that is refused stays in its field, with its language.
            let stay = !may_close(editor, tag);
            if editor
                .run("language.add", json!({ "language": added }))
                .is_some()
            {
                let state = &mut editor.ui.languages;
                state.adding = false;
                state.new_tag.clear();
                if !stay {
                    choose(state, Some(added));
                }
            }
        }
        Edit::Rename(name) => {
            editor.run(
                "language.update",
                json!({ "language": tag, "name": name.trim() }),
            );
            editor.ui.languages.name = None;
        }
        Edit::Remove => {
            if editor
                .run("language.remove", json!({ "language": tag }))
                .is_some()
            {
                choose(&mut editor.ui.languages, None);
            }
        }
        Edit::ShowOnCanvas(tag) => editor.show_canvas_language(tag.as_deref()),
    }
}

fn choose(state: &mut LanguagesUi, tag: Option<String>) {
    state.chosen = tag;
    state.name = None;
    state.confirm_remove = false;
    state.drafts.clear();
    state.problems.clear();
}

/// The slide's title and its new translation, when the text is that of a title
/// box that reads like it. A title translated in other words keeps them.
fn title_too(
    course: &Course,
    texts: &[LanguageText],
    text: &LanguageText,
    typed: Option<&str>,
) -> Option<(String, Option<String>)> {
    let (slide_id, field) = text.id.strip_prefix("slide/")?.split_once('/')?;
    let object = field.strip_prefix("object/")?.strip_suffix("/text")?;
    let box_of_title = course.slide_title_object(course.play_slide(slide_id)?)?;
    if box_of_title.id != object {
        return None;
    }
    let id = format!("slide/{slide_id}/title");
    let title = texts.iter().find(|text| text.id == id)?;
    // A title has no line breaks; its box may.
    let words = |marked: &str| {
        let plain = plain_text(marked);
        plain.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let now = title
        .text
        .as_deref()
        .filter(|_| title.state == TextState::Translated)
        .map(words);
    let follows = now.is_none() || now == text.text.as_deref().map(words);
    let new = typed.map(words);
    if words(&text.source) != words(&title.source) || !follows || new == now {
        return None;
    }
    let new = new.map(|new| from_editable(&title.source, &new));
    Some((id, new))
}

/// Store one typed text. A refused one stays in its field with the reason.
fn store_text(editor: &mut Editor, tag: &str, id: &str, typed: &str) {
    let revision = editor.session.revision;
    let texts = editor
        .ui
        .course
        .languages
        .texts(&editor.session.course, revision, tag);
    let Some(text) = texts.iter().find(|text| text.id == id) else {
        editor.ui.languages.drafts.remove(id);
        return;
    };
    let typed = (!typed.trim().is_empty()).then(|| from_editable(&text.source, typed));
    if typed == text.text {
        editor.ui.languages.drafts.remove(id);
        editor.ui.languages.problems.remove(id);
        return;
    }
    let title = title_too(&editor.session.course, &texts, text, typed.as_deref());
    const SET: &str = "language.set_text";
    let own = json!({ "language": tag, "id": id, "text": typed });
    let stored = match title {
        None => editor.run(SET, own).is_some(),
        Some((title, text)) => {
            let title = json!({ "language": tag, "id": title, "text": text });
            let steps = [(SET.to_owned(), own), (SET.to_owned(), title)];
            editor
                .run_batch_named(Some("Translate text"), &steps)
                .is_some()
        }
    };
    if stored {
        editor.ui.languages.drafts.remove(id);
        editor.ui.languages.problems.remove(id);
    } else {
        let reason = editor
            .ui
            .last_error
            .as_ref()
            .map(|(message, _)| message.clone())
            .unwrap_or_default();
        editor.ui.languages.problems.insert(id.to_owned(), reason);
    }
}

/// Store every text still in its field.
fn store_drafts(editor: &mut Editor, tag: &str) {
    for (id, typed) in editor.ui.languages.drafts.clone() {
        store_text(editor, tag, &id, &typed);
    }
}

/// Store what is typed before its fields close. `false` the first time a text
/// is refused, so the author sees why; closing again drops it.
fn may_close(editor: &mut Editor, tag: &str) -> bool {
    store_drafts(editor, tag);
    let state = &mut editor.ui.languages;
    let refused = !state.problems.is_empty() && !state.warned;
    state.warned = refused;
    if !refused {
        state.drafts.clear();
        state.problems.clear();
    }
    !refused
}

fn state_label(state: TextState) -> Option<&'static str> {
    match state {
        TextState::Translated => None,
        TextState::Missing => Some("Not translated"),
        TextState::OutOfDate => Some("The main text changed"),
        TextState::Broken => Some("A placeholder or a blank is missing"),
    }
}

/// One text: its place and state, the main text, and the field.
fn text_row(
    ui: &mut Ui,
    state: &mut LanguagesUi,
    place: &str,
    text: &LanguageText,
    edits: &mut Vec<Edit>,
) {
    let p = coursecraft_render::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.add(Label::new(RichText::new(place).strong()).truncate());
        if let Some(label) = state_label(text.state) {
            ui.label(coursecraft_render::small(crate::tl!(label)).color(p.warning));
        }
        if text.state == TextState::OutOfDate
            && let Some(old) = &text.text
            && ui
                .small_button(crate::tl!("Still right"))
                .on_hover_text(crate::tl!(
                    "Keep this translation for the main text as it is now"
                ))
                .clicked()
        {
            edits.push(Edit::StillRight {
                id: text.id.clone(),
                text: old.clone(),
            });
        }
    });
    ui.horizontal(|ui| {
        let half = ((ui.available_width() - 12.0) / 2.0).max(80.0);
        let source = editable_text(&text.source, &text.source);
        ui.allocate_ui(vec2(half, FIELD_HEIGHT), |ui| {
            ui.set_width(half);
            ui.add(Label::new(RichText::new(&source).color(p.text_secondary)).truncate())
                .on_hover_text(&source);
        });
        let stored = text.text.as_deref().unwrap_or_default();
        let mut typed = state
            .drafts
            .get(&text.id)
            .cloned()
            .unwrap_or_else(|| editable_text(&text.source, stored));
        let field = crate::widgets::text_field_sized(
            ui,
            [half, FIELD_HEIGHT],
            TextEdit::multiline(&mut typed)
                .id_salt(("course_language_text", &text.id))
                .hint_text(crate::tl!("Translation")),
        );
        if field.changed() {
            state.problems.remove(&text.id);
            state.drafts.insert(text.id.clone(), typed.clone());
        }
        if field.lost_focus() && state.drafts.contains_key(&text.id) {
            edits.push(Edit::Text {
                id: text.id.clone(),
                typed,
            });
        }
        if let Some(problem) = state.problems.get(&text.id) {
            field.on_hover_text(RichText::new(problem).color(p.danger));
        }
    });
}

/// The Languages window, when open.
pub(crate) fn show_languages_window(
    editor: &mut Editor,
    ctx: &egui::Context,
    requests: &mut Vec<EditorRequest>,
) {
    if !editor.ui.languages.open {
        return;
    }
    let chosen = editor
        .ui
        .languages
        .chosen
        .as_deref()
        .and_then(|tag| editor.session.course.course_language(tag))
        .or_else(|| editor.session.course.languages.first())
        .map(|language| language.tag.clone());
    if chosen != editor.ui.languages.chosen {
        choose(&mut editor.ui.languages, chosen.clone());
    }
    let tag = chosen.unwrap_or_default();
    let mut open = true;
    let mut closed = false;
    let mut import_clicked = false;
    let mut ai_clicked = false;
    let mut edits = Vec::new();
    Dialog::new(
        crate::tl!("Languages"),
        egui::Id::unique(("coursecraft_dialog", "Languages")),
    )
    .open(&mut open)
    .width(dialog::DIALOG_LARGE)
    .height(dialog::DIALOG_LARGE_HEIGHT)
    .show_with_footer(ctx, |dialog| {
        dialog.body_unscrolled(|ui| {
            languages_row(editor, ui, &tag, &mut edits);
            if tag.is_empty() {
                return;
            }
            language_row(editor, ui, &tag, &mut edits);
            ui.separator();
            if editor.ui.languages.list == LanguagesList::Files {
                files_list(editor, ui, &tag, &mut edits);
            } else {
                texts_list(editor, ui, &tag, &mut edits);
            }
        });
        let ((export, import, ai), action) = dialog.actions_with(Actions::close(), |ui| {
            let ready = editor.file_ops_available;
            let why = crate::tl!("Opening and saving files is desktop-only in this version");
            let export = ui
                .add_enabled(ready, Button::new(crate::tl!("Export translation…")))
                .on_disabled_hover_text(why)
                .clicked();
            let import = ui
                .add_enabled(ready, Button::new(crate::tl!("Import translation…")))
                .on_disabled_hover_text(why)
                .clicked();
            let ai = ui.button(crate::tl!("Translate with AI…")).clicked();
            (export, import, ai)
        });
        import_clicked = import;
        ai_clicked = ai;
        if export {
            if !tag.is_empty() {
                editor.ui.translation_target_language.clone_from(&tag);
            }
            editor.ui.show_export_translation = true;
        }
        closed = export || ai || action.is_some();
    });
    // The typed texts and the name are of the language shown until now.
    edits.sort_by_key(|edit| matches!(edit, Edit::Choose(_)));
    for edit in edits {
        apply(editor, &tag, edit);
    }
    if import_clicked {
        store_drafts(editor, &tag);
        requests.push(EditorRequest::ImportTranslation {
            language: (!tag.is_empty()).then(|| tag.clone()),
        });
    }
    if ai_clicked {
        // The window counts the texts of the language it opens with.
        if !tag.is_empty() && !editor.ui.translate.running {
            editor.ui.translate.target_language.clone_from(&tag);
        }
        editor.open_translate_dialog();
    }
    if closed || !open {
        editor.ui.languages.open = !may_close(editor, &tag);
    }
}

/// The languages of the course, and adding one.
fn languages_row(editor: &mut Editor, ui: &mut Ui, tag: &str, edits: &mut Vec<Edit>) {
    let course = &editor.session.course;
    let main = course.main_language();
    let main_name = language_own_name(main).unwrap_or(main);
    dialog::help(
        ui,
        &translate_with(
            "The main language is {language}. Learners choose among the languages of the course. A text without a translation shows the main language.",
            &[("language", main_name)],
        ),
    );
    ui.add_space(6.0);
    let state = &mut editor.ui.course.languages;
    ui.horizontal_wrapped(|ui| {
        for language in &course.languages {
            let selected = same_language_tag(&language.tag, tag);
            if ui
                .selectable_label(selected, language.display_name())
                .on_hover_text(&language.tag)
                .clicked()
                && !selected
            {
                edits.push(Edit::Choose(language.tag.clone()));
            }
        }
        let full = course.languages.len() >= coursecraft_course::MAX_COURSE_LANGUAGES;
        if ui
            .add_enabled(!full, Button::new(crate::tl!("Add language…")))
            .on_disabled_hover_text(crate::tl!(
                "The course has as many languages as it can hold"
            ))
            .clicked()
        {
            state.adding = !state.adding;
        }
    });
    if state.adding || course.languages.is_empty() {
        add_row(course, state, ui, edits);
    }
}

fn add_row(course: &Course, state: &mut LanguagesUi, ui: &mut Ui, edits: &mut Vec<Edit>) {
    let taken = |tag: &str| {
        same_language_tag(course.main_language(), tag) || course.course_language(tag).is_some()
    };
    ui.horizontal(|ui| {
        crate::widgets::styled_combo(ui, "course_language_known", 200.0)
            .selected_text(language_own_name(&state.new_tag).unwrap_or(crate::tl!("Language")))
            .show_ui(ui, |ui| {
                for (tag, name) in known_languages() {
                    if !taken(tag) {
                        ui.selectable_value(&mut state.new_tag, tag.to_owned(), name);
                    }
                }
            });
        crate::widgets::text_field(
            ui,
            TextEdit::singleline(&mut state.new_tag)
                .id_salt("course_language_tag")
                .desired_width(90.0)
                .hint_text(TAG_EXAMPLE),
        );
        let tag = state.new_tag.trim();
        let reason = if !is_language_tag_valid(tag) {
            Some(crate::tl!("Use a tag such as fr, en-GB or pt-BR."))
        } else if taken(tag) {
            Some(crate::tl!("The course already has this language"))
        } else {
            None
        };
        if ui
            .add_enabled(reason.is_none(), Button::new(crate::tl!("Add")))
            .on_disabled_hover_text(reason.unwrap_or_default())
            .clicked()
        {
            edits.push(Edit::Add(tag.to_owned()));
        }
    });
}

/// The chosen language: its name, the canvas, removing it, and what is listed.
fn language_row(editor: &mut Editor, ui: &mut Ui, tag: &str, edits: &mut Vec<Edit>) {
    let course = &editor.session.course;
    let Some(language) = course.course_language(tag) else {
        return;
    };
    let state = &mut editor.ui.course.languages;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(crate::tl!("Name learners see"));
        let mut name = state
            .name
            .clone()
            .unwrap_or_else(|| language.display_name().to_owned());
        let field = crate::widgets::text_field(
            ui,
            TextEdit::singleline(&mut name)
                .id_salt(("course_language_name", tag))
                .char_limit(coursecraft_course::MAX_LANGUAGE_NAME_CHARS)
                .desired_width(180.0),
        );
        if field.changed() {
            state.name = Some(name.clone());
        }
        if field.lost_focus() && state.name.is_some() {
            edits.push(Edit::Rename(name));
        }
        let on_canvas = state.canvas_language(course) == Some(tag);
        let mut show = on_canvas;
        if crate::widgets::checkbox(ui, &mut show, crate::tl!("Show on the canvas")).clicked() {
            edits.push(Edit::ShowOnCanvas(show.then(|| tag.to_owned())));
        }
        if !state.confirm_remove {
            if ui.button(crate::tl!("Remove…")).clicked() {
                state.confirm_remove = true;
            }
        } else {
            ui.label(crate::tl!("Remove this language and its translations?"));
            if ui.button(crate::tl!("Remove")).clicked() {
                edits.push(Edit::Remove);
            }
            if ui.button(crate::tl!("Keep")).clicked() {
                state.confirm_remove = false;
            }
        }
    });
    let texts = state.texts(course, editor.session.revision, tag);
    let done = texts
        .iter()
        .filter(|text| text.state == TextState::Translated)
        .count();
    ui.horizontal(|ui| {
        for (list, label) in [
            (LanguagesList::ToTranslate, "To translate"),
            (LanguagesList::AllTexts, "All texts"),
            (LanguagesList::Files, "Pictures, sound and video"),
        ] {
            crate::widgets::radio_value(ui, &mut state.list, list, crate::tl!(label));
        }
        ui.label(coursecraft_render::small(translate_with(
            "{done} of {total} texts translated",
            &[
                ("done", &format_integer(done)),
                ("total", &format_integer(texts.len())),
            ],
        )));
    });
}

fn texts_list(editor: &mut Editor, ui: &mut Ui, tag: &str, edits: &mut Vec<Edit>) {
    let course = &editor.session.course;
    let state = &mut editor.ui.course.languages;
    let texts = state.texts(course, editor.session.revision, tag);
    let all = state.list == LanguagesList::AllTexts;
    let listed: Vec<&LanguageText> = texts
        .iter()
        // A text being typed stays in the list until it is stored.
        .filter(|text| {
            all || text.state != TextState::Translated || state.drafts.contains_key(&text.id)
        })
        .collect();
    if listed.is_empty() {
        dialog::help(ui, crate::tl!("Every text is translated."));
        return;
    }
    let height = ui.available_height().max(TEXT_ROW);
    ScrollArea::vertical()
        .id_salt("course_language_texts")
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, TEXT_ROW, listed.len(), |ui, range| {
            for text in range.filter_map(|index| listed.get(index)) {
                ui.allocate_ui(vec2(ui.available_width(), TEXT_ROW), |ui| {
                    ui.set_min_height(TEXT_ROW);
                    let place = crate::translate_ai::unit_location(course, &text.id);
                    text_row(ui, state, &place, text, edits);
                });
            }
        });
}

/// Whether a file of the project can stand in a slot of this kind.
fn fits(role: MediaRole, name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match role {
        MediaRole::Image
        | MediaRole::StateImage
        | MediaRole::PictureFill
        | MediaRole::ChoicePicture
        | MediaRole::VideoPoster => matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg"
        ),
        MediaRole::Audio => matches!(
            extension.as_str(),
            "mp3" | "wav" | "m4a" | "ogg" | "oga" | "aac" | "flac"
        ),
        MediaRole::Video => crate::is_video_file_name(name),
        MediaRole::Caption => extension == "vtt",
        MediaRole::ResourceFile => true,
        _ => false,
    }
}

fn files_list(editor: &mut Editor, ui: &mut Ui, tag: &str, edits: &mut Vec<Edit>) {
    let course = &editor.session.course;
    let slots: Vec<_> = language_media(course, tag)
        .unwrap_or_default()
        .into_iter()
        .filter(|slot| {
            !slot.source.is_empty() || slot.src.is_some() || slot.role == MediaRole::Caption
        })
        .collect();
    if slots.is_empty() {
        dialog::help(
            ui,
            crate::tl!("The course has no pictures, sound, video or files."),
        );
        return;
    }
    dialog::help(
        ui,
        crate::tl!("Choose among the files of the project. Add new ones in the media library."),
    );
    let p = coursecraft_render::palette(ui.ctx());
    let height = ui.available_height().max(FILE_ROW);
    ScrollArea::vertical()
        .id_salt("course_language_files")
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, FILE_ROW, slots.len(), |ui, range| {
            for slot in range.filter_map(|index| slots.get(index)) {
                ui.horizontal(|ui| {
                    ui.set_min_height(FILE_ROW);
                    let place = crate::translate_ai::unit_location(course, &slot.slot);
                    let width = (ui.available_width() / 3.0).max(80.0);
                    ui.add_sized([width, CONTROL_COMPACT], Label::new(place).truncate());
                    ui.add_sized(
                        [width, CONTROL_COMPACT],
                        Label::new(RichText::new(&slot.source).color(p.text_secondary)).truncate(),
                    );
                    let current = slot.src.as_deref();
                    let same = crate::tl!("Same as the main language");
                    let mut picked = None;
                    crate::widgets::styled_combo(ui, ("course_language_file", &slot.slot), 160.0)
                        .selected_text(current.unwrap_or(same))
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(current.is_none(), same).clicked() {
                                picked = Some(None);
                            }
                            for (name, _) in editor.media.iter() {
                                if fits(slot.role, name)
                                    && ui
                                        .selectable_label(
                                            current == Some(name.as_str()),
                                            name.as_str(),
                                        )
                                        .clicked()
                                {
                                    picked = Some(Some(name.clone()));
                                }
                            }
                        });
                    if slot.out_of_date {
                        ui.label(
                            coursecraft_render::small(crate::tl!("The main file changed"))
                                .color(p.warning),
                        );
                    }
                    if let Some(src) = picked
                        && (src.as_deref() != current || slot.out_of_date)
                    {
                        edits.push(Edit::File {
                            slot: slot.slot.clone(),
                            src,
                        });
                    }
                });
            }
        });
}

/// While the canvas shows a further language, open the translations of an
/// object, or of one cell of a table, instead of its main text. `false` when
/// the main text is to be edited: the canvas shows it, or the object has no
/// text to translate yet.
pub(crate) fn translate_in_place(
    editor: &mut Editor,
    object: &str,
    cell: Option<(usize, usize)>,
) -> bool {
    let course = &editor.session.course;
    let Some(tag) = editor.ui.languages.canvas_language(course) else {
        return false;
    };
    let tag = tag.to_owned();
    let slide = editor.selection.slide.clone();
    let fresh = editor
        .ui
        .fresh_placeholder
        .as_ref()
        .is_some_and(|(s, o, _)| *s == slide && o == object);
    if fresh {
        return false;
    }
    let owner = if course.master(&slide).is_some() {
        "master"
    } else if course.component(&slide).is_some() {
        "component"
    } else {
        "slide"
    };
    let mut prefix = format!("{owner}/{slide}/object/{object}/");
    if let Some((row, column)) = cell {
        prefix.push_str(&format!("table/{row}/{column}/"));
    }
    let revision = editor.session.revision;
    let texts = editor
        .ui
        .course
        .languages
        .texts(&editor.session.course, revision, &tag);
    let listed = |prefix: &str| texts.iter().any(|text| text.id.starts_with(prefix));
    if !listed(&prefix) {
        // A copy that reads as its component shows the component's translation.
        match component_text_prefix(&editor.session.course, &prefix) {
            Some(component) if listed(&component) => prefix = component,
            _ => return false,
        }
    }
    editor.selection.set_many([object.to_owned()]);
    close_translation(editor);
    editor.ui.languages.translating = Some(CanvasTranslation {
        slide,
        object: object.to_owned(),
        prefix,
        pass: 0,
    });
    true
}

/// Store and close the translations open on the canvas.
fn close_translation(editor: &mut Editor) {
    if editor.ui.languages.translating.take().is_none() {
        return;
    }
    if let Some(tag) = editor.ui.languages.canvas.clone() {
        store_drafts(editor, &tag);
    }
    editor.ui.languages.drafts.clear();
    editor.ui.languages.problems.clear();
}

/// Mark the objects of the slide with a text that shows the main language.
fn mark_untranslated(editor: &mut Editor, ui: &Ui, t: &SlideTransform, tag: &str) {
    let course = &editor.session.course;
    let texts = editor
        .ui
        .course
        .languages
        .texts(course, editor.session.revision, tag);
    let slide_id = editor.selection.slide.as_str();
    let Some(slide) = course.slide(slide_id) else {
        return;
    };
    let layer = editor.selection.layer.as_deref();
    let objects = match layer.and_then(|id| slide.layer(id)) {
        Some(layer) => &layer.objects,
        None => &slide.objects,
    };
    let is_open = |id: &str| {
        ["slide", "master", "component"].iter().any(|owner| {
            id.strip_prefix(owner)
                .and_then(|rest| rest.strip_prefix('/'))
                .and_then(|rest| rest.strip_prefix(slide_id))
                .is_some_and(|rest| rest.starts_with("/object/"))
        })
    };
    let open: std::collections::HashSet<&str> = texts
        .iter()
        .filter(|text| text.state != TextState::Translated && is_open(&text.id))
        .filter_map(|text| text.id.split('/').nth(3))
        .collect();
    let colour = coursecraft_render::palette(ui.ctx()).warning;
    for object in objects.iter().filter(|o| open.contains(o.id.as_str())) {
        let frame = object.frame;
        let rect = t.to_screen_rect(Rect::from_min_size(
            pos2(frame.x, frame.y),
            vec2(frame.w, frame.h),
        ));
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::ZERO,
            egui::Stroke::new(1.5, colour),
            egui::StrokeKind::Outside,
        );
    }
}

/// The marks and the open translations over the canvas.
pub(crate) fn show_on_canvas(editor: &mut Editor, ui: &Ui, t: &SlideTransform) {
    let course = &editor.session.course;
    let Some(tag) = editor
        .ui
        .languages
        .canvas_language(course)
        .map(ToOwned::to_owned)
    else {
        close_translation(editor);
        return;
    };
    mark_untranslated(editor, ui, t, &tag);
    let Some(open) = editor.ui.languages.translating.clone() else {
        return;
    };
    let course = &editor.session.course;
    let object = course
        .slide(&open.slide)
        .filter(|_| editor.selection.slide == open.slide)
        .and_then(|slide| slide.object(&open.object));
    let Some((object, _)) = object else {
        close_translation(editor);
        return;
    };
    let frame = object.frame;
    let rect = t.to_screen_rect(Rect::from_min_size(
        pos2(frame.x, frame.y),
        vec2(frame.w, frame.h),
    ));
    let revision = editor.session.revision;
    let state = &mut editor.ui.course.languages;
    let texts = state.texts(course, revision, &tag);
    let mut edits = Vec::new();
    let width = rect.width().clamp(380.0, 620.0);
    let area = egui::Area::new(egui::Id::unique("course_language_canvas"))
        .fixed_pos(rect.left_top())
        .constrain(true)
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(width);
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for text in texts.iter().filter(|t| t.id.starts_with(&open.prefix)) {
                        let place = crate::translate_ai::unit_location(course, &text.id);
                        text_row(ui, state, &place, text, &mut edits);
                    }
                });
            });
        });
    for edit in edits {
        apply(editor, &tag, edit);
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let outside = ui.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|pos| !area.response.rect.contains(pos))
    });
    if open.pass == 0 {
        if let Some(open) = &mut editor.ui.languages.translating {
            open.pass = pass;
        }
    } else if (escape || outside) && may_close(editor, &tag) {
        close_translation(editor);
    }
}

/// The status bar's language button. A course in one language has none.
pub(crate) fn show_status(editor: &mut Editor, ui: &mut Ui) {
    if !editor.session.course.several_languages() || ui.available_width() < 140.0 {
        return;
    }
    let choices: Vec<(String, String)> = editor
        .session
        .course
        .language_choices()
        .into_iter()
        .map(|(tag, name)| (tag.to_owned(), name.to_owned()))
        .collect();
    let current = editor
        .ui
        .languages
        .canvas_language(&editor.session.course)
        .unwrap_or_else(|| editor.session.course.main_language())
        .to_owned();
    let name = choices
        .iter()
        .find(|(tag, _)| *tag == current)
        .map_or(current.as_str(), |(_, name)| name.as_str());
    let mut picked = None;
    let mut window = false;
    ui.menu_button(coursecraft_render::small(name), |ui| {
        for (index, (tag, name)) in choices.iter().enumerate() {
            if crate::widgets::radio(ui, *tag == current, name.as_str()).clicked() {
                picked = Some((index > 0).then(|| tag.clone()));
                ui.close();
            }
        }
        ui.separator();
        if ui.button(crate::tl!("Translations…")).clicked() {
            window = true;
            ui.close();
        }
    })
    .response
    .on_hover_text(crate::tl!("The language the canvas and Preview show"));
    if let Some(tag) = picked {
        editor.show_canvas_language(tag.as_deref());
    }
    if window {
        editor.open_translations();
    }
}
