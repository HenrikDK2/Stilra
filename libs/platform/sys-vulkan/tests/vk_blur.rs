//! Blur scratch may be overwritten after its last read. Cached results,
//! borrowed layers and capture patches can outlive subsequent filter passes.
#[path = "vk_blur/frosted.rs"]
mod frosted;
#[path = "vk_blur/pool.rs"]
mod pool;
#[path = "vk_blur/texture.rs"]
mod texture;

use std::rc::Rc;
use stilra_sys_vulkan::vk::{Area, BlurSpec, Canvas, CapturePlanes, Device, QuadPipelines};

const FULL: Area = Area {
    x: 0,
    y: 0,
    width: 96,
    height: 48,
};
const RED: [f32; 4] = [1., 0., 0., 1.];
const GREEN: [f32; 4] = [0., 1., 0., 1.];
const BLUE: [f32; 4] = [0., 0., 1., 1.];

fn stripe(x: i32) -> Area {
    Area {
        x,
        width: 32,
        ..FULL
    }
}

fn spec(scale: i32) -> BlurSpec {
    BlurSpec {
        scale,
        sigma: 1.5,
        reach: 3,
        frost: 0,
        smooth: false,
    }
}

fn canvas() -> Option<Canvas> {
    let device = Device::open(0).ok()?;
    let graphics = QuadPipelines::new(Rc::new(device)).unwrap();
    Some(Canvas::new(Rc::new(graphics), FULL.width, FULL.height).unwrap())
}

fn pixel(frame: &[u8], x: usize) -> &[u8] {
    &frame[x * 4..x * 4 + 4]
}

#[test]
fn repeated_filter_updates_reuse_the_first_update_storage() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let spec = spec(4);
    let mut first = None;
    for updates in [1, 3, 5] {
        let mut uploads = canvas.uploads().unwrap();
        uploads.blur_cache(1, FULL, spec).unwrap();
        for index in 0..updates {
            let mut layer = uploads.layer(FULL).unwrap();
            let color = if index + 1 == updates { GREEN } else { RED };
            layer.overwrite(FULL, color).unwrap();
            let image = layer.finish();
            uploads.blur_into(1, image, FULL, spec).unwrap();
        }
        let result = uploads.cached(1, spec).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.blurred(&result, FULL).unwrap();
        let fence = paint.submit().unwrap();
        canvas.completed().unwrap();
        drop(fence);
        assert_eq!(pixel(&canvas.dump().unwrap(), 10), [0, 255, 0, 255]);
        let current = canvas.effect_bytes();
        assert_eq!(current, *first.get_or_insert(current));
    }
}

#[test]
fn later_updates_preserve_other_outputs_and_capture_patches() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    for scale in [1, 4, 2, 1] {
        let spec = spec(scale);
        let mut uploads = canvas.uploads().unwrap();
        uploads
            .capture_output(CapturePlanes::Scene, Some(FULL), [FULL].into_iter())
            .unwrap();
        let mut patch = uploads.layer(FULL).unwrap();
        patch.overwrite(FULL, BLUE).unwrap();
        let patch = patch.finish();
        uploads.patch_capture(patch).unwrap();

        let mut layer = uploads.layer(FULL).unwrap();
        layer.overwrite(FULL, RED).unwrap();
        let borrowed = layer.finish();
        let first = uploads.blur(&borrowed, FULL, spec).unwrap();
        for (id, color) in [(1, GREEN), (2, BLUE)] {
            uploads.blur_cache(id, FULL, spec).unwrap();
            let mut layer = uploads.layer(FULL).unwrap();
            layer.overwrite(FULL, color).unwrap();
            let image = layer.finish();
            uploads.blur_into(id, image, FULL, spec).unwrap();
        }
        let second = uploads.cached(1, spec).unwrap();
        let third = uploads.cached(2, spec).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.blurred(&first, stripe(0)).unwrap();
        paint.blurred(&second, stripe(32)).unwrap();
        paint.blurred(&third, stripe(64)).unwrap();
        paint
            .layer_image(&borrowed, Area { width: 1, ..FULL }, 1.)
            .unwrap();
        let fence = paint.submit().unwrap();
        canvas.completed().unwrap();
        drop(fence);
        let capture = canvas.captured_output().unwrap().next().unwrap().1;
        assert_eq!(capture.len(), (FULL.width * FULL.height * 4) as usize);
        assert!(
            capture
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255, 0, 0, 255])
        );
        let display = canvas.dump().unwrap();
        assert_eq!(pixel(&display, 0), [0, 0, 255, 255]);
        assert_eq!(pixel(&display, 12), [0, 0, 255, 255]);
        assert_eq!(pixel(&display, 40), [0, 255, 0, 255]);
        assert_eq!(pixel(&display, 70), [255, 0, 0, 255]);
    }
}

