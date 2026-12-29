//! Regression tests for multi-language editing, modal/tool dialog keyboard isolation,
//! unsaved draft detection, quiz same-frame edits, component triggers, and localization.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cognitive_complexity
)]

use coursecraft_course::{Course, ObjectKind, QuestionKind};
use coursecraft_ui_egui::course_settings::CourseSettingsTab;
use coursecraft_ui_egui::coursecraft_render::{SlideTransform, ThemeMode, ThemePref, apply_style};
use coursecraft_ui_egui::dock::LayoutPrefs;
use coursecraft_ui_egui::languages::TranslationsCategory;
use coursecraft_ui_egui::{Editor, EditorRequest, all_triggers, chart_data, contrast_fix};
use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use serde_json::json;

struct Harness {
    ctx: Context,
    editor: Editor,
    screen_rect: Rect,
    time: f64,
}

impl Harness {
    fn new(course: Course) -> Self {
        Self::with_size(course, (1280.0, 900.0))
    }

    fn with_size(course: Course, (w, h): (f32, f32)) -> Self {
        let ctx = Context::default();
        ctx.enable_accesskit();
        apply_style(&ctx, ThemeMode::Dark);
        let mut style = (*ctx.global_style()).clone();
        style.animation_time = 0.0;
        ctx.set_global_style(style);
        let mut editor = Editor::new(course);
        editor.set_layout_prefs(&LayoutPrefs {
            ribbon: false,
            docked: false,
            workspace: None,
            ..LayoutPrefs::default()
        });
        editor.set_theme_pref(ThemePref::Dark);
        editor.set_file_ops_available(true);
        Self {
            ctx,
            editor,
            screen_rect: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
            time: 0.0,
        }
    }

    fn frame_with_shapes(
        &mut self,
        events: Vec<Event>,
    ) -> (Vec<EditorRequest>, Vec<egui::epaint::ClippedShape>) {
        self.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(self.screen_rect),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut reqs = Vec::new();
        let out = self.ctx.run_ui(raw, |ui| {
            reqs = self.editor.show(ui);
        });
        let shapes = out.shapes.clone();
        out.drop_without_applying_deltas();
        (reqs, shapes)
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<EditorRequest> {
        self.frame_with_shapes(events).0
    }

    fn idle(&mut self) {
        let _ = self.frame(Vec::new());
    }

    fn press_key(&mut self, key: Key) {
        let _ = self.frame(vec![
            Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        self.idle();
    }

    fn click(&mut self, pos: Pos2) {
        let _ = self.frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        let _ = self.frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        self.idle();
    }

    fn double_click(&mut self, pos: Pos2) {
        self.click(pos);
        self.click(pos);
    }

    fn type_text(&mut self, s: &str) {
        let _ = self.frame(vec![Event::Text(s.to_owned())]);
        self.idle();
    }

    fn all_texts(&mut self) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let r = t.visual_bounding_rect();
                    let r = if r.is_positive() {
                        r
                    } else {
                        t.galley.rect.translate(t.pos.to_vec2())
                    };
                    out.push((t.galley.text().to_owned(), r));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        let (_, shapes) = self.frame_with_shapes(Vec::new());
        let mut out = Vec::new();
        for cs in &shapes {
            walk(&cs.shape, &mut out);
        }
        out
    }

    fn select_object(&mut self, id: &str) {
        self.editor.selection.object = Some(id.to_owned());
        self.editor.selection.also.clear();
    }

    fn slide_point(&self, x: f32, y: f32) -> Pos2 {
        let rect = self.editor.ui.last_slide_rect.expect("slide rect");
        let t = SlideTransform::fit(rect, self.editor.session.course.slide_size)
            .expect("slide transform");
        t.to_screen_pos(pos2(x, y))
    }

    fn find_text(&mut self, label: &str) -> Option<Pos2> {
        self.all_texts()
            .into_iter()
            .find(|(t, _)| t == label)
            .map(|(_, r)| r.center())
    }
}

fn simple_course() -> Course {
    Course::from_json(
        r##"{
          "schema_version": 1,
          "id": "editor-test-course",
          "title": "Sample Course",
          "slide_size": { "w": 960, "h": 540 },
          "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
              "id": "s1",
              "title": "Slide 1",
              "duration_ms": 5000,
              "objects": [
                {
                  "id": "txt1",
                  "name": "Greeting",
                  "kind": { "type": "text", "text": "Hello world" },
                  "frame": { "x": 80, "y": 80, "w": 300, "h": 60 }
                },
                {
                  "id": "shp1",
                  "name": "Blank Box",
                  "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
                  "frame": { "x": 80, "y": 200, "w": 220, "h": 80 }
                }
              ]
            }]
          }]
        }"##,
    )
    .expect("valid course")
}

