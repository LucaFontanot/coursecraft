//! The author's own menu in the drawer: the search field and the outline rows.

use coursecraft_logic::{Input, MenuRow, MenuTarget, Player};
use egui::{Align2, Color32, FontFamily, FontId, Id, Pos2, Rect, Sense, Ui, vec2};

use super::{ChromePalette, SIZE_BODY, accent_on, drawer_item, paint_truncated_text};
use crate::chrome::player_is_rtl;
use crate::drawer::{DrawerView, menu_row_label, nothing_found};
use crate::focus::{ChromeButton, FocusManager};
use crate::icons::Icon;

const ROW: f32 = 30.0;
const HEADING: f32 = 26.0;
/// How far each level is set in.
const INDENT: f32 = 14.0;
/// Room for the mark before a title.
const MARK: f32 = 30.0;

/// The menu's search field, over the rows.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_search(
    ui: &mut Ui,
    player: &Player<'_>,
    view: &mut DrawerView,
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
    take_focus: &mut bool,
    accent: Color32,
    enabled: bool,
) {
    let id = Id::unique("coursecraft-menu-search");
    if std::mem::take(take_focus) && enabled {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    let search = ui.add(
        egui::TextEdit::singleline(&mut view.menu_query)
            .id(id)
            .interactive(enabled)
            .hint_text(player.course().chrome_string("menuSearch"))
            .desired_width(f32::INFINITY),
    );
    chrome.push((ChromeButton::MenuSearch, search.rect));
    let ground = ChromePalette::for_player(player).drawer_bg;
    focus.paint_chrome(ui, search.rect, &ChromeButton::MenuSearch, accent, ground);
    ui.add_space(6.0);
}

/// Say so where the search of the tab on screen finds nothing.
pub(super) fn draw_nothing_found(ui: &mut Ui, player: &Player<'_>, view: &DrawerView) {
    if !nothing_found(player, view) {
        return;
    }
    let text = player.course().chrome_string("nothingFound");
    let font = super::look::font(ui.ctx(), SIZE_BODY, false);
    let color = ChromePalette::for_player(player).drawer_secondary;
    super::paint_wrapped_panel_text(ui, text, font, color, player_is_rtl(player));
}

/// The outline: headings, slides and links, each level set in under the one before.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_rows(
    ui: &mut Ui,
    player: &Player<'_>,
    rows: &[MenuRow<'_>],
    focus: &FocusManager,
    chrome: &mut Vec<(ChromeButton, Rect)>,
    inputs: &mut Vec<Input>,
    accent: Color32,
    settled: bool,
) {
    let pal = ChromePalette::for_player(player);
    for row in rows {
        let label = menu_row_label(player, row);
        if row.target == MenuTarget::Heading {
            draw_heading(ui, player, row, &label, pal);
            continue;
        }
        let kind = ChromeButton::MenuRow(row.key.clone());
        let takes_clicks = settled && row.open;
        let (rect, resp) = drawer_item(
            ui,
            &kind,
            ROW,
            row.current,
            focus,
            chrome,
            accent,
            takes_clicks,
            pal,
        );
        let line = Line::new(player, rect, row.level);
        draw_mark(ui, player, row, line.mark(), accent, pal);
        let color = if row.current {
            pal.drawer_text
        } else if row.open {
            pal.drawer_secondary
        } else {
            pal.drawer_tertiary
        };
        let font = super::look::font(ui.ctx(), SIZE_BODY, false);
        line.text(ui, MARK, &label, font, color, Some(&resp));
        if takes_clicks && resp.clicked() && !row.current && player.state().started {
            inputs.extend(menu_row_input(row));
        }
    }
}

/// What activating a row sends.
pub(crate) fn menu_row_input(row: &MenuRow<'_>) -> Option<Input> {
    match row.target {
        MenuTarget::Heading => None,
        MenuTarget::Slide(slide) => Some(Input::GoTo {
            slide: slide.id.clone(),
        }),
        MenuTarget::Link(_) => Some(Input::OpenMenuLink {
            entry: row.entry.id.clone(),
        }),
    }
}

fn draw_heading(
    ui: &mut Ui,
    player: &Player<'_>,
    row: &MenuRow<'_>,
    label: &str,
    pal: ChromePalette,
) {
    if row.level == 0 {
        ui.add_space(8.0);
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), HEADING), Sense::hover());
    let font = super::look::font(ui.ctx(), 12.0, true);
    let line = Line::new(player, rect, row.level);
    line.text(ui, 0.0, label, font, pal.drawer_secondary, Some(&resp));
}

/// The mark before a title: a lock, a link, a tick for a seen slide, or the slide's
/// number where the menu is not numbered.
fn draw_mark(
    ui: &Ui,
    player: &Player<'_>,
    row: &MenuRow<'_>,
    at: Pos2,
    accent: Color32,
    pal: ChromePalette,
) {
    let icon = |icon: Icon, color: Color32| {
        ui.painter().text(
            at,
            Align2::CENTER_CENTER,
            icon.codepoint().to_string(),
            FontId::new(14.0, FontFamily::Name("phosphor".into())),
            color,
        );
    };
    let slide = match row.target {
        MenuTarget::Heading => return,
        MenuTarget::Link(_) => return icon(Icon::ArrowSquareOut, pal.drawer_secondary),
        MenuTarget::Slide(slide) => slide,
    };
    if !row.open && !row.current {
        icon(Icon::Lock, pal.drawer_tertiary);
    } else if player.state().visited.contains(&slide.id) {
        icon(Icon::Check, accent_on(accent, pal.drawer_bg));
    } else if row.number.is_none()
        && let Some(number) = player.counted_position(&slide.id)
    {
        ui.painter().text(
            at,
            Align2::CENTER_CENTER,
            number.to_string(),
            super::look::font(ui.ctx(), 11.0, true),
            pal.drawer_tertiary,
        );
    }
}

/// One row's box with its indent, read from the side the course reads from.
struct Line {
    rect: Rect,
    indent: f32,
    rtl: bool,
}

impl Line {
    fn new(player: &Player<'_>, rect: Rect, level: u8) -> Self {
        Self {
            rect,
            indent: (f32::from(level) * INDENT).min(rect.width() * 0.4),
            rtl: player_is_rtl(player),
        }
    }

    /// The point `from_start` in from the side reading starts at.
    fn at(&self, from_start: f32) -> Pos2 {
        let x = if self.rtl {
            self.rect.right() - self.indent - from_start
        } else {
            self.rect.left() + self.indent + from_start
        };
        Pos2::new(x, self.rect.center().y)
    }

    fn mark(&self) -> Pos2 {
        self.at(12.0)
    }

    fn text(
        &self,
        ui: &Ui,
        from_start: f32,
        text: &str,
        font: FontId,
        color: Color32,
        resp: Option<&egui::Response>,
    ) {
        paint_truncated_text(
            ui.painter(),
            self.at(from_start),
            if self.rtl {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            },
            self.rtl,
            text,
            font,
            color,
            (self.rect.width() - self.indent - from_start - 8.0).max(0.0),
            resp,
        );
    }
}
