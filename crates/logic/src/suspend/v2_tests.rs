//! Carrying saved progress over to another build of the course.

use std::collections::BTreeMap;

use coursecraft_course::{Course, Value};

use super::*;
use crate::{
    Answer, Effect, Input, Player, PlayerState, decode_suspend, decode_suspend_report,
    encode_suspend,
};

const BUILD_A: &str = "0f0e0d0c-0b0a-8908-8706-050403020100";
const BUILD_B: &str = "00010203-0405-8607-8809-0a0b0c0d0e0f";

fn mc(correct: &str) -> String {
    format!(
        r#"{{ "kind": "multiple_choice", "prompt": "P", "attempts": 1, "choices": [
            {{ "id": "a", "text": "A", "correct": {a} }},
            {{ "id": "b", "text": "B", "correct": {b} }} ] }}"#,
        a = correct == "a",
        b = correct == "b"
    )
}

fn bank_slide(id: &str, correct: &str) -> String {
    format!(
        r#"{{ "id": "{id}", "title": "{id}", "duration_ms": 1000, "question": {q} }}"#,
        q = mc(correct)
    )
}

fn tab(id: &str) -> String {
    format!(
        r#"{{ "id": "{id}", "kind": {{ "type": "button", "label": "Tab" }},
             "frame": {{ "x": 0, "y": 0, "w": 10, "h": 10 }} }}"#
    )
}

/// Version A of the course, or version B: a slide added at the start, a variable
/// added before the others, another object on the intro slide and the first drawn
/// bank question's correct answer changed.
fn build(version_b: bool, changed_bank_slide: Option<&str>) -> Course {
    let vars = if version_b {
        r#"[{ "name": "added", "value": 0 }, { "name": "note", "value": "" }, { "name": "flag", "value": false }]"#
    } else {
        r#"[{ "name": "note", "value": "" }, { "name": "flag", "value": false }]"#
    };
    let intro_objects = if version_b {
        format!("[{}, {}]", tab("tab0"), tab("tab1"))
    } else {
        format!("[{}]", tab("tab1"))
    };
    let bank: Vec<String> = ["bq1", "bq2", "bq3"]
        .iter()
        .map(|id| {
            let correct = if version_b && changed_bank_slide == Some(*id) {
                "b"
            } else {
                "a"
            };
            bank_slide(id, correct)
        })
        .collect();
    let first = if version_b {
        r#"{ "id": "new0", "title": "New", "duration_ms": 1000 },"#
    } else {
        ""
    };
    let json = format!(
        r#"{{ "schema_version": 1, "id": "imp", "title": "Imp",
            "slide_size": {{ "w": 1280, "h": 720 }},
            "build_id": "{build}",
            "variables": {vars},
            "banks": [{{ "id": "bank1", "title": "Bank", "slides": [{bank}] }}],
            "scenes": [{{ "id": "sc", "title": "S", "slides": [
                {first}
                {{ "id": "intro", "title": "Intro", "duration_ms": 1000, "objects": {intro_objects} }},
                {{ "id": "q1", "title": "Q1", "duration_ms": 1000, "question": {q1} }},
                {{ "id": "draw", "title": "Draw", "duration_ms": 1000, "draw": {{ "bank": "bank1", "count": 2 }} }},
                {{ "id": "end", "title": "End", "duration_ms": 1000 }}
            ] }}] }}"#,
        build = if version_b { BUILD_B } else { BUILD_A },
        bank = bank.join(","),
        q1 = mc("a"),
    );
    Course::from_json(&json).expect("course")
}

fn answer() -> Answer {
    Answer {
        correct: true,
        attempts: 1,
        points: 10,
    }
}