// =========================================================================
// 1. Shortcuts blocked behind modal and tool dialogs
// =========================================================================

#[test]
fn dialogs_and_tool_windows_block_canvas_delete() {
    // About dialog
    {
        let mut h = Harness::new(simple_course());
        h.select_object("txt1");
        h.editor.ui.show_about = true;
        h.idle();
        h.press_key(Key::Delete);
        h.press_key(Key::Backspace);
        assert!(
            h.editor.session.course.scenes[0].slides[0]
                .objects
                .iter()
                .any(|o| o.id == "txt1"),
            "About dialog must block Delete/Backspace from deleting canvas objects"
        );
    }

    // Make narration again dialog
    {
        let mut h = Harness::new(simple_course());
        h.select_object("txt1");
        h.editor.ui.narration_again.open = true;
        h.idle();
        h.press_key(Key::Delete);
        assert!(
            h.editor.session.course.scenes[0].slides[0]
                .objects
                .iter()
                .any(|o| o.id == "txt1"),
            "Make narration again dialog must block Delete"
        );
    }

    // All triggers tool window
    {
        let mut h = Harness::new(simple_course());
        h.select_object("txt1");
        all_triggers::open(&mut h.editor);
        h.idle();
        h.press_key(Key::Delete);
        assert!(
            h.editor.session.course.scenes[0].slides[0]
                .objects
                .iter()
                .any(|o| o.id == "txt1"),
            "All triggers window must block canvas Delete"
        );
    }

    // Hard-to-read colours tool window
    {
        let mut h = Harness::new(simple_course());
        h.select_object("txt1");
        contrast_fix::open(&mut h.editor);
        h.idle();
        h.press_key(Key::Delete);
        assert!(
            h.editor.session.course.scenes[0].slides[0]
                .objects
                .iter()
                .any(|o| o.id == "txt1"),
            "Hard-to-read colours window must block canvas Delete"
        );
    }
}

#[test]
fn canvas_translation_closing_modal_blocks_canvas_delete() {
    let course = Course::from_json(
        r##"{
          "schema_version": 1,
          "id": "canvas-tr-modal",
          "title": "Canvas Tr",
          "slide_size": { "w": 960, "h": 540 },
          "variables": [{ "name": "score", "value": 0 }],
          "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
              "id": "s1",
              "title": "Slide 1",
              "objects": [{
                "id": "txt1",
                "name": "ScoreText",
                "kind": { "type": "text", "text": "Score: %score%" },
                "frame": { "x": 80, "y": 80, "w": 300, "h": 60 }
              }]
            }]
          }]
        }"##,
    )
    .expect("valid course");
    let mut h = Harness::new(course);
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("add fr");
    h.editor.show_canvas_language(Some("fr"));
    h.select_object("txt1");
    h.idle();

    let pt = h.slide_point(200.0, 110.0);
    h.double_click(pt);
    h.idle();

    let field = h.find_text("Translation").expect("Translation hint");
    h.click(field);
    h.type_text("Score sans variable");
    h.press_key(Key::Escape);
    h.idle();
    assert!(
        h.find_text("Keep editing").is_some(),
        "unsaved/refused canvas translation should open the closing confirmation modal"
    );

    h.press_key(Key::Delete);
    assert!(
        h.editor.session.course.scenes[0].slides[0]
            .objects
            .iter()
            .any(|o| o.id == "txt1"),
        "canvas translation closing modal must block Delete"
    );
}

// =========================================================================
// 2. Escape handling in Components, Translations, Chart data, and Player
// =========================================================================

