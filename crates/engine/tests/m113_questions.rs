//! Commands on question slides: copying, changing kind, resizing, find and replace.

mod duplicate_bound_fill_in {
    use coursecraft_course::Course;
    use coursecraft_engine::Session;
    use serde_json::json;

    fn session() -> Session {
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": "bound-copy",
            "title": "Bound copy",
            "slide_size": { "w": 800, "h": 600 },
            "variables": [{ "name": "ans", "value": "" }],
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
                "id": "q1", "title": "Question", "duration_ms": 5000,
                "objects": [
                    { "id": "entry", "kind": { "type": "text_entry", "variable": "ans" },
                      "frame": { "x": 100, "y": 300, "w": 400, "h": 60 } }
                ],
                "question": {
                    "kind": "fill_in", "prompt": "Capital?", "choices": [],
                    "accepted": ["Paris"], "input_object": "entry",
                    "points": 10, "attempts": 1
                }
            }]}]
        }))
        .expect("course");
        Session::new(course)
    }

    #[test]
    fn duplicate_and_paste_copy_bound_fill_in_input_object() {
        let mut failures = Vec::new();

        let mut duplicate_session = session();
        let duplicate = duplicate_session.execute("slide.duplicate", &json!({ "slide": "q1" }));
        if let Err(e) = duplicate {
            failures.push(format!("slide.duplicate: {e}"));
        } else if let Some(copy_id) = duplicate.unwrap().get("id").and_then(|v| v.as_str()) {
            let copy = duplicate_session.course.slide(copy_id).expect("copy slide");
            let target = copy
                .question
                .as_ref()
                .and_then(|q| q.input_object.as_deref());
            if target.is_none_or(|id| copy.object(id).is_none()) {
                failures.push(format!(
                    "slide.duplicate copy input_object {target:?} is not on copied objects {:?}",
                    copy.objects.iter().map(|o| &o.id).collect::<Vec<_>>()
                ));
            }
        }

        let mut paste_session = session();
        let source = paste_session.course.slide("q1").cloned().expect("source");
        let paste = paste_session.execute("slide.paste", &json!({ "slide": source }));
        if let Err(e) = paste {
            failures.push(format!("slide.paste: {e}"));
        }

        assert!(
            failures.is_empty(),
            "bound fill-in cannot be copied:\n{}",
            failures.join("\n")
        );
    }
}

mod resize_question_styles {
    use coursecraft_course::TextStyle;
    use coursecraft_engine::Session;
    use serde_json::json;

    #[test]
    fn slide_resize_scales_question_prompt_and_answer_styles() {
        let mut s = Session::blank("Resize question styles");
        s.execute("question.insert", &json!({ "slide": "slide1" }))
            .expect("insert");
        let prompt_style = TextStyle {
            size: 24.0,
            letter_spacing: 2.0,
            insets: Some(coursecraft_course::TextInsets {
                left: 10.0,
                top: 4.0,
                right: 10.0,
                bottom: 4.0,
            }),
            ..Default::default()
        };
        let answer_style = TextStyle {
            size: 18.0,
            ..Default::default()
        };
        {
            let q = s
                .course
                .slide_mut("slide1")
                .unwrap()
                .question
                .as_mut()
                .unwrap();
            q.prompt_style = Some(prompt_style);
            q.answer_style = Some(answer_style);
            q.prompt_frame = Some(coursecraft_course::Rect {
                x: 10.0,
                y: 20.0,
                w: 100.0,
                h: 40.0,
            });
        }
        let old = s.course.slide_size;
        s.execute(
            "course.set_slide_size",
            &json!({ "w": old.w * 2, "h": old.h * 2, "mode": "scale" }),
        )
        .expect("resize");
        let q = s
            .course
            .slide("slide1")
            .and_then(|sl| sl.question.as_ref())
            .expect("question");
        assert_eq!(
            q.prompt_frame,
            Some(coursecraft_course::Rect {
                x: 20.0,
                y: 40.0,
                w: 200.0,
                h: 80.0
            }),
            "the prompt frame scales"
        );
        let prompt = q.prompt_style.as_ref().expect("prompt style");
        let answer = q.answer_style.as_ref().expect("answer style");
        let insets = prompt.insets.expect("insets");
        assert!(
            (prompt.size - 48.0).abs() < 0.001
                && (prompt.letter_spacing - 4.0).abs() < 0.001
                && (insets.left - 20.0).abs() < 0.001
                && (insets.top - 8.0).abs() < 0.001
                && (answer.size - 36.0).abs() < 0.001,
            "question styles should double with the slide: prompt={prompt:?} answer={answer:?}"
        );
    }
}

mod find_word_bank_text {
    use coursecraft_course::Course;
    use coursecraft_engine::Session;
    use serde_json::json;

