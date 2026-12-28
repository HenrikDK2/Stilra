//! A frosted surface reads premultiplied SHM and the finished backdrop cells.
use super::*;

fn smooth() -> BlurSpec {
    BlurSpec {
        smooth: true,
        ..spec(4)
    }
}

fn readback(canvas: &mut Canvas) -> Vec<u8> {
    canvas.completed().unwrap();
    canvas.dump().unwrap()
}

#[test]
fn every_texel_in_a_four_pixel_cell_has_equal_weight() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    for phase in 0..4 {
        let pixels: Vec<_> = (0..FULL.width * FULL.height)
            .flat_map(|index| {
                let value = if index % 4 == phase { 255 } else { 0 };
                [value, value, value, 255]
            })
            .collect();
        let mut uploads = canvas.uploads().unwrap();
        uploads.texture(1, FULL.width, FULL.height, false).unwrap();
        uploads.write(1, FULL, &pixels, &[]).unwrap();
        let mut layer = uploads.layer(FULL).unwrap();
        layer.blit(1, FULL, FULL, 1.).unwrap();
        let layer = layer.finish();
        let cells = uploads.blur(&layer, FULL, smooth()).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.blurred(&cells, FULL).unwrap();
        drop(paint.submit().unwrap());
        let frame = readback(&mut canvas);
        // Keep clear of the clamped halo at both ends.
        for column in 24..72 {
            assert_eq!(pixel(&frame, column), [64, 64, 64, 255]);
        }
    }
}

#[test]
fn cached_frost_has_stable_phase_across_split_draws_and_preserves_flat_areas() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let tint = [25, 20, 18, 230];
    let opaque = [80, 95, 220, 255];
    let mut previous = None;
    for split in [false, true] {
        let mut uploads = canvas.uploads().unwrap();
        if !split {
            let mut client = tint.repeat((FULL.width * FULL.height) as usize);
            client[..4].copy_from_slice(&opaque);
            uploads.texture(1, FULL.width, FULL.height, true).unwrap();
            uploads.write(1, FULL, &client, &[]).unwrap();
            uploads.blur_cache(1, FULL, smooth()).unwrap();
            let mut layer = uploads.layer(FULL).unwrap();
            layer.overwrite(FULL, [0., 0., 0., 1.]).unwrap();
            layer.overwrite(stripe(32), [1.; 4]).unwrap();
            layer.overwrite(stripe(64), [1.; 4]).unwrap();
            let layer = layer.finish();
            uploads.blur_into(1, layer, FULL, smooth()).unwrap();
        }

        let cells = uploads.cached(1, smooth()).unwrap();
        let plain = uploads.cached(1, spec(4)).unwrap();
        let mut paint = uploads.paint().unwrap();
        assert!(!paint.can_frost(&plain, 1));
        assert!(!paint.can_frost(&cells, 2));
        if split {
            assert!(paint.frosted_client(&plain, 1, FULL).is_none());
            assert!(paint.frosted_client(&cells, 2, FULL).is_none());
            assert!(paint.frosted(&plain, 1, FULL, FULL).is_err());
            let mut draw = paint.frosted_client(&cells, 1, FULL).unwrap();
            assert!(draw.replace_piece(stripe(65)).is_err());
            for left in [0, 32, 64] {
                draw.replace_piece(stripe(left)).unwrap();
            }
        } else {
            paint.frosted(&cells, 1, FULL, FULL).unwrap();
        }
        drop(paint.submit().unwrap());
        let frame = readback(&mut canvas);
        assert_eq!(pixel(&frame, 0), opaque);
        assert_eq!(pixel(&frame, 1), [25, 20, 18, 255]);
        assert_eq!(pixel(&frame, 72), [50, 45, 43, 255]);
        // The vertical edge has a constant input down each column. Only
        // the adjacent output codes of a fractional tone may alternate.
        let mut varied = false;
        for column in 16..40 {
            let mut darkest = 255;
            let mut brightest = 0;
            for row in 0..FULL.height as usize {
                let sample = pixel(&frame, column + row * FULL.width as usize);
                assert_eq!(sample[0] - sample[2], 7);
                darkest = darkest.min(sample[2]);
                brightest = brightest.max(sample[2]);
            }
            assert!(brightest - darkest <= 1);
            varied |= brightest != darkest;
        }
        assert!(varied);
        if let Some(first) = previous {
            assert_eq!(frame, first);
        }
        previous = Some(frame);
    }
}
