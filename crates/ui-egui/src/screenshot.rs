//! Insert › Picture › Screenshot: one still picture of a screen or window.
//!
//! The host asks the system's own picker ([`crate::EditorRequest::TakeScreenshot`]) and
//! hands the picture to [`Editor::insert_screenshot`]; the editor never reads the screen.

use crate::{Editor, PendingImagePick};

/// What the computer offers for taking a picture of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenshotSupport {
    /// The host cannot take one (the web editor).
    #[default]
    DesktopOnly,
    /// The system has a picker the host can ask.
    Ready,
    /// Windows gives a picture only through the clipboard.
    PasteOnWindows,
    /// No picker was found.
    NoPicker,
}

impl ScreenshotSupport {
    /// Whether the control can be clicked, with the reason when it cannot.
    pub(crate) fn available(self) -> Result<(), &'static str> {
        match self {
            Self::Ready => Ok(()),
            Self::DesktopOnly => Err("Taking a screenshot needs the desktop app"),
            Self::PasteOnWindows => {
                Err("Press Windows+Shift+S to take a screenshot, then paste it onto the slide")
            }
            Self::NoPicker => Err("This system has no screenshot picker CourseCraft can use"),
        }
    }
}

impl Editor {
    /// Tell the editor what this computer offers for screenshots.
    pub fn set_screenshot_support(&mut self, support: ScreenshotSupport) {
        self.screenshot_support = support;
    }

    /// What this computer offers for screenshots, as far as the host knows.
    #[must_use]
    pub fn screenshot_support(&self) -> ScreenshotSupport {
        self.screenshot_support
    }

    /// Place a screenshot as Insert › Picture places a file: on the open slide, or in the
    /// state being edited. A file picker still waiting for its answer keeps its target.
    pub fn insert_screenshot(&mut self, png: &[u8]) -> Option<String> {
        let target = self
            .editing_custom_state()
            .map(|session| PendingImagePick::StateExtraImage {
                slide: session.slide_id.clone(),
                object: session.object_id.clone(),
                state: session.state_name.clone(),
            });
        let waiting = std::mem::replace(&mut self.pending_image_pick, target);
        let src = self.import_image("screenshot.png", png);
        self.pending_image_pick = waiting;
        src
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::ScreenshotSupport;
    use crate::ribbon::spec::{self, Action, UiAction};
    use crate::test_harness::TestHarness;
    use crate::{EditorRequest, PendingImagePick};
    use coursecraft_course::{Course, ObjectKind};

    fn harness() -> TestHarness {
        let json = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/hello-course/course.json"
        ))
        .expect("hello course");
        let course = Course::from_json(&json).expect("valid course");
        let mut h = TestHarness::new_with_size(course, (1280.0, 800.0));
        h.idle_frame();
        h
    }

    fn png() -> Vec<u8> {
        coursecraft_media::encode_png_rgba(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).expect("png")
    }

    fn pictures(h: &TestHarness) -> Vec<String> {
        h.editor
            .session
            .course
            .slide(&h.editor.selection.slide)
            .expect("slide")
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjectKind::Image { src, .. } => Some(src.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_control_is_in_the_picture_menu_and_says_why_it_cannot_run() {
        let item = spec::all_items()
            .find(|i| i.id == "picture.screenshot")
            .expect("control");
        assert_eq!(item.action, Action::Ui(UiAction::Screenshot));
        let mut h = harness();
        for support in [
            ScreenshotSupport::DesktopOnly,
            ScreenshotSupport::PasteOnWindows,
            ScreenshotSupport::NoPicker,
        ] {
            h.editor.set_screenshot_support(support);
            assert!(crate::ribbon::ui_available(&h.editor, UiAction::Screenshot).is_err());
        }
        h.editor.set_screenshot_support(ScreenshotSupport::Ready);
        assert_eq!(
            crate::ribbon::ui_available(&h.editor, UiAction::Screenshot),
            Ok(())
        );
        let mut requests = Vec::new();
        let ctx = h.ctx.clone();
        crate::ribbon::dispatch_action(&mut h.editor, item.action, &ctx, &mut requests);
        assert!(matches!(
            requests.as_slice(),
            [EditorRequest::TakeScreenshot]
        ));
    }

    #[test]
    fn a_screenshot_lands_on_the_slide_and_one_undo_removes_it() {
        let mut h = harness();
        let before = pictures(&h);
        let src = h.editor.insert_screenshot(&png()).expect("inserted");
        let after = pictures(&h);
        assert_eq!(after.len(), before.len() + 1);
        assert!(after.contains(&src));
        h.editor.session.undo().expect("undo");
        assert_eq!(pictures(&h), before);
    }

    #[test]
    fn a_waiting_file_picker_keeps_its_target() {
        let mut h = harness();
        let waiting = PendingImagePick::ReplaceObject("someone-else".to_owned());
        h.editor.pending_image_pick = Some(waiting);
        h.editor.insert_screenshot(&png()).expect("inserted");
        assert!(matches!(
            &h.editor.pending_image_pick,
            Some(PendingImagePick::ReplaceObject(id)) if id == "someone-else"
        ));
    }

    #[test]
    fn bytes_that_are_no_picture_change_nothing() {
        let mut h = harness();
        let before = pictures(&h);
        assert!(h.editor.insert_screenshot(b"nope").is_none());
        assert_eq!(pictures(&h), before);
        assert!(h.editor.pending_image_pick.is_none());
        assert!(h.editor.ui.last_error.is_some());
    }
}
