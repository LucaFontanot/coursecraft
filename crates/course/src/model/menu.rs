//! The author's own player menu: an outline of slides, section headings and links that
//! does not follow the scene order. See `docs/spec/course-model.md`, "Menu tree".

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::types::{Course, NavMode, PlayerSettings, is_false};

/// Most entries in a menu tree.
pub const MAX_MENU_ENTRIES: usize = 5_000;
/// Deepest level of a menu entry; the first level is 0.
pub const MAX_MENU_LEVEL: u8 = 5;
/// Longest title of a menu entry, in bytes.
pub const MAX_MENU_TITLE_BYTES: usize = 2_000;

fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// The menu the author made, in place of the list of scenes and slides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerMenu {
    /// Number the entries by their place in the outline: 1, 1.1, 1.2, 2.
    #[serde(default, skip_serializing_if = "is_false")]
    pub numbered: bool,
    /// Show a search field over the menu.
    #[serde(default, skip_serializing_if = "is_false")]
    pub search: bool,
    /// The entries, top to bottom. An entry belongs to the closest one above it with a
    /// lower level.
    #[serde(default)]
    pub entries: Vec<MenuEntry>,
}

/// One row of a [`PlayerMenu`]: a slide, a link when it has a `url`, or a section
/// heading when it has neither.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuEntry {
    pub id: String,
    /// The text shown. Empty on a slide's entry: the slide's own title.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The slide it opens. A draw slide stands for every question it draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<String>,
    /// The web or mail address it opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Whether the learner can open the slide from here; `None` follows the course's
    /// `player.navigation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<NavMode>,
    /// Left out of the player's menu, with the entries under it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub level: u8,
}

impl MenuEntry {
    /// Whether this is a section heading: it opens nothing.
    #[must_use]
    pub fn is_heading(&self) -> bool {
        self.slide.is_none() && self.url.is_none()
    }

    /// Who may open this entry's slide.
    #[must_use]
    pub fn access_in(&self, player: &PlayerSettings) -> NavMode {
        self.access.unwrap_or(player.navigation)
    }
}

impl PlayerMenu {
    /// The entries the player shows: neither hidden nor under a hidden one.
    pub fn visible(&self) -> impl Iterator<Item = &MenuEntry> {
        let mut hidden_from: Option<u8> = None;
        self.entries
            .iter()
            .take(MAX_MENU_ENTRIES)
            .filter(move |entry| {
                if hidden_from.is_some_and(|level| entry.level > level) {
                    return false;
                }
                hidden_from = entry.hidden.then_some(entry.level);
                !entry.hidden
            })
    }

    /// The index after the last entry under the one at `index`.
    #[must_use]
    pub fn end_of(&self, index: usize) -> usize {
        let Some(level) = self.entries.get(index).map(|entry| entry.level) else {
            return self.entries.len();
        };
        let first_under = index.saturating_add(1);
        self.entries
            .iter()
            .skip(first_under)
            .position(|entry| entry.level <= level)
            .map_or(self.entries.len(), |n| first_under.saturating_add(n))
    }

    /// Take out the entries `gone` picks. What was under one moves up a level.
    pub fn remove_entries(&mut self, gone: impl Fn(&MenuEntry) -> bool) {
        // The levels of the removed entries above the current one.
        let mut open: Vec<u8> = Vec::new();
        self.entries.retain_mut(|entry| {
            while open.last().is_some_and(|level| *level >= entry.level) {
                open.pop();
            }
            let up = u8::try_from(open.len()).unwrap_or(u8::MAX);
            if gone(entry) {
                open.push(entry.level);
                return false;
            }
            entry.level = entry.level.saturating_sub(up);
            true
        });
    }

    /// The ids of the headings that have slides under them, all of them `gone`, and no
    /// link.
    fn headings_emptied_by(&self, gone: &impl Fn(&str) -> bool) -> HashSet<String> {
        let mut emptied = HashSet::new();
        // From the last entry up: the level of each entry not yet under another, and
        // whether it or what is under it loses a slide and keeps something to open.
        let mut below: Vec<(u8, bool, bool)> = Vec::new();
        for entry in self.entries.iter().rev() {
            let (mut loses, mut keeps) = match &entry.slide {
                Some(slide) if gone(slide) => (true, false),
                Some(_) => (false, true),
                None => (false, entry.url.is_some()),
            };
            while let Some((level, lost, kept)) = below.pop() {
                if level <= entry.level {
                    below.push((level, lost, kept));
                    break;
                }
                loses |= lost;
                keeps |= kept;
            }
            if entry.is_heading() && loses && !keeps {
                emptied.insert(entry.id.clone());
            }
            below.push((entry.level, loses, keeps));
        }
        emptied
    }

