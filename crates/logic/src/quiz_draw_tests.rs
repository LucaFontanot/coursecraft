//! What a draw always and never includes, and groups drawn together. The expected
//! picks follow from the shuffle of the bank: with seed 0 the bank below comes out as
//! q2 q4 q5 q6 q3 q1, with seed 3 as q6 q5 q2 q1 q4 q3.

use std::collections::BTreeSet;

use coursecraft_course::{BankDraw, Course, Slide, best_draw_total};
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

/// The same picks as `pick_units` makes, without always, never or reserved questions,
/// looking ahead anew for each part.
fn simple_picks(sizes: &[usize], count: usize) -> Vec<bool> {
    let mut goal = best_draw_total(sizes, count);
    sizes
        .iter()
        .enumerate()
        .map(|(i, size)| {
            let take =
                *size <= goal && best_draw_total(&sizes[i + 1..], goal - size) == goal - size;
            if take {
                goal -= size;
            }
            take
        })
        .collect()
}

fn picks(sizes: &[usize], count: usize) -> Vec<bool> {
    let total: usize = sizes.iter().sum();
    let slides: Vec<Slide> = (0..total)
        .map(|i| serde_json::from_value(question(&format!("q{i}"), "")).expect("slide"))
        .collect();
    let mut rest = slides.iter();
    let units: Vec<Vec<&Slide>> = sizes
        .iter()
        .map(|size| rest.by_ref().take(*size).collect())
        .collect();
    let draw: BankDraw =
        serde_json::from_value(json!({ "bank": "bank", "count": count })).expect("draw");
    crate::draw::pick_units(&units, &draw, &BTreeSet::new())
}

#[test]
fn one_table_picks_what_looking_ahead_each_time_picks() {
    // Every mix of five parts of 1 to 3 questions, and every count.
    for mix in 0..3usize.pow(5) {
        let sizes: Vec<usize> = (0..5u32).map(|i| mix / 3usize.pow(i) % 3 + 1).collect();
        let total: usize = sizes.iter().sum();
        for count in 0..=total {
            assert_eq!(
                picks(&sizes, count),
                simple_picks(&sizes, count),
                "{sizes:?} {count}"
            );
        }
    }
}

#[test]
fn a_large_bank_with_groups_draws_quickly() {
    let sizes: Vec<usize> = (0..1000).map(|i| i % 4 + 1).collect();
    let start = std::time::Instant::now();
    let picked = picks(&sizes, 1201);
    // Looking ahead anew for each of the 1000 parts takes minutes in a test build.
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    let total: usize = sizes
        .iter()
        .zip(&picked)
        .filter(|(_, take)| **take)
        .map(|(size, _)| size)
        .sum();
    assert_eq!(total, 1201);
}

#[test]
fn the_kept_draws_follow_a_retry() {
    let mut c = course(&[json!({ "bank": "bank", "count": 3 })], &[]);
    c.scenes[0].slides[0].triggers.push(
        serde_json::from_value(json!({ "when": { "event": "timeline_starts" },
            "action": { "action": "retry_quiz" } }))
        .expect("trigger"),
    );
    let mut player = Player::with_draw_seed(&c, 0).expect("player");
    let before = player.drawn.clone();
    player.handle(&crate::Input::Start);
    assert_ne!(player.st.draw_seed, 0);
    assert_eq!(
        *player.drawn,
        *crate::draw::drawn_by(&c, player.st.draw_seed)
    );
    assert_eq!(player.drawn.len(), before.len());
    assert_eq!(player.slide_position("draw0"), Some(1));
    // A host that rebuilds the player keeps the list.
    let plan = player.play_plan();
    let state = player.state().clone();
    let again = Player::resume_trusted(&c, state, &plan).expect("resume");
    assert_eq!(*again.drawn, *player.drawn);
}
