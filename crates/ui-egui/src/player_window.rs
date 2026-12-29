//! Home › Player: the window that sets how the learner's player looks and works.
//!
//! Categories at the left, their options in the middle, and at the right the real
//! player drawn from the settings as they stand ([`crate::player_preview`]).
//!
//! The window edits a **draft**: its own engine session on a copy of the course. Each
//! change is an engine command run on the draft and remembered. Apply runs the remembered
//! commands on the course as one batch, so one undo step; Cancel drops the draft. When
//! the course changes behind the window (an undo, an agent's edit, a picture added to
//! the project), the draft is made again from the new course and the commands are run on
//! it again; a command that no longer applies is left out and said so. Opening another
//! course closes the window.

use coursecraft_course::{
    CaptionPosition, ChromeMode, Course, LIGHT_BAR_COLOR, LIGHT_BAR_TEXT_COLOR, NavMode,
    PlayerOverrideField, ResumeMode, SeekbarBehaviour, ThemeColorSlot,
};
use coursecraft_engine::Session;
use coursecraft_render::{DrawerTab, SIZE_SMALL, SPACE_SM, SPACE_XS, palette};
use egui::{DragValue, RichText, TextEdit, Ui, vec2};
use serde_json::{Value as Json, json};

use crate::course_settings::{
    CourseSettingsState, ImageChoice, bool_variable_names, caption_hex, image_picker,
    layout_picker, nav_mode_label, next_rule_editor, pending_player_edits, resume_hint,
    resume_label, resume_prompt_field, seekbar_hint, seekbar_label, show_labels_grid,
    slide_override_note,
};
use crate::dialog::{Action, Actions, Category, Dialog, Form, check_help, help, intro, section};
use crate::font_picker::{FontPickerAction, show_font_picker};
use crate::player_preview::{PlayerPreview, PreviewPane};
use crate::{Editor, EditorRequest, PlayerImage};

/// The window's categories, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerCategory {
    /// Layout, the player bar and its buttons, logo and title.
    #[default]
    Features,
    /// The slide menu, which slides it lists, and the transcript.
    Menu,
    Resources,
    Glossary,
    /// The author's own buttons and what they do.
    Buttons,
    /// Dark or light, and the bar's colours.
    Colours,
    /// How captions look by default.
    Captions,
    /// The player's own words, for the course's language.
    Labels,
}

impl PlayerCategory {
    pub const ALL: [Self; 8] = [
        Self::Features,
        Self::Menu,
        Self::Resources,
        Self::Glossary,
        Self::Buttons,
        Self::Colours,
        Self::Captions,
        Self::Labels,
    ];

    /// English name, looked up through `tl!` when drawn.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Features => "Features",
            Self::Menu => "Menu",
            Self::Resources => "Resources",
            Self::Glossary => "Glossary",
            Self::Buttons => "Buttons",
            Self::Colours => "Colours",
            Self::Captions => "Captions",
            Self::Labels => "Text labels",
        }
    }

    fn icon(self) -> coursecraft_render::Icon {
        use coursecraft_render::Icon;
        match self {
            Self::Features => Icon::SlidersHorizontal,
            Self::Menu => Icon::List,
            Self::Resources => Icon::FolderOpen,
            Self::Glossary => Icon::Article,
            Self::Buttons => Icon::HandPointing,
            Self::Colours => Icon::Palette,
            Self::Captions => Icon::Subtitles,
            Self::Labels => Icon::TextT,
        }
    }

    /// The part of the player that shows this category's settings.
    fn pane(self) -> PreviewPane {
        match self {
            Self::Features | Self::Buttons | Self::Colours | Self::Labels => PreviewPane::Slide,
            Self::Menu => PreviewPane::Drawer(DrawerTab::Menu),
            Self::Resources => PreviewPane::Drawer(DrawerTab::Resources),
            Self::Glossary => PreviewPane::Drawer(DrawerTab::Glossary),
            Self::Captions => PreviewPane::Captions,
        }
    }
}

/// A command the author's change made, run on the draft and kept for Apply.
struct Step {
    id: String,
    params: Json,
    /// The id of the resource or term the command made, which later steps may name.
    created: Option<String>,
    /// The menu entries after a command that made many of them, as [`menu_ids`] gives.
    menu: Vec<(MenuPlace, String)>,
}

/// What tells a menu entry apart without its id: its slide or its title, and the slide
/// that comes next.
type MenuPlace = (String, Option<String>);

/// The ids of the menu's entries, after the commands that number many at once.
fn menu_ids(command: &str, course: &Course) -> Vec<(MenuPlace, String)> {
    let Some(menu) = course
        .menu
        .as_ref()
        .filter(|_| matches!(command, "menu.create" | "menu.add_missing"))
    else {
        return Vec::new();
    };
    let mut next: Option<&String> = None;
    let mut ids: Vec<(MenuPlace, String)> = menu
        .entries
        .iter()
        .rev()
        .map(|entry| {
            let place = match &entry.slide {
                Some(slide) => (slide.clone(), None),
                None => (entry.title.clone(), next.cloned()),
            };
            next = entry.slide.as_ref().or(next);
            (place, entry.id.clone())
        })
        .collect();
    ids.reverse();
    ids
}

/// The open Player window (`Editor::player_window`).
pub struct PlayerWindow {
    draft: Session,
    steps: Vec<Step>,
    /// The course the draft was made from: its revision and [`Editor::course_epoch`].
    base_revision: u64,
    epoch: u64,
    /// Counts the draft's changes, for the preview.
    version: u64,
    pub category: PlayerCategory,
    pub pane: PreviewPane,
    pub(crate) settings: CourseSettingsState,
    pub(crate) bar: String,
    pub(crate) bar_text: String,
    /// The player's other colours.
    pub(crate) look: crate::player_look_ui::LookBuffers,
    pub(crate) preview: PlayerPreview,
    /// Opened from the Publish window, which comes back when this one closes.
    from_publish: bool,
    /// Installed fonts chosen for the captions and the player, added to the project on Apply.
    fonts: Vec<String>,
    /// Files added to the project from this window, taken out again on Cancel.
    added_media: Vec<String>,
    /// What went wrong, or what an import skipped.
    message: Option<(String, bool)>,
    /// Cached `self.draft.course != *course` keyed by `(course_revision, draft_revision)`.
    diff_cache: std::cell::Cell<Option<(u64, u64, bool)>>,
}

