use super::*;

fn previous(columns: &Mask, rows: &mut Mask, fade: bool) {
    for (x, column) in columns.pixels.chunks_exact(columns.width).enumerate() {
        for (row, &coverage) in rows.pixels.chunks_exact_mut(rows.width).zip(column) {
            row[x] = coverage;
        }
    }
    if fade {
        let height = rows.height as f32;
        for (index, row) in rows.pixels.chunks_mut(rows.width).enumerate() {
            let amount = (height - index as f32) / height;
            for coverage in row {
                *coverage = (*coverage as f32 * amount) as u8;
            }
        }
    }
}

fn masks(width: usize, height: usize) -> (Mask, Mask) {
    let mut columns = Mask::new(height, width);
    for (i, coverage) in columns.pixels.iter_mut().enumerate() {
        *coverage = ((i / height) * 197 + (i % height) * 97) as u8;
    }
    (columns, Mask::new(width, height))
}

#[test]
fn both_layers_match_original_coverage_byte_for_byte() {
    for width in [1, 7, 8, 9, 15, 16, 17, 255, 256, 257, 470, 471, 472, 1208] {
        for height in [1, 18, 22, 38, 48, 55, 56, 96, 107, 186] {
            let (columns, mut rows) = masks(width, height);
            let mut expected = Mask::new(width, height);
            for fade in [true, false] {
                previous(&columns, &mut expected, fade);
                if fade {
                    transpose::<true>(&columns, 0, &mut rows);
                } else {
                    transpose::<false>(&columns, 0, &mut rows);
                }
                assert!(
                    expected.pixels == rows.pixels,
                    "{width}x{height}, fade={fade}"
                );
            }
        }
    }
}

#[test]
fn nonfinite_points_still_leave_the_same_gaps() {
    let mut graph = Sparkline::default();
    let mut layers = |gap| {
        let points = [
            Some((0., 0.1)),
            Some((0.2, 0.8)),
            gap,
            Some((0.8, 0.9)),
            Some((1., 0.4)),
        ];
        let mut result = Vec::new();
        graph.rasterize(
            Rect::new(0, 0, 471, 55),
            48,
            0,
            points.into_iter(),
            |mask, top, _| {
                result.push((top, mask.pixels.clone()));
            },
        );
        result
    };
    let expected = layers(None);
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(layers(Some((value, 0.5))) == expected);
        assert!(layers(Some((0.5, value))) == expected);
    }
}

/// Blend every row of the plot, unless there is nothing to draw.
fn all_rows(
    graph: &mut Sparkline,
    brush: &mut Brush,
    rect: Rect,
    (height, radius): (i32, i32),
    color: Rgba,
    points: impl Iterator<Item = Option<(f64, f64)>>,
) {
    let radius = brush.painter.scale().physical(radius);
    graph.rasterize(rect, height, rect.height, points, |mask, top, stroke| {
        if mask.height > 0 {
            assert_eq!((top, mask.height as i32), (0, rect.height));
            let ink = if stroke { color } else { tint(color) };
            let painter = &mut brush.painter;
            painter.composite_bottom(mask, rect, radius, ink.into());
        }
    });
}

/// Only the rows with ink are blended. Low, high, flat, spiky and broken lines look as they
/// do when all rows of the plot are.
#[test]
fn rows_without_ink_change_nothing() {
    use crate::{Scale, Shapes, Text, Theme, Widgets};
    let mut text = Text::hermetic();
    let theme = Theme::default();
    let mut shapes = Shapes::default();
    let mut graph = Sparkline::default();
    let lines: [fn(i32) -> Option<f64>; 6] = [
        |_| Some(0.05),
        |_| Some(0.92),
        |i| Some(0.3 + 0.1 * f64::from(i % 2)),
        |i| (i % 7 != 3).then_some(0.1 + 0.8 * f64::from(i % 5) / 4.),
        |i| (i == 4).then_some(0.5),
        |_| None,
    ];

    for (width, height, radius) in [(471, 44, 11), (90, 20, 12), (60, 9, 12), (300, 180, 0)] {
        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            for line in lines {
                let points = || (0..=20).map(|i| line(i).map(|y| (f64::from(i) / 20., y)));
                let area = Rect::new(0, 0, width, height);
                let rect = area.scaled(scale);
                let color = theme.accent;
                let blank = vec![0x3040_2010; (rect.width * rect.height) as usize];
                let (mut whole, mut cut) = (blank.clone(), blank);
                Widgets::new(&mut text, &theme, &mut shapes).draw(&mut whole, area, scale, |b| {
                    all_rows(&mut graph, b, rect, (height, radius), color, points());
                });
                Widgets::new(&mut text, &theme, &mut shapes).draw(&mut cut, area, scale, |b| {
                    graph.draw(b, area, color, points(), radius);
                });
                assert!(whole == cut, "{width}x{height} {radius} {scale:?}");
            }
        }
    }
}
