use super::*;

/// SDR colours in steps of 15, each at the codes an HDR output shows for it and at codes that are
/// off by one step, by a few and by many: right, quantized and wrong pixels of every kind.
fn frames(native: bool) -> (Codes, Frame) {
    let steps = || (0..=255u8).step_by(15);
    let colors: Vec<[u8; 3]> = steps()
        .flat_map(|r| steps().flat_map(move |g| steps().map(move |b| [r, g, b])))
        .collect();
    let (width, height) = (colors.len(), 4);
    let mut rgb = Vec::new();
    let mut bgra = Vec::new();

    for off in [0, 1, 6, 90] {
        for (index, &[r, g, b]) in colors.iter().enumerate() {
            let mut codes = encode([r, g, b], native, WHITE);
            codes[index % 3] = (codes[index % 3] + off).min(1023);
            rgb.push(codes);
            bgra.extend([b, g, r, 255]);
        }
    }

    let codes = Codes {
        width,
        height,
        maxval: 1023,
        rgb,
    };
    let frame = Frame {
        width,
        height,
        bgra,
    };
    (codes, frame)
}

#[test]
fn a_comparison_counts_every_pixel_as_a_lone_one_would() {
    for native in [false, true] {
        let (codes, frame) = frames(native);
        let decoder = Decoder::new(native);
        let (mut failing, mut quantized, mut largest) = (0, 0, 0);

        for (index, &pixel) in codes.rgb.iter().enumerate() {
            let want = frame.rgb(index % codes.width, index / codes.width);
            let got = decoder.decode(pixel);
            let difference = crate::frame::distance(got, want);
            let exact = encode(want, native, WHITE);
            let near = pixel.iter().zip(exact).all(|(a, b)| a.abs_diff(b) <= 1);

            if difference > TOLERANCE && near {
                quantized += 1;
            } else if difference > TOLERANCE {
                failing += 1;
                largest = largest.max(difference);
            }
        }

        assert!(failing > 100 && quantized > 0, "{failing}, {quantized}");
        let found = compare(&codes, &frame, native);
        assert_eq!(
            (found.failing, found.quantized, found.largest),
            (failing, quantized, largest),
            "native {native}"
        );
        assert_eq!(found.worst.len(), 4);
    }
}