#[test]
fn recording_cancellation_and_cache_replacement_repaint_correctly() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let spec = spec(4);
    for area in [FULL, stripe(32), FULL] {
        for submit in [false, true] {
            let mut uploads = canvas.uploads().unwrap();
            uploads.blur_cache(7, area, spec).unwrap();
            let mut layer = uploads.layer(area).unwrap();
            layer
                .overwrite(area, if submit { BLUE } else { RED })
                .unwrap();
            let image = layer.finish();
            uploads.blur_into(7, image, area, spec).unwrap();
            if !submit {
                continue;
            }
            let result = uploads.cached(7, spec).unwrap();
            let mut paint = uploads.paint().unwrap();
            paint.blurred(&result, area).unwrap();
            let fence = paint.submit().unwrap();
            canvas.completed().unwrap();
            drop(fence);
            assert_eq!(pixel(&canvas.dump().unwrap(), 40), [255, 0, 0, 255]);
        }
    }
}

/// A cache keeps its image while a window moves. What the image still holds beyond the
/// cells in use must never show.
#[test]
fn a_reused_cache_image_draws_like_a_new_one() {
    let (Some(mut moved), Some(mut fresh)) = (canvas(), canvas()) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let spec = spec(4);
    let draw = |canvas: &mut Canvas, id: u32, area: Area, color| {
        let mut uploads = canvas.uploads().unwrap();
        assert!(uploads.blur_cache(id, area, spec).unwrap());
        let mut layer = uploads.layer(area).unwrap();
        layer.overwrite(area, color).unwrap();
        layer
            .overwrite(
                Area {
                    width: area.width / 2,
                    ..area
                },
                BLUE,
            )
            .unwrap();
        let image = layer.finish();
        uploads.blur_into(id, image, area, spec).unwrap();
        let result = uploads.cached(id, spec).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.blurred(&result, area).unwrap();
        let fence = paint.submit().unwrap();
        canvas.completed().unwrap();
        drop(fence);
        canvas.dump().unwrap()
    };

    draw(&mut moved, 1, FULL, RED);
    draw(&mut fresh, 1, FULL, RED);
    for (id, x) in (2..).zip([0, 3, 9, 20]) {
        let area = Area {
            x,
            width: FULL.width - 24,
            ..FULL
        };
        let kept = draw(&mut moved, 1, area, GREEN);
        assert!(kept == draw(&mut fresh, id, area, GREEN), "differs at {x}");
    }
}

#[test]
fn only_complete_matching_blur_caches_survive() {
    let Some(mut canvas) = canvas() else {
        return eprintln!("skipped: no Vulkan device");
    };

    let kernel = spec(4);
    let changed = BlurSpec {
        sigma: kernel.sigma + 1.,
        ..kernel
    };
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.blur_cache(1, FULL, kernel).unwrap());
    let mut layer = uploads.layer(FULL).unwrap();
    layer.overwrite(FULL, RED).unwrap();
    let left = Area {
        width: FULL.width / 2,
        ..FULL
    };
    let right = Area {
        x: left.width as i32,
        ..left
    };
    let image = layer.finish();
    uploads.blur_into(1, image, left, kernel).unwrap();
    assert!(uploads.cached(1, kernel).is_none());

    let mut layer = uploads.layer(FULL).unwrap();
    layer.overwrite(FULL, RED).unwrap();
    let image = layer.finish();
    uploads.blur_into(1, image, right, kernel).unwrap();
    assert!(uploads.cached(1, kernel).is_some());
    assert!(uploads.cached(1, changed).is_none());
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.blur_cache(1, FULL, kernel).unwrap());
    assert!(uploads.cached(1, kernel).is_none());
}

#[test]
fn smooth_reconstruction_requires_averaged_cells_at_scale_four() {
    let Some(mut canvas) = canvas() else {
        return eprintln!("skipped: no Vulkan device");
    };

    let mut uploads = canvas.uploads().unwrap();
    for (id, scale, smooth) in [(1, 4, false), (2, 4, true), (3, 2, false)] {
        let kernel = BlurSpec {
            smooth,
            ..spec(scale)
        };
        uploads.blur_cache(id, FULL, kernel).unwrap();
        let mut layer = uploads.layer(FULL).unwrap();
        layer.overwrite(FULL, RED).unwrap();
        let image = layer.finish();
        uploads.blur_into(id, image, FULL, kernel).unwrap();
        assert!(uploads.cached(id, spec(scale)).is_some());
        let request = BlurSpec {
            smooth: true,
            ..kernel
        };
        assert_eq!(uploads.cached(id, request).is_some(), scale != 4 || smooth);
    }
}

#[test]
fn a_kept_image_is_handed_back_only_for_what_it_was_kept_for() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let small = Area {
        width: 8,
        height: 8,
        ..FULL
    };
    let huge = Area {
        width: 4096,
        height: 4096,
        ..FULL
    };
    let spec = spec(4);
    let mut uploads = canvas.uploads().unwrap();
    let mut layer = uploads.layer(small).unwrap();
    layer.overwrite(small, RED).unwrap();
    let image = layer.finish();
    let frost = uploads.blur(&image, small, spec).unwrap();
    uploads.keep_layer(1, &image);
    uploads.keep_blur(2, &frost);

    assert!(uploads.kept_layer(1, huge).is_none());
    assert!(uploads.kept_blur(2, huge, spec).is_none());
    assert!(uploads.kept_layer(1, small).is_some());
    assert!(uploads.kept_blur(2, small, spec).is_some());

    // A layer of an earlier frame no longer names an image of this one.
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .capture_output(CapturePlanes::Scene, Some(FULL), [FULL].into_iter())
        .unwrap();
    assert!(uploads.patch_capture(image).is_err());
}
