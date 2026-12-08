use super::*;

/// Deterministic bytes covering every value and many neighbour orderings.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;

    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

/// Filter method 0 reversed byte by byte as written in the PNG specification.
fn reference(line: &mut [u8], previous: &[u8], stride: usize, filter: u8) {
    for i in 0..line.len() {
        let left = if i >= stride { line[i - stride] } else { 0 };
        let upper_left = if i >= stride { previous[i - stride] } else { 0 };
        let above = previous[i];

        let predictor = match filter {
            FILTER_NONE => 0,
            FILTER_SUB => left,
            FILTER_UP => above,
            FILTER_AVERAGE => ((u16::from(left) + u16::from(above)) / 2) as u8,
            _ => paeth(left, above, upper_left),
        };

        line[i] = line[i].wrapping_add(predictor);
    }
}

#[test]
fn unfilter_matches_specification() {
    for stride in 1..=8 {
        for len in [
            0,
            1,
            stride - 1,
            stride,
            stride + 1,
            7 * stride,
            64 * stride + 3,
        ] {
            for filter in FILTER_NONE..=FILTER_PAETH {
                let seed = (stride * 1000 + len * 10) as u32 + u32::from(filter);
                let previous = noise(len, seed);
                let mut expected = noise(len, seed ^ 0xA5A5);
                let mut actual = expected.clone();

                reference(&mut expected, &previous, stride, filter);
                unfilter(&mut actual, &previous, stride, filter).unwrap();

                assert_eq!(
                    actual, expected,
                    "stride {stride} len {len} filter {filter}"
                );
            }
        }
    }
}

#[test]
fn unfilter_rejects_unknown_filter() {
    assert!(unfilter(&mut [0; 4], &[0; 4], 4, 5).is_err());
}

#[test]
fn rgba8_rows_match_generic_conversion() {
    let header = Header {
        width: 37,
        height: 1,
        depth: 8,
        color: ColorType::Rgba,
        channels: 4,
        interlaced: false,
    };

    let colors = ColorChunks {
        palette: &[],
        transparency: &[],
    };

    let line = noise(header.width * 4, 7);
    let mut fast = vec![0; header.width];
    header.write_row(&mut fast, &line, 1, colors).unwrap();

    let generic: Vec<u32> = (0..header.width)
        .map(|column| header.rgb_pixel(&line, column * 4, colors))
        .collect();

    assert_eq!(fast, generic);
}
