//! Questions keep and drop answers when they should: retry, resume after an update, review.

mod bound_fill_in_try_again {
    use coursecraft_course::{Course, Value};
    use coursecraft_logic::{Effect, Input, Player};

    fn bound_course() -> Course {
        serde_json::from_value(serde_json::json!({
            "schema_version": 1, "id": "bound", "title": "Bound question",
            "slide_size": { "w": 800, "h": 600 },
            "variables": [{ "name": "ans", "value": "" }],
            "player": { "show_submit": true },
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
                "id": "q", "title": "Question", "duration_ms": 5000,
                "objects": [
                    { "id": "entry", "kind": { "type": "text_entry", "variable": "ans" },
                      "frame": { "x": 100, "y": 300, "w": 400, "h": 60 } },
                    { "id": "retry", "kind": { "type": "button", "label": "Try again" },
                      "frame": { "x": 100, "y": 400, "w": 120, "h": 40 } }
                ],
                "layers": [{ "id": "ta", "name": "Try again", "objects": [] }],
                "triggers": [
                    { "when": { "event": "click", "object": "retry" },
                      "action": { "action": "hide_layer", "layer": "ta" } }
                ],
                "question": {
                    "kind": "fill_in", "prompt": "Capital?", "choices": [],
                    "accepted": ["Paris"], "input_object": "entry",
                    "try_again_layer": "ta", "points": 10, "attempts": 2
                }
            }]}]
        }))
        .expect("valid bound fill-in course")
    }

    #[test]
    fn try_again_clears_bound_fill_in_answer() {
        let course = bound_course();
        let mut player = Player::new(&course).expect("player");
        player.handle(&Input::Start);
        player.handle(&Input::SetInputValue {
            object: "entry".into(),
            value: Value::Text("London".into()),
        });
        let fx = player.handle(&Input::Submit);
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::QuestionAnswered { correct: false, .. })),
            "first wrong answer should be graded: {fx:?}"
        );
        assert!(player.state().visible_layers.contains(&"ta".to_string()));

        player.handle(&Input::Click {
            object: "retry".into(),
        });
        let variable_after_clear = player.state().variables.get("ans").cloned();
        let fx = player.handle(&Input::Submit);
        let answer_after_submit = player.state().answers.get("q").cloned();
        assert!(
            variable_after_clear == Some(Value::Text(String::new()))
                && fx.iter().any(|e| matches!(e, Effect::AnswerRequired)),
            "hiding the try-again layer must clear the bound text entry's answer: \
         variable={variable_after_clear:?}, submit={fx:?}, answer={answer_after_submit:?}"
        );
    }
}

mod suspend_stale_grading_answer {
    use coursecraft_course::Course;
    use coursecraft_logic::{Input, Player, decode_suspend, encode_suspend};

