//! The GPU shadow of a converted dma-buf matches the CPU shadow the copier
//! path draws (`render/hdr_surface/mirror.rs`), and the sampling decision routes HDR
//! and ten-bit buffers to it.
mod scaled;

use super::super::Sampling;
use super::{Drawn, transform};
use crate::commit::dmabuf::sampled::mode::decide;
use crate::commit::dmabuf::sampled::mode::places;
use crate::scale::surface::{Placement, Transform as Orientation};
use std::rc::Rc;
use stilra_color::{ColorDescription, Luminance, Options, Primaries, Transfer, Transform};
use stilra_sys_vulkan::shaders;
use stilra_sys_vulkan::vk::{Area, Canvas, Device, Format, QuadPipelines};
use wm_buffer::dmabuf::Image;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;

fn pq() -> ColorDescription {
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            reference_white: 203.,
            min: 0.005,
            max: 10000.,
            max_cll: None,
            max_fall: None,
        },
        mastering: None,
    }
}

fn hlg() -> ColorDescription {
    ColorDescription {
        transfer: Transfer::Hlg,
        luminance: Luminance {
            max: 1000.,
            ..pq().luminance
        },
        ..pq()
    }
}

/// Premultiplied ARGB2101010 words over the whole code range and every coverage.
fn words(alpha: bool) -> Vec<u32> {
    (0..WIDTH * HEIGHT)
        .map(|i| {
            let coverage = if alpha { (i * 7 / 5) % 4 } else { 3 };
            let channel = |factor: u32| {
                let straight = i.wrapping_mul(factor).wrapping_add(i / 3) % 1024;
                (straight * coverage + 1) / 3
            };
            coverage << 30 | channel(37) << 20 | channel(101) << 10 | channel(13)
        })
        .collect()
}

/// The shadow `hdr_mirror` writes for `words`.
fn cpu(source: &ColorDescription, words: &[u32], alpha: bool, white: f32) -> Vec<u32> {
    let dst = ColorDescription::default().with_reference_white(white);
    let rows = Transform::from_surface(source, &dst, Options::default()).rows10();
    let mut out = vec![0; words.len()];
    rows.argb8888(words, &mut out, alpha);
    out
}

fn gpu(canvas: &mut Canvas, words: &[u32], alpha: bool, color: &shaders::Color) -> Vec<u32> {
    let full = Area {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    };
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .texture_as(1, WIDTH, HEIGHT, alpha, Format::AR30)
        .unwrap();
    uploads.write(1, full, &bytes, &[]).unwrap();
    uploads.shadow_target(2, WIDTH, HEIGHT).unwrap();
    uploads.convert(1, 2, color).unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(full, [0.; 4]).unwrap();
    paint.blit(2, full, full, 1.).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    let dump = canvas.dump().unwrap();
    dump.as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect()
}

/// Largest per-channel code difference and its pixel.
fn worst(left: &[u32], right: &[u32]) -> (u32, usize) {
    let channels = |word: u32| word.to_le_bytes().map(u32::from);
    left.iter()
        .zip(right)
        .enumerate()
        .map(|(index, (a, b))| {
            let (a, b) = (channels(*a), channels(*b));
            ((0..4).map(|c| a[c].abs_diff(b[c])).max().unwrap(), index)
        })
        .max()
        .unwrap_or((0, 0))
}

#[stilra_unit::test]
fn gpu_shadow_matches_the_cpu_conversion() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => return eprintln!("skipped: no Vulkan device: {error}"),
    };
    eprintln!("Vulkan: {} ({})", device.name(), device.driver());
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, WIDTH, HEIGHT).unwrap();

    let default_white = ColorDescription::default().luminance.reference_white;
    for (name, source) in [
        ("pq", pq()),
        ("hlg", hlg()),
        ("sdr", ColorDescription::default()),
    ] {
        for alpha in [false, true] {
            let words = words(alpha);
            let expected = cpu(&source, &words, alpha, default_white);
            let color = transform(&source, alpha, false, default_white);
            let drawn = gpu(&mut canvas, &words, alpha, &color);
            let (difference, index) = worst(&drawn, &expected);
            let distinct = expected
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len();
            eprintln!(
                "{name}, alpha={alpha}: worst code difference {difference}, {distinct} distinct"
            );
            assert!(
                difference <= 1,
                "{name}, alpha={alpha}: code difference {difference} at pixel {index}: \
                 source {:#010x}, GPU {:#010x}, CPU {:#010x}",
                words[index],
                drawn[index],
                expected[index],
            );
        }
    }
}

#[stilra_unit::test]
fn linear_light_overlays_leave_a_transparent_shadow() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => return eprintln!("skipped: no Vulkan device: {error}"),
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, WIDTH, HEIGHT).unwrap();
    let drawn = gpu(
        &mut canvas,
        &words(true),
        true,
        &transform(
            &pq(),
            true,
            true,
            ColorDescription::default().luminance.reference_white,
        ),
    );

    assert!(drawn.iter().all(|word| *word == 0));
}

