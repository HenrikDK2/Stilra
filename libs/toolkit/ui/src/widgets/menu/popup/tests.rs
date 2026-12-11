use super::*;

fn items(index: usize) -> PopupItem<'static> {
    match index {
        2 => PopupItem::separator(),
        0 => PopupItem::new("Files"),
        1 => PopupItem::new("New window"),
        _ => PopupItem::new("Unpin"),
    }
}

#[test]
fn a_separator_under_the_pointer_highlights_no_row() {
    let area = Rect::new(0, 0, 200, 200);
    let mut menu = Menu::popup();
    let unpin = menu.popup_row(area, 3, items);
    let on_separator = (unpin.x + 10, unpin.y - 4);

    // Opened by pointer, away from the rows: the first row carries keyboard focus.
    assert_eq!(menu.shown_focus(4, &items), Some(0));

    menu.hover_popup(area, Some((unpin.x + 10, unpin.y + 4)), 4, items);
    assert_eq!(menu.hovered_action(), Some(3));

    assert!(menu.hover_popup(area, Some(on_separator), 4, items));
    assert_eq!(menu.hovered_action(), None);
    assert_eq!(menu.shown_focus(4, &items), None);

    // Leaving the menu shows the row last chosen, where keys continue.
    menu.hover_popup(area, None, 4, items);
    assert_eq!(menu.shown_focus(4, &items), Some(3));
}
