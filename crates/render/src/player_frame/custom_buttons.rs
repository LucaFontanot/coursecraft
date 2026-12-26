//! The author's own player buttons: on the bar, under the tabs of the menu panel, and in
//! the list that the More button opens where the bar has no room for them.

use coursecraft_course::{CustomButton, CustomButtonPlace, PlayerLayout};
use coursecraft_logic::{Input, Player};
use egui::{Align2, Color32, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, vec2};

use super::{
    ChromePalette, SIZE_BODY, STRIP_BUTTON, STRIP_GAP, StripLayout, bar_colors, dim_text_color,
    language_menu, look, measure, paint_truncated_text, valid_rect,
};
use crate::chrome::player_is_rtl;
use crate::focus::{ChromeButton, FocusManager};

const PAD: f32 = 12.0;
/// A longer label is cut on the bar; its tooltip and its name for screen readers are whole.
const MAX_WIDTH: f32 = 160.0;
const HEIGHT: f32 = 32.0;
const ROW: f32 = 34.0;
const MENU_PAD: f32 = 4.0;
const MENU_MIN_WIDTH: f32 = 160.0;
const MENU_MAX_WIDTH: f32 = 280.0;

/// The buttons that belong on the bar on this slide, or with `panel` those that belong
/// under the tabs of the menu panel.
pub(crate) fn placed<'c>(player: &Player<'c>, panel: bool) -> Vec<&'c CustomButton> {
    let buttons = player.custom_buttons();
    if buttons.is_empty() {
        return Vec::new();
    }
    let settings = player.effective_player();
    let has_panel = settings.menu_available() && settings.layout != PlayerLayout::TopBar;
    buttons
        .iter()
        .filter(|button| (has_panel && button.place == CustomButtonPlace::Tab) == panel)
        .collect()
}

/// The list of the More button: whether it is open, and where it was on the last frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct MoreMenu {
    pub open: bool,
    pub popup: Option<Rect>,
}

impl MoreMenu {
    pub(super) fn close(&mut self) {
        *self = Self::default();
    }

    /// Take Escape while the list is open, and close it.
    pub(super) fn take_escape(&mut self, ui: &Ui) {
        if self.open && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.close();
        }
    }
}

/// The buttons of the bar, each with the room it takes there.
pub(super) fn widths(ui: &Ui, player: &Player<'_>) -> Vec<(String, f32)> {
    let font = look::font(ui.ctx(), SIZE_BODY, true);
    placed(player, false)
        .into_iter()
        .map(|button| {
            let label = player.display_text(&button.label);
            let width = measure(ui, &label, &font) + 2.0 * PAD;
            (button.id.clone(), width.clamp(STRIP_BUTTON, MAX_WIDTH))
        })
        .collect()
}

/// The room all the buttons take, with the gaps between them.
pub(super) fn total_width(buttons: &[(String, f32)]) -> f32 {
    buttons.iter().map(|(_, width)| width).sum::<f32>()
        + STRIP_GAP * buttons.len().saturating_sub(1) as f32
}

/// Where each button goes in `area`, from the side the course reads from.
pub(super) fn place(area: Rect, buttons: &[(String, f32)], rtl: bool) -> Vec<(String, Rect)> {
    let mut from_start = 0.0;
    buttons
        .iter()
        .map(|(id, width)| {
            let left = if rtl {
                area.right() - from_start - width
            } else {
                area.left() + from_start
            };
            from_start += width + STRIP_GAP;
            let at = Rect::from_min_size(
                Pos2::new(left, area.center().y - HEIGHT * 0.5),
                vec2(*width, HEIGHT),
            );
            (id.clone(), at)
        })
        .collect()
}

fn button_id(id: &str) -> Id {
    Id::unique(("coursecraft-own-player-button", id))
}

fn press(id: &str) -> Input {
    Input::CustomButton {
        button: id.to_owned(),
    }
}

