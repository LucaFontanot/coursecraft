//! The author's own player menu: an outline of slides, headings and links. See
//! `docs/spec/course-model.md`, "Menu tree".

use coursecraft_course::{
    Course, MAX_MENU_ENTRIES, MAX_MENU_LEVEL, MenuEntry, NavMode, PlayerMenu,
};
use serde_json::{Value as Json, json};

use super::{bad, fresh_id, keep_valid, obj, opt, req, text};
use crate::{EngineError, Result, Session};

fn menu_mut(s: &mut Session) -> Result<&mut PlayerMenu> {
    s.course.menu.as_mut().ok_or_else(|| {
        EngineError::NotFound("the course has no menu of its own: run menu.create first".to_owned())
    })
}

fn entry_index(menu: &PlayerMenu, id: &str) -> Result<usize> {
    menu.entries
        .iter()
        .position(|entry| entry.id == id)
        .ok_or_else(|| EngineError::NotFound(format!("menu entry {id:?} does not exist")))
}

/// A parameter that `null` clears: `None` when it is not there.
fn clearable<T: serde::de::DeserializeOwned>(
    cmd: &str,
    p: &Json,
    key: &str,
) -> Result<Option<Option<T>>> {
    if obj(cmd, p)?.contains_key(key) {
        Ok(Some(opt(cmd, p, key)?))
    } else {
        Ok(None)
    }
}

pub(super) fn menu_create(s: &mut Session, _p: &Json) -> Result<Json> {
    let was_valid = s.is_playable();
    if s.course.menu_tree().is_some() {
        return Err(EngineError::Invalid(
            "the course already has a menu of its own".to_owned(),
        ));
    }
    let menu = s.course.menu_from_scenes();
    let entries = menu.entries.len();
    // The headings are the scenes that have a title, in order: they keep its translations.
    let scenes = s
        .course
        .scenes
        .iter()
        .filter(|scene| !scene.title.trim().is_empty());
    let same: Vec<(String, String)> = scenes
        .zip(menu.entries.iter().filter(|entry| entry.is_heading()))
        .map(|(scene, entry)| {
            (
                format!("scene/{}/title", scene.id),
                format!("menu/{}/title", entry.id),
            )
        })
        .collect();
    s.course.menu = Some(menu);
    coursecraft_format::languages::copy_translations(&mut s.course, &same);
    keep_valid(s, was_valid)?;
    Ok(json!({ "entries": entries }))
}

