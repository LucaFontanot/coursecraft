//! The course's labels in the player files that show text before the course
//! loads: the launch page and the scripts that report a failed start.
//!
//! The browser draws these with its own fonts, so they are in the course's
//! language even where the player falls back to English
//! ([`PlayerSettings::english_labels`](coursecraft_course::PlayerSettings::english_labels)).

use coursecraft_course::{Course, chrome_string_default};

use crate::review::{html_escape, js_string};

/// The failure message as the player's scripts write it.
const FAILURE_LITERAL: &str =
    "\"Something went wrong while loading the course. Reload the page to try again.\"";

/// The course's text for `key`. `None` when it is the English default (the
/// player files already read well then) or blank.
fn label<'c>(course: &'c Course, key: &str) -> Option<&'c str> {
    let text = course
        .strings
        .get(key)
        .map(String::as_str)
        .or_else(|| course.chrome_default(key))?;
    (!text.trim().is_empty() && Some(text) != chrome_string_default(key)).then_some(text)
}

/// The launch page with the loading text and the Reload button in the course's
/// words. `None` when nothing changes.
pub(crate) fn in_page(html: &[u8], course: &Course) -> Option<Vec<u8>> {
    let mut page = std::str::from_utf8(html).ok()?.to_owned();
    let mut changed = false;
    for (id, key) in [
        ("coursecraft_loading_text", "loading"),
        ("coursecraft_loading_reload", "reloadPage"),
    ] {
        if let Some(text) = label(course, key)
            && let Some(next) = with_element_text(&page, id, text)
        {
            page = next;
            changed = true;
        }
    }
    changed.then(|| page.into_bytes())
}

/// `html` with the text of the element `id` replaced. `None` when there is no
/// such element, or it holds more than text.
fn with_element_text(html: &str, id: &str, text: &str) -> Option<String> {
    let at = [
        format!("id=\"{id}\""),
        format!("id='{id}'"),
        format!("id={id}"),
    ]
    .iter()
    .find_map(|attribute| html.find(attribute.as_str()))?;
    let start = at + html.get(at..)?.find('>')? + 1;
    let end = start + html.get(start..)?.find('<')?;
    if !html.get(end..)?.starts_with("</") {
        return None;
    }
    let (before, after) = (html.get(..start)?, html.get(end..)?);
    Some(format!("{before}{}{after}", html_escape(text)))
}

/// A player script file with its failure message in the course's words. `None`
/// when nothing changes.
pub(crate) fn in_script(js: &[u8], course: &Course) -> Option<Vec<u8>> {
    let js = std::str::from_utf8(js).ok()?;
    let out = in_script_text(js, course);
    (out != js).then(|| out.into_bytes())
}

/// As [`in_script`], for a script that is part of a page.
pub(crate) fn in_script_text(js: &str, course: &Course) -> String {
    match label(course, "playerError") {
        Some(text) => js.replace(FAILURE_LITERAL, &js_string(text)),
        None => js.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../../../apps/coursecraft-player/index.html");
    const GUARD: &str = include_str!("../../../apps/coursecraft-player/loading_guard.js");

    fn course(language: Option<&str>) -> Course {
        let mut course = crate::tests::minimal_course("Course");
        course.language = language.map(str::to_owned);
        course
    }

    #[test]
    fn the_launch_page_speaks_the_course_language() {
        let course = course(Some("it"));
        let page = String::from_utf8(in_page(PAGE.as_bytes(), &course).unwrap()).unwrap();
        for key in ["loading", "reloadPage"] {
            let text = html_escape(course.chrome_string(key));
            assert!(page.contains(&format!(">{text}</")), "{key}: {text}");
        }
        assert!(!page.contains("Loading course"));
        assert!(!page.contains(">Reload<"));
        // The text for a browser without JavaScript stays.
        assert!(page.contains("This course needs JavaScript."));

        let guard = String::from_utf8(in_script(GUARD.as_bytes(), &course).unwrap()).unwrap();
        assert!(!guard.contains(FAILURE_LITERAL));
        let message = js_string(course.chrome_string("playerError"));
        assert_eq!(guard.matches(&message).count(), 2);
        assert!(guard.contains("The course is taking too long to load."));
    }

    #[test]
    fn an_english_course_keeps_the_player_files() {
        for language in [None, Some("en-GB")] {
            let course = course(language);
            assert!(in_page(PAGE.as_bytes(), &course).is_none());
            assert!(in_script(GUARD.as_bytes(), &course).is_none());
        }
    }

    #[test]
    fn a_typed_label_cannot_break_out_of_the_page_or_the_script() {
        let mut course = course(None);
        let hostile = "\"</script><img src=x>\\\n'&";
        for key in ["loading", "reloadPage", "playerError"] {
            course.strings.insert(key.into(), hostile.into());
        }
        let page = String::from_utf8(in_page(PAGE.as_bytes(), &course).unwrap()).unwrap();
        assert!(!page.contains("<img"));
        assert_eq!(page.matches("&lt;img src=x&gt;").count(), 2);
        let guard = String::from_utf8(in_script(GUARD.as_bytes(), &course).unwrap()).unwrap();
        assert!(!guard.contains("</script>"));
        assert!(!guard.contains("<img"));
        assert!(guard.contains(r#"\"\u003c/script>\u003cimg src=x>\\\n'&""#));
    }

    #[test]
    fn a_label_published_in_english_is_still_local_here() {
        let mut course = course(Some("ja"));
        course.player.english_labels = vec!["reloadPage".into()];
        let page = String::from_utf8(in_page(PAGE.as_bytes(), &course).unwrap()).unwrap();
        let local = course.chrome_default("reloadPage").unwrap();
        assert!(page.contains(&format!(">{local}</button>")));
    }
}
