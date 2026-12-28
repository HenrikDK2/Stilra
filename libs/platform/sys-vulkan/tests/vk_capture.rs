//! KMS can display PQ while offering only SDR capture. Headless output can
//! additionally offer PQ. The readback mode must not change displayed pixels.
use std::rc::Rc;
use stilra_sys_vulkan::{
    shaders::Color,
    vk::{Area, Canvas, CapturePlanes, Device, QuadPipelines},
};

const FULL: Area = Area {
    x: 0,
    y: 0,
    width: 32,
    height: 16,
};

const SMALL: Area = Area {
    x: 2,
    y: 1,
    width: 3,
    height: 4,
};

const SDR_TO_PQ: Color = Color {
    rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
    src: [203., 203., 1., 0.],
    dst: [203., 1000., 1., 0.],
    src_y: [0.21, 0.72, 0.07],
    src_tf: stilra_sys_vulkan::shaders::OPAQUE,
    dst_y: [0.21, 0.72, 0.07],
    dst_tf: 1,
    tone: [0.; 4],
};

fn draw(canvas: &mut Canvas, clip: Area, pq: bool, red: f32) {
    let mut uploads = canvas.uploads().unwrap();
    let planes = if pq {
        CapturePlanes::SceneAndPq
    } else {
        CapturePlanes::Scene
    };
    uploads
        .capture_output(planes, Some(clip), std::iter::once(clip))
        .unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(clip, [red, 0.5, 0.75, 1.]).unwrap();
    let mut light = paint.light().unwrap();
    light.frame(clip, &SDR_TO_PQ).unwrap();
    let fence = light
        .submit([clip], None, (&SDR_TO_PQ, &[]), std::iter::empty())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
    assert_eq!(canvas.captured_codes().unwrap().is_some(), pq);
}

#[test]
fn sdr_capture_skips_pq_and_reopening_pq_refreshes_the_entire_image() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let graphics = QuadPipelines::new(Rc::new(device)).unwrap();
    let mut canvas = Canvas::new(Rc::new(graphics), FULL.width, FULL.height).unwrap();
    let bytes = (FULL.width * FULL.height * 4) as usize;

    draw(&mut canvas, FULL, false, 1.);
    let scene = canvas.dump().unwrap();
    assert_eq!(canvas.captured_output().unwrap().next().unwrap().1, scene);
    assert_eq!(canvas.memory().capture, bytes);

    draw(&mut canvas, SMALL, true, 0.);
    let pq = canvas.dump_codes().unwrap().unwrap();
    assert_eq!(canvas.captured_codes().unwrap().unwrap().1, pq);
    assert_eq!(canvas.memory().capture, 2 * bytes);

    draw(&mut canvas, SMALL, true, 0.5);
    let partial = canvas.captured_codes().unwrap().unwrap().1;
    assert_eq!(partial.len(), (SMALL.width * SMALL.height * 4) as usize);

    draw(&mut canvas, FULL, false, 0.25);
    assert_eq!(canvas.memory().capture, bytes);
    draw(&mut canvas, SMALL, true, 0.);
    let refreshed = canvas.dump_codes().unwrap().unwrap();
    assert_ne!(refreshed, pq);
    assert_eq!(canvas.captured_codes().unwrap().unwrap().1, refreshed);
}

#[test]
fn exclusion_over_a_gap_overwrites_the_bounding_readback_without_changing_the_display() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let graphics = QuadPipelines::new(Rc::new(device)).unwrap();
    let mut canvas = Canvas::new(Rc::new(graphics), FULL.width, FULL.height).unwrap();
    let far = Area {
        x: 27,
        y: 12,
        ..SMALL
    };
    let patch = Area {
        x: 15,
        y: 6,
        ..SMALL
    };

    for first in [true, false] {
        let mut uploads = canvas.uploads().unwrap();
        uploads
            .capture_output(CapturePlanes::Scene, Some(FULL), [SMALL, far].into_iter())
            .unwrap();
        if !first {
            let mut layer = uploads.layer(patch).unwrap();
            layer.fill(patch, [1., 0., 0., 1.]).unwrap();
            let image = layer.finish();
            uploads.patch_capture(image).unwrap();
            assert!(
                uploads
                    .capture_output(CapturePlanes::Disabled, None, std::iter::empty())
                    .is_err()
            );
        }

        let mut paint = uploads.paint().unwrap();
        paint.overwrite(FULL, [0., 0., 1., 1.]).unwrap();
        drop(paint.submit().unwrap());
        canvas.completed().unwrap();

        let mut expected = canvas.dump().unwrap();
        if !first {
            for y in patch.y as u32..patch.y as u32 + patch.height {
                for x in patch.x as u32..patch.x as u32 + patch.width {
                    let start = (y * FULL.width + x) as usize * 4;
                    assert_eq!(&expected[start..start + 4], &[255, 0, 0, 255]);
                    expected[start..start + 4].copy_from_slice(&[0, 0, 255, 255]);
                }
            }
        }
        let mut regions = canvas.captured_output().unwrap();
        assert_eq!(regions.next().unwrap().1, expected);
        assert!(regions.next().is_none());
    }
}