impl PlayerWindow {
    fn new(editor: &Editor, from_publish: bool) -> Self {
        let mut window = Self {
            draft: Session::new(editor.session.course.clone()),
            steps: Vec::new(),
            base_revision: editor.session.revision,
            epoch: editor.course_epoch(),
            version: 0,
            category: PlayerCategory::default(),
            pane: PreviewPane::default(),
            settings: CourseSettingsState::default(),
            bar: String::new(),
            bar_text: String::new(),
            look: crate::player_look_ui::LookBuffers::default(),
            preview: PlayerPreview::default(),
            from_publish,
            fonts: Vec::new(),
            added_media: Vec::new(),
            message: None,
            diff_cache: std::cell::Cell::new(None),
        };
        window.sync();
        window
    }

    /// The course as the window's settings make it.
    #[must_use]
    pub fn course(&self) -> &Course {
        &self.draft.course
    }

    /// Copy the draft into the field buffers.
    fn sync(&mut self) {
        self.settings.last_synced_revision = crate::SyncRevision::default();
        self.settings.sync(&self.draft.course, self.draft.revision);
        self.bar.clone_from(&self.draft.course.theme.player.bar.0);
        self.bar_text
            .clone_from(&self.draft.course.theme.player.bar_text.0);
        self.look.sync(&self.draft.course.theme.player);
        self.version = self.version.wrapping_add(1);
    }

    /// Run a command on the draft and keep it for Apply.
    pub(crate) fn run(&mut self, id: &str, params: Json) -> Option<Json> {
        let before = self.draft.revision;
        match self.draft.execute(id, &params) {
            Ok(result) => {
                self.message = None;
                if self.draft.revision != before {
                    self.steps.push(Step {
                        id: id.to_owned(),
                        params,
                        created: result.get("id").and_then(Json::as_str).map(str::to_owned),
                        menu: menu_ids(id, &self.draft.course),
                    });
                    self.sync();
                }
                Some(result)
            }
            Err(e) => {
                self.message = Some((e.to_string(), true));
                self.sync();
                None
            }
        }
    }

    /// True when any text field inside the window holds typed text that has not
    /// been committed into the draft yet (including half-typed values).
    #[must_use]
    pub(crate) fn has_uncommitted_input(&self) -> bool {
        let course = &self.draft.course;
        if self.bar.trim() != course.theme.player.bar.0
            || self.bar_text.trim() != course.theme.player.bar_text.0
            || self.look.has_uncommitted(&course.theme.player)
            || self.settings.caption_text.trim() != course.player.caption_style.text_color
            || self.settings.caption_background.trim()
                != course.player.caption_style.background_color
        {
            return true;
        }
        !pending_player_edits(&self.settings, course).is_empty()
            || self.settings.resources.has_uncommitted(course)
            || self.settings.menu.has_uncommitted(course)
            || self.settings.buttons.has_uncommitted(course)
    }

    /// True when the window holds unapplied changes relative to `course` or
    /// uncommitted typed text in any field.
    #[must_use]
    pub(crate) fn has_unsaved_changes(
        &self,
        course: &Course,
        course_revision: u64,
        course_epoch: u64,
    ) -> bool {
        if self.has_uncommitted_input() {
            return true;
        }
        if self.steps.is_empty()
            && self.base_revision == course_revision
            && self.epoch == course_epoch
        {
            return false;
        }
        let draft_revision = self.draft.revision;
        if self.epoch == course_epoch
            && let Some((cached_rev, cached_draft_rev, differs)) = self.diff_cache.get()
            && cached_rev == course_revision
            && cached_draft_rev == draft_revision
        {
            return differs;
        }
        #[cfg(debug_assertions)]
        crate::unsaved_check_counts::note_player_course_compare();
        let differs = self.draft.course != *course;
        if self.epoch == course_epoch {
            self.diff_cache
                .set(Some((course_revision, draft_revision, differs)));
        }
        differs
    }

    /// Commit texts that were typed but not yet committed.
    fn flush(&mut self) {
        let course = &self.draft.course;
        let mut runs = pending_player_edits(&self.settings, course);
        runs.extend(self.settings.resources.pending(course));
        runs.extend(self.settings.menu.pending(course));
        runs.extend(self.settings.buttons.pending(course));
        let mut bar = serde_json::Map::new();
        for (key, draft, saved) in [
            ("bar", &self.bar, &course.theme.player.bar.0),
            ("bar_text", &self.bar_text, &course.theme.player.bar_text.0),
        ] {
            let draft = draft.trim();
            if draft != saved && coursecraft_course::normalize_hex(draft).is_some() {
                bar.insert(key.to_owned(), json!(draft));
            }
        }
        bar.extend(self.look.pending(&course.theme.player));
        if !bar.is_empty() {
            runs.push(("course.set_theme", Json::Object(bar)));
        }
        for (id, params) in runs {
            self.run(id, params);
        }
    }

    /// Make the draft again from the course as it is now, with the window's own changes.
    fn rebase(&mut self, editor: &Editor) {
        self.flush();
        self.diff_cache.set(None);
        self.base_revision = editor.session.revision;
        self.draft = Session::new(editor.session.course.clone());
        let steps = std::mem::take(&mut self.steps);
        // A resource, term or menu entry made again may get another id: later steps
        // follow it. One that is not made again has no id, so its steps are left out.
        let mut renamed = std::collections::BTreeMap::new();
        let mut dropped = 0_usize;
        for mut step in steps {
            if let Some(id) = step.params.get_mut("id")
                && let Some(new) = id.as_str().and_then(|old| renamed.get(old))
            {
                *id = json!(new);
            }
            match self.draft.execute(&step.id, &step.params) {
                Ok(result) => {
                    let created = result.get("id").and_then(Json::as_str).map(str::to_owned);
                    if let (Some(old), Some(new)) = (&step.created, &created) {
                        renamed.insert(old.clone(), new.clone());
                    }
                    step.created = created;
                    let menu = menu_ids(&step.id, &self.draft.course);
                    let now: std::collections::HashMap<_, _> =
                        menu.iter().map(|(place, id)| (place, id)).collect();
                    for (place, old) in &step.menu {
                        let new = now.get(place).map_or("", |id| id.as_str());
                        renamed.insert(old.clone(), new.to_owned());
                    }
                    step.menu = menu;
                    self.steps.push(step);
                }
                Err(_) => dropped += 1,
            }
        }
        if dropped > 0 {
            self.message = Some((
                crate::tl!("The course changed: a setting that no longer applies was left out.")
                    .to_owned(),
                true,
            ));
        }
        self.sync();
    }
}