/// Draw the buttons of the bar, or the More button and its list.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    ui: &mut Ui,
    player: &Player<'_>,
    full: Rect,
    layout: &StripLayout,
    opacity: f32,
    more: &mut MoreMenu,
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
    inputs: &mut Vec<Input>,
) {
    let enabled = player.custom_buttons_enabled();
    if !enabled || layout.more.is_none() {
        more.close();
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(layout.rect)
            .id_salt("coursecraft-own-player-buttons"),
    );
    child.multiply_opacity(opacity);
    let own = placed(player, false);
    for (id, rect) in &layout.custom {
        if let Some(button) = own.iter().find(|button| button.id == *id)
            && draw_bar_button(&child, player, button, *rect, enabled, focus)
        {
            inputs.push(press(id));
        }
    }
    if let Some(rect) = layout.more {
        draw_more(&child, player, rect, enabled, more, focus);
        draw_list(ui, player, full, rect, &own, more, focus, chrome, inputs);
    }
}

fn hoverable(ui: &Ui, rect: Rect, id: Id, enabled: bool, label: &str) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense).on_hover_text(label);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn draw_bar_button(
    ui: &Ui,
    player: &Player<'_>,
    button: &CustomButton,
    rect: Rect,
    enabled: bool,
    focus: &FocusManager,
) -> bool {
    let (bar, text, accent) = bar_colors(player);
    let label = player.display_text(&button.label);
    let response = hoverable(ui, rect, button_id(&button.id), enabled, &label);
    let corner = look::corner(ui.ctx(), 8);
    if response.hovered() && enabled {
        ui.painter()
            .rect_filled(rect, corner, text.gamma_multiply(0.12));
    }
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, text.gamma_multiply(0.3)),
        StrokeKind::Inside,
    );
    paint_truncated_text(
        ui.painter(),
        rect.center(),
        Align2::CENTER_CENTER,
        player_is_rtl(player),
        &label,
        look::font(ui.ctx(), SIZE_BODY, true),
        if enabled {
            text
        } else {
            dim_text_color(text, bar)
        },
        rect.width() - PAD,
        None,
    );
    let kind = ChromeButton::Custom(button.id.clone());
    focus.paint_chrome(ui, rect, &kind, accent, bar);
    response.clicked() && enabled
}

/// Three dots, drawn: the player's icon font need not have them.
fn draw_more(
    ui: &Ui,
    player: &Player<'_>,
    rect: Rect,
    enabled: bool,
    more: &mut MoreMenu,
    focus: &FocusManager,
) {
    let (bar, text, accent) = bar_colors(player);
    let label = player.course().chrome_string("moreButtons");
    let id = Id::unique("coursecraft-more-player-buttons");
    let response = hoverable(ui, rect, id, enabled, label);
    let corner = look::corner(ui.ctx(), 8);
    if more.open || (response.hovered() && enabled) {
        ui.painter()
            .rect_filled(rect, corner, text.gamma_multiply(0.12));
    }
    let color = if enabled {
        text
    } else {
        dim_text_color(text, bar)
    };
    for x in [-6.0, 0.0, 6.0] {
        ui.painter()
            .circle_filled(rect.center() + vec2(x, 0.0), 2.0, color);
    }
    focus.paint_chrome(ui, rect, &ChromeButton::MoreButtons, accent, bar);
    if response.clicked() && enabled {
        more.open = !more.open;
    }
}

