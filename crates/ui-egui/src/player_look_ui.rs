//! The Player window's own colours, corners and font for the player, beside the light or
//! dark mode and the bar's colours. Changes go through `course.set_theme`.

use coursecraft_course::{
    DEFAULT_PLAYER_RADIUS, MAX_PLAYER_RADIUS, PlayerColorSource, PlayerSettings, PlayerSize,
    PlayerTheme,
};
use coursecraft_render::{SPACE_SM, SPACE_XS};
use egui::{DragValue, Ui};
use serde_json::{Map, Value as Json, json};

use crate::Editor;
use crate::course_settings::{ImageChoice, image_picker};
use crate::dialog::{Form, help, section};
use crate::font_picker::{FontPickerAction, show_font_picker};
use crate::properties::{is_committed, show_color_field};

/// The own colours' names in the model, in the order they are shown.
const COLORS: [&str; 4] = ["ground", "panel", "panel_text", "accent"];

/// Text buffers for the colours that may be unset; empty is unset.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LookBuffers {
    colors: [String; 4],
}

fn saved(theme: &PlayerTheme) -> [&str; 4] {
    theme
        .optional_colors()
        .map(|(_, color)| color.map_or("", |color| color.0.as_str()))
}

/// The change from `saved` to what was typed; an empty field unsets the colour. `None`
/// when nothing changed or the text is no colour.
fn color_edit(name: &str, typed: &str, saved: &str) -> Option<(String, Json)> {
    let typed = typed.trim();
    let valid = typed.is_empty() || coursecraft_course::normalize_hex(typed).is_some();
    (typed != saved && valid).then(|| {
        let value = if typed.is_empty() {
            Json::Null
        } else {
            json!(typed)
        };
        (format!("player_{name}"), value)
    })
}

impl LookBuffers {
    pub(crate) fn sync(&mut self, theme: &PlayerTheme) {
        self.colors = saved(theme).map(str::to_owned);
    }

    /// Colours typed but not yet committed, as `course.set_theme` parameters.
    pub(crate) fn pending(&self, theme: &PlayerTheme) -> Map<String, Json> {
        COLORS
            .into_iter()
            .zip(&self.colors)
            .zip(saved(theme))
            .filter_map(|((name, typed), saved)| color_edit(name, typed, saved))
            .collect()
    }

    /// True when any colour buffer differs from `theme`, including half-typed text.
    #[must_use]
    pub(crate) fn has_uncommitted(&self, theme: &PlayerTheme) -> bool {
        self.colors
            .iter()
            .zip(saved(theme))
            .any(|(typed, saved)| typed.trim() != saved)
    }

    /// The colours that may be left to the light or dark mode.
    pub(crate) fn show_colors(&mut self, ui: &mut Ui, theme: &PlayerTheme) -> Option<Json> {
        use crate::i18n::looked_up_later;
        section(ui, crate::tl!("Other player colours"));
        help(
            ui,
            crate::tl!(
                "Leave one empty and the player picks it: from Dark or Light, or the theme's Accent 1."
            ),
        );
        ui.add_space(SPACE_XS);
        let labels = [
            looked_up_later("Around the slide"),
            looked_up_later("Menu"),
            looked_up_later("Menu text"),
            looked_up_later("Player accent"),
        ];
        let ids = [
            "player_look_ground",
            "player_look_panel",
            "player_look_panel_text",
            "player_look_accent",
        ];
        let mut edit = None;
        for ((((name, typed), saved), label), id) in COLORS
            .into_iter()
            .zip(&mut self.colors)
            .zip(saved(theme))
            .zip(labels)
            .zip(ids)
        {
            let (response, _) = show_color_field(ui, label, typed, id);
            if is_committed(&response, ui) {
                edit = edit.or(color_edit(name, typed, saved));
            }
        }
        edit.map(|(key, value)| json!({ key: value }))
    }
}

/// Whether the player has its own colours or the theme's.
pub(crate) fn show_source(ui: &mut Ui, theme: &PlayerTheme) -> Option<Json> {
    section(ui, crate::tl!("Player colours"));
    let mut colors = theme.colors;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut colors,
            PlayerColorSource::Own,
            crate::tl!("Own colours"),
        );
        ui.selectable_value(
            &mut colors,
            PlayerColorSource::Theme,
            crate::tl!("From the theme"),
        );
    });
    if colors == PlayerColorSource::Theme {
        help(
            ui,
            crate::tl!(
                "The bar and the menu take the theme's background and text, and change with the theme."
            ),
        );
    }
    (colors != theme.colors).then(|| json!({ "player_colors": colors }))
}

/// What [`show_size`] asks for.
#[derive(Default)]
pub(crate) struct SizeEdit {
    /// `course.set_player` parameters.
    pub run: Option<Json>,
    /// Ask for a picture file for the backdrop.
    pub pick_file: bool,
}

fn size_label(size: PlayerSize) -> &'static str {
    match size {
        PlayerSize::Fit => crate::tl!("Fit the window"),
        PlayerSize::Actual => crate::tl!("Actual size"),
        PlayerSize::Fill => crate::tl!("Fill the window"),
    }
}

fn size_hint(size: PlayerSize) -> &'static str {
    match size {
        PlayerSize::Fit => crate::tl!("The slide is as large as the window lets it."),
        PlayerSize::Actual => {
            crate::tl!("The slide never grows past its own size. It shrinks in a small window.")
        }
        PlayerSize::Fill => {
            crate::tl!("The slide fits the window, and its background goes on to the edges.")
        }
    }
}