#[stilra_unit::test]
fn gpu_shadow_transform_matches_604_nit_output_white_and_invalidates_drawn_key() {
    let source = pq();
    let dst_604 = ColorDescription::default().with_reference_white(604.);
    let expected = crate::render::gpu::hdr::shader(
        &Transform::from_surface(&source, &dst_604, Options::default()),
        true,
    );
    let actual_604 = transform(&source, false, false, 604.);
    let actual_203 = transform(&source, false, false, 203.);
    assert_eq!(actual_604.dst, expected.dst);
    assert_eq!(actual_604.tone, expected.tone);
    assert_eq!(actual_604.rows, expected.rows);
    assert_ne!(actual_604.dst, actual_203.dst);

    let at_203 = Drawn {
        source,
        white_bits: 203f32.to_bits(),
        clear: false,
        alpha: false,
    };
    let at_604 = Drawn {
        white_bits: 604f32.to_bits(),
        ..at_203
    };
    assert_ne!(at_203, at_604);
    assert_eq!(
        Drawn {
            white_bits: 203f32.to_bits(),
            ..at_604
        },
        at_203
    );

    if let Ok(device) = Device::open(0) {
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, WIDTH, HEIGHT).unwrap();
        let words = words(false);
        let expected_cpu = cpu(&source, &words, false, 604.);
        let drawn = gpu(&mut canvas, &words, false, &actual_604);
        let (difference, index) = worst(&drawn, &expected_cpu);
        assert!(
            difference <= 1,
            "pq at 604 nits: code difference {difference} at pixel {index}: \
             GPU {:#010x}, CPU {:#010x}",
            drawn[index],
            expected_cpu[index],
        );
    }
}

#[stilra_unit::test]
fn hdr_and_ten_bit_buffers_convert_on_the_gpu() {
    let sdr = ColorDescription::default();
    let gain = Some(Sampling::Gain(1.));

    assert_eq!(decide(b"AR30", false, &pq(), true), Some(Sampling::Convert));
    assert_eq!(decide(b"XR30", false, &sdr, true), Some(Sampling::Convert));
    assert_eq!(decide(b"AR24", false, &pq(), true), Some(Sampling::Convert));
    assert_eq!(
        decide(b"AB24", false, &hlg(), false),
        Some(Sampling::Convert)
    );
    assert_eq!(decide(b"XR24", false, &sdr, true), gain);
    assert_eq!(decide(b"AR24", false, &sdr, false), gain);
    // Y'CbCr keeps its own conversion; HDR Y'CbCr keeps the copier path.
    assert_eq!(decide(b"NV12", true, &sdr, true), gain);
    assert_eq!(decide(b"P010", true, &pq(), true), None);
}

fn placed(crop: (i32, i32, i32, i32), physical: (i32, i32)) -> Placement {
    Placement {
        logical: physical,
        physical,
        crop,
        subpixels: [0; 4],
        transform: Orientation::default(),
    }
}

/// At a scale of 1.15 a client draws 1261 pixels and shows 1260 of them. The CPU path that
/// a refusal takes copies the buffer and uploads it twice, every frame, and a half-float
/// buffer has no such path: its window would be transparent.
#[stilra_unit::test]
fn a_converted_buffer_is_sampled_at_another_size() {
    for format in [b"XR30", b"AR30", b"AR24", b"XB24", b"XB4H"] {
        let mut image = Image::unmapped_for_test();
        image.format = *format;
        (image.width, image.height) = (1261, 1440);
        let whole = (0, 0, 1261, 1440);
        let sampled = |placement| places(Sampling::Convert, &image, placement);

        assert!(sampled(placed(whole, (1261, 1440))), "{format:?} 1:1");
        for size in [(1260, 1440), (2522, 2880)] {
            assert!(sampled(placed(whole, size)), "{format:?} {size:?}");
        }
        assert!(sampled(placed((0, 0, 1260, 1440), (1260, 1440))), "crop");
        assert!(
            sampled(placed((1, 3, 1200, 1400), (1200, 1400))),
            "crop inside"
        );
        assert!(
            !sampled(placed((2, 0, 1260, 1440), (1260, 1440))),
            "crop outside"
        );
        assert!(
            !sampled(placed((0, 0, 630, 720), (1260, 1440))),
            "scaled crop"
        );
        let mut turned = placed(whole, (1261, 1440));
        turned.transform = Orientation(2);
        assert!(!sampled(turned), "transform");
        let mut fraction = placed(whole, (1260, 1440));
        fraction.subpixels[0] = 128;
        assert!(!sampled(fraction), "fractional crop");
    }
}
