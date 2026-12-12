use super::{Rect, State, Tab, Tabs};
use crate::{Scale, Shapes, Text, Theme, Widgets};

#[test]
fn focused_tabs_leave_a_clear_gap_above_the_continuous_divider() {
    let mut text = Text::new("Inter", "monospace");
    let tabs = [
        (Rect::new(8, 8, 120, 32), "Devices"),
        (Rect::new(136, 8, 120, 32), "Applications"),
    ];
    let area = Rect::new(0, 0, 264, 48);
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = area.scaled(scale);
        for selected in 0..tabs.len() {
            let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                area,
                scale,
                |brush| {
                    Tabs::paint_strip(brush, &tabs, selected, true, |_| 0.);
                },
            );
            let column = scale.physical(tabs[selected].0.center().0) as usize;
            let pixel = |y: i32| pixels[y as usize * bounds.width as usize + column];
            let line = scale.physical_span(tabs[0].0.bottom() - 1, 1).0;
            assert_ne!(pixel(line), 0);
            assert!((line - scale.physical(2)..line).all(|y| pixel(y) == 0));
            assert_ne!(pixel(line - scale.physical(3)), 0);
        }
    }
}

#[test]
fn animated_pills_keep_focus_and_distinguish_hover_from_press() {
    let area = Rect::new(0, 0, 120, 44);
    let mut text = Text::new("Inter", "monospace");
    let theme = Theme::default();
    let mut render = |selection: Option<f32>, selected: bool, focus: bool, tint: f32| {
        let mut pixels = vec![0; (area.width * area.height) as usize];
        Widgets::new(&mut text, &theme, &mut Shapes::default()).draw(
            &mut pixels,
            area,
            Scale::from_units(120),
            |brush| {
                let mut tab = Tab::new(area.inset(8), "Processes").pointer_tint(tint);
                if let Some(amount) = selection {
                    tab = tab.selection_amount(amount);
                }
                tab.paint(
                    brush,
                    State {
                        selected,
                        focus,
                        ..State::default()
                    },
                );
            },
        );
        pixels
    };

    for focus in [false, true] {
        let idle = render(None, false, focus, 0.);
        let active = render(None, true, focus, 0.);
        let midway = render(Some(0.5), true, focus, 0.);
        assert!(idle == render(Some(0.), true, focus, 0.));
        assert!(active == render(Some(1.), true, focus, 0.));
        assert!(midway != idle && midway != active);
        assert!(active == render(Some(1.), true, focus, 0.65));
        assert!(active != render(Some(1.), true, focus, 1.));
    }
}
