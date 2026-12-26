//! The learner's own settings on the player bar: text size, high contrast, less motion and
//! the list of keys. See `docs/spec/triggers.md`, "Learner settings".

use std::sync::Arc;

use coursecraft_course::LearnerPrefs;
use coursecraft_logic::Player;
use egui::{
    Align2, Color32, Galley, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, vec2,
};

use super::{
    SIZE_BODY, bar_colors, contrasting_fg, dim_text_color, language_menu, look, measure,
    paint_truncated_text, valid_rect,
};
use crate::chrome::player_is_rtl;
use crate::focus::{ChromeButton, FocusManager, LearnerSetting};

const ROW: f32 = 36.0;
const PAD: f32 = 10.0;
const MENU_PAD: f32 = 4.0;
const MIN_WIDTH: f32 = 220.0;
const MAX_WIDTH: f32 = 360.0;
/// The room for a row's value at the end of its line.
const VALUE: f32 = 56.0;
const LINE_GAP: f32 = 6.0;
/// How far an arrow key moves a list of keys that is longer than its window.
const SCROLL_STEP: f32 = 48.0;

/// The settings' list on the bar.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct SettingsMenu {
    pub open: bool,
    /// Where the list was on the last frame.
    pub popup: Option<Rect>,
    /// The keys are listed under the last row.
    pub shortcuts: bool,
    /// The menu key does something on this slide, so the list names it.
    pub menu_key: bool,
    scroll: f32,
}

impl SettingsMenu {
    pub(super) fn close(&mut self) {
        *self = Self {
            menu_key: self.menu_key,
            ..Self::default()
        };
    }

    /// Take the keys the open list owns: Escape closes it, and the arrows move through a
    /// long list of keys.
    pub(super) fn take_keys(&mut self, ui: &Ui, focused: Option<&ChromeButton>) {
        if !self.open {
            return;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.close();
            return;
        }
        if self.shortcuts && focused == Some(&ChromeButton::Setting(LearnerSetting::Shortcuts)) {
            for (key, step) in [
                (egui::Key::ArrowDown, -SCROLL_STEP),
                (egui::Key::ArrowUp, SCROLL_STEP),
            ] {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                    self.scroll += step;
                }
            }
        }
    }
}

/// Whether the settings can be opened now: nothing modal covers the bar.
pub(super) fn enabled(player: &Player<'_>) -> bool {
    player.custom_buttons_enabled()
}

/// Press one row. `less_motion` is what is in effect now, the device's own setting included.
pub(super) fn press(
    setting: LearnerSetting,
    menu: &mut SettingsMenu,
    prefs: &mut LearnerPrefs,
    less_motion: bool,
) {
    match setting {
        LearnerSetting::TextSize => prefs.text = prefs.text.next(),
        LearnerSetting::HighContrast => prefs.high_contrast = !prefs.high_contrast,
        LearnerSetting::LessMotion => prefs.less_motion = Some(!less_motion),
        LearnerSetting::Shortcuts => menu.shortcuts = !menu.shortcuts,
    }
}

/// The keys that do something in this course on this slide, one line each.
pub(crate) fn shortcut_lines<'p>(player: &'p Player<'_>, menu_key: bool) -> Vec<&'p str> {
    let course = player.course();
    let settings = player.effective_player();
    let mut keys = vec!["shortcutMove", "shortcutUse", "shortcutClose"];
    if settings.keyboard_shortcuts {
        keys.push("playTooltip");
        if settings.nav_available() {
            keys.extend(["previousTooltip", "nextTooltip"]);
        }
        if menu_key {
            keys.push("outlineTooltip");
        }
        if settings.show_captions
            && player
                .current_slide()
                .is_some_and(crate::media_driver::slide_has_captions)
        {
            keys.push("captionsTooltip");
        }
    }
    keys.into_iter()
        .map(|key| course.chrome_string(key))
        .collect()
}

