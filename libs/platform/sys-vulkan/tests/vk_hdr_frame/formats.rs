use super::*;

/// Words of `format` holding the same color: ABGR2101010 keeps red low.
fn words_as(format: Format, bytes: &[u8]) -> Vec<u8> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|chunk| {
            let word = u32::from_le_bytes(*chunk);
            let word = match format {
                Format::AB30 | Format::XB30 => {
                    word & 0xc00f_fc00 | (word & 0x3ff) << 20 | (word >> 20 & 0x3ff)
                }
                _ => word,
            };
            word.to_le_bytes()
        })
        .collect()
}

/// An ABGR2101010 buffer shows the colors of the ARGB2101010 buffer with swapped
/// red and blue words, byte for byte, through SHADOW and through the light pass.
#[test]
fn abgr_ten_bit_matches_argb_ten_bit() {
    let size = (96, 64);
    let Some(mut canvas) = canvas(size.0, size.1) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let argb = source(size.0, size.1);
    let area = full(size.0, size.1);
    let mut shadows = Vec::new();
    let mut codes = Vec::new();

    for format in [Format::AR30, Format::AB30, Format::XB30] {
        let upload = words_as(format, &argb);
        let mut uploads = canvas.uploads().unwrap();
        uploads.texture_as(1, size.0, size.1, true, format).unwrap();
        uploads.write(1, area, &upload, &[]).unwrap();
        uploads.shadow_target(2, size.0, size.1).unwrap();
        uploads.convert(1, 2, &color(3, 0)).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.blit(2, area, area, 1.).unwrap();
        let mut light = paint.light().unwrap();
        light.texture(1, area, area, &color(1, OPAQUE)).unwrap();
        let fence = light
            .submit([area], None, (&color(1, OPAQUE), &[]), std::iter::empty())
            .unwrap();
        canvas.completed().unwrap();
        drop(fence);
        shadows.push(canvas.dump().unwrap());
        codes.push(canvas.dump_codes().unwrap().expect("PQ codes"));
    }

    assert!(codes[0].iter().any(|byte| *byte != 0), "image is drawn");
    assert_eq!(codes[0], codes[1], "AB30 light differs from AR30");
    assert_eq!(codes[0], codes[2], "XB30 light differs from AR30");
    assert_eq!(shadows[0], shadows[1], "AB30 shadow differs from AR30");
}

/// A fullscreen surface leaves and re-enters "direct" (no shadow target, no scene
/// blit), as when a capture starts and ends: the frame after each switch must
/// match a frame that always drew its shadow, in the SDR scene and in the codes.
#[test]
fn direct_and_fallback_frames_alternate_exactly() {
    let size = (96, 64);
    let Some(mut canvas) = canvas(size.0, size.1) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let upload = source(size.0, size.1);

    frame(&mut canvas, size, CURRENT, &upload);
    let (scene, codes) = (
        canvas.dump().unwrap(),
        canvas.dump_codes().unwrap().expect("PQ codes"),
    );
    assert!(scene.iter().any(|byte| *byte != 0), "the shadow is drawn");

    for _ in 0..2 {
        frame(&mut canvas, size, DIRECT, &upload);
        assert_eq!(
            codes,
            canvas.dump_codes().unwrap().unwrap(),
            "direct frame differs from the shadowed frame"
        );

        frame(&mut canvas, size, CURRENT, &upload);
        assert_eq!(scene, canvas.dump().unwrap(), "scene after leaving direct");
        assert_eq!(
            codes,
            canvas.dump_codes().unwrap().unwrap(),
            "codes after leaving direct"
        );
    }
}