/// Import Player… with the window open: the preset goes into the draft. The error names
/// what is wrong with the file.
pub(crate) fn import_preset(editor: &mut Editor, params: Json) -> Result<Json, String> {
    let failed = || crate::tl!("Couldn't import player settings").to_owned();
    let Some(window) = editor.player_window.as_mut() else {
        return Err(failed());
    };
    window.run("course.import_player", params).ok_or_else(|| {
        window
            .message
            .as_ref()
            .map_or_else(failed, |(text, _)| text.clone())
    })
}

impl Editor {
    /// Home › Player: open the Player window, or bring back the open one.
    pub fn open_player_window(&mut self) {
        self.open_player_window_at(PlayerCategory::default(), false);
    }

    /// Open the Player window at `category`. `from_publish` brings the Publish window back
    /// when it closes.
    pub(crate) fn open_player_window_at(&mut self, category: PlayerCategory, from_publish: bool) {
        self.flush_pending_edits();
        if self.player_window.is_none() {
            self.player_window = Some(Box::new(PlayerWindow::new(self, from_publish)));
        }
        if let Some(window) = &mut self.player_window {
            window.category = category;
            window.pane = category.pane();
        }
    }

    /// Set or clear the player's logo or the cover image. The app calls this with a
    /// picture just added to the project.
    pub fn set_player_image(&mut self, target: PlayerImage, src: Option<&str>) {
        let params = json!({ target.key(): src });
        if target != PlayerImage::Cover
            && let Some(window) = &mut self.player_window
        {
            window.run("course.set_player", params);
            return;
        }
        self.run("course.set_player", params);
    }

    /// Point a player resource at a file just added to the project.
    pub fn set_resource_file(&mut self, resource: &str, src: &str) {
        let params = json!({ "id": resource, "target": { "kind": "file", "src": src } });
        if let Some(window) = &mut self.player_window {
            window.run("resource.update", params);
            return;
        }
        self.run("resource.update", params);
    }

    /// [`Editor::add_media_bytes`] for a file picked from the Player window, which takes it
    /// out of the project again on Cancel.
    pub fn add_player_media(&mut self, file_name: &str, bytes: &[u8]) -> Option<String> {
        let known: std::collections::BTreeSet<String> =
            self.media().iter().map(|(src, _)| src.clone()).collect();
        let src = self.add_media_bytes(file_name, bytes)?;
        if !known.contains(&src)
            && let Some(window) = &mut self.player_window
        {
            window.added_media.push(src.clone());
        }
        Some(src)
    }
}

/// What the author pressed in the footer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Close {
    Apply,
    Cancel,
}

/// Width of the options beside the category list.
const OPTIONS_WIDTH: f32 = 390.0;

/// Draw the Player window while it is open.
pub fn show_player_window(editor: &mut Editor, ctx: &egui::Context) {
    let Some(mut window) = editor.player_window.take() else {
        return;
    };
    if window.epoch != editor.course_epoch() {
        // Another course was opened: there is nothing left to apply the draft to.
        return;
    }
    if window.base_revision != editor.session.revision {
        window.rebase(editor);
    }

    let mut open = true;
    let mut close = None;
    // A press on Escape must not throw changes away: then only Cancel and × close.
    let untouched = !window.has_unsaved_changes(
        &editor.session.course,
        editor.session.revision,
        editor.course_epoch(),
    );
    Dialog::new(crate::tl!("Player"), egui::Id::unique("player_window"))
        .open(&mut open)
        .resizable(true)
        .close_on_escape(untouched)
        .default_size(vec2(crate::dialog::DIALOG_WIDE, 700.0))
        .fills()
        .show_with_footer(ctx, |dialog| {
            let categories =
                PlayerCategory::ALL.map(|c| Category::new(c, c.icon(), crate::tl!(c.label())));
            let mut category = window.category;
            dialog.categories(&mut category, &categories, |dialog, category| {
                if window.category != category {
                    window.flush();
                    window.category = category;
                    window.pane = category.pane();
                }
                dialog.body_beside(
                    &mut (&mut *editor, &mut *window),
                    OPTIONS_WIDTH,
                    |ui, (editor, window)| show_options(editor, ui, window),
                    |ui, (editor, window)| show_preview(editor, ui, window),
                );
            });
            close = show_footer(editor, dialog, &mut window);
        });
    if !open {
        close = Some(Close::Cancel);
    }
    let done = match close {
        None => false,
        Some(Close::Cancel) => {
            cancel(editor, &window);
            true
        }
        Some(Close::Apply) => apply(editor, &mut window),
    };
    if !done {
        editor.player_window = Some(window);
        return;
    }
    if window.from_publish {
        editor.ui.publish.open = true;
        editor.refresh_validation();
    }
}

/// Take out the files this window added, unless something uses them by now.
fn cancel(editor: &mut Editor, window: &PlayerWindow) {
    if window.added_media.is_empty() {
        return;
    }
    let unused = crate::media_library::unused_srcs(editor);
    let before = editor.media.as_slice().len();
    editor
        .media
        .retain(|(src, _)| !(window.added_media.contains(src) && unused.contains(src)));
    if editor.media.as_slice().len() != before {
        editor.mark_media_changed();
    }
}

/// Run the window's changes on the course as one undo step. False when the course refused
/// them: the window stays, with the reason.
fn apply(editor: &mut Editor, window: &mut PlayerWindow) -> bool {
    window.flush();
    if window.message.as_ref().is_some_and(|(_, error)| *error) {
        return false;
    }
    if window.base_revision != editor.session.revision {
        window.rebase(editor);
    }
    if window.draft.course != editor.session.course {
        let steps: Vec<(String, Json)> = window
            .steps
            .iter()
            .map(|step| (step.id.clone(), step.params.clone()))
            .collect();
        if editor
            .run_batch_named(Some(crate::tl!("Player settings")), &steps)
            .is_none()
        {
            let reason = editor.ui.last_error.as_ref().map(|(text, _)| text.clone());
            window.message = Some((reason.unwrap_or_default(), true));
            return false;
        }
    }
    for family in fonts_to_add(&editor.session.course, &window.fonts) {
        editor.pending_requests.push(EditorRequest::AddSystemFont {
            family,
            apply: None,
        });
    }
    true
}

