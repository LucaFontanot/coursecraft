//! A locked question's answer stays readable to a screen reader.

mod locked_accessibility {
    use coursecraft_course::Course;
    use coursecraft_logic::{Input, Player};
    use coursecraft_render::{AccessTree, PlayerFrame, build_access_tree, compose};
    use serde_json::{Value, json};

    fn course(question: Value, objects: Value) -> Course {
        let text = json!({
            "schema_version": 1,
            "id": "access",
            "title": "Access",
            "slide_size": { "w": 800, "h": 600 },
            "player": { "show_submit": true },
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
                "id": "q", "title": "Question", "duration_ms": 5000,
                "objects": objects,
                "question": question
            }]}]
        })
        .to_string();
        Course::from_json(&text).expect("valid course")
    }

    fn tree(player: &Player<'_>) -> AccessTree {
        let mut frame = PlayerFrame::new();
        frame.sync_focus(player, true, true);
        let items = compose(player);
        build_access_tree(player, &frame, &items, true, true)
    }

    fn tree_text(tree: &AccessTree) -> String {
        tree.nodes
            .iter()
            .map(|n| format!("{} {:?} {:?}", n.role as u8, n.label, n.value))
            .collect::<Vec<_>>()
            .join(" | ")
    }

    fn exposes(tree: &AccessTree, needle: &str) -> bool {
        tree.nodes.iter().any(|n| {
            n.label.contains(needle) || n.value.as_deref().is_some_and(|v| v.contains(needle))
        })
    }

    fn check_locked(
        name: &str,
        question: Value,
        objects: Value,
        before_submit: &[Input],
        expected: &str,
        failures: &mut Vec<String>,
    ) {
        let c = course(question, objects);
        let mut p = Player::new(&c).expect("player");
        p.handle(&Input::Start);
        for input in before_submit {
            p.handle(input);
        }
        p.handle(&Input::Submit);
        assert!(
            p.question_locked(),
            "{name}: question should be locked after submit"
        );
        let t = tree(&p);
        if !exposes(&t, expected) {
            failures.push(format!(
                "{name}: locked tree does not expose {expected:?}: {}",
                tree_text(&t)
            ));
        }
    }

    #[test]
    fn locked_question_exposes_submitted_answer_for_every_kind() {
        let mut failures = Vec::new();

        let mc = course(
            json!({
                "kind": "multiple_choice", "prompt": "Pick one", "points": 10, "attempts": 1,
                "choices": [{ "id": "a", "text": "AlphaOption", "correct": true }, { "id": "b", "text": "BetaOption" }]
            }),
            json!([]),
        );
        let mut p = Player::new(&mc).expect("mc player");
        p.handle(&Input::Start);
        p.handle(&Input::SelectChoice { choice: "a".into() });
        p.handle(&Input::Submit);
        assert!(p.question_locked());
        let mc_tree = tree(&p);
        if !exposes(&mc_tree, "AlphaOption") {
            failures.push(format!(
                "multiple_choice (control): {}",
                tree_text(&mc_tree)
            ));
        }

        check_locked(
            "fill_in",
            json!({ "kind": "fill_in", "prompt": "Type the capital", "choices": [], "accepted": ["Paris"], "points": 10, "attempts": 1 }),
            json!([]),
            &[Input::TextEntered {
                text: "Paris".into(),
            }],
            "Paris",
            &mut failures,
        );
        check_locked(
            "numeric",
            json!({ "kind": "numeric", "prompt": "Type the number", "choices": [], "numeric_answers": [{ "condition": "equal_to", "value": 42.0 }], "points": 10, "attempts": 1 }),
            json!([]),
            &[Input::TextEntered { text: "42".into() }],
            "42",
            &mut failures,
        );
        check_locked(
            "short_answer",
            json!({ "kind": "short_answer", "prompt": "Write a line", "choices": [], "points": 10, "attempts": 1 }),
            json!([]),
            &[Input::TextEntered {
                text: "ShortAnswerValue".into(),
            }],
            "ShortAnswerValue",
            &mut failures,
        );
        check_locked(
            "essay",
            json!({ "kind": "essay", "prompt": "Write more", "choices": [], "points": 10, "attempts": 1 }),
            json!([]),
            &[Input::TextEntered {
                text: "EssayAnswerValue".into(),
            }],
            "EssayAnswerValue",
            &mut failures,
        );
        check_locked(
            "matching",
            json!({
                "kind": "matching", "prompt": "Match them", "choices": [], "points": 10, "attempts": 1,
                "pairs": [
                    { "id": "p1", "left": "LeftAlpha", "right": "RightAlpha" },
                    { "id": "p2", "left": "LeftBeta", "right": "RightBeta" }
                ]
            }),
            json!([]),
            &[
                Input::MatchSelected {
                    left: "p1".into(),
                    right: Some("p1".into()),
                },
                Input::MatchSelected {
                    left: "p2".into(),
                    right: Some("p2".into()),
                },
            ],
            "LeftAlpha",
            &mut failures,
        );
        check_locked(
            "word_bank",
            json!({
                "kind": "word_bank", "prompt": "Complete the sentence", "choices": [],
                "word_bank_text": "The cat {sat} on the mat.", "points": 10, "attempts": 1
            }),
            json!([]),
            &[Input::WordBankPlaced {
                blank: 0,
                word: Some(0),
            }],
            "sat",
            &mut failures,
        );
        check_locked(
            "hotspot",
            json!({
                "kind": "hotspot", "prompt": "Find the spot", "choices": [],
                "hotspot_image": "img", "points": 10, "attempts": 1,
                "regions": [{ "id": "r1", "shape": "rect", "x": 0, "y": 0, "w": 100, "h": 100, "correct": true, "label": "RegionLabel" }]
            }),
            json!([{ "id": "img", "kind": { "type": "image", "src": "media/picture.png", "alt": "PictureAlt" }, "frame": { "x": 0, "y": 0, "w": 400, "h": 300 } }]),
            &[Input::HotspotClicked { x: 10.0, y: 10.0 }],
            "RegionLabel",
            &mut failures,
        );

        assert!(
            failures.is_empty(),
            "locked questions hide submitted answers from the accessibility tree:\n{}",
            failures.join("\n")
        );
    }
}
