//! The outline drawer's tabs: Menu, Resources, Glossary and Transcript.
//!
//! Only state and lookups live here, shared by the painter, the focus order and
//! the access tree so they can never disagree about what the drawer shows.

use coursecraft_course::{Course, GlossaryEntry};
use coursecraft_logic::{MenuRow, Player};

/// One tab of the drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DrawerTab {
    /// The slide outline.
    #[default]
    Menu,
    /// Links and files.
    Resources,
    /// Terms and definitions.
    Glossary,
    /// The current slide's notes.
    Transcript,
}

impl DrawerTab {
    /// The key of the chrome string that labels this tab.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Menu => "tabMenu",
            Self::Resources => "tabResources",
            Self::Glossary => "tabGlossary",
            Self::Transcript => "tabTranscript",
        }
    }
}

/// What the learner has chosen inside the drawer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DrawerView {
    /// The tab the learner picked. Use [`DrawerView::effective_tab`] to draw.
    pub tab: DrawerTab,
    /// The glossary search text.
    pub query: String,
    /// The search text of the author's own menu.
    pub menu_query: String,
    /// The glossary term whose definition is open.
    pub selected: Option<String>,
}

/// The tabs this course offers, Menu first. A tab appears only when it has
/// content and its setting allows it.
#[must_use]
pub fn available_tabs(course: &Course) -> Vec<DrawerTab> {
    let mut tabs = vec![DrawerTab::Menu];
    if !course.resources.is_empty() {
        tabs.push(DrawerTab::Resources);
    }
    if !course.glossary.is_empty() {
        tabs.push(DrawerTab::Glossary);
    }
    if course.player.show_transcript {
        tabs.push(DrawerTab::Transcript);
    }
    tabs
}

impl DrawerView {
    /// The tab to show: the chosen one, or Menu when it is no longer offered.
    #[must_use]
    pub fn effective_tab(&self, course: &Course) -> DrawerTab {
        if available_tabs(course).contains(&self.tab) {
            self.tab
        } else {
            DrawerTab::Menu
        }
    }
}

/// Glossary entries whose term contains `query` (ignoring case), A to Z.
#[must_use]
pub fn visible_glossary<'a>(course: &'a Course, query: &str) -> Vec<&'a GlossaryEntry> {
    let needle = query.trim().to_lowercase();
    let mut entries: Vec<&GlossaryEntry> = course
        .glossary
        .iter()
        .filter(|entry| needle.is_empty() || entry.term.to_lowercase().contains(&needle))
        .collect();
    entries.sort_by_key(|entry| entry.term.to_lowercase());
    entries
}

/// Whether the search of the tab on screen has a text and finds nothing.
#[must_use]
pub fn nothing_found(player: &Player<'_>, view: &DrawerView) -> bool {
    let course = player.course();
    match view.effective_tab(course) {
        DrawerTab::Menu => {
            !view.menu_query.trim().is_empty()
                && course.menu.as_ref().is_some_and(|menu| menu.search)
                && visible_menu_rows(player, &view.menu_query).is_some_and(|rows| rows.is_empty())
        }
        DrawerTab::Glossary => {
            !view.query.trim().is_empty() && visible_glossary(course, &view.query).is_empty()
        }
        DrawerTab::Resources | DrawerTab::Transcript => false,
    }
}

/// The rows of the author's own menu to show. With a search, a row whose title contains
/// `query` (ignoring case) stays with everything under it and the rows it sits under.
/// `None` when the menu lists the scenes and slides.
#[must_use]
pub fn visible_menu_rows<'c>(player: &Player<'c>, query: &str) -> Option<Vec<MenuRow<'c>>> {
    let rows = player.menu_rows()?;
    let needle = query.trim().to_lowercase();
    if needle.is_empty()
        || !player
            .course()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.search)
    {
        return Some(rows);
    }
    let mut keep = vec![false; rows.len()];
    // The rows the current one sits under, and the level of a match it sits under.
    let mut above: Vec<(usize, u8)> = Vec::new();
    let mut under: Option<u8> = None;
    for (index, row) in rows.iter().enumerate() {
        while above.last().is_some_and(|(_, level)| *level >= row.level) {
            above.pop();
        }
        if under.is_some_and(|level| row.level <= level) {
            under = None;
        }
        let found = menu_row_label(player, row).to_lowercase().contains(&needle);
        if found || under.is_some() {
            for at in above.iter().map(|(at, _)| *at).chain([index]) {
                if let Some(kept) = keep.get_mut(at) {
                    *kept = true;
                }
            }
        }
        if found && under.is_none() {
            under = Some(row.level);
        }
        above.push((index, row.level));
    }
    let mut keep = keep.into_iter();
    Some(
        rows.into_iter()
            .filter(|_| keep.next().unwrap_or(false))
            .collect(),
    )
}

/// The text of a menu row: its outline number, then its title with variables filled in.
#[must_use]
pub fn menu_row_label(player: &Player<'_>, row: &MenuRow<'_>) -> String {
    let title = player.display_text(row.title);
    match &row.number {
        Some(number) => format!("{number} {title}"),
        None => title,
    }
}
