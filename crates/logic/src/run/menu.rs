//! The author's own player menu as the learner sees it: its rows, which slides they
//! open, and its links. See `docs/spec/triggers.md`, "Menu tree".

use std::collections::{HashMap, HashSet};

use coursecraft_course::{MenuEntry, MenuNumbers, NavMode, Slide, is_valid_link_url};

use super::warn;
use crate::{Effect, Player};

/// Most rows a menu shows, with every question its draw slides stand for.
const MAX_MENU_ROWS: usize = 10_000;

/// What a [`MenuRow`] opens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuTarget<'c> {
    /// Nothing: a section heading.
    Heading,
    Slide(&'c Slide),
    /// A web or mail address.
    Link(&'c str),
}

/// One row of the author's own menu.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuRow<'c> {
    /// Names the row; unique in the menu.
    pub key: String,
    /// The entry it comes from.
    pub entry: &'c MenuEntry,
    /// The title as written; variables in it are not filled in.
    pub title: &'c str,
    pub level: u8,
    /// Its outline number, in a numbered menu.
    pub number: Option<String>,
    pub target: MenuTarget<'c>,
    /// The slide it opens is on screen.
    pub current: bool,
    /// Whether the learner can open it now. False for a heading.
    pub open: bool,
}

impl<'c> Player<'c> {
    /// The rows of the author's own menu, top to bottom: hidden entries, slides hidden
    /// from navigation and slides that are not in play left out, a draw slide's entry once for each question drawn.
    /// `None` when the menu lists the scenes and slides.
    #[must_use]
    pub fn menu_rows(&self) -> Option<Vec<MenuRow<'c>>> {
        let menu = self.course.menu_tree()?;
        let in_play = self.menu_slides_by_name();
        let current = self.current_slide().map(|slide| slide.id.as_str());
        let mut numbers = MenuNumbers::default();
        // The level of an entry without a number: those under it have none either.
        let mut unnumbered: Option<u8> = None;
        let mut rows = Vec::new();
        for entry in menu.visible() {
            if unnumbered.is_some_and(|level| entry.level <= level) {
                unnumbered = None;
            }
            let Some(name) = &entry.slide else {
                rows.push(MenuRow {
                    key: entry.id.clone(),
                    entry,
                    title: &entry.title,
                    level: entry.level,
                    number: (menu.numbered && unnumbered.is_none())
                        .then(|| numbers.next(entry.level)),
                    target: entry
                        .url
                        .as_deref()
                        .map_or(MenuTarget::Heading, MenuTarget::Link),
                    current: false,
                    open: entry.url.is_some(),
                });
                continue;
            };
            let mode = entry.access_in(&self.course.player);
            let under_unnumbered = unnumbered.is_some();
            // An entry whose slide is not shown leaves the numbers of those under it alone.
            let mut counted = !in_play.contains_key(name.as_str());
            for index in in_play.get(name.as_str()).into_iter().flatten().copied() {
                let Some(slide) = self.slides.get(index).copied() else {
                    continue;
                };
                counted = self.is_counted(index);
                let drawn = slide.id != *name;
                // Questions drawn by one entry go by their own titles.
                let own = !drawn && !entry.title.trim().is_empty();
                rows.push(MenuRow {
                    key: if drawn {
                        format!("{}/{}", entry.id, slide.id)
                    } else {
                        entry.id.clone()
                    },
                    entry,
                    title: if own { &entry.title } else { &slide.title },
                    level: entry.level,
                    number: (menu.numbered && counted && !under_unnumbered)
                        .then(|| numbers.next(entry.level)),
                    target: MenuTarget::Slide(slide),
                    current: current == Some(slide.id.as_str()),
                    open: self.menu_mode_opens(mode, &slide.id),
                });
            }
            if !counted && !under_unnumbered {
                unnumbered = Some(entry.level);
            }
            if rows.len() >= MAX_MENU_ROWS {
                rows.truncate(MAX_MENU_ROWS);
                break;
            }
        }
        Some(rows)
    }

    /// The slides in play that a menu may show, by the id a menu entry gives: their own,
    /// or that of the draw slide that drew them.
    fn menu_slides_by_name(&self) -> HashMap<&str, Vec<usize>> {
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        let hidden = self.course.slides_hidden_from_navigation();
        for (index, slide) in self.slides.iter().enumerate() {
            let name = self.drawn.get(&slide.id).unwrap_or(&slide.id);
            if hidden.contains(slide.id.as_str()) || hidden.contains(name.as_str()) {
                continue;
            }
            by_name.entry(name.as_str()).or_default().push(index);
        }
        by_name
    }

    /// For each slide in play, whether the menu lists it.
    pub(crate) fn slides_in_menu(&self) -> Vec<bool> {
        let Some(menu) = self.course.menu_tree() else {
            return self
                .slides
                .iter()
                .map(|slide| !self.course.hidden_from_menu(slide))
                .collect();
        };
        let listed: HashSet<&str> = menu
            .visible()
            .filter_map(|entry| entry.slide.as_deref())
            .collect();
        let hidden = self.course.slides_hidden_from_navigation();
        self.slides
            .iter()
            .map(|slide| {
                let name = self.drawn.get(&slide.id).unwrap_or(&slide.id);
                listed.contains(name.as_str())
                    && !hidden.contains(slide.id.as_str())
                    && !hidden.contains(name.as_str())
            })
            .collect()
    }

    /// The access modes that say who opens `slide` from the menu: those of the shown
    /// entries that name it, or the course's when none does.
    pub(crate) fn menu_modes_of(&self, slide: &str) -> Vec<NavMode> {
        let course = self.course.player.navigation;
        let Some(menu) = self.course.menu_tree() else {
            return vec![course];
        };
        let name = self.drawn.get(slide).map_or(slide, String::as_str);
        let hidden = self.course.slides_hidden_from_navigation();
        if hidden.contains(slide) || hidden.contains(name) {
            return vec![course];
        }
        let modes: Vec<NavMode> = menu
            .visible()
            .filter(|entry| entry.slide.as_deref() == Some(name))
            .map(|entry| entry.access_in(&self.course.player))
            .collect();
        if modes.is_empty() {
            vec![course]
        } else {
            modes
        }
    }

    /// Whether a menu entry with this access opens `slide` now. Everything opens in an
    /// answer review.
    pub(crate) fn menu_mode_opens(&self, mode: NavMode, slide: &str) -> bool {
        if self.st.reviewing_from.is_some() {
            return true;
        }
        match mode {
            NavMode::Free => true,
            NavMode::Restricted => {
                self.current_slide().is_some_and(|cur| cur.id == slide)
                    || self.st.visited.contains(slide)
            }
            NavMode::Locked => false,
        }
    }

    /// Open the address of a menu entry, where the menu can be used and shows it.
    pub(crate) fn open_menu_link(&mut self, id: &str, out: &mut Vec<Effect>) {
        if self.dialog_layer_open() || !self.effective_player().menu_available() {
            warn(out, "the slide menu cannot be used now");
            return;
        }
        let url = self
            .course
            .menu_tree()
            .and_then(|menu| menu.visible().find(|entry| entry.id == id))
            .and_then(|entry| entry.url.as_deref());
        match url {
            Some(url) if is_valid_link_url(url) => {
                out.push(Effect::OpenUrl {
                    url: url.to_owned(),
                    window: None,
                });
            }
            _ => warn(out, format!("menu entry {id:?} has no link to open")),
        }
    }
}
