//! The ⚙ menu of the Preview toolbar: how the preview opens on this computer.
//!
//! These choices are about testing, not about the course: they are saved with the
//! author's preferences and never written to the project.

use egui::Ui;

/// How the preview opens, saved per computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PreviewSettings {
    /// Open the preview in full screen.
    pub full_screen: bool,
    /// Start with the player's sound off; the volume button turns it on again,
    /// and so does turning this off in an open preview.
    pub muted: bool,
    /// Open the side panels that were open last time.
    pub keep_panels: bool,
    /// The side panels to open, kept only while `keep_panels` is on.
    pub panels: PreviewPanels,
}

/// Which side panels of the preview are open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PreviewPanels {
    /// Effect log (`F2`).
    pub log: bool,
    /// Variables (`F3`).
    pub variables: bool,
    /// "Why?" (`F4`).
    pub why: bool,
    /// LMS test panel (`F6`).
    pub lms: bool,
}

impl PreviewSettings {
    /// Note the panels open now, when they are to be kept; none otherwise.
    pub(crate) fn remember(&mut self, open: PreviewPanels) {
        self.panels = if self.keep_panels {
            open
        } else {
            PreviewPanels::default()
        };
    }
}

/// The rows of the ⚙ menu.
pub(crate) fn show_menu(ui: &mut Ui, settings: &mut PreviewSettings) {
    ui.set_min_width(240.0);
    ui.label(egui::RichText::new(crate::tl!("When the preview opens")).strong());
    crate::widgets::wrapping_checkbox(
        ui,
        &mut settings.full_screen,
        crate::tl!("Open in full screen"),
    );
    crate::widgets::wrapping_checkbox(
        ui,
        &mut settings.muted,
        crate::tl!("Start with the sound off"),
    );
    crate::widgets::wrapping_checkbox(
        ui,
        &mut settings.keep_panels,
        crate::tl!("Open the side panels used last time"),
    );
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{PreviewPanels, PreviewSettings};
    use crate::EditorRequest;
    use crate::test_harness::TestHarness;
    use coursecraft_course::Course;
    use coursecraft_render::Icon;
    use egui::{Key, Modifiers};

    const HELLO_JSON: &str = include_str!("../../../examples/hello-course/course.json");

    fn harness() -> TestHarness {
        let course = Course::from_json(HELLO_JSON).expect("valid course");
        let mut h = TestHarness::new_with_size(course, (1400.0, 900.0));
        h.idle_frame();
        h
    }

    #[test]
    fn a_choice_in_the_menu_is_saved_and_used_by_the_next_preview() {
        let mut h = harness();
        h.editor.open_preview();
        h.idle_frame();
        let gear = h.find_icon_last(Icon::Gear).expect("settings button");
        h.click_at(gear);
        let row = h
            .find_text("Start with the sound off")
            .expect("the sound row");
        let requests = h.click_at_requests(row);
        let saved = requests
            .iter()
            .find_map(|r| match r {
                EditorRequest::SetPreviewSettings(s) => Some(*s),
                _ => None,
            })
            .expect("the choice is saved");
        assert!(saved.muted);
        assert!(!saved.full_screen);

        h.editor.preview = None;
        h.editor.open_preview();
        let preview = h.editor.preview.as_ref().expect("preview");
        assert!(preview.frame.volume().abs() < f32::EPSILON);

        // Turned off again, the open preview has its sound back.
        h.idle_frame();
        // The menu may still be open from before.
        if h.find_text("Start with the sound off").is_none() {
            let gear = h.find_icon_last(Icon::Gear).expect("settings button");
            h.click_at(gear);
        }
        let row = h
            .find_text("Start with the sound off")
            .expect("the sound row");
        h.click_at(row);
        h.idle_frame();
        let preview = h.editor.preview.as_ref().expect("preview");
        assert!(!h.editor.ui.preview_settings.muted);
        assert!((preview.frame.volume() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_preview_opens_as_the_settings_say() {
        let mut h = harness();
        h.editor.set_preview_settings(PreviewSettings {
            full_screen: true,
            muted: false,
            keep_panels: true,
            panels: PreviewPanels {
                variables: true,
                ..PreviewPanels::default()
            },
        });
        h.editor.open_preview();
        h.idle_frame();
        let preview = h.editor.preview.as_ref().expect("preview");
        assert!(preview.fullscreen);
        assert!(preview.show_variables);
        assert!(!preview.show_log);
        assert!((preview.frame.volume() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn panels_are_remembered_only_when_asked() {
        let mut h = harness();
        h.editor.open_preview();
        h.idle_frame();
        h.press(Key::F2, Modifiers::NONE);
        h.idle_frame();
        assert_eq!(h.editor.ui.preview_settings, PreviewSettings::default());

        h.editor.preview = None;
        h.editor.set_preview_settings(PreviewSettings {
            keep_panels: true,
            ..PreviewSettings::default()
        });
        h.editor.open_preview();
        h.idle_frame();
        h.press(Key::F2, Modifiers::NONE);
        h.idle_frame();
        assert!(h.editor.ui.preview_settings.panels.log);
    }

    #[test]
    fn settings_from_another_version_still_load() {
        let old: PreviewSettings =
            serde_json::from_str(r#"{"muted": true, "from_the_future": 3}"#).expect("loads");
        assert!(old.muted);
        assert!(!old.keep_panels);
    }
}