/// Version A's state at the second drawn question: everything visited, both
/// drawn questions and q1 answered, a tab visited and two variables set.
fn saved_state(a: &Course) -> (PlayerState, Vec<String>) {
    let player = Player::with_draw_seed(a, 0).expect("player");
    let order: Vec<String> = player.play_order().iter().map(|s| s.id.clone()).collect();
    assert_eq!(order.len(), 5, "{order:?}");
    let drawn = vec![order[2].clone(), order[3].clone()];
    let mut st = player.state().clone();
    st.slide = 3;
    st.visited = order[..4].iter().cloned().collect();
    st.object_states.insert(
        "intro".into(),
        BTreeMap::from([("tab1".to_owned(), "visited".to_owned())]),
    );
    st.variables
        .insert("note".into(), Value::Text("hello".into()));
    st.variables.insert("flag".into(), Value::Bool(true));
    st.answers.insert("q1".into(), answer());
    st.answers.insert(drawn[0].clone(), answer());
    st.answers.insert(drawn[1].clone(), answer());
    (st, drawn)
}

#[test]
fn same_build_round_trips_exactly() {
    let a = build(false, None);
    let (st, _) = saved_state(&a);
    let saved = encode_suspend(&a, &st);
    assert!(saved.starts_with("cc2:"), "{saved}");
    let (back, report) = decode_suspend_report(&a, &saved).expect("decode");
    assert!(report.is_none(), "same build is not an import");
    assert_eq!(back.slide, st.slide);
    assert_eq!(back.visited, st.visited);
    assert_eq!(back.variables, st.variables);
    assert_eq!(back.answers, st.answers);
    assert_eq!(
        back.object_states.get("intro").and_then(|m| m.get("tab1")),
        Some(&"visited".to_owned())
    );
}

#[test]
fn same_build_id_with_a_different_course_is_corrupt_data() {
    let a = build(false, None);
    let (st, drawn) = saved_state(&a);
    let saved = encode_suspend(&a, &st);
    // Version B content under version A's build id: the data cannot fit exactly.
    let mut b = build(true, Some(&drawn[0]));
    b.build_id = a.build_id.clone();
    assert!(decode_suspend(&b, &saved).is_err());
}

/// The reported bug: after the course was updated and republished, Moodle handed the
/// player the old suspend data. Read by position, an old answer locked a different
/// question, so its choices could not be selected and its button never enabled.
#[test]
fn legacy_cc1_reads_by_position_and_locks_the_wrong_question() {
    let a = build(false, None);
    let (mut st, drawn) = saved_state(&a);
    // Only answers, so nothing else makes the positional read fail outright.
    st.object_states.clear();
    st.variables = a
        .variables
        .iter()
        .map(|v| (v.name.clone(), v.value.clone()))
        .collect();
    let b = build(true, Some(&drawn[0]));
    let old = super::super::encode_suspend_v1(&a, &st);
    let back = decode_suspend(&b, &old).expect("cc1 still reads");
    // In B every slide moved down one place, but cc1 answers are read by place:
    // A's q1 answer lands on the intro slide, which has no question, and the
    // second drawn question, answered in A, comes back unanswered.
    assert!(back.answers.contains_key("intro"), "{:?}", back.answers);
    assert!(!back.answers.contains_key(&drawn[1]), "{:?}", back.answers);
}

