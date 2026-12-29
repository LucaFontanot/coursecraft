//! Checks for quiz options: time limits, quizzes with their own results slide, defaults
//! for new questions, and what a draw always or never includes.

use std::collections::BTreeSet;

use super::{Ctx, valid_name};
use crate::{
    BankDraw, Course, MAX_PASSING_POINTS, MAX_QUESTION_PENALTY, MAX_QUIZ_ATTEMPTS, MAX_QUIZ_SETS,
    MAX_QUIZ_TIME_LIMIT_S, MIN_QUIZ_TIME_LIMIT_S, Question, QuizSet, QuizSettings, best_draw_total,
    draw_units,
};

/// Longest `draw_group` name, in characters.
const MAX_DRAW_GROUP_CHARS: usize = 128;

pub(super) fn check_question_options(cx: &mut Ctx<'_>, q: &Question) {
    check_question_points(cx, "points", q.points);
    check_question_attempts(cx, "attempts", q.attempts);
    check_penalty(cx, "penalty", q.penalty);
    check_time_limit(cx, q.time_limit_s);
    if q.draw_group.trim() != q.draw_group
        || q.draw_group.chars().count() > MAX_DRAW_GROUP_CHARS
        || q.draw_group.chars().any(char::is_control)
    {
        cx.err_at(
            "draw_group",
            format!(
                "a draw group name must be at most {MAX_DRAW_GROUP_CHARS} characters, with no line breaks and no space at either end"
            ),
        );
    }
}

fn check_question_points(cx: &mut Ctx<'_>, field: &str, points: u32) {
    if points > MAX_PASSING_POINTS {
        cx.err_at(
            field,
            format!("a question may be worth at most {MAX_PASSING_POINTS} points"),
        );
    }
}

fn check_question_attempts(cx: &mut Ctx<'_>, field: &str, attempts: u32) {
    if attempts > MAX_QUIZ_ATTEMPTS {
        cx.err_at(
            field,
            format!("a question may allow at most {MAX_QUIZ_ATTEMPTS} attempts; 0 is no limit"),
        );
    }
}

fn check_penalty(cx: &mut Ctx<'_>, field: &str, penalty: u32) {
    if penalty > MAX_QUESTION_PENALTY {
        cx.err_at(
            field,
            format!("a wrong answer may take off at most {MAX_QUESTION_PENALTY} points"),
        );
    }
}

fn check_settings(cx: &mut Ctx<'_>, settings: &QuizSettings) {
    if settings.passing_percent > 100 {
        cx.err_at("passing_percent", "passing_percent must be 0..=100");
    }
    check_time_limit(cx, settings.time_limit_s);
    check_mark_and_attempts(cx, settings);
}

fn check_mark_and_attempts(cx: &mut Ctx<'_>, settings: &QuizSettings) {
    if settings
        .passing_points
        .is_some_and(|points| !(1..=MAX_PASSING_POINTS).contains(&points))
    {
        cx.err_at(
            "passing_points",
            format!("the pass mark in points must be 1..={MAX_PASSING_POINTS}"),
        );
    }
    if settings.attempts > MAX_QUIZ_ATTEMPTS {
        cx.err_at(
            "attempts",
            format!("a quiz can be taken at most {MAX_QUIZ_ATTEMPTS} times; 0 is no limit"),
        );
    }
}

/// Warns when `quiz` can not give the points its pass mark asks for.
fn check_mark_in_reach(
    course: &Course,
    cx: &mut Ctx<'_>,
    quiz: Option<&QuizSet>,
    settings: &QuizSettings,
) {
    let Some(mark) = settings.passing_points else {
        return;
    };
    let most = course.quiz_most_points(quiz);
    if u64::from(mark) > most {
        cx.warn_at(
            "passing_points",
            format!("the pass mark is {mark} points but the quiz gives at most {most}, so no learner can pass"),
        );
    }
}