#[test]
fn components_inline_rename_escape_cancels_rename_not_dialog() {
    let mut h = Harness::new(simple_course());
    h.editor.selection.slide = "s1".to_owned();
    h.select_object("txt1");
    let comp_id = h
        .editor
        .create_component("Header")
        .expect("create component");
    h.editor.ui.components.open = true;
    h.idle();

    let rename_pos = h.find_text("Rename").expect("Rename button");
    h.click(rename_pos);
    h.idle();
    assert!(h.editor.ui.components.rename.is_some());

    h.press_key(Key::Escape);
    assert!(h.editor.ui.components.rename.is_none());
    assert_eq!(
        h.editor.session.course.component(&comp_id).unwrap().title,
        "Header"
    );
    assert!(
        h.editor.ui.components.open,
        "Escape during inline rename must cancel rename without closing Components"
    );
}

#[test]
fn translations_escape_closes_import_report_first_and_cancels_subforms() {
    // Import report above Translations
    {
        let mut h = Harness::new(simple_course());
        h.editor.ui.languages.open = true;
        h.editor.ui.translation_report = Some("Applied 1 translation".to_owned());
        h.idle();

        h.press_key(Key::Escape);
        assert!(h.editor.ui.translation_report.is_none());
        assert!(
            h.editor.ui.languages.open,
            "Escape with Import report open must close only the report"
        );
    }

    // Add language sub-form: Escape cancels sub-form, Enter submits
    {
        let mut h = Harness::new(simple_course());
        h.editor.ui.languages.open = true;
        h.editor.ui.languages.category = TranslationsCategory::Languages;
        h.idle();

        let add_btn = h.find_text("Add language…").expect("Add language button");
        h.click(add_btn);
        h.idle();
        assert!(h.find_text("Cancel").is_some());

        h.press_key(Key::Escape);
        assert!(
            h.editor.ui.languages.open,
            "Escape in Add language sub-form must cancel the form without closing Translations"
        );
        assert!(h.find_text("Add language…").is_some());
    }
}

#[test]
fn chart_data_escape_closes_paste_box_first_and_keeps_dirty_edits() {
    let mut h = Harness::new(simple_course());
    let res = h
        .editor
        .run(
            "chart.insert",
            json!({
                "slide": "s1",
                "chart_kind": "column",
                "categories": ["Q1", "Q2"],
                "series": [{ "name": "Sales", "values": [10.0, 20.0] }]
            }),
        )
        .expect("insert chart");
    let chart_id = res["id"].as_str().unwrap().to_owned();
    chart_data::open(&mut h.editor, "s1", &chart_id);
    h.idle();

    // Open paste box while dirty: first Escape closes only the paste box.
    {
        let grid = h.editor.ui.chart_data.as_mut().expect("chart_data open");
        grid.series[0].cells[0] = "999".to_owned();
        grid.dirty = true;
        grid.paste_box_open = true;
    }
    h.idle();

    h.press_key(Key::Escape);
    let grid = h
        .editor
        .ui
        .chart_data
        .as_ref()
        .expect("chart_data still open");
    assert!(!grid.paste_box_open, "first Escape should close paste box");

    // Second Escape with dirty edits must keep Chart data open.
    h.press_key(Key::Escape);
    assert!(
        h.editor.ui.chart_data.is_some(),
        "Escape with dirty edits in Chart data must not discard edits"
    );

    // When clean, Escape closes Chart data.
    h.editor.ui.chart_data.as_mut().unwrap().dirty = false;
    h.idle();
    h.press_key(Key::Escape);
    assert!(h.editor.ui.chart_data.is_none());
}

#[test]
fn player_window_escape_keeps_uncommitted_typed_text_and_closes_when_clean() {
    let mut h = Harness::new(simple_course());
    h.editor.open_player_window();
    h.idle();

    // Clean Player window closes on Escape.
    assert!(!h.editor.has_unsaved_dialog_edits());
    h.press_key(Key::Escape);
    assert!(h.editor.player_window.is_none());

    // Open again, switch to Colours, click the Bar fill hex field inside the Player window,
    // and type without leaving the field.
    h.editor.open_player_window();
    h.idle();
    let colours = h.find_text("Colours").expect("Colours category");
    h.click(colours);
    h.idle();

    let bar_hex = h.editor.session.course.theme.player.bar.0.clone();
    let hex_pos = h
        .all_texts()
        .into_iter()
        .find(|(t, _)| t.eq_ignore_ascii_case(&bar_hex))
        .map(|(_, r)| r.center())
        .expect("Bar fill hex field inside Player window");
    h.click(hex_pos);
    h.type_text("123");
    h.idle();

    assert!(
        h.editor.has_unsaved_dialog_edits(),
        "uncommitted hex text in Player window must count as unsaved dialog edits"
    );
    h.press_key(Key::Escape);
    assert!(
        h.editor.player_window.is_some(),
        "Escape with uncommitted typed text in Player window must keep it open"
    );
}