/// The strip's button and, while it is open, its list.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    ui: &mut Ui,
    player: &Player<'_>,
    full: Rect,
    rect: Option<Rect>,
    opacity: f32,
    menu: &mut SettingsMenu,
    prefs: &mut LearnerPrefs,
    less_motion: bool,
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
) {
    let Some(rect) = rect else {
        menu.close();
        return;
    };
    let enabled = enabled(player);
    if !enabled {
        menu.close();
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt("coursecraft-learner-settings"),
    );
    child.multiply_opacity(opacity);
    let (bar, text, accent) = bar_colors(player);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = child
        .interact(rect, super::strip_id("learner-settings"), sense)
        .on_hover_text(player.course().chrome_string("learnerSettings"));
    let corner = look::corner(ui.ctx(), 8);
    if menu.open || (enabled && response.hovered()) {
        child
            .painter()
            .rect_filled(rect, corner, text.gamma_multiply(0.12));
    }
    let color = if enabled {
        text
    } else {
        dim_text_color(text, bar)
    };
    paint_person(&child, rect.center(), color);
    focus.paint_chrome(&child, rect, &ChromeButton::Settings, accent, bar);
    if enabled && response.clicked() {
        if menu.open {
            menu.close();
        } else {
            menu.open = true;
        }
    }
    draw_list(
        ui,
        player,
        full,
        rect,
        menu,
        prefs,
        less_motion,
        focus,
        chrome,
    );
}

/// A figure with open arms in a ring, drawn: the player's icon font need not have it.
fn paint_person(ui: &Ui, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let painter = ui.painter();
    let at = |x: f32, y: f32| center + vec2(x, y);
    painter.circle_stroke(center, 9.0, stroke);
    painter.circle_filled(at(0.0, -4.6), 1.5, color);
    for (from, to) in [
        ((-4.4, -1.6), (4.4, -1.6)),
        ((0.0, -1.6), (0.0, 1.8)),
        ((0.0, 1.8), (-2.6, 5.6)),
        ((0.0, 1.8), (2.6, 5.6)),
    ] {
        painter.line_segment([at(from.0, from.1), at(to.0, to.1)], stroke);
    }
}

fn row_label<'p>(player: &'p Player<'_>, setting: LearnerSetting) -> &'p str {
    player.course().chrome_string(setting.label_key())
}

#[allow(clippy::too_many_arguments)]
fn draw_list(
    ui: &Ui,
    player: &Player<'_>,
    full: Rect,
    anchor: Rect,
    menu: &mut SettingsMenu,
    prefs: &mut LearnerPrefs,
    less_motion: bool,
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
) {
    menu.popup = None;
    if !menu.open {
        return;
    }
    let (bar, text, _) = bar_colors(player);
    let font = look::font(ui.ctx(), SIZE_BODY, false);
    let widest = LearnerSetting::ALL
        .iter()
        .map(|setting| measure(ui, row_label(player, *setting), &font))
        .fold(0.0_f32, f32::max);
    let width = (widest + VALUE + 3.0 * PAD + 2.0 * MENU_PAD)
        .clamp(MIN_WIDTH, MAX_WIDTH)
        .min((full.width() - MENU_PAD * 2.0).max(1.0));
    let lines: Vec<Arc<Galley>> = if menu.shortcuts {
        let wrap = (width - 2.0 * (MENU_PAD + PAD)).max(1.0);
        shortcut_lines(player, menu.menu_key)
            .into_iter()
            .map(|line| {
                crate::text_layout::layout_with_text_language_rtl(
                    ui.painter(),
                    line.to_owned(),
                    font.clone(),
                    text,
                    wrap,
                    player_is_rtl(player),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let lines_height: f32 = lines.iter().map(|line| line.size().y + LINE_GAP).sum();
    let wanted = ROW * LearnerSetting::ALL.len() as f32 + lines_height + 2.0 * MENU_PAD;
    let popup = language_menu::popup_rect(full, anchor, width, wanted);
    if !valid_rect(popup) {
        menu.close();
        return;
    }
    egui::Area::new(Id::unique("coursecraft-learner-settings-list"))
        .order(egui::Order::Foreground)
        .fixed_pos(popup.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.allocate_rect(popup, Sense::hover());
            let corner = look::corner(ui.ctx(), 10);
            ui.painter()
                .rect_filled(popup, corner, language_menu::opaque(bar));
            ui.painter().rect_stroke(
                popup,
                corner,
                Stroke::new(1.0, dim_text_color(text, bar)),
                StrokeKind::Inside,
            );
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(popup.shrink(MENU_PAD))
                    .id_salt("coursecraft-learner-settings-rows"),
            );
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let step = std::mem::take(&mut menu.scroll);
                    if step != 0.0 {
                        ui.scroll_with_delta(vec2(0.0, step));
                    }
                    for setting in LearnerSetting::ALL {
                        let row = draw_row(ui, player, setting, menu, prefs, less_motion, focus);
                        chrome.push((ChromeButton::Setting(setting), row.rect.intersect(popup)));
                        if row.clicked() {
                            press(setting, menu, prefs, less_motion);
                        }
                    }
                    for line in lines {
                        draw_line(ui, line, text, player_is_rtl(player));
                    }
                });
        });
    menu.popup = Some(popup);
    if ui.input(|i| i.pointer.any_pressed())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        && !popup.contains(pos)
        && !anchor.contains(pos)
    {
        menu.close();
    }
}