#[test]
fn another_build_imports_by_slide_identity() {
    let a = build(false, None);
    let (st, drawn) = saved_state(&a);
    let saved = encode_suspend(&a, &st);
    let b = build(true, Some(&drawn[0]));

    let (back, report) = decode_suspend_report(&b, &saved).expect("import");
    let report = report.expect("another build is an import");
    assert_eq!(report.slides_kept, 5);
    assert_eq!(report.slides_dropped, 0);
    assert!(!report.moved_current);
    assert_eq!(report.object_slides_reset, 1, "intro gained an object");
    assert_eq!(report.variables_dropped, 0);
    assert_eq!(report.answers_dropped, 1, "the changed drawn question");

    let player = Player::with_draw_seed(&b, 0).expect("player");
    let order: Vec<String> = player.play_order().iter().map(|s| s.id.clone()).collect();
    assert_eq!(order[0], "new0");
    assert_eq!(
        order.get(back.slide).map(String::as_str),
        Some(drawn[1].as_str()),
        "resumes on the same slide"
    );
    assert!(!back.visited.contains("new0"));
    for id in ["intro", "q1", drawn[0].as_str(), drawn[1].as_str()] {
        assert!(back.visited.contains(id), "{id} visited");
    }
    assert_eq!(back.answers.get("q1"), Some(&answer()));
    assert_eq!(back.answers.get(&drawn[1]), Some(&answer()));
    assert!(!back.answers.contains_key(&drawn[0]));
    assert!(!back.answers.contains_key("intro"));
    assert_eq!(
        back.object_states.get("intro").and_then(|m| m.get("tab1")),
        Some(&"normal".to_owned()),
        "a changed slide starts from its initial states"
    );
    assert_eq!(
        back.variables.get("note"),
        Some(&Value::Text("hello".into()))
    );
    assert_eq!(back.variables.get("flag"), Some(&Value::Bool(true)));
    assert_eq!(back.variables.get("added"), Some(&Value::Number(0.0)));

    // The changed question can be answered again.
    let mut resumed = Player::resume(&b, back).expect("resume");
    resumed.handle(&Input::Start);
    resumed.handle(&Input::Jump {
        slide: drawn[0].clone(),
    });
    resumed.handle(&Input::Tick { ms: 500 });
    let fx = resumed.handle(&Input::SelectChoice { choice: "a".into() });
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::ChoiceSelected { selected: true, .. })),
        "{fx:?}"
    );
    assert!(
        !fx.iter().any(
            |e| matches!(e, Effect::Warning { message } if message.contains("already answered"))
        ),
        "{fx:?}"
    );
}

#[test]
fn a_deleted_current_slide_resumes_on_the_nearest_earlier_one() {
    let a = build(false, None);
    let (mut st, _) = saved_state(&a);
    st.slide = 4; // "end"
    let saved = encode_suspend(&a, &st);
    let mut b = build(false, None);
    b.build_id = Some(BUILD_B.into());
    if let Some(scene) = b.scenes.first_mut() {
        scene.slides.retain(|s| s.id != "end");
    }
    let (back, report) = decode_suspend_report(&b, &saved).expect("import");
    let report = report.expect("import");
    assert!(report.moved_current);
    assert_eq!(report.slides_dropped, 1);
    let player = Player::with_draw_seed(&b, 0).expect("player");
    assert_eq!(back.slide, player.play_order().len() - 1);
}

#[test]
fn a_reused_slide_id_is_a_different_slide() {
    let a = build(false, None);
    let (st, _) = saved_state(&a);
    let saved = encode_suspend(&a, &st);
    // q1 was deleted and a new slide took its id: it has its own uid.
    let mut b = build(false, None);
    b.build_id = Some(BUILD_B.into());
    if let Some(q1) = b.scenes.first_mut().and_then(|s| s.slides.get_mut(1)) {
        q1.uid = coursecraft_course::stable_uid(&[b"a brand new slide"]);
    }
    let (back, report) = decode_suspend_report(&b, &saved).expect("import");
    let report = report.expect("import");
    assert_eq!(report.slides_dropped, 1);
    assert!(!back.visited.contains("q1"));
    assert!(!back.answers.contains_key("q1"));
}

#[test]
fn rewording_a_question_keeps_the_answer() {
    let a = build(false, None);
    let (st, _) = saved_state(&a);
    let saved = encode_suspend(&a, &st);
    let mut b = a.clone();
    b.build_id = Some(BUILD_B.into());
    if let Some(q) = b
        .scenes
        .first_mut()
        .and_then(|s| s.slides.get_mut(1))
        .and_then(|s| s.question.as_mut())
    {
        q.prompt = "Reworded".into();
        if let Some(c) = q.choices.first_mut() {
            c.text = "Reworded choice".into();
        }
    }
    let (back, report) = decode_suspend_report(&b, &saved).expect("import");
    assert_eq!(report.map(|r| r.answers_dropped), Some(0));
    assert_eq!(back.answers.get("q1"), Some(&answer()));
}

#[test]
fn hostile_payloads_fail_without_panicking() {
    let a = build(false, None);
    for bad in [
        "cc2:",
        "cc2:AAAA",
        "cc2:!!!!",
        "cc2:_____________________________________________w",
        "cc3:AAAA",
    ] {
        assert!(decode_suspend(&a, bad).is_err(), "{bad}");
    }
    // A slide count far beyond the data.
    let mut raw = vec![0u8; 16];
    raw.extend_from_slice(&[0, 0, 0xff, 0xff, 0xff, 0xff, 0x0f]);
    let text = format!("cc2:{}", encode_base64url(&raw));
    assert!(decode_suspend(&a, &text).is_err());
}

