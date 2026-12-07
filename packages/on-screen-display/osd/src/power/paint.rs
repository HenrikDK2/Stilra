//! Power menu pixels: scrim, card, rows and the confirm step.

use super::{
    layout::Layout,
    menu::{ITEMS, Item, Menu, View},
};

use stilra_app::overlay::PointerPaint;
use stilra_ui::{Brush, IconKind, Rect, interact::State, text::Style, widgets::Button};

const CARD_RADIUS: i32 = 18;
const TITLE: Style = Style::new(18, 650);
const WARNING: Style = Style::new(13, 400);

fn icon(item: Item) -> IconKind {
    match item {
        Item::Lock => IconKind::Lock,
        Item::Logout => IconKind::Logout,
        Item::Suspend => IconKind::Moon,
        Item::Reboot => IconKind::Restart,
        Item::PowerOff => IconKind::Power,
    }
}

pub fn paint(menu: &Menu, brush: &mut Brush, layout: &Layout, pointer: PointerPaint<'_>) {
    let card = layout.card(menu.view);
    brush.popover(card, CARD_RADIUS, true);

    match menu.view {
        View::List => rows(brush, menu, layout, pointer),
        View::Confirm(item) => confirm(brush, item, menu, layout, pointer),
    }
}

fn rows(brush: &mut Brush, menu: &Menu, layout: &Layout, pointer: PointerPaint<'_>) {
    for (index, item) in ITEMS.iter().enumerate() {
        Button::leading_icon(layout.row(index), item.label(), icon(*item), index)
            .pointer_tint(pointer.amount(index))
            .paint(
                brush,
                State {
                    focus: menu.focus == index,
                    ..State::default()
                },
            );
    }
}

fn confirm(brush: &mut Brush, item: Item, menu: &Menu, layout: &Layout, pointer: PointerPaint<'_>) {
    let message = layout.message(menu.view);
    let title = Rect::new(message.x, message.y, message.width, 32);
    let warning = Rect::new(message.x, message.y + 40, message.width, 24);
    let question = format!("{}?", item.label());
    let (text1, text2) = (brush.theme.text1, brush.theme.text2);

    brush.label_ellipsized(&question, TITLE, title, text1);
    brush.label_ellipsized(item.warning(), WARNING, warning, text2);

    menu.confirm.paint_feedback(
        brush,
        layout.footer(menu.view),
        ["Cancel", item.label()],
        [pointer.amount(ITEMS.len()), pointer.amount(ITEMS.len() + 1)],
    );
}