fn check_time_limit(cx: &mut Ctx<'_>, seconds: Option<u32>) {
    if seconds.is_some_and(|s| !(MIN_QUIZ_TIME_LIMIT_S..=MAX_QUIZ_TIME_LIMIT_S).contains(&s)) {
        cx.err_at(
            "time_limit_s",
            format!(
                "the time limit must be {MIN_QUIZ_TIME_LIMIT_S}..={MAX_QUIZ_TIME_LIMIT_S} seconds"
            ),
        );
    }
}

/// The course-wide quiz options, the quizzes with their own results slide and the
/// question defaults. Runs again after every single-slide edit.
pub(super) fn check_quizzes(course: &Course, cx: &mut Ctx<'_>) {
    if let Some(quiz) = &course.quiz {
        // `passing_percent` is checked with the course header.
        cx.with_field("quiz", |cx| {
            check_time_limit(cx, quiz.time_limit_s);
            check_mark_and_attempts(cx, quiz);
            check_mark_in_reach(course, cx, None, quiz);
        });
    }
    if course.question_defaults.points.is_some()
        || course.question_defaults.penalty.is_some()
        || course.question_defaults.attempts.is_some()
    {
        cx.with_field("question_defaults", |cx| {
            if let Some(points) = course.question_defaults.points {
                check_question_points(cx, "points", points);
            }
            if let Some(penalty) = course.question_defaults.penalty {
                check_penalty(cx, "penalty", penalty);
            }
            if let Some(attempts) = course.question_defaults.attempts {
                check_question_attempts(cx, "attempts", attempts);
            }
        });
    }
    if course.quizzes.is_empty() {
        return;
    }
    if course.quizzes.len() > MAX_QUIZ_SETS {
        cx.err_at(
            "quizzes",
            format!("a course may have at most {MAX_QUIZ_SETS} quizzes"),
        );
        return;
    }
    let mut ids = BTreeSet::new();
    let mut results = BTreeSet::new();
    for (i, quiz) in course.quizzes.iter().enumerate() {
        cx.with_field_index("quizzes", i, |cx| {
            if !valid_name(&quiz.id) || !ids.insert(quiz.id.as_str()) {
                cx.err_at(
                    "id",
                    format!("quiz id {:?} is invalid or duplicated", quiz.id),
                );
            }
            if quiz.title.trim().is_empty() {
                cx.err_at("title", "quiz title is empty");
            }
            let results_slide = course.slides().find(|s| s.id == quiz.slide);
            match results_slide {
                None => cx.err_at(
                    "slide",
                    format!("results slide {:?} is not in a scene", quiz.slide),
                ),
                Some(slide) if slide.question.is_some() || slide.draw.is_some() => cx.err_at(
                    "slide",
                    format!("results slide {:?} must not hold a question", quiz.slide),
                ),
                Some(slide) if !course.slide_submits_results(slide) => cx.warn_at(
                    "slide",
                    format!(
                        "results slide {:?} has no Submit results trigger, so its quiz is never submitted",
                        quiz.slide
                    ),
                ),
                Some(_) => {}
            }
            if !results.insert(quiz.slide.as_str()) {
                cx.err_at(
                    "slide",
                    format!("slide {:?} is the results slide of two quizzes", quiz.slide),
                );
            }
            cx.with_field("settings", |cx| {
                check_settings(cx, &quiz.settings);
                check_mark_in_reach(course, cx, Some(quiz), &quiz.settings);
            });
            if quiz.questions.is_empty() {
                cx.err_at("questions", "a quiz needs at least one question");
            }
            let mut seen = BTreeSet::new();
            for (qi, id) in quiz.questions.iter().enumerate() {
                cx.with_field_index("questions", qi, |cx| {
                    if !seen.insert(id.as_str()) {
                        cx.err(format!("question slide {id:?} is listed twice"));
                    }
                    match course.slides().find(|s| s.id == *id) {
                        None => cx.err(format!("question slide {id:?} is not in a scene")),
                        Some(s) if s.question.is_none() && s.draw.is_none() => {
                            cx.err(format!("slide {id:?} has no question"));
                        }
                        Some(_) => {}
                    }
                });
            }
        });
        if cx.should_stop() {
            return;
        }
    }
}