/// The installed fonts `picked` in the window that the captions or the player use, once
/// each.
fn fonts_to_add(course: &Course, picked: &[String]) -> Vec<String> {
    let caption = course.player.caption_style.font.as_deref();
    let player = course.theme.player_font();
    let mut fonts: Vec<String> = Vec::new();
    for family in picked {
        let used = Some(family.as_str());
        if (used == caption || used == player) && !fonts.contains(family) {
            fonts.push(family.clone());
        }
    }
    fonts
}

fn show_options(editor: &mut Editor, ui: &mut Ui, window: &mut PlayerWindow) {
    crate::languages::show_main_language_note(editor, ui);
    match window.category {
        PlayerCategory::Features => show_features(editor, ui, window),
        PlayerCategory::Menu => show_menu(ui, window),
        PlayerCategory::Resources => show_resources(editor, ui, window),
        PlayerCategory::Glossary => show_glossary(ui, window),
        PlayerCategory::Buttons => show_buttons(ui, window),
        PlayerCategory::Colours => show_colours(editor, ui, window),
        PlayerCategory::Captions => show_captions(editor, ui, window),
        PlayerCategory::Labels => show_labels(ui, window),
    }
}

/// The indent that puts a control under its check box's text.
fn under_check(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
        ui.with_layout(crate::i18n::column_layout(), add);
    });
}

/// A switch with one line of help under it. True when the author changed it.
fn switch(ui: &mut Ui, on: &mut bool, label: &str, text: &str) -> bool {
    let changed = crate::widgets::checkbox(ui, on, label)
        .on_disabled_hover_text(crate::tl!("Turn the player bar on to use this"))
        .changed();
    check_help(ui, text);
    changed
}

