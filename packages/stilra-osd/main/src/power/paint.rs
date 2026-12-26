//! Power menu pixels: scrim, card, rows and the confirm step.

use super::{
    layout::Layout,
    menu::{ITEMS, Item, Menu, View},
};

use stilra_app::overlay::PointerPaint;
use stilra_ui::{
    Brush, IconKind,
    widgets::{Menu as Rows, Modal, PopupItem},
};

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
        View::List => rows(brush, menu, layout, pointer),
        View::Confirm(item) => confirm(brush, item, menu, layout, pointer),
    }
}

fn rows(brush: &mut Brush, menu: &Menu, layout: &Layout, pointer: PointerPaint<'_>) {
    let tints: [f32; ITEMS.len()] = std::array::from_fn(|index| pointer.amount(index));
    let mut rows = Rows::popup().quiet_focus();

    // The pointer takes the highlight; the focus row shows while it rests.
    if let Some(index) = menu.visible_focus(tints) {
        rows.set_focus(index);
    }

    rows.popup_tints(tints);
    rows.paint_popup(brush, layout.card(View::List), None, ITEMS.len(), |index| {
        let item = ITEMS[index];
        PopupItem::new(item.label()).symbol(icon(item))
    });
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