    fn session() -> Session {
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": "find-word-bank",
            "title": "Find word bank",
            "slide_size": { "w": 800, "h": 600 },
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
                "id": "q1", "title": "Question", "duration_ms": 5000,
                "question": {
                    "kind": "word_bank", "prompt": "Fill the sentence.",
                    "choices": [], "points": 10, "attempts": 1,
                    "word_bank_text": "The cat {sat} on the mat.",
                    "word_bank_distractors": ["ran", "slept"]
                }
            }]}]
        }))
        .expect("course");
        Session::new(course)
    }

    #[test]
    fn find_and_replace_reaches_word_bank_sentence_and_distractors() {
        let mut s = session();
        let prompt_hits = s
            .execute("course.find", &json!({ "query": "Fill" }))
            .expect("find prompt");
        assert!(
            !prompt_hits["hits"].as_array().is_some_and(Vec::is_empty),
            "the walker should find the question prompt: {prompt_hits}"
        );
        let sentence_hits = s
            .execute("course.find", &json!({ "query": "cat" }))
            .expect("find sentence");
        let distractor_hits = s
            .execute("course.find", &json!({ "query": "ran" }))
            .expect("find distractor");
        let sentence_replace = s
            .execute(
                "course.replace",
                &json!({ "query": "cat", "replacement": "dog" }),
            )
            .expect("replace sentence");
        let after = s
            .course
            .slide("q1")
            .and_then(|sl| sl.question.as_ref())
            .expect("question")
            .clone();
        assert!(
            !sentence_hits["hits"].as_array().is_some_and(Vec::is_empty)
                && !distractor_hits["hits"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
                && sentence_replace["replaced"].as_u64().unwrap_or(0) > 0
                && after.word_bank_text.contains("dog"),
            "word bank text and distractors are missing from find/replace: hits={sentence_hits} distractor={distractor_hits} replace={sentence_replace} text={:?} distractors={:?}",
            after.word_bank_text,
            after.word_bank_distractors
        );
    }
}

mod set_kind_hotspot_no_image {
    use coursecraft_course::{Course, Severity};
    use coursecraft_engine::Session;
    use serde_json::json;

    fn errors(c: &Course) -> Vec<String> {
        c.validate()
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| format!("{}: {}", i.path, i.message))
            .collect()
    }

    #[test]
    fn set_kind_hotspot_adds_placeholder_image_like_insert() {
        let mut inserted = Session::blank("Hotspot insert");
        inserted
            .execute(
                "question.insert",
                &json!({ "slide": "slide1", "kind": "hotspot" }),
            )
            .expect("question.insert hotspot creates its placeholder image");
        let inserted_image = inserted
            .course
            .slide("slide1")
            .and_then(|sl| sl.question.as_ref())
            .and_then(|q| q.hotspot_image.clone());
        assert!(
            inserted_image.is_some(),
            "question.insert hotspot should have an image"
        );

        let mut switched = Session::blank("Hotspot switch");
        switched
            .execute(
                "question.insert",
                &json!({ "slide": "slide1", "kind": "multiple_choice" }),
            )
            .expect("insert multiple choice");
        let result = switched.execute(
            "question.set_kind",
            &json!({ "slide": "slide1", "kind": "hotspot" }),
        );
        assert!(
            result.is_ok(),
            "question.set_kind hotspot should add placeholders like question.insert: {result:?}"
        );
        assert!(
            errors(&switched.course).is_empty(),
            "{:?}",
            errors(&switched.course)
        );
        assert!(
            switched
                .course
                .slide("slide1")
                .and_then(|sl| sl.question.as_ref())
                .and_then(|q| q.hotspot_image.clone())
                .is_some(),
            "hotspot question should refer to an image"
        );
    }
}

mod set_kind_same_freeform {
    use coursecraft_engine::Session;
    use serde_json::json;

    #[test]
    fn set_kind_same_freeform_keeps_correct_when() {
        let mut s = Session::blank("Freeform kind");
        s.execute("variable.add", &json!({ "name": "flag", "value": false }))
            .expect("variable");
        s.execute(
            "question.insert",
            &json!({ "slide": "slide1", "kind": "freeform" }),
        )
        .expect("insert freeform");
        {
            let q = s
                .course
                .slide_mut("slide1")
                .unwrap()
                .question
                .as_mut()
                .unwrap();
            q.correct_when = Some(
                serde_json::from_value(json!({
                    "not": { "compare": { "variable": "flag", "op": "eq", "value": true } }
                }))
                .expect("condition"),
            );
        }
        let before = s
            .course
            .slide("slide1")
            .and_then(|sl| sl.question.as_ref())
            .and_then(|q| q.correct_when.clone());
        s.execute(
            "question.set_kind",
            &json!({ "slide": "slide1", "kind": "freeform" }),
        )
        .expect("set_kind same kind");
        let after = s
            .course
            .slide("slide1")
            .and_then(|sl| sl.question.as_ref())
            .and_then(|q| q.correct_when.clone());
        assert_eq!(
            after, before,
            "choosing the same freeform kind must not overwrite the authored grading condition"
        );
    }
}
