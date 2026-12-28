//! The frame of a fullscreen opaque HDR surface on an HDR output: SHADOW draws
//! its SDR shadow, the scene blits it, the light pass converts the SDR frame and
//! then draws the native image over it, and ENCODE writes the codes. The shadow
//! and the frame conversion lie under the opaque image, so dropping them must
//! leave the codes unchanged (the equality test). The ignored timing test prints
//! the cost of each variant; on lavapipe it is a CPU-raster proxy, not GPU time.
#[path = "vk_hdr_frame/crop.rs"]
mod crop;

use std::rc::Rc;
use std::time::Instant;
use stilra_sys_vulkan::shaders::{Color, OPAQUE};
use stilra_sys_vulkan::vk::{Area, Canvas, Device, Format, QuadPipelines};

fn full(width: u32, height: u32) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn color(dst_tf: u32, flags: u32) -> Color {
    let weights = [0.2627, 0.678, 0.0593];
    Color {
        rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        src: [203., 10000., 1., 0.],
        dst: [203., 1000., 1., 0.],
        src_y: weights,
        src_tf: 1 | flags,
        dst_y: weights,
        dst_tf,
        tone: [0.; 4],
    }
}

/// How the frame's light is written.
#[derive(Clone, Copy, PartialEq)]
enum Output {
    Light,
    /// COLOR_PQ writes the codes directly (`Paint::light_encoded`).
    Encoded,
}

/// Which of the passes under the opaque image a frame still records.
#[derive(Clone, Copy)]
struct Variant {
    shadow: bool,
    frame: bool,
    /// The scene blits the shadow; without it the surface owns no shadow target.
    scene: bool,
    output: Output,
}

const CURRENT: Variant = Variant {
    shadow: true,
    frame: true,
    scene: true,
    output: Output::Light,
};
const NO_SHADOW: Variant = Variant {
    shadow: false,
    frame: true,
    scene: true,
    output: Output::Light,
};
const NO_UNDER: Variant = Variant {
    shadow: false,
    frame: false,
    scene: true,
    output: Output::Light,
};
/// A "direct" surface: no shadow target, no scene blit, no frame conversion.
const DIRECT: Variant = Variant {
    shadow: false,
    frame: false,
    scene: false,
    output: Output::Light,
};
const ENCODED: Variant = Variant {
    output: Output::Encoded,
    ..CURRENT
};
const ENCODED_DIRECT: Variant = Variant {
    output: Output::Encoded,
    ..DIRECT
};

fn source(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let channel = |factor: u32| i.wrapping_mul(factor).wrapping_add(i / 7) % 1024;
            let word = 3 << 30 | channel(37) << 20 | channel(101) << 10 | channel(13);
            word.to_le_bytes()
        })
        .collect()
}

pub(super) fn device() -> Option<Device> {
    available(Device::open(0)).expect("initialize Vulkan for HDR comparison")
}

fn available<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            let reason = error.to_string();
            if reason.starts_with("no matching Vulkan 1.2 device")
                || reason == "could not load libvulkan.so.1"
                || reason == "vkCreateInstance: VkResult -9"
            {
                eprintln!("skipped: {error}");
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}

#[test]
fn device_initialization_errors_reach_the_hdr_test() {
    let failure = std::io::Error::other("vkCreateDevice: VkResult -3");
    let error = available::<()>(Err(failure)).unwrap_err();
    assert_eq!(error.to_string(), "vkCreateDevice: VkResult -3");
}

fn canvas(width: u32, height: u32) -> Option<Canvas> {
    let device = Rc::new(device()?);
    let graphics = Rc::new(QuadPipelines::new(device).unwrap());
    Some(Canvas::new(graphics, width, height).unwrap())
}

/// Records and completes one frame; returns its wall time in milliseconds.
fn frame(canvas: &mut Canvas, (width, height): (u32, u32), variant: Variant, upload: &[u8]) -> f64 {
    let area = full(width, height);
    let start = Instant::now();
    let mut uploads = canvas.uploads().unwrap();

    // The client's new frame: a commit rewrites the sampled buffer.
    uploads
        .texture_as(1, width, height, true, Format::AR30)
        .unwrap();
    uploads.write(1, area, upload, &[]).unwrap();
    if variant.scene {
        uploads.shadow_target(2, width, height).unwrap();
    } else {
        uploads.release_shadow_target(2);
    }

    if variant.shadow {
        uploads.convert(1, 2, &color(3, 0)).unwrap();
    }

    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area, [0.; 4]).unwrap();
    if variant.scene {
        paint.blit(2, area, area, 1.).unwrap();
    }

    let mut light = if variant.output == Output::Encoded {
        paint.light_encoded().unwrap()
    } else {
        paint.light().unwrap()
    };

    if variant.frame {
        light.frame(area, &color(1, OPAQUE)).unwrap();
    }

    light.texture(1, area, area, &color(1, OPAQUE)).unwrap();
    let fence = light
        .submit([area], None, (&color(1, OPAQUE), &[]), std::iter::empty())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);

    start.elapsed().as_secs_f64() * 1000.
}

