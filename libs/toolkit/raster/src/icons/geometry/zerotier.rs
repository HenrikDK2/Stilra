use crate::Path;

/// Monochrome ZeroTier mark, drawn on the shared grid using the proportions
/// of www.zerotier.com's ZeroTier-Gold-and-Black-Logo-Filled-Inverted.svg.
pub(super) fn build(solid: &mut Path) {
    solid.rounded_rect(1.6, 1.6, 20.8, 20.8, [5.; 4]);

    // Wind the T and ring opposite the tile to cut through to the background.
    solid.move_to(5.6, 4.8);
    solid.cubic_to(4.53, 4.8, 4.53, 6.4, 5.6, 6.4);
    solid.line_to(11.2, 6.4);
    solid.line_to(11.2, 8.88);
    solid.cubic_to(6.93, 9.75, 6.93, 15.85, 11.2, 16.72);
    solid.line_to(11.2, 19.2);
    solid.cubic_to(11.2, 20.27, 12.8, 20.27, 12.8, 19.2);
    solid.line_to(12.8, 16.72);
    solid.cubic_to(17.07, 15.85, 17.07, 9.75, 12.8, 8.88);
    solid.line_to(12.8, 6.4);
    solid.line_to(18.4, 6.4);
    solid.cubic_to(19.47, 6.4, 19.47, 4.8, 18.4, 4.8);
    solid.close();

    solid.circle(12., 12.8, 2.4);
}

#[test]
fn zerotier_keeps_its_cutout_and_center_at_rail_sizes() {
    use crate::{Canvas, Color, Icon, IconKind, Rect};

    for size in [20, 23, 40] {
        let render = |kind| {
            let rect = Rect::new(0, 0, size, size);
            let mut pixels = vec![0; (size * size) as usize];
            let mut canvas = Canvas::in_region(&mut pixels, rect, size as usize);
            Icon::draw(&mut canvas, kind, rect, Color(u32::MAX));
            pixels
        };
        let mark = render(IconKind::ZeroTier);
        assert!(mark != render(IconKind::Vpn));
        let middle = |row| mark[(row * size + size / 2) as usize] >> 24;
        assert!(middle(size / 4) < 128);
        assert!(middle(size / 2) > 200);
    }
}
