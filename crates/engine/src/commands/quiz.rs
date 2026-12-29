//! Quiz options: the course-wide quiz, quizzes with their own results slide, and what a
//! new question starts with. See `docs/spec/course-model.md`, "Quiz options".

use coursecraft_course::{
    Course, MAX_PASSING_POINTS, MAX_QUESTION_PENALTY, MAX_QUIZ_ATTEMPTS, MAX_QUIZ_SETS,
    MAX_QUIZ_TIME_LIMIT_S, MIN_QUIZ_TIME_LIMIT_S, QuizSet, QuizSettings,
};
use serde_json::{Value as Json, json};

use super::{bad, keep_valid, obj, opt, req, text};
use crate::{EngineError, Result, Session};

/// The `time_limit_s` of a quiz or a question: `None` when it is not there, `Some(None)` for
/// null, which takes the limit away.
pub(super) fn time_limit(
    cmd: &str,
    map: &serde_json::Map<String, Json>,
) -> Result<Option<Option<u32>>> {
    let Some(value) = map.get("time_limit_s") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(None));
    }
    value
        .as_u64()
        .and_then(|seconds| u32::try_from(seconds).ok())
        .filter(|seconds| (MIN_QUIZ_TIME_LIMIT_S..=MAX_QUIZ_TIME_LIMIT_S).contains(seconds))
        .map(|seconds| Some(Some(seconds)))
        .ok_or_else(|| {
            bad(
                cmd,
                format!(
                    "`time_limit_s` must be {MIN_QUIZ_TIME_LIMIT_S}..={MAX_QUIZ_TIME_LIMIT_S} or null"
                ),
            )
        })
}

/// A pass mark in points; null goes back to the percentage.
fn passing_points(cmd: &str, value: &Json) -> Result<Option<u32>> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_u64()
        .and_then(|points| u32::try_from(points).ok())
        .filter(|points| (1..=MAX_PASSING_POINTS).contains(points))
        .map(Some)
        .ok_or_else(|| {
            bad(
                cmd,
                format!("`passing_points` must be 1..={MAX_PASSING_POINTS} or null"),
            )
        })
}

/// `base` with the quiz settings `p` names. A key that is not there keeps its value.
fn merged_settings(cmd: &str, p: &Json, mut base: QuizSettings) -> Result<QuizSettings> {
    let map = obj(cmd, p)?;
    match map.get("passing_percent") {
        None => {}
        Some(value) => match value.as_u64().and_then(|n| u8::try_from(n).ok()) {
            Some(percent) if percent <= 100 => base.passing_percent = percent,
            _ => return Err(bad(cmd, "`passing_percent` must be an integer 0..=100")),
        },
    }
    if let Some(limit) = time_limit(cmd, map)? {
        base.time_limit_s = limit;
    }
    if let Some(value) = map.get("passing_points") {
        base.passing_points = passing_points(cmd, value)?;
    }
    if let Some(attempts) = opt::<u32>(cmd, p, "attempts")? {
        if attempts > MAX_QUIZ_ATTEMPTS {
            return Err(bad(
                cmd,
                format!("`attempts` must be 0..={MAX_QUIZ_ATTEMPTS}; 0 is no limit"),
            ));
        }
        base.attempts = attempts;
    }
    if let Some(on) = opt(cmd, p, "review_hide_correct")? {
        base.review_hide_correct = on;
    }
    if let Some(on) = opt(cmd, p, "review_only_wrong")? {
        base.review_only_wrong = on;
    }
    Ok(base)
}