#[test]
fn opaque_image_hides_the_shadow_and_the_frame_conversion() {
    let size = (96, 64);
    let Some(mut canvas) = canvas(size.0, size.1) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let upload = source(size.0, size.1);
    let mut codes = Vec::new();

    for variant in [CURRENT, NO_SHADOW, NO_UNDER] {
        frame(&mut canvas, size, variant, &upload);
        codes.push(canvas.dump_codes().unwrap().expect("PQ codes"));
    }

    assert!(codes[0].iter().any(|byte| *byte != 0), "image is drawn");
    assert_eq!(codes[0], codes[1], "the shadow shows through the image");
    assert_eq!(codes[0], codes[2], "the frame conversion shows through");
}

/// COLOR_PQ writes the codes ENCODE writes from the light image, bit for bit: over
/// the frame conversion and the image, and with partial damage over earlier codes.
#[test]
fn encoded_light_matches_the_light_image() {
    let (width, height) = (96, 64);
    let Some(mut canvas) = canvas(width, height) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let upload = source(width, height);
    let half = Area {
        width: width / 2,
        ..full(width, height)
    };
    let damage = Area {
        x: 24,
        y: 4,
        width: 40,
        height: 30,
    };
    let mut codes = Vec::new();

    for encoded in [false, true] {
        let variant = if encoded { ENCODED } else { CURRENT };
        frame(&mut canvas, (width, height), variant, &upload);
        let baseline = canvas.dump_codes().unwrap().unwrap();
        let mut uploads = canvas.uploads().unwrap();
        uploads.write(1, full(width, height), &upload, &[]).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.overwrite(damage, [0.4, 0.2, 0.7, 1.]).unwrap();
        let mut light = if encoded {
            paint.light_encoded().unwrap()
        } else {
            paint.light().unwrap()
        };

        light.frame(damage, &color(1, OPAQUE)).unwrap();
        light
            .texture(1, full(width, height), half, &color(1, OPAQUE))
            .unwrap();
        let fence = light
            .submit([damage], None, (&color(1, OPAQUE), &[]), std::iter::empty())
            .unwrap();
        canvas.completed().unwrap();
        drop(fence);
        let updated = canvas.dump_codes().unwrap().unwrap();
        let visible = 4 * (10 * width as usize + 56);
        assert_ne!(
            baseline[visible..visible + 4],
            updated[visible..visible + 4]
        );
        for (i, (old, new)) in baseline
            .as_chunks::<4>()
            .0
            .iter()
            .zip(updated.as_chunks::<4>().0.iter())
            .enumerate()
        {
            let (x, y) = (i % width as usize, i / width as usize);
            if !(48..64).contains(&x) || !(4..34).contains(&y) {
                assert_eq!(old, new, "{x},{y}");
            }
        }

        codes.push(updated);
    }

    assert!(codes[0].iter().any(|byte| *byte != 0), "image is drawn");
    assert!(codes[0] == codes[1], "encoded light changes the codes");
}

#[test]
#[ignore = "timing: cargo test -p stilra-sys-vulkan --test all -- vk_hdr_frame:: --ignored --nocapture"]
fn reports_frame_conversion_timing() {
    let size = (1920, 1080);
    let Some(mut canvas) = canvas(size.0, size.1) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let upload = source(size.0, size.1);

    for (name, variant) in [
        ("shadow+frame+image", CURRENT),
        ("frame+image", NO_SHADOW),
        ("image only", NO_UNDER),
        ("shadow+frame+image", CURRENT),
        ("frame+image", NO_SHADOW),
        ("image only", NO_UNDER),
        ("direct (no target, no blit)", DIRECT),
        ("encoded shadow+frame+image", ENCODED),
        ("encoded direct", ENCODED_DIRECT),
    ] {
        frame(&mut canvas, size, variant, &upload);
        let mut times: Vec<f64> = (0..15)
            .map(|_| frame(&mut canvas, size, variant, &upload))
            .collect();
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: median {:.1} ms min {:.1} ms",
            times[times.len() / 2],
            times[0]
        );
    }
}

#[path = "vk_hdr_frame/formats.rs"]
mod formats;