/// How large the slide is, and the picture around it.
pub(crate) fn show_size(
    ui: &mut Ui,
    player: &PlayerSettings,
    media: &[(String, std::sync::Arc<[u8]>)],
) -> SizeEdit {
    let mut edit = SizeEdit::default();
    section(ui, crate::tl!("Slide size"));
    let mut size = player.size;
    crate::widgets::styled_combo(ui, "course_player_size", 180.0)
        .selected_text(size_label(size))
        .show_ui(ui, |ui| {
            for choice in [PlayerSize::Fit, PlayerSize::Actual, PlayerSize::Fill] {
                ui.selectable_value(&mut size, choice, size_label(choice))
                    .on_hover_text(size_hint(choice));
            }
        });
    help(ui, size_hint(size));
    if size != player.size {
        edit.run = Some(json!({ "size": size }));
    }
    if player.size == PlayerSize::Fill && player.backdrop.is_none() {
        return edit;
    }
    ui.add_space(SPACE_XS);
    let label = crate::tl!("Picture around the slide");
    let form = Form::new(ui, &[label]);
    match image_picker(
        ui,
        &form,
        label,
        "course_player_backdrop",
        player.backdrop.as_deref(),
        media,
    ) {
        Some(ImageChoice::Set(src)) => edit.run = Some(json!({ "backdrop": src })),
        Some(ImageChoice::Clear) => edit.run = Some(json!({ "backdrop": null })),
        Some(ImageChoice::Add) => edit.pick_file = true,
        None => {}
    }
    let text = if player.size == PlayerSize::Fill {
        crate::tl!("It does not show while the slide fills the window.")
    } else {
        crate::tl!("Without one, the colour Around the slide shows (Colours).")
    };
    form.help(ui, text);
    edit
}

/// The corners of the bar and its buttons.
pub(crate) fn show_corners(ui: &mut Ui, theme: &PlayerTheme) -> Option<Json> {
    section(ui, crate::tl!("Corners"));
    let mut patch = None;
    ui.horizontal_wrapped(|ui| {
        let mut radius = theme.radius.unwrap_or(DEFAULT_PLAYER_RADIUS);
        let label = ui.label(crate::tl!("Corner radius"));
        let response = ui
            .add(
                DragValue::new(&mut radius)
                    .range(0..=MAX_PLAYER_RADIUS)
                    .suffix(crate::tl!(" pt")),
            )
            .labelled_by(label.id);
        if response.changed() {
            patch = Some(json!({ "player_radius": radius }));
        }
        if theme.radius.is_some() && ui.button(crate::tl!("Use usual corners")).clicked() {
            patch = Some(json!({ "player_radius": null }));
        }
    });
    patch
}

/// The font of the player's texts. An installed font that is picked is added to `fonts`,
/// to come into the project on Apply.
pub(crate) fn show_font(
    editor: &mut Editor,
    ui: &mut Ui,
    theme: &PlayerTheme,
    fonts: &mut Vec<String>,
) -> Option<Json> {
    section(ui, crate::tl!("Font"));
    let mut patch = None;
    let mut theme_font = theme.theme_font;
    if crate::widgets::checkbox(ui, &mut theme_font, crate::tl!("Use the theme's font")).changed() {
        patch = Some(json!({ "player_theme_font": theme_font }));
    }
    if theme_font {
        return patch;
    }
    ui.add_space(SPACE_SM);
    editor.ui.properties_lists.ensure(
        editor.session.revision,
        &editor.session.course,
        &editor.media,
    );
    ui.horizontal_wrapped(|ui| {
        let shown = theme
            .font
            .clone()
            .unwrap_or_else(|| crate::tl!("Player font").to_owned());
        let state = &mut editor.ui;
        let picked = show_font_picker(
            ui,
            "player_look_font",
            &shown,
            None,
            false,
            &state.properties_lists.font_families,
            &mut state.properties.recent_fonts,
            state.system_fonts.as_deref(),
            &mut state.properties.system_fonts_list_requested,
            &mut state.properties.system_font_search,
            &mut editor.pending_requests,
        );
        match picked {
            Some(FontPickerAction::PickCourseOrRecent { family, .. }) => {
                patch = Some(json!({ "player_font": family }));
            }
            Some(FontPickerAction::PickSystem { family, .. }) => {
                patch = Some(json!({ "player_font": family.as_str() }));
                fonts.push(family);
            }
            Some(FontPickerAction::AddFont) => {
                editor
                    .pending_requests
                    .push(crate::EditorRequest::PickFonts);
            }
            None => {}
        }
        if theme.font.is_some() && ui.button(crate::tl!("Use player font")).clicked() {
            patch = Some(json!({ "player_font": null }));
        }
    });
    patch
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_course::Color;

    #[test]
    fn an_empty_field_leaves_the_colour_to_the_player() {
        assert_eq!(color_edit("panel", "", ""), None);
        assert_eq!(
            color_edit("panel", " ", "#112233"),
            Some(("player_panel".to_owned(), Json::Null))
        );
        assert_eq!(
            color_edit("accent", "#112233", ""),
            Some(("player_accent".to_owned(), json!("#112233")))
        );
        assert_eq!(color_edit("accent", "not a colour", ""), None);
    }

    #[test]
    fn typed_colours_wait_for_apply() {
        let theme = PlayerTheme {
            ground: Some(Color("#102030".to_owned())),
            ..PlayerTheme::default()
        };
        let mut buffers = LookBuffers::default();
        buffers.sync(&theme);
        assert!(buffers.pending(&theme).is_empty());
        buffers.colors[1] = "#445566".to_owned();
        assert_eq!(
            Json::Object(buffers.pending(&theme)),
            json!({ "player_panel": "#445566" })
        );
    }
}
