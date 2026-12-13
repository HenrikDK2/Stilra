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
                    transpose::<true>(&columns, &mut rows);
                } else {
                    transpose::<false>(&columns, &mut rows);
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
            points.into_iter(),
            |mask, _| {
                result.push(mask.pixels.clone());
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