pub(super) fn menu_remove(s: &mut Session, _p: &Json) -> Result<Json> {
    let was_valid = s.is_playable();
    menu_mut(s)?;
    s.course.menu = None;
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn menu_set(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "menu.set";
    let was_valid = s.is_playable();
    let numbered: Option<bool> = opt(C, p, "numbered")?;
    let search: Option<bool> = opt(C, p, "search")?;
    if numbered.is_none() && search.is_none() {
        return Err(bad(C, "nothing to set"));
    }
    let menu = menu_mut(s)?;
    menu.numbered = numbered.unwrap_or(menu.numbered);
    menu.search = search.unwrap_or(menu.search);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// Where the entry of a slide the menu lacks goes: after what is under the entry of the
/// closest slide before it in its scene, at that entry's level; else at the end.
fn place_for_missing(course: &Course, menu: &PlayerMenu, slide: &str) -> (usize, u8) {
    let scene = course
        .scenes
        .iter()
        .find(|scene| scene.slides.iter().any(|other| other.id == slide));
    scene
        .into_iter()
        .flat_map(|scene| scene.slides.iter().take_while(|other| other.id != slide))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .find_map(|before| {
            let at = menu
                .entries
                .iter()
                .position(|entry| entry.slide.as_deref() == Some(before.id.as_str()))?;
            Some((menu.end_of(at), menu.entries.get(at)?.level))
        })
        .unwrap_or((menu.entries.len(), 0))
}

pub(super) fn menu_add_missing(s: &mut Session, _p: &Json) -> Result<Json> {
    let was_valid = s.is_playable();
    menu_mut(s)?;
    let missing = s.course.slides_missing_from_menu();
    if missing.is_empty() {
        s.skip_undo = true;
        return Ok(json!({ "added": 0 }));
    }
    let Some(mut menu) = s.course.menu.take() else {
        return Ok(json!({ "added": 0 }));
    };
    let mut added = 0_usize;
    for slide in missing {
        if menu.entries.len() >= MAX_MENU_ENTRIES {
            break;
        }
        let (at, level) = place_for_missing(&s.course, &menu, &slide);
        let id = fresh_id("menu", menu.entries.iter().map(|entry| entry.id.as_str()));
        let entry = MenuEntry {
            id,
            slide: Some(slide),
            level,
            ..MenuEntry::default()
        };
        menu.entries.insert(at.min(menu.entries.len()), entry);
        added = added.saturating_add(1);
    }
    s.course.menu = Some(menu);
    keep_valid(s, was_valid)?;
    Ok(json!({ "added": added }))
}

pub(super) fn menu_entry_add(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "menu.entry_add";
    let was_valid = s.is_playable();
    let title: Option<String> = opt(C, p, "title")?;
    let mut entry = MenuEntry {
        id: String::new(),
        title: text(C, title.unwrap_or_default(), "title")?,
        slide: opt(C, p, "slide")?,
        url: opt(C, p, "url")?,
        access: opt(C, p, "access")?,
        hidden: opt(C, p, "hidden")?.unwrap_or(false),
        level: opt(C, p, "level")?.unwrap_or(0),
    };
    let at: Option<usize> = opt(C, p, "at")?;
    let menu = menu_mut(s)?;
    if menu.entries.len() >= MAX_MENU_ENTRIES {
        return Err(EngineError::Invalid(format!(
            "a menu may have at most {MAX_MENU_ENTRIES} entries"
        )));
    }
    let at = at.unwrap_or(menu.entries.len());
    if at > menu.entries.len() {
        return Err(bad(C, "`at` is past the end of the list"));
    }
    let id = fresh_id("menu", menu.entries.iter().map(|entry| entry.id.as_str()));
    entry.id.clone_from(&id);
    menu.entries.insert(at, entry);
    menu.close_gaps();
    keep_valid(s, was_valid)?;
    Ok(json!({ "id": id }))
}

pub(super) fn menu_entry_update(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "menu.entry_update";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let title: Option<String> = opt(C, p, "title")?;
    let slide: Option<Option<String>> = clearable(C, p, "slide")?;
    let url: Option<Option<String>> = clearable(C, p, "url")?;
    let access: Option<Option<NavMode>> = clearable(C, p, "access")?;
    let hidden: Option<bool> = opt(C, p, "hidden")?;
    let menu = menu_mut(s)?;
    let index = entry_index(menu, &id)?;
    if let Some(entry) = menu.entries.get_mut(index) {
        if let Some(title) = title {
            entry.title = text(C, title, "title")?;
        }
        if let Some(slide) = slide {
            entry.slide = slide;
        }
        if let Some(url) = url {
            entry.url = url;
        }
        if let Some(access) = access {
            entry.access = access;
        }
        if entry.slide.is_none() {
            entry.access = None;
        }
        entry.hidden = hidden.unwrap_or(entry.hidden);
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// Move an entry and what is under it. `to` is its place once it is taken out of the
/// list; there it is at most one level under the entry above it.
pub(super) fn menu_entry_move(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "menu.entry_move";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let to: usize = req(C, p, "to")?;
    let menu = menu_mut(s)?;
    let index = entry_index(menu, &id)?;
    let end = menu.end_of(index);
    let mut block: Vec<MenuEntry> = menu.entries.drain(index..end).collect();
    if to > menu.entries.len() {
        return Err(bad(C, "`to` is past the end of the list"));
    }
    let most = to
        .checked_sub(1)
        .and_then(|above| menu.entries.get(above))
        .map_or(0, |above| above.level.saturating_add(1).min(MAX_MENU_LEVEL));
    let up = block
        .first()
        .map_or(0, |entry| entry.level.saturating_sub(most));
    for entry in &mut block {
        entry.level = entry.level.saturating_sub(up);
    }
    menu.entries.splice(to..to, block);
    menu.close_gaps();
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn menu_entry_indent(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "menu.entry_indent";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let by: i8 = req(C, p, "by")?;
    if by != 1 && by != -1 {
        return Err(bad(C, "`by` must be 1 or -1"));
    }
    let menu = menu_mut(s)?;
    let index = entry_index(menu, &id)?;
    let end = menu.end_of(index);
    let level = menu.entries.get(index).map_or(0, |entry| entry.level);
    if by < 0 && level == 0 {
        return Err(EngineError::Invalid(
            "the menu entry is already at the first level".to_owned(),
        ));
    }
    if by > 0 {
        let above = index
            .checked_sub(1)
            .and_then(|above| menu.entries.get(above));
        if above.is_none_or(|above| above.level < level) {
            return Err(EngineError::Invalid(
                "a menu entry may be at most one level under the entry above it".to_owned(),
            ));
        }
        let deepest = menu.entries.iter().take(end).skip(index);
        if deepest.map(|entry| entry.level).max() >= Some(MAX_MENU_LEVEL) {
            return Err(EngineError::Invalid(format!(
                "a menu has at most {} levels",
                MAX_MENU_LEVEL.saturating_add(1)
            )));
        }
    }
    for entry in menu.entries.iter_mut().take(end).skip(index) {
        entry.level = entry.level.saturating_add_signed(by);
    }
    menu.close_gaps();
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// Take out one entry; what is under it moves up a level. The menu goes with its last
/// entry.
pub(super) fn menu_entry_remove(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "menu.entry_remove";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let menu = menu_mut(s)?;
    entry_index(menu, &id)?;
    menu.remove_entries(|entry| entry.id == id);
    menu.close_gaps();
    if menu.entries.is_empty() {
        s.course.menu = None;
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}