    fn course(question: serde_json::Value, objects: serde_json::Value, build_id: &str) -> Course {
        serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "id": "resume",
            "title": "Resume grading",
            "build_id": build_id,
            "slide_size": { "w": 800, "h": 600 },
            "player": { "show_submit": true },
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [
                {
                    "id": "q", "title": "Question", "duration_ms": 5000,
                    "objects": objects,
                    "question": question
                },
                { "id": "res", "title": "Results", "duration_ms": 5000 }
            ]}]
        }))
        .expect("valid course")
    }

    const OLD_BUILD: &str = "11111111-1111-4111-8111-111111111111";
    const NEW_BUILD: &str = "22222222-2222-4222-8222-222222222222";

    fn stale_answer_kept(
        name: &str,
        old_question: serde_json::Value,
        new_question: serde_json::Value,
        objects: serde_json::Value,
        inputs: &[Input],
    ) -> Option<String> {
        let old = course(old_question, objects.clone(), OLD_BUILD);
        let mut player = Player::new(&old).expect("old player");
        player.handle(&Input::Start);
        for input in inputs {
            player.handle(input);
        }
        assert_eq!(
            player.state().answers.get("q").map(|a| a.correct),
            Some(true),
            "{name}: old answer should be graded correct"
        );
        let saved = encode_suspend(&old, player.state());
        let new = course(new_question, objects, NEW_BUILD);
        let restored = decode_suspend(&new, &saved).expect("decode");
        restored.answers.contains_key("q").then(|| {
            format!(
                "{name}: saved answer kept as {:?}",
                restored.answers.get("q")
            )
        })
    }

    #[test]
    fn resume_drops_answer_when_grading_rules_changed() {
        let mut failures = Vec::new();

        let numeric = |value: f64| {
            serde_json::json!({
                "kind": "numeric", "prompt": "Number?", "choices": [],
                "numeric_answers": [{ "condition": "equal_to", "value": value }],
                "points": 10, "attempts": 1
            })
        };
        if let Some(f) = stale_answer_kept(
            "numeric accepted value 5 -> 6",
            numeric(5.0),
            numeric(6.0),
            serde_json::json!([]),
            &[
                Input::GoTo { slide: "q".into() },
                Input::TextEntered { text: "5".into() },
                Input::Submit,
            ],
        ) {
            failures.push(f);
        }

        let word_bank = |text: &str| {
            serde_json::json!({
                "kind": "word_bank", "prompt": "Fill", "choices": [],
                "word_bank_text": text, "points": 10, "attempts": 1
            })
        };
        if let Some(f) = stale_answer_kept(
            "word bank sentence The cat {sat}. -> The {dog} {sat}.",
            word_bank("The cat {sat}."),
            word_bank("The {dog} {sat}."),
            serde_json::json!([]),
            &[
                Input::GoTo { slide: "q".into() },
                Input::WordBankPlaced {
                    blank: 0,
                    word: Some(0),
                },
                Input::Submit,
            ],
        ) {
            failures.push(f);
        }

        let image = serde_json::json!([{
            "id": "img", "kind": { "type": "image", "src": "media/pic.png" },
            "frame": { "x": 0, "y": 0, "w": 600, "h": 400 }
        }]);
        let hotspot = |x: f32, y: f32| {
            serde_json::json!({
                "kind": "hotspot", "prompt": "Click", "choices": [],
                "hotspot_image": "img",
                "regions": [{ "id": "r1", "shape": "rect", "x": x, "y": y, "w": 100, "h": 100, "correct": true }],
                "points": 10, "attempts": 1
            })
        };
        if let Some(f) = stale_answer_kept(
            "hotspot region moved from (0,0) to (400,250)",
            hotspot(0.0, 0.0),
            hotspot(400.0, 250.0),
            image.clone(),
            &[
                Input::GoTo { slide: "q".into() },
                Input::HotspotClicked { x: 10.0, y: 10.0 },
                Input::Submit,
            ],
        ) {
            failures.push(f);
        }

        assert!(
            failures.is_empty(),
            "stale answer survived a grading change:\n{}",
            failures.join("\n")
        );
    }
}

mod review_reset_freeform {
    use coursecraft_course::Course;
    use coursecraft_logic::{Input, Player};

    #[test]
    fn review_restores_freeform_pick_on_reset_slide() {
        let course: Course = serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "id": "review-freeform",
        "title": "Review freeform",
        "slide_size": { "w": 800, "h": 600 },
        "player": { "show_submit": true },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            {
                "id": "q", "title": "Question", "duration_ms": 5000, "revisit": "reset",
                "objects": [
                    { "id": "a", "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233" },
                      "frame": { "x": 10, "y": 10, "w": 100, "h": 100 },
                      "states": [{ "name": "selected", "fill": "#334455" }] }
                ],
                "triggers": [
                    { "when": { "event": "click", "object": "a" },
                      "action": { "action": "change_state", "object": "a", "state": "selected" } }
                ],
                "question": {
                    "kind": "freeform", "prompt": "Pick the answer", "choices": [],
                    "points": 10, "attempts": 1,
                    "correct_when": { "object_state": { "object": "a", "state": "selected", "is": true } }
                }
            },
            {
                "id": "res", "title": "Results", "duration_ms": 5000,
                "triggers": [
                    { "when": { "event": "timeline_starts" }, "action": { "action": "review_quiz" } }
                ]
            }
        ]}]
    })).expect("course");

        let mut player = Player::new(&course).expect("player");
        player.handle(&Input::Start);
        player.handle(&Input::Click { object: "a".into() });
        let fx = player.handle(&Input::Submit);
        assert!(
            fx.iter().any(|e| matches!(
                e,
                coursecraft_logic::Effect::QuestionAnswered { correct: true, .. }
            )),
            "pick should grade correct: {fx:?}"
        );
        player.handle(&Input::Next);
        assert_eq!(
            player.state().slide,
            0,
            "review should return to the question slide"
        );
        assert_eq!(
            player.object_state("a"),
            Some("selected"),
            "answer review must restore the freeform pick even on a revisit: reset slide"
        );
    }
}