/// The list over (or under) the More button.
#[allow(clippy::too_many_arguments)]
fn draw_list(
    ui: &Ui,
    player: &Player<'_>,
    full: Rect,
    anchor: Rect,
    buttons: &[&CustomButton],
    more: &mut MoreMenu,
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
    inputs: &mut Vec<Input>,
) {
    more.popup = None;
    if !more.open {
        return;
    }
    let (bar, text, accent) = bar_colors(player);
    let font = look::font(ui.ctx(), SIZE_BODY, false);
    let widest = buttons
        .iter()
        .map(|button| measure(ui, &player.display_text(&button.label), &font))
        .fold(0.0_f32, f32::max);
    let width = (widest + 2.0 * PAD + 2.0 * MENU_PAD)
        .clamp(MENU_MIN_WIDTH, MENU_MAX_WIDTH)
        .min((full.width() - MENU_PAD * 2.0).max(1.0));
    let popup = language_menu::menu_rect(full, anchor, width, buttons.len());
    if !valid_rect(popup) {
        more.close();
        return;
    }
    let fill = language_menu::opaque(bar);
    egui::Area::new(Id::unique("coursecraft-more-player-buttons-list"))
        .order(egui::Order::Foreground)
        .fixed_pos(popup.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.allocate_rect(popup, Sense::hover());
            let corner = look::corner(ui.ctx(), 10);
            ui.painter().rect_filled(popup, corner, fill);
            ui.painter().rect_stroke(
                popup,
                corner,
                Stroke::new(1.0, dim_text_color(text, bar)),
                StrokeKind::Inside,
            );
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(popup.shrink(MENU_PAD))
                    .id_salt("coursecraft-more-player-buttons-rows"),
            );
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for button in buttons {
                        let size = vec2(ui.available_width(), ROW);
                        let (row, response) = ui.allocate_exact_size(size, Sense::click());
                        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let kind = ChromeButton::Custom(button.id.clone());
                        if response.hovered() {
                            ui.painter().rect_filled(
                                row,
                                look::corner(ui.ctx(), 6),
                                text.gamma_multiply(0.12),
                            );
                        }
                        draw_row_label(ui, player, button, row, text, &response);
                        focus.paint_chrome(ui, row, &kind, accent, bar);
                        if focus.chrome_focused() == Some(&kind) {
                            response.scroll_to_me(None);
                        }
                        chrome.push((kind, row.intersect(popup)));
                        if response.clicked() {
                            inputs.push(press(&button.id));
                        }
                    }
                });
        });
    more.popup = Some(popup);
    if ui.input(|i| i.pointer.any_pressed())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        && !popup.contains(pos)
        && !anchor.contains(pos)
    {
        more.close();
    }
}

fn draw_row_label(
    ui: &Ui,
    player: &Player<'_>,
    button: &CustomButton,
    row: Rect,
    color: Color32,
    response: &egui::Response,
) {
    let rtl = player_is_rtl(player);
    let (at, align) = if rtl {
        (row.right_center() - vec2(PAD, 0.0), Align2::RIGHT_CENTER)
    } else {
        (row.left_center() + vec2(PAD, 0.0), Align2::LEFT_CENTER)
    };
    paint_truncated_text(
        ui.painter(),
        at,
        align,
        rtl,
        &player.display_text(&button.label),
        look::font(ui.ctx(), SIZE_BODY, false),
        color,
        (row.width() - 2.0 * PAD).max(0.0),
        Some(response),
    );
}

/// The buttons under the tabs of the menu panel, one row each.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_in_panel(
    ui: &mut Ui,
    player: &Player<'_>,
    pal: ChromePalette,
    accent: Color32,
    settled: bool,
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
    inputs: &mut Vec<Input>,
) {
    let buttons = placed(player, true);
    if buttons.is_empty() {
        return;
    }
    let settled = settled && player.custom_buttons_enabled();
    for button in &buttons {
        let kind = ChromeButton::Custom(button.id.clone());
        let (row, response) =
            super::drawer_item(ui, &kind, ROW, false, focus, chrome, accent, settled, pal);
        ui.painter().rect_stroke(
            row,
            look::corner(ui.ctx(), 6),
            Stroke::new(1.0, pal.wash(0x30)),
            StrokeKind::Inside,
        );
        draw_row_label(ui, player, button, row, pal.drawer_text, &response);
        if response.clicked() && settled {
            inputs.push(press(&button.id));
        }
        ui.add_space(4.0);
    }
    ui.add_space(4.0);
}
