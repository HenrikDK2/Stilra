//! FP16 dma-buf buffers (DRM `ABGR16161616F` / `XBGR16161616F`) drawn as linear
//! scRGB light through the light pass: known half-float words give the PQ codes
//! `pq_encode` predicts, and values above 1.0 keep their range and roll off.
use std::rc::Rc;
use stilra_sys_vulkan::shaders::Color;
use stilra_sys_vulkan::vk::{Area, Canvas, Device, Format, QuadPipelines};

fn full(width: u32, height: u32) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn canvas(width: u32, height: u32) -> Option<Canvas> {
    let device = Rc::new(Device::open(0).ok()?);
    let graphics = Rc::new(QuadPipelines::new(device).ok()?);
    Canvas::new(graphics, width, height).ok()
}

/// IEEE half-float bits of `value`, exact for the values the tests use.
fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let exponent = (bits >> 23 & 0xff) as i32 - 127 + 15;
    let mantissa = bits >> 13 & 0x3ff;

    if value == 0. {
        return sign;
    }

    assert!((1..31).contains(&exponent), "{value} is not a normal half");
    assert_eq!(bits & 0x1fff, 0, "{value} is not exact in half precision");
    sign | (exponent as u16) << 10 | mantissa as u16
}

/// The scRGB light of the FP16 test: linear BT.709, 1.0 is 80 cd/m².
const SCRGB_WHITE: f32 = 80.;

/// Push constants of a linear half-float source drawn as PQ light: the identity
/// gamut and `tone` for the BT.2390 roll-off (zero disables it).
fn scrgb_color(tone: [f32; 4], dst_peak: f32) -> Color {
    let weights = [0.2126, 0.7152, 0.0722];
    Color {
        rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        src: [SCRGB_WHITE, 10000., 1., 0.],
        dst: [203., dst_peak, 1., 0.],
        src_y: weights,
        src_tf: 4 | 256,
        dst_y: weights,
        dst_tf: 1,
        tone,
    }
}

/// A gray bar per value, as ABGR half-float words with opaque alpha.
fn half_bars(size: (u32, u32), values: &[f32]) -> Vec<u8> {
    (0..size.0 * size.1)
        .flat_map(|i| {
            let value = values[(i % size.0) as usize * values.len() / size.0 as usize];
            [half(value), half(value), half(value), half(1.)].map(u16::to_le_bytes)
        })
        .flatten()
        .collect()
}

/// The ten-bit PQ code of the red channel at column `x` of the dumped codes.
fn red_code(codes: &[u8], size: (u32, u32), x: u32) -> u32 {
    let at = x as usize * 4;
    debug_assert!(codes.len() >= size.0 as usize * 4 && at + 4 <= codes.len());
    u32::from_le_bytes(codes[at..at + 4].try_into().unwrap()) >> 20 & 0x3ff
}

/// Draws `values` as an FP16 buffer through the light pass; returns each bar's code.
fn half_codes(format: Format, values: &[f32], color: &Color) -> Option<Vec<u32>> {
    let size = (96, 64);
    let mut canvas = canvas(size.0, size.1)?;
    let area = full(size.0, size.1);
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture_as(1, size.0, size.1, true, format).ok()?;
    uploads
        .write(1, area, &half_bars(size, values), &[])
        .unwrap();
    let mut paint = uploads.paint();
    paint.overwrite(area, [0.; 4]).unwrap();
    let mut light = paint.light().unwrap();
    light.texture(1, area, area, color).unwrap();
    let fence = light
        .submit([area], None, (color, &[]), std::iter::empty())
        .unwrap();
    canvas.completed().unwrap();
    drop(fence);
    let codes = canvas.dump_codes().unwrap().expect("PQ codes");

    Some(
        (0..values.len() as u32)
            .map(|bar| red_code(&codes, size, bar * size.0 / values.len() as u32 + 2))
            .collect(),
    )
}

/// Half-float words of known scRGB light give the PQ codes `pq_encode` predicts,
/// for alpha and for opaque buffers alike.
#[test]
fn half_float_words_give_the_predicted_pq_codes() {
    let values = [0.25, 0.5, 1., 2., 4.];
    let color = scrgb_color([0.; 4], 10000.);

    for format in [Format::AB4H, Format::XB4H] {
        let Some(codes) = half_codes(format, &values, &color) else {
            return eprintln!("skipped: no Vulkan device or FP16 texture");
        };

        for (value, code) in values.iter().zip(&codes) {
            let expected = (stilra_color::pq_encode(value * SCRGB_WHITE) * 1023.).round() as i64;
            assert!(
                (i64::from(*code) - expected).abs() <= 1,
                "{format:?} {value}: code {code}, expected {expected}"
            );
        }
    }
}

/// BT.2390 roll-off of `nits`, from the `tone` parameters the shader reads.
fn rolled(tone: [f32; 4], nits: f32) -> f32 {
    use stilra_color::{pq_decode, pq_encode};
    let [black, span, maximum, lift] = tone;
    let knee = 1.5 * maximum - 0.5;
    let x = ((pq_encode(nits) - black) / span).clamp(0., 1.);
    let rolled = if x < knee {
        x
    } else {
        let t = (x - knee) / (1. - knee);
        let u = 1. - t;
        u * u * ((1. + 2. * t) * knee + t * (1. - knee)) + t * t * (3. - 2. * t) * maximum
    };
    pq_decode(black + span * (rolled + lift * (1. - rolled).powi(4)))
}

/// Light above 1.0 (80 cd/m²) keeps its extended range through the sampler and
/// rolls off toward the output peak exactly as the transform says.
#[test]
fn half_float_values_above_one_roll_off() {
    use stilra_color::{ColorDescription, Luminance, Options, Primaries, Transfer, Transform};
    let luminance = |white, max| Luminance {
        reference_white: white,
        min: 0.,
        max,
        max_cll: None,
        max_fall: None,
    };
    let source = ColorDescription {
        primaries: Primaries::Srgb,
        transfer: Transfer::Linear,
        luminance: luminance(SCRGB_WHITE, 1000.),
        mastering: None,
    };
    let output = ColorDescription {
        primaries: Primaries::Srgb,
        transfer: Transfer::Pq,
        luminance: luminance(203., 400.),
        mastering: None,
    };
    let tone = Transform::new(&source, &output, Options::default())
        .shader()
        .tone;
    assert!(tone[1] > 0., "the transform rolls off");

    let values = [0.5, 2., 4., 8., 12.];
    let Some(codes) = half_codes(Format::AB4H, &values, &scrgb_color(tone, 400.)) else {
        return eprintln!("skipped: no Vulkan device or FP16 texture");
    };

    for (value, code) in values.iter().zip(&codes) {
        let nits = rolled(tone, value * SCRGB_WHITE).min(400.);
        let expected = (stilra_color::pq_encode(nits) * 1023.).round() as i64;
        assert!(
            (i64::from(*code) - expected).abs() <= 2,
            "{value}: code {code}, expected {expected}"
        );
    }

    assert!(
        codes.windows(2).all(|pair| pair[0] <= pair[1]),
        "monotonic: {codes:?}"
    );
    assert!(codes[4] < 1023, "bounded by the output peak: {codes:?}");
}
