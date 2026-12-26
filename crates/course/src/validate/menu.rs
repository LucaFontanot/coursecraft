//! The author's own player menu.

use std::collections::BTreeSet;

use super::{Ctx, valid_name};
use crate::{Course, MAX_MENU_ENTRIES, MAX_MENU_LEVEL, MAX_MENU_TITLE_BYTES, MenuEntry};

/// The menu tree: ids, levels, titles and what each entry opens.
pub(super) fn check_menu(course: &Course, cx: &mut Ctx<'_>) {
    let Some(menu) = &course.menu else {
        return;
    };
    let slides: BTreeSet<&str> = course.slides().map(|slide| slide.id.as_str()).collect();
    let mut ids = BTreeSet::new();
    let mut deepest = 0;
    cx.with_field("menu", |cx| {
        if menu.entries.len() > MAX_MENU_ENTRIES {
            cx.err(format!(
                "a menu may have at most {MAX_MENU_ENTRIES} entries"
            ));
            return;
        }
        for (i, entry) in menu.entries.iter().enumerate() {
            cx.with_field_index("entries", i, |cx| {
                if !valid_name(&entry.id) || !ids.insert(entry.id.as_str()) {
                    cx.err(format!(
                        "menu entry id {:?} is invalid or duplicated",
                        entry.id
                    ));
                }
                if entry.level > deepest {
                    cx.err_at(
                        "level",
                        format!(
                            "a menu entry may be at most one level under the entry above it, and at most level {MAX_MENU_LEVEL}"
                        ),
                    );
                }
                check_entry(cx, entry, &slides);
            });
            if cx.should_stop() {
                return;
            }
            deepest = entry.level.saturating_add(1).min(MAX_MENU_LEVEL);
        }
        let hidden = course.slides_hidden_from_navigation();
        let shows = |entry: &MenuEntry| {
            entry
                .slide
                .as_deref()
                .is_none_or(|slide| !hidden.contains(slide))
        };
        if !menu.visible().any(shows) {
            cx.warn("every entry of the menu is hidden: the player's menu is empty");
        }
        let missing = course.slides_missing_from_menu().len();
        if missing > 0 {
            cx.warn(format!(
                "the course has its own menu, and {missing} of its slides are not in it: add them, or hide them from navigation"
            ));
        }
    });
}

fn check_entry(cx: &mut Ctx<'_>, entry: &MenuEntry, slides: &BTreeSet<&str>) {
    if entry.title.len() > MAX_MENU_TITLE_BYTES {
        cx.err_at(
            "title",
            format!("a menu title may have at most {MAX_MENU_TITLE_BYTES} bytes"),
        );
    }
    if entry.slide.is_none() && entry.title.trim().is_empty() {
        cx.err_at("title", "a heading or a link in the menu needs a title");
    }
    if entry.slide.is_some() && entry.url.is_some() {
        cx.err("a menu entry opens a slide or a link, not both");
    }
    if let Some(slide) = &entry.slide
        && !slides.contains(slide.as_str())
    {
        cx.err_at(
            "slide",
            format!("menu entry names slide {slide:?}, which is not in a scene"),
        );
    }
    if let Some(url) = &entry.url
        && !crate::is_valid_link_url(url)
    {
        cx.err_at("url", "a menu link must be http, https or mailto");
    }
    if entry.access.is_some() && entry.slide.is_none() {
        cx.err_at("access", "only an entry that opens a slide has an access");
    }
}
