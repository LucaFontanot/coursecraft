//! The time left in a quiz, on screen and spoken, and a review that keeps the correct
//! answers to itself.

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use egui::{Pos2, Rect, vec2};
use serde_json::{Value, json};

use crate::PlayerFrame;
use crate::access::{AccessNode, AccessRole, AccessTree, announcement, build_access_tree};
use crate::compose::{ReviewMark, Visual, compose};
use crate::view::SlideView;

fn button(id: &str) -> Value {
    json!({ "id": id, "kind": { "type": "button", "label": id },
        "frame": { "x": 1000, "y": 600, "w": 200, "h": 60 } })
}

fn course(quiz: &Value) -> Course {
    let click = |object: &str, action: Value| json!({ "when": { "event": "click", "object": object }, "action": action });
    let text = json!({
        "schema_version": 1, "id": "quiz-options", "title": "Quiz options", "quiz": quiz,
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "q1", "title": "Question", "objects": [button("send"), button("on")],
              "question": { "kind": "multiple_response", "prompt": "Pick", "points": 10,
                "choices": [{ "id": "a", "text": "Right A", "correct": true },
                            { "id": "b", "text": "Wrong B" },
                            { "id": "c", "text": "Right C", "correct": true }] },
              "triggers": [click("send", json!({ "action": "submit_question" })),
                           click("on", json!({ "action": "jump_to_slide", "target": "next" }))] },
            { "id": "results", "title": "Your result", "objects": [button("review")],
              "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                           click("review", json!({ "action": "review_quiz" }))] }
        ] }]
    })
    .to_string();
    Course::from_json(&text).expect("valid course")
}

fn click(player: &mut Player<'_>, object: &str) {
    player.handle(&Input::Click {
        object: object.to_owned(),
    });
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn tree(player: &Player<'_>) -> AccessTree {
    let mut frame = PlayerFrame::new();
    let drawer = frame.drawer_open();
    frame.focus_mut().rebuild(player, true, true, drawer);
    build_access_tree(player, &frame, &compose(player), true, true)
}

fn time_node(tree: &AccessTree) -> Option<&AccessNode> {
    tree.nodes.iter().find(|node| node.key == "quiz-time")
}

fn painted(player: &Player<'_>) -> PlayerFrame {
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0))),
            ..Default::default()
        },
        |ui| {
            frame.show(ui, player, &mut view, None);
        },
    );
    output.drop_without_applying_deltas();
    frame
}

/// The time shown in one painted frame.
fn time_rect(player: &Player<'_>) -> Option<Rect> {
    painted(player).quiz_time_rect()
}

#[test]
fn the_time_left_is_shown_and_spoken_at_a_few_points() {
    let course = course(&json!({ "passing_percent": 50, "time_limit_s": 600 }));
    let mut player = started(&course);
    let first = tree(&player);
    let node = time_node(&first).expect("time");
    assert_eq!(node.role, AccessRole::Timer);
    assert_eq!(node.label, "Time left");
    assert_eq!(node.value.as_deref(), Some("10:00"));
    let spoken = announcement(None, &first, &player).expect("announcement");
    assert!(spoken.starts_with("Time left: 10:00. "), "{spoken}");
    assert!(time_rect(&player).is_some_and(|rect| rect.is_positive()));

    player.handle(&Input::Tick { ms: 60_000 });
    let later = tree(&player);
    assert_eq!(announcement(Some(&first), &later, &player), None);

    player.handle(&Input::Tick { ms: 240_000 });
    let half = tree(&player);
    assert_eq!(
        announcement(Some(&later), &half, &player).as_deref(),
        Some("Time left: 5:00")
    );

    player.handle(&Input::Tick { ms: 300_000 });
    let up = tree(&player);
    assert_eq!(
        time_node(&up).map(|node| (node.role, node.label.as_str())),
        Some((AccessRole::Text, "Time is up. Your answers were submitted."))
    );
    let spoken = announcement(Some(&half), &up, &player).expect("announcement");
    assert!(
        spoken.starts_with("Time is up. Your answers were submitted. "),
        "{spoken}"
    );
    assert!(spoken.contains("Your result"), "{spoken}");
}

#[test]
fn a_quiz_without_a_limit_shows_no_time() {
    let course = course(&json!({ "passing_percent": 50 }));
    let player = started(&course);
    assert!(time_node(&tree(&player)).is_none());
    assert_eq!(time_rect(&player), None);
}

