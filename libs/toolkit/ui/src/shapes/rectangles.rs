use super::*;
use crate::{Painter, Rgba, Scale};
use stilra_raster::{Canvas, Color};

#[test]
fn full_coverage_matches_clipped_masks_with_padding() {
    let bounds = Rect::new(-7, 5, 65, 17);
    let stride = 71;
    let mut shapes = Shapes::default();
    for rect in [
        bounds,
        Rect::new(-19, -10, 100, 53),
        Rect::new(0, 7, 1, 1),
        Rect::new(-4, 8, 33, 5),
        Rect::new(58, 5, 10, 17),
        Rect::new(1, 5, 0, 2),
    ] {
        let mask = shapes.rounded(rect.width, rect.height, 0, 0);
        for clip in [bounds, Rect::new(-2, 3, 32, 19), Rect::default()] {
            for color in [0, 0x01010000, 0x80404020, 0xff347821, 0x11223344] {
                let mut expected: Vec<u32> = (0..stride * 17)
                    .map(|i| (i as u32).wrapping_mul(1234567))
                    .collect();
                let mut result = expected.clone();
                let mut canvas = Canvas::in_region(&mut expected, bounds.into(), stride);
                canvas.set_clip(clip.into());
                canvas.composite(&mask, rect.x, rect.y, Color(color));
                let mut canvas = Canvas::in_region(&mut result, bounds.into(), stride);
                canvas.set_clip(clip.into());
                canvas.fill_rect(rect.into(), Color(color));
                assert!(expected == result, "{rect:?} {clip:?} {color:x}");
            }
        }
    }
}

#[test]
fn glass_keeps_pixels_and_logical_frost_without_caching_rectangles() {
    let region = Rect::new(-3, 5, 35, 18);
    let area = Rect::new(-5, 3, 40, 24);
    let clip = Rect::new(0, 4, 23, 12);
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let bounds = region.scaled(scale);
        let rect = area.scaled(scale);
        for (supported, enabled) in [(false, true), (true, false), (true, true)] {
            for alpha in [0, 1, 128, 254, 255] {
                let mut shapes = Shapes::default();
                shapes.begin_frost(supported);
                let mut pixels = vec![0x90604020; (bounds.width * bounds.height) as usize];
                let mut expected = pixels.clone();
                let mut color = Rgba::from_u32(0x2357ab00 | alpha);
                Painter::in_region(&mut pixels, region, scale, &mut shapes)
                    .with_clip(clip)
                    .glass(area, 0, color, enabled, false);
                assert!(shapes.masks.is_empty());
                if supported && enabled && alpha < 255 {
                    assert_eq!(shapes.frost_shapes(), &[(area, 0)]);
                } else {
                    assert!(shapes.frost_shapes().is_empty());
                    color.alpha = 255;
                }
                let mask = shapes.rounded(rect.width, rect.height, 0, 0);
                let mut canvas =
                    Canvas::in_region(&mut expected, bounds.into(), bounds.width as usize);
                canvas.set_clip(clip.scaled(scale).into());
                canvas.composite(&mask, rect.x, rect.y, color.into());
                assert!(pixels == expected);
            }
        }
    }
}
