use super::*;
use crate::{Scale, Shapes, Theme, Widgets};

fn paint(row: DeviceRow<'_>, text: &mut Text, state: State) -> (Rect, Vec<u32>) {
    let rect = row.rect;
    let mut pixels = vec![0; (rect.width * rect.height) as usize];
    let target = Widgets::new(text, &Theme::default(), &mut Shapes::default()).draw(
        &mut pixels,
        rect,
        Scale::ONE,
        |brush| row.paint(brush, state, state),
    );
    (target, pixels)
}

#[test]
fn the_address_is_the_only_copy_target_and_stays_clear_of_the_chevron() {
    let mut text = Text::new("Inter", "monospace");
    for width in [284, 364] {
        let rect = Rect::new(0, 0, width, 36);
        let row = DeviceRow::new(rect, "ANNS-PC", 0).source("NetBIOS");
        assert!(row.address(None).target(&mut text).is_empty());
        let row = row.address(Some("10.147.17.40"));
        let target = row.target(&mut text);
        assert_eq!(target.right(), rect.right() - CHEVRON);
        assert_eq!(target.height, 28);
        assert!(target.x > rect.width / 3, "the name keeps the left");
        let (painted, _) = paint(row, &mut text, State::default());
        assert_eq!(painted, target);
    }
}

#[test]
fn an_unknown_address_offers_no_copy_and_empty_text_counts_as_unknown() {
    let mut text = Text::new("Inter", "monospace");
    let rect = Rect::new(0, 0, 308, 36);
    for address in [None, Some("")] {
        let row = DeviceRow::new(rect, "4a2f9c", 3).address(address);
        assert!(row.target(&mut text).is_empty());
        let (target, pixels) = paint(row, &mut text, State::default());
        assert!(target.is_empty());
        assert!(
            pixels.iter().any(|&pixel| pixel != 0),
            "IP unknown is drawn"
        );
    }
}

#[test]
fn presence_dots_differ_and_a_long_name_still_paints_its_source() {
    let mut text = Text::new("Inter", "monospace");
    let rect = Rect::new(0, 0, 308, 36);
    let render = |presence, name, source, text: &mut Text| {
        let row = DeviceRow::new(rect, name, 0)
            .source(source)
            .address(Some("10.147.17.5"))
            .presence(presence);
        paint(row, text, State::default()).1
    };
    let online = render(Presence::Online, "Studio PC", "Directory", &mut text);
    let down = render(Presence::Unreachable, "Studio PC", "Directory", &mut text);
    let unknown = render(Presence::Unknown, "Studio PC", "Directory", &mut text);
    assert_ne!(online, down);
    assert_ne!(online, unknown);
    assert_ne!(down, unknown);
    let long = "A very long device name that cannot possibly fit in the row";
    let with = render(Presence::Online, long, "Bonjour", &mut text);
    let without = render(Presence::Online, long, "", &mut text);
    assert_ne!(with, without);
}
