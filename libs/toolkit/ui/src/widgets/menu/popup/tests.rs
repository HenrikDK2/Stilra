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

#[test]
fn section_rules_are_one_device_pixel_at_every_row_origin() {
    use crate::{Shapes, Theme, Widgets};

    let mut text = Text::new("Inter", "monospace");
    let bounds = Rect::new(0, 0, 40, 24);
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let width = bounds.scaled(scale).width as usize;
        let mut pixels = vec![0; width * bounds.scaled(scale).height as usize];
        for y in 1..=20 {
            pixels.fill(0);
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                bounds,
                scale,
                |brush| separator(brush, bounds, y),
            );
            let rule = Rect::new(4, y, 32, 1).scaled(scale);
            let ink = pixels.iter().filter(|&&pixel| pixel != 0).count();
            assert_eq!(ink, rule.width as usize, "scale {units}, origin {y}");
            assert_ne!(pixels[rule.y as usize * width + rule.x as usize], 0);
        }
    }
}
