//! A converted buffer of which only a part is shown, or which is shown at another size.
use super::*;
use stilra_sys_vulkan::vk::SteppedColor as _;

/// A cropped image is its whole buffer, moved so that the crop starts at the frame's corner.
/// It writes the codes and the shadow of a buffer holding only the crop, bit for bit.
#[test]
fn a_cropped_image_keeps_its_texels() {
    let (width, height) = (96, 64);
    let Some(mut canvas) = canvas(width, height) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let screen = full(width, height);

    // One column too many, as at a scale of 1.15, and a crop inside the buffer.
    for (x, y, buffer) in [(0, 0, (97, 64)), (3, 2, (101, 69))] {
        let whole = source(buffer.0, buffer.1);
        let stride = buffer.0 as usize * 4;
        let cropped: Vec<u8> = whole
            .chunks(stride)
            .skip(y)
            .take(height as usize)
            .flat_map(|row| &row[x * 4..(x + width as usize) * 4])
            .copied()
            .collect();
        let moved = Area {
            x: -(x as i32),
            y: -(y as i32),
            ..full(buffer.0, buffer.1)
        };
        let mut frames = Vec::new();

        for (upload, size, area) in [(&cropped, (width, height), screen), (&whole, buffer, moved)] {
            let mut uploads = canvas.uploads().unwrap();
            uploads
                .texture_as(1, size.0, size.1, true, Format::AR30)
                .unwrap();
            uploads.write(1, full(size.0, size.1), upload, &[]).unwrap();
            uploads.shadow_target(2, width, height).unwrap();
            uploads.convert_in(1, 2, Some(area), &color(3, 0)).unwrap();
            let mut paint = uploads.paint().unwrap();
            paint.overwrite(screen, [0.; 4]).unwrap();
            paint.blit(2, screen, screen, 1.).unwrap();
            let mut light = paint.light().unwrap();
            light.texture(1, area, screen, &color(1, OPAQUE)).unwrap();
            let fence = light
                .submit([screen], None, (&color(1, OPAQUE), &[]), std::iter::empty())
                .unwrap();
            canvas.completed().unwrap();
            drop(fence);
            let codes = canvas.dump_codes().unwrap().expect("PQ codes");
            frames.push((codes, canvas.dump().unwrap()));
        }

        assert!(frames[0].0.iter().any(|byte| *byte != 0), "codes are drawn");
        assert!(frames[0].1.iter().any(|byte| *byte != 0), "shadow is drawn");
        assert!(frames[0].0 == frames[1].0, "crop at {x},{y} changes codes");
        assert!(frames[0].1 == frames[1].1, "crop at {x},{y} changes shadow");
    }
}

/// A ten-bit image shown scaled writes the codes of an image resampled on the CPU, nearest
/// texel first, wherever it lies in the frame and through both light passes.
#[test]
fn a_stepped_image_takes_the_texels_of_cpu_resampling() {
    let (width, height) = (160, 120);
    let Some(mut canvas) = canvas(width, height) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let screen = full(width, height);
    let size = (64, 48);
    let image = source(size.0, size.1);

    // Halved, one pixel narrower, 1.15, 1.5 and doubled; some reach past the frame.
    for shown in [(32, 24), (63, 48), (74, 55), (96, 72), (128, 96)] {
        let at = Area {
            x: 40,
            y: 30,
            ..full(shown.0, shown.1)
        };
        let step = |i: u32, from: u32, to: u32| (2 * i + 1) * from / (2 * to);
        let resampled: Vec<u8> = (0..shown.1)
            .flat_map(|y| (0..shown.0).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let texel = step(y, size.1, shown.1) * size.0 + step(x, size.0, shown.0);
                let start = texel as usize * 4;
                [0, 1, 2, 3].map(|byte| image[start + byte])
            })
            .collect();

        for encoded in [false, true] {
            let mut frames = Vec::new();

            for (upload, size, color) in [
                (&resampled, shown, color(1, OPAQUE)),
                (&image, size, color(1, OPAQUE).stepped(at)),
            ] {
                let mut uploads = canvas.uploads().unwrap();
                uploads
                    .texture_as(1, size.0, size.1, true, Format::AR30)
                    .unwrap();
                uploads.write(1, full(size.0, size.1), upload, &[]).unwrap();
                let mut paint = uploads.paint().unwrap();
                paint.overwrite(screen, [0.; 4]).unwrap();
                let mut light = if encoded {
                    paint.light_encoded().unwrap()
                } else {
                    paint.light().unwrap()
                };

                light.frame(screen, &super::color(1, OPAQUE)).unwrap();
                light.texture(1, at, screen, &color).unwrap();
                let end = (&super::color(1, OPAQUE), &[][..]);
                let fence = light
                    .submit([screen], None, end, std::iter::empty())
                    .unwrap();
                canvas.completed().unwrap();
                drop(fence);
                frames.push(canvas.dump_codes().unwrap().expect("PQ codes"));
            }

            assert!(frames[0].iter().any(|byte| *byte != 0), "codes are drawn");
            assert!(frames[0] == frames[1], "{shown:?}, encoded: {encoded}");
        }
    }
}
