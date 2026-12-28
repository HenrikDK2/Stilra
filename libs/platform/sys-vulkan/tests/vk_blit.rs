//! Sampling, alpha and clipping must agree across the two public image draws.
use std::rc::Rc;
use stilra_sys_vulkan::{
    shaders::Rounded,
    vk::{Area, Canvas, Device, Paint, QuadPipelines},
};

fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

fn pixels(size: Area) -> Vec<u8> {
    (0..size.width * size.height)
        .flat_map(|i| {
            let alpha = (i.wrapping_mul(29).wrapping_add(17) % 256) as u8;
            let channel = |factor| (i.wrapping_mul(factor) % (u32::from(alpha) + 1)) as u8;
            [channel(13), channel(7), channel(3), alpha]
        })
        .collect()
}

fn upload(canvas: &mut Canvas, size: Area, linear: bool, alpha: bool) {
    let mut uploads = canvas.uploads().unwrap();
    if linear {
        uploads
            .linear_texture(1, size.width, size.height, alpha)
            .unwrap();
    } else {
        uploads.texture(1, size.width, size.height, alpha).unwrap();
    }
    uploads.write(1, size, &pixels(size), &[]).unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
}

fn image(paint: &mut Paint<'_>, viewport: Area, clip: Area, opacity: f32, square: bool) {
    if square {
        paint
            .rounded(
                1,
                viewport,
                clip,
                Rounded {
                    border: [0.; 4],
                    size: [viewport.width as f32, viewport.height as f32],
                    radius: 0.,
                    width: 0.,
                    opacity,
                },
            )
            .unwrap();
    } else {
        paint.blit(1, viewport, clip, opacity).unwrap();
    }
}

fn difference(blit: &[u8], rounded: &[u8], width: u32) -> String {
    let mut count = 0;
    let mut first = None;
    let pixels = blit
        .as_chunks::<4>()
        .0
        .iter()
        .zip(rounded.as_chunks::<4>().0);
    for (index, (left, right)) in pixels.enumerate() {
        if left != right {
            count += 1;
            first.get_or_insert((index % width as usize, index / width as usize, left, right));
        }
    }
    format!(
        "{count} pixels differ; sizes {} / {}; first (x, y, blit BGRA, rounded BGRA): {first:?}",
        blit.len(),
        rounded.len()
    )
}

#[test]
fn blits_preserve_sampling_alpha_and_scissors_at_fractional_scales() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    eprintln!("Vulkan: {} ({})", device.name(), device.driver());
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let full = area(0, 0, 193, 97);
    let mut canvas = Canvas::new(graphics, full.width, full.height).unwrap();
    let source = area(0, 0, 67, 37);
    let viewports = [
        source,
        area(5, 3, 77, 43),
        area(11, 7, 134, 74),
        area(-9, 7, 53, 29),
        area(81, -7, 109, 91),
    ];
    for (linear, alpha) in [(false, false), (false, true), (true, false), (true, true)] {
        upload(&mut canvas, source, linear, alpha);
        for opacity in [1., 0.73, 0.] {
            for viewport in viewports {
                for clip in [full, area(14, 11, 166, 73)] {
                    let mut render = |square| {
                        let mut paint = canvas.begin().unwrap();
                        paint.overwrite(full, [0.2, 0.3, 0.7, 1.]).unwrap();
                        image(&mut paint, viewport, clip, opacity, square);
                        drop(paint.submit().unwrap());
                        canvas.completed().unwrap();
                        canvas.dump().unwrap()
                    };
                    let blit = render(false);
                    let rounded = render(true);
                    assert!(
                        blit == rounded,
                        "linear={linear}, alpha={alpha}, opacity={opacity}, viewport={:?}, clip={:?}: {}",
                        (viewport.x, viewport.y, viewport.width, viewport.height),
                        (clip.x, clip.y, clip.width, clip.height),
                        difference(&blit, &rounded, full.width),
                    );
                }
            }
        }
    }
}

#[test]
fn padded_edges_match_the_nonuniform_image_without_stretching() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    eprintln!("Vulkan: {} ({})", device.name(), device.driver());
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let full = area(0, 0, 24, 16);
    let mut canvas = Canvas::new(graphics, full.width, full.height).unwrap();
    let image = area(4, 3, 11, 8);
    let strips = [
        area(0, 0, 24, 3),
        area(0, 11, 24, 5),
        area(0, 3, 4, 8),
        area(15, 3, 9, 8),
    ];
    for (linear, width, height) in [
        (false, 11, 8),
        (true, 11, 8),
        (true, 19, 14),
        (false, 23, 17),
    ] {
        upload(&mut canvas, area(0, 0, width, height), linear, true);
        let mut paint = canvas.begin().unwrap();
        paint.overwrite(full, [0.1, 0.2, 0.3, 1.]).unwrap();
        paint.blit(1, image, image, 0.75).unwrap();
        for strip in strips {
            paint.extend_edge(1, image, strip, 0.75).unwrap();
        }

        drop(paint.submit().unwrap());
        canvas.completed().unwrap();
        let data = canvas.dump().unwrap();
        let pixels = data.as_chunks::<4>().0;
        assert_ne!(pixels[3 * 24 + 4], pixels[10 * 24 + 14]);
        for y in 0_usize..16 {
            for x in 0_usize..24 {
                assert_eq!(
                    pixels[y * 24 + x],
                    pixels[y.clamp(3, 10) * 24 + x.clamp(4, 14)],
                    "linear={linear}, ({x},{y})"
                );
            }
        }
    }
}
