//! The rows of the author's own menu for a screen reader.

use coursecraft_logic::{MenuRow, MenuTarget, Player};
use egui::Rect;

use super::{AccessNode, AccessRole, AccessTree, chrome_key};
use crate::drawer::menu_row_label;
use crate::focus::{ChromeButton, FocusTarget};
use crate::player_frame::PlayerFrame;

/// One row: a button for a slide, a link for an address, plain text for a heading.
pub(super) fn row_node(player: &Player<'_>, frame: &PlayerFrame, row: &MenuRow<'_>) -> AccessNode {
    let button = ChromeButton::MenuRow(row.key.clone());
    let heading = row.target == MenuTarget::Heading;
    AccessNode {
        key: format!("chrome:{}", chrome_key(&button)),
        role: match row.target {
            MenuTarget::Heading => AccessRole::Text,
            MenuTarget::Slide(_) => AccessRole::Button,
            MenuTarget::Link(_) => AccessRole::Link,
        },
        label: menu_row_label(player, row),
        value: None,
        options: Vec::new(),
        checked: None,
        pressed: None,
        expanded: None,
        hint: None,
        parent: None,
        labelled_by: None,
        described_by: None,
        radio_group: None,
        disabled: !heading && !row.open && !row.current,
        current: row.current,
        rect: frame
            .chrome_rect(&button)
            .or_else(|| frame.drawer_rect())
            .unwrap_or(Rect::NOTHING),
        target: (!heading).then_some(FocusTarget::Chrome(button)),
        screen: true,
        lang: None,
    }
}

/// Add the headings before the row `key` and that row, reading on through `rows`.
pub(super) fn push_through<'r, 'c: 'r>(
    player: &Player<'_>,
    frame: &PlayerFrame,
    rows: &mut impl Iterator<Item = &'r MenuRow<'c>>,
    key: &str,
    nodes: &mut Vec<AccessNode>,
) {
    for row in rows {
        nodes.push(row_node(player, frame, row));
        if row.key == key {
            return;
        }
    }
}

const NOTHING_FOUND: &str = "chrome:nothing-found";

/// The text under a search field that finds nothing.
pub(super) fn nothing_found_node(player: &Player<'_>, frame: &PlayerFrame) -> AccessNode {
    AccessNode {
        key: NOTHING_FOUND.to_owned(),
        role: AccessRole::Text,
        label: player.course().chrome_string("nothingFound").to_owned(),
        value: None,
        options: Vec::new(),
        checked: None,
        pressed: None,
        expanded: None,
        hint: None,
        parent: None,
        labelled_by: None,
        described_by: None,
        radio_group: None,
        disabled: false,
        current: false,
        rect: frame.drawer_rect().unwrap_or(Rect::NOTHING),
        target: None,
        screen: true,
        lang: None,
    }
}

/// Said once, when a search starts to find nothing.
pub(super) fn nothing_found_announcement(
    previous: &AccessTree,
    current: &AccessTree,
) -> Option<String> {
    let node = |tree: &AccessTree| tree.nodes.iter().position(|n| n.key == NOTHING_FOUND);
    if node(previous).is_some() {
        return None;
    }
    let found = current.nodes.get(node(current)?)?;
    Some(found.label.clone())
}
