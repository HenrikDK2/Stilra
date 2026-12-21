//! A converted buffer of which only a part is shown.
use super::*;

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
            let mut paint = uploads.paint();
            paint.overwrite(screen, [0.; 4]).unwrap();
            paint.blit(2, screen, screen, 1.).unwrap();
            let mut light = paint.light().unwrap();
            light.texture(1, area, screen, &color(1, 256)).unwrap();
            let fence = light
                .submit([screen], None, (&color(1, 256), &[]), std::iter::empty())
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