fn show_features(editor: &mut Editor, ui: &mut Ui, window: &mut PlayerWindow) {
    let mut run: Option<Json> = None;
    let mut clear: Option<PlayerOverrideField> = None;
    let course = &window.draft.course;
    let state = &mut window.settings;

    section(ui, crate::tl!("Layout"));
    match layout_picker(ui, state.show_bar.then_some(state.layout)) {
        Some(Some(layout)) => run = Some(json!({ "layout": layout, "show_bar": true })),
        Some(None) => run = Some(json!({ "show_bar": false })),
        None => {}
    }
    if state.layout.has_side_menu() && !(state.show_bar && state.show_menu) {
        ui.add_space(SPACE_XS);
        ui.colored_label(
            palette(ui.ctx()).warning,
            crate::tl!("The side menu needs the player bar and the slide menu: turn them on."),
        );
    }

    let size = crate::player_look_ui::show_size(ui, &course.player, &editor.media);
    if let Some(params) = size.run {
        run = Some(params);
    }
    if size.pick_file {
        editor
            .pending_requests
            .push(EditorRequest::PickPlayerImage {
                target: PlayerImage::Backdrop,
            });
    }

    section(ui, crate::tl!("Player bar"));
    if switch(
        ui,
        &mut state.show_bar,
        crate::tl!("Show the player bar"),
        crate::tl!("The strip with the controls. Off, the slide has the whole window."),
    ) {
        run = Some(json!({ "show_bar": state.show_bar }));
    }
    clear = clear.or(slide_override_note(
        ui,
        course,
        PlayerOverrideField::ShowBar,
        None,
    ));
    // `section` leaves the space above the first heading of a ui to its caller.
    ui.add_space(crate::dialog::GROUP_GAP - crate::dialog::ROW_GAP);
    ui.add_enabled_ui(state.show_bar, |ui| {
        section(ui, crate::tl!("Moving through the course"));
        if switch(
            ui,
            &mut state.show_nav,
            crate::tl!("Previous and Next buttons"),
            crate::tl!("Off, learners move only with your own buttons and triggers."),
        ) {
            run = Some(json!({ "show_nav": state.show_nav }));
        }
        clear = clear.or(slide_override_note(
            ui,
            course,
            PlayerOverrideField::ShowNav,
            None,
        ));
        if switch(
            ui,
            &mut state.show_submit,
            crate::tl!("Submit button on question slides"),
            crate::tl!("Takes the place of Previous and Next until the question is answered."),
        ) {
            run = Some(json!({ "show_submit": state.show_submit }));
        }
        clear = clear.or(slide_override_note(
            ui,
            course,
            PlayerOverrideField::ShowSubmit,
            None,
        ));
        if switch(
            ui,
            &mut state.swipe_to_navigate,
            crate::tl!("Swipe to navigate"),
            crate::tl!("On touch screens, swipe left for Next and right for Previous."),
        ) {
            run = Some(json!({ "swipe_to_navigate": state.swipe_to_navigate }));
        }
        for (field, label) in [
            (PlayerOverrideField::SwipePrev, "Swipe Previous"),
            (PlayerOverrideField::SwipeNext, "Swipe Next"),
        ] {
            clear = clear.or(slide_override_note(ui, course, field, Some(label)));
        }
        if switch(
            ui,
            &mut state.keyboard_shortcuts,
            crate::tl!("Keyboard shortcuts"),
            crate::tl!(
                "The player's own keys: arrows for Previous and Next, Space, M and C. Tab, Enter, Esc and key triggers always work."
            ),
        ) {
            run = Some(json!({ "keyboard_shortcuts": state.keyboard_shortcuts }));
        }
        let form = Form::new(ui, &[crate::tl!("Next unlocks"), crate::tl!("Seekbar")]);
        ui.add_space(SPACE_XS);
        form.row(ui, crate::tl!("Next unlocks"), |ui, _| {
            ui.vertical(|ui| {
                let names = bool_variable_names(course);
                if let Some(Some(rule)) = next_rule_editor(
                    ui,
                    "course_next_requires",
                    Some(&state.next_requires),
                    false,
                    true,
                    &names,
                ) {
                    run = Some(json!({ "next_requires": rule }));
                }
            });
        });
        clear = clear.or(slide_override_note(
            ui,
            course,
            PlayerOverrideField::NextRequires,
            None,
        ));

        section(ui, crate::tl!("Slide controls"));
        if switch(
            ui,
            &mut state.show_seekbar,
            crate::tl!("Seekbar"),
            crate::tl!("Shows where the slide's timeline is."),
        ) {
            run = Some(json!({ "show_seekbar": state.show_seekbar }));
        }
        clear = clear.or(slide_override_note(
            ui,
            course,
            PlayerOverrideField::ShowSeekbar,
            None,
        ));
        if state.show_seekbar {
            under_check(ui, |ui| {
                let mut mode = state.seekbar;
                let width = (ui.available_width() - 8.0).max(120.0);
                crate::widgets::styled_combo(ui, "course_seekbar_behaviour", width)
                    .selected_text(seekbar_label(mode))
                    .show_ui(ui, |ui| {
                        for choice in [
                            SeekbarBehaviour::Free,
                            SeekbarBehaviour::Locked,
                            SeekbarBehaviour::UntilTimelineEnds,
                        ] {
                            ui.selectable_value(&mut mode, choice, seekbar_label(choice))
                                .on_hover_text(seekbar_hint(choice));
                        }
                    });
                help(ui, seekbar_hint(mode));
                if mode != state.seekbar {
                    run = Some(json!({ "seekbar": mode }));
                }
            });
        }
        for (key, on, label, text) in [
            (
                "show_volume",
                &mut state.show_volume,
                crate::tl!("Volume"),
                crate::tl!("Mute, and how loud sound and video play."),
            ),
            (
                "show_captions",
                &mut state.show_captions,
                crate::tl!("Captions"),
                crate::tl!("The CC button and the caption text size."),
            ),
            (
                "show_speed",
                &mut state.show_speed,
                crate::tl!("Playback speed"),
                crate::tl!("Learners can play the slide slower or faster."),
            ),
            (
                "show_fullscreen",
                &mut state.show_fullscreen,
                crate::tl!("Full screen"),
                crate::tl!("Fill the learner's screen with the course."),
            ),
            (
                "learner_settings",
                &mut state.learner_settings,
                crate::tl!("Accessibility settings"),
                crate::tl!("Larger text, high contrast, less motion and the list of keys."),
            ),
        ] {
            if switch(ui, on, label, text) {
                run = Some(json!({ key: *on }));
            }
        }

        section(ui, crate::tl!("Title and logo"));
        if switch(
            ui,
            &mut state.show_title,
            crate::tl!("Course title"),
            crate::tl!("In the player bar when there is room."),
        ) {
            run = Some(json!({ "show_title": state.show_title }));
        }
        ui.add_space(SPACE_XS);
        let form = Form::new(ui, &[crate::tl!("Logo")]);
        match image_picker(
            ui,
            &form,
            crate::tl!("Logo"),
            "course_player_logo",
            state.logo.as_deref(),
            &editor.media,
        ) {
            Some(ImageChoice::Set(src)) => run = Some(json!({ "logo": src })),
            Some(ImageChoice::Clear) => run = Some(json!({ "logo": null })),
            Some(ImageChoice::Add) => {
                editor
                    .pending_requests
                    .push(EditorRequest::PickPlayerImage {
                        target: PlayerImage::Logo,
                    });
            }
            None => {}
        }
    })
    .response
    .on_disabled_hover_text(crate::tl!("Turn on Show the player bar first"));

    // Not a part of the player bar, so it works while the bar is off.
    section(ui, crate::tl!("On a phone"));
    if switch(
        ui,
        &mut state.phone_column,
        crate::tl!("Phone layout"),
        crate::tl!(
            "On a phone held upright, each slide is one column that scrolls, with text large enough to read."
        ),
    ) {
        run = Some(json!({ "phone_layout": phone_layout_name(state.phone_column) }));
    }
    clear = clear.or(slide_override_note(
        ui,
        course,
        PlayerOverrideField::PhoneLayout,
        None,
    ));
    section(ui, crate::tl!("When a learner comes back"));
    let mut resume = state.resume;
    crate::widgets::styled_combo(ui, "course_resume_mode", 260.0)
        .selected_text(resume_label(resume))
        .show_ui(ui, |ui| {
            for choice in [ResumeMode::Always, ResumeMode::Never, ResumeMode::Ask] {
                ui.selectable_value(&mut resume, choice, resume_label(choice))
                    .on_hover_text(resume_hint(choice));
            }
        });
    help(ui, resume_hint(resume));
    let mut prompt: Option<String> = None;
    if resume == ResumeMode::Ask {
        let form = Form::new(ui, &[crate::tl!("Question")]);
        form.row(ui, crate::tl!("Question"), |ui, _| {
            prompt = resume_prompt_field(ui, course, state);
        });
    }
    if resume != state.resume {
        run = Some(json!({ "resume": resume }));
    }

    if let Some(text) = prompt {
        window.run(
            "course.set_strings",
            json!({ "strings": { "resumePrompt": text } }),
        );
    }
    if let Some(params) = run {
        window.run("course.set_player", params);
    }
    if let Some(field) = clear {
        window.run(
            "course.clear_slide_player_overrides",
            json!({ "field": field.key() }),
        );
    }
}

/// The value of `phone_layout` in a command.
pub(crate) const fn phone_layout_name(column: bool) -> &'static str {
    if column { "column" } else { "scale" }
}

