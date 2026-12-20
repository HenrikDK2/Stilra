use super::*;
#[test]
fn paging_reaches_the_last_filter_without_covering_options() {
    let dropdown = Dropdown::new(Rect::new(20, 400, 150, 30), 65)
        .in_menu(Rect::new(0, 0, 500, 500))
        .paged();
    let mut focus = 0;
    for i in 0..=16 {
        let options: Vec<_> = dropdown.options(focus).collect();
        assert_eq!(options[0].0, i * 4);
        for (_, area) in dropdown.page_buttons(focus) {
            assert!(options.iter().all(|(_, row)| !area.intersects(*row)));
        }
        focus = dropdown.page(focus, 1);
    }
    assert_eq!(focus, 64);
    assert_eq!(dropdown.page(focus, -1), 60);
    assert_eq!(dropdown.page(0, -1), 0);
}

#[test]
fn both_page_arrows_render_at_multiple_scales_and_widths() {
    use crate::{Scale, Shapes, Text, Theme, Widgets};
    let mut text = Text::hermetic();
    let theme = Theme::default();
    for units in [120, 150, 180, 240] {
        let scale = Scale::from_units(units);
        for width in [90, 256] {
            let view = Rect::new(0, 0, width + 20, 200);
            let menu = Dropdown::new(Rect::new(10, 160, width, 30), 65)
                .in_menu(view)
                .paged();
            let physical = view.scaled(scale);
            let mut pixels = vec![0; (physical.width * physical.height) as usize];
            Widgets::new(&mut text, &theme, &mut Shapes::default()).draw(
                &mut pixels,
                view,
                scale,
                |brush| {
                    menu.paint_menu_feedback(
                        brush,
                        4,
                        |_| State::default(),
                        |_| "Long filter label",
                        |_| None,
                    );
                },
            );
            for (_, area) in menu.page_buttons(4) {
                let area = area.scaled(scale);
                let stride = physical.width as usize;
                let pixel = |x: i32, y: i32| pixels[y as usize * stride + x as usize];
                let background = pixel(area.x, area.center().1);
                assert_ne!(background, 0);
                assert!((area.y..area.bottom()).any(|y| pixel(area.center().0, y) != background));
            }
        }
    }
}
