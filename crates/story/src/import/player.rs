//! The course player from `story/playerProps.xml`: layout, menu flow, the
//! controls the player bar shows, what a new launch does, and the look: the light or
//! dark chrome preset, the author's own accent and page colour, and the font.
//!
//! Only what CourseCraft's player can show is read, and only fields whose meaning is
//! known (`docs/formats/story/player.md`). The colour schemes are not read:
//! `themeKind` picks CourseCraft's light or dark preset.

use coursecraft_course::MAX_FONT_FAMILY_CHARS;
use serde_json::{Map, Value, json};

use super::colors::{self, Palette};
use super::context::Ctx;
use crate::NoteKind;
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
        if option(controls, "settings") == Some(true) {
            player.insert("learner_settings".into(), json!(true));
        }
    }

    if let Some(sidebar) = group("sidebaroptions") {
        let open = option(sidebar, "sidebar_enabled") == Some(true)
            && option(sidebar, "closed") != Some(true);
        let layout = match option_value(sidebar, "sidebarpos") {
            None | Some("left") => Some("sidebar"),
            Some("right") => Some("sidebar_right"),
            Some(_) => None,
        };
        if let Some(layout) = layout.filter(|_| open) {
            player.insert("layout".into(), json!(layout));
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

    if let Some(resume) = resume(props) {
        player.insert("resume".into(), json!(resume));
    }

    PlayerImport {
        player: (!player.is_empty()).then_some(Value::Object(player)),
        chrome: chrome(props),
    }
}

/// `resumesettings@restartresume`: ask the learner, or never go on from the saved
/// progress. Anything else is the default, which always goes on.
fn resume(props: &Item) -> Option<&'static str> {
    let settings = props.child("navigationsettings")?.child("resumesettings")?;
    match settings.attr("restartresume")?.trim() {
        "Prompt" => Some("ask"),
        "Never" => Some("never"),
        _ => None,
    }
}

/// The colours the author gave the modern player, for the kind the project uses.
const OWN_COLORS: [(&str, &str); 2] = [("accent", "accent"), ("pageBackground", "ground")];

fn is_light(props: &Item) -> bool {
    props
        .child_text("themeKind")
        .is_some_and(|kind| kind.trim() == "light")
}

fn own_colors(props: &Item) -> Option<&Item> {
    let kind = if is_light(props) { "light" } else { "dark" };
    props.child("customColors")?.child(kind)
}

/// The colour of `accent` or `pageBackground` when it is linked to a theme colour
/// (`fill › colors › color › themecolor`). How `color@rgb` is written is not documented,
/// so a colour without a link is not read.
fn linked_color(holder: &Item) -> Option<String> {
    let link = holder
        .child("fill")?
        .child("colors")?
        .child("color")?
        .child("themecolor")?;
    let color = colors::resolve(link.items(), &Palette::default())?;
    Some(format!("#{}", color.hex()))
}

/// The font of the player the project uses: the modern one (`unified`) or the classic one.
fn font(props: &Item) -> Option<String> {
    let name = match props.child_text("playerType")?.trim() {
        "unified" => props.attr("unifiedfontname"),
        "classic" => props.attr("fontname"),
        _ => None,
    }?
    .trim();
    (!name.is_empty() && name.chars().count() <= MAX_FONT_FAMILY_CHARS).then(|| name.to_string())
}

fn chrome(props: &Item) -> Option<Value> {
    let mut chrome = Map::new();
    if is_light(props) {
        chrome.insert("mode".into(), json!("light"));
        chrome.insert("bar".into(), json!(coursecraft_course::LIGHT_BAR_COLOR));
        chrome.insert(
            "bar_text".into(),
            json!(coursecraft_course::LIGHT_BAR_TEXT_COLOR),
        );
    }
    let own = own_colors(props);
    for (name, field) in OWN_COLORS {
        let color = own.and_then(|c| c.child(name)).and_then(linked_color);
        if let Some(color) = color {
            chrome.insert(field.into(), json!(color));
        }
    }
    if let Some(font) = font(props) {
        chrome.insert("font".into(), json!(font));
    }
    (!chrome.is_empty()).then_some(Value::Object(chrome))
}

/// Tell the author about the player settings that are there and not read.
pub(super) fn report_left_out(cx: &mut Ctx<'_>, props: &Item) {
    let unread_color = own_colors(props).is_some_and(|own| {
        OWN_COLORS
            .iter()
            .filter_map(|(name, _)| own.child(name))
            .any(|holder| linked_color(holder).is_none())
    });
    if unread_color {
        cx.report.note(
            None,
            NoteKind::Setting,
            "The player's own colours are not all read: set them in Player › Colours",
        );
    }
    let tabs = props
        .child("links")
        .and_then(|links| links.child("items"))
        .map_or(0, |items| items.children("link").count());
    if tabs > 0 {
        cx.report.note(
            None,
            NoteKind::Setting,
            format!(
                "The project has {tabs} player tabs of its own, which are not imported: make them in Player › Buttons"
            ),
        );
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