    /// Lower each level that is more than one under the entry above it.
    pub fn close_gaps(&mut self) {
        let mut most = 0;
        for entry in &mut self.entries {
            entry.level = entry.level.min(most);
            most = entry.level.saturating_add(1).min(MAX_MENU_LEVEL);
        }
    }
}

impl Course {
    /// The menu the author made. `None` when there is none, or it has no entries: the
    /// player then lists the scenes and their slides.
    #[must_use]
    pub fn menu_tree(&self) -> Option<&PlayerMenu> {
        self.menu.as_ref().filter(|menu| !menu.entries.is_empty())
    }

    /// A menu that says what the list of scenes and slides says: each scene with a title
    /// is a heading over its slides. A slide hidden from navigation has an entry that
    /// shows once the slide is no longer hidden.
    #[must_use]
    pub fn menu_from_scenes(&self) -> PlayerMenu {
        let mut entries: Vec<MenuEntry> = Vec::new();
        for scene in &self.scenes {
            let headed = !scene.title.trim().is_empty();
            if headed {
                entries.push(MenuEntry {
                    title: scene.title.clone(),
                    ..MenuEntry::default()
                });
            }
            entries.extend(scene.slides.iter().map(|slide| MenuEntry {
                slide: Some(slide.id.clone()),
                level: u8::from(headed),
                ..MenuEntry::default()
            }));
        }
        entries.truncate(MAX_MENU_ENTRIES);
        for (entry, n) in entries.iter_mut().zip(1_usize..) {
            entry.id = format!("menu{n}");
        }
        PlayerMenu {
            entries,
            ..PlayerMenu::default()
        }
    }

    /// The scene and bank slides that say they are hidden from navigation. No menu shows
    /// them, whatever its entries say; hiding a draw slide hides what it draws.
    #[must_use]
    pub fn slides_hidden_from_navigation(&self) -> HashSet<&str> {
        self.slides()
            .chain(self.banks.iter().flat_map(|bank| &bank.slides))
            .filter(|slide| slide.hide_from_menu)
            .map(|slide| slide.id.as_str())
            .collect()
    }

    /// The scene slides no entry of the menu tree names, in course order. Empty without
    /// a tree.
    #[must_use]
    pub fn slides_missing_from_menu(&self) -> Vec<String> {
        let Some(menu) = self.menu_tree() else {
            return Vec::new();
        };
        let listed: HashSet<&str> = menu
            .entries
            .iter()
            .filter_map(|entry| entry.slide.as_deref())
            .collect();
        self.slides()
            .filter(|slide| !slide.hide_from_menu && !listed.contains(slide.id.as_str()))
            .map(|slide| slide.id.clone())
            .collect()
    }

    /// Forget slides that are gone: their menu entries go, and what was under them moves
    /// up. A heading goes when it had such slides under it and nothing else to open. A
    /// menu left without entries goes too.
    pub fn drop_menu_references(&mut self, gone: impl Fn(&str) -> bool) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let before = menu.entries.len();
        let emptied = menu.headings_emptied_by(&gone);
        menu.remove_entries(|entry| match &entry.slide {
            Some(slide) => gone(slide),
            None => entry.is_heading() && emptied.contains(&entry.id),
        });
        if menu.entries.len() == before {
            return;
        }
        menu.close_gaps();
        if menu.entries.is_empty() {
            self.menu = None;
        }
    }

    /// The text of a menu entry in the author's view: its own title, else its slide's.
    #[must_use]
    pub fn menu_entry_title<'a>(&'a self, entry: &'a MenuEntry) -> &'a str {
        if !entry.title.trim().is_empty() {
            return &entry.title;
        }
        entry
            .slide
            .as_deref()
            .and_then(|id| self.slides().find(|slide| slide.id == id))
            .map_or("", |slide| slide.title.as_str())
    }
}

/// The outline numbers of entries with these levels: 1, 1.1, 1.2, 2.
#[derive(Debug, Default)]
pub struct MenuNumbers {
    counts: Vec<usize>,
}

impl MenuNumbers {
    /// The number of the next entry, at `level`.
    pub fn next(&mut self, level: u8) -> String {
        self.counts.resize(usize::from(level).saturating_add(1), 0);
        if let Some(count) = self.counts.last_mut() {
            *count = count.saturating_add(1);
        }
        self.counts
            .iter()
            .filter(|count| **count > 0)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }
}
