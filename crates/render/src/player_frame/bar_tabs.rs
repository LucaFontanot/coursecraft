//! The tabs of the top bar layout: the menu and each list beside it, on the bar itself.

use coursecraft_logic::Player;
use egui::{Align2, Pos2, Rect, Sense, Ui, UiBuilder, vec2};

use super::{
    SIZE_BODY, STRIP_BUTTON, STRIP_GAP, StripLayout, bar_colors, contrasting_fg, look, measure,
    paint_truncated_text, strip_id,
};
use crate::chrome::player_is_rtl;
use crate::drawer::{DrawerTab, DrawerView, available_tabs};
use crate::focus::{ChromeButton, FocusManager};

const PAD: f32 = 12.0;
/// A longer label is cut.
const MAX_WIDTH: f32 = 180.0;
const HEIGHT: f32 = 32.0;

/// The tabs `player` has, each with the room it takes on the bar.
pub(super) fn widths(ui: &Ui, player: &Player<'_>) -> Vec<(DrawerTab, f32)> {
    let font = look::font(ui.ctx(), SIZE_BODY, true);
    available_tabs(player.course())
        .into_iter()
        .map(|tab| {
            let label = player.course().chrome_string(tab.label_key());
            let width = measure(ui, label, &font) + 2.0 * PAD;
            (tab, width.clamp(STRIP_BUTTON, MAX_WIDTH))
        })
        .collect()
}

/// The room all the tabs take, with the gaps between them.
pub(super) fn total_width(tabs: &[(DrawerTab, f32)]) -> f32 {
    tabs.iter().map(|(_, width)| width).sum::<f32>()
        + STRIP_GAP * tabs.len().saturating_sub(1) as f32
}

/// Where each tab goes in `area`, from the side the course reads from.
pub(super) fn place(area: Rect, tabs: &[(DrawerTab, f32)], rtl: bool) -> Vec<(DrawerTab, Rect)> {
    let mut from_start = 0.0;
    tabs.iter()
        .map(|(tab, width)| {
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
            (*tab, at)
        })
        .collect()
}

/// Open the panel at `tab`, or shut it when that tab is open.
pub(crate) fn press(tab: DrawerTab, current: DrawerTab, open: &mut bool, view: &mut DrawerView) {
    *open = !(*open && tab == current);
    view.tab = tab;
    view.selected = None;
}

/// Draw the tabs and open the one that is pressed.
pub(super) fn draw(
    ui: &mut Ui,
    player: &Player<'_>,
    layout: &StripLayout,
    opacity: f32,
    drawer_open: &mut bool,
    view: &mut DrawerView,
    focus: &FocusManager,
) {
    if layout.tabs.is_empty() {
        return;
    }
    let (bar, text, accent) = bar_colors(player);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(layout.rect)
            .id_salt("coursecraft-player-bar-tabs"),
    );
    child.multiply_opacity(opacity);
    let enabled = !player.dialog_layer_open();
    let current = view.effective_tab(player.course());
    for (tab, rect) in &layout.tabs {
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let mut resp = child.interact(*rect, strip_id(tab.label_key()), sense);
        if enabled {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let open = *drawer_open && *tab == current;
        let corner = look::corner(child.ctx(), 8);
        if open {
            child.painter().rect_filled(*rect, corner, accent);
        } else if resp.hovered() && enabled {
            child
                .painter()
                .rect_filled(*rect, corner, text.gamma_multiply(0.12));
        }
        paint_truncated_text(
            child.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            player_is_rtl(player),
            player.course().chrome_string(tab.label_key()),
            look::font(child.ctx(), SIZE_BODY, true),
            if open { contrasting_fg(accent) } else { text },
            rect.width() - PAD,
            Some(&resp),
        );
        focus.paint_chrome(&child, *rect, &ChromeButton::BarTab(*tab), accent, bar);
        if enabled && resp.clicked() {
            press(*tab, current, drawer_open, view);
        }
    }
}