#[test]
fn a_large_course_stays_well_inside_scorm_12s_limit() {
    let slides: Vec<String> = (0..500)
        .map(|i| format!(r#"{{ "id": "s{i}", "title": "S", "duration_ms": 1000 }}"#))
        .collect();
    let json = format!(
        r#"{{ "schema_version": 1, "id": "big", "title": "Big",
            "scenes": [{{ "id": "sc", "title": "S", "slides": [{}] }}] }}"#,
        slides.join(",")
    );
    let c = Course::from_json(&json).expect("course");
    let mut st = Player::new(&c).expect("player").state().clone();
    st.visited = (0..500).map(|i| format!("s{i}")).collect();
    st.slide = 499;
    let saved = encode_suspend(&c, &st);
    assert!(saved.len() < 2_000, "{} chars", saved.len());
    assert_eq!(
        decode_suspend(&c, &saved).expect("decode").visited,
        st.visited
    );
}

/// The reported reload bug: questions with only per-choice feedback layers (as
/// Storyline imports them) came back from a page reload answered and locked but
/// with no layer, so neither the choices nor any Continue button worked.
#[test]
fn a_reload_on_an_answered_question_shows_a_feedback_layer_again() {
    let json = r#"{ "schema_version": 1, "id": "fb", "title": "Fb",
        "scenes": [{ "id": "sc", "title": "S", "slides": [
            { "id": "q", "title": "Q", "duration_ms": 1000,
              "objects": [{ "id": "submit", "kind": { "type": "button", "label": "OK" },
                            "frame": { "x": 0, "y": 0, "w": 10, "h": 10 } }],
              "triggers": [{ "action": { "action": "submit_question" },
                             "when": { "event": "click", "object": "submit" } }],
              "question": { "kind": "multiple_choice", "prompt": "P", "attempts": 1,
                "choices": [
                  { "id": "a", "text": "A", "correct": true, "feedback_layer": "right" },
                  { "id": "b", "text": "B", "feedback_layer": "wrong-b" },
                  { "id": "c", "text": "C", "feedback_layer": "wrong-c" } ] },
              "layers": [
                { "id": "wrong-c", "name": "Incorrect" },
                { "id": "wrong-b", "name": "Incorrect" },
                { "id": "right", "name": "Correct" } ] },
            { "id": "end", "title": "End", "duration_ms": 1000 } ] }] }"#;
    let c = Course::from_json(json).expect("course");
    for (pick, expected) in [("a", "right"), ("c", "wrong-b")] {
        let mut p = Player::new(&c).expect("player");
        p.handle(&Input::Start);
        p.handle(&Input::SelectChoice {
            choice: pick.into(),
        });
        p.handle(&Input::Click {
            object: "submit".into(),
        });
        let saved = encode_suspend(&c, p.state());
        let state = decode_suspend(&c, &saved).expect("decode");
        let mut resumed = Player::resume(&c, state).expect("resume");
        let fx = resumed.handle(&Input::Start);
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::LayerShown { layer } if layer == expected)),
            "pick {pick}: {fx:?}"
        );
    }
}

/// Item 16 (0.4.0 3.7f): a lightbox is never saved; resuming from inside one
/// returns to the base slide, keeping variables and visited slides.
fn lightbox_course() -> Course {
    let json = r#"{ "schema_version": 1, "id": "lb", "title": "LB",
        "variables": [{ "name": "v", "value": 0 }],
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
          { "id": "base", "title": "Base", "duration_ms": 1000,
            "objects": [{ "id": "open", "kind": { "type": "button", "label": "Open" },
                "frame": { "x": 0, "y": 0, "w": 10, "h": 10 } }],
            "triggers": [{ "action": { "action": "lightbox_slide", "slide": "box" },
                "when": { "event": "click", "object": "open" } }] },
          { "id": "box", "title": "Box", "duration_ms": 1000,
            "objects": [{ "id": "set", "kind": { "type": "button", "label": "Set" },
                "frame": { "x": 0, "y": 0, "w": 10, "h": 10 } }],
            "triggers": [{ "action": { "action": "set_variable", "variable": "v", "value": 5 },
                "when": { "event": "click", "object": "set" } }] } ] }] }"#;
    Course::from_json(json).expect("lightbox course")
}

