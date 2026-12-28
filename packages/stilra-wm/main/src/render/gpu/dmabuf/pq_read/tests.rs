//! The PQ copy of an scRGB half-float buffer holds the codes of its light,
//! SDR white at the copy's reference white, as ten-bit CPU rows read them.
use super::{pq_copy, read_color};
use std::rc::Rc;
use stilra_color::{ColorDescription, pq_encode};
use stilra_sys_vulkan::vk::{Area, Canvas, Device, Format, QuadPipelines};

const WIDTH: u32 = 40;
const HEIGHT: u32 = 4;
const VALUES: [f32; 5] = [0., 0.5, 1., 2., 4.];

/// IEEE half-float bits of `value`, exact for `VALUES`.
fn half(value: f32) -> u16 {
    if value == 0. {
        return 0;
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    ((exponent as u32) << 10 | (bits >> 13) & 0x3ff) as u16
}

/// One opaque gray bar per value, as ABGR half-float words.
fn bars() -> Vec<u8> {
    (0..WIDTH * HEIGHT)
        .flat_map(|i| {
            let value = VALUES[(i % WIDTH * VALUES.len() as u32 / WIDTH) as usize];
            [half(value), half(value), half(value), half(1.)].map(u16::to_le_bytes)
        })
        .flatten()
        .collect()
}

#[stilra_unit::test]
fn scrgb_buffers_read_back_as_pq_light() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => return eprintln!("skipped: no Vulkan device: {error}"),
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, WIDTH, HEIGHT).unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    };
    let mut uploads = canvas.uploads().unwrap();
    if uploads
        .texture_as(1, WIDTH, HEIGHT, false, Format::AB4H)
        .is_err()
    {
        return eprintln!("skipped: no FP16 texture");
    }
    uploads.write(1, area, &bars(), &[]).unwrap();
    let white = pq_copy().luminance.reference_white;
    let color = read_color(&ColorDescription::scrgb(), false, white);
    uploads.read_pq((1, 2), (WIDTH, HEIGHT), &color).unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area, [0.; 4]).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    let bytes = canvas.take_pq(2).unwrap().expect("ten-bit copy").to_vec();

    for (bar, value) in VALUES.iter().enumerate() {
        let x = bar * WIDTH as usize / VALUES.len() + 1;
        let word = u32::from_le_bytes(bytes[x * 4..x * 4 + 4].try_into().unwrap());
        let expected = (pq_encode(value * white) * 1023.).round() as i64;

        assert_eq!(word >> 30, 3, "{value}: opaque");
        for channel in [20, 10, 0] {
            let got = i64::from(word >> channel & 0x3ff);
            assert!(
                (got - expected).abs() <= 1,
                "{value}: code {got}, expected {expected}"
            );
        }
    }
}

#[stilra_unit::test]
fn scrgb_read_color_anchors_to_output_reference_white() {
    let scrgb = ColorDescription::scrgb();
    let at_203 = read_color(&scrgb, false, 203.);
    let at_604 = read_color(&scrgb, false, 604.);
    assert_eq!(at_203.src[0], 203.);
    assert_eq!(at_604.src[0], 604.);
}

#[stilra_unit::test]
fn pq_and_hlg_read_color_are_invariant_to_reference_white() {
    use stilra_color::{Primaries, Transfer};

    for transfer in [Transfer::Pq, Transfer::Hlg] {
        let mut source = ColorDescription {
            primaries: Primaries::Bt2020,
            transfer,
            ..ColorDescription::default()
        };
        source.luminance.max = 1000.;

        for alpha in [false, true] {
            let at_203 = read_color(&source, alpha, 203.);
            let at_604 = read_color(&source, alpha, 604.);
            assert_eq!(at_203.rows, at_604.rows);
            assert_eq!(at_203.src, at_604.src);
            assert_eq!(at_203.dst, at_604.dst);
            assert_eq!(at_203.src_y, at_604.src_y);
            assert_eq!(at_203.src_tf, at_604.src_tf);
            assert_eq!(at_203.dst_y, at_604.dst_y);
            assert_eq!(at_203.dst_tf, at_604.dst_tf);
            assert_eq!(at_203.tone, at_604.tone);
        }
    }
}
