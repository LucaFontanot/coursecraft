//! The course player from `story/playerProps.xml`: layout, menu flow, the
//! controls the player bar shows, and the light or dark chrome preset.
//!
//! Only what CourseCraft's player can show is read. Player colours are not
//! imported: CourseCraft keeps its own presets, so `themeKind` only picks the
//! light or dark one.

use serde_json::{Map, Value, json};

use crate::model::Item;

/// How deep the option search goes inside one option group.
const MAX_OPTION_DEPTH: usize = 6;

/// `player` settings and the `theme.player` preset, each `None` when the project
/// keeps CourseCraft's defaults or has no player part.
pub(super) struct PlayerImport {
    pub(super) player: Option<Value>,
    pub(super) chrome: Option<Value>,
}

pub(super) fn convert(props: &Item) -> PlayerImport {
    let mut player = Map::new();
    let groups = props
        .child("control_options")
        .and_then(|c| c.child("optiongroups"));
    let group = |name: &str| {
        groups.and_then(|g| {
            g.children("optiongroup")
                .take(64)
                .find(|el| el.attr("name") == Some(name))
        })
    };

    if let Some(bar) = group("bottombaroptions")
        && option(bar, "bottombar_enabled") == Some(false)
    {
        player.insert("show_bar".into(), json!(false));
    }

    if let Some(controls) = group("controls") {
        for (name, field) in [
            ("volume", "show_volume"),
            ("seekbar", "show_seekbar"),
            ("closed_captions", "show_captions"),
            ("playbackSpeedControl", "show_speed"),
            ("fullScreenToggle", "show_fullscreen"),
        ] {
            if option(controls, name) == Some(false) {
                player.insert(field.into(), json!(false));
            }
        }
        if option(controls, "seekbar") != Some(false) && option(controls, "readonly") == Some(true)
        {
            // Read-only once: the learner may seek a slide after watching it through.
            let mode = if option(controls, "readonlyOnce") == Some(true) {
                "until_timeline_ends"
            } else {
                "locked"
            };
            player.insert("seekbar".into(), json!(mode));
        }
    }

    if let Some(sidebar) = group("sidebaroptions") {
        let open_left = option(sidebar, "sidebar_enabled") == Some(true)
            && option_value(sidebar, "sidebarpos").is_none_or(|p| p == "left")
            && option(sidebar, "closed") != Some(true);
        if open_left {
            player.insert("layout".into(), json!("sidebar"));
        }
        // `outline` is the menu, `transcript` the slide notes.
        if tab(props, "outline") == Some(false) {
            player.insert("show_menu".into(), json!(false));
        }
        if tab(props, "transcript") == Some(true) {
            player.insert("show_transcript".into(), json!(true));
        }
    }

    if let Some(menu) = group("menuoptions") {
        let flow = match option_value(menu, "flow") {
            Some("restricted") => Some("restricted"),
            Some("locked") => Some("locked"),
            _ => None,
        };
        if let Some(flow) = flow {
            player.insert("navigation".into(), json!(flow));
        }
    }

    let chrome = props
        .child_text("themeKind")
        .filter(|kind| kind.trim() == "light")
        .map(|_| {
            json!({
                "mode": "light",
                "bar": coursecraft_course::LIGHT_BAR_COLOR,
                "bar_text": coursecraft_course::LIGHT_BAR_TEXT_COLOR,
            })
        });

    PlayerImport {
        player: (!player.is_empty()).then_some(Value::Object(player)),
        chrome,
    }
}

/// Whether a tab of the player is on (`sidebaroptions › options › optionlist › listitems ›
/// listitem@name, @value`); `None` when the project does not say.
pub(super) fn tab(props: &Item, name: &str) -> Option<bool> {
    let item = props
        .child("control_options")?
        .child("optiongroups")?
        .children("optiongroup")
        .take(64)
        .find(|g| g.attr("name") == Some("sidebaroptions"))?
        .child("options")?
        .children("optionlist")
        .take(16)
        .flat_map(|list| list.children("listitems").take(1))
        .flat_map(|items| items.children("listitem").take(32))
        .find(|item| item.attr("name") == Some(name))?;
    match item.attr("value")? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// A boolean option anywhere in `group` (options nest: `seekbar › readonly`).
pub(super) fn option(group: &Item, name: &str) -> Option<bool> {
    match option_value(group, name)?.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn option_value<'a>(group: &'a Item, name: &str) -> Option<&'a str> {
    let mut stack: Vec<(&Item, usize)> = vec![(group, 0)];
    while let Some((el, depth)) = stack.pop() {
        if el.local() == "option" && el.attr("name") == Some(name) {
            return el.attr("value");
        }
        if depth < MAX_OPTION_DEPTH {
            stack.extend(el.elements().take(64).map(|c| (c, depth + 1)));
        }
    }
    None
}
