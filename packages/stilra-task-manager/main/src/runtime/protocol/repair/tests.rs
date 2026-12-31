#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::{App, Size, paint};
use stilra_app::ui::{Scale, Shapes, Text, Theme, Widgets};

#[test]
fn strips_cover_the_window_once_and_cut_between_rows() {
    let mut app = crate::tests::fixture();

    for size in [
        Size::new(480, 380),
        Size::new(1120, 776),
        Size::new(2536, 1376),
    ] {
        app.resize(size);

        for scroll in [0, 7, app.layout.row_h - 1] {
            app.layout.scroll_px = scroll;
            let layout = app.layout;
            let mut end = 0;

            for strip in strips(&layout, layout.bounds, false) {
                assert_eq!((strip.x, strip.y), (0, end));
                assert_eq!(strip.width, layout.bounds.width);
                assert!(strip.height <= layout.list.y + layout.row_h + layout.footer.height);
                end = strip.bottom();
                let in_list = end > layout.list.y && end < layout.list.bottom();
                assert!(!in_list || (end - layout.list.y + scroll) % layout.row_h == 0);
            }

            assert_eq!(end, layout.bounds.bottom());
            assert_eq!(strips(&layout, layout.bounds, true).count(), 1);
            let band = Rect::new(0, layout.list.y + 5, layout.bounds.width, 40);
            let area: i32 = strips(&layout, band, false).map(|strip| strip.height).sum();
            assert_eq!(area, 40);
        }
    }
}

/// Strips together show what one paint of the window shows, also below a tooltip, a menu and
/// a dialog that lie in more than one of them.
#[test]
fn strips_show_the_whole_window() {
    let theme = Theme::default();
    let mut text = Text::hermetic();

    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let mut app = crate::tests::fixture();
        app.filter = 1;
        for process in &mut app.snapshot.processes {
            process.name = "Long application name ".repeat(9);
        }
        app.rebuild(true);
        app.resize(Size::new(481, 700));
        app.layout.scroll_px = 7;
        let last = app.scroll.visible().last().unwrap();
        let mut tips = 0;

        for row in 0..=last {
            app.hover = Hit::Row(row);
            tips += usize::from(compare(&mut app, &mut text, &theme, scale));
        }

        app.hover = Hit::None;
        app.select(0, stilra_app::keymap::NONE);
        app.open_menu(1, 60, app.layout.list.y + 20);
        assert!(app.menu.is_some());
        compare(&mut app, &mut text, &theme, scale);
        app.menu = None;
        app.popup_action(Hit::Details);
        assert!(app.dialog.is_some());
        compare(&mut app, &mut text, &theme, scale);

        assert!(tips > 2, "{units}: {tips} rows with a tooltip");
    }
}

fn compare(app: &mut App, text: &mut Text, theme: &Theme, scale: Scale) -> bool {
    let layout = app.layout;
    let mut shapes = Shapes::default();
    let mut widgets = Widgets::new(text, theme, &mut shapes);
    let mut draw = |area: Rect| {
        let physical = area.scaled(scale);
        let mut pixels = vec![0; (physical.width * physical.height) as usize];
        let tip = paint::frame(&mut widgets, &mut pixels, area, scale, app);
        (tip, pixels)
    };
    let (tip, whole) = draw(layout.bounds);
    let mut cut = Vec::new();

    for strip in strips(&layout, layout.bounds, false) {
        let (part, pixels) = draw(strip);
        assert_eq!(part, tip, "{strip:?}");
        cut.extend(pixels);
    }

    assert!(cut == whole, "{:?} {scale:?}", app.hover);
    !tip.is_empty()
}
