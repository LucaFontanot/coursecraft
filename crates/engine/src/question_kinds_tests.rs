//! Commands for the later question kinds and their options.

use serde_json::{Value as Json, json};

use crate::Session;

fn session(question: Json) -> Session {
    let course = json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "q", "title": "Q", "objects": [], "question": question }] }] });
    let mut session = Session::blank("C");
    session.course = serde_json::from_value(course).expect("course");
    session
}

fn question(s: &Session) -> &coursecraft_course::Question {
    s.course
        .slide("q")
        .and_then(|slide| slide.question.as_ref())
        .expect("question")
}

#[track_caller]
fn ok(s: &mut Session, id: &str, params: Json) -> Json {
    s.execute(id, &params)
        .unwrap_or_else(|error| panic!("{id}: {error}"))
}

#[track_caller]
fn refused(s: &mut Session, id: &str, params: Json) {
    let before = s.course.clone();
    assert!(s.execute(id, &params).is_err(), "{id} {params}");
    assert_eq!(s.course, before, "{id} left a change behind");
}

#[test]
fn a_numeric_answer_takes_and_loses_a_tolerance() {
    let mut s = session(json!({ "kind": "numeric", "prompt": "P", "choices": [],
        "numeric_answers": [{ "condition": "equal_to", "value": 5 }] }));
    let update = "question.update_numeric_answer";
    let tolerance = |s: &Session| question(s).numeric_answers[0].tolerance;
    ok(
        &mut s,
        update,
        json!({ "slide": "q", "index": 0, "tolerance": 0.5 }),
    );
    assert_eq!(tolerance(&s), Some(0.5));
    // Another change keeps it.
    ok(
        &mut s,
        update,
        json!({ "slide": "q", "index": 0, "value": 6 }),
    );
    assert_eq!(tolerance(&s), Some(0.5));
    refused(
        &mut s,
        update,
        json!({ "slide": "q", "index": 0, "tolerance": -1 }),
    );
    refused(
        &mut s,
        update,
        json!({ "slide": "q", "index": 0, "condition": "less_than", "tolerance": 1 }),
    );
    ok(
        &mut s,
        update,
        json!({ "slide": "q", "index": 0, "condition": "less_than" }),
    );
    assert_eq!(tolerance(&s), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tolerance(&s), Some(0.5));
    ok(
        &mut s,
        update,
        json!({ "slide": "q", "index": 0, "tolerance": null }),
    );
    assert_eq!(tolerance(&s), None);
    ok(
        &mut s,
        "question.add_numeric_answer",
        json!({ "slide": "q", "value": 1, "tolerance": 0.25 }),
    );
    assert_eq!(question(&s).numeric_answers[1].tolerance, Some(0.25));
}

#[test]
fn a_spreadsheet_row_gives_a_numeric_answer_a_tolerance() {
    let mut s = Session::blank("C");
    let import = "bank.import_csv";
    refused(
        &mut s,
        import,
        json!({ "csv": "type,question,correct\nnumeric,How long?,5\u{b1}-1\n" }),
    );
    ok(
        &mut s,
        import,
        json!({ "csv": "type,question,correct\nnumeric,How long?,5\u{b1}0.1;7+-1\n" }),
    );
    let bank = s.course.banks.last().expect("bank");
    let answers = &bank.slides[0]
        .question
        .as_ref()
        .expect("question")
        .numeric_answers;
    let tolerances: Vec<Option<f64>> = answers.iter().map(|answer| answer.tolerance).collect();
    assert_eq!(tolerances, [Some(0.1), Some(1.0)]);
}

fn ranking() -> Json {
    json!({ "kind": "sequence", "prompt": "P", "choices": [
        { "id": "a", "text": "A" }, { "id": "b", "text": "B" }, { "id": "c", "text": "C" }] })
}

#[test]
fn only_a_sequence_takes_drop_downs() {
    let mut s = session(ranking());
    ok(
        &mut s,
        "question.set_options",
        json!({ "slide": "q", "drop_downs": true }),
    );
    assert!(question(&s).drop_downs);
    // Nothing given: refused, and nothing changed.
    refused(&mut s, "question.set_options", json!({ "slide": "q" }));
    assert!(question(&s).drop_downs);
    ok(
        &mut s,
        "question.set_kind",
        json!({ "slide": "q", "kind": "multiple_choice" }),
    );
    assert!(!question(&s).drop_downs, "another kind does not keep it");
    refused(
        &mut s,
        "question.set_options",
        json!({ "slide": "q", "drop_downs": true }),
    );
}

/// A slide with three shapes, `one`, `two` and `three`, and no question.
fn shapes() -> Session {
    let mut s = session(json!(null));
    for (index, id) in ["one", "two", "three"].into_iter().enumerate() {
        ok(
            &mut s,
            "object.add",
            json!({ "slide": "q", "id": id, "name": id,
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                "frame": { "x": 100 + 200 * index, "y": 300, "w": 150, "h": 100 } }),
        );
    }
    s
}

#[test]
fn shapes_become_answers_without_marks() {
    let mut s = shapes();
    ok(
        &mut s,
        "question.convert_slide",
        json!({ "slide": "q", "type": "pick_many", "answers": ["one", "two", "three"],
            "correct": ["one", "three"] }),
    );
    let q = question(&s);
    assert!(q.pick_on_slide);
    assert_eq!(q.kind, coursecraft_course::QuestionKind::MultipleResponse);
    let texts: Vec<&str> = q.choices.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["one", "two", "three"], "named after their objects");

    // Pick one keeps the objects; a kind that cannot pick them lets them go.
    let set_kind = |s: &mut Session, kind: &str| {
        ok(
            s,
            "question.set_kind",
            json!({ "slide": "q", "kind": kind }),
        );
    };
    set_kind(&mut s, "multiple_choice");
    assert!(question(&s).pick_on_slide);
    assert!(question(&s).choices.iter().all(|c| c.object.is_some()));
    set_kind(&mut s, "sequence");
    assert!(!question(&s).pick_on_slide);
    assert!(question(&s).choices.iter().all(|c| c.object.is_none()));
}

