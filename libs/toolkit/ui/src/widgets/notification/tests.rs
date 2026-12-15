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

#[test]
fn notification_dismiss_space_keeps_long_senders_clear_of_the_close_button() {
    let area = Rect::new(0, 0, 204, 76);
    let content = area.inset(12);
    let mut text = Text::new("Inter", "monospace");
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = area.scaled(scale);
        let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
        Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
            &mut pixels,
            area,
            scale,
            |brush| {
                NotificationCard::new(area, content)
                    .bare()
                    .dismiss_space(24)
                    .app("Shared workspace and document editor")
                    .title(&["A long title beside the dismiss button".to_owned()])
                    .paint(brush);
            },
        );
        let stride = bounds.width as usize;
        assert!(region_has_ink(&pixels, stride, content.scaled(scale)));
        let trailing = content.place(18, content.height, 1., 0.5).scaled(scale);
        assert!(!region_has_ink(&pixels, stride, trailing));
    }
}

#[test]
fn reply_focus_matches_the_shared_field_and_defaults_to_focused() {
    let area = Rect::new(0, 0, 320, 100);
    let field = Rect::new(12, 56, 296, 32);
    let edit = TextEdit::new("draft".into(), 0);
    let mut text = Text::new("Inter", "monospace");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut render = |focused: Option<bool>, standalone: bool| {
        let mut pixels = vec![0; 320 * 100];
        Widgets::new(&mut text, &theme, &mut shapes).draw(
            &mut pixels,
            area,
            Scale::default(),
            |brush| {
                let card = NotificationCard::new(area, area);
                if standalone {
                    card.paint(brush);
                    TextField::new(field).placeholder("Reply").paint(
                        brush,
                        &edit,
                        focused.unwrap(),
                    );
                } else if let Some(focused) = focused {
                    card.reply_with_focus(field, &edit, focused).paint(brush);
                } else {
                    card.reply(field, &edit).paint(brush);
                }
            },
        );
        pixels
    };

    let default = render(None, false);
    let unfocused = render(Some(false), false);
    assert!(default != unfocused);
    assert!(default == render(Some(true), true));
    assert!(unfocused == render(Some(false), true));
}