fn marks(course: &Course) -> Vec<(String, Option<ReviewMark>)> {
    let mut player = started(course);
    for choice in ["a", "b"] {
        player.handle(&Input::SelectChoice {
            choice: choice.to_owned(),
        });
    }
    click(&mut player, "send");
    click(&mut player, "on");
    click(&mut player, "review");
    assert!(player.is_reviewing());
    compose(&player)
        .into_iter()
        .filter_map(|item| match item.visual {
            Visual::ChoiceRow { text, mark, .. } => Some((text, mark)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_review_can_keep_the_missed_answers_to_itself() {
    let shown = marks(&course(&json!({ "passing_percent": 50 })));
    assert_eq!(
        shown,
        [
            ("Right A".to_owned(), Some(ReviewMark::Correct)),
            ("Wrong B".to_owned(), Some(ReviewMark::Incorrect)),
            ("Right C".to_owned(), Some(ReviewMark::MissedCorrect)),
        ]
    );
    let hidden = marks(&course(
        &json!({ "passing_percent": 50, "review_hide_correct": true }),
    ));
    assert_eq!(
        hidden,
        [
            ("Right A".to_owned(), Some(ReviewMark::Correct)),
            ("Wrong B".to_owned(), Some(ReviewMark::Incorrect)),
            ("Right C".to_owned(), None),
        ]
    );
}

#[test]
fn a_paused_timed_question_is_covered_for_the_eye_and_for_screen_readers() {
    let course = course(&json!({ "passing_percent": 50, "time_limit_s": 600 }));
    let mut player = started(&course);
    let open = tree(&player);
    player.handle(&Input::PlayerPause);
    let paused = tree(&player);
    assert!(
        !paused
            .nodes
            .iter()
            .any(|node| node.label.contains("Right A"))
    );
    assert!(
        paused
            .nodes
            .iter()
            .filter_map(|node| node.target.as_ref())
            .all(|target| matches!(target, crate::focus::FocusTarget::Chrome(_)))
    );
    assert_eq!(
        announcement(Some(&open), &paused, &player).as_deref(),
        Some("The quiz is paused. Press Play to go on.")
    );
    assert_eq!(announcement(Some(&paused), &paused, &player), None);
    assert!(painted(&player).overlays().hide_all);

    player.handle(&Input::PlayerResume);
    let back = tree(&player);
    assert!(back.nodes.iter().any(|node| node.label.contains("Right A")));
    assert!(!painted(&player).overlays().hide_all);
}

#[test]
fn a_retry_that_would_be_refused_says_why() {
    let mut value = serde_json::to_value(course(
        &json!({ "passing_percent": 50, "time_limit_s": 60 }),
    ))
    .expect("json");
    value["quizzes"] = json!([{ "id": "own", "title": "Own", "slide": "results",
        "questions": ["q1"], "settings": { "passing_percent": 50 } }]);
    value["scenes"][0]["slides"][1]["triggers"][1]["action"] = json!({ "action": "retry_quiz" });
    let course = Course::from_json(&value.to_string()).expect("valid course");
    let mut player = started(&course);
    player.handle(&Input::Tick { ms: 60_000 });
    click(&mut player, "on");
    let before = tree(&player);
    let retry = before
        .nodes
        .iter()
        .find(|node| node.key == "object:results:review")
        .expect("retry button");
    assert!(retry.disabled);
    assert!(
        retry
            .hint
            .as_deref()
            .is_some_and(|hint| hint.starts_with("You cannot take"))
    );
    click(&mut player, "review");
    let after = tree(&player);
    assert!(
        announcement(Some(&before), &after, &player)
            .is_some_and(|text| text.starts_with("You cannot take this quiz again"))
    );
    assert!(painted(&player).answer_required_rect().is_some());
}

#[test]
fn the_page_of_a_printed_result_escapes_what_the_course_says() {
    let mut course = course(&json!({ "passing_percent": 50 }));
    course.title = "A <b>bold</b> & title".into();
    let mut player = started(&course);
    for choice in ["a", "c"] {
        player.handle(&Input::SelectChoice {
            choice: choice.into(),
        });
    }
    click(&mut player, "send");
    let page = crate::results_page(&player, None, "1 May");
    assert!(page.contains("<h1>A &lt;b&gt;bold&lt;/b&gt; &amp; title</h1>"));
    for text in [
        "Score: 100% (10 of 10 points)",
        "Passed",
        "1 May",
        "Your answer: Right A, Right C",
    ] {
        assert!(page.contains(text), "{text}: {page}");
    }
    assert!(!page.contains("Correct answer:"), "the answer was right");
}

#[test]
fn a_question_of_a_used_up_quiz_says_why_it_takes_no_answer() {
    let used_up = course(&json!({ "passing_percent": 50, "attempts": 1 }));
    let mut player = started(&used_up);
    let open = tree(&player);
    click(&mut player, "on");
    player.handle(&Input::Jump { slide: "q1".into() });
    let closed = tree(&player);
    let text = used_up.chrome_string("noQuizAttempts");
    let says = |tree: &AccessTree| tree.nodes.iter().any(|node| node.label == text);
    assert!(!says(&open));
    assert!(says(&closed));
    let spoken = announcement(Some(&open), &closed, &player).expect("announcement");
    assert!(spoken.contains(text), "{spoken}");
    assert!(time_rect(&player).is_some_and(|rect| rect.is_positive()));
}