fn show_menu(ui: &mut Ui, window: &mut PlayerWindow) {
    let mut run: Option<Json> = None;
    let mut clear = None;
    let mut hide: Option<(String, bool)> = None;
    let course = &window.draft.course;
    let state = &mut window.settings;
    ui.add_enabled_ui(state.show_bar, |ui| {
        if switch(
            ui,
            &mut state.show_menu,
            crate::tl!("Slide menu"),
            crate::tl!("The list of slides, with Resources and Glossary beside it."),
        ) {
            run = Some(json!({ "show_menu": state.show_menu }));
        }
        clear = slide_override_note(ui, course, PlayerOverrideField::ShowMenu, None);
        ui.add_enabled_ui(state.show_menu, |ui| {
            if switch(
                ui,
                &mut state.show_transcript,
                crate::tl!("Transcript"),
                crate::tl!("Slide notes as a tab beside the menu."),
            ) {
                run = Some(json!({ "show_transcript": state.show_transcript }));
            }
        })
        .response
        .on_disabled_hover_text(crate::tl!("Turn on Slide menu first"));
    })
    .response
    .on_disabled_hover_text(crate::tl!("Turn on Show the player bar first"));

    section(ui, crate::tl!("Menu access"));
    let hint = |mode: NavMode| match mode {
        NavMode::Free => crate::tl!("Learners can open any slide from the menu."),
        NavMode::Restricted => crate::tl!("Learners can open the slides they have already seen."),
        NavMode::Locked => crate::tl!("The menu shows the slides, but none can be opened from it."),
    };
    let mut mode = state.navigation;
    crate::widgets::styled_combo(ui, "course_navigation_mode", 180.0)
        .selected_text(nav_mode_label(mode))
        .show_ui(ui, |ui| {
            for choice in [NavMode::Free, NavMode::Restricted, NavMode::Locked] {
                ui.selectable_value(&mut mode, choice, nav_mode_label(choice))
                    .on_hover_text(hint(choice));
            }
        });
    help(ui, hint(mode));
    if mode != state.navigation {
        run = Some(json!({ "navigation": mode }));
    }

    let tree = if course.menu_tree().is_some() {
        state.menu.show(ui, course)
    } else {
        hide = show_scene_slides(ui, course);
        crate::menu_tree_ui::show_create(ui).into_iter().collect()
    };

    if let Some(params) = run {
        window.run("course.set_player", params);
    }
    if let Some(field) = clear {
        window.run(
            "course.clear_slide_player_overrides",
            json!({ "field": field.key() }),
        );
    }
    if let Some((slide, hide)) = hide {
        window.run(
            "slide.update",
            json!({ "slide": slide, "hide_from_menu": hide }),
        );
    }
    for (id, params) in tree {
        window.run(id, params);
    }
}

/// The scenes and slides with a check box each; returns a slide to hide or show.
fn show_scene_slides(ui: &mut Ui, course: &Course) -> Option<(String, bool)> {
    let mut hide = None;
    section(ui, crate::tl!("Slides in the menu"));
    intro(ui, crate::tl!("Checked slides appear in the player menu."));
    ui.add_space(SPACE_XS);
    for (index, scene) in course.scenes.iter().enumerate() {
        let title = if scene.title.trim().is_empty() {
            let n = index.saturating_add(1).to_string();
            craft_i18n::fmt(crate::tl!("Scene {n}"), &[("n", n.as_str())])
        } else {
            scene.title.clone()
        };
        ui.label(RichText::new(title).color(palette(ui.ctx()).text_secondary));
        ui.indent(("player_menu_scene", scene.id.as_str()), |ui| {
            for slide in &scene.slides {
                let mut shown = !slide.hide_from_menu;
                let name = if slide.title.trim().is_empty() {
                    slide.id.as_str()
                } else {
                    slide.title.as_str()
                };
                if crate::widgets::checkbox(ui, &mut shown, name).changed() {
                    hide = Some((slide.id.clone(), !shown));
                }
            }
        });
    }
    hide
}

fn show_resources(editor: &mut Editor, ui: &mut Ui, window: &mut PlayerWindow) {
    intro(
        ui,
        crate::tl!("Links and files the learner can open from the player's Resources tab."),
    );
    ui.add_space(SPACE_SM);
    let actions = window.settings.resources.show_resources(ui);
    for (id, params) in actions.runs {
        window.run(id, params);
    }
    if let Some(resource) = actions.pick_file {
        editor
            .pending_requests
            .push(EditorRequest::PickResourceFile { resource });
    }
    // The first resource makes the tab, which the preview can then open.
    window.pane = window.category.pane();
}

fn show_glossary(ui: &mut Ui, window: &mut PlayerWindow) {
    intro(
        ui,
        crate::tl!("Words and what they mean, in the player's Glossary tab."),
    );
    ui.add_space(SPACE_SM);
    let actions = window.settings.resources.show_glossary(ui);
    for (id, params) in actions.runs {
        window.run(id, params);
    }
    window.pane = window.category.pane();
}

fn show_buttons(ui: &mut Ui, window: &mut PlayerWindow) {
    if !window.settings.show_bar {
        ui.colored_label(
            palette(ui.ctx()).warning,
            crate::tl!("Turn on Show the player bar first"),
        );
    }
    let runs = window.settings.buttons.show(ui, &window.draft.course);
    for (id, params) in runs {
        window.run(id, params);
    }
}

fn show_colours(editor: &mut Editor, ui: &mut Ui, window: &mut PlayerWindow) {
    use crate::player_look_ui::{show_corners, show_font, show_source};
    let player = window.draft.course.theme.player.clone();
    let mut patch = show_source(ui, &player);
    if player.colors.is_own() {
        patch = patch.or(show_own_colours(ui, window));
        patch = patch.or(window.look.show_colors(ui, &player));
    }
    patch = patch.or(show_corners(ui, &player));
    patch = patch.or(show_font(editor, ui, &player, &mut window.fonts));
    if let Some(params) = patch {
        window.run("course.set_theme", params);
    }
}

