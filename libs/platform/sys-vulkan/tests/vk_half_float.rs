//! FP16 dma-buf buffers (DRM `ABGR16161616F` / `XBGR16161616F`) drawn as linear
//! scRGB light through the light pass: known half-float words give the PQ codes
//! `pq_encode` predicts, and values above 1.0 keep their range and roll off.
//! Host readers get the same codes as an AR30 copy (`Uploads::read_pq`).
use std::rc::Rc;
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

fn canvas(width: u32, height: u32) -> Option<Canvas> {
    let device = Rc::new(Device::open(0).ok()?);
    let graphics = Rc::new(QuadPipelines::new(device).unwrap());
    Some(Canvas::new(graphics, width, height).unwrap())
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
        src_tf: 4 | OPAQUE,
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
    uploads.texture_as(1, size.0, size.1, true, format).unwrap();
    uploads
        .write(1, area, &half_bars(size, values), &[])
        .unwrap();
    let mut paint = uploads.paint().unwrap();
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
    let values = [0., 0.25, 0.5, 1., 2., 4., 12.5];
    let color = scrgb_color([0.; 4], 10000.);

    for format in [Format::AB4H, Format::XB4H] {
        let Some(codes) = half_codes(format, &values, &color) else {
            return eprintln!("skipped: no Vulkan device");
        };

        for (value, code) in values.iter().zip(&codes) {
            let expected = (pq_encode(value * SCRGB_WHITE) * 1023.).round() as i64;
            assert!(
                (i64::from(*code) - expected).abs() <= 1,
                "{format:?} {value}: code {code}, expected {expected}"
            );
        }
    }
}

/// BT.2390 roll-off of `nits`, from the `tone` parameters the shader reads.
fn rolled(tone: [f32; 4], nits: f32) -> f32 {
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
    // BT.2390 parameters of a 1000 cd/m² source on a 400 cd/m² output, as
    // stilra-color derives them: source black, span, maximum and black lift.
    let (black, span) = (0., pq_encode(1000.));
    let tone = [black, span, (pq_encode(400.) - black) / span, 0.];
    assert!(tone[1] > 0., "the transform rolls off");

    let values = [0.5, 2., 4., 8., 12.];
    let Some(codes) = half_codes(Format::AB4H, &values, &scrgb_color(tone, 400.)) else {
        return eprintln!("skipped: no Vulkan device");
    };

    for (value, code) in values.iter().zip(&codes) {
        let nits = rolled(tone, value * SCRGB_WHITE).min(400.);
        let expected = (pq_encode(nits) * 1023.).round() as i64;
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

/// Reads FP16 `words` back through `Uploads::read_pq`: packed A2R10G10B10 words.
fn read_pq(size: (u32, u32), words: &[u8], color: &Color) -> Option<Vec<u32>> {
    let mut canvas = canvas(size.0, size.1)?;
    let area = full(size.0, size.1);
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .texture_as(1, size.0, size.1, true, Format::AB4H)
        .unwrap();
    uploads.write(1, area, words, &[]).unwrap();
    uploads.read_pq((1, 7), size, color).unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area, [0.; 4]).unwrap();
    let fence = paint.submit().unwrap();
    canvas.completed().unwrap();
    drop(fence);
    let codes = canvas.take_pq(7).unwrap().expect("ten-bit copy").to_vec();
    assert!(canvas.take_pq(7).unwrap().is_none(), "a copy is taken once");

    Some(
        codes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect(),
    )
}

/// The host copy of an FP16 buffer holds the AR30 codes `pq_encode` predicts,
/// premultiplied by coverage widened to two bits, as ten-bit CPU rows read them.
#[test]
fn half_float_reads_back_as_pq_ar30() {
    let size = (64, 8);
    let values = [0.25, 0.5, 1., 2., 4., 8., 12.5, 0.];
    let alphas = [1., 0.75];
    // Each row band has one alpha; each column bar one value.
    let words: Vec<u8> = (0..size.0 * size.1)
        .flat_map(|i| {
            let value = values[(i % size.0) as usize * values.len() / size.0 as usize];
            let alpha = alphas[(i / size.0) as usize * alphas.len() / size.1 as usize];
            let rgb = half(value * alpha);
            [rgb, rgb, rgb, half(alpha)].map(u16::to_le_bytes)
        })
        .flatten()
        .collect();

    // Coverage counts: no OPAQUE flag.
    let color = Color {
        src_tf: 4,
        ..scrgb_color([0.; 4], 10000.)
    };
    let Some(codes) = read_pq(size, &words, &color) else {
        return eprintln!("skipped: no Vulkan device");
    };

    for (band, alpha) in alphas.iter().enumerate() {
        let coverage = (alpha * 3_f32).round();
        let y = band as u32 * size.1 / alphas.len() as u32 + 1;

        for (bar, value) in values.iter().enumerate() {
            let x = bar as u32 * size.0 / values.len() as u32 + 2;
            let word = codes[(y * size.0 + x) as usize];
            let code = (pq_encode(value * SCRGB_WHITE) * 1023.).round();
            let expected = (code * coverage / 3.).round() as i64;

            assert_eq!(word >> 30, coverage as u32, "{value} at alpha {alpha}");
            for channel in [20, 10, 0] {
                let got = i64::from(word >> channel & 0x3ff);
                assert!(
                    (got - expected).abs() <= 1,
                    "{value} at alpha {alpha}: code {got}, expected {expected}"
                );
            }
        }
    }
}

const PQ_M1: f32 = 2610. / 16384.;
const PQ_M2: f32 = 2523. / 32.;
const PQ_C1: f32 = 3424. / 4096.;
const PQ_C2: f32 = 2413. / 128.;
const PQ_C3: f32 = 2392. / 128.;

/// SMPTE ST 2084 inverse EOTF: cd/m² to a 0..=1 signal.
fn pq_encode(nits: f32) -> f32 {
    let v = (nits.clamp(0., 10000.) / 10000.).powf(PQ_M1);
    ((PQ_C1 + PQ_C2 * v) / (1. + PQ_C3 * v)).powf(PQ_M2)
}

/// SMPTE ST 2084 EOTF: a 0..=1 signal to cd/m².
fn pq_decode(signal: f32) -> f32 {
    let p = signal.clamp(0., 1.).powf(1. / PQ_M2);
    10000. * ((p - PQ_C1).max(0.) / (PQ_C2 - PQ_C3 * p)).powf(1. / PQ_M1)
}