// =========================================================================
// 3. Editing a slide while another language is shown
// =========================================================================

#[test]
fn canvas_double_click_empty_shape_in_other_language_never_edits_main_language() {
    let mut h = Harness::new(simple_course());
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("add fr");
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "fr", "id": "slide/s1/object/txt1/text", "text": "Bonjour le monde" }),
        )
        .expect("translate txt1");
    h.editor.show_canvas_language(Some("fr"));
    h.idle();

    let pt = h.slide_point(190.0, 240.0);
    h.double_click(pt);
    assert!(
        h.editor.ui.inline_edit.is_none(),
        "double-clicking an empty shape in another language must not open main-language inline edit"
    );
    h.type_text("French label");
    h.press_key(Key::Escape);

    let shp_text = match &h.editor.session.course.scenes[0].slides[0].objects[1].kind {
        ObjectKind::Shape { text, .. } => text.clone(),
        other => panic!("expected Shape, got {other:?}"),
    };
    assert_eq!(shp_text, None, "main-language shape text must remain empty");
    assert!(
        h.editor
            .ui
            .status_message
            .as_ref()
            .is_some_and(|(m, _)| m.contains("main language")),
        "a plain notice should instruct adding text in the main language first"
    );
}

#[test]
fn canvas_double_click_question_in_other_language_edits_translation_not_question_panel() {
    let mut h = Harness::new(simple_course());
    h.editor
        .run(
            "question.set",
            json!({
                "slide": "s1",
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "What is 2 + 2?",
                    "choices": [
                        { "id": "c1", "text": "3", "correct": false },
                        { "id": "c2", "text": "4", "correct": true }
                    ]
                }
            }),
        )
        .expect("add question");
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("add fr");
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "fr", "id": "slide/s1/question/prompt", "text": "Combien font 2 + 2 ?" }),
        )
        .expect("translate prompt");
    h.editor.show_canvas_language(Some("fr"));
    h.idle();

    let prompt_pos = h
        .find_text("Combien font 2 + 2 ?")
        .expect("French question prompt on canvas");
    h.double_click(prompt_pos);
    h.idle();

    assert_ne!(
        h.editor.ui.bottom_tab,
        coursecraft_ui_egui::BottomTab::Question,
        "double-clicking a translated question must not open the main-language Question panel"
    );
    assert!(
        h.find_text("What is 2 + 2?").is_some(),
        "double-clicking a translated question should open in-place canvas translation showing the main prompt"
    );
}

#[test]
fn properties_in_other_language_edits_translated_units_and_shows_notice_when_missing() {
    let mut h = Harness::with_size(simple_course(), (1280.0, 1400.0));
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("add fr");
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "fr", "id": "slide/s1/object/txt1/text", "text": "Bonjour" }),
        )
        .expect("translate txt1");
    h.editor.show_canvas_language(Some("fr"));
    h.select_object("txt1");
    h.idle();
    h.idle();

    // Properties buffer shows the French translation, and editing it updates French, never main.
    assert_eq!(h.editor.ui.properties.text_body, "Bonjour");
    h.editor.ui.properties.text_body = "Salut le monde".to_owned();
    h.editor.flush_pending_edits();

    let main_text = match &h.editor.session.course.scenes[0].slides[0].objects[0].kind {
        ObjectKind::Text { text, .. } => text.clone(),
        other => panic!("expected Text, got {other:?}"),
    };
    assert_eq!(
        main_text, "Hello world",
        "main language text must stay intact"
    );
    assert_eq!(
        h.editor.session.course.languages[0]
            .texts
            .get("slide/s1/object/txt1/text")
            .map(|t| t.text.as_str()),
        Some("Salut le monde"),
        "French translation must receive the Properties edit"
    );

    // Selecting an empty shape (no main-language text unit) must show a notice and never mutate main.
    h.select_object("shp1");
    coursecraft_ui_egui::panels::open_at(
        &mut h.editor,
        coursecraft_ui_egui::dock::Panel::Properties,
        Some(coursecraft_ui_egui::panels::Section::ObjectText),
    );
    h.idle();
    h.idle();
    let texts = h.all_texts();
    assert!(
        texts
            .iter()
            .any(|(t, _)| t.contains("Add the text in the main language first")),
        "Properties should tell the author to add the text in the main language first"
    );
    let shp_text = match &h.editor.session.course.scenes[0].slides[0].objects[1].kind {
        ObjectKind::Shape { text, .. } => text.clone(),
        other => panic!("expected Shape, got {other:?}"),
    };
    assert_eq!(shp_text, None);
}