/// The light or dark mode, the bar's colours and the accent.
fn show_own_colours(ui: &mut Ui, window: &mut PlayerWindow) -> Option<Json> {
    use crate::properties::{is_committed, show_color_field};
    let mut patch: Option<Json> = None;
    let theme = &window.draft.course.theme;

    section(ui, crate::tl!("Background and menu"));
    ui.horizontal(|ui| {
        for (mode, label, bar, bar_text) in [
            (
                ChromeMode::Dark,
                crate::tl!("Dark"),
                coursecraft_course::default_bar_color().0,
                coursecraft_course::default_bar_text_color().0,
            ),
            (
                ChromeMode::Light,
                crate::tc!("theme", "Light"),
                LIGHT_BAR_COLOR.to_owned(),
                LIGHT_BAR_TEXT_COLOR.to_owned(),
            ),
        ] {
            if ui
                .selectable_label(theme.player.mode == mode, label)
                .clicked()
            {
                patch = Some(json!({ "player_mode": mode, "bar": bar, "bar_text": bar_text }));
            }
        }
    });
    help(
        ui,
        crate::tl!("Sets the ground around the slide, the menu and matching bar colours."),
    );

    section(ui, crate::tl!("Player bar"));
    for (label, key, id, buffer, saved) in [
        (
            crate::i18n::looked_up_later("Bar fill"),
            "bar",
            "player_props_bar",
            &mut window.bar,
            &theme.player.bar.0,
        ),
        (
            crate::i18n::looked_up_later("Bar text"),
            "bar_text",
            "player_props_bar_text",
            &mut window.bar_text,
            &theme.player.bar_text.0,
        ),
    ] {
        let (response, valid) = show_color_field(ui, label, buffer, id);
        if patch.is_none() && is_committed(&response, ui) && valid && buffer.trim() != saved {
            patch = Some(json!({ key: buffer.trim() }));
        }
    }

    if theme.player.accent.is_some() {
        return patch;
    }
    section(ui, crate::tl!("Accent"));
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
        if let Some(color) =
            coursecraft_render::parse_color(&theme.effective_slot(ThemeColorSlot::Accent))
        {
            ui.painter().rect_filled(rect, 4.0, color);
        }
        ui.label(crate::tl!("Accent 1"));
    });
    help(
        ui,
        crate::tl!("The player uses the theme's Accent 1. Change it under Design › Colours."),
    );
    patch
}

fn show_captions(editor: &mut Editor, ui: &mut Ui, window: &mut PlayerWindow) {
    intro(
        ui,
        crate::tl!(
            "How captions look by default. Learners can still make them larger from the Aa button in the player."
        ),
    );
    ui.add_space(SPACE_SM);
    let mut patch: Option<Json> = None;
    let form = Form::new(
        ui,
        &[
            crate::tl!("Font"),
            crate::tl!("Size"),
            crate::tl!("Text colour"),
            crate::tl!("Box colour"),
            crate::tl!("Box opacity"),
            crate::tl!("Position"),
        ],
    );
    editor.ui.properties_lists.ensure(
        editor.session.revision,
        &editor.session.course,
        &editor.media,
    );
    form.row(ui, crate::tl!("Font"), |ui, _| {
        ui.horizontal_wrapped(|ui| {
            let shown = window
                .settings
                .caption_font
                .clone()
                .unwrap_or_else(|| crate::tl!("Player font").to_owned());
            let state = &mut editor.ui;
            let picked = show_font_picker(
                ui,
                "course_caption_font",
                &shown,
                None,
                false,
                &state.properties_lists.font_families,
                &mut state.properties.recent_fonts,
                state.system_fonts.as_deref(),
                &mut state.properties.system_fonts_list_requested,
                &mut state.properties.system_font_search,
                &mut editor.pending_requests,
            );
            match picked {
                Some(FontPickerAction::PickCourseOrRecent { family, .. }) => {
                    patch = Some(json!({ "font": family }));
                }
                Some(FontPickerAction::PickSystem { family, .. }) => {
                    patch = Some(json!({ "font": family.as_str() }));
                    window.fonts.push(family);
                }
                Some(FontPickerAction::AddFont) => {
                    editor.pending_requests.push(EditorRequest::PickFonts);
                }
                None => {}
            }
            if window.settings.caption_font.is_some()
                && ui.button(crate::tl!("Use player font")).clicked()
            {
                patch = Some(json!({ "font": null }));
            }
        });
    });
    let state = &mut window.settings;
    form.row(ui, crate::tl!("Size"), |ui, _| {
        let response = ui.add(
            DragValue::new(&mut state.caption_size_pct)
                .range(1.5..=15.0)
                .speed(0.1)
                .max_decimals(1)
                .suffix(" %"),
        );
        if number_committed(&response) && state.caption_size_pct.is_finite() {
            let permille = (state.caption_size_pct * 10.0).round() as i64;
            patch = Some(json!({ "size_permille": permille }));
        }
    });
    form.help(ui, crate::tl!("A share of the slide's height."));
    let saved = &window.draft.course.player.caption_style;
    for (label, key, id, buffer, saved) in [
        (
            crate::tl!("Text colour"),
            "text_color",
            "course_caption_text",
            &mut state.caption_text,
            &saved.text_color,
        ),
        (
            crate::tl!("Box colour"),
            "background_color",
            "course_caption_background",
            &mut state.caption_background,
            &saved.background_color,
        ),
    ] {
        form.row(ui, label, |ui, _| {
            let (response, _) = crate::properties::show_color_field(ui, "", buffer, id);
            if crate::properties::is_committed(&response, ui) {
                if let Some(hex) = caption_hex(buffer) {
                    if hex != *saved {
                        patch = Some(json!({ key: hex }));
                    }
                } else {
                    // Not a colour: show the saved one again instead of keeping the typo.
                    buffer.clone_from(saved);
                }
            }
        });
    }
    form.row(ui, crate::tl!("Box opacity"), |ui, _| {
        let response = ui.add(
            DragValue::new(&mut state.caption_opacity)
                .range(0.0..=100.0)
                .speed(1.0)
                .max_decimals(0)
                .suffix(" %"),
        );
        if number_committed(&response) && state.caption_opacity.is_finite() {
            let opacity = state.caption_opacity.round() as i64;
            patch = Some(json!({ "background_opacity": opacity }));
        }
    });
    form.row(ui, crate::tl!("Position"), |ui, _| {
        ui.horizontal(|ui| {
            for (choice, key, label) in [
                (CaptionPosition::Bottom, "bottom", crate::tl!("Bottom")),
                (CaptionPosition::Top, "top", crate::tl!("Top")),
            ] {
                let on = state.caption_position == choice;
                if ui.selectable_label(on, label).clicked() && !on {
                    patch = Some(json!({ "position": key }));
                }
            }
        });
    });
    if let Some(patch) = patch {
        window.run("course.set_player", json!({ "caption_style": patch }));
    }
}

/// A number is committed when the drag stops or a typed value changes it.
fn number_committed(response: &egui::Response) -> bool {
    response.drag_stopped() || (response.changed() && !response.dragged())
}

