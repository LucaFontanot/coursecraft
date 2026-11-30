//! The tabbed Course settings dialog: tabs, player layout cards, course image,
//! logo Add button and output quality.

use crate::course_settings::CourseSettingsTab;
use crate::test_harness::TestHarness;
use crate::{EditorRequest, PlayerImage};
use coursecraft_course::{Course, PlayerLayout};

fn hello() -> Course {
    Course::from_json(include_str!("../../../examples/hello-course/course.json"))
        .expect("hello course")
}

fn open(tab: Option<CourseSettingsTab>) -> TestHarness {
    let mut h = TestHarness::new_with_size(hello(), (1280.0, 900.0));
    h.editor.ui.show_course_settings_window = true;
    if let Some(tab) = tab {
        h.editor.ui.course_settings.tab = tab;
    }
    h.idle_frame();
    h.idle_frame();
    h
}

#[test]
fn the_dialog_opens_on_general_and_lists_every_tab() {
    let mut h = open(None);
    for label in [
        "General",
        "Player layout",
        "Player settings",
        "Quiz settings",
        "Tracking",
        "Resources",
    ] {
        assert!(h.find_text(label).is_some(), "tab {label:?} is missing");
    }
    assert!(h.find_text("Course title").is_some());
    assert!(h.find_text("Course image").is_some());
    assert!(h.find_text("Background audio").is_some());
    assert!(h.find_text("Output quality").is_some());
    assert!(
        h.find_text("Show seekbar").is_none(),
        "player options sit on their own tab"
    );

    let tab = h.find_text("Player settings").expect("tab");
    h.click_at(tab);
    h.idle_frame();
    assert_eq!(h.editor.ui.course_settings.tab, CourseSettingsTab::Player);
    assert!(h.find_text("Show seekbar").is_some());
    assert!(h.find_text("Course title").is_none());
}

#[test]
fn clicking_a_layout_card_sets_the_player_layout() {
    let mut h = open(Some(CourseSettingsTab::Layout));
    assert!(h.find_text("Classic").is_some());
    let card = h.find_text("Fixed side menu").expect("sidebar card");
    h.click_at(card);
    h.idle_frame();
    assert_eq!(h.editor.session.course.player.layout, PlayerLayout::Sidebar);

    let card = h.find_text("Classic").expect("classic card");
    h.click_at(card);
    h.idle_frame();
    assert_eq!(h.editor.session.course.player.layout, PlayerLayout::Classic);
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    assert_eq!(h.editor.session.course.player.layout, PlayerLayout::Sidebar);
}

#[test]
fn the_sidebar_card_warns_when_the_menu_is_off() {
    let mut course = hello();
    course.player.layout = PlayerLayout::Sidebar;
    course.player.show_menu = false;
    let mut h = TestHarness::new_with_size(course, (1280.0, 900.0));
    h.editor.ui.show_course_settings_window = true;
    h.editor.ui.course_settings.tab = CourseSettingsTab::Layout;
    h.idle_frame();
    h.idle_frame();
    assert!(
        h.find_text(
            "The menu column needs the player bar and the slide menu: turn them on in Player settings."
        )
        .is_some()
    );
}

#[test]
fn add_buttons_ask_the_shell_for_a_logo_or_a_course_image() {
    let mut h = open(None);
    let add = h.find_text("Add…").expect("course image Add button");
    let requests = h.click_at_requests(add);
    assert!(
        requests.contains(&EditorRequest::PickPlayerImage {
            target: PlayerImage::Cover
        }),
        "{requests:?}"
    );

    let mut h = open(Some(CourseSettingsTab::Player));
    let add = h.find_text("Add…").expect("logo Add button");
    let requests = h.click_at_requests(add);
    assert!(
        requests.contains(&EditorRequest::PickPlayerImage {
            target: PlayerImage::Logo
        }),
        "{requests:?}"
    );
}

#[test]
fn the_jpeg_checkbox_stores_the_publish_image_quality() {
    let mut h = open(None);
    assert!(
        h.find_text("Original files").is_some(),
        "video and audio are kept as they are"
    );
    let check = h.find_text("Re-encode JPEG").expect("checkbox");
    h.click_at(check);
    h.idle_frame();
    assert_eq!(
        h.editor
            .session
            .course
            .editor
            .last_publish
            .as_ref()
            .and_then(|p| p.image_quality),
        Some(80)
    );
    let check = h.find_text("Re-encode JPEG").expect("checkbox");
    h.click_at(check);
    h.idle_frame();
    assert_eq!(
        h.editor
            .session
            .course
            .editor
            .last_publish
            .as_ref()
            .and_then(|p| p.image_quality),
        None
    );
}
