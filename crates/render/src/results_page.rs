//! The page a browser prints for a quiz's result: plain HTML that needs no fonts, scripts
//! or files of the course.

use std::fmt::Write as _;

use coursecraft_course::{fill, normalize_language_tag, same_language_tag};
use coursecraft_logic::{Player, ReportedQuestion};

const STYLE: &str = "body{font:11pt/1.45 system-ui,sans-serif;color:#000;background:#fff;\
margin:2em auto;max-width:44em;padding:0 1em}h1{font-size:18pt;margin:0 0 .3em}\
p{margin:.2em 0}ol{padding-inline-start:2em}li{margin:0 0 1em;break-inside:avoid}\
.q{font-weight:600}@page{margin:18mm}@media print{body{margin:0;max-width:none;padding:0}}";

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn line(html: &mut String, text: &str) {
    line_in(html, text, "");
}

/// A line whose words are in the language `lang` names, as [`lang_attribute`] gives it.
fn line_in(html: &mut String, text: &str, lang: &str) {
    if !text.trim().is_empty() {
        let _ = write!(html, "<p{lang}>{}</p>", escape(text));
    }
}

/// ` lang="…"` for the words of the slides when the page, which is the player's, is in
/// another language, else nothing.
fn lang_attribute(player: &Player<'_>) -> String {
    let course = player.course();
    match course.slides_language().and_then(normalize_language_tag) {
        Some(tag) if course.shown.is_some() && !same_language_tag(&tag, course.main_language()) => {
            format!(" lang=\"{}\"", escape(&tag))
        }
        _ => String::new(),
    }
}

/// The learner's name as the course knows it, empty when it does not.
fn learner_name(player: &Player<'_>) -> String {
    player.display_text("%Learner.Name%")
}

fn question(html: &mut String, player: &Player<'_>, question: &ReportedQuestion, lang: &str) {
    let words = |key: &str| player.course().chrome_string(key);
    let _ = write!(
        html,
        "<li><p class=\"q\"{}>{}</p>",
        if question.prompt_is_title { "" } else { lang },
        escape(&question.prompt)
    );
    let verdict = match (question.answered, question.correct) {
        (false, _) => words("notAnswered").to_owned(),
        (true, None) => String::new(),
        (true, Some(right)) => format!(
            "{} \u{2013} {}",
            words(if right {
                "reviewCorrect"
            } else {
                "reviewIncorrect"
            }),
            fill(
                words("reviewPoints"),
                &[
                    ("points", &question.points.to_string()),
                    ("max", &question.max.to_string()),
                ],
            )
        ),
    };
    line(html, &verdict);
    for (key, answer) in [
        ("yourAnswer", &question.answer),
        ("correctAnswer", &question.right_answer),
    ] {
        if let Some(answer) = answer {
            if lang.is_empty() {
                line(html, &fill(words(key), &[("answer", answer)]));
                continue;
            }
            // The answer is the slide's, in a sentence of the player's.
            let answer = format!("<span{lang}>{}</span>", escape(answer));
            let _ = write!(
                html,
                "<p>{}</p>",
                fill(&escape(words(key)), &[("answer", &answer)])
            );
        }
    }
    html.push_str("</li>");
}

/// The page for the result of `quiz` (`None` for the course-wide quiz). `date` is the day
/// as the browser writes it in the language of the slides. The page opens the print dialog once it is loaded.
#[must_use]
pub fn results_page(player: &Player<'_>, quiz: Option<&str>, date: &str) -> String {
    let report = player.results_report(quiz);
    let course = player.course();
    let language = course.language.as_deref().unwrap_or("en");
    let dir = if crate::chrome::player_is_rtl(player) {
        "rtl"
    } else {
        "ltr"
    };
    let title = escape(&report.title);
    let lang = lang_attribute(player);
    // The title of a quiz is the slides', that of the course the player's.
    let own_title = quiz.is_some_and(|id| course.quizzes.iter().any(|quiz| quiz.id == id));
    let title_lang = if own_title { lang.as_str() } else { "" };
    let mut html = format!(
        "<!doctype html><html lang=\"{}\" dir=\"{dir}\"><head><meta charset=\"utf-8\">\
         <title>{title}</title><style>{STYLE}</style></head>\
         <body onload=\"window.print()\"><h1{title_lang}>{title}</h1>",
        escape(language)
    );
    if report.title != course.title {
        line(&mut html, &course.title);
    }
    line(&mut html, &learner_name(player));
    line_in(&mut html, date, &lang);
    line(
        &mut html,
        &fill(
            course.chrome_string("resultsScore"),
            &[
                ("percent", &report.percent.to_string()),
                ("points", &report.points.to_string()),
                ("max", &report.max.to_string()),
            ],
        ),
    );
    if let Some(passed) = report.passed {
        let key = if passed {
            "resultsPassed"
        } else {
            "resultsFailed"
        };
        line(&mut html, course.chrome_string(key));
    }
    html.push_str("<ol>");
    for reported in &report.questions {
        question(&mut html, player, reported, &lang);
    }
    html.push_str("</ol></body></html>");
    html
}
