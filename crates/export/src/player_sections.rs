//! What a review document says about the player as a whole, once, under its first page: the
//! author's own menu and what the author's own player buttons do.

use std::collections::HashMap;

use coursecraft_course::{Course, MenuNumbers, custom_button_sentences};

use crate::pages::ReviewOptions;
use crate::review_sections::{LEFT_OUT, ReviewSection};

/// Most lines of one block.
const MAX_LINES: usize = 1_000;

/// The blocks `options` asks for: the menu with the texts, the buttons with the triggers.
pub(crate) fn player_sections(course: &Course, options: &ReviewOptions) -> Vec<ReviewSection> {
    let mut out = Vec::new();
    if options.include_text {
        out.extend(section("Player menu", menu_lines(course)));
    }
    if options.include_triggers {
        out.extend(section("Player buttons", button_lines(course)));
    }
    out
}

fn section(title: &str, mut lines: Vec<String>) -> Option<ReviewSection> {
    if lines.is_empty() {
        return None;
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        lines.push(LEFT_OUT.to_owned());
    }
    Some(ReviewSection {
        title: title.to_owned(),
        lines,
    })
}

/// The rows of the author's own menu as the player shows them, a dash for each level.
fn menu_lines(course: &Course) -> Vec<String> {
    let Some(menu) = course.menu_tree() else {
        return Vec::new();
    };
    let slides: HashMap<&str, (&str, bool)> = course
        .slides()
        .filter(|slide| !slide.hide_from_menu)
        .map(|slide| {
            let counted = !slide.player.as_ref().is_some_and(|own| own.uncounted);
            (slide.id.as_str(), (slide.title.as_str(), counted))
        })
        .collect();
    let mut numbers = MenuNumbers::default();
    // The level of an entry without a number: those under it have none either.
    let mut unnumbered: Option<u8> = None;
    let mut lines = Vec::new();
    for entry in menu.visible() {
        if unnumbered.is_some_and(|level| entry.level <= level) {
            unnumbered = None;
        }
        let (title, counted) = match entry.slide.as_deref() {
            None => ("", true),
            Some(slide) => match slides.get(slide) {
                Some(shown) => *shown,
                None => continue,
            },
        };
        let own = entry.title.trim();
        let title = if own.is_empty() { title } else { own };
        let number = if menu.numbered && counted && unnumbered.is_none() {
            format!("{} ", numbers.next(entry.level))
        } else {
            String::new()
        };
        if !counted && unnumbered.is_none() {
            unnumbered = Some(entry.level);
        }
        let link = entry
            .url
            .as_deref()
            .map_or_else(String::new, |url| format!(" ({url})"));
        let indent = "– ".repeat(usize::from(entry.level));
        lines.push(format!("{indent}{number}{title}{link}"));
    }
    lines
}

fn button_lines(course: &Course) -> Vec<String> {
    course
        .player
        .buttons
        .iter()
        .flat_map(|button| {
            custom_button_sentences(course, button)
                .into_iter()
                .map(|sentence| format!("{}: {sentence}", button.label))
        })
        .collect()
}