#[test]
fn a_shape_is_an_answer_only_of_a_question_picked_on_the_slide() {
    let mut s = shapes();
    s.course = {
        let mut course = serde_json::to_value(&s.course).expect("json");
        course["scenes"][0]["slides"][0]["question"] = json!({ "kind": "multiple_choice",
            "prompt": "P", "choices": [
                { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] });
        serde_json::from_value(course).expect("course")
    };
    let give = json!({ "slide": "q", "choice": "a", "object": "one" });
    refused(&mut s, "question.set_choice_object", give.clone());
    let kinds = |s: &mut Session| {
        let missing = json!({ "slide": "q", "choice": "a", "object": "field" });
        s.execute("question.set_choice_object", &missing)
            .expect_err("a text field is no answer")
            .to_string()
    };
    ok(
        &mut s,
        "variable.add",
        json!({ "name": "typed", "value": "" }),
    );
    ok(
        &mut s,
        "object.add",
        json!({ "slide": "q", "id": "field", "name": "field",
            "kind": { "type": "text_entry", "variable": "typed" },
            "frame": { "x": 100, "y": 500, "w": 200, "h": 40 } }),
    );
    assert!(kinds(&mut s).contains("base-layer text or button object"));
    ok(
        &mut s,
        "question.set_options",
        json!({ "slide": "q", "pick_on_slide": true }),
    );
    assert!(kinds(&mut s).contains("picture, icon, shape or animation object"));
    ok(&mut s, "question.set_choice_object", give);
    // Not back to marks while a shape is an answer; the message names that answer only.
    let message = s
        .execute(
            "question.set_options",
            &json!({ "slide": "q", "pick_on_slide": false }),
        )
        .expect_err("a shape is an answer")
        .to_string();
    assert!(
        message.contains("answers \"A\": their objects"),
        "{message}"
    );
    assert!(question(&s).pick_on_slide);
    ok(
        &mut s,
        "question.set_choice_object",
        json!({ "slide": "q", "choice": "a", "object": null }),
    );
    ok(
        &mut s,
        "question.set_options",
        json!({ "slide": "q", "pick_on_slide": false }),
    );
}

#[test]
fn a_spreadsheet_brings_rankings_and_counts() {
    use coursecraft_course::QuestionKind::{Numeric, Sequence};

    let mut s = session(json!(null));
    let csv = "type,question,choice1,choice2,choice3,correct\n\
        ranking,Order them,First,Second,Third,\n\
        sequence,Move them,One,Two,,\n\
        how many,Count them,,,,7\n";
    ok(
        &mut s,
        "bank.import_csv",
        json!({ "csv": csv, "bank": "New" }),
    );
    let questions: Vec<_> = s
        .course
        .banks
        .iter()
        .flat_map(|bank| &bank.slides)
        .filter_map(|slide| slide.question.as_ref())
        .collect();
    let seen: Vec<_> = questions
        .iter()
        .map(|q| (q.kind, q.drop_downs, q.how_many, q.choices.len()))
        .collect();
    assert_eq!(
        seen,
        [
            (Sequence, true, false, 3),
            (Sequence, false, false, 2),
            (Numeric, false, true, 0)
        ]
    );
    refused(
        &mut s,
        "bank.import_csv",
        json!({ "csv": "type,question,choice1,choice2,correct\nranking,Q,A,B,1\n",
            "bank": "Other" }),
    );
}

#[test]
fn a_question_gets_and_loses_its_time_limit() {
    let mut s = session(
        json!({ "kind": "multiple_choice", "prompt": "P", "choices": [
        { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] }),
    );
    let set = |s: &mut Session, limit: Json| {
        ok(
            s,
            "question.set_options",
            json!({ "slide": "q", "time_limit_s": limit }),
        );
    };
    set(&mut s, json!(45));
    assert_eq!(question(&s).time_limit_s, Some(45));
    refused(
        &mut s,
        "question.set_options",
        json!({ "slide": "q", "time_limit_s": 5 }),
    );
    set(&mut s, Json::Null);
    assert_eq!(question(&s).time_limit_s, None);
}

#[test]
fn a_quiz_takes_a_pass_mark_in_points_and_a_number_of_attempts() {
    let mut s = Session::blank("C");
    ok(
        &mut s,
        "course.set_quiz",
        json!({ "passing_percent": 70, "passing_points": 12, "attempts": 3 }),
    );
    let quiz = s.course.quiz.expect("quiz");
    assert_eq!((quiz.passing_points, quiz.attempts), (Some(12), 3));
    assert_eq!(quiz.package_percent(), None);
    for bad in [json!({ "passing_points": 0 }), json!({ "attempts": 101 })] {
        refused(&mut s, "course.set_quiz", bad);
    }
    ok(
        &mut s,
        "course.set_quiz",
        json!({ "passing_points": null, "attempts": 0 }),
    );
    let quiz = s.course.quiz.expect("quiz");
    assert_eq!(quiz.package_percent(), Some(70));
    assert_eq!(
        serde_json::to_value(quiz).expect("json"),
        json!({ "passing_percent": 70 }),
        "nothing more in the file at the defaults"
    );
}
