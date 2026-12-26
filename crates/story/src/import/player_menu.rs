//! The player's menu (`story.xml › toc`): a menu of the author's own when the project's
//! says something else than the list of scenes and slides, or numbers its entries.

use std::collections::{HashMap, HashSet};

use coursecraft_course::{Course, MAX_MENU_ENTRIES, MAX_MENU_LEVEL, MenuEntry, PlayerMenu};

use super::player;
use super::values::guid;
use crate::model::Item;
use crate::{ImportReport, NoteKind};

/// Longest title taken from the project, in characters.
const MAX_TITLE_CHARS: usize = 200;

/// Give the course the project's menu when the list of scenes and slides cannot show it.
/// `slides` and `scenes` lead from GUIDs to slide ids and scene titles.
pub(super) fn apply(
    course: &mut Course,
    report: &mut ImportReport,
    (toc, props): (Option<&Item>, Option<&Item>),
    slides: &HashMap<String, String>,
    scenes: &HashMap<String, String>,
) {
    let options = props.and_then(|p| p.child("control_options"));
    let on = |name: &str| options.and_then(|o| player::option(o, name)) == Some(true);
    let (numbered, search) = (on("autonumber"), on("search"));

    let listed = shown(course, course.menu_from_scenes().entries);
    let own = toc
        .and_then(|toc| entries(toc, slides, scenes))
        .map(|entries| shown(course, entries))
        .filter(|entries| names_every_slide_of(entries, &listed));
    let differs = own.as_ref().is_some_and(|entries| *entries != listed);
    if !differs && !numbered {
        if search {
            report.note(
                None,
                NoteKind::Setting,
                "The project's menu has a search field. Here a menu of your own can have one: Player › Menu",
            );
        }
        return;
    }
    let mut entries = own.unwrap_or(listed);
    if entries.is_empty() {
        return;
    }
    for (entry, n) in entries.iter_mut().zip(1_usize..) {
        entry.id = format!("menu{n}");
    }
    course.menu = Some(PlayerMenu {
        numbered,
        search,
        entries,
    });
    report.note(
        None,
        NoteKind::Setting,
        "The player's menu came in as a menu of your own (Player › Menu): slides you add do not join it by themselves",
    );
}

/// The tree under `toc › entryLst`, top to bottom, without ids. `None` when it is too long.
fn entries(
    toc: &Item,
    slides: &HashMap<String, String>,
    scenes: &HashMap<String, String>,
) -> Option<Vec<MenuEntry>> {
    let mut out: Vec<MenuEntry> = Vec::new();
    let mut todo: Vec<(&Item, u8)> = Vec::new();
    push_under(&mut todo, toc, 0);
    while let Some((el, level)) = todo.pop() {
        let entry = entry(el, slides, scenes);
        let below = level
            .saturating_add(u8::from(entry.is_some()))
            .min(MAX_MENU_LEVEL);
        out.extend(entry.map(|entry| MenuEntry { level, ..entry }));
        if out.len() > MAX_MENU_ENTRIES {
            return None;
        }
        push_under(&mut todo, el, below);
    }
    Some(out)
}

/// Put the entries under `el` on the stack, the first one on top.
fn push_under<'a>(todo: &mut Vec<(&'a Item, u8)>, el: &'a Item, level: u8) {
    let from = todo.len();
    if let Some(list) = el.child("entryLst") {
        todo.extend(list.elements().map(|child| (child, level)));
    }
    if let Some(added) = todo.get_mut(from..) {
        added.reverse();
    }
}

/// One entry: a scene is a heading, a slide (or a slide that draws from a bank) opens it.
/// `None` when the scene or slide it names was not imported.
fn entry(
    el: &Item,
    slides: &HashMap<String, String>,
    scenes: &HashMap<String, String>,
) -> Option<MenuEntry> {
    let named = guid(el, "refG")?;
    match el.local() {
        "tocSceneEntry" => Some(MenuEntry {
            title: scenes.get(named)?.clone(),
            ..MenuEntry::default()
        }),
        "tocSlideEntry" | "tocSlideDrawEntry" => Some(MenuEntry {
            title: el
                .attr("name")
                .unwrap_or_default()
                .trim()
                .chars()
                .take(MAX_TITLE_CHARS)
                .collect(),
            slide: Some(slides.get(named)?.clone()),
            ..MenuEntry::default()
        }),
        _ => None,
    }
}

/// `entries` as the player shows them, so two menus can be compared: without ids, without
/// slides that are hidden or not in a scene, without titles that repeat the slide's, and
/// without headings that have nothing under them.
fn shown(course: &Course, entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    let titles: HashMap<&str, &str> = course
        .slides()
        .filter(|slide| !slide.hide_from_menu)
        .map(|slide| (slide.id.as_str(), slide.title.trim()))
        .collect();
    let mut menu = PlayerMenu {
        entries,
        ..PlayerMenu::default()
    };
    menu.remove_entries(|entry| {
        entry
            .slide
            .as_deref()
            .is_some_and(|slide| !titles.contains_key(slide))
    });
    // From the last entry up: a heading stays when the entry kept after it is under it.
    let mut kept: Vec<MenuEntry> = Vec::new();
    for mut entry in menu.entries.into_iter().rev() {
        if entry.is_heading() && kept.last().is_none_or(|next| next.level <= entry.level) {
            continue;
        }
        entry.id.clear();
        let own = entry.slide.as_deref().and_then(|slide| titles.get(slide));
        if own.is_some_and(|title| *title == entry.title) {
            entry.title.clear();
        }
        kept.push(entry);
    }
    kept.reverse();
    kept
}

/// Whether `entries` open every slide `listed` opens. A tree that forgets a slide is out of
/// step with the project: following it would take the slide out of the menu unasked.
fn names_every_slide_of(entries: &[MenuEntry], listed: &[MenuEntry]) -> bool {
    let named: HashSet<&str> = entries.iter().filter_map(|e| e.slide.as_deref()).collect();
    listed
        .iter()
        .filter_map(|e| e.slide.as_deref())
        .all(|slide| named.contains(slide))
}
