//! M58: the author's own player buttons through the session.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn added(s: &mut Session, label: &str, steps: Json) -> String {
    let result = ok(
        s,
        "player.button_add",
        json!({ "label": label, "steps": steps }),
    );
    result["id"].as_str().expect("id").to_owned()
}

fn labels(s: &Session) -> Vec<&str> {
    let buttons = &s.course.player.buttons;
    buttons.iter().map(|b| b.label.as_str()).collect()
}

#[test]
fn buttons_are_added_changed_moved_and_removed() {
    let mut s = Session::blank("Buttons");
    let print = json!([{ "action": { "action": "print_slide" } }]);
    let one = added(&mut s, "One", print.clone());
    let two = added(&mut s, "Two", print);
    assert_ne!(one, two);
    ok(&mut s, "player.button_move", json!({ "id": two, "to": 0 }));
    assert_eq!(labels(&s), ["Two", "One"]);
    ok(
        &mut s,
        "player.button_update",
        json!({ "id": one, "label": "Print", "place": "tab" }),
    );
    assert_eq!(labels(&s), ["Two", "Print"]);
    ok(&mut s, "player.button_remove", json!({ "id": two }));
    assert_eq!(labels(&s), ["Print"]);
}

#[test]
fn a_step_of_one_slide_is_refused() {
    let mut s = Session::blank("Buttons");
    let refused = s.execute(
        "player.button_add",
        &json!({ "label": "Play", "steps": [
            { "action": { "action": "play_media", "object": "video" } }
        ] }),
    );
    assert!(refused.is_err());
    assert!(s.course.player.buttons.is_empty());
}

#[test]
fn deleting_a_slide_takes_the_steps_that_open_it() {
    let mut s = Session::blank("Buttons");
    ok(&mut s, "slide.add", json!({ "title": "Two" }));
    let second = s.course.slides().nth(1).expect("slide").id.clone();
    added(
        &mut s,
        "Go",
        json!([{ "action": { "action": "jump_to_slide", "target": { "id": second } } }]),
    );
    ok(&mut s, "slide.delete", json!({ "slide": second }));
    assert!(s.course.player.buttons.is_empty());
}