pub(super) fn course_set_quiz(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "course.set_quiz";
    let was_valid = s.is_playable();
    let map = obj(C, p)?;
    if map.get("passing_percent").is_some_and(Json::is_null) {
        s.course.quiz = None;
    } else {
        if map.get("passing_percent").is_none() && s.course.quiz.is_none() {
            return Err(bad(C, "missing `passing_percent`"));
        }
        if map.is_empty() {
            return Err(bad(C, "nothing to set"));
        }
        s.course.quiz = Some(merged_settings(C, p, s.course.quiz.unwrap_or_default())?);
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn course_set_question_defaults(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "course.set_question_defaults";
    let was_valid = s.is_playable();
    let map = obj(C, p)?;
    let mut defaults = s.course.question_defaults;
    // A null puts the built-in value back.
    if map.contains_key("points") {
        defaults.points = opt(C, p, "points")?;
    }
    if map.contains_key("penalty") {
        defaults.penalty = opt(C, p, "penalty")?;
    }
    if map.contains_key("attempts") {
        defaults.attempts = opt(C, p, "attempts")?;
    }
    if map.contains_key("shuffle") {
        defaults.shuffle = opt(C, p, "shuffle")?;
    }
    if defaults.points.is_some_and(|n| n > MAX_PASSING_POINTS) {
        return Err(bad(C, format!("`points` must be 0..={MAX_PASSING_POINTS}")));
    }
    if defaults.penalty.is_some_and(|n| n > MAX_QUESTION_PENALTY) {
        return Err(bad(
            C,
            format!("`penalty` must be 0..={MAX_QUESTION_PENALTY}"),
        ));
    }
    if defaults.attempts.is_some_and(|n| n > MAX_QUIZ_ATTEMPTS) {
        return Err(bad(
            C,
            format!("`attempts` must be 0..={MAX_QUIZ_ATTEMPTS}; 0 is no limit"),
        ));
    }
    s.course.question_defaults = defaults;
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// A quiz id no other quiz of the course has.
fn fresh_quiz_id(course: &Course) -> String {
    let mut n = 1usize;
    loop {
        let id = format!("quiz{n}");
        if course.quiz_set(&id).is_none() {
            return id;
        }
        n = n.saturating_add(1);
    }
}

fn title_param(cmd: &str, p: &Json) -> Result<Option<String>> {
    let Some(title) = opt::<String>(cmd, p, "title")? else {
        return Ok(None);
    };
    let title = text(cmd, title, "title")?;
    if title.trim().is_empty() {
        return Err(bad(cmd, "title is empty"));
    }
    Ok(Some(title))
}

/// Each listed slide once, all in a scene and with a question or a draw.
fn check_questions(cmd: &str, course: &Course, questions: &[String]) -> Result<()> {
    if questions.is_empty() {
        return Err(bad(cmd, "`questions` is empty"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for id in questions {
        if !seen.insert(id.as_str()) {
            return Err(bad(cmd, format!("question slide {id:?} is listed twice")));
        }
        let slide = course
            .slides()
            .find(|slide| slide.id == *id)
            .ok_or_else(|| EngineError::NotFound(format!("slide {id:?} is not in a scene")))?;
        if slide.question.is_none() && slide.draw.is_none() {
            return Err(EngineError::Invalid(format!(
                "slide {id:?} has no question"
            )));
        }
    }
    Ok(())
}

fn check_results_slide(course: &Course, id: &str, quiz: Option<&str>) -> Result<()> {
    if !course.slides().any(|slide| slide.id == id) {
        return Err(EngineError::NotFound(format!(
            "slide {id:?} is not in a scene"
        )));
    }
    if course
        .quiz_set_of_results_slide(id)
        .is_some_and(|other| Some(other.id.as_str()) != quiz)
    {
        return Err(EngineError::Invalid(format!(
            "slide {id:?} is already the results slide of another quiz"
        )));
    }
    Ok(())
}

/// Add a quiz that scores `questions` on the results slide `slide`; returns its id.
pub(super) fn add_quiz(
    s: &mut Session,
    cmd: &str,
    p: &Json,
    slide: String,
    questions: Vec<String>,
) -> Result<String> {
    if s.course.quizzes.len() >= MAX_QUIZ_SETS {
        return Err(EngineError::Invalid(format!(
            "a course may have at most {MAX_QUIZ_SETS} quizzes"
        )));
    }
    check_results_slide(&s.course, &slide, None)?;
    check_questions(cmd, &s.course, &questions)?;
    let title = title_param(cmd, p)?
        .unwrap_or_else(|| format!("Quiz {}", s.course.quizzes.len().saturating_add(1)));
    let settings = merged_settings(cmd, p, s.course.quiz.unwrap_or_default())?;
    let id = fresh_quiz_id(&s.course);
    s.course.quizzes.push(QuizSet {
        id: id.clone(),
        title,
        slide,
        questions,
        settings,
    });
    Ok(id)
}

pub(super) fn quiz_insert(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "quiz.insert";
    let was_valid = s.is_playable();
    let slide: String = req(C, p, "slide")?;
    let questions: Vec<String> = req(C, p, "questions")?;
    let id = add_quiz(s, C, p, slide, questions)?;
    keep_valid(s, was_valid)?;
    Ok(json!({ "id": id }))
}

pub(super) fn quiz_update(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "quiz.update";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "quiz")?;
    let mut quiz = s
        .course
        .quiz_set(&id)
        .cloned()
        .ok_or_else(|| EngineError::NotFound(format!("quiz {id:?} does not exist")))?;
    if let Some(title) = title_param(C, p)? {
        quiz.title = title;
    }
    if let Some(slide) = opt::<String>(C, p, "slide")? {
        check_results_slide(&s.course, &slide, Some(&id))?;
        quiz.slide = slide;
    }
    if let Some(questions) = opt::<Vec<String>>(C, p, "questions")? {
        check_questions(C, &s.course, &questions)?;
        quiz.questions = questions;
    }
    quiz.settings = merged_settings(C, p, quiz.settings)?;
    if let Some(slot) = s.course.quizzes.iter_mut().find(|q| q.id == id) {
        *slot = quiz;
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn quiz_delete(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "quiz.delete";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "quiz")?;
    let before = s.course.quizzes.len();
    s.course.quizzes.retain(|quiz| quiz.id != id);
    if s.course.quizzes.len() == before {
        return Err(EngineError::NotFound(format!("quiz {id:?} does not exist")));
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}
