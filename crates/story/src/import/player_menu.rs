//! The player's menu (`story.xml › toc`): a menu of the author's own when the project's
//! says something else than the list of scenes and slides, or numbers its entries.

use std::collections::HashMap;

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
    let tree = toc.map(|toc| read(toc, slides, scenes)).unwrap_or_default();
    let own = if tree.too_long {
        report.note(None, NoteKind::Setting, TOO_LONG);
        Vec::new()
    } else {
        shown(course, tree.entries)
    };
    let differs = !own.is_empty() && own != listed;
    if !tree.too_long && (differs || own.is_empty()) {
        note_losses(report, tree.unknown, tree.flattened);
    }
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
    let mut entries = if differs { own } else { listed };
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
        if differs {
            "The player's menu came in as a menu of your own (Player › Menu): slides you add do not join it by themselves"
        } else {
            "The player numbers its menu, so the list of scenes and slides came in as a menu of your own (Player › Menu): slides you add do not join it by themselves"
        },
    );
}

const TOO_LONG: &str =
    "The project's menu has too many entries to come in: the menu here lists the scenes and slides";

/// Say what of the project's menu has no place here.
fn note_losses(report: &mut ImportReport, unknown: usize, flattened: bool) {
    if unknown > 0 {
        report.note(
            None,
            NoteKind::Setting,
            format!(
                "Entries left out of the player's menu, because their scene or slide did not come in: {unknown}"
            ),
        );
    }
    if flattened {
        report.note(
            None,
            NoteKind::Setting,
            format!(
                "The player's menu goes deeper than {} levels: what is below came in at the last one",
                usize::from(MAX_MENU_LEVEL).saturating_add(1)
            ),
        );
    }
}

/// The project's menu, and what of it has no place here.
#[derive(Default)]
struct Tree {
    entries: Vec<MenuEntry>,
    /// Entries that name nothing that was imported.
    unknown: usize,
    /// Some entries were deeper than a menu may go.
    flattened: bool,
    /// Reading stopped at the limit of entries.
    too_long: bool,
}

/// The tree under `toc › entryLst`, top to bottom, without ids.
fn read(toc: &Item, slides: &HashMap<String, String>, scenes: &HashMap<String, String>) -> Tree {
    let mut tree = Tree::default();
    let mut todo: Vec<(&Item, u8)> = Vec::new();
    push_under(&mut todo, toc, 0);
    while let Some((el, level)) = todo.pop() {
        let Some(entry) = entry(el, slides, scenes) else {
            tree.unknown = tree.unknown.saturating_add(1);
            push_under(&mut todo, el, level);
            continue;
        };
        tree.flattened |= level > MAX_MENU_LEVEL;
        tree.entries.push(MenuEntry {
            level: level.min(MAX_MENU_LEVEL),
            ..entry
        });
        if tree.entries.len() > MAX_MENU_ENTRIES {
            tree.too_long = true;
            break;
        }
        push_under(&mut todo, el, level.saturating_add(1));
    }
    tree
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