// =========================================================================
// 4. Unsaved dialog draft detection (never silently applied on flush)
// =========================================================================

#[test]
fn unsaved_dialog_edits_reported_without_mutating_course_on_flush() {
    let mut h = Harness::new(simple_course());
    let saved_rev = h.editor.session.revision;
    assert!(!h.editor.has_unsaved_dialog_edits());

    // Open Player window unchanged: must NOT count as unsaved.
    h.editor.open_player_window();
    h.idle();
    assert!(!h.editor.has_unsaved_dialog_edits());

    // Make a draft change in Player window: must count as unsaved, and flush_pending_edits
    // must NOT silently apply it into the course.
    let colours = h.find_text("Colours").expect("Colours category");
    h.click(colours);
    h.idle();
    let from_theme = h
        .find_text("From the theme")
        .expect("From the theme option");
    h.click(from_theme);
    h.idle();
    assert!(h.editor.has_unsaved_dialog_edits());
    h.editor.flush_pending_edits();
    assert_eq!(
        h.editor.session.revision, saved_rev,
        "flush_pending_edits must not silently apply modal dialog drafts"
    );
    h.editor.player_window = None;
    assert!(!h.editor.has_unsaved_dialog_edits());

    // Open Chart data unchanged vs dirty.
    let chart_id = h
        .editor
        .run(
            "chart.insert",
            json!({
                "slide": "s1",
                "chart_kind": "column",
                "categories": ["A", "B"],
                "series": [{ "name": "One", "values": [1.0, 2.0] }]
            }),
        )
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    chart_data::open(&mut h.editor, "s1", &chart_id);
    assert!(!h.editor.has_unsaved_dialog_edits());
    h.editor.ui.chart_data.as_mut().unwrap().dirty = true;
    assert!(h.editor.has_unsaved_dialog_edits());
    h.editor.ui.chart_data = None;
    assert!(!h.editor.has_unsaved_dialog_edits());
}

#[cfg(debug_assertions)]
#[test]
fn unsaved_dialog_checks_cache_player_course_comparisons_across_unchanged_frames() {
    let mut h = Harness::new(simple_course());
    h.editor.open_player_window();
    h.idle();

    // Untouched Player window: repeated calls never compare whole courses.
    coursecraft_ui_egui::unsaved_check_counts::reset_all();
    for _ in 0..10 {
        assert!(!h.editor.has_unsaved_dialog_edits());
    }
    assert_eq!(
        coursecraft_ui_egui::unsaved_check_counts::player_course_compare_count(),
        0,
        "untouched Player window must not compare whole courses"
    );

    // Make one draft edit in Player window: first check compares once, repeated checks hit cache.
    let colours = h.find_text("Colours").expect("Colours category");
    h.click(colours);
    h.idle();
    let from_theme = h
        .find_text("From the theme")
        .expect("From the theme option");
    h.click(from_theme);
    h.idle();

    coursecraft_ui_egui::unsaved_check_counts::reset_all();
    for _ in 0..10 {
        assert!(h.editor.has_unsaved_dialog_edits());
    }
    assert!(
        coursecraft_ui_egui::unsaved_check_counts::player_course_compare_count() <= 1,
        "repeated checks with unchanged revision and draft must compare whole courses at most once (got {})",
        coursecraft_ui_egui::unsaved_check_counts::player_course_compare_count()
    );
}

// =========================================================================
// 5. All triggers includes component triggers
// =========================================================================

