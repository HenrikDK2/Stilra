use super::*;
use crate::{Scale, Shapes, Text, Theme, Widgets};

#[test]
fn choice_column_insets_preserve_full_row_feedback_and_trailing_icon() {
    let area = Rect::new(0, 0, 308, 36);
    let mut text = Text::new("Inter", "monospace");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let title = "A network name longer than the available width";
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = area.scaled(scale);
        let mut actual = vec![0; (bounds.width * bounds.height) as usize];
        let mut expected = actual.clone();
        let state = State {
            hover: true,
            focus: true,
            ..State::default()
        };
        widgets.draw(&mut actual, area, scale, |b| {
            Row::choice(area, title, 0)
                .highlight_active()
                .active(true)
                .leading_icon(Some(IconKind::Ethernet))
                .leading_insets(20, 48)
                .trailing_icon(Some(IconKind::ChevronRight))
                .reserve_right(80)
                .paint(b, state);
        });
        widgets.draw(&mut expected, area, scale, |b| {
            b.choice_surface(area);
            b.painter.hover(area, 10, &theme);
            b.painter.focus_ring(area, 10, &theme);
            b.painter.glyph(
                0,
                IconKind::Ethernet,
                Rect::new(8, 0, 24, 36),
                16,
                theme.text2,
            );
            b.painter.glyph(
                60,
                IconKind::ChevronRight,
                Rect::new(285, 0, 20, 36),
                17,
                theme.text2,
            );
            // The label ends before the 80px note, 24px icon and 3px right inset.
            b.label_left(
                title,
                Style::new(13, 500),
                Rect::from_edges(48, 0, 201, 36),
                theme.text1,
            );
        });
        assert!(actual == expected, "mismatched columns at scale {units}");
    }
}
