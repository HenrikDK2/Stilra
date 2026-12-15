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

#[test]
fn every_heading_starts_at_its_data_column_after_resizing() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let mut app = App::new(crate::DEFAULT_SIZE);
    app.size_column(0, -100);
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let area = app.layout.header.scaled(scale);
        let mut pixels = vec![0; (area.width * area.height) as usize];
        widgets.draw(&mut pixels, app.layout.header, scale, |brush| {
            headers(brush, &app, &app.layout)
        });
        for (i, column) in app.layout.columns.into_iter().enumerate() {
            if column.is_empty() {
                continue;
            }
            let edge = scale.physical(column.x);
            let strip = edge as usize..(edge + scale.physical(6)) as usize;
            let ink = pixels
                .chunks_exact(area.width as usize)
                .any(|line| line[strip.clone()].iter().any(|pixel| *pixel != line[0]));
            assert!(
                ink,
                "{} at {scale:?} is missing from its leading edge",
                HEADINGS[i]
            );
        }
    }
}

#[test]
fn both_partial_rows_are_painted_and_clickable_between_scroll_stops() {
    let mut app = crate::tests::fixture();
    app.resize(crate::Size::new(1000, 800));
    app.scroll.feed(|s| s.jump(33.));
    app.layout.scroll_px = app.scroll.offset();
    let layout = app.layout;
    let list = layout.list;
    assert_eq!(list.height, 464);
    assert_eq!(layout.row(11).intersection(list).height, 13);
    app.selection.insert(app.row(11).key);
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let area = list.scaled(scale);
        let mut pixels = vec![0; (area.width * area.height) as usize];
        widgets.draw(&mut pixels, list, scale, |brush| {
            paint(brush, &mut app, &layout);
        });
        let bottom_pixel = (area.height - 1) * area.width;
        assert_eq!(
            pixels[bottom_pixel as usize],
            theme.accent.premultiplied_argb()
        );
    }
    assert_eq!(app.hit(10, list.y), Hit::Row(0));
    assert_eq!(app.hit(10, list.bottom() - 1), Hit::Row(11));
    assert_eq!(app.hit(10, list.bottom()), Hit::None);
}
