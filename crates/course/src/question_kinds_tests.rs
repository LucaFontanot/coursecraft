//! Question options of the later kinds: what a file may hold, what validation refuses and
//! what an older course looks like when saved again.

use serde_json::{Value as Json, json};

use crate::{NumericAnswer, Question, Severity};

fn load(question: Json) -> Question {
    serde_json::from_value(question).expect("question")
}

/// The errors of a course whose one slide asks `question`.
fn errors(question: Json) -> Vec<String> {
    let course: crate::Course = serde_json::from_value(json!({
        "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "q", "title": "Q", "objects": [], "question": question }] }] }))
    .expect("course");
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| issue.message)
        .collect()
}

fn near(value: f64, tolerance: f64) -> NumericAnswer {
    serde_json::from_value(
        json!({ "condition": "equal_to", "value": value, "tolerance": tolerance }),
    )
    .expect("answer")
}

#[test]
fn a_tolerance_takes_both_of_its_ends() {
    let answer = near(5.0, 0.1);
    for right in [4.9, 5.0, 5.1, 5.05] {
        assert!(answer.matches(right), "{right}");
    }
    for wrong in [4.89, 5.11, f64::NAN, f64::INFINITY] {
        assert!(!answer.matches(wrong), "{wrong}");
    }
    // 0.3 + 0.1 is not 0.4 in binary, yet the learner types 0.4.
    assert!(near(0.3, 0.1).matches(0.4));
    assert_eq!(answer.pattern().as_deref(), Some("4.9[:]5.1"));
    assert_eq!(answer.shown(), "= 5 \u{b1} 0.1");
    assert_eq!(answer.shown_in(true), "= 5 \u{b1} 0,1");
}

#[test]
fn a_tolerance_on_a_long_number_takes_nothing_outside_it() {
    let answer = near(123_456_789_012_345.0, 1.0);
    for right in [123_456_789_012_344.0, 123_456_789_012_346.0] {
        assert!(answer.matches(right), "{right}");
    }
    for wrong in [
        123_456_789_012_343.0,
        123_456_789_012_347.0,
        123_456_789_012_000.0,
    ] {
        assert!(!answer.matches(wrong), "{wrong}");
    }
    assert_eq!(
        answer.pattern().as_deref(),
        Some("123456789012344[:]123456789012346")
    );
    // Decimals near the twelfth digit still end where they are written.
    assert!(near(1_234_567_890.5, 0.1).matches(1_234_567_890.6));
}

#[test]
fn a_tolerance_from_a_file_is_checked() {
    let asked = |answer: Json| {
        errors(json!({ "kind": "numeric", "prompt": "P", "choices": [],
            "numeric_answers": [answer] }))
    };
    assert_eq!(
        asked(json!({ "condition": "equal_to", "value": 5, "tolerance": 0.5 })),
        Vec::<String>::new()
    );
    for bad in [
        json!({ "condition": "equal_to", "value": 5, "tolerance": 0 }),
        json!({ "condition": "equal_to", "value": 5, "tolerance": -1 }),
        json!({ "condition": "equal_to", "value": 1e308, "tolerance": 1.7e308 }),
        json!({ "condition": "greater_than", "value": 5, "tolerance": 1 }),
    ] {
        assert!(
            asked(bad.clone()).iter().any(|e| e.contains("tolerance")),
            "{bad}"
        );
    }
}

#[test]
fn an_answer_without_a_tolerance_is_saved_without_one() {
    let question = load(json!({ "kind": "numeric", "prompt": "P", "choices": [],
        "numeric_answers": [{ "condition": "equal_to", "value": 5.0 }] }));
    let saved = serde_json::to_string(&question).expect("json");
    assert!(!saved.contains("tolerance"), "{saved}");
}

#[test]
fn drop_downs_belong_to_a_sequence_and_are_left_out_when_off() {
    let choices = json!([{ "id": "a", "text": "A" }, { "id": "b", "text": "B" }]);
    let sequence = json!({ "kind": "sequence", "prompt": "P", "choices": choices });
    let plain = load(sequence.clone());
    assert!(plain.list_rows().is_empty());
    assert!(
        serde_json::to_value(&plain)
            .expect("json")
            .get("drop_downs")
            .is_none()
    );
    let mut ranked = sequence;
    ranked["drop_downs"] = json!(true);
    assert!(errors(ranked.clone()).is_empty());
    let rows: Vec<String> = load(ranked.clone())
        .list_rows()
        .iter()
        .map(|row| format!("{} {}", row.left, row.right))
        .collect();
    assert_eq!(rows, ["A 1", "B 2"], "each item's entry is its place");
    ranked["kind"] = json!("likert");
    assert!(
        errors(ranked)
            .iter()
            .any(|message| message.contains("drop_downs"))
    );
}

#[test]
fn only_pick_one_and_pick_many_are_picked_on_the_slide() {
    let choices = json!([
        { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]);
    for (kind, allowed) in [
        ("multiple_choice", true),
        ("multiple_response", true),
        ("true_false", false),
        ("sequence", false),
    ] {
        let found = errors(json!({ "kind": kind, "prompt": "P", "choices": choices,
            "pick_on_slide": true }));
        let refused = found
            .iter()
            .any(|message| message.contains("pick_on_slide"));
        assert_eq!(refused, !allowed, "{kind}: {found:?}");
    }
}

#[test]
fn how_many_belongs_to_a_numeric_question_and_warns_about_an_answer_nobody_can_give() {
    let ask = |kind: &str, value: f64| {
        json!({ "schema_version": 1, "id": "c", "title": "C",
            "scenes": [{ "id": "sc", "title": "Sc", "slides": [
                { "id": "q", "title": "Q", "objects": [], "question": {
                    "kind": kind, "prompt": "P", "choices": [], "how_many": true,
                    "numeric_answers": [{ "condition": "equal_to", "value": value }] } }] }] })
    };
    let messages = |course: Json| -> Vec<String> {
        let course: crate::Course = serde_json::from_value(course).expect("course");
        course
            .validate()
            .into_iter()
            .map(|issue| issue.message)
            .collect()
    };
    let has = |found: &[String], word: &str| found.iter().any(|m| m.contains(word));
    assert!(!has(&messages(ask("numeric", 3.0)), "count"));
    assert!(has(&messages(ask("numeric", 2.5)), "not a count"));
    assert!(has(&messages(ask("numeric", -1.0)), "not a count"));
    assert!(has(&messages(ask("essay", 3.0)), "how_many"));
}

#[test]
fn a_question_takes_the_same_time_limits_as_a_quiz() {
    let ask = |seconds: u32| {
        errors(
            json!({ "kind": "multiple_choice", "prompt": "P", "time_limit_s": seconds,
            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] }),
        )
    };
    assert!(ask(10).is_empty());
    assert!(ask(86_400).is_empty());
    for seconds in [0, 9, 86_401] {
        assert!(ask(seconds).iter().any(|m| m.contains("time limit")));
    }
}
