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

    let mut text = Text::hermetic();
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

#[test]
fn embedded_popup_and_measured_popup_share_rows_and_focus() {
    use crate::widgets::MenuAction;
    let rows = [
        PopupItem::heading("2 selected"),
        PopupItem::new("Details").section(),
        PopupItem::new("Priority").submenu_left().section(),
    ];
    let mut text = Text::hermetic();
    let (width, height) = Menu::popup_size(&mut text, Scale::ONE, rows.len(), |i| rows[i]);
    assert_eq!(height, Menu::popup_height(&rows));
    let area = Rect::new(0, 0, width, height);
    let mut menu = Menu::popup();
    assert_eq!(menu.shown_focus(rows.len(), &|i| rows[i]), Some(1));
    let priority = menu.popup_row(area, 2, |i| rows[i]);
    assert_eq!(priority.bottom(), area.bottom() - Menu::POPUP_ROW_INSET);
    menu.hover_popup(area, Some(priority.center()), rows.len(), |i| rows[i]);
    assert_eq!(
        menu.key_popup(area, stilra_input::keys::KEY_RIGHT, rows.len(), |i| rows[i]),
        MenuAction::Activate(2)
    );
}

#[test]
fn only_frosted_popup_surfaces_request_rounded_backdrop_blur() {
    use crate::{Shapes, Theme, Widgets};

    let mut text = Text::hermetic();
    let area = Rect::new(0, 0, 112, 56);
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let bounds = area.scaled(scale);
        let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
        for (separate, supported, enabled, alpha) in [
            (true, true, true, 235),
            (true, true, true, 128),
            (true, true, true, 255),
            (true, false, true, 235),
            (true, true, false, 235),
            (false, true, true, 235),
        ] {
            let mut theme = Theme {
                frost: enabled,
                ..Theme::default()
            };
            theme.shadow.alpha = 0;
            theme.popover.alpha = alpha;
            let mut shapes = Shapes::default();
            let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
            widgets.begin_frost(supported);
            let menu = Menu::popup();
            let menu = if separate { menu.frosted() } else { menu };
            pixels.fill(0);
            widgets.draw(&mut pixels, area, scale, |brush| {
                menu.popup_surface(brush, area)
            });
            let (x, y) = bounds.center();
            let actual = pixels[(y * bounds.width + x) as usize] >> 24;
            if separate && supported && enabled && alpha < 255 {
                assert_eq!(widgets.frost_shapes(), &[(area.inset(SHADOW), RADIUS)]);
                assert_eq!(actual, u32::from(alpha));
            } else {
                assert!(widgets.frost_shapes().is_empty());
                assert_eq!(actual, 255);
            }
        }
    }
}

#[test]
fn shifted_popup_row_paints_danger_wash_and_keycap_pill() {
    use crate::{Shapes, Theme, Widgets};

    let mut text = Text::hermetic();
    let theme = Theme::default();
    let row = Rect::new(0, 0, 260, ROW_HEIGHT);
    let mut normal_px = vec![0u32; (row.width * row.height) as usize];
    let mut shifted_px = vec![0u32; (row.width * row.height) as usize];
    let mut shifted_hover_px = vec![0u32; (row.width * row.height) as usize];

    let normal = PopupItem::new("Delete permanently")
        .destructive()
        .shortcut("Shift+Delete");
    let shifted = normal.shifted(true);

    let mut render = |buf: &mut [u32], item: PopupItem<'_>, tint: f32| {
        let mut shapes = Shapes::default();
        Widgets::new(&mut text, &theme, &mut shapes).draw(buf, row, Scale::ONE, |brush| {
            draw_row(
                brush,
                row,
                item,
                tint,
                false,
                #[cfg(feature = "icons")]
                None,
            );
        });
    };

    render(&mut normal_px, normal, 0.0);
    render(&mut shifted_px, shifted, 0.0);
    render(&mut shifted_hover_px, shifted, 1.0);

    // Top-left inside rounded row has no fill on normal row at rest, but has danger wash when shifted.
    let sample = (4 * row.width + 6) as usize;
    assert_eq!(normal_px[sample], 0);
    assert_ne!(shifted_px[sample], 0);
    // Hovering a shifted row intensifies the wash alpha.
    assert!((shifted_hover_px[sample] >> 24) > (shifted_px[sample] >> 24));
    // Overall pixel buffer differs because of the danger wash and shortcut keycap pill.
    assert_ne!(normal_px, shifted_px);
}

#[test]
fn enter_keypad_enter_and_space_activate_every_menu_and_dialog() {
    use crate::widgets::{ConfirmDialog, Decision, MenuAction, MenuItem};
    use stilra_input::keys::{KEY_ENTER, KEY_KEYPAD_ENTER, KEY_SPACE};

    let area = Rect::new(0, 0, 200, 100);
    let row = |_| PopupItem::new("Open");

    for key in [KEY_ENTER, KEY_KEYPAD_ENTER, KEY_SPACE] {
        let chosen = MenuAction::Activate(0);
        assert_eq!(Menu::default().key(key, &[MenuItem::Row("Open")]), chosen);
        assert_eq!(Menu::default().key_action(key, 1, |_| true), chosen);
        assert_eq!(Menu::popup().key_popup(area, key, 1, row), chosen);
        let disabled = |index| PopupItem {
            enabled: false,
            ..row(index)
        };
        assert_eq!(
            Menu::popup().key_popup(area, key, 1, disabled),
            MenuAction::Keep
        );
        assert_eq!(ConfirmDialog::new().key(key), Some(Decision::Cancel));
    }
}
