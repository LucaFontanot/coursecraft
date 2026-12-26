//! Courses saved before the quiz options keep their draws, scores and results. The
//! expected values were worked out by hand from the rules as they were before: the
//! shuffle of the bank, and the points of each question for the inputs beside each course.

use coursecraft_course::{CompletionStatus, Course};
use coursecraft_logic::{Effect, Input, Player, decode_suspend, encode_suspend};

use CompletionStatus::{Failed, Passed};

macro_rules! example {
    ($path:literal) => {
        include_str!(concat!("../../../examples/", $path))
    };
}

const REFERENCE: &str = example!("reference-course/course.json");
const HABITS: &str = example!("healthy-habits/course.json");

type Scored = (u32, u32, u8, CompletionStatus);

fn inputs(text: &str) -> Vec<Input> {
    serde_json::from_str(text).expect("inputs")
}

fn play(player: &mut Player<'_>, inputs: &[Input]) -> Vec<Scored> {
    inputs
        .iter()
        .flat_map(|input| player.handle(input))
        .filter_map(|effect| match effect {
            Effect::Score {
                raw,
                max,
                percent,
                status,
            } => Some((raw, max, percent, status)),
            Effect::QuizResult { .. } | Effect::QuizTime { .. } => {
                panic!("a course without the new options sends {effect:?}")
            }
            _ => None,
        })
        .collect()
}

fn results(course: &str, text: &str) -> Vec<Scored> {
    let course = Course::from_json(course).expect("course");
    let mut player = Player::with_draw_seed(&course, 0).expect("player");
    play(&mut player, &inputs(text))
}

fn drawn(course: &str, seed: u32) -> Vec<String> {
    let course = Course::from_json(course).expect("course");
    let player = Player::with_draw_seed(&course, seed).expect("player");
    player
        .play_order()
        .iter()
        .filter(|slide| course.bank_slide(&slide.id).is_some())
        .map(|slide| slide.id.clone())
        .collect()
}

#[test]
fn a_fixed_seed_draws_the_same_questions() {
    for (seed, expected) in [
        (0, ["bk-q4", "bk-q2", "bk-q3"]),
        (1, ["bk-q4", "bk-q1", "bk-q2"]),
        (2, ["bk-q3", "bk-q4", "bk-q1"]),
        (3, ["bk-q4", "bk-q3", "bk-q1"]),
    ] {
        assert_eq!(drawn(REFERENCE, seed), expected, "seed {seed}");
    }
    for (seed, expected) in [
        (0, "bank_q2"),
        (1, "bank_q3"),
        (2, "bank_q1"),
        (3, "bank_q3"),
    ] {
        assert_eq!(drawn(HABITS, seed), [expected], "seed {seed}");
    }
}

#[test]
fn the_examples_keep_their_results() {
    let hello = example!("hello-course/course.json");
    let safety = example!("safety-basics/course.json");
    let tour = example!("feature-tour/course.json");
    let showcase = example!("showcase/course.json");
    for (name, course, played, expected) in [
        (
            "hello-course",
            hello,
            example!("hello-course/pass.inputs.json"),
            (10, 10, 100, Passed),
        ),
        (
            "safety-basics",
            safety,
            example!("safety-basics/pass.inputs.json"),
            (40, 40, 100, Passed),
        ),
        (
            "feature-tour",
            tour,
            example!("feature-tour/pass.inputs.json"),
            (60, 60, 100, Passed),
        ),
        (
            "showcase",
            showcase,
            example!("showcase/pass.inputs.json"),
            (80, 80, 100, Passed),
        ),
        (
            "showcase, failed",
            showcase,
            example!("showcase/fail.inputs.json"),
            (0, 80, 0, Failed),
        ),
        (
            "healthy-habits",
            HABITS,
            example!("healthy-habits/pass.inputs.json"),
            (100, 100, 100, Passed),
        ),
        (
            "reference-course",
            REFERENCE,
            example!("reference-course/pass.inputs.json"),
            (120, 120, 100, Passed),
        ),
        // Only one of three steps in place earns points: 10 / 3, rounded down.
        (
            "reference-course, failed",
            REFERENCE,
            example!("reference-course/fail.inputs.json"),
            (3, 120, 2, Failed),
        ),
    ] {
        assert_eq!(results(course, played), [expected], "{name}");
    }
}

#[test]
fn retry_draws_again_and_the_next_result_is_whole() {
    let course = Course::from_json(REFERENCE).expect("course");
    let mut player = Player::with_draw_seed(&course, 0).expect("player");
    let results = play(
        &mut player,
        &inputs(example!("reference-course/retry-review.inputs.json")),
    );
    // The first time only one of two right answers is picked. Leaving the review enters
    // the results slide again, which submits again.
    assert_eq!(
        results,
        [
            (5, 120, 4, Failed),
            (120, 120, 100, Passed),
            (120, 120, 100, Passed),
        ]
    );
    let seed = player.state().draw_seed;
    assert_eq!(seed, 4_194_272_910);
    assert_eq!(drawn(REFERENCE, seed), ["bk-q1", "bk-q4", "bk-q2"]);
}

#[test]
fn progress_saved_halfway_goes_on_to_the_same_result() {
    let course = Course::from_json(REFERENCE).expect("course");
    let mut player = Player::with_draw_seed(&course, 0).expect("player");
    let first = play(
        &mut player,
        &inputs(example!("reference-course/partial-1.inputs.json")),
    );
    assert!(first.is_empty());
    let saved = encode_suspend(&course, player.state());
    let state = decode_suspend(&course, &saved).expect("decode");
    assert!(state.quiz_clocks.is_empty());
    let mut player = Player::resume(&course, state).expect("resume");
    let mut rest = vec![Input::Start];
    rest.extend(inputs(example!(
        "reference-course/partial-2-resume.inputs.json"
    )));
    assert_eq!(play(&mut player, &rest), [(120, 120, 100, Passed)]);
}