fn in_lightbox(c: &Course) -> Player<'_> {
    let mut p = Player::new(c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Click {
        object: "open".into(),
    });
    p.handle(&Input::Click {
        object: "set".into(),
    });
    assert!(p.lightbox_open());
    assert_eq!(p.variable("v"), Some(&Value::Number(5.0)));
    p
}

#[test]
fn resuming_from_inside_a_lightbox_returns_to_the_base_slide() {
    let c = lightbox_course();
    let p = in_lightbox(&c);
    let base = c.slide_index("base").expect("base");
    for saved in [
        encode_suspend(&c, p.state()),
        crate::suspend::encode_suspend_v1(&c, p.state()),
    ] {
        let state = decode_suspend(&c, &saved).expect("decode");
        assert_eq!(state.slide, base, "{saved}");
        assert!(state.lightbox.is_none());
        assert!(state.visited.contains("box"), "visited survives");
        assert_eq!(state.variables.get("v"), Some(&Value::Number(5.0)));
        let mut resumed = Player::resume(&c, state).expect("resume");
        resumed.handle(&Input::Start);
        assert!(!resumed.lightbox_open());
        assert_eq!(resumed.current_slide().map(|s| s.id.as_str()), Some("base"));
        assert_eq!(resumed.variable("v"), Some(&Value::Number(5.0)));
    }
    assert!(encode_suspend(&c, p.state()).starts_with("cc2:"));
    assert!(crate::suspend::encode_suspend_v1(&c, p.state()).starts_with("cc1:"));
}

#[test]
fn hostile_records_of_submissions_are_refused() {
    let course: Course = serde_json::from_value(serde_json::json!({
        "schema_version": 1, "id": "c", "title": "C",
        "build_id": "11111111-1111-4111-8111-111111111111",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "q", "title": "Q", "question": { "kind": "multiple_choice", "prompt": "P",
                "choices": [{ "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B" }] } },
            { "id": "r", "title": "R" }] }],
        "quizzes": [{ "id": "first", "title": "First", "slide": "r", "questions": ["q"],
            "settings": { "passing_percent": 50 } }]
    }))
    .expect("course");
    let mut state = Player::new(&course).expect("player").state().clone();
    state.quiz_submissions.insert("first".into(), true);
    let text = encode_suspend(&course, &state);
    assert_eq!(
        decode_suspend(&course, &text)
            .expect("decode")
            .quiz_submissions,
        state.quiz_submissions
    );

    let raw = crate::suspend::decode_base64url_for_test(
        text.strip_prefix(crate::SUSPEND_PREFIX_V4).expect("cc4"),
    );
    let decode = |bytes: &[u8]| {
        let text = format!(
            "{}{}",
            crate::SUSPEND_PREFIX_V4,
            crate::suspend::encode_base64url_for_test(bytes)
        );
        decode_suspend(&course, &text)
    };
    // The section is the count, then the key (4 bytes) and the flag.
    let start = raw.len() - 6;
    // Without it, the text is read as before it existed.
    assert!(
        decode(&raw[..start])
            .expect("decode")
            .quiz_submissions
            .is_empty()
    );
    let mut bytes = raw.clone();
    bytes[raw.len() - 1] = 2;
    assert_eq!(decode(&bytes), Err(SuspendError::CorruptData));
    let mut bytes = raw.clone();
    bytes[start + 1] ^= 1;
    assert_eq!(
        decode(&bytes),
        Err(SuspendError::CorruptData),
        "no such quiz"
    );
    let mut bytes = raw[..start].to_vec();
    bytes.push(0);
    assert_eq!(decode(&bytes), Err(SuspendError::TrailingBytes));
    for end in start + 1..raw.len() {
        assert!(decode(&raw[..end]).is_err(), "{end}");
    }
}
