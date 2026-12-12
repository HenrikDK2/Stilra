use super::*;
use stilra_ui::{Scale, Shapes, Text, Theme, Widgets};

#[test]
fn resized_header_focus_covers_dividers_without_touching_label_or_sort_arrow() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    for width in [480, 690, 861, 960, 1120] {
        let mut app = App::new(crate::Size::new(width, 600));
        app.size_column(0, i32::MAX);
        for (i, heading) in app.layout.headings().into_iter().enumerate() {
            if heading.is_empty() {
                continue;
            }
            app.focus = Hit::Column(i);
            app.sort = i;
            for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
                let area = app.layout.header.scaled(scale);
                let mut pixels = vec![0; (area.width * area.height) as usize];
                widgets.draw(&mut pixels, app.layout.header, scale, |brush| {
                    headers(brush, &app, &app.layout)
                });
                let at = |x: i32, y: i32| pixels[((y - area.y) * area.width + x) as usize];
                let mid = scale.physical(heading.center().1);
                let context = format!("width {width}, {} at {scale:?}", HEADINGS[i]);
                for (boundary, direction) in [(heading.x, 1), (heading.right(), -1)] {
                    let edge = scale.physical(boundary);
                    assert_eq!(
                        at(edge, mid),
                        theme.focus.premultiplied_argb(),
                        "{context}: divider"
                    );
                    let inside = edge + direction * scale.physical(3);
                    for y in mid - scale.physical(7)..mid + scale.physical(7) {
                        assert_eq!(at(inside, y), at(0, y), "{context}: text margin");
                    }
                }
            }
        }
    }
}