/// What each draw always and never includes, and whether it can pick exactly its count
/// with the bank's groups kept together. A course with neither is not looked at.
pub(super) fn check_draw_rules(course: &Course, cx: &mut Ctx<'_>) {
    for bank in &course.banks {
        let grouped = bank.slides.iter().any(|s| {
            s.question
                .as_ref()
                .is_some_and(|q| !q.draw_group.is_empty())
        });
        let mut draws: Vec<(usize, usize, &BankDraw)> = Vec::new();
        for (si, scene) in course.scenes.iter().enumerate() {
            for (li, slide) in scene.slides.iter().enumerate() {
                if let Some(draw) = &slide.draw
                    && draw.bank == bank.id
                {
                    draws.push((si, li, draw));
                }
            }
        }
        if !grouped
            && draws
                .iter()
                .all(|(_, _, d)| d.always.is_empty() && d.never.is_empty())
        {
            continue;
        }
        let units = draw_units(&bank.slides);
        let names = |unit: &[usize], list: &[String]| {
            unit.iter()
                .filter_map(|i| bank.slides.get(*i))
                .any(|s| list.contains(&s.id))
        };
        for &(si, li, draw) in &draws {
            cx.with_field_index("scenes", si, |cx| {
                cx.with_field_index("slides", li, |cx| {
                    cx.with_field("draw", |cx| {
                        for (field, list) in [("always", &draw.always), ("never", &draw.never)] {
                            for id in list {
                                if !bank.slides.iter().any(|s| s.id == *id) {
                                    cx.err_at(
                                        field,
                                        format!("question {id:?} is not in bank {:?}", bank.id),
                                    );
                                }
                            }
                        }
                        let mut always = 0usize;
                        let mut free: Vec<usize> = Vec::new();
                        for unit in &units {
                            let wanted = names(unit, &draw.always);
                            let refused = names(unit, &draw.never);
                            let elsewhere = draws
                                .iter()
                                .any(|(s, l, d)| (*s, *l) != (si, li) && names(unit, &d.always));
                            if wanted && refused {
                                cx.err_at(
                                    "never",
                                    "a question or group cannot be both always and never included",
                                );
                            }
                            if wanted && elsewhere {
                                cx.err_at(
                                    "always",
                                    format!(
                                        "two draws from bank {:?} always include the same question",
                                        bank.id
                                    ),
                                );
                            }
                            if wanted {
                                always = always.saturating_add(unit.len());
                            } else if !refused && !elsewhere {
                                free.push(unit.len());
                            }
                        }
                        let count = draw.count as usize;
                        if always > count {
                            cx.err_at(
                                "always",
                                format!(
                                    "the draw always includes {always} questions but draws {count}"
                                ),
                            );
                            return;
                        }
                        let rest = count.saturating_sub(always);
                        let pool = free.iter().fold(0usize, |sum, n| sum.saturating_add(*n));
                        let best = best_draw_total(&free, rest);
                        if count > bank.slides.len() {
                            // Reported with the draw itself.
                        } else if pool < rest {
                            cx.err_at(
                                "count",
                                format!(
                                    "the draw takes {count} questions but only {} are left after the ones it never includes and the ones other draws always include",
                                    always.saturating_add(pool)
                                ),
                            );
                        } else if best < rest {
                            cx.warn_at(
                                "count",
                                format!(
                                    "with its groups kept together, this draw picks {} questions, not {count}",
                                    always.saturating_add(best)
                                ),
                            );
                        }
                    });
                });
            });
            if cx.should_stop() {
                return;
            }
        }
    }
}
