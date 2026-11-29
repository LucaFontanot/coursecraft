//! `variable.*` commands: rename, change type, duplicate and delete.

use coursecraft_course::{Action, Event, Trigger, Value, VarOp};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

/// A blank course with number variable `v`, a trigger adding 1 to it when it
/// changes, and `%v%` in the scene title.
fn session() -> Session {
    let mut s = Session::blank("T");
    ok(&mut s, "variable.add", json!({ "name": "v", "value": 1 }));
    let slide = s.course.slide_mut("slide1").unwrap();
    slide.triggers.push(Trigger {
        action: Action::SetVariable {
            variable: "v".into(),
            op: VarOp::Add,
            value: Some(Value::Number(1.0).into()),
        },
        when: Event::VariableChanges {
            variable: "v".into(),
        },
        condition: None,
        disabled: false,
    });
    s.course.scenes[0].title = "Score %v% of %vv%".into();
    s
}

#[test]
fn rename_updates_triggers_and_text_references_and_undoes() {
    let mut s = session();
    let before = s.course.clone();
    let out = ok(
        &mut s,
        "variable.rename",
        json!({ "name": "v", "new_name": "score" }),
    );
    assert_eq!(out, json!({ "uses": 3 }));
    assert!(s.course.variable("score").is_some());
    assert!(s.course.variable("v").is_none());
    assert_eq!(s.course.scenes[0].title, "Score %score% of %vv%");
    let counts = coursecraft_course::variable_use_counts(&s.course);
    assert_eq!(counts.get("score"), Some(&3));
    assert_eq!(counts.get("v"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.course, before);
}

#[test]
fn rename_refuses_taken_and_builtin_names() {
    let mut s = session();
    ok(
        &mut s,
        "variable.add",
        json!({ "name": "w", "value": true }),
    );
    for bad in ["w", "Course.Progress", "has space"] {
        assert!(
            s.execute("variable.rename", &json!({ "name": "v", "new_name": bad }))
                .is_err(),
            "{bad}"
        );
    }
    assert!(s.course.variable("v").is_some());
}

#[test]
fn change_type_only_when_unused_by_fields() {
    let mut s = session();
    assert!(
        s.execute(
            "variable.change_type",
            &json!({ "name": "v", "value": "x" })
        )
        .is_err()
    );
    ok(
        &mut s,
        "variable.add",
        json!({ "name": "free", "value": 0 }),
    );
    ok(
        &mut s,
        "variable.change_type",
        json!({ "name": "free", "value": "hello" }),
    );
    assert_eq!(
        s.course.variable("free").map(|v| v.value.clone()),
        Some(Value::Text("hello".into()))
    );
}

#[test]
fn duplicate_picks_a_free_name_and_delete_refuses_used() {
    let mut s = session();
    assert_eq!(
        ok(&mut s, "variable.duplicate", json!({ "name": "v" })),
        json!({ "name": "v_copy" })
    );
    assert_eq!(
        ok(&mut s, "variable.duplicate", json!({ "name": "v" })),
        json!({ "name": "v_copy2" })
    );
    assert!(
        s.execute("variable.delete", &json!({ "name": "v" }))
            .is_err()
    );
    ok(&mut s, "variable.delete", json!({ "name": "v_copy" }));
}
