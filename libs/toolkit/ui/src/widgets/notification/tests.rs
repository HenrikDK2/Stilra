use super::*;
use crate::{Scale, Shapes, Theme, Widgets};
use std::cell::Cell;

fn region_has_ink(pixels: &[u32], stride: usize, rect: Rect) -> bool {
    (rect.y..rect.bottom()).any(|y| {
        let row = y as usize * stride;
        (rect.x..rect.right()).any(|x| pixels[row + x as usize] != 0)
    })
}

#[test]
fn notification_card_art_image_and_app_icon_invoke_callbacks() {
    let area = Rect::new(0, 0, 320, 100);
    let content = Rect::new(64, 12, 220, 76);
    let slot = Rect::new(12, 14, 40, 40);
    let mut pixels = vec![0u32; (area.width * area.height) as usize];
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut text = Text::new("Inter", "monospace");

    let image_slot = Cell::new(None);
    let app_icon_slot = Cell::new(None);

    Widgets::new(&mut text, &theme, &mut shapes).draw(
        &mut pixels,
        area,
        Scale::default(),
        |brush| {
            let paint_image = |_brush: &mut Brush, rect: Rect, radius: i32| {
                image_slot.set(Some((rect, radius)));
            };

            NotificationCard::new(area, content)
                .app("Mail")
                .title(&["New message".to_owned()])
                .art(slot, Art::Image(&paint_image))
                .paint(brush);

            let mut paint_app = |_brush: &mut Brush, rect: Rect, radius: i32| {
                app_icon_slot.set(Some((rect, radius)));
            };

            NotificationCard::new(area, content)
                .app("Mail")
                .title(&["New message".to_owned()])
                .art(slot, Art::AppIcon(&mut paint_app))
                .paint(brush);
        },
    );

    assert_eq!(image_slot.get(), Some((slot, ART_RADIUS)));
    assert_eq!(app_icon_slot.get(), Some((slot, ART_RADIUS)));
}

#[test]
fn notification_card_no_art_renders_inline_bell_glyph_beside_app_name() {
    let area = Rect::new(0, 0, 320, 100);
    let content = Rect::new(16, 12, 268, 76);
    let mut pixels = vec![0u32; (area.width * area.height) as usize];
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut text = Text::new("Inter", "monospace");

    Widgets::new(&mut text, &theme, &mut shapes).draw(
        &mut pixels,
        area,
        Scale::default(),
        |brush| {
            NotificationCard::new(area, content)
                .bare()
                .app("System")
                .title(&["Notice".to_owned()])
                .inline_glyph(1, IconKind::Bell)
                .paint(brush);
        },
    );

    let glyph_box = Rect::new(content.x, content.y, INLINE_GLYPH, APP.line());
    assert!(
        region_has_ink(&pixels, area.width as usize, glyph_box),
        "expected inline bell glyph pixels inside {glyph_box:?}"
    );
}

#[test]
fn notification_source_does_not_advertise_the_delivery_tool() {
    let source = |name| {
        NotificationCard::new(Rect::default(), Rect::default())
            .app(name)
            .app
    };
    assert_eq!(source("notify-send"), "Notification");
    assert_eq!(source("Stilra"), "Stilra");
    assert_eq!(source("Mail"), "Mail");
    assert_eq!(source(""), "");
}
