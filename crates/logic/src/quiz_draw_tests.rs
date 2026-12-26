//! What a draw always and never includes, and groups drawn together. The expected
//! picks follow from the shuffle of the bank: with seed 0 the bank below comes out as
//! q2 q4 q5 q6 q3 q1, with seed 3 as q6 q5 q2 q1 q4 q3.

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::Player;

fn question(id: &str, group: &str) -> Json {
    let mut slide = json!({ "id": id, "title": id, "objects": [],
        "question": { "kind": "multiple_choice", "prompt": "P", "points": 10,
            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] } });
    if !group.is_empty() {
        slide["question"]["draw_group"] = json!(group);
    }
    slide
}

fn course(draws: &[Json], groups: &[(&str, &str)]) -> Course {
    let slides: Vec<Json> = std::iter::once(json!({ "id": "s1", "title": "s1", "objects": [] }))
        .chain(draws.iter().enumerate().map(|(i, draw)| {
            json!({ "id": format!("draw{i}"), "title": "Draw", "objects": [], "draw": draw })
        }))
        .collect();
    let bank: Vec<Json> = (1..=6)
        .map(|i| {
            let id = format!("q{i}");
            let group = groups
                .iter()
                .find(|(slide, _)| *slide == id)
                .map_or("", |(_, group)| group);
            question(&id, group)
        })
        .collect();
    Course::from_json(
        &json!({ "schema_version": 1, "id": "c", "title": "C",
            "scenes": [{ "id": "sc", "title": "Sc", "slides": slides }],
            "banks": [{ "id": "bank", "title": "Bank", "slides": bank }] })
        .to_string(),
    )
    .expect("course")
}

fn drawn(course: &Course, seed: u32) -> Vec<String> {
    Player::with_draw_seed(course, seed)
        .expect("player")
        .play_order()
        .iter()
        .skip(1)
        .map(|slide| slide.id.clone())
        .collect()
}

#[test]
fn a_draw_with_no_rules_takes_the_front_of_the_shuffled_bank() {
    let c = course(
        &[
            json!({ "bank": "bank", "count": 2 }),
            json!({ "bank": "bank", "count": 3 }),
        ],
        &[],
    );
    assert_eq!(drawn(&c, 0), ["q2", "q4", "q5", "q6", "q3"]);
    assert_eq!(drawn(&c, 3), ["q6", "q5", "q2", "q1", "q4"]);
}

#[test]
fn a_question_always_included_counts_and_keeps_its_shuffled_place() {
    let c = course(
        &[json!({ "bank": "bank", "count": 2, "always": ["q3"] })],
        &[],
    );
    assert_eq!(drawn(&c, 0), ["q2", "q3"]);
    assert_eq!(drawn(&c, 3), ["q6", "q3"]);
    for seed in 0..50 {
        let ids = drawn(&c, seed);
        assert_eq!(ids.len(), 2, "seed {seed}");
        assert!(ids.contains(&"q3".to_owned()), "seed {seed}: {ids:?}");
    }
}

#[test]
fn a_question_never_included_is_not_drawn() {
    let c = course(
        &[json!({ "bank": "bank", "count": 5, "never": ["q2"] })],
        &[],
    );
    assert_eq!(drawn(&c, 0), ["q4", "q5", "q6", "q3", "q1"]);
    for seed in 0..50 {
        assert!(!drawn(&c, seed).contains(&"q2".to_owned()), "seed {seed}");
    }
}

#[test]
fn a_draw_leaves_alone_what_a_later_draw_always_includes() {
    let c = course(
        &[
            json!({ "bank": "bank", "count": 2 }),
            json!({ "bank": "bank", "count": 2, "always": ["q2"] }),
        ],
        &[],
    );
    assert_eq!(drawn(&c, 0), ["q4", "q5", "q2", "q6"]);
}

#[test]
fn a_group_is_drawn_whole_or_not_at_all() {
    let groups = [("q1", "pair"), ("q6", "pair")];
    let c = course(&[json!({ "bank": "bank", "count": 4 })], &groups);
    // The pair does not fit after three others, so the next single question comes in.
    assert_eq!(drawn(&c, 0), ["q2", "q4", "q5", "q3"]);
    // Here the pair comes first, in the bank's order.
    assert_eq!(drawn(&c, 3), ["q1", "q6", "q5", "q2"]);
    for seed in 0..100 {
        let ids = drawn(&c, seed);
        assert_eq!(ids.len(), 4, "seed {seed}");
        assert_eq!(
            ids.contains(&"q1".to_owned()),
            ids.contains(&"q6".to_owned()),
            "seed {seed}: {ids:?}"
        );
    }
}

#[test]
fn the_draw_looks_ahead_so_groups_fill_the_count() {
    // Two groups of three and a count of 3: one group whole.
    let groups = [
        ("q1", "a"),
        ("q2", "a"),
        ("q3", "b"),
        ("q4", "b"),
        ("q5", "b"),
        ("q6", "a"),
    ];
    let c = course(&[json!({ "bank": "bank", "count": 3 })], &groups);
    for seed in 0..20 {
        let ids = drawn(&c, seed);
        assert_eq!(ids.len(), 3, "seed {seed}");
        assert!(
            ids == ["q1", "q2", "q6"] || ids == ["q3", "q4", "q5"],
            "seed {seed}: {ids:?}"
        );
    }
    // Pairs only: an odd count cannot be met and the draw takes one less.
    let groups = [
        ("q1", "a"),
        ("q2", "a"),
        ("q3", "b"),
        ("q4", "b"),
        ("q5", "c"),
        ("q6", "c"),
    ];
    let c = course(&[json!({ "bank": "bank", "count": 3 })], &groups);
    assert_eq!(drawn(&c, 0).len(), 2);
}

#[test]
fn a_rule_on_one_question_holds_for_its_whole_group() {
    let groups = [("q1", "pair"), ("q6", "pair")];
    let c = course(
        &[json!({ "bank": "bank", "count": 3, "always": ["q1"] })],
        &groups,
    );
    assert_eq!(drawn(&c, 0), ["q2", "q1", "q6"]);
    let c = course(
        &[json!({ "bank": "bank", "count": 4, "never": ["q1"] })],
        &groups,
    );
    assert_eq!(drawn(&c, 0), ["q2", "q4", "q5", "q3"]);
}
