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

/// Fills keep their corners only. Every size around the point where a side gets a middle, and
/// radii that do not fit, look like the whole coverage blended at once.
#[test]
fn filled_corners_and_middle_match_full_path_coverage() {
    let bounds = Rect::new(-7, 5, 90, 70);
    let count = (bounds.width * bounds.height) as usize;
    let clips = [bounds, Rect::new(-3, 9, 50, 31), Rect::new(30, 20, 9, 2)];
    let sides = [1, 2, 7, 16, 17, 18, 19, 20, 33, 40, 63, 90];

    for (w, h) in sides
        .iter()
        .flat_map(|&w| sides.map(|h| (w, h.min(bounds.height))))
    {
        for radius in [1, 3, 8, 9, 20, 64] {
            let rect = Rect::new(-7, 5, w, h);
            let mut shapes = Shapes::default();
            for (clip, alpha) in clips.into_iter().zip([255, 128, 1]) {
                let color = Rgba::from_u32(0x2357ab00 | alpha);
                let mut expected = vec![0x90604020; count];
                let mut actual = expected.clone();
                let mask = shapes.rounded(w, h, radius, 0);
                let mut canvas = Canvas::in_region(&mut expected, bounds.into(), 90);
                canvas.set_clip(clip.into());
                canvas.composite(&mask, rect.x, rect.y, color.into());
                Painter::in_region(&mut actual, bounds, 1, &mut shapes)
                    .with_clip(clip)
                    .fill(rect, radius, color);
                assert!(actual == expected, "{rect:?} {clip:?} {radius} {alpha}");
            }
        }
    }
}

#[test]
fn a_fill_keeps_only_corner_pixels() {
    let mut shapes = Shapes::default();
    let mut pixels = vec![0; 1024 * 256];
    let mut painter = Painter::new(&mut pixels, (1024, 256), 1, &mut shapes);
    painter.fill(Rect::new(0, 0, 1024, 256), 8, Rgba::opaque(1, 2, 3));
    painter.fill(Rect::new(0, 0, 100, 16), 8, Rgba::opaque(1, 2, 3));
    assert_eq!(shapes.mask_bytes(), 18 * 18 + 18 * 16);
}

#[test]
fn ring_corners_and_edges_match_full_path_coverage() {
    for scale in [Scale::ONE, Scale::from_units(150), Scale::from_integer(2)] {
        for (w, h, radius, width) in [
            (115, 33, 8, 1),
            (33, 113, 7, 3),
            (82, 61, 0, 2),
            (88, 39, 2, 4),
            (31, 24, 10, 1),
            (22, 22, 10, 2),
        ] {
            let area = Rect::new(-7, 5, w, h);
            let bounds = area.scaled(scale);
            let (w, h) = (bounds.width, bounds.height);
            let r = scale.physical(radius);
            let d = scale.physical(width);
            let mut path = Path::new();
            path.rounded_rect(0., 0., w as f32, h as f32, [r as f32; 4]);
            path.rounded_rect(
                d as f32,
                d as f32,
                (w - 2 * d) as f32,
                (h - 2 * d) as f32,
                [(r - d).max(0) as f32; 4],
            );
            let mut mask = Mask::new(w as usize, h as usize);
            mask.fill(&path, FillRule::EvenOdd);
            let mut shapes = Shapes::default();
            for clip in [
                area,
                area.inset(1),
                Rect::new(-6, 8, 13, 30),
                Rect::new(4, 5, 5, 4),
            ] {
                for alpha in [1, 128, 255] {
                    let color = Rgba::from_u32(0x2357ab00 | alpha);
                    let mut expected = vec![0x90604020; (w * h) as usize];
                    let mut actual = expected.clone();
                    let mut canvas = Canvas::in_region(&mut expected, bounds.into(), w as usize);
                    canvas.set_clip(clip.scaled(scale).into());
                    canvas.composite(&mask, bounds.x, bounds.y, color.into());
                    Painter::in_region(&mut actual, area, scale, &mut shapes)
                        .with_clip(clip)
                        .ring(area, radius, width, color);
                    assert!(actual == expected, "{area:?} {clip:?} {r} {d} {alpha}");
                }
            }
        }
    }
}

#[test]
fn wide_rings_keep_only_corner_pixels() {
    let mut shapes = Shapes::default();
    let mut pixels = vec![0; 1024 * 256];
    let mut painter = Painter::new(&mut pixels, (1024, 256), 1, &mut shapes);
    for width in 1000..1024 {
        painter.ring(Rect::new(0, 0, width, 256), 8, 1, Rgba::opaque(1, 2, 3));
    }
    assert_eq!(shapes.mask_bytes(), 24 * 18 * 18);
}

#[test]
fn ring_edges_respect_the_logical_area_of_a_padded_buffer() {
    let mut shapes = Shapes::default();
    let mut pixels = vec![0; 128 * 64];
    Painter::in_buffer(&mut pixels, (100, 40), (128, 64), Scale::ONE, &mut shapes).ring(
        Rect::new(0, 0, 124, 54),
        5,
        2,
        Rgba::opaque(1, 2, 3),
    );
    assert_ne!(pixels[20], 0);
    for (y, row) in pixels.as_chunks::<128>().0.iter().enumerate() {
        let start = if y < 40 { 100 } else { 0 };
        assert!(row[start..].iter().all(|&pixel| pixel == 0));
    }
}