#[test]
fn all_triggers_lists_component_triggers_opens_component_and_bulk_edits() {
    let mut h = Harness::new(simple_course());
    h.editor.selection.slide = "s1".to_owned();
    h.select_object("txt1");
    let comp_id = h
        .editor
        .create_component("Nav Bar")
        .expect("create component");
    h.editor
        .run("object.delete", json!({ "slide": "s1", "object": "txt1" }))
        .expect("delete copy on s1");
    h.editor
        .run(
            "trigger.add",
            json!({
                "slide": comp_id,
                "trigger": {
                    "when": { "event": "timeline_starts" },
                    "action": { "action": "stop_all_media" }
                }
            }),
        )
        .expect("add trigger on component");

    all_triggers::open(&mut h.editor);
    h.idle();
    h.idle();

    let texts = h.all_texts();
    assert!(
        texts.iter().any(|(t, _)| t.contains("Component: Nav Bar")),
        "All triggers must list component triggers with the component's name"
    );

    // Bulk disable via trigger.edit_many works on component triggers too.
    h.editor
        .run(
            "trigger.edit_many",
            json!({
                "triggers": [{ "slide": comp_id, "layer": null, "index": 0 }],
                "edit": "disable"
            }),
        )
        .expect("bulk disable component trigger");
    assert!(h.editor.session.course.components[0].triggers[0].disabled);
}

// =========================================================================
// 6. Multiple quizzes same-frame rename + checkbox both apply
// =========================================================================

#[test]
fn multiple_quizzes_same_frame_rename_and_checkbox_both_apply() {
    let course = Course::from_json(
        r##"{
          "schema_version": 1,
          "id": "multi-quiz-test",
          "title": "Multi Quiz",
          "slide_size": { "w": 960, "h": 540 },
          "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [
              {
                "id": "q1",
                "title": "Q1",
                "question": {
                  "kind": "true_false",
                  "prompt": "Sky is blue?",
                  "choices": [
                    { "id": "t", "text": "True", "correct": true },
                    { "id": "f", "text": "False", "correct": false }
                  ]
                }
              },
              {
                "id": "r1",
                "title": "Results 1",
                "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
              },
              {
                "id": "q2",
                "title": "Q2",
                "question": {
                  "kind": "true_false",
                  "prompt": "Water is wet?",
                  "choices": [
                    { "id": "t", "text": "True", "correct": true },
                    { "id": "f", "text": "False", "correct": false }
                  ]
                }
              },
              {
                "id": "r2",
                "title": "Results 2",
                "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
              }
            ]
          }]
        }"##,
    )
    .expect("valid course");

    let mut h = Harness::new(course);
    h.editor
        .run(
            "quiz.insert",
            json!({ "slide": "r1", "questions": ["q1"], "title": "Quiz One" }),
        )
        .expect("quiz 1");
    h.editor
        .run(
            "quiz.insert",
            json!({ "slide": "r2", "questions": ["q2"], "title": "Quiz Two" }),
        )
        .expect("quiz 2");

    h.editor.ui.show_course_settings_window = true;
    h.editor.ui.course_settings.tab = CourseSettingsTab::Quiz;
    h.idle();
    h.idle();

    let q1_hdr = h.find_text("Quiz One").expect("Quiz One header");
    h.click(q1_hdr);
    h.idle();

    let name_fields: Vec<Pos2> = h
        .all_texts()
        .into_iter()
        .filter(|(t, _)| t == "Quiz One")
        .map(|(_, r)| r.center())
        .collect();
    assert!(name_fields.len() >= 2);
    h.click(name_fields[1]);
    h.press_key(Key::End);
    h.type_text(" Updated");

    // Clicking "Pass by points" blurs Name on the same frame; BOTH edits must apply.
    let pbp = h.find_text("Pass by points").expect("Pass by points");
    h.click(pbp);

    assert_eq!(h.editor.session.course.quizzes[0].title, "Quiz One Updated");
    assert!(
        h.editor.session.course.quizzes[0]
            .settings
            .passing_points
            .is_some()
    );
}

// =========================================================================
// 7. question.set_kind clears penalty and kind-specific fields on surveys
// =========================================================================

