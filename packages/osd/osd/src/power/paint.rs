//! Power menu pixels: scrim, card, rows and the confirm step.

use super::{
    layout::Layout,
    menu::{CANCEL, CONFIRM, ITEMS, Item, Menu, View},
};

use stilra_ui::{
    Brush, IconKind, Painter, Rect, Rgba, Text, Theme,
    interact::State,
    text::Style,
    widgets::{Button, Kind},
};

const CARD_RADIUS: i32 = 18;
const ICON_SIZE: i32 = 20;
const ICON_INSET: i32 = 14;
const LABEL_INSET: i32 = 52;
const ROW_LABEL: Style = Style::new(15, 500);
const TITLE: Style = Style::new(18, 650);
const WARNING: Style = Style::new(13, 400);

/// Dimming behind the card.
const SCRIM: Rgba = Rgba::from_u32(0x0000_0066);

fn icon(item: Item) -> IconKind {
    match item {
        Item::Lock => IconKind::Lock,
        Item::Logout => IconKind::Logout,
        Item::Suspend => IconKind::Moon,
        Item::Reboot => IconKind::Restart,
        Item::PowerOff => IconKind::Power,
    }
}

fn highlighted(on: bool) -> State {
    State {
        hover: on,
        focus: on,
        ..State::default()
    }
}

pub fn paint(painter: &mut Painter, text: &mut Text, theme: &Theme, menu: &Menu, layout: &Layout) {
    painter.fill(layout.window(), 0, SCRIM);

    let card = layout.card(menu.view);
    painter.fill(card, CARD_RADIUS, theme.popover);
    painter.ring(card, CARD_RADIUS, 1, theme.border);

    let mut brush = Brush::new(painter, text, theme);

    match menu.view {
        View::List => rows(&mut brush, menu, layout),
        View::Confirm(item) => confirm(&mut brush, item, menu, layout),
    }
}

fn rows(brush: &mut Brush, menu: &Menu, layout: &Layout) {
    for (index, item) in ITEMS.iter().enumerate() {
        let rect = layout.row(index);
        let state = highlighted(menu.focus == index);
        let tile = Button::tile(rect, brush.theme.card);
        tile.backdrop(brush, state);
        tile.hover(brush, state);

        let glyph = Rect::new(rect.x + ICON_INSET, rect.y, ICON_SIZE, rect.height);
        let color = brush.theme.text1;
        brush
            .painter
            .glyph(index, icon(*item), glyph, ICON_SIZE, color);

        let label = Rect::new(
            rect.x + LABEL_INSET,
            rect.y,
            rect.width - LABEL_INSET - ICON_INSET,
            rect.height,
        );
        brush
            .painter
            .label_left(brush.text, item.label(), ROW_LABEL, label, color);

        tile.focus(brush, state);
    }
}

fn confirm(brush: &mut Brush, item: Item, menu: &Menu, layout: &Layout) {
    let message = layout.message(menu.view);
    let title = Rect::new(message.x, message.y, message.width, 32);
    let warning = Rect::new(message.x, message.y + 40, message.width, 24);
    let question = format!("{}?", item.label());
    let (text1, text2) = (brush.theme.text1, brush.theme.text2);

    brush
        .painter
        .label_ellipsized(brush.text, &question, TITLE, title, text1);
    brush
        .painter
        .label_ellipsized(brush.text, item.warning(), WARNING, warning, text2);

    let cancel = Button::new(layout.button(CANCEL, menu.view), "Cancel");
    let danger = brush.theme.danger;
    let accept = Button::new(layout.button(CONFIRM, menu.view), item.label())
        .kind(Kind::Plain)
        .fill(danger);

    cancel.paint(brush, highlighted(menu.focus == CANCEL));
    accept.paint(brush, highlighted(menu.focus == CONFIRM));
}