fn draw_line(ui: &mut Ui, line: Arc<Galley>, color: Color32, rtl: bool) {
    let size = vec2(ui.available_width(), line.size().y + LINE_GAP);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let x = if rtl {
        rect.right() - PAD - line.size().x
    } else {
        rect.left() + PAD
    };
    ui.painter().galley(Pos2::new(x, rect.top()), line, color);
}

fn draw_row(
    ui: &mut Ui,
    player: &Player<'_>,
    setting: LearnerSetting,
    menu: &SettingsMenu,
    prefs: &LearnerPrefs,
    less_motion: bool,
    focus: &FocusManager,
) -> egui::Response {
    let (bar, text, accent) = bar_colors(player);
    let rtl = player_is_rtl(player);
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter()
            .rect_filled(row, look::corner(ui.ctx(), 6), text.gamma_multiply(0.12));
    }
    let (start, align, value_x) = if rtl {
        (row.right() - PAD, Align2::RIGHT_CENTER, row.left() + PAD)
    } else {
        (row.left() + PAD, Align2::LEFT_CENTER, row.right() - PAD)
    };
    paint_truncated_text(
        ui.painter(),
        Pos2::new(start, row.center().y),
        align,
        rtl,
        row_label(player, setting),
        look::font(ui.ctx(), SIZE_BODY, false),
        text,
        (row.width() - VALUE - 3.0 * PAD).max(1.0),
        Some(&response),
    );
    // The centre of a mark `half` wide at the end of the line.
    let mark = |half: f32| {
        let inward = if rtl { half } else { -half };
        Pos2::new(value_x + inward, row.center().y)
    };
    match setting {
        LearnerSetting::TextSize => {
            let align = if rtl {
                Align2::LEFT_CENTER
            } else {
                Align2::RIGHT_CENTER
            };
            ui.painter().text(
                Pos2::new(value_x, row.center().y),
                align,
                format!("{}%", prefs.text.percent()),
                look::font(ui.ctx(), SIZE_BODY, true),
                text,
            );
        }
        LearnerSetting::HighContrast => {
            paint_switch(ui, mark(16.0), prefs.high_contrast, text, accent);
        }
        LearnerSetting::LessMotion => paint_switch(ui, mark(16.0), less_motion, text, accent),
        LearnerSetting::Shortcuts => paint_arrow(ui, mark(5.0), menu.shortcuts, text),
    }
    let kind = ChromeButton::Setting(setting);
    focus.paint_chrome(ui, row, &kind, accent, bar);
    if focus.keyboard_mode() && focus.chrome_focused() == Some(&kind) && menu.scroll == 0.0 {
        // The list of keys moves with the arrows; do not pull it back to its row.
        if !menu.shortcuts || setting != LearnerSetting::Shortcuts {
            response.scroll_to_me(None);
        }
    }
    response
}

/// On and off differ in shape too, not only in colour.
fn paint_switch(ui: &Ui, center: Pos2, on: bool, text: Color32, accent: Color32) {
    let track = Rect::from_center_size(center, vec2(32.0, 18.0));
    let painter = ui.painter();
    if on {
        painter.rect_filled(track, 9.0, accent);
        painter.circle_filled(center + vec2(7.0, 0.0), 6.0, contrasting_fg(accent));
    } else {
        painter.rect_stroke(track, 9.0, Stroke::new(1.5, text), StrokeKind::Inside);
        painter.circle_stroke(center - vec2(7.0, 0.0), 5.0, Stroke::new(1.5, text));
    }
}

fn paint_arrow(ui: &Ui, center: Pos2, open: bool, color: Color32) {
    let tip = if open { -3.0 } else { 3.0 };
    let stroke = Stroke::new(1.5, color);
    for side in [-5.0, 5.0] {
        ui.painter()
            .line_segment([center + vec2(side, -tip), center + vec2(0.0, tip)], stroke);
    }
}
