//! Power menu pixels: scrim, card, rows and the confirm step.

use super::{
    layout::Layout,
    menu::{ITEMS, Item, Menu, View},
};

use stilra_app::overlay::PointerPaint;
use stilra_ui::{
    Brush, IconKind,
    interact::State,
    widgets::{Button, Modal},
};

const CARD_RADIUS: i32 = 18;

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
    match menu.view {
        View::List => {
            brush.popover(layout.card(View::List), CARD_RADIUS, true);
            rows(brush, menu, layout, pointer);
        }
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
    let modal = layout.modal();
    modal.paint(brush, &format!("{}?", item.label()));
    Modal::paint_body(brush, item.warning(), modal.content(), 1);

    menu.confirm.paint_feedback(
        brush,
        modal.actions(),
        ["Cancel", item.label()],
        [pointer.amount(ITEMS.len()), pointer.amount(ITEMS.len() + 1)],
    );
}