#[test]
fn hdr_pipelines_wait_for_an_hdr_target_and_survive_target_replacement() {
    use std::cell::Cell;
    use stilra_sys_vulkan::vk::{Shown, profile_pipelines};

    thread_local! {
        static COMPILED: Cell<bool> = const { Cell::new(false) };
    }

    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    for first in [true, false] {
        let mut canvas = Canvas::new(graphics.clone(), FULL.width, FULL.height).unwrap();
        let mut paint = canvas.begin().unwrap();
        paint.fill(FULL, [1., 0., 0., 1.]).unwrap();
        drop(paint.submit().unwrap());
        canvas.completed().unwrap();

        profile_pipelines(
            0,
            |_| COMPILED.set(true),
            || draw(&mut canvas, FULL, true, 1.),
        );
        assert_eq!(COMPILED.replace(false), first);
        let original = canvas.dump_codes().unwrap().unwrap();

        // The first display-only overlay must not compile a pipeline on input.
        profile_pipelines(
            0,
            |_| COMPILED.set(true),
            || {
                let mut paint = canvas.begin().unwrap();
                paint.overwrite(FULL, [1., 0.5, 0.75, 1.]).unwrap();
                let mut light = paint.light().unwrap();
                light.frame(FULL, &SDR_TO_PQ).unwrap();
                let veil = [Shown::Veil {
                    clip: FULL,
                    alpha: 128,
                }];
                drop(
                    light
                        .submit([FULL], None, (&SDR_TO_PQ, &veil), std::iter::empty())
                        .unwrap(),
                );
                canvas.completed().unwrap();
            },
        );

        assert!(!COMPILED.replace(false));
        assert_ne!(original, canvas.dump_codes().unwrap().unwrap());
    }
}

#[test]
fn sparse_corners_initialize_the_full_scene_after_every_reset() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = QuadPipelines::new(Rc::new(device)).unwrap();
    let mut canvas = Canvas::new(Rc::new(graphics), FULL.width, FULL.height).unwrap();
    let corners = [
        Area {
            x: 0,
            y: 0,
            ..SMALL
        },
        Area {
            x: 29,
            y: 12,
            ..SMALL
        },
    ];
    for expected in [Some(1), Some(2), None, Some(1), Some(2)] {
        let mut uploads = canvas.uploads().unwrap();
        if let Some(count) = expected {
            assert_eq!(uploads.has_capture_storage(), count != 1);
            uploads
                .capture_output(CapturePlanes::Scene, Some(FULL), corners.into_iter())
                .unwrap();
            assert_eq!(uploads.capture_copy_count(), count);
        } else {
            uploads
                .capture_output(CapturePlanes::Disabled, None, std::iter::empty())
                .unwrap();
            assert!(!uploads.has_capture_storage());
        }

        let mut paint = uploads.paint().unwrap();
        paint.overwrite(FULL, [0., 0., 1., 1.]).unwrap();
        drop(paint.submit().unwrap());
        canvas.completed().unwrap();
        let sizes: Vec<_> = canvas
            .captured_output()
            .unwrap()
            .map(|(_, rows)| rows.len())
            .collect();
        match expected {
            Some(1) => assert_eq!(sizes, [2048]),
            Some(2) => assert_eq!(sizes, [48, 48]),
            _ => assert!(sizes.is_empty()),
        }
    }
}