fn show_labels(ui: &mut Ui, window: &mut PlayerWindow) {
    intro(
        ui,
        crate::tl!("The player's own words. Change one to match your course or its language."),
    );
    ui.add_space(SPACE_SM);
    let course = &window.draft.course;
    let state = &mut window.settings;
    let own: Vec<String> = course
        .strings
        .keys()
        .filter(|key| coursecraft_course::chrome_string_default(key).is_some())
        .cloned()
        .collect();
    let mut reset = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 100.0).clamp(80.0, 260.0);
        crate::widgets::text_field(
            ui,
            TextEdit::singleline(&mut state.label_search)
                .hint_text(crate::tl!("Search labels…"))
                .align(crate::i18n::text_edit_align())
                .desired_width(width),
        );
        reset = ui
            .add_enabled(!own.is_empty(), egui::Button::new(crate::tl!("Reset All")))
            .on_disabled_hover_text(crate::tl!("No custom text labels to reset"))
            .clicked();
    });
    ui.add_space(SPACE_SM);
    let mut updates = Vec::new();
    let query = state.label_search.trim().to_ascii_lowercase();
    show_labels_grid(ui, course, state, &query, &mut updates);
    let strings: serde_json::Map<String, Json> = if reset {
        own.into_iter().map(|key| (key, Json::Null)).collect()
    } else {
        updates.into_iter().collect()
    };
    if !strings.is_empty() {
        window.run("course.set_strings", json!({ "strings": strings }));
    }
}

/// The slide the preview shows: the one being edited, else the course's first.
fn preview_slide(editor: &Editor, course: &Course) -> String {
    let selected = editor.selection.slide.as_str();
    course
        .slides()
        .find(|s| s.id == selected && s.draw.is_none())
        .or_else(|| course.slides().next())
        .map(|s| s.id.clone())
        .unwrap_or_default()
}

fn show_preview(editor: &mut Editor, ui: &mut Ui, window: &mut PlayerWindow) {
    let panes = PreviewPane::available(&window.draft.course);
    // A tab with nothing in it yet is not in the player: show the slide.
    let shown = if panes.contains(&window.pane) {
        window.pane
    } else {
        PreviewPane::Slide
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(crate::tl!("Preview")).strong());
        ui.add_space(SPACE_XS);
        for pane in panes {
            if ui.selectable_label(shown == pane, pane.label()).clicked() {
                window.pane = pane;
            }
        }
    });
    ui.add_space(SPACE_XS);
    let slide = preview_slide(editor, &window.draft.course);
    let size = vec2(ui.available_width() - 2.0, ui.available_height() - 4.0);
    let source = crate::MemoryMediaSource::from_store(&editor.media);
    window.preview.show(
        ui,
        size,
        &window.draft.course,
        window.version,
        &slide,
        shown,
        (&mut editor.media_cache, &source),
    );
}

fn show_footer(
    editor: &mut Editor,
    dialog: &mut crate::dialog::DialogUi<'_>,
    window: &mut PlayerWindow,
) -> Option<Close> {
    let ((), clicked) = dialog.actions_with(Actions::cancel_and(crate::tl!("Apply")), |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(crate::tl!("Save Player…"))
                .on_hover_text(crate::tl!(
                    "Save these settings to a file, to use in other courses"
                ))
                .clicked()
            {
                window.flush();
                save_preset(editor, window);
            }
            if ui
                .button(crate::tl!("Import Player…"))
                .on_hover_text(crate::tl!("Load settings saved from another course"))
                .clicked()
            {
                window.flush();
                editor
                    .pending_requests
                    .push(EditorRequest::ImportPlayerSettings);
            }
        });
        if let Some((text, error)) = &window.message {
            let p = palette(ui.ctx());
            let color = if *error { p.danger } else { p.text_secondary };
            // The rest of the row, without the two buttons at its end.
            let width = (ui.available_width() - 210.0).max(40.0);
            ui.scope(|ui| {
                ui.set_max_width(width);
                ui.add(
                    egui::Label::new(RichText::new(text).size(SIZE_SMALL).color(color)).truncate(),
                )
                .on_hover_text(text);
            });
        }
    });
    match clicked {
        Some(Action::Primary) => Some(Close::Apply),
        Some(_) => Some(Close::Cancel),
        None => None,
    }
}

/// Ask the app to save the draft's player settings as a `.ccplayer.json` file.
fn save_preset(editor: &mut Editor, window: &mut PlayerWindow) {
    let saved = window
        .draft
        .execute("course.export_player", &json!({}))
        .map_err(|e| e.to_string())
        .and_then(|preset| serde_json::to_string_pretty(&preset).map_err(|e| e.to_string()));
    match saved {
        Ok(text) => editor.request(EditorRequest::SaveText {
            text,
            file_name: format!("{}.ccplayer.json", preset_slug(&window.draft.course.title)),
        }),
        Err(error) => {
            window.message = Some((
                crate::i18n::translate_with(
                    "Couldn't write player settings: {error}",
                    &[("error", &error)],
                ),
                true,
            ));
        }
    }
}

fn preset_slug(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "player".to_owned()
    } else {
        slug.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_font_is_added_when_the_captions_or_the_player_use_it() {
        let mut course = Session::blank("Fonts").course;
        let picked =
            ["Tried Only", "Player Sans", "Caption Sans", "Player Sans"].map(str::to_owned);
        assert!(fonts_to_add(&course, &picked).is_empty());
        course.theme.player.font = Some("Player Sans".to_owned());
        course.player.caption_style.font = Some("Caption Sans".to_owned());
        assert_eq!(
            fonts_to_add(&course, &picked),
            ["Player Sans", "Caption Sans"]
        );
    }

    #[test]
    fn apply_asks_for_the_players_font() {
        let mut editor = Editor::new(Session::blank("Fonts").course);
        editor.open_player_window();
        let mut window = editor.player_window.take().expect("window");
        window.run("course.set_theme", json!({ "player_font": "Player Sans" }));
        window.fonts.push("Player Sans".to_owned());
        assert!(apply(&mut editor, &mut window));
        assert!(editor.pending_requests.iter().any(|request| matches!(
            request,
            EditorRequest::AddSystemFont { family, .. } if family == "Player Sans"
        )));
    }
}