#[test]
fn question_set_kind_clears_penalty_and_kind_specific_fields_on_surveys() {
    let mut h = Harness::new(simple_course());
    h.editor
        .run(
            "question.insert",
            json!({ "slide": "s1", "kind": "numeric" }),
        )
        .expect("insert numeric");
    h.editor
        .run(
            "question.set_options",
            json!({ "slide": "s1", "how_many": true }),
        )
        .expect("set how_many");
    h.editor
        .run(
            "question.set_kind",
            json!({ "slide": "s1", "kind": "fill_in" }),
        )
        .expect("switch to fill_in");
    assert!(
        !h.editor.session.course.scenes[0].slides[0]
            .question
            .as_ref()
            .unwrap()
            .how_many
    );

    h.editor
        .run(
            "question.set_kind",
            json!({ "slide": "s1", "kind": "sequence" }),
        )
        .expect("switch to sequence");
    h.editor
        .run(
            "question.set_options",
            json!({ "slide": "s1", "drop_downs": true }),
        )
        .expect("set drop_downs");
    h.editor
        .run(
            "question.set_kind",
            json!({ "slide": "s1", "kind": "multiple_choice" }),
        )
        .expect("switch to multiple_choice");
    assert!(
        !h.editor.session.course.scenes[0].slides[0]
            .question
            .as_ref()
            .unwrap()
            .drop_downs
    );

    for (kind_name, kind_enum) in [
        ("essay", QuestionKind::Essay),
        ("likert", QuestionKind::Likert),
        ("short_answer", QuestionKind::ShortAnswer),
    ] {
        h.editor
            .run(
                "question.set",
                json!({
                    "slide": "s1",
                    "question": {
                        "kind": "multiple_choice",
                        "prompt": "Pick one",
                        "points": 10,
                        "penalty": 4,
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B", "correct": false }
                        ]
                    }
                }),
            )
            .expect("set graded question with penalty");

        h.editor
            .run(
                "question.set_kind",
                json!({ "slide": "s1", "kind": kind_name }),
            )
            .expect("switch to survey");
        let q = h.editor.session.course.scenes[0].slides[0]
            .question
            .as_ref()
            .expect("question");
        assert_eq!(q.kind, kind_enum);
        assert_eq!(q.penalty, 0, "survey {:?} must clear penalty", kind_enum);
        assert_eq!(
            q.attempts, 1,
            "survey {:?} must reset attempts to 1",
            kind_enum
        );
    }
}

// =========================================================================
// 8. Localization: Translate with AI and Properties rows (no double-tl)
// =========================================================================

#[test]
fn translate_with_ai_uses_tl_for_every_visible_string() {
    let mut h = Harness::new(simple_course());
    h.editor.language = "pseudo".to_owned();
    h.editor.ui.ai.config = coursecraft_ai::AiConfig {
        base_url: "https://api.example.com/v1".to_owned(),
        api_key: "test-key".to_owned(),
        model: "test-model".to_owned(),
        ..Default::default()
    };
    h.editor.open_translate_dialog();
    h.idle();
    h.idle();

    let texts = h.all_texts();
    let plain_english = texts
        .iter()
        .any(|(t, _)| t.contains("Your course text is sent to") && !t.contains('\u{27e6}'));
    assert!(
        !plain_english,
        "Translate with AI must localize every visible string through tl!"
    );
}

#[test]
fn properties_inspector_rows_have_no_double_translation_markers() {
    let course = Course::from_json(
        r##"{
          "schema_version": 1,
          "id": "double-tl-check",
          "title": "Course",
          "slide_size": { "w": 960, "h": 540 },
          "masters": [{
            "id": "m1",
            "title": "Master",
            "objects": [{
              "id": "body",
              "placeholder": "text",
              "frame": { "x": 40, "y": 40, "w": 600, "h": 300 },
              "kind": { "type": "text", "text": "", "style": { "size": 20 } }
            }]
          }],
          "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
              "id": "s1",
              "title": "Slide 1",
              "master": "m1",
              "objects": [{
                "id": "shp1",
                "name": "Box",
                "frame": { "x": 80, "y": 80, "w": 200, "h": 100 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" }
              }]
            }]
          }]
        }"##,
    )
    .expect("course");
    let mut h = Harness::new(course);
    h.editor.language = "pseudo".to_owned();
    h.editor.enter_master_view();
    h.editor.selection.slide = "m1".to_owned();
    h.editor.ui.properties_tab = coursecraft_ui_egui::PropertiesTab::Slide;
    h.idle();
    h.idle();

    let doubled: Vec<String> = h
        .all_texts()
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| t.starts_with("\u{27e6}\u{27e6}") && t.ends_with("\u{27e7}\u{27e7}"))
        .collect();
    assert!(
        doubled.is_empty(),
        "no Properties label should be double-translated: {doubled:?}"
    );
}
